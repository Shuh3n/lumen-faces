//! Connection setup and versioned migrations (`PRAGMA user_version`).

use std::path::Path;
use std::time::Duration;

use lumen_core::ports::StoreError;
use rusqlite::{Connection, TransactionBehavior};

use crate::backup;
use crate::error::{backend, db};

/// One schema step. `version` is the `user_version` after it is applied.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Migration {
    pub version: u32,
    pub sql: &'static str,
}

/// Schema v1 (PLAN section 4).
const V1: &str = "
CREATE TABLE meta (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
) WITHOUT ROWID;

CREATE TABLE library_roots (
    id    INTEGER PRIMARY KEY,
    path  TEXT NOT NULL,
    label TEXT NOT NULL
);

CREATE TABLE people (
    id          INTEGER PRIMARY KEY,
    name        TEXT NOT NULL,
    group_label TEXT
);

CREATE TABLE enrollment_samples (
    id         INTEGER PRIMARY KEY,
    person_id  INTEGER NOT NULL REFERENCES people(id) ON DELETE CASCADE,
    source     TEXT NOT NULL,
    embedding  BLOB NOT NULL,
    model_id   TEXT NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE TABLE photos (
    id          INTEGER PRIMARY KEY,
    content_key BLOB NOT NULL UNIQUE CHECK (length(content_key) = 32),
    root_id     INTEGER NOT NULL REFERENCES library_roots(id),
    rel_path    TEXT NOT NULL,
    status      TEXT NOT NULL CHECK (status IN
                    ('pending','processing','done','failed','missing','unsupported')),
    attempts    INTEGER NOT NULL DEFAULT 0,
    last_error  TEXT,
    updated_at  INTEGER NOT NULL
);
CREATE INDEX idx_photos_status_id ON photos(status, id);

CREATE TABLE faces (
    id        INTEGER PRIMARY KEY,
    photo_id  INTEGER NOT NULL REFERENCES photos(id) ON DELETE CASCADE,
    bbox_x    REAL NOT NULL,
    bbox_y    REAL NOT NULL,
    bbox_w    REAL NOT NULL,
    bbox_h    REAL NOT NULL,
    landmarks BLOB NOT NULL,
    det_score REAL NOT NULL,
    quality   TEXT NOT NULL CHECK (quality IN ('good','low')),
    embedding BLOB NOT NULL,
    model_id  TEXT NOT NULL
);
CREATE INDEX idx_faces_photo ON faces(photo_id);

CREATE TABLE assignments (
    face_id    INTEGER PRIMARY KEY REFERENCES faces(id) ON DELETE CASCADE,
    person_id  INTEGER REFERENCES people(id),
    score      REAL,
    source     TEXT NOT NULL CHECK (source IN
                   ('auto','review','unknown','manual','rejected')),
    decided_at INTEGER NOT NULL
);

-- Review candidates (and the best sub-threshold guess of 'unknown' faces),
-- best first. A side table keeps scores as exact REALs and stays queryable.
CREATE TABLE assignment_candidates (
    face_id   INTEGER NOT NULL REFERENCES assignments(face_id) ON DELETE CASCADE,
    rank      INTEGER NOT NULL,
    person_id INTEGER NOT NULL REFERENCES people(id),
    score     REAL NOT NULL,
    PRIMARY KEY (face_id, rank)
) WITHOUT ROWID;

CREATE TABLE assignment_history (
    id            INTEGER PRIMARY KEY,
    face_id       INTEGER NOT NULL REFERENCES faces(id) ON DELETE CASCADE,
    old_source    TEXT,
    old_person_id INTEGER,
    new_source    TEXT NOT NULL,
    new_person_id INTEGER,
    at            INTEGER NOT NULL
);
CREATE INDEX idx_assignment_history_face ON assignment_history(face_id, id);

INSERT INTO meta(key, value) VALUES ('created_at', CAST(strftime('%s','now') AS TEXT));
";

/// All migrations, in order.
pub(crate) const MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    sql: V1,
}];

