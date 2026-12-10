//! End-to-end tests of the exporter over a real SQLite project: what is
//! exported, naming, folders, collages, zips, resume and incremental re-export.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use image::codecs::jpeg::JpegEncoder;
use image::{ExtendedColorType, ImageEncoder};
use lumen_core::content_key::ContentKey;
use lumen_core::export::{ExportEvent, ExportKind, ExportSink, ExportStatus, ExportStore};
use lumen_core::ids::{FaceId, PersonId, PhotoId, RootId};
use lumen_core::matching::MatchDecision;
use lumen_core::ports::ProjectStore;
use lumen_core::processing::RunControl;
use lumen_core::review::{ReviewStore, UserDecision};
use lumen_core::testing::face;
use lumen_export::{CollageLayout, ExportOptions, Exporter};
use lumen_store::{Project, SqliteStore};

// ------------------------------------------------------------------ fixture

fn jpeg(index: u32) -> Vec<u8> {
    let (w, h) = (64u32, 48u32);
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            rgb.extend([
                (index * 37 % 256) as u8,
                (x * 4 % 256) as u8,
                (y * 5 % 256) as u8,
            ]);
        }
    }
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, 90)
        .write_image(&rgb, w, h, ExtendedColorType::Rgb8)
        .expect("encode");
    out
}

/// Inserts an EXIF APP1 holding only `DateTimeOriginal` right after SOI.
fn with_exif_date(jpeg: &[u8], date: &str) -> Vec<u8> {
    let mut tiff = Vec::new();
    tiff.extend(b"II");
    tiff.extend(42u16.to_le_bytes());
    tiff.extend(8u32.to_le_bytes());
    // IFD0: one entry, the Exif IFD pointer.
    tiff.extend(1u16.to_le_bytes());
    tiff.extend(0x8769u16.to_le_bytes());
    tiff.extend(4u16.to_le_bytes());
    tiff.extend(1u32.to_le_bytes());
    tiff.extend(26u32.to_le_bytes()); // Exif IFD at 8 + 18
    tiff.extend(0u32.to_le_bytes());
    // Exif IFD: DateTimeOriginal, string at 26 + 18.
    tiff.extend(1u16.to_le_bytes());
    tiff.extend(0x9003u16.to_le_bytes());
    tiff.extend(2u16.to_le_bytes());
    tiff.extend(20u32.to_le_bytes());
    tiff.extend(44u32.to_le_bytes());
    tiff.extend(0u32.to_le_bytes());
    tiff.extend(date.as_bytes());
    tiff.push(0);
    let mut body = b"Exif\0\0".to_vec();
    body.extend(&tiff);
    let mut out = vec![0xFF, 0xD8, 0xFF, 0xE1];
    out.extend(((body.len() + 2) as u16).to_be_bytes());
    out.extend(&body);
    out.extend(&jpeg[2..]);
    out
}

fn key(i: u32) -> ContentKey {
    let mut bytes = [0u8; 32];
    bytes[..4].copy_from_slice(&i.to_le_bytes());
    bytes[31] = 0xEE;
    ContentKey::from_bytes(bytes)
}

struct World {
    _dir: tempfile::TempDir,
    project: Project,
    library: PathBuf,
    root: RootId,
    out: PathBuf,
    next_key: u32,
    people: Vec<PersonId>,
}

