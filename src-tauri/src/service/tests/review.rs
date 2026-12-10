//! Review, people gallery, calibration, thumbnails and re-enrolling. Same harness as the
//! other service tests: a recording sink and the deterministic fake engine.
//!
//! The fake engine gives every random photo a few faces. With the strictness opened wide
//! (nothing is ever "sure", everything is worth asking about) each of them lands in the
//! review queue with the one enrolled person as the suggestion.

use lumen_core::face::FaceQuality;
use lumen_core::matching::MatchPolicy;
use lumen_core::review::ReviewStore;
use lumen_core::testing::deterministic::faces_for;
use lumen_core::thresholds::provisional_policy;
use lumen_engine::FastPhotoDecoder;

use super::*;
use crate::service::thumbs::ThumbKind;
use crate::service::types::{FaceDecision, ReviewItemDto, ReviewPageDto};

// ------------------------------------------------------------------ helpers

fn has_one_good_face(seed: u64) -> bool {
    let decoded = FastPhotoDecoder::new(|_| None)
        .decode_bytes(&jpeg(seed), "jpg")
        .expect("decode");
    let faces = faces_for(&decoded);
    faces.len() == 1 && faces[0].quality == FaceQuality::Good
}

/// Seeds of photos the fake engine reads as "exactly one good face" (enrollable).
fn enrollable_seeds(count: usize, from: u64) -> Vec<u64> {
    (from..)
        .filter(|seed| has_one_good_face(*seed))
        .take(count)
        .collect()
}

fn write_ana(dir: &Path, seeds: &[u64]) -> PathBuf {
    let folder = dir.join("001_Ana_Perez");
    fs::create_dir_all(&folder).expect("mkdir");
    for (i, seed) in seeds.iter().enumerate() {
        fs::write(folder.join(format!("a{i}.jpg")), jpeg(*seed)).expect("write");
    }
    dir.to_owned()
}

fn open_policy() -> MatchPolicy {
    MatchPolicy::new(1.5, -1.0, 0.0).expect("valid policy")
}

impl Harness {
    pub(super) fn store_do<T>(&self, f: impl FnOnce(&lumen_store::SqliteStore) -> T) -> T {
        let project = self.service.project().expect("project");
        f(project.store())
    }

    /// Ana enrolled, `photos` library photos processed. Not matched yet.
    pub(super) fn processed(&self, photos: u64) -> PathBuf {
        let enrollment = write_ana(
            &self.tmp.path().join("enrollment"),
            &enrollable_seeds(3, 7000),
        );
        self.ready(photos);
        self.sink.clear();
        self.service.enroll_folder(&enrollment).expect("enroll");
        self.sink.enroll_finished();
        self.wait_slot();
        self.sink.clear();
        self.service.start_processing(None).expect("process");
        self.wait_process_finished();
        enrollment
    }

    /// Everything is "not sure", with Ana as the suggestion.
    pub(super) fn reviewable(&self, photos: u64) {
        self.processed(photos);
        self.store_do(|s| s.set_thresholds(&open_policy()))
            .expect("thresholds");
        self.service.run_match().expect("match");
    }

    pub(super) fn queue(&self, offset: usize, limit: usize) -> ReviewPageDto {
        self.service
            .review_queue(false, offset, limit)
            .expect("queue")
    }

    pub(super) fn ana(&self) -> i64 {
        self.service.people_list().expect("people")[0].id
    }

    pub(super) fn confirm(&self, item: &ReviewItemDto) -> usize {
        let ana = self.ana();
        self.service
            .decide_face(item.face_id, FaceDecision::Confirm { person_id: ana })
            .expect("confirm")
    }
}

fn decode_jpeg(bytes: &[u8]) -> image::RgbImage {
    image::load_from_memory_with_format(bytes, image::ImageFormat::Jpeg)
        .expect("a JPEG")
        .into_rgb8()
}

// ------------------------------------------------------------------- policy

#[test]
fn matching_follows_the_projects_own_strictness() {
    let h = plain();
    h.processed(60);
    let defaults = h.service.run_match().expect("match with defaults");
    assert!(defaults.unknown > 0, "random faces are mostly strangers");

    h.store_do(|s| s.set_thresholds(&open_policy()))
        .expect("set");
    let opened = h.service.run_match().expect("match with the project's own");
    assert_eq!((opened.auto, opened.unknown), (0, 0));
    assert!(opened.review > 0);
}

// ------------------------------------------------------------------- review

