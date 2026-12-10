//! Single-writer project lock: a `lock` file holding PID + timestamp.
//!
//! Liveness of the owning process is checked with `OpenProcess` through
//! `windows-sys` on Windows. A portable alternative (e.g. holding an OS-level
//! file lock) would not tell us *who* holds the project, and an advisory lock
//! file cannot be "taken over" safely without knowing the owner is gone; the
//! PID check is what PLAN section 6 specifies ("stale lock detected by PID").
//! On non-Windows targets we conservatively treat every PID as alive, so a
//! lock is never stolen from a running instance (the app is Windows-only).

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::error::ProjectError;

/// A lock file with no parsable PID is only considered stale after this long
/// (a younger one may be a concurrent opener still writing it).
const UNPARSABLE_GRACE: Duration = Duration::from_secs(10);

/// Holds the lock file; removes it on drop.
#[derive(Debug)]
pub(crate) struct ProjectLock {
    path: PathBuf,
}

impl ProjectLock {
    /// Creates the lock file exclusively, taking over a stale one.
    pub(crate) fn acquire(path: &Path) -> Result<Self, ProjectError> {
        match create_exclusive(path) {
            Ok(()) => return Ok(Self { path: path.into() }),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(io_err("create lock file", &e)),
        }
        let holder = read_holder(path);
        if holder.is_alive_or_recent(path) {
            return Err(ProjectError::Locked {
                pid: holder.pid,
                since: holder.since,
            });
        }
        // Stale: remove and retry once. If someone else wins the race the
        // exclusive create fails and we report `Locked`.
        fs::remove_file(path).map_err(|e| io_err("remove stale lock file", &e))?;
        match create_exclusive(path) {
            Ok(()) => Ok(Self { path: path.into() }),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Err(ProjectError::Locked {
                pid: None,
                since: None,
            }),
            Err(e) => Err(io_err("create lock file", &e)),
        }
    }
}

impl Drop for ProjectLock {
    fn drop(&mut self) {
        // Best effort: a leftover lock is detected as stale by PID next time.
        let _ = fs::remove_file(&self.path);
    }
}

fn io_err(what: &str, e: &io::Error) -> ProjectError {
    ProjectError::Io(format!("{what}: {e}"))
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn lock_body() -> String {
    format!(
        "pid={}
ts={}
",
        std::process::id(),
        now_secs()
    )
}

/// Creates the lock file exclusively *with its content already in place*.
///
/// The body is written to a private temp file first and hard-linked to the
/// lock path (atomic, and it fails if the lock exists). A process killed in
/// the middle therefore never leaves an empty lock file that would block the
/// project until the unparsable-lock grace period passes. Volumes without
/// hard links (FAT/exFAT) fall back to create-then-write.
fn create_exclusive(path: &Path) -> io::Result<()> {
    let mut tmp_name = path.file_name().unwrap_or_default().to_os_string();
    tmp_name.push(format!(".{}.tmp", std::process::id()));
    let tmp = path.with_file_name(tmp_name);
    let staged = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&tmp)?;
        file.write_all(lock_body().as_bytes())?;
        file.sync_all()
    })();
    let linked = staged.and_then(|()| fs::hard_link(&tmp, path));
    let _ = fs::remove_file(&tmp);
    match linked {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Err(e),
        Err(_) => {
            let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
            file.write_all(lock_body().as_bytes())?;
            file.sync_all()
        }
    }
}

#[derive(Debug)]
struct Holder {
    pid: Option<u32>,
    since: Option<u64>,
}

impl Holder {
    fn is_alive_or_recent(&self, path: &Path) -> bool {
        match self.pid {
            Some(pid) => pid_alive(pid),
            None => file_age(path).is_none_or(|age| age < UNPARSABLE_GRACE),
        }
    }
}

fn file_age(path: &Path) -> Option<Duration> {
    let modified = fs::metadata(path).ok()?.modified().ok()?;
    SystemTime::now().duration_since(modified).ok()
}

fn read_holder(path: &Path) -> Holder {
    let text = fs::read_to_string(path).unwrap_or_default();
    let field = |name: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(name)?.strip_prefix('='))
            .and_then(|v| v.trim().parse().ok())
    };
    Holder {
        pid: field("pid").and_then(|v: u64| u32::try_from(v).ok()),
        since: field("ts"),
    }
}

#[cfg(windows)]
fn pid_alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, GetLastError};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    const STILL_ACTIVE: u32 = 259;
    // SAFETY: plain FFI calls; the handle is checked for null and closed.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            // Access denied means the process exists but is not ours.
            return GetLastError() == ERROR_ACCESS_DENIED;
        }
        let mut code = 0u32;
        let ok = GetExitCodeProcess(handle, &mut code);
        CloseHandle(handle);
        ok == 0 || code == STILL_ACTIVE
    }
}

#[cfg(not(windows))]
fn pid_alive(_pid: u32) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A PID that cannot belong to a live process.
    const DEAD_PID: u32 = 4_294_967_000;

    fn lock_path(dir: &tempfile::TempDir) -> PathBuf {
        dir.path().join("lock")
    }

    #[test]
    fn acquire_creates_file_with_pid_and_release_removes_it() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = lock_path(&dir);
        let lock = ProjectLock::acquire(&path).expect("acquire");
        let holder = read_holder(&path);
        assert_eq!(holder.pid, Some(std::process::id()));
        assert!(holder.since.is_some());
        drop(lock);
        assert!(!path.exists());
    }

    #[test]
    fn the_lock_file_is_never_visible_empty_and_leaves_no_temp_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = lock_path(&dir);
        let _lock = ProjectLock::acquire(&path).expect("acquire");
        assert!(!fs::read_to_string(&path).expect("read").is_empty());
        let leftovers: Vec<_> = fs::read_dir(dir.path())
            .expect("list")
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(leftovers, ["lock"]);
    }

    #[test]
    fn second_acquire_fails_while_first_is_alive() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = lock_path(&dir);
        let _first = ProjectLock::acquire(&path).expect("acquire");
        match ProjectLock::acquire(&path) {
            Err(ProjectError::Locked { pid, .. }) => assert_eq!(pid, Some(std::process::id())),
            other => panic!("expected Locked, got {other:?}"),
        }
        assert!(path.exists(), "a failed acquire must not delete the lock");
    }

    #[cfg(windows)]
    #[test]
    fn stale_lock_of_dead_pid_is_taken_over() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = lock_path(&dir);
        fs::write(&path, format!("pid={DEAD_PID}\nts=1\n")).expect("write stale lock");
        let _lock = ProjectLock::acquire(&path).expect("take over");
        assert_eq!(read_holder(&path).pid, Some(std::process::id()));
    }

    #[test]
    fn recent_unparsable_lock_is_respected_old_one_is_stale() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = lock_path(&dir);
        fs::write(&path, "").expect("write empty lock");
        assert!(matches!(
            ProjectLock::acquire(&path),
            Err(ProjectError::Locked { pid: None, .. })
        ));
        let old = SystemTime::now() - Duration::from_secs(3600);
        fs::File::options()
            .write(true)
            .open(&path)
            .and_then(|f| f.set_modified(old))
            .expect("age the lock file");
        let _lock = ProjectLock::acquire(&path).expect("take over old unparsable lock");
    }
}