/// What [`migrate`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct MigrationReport {
    pub from_version: u32,
    pub to_version: u32,
    pub backup: Option<std::path::PathBuf>,
}

/// Opens `path` with the project pragmas and verifies integrity.
pub(crate) fn open_connection(path: &Path) -> Result<Connection, StoreError> {
    let conn = Connection::open(path).map_err(db("open database"))?;
    conn.pragma_update(None, "journal_mode", "WAL")
        .map_err(db("set journal_mode"))?;
    conn.pragma_update(None, "synchronous", "NORMAL")
        .map_err(db("set synchronous"))?;
    conn.pragma_update(None, "foreign_keys", true)
        .map_err(db("set foreign_keys"))?;
    conn.busy_timeout(Duration::from_secs(5))
        .map_err(db("set busy_timeout"))?;
    let verdict: String = conn
        .query_row("PRAGMA quick_check", [], |r| r.get(0))
        .map_err(db("quick_check"))?;
    if verdict != "ok" {
        return Err(backend(format!("integrity check failed: {verdict}")));
    }
    Ok(conn)
}

/// Current `user_version`.
pub(crate) fn user_version(conn: &Connection) -> Result<u32, StoreError> {
    conn.query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(db("read user_version"))
}

fn has_user_tables(conn: &Connection) -> Result<bool, StoreError> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%')",
        [],
        |r| r.get(0),
    )
    .map_err(db("inspect schema"))
}

