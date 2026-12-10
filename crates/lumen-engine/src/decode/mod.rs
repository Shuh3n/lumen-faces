//! `PhotoDecoder` adapter: JPEG/PNG decode with EXIF orientation and fast downscale.

mod exif;
mod jpeg;
mod orient;

use std::path::{Path, PathBuf};

use lumen_core::ids::RootId;
use lumen_core::ports::{DecodeError, DecodedImage, PhotoDecoder, PhotoLocation};

use crate::resize::resize_rgb;

pub use exif::Orientation;

/// Default long-side bound of decoded images.
pub const DEFAULT_MAX_SIDE: u32 = 1600;

/// Which JPEG decoding strategy to use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JpegBackend {
    /// `jpeg-decoder` with DCT-domain scaling, then a fast resize to the exact size.
    DctScaled,
    /// `zune-jpeg` full-size decode, then a fast resize.
    ZuneFull,
}

type RootResolver = dyn Fn(RootId) -> Option<PathBuf> + Send + Sync;

/// Decodes photos from library roots.
pub struct FastPhotoDecoder {
    resolver: Box<RootResolver>,
    max_side: u32,
    backend: JpegBackend,
}

impl FastPhotoDecoder {
    /// `resolver` maps a library root to its folder on disk.
    pub fn new(resolver: impl Fn(RootId) -> Option<PathBuf> + Send + Sync + 'static) -> Self {
        Self {
            resolver: Box::new(resolver),
            max_side: DEFAULT_MAX_SIDE,
            backend: JpegBackend::DctScaled,
        }
    }

    /// Sets the long-side bound.
    pub fn with_max_side(mut self, max_side: u32) -> Self {
        self.max_side = max_side;
        self
    }

    /// Selects the JPEG strategy.
    pub fn with_backend(mut self, backend: JpegBackend) -> Self {
        self.backend = backend;
        self
    }

    /// Decodes a file by absolute path.
    pub fn decode_path(&self, path: &Path) -> Result<DecodedImage, DecodeError> {
        let bytes = std::fs::read(path).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => DecodeError::NotFound,
            _ => DecodeError::Io(e.to_string()),
        })?;
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        self.decode_bytes(&bytes, &ext)
    }

    /// Decodes in-memory bytes; `ext` (lowercase, no dot) disambiguates unsupported formats.
    pub fn decode_bytes(&self, bytes: &[u8], ext: &str) -> Result<DecodedImage, DecodeError> {
        let (rgb, w, h) = match sniff(bytes, ext)? {
            Format::Jpeg => {
                let (rgb, w, h) = match self.backend {
                    JpegBackend::DctScaled => jpeg::decode_dct_scaled(bytes, self.max_side)?,
                    JpegBackend::ZuneFull => jpeg::decode_zune_full(bytes, self.max_side)?,
                };
                orient::apply_orientation(rgb, w, h, exif::jpeg_orientation(bytes))
            }
            Format::Png => self.decode_png(bytes)?,
        };
        Ok(DecodedImage {
            width: w,
            height: h,
            rgb,
        })
    }

    fn decode_png(&self, bytes: &[u8]) -> Result<(Vec<u8>, u32, u32), DecodeError> {
        let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
            .map_err(|e| match e {
                image::ImageError::Unsupported(u) => DecodeError::Unsupported(u.to_string()),
                other => DecodeError::Corrupt(other.to_string()),
            })?
            .into_rgb8();
        let (w, h) = img.dimensions();
        let (tw, th) = fit_within(w, h, self.max_side);
        if (w, h) == (tw, th) {
            return Ok((img.into_raw(), w, h));
        }
        let rgb = resize_rgb(img.as_raw(), w, h, tw, th).map_err(DecodeError::Io)?;
        Ok((rgb, tw, th))
    }
}

impl PhotoDecoder for FastPhotoDecoder {
    fn root_reachable(&self, root: lumen_core::ids::RootId) -> bool {
        (self.resolver)(root).is_some_and(|path| path.is_dir())
    }

