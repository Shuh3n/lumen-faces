//! Snapshots through the SQLite online backup API, and rotation.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use lumen_core::disk::{DiskSpace, ensure_free_space};
use lumen_core::ports::StoreError;
use rusqlite::backup::Backup;
use rusqlite::{Connection, OpenFlags};

use crate::error::{backend, db};

/// Rotating backups kept in `backups/`.
pub(crate) const KEEP_BACKUPS: usize = 3;
const ROTATING_PREFIX: &str = "backup-";
const PREMIGRATE_PREFIX: &str = "premigrate-";
/// Room a backup needs on top of the database size (temp file, filesystem slack).
const BACKUP_HEADROOM: u64 = 16 * 1024 * 1024;

/// A damaged database that was replaced by a backup on open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recovery {
    /// The backup the project was restored from.
    pub restored_from: PathBuf,
    /// The damaged database, kept next to the project as `project.db.corrupt-<ts>`.
    pub corrupt_copy: PathBuf,
    /// Why the original could not be opened.
    pub reason: String,
}

fn unix_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// Copies the live database into `dest` (written to a temp name, then
/// renamed, so a crash never leaves a half-written file under a real name).
pub(crate) fn snapshot(conn: &Connection, dest: &Path) -> Result<(), StoreError> {
    let tmp = dest.with_extension("db.tmp");
    let _ = fs::remove_file(&tmp);
    {
        let mut target = Connection::open(&tmp).map_err(db("open backup target"))?;
        let backup = Backup::new(conn, &mut target).map_err(db("start backup"))?;
        backup
            .run_to_completion(128, Duration::ZERO, None)
            .map_err(db("run backup"))?;
    }
    fs::rename(&tmp, dest).map_err(|e| backend(format!("finalize backup: {e}")))
}

/// A path in `dir` that does not exist yet, ordered by creation time.
fn fresh_path(dir: &Path, prefix: &str, suffix: &str) -> PathBuf {
    let mut millis = unix_millis();
    loop {
        let path = dir.join(format!("{prefix}{millis:013}{suffix}.db"));
        if !path.exists() {
            return path;
        }
        millis += 1;
    }
}

/// Takes a rotating backup and prunes old ones, keeping the last
/// [`KEEP_BACKUPS`]. Returns the new file.
pub(crate) fn rotating_backup(
    conn: &Connection,
    dir: &Path,
    disk: &dyn DiskSpace,
) -> Result<PathBuf, StoreError> {
    fs::create_dir_all(dir).map_err(|e| backend(format!("create backups dir: {e}")))?;
    ensure_free_space(disk, dir, db_size(conn)?.saturating_add(BACKUP_HEADROOM))?;
    let path = fresh_path(dir, ROTATING_PREFIX, "");
    snapshot(conn, &path)?;
    prune(dir)?;
    Ok(path)
}

/// Takes a pre-migration backup (never rotated away).
pub(crate) fn pre_migration_backup(
    conn: &Connection,
    dir: &Path,
    from_version: u32,
) -> Result<PathBuf, StoreError> {
    fs::create_dir_all(dir).map_err(|e| backend(format!("create backups dir: {e}")))?;
    let path = fresh_path(dir, PREMIGRATE_PREFIX, &format!("-from-v{from_version}"));
    snapshot(conn, &path)?;
    Ok(path)
}

/// Size of the live database in bytes.
fn db_size(conn: &Connection) -> Result<u64, StoreError> {
    let pages: i64 = conn
        .query_row("PRAGMA page_count", [], |r| r.get(0))
        .map_err(db("read page count"))?;
    let page_size: i64 = conn
        .query_row("PRAGMA page_size", [], |r| r.get(0))
        .map_err(db("read page size"))?;
    Ok(u64::try_from(pages.saturating_mul(page_size)).unwrap_or(0))
}

/// Rotating backup files, oldest first.
pub(crate) fn list_rotating(dir: &Path) -> Result<Vec<PathBuf>, StoreError> {
    list_with_prefix(dir, ROTATING_PREFIX)
}

