//! Service tests: no Tauri, no ONNX. Events are captured by a recording sink and the
//! face engine is the deterministic one from `lumen-core`'s test support.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use image::codecs::jpeg::JpegEncoder;
use image::{ExtendedColorType, ImageEncoder};
use lumen_core::face::AnalyzedFace;
use lumen_core::ports::{DecodedImage, EngineError, FaceEngine};
use lumen_core::testing::deterministic::DeterministicEngine;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};

use super::events::{
    EnrollFinished, EnrollOutcome, PhotoResult, ProcessFinished, ProcessProgress, ScanFinished,
};
use super::*;

mod export;
mod hardening;
mod review;
mod unnamed;
mod update;

// ------------------------------------------------------------------ helpers

/// Remembers which folders the service asked to open.
#[derive(Default)]
struct RecordingOpener {
    opened: Mutex<Vec<PathBuf>>,
}

impl FolderOpener for RecordingOpener {
    fn open(&self, dir: &Path) -> Result<(), AppError> {
        self.opened.lock().expect("opener").push(dir.to_owned());
        Ok(())
    }
}

#[derive(Default)]
struct FakeReleases {
    /// What GitHub answers; `None` is a failed request.
    answer: Mutex<Option<String>>,
    asked: AtomicUsize,
}

impl ReleaseSource for FakeReleases {
    fn latest_release(&self) -> Option<String> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        self.answer.lock().expect("releases").clone()
    }
}

#[derive(Default)]
struct RecordingBrowser {
    opened: Mutex<Vec<String>>,
}

impl UrlOpener for RecordingBrowser {
    fn open(&self, url: &str) -> Result<(), AppError> {
        self.opened.lock().expect("browser").push(url.to_owned());
        Ok(())
    }
}

#[derive(Default)]
struct RecordingSink {
    events: Mutex<Vec<AppEvent>>,
}

impl EventSink for RecordingSink {
    fn emit(&self, event: AppEvent) {
        self.events.lock().expect("sink").push(event);
    }
}

impl RecordingSink {
    fn events(&self) -> Vec<AppEvent> {
        self.events.lock().expect("sink").clone()
    }

    fn clear(&self) {
        self.events.lock().expect("sink").clear();
    }

