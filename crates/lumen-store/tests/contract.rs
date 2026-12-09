//! Contract suite: the same scenarios run against `FakeStore` and
//! `SqliteStore`, so their behavior provably matches.

use lumen_core::content_key::ContentKey;
use lumen_core::enrollment::EnrollmentStore;
use lumen_core::face::{Embedding, FaceQuality};
use lumen_core::ids::{FaceId, PersonId, PhotoId};
use lumen_core::matching::{MatchDecision, MatchPolicy, decide};
use lumen_core::photo::{MAX_ATTEMPTS, Photo, PhotoStatus, TransitionError};
use lumen_core::ports::{ProjectStore, StatusCounts, StoreError};
use lumen_core::rematch::rematch;
use lumen_core::review::{DecisionKind, ReviewStore, UserDecision};
use lumen_core::testing::{FakeStore, face};
use lumen_store::Project;

/// What a store implementation must expose beyond the port so the shared
/// scenarios can seed and inspect it.
trait Harness {
    fn store(&self) -> &dyn ProjectStore;
    fn review(&self) -> &dyn ReviewStore;
    fn enrollment(&self) -> &dyn EnrollmentStore;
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
    fn review(&self) -> &dyn ReviewStore {
        &self.0
    }
    fn enrollment(&self) -> &dyn EnrollmentStore {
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
    fn review(&self) -> &dyn ReviewStore {
        self.project.store()
    }
    fn enrollment(&self) -> &dyn EnrollmentStore {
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

// ------------------------------------------------------- review (milestone M3)

/// People and faces for the review scenarios.
struct Seed {
    ana: PersonId,
    bea: PersonId,
    /// One photo's faces, in creation order. Embeddings are all `[1, 0]`.
    faces: Vec<FaceId>,
    photo: PhotoId,
}

/// Creates Ana (lower id), Bea and `n` faces in one photo. Face `i` has a box
/// of `100 + i` px, except face 0 which is only 20 px (low quality).
fn seed(h: &dyn Harness, n: usize) -> Seed {
    let added = h.add_photos(1);
    h.store().claim_next(None, 1).expect("claim");
    let faces = (0..n)
        .map(|i| face(&[1.0, 0.0], if i == 0 { 20.0 } else { 100.0 + i as f32 }))
        .collect();
    h.store().complete(added[0], faces, "m1").expect("complete");
    let ana = h.store().add_person("Ana", None).expect("ana");
    let bea = h.store().add_person("Bea", None).expect("bea");
    Seed {
        ana,
        bea,
        faces: h.face_ids(added[0]),
        photo: added[0],
    }
}

fn review_decision(candidates: &[(PersonId, f32)]) -> MatchDecision {
    MatchDecision::Review {
        candidates: candidates.to_vec(),
    }
}

/// f0 Review [bea .5, ana .4], f1 Review [ana .6], f2 Review [ana .7, bea .3],
/// f3 Unknown best (bea .2), f4 Auto ana .9, f5 Review [bea .55].
fn seed_queue(h: &dyn Harness) -> Seed {
    let s = seed(h, 6);
    let (ana, bea, f) = (s.ana, s.bea, &s.faces);
    h.store()
        .save_decisions(vec![
            (f[0], review_decision(&[(bea, 0.5), (ana, 0.4)])),
            (f[1], review_decision(&[(ana, 0.6)])),
            (f[2], review_decision(&[(ana, 0.7), (bea, 0.3)])),
            (
                f[3],
                MatchDecision::Unknown {
                    best: Some((bea, 0.2)),
                },
            ),
            (
                f[4],
                MatchDecision::Auto {
                    person: ana,
                    score: 0.9,
                },
            ),
            (f[5], review_decision(&[(bea, 0.55)])),
        ])
        .expect("save decisions");
    s
}

fn queue_ids(h: &dyn Harness, unknown: bool) -> Vec<FaceId> {
    h.review()
        .review_queue(unknown, 0, 100)
        .expect("queue")
        .items
        .iter()
        .map(|i| i.face_id)
        .collect()
}

fn gallery_ids(h: &dyn Harness, person: PersonId) -> Vec<FaceId> {
    h.review()
        .person_gallery(person, 0, 100)
        .expect("gallery")
        .items
        .iter()
        .map(|i| i.face_id)
        .collect()
}

fn review_queue_groups_by_top_candidate_and_orders_by_score(h: &dyn Harness) {
    let s = seed_queue(h);
    let f = &s.faces;
    // Ana's group (best score first), then Bea's group; the unknown last.
    assert_eq!(queue_ids(h, false), vec![f[2], f[1], f[5], f[0]]);
    assert_eq!(queue_ids(h, true), vec![f[2], f[1], f[5], f[0], f[3]]);
    assert_eq!(h.review().review_queue(false, 0, 100).expect("q").total, 4);
    assert_eq!(h.review().review_queue(true, 0, 100).expect("q").total, 5);
}

fn review_items_carry_geometry_quality_and_named_candidates(h: &dyn Harness) {
    let s = seed_queue(h);
    let page = h.review().review_queue(true, 0, 100).expect("queue");
    let item = page
        .items
        .iter()
        .find(|i| i.face_id == s.faces[0])
        .expect("f0");
    assert_eq!(item.photo_id, s.photo);
    assert_eq!(item.decision, DecisionKind::Review);
    assert_eq!(item.quality, FaceQuality::LowQuality);
    assert_eq!((item.bbox.width, item.bbox.height), (20.0, 20.0));
    let got: Vec<_> = item
        .candidates
        .iter()
        .map(|c| (c.person, c.name.as_str(), c.score))
        .collect();
    assert_eq!(got, vec![(s.bea, "Bea", 0.5), (s.ana, "Ana", 0.4)]);
    let unknown = page
        .items
        .iter()
        .find(|i| i.face_id == s.faces[3])
        .expect("f3");
    assert_eq!(unknown.decision, DecisionKind::Unknown);
    assert_eq!(unknown.candidates.len(), 1);
    assert_eq!(unknown.quality, FaceQuality::Good);
}

fn review_queue_pages_without_losing_the_total(h: &dyn Harness) {
    let s = seed_queue(h);
    let f = &s.faces;
    let page = h.review().review_queue(false, 1, 2).expect("page");
    assert_eq!(page.total, 4);
    assert_eq!(
        page.items.iter().map(|i| i.face_id).collect::<Vec<_>>(),
        vec![f[1], f[5]]
    );
    let past = h.review().review_queue(false, 10, 5).expect("past the end");
    assert!(past.items.is_empty());
    assert_eq!(past.total, 4);
    assert!(
        h.review()
            .review_queue(false, 0, 0)
            .expect("zero")
            .items
            .is_empty()
    );
}

fn skip_sends_a_face_to_the_end_and_undo_brings_it_back(h: &dyn Harness) {
    let s = seed_queue(h);
    let f = &s.faces;
    h.review().decide(f[2], UserDecision::Skip).expect("skip");
    assert_eq!(queue_ids(h, false), vec![f[1], f[5], f[0], f[2]]);
    assert_eq!(h.review().undo_depth().expect("depth"), 1);
    // Skipping twice, or skipping a face that is not in the queue, is a no-op.
    h.review().decide(f[2], UserDecision::Skip).expect("again");
    h.review()
        .decide(f[4], UserDecision::Skip)
        .expect("auto face");
    assert_eq!(h.review().undo_depth().expect("depth"), 1);
    assert_eq!(h.review().undo(1).expect("undo"), vec![f[2]]);
    assert_eq!(queue_ids(h, false), vec![f[2], f[1], f[5], f[0]]);
}

fn confirm_moves_a_face_from_the_queue_to_the_gallery(h: &dyn Harness) {
    let s = seed_queue(h);
    let f = &s.faces;
    h.review()
        .decide(f[1], UserDecision::Confirm(s.ana))
        .expect("confirm");
    assert_eq!(queue_ids(h, false), vec![f[2], f[5], f[0]]);
    let gallery = h.review().person_gallery(s.ana, 0, 100).expect("gallery");
    assert_eq!(gallery.total, 2);
    // Automatic first, manual after.
    let got: Vec<_> = gallery
        .items
        .iter()
        .map(|i| (i.face_id, i.source, i.score))
        .collect();
    assert_eq!(
        got,
        vec![
            (f[4], DecisionKind::Auto, Some(0.9)),
            (f[1], DecisionKind::Manual, Some(0.6)),
        ]
    );
    assert_eq!(gallery.items[0].photo_id, s.photo);
    assert_eq!(gallery.items[0].bbox.width, 104.0);
    assert!(gallery_ids(h, s.bea).is_empty());
}

fn gallery_lists_the_weakest_automatic_matches_first_and_pages(h: &dyn Harness) {
    let s = seed(h, 4);
    let f = &s.faces;
    h.store()
        .save_decisions(vec![
            (
                f[0],
                MatchDecision::Auto {
                    person: s.ana,
                    score: 0.9,
                },
            ),
            (
                f[1],
                MatchDecision::Auto {
                    person: s.ana,
                    score: 0.6,
                },
            ),
            (
                f[2],
                MatchDecision::Auto {
                    person: s.ana,
                    score: 0.75,
                },
            ),
            (
                f[3],
                MatchDecision::Auto {
                    person: s.bea,
                    score: 0.1,
                },
            ),
        ])
        .expect("save");
    assert_eq!(gallery_ids(h, s.ana), vec![f[1], f[2], f[0]]);
    let page = h.review().person_gallery(s.ana, 1, 1).expect("page");
    assert_eq!(page.total, 3);
    assert_eq!(
        page.items.iter().map(|i| i.face_id).collect::<Vec<_>>(),
        vec![f[2]]
    );
}

fn rejecting_a_face_removes_it_from_the_gallery(h: &dyn Harness) {
    let s = seed_queue(h);
    let f = &s.faces;
    h.review()
        .decide(f[4], UserDecision::Reject)
        .expect("reject");
    assert!(gallery_ids(h, s.ana).is_empty());
    assert!(
        !queue_ids(h, true).contains(&f[4]),
        "rejected faces are not reviewed again"
    );
    assert!(
        h.store()
            .faces_for_matching()
            .expect("faces")
            .iter()
            .all(|x| x.0 != f[4])
    );
}

fn reassigning_replaces_the_previous_person(h: &dyn Harness) {
    let s = seed_queue(h);
    let f = &s.faces;
    h.review()
        .decide(f[0], UserDecision::Confirm(s.ana))
        .expect("ana");
    assert_eq!(gallery_ids(h, s.ana).len(), 2);
    h.review()
        .decide(f[0], UserDecision::Confirm(s.bea))
        .expect("bea");
    assert!(!gallery_ids(h, s.ana).contains(&f[0]));
    let bea = h.review().person_gallery(s.bea, 0, 10).expect("gallery");
    assert_eq!(bea.items.len(), 1);
    assert_eq!(bea.items[0].face_id, f[0]);
    assert_eq!(
        bea.items[0].score,
        Some(0.5),
        "the score Bea had as a suggestion"
    );
    // Rejecting a manually assigned face works too, and the gallery empties.
    h.review()
        .decide(f[0], UserDecision::Reject)
        .expect("reject");
    assert!(gallery_ids(h, s.bea).is_empty());
}

fn undo_reverts_the_newest_decisions_first_across_faces(h: &dyn Harness) {
    let s = seed_queue(h);
    let f = &s.faces;
    let before = queue_ids(h, true);
    h.review()
        .decide(f[1], UserDecision::Confirm(s.ana))
        .expect("1");
    h.review().decide(f[2], UserDecision::Reject).expect("2");
    h.review().decide(f[0], UserDecision::Skip).expect("3");
    h.review()
        .decide(f[1], UserDecision::Confirm(s.bea))
        .expect("4");
    assert_eq!(h.review().undo_depth().expect("depth"), 4);

    assert_eq!(h.review().undo(2).expect("undo"), vec![f[1], f[0]]);
    assert_eq!(h.review().undo_depth().expect("depth"), 2);
    // f1 is back to Ana (manual), f0 no longer skipped.
    assert_eq!(gallery_ids(h, s.ana), vec![f[4], f[1]]);
    assert!(gallery_ids(h, s.bea).is_empty());
    assert!(queue_ids(h, false).contains(&f[0]));

    // Asking for more than there is just drains the stack.
    assert_eq!(h.review().undo(50).expect("undo"), vec![f[2], f[1]]);
    assert_eq!(h.review().undo_depth().expect("depth"), 0);
    assert!(h.review().undo(3).expect("empty").is_empty());
    assert_eq!(queue_ids(h, true), before, "everything is back as it was");
    assert_eq!(gallery_ids(h, s.ana), vec![f[4]]);
}

fn undoing_the_first_decision_of_a_face_removes_it(h: &dyn Harness) {
    let s = seed(h, 1);
    let f = s.faces[0];
    h.review()
        .decide(f, UserDecision::Confirm(s.ana))
        .expect("confirm");
    assert_eq!(gallery_ids(h, s.ana), vec![f]);
    assert!(h.store().faces_for_matching().expect("faces").is_empty());
    h.review().undo(1).expect("undo");
    assert!(gallery_ids(h, s.ana).is_empty());
    let back: Vec<_> = h
        .store()
        .faces_for_matching()
        .expect("faces")
        .iter()
        .map(|x| x.0)
        .collect();
    assert_eq!(
        back,
        vec![f],
        "an undone face is eligible for matching again"
    );
}

fn unchanged_decisions_leave_no_undo_entries(h: &dyn Harness) {
    let s = seed_queue(h);
    let f = &s.faces;
    h.review()
        .decide(f[1], UserDecision::Confirm(s.ana))
        .expect("confirm");
    h.review()
        .decide(f[1], UserDecision::Confirm(s.ana))
        .expect("same again");
    h.review()
        .decide(f[2], UserDecision::Reject)
        .expect("reject");
    h.review()
        .decide(f[2], UserDecision::Reject)
        .expect("same again");
    assert_eq!(h.review().undo_depth().expect("depth"), 2);
}

fn unknown_faces_and_people_are_refused_without_side_effects(h: &dyn Harness) {
    let s = seed_queue(h);
    let ghost_face = FaceId(9_999);
    let ghost_person = PersonId(9_999);
    assert!(matches!(
        h.review().decide(ghost_face, UserDecision::Reject),
        Err(StoreError::Backend(_))
    ));
    assert!(matches!(
        h.review()
            .decide(s.faces[0], UserDecision::Confirm(ghost_person)),
        Err(StoreError::Backend(_))
    ));
    assert_eq!(h.review().undo_depth().expect("depth"), 0);
    assert!(queue_ids(h, false).contains(&s.faces[0]));
}

fn user_decisions_survive_rematch_and_rematch_never_enters_the_undo_stack(h: &dyn Harness) {
    let s = seed(h, 3);
    let f = &s.faces;
    h.store()
        .add_enrollment_sample(
            s.ana,
            &Embedding::new(vec![1.0, 0.0]).expect("emb"),
            "a.jpg",
        )
        .expect("ana sample");
    h.store()
        .add_enrollment_sample(
            s.bea,
            &Embedding::new(vec![0.0, 1.0]).expect("emb"),
            "b.jpg",
        )
        .expect("bea sample");
    h.review()
        .decide(f[0], UserDecision::Confirm(s.bea))
        .expect("manual");
    h.review()
        .decide(f[1], UserDecision::Reject)
        .expect("reject");

    let policy = MatchPolicy::new(0.8, 0.5, 0.1).expect("policy");
    let summary = rematch(h.store(), &policy).expect("rematch");
    assert_eq!(
        summary.auto + summary.review + summary.unknown,
        1,
        "only f2 is matched"
    );
    assert_eq!(
        gallery_ids(h, s.bea),
        vec![f[0]],
        "the manual choice stands"
    );
    // f2 (low quality? no: 102 px) is auto-assigned to Ana; the rejected f1 is not.
    assert_eq!(gallery_ids(h, s.ana), vec![f[2]]);
    assert_eq!(h.review().undo_depth().expect("depth"), 2);

    // Rematching again, with other thresholds, still leaves them alone.
    let strict = MatchPolicy::new(0.99, 0.98, 0.0).expect("policy");
    rematch(h.store(), &strict).expect("rematch");
    assert_eq!(gallery_ids(h, s.bea), vec![f[0]]);
    assert!(!queue_ids(h, true).contains(&f[1]));
    assert_eq!(h.review().undo_depth().expect("depth"), 2);
}

fn labeled_scores_follow_confirmations_rejections_and_undo(h: &dyn Harness) {
    let s = seed_queue(h);
    let f = &s.faces;
    let sorted = |mut v: Vec<f32>| {
        v.sort_by(f32::total_cmp);
        v
    };
    // Confirmed with the suggested person: the suggestion's score is a positive.
    h.review()
        .decide(f[1], UserDecision::Confirm(s.ana))
        .expect("confirm");
    // Rejected review face: its top suggestion (.3 is not top; f2's top is .7).
    h.review()
        .decide(f[2], UserDecision::Reject)
        .expect("reject review");
    // Rejected auto face: the auto score is a negative.
    h.review()
        .decide(f[4], UserDecision::Reject)
        .expect("reject auto");
    // Confirmed with someone who was not suggested: no score, no label.
    h.review()
        .decide(f[5], UserDecision::Confirm(s.ana))
        .expect("confirm other");
    let labels = h.review().labeled_scores().expect("labels");
    assert_eq!(sorted(labels.positives.clone()), vec![0.6]);
    assert_eq!(sorted(labels.negatives.clone()), vec![0.7, 0.9]);

    h.review().undo(3).expect("undo");
    let labels = h.review().labeled_scores().expect("labels");
    assert_eq!(sorted(labels.positives), vec![0.6]);
    assert!(labels.negatives.is_empty());
}

fn thresholds_are_stored_replaced_and_cleared(h: &dyn Harness) {
    let r = h.review();
    assert_eq!(r.thresholds().expect("none yet"), None);
    let first = MatchPolicy::new(0.61, 0.33, 0.07).expect("policy");
    r.set_thresholds(&first).expect("set");
    assert_eq!(r.thresholds().expect("get"), Some(first));
    let second = MatchPolicy::new(0.5, 0.5, 0.0).expect("policy");
    r.set_thresholds(&second).expect("replace");
    assert_eq!(r.thresholds().expect("get"), Some(second));
    r.clear_thresholds().expect("clear");
    assert_eq!(r.thresholds().expect("cleared"), None);
    r.clear_thresholds().expect("clearing nothing is fine");
}

// ----------------------------------------------------- enrollment by folder id

fn key(n: u8) -> ContentKey {
    ContentKey::from_bytes([n; 32])
}

fn emb(values: &[f32]) -> Embedding {
    Embedding::new(values.to_vec()).expect("embedding")
}

fn people_are_found_again_by_folder_id(h: &dyn Harness) {
    let e = h.enrollment();
    assert_eq!(
        e.find_person_for_folder("001", "Ana Perez").expect("find"),
        None
    );
    let ana = e
        .add_person_with_ref("Ana Perez", Some("A"), "001")
        .expect("add");
    let bea = e.add_person_with_ref("Bea Gil", None, "002").expect("add");
    assert_eq!(
        e.find_person_for_folder("001", "whatever").expect("find"),
        Some(ana)
    );
    assert_eq!(
        e.find_person_for_folder("002", "whatever").expect("find"),
        Some(bea)
    );
    assert_eq!(
        e.find_person_for_folder("003", "Ana Perez").expect("find"),
        None,
        "a person that already has another folder id is not adopted by name"
    );
}

fn people_enrolled_without_a_folder_id_are_adopted_by_name(h: &dyn Harness) {
    let e = h.enrollment();
    let legacy = h.store().add_person("María López", None).expect("legacy");
    let other = h.store().add_person("Someone Else", None).expect("other");
    assert_eq!(
        e.find_person_for_folder("007", "maría lópez")
            .expect("adopt"),
        Some(legacy)
    );
    // Now tied to 007: found by id, and not adoptable again by another folder.
    assert_eq!(
        e.find_person_for_folder("007", "x").expect("find"),
        Some(legacy)
    );
    assert_eq!(
        e.find_person_for_folder("008", "María López")
            .expect("find"),
        None
    );
    assert_ne!(Some(other), Some(legacy));
}

fn enrollment_samples_are_idempotent_by_content_key_per_person(h: &dyn Harness) {
    let e = h.enrollment();
    let ana = e.add_person_with_ref("Ana", None, "001").expect("ana");
    let bea = e.add_person_with_ref("Bea", None, "002").expect("bea");
    assert!(!e.has_enrollment_sample(ana, &key(1)).expect("has"));
    assert!(
        e.add_keyed_enrollment_sample(ana, &emb(&[1.0, 0.0]), "001/a.jpg", &key(1))
            .expect("add")
    );
    assert!(e.has_enrollment_sample(ana, &key(1)).expect("has"));
    assert!(
        !e.add_keyed_enrollment_sample(ana, &emb(&[1.0, 0.0]), "001/copy.jpg", &key(1))
            .expect("dup")
    );
    assert!(
        e.add_keyed_enrollment_sample(ana, &emb(&[0.8, 0.6]), "001/b.jpg", &key(2))
            .expect("add")
    );
    // Another person may use the same file.
    assert!(
        e.add_keyed_enrollment_sample(bea, &emb(&[0.0, 1.0]), "002/a.jpg", &key(1))
            .expect("add")
    );
    // Samples reach the gallery used for matching; the duplicate did not.
    let policy = MatchPolicy::new(0.8, 0.5, 0.1).expect("policy");
    let g = h.store().gallery().expect("gallery");
    assert!(matches!(
        decide(&emb(&[0.8, 0.6]), FaceQuality::Good, &g, &policy),
        MatchDecision::Auto { person, .. } if person == ana
    ));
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
                review_queue_groups_by_top_candidate_and_orders_by_score,
                review_items_carry_geometry_quality_and_named_candidates,
                review_queue_pages_without_losing_the_total,
                skip_sends_a_face_to_the_end_and_undo_brings_it_back,
                confirm_moves_a_face_from_the_queue_to_the_gallery,
                gallery_lists_the_weakest_automatic_matches_first_and_pages,
                rejecting_a_face_removes_it_from_the_gallery,
                reassigning_replaces_the_previous_person,
                undo_reverts_the_newest_decisions_first_across_faces,
                undoing_the_first_decision_of_a_face_removes_it,
                unchanged_decisions_leave_no_undo_entries,
                unknown_faces_and_people_are_refused_without_side_effects,
                user_decisions_survive_rematch_and_rematch_never_enters_the_undo_stack,
                labeled_scores_follow_confirmations_rejections_and_undo,
                thresholds_are_stored_replaced_and_cleared,
                people_are_found_again_by_folder_id,
                people_enrolled_without_a_folder_id_are_adopted_by_name,
                enrollment_samples_are_idempotent_by_content_key_per_person,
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
