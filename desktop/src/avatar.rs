//! The profile photo: the small picture other devices see, and the pictures of the devices nearby.
//!
//! The photo is cut to a square, reduced to 160 pixels and saved as a JPEG of a few kilobytes, the same size the
//! phone makes. Other devices fetch it over the encrypted link, so it must stay small and fast to send.

use anyhow::{bail, Context, Result};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::GenericImageView;
use std::path::{Path, PathBuf};

const SIDE: u32 = 160;
const QUALITY: u8 = 80;
/// The most the core accepts from a device nearby.
const MAX_BYTES: usize = 64 * 1024;

/// A picture as raw pixels, four bytes each, ready for the interface.
#[derive(Clone)]
pub struct Photo {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Where the profile photo is kept between two runs.
pub fn saved_path(config: &Path) -> PathBuf {
    config.join("avatar.jpg")
}

/// Makes the small JPEG for the picture at `path`: cut to a square from its middle, then reduced.
pub fn thumbnail(path: &Path) -> Result<Vec<u8>> {
    let picture = image::open(path).context("this picture cannot be read")?;
    let (width, height) = picture.dimensions();
    let side = width.min(height);
    let square = picture.crop_imm((width - side) / 2, (height - side) / 2, side, side);
    let small = square.resize_exact(SIDE, SIDE, FilterType::Triangle).to_rgb8();
    let mut bytes = Vec::new();
    JpegEncoder::new_with_quality(&mut bytes, QUALITY)
        .encode_image(&small)
        .context("the picture could not be reduced")?;
    if bytes.len() > MAX_BYTES {
        bail!("the picture is still too large after it was reduced");
    }
    Ok(bytes)
}

/// Reads the JPEG of a profile photo into pixels.
pub fn decode(jpeg: &[u8]) -> Result<Photo> {
    let rgba = image::load_from_memory(jpeg)
        .context("the profile photo is not a picture")?
        .into_rgba8();
    Ok(Photo {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("flick-avatar-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_wide_picture_becomes_a_small_square_jpeg() {
        let dir = scratch("wide");
        let path = dir.join("wide.png");
        image::RgbImage::from_pixel(600, 300, image::Rgb([30, 140, 220]))
            .save(&path)
            .unwrap();
        let jpeg = thumbnail(&path).unwrap();
        assert!(jpeg.len() < 20 * 1024, "a profile photo must stay small");
        let photo = decode(&jpeg).unwrap();
        assert_eq!((photo.width, photo.height), (160, 160));
        assert_eq!(photo.rgba.len(), 160 * 160 * 4);
    }

    #[test]
    fn the_middle_of_the_picture_is_kept() {
        let dir = scratch("middle");
        let path = dir.join("bands.png");
        // Red on the left, green in the middle, blue on the right.
        let mut picture = image::RgbImage::new(300, 100);
        for (x, _, pixel) in picture.enumerate_pixels_mut() {
            *pixel = match x {
                0..=99 => image::Rgb([255, 0, 0]),
                100..=199 => image::Rgb([0, 255, 0]),
                _ => image::Rgb([0, 0, 255]),
            };
        }
        picture.save(&path).unwrap();
        let photo = decode(&thumbnail(&path).unwrap()).unwrap();
        let centre = ((80 * 160) + 80) * 4;
        assert!(photo.rgba[centre + 1] > 200 && photo.rgba[centre] < 80, "the middle band must stay");
    }

    #[test]
    fn a_file_that_is_not_a_picture_is_an_error() {
        let dir = scratch("text");
        let path = dir.join("note.txt");
        std::fs::write(&path, "hello").unwrap();
        assert!(thumbnail(&path).is_err());
        assert!(decode(b"hello").is_err());
    }
}
