//! Collage geometry: sheet formats, tile rectangles, sheet counts and the
//! cover crop. Pure integer/float math, no pixels.

/// Collage sheet format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollageLayout {
    /// Landscape A4 at 300 dpi (3508 x 2480), 3 x 3 tiles.
    A4,
    /// Portrait phone screen (1080 x 1920), 2 x 4 tiles.
    Phone,
}

/// A pixel rectangle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    /// Left edge.
    pub x: u32,
    /// Top edge.
    pub y: u32,
    /// Width.
    pub w: u32,
    /// Height.
    pub h: u32,
}

/// Dimensions of a sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Geometry {
    /// Sheet width.
    pub width: u32,
    /// Sheet height.
    pub height: u32,
    /// Tiles per row.
    pub cols: u32,
    /// Tile rows.
    pub rows: u32,
    /// Height of the header strip (person and event name).
    pub header_h: u32,
    /// Outer margin around the tile grid.
    pub margin: u32,
    /// Space between tiles.
    pub gap: u32,
}

impl CollageLayout {
    /// Stable name (CLI value and stored option).
    pub fn name(self) -> &'static str {
        match self {
            Self::A4 => "a4",
            Self::Phone => "phone",
        }
    }

    /// Inverse of [`CollageLayout::name`].
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "a4" => Some(Self::A4),
            "phone" => Some(Self::Phone),
            _ => None,
        }
    }

    /// The sheet dimensions.
    pub fn geometry(self) -> Geometry {
        match self {
            Self::A4 => Geometry {
                width: 3508,
                height: 2480,
                cols: 3,
                rows: 3,
                header_h: 220,
                margin: 60,
                gap: 30,
            },
            Self::Phone => Geometry {
                width: 1080,
                height: 1920,
                cols: 2,
                rows: 4,
                header_h: 200,
                margin: 30,
                gap: 20,
            },
        }
    }

    /// Photos per sheet.
    pub fn per_sheet(self) -> usize {
        let g = self.geometry();
        (g.cols * g.rows) as usize
    }
}

/// Number of sheets needed for `photos` photos (0 photos need no sheet).
pub fn sheet_count(photos: usize, per_sheet: usize) -> usize {
    photos.div_ceil(per_sheet.max(1))
}

/// Tile rectangles in reading order (left to right, top to bottom). The grid
/// sits below the header strip and is centered in the leftover space.
pub fn tile_rects(g: &Geometry) -> Vec<Rect> {
    let area_w = g.width - 2 * g.margin;
    let tile_w = (area_w - (g.cols - 1) * g.gap) / g.cols;
    let used_w = g.cols * tile_w + (g.cols - 1) * g.gap;
    let x0 = g.margin + (area_w - used_w) / 2;

    let top = g.header_h + g.gap;
    let area_h = g.height - top - g.margin;
    let tile_h = (area_h - (g.rows - 1) * g.gap) / g.rows;
    let used_h = g.rows * tile_h + (g.rows - 1) * g.gap;
    let y0 = top + (area_h - used_h) / 2;

    let mut rects = Vec::with_capacity((g.cols * g.rows) as usize);
    for row in 0..g.rows {
        for col in 0..g.cols {
            rects.push(Rect {
                x: x0 + col * (tile_w + g.gap),
                y: y0 + row * (tile_h + g.gap),
                w: tile_w,
                h: tile_h,
            });
        }
    }
    rects
}

