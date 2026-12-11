//! Every SQL statement of the store, in one place. All parameterized.

// ---- meta
pub(crate) const META_GET: &str = "SELECT value FROM meta WHERE key = ?1";
pub(crate) const META_SET: &str = "INSERT INTO meta(key, value) VALUES (?1, ?2)
     ON CONFLICT(key) DO UPDATE SET value = excluded.value";
pub(crate) const META_INSERT_IF_ABSENT: &str =
    "INSERT OR IGNORE INTO meta(key, value) VALUES (?1, ?2)";
pub(crate) const META_DELETE: &str = "DELETE FROM meta WHERE key = ?1";
pub(crate) const ACTIVE_MODEL_KEY: &str = "active_model_id";
pub(crate) const THRESHOLDS_KEY: &str = "thresholds";
pub(crate) const SAMPLES_ADOPT_UNTAGGED: &str =
    "UPDATE enrollment_samples SET model_id = ?1 WHERE model_id = ''";

// ---- photos
pub(crate) const PHOTO_BY_ID: &str =
    "SELECT id, content_key, root_id, rel_path, status, attempts, last_error
     FROM photos WHERE id = ?1";
pub(crate) const PHOTO_BY_PATH: &str =
    "SELECT id, content_key, root_id, rel_path, status, attempts, last_error
     FROM photos WHERE root_id = ?1 AND rel_path = ?2";
pub(crate) const PHOTO_BY_KEY: &str =
    "SELECT id, content_key, root_id, rel_path, status, attempts, last_error
     FROM photos WHERE content_key = ?1";
pub(crate) const PHOTO_STATE: &str = "SELECT status, attempts FROM photos WHERE id = ?1";
pub(crate) const PHOTOS_CLAIMABLE: &str =
    "SELECT id, content_key, root_id, rel_path, status, attempts, last_error
     FROM photos WHERE status = 'pending' AND id > ?1 ORDER BY id LIMIT ?2";
pub(crate) const PHOTO_SET_STATUS: &str = "UPDATE photos
     SET status = ?2, attempts = ?3, last_error = COALESCE(?4, last_error), updated_at = ?5
     WHERE id = ?1";
pub(crate) const PHOTO_SET_PROCESSING: &str =
    "UPDATE photos SET status = 'processing', updated_at = ?2 WHERE id = ?1";
pub(crate) const PHOTOS_RECOVER: &str =
    "UPDATE photos SET status = 'pending', updated_at = ?1 WHERE status = 'processing'";
pub(crate) const PHOTO_COUNTS: &str = "SELECT status, COUNT(*) FROM photos GROUP BY status";
pub(crate) const PHOTO_INSERT: &str =
    "INSERT INTO photos(content_key, root_id, rel_path, status, attempts, updated_at)
     VALUES (?1, ?2, ?3, 'pending', 0, ?4)";
pub(crate) const PHOTO_RELOCATE: &str =
    "UPDATE photos SET root_id = ?2, rel_path = ?3, updated_at = ?4 WHERE id = ?1";

// ---- scan bookkeeping
pub(crate) const SEEN_CREATE: &str =
    "CREATE TEMP TABLE IF NOT EXISTS scan_seen(key BLOB PRIMARY KEY) WITHOUT ROWID";
pub(crate) const SEEN_CLEAR: &str = "DELETE FROM scan_seen";
pub(crate) const SEEN_ADD: &str = "INSERT OR IGNORE INTO scan_seen(key) VALUES (?1)";
pub(crate) const PHOTOS_MARK_MISSING_UNSEEN: &str =
    "UPDATE photos SET status = 'missing', updated_at = ?2
     WHERE root_id = ?1 AND status = 'pending'
       AND content_key NOT IN (SELECT key FROM scan_seen)";

pub(crate) const PHOTOS_DONE_NOT_SEEN: &str = "SELECT COUNT(*) FROM photos
     WHERE root_id = ?1 AND status = 'done' AND content_key NOT IN (SELECT key FROM scan_seen)";

pub(crate) const PHOTOS_PENDING_BY_ROOT: &str = "SELECT root_id, COUNT(*) FROM photos
     WHERE status = 'pending' GROUP BY root_id ORDER BY root_id";

