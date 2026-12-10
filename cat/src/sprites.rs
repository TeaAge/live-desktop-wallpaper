//! Pixel-art look: the strips of LuizMelo's Pet Cats Pack (CC0, `assets/petcats`), played
//! according to what she does. The simulation (where she is, what she wants, how fast she
//! goes) stays the same; only the picture comes from the pack. Every coat picks one of the
//! six pack cats and shifts its colours a little.
//!
//! The desktop cat and the cats of the cat house wallpaper are the same animals, so everything
//! that decides how they look lives here and both use it: the coats, which frame shows what and
//! how fast, the dimming at night and the shadow.

use crate::anim::{Gait, TailMode};
use crate::pixels::Expr;
use crate::brain::Kind;
use crate::rig::Pose;

/// The pack's animation strips, frames of 50×50 pixels side by side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clip {
    Idle,
    Itch,
    Laying,
    Lick1,
    Lick2,
    Meow,
    Run,
    Sitting,
    Sleep1,
    Sleep2,
    Stretching,
    Walk,
    // Made from the pack's own pixels (see `pixels`).
    /// Side-on sitting, the front paws treading in turn.
    Knead,
    /// Facing the viewer, the tail swishing: flat, tip up, more of it up.
    SitTail,
    /// Facing the viewer, the head sunk a row: nodding off.
    Nod,
    /// Facing the viewer, the head tilted: to her right, to her left.
    Tilt,
    /// Held up by the scruff, swaying: to the left, still, to the right. Hung from the foot point.
    Held,
    /// Facing the viewer, sitting neatly with the tail wrapped round the front paws.
    Wrapped,
    /// Standing, shaking a front paw: lifted, then flicked forward.
    PawUp,
    /// Standing, shaking her head: the head back, then forward.
    Shake,
    /// Flopped flat, reaching out with the front paws: still, a little, further, a little.
    Flop,
    /// Flopped flat, kicking with the hind legs: back, forward.
    Kick,
}

/// The pack's strips; the made ones come after them.
const CLIPS: usize = 12;
/// All strips.
const ALL_CLIPS: usize = 22;
pub const CELL: usize = 50;
/// Where her feet touch the ground in a cell (the pack draws every cat standing on row 31).
pub const FOOT: (i32, i32) = (25, 32);

macro_rules! strip {
    ($n:literal, $name:literal) => {
        Some(include_bytes!(concat!("../assets/petcats/Cat-", $n, "/Cat-", $n, "-", $name, ".png")) as &[u8])
    };
}
macro_rules! strips {
    ($n:literal, $itch:expr) => {
        [
            strip!($n, "Idle"),
            $itch,
            strip!($n, "Laying"),
            strip!($n, "Licking 1"),
            strip!($n, "Licking 2"),
            strip!($n, "Meow"),
            strip!($n, "Run"),
            strip!($n, "Sitting"),
            strip!($n, "Sleeping1"),
            strip!($n, "Sleeping2"),
            strip!($n, "Stretching"),
            strip!($n, "Walk"),
        ]
    };
}

type Strips = [Option<&'static [u8]>; CLIPS];
// Cat 3 has no scratching strip.
const PACK: [Strips; 6] = [
    strips!("1", strip!("1", "Itch")),
    strips!("2", strip!("2", "Itch")),
    strips!("3", None),
    strips!("4", strip!("4", "Itch")),
    strips!("5", strip!("5", "Itch")),
    strips!("6", strip!("6", "Itch")),
];

/// A pack cat and how its colours are shifted.
#[derive(Clone, Copy, Debug)]
pub struct Tint {
    /// 0..5: the pack's cats 1..6.
    pub cat: usize,
    /// Hue turn in degrees (coloured fur only).
    pub hue: f32,
    /// Colour factors after the turn.
    pub mul: [f32; 3],
}

/// The pack cat and colour shift for each of her coats (see `coat::COATS`).
pub fn tint_for(coat: usize) -> Tint {
    let t = |cat: usize, hue: f32, mul: [f32; 3]| Tint { cat, hue, mul };
    match coat % 9 {
        0 => t(5, 0.0, [1.08, 0.98, 0.86]), // brown tabby: the grey tabby, warmer
        1 => t(5, 0.0, [0.97, 1.0, 1.06]),  // grey tabby, a touch cooler
        2 => t(0, -8.0, [1.08, 0.98, 0.92]), // ginger
        3 => t(1, 0.0, [1.0, 1.0, 1.08]),   // black, a blue sheen
        4 => t(1, 0.0, [1.12, 1.12, 1.12]), // tuxedo: a softer black
        5 => t(4, 0.0, [1.0, 0.95, 0.9]),   // calico: the white one, creamier
        6 => t(2, 0.0, [1.02, 0.98, 0.94]), // siamese
        7 => t(5, 0.0, [0.9, 0.96, 1.08]),  // blue grey
        _ => t(3, 0.0, [1.0, 1.0, 1.0]),    // the hairless one
    }
}

/// The coat each pack cat wears as a resident of the cat house: the house cats are cats you
/// can also have on the desktop.
pub const HOUSE_COATS: [usize; 6] = [2, 3, 6, 8, 5, 1];

// ---- light and shadow ------------------------------------------------------------------------

/// 0 at night, 1 in daylight, smooth at dawn and dusk (`hour` 0..24).
pub fn daylight(hour: f32) -> f32 {
    let up = ((hour - 6.0) / 1.5).clamp(0.0, 1.0);
    let down = ((20.5 - hour) / 1.5).clamp(0.0, 1.0);
    up.min(down)
}

/// How bright things are at `hour` (away from the room's lamp): 0.45 at night, 1 by day.
pub fn ambient(hour: f32) -> f32 {
    0.45 + 0.55 * daylight(hour)
}

/// The light changes in steps of a quarter of an hour.
pub fn light_hour(hour: f32) -> f32 {
    (hour * 4.0).floor() / 4.0
}

/// How dark the middle of a cat's shadow is (0..1); stronger at night.
pub fn shadow_strength(hour: f32) -> f32 {
    0.12 + 0.14 * (1.0 - daylight(hour))
}

/// The shadow under a cat: its weight (0..1) `dx`, `dy` pack pixels from her foot point.
pub fn shadow_at(dx: i32, dy: i32) -> f32 {
    (1.0 - (dx as f32 / 8.0).powi(2) - (dy as f32 / 2.0).powi(2)).max(0.0)
}

/// Dim premultiplied pixels to `light` (0..1), leaving their transparency.
pub fn dim(px: &mut [u8], light: f32) {
    for p in px.chunks_exact_mut(4) {
        for c in &mut p[..3] {
            *c = (*c as f32 * light) as u8;
        }
    }
}

/// The light on a composed cat.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    /// Brightness of the fur, 0..1.
    pub ambient: f32,
    /// Strength of the shadow under her, 0 for none (in the air, on a wall, held).
    pub shadow: f32,
}