    fn decode(&self, location: &PhotoLocation) -> Result<DecodedImage, DecodeError> {
        let root = (self.resolver)(location.root_id).ok_or(DecodeError::NotFound)?;
        // A whole root that is gone (drive unplugged) is not "photo missing".
        if !root.is_dir() {
            return Err(DecodeError::RootUnavailable);
        }
        match self.decode_path(&root.join(&location.rel_path)) {
            // The drive may vanish between the check and the read.
            Err(DecodeError::NotFound | DecodeError::Io(_)) if !root.is_dir() => {
                Err(DecodeError::RootUnavailable)
            }
            other => other,
        }
    }
}

enum Format {
    Jpeg,
    Png,
}

/// Picks the decoder from the magic bytes; the extension only matters to tell a damaged
/// JPEG/PNG from a format we do not handle (HEIC, RAW, ...).
fn sniff(bytes: &[u8], ext: &str) -> Result<Format, DecodeError> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Ok(Format::Jpeg)
    } else if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        Ok(Format::Png)
    } else if bytes.get(4..8) == Some(b"ftyp") {
        Err(DecodeError::Unsupported("HEIC/HEIF".into()))
    } else if matches!(ext, "jpg" | "jpeg" | "png") {
        Err(DecodeError::Corrupt("not a valid JPEG/PNG file".into()))
    } else if ext.is_empty() {
        Err(DecodeError::Unsupported("unknown format".into()))
    } else {
        Err(DecodeError::Unsupported(ext.to_owned()))
    }
}

/// Size with the long side at most `max_side`, aspect ratio preserved, never upscaled.
pub(crate) fn fit_within(w: u32, h: u32, max_side: u32) -> (u32, u32) {
    let long = w.max(h);
    if long <= max_side || max_side == 0 {
        return (w, h);
    }
    let scale = f64::from(max_side) / f64::from(long);
    let scaled = |v: u32| ((f64::from(v) * scale).round() as u32).clamp(1, max_side);
    (scaled(w), scaled(h))
}

#[cfg(test)]
mod tests {
    use super::exif::tests::{jpeg_with_exif, tiff_block};
    use super::*;
    use image::codecs::jpeg::JpegEncoder;
    use image::{ExtendedColorType, ImageEncoder};

    const BACKENDS: [JpegBackend; 2] = [JpegBackend::DctScaled, JpegBackend::ZuneFull];

    fn encode_jpeg(rgb: &[u8], w: u32, h: u32) -> Vec<u8> {
        let mut out = Vec::new();
        JpegEncoder::new_with_quality(&mut out, 95)
            .write_image(rgb, w, h, ExtendedColorType::Rgb8)
            .expect("encode");
        out
    }

    /// 96x48 white image, red 24x24 block at top-left, blue 24x24 block at top-right.
    fn marker_rgb() -> (Vec<u8>, u32, u32) {
        let (w, h) = (96u32, 48u32);
        let mut rgb = vec![255u8; (w * h * 3) as usize];
        for y in 0..24 {
            for x in 0..24 {
                let tl = ((y * w + x) * 3) as usize;
                rgb[tl..tl + 3].copy_from_slice(&[255, 0, 0]);
                let tr = ((y * w + (w - 24 + x)) * 3) as usize;
                rgb[tr..tr + 3].copy_from_slice(&[0, 0, 255]);
            }
        }
        (rgb, w, h)
    }

    /// Inserts the EXIF APP1 of `tiff` right after SOI.
    fn with_orientation(jpeg: &[u8], orientation: u16) -> Vec<u8> {
        let exif = jpeg_with_exif(&tiff_block(false, orientation));
        let app1 = &exif[2..exif.len() - 4]; // drop SOI and the fake SOS
        let mut out = vec![0xFF, 0xD8];
        out.extend_from_slice(app1);
        out.extend_from_slice(&jpeg[2..]);
        out
    }

    fn pixel(img: &DecodedImage, x: u32, y: u32) -> [u8; 3] {
        let i = ((y * img.width + x) * 3) as usize;
        [img.rgb[i], img.rgb[i + 1], img.rgb[i + 2]]
    }

    fn is_red(p: [u8; 3]) -> bool {
        p[0] > 200 && p[1] < 80 && p[2] < 80
    }

