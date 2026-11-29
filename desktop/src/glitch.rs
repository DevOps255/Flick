//! The boost effect of Asphalt, burst B, played on the Save name button of the profile.
//!
//! Every number comes from the frames of the original video, 1920 by 1080 pixels at 30 images a second. The frames
//! are written in the pixels of the part of the video that holds the piece (`REF`), and are turned into fractions of
//! the size of the button when they are sent to the interface. This file is data and arithmetic only, so each frame
//! can be checked. The drawing is done by the interface, and the timing by [`steps`].

/// The part of the video that holds the piece.
const REF_X: f32 = 1040.0;
const REF_Y: f32 = 445.0;
const REF_W: f32 = 250.0;
const REF_H: f32 = 292.0;
/// Where the picture splits into a left and a right half.
const POP_X: f32 = 1085.0;

/// One image of the video lasts this many seconds.
pub const TICK_SECONDS: f32 = 1.0 / 30.0;

/// What a bar is made of. The numbers are the ones of the interface: 0 cyan, 1 white with a gradient, 2 pale white,
/// 3 a cyan bar that fades at both ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Cyan = 0,
    White = 1,
    Pale = 2,
    Ghost = 3,
}

#[derive(Clone, Copy, Debug)]
struct Bar {
    kind: Kind,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    alpha: f32,
}

const fn bar(kind: Kind, x: f32, y: f32, w: f32, h: f32, alpha: f32) -> Bar {
    Bar { kind, x, y, w, h, alpha }
}

/// The button zoomed by `scale` around its middle and moved by (`dx`, `dy`), in pixels of the video.
#[derive(Clone, Copy, Debug)]
struct Move {
    scale: f32,
    dx: f32,
    dy: f32,
    alpha: f32,
}

const fn mv(scale: f32, dx: f32, dy: f32, alpha: f32) -> Move {
    Move { scale, dx, dy, alpha }
}

/// The look of the hologram: the strength of the halo and of the neon edge, the tint from 0 to 1, the halo size.
#[derive(Clone, Copy, Debug)]
struct Ghost {
    ticks: u32,
    halo: f32,
    neon: f32,
    tint: f32,
    size: f32,
}

const GHOSTS: [Ghost; 6] = [
    Ghost { ticks: 1, halo: 0.26, neon: 1.0, tint: 0.0, size: 0.8 },
    Ghost { ticks: 3, halo: 0.56, neon: 1.0, tint: 0.0, size: 0.9 },
    Ghost { ticks: 1, halo: 0.84, neon: 0.8, tint: 0.0, size: 1.0 },
    Ghost { ticks: 1, halo: 1.0, neon: 0.4, tint: 0.1, size: 1.08 },
    Ghost { ticks: 1, halo: 0.98, neon: 0.25, tint: 0.5, size: 1.1 },
    Ghost { ticks: 2, halo: 0.91, neon: 0.12, tint: 1.0, size: 1.1 },
];

/// One stage of the effect, lasting `ticks` images of the video.
#[derive(Clone, Debug)]
pub struct Step {
    pub ticks: u32,
    shown: Shown,
    back: Vec<Bar>,
    front: Vec<Bar>,
    ghost: Option<usize>,
}

#[derive(Clone, Copy, Debug)]
enum Shown {
    /// The button as one piece, zoomed and moved.
    Whole(Move),
    /// The button cut in two at the split: the left half and the right half move apart.
    Split(Move, Move),
}

const IDENTITY: Move = mv(1.0, 0.0, 0.0, 1.0);

fn step(ticks: u32, shown: Shown, back: Vec<Bar>, front: Vec<Bar>) -> Step {
    Step { ticks, shown, back, front, ghost: None }
}

fn cyan(x: f32, y: f32, w: f32, h: f32, alpha: f32) -> Bar {
    bar(Kind::Cyan, x, y, w, h, alpha)
}

