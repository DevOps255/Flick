//! Turns the 21 landmarks of a hand into the two moves Flick listens for: an open palm, and a closed fist.
//!
//! A PC with a camera sees the hand the way Xiaomi's gesture does. The user shows an open palm, then closes it,
//! as if taking the file out of the screen. The other PC waits with an open palm to take it.
//!
//! The landmark numbering is the one of MediaPipe Hands: 0 is the wrist, then four joints per finger, from the
//! thumb to the little finger. This file does no vision and holds no state beyond timing, so every rule is tested.

/// One hand: 21 points as `[x, y, z]`. The unit does not matter, only distances between points are compared.
pub type Landmarks = [[f32; 3]; 21];

const WRIST: usize = 0;
/// For each of the four long fingers: the knuckle at the base and the tip. The thumb is left out because
/// it bends sideways and tells nothing about an open or a closed hand.
const FINGERS: [(usize, usize); 4] = [(5, 8), (9, 12), (13, 16), (17, 20)];

/// A hand is open when its fingers reach this many times farther from the wrist than their knuckles, on average,
/// and none of them is bent. The average is used, not each finger, because a tilted hand shortens one or two.
const OPEN_MEAN_RATIO: f32 = 1.65;
const OPEN_MIN_RATIO: f32 = 1.35;
/// A hand is closed when its fingers reach no more than this, on average, and none of them sticks out.
const FIST_MEAN_RATIO: f32 = 1.4;
const FIST_MAX_RATIO: f32 = 1.8;

/// How long a pose must hold before it counts, so one noisy frame does nothing.
const OPEN_HOLD_MS: u64 = 200;
const FIST_HOLD_MS: u64 = 100;
/// The fist must follow an open palm within this time, otherwise it is just a fist.
const GRAB_WINDOW_MS: u64 = 2_500;
/// While the palm stays open, it is reported again this often, so a PC that waits keeps knowing it.
const OPEN_REPEAT_MS: u64 = 1_000;
/// No hand for this long forgets the pose being held.
const LOST_AFTER_MS: u64 = 400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pose {
    OpenPalm,
    Fist,
    Other,
}

fn distance(a: &[f32; 3], b: &[f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// How far a fingertip reaches compared with its knuckle, both measured from the wrist. It does not change
/// with the size of the hand or with its rotation.
fn reach(hand: &Landmarks, knuckle: usize, tip: usize) -> f32 {
    let base = distance(&hand[knuckle], &hand[WRIST]);
    if base <= f32::EPSILON {
        return 0.0;
    }
    distance(&hand[tip], &hand[WRIST]) / base
}

pub fn classify(hand: &Landmarks) -> Pose {
    let reaches = FINGERS.map(|(knuckle, tip)| reach(hand, knuckle, tip));
    let mean = reaches.iter().sum::<f32>() / reaches.len() as f32;
    let min = reaches.iter().copied().fold(f32::MAX, f32::min);
    let max = reaches.iter().copied().fold(f32::MIN, f32::max);
    if mean >= OPEN_MEAN_RATIO && min >= OPEN_MIN_RATIO {
        Pose::OpenPalm
    } else if mean <= FIST_MEAN_RATIO && max <= FIST_MAX_RATIO {
        Pose::Fist
    } else {
        Pose::Other
    }
}

impl Pose {
    /// What the screen says the camera sees.
    pub fn label(pose: Option<Pose>) -> &'static str {
        match pose {
            None => "No hand seen",
            Some(Pose::OpenPalm) => "Open palm",
            Some(Pose::Fist) => "Closed fist",
            Some(Pose::Other) => "Hand seen, not open or closed",
        }
    }
}

/// What the camera understood.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandEvent {
    /// The palm is open and steady. Repeated while it stays open.
    PalmOpen,
    /// The palm was open, and the hand just closed: the file is taken.
    FistClosed,
}

/// Follows the pose over time and says when a move is complete.
#[derive(Default)]
pub struct Tracker {
    held: Option<(Pose, u64)>,
    last_seen_ms: u64,
    open_reported_ms: Option<u64>,
    open_since_ms: Option<u64>,
    fist_reported: bool,
}

