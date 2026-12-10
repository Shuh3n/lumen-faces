//! In-memory fakes of every port, for tests of this and later crates.
//! Enabled by `cfg(test)` or the `testing` feature.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

pub mod deterministic;

use crate::calibration::LabeledScores;
use crate::content_key::ContentKey;
use crate::enrollment::EnrollmentStore;
use crate::face::{
    AnalyzedFace, BoundingBox, Detection, Embedding, FaceQuality, Landmarks, MIN_FACE_PX,
};
use crate::ids::{FaceId, PersonId, PhotoId, RootId};
use crate::matching::{Gallery, MatchDecision, MatchPolicy};
use crate::photo::{Photo, PhotoEvent, PhotoStatus, transition};
use crate::ports::{
    DecodeError, DecodedImage, EngineError, FaceEngine, PhotoDecoder, PhotoLocation, ProgressEvent,
    ProgressSink, ProjectStore, StatusCounts, StoreError,
};
use crate::review::{
    Candidate, DecisionKind, GalleryItem, GalleryPage, ReviewItem, ReviewPage, ReviewStore,
    UserDecision,
};

/// Builds a face with the given embedding values and shorter side in pixels.
pub fn face(values: &[f32], side_px: f32) -> AnalyzedFace {
    let bbox = BoundingBox {
        x: 0.0,
        y: 0.0,
        width: side_px,
        height: side_px,
    };
    AnalyzedFace {
        detection: Detection {
            bbox,
            landmarks: Landmarks([[0.0; 2]; 5]),
            score: 0.9,
        },
        embedding: Embedding::new(values.to_vec()).expect("test embedding must be valid"),
        quality: FaceQuality::from_bbox(&bbox, MIN_FACE_PX),
    }
}

// ---------------------------------------------------------------- store

/// A face as persisted by [`FakeStore`].
#[derive(Clone, Debug)]
pub struct StoredFace {
    /// Face id.
    pub id: FaceId,
    /// Owning photo.
    pub photo_id: PhotoId,
    /// The analyzed face.
    pub face: AnalyzedFace,
    /// Model that produced it.
    pub model_id: String,
}

/// What a user decision changes about a face; snapshotted for undo.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct UserState {
    manual: Option<PersonId>,
    rejected: bool,
    score: Option<f32>,
    skipped: bool,
}

#[derive(Debug)]
struct UndoRecord {
    face: FaceId,
    previous: UserState,
}

#[derive(Debug, Default)]
struct Inner {
    photos: BTreeMap<PhotoId, Photo>,
    faces: Vec<StoredFace>,
    /// Automatic decisions. Kept (with their candidates) under a human
    /// decision so undo and candidate scores keep working.
    decisions: HashMap<FaceId, MatchDecision>,
    manual: HashMap<FaceId, PersonId>,
    rejected: HashSet<FaceId>,
    user_scores: HashMap<FaceId, f32>,
    skipped: HashSet<FaceId>,
    undo_log: Vec<UndoRecord>,
    thresholds: Option<MatchPolicy>,
    people: Vec<(PersonId, String, Option<String>)>,
    refs: HashMap<PersonId, String>,
    samples: Vec<(PersonId, Embedding, String)>,
    sample_keys: HashSet<(PersonId, ContentKey)>,
    next_photo: i64,
    next_face: i64,
    next_person: i64,
    claimed_total: usize,
}

impl Inner {
    fn is_human(&self, face: FaceId) -> bool {
        self.manual.contains_key(&face) || self.rejected.contains(&face)
    }

    fn user_state(&self, face: FaceId) -> UserState {
        UserState {
            manual: self.manual.get(&face).copied(),
            rejected: self.rejected.contains(&face),
            score: self.user_scores.get(&face).copied(),
            skipped: self.skipped.contains(&face),
        }
    }

