//! Encoding between domain values and their SQLite representation.

use lumen_core::face::{FaceQuality, Landmarks};
use lumen_core::photo::PhotoStatus;
use lumen_core::ports::StoreError;

use crate::error::backend;

/// Embedding components as little-endian `f32` bytes.
pub(crate) fn f32s_to_blob(values: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(values.len() * 4);
    for v in values {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

/// Inverse of [`f32s_to_blob`]; rejects lengths that are not a multiple of 4.
pub(crate) fn blob_to_f32s(blob: &[u8]) -> Result<Vec<f32>, StoreError> {
    if !blob.len().is_multiple_of(4) {
        return Err(backend(format!(
            "corrupt float blob: {} bytes is not a multiple of 4",
            blob.len()
        )));
    }
    let (words, _) = blob.as_chunks::<4>();
    Ok(words.iter().map(|w| f32::from_le_bytes(*w)).collect())
}

pub(crate) fn landmarks_to_blob(l: &Landmarks) -> Vec<u8> {
    let flat: Vec<f32> = l.0.iter().flatten().copied().collect();
    f32s_to_blob(&flat)
}

pub(crate) fn blob_to_landmarks(blob: &[u8]) -> Result<Landmarks, StoreError> {
    let flat = blob_to_f32s(blob)?;
    if flat.len() != 10 {
        return Err(backend(format!(
            "corrupt landmarks blob: {} values, expected 10",
            flat.len()
        )));
    }
    let mut out = [[0.0f32; 2]; 5];
    for (i, point) in out.iter_mut().enumerate() {
        *point = [flat[i * 2], flat[i * 2 + 1]];
    }
    Ok(Landmarks(out))
}

pub(crate) fn status_str(s: PhotoStatus) -> &'static str {
    match s {
        PhotoStatus::Pending => "pending",
        PhotoStatus::Processing => "processing",
        PhotoStatus::Done => "done",
        PhotoStatus::Failed => "failed",
        PhotoStatus::Missing => "missing",
        PhotoStatus::Unsupported => "unsupported",
    }
}

pub(crate) fn parse_status(s: &str) -> Result<PhotoStatus, StoreError> {
    Ok(match s {
        "pending" => PhotoStatus::Pending,
        "processing" => PhotoStatus::Processing,
        "done" => PhotoStatus::Done,
        "failed" => PhotoStatus::Failed,
        "missing" => PhotoStatus::Missing,
        "unsupported" => PhotoStatus::Unsupported,
        other => return Err(backend(format!("unknown photo status {other:?}"))),
    })
}

pub(crate) fn quality_str(q: FaceQuality) -> &'static str {
    match q {
        FaceQuality::Good => "good",
        FaceQuality::LowQuality => "low",
    }
}

pub(crate) fn parse_quality(s: &str) -> Result<FaceQuality, StoreError> {
    match s {
        "good" => Ok(FaceQuality::Good),
        "low" => Ok(FaceQuality::LowQuality),
        other => Err(backend(format!("unknown face quality {other:?}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floats_roundtrip_bit_exact_including_odd_values() {
        let values = [0.0, -0.0, 1.0e-45, f32::MAX, -1.5, 0.1];
        let back = blob_to_f32s(&f32s_to_blob(&values)).expect("decode");
        for (a, b) in values.iter().zip(&back) {
            assert_eq!(a.to_bits(), b.to_bits());
        }
    }

    #[test]
    fn blob_is_little_endian() {
        assert_eq!(f32s_to_blob(&[1.0]), vec![0x00, 0x00, 0x80, 0x3f]);
    }

    #[test]
    fn misaligned_blob_is_rejected() {
        assert!(blob_to_f32s(&[1, 2, 3]).is_err());
    }

    #[test]
    fn landmarks_roundtrip_and_validate_length() {
        let l = Landmarks([[1.0, 2.0], [3.0, 4.0], [5.0, 6.0], [7.0, 8.0], [9.0, 10.0]]);
        assert_eq!(
            blob_to_landmarks(&landmarks_to_blob(&l)).expect("decode"),
            l
        );
        assert!(blob_to_landmarks(&f32s_to_blob(&[1.0, 2.0])).is_err());
    }

    #[test]
    fn status_and_quality_strings_roundtrip() {
        for s in [
            PhotoStatus::Pending,
            PhotoStatus::Processing,
            PhotoStatus::Done,
            PhotoStatus::Failed,
            PhotoStatus::Missing,
            PhotoStatus::Unsupported,
        ] {
            assert_eq!(parse_status(status_str(s)).expect("parse"), s);
        }
        for q in [FaceQuality::Good, FaceQuality::LowQuality] {
            assert_eq!(parse_quality(quality_str(q)).expect("parse"), q);
        }
        assert!(parse_status("bogus").is_err());
        assert!(parse_quality("bogus").is_err());
    }
}
