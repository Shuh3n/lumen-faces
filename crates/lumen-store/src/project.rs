//! The project folder: layout, single-writer lock and the open store.
//!
//! ```text
//! <name>.lumen/
//!   project.db  (+ -wal / -shm)
//!   backups/  cache/faces/  exports/  logs/
//!   lock
//! ```

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::backup::Recovery;
use crate::error::ProjectError;
use crate::lock::ProjectLock;
use crate::store::{PurgeReport, SqliteStore};

const DB_FILE: &str = "project.db";
const LOCK_FILE: &str = "lock";
const THUMBS_DIR: &str = "cache/faces";
const SUBDIRS: [&str; 4] = ["backups", "cache/faces", "exports", "logs"];

/// An open project: holds the lock for as long as it lives.
#[derive(Debug)]
pub struct Project {
    // Field order is drop order: the connection closes (checkpointing the
    // WAL) before the lock is released.
    store: SqliteStore,
    dir: PathBuf,
    recovery: Option<Recovery>,
    lock: Mutex<Option<ProjectLock>>,
}

/// What [`Project::purge_biometrics`] removed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProjectPurge {
    /// Database side: faces, samples, backups.
    pub store: PurgeReport,
    /// Cached face thumbnails deleted.
    pub thumbnails_removed: usize,
}

fn io_err(what: &str, e: &std::io::Error) -> ProjectError {
    ProjectError::Io(format!("{what}: {e}"))
}

fn ensure_layout(dir: &Path) -> Result<(), ProjectError> {
    for sub in SUBDIRS {
        fs::create_dir_all(dir.join(sub)).map_err(|e| io_err(&format!("create {sub}"), &e))?;
    }
    Ok(())
}

/// Deletes everything inside `dir` (files and subfolders), keeping `dir`.
fn clear_dir(dir: &Path) -> Result<usize, ProjectError> {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(io_err("read thumbnail cache", &e)),
    };
    let mut removed = 0;
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.is_dir() {
            removed += clear_dir(&path)?;
            fs::remove_dir(&path).map_err(|e| io_err("remove thumbnail folder", &e))?;
        } else {
            fs::remove_file(&path).map_err(|e| io_err("remove thumbnail", &e))?;
            removed += 1;
        }
    }
    Ok(removed)
}

impl Project {
    /// Creates a new project folder (and parents). Fails if it already holds
    /// a project.
    pub fn create(dir: &Path) -> Result<Self, ProjectError> {
        if dir.join(DB_FILE).exists() {
            return Err(ProjectError::AlreadyExists(dir.display().to_string()));
        }
        ensure_layout(dir)?;
        Self::open_inner(dir)
    }

    /// Opens an existing project, taking the single-writer lock.
    pub fn open(dir: &Path) -> Result<Self, ProjectError> {
        if !dir.join(DB_FILE).is_file() {
            return Err(ProjectError::NotAProject(dir.display().to_string()));
        }
        ensure_layout(dir)?;
        Self::open_inner(dir)
    }

    fn open_inner(dir: &Path) -> Result<Self, ProjectError> {
        let lock = ProjectLock::acquire(&dir.join(LOCK_FILE))?;
        let (store, recovery) =
            SqliteStore::open_recovering(&dir.join(DB_FILE), &dir.join("backups"))?;
        Ok(Self {
            store,
            dir: dir.to_owned(),
            recovery,
            lock: Mutex::new(Some(lock)),
        })
    }

    /// Set when the database was damaged and a backup was restored on open
    /// (show the user "we restored your project from a backup from <time>").
    pub fn recovery(&self) -> Option<&Recovery> {
        self.recovery.as_ref()
    }

    /// Privacy purge (PLAN section 9), irreversible: deletes every embedding,
    /// enrollment sample, decision, face thumbnail and every backup copy of
    /// them, then compacts the database. Keeps the photo list, the people's
    /// names, the library roots and all exported files.
    pub fn purge_biometrics(&self) -> Result<ProjectPurge, ProjectError> {
        let store = self.store.purge_biometrics()?;
        let thumbnails_removed = clear_dir(&self.dir.join(THUMBS_DIR))?;
        Ok(ProjectPurge {
            store,
            thumbnails_removed,
        })
    }

    /// Lets go of the project now, whoever else still holds a handle on it: the store stops
    /// answering (so a thread that was abandoned while stuck cannot write later) and the lock
    /// is released. Without this the lock would last as long as the slowest handle.
    /// Idempotent.
    pub fn release(&self) {
        self.store.close();
        let lock = self
            .lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        drop(lock);
    }

    /// The project's store.
    pub fn store(&self) -> &SqliteStore {
        &self.store
    }

    /// The project folder.
    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

#[cfg(test)]
mod tests {
    use lumen_core::ports::ProjectStore;

    use super::*;

    #[test]
    fn create_builds_the_layout_and_open_reads_it_back() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("Camp.lumen");
        {
            let project = Project::create(&path).expect("create");
            project.store().add_person("Ana", None).expect("person");
            assert_eq!(project.dir(), path);
        }
        for sub in ["backups", "cache/faces", "exports", "logs"] {
            assert!(path.join(sub).is_dir(), "{sub}");
        }
        assert!(path.join("project.db").is_file());
        assert!(!path.join("lock").exists(), "lock released on drop");
        let reopened = Project::open(&path).expect("open");
        assert_eq!(reopened.store().people().expect("people").len(), 1);
    }

    #[test]
    fn create_refuses_an_existing_project_and_open_a_plain_folder() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert!(matches!(
            Project::open(dir.path()),
            Err(ProjectError::NotAProject(_))
        ));
        let path = dir.path().join("p.lumen");
        drop(Project::create(&path).expect("create"));
        assert!(matches!(
            Project::create(&path),
            Err(ProjectError::AlreadyExists(_))
        ));
    }

    #[test]
    fn release_frees_the_lock_and_stops_the_store_while_a_handle_lives() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("p.lumen");
        let held = Project::create(&path).expect("create");
        held.release();
        assert!(!path.join("lock").exists(), "lock released at once");
        assert!(held.store().people().is_err(), "the old handle is fenced");
        held.release(); // idempotent
        let again = Project::open(&path).expect("open while the old handle lives");
        assert!(again.store().people().is_ok());
    }

    #[test]
    fn second_open_fails_while_the_first_is_alive() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("p.lumen");
        let first = Project::create(&path).expect("create");
        assert!(matches!(
            Project::open(&path),
            Err(ProjectError::Locked { .. })
        ));
        drop(first);
        Project::open(&path).expect("open after release");
    }

    #[cfg(windows)]
    #[test]
    fn stale_lock_from_a_dead_process_is_taken_over() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("p.lumen");
        drop(Project::create(&path).expect("create"));
        fs::write(path.join("lock"), "pid=4294967000\nts=1\n").expect("plant stale lock");
        let project = Project::open(&path).expect("take over stale lock");
        drop(project);
        assert!(!path.join("lock").exists());
    }
}
