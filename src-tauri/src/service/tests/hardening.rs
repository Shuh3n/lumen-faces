//! M5 hardening at the service level: a wedged engine, an unplugged drive, a repaired project,
//! the privacy commands, the support report, a full disk and the window lifecycle.

use std::time::Duration;

use lumen_core::testing::Gate;

use super::events::{BackupWarning, RootUnavailable};
use super::lifecycle::{CloseGate, WindowControls, bring_to_front, drain_then};
use super::*;

fn stuck_harness(photos: u64, timeout_ms: u64) -> (Harness, Arc<Gate>) {
    let gate = Gate::new();
    let engines = TestEngines::default();
    *engines.hang_first.lock().expect("hang") = Some(Arc::clone(&gate));
    let h = harness(
        engines,
        Settings {
            photo_timeout: Some(Duration::from_millis(timeout_ms)),
            ..fast_settings()
        },
    );
    h.ready(photos);
    (h, gate)
}

fn fallbacks(h: &Harness) -> Vec<String> {
    h.sink
        .events()
        .into_iter()
        .filter_map(|e| match e {
            AppEvent::EngineFallback(f) => Some(f.reason),
            _ => None,
        })
        .collect()
}

// -------------------------------------------------------------------- watchdog

#[test]
fn a_wedged_engine_is_abandoned_and_the_run_finishes_on_a_new_one() {
    let (h, gate) = stuck_harness(8, 100);
    h.sink.clear();
    h.service.start_processing(None).expect("start");
    let finished = h.wait_process_finished();

    // Every photo is done, including the one the first engine never answered for.
    assert_eq!((finished.counts.done, finished.counts.pending), (8, 0));
    assert_eq!(finished.counts.failed, 0);
    assert_eq!(h.engines.built.load(Ordering::SeqCst), 2, "a fresh engine");
    assert_eq!(fallbacks(&h), ["stuck"], "the window is told, once");
    assert_eq!(h.service.run_state(), RunStateDto::Idle);
    assert_eq!(
        h.awake.active.load(Ordering::SeqCst),
        0,
        "no stay-awake left"
    );

    // The abandoned call comes back later (or never): nothing breaks either way.
    gate.open();
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(h.done(), 8);
}

#[test]
fn progress_after_a_wedged_engine_counts_on_instead_of_starting_over() {
    let (h, gate) = stuck_harness(8, 100);
    h.sink.clear();
    h.service.start_processing(None).expect("start");
    h.wait_process_finished();
    let progress = h.sink.progress();
    let last = progress.last().expect("progress");
    assert_eq!(last.processed, last.total, "the bar ends full");
    assert!(
        progress.windows(2).all(|w| w[0].total <= w[1].total + 1),
        "the total does not jump back"
    );
    gate.open();
}

#[test]
fn the_engine_status_shows_the_processor_after_a_wedged_engine() {
    let (h, gate) = stuck_harness(40, 100);
    h.service.start_processing(None).expect("start");
    wait_until("the fallback", || {
        h.service
            .engine_status()
            .is_some_and(|e| e.fallback_reason.as_deref() == Some("stuck"))
    });
    assert_eq!(h.service.engine_status().expect("engine").target, "cpu");
    h.wait_process_finished();
    gate.open();
}

#[test]
fn closing_while_the_engine_is_wedged_does_not_hang() {
    // The watchdog is far away (10 s): the first photo is simply stuck.
    let gate = Gate::new();
    let engines = TestEngines::default();
    *engines.hang_first.lock().expect("hang") = Some(Arc::clone(&gate));
    let h = harness(
        engines,
        Settings {
            photo_timeout: Some(Duration::from_secs(10)),
            shutdown_grace: Duration::from_millis(300),
            ..fast_settings()
        },
    );
    h.ready(6);
    h.service.start_processing(None).expect("start");
    wait_until("running", || h.service.run_state() == RunStateDto::Running);
    std::thread::sleep(Duration::from_millis(150));

    let started = Instant::now();
    h.service.shutdown();
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "shutdown waits a bounded time"
    );
    assert_eq!(h.service.project_summary().unwrap_err().code, "no_project");

    gate.open();
    h.wait_slot();
}

