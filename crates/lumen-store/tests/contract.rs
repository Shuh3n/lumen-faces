//! Contract suite: the same scenarios run against `FakeStore` and
//! `SqliteStore`, so their behavior provably matches.

use lumen_core::face::Embedding;
use lumen_core::ids::{FaceId, PersonId, PhotoId};
use lumen_core::matching::{MatchDecision, MatchPolicy, decide};
use lumen_core::photo::{MAX_ATTEMPTS, Photo, PhotoStatus, TransitionError};
use lumen_core::ports::{ProjectStore, StatusCounts, StoreError};
use lumen_core::testing::{FakeStore, face};
use lumen_store::Project;

/// What a store implementation must expose beyond the port so the shared
/// scenarios can seed and inspect it.
trait Harness {
    fn store(&self) -> &dyn ProjectStore;
    fn add_photos(&self, n: usize) -> Vec<PhotoId>;
    fn photo(&self, id: PhotoId) -> Photo;
    fn face_ids(&self, photo: PhotoId) -> Vec<FaceId>;
    fn decision(&self, face: FaceId) -> Option<MatchDecision>;
    fn set_manual(&self, face: FaceId, person: PersonId);
    fn manual(&self, face: FaceId) -> Option<PersonId>;
}

// ---------------------------------------------------------------- harnesses

struct FakeHarness(FakeStore);

impl FakeHarness {
    fn new() -> Self {
        Self(FakeStore::new())
    }
}

impl Harness for FakeHarness {
    fn store(&self) -> &dyn ProjectStore {
        &self.0
    }
    fn add_photos(&self, n: usize) -> Vec<PhotoId> {
        self.0.add_photos(n)
    }
    fn photo(&self, id: PhotoId) -> Photo {
        self.0.photo(id)
    }
    fn face_ids(&self, photo: PhotoId) -> Vec<FaceId> {
        self.0
            .faces()
            .iter()
            .filter(|f| f.photo_id == photo)
            .map(|f| f.id)
            .collect()
    }
    fn decision(&self, face: FaceId) -> Option<MatchDecision> {
        self.0.decision(face)
    }
    fn set_manual(&self, face: FaceId, person: PersonId) {
        self.0.set_manual(face, person);
    }
    fn manual(&self, face: FaceId) -> Option<PersonId> {
        self.0.manual(face)
    }
}

struct SqliteHarness {
    // Field order matters: the project (and its lock) drops before the dir.
    project: Project,
    _dir: tempfile::TempDir,
}

impl SqliteHarness {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let project = Project::create(&dir.path().join("p.lumen")).expect("create project");
        Self { project, _dir: dir }
    }
}

impl Harness for SqliteHarness {
    fn store(&self) -> &dyn ProjectStore {
        self.project.store()
    }
    fn add_photos(&self, n: usize) -> Vec<PhotoId> {
        let store = self.project.store();
        let root = match store.roots().expect("roots").first() {
            Some(r) => r.id,
            None => store
                .add_root(std::path::Path::new("C:/photos"), "photos")
                .expect("add root"),
        };
        (0..n)
            .map(|i| {
                let rel = format!("p{i:03}.jpg");
                let key = lumen_core::content_key::ContentKey::from_bytes(*blake3_like(&format!(
                    "{}-{i}",
                    store.counts().expect("counts").total()
                )));
                store
                    .upsert_scanned_photo(root, &rel, key)
                    .expect("upsert photo");
                store
                    .photo_by_rel_path(root, &rel)
                    .expect("lookup")
                    .expect("photo exists")
                    .id
            })
            .collect()
    }
    fn photo(&self, id: PhotoId) -> Photo {
        self.project
            .store()
            .photo(id)
            .expect("read photo")
            .expect("photo exists")
    }
    fn face_ids(&self, photo: PhotoId) -> Vec<FaceId> {
        self.project
            .store()
            .faces_of_photo(photo)
            .expect("faces")
            .iter()
            .map(|f| f.id)
            .collect()
    }
    fn decision(&self, face: FaceId) -> Option<MatchDecision> {
        self.project.store().decision(face).expect("decision")
    }
    fn set_manual(&self, face: FaceId, person: PersonId) {
        self.project
            .store()
            .set_manual_decision(face, Some(person))
            .expect("set manual");
    }
    fn manual(&self, face: FaceId) -> Option<PersonId> {
        self.project
            .store()
            .assignment(face)
            .expect("assignment")
            .filter(|a| a.source == lumen_store::AssignmentSource::Manual)
            .and_then(|a| a.person)
    }
}

/// Deterministic 32 distinct bytes from a string (test-only key derivation).
fn blake3_like(seed: &str) -> Box<[u8; 32]> {
    let mut out = [0u8; 32];
    for (i, b) in seed.bytes().enumerate() {
        out[i % 32] = out[i % 32]
            .wrapping_mul(31)
            .wrapping_add(b)
            .wrapping_add(i as u8);
    }
    Box::new(out)
}

