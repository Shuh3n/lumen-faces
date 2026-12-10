//! The bodies of the background jobs. Each takes the project handle by value (so the
//! project lock is released when it returns) and returns the events to send once the
//! job slot is free.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use lumen_core::enrollment::{
    EnrollmentStore, FolderImage, ImageFeedback, ImageOutcome, enroll_folder_person,
};
use lumen_core::ids::RootId;
use lumen_core::ports::{
    FaceEngine, ProgressEvent, ProgressSink, ProjectStore, StatusCounts, StoreError,
};
use lumen_core::processing::{RunConfig, RunControl, RunState, Runner};
use lumen_engine::FastPhotoDecoder;
use lumen_ingest::enrollment_folder::{EnrollmentLayout, list_images};
use lumen_ingest::scan::{ScanError, ScanSummary, hash_file, scan_root_observed};
use lumen_store::{Project, SqliteStore};

use super::Inner;
use super::engine::BuiltEngine;
use super::error::AppError;
use super::events::{
    AppEvent, BackupWarning, EngineFallback, EngineReady, EnrollFinished, EnrollOutcome,
    EnrollProgress, EnrolledPerson, EventSink, ExportState, JobError, PhotoFeedback, PhotoResult,
    ProcessFinished, ProcessState, RootUnavailable, ScanFinished, WaitingRoot,
};
use super::progress::{ProcessSink, ScanSink};
use super::types::{EngineInfo, EngineOptions, EnginePreference, JobKind, RunStateDto};

/// The events that end a job that could not do its work.
pub(super) fn failure(kind: JobKind, error: AppError) -> Vec<AppEvent> {
    let mut events = vec![AppEvent::JobError(JobError { job: kind, error })];
    match kind {
        JobKind::Process => events.push(AppEvent::ProcessState(ProcessState {
            state: RunStateDto::Idle,
        })),
        JobKind::Export => events.push(AppEvent::ExportState(ExportState {
            state: RunStateDto::Idle,
        })),
        JobKind::Scan | JobKind::Enroll | JobKind::Match | JobKind::Privacy => {}
    }
    events
}

/// Decode threads: all logical cores but one, at least 1.
pub(super) fn default_decode_threads(logical_cores: usize) -> usize {
    logical_cores.saturating_sub(1).max(1)
}

/// Decode threads for a run: the default, or half of it in low-power mode (the laptop stays
/// usable while processing), at least 1.
pub(super) fn decode_threads_for(logical_cores: usize, low_power: bool) -> usize {
    let threads = default_decode_threads(logical_cores);
    if low_power {
        (threads / 2).max(1)
    } else {
        threads
    }
}

// -------------------------------------------------------------------- scan

pub(super) fn scan(inner: &Arc<Inner>, project: Arc<Project>) -> Vec<AppEvent> {
    let store = project.store();
    let roots = match store.roots() {
        Ok(roots) => roots,
        Err(e) => return failure(JobKind::Scan, e.into()),
    };
    let sink = ScanSink::new(
        Arc::clone(&inner.deps.sink),
        inner.deps.settings.progress_interval,
    );
    let mut total = ScanSummary::default();
    let mut unavailable = Vec::new();
    for root in &roots {
        match scan_root_observed(store, root, &sink) {
            Ok(summary) => total.merge(summary),
            Err(ScanError::RootUnavailable { label, .. }) => unavailable.push(label),
            Err(ScanError::Store(e)) => return failure(JobKind::Scan, e.into()),
        }
    }
    sink.flush();
    vec![AppEvent::ScanFinished(ScanFinished {
        inserted: total.inserted,
        unchanged: total.unchanged,
        moved: total.moved,
        reappeared: total.reappeared,
        missing: total.missing,
        files: total.files,
        unreadable: total.unreadable,
        unavailable_roots: unavailable,
        duplicates: total.duplicates,
        stale: total.stale,
    })]
}

// ------------------------------------------------------------------ enroll

