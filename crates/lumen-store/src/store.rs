//! `SqliteStore`: the SQLite adapter for the `ProjectStore` port, plus the
//! inherent operations the CLI needs (roots, scanning, decisions, backups).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use lumen_core::calibration::LabeledScores;
use lumen_core::content_key::ContentKey;
use lumen_core::disk::DiskSpace;
use lumen_core::enrollment::EnrollmentStore;
use lumen_core::face::{AnalyzedFace, BoundingBox, Detection, Embedding, FaceQuality};
use lumen_core::ids::{FaceId, PersonId, PhotoId, RootId};
use lumen_core::matching::{Gallery, MatchDecision, MatchPolicy};
use lumen_core::photo::{Photo, PhotoEvent, PhotoStatus, transition};
use lumen_core::ports::{ProjectStore, StatusCounts, StoreError};
use lumen_core::review::{
    Candidate, DecisionKind, GalleryItem, GalleryPage, ReviewItem, ReviewPage, ReviewStore,
    UserDecision,
};
use lumen_core::unnamed::{GroupingFace, GroupingStore, LetterStore};
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, Transaction, TransactionBehavior, params};

use crate::codec::{
    blob_to_f32s, blob_to_landmarks, f32s_to_blob, landmarks_to_blob, parse_quality, parse_status,
    quality_str, status_str,
};
use crate::disk::SystemDisk;
use crate::error::{backend, db};
use crate::{backup, queries as q, schema};

// ------------------------------------------------------------ public types

/// How a decision was made; mirrors `assignments.source`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssignmentSource {
    /// Confident automatic match.
    Auto,
    /// Waiting for a human (candidates stored).
    Review,
    /// No plausible match.
    Unknown,
    /// A human picked the person.
    Manual,
    /// A human said "none of the above / not this person".
    Rejected,
}

impl AssignmentSource {
    fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Review => "review",
            Self::Unknown => "unknown",
            Self::Manual => "manual",
            Self::Rejected => "rejected",
        }
    }

    fn parse(s: &str) -> Result<Self, StoreError> {
        Ok(match s {
            "auto" => Self::Auto,
            "review" => Self::Review,
            "unknown" => Self::Unknown,
            "manual" => Self::Manual,
            "rejected" => Self::Rejected,
            other => return Err(backend(format!("unknown assignment source {other:?}"))),
        })
    }

    fn kind(self) -> DecisionKind {
        match self {
            Self::Auto => DecisionKind::Auto,
            Self::Review => DecisionKind::Review,
            Self::Unknown => DecisionKind::Unknown,
            Self::Manual => DecisionKind::Manual,
            Self::Rejected => DecisionKind::Rejected,
        }
    }

    /// Human decisions are never overwritten by automatic matching.
    fn is_human(self) -> bool {
        matches!(self, Self::Manual | Self::Rejected)
    }
}

/// Current decision of a face.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Assignment {
    /// How it was decided.
    pub source: AssignmentSource,
    /// The person, for `Auto` and `Manual`.
    pub person: Option<PersonId>,
    /// Best score at decision time, if any.
    pub score: Option<f32>,
}

/// One row of `assignment_history` (enables undo).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HistoryEntry {
    /// Row id; later entries have larger ids.
    pub id: i64,
    /// Decision before the change; `None` for the first decision.
    pub old: Option<(AssignmentSource, Option<PersonId>)>,
    /// Decision after the change.
    pub new: (AssignmentSource, Option<PersonId>),
    /// Unix seconds.
    pub at: i64,
}

/// What a scan found for one file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanOutcome {
    /// New photo, queued as `Pending`.
    Inserted,
    /// Known photo at the same place.
    Unchanged,
    /// Known photo at a new path or root; location updated.
    Moved,
    /// A `Missing` photo found again; back to `Pending`.
    Reappeared,
    /// Same content as a known photo whose file is still where it was: a
    /// copy, not a move. Nothing is stored, so each photo is processed once.
    Duplicate,
}

/// A library root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LibraryRoot {
    /// Row id.
    pub id: RootId,
    /// Current folder.
    pub path: PathBuf,
    /// Display label.
    pub label: String,
}

/// A known person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    /// Row id.
    pub id: PersonId,
    /// Display name.
    pub name: String,
    /// Optional group (cabin, team, ...).
    pub group: Option<String>,
}

/// How many faces hold each kind of decision.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DecisionCounts {
    /// Confident automatic matches.
    pub auto: usize,
    /// Waiting for a human.
    pub review: usize,
    /// No plausible match.
    pub unknown: usize,
    /// Assigned by a human.
    pub manual: usize,
    /// Rejected by a human.
    pub rejected: usize,
}

/// A person with the number of photos assigned to them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonPhotos {
    /// The person.
    pub person: Person,
    /// Photos with at least one automatically assigned face of this person.
    pub auto_photos: usize,
    /// Photos with at least one manually assigned face of this person.
    pub manual_photos: usize,
}

/// Where a face is: enough to cut its thumbnail without any in-memory index.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FaceRef {
    /// The face.
    pub face_id: FaceId,
    /// Its photo.
    pub photo_id: PhotoId,
    /// Its box in the (oriented, downscaled) photo.
    pub bbox: BoundingBox,
    /// Position among the faces of the photo, by id (0-based).
    pub index_in_photo: usize,
}

/// What [`SqliteStore::purge_biometrics`] removed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PurgeReport {
    /// Face rows (embeddings, boxes, landmarks) deleted.
    pub faces: usize,
    /// Enrollment samples deleted.
    pub enrollment_samples: usize,
    /// Backup files deleted (they hold the same embeddings).
    pub backups_removed: usize,
    /// Damaged-database copies deleted.
    pub corrupt_copies_removed: usize,
    /// A fresh backup of the cleaned database was taken (it can fail, for
    /// example on a full disk; the purge itself is done either way).
    pub fresh_backup: bool,
}

/// What [`SqliteStore::switch_model`] did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModelSwitch {
    /// Faces of other models deleted (with their decisions and history).
    pub faces_deleted: usize,
    /// Finished photos queued again so the new model embeds them.
    pub photos_requeued: usize,
}

/// What [`SqliteStore::delete_person`] removed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DeletedPerson {
    /// Enrollment samples deleted.
    pub samples: usize,
    /// Face decisions deleted (assigned to them, or listing them as a candidate).
    /// Those faces are undecided again: re-run matching.
    pub decisions: usize,
    /// A fresh backup (without the person) replaced the old ones.
    pub fresh_backup: bool,
}

/// A persisted face.
#[derive(Clone, Debug, PartialEq)]
pub struct FaceRecord {
    /// Row id.
    pub id: FaceId,
    /// Owning photo.
    pub photo_id: PhotoId,
    /// Detection, embedding and quality.
    pub face: AnalyzedFace,
    /// Model that produced it.
    pub model_id: String,
}

// ---------------------------------------------------------------- helpers

pub(crate) fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// Lets domain-level decode failures travel through rusqlite row closures.
pub(crate) fn conv(e: &StoreError) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        0,
        Type::Text,
        Box::new(std::io::Error::other(e.to_string())),
    )
}

fn photo_from_row(row: &Row<'_>) -> rusqlite::Result<Photo> {
    let key: Vec<u8> = row.get(1)?;
    let key: [u8; 32] = key
        .try_into()
        .map_err(|_| conv(&backend("content_key is not 32 bytes")))?;
    let status: String = row.get(4)?;
    Ok(Photo {
        id: PhotoId(row.get(0)?),
        content_key: ContentKey::from_bytes(key),
        root_id: RootId(row.get(2)?),
        rel_path: row.get(3)?,
        status: parse_status(&status).map_err(|e| conv(&e))?,
        attempts: row.get(5)?,
        last_error: row.get(6)?,
    })
}