#[test]
fn closing_the_project_frees_its_lock_even_if_an_abandoned_engine_thread_still_lives() {
    let (h, gate) = stuck_harness(8, 100);
    h.service.start_processing(None).expect("start");
    h.wait_process_finished();
    // The first engine thread is still blocked in its call and holds a handle on the project.
    h.service.close_project().expect("close");
    let reopened = h
        .service
        .open_project(&h.project_dir("camp"))
        .expect("the lock does not depend on the abandoned thread");
    assert_eq!(reopened.counts.done, 8);
    // The abandoned call returns late: it must not write into the reopened project.
    gate.open();
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(h.done(), 8);
}

#[test]
fn a_run_that_is_stopped_while_the_engine_is_wedged_ends_without_a_new_engine() {
    let (h, gate) = stuck_harness(30, 100);
    h.service.start_processing(None).expect("start");
    wait_until("running", || h.service.run_state() == RunStateDto::Running);
    h.service.stop_processing().expect("stop");
    let finished = h.wait_process_finished();
    assert!(finished.stopped_early || finished.counts.pending == 0);
    assert_eq!(
        h.engines.built.load(Ordering::SeqCst),
        1,
        "no second engine"
    );
    gate.open();
}

// ---------------------------------------------------------------- drive unplugged

fn usb_with_photos(h: &Harness, count: u64) -> PathBuf {
    let usb = h.tmp.path().join("usb");
    write_photos(&usb, count, 500);
    h.service.add_root(&usb).expect("usb");
    h.scan_and_wait();
    usb
}

#[test]
fn photos_on_an_unplugged_drive_wait_and_the_summary_says_for_which() {
    let h = plain();
    h.ready(3);
    let usb = usb_with_photos(&h, 2);
    std::fs::remove_dir_all(&usb).expect("unplug");
    h.sink.clear();
    h.service.start_processing(None).expect("start");
    let finished = h.wait_process_finished();

    assert_eq!((finished.counts.done, finished.counts.pending), (3, 2));
    assert_eq!(finished.counts.failed + finished.counts.missing, 0);
    assert_eq!(finished.waiting.len(), 1);
    assert_eq!(
        (
            finished.waiting[0].label.as_str(),
            finished.waiting[0].photos
        ),
        ("usb", 2)
    );
    let notices: Vec<RootUnavailable> = h
        .sink
        .events()
        .into_iter()
        .filter_map(|e| match e {
            AppEvent::RootUnavailable(r) => Some(r),
            _ => None,
        })
        .collect();
    assert_eq!(notices.len(), 1, "once per folder, not once per photo");
    assert_eq!(notices[0].label, "usb");
    assert_eq!(notices[0].root_id, finished.waiting[0].root_id);
}

#[test]
fn photos_that_waited_for_a_drive_are_processed_once_it_is_back_elsewhere() {
    let h = plain();
    h.ready(3);
    let usb = usb_with_photos(&h, 2);
    std::fs::remove_dir_all(&usb).expect("unplug");
    h.service.start_processing(None).expect("start");
    let first = h.wait_process_finished();
    let root = first.waiting[0].root_id;

    // The drive comes back with another letter: the same photos, in a new place.
    let back = h.tmp.path().join("usb-back");
    write_photos(&back, 2, 500);
    h.service.remap_root(root, &back).expect("remap");
    h.sink.clear();
    h.service.start_processing(None).expect("again");
    let second = h.wait_process_finished();
    assert_eq!((second.counts.done, second.counts.pending), (5, 0));
    assert!(second.waiting.is_empty());
}

#[test]
fn photos_left_over_because_the_person_stopped_are_not_waiting_for_a_drive() {
    let h = slow(10);
    h.ready(60);
    h.service.start_processing(None).expect("start");
    wait_until("a few photos", || h.done() >= 3);
    h.service.stop_processing().expect("stop");
    let finished = h.wait_process_finished();
    assert!(finished.stopped_early);
    assert!(finished.waiting.is_empty());
}

