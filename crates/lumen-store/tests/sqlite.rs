//! SqliteStore-specific behavior: end-to-end runs, crash recovery, model
//! filtering, scanning, decision history, backups.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use lumen_core::content_key::ContentKey;
use lumen_core::face::Embedding;
use lumen_core::ids::{FaceId, PhotoId, RootId};
use lumen_core::matching::MatchDecision;
use lumen_core::photo::{MAX_ATTEMPTS, PhotoStatus};
use lumen_core::ports::ProjectStore;
use lumen_core::processing::{RunConfig, RunControl, Runner};
use lumen_core::testing::{FakeDecoder, FakeEngine, RecordingSink, face};
use lumen_store::{AssignmentSource, Project, ScanOutcome, SqliteStore};

fn key(i: u32) -> ContentKey {
    let mut bytes = [0u8; 32];
    bytes[..4].copy_from_slice(&i.to_le_bytes());
    bytes[31] = 0xAA;
    ContentKey::from_bytes(bytes)
}

fn rel(i: usize) -> String {
    format!("p{i:03}.jpg")
}

/// Registers one root and `n` pending photos `p000.jpg`...; returns their ids.
fn seed(store: &SqliteStore, n: usize) -> (RootId, Vec<PhotoId>) {
    let root = store
        .add_root(Path::new("C:/photos"), "photos")
        .expect("add root");
    let ids = (0..n)
        .map(|i| {
            let outcome = store
                .upsert_scanned_photo(root, &rel(i), key(i as u32))
                .expect("upsert");
            assert_eq!(outcome, ScanOutcome::Inserted);
            store
                .photo_by_rel_path(root, &rel(i))
                .expect("lookup")
                .expect("exists")
                .id
        })
        .collect();
    (root, ids)
}

fn run(project: &Project, decoder: &FakeDecoder) {
    let mut engine = FakeEngine::new();
    Runner::run(
        project.store(),
        decoder,
        &mut engine,
        &RecordingSink::new(),
        &RunControl::new(),
        &RunConfig::default(),
    )
    .expect("run");
}

type Snapshot = Vec<(String, PhotoStatus, u32, Vec<Vec<f32>>)>;

fn snapshot(store: &SqliteStore, ids: &[PhotoId]) -> Snapshot {
    ids.iter()
        .map(|id| {
            let p = store.photo(*id).expect("read").expect("exists");
            let faces = store
                .faces_of_photo(*id)
                .expect("faces")
                .iter()
                .map(|f| f.face.embedding.as_slice().to_vec())
                .collect();
            (p.rel_path, p.status, p.attempts, faces)
        })
        .collect()
}

fn new_project(dir: &tempfile::TempDir, name: &str) -> Project {
    Project::create(&dir.path().join(name)).expect("create project")
}

// ------------------------------------------------------------- end to end

#[test]
fn store_and_project_are_send_and_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<SqliteStore>();
    assert_send_sync::<Project>();
}

#[test]
fn runner_takes_every_photo_to_done_and_adopts_the_model() {
    let dir = tempfile::tempdir().expect("tempdir");
    let project = new_project(&dir, "a.lumen");
    let (_, ids) = seed(project.store(), 12);
    run(&project, &FakeDecoder::new());
    let counts = project.store().counts().expect("counts");
    assert_eq!((counts.done, counts.total()), (12, 12));
    for id in &ids {
        assert_eq!(project.store().faces_of_photo(*id).expect("faces").len(), 1);
    }
    assert_eq!(
        project.store().active_model().expect("model").as_deref(),
        Some("fake-model-v1")
    );
}

#[test]
fn runner_flags_missing_files() {
    let dir = tempfile::tempdir().expect("tempdir");
    let project = new_project(&dir, "a.lumen");
    let (_, ids) = seed(project.store(), 4);
    run(&project, &FakeDecoder::new().not_found(&rel(1)));
    let snap = snapshot(project.store(), &ids);
    assert_eq!(snap[1].1, PhotoStatus::Missing);
    assert!(
        snap.iter()
            .enumerate()
            .all(|(i, s)| i == 1 || s.1 == PhotoStatus::Done)
    );
}

