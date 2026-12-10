//! Export use-case vocabulary and storage port (M4).
//!
//! The export of a project is a persisted *plan*: a run with one item per
//! file to produce (a copied/linked photo, a collage sheet, a zip). The plan
//! lives in the project database so a killed export resumes where it stopped.
//! Pure: planning and execution (filesystem, images) live in `lumen-export`;
//! the adapters implement [`ExportStore`].

use std::path::PathBuf;

use crate::content_key::ContentKey;
use crate::ids::{PersonId, PhotoId, RootId};
use crate::ports::StoreError;

/// An item that failed this many times is not retried automatically anymore.
pub const EXPORT_MAX_ATTEMPTS: u32 = 3;

/// Identifies an export run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExportRunId(pub i64);

impl std::fmt::Display for ExportRunId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// What an export item produces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ExportKind {
    /// One original photo in the person's folder (hardlink or copy).
    File,
    /// One collage sheet (JPEG).
    Collage,
    /// One zip archive (or one part of a split archive).
    Zip,
}

impl ExportKind {
    /// Stable database / log representation.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Collage => "collage",
            Self::Zip => "zip",
        }
    }

    /// Inverse of [`ExportKind::as_str`].
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "file" => Some(Self::File),
            "collage" => Some(Self::Collage),
            "zip" => Some(Self::Zip),
            _ => None,
        }
    }
}

/// State of an export item.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ExportStatus {
    /// Still to do.
    Pending,
    /// Written (atomically) and verified present.
    Done,
    /// Failed; see the item's error and attempts.
    Failed,
}

impl ExportStatus {
    /// Stable database representation.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Done => "done",
            Self::Failed => "failed",
        }
    }

    /// Inverse of [`ExportStatus::as_str`].
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "pending" => Some(Self::Pending),
            "done" => Some(Self::Done),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }
}

/// A photo that may be exported for a person: it holds at least one face
/// decided `Auto` or `Manual` for them (never Review/Unknown/Rejected).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportPhoto {
    /// The photo.
    pub photo_id: PhotoId,
    /// Identity of its content.
    pub content_key: ContentKey,
    /// Library root.
    pub root_id: RootId,
    /// Path relative to the root.
    pub rel_path: String,
}

/// An item to insert when a run is created.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewExportItem {
    /// Whose output it is.
    pub person: PersonId,
    /// What it produces.
    pub kind: ExportKind,
    /// Position inside the person's items of this kind (stable order).
    pub seq: u32,
    /// Output path relative to the run's output folder, `/`-separated.
    pub target_path: String,
    /// What to write: adapter-defined, but fully determined at plan time.
    pub payload: String,
    /// Digest of everything that determines the output bytes. An equal digest
    /// on an existing target of an earlier run means "nothing to redo".
    pub fingerprint: String,
    /// Already produced by an earlier run (planned as `Done`).
    pub already_done: bool,
}

/// An export run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportRun {
    /// Row id.
    pub id: ExportRunId,
    /// Output folder as given by the user.
    pub out_dir: String,
    /// Canonical options text (see `lumen-export`).
    pub options: String,
    /// Unix seconds.
    pub created_at: i64,
    /// Unix seconds; `None` while items remain.
    pub finished_at: Option<i64>,
}

/// A persisted export item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportItem {
    /// Row id (execution order).
    pub id: i64,
    /// Its run.
    pub run: ExportRunId,
    /// Whose output it is.
    pub person: PersonId,
    /// What it produces.
    pub kind: ExportKind,
    /// Position inside the person's items of this kind.
    pub seq: u32,
    /// Output path relative to the run's output folder.
    pub target_path: String,
    /// What to write.
    pub payload: String,
    /// Output digest, see [`NewExportItem::fingerprint`].
    pub fingerprint: String,
    /// State.
    pub status: ExportStatus,
    /// Committed failures so far.
    pub attempts: u32,
    /// Last error, if any.
    pub error: Option<String>,
}

/// Items of a run per status.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ExportCounts {
    /// Still to do.
    pub pending: usize,
    /// Written.
    pub done: usize,
    /// Failed.
    pub failed: usize,
}

impl ExportCounts {
    /// All items of the run.
    pub fn total(&self) -> usize {
        self.pending + self.done + self.failed
    }
}

/// The synthetic person of the faces nobody could identify. Synthetic people (the unnamed ones
/// and this one) have negative ids and are never rows of `people`.
pub const UNIDENTIFIED_PERSON: PersonId = PersonId(-1);

/// Export persistence. Single-writer semantics are guaranteed by the project
/// lock, so there is no claim state: execution walks `pending` items in id
/// order and every write is atomic.
pub trait ExportStore: Send + Sync {
    /// Every person as `(id, display name)`, by id.
    fn export_people(&self) -> Result<Vec<(PersonId, String)>, StoreError>;

    /// Photos with at least one face confirmed (`Auto` or `Manual`) for
    /// `person`, each once, by photo id.
    fn exportable_photos(&self, person: PersonId) -> Result<Vec<ExportPhoto>, StoreError>;

