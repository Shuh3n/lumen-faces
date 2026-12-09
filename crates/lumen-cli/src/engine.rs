//! Builds the face engine the CLI runs with, and small tuning helpers.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use lumen_core::face::AnalyzedFace;
use lumen_core::ports::{DecodedImage, EngineError, FaceEngine};
use lumen_engine::{EngineConfig, ExecutionTarget, OnnxFaceEngine, Recognizer};

use crate::cli::{EngineArgs, EpArg, RecognizerArg};

/// The engines the CLI can run.
pub enum CliEngine {
    /// YuNet + AuraFace/SFace through ONNX Runtime.
    Onnx(Box<OnnxFaceEngine>),
    /// Hash-derived fake faces (tests only).
    #[cfg(feature = "test-engine")]
    Deterministic(lumen_core::testing::deterministic::DeterministicEngine),
}

impl CliEngine {
    /// Short label for progress lines: `dml`, `cpu`, `test`.
    pub fn target_label(&self) -> &'static str {
        match self {
            Self::Onnx(e) => e.active_target().label(),
            #[cfg(feature = "test-engine")]
            Self::Deterministic(_) => "test",
        }
    }

    /// Human description of where the models run and why, for the final summary.
    pub fn describe(&self) -> String {
        match self {
            Self::Onnx(e) => {
                let mut text = format!("execution target: {}", e.active_target().label());
                if let Some(reason) = e.fallback_reason() {
                    text.push_str(&format!(" (fell back from DirectML: {reason})"));
                }
                text
            }
            #[cfg(feature = "test-engine")]
            Self::Deterministic(_) => "execution target: deterministic test engine".to_owned(),
        }
    }
}

impl FaceEngine for CliEngine {
    fn analyze(&mut self, image: &DecodedImage) -> Result<Vec<AnalyzedFace>, EngineError> {
        match self {
            Self::Onnx(e) => e.analyze(image),
            #[cfg(feature = "test-engine")]
            Self::Deterministic(e) => e.analyze(image),
        }
    }

    fn model_id(&self) -> &str {
        match self {
            Self::Onnx(e) => e.model_id(),
            #[cfg(feature = "test-engine")]
            Self::Deterministic(e) => e.model_id(),
        }
    }

    fn recover(&mut self, reason: &str) -> Result<(), EngineError> {
        match self {
            Self::Onnx(e) => e.recover(reason),
            #[cfg(feature = "test-engine")]
            Self::Deterministic(e) => e.recover(reason),
        }
    }
}

/// Builds the engine described by `args`.
pub fn build_engine(args: &EngineArgs) -> Result<CliEngine> {
    #[cfg(feature = "test-engine")]
    if args.engine == crate::cli::EngineKind::Deterministic {
        return Ok(CliEngine::Deterministic(
            lumen_core::testing::deterministic::DeterministicEngine::from_env(),
        ));
    }
    let models_dir = resolve_models_dir(args.models.as_deref());
    let mut config = EngineConfig::new(&models_dir);
    config.recognizer = match args.recognizer {
        RecognizerArg::Auraface => Recognizer::AuraFace,
        RecognizerArg::AurafaceFp16 => Recognizer::AuraFaceFp16,
        RecognizerArg::Sface => Recognizer::SFace,
    };
    config.target = match args.ep {
        EpArg::Auto => ExecutionTarget::Auto,
        EpArg::Cpu => ExecutionTarget::Cpu,
        EpArg::Dml => ExecutionTarget::DirectMl,
    };
    let engine = OnnxFaceEngine::new(config).with_context(|| {
        format!(
            "could not load the face models from {} (use --models or LUMEN_MODELS_DIR)",
            models_dir.display()
        )
    })?;
    Ok(CliEngine::Onnx(Box::new(engine)))
}

/// Decode threads when the user gave none: all logical cores but one, at least 1.
pub fn default_decode_threads(logical_cores: usize) -> usize {
    logical_cores.saturating_sub(1).max(1)
}

/// Picks the models folder: the explicit option, then `LUMEN_MODELS_DIR`, then the
/// first existing candidate; if none exists, the first candidate.
pub fn pick_models_dir(
    explicit: Option<&Path>,
    env: Option<PathBuf>,
    candidates: &[PathBuf],
) -> PathBuf {
    explicit
        .map(Path::to_owned)
        .or(env)
        .or_else(|| candidates.iter().find(|c| c.is_dir()).cloned())
        .or_else(|| candidates.first().cloned())
        .unwrap_or_else(|| PathBuf::from("models"))
}

fn resolve_models_dir(explicit: Option<&Path>) -> PathBuf {
    let mut candidates = vec![PathBuf::from("models")];
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|p| p.join("models")))
    {
        candidates.push(dir);
    }
    // Development checkouts: <repo>/models, resolved at build time.
    candidates.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models"));
    pick_models_dir(
        explicit,
        std::env::var_os("LUMEN_MODELS_DIR").map(PathBuf::from),
        &candidates,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_threads_leave_one_core_free_but_never_zero() {
        assert_eq!(default_decode_threads(16), 15);
        assert_eq!(default_decode_threads(2), 1);
        assert_eq!(default_decode_threads(1), 1);
        assert_eq!(default_decode_threads(0), 1);
    }

    #[test]
    fn models_dir_prefers_explicit_then_env_then_first_existing_candidate() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let existing = tmp.path().to_path_buf();
        let missing = tmp.path().join("nope");
        let explicit = PathBuf::from("/explicit");
        let env = PathBuf::from("/from-env");
        let candidates = [missing.clone(), existing.clone()];
        assert_eq!(
            pick_models_dir(Some(&explicit), Some(env.clone()), &candidates),
            explicit
        );
        assert_eq!(pick_models_dir(None, Some(env.clone()), &candidates), env);
        assert_eq!(pick_models_dir(None, None, &candidates), existing);
        assert_eq!(
            pick_models_dir(None, None, std::slice::from_ref(&missing)),
            missing
        );
        assert_eq!(pick_models_dir(None, None, &[]), PathBuf::from("models"));
    }
}
