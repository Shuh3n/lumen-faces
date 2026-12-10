//! Ports: traits implemented by adapters (decoder, engine, store, UI sink).

use crate::face::{AnalyzedFace, Embedding, FaceQuality};
use crate::ids::{FaceId, PersonId, PhotoId, RootId};
use crate::matching::{Gallery, MatchDecision};
use crate::photo::{Photo, TransitionError};

/// Where a photo lives; the adapter resolves it to a real path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhotoLocation {
    /// Library root.
    pub root_id: RootId,
    /// Path relative to the root.
    pub rel_path: String,
}

/// RGB8 image, already EXIF-oriented and downscaled by the adapter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodedImage {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `width * height * 3` bytes, row-major RGB.
    pub rgb: Vec<u8>,
}

/// Why a photo could not be decoded.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DecodeError {
    /// File does not exist (moved, deleted) while its root is reachable.
    #[error("file not found")]
    NotFound,
    /// The whole library root is unreachable (drive unplugged, folder moved).
    /// The photo is not missing: it waits until the root is back or remapped.
    #[error("library root unavailable")]
    RootUnavailable,
    /// Format not supported (HEIC, RAW, ...).
    #[error("unsupported format: {0}")]
    Unsupported(String),
    /// File is damaged.
    #[error("corrupt file: {0}")]
    Corrupt(String),
    /// Other I/O failure.
    #[error("i/o error: {0}")]
    Io(String),
}

/// Decodes photos. Called concurrently from several worker threads.
pub trait PhotoDecoder: Send + Sync {
    /// Whether the library root can be reached right now. The runner asks after a decode
    /// call blocked past the watchdog limit, to tell a dead drive (the photo waits) from a
    /// photo that simply cannot be read (the photo fails). It may itself block; the runner
    /// does not wait for it for long. By default every root is reachable.
    fn root_reachable(&self, _root: RootId) -> bool {
        true
    }

    /// Decodes the photo at `location`.
    fn decode(&self, location: &PhotoLocation) -> Result<DecodedImage, DecodeError>;
}

/// Inference failure.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum EngineError {
    /// The GPU device was lost; the engine may need rebuilding or a CPU fallback.
    #[error("device lost: {0}")]
    DeviceLost(String),
    /// Any other failure.
    #[error("engine error: {0}")]
    Other(String),
}

/// Detects, aligns and embeds faces. Used from a single inference thread.
pub trait FaceEngine: Send {
    /// Returns all faces found in `image`.
    fn analyze(&mut self, image: &DecodedImage) -> Result<Vec<AnalyzedFace>, EngineError>;
    /// Identifier of the model; stored per face to detect model changes.
    fn model_id(&self) -> &str;

    /// Tries to get the engine working again after [`EngineError::DeviceLost`]
    /// (rebuild sessions, fall back to CPU). The runner retries the failing
    /// image once when this returns `Ok`. By default an engine cannot recover.
    fn recover(&mut self, reason: &str) -> Result<(), EngineError> {
        Err(EngineError::Other(format!(
            "engine cannot recover from: {reason}"
        )))
    }
}

/// Persistence failure.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum StoreError {
    /// Unknown photo id.
    #[error("photo {0} not found")]
    PhotoNotFound(PhotoId),
    /// Status transition not allowed.
    #[error(transparent)]
    Transition(#[from] TransitionError),
    /// Not enough free disk space for the operation (backup, export).
    #[error(transparent)]
    LowDiskSpace(#[from] crate::disk::DiskSpaceError),
    /// Adapter-specific failure (I/O, SQL, ...).
    #[error("store backend error: {0}")]
    Backend(String),
}

/// Photo counts per status.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StatusCounts {
    /// Waiting.
    pub pending: usize,
    /// In flight.
    pub processing: usize,
    /// Done.
    pub done: usize,
    /// Gave up.
    pub failed: usize,
    /// File missing.
    pub missing: usize,
    /// Unsupported format.
    pub unsupported: usize,
}

impl StatusCounts {
    /// Total number of photos.
    pub fn total(&self) -> usize {
        self.pending + self.processing + self.done + self.failed + self.missing + self.unsupported
    }
}

/// Queue and persistence operations.
///
/// Methods take `&self` and implementations must be `Sync`: the runner calls
/// the store from a feeder thread (claims) and a writer thread (results). The
/// SQLite adapter is expected to serialize access internally.
pub trait ProjectStore: Send + Sync {
    /// Startup recovery: every `Processing` photo goes back to `Pending`
    /// (attempts unchanged). Returns how many were recovered.
    fn recover_in_flight(&self) -> Result<usize, StoreError>;

