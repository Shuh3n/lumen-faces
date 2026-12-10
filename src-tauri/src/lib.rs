//! Lumen Faces desktop app: a Tauri shell over [`service::AppService`].

mod adapters;
mod ipc;
pub mod service;

use std::path::PathBuf;
use std::sync::Arc;

use tauri::{Manager, WindowEvent};

use crate::adapters::{
    GithubReleases, OnnxEngineFactory, SystemBrowser, SystemFolderOpener, SystemKeepAwake,
};
use crate::ipc::TauriSink;
use crate::service::lifecycle::{CloseGate, WindowControls, bring_to_front, drain_then};
use crate::service::{AppInfo, AppService, Deps, Settings, UpdateDeps};

/// The real main window, for [`bring_to_front`].
struct MainWindow(tauri::WebviewWindow);

impl WindowControls for MainWindow {
    fn unminimize(&self) {
        let _ = self.0.unminimize();
    }

    fn show(&self) {
        let _ = self.0.show();
    }

    fn focus(&self) {
        let _ = self.0.set_focus();
    }
}

fn focus_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        bring_to_front(&MainWindow(window));
    }
}

fn build_service(app: &tauri::App) -> Result<AppService, Box<dyn std::error::Error>> {
    let config_dir: PathBuf = app.path().app_config_dir()?;
    Ok(AppService::new(Deps {
        sink: Arc::new(TauriSink::new(app.handle().clone())),
        engines: Arc::new(OnnxEngineFactory {
            resource_dir: app.path().resource_dir().ok(),
        }),
        keep_awake: Arc::new(SystemKeepAwake),
        opener: Arc::new(SystemFolderOpener),
        disk: Arc::new(lumen_store::SystemDisk),
        app: AppInfo {
            version: env!("CARGO_PKG_VERSION").to_owned(),
            os: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        },
        recent_file: config_dir.join("recent-projects.json"),
        updates: UpdateDeps {
            source: Arc::new(GithubReleases::new(env!("CARGO_PKG_VERSION"))),
            browser: Arc::new(SystemBrowser),
            consent_file: config_dir.join("update-check.json"),
        },
        settings: Settings::default(),
    }))
}

/// Closing the window while photos are processed: stop gracefully, back up, then exit.
fn on_window_event(window: &tauri::Window, event: &WindowEvent) {
    let WindowEvent::CloseRequested { api, .. } = event else {
        return;
    };
    api.prevent_close();
    let app = window.app_handle().clone();
    if !app.state::<CloseGate>().begin() {
        return;
    }
    // Looks closed at once; the drain (a few seconds at most) happens behind it.
    let _ = window.hide();
    let service = app.state::<AppService>().inner().clone();
    std::thread::spawn(move || drain_then(&service, || app.exit(0)));
}

pub fn run() {
    let builder = ipc::builder();
    #[cfg(debug_assertions)]
    {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui/src/bindings.ts");
        if let Err(e) = ipc::export_bindings(&builder, &path) {
            eprintln!("lumen: could not write the typed bindings: {e}");
        }
    }

    tauri::Builder::default()
        // Must be the first plugin: a second launch focuses the running window.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            focus_main_window(app);
        }))
        .plugin(tauri_plugin_dialog::init())
        // `lumen-thumb`: face and photo thumbnails for <img> (see service::thumbs). On Windows
        // the webview reaches it as http://lumen-thumb.localhost/<kind>/<id>.
        .register_asynchronous_uri_scheme_protocol(
            service::thumbs::SCHEME,
            |ctx, request, responder| {
                ipc::answer_thumbnail_request(
                    ctx.app_handle().clone(),
                    request.uri().path().to_owned(),
                    move |response| responder.respond(response),
                );
            },
        )
        .invoke_handler(builder.invoke_handler())
        .setup(move |app| {
            builder.mount_events(app)?;
            app.manage(build_service(app)?);
            app.manage(CloseGate::default());
            Ok(())
        })
        .on_window_event(on_window_event)
        .run(tauri::generate_context!())
        .expect("error while running Lumen Faces");
}
