//! Lumen Faces SQLite adapter: project folder, single-writer lock,
//! migrations and the [`lumen_core::ports::ProjectStore`] implementation.

mod backup;
mod codec;
mod error;
mod export;
mod lock;
mod project;
mod queries;
mod schema;
mod store;

pub use error::ProjectError;
pub use project::Project;
pub use store::{
    Assignment, AssignmentSource, DecisionCounts, FaceRecord, HistoryEntry, LibraryRoot, Person,
    PersonPhotos, ScanOutcome, SqliteStore,
};