fn photo_feedback(file: String, feedback: ImageFeedback) -> PhotoFeedback {
    let (result, faces) = match feedback {
        ImageFeedback::Accepted => (PhotoResult::Accepted, None),
        ImageFeedback::NoFace => (PhotoResult::NoFace, None),
        ImageFeedback::MultipleFaces { count } => (PhotoResult::MultipleFaces, Some(count)),
        ImageFeedback::TooSmall => (PhotoResult::TooSmall, None),
    };
    PhotoFeedback {
        file,
        result,
        faces,
    }
}

fn file_name(path: &std::path::Path) -> String {
    path.file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

pub(super) fn enroll(
    inner: &Arc<Inner>,
    project: Arc<Project>,
    layout: EnrollmentLayout,
) -> Vec<AppEvent> {
    match enroll_all(inner, project.store(), layout) {
        Ok(people) => vec![AppEvent::EnrollFinished(EnrollFinished { people })],
        Err(error) => failure(JobKind::Enroll, error),
    }
}

fn enroll_all(
    inner: &Arc<Inner>,
    store: &SqliteStore,
    layout: EnrollmentLayout,
) -> Result<Vec<EnrolledPerson>, AppError> {
    let total = layout.people.len();
    let mut engine: Option<Box<dyn FaceEngine>> = None;
    let decoder = FastPhotoDecoder::new(|_| None);
    let mut results = Vec::with_capacity(total);

    for (done, (person, dir)) in layout.people.iter().enumerate() {
        inner.emit(AppEvent::EnrollProgress(EnrollProgress {
            person: person.name.clone(),
            done,
            total,
        }));

        // Choosing the folder again adds only the photos that were not used before: those
        // are recognized by their content, and never decoded again.
        let existing = store.find_person_for_folder(&person.id, &person.name)?;
        let mut images = Vec::new();
        let mut feedback = Vec::new();
        for path in list_images(dir)? {
            let file = file_name(&path);
            let Ok(key) = hash_file(&path) else {
                feedback.push(unreadable(file));
                continue;
            };
            if let Some(known) = existing
                && store.has_enrollment_sample(known, &key)?
            {
                continue;
            }
            match decoder.decode_path(&path) {
                Ok(image) => images.push(FolderImage {
                    source: format!("{}/{file}", person.id),
                    content_key: key,
                    image,
                }),
                Err(_) => feedback.push(unreadable(file)),
            }
        }

        let (accepted, outcome) = if images.is_empty() {
            let outcome = if existing.is_some() {
                EnrollOutcome::AlreadyEnrolled
            } else {
                EnrollOutcome::NoUsablePhoto
            };
            (0, outcome)
        } else {
            // The models are loaded once, when the first person with new photos needs them.
            let engine = match &mut engine {
                Some(e) => e,
                slot => slot.insert(load_engine(inner, store)?),
            };
            let report = enroll_folder_person(
                store,
                &mut **engine,
                &person.id,
                &person.name,
                None,
                &images,
            )?;
            for (image, outcome) in images.iter().zip(&report.outcomes) {
                if let ImageOutcome::Analyzed(fb) = outcome {
                    let file = image.source.rsplit('/').next().unwrap_or(&image.source);
                    feedback.push(photo_feedback(file.to_owned(), *fb));
                }
            }
            let accepted = report.accepted();
            let outcome = if report.created || accepted > 0 {
                EnrollOutcome::Enrolled
            } else if report.person.is_some() {
                EnrollOutcome::AlreadyEnrolled
            } else {
                EnrollOutcome::NoUsablePhoto
            };
            (accepted, outcome)
        };
        feedback.sort_by(|a, b| a.file.cmp(&b.file));
        results.push(EnrolledPerson {
            name: person.name.clone(),
            accepted,
            outcome,
            feedback,
        });
        inner.emit(AppEvent::EnrollProgress(EnrollProgress {
            person: person.name.clone(),
            done: done + 1,
            total,
        }));
    }
    Ok(results)
}

fn unreadable(file: String) -> PhotoFeedback {
    PhotoFeedback {
        file,
        result: PhotoResult::Unreadable,
        faces: None,
    }
}

/// Builds the engine and checks it belongs to the project's recognition model.
fn load_engine(inner: &Arc<Inner>, store: &SqliteStore) -> Result<Box<dyn FaceEngine>, AppError> {
    let BuiltEngine { engine, .. } = inner.deps.engines.build(&EngineOptions::default())?;
    match store.active_model()? {
        Some(active) if active != engine.model_id() => return Err(AppError::model_mismatch()),
        Some(_) => {}
        None => store.set_active_model(engine.model_id())?,
    }
    Ok(engine)
}

// ----------------------------------------------------------------- process

/// Takes a database snapshot every `interval` until `done` is dropped. A failed snapshot never
/// stops the work: the person hears about it once, and the next try may work (space was freed).
fn backup_loop(inner: &Inner, project: &Project, done: &mpsc::Receiver<()>, interval: Duration) {
    let mut warned = false;
    while let Err(RecvTimeoutError::Timeout) = done.recv_timeout(interval) {
        if let Err(e) = project.store().backup_now_with(&*inner.deps.disk) {
            eprintln!("lumen: periodic backup failed: {e}");
            if !warned {
                warned = true;
                let code = AppError::from(e).code;
                inner.emit(AppEvent::BackupWarning(BackupWarning { code }));
            }
        }
    }
}

/// Forwards to the real sink, and remembers a mid-run fallback so `engine_status` stays true.
struct EngineTrackingSink {
    inner: Arc<Inner>,
}

impl EventSink for EngineTrackingSink {
    fn emit(&self, event: AppEvent) {
        if let AppEvent::EngineFallback(fallback) = &event {
            self.inner.mark_engine_fallback(&fallback.reason);
        }
        self.inner.emit(event);
    }
}

pub(super) fn process(
    inner: &Arc<Inner>,
    project: Arc<Project>,
    control: &RunControl,
    options: EngineOptions,
) -> Vec<AppEvent> {
    match process_all(inner, &project, control, options) {
        Ok(events) => events,
        Err(error) => failure(JobKind::Process, error),
    }
}

/// How a run ended, as the job thread hears it.
enum RunSignal {
    /// The engine call is wedged and cannot be cancelled: the run must be abandoned.
    Stuck,
    Done(Result<StatusCounts, StoreError>),
}

/// The folders found unreachable, shared by every attempt of one job.
#[derive(Default)]
struct Unreachable(Mutex<Vec<RootId>>);

impl Unreachable {
    /// True the first time a folder is reported.
    fn first_time(&self, root: RootId) -> bool {
        let mut seen = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if seen.contains(&root) {
            return false;
        }
        seen.push(root);
        true
    }
}

/// What one attempt (one `Runner::run`) reports to. An attempt that was given up on keeps
/// running until its stuck call returns, if it ever does: its late events are dropped.
struct AttemptSink {
    generation: usize,
    live: Arc<AtomicUsize>,
    progress: Arc<ProcessSink>,
    out: Arc<dyn EventSink>,
    roots: Arc<HashMap<RootId, (PathBuf, String)>>,
    unreachable: Arc<Unreachable>,
    signals: Mutex<mpsc::Sender<RunSignal>>,
}

impl ProgressSink for AttemptSink {
    fn emit(&self, event: ProgressEvent) {
        if self.live.load(Ordering::SeqCst) != self.generation {
            return;
        }
        match event {
            ProgressEvent::RootUnavailable { root } => {
                if self.unreachable.first_time(root)
                    && let Some((path, label)) = self.roots.get(&root)
                {
                    self.out.emit(AppEvent::RootUnavailable(RootUnavailable {
                        root_id: root.0,
                        path: path.display().to_string(),
                        label: label.clone(),
                    }));
                }
            }
            ProgressEvent::WatchdogFired {
                engine_stuck: true, ..
            } => {
                let signals = self.signals.lock().unwrap_or_else(PoisonError::into_inner);
                let _ = signals.send(RunSignal::Stuck);
            }
            other => self.progress.emit(other),
        }
    }
}

/// How long a given-up run gets to hand its photos back before the next one starts.
const SETTLE_TIMEOUT: Duration = Duration::from_secs(5);

/// Waits (briefly) until no photo is claimed any more, so the next run does not take back, by
/// its recovery step, a photo the abandoned run is still writing.
fn wait_until_settled(store: &SqliteStore) {
    let deadline = Instant::now() + SETTLE_TIMEOUT;
    while Instant::now() < deadline {
        match store.counts() {
            Ok(counts) if counts.processing == 0 => return,
            Ok(_) => thread::sleep(Duration::from_millis(5)),
            Err(_) => return,
        }
    }
}

#[allow(clippy::too_many_lines)]
fn process_all(
    inner: &Arc<Inner>,
    project: &Arc<Project>,
    control: &RunControl,
    options: EngineOptions,
) -> Result<Vec<AppEvent>, AppError> {
    let store = project.store();
    let roots: Arc<HashMap<RootId, (PathBuf, String)>> = Arc::new(
        store
            .roots()?
            .into_iter()
            .map(|r| (r.id, (r.path, r.label)))
            .collect(),
    );
    let paths: HashMap<RootId, PathBuf> = roots
        .iter()
        .map(|(id, (path, _))| (*id, path.clone()))
        .collect();
    let decoder = Arc::new(FastPhotoDecoder::new(move |id| paths.get(&id).cloned()));

    let BuiltEngine {
        mut engine,
        target,
        fallback_reason,
    } = inner.deps.engines.build(&options)?;
    check_model(store, &*engine)?;
    inner.mark_engine_ready(EngineInfo {
        target: target.clone(),
        fallback_reason: fallback_reason.clone(),
    });
    inner.emit(AppEvent::EngineReady(EngineReady {
        target,
        fallback_reason,
    }));
    inner.emit(AppEvent::ProcessState(ProcessState {
        state: inner.run_state(),
    }));

    let threads = decode_threads_for(
        thread::available_parallelism().map_or(1, usize::from),
        options.low_power.unwrap_or(false),
    );
    let config = RunConfig {
        decode_threads: threads,
        channel_capacity: threads.max(8),
        claim_batch: threads.max(4),
        photo_timeout: inner.deps.settings.photo_timeout,
    };
    let tracking: Arc<dyn EventSink> = Arc::new(EngineTrackingSink {
        inner: Arc::clone(inner),
    });
    let progress = Arc::new(ProcessSink::new(
        Arc::clone(&tracking),
        inner.deps.settings.progress_interval,
    ));
    let unreachable = Arc::new(Unreachable::default());
    let live = Arc::new(AtomicUsize::new(0));
    let awake = inner.deps.keep_awake.hold();

    let (done_tx, done_rx) = mpsc::channel::<()>();
    let backups = {
        let (inner, project) = (Arc::clone(inner), Arc::clone(project));
        let interval = inner.deps.settings.backup_interval;
        thread::Builder::new()
            .name("lumen-backups".to_owned())
            .spawn(move || backup_loop(&inner, &project, &done_rx, interval))
            .ok()
    };

    let mut generation = 0;
    let result = loop {
        let (signals_tx, signals_rx) = mpsc::channel();
        let sink = Arc::new(AttemptSink {
            generation,
            live: Arc::clone(&live),
            progress: Arc::clone(&progress),
            out: Arc::clone(&tracking),
            roots: Arc::clone(&roots),
            unreachable: Arc::clone(&unreachable),
            signals: Mutex::new(signals_tx.clone()),
        });
        // A dedicated thread: when the engine is wedged, `Runner::run` cannot return, and the
        // job must be able to walk away from it.
        let run = {
            let (project, decoder, control) =
                (Arc::clone(project), Arc::clone(&decoder), control.clone());
            thread::Builder::new()
                .name("lumen-runner".to_owned())
                .spawn(move || {
                    let outcome = Runner::run(
                        project.store(),
                        &*decoder,
                        &mut *engine,
                        &*sink,
                        &control,
                        &config,
                    );
                    let _ = signals_tx.send(RunSignal::Done(outcome));
                })
        };
        if run.is_err() {
            break Err(AppError::internal());
        }
        match signals_rx.recv() {
            Ok(RunSignal::Done(outcome)) => break outcome.map_err(AppError::from),
            // The run thread died without a word (it panicked).
            Err(_) => break Err(AppError::internal()),
            Ok(RunSignal::Stuck) => {
                // Walk away from the wedged run; its thread ends if its call ever returns.
                generation += 1;
                live.store(generation, Ordering::SeqCst);
                tracking.emit(AppEvent::EngineFallback(EngineFallback {
                    reason: "stuck".to_owned(),
                }));
                wait_until_settled(store);
                if control.state() == RunState::Stopping {
                    break store.counts().map_err(AppError::from);
                }
                let cpu = EngineOptions {
                    ep: Some(EnginePreference::Cpu),
                    ..options
                };
                match inner.deps.engines.build(&cpu) {
                    Ok(built) => {
                        if let Err(e) = check_model(store, &*built.engine) {
                            break Err(e);
                        }
                        engine = built.engine;
                    }
                    Err(e) => break Err(e),
                }
            }
        }
    };
    drop(done_tx);
    if let Some(backups) = backups {
        let _ = backups.join();
    }
    drop(awake);
    let counts = result?;
    if let Err(e) = store.backup_now_with(&*inner.deps.disk) {
        eprintln!("lumen: final backup failed: {e}");
    }
    let stopped_early = control.state() == RunState::Stopping && counts.pending > 0;
    Ok(vec![
        AppEvent::ProcessFinished(ProcessFinished {
            counts: counts.into(),
            stopped_early,
            waiting: waiting_roots(store, &unreachable, &roots, stopped_early),
        }),
        AppEvent::ProcessState(ProcessState {
            state: RunStateDto::Idle,
        }),
    ])
}

/// The project's recognition model must be the engine's.
fn check_model(store: &SqliteStore, engine: &dyn FaceEngine) -> Result<(), AppError> {
    if store
        .active_model()?
        .is_some_and(|active| active != engine.model_id())
    {
        return Err(AppError::model_mismatch());
    }
    Ok(())
}

/// The unreachable folders that still hold photos to look at.
fn waiting_roots(
    store: &SqliteStore,
    unreachable: &Unreachable,
    roots: &HashMap<RootId, (PathBuf, String)>,
    stopped_early: bool,
) -> Vec<WaitingRoot> {
    // Photos left over because the person stopped are not waiting for a drive.
    if stopped_early {
        return Vec::new();
    }
    let reported = unreachable.0.lock().unwrap_or_else(PoisonError::into_inner);
    let pending = store.pending_by_root().unwrap_or_default();
    let mut waiting: Vec<WaitingRoot> = pending
        .into_iter()
        .filter(|(root, _)| reported.contains(root))
        .filter_map(|(root, photos)| {
            let (path, label) = roots.get(&root)?;
            Some(WaitingRoot {
                root_id: root.0,
                label: label.clone(),
                path: path.display().to_string(),
                photos,
            })
        })
        .collect();
    waiting.sort_by_key(|w| w.root_id);
    waiting
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn low_power_halves_the_decode_threads_but_never_to_zero() {
        assert_eq!(decode_threads_for(16, false), 15);
        assert_eq!(decode_threads_for(16, true), 7);
        assert_eq!(decode_threads_for(8, true), 3);
        assert_eq!(decode_threads_for(2, true), 1);
        assert_eq!(decode_threads_for(1, true), 1);
    }

    #[test]
    fn decode_threads_leave_one_core_free_but_never_zero() {
        assert_eq!(default_decode_threads(16), 15);
        assert_eq!(default_decode_threads(2), 1);
        assert_eq!(default_decode_threads(1), 1);
        assert_eq!(default_decode_threads(0), 1);
    }
}
