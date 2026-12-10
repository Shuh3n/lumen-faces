//! Lumen Faces SQLite adapter: project folder, single-writer lock,
//! migrations and the [`lumen_core::ports::ProjectStore`] implementation.

mod backup;
mod codec;
mod diagnostics;
mod disk;
mod error;
mod export;
mod lock;
mod project;
mod queries;
mod schema;
mod store;

pub use backup::Recovery;
pub use diagnostics::{DiagnosticsInput, build_diagnostics, diagnostics_text};
pub use disk::SystemDisk;
pub use error::ProjectError;
pub use project::{Project, ProjectPurge};
pub use store::{
    Assignment, AssignmentSource, DecisionCounts, DeletedPerson, FaceRecord, FaceRef, HistoryEntry,
    LibraryRoot, ModelSwitch, Person, PersonPhotos, PurgeReport, ScanOutcome, SqliteStore,
};
