//! The application service: every use case the UI can trigger, with no Tauri types.
//!
//! The Tauri layer (`crate::commands`) is a thin driving adapter over [`AppService`].
//! Long jobs (scan, enroll, process) run on background threads and report through an
//! [`EventSink`]; only one runs at a time.

pub mod awake;
pub mod engine;
pub mod error;
pub mod events;
mod export;
mod jobs;
pub mod lifecycle;
pub mod models;
pub mod opener;
mod people;
mod privacy;
pub mod progress;
pub mod recent;
mod review;
mod support;
pub mod thumbs;
pub mod types;
mod unnamed;
pub mod update;

#[cfg(test)]
mod tests;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use lumen_core::disk::DiskSpace;
use lumen_core::ids::RootId;
use lumen_core::ports::ProjectStore;
use lumen_core::processing::{RunControl, RunState};
use lumen_core::rematch::rematch;
use lumen_core::review::effective_policy;
use lumen_store::{LibraryRoot, Project};

pub use awake::{KeepAwake, NoKeepAwake};
pub use engine::{BuiltEngine, EngineFactory};
pub use error::AppError;
pub use events::{AppEvent, EventSink};
pub use opener::{FolderOpener, NoOpener};
pub use types::{
    EngineInfo, EngineOptions, EnginePreference, JobKind, MatchSummary, ProjectSummary,
    RecentProject, RecognizerChoice, RecoveryNotice, RootInfo, RunStateDto,
};
pub use update::{
    NoBrowser, NoReleases, ReleaseSource, UpdateConsent, UpdateDeps, UpdateNotice, UrlOpener,
};

use events::{ExportState, JobError, ProcessState};
use recent::RecentProjects;

/// Timings, injectable so tests do not wait minutes.
#[derive(Clone, Copy, Debug)]
pub struct Settings {
    /// Database snapshot period while processing.
    pub backup_interval: Duration,
    /// How long closing waits for the current photo to finish.
    pub shutdown_grace: Duration,
    /// Minimum gap between two progress events.
    pub progress_interval: Duration,
    /// How long one photo may take before the watchdog gives up on it (`None`: never).
    pub photo_timeout: Option<Duration>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            backup_interval: Duration::from_secs(10 * 60),
            shutdown_grace: Duration::from_secs(5),
            progress_interval: progress::PROGRESS_INTERVAL,
            photo_timeout: Some(lumen_core::processing::DEFAULT_PHOTO_TIMEOUT),
        }
    }
}

/// What a support report says about the app itself.
#[derive(Clone, Debug, Default)]
pub struct AppInfo {
    /// Application version.
    pub version: String,
    /// Operating system and architecture, in one short line.
    pub os: String,
}

/// What the service needs from the outside world.
pub struct Deps {
    pub sink: Arc<dyn EventSink>,
    pub engines: Arc<dyn EngineFactory>,
    pub keep_awake: Arc<dyn KeepAwake>,
    /// Shows the export folder in the file manager.
    pub opener: Arc<dyn FolderOpener>,
    /// Free space of a drive, for the safety copies.
    pub disk: Arc<dyn DiskSpace>,
    /// Version and system, for the support report.
    pub app: AppInfo,
    /// The recent-projects JSON file.
    pub recent_file: PathBuf,
    /// The optional update check: where releases are read, the browser, the saved answer.
    pub updates: UpdateDeps,
    pub settings: Settings,
}

struct Job {
    kind: JobKind,
    /// Pause/stop handle; only processing and export have one.
    control: Option<RunControl>,
    /// False while the models are still loading.
    engine_ready: bool,
    /// The engine in use, once the models are loaded.
    engine: Option<EngineInfo>,
}

#[derive(Default)]
struct State {
    project: Option<Arc<Project>>,
    job: Option<Job>,
    /// The project was repaired when it opened; kept until the person has seen the notice.
    recovery: Option<RecoveryNotice>,
    /// The last engine a run used, for the support report once the run is over.
    last_engine: Option<EngineInfo>,
}

