//! `OnnxFaceEngine`: YuNet detection + alignment + AuraFace/SFace embedding behind `FaceEngine`.

use std::path::PathBuf;

use image::RgbImage;
use lumen_core::face::{AnalyzedFace, Detection, Embedding, FaceQuality, MIN_FACE_PX};
use lumen_core::ports::{DecodedImage, EngineError, FaceEngine};

use crate::align::align_face;
use crate::detect::{DEFAULT_NMS_IOU, DEFAULT_SCORE_THRESHOLD, YuNet};
use crate::recognize::{BatchPlan, Embedder, Recognizer};
use crate::session::{ActiveTarget, ExecutionTarget};

/// File name of the YuNet detector inside the models directory.
pub const YUNET_FILE: &str = "face_detection_yunet_2023mar.onnx";

/// Version of the detection/alignment/preprocessing pipeline. Bump whenever the letterbox,
/// the alignment template or the recognizer normalization changes, so stored embeddings are
/// recognized as stale.
pub const PIPELINE_VERSION: &str = "align-v1";

/// Fixed batch of the DirectML-friendly AuraFace model (`scripts/fix_batch.py`).
pub const DML_FIXED_BATCH: usize = 8;

/// Engine settings.
#[derive(Clone, Debug)]
pub struct EngineConfig {
    /// Folder with the ONNX files.
    pub models_dir: PathBuf,
    /// Embedding model.
    pub recognizer: Recognizer,
    /// Requested execution target.
    pub target: ExecutionTarget,
    /// YuNet confidence threshold.
    pub score_threshold: f32,
    /// YuNet NMS IoU threshold.
    pub nms_iou: f32,
    /// Faces whose shorter side is below this are flagged low quality.
    pub min_face_px: f32,
    /// Intra-op threads for CPU sessions (`None` = ONNX Runtime default).
    pub cpu_threads: Option<usize>,
}

impl EngineConfig {
    /// Defaults: AuraFace FP16, `Auto` target, thresholds from the plan.
    pub fn new(models_dir: impl Into<PathBuf>) -> Self {
        Self {
            models_dir: models_dir.into(),
            recognizer: Recognizer::AuraFaceFp16,
            target: ExecutionTarget::Auto,
            score_threshold: DEFAULT_SCORE_THRESHOLD,
            nms_iou: DEFAULT_NMS_IOU,
            min_face_px: MIN_FACE_PX,
            cpu_threads: None,
        }
    }
}

/// Stable identifier of detector + recognizer + preprocessing.
pub fn model_id_for(recognizer: Recognizer) -> String {
    format!("yunet-2023mar/{}/{PIPELINE_VERSION}", recognizer.id_tag())
}

/// Runs `load` for the requested target, applying the `Auto` fallback rule. Returns the loaded
/// value, the target that was actually used and, when a fallback happened, why.
pub fn build_with_fallback<T>(
    requested: ExecutionTarget,
    mut load: impl FnMut(ActiveTarget) -> Result<T, EngineError>,
) -> Result<(T, ActiveTarget, Option<String>), EngineError> {
    match requested {
        ExecutionTarget::Cpu => Ok((load(ActiveTarget::Cpu)?, ActiveTarget::Cpu, None)),
        ExecutionTarget::DirectMl => {
            Ok((load(ActiveTarget::DirectMl)?, ActiveTarget::DirectMl, None))
        }
        ExecutionTarget::Auto => match load(ActiveTarget::DirectMl) {
            Ok(v) => Ok((v, ActiveTarget::DirectMl, None)),
            Err(e) => {
                let reason = format!("DirectML unavailable: {e}");
                Ok((load(ActiveTarget::Cpu)?, ActiveTarget::Cpu, Some(reason)))
            }
        },
    }
}

/// The ONNX-backed face engine.
pub struct OnnxFaceEngine {
    config: EngineConfig,
    detector: YuNet,
    embedder: Embedder,
    active: ActiveTarget,
    fallback_reason: Option<String>,
    model_id: String,
}

impl OnnxFaceEngine {
    /// Loads the models. With `Auto`, DirectML is tried first and CPU is the fallback.
    pub fn new(config: EngineConfig) -> Result<Self, EngineError> {
        Self::with_loader(config, load_models)
    }

