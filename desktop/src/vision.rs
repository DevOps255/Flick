//! Finds a hand in a camera picture and returns its 21 landmarks.
//!
//! The two models are Google's MediaPipe hand models, converted to ONNX and run with ONNX Runtime:
//! a palm detector that looks at the whole picture, and a landmark model that looks at one hand cropped from it.
//! This file is the glue the models need: the anchors of the detector, the decoding of its boxes, the rotated
//! crop that makes the hand upright, and the way back from the crop to the picture. The geometry follows the
//! calculators of MediaPipe, so the numbers (2.6 for the palm box, 2.0 for the landmark box) are theirs.
//!
//! Once a hand is found, the next frame is cropped around the previous landmarks, and the palm detector only
//! runs again when the hand is lost.

use crate::hand::Landmarks;
use anyhow::{bail, Context, Result};
use ort::environment::Environment;
use ort::session::Session;
use ort::value::Tensor;
use std::f32::consts::PI;
use std::path::Path;

/// A camera picture: `rgb` holds `width * height` pixels of three bytes each.
pub struct Frame<'a> {
    pub width: usize,
    pub height: usize,
    pub rgb: &'a [u8],
}

/// Palm detector scores below this are not hands.
const PALM_MIN_SCORE: f32 = 0.5;
/// Two palm boxes that overlap more than this are the same hand.
const NMS_IOU: f32 = 0.3;
/// Landmark model presence below this means the hand is gone.
const HAND_MIN_PRESENCE: f32 = 0.5;
/// The palm box is grown to this many times its long side to cover the whole hand.
const PALM_BOX_SCALE: f32 = 2.6;
/// The palm box is moved up by this fraction of its height, toward the fingers.
const PALM_BOX_SHIFT_Y: f32 = -0.5;
/// The same two numbers for the box drawn around previous landmarks.
const LANDMARK_BOX_SCALE: f32 = 2.0;
const LANDMARK_BOX_SHIFT_Y: f32 = -0.1;
const PALM_KEYPOINTS: usize = 7;
const PALM_VALUES_PER_BOX: usize = 4 + PALM_KEYPOINTS * 2;

/// ONNX Runtime errors cannot cross threads, so they are turned into text before they become `anyhow` errors.
fn ort_error(error: impl std::fmt::Display) -> anyhow::Error {
    anyhow::anyhow!("{error}")
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Anchor {
    x: f32,
    y: f32,
}

/// The anchors of the SSD palm detector. Each is a point in the picture, from 0 to 1, that the network predicts
/// a box relative to. Their number depends on the strides of the model, which is how the model is recognised.
fn anchors(input: usize, strides: &[usize]) -> Vec<Anchor> {
    let mut out = Vec::new();
    let mut layer = 0;
    while layer < strides.len() {
        let mut last_same = layer;
        let mut repeats = 0;
        while last_same < strides.len() && strides[last_same] == strides[layer] {
            // Two anchors per cell and per layer: one of the layer's scale, one of the next scale.
            repeats += 2;
            last_same += 1;
        }
        let cells = input.div_ceil(strides[layer]);
        for y in 0..cells {
            for x in 0..cells {
                for _ in 0..repeats {
                    out.push(Anchor {
                        x: (x as f32 + 0.5) / cells as f32,
                        y: (y as f32 + 0.5) / cells as f32,
                    });
                }
            }
        }
        layer = last_same;
    }
    out
}

/// The two layouts of the palm detector: the 192 pixel one (2016 anchors) and the older 256 pixel one (2944).
fn anchors_for(input: usize, count: usize) -> Option<Vec<Anchor>> {
    [&[8usize, 16, 16, 16][..], &[8, 16, 32, 32, 32][..]]
        .into_iter()
        .map(|strides| anchors(input, strides))
        .find(|found| found.len() == count)
}

#[derive(Clone, Debug)]
struct Detection {
    score: f32,
    /// Box and keypoints, from 0 to 1 in the square the detector looked at.
    cx: f32,
    cy: f32,
    w: f32,
    h: f32,
    keypoints: [(f32, f32); PALM_KEYPOINTS],
}

fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x.clamp(-100.0, 100.0)).exp())
}

