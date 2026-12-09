//! 5-point similarity alignment to the 112x112 ArcFace template.

use image::{Rgb, RgbImage};
use lumen_core::ports::DecodedImage;

/// Side of the aligned face crop.
pub const ALIGNED_SIZE: u32 = 112;

/// Standard ArcFace 112x112 landmark template.
pub const ARCFACE_TEMPLATE: [[f32; 2]; 5] = [
    [38.2946, 51.6963],
    [73.5318, 51.5014],
    [56.0252, 71.7366],
    [41.5493, 92.3655],
    [70.7299, 92.2041],
];

/// Similarity transform `dst = [[a, -b], [b, a]] * src + [tx, ty]` (rotation + uniform scale + shift).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Similarity {
    /// Scale * cos(theta).
    pub a: f64,
    /// Scale * sin(theta).
    pub b: f64,
    /// X translation.
    pub tx: f64,
    /// Y translation.
    pub ty: f64,
}

impl Similarity {
    /// Applies the transform to a point.
    pub fn apply(&self, p: [f64; 2]) -> [f64; 2] {
        [
            self.a * p[0] - self.b * p[1] + self.tx,
            self.b * p[0] + self.a * p[1] + self.ty,
        ]
    }

    /// The inverse transform.
    pub fn inverse(&self) -> Similarity {
        let d = self.a * self.a + self.b * self.b;
        let (ia, ib) = (self.a / d, -self.b / d);
        Similarity {
            a: ia,
            b: ib,
            tx: -(ia * self.tx - ib * self.ty),
            ty: -(ib * self.tx + ia * self.ty),
        }
    }
}

/// Least-squares similarity transform (Umeyama, no reflection) mapping `src` onto `dst`.
/// In 2D the optimal rotation+scale has a closed form, so no SVD is needed.
pub fn estimate_similarity(src: &[[f32; 2]; 5], dst: &[[f32; 2]; 5]) -> Similarity {
    let n = 5.0;
    let mean = |pts: &[[f32; 2]; 5]| {
        let (sx, sy) = pts
            .iter()
            .fold((0.0, 0.0), |(x, y), p| (x + p[0] as f64, y + p[1] as f64));
        [sx / n, sy / n]
    };
    let (ms, md) = (mean(src), mean(dst));
    let (mut num_a, mut num_b, mut den) = (0.0, 0.0, 0.0);
    for (s, d) in src.iter().zip(dst) {
        let (sx, sy) = (s[0] as f64 - ms[0], s[1] as f64 - ms[1]);
        let (dx, dy) = (d[0] as f64 - md[0], d[1] as f64 - md[1]);
        num_a += sx * dx + sy * dy;
        num_b += sx * dy - sy * dx;
        den += sx * sx + sy * sy;
    }
    let (a, b) = if den > 0.0 {
        (num_a / den, num_b / den)
    } else {
        (1.0, 0.0)
    };
    Similarity {
        a,
        b,
        tx: md[0] - (a * ms[0] - b * ms[1]),
        ty: md[1] - (b * ms[0] + a * ms[1]),
    }
}

fn sample_bilinear(img: &DecodedImage, x: f64, y: f64) -> [f32; 3] {
    let (w, h) = (img.width as i64, img.height as i64);
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = ((x - x0) as f32, (y - y0) as f32);
    let (x0, y0) = (x0 as i64, y0 as i64);
    let px = |xx: i64, yy: i64| -> [f32; 3] {
        if xx < 0 || yy < 0 || xx >= w || yy >= h {
            [0.0; 3]
        } else {
            let i = (yy as usize * img.width as usize + xx as usize) * 3;
            [
                img.rgb[i] as f32,
                img.rgb[i + 1] as f32,
                img.rgb[i + 2] as f32,
            ]
        }
    };
    let (p00, p10, p01, p11) = (
        px(x0, y0),
        px(x0 + 1, y0),
        px(x0, y0 + 1),
        px(x0 + 1, y0 + 1),
    );
    let mut out = [0f32; 3];
    for c in 0..3 {
        let top = p00[c] * (1.0 - fx) + p10[c] * fx;
        let bot = p01[c] * (1.0 - fx) + p11[c] * fx;
        out[c] = top * (1.0 - fy) + bot * fy;
    }
    out
}