    /// Like [`Self::new`] with an injectable model loader (the failure-injection seam).
    pub(crate) fn with_loader(
        config: EngineConfig,
        mut loader: impl FnMut(&EngineConfig, ActiveTarget) -> Result<(YuNet, Embedder), EngineError>,
    ) -> Result<Self, EngineError> {
        let ((detector, embedder), active, fallback_reason) =
            build_with_fallback(config.target, |target| loader(&config, target))?;
        let model_id = model_id_for(config.recognizer);
        Ok(Self {
            config,
            detector,
            embedder,
            active,
            fallback_reason,
            model_id,
        })
    }

    /// The target the sessions actually run on.
    pub fn active_target(&self) -> ActiveTarget {
        self.active
    }

    /// Why `Auto` fell back to CPU, if it did.
    pub fn fallback_reason(&self) -> Option<&str> {
        self.fallback_reason.as_deref()
    }

    /// Batching plan of the recognizer.
    pub fn batch_plan(&self) -> BatchPlan {
        self.embedder.plan()
    }

    /// Rebuilds the sessions on CPU (after a lost GPU device) and records `reason`.
    pub fn fall_back_to_cpu(&mut self, reason: &str) -> Result<(), EngineError> {
        if self.active == ActiveTarget::Cpu {
            return Ok(());
        }
        let (detector, embedder) = load_models(&self.config, ActiveTarget::Cpu)?;
        self.detector = detector;
        self.embedder = embedder;
        self.active = ActiveTarget::Cpu;
        self.fallback_reason = Some(reason.to_owned());
        Ok(())
    }
}

/// Picks the recognizer model file and batching plan for `target`.
///
/// - AuraFace FP16 on DirectML uses the fixed-batch-8 model when present (a plain dynamic
///   model fails for batch > 1 there), otherwise batch 1.
/// - SFace's exported model bakes batch 1.
/// - AuraFace on CPU batches up to 16.
pub fn recognizer_model(config: &EngineConfig, target: ActiveTarget) -> (PathBuf, BatchPlan) {
    let rec = config.recognizer;
    let default = config.models_dir.join(rec.file_name());
    match (rec, target) {
        (Recognizer::SFace, _) => (default, BatchPlan::Dynamic { max: 1 }),
        (_, ActiveTarget::DirectMl) => {
            let fixed = rec
                .fixed_batch_file_name()
                .map(|f| config.models_dir.join(f))
                .filter(|p| p.exists());
            match fixed {
                Some(path) => (
                    path,
                    BatchPlan::Fixed {
                        size: DML_FIXED_BATCH,
                    },
                ),
                None => (default, BatchPlan::Dynamic { max: 1 }),
            }
        }
        (_, ActiveTarget::Cpu) => (default, BatchPlan::Dynamic { max: 16 }),
    }
}

/// Aligns each detection, embeds the crops with `embed`, and pairs everything up. Fails if
/// `embed` does not return exactly one embedding per detection.
pub(crate) fn assemble_faces(
    image: &DecodedImage,
    detections: Vec<Detection>,
    min_face_px: f32,
    embed: impl FnOnce(&[RgbImage]) -> Result<Vec<Embedding>, EngineError>,
) -> Result<Vec<AnalyzedFace>, EngineError> {
    if detections.is_empty() {
        return Ok(Vec::new());
    }
    let crops: Vec<_> = detections
        .iter()
        .map(|d| align_face(image, &d.landmarks.0))
        .collect();
    let embeddings = embed(&crops)?;
    if embeddings.len() != detections.len() {
        return Err(EngineError::Other(format!(
            "recognizer returned {} embeddings for {} faces",
            embeddings.len(),
            detections.len()
        )));
    }
    Ok(detections
        .into_iter()
        .zip(embeddings)
        .map(|(detection, embedding)| AnalyzedFace {
            quality: FaceQuality::from_bbox(&detection.bbox, min_face_px),
            detection,
            embedding,
        })
        .collect())
}

/// Real loader: YuNet + the recognizer on `target`.
pub(crate) fn load_models(
    config: &EngineConfig,
    target: ActiveTarget,
) -> Result<(YuNet, Embedder), EngineError> {
    let yunet_path = config.models_dir.join(YUNET_FILE);
    let (rec_path, plan) = recognizer_model(config, target);
    for path in [&yunet_path, &rec_path] {
        if !path.exists() {
            return Err(EngineError::Other(format!(
                "model file not found: {}",
                path.display()
            )));
        }
    }
    let detector = YuNet::load(
        &yunet_path,
        target,
        config.cpu_threads,
        config.score_threshold,
        config.nms_iou,
    )?;
    let embedder = Embedder::load(
        &rec_path,
        config.recognizer,
        target,
        plan,
        config.cpu_threads,
    )?;
    Ok((detector, embedder))
}

