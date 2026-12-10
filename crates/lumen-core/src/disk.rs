//! Free-space guard: fail early, with a typed error, before a backup or an
//! export starts writing instead of half way through.

use std::io;
use std::path::Path;

/// Reports the free space of the volume holding a folder. Injectable so the
/// guard is testable without filling a real disk.
pub trait DiskSpace: Send + Sync {
    /// Bytes available to the current user on the volume holding `dir`.
    fn available_bytes(&self, dir: &Path) -> io::Result<u64>;
}

/// There is not enough room for the operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("not enough free disk space: {needed} bytes needed, {available} available")]
pub struct DiskSpaceError {
    /// Bytes the operation needs (estimate, including headroom).
    pub needed: u64,
    /// Bytes free on the target volume.
    pub available: u64,
}

/// Fails with [`DiskSpaceError`] when `dir`'s volume has less than `needed`
/// free bytes. When the free space cannot be determined the guard lets the
/// operation proceed (unknown is not low; atomic writes still protect the
/// data if the disk really fills up).
pub fn ensure_free_space(
    disk: &dyn DiskSpace,
    dir: &Path,
    needed: u64,
) -> Result<(), DiskSpaceError> {
    match disk.available_bytes(dir) {
        Ok(available) if available < needed => Err(DiskSpaceError { needed, available }),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FixedDisk;

    #[test]
    fn enough_space_passes_and_the_exact_amount_is_enough() {
        let disk = FixedDisk::with_free(1_000);
        assert_eq!(ensure_free_space(&disk, Path::new("x"), 999), Ok(()));
        assert_eq!(ensure_free_space(&disk, Path::new("x"), 1_000), Ok(()));
    }

    #[test]
    fn too_little_space_is_a_typed_error_with_both_numbers() {
        let disk = FixedDisk::with_free(1_000);
        assert_eq!(
            ensure_free_space(&disk, Path::new("x"), 1_001),
            Err(DiskSpaceError {
                needed: 1_001,
                available: 1_000
            })
        );
    }

    #[test]
    fn an_unreadable_probe_does_not_block_the_operation() {
        let disk = FixedDisk::unreadable();
        assert_eq!(ensure_free_space(&disk, Path::new("x"), u64::MAX), Ok(()));
    }
}