    /// First recorded event the extractor accepts, waiting up to `WAIT`.
    fn wait<T>(&self, pick: impl Fn(&AppEvent) -> Option<T>) -> Option<T> {
        let deadline = Instant::now() + WAIT;
        loop {
            if let Some(found) = self.events().iter().find_map(&pick) {
                return Some(found);
            }
            if Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn states(&self) -> Vec<RunStateDto> {
        self.events()
            .iter()
            .filter_map(|e| match e {
                AppEvent::ProcessState(s) => Some(s.state),
                _ => None,
            })
            .collect()
    }

    fn progress(&self) -> Vec<ProcessProgress> {
        self.events()
            .into_iter()
            .filter_map(|e| match e {
                AppEvent::ProcessProgress(p) => Some(p),
                _ => None,
            })
            .collect()
    }

    fn job_error(&self) -> events::JobError {
        self.wait(|e| match e {
            AppEvent::JobError(j) => Some(j.clone()),
            _ => None,
        })
        .expect("job-error")
    }

    fn enroll_finished(&self) -> EnrollFinished {
        self.wait(|e| match e {
            AppEvent::EnrollFinished(f) => Some(f.clone()),
            _ => None,
        })
        .expect("enroll-finished")
    }
}

const WAIT: Duration = Duration::from_secs(30);

fn wait_until(what: &str, cond: impl Fn() -> bool) {
    let deadline = Instant::now() + WAIT;
    while !cond() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[derive(Default)]
struct TestEngines {
    delay: Duration,
    fail_with: Mutex<Option<AppError>>,
    panic: bool,
    model_id_override: Mutex<Option<String>>,
    built: AtomicUsize,
    /// The first engine built blocks in its first photo until this gate opens (a wedged
    /// native call). Later engines work.
    hang_first: Mutex<Option<Arc<lumen_core::testing::Gate>>>,
}

/// Blocks in the first photo it sees, like a native call that never returns.
struct HangingEngine(DeterministicEngine, Option<Arc<lumen_core::testing::Gate>>);

impl FaceEngine for HangingEngine {
    fn analyze(&mut self, image: &DecodedImage) -> Result<Vec<AnalyzedFace>, EngineError> {
        if let Some(gate) = self.1.take() {
            gate.wait();
        }
        self.0.analyze(image)
    }

    fn model_id(&self) -> &str {
        self.0.model_id()
    }
}

/// Free space on demand: unlimited until a test sets a number.
#[derive(Default)]
struct TestDisk(Mutex<Option<u64>>);

impl lumen_core::disk::DiskSpace for TestDisk {
    fn available_bytes(&self, _dir: &Path) -> std::io::Result<u64> {
        Ok((*self.0.lock().expect("disk")).unwrap_or(u64::MAX))
    }
}

struct RenamedEngine(DeterministicEngine, String);

impl FaceEngine for RenamedEngine {
    fn analyze(&mut self, image: &DecodedImage) -> Result<Vec<AnalyzedFace>, EngineError> {
        self.0.analyze(image)
    }

    fn model_id(&self) -> &str {
        &self.1
    }
}

impl EngineFactory for TestEngines {
    fn build(&self, _options: &EngineOptions) -> Result<BuiltEngine, AppError> {
        assert!(!self.panic, "engine factory exploded");
        if let Some(error) = self.fail_with.lock().expect("fail").clone() {
            return Err(error);
        }
        self.built.fetch_add(1, Ordering::SeqCst);
        let engine = DeterministicEngine::with_delay(self.delay);
        let hang = self.hang_first.lock().expect("hang").take();
        let engine: Box<dyn FaceEngine> = match self.model_id_override.lock().expect("m").clone() {
            Some(id) => Box::new(RenamedEngine(engine, id)),
            None if hang.is_some() => Box::new(HangingEngine(engine, hang)),
            None => Box::new(engine),
        };
        Ok(BuiltEngine {
            engine,
            target: "test".to_owned(),
            fallback_reason: None,
        })
    }
}

#[derive(Default)]
struct CountingAwake {
    active: Arc<AtomicUsize>,
    holds: AtomicUsize,
}

struct AwakeGuard(Arc<AtomicUsize>);

impl Drop for AwakeGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl KeepAwake for CountingAwake {
    fn hold(&self) -> Box<dyn Send> {
        self.active.fetch_add(1, Ordering::SeqCst);
        self.holds.fetch_add(1, Ordering::SeqCst);
        Box::new(AwakeGuard(Arc::clone(&self.active)))
    }
}

struct Harness {
    tmp: tempfile::TempDir,
    service: AppService,
    sink: Arc<RecordingSink>,
    engines: Arc<TestEngines>,
    awake: Arc<CountingAwake>,
    opener: Arc<RecordingOpener>,
    disk: Arc<TestDisk>,
    releases: Arc<FakeReleases>,
    browser: Arc<RecordingBrowser>,
}

fn harness(engines: TestEngines, settings: Settings) -> Harness {
    let sink = Arc::new(RecordingSink::default());
    harness_with_sink(
        engines,
        settings,
        Arc::clone(&sink) as Arc<dyn EventSink>,
        sink,
    )
}

/// `service_sink` is what the service reports to; `recorded` is what the tests read back
/// (the same one, unless a test puts something in between).
fn harness_with_sink(
    engines: TestEngines,
    settings: Settings,
    service_sink: Arc<dyn EventSink>,
    recorded: Arc<RecordingSink>,
) -> Harness {
    let tmp = tempfile::tempdir().expect("tempdir");
    let engines = Arc::new(engines);
    let awake = Arc::new(CountingAwake::default());
    let opener = Arc::new(RecordingOpener::default());
    let disk = Arc::new(TestDisk::default());
    let releases = Arc::new(FakeReleases::default());
    let browser = Arc::new(RecordingBrowser::default());
    let service = AppService::new(Deps {
        sink: service_sink,
        engines: Arc::clone(&engines) as Arc<dyn EngineFactory>,
        keep_awake: Arc::clone(&awake) as Arc<dyn KeepAwake>,
        opener: Arc::clone(&opener) as Arc<dyn FolderOpener>,
        disk: Arc::clone(&disk) as Arc<dyn lumen_core::disk::DiskSpace>,
        app: AppInfo {
            version: "1.2.3".to_owned(),
            os: "testos x64".to_owned(),
        },
        recent_file: tmp.path().join("config").join("recent.json"),
        updates: UpdateDeps {
            source: Arc::clone(&releases) as Arc<dyn ReleaseSource>,
            browser: Arc::clone(&browser) as Arc<dyn UrlOpener>,
            consent_file: tmp.path().join("config").join("update-check.json"),
        },
        settings,
    });
    Harness {
        tmp,
        service,
        sink: recorded,
        engines,
        awake,
        opener,
        disk,
        releases,
        browser,
    }
}

fn fast_settings() -> Settings {
    Settings {
        backup_interval: Duration::from_secs(3600),
        shutdown_grace: Duration::from_secs(10),
        progress_interval: Duration::from_millis(100),
        photo_timeout: None,
    }
}

fn plain() -> Harness {
    harness(TestEngines::default(), fast_settings())
}

fn slow(delay_ms: u64) -> Harness {
    harness(
        TestEngines {
            delay: Duration::from_millis(delay_ms),
            ..TestEngines::default()
        },
        fast_settings(),
    )
}

fn jpeg(seed: u64) -> Vec<u8> {
    let mut rng = StdRng::seed_from_u64(seed);
    let (w, h) = (64u32, 48u32);
    let rgb: Vec<u8> = (0..w * h * 3).map(|_| rng.random()).collect();
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, 90)
        .write_image(&rgb, w, h, ExtendedColorType::Rgb8)
        .expect("encode");
    out
}

fn write_photos(dir: &Path, count: u64, seed_offset: u64) {
    fs::create_dir_all(dir).expect("mkdir");
    for i in 0..count {
        fs::write(dir.join(format!("img_{i:03}.jpg")), jpeg(seed_offset + i)).expect("write");
    }
}

impl Harness {
    fn project_dir(&self, name: &str) -> PathBuf {
        self.tmp.path().join(format!("{name}.lumen"))
    }

    fn library(&self) -> PathBuf {
        self.tmp.path().join("library")
    }

    /// A project with `photos` scanned photos.
    fn ready(&self, photos: u64) {
        write_photos(&self.library(), photos, 0);
        self.service
            .create_project(&self.project_dir("camp"))
            .expect("create");
        self.service.add_root(&self.library()).expect("root");
        self.scan_and_wait();
    }

    fn scan_and_wait(&self) -> ScanFinished {
        self.sink.clear();
        self.service.scan().expect("scan");
        let finished = self
            .sink
            .wait(|e| match e {
                AppEvent::ScanFinished(f) => Some(f.clone()),
                _ => None,
            })
            .expect("scan finished");
        self.wait_slot();
        finished
    }

    fn wait_slot(&self) {
        wait_until("the job slot to free", || {
            self.service.current_job().is_none()
        });
    }

    fn done(&self) -> usize {
        self.service.project_summary().expect("summary").counts.done
    }

    fn wait_process_finished(&self) -> ProcessFinished {
        let finished = self
            .sink
            .wait(|e| match e {
                AppEvent::ProcessFinished(f) => Some(f.clone()),
                _ => None,
            })
            .expect("process finished");
        self.wait_slot();
        finished
    }

    fn backups(&self, name: &str) -> usize {
        fs::read_dir(self.project_dir(name).join("backups"))
            .map_or(0, |d| d.filter_map(Result::ok).count())
    }
}

// ----------------------------------------------------------------- projects

#[test]
fn create_project_opens_it_and_reports_an_empty_summary() {
    let h = plain();
    let summary = h
        .service
        .create_project(&h.project_dir("Campamento2026"))
        .expect("create");
    assert_eq!(summary.name, "Campamento2026");
    assert_eq!(summary.counts.total, 0);
    assert_eq!(summary.people_count, 0);
    assert_eq!(summary.active_model, None);
    assert!(summary.roots.is_empty());
    assert!(h.project_dir("Campamento2026").join("project.db").is_file());
    assert_eq!(h.service.project_summary().expect("summary"), summary);
}

#[test]
fn creating_over_an_existing_project_says_so() {
    let h = plain();
    h.service
        .create_project(&h.project_dir("p"))
        .expect("create");
    h.service.close_project().expect("close");
    let err = h.service.create_project(&h.project_dir("p")).unwrap_err();
    assert_eq!(err.code, "project_exists");
}

#[test]
fn close_then_open_round_trips_and_releases_the_lock_at_once() {
    let h = plain();
    h.ready(5);
    h.service.close_project().expect("close");
    assert_eq!(h.service.project_summary().unwrap_err().code, "no_project");
    let summary = h
        .service
        .open_project(&h.project_dir("camp"))
        .expect("open");
    assert_eq!(summary.counts.pending, 5);
    assert_eq!(summary.roots.len(), 1);
    assert!(summary.roots[0].available);
}

#[test]
fn opening_a_missing_folder_or_a_plain_folder_fails_clearly() {
    let h = plain();
    let missing = h
        .service
        .open_project(&h.tmp.path().join("nope"))
        .unwrap_err();
    assert_eq!(missing.code, "folder_not_found");
    let plain_dir = h.tmp.path().join("plain");
    fs::create_dir_all(&plain_dir).expect("mkdir");
    let not_project = h.service.open_project(&plain_dir).unwrap_err();
    assert_eq!(not_project.code, "not_a_project");
}

#[test]
fn a_project_open_elsewhere_is_reported_as_locked() {
    let first = plain();
    first
        .service
        .create_project(&first.project_dir("shared"))
        .expect("create");
    let second = plain();
    let err = second
        .service
        .open_project(&first.project_dir("shared"))
        .unwrap_err();
    assert_eq!(err.code, "project_locked");
}

#[test]
fn every_command_that_needs_a_project_says_none_is_open() {
    let h = plain();
    let codes = [
        h.service.project_summary().unwrap_err().code,
        h.service.list_roots().unwrap_err().code,
        h.service.scan().unwrap_err().code,
        h.service.start_processing(None).unwrap_err().code,
        h.service.run_match().unwrap_err().code,
        h.service.add_root(h.tmp.path()).unwrap_err().code,
        h.service.enroll_folder(h.tmp.path()).unwrap_err().code,
    ];
    assert!(codes.iter().all(|c| c == "no_project"), "{codes:?}");
    assert_eq!(h.service.run_state(), RunStateDto::Idle);
    assert_eq!(
        h.service.pause_processing().unwrap_err().code,
        "not_running"
    );
}

#[test]
fn recent_projects_are_ordered_capped_and_flag_missing_folders() {
    let h = plain();
    for i in 0..12 {
        h.service
            .create_project(&h.project_dir(&format!("p{i:02}")))
            .expect("create");
    }
    h.service.close_project().expect("close");
    let recent = h.service.recent_projects();
    assert_eq!(recent.len(), 10);
    assert_eq!(recent[0].name, "p11");
    assert_eq!(recent[9].name, "p02");
    assert!(recent.iter().all(|r| r.exists));

    h.service.open_project(&h.project_dir("p05")).expect("open");
    h.service.close_project().expect("close");
    assert_eq!(h.service.recent_projects()[0].name, "p05");

    fs::remove_dir_all(h.project_dir("p11")).expect("remove");
    let recent = h.service.recent_projects();
    assert_eq!(recent.len(), 10, "flagged, not dropped");
    let p11 = recent.iter().find(|r| r.name == "p11").expect("p11");
    assert!(!p11.exists);
}

// -------------------------------------------------------------------- roots

#[test]
fn roots_can_be_added_listed_and_remapped() {
    let h = plain();
    h.service
        .create_project(&h.project_dir("p"))
        .expect("create");
    let first = h.tmp.path().join("photos-a");
    let second = h.tmp.path().join("photos-b");
    fs::create_dir_all(&first).expect("mkdir");
    fs::create_dir_all(&second).expect("mkdir");

    let root = h.service.add_root(&first).expect("add");
    assert_eq!(root.label, "photos-a");
    assert!(root.available);

    h.service.remap_root(root.id, &second).expect("remap");
    let roots = h.service.list_roots().expect("roots");
    assert_eq!(roots.len(), 1);
    assert!(roots[0].path.ends_with("photos-b"), "{}", roots[0].path);

    fs::remove_dir_all(&second).expect("unplug");
    assert!(!h.service.list_roots().expect("roots")[0].available);
    assert_eq!(
        h.service.remap_root(root.id, &second).unwrap_err().code,
        "folder_not_found"
    );
    h.service.remove_root(root.id).expect("remove");
    assert!(h.service.list_roots().expect("roots").is_empty());
    assert!(h.service.remove_root(root.id).is_err());
    assert_eq!(
        h.service
            .add_root(&h.tmp.path().join("nowhere"))
            .unwrap_err()
            .code,
        "folder_not_found"
    );
}

// --------------------------------------------------------------------- scan

#[test]
fn scan_reports_progress_then_a_summary_and_a_rescan_changes_nothing() {
    let h = plain();
    h.ready(0);
    write_photos(&h.library(), 12, 0);
    let first = h.scan_and_wait();
    assert_eq!((first.inserted, first.unchanged, first.files), (12, 0, 12));
    assert!(first.unavailable_roots.is_empty());
    let progress: Vec<_> = h
        .sink
        .events()
        .into_iter()
        .filter_map(|e| match e {
            AppEvent::ScanProgress(p) => Some(p),
            _ => None,
        })
        .collect();
    let last = progress.last().expect("at least one progress event");
    assert_eq!((last.found, last.hashed), (12, 12));
    assert!(progress.windows(2).all(|w| w[0].hashed <= w[1].hashed));

    let second = h.scan_and_wait();
    assert_eq!((second.inserted, second.unchanged), (0, 12));
    assert_eq!(
        h.service.project_summary().expect("summary").counts.pending,
        12
    );
}

#[test]
fn scan_and_processing_without_photo_folders_ask_for_one() {
    let h = plain();
    h.service
        .create_project(&h.project_dir("p"))
        .expect("create");
    assert_eq!(h.service.scan().unwrap_err().code, "no_photo_folders");
    assert_eq!(
        h.service.start_processing(None).unwrap_err().code,
        "no_photo_folders"
    );
}

#[test]
fn an_unplugged_folder_is_listed_and_does_not_fail_the_scan() {
    let h = plain();
    h.ready(3);
    let usb = h.tmp.path().join("usb");
    write_photos(&usb, 2, 500);
    h.service.add_root(&usb).expect("root");
    h.scan_and_wait();
    fs::remove_dir_all(&usb).expect("unplug");
    let finished = h.scan_and_wait();
    assert_eq!(finished.unavailable_roots, ["usb"]);
    assert_eq!(finished.missing, 0, "nothing is flagged missing");
}

// ------------------------------------------------------------------- process

#[test]
fn processing_runs_to_the_end_and_reports_the_counts() {
    let h = plain();
    h.ready(30);
    h.sink.clear();
    h.service.start_processing(None).expect("start");
    let finished = h.wait_process_finished();
    assert_eq!(finished.counts.done, 30);
    assert_eq!(finished.counts.pending, 0);
    assert!(!finished.stopped_early);
    assert_eq!(h.service.run_state(), RunStateDto::Idle);

    let ready = h
        .sink
        .events()
        .into_iter()
        .find_map(|e| match e {
            AppEvent::EngineReady(r) => Some(r),
            _ => None,
        })
        .expect("engine-ready");
    assert_eq!(ready.target, "test");
    assert_eq!(ready.fallback_reason, None);

    let progress = h.sink.progress();
    let last = progress.last().expect("progress");
    assert_eq!((last.processed, last.total), (30, 30));
    assert!(
        progress
            .windows(2)
            .all(|w| w[0].processed <= w[1].processed)
    );
    assert_eq!(
        h.service
            .project_summary()
            .expect("summary")
            .active_model
            .as_deref(),
        Some("deterministic-v1")
    );
    assert_eq!(
        h.sink.states(),
        [
            RunStateDto::Starting,
            RunStateDto::Running,
            RunStateDto::Idle
        ]
    );
}

#[test]
fn progress_events_never_exceed_ten_per_second() {
    let h = slow(8);
    h.ready(80);
    h.sink.clear();
    let started = Instant::now();
    h.service.start_processing(None).expect("start");
    h.wait_process_finished();
    let elapsed = started.elapsed().as_secs_f64();
    let count = h.sink.progress().len();
    // Started and Finished are forced; everything in between is throttled to 10/s.
    let allowed = (elapsed * 10.0).ceil() as usize + 3;
    assert!(count <= allowed, "{count} events in {elapsed:.2}s");
    assert!(count >= 2);
}

#[test]
fn rate_and_eta_show_up_once_photos_are_flowing() {
    let h = slow(10);
    h.ready(60);
    h.sink.clear();
    h.service.start_processing(None).expect("start");
    h.wait_process_finished();
    let with_eta = h
        .sink
        .progress()
        .into_iter()
        .any(|p| p.photos_per_second.is_some_and(|r| r > 0.0) && p.eta_seconds.is_some());
    assert!(with_eta);
}

#[test]
fn pause_resume_and_stop_move_through_the_documented_states() {
    let h = slow(10);
    h.ready(150);
    h.sink.clear();
    h.service.start_processing(None).expect("start");
    wait_until("a few photos", || h.done() >= 3);
    assert_eq!(h.service.run_state(), RunStateDto::Running);

    h.service.pause_processing().expect("pause");
    assert_eq!(h.service.run_state(), RunStateDto::Paused);
    // Photos already claimed finish; after that nothing moves.
    std::thread::sleep(Duration::from_millis(700));
    let frozen = h.done();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(h.done(), frozen, "no photo is started while paused");
    assert!(frozen < 150);

    h.service.resume_processing().expect("resume");
    assert_eq!(h.service.run_state(), RunStateDto::Running);
    wait_until("progress after resume", || h.done() > frozen);

    h.service.stop_processing().expect("stop");
    assert_eq!(h.service.run_state(), RunStateDto::Stopping);
    let finished = h.wait_process_finished();
    assert!(finished.stopped_early);
    assert!(finished.counts.pending > 0);
    assert!(finished.counts.done >= frozen);

    assert_eq!(
        h.sink.states(),
        [
            RunStateDto::Starting,
            RunStateDto::Running,
            RunStateDto::Paused,
            RunStateDto::Running,
            RunStateDto::Stopping,
            RunStateDto::Idle
        ]
    );

    // What is left is picked up by the next run.
    h.sink.clear();
    h.service.start_processing(None).expect("restart");
    assert_eq!(h.wait_process_finished().counts.done, 150);
}

#[test]
fn stopping_a_paused_run_ends_it() {
    let h = slow(10);
    h.ready(150);
    h.service.start_processing(None).expect("start");
    wait_until("a few photos", || h.done() >= 2);
    h.service.pause_processing().expect("pause");
    h.service.stop_processing().expect("stop");
    assert!(h.wait_process_finished().stopped_early);
}

#[test]
fn a_second_job_is_refused_with_busy_while_one_runs() {
    let h = slow(10);
    h.ready(150);
    h.service.start_processing(None).expect("start");
    assert_eq!(h.service.current_job(), Some(JobKind::Process));
    let refused = [
        h.service.start_processing(None).unwrap_err(),
        h.service.scan().unwrap_err(),
        h.service.run_match().unwrap_err(),
        h.service.add_root(h.tmp.path()).unwrap_err(),
        h.service.enroll_folder(&h.library()).unwrap_err(),
    ];
    for error in refused {
        assert_eq!(error.code, "busy", "{error}");
    }
    h.service.stop_processing().expect("stop");
    h.wait_process_finished();
    // The slot is free again.
    h.sink.clear();
    h.service.scan().expect("scan after the run");
    h.sink
        .wait(|e| matches!(e, AppEvent::ScanFinished(_)).then_some(()))
        .expect("scan finished");
}

#[test]
fn the_engine_in_use_can_be_asked_for_while_a_run_is_live_and_is_gone_after() {
    let h = slow(10);
    h.ready(150);
    assert_eq!(h.service.engine_status(), None);
    h.service.start_processing(None).expect("start");
    wait_until("the engine to load", || h.service.engine_status().is_some());
    assert_eq!(
        h.service.engine_status(),
        Some(EngineInfo {
            target: "test".to_owned(),
            fallback_reason: None,
        })
    );
    h.service.stop_processing().expect("stop");
    h.wait_process_finished();
    h.wait_slot();
    assert_eq!(h.service.engine_status(), None);
}

#[test]
fn a_fallback_during_the_run_is_reflected_in_the_engine_status() {
    let h = plain();
    h.ready(1);
    h.service.start_processing(None).expect("start");
    h.wait_process_finished();
    // Drive the tracker directly: the deterministic engine never falls back by itself.
    let inner = Arc::clone(&h.service.inner);
    inner.lock().job = Some(Job {
        kind: JobKind::Process,
        control: None,
        engine_ready: true,
        engine: Some(EngineInfo {
            target: "dml".to_owned(),
            fallback_reason: None,
        }),
    });
    inner.mark_engine_fallback("device lost");
    assert_eq!(
        h.service.engine_status(),
        Some(EngineInfo {
            target: "cpu".to_owned(),
            fallback_reason: Some("device lost".to_owned()),
        })
    );
    inner.finish_job();
}

#[test]
fn the_slot_is_free_the_moment_process_finished_is_seen() {
    let h = plain();
    h.ready(10);
    h.sink.clear();
    h.service.start_processing(None).expect("start");
    h.sink
        .wait(|e| matches!(e, AppEvent::ProcessFinished(_)).then_some(()))
        .expect("finished");
    // No waiting for the slot: a listener may start the next job immediately.
    h.service.scan().expect("slot already free");
}

#[test]
fn the_computer_is_kept_awake_only_while_processing() {
    let h = slow(10);
    h.ready(100);
    assert_eq!(h.awake.active.load(Ordering::SeqCst), 0);
    h.service.start_processing(None).expect("start");
    wait_until("the hold", || h.awake.active.load(Ordering::SeqCst) == 1);
    h.service.stop_processing().expect("stop");
    h.wait_process_finished();
    assert_eq!(h.awake.active.load(Ordering::SeqCst), 0);
    assert_eq!(h.awake.holds.load(Ordering::SeqCst), 1);
}

#[test]
fn a_database_snapshot_is_taken_periodically_while_processing() {
    let h = harness(
        TestEngines {
            delay: Duration::from_millis(10),
            ..TestEngines::default()
        },
        Settings {
            backup_interval: Duration::from_millis(60),
            ..fast_settings()
        },
    );
    h.ready(150);
    let before = h.backups("camp");
    h.service.start_processing(None).expect("start");
    wait_until("a periodic snapshot", || h.backups("camp") > before);
    assert_ne!(h.service.run_state(), RunStateDto::Idle, "still processing");
    h.service.stop_processing().expect("stop");
    h.wait_process_finished();
}

#[test]
fn an_engine_that_cannot_start_ends_the_job_with_a_plain_error_and_can_be_retried() {
    let h = plain();
    h.ready(5);
    *h.engines.fail_with.lock().expect("fail") = Some(AppError::models_missing());
    h.sink.clear();
    h.service.start_processing(None).expect("accepted");
    let error = h.sink.job_error();
    assert_eq!(error.job, JobKind::Process);
    assert_eq!(error.error.code, "models_missing");
    h.wait_slot();
    assert_eq!(h.service.run_state(), RunStateDto::Idle);
    assert_eq!(*h.sink.states().last().expect("state"), RunStateDto::Idle);

    *h.engines.fail_with.lock().expect("fail") = None;
    h.sink.clear();
    h.service.start_processing(None).expect("retry");
    assert_eq!(h.wait_process_finished().counts.done, 5);
}

#[test]
fn a_project_prepared_with_another_model_is_not_mixed() {
    let h = plain();
    h.ready(5);
    h.service.start_processing(None).expect("start");
    h.wait_process_finished();
    write_photos(&h.library(), 8, 0);
    write_photos(&h.library().join("more"), 3, 900);
    h.scan_and_wait();
    *h.engines.model_id_override.lock().expect("model") = Some("other-model".to_owned());
    h.sink.clear();
    h.service.start_processing(None).expect("accepted");
    assert_eq!(h.sink.job_error().error.code, "model_mismatch");
}

#[test]
fn a_crashing_job_is_reported_and_does_not_wedge_the_app() {
    let h = harness(
        TestEngines {
            panic: true,
            ..TestEngines::default()
        },
        fast_settings(),
    );
    h.ready(3);
    h.sink.clear();
    h.service.start_processing(None).expect("accepted");
    assert_eq!(h.sink.job_error().error.code, "internal");
    h.wait_slot();
    h.service.scan().expect("the app still works");
}

#[test]
fn closing_while_processing_stops_gracefully_backs_up_and_frees_the_project() {
    let h = slow(10);
    h.ready(150);
    h.sink.clear();
    h.service.start_processing(None).expect("start");
    wait_until("a few photos", || h.done() >= 3);

    h.service.close_project().expect("graceful close");

    assert_eq!(h.service.run_state(), RunStateDto::Idle);
    assert_eq!(h.service.current_job(), None);
    assert!(h.backups("camp") >= 1, "a backup was taken");
    let finished = h
        .sink
        .events()
        .into_iter()
        .find_map(|e| match e {
            AppEvent::ProcessFinished(f) => Some(f),
            _ => None,
        })
        .expect("process-finished");
    assert!(finished.stopped_early);
    // Reopening works at once and the unfinished photos are still queued.
    let summary = h
        .service
        .open_project(&h.project_dir("camp"))
        .expect("reopen");
    assert!(summary.counts.pending > 0);
    assert_eq!(summary.counts.processing, 0);
}

#[test]
fn shutdown_while_processing_drains_backs_up_and_never_fails() {
    let h = slow(10);
    h.ready(150);
    h.service.start_processing(None).expect("start");
    wait_until("a few photos", || h.done() >= 3);
    h.service.shutdown();
    assert_eq!(h.service.current_job(), None);
    assert!(h.backups("camp") >= 1);
    assert_eq!(h.service.project_summary().unwrap_err().code, "no_project");
    // The database was left consistent: the next launch sees nothing in flight.
    let summary = h
        .service
        .open_project(&h.project_dir("camp"))
        .expect("open");
    assert_eq!(summary.counts.processing, 0);
}

#[test]
fn closing_gives_up_with_busy_when_a_job_does_not_end_in_time() {
    let h = harness(
        TestEngines {
            delay: Duration::from_millis(600),
            ..TestEngines::default()
        },
        Settings {
            shutdown_grace: Duration::from_millis(50),
            ..fast_settings()
        },
    );
    h.ready(8);
    h.service.start_processing(None).expect("start");
    wait_until("running", || h.service.run_state() == RunStateDto::Running);
    // Let the workers pick up their photos so some are certainly in flight.
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(h.service.close_project().unwrap_err().code, "busy");
    // The project stays open and the run keeps stopping.
    assert!(h.service.project_summary().is_ok());
    h.wait_slot();
    h.service.close_project().expect("close once drained");
}

// -------------------------------------------------------------------- match

#[test]
fn matching_buckets_every_face_and_the_summary_shows_the_decisions() {
    let h = plain();
    h.ready(40);
    h.service.start_processing(None).expect("start");
    h.wait_process_finished();
    let summary = h.service.run_match().expect("match with nobody enrolled");
    assert_eq!(summary.auto + summary.review, 0, "nobody to match");
    assert!(summary.unknown > 0);
    let decisions = h.service.project_summary().expect("summary").decisions;
    assert_eq!(decisions.unknown, summary.unknown);
    assert_eq!(h.service.current_job(), None);
}

// ------------------------------------------------------------------- enroll

fn write_enrollment(dir: &Path) {
    for (p, name) in ["001_Ana_Perez", "002_Juan_Gomez", "003_Luisa_Rey"]
        .iter()
        .enumerate()
    {
        write_photos(&dir.join(name), 12, 5000 + p as u64 * 100);
    }
    fs::create_dir_all(dir.join("not a person")).expect("mkdir");
}

#[test]
fn adding_a_person_copies_their_photos_into_the_project_and_enrolls_them() {
    let h = plain();
    h.service
        .create_project(&h.project_dir("p"))
        .expect("create");
    let source = h.tmp.path().join("gallery");
    write_photos(&source, 4, 7000);
    fs::write(source.join("notes.txt"), b"not a photo").expect("write");
    let picked: Vec<PathBuf> = fs::read_dir(&source)
        .expect("read")
        .map(|e| e.expect("entry").path())
        .collect();

    assert_eq!(
        h.service.add_person("  ", &picked).unwrap_err().code,
        "name_required"
    );
    assert_eq!(
        h.service
            .add_person("Ana Perez", &[source.join("notes.txt")])
            .unwrap_err()
            .code,
        "no_images"
    );

    h.service.add_person("Ana Perez", &picked).expect("add");
    let finished = h.sink.enroll_finished();
    h.wait_slot();
    assert_eq!(finished.people.len(), 1);
    assert_eq!(finished.people[0].name, "Ana Perez");
    assert_eq!(finished.people[0].feedback.len(), 4);

    let folder = h.project_dir("p").join("people").join("001_Ana_Perez");
    assert_eq!(fs::read_dir(&folder).expect("folder").count(), 4);
    assert_eq!(
        h.service.project_summary().expect("summary").people_count,
        1
    );
    assert!(
        source.join("img_000.jpg").exists(),
        "originals are left alone"
    );

    // The photos can be listed and previewed, and the folder can be shown.
    let listed = h.service.people_photos().expect("people photos");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "Ana Perez");
    assert_eq!(listed[0].photos.len(), 4);
    let preview = h
        .service
        .preview_image(Path::new(&listed[0].photos[0]), 64)
        .expect("preview");
    assert!(preview.starts_with("data:image/jpeg;base64,"), "{preview}");
    assert_eq!(
        h.service
            .preview_image(&source.join("notes.txt"), 64)
            .unwrap_err()
            .code,
        "no_images"
    );
    h.service.open_project_folder().expect("open");

    // Photos can be taken away, but never the last one, and only from that person's own folder.
    let photos: Vec<PathBuf> = listed[0].photos.iter().map(PathBuf::from).collect();
    h.service
        .update_person_photos("Ana Perez", &[], &photos[..1])
        .expect("remove one");
    assert!(!photos[0].exists());
    assert!(
        source.join("img_000.jpg").exists(),
        "originals are left alone"
    );
    assert_eq!(h.service.people_photos().expect("list")[0].photos.len(), 3);
    assert_eq!(
        h.service
            .update_person_photos("Ana Perez", &[], &photos[1..])
            .unwrap_err()
            .code,
        "last_photo"
    );
    assert_eq!(
        h.service
            .update_person_photos("Ana Perez", &[], &[source.join("img_000.jpg")])
            .unwrap_err()
            .code,
        "folder_not_allowed"
    );
    // Swapping in one go: the new photo arrives while the old one leaves.
    let more = h.tmp.path().join("more");
    write_photos(&more, 1, 9000);
    h.service
        .update_person_photos("Ana Perez", &[more.join("img_000.jpg")], &photos[1..2])
        .expect("swap");
    h.wait_slot();
    let after = h.service.people_photos().expect("list");
    assert_eq!(after[0].photos.len(), 3);
    assert!(!photos[1].exists());

    // Removing the person takes their copied photos with them.
    let id = after[0].id.expect("the person was learned");
    h.service.delete_person(id).expect("remove");
    assert!(h.service.people_photos().expect("list").is_empty());
    h.service
        .add_person("Ana Perez", &[more.join("img_000.jpg")])
        .expect("add again");
    h.wait_slot();

    // Forgetting the face data forgets the copied photos as well.
    h.service.purge_biometrics().expect("purge");
    assert!(!h.project_dir("p").join("people").exists());
}

#[test]
fn enrolling_a_folder_reports_progress_and_per_photo_feedback() {
    let h = plain();
    h.service
        .create_project(&h.project_dir("p"))
        .expect("create");
    let enrollment = h.tmp.path().join("enrollment");
    write_enrollment(&enrollment);

    h.service.enroll_folder(&enrollment).expect("start");
    let finished = h.sink.enroll_finished();
    h.wait_slot();
    assert_eq!(finished.people.len(), 3);
    // Imported people keep a copy of their photos in the project too.
    let kept = h.service.people_photos().expect("people photos");
    assert_eq!(kept.len(), 3);
    assert!(kept.iter().all(|p| p.photos.len() == 12));
    assert_eq!(finished.people[0].name, "Ana Perez");
    for person in &finished.people {
        assert_eq!(person.feedback.len(), 12);
        let accepted = person
            .feedback
            .iter()
            .filter(|f| f.result == PhotoResult::Accepted)
            .count();
        assert_eq!(person.accepted, accepted);
        assert_eq!(
            person.outcome,
            if accepted > 0 {
                EnrollOutcome::Enrolled
            } else {
                EnrollOutcome::NoUsablePhoto
            }
        );
    }
    let enrolled = finished
        .people
        .iter()
        .filter(|p| p.outcome == EnrollOutcome::Enrolled)
        .count();
    assert!(enrolled >= 1, "the fake engine finds faces in some photos");
    assert_eq!(
        h.service.project_summary().expect("summary").people_count,
        enrolled
    );

    let progress: Vec<_> = h
        .sink
        .events()
        .into_iter()
        .filter_map(|e| match e {
            AppEvent::EnrollProgress(p) => Some(p),
            _ => None,
        })
        .collect();
    let last = progress.last().expect("progress");
    assert_eq!(last.done, last.total);
    assert!(progress.iter().all(|p| p.total == 3));
}

#[test]
fn enrolling_again_adds_nothing_for_people_who_are_already_in() {
    let h = plain();
    h.service
        .create_project(&h.project_dir("p"))
        .expect("create");
    let enrollment = h.tmp.path().join("enrollment");
    write_enrollment(&enrollment);
    h.service.enroll_folder(&enrollment).expect("start");
    let first = h.sink.enroll_finished();
    h.wait_slot();
    let enrolled: Vec<_> = first
        .people
        .iter()
        .filter(|p| p.outcome == EnrollOutcome::Enrolled)
        .map(|p| p.name.clone())
        .collect();
    assert!(!enrolled.is_empty());

    h.sink.clear();
    h.service.enroll_folder(&enrollment).expect("again");
    let second = h.sink.enroll_finished();
    for person in &second.people {
        if enrolled.contains(&person.name) {
            assert_eq!(person.outcome, EnrollOutcome::AlreadyEnrolled);
            // Photos used before are not looked at again. Photos that had no usable face
            // are, since nothing was kept about them: they are listed again as before.
            assert_eq!(person.accepted, 0);
            assert!(
                person
                    .feedback
                    .iter()
                    .all(|f| f.result != PhotoResult::Accepted)
            );
        }
    }
}

#[test]
fn an_enrollment_folder_without_person_folders_is_refused_kindly() {
    let h = plain();
    h.service
        .create_project(&h.project_dir("p"))
        .expect("create");
    let empty = h.tmp.path().join("empty");
    fs::create_dir_all(empty.join("random")).expect("mkdir");
    assert_eq!(
        h.service.enroll_folder(&empty).unwrap_err().code,
        "no_people_folders"
    );
    assert_eq!(
        h.service
            .enroll_folder(&h.tmp.path().join("nowhere"))
            .unwrap_err()
            .code,
        "folder_not_found"
    );
}

#[test]
fn enrollment_fixes_the_project_model_and_loads_the_models_once() {
    let h = plain();
    h.service
        .create_project(&h.project_dir("p"))
        .expect("create");
    let enrollment = h.tmp.path().join("enrollment");
    write_enrollment(&enrollment);
    h.service.enroll_folder(&enrollment).expect("start");
    h.sink.enroll_finished();
    h.wait_slot();
    assert_eq!(
        h.service
            .project_summary()
            .expect("summary")
            .active_model
            .as_deref(),
        Some("deterministic-v1")
    );
    assert_eq!(h.engines.built.load(Ordering::SeqCst), 1);
}