impl FaceEngine for OnnxFaceEngine {
    fn analyze(&mut self, image: &DecodedImage) -> Result<Vec<AnalyzedFace>, EngineError> {
        let detections = self.detector.detect(image)?;
        let embedder = &mut self.embedder;
        assemble_faces(image, detections, self.config.min_face_px, |crops| {
            embedder.embed(crops)
        })
    }

    fn model_id(&self) -> &str {
        &self.model_id
    }

    fn recover(&mut self, reason: &str) -> Result<(), EngineError> {
        self.fall_back_to_cpu(reason)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::PathBuf;

    use image::{Rgb, RgbImage};

    use super::*;

    /// Models directory (`LUMEN_MODELS_DIR` or `<repo>/models`).
    pub(crate) fn models_dir() -> PathBuf {
        std::env::var_os("LUMEN_MODELS_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../models"))
    }

    /// True when every named model exists; otherwise prints a skip notice.
    pub(crate) fn have(files: &[&str]) -> bool {
        let dir = models_dir();
        let missing: Vec<_> = files.iter().filter(|f| !dir.join(f).exists()).collect();
        if !missing.is_empty() {
            eprintln!(
                "skipping: model files missing in {}: {missing:?}",
                dir.display()
            );
        }
        missing.is_empty()
    }

    fn black(w: u32, h: u32) -> DecodedImage {
        DecodedImage {
            width: w,
            height: h,
            rgb: vec![0; (w * h * 3) as usize],
        }
    }

    fn noise_face(seed: u8) -> RgbImage {
        RgbImage::from_fn(112, 112, |x, y| {
            Rgb([
                (x as u8).wrapping_mul(3).wrapping_add(seed),
                (y as u8).wrapping_mul(2),
                ((x + y) as u8).wrapping_add(seed.wrapping_mul(7)),
            ])
        })
    }

    fn cpu_config(rec: Recognizer) -> EngineConfig {
        EngineConfig {
            recognizer: rec,
            target: ExecutionTarget::Cpu,
            ..EngineConfig::new(models_dir())
        }
    }

    // --- fallback rule (no models needed) ---

    #[test]
    fn auto_uses_directml_when_it_loads() {
        let mut calls = Vec::new();
        let (value, active, reason) = build_with_fallback(ExecutionTarget::Auto, |t| {
            calls.push(t);
            Ok(t)
        })
        .expect("loads");
        assert_eq!(
            (value, active, reason),
            (ActiveTarget::DirectMl, ActiveTarget::DirectMl, None)
        );
        assert_eq!(calls, vec![ActiveTarget::DirectMl]);
    }

    #[test]
    fn auto_falls_back_to_cpu_and_reports_why() {
        let mut calls = Vec::new();
        let (_, active, reason) = build_with_fallback(ExecutionTarget::Auto, |t| {
            calls.push(t);
            match t {
                ActiveTarget::DirectMl => Err(EngineError::Other("no DX12 adapter".into())),
                ActiveTarget::Cpu => Ok(()),
            }
        })
        .expect("falls back");
        assert_eq!(active, ActiveTarget::Cpu);
        assert!(reason.expect("reason").contains("no DX12 adapter"));
        assert_eq!(calls, vec![ActiveTarget::DirectMl, ActiveTarget::Cpu]);
    }

    #[test]
    fn auto_also_falls_back_on_device_lost() {
        let (_, active, reason) = build_with_fallback(ExecutionTarget::Auto, |t| match t {
            ActiveTarget::DirectMl => Err(EngineError::DeviceLost("removed".into())),
            ActiveTarget::Cpu => Ok(()),
        })
        .expect("falls back");
        assert_eq!(active, ActiveTarget::Cpu);
        assert!(reason.is_some());
    }

    #[test]
    fn explicit_cpu_never_touches_directml() {
        let mut calls = Vec::new();
        let (_, active, reason) = build_with_fallback(ExecutionTarget::Cpu, |t| {
            calls.push(t);
            Ok(())
        })
        .expect("loads");
        assert_eq!((active, reason), (ActiveTarget::Cpu, None));
        assert_eq!(calls, vec![ActiveTarget::Cpu]);
    }

    #[test]
    fn explicit_directml_failure_is_an_error_not_a_fallback() {
        let mut calls = Vec::new();
        let err = build_with_fallback(ExecutionTarget::DirectMl, |t| -> Result<(), _> {
            calls.push(t);
            Err(EngineError::Other("boom".into()))
        })
        .expect_err("must fail");
        assert_eq!(err, EngineError::Other("boom".into()));
        assert_eq!(calls, vec![ActiveTarget::DirectMl]);
    }