#[test]
fn corrupt_photo_fails_after_three_runs_across_reopens() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("a.lumen");
    let ids = {
        let project = Project::create(&path).expect("create");
        seed(project.store(), 5).1
    };
    let decoder = FakeDecoder::new().corrupt(&rel(2));
    for attempt in 1..=MAX_ATTEMPTS {
        let project = Project::open(&path).expect("reopen");
        run(&project, &decoder);
        let p = project
            .store()
            .photo(ids[2])
            .expect("read")
            .expect("exists");
        assert_eq!(p.attempts, attempt);
        let expected = if attempt >= MAX_ATTEMPTS {
            PhotoStatus::Failed
        } else {
            PhotoStatus::Pending
        };
        assert_eq!(p.status, expected, "after run {attempt}");
        assert!(p.last_error.is_some_and(|e| e.contains("corrupt")));
    }
    let project = Project::open(&path).expect("reopen");
    let c = project.store().counts().expect("counts");
    assert_eq!((c.done, c.failed, c.pending), (4, 1, 0));
}

// ---------------------------------------------------------- crash recovery

/// The state an uninterrupted run reaches, as the reference.
fn uninterrupted(dir: &tempfile::TempDir, n: usize) -> Snapshot {
    let project = new_project(dir, "reference.lumen");
    let (_, ids) = seed(project.store(), n);
    run(&project, &FakeDecoder::new());
    snapshot(project.store(), &ids)
}

#[test]
fn clean_drop_with_claimed_photos_recovers_and_matches_an_uninterrupted_run() {
    let dir = tempfile::tempdir().expect("tempdir");
    let reference = uninterrupted(&dir, 9);
    let path = dir.path().join("crashy.lumen");
    let ids = {
        let project = Project::create(&path).expect("create");
        let (_, ids) = seed(project.store(), 9);
        let claimed = project.store().claim_next(None, 4).expect("claim");
        assert_eq!(claimed.len(), 4);
        project
            .store()
            .complete(ids[0], vec![face(&[1.0, 2.0], 80.0)], "x")
            .expect("one finished before the crash");
        ids
    };
    let project = Project::open(&path).expect("reopen");
    assert_eq!(project.store().recover_in_flight().expect("recover"), 3);
    let c = project.store().counts().expect("counts");
    assert_eq!((c.processing, c.pending, c.done), (0, 8, 1));
    // Redo p000 from scratch to compare against the reference: reset it.
    // (It completed with a different engine's faces; everything else must
    // match the reference exactly after a normal run.)
    run(&project, &FakeDecoder::new());
    let after = snapshot(project.store(), &ids);
    assert_eq!(after[1..], reference[1..]);
    assert_eq!(after[0].1, PhotoStatus::Done);
}

#[test]
fn killed_process_leaving_a_wal_recovers_to_the_uninterrupted_state() {
    let dir = tempfile::tempdir().expect("tempdir");
    let reference = uninterrupted(&dir, 9);

    let live = dir.path().join("live.lumen");
    let project = Project::create(&live).expect("create");
    let (_, ids) = seed(project.store(), 9);
    project.store().claim_next(None, 5).expect("claim");
    let engine_face = FakeEngine::default_embedding(&rel(0));
    let f = {
        let mut f = face(&[1.0], 100.0);
        f.embedding = engine_face;
        f
    };
    project
        .store()
        .complete(ids[0], vec![f], "fake-model-v1")
        .expect("one finished before the crash");

    // Snapshot the on-disk state while the connection is still open: this is
    // exactly what a kill -9 / power loss leaves behind (db + un-checkpointed
    // WAL, no clean shutdown, no lock cleanup).
    let wal = live.join("project.db-wal");
    assert!(
        fs::metadata(&wal).map(|m| m.len() > 0).unwrap_or(false),
        "test premise: committed data must still sit in the WAL"
    );
    let crashed = dir.path().join("crashed.lumen");
    fs::create_dir_all(&crashed).expect("mkdir");
    fs::copy(live.join("project.db"), crashed.join("project.db")).expect("copy db");
    fs::copy(&wal, crashed.join("project.db-wal")).expect("copy wal");
    drop(project);

    let recovered = Project::open(&crashed).expect("open crashed copy");
    let c = recovered.store().counts().expect("counts");
    assert_eq!((c.done, c.processing), (1, 4), "WAL content must survive");
    assert_eq!(recovered.store().recover_in_flight().expect("recover"), 4);
    run(&recovered, &FakeDecoder::new());
    assert_eq!(snapshot(recovered.store(), &ids), reference);
}

