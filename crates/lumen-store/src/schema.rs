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

/// Schema v2 (M3 review): undoable user decisions, skip marker, enrollment
/// folder ids and idempotent enrollment samples.
///
/// Existing `assignment_history` rows keep `actor = 'auto'`, so decisions made
/// before v2 are not part of the undo stack.
const V2: &str = "
ALTER TABLE assignments ADD COLUMN skipped_at INTEGER;
CREATE INDEX idx_assignments_source ON assignments(source, person_id);

ALTER TABLE assignment_history ADD COLUMN actor TEXT NOT NULL DEFAULT 'auto'
    CHECK (actor IN ('auto', 'user'));
ALTER TABLE assignment_history ADD COLUMN undone INTEGER NOT NULL DEFAULT 0;
ALTER TABLE assignment_history ADD COLUMN old_score REAL;
ALTER TABLE assignment_history ADD COLUMN old_skipped_at INTEGER;
CREATE INDEX idx_assignment_history_user ON assignment_history(actor, undone, id);

ALTER TABLE people ADD COLUMN external_ref TEXT;
CREATE UNIQUE INDEX idx_people_external_ref ON people(external_ref)
    WHERE external_ref IS NOT NULL;

ALTER TABLE enrollment_samples ADD COLUMN content_key BLOB;
CREATE UNIQUE INDEX idx_samples_person_key ON enrollment_samples(person_id, content_key)
    WHERE content_key IS NOT NULL;
";

/// Schema v3 (M4 export): the persisted, resumable export plan.
///
/// `target_path` is relative to the run's `out_dir` and `/`-separated.
/// `fingerprint` digests everything that determines the output bytes, so a later
/// run into the same folder can skip items whose output is already there.
const V3: &str = "
CREATE TABLE export_runs (
    id          INTEGER PRIMARY KEY,
    out_dir     TEXT NOT NULL,
    options     TEXT NOT NULL,
    created_at  INTEGER NOT NULL,
    finished_at INTEGER
);
CREATE INDEX idx_export_runs_dir ON export_runs(out_dir, id);

CREATE TABLE export_items (
    id          INTEGER PRIMARY KEY,
    run_id      INTEGER NOT NULL REFERENCES export_runs(id) ON DELETE CASCADE,
    person_id   INTEGER NOT NULL REFERENCES people(id),
    kind        TEXT NOT NULL CHECK (kind IN ('file','collage','zip')),
    seq         INTEGER NOT NULL,
    target_path TEXT NOT NULL,
    payload     TEXT NOT NULL,
    fingerprint TEXT NOT NULL,
    status      TEXT NOT NULL CHECK (status IN ('pending','done','failed')),
    attempts    INTEGER NOT NULL DEFAULT 0,
    error       TEXT,
    UNIQUE (run_id, target_path)
);
CREATE INDEX idx_export_items_run_status ON export_items(run_id, status, id);
CREATE INDEX idx_export_items_target ON export_items(target_path, id);
";

/// Schema v4 (unnamed people): an export item may belong to an unnamed person
/// or to "unidentified", which are not rows of `people` (the export plan gives
/// them negative ids). The `person_id` foreign key is dropped; the table is
/// rebuilt because SQLite cannot drop a constraint in place.
const V4: &str = "
CREATE TABLE export_items_v4 (
    id          INTEGER PRIMARY KEY,
    run_id      INTEGER NOT NULL REFERENCES export_runs(id) ON DELETE CASCADE,
    person_id   INTEGER NOT NULL,
    kind        TEXT NOT NULL CHECK (kind IN ('file','collage','zip')),
    seq         INTEGER NOT NULL,
    target_path TEXT NOT NULL,
    payload     TEXT NOT NULL,
    fingerprint TEXT NOT NULL,
    status      TEXT NOT NULL CHECK (status IN ('pending','done','failed')),
    attempts    INTEGER NOT NULL DEFAULT 0,
    error       TEXT,
    UNIQUE (run_id, target_path)
);
INSERT INTO export_items_v4
    SELECT id, run_id, person_id, kind, seq, target_path, payload, fingerprint, status, attempts, error
    FROM export_items;