fn list_with_prefix(dir: &Path, prefix: &str) -> Result<Vec<PathBuf>, StoreError> {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(backend(format!("read backups dir: {e}"))),
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.extension().is_some_and(|x| x == "db")
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with(prefix))
        })
        .collect();
    files.sort();
    Ok(files)
}

fn prune(dir: &Path) -> Result<(), StoreError> {
    let files = list_rotating(dir)?;
    let excess = files.len().saturating_sub(KEEP_BACKUPS);
    for old in files.into_iter().take(excess) {
        fs::remove_file(&old).map_err(|e| backend(format!("prune backup: {e}")))?;
    }
    Ok(())
}

/// True when `path` opens read-only and passes `PRAGMA quick_check`.
fn passes_quick_check(path: &Path) -> bool {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .ok()
        .and_then(|c| {
            c.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))
                .ok()
        })
        .is_some_and(|verdict| verdict == "ok")
}

/// Replaces the damaged database at `db_path` with the newest backup that
/// passes `quick_check` (rotating backups first, pre-migration ones as a last
/// resort). The damaged file and its `-wal`/`-shm` are kept next to it with a
/// `.corrupt-<timestamp>` suffix; nothing is touched when no backup is valid.
pub(crate) fn restore_newest_valid(
    db_path: &Path,
    backups_dir: &Path,
    reason: String,
) -> Result<Recovery, StoreError> {
    let mut candidates = list_rotating(backups_dir)?;
    candidates.reverse();
    let mut premigrate = list_with_prefix(backups_dir, PREMIGRATE_PREFIX)?;
    premigrate.reverse();
    candidates.extend(premigrate);
    let Some(good) = candidates.into_iter().find(|p| passes_quick_check(p)) else {
        return Err(backend(format!(
            "the project database is damaged ({reason}) and no valid backup exists"
        )));
    };

    let stamp = unix_millis();
    let name = db_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "project.db".to_owned());
    let corrupt_copy = db_path.with_file_name(format!("{name}.corrupt-{stamp}"));
    fs::rename(db_path, &corrupt_copy)
        .map_err(|e| backend(format!("set the damaged database aside: {e}")))?;
    for side in ["-wal", "-shm"] {
        let from = db_path.with_file_name(format!("{name}{side}"));
        if from.exists() {
            let to = db_path.with_file_name(format!("{name}{side}.corrupt-{stamp}"));
            fs::rename(&from, &to)
                .map_err(|e| backend(format!("set the damaged {side} file aside: {e}")))?;
        }
    }
    fs::copy(&good, db_path).map_err(|e| backend(format!("restore the backup: {e}")))?;
    Ok(Recovery {
        restored_from: good,
        corrupt_copy,
        reason,
    })
}

/// Deletes every file in the backups folder. Returns how many.
pub(crate) fn remove_all_backups(dir: &Path) -> Result<usize, StoreError> {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(backend(format!("read backups dir: {e}"))),
    };
    let mut removed = 0;
    for entry in entries.filter_map(Result::ok) {
        if entry.path().is_file() {
            fs::remove_file(entry.path()).map_err(|e| backend(format!("remove backup: {e}")))?;
            removed += 1;
        }
    }
    Ok(removed)
}

/// Deletes the `.corrupt-<ts>` leftovers of earlier recoveries. Returns how many.
pub(crate) fn remove_corrupt_copies(db_path: &Path) -> Result<usize, StoreError> {
    let (Some(dir), Some(name)) = (db_path.parent(), db_path.file_name()) else {
        return Ok(0);
    };
    let name = name.to_string_lossy().into_owned();
    let mut removed = 0;
    for entry in fs::read_dir(dir)
        .map_err(|e| backend(format!("read project dir: {e}")))?
        .filter_map(Result::ok)
    {
        let file = entry.file_name().to_string_lossy().into_owned();
        if file.starts_with(&name) && file.contains(".corrupt-") {
            fs::remove_file(entry.path())
                .map_err(|e| backend(format!("remove damaged copy: {e}")))?;
            removed += 1;
        }
    }
    Ok(removed)
}