impl Light {
    /// The picture as it is.
    pub const PLAIN: Light = Light { ambient: 1.0, shadow: 0.0 };

    pub fn at(hour: f32, standing: bool) -> Light {
        Light { ambient: ambient(light_hour(hour)), shadow: if standing { shadow_strength(hour) } else { 0.0 } }
    }
}

impl Default for Light {
    fn default() -> Light {
        Light::PLAIN
    }
}

// ---- frames ------------------------------------------------------------------------------------

/// The things the desktop cat and the house cats both do. `Sprites::show` gives the frame, so
/// both move alike.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Idle,
    Sit,
    LieDown,
    GetUp,
    Lie,
    Sleep,
    Groom,
    Stretch,
    Scratch,
    Meow,
    /// At this many pack pixels per second.
    Walk(f32),
    Run(f32),
    Air,
}

pub struct Frame {
    /// Straight RGBA, 50×50.
    pub px: Vec<u8>,
}

pub struct Sprites {
    clips: Vec<Vec<Frame>>,
    /// Where the face is in each frame (see `pixels`).
    faces: Vec<Vec<crate::pixels::Face>>,
}

impl Sprites {
    pub fn load(tint: Tint) -> Result<Sprites, String> {
        let strips = &PACK[tint.cat.min(5)];
        let mut clips = Vec::with_capacity(ALL_CLIPS);
        // The colours of the idle picture as the pack has them, for the drawn pictures.
        let mut idle_colours: Vec<[u8; 3]> = Vec::new();
        for (i, s) in strips.iter().enumerate() {
            // A missing strip borrows the idle one.
            let data = s.or(strips[0]).ok_or("Sprites fehlen")?;
            let (w, h, px) = crate::unpng::decode(data)?;
            if h != CELL || w % CELL != 0 {
                return Err(format!("Streifen {i}: {w}×{h}"));
            }
            let mut frames = Vec::new();
            for f in 0..w / CELL {
                let mut out = vec![0u8; CELL * CELL * 4];
                for y in 0..CELL {
                    for x in 0..CELL {
                        let s = &px[(y * w + f * CELL + x) * 4..][..4];
                        if s[3] < 128 {
                            continue;
                        }
                        if i == 0 && f == 0 && !idle_colours.contains(&[s[0], s[1], s[2]]) {
                            idle_colours.push([s[0], s[1], s[2]]);
                        }
                        let c = shift([s[0], s[1], s[2]], &tint);
                        out[(y * CELL + x) * 4..][..4].copy_from_slice(&[c[0], c[1], c[2], 255]);
                    }
                }
                frames.push(Frame { px: out });
            }
            clips.push(frames);
        }
        let eyes = crate::pixels::eye_colours(clips[Clip::Laying as usize].last().ok_or("Laying")?, &clips[Clip::Sleep1 as usize][0]);
        let front = |clips: &Vec<Vec<Frame>>| crate::pixels::find_face(&clips[Clip::Sitting as usize][0], &eyes, true);
        let side_sit = &clips[SIDE_SIT.0 as usize][SIDE_SIT.1 + 1];
        let knead = (0..2).map(|i| crate::pixels::knead(side_sit, i)).collect();
        let sit = &clips[Clip::Sitting as usize][0];
        let sit_tail = (0..3).map(|k| crate::pixels::sit_tail(sit, k)).collect();
        let face = front(&clips);
        let nod = vec![crate::pixels::head_moved(sit, &face, 1, 0)];
        let tilt = vec![crate::pixels::head_moved(sit, &face, 0, -1), crate::pixels::head_moved(sit, &face, 0, 1)];
        let colours: Vec<[u8; 3]> = idle_colours.iter().map(|&c| shift(c, &tint)).collect();
        let held = [-1, 0, 1].iter().map(|&sway| crate::pixels::held(tint.cat, &colours, sway)).collect();
        let wrapped = vec![crate::pixels::tail_wrapped(sit)];
        let stand = &clips[Clip::Idle as usize][0];
        let paw_up = vec![crate::pixels::paw_up(stand, 1, false), crate::pixels::paw_up(stand, 2, true)];
        let stand_face = crate::pixels::find_face(stand, &eyes, false);
        let shake = (0..2).map(|k| crate::pixels::shaken(stand, &stand_face, k)).collect();
        let flat = &clips[Clip::Sleep2 as usize][0];
        let flop = [0, 1, 2, 1].iter().map(|&f| crate::pixels::paddle(flat, f, 0)).collect();
        let kick = [-1, 1].iter().map(|&h| crate::pixels::paddle(flat, 1, h)).collect();
        clips.extend([knead, sit_tail, nod, tilt, held, wrapped, paw_up, shake, flop, kick]);
        debug_assert_eq!(clips.len(), ALL_CLIPS);
        let faces = clips
            .iter()
            .enumerate()
            .map(|(i, frames)| {
                let front = [Clip::Sitting, Clip::Lick1, Clip::SitTail, Clip::Nod, Clip::Tilt, Clip::Wrapped].iter().any(|&c| c as usize == i);
                frames.iter().map(|f| crate::pixels::find_face(f, &eyes, front)).collect()
            })
            .collect();
        Ok(Sprites { clips, faces })
    }