DROP TABLE export_items;
ALTER TABLE export_items_v4 RENAME TO export_items;
CREATE INDEX idx_export_items_run_status ON export_items(run_id, status, id);
CREATE INDEX idx_export_items_target ON export_items(target_path, id);
";

/// Schema v5 (stable letters): the letter each unnamed person was given, per
/// face. There is no foreign key on purpose: a letter must stay taken after its
/// faces are named or deleted, so it is never handed out again.
const V5: &str = "
CREATE TABLE unnamed_letters (
    face_id INTEGER PRIMARY KEY,
    letter  INTEGER NOT NULL CHECK (letter >= 0)
);
";

/// All migrations, in order.
pub(crate) const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        sql: V1,
    },
    Migration {
        version: 2,
        sql: V2,
    },
    Migration {
        version: 3,
        sql: V3,
    },
    Migration {
        version: 4,
        sql: V4,
    },
    Migration {
        version: 5,
        sql: V5,
    },
];

/// What [`migrate`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct MigrationReport {
    pub from_version: u32,
    pub to_version: u32,
    pub backup: Option<std::path::PathBuf>,
}

/// Why a database could not be opened.
#[derive(Debug)]
pub(crate) enum OpenFailure {
    /// The file is damaged (not a database, failed `quick_check`, malformed
    /// pages). Restoring a backup may help.
    Corrupt(String),
    /// Anything else (permissions, locked, ...). Restoring would not help.
    Other(StoreError),
}

fn classify(context: &'static str) -> impl Fn(rusqlite::Error) -> OpenFailure {
    move |e| match &e {
        rusqlite::Error::SqliteFailure(f, _)
            if matches!(
                f.code,
                rusqlite::ErrorCode::NotADatabase | rusqlite::ErrorCode::DatabaseCorrupt
            ) =>
        {
            OpenFailure::Corrupt(format!("{context}: {e}"))
        }
        _ => OpenFailure::Other(db(context)(e)),
    }
}

/// Opens `path` with the project pragmas and verifies integrity, telling
/// damage apart from other failures.
pub(crate) fn open_connection_classified(path: &Path) -> Result<Connection, OpenFailure> {
    let conn = Connection::open(path).map_err(classify("open database"))?;
    conn.pragma_update(None, "journal_mode", "WAL")
        .map_err(classify("set journal_mode"))?;
    conn.pragma_update(None, "synchronous", "NORMAL")
        .map_err(classify("set synchronous"))?;
    conn.pragma_update(None, "foreign_keys", true)
        .map_err(classify("set foreign_keys"))?;
    // Deleted rows (embeddings, names) are zeroed in place, not left in free pages.
    conn.pragma_update(None, "secure_delete", true)
        .map_err(classify("set secure_delete"))?;
    conn.busy_timeout(Duration::from_secs(5))
        .map_err(classify("set busy_timeout"))?;
    let verdict: String = conn
        .query_row("PRAGMA quick_check", [], |r| r.get(0))
        .map_err(classify("quick_check"))?;
    if verdict != "ok" {
        return Err(OpenFailure::Corrupt(format!(
            "integrity check failed: {verdict}"
        )));
    }
    Ok(conn)
}

