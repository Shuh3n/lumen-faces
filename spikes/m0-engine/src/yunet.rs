//! YuNet face detector: letterbox preprocessing, output decoding, NMS.
//!
//! Everything here is a pure function except [`YuNet::detect`], which runs the ONNX session.

use anyhow::{Context, Result};
use image::{RgbImage, imageops};
use ort::session::Session;
use ort::value::Tensor;

use crate::engine::{ExecutionTarget, create_session};

/// YuNet's fixed input side (the exported model is 640x640).
pub const INPUT_SIZE: usize = 640;
pub const STRIDES: [usize; 3] = [8, 16, 32];
pub const DEFAULT_SCORE_THRESHOLD: f32 = 0.6;
pub const NMS_IOU_THRESHOLD: f32 = 0.3;

/// A detected face in the coordinate space of whatever image the caller is working in.
#[derive(Debug, Clone, PartialEq)]
pub struct Detection {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Right eye, left eye, nose tip, right mouth corner, left mouth corner.
    pub landmarks: [[f32; 2]; 5],
    pub score: f32,
}

impl Detection {
    pub fn area(&self) -> f32 {
        self.w * self.h
    }
}

/// Raw network outputs for one stride, as flat slices.
pub struct StrideOutput<'a> {
    pub stride: usize,
    pub cls: &'a [f32],
    pub obj: &'a [f32],
    pub bbox: &'a [f32],
    pub kps: &'a [f32],
}

/// Result of [`letterbox`]: a CHW BGR float buffer and the scale that was applied.
pub struct Letterboxed {
    pub data: Vec<f32>,
    pub scale: f32,
}

/// Resizes `img` to fit 640x640 keeping aspect ratio, anchored top-left with zero padding.
/// Output is planar BGR with raw 0..255 values.
pub fn letterbox(img: &RgbImage) -> Letterboxed {
    let (w, h) = img.dimensions();
    let scale = (INPUT_SIZE as f32 / w as f32).min(INPUT_SIZE as f32 / h as f32);
    let nw = ((w as f32 * scale).round() as u32).clamp(1, INPUT_SIZE as u32);
    let nh = ((h as f32 * scale).round() as u32).clamp(1, INPUT_SIZE as u32);
    let resized = imageops::resize(img, nw, nh, imageops::FilterType::Triangle);
    let plane = INPUT_SIZE * INPUT_SIZE;
    let mut data = vec![0f32; 3 * plane];
    for (x, y, p) in resized.enumerate_pixels() {
        let i = y as usize * INPUT_SIZE + x as usize;
        data[i] = p[2] as f32; // B
        data[plane + i] = p[1] as f32; // G
        data[2 * plane + i] = p[0] as f32; // R
    }
    Letterboxed { data, scale }
}

/// Decodes per-stride outputs into detections in letterboxed (640x640) coordinates.
pub fn decode(outputs: &[StrideOutput], score_threshold: f32) -> Vec<Detection> {
    let mut dets = Vec::new();
    for o in outputs {
        let s = o.stride as f32;
        let cols = INPUT_SIZE / o.stride;
        let rows = INPUT_SIZE / o.stride;
        for r in 0..rows {
            for c in 0..cols {
                let idx = r * cols + c;
                let cls = o.cls[idx].clamp(0.0, 1.0);
                let obj = o.obj[idx].clamp(0.0, 1.0);
                let score = (cls * obj).sqrt();
                if score < score_threshold {
                    continue;
                }
                let b = &o.bbox[idx * 4..idx * 4 + 4];
                let cx = (c as f32 + b[0]) * s;
                let cy = (r as f32 + b[1]) * s;
                let w = b[2].exp() * s;
                let h = b[3].exp() * s;
                let k = &o.kps[idx * 10..idx * 10 + 10];
                let mut landmarks = [[0f32; 2]; 5];
                for (n, lm) in landmarks.iter_mut().enumerate() {
                    *lm = [(k[2 * n] + c as f32) * s, (k[2 * n + 1] + r as f32) * s];
                }
                dets.push(Detection {
                    x: cx - w / 2.0,
                    y: cy - h / 2.0,
                    w,
                    h,
                    landmarks,
                    score,
                });
            }
        }
    }
    dets
}

fn iou(a: &Detection, b: &Detection) -> f32 {
    let x1 = a.x.max(b.x);
    let y1 = a.y.max(b.y);
    let x2 = (a.x + a.w).min(b.x + b.w);
    let y2 = (a.y + a.h).min(b.y + b.h);
    let inter = (x2 - x1).max(0.0) * (y2 - y1).max(0.0);
    let union = a.area() + b.area() - inter;
    if union <= 0.0 { 0.0 } else { inter / union }
}