    fn is_blue(p: [u8; 3]) -> bool {
        p[2] > 200 && p[0] < 80 && p[1] < 80
    }

    fn decoder(backend: JpegBackend, max_side: u32) -> FastPhotoDecoder {
        FastPhotoDecoder::new(|_| None)
            .with_backend(backend)
            .with_max_side(max_side)
    }

    #[test]
    fn long_side_is_bounded_and_aspect_preserved() {
        let (w, h) = (400u32, 300u32);
        let rgb = vec![128u8; (w * h * 3) as usize];
        let jpeg = encode_jpeg(&rgb, w, h);
        for b in BACKENDS {
            let img = decoder(b, 100).decode_bytes(&jpeg, "jpg").expect("decode");
            assert_eq!((img.width, img.height), (100, 75), "{b:?}");
            assert_eq!(img.rgb.len(), 100 * 75 * 3);
        }
    }

    #[test]
    fn portrait_long_side_is_bounded() {
        let (w, h) = (300u32, 450u32);
        let jpeg = encode_jpeg(&vec![90u8; (w * h * 3) as usize], w, h);
        for b in BACKENDS {
            let img = decoder(b, 150).decode_bytes(&jpeg, "jpg").expect("decode");
            assert_eq!((img.width, img.height), (100, 150), "{b:?}");
        }
    }

    #[test]
    fn small_images_are_not_upscaled() {
        let (w, h) = (64u32, 32u32);
        let jpeg = encode_jpeg(&vec![10u8; (w * h * 3) as usize], w, h);
        for b in BACKENDS {
            let img = decoder(b, 1600)
                .decode_bytes(&jpeg, "jpeg")
                .expect("decode");
            assert_eq!((img.width, img.height), (64, 32), "{b:?}");
        }
    }

    #[test]
    fn every_exif_orientation_gives_expected_dims_and_marker_placement() {
        let (rgb, w, h) = marker_rgb();
        let base = encode_jpeg(&rgb, w, h);
        // (orientation, upright dims, where red lands, where blue lands) as corners:
        // 0 = top-left, 1 = top-right, 2 = bottom-right, 3 = bottom-left.
        let cases: [(u16, (u32, u32), usize, usize); 8] = [
            (1, (96, 48), 0, 1),
            (2, (96, 48), 1, 0),
            (3, (96, 48), 2, 3),
            (4, (96, 48), 3, 2),
            (5, (48, 96), 0, 3),
            (6, (48, 96), 1, 2),
            (7, (48, 96), 2, 1),
            (8, (48, 96), 3, 0),
        ];
        for b in BACKENDS {
            for (o, dims, red_corner, blue_corner) in cases {
                let img = decoder(b, 1600)
                    .decode_bytes(&with_orientation(&base, o), "jpg")
                    .expect("decode");
                assert_eq!((img.width, img.height), dims, "{b:?} orientation {o} dims");
                let at = |corner: usize| {
                    let (cx, cy) = match corner {
                        0 => (12, 12),
                        1 => (img.width - 12, 12),
                        2 => (img.width - 12, img.height - 12),
                        _ => (12, img.height - 12),
                    };
                    pixel(&img, cx, cy)
                };
                assert!(
                    is_red(at(red_corner)),
                    "{b:?} o={o} red at {red_corner}: {:?}",
                    at(red_corner)
                );
                assert!(
                    is_blue(at(blue_corner)),
                    "{b:?} o={o} blue at {blue_corner}: {:?}",
                    at(blue_corner)
                );
            }
        }
    }

    #[test]
    fn grayscale_jpeg_is_expanded_to_rgb() {
        let (w, h) = (32u32, 32u32);
        let mut out = Vec::new();
        JpegEncoder::new_with_quality(&mut out, 95)
            .write_image(&vec![120u8; (w * h) as usize], w, h, ExtendedColorType::L8)
            .expect("encode");
        for b in BACKENDS {
            let img = decoder(b, 1600).decode_bytes(&out, "jpg").expect("decode");
            assert_eq!(img.rgb.len(), (w * h * 3) as usize, "{b:?}");
            let p = pixel(&img, 5, 5);
            assert!(
                p[0].abs_diff(120) < 4 && p[0] == p[1] && p[1] == p[2],
                "{b:?} {p:?}"
            );
        }
    }