#[test]
fn the_scan_counts_copies_once_and_photos_that_left_their_folder() {
    let h = plain();
    h.ready(4);
    h.service.start_processing(None).expect("start");
    h.wait_process_finished();

    // A copy of a photo, under another name; and an original that disappears.
    std::fs::copy(
        h.library().join("img_000.jpg"),
        h.library().join("copy of img_000.jpg"),
    )
    .expect("copy");
    std::fs::remove_file(h.library().join("img_003.jpg")).expect("remove");
    let scan = h.scan_and_wait();
    assert_eq!(scan.duplicates, 1, "{scan:?}");
    assert_eq!(scan.stale, 1, "{scan:?}");
    assert_eq!(scan.missing, 0);
}

// ---------------------------------------------------------------------- recovery

fn damage(dir: &Path) {
    std::fs::write(dir.join("project.db"), vec![0xAB; 8192]).expect("damage");
    let _ = std::fs::remove_file(dir.join("project.db-wal"));
    let _ = std::fs::remove_file(dir.join("project.db-shm"));
}

#[test]
fn a_damaged_project_opens_from_its_backup_and_says_so_until_dismissed() {
    let h = plain();
    let dir = h.project_dir("camp");
    h.service.create_project(&dir).expect("create");
    h.service.close_project().expect("close takes a backup");
    damage(&dir);

    let summary = h.service.open_project(&dir).expect("repaired on open");
    let notice = summary.recovery.expect("the person is told");
    assert!(notice.restored_at.is_some_and(|at| at > 1_600_000_000));
    assert_eq!(
        h.service.project_summary().expect("summary").recovery,
        Some(notice),
        "still there after a reload of the window"
    );

    h.service.dismiss_recovery_notice();
    assert_eq!(h.service.project_summary().expect("summary").recovery, None);
}

#[test]
fn a_healthy_project_has_nothing_to_report_and_a_dismissed_notice_does_not_come_back() {
    let h = plain();
    let dir = h.project_dir("camp");
    assert_eq!(
        h.service.create_project(&dir).expect("create").recovery,
        None
    );
    h.service.close_project().expect("close");
    damage(&dir);
    h.service.open_project(&dir).expect("repaired");
    h.service.dismiss_recovery_notice();
    h.service.close_project().expect("close");
    assert_eq!(h.service.open_project(&dir).expect("open").recovery, None);
}

// ------------------------------------------------------------------------ privacy

#[test]
fn deleting_the_face_data_keeps_photos_and_names_and_says_what_went() {
    let h = plain();
    h.reviewable(40);
    let people_before = h.service.people_list().expect("people");
    let counts_before = h.service.project_summary().expect("summary").counts;
    let a_face = h.service.review_queue(false, 0, 1).expect("queue").items[0].face_id;
    h.service
        .thumbnail(crate::service::thumbs::ThumbKind::Face(a_face))
        .expect("a face picture exists");

    let purged = h.service.purge_biometrics().expect("purge");
    assert!(
        purged.faces > 0 && purged.reference_photos > 0,
        "{purged:?}"
    );
    assert!(purged.thumbnails_removed > 0);
    assert!(purged.fresh_backup);

    let summary = h.service.project_summary().expect("summary");
    assert_eq!(summary.counts, counts_before, "the photo list stays");
    assert_eq!(summary.decisions.auto + summary.decisions.review, 0);
    assert_eq!(
        h.service.people_list().expect("people").len(),
        people_before.len()
    );
    assert_eq!(h.service.people_list().expect("people")[0].photo_count, 0);
    assert!(
        h.service
            .thumbnail(crate::service::thumbs::ThumbKind::Face(a_face))
            .is_err(),
        "the face pictures are gone"
    );
    assert!(h.backups("camp") <= 1, "old backups held the same data");
    assert_eq!(h.service.current_job(), None, "the slot is free again");
}

#[test]
fn deleting_the_face_data_refuses_while_something_runs_or_without_a_project() {
    let h = slow(10);
    assert_eq!(h.service.purge_biometrics().unwrap_err().code, "no_project");
    h.ready(80);
    h.service.start_processing(None).expect("start");
    assert_eq!(h.service.purge_biometrics().unwrap_err().code, "busy");
    h.service.stop_processing().expect("stop");
    h.wait_process_finished();
    h.service.purge_biometrics().expect("now it works");
}