/// Greedy non-maximum suppression; result is sorted by descending score.
pub fn nms(mut dets: Vec<Detection>, iou_threshold: f32) -> Vec<Detection> {
    dets.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut kept: Vec<Detection> = Vec::new();
    for d in dets {
        if kept.iter().all(|k| iou(k, &d) <= iou_threshold) {
            kept.push(d);
        }
    }
    kept
}

/// Maps letterboxed coordinates back to the original image by dividing by `scale`.
pub fn map_back(dets: &mut [Detection], scale: f32) {
    for d in dets {
        d.x /= scale;
        d.y /= scale;
        d.w /= scale;
        d.h /= scale;
        for lm in &mut d.landmarks {
            lm[0] /= scale;
            lm[1] /= scale;
        }
    }
}

/// YuNet detector bound to an ONNX session.
pub struct YuNet {
    session: Session,
    pub score_threshold: f32,
}

impl YuNet {
    pub fn load(path: &std::path::Path, target: ExecutionTarget) -> Result<Self> {
        Ok(Self {
            session: create_session(path, target)?,
            score_threshold: DEFAULT_SCORE_THRESHOLD,
        })
    }

    pub fn session(&self) -> &Session {
        &self.session
    }

    /// Detects faces; coordinates are in the original image space.
    pub fn detect(&mut self, img: &RgbImage) -> Result<Vec<Detection>> {
        let lb = letterbox(img);
        let input = Tensor::from_array(([1usize, 3, INPUT_SIZE, INPUT_SIZE], lb.data))?;
        let outputs = self
            .session
            .run(ort::inputs!["input" => input])
            .context("YuNet run failed")?;
        let get = |name: &str| -> Result<&[f32]> {
            let (_, data) = outputs[name]
                .try_extract_tensor::<f32>()
                .with_context(|| format!("extracting {name}"))?;
            Ok(data)
        };
        let mut strided = Vec::new();
        for s in STRIDES {
            strided.push(StrideOutput {
                stride: s,
                cls: get(&format!("cls_{s}"))?,
                obj: get(&format!("obj_{s}"))?,
                bbox: get(&format!("bbox_{s}"))?,
                kps: get(&format!("kps_{s}"))?,
            });
        }
        let mut dets = nms(decode(&strided, self.score_threshold), NMS_IOU_THRESHOLD);
        map_back(&mut dets, lb.scale);
        Ok(dets)
    }
}