#[test]
fn the_queue_lists_doubtful_faces_with_their_suggested_person() {
    let h = plain();
    h.reviewable(60);
    let total = h
        .service
        .project_summary()
        .expect("summary")
        .decisions
        .review;

    let page = h.queue(0, 10);
    assert_eq!(page.total, total);
    assert_eq!(page.items.len(), 10.min(total));
    assert_eq!(page.undo_depth, 0);
    for item in &page.items {
        assert!(!item.unknown);
        assert_eq!(item.candidates.len(), 1);
        assert_eq!(item.candidates[0].name, "Ana Perez");
    }

    let next = h.queue(10, 5);
    assert_eq!(next.total, total);
    assert!(
        next.items
            .iter()
            .all(|n| page.items.iter().all(|p| p.face_id != n.face_id))
    );
    assert!(h.queue(0, 0).items.is_empty());
}

#[test]
fn strangers_are_in_the_queue_only_when_asked_for() {
    let h = plain();
    h.processed(60);
    let summary = h.service.run_match().expect("match");
    assert!(summary.unknown > 0);
    let only_doubtful = h.service.review_queue(false, 0, 1).expect("queue");
    let with_strangers = h.service.review_queue(true, 0, 1).expect("queue");
    assert_eq!(only_doubtful.total, summary.review);
    assert_eq!(with_strangers.total, summary.review + summary.unknown);
}

#[test]
fn confirming_a_face_takes_it_out_of_the_queue_and_undo_brings_it_back() {
    let h = plain();
    h.reviewable(60);
    let before = h.queue(0, 1);
    let first = before.items[0].clone();

    assert_eq!(h.confirm(&first), 1, "one answer can be undone");
    let after = h.queue(0, 500);
    assert_eq!(after.total, before.total - 1);
    assert!(after.items.iter().all(|i| i.face_id != first.face_id));
    assert_eq!(after.undo_depth, 1);
    let decisions = h.service.project_summary().expect("summary").decisions;
    assert_eq!(decisions.manual, 1);

    let undone = h.service.undo_decisions(1).expect("undo");
    assert_eq!(undone.faces, [first.face_id]);
    assert_eq!(undone.undo_depth, 0);
    let restored = h.queue(0, 500);
    assert_eq!(restored.total, before.total);
    assert!(restored.items.iter().any(|i| i.face_id == first.face_id));

    // Nothing left to undo is not an error.
    assert!(h.service.undo_decisions(1).expect("undo").faces.is_empty());
}

#[test]
fn rejecting_and_skipping_are_answers_too_and_skipped_faces_wait_at_the_end() {
    let h = plain();
    h.reviewable(60);
    let page = h.queue(0, 500);
    let (first, second) = (page.items[0].clone(), page.items[1].clone());

    assert_eq!(
        h.service
            .decide_face(first.face_id, FaceDecision::Skip)
            .expect("skip"),
        1
    );
    let after_skip = h.queue(0, 500);
    assert_eq!(after_skip.total, page.total, "skipping does not answer");
    assert_eq!(after_skip.items[0].face_id, second.face_id);
    assert_eq!(
        after_skip.items.last().expect("last").face_id,
        first.face_id
    );

    assert_eq!(
        h.service
            .decide_face(second.face_id, FaceDecision::Reject)
            .expect("reject"),
        2
    );
    let decisions = h.service.project_summary().expect("summary").decisions;
    assert_eq!(decisions.rejected, 1);
    assert_eq!(h.queue(0, 1).total, page.total - 1);

    assert_eq!(h.service.undo_decisions(2).expect("undo").faces.len(), 2);
    assert_eq!(h.queue(0, 1).total, page.total);
}

#[test]
fn answers_about_unknown_faces_or_people_fail_with_a_plain_error() {
    let h = plain();
    h.reviewable(20);
    let item = &h.queue(0, 1).items[0];
    let error = h
        .service
        .decide_face(item.face_id, FaceDecision::Confirm { person_id: 987_654 })
        .unwrap_err();
    assert_eq!(error.code, "database");
    let error = h
        .service
        .decide_face(987_654, FaceDecision::Reject)
        .unwrap_err();
    assert_eq!(error.code, "database");
}

#[test]
fn every_review_command_says_when_no_project_is_open() {
    let h = plain();
    let codes = [
        h.service.review_queue(false, 0, 1).unwrap_err().code,
        h.service
            .decide_face(1, FaceDecision::Skip)
            .unwrap_err()
            .code,
        h.service.undo_decisions(1).unwrap_err().code,
        h.service.people_list().unwrap_err().code,
        h.service.person_gallery(1, 0, 1).unwrap_err().code,
        h.service.calibration_suggestion().unwrap_err().code,
        h.service.apply_calibration().unwrap_err().code,
        h.service.reset_calibration().unwrap_err().code,
    ];
    assert!(codes.iter().all(|c| c == "no_project"), "{codes:?}");
}

// ------------------------------------------------------------------- people

