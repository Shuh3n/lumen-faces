//! Export: what would be made, the background job, the memory of the last export and the
//! guarded "open the folder". Planning and writing live in `lumen-export`; this is the glue.
//!
//! The job slot, pause/resume/stop and the keep-awake request work as they do for processing.
//! Writing is atomic and the plan is persisted by the exporter, so a stop, a crash or a pulled
//! USB drive leaves an export that "Continue" finishes.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use lumen_core::export::{ExportKind, ExportRunId, ExportStatus, ExportStore, UNIDENTIFIED_PERSON};
use lumen_core::processing::{RunControl, RunState};
use lumen_export::{CollageLayout, ExportOptions, Exporter};
use lumen_store::{Project, SqliteStore, SystemDisk};
use serde::{Deserialize, Serialize};

use super::error::AppError;
use super::events::{AppEvent, ExportFinished, ExportState};
use super::jobs::failure;
use super::progress::{Clock, ExportProgressSink};
use super::types::{
    CollageLayoutDto, ExportCountsDto, ExportFailureDto, ExportFailureReason, ExportKindDto,
    ExportOptionsDto, ExportPersonDto, ExportPreviewDto, JobKind, LastExportDto, RunStateDto,
};
use super::unnamed::ExportView;
use super::{AppService, Inner};

/// "Split for email": the usual attachment limit.
const EMAIL_ZIP_BYTES: u64 = 25 * 1024 * 1024;
/// More than a screenful of problems helps nobody; the counts still say how many.
const MAX_FAILURE_GROUPS: usize = 20;
/// Inside the project's `exports/` folder.
const LAST_FILE: &str = "last-export.json";
/// How quickly a pause is noticed by the clock that estimates the time left.
const PAUSE_WATCH: Duration = Duration::from_millis(50);

// ------------------------------------------------------------------ options

/// What the exporter is asked to do for the choices on screen. Choices that do not apply to
/// what was ticked are dropped, so the same export is recognized (and continued) whatever the
/// person toggled meanwhile.
fn to_options(view: &ExportView<'_>, dto: &ExportOptionsDto) -> Result<ExportOptions, AppError> {
    let person = match dto.person_id {
        None => None,
        Some(id) => Some(
            view.export_people()?
                .into_iter()
                .find(|(person, _)| person.0 == id)
                .map(|(_, name)| name)
                .ok_or_else(AppError::person_not_found)?,
        ),
    };
    Ok(ExportOptions {
        folders: dto.folders,
        collages: dto.collages,
        zips: dto.zips,
        collage_layout: match (dto.collages, dto.collage_layout) {
            (true, CollageLayoutDto::Phone) => CollageLayout::Phone,
            _ => CollageLayout::A4,
        },
        zip_max_bytes: (dto.zips && dto.split_zips).then_some(EMAIL_ZIP_BYTES),
        person,
        event_name: if dto.collages {
            dto.event_name.trim().to_owned()
        } else {
            String::new()
        },
        include_unidentified: dto.include_unidentified,
    })
}

/// The run's identity in the database: the absolute folder, as the exporter spells it.
fn out_key(out_dir: &Path) -> String {
    std::path::absolute(out_dir)
        .unwrap_or_else(|_| out_dir.to_owned())
        .to_string_lossy()
        .into_owned()
}

fn canonical(path: &Path) -> PathBuf {
    fs::canonicalize(path)
        .or_else(|_| std::path::absolute(path))
        .unwrap_or_else(|_| path.to_owned())
}

// ------------------------------------------------------------- the last export

/// What the project remembers about its last export, in `exports/last-export.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LastExportFile {
    out_dir: String,
    options: ExportOptionsDto,
    /// Final counts, once the export ended.
    counts: Option<ExportCountsDto>,
}

impl LastExportFile {
    fn path(project_dir: &Path) -> PathBuf {
        project_dir.join("exports").join(LAST_FILE)
    }

    fn load(project_dir: &Path) -> Option<Self> {
        let text = fs::read_to_string(Self::path(project_dir)).ok()?;
        serde_json::from_str(&text).ok()
    }

