//! Pixel-art look: the strips of LuizMelo's Pet Cats Pack (CC0, `assets/petcats`), played
//! according to what she does. The simulation (where she is, what she wants, how fast she
//! goes) stays the same; only the picture comes from the pack. Every coat picks one of the
//! six pack cats and shifts its colours a little.

use crate::anim::Gait;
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
}

const CLIPS: usize = 12;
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

pub struct Frame {
    /// Straight RGBA, 50×50.
    pub px: Vec<u8>,
}

pub struct Sprites {
    clips: Vec<Vec<Frame>>,
}

impl Sprites {
    pub fn load(tint: Tint) -> Result<Sprites, String> {
        let strips = &PACK[tint.cat.min(5)];
        let mut clips = Vec::with_capacity(CLIPS);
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
                        let c = shift([s[0], s[1], s[2]], &tint);
                        out[(y * CELL + x) * 4..][..4].copy_from_slice(&[c[0], c[1], c[2], 255]);
                    }
                }
                frames.push(Frame { px: out });
            }
            clips.push(frames);
        }
        Ok(Sprites { clips })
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
}

/// How a frame is laid down: turned a quarter (+1 clockwise, −1 the other way) and mirrored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pick {
    pub clip: Clip,
    pub frame: usize,
    pub turn: i8,
}

