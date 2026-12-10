//! Collage sheets: a header strip (person and event name, in Atkinson
//! Hyperlegible) over a grid of cover-cropped, EXIF-oriented tiles, encoded as JPEG.
//!
//! Rendering is deterministic: the same photos give the same bytes.

use ab_glyph::{Font, FontRef, PxScale, ScaleFont, point};
use image::codecs::jpeg::JpegEncoder;
use image::{ExtendedColorType, ImageEncoder};
use lumen_core::ports::DecodedImage;
use lumen_engine::resize::resize_rgb;

use crate::error::ExportError;
use crate::layout::{CollageLayout, Geometry, Rect, cover_crop, tile_rects};

/// JPEG quality of collage sheets.
pub const JPEG_QUALITY: u8 = 88;

const FONT_BOLD: &[u8] = include_bytes!("../assets/AtkinsonHyperlegible-Bold.ttf");
const FONT_REGULAR: &[u8] = include_bytes!("../assets/AtkinsonHyperlegible-Regular.ttf");

const BACKGROUND: [u8; 3] = [246, 244, 239];
const HEADER_BG: [u8; 3] = [32, 36, 46];
const TITLE_FG: [u8; 3] = [255, 255, 255];
const SUBTITLE_FG: [u8; 3] = [196, 203, 216];

/// What a sheet says about itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetInfo<'a> {
    /// The person's display name.
    pub person: &'a str,
    /// The event / project name (may be empty).
    pub event: &'a str,
    /// Sheet number from 1.
    pub page: u32,
    /// Sheets of this person.
    pub pages: u32,
}

/// An RGB canvas.
struct Canvas {
    width: u32,
    height: u32,
    rgb: Vec<u8>,
}

impl Canvas {
    fn new(width: u32, height: u32, color: [u8; 3]) -> Self {
        let row: Vec<u8> = color.repeat(width as usize);
        let mut rgb = Vec::with_capacity(row.len() * height as usize);
        for _ in 0..height {
            rgb.extend_from_slice(&row);
        }
        Self { width, height, rgb }
    }

    fn fill(&mut self, r: Rect, color: [u8; 3]) {
        for y in r.y..(r.y + r.h).min(self.height) {
            let row = (y as usize * self.width as usize + r.x as usize) * 3;
            let end = row + (r.w.min(self.width - r.x)) as usize * 3;
            for px in self.rgb[row..end].as_chunks_mut::<3>().0 {
                *px = color;
            }
        }
    }

    fn blit(&mut self, x: u32, y: u32, w: u32, h: u32, rgb: &[u8]) {
        for row in 0..h {
            let src = row as usize * w as usize * 3;
            let dst = ((y + row) as usize * self.width as usize + x as usize) * 3;
            self.rgb[dst..dst + w as usize * 3].copy_from_slice(&rgb[src..src + w as usize * 3]);
        }
    }

    fn blend(&mut self, x: i64, y: i64, coverage: f32, color: [u8; 3]) {
        if x < 0 || y < 0 || x >= i64::from(self.width) || y >= i64::from(self.height) {
            return;
        }
        let i = (y as usize * self.width as usize + x as usize) * 3;
        for (c, target) in color.iter().zip(&mut self.rgb[i..i + 3]) {
            let mixed = f32::from(*target) * (1.0 - coverage) + f32::from(*c) * coverage;
            *target = mixed.round().clamp(0.0, 255.0) as u8;
        }
    }
}

/// Width of `text` at `size` px.
fn text_width(font: &FontRef<'_>, size: f32, text: &str) -> f32 {
    let scaled = font.as_scaled(PxScale::from(size));
    let mut width = 0.0;
    let mut previous = None;
    for c in text.chars() {
        let id = font.glyph_id(c);
        if let Some(p) = previous {
            width += scaled.kern(p, id);
        }
        width += scaled.h_advance(id);
        previous = Some(id);
    }
    width
}

/// The largest size `<= wanted` (and `>= min`) at which `text` fits `max_width`.
fn fit_size(font: &FontRef<'_>, wanted: f32, min: f32, max_width: f32, text: &str) -> f32 {
    let mut size = wanted;
    while size > min && text_width(font, size, text) > max_width {
        size -= 2.0;
    }
    size.max(min)
}