fn pale(x: f32, y: f32, w: f32, h: f32, alpha: f32) -> Bar {
    bar(Kind::Pale, x, y, w, h, alpha)
}

/// The whole effect, in order: the start, burst B, the hologram, and the last image.
pub fn steps() -> Vec<Step> {
    let mut all = vec![
        // The start: the real image, then a translucent bar.
        step(1, Shown::Whole(IDENTITY), vec![], vec![]),
        step(1, Shown::Whole(IDENTITY), vec![], vec![bar(Kind::Ghost, 1100.0, 528.0, 180.0, 51.0, 0.38)]),
        // Three large bars, the piece shrinking and shaking.
        step(
            1,
            Shown::Whole(mv(1.0, 0.0, 0.0, 0.55)),
            vec![],
            vec![
                cyan(1006.0, 456.0, 353.0, 46.0, 1.0),
                cyan(936.0, 558.0, 498.0, 98.0, 0.92),
                cyan(942.0, 622.0, 284.0, 98.0, 0.92),
            ],
        ),
        step(1, Shown::Whole(mv(1.0, 5.0, -20.0, 1.0)), vec![], vec![cyan(1010.0, 618.0, 350.0, 46.0, 0.9)]),
        step(
            1,
            Shown::Whole(mv(0.95, -17.0, -16.0, 1.0)),
            vec![],
            vec![cyan(1008.0, 628.0, 352.0, 24.0, 1.0), bar(Kind::White, 1158.0, 452.0, 48.0, 308.0, 1.0)],
        ),
        // The zoom, with pale blocks behind it.
        step(
            2,
            Shown::Whole(mv(1.24, 4.0, -9.0, 0.55)),
            vec![pale(966.0, 493.0, 430.0, 227.0, 0.5), pale(1015.0, 493.0, 335.0, 267.0, 0.42)],
            vec![cyan(942.0, 558.0, 486.0, 98.0, 0.95), cyan(942.0, 622.0, 284.0, 98.0, 0.95)],
        ),
        // The cut: the left half and the right half drift apart.
        step(
            1,
            Shown::Split(mv(1.18, -19.0, 7.0, 1.0), mv(1.48, 9.0, -15.0, 1.0)),
            vec![pale(967.0, 534.0, 429.0, 144.0, 0.82)],
            vec![cyan(1008.0, 616.0, 74.0, 48.0, 1.0), cyan(1316.0, 616.0, 44.0, 48.0, 1.0)],
        ),
        step(
            1,
            Shown::Split(mv(1.04, -11.0, 5.0, 1.0), mv(1.48, 9.0, -15.0, 1.0)),
            vec![],
            vec![cyan(1008.0, 624.0, 76.0, 34.0, 1.0)],
        ),
    ];
    // The hologram: a faded copy with a neon edge and a halo, that turns back to the real colours.
    for (index, ghost) in GHOSTS.iter().enumerate() {
        let mut hologram = step(ghost.ticks, Shown::Whole(mv(1.0, 0.0, 0.0, 0.92)), vec![], vec![]);
        hologram.ghost = Some(index);
        all.push(hologram);
    }
    // The last image: the button as it is, with a faint bar.
    all.push(step(1, Shown::Whole(IDENTITY), vec![], vec![bar(Kind::Ghost, 1040.0, 530.0, 290.0, 50.0, 0.38)]));
    all
}

/// A bar, in fractions of the size of the button.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DrawnBar {
    pub kind: i32,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub alpha: f32,
}

/// The button zoomed and moved, with the moves in fractions of its size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrawnMove {
    pub scale: f32,
    pub dx: f32,
    pub dy: f32,
    pub alpha: f32,
}

impl Default for DrawnMove {
    fn default() -> Self {
        Self { scale: 1.0, dx: 0.0, dy: 0.0, alpha: 1.0 }
    }
}