    /// Where her face is in a frame.
    pub fn face(&self, clip: Clip, i: usize) -> &crate::pixels::Face {
        let c = &self.faces[clip as usize];
        &c[i % c.len()]
    }

    /// A frame with an expression laid over it (eyes shut, mouth open, …).
    pub fn expressed(&self, clip: Clip, i: usize, e: crate::pixels::Expr) -> Frame {
        crate::pixels::express(self.frame(clip, i), self.face(clip, i), e)
    }

    /// The pack cat of a coat (see `coat::COATS`), in her colours.
    pub fn for_coat(coat: usize) -> Result<Sprites, String> {
        Sprites::load(tint_for(coat))
    }

    /// Strip and frame `t` seconds into `act`.
    pub fn show(&self, act: Act, t: f32) -> (Clip, usize) {
        let cycle = |clip: Clip, fps: f32| (clip, (t * fps) as usize % self.len(clip).max(1));
        let once = |clip: Clip, fps: f32| ((t * fps) as usize).min(self.len(clip) - 1);
        match act {
            Act::Idle => cycle(Clip::Idle, 7.0),
            Act::Sit => (Clip::Sitting, 0),
            Act::LieDown => (Clip::Laying, once(Clip::Laying, 12.0)),
            Act::GetUp => (Clip::Laying, self.len(Clip::Laying) - 1 - once(Clip::Laying, 12.0)),
            Act::Lie => (Clip::Laying, self.len(Clip::Laying) - 1),
            // Breathing: the two sleeping pictures, slowly.
            Act::Sleep => (if (t * 0.8) as u32 % 2 == 0 { Clip::Sleep1 } else { Clip::Sleep2 }, 0),
            // Rounds of licking, now and then a scratch behind the ear.
            Act::Groom => match (t / 2.2) as u32 % 4 {
                0 | 2 => cycle(Clip::Lick1, 8.0),
                1 => cycle(Clip::Lick2, 8.0),
                _ => cycle(Clip::Itch, 8.0),
            },
            Act::Stretch => (Clip::Stretching, once(Clip::Stretching, 9.0)),
            // Up against the post: the stretching strip, over and over.
            Act::Scratch => cycle(Clip::Stretching, 8.0),
            Act::Meow => cycle(Clip::Meow, 9.0),
            Act::Walk(speed) => cycle(Clip::Walk, (speed / 1.4).clamp(5.0, 12.0)),
            Act::Run(speed) => cycle(Clip::Run, (speed / 3.0).clamp(9.0, 18.0)),
            // The stretched-out frame of the run.
            Act::Air => (Clip::Run, 3),
        }
    }

    pub fn frame(&self, clip: Clip, i: usize) -> &Frame {
        let c = &self.clips[clip as usize];
        &c[i % c.len()]
    }

    pub fn len(&self, clip: Clip) -> usize {
        self.clips[clip as usize].len()
    }
}

fn shift(c: [u8; 3], t: &Tint) -> [u8; 3] {
    let mut f = [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0];
    if t.hue != 0.0 {
        // Turn the colour around the grey axis.
        let a = t.hue.to_radians();
        let (s, co) = a.sin_cos();
        let k = 1.0 / 3.0;
        let sq = (1.0f32 / 3.0).sqrt();
        let m = [
            [co + (1.0 - co) * k, k * (1.0 - co) - sq * s, k * (1.0 - co) + sq * s],
            [k * (1.0 - co) + sq * s, co + k * (1.0 - co), k * (1.0 - co) - sq * s],
            [k * (1.0 - co) - sq * s, k * (1.0 - co) + sq * s, co + k * (1.0 - co)],
        ];
        f = [m[0][0] * f[0] + m[0][1] * f[1] + m[0][2] * f[2], m[1][0] * f[0] + m[1][1] * f[1] + m[1][2] * f[2], m[2][0] * f[0] + m[2][1] * f[1] + m[2][2] * f[2]];
    }
    [(f[0] * t.mul[0] * 255.0).clamp(0.0, 255.0) as u8, (f[1] * t.mul[1] * 255.0).clamp(0.0, 255.0) as u8, (f[2] * t.mul[2] * 255.0).clamp(0.0, 255.0) as u8]
}

