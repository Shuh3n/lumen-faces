//! ONNX Runtime environment and session creation for CPU / DirectML.

use std::path::Path;
use std::sync::OnceLock;

use anyhow::{Context, Result};
use ort::environment::Environment;
use ort::ep;
use ort::session::Session;
use ort::session::builder::GraphOptimizationLevel;
use ort::value::{Outlet, ValueType};

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum ExecutionTarget {
    Cpu,
    #[value(name = "dml")]
    DirectMl,
}

impl ExecutionTarget {
    pub fn label(self) -> &'static str {
        match self {
            Self::Cpu => "cpu",
            Self::DirectMl => "dml",
        }
    }
}

static ENV: OnceLock<Environment> = OnceLock::new();

/// Process-wide ONNX Runtime environment (ort allows only one).
pub fn environment() -> Result<&'static Environment> {
    if let Some(env) = ENV.get() {
        return Ok(env);
    }
    let env = ort::init()
        .with_name("m0")
        .with_telemetry(false)
        .build()
        .context("creating ONNX Runtime environment")?;
    Ok(ENV.get_or_init(|| env))
}

/// Creates a session for `model`. With [`ExecutionTarget::DirectMl`] a failure to register
/// the EP is an error, never a silent CPU fallback.
pub fn create_session(model: &Path, target: ExecutionTarget) -> Result<Session> {
    // `ort::Error<SessionBuilder>` is not Send/Sync, so it cannot go through anyhow directly.
    fn e<R>(err: ort::Error<R>) -> anyhow::Error {
        anyhow::anyhow!("{err}")
    }
    let mut builder = Session::builder(environment()?)
        .map_err(e)?
        .with_optimization_level(GraphOptimizationLevel::All)
        .map_err(e)?;
    if target == ExecutionTarget::DirectMl {
        // DirectML requirements: no memory pattern, sequential execution, one Run at a time.
        builder = builder
            .with_memory_pattern(false)
            .map_err(e)?
            .with_parallel_execution(false)
            .map_err(e)?
            .with_execution_providers([ep::DirectML::default().build().error_on_failure()])
            .map_err(e)?;
    }
    builder
        .commit_from_file(model)
        .map_err(e)
        .with_context(|| format!("loading {} on {}", model.display(), target.label()))
}

fn describe(outlets: &[Outlet]) -> Vec<String> {
    outlets
        .iter()
        .map(|o| match o.dtype() {
            ValueType::Tensor { ty, shape, .. } => {
                format!("{} {:?} {:?}", o.name(), ty, shape)
            }
            other => format!("{} {:?}", o.name(), other),
        })
        .collect()
}

pub fn describe_inputs(s: &Session) -> Vec<String> {
    describe(s.inputs())
}

pub fn describe_outputs(s: &Session) -> Vec<String> {
    describe(s.outputs())
}
