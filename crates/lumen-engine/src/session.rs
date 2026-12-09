//! ONNX Runtime environment and session creation for CPU / DirectML.

use std::path::Path;
use std::sync::OnceLock;

use lumen_core::ports::EngineError;
use ort::environment::Environment;
use ort::ep;
use ort::session::Session;
use ort::session::builder::GraphOptimizationLevel;

use crate::error::from_ort;

/// What the caller asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ExecutionTarget {
    /// Try DirectML, fall back to CPU (the reason is recorded).
    #[default]
    Auto,
    /// CPU only.
    Cpu,
    /// DirectML only: failure is an error.
    DirectMl,
}

/// Where the sessions actually run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActiveTarget {
    /// CPU execution provider.
    Cpu,
    /// DirectML execution provider.
    DirectMl,
}

impl ActiveTarget {
    /// Short label for logs and benchmark tables.
    pub fn label(self) -> &'static str {
        match self {
            Self::Cpu => "cpu",
            Self::DirectMl => "dml",
        }
    }
}

static ENV: OnceLock<Result<Environment, String>> = OnceLock::new();

/// Process-wide ONNX Runtime environment (ort allows only one).
pub fn environment() -> Result<&'static Environment, EngineError> {
    ENV.get_or_init(|| {
        ort::init()
            .with_name("lumen")
            .with_telemetry(false)
            .build()
            .map_err(|e| e.to_string())
    })
    .as_ref()
    .map_err(|e| EngineError::Other(format!("creating ONNX Runtime environment: {e}")))
}

/// Creates a session for `model`. With [`ActiveTarget::DirectMl`] a failure to register the
/// EP is an error, never a silent CPU fallback.
pub fn create_session(
    model: &Path,
    target: ActiveTarget,
    cpu_threads: Option<usize>,
) -> Result<Session, EngineError> {
    let ctx = format!("loading {} on {}", model.display(), target.label());
    let mut builder = Session::builder(environment()?)
        .map_err(|e| from_ort(&ctx, e))?
        .with_optimization_level(GraphOptimizationLevel::All)
        .map_err(|e| from_ort(&ctx, e))?;
    match target {
        ActiveTarget::DirectMl => {
            // DirectML requirements: no memory pattern, sequential execution, one Run at a time.
            builder = builder
                .with_memory_pattern(false)
                .map_err(|e| from_ort(&ctx, e))?
                .with_parallel_execution(false)
                .map_err(|e| from_ort(&ctx, e))?
                .with_execution_providers([ep::DirectML::default().build().error_on_failure()])
                .map_err(|e| from_ort(&ctx, e))?;
        }
        ActiveTarget::Cpu => {
            if let Some(n) = cpu_threads {
                builder = builder
                    .with_intra_threads(n.max(1))
                    .map_err(|e| from_ort(&ctx, e))?;
            }
        }
    }
    builder
        .commit_from_file(model)
        .map_err(|e| from_ort(&ctx, e))
}
