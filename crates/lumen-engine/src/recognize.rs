//! Face embedding models (AuraFace FP32/FP16, SFace): preprocessing, batching, inference.

use std::path::Path;

use image::RgbImage;
use lumen_core::face::Embedding;
use lumen_core::ports::EngineError;
use ort::session::Session;
use ort::value::Tensor;

use crate::align::ALIGNED_SIZE;
use crate::error::from_ort;
use crate::session::{ActiveTarget, create_session};

/// Which embedding model to use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recognizer {
    /// AuraFace-v1 (ResNet100, 512-d), FP32 weights.
    AuraFace,
    /// AuraFace-v1 with FP16 weights and FP32 I/O (about half the size).
    AuraFaceFp16,
    /// SFace (128-d), small and fast.
    SFace,
}

impl Recognizer {
    /// Default model file inside the models directory.
    pub fn file_name(self) -> &'static str {
        match self {
            Self::AuraFace => "auraface_glintr100.onnx",
            Self::AuraFaceFp16 => "auraface_glintr100_fp16.onnx",
            Self::SFace => "face_recognition_sface_2021dec.onnx",
        }
    }

    /// Fixed-batch (8) variant of the model, produced by `scripts/fix_batch.py`.
    pub fn fixed_batch_file_name(self) -> Option<&'static str> {
        match self {
            Self::AuraFaceFp16 => Some("auraface_glintr100_fp16_b8.onnx"),
            _ => None,
        }
    }

    /// Embedding dimension.
    pub fn dim(self) -> usize {
        match self {
            Self::SFace => 128,
            _ => 512,
        }
    }

    /// Identifier of the model weights + preprocessing, part of the engine `model_id`.
    pub fn id_tag(self) -> &'static str {
        match self {
            Self::AuraFace => "auraface-v1",
            Self::AuraFaceFp16 => "auraface-v1-fp16",
            Self::SFace => "sface-2021dec",
        }
    }

    /// Maps a raw 0..255 channel value into the model's expected input range.
    fn normalize(self, v: u8) -> f32 {
        match self {
            Self::SFace => v as f32,
            _ => (v as f32 - 127.5) / 127.5,
        }
    }
}

/// How faces are grouped into `Run` calls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatchPlan {
    /// Up to `max` faces per run; the last run may be smaller.
    Dynamic {
        /// Largest batch.
        max: usize,
    },
    /// The model has a fixed batch of `size`: partial batches are padded with zeros and the
    /// padded outputs are discarded.
    Fixed {
        /// The model's batch size.
        size: usize,
    },
}

/// Planar RGB NCHW float buffer for a batch of 112x112 crops, normalized per model.
pub fn preprocess(rec: Recognizer, faces: &[RgbImage]) -> Vec<f32> {
    let plane = (ALIGNED_SIZE * ALIGNED_SIZE) as usize;
    let mut out = vec![0f32; faces.len() * 3 * plane];
    for (n, face) in faces.iter().enumerate() {
        for (i, p) in face.pixels().enumerate() {
            for c in 0..3 {
                out[(n * 3 + c) * plane + i] = rec.normalize(p[c]);
            }
        }
    }
    out
}

/// Embeds `faces` in batches following `plan`. `run` receives the NCHW input of exactly
/// `rows` crops and must return `rows * dim` floats. Outputs are L2-normalized; exactly
/// `faces.len()` embeddings come back, in order.
pub fn embed_batched(
    rec: Recognizer,
    faces: &[RgbImage],
    plan: BatchPlan,
    run: &mut dyn FnMut(Vec<f32>, usize) -> Result<Vec<f32>, EngineError>,
) -> Result<Vec<Embedding>, EngineError> {
    let chunk_len = match plan {
        BatchPlan::Dynamic { max } => max.max(1),
        BatchPlan::Fixed { size } => size.max(1),
    };
    let dim = rec.dim();
    let plane = (ALIGNED_SIZE * ALIGNED_SIZE) as usize;
    let mut result = Vec::with_capacity(faces.len());
    for chunk in faces.chunks(chunk_len) {
        let rows = match plan {
            BatchPlan::Dynamic { .. } => chunk.len(),
            BatchPlan::Fixed { size } => size.max(1),
        };
        let mut data = preprocess(rec, chunk);
        // Padded rows stay zero; their outputs are dropped below.
        data.resize(rows * 3 * plane, 0.0);
        let flat = run(data, rows)?;
        if flat.len() != rows * dim {
            return Err(EngineError::Other(format!(
                "unexpected recognizer output size {} for batch {rows}, expected {}",
                flat.len(),
                rows * dim
            )));
        }
        for row in flat.chunks(dim).take(chunk.len()) {
            let embedding = Embedding::new(row.to_vec())
                .map_err(|e| EngineError::Other(format!("invalid embedding: {e}")))?;
            result.push(embedding);
        }
    }
    Ok(result)
}