impl World {
    fn new(people: &[&str]) -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let library = dir.path().join("library");
        fs::create_dir_all(&library).expect("library");
        let project = Project::create(&dir.path().join("p.lumen")).expect("project");
        let store = project.store();
        let root = store.add_root(&library, "library").expect("root");
        let people = people
            .iter()
            .map(|n| store.add_person(n, None).expect("person"))
            .collect();
        Self {
            out: dir.path().join("out"),
            _dir: dir,
            project,
            library,
            root,
            next_key: 0,
            people,
        }
    }

    fn store(&self) -> &SqliteStore {
        self.project.store()
    }

    /// Writes a photo file, registers it and gives it `faces` undecided faces.
    fn photo(&mut self, rel: &str, bytes: &[u8], faces: usize) -> (PhotoId, Vec<FaceId>) {
        let path = self.library.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
        self.next_key += 1;
        let store = self.store();
        store
            .upsert_scanned_photo(self.root, rel, key(self.next_key))
            .expect("scan");
        let claimed = store.claim_next(None, 1).expect("claim");
        let photo = claimed[0].id;
        let fs_: Vec<_> = (0..faces)
            .map(|i| face(&[1.0, i as f32, 0.0], 50.0))
            .collect();
        store.complete(photo, fs_, "m").expect("complete");
        let ids = store
            .faces_of_photo(photo)
            .expect("faces")
            .into_iter()
            .map(|f| f.id)
            .collect();
        (photo, ids)
    }

    /// `n` plain photos `img_00.jpg`... each with one face confirmed for `person`.
    fn photos_for(&mut self, person: usize, n: usize) -> Vec<PhotoId> {
        (0..n)
            .map(|i| {
                let idx = (person * 1000 + i) as u32;
                let rel = format!("p{person}/img_{i:02}.jpg");
                let (photo, faces) = self.photo(&rel, &jpeg(idx), 1);
                self.auto(faces[0], person);
                photo
            })
            .collect()
    }

    fn auto(&self, face: FaceId, person: usize) {
        self.store()
            .save_decisions(vec![(
                face,
                MatchDecision::Auto {
                    person: self.people[person],
                    score: 0.9,
                },
            )])
            .expect("auto");
    }

    fn confirm(&self, face: FaceId, person: usize) {
        self.store()
            .decide(face, UserDecision::Confirm(self.people[person]))
            .expect("confirm");
    }

    fn reject(&self, face: FaceId) {
        self.store()
            .decide(face, UserDecision::Reject)
            .expect("reject");
    }

    fn review(&self, face: FaceId, person: usize) {
        self.store()
            .save_decisions(vec![(
                face,
                MatchDecision::Review {
                    candidates: vec![(self.people[person], 0.5)],
                },
            )])
            .expect("review");
    }

    fn unknown(&self, face: FaceId) {
        self.store()
            .save_decisions(vec![(face, MatchDecision::Unknown { best: None })])
            .expect("unknown");
    }

    fn export(&self, options: &ExportOptions) -> lumen_export::ExportOutcome {
        Exporter::run(
            self.store(),
            &self.out,
            options,
            &RunControl::new(),
            &Recorder::default(),
        )
        .expect("export")
    }
}

#[derive(Default)]
struct Recorder {
    events: Mutex<Vec<ExportEvent>>,
    /// Stop the run after this many finished items.
    stop_after: Option<(usize, RunControl)>,
}

impl ExportSink for Recorder {
    fn emit(&self, event: ExportEvent) {
        if let (ExportEvent::ItemDone { done, .. }, Some((n, control))) = (&event, &self.stop_after)
            && done >= n
        {
            control.stop();
        }
        self.events.lock().unwrap().push(event);
    }
}

fn folders() -> ExportOptions {
    ExportOptions {
        event_name: "Camp".into(),
        ..ExportOptions::default()
    }
}

fn all_outputs() -> ExportOptions {
    ExportOptions {
        folders: true,
        collages: true,
        zips: true,
        ..folders()
    }
}

