//! Export errors. Messages name paths and reasons, never image contents.

use lumen_core::ports::StoreError;

/// Why an export (or one item of it) failed.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ExportError {
    /// The project database failed.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The output volume is too full; nothing was written and the run stays resumable.
    #[error(transparent)]
    LowDiskSpace(#[from] lumen_core::disk::DiskSpaceError),
    /// A filesystem operation failed.
    #[error("{context}: {message}")]
    Io {
        /// What was being done (includes the path).
        context: String,
        /// The OS error text.
        message: String,
    },
    /// A source photo could not be decoded for a collage.
    #[error("cannot read photo {path}: {message}")]
    Decode {
        /// The photo.
        path: String,
        /// Why.
        message: String,
    },
    /// Rendering a collage failed.
    #[error("cannot render collage: {0}")]
    Render(String),
    /// Anything that violates an invariant (bad options text, zip too big, ...).
    #[error("{0}")]
    Invalid(String),
}

impl ExportError {
    /// Wraps an I/O error with what was being done.
    pub fn io(context: impl Into<String>, error: &std::io::Error) -> Self {
        Self::Io {
            context: context.into(),
            message: error.to_string(),
        }
    }
}