#[test]
fn people_show_their_photo_count_and_a_face_to_picture_them() {
    let h = plain();
    h.reviewable(60);
    let people = h.service.people_list().expect("people");
    assert_eq!(people.len(), 1);
    assert_eq!(people[0].name, "Ana Perez");
    assert_eq!(
        (people[0].photo_count, people[0].representative_face_id),
        (0, None)
    );

    let items = h.queue(0, 2).items;
    h.confirm(&items[0]);
    h.confirm(&items[1]);
    let people = h.service.people_list().expect("people");
    assert!(people[0].photo_count >= 1);
    let picture = people[0].representative_face_id.expect("a face to show");
    assert!(items.iter().any(|i| i.face_id == picture));
}

#[test]
fn a_gallery_lists_the_persons_photos_and_removing_one_can_be_undone() {
    let h = plain();
    h.reviewable(60);
    let items = h.queue(0, 3).items;
    for item in &items {
        h.confirm(item);
    }
    let ana = h.ana();
    let gallery = h.service.person_gallery(ana, 0, 2).expect("gallery");
    assert_eq!((gallery.total, gallery.items.len()), (3, 2));
    assert!(gallery.items.iter().all(|i| i.confirmed));
    let rest = h.service.person_gallery(ana, 2, 2).expect("gallery");
    assert_eq!(rest.items.len(), 1);

    let wrong = gallery.items[0].face_id;
    h.service
        .decide_face(wrong, FaceDecision::Reject)
        .expect("remove");
    assert_eq!(
        h.service.person_gallery(ana, 0, 10).expect("gallery").total,
        2
    );
    h.service.undo_decisions(1).expect("undo");
    assert_eq!(
        h.service.person_gallery(ana, 0, 10).expect("gallery").total,
        3
    );
}

// -------------------------------------------------------------- calibration

#[test]
fn calibration_waits_for_enough_answers_then_learns_and_can_be_undone() {
    let h = plain();
    h.reviewable(60);
    // `reviewable` opened the strictness wide, which counts as the person's own adjustment.
    let start = h.service.calibration_suggestion().expect("suggestion");
    assert_eq!((start.labels, start.more_needed), (0, 20));
    assert_eq!(start.suggested, None);
    assert!(start.customized);
    assert_eq!((start.current.high, start.current.low), (1.5, -1.0));
    assert_eq!(
        h.service.apply_calibration().unwrap_err().code,
        "not_enough_answers"
    );

    let page = h.queue(0, 20);
    assert_eq!(page.items.len(), 20, "the library yields enough faces");
    for item in &page.items {
        h.confirm(item);
    }
    let ready = h.service.calibration_suggestion().expect("suggestion");
    assert_eq!((ready.labels, ready.more_needed), (20, 0));
    let suggested = ready.suggested.expect("a suggestion");

    h.service.apply_calibration().expect("apply");
    let applied = h.service.calibration_suggestion().expect("suggestion");
    assert!(applied.customized);
    assert_eq!(applied.current, suggested);
    assert_eq!(h.service.current_job(), None);

    h.service.reset_calibration().expect("reset");
    let reset = h.service.calibration_suggestion().expect("suggestion");
    assert!(!reset.customized);
    let standard = provisional_policy(Some("deterministic-v1"));
    assert_eq!(
        (reset.current.high, reset.current.low),
        (standard.t_high, standard.t_low)
    );
}

#[test]
fn calibration_is_refused_while_another_job_runs() {
    let h = slow(10);
    h.ready(150);
    h.service.start_processing(None).expect("start");
    assert_eq!(h.service.apply_calibration().unwrap_err().code, "busy");
    assert_eq!(h.service.reset_calibration().unwrap_err().code, "busy");
    h.service.stop_processing().expect("stop");
    h.wait_process_finished();
}

// --------------------------------------------------------------- thumbnails

#[test]
fn a_face_and_its_photo_each_get_a_jpeg_thumbnail() {
    let h = plain();
    h.reviewable(60);
    let item = h.queue(0, 1).items[0].clone();

    let face = h
        .service
        .thumbnail(ThumbKind::Face(item.face_id))
        .expect("face");
    let decoded = decode_jpeg(&face);
    assert_eq!(decoded.width(), decoded.height(), "a square crop");
    assert!(decoded.width() >= 160);

    let photo = h
        .service
        .thumbnail(ThumbKind::Photo(item.photo_id))
        .expect("photo");
    let decoded = decode_jpeg(&photo);
    assert!(decoded.width().max(decoded.height()) <= 320);

    assert!(
        h.project_dir("camp").join("cache").join("thumbs").is_dir(),
        "thumbnails are cached inside the project"
    );
}

