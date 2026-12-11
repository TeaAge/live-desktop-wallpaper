//! Bouncing logo: the idle screen of old DVD players, redrawn. An original logo (the word
//! WINDMILL in bold rounded italics over a small windmill rotor) drifts diagonally over a black
//! screen, bounces off the edges, changes colour at every bounce and, now and then, hits a corner
//! exactly, which is celebrated with a flash, ripples and sparks and counted in a small number in
//! the lower right.
//!
//! The file has three parts:
//! * the **motion** ([`Bouncer`]): exact, event-based reflection in device pixels (f64), so the
//!   path does not depend on the frame rate and every bounce happens at its exact moment. Two
//!   walls hit within [`CORNER_PX`] of each other are a corner, and the logo is set exactly into
//!   it;
//! * the **corner planner** ([`plan_corner`]): left alone, a corner would come about once an hour
//!   or two on a full HD screen. After a random wait (uniform between [`CORNER_WAIT`], so the
//!   corner comes five minutes to two hours after the start or after the last corner), the
//!   planner looks at the next wall hits at each bounce and picks one that a tiny change of the angle (at most
//!   [`MAX_NUDGE`] of one speed component, invisible) turns into an exact corner. Natural corners
//!   still count, and the wait is random, so it is never on a fixed schedule;
//! * the **drawing**: the logo is vector geometry (antialiased lines, discs and polygons of
//!   `mesh.rs`) rebuilt every frame at the exact sub-pixel position and size, so it stays crisp at
//!   any resolution. A soft glow of additive sprites follows the letters.
//!
//! The scene only uses the renderer calls of the Linux shim (`linux/shared/`), so it is compiled
//! there unchanged. It makes no sound.

use std::f32::consts::TAU;
use std::rc::Rc;
use std::time::Instant;

use windmill_core::rng::Rng;

use crate::gpu::Gpu;
use crate::mesh::{premul, Color, Composite, Mesh, Vertex};
use crate::scene::{Area, Ctx, Pace, Scene};

// ---- motion ---------------------------------------------------------------------------------------

/// Two walls hit within this many pixels of travel of each other count as a corner.
pub const CORNER_PX: f64 = 1.0;

/// The logo's top-left corner moving in the free range of the screen (screen size minus logo
/// size), in device pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Bouncer {
    pub range: [f64; 2],
    pub pos: [f64; 2],
    pub vel: [f64; 2],
}

/// What happened at a wall.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// One wall: 0 = left or right, 1 = top or bottom.
    Edge { axis: usize },
    /// Both at once.
    Corner { right: bool, bottom: bool },
}

impl Bouncer {
    /// Seconds until the wall ahead on `axis` is reached.
    pub fn time_to_wall(&self, axis: usize) -> f64 {
        let v = self.vel[axis];
        if v > 0.0 {
            (self.range[axis] - self.pos[axis]).max(0.0) / v
        } else if v < 0.0 {
            self.pos[axis].max(0.0) / -v
        } else {
            f64::INFINITY
        }
    }

    fn reflect(&mut self, axis: usize) {
        self.pos[axis] = if self.vel[axis] > 0.0 { self.range[axis] } else { 0.0 };
        self.vel[axis] = -self.vel[axis];
    }

    /// Move on by at most `dt` seconds, stopping at the next wall. Returns the time used and
    /// the hit, if one was reached.
    pub fn advance(&mut self, dt: f64) -> (f64, Option<Hit>) {
        let t = [self.time_to_wall(0), self.time_to_wall(1)];
        let first = if t[0] <= t[1] { 0 } else { 1 };
        let used = if t[first] <= dt { t[first] } else { dt };
        for axis in 0..2 {
            self.pos[axis] = (self.pos[axis] + self.vel[axis] * used).clamp(0.0, self.range[axis]);
        }
        if t[first] > dt {
            return (dt, None);
        }
        let other = 1 - first;
        // NaN (the other axis stands still) is no corner.
        let corner = (t[other] - used) * self.vel[other].abs() <= CORNER_PX;
        self.reflect(first);
        if corner {
            self.reflect(other);
            return (used, Some(Hit::Corner { right: self.vel[0] < 0.0, bottom: self.vel[1] < 0.0 }));
        }
        (used, Some(Hit::Edge { axis: first }))
    }

    /// Move on by `dt` seconds and list the hits with the time into the step they happened at.
    #[cfg(test)]
    pub fn step(&mut self, dt: f64) -> Vec<(f64, Hit)> {
        let (mut done, mut hits) = (0.0, Vec::new());
        for _ in 0..64 {
            if done >= dt {
                break;
            }
            let (used, hit) = self.advance(dt - done);
            done += used;
            if let Some(h) = hit {
                hits.push((done, h));
            }
        }
        hits
    }
}

/// The random wait in seconds before the planner starts to aim at the next corner. The aimed
/// corner then comes within about a minute and a half, so the corner arrives between five
/// minutes and two hours after the start or after the previous corner (natural corners
/// included, which restart the wait).
pub const CORNER_WAIT: (f64, f64) = (300.0, 7080.0);

/// The largest change of one speed component the planner makes (3.5 %, about one degree).
pub const MAX_NUDGE: f64 = 0.035;
/// The angle stays between these ratios of vertical to horizontal speed (30 to 60 degrees).
const RATIO: [f64; 2] = [0.577, 1.732];

/// A way to reach an exact corner: give `axis` the speed `speed` (keeping its direction), and
/// the corner comes `after` seconds from now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    pub axis: usize,
    pub speed: f64,
    pub after: f64,
}