#[test]
fn concurrent_claims_never_hand_out_a_photo_twice() {
    let dir = tempfile::tempdir().expect("tempdir");
    let project = new_project(&dir, "a.lumen");
    let (_, ids) = seed(project.store(), 40);
    let store = project.store();
    let claimed: Vec<Vec<PhotoId>> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..4)
            .map(|_| {
                s.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let got = store.claim_next(None, 3).expect("claim");
                        if got.is_empty() {
                            break;
                        }
                        mine.extend(got.iter().map(|p| p.id));
                    }
                    mine
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("join"))
            .collect()
    });
    let all: Vec<PhotoId> = claimed.into_iter().flatten().collect();
    assert_eq!(all.len(), ids.len());
    assert_eq!(all.iter().collect::<HashSet<_>>().len(), ids.len());
}

// ------------------------------------------------------------ model filter

#[test]
fn matching_only_sees_the_active_model() {
    let dir = tempfile::tempdir().expect("tempdir");
    let project = new_project(&dir, "a.lumen");
    let store = project.store();
    let (_, ids) = seed(store, 2);
    store.set_active_model("m1").expect("set model");
    let ana = store.add_person("Ana", None).expect("person");
    let e = Embedding::new(vec![1.0, 0.0]).expect("embedding");
    store
        .add_enrollment_sample(ana, &e, "a.jpg")
        .expect("sample");
    store.claim_next(None, 2).expect("claim");
    store
        .complete(ids[0], vec![face(&[1.0, 0.0], 90.0)], "m1")
        .expect("m1 face");
    store
        .complete(ids[1], vec![face(&[0.0, 1.0], 90.0)], "m2")
        .expect("m2 face");

    let visible: Vec<FaceId> = store
        .faces_for_matching()
        .expect("faces")
        .iter()
        .map(|f| f.0)
        .collect();
    let m1_face = store.faces_of_photo(ids[0]).expect("faces")[0].id;
    assert_eq!(visible, vec![m1_face]);
    assert!(!store.gallery().expect("gallery").is_empty());

    store.set_active_model("m2").expect("switch model");
    assert_eq!(store.active_model().expect("model").as_deref(), Some("m2"));
    let visible: Vec<FaceId> = store
        .faces_for_matching()
        .expect("faces")
        .iter()
        .map(|f| f.0)
        .collect();
    let m2_face = store.faces_of_photo(ids[1]).expect("faces")[0].id;
    assert_eq!(visible, vec![m2_face]);
    assert!(
        store.gallery().expect("gallery").is_empty(),
        "m1 samples are hidden"
    );
}

#[test]
fn samples_made_before_any_model_are_adopted_by_the_first_model() {
    let dir = tempfile::tempdir().expect("tempdir");
    let project = new_project(&dir, "a.lumen");
    let store = project.store();
    assert_eq!(store.active_model().expect("model"), None);
    let ana = store.add_person("Ana", None).expect("person");
    let e = Embedding::new(vec![1.0, 0.0]).expect("embedding");
    store
        .add_enrollment_sample(ana, &e, "a.jpg")
        .expect("sample");
    assert!(
        !store.gallery().expect("gallery").is_empty(),
        "no filter without a model"
    );
    store.set_active_model("m1").expect("set model");
    assert!(
        !store.gallery().expect("gallery").is_empty(),
        "adopted by m1"
    );
    store.set_active_model("m2").expect("switch");
    assert!(store.gallery().expect("gallery").is_empty());
}

// ---------------------------------------------------------------- decisions

