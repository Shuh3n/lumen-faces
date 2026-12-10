//! M5 hardening: backup restore, biometric purge, person removal, face lookup,
//! diagnostics privacy, free-space guard, releasing claimed photos.

use std::fs;
use std::path::{Path, PathBuf};

use lumen_core::content_key::ContentKey;
use lumen_core::face::Embedding;
use lumen_core::ids::{FaceId, PersonId, PhotoId, RootId};
use lumen_core::matching::MatchDecision;
use lumen_core::photo::PhotoStatus;
use lumen_core::ports::{ProjectStore, StoreError};
use lumen_core::review::{ReviewStore, UserDecision};
use lumen_core::testing::{FixedDisk, face};
use lumen_store::{DiagnosticsInput, Project, SqliteStore, build_diagnostics, diagnostics_text};

/// A recognizable embedding: its first four floats are the needle.
const SECRET: [f32; 8] = [0.371, -1.913, 2.531, 0.117, 0.773, 1.231, -0.647, 3.217];

fn needle() -> Vec<u8> {
    let e = Embedding::new(SECRET.to_vec()).expect("embedding");
    e.as_slice()[..4]
        .iter()
        .flat_map(|f| f.to_le_bytes())
        .collect()
}

fn key(i: u32) -> ContentKey {
    let mut bytes = [0u8; 32];
    bytes[..4].copy_from_slice(&i.to_le_bytes());
    bytes[31] = 0xAA;
    ContentKey::from_bytes(bytes)
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

/// Every file under `dir` (recursively) holding `needle`.
fn files_containing(dir: &Path, needle: &[u8]) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).expect("read dir").filter_map(Result::ok) {
        let path = entry.path();
        if path.is_dir() {
            found.extend(files_containing(&path, needle));
        } else if contains(&fs::read(&path).expect("read"), needle) {
            found.push(path);
        }
    }
    found
}

/// One root and `n` photos, each processed with one face carrying `SECRET`.
fn seed_done(store: &SqliteStore, root_dir: &Path, n: u32) -> (RootId, Vec<PhotoId>) {
    let root = store.add_root(root_dir, "photos").expect("root");
    let mut ids = Vec::new();
    for i in 0..n {
        store
            .upsert_scanned_photo(root, &format!("p{i}.jpg"), key(i))
            .expect("upsert");
    }
    for photo in store.claim_next(None, 100).expect("claim") {
        store
            .complete(photo.id, vec![face(&SECRET, 90.0)], "m1")
            .expect("complete");
        ids.push(photo.id);
    }
    (root, ids)
}

fn garbage(path: &Path) {
    fs::write(path, vec![0xAB; 8192]).expect("write garbage");
}

// ------------------------------------------------------ backup and restore

#[test]
fn a_corrupt_database_is_replaced_by_the_newest_valid_backup() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("p.lumen");
    {
        let project = Project::create(&path).expect("create");
        project.store().add_person("Ana", None).expect("ana");
        project.store().backup_now().expect("backup");
        project.store().add_person("Bea", None).expect("bea");
    }
    garbage(&path.join("project.db"));

    let project = Project::open(&path).expect("open must recover");
    let recovery = project.recovery().expect("recovery is reported");
    assert!(recovery.restored_from.starts_with(path.join("backups")));
    let names: Vec<_> = project
        .store()
        .people()
        .expect("people")
        .into_iter()
        .map(|p| p.name)
        .collect();
    assert_eq!(names, ["Ana"], "state of the newest backup");
    assert_eq!(
        fs::read(&recovery.corrupt_copy).expect("kept"),
        vec![0xAB; 8192],
        "the damaged file is kept for inspection"
    );
    let kept = recovery
        .corrupt_copy
        .file_name()
        .and_then(|n| n.to_str())
        .expect("name")
        .to_owned();
    assert!(kept.starts_with("project.db.corrupt-"), "{kept}");
    drop(project);
    assert!(
        Project::open(&path).expect("reopen").recovery().is_none(),
        "recovery happens once"
    );
}

#[test]
fn a_damaged_newest_backup_is_skipped_for_an_older_valid_one() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("p.lumen");
    {
        let project = Project::create(&path).expect("create");
        project.store().add_person("Ana", None).expect("ana");
        project.store().backup_now().expect("first backup");
        project.store().add_person("Bea", None).expect("bea");
        let newest = project.store().backup_now().expect("second backup");
        garbage(&newest);
    }
    garbage(&path.join("project.db"));
    let project = Project::open(&path).expect("open must recover");
    let people = project.store().people().expect("people");
    assert_eq!(people.len(), 1);
    assert_eq!(people[0].name, "Ana");
}