    fn set_user_state(&mut self, face: FaceId, state: UserState) {
        match state.manual {
            Some(p) => self.manual.insert(face, p),
            None => self.manual.remove(&face),
        };
        if state.rejected {
            self.rejected.insert(face);
        } else {
            self.rejected.remove(&face);
        }
        match state.score {
            Some(s) => self.user_scores.insert(face, s),
            None => self.user_scores.remove(&face),
        };
        if state.skipped {
            self.skipped.insert(face);
        } else {
            self.skipped.remove(&face);
        }
    }

    fn person_name(&self, person: PersonId) -> String {
        self.people
            .iter()
            .find(|p| p.0 == person)
            .map(|p| p.1.clone())
            .unwrap_or_default()
    }

    fn stored_face(&self, face: FaceId) -> Option<&StoredFace> {
        self.faces.iter().find(|f| f.id == face)
    }
}

/// Candidates a decision carries (empty for `Auto`).
fn candidates_of(decision: &MatchDecision) -> Vec<(PersonId, f32)> {
    match decision {
        MatchDecision::Auto { .. } => vec![],
        MatchDecision::Review { candidates } => candidates.clone(),
        MatchDecision::Unknown { best } => best.iter().copied().collect(),
    }
}

/// Best score of an automatic decision.
fn score_of(decision: &MatchDecision) -> Option<f32> {
    match decision {
        MatchDecision::Auto { score, .. } => Some(*score),
        other => candidates_of(other).first().map(|c| c.1),
    }
}

/// Faithful in-memory [`ProjectStore`], including transitions, attempts and
/// manual decisions.
#[derive(Debug, Default)]
pub struct FakeStore {
    inner: Mutex<Inner>,
}

impl FakeStore {
    /// Empty store.
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().expect("fake store poisoned")
    }

    /// Adds a `Pending` photo under root 1.
    pub fn add_photo(&self, rel_path: &str) -> PhotoId {
        let mut g = self.lock();
        g.next_photo += 1;
        let id = PhotoId(g.next_photo);
        let key = ContentKey::from_bytes(*blake3::hash(rel_path.as_bytes()).as_bytes());
        g.photos.insert(
            id,
            Photo {
                id,
                content_key: key,
                root_id: RootId(1),
                rel_path: rel_path.to_owned(),
                status: PhotoStatus::Pending,
                attempts: 0,
                last_error: None,
            },
        );
        id
    }

    /// Adds `Pending` photos `p000.jpg`, `p001.jpg`, ...
    pub fn add_photos(&self, n: usize) -> Vec<PhotoId> {
        (0..n)
            .map(|i| self.add_photo(&format!("p{i:03}.jpg")))
            .collect()
    }

    /// Forces a status (simulates a crash leaving photos in flight).
    pub fn force_status(&self, id: PhotoId, status: PhotoStatus) {
        self.lock()
            .photos
            .get_mut(&id)
            .expect("unknown photo")
            .status = status;
    }

    /// Returns a copy of a photo.
    pub fn photo(&self, id: PhotoId) -> Photo {
        self.lock().photos.get(&id).expect("unknown photo").clone()
    }

    /// Total photos ever handed out by `claim_next`.
    pub fn claimed_total(&self) -> usize {
        self.lock().claimed_total
    }

    /// Order-independent view: `(rel_path, status, attempts, face embeddings)`.
    pub fn snapshot(&self) -> Vec<(String, PhotoStatus, u32, Vec<Vec<f32>>)> {
        let g = self.lock();
        let mut out: Vec<_> = g
            .photos
            .values()
            .map(|p| {
                let faces = g
                    .faces
                    .iter()
                    .filter(|f| f.photo_id == p.id)
                    .map(|f| f.face.embedding.as_slice().to_vec())
                    .collect();
                (p.rel_path.clone(), p.status, p.attempts, faces)
            })
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    /// All stored faces.
    pub fn faces(&self) -> Vec<StoredFace> {
        self.lock().faces.clone()
    }

    /// Seeds a manual decision directly (no undo record). Use
    /// [`ReviewStore::decide`] to go through the real path.
    pub fn set_manual(&self, face: FaceId, person: PersonId) {
        let mut g = self.lock();
        g.rejected.remove(&face);
        g.manual.insert(face, person);
    }

    /// The manual decision of a face, if any.
    pub fn manual(&self, face: FaceId) -> Option<PersonId> {
        self.lock().manual.get(&face).copied()
    }

    /// True when a human rejected the face.
    pub fn is_rejected(&self, face: FaceId) -> bool {
        self.lock().rejected.contains(&face)
    }

    /// The stored automatic decision of a face; `None` when there is none or
    /// a human decided the face.
    pub fn decision(&self, face: FaceId) -> Option<MatchDecision> {
        let g = self.lock();
        if g.is_human(face) {
            return None;
        }
        g.decisions.get(&face).cloned()
    }

    /// Stored enrollment samples as `(person, source)`.
    pub fn sample_sources(&self) -> Vec<(PersonId, String)> {
        self.lock()
            .samples
            .iter()
            .map(|(p, _, s)| (*p, s.clone()))
            .collect()
    }

    /// Number of people.
    pub fn person_count(&self) -> usize {
        self.lock().people.len()
    }

    fn apply(&self, id: PhotoId, event: PhotoEvent, error: Option<&str>) -> Result<(), StoreError> {
        let mut g = self.lock();
        let photo = g.photos.get_mut(&id).ok_or(StoreError::PhotoNotFound(id))?;
        photo.apply(event)?;
        if let Some(e) = error {
            photo.last_error = Some(e.to_owned());
        }
        Ok(())
    }
}