// ---- which strip and frame -------------------------------------------------------------------

/// Her posture, read from the animated pose (hip and shoulder heights in cm).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Posture {
    Stand,
    Sit,
    Lie,
    Stretch,
}

pub fn posture(p: &Pose) -> Posture {
    if p.roll > 1.0 {
        Posture::Lie
    } else if p.hip.y > 15.0 && p.shoulder.y < 12.5 {
        Posture::Stretch
    } else if p.hip.y < 10.0 && p.shoulder.y > 14.0 {
        Posture::Sit
    } else if p.hip.y < 11.0 && p.shoulder.y <= 14.0 {
        Posture::Lie
    } else {
        Posture::Stand
    }
}

/// What the picture has to show this frame.
#[derive(Clone, Copy, Debug)]
pub struct Show {
    pub posture: Posture,
    pub kind: Kind,
    pub asleep: bool,
    /// In the long deep sleep: curled up, and still.
    pub deep: bool,
    /// Moving along the ground, in sprite pixels per second.
    pub speed: f32,
    pub gait: Gait,
    pub air: bool,
    /// On the side of a window: climbing up (true) or down.
    pub climb: Option<bool>,
    pub held: bool,
    /// The held cat's swing in the picture as drawn (facing right), −1 (lower body towards her
    /// back) to 1.
    pub swing: f32,
    /// Her face, read from the animated pose: blinks, yawns, a lick of the nose, ears laid back.
    pub expr: Expr,
    /// The head sunk (nodding off, a sneeze) or tilted (−1, 0, 1), from the pose.
    pub nod: bool,
    pub tilt: i8,
    /// What the tail is doing.
    pub tail: TailMode,
}

impl Show {
    /// Still, sitting and awake: the plain picture with nothing going on.
    pub fn still(posture: Posture, kind: Kind) -> Show {
        Show { posture, kind, asleep: false, deep: false, speed: 0.0, gait: Gait::Walk, air: false, climb: None, held: false, swing: 0.0, expr: Expr::default(), nod: false, tilt: 0, tail: TailMode::Posture }
    }
}

/// What the face shows, read from the animated pose.
pub fn expr_of(p: &Pose) -> Expr {
    let flat = (p.ears[0].flat + p.ears[1].flat) * 0.5;
    let mouth = if p.mouth > 0.55 { 2 } else if p.mouth > 0.22 && p.tongue < 0.45 { 1 } else { 0 };
    Expr { shut: p.eyes[0].max(p.eyes[1]) < 0.28, mouth, tongue: mouth == 0 && p.tongue > 0.45, ears_back: flat > 0.3, flick: 0 }
}

/// How a frame is laid down: turned a quarter (+1 clockwise, −1 the other way) and mirrored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pick {
    pub clip: Clip,
    pub frame: usize,
    pub turn: i8,
    /// Laid over the frame.
    pub expr: Expr,
}

#[derive(Default)]
pub struct Animator {
    clip: Option<Clip>,
    t: f32,
    /// Lying down (+) or getting up (−): the lie-down strip played forward or backward.
    laying: f32,
    lying: bool,
    meow: f32,
    /// An ear flick, held long enough to be seen (which ear, seconds left).
    flick: (i8, f32),
}

impl Animator {
    /// A call was heard: open the mouth for a moment.
    pub fn meow(&mut self) {
        self.meow = 0.55;
    }