fn read_state(conn: &Connection, id: PhotoId) -> Result<(PhotoStatus, u32), StoreError> {
    let row: Option<(String, u32)> = conn
        .query_row(q::PHOTO_STATE, [id.0], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()
        .map_err(db("read photo state"))?;
    let (status, attempts) = row.ok_or(StoreError::PhotoNotFound(id))?;
    Ok((parse_status(&status)?, attempts))
}

/// Applies `event` through the core state machine and persists the result.
fn apply_event(
    conn: &Connection,
    id: PhotoId,
    event: PhotoEvent,
    error: Option<&str>,
) -> Result<(), StoreError> {
    let (status, attempts) = read_state(conn, id)?;
    let (next, attempts) = transition(status, attempts, event)?;
    conn.execute(
        q::PHOTO_SET_STATUS,
        params![id.0, status_str(next), attempts, error, now()],
    )
    .map_err(db("update photo status"))?;
    Ok(())
}

fn active_model_of(conn: &Connection) -> Result<Option<String>, StoreError> {
    conn.query_row(q::META_GET, [q::ACTIVE_MODEL_KEY], |r| r.get(0))
        .optional()
        .map_err(db("read active model"))
}

/// The first model to appear becomes active, and untagged enrollment samples
/// (made before any model was known) are attributed to it.
fn adopt_model_if_unset(conn: &Connection, model_id: &str) -> Result<(), StoreError> {
    let inserted = conn
        .execute(q::META_INSERT_IF_ABSENT, [q::ACTIVE_MODEL_KEY, model_id])
        .map_err(db("adopt active model"))?;
    if inserted > 0 {
        conn.execute(q::SAMPLES_ADOPT_UNTAGGED, [model_id])
            .map_err(db("tag enrollment samples"))?;
    }
    Ok(())
}

/// Fills the temp table of keys seen by a scan.
fn load_seen(conn: &Connection, seen: &HashSet<ContentKey>) -> Result<(), StoreError> {
    conn.execute(q::SEEN_CREATE, [])
        .map_err(db("create scan table"))?;
    conn.execute(q::SEEN_CLEAR, [])
        .map_err(db("clear scan table"))?;
    let mut add = conn
        .prepare(q::SEEN_ADD)
        .map_err(db("prepare scan insert"))?;
    for key in seen {
        add.execute([key.as_bytes().as_slice()])
            .map_err(db("record seen key"))?;
    }
    Ok(())
}

/// Is the file a photo row points at still on disk?
fn location_exists(conn: &Connection, photo: &Photo) -> bool {
    conn.query_row(q::ROOT_PATH, [photo.root_id.0], |r| r.get::<_, String>(0))
        .optional()
        .ok()
        .flatten()
        .is_some_and(|root| Path::new(&root).join(&photo.rel_path).is_file())
}

fn embedding_from_blob(blob: &[u8]) -> Result<Embedding, StoreError> {
    Embedding::from_normalized(blob_to_f32s(blob)?)
        .map_err(|e| backend(format!("corrupt embedding: {e}")))
}

pub(crate) fn to_i64(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

type Encoded = (
    AssignmentSource,
    Option<PersonId>,
    Option<f32>,
    Vec<(PersonId, f32)>,
);

fn encode(decision: &MatchDecision) -> Encoded {
    match decision {
        MatchDecision::Auto { person, score } => {
            (AssignmentSource::Auto, Some(*person), Some(*score), vec![])
        }
        MatchDecision::Review { candidates } => (
            AssignmentSource::Review,
            None,
            candidates.first().map(|c| c.1),
            candidates.clone(),
        ),
        MatchDecision::Unknown { best } => (
            AssignmentSource::Unknown,
            None,
            best.map(|b| b.1),
            best.iter().copied().collect(),
        ),
    }
}

fn current_assignment(conn: &Connection, face: FaceId) -> Result<Option<Assignment>, StoreError> {
    let row: Option<(String, Option<i64>, Option<f64>)> = conn
        .query_row(q::ASSIGNMENT_GET, [face.0], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()
        .map_err(db("read assignment"))?;
    row.map(|(source, person, score)| {
        Ok(Assignment {
            source: AssignmentSource::parse(&source)?,
            person: person.map(PersonId),
            score: score.map(|s| s as f32),
        })
    })
    .transpose()
}

/// Writes one assignment plus its candidates, and a history row when the
/// effective decision (source, person) changed.
fn write_assignment(
    conn: &Connection,
    face: FaceId,
    (source, person, score, candidates): Encoded,
) -> Result<(), StoreError> {
    let old = current_assignment(conn, face)?;
    let at = now();
    conn.execute(
        q::ASSIGNMENT_UPSERT,
        params![
            face.0,
            person.map(|p| p.0),
            score.map(f64::from),
            source.as_str(),
            at
        ],
    )
    .map_err(db("write assignment"))?;
    conn.execute(q::CANDIDATES_CLEAR, [face.0])
        .map_err(db("clear candidates"))?;
    for (rank, (candidate, score)) in candidates.iter().enumerate() {
        conn.execute(
            q::CANDIDATE_INSERT,
            params![face.0, to_i64(rank), candidate.0, f64::from(*score)],
        )
        .map_err(db("write candidate"))?;
    }
    let changed = old.is_none_or(|o| (o.source, o.person) != (source, person));
    if changed {
        conn.execute(
            q::HISTORY_INSERT,
            params![
                face.0,
                old.map(|o| o.source.as_str()),
                old.and_then(|o| o.person).map(|p| p.0),
                source.as_str(),
                person.map(|p| p.0),
                at
            ],
        )
        .map_err(db("write history"))?;
    }
    Ok(())
}

/// An assignment row with its skip marker.
#[derive(Clone, Copy)]
struct FullAssignment {
    source: AssignmentSource,
    person: Option<PersonId>,
    score: Option<f32>,
    skipped_at: Option<i64>,
}

fn full_assignment(conn: &Connection, face: FaceId) -> Result<Option<FullAssignment>, StoreError> {
    type Row = (String, Option<i64>, Option<f64>, Option<i64>);
    let row: Option<Row> = conn
        .query_row(q::ASSIGNMENT_GET_FULL, [face.0], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })
        .optional()
        .map_err(db("read assignment"))?;
    row.map(|(source, person, score, skipped_at)| {
        Ok(FullAssignment {
            source: AssignmentSource::parse(&source)?,
            person: person.map(PersonId),
            score: score.map(|s| s as f32),
            skipped_at,
        })
    })
    .transpose()
}

fn exists(conn: &Connection, sql: &str, id: i64, what: &str) -> Result<(), StoreError> {
    let found: Option<i64> = conn
        .query_row(sql, [id], |r| r.get(0))
        .optional()
        .map_err(db("check existence"))?;
    found
        .map(|_| ())
        .ok_or_else(|| backend(format!("{what} {id} not found")))
}

fn insert_user_history(
    conn: &Connection,
    face: FaceId,
    old: Option<FullAssignment>,
    new_source: AssignmentSource,
    new_person: Option<PersonId>,
    at: i64,
) -> Result<(), StoreError> {
    conn.execute(
        q::USER_HISTORY_INSERT,
        params![
            face.0,
            old.map(|o| o.source.as_str()),
            old.and_then(|o| o.person).map(|p| p.0),
            new_source.as_str(),
            new_person.map(|p| p.0),
            at,
            old.and_then(|o| o.score).map(f64::from),
            old.and_then(|o| o.skipped_at),
        ],
    )
    .map_err(db("write history"))?;
    Ok(())
}

/// Applies a user decision. Candidates are left untouched so the queue,
/// candidate scores and undo keep their information.
fn user_decide(conn: &Connection, face: FaceId, decision: UserDecision) -> Result<(), StoreError> {
    exists(conn, q::FACE_EXISTS, face.0, "face")?;
    let old = full_assignment(conn, face)?;
    let at = now();
    let (source, person, score) = match decision {
        UserDecision::Confirm(person) => {
            exists(conn, q::PERSON_EXISTS, person.0, "person")?;
            if old.is_some_and(|o| o.source == AssignmentSource::Manual && o.person == Some(person))
            {
                return Ok(());
            }
            let score = match old {
                Some(o) if o.source == AssignmentSource::Auto && o.person == Some(person) => {
                    o.score
                }
                _ => conn
                    .query_row(q::CANDIDATE_SCORE, params![face.0, person.0], |r| {
                        r.get::<_, f64>(0)
                    })
                    .optional()
                    .map_err(db("read candidate score"))?
                    .map(|s| s as f32),
            };
            (AssignmentSource::Manual, Some(person), score)
        }
        UserDecision::Reject => {
            if old.is_some_and(|o| o.source == AssignmentSource::Rejected) {
                return Ok(());
            }
            (AssignmentSource::Rejected, None, old.and_then(|o| o.score))
        }
        UserDecision::Skip => {
            let Some(o) = old else {
                return Ok(());
            };
            let queued = matches!(
                o.source,
                AssignmentSource::Review | AssignmentSource::Unknown
            );
            if !queued || o.skipped_at.is_some() {
                return Ok(());
            }
            conn.execute(q::ASSIGNMENT_SET_SKIPPED, params![face.0, at])
                .map_err(db("mark skipped"))?;
            return insert_user_history(conn, face, old, o.source, o.person, at);
        }
    };
    conn.execute(
        q::ASSIGNMENT_USER_UPSERT,
        params![
            face.0,
            person.map(|p| p.0),
            score.map(f64::from),
            source.as_str(),
            at,
            None::<i64>
        ],
    )
    .map_err(db("write assignment"))?;
    insert_user_history(conn, face, old, source, person, at)
}

fn bbox_from_row(r: &Row<'_>, first: usize) -> rusqlite::Result<BoundingBox> {
    Ok(BoundingBox {
        x: r.get::<_, f64>(first)? as f32,
        y: r.get::<_, f64>(first + 1)? as f32,
        width: r.get::<_, f64>(first + 2)? as f32,
        height: r.get::<_, f64>(first + 3)? as f32,
    })
}

fn count(conn: &Connection, sql: &str, params: impl rusqlite::Params) -> Result<usize, StoreError> {
    let n: i64 = conn
        .query_row(sql, params, |r| r.get(0))
        .map_err(db("count rows"))?;
    Ok(usize::try_from(n).unwrap_or(0))
}

fn parse_thresholds(text: &str) -> Result<MatchPolicy, StoreError> {
    let parts: Vec<f32> = text
        .split(',')
        .map(|p| p.parse::<f32>())
        .collect::<Result<_, _>>()
        .map_err(|_| backend(format!("corrupt thresholds {text:?}")))?;
    let [t_high, t_low, margin] = parts[..] else {
        return Err(backend(format!("corrupt thresholds {text:?}")));
    };
    MatchPolicy::new(t_high, t_low, margin)
        .map_err(|_| backend(format!("corrupt thresholds {text:?}")))
}

// ------------------------------------------------------------------ store

/// SQLite-backed project store. `Send + Sync`: the connection sits behind a
/// mutex, which also serializes the runner's feeder and writer threads.
#[derive(Debug)]
pub struct SqliteStore {
    conn: Mutex<Connection>,
    /// Set by [`SqliteStore::close`]: every later call fails instead of touching the database.
    closed: AtomicBool,
    db_path: PathBuf,
    backups_dir: PathBuf,
}

impl SqliteStore {
    /// Opens (creating if needed) the database at `db_path`: pragmas,
    /// integrity check, then migrations (backing up an existing database
    /// into `backups_dir` first).
    ///
    /// A damaged database is an error here; [`SqliteStore::open_recovering`]
    /// restores a backup instead.
    pub fn open(db_path: &Path, backups_dir: &Path) -> Result<Self, StoreError> {
        let mut conn = schema::open_connection(db_path)?;
        schema::migrate(&mut conn, schema::MIGRATIONS, backups_dir)?;
        Ok(Self {
            conn: Mutex::new(conn),
            closed: AtomicBool::new(false),
            db_path: db_path.to_owned(),
            backups_dir: backups_dir.to_owned(),
        })
    }

    /// Like [`SqliteStore::open`], but when the database file is damaged it
    /// opens the newest backup that passes `quick_check` instead: the damaged
    /// file is kept as `<db>.corrupt-<timestamp>` and the returned
    /// [`backup::Recovery`] says what happened. Failures that are not damage
    /// (permissions, a newer schema) are returned untouched.
    pub fn open_recovering(
        db_path: &Path,
        backups_dir: &Path,
    ) -> Result<(Self, Option<backup::Recovery>), StoreError> {
        match schema::open_connection_classified(db_path) {
            Ok(mut conn) => {
                schema::migrate(&mut conn, schema::MIGRATIONS, backups_dir)?;
                Ok((
                    Self {
                        conn: Mutex::new(conn),
                        closed: AtomicBool::new(false),
                        db_path: db_path.to_owned(),
                        backups_dir: backups_dir.to_owned(),
                    },
                    None,
                ))
            }
            Err(schema::OpenFailure::Other(e)) => Err(e),
            Err(schema::OpenFailure::Corrupt(reason)) => {
                let recovery = backup::restore_newest_valid(db_path, backups_dir, reason)?;
                let store = Self::open(db_path, backups_dir)?;
                Ok((store, Some(recovery)))
            }
        }
    }

    /// Stops this store for good: the WAL is folded into the database and every later call
    /// (from any thread still holding the store, such as an abandoned run) fails with a
    /// backend error instead of writing. Used when the project is closed, so that nothing
    /// can touch the database once another instance may have taken the project over.
    pub fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        if let Ok(conn) = self.conn.lock() {
            let _ = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
        }
    }

    fn conn(&self) -> Result<MutexGuard<'_, Connection>, StoreError> {
        if self.closed.load(Ordering::SeqCst) {
            return Err(backend("the project is closed"));
        }
        self.conn
            .lock()
            .map_err(|_| backend("database mutex poisoned"))
    }

    /// Runs `f` on the connection (reads).
    pub(crate) fn read<T>(
        &self,
        f: impl FnOnce(&Connection) -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        let conn = self.conn()?;
        f(&conn)
    }

    /// Runs `f` inside one `IMMEDIATE` transaction; commits on `Ok`, rolls
    /// back on `Err`.
    pub(crate) fn write<T>(
        &self,
        f: impl FnOnce(&Transaction<'_>) -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        let mut conn = self.conn()?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db("begin transaction"))?;
        let out = f(&tx)?;
        tx.commit().map_err(db("commit transaction"))?;
        Ok(out)
    }

    // ---- model

    /// The model whose faces and samples matching uses, if one is set.
    pub fn active_model(&self) -> Result<Option<String>, StoreError> {
        self.read(active_model_of)
    }

    /// Sets the active model. Faces and samples of other models stay stored
    /// but are invisible to matching until re-embedded.
    pub fn set_active_model(&self, model_id: &str) -> Result<(), StoreError> {
        self.write(|tx| {
            let previous = active_model_of(tx)?;
            tx.execute(q::META_SET, [q::ACTIVE_MODEL_KEY, model_id])
                .map_err(db("set active model"))?;
            if previous.is_none() {
                tx.execute(q::SAMPLES_ADOPT_UNTAGGED, [model_id])
                    .map_err(db("tag enrollment samples"))?;
            }
            Ok(())
        })
    }

    /// Model change (PLAN section 6): makes `model_id` the active model,
    /// deletes every face embedded by another model and queues those photos
    /// again, so the next run re-embeds them. Faces (and their decisions,
    /// manual ones included, which cascade) of the old model are discarded:
    /// ask the user first. Enrollment samples of the old model are kept but
    /// stop taking part in matching; the host must enroll the people again
    /// with the new engine. Photos with no faces are left alone.
    pub fn switch_model(&self, model_id: &str) -> Result<ModelSwitch, StoreError> {
        self.write(|tx| {
            tx.execute(q::META_SET, [q::ACTIVE_MODEL_KEY, model_id])
                .map_err(db("set active model"))?;
            let faces_deleted = count(tx, q::FACES_COUNT_OTHER_MODEL, [model_id])?;
            let photos_requeued = tx
                .execute(q::PHOTOS_REQUEUE_OTHER_MODEL, params![model_id, now()])
                .map_err(db("requeue photos"))?;
            tx.execute(q::FACES_DELETE_OTHER_MODEL, [model_id])
                .map_err(db("delete faces of the old model"))?;
            Ok(ModelSwitch {
                faces_deleted,
                photos_requeued,
            })
        })
    }

    // ---- roots

    /// Registers a library root.
    pub fn add_root(&self, path: &Path, label: &str) -> Result<RootId, StoreError> {
        self.write(|tx| {
            tx.execute(q::ROOT_INSERT, params![path.to_string_lossy(), label])
                .map_err(db("add root"))?;
            Ok(RootId(tx.last_insert_rowid()))
        })
    }

    /// All roots, by id.
    pub fn roots(&self) -> Result<Vec<LibraryRoot>, StoreError> {
        self.read(|conn| {
            let mut stmt = conn.prepare(q::ROOTS_ALL).map_err(db("list roots"))?;
            stmt.query_map([], |r| {
                Ok(LibraryRoot {
                    id: RootId(r.get(0)?),
                    path: PathBuf::from(r.get::<_, String>(1)?),
                    label: r.get(2)?,
                })
            })
            .map_err(db("list roots"))?
            .collect::<Result<_, _>>()
            .map_err(db("read roots"))
        })
    }

    /// Points a root at a new folder (drive letter changed, folder moved).
    pub fn remap_root(&self, id: RootId, new_path: &Path) -> Result<(), StoreError> {
        self.write(|tx| {
            let n = tx
                .execute(q::ROOT_REMAP, params![id.0, new_path.to_string_lossy()])
                .map_err(db("remap root"))?;
            if n == 0 {
                return Err(backend(format!("root {id} not found")));
            }
            Ok(())
        })
    }

    /// Forgets a photo folder: the folder itself and every photo registered from it, with their
    /// faces and decisions (they go with the photo). The files on disk are never touched.
    /// Returns how many photos were forgotten.
    pub fn remove_root(&self, id: RootId) -> Result<usize, StoreError> {
        self.write(|tx| {
            exists(tx, q::ROOT_EXISTS, id.0, "root")?;
            let photos = count(tx, q::ROOT_PHOTOS_COUNT, [id.0])?;
            tx.execute(q::ROOT_PHOTOS_DELETE, [id.0])
                .map_err(db("delete root photos"))?;
            tx.execute(q::ROOT_DELETE, [id.0])
                .map_err(db("delete root"))?;
            Ok(photos)
        })
    }

    /// Forgets one reference photo of a person (found by its content). The photo file is not
    /// touched. Returns whether there was such a photo.
    pub fn remove_enrollment_sample(
        &self,
        person: PersonId,
        key: &ContentKey,
    ) -> Result<bool, StoreError> {
        self.write(|tx| {
            let removed = tx
                .execute(
                    q::SAMPLE_DELETE_BY_KEY,
                    params![person.0, key.as_bytes().as_slice()],
                )
                .map_err(db("delete enrollment sample"))?;
            Ok(removed > 0)
        })
    }

    /// The folder of a root.
    pub fn root_path(&self, id: RootId) -> Result<PathBuf, StoreError> {
        self.read(|conn| {
            conn.query_row(q::ROOT_PATH, [id.0], |r| r.get::<_, String>(0))
                .optional()
                .map_err(db("read root path"))?
                .map(PathBuf::from)
                .ok_or_else(|| backend(format!("root {id} not found")))
        })
    }

    // ---- scanning

    /// Registers a scanned file. Identity is the content key, so a renamed
    /// or moved file is recognized, and a `Missing` photo that shows up again
    /// goes back to `Pending`.
    pub fn upsert_scanned_photo(
        &self,
        root: RootId,
        rel_path: &str,
        key: ContentKey,
    ) -> Result<ScanOutcome, StoreError> {
        self.write(|tx| {
            let existing = tx
                .query_row(q::PHOTO_BY_KEY, [key.as_bytes().as_slice()], photo_from_row)
                .optional()
                .map_err(db("look up photo by key"))?;
            let Some(photo) = existing else {
                tx.execute(
                    q::PHOTO_INSERT,
                    params![key.as_bytes().as_slice(), root.0, rel_path, now()],
                )
                .map_err(db("insert photo"))?;
                return Ok(ScanOutcome::Inserted);
            };
            let moved = photo.root_id != root || photo.rel_path != rel_path;
            if moved && photo.status != PhotoStatus::Missing && location_exists(tx, &photo) {
                // The known file is still where it was: this is a second copy.
                return Ok(ScanOutcome::Duplicate);
            }
            if moved {
                tx.execute(
                    q::PHOTO_RELOCATE,
                    params![photo.id.0, root.0, rel_path, now()],
                )
                .map_err(db("relocate photo"))?;
            }
            if photo.status == PhotoStatus::Missing {
                apply_event(tx, photo.id, PhotoEvent::Found, None)?;
                return Ok(ScanOutcome::Reappeared);
            }
            Ok(if moved {
                ScanOutcome::Moved
            } else {
                ScanOutcome::Unchanged
            })
        })
    }

    /// After a full scan of `root`: flags `Pending` photos of that root whose
    /// content key was not seen as `Missing`. Returns how many.
    ///
    /// Only `Pending` is flagged: the core state machine allows `NotFound`
    /// from `Pending` and `Processing` only, and `Processing` is never
    /// touched here. `Done`/`Failed` photos keep their status (their faces
    /// are already stored; re-queuing them would duplicate faces).
    pub fn mark_missing_except(
        &self,
        root: RootId,
        seen: &HashSet<ContentKey>,
    ) -> Result<usize, StoreError> {
        self.write(|tx| {
            load_seen(tx, seen)?;
            let n = tx
                .execute(q::PHOTOS_MARK_MISSING_UNSEEN, params![root.0, now()])
                .map_err(db("flag missing photos"))?;
            tx.execute(q::SEEN_CLEAR, [])
                .map_err(db("clear scan table"))?;
            Ok(n)
        })
    }

    /// After a complete scan of `root`: how many `Done` photos of that root
    /// were not seen (their files are gone).
    ///
    /// Decision: a finished photo keeps its status. Its faces, decisions and
    /// thumbnails are already stored and the review/gallery screens keep
    /// working; only exporting its original fails, one clear item error. It is
    /// counted here so the UI can say "N photos are no longer on disk". If the
    /// file returns (or a copy shows up), the scan relocates the same row.
    pub fn count_stale_done(
        &self,
        root: RootId,
        seen: &HashSet<ContentKey>,
    ) -> Result<usize, StoreError> {
        self.write(|tx| {
            load_seen(tx, seen)?;
            let n = count(tx, q::PHOTOS_DONE_NOT_SEEN, [root.0])?;
            tx.execute(q::SEEN_CLEAR, [])
                .map_err(db("clear scan table"))?;
            Ok(n)
        })
    }

    /// Photos still waiting to be processed, per root (roots with none are left out).
    /// After a finished run these are the photos whose folder was not reachable.
    pub fn pending_by_root(&self) -> Result<Vec<(RootId, usize)>, StoreError> {
        self.read(|conn| {
            let mut stmt = conn
                .prepare(q::PHOTOS_PENDING_BY_ROOT)
                .map_err(db("count pending photos"))?;
            stmt.query_map([], |r| {
                let n: i64 = r.get(1)?;
                Ok((RootId(r.get(0)?), usize::try_from(n).unwrap_or(0)))
            })
            .map_err(db("count pending photos"))?
            .collect::<Result<_, _>>()
            .map_err(db("read pending photos"))
        })
    }

    /// A photo by id.
    pub fn photo(&self, id: PhotoId) -> Result<Option<Photo>, StoreError> {
        self.read(|conn| {
            conn.query_row(q::PHOTO_BY_ID, [id.0], photo_from_row)
                .optional()
                .map_err(db("read photo"))
        })
    }

    /// A photo by its location.
    pub fn photo_by_rel_path(
        &self,
        root: RootId,
        rel_path: &str,
    ) -> Result<Option<Photo>, StoreError> {
        self.read(|conn| {
            conn.query_row(q::PHOTO_BY_PATH, params![root.0, rel_path], photo_from_row)
                .optional()
                .map_err(db("read photo by path"))
        })
    }

    // ---- people, faces, decisions

    /// All people, by id.
    pub fn people(&self) -> Result<Vec<Person>, StoreError> {
        self.read(|conn| {
            let mut stmt = conn.prepare(q::PEOPLE_ALL).map_err(db("list people"))?;
            stmt.query_map([], |r| {
                Ok(Person {
                    id: PersonId(r.get(0)?),
                    name: r.get(1)?,
                    group: r.get(2)?,
                })
            })
            .map_err(db("list people"))?
            .collect::<Result<_, _>>()
            .map_err(db("read people"))
        })
    }

    /// Number of faces per decision kind.
    pub fn decision_counts(&self) -> Result<DecisionCounts, StoreError> {
        self.read(|conn| {
            let mut stmt = conn
                .prepare(q::DECISION_COUNTS)
                .map_err(db("count decisions"))?;
            let rows = stmt
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
                .map_err(db("count decisions"))?;
            let mut c = DecisionCounts::default();
            for row in rows {
                let (source, n) = row.map_err(db("read decision counts"))?;
                let n = usize::try_from(n).unwrap_or(0);
                match AssignmentSource::parse(&source)? {
                    AssignmentSource::Auto => c.auto = n,
                    AssignmentSource::Review => c.review = n,
                    AssignmentSource::Unknown => c.unknown = n,
                    AssignmentSource::Manual => c.manual = n,
                    AssignmentSource::Rejected => c.rejected = n,
                }
            }
            Ok(c)
        })
    }

    /// Every person with their automatic and manual photo counts, by id.
    pub fn person_photo_counts(&self) -> Result<Vec<PersonPhotos>, StoreError> {
        self.read(|conn| {
            let mut stmt = conn
                .prepare(q::PERSON_PHOTO_COUNTS)
                .map_err(db("count person photos"))?;
            stmt.query_map([], |r| {
                let count = |i| r.get::<_, i64>(i).map(|n| usize::try_from(n).unwrap_or(0));
                Ok(PersonPhotos {
                    person: Person {
                        id: PersonId(r.get(0)?),
                        name: r.get(1)?,
                        group: r.get(2)?,
                    },
                    auto_photos: count(3)?,
                    manual_photos: count(4)?,
                })
            })
            .map_err(db("count person photos"))?
            .collect::<Result<_, _>>()
            .map_err(db("read person photo counts"))
        })
    }

    /// The faces of a photo, by id.
    pub fn faces_of_photo(&self, photo: PhotoId) -> Result<Vec<FaceRecord>, StoreError> {
        self.read(|conn| {
            let mut stmt = conn.prepare(q::FACES_OF_PHOTO).map_err(db("list faces"))?;
            let rows = stmt
                .query_map([photo.0], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, i64>(1)?,
                        [
                            r.get::<_, f64>(2)? as f32,
                            r.get::<_, f64>(3)? as f32,
                            r.get::<_, f64>(4)? as f32,
                            r.get::<_, f64>(5)? as f32,
                        ],
                        r.get::<_, Vec<u8>>(6)?,
                        r.get::<_, f64>(7)? as f32,
                        r.get::<_, String>(8)?,
                        r.get::<_, Vec<u8>>(9)?,
                        r.get::<_, String>(10)?,
                    ))
                })
                .map_err(db("list faces"))?;
            let mut out = Vec::new();
            for row in rows {
                let (id, photo_id, b, landmarks, score, quality, embedding, model_id) =
                    row.map_err(db("read face"))?;
                out.push(FaceRecord {
                    id: FaceId(id),
                    photo_id: PhotoId(photo_id),
                    face: AnalyzedFace {
                        detection: Detection {
                            bbox: BoundingBox {
                                x: b[0],
                                y: b[1],
                                width: b[2],
                                height: b[3],
                            },
                            landmarks: blob_to_landmarks(&landmarks)?,
                            score,
                        },
                        embedding: embedding_from_blob(&embedding)?,
                        quality: parse_quality(&quality)?,
                    },
                    model_id,
                });
            }
            Ok(out)
        })
    }

    /// The current decision of a face, if any.
    pub fn assignment(&self, face: FaceId) -> Result<Option<Assignment>, StoreError> {
        self.read(|conn| current_assignment(conn, face))
    }

    /// The automatic decision of a face (`Auto`, `Review`, `Unknown`);
    /// `None` when the face has none or a human decided it.
    pub fn decision(&self, face: FaceId) -> Result<Option<MatchDecision>, StoreError> {
        self.read(|conn| {
            let Some(a) = current_assignment(conn, face)? else {
                return Ok(None);
            };
            let mut stmt = conn
                .prepare(q::CANDIDATES_GET)
                .map_err(db("read candidates"))?;
            let candidates: Vec<(PersonId, f32)> = stmt
                .query_map([face.0], |r| {
                    Ok((PersonId(r.get(0)?), r.get::<_, f64>(1)? as f32))
                })
                .map_err(db("read candidates"))?
                .collect::<Result<_, _>>()
                .map_err(db("read candidates"))?;
            Ok(match a.source {
                AssignmentSource::Auto => Some(MatchDecision::Auto {
                    person: a
                        .person
                        .ok_or_else(|| backend("auto assignment without person"))?,
                    score: a.score.unwrap_or_default(),
                }),
                AssignmentSource::Review => Some(MatchDecision::Review { candidates }),
                AssignmentSource::Unknown => Some(MatchDecision::Unknown {
                    best: candidates.first().copied(),
                }),
                AssignmentSource::Manual | AssignmentSource::Rejected => None,
            })
        })
    }

    /// Human decision: `Some(person)` assigns the face, `None` rejects it
    /// ("not any known person"). Either way automatic matching leaves the
    /// face alone from now on, and the change lands in the history and the
    /// undo stack. Same as [`ReviewStore::decide`].
    pub fn set_manual_decision(
        &self,
        face: FaceId,
        person: Option<PersonId>,
    ) -> Result<(), StoreError> {
        self.decide(
            face,
            person.map_or(UserDecision::Reject, UserDecision::Confirm),
        )
    }

    /// Decision history of a face, oldest first.
    pub fn history(&self, face: FaceId) -> Result<Vec<HistoryEntry>, StoreError> {
        self.read(|conn| {
            let mut stmt = conn.prepare(q::HISTORY_GET).map_err(db("read history"))?;
            let rows = stmt
                .query_map([face.0], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, Option<String>>(1)?,
                        r.get::<_, Option<i64>>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, Option<i64>>(4)?,
                        r.get::<_, i64>(5)?,
                    ))
                })
                .map_err(db("read history"))?;
            let mut out = Vec::new();
            for row in rows {
                let (id, old_source, old_person, new_source, new_person, at) =
                    row.map_err(db("read history row"))?;
                out.push(HistoryEntry {
                    id,
                    old: old_source
                        .map(|s| {
                            Ok::<_, StoreError>((
                                AssignmentSource::parse(&s)?,
                                old_person.map(PersonId),
                            ))
                        })
                        .transpose()?,
                    new: (
                        AssignmentSource::parse(&new_source)?,
                        new_person.map(PersonId),
                    ),
                    at,
                });
            }
            Ok(out)
        })
    }

    // ---- backups

    /// Takes a snapshot into `backups/` through the SQLite backup API,
    /// keeping the last 3. Returns the new file.
    ///
    /// Fails early with [`StoreError::LowDiskSpace`] when the volume cannot
    /// hold the copy.
    pub fn backup_now(&self) -> Result<PathBuf, StoreError> {
        self.backup_now_with(&SystemDisk)
    }

    /// [`SqliteStore::backup_now`] with an injectable free-space probe.
    pub fn backup_now_with(&self, disk: &dyn DiskSpace) -> Result<PathBuf, StoreError> {
        self.read(|conn| backup::rotating_backup(conn, &self.backups_dir, disk))
    }

    // ---- face lookup

    /// Where a face is, or `None` for an unknown id.
    pub fn face(&self, id: FaceId) -> Result<Option<FaceRef>, StoreError> {
        self.read(|conn| {
            conn.query_row(q::FACE_REF, [id.0], |r| {
                Ok(FaceRef {
                    face_id: FaceId(r.get(0)?),
                    photo_id: PhotoId(r.get(1)?),
                    bbox: bbox_from_row(r, 2)?,
                    index_in_photo: usize::try_from(r.get::<_, i64>(6)?).unwrap_or(0),
                })
            })
            .optional()
            .map_err(db("read face"))
        })
    }

    // ---- privacy

    /// Irreversibly deletes everything that identifies a face: all faces
    /// (embeddings, landmarks, boxes) and with them every decision, candidate
    /// and decision history, plus all enrollment samples, then compacts the
    /// database so no embedding bytes remain in the file or its WAL, and
    /// deletes the backups and damaged copies (they hold the same bytes),
    /// leaving one fresh backup of the cleaned database.
    ///
    /// Kept: the photo list and statuses, library roots, people (names, no
    /// biometric data), thresholds and everything under `exports/`. The caller
    /// (see `Project::purge_biometrics`) also clears the thumbnail cache.
    pub fn purge_biometrics(&self) -> Result<PurgeReport, StoreError> {
        let mut report = PurgeReport::default();
        {
            let conn = self.conn()?;
            conn.execute_batch("BEGIN IMMEDIATE")
                .map_err(db("begin purge"))?;
            let outcome = (|| {
                report.enrollment_samples = count(&conn, q::SAMPLES_COUNT, [])?;
                report.faces = count(&conn, q::FACES_COUNT, [])?;
                conn.execute(q::FACES_DELETE_ALL, [])
                    .map_err(db("delete faces"))?;
                conn.execute(q::SAMPLES_DELETE_ALL, [])
                    .map_err(db("delete enrollment samples"))?;
                conn.execute(q::UNNAMED_LETTERS_DELETE_ALL, [])
                    .map_err(db("delete unnamed letters"))?;
                Ok::<(), StoreError>(())
            })();
            match outcome {
                Ok(()) => conn.execute_batch("COMMIT").map_err(db("commit purge"))?,
                Err(e) => {
                    let _ = conn.execute_batch("ROLLBACK");
                    return Err(e);
                }
            }
            conn.execute_batch("VACUUM")
                .map_err(db("compact database"))?;
            conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
                .map_err(db("truncate wal"))?;
        }
        report.backups_removed = backup::remove_all_backups(&self.backups_dir)?;
        report.corrupt_copies_removed = backup::remove_corrupt_copies(&self.db_path)?;
        // Privacy first: the old backups are already gone; a failed fresh one
        // is reported, not an error.
        report.fresh_backup = self.backup_now().is_ok();
        Ok(report)
    }

    /// Removes a person: their name, enrollment samples, every decision that
    /// assigns a face to them or lists them as a candidate (those faces become
    /// undecided: run matching again), their undo history and their export
    /// records. Exported files are not touched. Older backups still hold the
    /// person, so they are replaced by a fresh one.
    pub fn delete_person(&self, id: PersonId) -> Result<DeletedPerson, StoreError> {
        let mut removed = self.write(|tx| {
            exists(tx, q::PERSON_EXISTS, id.0, "person")?;
            let samples = count(tx, q::SAMPLES_COUNT_OF, [id.0])?;
            let decisions = count(tx, q::PERSON_DECISIONS_COUNT, [id.0])?;
            tx.execute(q::PERSON_DECISIONS_DELETE, [id.0])
                .map_err(db("delete decisions"))?;
            tx.execute(q::PERSON_HISTORY_DELETE, [id.0])
                .map_err(db("delete history"))?;
            tx.execute(q::PERSON_EXPORT_ITEMS_DELETE, [id.0])
                .map_err(db("delete export records"))?;
            tx.execute(q::PERSON_SAMPLES_DELETE, [id.0])
                .map_err(db("delete samples"))?;
            tx.execute(q::PERSON_DELETE, [id.0])
                .map_err(db("delete person"))?;
            Ok(DeletedPerson {
                samples,
                decisions,
                fresh_backup: false,
            })
        })?;
        {
            let conn = self.conn()?;
            conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
                .map_err(db("truncate wal"))?;
        }
        backup::remove_all_backups(&self.backups_dir)?;
        backup::remove_corrupt_copies(&self.db_path)?;
        removed.fresh_backup = self.backup_now().is_ok();
        Ok(removed)
    }
}

