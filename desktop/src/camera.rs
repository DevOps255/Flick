//! Watches the camera for the two moves of the Xiaomi gesture and reports them.
//!
//! The camera is on only while the PC to PC screen is open. The interface says so through `wanted`. When it turns
//! false, the camera is released and its light goes out.

use crate::hand::{classify, HandEvent, Pose, Tracker};
use crate::models;
use crate::vision::{Frame, HandTracker};
use anyhow::{Context, Result};
use nokhwa::pixel_format::RgbFormat;
use nokhwa::utils::{
    CameraFormat, CameraIndex, FrameFormat, RequestedFormat, RequestedFormatType, Resolution,
};
use nokhwa::Camera;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, watch};

/// A hand is looked for this often. The models are light, and a hand moves slowly compared with this.
const FRAME_EVERY: Duration = Duration::from_millis(66);
/// How long to wait before opening the camera again after a failure.
const RETRY_AFTER: Duration = Duration::from_secs(5);
/// How often to check whether the camera is wanted again, while it is not.
const IDLE_CHECK: Duration = Duration::from_millis(300);

pub enum Update {
    Hand(HandEvent),
    /// A message for the screen, or an empty one to clear it.
    Status(String),
    /// What the camera sees right now, in words, sent when it changes.
    Seen(&'static str),
}

/// Starts the camera thread. It ends when `updates` has no receiver any more.
pub fn spawn(wanted: watch::Receiver<bool>, updates: mpsc::UnboundedSender<Update>) {
    let result = std::thread::Builder::new()
        .name("flick-camera".to_string())
        .spawn(move || run(wanted, updates));
    if let Err(error) = result {
        eprintln!("cannot start the camera thread: {error}");
    }
}

fn run(wanted: watch::Receiver<bool>, updates: mpsc::UnboundedSender<Update>) {
    let mut hands: Option<HandTracker> = None;
    loop {
        if updates.is_closed() {
            return;
        }
        if !*wanted.borrow() {
            std::thread::sleep(IDLE_CHECK);
            continue;
        }
        if let Err(error) = watch_camera(&wanted, &updates, &mut hands) {
            let _ = updates.send(Update::Status(format!("The camera cannot be used: {error:#}")));
            std::thread::sleep(RETRY_AFTER);
        }
    }
}

/// Turns a camera buffer into RGB pixels. Most webcams send JPEG pictures, which are decoded here with the `image`
/// crate: the JPEG decoder of `nokhwa` needs a C library, and without it `nokhwa` reports an error that talks about
/// WebAssembly. Other formats, such as YUYV, are converted by `nokhwa` itself.
fn decode(buffer: &nokhwa::Buffer) -> Result<(usize, usize, Vec<u8>)> {
    if buffer.source_frame_format() == FrameFormat::MJPEG {
        let picture =
            image::load_from_memory_with_format(buffer.buffer(), image::ImageFormat::Jpeg)
                .context("a camera picture could not be read")?
                .into_rgb8();
        let (width, height) = (picture.width() as usize, picture.height() as usize);
        return Ok((width, height, picture.into_raw()));
    }
    let picture = buffer
        .decode_image::<RgbFormat>()
        .context("a camera picture could not be read")?;
    let (width, height) = (picture.width() as usize, picture.height() as usize);
    Ok((width, height, picture.into_raw()))
}

/// Opens the camera and reports moves until the camera is no longer wanted.
fn watch_camera(
    wanted: &watch::Receiver<bool>,
    updates: &mpsc::UnboundedSender<Update>,
    hands: &mut Option<HandTracker>,
) -> Result<()> {
    if hands.is_none() {
        let say = |message: &str| {
            let _ = updates.send(Update::Status(message.to_string()));
        };
        let folder = models::ensure(say)?;
        *hands = Some(HandTracker::load(&folder)?);
    }
    let hands = hands.as_mut().context("the hand models are not loaded")?;

    // A small picture is enough for a hand held in front of the screen, and it is cheap to decode.
    let wanted_format = CameraFormat::new(Resolution::new(640, 480), FrameFormat::MJPEG, 30);
    let mut camera = Camera::new(
        CameraIndex::Index(0),
        RequestedFormat::new::<RgbFormat>(RequestedFormatType::Closest(wanted_format)),
    )
    .context("no camera was found")?;
    camera.open_stream().context("the camera did not start")?;
    let _ = updates.send(Update::Status(String::new()));

    let started = Instant::now();
    let mut poses = Tracker::default();
    let mut last = Instant::now() - FRAME_EVERY;
    let mut shown: Option<&'static str> = None;
    while *wanted.borrow() && !updates.is_closed() {
        let buffer = camera.frame().context("the camera stopped")?;
        if last.elapsed() < FRAME_EVERY {
            continue;
        }
        last = Instant::now();
        let (width, height, rgb) = decode(&buffer)?;
        let frame = Frame {
            width,
            height,
            rgb: &rgb,
        };
        let hand = hands.track(&frame)?;
        let pose = hand.as_ref().map(classify);
        let label = Pose::label(pose);
        if shown != Some(label) {
            shown = Some(label);
            let _ = updates.send(Update::Seen(label));
        }
        let now = started.elapsed().as_millis() as u64;
        if let Some(event) = poses.update(pose, now) {
            let _ = updates.send(Update::Hand(event));
        }
    }
    // The camera is released here, when it goes out of scope.
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use nokhwa::Buffer;

    fn jpeg_of_red(width: u32, height: u32) -> Vec<u8> {
        let picture = image::RgbImage::from_pixel(width, height, image::Rgb([220, 20, 20]));
        let mut bytes = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut bytes)
            .encode_image(&picture)
            .unwrap();
        bytes
    }

    #[test]
    fn a_jpeg_camera_picture_is_decoded_without_the_nokhwa_decoder() {
        let bytes = jpeg_of_red(32, 24);
        let buffer = Buffer::new(Resolution::new(32, 24), &bytes, FrameFormat::MJPEG);
        let (width, height, rgb) = decode(&buffer).unwrap();
        assert_eq!((width, height), (32, 24));
        assert_eq!(rgb.len(), 32 * 24 * 3);
        assert!(rgb[0] > 180 && rgb[1] < 60 && rgb[2] < 60, "the picture must stay red");
    }

    #[test]
    fn a_broken_jpeg_is_an_error() {
        let buffer = Buffer::new(Resolution::new(32, 24), b"not a jpeg", FrameFormat::MJPEG);
        assert!(decode(&buffer).is_err());
    }
}