    pub fn update(&mut self, dt: f32, s: &Show, sp: &Sprites) -> Pick {
        self.meow = (self.meow - dt).max(0.0);
        let pick = |clip: Clip, fps: f32, t: f32| (clip, (t * fps) as usize % sp.len(clip).max(1));
        // Lying down and getting up play the lie-down strip.
        // Kneading she sits up side-on, so there is no lying down to show.
        let lie_now = s.posture == Posture::Lie && s.kind != Kind::Knead && !s.air && s.climb.is_none() && !s.held && s.speed < 4.0;
        if lie_now != self.lying {
            self.lying = lie_now;
            self.laying = if lie_now { 0.0001 } else { -0.0001 };
        }
        let (clip, frame, turn) = if s.held {
            // Dangling by the scruff, the lower body swinging.
            let sway = if s.swing > 0.15 { 1 } else if s.swing < -0.15 { -1 } else { 0 };
            (Clip::Held, (sway + 1) as usize, 0)
        } else if let Some(up) = s.climb {
            let (c, f) = pick(Clip::Walk, 10.0, self.t);
            (c, f, if up { -1 } else { 1 })
        } else if s.air {
            let (c, f) = sp.show(Act::Air, 0.0);
            (c, f, 0)
        } else if s.speed > 4.0 {
            let run = matches!(s.gait, Gait::Trot | Gait::Run);
            let (c, f) = sp.show(if run { Act::Run(s.speed) } else { Act::Walk(s.speed) }, self.t);
            (c, f, 0)
        } else if self.laying != 0.0 && self.laying.abs() * 12.0 < sp.len(Clip::Laying) as f32 {
            let act = if self.laying > 0.0 { Act::LieDown } else { Act::GetUp };
            let (c, f) = sp.show(act, self.laying.abs());
            self.laying += dt * self.laying.signum();
            (c, f, 0)
        } else if self.meow > 0.0 && s.posture != Posture::Sit {
            // Sitting, she faces the viewer and only opens her mouth (see below).
            let (c, f) = sp.show(Act::Meow, 0.55 - self.meow);
            (c, f, 0)
        } else if let Some((clip, fps)) = match s.kind {
            Kind::Rake => Some((Clip::Stretching, 8.0)),
            // Flopped over, reaching out to whoever might play; kicking at a toy.
            Kind::RollInvite if s.posture == Posture::Lie => Some((Clip::Flop, 3.0)),
            Kind::BunnyKick if s.posture == Posture::Lie => Some((Clip::Kick, 8.0)),
            Kind::EarScratch => Some((Clip::Itch, 9.0)),
            // A quick head shake: the head back and forth.
            Kind::Shake if s.posture == Posture::Stand => Some((Clip::Shake, 14.0)),
            Kind::TailChase => Some((Clip::Run, 9.0)),
            Kind::Peek => Some((Clip::Idle, 4.0)),
            // The mote hunt is the idle head-turning.
            Kind::Mote => Some((Clip::Idle, 6.0)),
            Kind::Wiggle => Some((Clip::Idle, 6.0)),
            Kind::Scoot => Some((Clip::Itch, 6.0)),
            // Treading with the front paws, slowly.
            Kind::Knead if s.posture != Posture::Stand => Some((Clip::Knead, 2.6)),
            // Rubbing her head along: the idle head movements, eyes shut (from the pose).
            Kind::Bunt | Kind::RubPointer => Some((Clip::Idle, 5.0)),
            // With the things on the screen: the closest the pack has.
            Kind::HangEdge => Some((Clip::Walk, 6.0)),
            Kind::ScratchFrame => Some((Clip::Stretching, 8.0)),
            // Lifting a front paw and flicking it.
            Kind::PawShake if s.posture == Posture::Stand => Some((Clip::PawUp, 9.0)),
            Kind::TailWrap if s.posture == Posture::Sit => Some((Clip::Wrapped, 1.0)),
            _ => None,
        } {
            let (clip, frame) = pick(clip, fps, self.t);
            let turn = if s.kind == Kind::Peek { -1 } else { 0 };
            (clip, frame, turn)
        } else {
            if matches!(s.posture, Posture::Lie) && s.deep {
                // Deep asleep she lies quite still.
                (Clip::Sleep2, 0, 0)
            } else {
                let act = match s.posture {
                    Posture::Lie if s.asleep => Act::Sleep,
                    Posture::Lie => Act::Lie,
                    Posture::Stretch => Act::Stretch,
                    Posture::Sit if s.kind == Kind::Groom => Act::Groom,
                    Posture::Sit => Act::Sit,
                    Posture::Stand if s.kind == Kind::Scratch => Act::Scratch,
                    Posture::Stand => Act::Idle,
                };
                let (clip, frame) = sp.show(act, self.t);
                match (clip, act) {
                    // Sitting facing the viewer: the head nods or tilts, the tail swishes.
                    (Clip::Sitting, Act::Sit) => {
                        let swish: &[usize] = match s.tail {
                            TailMode::Swish => &[0, 1, 2, 2, 1, 0, 0, 0],
                            TailMode::Lash => &[0, 1, 2, 1],
                            TailMode::Twitch => &[0, 0, 1, 0, 1, 0],
                            _ => &[0],
                        };
                        if s.nod && s.expr.mouth == 0 {
                            (Clip::Nod, 0, 0)
                        } else if s.tilt != 0 && s.expr.mouth == 0 {
                            (Clip::Tilt, (s.tilt > 0) as usize, 0)
                        } else if swish.len() > 1 {
                            let fps = if s.tail == TailMode::Lash { 7.0 } else { 3.0 };
                            (Clip::SitTail, swish[(self.t * fps) as usize % swish.len()], 0)
                        } else {
                            (clip, frame, 0)
                        }
                    }
                    // A yawn standing: the open-mouthed picture, eyes shut.
                    (Clip::Idle, _) if s.expr.mouth == 2 => (Clip::Meow, 2, 0),
                    _ => (clip, frame, 0),
                }
            }
        };
        if self.clip != Some(clip) {
            self.clip = Some(clip);
            if !matches!(clip, Clip::Walk | Clip::Run | Clip::Sleep1 | Clip::Sleep2 | Clip::Lick1 | Clip::Lick2 | Clip::Itch | Clip::Sitting | Clip::SitTail | Clip::Nod | Clip::Tilt) {
                self.t = 0.0;
            }
        }
        self.t += dt;
        // The face is laid over standing, sitting and lying pictures, not over a run or a jump.
        let calm = s.speed <= 4.0 && !s.air && s.climb.is_none() && !s.held;
        if s.expr.flick != 0 && self.flick.1 <= 0.0 {
            self.flick = (s.expr.flick, 0.2);
        }
        self.flick.1 -= dt;
        let mut expr = if calm { Expr { flick: if self.flick.1 > 0.0 { self.flick.0 } else { 0 }, ..s.expr } } else { Expr::default() };
        if self.meow > 0.0 && expr.mouth == 0 {
            expr.mouth = 1;
        }
        Pick { clip, frame, turn, expr }
    }
}

