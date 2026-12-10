//! Processing runner: decode pool -> single inference stage -> single writer.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, bounded};

use crate::face::AnalyzedFace;
use crate::ids::{PhotoId, RootId};
use crate::photo::Photo;
use crate::ports::{
    DecodeError, DecodedImage, EngineError, FaceEngine, PhotoDecoder, PhotoLocation, ProgressEvent,
    ProgressSink, ProjectStore, StatusCounts, StoreError,
};

/// Run state requested by the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunState {
    /// Claiming and processing.
    Running,
    /// No new claims until resumed.
    Paused,
    /// Draining; terminal.
    Stopping,
}

const RUNNING: u8 = 0;
const PAUSED: u8 = 1;
const STOPPING: u8 = 2;

/// Cloneable handle to pause, resume or stop a run from any thread.
#[derive(Clone, Debug, Default)]
pub struct RunControl(Arc<AtomicU8>);

impl RunControl {
    /// New control in the `Running` state.
    pub fn new() -> Self {
        Self::default()
    }

    /// Requests a pause (ignored once stopping).
    pub fn pause(&self) {
        let _ = self
            .0
            .compare_exchange(RUNNING, PAUSED, Ordering::SeqCst, Ordering::SeqCst);
    }

    /// Resumes after a pause (ignored once stopping).
    pub fn resume(&self) {
        let _ = self
            .0
            .compare_exchange(PAUSED, RUNNING, Ordering::SeqCst, Ordering::SeqCst);
    }

    /// Requests a stop; in-flight photos drain, nothing new is claimed.
    pub fn stop(&self) {
        self.0.store(STOPPING, Ordering::SeqCst);
    }

    /// Current state.
    pub fn state(&self) -> RunState {
        match self.0.load(Ordering::SeqCst) {
            RUNNING => RunState::Running,
            PAUSED => RunState::Paused,
            _ => RunState::Stopping,
        }
    }
}

/// Runner tuning.
#[derive(Clone, Copy, Debug)]
pub struct RunConfig {
    /// Parallel decode workers.
    pub decode_threads: usize,
    /// Capacity of each bounded channel (backpressure).
    pub channel_capacity: usize,
    /// Photos claimed per store call; a crash loses at most in-flight photos.
    pub claim_batch: usize,
    /// Per-photo watchdog on decoding and on the inference stage (`None` disables it).
    ///
    /// A decode that blocks longer fails only that photo (`timed out`, one attempt), or, when
    /// the photo's library root cannot be reached any more (see
    /// [`PhotoDecoder::root_reachable`]), leaves it pending like any unplugged drive: the
    /// root is then reported once and its remaining photos are handed back without another
    /// decode attempt. The blocked call stays on its own helper thread, and [`Runner::run`]
    /// cannot return before it does (it ends the pipeline's other work normally).
    ///
    /// For inference:
    ///
    /// When one `analyze` call takes longer, the photo is failed with the
    /// reason `timed out` (it counts as an attempt) and the run goes on. A
    /// native call that never returns cannot be cancelled in-process, so the
    /// call stays blocked on its own thread: the runner waits one more
    /// timeout for it and, if it is still blocked, emits
    /// [`ProgressEvent::WatchdogFired`] with `engine_stuck = true`, hands every
    /// claimed photo back and stops claiming. [`Runner::run`] itself cannot
    /// return until the blocked call does, so a host that sees `engine_stuck`
    /// abandons that run thread, builds a fresh engine and starts a new run.
    pub photo_timeout: Option<Duration>,
}

/// Default per-photo watchdog (PLAN section 6).
pub const DEFAULT_PHOTO_TIMEOUT: Duration = Duration::from_secs(60);

impl Default for RunConfig {
    fn default() -> Self {
        Self {
            decode_threads: 4,
            channel_capacity: 8,
            claim_batch: 4,
            photo_timeout: Some(DEFAULT_PHOTO_TIMEOUT),
        }
    }
}

enum Decoded {
    Image {
        photo: Photo,
        image: DecodedImage,
    },
    Failed {
        photo: Photo,
        error: DecodeError,
    },
    /// The decode blocked past the watchdog limit.
    TimedOut {
        photo: Photo,
    },
}