impl ProjectStore for FakeStore {
    fn recover_in_flight(&self) -> Result<usize, StoreError> {
        let mut g = self.lock();
        let mut n = 0;
        for p in g.photos.values_mut() {
            if p.status == PhotoStatus::Processing {
                let (s, a) = transition(p.status, p.attempts, PhotoEvent::RecoverInFlight)?;
                p.status = s;
                p.attempts = a;
                n += 1;
            }
        }
        Ok(n)
    }

    fn claim_next(&self, after: Option<PhotoId>, n: usize) -> Result<Vec<Photo>, StoreError> {
        let mut g = self.lock();
        let ids: Vec<PhotoId> = g
            .photos
            .values()
            .filter(|p| p.status == PhotoStatus::Pending && after.is_none_or(|a| p.id > a))
            .take(n)
            .map(|p| p.id)
            .collect();
        let mut out = Vec::new();
        for id in ids {
            let p = g.photos.get_mut(&id).expect("id just listed");
            p.apply(PhotoEvent::Claim)?;
            out.push(p.clone());
        }
        g.claimed_total += out.len();
        Ok(out)
    }

    fn complete(
        &self,
        photo_id: PhotoId,
        faces: Vec<AnalyzedFace>,
        model_id: &str,
    ) -> Result<(), StoreError> {
        let mut g = self.lock();
        let photo = g
            .photos
            .get_mut(&photo_id)
            .ok_or(StoreError::PhotoNotFound(photo_id))?;
        photo.apply(PhotoEvent::Complete)?;
        for face in faces {
            g.next_face += 1;
            let id = FaceId(g.next_face);
            g.faces.push(StoredFace {
                id,
                photo_id,
                face,
                model_id: model_id.to_owned(),
            });
        }
        Ok(())
    }

    fn fail(&self, photo_id: PhotoId, reason: &str) -> Result<(), StoreError> {
        self.apply(photo_id, PhotoEvent::Fail, Some(reason))
    }

    fn release(&self, photo_id: PhotoId) -> Result<(), StoreError> {
        self.apply(photo_id, PhotoEvent::RecoverInFlight, None)
    }

    fn mark_missing(&self, photo_id: PhotoId) -> Result<(), StoreError> {
        self.apply(photo_id, PhotoEvent::NotFound, None)
    }

