//! Applies an EXIF orientation to a packed RGB8 buffer.

use super::exif::Orientation;

/// Returns the upright pixels and their (width, height).
pub fn apply_orientation(
    rgb: Vec<u8>,
    width: u32,
    height: u32,
    orientation: Orientation,
) -> (Vec<u8>, u32, u32) {
    if orientation == Orientation::Normal {
        return (rgb, width, height);
    }
    let (w, h) = (width as usize, height as usize);
    let (ow, oh) = if orientation.swaps_axes() {
        (h, w)
    } else {
        (w, h)
    };
    let mut out = vec![0u8; rgb.len()];
    for y in 0..oh {
        for x in 0..ow {
            let (sx, sy) = match orientation {
                Orientation::Normal => (x, y),
                Orientation::FlipH => (w - 1 - x, y),
                Orientation::Rotate180 => (w - 1 - x, h - 1 - y),
                Orientation::FlipV => (x, h - 1 - y),
                Orientation::Transpose => (y, x),
                Orientation::Rotate90 => (y, h - 1 - x),
                Orientation::Transverse => (w - 1 - y, h - 1 - x),
                Orientation::Rotate270 => (w - 1 - y, x),
            };
            let s = (sy * w + sx) * 3;
            let d = (y * ow + x) * 3;
            out[d..d + 3].copy_from_slice(&rgb[s..s + 3]);
        }
    }
    (out, ow as u32, oh as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 3x2 image with unique pixels: value = (y * 3 + x) as u8 in all channels.
    fn sample() -> Vec<u8> {
        (0..6u8).flat_map(|v| [v, v, v]).collect()
    }

    fn firsts(buf: &[u8]) -> Vec<u8> {
        buf.chunks(3).map(|p| p[0]).collect()
    }

    // Source layout (w=3, h=2):
    //   0 1 2
    //   3 4 5
    #[test]
    fn all_eight_orientations_move_pixels_correctly() {
        let cases: [(Orientation, u32, u32, [u8; 6]); 8] = [
            (Orientation::Normal, 3, 2, [0, 1, 2, 3, 4, 5]),
            (Orientation::FlipH, 3, 2, [2, 1, 0, 5, 4, 3]),
            (Orientation::Rotate180, 3, 2, [5, 4, 3, 2, 1, 0]),
            (Orientation::FlipV, 3, 2, [3, 4, 5, 0, 1, 2]),
            // transpose: out(x', y') = src(y', x'); out is 2 wide, 3 tall
            (Orientation::Transpose, 2, 3, [0, 3, 1, 4, 2, 5]),
            // rotate 90 clockwise
            (Orientation::Rotate90, 2, 3, [3, 0, 4, 1, 5, 2]),
            // transverse
            (Orientation::Transverse, 2, 3, [5, 2, 4, 1, 3, 0]),
            // rotate 270 clockwise
            (Orientation::Rotate270, 2, 3, [2, 5, 1, 4, 0, 3]),
        ];
        for (o, ew, eh, expected) in cases {
            let (out, w, h) = apply_orientation(sample(), 3, 2, o);
            assert_eq!((w, h), (ew, eh), "{o:?} dims");
            assert_eq!(firsts(&out), expected, "{o:?} pixels");
        }
    }
}
