//! Thumbnails for the review screens: a square face crop and a small photo
//! preview, both JPEG, plus a disk cache that is always safe to delete.
//!
//! The functions work on an already decoded, EXIF-oriented [`DecodedImage`]
//! (what [`crate::FastPhotoDecoder`] returns), and face boxes are in that
//! image's pixel coordinates, exactly as the pipeline stores them. Nothing
//! here logs, and nothing touches the network.

use std::io;
use std::path::{Path, PathBuf};

use image::codecs::jpeg::JpegEncoder;
use image::{ExtendedColorType, ImageEncoder};
use lumen_core::content_key::ContentKey;
use lumen_core::face::BoundingBox;
use lumen_core::ports::DecodedImage;

use crate::decode::fit_within;
use crate::resize::resize_rgb;

/// Side of a face thumbnail in pixels.
pub const FACE_THUMB_PX: u32 = 160;
/// Long side of a photo thumbnail in pixels.
pub const PHOTO_THUMB_LONG_SIDE: u32 = 320;
/// Context kept around the face box, as a share of the box on each side.
pub const FACE_PADDING: f32 = 0.4;
/// JPEG quality of thumbnails.
pub const JPEG_QUALITY: u8 = 85;

/// Why a thumbnail could not be made or cached.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ThumbError {
    /// The image buffer or the face box is unusable.
    #[error("invalid input: {0}")]
    Invalid(String),
    /// Resizing or JPEG encoding failed.
    #[error("could not encode thumbnail: {0}")]
    Encode(String),
    /// The cache folder could not be read or written.
    #[error("thumbnail cache i/o error: {0}")]
    Io(String),
}

impl From<io::Error> for ThumbError {
    fn from(e: io::Error) -> Self {
        Self::Io(e.to_string())
    }
}

fn check(image: &DecodedImage) -> Result<(), ThumbError> {
    let expected = image.width as usize * image.height as usize * 3;
    if image.width == 0 || image.height == 0 || image.rgb.len() != expected {
        return Err(ThumbError::Invalid(format!(
            "image {}x{} with {} bytes",
            image.width,
            image.height,
            image.rgb.len()
        )));
    }
    Ok(())
}

fn encode_jpeg(rgb: &[u8], width: u32, height: u32) -> Result<Vec<u8>, ThumbError> {
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY)
        .write_image(rgb, width, height, ExtendedColorType::Rgb8)
        .map_err(|e| ThumbError::Encode(e.to_string()))?;
    Ok(out)
}

/// The square `(x, y, side)` to crop for a face: centered on the box, `side`
/// = longer box side plus `padding` on each side, shifted to stay inside the
/// image and never larger than its shorter side.
pub fn face_crop_square(
    image_width: u32,
    image_height: u32,
    bbox: &BoundingBox,
    padding: f32,
) -> Result<(u32, u32, u32), ThumbError> {
    let finite = [bbox.x, bbox.y, bbox.width, bbox.height]
        .iter()
        .all(|v| v.is_finite());
    if !finite || bbox.width <= 0.0 || bbox.height <= 0.0 || image_width == 0 || image_height == 0 {
        return Err(ThumbError::Invalid("empty face box or image".into()));
    }
    let limit = image_width.min(image_height);
    let wanted = bbox.width.max(bbox.height) * (1.0 + 2.0 * padding.max(0.0));
    let side = (wanted.round().max(1.0) as u32).min(limit);
    let place = |center: f32, extent: u32| -> u32 {
        let start = (center - side as f32 / 2.0).round().max(0.0) as u32;
        start.min(extent - side)
    };
    let x = place(bbox.x + bbox.width / 2.0, image_width);
    let y = place(bbox.y + bbox.height / 2.0, image_height);
    Ok((x, y, side))
}