fn one_face(store: &SqliteStore) -> FaceId {
    let (_, ids) = seed(store, 1);
    store.claim_next(None, 1).expect("claim");
    store
        .complete(ids[0], vec![face(&[1.0, 0.0], 90.0)], "m1")
        .expect("complete");
    store.faces_of_photo(ids[0]).expect("faces")[0].id
}

#[test]
fn manual_decisions_are_recorded_in_history_for_undo() {
    let dir = tempfile::tempdir().expect("tempdir");
    let project = new_project(&dir, "a.lumen");
    let store = project.store();
    let face_id = one_face(store);
    let ana = store.add_person("Ana", None).expect("person");
    let bea = store.add_person("Bea", None).expect("person");

    store
        .save_decisions(vec![(
            face_id,
            MatchDecision::Auto {
                person: ana,
                score: 0.9,
            },
        )])
        .expect("auto");
    store
        .set_manual_decision(face_id, Some(bea))
        .expect("manual");
    store
        .set_manual_decision(face_id, Some(bea))
        .expect("same again: no new history");
    store.set_manual_decision(face_id, None).expect("reject");

    let history = store.history(face_id).expect("history");
    let steps: Vec<_> = history.iter().map(|h| (h.old, h.new)).collect();
    assert_eq!(
        steps,
        vec![
            (None, (AssignmentSource::Auto, Some(ana))),
            (
                Some((AssignmentSource::Auto, Some(ana))),
                (AssignmentSource::Manual, Some(bea))
            ),
            (
                Some((AssignmentSource::Manual, Some(bea))),
                (AssignmentSource::Rejected, None)
            ),
        ]
    );
    assert!(history.windows(2).all(|w| w[0].id < w[1].id));
    let current = store
        .assignment(face_id)
        .expect("assignment")
        .expect("exists");
    assert_eq!(
        (current.source, current.person),
        (AssignmentSource::Rejected, None)
    );

    // Rejected is as final as manual for automatic matching.
    store
        .save_decisions(vec![(
            face_id,
            MatchDecision::Auto {
                person: ana,
                score: 0.99,
            },
        )])
        .expect("ignored");
    assert_eq!(
        store
            .assignment(face_id)
            .expect("assignment")
            .expect("exists")
            .source,
        AssignmentSource::Rejected
    );
    assert!(store.faces_for_matching().expect("faces").is_empty());
    assert_eq!(store.history(face_id).expect("history").len(), 3);
}

#[test]
fn undo_stack_and_thresholds_survive_a_restart() {
    use lumen_core::matching::MatchPolicy;
    use lumen_core::review::{ReviewStore, UserDecision};

    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("a.lumen");
    let (face_id, ana, bea) = {
        let project = Project::create(&path).expect("create");
        let store = project.store();
        let face_id = one_face(store);
        let ana = store.add_person("Ana", None).expect("person");
        let bea = store.add_person("Bea", None).expect("person");
        store
            .save_decisions(vec![(
                face_id,
                MatchDecision::Review {
                    candidates: vec![(ana, 0.6)],
                },
            )])
            .expect("review");
        store
            .decide(face_id, UserDecision::Confirm(ana))
            .expect("confirm");
        store
            .decide(face_id, UserDecision::Confirm(bea))
            .expect("reassign");
        store
            .set_thresholds(&MatchPolicy::new(0.55, 0.35, 0.08).expect("policy"))
            .expect("thresholds");
        (face_id, ana, bea)
    };

    let project = Project::open(&path).expect("reopen");
    let store = project.store();
    assert_eq!(store.undo_depth().expect("depth"), 2);
    assert_eq!(
        store.thresholds().expect("thresholds"),
        Some(MatchPolicy::new(0.55, 0.35, 0.08).expect("policy"))
    );
    assert_eq!(store.undo(1).expect("undo"), vec![face_id]);
    let a = store
        .assignment(face_id)
        .expect("assignment")
        .expect("exists");
    assert_eq!((a.source, a.person), (AssignmentSource::Manual, Some(ana)));
    store.undo(1).expect("undo");
    let a = store
        .assignment(face_id)
        .expect("assignment")
        .expect("exists");
    assert_eq!((a.source, a.person), (AssignmentSource::Review, None));
    assert_eq!(a.score, Some(0.6));
    assert_eq!(store.undo_depth().expect("depth"), 0);
    let _ = bea;
}