pub(crate) struct Inner {
    deps: Deps,
    recent: RecentProjects,
    state: Mutex<State>,
    /// Signalled whenever the running job ends.
    idle: Condvar,
    /// Keeps a burst of thumbnail requests from decoding dozens of photos at once.
    thumb_gate: thumbs::Gate,
}

/// The application service. Cheap to clone; every clone shares the same state.
#[derive(Clone)]
pub struct AppService {
    inner: Arc<Inner>,
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

fn project_name(dir: &Path) -> String {
    let file = dir.file_name().map_or_else(
        || dir.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    match file.strip_suffix(".lumen") {
        Some(stem) if !stem.is_empty() => stem.to_owned(),
        _ => file,
    }
}

fn root_info(root: LibraryRoot) -> RootInfo {
    RootInfo {
        id: root.id.0,
        available: root.path.is_dir(),
        path: root.path.display().to_string(),
        label: root.label,
    }
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn emit(&self, event: AppEvent) {
        self.deps.sink.emit(event);
    }

    pub(crate) fn run_state(&self) -> RunStateDto {
        self.run_state_of(JobKind::Process)
    }

    /// State of the pausable job of this kind; idle when another job (or none) runs.
    pub(crate) fn run_state_of(&self, kind: JobKind) -> RunStateDto {
        match &self.lock().job {
            Some(Job {
                kind: running,
                control: Some(control),
                engine_ready,
                ..
            }) if *running == kind => match control.state() {
                RunState::Running if !engine_ready => RunStateDto::Starting,
                RunState::Running => RunStateDto::Running,
                RunState::Paused => RunStateDto::Paused,
                RunState::Stopping => RunStateDto::Stopping,
            },
            _ => RunStateDto::Idle,
        }
    }

    /// The job got past its preparation (an export has planned its files).
    pub(crate) fn mark_ready(&self) {
        if let Some(job) = self.lock().job.as_mut() {
            job.engine_ready = true;
        }
    }

    pub(crate) fn mark_engine_ready(&self, info: EngineInfo) {
        let mut st = self.lock();
        st.last_engine = Some(info.clone());
        if let Some(job) = st.job.as_mut() {
            job.engine_ready = true;
            job.engine = Some(info);
        }
    }

    /// The graphics card was given up on: the run continues on the processor.
    pub(crate) fn mark_engine_fallback(&self, reason: &str) {
        let mut st = self.lock();
        if let Some(job) = st.job.as_mut()
            && let Some(engine) = job.engine.as_mut()
        {
            engine.target = "cpu".to_owned();
            engine.fallback_reason = Some(reason.to_owned());
            let updated = engine.clone();
            st.last_engine = Some(updated);
        }
    }

    fn finish_job(&self) {
        self.lock().job = None;
        self.idle.notify_all();
    }

    /// Waits until no job runs; false on timeout.
    fn wait_idle(&self, timeout: Duration) -> bool {
        let guard = self.lock();
        let (_guard, result) = self
            .idle
            .wait_timeout_while(guard, timeout, |s| s.job.is_some())
            .unwrap_or_else(PoisonError::into_inner);
        !result.timed_out()
    }
}

/// Holds the job slot for a short synchronous operation.
struct InlineJob<'a>(&'a Inner);

impl Drop for InlineJob<'_> {
    fn drop(&mut self) {
        self.0.finish_job();
    }
}

impl AppService {
    pub fn new(deps: Deps) -> Self {
        let recent = RecentProjects::new(deps.recent_file.clone());
        Self {
            inner: Arc::new(Inner {
                deps,
                recent,
                state: Mutex::new(State::default()),
                idle: Condvar::new(),
                thumb_gate: thumbs::Gate::new(),
            }),
        }
    }

    // ---------------------------------------------------------------- projects

    /// Creates a project folder and opens it.
    pub fn create_project(&self, dir: &Path) -> Result<ProjectSummary, AppError> {
        self.close_project()?;
        let project = Project::create(dir)?;
        self.install(project)
    }

