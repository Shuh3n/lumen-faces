//! Every SQL statement of the store, in one place. All parameterized.

// ---- meta
pub(crate) const META_GET: &str = "SELECT value FROM meta WHERE key = ?1";
pub(crate) const META_SET: &str = "INSERT INTO meta(key, value) VALUES (?1, ?2)
     ON CONFLICT(key) DO UPDATE SET value = excluded.value";
pub(crate) const META_INSERT_IF_ABSENT: &str =
    "INSERT OR IGNORE INTO meta(key, value) VALUES (?1, ?2)";
pub(crate) const ACTIVE_MODEL_KEY: &str = "active_model_id";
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

// ---- roots
pub(crate) const ROOT_INSERT: &str = "INSERT INTO library_roots(path, label) VALUES (?1, ?2)";
pub(crate) const ROOTS_ALL: &str = "SELECT id, path, label FROM library_roots ORDER BY id";
pub(crate) const ROOT_PATH: &str = "SELECT path FROM library_roots WHERE id = ?1";
pub(crate) const ROOT_REMAP: &str = "UPDATE library_roots SET path = ?2 WHERE id = ?1";

// ---- people and enrollment
pub(crate) const PERSON_INSERT: &str = "INSERT INTO people(name, group_label) VALUES (?1, ?2)";
pub(crate) const PEOPLE_ALL: &str = "SELECT id, name, group_label FROM people ORDER BY id";
pub(crate) const SAMPLE_INSERT: &str =
    "INSERT INTO enrollment_samples(person_id, source, embedding, model_id, created_at)
     VALUES (?1, ?2, ?3, ?4, ?5)";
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

// ---- summaries
pub(crate) const DECISION_COUNTS: &str = "SELECT source, COUNT(*) FROM assignments GROUP BY source";
pub(crate) const PERSON_PHOTO_COUNTS: &str = "SELECT p.id, p.name, p.group_label,
       (SELECT COUNT(DISTINCT f.photo_id) FROM assignments a JOIN faces f ON f.id = a.face_id
         WHERE a.person_id = p.id AND a.source = 'auto'),
       (SELECT COUNT(DISTINCT f.photo_id) FROM assignments a JOIN faces f ON f.id = a.face_id
         WHERE a.person_id = p.id AND a.source = 'manual')
     FROM people p ORDER BY p.id";
