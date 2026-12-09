//! Deterministic fake engine for the chaos, CLI and app-service tests.
//!
//! Derives 0-3 faces, their boxes and embeddings from a BLAKE3 hash of the decoded
//! pixels: no ONNX, same output on every run, different images give different faces.

use std::time::Duration;

use crate::face::{
    AnalyzedFace, BoundingBox, Detection, Embedding, FaceQuality, Landmarks, MIN_FACE_PX,
};
use crate::ports::{DecodedImage, EngineError, FaceEngine};

/// Model id stored per face.
pub const MODEL_ID: &str = "deterministic-v1";

/// Environment variable with a per-image delay in milliseconds, so tests can make a
/// run long enough to be killed in the middle.
pub const DELAY_ENV: &str = "LUMEN_TEST_ENGINE_DELAY_MS";

/// Embedding dimension of the fake model.
pub const DIM: usize = 32;

/// Engine over [`faces_for`].
#[derive(Debug, Default)]
pub struct DeterministicEngine {
    delay: Duration,
}

impl DeterministicEngine {
    /// Engine that sleeps `delay` per image, so a run lasts long enough to be paused or killed.
    pub fn with_delay(delay: Duration) -> Self {
        Self { delay }
    }

    /// Reads the optional delay from [`DELAY_ENV`].
    pub fn from_env() -> Self {
        let millis = std::env::var(DELAY_ENV)
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0);
        Self {
            delay: Duration::from_millis(millis),
        }
    }
}

impl FaceEngine for DeterministicEngine {
    fn analyze(&mut self, image: &DecodedImage) -> Result<Vec<AnalyzedFace>, EngineError> {
        if !self.delay.is_zero() {
            std::thread::sleep(self.delay);
        }
        Ok(faces_for(image))
    }

    fn model_id(&self) -> &str {
        MODEL_ID
    }
}

/// The faces the fake model "finds" in `image`.
pub fn faces_for(image: &DecodedImage) -> Vec<AnalyzedFace> {
    let mut hasher = blake3::Hasher::new();
    hasher.update(&image.width.to_le_bytes());
    hasher.update(&image.height.to_le_bytes());
    hasher.update(&image.rgb);
    let digest = *hasher.finalize().as_bytes();
    let count = match digest[0] % 8 {
        0 => 0,
        1..=4 => 1,
        5 | 6 => 2,
        _ => 3,
    };
    (0..count).map(|i| face_from(&digest, i)).collect()
}

fn face_from(digest: &[u8; 32], index: u8) -> AnalyzedFace {
    let mut hasher = blake3::Hasher::new();
    hasher.update(digest);
    hasher.update(&[index]);
    let mut bytes = [0u8; DIM + 16];
    hasher.finalize_xof().fill(&mut bytes);

    let embedding = Embedding::new(
        bytes[..DIM]
            .iter()
            .map(|b| (f32::from(*b) - 127.5) / 127.5)
            .collect(),
    )
    .expect("bytes minus 127.5 are never all zero");

    let mut rest = bytes[DIM..].iter().map(|b| f32::from(*b));
    let mut next = || rest.next().unwrap_or(0.0);
    let bbox = BoundingBox {
        x: next(),
        y: next(),
        width: 24.0 + next() * 176.0 / 255.0,
        height: 24.0 + next() * 176.0 / 255.0,
    };
    let landmarks = Landmarks(std::array::from_fn(|_| {
        [
            bbox.x + bbox.width * next() / 255.0,
            bbox.y + bbox.height * next() / 255.0,
        ]
    }));
    AnalyzedFace {
        detection: Detection {
            bbox,
            landmarks,
            score: 0.5 + next() / 512.0,
        },
        embedding,
        quality: FaceQuality::from_bbox(&bbox, MIN_FACE_PX),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(seed: u32) -> DecodedImage {
        let rgb: Vec<u8> = (0..48u32)
            .map(|i| (i.wrapping_mul(31).wrapping_add(seed.wrapping_mul(7919)) % 251) as u8)
            .collect();
        DecodedImage {
            width: 4,
            height: 4,
            rgb,
        }
    }

    #[test]
    fn same_pixels_give_identical_faces() {
        assert_eq!(faces_for(&image(3)), faces_for(&image(3)));
    }

    #[test]
    fn different_pixels_give_different_faces() {
        let faces: Vec<_> = (0..40).flat_map(|s| faces_for(&image(s))).collect();
        for (i, a) in faces.iter().enumerate() {
            for b in &faces[i + 1..] {
                assert_ne!(a.embedding, b.embedding);
            }
        }
    }

    #[test]
    fn images_yield_zero_to_three_faces_good_and_low_quality() {
        let all: Vec<_> = (0..300).map(|s| faces_for(&image(s))).collect();
        for n in 0..=3 {
            assert!(all.iter().any(|f| f.len() == n), "no image with {n} faces");
        }
        assert!(all.iter().all(|f| f.len() <= 3));
        let faces: Vec<_> = all.iter().flatten().collect();
        assert!(faces.iter().any(|f| f.quality == FaceQuality::Good));
        assert!(faces.iter().any(|f| f.quality == FaceQuality::LowQuality));
    }

    #[test]
    fn embeddings_are_unit_length_with_the_declared_dimension() {
        for face in (0..50).flat_map(|s| faces_for(&image(s))) {
            assert_eq!(face.embedding.dim(), DIM);
            let norm: f32 = face.embedding.as_slice().iter().map(|v| v * v).sum();
            assert!((norm - 1.0).abs() < 1e-4, "{norm}");
        }
    }

    #[test]
    fn the_engine_reports_its_model_and_matches_faces_for() {
        let mut engine = DeterministicEngine::default();
        assert_eq!(engine.model_id(), "deterministic-v1");
        assert_eq!(
            engine.analyze(&image(9)).expect("analyze"),
            faces_for(&image(9))
        );
    }
}