// ---------------------------------------------------------------- scenarios

fn ids(photos: &[Photo]) -> Vec<PhotoId> {
    photos.iter().map(|p| p.id).collect()
}

fn claim_orders_ascending_and_marks_processing(h: &dyn Harness) {
    let added = h.add_photos(5);
    let claimed = h.store().claim_next(None, 3).expect("claim");
    assert_eq!(ids(&claimed), added[..3].to_vec());
    assert!(claimed.iter().all(|p| p.status == PhotoStatus::Processing));
    for id in &added[..3] {
        assert_eq!(h.photo(*id).status, PhotoStatus::Processing);
    }
    for id in &added[3..] {
        assert_eq!(h.photo(*id).status, PhotoStatus::Pending);
    }
    // Already claimed photos are never handed out twice.
    let rest = h.store().claim_next(None, 10).expect("claim rest");
    assert_eq!(ids(&rest), added[3..].to_vec());
    assert!(h.store().claim_next(None, 10).expect("empty").is_empty());
}

fn claim_respects_cursor(h: &dyn Harness) {
    let added = h.add_photos(5);
    let claimed = h.store().claim_next(Some(added[1]), 10).expect("claim");
    assert_eq!(ids(&claimed), added[2..].to_vec());
    assert_eq!(h.photo(added[0]).status, PhotoStatus::Pending);
    assert_eq!(h.photo(added[1]).status, PhotoStatus::Pending);
}

fn claim_zero_claims_nothing(h: &dyn Harness) {
    let added = h.add_photos(2);
    assert!(h.store().claim_next(None, 0).expect("claim").is_empty());
    assert_eq!(h.photo(added[0]).status, PhotoStatus::Pending);
}

fn complete_stores_faces_and_marks_done(h: &dyn Harness) {
    let added = h.add_photos(2);
    h.store().claim_next(None, 2).expect("claim");
    h.store()
        .complete(
            added[0],
            vec![face(&[1.0, 0.0], 100.0), face(&[0.0, 1.0], 30.0)],
            "m1",
        )
        .expect("complete");
    assert_eq!(h.photo(added[0]).status, PhotoStatus::Done);
    assert_eq!(h.face_ids(added[0]).len(), 2);
    // A photo with no faces completes too.
    h.store()
        .complete(added[1], vec![], "m1")
        .expect("complete empty");
    assert_eq!(h.photo(added[1]).status, PhotoStatus::Done);
    assert!(h.face_ids(added[1]).is_empty());
}

fn complete_requires_processing_and_stores_nothing_otherwise(h: &dyn Harness) {
    let added = h.add_photos(1);
    let err = h
        .store()
        .complete(added[0], vec![face(&[1.0], 100.0)], "m1")
        .expect_err("pending photo cannot complete");
    assert!(matches!(
        err,
        StoreError::Transition(TransitionError {
            from: PhotoStatus::Pending,
            ..
        })
    ));
    assert_eq!(h.photo(added[0]).status, PhotoStatus::Pending);
    assert!(h.face_ids(added[0]).is_empty());
    assert!(h.store().faces_for_matching().expect("faces").is_empty());
}

fn fail_retries_then_gives_up_at_max_attempts(h: &dyn Harness) {
    let added = h.add_photos(1);
    for attempt in 1..=MAX_ATTEMPTS {
        h.store().claim_next(None, 1).expect("claim");
        h.store()
            .fail(added[0], &format!("boom {attempt}"))
            .expect("fail");
        let p = h.photo(added[0]);
        assert_eq!(p.attempts, attempt);
        assert_eq!(
            p.last_error.as_deref(),
            Some(format!("boom {attempt}").as_str())
        );
        let expected = if attempt >= MAX_ATTEMPTS {
            PhotoStatus::Failed
        } else {
            PhotoStatus::Pending
        };
        assert_eq!(p.status, expected);
    }
    assert!(h.store().claim_next(None, 1).expect("claim").is_empty());
}

fn missing_from_processing_or_pending_only(h: &dyn Harness) {
    let added = h.add_photos(3);
    h.store()
        .mark_missing(added[2])
        .expect("pending -> missing");
    assert_eq!(h.photo(added[2]).status, PhotoStatus::Missing);
    h.store().claim_next(None, 1).expect("claim");
    h.store()
        .mark_missing(added[0])
        .expect("processing -> missing");
    assert_eq!(h.photo(added[0]).status, PhotoStatus::Missing);
    // Done cannot go missing through the port.
    h.store().claim_next(None, 1).expect("claim");
    h.store()
        .complete(added[1], vec![], "m1")
        .expect("complete");
    assert!(matches!(
        h.store().mark_missing(added[1]),
        Err(StoreError::Transition(_))
    ));
    assert_eq!(h.photo(added[1]).status, PhotoStatus::Done);
}