// ------------------------------------------------------------------- port

impl ProjectStore for SqliteStore {
    fn recover_in_flight(&self) -> Result<usize, StoreError> {
        self.write(|tx| {
            tx.execute(q::PHOTOS_RECOVER, [now()])
                .map_err(db("recover in-flight photos"))
        })
    }

    fn claim_next(&self, after: Option<PhotoId>, n: usize) -> Result<Vec<Photo>, StoreError> {
        self.write(|tx| {
            let mut photos: Vec<Photo> = {
                let mut stmt = tx
                    .prepare(q::PHOTOS_CLAIMABLE)
                    .map_err(db("select claimable photos"))?;
                stmt.query_map(
                    params![after.map_or(i64::MIN, |a| a.0), to_i64(n)],
                    photo_from_row,
                )
                .map_err(db("select claimable photos"))?
                .collect::<Result<_, _>>()
                .map_err(db("read claimable photos"))?
            };
            for p in &mut photos {
                p.apply(PhotoEvent::Claim)?;
                tx.execute(q::PHOTO_SET_PROCESSING, params![p.id.0, now()])
                    .map_err(db("claim photo"))?;
            }
            Ok(photos)
        })
    }

    fn complete(
        &self,
        photo_id: PhotoId,
        faces: Vec<AnalyzedFace>,
        model_id: &str,
    ) -> Result<(), StoreError> {
        self.write(|tx| {
            let (status, attempts) = read_state(tx, photo_id)?;
            let (next, attempts) = transition(status, attempts, PhotoEvent::Complete)?;
            {
                let mut insert = tx
                    .prepare(q::FACE_INSERT)
                    .map_err(db("prepare face insert"))?;
                for f in &faces {
                    let d = &f.detection;
                    insert
                        .execute(params![
                            photo_id.0,
                            f64::from(d.bbox.x),
                            f64::from(d.bbox.y),
                            f64::from(d.bbox.width),
                            f64::from(d.bbox.height),
                            landmarks_to_blob(&d.landmarks),
                            f64::from(d.score),
                            quality_str(f.quality),
                            f32s_to_blob(f.embedding.as_slice()),
                            model_id,
                        ])
                        .map_err(db("insert face"))?;
                }
            }
            tx.execute(
                q::PHOTO_SET_STATUS,
                params![photo_id.0, status_str(next), attempts, None::<&str>, now()],
            )
            .map_err(db("mark photo done"))?;
            adopt_model_if_unset(tx, model_id)
        })
    }

