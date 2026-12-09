//! JPEG decoding strategies. Both return packed RGB8 with the long side at most `max_side`,
//! in the stored (not yet EXIF-rotated) orientation.

use lumen_core::ports::DecodeError;

use super::fit_within;
use crate::resize::resize_rgb;

/// Decoded pixels and their size.
pub type Pixels = (Vec<u8>, u32, u32);

fn corrupt(e: impl std::fmt::Display) -> DecodeError {
    DecodeError::Corrupt(e.to_string())
}

/// `jpeg-decoder` with DCT-domain scaling to the smallest scale that still covers the
/// target, then a fast resize to the exact size.
pub fn decode_dct_scaled(bytes: &[u8], max_side: u32) -> Result<Pixels, DecodeError> {
    use jpeg_decoder::{Decoder, PixelFormat};

    let mut dec = Decoder::new(bytes);
    dec.read_info().map_err(map_jpeg_decoder_error)?;
    let info = dec.info().ok_or_else(|| corrupt("missing JPEG header"))?;
    let (target_w, target_h) = fit_within(u32::from(info.width), u32::from(info.height), max_side);
    if (target_w, target_h) != (u32::from(info.width), u32::from(info.height)) {
        dec.scale(target_w as u16, target_h as u16)
            .map_err(map_jpeg_decoder_error)?;
    }
    let pixels = dec.decode().map_err(map_jpeg_decoder_error)?;
    let info = dec.info().ok_or_else(|| corrupt("missing JPEG header"))?;
    let (w, h) = (u32::from(info.width), u32::from(info.height));
    let rgb = match info.pixel_format {
        PixelFormat::RGB24 => pixels,
        PixelFormat::L8 => pixels.iter().flat_map(|&v| [v, v, v]).collect(),
        PixelFormat::L16 => return Err(DecodeError::Unsupported("16-bit JPEG".into())),
        PixelFormat::CMYK32 => return Err(DecodeError::Unsupported("CMYK JPEG".into())),
    };
    if rgb.len() != w as usize * h as usize * 3 {
        return Err(corrupt("decoded size does not match header"));
    }
    finish(rgb, w, h, target_w, target_h)
}

/// `zune-jpeg` full-size decode, then a fast resize.
pub fn decode_zune_full(bytes: &[u8], max_side: u32) -> Result<Pixels, DecodeError> {
    use zune_core::bytestream::ZCursor;
    use zune_core::colorspace::ColorSpace;
    use zune_core::options::DecoderOptions;
    use zune_jpeg::JpegDecoder;

    let options = DecoderOptions::default()
        .jpeg_set_out_colorspace(ColorSpace::RGB)
        .set_strict_mode(true);
    let mut dec = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    dec.decode_headers().map_err(map_zune_error)?;
    let (w, h) = dec
        .dimensions()
        .ok_or_else(|| corrupt("missing JPEG header"))?;
    let (w, h) = (w as u32, h as u32);
    let rgb = dec.decode().map_err(map_zune_error)?;
    if rgb.len() != w as usize * h as usize * 3 {
        return Err(corrupt("decoded size does not match header"));
    }
    let (target_w, target_h) = fit_within(w, h, max_side);
    finish(rgb, w, h, target_w, target_h)
}

fn finish(
    rgb: Vec<u8>,
    w: u32,
    h: u32,
    target_w: u32,
    target_h: u32,
) -> Result<Pixels, DecodeError> {
    if (w, h) == (target_w, target_h) {
        return Ok((rgb, w, h));
    }
    let resized = resize_rgb(&rgb, w, h, target_w, target_h).map_err(DecodeError::Io)?;
    Ok((resized, target_w, target_h))
}

fn map_jpeg_decoder_error(e: jpeg_decoder::Error) -> DecodeError {
    match e {
        jpeg_decoder::Error::Unsupported(feature) => {
            DecodeError::Unsupported(format!("JPEG feature: {feature:?}"))
        }
        other => corrupt(other),
    }
}

fn map_zune_error(e: zune_jpeg::errors::DecodeErrors) -> DecodeError {
    use zune_jpeg::errors::DecodeErrors;
    match e {
        DecodeErrors::Unsupported(u) => DecodeError::Unsupported(format!("JPEG feature: {u:?}")),
        other => corrupt(format!("{other:?}")),
    }
}
