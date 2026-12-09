//! Processing runner: decode pool -> single inference stage -> single writer.

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, bounded};

use crate::face::AnalyzedFace;
use crate::ids::PhotoId;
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
}

impl Default for RunConfig {
    fn default() -> Self {
        Self {
            decode_threads: 4,
            channel_capacity: 8,
            claim_batch: 4,
        }
    }
}

enum Decoded {
    Image { photo: Photo, image: DecodedImage },
    Failed { photo: Photo, error: DecodeError },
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

        thread::scope(|scope| {
            scope.spawn(move || feed(store, sink, control, config, job_tx, errors_ref));
            for _ in 0..config.decode_threads.max(1) {
                let rx = job_rx.clone();
                let tx = dec_tx.clone();
                scope.spawn(move || decode_worker(decoder, rx, tx));
            }
            drop(job_rx);
            drop(dec_tx);
            scope.spawn(move || write(store, sink, write_rx, errors_ref));
            infer(engine, sink, dec_rx, write_tx);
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
    tx: Sender<Photo>,
    errors: &ErrorSlot,
) where
    S: ProjectStore + ?Sized,
    K: ProgressSink + ?Sized,
{
    let mut cursor = None;
    loop {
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

fn decode_worker<D: PhotoDecoder + ?Sized>(decoder: &D, rx: Receiver<Photo>, tx: Sender<Decoded>) {
    for photo in rx {
        let location = PhotoLocation {
            root_id: photo.root_id,
            rel_path: photo.rel_path.clone(),
        };
        let item = match decoder.decode(&location) {
            Ok(image) => Decoded::Image { photo, image },
            Err(error) => Decoded::Failed { photo, error },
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

fn infer<E, K>(engine: &mut E, sink: &K, rx: Receiver<Decoded>, tx: Sender<WriteJob>)
where
    E: FaceEngine + ?Sized,
    K: ProgressSink + ?Sized,
{
    for item in rx {
        let job = match item {
            Decoded::Image { photo, image } => match analyze_with_recovery(engine, sink, &image) {
                Ok(faces) => WriteJob::Complete {
                    id: photo.id,
                    faces,
                    model_id: engine.model_id().to_owned(),
                },
                Err(err) => WriteJob::Fail {
                    id: photo.id,
                    reason: err.to_string(),
                },
            },
            Decoded::Failed { photo, error } => match error {
                DecodeError::NotFound => WriteJob::Missing { id: photo.id },
                DecodeError::Unsupported(reason) => WriteJob::Unsupported {
                    id: photo.id,
                    reason,
                },
                other => WriteJob::Fail {
                    id: photo.id,
                    reason: other.to_string(),
                },
            },
        };
        if tx.send(job).is_err() {
            return;
        }
    }
}

fn write<S, K>(store: &S, sink: &K, rx: Receiver<WriteJob>, errors: &ErrorSlot)
where
    S: ProjectStore + ?Sized,
    K: ProgressSink + ?Sized,
{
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
        };
        match outcome {
            Ok(event) => sink.emit(event),
            Err(err) => record(errors, err),
        }
    }
}