enum WriteJob {
    Complete {
        id: PhotoId,
        faces: Vec<AnalyzedFace>,
        model_id: String,
    },
    Fail {
        id: PhotoId,
        reason: String,
    },
    Missing {
        id: PhotoId,
    },
    Unsupported {
        id: PhotoId,
        reason: String,
    },
    /// Hand the photo back untouched (engine wedged, run halted).
    Release {
        id: PhotoId,
    },
    /// The photo's root is unreachable: hand it back and tell the host once.
    Defer {
        id: PhotoId,
        root: RootId,
    },
}

#[cfg(test)]
mod tests;

type ErrorSlot = Mutex<Option<StoreError>>;

fn record(slot: &ErrorSlot, err: StoreError) {
    slot.lock().expect("error slot poisoned").get_or_insert(err);
}

/// Namespace for [`Runner::run`].
pub struct Runner;

impl Runner {
    /// Processes every pending photo, then returns the final counts.
    ///
    /// Recovers in-flight photos first. Pipeline: `config.decode_threads`
    /// decode workers, one inference stage (the calling thread, owning the
    /// engine), one writer. Channels are bounded, giving backpressure.
    /// Pause/stop are honored between claims; claimed photos always finish.
    pub fn run<S, D, E, K>(
        store: &S,
        decoder: &D,
        engine: &mut E,
        sink: &K,
        control: &RunControl,
        config: &RunConfig,
    ) -> Result<StatusCounts, StoreError>
    where
        S: ProjectStore + ?Sized,
        D: PhotoDecoder + ?Sized,
        E: FaceEngine + ?Sized,
        K: ProgressSink + ?Sized,
    {
        store.recover_in_flight()?;
        sink.emit(ProgressEvent::Started {
            total: store.counts()?.pending,
        });

        let errors: ErrorSlot = Mutex::new(None);
        let cap = config.channel_capacity.max(1);
        let (job_tx, job_rx) = bounded::<Photo>(cap);
        let (dec_tx, dec_rx) = bounded::<Decoded>(cap);
        let (write_tx, write_rx) = bounded::<WriteJob>(cap);
        let errors_ref = &errors;
        let halt = AtomicBool::new(false);
        let halt_ref = &halt;
        let dead_roots: Mutex<HashSet<RootId>> = Mutex::new(HashSet::new());
        let dead_ref = &dead_roots;
        let decode_timeout = config.photo_timeout;

        thread::scope(|scope| {
            scope.spawn(move || feed(store, sink, control, config, halt_ref, job_tx, errors_ref));
            for _ in 0..config.decode_threads.max(1) {
                let rx = job_rx.clone();
                let tx = dec_tx.clone();
                scope.spawn(move || {
                    let watch = decode_timeout.map(|timeout| DecodeWatch {
                        timeout,
                        dead_roots: dead_ref,
                    });
                    decode_worker(scope, decoder, sink, rx, tx, watch);
                });
            }
            drop(job_rx);
            drop(dec_tx);
            scope.spawn(move || write(store, sink, write_rx, errors_ref));
            infer(
                scope,
                engine,
                sink,
                dec_rx,
                write_tx,
                config.photo_timeout,
                halt_ref,
            );
        });

        let counts = store.counts()?;
        sink.emit(ProgressEvent::Finished { counts });
        match errors.into_inner().expect("error slot poisoned") {
            Some(err) => Err(err),
            None => Ok(counts),
        }
    }
}

