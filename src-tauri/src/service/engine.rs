//! The port the service uses to get a face engine, so tests need no ONNX models.

use lumen_core::ports::FaceEngine;

use super::error::AppError;
use super::types::EngineOptions;

/// A loaded engine and where it runs.
pub struct BuiltEngine {
    pub engine: Box<dyn FaceEngine>,
    /// `dml`, `cpu` (or `test`).
    pub target: String,
    /// Why the graphics card was not used, when it was expected.
    pub fallback_reason: Option<String>,
}

/// Builds engines. Loading the models can take seconds, so it is called from a
/// background thread.
pub trait EngineFactory: Send + Sync {
    fn build(&self, options: &EngineOptions) -> Result<BuiltEngine, AppError>;
}