    /// Best effort: losing this only means "Continue" is not offered.
    fn save(&self, project_dir: &Path) {
        let file = Self::path(project_dir);
        let Ok(text) = serde_json::to_string_pretty(self) else {
            return;
        };
        if let Some(parent) = file.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let tmp = file.with_extension("json.tmp");
        if let Err(e) = fs::write(&tmp, text).and_then(|()| fs::rename(&tmp, &file)) {
            eprintln!("lumen: could not remember the last export: {e}");
            let _ = fs::remove_file(&tmp);
        }
    }
}

// ---------------------------------------------------------------- the service

impl AppService {
    /// What an export with these choices would prepare: who gets how many photos, and how many
    /// faces are left out because nobody has checked them yet. Nothing is written.
    pub fn export_preview(&self, options: &ExportOptionsDto) -> Result<ExportPreviewDto, AppError> {
        let project = self.project()?;
        let store = project.store();
        let view = ExportView::new(store, &options.language);
        let mut people = Vec::new();
        for (id, name) in view.export_people()? {
            if options.person_id.is_some_and(|wanted| wanted != id.0) {
                continue;
            }
            if id == UNIDENTIFIED_PERSON && !options.include_unidentified {
                continue;
            }
            let photo_count = view.exportable_photos(id)?.len();
            if photo_count > 0 {
                people.push(ExportPersonDto {
                    person_id: id.0,
                    name,
                    photo_count,
                });
            }
        }
        people.sort_by_cached_key(|p| p.name.to_lowercase());
        Ok(ExportPreviewDto {
            photo_count: people.iter().map(|p| p.photo_count).sum(),
            to_check: store.decision_counts()?.review,
            people,
        })
    }

    /// Starts making the files in `out_dir`, or continues the unfinished export of that folder
    /// with the same choices. Returns at once; progress arrives as `export-progress`,
    /// `export-state` and `export-finished`.
    pub fn start_export(&self, out_dir: &Path, options: ExportOptionsDto) -> Result<(), AppError> {
        let project = self.project()?;
        self.ensure_idle()?;
        if !options.folders && !options.collages && !options.zips {
            return Err(AppError::nothing_to_export());
        }
        if !out_dir.is_dir() {
            return Err(AppError::folder_not_found());
        }
        let out_dir = std::path::absolute(out_dir).map_err(|_| AppError::folder_not_found())?;
        check_destination(project.store(), &out_dir)?;
        // Everything goes into one folder named after the project, so the people's folders do not
        // end up loose among the person's other files. Continuing an export gives that very folder
        // back, and then it is used as it is.
        let out_dir = project_folder(&out_dir, &super::project_name(project.dir()));
        fs::create_dir_all(&out_dir).map_err(|_| AppError::files())?;
        let wanted = to_options(
            &ExportView::new(project.store(), &options.language),
            &options,
        )?;

        let control = RunControl::new();
        let worker = control.clone();
        let memory = LastExportFile {
            out_dir: out_dir.display().to_string(),
            options,
            counts: None,
        };
        self.spawn_job(
            JobKind::Export,
            Some(control),
            vec![AppEvent::ExportState(ExportState {
                state: RunStateDto::Starting,
            })],
            move |inner, project| export_job(inner, &project, &worker, &out_dir, &wanted, memory),
        )
    }

    /// No new file is started; the one in flight finishes.
    pub fn pause_export(&self) -> Result<(), AppError> {
        self.with_control(JobKind::Export, RunControl::pause)
    }

    /// Continues after a pause.
    pub fn resume_export(&self) -> Result<(), AppError> {
        self.with_control(JobKind::Export, RunControl::resume)
    }

    /// Stops after the file in flight. What is made stays; "Continue" does the rest.
    pub fn stop_export(&self) -> Result<(), AppError> {
        self.with_control(JobKind::Export, RunControl::stop)
    }