fn feed<S, K>(
    store: &S,
    sink: &K,
    control: &RunControl,
    config: &RunConfig,
    halt: &AtomicBool,
    tx: Sender<Photo>,
    errors: &ErrorSlot,
) where
    S: ProjectStore + ?Sized,
    K: ProgressSink + ?Sized,
{
    let mut cursor = None;
    loop {
        if halt.load(Ordering::SeqCst) {
            return;
        }
        match control.state() {
            RunState::Stopping => return,
            RunState::Paused => {
                sink.emit(ProgressEvent::Paused);
                while control.state() == RunState::Paused {
                    thread::sleep(Duration::from_millis(2));
                }
                if control.state() == RunState::Running {
                    sink.emit(ProgressEvent::Resumed);
                }
                continue;
            }
            RunState::Running => {}
        }
        match store.claim_next(cursor, config.claim_batch.max(1)) {
            Ok(batch) if batch.is_empty() => return,
            Ok(batch) => {
                for photo in batch {
                    cursor = Some(photo.id);
                    if tx.send(photo).is_err() {
                        return;
                    }
                }
            }
            Err(err) => {
                record(errors, err);
                return;
            }
        }
    }
}

/// The decode watchdog of a run.
#[derive(Clone, Copy)]
struct DecodeWatch<'a> {
    timeout: Duration,
    /// Roots found unreachable by a timed-out decode: their photos are not tried again.
    dead_roots: &'a Mutex<HashSet<RootId>>,
}

/// How long a reachability probe gets at most.
const PROBE_LIMIT: Duration = Duration::from_secs(5);

type DecodeReply = Result<DecodedImage, DecodeError>;

/// A decode runs on this helper thread so a blocked read cannot hold the worker. A helper
/// whose call blocked past the limit is abandoned (it ends when its call returns).
struct DecodeHelper {
    req: Sender<PhotoLocation>,
    rep: Receiver<DecodeReply>,
}

fn spawn_decode_helper<'scope, 'env, D: PhotoDecoder + ?Sized>(
    scope: &'scope thread::Scope<'scope, 'env>,
    decoder: &'env D,
) -> DecodeHelper {
    let (req, req_rx) = bounded::<PhotoLocation>(1);
    let (rep_tx, rep) = bounded::<DecodeReply>(1);
    scope.spawn(move || {
        for location in req_rx {
            if rep_tx.send(decoder.decode(&location)).is_err() {
                return;
            }
        }
    });
    DecodeHelper { req, rep }
}

/// Asks the decoder, on a thread of its own, whether `root` can be reached; a probe that
/// does not answer in time counts as "no".
fn root_is_reachable<'scope, 'env, D: PhotoDecoder + ?Sized>(
    scope: &'scope thread::Scope<'scope, 'env>,
    decoder: &'env D,
    root: RootId,
    limit: Duration,
) -> bool {
    let (tx, rx) = bounded::<bool>(1);
    scope.spawn(move || {
        let _ = tx.send(decoder.root_reachable(root));
    });
    rx.recv_timeout(limit).unwrap_or(false)
}

fn decode_worker<'scope, 'env, D, K>(
    scope: &'scope thread::Scope<'scope, 'env>,
    decoder: &'env D,
    sink: &'env K,
    rx: Receiver<Photo>,
    tx: Sender<Decoded>,
    watch: Option<DecodeWatch<'env>>,
) where
    D: PhotoDecoder + ?Sized,
    K: ProgressSink + ?Sized,
{
    let mut helper: Option<DecodeHelper> = None;
    for photo in rx {
        let location = PhotoLocation {
            root_id: photo.root_id,
            rel_path: photo.rel_path.clone(),
        };
        let item = match watch {
            None => match decoder.decode(&location) {
                Ok(image) => Decoded::Image { photo, image },
                Err(error) => Decoded::Failed { photo, error },
            },
            Some(watch) => {
                let known_dead = watch
                    .dead_roots
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .contains(&photo.root_id);
                if known_dead {
                    Decoded::Failed {
                        photo,
                        error: DecodeError::RootUnavailable,
                    }
                } else {
                    let h = helper.get_or_insert_with(|| spawn_decode_helper(scope, decoder));
                    let reply = match h.req.send(location) {
                        Ok(()) => h.rep.recv_timeout(watch.timeout),
                        Err(_) => Err(RecvTimeoutError::Disconnected),
                    };
                    match reply {
                        Ok(Ok(image)) => Decoded::Image { photo, image },
                        Ok(Err(error)) => Decoded::Failed { photo, error },
                        Err(RecvTimeoutError::Disconnected) => {
                            helper = None;
                            Decoded::Failed {
                                photo,
                                error: DecodeError::Io("decoder stopped unexpectedly".into()),
                            }
                        }
                        Err(RecvTimeoutError::Timeout) => {
                            // Walk away from the blocked call; the next photo gets a new helper.
                            helper = None;
                            let limit = watch.timeout.min(PROBE_LIMIT);
                            if root_is_reachable(scope, decoder, photo.root_id, limit) {
                                sink.emit(ProgressEvent::WatchdogFired {
                                    photo: photo.id,
                                    timeout: watch.timeout,
                                    engine_stuck: false,
                                });
                                Decoded::TimedOut { photo }
                            } else {
                                watch
                                    .dead_roots
                                    .lock()
                                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                                    .insert(photo.root_id);
                                Decoded::Failed {
                                    photo,
                                    error: DecodeError::RootUnavailable,
                                }
                            }
                        }
                    }
                }
            }
        };
        if tx.send(item).is_err() {
            return;
        }
    }
}

