//! Watches the camera for the two moves of the Xiaomi gesture and reports them.
//!
//! The camera is on only while it is needed: when files are chosen and could be grabbed, or when another PC is
//! near and could send one. The interface says so through `wanted`. When it turns false, the camera is released
//! and its light goes out.

use crate::hand::{classify, HandEvent, Tracker};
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
    while *wanted.borrow() && !updates.is_closed() {
        let buffer = camera.frame().context("the camera stopped")?;
        if last.elapsed() < FRAME_EVERY {
            continue;
        }
        last = Instant::now();
        let picture = buffer
            .decode_image::<RgbFormat>()
            .context("a camera picture could not be read")?;
        let frame = Frame {
            width: picture.width() as usize,
            height: picture.height() as usize,
            rgb: picture.as_raw(),
        };
        let pose = hands.track(&frame)?.map(|hand| classify(&hand));
        let now = started.elapsed().as_millis() as u64;
        if let Some(event) = poses.update(pose, now) {
            let _ = updates.send(Update::Hand(event));
        }
    }
    // The camera is released here, when it goes out of scope.
    Ok(())
}
