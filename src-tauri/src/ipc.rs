//! The Tauri driving adapter: commands, event forwarding and the typed bindings.
//!
//! Commands are thin: they hand the work to [`AppService`] on a blocking thread and
//! return its [`AppError`]. `tauri-specta` turns the signatures into
//! `ui/src/bindings.ts`.

use std::path::Path;

use tauri::{AppHandle, State};
use tauri_specta::{Builder, ErrorHandlingMode, Event, collect_commands, collect_events};

use crate::service::events::{
    EngineFallback, EngineReady, EnrollFinished, EnrollProgress, JobError, ProcessFinished,
    ProcessProgress, ProcessState, ScanFinished, ScanProgress,
};
use crate::service::{
    AppError, AppEvent, AppService, EngineInfo, EngineOptions, EventSink, JobKind, MatchSummary,
    ProjectSummary, RecentProject, RootInfo, RunStateDto,
};

/// Declares the wire name of each event payload (kebab-case, as in the spec).
macro_rules! named_events {
    ($($ty:ty => $name:literal),* $(,)?) => {
        $(impl Event for $ty {
            const NAME: &'static str = $name;
        })*
    };
}

named_events! {
    ScanProgress => "scan-progress",
    ScanFinished => "scan-finished",
    EnrollProgress => "enroll-progress",
    EnrollFinished => "enroll-finished",
    EngineReady => "engine-ready",
    ProcessProgress => "process-progress",
    ProcessState => "process-state",
    EngineFallback => "engine-fallback",
    ProcessFinished => "process-finished",
    JobError => "job-error",
}

/// Forwards service events to the window.
pub struct TauriSink {
    app: AppHandle,
}

impl TauriSink {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }
}

impl EventSink for TauriSink {
    fn emit(&self, event: AppEvent) {
        let sent = match event {
            AppEvent::ScanProgress(p) => p.emit(&self.app),
            AppEvent::ScanFinished(p) => p.emit(&self.app),
            AppEvent::EnrollProgress(p) => p.emit(&self.app),
            AppEvent::EnrollFinished(p) => p.emit(&self.app),
            AppEvent::EngineReady(p) => p.emit(&self.app),
            AppEvent::ProcessProgress(p) => p.emit(&self.app),
            AppEvent::ProcessState(p) => p.emit(&self.app),
            AppEvent::EngineFallback(p) => p.emit(&self.app),
            AppEvent::ProcessFinished(p) => p.emit(&self.app),
            AppEvent::JobError(p) => p.emit(&self.app),
        };
        if let Err(e) = sent {
            eprintln!("lumen: could not send an event to the window: {e}");
        }
    }
}

/// Runs a service call on a blocking thread, so slow calls never freeze the window.
async fn blocking<T: Send + 'static>(
    service: &AppService,
    call: impl FnOnce(&AppService) -> Result<T, AppError> + Send + 'static,
) -> Result<T, AppError> {
    let service = service.clone();
    tauri::async_runtime::spawn_blocking(move || call(&service))
        .await
        .map_err(|_| AppError::internal())?
}

#[tauri::command]
async fn create_project(
    service: State<'_, AppService>,
    dir: String,
) -> Result<ProjectSummary, AppError> {
    blocking(&service, move |s| s.create_project(Path::new(&dir))).await
}

#[tauri::command]
async fn open_project(
    service: State<'_, AppService>,
    dir: String,
) -> Result<ProjectSummary, AppError> {
    blocking(&service, move |s| s.open_project(Path::new(&dir))).await
}

#[tauri::command]
async fn close_project(service: State<'_, AppService>) -> Result<(), AppError> {
    blocking(&service, AppService::close_project).await
}

#[tauri::command]
async fn recent_projects(service: State<'_, AppService>) -> Result<Vec<RecentProject>, AppError> {
    blocking(&service, |s| Ok(s.recent_projects())).await
}

#[tauri::command]
async fn project_summary(service: State<'_, AppService>) -> Result<ProjectSummary, AppError> {
    blocking(&service, AppService::project_summary).await
}

#[tauri::command]
async fn list_roots(service: State<'_, AppService>) -> Result<Vec<RootInfo>, AppError> {
    blocking(&service, AppService::list_roots).await
}

#[tauri::command]
async fn add_root(service: State<'_, AppService>, path: String) -> Result<RootInfo, AppError> {
    blocking(&service, move |s| s.add_root(Path::new(&path))).await
}

#[tauri::command]
async fn remap_root(service: State<'_, AppService>, id: i64, path: String) -> Result<(), AppError> {
    blocking(&service, move |s| s.remap_root(id, Path::new(&path))).await
}

#[tauri::command]
async fn scan(service: State<'_, AppService>) -> Result<(), AppError> {
    blocking(&service, AppService::scan).await
}

