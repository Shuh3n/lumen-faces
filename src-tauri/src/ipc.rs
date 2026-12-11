//! The Tauri driving adapter: commands, event forwarding and the typed bindings.
//!
//! Commands are thin: they hand the work to [`AppService`] on a blocking thread and
//! return its [`AppError`]. `tauri-specta` turns the signatures into
//! `ui/src/bindings.ts`.

use std::path::{Path, PathBuf};

use tauri::{AppHandle, Manager, State};
use tauri_specta::{Builder, ErrorHandlingMode, Event, collect_commands, collect_events};

use crate::service::events::{
    BackupWarning, EngineFallback, EngineReady, EnrollFinished, EnrollProgress, ExportFinished,
    ExportProgress, ExportState, JobError, ProcessFinished, ProcessProgress, ProcessState,
    RootUnavailable, ScanFinished, ScanProgress,
};
use crate::service::types::{
    CalibrationDto, DeletedPersonDto, ExportOptionsDto, ExportPreviewDto, FaceDecision,
    GalleryPageDto, LastExportDto, NamedPersonDto, PersonDto, PersonPhotosDto, PurgeSummaryDto,
    ReviewPageDto, UndoResultDto, UnnamedPeopleDto,
};
use crate::service::{
    AppError, AppEvent, AppService, EngineInfo, EngineOptions, EventSink, JobKind, MatchSummary,
    ProjectSummary, RecentProject, RootInfo, RunStateDto, UpdateConsent, UpdateNotice,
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
    ExportProgress => "export-progress",
    ExportState => "export-state",
    ExportFinished => "export-finished",
    JobError => "job-error",
    RootUnavailable => "root-unavailable",
    BackupWarning => "backup-warning",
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
            AppEvent::ExportProgress(p) => p.emit(&self.app),
            AppEvent::ExportState(p) => p.emit(&self.app),
            AppEvent::ExportFinished(p) => p.emit(&self.app),
            AppEvent::JobError(p) => p.emit(&self.app),
            AppEvent::RootUnavailable(p) => p.emit(&self.app),
            AppEvent::BackupWarning(p) => p.emit(&self.app),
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
async fn remove_root(service: State<'_, AppService>, id: i64) -> Result<(), AppError> {
    blocking(&service, move |s| s.remove_root(id).map(|_| ())).await
}

#[tauri::command]
async fn scan(service: State<'_, AppService>) -> Result<(), AppError> {
    blocking(&service, AppService::scan).await
}

#[tauri::command]
async fn add_person(
    service: State<'_, AppService>,
    name: String,
    images: Vec<String>,
) -> Result<(), AppError> {
    blocking(&service, move |s| {
        let images: Vec<std::path::PathBuf> = images.into_iter().map(Into::into).collect();
        s.add_person(&name, &images)
    })
    .await
}

#[tauri::command]
async fn people_photos(service: State<'_, AppService>) -> Result<Vec<PersonPhotosDto>, AppError> {
    blocking(&service, AppService::people_photos).await
}

#[tauri::command]
async fn update_person_photos(
    service: State<'_, AppService>,
    name: String,
    add: Vec<String>,
    remove: Vec<String>,
) -> Result<(), AppError> {
    blocking(&service, move |s| {
        let add: Vec<PathBuf> = add.into_iter().map(PathBuf::from).collect();
        let remove: Vec<PathBuf> = remove.into_iter().map(PathBuf::from).collect();
        s.update_person_photos(&name, &add, &remove)
    })
    .await
}

#[tauri::command]
async fn preview_image(
    service: State<'_, AppService>,
    path: String,
    long_side: u32,
) -> Result<String, AppError> {
    blocking(&service, move |s| {
        s.preview_image(Path::new(&path), long_side)
    })
    .await
}

#[tauri::command]
async fn open_project_folder(service: State<'_, AppService>) -> Result<(), AppError> {
    blocking(&service, AppService::open_project_folder).await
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

#[tauri::command]
async fn review_queue(
    service: State<'_, AppService>,
    include_unknown: bool,
    offset: usize,
    limit: usize,
) -> Result<ReviewPageDto, AppError> {
    blocking(&service, move |s| {
        s.review_queue(include_unknown, offset, limit)
    })
    .await
}

/// Returns how many answers can now be undone.
#[tauri::command]
async fn decide_face(
    service: State<'_, AppService>,
    face_id: i64,
    decision: FaceDecision,
) -> Result<usize, AppError> {
    blocking(&service, move |s| s.decide_face(face_id, decision)).await
}

#[tauri::command]
async fn undo_decisions(
    service: State<'_, AppService>,
    n: usize,
) -> Result<UndoResultDto, AppError> {
    blocking(&service, move |s| s.undo_decisions(n)).await
}

#[tauri::command]
async fn people_list(service: State<'_, AppService>) -> Result<Vec<PersonDto>, AppError> {
    blocking(&service, AppService::people_list).await
}

#[tauri::command]
async fn unnamed_people(service: State<'_, AppService>) -> Result<UnnamedPeopleDto, AppError> {
    blocking(&service, AppService::unnamed_people).await
}

#[tauri::command]
async fn name_unnamed_person(
    service: State<'_, AppService>,
    key: i64,
    name: String,
) -> Result<NamedPersonDto, AppError> {
    blocking(&service, move |s| s.name_unnamed_person(key, &name)).await
}

#[tauri::command]
async fn person_gallery(
    service: State<'_, AppService>,
    person_id: i64,
    offset: usize,
    limit: usize,
) -> Result<GalleryPageDto, AppError> {
    blocking(&service, move |s| {
        s.person_gallery(person_id, offset, limit)
    })
    .await
}

#[tauri::command]
async fn calibration_suggestion(
    service: State<'_, AppService>,
) -> Result<CalibrationDto, AppError> {
    blocking(&service, AppService::calibration_suggestion).await
}

#[tauri::command]
async fn apply_calibration(service: State<'_, AppService>) -> Result<MatchSummary, AppError> {
    blocking(&service, AppService::apply_calibration).await
}

#[tauri::command]
async fn reset_calibration(service: State<'_, AppService>) -> Result<MatchSummary, AppError> {
    blocking(&service, AppService::reset_calibration).await
}

#[tauri::command]
async fn export_preview(
    service: State<'_, AppService>,
    options: ExportOptionsDto,
) -> Result<ExportPreviewDto, AppError> {
    blocking(&service, move |s| s.export_preview(&options)).await
}

#[tauri::command]
async fn start_export(
    service: State<'_, AppService>,
    out_dir: String,
    options: ExportOptionsDto,
) -> Result<(), AppError> {
    blocking(&service, move |s| {
        s.start_export(Path::new(&out_dir), options)
    })
    .await
}

#[tauri::command]
async fn pause_export(service: State<'_, AppService>) -> Result<(), AppError> {
    blocking(&service, AppService::pause_export).await
}

#[tauri::command]
async fn resume_export(service: State<'_, AppService>) -> Result<(), AppError> {
    blocking(&service, AppService::resume_export).await
}

#[tauri::command]
async fn stop_export(service: State<'_, AppService>) -> Result<(), AppError> {
    blocking(&service, AppService::stop_export).await
}

#[tauri::command]
async fn export_state(service: State<'_, AppService>) -> Result<RunStateDto, AppError> {
    blocking(&service, |s| Ok(s.export_state())).await
}

#[tauri::command]
async fn last_export(service: State<'_, AppService>) -> Result<Option<LastExportDto>, AppError> {
    blocking(&service, AppService::last_export).await
}

/// Shows a folder of the last export in the file manager; refuses any other folder.
#[tauri::command]
async fn open_folder(service: State<'_, AppService>, path: String) -> Result<(), AppError> {
    blocking(&service, move |s| s.open_folder(Path::new(&path))).await
}

/// Forgets every face found in the photos and every reference photo; see `AppService`.
#[tauri::command]
async fn purge_biometrics(service: State<'_, AppService>) -> Result<PurgeSummaryDto, AppError> {
    blocking(&service, AppService::purge_biometrics).await
}

/// Removes one person and sorts the faces again.
#[tauri::command]
async fn delete_person(
    service: State<'_, AppService>,
    person_id: i64,
) -> Result<DeletedPersonDto, AppError> {
    blocking(&service, move |s| s.delete_person(person_id)).await
}

/// Writes the support report to the `.zip` the person chose in the save dialog.
#[tauri::command]
async fn save_diagnostics(service: State<'_, AppService>, path: String) -> Result<(), AppError> {
    blocking(&service, move |s| s.save_diagnostics(Path::new(&path))).await
}

/// The person has read the "your project was repaired" notice.
#[tauri::command]
async fn dismiss_recovery_notice(service: State<'_, AppService>) -> Result<(), AppError> {
    blocking(&service, |s| {
        s.dismiss_recovery_notice();
        Ok(())
    })
    .await
}

/// What the person answered about checking for new versions (`unanswered` before the first answer).
#[tauri::command]
async fn update_consent(service: State<'_, AppService>) -> Result<UpdateConsent, AppError> {
    blocking(&service, |s| Ok(s.update_consent())).await
}

/// Saves the answer: `true` checks for new versions at startup, `false` never does.
#[tauri::command]
async fn set_update_consent(service: State<'_, AppService>, enabled: bool) -> Result<(), AppError> {
    blocking(&service, move |s| s.set_update_consent(enabled)).await
}

/// Looks for a newer version. Always succeeds: with no consent, no connection or nothing new, the
/// answer is `null`.
#[tauri::command]
async fn check_for_update(
    service: State<'_, AppService>,
) -> Result<Option<UpdateNotice>, AppError> {
    blocking(&service, |s| Ok(s.check_for_update())).await
}

/// Opens the download page in the browser. Takes no address: the page is fixed in Rust.
#[tauri::command]
async fn open_download_page(service: State<'_, AppService>) -> Result<(), AppError> {
    blocking(&service, AppService::open_download_page).await
}

/// Answers a `lumen-thumb` request on a blocking thread: building a thumbnail decodes a photo.
pub fn answer_thumbnail_request(
    app: AppHandle,
    path: String,
    respond: impl FnOnce(tauri::http::Response<Vec<u8>>) + Send + 'static,
) {
    tauri::async_runtime::spawn_blocking(move || {
        let served = match app.try_state::<AppService>() {
            Some(service) => service.serve_thumbnail(&path),
            None => crate::service::thumbs::ThumbResponse::not_found(),
        };
        let response = tauri::http::Response::builder()
            .status(served.status)
            .header("Content-Type", served.content_type)
            // Only found images may be reused; ids repeat from project to project, and a
            // missing photo may come back when the drive is plugged in.
            .header(
                "Cache-Control",
                if served.status == 200 {
                    "private, max-age=31536000, immutable"
                } else {
                    "no-store"
                },
            )
            .header("X-Content-Type-Options", "nosniff")
            .body(served.body)
            .unwrap_or_else(|_| tauri::http::Response::new(Vec::new()));
        respond(response);
    });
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
            remove_root,
            scan,
            enroll_folder,
            add_person,
            people_photos,
            update_person_photos,
            preview_image,
            open_project_folder,
            start_processing,
            pause_processing,
            resume_processing,
            stop_processing,
            run_state,
            current_job,
            engine_status,
            run_match,
            review_queue,
            decide_face,
            undo_decisions,
            people_list,
            unnamed_people,
            name_unnamed_person,
            person_gallery,
            calibration_suggestion,
            apply_calibration,
            reset_calibration,
            export_preview,
            start_export,
            pause_export,
            resume_export,
            stop_export,
            export_state,
            last_export,
            open_folder,
            purge_biometrics,
            delete_person,
            save_diagnostics,
            dismiss_recovery_notice,
            update_consent,
            set_update_consent,
            check_for_update,
            open_download_page,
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
            ExportProgress,
            ExportState,
            ExportFinished,
            JobError,
            RootUnavailable,
            BackupWarning,
        ])
        // Failures come back as a typed `{ status: "error", error: AppError }`.
        .error_handling(ErrorHandlingMode::Result)
        // Counts and ids are far below 2^53.
        .dangerously_cast_bigints_to_number()
        // One TypeScript type per Rust type (no `_Serialize` / `_Deserialize` twins).
        .disable_serde_phases()
}

/// Writes the TypeScript bindings. Only debug builds and tests regenerate them.
#[cfg(any(debug_assertions, test))]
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
        assert_eq!(<ExportProgress as Event>::NAME, "export-progress");
        assert_eq!(<ExportState as Event>::NAME, "export-state");
        assert_eq!(<ExportFinished as Event>::NAME, "export-finished");
        assert_eq!(<JobError as Event>::NAME, "job-error");
        assert_eq!(<RootUnavailable as Event>::NAME, "root-unavailable");
        assert_eq!(<BackupWarning as Event>::NAME, "backup-warning");
    }
}