    /// Opens an existing project folder.
    pub fn open_project(&self, dir: &Path) -> Result<ProjectSummary, AppError> {
        if !dir.is_dir() {
            return Err(AppError::folder_not_found());
        }
        self.close_project()?;
        let project = Project::open(dir)?;
        self.install(project)
    }

    fn install(&self, project: Project) -> Result<ProjectSummary, AppError> {
        let project = Arc::new(project);
        self.inner
            .recent
            .touch(project.dir(), &project_name(project.dir()), now_secs());
        let recovery = project.recovery().map(support::notice_of);
        let summary = summarize(&project, recovery)?;
        let mut st = self.inner.lock();
        st.project = Some(project);
        st.recovery = recovery;
        st.last_engine = None;
        Ok(summary)
    }

    /// Closes the open project: stops processing, waits for the current photo, takes a
    /// final backup. A no-op when nothing is open. `busy` when a scan or enrollment is
    /// still finishing after the grace period.
    pub fn close_project(&self) -> Result<(), AppError> {
        if self.inner.lock().project.is_none() {
            return Ok(());
        }
        self.request_stop();
        if !self
            .inner
            .wait_idle(self.inner.deps.settings.shutdown_grace)
        {
            return Err(AppError::busy());
        }
        let project = self.take_project();
        if let Some(project) = project {
            self.backup_quietly(&project, "close");
            project.release();
        }
        Ok(())
    }

    /// Window is closing: stop gracefully, back up, and let go of the project. Never
    /// fails; a job that does not drain in time is left to die with the process (the
    /// database is crash-consistent).
    pub fn shutdown(&self) {
        self.request_stop();
        let _ = self
            .inner
            .wait_idle(self.inner.deps.settings.shutdown_grace);
        if let Some(project) = self.take_project() {
            self.backup_quietly(&project, "shutdown");
            project.release();
        }
    }

    /// Lets go of the open project (and of what was remembered about it).
    fn take_project(&self) -> Option<Arc<Project>> {
        let mut st = self.inner.lock();
        st.recovery = None;
        st.project.take()
    }

    /// A safety copy that may fail (no room, drive gone) without anybody being told: the data
    /// is crash-consistent either way.
    fn backup_quietly(&self, project: &Project, when: &str) {
        if let Err(e) = project.store().backup_now_with(&*self.inner.deps.disk) {
            eprintln!("lumen: backup on {when} failed: {e}");
        }
    }

    /// The recent projects, most recent first.
    pub fn recent_projects(&self) -> Vec<RecentProject> {
        self.inner.recent.list()
    }

    /// Counts and settings of the open project.
    pub fn project_summary(&self) -> Result<ProjectSummary, AppError> {
        let project = self.project()?;
        let recovery = self.inner.lock().recovery;
        summarize(&project, recovery)
    }

    fn project(&self) -> Result<Arc<Project>, AppError> {
        self.inner
            .lock()
            .project
            .clone()
            .ok_or_else(AppError::no_project)
    }

    // ------------------------------------------------------------------- roots

    /// The photo folders of the project.
    pub fn list_roots(&self) -> Result<Vec<RootInfo>, AppError> {
        Ok(self
            .project()?
            .store()
            .roots()?
            .into_iter()
            .map(root_info)
            .collect())
    }

    /// Registers a photo folder.
    pub fn add_root(&self, path: &Path) -> Result<RootInfo, AppError> {
        let project = self.project()?;
        let _slot = self.inline_job(JobKind::Scan)?;
        if !path.is_dir() {
            return Err(AppError::folder_not_found());
        }
        let path = std::path::absolute(path).map_err(|_| AppError::folder_not_found())?;
        let label = path
            .file_name()
            .map_or_else(|| "photos".to_owned(), |n| n.to_string_lossy().into_owned());
        let id = project.store().add_root(&path, &label)?;
        Ok(RootInfo {
            id: id.0,
            path: path.display().to_string(),
            label,
            available: true,
        })
    }

