//! In-memory fakes of every port, for tests of this and later crates.
//! Enabled by `cfg(test)` or the `testing` feature.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

pub mod deterministic;

use crate::content_key::ContentKey;
use crate::face::{
    AnalyzedFace, BoundingBox, Detection, Embedding, FaceQuality, Landmarks, MIN_FACE_PX,
};
use crate::ids::{FaceId, PersonId, PhotoId, RootId};
use crate::matching::{Gallery, MatchDecision};
use crate::photo::{Photo, PhotoEvent, PhotoStatus, transition};
use crate::ports::{
    DecodeError, DecodedImage, EngineError, FaceEngine, PhotoDecoder, PhotoLocation, ProgressEvent,
    ProgressSink, ProjectStore, StatusCounts, StoreError,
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

#[derive(Debug, Default)]
struct Inner {
    photos: BTreeMap<PhotoId, Photo>,
    faces: Vec<StoredFace>,
    decisions: HashMap<FaceId, MatchDecision>,
    manual: HashMap<FaceId, PersonId>,
    people: Vec<(PersonId, String, Option<String>)>,
    samples: Vec<(PersonId, Embedding, String)>,
    next_photo: i64,
    next_face: i64,
    next_person: i64,
    claimed_total: usize,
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

    /// Records a manual decision (as the review UI would).
    pub fn set_manual(&self, face: FaceId, person: PersonId) {
        self.lock().manual.insert(face, person);
    }

    /// The manual decision of a face, if any.
    pub fn manual(&self, face: FaceId) -> Option<PersonId> {
        self.lock().manual.get(&face).copied()
    }

    /// The stored automatic decision of a face, if any.
    pub fn decision(&self, face: FaceId) -> Option<MatchDecision> {
        self.lock().decisions.get(&face).cloned()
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
            .filter(|f| !g.manual.contains_key(&f.id))
            .map(|f| (f.id, f.face.embedding.clone(), f.face.quality))
            .collect())
    }

    fn save_decisions(&self, decisions: Vec<(FaceId, MatchDecision)>) -> Result<(), StoreError> {
        let mut g = self.lock();
        for (face, decision) in decisions {
            if !g.manual.contains_key(&face) {
                g.decisions.insert(face, decision);
            }
        }
        Ok(())
    }
}

// -------------------------------------------------------------- decoder

/// Scripted decoder: every path decodes fine (image bytes = the path) unless
/// scripted otherwise.
#[derive(Debug, Default)]
pub struct FakeDecoder {
    script: HashMap<String, DecodeError>,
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

    /// Makes `rel_path` report `Corrupt`.
    pub fn corrupt(self, rel_path: &str) -> Self {
        self.fail(rel_path, DecodeError::Corrupt("scripted".into()))
    }

    /// Makes `rel_path` report `Unsupported`.
    pub fn unsupported(self, rel_path: &str) -> Self {
        self.fail(rel_path, DecodeError::Unsupported("scripted".into()))
    }
}

impl PhotoDecoder for FakeDecoder {
    fn decode(&self, location: &PhotoLocation) -> Result<DecodedImage, DecodeError> {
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
