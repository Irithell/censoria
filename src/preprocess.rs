//! Image decoding and model.json-driven tensor preparation.
//!
//! Mirrors timm/torchvision evaluation transforms:
//! `shorter_side` truncates the longer side, the center crop offset uses round-half-to-even.

use std::io::Cursor;

use fast_image_resize as fr;
use image::{DynamicImage, ImageDecoder, ImageReader, Limits, RgbImage};

use crate::errors::{Error, Result, ERR_DECODE_FAILED};
use crate::model::{Filter, InputSpec, Layout, ResizeSpec};

/// Largest accepted width or height, against decompression bombs.
pub const MAX_DIMENSION: u32 = 16_384;

/// Decodes image bytes (JPEG, PNG, WebP) and applies the EXIF orientation.
pub fn decode(bytes: &[u8]) -> Result<RgbImage> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| Error::new(ERR_DECODE_FAILED, e))?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    reader.limits(limits);
    if reader.format().is_none() {
        return Err(Error::new(
            ERR_DECODE_FAILED,
            "unsupported or unrecognized image format (supported: JPEG, PNG, WebP)",
        ));
    }
    let mut decoder = reader
        .into_decoder()
        .map_err(|e| Error::new(ERR_DECODE_FAILED, e))?;
    let orientation = decoder
        .orientation()
        .map_err(|e| Error::new(ERR_DECODE_FAILED, e))?;
    let mut img =
        DynamicImage::from_decoder(decoder).map_err(|e| Error::new(ERR_DECODE_FAILED, e))?;
    img.apply_orientation(orientation);
    if img.width() == 0 || img.height() == 0 {
        return Err(Error::new(
            ERR_DECODE_FAILED,
            "image has zero width or height",
        ));
    }
    // Alpha is dropped, not composited, like PIL's convert("RGB").
    Ok(img.to_rgb8())
}

/// Size after the resize step, before the crop.
pub fn resized_dims(w: u32, h: u32, spec: &ResizeSpec) -> (u32, u32) {
    match *spec {
        ResizeSpec::Exact { width, height, .. } => (width, height),
        ResizeSpec::ShorterSide { size, .. } => {
            let (short, long) = if w <= h { (w, h) } else { (h, w) };
            // truncated like torchvision Resize(int), not rounded
            let new_long = (size as u64 * long as u64 / short as u64) as u32;
            if w <= h {
                (size, new_long)
            } else {
                (new_long, size)
            }
        }
    }
}

/// Center crop offset, `int(round(diff / 2))` with Python's round-half-to-even.
pub fn crop_offset(full: u32, crop: u32) -> u32 {
    ((full - crop) as f64 / 2.0).round_ties_even() as u32
}

/// Resizes with Pillow-style convolution (fast_image_resize), matching PIL's
/// BICUBIC/BILINEAR more closely than `image::imageops`.
fn resize(img: &RgbImage, w: u32, h: u32, filter: Filter) -> RgbImage {
    if (img.width(), img.height()) == (w, h) {
        return img.clone(); // PIL returns a copy for same-size resizes
    }
    let alg = match filter {
        Filter::Nearest => fr::ResizeAlg::Nearest,
        Filter::Bilinear => fr::ResizeAlg::Convolution(fr::FilterType::Bilinear),
        Filter::Bicubic => fr::ResizeAlg::Convolution(fr::FilterType::CatmullRom),
    };
    let src =
        fr::images::ImageRef::new(img.width(), img.height(), img.as_raw(), fr::PixelType::U8x3)
            .expect("RgbImage buffer matches U8x3");
    let mut dst = fr::images::Image::new(w, h, fr::PixelType::U8x3);
    fr::Resizer::new()
        .resize(&src, &mut dst, &fr::ResizeOptions::new().resize_alg(alg))
        .expect("non-zero sizes and equal pixel types");
    RgbImage::from_raw(w, h, dst.into_vec()).expect("U8x3 buffer matches RgbImage")
}