#[test]
fn removing_a_person_sorts_their_faces_again_and_keeps_everyone_else() {
    let h = plain();
    h.reviewable(40);
    let ana = h.service.people_list().expect("people")[0].id;
    let review_before = h.service.project_summary().expect("s").decisions.review;
    assert!(review_before > 0);

    let removed = h.service.delete_person(ana).expect("delete");
    assert!(removed.reference_photos > 0);
    assert!(removed.faces_released > 0);
    assert_eq!(
        removed.matching.auto + removed.matching.review,
        0,
        "nobody is left to be suggested"
    );
    assert!(removed.matching.unknown > 0);
    assert!(h.service.people_list().expect("people").is_empty());
    assert_eq!(h.service.current_job(), None);
}

#[test]
fn removing_a_person_who_is_not_there_or_while_busy_is_refused_plainly() {
    let h = slow(10);
    assert_eq!(h.service.delete_person(1).unwrap_err().code, "no_project");
    h.ready(60);
    assert_eq!(
        h.service.delete_person(999).unwrap_err().code,
        "person_not_found"
    );
    h.service.start_processing(None).expect("start");
    assert_eq!(h.service.delete_person(1).unwrap_err().code, "busy");
    h.service.stop_processing().expect("stop");
    h.wait_process_finished();
}

// --------------------------------------------------------------------- diagnostics

fn zip_text(path: &Path) -> String {
    let bytes = std::fs::read(path).expect("report");
    assert_eq!(&bytes[..2], b"PK", "a zip file");
    // The entry is stored uncompressed: its text is readable as is.
    String::from_utf8_lossy(&bytes).into_owned()
}

#[test]
fn the_support_report_is_a_zip_without_names_or_paths() {
    let h = plain();
    h.processed(10);
    let out = h.tmp.path().join("informe.zip");
    h.service.save_diagnostics(&out).expect("save");

    let text = zip_text(&out);
    assert!(text.contains("diagnostics.txt"));
    assert!(text.contains("1.2.3"), "the app version");
    assert!(text.contains("testos x64"));
    for secret in ["Ana", "Perez", "library", "camp.lumen"] {
        assert!(!text.contains(secret), "leaks {secret:?}");
    }
    assert!(
        !text.contains(&h.tmp.path().display().to_string()),
        "no absolute path"
    );
}

#[test]
fn the_support_report_needs_a_project_and_a_zip_name_and_leaves_no_half_file() {
    let h = plain();
    let out = h.tmp.path().join("informe.zip");
    assert_eq!(
        h.service.save_diagnostics(&out).unwrap_err().code,
        "no_project"
    );
    h.ready(2);
    assert!(
        h.service
            .save_diagnostics(&h.tmp.path().join("informe.txt"))
            .is_err()
    );
    let missing_folder = h.tmp.path().join("nope").join("informe.zip");
    assert_eq!(
        h.service
            .save_diagnostics(&missing_folder)
            .unwrap_err()
            .code,
        "files"
    );
    assert!(!missing_folder.exists());
    h.service.save_diagnostics(&out).expect("save");
    let leftovers = std::fs::read_dir(h.tmp.path())
        .expect("dir")
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
        .count();
    assert_eq!(leftovers, 0);
}

// -------------------------------------------------------------------------- disk

#[test]
fn a_full_disk_skips_the_timer_backup_warns_once_and_processing_goes_on() {
    let h = harness(
        TestEngines {
            delay: Duration::from_millis(5),
            ..TestEngines::default()
        },
        Settings {
            backup_interval: Duration::from_millis(30),
            ..fast_settings()
        },
    );
    h.ready(120);
    *h.disk.0.lock().expect("disk") = Some(0);
    h.sink.clear();
    h.service.start_processing(None).expect("start");
    let finished = h.wait_process_finished();

    assert_eq!(finished.counts.done, 120, "the work was not interrupted");
    let warnings: Vec<BackupWarning> = h
        .sink
        .events()
        .into_iter()
        .filter_map(|e| match e {
            AppEvent::BackupWarning(w) => Some(w),
            _ => None,
        })
        .collect();
    assert_eq!(warnings.len(), 1, "one warning, however many tries");
    assert_eq!(warnings[0].code, "no_space");
}