/// The ways to turn one of the next `hits` wall hits of either axis into an exact corner by
/// changing the other axis' speed by at most `max_nudge`, at least a second from now.
pub fn plan_corner(b: &Bouncer, max_nudge: f64, hits: usize) -> Vec<Plan> {
    let mut plans = Vec::new();
    for keep in 0..2 {
        let adj = 1 - keep;
        let (vk, va) = (b.vel[keep].abs(), b.vel[adj].abs());
        if vk <= 0.0 || va <= 0.0 || b.range[0] <= 0.0 || b.range[1] <= 0.0 {
            continue;
        }
        let first = b.time_to_wall(keep);
        let period = b.range[keep] / vk;
        // Distance on the adjusted axis to its wall ahead; after that one every `range` more.
        let d0 = b.time_to_wall(adj) * va;
        for k in 0..hits {
            let after = first + k as f64 * period;
            if after < 1.0 {
                continue;
            }
            let m = ((va * after - d0) / b.range[adj]).round().max(0.0);
            let speed = (d0 + m * b.range[adj]) / after;
            let ratio = if adj == 1 { speed / vk } else { vk / speed };
            if (speed / va - 1.0).abs() <= max_nudge && (RATIO[0]..=RATIO[1]).contains(&ratio) {
                plans.push(Plan { axis: adj, speed, after });
            }
        }
    }
    plans
}

// ---- colours --------------------------------------------------------------------------------------

/// Saturated colours of about the same brightness, straight RGB.
pub const PALETTE: [[f32; 3]; 8] = [
    [0.22, 0.56, 1.00], // azure
    [1.00, 0.27, 0.36], // coral red
    [1.00, 0.76, 0.16], // amber
    [0.24, 0.92, 0.50], // spring green
    [0.70, 0.38, 1.00], // violet
    [0.16, 0.88, 0.95], // cyan
    [1.00, 0.50, 0.14], // orange
    [1.00, 0.38, 0.78], // pink
];