/// A square JPEG of `size` x `size` pixels around the face.
pub fn face_thumbnail(
    image: &DecodedImage,
    bbox: &BoundingBox,
    size: u32,
) -> Result<Vec<u8>, ThumbError> {
    check(image)?;
    if size == 0 {
        return Err(ThumbError::Invalid("thumbnail size is zero".into()));
    }
    let (x, y, side) = face_crop_square(image.width, image.height, bbox, FACE_PADDING)?;
    let stride = image.width as usize * 3;
    let mut crop = Vec::with_capacity(side as usize * side as usize * 3);
    for row in y..y + side {
        let start = row as usize * stride + x as usize * 3;
        crop.extend_from_slice(&image.rgb[start..start + side as usize * 3]);
    }
    let scaled = resize_rgb(&crop, side, side, size, size).map_err(ThumbError::Encode)?;
    encode_jpeg(&scaled, size, size)
}

/// A JPEG of the whole photo with its long side at most `long_side` pixels
/// (never upscaled).
pub fn photo_thumbnail(image: &DecodedImage, long_side: u32) -> Result<Vec<u8>, ThumbError> {
    check(image)?;
    if long_side == 0 {
        return Err(ThumbError::Invalid("thumbnail size is zero".into()));
    }
    let (w, h) = fit_within(image.width, image.height, long_side);
    let scaled =
        resize_rgb(&image.rgb, image.width, image.height, w, h).map_err(ThumbError::Encode)?;
    encode_jpeg(&scaled, w, h)
}

// ---------------------------------------------------------------- the cache

/// Bump when the crop or encoding changes, so stale files are ignored.
const CACHE_VERSION: &str = "v1";

/// Thumbnails stored as files under one folder, keyed by the photo's content
/// key (and the face's index within its photo). Deleting the folder is always
/// safe: thumbnails are rebuilt on demand.
#[derive(Clone, Debug)]
pub struct ThumbCache {
    root: PathBuf,
}

