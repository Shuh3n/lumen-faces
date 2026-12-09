//! Snapshots through the SQLite online backup API, and rotation.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use lumen_core::ports::StoreError;
use rusqlite::Connection;
use rusqlite::backup::Backup;

use crate::error::{backend, db};

/// Rotating backups kept in `backups/`.
pub(crate) const KEEP_BACKUPS: usize = 3;
const ROTATING_PREFIX: &str = "backup-";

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
pub(crate) fn rotating_backup(conn: &Connection, dir: &Path) -> Result<PathBuf, StoreError> {
    fs::create_dir_all(dir).map_err(|e| backend(format!("create backups dir: {e}")))?;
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
    let path = fresh_path(dir, "premigrate-", &format!("-from-v{from_version}"));
    snapshot(conn, &path)?;
    Ok(path)
}

/// Rotating backup files, oldest first.
pub(crate) fn list_rotating(dir: &Path) -> Result<Vec<PathBuf>, StoreError> {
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
                    .is_some_and(|n| n.starts_with(ROTATING_PREFIX))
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
