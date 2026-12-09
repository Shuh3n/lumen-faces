//! Face geometry, embeddings and quality.

/// Faces whose shorter bbox side is below this many pixels are low quality.
pub const MIN_FACE_PX: f32 = 40.0;

/// Axis-aligned face box in image pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoundingBox {
    /// Left edge.
    pub x: f32,
    /// Top edge.
    pub y: f32,
    /// Width.
    pub width: f32,
    /// Height.
    pub height: f32,
}

impl BoundingBox {
    /// Length of the shorter side.
    pub fn shorter_side(&self) -> f32 {
        self.width.min(self.height)
    }
}

/// Five facial landmarks: eyes, nose, mouth corners (image pixels).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Landmarks(pub [[f32; 2]; 5]);

/// Raw detector output.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Detection {
    /// Face box.
    pub bbox: BoundingBox,
    /// Five landmarks.
    pub landmarks: Landmarks,
    /// Detector confidence.
    pub score: f32,
}

/// Whether a face is good enough for automatic assignment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FaceQuality {
    /// Eligible for auto-assignment and enrollment.
    Good,
    /// Too small: always goes to review.
    LowQuality,
}

impl FaceQuality {
    /// Classifies a box against a minimum shorter-side size in pixels.
    pub fn from_bbox(bbox: &BoundingBox, min_px: f32) -> Self {
        if bbox.shorter_side() < min_px {
            Self::LowQuality
        } else {
            Self::Good
        }
    }
}

/// Embedding construction or comparison errors.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum EmbeddingError {
    /// No components.
    #[error("embedding is empty")]
    Empty,
    /// Zero or non-finite norm: cannot normalize.
    #[error("embedding has zero or non-finite norm")]
    InvalidNorm,
    /// Two embeddings of different dimension were compared.
    #[error("embedding dimension mismatch: {left} vs {right}")]
    DimensionMismatch {
        /// Dimension of the left operand.
        left: usize,
        /// Dimension of the right operand.
        right: usize,
    },
}

/// An L2-normalized face embedding.
#[derive(Clone, Debug, PartialEq)]
pub struct Embedding(Vec<f32>);

impl Embedding {
    /// Normalizes `values` to unit length.
    pub fn new(mut values: Vec<f32>) -> Result<Self, EmbeddingError> {
        if values.is_empty() {
            return Err(EmbeddingError::Empty);
        }
        let norm = values.iter().map(|v| v * v).sum::<f32>().sqrt();
        if !norm.is_finite() || norm == 0.0 {
            return Err(EmbeddingError::InvalidNorm);
        }
        for v in &mut values {
            *v /= norm;
        }
        Ok(Self(values))
    }

    /// Rebuilds an embedding from components that were already normalized
    /// (e.g. read back from storage), without normalizing again, so the
    /// round trip is bit-exact. Rejects empty or non-finite input.
    pub fn from_normalized(values: Vec<f32>) -> Result<Self, EmbeddingError> {
        if values.is_empty() {
            return Err(EmbeddingError::Empty);
        }
        if values.iter().any(|v| !v.is_finite()) {
            return Err(EmbeddingError::InvalidNorm);
        }
        Ok(Self(values))
    }

    /// Number of components.
    pub fn dim(&self) -> usize {
        self.0.len()
    }

    /// The unit-length components.
    pub fn as_slice(&self) -> &[f32] {
        &self.0
    }

    /// Cosine similarity (dot product of unit vectors).
    pub fn cosine(&self, other: &Embedding) -> Result<f32, EmbeddingError> {
        if self.dim() != other.dim() {
            return Err(EmbeddingError::DimensionMismatch {
                left: self.dim(),
                right: other.dim(),
            });
        }
        Ok(self.0.iter().zip(&other.0).map(|(a, b)| a * b).sum())
    }
}

/// A detected face with its embedding.
#[derive(Clone, Debug, PartialEq)]
pub struct AnalyzedFace {
    /// Detector output.
    pub detection: Detection,
    /// Face embedding.
    pub embedding: Embedding,
    /// Quality class.
    pub quality: FaceQuality,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bbox(w: f32, h: f32) -> BoundingBox {
        BoundingBox {
            x: 0.0,
            y: 0.0,
            width: w,
            height: h,
        }
    }

    #[test]
    fn embedding_is_normalized() {
        let e = Embedding::new(vec![3.0, 4.0]).expect("valid");
        assert!((e.as_slice()[0] - 0.6).abs() < 1e-6);
        assert!((e.as_slice()[1] - 0.8).abs() < 1e-6);
        let n: f32 = e.as_slice().iter().map(|v| v * v).sum();
        assert!((n - 1.0).abs() < 1e-6);
    }

    #[test]
    fn from_normalized_keeps_components_bit_exact() {
        let original = Embedding::new(vec![0.3, -1.7, 2.9, 0.01]).expect("valid");
        let restored = Embedding::from_normalized(original.as_slice().to_vec()).expect("valid");
        assert_eq!(restored, original);
        for (a, b) in restored.as_slice().iter().zip(original.as_slice()) {
            assert_eq!(a.to_bits(), b.to_bits());
        }
    }

    #[test]
    fn from_normalized_rejects_empty_and_non_finite() {
        assert_eq!(
            Embedding::from_normalized(vec![]),
            Err(EmbeddingError::Empty)
        );
        assert_eq!(
            Embedding::from_normalized(vec![0.5, f32::NAN]),
            Err(EmbeddingError::InvalidNorm)
        );
        assert_eq!(
            Embedding::from_normalized(vec![f32::INFINITY]),
            Err(EmbeddingError::InvalidNorm)
        );
    }

    #[test]
    fn embedding_rejects_bad_input() {
        assert_eq!(Embedding::new(vec![]), Err(EmbeddingError::Empty));
        assert_eq!(
            Embedding::new(vec![0.0, 0.0]),
            Err(EmbeddingError::InvalidNorm)
        );
        assert_eq!(
            Embedding::new(vec![f32::NAN, 1.0]),
            Err(EmbeddingError::InvalidNorm)
        );
    }

    #[test]
    fn cosine_of_identical_orthogonal_opposite() {
        let a = Embedding::new(vec![1.0, 0.0]).expect("valid");
        let b = Embedding::new(vec![0.0, 2.0]).expect("valid");
        let c = Embedding::new(vec![-5.0, 0.0]).expect("valid");
        assert!((a.cosine(&a).expect("same dim") - 1.0).abs() < 1e-6);
        assert!(a.cosine(&b).expect("same dim").abs() < 1e-6);
        assert!((a.cosine(&c).expect("same dim") + 1.0).abs() < 1e-6);
    }

    #[test]
    fn cosine_dimension_mismatch_is_an_error() {
        let a = Embedding::new(vec![1.0, 0.0]).expect("valid");
        let b = Embedding::new(vec![1.0, 0.0, 0.0]).expect("valid");
        assert_eq!(
            a.cosine(&b),
            Err(EmbeddingError::DimensionMismatch { left: 2, right: 3 })
        );
    }

    #[test]
    fn quality_uses_shorter_side() {
        assert_eq!(
            FaceQuality::from_bbox(&bbox(100.0, 39.0), MIN_FACE_PX),
            FaceQuality::LowQuality
        );
        assert_eq!(
            FaceQuality::from_bbox(&bbox(100.0, 40.0), MIN_FACE_PX),
            FaceQuality::Good
        );
        assert_eq!(
            FaceQuality::from_bbox(&bbox(100.0, 40.0), 50.0),
            FaceQuality::LowQuality
        );
    }
}