    fn mark_unsupported(&self, photo_id: PhotoId, reason: &str) -> Result<(), StoreError> {
        self.apply(photo_id, PhotoEvent::Unsupported, Some(reason))
    }

    fn counts(&self) -> Result<StatusCounts, StoreError> {
        let g = self.lock();
        let mut c = StatusCounts::default();
        for p in g.photos.values() {
            match p.status {
                PhotoStatus::Pending => c.pending += 1,
                PhotoStatus::Processing => c.processing += 1,
                PhotoStatus::Done => c.done += 1,
                PhotoStatus::Failed => c.failed += 1,
                PhotoStatus::Missing => c.missing += 1,
                PhotoStatus::Unsupported => c.unsupported += 1,
            }
        }
        Ok(c)
    }

    fn add_person(&self, name: &str, group: Option<&str>) -> Result<PersonId, StoreError> {
        let mut g = self.lock();
        g.next_person += 1;
        let id = PersonId(g.next_person);
        g.people
            .push((id, name.to_owned(), group.map(str::to_owned)));
        Ok(id)
    }

    fn add_enrollment_sample(
        &self,
        person: PersonId,
        embedding: &Embedding,
        source: &str,
    ) -> Result<(), StoreError> {
        self.lock()
            .samples
            .push((person, embedding.clone(), source.to_owned()));
        Ok(())
    }

    fn gallery(&self) -> Result<Gallery, StoreError> {
        let g = self.lock();
        let mut gallery = Gallery::new();
        for (person, emb, _) in &g.samples {
            gallery.add_sample(*person, emb.clone());
        }
        Ok(gallery)
    }

    fn faces_for_matching(&self) -> Result<Vec<(FaceId, Embedding, FaceQuality)>, StoreError> {
        let g = self.lock();
        Ok(g.faces
            .iter()
            .filter(|f| !g.is_human(f.id))
            .map(|f| (f.id, f.face.embedding.clone(), f.face.quality))
            .collect())
    }

    fn save_decisions(&self, decisions: Vec<(FaceId, MatchDecision)>) -> Result<(), StoreError> {
        let mut g = self.lock();
        for (face, decision) in decisions {
            if !g.is_human(face) {
                g.decisions.insert(face, decision);
            }
        }
        Ok(())
    }
}

fn page<T>(mut all: Vec<T>, offset: usize, limit: usize) -> (Vec<T>, usize) {
    let total = all.len();
    let items = all.drain(offset.min(total)..).take(limit).collect();
    (items, total)
}

impl ReviewStore for FakeStore {
    fn review_queue(
        &self,
        include_unknown: bool,
        offset: usize,
        limit: usize,
    ) -> Result<ReviewPage, StoreError> {
        let g = self.lock();
        let mut rows: Vec<(bool, bool, ReviewItem)> = Vec::new();
        for f in &g.faces {
            if g.is_human(f.id) {
                continue;
            }
            let (kind, candidates) = match g.decisions.get(&f.id) {
                Some(d @ MatchDecision::Review { .. }) => (DecisionKind::Review, candidates_of(d)),
                Some(d @ MatchDecision::Unknown { .. }) if include_unknown => {
                    (DecisionKind::Unknown, candidates_of(d))
                }
                _ => continue,
            };
            rows.push((
                g.skipped.contains(&f.id),
                kind == DecisionKind::Unknown,
                ReviewItem {
                    face_id: f.id,
                    photo_id: f.photo_id,
                    bbox: f.face.detection.bbox,
                    quality: f.face.quality,
                    decision: kind,
                    candidates: candidates
                        .into_iter()
                        .map(|(person, score)| Candidate {
                            person,
                            name: g.person_name(person),
                            score,
                        })
                        .collect(),
                },
            ));
        }
        let top = |item: &ReviewItem| item.candidates.first().map(|c| (c.person, c.score));
        rows.sort_by(|a, b| {
            let (ta, tb) = (top(&a.2), top(&b.2));
            a.0.cmp(&b.0)
                .then(a.1.cmp(&b.1))
                .then(ta.is_none().cmp(&tb.is_none()))
                .then(ta.map(|t| t.0).cmp(&tb.map(|t| t.0)))
                .then(
                    tb.map_or(-1.0, |t| t.1)
                        .total_cmp(&ta.map_or(-1.0, |t| t.1)),
                )
                .then(a.2.face_id.cmp(&b.2.face_id))
        });
        let (items, total) = page(rows.into_iter().map(|r| r.2).collect(), offset, limit);
        Ok(ReviewPage { items, total })
    }

