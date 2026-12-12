//! Export: preview, the background job (folders, pause/resume/stop, resume after a stop),
//! the last-export memory and the guarded "open the folder" command. Same harness as the other
//! service tests; photos are confirmed for Ana by hand so there is something to export.

use std::collections::HashSet;
use std::sync::Condvar;

use super::*;
use crate::service::events::{ExportFinished, ExportProgress, ExportState};
use crate::service::types::{
    CollageLayoutDto, ExportFailureReason, ExportKindDto, ExportOptionsDto,
};

// ------------------------------------------------------------------ helpers

fn options(folders: bool, collages: bool, zips: bool) -> ExportOptionsDto {
    ExportOptionsDto {
        folders,
        collages,
        zips,
        collage_layout: CollageLayoutDto::A4,
        split_zips: false,
        person_id: None,
        event_name: "Camp".to_owned(),
        language: String::new(),
        include_unidentified: false,
    }
}

fn folders() -> ExportOptionsDto {
    options(true, false, false)
}

/// Holds the exporting thread inside its first progress event until the test lets go, so the
/// job can be observed (and paused, stopped, refused) before it moves.
struct Gate {
    recorded: Arc<RecordingSink>,
    open: Mutex<bool>,
    changed: Condvar,
}

impl Gate {
    fn new(recorded: Arc<RecordingSink>) -> Arc<Self> {
        Arc::new(Self {
            recorded,
            open: Mutex::new(false),
            changed: Condvar::new(),
        })
    }

    fn open(&self) {
        *self.open.lock().expect("gate") = true;
        self.changed.notify_all();
    }
}

impl EventSink for Gate {
    fn emit(&self, event: AppEvent) {
        let hold = matches!(event, AppEvent::ExportProgress(_));
        self.recorded.emit(event);
        if hold {
            let mut open = self.open.lock().expect("gate");
            while !*open {
                open = self.changed.wait(open).expect("gate");
            }
        }
    }
}

impl RecordingSink {
    fn export_progress(&self) -> Vec<ExportProgress> {
        self.events()
            .into_iter()
            .filter_map(|e| match e {
                AppEvent::ExportProgress(p) => Some(p),
                _ => None,
            })
            .collect()
    }

    fn export_states(&self) -> Vec<RunStateDto> {
        self.events()
            .iter()
            .filter_map(|e| match e {
                AppEvent::ExportState(ExportState { state }) => Some(*state),
                _ => None,
            })
            .collect()
    }

    fn export_finished(&self) -> ExportFinished {
        self.wait(|e| match e {
            AppEvent::ExportFinished(f) => Some(f.clone()),
            _ => None,
        })
        .expect("export-finished")
    }
}

impl Harness {
    /// Ana confirmed on `faces` faces of `photos` processed photos. Returns how many different
    /// photos that makes, which is what an export has to produce for her.
    fn confirmed(&self, photos: u64, faces: usize) -> usize {
        self.reviewable(photos);
        let page = self.queue(0, 200);
        let mut distinct = HashSet::new();
        for item in page.items.iter().take(faces) {
            self.confirm(item);
            distinct.insert(item.photo_id);
        }
        distinct.len()
    }

    pub(super) fn out(&self) -> PathBuf {
        // Named like the project: exports go into a folder with that name, and this one is it.
        let dir = self.tmp.path().join("camp");
        fs::create_dir_all(&dir).expect("mkdir");
        dir
    }

    pub(super) fn export_and_wait(&self, out: &Path, options: ExportOptionsDto) -> ExportFinished {
        self.sink.clear();
        self.service.start_export(out, options).expect("start");
        let finished = self.sink.export_finished();
        self.wait_slot();
        finished
    }

    fn ana_folder(&self, out: &Path) -> PathBuf {
        out.join(&self.service.people_list().expect("people")[0].name)
    }

    fn gated() -> (Self, Arc<Gate>) {
        let recorded = Arc::new(RecordingSink::default());
        let gate = Gate::new(Arc::clone(&recorded));
        let h = harness_with_sink(
            TestEngines::default(),
            fast_settings(),
            Arc::clone(&gate) as Arc<dyn EventSink>,
            recorded,
        );
        (h, gate)
    }

    /// Starts an export and waits until its thread is parked in the gate.
    fn start_parked(&self, out: &Path, gate: &Gate) {
        self.sink.clear();
        self.service.start_export(out, folders()).expect("start");
        wait_until("the plan", || !self.sink.export_progress().is_empty());
        assert!(!*gate.open.lock().expect("gate"));
    }
}

// ------------------------------------------------------------------ preview