    fn fail(&self, photo_id: PhotoId, reason: &str) -> Result<(), StoreError> {
        self.write(|tx| apply_event(tx, photo_id, PhotoEvent::Fail, Some(reason)))
    }

    fn release(&self, photo_id: PhotoId) -> Result<(), StoreError> {
        self.write(|tx| apply_event(tx, photo_id, PhotoEvent::RecoverInFlight, None))
    }

    fn mark_missing(&self, photo_id: PhotoId) -> Result<(), StoreError> {
        self.write(|tx| apply_event(tx, photo_id, PhotoEvent::NotFound, None))
    }

    fn mark_unsupported(&self, photo_id: PhotoId, reason: &str) -> Result<(), StoreError> {
        self.write(|tx| apply_event(tx, photo_id, PhotoEvent::Unsupported, Some(reason)))
    }

    fn counts(&self) -> Result<StatusCounts, StoreError> {
        self.read(|conn| {
            let mut stmt = conn.prepare(q::PHOTO_COUNTS).map_err(db("count photos"))?;
            let rows = stmt
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
                .map_err(db("count photos"))?;
            let mut c = StatusCounts::default();
            for row in rows {
                let (status, n) = row.map_err(db("read counts"))?;
                let n = usize::try_from(n).unwrap_or(0);
                match parse_status(&status)? {
                    PhotoStatus::Pending => c.pending = n,
                    PhotoStatus::Processing => c.processing = n,
                    PhotoStatus::Done => c.done = n,
                    PhotoStatus::Failed => c.failed = n,
                    PhotoStatus::Missing => c.missing = n,
                    PhotoStatus::Unsupported => c.unsupported = n,
                }
            }
            Ok(c)
        })
    }