/// What the interface draws for one step.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fx {
    pub active: bool,
    /// Where the button splits, as a fraction of its width. Only used when `split` is true.
    pub split_at: f32,
    pub split: bool,
    pub whole: DrawnMove,
    pub left: DrawnMove,
    pub right: DrawnMove,
    pub ghost: bool,
    pub halo: f32,
    pub halo_size: f32,
    pub neon: f32,
    pub tint: f32,
    pub back: Vec<DrawnBar>,
    pub front: Vec<DrawnBar>,
}

fn drawn_bar(b: &Bar) -> DrawnBar {
    DrawnBar {
        kind: b.kind as i32,
        x: (b.x - REF_X) / REF_W,
        y: (b.y - REF_Y) / REF_H,
        w: b.w / REF_W,
        h: b.h / REF_H,
        alpha: b.alpha,
    }
}

fn drawn_move(m: &Move) -> DrawnMove {
    DrawnMove { scale: m.scale, dx: m.dx / REF_W, dy: m.dy / REF_H, alpha: m.alpha }
}

/// What to draw for a step.
pub fn fx_of(step: &Step) -> Fx {
    let mut fx = Fx {
        active: true,
        split_at: (POP_X - REF_X) / REF_W,
        back: step.back.iter().map(drawn_bar).collect(),
        front: step.front.iter().map(drawn_bar).collect(),
        ..Fx::default()
    };
    match step.shown {
        Shown::Whole(m) => fx.whole = drawn_move(&m),
        Shown::Split(left, right) => {
            fx.split = true;
            fx.left = drawn_move(&left);
            fx.right = drawn_move(&right);
        }
    }
    if let Some(ghost) = step.ghost.map(|i| GHOSTS[i]) {
        fx.ghost = true;
        fx.halo = ghost.halo * 0.9;
        fx.halo_size = ghost.size;
        fx.neon = ghost.neon;
        fx.tint = ghost.tint;
    }
    fx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_effect_lasts_nineteen_images() {
        let ticks: u32 = steps().iter().map(|s| s.ticks).sum();
        assert_eq!(ticks, 19);
    }

    #[test]
    fn it_ends_on_the_real_button() {
        let last = fx_of(steps().last().unwrap());
        assert!(!last.split && !last.ghost);
        assert_eq!(last.whole, DrawnMove::default());
    }

    #[test]
    fn the_cut_splits_the_button_at_the_same_place_each_time() {
        let cuts: Vec<Fx> = steps().iter().map(fx_of).filter(|f| f.split).collect();
        assert_eq!(cuts.len(), 2);
        for fx in cuts {
            assert!((fx.split_at - 0.18).abs() < 1e-6);
            assert!(fx.right.scale > fx.left.scale);
        }
    }

    #[test]
    fn the_hologram_has_six_stages_and_turns_to_cyan() {
        let holograms: Vec<Fx> = steps().iter().map(fx_of).filter(|f| f.ghost).collect();
        assert_eq!(holograms.len(), 6);
        assert_eq!(holograms[0].tint, 0.0);
        assert_eq!(holograms[5].tint, 1.0);
        assert!(holograms.iter().all(|f| (f.whole.alpha - 0.92).abs() < 1e-6));
    }

    #[test]
    fn the_bars_are_placed_in_fractions_of_the_button() {
        // The top cyan bar of the second burst image starts a little before the button and spans more than its width.
        let fx = fx_of(&steps()[2]);
        let bar = fx.front[0];
        assert_eq!(bar.kind, Kind::Cyan as i32);
        assert!((bar.x - (1006.0 - 1040.0) / 250.0).abs() < 1e-6);
        assert!(bar.w > 1.0);
    }

    #[test]
    fn a_zoomed_step_keeps_its_scale_and_moves_in_fractions() {
        let fx = fx_of(&steps()[5]);
        assert!((fx.whole.scale - 1.24).abs() < 1e-6);
        assert!((fx.whole.dx - 4.0 / 250.0).abs() < 1e-6);
        assert!((fx.whole.alpha - 0.55).abs() < 1e-6);
    }
}