#[test]
fn the_preview_counts_each_persons_photos_and_what_is_still_to_check() {
    let h = plain();
    let photos = h.confirmed(12, 6);
    let left = h.queue(0, 200).total;

    let preview = h.service.export_preview(&folders()).expect("preview");
    assert_eq!(preview.people.len(), 1);
    assert_eq!(preview.people[0].photo_count, photos);
    assert_eq!(preview.photo_count, photos);
    assert_eq!(preview.to_check, left);
    assert!(left > 0, "unconfirmed faces are not exported");
}

#[test]
fn the_preview_can_be_limited_to_one_person() {
    let h = plain();
    let photos = h.confirmed(12, 6);
    let ana = h.ana();

    let only_ana = ExportOptionsDto {
        person_id: Some(ana),
        ..folders()
    };
    assert_eq!(
        h.service
            .export_preview(&only_ana)
            .expect("ana")
            .photo_count,
        photos
    );
    let nobody = ExportOptionsDto {
        person_id: Some(ana + 999),
        ..folders()
    };
    assert!(
        h.service
            .export_preview(&nobody)
            .expect("none")
            .people
            .is_empty()
    );
}

#[test]
fn people_without_confirmed_photos_are_left_out_of_the_preview() {
    let h = plain();
    h.reviewable(12);
    let preview = h.service.export_preview(&folders()).expect("preview");
    assert!(preview.people.is_empty());
    assert_eq!(preview.photo_count, 0);
}

#[test]
fn export_commands_need_an_open_project() {
    let h = plain();
    assert_eq!(
        h.service.export_preview(&folders()).unwrap_err().code,
        "no_project"
    );
    assert_eq!(
        h.service
            .start_export(h.tmp.path(), folders())
            .unwrap_err()
            .code,
        "no_project"
    );
    assert_eq!(h.service.last_export().unwrap_err().code, "no_project");
    assert_eq!(h.service.pause_export().unwrap_err().code, "not_running");
    assert_eq!(h.service.export_state(), RunStateDto::Idle);
}

// -------------------------------------------------------------------- start

#[test]
fn exporting_folders_copies_each_persons_photos_and_reports_the_end() {
    let h = plain();
    let photos = h.confirmed(12, 6);
    let out = h.out();
    let held_before = h.awake.holds.load(Ordering::SeqCst);

    let finished = h.export_and_wait(&out, folders());

    assert_eq!(finished.counts.done, photos);
    assert_eq!(finished.counts.total, photos);
    assert_eq!((finished.counts.failed, finished.counts.pending), (0, 0));
    assert!(!finished.stopped);
    assert!(finished.failures.is_empty());
    assert_eq!(Path::new(&finished.out_dir), out);

    let copied = fs::read_dir(h.ana_folder(&out)).expect("folder").count();
    assert_eq!(copied, photos);

    let progress = h.sink.export_progress();
    let last = progress.last().expect("progress");
    assert_eq!((last.done, last.total), (photos, photos));
    assert!(progress.windows(2).all(|w| w[0].done <= w[1].done));
    assert!(
        progress.iter().any(|p| p.person_name.is_some()),
        "the current person is named"
    );
    assert_eq!(
        h.awake.holds.load(Ordering::SeqCst),
        held_before + 1,
        "the computer is kept awake while exporting"
    );
    assert_eq!(
        h.awake.active.load(Ordering::SeqCst),
        0,
        "released at the end"
    );
    assert_eq!(h.service.current_job(), None);
    assert_eq!(
        h.sink.export_states(),
        [
            RunStateDto::Starting,
            RunStateDto::Running,
            RunStateDto::Idle
        ]
    );
}

#[test]
fn collages_and_zips_land_in_their_own_folders() {
    let h = plain();
    h.confirmed(12, 6);
    let out = h.out();

    let finished = h.export_and_wait(&out, options(false, true, true));

    assert_eq!(finished.counts.failed, 0, "{:?}", finished.failures);
    assert!(finished.counts.done >= 2, "a sheet and an archive at least");
    let collages = fs::read_dir(out.join("Collages"))
        .expect("collages")
        .count();
    let zips = fs::read_dir(out.join("Zips")).expect("zips").count();
    assert!(collages >= 1 && zips >= 1);
}

#[test]
fn nothing_chosen_to_make_is_refused() {
    let h = plain();
    h.confirmed(12, 6);
    let error = h
        .service
        .start_export(&h.out(), options(false, false, false))
        .unwrap_err();
    assert_eq!(error.code, "nothing_to_export");
    assert_eq!(h.service.current_job(), None);
}