/// Draws `text` with its left edge at `x`, vertically centered on `center_y`.
fn draw_text(
    canvas: &mut Canvas,
    font: &FontRef<'_>,
    size: f32,
    x: f32,
    center_y: f32,
    text: &str,
    color: [u8; 3],
) {
    let scaled = font.as_scaled(PxScale::from(size));
    let baseline = center_y + (scaled.ascent() + scaled.descent()) / 2.0;
    let mut cursor = x;
    let mut previous = None;
    for c in text.chars() {
        let id = font.glyph_id(c);
        if let Some(p) = previous {
            cursor += scaled.kern(p, id);
        }
        let glyph = id.with_scale_and_position(PxScale::from(size), point(cursor, baseline));
        if let Some(outlined) = font.outline_glyph(glyph) {
            let bounds = outlined.px_bounds();
            outlined.draw(|gx, gy, coverage| {
                canvas.blend(
                    bounds.min.x as i64 + i64::from(gx),
                    bounds.min.y as i64 + i64::from(gy),
                    coverage,
                    color,
                );
            });
        }
        cursor += scaled.h_advance(id);
        previous = Some(id);
    }
}

fn draw_header(canvas: &mut Canvas, g: &Geometry, info: &SheetInfo<'_>) -> Result<(), ExportError> {
    let bold =
        FontRef::try_from_slice(FONT_BOLD).map_err(|e| ExportError::Render(e.to_string()))?;
    let regular =
        FontRef::try_from_slice(FONT_REGULAR).map_err(|e| ExportError::Render(e.to_string()))?;
    canvas.fill(
        Rect {
            x: 0,
            y: 0,
            w: g.width,
            h: g.header_h,
        },
        HEADER_BG,
    );
    let pad = g.margin as f32;
    let center = g.header_h as f32 / 2.0;

    let page = format!("{} / {}", info.page, info.pages);
    let right = if info.event.is_empty() {
        page
    } else {
        format!("{}  \u{b7}  {page}", info.event)
    };
    let right_size = fit_size(
        &regular,
        g.header_h as f32 * 0.26,
        12.0,
        g.width as f32 * 0.38,
        &right,
    );
    let right_width = text_width(&regular, right_size, &right);
    draw_text(
        canvas,
        &regular,
        right_size,
        g.width as f32 - pad - right_width,
        center,
        &right,
        SUBTITLE_FG,
    );

    let title_room = g.width as f32 - 3.0 * pad - right_width;
    let title_size = fit_size(
        &bold,
        g.header_h as f32 * 0.46,
        14.0,
        title_room,
        info.person,
    );
    draw_text(
        canvas,
        &bold,
        title_size,
        pad,
        center,
        info.person,
        TITLE_FG,
    );
    Ok(())
}

fn tile_pixels(image: &DecodedImage, tile: &Rect) -> Result<Vec<u8>, ExportError> {
    let expected = image.width as usize * image.height as usize * 3;
    if image.width == 0 || image.height == 0 || image.rgb.len() != expected {
        return Err(ExportError::Render("unusable decoded photo".into()));
    }
    let crop = cover_crop(image.width, image.height, tile.w, tile.h);
    let stride = image.width as usize * 3;
    let mut region = Vec::with_capacity(crop.w as usize * crop.h as usize * 3);
    for row in crop.y..crop.y + crop.h {
        let start = row as usize * stride + crop.x as usize * 3;
        region.extend_from_slice(&image.rgb[start..start + crop.w as usize * 3]);
    }
    resize_rgb(&region, crop.w, crop.h, tile.w, tile.h).map_err(ExportError::Render)
}

