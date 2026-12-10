//! The real free-space probe (`GetDiskFreeSpaceExW` on Windows).

use std::io;
use std::path::{Path, PathBuf};

use lumen_core::disk::DiskSpace;

/// Asks the operating system how much room the volume of a folder has.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemDisk;

/// The folder itself or its nearest ancestor that exists (an output folder
/// is often created only when the export starts).
fn nearest_existing(dir: &Path) -> PathBuf {
    let mut cur = dir.to_path_buf();
    while !cur.exists() {
        if !cur.pop() {
            break;
        }
    }
    if cur.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        cur
    }
}

impl DiskSpace for SystemDisk {
    #[cfg(windows)]
    fn available_bytes(&self, dir: &Path) -> io::Result<u64> {
        use std::os::windows::ffi::OsStrExt;

        use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

        let abs = std::path::absolute(nearest_existing(dir))?;
        let wide: Vec<u16> = abs.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut free_to_caller: u64 = 0;
        // SAFETY: `wide` is NUL-terminated and outlives the call; the out
        // pointer is valid for writes; the other two out pointers may be null.
        let ok = unsafe {
            GetDiskFreeSpaceExW(
                wide.as_ptr(),
                &mut free_to_caller,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(free_to_caller)
        }
    }

    #[cfg(not(windows))]
    fn available_bytes(&self, dir: &Path) -> io::Result<u64> {
        let _ = nearest_existing(dir);
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "free space probe is only implemented on Windows",
        ))
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn the_real_probe_reports_a_plausible_amount_even_for_a_folder_not_created_yet() {
        let dir = tempfile::tempdir().expect("tempdir");
        let free = SystemDisk
            .available_bytes(&dir.path().join("not/created/yet"))
            .expect("probe");
        assert!(free > 0);
    }
}