/// Analyzes `image`. On `DeviceLost` it announces the fallback, asks the
/// engine to recover and retries the same image once; a failed recovery or a
/// second failure fails the photo.
fn analyze_with_recovery<E, K>(
    engine: &mut E,
    sink: &K,
    image: &DecodedImage,
) -> Result<Vec<AnalyzedFace>, EngineError>
where
    E: FaceEngine + ?Sized,
    K: ProgressSink + ?Sized,
{
    match engine.analyze(image) {
        Err(EngineError::DeviceLost(reason)) => {
            sink.emit(ProgressEvent::EngineFallback {
                reason: reason.clone(),
            });
            match engine.recover(&reason) {
                Ok(()) => engine.analyze(image),
                Err(_) => Err(EngineError::DeviceLost(reason)),
            }
        }
        other => other,
    }
}

/// Result of one analysis, as the engine thread reports it.
struct Reply {
    result: Result<Vec<AnalyzedFace>, EngineError>,
    model_id: String,
}

/// The engine, driven from its own thread so a hung call cannot hang the run.
fn engine_thread<E, K>(engine: &mut E, sink: &K, rx: Receiver<DecodedImage>, tx: Sender<Reply>)
where
    E: FaceEngine + ?Sized,
    K: ProgressSink + ?Sized,
{
    for image in rx {
        let result = analyze_with_recovery(engine, sink, &image);
        let model_id = engine.model_id().to_owned();
        if tx.send(Reply { result, model_id }).is_err() {
            return;
        }
    }
}

fn complete_or_fail(id: PhotoId, reply: Reply) -> WriteJob {
    match reply.result {
        Ok(faces) => WriteJob::Complete {
            id,
            faces,
            model_id: reply.model_id,
        },
        Err(err) => WriteJob::Fail {
            id,
            reason: err.to_string(),
        },
    }
}

fn failed_decode(photo: &Photo, error: DecodeError) -> WriteJob {
    let id = photo.id;
    match error {
        DecodeError::NotFound => WriteJob::Missing { id },
        DecodeError::RootUnavailable => WriteJob::Defer {
            id,
            root: photo.root_id,
        },
        DecodeError::Unsupported(reason) => WriteJob::Unsupported { id, reason },
        other => WriteJob::Fail {
            id,
            reason: other.to_string(),
        },
    }
}

fn decode_timed_out(photo: &Photo) -> WriteJob {
    WriteJob::Fail {
        id: photo.id,
        reason: "timed out".into(),
    }
}