/// Applies every migration newer than the database, each in its own
/// transaction. An existing (non-empty) database is backed up first.
pub(crate) fn migrate(
    conn: &mut Connection,
    migrations: &[Migration],
    backups_dir: &Path,
) -> Result<MigrationReport, StoreError> {
    let from_version = user_version(conn)?;
    let latest = migrations.last().map_or(0, |m| m.version);
    if from_version > latest {
        return Err(backend(format!(
            "database schema v{from_version} is newer than this app supports (v{latest})"
        )));
    }
    let pending: Vec<&Migration> = migrations
        .iter()
        .filter(|m| m.version > from_version)
        .collect();
    let mut report = MigrationReport {
        from_version,
        to_version: from_version,
        backup: None,
    };
    if pending.is_empty() {
        return Ok(report);
    }
    if has_user_tables(conn)? {
        report.backup = Some(backup::pre_migration_backup(
            conn,
            backups_dir,
            from_version,
        )?);
    }
    for m in pending {
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db("begin migration"))?;
        tx.execute_batch(m.sql).map_err(db("apply migration"))?;
        tx.pragma_update(None, "user_version", m.version)
            .map_err(db("bump user_version"))?;
        tx.commit().map_err(db("commit migration"))?;
        report.to_version = m.version;
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db() -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = dir.path().join("project.db");
        let backups = dir.path().join("backups");
        (dir, db, backups)
    }

    fn backup_files(dir: &Path) -> Vec<String> {
        std::fs::read_dir(dir)
            .map(|rd| {
                rd.filter_map(Result::ok)
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn fresh_database_gets_latest_schema_without_backup() {
        let (_d, path, backups) = temp_db();
        let mut conn = open_connection(&path).expect("open");
        let report = migrate(&mut conn, MIGRATIONS, &backups).expect("migrate");
        assert_eq!((report.from_version, report.to_version), (0, 1));
        assert_eq!(report.backup, None);
        assert_eq!(user_version(&conn).expect("version"), 1);
        assert!(backup_files(&backups).is_empty());
        for table in [
            "meta",
            "library_roots",
            "people",
            "enrollment_samples",
            "photos",
            "faces",
            "assignments",
            "assignment_candidates",
            "assignment_history",
        ] {
            let n: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1",
                    [table],
                    |r| r.get(0),
                )
                .expect("query");
            assert_eq!(n, 1, "missing table {table}");
        }
        for index in ["idx_photos_status_id", "idx_faces_photo"] {
            let n: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name=?1",
                    [index],
                    |r| r.get(0),
                )
                .expect("query");
            assert_eq!(n, 1, "missing index {index}");
        }
    }

    #[test]
    fn opening_an_up_to_date_database_is_a_noop() {
        let (_d, path, backups) = temp_db();
        {
            let mut conn = open_connection(&path).expect("open");
            migrate(&mut conn, MIGRATIONS, &backups).expect("migrate");
        }
        let mut conn = open_connection(&path).expect("reopen");
        let report = migrate(&mut conn, MIGRATIONS, &backups).expect("migrate again");
        assert_eq!((report.from_version, report.to_version), (1, 1));
        assert_eq!(report.backup, None);
        assert!(backup_files(&backups).is_empty());
    }

    #[test]
    fn existing_v0_database_is_backed_up_before_migrating() {
        let (_d, path, backups) = temp_db();
        {
            let conn = Connection::open(&path).expect("open");
            conn.execute_batch("CREATE TABLE legacy(x); INSERT INTO legacy VALUES (42);")
                .expect("seed legacy db");
        }
        let mut conn = open_connection(&path).expect("open");
        let report = migrate(&mut conn, MIGRATIONS, &backups).expect("migrate");
        let backup = report.backup.expect("a backup must be taken");
        assert!(backup.starts_with(&backups));
        // The backup holds the pre-migration state.
        let old = Connection::open(&backup).expect("open backup");
        assert_eq!(user_version(&old).expect("version"), 0);
        let x: i64 = old
            .query_row("SELECT x FROM legacy", [], |r| r.get(0))
            .expect("legacy row");
        assert_eq!(x, 42);
        let has_meta: i64 = old
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name='meta'",
                [],
                |r| r.get(0),
            )
            .expect("query");
        assert_eq!(has_meta, 0, "backup must predate the migration");
    }

    #[test]
    fn each_migration_runs_in_a_transaction_and_failure_rolls_back() {
        let (_d, path, backups) = temp_db();
        let mut conn = open_connection(&path).expect("open");
        migrate(&mut conn, MIGRATIONS, &backups).expect("v1");
        let broken = [
            MIGRATIONS[0],
            Migration {
                version: 2,
                sql: "CREATE TABLE half_done(x); INSERT INTO no_such_table VALUES (1);",
            },
        ];
        assert!(migrate(&mut conn, &broken, &backups).is_err());
        assert_eq!(user_version(&conn).expect("version"), 1);
        let n: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name='half_done'",
                [],
                |r| r.get(0),
            )
            .expect("query");
        assert_eq!(n, 0, "failed migration must leave no partial schema");
        // A pre-migration backup of the v1 database was still taken.
        assert_eq!(backup_files(&backups).len(), 1);
    }

    #[test]
    fn newer_database_is_rejected() {
        let (_d, path, backups) = temp_db();
        let mut conn = open_connection(&path).expect("open");
        conn.pragma_update(None, "user_version", 99).expect("bump");
        let err = migrate(&mut conn, MIGRATIONS, &backups).expect_err("must refuse");
        assert!(err.to_string().contains("newer"), "{err}");
    }

    #[test]
    fn connection_uses_wal_foreign_keys_and_normal_sync() {
        let (_d, path, _b) = temp_db();
        let conn = open_connection(&path).expect("open");
        let mode: String = conn
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .expect("journal_mode");
        let fk: i64 = conn
            .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
            .expect("foreign_keys");
        let sync: i64 = conn
            .query_row("PRAGMA synchronous", [], |r| r.get(0))
            .expect("synchronous");
        assert_eq!(mode, "wal");
        assert_eq!(fk, 1);
        assert_eq!(sync, 1, "NORMAL");
    }

    #[test]
    fn garbage_file_is_rejected_on_open() {
        let (_d, path, _b) = temp_db();
        std::fs::write(&path, vec![0xAB; 4096]).expect("write garbage");
        assert!(open_connection(&path).is_err());
    }
}