/// Builds the flat f32 input tensor and its shape `[1, ...]` for one image.
pub fn to_tensor(img: &RgbImage, spec: &InputSpec) -> (Vec<usize>, Vec<f32>) {
    let (rw, rh) = resized_dims(img.width(), img.height(), &spec.resize);
    let resized = resize(img, rw, rh, spec.resize.filter());
    let (cw, ch) = (spec.crop.width, spec.crop.height);
    let (left, top) = (crop_offset(rw, cw), crop_offset(rh, ch));

    let order: [usize; 3] = if spec.channel_order_bgr() {
        [2, 1, 0]
    } else {
        [0, 1, 2]
    };
    let (w, h) = (cw as usize, ch as usize);
    let mut data = vec![0f32; 3 * w * h];
    for y in 0..h {
        for x in 0..w {
            let px = resized.get_pixel(left + x as u32, top + y as u32).0;
            for (c, &src) in order.iter().enumerate() {
                let v = (px[src] as f32 * spec.scale - spec.mean[c]) / spec.std[c];
                let idx = match spec.layout {
                    Layout::Nchw => c * h * w + y * w + x,
                    Layout::Nhwc => (y * w + x) * 3 + c,
                };
                data[idx] = v;
            }
        }
    }
    let shape = match spec.layout {
        Layout::Nchw => vec![1, 3, h, w],
        Layout::Nhwc => vec![1, h, w, 3],
    };
    (shape, data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shorter_side_truncates_longer_side() {
        let s = ResizeSpec::ShorterSide {
            size: 384,
            filter: Filter::Bicubic,
        };
        // 384 * 1000 / 683 = 562.2 -> 562
        assert_eq!(resized_dims(683, 1000, &s), (384, 562));
        // 384 * 1919 / 1000 = 736.896 -> truncated to 736, round would give 737
        assert_eq!(resized_dims(1919, 1000, &s), (736, 384));
        assert_eq!(resized_dims(500, 500, &s), (384, 384));
    }

    #[test]
    fn exact_ignores_aspect() {
        let s = ResizeSpec::Exact {
            width: 256,
            height: 256,
            filter: Filter::Bilinear,
        };
        assert_eq!(resized_dims(1000, 30, &s), (256, 256));
    }

    #[test]
    fn crop_offset_rounds_half_to_even() {
        assert_eq!(crop_offset(256, 224), 16);
        assert_eq!(crop_offset(385, 384), 0); // 0.5 -> 0
        assert_eq!(crop_offset(387, 384), 2); // 1.5 -> 2
        assert_eq!(crop_offset(389, 384), 2); // 2.5 -> 2
    }

    #[test]
    fn tensor_layout_and_normalization() {
        let img = RgbImage::from_fn(4, 4, |x, _| image::Rgb([x as u8 * 10, 100, 200]));
        let mut spec: InputSpec = serde_json::from_value(serde_json::json!({
            "name": "x", "layout": "NHWC",
            "resize": {"mode": "exact", "width": 4, "height": 4, "filter": "nearest"},
            "crop": {"width": 2, "height": 2},
            "channel_order": "BGR", "scale": 1.0, "mean": [1.0, 2.0, 3.0], "std": [1.0, 1.0, 2.0]
        }))
        .unwrap();
        let (shape, data) = to_tensor(&img, &spec);
        assert_eq!(shape, vec![1, 2, 2, 3]);
        // crop starts at x=1; first pixel RGB (10,100,200) -> BGR (200,100,10)
        assert_eq!(&data[..3], &[199.0, 98.0, 3.5]);

        spec.layout = Layout::Nchw;
        spec.channel_order = "RGB".into();
        let (shape, data) = to_tensor(&img, &spec);
        assert_eq!(shape, vec![1, 3, 2, 2]);
        assert_eq!(data[0], 9.0); // R of (1,1)
        assert_eq!(data[4], 98.0); // G plane
    }
}
