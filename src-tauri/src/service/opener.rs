//! Shows a folder in the system's file manager.

use std::path::Path;

use super::error::AppError;

/// Opens a folder for the person to look at. The service only calls it with a folder it
/// already checked, so an implementation does no checks of its own.
pub trait FolderOpener: Send + Sync {
    fn open(&self, dir: &Path) -> Result<(), AppError>;
}

/// Does nothing (tests).
pub struct NoOpener;

impl FolderOpener for NoOpener {
    fn open(&self, _dir: &Path) -> Result<(), AppError> {
        Ok(())
    }
}