#[test]
fn without_a_valid_backup_open_fails_and_leaves_the_file_alone() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("p.lumen");
    drop(Project::create(&path).expect("create"));
    garbage(&path.join("project.db"));
    let err = Project::open(&path).expect_err("nothing to restore");
    assert!(err.to_string().contains("no valid backup"), "{err}");
    assert_eq!(
        fs::read(path.join("project.db")).expect("still there"),
        vec![0xAB; 8192]
    );
}

#[test]
fn failures_that_are_not_damage_do_not_trigger_a_restore() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("p.lumen");
    {
        let project = Project::create(&path).expect("create");
        project.store().backup_now().expect("backup");
    }
    {
        let conn = rusqlite::Connection::open(path.join("project.db")).expect("open");
        conn.pragma_update(None, "user_version", 99).expect("bump");
    }
    let err = Project::open(&path).expect_err("newer schema");
    assert!(err.to_string().contains("newer"), "{err}");
    let leftovers: Vec<_> = fs::read_dir(&path)
        .expect("ls")
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().contains("corrupt"))
        .collect();
    assert!(leftovers.is_empty(), "the database must not be moved away");
}

#[test]
fn rotating_backups_keep_only_the_last_three() {
    let dir = tempfile::tempdir().expect("tempdir");
    let project = Project::create(&dir.path().join("p.lumen")).expect("create");
    for _ in 0..5 {
        project.store().backup_now().expect("backup");
    }
    let n = fs::read_dir(project.dir().join("backups"))
        .expect("ls")
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().starts_with("backup-"))
        .count();
    assert_eq!(n, 3);
}

// -------------------------------------------------------------- disk space

#[test]
fn a_backup_fails_early_with_a_typed_error_when_the_disk_is_too_full() {
    let dir = tempfile::tempdir().expect("tempdir");
    let project = Project::create(&dir.path().join("p.lumen")).expect("create");
    let before = fs::read_dir(project.dir().join("backups"))
        .expect("ls")
        .count();
    let err = project
        .store()
        .backup_now_with(&FixedDisk::with_free(1024))
        .expect_err("no room");
    match err {
        StoreError::LowDiskSpace(low) => {
            assert_eq!(low.available, 1024);
            assert!(low.needed > 1024);
        }
        other => panic!("expected LowDiskSpace, got {other:?}"),
    }
    let after = fs::read_dir(project.dir().join("backups"))
        .expect("ls")
        .count();
    assert_eq!(before, after, "nothing was written");
    project
        .store()
        .backup_now_with(&FixedDisk::with_free(u64::MAX))
        .expect("plenty of room");
}

// --------------------------------------------------------------- face(id)

#[test]
fn face_lookup_returns_photo_box_and_index_within_the_photo() {
    let dir = tempfile::tempdir().expect("tempdir");
    let project = Project::create(&dir.path().join("p.lumen")).expect("create");
    let store = project.store();
    let root = store.add_root(dir.path(), "r").expect("root");
    store
        .upsert_scanned_photo(root, "a.jpg", key(1))
        .expect("upsert");
    let photo = store.claim_next(None, 1).expect("claim").remove(0);
    store
        .complete(
            photo.id,
            vec![
                face(&SECRET, 50.0),
                face(&SECRET, 70.0),
                face(&SECRET, 90.0),
            ],
            "m1",
        )
        .expect("complete");
    let faces = store.faces_of_photo(photo.id).expect("faces");

    for (i, f) in faces.iter().enumerate() {
        let found = store.face(f.id).expect("lookup").expect("exists");
        assert_eq!(found.photo_id, photo.id);
        assert_eq!(found.index_in_photo, i);
        assert_eq!(found.bbox, f.face.detection.bbox);
    }
    assert_eq!(store.face(FaceId(9999)).expect("lookup"), None);
}

// ------------------------------------------------------------------- purge

