use image::{codecs::jpeg::JpegEncoder, imageops::FilterType, DynamicImage};

use crate::{Error, Result, RgbaImage};

const LONG_EDGE: u32 = 2048;

/// Encode a screenshot in memory, consuming the full-size source frame.
pub fn encode_shot(frame: RgbaImage) -> Result<Vec<u8>> {
    if frame.width() == 0 || frame.height() == 0 {
        return Err(Error::new("Cannot encode an empty screenshot"));
    }
    let frame = DynamicImage::ImageRgba8(frame);
    let rgb = if frame.width().max(frame.height()) > LONG_EDGE {
        let resized = frame.resize(LONG_EDGE, LONG_EDGE, FilterType::Lanczos3);
        drop(frame);
        resized.into_rgb8()
    } else {
        frame.into_rgb8()
    };
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, 92)
        .encode_image(&rgb)
        .map_err(|error| Error::new(format!("Could not encode the screenshot. {error}")))?;
    Ok(jpeg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jpeg_preserves_aspect_ratio_and_caps_either_edge() {
        for ((width, height), expected) in [
            ((2560, 1280), (2048, 1024)),
            ((1280, 2560), (1024, 2048)),
            ((1920, 1080), (1920, 1080)),
            ((400, 200), (400, 200)),
        ] {
            let jpeg = encode_shot(RgbaImage::new(width, height)).expect("encode screenshot");
            let decoded = image::load_from_memory(&jpeg).expect("decode jpeg");
            assert_eq!((decoded.width(), decoded.height()), expected);
        }
    }
}