#[test]
fn matching_history_is_not_part_of_the_undo_stack() {
    use lumen_core::review::ReviewStore;

    let dir = tempfile::tempdir().expect("tempdir");
    let project = new_project(&dir, "a.lumen");
    let store = project.store();
    let face_id = one_face(store);
    let ana = store.add_person("Ana", None).expect("person");
    store
        .save_decisions(vec![(
            face_id,
            MatchDecision::Auto {
                person: ana,
                score: 0.9,
            },
        )])
        .expect("auto");
    assert_eq!(store.history(face_id).expect("history").len(), 1);
    assert_eq!(store.undo_depth().expect("depth"), 0);
    assert!(store.undo(5).expect("nothing to undo").is_empty());
    assert_eq!(
        store.decision(face_id).expect("decision"),
        Some(MatchDecision::Auto {
            person: ana,
            score: 0.9
        })
    );
}

#[test]
fn resaving_the_same_automatic_decision_adds_no_history() {
    let dir = tempfile::tempdir().expect("tempdir");
    let project = new_project(&dir, "a.lumen");
    let store = project.store();
    let face_id = one_face(store);
    let ana = store.add_person("Ana", None).expect("person");
    for score in [0.9, 0.95] {
        store
            .save_decisions(vec![(face_id, MatchDecision::Auto { person: ana, score })])
            .expect("save");
    }
    assert_eq!(store.history(face_id).expect("history").len(), 1);
    assert_eq!(
        store.decision(face_id).expect("decision"),
        Some(MatchDecision::Auto {
            person: ana,
            score: 0.95
        })
    );
}

// ----------------------------------------------------------------- scanning

#[test]
fn upsert_reports_inserted_unchanged_moved_and_reappeared() {
    let dir = tempfile::tempdir().expect("tempdir");
    let project = new_project(&dir, "a.lumen");
    let store = project.store();
    let root = store.add_root(Path::new("C:/a"), "a").expect("root");
    let other = store.add_root(Path::new("D:/b"), "b").expect("root");

    assert_eq!(
        store
            .upsert_scanned_photo(root, "x.jpg", key(1))
            .expect("upsert"),
        ScanOutcome::Inserted
    );
    assert_eq!(
        store
            .upsert_scanned_photo(root, "x.jpg", key(1))
            .expect("upsert"),
        ScanOutcome::Unchanged
    );
    let id = store
        .photo_by_rel_path(root, "x.jpg")
        .expect("lookup")
        .expect("exists")
        .id;

    assert_eq!(
        store
            .upsert_scanned_photo(root, "sub/y.jpg", key(1))
            .expect("upsert"),
        ScanOutcome::Moved
    );
    let moved = store.photo(id).expect("read").expect("exists");
    assert_eq!(
        (moved.id, moved.rel_path.as_str(), moved.status),
        (id, "sub/y.jpg", PhotoStatus::Pending)
    );

    assert_eq!(
        store
            .upsert_scanned_photo(other, "sub/y.jpg", key(1))
            .expect("upsert"),
        ScanOutcome::Moved
    );
    assert_eq!(
        store.photo(id).expect("read").expect("exists").root_id,
        other
    );

    store.mark_missing(id).expect("pending -> missing");
    assert_eq!(
        store
            .upsert_scanned_photo(other, "sub/y.jpg", key(1))
            .expect("upsert"),
        ScanOutcome::Reappeared
    );
    assert_eq!(
        store.photo(id).expect("read").expect("exists").status,
        PhotoStatus::Pending
    );
    assert_eq!(
        store.counts().expect("counts").total(),
        1,
        "content_key is unique"
    );
}