#[test]
fn purge_removes_every_embedding_byte_but_keeps_photos_and_exports() {
    let dir = tempfile::tempdir().expect("tempdir");
    let project_dir = dir.path().join("p.lumen");
    let project = Project::create(&project_dir).expect("create");
    let store = project.store();
    let (_, ids) = seed_done(store, dir.path(), 6);
    let ana = store.add_person("Ana", None).expect("ana");
    store
        .add_enrollment_sample(ana, &Embedding::new(SECRET.to_vec()).expect("e"), "e.jpg")
        .expect("sample");
    let face_id = store.faces_of_photo(ids[0]).expect("faces")[0].id;
    store
        .decide(face_id, UserDecision::Confirm(ana))
        .expect("decide");
    store.backup_now().expect("backup holds the embeddings too");

    fs::write(project_dir.join("cache/faces/1.jpg"), b"thumb").expect("thumb");
    fs::create_dir_all(project_dir.join("cache/faces/sub")).expect("mkdir");
    fs::write(project_dir.join("cache/faces/sub/2.jpg"), b"thumb").expect("thumb");
    fs::write(project_dir.join("exports/Ana.jpg"), b"exported photo").expect("export");

    assert!(
        !files_containing(&project_dir, &needle()).is_empty(),
        "sanity: the vector is on disk before the purge"
    );

    let report = project.purge_biometrics().expect("purge");
    assert_eq!(report.store.faces, 6);
    assert_eq!(report.store.enrollment_samples, 1);
    assert_eq!(report.thumbnails_removed, 2);
    assert!(report.store.backups_removed >= 1);
    assert!(report.store.fresh_backup);

    let leaks = files_containing(&project_dir, &needle());
    assert!(leaks.is_empty(), "embedding bytes remain in {leaks:?}");

    // Kept: photo list, statuses, people (names only), exports.
    assert_eq!(store.counts().expect("counts").done, 6);
    assert_eq!(store.people().expect("people").len(), 1);
    assert_eq!(
        fs::read(project_dir.join("exports/Ana.jpg")).expect("export kept"),
        b"exported photo"
    );
    assert_eq!(
        fs::read_dir(project_dir.join("cache/faces"))
            .expect("ls")
            .count(),
        0
    );
    // Gone: faces, decisions, samples.
    assert!(store.faces_of_photo(ids[0]).expect("faces").is_empty());
    assert_eq!(store.decision_counts().expect("counts").manual, 0);
    assert!(store.gallery().expect("gallery").is_empty());
    // The cleaned database and its fresh backup are healthy and still usable.
    assert_eq!(
        fs::read_dir(project_dir.join("backups"))
            .expect("ls")
            .count(),
        1
    );
    drop(project);
    Project::open(&project_dir).expect("reopens cleanly");
}

#[test]
fn purge_also_deletes_damaged_copies_left_by_an_earlier_recovery() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("p.lumen");
    {
        let project = Project::create(&path).expect("create");
        seed_done(project.store(), dir.path(), 2);
        project.store().backup_now().expect("backup");
    }
    garbage(&path.join("project.db"));
    let project = Project::open(&path).expect("recover");
    let copy = project.recovery().expect("recovered").corrupt_copy.clone();
    assert!(copy.exists());
    let report = project.purge_biometrics().expect("purge");
    assert_eq!(report.store.corrupt_copies_removed, 1);
    assert!(!copy.exists());
}

// ------------------------------------------------------------ delete person