    /// State of the export job.
    pub fn export_state(&self) -> RunStateDto {
        self.inner.run_state_of(JobKind::Export)
    }

    /// The export started last in this project, with what is left to do when it did not finish.
    pub fn last_export(&self) -> Result<Option<LastExportDto>, AppError> {
        let project = self.project()?;
        let Some(saved) = LastExportFile::load(project.dir()) else {
            return Ok(None);
        };
        let store = project.store();
        let out_dir = PathBuf::from(&saved.out_dir);

        let mut counts = saved.counts.unwrap_or_default();
        let mut unfinished = false;
        // The person may have been removed since: then there is nothing to continue.
        if let Ok(options) = to_options(
            &ExportView::new(store, &saved.options.language),
            &saved.options,
        ) && let Some(run) = store.open_export_run(&out_key(&out_dir), &options.to_text())?
        {
            let open = store.export_counts(run.id)?;
            if open.pending > 0 || saved.counts.is_none() {
                counts = open.into();
            }
            unfinished = open.pending > 0;
        }
        Ok(Some(LastExportDto {
            folder_exists: out_dir.is_dir(),
            out_dir: saved.out_dir,
            options: saved.options,
            counts,
            unfinished,
        }))
    }

    /// Shows a folder of the last export in the file manager. Anything else is refused: this
    /// never opens (or runs) what the window asks for, only what Lumen itself saved.
    pub fn open_folder(&self, path: &Path) -> Result<(), AppError> {
        let project = self.project()?;
        let saved = LastExportFile::load(project.dir()).ok_or_else(AppError::folder_not_allowed)?;
        let target = fs::canonicalize(path).map_err(|_| AppError::folder_not_found())?;
        if !target.is_dir() {
            return Err(AppError::folder_not_found());
        }
        let allowed = fs::canonicalize(&saved.out_dir).map_err(|_| AppError::folder_not_found())?;
        if !target.starts_with(&allowed) {
            return Err(AppError::folder_not_allowed());
        }
        self.inner.deps.opener.open(&target)
    }
}

/// The folder the files go into: `parent/<project name>`, unless `parent` already is that folder.
fn project_folder(parent: &Path, project: &str) -> PathBuf {
    let name: String = project
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                ' '
            } else {
                c
            }
        })
        .collect();
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let name = name.trim_matches('.').trim().to_owned();
    let name = if name.is_empty() {
        "Lumen".to_owned()
    } else {
        name
    };
    let already = parent
        .file_name()
        .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(&name));
    if already {
        parent.to_owned()
    } else {
        parent.join(name)
    }
}

/// The destination must be a place the files can go, and not one of the photo folders (the copies
/// would be found as new photos the next time they are scanned).
fn check_destination(store: &SqliteStore, out_dir: &Path) -> Result<(), AppError> {
    let target = canonical(out_dir);
    for root in store.roots()? {
        if target.starts_with(canonical(&root.path)) {
            return Err(AppError::export_inside_photos());
        }
    }
    let probe = out_dir.join(format!(".lumen-write-test-{}", std::process::id()));
    fs::write(&probe, b"").map_err(|_| AppError::export_not_writable())?;
    let _ = fs::remove_file(&probe);
    Ok(())
}

// ------------------------------------------------------------------------ job

fn export_job(
    inner: &Arc<Inner>,
    project: &Arc<Project>,
    control: &RunControl,
    out_dir: &Path,
    options: &ExportOptions,
    memory: LastExportFile,
) -> Vec<AppEvent> {
    match export_all(inner, project, control, out_dir, options, memory) {
        Ok(events) => events,
        Err(error) => failure(JobKind::Export, error),
    }
}