#[test]
fn a_face_nobody_listed_still_gets_its_thumbnail_straight_from_the_store() {
    let h = plain();
    h.reviewable(60);
    // No review page, gallery or people list was asked for: nothing was "remembered".
    let face = h.store_do(|store| {
        (1..=60)
            .find_map(|photo| {
                store
                    .faces_of_photo(lumen_core::ids::PhotoId(photo))
                    .expect("faces")
                    .first()
                    .map(|f| f.id.0)
            })
            .expect("some photo has a face")
    });
    let jpeg = h
        .service
        .thumbnail(ThumbKind::Face(face))
        .expect("thumbnail");
    assert_eq!(decode_jpeg(&jpeg).width(), decode_jpeg(&jpeg).height());
}

#[test]
fn unknown_faces_photos_and_closed_projects_are_a_plain_not_found() {
    let h = plain();
    assert!(h.service.thumbnail(ThumbKind::Face(1)).is_err());
    h.reviewable(20);
    assert!(h.service.thumbnail(ThumbKind::Face(987_654)).is_err());
    assert!(h.service.thumbnail(ThumbKind::Photo(987_654)).is_err());
}

#[test]
fn a_photo_that_is_offline_is_not_found_but_a_cached_thumbnail_still_shows() {
    let h = plain();
    h.reviewable(60);
    let items = h.queue(0, 2).items;
    let warm = h
        .service
        .thumbnail(ThumbKind::Face(items[0].face_id))
        .expect("warm");

    fs::remove_dir_all(h.library()).expect("unplug the drive");
    assert_eq!(
        h.service
            .thumbnail(ThumbKind::Face(items[0].face_id))
            .expect("cached"),
        warm
    );
    if items[1].photo_id != items[0].photo_id {
        assert!(
            h.service
                .thumbnail(ThumbKind::Face(items[1].face_id))
                .is_err()
        );
        assert!(
            h.service
                .thumbnail(ThumbKind::Photo(items[1].photo_id))
                .is_err()
        );
    }
}

#[test]
fn the_image_address_is_read_strictly_and_answers_with_a_status() {
    let h = plain();
    h.reviewable(60);
    let item = h.queue(0, 1).items[0].clone();

    let ok = h
        .service
        .serve_thumbnail(&format!("/face/{}", item.face_id));
    assert_eq!((ok.status, ok.content_type), (200, "image/jpeg"));
    assert_eq!(&ok.body[..3], &[0xFF, 0xD8, 0xFF]);
    let encoded = h
        .service
        .serve_thumbnail(&format!("/face%2F{}", item.face_id));
    assert_eq!(encoded.status, 200, "the webview may encode the slash");
    assert_eq!(
        h.service
            .serve_thumbnail(&format!("/photo/{}", item.photo_id))
            .status,
        200
    );

    for bad in [
        "/face/987654",
        "/photo/987654",
        "/nope/1",
        "/face/abc",
        "/face/-1",
        "/face/",
        "/face",
        "/",
        "",
        "/face/1/2",
        "/face/99999999999999999999999",
    ] {
        let response = h.service.serve_thumbnail(bad);
        assert_eq!(response.status, 404, "{bad:?}");
        assert!(response.body.is_empty(), "{bad:?}");
    }
}

// --------------------------------------------------------------- enrolling

#[test]
fn choosing_the_people_folder_again_adds_only_the_new_photos() {
    let h = plain();
    h.service
        .create_project(&h.project_dir("p"))
        .expect("create");
    let seeds = enrollable_seeds(4, 7000);
    let enrollment = write_ana(&h.tmp.path().join("enrollment"), &seeds[..3]);

    h.service.enroll_folder(&enrollment).expect("first");
    let first = h.sink.enroll_finished();
    h.wait_slot();
    assert_eq!(
        (first.people[0].accepted, first.people[0].outcome),
        (3, EnrollOutcome::Enrolled)
    );
    assert_eq!(h.engines.built.load(Ordering::SeqCst), 1);

    // One new photo is dropped into the same folder.
    fs::write(
        enrollment.join("001_Ana_Perez").join("new.jpg"),
        jpeg(seeds[3]),
    )
    .expect("write");
    h.sink.clear();
    h.service.enroll_folder(&enrollment).expect("second");
    let second = h.sink.enroll_finished();
    h.wait_slot();
    assert_eq!(
        (second.people[0].accepted, second.people[0].outcome),
        (1, EnrollOutcome::Enrolled)
    );
    assert_eq!(
        h.service.project_summary().expect("summary").people_count,
        1
    );

    // Nothing new: nothing decoded, nothing analyzed, the models are not even loaded.
    h.sink.clear();
    h.service.enroll_folder(&enrollment).expect("third");
    let third = h.sink.enroll_finished();
    h.wait_slot();
    assert_eq!(
        (third.people[0].accepted, third.people[0].outcome),
        (0, EnrollOutcome::AlreadyEnrolled)
    );
    assert!(third.people[0].feedback.is_empty());
    assert_eq!(h.engines.built.load(Ordering::SeqCst), 2);
    assert_eq!(
        h.service.project_summary().expect("summary").people_count,
        1
    );
}
