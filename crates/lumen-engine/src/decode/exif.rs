//! Minimal EXIF reader: only the orientation tag of a JPEG.

/// The eight EXIF orientations. The value is what the camera recorded; applying
/// it yields the upright image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Orientation {
    /// 1: as stored.
    Normal,
    /// 2: mirrored horizontally.
    FlipH,
    /// 3: rotated 180 degrees.
    Rotate180,
    /// 4: mirrored vertically.
    FlipV,
    /// 5: transposed (mirror across the main diagonal).
    Transpose,
    /// 6: must be rotated 90 degrees clockwise to be upright.
    Rotate90,
    /// 7: transversed (mirror across the anti-diagonal).
    Transverse,
    /// 8: must be rotated 270 degrees clockwise to be upright.
    Rotate270,
}

impl Orientation {
    /// Maps the EXIF tag value (1..=8); anything else is treated as normal.
    pub fn from_exif(value: u16) -> Self {
        match value {
            2 => Self::FlipH,
            3 => Self::Rotate180,
            4 => Self::FlipV,
            5 => Self::Transpose,
            6 => Self::Rotate90,
            7 => Self::Transverse,
            8 => Self::Rotate270,
            _ => Self::Normal,
        }
    }

    /// True when the upright image has width and height swapped.
    pub fn swaps_axes(self) -> bool {
        matches!(
            self,
            Self::Transpose | Self::Rotate90 | Self::Transverse | Self::Rotate270
        )
    }
}

/// Reads the orientation from the first EXIF APP1 segment of a JPEG.
/// Returns [`Orientation::Normal`] when absent or malformed.
pub fn jpeg_orientation(jpeg: &[u8]) -> Orientation {
    exif_tiff_block(jpeg)
        .and_then(tiff_orientation)
        .map_or(Orientation::Normal, Orientation::from_exif)
}

/// Finds the TIFF block of the first `Exif\0\0` APP1 segment before the scan data.
fn exif_tiff_block(jpeg: &[u8]) -> Option<&[u8]> {
    if jpeg.get(..2)? != [0xFF, 0xD8] {
        return None;
    }
    let mut pos = 2;
    loop {
        // Skip fill bytes, then read the marker.
        while *jpeg.get(pos)? == 0xFF && *jpeg.get(pos + 1)? == 0xFF {
            pos += 1;
        }
        if *jpeg.get(pos)? != 0xFF {
            return None;
        }
        let marker = *jpeg.get(pos + 1)?;
        pos += 2;
        match marker {
            // Start of scan / end of image: no more metadata.
            0xDA | 0xD9 => return None,
            // Standalone markers without a length.
            0x01 | 0xD0..=0xD8 => continue,
            _ => {}
        }
        let len = u16::from_be_bytes([*jpeg.get(pos)?, *jpeg.get(pos + 1)?]) as usize;
        if len < 2 {
            return None;
        }
        let payload = jpeg.get(pos + 2..pos + len)?;
        if marker == 0xE1 && payload.starts_with(b"Exif\0\0") {
            return Some(&payload[6..]);
        }
        pos += len;
    }
}

/// Reads the orientation tag from a TIFF block (the bytes after `Exif\0\0`).
pub fn tiff_orientation(tiff: &[u8]) -> Option<u16> {
    let big = match tiff.get(..2)? {
        b"MM" => true,
        b"II" => false,
        _ => return None,
    };
    let u16_at = |o: usize| -> Option<u16> {
        let b = [*tiff.get(o)?, *tiff.get(o + 1)?];
        Some(if big {
            u16::from_be_bytes(b)
        } else {
            u16::from_le_bytes(b)
        })
    };
    let u32_at = |o: usize| -> Option<u32> {
        let b = [
            *tiff.get(o)?,
            *tiff.get(o + 1)?,
            *tiff.get(o + 2)?,
            *tiff.get(o + 3)?,
        ];
        Some(if big {
            u32::from_be_bytes(b)
        } else {
            u32::from_le_bytes(b)
        })
    };
    if u16_at(2)? != 42 {
        return None;
    }
    let ifd = u32_at(4)? as usize;
    let count = u16_at(ifd)? as usize;
    for i in 0..count {
        let entry = ifd + 2 + i * 12;
        if u16_at(entry)? == 0x0112 {
            // Type SHORT, count 1: the value sits in the first two bytes of the value field.
            return u16_at(entry + 8);
        }
    }
    None
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A TIFF block with a single orientation entry.
    pub(crate) fn tiff_block(big_endian: bool, value: u16) -> Vec<u8> {
        let u16b = |v: u16| {
            if big_endian {
                v.to_be_bytes()
            } else {
                v.to_le_bytes()
            }
        };
        let u32b = |v: u32| {
            if big_endian {
                v.to_be_bytes()
            } else {
                v.to_le_bytes()
            }
        };
        let mut t = Vec::new();
        t.extend_from_slice(if big_endian { b"MM" } else { b"II" });
        t.extend_from_slice(&u16b(42));
        t.extend_from_slice(&u32b(8));
        t.extend_from_slice(&u16b(1)); // one entry
        t.extend_from_slice(&u16b(0x0112));
        t.extend_from_slice(&u16b(3)); // SHORT
        t.extend_from_slice(&u32b(1));
        t.extend_from_slice(&u16b(value));
        t.extend_from_slice(&[0, 0]);
        t.extend_from_slice(&u32b(0)); // no next IFD
        t
    }

    /// Wraps a TIFF block into a JPEG-like byte stream: SOI, APP1(Exif), then SOS.
    pub(crate) fn jpeg_with_exif(tiff: &[u8]) -> Vec<u8> {
        let mut out = vec![0xFF, 0xD8];
        let len = (2 + 6 + tiff.len()) as u16;
        out.extend_from_slice(&[0xFF, 0xE1]);
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(b"Exif\0\0");
        out.extend_from_slice(tiff);
        out.extend_from_slice(&[0xFF, 0xDA, 0x00, 0x02]);
        out
    }

    #[test]
    fn reads_every_orientation_in_both_byte_orders() {
        for big in [false, true] {
            for v in 1..=8u16 {
                let jpeg = jpeg_with_exif(&tiff_block(big, v));
                assert_eq!(jpeg_orientation(&jpeg), Orientation::from_exif(v));
                assert_eq!(tiff_orientation(&tiff_block(big, v)), Some(v));
            }
        }
    }

    #[test]
    fn defaults_to_normal_without_exif_or_with_garbage() {
        assert_eq!(
            jpeg_orientation(&[0xFF, 0xD8, 0xFF, 0xDA]),
            Orientation::Normal
        );
        assert_eq!(jpeg_orientation(&[]), Orientation::Normal);
        assert_eq!(jpeg_orientation(&[1, 2, 3]), Orientation::Normal);
        let mut bad = jpeg_with_exif(&tiff_block(false, 6));
        bad.truncate(14);
        assert_eq!(jpeg_orientation(&bad), Orientation::Normal);
    }

    #[test]
    fn out_of_range_values_are_normal() {
        assert_eq!(Orientation::from_exif(0), Orientation::Normal);
        assert_eq!(Orientation::from_exif(9), Orientation::Normal);
    }

    #[test]
    fn axis_swap_is_true_for_5_to_8() {
        for v in 1..=8u16 {
            assert_eq!(Orientation::from_exif(v).swaps_axes(), v >= 5, "{v}");
        }
    }
}
