//! Face embedding models: AuraFace (FP32 / FP16) and SFace.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use image::RgbImage;
use ort::session::Session;
use ort::value::Tensor;

use crate::align::ALIGNED_SIZE;
use crate::engine::{ExecutionTarget, create_session};

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Recognizer {
    #[value(name = "auraface")]
    AuraFace,
    #[value(name = "auraface-fp16")]
    AuraFaceFp16,
    #[value(name = "sface")]
    SFace,
}

impl Recognizer {
    pub fn file_name(self) -> &'static str {
        match self {
            Self::AuraFace => "auraface_glintr100.onnx",
            Self::AuraFaceFp16 => "auraface_glintr100_fp16.onnx",
            Self::SFace => "face_recognition_sface_2021dec.onnx",
        }
    }

    pub fn input_name(self) -> &'static str {
        "data"
    }

    pub fn dim(self) -> usize {
        match self {
            Self::SFace => 128,
            _ => 512,
        }
    }

    /// Largest batch sent per `Run`. On DirectML AuraFace fails for batch > 1 (the final
    /// `/features/BatchNormalization` over a 2D tensor raises 80070057), so DML uses 1.
    /// `M0_MAX_BATCH` overrides it for experiments.
    pub fn max_batch(self, target: ExecutionTarget) -> usize {
        if let Some(n) = std::env::var("M0_MAX_BATCH")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
        {
            return n.max(1);
        }
        match (self, target) {
            (Self::SFace, _) | (_, ExecutionTarget::DirectMl) => 1,
            _ => 16,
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

/// Directory holding the ONNX files (`<repo>/models`, or `M0_MODELS_DIR`).
pub fn models_dir() -> PathBuf {
    std::env::var_os("M0_MODELS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../models"))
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

pub fn l2_normalize(v: &mut [f32]) {
    let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        v.iter_mut().for_each(|x| *x /= norm);
    }
}

pub fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    let dot: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    let na = a.iter().map(|x| x * x).sum::<f32>().sqrt();
    let nb = b.iter().map(|x| x * x).sum::<f32>().sqrt();
    if na == 0.0 || nb == 0.0 {
        0.0
    } else {
        dot / (na * nb)
    }
}

pub struct Embedder {
    pub recognizer: Recognizer,
    target: ExecutionTarget,
    session: Session,
}

impl Embedder {
    pub fn load(rec: Recognizer, dir: &Path, target: ExecutionTarget) -> Result<Self> {
        Ok(Self {
            recognizer: rec,
            target,
            session: create_session(&dir.join(rec.file_name()), target)?,
        })
    }

    pub fn session(&self) -> &Session {
        &self.session
    }

    /// Embeds aligned 112x112 crops (any count; internally batched). Outputs are L2-normalized.
    pub fn embed(&mut self, faces: &[RgbImage]) -> Result<Vec<Vec<f32>>> {
        let dim = self.recognizer.dim();
        let mut result = Vec::with_capacity(faces.len());
        for chunk in faces.chunks(self.recognizer.max_batch(self.target)) {
            let n = chunk.len();
            let data = preprocess(self.recognizer, chunk);
            let side = ALIGNED_SIZE as usize;
            let input = Tensor::from_array(([n, 3, side, side], data))?;
            let outputs = self
                .session
                .run(ort::inputs![self.recognizer.input_name() => input])
                .context("recognizer run failed")?;
            let (_, flat) = outputs[0].try_extract_tensor::<f32>()?;
            if flat.len() != n * dim {
                bail!(
                    "unexpected output size {} for batch {n}, expected {}",
                    flat.len(),
                    n * dim
                );
            }
            for row in flat.chunks(dim) {
                let mut e = row.to_vec();
                l2_normalize(&mut e);
                result.push(e);
            }
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    #[test]
    fn l2_normalize_gives_unit_norm() {
        let mut v = vec![3.0, 4.0];
        l2_normalize(&mut v);
        assert!((v[0] - 0.6).abs() < 1e-6 && (v[1] - 0.8).abs() < 1e-6);
        let mut z = vec![0.0, 0.0];
        l2_normalize(&mut z);
        assert_eq!(z, vec![0.0, 0.0]);
    }

    #[test]
    fn cosine_similarity_known_values() {
        assert!((cosine_similarity(&[1.0, 0.0], &[1.0, 0.0]) - 1.0).abs() < 1e-6);
        assert!(cosine_similarity(&[1.0, 0.0], &[0.0, 1.0]).abs() < 1e-6);
        assert!((cosine_similarity(&[1.0, 2.0], &[-1.0, -2.0]) + 1.0).abs() < 1e-6);
        assert_eq!(cosine_similarity(&[0.0, 0.0], &[1.0, 1.0]), 0.0);
    }

    #[test]
    fn preprocess_is_planar_rgb_with_per_model_normalization() {
        let img = RgbImage::from_pixel(112, 112, Rgb([255, 0, 127]));
        let plane = 112 * 112;
        let aura = preprocess(Recognizer::AuraFace, std::slice::from_ref(&img));
        assert!((aura[0] - 1.0).abs() < 1e-6); // R
        assert!((aura[plane] + 1.0).abs() < 1e-6); // G
        assert!((aura[2 * plane] - (127.0 - 127.5) / 127.5).abs() < 1e-6); // B
        let sface = preprocess(Recognizer::SFace, &[img]);
        assert_eq!(
            (sface[0], sface[plane], sface[2 * plane]),
            (255.0, 0.0, 127.0)
        );
    }

    #[test]
    fn preprocess_batches_contiguously() {
        let a = RgbImage::from_pixel(112, 112, Rgb([255, 255, 255]));
        let b = RgbImage::from_pixel(112, 112, Rgb([0, 0, 0]));
        let out = preprocess(Recognizer::SFace, &[a, b]);
        assert_eq!(out.len(), 2 * 3 * 112 * 112);
        assert_eq!(out[0], 255.0);
        assert_eq!(out[3 * 112 * 112], 0.0);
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

    #[test]
    fn auraface_outputs_512_dim_unit_vectors() {
        if crate::testing::model(Recognizer::AuraFace.file_name()).is_none() {
            return;
        }
        let mut e =
            Embedder::load(Recognizer::AuraFace, &models_dir(), ExecutionTarget::Cpu).unwrap();
        let out = e.embed(&[noise_face(1), noise_face(9)]).unwrap();
        assert_eq!(out.len(), 2);
        for v in &out {
            assert_eq!(v.len(), 512);
            let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
            assert!((norm - 1.0).abs() < 1e-4);
        }
    }

    #[test]
    fn sface_outputs_128_dim() {
        if crate::testing::model(Recognizer::SFace.file_name()).is_none() {
            return;
        }
        let mut e = Embedder::load(Recognizer::SFace, &models_dir(), ExecutionTarget::Cpu).unwrap();
        let out = e.embed(&[noise_face(3)]).unwrap();
        assert_eq!(out[0].len(), 128);
    }
}