    /// Folder of every library root.
    fn export_root_paths(&self) -> Result<Vec<(RootId, PathBuf)>, StoreError>;

    /// The unfinished run for the same output folder and options, if any.
    fn open_export_run(
        &self,
        out_dir: &str,
        options: &str,
    ) -> Result<Option<ExportRun>, StoreError>;

    /// Digest of the newest `Done` item with this target in earlier runs
    /// into the same output folder.
    fn previous_export_fingerprint(
        &self,
        out_dir: &str,
        target_path: &str,
    ) -> Result<Option<String>, StoreError>;

    /// Creates a run with its items in one transaction (all or nothing) and
    /// closes older unfinished runs of the same output folder as superseded.
    fn create_export_run(
        &self,
        out_dir: &str,
        options: &str,
        items: Vec<NewExportItem>,
    ) -> Result<ExportRun, StoreError>;

    /// Failed items with fewer than [`EXPORT_MAX_ATTEMPTS`] attempts go back
    /// to `Pending`. Returns how many.
    fn retry_failed_export_items(&self, run: ExportRunId) -> Result<usize, StoreError>;

    /// The next `limit` pending items with id greater than `after`, ascending.
    fn pending_export_items(
        &self,
        run: ExportRunId,
        after: Option<i64>,
        limit: usize,
    ) -> Result<Vec<ExportItem>, StoreError>;

    /// `Pending -> Done`.
    fn mark_export_item_done(&self, item: i64) -> Result<(), StoreError>;

    /// `Pending -> Failed`, recording the reason and counting the attempt.
    fn mark_export_item_failed(&self, item: i64, error: &str) -> Result<(), StoreError>;

    /// Items per status.
    fn export_counts(&self, run: ExportRunId) -> Result<ExportCounts, StoreError>;

    /// Every item of a run, in id order (inspection and tests).
    fn export_items(&self, run: ExportRunId) -> Result<Vec<ExportItem>, StoreError>;

    /// Stamps the run as finished.
    fn finish_export_run(&self, run: ExportRunId) -> Result<(), StoreError>;
}

/// Progress notifications of an export, for the UI or CLI.
#[derive(Clone, Debug, PartialEq)]
pub enum ExportEvent {
    /// The plan is ready (new, or resumed from an earlier interrupted run).
    Planned {
        /// The run.
        run: ExportRunId,
        /// Items in the whole plan.
        total: usize,
        /// Items already done before this call.
        done: usize,
        /// The run continues an interrupted one.
        resumed: bool,
    },
    /// An item was written.
    ItemDone {
        /// Whose output.
        person: PersonId,
        /// Their display name.
        person_name: String,
        /// What was produced.
        kind: ExportKind,
        /// Items done in the whole plan.
        done: usize,
        /// Items in the whole plan.
        total: usize,
    },
    /// An item failed (it is retried on the next run, up to
    /// [`EXPORT_MAX_ATTEMPTS`] times).
    ItemFailed {
        /// Whose output.
        person: PersonId,
        /// Their display name.
        person_name: String,
        /// What was being produced.
        kind: ExportKind,
        /// Human-readable reason (never contains image data).
        reason: String,
        /// Items done in the whole plan.
        done: usize,
        /// Items in the whole plan.
        total: usize,
    },
    /// The run ended (completed, failed items left, or stopped on request).
    Finished {
        /// The run.
        run: ExportRunId,
        /// Final counts.
        counts: ExportCounts,
        /// Stopped on request before the plan was exhausted.
        stopped: bool,
    },
}

/// Receives export events. May be called from the exporting thread only, but
/// must be `Sync` so a UI can share it.
pub trait ExportSink: Send + Sync {
    /// Delivers one event.
    fn emit(&self, event: ExportEvent);

    /// Diagnostic hook: the item's bytes are fully staged in `<target>.partial`
    /// (collages and zips) or about to be linked/copied (photos); the next step
    /// publishes it under its final name. Does nothing by default; crash tests
    /// stall here to be killed with a partial file on disk.
    fn item_staged(&self, _item: &ExportItem) {}

    /// Diagnostic hook: the item is published under its final name but not yet
    /// marked `done` in the database (the other crash window).
    fn item_published(&self, _item: &ExportItem) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_and_statuses_round_trip_through_their_text() {
        for k in [ExportKind::File, ExportKind::Collage, ExportKind::Zip] {
            assert_eq!(ExportKind::parse(k.as_str()), Some(k));
        }
        for s in [
            ExportStatus::Pending,
            ExportStatus::Done,
            ExportStatus::Failed,
        ] {
            assert_eq!(ExportStatus::parse(s.as_str()), Some(s));
        }
        assert_eq!(ExportKind::parse("nope"), None);
        assert_eq!(ExportStatus::parse(""), None);
    }

    #[test]
    fn counts_total_adds_every_status() {
        let c = ExportCounts {
            pending: 1,
            done: 2,
            failed: 3,
        };
        assert_eq!(c.total(), 6);
    }
}