// ---- roots
pub(crate) const ROOT_INSERT: &str = "INSERT INTO library_roots(path, label) VALUES (?1, ?2)";
pub(crate) const ROOTS_ALL: &str = "SELECT id, path, label FROM library_roots ORDER BY id";
pub(crate) const ROOT_PATH: &str = "SELECT path FROM library_roots WHERE id = ?1";
pub(crate) const ROOT_REMAP: &str = "UPDATE library_roots SET path = ?2 WHERE id = ?1";
pub(crate) const ROOT_EXISTS: &str = "SELECT id FROM library_roots WHERE id = ?1";
pub(crate) const ROOT_PHOTOS_COUNT: &str = "SELECT COUNT(*) FROM photos WHERE root_id = ?1";
pub(crate) const ROOT_PHOTOS_DELETE: &str = "DELETE FROM photos WHERE root_id = ?1";
pub(crate) const ROOT_DELETE: &str = "DELETE FROM library_roots WHERE id = ?1";

// ---- people and enrollment
pub(crate) const PERSON_INSERT: &str = "INSERT INTO people(name, group_label) VALUES (?1, ?2)";
pub(crate) const PEOPLE_ALL: &str = "SELECT id, name, group_label FROM people ORDER BY id";
pub(crate) const SAMPLE_INSERT: &str =
    "INSERT INTO enrollment_samples(person_id, source, embedding, model_id, created_at)
     VALUES (?1, ?2, ?3, ?4, ?5)";
pub(crate) const PERSON_INSERT_WITH_REF: &str =
    "INSERT INTO people(name, group_label, external_ref) VALUES (?1, ?2, ?3)";
pub(crate) const PERSON_BY_REF: &str = "SELECT id FROM people WHERE external_ref = ?1";
pub(crate) const PEOPLE_WITHOUT_REF: &str =
    "SELECT id, name FROM people WHERE external_ref IS NULL ORDER BY id";
pub(crate) const PERSON_SET_REF: &str = "UPDATE people SET external_ref = ?2 WHERE id = ?1";
pub(crate) const PERSON_EXISTS: &str = "SELECT 1 FROM people WHERE id = ?1";
pub(crate) const SAMPLE_KEY_EXISTS: &str =
    "SELECT 1 FROM enrollment_samples WHERE person_id = ?1 AND content_key = ?2";
pub(crate) const SAMPLE_DELETE_BY_KEY: &str =
    "DELETE FROM enrollment_samples WHERE person_id = ?1 AND content_key = ?2";
pub(crate) const SAMPLE_INSERT_KEYED: &str =
    "INSERT OR IGNORE INTO enrollment_samples(person_id, source, embedding, model_id, created_at, content_key)
     VALUES (?1, ?2, ?3, ?4, ?5, ?6)";
pub(crate) const SAMPLES_FOR_MODEL: &str = "SELECT person_id, embedding FROM enrollment_samples
     WHERE ?1 IS NULL OR model_id = ?1 ORDER BY id";

// ---- faces
pub(crate) const FACE_INSERT: &str = "INSERT INTO faces(photo_id, bbox_x, bbox_y, bbox_w, bbox_h, landmarks, det_score, quality, embedding, model_id)
     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)";
pub(crate) const FACES_OF_PHOTO: &str = "SELECT id, photo_id, bbox_x, bbox_y, bbox_w, bbox_h, landmarks, det_score, quality, embedding, model_id
     FROM faces WHERE photo_id = ?1 ORDER BY id";
pub(crate) const FACES_FOR_MATCHING: &str = "SELECT f.id, f.embedding, f.quality
     FROM faces f LEFT JOIN assignments a ON a.face_id = f.id
     WHERE (a.source IS NULL OR a.source NOT IN ('manual', 'rejected'))
       AND (?1 IS NULL OR f.model_id = ?1)
     ORDER BY f.id";

/// Unknown, good-quality faces for grouping (no human decision: those are never `unknown`).
pub(crate) const FACES_UNKNOWN_FOR_GROUPING: &str = "SELECT f.id, f.photo_id, f.embedding
     FROM faces f JOIN assignments a ON a.face_id = f.id
     WHERE a.source = 'unknown' AND f.quality = 'good'
       AND (?1 IS NULL OR f.model_id = ?1)
     ORDER BY f.id";

// ---- assignments
pub(crate) const ASSIGNMENT_GET: &str =
    "SELECT source, person_id, score FROM assignments WHERE face_id = ?1";