/// Opens `path` with the project pragmas and verifies integrity.
pub(crate) fn open_connection(path: &Path) -> Result<Connection, StoreError> {
    open_connection_classified(path).map_err(|f| match f {
        OpenFailure::Corrupt(why) => backend(if why.starts_with("integrity check failed") {
            why
        } else {
            format!("integrity check failed: {why}")
        }),
        OpenFailure::Other(e) => e,
    })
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
        assert_eq!((report.from_version, report.to_version), (0, 5));
        assert_eq!(report.backup, None);
        assert_eq!(user_version(&conn).expect("version"), 5);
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
            "export_runs",
            "export_items",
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
        assert_eq!((report.from_version, report.to_version), (5, 5));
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
    fn a_v1_database_is_backed_up_and_upgraded_keeping_its_data() {
        let (_d, path, backups) = temp_db();
        {
            let mut conn = open_connection(&path).expect("open");
            migrate(&mut conn, &MIGRATIONS[..1], &backups).expect("v1 only");
            conn.execute_batch(
                "INSERT INTO people(id, name) VALUES (1, 'Ana');
                 INSERT INTO library_roots(id, path, label) VALUES (1, 'C:/p', 'p');
                 INSERT INTO photos(id, content_key, root_id, rel_path, status, updated_at)
                    VALUES (1, zeroblob(32), 1, 'a.jpg', 'done', 0);
                 INSERT INTO faces(id, photo_id, bbox_x, bbox_y, bbox_w, bbox_h, landmarks,
                                   det_score, quality, embedding, model_id)
                    VALUES (1, 1, 0, 0, 10, 10, x'00', 0.9, 'good', x'00', 'm');
                 INSERT INTO assignments(face_id, person_id, score, source, decided_at)
                    VALUES (1, 1, 0.9, 'manual', 5);
                 INSERT INTO assignment_history(face_id, old_source, new_source, new_person_id, at)
                    VALUES (1, NULL, 'manual', 1, 5);",
            )
            .expect("seed v1");
        }
        let mut conn = open_connection(&path).expect("reopen");
        let report = migrate(&mut conn, MIGRATIONS, &backups).expect("upgrade");
        assert_eq!((report.from_version, report.to_version), (1, 5));
        let backup = report.backup.expect("a backup must be taken");
        let old = Connection::open(&backup).expect("open backup");
        assert_eq!(user_version(&old).expect("version"), 1);
        let has_actor: i64 = old
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('assignment_history') WHERE name='actor'",
                [],
                |r| r.get(0),
            )
            .expect("query");
        assert_eq!(has_actor, 0, "the backup predates the migration");

        let (actor, undone, name): (String, i64, String) = conn
            .query_row(
                "SELECT h.actor, h.undone, p.name FROM assignment_history h, people p",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .expect("old rows survive");
        assert_eq!((actor.as_str(), undone, name.as_str()), ("auto", 0, "Ana"));
        let source: String = conn
            .query_row("SELECT source FROM assignments", [], |r| r.get(0))
            .expect("assignment survives");
        assert_eq!(source, "manual");
    }

    #[test]
    fn v2_enforces_unique_folder_ids_and_sample_keys_per_person() {
        let (_d, path, backups) = temp_db();
        let mut conn = open_connection(&path).expect("open");
        migrate(&mut conn, MIGRATIONS, &backups).expect("migrate");
        conn.execute_batch(
            "INSERT INTO people(id, name, external_ref) VALUES (1, 'A', '001'), (2, 'B', NULL), (3, 'C', NULL);",
        )
        .expect("nulls may repeat");
        assert!(
            conn.execute(
                "INSERT INTO people(name, external_ref) VALUES ('D', '001')",
                []
            )
            .is_err(),
            "a folder id identifies one person"
        );
        conn.execute_batch(
            "INSERT INTO enrollment_samples(person_id, source, embedding, model_id, created_at, content_key)
                VALUES (1, 's', x'00', 'm', 0, x'01');
             INSERT INTO enrollment_samples(person_id, source, embedding, model_id, created_at, content_key)
                VALUES (2, 's', x'00', 'm', 0, x'01');
             INSERT INTO enrollment_samples(person_id, source, embedding, model_id, created_at)
                VALUES (1, 's', x'00', 'm', 0), (1, 's', x'00', 'm', 0);",
        )
        .expect("same key for another person and keyless samples are fine");
        assert!(
            conn.execute(
                "INSERT INTO enrollment_samples(person_id, source, embedding, model_id, created_at, content_key)
                 VALUES (1, 's', x'00', 'm', 0, x'01')",
                [],
            )
            .is_err(),
            "the same file twice for one person"
        );
    }

    #[test]
    fn a_v2_database_is_backed_up_and_upgraded_keeping_its_data() {
        let (_d, path, backups) = temp_db();
        {
            let mut conn = open_connection(&path).expect("open");
            migrate(&mut conn, &MIGRATIONS[..2], &backups).expect("v2 only");
            conn.execute_batch("INSERT INTO people(id, name) VALUES (1, 'Ana');")
                .expect("seed v2");
        }
        let mut conn = open_connection(&path).expect("reopen");
        let report = migrate(&mut conn, MIGRATIONS, &backups).expect("upgrade");
        assert_eq!((report.from_version, report.to_version), (2, 5));
        let backup = report.backup.expect("a backup must be taken");
        let old = Connection::open(&backup).expect("open backup");
        assert_eq!(user_version(&old).expect("version"), 2);
        let has_export: i64 = old
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name='export_runs'",
                [],
                |r| r.get(0),
            )
            .expect("query");
        assert_eq!(has_export, 0, "the backup predates the migration");
        let name: String = conn
            .query_row("SELECT name FROM people", [], |r| r.get(0))
            .expect("old rows survive");
        assert_eq!(name, "Ana");
        conn.execute_batch(
            "INSERT INTO export_runs(id, out_dir, options, created_at) VALUES (1, 'o', '', 0);
             INSERT INTO export_items(run_id, person_id, kind, seq, target_path, payload, fingerprint, status)
                VALUES (1, 1, 'file', 0, 'Ana/a.jpg', '1', 'f', 'pending');",
        )
        .expect("v3 tables work");
        assert!(
            conn.execute(
                "INSERT INTO export_items(run_id, person_id, kind, seq, target_path, payload, fingerprint, status)
                 VALUES (1, 1, 'file', 1, 'Ana/a.jpg', '2', 'f', 'pending')",
                [],
            )
            .is_err(),
            "one item per target in a run"
        );
        assert!(
            conn.execute(
                "INSERT INTO export_items(run_id, person_id, kind, seq, target_path, payload, fingerprint, status)
                 VALUES (1, 1, 'tarball', 0, 'x', '', 'f', 'pending')",
                [],
            )
            .is_err(),
            "unknown kinds are rejected"
        );
    }

    #[test]
    fn v4_lets_export_items_belong_to_unnamed_people_and_keeps_v3_items() {
        let (_d, path, backups) = temp_db();
        {
            let mut conn = open_connection(&path).expect("open");
            migrate(&mut conn, &MIGRATIONS[..3], &backups).expect("v3 only");
            conn.execute_batch(
                "INSERT INTO people(id, name) VALUES (1, 'Ana');
                 INSERT INTO export_runs(id, out_dir, options, created_at) VALUES (1, 'o', '', 0);
                 INSERT INTO export_items(run_id, person_id, kind, seq, target_path, payload, fingerprint, status, attempts, error)
                    VALUES (1, 1, 'file', 0, 'Ana/a.jpg', '1', 'f', 'failed', 2, 'boom');",
            )
            .expect("seed v3");
            assert!(
                conn.execute(
                    "INSERT INTO export_items(run_id, person_id, kind, seq, target_path, payload, fingerprint, status)
                     VALUES (1, -2, 'file', 0, 'Persona A/a.jpg', '1', 'f', 'pending')",
                    [],
                )
                .is_err(),
                "v3 requires a real person"
            );
        }
        let mut conn = open_connection(&path).expect("reopen");
        let report = migrate(&mut conn, MIGRATIONS, &backups).expect("upgrade");
        assert_eq!((report.from_version, report.to_version), (3, 5));
        let (person, status, attempts, error): (i64, String, i64, String) = conn
            .query_row(
                "SELECT person_id, status, attempts, error FROM export_items WHERE target_path = 'Ana/a.jpg'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .expect("old item survives");
        assert_eq!(
            (person, status.as_str(), attempts, error.as_str()),
            (1, "failed", 2, "boom")
        );
        conn.execute_batch(
            "INSERT INTO export_items(run_id, person_id, kind, seq, target_path, payload, fingerprint, status)
                VALUES (1, -2, 'file', 0, 'Persona A/a.jpg', '1', 'f', 'pending');",
        )
        .expect("a synthetic person id is accepted");
        assert!(
            conn.execute(
                "INSERT INTO export_items(run_id, person_id, kind, seq, target_path, payload, fingerprint, status)
                 VALUES (1, -3, 'file', 1, 'Persona A/a.jpg', '2', 'f', 'pending')",
                [],
            )
            .is_err(),
            "one item per target in a run"
        );
        assert!(
            conn.execute(
                "INSERT INTO export_items(run_id, person_id, kind, seq, target_path, payload, fingerprint, status)
                 VALUES (1, -3, 'tarball', 1, 'x', '', 'f', 'pending')",
                [],
            )
            .is_err(),
            "unknown kinds are rejected"
        );
        assert!(
            conn.execute(
                "INSERT INTO export_items(run_id, person_id, kind, seq, target_path, payload, fingerprint, status)
                 VALUES (99, 1, 'file', 1, 'y', '', 'f', 'pending')",
                [],
            )
            .is_err(),
            "items still belong to a run"
        );
        for index in ["idx_export_items_run_status", "idx_export_items_target"] {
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
    fn v5_adds_the_letter_table_and_backs_up_a_v4_database() {
        let (_d, path, backups) = temp_db();
        {
            let mut conn = open_connection(&path).expect("open");
            migrate(&mut conn, &MIGRATIONS[..4], &backups).expect("v4 only");
        }
        let mut conn = open_connection(&path).expect("reopen");
        let report = migrate(&mut conn, MIGRATIONS, &backups).expect("upgrade");
        assert_eq!((report.from_version, report.to_version), (4, 5));
        let backup = report.backup.expect("a backup must be taken");
        let old = Connection::open(&backup).expect("open backup");
        let in_backup: i64 = old
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name='unnamed_letters'",
                [],
                |r| r.get(0),
            )
            .expect("query");
        assert_eq!(in_backup, 0, "the backup predates the migration");
        conn.execute(
            "INSERT INTO unnamed_letters(face_id, letter) VALUES (7, 0)",
            [],
        )
        .expect("a letter for a face that no longer exists is fine");
        assert!(
            conn.execute(
                "INSERT INTO unnamed_letters(face_id, letter) VALUES (8, -1)",
                [],
            )
            .is_err()
        );
    }

    #[test]
    fn each_migration_runs_in_a_transaction_and_failure_rolls_back() {
        let (_d, path, backups) = temp_db();
        let mut conn = open_connection(&path).expect("open");
        migrate(&mut conn, MIGRATIONS, &backups).expect("latest");
        let broken = [
            MIGRATIONS[0],
            MIGRATIONS[1],
            MIGRATIONS[2],
            MIGRATIONS[3],
            MIGRATIONS[4],
            Migration {
                version: 6,
                sql: "CREATE TABLE half_done(x); INSERT INTO no_such_table VALUES (1);",
            },
        ];
        assert!(migrate(&mut conn, &broken, &backups).is_err());
        assert_eq!(user_version(&conn).expect("version"), 5);
        let n: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name='half_done'",
                [],
                |r| r.get(0),
            )
            .expect("query");
        assert_eq!(n, 0, "failed migration must leave no partial schema");
        // A pre-migration backup of the v5 database was still taken.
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