#[test]
fn deleting_a_person_removes_their_samples_decisions_and_traces() {
    let dir = tempfile::tempdir().expect("tempdir");
    let project_dir = dir.path().join("p.lumen");
    let project = Project::create(&project_dir).expect("create");
    let store = project.store();
    let (_, ids) = seed_done(store, dir.path(), 4);
    let faces: Vec<FaceId> = ids
        .iter()
        .map(|id| store.faces_of_photo(*id).expect("faces")[0].id)
        .collect();

    let ana = store
        .add_person("Zoltan Quimby", Some("Cabin Nine"))
        .expect("ana");
    let bea = store.add_person("Bea", None).expect("bea");
    for p in [ana, bea] {
        store
            .add_enrollment_sample(p, &Embedding::new(SECRET.to_vec()).expect("e"), "e.jpg")
            .expect("sample");
    }
    store
        .save_decisions(vec![
            (
                faces[0],
                MatchDecision::Auto {
                    person: ana,
                    score: 0.9,
                },
            ),
            (
                faces[1],
                MatchDecision::Review {
                    candidates: vec![(bea, 0.7), (ana, 0.6)],
                },
            ),
            (
                faces[2],
                MatchDecision::Auto {
                    person: bea,
                    score: 0.9,
                },
            ),
        ])
        .expect("decisions");
    store
        .decide(faces[3], UserDecision::Confirm(ana))
        .expect("manual");
    store.backup_now().expect("backup mentions Zoltan");
    assert!(!files_containing(&project_dir, b"Zoltan").is_empty());

    let removed = store.delete_person(ana).expect("delete");
    assert_eq!(removed.samples, 1);
    assert_eq!(removed.decisions, 3, "assigned, candidate-of and manual");
    assert!(removed.fresh_backup);

    let people = store.people().expect("people");
    assert_eq!(people.len(), 1);
    assert_eq!(people[0].id, bea);
    // Bea's data is untouched; the others are undecided again.
    assert!(store.assignment(faces[2]).expect("a").is_some());
    for f in [faces[0], faces[1], faces[3]] {
        assert_eq!(store.assignment(f).expect("a"), None, "{f:?}");
    }
    assert_eq!(
        store.undo_depth().expect("depth"),
        0,
        "their undo steps are gone"
    );
    let conn = rusqlite::Connection::open(project_dir.join("project.db")).expect("open");
    let samples_of = |p: PersonId| -> i64 {
        conn.query_row(
            "SELECT COUNT(*) FROM enrollment_samples WHERE person_id = ?1",
            [p.0],
            |r| r.get(0),
        )
        .expect("count")
    };
    assert_eq!((samples_of(ana), samples_of(bea)), (0, 1));
    assert!(store.delete_person(PersonId(4242)).is_err());
    assert!(
        files_containing(&project_dir, b"Zoltan").is_empty()
            && files_containing(&project_dir, b"Cabin Nine").is_empty(),
        "the name is gone from the database and every backup"
    );
    // The database is consistent: matching can run again over the freed faces.
    assert_eq!(store.faces_for_matching().expect("faces").len(), 4);
}

// ------------------------------------------------------------- diagnostics

#[test]
fn diagnostics_never_contain_names_paths_or_embeddings() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root_dir = dir.path().join("Secret Camp Photos");
    fs::create_dir_all(&root_dir).expect("mkdir");
    let project_dir = dir.path().join("Private Event.lumen");
    let project = Project::create(&project_dir).expect("create");
    let store = project.store();
    let (_, ids) = seed_done(store, &root_dir, 2);
    let ana = store
        .add_person("Ana Pérez", Some("Cabin Zorro"))
        .expect("ana");
    store
        .add_enrollment_sample(ana, &Embedding::new(SECRET.to_vec()).expect("e"), "e.jpg")
        .expect("sample");

    // A failing photo whose reason leaks everything it could.
    store
        .upsert_scanned_photo(RootId(1), "Ana Pérez/IMG_1.jpg", key(77))
        .expect("upsert");
    let bad = store.claim_next(None, 10).expect("claim").remove(0);
    let reason = format!(
        "i/o error: cannot read {}\\Ana Pérez\\IMG_1.jpg for ana pérez in Cabin Zorro; also C:\\Users\\Someone Else\\Pictures\\x.jpg",
        root_dir.display()
    );
    store.fail(bad.id, &reason).expect("fail");
    assert_eq!(
        store.photo(bad.id).expect("p").expect("row").status,
        PhotoStatus::Pending
    );
    let _ = ids;

    let input = DiagnosticsInput {
        app_version: "0.5.0".into(),
        os: "Windows 11 10.0.26300".into(),
        engine_target: "DirectML".into(),
        engine_fallback_reason: Some(format!(
            "device lost while reading {}\\a.jpg",
            root_dir.display()
        )),
        model_versions: vec!["yunet-2023mar".into(), "auraface-v1".into()],
    };
    let text = diagnostics_text(&project, &input).expect("report");
    let zip = build_diagnostics(&project, &input).expect("zip");

    let forbidden: Vec<String> = [
        "Ana",
        "Pérez",
        "Perez",
        "Zorro",
        "Cabin",
        "Secret Camp",
        "Someone Else",
        "Private Event",
        "Users",
        "IMG_1",
        dir.path().to_string_lossy().as_ref(),
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();
    for bad in &forbidden {
        assert!(
            !text.contains(bad.as_str()),
            "report leaks {bad:?}:\n{text}"
        );
        assert!(
            !contains(&zip, bad.as_bytes()),
            "zip leaks {bad:?} (stored uncompressed, so this is a real check)"
        );
    }
    assert!(!contains(&zip, &needle()), "no embedding bytes");

    // What it should say.
    for expected in [
        "app_version=0.5.0",
        "os=Windows 11 10.0.26300",
        "engine=DirectML",
        "model_versions=yunet-2023mar,auraface-v1",
        "active_model=m1",
        "schema_version=5",
        "quick_check=ok",
        "people=1 faces=2 enrollment_samples=1",
        "photos pending=1",
        "attempts=1",
        "<path>",
    ] {
        assert!(text.contains(expected), "missing {expected:?} in:\n{text}");
    }

    // The archive opens with a standard reader.
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip)).expect("a valid zip archive");
    assert!(archive.by_name("diagnostics.txt").is_ok());
}