/// Every file under `dir`: relative `/` path to bytes.
fn tree(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        let Ok(rd) = fs::read_dir(dir) else { return };
        for entry in rd.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(base, &path, out);
            } else {
                let rel = path
                    .strip_prefix(base)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.insert(rel, fs::read(&path).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

fn names(tree: &BTreeMap<String, Vec<u8>>) -> Vec<&str> {
    tree.keys().map(String::as_str).collect()
}

fn zip_entries(path: &Path) -> Vec<(String, Vec<u8>)> {
    let mut archive = zip::ZipArchive::new(fs::File::open(path).unwrap()).expect("valid zip");
    (0..archive.len())
        .map(|i| {
            let mut f = archive.by_index(i).unwrap();
            assert_eq!(f.compression(), zip::CompressionMethod::Stored);
            let mut data = Vec::new();
            f.read_to_end(&mut data).unwrap();
            (f.name().expect("utf-8 name").into_owned(), data)
        })
        .collect()
}

// -------------------------------------------------------------------- tests

#[test]
fn only_auto_and_manual_decisions_are_exported() {
    let mut w = World::new(&["Ana", "Luis"]);
    let (_, f_auto) = w.photo("auto.jpg", &jpeg(1), 1);
    let (_, f_manual) = w.photo("manual.jpg", &jpeg(2), 1);
    let (_, f_review) = w.photo("review.jpg", &jpeg(3), 1);
    let (_, f_unknown) = w.photo("unknown.jpg", &jpeg(4), 1);
    let (_, f_rejected) = w.photo("rejected.jpg", &jpeg(5), 1);
    let (_, f_undecided) = w.photo("undecided.jpg", &jpeg(6), 1);
    let (_, f_luis) = w.photo("luis.jpg", &jpeg(7), 1);
    w.auto(f_auto[0], 0);
    w.review(f_manual[0], 1);
    w.confirm(f_manual[0], 0);
    w.review(f_review[0], 0);
    w.unknown(f_unknown[0]);
    w.auto(f_rejected[0], 0);
    w.reject(f_rejected[0]);
    let _ = f_undecided;
    w.auto(f_luis[0], 1);

    let outcome = w.export(&folders());
    assert!(outcome.finished);
    let t = tree(&w.out);
    assert_eq!(
        names(&t),
        ["Ana/auto.jpg", "Ana/manual.jpg", "Luis/luis.jpg"],
        "Review, Unknown, Rejected and undecided faces never export"
    );
    assert_eq!(t["Ana/auto.jpg"], jpeg(1));
    assert_eq!(t["Ana/manual.jpg"], jpeg(2));
}

#[test]
fn a_photo_with_two_people_goes_to_each_of_them_once() {
    let mut w = World::new(&["Ana", "Luis"]);
    let (_, faces) = w.photo("group.jpg", &jpeg(1), 3);
    w.auto(faces[0], 0);
    w.auto(faces[1], 1);
    w.auto(faces[2], 0); // two faces of Ana in one photo: still one file

    w.export(&folders());
    let t = tree(&w.out);
    assert_eq!(names(&t), ["Ana/group.jpg", "Luis/group.jpg"]);
    assert_eq!(t["Ana/group.jpg"], t["Luis/group.jpg"]);
}

#[test]
fn names_are_sanitized_deduplicated_and_collisions_numbered() {
    let mut w = World::new(&["Ana/Pérez", "ana/pérez", "CON", "Collages", "..."]);
    for (i, p) in (0..5).enumerate() {
        let (_, f) = w.photo(&format!("d{i}/IMG.jpg"), &jpeg(i as u32), 1);
        w.auto(f[0], p);
    }
    // Two photos of Ana with the same file name in different folders.
    let (_, f1) = w.photo("a/same.jpg", &jpeg(50), 1);
    let (_, f2) = w.photo("b/same.JPG", &jpeg(51), 1);
    w.auto(f1[0], 0);
    w.auto(f2[0], 0);

    w.export(&folders());
    let t = tree(&w.out);
    assert_eq!(
        names(&t),
        [
            "Ana_Pérez/IMG.jpg",
            "Ana_Pérez/same (2).JPG",
            "Ana_Pérez/same.jpg",
            "Collages (2)/IMG.jpg",
            "Person 5/IMG.jpg",
            "_CON/IMG.jpg",
            "ana_pérez (2)/IMG.jpg",
        ]
    );
    assert_eq!(t["Ana_Pérez/same.jpg"], jpeg(50));
    assert_eq!(t["Ana_Pérez/same (2).JPG"], jpeg(51));
}

#[test]
fn collages_are_split_into_sheets_with_the_layout_dimensions() {
    let mut w = World::new(&["Ana Pérez"]);
    w.photos_for(0, 10);
    let opts = ExportOptions {
        folders: false,
        collages: true,
        ..folders()
    };
    assert!(w.export(&opts).finished);
    let t = tree(&w.out);
    assert_eq!(
        names(&t),
        ["Collages/Ana Pérez_01.jpg", "Collages/Ana Pérez_02.jpg"]
    );
    for bytes in t.values() {
        let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Jpeg)
            .expect("jpeg")
            .into_rgb8();
        assert_eq!(img.dimensions(), (3508, 2480));
    }

    // Phone layout: 8 per sheet, so 10 photos still make 2 sheets, portrait.
    let phone_out = w._dir.path().join("phone");
    let phone = ExportOptions {
        collage_layout: CollageLayout::Phone,
        ..opts
    };
    Exporter::run(
        w.store(),
        &phone_out,
        &phone,
        &RunControl::new(),
        &Recorder::default(),
    )
    .expect("phone export");
    let t = tree(&phone_out);
    assert_eq!(t.len(), 2);
    let img = image::load_from_memory_with_format(
        &t["Collages/Ana Pérez_01.jpg"],
        image::ImageFormat::Jpeg,
    )
    .unwrap()
    .into_rgb8();
    assert_eq!(img.dimensions(), (1080, 1920));
}

#[test]
fn zips_hold_the_originals_stored_and_in_capture_order() {
    let mut w = World::new(&["Ana"]);
    // File names sort one way, capture times the other; one photo has an EXIF
    // date older than any modification time.
    let (a, fa) = w.photo("a_newest.jpg", &jpeg(1), 1);
    let (b, fb) = w.photo("b_middle.jpg", &jpeg(2), 1);
    let (c, fc) = w.photo("c_oldest.jpg", &jpeg(3), 1);
    let exif_bytes = with_exif_date(&jpeg(4), "2001:02:03 04:05:06");
    let (d, fd) = w.photo("d_exif_2001.jpg", &exif_bytes, 1);
    let _ = (a, b, c, d);
    for f in [&fa, &fb, &fc, &fd] {
        w.auto(f[0], 0);
    }
    let base = SystemTime::now() - Duration::from_secs(10_000_000);
    for (name, age) in [
        ("a_newest.jpg", 300),
        ("b_middle.jpg", 200),
        ("c_oldest.jpg", 100),
        ("d_exif_2001.jpg", 0),
    ] {
        let file = fs::OpenOptions::new()
            .write(true)
            .open(w.library.join(name))
            .unwrap();
        file.set_modified(base + Duration::from_secs(age * 1000))
            .unwrap();
    }

    let opts = ExportOptions {
        folders: false,
        zips: true,
        ..folders()
    };
    assert!(w.export(&opts).finished);
    let t = tree(&w.out);
    assert_eq!(names(&t), ["Zips/Ana.zip"]);
    let entries = zip_entries(&w.out.join("Zips").join("Ana.zip"));
    let order: Vec<&str> = entries.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        order,
        [
            "d_exif_2001.jpg",
            "c_oldest.jpg",
            "b_middle.jpg",
            "a_newest.jpg"
        ],
        "EXIF date first, then oldest file time"
    );
    assert_eq!(entries[0].1, exif_bytes);
    assert_eq!(entries[1].1, jpeg(3));
}