fn export_all(
    inner: &Arc<Inner>,
    project: &Project,
    control: &RunControl,
    out_dir: &Path,
    options: &ExportOptions,
    mut memory: LastExportFile,
) -> Result<Vec<AppEvent>, AppError> {
    let store = project.store();
    let view = ExportView::new(store, &memory.options.language);
    let prepared = Exporter::prepare(&view, out_dir, options)?;
    // From here on the folder is the one "Continue" and "Open the folder" talk about.
    memory.save(project.dir());
    inner.mark_ready();
    inner.emit(AppEvent::ExportState(ExportState {
        state: inner.run_state_of(JobKind::Export),
    }));

    let clock = Arc::new(Mutex::new(Clock::default()));
    let sink = ExportProgressSink::new(
        Arc::clone(&inner.deps.sink),
        inner.deps.settings.progress_interval,
        Arc::clone(&clock),
    );
    let awake = inner.deps.keep_awake.hold();
    let result = thread::scope(|scope| {
        let (ended, watching) = mpsc::channel::<()>();
        let clock = &*clock;
        scope.spawn(move || watch_pauses(control, clock, &watching));
        let result =
            Exporter::execute_guarded(&view, out_dir, &prepared, control, &sink, &SystemDisk);
        drop(ended);
        result
    });
    drop(awake);
    let outcome = result?;

    if let Err(e) = store.backup_now() {
        eprintln!("lumen: backup after the export failed: {e}");
    }
    let counts = ExportCountsDto::from(outcome.counts);
    memory.counts = Some(counts);
    memory.save(project.dir());
    Ok(vec![
        AppEvent::ExportFinished(ExportFinished {
            counts,
            stopped: outcome.stopped,
            out_dir: out_dir.display().to_string(),
            failures: failure_groups(&view, outcome.run)?,
        }),
        AppEvent::ExportState(ExportState {
            state: RunStateDto::Idle,
        }),
    ])
}

/// Tells the clock when the run is paused, so the time left counts only working time.
fn watch_pauses(control: &RunControl, clock: &Mutex<Clock>, ended: &Receiver<()>) {
    let mut paused = false;
    while let Err(RecvTimeoutError::Timeout) = ended.recv_timeout(PAUSE_WATCH) {
        let now_paused = control.state() == RunState::Paused;
        if now_paused == paused {
            continue;
        }
        paused = now_paused;
        if let Ok(mut clock) = clock.lock() {
            let now = Instant::now();
            if paused {
                clock.pause(now);
            } else {
                clock.resume(now);
            }
        }
    }
}

// ------------------------------------------------------------------- failures

fn kind_dto(kind: ExportKind) -> ExportKindDto {
    match kind {
        ExportKind::File => ExportKindDto::File,
        ExportKind::Collage => ExportKindDto::Collage,
        ExportKind::Zip => ExportKindDto::Zip,
    }
}

/// Reads the technical reason of a failed file into something the screen can explain. The
/// text itself (paths, system messages) is for the logs and never reaches the person.
fn classify_failure(error: &str) -> ExportFailureReason {
    let text = error.to_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|needle| text.contains(needle));

    if has(&[
        "not enough space",
        "no space left",
        "disk full",
        "(os error 112)",
        "(os error 39)",
        "(os error 28)",
    ]) {
        return ExportFailureReason::NoSpace;
    }
    if has(&[
        "access is denied",
        "permission denied",
        "used by another process",
        "write-protected",
        "read-only",
        "(os error 5)",
        "(os error 13)",
        "(os error 19)",
        "(os error 32)",
    ]) {
        return ExportFailureReason::NoAccess;
    }
    let missing = has(&[
        "cannot find",
        "no such file",
        "not found",
        "no longer exists",
        "(os error 2)",
        "(os error 3)",
    ]);
    let reading_original = text.starts_with("read ") || has(&["cannot read photo", "library root"]);
    match (reading_original, missing) {
        (true, true) => ExportFailureReason::OriginalMissing,
        (true, false) => ExportFailureReason::PhotoUnreadable,
        (false, true) => ExportFailureReason::DestinationMissing,
        (false, false) => ExportFailureReason::Other,
    }
}