// ------------------------------------------------------------ release photo

#[test]
fn a_released_photo_goes_back_to_pending_without_an_attempt() {
    let dir = tempfile::tempdir().expect("tempdir");
    let project = Project::create(&dir.path().join("p.lumen")).expect("create");
    let store = project.store();
    let root = store.add_root(dir.path(), "r").expect("root");
    store
        .upsert_scanned_photo(root, "a.jpg", key(1))
        .expect("upsert");
    let photo = store.claim_next(None, 1).expect("claim").remove(0);
    store.release(photo.id).expect("release");
    let p = store.photo(photo.id).expect("read").expect("row");
    assert_eq!((p.status, p.attempts), (PhotoStatus::Pending, 0));
    assert!(
        store.release(photo.id).is_err(),
        "only a claimed photo can be released"
    );
}

// ------------------------------------------------------------- model change

#[test]
fn switching_models_drops_old_faces_and_requeues_their_photos_for_re_embedding() {
    use lumen_core::processing::{RunConfig, RunControl, Runner};
    use lumen_core::testing::{FakeDecoder, FakeEngine, RecordingSink};

    let dir = tempfile::tempdir().expect("tempdir");
    let project = Project::create(&dir.path().join("p.lumen")).expect("create");
    let store = project.store();
    let (_, ids) = seed_done(store, dir.path(), 3);
    assert_eq!(store.active_model().expect("m").as_deref(), Some("m1"));
    let face_id = store.faces_of_photo(ids[0]).expect("faces")[0].id;
    let ana = store.add_person("Ana", None).expect("ana");
    store
        .decide(face_id, UserDecision::Confirm(ana))
        .expect("decide");

    let switched = store.switch_model("fake-model-v1").expect("switch");
    assert_eq!((switched.faces_deleted, switched.photos_requeued), (3, 3));
    assert_eq!(store.counts().expect("counts").pending, 3);
    assert!(store.faces_of_photo(ids[0]).expect("faces").is_empty());
    assert_eq!(store.decision_counts().expect("c").manual, 0);

    Runner::run(
        store,
        &FakeDecoder::new(),
        &mut FakeEngine::new(),
        &RecordingSink::new(),
        &RunControl::new(),
        &RunConfig::default(),
    )
    .expect("re-embed run");
    assert_eq!(store.counts().expect("counts").done, 3);
    let faces = store.faces_of_photo(ids[0]).expect("faces");
    assert_eq!(faces.len(), 1);
    assert_eq!(faces[0].model_id, "fake-model-v1");

    let again = store.switch_model("fake-model-v1").expect("same model");
    assert_eq!(
        (again.faces_deleted, again.photos_requeued),
        (0, 0),
        "switching to the active model changes nothing"
    );
}

#[test]
fn pending_photos_are_counted_per_root() {
    let dir = tempfile::tempdir().expect("tempdir");
    let project = Project::create(&dir.path().join("p.lumen")).expect("create");
    let store = project.store();
    let usb = store.add_root(Path::new("E:/camp"), "camp").expect("usb");
    let pc = store.add_root(Path::new("C:/camp"), "pc").expect("pc");
    for i in 0..3 {
        store
            .upsert_scanned_photo(usb, &format!("u{i}.jpg"), key(i))
            .expect("upsert");
    }
    store
        .upsert_scanned_photo(pc, "p.jpg", key(10))
        .expect("upsert");
    assert_eq!(
        store.pending_by_root().expect("pending"),
        vec![(usb, 3), (pc, 1)]
    );
    for photo in store.claim_next(None, 100).expect("claim") {
        if photo.root_id == pc {
            store
                .complete(photo.id, vec![face(&SECRET, 90.0)], "m1")
                .expect("complete");
        } else {
            store.release(photo.id).expect("release");
        }
    }
    assert_eq!(store.pending_by_root().expect("pending"), vec![(usb, 3)]);
}