/// Turns what the detector printed into boxes. Each anchor has 18 numbers: the box (centre, size) and seven
/// keypoints, all in pixels of the detector's input and relative to the anchor.
fn decode(
    boxes: &[f32],
    scores: &[f32],
    anchors: &[Anchor],
    input: usize,
    min_score: f32,
) -> Vec<Detection> {
    let scale = input as f32;
    let mut found = Vec::new();
    for (i, anchor) in anchors.iter().enumerate() {
        let score = sigmoid(scores[i]);
        if score < min_score {
            continue;
        }
        let raw = &boxes[i * PALM_VALUES_PER_BOX..(i + 1) * PALM_VALUES_PER_BOX];
        let mut keypoints = [(0.0, 0.0); PALM_KEYPOINTS];
        for (k, point) in keypoints.iter_mut().enumerate() {
            *point = (
                raw[4 + 2 * k] / scale + anchor.x,
                raw[5 + 2 * k] / scale + anchor.y,
            );
        }
        found.push(Detection {
            score,
            cx: raw[0] / scale + anchor.x,
            cy: raw[1] / scale + anchor.y,
            w: raw[2] / scale,
            h: raw[3] / scale,
            keypoints,
        });
    }
    found
}

fn iou(a: &Detection, b: &Detection) -> f32 {
    let overlap = |ac: f32, aw: f32, bc: f32, bw: f32| {
        ((ac + aw / 2.0).min(bc + bw / 2.0) - (ac - aw / 2.0).max(bc - bw / 2.0)).max(0.0)
    };
    let inter = overlap(a.cx, a.w, b.cx, b.w) * overlap(a.cy, a.h, b.cy, b.h);
    let union = a.w * a.h + b.w * b.h - inter;
    if union <= 0.0 {
        0.0
    } else {
        inter / union
    }
}

/// Keeps the best box of each group of overlapping ones.
fn non_max_suppression(mut found: Vec<Detection>, threshold: f32) -> Vec<Detection> {
    found.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut kept: Vec<Detection> = Vec::new();
    for candidate in found {
        if kept.iter().all(|k| iou(k, &candidate) < threshold) {
            kept.push(candidate);
        }
    }
    kept
}

/// A square window on the picture, in pixels. `rotation` turns it so that the hand inside stands upright.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Window {
    cx: f32,
    cy: f32,
    size: f32,
    rotation: f32,
}

impl Window {
    /// Where a point of the window lands in the picture. `u` and `v` go from 0 to 1 across the window.
    fn to_picture(&self, u: f32, v: f32) -> (f32, f32) {
        let (px, py) = ((u - 0.5) * self.size, (v - 0.5) * self.size);
        let (sin, cos) = self.rotation.sin_cos();
        (self.cx + cos * px - sin * py, self.cy + sin * px + cos * py)
    }
}

/// The angle that makes the line from `from` to `to` point up, as MediaPipe measures it.
fn upright_rotation(from: (f32, f32), to: (f32, f32)) -> f32 {
    let angle = PI / 2.0 - (-(to.1 - from.1)).atan2(to.0 - from.0);
    // Brought back into the range from minus pi to pi.
    angle - 2.0 * PI * ((angle + PI) / (2.0 * PI)).floor()
}

/// The window around a palm the detector found.
fn window_from_detection(found: &Detection, search: &Window) -> Window {
    let at = |(x, y): (f32, f32)| search.to_picture(x, y);
    let rotation = upright_rotation(at(found.keypoints[0]), at(found.keypoints[2]));
    let (cx, cy) = at((found.cx, found.cy));
    let (w, h) = (found.w * search.size, found.h * search.size);
    let (sin, cos) = rotation.sin_cos();
    // Shifted along the hand, toward the fingers: straight up in the window's own frame.
    let shift = PALM_BOX_SHIFT_Y * h;
    Window {
        cx: cx - sin * shift,
        cy: cy + cos * shift,
        size: w.max(h) * PALM_BOX_SCALE,
        rotation,
    }
}