    fn person_gallery(
        &self,
        person: PersonId,
        offset: usize,
        limit: usize,
    ) -> Result<GalleryPage, StoreError> {
        let g = self.lock();
        let mut rows: Vec<GalleryItem> = Vec::new();
        for f in &g.faces {
            let (source, score) = if g.manual.get(&f.id) == Some(&person) {
                (DecisionKind::Manual, g.user_scores.get(&f.id).copied())
            } else if !g.is_human(f.id)
                && let Some(MatchDecision::Auto { person: p, score }) = g.decisions.get(&f.id)
                && *p == person
            {
                (DecisionKind::Auto, Some(*score))
            } else {
                continue;
            };
            rows.push(GalleryItem {
                face_id: f.id,
                photo_id: f.photo_id,
                bbox: f.face.detection.bbox,
                quality: f.face.quality,
                source,
                score,
            });
        }
        rows.sort_by(|a, b| {
            (a.source == DecisionKind::Manual)
                .cmp(&(b.source == DecisionKind::Manual))
                .then(a.score.unwrap_or(9.0).total_cmp(&b.score.unwrap_or(9.0)))
                .then(a.face_id.cmp(&b.face_id))
        });
        let (items, total) = page(rows, offset, limit);
        Ok(GalleryPage { items, total })
    }

    fn decide(&self, face: FaceId, decision: UserDecision) -> Result<(), StoreError> {
        let mut g = self.lock();
        if g.stored_face(face).is_none() {
            return Err(StoreError::Backend(format!("face {face} not found")));
        }
        let previous = g.user_state(face);
        let human = g.is_human(face);
        let auto = g.decisions.get(&face).cloned();
        let next = match decision {
            UserDecision::Confirm(person) => {
                if !g.people.iter().any(|p| p.0 == person) {
                    return Err(StoreError::Backend(format!("person {person} not found")));
                }
                if previous.manual == Some(person) {
                    return Ok(());
                }
                let score = match &auto {
                    Some(MatchDecision::Auto { person: p, score }) if !human && *p == person => {
                        Some(*score)
                    }
                    Some(d) => candidates_of(d)
                        .into_iter()
                        .find(|c| c.0 == person)
                        .map(|c| c.1),
                    None => None,
                };
                UserState {
                    manual: Some(person),
                    rejected: false,
                    score,
                    skipped: false,
                }
            }
            UserDecision::Reject => {
                if previous.rejected {
                    return Ok(());
                }
                let score = if human {
                    previous.score
                } else {
                    auto.as_ref().and_then(score_of)
                };
                UserState {
                    manual: None,
                    rejected: true,
                    score,
                    skipped: false,
                }
            }
            UserDecision::Skip => {
                let queued = matches!(
                    auto,
                    Some(MatchDecision::Review { .. } | MatchDecision::Unknown { .. })
                );
                if human || previous.skipped || !queued {
                    return Ok(());
                }
                UserState {
                    skipped: true,
                    ..previous
                }
            }
        };
        g.undo_log.push(UndoRecord { face, previous });
        g.set_user_state(face, next);
        Ok(())
    }

    fn undo(&self, n: usize) -> Result<Vec<FaceId>, StoreError> {
        let mut g = self.lock();
        let mut reverted = Vec::new();
        for _ in 0..n {
            let Some(record) = g.undo_log.pop() else {
                break;
            };
            g.set_user_state(record.face, record.previous);
            reverted.push(record.face);
        }
        Ok(reverted)
    }