    #[test]
    fn png_decodes_and_downscales() {
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(
                &vec![77u8; 200 * 100 * 3],
                200,
                100,
                ExtendedColorType::Rgb8,
            )
            .expect("encode");
        let img = decoder(JpegBackend::DctScaled, 100)
            .decode_bytes(&png, "png")
            .expect("decode");
        assert_eq!((img.width, img.height), (100, 50));
        assert_eq!(pixel(&img, 3, 3), [77, 77, 77]);
    }

    #[test]
    fn missing_file_is_not_found() {
        let dir = tempfile::tempdir().expect("tmp");
        let d = FastPhotoDecoder::new(|_| None);
        assert_eq!(
            d.decode_path(&dir.path().join("nope.jpg")),
            Err(DecodeError::NotFound)
        );
    }

    #[test]
    fn truncated_jpeg_is_corrupt() {
        let (rgb, w, h) = marker_rgb();
        let jpeg = encode_jpeg(&rgb, w, h);
        let cut = &jpeg[..jpeg.len() / 2];
        for b in BACKENDS {
            let err = decoder(b, 1600)
                .decode_bytes(cut, "jpg")
                .expect_err("must fail");
            assert!(matches!(err, DecodeError::Corrupt(_)), "{b:?}: {err:?}");
        }
    }

    #[test]
    fn garbage_with_image_extension_is_corrupt() {
        let err = decoder(JpegBackend::DctScaled, 1600)
            .decode_bytes(b"this is not an image at all", "jpg")
            .expect_err("must fail");
        assert!(matches!(err, DecodeError::Corrupt(_)), "{err:?}");
    }

    #[test]
    fn heic_and_raw_and_unknown_are_unsupported() {
        let d = decoder(JpegBackend::DctScaled, 1600);
        for ext in ["heic", "heif", "cr2", "nef", "arw", "dng", "bmp", "txt"] {
            let err = d
                .decode_bytes(b"\0\0\0\x18ftypheic", ext)
                .expect_err("must fail");
            assert!(matches!(err, DecodeError::Unsupported(_)), "{ext}: {err:?}");
        }
    }

    #[test]
    fn resolves_location_through_the_root_lookup() {
        let dir = tempfile::tempdir().expect("tmp");
        let (rgb, w, h) = marker_rgb();
        std::fs::create_dir_all(dir.path().join("sub")).expect("mkdir");
        std::fs::write(
            dir.path().join("sub").join("A.JPG"),
            encode_jpeg(&rgb, w, h),
        )
        .expect("write");
        let root = dir.path().to_path_buf();
        let d = FastPhotoDecoder::new(move |id| (id == RootId(7)).then(|| root.clone()));
        let ok = d.decode(&PhotoLocation {
            root_id: RootId(7),
            rel_path: "sub/A.JPG".into(),
        });
        assert_eq!(ok.map(|i| (i.width, i.height)), Ok((96, 48)));
        let unknown = d.decode(&PhotoLocation {
            root_id: RootId(8),
            rel_path: "sub/A.JPG".into(),
        });
        assert_eq!(unknown, Err(DecodeError::NotFound));
        let missing = d.decode(&PhotoLocation {
            root_id: RootId(7),
            rel_path: "sub/B.JPG".into(),
        });
        assert_eq!(missing, Err(DecodeError::NotFound));
    }

    #[test]
    fn a_root_that_is_gone_is_unavailable_not_missing() {
        let dir = tempfile::tempdir().expect("tmp");
        let root = dir.path().join("usb-drive");
        let for_resolver = root.clone();
        let d = FastPhotoDecoder::new(move |_| Some(for_resolver.clone()));
        let location = PhotoLocation {
            root_id: RootId(1),
            rel_path: "a.jpg".into(),
        };
        // Folder not there at all: the drive is unplugged.
        assert_eq!(d.decode(&location), Err(DecodeError::RootUnavailable));
        // Plugged in, file really absent: that photo is missing.
        std::fs::create_dir_all(&root).expect("mkdir");
        assert_eq!(d.decode(&location), Err(DecodeError::NotFound));
    }
}