#[test]
fn a_missing_destination_or_an_unknown_person_is_refused_clearly() {
    let h = plain();
    h.confirmed(12, 6);
    let missing = h.tmp.path().join("not-there");
    assert_eq!(
        h.service
            .start_export(&missing, folders())
            .unwrap_err()
            .code,
        "folder_not_found"
    );
    let ghost = ExportOptionsDto {
        person_id: Some(h.ana() + 999),
        ..folders()
    };
    assert_eq!(
        h.service.start_export(&h.out(), ghost).unwrap_err().code,
        "person_not_found"
    );
}

#[test]
fn the_photo_folders_themselves_are_not_a_destination() {
    let h = plain();
    h.confirmed(12, 6);
    let inside = h.library().join("copies");
    fs::create_dir_all(&inside).expect("mkdir");
    for target in [h.library(), inside] {
        let error = h.service.start_export(&target, folders()).unwrap_err();
        assert_eq!(error.code, "export_inside_photos", "{}", target.display());
    }
    assert_eq!(h.service.current_job(), None);
}

#[test]
fn only_one_person_can_be_exported_on_request() {
    let h = plain();
    let photos = h.confirmed(12, 6);
    let out = h.out();
    let only_ana = ExportOptionsDto {
        person_id: Some(h.ana()),
        ..folders()
    };
    let finished = h.export_and_wait(&out, only_ana);
    assert_eq!(finished.counts.done, photos);
}

#[test]
fn photos_that_cannot_be_copied_are_summarized_in_plain_terms() {
    let h = plain();
    let photos = h.confirmed(12, 6);
    fs::remove_dir_all(h.library()).expect("unplug the photos");
    let out = h.out();

    let finished = h.export_and_wait(&out, folders());

    assert_eq!(finished.counts.failed, photos);
    assert_eq!(finished.counts.done, 0);
    assert!(!finished.stopped);
    assert_eq!(
        finished.failures.len(),
        1,
        "grouped per person, kind and reason"
    );
    let group = &finished.failures[0];
    assert_eq!(group.kind, ExportKindDto::File);
    assert_eq!(group.reason, ExportFailureReason::OriginalMissing);
    assert_eq!(group.count, photos);
    assert!(!group.person_name.is_empty());
    // A finished run with failures is not "unfinished": the person starts it again if they wish.
    let last = h.service.last_export().expect("last").expect("some");
    assert!(!last.unfinished);
    assert_eq!(last.counts.failed, photos);
}

// ------------------------------------------------------------ controls and busy

#[test]
fn a_running_export_refuses_other_jobs_and_can_be_paused_and_resumed() {
    let (h, gate) = Harness::gated();
    let photos = h.confirmed(12, 6);
    let out = h.out();
    h.start_parked(&out, &gate);

    assert_eq!(h.service.current_job(), Some(JobKind::Export));
    assert_eq!(h.service.export_state(), RunStateDto::Running);
    for error in [
        h.service.start_export(&out, folders()).unwrap_err(),
        h.service.scan().unwrap_err(),
        h.service.run_match().unwrap_err(),
        h.service.start_processing(None).unwrap_err(),
    ] {
        assert_eq!(error.code, "busy", "{error}");
    }
    // The processing controls do not touch an export.
    assert_eq!(
        h.service.pause_processing().unwrap_err().code,
        "not_running"
    );

    h.service.pause_export().expect("pause");
    assert_eq!(h.service.export_state(), RunStateDto::Paused);
    gate.open();
    std::thread::sleep(Duration::from_millis(400));
    assert!(
        h.sink.export_progress().iter().all(|p| p.done == 0),
        "nothing moves while paused"
    );

    h.service.resume_export().expect("resume");
    assert_eq!(h.service.export_state(), RunStateDto::Running);
    let finished = h.sink.export_finished();
    assert_eq!(finished.counts.done, photos);
    h.wait_slot();
    assert_eq!(
        h.sink.export_states(),
        [
            RunStateDto::Starting,
            RunStateDto::Running,
            RunStateDto::Paused,
            RunStateDto::Running,
            RunStateDto::Idle
        ]
    );
}

#[test]
fn a_stopped_export_can_be_continued_exactly_where_it_stopped() {
    let (h, gate) = Harness::gated();
    let photos = h.confirmed(12, 6);
    let out = h.out();
    h.start_parked(&out, &gate);

    h.service.stop_export().expect("stop");
    assert_eq!(h.service.export_state(), RunStateDto::Stopping);
    gate.open();
    let stopped = h.sink.export_finished();
    h.wait_slot();
    assert!(stopped.stopped);
    assert_eq!(stopped.counts.pending, photos);

    let last = h.service.last_export().expect("last").expect("some");
    assert!(last.unfinished);
    assert_eq!(last.counts.pending, photos);
    assert_eq!(Path::new(&last.out_dir), out);
    assert!(last.folder_exists);

    // "Continue the export": the same folder and options pick the unfinished run up.
    let finished = h.export_and_wait(&out, last.options.clone());
    assert!(!finished.stopped);
    assert_eq!(finished.counts.done, photos);
    assert_eq!(finished.counts.pending, 0);
    let last = h.service.last_export().expect("last").expect("some");
    assert!(!last.unfinished);
    assert_eq!(last.counts.done, photos);
}