    /// Atomically moves up to `n` `Pending` photos with id greater than
    /// `after` (ascending id order) to `Processing` and returns them.
    ///
    /// The cursor lets one run walk the queue once, so a photo that just
    /// failed is retried on the next run, not immediately in a hot loop.
    fn claim_next(&self, after: Option<PhotoId>, n: usize) -> Result<Vec<Photo>, StoreError>;

    /// Stores the faces of a photo and moves it `Processing -> Done`, atomically.
    fn complete(
        &self,
        photo_id: PhotoId,
        faces: Vec<AnalyzedFace>,
        model_id: &str,
    ) -> Result<(), StoreError>;

    /// Applies the `Fail` transition and records the reason.
    fn fail(&self, photo_id: PhotoId, reason: &str) -> Result<(), StoreError>;

    /// Hands a claimed photo back (`Processing -> Pending`, attempts
    /// unchanged): used when the photo cannot be judged yet, for example while
    /// its library root is unplugged.
    fn release(&self, photo_id: PhotoId) -> Result<(), StoreError>;

    /// `Processing -> Missing`.
    fn mark_missing(&self, photo_id: PhotoId) -> Result<(), StoreError>;

    /// `Processing -> Unsupported`, recording the reason.
    fn mark_unsupported(&self, photo_id: PhotoId, reason: &str) -> Result<(), StoreError>;

    /// Photo counts per status.
    fn counts(&self) -> Result<StatusCounts, StoreError>;

    /// Creates a person.
    fn add_person(&self, name: &str, group: Option<&str>) -> Result<PersonId, StoreError>;

    /// Records an enrollment sample for a person.
    fn add_enrollment_sample(
        &self,
        person: PersonId,
        embedding: &Embedding,
        source: &str,
    ) -> Result<(), StoreError>;

    /// All enrollment samples, grouped by person.
    fn gallery(&self) -> Result<Gallery, StoreError>;

    /// Faces eligible for (re)matching: those without a manual decision.
    fn faces_for_matching(&self) -> Result<Vec<(FaceId, Embedding, FaceQuality)>, StoreError>;

    /// Saves automatic decisions. Must never overwrite a manual decision.
    fn save_decisions(&self, decisions: Vec<(FaceId, MatchDecision)>) -> Result<(), StoreError>;
}

/// Progress notifications for the UI or CLI.
#[derive(Clone, Debug, PartialEq)]
pub enum ProgressEvent {
    /// A run began with this many pending photos.
    Started {
        /// Pending photos at start.
        total: usize,
    },
    /// A photo was processed.
    PhotoDone {
        /// The photo.
        id: PhotoId,
        /// Faces found.
        faces: usize,
    },
    /// A photo did not complete (failed, missing, unsupported).
    PhotoFailed {
        /// The photo.
        id: PhotoId,
        /// Human-readable reason.
        reason: String,
    },
    /// The runner noticed a pause request and stopped claiming.
    Paused,
    /// The runner resumed claiming.
    Resumed,
    /// The run ended (completed or stopped).
    Finished {
        /// Counts at the end.
        counts: StatusCounts,
    },
    /// The engine lost its device; the runner is trying to recover it.
    EngineFallback {
        /// Why.
        reason: String,
    },
    /// A library root could not be reached, so its photos stay pending
    /// (not missing, not failed). Emitted once per root per run.
    RootUnavailable {
        /// The unreachable root.
        root: RootId,
    },
    /// The per-photo watchdog fired: analyzing `photo` took longer than
    /// `timeout`. The photo was failed as `timed out`. If `engine_stuck` is
    /// true the engine call has not returned either, so the runner stopped
    /// claiming work: the host should abandon this run, rebuild the engine
    /// (for example on the CPU) and start a new run.
    WatchdogFired {
        /// The photo that timed out.
        photo: PhotoId,
        /// The configured per-photo timeout.
        timeout: std::time::Duration,
        /// The engine call is still blocked after a further grace period.
        engine_stuck: bool,
    },
}

/// Receives progress events. Called from several threads.
pub trait ProgressSink: Send + Sync {
    /// Delivers one event.
    fn emit(&self, event: ProgressEvent);
}