impl ThumbCache {
    /// A cache under `dir` (created on first write), e.g. `<project>/cache/thumbs`.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { root: dir.into() }
    }

    /// The cache folder.
    pub fn dir(&self) -> &Path {
        &self.root
    }

    /// Where the face thumbnail lives.
    pub fn face_path(&self, key: &ContentKey, face_index: u32) -> PathBuf {
        self.root
            .join(CACHE_VERSION)
            .join("faces")
            .join(format!("{key}_{face_index}.jpg"))
    }

    /// Where the photo thumbnail lives.
    pub fn photo_path(&self, key: &ContentKey) -> PathBuf {
        self.root
            .join(CACHE_VERSION)
            .join("photos")
            .join(format!("{key}.jpg"))
    }

    fn read(path: &Path) -> Option<Vec<u8>> {
        // An empty or unreadable file counts as a miss.
        std::fs::read(path).ok().filter(|bytes| !bytes.is_empty())
    }

    fn write(path: &Path, bytes: &[u8]) -> Result<(), ThumbError> {
        let parent = path
            .parent()
            .ok_or_else(|| ThumbError::Io("cache path has no folder".into()))?;
        std::fs::create_dir_all(parent)?;
        // Temp file + rename: readers never see half a thumbnail.
        let tmp = path.with_extension(format!("tmp{}", std::process::id()));
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(&tmp, path).inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })?;
        Ok(())
    }

    /// The cached face thumbnail, if any.
    pub fn get_face(&self, key: &ContentKey, face_index: u32) -> Option<Vec<u8>> {
        Self::read(&self.face_path(key, face_index))
    }

    /// The cached photo thumbnail, if any.
    pub fn get_photo(&self, key: &ContentKey) -> Option<Vec<u8>> {
        Self::read(&self.photo_path(key))
    }

    /// Stores a face thumbnail.
    pub fn put_face(
        &self,
        key: &ContentKey,
        face_index: u32,
        jpeg: &[u8],
    ) -> Result<(), ThumbError> {
        Self::write(&self.face_path(key, face_index), jpeg)
    }

    /// Stores a photo thumbnail.
    pub fn put_photo(&self, key: &ContentKey, jpeg: &[u8]) -> Result<(), ThumbError> {
        Self::write(&self.photo_path(key), jpeg)
    }

    /// The cached face thumbnail, or the one `make` builds (and caches).
    /// `make` runs only on a miss, so the photo is not decoded when cached.
    pub fn face_or_create(
        &self,
        key: &ContentKey,
        face_index: u32,
        make: impl FnOnce() -> Result<Vec<u8>, ThumbError>,
    ) -> Result<Vec<u8>, ThumbError> {
        if let Some(hit) = self.get_face(key, face_index) {
            return Ok(hit);
        }
        let jpeg = make()?;
        self.put_face(key, face_index, &jpeg)?;
        Ok(jpeg)
    }

    /// The cached photo thumbnail, or the one `make` builds (and caches).
    pub fn photo_or_create(
        &self,
        key: &ContentKey,
        make: impl FnOnce() -> Result<Vec<u8>, ThumbError>,
    ) -> Result<Vec<u8>, ThumbError> {
        if let Some(hit) = self.get_photo(key) {
            return Ok(hit);
        }
        let jpeg = make()?;
        self.put_photo(key, &jpeg)?;
        Ok(jpeg)
    }

    /// Deletes every cached thumbnail.
    pub fn clear(&self) -> Result<(), ThumbError> {
        match std::fs::remove_dir_all(&self.root) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    fn bbox(x: f32, y: f32, w: f32, h: f32) -> BoundingBox {
        BoundingBox {
            x,
            y,
            width: w,
            height: h,
        }
    }

    /// Gray image with a red square.
    fn scene(w: u32, h: u32, red: (u32, u32, u32)) -> DecodedImage {
        let mut rgb = vec![128u8; (w * h * 3) as usize];
        for y in red.1..red.1 + red.2 {
            for x in red.0..red.0 + red.2 {
                let i = ((y * w + x) * 3) as usize;
                rgb[i..i + 3].copy_from_slice(&[255, 0, 0]);
            }
        }
        DecodedImage {
            width: w,
            height: h,
            rgb,
        }
    }

    fn decode(jpeg: &[u8]) -> image::RgbImage {
        image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg)
            .expect("valid jpeg")
            .into_rgb8()
    }

    fn is_red(p: &image::Rgb<u8>) -> bool {
        p.0[0] > 200 && p.0[1] < 80 && p.0[2] < 80
    }

    fn key(n: u8) -> ContentKey {
        ContentKey::from_bytes([n; 32])
    }

    // ---- geometry

    #[test]
    fn crop_is_centered_on_the_box_with_padding() {
        // 40x40 box at (80, 30): side = 40 * 1.8 = 72, centered on (100, 50).
        assert_eq!(
            face_crop_square(400, 300, &bbox(80.0, 30.0, 40.0, 40.0), 0.4),
            Ok((64, 14, 72))
        );
    }

    #[test]
    fn crop_follows_the_longer_side_of_the_box() {
        let (_, _, side) =
            face_crop_square(400, 300, &bbox(100.0, 100.0, 20.0, 50.0), 0.0).expect("crop");
        assert_eq!(side, 50);
    }

    #[test]
    fn crop_is_shifted_inside_the_image_at_the_edges() {
        // Face in the top-left corner: the square slides right and down.
        assert_eq!(
            face_crop_square(400, 300, &bbox(0.0, 0.0, 40.0, 40.0), 0.4),
            Ok((0, 0, 72))
        );
        // Face in the bottom-right corner.
        assert_eq!(
            face_crop_square(400, 300, &bbox(360.0, 260.0, 40.0, 40.0), 0.4),
            Ok((328, 228, 72))
        );
    }

    #[test]
    fn crop_never_exceeds_the_shorter_image_side() {
        let (x, y, side) =
            face_crop_square(200, 100, &bbox(50.0, 10.0, 90.0, 90.0), 0.4).expect("crop");
        assert_eq!(side, 100);
        assert_eq!(y, 0);
        assert!(x + side <= 200);
    }

    #[test]
    fn a_box_partly_outside_the_image_still_gives_a_valid_crop() {
        let (x, y, side) =
            face_crop_square(100, 100, &bbox(-30.0, 90.0, 60.0, 60.0), 0.4).expect("crop");
        assert!(x + side <= 100 && y + side <= 100);
    }

    #[test]
    fn degenerate_boxes_are_rejected() {
        for b in [
            bbox(0.0, 0.0, 0.0, 10.0),
            bbox(0.0, 0.0, 10.0, -1.0),
            bbox(f32::NAN, 0.0, 10.0, 10.0),
            bbox(0.0, 0.0, f32::INFINITY, 10.0),
        ] {
            assert!(face_crop_square(100, 100, &b, 0.4).is_err(), "{b:?}");
        }
    }

    // ---- images

    #[test]
    fn face_thumbnail_is_a_square_jpeg_with_the_face_in_the_middle() {
        let img = scene(400, 300, (80, 30, 40));
        let jpeg =
            face_thumbnail(&img, &bbox(80.0, 30.0, 40.0, 40.0), FACE_THUMB_PX).expect("thumbnail");
        assert_eq!(&jpeg[..3], &[0xFF, 0xD8, 0xFF], "a JPEG");
        let out = decode(&jpeg);
        assert_eq!(out.dimensions(), (FACE_THUMB_PX, FACE_THUMB_PX));
        assert!(is_red(out.get_pixel(80, 80)), "face at the center");
        assert!(!is_red(out.get_pixel(4, 4)), "context around it is not");
        assert!(!is_red(out.get_pixel(155, 155)));
    }

    #[test]
    fn face_thumbnail_works_for_a_tiny_face_and_other_sizes() {
        let img = scene(100, 100, (10, 10, 12));
        let out =
            decode(&face_thumbnail(&img, &bbox(10.0, 10.0, 12.0, 12.0), 64).expect("thumbnail"));
        assert_eq!(out.dimensions(), (64, 64));
    }

    #[test]
    fn face_thumbnail_is_deterministic() {
        let img = scene(400, 300, (80, 30, 40));
        let b = bbox(80.0, 30.0, 40.0, 40.0);
        assert_eq!(
            face_thumbnail(&img, &b, 160).expect("a"),
            face_thumbnail(&img, &b, 160).expect("b")
        );
    }

    #[test]
    fn face_thumbnail_rejects_bad_input() {
        let img = scene(100, 100, (0, 0, 10));
        let b = bbox(0.0, 0.0, 10.0, 10.0);
        assert!(face_thumbnail(&img, &b, 0).is_err());
        let truncated = DecodedImage {
            rgb: vec![0; 10],
            ..img.clone()
        };
        assert!(face_thumbnail(&truncated, &b, 160).is_err());
        let empty = DecodedImage {
            width: 0,
            height: 0,
            rgb: vec![],
        };
        assert!(face_thumbnail(&empty, &b, 160).is_err());
        assert!(face_thumbnail(&img, &bbox(0.0, 0.0, 0.0, 0.0), 160).is_err());
    }

    #[test]
    fn photo_thumbnail_bounds_the_long_side_and_keeps_the_aspect_ratio() {
        let landscape = scene(640, 480, (0, 0, 10));
        assert_eq!(
            decode(&photo_thumbnail(&landscape, 320).expect("thumb")).dimensions(),
            (320, 240)
        );
        let portrait = scene(300, 600, (0, 0, 10));
        assert_eq!(
            decode(&photo_thumbnail(&portrait, 320).expect("thumb")).dimensions(),
            (160, 320)
        );
    }

    #[test]
    fn photo_thumbnail_never_upscales() {
        let small = scene(100, 50, (0, 0, 10));
        assert_eq!(
            decode(&photo_thumbnail(&small, 320).expect("thumb")).dimensions(),
            (100, 50)
        );
        assert!(photo_thumbnail(&small, 0).is_err());
    }

    // ---- cache

    #[test]
    fn cache_paths_use_the_content_key_and_the_face_index() {
        let cache = ThumbCache::new("C:/p/cache/thumbs");
        let a = cache.face_path(&key(1), 0);
        let b = cache.face_path(&key(1), 1);
        let c = cache.face_path(&key(2), 0);
        assert_ne!(a, b);
        assert_ne!(a, c);
        assert!(a.starts_with("C:/p/cache/thumbs"));
        assert!(a.to_string_lossy().contains(&key(1).to_string()));
        assert_ne!(cache.photo_path(&key(1)), a);
    }

    #[test]
    fn cache_stores_and_returns_thumbnails_and_survives_a_new_instance() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cache = ThumbCache::new(dir.path().join("cache").join("thumbs"));
        assert_eq!(cache.get_face(&key(1), 0), None);
        assert_eq!(cache.get_photo(&key(1)), None);
        cache.put_face(&key(1), 0, b"face").expect("put");
        cache.put_photo(&key(1), b"photo").expect("put");
        cache.put_face(&key(1), 0, b"face2").expect("overwrite");
        let again = ThumbCache::new(cache.dir());
        assert_eq!(again.get_face(&key(1), 0).as_deref(), Some(&b"face2"[..]));
        assert_eq!(again.get_photo(&key(1)).as_deref(), Some(&b"photo"[..]));
        assert_eq!(again.get_face(&key(1), 1), None);
        assert_eq!(again.get_face(&key(2), 0), None);
    }

    #[test]
    fn or_create_builds_once_and_then_serves_from_disk() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cache = ThumbCache::new(dir.path());
        let calls = Cell::new(0);
        let make = || {
            calls.set(calls.get() + 1);
            Ok(b"jpeg".to_vec())
        };
        assert_eq!(cache.face_or_create(&key(1), 0, make).expect("a"), b"jpeg");
        assert_eq!(cache.face_or_create(&key(1), 0, make).expect("b"), b"jpeg");
        assert_eq!(cache.photo_or_create(&key(1), make).expect("c"), b"jpeg");
        assert_eq!(cache.photo_or_create(&key(1), make).expect("d"), b"jpeg");
        assert_eq!(calls.get(), 2, "one build per thumbnail");
    }

    #[test]
    fn a_failed_build_caches_nothing() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cache = ThumbCache::new(dir.path());
        let err = cache
            .face_or_create(&key(1), 0, || Err(ThumbError::Invalid("boom".into())))
            .expect_err("must fail");
        assert_eq!(err, ThumbError::Invalid("boom".into()));
        assert_eq!(cache.get_face(&key(1), 0), None);
    }

    #[test]
    fn an_empty_cache_file_is_rebuilt() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cache = ThumbCache::new(dir.path());
        cache.put_face(&key(1), 0, b"").expect("put empty");
        assert_eq!(cache.get_face(&key(1), 0), None);
        let rebuilt = cache
            .face_or_create(&key(1), 0, || Ok(b"fresh".to_vec()))
            .expect("rebuild");
        assert_eq!(rebuilt, b"fresh");
    }

    #[test]
    fn clearing_the_cache_is_safe_even_when_it_does_not_exist() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cache = ThumbCache::new(dir.path().join("thumbs"));
        cache.clear().expect("nothing to clear");
        cache.put_face(&key(1), 0, b"x").expect("put");
        cache.clear().expect("clear");
        assert_eq!(cache.get_face(&key(1), 0), None);
        // And it works again afterwards.
        cache.put_face(&key(1), 0, b"y").expect("put again");
        assert_eq!(cache.get_face(&key(1), 0).as_deref(), Some(&b"y"[..]));
    }

    #[test]
    fn no_temp_files_are_left_behind() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cache = ThumbCache::new(dir.path());
        cache.put_face(&key(1), 0, b"x").expect("put");
        let leftovers = std::fs::read_dir(cache.face_path(&key(1), 0).parent().expect("parent"))
            .expect("read dir")
            .filter_map(Result::ok)
            .filter(|e| e.path().extension().is_some_and(|x| x != "jpg"))
            .count();
        assert_eq!(leftovers, 0);
    }
}
