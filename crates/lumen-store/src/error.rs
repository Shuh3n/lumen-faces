//! Errors of the project folder layer and SQL error mapping.

use lumen_core::ports::StoreError;

/// Failure opening or creating a project.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ProjectError {
    /// Another instance holds the project lock.
    #[error("project is locked by another instance (pid {pid:?})")]
    Locked {
        /// PID recorded in the lock file, if readable.
        pid: Option<u32>,
        /// Unix timestamp recorded in the lock file, if readable.
        since: Option<u64>,
    },
    /// The folder has no `project.db`.
    #[error("not a Lumen project: {0}")]
    NotAProject(String),
    /// `create` was called on a folder that already holds a project.
    #[error("a project already exists in {0}")]
    AlreadyExists(String),
    /// Filesystem failure.
    #[error("i/o error: {0}")]
    Io(String),
    /// Database failure (integrity check, migration, ...).
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Maps a rusqlite error into [`StoreError::Backend`] with context.
pub(crate) fn db(context: &'static str) -> impl Fn(rusqlite::Error) -> StoreError {
    move |e| StoreError::Backend(format!("{context}: {e}"))
}

/// A [`StoreError::Backend`] from a message.
pub(crate) fn backend(message: impl Into<String>) -> StoreError {
    StoreError::Backend(message.into())
}