    fn undo_depth(&self) -> Result<usize, StoreError> {
        Ok(self.lock().undo_log.len())
    }

    fn labeled_scores(&self) -> Result<LabeledScores, StoreError> {
        let g = self.lock();
        let mut labels = LabeledScores::default();
        for face in g.manual.keys() {
            labels.positives.extend(g.user_scores.get(face));
        }
        for face in &g.rejected {
            labels.negatives.extend(g.user_scores.get(face));
        }
        Ok(labels)
    }

    fn thresholds(&self) -> Result<Option<MatchPolicy>, StoreError> {
        Ok(self.lock().thresholds)
    }

    fn set_thresholds(&self, policy: &MatchPolicy) -> Result<(), StoreError> {
        self.lock().thresholds = Some(*policy);
        Ok(())
    }

    fn clear_thresholds(&self) -> Result<(), StoreError> {
        self.lock().thresholds = None;
        Ok(())
    }
}

impl EnrollmentStore for FakeStore {
    fn find_person_for_folder(
        &self,
        folder_ref: &str,
        name: &str,
    ) -> Result<Option<PersonId>, StoreError> {
        let mut g = self.lock();
        if let Some((id, _)) = g.refs.iter().find(|(_, r)| r.as_str() == folder_ref) {
            return Ok(Some(*id));
        }
        let wanted = name.to_lowercase();
        let legacy = g
            .people
            .iter()
            .find(|p| !g.refs.contains_key(&p.0) && p.1.to_lowercase() == wanted)
            .map(|p| p.0);
        if let Some(id) = legacy {
            g.refs.insert(id, folder_ref.to_owned());
        }
        Ok(legacy)
    }

    fn add_person_with_ref(
        &self,
        name: &str,
        group: Option<&str>,
        folder_ref: &str,
    ) -> Result<PersonId, StoreError> {
        let id = self.add_person(name, group)?;
        self.lock().refs.insert(id, folder_ref.to_owned());
        Ok(id)
    }

    fn has_enrollment_sample(
        &self,
        person: PersonId,
        key: &ContentKey,
    ) -> Result<bool, StoreError> {
        Ok(self.lock().sample_keys.contains(&(person, *key)))
    }

    fn add_keyed_enrollment_sample(
        &self,
        person: PersonId,
        embedding: &Embedding,
        source: &str,
        key: &ContentKey,
    ) -> Result<bool, StoreError> {
        let mut g = self.lock();
        if !g.sample_keys.insert((person, *key)) {
            return Ok(false);
        }
        g.samples
            .push((person, embedding.clone(), source.to_owned()));
        Ok(true)
    }
}

// -------------------------------------------------------------- decoder

/// Scripted decoder: every path decodes fine (image bytes = the path) unless
/// scripted otherwise.
#[derive(Debug, Default)]
pub struct FakeDecoder {
    script: HashMap<String, DecodeError>,
    hang_on: HashMap<String, Arc<Gate>>,
    root_gone: bool,
}

impl FakeDecoder {
    /// Decoder that succeeds for everything.
    pub fn new() -> Self {
        Self::default()
    }

    /// Makes `rel_path` fail with `error`.
    pub fn fail(mut self, rel_path: &str, error: DecodeError) -> Self {
        self.script.insert(rel_path.to_owned(), error);
        self
    }

    /// Makes `rel_path` report `NotFound`.
    pub fn not_found(self, rel_path: &str) -> Self {
        self.fail(rel_path, DecodeError::NotFound)
    }

    /// Makes `rel_path` report `RootUnavailable` (its drive is unplugged).
    pub fn root_unavailable(self, rel_path: &str) -> Self {
        self.fail(rel_path, DecodeError::RootUnavailable)
    }

    /// Makes `rel_path` report `Corrupt`.
    pub fn corrupt(self, rel_path: &str) -> Self {
        self.fail(rel_path, DecodeError::Corrupt("scripted".into()))
    }