/// Renders one sheet and returns it as JPEG bytes. At most
/// `layout.per_sheet()` photos; fewer leave the remaining tiles empty.
pub fn render_sheet(
    layout: CollageLayout,
    info: &SheetInfo<'_>,
    photos: &[DecodedImage],
) -> Result<Vec<u8>, ExportError> {
    let g = layout.geometry();
    let tiles = tile_rects(&g);
    if photos.len() > tiles.len() {
        return Err(ExportError::Render(format!(
            "{} photos do not fit a {}-tile sheet",
            photos.len(),
            tiles.len()
        )));
    }
    let mut canvas = Canvas::new(g.width, g.height, BACKGROUND);
    draw_header(&mut canvas, &g, info)?;
    for (photo, tile) in photos.iter().zip(&tiles) {
        let pixels = tile_pixels(photo, tile)?;
        canvas.blit(tile.x, tile.y, tile.w, tile.h, &pixels);
    }
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY)
        .write_image(&canvas.rgb, g.width, g.height, ExtendedColorType::Rgb8)
        .map_err(|e| ExportError::Render(e.to_string()))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(w: u32, h: u32, color: [u8; 3]) -> DecodedImage {
        DecodedImage {
            width: w,
            height: h,
            rgb: color
                .iter()
                .copied()
                .cycle()
                .take(w as usize * h as usize * 3)
                .collect(),
        }
    }

    fn info(person: &str) -> SheetInfo<'_> {
        SheetInfo {
            person,
            event: "Summer Camp 2026",
            page: 1,
            pages: 2,
        }
    }

    fn decode(jpeg: &[u8]) -> image::RgbImage {
        image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg)
            .expect("valid jpeg")
            .into_rgb8()
    }

    #[test]
    fn fonts_load() {
        assert!(FontRef::try_from_slice(FONT_BOLD).is_ok());
        assert!(FontRef::try_from_slice(FONT_REGULAR).is_ok());
    }

    #[test]
    fn rendered_sheets_have_the_layout_dimensions() {
        for layout in [CollageLayout::A4, CollageLayout::Phone] {
            let g = layout.geometry();
            let photos = vec![solid(200, 100, [200, 30, 30]); 3];
            let jpeg = render_sheet(layout, &info("Ana Pérez"), &photos).expect("render");
            let img = decode(&jpeg);
            assert_eq!(img.dimensions(), (g.width, g.height), "{layout:?}");
        }
    }

    #[test]
    fn tiles_hold_the_photos_and_the_rest_stays_background() {
        let layout = CollageLayout::Phone;
        let g = layout.geometry();
        let tiles = tile_rects(&g);
        let photos = [
            solid(300, 200, [220, 20, 20]),
            solid(100, 300, [20, 20, 220]),
        ];
        let img = decode(&render_sheet(layout, &info("Ana"), &photos).expect("render"));
        let center = |r: &Rect| img.get_pixel(r.x + r.w / 2, r.y + r.h / 2).0;
        let red = center(&tiles[0]);
        let blue = center(&tiles[1]);
        assert!(red[0] > 180 && red[1] < 70 && red[2] < 70, "{red:?}");
        assert!(blue[2] > 180 && blue[0] < 70 && blue[1] < 70, "{blue:?}");
        let empty = center(&tiles[5]);
        assert!(empty.iter().all(|c| (230..=255).contains(c)), "{empty:?}");
    }

    #[test]
    fn the_header_is_dark_and_carries_text() {
        let layout = CollageLayout::A4;
        let g = layout.geometry();
        let img = decode(&render_sheet(layout, &info("Ana Pérez"), &[]).expect("render"));
        let corner = img.get_pixel(5, 5).0;
        assert!(corner.iter().all(|c| *c < 70), "{corner:?}");
        // Some pixel of the title area is bright (the glyphs).
        let mut bright = 0;
        for y in 0..g.header_h {
            for x in g.margin..g.width / 2 {
                if img.get_pixel(x, y).0[0] > 180 {
                    bright += 1;
                }
            }
        }
        assert!(
            bright > 200,
            "title text not drawn ({bright} bright pixels)"
        );
        let below = img.get_pixel(g.width / 2, g.header_h + 5).0;
        assert!(
            below.iter().all(|c| *c > 200),
            "grid area is light: {below:?}"
        );
    }

    #[test]
    fn very_long_names_still_fit_the_header() {
        let long = "Maria de los Angeles Fernandez de la Vega y Montenegro Ortiz";
        let layout = CollageLayout::Phone;
        let g = layout.geometry();
        let img = decode(&render_sheet(layout, &info(long), &[]).expect("render"));
        // The right margin of the header stays clean of title glyphs.
        for y in 0..g.header_h {
            let p = img.get_pixel(g.width - 3, y).0;
            assert!(p[0] < 90, "text overflowed the header edge at y={y}: {p:?}");
        }
    }

    #[test]
    fn rendering_is_deterministic() {
        let photos = vec![solid(64, 48, [10, 200, 90]); 4];
        let a = render_sheet(CollageLayout::Phone, &info("Ana"), &photos).unwrap();
        let b = render_sheet(CollageLayout::Phone, &info("Ana"), &photos).unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn too_many_photos_or_broken_buffers_are_errors() {
        let nine = vec![solid(10, 10, [0, 0, 0]); 9];
        assert!(render_sheet(CollageLayout::Phone, &info("A"), &nine).is_err());
        let broken = DecodedImage {
            width: 10,
            height: 10,
            rgb: vec![0; 5],
        };
        assert!(render_sheet(CollageLayout::A4, &info("A"), &[broken]).is_err());
    }
}