    #[test]
    fn auto_fails_when_cpu_fallback_fails_too() {
        let err = build_with_fallback(ExecutionTarget::Auto, |_| -> Result<(), _> {
            Err(EngineError::Other("nope".into()))
        })
        .expect_err("must fail");
        assert_eq!(err, EngineError::Other("nope".into()));
    }

    // --- assembling faces from detections (no models needed) ---

    fn detection(size: f32, score: f32) -> Detection {
        use lumen_core::face::{BoundingBox, Landmarks};
        Detection {
            bbox: BoundingBox {
                x: 10.0,
                y: 10.0,
                width: size,
                height: size,
            },
            landmarks: Landmarks([
                [20.0, 30.0],
                [60.0, 30.0],
                [40.0, 50.0],
                [25.0, 70.0],
                [55.0, 70.0],
            ]),
            score,
        }
    }

    #[test]
    fn assemble_pairs_detections_with_embeddings_in_order_and_flags_small_faces() {
        let image = black(200, 200);
        let dets = vec![detection(80.0, 0.9), detection(30.0, 0.7)];
        let faces = assemble_faces(&image, dets, MIN_FACE_PX, |crops| {
            assert_eq!(crops.len(), 2);
            assert!(crops.iter().all(|c| c.dimensions() == (112, 112)));
            Ok(vec![
                Embedding::new(vec![1.0, 0.0]).expect("valid"),
                Embedding::new(vec![0.0, 1.0]).expect("valid"),
            ])
        })
        .expect("assemble");
        assert_eq!(faces.len(), 2);
        assert_eq!(faces[0].quality, FaceQuality::Good);
        assert_eq!(faces[1].quality, FaceQuality::LowQuality);
        assert_eq!(faces[0].embedding.as_slice(), &[1.0, 0.0]);
        assert_eq!(faces[1].embedding.as_slice(), &[0.0, 1.0]);
        assert!((faces[1].detection.score - 0.7).abs() < 1e-6);
    }

    #[test]
    fn assemble_with_no_detections_never_calls_the_recognizer() {
        let faces = assemble_faces(&black(10, 10), vec![], MIN_FACE_PX, |_| {
            panic!("must not embed")
        })
        .expect("assemble");
        assert!(faces.is_empty());
    }

    #[test]
    fn assemble_rejects_a_recognizer_that_returns_the_wrong_count() {
        let err = assemble_faces(
            &black(200, 200),
            vec![detection(80.0, 0.9)],
            MIN_FACE_PX,
            |_| Ok(vec![]),
        )
        .expect_err("must fail");
        assert!(matches!(err, EngineError::Other(_)));
    }

    // --- model id (no models needed) ---

    #[test]
    fn model_id_is_stable_versioned_and_distinct_per_recognizer() {
        assert_eq!(
            model_id_for(Recognizer::AuraFaceFp16),
            "yunet-2023mar/auraface-v1-fp16/align-v1"
        );
        let ids = [
            model_id_for(Recognizer::AuraFace),
            model_id_for(Recognizer::AuraFaceFp16),
            model_id_for(Recognizer::SFace),
        ];
        assert!(ids.iter().all(|i| i.ends_with(PIPELINE_VERSION)));
        assert_ne!(ids[0], ids[1]);
        assert_ne!(ids[1], ids[2]);
        assert_ne!(ids[0], ids[2]);
    }

    // --- with models (skipped when missing) ---

    #[test]
    fn black_image_has_no_faces_and_engine_reports_its_model_id() {
        if !have(&[YUNET_FILE, Recognizer::SFace.file_name()]) {
            return;
        }
        let mut engine = OnnxFaceEngine::new(cpu_config(Recognizer::SFace)).expect("engine");
        assert!(
            engine
                .analyze(&black(800, 600))
                .expect("analyze")
                .is_empty()
        );
        assert_eq!(engine.model_id(), model_id_for(Recognizer::SFace));
        assert_eq!(engine.active_target(), ActiveTarget::Cpu);
        assert_eq!(engine.fallback_reason(), None);
    }