/// Warps `img` into a 112x112 crop using `t` (source -> crop). Bilinear, zero border.
pub fn warp(img: &DecodedImage, t: &Similarity) -> RgbImage {
    let inv = t.inverse();
    let mut out = RgbImage::new(ALIGNED_SIZE, ALIGNED_SIZE);
    for y in 0..ALIGNED_SIZE {
        for x in 0..ALIGNED_SIZE {
            let s = inv.apply([x as f64, y as f64]);
            let v = sample_bilinear(img, s[0], s[1]);
            out.put_pixel(
                x,
                y,
                Rgb([v[0].round() as u8, v[1].round() as u8, v[2].round() as u8]),
            );
        }
    }
    out
}

/// Aligns a face given its 5 landmarks (in `img` coordinates) to the ArcFace template.
pub fn align_face(img: &DecodedImage, landmarks: &[[f32; 2]; 5]) -> RgbImage {
    warp(img, &estimate_similarity(landmarks, &ARCFACE_TEMPLATE))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, eps: f64) -> bool {
        (a - b).abs() < eps
    }

    fn solid(w: u32, h: u32, v: u8) -> DecodedImage {
        DecodedImage {
            width: w,
            height: h,
            rgb: vec![v; (w * h * 3) as usize],
        }
    }

    #[test]
    fn identity_when_src_equals_template() {
        let t = estimate_similarity(&ARCFACE_TEMPLATE, &ARCFACE_TEMPLATE);
        assert!(close(t.a, 1.0, 1e-9) && close(t.b, 0.0, 1e-9));
        assert!(close(t.tx, 0.0, 1e-6) && close(t.ty, 0.0, 1e-6));
    }

    #[test]
    fn recovers_known_scale_rotation_translation() {
        // dst = s*R(theta)*src + t, applied to the template as src.
        let (s, theta) = (2.5f64, 0.3f64);
        let (a, b) = (s * theta.cos(), s * theta.sin());
        let (tx, ty) = (-30.0, 12.0);
        let mut dst = [[0f32; 2]; 5];
        for (i, p) in ARCFACE_TEMPLATE.iter().enumerate() {
            let (x, y) = (p[0] as f64, p[1] as f64);
            dst[i] = [(a * x - b * y + tx) as f32, (b * x + a * y + ty) as f32];
        }
        let t = estimate_similarity(&ARCFACE_TEMPLATE, &dst);
        assert!(close(t.a, a, 1e-4) && close(t.b, b, 1e-4));
        assert!(close(t.tx, tx, 1e-3) && close(t.ty, ty, 1e-3));
    }

    #[test]
    fn inverse_round_trips() {
        let t = Similarity {
            a: 1.2,
            b: -0.4,
            tx: 5.0,
            ty: -7.0,
        };
        let p = t.inverse().apply(t.apply([10.0, 20.0]));
        assert!(close(p[0], 10.0, 1e-9) && close(p[1], 20.0, 1e-9));
    }

    #[test]
    fn warp_places_marker_where_expected() {
        // Source has a bright pixel at (200, 150). Transform: scale 0.5, shift (-90, -70):
        // crop position = (200*0.5 - 90, 150*0.5 - 70) = (10, 5).
        let mut img = solid(400, 300, 0);
        for dy in 0..3usize {
            for dx in 0..3usize {
                let i = ((149 + dy) * 400 + 199 + dx) * 3;
                img.rgb[i..i + 3].copy_from_slice(&[255, 255, 255]);
            }
        }
        let t = Similarity {
            a: 0.5,
            b: 0.0,
            tx: -90.0,
            ty: -70.0,
        };
        let out = warp(&img, &t);
        assert!(out.get_pixel(10, 5)[0] > 150);
        assert_eq!(out.get_pixel(60, 60)[0], 0);
    }

    #[test]
    fn warp_outside_source_is_zero() {
        let img = solid(10, 10, 255);
        let t = Similarity {
            a: 1.0,
            b: 0.0,
            tx: 500.0,
            ty: 500.0,
        };
        let out = warp(&img, &t);
        assert_eq!(out.get_pixel(50, 50)[0], 0);
    }
}