fn unsupported_records_reason(h: &dyn Harness) {
    let added = h.add_photos(1);
    h.store().claim_next(None, 1).expect("claim");
    h.store()
        .mark_unsupported(added[0], "HEIC")
        .expect("unsupported");
    let p = h.photo(added[0]);
    assert_eq!(p.status, PhotoStatus::Unsupported);
    assert_eq!(p.last_error.as_deref(), Some("HEIC"));
}

fn unknown_photo_is_reported(h: &dyn Harness) {
    let ghost = PhotoId(9_999);
    let s = h.store();
    assert_eq!(
        s.complete(ghost, vec![], "m"),
        Err(StoreError::PhotoNotFound(ghost))
    );
    assert_eq!(s.fail(ghost, "x"), Err(StoreError::PhotoNotFound(ghost)));
    assert_eq!(s.mark_missing(ghost), Err(StoreError::PhotoNotFound(ghost)));
    assert_eq!(
        s.mark_unsupported(ghost, "x"),
        Err(StoreError::PhotoNotFound(ghost))
    );
}

fn recover_returns_processing_to_pending_keeping_attempts(h: &dyn Harness) {
    let added = h.add_photos(3);
    h.store().claim_next(None, 1).expect("claim");
    h.store().fail(added[0], "once").expect("fail"); // attempts = 1, pending again
    h.store().claim_next(None, 3).expect("claim all"); // all processing
    assert_eq!(h.store().recover_in_flight().expect("recover"), 3);
    for id in &added {
        assert_eq!(h.photo(*id).status, PhotoStatus::Pending);
    }
    assert_eq!(h.photo(added[0]).attempts, 1);
    assert_eq!(h.store().recover_in_flight().expect("recover"), 0);
}

fn counts_cover_every_status(h: &dyn Harness) {
    let added = h.add_photos(6);
    let s = h.store();
    s.claim_next(None, 5).expect("claim");
    s.complete(added[0], vec![], "m").expect("done");
    s.fail(added[1], "x").expect("pending again, attempts 1");
    s.mark_missing(added[2]).expect("missing");
    s.mark_unsupported(added[3], "raw").expect("unsupported");
    // added[4] stays processing, added[5] pending.
    s.claim_next(None, 0).expect("noop");
    let mut c = s.counts().expect("counts");
    assert_eq!(c.total(), 6);
    c = StatusCounts { ..c };
    assert_eq!(
        (
            c.pending,
            c.processing,
            c.done,
            c.failed,
            c.missing,
            c.unsupported
        ),
        (2, 1, 1, 0, 1, 1)
    );
}

fn gallery_matches_enrolled_samples(h: &dyn Harness) {
    let s = h.store();
    assert!(s.gallery().expect("gallery").is_empty());
    let ana = s.add_person("Ana", Some("Cabin 1")).expect("person");
    let bea = s.add_person("Bea", None).expect("person");
    assert_ne!(ana, bea);
    let e = |v: &[f32]| Embedding::new(v.to_vec()).expect("embedding");
    s.add_enrollment_sample(ana, &e(&[1.0, 0.0]), "ana-1.jpg")
        .expect("sample");
    s.add_enrollment_sample(bea, &e(&[0.0, 1.0]), "bea-1.jpg")
        .expect("sample");
    let gallery = s.gallery().expect("gallery");
    assert!(!gallery.is_empty());
    let policy = MatchPolicy::new(0.8, 0.5, 0.1).expect("policy");
    let d = decide(
        &e(&[1.0, 0.0]),
        lumen_core::face::FaceQuality::Good,
        &gallery,
        &policy,
    );
    assert!(
        matches!(d, MatchDecision::Auto { person, .. } if person == ana),
        "{d:?}"
    );
}

fn faces_for_matching_roundtrips_embeddings_exactly(h: &dyn Harness) {
    let added = h.add_photos(1);
    h.store().claim_next(None, 1).expect("claim");
    let f1 = face(&[0.3, -1.7, 2.9, 0.01], 100.0);
    let f2 = face(&[5.0, 1.0, 1.0, 1.0], 20.0);
    h.store()
        .complete(added[0], vec![f1.clone(), f2.clone()], "m1")
        .expect("complete");
    let faces = h.store().faces_for_matching().expect("faces");
    assert_eq!(faces.len(), 2);
    let ids = h.face_ids(added[0]);
    assert_eq!(faces[0].0, ids[0]);
    assert_eq!(faces[1].0, ids[1]);
    for ((_, emb, quality), original) in faces.iter().zip([&f1, &f2]) {
        assert_eq!(emb.dim(), original.embedding.dim());
        for (a, b) in emb.as_slice().iter().zip(original.embedding.as_slice()) {
            assert_eq!(a.to_bits(), b.to_bits(), "embedding must be bit-exact");
        }
        assert_eq!(*quality, original.quality);
    }
}