/// The window around a hand already found, for the next frame.
fn window_from_landmarks(hand: &Landmarks) -> Window {
    let rotation = upright_rotation((hand[0][0], hand[0][1]), (hand[9][0], hand[9][1]));
    let count = hand.len() as f32;
    let (mx, my) = hand
        .iter()
        .fold((0.0, 0.0), |(x, y), p| (x + p[0] / count, y + p[1] / count));
    let (sin, cos) = rotation.sin_cos();
    // The box that holds every landmark, measured in the frame of the hand.
    let (mut lo_u, mut hi_u, mut lo_v, mut hi_v) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
    for p in hand {
        let (dx, dy) = (p[0] - mx, p[1] - my);
        let (u, v) = (cos * dx + sin * dy, -sin * dx + cos * dy);
        lo_u = lo_u.min(u);
        hi_u = hi_u.max(u);
        lo_v = lo_v.min(v);
        hi_v = hi_v.max(v);
    }
    let (w, h) = (hi_u - lo_u, hi_v - lo_v);
    let (mid_u, mid_v) = ((lo_u + hi_u) / 2.0, (lo_v + hi_v) / 2.0);
    let shift = LANDMARK_BOX_SHIFT_Y * h;
    Window {
        cx: mx + cos * mid_u - sin * (mid_v + shift),
        cy: my + sin * mid_u + cos * (mid_v + shift),
        size: w.max(h) * LANDMARK_BOX_SCALE,
        rotation,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Layout {
    /// Batch, height, width, colour.
    Nhwc,
    /// Batch, colour, height, width.
    Nchw,
}

/// Samples the window into a square tensor of `side` pixels, scaled to the range from 0 to 1.
/// Parts of the window outside the picture are black.
fn crop(frame: &Frame, window: &Window, side: usize, layout: Layout) -> Vec<f32> {
    let mut out = vec![0.0f32; side * side * 3];
    let sample = |x: f32, y: f32, channel: usize| -> f32 {
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let at = |px: f32, py: f32| -> f32 {
            if px < 0.0 || py < 0.0 || px >= frame.width as f32 || py >= frame.height as f32 {
                return 0.0;
            }
            f32::from(frame.rgb[(py as usize * frame.width + px as usize) * 3 + channel])
        };
        let top = at(x0, y0) * (1.0 - fx) + at(x0 + 1.0, y0) * fx;
        let bottom = at(x0, y0 + 1.0) * (1.0 - fx) + at(x0 + 1.0, y0 + 1.0) * fx;
        (top * (1.0 - fy) + bottom * fy) / 255.0
    };
    for row in 0..side {
        for col in 0..side {
            // Pixel centres sit half a pixel in, so the picture is not shifted.
            let (x, y) = window.to_picture(
                (col as f32 + 0.5) / side as f32,
                (row as f32 + 0.5) / side as f32,
            );
            for channel in 0..3 {
                let value = sample(x - 0.5, y - 0.5, channel);
                let index = match layout {
                    Layout::Nhwc => (row * side + col) * 3 + channel,
                    Layout::Nchw => (channel * side + row) * side + col,
                };
                out[index] = value;
            }
        }
    }
    out
}

fn input_geometry(session: &Session, what: &str) -> Result<(Layout, usize)> {
    let input = session
        .inputs()
        .first()
        .with_context(|| format!("the {what} model has no input"))?;
    let shape = input
        .dtype()
        .tensor_shape()
        .with_context(|| format!("the {what} model input is not a tensor"))?;
    let dims: Vec<i64> = shape.iter().copied().collect();
    match dims.as_slice() {
        [1, 3, h, w] if h == w && *h > 0 => Ok((Layout::Nchw, *h as usize)),
        [1, h, w, 3] if h == w && *h > 0 => Ok((Layout::Nhwc, *h as usize)),
        other => bail!("the {what} model wants an input of shape {other:?}, which Flick does not know"),
    }
}

fn tensor_for(side: usize, layout: Layout, data: Vec<f32>) -> Result<Tensor<f32>> {
    let shape = match layout {
        Layout::Nhwc => [1, side, side, 3],
        Layout::Nchw => [1, 3, side, side],
    };
    Tensor::from_array((shape, data)).map_err(ort_error)
}

/// Finds one hand at a time and follows it from frame to frame.
pub struct HandTracker {
    /// Kept alive as long as the sessions that were made in it.
    _environment: Environment,
    palm: Session,
    palm_layout: Layout,
    palm_side: usize,
    anchors: Vec<Anchor>,
    landmark: Session,
    landmark_layout: Layout,
    landmark_side: usize,
    following: Option<Window>,
}

impl HandTracker {
    /// Loads the palm detector and the landmark model from `folder`.
    pub fn load(folder: &Path) -> Result<Self> {
        let environment = ort::init().with_name("flick").build().map_err(ort_error)?;
        let open = |name: &str| -> Result<Session> {
            let builder = Session::builder(&environment).map_err(ort_error)?;
            let mut builder = builder.with_intra_threads(2).map_err(ort_error)?;
            builder
                .commit_from_file(folder.join(name))
                .map_err(ort_error)
                .with_context(|| format!("cannot load {name}"))
        };
        let palm = open(crate::models::PALM)?;
        let landmark = open(crate::models::LANDMARKS)?;
        let (palm_layout, palm_side) = input_geometry(&palm, "palm detector")?;
        let (landmark_layout, landmark_side) = input_geometry(&landmark, "landmark")?;

        // The number of anchors tells which palm detector this is.
        let count = palm
            .outputs()
            .iter()
            .filter_map(|o| o.dtype().tensor_shape())
            .filter_map(|s| s.iter().copied().nth(1))
            .find(|n| *n > 0)
            .context("the palm detector does not say how many boxes it predicts")?
            as usize;
        let anchors = anchors_for(palm_side, count)
            .with_context(|| format!("no anchors for a palm detector of {palm_side} pixels and {count} boxes"))?;

        Ok(Self {
            _environment: environment,
            palm,
            palm_layout,
            palm_side,
            anchors,
            landmark,
            landmark_layout,
            landmark_side,
            following: None,
        })
    }

    /// Returns the landmarks of the hand in the picture, in pixels, or `None` when there is no hand.
    pub fn track(&mut self, frame: &Frame) -> Result<Option<Landmarks>> {
        let window = match self.following.take() {
            Some(window) => window,
            None => match self.detect(frame)? {
                Some(window) => window,
                None => return Ok(None),
            },
        };
        let Some(hand) = self.read_landmarks(frame, &window)? else {
            return Ok(None);
        };
        self.following = Some(window_from_landmarks(&hand));
        Ok(Some(hand))
    }

    /// Looks for a palm in the whole picture. The picture is put in a square, with black bands, as the detector expects.
    fn detect(&mut self, frame: &Frame) -> Result<Option<Window>> {
        let side = frame.width.max(frame.height) as f32;
        let search = Window {
            cx: frame.width as f32 / 2.0,
            cy: frame.height as f32 / 2.0,
            size: side,
            rotation: 0.0,
        };
        let input = tensor_for(
            self.palm_side,
            self.palm_layout,
            crop(frame, &search, self.palm_side, self.palm_layout),
        )?;
        let name = self.palm.inputs()[0].name().to_string();
        let outputs = self
            .palm
            .run(ort::inputs![name.as_str() => input])
            .map_err(ort_error)?;

        let count = self.anchors.len();
        let (mut boxes, mut scores) = (None, None);
        for index in 0..outputs.len() {
            let Ok((_, data)) = outputs[index].try_extract_tensor::<f32>() else {
                continue;
            };
            if data.len() == count * PALM_VALUES_PER_BOX {
                boxes = Some(data);
            } else if data.len() == count {
                scores = Some(data);
            }
        }
        let (Some(boxes), Some(scores)) = (boxes, scores) else {
            bail!("the palm detector gave outputs that Flick does not know");
        };
        let found = non_max_suppression(
            decode(boxes, scores, &self.anchors, self.palm_side, PALM_MIN_SCORE),
            NMS_IOU,
        );
        Ok(found
            .first()
            .map(|best| window_from_detection(best, &search)))
    }

    /// Runs the landmark model on the window. `None` when the model says there is no hand in it.
    fn read_landmarks(&mut self, frame: &Frame, window: &Window) -> Result<Option<Landmarks>> {
        let input = tensor_for(
            self.landmark_side,
            self.landmark_layout,
            crop(frame, window, self.landmark_side, self.landmark_layout),
        )?;
        let name = self.landmark.inputs()[0].name().to_string();
        let outputs = self
            .landmark
            .run(ort::inputs![name.as_str() => input])
            .map_err(ort_error)?;

        let (mut points, mut presence) = (None, None);
        for index in 0..outputs.len() {
            let Ok((_, data)) = outputs[index].try_extract_tensor::<f32>() else {
                continue;
            };
            // The first output of 63 numbers is the picture landmarks, the one of 63 after it is in metres.
            if data.len() == 63 && points.is_none() {
                points = Some(data.to_vec());
            } else if data.len() == 1 && presence.is_none() {
                presence = Some(data[0]);
            }
        }
        let (Some(points), Some(presence)) = (points, presence) else {
            bail!("the landmark model gave outputs that Flick does not know");
        };
        // The presence is a probability, or a raw score on some conversions.
        let presence = if (0.0..=1.0).contains(&presence) {
            presence
        } else {
            sigmoid(presence)
        };
        if std::env::var_os("FLICK_DEBUG_HAND").is_some() {
            eprintln!("hand presence {presence:.2}");
        }
        if presence < HAND_MIN_PRESENCE {
            return Ok(None);
        }
        let side = self.landmark_side as f32;
        // The model prints pixels of its input, from 0 to 224. Some conversions print from 0 to 1 instead,
        // which is recognised by the numbers never going past 2.
        let largest = (0..21)
            .flat_map(|i| [points[i * 3].abs(), points[i * 3 + 1].abs()])
            .fold(0.0f32, f32::max);
        let to_pixels = if largest <= 2.0 { side } else { 1.0 };
        let mut hand = [[0.0f32; 3]; 21];
        for (i, point) in hand.iter_mut().enumerate() {
            let (x, y) = window.to_picture(
                points[i * 3] * to_pixels / side,
                points[i * 3 + 1] * to_pixels / side,
            );
            *point = [x, y, points[i * 3 + 2] * to_pixels / side * window.size];
        }
        Ok(Some(hand))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_192_detector_has_2016_anchors_and_the_256_one_has_2944() {
        assert_eq!(anchors_for(192, 2016).map(|a| a.len()), Some(2016));
        assert_eq!(anchors_for(256, 2944).map(|a| a.len()), Some(2944));
        assert!(anchors_for(192, 1234).is_none());
    }

    #[test]
    fn anchors_sit_inside_the_picture() {
        for anchor in anchors(192, &[8, 16, 16, 16]) {
            assert!((0.0..=1.0).contains(&anchor.x) && (0.0..=1.0).contains(&anchor.y));
        }
    }

    #[test]
    fn a_confident_anchor_gives_a_box_around_it() {
        let all = anchors(192, &[8, 16, 16, 16]);
        let mut boxes = vec![0.0f32; all.len() * PALM_VALUES_PER_BOX];
        let mut scores = vec![-10.0f32; all.len()];
        // The box is 38.4 pixels wide and high, which is a fifth of the input.
        let i = 700;
        boxes[i * PALM_VALUES_PER_BOX + 2] = 38.4;
        boxes[i * PALM_VALUES_PER_BOX + 3] = 38.4;
        scores[i] = 5.0;
        let found = decode(&boxes, &scores, &all, 192, 0.5);
        assert_eq!(found.len(), 1);
        assert!((found[0].cx - all[i].x).abs() < 1e-6);
        assert!((found[0].w - 0.2).abs() < 1e-6);
    }

    #[test]
    fn a_weak_anchor_gives_nothing() {
        let all = anchors(192, &[8, 16, 16, 16]);
        let boxes = vec![0.0f32; all.len() * PALM_VALUES_PER_BOX];
        let scores = vec![-3.0f32; all.len()];
        assert!(decode(&boxes, &scores, &all, 192, 0.5).is_empty());
    }

    fn detection(cx: f32, score: f32) -> Detection {
        Detection {
            score,
            cx,
            cy: 0.5,
            w: 0.2,
            h: 0.2,
            keypoints: [(0.0, 0.0); PALM_KEYPOINTS],
        }
    }

    #[test]
    fn overlapping_boxes_keep_the_best() {
        let kept = non_max_suppression(
            vec![detection(0.5, 0.6), detection(0.52, 0.9), detection(0.9, 0.7)],
            NMS_IOU,
        );
        assert_eq!(kept.len(), 2);
        assert!((kept[0].score - 0.9).abs() < 1e-6);
    }

    #[test]
    fn a_hand_pointing_up_needs_no_rotation() {
        let r = upright_rotation((100.0, 200.0), (100.0, 100.0));
        assert!(r.abs() < 1e-5);
    }

    #[test]
    fn a_hand_pointing_right_is_turned_a_quarter() {
        let r = upright_rotation((100.0, 100.0), (200.0, 100.0));
        assert!((r - PI / 2.0).abs() < 1e-5);
    }

    #[test]
    fn the_middle_of_a_window_is_its_centre() {
        let window = Window {
            cx: 320.0,
            cy: 240.0,
            size: 200.0,
            rotation: 0.7,
        };
        let (x, y) = window.to_picture(0.5, 0.5);
        assert!((x - 320.0).abs() < 1e-3 && (y - 240.0).abs() < 1e-3);
    }

    #[test]
    fn up_in_a_turned_window_points_along_the_hand() {
        // A window turned a quarter: its top points to the right of the picture.
        let window = Window {
            cx: 100.0,
            cy: 100.0,
            size: 100.0,
            rotation: PI / 2.0,
        };
        let (x, y) = window.to_picture(0.5, 0.0);
        assert!((x - 150.0).abs() < 1e-3 && (y - 100.0).abs() < 1e-3);
    }

    #[test]
    fn a_palm_box_moves_toward_the_fingers() {
        let search = Window {
            cx: 320.0,
            cy: 240.0,
            size: 640.0,
            rotation: 0.0,
        };
        let mut palm = detection(0.5, 0.9);
        palm.keypoints[0] = (0.5, 0.6);
        palm.keypoints[2] = (0.5, 0.4);
        let window = window_from_detection(&palm, &search);
        assert!(window.rotation.abs() < 1e-5);
        assert!(window.cy < 240.0, "the window did not move up");
        assert!((window.size - 0.2 * 640.0 * PALM_BOX_SCALE).abs() < 1e-2);
    }

    /// A frame where each pixel's red value is its column, so a crop shows where it was taken from.
    fn ramp(width: usize, height: usize) -> Vec<u8> {
        let mut rgb = vec![0u8; width * height * 3];
        for y in 0..height {
            for x in 0..width {
                rgb[(y * width + x) * 3] = (x * 255 / (width - 1)) as u8;
            }
        }
        rgb
    }

    #[test]
    fn an_upright_crop_shows_the_picture_unturned() {
        let rgb = ramp(100, 100);
        let frame = Frame {
            width: 100,
            height: 100,
            rgb: &rgb,
        };
        let window = Window {
            cx: 50.0,
            cy: 50.0,
            size: 100.0,
            rotation: 0.0,
        };
        let out = crop(&frame, &window, 10, Layout::Nhwc);
        let red = |row: usize, col: usize| out[(row * 10 + col) * 3];
        assert!(red(5, 1) < red(5, 8), "red must grow toward the right");
        assert!((red(0, 4) - red(9, 4)).abs() < 0.02, "red must not change down a column");
    }

    #[test]
    fn a_quarter_turn_puts_the_ramp_on_its_side() {
        let rgb = ramp(100, 100);
        let frame = Frame {
            width: 100,
            height: 100,
            rgb: &rgb,
        };
        let window = Window {
            cx: 50.0,
            cy: 50.0,
            size: 100.0,
            rotation: PI / 2.0,
        };
        let out = crop(&frame, &window, 10, Layout::Nhwc);
        let red = |row: usize, col: usize| out[(row * 10 + col) * 3];
        // The top of the window now looks to the right of the picture, where red is high.
        assert!(red(0, 5) > red(9, 5), "the top row must be redder than the bottom row");
        assert!((red(4, 0) - red(4, 9)).abs() < 0.05, "red must not change along a row");
    }

    #[test]
    fn both_layouts_hold_the_same_numbers() {
        let rgb = ramp(40, 40);
        let frame = Frame {
            width: 40,
            height: 40,
            rgb: &rgb,
        };
        let window = Window {
            cx: 20.0,
            cy: 20.0,
            size: 40.0,
            rotation: 0.3,
        };
        let side = 8;
        let a = crop(&frame, &window, side, Layout::Nhwc);
        let b = crop(&frame, &window, side, Layout::Nchw);
        for row in 0..side {
            for col in 0..side {
                for channel in 0..3 {
                    assert_eq!(
                        a[(row * side + col) * 3 + channel],
                        b[(channel * side + row) * side + col]
                    );
                }
            }
        }
    }

    #[test]
    fn the_window_for_the_next_frame_surrounds_the_hand() {
        // A hand pointing up, from the wrist at (100, 300) to the middle knuckle at (100, 200).
        let mut hand = [[100.0, 250.0, 0.0]; 21];
        hand[0] = [100.0, 300.0, 0.0];
        hand[9] = [100.0, 200.0, 0.0];
        hand[4] = [60.0, 240.0, 0.0];
        hand[20] = [140.0, 240.0, 0.0];
        let window = window_from_landmarks(&hand);
        assert!(window.rotation.abs() < 1e-5);
        assert!((window.cx - 100.0).abs() < 1.0);
        assert!(window.size >= 100.0 * LANDMARK_BOX_SCALE - 1e-3);
    }
}