    /// Points a photo folder at its new location (drive letter changed, folder moved).
    pub fn remap_root(&self, id: i64, path: &Path) -> Result<(), AppError> {
        let project = self.project()?;
        let _slot = self.inline_job(JobKind::Scan)?;
        if !path.is_dir() {
            return Err(AppError::folder_not_found());
        }
        let path = std::path::absolute(path).map_err(|_| AppError::folder_not_found())?;
        project.store().remap_root(RootId(id), &path)?;
        Ok(())
    }

    /// Stops using a photo folder: forgets it and the photos found in it. The files on disk are
    /// never touched. Returns how many photos were forgotten.
    pub fn remove_root(&self, id: i64) -> Result<usize, AppError> {
        let project = self.project()?;
        let _slot = self.inline_job(JobKind::Scan)?;
        Ok(project.store().remove_root(RootId(id))?)
    }

    // -------------------------------------------------------------------- jobs

    /// Which job holds the slot right now, if any.
    pub fn current_job(&self) -> Option<JobKind> {
        self.inner.lock().job.as_ref().map(|j| j.kind)
    }

    /// The engine the running job uses; `None` until its models are loaded (and when no
    /// job needs one). Lets a reloaded window show it again.
    pub fn engine_status(&self) -> Option<EngineInfo> {
        self.inner
            .lock()
            .job
            .as_ref()
            .and_then(|j| j.engine.clone())
    }

    /// Reports `busy` early, so it wins over argument checks.
    fn ensure_idle(&self) -> Result<(), AppError> {
        if self.inner.lock().job.is_some() {
            return Err(AppError::busy());
        }
        Ok(())
    }