#[derive(Default)]
pub struct Animator {
    clip: Option<Clip>,
    t: f32,
    /// Lying down (+) or getting up (−): the lie-down strip played forward or backward.
    laying: f32,
    lying: bool,
    meow: f32,
    groom_round: u32,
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
        let lie_now = s.posture == Posture::Lie && !s.air && s.climb.is_none() && !s.held && s.speed < 4.0;
        if lie_now != self.lying {
            self.lying = lie_now;
            self.laying = if lie_now { 0.0001 } else { -0.0001 };
        }
        let (clip, frame, turn) = if s.held {
            // Dangling by the scruff: the idle cat turned head up.
            (Clip::Idle, 0, -1)
        } else if let Some(up) = s.climb {
            let (c, f) = pick(Clip::Walk, 10.0, self.t);
            (c, f, if up { -1 } else { 1 })
        } else if s.air {
            // The stretched-out frame of the run.
            (Clip::Run, 3, 0)
        } else if s.speed > 4.0 {
            if matches!(s.gait, Gait::Trot | Gait::Run) {
                let (c, f) = pick(Clip::Run, (s.speed / 4.5).clamp(9.0, 18.0), self.t);
                (c, f, 0)
            } else {
                let (c, f) = pick(Clip::Walk, (s.speed / 2.6).clamp(5.0, 12.0), self.t);
                (c, f, 0)
            }
        } else if self.laying != 0.0 && self.laying.abs() * 12.0 < sp.len(Clip::Laying) as f32 {
            let n = sp.len(Clip::Laying);
            let i = (self.laying.abs() * 12.0) as usize;
            self.laying += dt * self.laying.signum();
            (Clip::Laying, if self.laying > 0.0 { i } else { n - 1 - i.min(n - 1) }, 0)
        } else if self.meow > 0.0 {
            let (c, f) = pick(Clip::Meow, 9.0, 0.55 - self.meow);
            (c, f, 0)
        } else if let Some((clip, fps)) = match s.kind {
            Kind::Rake | Kind::BunnyKick | Kind::RollInvite => Some((Clip::Stretching, 8.0)),
            Kind::EarScratch | Kind::Shake => Some((Clip::Itch, 9.0)),
            Kind::Sneeze | Kind::Bunt => Some((Clip::Meow, 6.0)),
            Kind::NoseLick => Some((Clip::Lick1, 7.0)),
            Kind::TailChase => Some((Clip::Run, 9.0)),
            Kind::Peek => Some((Clip::Idle, 4.0)),
            // No yawn picture: the open-mouthed meow is the closest. The mote hunt is the idle head-turning.
            Kind::Yawn => Some((Clip::Meow, 4.0)),
            Kind::Mote => Some((Clip::Idle, 6.0)),
            Kind::Wiggle | Kind::Tap => Some((Clip::Idle, 6.0)),
            Kind::Scoot => Some((Clip::Itch, 6.0)),
            _ => None,
        } {
            let (clip, frame) = pick(clip, fps, self.t);
            let turn = if s.kind == Kind::Peek { -1 } else { 0 };
            (clip, frame, turn)
        } else {
            match s.posture {
                Posture::Lie if s.deep => (Clip::Sleep2, 0, 0),
                Posture::Lie if s.asleep => {
                    // Breathing: the two sleeping pictures, slowly.
                    (if (self.t * 0.8) as u32 % 2 == 0 { Clip::Sleep1 } else { Clip::Sleep2 }, 0, 0)
                }
                Posture::Lie => (Clip::Laying, sp.len(Clip::Laying) - 1, 0),
                Posture::Stretch => {
                    let n = sp.len(Clip::Stretching);
                    (Clip::Stretching, ((self.t * 9.0) as usize).min(n - 1), 0)
                }
                Posture::Sit if s.kind == Kind::Groom => {
                    // Rounds of licking, now and then a scratch behind the ear.
                    let round = (self.t / 2.2) as u32;
                    if round != self.groom_round {
                        self.groom_round = round;
                    }
                    let clip = match round % 4 {
                        0 | 2 => Clip::Lick1,
                        1 => Clip::Lick2,
                        _ => Clip::Itch,
                    };
                    let (c, f) = pick(clip, 8.0, self.t);
                    (c, f, 0)
                }
                Posture::Sit => (Clip::Sitting, 0, 0),
                Posture::Stand if s.kind == Kind::Scratch => {
                    // Up against the post: the stretching strip, over and over.
                    let (c, f) = pick(Clip::Stretching, 5.0, self.t);
                    (c, f, 0)
                }
                Posture::Stand => {
                    let (c, f) = pick(Clip::Idle, 7.0, self.t);
                    (c, f, 0)
                }
            }
        };
        if self.clip != Some(clip) {
            self.clip = Some(clip);
            if !matches!(clip, Clip::Walk | Clip::Run | Clip::Sleep1 | Clip::Sleep2 | Clip::Lick1 | Clip::Lick2 | Clip::Itch) {
                self.t = 0.0;
            }
        }
        self.t += dt;
        Pick { clip, frame, turn }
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

/// Lay a frame into `out` (premultiplied BGRA, as the window wants it), `zoom` times enlarged
/// without smoothing, mirrored when she faces left and turned as `turn` says. Returns the
/// image size and where the foot point ended up in it.
pub fn compose(f: &Frame, zoom: usize, left: bool, turn: i8, out: &mut Vec<u8>) -> (usize, usize, (i32, i32)) {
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
    let (cw, ch) = ((x1 - x0 + 1) as usize, (y1 - y0 + 1) as usize);
    let (w, h) = (cw * zoom, ch * zoom);
    out.clear();
    out.resize(w * h * 4, 0);
    for y in 0..ch {
        for x in 0..cw {
            let (sx, sy) = src(x as i32 + x0, y as i32 + y0);
            let p = &f.px[((sy * n + sx) * 4) as usize..][..4];
            if p[3] == 0 {
                continue;
            }
            let bgra = [p[2], p[1], p[0], 255];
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
    fn composing_keeps_the_feet_on_the_point() {
        let sp = Sprites::load(tint_for(0)).unwrap();
        let mut out = Vec::new();
        for left in [false, true] {
            let (w, h, foot) = compose(sp.frame(Clip::Idle, 0), 3, left, 0, &mut out);
            assert!(w > 0 && h > 0 && foot.0 >= 0 && foot.1 >= 0 && foot.0 <= w as i32 && foot.1 <= h as i32);
        }
    }
}