#[test]
fn zips_split_by_size_and_every_photo_lands_in_exactly_one_part() {
    let mut w = World::new(&["Ana"]);
    let photos = w.photos_for(0, 7);
    assert_eq!(photos.len(), 7);
    let one = jpeg(0).len() as u64;
    // Room for roughly three photos per archive.
    let max = 3 * (one + 200);
    let opts = ExportOptions {
        folders: false,
        zips: true,
        zip_max_bytes: Some(max),
        ..folders()
    };
    assert!(w.export(&opts).finished);
    let t = tree(&w.out);
    let parts: Vec<&str> = names(&t);
    assert!(parts.len() >= 3, "{parts:?}");
    let total = parts.len();
    let mut seen = Vec::new();
    for (i, name) in parts.iter().enumerate() {
        assert!(
            name.starts_with("Zips/Ana (") && name.ends_with(&format!(" of {total}).zip")),
            "{name}"
        );
        assert!(name.contains(&format!("({} of", i + 1)), "{name}");
        assert!(t[*name].len() as u64 <= max, "{name} is over the limit");
        for (entry, data) in zip_entries(&w.out.join(name)) {
            assert!(!data.is_empty());
            seen.push(entry);
        }
    }
    seen.sort();
    let expected: Vec<String> = (0..7).map(|i| format!("img_{i:02}.jpg")).collect();
    assert_eq!(seen, expected);
}