    fn inline_job(&self, kind: JobKind) -> Result<InlineJob<'_>, AppError> {
        let mut st = self.inner.lock();
        if st.job.is_some() {
            return Err(AppError::busy());
        }
        st.job = Some(Job {
            kind,
            control: None,
            engine_ready: true,
            engine: None,
        });
        Ok(InlineJob(&self.inner))
    }

    /// Claims the job slot and runs `body` on a background thread. `body` owns the
    /// project handle and must drop it before returning, so that the project lock is
    /// free by the time the slot is. The events it returns are sent after the slot is
    /// released, so a listener may start the next job at once.
    fn spawn_job(
        &self,
        kind: JobKind,
        control: Option<RunControl>,
        first_events: Vec<AppEvent>,
        body: impl FnOnce(&Arc<Inner>, Arc<Project>) -> Vec<AppEvent> + Send + 'static,
    ) -> Result<(), AppError> {
        let project = {
            let mut st = self.inner.lock();
            let project = st.project.clone().ok_or_else(AppError::no_project)?;
            if st.job.is_some() {
                return Err(AppError::busy());
            }
            st.job = Some(Job {
                kind,
                control,
                engine_ready: false,
                engine: None,
            });
            project
        };
        for event in first_events {
            self.inner.emit(event);
        }
        let inner = Arc::clone(&self.inner);
        let spawned = thread::Builder::new()
            .name(format!("lumen-{kind:?}").to_lowercase())
            .spawn(move || {
                let events = catch_unwind(AssertUnwindSafe(|| body(&inner, project)))
                    .unwrap_or_else(|_| {
                        eprintln!("lumen: the {kind:?} job panicked");
                        jobs::failure(kind, AppError::internal())
                    });
                inner.finish_job();
                for event in events {
                    inner.emit(event);
                }
            });
        if spawned.is_err() {
            self.inner.finish_job();
            return Err(AppError::internal());
        }
        Ok(())
    }

    /// Finds the photos under every folder and queues the new ones. Returns at once;
    /// progress arrives as `scan-progress` and `scan-finished`.
    pub fn scan(&self) -> Result<(), AppError> {
        let project = self.project()?;
        self.ensure_idle()?;
        if project.store().roots()?.is_empty() {
            return Err(AppError::no_photo_folders());
        }
        self.spawn_job(JobKind::Scan, None, vec![], jobs::scan)
    }

    /// Enrolls the people found in `<id>_<Name_Surname>` sub-folders of `dir`. Returns
    /// at once; progress arrives as `enroll-progress` and `enroll-finished`.
    pub fn enroll_folder(&self, dir: &Path) -> Result<(), AppError> {
        let project = self.project()?;
        self.ensure_idle()?;
        if !dir.is_dir() {
            return Err(AppError::folder_not_found());
        }
        let layout = lumen_ingest::enrollment_folder::list_person_folders(dir)?;
        if layout.people.is_empty() {
            return Err(AppError::no_people_folders());
        }
        people::keep_copies(project.dir(), &layout);
        self.spawn_job(JobKind::Enroll, None, vec![], move |inner, project| {
            jobs::enroll(inner, project, layout)
        })
    }

    /// Starts (or restarts) processing the pending photos. Returns at once.
    pub fn start_processing(&self, options: Option<EngineOptions>) -> Result<(), AppError> {
        let project = self.project()?;
        self.ensure_idle()?;
        if project.store().roots()?.is_empty() {
            return Err(AppError::no_photo_folders());
        }
        let control = RunControl::new();
        let worker_control = control.clone();
        self.spawn_job(
            JobKind::Process,
            Some(control),
            vec![AppEvent::ProcessState(ProcessState {
                state: RunStateDto::Starting,
            })],
            move |inner, project| {
                jobs::process(inner, project, &worker_control, options.unwrap_or_default())
            },
        )
    }

    /// Pauses, resumes or stops the running job of `kind`, and reports its new state.
    fn with_control(&self, kind: JobKind, f: impl FnOnce(&RunControl)) -> Result<(), AppError> {
        match &self.inner.lock().job {
            Some(Job {
                kind: running,
                control: Some(control),
                ..
            }) if *running == kind => f(control),
            _ => return Err(AppError::not_running()),
        }
        let state = self.inner.run_state_of(kind);
        self.inner.emit(match kind {
            JobKind::Export => AppEvent::ExportState(ExportState { state }),
            _ => AppEvent::ProcessState(ProcessState { state }),
        });
        Ok(())
    }

    /// No new photos are started; the one in flight finishes.
    pub fn pause_processing(&self) -> Result<(), AppError> {
        self.with_control(JobKind::Process, RunControl::pause)
    }

    /// Continues after a pause.
    pub fn resume_processing(&self) -> Result<(), AppError> {
        self.with_control(JobKind::Process, RunControl::resume)
    }

    /// Stops after the photo in flight; what is done stays done.
    pub fn stop_processing(&self) -> Result<(), AppError> {
        self.with_control(JobKind::Process, RunControl::stop)
    }

    /// Asks a running processing or export job to stop (no error when there is none).
    fn request_stop(&self) {
        let _ = self.stop_processing();
        let _ = self.stop_export();
    }

    /// State of the processing run.
    pub fn run_state(&self) -> RunStateDto {
        self.inner.run_state()
    }

    /// Re-runs matching over the stored faces with the project's own strictness (or the
    /// standard one until it was adjusted).
    pub fn run_match(&self) -> Result<MatchSummary, AppError> {
        let project = self.project()?;
        let _slot = self.inline_job(JobKind::Match)?;
        self.rematch_now(&project)
    }

    /// Matching proper, for callers that already hold the job slot.
    fn rematch_now(&self, project: &Project) -> Result<MatchSummary, AppError> {
        let store = project.store();
        let policy = effective_policy(store, store.active_model()?.as_deref())?;
        Ok(rematch(store, &policy)?.into())
    }
}

fn summarize(
    project: &Project,
    recovery: Option<RecoveryNotice>,
) -> Result<ProjectSummary, AppError> {
    let store = project.store();
    Ok(ProjectSummary {
        name: project_name(project.dir()),
        dir: project.dir().display().to_string(),
        counts: store.counts()?.into(),
        people_count: store.people()?.len(),
        decisions: store.decision_counts()?.into(),
        active_model: store.active_model()?,
        roots: store.roots()?.into_iter().map(root_info).collect(),
        recovery,
    })
}

impl From<JobError> for AppEvent {
    fn from(e: JobError) -> Self {
        Self::JobError(e)
    }
}