fn save_decisions_persist_and_update(h: &dyn Harness) {
    let added = h.add_photos(1);
    h.store().claim_next(None, 1).expect("claim");
    h.store()
        .complete(added[0], vec![face(&[1.0, 0.0], 100.0)], "m1")
        .expect("complete");
    let face_id = h.face_ids(added[0])[0];
    let ana = h.store().add_person("Ana", None).expect("person");
    let bea = h.store().add_person("Bea", None).expect("person");

    let first = MatchDecision::Auto {
        person: ana,
        score: 0.91,
    };
    h.store()
        .save_decisions(vec![(face_id, first.clone())])
        .expect("save");
    assert_eq!(h.decision(face_id), Some(first));

    let second = MatchDecision::Review {
        candidates: vec![(bea, 0.7), (ana, 0.6)],
    };
    h.store()
        .save_decisions(vec![(face_id, second.clone())])
        .expect("save");
    assert_eq!(h.decision(face_id), Some(second));
}

fn manual_decisions_are_never_overwritten_and_leave_matching(h: &dyn Harness) {
    let added = h.add_photos(1);
    h.store().claim_next(None, 1).expect("claim");
    h.store()
        .complete(
            added[0],
            vec![face(&[1.0, 0.0], 100.0), face(&[0.0, 1.0], 100.0)],
            "m1",
        )
        .expect("complete");
    let ids = h.face_ids(added[0]);
    let ana = h.store().add_person("Ana", None).expect("person");
    let bea = h.store().add_person("Bea", None).expect("person");

    h.set_manual(ids[0], ana);
    let before: Vec<FaceId> = h
        .store()
        .faces_for_matching()
        .expect("faces")
        .into_iter()
        .map(|f| f.0)
        .collect();
    assert_eq!(
        before,
        vec![ids[1]],
        "manually decided face leaves the matching set"
    );

    h.store()
        .save_decisions(vec![
            (
                ids[0],
                MatchDecision::Auto {
                    person: bea,
                    score: 0.99,
                },
            ),
            (
                ids[1],
                MatchDecision::Auto {
                    person: bea,
                    score: 0.95,
                },
            ),
        ])
        .expect("save");
    assert_eq!(h.manual(ids[0]), Some(ana));
    assert_eq!(
        h.decision(ids[0]),
        None,
        "no automatic decision stored over a manual one"
    );
    assert_eq!(
        h.decision(ids[1]),
        Some(MatchDecision::Auto {
            person: bea,
            score: 0.95
        })
    );
}

fn unknown_decisions_keep_their_best_guess(h: &dyn Harness) {
    let added = h.add_photos(1);
    h.store().claim_next(None, 1).expect("claim");
    h.store()
        .complete(added[0], vec![face(&[1.0, 0.0], 100.0)], "m1")
        .expect("complete");
    let id = h.face_ids(added[0])[0];
    let ana = h.store().add_person("Ana", None).expect("person");
    let with_best = MatchDecision::Unknown {
        best: Some((ana, 0.31)),
    };
    h.store()
        .save_decisions(vec![(id, with_best.clone())])
        .expect("save");
    assert_eq!(h.decision(id), Some(with_best));
    let without = MatchDecision::Unknown { best: None };
    h.store()
        .save_decisions(vec![(id, without.clone())])
        .expect("save");
    assert_eq!(h.decision(id), Some(without));
}

macro_rules! contract_tests {
    ($module:ident, $make:expr) => {
        mod $module {
            use super::*;

            fn make() -> impl Harness {
                $make
            }

            contract_tests!(@each make, [
                claim_orders_ascending_and_marks_processing,
                claim_respects_cursor,
                claim_zero_claims_nothing,
                complete_stores_faces_and_marks_done,
                complete_requires_processing_and_stores_nothing_otherwise,
                fail_retries_then_gives_up_at_max_attempts,
                missing_from_processing_or_pending_only,
                unsupported_records_reason,
                unknown_photo_is_reported,
                recover_returns_processing_to_pending_keeping_attempts,
                counts_cover_every_status,
                gallery_matches_enrolled_samples,
                faces_for_matching_roundtrips_embeddings_exactly,
                save_decisions_persist_and_update,
                manual_decisions_are_never_overwritten_and_leave_matching,
                unknown_decisions_keep_their_best_guess,
            ]);
        }
    };
    (@each $make:ident, [$($name:ident),* $(,)?]) => {
        $(
            #[test]
            fn $name() {
                super::$name(&$make());
            }
        )*
    };
}

contract_tests!(fake_store, FakeHarness::new());
contract_tests!(sqlite_store, SqliteHarness::new());