    #[test]
    fn injected_directml_failure_falls_back_to_cpu_and_still_works() {
        if !have(&[YUNET_FILE, Recognizer::SFace.file_name()]) {
            return;
        }
        let config = EngineConfig {
            target: ExecutionTarget::Auto,
            ..cpu_config(Recognizer::SFace)
        };
        let mut engine = OnnxFaceEngine::with_loader(config, |cfg, target| match target {
            ActiveTarget::DirectMl => Err(EngineError::Other("injected DirectML failure".into())),
            ActiveTarget::Cpu => load_models(cfg, target),
        })
        .expect("engine");
        assert_eq!(engine.active_target(), ActiveTarget::Cpu);
        assert!(
            engine
                .fallback_reason()
                .expect("reason")
                .contains("injected")
        );
        assert!(
            engine
                .analyze(&black(640, 480))
                .expect("analyze")
                .is_empty()
        );
    }

    #[test]
    fn falling_back_after_device_loss_rebuilds_on_cpu() {
        if !have(&[YUNET_FILE, Recognizer::SFace.file_name()]) {
            return;
        }
        let config = EngineConfig {
            target: ExecutionTarget::DirectMl,
            ..cpu_config(Recognizer::SFace)
        };
        let Ok(mut engine) = OnnxFaceEngine::new(config) else {
            eprintln!("skipping: DirectML unavailable");
            return;
        };
        assert_eq!(engine.active_target(), ActiveTarget::DirectMl);
        engine.fall_back_to_cpu("device removed").expect("fallback");
        assert_eq!(engine.active_target(), ActiveTarget::Cpu);
        assert_eq!(engine.fallback_reason(), Some("device removed"));
        assert!(
            engine
                .analyze(&black(640, 480))
                .expect("analyze")
                .is_empty()
        );
    }

    #[test]
    fn trait_recover_is_the_cpu_fallback_and_is_harmless_on_cpu() {
        if !have(&[YUNET_FILE, Recognizer::SFace.file_name()]) {
            return;
        }
        let mut engine = OnnxFaceEngine::new(cpu_config(Recognizer::SFace)).expect("engine");
        FaceEngine::recover(&mut engine, "device removed").expect("recover");
        assert_eq!(engine.active_target(), ActiveTarget::Cpu);
        assert!(
            engine
                .analyze(&black(320, 240))
                .expect("analyze")
                .is_empty()
        );
    }

    #[test]
    fn auraface_and_sface_embeddings_have_expected_dims_and_unit_norm() {
        // SFace's exported model bakes batch 1; AuraFace accepts a dynamic batch on CPU.
        for (rec, dim, max) in [(Recognizer::AuraFace, 512, 4), (Recognizer::SFace, 128, 1)] {
            if !have(&[rec.file_name()]) {
                continue;
            }
            let mut e = Embedder::load(
                &models_dir().join(rec.file_name()),
                rec,
                ActiveTarget::Cpu,
                BatchPlan::Dynamic { max },
                None,
            )
            .expect("load");
            let out = e
                .embed(&[noise_face(1), noise_face(9), noise_face(30)])
                .expect("embed");
            assert_eq!(out.len(), 3);
            for v in &out {
                assert_eq!(v.dim(), dim, "{rec:?}");
                let norm: f32 = v.as_slice().iter().map(|x| x * x).sum::<f32>().sqrt();
                assert!((norm - 1.0).abs() < 1e-4, "{rec:?} norm {norm}");
            }
        }
    }

    #[test]
    fn directml_fixed_batch_model_matches_the_dynamic_model_on_cpu() {
        let b8 = Recognizer::AuraFaceFp16
            .fixed_batch_file_name()
            .expect("b8 name");
        if !have(&[Recognizer::AuraFaceFp16.file_name(), b8]) {
            return;
        }
        let dir = models_dir();
        let Ok(mut dml) = Embedder::load(
            &dir.join(b8),
            Recognizer::AuraFaceFp16,
            ActiveTarget::DirectMl,
            BatchPlan::Fixed {
                size: DML_FIXED_BATCH,
            },
            None,
        ) else {
            eprintln!("skipping: DirectML unavailable");
            return;
        };
        let mut cpu = Embedder::load(
            &dir.join(Recognizer::AuraFaceFp16.file_name()),
            Recognizer::AuraFaceFp16,
            ActiveTarget::Cpu,
            BatchPlan::Dynamic { max: 16 },
            None,
        )
        .expect("cpu");
        // 11 faces: a full batch of 8 plus a padded batch of 3.
        let faces: Vec<_> = (0..11).map(|i| noise_face(i * 17)).collect();
        let a = dml.embed(&faces).expect("dml");
        let b = cpu.embed(&faces).expect("cpu");
        assert_eq!(a.len(), 11);
        for (i, (x, y)) in a.iter().zip(&b).enumerate() {
            let cos = x.cosine(y).expect("dim");
            assert!(cos >= 0.999, "face {i}: cos {cos}");
        }
    }
}