pub(crate) const ASSIGNMENT_UPSERT: &str =
    "INSERT INTO assignments(face_id, person_id, score, source, decided_at)
     VALUES (?1, ?2, ?3, ?4, ?5)
     ON CONFLICT(face_id) DO UPDATE SET
         person_id = excluded.person_id, score = excluded.score,
         source = excluded.source, decided_at = excluded.decided_at";
pub(crate) const CANDIDATES_CLEAR: &str = "DELETE FROM assignment_candidates WHERE face_id = ?1";
pub(crate) const CANDIDATE_INSERT: &str =
    "INSERT INTO assignment_candidates(face_id, rank, person_id, score) VALUES (?1, ?2, ?3, ?4)";
pub(crate) const CANDIDATES_GET: &str =
    "SELECT person_id, score FROM assignment_candidates WHERE face_id = ?1 ORDER BY rank";
pub(crate) const HISTORY_INSERT: &str = "INSERT INTO assignment_history(face_id, old_source, old_person_id, new_source, new_person_id, at)
     VALUES (?1, ?2, ?3, ?4, ?5, ?6)";
pub(crate) const HISTORY_GET: &str =
    "SELECT id, old_source, old_person_id, new_source, new_person_id, at
     FROM assignment_history WHERE face_id = ?1 ORDER BY id";

// ---- review: user decisions, undo, queue, galleries
pub(crate) const FACE_EXISTS: &str = "SELECT 1 FROM faces WHERE id = ?1";
pub(crate) const ASSIGNMENT_GET_FULL: &str =
    "SELECT source, person_id, score, skipped_at FROM assignments WHERE face_id = ?1";
pub(crate) const CANDIDATE_SCORE: &str =
    "SELECT score FROM assignment_candidates WHERE face_id = ?1 AND person_id = ?2";
pub(crate) const ASSIGNMENT_USER_UPSERT: &str =
    "INSERT INTO assignments(face_id, person_id, score, source, decided_at, skipped_at)
     VALUES (?1, ?2, ?3, ?4, ?5, ?6)
     ON CONFLICT(face_id) DO UPDATE SET
         person_id = excluded.person_id, score = excluded.score, source = excluded.source,
         decided_at = excluded.decided_at, skipped_at = excluded.skipped_at";
pub(crate) const ASSIGNMENT_SET_SKIPPED: &str =
    "UPDATE assignments SET skipped_at = ?2 WHERE face_id = ?1";
pub(crate) const ASSIGNMENT_DELETE: &str = "DELETE FROM assignments WHERE face_id = ?1";
pub(crate) const USER_HISTORY_INSERT: &str = "INSERT INTO assignment_history(face_id, old_source, old_person_id, new_source, new_person_id, at, actor, old_score, old_skipped_at)
     VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'user', ?7, ?8)";
pub(crate) const USER_HISTORY_LATEST: &str =
    "SELECT id, face_id, old_source, old_person_id, old_score, old_skipped_at
     FROM assignment_history WHERE actor = 'user' AND undone = 0 ORDER BY id DESC LIMIT ?1";
pub(crate) const USER_HISTORY_MARK_UNDONE: &str =
    "UPDATE assignment_history SET undone = 1 WHERE id = ?1";
pub(crate) const USER_HISTORY_DEPTH: &str =
    "SELECT COUNT(*) FROM assignment_history WHERE actor = 'user' AND undone = 0";
pub(crate) const LABELED_SCORES: &str = "SELECT source, score FROM assignments
     WHERE source IN ('manual', 'rejected') AND score IS NOT NULL";
pub(crate) const REVIEW_QUEUE_TOTAL: &str = "SELECT COUNT(*) FROM assignments
     WHERE source = 'review' OR (?1 AND source = 'unknown')";
/// Skipped last; review before unknown; grouped by top candidate (none last);
/// best score first inside a group.
pub(crate) const REVIEW_QUEUE: &str =
    "SELECT a.face_id, f.photo_id, f.bbox_x, f.bbox_y, f.bbox_w, f.bbox_h, f.quality, a.source
     FROM assignments a
     JOIN faces f ON f.id = a.face_id
     LEFT JOIN assignment_candidates c0 ON c0.face_id = a.face_id AND c0.rank = 0
     WHERE a.source = 'review' OR (?1 AND a.source = 'unknown')
     ORDER BY a.skipped_at IS NOT NULL, a.source = 'unknown', c0.person_id IS NULL,
              c0.person_id, COALESCE(c0.score, -1.0) DESC, a.face_id
     LIMIT ?2 OFFSET ?3";