    fn add_person(&self, name: &str, group: Option<&str>) -> Result<PersonId, StoreError> {
        self.write(|tx| {
            tx.execute(q::PERSON_INSERT, params![name, group])
                .map_err(db("add person"))?;
            Ok(PersonId(tx.last_insert_rowid()))
        })
    }

    fn add_enrollment_sample(
        &self,
        person: PersonId,
        embedding: &Embedding,
        source: &str,
    ) -> Result<(), StoreError> {
        self.write(|tx| {
            let model = active_model_of(tx)?.unwrap_or_default();
            tx.execute(
                q::SAMPLE_INSERT,
                params![
                    person.0,
                    source,
                    f32s_to_blob(embedding.as_slice()),
                    model,
                    now()
                ],
            )
            .map_err(db("add enrollment sample"))?;
            Ok(())
        })
    }

    fn gallery(&self) -> Result<Gallery, StoreError> {
        self.read(|conn| {
            let active = active_model_of(conn)?;
            let mut stmt = conn
                .prepare(q::SAMPLES_FOR_MODEL)
                .map_err(db("read gallery"))?;
            let rows = stmt
                .query_map([active], |r| {
                    Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?))
                })
                .map_err(db("read gallery"))?;
            let mut gallery = Gallery::new();
            for row in rows {
                let (person, blob) = row.map_err(db("read gallery row"))?;
                gallery.add_sample(PersonId(person), embedding_from_blob(&blob)?);
            }
            Ok(gallery)
        })
    }

    fn faces_for_matching(&self) -> Result<Vec<(FaceId, Embedding, FaceQuality)>, StoreError> {
        self.read(|conn| {
            let active = active_model_of(conn)?;
            let mut stmt = conn
                .prepare(q::FACES_FOR_MATCHING)
                .map_err(db("read faces for matching"))?;
            let rows = stmt
                .query_map([active], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, Vec<u8>>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                })
                .map_err(db("read faces for matching"))?;
            let mut out = Vec::new();
            for row in rows {
                let (id, blob, quality) = row.map_err(db("read face row"))?;
                out.push((
                    FaceId(id),
                    embedding_from_blob(&blob)?,
                    parse_quality(&quality)?,
                ));
            }
            Ok(out)
        })
    }

    fn save_decisions(&self, decisions: Vec<(FaceId, MatchDecision)>) -> Result<(), StoreError> {
        self.write(|tx| {
            for (face, decision) in &decisions {
                if current_assignment(tx, *face)?.is_some_and(|a| a.source.is_human()) {
                    continue;
                }
                write_assignment(tx, *face, encode(decision))?;
            }
            Ok(())
        })
    }
}

