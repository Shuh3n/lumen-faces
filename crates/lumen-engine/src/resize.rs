//! Fast SIMD resize of packed RGB8 buffers.

/// Resizes a packed RGB8 buffer to `dst_w` x `dst_h` (bilinear, area-aware when shrinking).
pub fn resize_rgb(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
) -> Result<Vec<u8>, String> {
    use fast_image_resize::images::{Image, ImageRef};
    use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions};

    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
        return Err("zero-sized image".into());
    }
    if src_w == dst_w && src_h == dst_h {
        let expected = src_w as usize * src_h as usize * 3;
        return src
            .get(..expected)
            .map(<[u8]>::to_vec)
            .ok_or_else(|| "buffer too small".into());
    }
    let src_img = ImageRef::new(src_w, src_h, src, PixelType::U8x3).map_err(|e| e.to_string())?;
    let mut dst_img = Image::new(dst_w, dst_h, PixelType::U8x3);
    let options = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::Bilinear));
    RESIZER.with(|r| {
        r.borrow_mut()
            .resize(&src_img, &mut dst_img, &options)
            .map_err(|e| e.to_string())
    })?;
    Ok(dst_img.into_vec())
}

thread_local! {
    /// One resizer per thread: it keeps scratch buffers between calls.
    static RESIZER: std::cell::RefCell<fast_image_resize::Resizer> =
        std::cell::RefCell::new(fast_image_resize::Resizer::new());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solid_color_stays_solid_and_dims_match() {
        let src: Vec<u8> = std::iter::repeat_n([200u8, 100, 50], 64 * 48)
            .flatten()
            .collect();
        let out = resize_rgb(&src, 64, 48, 16, 12).expect("resize");
        assert_eq!(out.len(), 16 * 12 * 3);
        for px in out.chunks(3) {
            assert_eq!(px, [200, 100, 50]);
        }
    }

    #[test]
    fn same_size_is_identity() {
        let src: Vec<u8> = (0..4 * 4 * 3).map(|i| (i * 5) as u8).collect();
        assert_eq!(resize_rgb(&src, 4, 4, 4, 4).expect("resize"), src);
    }

    #[test]
    fn rejects_short_buffer_and_zero_size() {
        assert!(resize_rgb(&[0; 10], 4, 4, 2, 2).is_err());
        assert!(resize_rgb(&[0; 48], 4, 4, 0, 2).is_err());
    }
}