/// An embedding model bound to an ONNX session.
pub struct Embedder {
    recognizer: Recognizer,
    plan: BatchPlan,
    session: Session,
}

impl Embedder {
    /// Loads `model` for `recognizer` on `target`.
    pub fn load(
        model: &Path,
        recognizer: Recognizer,
        target: ActiveTarget,
        plan: BatchPlan,
        cpu_threads: Option<usize>,
    ) -> Result<Self, EngineError> {
        Ok(Self {
            recognizer,
            plan,
            session: create_session(model, target, cpu_threads)?,
        })
    }

    /// The recognizer this embedder runs.
    pub fn recognizer(&self) -> Recognizer {
        self.recognizer
    }

    /// The batching plan in use.
    pub fn plan(&self) -> BatchPlan {
        self.plan
    }

    /// Embeds aligned 112x112 crops.
    pub fn embed(&mut self, faces: &[RgbImage]) -> Result<Vec<Embedding>, EngineError> {
        let side = ALIGNED_SIZE as usize;
        let session = &mut self.session;
        embed_batched(self.recognizer, faces, self.plan, &mut |data, rows| {
            let input = Tensor::from_array(([rows, 3, side, side], data))
                .map_err(|e| from_ort("building recognizer input", e))?;
            let outputs = session
                .run(ort::inputs!["data" => input])
                .map_err(|e| from_ort("recognizer run", e))?;
            let (_, flat) = outputs[0]
                .try_extract_tensor::<f32>()
                .map_err(|e| from_ort("reading recognizer output", e))?;
            Ok(flat.to_vec())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    const DIM: usize = 8;
    const PLANE: usize = 112 * 112;

    fn face(tag: u8) -> RgbImage {
        RgbImage::from_pixel(112, 112, Rgb([tag, 0, 0]))
    }

    /// Fake model: embedding of a crop = [first R value + 1, 1, 0, ...] (never zero, so
    /// padded zero crops still yield a valid vector). Records the batch sizes it was given.
    fn fake(
        batches: &mut Vec<usize>,
    ) -> impl FnMut(Vec<f32>, usize) -> Result<Vec<f32>, EngineError> + '_ {
        move |data, rows| {
            batches.push(rows);
            assert_eq!(data.len(), rows * 3 * PLANE, "input length");
            let mut out = vec![0f32; rows * DIM];
            for r in 0..rows {
                out[r * DIM] = data[r * 3 * PLANE] + 2.0; // SFace-style raw value + 2
                out[r * DIM + 1] = 1.0;
            }
            Ok(out)
        }
    }

    // SFace skips normalization, so the fake sees the raw tag. Its real dim is 128, so the
    // tests below use `embed_with_dim` through the dimension check instead.
    fn embed(
        faces: &[RgbImage],
        plan: BatchPlan,
        batches: &mut Vec<usize>,
        dim: usize,
    ) -> Result<Vec<Embedding>, EngineError> {
        let mut f = fake(batches);
        let mut padded = move |data: Vec<f32>, rows: usize| -> Result<Vec<f32>, EngineError> {
            let small = f(data, rows)?;
            // Widen the fake's DIM-wide rows to the model's real dimension.
            let mut out = vec![0f32; rows * dim];
            for r in 0..rows {
                out[r * dim..r * dim + DIM].copy_from_slice(&small[r * DIM..(r + 1) * DIM]);
            }
            Ok(out)
        };
        embed_batched(Recognizer::SFace, faces, plan, &mut padded)
    }

    #[test]
    fn fixed_plan_pads_partial_batches_and_returns_exactly_n() {
        let faces: Vec<_> = (0..11).map(|i| face(10 + i)).collect();
        let mut batches = Vec::new();
        let out = embed(&faces, BatchPlan::Fixed { size: 8 }, &mut batches, 128).expect("ok");
        assert_eq!(batches, vec![8, 8], "every run is full-size");
        assert_eq!(out.len(), 11);
        // Order preserved: embedding i came from crop i (first component ~ tag + 2).
        for (i, e) in out.iter().enumerate() {
            let expected = Embedding::new({
                let mut v = vec![0f32; 128];
                v[0] = (10 + i) as f32 + 2.0;
                v[1] = 1.0;
                v
            })
            .expect("valid");
            assert!(e.cosine(&expected).expect("dim") > 0.9999, "face {i}");
        }
    }

    #[test]
    fn fixed_plan_with_exact_multiple_does_not_add_a_run() {
        let faces: Vec<_> = (0..8).map(face).collect();
        let mut batches = Vec::new();
        let out = embed(&faces, BatchPlan::Fixed { size: 8 }, &mut batches, 128).expect("ok");
        assert_eq!((batches, out.len()), (vec![8], 8));
    }

    #[test]
    fn dynamic_plan_sends_actual_sizes() {
        let faces: Vec<_> = (0..10).map(face).collect();
        let mut batches = Vec::new();
        let out = embed(&faces, BatchPlan::Dynamic { max: 4 }, &mut batches, 128).expect("ok");
        assert_eq!(batches, vec![4, 4, 2]);
        assert_eq!(out.len(), 10);
    }

    #[test]
    fn no_faces_means_no_runs() {
        let mut batches = Vec::new();
        let out = embed(&[], BatchPlan::Fixed { size: 8 }, &mut batches, 128).expect("ok");
        assert!(out.is_empty() && batches.is_empty());
    }

    #[test]
    fn wrong_output_length_is_an_error() {
        let faces = [face(1)];
        let mut bad = |_: Vec<f32>, _: usize| -> Result<Vec<f32>, EngineError> { Ok(vec![1.0; 3]) };
        let err = embed_batched(
            Recognizer::SFace,
            &faces,
            BatchPlan::Dynamic { max: 4 },
            &mut bad,
        )
        .expect_err("must fail");
        assert!(matches!(err, EngineError::Other(_)), "{err:?}");
    }

    #[test]
    fn run_errors_propagate_unchanged() {
        let faces = [face(1)];
        let mut lost = |_: Vec<f32>, _: usize| -> Result<Vec<f32>, EngineError> {
            Err(EngineError::DeviceLost("gone".into()))
        };
        let err = embed_batched(
            Recognizer::SFace,
            &faces,
            BatchPlan::Dynamic { max: 4 },
            &mut lost,
        )
        .expect_err("must fail");
        assert_eq!(err, EngineError::DeviceLost("gone".into()));
    }

    #[test]
    fn dims_and_tags_are_per_recognizer() {
        assert_eq!(Recognizer::AuraFace.dim(), 512);
        assert_eq!(Recognizer::AuraFaceFp16.dim(), 512);
        assert_eq!(Recognizer::SFace.dim(), 128);
        assert_ne!(
            Recognizer::AuraFace.id_tag(),
            Recognizer::AuraFaceFp16.id_tag()
        );
        assert_ne!(Recognizer::AuraFace.id_tag(), Recognizer::SFace.id_tag());
    }

    #[test]
    fn preprocess_is_planar_rgb_with_per_model_normalization() {
        let img = RgbImage::from_pixel(112, 112, Rgb([255, 0, 127]));
        let aura = preprocess(Recognizer::AuraFace, std::slice::from_ref(&img));
        assert!((aura[0] - 1.0).abs() < 1e-6); // R
        assert!((aura[PLANE] + 1.0).abs() < 1e-6); // G
        assert!((aura[2 * PLANE] - (127.0 - 127.5) / 127.5).abs() < 1e-6); // B
        let sface = preprocess(Recognizer::SFace, &[img]);
        assert_eq!(
            (sface[0], sface[PLANE], sface[2 * PLANE]),
            (255.0, 0.0, 127.0)
        );
    }

    #[test]
    fn preprocess_batches_contiguously() {
        let a = RgbImage::from_pixel(112, 112, Rgb([255, 255, 255]));
        let b = RgbImage::from_pixel(112, 112, Rgb([0, 0, 0]));
        let out = preprocess(Recognizer::SFace, &[a, b]);
        assert_eq!(out.len(), 2 * 3 * PLANE);
        assert_eq!(out[0], 255.0);
        assert_eq!(out[3 * PLANE], 0.0);
    }
}
