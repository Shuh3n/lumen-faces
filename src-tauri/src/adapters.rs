//! Adapters the service is wired to in the real app: the ONNX engine and the Windows
//! "stay awake" request.

use std::path::PathBuf;

use lumen_engine::engine::YUNET_FILE;
use lumen_engine::{EngineConfig, ExecutionTarget, OnnxFaceEngine, Recognizer};

use crate::service::models::{dev_repo_models_dir, resolve_models_dir};
use crate::service::types::{EnginePreference, RecognizerChoice};
use crate::service::{AppError, BuiltEngine, EngineFactory, EngineOptions, KeepAwake};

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
