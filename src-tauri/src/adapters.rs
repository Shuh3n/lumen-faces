//! Adapters the service is wired to in the real app: the ONNX engine and the Windows
//! "stay awake" request.

use std::path::{Path, PathBuf};
use std::process::Command;

use lumen_engine::engine::YUNET_FILE;
use lumen_engine::{EngineConfig, ExecutionTarget, OnnxFaceEngine, Recognizer};

use crate::service::models::{dev_repo_models_dir, resolve_models_dir};
use crate::service::types::{EnginePreference, RecognizerChoice};
use crate::service::update::LATEST_RELEASE_URL;
use crate::service::{
    AppError, BuiltEngine, EngineFactory, EngineOptions, FolderOpener, KeepAwake, ReleaseSource,
    UrlOpener,
};

/// Loads YuNet + AuraFace/SFace through ONNX Runtime.
pub struct OnnxEngineFactory {
    /// The app's resource folder (the installed models live in `models/` inside it).
    pub resource_dir: Option<PathBuf>,
}

fn recognizer(choice: RecognizerChoice) -> Recognizer {
    match choice {
        RecognizerChoice::Auraface => Recognizer::AuraFace,
        RecognizerChoice::AurafaceFp16 => Recognizer::AuraFaceFp16,
        RecognizerChoice::Sface => Recognizer::SFace,
    }
}

fn target(choice: EnginePreference) -> ExecutionTarget {
    match choice {
        EnginePreference::Auto => ExecutionTarget::Auto,
        EnginePreference::Cpu => ExecutionTarget::Cpu,
        EnginePreference::Dml => ExecutionTarget::DirectMl,
    }
}

impl EngineFactory for OnnxEngineFactory {
    fn build(&self, options: &EngineOptions) -> Result<BuiltEngine, AppError> {
        let dir = resolve_models_dir(
            std::env::var_os("LUMEN_MODELS_DIR").map(PathBuf::from),
            self.resource_dir.as_deref(),
            dev_repo_models_dir(),
        )
        .ok_or_else(AppError::models_missing)?;

        let mut config = EngineConfig::new(&dir);
        config.recognizer = recognizer(options.recognizer.unwrap_or_default());
        config.target = target(options.ep.unwrap_or_default());
        if options.low_power.unwrap_or(false) {
            let logical = std::thread::available_parallelism().map_or(2, usize::from);
            config.cpu_threads = Some((logical / 2).max(1));
        }
        if !dir.join(YUNET_FILE).is_file() || !dir.join(config.recognizer.file_name()).is_file() {
            eprintln!("lumen: model files missing in {}", dir.display());
            return Err(AppError::models_missing());
        }
        let engine = OnnxFaceEngine::new(config).map_err(|e| {
            eprintln!("lumen: cannot load the face models: {e}");
            AppError::engine_failed()
        })?;
        Ok(BuiltEngine {
            target: engine.active_target().label().to_owned(),
            fallback_reason: engine.fallback_reason().map(str::to_owned),
            engine: Box::new(engine),
        })
    }
}

/// Asks Windows not to sleep while the guard lives (`SetThreadExecutionState` is
/// per thread, so a dedicated thread holds it).
pub struct SystemKeepAwake;

impl KeepAwake for SystemKeepAwake {
    #[cfg(windows)]
    fn hold(&self) -> Box<dyn Send> {
        use std::sync::mpsc;

        use windows_sys::Win32::System::Power::{
            ES_CONTINUOUS, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
        };

        let (release, released) = mpsc::channel::<()>();
        let spawned = std::thread::Builder::new()
            .name("lumen-keep-awake".to_owned())
            .spawn(move || {
                // SAFETY: plain Win32 call with documented flags, no pointers involved.
                unsafe {
                    SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED);
                }
                // Returns when the guard (the sender) is dropped.
                let _ = released.recv();
                // SAFETY: as above; clears the request made by this same thread.
                unsafe {
                    SetThreadExecutionState(ES_CONTINUOUS);
                }
            });
        if spawned.is_err() {
            eprintln!("lumen: could not start the keep-awake thread");
        }
        Box::new(release)
    }

    #[cfg(not(windows))]
    fn hold(&self) -> Box<dyn Send> {
        Box::new(())
    }
}