/// What failed in the run, grouped by person, kind of file and reason.
fn failure_groups(
    view: &ExportView<'_>,
    run: ExportRunId,
) -> Result<Vec<ExportFailureDto>, AppError> {
    let names: HashMap<_, _> = view.export_people()?.into_iter().collect();
    let mut groups: BTreeMap<(String, ExportKindDto, ExportFailureReason), usize> = BTreeMap::new();
    for item in view.export_items(run)? {
        if item.status != ExportStatus::Failed {
            continue;
        }
        let name = names.get(&item.person).cloned().unwrap_or_default();
        let reason = classify_failure(item.error.as_deref().unwrap_or_default());
        *groups
            .entry((name, kind_dto(item.kind), reason))
            .or_default() += 1;
    }
    Ok(groups
        .into_iter()
        .take(MAX_FAILURE_GROUPS)
        .map(|((person_name, kind, reason), count)| ExportFailureDto {
            person_name,
            kind,
            reason,
            count,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vanished_original_is_told_apart_from_a_vanished_destination() {
        for original in [
            "read C:\\Photos\\a.jpg: The system cannot find the file specified. (os error 2)",
            "read /photos/a.jpg: No such file or directory (os error 2)",
            "library root 3 no longer exists",
            "cannot read photo C:\\Photos\\a.jpg: The system cannot find the path specified. (os error 3)",
        ] {
            assert_eq!(
                classify_failure(original),
                ExportFailureReason::OriginalMissing,
                "{original}"
            );
        }
        assert_eq!(
            classify_failure(
                "create folder E:\\Out\\Ana: The system cannot find the path specified. (os error 3)"
            ),
            ExportFailureReason::DestinationMissing
        );
    }

    #[test]
    fn a_full_or_refusing_destination_is_recognized() {
        assert_eq!(
            classify_failure(
                "write E:\\Out\\a.partial: There is not enough space on the disk. (os error 112)"
            ),
            ExportFailureReason::NoSpace
        );
        assert_eq!(
            classify_failure("write /out/a.partial: No space left on device (os error 28)"),
            ExportFailureReason::NoSpace
        );
        assert_eq!(
            classify_failure("create E:\\Out\\a.partial: Access is denied. (os error 5)"),
            ExportFailureReason::NoAccess
        );
        assert_eq!(
            classify_failure("copy to /out/a.jpg: Permission denied (os error 13)"),
            ExportFailureReason::NoAccess
        );
    }

    #[test]
    fn an_unopenable_photo_and_anything_unknown_get_their_own_reasons() {
        assert_eq!(
            classify_failure("cannot read photo C:\\Photos\\a.jpg: unsupported image"),
            ExportFailureReason::PhotoUnreadable
        );
        assert_eq!(
            classify_failure("cannot render collage: boom"),
            ExportFailureReason::Other
        );
        assert_eq!(classify_failure(""), ExportFailureReason::Other);
    }

    #[test]
    fn what_does_not_apply_to_the_ticked_files_is_dropped_from_the_options() {
        let dir = tempfile::tempdir().expect("tempdir");
        let project = Project::create(&dir.path().join("p.lumen")).expect("project");
        let ticked = ExportOptionsDto {
            folders: true,
            collage_layout: CollageLayoutDto::Phone,
            split_zips: true,
            event_name: "  Camp  ".to_owned(),
            ..ExportOptionsDto::default()
        };
        let plain = to_options(&ExportView::new(project.store(), ""), &ticked).expect("options");
        assert_eq!(plain, ExportOptions::default());

        let with_unidentified = to_options(
            &ExportView::new(project.store(), ""),
            &ExportOptionsDto {
                include_unidentified: true,
                ..ticked.clone()
            },
        )
        .expect("options");
        assert!(with_unidentified.include_unidentified);

        let all = to_options(
            &ExportView::new(project.store(), ""),
            &ExportOptionsDto {
                collages: true,
                zips: true,
                ..ticked
            },
        )
        .expect("options");
        assert_eq!(all.collage_layout, CollageLayout::Phone);
        assert_eq!(all.zip_max_bytes, Some(EMAIL_ZIP_BYTES));
        assert_eq!(all.event_name, "Camp");
    }
}