#[test]
fn closing_the_window_during_a_paused_export_stops_it_gracefully() {
    let (h, gate) = Harness::gated();
    h.confirmed(12, 6);
    let out = h.out();
    h.start_parked(&out, &gate);
    h.service.pause_export().expect("pause");
    gate.open();

    h.service.shutdown();

    assert_eq!(h.service.current_job(), None);
    assert!(h.sink.export_finished().stopped);
}

#[test]
fn closing_the_project_stops_a_running_export_too() {
    let (h, gate) = Harness::gated();
    h.confirmed(12, 6);
    h.start_parked(&h.out(), &gate);
    gate.open();
    h.service.close_project().expect("close");
    assert_eq!(h.service.current_job(), None);
}

#[test]
fn stopping_when_nothing_exports_says_so() {
    let h = plain();
    h.ready(3);
    assert_eq!(h.service.stop_export().unwrap_err().code, "not_running");
    assert_eq!(h.service.resume_export().unwrap_err().code, "not_running");
}

// --------------------------------------------------------------- last export

#[test]
fn there_is_no_last_export_until_one_was_started() {
    let h = plain();
    h.confirmed(12, 6);
    assert_eq!(h.service.last_export().expect("last"), None);
}

#[test]
fn the_last_export_is_remembered_with_its_choices() {
    let h = plain();
    let photos = h.confirmed(12, 6);
    let out = h.out();
    let chosen = ExportOptionsDto {
        event_name: "Camp 2026".to_owned(),
        ..folders()
    };
    h.export_and_wait(&out, chosen.clone());

    let last = h.service.last_export().expect("last").expect("some");
    assert_eq!(last.options, chosen);
    assert_eq!(last.counts.done, photos);
    assert!(!last.unfinished);

    // It survives closing and opening the project.
    h.service.close_project().expect("close");
    h.service
        .open_project(&h.project_dir("camp"))
        .expect("reopen");
    assert_eq!(
        h.service
            .last_export()
            .expect("last")
            .expect("some")
            .options,
        chosen
    );
}

#[test]
fn each_export_replaces_the_memory_of_the_one_before() {
    let h = plain();
    h.confirmed(12, 6);
    let first = h.out();
    let second = h.tmp.path().join("other");
    fs::create_dir_all(&second).expect("mkdir");
    h.export_and_wait(&first, folders());
    h.export_and_wait(&second, folders());
    let last = h.service.last_export().expect("last").expect("some");
    // The files of an export go into a folder named after the project.
    assert_eq!(Path::new(&last.out_dir), second.join("camp"));
    assert!(second.join("camp").is_dir());
}

// --------------------------------------------------------------- open folder

#[test]
fn only_the_export_folder_and_what_is_inside_it_can_be_opened() {
    let h = plain();
    h.confirmed(12, 6);
    let out = h.out();
    h.export_and_wait(&out, folders());

    h.service.open_folder(&out).expect("the export folder");
    h.service
        .open_folder(&h.ana_folder(&out))
        .expect("a folder inside it");
    let opened = h.opener.opened.lock().expect("opener").clone();
    assert_eq!(opened.len(), 2);

    for elsewhere in [
        h.tmp.path().to_owned(),
        h.library(),
        out.join(".."),
        PathBuf::from("C:\\Windows"),
    ] {
        let error = h.service.open_folder(&elsewhere).unwrap_err();
        assert!(
            ["folder_not_allowed", "folder_not_found"].contains(&error.code.as_str()),
            "{} -> {error}",
            elsewhere.display()
        );
    }
    assert_eq!(
        h.opener.opened.lock().expect("opener").len(),
        2,
        "nothing else was opened"
    );
}

#[test]
fn a_file_is_not_a_folder_to_open() {
    let h = plain();
    h.confirmed(12, 6);
    let out = h.out();
    h.export_and_wait(&out, folders());
    let file = fs::read_dir(h.ana_folder(&out))
        .expect("folder")
        .next()
        .expect("a photo")
        .expect("entry")
        .path();
    assert!(h.service.open_folder(&file).is_err());
    assert!(h.opener.opened.lock().expect("opener").is_empty());
}

#[test]
fn nothing_can_be_opened_before_an_export_chose_a_folder() {
    let h = plain();
    h.confirmed(12, 6);
    assert_eq!(
        h.service.open_folder(h.tmp.path()).unwrap_err().code,
        "folder_not_allowed"
    );
}