#[test]
fn stopping_midway_and_resuming_equals_an_uninterrupted_export() {
    let build = || {
        let mut w = World::new(&["Ana", "Luis"]);
        w.photos_for(0, 12);
        w.photos_for(1, 5);
        w
    };
    let reference = build();
    assert!(reference.export(&all_outputs()).finished);
    let expected = tree(&reference.out);
    assert!(expected.len() > 20);

    let w = build();
    let control = RunControl::new();
    let sink = Recorder {
        stop_after: Some((7, control.clone())),
        ..Recorder::default()
    };
    let first = Exporter::run(w.store(), &w.out, &all_outputs(), &control, &sink).unwrap();
    assert!(first.stopped && !first.finished);
    assert!(
        first.counts.pending > 0 && first.counts.done == 7,
        "{first:?}"
    );
    let partial_tree = tree(&w.out);
    assert!(partial_tree.len() < expected.len());
    assert!(
        partial_tree.keys().all(|k| !k.ends_with(".partial")),
        "a stopped export leaves no partial files"
    );

    let second = w.export(&all_outputs());
    assert!(second.resumed, "same folder and options resume the run");
    assert_eq!(second.run, first.run);
    assert!(second.finished && !second.stopped);
    assert_eq!(second.counts.pending, 0);
    assert_eq!(tree(&w.out), expected);
}

#[test]
fn a_crash_between_writing_a_file_and_marking_it_is_repaired_on_resume() {
    let mut w = World::new(&["Ana"]);
    w.photos_for(0, 4);
    let opts = all_outputs();
    let prepared = Exporter::prepare(w.store(), &w.out, &opts).unwrap();
    // Simulate a kill: a finished file whose item is still pending, plus junk.
    let items = w.store().export_items(prepared.run.id).unwrap();
    assert!(items.iter().all(|i| i.status == ExportStatus::Pending));
    let file_item = items.iter().find(|i| i.kind == ExportKind::File).unwrap();
    let target = w.out.join(&file_item.target_path);
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    fs::write(&target, jpeg(0)).unwrap();
    fs::write(w.out.join("Ana").join("img_01.jpg.partial"), b"half a file").unwrap();
    fs::create_dir_all(w.out.join("Zips")).unwrap();
    fs::write(w.out.join("Zips").join("Ana.zip.partial"), b"half a zip").unwrap();

    let outcome = Exporter::run(
        w.store(),
        &w.out,
        &opts,
        &RunControl::new(),
        &Recorder::default(),
    )
    .unwrap();
    assert!(outcome.resumed && outcome.finished);
    let t = tree(&w.out);
    assert!(
        t.keys().all(|k| !k.ends_with(".partial")),
        "{:?}",
        names(&t)
    );
    assert_eq!(t["Ana/img_00.jpg"], jpeg(0));
    assert_eq!(t.len(), 4 + 1 + 1, "4 photos, 1 collage sheet, 1 zip");
}