/// The sleeping picture with a little life in it: the back rises with the breath, an ear
/// flicks, a paw twitches. The pack's cat faces right here, so the head is on the right.
pub fn dreaming(f: &Frame, d: &crate::sleep::Dream) -> Frame {
    let n = CELL;
    let opaque = |x: usize, y: usize| f.px[(y * n + x) * 4 + 3] > 0;
    let (mut x0, mut y0, mut x1, mut y1) = (n, n, 0, 0);
    for y in 0..n {
        for x in 0..n {
            if opaque(x, y) {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            }
        }
    }
    let mut px = f.px.clone();
    if x0 > x1 || y0 == 0 || x1 + 1 >= n {
        return Frame { px };
    }
    let head = x1 - (x1 - x0) * 2 / 5;
    let mut copy = |from: (usize, usize), to: (usize, usize)| {
        let (a, b) = ((from.1 * n + from.0) * 4, (to.1 * n + to.0) * 4);
        px[b..b + 4].copy_from_slice(&f.px[a..a + 4]);
    };
    if d.inhale {
        for x in x0..head {
            for y in y0..=(y0 + y1) / 2 {
                if opaque(x, y) {
                    copy((x, y), (x, y - 1));
                }
            }
        }
    }
    if d.ear {
        // The tips of the ears tip back by a pixel.
        for y in y0..(y0 + 2).min(y1) {
            for x in head..=x1 + 1 {
                copy((x, y), (x - 1, y));
            }
        }
    }
    if d.paw && opaque(x1, y1) {
        copy((x1, y1), (x1 + 1, y1));
    }
    Frame { px }
}

/// Her sitting side-on with straight front legs, a frame of the pack's lying-down animation:
/// the picture a paw can be lifted from.
pub const SIDE_SIT: (Clip, usize) = (Clip::Laying, 4);

/// A forepaw reaching forward (the pack faces right here): `k` from 0 (just lifted) to 1 (all
/// the way out), aimed up (`lift` > 0) or down (`lift` < 0). The pack has no such picture, so in
/// [`SIDE_SIT`] her front leg comes off the ground and is drawn again, stretched out, in its
/// own colours and without an outline, like the rest of her.
pub fn paw(f: &Frame, k: f32, lift: f32) -> Frame {
    let n = CELL as i32;
    let mut px = f.px.clone();
    let at = |x: i32, y: i32| {
        let i = ((y * n + x) * 4) as usize;
        [f.px[i], f.px[i + 1], f.px[i + 2], f.px[i + 3]]
    };
    let opaque = |x: i32, y: i32| at(x, y)[3] > 0;
    let Some(ground) = (8..n).rev().find(|&y| (0..n).any(|x| opaque(x, y))) else { return Frame { px } };
    // The front leg: the right-most pixels just above the ground, two wide.
    let Some(front) = (1..n).rev().find(|&x| opaque(x, ground - 1)) else { return Frame { px } };
    let back = if opaque(front - 1, ground - 1) { front - 1 } else { front };
    let fur = at(front, ground - 1);
    let toes = if opaque(front, ground) { at(front, ground) } else { fur };
    let shade = [(fur[0] as u32 * 4 / 5) as u8, (fur[1] as u32 * 4 / 5) as u8, (fur[2] as u32 * 4 / 5) as u8, 255];
    let pad = [toes[0].saturating_add(28), toes[1].saturating_add(24), toes[2].saturating_add(20), 255];

    let mut dot = |x: i32, y: i32, c: [u8; 4]| {
        if x >= 0 && y >= 0 && x < n && y < n {
            px[((y * n + x) * 4) as usize..][..4].copy_from_slice(&c);
        }
    };
    // Off the ground; the other front leg still holds her up.
    for y in ground - 3..=ground {
        for x in back..=front {
            dot(x, y, [0; 4]);
        }
    }
    let k = k.clamp(0.0, 1.0);
    let shoulder = (front, ground - 5);
    let long = 2 + (3.0 * k).round() as i32;
    let rise = (lift.clamp(-8.0, 12.0) * 0.4 * (0.5 + 0.5 * k)).round() as i32;
    // A slight curve from the shoulder to the paw, two thick and without gaps.
    let mut last = shoulder.1;
    for i in 0..=long {
        let along = (i as f32 / long as f32).powf(1.4);
        let y = shoulder.1 - (rise as f32 * along).round() as i32;
        for yy in y.min(last)..=y.max(last) {
            dot(shoulder.0 + i, yy, fur);
        }
        dot(shoulder.0 + i, y.max(last) + 1, shade);
        last = y;
    }
    // A small round paw at the end.
    let tip = shoulder.0 + long + 1;
    for (dx, dy) in [(0, -1), (0, 0), (0, 1), (1, -1), (1, 0)] {
        dot(tip + dx, last + dy, pad);
    }
    Frame { px }
}