/// Picks the detection with the largest area.
pub fn largest(dets: &[Detection]) -> Option<&Detection> {
    dets.iter().max_by(|a, b| a.area().total_cmp(&b.area()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn det(x: f32, y: f32, w: f32, h: f32, score: f32) -> Detection {
        Detection {
            x,
            y,
            w,
            h,
            landmarks: [[0.0; 2]; 5],
            score,
        }
    }

    /// Builds zeroed buffers for one stride with `cls`/`obj`=0 everywhere.
    struct Buf {
        cls: Vec<f32>,
        obj: Vec<f32>,
        bbox: Vec<f32>,
        kps: Vec<f32>,
    }

    fn buf(stride: usize) -> Buf {
        let n = (INPUT_SIZE / stride).pow(2);
        Buf {
            cls: vec![0.0; n],
            obj: vec![0.0; n],
            bbox: vec![0.0; n * 4],
            kps: vec![0.0; n * 10],
        }
    }

    fn view(b: &Buf, stride: usize) -> StrideOutput<'_> {
        StrideOutput {
            stride,
            cls: &b.cls,
            obj: &b.obj,
            bbox: &b.bbox,
            kps: &b.kps,
        }
    }

    #[test]
    fn decode_known_anchor_gives_exact_box_and_landmarks() {
        let stride = 32;
        let cols = INPUT_SIZE / stride; // 20
        let (r, c) = (2usize, 3usize);
        let idx = r * cols + c;
        let mut b = buf(stride);
        b.cls[idx] = 0.81;
        b.obj[idx] = 1.0; // score = sqrt(0.81) = 0.9
        b.bbox[idx * 4..idx * 4 + 4].copy_from_slice(&[0.5, 0.25, 0.0, 2f32.ln()]);
        for n in 0..5 {
            b.kps[idx * 10 + 2 * n] = n as f32 * 0.5;
            b.kps[idx * 10 + 2 * n + 1] = -(n as f32) * 0.25;
        }
        let dets = decode(&[view(&b, stride)], 0.6);
        assert_eq!(dets.len(), 1);
        let d = &dets[0];
        // cx = (3 + 0.5) * 32 = 112, cy = (2 + 0.25) * 32 = 72, w = 32, h = 64
        assert!((d.score - 0.9).abs() < 1e-6);
        assert!((d.w - 32.0).abs() < 1e-4);
        assert!((d.h - 64.0).abs() < 1e-3);
        assert!((d.x - 96.0).abs() < 1e-4);
        assert!((d.y - 40.0).abs() < 1e-3);
        // landmark n: x = (n*0.5 + 3) * 32, y = (-n*0.25 + 2) * 32
        for (n, lm) in d.landmarks.iter().enumerate() {
            let ex = (n as f32 * 0.5 + 3.0) * 32.0;
            let ey = (-(n as f32) * 0.25 + 2.0) * 32.0;
            assert!((lm[0] - ex).abs() < 1e-4, "lm {n} x");
            assert!((lm[1] - ey).abs() < 1e-4, "lm {n} y");
        }
    }

    #[test]
    fn decode_drops_scores_below_threshold() {
        let mut b = buf(8);
        b.cls[10] = 0.25;
        b.obj[10] = 1.0; // score 0.5 < 0.6
        assert!(decode(&[view(&b, 8)], 0.6).is_empty());
    }

    #[test]
    fn decode_clamps_cls_and_obj_to_unit_range() {
        let mut b = buf(16);
        b.cls[5] = 7.0; // clamps to 1
        b.obj[5] = 3.0; // clamps to 1
        b.cls[6] = -2.0; // clamps to 0 -> dropped
        b.obj[6] = 1.0;
        let dets = decode(&[view(&b, 16)], 0.6);
        assert_eq!(dets.len(), 1);
        assert!((dets[0].score - 1.0).abs() < 1e-6);
    }

    #[test]
    fn nms_keeps_higher_score_of_overlapping_boxes() {
        let kept = nms(
            vec![
                det(0.0, 0.0, 10.0, 10.0, 0.7),
                det(1.0, 1.0, 10.0, 10.0, 0.9),
            ],
            0.3,
        );
        assert_eq!(kept.len(), 1);
        assert!((kept[0].score - 0.9).abs() < 1e-6);
    }

    #[test]
    fn nms_keeps_disjoint_boxes() {
        let kept = nms(
            vec![
                det(0.0, 0.0, 10.0, 10.0, 0.7),
                det(50.0, 50.0, 10.0, 10.0, 0.9),
            ],
            0.3,
        );
        assert_eq!(kept.len(), 2);
        assert!(kept[0].score >= kept[1].score);
    }

    #[test]
    fn letterbox_places_image_top_left_in_bgr_with_zero_padding() {
        // 320x160 solid red (R=200,G=100,B=50) -> scale 2.0, content 640x320.
        let img = RgbImage::from_pixel(320, 160, image::Rgb([200, 100, 50]));
        let lb = letterbox(&img);
        assert!((lb.scale - 2.0).abs() < 1e-6);
        let plane = INPUT_SIZE * INPUT_SIZE;
        let at = |ch: usize, x: usize, y: usize| lb.data[ch * plane + y * INPUT_SIZE + x];
        assert_eq!(
            (at(0, 10, 10), at(1, 10, 10), at(2, 10, 10)),
            (50.0, 100.0, 200.0)
        );
        assert_eq!(at(0, 10, 400), 0.0); // padded area below content
    }

    #[test]
    fn map_back_round_trips_letterbox_scale() {
        let mut dets = vec![det(100.0, 50.0, 40.0, 60.0, 0.9)];
        dets[0].landmarks[2] = [120.0, 80.0];
        map_back(&mut dets, 0.16);
        assert!((dets[0].x - 625.0).abs() < 1e-3);
        assert!((dets[0].w - 250.0).abs() < 1e-3);
        assert!((dets[0].landmarks[2][1] - 500.0).abs() < 1e-3);
        // forward again
        for d in &mut dets {
            d.x *= 0.16;
            d.landmarks[2][0] *= 0.16;
        }
        assert!((dets[0].x - 100.0).abs() < 1e-3);
        assert!((dets[0].landmarks[2][0] - 120.0).abs() < 1e-3);
    }

    #[test]
    fn largest_picks_max_area() {
        let dets = vec![det(0.0, 0.0, 5.0, 5.0, 0.9), det(0.0, 0.0, 20.0, 20.0, 0.7)];
        assert!((largest(&dets).unwrap().score - 0.7).abs() < 1e-6);
        assert!(largest(&[]).is_none());
    }

    #[test]
    fn model_detects_nothing_in_black_image() {
        let Some(path) = crate::testing::model("face_detection_yunet_2023mar.onnx") else {
            return;
        };
        let mut yunet = YuNet::load(&path, ExecutionTarget::Cpu).unwrap();
        let img = RgbImage::new(800, 600);
        assert!(yunet.detect(&img).unwrap().is_empty());
    }
}