#[test]
fn a_failing_item_is_reported_and_retried_by_the_next_export() {
    let mut w = World::new(&["Ana"]);
    w.photos_for(0, 3);
    let victim = w.library.join("p0").join("img_01.jpg");
    let saved = fs::read(&victim).unwrap();
    fs::remove_file(&victim).unwrap();

    let sink = Recorder::default();
    let first = Exporter::run(w.store(), &w.out, &folders(), &RunControl::new(), &sink).unwrap();
    assert_eq!((first.counts.done, first.counts.failed), (2, 1));
    let events = sink.events.lock().unwrap();
    let failure = events
        .iter()
        .find_map(|e| match e {
            ExportEvent::ItemFailed {
                reason,
                person_name,
                ..
            } => Some((reason.clone(), person_name.clone())),
            _ => None,
        })
        .expect("a failure event");
    assert!(failure.0.contains("img_01.jpg"), "{}", failure.0);
    assert_eq!(failure.1, "Ana");
    drop(events);

    fs::write(&victim, saved).unwrap();
    let second = w.export(&folders());
    assert!(second.finished);
    assert_eq!((second.counts.done, second.counts.failed), (3, 0));
    assert_eq!(tree(&w.out).len(), 3);
}

#[test]
fn re_exporting_after_new_decisions_is_incremental_and_never_deletes() {
    let mut w = World::new(&["Ana", "Luis"]);
    w.photos_for(0, 3);
    let (_, spare) = w.photo("spare.jpg", &jpeg(900), 1);
    w.auto(spare[0], 1);
    let first = w.export(&all_outputs());
    assert!(first.finished);
    let before = tree(&w.out);

    // Nothing changed: a new run, everything already done, nothing rewritten.
    let prepared = Exporter::prepare(w.store(), &w.out, &all_outputs()).unwrap();
    assert!(!prepared.resumed);
    assert_ne!(prepared.run.id, first.run);
    let counts = w.store().export_counts(prepared.run.id).unwrap();
    assert_eq!(
        (counts.pending, counts.done),
        (0, before.len()),
        "{counts:?}"
    );

    // New decisions: Ana gains a photo, Luis loses his (rejected).
    let (_, f) = w.photo("late.jpg", &jpeg(901), 1);
    w.auto(f[0], 0);
    w.reject(spare[0]);
    let third = w.export(&all_outputs());
    assert!(third.finished);
    let after = tree(&w.out);
    assert!(after.contains_key("Ana/late.jpg"));
    assert!(
        after.contains_key("Luis/spare.jpg"),
        "export never deletes what an earlier run wrote"
    );
    // Only Ana's photo set changed, so only her collage and zip were redone
    // and the unchanged files kept their bytes.
    for (name, bytes) in &before {
        if !name.starts_with("Collages/Ana") && !name.starts_with("Zips/Ana") {
            assert_eq!(&after[name], bytes, "{name}");
        }
    }
    assert_ne!(after["Zips/Ana.zip"], before["Zips/Ana.zip"]);
    let entries = zip_entries(&w.out.join("Zips").join("Ana.zip"));
    assert_eq!(entries.len(), 4);
}

#[test]
fn changing_the_options_starts_a_new_run_that_supersedes_the_unfinished_one() {
    let mut w = World::new(&["Ana"]);
    w.photos_for(0, 6);
    let control = RunControl::new();
    let sink = Recorder {
        stop_after: Some((2, control.clone())),
        ..Recorder::default()
    };
    let first = Exporter::run(w.store(), &w.out, &folders(), &control, &sink).unwrap();
    assert!(first.stopped);

    let second = w.export(&all_outputs());
    assert!(!second.resumed);
    assert_ne!(second.run, first.run);
    // The old run is closed: resuming with the old options plans fresh.
    let again = Exporter::prepare(w.store(), &w.out, &folders()).unwrap();
    assert!(!again.resumed);
}

#[test]
fn a_person_filter_exports_only_that_person_and_unknown_names_fail() {
    let mut w = World::new(&["Ana", "Luis"]);
    w.photos_for(0, 2);
    w.photos_for(1, 2);
    let only = ExportOptions {
        person: Some("  luis ".into()),
        ..folders()
    };
    w.export(&only);
    let t = tree(&w.out);
    assert_eq!(names(&t), ["Luis/img_00.jpg", "Luis/img_01.jpg"]);

    let nobody = ExportOptions {
        person: Some("Nadie".into()),
        ..folders()
    };
    let err = Exporter::prepare(w.store(), &w.out, &nobody).unwrap_err();
    assert!(err.to_string().contains("Nadie"), "{err}");
}