/// The part of a `src_w` x `src_h` image that fills a `tile_w` x `tile_h`
/// tile with the tile's aspect ratio ("cover"): centered, as large as
/// possible.
pub fn cover_crop(src_w: u32, src_h: u32, tile_w: u32, tile_h: u32) -> Rect {
    let (sw, sh, tw, th) = (
        f64::from(src_w),
        f64::from(src_h),
        f64::from(tile_w),
        f64::from(tile_h),
    );
    let scale = (tw / sw).max(th / sh);
    let w = ((tw / scale).round() as u32).clamp(1, src_w.max(1));
    let h = ((th / scale).round() as u32).clamp(1, src_h.max(1));
    Rect {
        x: (src_w - w) / 2,
        y: (src_h - h) / 2,
        w,
        h,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a4_is_300_dpi_landscape_and_phone_is_portrait_hd() {
        let a4 = CollageLayout::A4.geometry();
        assert_eq!((a4.width, a4.height), (3508, 2480));
        let phone = CollageLayout::Phone.geometry();
        assert_eq!((phone.width, phone.height), (1080, 1920));
        assert_eq!(CollageLayout::A4.per_sheet(), 9);
        assert_eq!(CollageLayout::Phone.per_sheet(), 8);
    }

    #[test]
    fn layout_names_round_trip() {
        for l in [CollageLayout::A4, CollageLayout::Phone] {
            assert_eq!(CollageLayout::parse(l.name()), Some(l));
        }
        assert_eq!(CollageLayout::parse("A4"), None);
    }

    #[test]
    fn sheet_counts() {
        assert_eq!(sheet_count(0, 9), 0);
        assert_eq!(sheet_count(1, 9), 1);
        assert_eq!(sheet_count(9, 9), 1);
        assert_eq!(sheet_count(10, 9), 2);
        assert_eq!(sheet_count(18, 9), 2);
        assert_eq!(sheet_count(19, 9), 3);
        assert_eq!(
            sheet_count(5, 0),
            5,
            "a zero page size degrades, not panics"
        );
    }

    #[test]
    fn a4_tiles_are_exact() {
        let rects = tile_rects(&CollageLayout::A4.geometry());
        assert_eq!(rects.len(), 9);
        // width: (3508 - 120 - 60) / 3 = 1109, used 3387, centered in 3388.
        // height: top 250, area 2480 - 250 - 60 = 2170, (2170 - 60) / 3 = 703.
        assert_eq!(
            rects[0],
            Rect {
                x: 60,
                y: 250,
                w: 1109,
                h: 703
            }
        );
        assert_eq!(rects[1].x, 60 + 1109 + 30);
        assert_eq!(rects[3].y, 250 + 703 + 30);
        assert_eq!(rects[8].x, 60 + 2 * (1109 + 30));
        assert_eq!(rects[8].y, 250 + 2 * (703 + 30));
    }

    #[test]
    fn tiles_stay_inside_the_sheet_below_the_header_and_never_overlap() {
        for layout in [CollageLayout::A4, CollageLayout::Phone] {
            let g = layout.geometry();
            let rects = tile_rects(&g);
            assert_eq!(rects.len(), layout.per_sheet());
            for r in &rects {
                assert!(r.w > 0 && r.h > 0);
                assert!(r.x >= g.margin && r.x + r.w <= g.width - g.margin, "{r:?}");
                assert!(
                    r.y >= g.header_h && r.y + r.h <= g.height - g.margin,
                    "{r:?}"
                );
            }
            for (i, a) in rects.iter().enumerate() {
                for b in &rects[i + 1..] {
                    let apart = a.x + a.w <= b.x
                        || b.x + b.w <= a.x
                        || a.y + a.h <= b.y
                        || b.y + b.h <= a.y;
                    assert!(apart, "{a:?} overlaps {b:?}");
                }
            }
        }
    }

    #[test]
    fn cover_crop_fills_the_tile_with_its_aspect_ratio() {
        // Wide photo into a square tile: full height, centered width.
        assert_eq!(
            cover_crop(400, 200, 100, 100),
            Rect {
                x: 100,
                y: 0,
                w: 200,
                h: 200
            }
        );
        // Tall photo into a wide tile: full width, centered height.
        assert_eq!(
            cover_crop(200, 400, 100, 50),
            Rect {
                x: 0,
                y: 150,
                w: 200,
                h: 100
            }
        );
        // Same aspect: the whole photo.
        assert_eq!(
            cover_crop(300, 200, 150, 100),
            Rect {
                x: 0,
                y: 0,
                w: 300,
                h: 200
            }
        );
    }

    #[test]
    fn cover_crop_never_leaves_the_image() {
        for (sw, sh) in [(1, 1), (7, 3), (3, 7), (1600, 1067), (50, 5000)] {
            for (tw, th) in [(1109, 703), (510, 450), (1, 1), (3, 100)] {
                let c = cover_crop(sw, sh, tw, th);
                assert!(c.w >= 1 && c.h >= 1);
                assert!(c.x + c.w <= sw && c.y + c.h <= sh, "{sw}x{sh} -> {c:?}");
            }
        }
    }
}