impl Tracker {
    /// Feeds one camera frame. `pose` is `None` when no hand was found. Returns an event when a move completes.
    pub fn update(&mut self, pose: Option<Pose>, now_ms: u64) -> Option<HandEvent> {
        let Some(pose) = pose else {
            if now_ms.saturating_sub(self.last_seen_ms) >= LOST_AFTER_MS {
                self.held = None;
                self.fist_reported = false;
            }
            return None;
        };
        self.last_seen_ms = now_ms;

        let since = match self.held {
            Some((held, since)) if held == pose => since,
            _ => {
                self.held = Some((pose, now_ms));
                self.fist_reported = false;
                now_ms
            }
        };
        let held_for = now_ms - since;

        match pose {
            Pose::OpenPalm if held_for >= OPEN_HOLD_MS => {
                self.open_since_ms = Some(now_ms);
                let due = self
                    .open_reported_ms
                    .is_none_or(|at| now_ms - at >= OPEN_REPEAT_MS);
                if due {
                    self.open_reported_ms = Some(now_ms);
                    return Some(HandEvent::PalmOpen);
                }
                None
            }
            Pose::Fist if held_for >= FIST_HOLD_MS && !self.fist_reported => {
                let after_open = self
                    .open_since_ms
                    .is_some_and(|at| now_ms.saturating_sub(at) <= GRAB_WINDOW_MS);
                if after_open {
                    self.fist_reported = true;
                    self.open_since_ms = None;
                    self.open_reported_ms = None;
                    return Some(HandEvent::FistClosed);
                }
                None
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A hand pointing up, wrist at the bottom, with every long finger at the given reach.
    fn hand_with_reach(reach: f32) -> Landmarks {
        let mut hand = [[0.0; 3]; 21];
        hand[WRIST] = [0.0, 0.0, 0.0];
        for (i, (knuckle, tip)) in FINGERS.iter().enumerate() {
            let x = i as f32 * 0.2 - 0.3;
            hand[*knuckle] = [x, -1.0, 0.0];
            // The tip lies straight above the knuckle, at the distance that gives the wanted reach.
            let knuckle_distance = (x * x + 1.0_f32).sqrt();
            hand[*tip] = [x, -(reach * knuckle_distance).max(0.1), 0.0];
        }
        hand
    }

    #[test]
    fn stretched_fingers_make_an_open_palm() {
        assert_eq!(classify(&hand_with_reach(2.0)), Pose::OpenPalm);
    }

    #[test]
    fn curled_fingers_make_a_fist() {
        assert_eq!(classify(&hand_with_reach(1.1)), Pose::Fist);
    }

    #[test]
    fn half_closed_is_neither() {
        assert_eq!(classify(&hand_with_reach(1.5)), Pose::Other);
    }

    #[test]
    fn one_stretched_finger_is_not_an_open_palm() {
        let mut hand = hand_with_reach(1.1);
        hand[8] = [-0.3, -3.0, 0.0];
        assert_eq!(classify(&hand), Pose::Other);
    }

    #[test]
    fn a_tilted_open_hand_with_one_short_finger_is_still_open() {
        let mut hand = hand_with_reach(2.0);
        // The little finger is foreshortened.
        hand[20] = [0.1, -1.0 - 0.45, 0.0];
        assert_eq!(classify(&hand), Pose::OpenPalm);
    }

    #[test]
    fn a_loose_fist_with_one_finger_half_out_is_still_a_fist() {
        let mut hand = hand_with_reach(1.1);
        hand[8] = [-0.3, -1.5, 0.0];
        assert_eq!(classify(&hand), Pose::Fist);
    }

    #[test]
    fn the_hand_may_be_rotated() {
        let upright = hand_with_reach(2.0);
        let turned: Landmarks = upright.map(|[x, y, z]| [y, -x, z]);
        assert_eq!(classify(&turned), Pose::OpenPalm);
    }

    #[test]
    fn the_size_of_the_hand_does_not_matter() {
        let big: Landmarks = hand_with_reach(1.1).map(|[x, y, z]| [x * 40.0, y * 40.0, z * 40.0]);
        assert_eq!(classify(&big), Pose::Fist);
    }

    fn feed(tracker: &mut Tracker, pose: Pose, from_ms: u64, to_ms: u64) -> Vec<HandEvent> {
        (from_ms..=to_ms)
            .step_by(50)
            .filter_map(|ms| tracker.update(Some(pose), ms))
            .collect()
    }

    #[test]
    fn an_open_palm_then_a_fist_is_a_grab() {
        let mut tracker = Tracker::default();
        assert_eq!(
            feed(&mut tracker, Pose::OpenPalm, 0, 400),
            vec![HandEvent::PalmOpen]
        );
        assert_eq!(
            feed(&mut tracker, Pose::Fist, 450, 750),
            vec![HandEvent::FistClosed]
        );
    }

    #[test]
    fn a_fist_alone_does_nothing() {
        let mut tracker = Tracker::default();
        assert!(feed(&mut tracker, Pose::Fist, 0, 2_000).is_empty());
    }

    #[test]
    fn a_fist_long_after_the_palm_does_nothing() {
        let mut tracker = Tracker::default();
        feed(&mut tracker, Pose::OpenPalm, 0, 400);
        assert!(feed(&mut tracker, Pose::Fist, 3_000, 3_500).is_empty());
    }

    #[test]
    fn a_short_flicker_of_open_palm_does_nothing() {
        let mut tracker = Tracker::default();
        assert!(feed(&mut tracker, Pose::OpenPalm, 0, 150).is_empty());
    }

    #[test]
    fn a_fist_is_reported_once() {
        let mut tracker = Tracker::default();
        feed(&mut tracker, Pose::OpenPalm, 0, 400);
        let events = feed(&mut tracker, Pose::Fist, 450, 2_000);
        assert_eq!(events, vec![HandEvent::FistClosed]);
    }

    #[test]
    fn a_steady_open_palm_is_reported_again_every_second() {
        let mut tracker = Tracker::default();
        let events = feed(&mut tracker, Pose::OpenPalm, 0, 2_600);
        assert_eq!(events.len(), 3);
    }

    #[test]
    fn losing_the_hand_for_a_moment_keeps_the_open_palm() {
        let mut tracker = Tracker::default();
        feed(&mut tracker, Pose::OpenPalm, 0, 400);
        assert_eq!(tracker.update(None, 450), None);
        assert_eq!(
            feed(&mut tracker, Pose::Fist, 500, 800),
            vec![HandEvent::FistClosed]
        );
    }
}