pub(crate) const CANDIDATES_NAMED: &str = "SELECT c.person_id, p.name, c.score
     FROM assignment_candidates c JOIN people p ON p.id = c.person_id
     WHERE c.face_id = ?1 ORDER BY c.rank";
pub(crate) const GALLERY_TOTAL: &str =
    "SELECT COUNT(*) FROM assignments WHERE person_id = ?1 AND source IN ('auto', 'manual')";
/// Automatic first, weakest score first (likeliest mistakes), then by id.
pub(crate) const GALLERY: &str = "SELECT a.face_id, f.photo_id, f.bbox_x, f.bbox_y, f.bbox_w, f.bbox_h, f.quality, a.source, a.score
     FROM assignments a JOIN faces f ON f.id = a.face_id
     WHERE a.person_id = ?1 AND a.source IN ('auto', 'manual')
     ORDER BY a.source = 'manual', COALESCE(a.score, 9.0), a.face_id
     LIMIT ?2 OFFSET ?3";

// ---- summaries
pub(crate) const DECISION_COUNTS: &str = "SELECT source, COUNT(*) FROM assignments GROUP BY source";
pub(crate) const PERSON_PHOTO_COUNTS: &str = "SELECT p.id, p.name, p.group_label,
       (SELECT COUNT(DISTINCT f.photo_id) FROM assignments a JOIN faces f ON f.id = a.face_id
         WHERE a.person_id = p.id AND a.source = 'auto'),
       (SELECT COUNT(DISTINCT f.photo_id) FROM assignments a JOIN faces f ON f.id = a.face_id
         WHERE a.person_id = p.id AND a.source = 'manual')
     FROM people p ORDER BY p.id";

// ---- export
pub(crate) const EXPORT_PHOTOS_OF_PERSON: &str =
    "SELECT DISTINCT p.id, p.content_key, p.root_id, p.rel_path
     FROM photos p
     JOIN faces f ON f.photo_id = p.id
     JOIN assignments a ON a.face_id = f.id
     WHERE a.person_id = ?1 AND a.source IN ('auto', 'manual')
     ORDER BY p.id";
pub(crate) const EXPORT_RUN_OPEN: &str =
    "SELECT id, out_dir, options, created_at, finished_at FROM export_runs
     WHERE out_dir = ?1 AND options = ?2 AND finished_at IS NULL ORDER BY id DESC LIMIT 1";
pub(crate) const EXPORT_RUN_GET: &str =
    "SELECT id, out_dir, options, created_at, finished_at FROM export_runs WHERE id = ?1";
pub(crate) const EXPORT_RUNS_SUPERSEDE: &str =
    "UPDATE export_runs SET finished_at = ?2 WHERE out_dir = ?1 AND finished_at IS NULL";
pub(crate) const EXPORT_RUN_INSERT: &str =
    "INSERT INTO export_runs(out_dir, options, created_at) VALUES (?1, ?2, ?3)";
pub(crate) const EXPORT_RUN_FINISH: &str =
    "UPDATE export_runs SET finished_at = ?2 WHERE id = ?1 AND finished_at IS NULL";
pub(crate) const EXPORT_ITEM_INSERT: &str =
    "INSERT INTO export_items(run_id, person_id, kind, seq, target_path, payload, fingerprint, status)
     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)";
pub(crate) const EXPORT_PREVIOUS_FINGERPRINT: &str =
    "SELECT i.fingerprint FROM export_items i JOIN export_runs r ON r.id = i.run_id
     WHERE r.out_dir = ?1 AND i.target_path = ?2 AND i.status = 'done'
     ORDER BY i.id DESC LIMIT 1";
pub(crate) const EXPORT_ITEMS_PENDING: &str =
    "SELECT id, run_id, person_id, kind, seq, target_path, payload, fingerprint, status, attempts, error
     FROM export_items WHERE run_id = ?1 AND status = 'pending' AND id > ?2 ORDER BY id LIMIT ?3";
pub(crate) const EXPORT_ITEMS_ALL: &str =
    "SELECT id, run_id, person_id, kind, seq, target_path, payload, fingerprint, status, attempts, error
     FROM export_items WHERE run_id = ?1 ORDER BY id";