    /// Makes decoding `rel_path` block until `gate` opens (a read that never returns).
    pub fn hang_on(mut self, rel_path: &str, gate: &Arc<Gate>) -> Self {
        self.hang_on.insert(rel_path.to_owned(), Arc::clone(gate));
        self
    }

    /// The library root answers no more: `root_reachable` says no.
    pub fn with_root_gone(mut self) -> Self {
        self.root_gone = true;
        self
    }

    /// Makes `rel_path` report `Unsupported`.
    pub fn unsupported(self, rel_path: &str) -> Self {
        self.fail(rel_path, DecodeError::Unsupported("scripted".into()))
    }
}

impl PhotoDecoder for FakeDecoder {
    fn root_reachable(&self, _root: crate::ids::RootId) -> bool {
        !self.root_gone
    }

    fn decode(&self, location: &PhotoLocation) -> Result<DecodedImage, DecodeError> {
        if let Some(gate) = self.hang_on.get(&location.rel_path) {
            gate.wait();
        }
        if let Some(err) = self.script.get(&location.rel_path) {
            return Err(err.clone());
        }
        let rgb = location.rel_path.as_bytes().to_vec();
        Ok(DecodedImage {
            width: rgb.len() as u32,
            height: 1,
            rgb,
        })
    }
}

/// Decoded image whose bytes are `name` (what [`FakeDecoder`] produces).
pub fn image_named(name: &str) -> DecodedImage {
    let rgb = name.as_bytes().to_vec();
    DecodedImage {
        width: rgb.len() as u32,
        height: 1,
        rgb,
    }
}

// --------------------------------------------------------------- engine

/// Deterministic engine: one good face per image with an embedding derived
/// from the image bytes, unless scripted.
#[derive(Debug, Default)]
pub struct FakeEngine {
    delay: Duration,
    fail_on: HashSet<Vec<u8>>,
    device_lost_on: HashSet<Vec<u8>>,
    device_lost_once: HashSet<Vec<u8>>,
    faces_for: HashMap<Vec<u8>, Vec<AnalyzedFace>>,
    recoverable: bool,
    recoveries: usize,
    hang_on: HashMap<Vec<u8>, Arc<Gate>>,
}

/// A door that blocks threads until opened; scripts a stuck engine call.
#[derive(Debug, Default)]
pub struct Gate {
    open: Mutex<bool>,
    cond: Condvar,
    entered: std::sync::atomic::AtomicUsize,
}

impl Gate {
    /// A closed gate.
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Opens the gate; blocked threads continue, later waiters pass at once.
    pub fn open(&self) {
        *self.open.lock().expect("gate poisoned") = true;
        self.cond.notify_all();
    }

    /// How many threads have reached [`Gate::wait`] so far (lets a test know a scripted call
    /// really started, instead of guessing from timing).
    pub fn entered(&self) -> usize {
        self.entered.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Blocks until the gate is open.
    pub fn wait(&self) {
        self.entered
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let mut open = self.open.lock().expect("gate poisoned");
        while !*open {
            open = self.cond.wait(open).expect("gate poisoned");
        }
    }
}

/// Scripted [`crate::disk::DiskSpace`].
#[derive(Clone, Copy, Debug)]
pub struct FixedDisk(Option<u64>);

impl FixedDisk {
    /// Reports exactly `bytes` free.
    pub fn with_free(bytes: u64) -> Self {
        Self(Some(bytes))
    }

    /// The free space cannot be read.
    pub fn unreadable() -> Self {
        Self(None)
    }
}

impl crate::disk::DiskSpace for FixedDisk {
    fn available_bytes(&self, _dir: &std::path::Path) -> std::io::Result<u64> {
        self.0
            .ok_or_else(|| std::io::Error::other("free space unreadable"))
    }
}

impl FakeEngine {
    /// Fast engine.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sleeps this long per image (to exercise pause/stop/backpressure).
    pub fn slow(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }

    /// Fails with `Other` for the image named `name`.
    pub fn failing_on(mut self, name: &str) -> Self {
        self.fail_on.insert(name.as_bytes().to_vec());
        self
    }

    /// Fails with `DeviceLost` for the image named `name`.
    pub fn device_lost_on(mut self, name: &str) -> Self {
        self.device_lost_on.insert(name.as_bytes().to_vec());
        self
    }

    /// Fails with `DeviceLost` the first time the image named `name` is seen.
    pub fn device_lost_once_on(mut self, name: &str) -> Self {
        self.device_lost_once.insert(name.as_bytes().to_vec());
        self
    }

    /// Blocks inside `analyze` for the image named `name` until `gate` opens
    /// (a hung native call).
    pub fn hang_on(mut self, name: &str, gate: &Arc<Gate>) -> Self {
        self.hang_on
            .insert(name.as_bytes().to_vec(), Arc::clone(gate));
        self
    }

    /// Makes `recover` succeed (it fails by default).
    pub fn recoverable(mut self) -> Self {
        self.recoverable = true;
        self
    }

    /// How many times `recover` was called.
    pub fn recoveries(&self) -> usize {
        self.recoveries
    }

    /// Returns exactly `faces` for the image named `name`.
    pub fn with_faces(mut self, name: &str, faces: Vec<AnalyzedFace>) -> Self {
        self.faces_for.insert(name.as_bytes().to_vec(), faces);
        self
    }

    /// The embedding this engine derives from `name` by default.
    pub fn default_embedding(name: &str) -> Embedding {
        let mut v = vec![1.0f32; 8];
        for (pos, b) in name.bytes().enumerate() {
            v[pos % 8] += f32::from(b) * (1.0 + (pos % 5) as f32);
        }
        Embedding::new(v).expect("derived embedding is never zero")
    }
}

impl FaceEngine for FakeEngine {
    fn analyze(&mut self, image: &DecodedImage) -> Result<Vec<AnalyzedFace>, EngineError> {
        if !self.delay.is_zero() {
            thread::sleep(self.delay);
        }
        if let Some(gate) = self.hang_on.get(&image.rgb) {
            gate.wait();
        }
        if self.device_lost_on.contains(&image.rgb) || self.device_lost_once.remove(&image.rgb) {
            return Err(EngineError::DeviceLost("scripted".into()));
        }
        if self.fail_on.contains(&image.rgb) {
            return Err(EngineError::Other("scripted".into()));
        }
        if let Some(faces) = self.faces_for.get(&image.rgb) {
            return Ok(faces.clone());
        }
        let name = String::from_utf8_lossy(&image.rgb).into_owned();
        let mut f = face(&[1.0], 100.0);
        f.embedding = Self::default_embedding(&name);
        Ok(vec![f])
    }

    fn model_id(&self) -> &str {
        "fake-model-v1"
    }

    fn recover(&mut self, reason: &str) -> Result<(), EngineError> {
        self.recoveries += 1;
        if self.recoverable {
            Ok(())
        } else {
            Err(EngineError::Other(format!("cannot recover from: {reason}")))
        }
    }
}

// ----------------------------------------------------------------- sink

/// Sink that records every event in order.
#[derive(Debug, Default)]
pub struct RecordingSink {
    events: Mutex<Vec<ProgressEvent>>,
}

impl RecordingSink {
    /// Empty sink.
    pub fn new() -> Self {
        Self::default()
    }

    /// Copy of all events so far.
    pub fn events(&self) -> Vec<ProgressEvent> {
        self.events.lock().expect("sink poisoned").clone()
    }

    /// True if an event satisfying `pred` was recorded.
    pub fn any(&self, pred: impl Fn(&ProgressEvent) -> bool) -> bool {
        self.events().iter().any(pred)
    }
}

impl ProgressSink for RecordingSink {
    fn emit(&self, event: ProgressEvent) {
        self.events.lock().expect("sink poisoned").push(event);
    }
}