fn infer<'scope, 'env, E, K>(
    scope: &'scope thread::Scope<'scope, 'env>,
    engine: &'env mut E,
    sink: &'env K,
    rx: Receiver<Decoded>,
    tx: Sender<WriteJob>,
    timeout: Option<Duration>,
    halt: &AtomicBool,
) where
    E: FaceEngine + ?Sized,
    K: ProgressSink + ?Sized,
{
    let Some(timeout) = timeout else {
        for item in rx {
            let job = match item {
                Decoded::Image { photo, image } => {
                    let reply = Reply {
                        result: analyze_with_recovery(engine, sink, &image),
                        model_id: engine.model_id().to_owned(),
                    };
                    complete_or_fail(photo.id, reply)
                }
                Decoded::Failed { photo, error } => failed_decode(&photo, error),
                Decoded::TimedOut { photo } => decode_timed_out(&photo),
            };
            if tx.send(job).is_err() {
                return;
            }
        }
        return;
    };

    let (req_tx, req_rx) = bounded::<DecodedImage>(1);
    let (rep_tx, rep_rx) = bounded::<Reply>(1);
    scope.spawn(move || engine_thread(engine, sink, req_rx, rep_tx));

    for item in rx {
        let job = match item {
            Decoded::Failed { photo, error } => failed_decode(&photo, error),
            Decoded::TimedOut { photo } => decode_timed_out(&photo),
            Decoded::Image { photo, .. } if halt.load(Ordering::SeqCst) => {
                WriteJob::Release { id: photo.id }
            }
            Decoded::Image { photo, image } => {
                watched_analysis(photo.id, image, &req_tx, &rep_rx, timeout, sink, halt)
            }
        };
        if tx.send(job).is_err() {
            return;
        }
    }
    // Dropping `req_tx` lets the engine thread end once any blocked call returns.
}

/// Sends `image` to the engine thread and waits at most `timeout`.
fn watched_analysis<K: ProgressSink + ?Sized>(
    id: PhotoId,
    image: DecodedImage,
    req_tx: &Sender<DecodedImage>,
    rep_rx: &Receiver<Reply>,
    timeout: Duration,
    sink: &K,
    halt: &AtomicBool,
) -> WriteJob {
    if req_tx.send(image).is_err() {
        halt.store(true, Ordering::SeqCst);
        return WriteJob::Release { id };
    }
    match rep_rx.recv_timeout(timeout) {
        Ok(reply) => complete_or_fail(id, reply),
        Err(RecvTimeoutError::Timeout) => {
            // Grace period: a merely slow call may still come back.
            let engine_stuck = rep_rx.recv_timeout(timeout).is_err();
            if engine_stuck {
                halt.store(true, Ordering::SeqCst);
            }
            sink.emit(ProgressEvent::WatchdogFired {
                photo: id,
                timeout,
                engine_stuck,
            });
            WriteJob::Fail {
                id,
                reason: "timed out".into(),
            }
        }
        Err(RecvTimeoutError::Disconnected) => {
            halt.store(true, Ordering::SeqCst);
            WriteJob::Fail {
                id,
                reason: "engine stopped unexpectedly".into(),
            }
        }
    }
}

fn write<S, K>(store: &S, sink: &K, rx: Receiver<WriteJob>, errors: &ErrorSlot)
where
    S: ProjectStore + ?Sized,
    K: ProgressSink + ?Sized,
{
    let mut unavailable_roots: HashSet<RootId> = HashSet::new();
    for job in rx {
        let outcome = match job {
            WriteJob::Complete {
                id,
                faces,
                model_id,
            } => {
                let count = faces.len();
                store
                    .complete(id, faces, &model_id)
                    .map(|()| ProgressEvent::PhotoDone { id, faces: count })
            }
            WriteJob::Fail { id, reason } => store
                .fail(id, &reason)
                .map(|()| ProgressEvent::PhotoFailed { id, reason }),
            WriteJob::Missing { id } => {
                store.mark_missing(id).map(|()| ProgressEvent::PhotoFailed {
                    id,
                    reason: "file not found".into(),
                })
            }
            WriteJob::Unsupported { id, reason } => store
                .mark_unsupported(id, &reason)
                .map(|()| ProgressEvent::PhotoFailed { id, reason }),
            WriteJob::Release { id } => {
                if let Err(err) = store.release(id) {
                    record(errors, err);
                }
                continue;
            }
            WriteJob::Defer { id, root } => {
                if let Err(err) = store.release(id) {
                    record(errors, err);
                } else if unavailable_roots.insert(root) {
                    sink.emit(ProgressEvent::RootUnavailable { root });
                }
                continue;
            }
        };
        match outcome {
            Ok(event) => sink.emit(event),
            Err(err) => record(errors, err),
        }
    }
}