pub(crate) const EXPORT_ITEM_DONE: &str =
    "UPDATE export_items SET status = 'done', error = NULL WHERE id = ?1 AND status = 'pending'";
pub(crate) const EXPORT_ITEM_FAILED: &str =
    "UPDATE export_items SET status = 'failed', attempts = attempts + 1, error = ?2
     WHERE id = ?1 AND status = 'pending'";
pub(crate) const EXPORT_ITEMS_RETRY: &str = "UPDATE export_items SET status = 'pending' WHERE run_id = ?1 AND status = 'failed' AND attempts < ?2";
pub(crate) const EXPORT_COUNTS: &str =
    "SELECT status, COUNT(*) FROM export_items WHERE run_id = ?1 GROUP BY status";

// ---- hardening: face lookup, purge, person removal, diagnostics
pub(crate) const FACE_REF: &str = "SELECT f.id, f.photo_id, f.bbox_x, f.bbox_y, f.bbox_w, f.bbox_h,
            (SELECT COUNT(*) FROM faces g WHERE g.photo_id = f.photo_id AND g.id < f.id)
     FROM faces f WHERE f.id = ?1";
pub(crate) const FACES_DELETE_ALL: &str = "DELETE FROM faces";
pub(crate) const SAMPLES_DELETE_ALL: &str = "DELETE FROM enrollment_samples";
pub(crate) const UNNAMED_LETTERS_ALL: &str = "SELECT face_id, letter FROM unnamed_letters";
pub(crate) const UNNAMED_LETTERS_UPSERT: &str =
    "INSERT INTO unnamed_letters(face_id, letter) VALUES (?1, ?2)
     ON CONFLICT(face_id) DO UPDATE SET letter = excluded.letter";
pub(crate) const UNNAMED_LETTERS_DELETE_ALL: &str = "DELETE FROM unnamed_letters";
pub(crate) const FACES_COUNT: &str = "SELECT COUNT(*) FROM faces";
pub(crate) const SAMPLES_COUNT: &str = "SELECT COUNT(*) FROM enrollment_samples";
pub(crate) const SAMPLES_COUNT_OF: &str =
    "SELECT COUNT(*) FROM enrollment_samples WHERE person_id = ?1";
pub(crate) const PERSON_DECISIONS_COUNT: &str = "SELECT COUNT(*) FROM assignments
     WHERE person_id = ?1
        OR face_id IN (SELECT face_id FROM assignment_candidates WHERE person_id = ?1)";
pub(crate) const PERSON_DECISIONS_DELETE: &str = "DELETE FROM assignments
     WHERE person_id = ?1
        OR face_id IN (SELECT face_id FROM assignment_candidates WHERE person_id = ?1)";
pub(crate) const PERSON_HISTORY_DELETE: &str =
    "DELETE FROM assignment_history WHERE old_person_id = ?1 OR new_person_id = ?1";
pub(crate) const PERSON_EXPORT_ITEMS_DELETE: &str = "DELETE FROM export_items WHERE person_id = ?1";
pub(crate) const PERSON_SAMPLES_DELETE: &str =
    "DELETE FROM enrollment_samples WHERE person_id = ?1";
pub(crate) const PERSON_DELETE: &str = "DELETE FROM people WHERE id = ?1";
pub(crate) const RECENT_ERRORS: &str =
    "SELECT content_key, status, attempts, last_error, updated_at FROM photos
     WHERE last_error IS NOT NULL ORDER BY updated_at DESC, id DESC LIMIT ?1";
pub(crate) const EXPORT_ITEM_STATUS_COUNTS: &str =
    "SELECT status, COUNT(*) FROM export_items GROUP BY status";
pub(crate) const PHOTOS_REQUEUE_OTHER_MODEL: &str =
    "UPDATE photos SET status = 'pending', attempts = 0, last_error = NULL, updated_at = ?2
     WHERE status = 'done' AND id IN (SELECT DISTINCT photo_id FROM faces WHERE model_id <> ?1)";
pub(crate) const FACES_COUNT_OTHER_MODEL: &str = "SELECT COUNT(*) FROM faces WHERE model_id <> ?1";
pub(crate) const FACES_DELETE_OTHER_MODEL: &str = "DELETE FROM faces WHERE model_id <> ?1";