impl GroupingStore for SqliteStore {
    fn unknown_faces_for_grouping(&self) -> Result<Vec<GroupingFace>, StoreError> {
        self.read(|conn| {
            let active = active_model_of(conn)?;
            let mut stmt = conn
                .prepare(q::FACES_UNKNOWN_FOR_GROUPING)
                .map_err(db("read unknown faces"))?;
            let rows = stmt
                .query_map([active], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, Vec<u8>>(2)?,
                    ))
                })
                .map_err(db("read unknown faces"))?;
            let mut out = Vec::new();
            for row in rows {
                let (face, photo, blob) = row.map_err(db("read unknown face row"))?;
                out.push(GroupingFace {
                    face: FaceId(face),
                    photo: PhotoId(photo),
                    embedding: embedding_from_blob(&blob)?,
                });
            }
            Ok(out)
        })
    }
}

impl LetterStore for SqliteStore {
    fn unnamed_letters(&self) -> Result<HashMap<FaceId, usize>, StoreError> {
        self.read(|conn| {
            let mut stmt = conn
                .prepare(q::UNNAMED_LETTERS_ALL)
                .map_err(db("read unnamed letters"))?;
            let rows = stmt
                .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))
                .map_err(db("read unnamed letters"))?;
            let mut out = HashMap::new();
            for row in rows {
                let (face, letter) = row.map_err(db("read unnamed letter row"))?;
                out.insert(FaceId(face), usize::try_from(letter).unwrap_or(0));
            }
            Ok(out)
        })
    }

    fn save_unnamed_letters(&self, letters: &[(FaceId, usize)]) -> Result<(), StoreError> {
        self.write(|tx| {
            let mut stmt = tx
                .prepare(q::UNNAMED_LETTERS_UPSERT)
                .map_err(db("save unnamed letters"))?;
            for (face, letter) in letters {
                let letter = i64::try_from(*letter).unwrap_or(i64::MAX);
                stmt.execute(params![face.0, letter])
                    .map_err(db("save unnamed letter"))?;
            }
            Ok(())
        })
    }
}