#[test]
fn rescan_flags_only_unseen_pending_photos_of_that_root() {
    let dir = tempfile::tempdir().expect("tempdir");
    let project = new_project(&dir, "a.lumen");
    let store = project.store();
    let (root, ids) = seed(store, 5); // p0..p4
    let other = store.add_root(Path::new("D:/b"), "b").expect("root");
    store
        .upsert_scanned_photo(other, "z.jpg", key(100))
        .expect("other root photo");

    // p0 done, p1 processing, p2 failed, p3 + p4 pending.
    store.claim_next(None, 3).expect("claim");
    store.complete(ids[0], vec![], "m").expect("done");
    store.fail(ids[2], "bad").expect("fail");
    for _ in 1..MAX_ATTEMPTS {
        // The cursor skips p1 (still processing) and p3/p4 are after p2.
        let again = store.claim_next(Some(ids[1]), 1).expect("reclaim");
        assert_eq!(again[0].id, ids[2]);
        store.fail(ids[2], "bad").expect("fail");
    }
    assert_eq!(
        store.photo(ids[2]).expect("read").expect("exists").status,
        PhotoStatus::Failed
    );

    // The rescan saw only p4.
    let seen: HashSet<ContentKey> = [key(4)].into_iter().collect();
    let flagged = store.mark_missing_except(root, &seen).expect("rescan");
    assert_eq!(flagged, 1, "only p3 (pending, unseen)");
    let status = |id: PhotoId| store.photo(id).expect("read").expect("exists").status;
    assert_eq!(status(ids[0]), PhotoStatus::Done);
    assert_eq!(status(ids[1]), PhotoStatus::Processing);
    assert_eq!(status(ids[2]), PhotoStatus::Failed);
    assert_eq!(status(ids[3]), PhotoStatus::Missing);
    assert_eq!(status(ids[4]), PhotoStatus::Pending);
    let other_photo = store
        .photo_by_rel_path(other, "z.jpg")
        .expect("lookup")
        .expect("exists");
    assert_eq!(
        other_photo.status,
        PhotoStatus::Pending,
        "other roots untouched"
    );

    // It comes back on a later scan.
    assert_eq!(
        store
            .upsert_scanned_photo(root, &rel(3), key(3))
            .expect("upsert"),
        ScanOutcome::Reappeared
    );
    assert_eq!(status(ids[3]), PhotoStatus::Pending);
}

#[test]
fn roots_can_be_listed_and_remapped() {
    let dir = tempfile::tempdir().expect("tempdir");
    let project = new_project(&dir, "a.lumen");
    let store = project.store();
    let id = store.add_root(Path::new("E:/Camp"), "Camp").expect("root");
    assert_eq!(store.root_path(id).expect("path"), Path::new("E:/Camp"));
    store.remap_root(id, Path::new("F:/Camp")).expect("remap");
    assert_eq!(store.root_path(id).expect("path"), Path::new("F:/Camp"));
    let roots = store.roots().expect("roots");
    assert_eq!((roots.len(), roots[0].label.as_str()), (1, "Camp"));
    assert!(store.remap_root(RootId(99), Path::new("X:/")).is_err());
    assert!(store.root_path(RootId(99)).is_err());
}

#[test]
fn removing_a_root_forgets_its_photos_and_keeps_the_others() {
    let dir = tempfile::tempdir().expect("tempdir");
    let project = new_project(&dir, "a.lumen");
    let store = project.store();
    let gone = store.add_root(Path::new("E:/Camp"), "Camp").expect("root");
    let kept = store.add_root(Path::new("E:/Trip"), "Trip").expect("root");
    store
        .upsert_scanned_photo(gone, "a.jpg", key(1))
        .expect("upsert");
    store
        .upsert_scanned_photo(gone, "b.jpg", key(2))
        .expect("upsert");
    store
        .upsert_scanned_photo(kept, "c.jpg", key(3))
        .expect("upsert");

    assert_eq!(store.remove_root(gone).expect("remove"), 2);

    let roots = store.roots().expect("roots");
    assert_eq!((roots.len(), roots[0].id), (1, kept));
    assert!(
        store
            .photo_by_rel_path(gone, "a.jpg")
            .expect("lookup")
            .is_none()
    );
    assert!(
        store
            .photo_by_rel_path(kept, "c.jpg")
            .expect("lookup")
            .is_some()
    );
    assert!(store.remove_root(RootId(99)).is_err());
}