/// Her head hanging down over an edge (the pack faces right here): the front of the picture
/// sinks by up to five pixels, `k` from 0 to 1.
pub fn droop(f: &Frame, k: f32) -> Frame {
    let n = CELL;
    let opaque = |x: usize, y: usize| f.px[(y * n + x) * 4 + 3] > 0;
    let columns: Vec<usize> = (0..n).filter(|&x| (0..n).any(|y| opaque(x, y))).collect();
    let (Some(&x0), Some(&x1)) = (columns.first(), columns.last()) else { return Frame { px: f.px.clone() } };
    let head = x1 - (x1 - x0) * 2 / 5;
    let mut px = f.px.clone();
    for x in head..=x1 {
        // A short neck between the back and the head.
        let part = ((x - head + 1) as f32 / 4.0).min(1.0);
        let by = (5.0 * k.clamp(0.0, 1.0) * part).round() as usize;
        for y in (0..n).rev() {
            let to = (y * n + x) * 4;
            if y >= by {
                px[to..to + 4].copy_from_slice(&f.px[((y - by) * n + x) * 4..][..4]);
            } else {
                px[to..to + 4].fill(0);
            }
        }
    }
    Frame { px }
}

/// Little "z"s drifting up from a sleeping cat: grows the picture (premultiplied BGRA, `w`
/// wide) upwards and draws into the new room, starting above `head_x` and drifting `towards`
/// (±1). `block` is the size of one of their pixels. They are faint enough that clicks do not
/// count on them. Returns the number of rows added at the top.
pub fn zzz(px: &mut Vec<u8>, w: usize, block: usize, head_x: i32, towards: i32, t: f32) -> usize {
    const GLYPH: [[u8; 4]; 4] = [[1, 1, 1, 1], [0, 0, 1, 0], [0, 1, 0, 0], [1, 1, 1, 1]];
    let rows = 12 * block;
    let mut grown = vec![0u8; rows * w * 4];
    grown.extend_from_slice(px);
    *px = grown;
    let size = 4 * block;
    if w < size + block {
        return rows;
    }
    for i in 0..3 {
        let k = (t / 7.5 + i as f32 / 3.0).fract();
        let alpha = (std::f32::consts::PI * k).sin() * 140.0;
        let x = (head_x + towards * (k * 5.0 * block as f32) as i32).clamp(0, (w - size - block) as i32) as usize;
        let y = ((1.0 - k) * (rows - size) as f32) as usize;
        // A dark copy behind, so that they show on a light window too.
        for (off, rgb) in [((block / 3).max(1), [50u8, 44, 40]), (0, [255, 240, 232])] {
            let bgra = [rgb[0], rgb[1], rgb[2], 255].map(|c| (c as f32 * alpha / 255.0) as u8);
            for (gy, line) in GLYPH.iter().enumerate() {
                for (gx, &on) in line.iter().enumerate() {
                    if on == 0 {
                        continue;
                    }
                    for dy in 0..block {
                        for dx in 0..block {
                            let (px_x, px_y) = (x + gx * block + dx + off, y + gy * block + dy + off);
                            if px_x < w && px_y < rows {
                                px[(px_y * w + px_x) * 4..][..4].copy_from_slice(&bgra);
                            }
                        }
                    }
                }
            }
        }
    }
    rows
}

/// Screen pixels per centimetre of the cat at size 1.0 and 100 % display scaling. The desktop
/// host and the cat house both start from this number, so their cats come out the same size.
pub const PX_PER_CM: f32 = 2.4;

/// How many screen pixels one pixel of the pack's art covers, for a cat whose scale is `scale`
/// screen pixels per centimetre (`size * PX_PER_CM * dpi / 96`). The pack draws a cat about 22
/// pixels long for her ~50 cm. Always a whole number, so the art is never smoothed or cut at
/// half pixels. The desktop cat and the cat house room both take their zoom from here.
pub fn sprite_zoom(scale: f32) -> usize {
    ((scale / 0.45).round() as usize).clamp(2, 12)
}

/// The same zoom from the settings: the `groesse` size factor and the display scaling
/// (1.0 = 96 dpi).
pub fn zoom_for(size: f32, display_scale: f32) -> usize {
    sprite_zoom(size * PX_PER_CM * display_scale)
}

/// Lay a frame into `out` (premultiplied BGRA, as the window wants it), `zoom` times enlarged
/// without smoothing, mirrored when she faces left and turned as `turn` says. Returns the
/// image size and where the foot point ended up in it.
pub fn compose(f: &Frame, zoom: usize, left: bool, turn: i8, out: &mut Vec<u8>) -> (usize, usize, (i32, i32)) {
    compose_lit(f, zoom, left, turn, Light::PLAIN, out)
}