#[test]
fn a_full_disk_is_the_plain_no_space_error_everywhere() {
    use lumen_core::ports::StoreError;
    let from_store = AppError::from(StoreError::LowDiskSpace(lumen_core::disk::DiskSpaceError {
        needed: 10,
        available: 1,
    }));
    assert_eq!(from_store.code, "no_space");
    assert_eq!(from_store, AppError::no_space());
    assert!(AppError::no_space().message.contains("free"));
}

#[test]
fn closing_with_a_full_disk_still_closes() {
    let h = plain();
    h.ready(3);
    *h.disk.0.lock().expect("disk") = Some(0);
    h.service
        .close_project()
        .expect("close does not fail on a skipped backup");
    assert_eq!(h.service.project_summary().unwrap_err().code, "no_project");
}

// --------------------------------------------------------------------- model change

#[test]
fn a_project_from_another_recognition_model_is_refused_with_a_plain_sentence() {
    let h = plain();
    h.ready(4);
    h.service.start_processing(None).expect("start");
    h.wait_process_finished();
    *h.engines.model_id_override.lock().expect("model") = Some("other-model".to_owned());

    // Processing more photos with it.
    write_photos(&h.library(), 6, 0);
    write_photos(&h.library().join("more"), 3, 900);
    h.scan_and_wait();
    h.sink.clear();
    h.service.start_processing(None).expect("accepted");
    let error = h.sink.job_error().error;
    assert_eq!(error.code, "model_mismatch");
    assert!(
        error.message.contains("different version"),
        "{}",
        error.message
    );
    h.wait_slot();

    // And adding people with it.
    let enrollment = h.tmp.path().join("enrollment");
    write_enrollment(&enrollment);
    h.sink.clear();
    h.service.enroll_folder(&enrollment).expect("accepted");
    assert_eq!(h.sink.job_error().error.code, "model_mismatch");
}

// ------------------------------------------------------------------------ lifecycle

#[derive(Default)]
struct FakeWindow(Mutex<Vec<&'static str>>);

impl WindowControls for FakeWindow {
    fn unminimize(&self) {
        self.0.lock().expect("w").push("unminimize");
    }

    fn show(&self) {
        self.0.lock().expect("w").push("show");
    }

    fn focus(&self) {
        self.0.lock().expect("w").push("focus");
    }
}

#[test]
fn a_second_launch_brings_the_running_window_to_the_front() {
    let window = FakeWindow::default();
    bring_to_front(&window);
    assert_eq!(
        *window.0.lock().expect("w"),
        ["unminimize", "show", "focus"]
    );
}

#[test]
fn only_the_first_close_request_starts_the_drain() {
    let gate = CloseGate::default();
    assert!(gate.begin());
    assert!(
        !gate.begin(),
        "a second click does not start a second drain"
    );
    assert!(!gate.begin());
}

#[test]
fn closing_the_window_while_processing_drains_backs_up_then_exits_once() {
    let h = slow(10);
    h.ready(150);
    h.service.start_processing(None).expect("start");
    wait_until("a few photos", || h.done() >= 3);

    let exits = AtomicUsize::new(0);
    drain_then(&h.service, || {
        // By the time the app exits, the run has drained and the project is let go.
        assert_eq!(h.service.current_job(), None);
        exits.fetch_add(1, Ordering::SeqCst);
    });
    assert_eq!(exits.load(Ordering::SeqCst), 1);
    assert!(h.backups("camp") >= 1);
    let reopened = h
        .service
        .open_project(&h.project_dir("camp"))
        .expect("the lock was released");
    assert_eq!(reopened.counts.processing, 0);
}

#[test]
fn a_project_cannot_be_opened_twice_by_two_services_the_second_is_told_it_is_in_use() {
    let first = plain();
    first.ready(2);
    let other = plain();
    let error = other
        .service
        .open_project(&first.project_dir("camp"))
        .unwrap_err();
    assert_eq!(error.code, "project_locked");
}