#[test]
fn people_are_listed_with_their_group() {
    let dir = tempfile::tempdir().expect("tempdir");
    let project = new_project(&dir, "a.lumen");
    let store = project.store();
    store.add_person("Ana", Some("Cabin 1")).expect("person");
    store.add_person("Bea", None).expect("person");
    let people = store.people().expect("people");
    assert_eq!(people.len(), 2);
    assert_eq!(
        (people[0].name.as_str(), people[0].group.as_deref()),
        ("Ana", Some("Cabin 1"))
    );
    assert_eq!(people[1].group, None);
}

// ------------------------------------------------------------------ backups

#[test]
fn backup_now_keeps_the_last_three_and_they_are_valid_databases() {
    let dir = tempfile::tempdir().expect("tempdir");
    let project = new_project(&dir, "a.lumen");
    let store = project.store();
    let mut last = None;
    for i in 0..5 {
        store.add_person(&format!("P{i}"), None).expect("person");
        last = Some(store.backup_now().expect("backup"));
    }
    let backups = project.dir().join("backups");
    let mut files: Vec<_> = fs::read_dir(&backups)
        .expect("read backups")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .collect();
    files.sort();
    assert_eq!(files.len(), 3, "{files:?}");
    assert_eq!(files.last(), last.as_ref());
    // The newest snapshot holds all five people and is a standalone db.
    let copy = Project::create(&dir.path().join("restored.lumen")).expect("create");
    drop(copy);
    let restored_db = dir.path().join("restored.lumen").join("project.db");
    fs::copy(last.expect("backup"), &restored_db).expect("restore");
    let restored = Project::open(&dir.path().join("restored.lumen")).expect("open restored");
    assert_eq!(restored.store().people().expect("people").len(), 5);
}

// -------------------------------------------------------- summaries (CLI)

#[test]
fn decision_counts_and_per_person_photo_counts() {
    let dir = tempfile::tempdir().expect("tempdir");
    let project = new_project(&dir, "s.lumen");
    let store = project.store();
    let (_, ids) = seed(store, 4);
    run(&project, &FakeDecoder::new());
    let a = store.add_person("Ana", None).expect("person");
    let b = store.add_person("Beto", None).expect("person");
    let face_of = |i: usize| store.faces_of_photo(ids[i]).expect("faces")[0].id;

    store
        .set_manual_decision(face_of(0), Some(a))
        .expect("manual");
    store.set_manual_decision(face_of(1), None).expect("reject");
    store
        .save_decisions(vec![
            (
                face_of(2),
                MatchDecision::Auto {
                    person: a,
                    score: 0.9,
                },
            ),
            (
                face_of(3),
                MatchDecision::Review {
                    candidates: vec![(a, 0.5), (b, 0.4)],
                },
            ),
        ])
        .expect("decisions");

    let counts = store.decision_counts().expect("counts");
    assert_eq!(
        (
            counts.auto,
            counts.review,
            counts.unknown,
            counts.manual,
            counts.rejected
        ),
        (1, 1, 0, 1, 1)
    );

    let people = store.person_photo_counts().expect("people");
    assert_eq!(people.len(), 2);
    assert_eq!(
        (
            people[0].person.id,
            people[0].auto_photos,
            people[0].manual_photos
        ),
        (a, 1, 1)
    );
    assert_eq!(
        (
            people[1].person.id,
            people[1].auto_photos,
            people[1].manual_photos
        ),
        (b, 0, 0)
    );
}

#[test]
fn per_person_photo_counts_count_photos_not_faces() {
    let dir = tempfile::tempdir().expect("tempdir");
    let project = new_project(&dir, "s.lumen");
    let store = project.store();
    let (_, ids) = seed(store, 1);
    store.claim_next(None, 1).expect("claim");
    store
        .complete(
            ids[0],
            vec![face(&[1.0, 0.0], 100.0), face(&[0.9, 0.1], 100.0)],
            "m",
        )
        .expect("complete");
    let a = store.add_person("Ana", None).expect("person");
    let faces = store.faces_of_photo(ids[0]).expect("faces");
    let decisions = faces
        .iter()
        .map(|f| {
            (
                f.id,
                MatchDecision::Auto {
                    person: a,
                    score: 0.9,
                },
            )
        })
        .collect();
    store.save_decisions(decisions).expect("decisions");
    let people = store.person_photo_counts().expect("people");
    assert_eq!(
        people[0].auto_photos, 1,
        "two faces of one photo = one photo"
    );
}

