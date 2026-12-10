//! The bodies of the background jobs. Each takes the project handle by value (so the
//! project lock is released when it returns) and returns the events to send once the
//! job slot is free.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use lumen_core::enrollment::{
    EnrollmentStore, FolderImage, ImageFeedback, ImageOutcome, enroll_folder_person,
};
use lumen_core::ports::FaceEngine;
use lumen_core::processing::{RunConfig, RunControl, Runner};
use lumen_engine::FastPhotoDecoder;
use lumen_ingest::enrollment_folder::{EnrollmentLayout, list_images};
use lumen_ingest::scan::{ScanError, ScanSummary, hash_file, scan_root_observed};
use lumen_store::{Project, SqliteStore};

use super::Inner;
use super::engine::BuiltEngine;
use super::error::AppError;
use super::events::{
    AppEvent, EngineReady, EnrollFinished, EnrollOutcome, EnrollProgress, EnrolledPerson,
    EventSink, ExportState, JobError, PhotoFeedback, PhotoResult, ProcessFinished, ProcessState,
    ScanFinished,
};
use super::progress::{ProcessSink, ScanSink};
use super::types::{EngineInfo, EngineOptions, JobKind, RunStateDto};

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
        JobKind::Scan | JobKind::Enroll | JobKind::Match => {}
    }
    events
}

/// Decode threads: all logical cores but one, at least 1.
pub(super) fn default_decode_threads(logical_cores: usize) -> usize {
    logical_cores.saturating_sub(1).max(1)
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

/// Takes a database snapshot every `interval` until `done` is dropped.
fn backup_loop(store: &SqliteStore, done: &mpsc::Receiver<()>, interval: Duration) {
    while let Err(RecvTimeoutError::Timeout) = done.recv_timeout(interval) {
        if let Err(e) = store.backup_now() {
            eprintln!("lumen: periodic backup failed: {e}");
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
    match process_all(inner, project.store(), control, options) {
        Ok(events) => events,
        Err(error) => failure(JobKind::Process, error),
    }
}

fn process_all(
    inner: &Arc<Inner>,
    store: &SqliteStore,
    control: &RunControl,
    options: EngineOptions,
) -> Result<Vec<AppEvent>, AppError> {
    let paths: HashMap<_, _> = store.roots()?.into_iter().map(|r| (r.id, r.path)).collect();
    let decoder = FastPhotoDecoder::new(move |id| paths.get(&id).cloned());

    let BuiltEngine {
        mut engine,
        target,
        fallback_reason,
    } = inner.deps.engines.build(&options)?;
    if store
        .active_model()?
        .is_some_and(|active| active != engine.model_id())
    {
        return Err(AppError::model_mismatch());
    }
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

    let threads = default_decode_threads(thread::available_parallelism().map_or(1, usize::from));
    let config = RunConfig {
        decode_threads: threads,
        channel_capacity: threads.max(8),
        claim_batch: threads.max(4),
        ..RunConfig::default()
    };
    let tracking: Arc<dyn EventSink> = Arc::new(EngineTrackingSink {
        inner: Arc::clone(inner),
    });
    let sink = ProcessSink::new(tracking, inner.deps.settings.progress_interval);
    let awake = inner.deps.keep_awake.hold();
    let result = thread::scope(|scope| {
        let (done_tx, done_rx) = mpsc::channel::<()>();
        let interval = inner.deps.settings.backup_interval;
        scope.spawn(move || backup_loop(store, &done_rx, interval));
        let result = Runner::run(store, &decoder, &mut *engine, &sink, control, &config);
        drop(done_tx);
        result
    });
    drop(awake);
    let counts = result?;
    if let Err(e) = store.backup_now() {
        eprintln!("lumen: final backup failed: {e}");
    }
    let stopped_early =
        control.state() == lumen_core::processing::RunState::Stopping && counts.pending > 0;
    Ok(vec![
        AppEvent::ProcessFinished(ProcessFinished {
            counts: counts.into(),
            stopped_early,
        }),
        AppEvent::ProcessState(ProcessState {
            state: RunStateDto::Idle,
        }),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_threads_leave_one_core_free_but_never_zero() {
        assert_eq!(default_decode_threads(16), 15);
        assert_eq!(default_decode_threads(2), 1);
        assert_eq!(default_decode_threads(1), 1);
        assert_eq!(default_decode_threads(0), 1);
    }
}
