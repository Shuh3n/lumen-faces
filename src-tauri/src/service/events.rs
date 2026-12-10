//! Event payloads (camelCase on the wire) and the sink the service reports to.

use serde::Serialize;
use specta::Type;

use super::error::AppError;
use super::types::{ExportCountsDto, ExportFailureDto, JobKind, PhotoCounts, RunStateDto};

/// `scan-progress`
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ScanProgress {
    /// Photo files found so far.
    pub found: usize,
    /// Files fingerprinted so far.
    pub hashed: usize,
}

/// `scan-finished`
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ScanFinished {
    pub inserted: usize,
    pub unchanged: usize,
    pub moved: usize,
    pub reappeared: usize,
    pub missing: usize,
    /// Photo files seen in total.
    pub files: usize,
    /// Files that could not be read.
    pub unreadable: usize,
    /// Labels of the photo folders that were not available (unplugged drive...).
    pub unavailable_roots: Vec<String>,
    /// Files that are a copy of another one in the project: counted once.
    pub duplicates: usize,
    /// Photos already processed whose file is no longer in its folder.
    pub stale: usize,
}

/// `enroll-progress`
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EnrollProgress {
    /// The person being (or just) enrolled.
    pub person: String,
    /// People finished so far.
    pub done: usize,
    /// People to enroll in this run.
    pub total: usize,
}

/// What happened to one reference photo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum PhotoResult {
    Accepted,
    NoFace,
    MultipleFaces,
    TooSmall,
    Unreadable,
}

/// Feedback for one reference photo.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PhotoFeedback {
    pub file: String,
    pub result: PhotoResult,
    /// Faces found, for `multipleFaces`.
    pub faces: Option<usize>,
}

/// What happened to one person folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum EnrollOutcome {
    Enrolled,
    NoUsablePhoto,
    AlreadyEnrolled,
}

/// Result for one person folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EnrolledPerson {
    pub name: String,
    pub accepted: usize,
    pub outcome: EnrollOutcome,
    pub feedback: Vec<PhotoFeedback>,
}

/// `enroll-finished`
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EnrollFinished {
    pub people: Vec<EnrolledPerson>,
}

/// `engine-ready`: the models are loaded.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EngineReady {
    /// `dml`, `cpu` (or `test`).
    pub target: String,
    /// Why the graphics card was not used, when it was expected.
    pub fallback_reason: Option<String>,
}

/// `process-progress`, at most 10 per second.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ProcessProgress {
    pub processed: usize,
    pub total: usize,
    /// Photos that could not be processed so far.
    pub failed: usize,
    pub photos_per_second: Option<f64>,
    pub eta_seconds: Option<f64>,
    /// The reason of the latest photo that failed.
    pub last_error: Option<String>,
}

/// `process-state`
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ProcessState {
    pub state: RunStateDto,
}

/// `engine-fallback`: the graphics card failed and the photo is retried on the
/// processor. Not a failure.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EngineFallback {
    pub reason: String,
}

/// `root-unavailable`: a photo folder could not be reached during the run (unplugged drive).
/// Its photos stay waiting; nothing is lost. Sent once per folder per run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RootUnavailable {
    pub root_id: i64,
    pub path: String,
    pub label: String,
}

/// `backup-warning`: the safety copy of the project could not be made (disk full...).
/// Sent once per run; the work itself carries on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BackupWarning {
    /// `no_space` or `files`.
    pub code: String,
}

/// `process-finished`
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ProcessFinished {
    pub counts: PhotoCounts,
    /// True when it was stopped before every photo was done.
    pub stopped_early: bool,
    /// Photo folders that could not be reached, with the photos that wait for them.
    pub waiting: Vec<WaitingRoot>,
}

/// Photos waiting for a drive to be connected.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct WaitingRoot {
    pub root_id: i64,
    pub label: String,
    pub path: String,
    pub photos: usize,
}

/// `export-progress`, at most 10 per second.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ExportProgress {
    /// Files made so far (a resumed export starts above zero).
    pub done: usize,
    /// Files in the whole export.
    pub total: usize,
    /// Files that could not be made so far.
    pub failed: usize,
    /// The person whose files were made last.
    pub person_name: Option<String>,
    pub eta_seconds: Option<f64>,
}

/// `export-state`: pause, resume and stop of an export.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ExportState {
    pub state: RunStateDto,
}

/// `export-finished`: the export ended, completed or not.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ExportFinished {
    pub counts: ExportCountsDto,
    /// Stopped on request before every file was made: it can be continued.
    pub stopped: bool,
    /// Where the files were saved.
    pub out_dir: String,
    /// What could not be saved, grouped; at most a screenful.
    pub failures: Vec<ExportFailureDto>,
}

/// `job-error`: a background job could not run or had to give up.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct JobError {
    pub job: JobKind,
    pub error: AppError,
}

/// Everything the service can tell the outside world.
#[derive(Clone, Debug, PartialEq)]
pub enum AppEvent {
    ScanProgress(ScanProgress),
    ScanFinished(ScanFinished),
    EnrollProgress(EnrollProgress),
    EnrollFinished(EnrollFinished),
    EngineReady(EngineReady),
    ProcessProgress(ProcessProgress),
    ProcessState(ProcessState),
    EngineFallback(EngineFallback),
    ProcessFinished(ProcessFinished),
    ExportProgress(ExportProgress),
    ExportState(ExportState),
    ExportFinished(ExportFinished),
    JobError(JobError),
    RootUnavailable(RootUnavailable),
    BackupWarning(BackupWarning),
}

/// Receives the service's events. The Tauri adapter forwards them to the window;
/// tests record them.
pub trait EventSink: Send + Sync {
    fn emit(&self, event: AppEvent);
}