/// The next colour: never one of the last two, so it neither repeats nor flips back and forth.
pub fn next_colour(rng: &mut Rng, recent: [usize; 2]) -> usize {
    let free: Vec<usize> = (0..PALETTE.len()).filter(|i| !recent.contains(i)).collect();
    free[rng.below(free.len())]
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn rgba(c: [f32; 3], a: f32) -> Color {
    [c[0], c[1], c[2], a]
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

// ---- lettering ------------------------------------------------------------------------------------

type Pt = (f32, f32);

/// A letter of the stroke font: polylines in a box one unit high (y down), `width` wide.
pub struct Glyph {
    pub width: f32,
    pub strokes: Vec<Vec<Pt>>,
}

/// Points on a circle around `c`, from `a0` to `a1` degrees (0 = right, 90 = down).
fn arc(c: Pt, r: f32, a0: f32, a1: f32, n: usize) -> Vec<Pt> {
    (0..=n)
        .map(|i| {
            let a = (a0 + (a1 - a0) * i as f32 / n as f32).to_radians();
            (c.0 + r * a.cos(), c.1 + r * a.sin())
        })
        .collect()
}

fn bezier(p0: Pt, p1: Pt, p2: Pt, n: usize) -> Vec<Pt> {
    (0..=n)
        .map(|i| {
            let t = i as f32 / n as f32;
            let u = 1.0 - t;
            (u * u * p0.0 + 2.0 * u * t * p1.0 + t * t * p2.0, u * u * p0.1 + 2.0 * u * t * p1.1 + t * t * p2.1)
        })
        .collect()
}

fn joined(parts: &[Vec<Pt>]) -> Vec<Pt> {
    parts.iter().flatten().copied().collect()
}

/// The letters of the logo, the digits of the counter and `<` for the corner mark.
pub fn glyph(c: char) -> Option<Glyph> {
    let g = |width: f32, strokes: Vec<Vec<Pt>>| Some(Glyph { width, strokes });
    match c {
        'W' => g(1.15, vec![vec![(0.0, 0.0), (0.27, 1.0), (0.575, 0.32), (0.88, 1.0), (1.15, 0.0)]]),
        'I' => g(0.0, vec![vec![(0.0, 0.0), (0.0, 1.0)]]),
        'N' => g(0.72, vec![vec![(0.0, 1.0), (0.0, 0.0), (0.72, 1.0), (0.72, 0.0)]]),
        'D' => g(0.74, vec![joined(&[vec![(0.0, 1.0), (0.0, 0.0)], arc((0.24, 0.5), 0.5, 270.0, 450.0, 28), vec![(0.0, 1.0)]])]),
        'M' => g(0.9, vec![vec![(0.0, 1.0), (0.0, 0.0), (0.45, 0.62), (0.9, 0.0), (0.9, 1.0)]]),
        'L' => g(0.56, vec![vec![(0.0, 0.0), (0.0, 1.0), (0.56, 1.0)]]),
        '0' => g(0.6, vec![joined(&[arc((0.3, 0.3), 0.3, 180.0, 360.0, 14), arc((0.3, 0.7), 0.3, 0.0, 180.0, 14), vec![(0.0, 0.3)]])]),
        '1' => g(0.42, vec![vec![(0.05, 0.22), (0.35, 0.0), (0.35, 1.0)]]),
        '2' => g(0.6, vec![joined(&[arc((0.3, 0.3), 0.3, 195.0, 390.0, 14), vec![(0.0, 1.0), (0.62, 1.0)]])]),
        '3' => g(0.6, vec![joined(&[vec![(0.02, 0.0), (0.6, 0.0), (0.24, 0.41)], arc((0.3, 0.7), 0.3, 258.0, 510.0, 18)])]),
        '4' => g(0.62, vec![vec![(0.46, 1.0), (0.46, 0.0), (0.0, 0.68), (0.62, 0.68)]]),
        '5' => g(0.6, vec![joined(&[vec![(0.58, 0.0), (0.08, 0.0), (0.04, 0.46)], arc((0.3, 0.68), 0.32, 225.0, 510.0, 18)])]),
        '6' => g(0.6, vec![arc((0.3, 0.7), 0.3, 0.0, 360.0, 24), bezier((0.0, 0.7), (0.0, 0.04), (0.5, 0.0), 10)]),
        '7' => g(0.6, vec![vec![(0.0, 0.0), (0.6, 0.0), (0.18, 1.0)]]),
        '8' => g(0.6, vec![arc((0.3, 0.24), 0.24, 0.0, 360.0, 20), arc((0.3, 0.72), 0.28, 0.0, 360.0, 22)]),
        '9' => g(0.6, vec![arc((0.3, 0.3), 0.3, 0.0, 360.0, 24), bezier((0.6, 0.3), (0.6, 0.96), (0.1, 1.0), 10)]),
        '<' => g(0.7, vec![vec![(0.7, 0.15), (0.7, 0.85), (0.0, 0.85)]]),
        _ => None,
    }
}

/// Italic slant: x moves right by this much per unit of height above the baseline.
const SLANT: f32 = 0.2;

/// Polylines of `text` set in the stroke font, slanted; returns them and the advance width.
fn set_text(text: &str, gap: f32) -> (Vec<Vec<Pt>>, f32) {
    let (mut x, mut out) = (0.0, Vec::new());
    for (i, c) in text.chars().enumerate() {
        let Some(g) = glyph(c) else { continue };
        if i > 0 {
            x += gap;
        }
        for s in &g.strokes {
            out.push(s.iter().map(|&(px, py)| (x + px + SLANT * (1.0 - py), py)).collect());
        }
        x += g.width;
    }
    (out, x)
}

/// A polyline with round caps and joins, `r` half its width.
pub struct Stroke {
    pub pts: Vec<Pt>,
    pub r: f32,
}

/// The logo in its own units (the letters are one unit high), its top-left ink at (0, 0).
pub struct Logo {
    pub strokes: Vec<Stroke>,
    /// Centre and radius of the windmill rotor under the word.
    pub rotor: Pt,
    pub rotor_r: f32,
    /// Size of the ink.
    pub size: Pt,
    /// Where the glow sprites sit.
    pub glow: Vec<Pt>,
}

const LETTER_R: f32 = 0.1;
const BAR_R: f32 = 0.045;
const ROTOR_R: f32 = 0.46;
/// Width of a sail at its tip, as a share of the rotor radius.
const SAIL: f32 = 0.3;

/// Distance of the sail tips from the rotor centre.
fn rotor_reach() -> f32 {
    ROTOR_R * (1.0 + SAIL * SAIL).sqrt()
}

impl Logo {
    pub fn new() -> Logo {
        let (word, _) = set_text("WINDMILL", 0.32);
        let mut strokes: Vec<Stroke> = word.into_iter().map(|pts| Stroke { pts, r: LETTER_R }).collect();
        let ink = |strokes: &[Stroke]| {
            strokes.iter().flat_map(|s| s.pts.iter().map(move |p| (p.0 - s.r, p.1 - s.r, p.0 + s.r, p.1 + s.r))).fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
        };
        let word = ink(&strokes);
        // The ornament: the rotor in the middle under the word, a thin bar on either side.
        let cx = (word.0 + word.2) / 2.0;
        let cy = word.3 + 0.16 + rotor_reach();
        let tip = rotor_reach();
        strokes.push(Stroke { pts: vec![(word.0 + 0.55, cy), (cx - tip - 0.24, cy)], r: BAR_R });
        strokes.push(Stroke { pts: vec![(cx + tip + 0.24, cy), (word.2 - 0.55, cy)], r: BAR_R });
        let all = ink(&strokes);
        let (x0, y0) = (all.0, all.1);
        let (x1, y1) = (all.2, all.3.max(cy + tip));
        for s in &mut strokes {
            for p in &mut s.pts {
                *p = (p.0 - x0, p.1 - y0);
            }
        }
        let rotor = (cx - x0, cy - y0);
        // Glow sprites every 0.3 units along the strokes, and one on the rotor.
        let mut glow = vec![rotor];
        for s in &strokes {
            for w in s.pts.windows(2) {
                let len = (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1);
                let n = (len / 0.3).ceil().max(1.0) as usize;
                for i in 0..n {
                    let t = i as f32 / n as f32;
                    glow.push((w[0].0 + (w[1].0 - w[0].0) * t, w[0].1 + (w[1].1 - w[0].1) * t));
                }
            }
            glow.extend(s.pts.last());
        }
        Logo { strokes, rotor, rotor_r: ROTOR_R, size: (x1 - x0, y1 - y0), glow }
    }
}

// ---- drawing helpers ------------------------------------------------------------------------------

/// A polyline with round caps and joins: antialiased lines plus a disc at every point.
fn stroke(m: &mut Mesh, pts: &[Pt], width: f32, c: Color) {
    for w in pts.windows(2) {
        m.line(w[0].0, w[0].1, w[1].0, w[1].1, width, c);
    }
    if width >= 1.0 {
        for p in pts {
            m.disc(p.0, p.1, width / 2.0, c);
        }
    }
}

/// An antialiased convex polygon (either winding), edges feathered over one device pixel.
fn polygon(m: &mut Mesh, pts: &[Pt], c: Color) {
    let n = pts.len();
    if n < 3 {
        return;
    }
    let area: f32 = (0..n).map(|i| pts[i].0 * pts[(i + 1) % n].1 - pts[(i + 1) % n].0 * pts[i].1).sum();
    let sign = if area >= 0.0 { 1.0 } else { -1.0 };
    let normal = |a: Pt, b: Pt| {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let l = dx.hypot(dy).max(1e-6);
        (sign * dy / l, -sign * dx / l)
    };
    // Each point moved half a pixel in and out along the mitre of its two edges.
    let (mut inner, mut outer) = (Vec::with_capacity(n), Vec::with_capacity(n));
    for i in 0..n {
        let (p, prev, next) = (pts[i], pts[(i + n - 1) % n], pts[(i + 1) % n]);
        let (a, b) = (normal(prev, p), normal(p, next));
        let d = (1.0 + a.0 * b.0 + a.1 * b.1).max(0.25);
        let miter = ((a.0 + b.0) / d * 0.5, (a.1 + b.1) / d * 0.5);
        inner.push((p.0 - miter.0, p.1 - miter.1));
        outer.push((p.0 + miter.0, p.1 + miter.1));
    }
    let (solid, clear) = (premul(c), [0u8; 4]);
    let v = |m: &mut Mesh, p: Pt, rgba: [u8; 4]| m.verts.push(Vertex { x: p.0, y: p.1, u: 0.5, v: 0.5, rgba });
    for i in 1..n - 1 {
        v(m, inner[0], solid);
        v(m, inner[i], solid);
        v(m, inner[i + 1], solid);
    }
    for i in 0..n {
        let j = (i + 1) % n;
        for (p, col) in [(inner[i], solid), (inner[j], solid), (outer[j], clear), (inner[i], solid), (outer[j], clear), (outer[i], clear)] {
            v(m, p, col);
        }
    }
}

// ---- the scene ------------------------------------------------------------------------------------

/// A spark of the corner burst.
struct Spark {
    dir: Pt,
    speed: f32,
    size: f32,
    colour: usize,
}

/// The celebration of a corner hit.
struct Burst {
    start: f64,
    right: bool,
    bottom: bool,
    colour: usize,
    sparks: Vec<Spark>,
}

const BURST_SECONDS: f64 = 2.8;

/// How the counter lights up after a hit and fades back.
const COUNTER_GLOW_SECONDS: f64 = 4.0;

pub struct Dvd {
    logo: Logo,
    /// Device pixels per logo unit.
    k: f32,
    size: (u32, u32),
    scale: f32,
    bouncer: Bouncer,
    rng: Rng,
    /// The colour now, the one before (for the short crossfade) and when it changed.
    colour: usize,
    previous: usize,
    changed: f64,
    /// Scene time in seconds; only runs while playing.
    clock: f64,
    last: Option<Instant>,
    playing: bool,
    /// The last bounce, for a short lift of the glow.
    bounced: f64,
    /// From then on the planner may aim at a corner; and the time of an aimed corner.
    next_aim: f64,
    aimed: Option<f64>,
    corners: u32,
    burst: Option<Burst>,
    rotor_angle: f32,
    rotor_spin: f32,
    back: Mesh,
    halo: Mesh,
    text: Mesh,
    ink: Mesh,
    fx: Mesh,
    sparks: Mesh,
}

impl Dvd {
    pub fn new(area: Area) -> Dvd {
        Dvd::with_seed(area.w, area.h, area.scale, crate::scenes::windmill::random_seed())
    }

    pub fn with_seed(w: u32, h: u32, scale: f32, seed: u64) -> Dvd {
        let mut rng = Rng::new(seed);
        let colour = rng.below(PALETTE.len());
        let first_aim = rng.range(CORNER_WAIT.0, CORNER_WAIT.1);
        let mut d = Dvd {
            logo: Logo::new(),
            k: 1.0,
            size: (0, 0),
            scale,
            bouncer: Bouncer { range: [0.0; 2], pos: [0.0; 2], vel: [0.0; 2] },
            rng,
            colour,
            previous: colour,
            changed: -1.0,
            clock: 0.0,
            last: None,
            playing: true,
            bounced: -10.0,
            next_aim: first_aim,
            aimed: None,
            corners: 0,
            burst: None,
            rotor_angle: 0.0,
            rotor_spin: 0.0,
            back: Mesh::with_px(1.0),
            halo: Mesh::with_px(1.0),
            text: Mesh::with_px(1.0),
            ink: Mesh::with_px(1.0),
            fx: Mesh::with_px(1.0),
            sparks: Mesh::with_px(1.0),
        };
        d.layout(w, h, scale);
        d
    }

    /// Logo size, free range and speed for a screen of `w` x `h`; the logo keeps its relative
    /// place and direction.
    fn layout(&mut self, w: u32, h: u32, scale: f32) {
        self.scale = scale;
        if (w, h) == self.size {
            return;
        }
        let first = self.size == (0, 0);
        self.size = (w, h);
        let (wf, hf) = (w.max(1) as f64, h.max(1) as f64);
        let (lw, lh) = (self.logo.size.0 as f64, self.logo.size.1 as f64);
        // About a quarter of the width, less on very wide or flat screens.
        let width = (wf * 0.26).min(hf * 0.21 * lw / lh);
        self.k = (width / lw) as f32;
        let range = [(wf - width).max(1.0), (hf - lh * width / lw).max(1.0)];
        let speed = self.speed();
        let b = &mut self.bouncer;
        if first {
            let angle = self.rng.range(35.0, 55.0).to_radians();
            let sx = if self.rng.below(2) == 0 { 1.0 } else { -1.0 };
            let sy = if self.rng.below(2) == 0 { 1.0 } else { -1.0 };
            b.vel = [sx * speed * angle.cos(), sy * speed * angle.sin()];
            b.pos = [self.rng.range(0.1, 0.9) * range[0], self.rng.range(0.1, 0.9) * range[1]];
        } else {
            let old = b.vel[0].hypot(b.vel[1]).max(1e-9);
            b.vel = [b.vel[0] / old * speed, b.vel[1] / old * speed];
            b.pos = [b.pos[0] / b.range[0].max(1.0) * range[0], b.pos[1] / b.range[1].max(1.0) * range[1]];
            // An aimed corner is lost with the old sizes: aim again soon.
            if self.aimed.take().is_some() {
                self.next_aim = self.clock;
            }
        }
        b.range = range;
    }

    /// The nominal speed, for putting the velocity back after a corner.
    fn speed(&self) -> f64 {
        0.14 * (self.size.0.max(1) as f64).min(self.size.1.max(1) as f64)
    }

    /// Run the motion for `dt` seconds.
    pub fn update(&mut self, dt: f32) {
        let mut left = dt.max(0.0) as f64;
        for _ in 0..64 {
            if left <= 0.0 {
                break;
            }
            let (used, hit) = self.bouncer.advance(left);
            left -= used;
            self.clock += used;
            if let Some(hit) = hit {
                self.hit(hit);
            }
        }
        self.clock += left.max(0.0);
        if self.aimed.is_some_and(|t| self.clock > t + 1.0) {
            self.aimed = None;
            self.next_aim = self.clock;
        }
        // The rotor turns slowly, and fast for a moment after a corner.
        self.rotor_spin *= (-dt * 0.9).exp();
        self.rotor_angle = (self.rotor_angle + dt * (0.55 + self.rotor_spin)) % TAU;
        if self.burst.as_ref().is_some_and(|b| self.clock - b.start > BURST_SECONDS) {
            self.burst = None;
        }
    }

    fn hit(&mut self, hit: Hit) {
        self.bounced = self.clock;
        let recent = [self.colour, self.previous];
        self.previous = self.colour;
        self.colour = next_colour(&mut self.rng, recent);
        self.changed = self.clock;
        match hit {
            Hit::Corner { right, bottom } => {
                self.corners += 1;
                self.aimed = None;
                self.next_aim = self.clock + self.rng.range(CORNER_WAIT.0, CORNER_WAIT.1);
                // A fresh start out of the corner: back to the nominal speed, same angle.
                let speed = self.speed();
                let b = &mut self.bouncer;
                let old = b.vel[0].hypot(b.vel[1]).max(1e-9);
                b.vel = [b.vel[0] / old * speed, b.vel[1] / old * speed];
                self.rotor_spin = 9.0;
                let sparks = (0..30)
                    .map(|_| {
                        let a = self.rng.range(0.04, 0.96) as f32 * TAU / 4.0;
                        let (sx, sy) = (if right { -1.0 } else { 1.0 }, if bottom { -1.0 } else { 1.0 });
                        Spark {
                            dir: (sx * a.cos(), sy * a.sin()),
                            speed: self.rng.range(0.25, 0.75) as f32,
                            size: self.rng.range(0.6, 1.4) as f32,
                            colour: self.rng.below(PALETTE.len()),
                        }
                    })
                    .collect();
                self.burst = Some(Burst { start: self.clock, right, bottom, colour: self.colour, sparks });
            }
            Hit::Edge { .. } => {
                if self.aimed.is_none() && self.clock >= self.next_aim {
                    let plans = plan_corner(&self.bouncer, MAX_NUDGE, 6);
                    if !plans.is_empty() {
                        let p = plans[self.rng.below(plans.len())];
                        let v = &mut self.bouncer.vel[p.axis];
                        *v = v.signum() * p.speed;
                        self.aimed = Some(self.clock + p.after);
                    }
                }
            }
        }
    }

    /// The logo colour now: a short crossfade after a change, white-lifted right after a corner.
    fn shown_colour(&self) -> [f32; 3] {
        let f = smooth(((self.clock - self.changed) / 0.22) as f32);
        let c = mix(PALETTE[self.previous], PALETTE[self.colour], f);
        let lift = self.burst.as_ref().map_or(0.0, |b| (1.0 - (self.clock - b.start) as f32 / 0.9).max(0.0).powi(2) * 0.5);
        mix(c, [1.0, 1.0, 1.0], lift)
    }

    fn build(&mut self, w: f32, h: f32) {
        for m in [&mut self.back, &mut self.halo, &mut self.text, &mut self.ink, &mut self.fx, &mut self.sparks] {
            m.clear();
        }
        self.back.rect(0.0, 0.0, w, h, [0.0, 0.0, 0.0, 1.0], [0.0, 0.0, 0.0, 1.0]);
        let colour = self.shown_colour();
        let k = self.k;
        let (ox, oy) = (self.bouncer.pos[0] as f32, self.bouncer.pos[1] as f32);
        let at = |p: Pt| (ox + p.0 * k, oy + p.1 * k);

        // Glow: a wide faint halo and soft sprites along the letters, a little brighter after a
        // bounce.
        let since = (self.clock - self.bounced) as f32;
        let glow = 1.0 + 0.35 * (-since / 0.35).exp();
        let (lw, lh) = (self.logo.size.0 * k, self.logo.size.1 * k);
        self.halo.sprite(ox + lw / 2.0, oy + lh / 2.0, lw * 0.7, rgba(colour, 0.06 * glow));
        for &p in &self.logo.glow {
            let (x, y) = at(p);
            self.halo.sprite(x, y, 0.9 * k, rgba(colour, 0.032 * glow));
        }

        // The logo itself.
        let c = rgba(colour, 1.0);
        for s in &self.logo.strokes {
            let pts: Vec<Pt> = s.pts.iter().map(|&p| at(p)).collect();
            stroke(&mut self.ink, &pts, 2.0 * s.r * k, c);
        }
        let (rx, ry) = at(self.logo.rotor);
        let r = self.logo.rotor_r * k;
        for i in 0..4 {
            let a = self.rotor_angle + i as f32 * TAU / 4.0;
            let (d, n) = ((a.cos(), a.sin()), (-a.sin(), a.cos()));
            let p = |along: f32, side: f32| (rx + (d.0 * along + n.0 * side) * r, ry + (d.1 * along + n.1 * side) * r);
            // The stock, and the sail on one side of it.
            self.ink.line(rx, ry, p(1.0, 0.0).0, p(1.0, 0.0).1, 0.12 * r, c);
            polygon(&mut self.ink, &[p(0.24, 0.03), p(1.0, 0.03), p(1.0, SAIL), p(0.24, 0.14)], c);
        }
        self.ink.disc(rx, ry, 0.2 * r, c);
        self.ink.disc(rx, ry, 0.08 * r, [0.0, 0.0, 0.0, 1.0]);

        self.build_counter(w, h);
        self.build_burst(w, h);
    }

    /// The number of corners, small and dim in the lower right; it lights up after a hit.
    fn build_counter(&mut self, w: f32, h: f32) {
        if self.corners == 0 {
            return;
        }
        let size = (h * 0.013).max(9.0 * self.scale).min(h * 0.05);
        let margin = (size * 1.6).max(6.0);
        let (strokes, width) = set_text(&format!("<{}", self.corners), 0.26);
        let fresh = self.burst.as_ref().map_or(f64::MAX, |b| self.clock - b.start);
        let lit = (1.0 - (fresh / COUNTER_GLOW_SECONDS) as f32).clamp(0.0, 1.0);
        let base = [0.62, 0.64, 0.70];
        let hue = self.burst.as_ref().map_or(base, |b| PALETTE[b.colour]);
        let c = rgba(mix(base, hue, lit), 0.26 + 0.6 * lit * lit);
        let (x0, y0) = (w - margin - (width + SLANT) * size, h - margin - size);
        for s in &strokes {
            let pts: Vec<Pt> = s.iter().map(|&(x, y)| (x0 + x * size, y0 + y * size)).collect();
            stroke(&mut self.text, &pts, (0.12 * size).max(1.0), c);
        }
    }

    /// Flash, ripples and sparks out of the corner that was hit.
    fn build_burst(&mut self, w: f32, h: f32) {
        let Some(b) = &self.burst else { return };
        let age = (self.clock - b.start) as f32;
        let (cx, cy) = (if b.right { w } else { 0.0 }, if b.bottom { h } else { 0.0 });
        let span = w.min(h);
        let flash = (1.0 - age / 1.2).max(0.0);
        let tint = mix(PALETTE[b.colour], [1.0, 1.0, 1.0], 0.5);
        // A third of a pixel off the corner: the software rasterizer would draw the sprite's
        // diagonal seam twice where it runs exactly through pixel centres.
        self.sparks.sprite(cx + 0.33, cy, span * (0.35 + 0.25 * (1.0 - flash)), rgba(tint, 0.8 * flash * flash));
        for i in 0..3 {
            let t = (age - i as f32 * 0.22) / 1.9;
            if !(0.0..1.0).contains(&t) {
                continue;
            }
            let ease = 1.0 - (1.0 - t).powi(3);
            let fade = (1.0 - t).powf(1.5);
            let width = (2.0 + 5.0 * (1.0 - t)) * self.scale.max(0.5);
            let colour = PALETTE[(b.colour + i + 1) % PALETTE.len()];
            self.fx.ring(cx, cy, 8.0 + ease * span * 0.6, width, rgba(colour, 0.45 * fade));
        }
        for s in &b.sparks {
            // Fast out of the corner, slowing down.
            let drag = 2.2;
            let dist = s.speed * span * (1.0 - (-drag * age).exp()) / drag * 2.0;
            let fade = (1.0 - age / BURST_SECONDS as f32).max(0.0).powi(2);
            let half = s.size * span * 0.015 * (0.6 + 0.4 * fade);
            let (x, y) = (cx + s.dir.0 * dist, cy + s.dir.1 * dist);
            let colour = mix(PALETTE[s.colour], [1.0, 1.0, 1.0], 0.3);
            // Fading in over the first moment, so they do not pile up into a blob in the corner.
            self.sparks.sprite(x, y, half, rgba(colour, fade * smooth(age / 0.15)));
        }
    }
}

impl Scene for Dvd {
    fn title(&self) -> String {
        crate::library::builtin_title("dvd").unwrap_or_default()
    }

    fn pace(&self) -> Pace {
        if self.playing {
            Pace::Vsync(0)
        } else {
            Pace::Idle
        }
    }

    fn set_playing(&mut self, on: bool) {
        self.playing = on;
        if !on {
            self.last = None;
        }
    }

    fn resize(&mut self, w: u32, h: u32, scale: f32) {
        self.layout(w, h, scale);
    }

    fn render(&mut self, ctx: &mut Ctx) -> Result<bool, String> {
        let t = ctx.target;
        self.layout(t.w, t.h, ctx.scale);
        let dt = self.last.map_or(0.0, |l| ctx.now.saturating_duration_since(l).as_secs_f32()).min(0.25);
        self.last = Some(ctx.now);
        if self.playing {
            self.update(dt);
        }
        let (w, h) = (t.w as f32, t.h as f32);
        self.build(w, h);
        let gpu: &Gpu = ctx.gpu;
        let id = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        gpu.begin(&t);
        let mut b = gpu.batch(&t, w, h);
        b.add(&self.back.verts, &gpu.white, Composite::Normal, id);
        b.add(&self.halo.verts, &gpu.flash, Composite::Additive, id);
        b.add(&self.text.verts, &gpu.white, Composite::Normal, id);
        b.add(&self.ink.verts, &gpu.white, Composite::Normal, id);
        b.add(&self.fx.verts, &gpu.white, Composite::Additive, id);
        b.add(&self.sparks.verts, &gpu.flash, Composite::Additive, id);
        b.finish();
        Ok(true)
    }

    fn gpu_changed(&mut self, _gpu: &Rc<Gpu>) -> Result<(), String> {
        // Only meshes, nothing that lived on the old device.
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn corners(hits: &[(f64, Hit)]) -> Vec<(f64, Hit)> {
        hits.iter().copied().filter(|h| matches!(h.1, Hit::Corner { .. })).collect()
    }

    #[test]
    fn it_bounces_off_the_edges_and_finds_a_corner() {
        // 300 x 200 at 100 px/s from the top left: y walls at 2 and 4 s, x wall at 3 s, and both
        // at 6 s (bottom left).
        let mut b = Bouncer { range: [300.0, 200.0], pos: [0.0, 0.0], vel: [100.0, 100.0] };
        let mut hits = Vec::new();
        let mut t = 0.0;
        for _ in 0..390 {
            hits.extend(b.step(1.0 / 60.0).into_iter().map(|(at, h)| (t + at, h)));
            t += 1.0 / 60.0;
        }
        let kinds: Vec<Hit> = hits.iter().map(|h| h.1).collect();
        assert_eq!(kinds, [Hit::Edge { axis: 1 }, Hit::Edge { axis: 0 }, Hit::Edge { axis: 1 }, Hit::Corner { right: false, bottom: true }]);
        for (h, want) in hits.iter().zip([2.0, 3.0, 4.0, 6.0]) {
            assert!((h.0 - want).abs() < 1e-9, "{h:?}");
        }
        // Out of the corner it moves up and right.
        assert!(b.vel[0] > 0.0 && b.vel[1] < 0.0);
        assert!(b.pos.iter().zip(b.range).all(|(&p, r)| (0.0..=r).contains(&p)));
    }

    #[test]
    fn near_corners_count_within_a_pixel_and_land_exactly() {
        for (miss, corner) in [(0.0, true), (0.6, true), (-0.9, true), (1.5, false), (-3.0, false)] {
            // The right wall is reached at 3 s, the bottom one (after the top one at 1 s) `miss`
            // pixels of travel earlier.
            let mut b = Bouncer { range: [300.0, 200.0], pos: [0.0, 100.0 - miss], vel: [100.0, -100.0] };
            let hits = b.step(3.0 + 0.5);
            let first_corner = corners(&hits);
            assert_eq!(!first_corner.is_empty(), corner, "miss {miss}: {hits:?}");
            if corner {
                assert_eq!(first_corner[0].1, Hit::Corner { right: true, bottom: true });
                // It left the corner exactly from (300, 200).
                let gone = 250.0 - f64::max(miss, 0.0);
                assert!((b.pos[0] - gone).abs() < 1e-9 && (b.pos[1] - (gone - 100.0)).abs() < 1e-9, "{:?}", b.pos);
            }
        }
    }

    #[test]
    fn the_path_does_not_depend_on_the_frame_rate() {
        let start = Bouncer { range: [1420.0, 940.0], pos: [313.0, 77.0], vel: [107.3, -98.6] };
        let mut ends = Vec::new();
        for fps in [24.0, 60.0, 144.0, 239.7] {
            let mut b = start.clone();
            let steps = (120.0 * fps) as usize;
            for _ in 0..steps {
                b.step(120.0 / steps as f64);
            }
            ends.push(b);
        }
        for e in &ends[1..] {
            for axis in 0..2 {
                assert!((e.pos[axis] - ends[0].pos[axis]).abs() < 1e-6, "{e:?} vs {:?}", ends[0]);
                assert_eq!(e.vel[axis], ends[0].vel[axis]);
            }
        }
    }

    #[test]
    fn a_plan_leads_into_a_corner_exactly() {
        let mut rng = Rng::new(7);
        let (mut found, mut exact) = (0, 0);
        for _ in 0..200 {
            let range = [rng.range(300.0, 3000.0), rng.range(200.0, 2000.0)];
            let a = rng.range(35.0, 55.0).to_radians();
            let s = rng.range(50.0, 400.0);
            let mut b = Bouncer {
                range,
                pos: [rng.next_f64() * range[0], rng.next_f64() * range[1]],
                vel: [s * a.cos() * if rng.below(2) == 0 { 1.0 } else { -1.0 }, s * a.sin() * if rng.below(2) == 0 { 1.0 } else { -1.0 }],
            };
            let plans = plan_corner(&b, MAX_NUDGE, 6);
            let Some(p) = plans.get(rng.below(plans.len().max(1))).copied() else { continue };
            found += 1;
            let before = b.vel[p.axis].abs();
            assert!((p.speed / before - 1.0).abs() <= MAX_NUDGE && p.after >= 1.0, "{p:?}");
            b.vel[p.axis] = b.vel[p.axis].signum() * p.speed;
            let ratio = b.vel[1].abs() / b.vel[0].abs();
            assert!((RATIO[0]..=RATIO[1]).contains(&ratio), "{ratio}");
            // Frames of varying length up to the moment and a bit after.
            let (mut t, mut hits) = (0.0, Vec::new());
            while t < p.after + 0.5 {
                let dt = rng.range(0.004, 0.04);
                hits.extend(b.step(dt).into_iter().map(|(at, h)| (t + at, h)));
                t += dt;
            }
            // Exactly then, unless a natural near-corner on the way (set into its corner by up to
            // a pixel) moved it by as much.
            let slack = 1e-6 + 2.0 * CORNER_PX / b.vel[0].abs().min(b.vel[1].abs());
            let c = corners(&hits);
            assert!(c.iter().any(|h| (h.0 - p.after).abs() < slack), "no corner at {:.3} s: {hits:?}", p.after);
            exact += (c.len() == 1 && (c[0].0 - p.after).abs() < 1e-6) as usize;
        }
        // Most bounces offer a way into a corner.
        assert!(found > 120, "only {found} of 200 had a plan");
        assert!(exact * 10 > found * 9, "{exact} of {found} exact");
    }

    #[test]
    fn colours_never_repeat_and_all_come_up() {
        let mut rng = Rng::new(3);
        let mut recent = [0, 1];
        let mut seen = [0usize; PALETTE.len()];
        for _ in 0..10_000 {
            let c = next_colour(&mut rng, recent);
            assert!(!recent.contains(&c));
            seen[c] += 1;
            recent = [c, recent[0]];
        }
        assert!(seen.iter().all(|&n| n > 900), "{seen:?}");
        // Saturated and bright: one channel full, one low.
        for c in PALETTE {
            let (lo, hi) = (c.iter().copied().fold(1.0, f32::min), c.iter().copied().fold(0.0, f32::max));
            assert!(hi >= 0.9 && lo <= 0.4, "{c:?}");
        }
    }

    #[test]
    fn the_logo_is_inside_its_box_and_every_glyph_exists() {
        let logo = Logo::new();
        let (w, h) = logo.size;
        assert!((2.5..4.5).contains(&(w / h)), "aspect {}", w / h);
        let eps = 1e-4;
        for s in &logo.strokes {
            for p in &s.pts {
                assert!(p.0 - s.r >= -eps && p.1 - s.r >= -eps && p.0 + s.r <= w + eps && p.1 + s.r <= h + eps, "{p:?}");
            }
        }
        // Some ink touches each side of the box, so the bounce is at the drawn edge.
        let touches = |f: &dyn Fn(Pt, f32) -> f32| logo.strokes.iter().flat_map(|s| s.pts.iter().map(move |&p| f(p, s.r))).fold(f32::MAX, f32::min) < 1e-3;
        assert!(touches(&|p, r| p.0 - r) && touches(&|p, r| p.1 - r) && touches(&|p, r| w - p.0 - r));
        assert!((logo.rotor.1 + rotor_reach() - h).abs() < 1e-4);
        assert!(logo.glow.iter().all(|p| (0.0..=w).contains(&p.0) && (0.0..=h).contains(&p.1)));
        for c in "WINDMILL0123456789<".chars() {
            assert!(glyph(c).is_some_and(|g| !g.strokes.is_empty()), "{c}");
        }
    }

    #[test]
    fn the_colour_always_changes_at_a_bounce() {
        for seed in 1..=4 {
            let mut d = Dvd::with_seed(1920, 1080, 1.0, seed);
            let mut last = d.colour;
            let (mut bounces, mut changes) = (0, 0);
            for _ in 0..3600 * 60 {
                let before = d.bounced;
                d.update(1.0 / 60.0);
                if d.bounced != before {
                    bounces += 1;
                    if d.colour != last {
                        changes += 1;
                    }
                    last = d.colour;
                }
            }
            assert_eq!(bounces, changes, "seed {seed}");
            let b = &d.bouncer;
            assert!(b.pos[0] >= 0.0 && b.pos[0] <= b.range[0] && b.pos[1] >= 0.0 && b.pos[1] <= b.range[1]);
            let ratio = b.vel[1].abs() / b.vel[0].abs();
            assert!((RATIO[0] * 0.99..=RATIO[1] * 1.01).contains(&ratio), "{ratio}");
        }
    }

    /// The time from the start (and then from each corner) to the next corner is random,
    /// between about five minutes and two hours, and not the same for every seed.
    #[test]
    fn corners_come_after_five_minutes_to_two_hours() {
        let mut gaps = Vec::new();
        for seed in 1..=24 {
            let mut d = Dvd::with_seed(1920, 1080, 1.0, seed);
            let (mut clock, mut since, mut corners) = (0.0_f64, 0.0_f64, 0);
            while corners < 2 && clock < 3.0 * 3600.0 {
                let before = d.corners;
                d.update(0.25);
                clock += 0.25;
                since += 0.25;
                if d.corners != before {
                    gaps.push(since);
                    since = 0.0;
                    corners += 1;
                }
            }
        }
        assert!(gaps.len() >= 24, "only {} corners", gaps.len());
        // A natural corner can come a little earlier than five minutes, a planned one cannot.
        let early = gaps.iter().filter(|&&g| g < 295.0).count();
        assert!(early <= 2, "{early} corners before five minutes: {gaps:?}");
        assert!(gaps.iter().all(|&g| g <= 7200.0 + 10.0), "{gaps:?}");
        let (min, max) = (gaps.iter().copied().fold(f64::MAX, f64::min), gaps.iter().copied().fold(0.0, f64::max));
        assert!(max - min > 1800.0, "gaps too alike: {gaps:?}");
    }

    #[test]
    fn resizing_keeps_the_logo_on_screen_and_its_speed() {
        let mut d = Dvd::with_seed(1920, 1080, 1.0, 9);
        d.update(3.3);
        for (w, h) in [(1080, 1920), (3840, 1080), (64, 36), (2560, 1440)] {
            d.layout(w, h, 1.5);
            d.update(0.5);
            let b = &d.bouncer;
            assert!(d.logo.size.0 * d.k <= w as f32 + 1e-3 && d.logo.size.1 * d.k <= h as f32 + 1e-3, "{w}x{h}");
            assert!((0.0..=b.range[0]).contains(&b.pos[0]) && (0.0..=b.range[1]).contains(&b.pos[1]));
            // The speed follows the screen size (aiming changes it by a few per cent at most).
            assert!((b.vel[0].hypot(b.vel[1]) / d.speed() - 1.0).abs() < MAX_NUDGE, "{w}x{h}");
        }
    }
}