/// Shows a folder in the system's file manager (File Explorer on Windows).
///
/// The service has already checked that the folder is one of Lumen's own exports. The path is
/// handed over as a single argument, never through a shell, and as a plain absolute path so
/// it can not be read as an option.
pub struct SystemFolderOpener;

/// `\\?\C:\x` (what canonicalizing gives on Windows) as `C:\x`: Explorer does not like the prefix.
fn plain_path(dir: &Path) -> PathBuf {
    let text = dir.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    match text.strip_prefix(r"\\?\") {
        Some(rest) => PathBuf::from(rest),
        None => dir.to_owned(),
    }
}

impl FolderOpener for SystemFolderOpener {
    fn open(&self, dir: &Path) -> Result<(), AppError> {
        let program = if cfg!(windows) {
            "explorer"
        } else if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        let mut child = Command::new(program)
            .arg(plain_path(dir))
            .spawn()
            .map_err(|e| {
                eprintln!("lumen: could not open a folder: {e}");
                AppError::cannot_open_folder()
            })?;
        // Explorer reports failure with a non-zero code even when it worked: only reap it.
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    }
}

/// Reads the latest release from GitHub: one HTTPS GET with a short timeout and a generic
/// `User-Agent`. It sends nothing about the person, the photos or the projects.
pub struct GithubReleases {
    agent: ureq::Agent,
}

/// Longest answer read; a release record is a few kilobytes.
const MAX_RELEASE_BYTES: u64 = 1_000_000;

impl GithubReleases {
    pub fn new(app_version: &str) -> Self {
        use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(std::time::Duration::from_secs(8)))
            .user_agent(format!("LumenFaces/{app_version}"))
            // The system certificate store (Windows Schannel); no bundled list of root certificates.
            .tls_config(
                TlsConfig::builder()
                    .provider(TlsProvider::NativeTls)
                    .root_certs(RootCerts::PlatformVerifier)
                    .build(),
            )
            .build()
            .new_agent();
        Self { agent }
    }
}

impl ReleaseSource for GithubReleases {
    fn latest_release(&self) -> Option<String> {
        let mut response = self
            .agent
            .get(LATEST_RELEASE_URL)
            .header("Accept", "application/vnd.github+json")
            .call()
            .ok()?;
        response
            .body_mut()
            .with_config()
            .limit(MAX_RELEASE_BYTES)
            .read_to_string()
            .ok()
    }
}

/// Opens a web address in the default browser.
///
/// Windows uses `ShellExecuteW` directly: the address goes in as one argument, never through a
/// shell. Only `https://` addresses are accepted, so it can never launch a program or a file.
pub struct SystemBrowser;

impl UrlOpener for SystemBrowser {
    fn open(&self, url: &str) -> Result<(), AppError> {
        if !url.starts_with("https://") {
            return Err(AppError::cannot_open_page());
        }
        open_in_browser(url).map_err(|()| {
            eprintln!("lumen: could not open the browser");
            AppError::cannot_open_page()
        })
    }
}

#[cfg(windows)]
fn open_in_browser(url: &str) -> Result<(), ()> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;

    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain(std::iter::once(0)).collect() };
    let (verb, target) = (wide("open"), wide(url));
    // SAFETY: both strings are NUL-terminated and outlive the call; the other pointers are null,
    // which the API allows. `1` is SW_SHOWNORMAL.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
        )
    };
    // Values above 32 mean success.
    if result as usize > 32 {
        Ok(())
    } else {
        Err(())
    }
}

#[cfg(not(windows))]
fn open_in_browser(url: &str) -> Result<(), ()> {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let mut child = Command::new(program).arg(url).spawn().map_err(|_| ())?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_browser_refuses_anything_but_https() {
        for url in [
            "file:///C:/Windows/notepad.exe",
            "http://example.com",
            "calc.exe",
            "",
        ] {
            assert!(SystemBrowser.open(url).is_err(), "{url}");
        }
    }

    #[test]
    fn the_extended_length_prefix_is_removed_for_explorer() {
        assert_eq!(
            plain_path(Path::new(r"\\?\C:\Users\Ana\Camp")),
            PathBuf::from(r"C:\Users\Ana\Camp")
        );
        assert_eq!(
            plain_path(Path::new(r"\\?\UNC\server\share\Camp")),
            PathBuf::from(r"\\server\share\Camp")
        );
        assert_eq!(plain_path(Path::new(r"D:\Camp")), PathBuf::from(r"D:\Camp"));
    }
}