// ------------------------------------------------------------ unnamed people

#[test]
fn grouping_sees_only_good_unknown_faces_nobody_decided() {
    use lumen_core::matching::MatchPolicy;
    use lumen_core::rematch::rematch;
    use lumen_core::review::{ReviewStore, UserDecision};
    use lumen_core::unnamed::GroupingStore;

    let dir = tempfile::tempdir().expect("tempdir");
    let project = new_project(&dir, "a.lumen");
    let store = project.store();
    let (_, ids) = seed(store, 2);
    store.set_active_model("m1").expect("model");
    let ana = store.add_person("Ana", None).expect("person");
    store
        .add_enrollment_sample(ana, &Embedding::new(vec![1.0, 0.0, 0.0]).expect("e"), "a")
        .expect("sample");
    store.claim_next(None, 2).expect("claim");
    store
        .complete(
            ids[0],
            vec![
                face(&[0.0, 1.0, 0.0], 90.0), // unknown, good: groupable
                face(&[1.0, 0.0, 0.0], 90.0), // Ana (auto)
                face(&[0.0, 0.0, 1.0], 20.0), // unknown but tiny
            ],
            "m1",
        )
        .expect("complete");
    store
        .complete(
            ids[1],
            vec![
                face(&[0.0, 1.0, 0.1], 90.0), // unknown, good: groupable
                face(&[0.0, 1.0, 0.2], 90.0), // unknown, then rejected by a person
                face(&[0.0, 1.0, 0.3], 90.0), // unknown, then confirmed as Ana
            ],
            "m1",
        )
        .expect("complete");
    let policy = MatchPolicy::new(0.8, 0.5, 0.1).expect("policy");
    rematch(store, &policy).expect("rematch");
    let faces: Vec<FaceId> = ids
        .iter()
        .flat_map(|p| store.faces_of_photo(*p).expect("faces"))
        .map(|f| f.id)
        .collect();
    store
        .decide(faces[4], UserDecision::Reject)
        .expect("reject");
    store
        .decide(faces[5], UserDecision::Confirm(ana))
        .expect("confirm");

    let found = store.unknown_faces_for_grouping().expect("faces");
    let got: Vec<(FaceId, PhotoId)> = found.iter().map(|f| (f.face, f.photo)).collect();
    assert_eq!(got, vec![(faces[0], ids[0]), (faces[3], ids[1])]);
    assert_eq!(found[0].embedding.dim(), 3);

    store.set_active_model("m2").expect("switch model");
    assert!(
        store
            .unknown_faces_for_grouping()
            .expect("faces")
            .is_empty(),
        "faces of another model are not grouped"
    );
}

#[test]
fn unnamed_letters_are_remembered_replaced_and_purged() {
    use lumen_core::unnamed::LetterStore;
    let dir = tempfile::tempdir().expect("tempdir");
    let project = new_project(&dir, "letters");
    let store = project.store();
    assert!(store.unnamed_letters().expect("empty").is_empty());
    store
        .save_unnamed_letters(&[(FaceId(1), 0), (FaceId(2), 1)])
        .expect("save");
    store
        .save_unnamed_letters(&[(FaceId(2), 3), (FaceId(9), 4)])
        .expect("update and insert");
    let all = store.unnamed_letters().expect("read");
    assert_eq!(all.len(), 3);
    assert_eq!(all[&FaceId(1)], 0);
    assert_eq!(all[&FaceId(2)], 3);
    assert_eq!(all[&FaceId(9)], 4);
    store.purge_biometrics().expect("purge");
    assert!(store.unnamed_letters().expect("purged").is_empty());
}