impl ReviewStore for SqliteStore {
    fn review_queue(
        &self,
        include_unknown: bool,
        offset: usize,
        limit: usize,
    ) -> Result<ReviewPage, StoreError> {
        self.read(|conn| {
            let total = count(conn, q::REVIEW_QUEUE_TOTAL, [include_unknown])?;
            let rows: Vec<(FaceId, PhotoId, BoundingBox, String, String)> = conn
                .prepare(q::REVIEW_QUEUE)
                .map_err(db("read review queue"))?
                .query_map(
                    params![include_unknown, to_i64(limit), to_i64(offset)],
                    |r| {
                        Ok((
                            FaceId(r.get(0)?),
                            PhotoId(r.get(1)?),
                            bbox_from_row(r, 2)?,
                            r.get(6)?,
                            r.get(7)?,
                        ))
                    },
                )
                .map_err(db("read review queue"))?
                .collect::<Result<_, _>>()
                .map_err(db("read review row"))?;
            let mut names = conn
                .prepare(q::CANDIDATES_NAMED)
                .map_err(db("read candidates"))?;
            let mut items = Vec::with_capacity(rows.len());
            for (face_id, photo_id, bbox, quality, source) in rows {
                let candidates = names
                    .query_map([face_id.0], |r| {
                        Ok(Candidate {
                            person: PersonId(r.get(0)?),
                            name: r.get(1)?,
                            score: r.get::<_, f64>(2)? as f32,
                        })
                    })
                    .map_err(db("read candidates"))?
                    .collect::<Result<_, _>>()
                    .map_err(db("read candidate row"))?;
                items.push(ReviewItem {
                    face_id,
                    photo_id,
                    bbox,
                    quality: parse_quality(&quality)?,
                    decision: AssignmentSource::parse(&source)?.kind(),
                    candidates,
                });
            }
            Ok(ReviewPage { items, total })
        })
    }