/// Like `compose`, dimmed to the light of the hour and with the shadow under her, as the cat
/// house draws its cats.
pub fn compose_lit(f: &Frame, zoom: usize, left: bool, turn: i8, light: Light, out: &mut Vec<u8>) -> (usize, usize, (i32, i32)) {
    let n = CELL as i32;
    // `left` mirrors the finished picture, after the turn: mirroring the pack frame before it
    // is turned would swap head and tail and stand her on her head.
    let flip = |x: i32| if left { n - 1 - x } else { x };
    // Source pixel for a pixel of the laid-down cell.
    let src = |x: i32, y: i32| -> (i32, i32) {
        let x = flip(x);
        match turn {
            1 => (y, n - 1 - x),
            -1 => (n - 1 - y, x),
            _ => (x, y),
        }
    };
    // Where the foot point goes.
    let (fx, fy) = match turn {
        1 => (n - 1 - FOOT.1, FOOT.0),
        -1 => (FOOT.1, n - 1 - FOOT.0),
        _ => (FOOT.0, FOOT.1),
    };
    let foot = (flip(fx), fy);
    // Crop to what is drawn (and the foot point).
    let (mut x0, mut y0, mut x1, mut y1) = (foot.0, foot.1, foot.0, foot.1);
    for y in 0..n {
        for x in 0..n {
            let (sx, sy) = src(x, y);
            if f.px[((sy * n + sx) * 4 + 3) as usize] > 0 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
    }
    let shadow = |x: i32, y: i32| if light.shadow > 0.0 { shadow_at(x - foot.0, y - foot.1) * light.shadow } else { 0.0 };
    for y in (foot.1 - 1).max(0)..=(foot.1 + 1).min(n - 1) {
        for x in 0..n {
            if shadow(x, y) > 0.0 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
    }
    let (cw, ch) = ((x1 - x0 + 1) as usize, (y1 - y0 + 1) as usize);
    let (w, h) = (cw * zoom, ch * zoom);
    out.clear();
    out.resize(w * h * 4, 0);
    for y in 0..ch {
        for x in 0..cw {
            let (sx, sy) = src(x as i32 + x0, y as i32 + y0);
            let p = &f.px[((sy * n + sx) * 4) as usize..][..4];
            let bgra = if p[3] == 0 {
                // Premultiplied black: it darkens whatever she stands on.
                let a = (shadow(x as i32 + x0, y as i32 + y0) * 255.0).round() as u8;
                if a == 0 {
                    continue;
                }
                [0, 0, 0, a]
            } else {
                let lit = |c: u8| (c as f32 * light.ambient) as u8;
                [lit(p[2]), lit(p[1]), lit(p[0]), 255]
            };
            for yy in 0..zoom {
                let row = ((y * zoom + yy) * w + x * zoom) * 4;
                for xx in 0..zoom {
                    out[row + xx * 4..row + xx * 4 + 4].copy_from_slice(&bgra);
                }
            }
        }
    }
    let foot_px = (((foot.0 - x0) as usize * zoom + zoom / 2) as i32, ((foot.1 - y0) as usize * zoom) as i32);
    (w, h, foot_px)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn left_is_the_mirror_image_however_she_is_turned() {
        let sp = Sprites::load(tint_for(0)).expect("pack");
        for turn in [-1, 0, 1] {
            let (mut a, mut b) = (Vec::new(), Vec::new());
            let (w, h, fa) = compose(sp.frame(Clip::Walk, 0), 1, false, turn, &mut a);
            let (w2, h2, fb) = compose(sp.frame(Clip::Walk, 0), 1, true, turn, &mut b);
            assert_eq!((w, h, fa.1), (w2, h2, fb.1), "turn {turn}");
            assert_eq!(fb.0, w as i32 - 1 - fa.0, "turn {turn}");
            for y in 0..h {
                for x in 0..w {
                    assert_eq!(a[(y * w + x) * 4..][..4], b[(y * w + w - 1 - x) * 4..][..4], "turn {turn} at {x},{y}");
                }
            }
        }
    }

    #[test]
    fn every_pack_cat_loads() {
        for cat in 0..6 {
            let sp = Sprites::load(Tint { cat, hue: 0.0, mul: [1.0; 3] }).unwrap();
            assert_eq!(sp.len(Clip::Walk), 8);
            assert!(sp.len(Clip::Idle) >= 1);
        }
    }

    #[test]
    fn every_house_resident_wears_a_coat_of_her_own_pack_cat() {
        for (cat, &coat) in HOUSE_COATS.iter().enumerate() {
            assert!(coat < crate::coat::COATS.len());
            assert_eq!(tint_for(coat).cat, cat);
        }
    }

    #[test]
    fn night_dims_the_fur_and_a_standing_cat_casts_a_shadow() {
        let sp = Sprites::for_coat(2).unwrap();
        let (mut day, mut night) = (Vec::new(), Vec::new());
        let (w, h, foot) = compose_lit(sp.frame(Clip::Sitting, 0), 1, false, 0, Light::at(12.0, false), &mut day);
        let mut plain = Vec::new();
        assert_eq!(compose(sp.frame(Clip::Sitting, 0), 1, false, 0, &mut plain), (w, h, foot));
        assert_eq!(day, plain, "by day the colours are the pack's");
        compose_lit(sp.frame(Clip::Sitting, 0), 1, false, 0, Light::at(23.0, false), &mut night);
        let sum = |v: &[u8]| v.chunks_exact(4).map(|p| u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2])).sum::<u32>();
        assert!(sum(&night) < sum(&day) / 2);
        let mut shaded = Vec::new();
        let (w, _, foot) = compose_lit(sp.frame(Clip::Sitting, 0), 1, false, 0, Light::at(12.0, true), &mut shaded);
        let a = shaded[((foot.1 + 1) as usize * w + foot.0 as usize) * 4 + 3];
        assert!(a > 0 && a < 128, "a faint shadow below her feet: {a}");
    }

    #[test]
    fn composing_keeps_the_feet_on_the_point() {
        let sp = Sprites::load(tint_for(0)).unwrap();
        let mut out = Vec::new();
        for left in [false, true] {
            let (w, h, foot) = compose(sp.frame(Clip::Idle, 0), 3, left, 0, &mut out);
            assert!(w > 0 && h > 0 && foot.0 >= 0 && foot.1 >= 0 && foot.0 <= w as i32 && foot.1 <= h as i32);
        }
    }
}