#[tauri::command]
async fn enroll_folder(service: State<'_, AppService>, path: String) -> Result<(), AppError> {
    blocking(&service, move |s| s.enroll_folder(Path::new(&path))).await
}

#[tauri::command]
async fn start_processing(
    service: State<'_, AppService>,
    options: Option<EngineOptions>,
) -> Result<(), AppError> {
    blocking(&service, move |s| s.start_processing(options)).await
}

#[tauri::command]
async fn pause_processing(service: State<'_, AppService>) -> Result<(), AppError> {
    blocking(&service, AppService::pause_processing).await
}

#[tauri::command]
async fn resume_processing(service: State<'_, AppService>) -> Result<(), AppError> {
    blocking(&service, AppService::resume_processing).await
}

#[tauri::command]
async fn stop_processing(service: State<'_, AppService>) -> Result<(), AppError> {
    blocking(&service, AppService::stop_processing).await
}

#[tauri::command]
async fn run_state(service: State<'_, AppService>) -> Result<RunStateDto, AppError> {
    blocking(&service, |s| Ok(s.run_state())).await
}

#[tauri::command]
async fn current_job(service: State<'_, AppService>) -> Result<Option<JobKind>, AppError> {
    blocking(&service, |s| Ok(s.current_job())).await
}

#[tauri::command]
async fn engine_status(service: State<'_, AppService>) -> Result<Option<EngineInfo>, AppError> {
    blocking(&service, |s| Ok(s.engine_status())).await
}

#[tauri::command]
async fn run_match(service: State<'_, AppService>) -> Result<MatchSummary, AppError> {
    blocking(&service, AppService::run_match).await
}

/// Commands and events with their TypeScript types.
pub fn builder() -> Builder<tauri::Wry> {
    Builder::<tauri::Wry>::new()
        .commands(collect_commands![
            create_project,
            open_project,
            close_project,
            recent_projects,
            project_summary,
            list_roots,
            add_root,
            remap_root,
            scan,
            enroll_folder,
            start_processing,
            pause_processing,
            resume_processing,
            stop_processing,
            run_state,
            current_job,
            engine_status,
            run_match,
        ])
        .events(collect_events![
            ScanProgress,
            ScanFinished,
            EnrollProgress,
            EnrollFinished,
            EngineReady,
            ProcessProgress,
            ProcessState,
            EngineFallback,
            ProcessFinished,
            JobError,
        ])
        // Failures come back as a typed `{ status: "error", error: AppError }`.
        .error_handling(ErrorHandlingMode::Result)
        // Counts and ids are far below 2^53.
        .dangerously_cast_bigints_to_number()
        // One TypeScript type per Rust type (no `_Serialize` / `_Deserialize` twins).
        .disable_serde_phases()
}

/// Writes the TypeScript bindings.
pub fn export_bindings(builder: &Builder<tauri::Wry>, path: &Path) -> Result<(), String> {
    builder
        .export(specta_typescript::Typescript::default(), path)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bindings_path() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui/src/bindings.ts")
    }

    /// Fails when `ui/src/bindings.ts` is out of date with the Rust types. Regenerate
    /// with `UPDATE_BINDINGS=1 cargo test -p lumen-app bindings`.
    #[test]
    fn typed_bindings_match_the_committed_file() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let fresh_path = tmp.path().join("bindings.ts");
        export_bindings(&builder(), &fresh_path).expect("export");
        let fresh = std::fs::read_to_string(&fresh_path).expect("read fresh");
        if std::env::var_os("UPDATE_BINDINGS").is_some() {
            std::fs::write(bindings_path(), &fresh).expect("update bindings");
            return;
        }
        let committed = std::fs::read_to_string(bindings_path()).unwrap_or_default();
        assert_eq!(
            fresh.replace("\r\n", "\n"),
            committed.replace("\r\n", "\n"),
            "ui/src/bindings.ts is stale: run `UPDATE_BINDINGS=1 cargo test -p lumen-app bindings`"
        );
    }

    #[test]
    fn events_use_the_documented_names() {
        assert_eq!(<ScanProgress as Event>::NAME, "scan-progress");
        assert_eq!(<ScanFinished as Event>::NAME, "scan-finished");
        assert_eq!(<EnrollProgress as Event>::NAME, "enroll-progress");
        assert_eq!(<EnrollFinished as Event>::NAME, "enroll-finished");
        assert_eq!(<EngineReady as Event>::NAME, "engine-ready");
        assert_eq!(<ProcessProgress as Event>::NAME, "process-progress");
        assert_eq!(<ProcessState as Event>::NAME, "process-state");
        assert_eq!(<EngineFallback as Event>::NAME, "engine-fallback");
        assert_eq!(<ProcessFinished as Event>::NAME, "process-finished");
        assert_eq!(<JobError as Event>::NAME, "job-error");
    }
}