    fn person_gallery(
        &self,
        person: PersonId,
        offset: usize,
        limit: usize,
    ) -> Result<GalleryPage, StoreError> {
        self.read(|conn| {
            let total = count(conn, q::GALLERY_TOTAL, [person.0])?;
            let rows: Vec<(FaceId, PhotoId, BoundingBox, String, String, Option<f64>)> = conn
                .prepare(q::GALLERY)
                .map_err(db("read gallery"))?
                .query_map(params![person.0, to_i64(limit), to_i64(offset)], |r| {
                    Ok((
                        FaceId(r.get(0)?),
                        PhotoId(r.get(1)?),
                        bbox_from_row(r, 2)?,
                        r.get(6)?,
                        r.get(7)?,
                        r.get(8)?,
                    ))
                })
                .map_err(db("read gallery"))?
                .collect::<Result<_, _>>()
                .map_err(db("read gallery row"))?;
            let mut items = Vec::with_capacity(rows.len());
            for (face_id, photo_id, bbox, quality, source, score) in rows {
                items.push(GalleryItem {
                    face_id,
                    photo_id,
                    bbox,
                    quality: parse_quality(&quality)?,
                    source: AssignmentSource::parse(&source)?.kind(),
                    score: score.map(|s| s as f32),
                });
            }
            Ok(GalleryPage { items, total })
        })
    }

    fn decide(&self, face: FaceId, decision: UserDecision) -> Result<(), StoreError> {
        self.write(|tx| user_decide(tx, face, decision))
    }

    fn undo(&self, n: usize) -> Result<Vec<FaceId>, StoreError> {
        self.write(|tx| {
            type Row = (
                i64,
                i64,
                Option<String>,
                Option<i64>,
                Option<f64>,
                Option<i64>,
            );
            let rows: Vec<Row> = tx
                .prepare(q::USER_HISTORY_LATEST)
                .map_err(db("read undo stack"))?
                .query_map([to_i64(n)], |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                    ))
                })
                .map_err(db("read undo stack"))?
                .collect::<Result<_, _>>()
                .map_err(db("read undo row"))?;
            let mut reverted = Vec::with_capacity(rows.len());
            for (id, face, old_source, old_person, old_score, old_skipped_at) in rows {
                match old_source {
                    None => {
                        tx.execute(q::ASSIGNMENT_DELETE, [face])
                            .map_err(db("undo first decision"))?;
                    }
                    Some(source) => {
                        tx.execute(
                            q::ASSIGNMENT_USER_UPSERT,
                            params![
                                face,
                                old_person,
                                old_score,
                                AssignmentSource::parse(&source)?.as_str(),
                                now(),
                                old_skipped_at
                            ],
                        )
                        .map_err(db("restore assignment"))?;
                    }
                }
                tx.execute(q::USER_HISTORY_MARK_UNDONE, [id])
                    .map_err(db("mark undone"))?;
                reverted.push(FaceId(face));
            }
            Ok(reverted)
        })
    }

    fn undo_depth(&self) -> Result<usize, StoreError> {
        self.read(|conn| count(conn, q::USER_HISTORY_DEPTH, []))
    }

    fn labeled_scores(&self) -> Result<LabeledScores, StoreError> {
        self.read(|conn| {
            let mut stmt = conn
                .prepare(q::LABELED_SCORES)
                .map_err(db("read labeled scores"))?;
            let rows = stmt
                .query_map([], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)? as f32))
                })
                .map_err(db("read labeled scores"))?;
            let mut labels = LabeledScores::default();
            for row in rows {
                let (source, score) = row.map_err(db("read labeled score"))?;
                match AssignmentSource::parse(&source)? {
                    AssignmentSource::Manual => labels.positives.push(score),
                    _ => labels.negatives.push(score),
                }
            }
            Ok(labels)
        })
    }

    fn thresholds(&self) -> Result<Option<MatchPolicy>, StoreError> {
        self.read(|conn| {
            conn.query_row(q::META_GET, [q::THRESHOLDS_KEY], |r| r.get::<_, String>(0))
                .optional()
                .map_err(db("read thresholds"))?
                .map(|text| parse_thresholds(&text))
                .transpose()
        })
    }

    fn set_thresholds(&self, policy: &MatchPolicy) -> Result<(), StoreError> {
        let text = format!("{},{},{}", policy.t_high, policy.t_low, policy.margin);
        self.write(|tx| {
            tx.execute(q::META_SET, [q::THRESHOLDS_KEY, text.as_str()])
                .map_err(db("set thresholds"))?;
            Ok(())
        })
    }

    fn clear_thresholds(&self) -> Result<(), StoreError> {
        self.write(|tx| {
            tx.execute(q::META_DELETE, [q::THRESHOLDS_KEY])
                .map_err(db("clear thresholds"))?;
            Ok(())
        })
    }
}

impl EnrollmentStore for SqliteStore {
    fn find_person_for_folder(
        &self,
        folder_ref: &str,
        name: &str,
    ) -> Result<Option<PersonId>, StoreError> {
        self.write(|tx| {
            let by_ref: Option<i64> = tx
                .query_row(q::PERSON_BY_REF, [folder_ref], |r| r.get(0))
                .optional()
                .map_err(db("find person by folder id"))?;
            if let Some(id) = by_ref {
                return Ok(Some(PersonId(id)));
            }
            let wanted = name.to_lowercase();
            let legacy: Vec<(i64, String)> = tx
                .prepare(q::PEOPLE_WITHOUT_REF)
                .map_err(db("list people without folder id"))?
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .map_err(db("list people without folder id"))?
                .collect::<Result<_, _>>()
                .map_err(db("read people"))?;
            let Some((id, _)) = legacy.into_iter().find(|(_, n)| n.to_lowercase() == wanted) else {
                return Ok(None);
            };
            tx.execute(q::PERSON_SET_REF, params![id, folder_ref])
                .map_err(db("adopt person"))?;
            Ok(Some(PersonId(id)))
        })
    }

    fn add_person_with_ref(
        &self,
        name: &str,
        group: Option<&str>,
        folder_ref: &str,
    ) -> Result<PersonId, StoreError> {
        self.write(|tx| {
            tx.execute(q::PERSON_INSERT_WITH_REF, params![name, group, folder_ref])
                .map_err(db("add person"))?;
            Ok(PersonId(tx.last_insert_rowid()))
        })
    }

    fn has_enrollment_sample(
        &self,
        person: PersonId,
        key: &ContentKey,
    ) -> Result<bool, StoreError> {
        self.read(|conn| {
            Ok(conn
                .query_row(
                    q::SAMPLE_KEY_EXISTS,
                    params![person.0, key.as_bytes().as_slice()],
                    |r| r.get::<_, i64>(0),
                )
                .optional()
                .map_err(db("look up sample"))?
                .is_some())
        })
    }

    fn add_keyed_enrollment_sample(
        &self,
        person: PersonId,
        embedding: &Embedding,
        source: &str,
        key: &ContentKey,
    ) -> Result<bool, StoreError> {
        self.write(|tx| {
            let model = active_model_of(tx)?.unwrap_or_default();
            let added = tx
                .execute(
                    q::SAMPLE_INSERT_KEYED,
                    params![
                        person.0,
                        source,
                        f32s_to_blob(embedding.as_slice()),
                        model,
                        now(),
                        key.as_bytes().as_slice()
                    ],
                )
                .map_err(db("add enrollment sample"))?;
            Ok(added > 0)
        })
    }
}