#[test]
fn a_person_without_photos_gets_nothing_and_an_empty_project_finishes_cleanly() {
    let w = World::new(&["Ana"]);
    let outcome = w.export(&all_outputs());
    assert!(outcome.finished);
    assert_eq!(outcome.counts.total(), 0);
    assert!(tree(&w.out).is_empty());
}

#[test]
fn events_report_the_plan_progress_and_the_end() {
    let mut w = World::new(&["Ana"]);
    w.photos_for(0, 3);
    let sink = Recorder::default();
    Exporter::run(w.store(), &w.out, &folders(), &RunControl::new(), &sink).unwrap();
    let events = sink.events.lock().unwrap();
    assert!(matches!(
        events.first(),
        Some(ExportEvent::Planned {
            total: 3,
            done: 0,
            resumed: false,
            ..
        })
    ));
    let dones: Vec<usize> = events
        .iter()
        .filter_map(|e| match e {
            ExportEvent::ItemDone {
                done,
                total: 3,
                person_name,
                kind: ExportKind::File,
                ..
            } => {
                assert_eq!(person_name, "Ana");
                Some(*done)
            }
            _ => None,
        })
        .collect();
    assert_eq!(dones, [1, 2, 3]);
    assert!(matches!(
        events.last(),
        Some(ExportEvent::Finished { stopped: false, counts, .. }) if counts.done == 3
    ));
}

#[test]
fn a_root_moved_between_crash_and_resume_is_followed() {
    let mut w = World::new(&["Ana"]);
    w.photos_for(0, 3);
    let prepared = Exporter::prepare(w.store(), &w.out, &folders()).unwrap();
    assert_eq!(prepared.run.finished_at, None);
    let moved = w._dir.path().join("library_moved");
    fs::rename(&w.library, &moved).unwrap();
    w.store().remap_root(w.root, &moved).unwrap();
    let outcome = Exporter::execute(
        w.store(),
        &w.out,
        &prepared,
        &RunControl::new(),
        &Recorder::default(),
    )
    .unwrap();
    assert!(outcome.finished);
    assert_eq!(tree(&w.out).len(), 3);
}

// ------------------------------------------------------------ M5: low disk

#[test]
fn a_full_disk_fails_the_export_early_and_the_run_stays_resumable() {
    use lumen_core::testing::FixedDisk;
    use lumen_export::ExportError;

    let mut w = World::new(&["Ana"]);
    w.photos_for(0, 3);
    let prepared = Exporter::prepare(w.store(), &w.out, &all_outputs()).unwrap();

    let err = Exporter::execute_guarded(
        w.store(),
        &w.out,
        &prepared,
        &RunControl::new(),
        &Recorder::default(),
        &FixedDisk::with_free(1024 * 1024),
    )
    .unwrap_err();
    match err {
        ExportError::LowDiskSpace(low) => {
            assert_eq!(low.available, 1024 * 1024);
            assert!(low.needed > low.available);
        }
        other => panic!("expected LowDiskSpace, got {other:?}"),
    }
    assert!(tree(&w.out).is_empty(), "nothing was written");
    let counts = w.store().export_counts(prepared.run.id).unwrap();
    assert_eq!(counts.done, 0);
    assert!(counts.pending > 0, "the plan is kept");

    // Space is freed: the same call resumes the same run and finishes.
    let again = Exporter::prepare(w.store(), &w.out, &all_outputs()).unwrap();
    assert!(again.resumed);
    assert_eq!(again.run.id, prepared.run.id);
    let outcome = Exporter::execute_guarded(
        w.store(),
        &w.out,
        &again,
        &RunControl::new(),
        &Recorder::default(),
        &FixedDisk::with_free(u64::MAX),
    )
    .unwrap();
    assert!(outcome.finished);
    assert_eq!(outcome.counts.failed, 0);
}
