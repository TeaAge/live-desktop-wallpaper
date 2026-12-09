//! Parkour runner: a small silhouette runs endlessly across procedurally generated rooftops,
//! jumping gaps, vaulting crates, sliding under pipes and climbing walls. Nobody steers her: an
//! AI looks ahead, picks a move and times it.
//!
//! The file has three parts:
//! * the **world**: seeded generator that emits roofs in chunks ahead of the camera (chunks behind
//!   it are dropped, so memory stays constant). Every gap, step and obstacle is chosen inside
//!   what the runner can really do ([`jump_ok`], `MAX_WALL`, obstacle sizes with margin);
//! * the **runner**: fixed-step physics (120 Hz) and the look-ahead AI. The AI plans a jump by
//!   simulating it with the very same flight code it later flies, so a planned jump lands where
//!   the plan says;
//! * the **drawing**: everything into a small canvas (about 135 rows) that is enlarged by an
//!   integer factor without smoothing, like the cat house. Procedural limb animation, parallax
//!   skyline and clouds, three colour themes that blend over distance, dust puffs.
//!
//! Units are canvas pixels, y points up, the runner is about 22 pixels tall.

use std::collections::VecDeque;
use std::rc::Rc;
use std::time::Instant;

use windmill_core::rng::Rng;

use crate::gpu::{Gpu, Texture, FMT_RGBA8};
use crate::scene::{Area, Ctx, Pace, Scene};
use crate::settings::Settings;

type Rgb = [u8; 3];
type Col = [f32; 3];

// ---- physics and the runner's real move set -----------------------------------------------------

/// Gravity (units per second squared).
const GRAV: f32 = 320.0;
/// Fixed physics step.
const SUBSTEP: f32 = 1.0 / 120.0;
/// Height of the standing runner; while sliding only `SLIDE_H`.
const BODY_H: f32 = 22.0;
const SLIDE_H: f32 = 9.0;
/// A rise of the ground up to this is simply stepped on.
const STEP: f32 = 2.5;
/// "No roof here" (a gap).
const NO_GROUND: f32 = -1.0e4;
const RUN_V: f32 = 64.0;
/// Highest ledge she can grab and climb (feet to ledge); the generator stays below.
const MAX_WALL: f32 = 28.0;
const GEN_WALL: f32 = 26.0;
/// A ledge is grabbed when it is between these heights above her feet.
const GRAB_MIN: f32 = 8.0;
const GRAB_MAX: f32 = 25.0;
/// Landing faster than this (units/s) is a roll.
const ROLL_V: f32 = 135.0;
/// Hands on the ledge, then up and over: quick, so a grab keeps the flow.
const HANG_T: f32 = 0.12;
const CLIMB_T: f32 = 0.36;
const LOOK: f32 = 90.0;
/// Her cruising speed drifts between these multiples of `RUN_V` from section to section (easier
/// and quicker stretches), changing by at most `CRUISE_RATE` units/s per second.
const CRUISE_MIN: f32 = 0.88;
const CRUISE_MAX: f32 = 1.14;
const CRUISE_RATE: f32 = 5.0;
const SECTION: f32 = 420.0;
/// Wall run: the wall faces she runs up are this high (feet to ledge), and the time spent
/// getting over the edge afterwards.
const WALLRUN_MIN: f32 = 12.0;
const WALLRUN_OVER: f32 = 0.28;
/// How far from the wall face her body is while her feet are on it.
const WALLRUN_OFF: f32 = 7.0;
/// A long jump gets a front flip when it stays in the air at least this long (seconds).
const FLIP_MIN_AIR: f32 = 0.85;
/// The flip starts after this and ends this long before she lands.
const FLIP_LEAD: f32 = 0.1;
const FLIP_TAIL: f32 = 0.15;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Style {
    Fall,
    Hop,
    Vault,
    Jump,
    Long,
    /// Wall kick: a jump at a wall, a kick off its face, up over the edge.
    Kick,
    /// Jump with a second push (and a somersault) at the apex.
    Double,
}

/// A way to leave the ground: take-off speed up, nominal and minimal speed forward.
#[derive(Clone, Copy)]
struct Jump {
    vy: f32,
    vx: f32,
    vx_min: f32,
    style: Style,
}

const HOP: Jump = Jump { vy: 95.0, vx: 56.0, vx_min: 24.0, style: Style::Hop };
const VAULT: Jump = Jump { vy: 105.0, vx: 66.0, vx_min: 66.0, style: Style::Vault };
const JUMP: Jump = Jump { vy: 125.0, vx: 70.0, vx_min: 30.0, style: Style::Jump };
const LONG: Jump = Jump { vy: 140.0, vx: 96.0, vx_min: 40.0, style: Style::Long };
const DOUBLE: Jump = Jump { vy: 118.0, vx: 72.0, vx_min: 34.0, style: Style::Double };
const KICK: Jump = Jump { vy: 125.0, vx: 62.0, vx_min: 62.0, style: Style::Kick };
/// The second push of a double jump (set at the apex).
const DOUBLE_VY: f32 = 72.0;
/// The push off a wall face and the slow forward drift while she goes up along it.
const KICK_VY: f32 = 112.0;
const KICK_PUSH: f32 = 10.0;
/// She has to be this far above her take-off before a kick can happen (feet on the wall, not floor).
const KICK_MIN_UP: f32 = 5.0;

/// Outcomes of a planned jump, better ones larger.
const FAIL: u8 = 0;
const GRAB: u8 = 1;
const CLEAN: u8 = 2;

/// Whether a gap of `gap` units to a roof `dh` higher (negative = lower) is within reach of the
/// strongest jump with margin (10 units of landing room, 10 % of speed, 6 units of apex). The
/// generator never emits anything that fails this; the AI has the full jump on top of it.
pub fn jump_ok(gap: f32, dh: f32) -> bool {
    let disc = LONG.vy * LONG.vy - 2.0 * GRAV * dh;
    if dh + 6.0 > LONG.vy * LONG.vy / (2.0 * GRAV) || disc < 0.0 {
        return false;
    }
    let t = (LONG.vy + disc.sqrt()) / GRAV;
    gap + 10.0 <= 0.9 * LONG.vx * t
}

// ---- the world ---------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Chimney,
    Crate,
    Vent,
    /// Low pipe: she slides under it.
    Pipe,
    /// Narrow wall: she climbs up and drops down the other side.
    Wall,
    /// Scenery only (does not block).
    Antenna,
    Tower,
}

impl Kind {
    fn solid(self) -> bool {
        matches!(self, Kind::Chimney | Kind::Crate | Kind::Vent | Kind::Wall)
    }
}

/// Something on a roof. `lo..hi` is the vertical extent above the roof top.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Obstacle {
    pub kind: Kind,
    pub x: f32,
    pub w: f32,
    pub lo: f32,
    pub hi: f32,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Roof {
    pub id: u32,
    pub x0: f32,
    pub x1: f32,
    pub top: f32,
    pub style: u8,
    pub obstacles: Vec<Obstacle>,
}

/// A stretch of the world. `end` is where the next chunk's first roof starts (so the gap after
/// the last roof belongs to this chunk).
#[derive(Clone, PartialEq, Debug)]
pub struct Chunk {
    pub end: f32,
    pub roofs: Vec<Roof>,
}

const CHUNK_LEN: f32 = 240.0;

/// The roof generator: seeded, sequential, one roof at a time.
struct Gen {
    rng: Rng,
    phase: f32,
    next_id: u32,
    pending: Roof,
}

impl Gen {
    fn new(seed: u64) -> Gen {
        let mut rng = Rng::new(seed ^ 0x5041_524B_4F55_52);
        let phase = rng.range(0.0, 6.28) as f32;
        let first = Roof { id: 0, x0: -300.0, x1: 280.0, top: 60.0, style: (seed % 3) as u8, obstacles: Vec::new() };
        Gen { rng, phase, next_id: 1, pending: first }
    }

    /// Difficulty 0..1 at a distance: two slow waves, a calm start and a breather now and then.
    fn difficulty(&self, x: f32) -> f32 {
        let a = 0.5 + 0.5 * (x * 0.0042 + self.phase).sin();
        let b = 0.5 + 0.5 * (x * 0.0017 + self.phase * 1.7).sin();
        let mut d = ((0.6 * a + 0.4 * b - 0.2) / 0.65).clamp(0.0, 1.0);
        let m = (x + self.phase * 300.0).rem_euclid(2400.0);
        if m > 2040.0 {
            let w = (m - 2040.0) / 360.0;
            d *= 1.0 - 0.85 * (std::f32::consts::PI * w).sin();
        }
        d * (x / 900.0).clamp(0.3, 1.0)
    }

    /// Hand out the pending roof and make the next one.
    fn take(&mut self) -> Roof {
        let next = self.make(&self.pending.clone());
        std::mem::replace(&mut self.pending, next)
    }

    fn make(&mut self, prev: &Roof) -> Roof {
        let d = self.difficulty(prev.x1);
        let rng = &mut self.rng;
        let adjacent = rng.next_f64() < 0.2;
        let (mut gap, mut dh);
        if adjacent {
            gap = 0.0;
            dh = if rng.next_f64() < 0.5 { rng.range(6.0, GEN_WALL as f64) as f32 } else { -rng.range(5.0, 34.0) as f32 };
        } else {
            gap = rng.range(6.0, 16.0 + 50.0 * d as f64) as f32;
            dh = rng.range(-30.0, 12.0) as f32;
        }
        if prev.top > 85.0 && dh > 0.0 {
            dh = -dh;
        }
        if prev.top < 42.0 && dh < 0.0 {
            dh = -dh;
        }
        if gap > 0.0 {
            dh = dh.min(12.0);
        } else {
            dh = dh.min(GEN_WALL);
        }
        let top = (prev.top + dh).clamp(28.0, 100.0);
        dh = top - prev.top;
        if gap > 0.0 {
            while !jump_ok(gap, dh) {
                if gap > 6.0 {
                    gap = (gap - 2.0).max(6.0);
                } else {
                    dh -= 2.0;
                }
            }
        }
        let top = prev.top + dh;
        let x0 = prev.x1 + gap;
        let w = 64.0 + rng.range(0.0, 50.0 + 130.0 * (1.0 - 0.6 * d as f64)) as f32;
        let x1 = x0 + w;
        let mut obstacles = Vec::new();
        // Obstacles only on roofs with room for take-off, landing and rolling around them.
        let lead = 54.0;
        let tail = 72.0;
        if w >= lead + 26.0 + tail {
            let mut cur = x0 + lead + rng.range(0.0, 14.0) as f32;
            let end_lim = x1 - tail;
            loop {
                let (kind, ow, lo, hi) = match rng.next_f64() {
                    r if r < 0.28 => (Kind::Chimney, rng.range(9.0, 12.0) as f32, 0.0, rng.range(15.0, 18.0) as f32),
                    r if r < 0.5 => (Kind::Crate, rng.range(11.0, 15.0) as f32, 0.0, rng.range(8.0, 12.0) as f32),
                    r if r < 0.65 => (Kind::Vent, rng.range(14.0, 18.0) as f32, 0.0, rng.range(7.0, 10.0) as f32),
                    r if r < 0.82 => (Kind::Pipe, rng.range(18.0, 26.0) as f32, SLIDE_H + 3.0, 22.0),
                    _ => (Kind::Wall, rng.range(8.0, 10.0) as f32, 0.0, rng.range(20.0, GEN_WALL as f64) as f32),
                };
                if cur + ow > end_lim {
                    break;
                }
                // Easy stretches have fewer of them.
                if rng.next_f64() < 0.75 - 0.3 * (1.0 - d as f64) {
                    obstacles.push(Obstacle { kind, x: cur, w: ow, lo, hi });
                }
                cur += ow + 72.0 + rng.range(0.0, 50.0 * (1.0 - d as f64) + 10.0) as f32;
            }
        }
        // Scenery behind the runner.
        if rng.next_f64() < 0.4 {
            let ax = x0 + rng.range(6.0, (w - 8.0) as f64) as f32;
            obstacles.push(Obstacle { kind: Kind::Antenna, x: ax, w: 1.0, lo: 0.0, hi: rng.range(16.0, 32.0) as f32 });
        }
        if w >= 120.0 && rng.next_f64() < 0.18 {
            let tx = x0 + rng.range(10.0, (w - 30.0) as f64) as f32;
            obstacles.push(Obstacle { kind: Kind::Tower, x: tx, w: 16.0, lo: 0.0, hi: 26.0 });
        }
        let style = rng.below(3) as u8;
        let id = self.next_id;
        self.next_id += 1;
        Roof { id, x0, x1, top, style, obstacles }
    }
}

/// The part of the world near the runner.
pub struct World {
    gen: Gen,
    chunks: VecDeque<Chunk>,
}

impl World {
    pub fn new(seed: u64) -> World {
        World { gen: Gen::new(seed), chunks: VecDeque::new() }
    }

    #[cfg(test)]
    pub fn chunk_count(&self) -> usize {
        self.chunks.len()
    }

    #[cfg(test)]
    pub fn chunks(&self) -> &VecDeque<Chunk> {
        &self.chunks
    }

    fn push_chunk(&mut self) {
        let start = self.chunks.back().map_or(self.gen.pending.x0, |c| c.end);
        let limit = start + CHUNK_LEN;
        let mut roofs = Vec::new();
        while self.gen.pending.x0 < limit {
            roofs.push(self.gen.take());
        }
        self.chunks.push_back(Chunk { end: self.gen.pending.x0, roofs });
    }

    /// Generate up to `x + ahead` and drop everything that ended before `x - behind`.
    pub fn advance(&mut self, x: f32, ahead: f32, behind: f32) {
        while self.chunks.back().is_none_or(|c| c.end < x + ahead) {
            self.push_chunk();
        }
        while self.chunks.len() > 1 && self.chunks.front().is_some_and(|c| c.end < x - behind) {
            self.chunks.pop_front();
        }
    }

    fn roof_at(&self, x: f32) -> Option<&Roof> {
        let ci = self.chunks.partition_point(|c| c.end <= x);
        let c = self.chunks.get(ci)?;
        let ri = c.roofs.partition_point(|r| r.x1 <= x);
        let r = c.roofs.get(ri)?;
        (r.x0 <= x).then_some(r)
    }

    /// Height of the surface at `x` (roof top, or the top of a solid obstacle on it).
    pub fn ground(&self, x: f32) -> f32 {
        let Some(r) = self.roof_at(x) else { return NO_GROUND };
        let mut h = 0.0f32;
        for o in &r.obstacles {
            if o.kind.solid() && x >= o.x && x < o.x + o.w {
                h = h.max(o.hi);
            }
        }
        r.top + h
    }

    /// An overhead obstacle at `x`: absolute lower and upper edge.
    fn overhead(&self, x: f32) -> Option<(f32, f32)> {
        let r = self.roof_at(x)?;
        r.obstacles.iter().find(|o| o.kind == Kind::Pipe && x >= o.x && x < o.x + o.w).map(|o| (r.top + o.lo, r.top + o.hi))
    }

    /// The first roof that starts after `x`.
    fn roof_after(&self, x: f32) -> Option<&Roof> {
        self.chunks.iter().flat_map(|c| c.roofs.iter()).find(|r| r.x0 > x)
    }
}

// ---- the runner --------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum Act {
    Run,
    Air,
    Land,
    Roll,
    Slide,
    Hang,
    Climb,
    /// Up a wall face on her feet, then over the edge.
    WallRun,
}

/// Moves, for counting.
#[derive(Clone, Copy)]
pub enum Move {
    Hop,
    Vault,
    Jump,
    Long,
    Slide,
    Roll,
    Grab,
    Climb,
    Drop,
    Double,
    Kick,
    WallRun,
    Flip,
}

pub const MOVES: usize = 13;

#[derive(Clone, Copy)]
struct Body {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
}

enum Flight {
    Flying,
    /// Down on a surface, with the speed it came down at.
    Landed(f32),
    /// Hands on a ledge: x of the wall face and ledge height.
    Grab(f32, f32),
    Bonk,
    Blocked,
    Lost,
}

/// One step of free flight, used by the runner and by her planning alike.
fn air_step(w: &World, b: &mut Body, h: f32, body_h: f32, grab: bool) -> Flight {
    b.vy -= GRAV * h;
    let nx = b.x + b.vx * h;
    let mut ny = b.y + b.vy * h;
    let face = w.ground(nx + 2.0);
    if face > ny + 0.5 && face > w.ground(nx) {
        let d = face - ny;
        if d <= GRAB_MIN {
            ny = face;
        } else if d <= GRAB_MAX && grab {
            return Flight::Grab(nx + 2.0, face);
        } else {
            b.vx = 0.0;
            b.y = ny;
            return Flight::Blocked;
        }
    }
    if let Some((lo, hi)) = w.overhead(nx) {
        if ny + body_h > lo && ny < hi {
            b.vy = b.vy.min(0.0);
            return Flight::Bonk;
        }
    }
    b.x = nx;
    b.y = ny;
    let s = w.ground(nx);
    if b.vy <= 0.0 && ny <= s {
        let v = -b.vy;
        b.y = s;
        b.vy = 0.0;
        return Flight::Landed(v);
    }
    if ny < -40.0 {
        return Flight::Lost;
    }
    Flight::Flying
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Plain,
    /// Waiting for the wall to kick off.
    Kick,
    /// Going up along the wall after the kick.
    KickRise,
    /// Waiting for the apex.
    Double,
    DoubleDone,
}

/// The extra state of a flight with a mid-air move.
#[derive(Clone, Copy)]
struct Aerial {
    mode: Mode,
    /// Height of the take-off.
    y0: f32,
    /// Set when the mid-air move happens; the runner takes it.
    fired: bool,
}

impl Aerial {
    fn new(style: Style, y0: f32) -> Aerial {
        let mode = match style {
            Style::Kick => Mode::Kick,
            Style::Double => Mode::Double,
            _ => Mode::Plain,
        };
        Aerial { mode, y0, fired: false }
    }
}

/// `air_step` plus the mid-air moves, for the runner and for her planning alike: the double jump
/// pushes again at the apex, the wall kick pushes off a wall face she meets on the way up and then
/// goes up along it (no grabbing) until she is over the ledge.
fn aerial_step(w: &World, b: &mut Body, h: f32, body_h: f32, a: &mut Aerial) -> Flight {
    match a.mode {
        Mode::Double if b.vy <= 0.0 => {
            b.vy = DOUBLE_VY;
            a.mode = Mode::DoubleDone;
            a.fired = true;
        }
        Mode::Kick if b.vy > 0.0 => {
            let nx = b.x + b.vx * h;
            let face = w.ground(nx + 2.0);
            let d = face - b.y;
            if face > b.y + 0.5 && face > w.ground(nx) && b.y >= a.y0 + KICK_MIN_UP && (11.0..=GRAB_MAX - 1.0).contains(&d) {
                b.vy = KICK_VY;
                b.vx = KICK_PUSH;
                a.mode = Mode::KickRise;
                a.fired = true;
            }
        }
        _ => {}
    }
    let keep = b.vx;
    let ev = air_step(w, b, h, body_h, a.mode != Mode::KickRise);
    if a.mode == Mode::KickRise {
        if matches!(ev, Flight::Blocked) {
            b.vx = keep;
        }
        if b.vy <= 0.0 {
            a.mode = Mode::Plain;
        }
    }
    ev
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum HKind {
    Gap,
    Rise,
    Slide,
}

#[derive(Clone, Copy, Debug)]
struct Hazard {
    kind: HKind,
    /// Where it begins (the last x she can stand on, the face of the rise, the pipe).
    edge: f32,
    /// Where it is over (for a gap: first x on the far roof).
    end: f32,
    /// Height of the far roof (gap) or of the top (rise).
    top: f32,
    /// Rise: how far up.
    rise: f32,
    /// A narrow wall (the generator's `Kind::Wall`): something to kick off.
    wall: bool,
    /// Stable id of the thing (does not change while she walks up to it).
    key: i32,
}

pub struct Runner {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    vy: f32,
    act: Act,
    style: Style,
    /// Time in the current act.
    t: f32,
    /// Running cycle 0..1.
    pub phase: f32,
    /// Ledge she hangs from.
    face: f32,
    ledge: f32,
    from: (f32, f32),
    slide_end: f32,
    impact: f32,
    /// Set on landing (speed), taken by the scene for dust.
    pub landed: Option<f32>,
    pub rescues: u32,
    pub moves: [u32; MOVES],
    salt: u32,
    aer: Aerial,
    /// Time since the mid-air move (double jump, kick).
    ev: f32,
    /// Where a mid-air move just happened (taken by the scene for a puff).
    pub burst: Option<[f32; 2]>,
    acc: f32,
    /// Where she was before the last physics step: drawing goes between that and now.
    prev: [f32; 2],
    /// Cruising speed now (drifts slowly, see `CRUISE_MIN`).
    cruise: f32,
    /// Which look of a vault or jump this one has (0, 1, 2).
    alt: u8,
    /// Planned time in the air of the current jump, and the length of its flip (0 = none).
    flight: f32,
    flip: f32,
    /// How much she gathers herself for a take-off (0..1), and where that is heading.
    ant: f32,
    ant_to: f32,
    wall: WallRun,
    /// Drawing offset in height: stepping up onto an edge moves her body at once, the drawing
    /// eases up to it instead (this starts below and decays to 0).
    snap: f32,
}

/// The plan of a wall run: standing start, up the face, over the edge.
#[derive(Clone, Copy, Default)]
struct WallRun {
    /// Seconds: braking onto the wall, going up, getting over.
    t0: f32,
    t1: f32,
    /// Body x while the feet are on the wall, and her speed when she started.
    xt: f32,
    v0: f32,
}

fn approach(v: f32, to: f32, by: f32) -> f32 {
    if v < to {
        (v + by).min(to)
    } else {
        (v - by).max(to)
    }
}

/// Is the ground flat and free for `len` units from `x` at height `y`?
fn flat(w: &World, x: f32, y: f32, len: f32) -> bool {
    let mut d = 0.0;
    while d <= len {
        if (w.ground(x + d) - y).abs() > 1.0 || w.overhead(x + d).is_some() {
            return false;
        }
        d += 4.0;
    }
    true
}

impl Runner {
    pub fn new(seed: u64) -> Runner {
        Runner {
            x: 0.0,
            y: 60.0,
            vx: RUN_V,
            vy: 0.0,
            act: Act::Run,
            style: Style::Fall,
            t: 0.0,
            phase: 0.0,
            face: 0.0,
            ledge: 0.0,
            from: (0.0, 0.0),
            slide_end: 0.0,
            impact: 0.0,
            landed: None,
            rescues: 0,
            moves: [0; MOVES],
            salt: (seed ^ (seed >> 32)) as u32,
            aer: Aerial { mode: Mode::Plain, y0: 0.0, fired: false },
            ev: 0.0,
            burst: None,
            acc: 0.0,
            prev: [0.0, 60.0],
            cruise: RUN_V,
            alt: 0,
            flight: 0.0,
            flip: 0.0,
            ant: 0.0,
            ant_to: 0.0,
            wall: WallRun::default(),
            snap: 0.0,
        }
    }

    fn count(&mut self, m: Move) {
        self.moves[m as usize] += 1;
    }

    fn set(&mut self, act: Act) {
        self.act = act;
        self.t = 0.0;
    }

    /// Advance by `dt` seconds (in fixed steps).
    pub fn step(&mut self, w: &World, dt: f32) {
        self.acc += dt;
        while self.acc >= SUBSTEP {
            self.acc -= SUBSTEP;
            self.prev = [self.x, self.y];
            self.substep(w, SUBSTEP);
        }
    }

    /// Where to draw her: between the last two physics steps, so she moves the same amount
    /// every frame (a frame holds one or two steps, which looked like stutter).
    pub fn shown(&self) -> [f32; 2] {
        let k = (self.acc / SUBSTEP).clamp(0.0, 1.0);
        [lerp(self.prev[0], self.x, k), lerp(self.prev[1], self.y, k) + self.snap]
    }

    fn substep(&mut self, w: &World, h: f32) {
        self.t += h;
        self.snap *= 1.0 - (14.0 * h).min(1.0);
        if self.snap.abs() < 0.01 {
            self.snap = 0.0;
        }
        // Cruising speed: each stretch of the course has its own, eased into.
        let section = unit(hash((self.x / SECTION).floor() as i32, 0x91, self.salt));
        self.cruise = approach(self.cruise, RUN_V * lerp(CRUISE_MIN, CRUISE_MAX, section), CRUISE_RATE * h);
        match self.act {
            Act::Run => {
                self.vx = approach(self.vx, self.cruise, 140.0 * h);
                self.ant = approach(self.ant, self.ant_to, 5.0 * h);
                if self.plan(w) {
                    return;
                }
                self.advance_ground(w, h);
            }
            Act::Land => {
                self.vx = approach(self.vx, self.cruise, 100.0 * h);
                self.advance_ground(w, h);
                if self.t >= 0.12 + 0.04 * self.squash() {
                    self.set(Act::Run);
                }
            }
            Act::Roll => {
                self.vx = approach(self.vx, self.cruise, 60.0 * h);
                self.advance_ground(w, h);
                if self.t >= 0.34 {
                    self.set(Act::Run);
                }
            }
            Act::Slide => {
                let k = (self.t / 0.6).min(1.0);
                self.vx = approach(self.vx, self.cruise * (1.12 - 0.3 * k), 260.0 * h);
                self.advance_ground(w, h);
                if self.t >= 0.4 && self.x >= self.slide_end {
                    self.set(Act::Run);
                }
            }
            Act::Air => {
                self.ev += h;
                if self.t > 4.0 {
                    self.rescue(w);
                } else {
                    self.fly(w, h);
                }
            }
            Act::Hang => {
                // Settle from where the hands caught the ledge to hanging by them.
                let k = (self.t / HANG_T).min(1.0);
                let ty = (self.ledge - GRAB_MAX).max(w.ground(self.face - 6.0));
                self.x = self.from.0;
                self.y = self.from.1 + (ty - self.from.1) * k;
                if self.t >= HANG_T {
                    self.from = (self.x, self.y);
                    self.set(Act::Climb);
                    self.count(Move::Climb);
                }
            }
            Act::Climb => {
                let u = (self.t / CLIMB_T).min(1.0);
                // First up along the wall, then over the edge.
                let up = (u / 0.65).min(1.0);
                let over = ((u - 0.55) / 0.45).clamp(0.0, 1.0);
                let ease = |k: f32| k * k * (3.0 - 2.0 * k);
                self.y = self.from.1 + (self.ledge - self.from.1) * ease(up);
                self.x = self.from.0 + (self.face + 6.0 - self.from.0) * ease(over);
                if u >= 1.0 {
                    self.vx = self.cruise * 0.8;
                    self.set(Act::Run);
                }
            }
            Act::WallRun => self.wall_run(),
        }
    }

    /// Her body went up by `d` at once: keep the drawing where it was (it catches up, see `snap`).
    fn lift(&mut self, d: f32) {
        self.snap -= d;
        // The drawing goes between `prev` and now, so `prev` is moved up with her.
        self.prev[1] += d;
    }

    /// How hard the last landing was, 0..1.
    fn squash(&self) -> f32 {
        ((self.impact - 70.0) / 70.0).clamp(0.0, 1.0)
    }

    /// One step of a wall run. She brakes onto the wall (the speed she came with becomes the
    /// speed up, easing off), goes up the face on her feet to just below the ledge and then
    /// over the edge, leaving at a run.
    fn wall_run(&mut self) {
        let WallRun { t0, t1, xt, v0 } = self.wall;
        let (x0, y0) = self.from;
        let top = self.ledge - 3.0;
        let t = self.t;
        if t < t0 {
            // Constant braking: covers exactly `xt - x0` and ends standing at the wall.
            self.x = x0 + v0 * t - v0 * t * t / (2.0 * t0);
            self.y = y0;
        } else if t < t0 + t1 {
            let u = (t - t0) / t1;
            self.x = xt;
            self.y = y0 + (top - y0) * (1.6 * u - 0.6 * u * u);
        } else {
            let v = ((t - t0 - t1) / WALLRUN_OVER).min(1.0);
            let x1 = self.face + 6.0;
            self.x = xt + (x1 - xt) * (0.4 * v + 0.6 * v * v);
            self.y = top + 3.0 * smooth(v);
            if v >= 1.0 {
                // The speed the last step had.
                self.vx = (x1 - xt) * 1.6 / WALLRUN_OVER;
                self.y = self.ledge;
                self.ant = 0.0;
                self.set(Act::Run);
            }
        }
    }

    /// Move along the ground (feet on the surface), walking off edges and stopping at walls.
    fn advance_ground(&mut self, w: &World, h: f32) {
        let nx = self.x + self.vx * h;
        let fg = w.ground(nx + 2.0);
        if fg > self.y + STEP {
            // A wall she did not plan for: grab it if she can.
            let d = fg - self.y;
            if d <= MAX_WALL {
                self.from = (self.x, self.y);
                self.face = nx + 2.0;
                self.ledge = fg;
                self.count(Move::Grab);
                self.set(Act::Hang);
            } else {
                self.rescue(w);
            }
            return;
        }
        self.x = nx;
        let g = w.ground(self.x);
        if g > self.y {
            self.lift(g - self.y);
        }
        if g < self.y - STEP {
            self.vy = 0.0;
            self.style = Style::Fall;
            self.aer = Aerial::new(Style::Fall, self.y);
            self.flip = 0.0;
            self.flight = 0.0;
            self.count(Move::Drop);
            self.set(Act::Air);
        } else {
            self.y = g;
        }
    }

    fn fly(&mut self, w: &World, h: f32) {
        let mut b = Body { x: self.x, y: self.y, vx: self.vx, vy: self.vy };
        let free = self.y + (self.vy - GRAV * h) * h;
        let ev = aerial_step(w, &mut b, h, BODY_H, &mut self.aer);
        let step = if matches!(ev, Flight::Landed(_)) { 1.5 } else { 0.4 };
        if matches!(ev, Flight::Flying | Flight::Landed(_)) && b.y > free + step && !self.aer.fired {
            // Stepped up onto an edge in one go: keep the drawing where it was and let it catch up.
            self.lift(b.y - free);
        }
        if self.aer.fired {
            self.aer.fired = false;
            self.ev = 0.0;
            self.burst = Some([b.x, b.y]);
            self.count(if self.style == Style::Kick { Move::Kick } else { Move::Double });
        }
        self.x = b.x;
        self.y = b.y;
        self.vx = b.vx;
        self.vy = b.vy;
        match ev {
            Flight::Flying | Flight::Bonk | Flight::Blocked => {}
            Flight::Landed(v) => {
                self.landed = Some(v);
                self.impact = v;
                // A hard landing rolls out; after a flip she rolls out a bit sooner.
                let roll = v >= ROLL_V || (self.flip > 0.0 && v >= ROLL_V * 0.7);
                self.flip = 0.0;
                if roll {
                    self.count(Move::Roll);
                    self.set(Act::Roll);
                } else {
                    self.set(Act::Land);
                }
            }
            Flight::Grab(face, ledge) => {
                self.from = (self.x, self.y);
                self.face = face;
                self.ledge = ledge;
                self.vx = 0.0;
                self.vy = 0.0;
                self.count(Move::Grab);
                self.set(Act::Hang);
            }
            Flight::Lost => self.rescue(w),
        }
    }

    /// Safety net (never needed when the generator and the planner agree; tests count it): put
    /// her on the next roof.
    fn rescue(&mut self, w: &World) {
        self.rescues += 1;
        if let Some(r) = w.roof_after(self.x) {
            self.x = r.x0 + 6.0;
            self.y = r.top;
        }
        self.vx = RUN_V;
        self.vy = 0.0;
        self.set(Act::Run);
    }

    /// Look at the surface ahead and find the next thing she has to deal with.
    fn scan(&self, w: &World) -> Option<Hazard> {
        let mut xs = self.x + 1.0;
        let lim = self.x + LOOK;
        while xs <= lim {
            if let Some((lo, hi)) = w.overhead(xs) {
                if lo < self.y + BODY_H && hi > self.y {
                    let mut e = xs;
                    while w.overhead(e).is_some() {
                        e += 1.0;
                    }
                    return Some(Hazard { kind: HKind::Slide, edge: xs, end: e, top: 0.0, rise: 0.0, wall: false, key: 0 });
                }
            }
            let g = w.ground(xs);
            if g == NO_GROUND {
                let mut l = xs;
                while w.ground(l) == NO_GROUND && l < xs + 140.0 {
                    l += 1.0;
                }
                if w.ground(l) == NO_GROUND {
                    return None;
                }
                let key = w.roof_at(l + 0.5).map_or(0, |r| r.id as i32 * 4);
                return Some(Hazard { kind: HKind::Gap, edge: xs, end: l, top: w.ground(l + 6.0), rise: 0.0, wall: false, key });
            }
            if g > self.y + STEP {
                let mut p = xs;
                while w.ground(p) >= g - 0.5 && p < xs + 40.0 {
                    p += 1.0;
                }
                let after = w.ground(p);
                let narrow = p - xs <= 24.0 && after != NO_GROUND && after <= self.y + STEP;
                let (wall, key) = w.roof_at(xs).map_or((false, 0), |r| {
                    (r.obstacles.iter().any(|o| o.kind == Kind::Wall && xs >= o.x - 0.01 && xs < o.x + o.w), r.id as i32 * 4 + 1)
                });
                let key = key + 4000 * (g * 4.0) as i32;
                return Some(Hazard { kind: HKind::Rise, edge: xs, end: if narrow { p } else { xs }, top: g, rise: g - self.y, wall, key });
            }
            if g < self.y - STEP {
                return None;
            }
            xs += 1.0;
        }
        None
    }

    /// Would this jump from `b` deal with the hazard? `CLEAN` lands on her feet past it, `GRAB`
    /// catches the ledge (good, but a pause), `FAIL` does not work.
    fn works(w: &World, hz: &Hazard, mut b: Body, style: Style) -> u8 {
        if w.ground(b.x) < b.y - STEP || w.ground(b.x + 2.0) > b.y + STEP {
            return FAIL;
        }
        let mut aer = Aerial::new(style, b.y);
        for _ in 0..500 {
            match aerial_step(w, &mut b, SUBSTEP, BODY_H, &mut aer) {
                Flight::Flying => {}
                Flight::Landed(_) => {
                    let ok = if style == Style::Kick {
                        // On top of the wall.
                        (b.y - hz.top).abs() < 0.5
                    } else {
                        let beyond = match hz.kind {
                            HKind::Gap => hz.end + 4.0,
                            _ => hz.end + 3.0,
                        };
                        b.x >= beyond && flat(w, b.x, b.y, 32.0)
                    };
                    return if ok { CLEAN } else { FAIL };
                }
                Flight::Grab(face, ledge) => {
                    // Only a ledge of the obstacle itself, with room to stand on it.
                    let ok = style != Style::Kick
                        && hz.kind == HKind::Rise
                        && face <= hz.edge + 3.0
                        && (ledge - hz.top).abs() < 0.5
                        && (w.ground(face + 6.0) - ledge).abs() < 1.0;
                    return if ok { GRAB } else { FAIL };
                }
                Flight::Bonk | Flight::Blocked | Flight::Lost => return FAIL,
            }
        }
        FAIL
    }

    /// The jump `mj` from a given position, with forward speed fitted to a gap's far side.
    fn launch(&self, hz: &Hazard, mj: Jump, x: f32) -> Option<Body> {
        let mut vx = mj.vx;
        if hz.kind == HKind::Gap {
            let dh = hz.top - self.y;
            let t = if mj.style == Style::Double {
                let top = mj.vy * mj.vy / (2.0 * GRAV);
                let disc = DOUBLE_VY * DOUBLE_VY - 2.0 * GRAV * (dh - top);
                if disc < 0.0 {
                    return None;
                }
                mj.vy / GRAV + (DOUBLE_VY + disc.sqrt()) / GRAV
            } else {
                let disc = mj.vy * mj.vy - 2.0 * GRAV * dh;
                if disc < 0.0 {
                    return None;
                }
                (mj.vy + disc.sqrt()) / GRAV
            };
            vx = ((hz.end + 8.0 - x) / t).clamp(mj.vx_min, mj.vx);
        }
        Some(Body { x, y: self.y, vx, vy: mj.vy })
    }

    /// The look-ahead: take off (or slide) at the last moment the move still works.
    fn plan(&mut self, w: &World) -> bool {
        self.ant_to = 0.0;
        let Some(hz) = self.scan(w) else { return false };
        // Gathering herself for what is ahead: the closer, the more.
        self.ant_to = (1.0 - (hz.edge - self.x) / 18.0).clamp(0.0, 1.0);
        if hz.kind == HKind::Slide {
            if hz.edge - self.x <= 10.0 {
                self.slide_end = hz.end + 4.0;
                self.count(Move::Slide);
                self.set(Act::Slide);
                return true;
            }
            return false;
        }
        if hz.edge - self.x > if hz.kind == HKind::Gap { 36.0 } else { 52.0 } {
            return false;
        }
        // Some walls she runs up instead of jumping (decided once per wall).
        if hz.kind == HKind::Rise && hz.wall && (WALLRUN_MIN..=GEN_WALL + 0.5).contains(&hz.rise) && hz.edge - WALLRUN_OFF - self.x >= -0.5 && unit(hash(hz.key, 0x77, self.salt)) < 0.3 {
            return self.start_wall_run(&hz);
        }
        // Now and then (decided once per obstacle) she picks a showier move where one fits.
        let roll = unit(hash(hz.key, 0x44, self.salt));
        let options: &[Jump] = match hz.kind {
            HKind::Gap if roll < 0.4 && hz.end - hz.edge >= 22.0 => &[DOUBLE, HOP, JUMP, LONG],
            HKind::Gap => &[HOP, JUMP, LONG],
            _ if hz.rise <= 14.0 => &[VAULT, JUMP],
            _ if hz.wall && hz.rise >= 20.0 && roll < 0.6 => &[KICK, JUMP, LONG],
            _ => &[JUMP, LONG],
        };
        let next_x = self.x + self.vx * SUBSTEP;
        // Candidates in order of preference. Over a gap she first tries to keep her speed (a
        // jump that only just makes it, slowing down in the air, looks hesitant).
        let mut cands = [(HOP, FAIL, FAIL); 8];
        let mut n = 0;
        for &mj in options {
            let fast = Jump { vx_min: mj.vx_min.max(mj.vx * 0.9), ..mj };
            let variants: &[Jump] = if hz.kind == HKind::Gap { &[fast, mj] } else { &[mj] };
            for &v in variants {
                let (Some(now), Some(next)) = (self.launch(&hz, v, self.x), self.launch(&hz, v, next_x)) else { continue };
                let a = Self::works(w, &hz, now, v.style);
                // Only needed when this one works now.
                let b = if a == FAIL { FAIL } else { Self::works(w, &hz, next, v.style) };
                cands[n] = (v, a, b);
                n += 1;
            }
        }
        // The first candidate that lands clean (else one that grabs the ledge); she takes off
        // with it at the last moment it still works, so a stronger move that works earlier does
        // not win. While a clean landing is still possible further on, she does not settle for a
        // grab.
        for want in [CLEAN, GRAB] {
            let Some(&(mj, _, later)) = cands[..n].iter().find(|c| c.1 == want) else { continue };
            if later >= want {
                return false;
            }
            if want == GRAB && self.clean_later(w, &hz, options) {
                return false;
            }
            let now = self.launch(&hz, mj, self.x).unwrap();
            self.vx = now.vx;
            self.vy = now.vy;
            self.style = mj.style;
            match mj.style {
                Style::Hop => self.count(Move::Hop),
                Style::Vault => self.count(Move::Vault),
                Style::Jump => self.count(Move::Jump),
                Style::Long => self.count(Move::Long),
                // Counted when the mid-air move happens.
                _ => {}
            }
            self.aer = Aerial::new(mj.style, self.y);
            self.ev = 9.0;
            // How it looks: the variant of the vault or jump, and a front flip on a long one
            // that stays up long enough to finish it.
            self.alt = (hash(hz.key, 0x55, self.salt) % 3) as u8;
            self.flight = Self::flight_time(w, now, mj.style);
            self.flip = 0.0;
            if mj.style == Style::Long && want == CLEAN && self.flight >= FLIP_MIN_AIR && unit(hash(hz.key, 0x66, self.salt)) < 0.5 {
                self.flip = self.flight;
                self.count(Move::Flip);
            }
            self.ant = 0.0;
            self.ant_to = 0.0;
            self.set(Act::Air);
            return true;
        }
        false
    }

    /// How long the planned flight from `b` takes (0 if it does not end on a surface).
    fn flight_time(w: &World, mut b: Body, style: Style) -> f32 {
        let mut aer = Aerial::new(style, b.y);
        for i in 1..=500 {
            match aerial_step(w, &mut b, SUBSTEP, BODY_H, &mut aer) {
                Flight::Flying => {}
                Flight::Landed(_) | Flight::Grab(..) => return i as f32 * SUBSTEP,
                _ => return 0.0,
            }
        }
        0.0
    }

    /// Start running up the wall in front of her: first brake onto its face, then up.
    fn start_wall_run(&mut self, hz: &Hazard) -> bool {
        let face = hz.edge;
        let xt = face - WALLRUN_OFF;
        let d = xt - self.x;
        // Begin once the braking distance (at the current speed) is what is left.
        if d > 0.5 * self.vx * 0.1 || self.vx < 8.0 {
            return false;
        }
        let d = d.max(0.2);
        let ledge = hz.top;
        let t0 = 2.0 * d / self.vx;
        let rise = (ledge - 3.0 - self.y).max(6.0);
        self.wall = WallRun { t0, t1: rise / 40.0, xt: self.x + d, v0: self.vx };
        self.from = (self.x, self.y);
        self.face = face;
        self.ledge = ledge;
        self.count(Move::WallRun);
        self.ant = 0.0;
        self.ant_to = 0.0;
        self.set(Act::WallRun);
        true
    }

    /// Does some move land clean if she runs on a little before taking off?
    fn clean_later(&self, w: &World, hz: &Hazard, options: &[Jump]) -> bool {
        let mut x = self.x + 1.0;
        while x < hz.edge - 1.0 {
            for &mj in options {
                if let Some(b) = self.launch(hz, mj, x) {
                    if Self::works(w, hz, b, mj.style) == CLEAN {
                        return true;
                    }
                }
            }
            x += 1.0;
        }
        false
    }

}

// ---- poses -------------------------------------------------------------------------------------

/// A pose, relative to the point on the ground below the hip. Foot targets are relative to the
/// hip, hand targets to the shoulder; x points forward, y up.
#[derive(Clone, Copy, Debug)]
struct Pose {
    hip_h: f32,
    lean: f32,
    head: f32,
    spin: f32,
    feet: [[f32; 2]; 2],
    hands: [[f32; 2]; 2],
}

const LEG: f32 = 5.6;
const ARM: f32 = 4.5;
const TORSO: f32 = 7.0;
const STRIDE: f32 = 5.2;
const STANCE: f32 = 0.35;

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Pose {
    fn mix(a: &Pose, b: &Pose, t: f32) -> Pose {
        // A limb target goes round the joint (angle and length blended) instead of straight
        // across: a straight line can pass right by the shoulder or hip, where the elbow or
        // knee would flip to the other side in a single frame.
        let m = |p: [f32; 2], q: [f32; 2]| {
            let (rp, rq) = (p[0].hypot(p[1]), q[0].hypot(q[1]));
            if rp < 0.5 || rq < 0.5 {
                return [lerp(p[0], q[0], t), lerp(p[1], q[1], t)];
            }
            let (ap, aq) = (p[1].atan2(p[0]), q[1].atan2(q[0]));
            let mut d = aq - ap;
            if d > std::f32::consts::PI {
                d -= 2.0 * std::f32::consts::PI;
            } else if d < -std::f32::consts::PI {
                d += 2.0 * std::f32::consts::PI;
            }
            let (r, a) = (lerp(rp, rq, t), ap + d * t);
            [r * a.cos(), r * a.sin()]
        };
        Pose {
            hip_h: lerp(a.hip_h, b.hip_h, t),
            lean: lerp(a.lean, b.lean, t),
            head: lerp(a.head, b.head, t),
            spin: lerp(a.spin, b.spin, t),
            feet: [m(a.feet[0], b.feet[0]), m(a.feet[1], b.feet[1])],
            hands: [m(a.hands[0], b.hands[0]), m(a.hands[1], b.hands[1])],
        }
    }
}

const STAND: Pose = Pose { hip_h: 9.6, lean: 0.05, head: 0.0, spin: 0.0, feet: [[1.5, -9.6], [-1.5, -9.6]], hands: [[1.0, -7.0], [-1.0, -7.0]] };
const RISE_HOP: Pose = Pose { hip_h: 9.4, lean: 0.25, head: 0.0, spin: 0.0, feet: [[4.0, -6.5], [-1.5, -7.5]], hands: [[3.0, 3.5], [-2.5, 4.5]] };
const RISE_JUMP: Pose = Pose { hip_h: 9.4, lean: 0.2, head: 0.1, spin: 0.0, feet: [[5.0, -5.0], [-3.5, -7.0]], hands: [[3.5, 4.5], [-3.0, 5.5]] };
const RISE_LONG: Pose = Pose { hip_h: 9.4, lean: 0.45, head: 0.0, spin: 0.0, feet: [[7.5, -4.5], [-7.5, -5.5]], hands: [[4.5, 5.5], [-1.5, 6.5]] };
const DESCEND: Pose = Pose { hip_h: 9.6, lean: 0.12, head: 0.0, spin: 0.0, feet: [[3.5, -9.4], [-2.0, -9.6]], hands: [[3.0, 1.0], [-3.5, 2.5]] };
const VAULTING: Pose = Pose { hip_h: 8.0, lean: 0.95, head: -0.3, spin: 0.0, feet: [[-3.0, -4.0], [-5.5, -3.0]], hands: [[4.0, -7.5], [2.0, -8.0]] };
const SLIDING: Pose = Pose { hip_h: 3.2, lean: -1.3, head: 0.4, spin: 0.0, feet: [[8.5, -2.4], [7.2, -1.8]], hands: [[-3.5, -2.5], [-1.5, -3.5]] };
const CROUCH: Pose = Pose { hip_h: 6.4, lean: 0.55, head: -0.2, spin: 0.0, feet: [[3.0, -6.4], [-2.0, -6.4]], hands: [[3.5, -1.5], [-0.5, -3.0]] };
const TUCK: Pose = Pose { hip_h: 4.6, lean: 1.0, head: -0.5, spin: 0.0, feet: [[3.0, -2.6], [1.5, -3.2]], hands: [[3.5, -3.0], [2.0, -4.0]] };
const HANGING: Pose = Pose { hip_h: 9.0, lean: 0.0, head: -0.2, spin: 0.0, feet: [[-0.5, -9.2], [-2.5, -9.0]], hands: [[3.2, 8.4], [2.2, 8.6]] };
const MANTLE: Pose = Pose { hip_h: 6.0, lean: 0.5, head: -0.2, spin: 0.0, feet: [[4.5, -4.5], [-2.5, -8.0]], hands: [[3.5, -4.5], [2.5, -5.0]] };
const KICKING: Pose = Pose { hip_h: 8.2, lean: -0.2, head: 0.1, spin: 0.0, feet: [[5.8, -3.0], [3.6, -6.4]], hands: [[3.5, 3.5], [1.0, 5.0]] };
/// Vault variants: a speed vault (one hand down, legs swung over to the side), a dive over it
/// (both hands forward, knees tucked).
const SPEED_VAULT: Pose = Pose { hip_h: 8.4, lean: 0.45, head: -0.15, spin: 0.0, feet: [[4.0, -3.0], [-6.5, -5.0]], hands: [[4.2, -7.0], [-2.5, -2.5]] };
const DIVE_VAULT: Pose = Pose { hip_h: 7.6, lean: 1.2, head: -0.4, spin: 0.0, feet: [[-1.0, -3.8], [-3.0, -3.4]], hands: [[5.0, -5.5], [3.8, -6.5]] };
/// A jump with the knees pulled up.
const RISE_TUCK: Pose = Pose { hip_h: 8.4, lean: 0.15, head: 0.0, spin: 0.0, feet: [[3.5, -3.5], [1.0, -3.8]], hands: [[3.0, 3.0], [-2.0, 4.0]] };
/// Taking the impact of a hard landing.
const SQUASH: Pose = Pose { hip_h: 5.2, lean: 0.75, head: -0.3, spin: 0.0, feet: [[3.5, -5.2], [-2.5, -5.2]], hands: [[4.0, -1.5], [0.5, -3.5]] };
/// Feet on a wall face, reaching up; the feet step by `wall_pose`.
const WALLING: Pose = Pose { hip_h: 8.6, lean: 0.15, head: -0.1, spin: 0.0, feet: [[5.2, -6.8], [4.2, -6.8]], hands: [[3.0, 5.0], [2.0, 6.5]] };
const FLIP: Pose = Pose { hip_h: 9.0, lean: 0.9, head: -0.4, spin: 0.0, feet: [[3.0, -3.2], [1.5, -3.8]], hands: [[3.5, -3.0], [2.0, -4.0]] };

/// `base` with a somersault: `u` is how far the turn is (0..1); she tucks in during the middle
/// and is open again at both ends, so the pose does not jump when it starts or ends.
fn tumble(base: Pose, tuck: &Pose, u: f32) -> Pose {
    if u <= 0.0 || u >= 1.0 {
        return base;
    }
    let w = smooth(u / 0.15) * (1.0 - smooth((u - 0.85) / 0.15));
    let mut p = Pose::mix(&base, tuck, w);
    p.spin = -2.0 * std::f32::consts::PI * smooth(u);
    p
}

/// The running cycle at `phase`: the foot on the ground slides back exactly as fast as she runs.
fn run_pose(phase: f32) -> Pose {
    let mut feet = [[0.0; 2]; 2];
    let bob = 0.8 * (4.0 * std::f32::consts::PI * phase).sin();
    let hip_h = 9.0;
    for (i, f) in feet.iter_mut().enumerate() {
        let u = (phase + 0.5 * i as f32).fract();
        if u < STANCE {
            let k = u / STANCE;
            *f = [STRIDE - 2.0 * STRIDE * k, -(hip_h + bob)];
        } else {
            let k = (u - STANCE) / (1.0 - STANCE);
            let lift = (std::f32::consts::PI * k).sin().powf(0.8) * 5.5;
            *f = [-STRIDE + 2.0 * STRIDE * smooth(k), -(hip_h + bob) + lift];
        }
    }
    let a = 2.0 * std::f32::consts::PI * phase;
    let hands = [[5.0 * a.sin() + 1.0, -3.6 - 1.2 * a.cos()], [-5.0 * a.sin() + 1.0, -3.6 + 1.2 * a.cos()]];
    Pose { hip_h: hip_h + bob, lean: 0.2, head: 0.0, spin: 0.0, feet, hands }
}

impl Runner {
    /// Her pose now (before blending from the previous one).
    fn pose(&self, clock: f32) -> Pose {
        match self.act {
            Act::Run => {
                if self.vx < 8.0 {
                    STAND
                } else {
                    // Gathering for a take-off: a little lower and leaning in, feet still on the roof.
                    let mut p = run_pose(self.phase);
                    let a = smooth(self.ant);
                    p.hip_h -= 1.6 * a;
                    p.lean += 0.3 * a;
                    for f in &mut p.feet {
                        f[1] += 1.6 * a;
                    }
                    p
                }
            }
            Act::Air => {
                if self.aer.mode == Mode::KickRise {
                    return KICKING;
                }
                let rise = match (self.style, self.alt) {
                    (Style::Hop, _) => &RISE_HOP,
                    (Style::Long, _) => &RISE_LONG,
                    (Style::Vault, 1) => &SPEED_VAULT,
                    (Style::Vault, 2) => &DIVE_VAULT,
                    (Style::Vault, _) => &VAULTING,
                    (Style::Jump, 1) => &RISE_TUCK,
                    _ => &RISE_JUMP,
                };
                let base = match self.style {
                    Style::Fall => Pose::mix(&RISE_HOP, &DESCEND, smooth((-self.vy) / 60.0)),
                    Style::Vault => Pose::mix(rise, &DESCEND, smooth((-self.vy - 20.0) / 70.0)),
                    _ => Pose::mix(rise, &DESCEND, smooth((-self.vy + 30.0) / 90.0)),
                };
                // The somersault of a double jump (after the push at the apex) or of a flip
                // (a long jump with time to spare); it ends before she lands.
                if self.aer.mode == Mode::DoubleDone {
                    let room = self.flight - (self.t - self.ev) - FLIP_TAIL;
                    let dur = room.min(0.5);
                    if dur >= 0.2 {
                        return tumble(base, &FLIP, self.ev / dur);
                    }
                } else if self.flip > 0.0 {
                    let len = self.flip - FLIP_LEAD - FLIP_TAIL;
                    return tumble(base, &FLIP, (self.t - FLIP_LEAD) / len);
                }
                base
            }
            Act::Land => {
                let k = self.squash();
                Pose::mix(&Pose::mix(&CROUCH, &SQUASH, k), &run_pose(self.phase), smooth(self.t / (0.14 + 0.04 * k)))
            }
            Act::WallRun => {
                let WallRun { t0, t1, .. } = self.wall;
                let mut p = WALLING;
                // Feet step up the face.
                let s = (self.t * 17.0).sin();
                p.feet[0][1] += 2.0 * s;
                p.feet[1][1] -= 2.0 * s;
                let v = (self.t - t0 - t1) / WALLRUN_OVER;
                if self.t < t0 {
                    Pose::mix(&run_pose(self.phase), &p, smooth(self.t / t0))
                } else if v < 0.0 {
                    p
                } else if v < 0.6 {
                    Pose::mix(&p, &MANTLE, smooth(v / 0.6))
                } else {
                    Pose::mix(&MANTLE, &STAND, smooth((v - 0.6) / 0.4))
                }
            }
            Act::Roll => {
                let u = (self.t / 0.34).min(1.0);
                let mut p = TUCK;
                p.spin = -2.0 * std::f32::consts::PI * smooth(u);
                p
            }
            Act::Slide => SLIDING,
            Act::Hang => {
                let mut p = HANGING;
                let sway = (clock * 7.0).sin();
                p.feet[0][0] += 0.8 * sway;
                p.feet[1][0] -= 0.8 * sway;
                p
            }
            Act::Climb => {
                let u = (self.t / CLIMB_T).min(1.0);
                if u < 0.55 {
                    Pose::mix(&HANGING, &MANTLE, smooth(u / 0.5))
                } else {
                    Pose::mix(&MANTLE, &STAND, smooth((u - 0.55) / 0.45))
                }
            }
        }
    }

    /// Which pose family she is in (a change starts a short blend).
    fn key(&self) -> u8 {
        match self.act {
            Act::Air => 10 + self.style as u8 + 20 * (self.aer.mode == Mode::KickRise) as u8 + 40 * (self.aer.mode == Mode::DoubleDone) as u8,
            a => a as u8,
        }
    }
}

/// A skeleton: points relative to the anchor on the ground.
#[derive(Clone, Copy, Default)]
struct Skel {
    hip: [f32; 2],
    neck: [f32; 2],
    head: [f32; 2],
    knee: [[f32; 2]; 2],
    foot: [[f32; 2]; 2],
    elbow: [[f32; 2]; 2],
    hand: [[f32; 2]; 2],
    /// Angle of the head's up axis from vertical (positive = forward) and body spin, for the cap.
    tilt: f32,
    spin: f32,
}

/// Two-bone inverse kinematics: the joint between `a` and `target`; `bend` is the side it bends to.
fn ik(a: [f32; 2], target: [f32; 2], l1: f32, l2: f32, bend: f32) -> ([f32; 2], [f32; 2]) {
    let (dx, dy) = (target[0] - a[0], target[1] - a[1]);
    let d = (dx * dx + dy * dy).sqrt().clamp((l1 - l2).abs() + 0.05, l1 + l2 - 0.02);
    let len = (dx * dx + dy * dy).sqrt();
    // A target close to `a` has no steady direction (the joint would swing round as it passes
    // by): lean it down, more the closer it is, so the joint moves smoothly.
    let e = (1.0 - len / 2.5).clamp(0.0, 1.0);
    let (vx, vy) = (dx, dy - 2.0 * e);
    let vl = (vx * vx + vy * vy).sqrt().max(1e-4);
    let (ux, uy) = (vx / vl, vy / vl);
    let along = (l1 * l1 - l2 * l2 + d * d) / (2.0 * d);
    let up = (l1 * l1 - along * along).max(0.0).sqrt();
    let mid = [a[0] + ux * along - uy * up * bend, a[1] + uy * along + ux * up * bend];
    let end = [a[0] + ux * d, a[1] + uy * d];
    (mid, end)
}

fn skeleton(p: &Pose) -> Skel {
    let hip = [0.0, p.hip_h];
    let neck = [hip[0] + TORSO * p.lean.sin(), hip[1] + TORSO * p.lean.cos()];
    let head = [neck[0] + 3.4 * (p.lean + p.head).sin(), neck[1] + 3.4 * (p.lean + p.head).cos()];
    let mut s = Skel { hip, neck, head, tilt: p.lean + p.head + p.spin, spin: p.spin, ..Skel::default() };
    for i in 0..2 {
        let (knee, foot) = ik(hip, [hip[0] + p.feet[i][0], hip[1] + p.feet[i][1]], LEG, LEG, 1.0);
        s.knee[i] = knee;
        s.foot[i] = foot;
        let (elbow, hand) = ik(neck, [neck[0] + p.hands[i][0], neck[1] + p.hands[i][1]], ARM, ARM, -1.0);
        s.elbow[i] = elbow;
        s.hand[i] = hand;
    }
    if p.spin != 0.0 {
        let c = [hip[0] + 0.5 * (neck[0] - hip[0]), hip[1] + 0.5 * (neck[1] - hip[1])];
        let (sn, cs) = p.spin.sin_cos();
        let rot = |q: [f32; 2]| {
            let (rx, ry) = (q[0] - c[0], q[1] - c[1]);
            [c[0] + rx * cs - ry * sn, c[1] + rx * sn + ry * cs]
        };
        s.hip = rot(s.hip);
        s.neck = rot(s.neck);
        s.head = rot(s.head);
        for i in 0..2 {
            s.knee[i] = rot(s.knee[i]);
            s.foot[i] = rot(s.foot[i]);
            s.elbow[i] = rot(s.elbow[i]);
            s.hand[i] = rot(s.hand[i]);
        }
    }
    s
}

// ---- themes ------------------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Palette {
    sky_top: Col,
    sky_bot: Col,
    orb: Col,
    orb_pos: [f32; 2],
    orb_r: f32,
    far: Col,
    mid: Col,
    near: Col,
    face: [Col; 3],
    roof_top: Col,
    win_lit: Col,
    win_dark: Col,
    cloud: Col,
    runner: Col,
    scarf: Col,
    stars: f32,
    lit: f32,
}

fn lerp3(a: Col, b: Col, t: f32) -> Col {
    [lerp(a[0], b[0], t), lerp(a[1], b[1], t), lerp(a[2], b[2], t)]
}

impl Palette {
    fn mix(a: &Palette, b: &Palette, t: f32) -> Palette {
        Palette {
            sky_top: lerp3(a.sky_top, b.sky_top, t),
            sky_bot: lerp3(a.sky_bot, b.sky_bot, t),
            orb: lerp3(a.orb, b.orb, t),
            orb_pos: [lerp(a.orb_pos[0], b.orb_pos[0], t), lerp(a.orb_pos[1], b.orb_pos[1], t)],
            orb_r: lerp(a.orb_r, b.orb_r, t),
            far: lerp3(a.far, b.far, t),
            mid: lerp3(a.mid, b.mid, t),
            near: lerp3(a.near, b.near, t),
            face: [lerp3(a.face[0], b.face[0], t), lerp3(a.face[1], b.face[1], t), lerp3(a.face[2], b.face[2], t)],
            roof_top: lerp3(a.roof_top, b.roof_top, t),
            win_lit: lerp3(a.win_lit, b.win_lit, t),
            win_dark: lerp3(a.win_dark, b.win_dark, t),
            cloud: lerp3(a.cloud, b.cloud, t),
            runner: lerp3(a.runner, b.runner, t),
            scarf: lerp3(a.scarf, b.scarf, t),
            stars: lerp(a.stars, b.stars, t),
            lit: lerp(a.lit, b.lit, t),
        }
    }
}

const DUSK: Palette = Palette {
    sky_top: [52.0, 44.0, 110.0],
    sky_bot: [240.0, 134.0, 96.0],
    orb: [255.0, 200.0, 124.0],
    orb_pos: [0.70, 0.50],
    orb_r: 9.0,
    far: [132.0, 90.0, 136.0],
    mid: [98.0, 68.0, 118.0],
    near: [68.0, 50.0, 96.0],
    face: [[46.0, 38.0, 74.0], [54.0, 42.0, 82.0], [40.0, 34.0, 66.0]],
    roof_top: [112.0, 84.0, 128.0],
    win_lit: [255.0, 206.0, 120.0],
    win_dark: [30.0, 26.0, 52.0],
    cloud: [236.0, 150.0, 136.0],
    runner: [12.0, 8.0, 24.0],
    scarf: [255.0, 92.0, 72.0],
    stars: 0.0,
    lit: 0.25,
};

const NIGHT: Palette = Palette {
    sky_top: [8.0, 12.0, 34.0],
    sky_bot: [40.0, 56.0, 108.0],
    orb: [232.0, 238.0, 252.0],
    orb_pos: [0.24, 0.22],
    orb_r: 6.0,
    far: [40.0, 54.0, 100.0],
    mid: [30.0, 42.0, 82.0],
    near: [22.0, 32.0, 64.0],
    face: [[24.0, 28.0, 54.0], [28.0, 32.0, 62.0], [20.0, 24.0, 46.0]],
    roof_top: [70.0, 88.0, 138.0],
    win_lit: [255.0, 224.0, 140.0],
    win_dark: [12.0, 16.0, 34.0],
    cloud: [58.0, 72.0, 122.0],
    runner: [4.0, 6.0, 14.0],
    scarf: [255.0, 80.0, 90.0],
    stars: 1.0,
    lit: 0.55,
};

const SUNRISE: Palette = Palette {
    sky_top: [118.0, 168.0, 222.0],
    sky_bot: [255.0, 204.0, 152.0],
    orb: [255.0, 238.0, 176.0],
    orb_pos: [0.30, 0.56],
    orb_r: 10.0,
    far: [196.0, 156.0, 176.0],
    mid: [156.0, 120.0, 152.0],
    near: [116.0, 90.0, 124.0],
    face: [[86.0, 72.0, 104.0], [98.0, 80.0, 112.0], [78.0, 66.0, 94.0]],
    roof_top: [168.0, 136.0, 164.0],
    win_lit: [255.0, 236.0, 176.0],
    win_dark: [62.0, 54.0, 86.0],
    cloud: [255.0, 228.0, 214.0],
    runner: [30.0, 22.0, 46.0],
    scarf: [232.0, 62.0, 72.0],
    stars: 0.0,
    lit: 0.05,
};

const THEMES: [&Palette; 3] = [&DUSK, &NIGHT, &SUNRISE];
/// Distance over which one theme lasts.
const THEME_LEN: f32 = 2800.0;

fn palette_at(dist: f32, first: usize) -> Palette {
    let p = (dist / THEME_LEN).max(0.0);
    let i = p.floor() as usize;
    let frac = p - p.floor();
    let t = smooth((frac - 0.7) / 0.3);
    Palette::mix(THEMES[(i + first) % 3], THEMES[(i + first + 1) % 3], t)
}

// ---- the picture -------------------------------------------------------------------------------

const ROWS: f32 = 230.0;

fn hash(a: i32, b: i32, c: u32) -> u32 {
    let mut h = (a as u32).wrapping_mul(0x9E37_79B1) ^ (b as u32).wrapping_mul(0x85EB_CA6B) ^ c.wrapping_mul(0xC2B2_AE35);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^ (h >> 15)
}

fn unit(h: u32) -> f32 {
    (h >> 8) as f32 / 16_777_216.0
}

fn rgb(c: Col) -> Rgb {
    [c[0].clamp(0.0, 255.0) as u8, c[1].clamp(0.0, 255.0) as u8, c[2].clamp(0.0, 255.0) as u8]
}

/// World to canvas coordinates.
#[derive(Clone, Copy)]
struct View {
    cx: f32,
    cy: f32,
    w: f32,
    h: f32,
}

impl View {
    fn sx(&self, wx: f32) -> f32 {
        wx - self.cx + self.w * 0.5
    }

    fn sy(&self, wy: f32) -> f32 {
        self.h * 0.64 - (wy - self.cy)
    }

    fn visible(&self, x0: f32, x1: f32) -> bool {
        x1 >= self.cx - self.w * 0.5 - 2.0 && x0 <= self.cx + self.w * 0.5 + 2.0
    }
}

struct Canvas {
    w: usize,
    h: usize,
    px: Vec<u8>,
}

impl Canvas {
    fn new(w: usize, h: usize) -> Canvas {
        Canvas { w, h, px: vec![255; w * h * 4] }
    }

    fn put(&mut self, x: i32, y: i32, c: Rgb) {
        if x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h {
            let i = (y as usize * self.w + x as usize) * 4;
            self.px[i] = c[0];
            self.px[i + 1] = c[1];
            self.px[i + 2] = c[2];
        }
    }

    /// `c` over what is there with opacity `a`.
    fn blend(&mut self, x: i32, y: i32, c: Col, a: f32) {
        if x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h {
            let i = (y as usize * self.w + x as usize) * 4;
            for k in 0..3 {
                self.px[i + k] = (self.px[i + k] as f32 * (1.0 - a) + c[k] * a) as u8;
            }
        }
    }

    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: Rgb) {
        for yy in y.max(0)..(y + h).min(self.h as i32) {
            for xx in x.max(0)..(x + w).min(self.w as i32) {
                let i = (yy as usize * self.w + xx as usize) * 4;
                self.px[i] = c[0];
                self.px[i + 1] = c[1];
                self.px[i + 2] = c[2];
            }
        }
    }

    /// A thick line (capsule) between two points in canvas coordinates.
    fn capsule(&mut self, a: [f32; 2], b: [f32; 2], r: f32, c: Rgb) {
        let (x0, x1) = ((a[0].min(b[0]) - r - 1.0).floor() as i32, (a[0].max(b[0]) + r + 1.0).ceil() as i32);
        let (y0, y1) = ((a[1].min(b[1]) - r - 1.0).floor() as i32, (a[1].max(b[1]) + r + 1.0).ceil() as i32);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l2 = (dx * dx + dy * dy).max(1e-6);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let (px, py) = (x as f32 + 0.5 - a[0], y as f32 + 0.5 - a[1]);
                let t = ((px * dx + py * dy) / l2).clamp(0.0, 1.0);
                let (qx, qy) = (px - dx * t, py - dy * t);
                if qx * qx + qy * qy <= r * r {
                    self.put(x, y, c);
                }
            }
        }
    }

    /// A filled ellipse with a soft (one pixel) edge, so it moves smoothly.
    fn ellipse(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, c: Col, a: f32) {
        let r = rx.min(ry);
        for y in (cy - ry - 1.0).floor() as i32..=(cy + ry + 1.0).ceil() as i32 {
            for x in (cx - rx - 1.0).floor() as i32..=(cx + rx + 1.0).ceil() as i32 {
                let (u, v) = ((x as f32 + 0.5 - cx) / rx, (y as f32 + 0.5 - cy) / ry);
                let cover = ((1.0 - (u * u + v * v).sqrt()) * r + 0.5).clamp(0.0, 1.0);
                if cover > 0.0 {
                    self.blend(x, y, c, a * cover);
                }
            }
        }
    }

    /// A one-pixel dot at a fractional position, spread over the pixels it touches.
    fn dot(&mut self, x: f32, y: f32, c: Col, a: f32) {
        let (x0, y0) = ((x - 0.5).floor(), (y - 0.5).floor());
        let (fx, fy) = (x - 0.5 - x0, y - 0.5 - y0);
        let (ix, iy) = (x0 as i32, y0 as i32);
        self.blend(ix, iy, c, a * (1.0 - fx) * (1.0 - fy));
        self.blend(ix + 1, iy, c, a * fx * (1.0 - fy));
        self.blend(ix, iy + 1, c, a * (1.0 - fx) * fy);
        self.blend(ix + 1, iy + 1, c, a * fx * fy);
    }

    /// Column `x` filled from `top` (fractional) down, `cover` of its width.
    fn column(&mut self, x: i32, top: f32, cover: f32, c: Col) {
        let t = top.max(0.0);
        let full = t.ceil() as i32;
        if full > 0 {
            self.blend(x, full - 1, c, cover * (full as f32 - t));
        }
        for y in full.max(0)..self.h as i32 {
            if cover >= 0.999 {
                self.put(x, y, rgb(c));
            } else {
                self.blend(x, y, c, cover);
            }
        }
    }
}

/// A puff of dust.
#[derive(Clone, Copy, Default)]
struct Puff {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    age: f32,
    life: f32,
    size: f32,
}

const PUFFS: usize = 40;

/// A bird on a roof that takes off when she comes near.
#[derive(Clone, Copy, Default)]
struct Bird {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    /// Seconds since it took off; negative while it sits.
    t: f32,
    flap: f32,
    alive: bool,
}

const BIRDS: usize = 7;

/// A speed line (world coordinates).
#[derive(Clone, Copy, Default)]
struct Streak {
    x: f32,
    y: f32,
    len: f32,
    age: f32,
}

const STREAKS: usize = 10;
/// Speed from which the lines show.
const STREAK_V: f32 = 74.0;

/// How she moves through the animation: blending from the previous pose, the scarf.
struct Anim {
    key: u8,
    from: Pose,
    blend: f32,
    shown: Pose,
    scarf: [[f32; 2]; 5],
    clock: f32,
}

pub struct Parkour {
    seed: u64,
    world: World,
    runner: Runner,
    first_theme: usize,
    /// A theme the user picked (index into `THEMES`), else they change along the way.
    locked_theme: Option<usize>,
    /// 0.6 slow, 1.0 normal, 1.4 fast.
    pace_mul: f32,
    canvas: Canvas,
    tex: Option<Texture>,
    zoom: f32,
    /// Camera centre (world).
    cam: [f32; 2],
    /// Her speed, smoothed for the camera.
    cam_v: f32,
    /// What the canvas is drawn shifted by on screen (canvas pixels, 0..1): drawing snaps the
    /// camera to whole pixels and the shift puts back the rest, so the scrolling is smooth.
    sub: [f32; 2],
    anim: Anim,
    puffs: [Puff; PUFFS],
    puff_next: usize,
    dust_clock: f32,
    birds: [Bird; BIRDS],
    bird_clock: u32,
    streaks: [Streak; STREAKS],
    streak_next: usize,
    streak_clock: f32,
    /// Camera shake strength (canvas pixels) and the offset it gives now.
    shake: f32,
    shake_off: [f32; 2],
    /// Plane lights in the night sky: x, y in canvas pixels, direction; `plane_wait` counts down.
    plane: [f32; 3],
    plane_on: bool,
    plane_wait: f32,
    last: Option<Instant>,
    playing: bool,
    size: (u32, u32),
}

/// `x` pulled into `lo..hi`, easing in over the last `soft` units instead of stopping hard.
fn soft_clamp(x: f32, lo: f32, hi: f32, soft: f32) -> f32 {
    let ease = |over: f32| soft * (1.0 - (-over / soft).exp());
    if x > hi - soft {
        hi - soft + ease(x - (hi - soft))
    } else if x < lo + soft {
        lo + soft - ease(lo + soft - x)
    } else {
        x
    }
}

/// Slower than the physics' natural pace, so the wallpaper stays calm.
const TIME_SCALE: f32 = 0.85;

/// Distances are `f32`: far out a step rounds away and she would run on the spot, so the course
/// starts over long before that (after about a day of running).
const START_OVER_AT: f32 = 4.0e6;

impl Parkour {
    /// With the user's options (speed, theme, seed) from the settings.
    pub fn new(area: Area, settings: &Settings) -> Parkour {
        let seed = settings.parkour_seed.unwrap_or_else(crate::scenes::windmill::random_seed);
        let mut s = Parkour::with_seed(area.w, area.h, seed);
        s.set_options(settings);
        s
    }

    /// Speed and theme (the seed is the world's, see `settings_changed`).
    fn set_options(&mut self, settings: &Settings) {
        self.pace_mul = [0.6, 1.0, 1.4][settings.parkour_speed.min(2) as usize];
        self.locked_theme = (settings.parkour_theme > 0).then(|| (settings.parkour_theme as usize - 1).min(2));
    }

    /// The colours at distance `x`: blended themes, or the one theme the user picked.
    fn palette(&self, x: f32) -> Palette {
        match self.locked_theme {
            Some(k) => Palette::mix(THEMES[k], THEMES[k], 0.0),
            None => palette_at(x, self.first_theme),
        }
    }

    pub fn with_seed(w: u32, h: u32, seed: u64) -> Parkour {
        let mut s = Parkour {
            seed,
            world: World::new(seed),
            runner: Runner::new(seed),
            first_theme: (seed % 3) as usize,
            locked_theme: None,
            pace_mul: 1.0,
            canvas: Canvas::new(1, 1),
            tex: None,
            zoom: 1.0,
            cam: [0.0, 60.0],
            cam_v: RUN_V,
            sub: [0.0; 2],
            anim: Anim { key: 0, from: STAND, blend: 1.0, shown: STAND, scarf: [[0.0; 2]; 5], clock: 0.0 },
            puffs: [Puff::default(); PUFFS],
            puff_next: 0,
            dust_clock: 0.0,
            birds: [Bird::default(); BIRDS],
            bird_clock: 0,
            streaks: [Streak::default(); STREAKS],
            streak_next: 0,
            streak_clock: 0.0,
            shake: 0.0,
            shake_off: [0.0; 2],
            plane: [0.0; 3],
            plane_on: false,
            plane_wait: 6.0,
            last: None,
            playing: true,
            size: (0, 0),
        };
        s.layout(w, h);
        s.world.advance(0.0, s.ahead(), 0.0);
        s.cam = [s.runner.x + s.canvas.w as f32 * 0.12, s.runner.y];
        // Start in the middle of the action: run a few seconds ahead.
        for _ in 0..360 {
            s.update(1.0 / 60.0);
        }
        s
    }

    /// The same course from the beginning, with the user's options kept.
    fn start_over(&mut self) {
        let (w, h) = self.size;
        let mut fresh = Parkour::with_seed(w, h, self.seed);
        (fresh.pace_mul, fresh.locked_theme) = (self.pace_mul, self.locked_theme);
        (fresh.playing, fresh.last) = (self.playing, self.last);
        *self = fresh;
    }

    fn ahead(&self) -> f32 {
        self.canvas.w as f32 + 240.0
    }

    /// Integer zoom so that about `ROWS` rows fill the height.
    fn layout(&mut self, w: u32, h: u32) {
        if self.size == (w, h) || w == 0 || h == 0 {
            return;
        }
        self.size = (w, h);
        let zoom = (h as f32 / ROWS).round().max(1.0);
        self.zoom = zoom;
        // One more column and row for the sub-pixel shift.
        let (cw, ch) = ((w as f32 / zoom).ceil() as usize + 1, (h as f32 / zoom).ceil() as usize + 1);
        self.canvas = Canvas::new(cw.max(16), ch.max(16));
        self.tex = None;
    }

    fn spawn_puff(&mut self, x: f32, y: f32, vx: f32, vy: f32, size: f32, life: f32) {
        self.puffs[self.puff_next] = Puff { x, y, vx, vy, age: 0.0, life, size };
        self.puff_next = (self.puff_next + 1) % PUFFS;
    }

    /// Advance the whole thing by `dt` seconds of wall-clock time.
    pub fn update(&mut self, dt: f32) {
        if self.runner.x > START_OVER_AT {
            self.start_over();
        }
        let dt = (dt * TIME_SCALE * self.pace_mul).min(0.1);
        let ahead = self.ahead();
        self.world.advance(self.runner.x, ahead, ahead);
        self.runner.step(&self.world, dt);
        let r = &self.runner;
        // Running cycle follows the real speed, so the foot on the ground does not slide.
        if r.act == Act::Run || r.act == Act::Land {
            let t_cycle = 2.0 * STRIDE * FIG / (STANCE * r.vx.max(8.0));
            self.runner.phase = (self.runner.phase + dt / t_cycle).fract();
        }
        // Dust.
        if let Some(v) = self.runner.landed.take() {
            if v >= 105.0 {
                self.shake = self.shake.max(((v - 90.0) / 45.0).min(2.2));
            }
            let n = 3 + (v / 45.0) as usize;
            for k in 0..n {
                let s = if k % 2 == 0 { 1.0 } else { -1.0 };
                let sp = 8.0 + 6.0 * (k as f32);
                self.spawn_puff(self.runner.x, self.runner.y + 1.0, s * sp * 0.8 + 10.0, 5.0 + 2.0 * k as f32, 1.8 + 0.4 * (k % 3) as f32, 0.55);
            }
        }
        if let Some([bx, by]) = self.runner.burst.take() {
            for k in 0..4 {
                let s = if k % 2 == 0 { 1.0 } else { -1.0 };
                self.spawn_puff(bx, by + 1.0, s * (6.0 + 3.0 * k as f32), 4.0 + 3.0 * k as f32, 1.4, 0.4);
            }
        }
        self.dust_clock += dt;
        let r = &self.runner;
        let (rx, ry, act) = (r.x, r.y, r.act);
        match act {
            Act::Run if self.dust_clock > 0.16 => {
                self.dust_clock = 0.0;
                self.spawn_puff(rx - 3.0, ry + 0.5, -6.0, 4.0, 1.0, 0.4);
            }
            Act::Slide | Act::Roll if self.dust_clock > 0.05 => {
                self.dust_clock = 0.0;
                self.spawn_puff(rx - 4.0, ry + 0.5, -10.0, 6.0, 1.6, 0.5);
            }
            _ => {}
        }
        for p in &mut self.puffs {
            if p.age < p.life {
                p.age += dt;
                p.x += p.vx * dt;
                p.y += p.vy * dt;
                p.vx *= 1.0 - 2.5 * dt;
                p.vy *= 1.0 - 3.0 * dt;
            }
        }
        // Camera: ahead of her, smooth. It follows a smoothed speed (her own changes in steps at
        // take-off and landing) and her drawn position, and only bends near the edges instead of
        // stopping hard.
        let [rx, ry] = self.runner.shown();
        let kv = 1.0 - (-1.2 * dt).exp();
        self.cam_v += (self.runner.vx - self.cam_v) * kv;
        let cols = self.canvas.w as f32;
        let tx = rx + cols * 0.12 + 0.3 * self.cam_v;
        let k = 1.0 - (-2.2 * dt).exp();
        self.cam[0] += (tx - self.cam[0]) * k;
        let (lo, hi) = (rx + cols * 0.02, rx + cols * 0.3);
        self.cam[0] = soft_clamp(self.cam[0], lo, hi, cols * 0.06);
        let ky = 1.0 - (-1.4 * dt).exp();
        self.cam[1] += (ry - self.cam[1]) * ky;
        let rows = self.canvas.h as f32;
        self.cam[1] = soft_clamp(self.cam[1], ry - rows * 0.2, ry + rows * 0.2, rows * 0.05);
        // Pose blending and scarf.
        self.animate(dt);
        self.atmosphere(dt);
    }

    /// A tiny random number from the scene's own counter (deterministic per seed).
    fn rand(&mut self) -> f32 {
        self.bird_clock = self.bird_clock.wrapping_add(1);
        unit(hash(self.bird_clock as i32, 0x31, self.seed as u32))
    }

    /// Birds, speed lines, shake and plane lights. Fixed-size state only, nothing allocated.
    fn atmosphere(&mut self, dt: f32) {
        let (rx, ry, rvx) = (self.runner.x, self.runner.y, self.runner.vx);
        let (cols, rows) = (self.canvas.w as f32, self.canvas.h as f32);
        let night = self.palette(rx).stars;
        // Shake.
        if self.shake > 0.0 {
            self.shake *= (-7.0 * dt).exp();
            let t = self.anim.clock;
            self.shake_off = [(self.shake * (t * 71.0).sin()).round(), (self.shake * (t * 93.0 + 1.0).cos()).round()];
            if self.shake < 0.3 {
                self.shake = 0.0;
                self.shake_off = [0.0; 2];
            }
        }
        // Birds: sit on roofs ahead, scatter when she comes near.
        for i in 0..BIRDS {
            let mut b = self.birds[i];
            if !b.alive || b.x < rx - cols * 0.7 || b.y > ry + rows {
                // New bird on a roof ahead of the screen.
                let x = rx + cols * (0.55 + 0.7 * self.rand());
                if let Some(r) = self.world.roof_at(x) {
                    if x > r.x0 + 4.0 && x < r.x1 - 4.0 && self.world.ground(x) == r.top && self.world.ground(x - 3.0) == r.top && self.world.ground(x + 3.0) == r.top {
                        b = Bird { x, y: r.top, vx: 0.0, vy: 0.0, t: -1.0, flap: 0.0, alive: true };
                    } else {
                        b.alive = false;
                    }
                } else {
                    b.alive = false;
                }
            } else if b.t < 0.0 {
                if rx > b.x - 46.0 {
                    b.t = 0.0;
                    let k = unit(hash(i as i32, self.bird_clock as i32, 5));
                    b.vx = -14.0 + 40.0 * k;
                    b.vy = 38.0 + 30.0 * unit(hash(i as i32, self.bird_clock as i32, 6));
                    b.flap = 6.0 * k;
                }
            } else {
                b.t += dt;
                b.flap += dt * 17.0;
                b.x += b.vx * dt;
                b.y += b.vy * dt;
                b.vy = lerp(b.vy, 16.0, 1.0 - (-1.5 * dt).exp());
                b.vx += 9.0 * dt;
            }
            self.birds[i] = b;
        }
        // Speed lines.
        for s in &mut self.streaks {
            s.age += dt;
        }
        self.streak_clock += dt;
        if rvx >= STREAK_V && self.streak_clock > 0.045 {
            self.streak_clock = 0.0;
            let (a, b) = (self.rand(), self.rand());
            self.streaks[self.streak_next] = Streak { x: rx - 6.0 - 16.0 * a, y: ry + 3.0 + 20.0 * b, len: 7.0 + 8.0 * a, age: 0.0 };
            self.streak_next = (self.streak_next + 1) % STREAKS;
        }
        // Plane lights at night.
        if night > 0.6 {
            if self.plane_on {
                self.plane[0] += self.plane[2] * 11.0 * dt;
                if self.plane[0] < -12.0 || self.plane[0] > cols + 12.0 {
                    self.plane_on = false;
                    self.plane_wait = 25.0 + 40.0 * self.rand();
                }
            } else {
                self.plane_wait -= dt;
                if self.plane_wait <= 0.0 {
                    let dir = if self.rand() < 0.5 { 1.0 } else { -1.0 };
                    let y = rows * (0.08 + 0.2 * self.rand());
                    self.plane = [if dir > 0.0 { -8.0 } else { cols + 8.0 }, y, dir];
                    self.plane_on = true;
                }
            }
        }
    }

    fn animate(&mut self, dt: f32) {
        let a = &mut self.anim;
        a.clock += dt;
        let key = self.runner.key();
        let target = self.runner.pose(a.clock);
        if key != a.key {
            a.from = a.shown;
            a.blend = 0.0;
            a.key = key;
        }
        a.blend = (a.blend + dt / 0.14).min(1.0);
        let mut target = target;
        if a.blend < 1.0 && a.from.spin < -0.05 {
            // Cut short in the middle of a somersault: turn on to the full circle (the same
            // upright pose) instead of winding back.
            target.spin = -2.0 * std::f32::consts::PI;
        }
        a.shown = if a.blend < 1.0 { Pose::mix(&a.from, &target, smooth(a.blend)) } else { target };
        // Scarf: a chain that trails behind the neck.
        let r = &self.runner;
        let sk = skeleton(&a.shown);
        let [rx, ry] = r.shown();
        let base = [rx + sk.neck[0] * FIG - 0.5, ry + sk.neck[1] * FIG + 0.2];
        a.scarf[0] = base;
        let drift = [-(r.vx.max(20.0)) * 0.08, 0.5];
        for i in 1..a.scarf.len() {
            let prev = a.scarf[i - 1];
            let mut d = [a.scarf[i][0] - prev[0] + drift[0] * dt * 8.0, a.scarf[i][1] - prev[1] + drift[1] * dt * 8.0 - 3.0 * dt];
            d[1] += (a.clock * 9.0 + i as f32 * 1.3).sin() * 0.25 * dt * 8.0;
            let l = (d[0] * d[0] + d[1] * d[1]).sqrt().max(1e-3);
            a.scarf[i] = [prev[0] + d[0] / l * 2.7, prev[1] + d[1] / l * 2.7];
        }
    }

    // ---- drawing ------------------------------------------------------------------------------

    /// The camera snapped to whole canvas pixels (see `sub`).
    fn view(&self) -> View {
        let (cx, cy) = (self.cam[0] + self.shake_off[0], self.cam[1] + self.shake_off[1]);
        View { cx: cx.floor(), cy: cy.ceil(), w: self.canvas.w as f32, h: self.canvas.h as f32 }
    }

    fn sx(&self, wx: f32) -> f32 {
        self.view().sx(wx)
    }

    fn sy(&self, wy: f32) -> f32 {
        self.view().sy(wy)
    }

    pub fn draw(&mut self) {
        let (cx, cy) = (self.cam[0] + self.shake_off[0], self.cam[1] + self.shake_off[1]);
        self.sub = [cx - cx.floor(), cy.ceil() - cy];
        let pal = self.palette(self.runner.x);
        self.draw_sky(&pal);
        self.draw_clouds(&pal);
        self.draw_skyline(&pal, 0.12, 0.62, 0.05, 26.0, 20.0, pal.far, 0);
        self.draw_skyline(&pal, 0.25, 0.74, 0.09, 30.0, 26.0, pal.mid, 1);
        self.draw_skyline(&pal, 0.42, 0.86, 0.14, 34.0, 28.0, pal.near, 2);
        self.draw_roofs(&pal);
        self.draw_fog(&pal);
        self.draw_scenery(&pal);
        self.draw_birds(&pal);
        self.draw_streaks();
        self.draw_runner(&pal);
        self.draw_overhead(&pal);
        self.draw_puffs(&pal);
    }

    fn draw_birds(&mut self, pal: &Palette) {
        let c = rgb(lerp3(pal.runner, pal.near, 0.35));
        let birds = self.birds;
        for b in birds {
            if !b.alive {
                continue;
            }
            let (x, y) = (self.sx(b.x).round() as i32, self.sy(b.y).round() as i32);
            if b.t < 0.0 {
                // Sitting: a small lump with a head and a tail.
                self.canvas.rect(x - 1, y - 2, 3, 2, c);
                self.canvas.put(x + 2, y - 3, c);
                self.canvas.put(x - 2, y - 1, c);
            } else {
                // A "v" that flaps.
                let up = b.flap.sin() > 0.0;
                let dy = if up { -1 } else { 1 };
                self.canvas.put(x, y, c);
                self.canvas.put(x - 1, y + dy, c);
                self.canvas.put(x + 1, y + dy, c);
                self.canvas.put(x - 2, y + 2 * dy, c);
                self.canvas.put(x + 2, y + 2 * dy, c);
            }
        }
    }

    fn draw_streaks(&mut self) {
        let streaks = self.streaks;
        for s in streaks {
            if s.age < 0.28 {
                let a = 0.22 * (1.0 - s.age / 0.28);
                let (x, y) = (self.sx(s.x).round() as i32, self.sy(s.y).round() as i32);
                for i in 0..s.len as i32 {
                    self.canvas.blend(x - i, y, [255.0; 3], a);
                }
            }
        }
    }

    fn draw_sky(&mut self, pal: &Palette) {
        let (w, h) = (self.canvas.w, self.canvas.h);
        for y in 0..h {
            let t = (y as f32 / (h as f32 * 0.78)).clamp(0.0, 1.0);
            let c = rgb(lerp3(pal.sky_top, pal.sky_bot, t * t * (3.0 - 2.0 * t)));
            self.canvas.rect(0, y as i32, w as i32, 1, c);
        }
        // Stars.
        if pal.stars > 0.02 {
            for i in 0..70u32 {
                let hx = hash(i as i32, 1, self.seed as u32);
                let hy = hash(i as i32, 2, self.seed as u32);
                let x = (unit(hx) * w as f32 * 1.4 - self.cam[0] * 0.02).rem_euclid(w as f32) + self.sub[0];
                let y = unit(hy) * h as f32 * 0.55 + self.sub[1];
                let tw = 0.6 + 0.4 * (self.anim.clock * 2.0 + i as f32).sin();
                self.canvas.dot(x, y, [255.0, 255.0, 240.0], (pal.stars * tw).clamp(0.0, 1.0) * 0.9);
            }
        }
        // Sun or moon.
        let (ox, oy) = (pal.orb_pos[0] * w as f32 + self.sub[0], pal.orb_pos[1] * h as f32 + self.sub[1]);
        self.canvas.ellipse(ox, oy, pal.orb_r * 1.8, pal.orb_r * 1.8, pal.orb, 0.12);
        self.canvas.ellipse(ox, oy, pal.orb_r, pal.orb_r, pal.orb, 0.95);
        // Plane lights: a red and a white blinking one, a faint white one on the wing.
        if self.plane_on && pal.stars > 0.6 {
            let [px, py, dir] = self.plane;
            let (px, py) = (px + self.sub[0], py + self.sub[1]);
            let tick = self.anim.clock;
            let a = (pal.stars - 0.6) * 2.5;
            self.canvas.dot(px, py, [255.0, 255.0, 255.0], 0.25 * a);
            if (tick * 1.1).fract() < 0.35 {
                self.canvas.dot(px - 3.0 * dir, py, [255.0, 70.0, 70.0], 0.95 * a.min(1.0));
            }
            if (tick * 0.9 + 0.5).fract() < 0.18 {
                self.canvas.dot(px + 2.0 * dir, py, [255.0, 255.0, 255.0], a.min(1.0));
            }
        }
    }

    fn draw_clouds(&mut self, pal: &Palette) {
        let w = self.canvas.w as f32;
        for (layer, par, y_frac, a) in [(0u32, 0.04f32, 0.2f32, 0.35f32), (1, 0.08, 0.34, 0.5)] {
            let cell = 110.0;
            let left = self.cam[0] * par - w * 0.5 - self.sub[0];
            let first = (left / cell).floor() as i32 - 1;
            for ci in first..first + (w / cell) as i32 + 3 {
                let h = hash(ci, layer as i32, self.seed as u32);
                if unit(h) < 0.35 {
                    continue;
                }
                let cx = ci as f32 * cell + unit(h >> 3) * cell * 0.6 - left;
                let cy = self.canvas.h as f32 * (y_frac + 0.12 * unit(h >> 5)) + self.sub[1];
                let s = 0.7 + unit(h >> 7) * 0.7;
                let c = pal.cloud;
                self.canvas.ellipse(cx, cy, 18.0 * s, 3.4 * s, c, a);
                self.canvas.ellipse(cx - 8.0 * s, cy - 2.0 * s, 9.0 * s, 3.0 * s, c, a);
                self.canvas.ellipse(cx + 7.0 * s, cy - 2.6 * s, 8.0 * s, 3.2 * s, c, a);
            }
        }
    }

    /// One layer of far buildings, scrolling at `par` of the camera speed.
    #[allow(clippy::too_many_arguments)]
    fn draw_skyline(&mut self, pal: &Palette, par: f32, base_frac: f32, vpar: f32, hmin: f32, hvar: f32, color: Col, layer: u32) {
        let (w, h) = (self.canvas.w, self.canvas.h);
        // Positions are kept fractional and edges drawn with partial cover, so a layer that
        // scrolls slower than the roofs still glides instead of stepping a pixel at a time.
        let base = h as f32 * base_frac * 0.9 + (self.cam[1] - 60.0) * vpar + self.sub[1];
        let left = self.cam[0] * par - w as f32 * 0.5 - self.sub[0];
        let seg = 56.0;
        let seed = self.seed as u32;
        // Building at world x of this layer: its start, end and top.
        let at = |wx: f32| -> (f32, f32, f32, u32) {
            let si = (wx / seg).floor() as i32;
            let hs = hash(si, layer as i32, seed ^ 0x77);
            let n = 1 + (hs % 3) as i32;
            let part = seg / n as f32;
            let within = wx - si as f32 * seg;
            let k = ((within / part) as i32).min(n - 1);
            let x0 = si as f32 * seg + k as f32 * part;
            let hb = hash(si * 4 + k, layer as i32 + 9, seed);
            (x0, x0 + part, base - (hmin + unit(hb) * hvar), hb)
        };
        let lit = pal.lit * (0.4 + 0.2 * layer as f32);
        let win = lerp3(pal.win_lit, color, 0.45);
        for x in 0..w as i32 {
            let wx = left + x as f32;
            let (_, x1, top, _) = at(wx);
            if x1 < wx + 1.0 {
                // An edge inside this pixel: the two buildings by how much of it each covers.
                let (_, _, top2, _) = at(x1 + 0.01);
                let f = x1 - wx;
                let (hi, lo, fh) = if top < top2 { (top, top2, f) } else { (top2, top, 1.0 - f) };
                self.canvas.column(x, lo, 1.0, color);
                self.canvas.column(x, hi, fh, color);
            } else {
                self.canvas.column(x, top, 1.0, color);
            }
        }
        // Lit windows: one world unit wide every fourth unit, spread over the pixels they touch.
        if layer > 0 && lit > 0.02 {
            let mut i = (left / 4.0).floor() as i32 * 4 + 1;
            while (i as f32) < left + w as f32 + 1.0 {
                let (x0, x1, top, hb) = at(i as f32 + 0.5);
                if i as f32 >= x0 + 1.0 && i as f32 + 1.0 <= x1 - 1.0 {
                    let sx = i as f32 - left;
                    let mut y = 3.0;
                    while top + y < h as f32 {
                        if unit(hash(i >> 2, (y as i32) / 5, hb)) < lit {
                            for dy in [0.5, 1.5] {
                                self.canvas.dot(sx + 0.5, top + y + dy, win, 1.0);
                            }
                        }
                        y += 5.0;
                    }
                }
                i += 4;
            }
        }
    }

    fn draw_roofs(&mut self, pal: &Palette) {
        let v = self.view();
        let h = self.canvas.h as i32;
        let cw = self.canvas.w as i32;
        for r in self.world.chunks.iter().flat_map(|c| c.roofs.iter()) {
            if !v.visible(r.x0, r.x1) {
                continue;
            }
            let (sx0, sx1) = (v.sx(r.x0).round() as i32, v.sx(r.x1).round() as i32);
            let sy = v.sy(r.top).round() as i32;
            let base = pal.face[r.style as usize % 3];
            self.canvas.rect(sx0, sy, sx1 - sx0, h - sy, rgb(base));
            // Parapet, a darker line under it and a lit edge.
            self.canvas.rect(sx0, sy, sx1 - sx0, 2, rgb(pal.roof_top));
            self.canvas.rect(sx0, sy + 2, sx1 - sx0, 1, rgb(lerp3(base, [0.0; 3], 0.35)));
            self.canvas.rect(sx0, sy + 3, 1, h - sy, rgb(lerp3(base, pal.roof_top, 0.3)));
            // Windows on the facade.
            let cols = ((r.x1 - r.x0 - 6.0) / 7.0) as i32;
            let mut j = 0;
            while sy + 7 + j * 9 < h {
                let wy = sy + 7 + j * 9;
                for i in 0..cols {
                    let wx = sx0 + 4 + i * 7;
                    if wx + 3 < 0 || wx > cw {
                        continue;
                    }
                    let lit = unit(hash(r.id as i32 * 31 + i, j, 0x51)) < pal.lit * 0.8 + 0.04;
                    self.canvas.rect(wx, wy, 3, 4, rgb(if lit { pal.win_lit } else { pal.win_dark }));
                }
                j += 1;
            }
        }
    }

    /// Haze toward the bottom: depth between the buildings.
    fn draw_fog(&mut self, pal: &Palette) {
        let (w, h) = (self.canvas.w as i32, self.canvas.h as i32);
        let start = (h as f32 * 0.74) as i32;
        for y in start..h {
            let a = ((y - start) as f32 / (h - start) as f32) * 0.55;
            for x in 0..w {
                self.canvas.blend(x, y, pal.sky_bot, a);
            }
        }
    }

    fn draw_scenery(&mut self, pal: &Palette) {
        let v = self.view();
        let dark = |k: f32| rgb(lerp3(pal.face[0], [0.0; 3], k));
        for r in self.world.chunks.iter().flat_map(|c| c.roofs.iter()) {
            if !v.visible(r.x0, r.x1) {
                continue;
            }
            let base = v.sy(r.top).round() as i32;
            for o in &r.obstacles {
                let x = v.sx(o.x).round() as i32;
                let w = o.w.round() as i32;
                let hi = o.hi.round() as i32;
                let cv = &mut self.canvas;
                match o.kind {
                    Kind::Antenna => {
                        let c = dark(0.5);
                        cv.rect(x, base - hi, 1, hi, c);
                        cv.rect(x - 2, base - hi + 3, 5, 1, c);
                        cv.rect(x - 1, base - hi + 6, 3, 1, c);
                        if (self.anim.clock * 1.4 + o.x).fract() < 0.5 && pal.stars > 0.3 {
                            cv.rect(x, base - hi - 1, 1, 1, [255, 70, 70]);
                        }
                    }
                    Kind::Tower => {
                        let c = dark(0.35);
                        cv.rect(x + 1, base - 10, 1, 10, c);
                        cv.rect(x + w - 2, base - 10, 1, 10, c);
                        cv.rect(x, base - hi + 6, w, 10, c);
                        cv.rect(x + 2, base - hi + 3, w - 4, 3, c);
                    }
                    Kind::Chimney => {
                        cv.rect(x, base - hi, w, hi, rgb(lerp3(pal.face[1], pal.roof_top, 0.15)));
                        cv.rect(x - 1, base - hi, w + 2, 2, rgb(pal.roof_top));
                        cv.rect(x + 1, base - hi + 4, 1, 3, dark(0.4));
                    }
                    Kind::Crate => {
                        cv.rect(x, base - hi, w, hi, rgb(lerp3(pal.face[2], pal.roof_top, 0.25)));
                        cv.rect(x, base - hi, w, 1, rgb(pal.roof_top));
                        cv.rect(x + w / 2, base - hi, 1, hi, dark(0.45));
                        cv.rect(x, base - hi / 2, w, 1, dark(0.45));
                    }
                    Kind::Vent => {
                        cv.rect(x, base - hi, w, hi, rgb(lerp3(pal.face[0], pal.roof_top, 0.35)));
                        cv.rect(x - 1, base - hi, w + 2, 1, rgb(pal.roof_top));
                        let mut yy = base - hi + 2;
                        while yy < base - 1 {
                            cv.rect(x + 2, yy, w - 4, 1, dark(0.5));
                            yy += 2;
                        }
                    }
                    Kind::Wall => {
                        cv.rect(x, base - hi, w, hi, rgb(lerp3(pal.face[1], pal.roof_top, 0.2)));
                        cv.rect(x, base - hi, w, 2, rgb(pal.roof_top));
                        let mut yy = base - hi + 4;
                        while yy < base - 1 {
                            cv.rect(x, yy, w, 1, dark(0.4));
                            yy += 4;
                        }
                    }
                    Kind::Pipe => {}
                }
            }
        }
    }

    /// Pipes are drawn in front of her: she slides under them.
    fn draw_overhead(&mut self, pal: &Palette) {
        let v = self.view();
        let pipe = rgb(lerp3(pal.face[1], pal.roof_top, 0.55));
        let shade = rgb(lerp3(pal.face[0], [0.0; 3], 0.4));
        for r in self.world.chunks.iter().flat_map(|c| c.roofs.iter()) {
            if !v.visible(r.x0, r.x1) {
                continue;
            }
            let base = v.sy(r.top).round() as i32;
            for o in r.obstacles.iter().filter(|o| o.kind == Kind::Pipe) {
                let x = v.sx(o.x).round() as i32;
                let w = o.w.round() as i32;
                let lo = o.lo as i32;
                let cv = &mut self.canvas;
                // Posts at the back plane, the pipe across.
                cv.rect(x + 1, base - lo, 2, lo, shade);
                cv.rect(x + w - 3, base - lo, 2, lo, shade);
                cv.rect(x - 1, base - lo - 4, w + 2, 4, pipe);
                cv.rect(x - 1, base - lo - 4, w + 2, 1, rgb(pal.roof_top));
                cv.rect(x + w / 3, base - lo - 4, 1, 4, shade);
                cv.rect(x + 2 * w / 3, base - lo - 4, 1, 4, shade);
            }
        }
    }

    fn draw_runner(&mut self, pal: &Palette) {
        let r = &self.runner;
        let sk = skeleton(&self.anim.shown);
        // Anchor: feet touch the surface (the limb radius is 1, so lift by one).
        let [rx, ry] = r.shown();
        let ax = self.sx(rx);
        let ay = self.sy(ry) - 1.4;
        let body = rgb(pal.runner);
        let far = rgb(lerp3(pal.runner, pal.near, 0.4));
        let scarf_c = rgb(pal.scarf);
        for i in 1..self.anim.scarf.len() {
            let a = self.anim.scarf[i - 1];
            let b = self.anim.scarf[i];
            let pa = [self.sx(a[0]), self.sy(a[1])];
            let pb = [self.sx(b[0]), self.sy(b[1])];
            self.canvas.capsule(pa, pb, 1.5 - 0.2 * i as f32, scarf_c);
        }
        let hair = [-(1.0 + r.vx.max(0.0) * 0.035), 3.4 + 0.5 * (self.anim.clock * 11.0).sin()];
        draw_figure(&mut self.canvas, &sk, [ax, ay], body, far, hair);
        // The scarf knot at the neck over the body.
        let nk = [ax + sk.neck[0] * FIG, ay - sk.neck[1] * FIG];
        self.canvas.capsule([nk[0] - 0.8, nk[1] + 0.2], [nk[0] + 0.8, nk[1] + 0.2], 1.4, scarf_c);
    }

    fn draw_puffs(&mut self, pal: &Palette) {
        let c = lerp3(pal.roof_top, [255.0; 3], 0.25);
        let puffs = self.puffs;
        for p in puffs {
            if p.age < p.life {
                let k = p.age / p.life;
                let (x, y) = (self.sx(p.x), self.sy(p.y));
                let rad = p.size * (0.7 + 0.9 * k);
                self.canvas.ellipse(x, y, rad, rad, c, 0.6 * (1.0 - k));
            }
        }
    }
}

/// How much larger than the physics skeleton she is drawn (stride is scaled with it).
const FIG: f32 = 1.3;

/// The limbs, torso and head of a skeleton with its ground anchor at `origin` (canvas coordinates),
/// drawn `FIG` times larger. `hair` is how far the ponytail trails (canvas pixels).
fn draw_figure(cv: &mut Canvas, sk: &Skel, origin: [f32; 2], body: Rgb, far: Rgb, hair: [f32; 2]) {
    let at = |p: [f32; 2]| [origin[0] + p[0] * FIG, origin[1] - p[1] * FIG];
    let (ss, sc) = sk.spin.sin_cos();
    let toe = |f: [f32; 2]| [f[0] + 2.4 * sc, f[1] + 2.4 * ss];
    let fl = |a: [f32; 2]| [a[0], a[1]];
    cv.capsule(at(sk.hip), at(sk.knee[1]), 1.5, far);
    cv.capsule(at(sk.knee[1]), at(sk.foot[1]), 1.3, far);
    cv.capsule(fl(at(sk.foot[1])), at(toe(sk.foot[1])), 1.1, far);
    cv.capsule(at(sk.neck), at(sk.elbow[1]), 1.2, far);
    cv.capsule(at(sk.elbow[1]), at(sk.hand[1]), 1.05, far);
    cv.capsule(at(sk.hip), at(sk.neck), 2.1, body);
    cv.capsule(at(sk.hip), at(sk.knee[0]), 1.7, body);
    cv.capsule(at(sk.knee[0]), at(sk.foot[0]), 1.45, body);
    cv.capsule(at(sk.foot[0]), at(toe(sk.foot[0])), 1.2, body);
    cv.capsule(at(sk.neck), at(sk.elbow[0]), 1.35, body);
    cv.capsule(at(sk.elbow[0]), at(sk.hand[0]), 1.2, body);
    let bc = [body[0] as f32, body[1] as f32, body[2] as f32];
    for i in [1, 0] {
        let h = at(sk.hand[i]);
        cv.ellipse(h[0], h[1], 1.5, 1.5, bc, 1.0);
    }
    // Head with a flat cap (short brim forward) and a ponytail that hangs from the back of the
    // head, trailing backwards and down (never up: that reads as ears).
    let hd = at(sk.head);
    let (st, ct) = sk.tilt.sin_cos();
    let fwd = [ct, st];
    let up = [st, ct];
    cv.ellipse(hd[0], hd[1], 3.1, 3.1, bc, 1.0);
    // The cap hugs the top of the skull: wide and low.
    let cap = [hd[0] + up[0] * 1.9 + fwd[0] * 0.2, hd[1] - up[1] * 1.9 + fwd[1] * 0.2];
    cv.ellipse(cap[0], cap[1], 3.3, 1.5, bc, 1.0);
    let brim = [hd[0] + fwd[0] * 2.4 + up[0] * 1.0, hd[1] - fwd[1] * 2.4 - up[1] * 1.0];
    cv.capsule(brim, [brim[0] + fwd[0] * 2.0, brim[1] - fwd[1] * 2.0 + 0.4], 0.55, body);
    // Ponytail: from the nape, hanging down and streaming back.
    let root = [hd[0] - fwd[0] * 2.7 - up[0] * 0.2, hd[1] + fwd[1] * 2.7 + up[1] * 0.2];
    let mid = [root[0] + hair[0] * 0.55, root[1] + hair[1] * 0.45];
    let tip = [root[0] + hair[0], root[1] + hair[1]];
    cv.capsule(root, mid, 1.15, body);
    cv.capsule(mid, tip, 0.85, body);
}

impl Scene for Parkour {
    fn title(&self) -> String {
        crate::library::builtin_title("parkour").unwrap_or_default()
    }

    fn pace(&self) -> Pace {
        if self.playing {
            Pace::Vsync(60)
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

    fn resize(&mut self, w: u32, h: u32, _scale: f32) {
        self.layout(w, h);
    }

    fn render(&mut self, ctx: &mut Ctx) -> Result<bool, String> {
        self.layout(ctx.target.w, ctx.target.h);
        let dt = self.last.map_or(0.0, |l| (ctx.now - l).as_secs_f32()).min(0.25);
        self.last = Some(ctx.now);
        if self.playing {
            self.update(dt);
        }
        self.draw();
        let gpu = ctx.gpu;
        let (w, h) = (self.canvas.w, self.canvas.h);
        if self.tex.as_ref().is_none_or(|t| (t.w as usize, t.h as usize) != (w, h)) {
            self.tex = Some(gpu.texture(w as u32, h as u32, FMT_RGBA8, None, false)?);
        }
        let tex = self.tex.as_ref().unwrap();
        gpu.update(tex, &self.canvas.px, w as u32 * 4);
        let t = &ctx.target;
        let z = self.zoom;
        gpu.begin(t);
        let (ox, oy) = ((self.sub[0] * z).round(), (self.sub[1] * z).round());
        gpu.quad(t, &tex.srv, [0.0, 0.0, 1.0, 1.0], [-ox, -oy, w as f32 * z - ox, h as f32 * z - oy], 1.0, crate::gpu::BLEND_OPAQUE, true);
        Ok(true)
    }

    fn settings_changed(&mut self, old: &Settings, new: &Settings) {
        if new.parkour_seed != old.parkour_seed {
            // A new world: the fixed seed, or a fresh random one when it is set back to random.
            let seed = new.parkour_seed.unwrap_or_else(crate::scenes::windmill::random_seed);
            let (w, h) = self.size;
            let playing = self.playing;
            *self = Parkour::with_seed(w, h, seed);
            self.playing = playing;
        }
        self.set_options(new);
    }

    fn gpu_changed(&mut self, _gpu: &Rc<Gpu>) -> Result<(), String> {
        self.tex = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// All roofs of a long run, made without a world (no trimming).
    fn roofs(seed: u64, until: f32) -> Vec<Roof> {
        let mut g = Gen::new(seed);
        let mut out = Vec::new();
        loop {
            let r = g.take();
            let done = r.x1 > until;
            out.push(r);
            if done {
                return out;
            }
        }
    }

    /// The farthest the strongest jump goes from a take-off at height 0 to a roof `dh` higher.
    fn max_reach(dh: f32) -> Option<f32> {
        let disc = LONG.vy * LONG.vy - 2.0 * GRAV * dh;
        (disc >= 0.0).then(|| LONG.vx * (LONG.vy + disc.sqrt()) / GRAV)
    }

    #[test]
    fn a_very_long_run_starts_over() {
        let mut p = Parkour::with_seed(640, 360, 7);
        p.pace_mul = 1.4;
        p.runner.x = START_OVER_AT + 1.0;
        p.update(1.0 / 60.0);
        assert!(p.runner.x < 10_000.0, "{}", p.runner.x);
        assert_eq!(p.pace_mul, 1.4);
    }

    #[test]
    fn every_gap_step_and_obstacle_is_within_reach() {
        for seed in 0..200u64 {
            let rs = roofs(seed, 50_000.0);
            for pair in rs.windows(2) {
                let (a, b) = (&pair[0], &pair[1]);
                let gap = b.x0 - a.x1;
                let dh = b.top - a.top;
                assert!(gap >= -0.001, "seed {seed}: overlap");
                assert!(b.x1 - b.x0 >= 64.0, "seed {seed}: roof too narrow");
                assert!((28.0..=100.0).contains(&b.top), "seed {seed}: height {}", b.top);
                if gap > 0.0 {
                    assert!(gap >= 6.0 - 0.001, "seed {seed}: sliver gap {gap}");
                    let reach = max_reach(dh).unwrap_or_else(|| panic!("seed {seed}: step {dh} unreachable"));
                    assert!(gap + 8.0 <= 0.95 * reach, "seed {seed}: gap {gap} dh {dh} reach {reach}");
                    assert!(dh <= 14.0, "seed {seed}: step up {dh} across a gap");
                } else {
                    assert!(dh <= GEN_WALL + 0.01, "seed {seed}: wall {dh}");
                    assert!(-dh <= 36.0, "seed {seed}: drop {dh}");
                }
                assert!(jump_ok(gap.max(0.0), dh) || gap == 0.0);
            }
            for r in &rs {
                let mut last_end = r.x0 + 54.0 - 1.0;
                for o in r.obstacles.iter().filter(|o| o.kind != Kind::Antenna && o.kind != Kind::Tower) {
                    assert!(o.x >= r.x0 + 54.0 - 0.001 && o.x + o.w <= r.x1 - 72.0 + 0.001, "seed {seed}: obstacle outside its zone");
                    assert!(o.x >= last_end + 72.0 - 1.0 || o.x >= last_end && last_end < r.x0 + 54.0, "seed {seed}: obstacles too close");
                    last_end = o.x + o.w;
                    match o.kind {
                        Kind::Chimney => assert!(o.hi <= 18.0 && o.w <= 12.0),
                        Kind::Crate => assert!(o.hi <= 12.0 && o.w <= 15.0),
                        Kind::Vent => assert!(o.hi <= 10.0 && o.w <= 18.0),
                        Kind::Wall => assert!(o.hi <= GEN_WALL && o.w >= 8.0),
                        Kind::Pipe => assert!(o.lo >= SLIDE_H + 2.0),
                        _ => {}
                    }
                }
            }
        }
    }

    /// Run the AI over `until` units at a fixed frame time, checking as we go.
    fn run(seed: u64, until: f32, dt: f32) -> Runner {
        let mut w = World::new(seed);
        let mut r = Runner::new(seed);
        let mut seen_x = 0.0f32;
        let mut stall = 0.0;
        let mut max_chunks = 0;
        let mut t = 0.0;
        while r.x < until {
            w.advance(r.x, 700.0, 700.0);
            r.step(&w, dt);
            t += dt;
            max_chunks = max_chunks.max(w.chunk_count());
            assert!(r.y >= 0.0, "seed {seed}: fell to {} at x {}", r.y, r.x);
            assert!(r.x >= seen_x - 0.001, "seed {seed}: ran backwards");
            if r.x > seen_x + 8.0 {
                seen_x = r.x;
                stall = 0.0;
            } else {
                stall += dt;
            }
            assert!(stall < 3.0, "seed {seed}: stuck at x {} ({:?})", r.x, r.act);
            assert!(t < until / 20.0, "seed {seed}: too slow ({} at t {t})", r.x);
        }
        assert_eq!(r.rescues, 0, "seed {seed}: needed a rescue ({:?})", r.moves);
        assert!(max_chunks <= 12, "seed {seed}: {max_chunks} live chunks");
        r
    }

    #[test]
    fn the_runner_never_falls_or_gets_stuck_and_memory_stays_bounded() {
        let mut total = [0u32; MOVES];
        for seed in 0..40u64 {
            let r = run(seed, 30_000.0, if seed % 2 == 0 { 1.0 / 60.0 } else { 1.0 / 25.0 });
            for (t, m) in total.iter_mut().zip(r.moves) {
                *t += m;
            }
        }
        eprintln!("MOVES {total:?}");
        // Every move was used somewhere.
        for (i, n) in total.iter().enumerate() {
            assert!(*n > 0, "move {i} never happened: {total:?}");
        }
    }

    #[test]
    fn a_very_long_run_is_bounded_in_memory() {
        let mut w = World::new(7);
        let mut r = Runner::new(7);
        let mut most = 0;
        while r.x < 300_000.0 {
            w.advance(r.x, 700.0, 700.0);
            r.step(&w, 1.0 / 30.0);
            most = most.max(w.chunk_count());
        }
        assert!(most <= 12, "{most} chunks");
        assert_eq!(r.rescues, 0);
    }

    #[test]
    fn the_same_seed_gives_the_same_world_and_run() {
        assert_eq!(roofs(5, 20_000.0), roofs(5, 20_000.0));
        assert_ne!(roofs(5, 5_000.0), roofs(6, 5_000.0));
        let (a, b) = (run(11, 8_000.0, 1.0 / 60.0), run(11, 8_000.0, 1.0 / 60.0));
        assert_eq!((a.x.to_bits(), a.y.to_bits(), a.moves), (b.x.to_bits(), b.y.to_bits(), b.moves));
        // Chunking does not change the roofs.
        let mut w = World::new(5);
        w.advance(0.0, 5_000.0, 0.0);
        let flat: Vec<Roof> = w.chunks().iter().flat_map(|c| c.roofs.iter().cloned()).collect();
        let long = roofs(5, 5_000.0);
        assert!(flat.iter().zip(&long).all(|(p, q)| p == q));
    }

    #[test]
    fn options_feed_seed_speed_and_theme() {
        let fixed = Settings { parkour_seed: Some(9), parkour_speed: 2, parkour_theme: 2, ..Settings::default() };
        let make = |seed| {
            let mut p = Parkour::with_seed(480, 270, seed);
            p.set_options(&fixed);
            p
        };
        let (mut a, mut b) = (make(9), make(3));
        // Changing the seed setting remakes the world: it then replays seed 9 exactly.
        b.settings_changed(&Settings { parkour_seed: Some(3), ..fixed.clone() }, &fixed);
        for _ in 0..600 {
            a.update(1.0 / 60.0);
            b.update(1.0 / 60.0);
        }
        assert_eq!((a.runner.x.to_bits(), a.runner.y.to_bits()), (b.runner.x.to_bits(), b.runner.y.to_bits()));
        assert_eq!(b.seed, 9);
        // Fast runs further than slow in the same time; a picked theme never changes.
        let mut slow = make(9);
        slow.set_options(&Settings { parkour_speed: 0, ..fixed.clone() });
        let mut fast = make(9);
        for _ in 0..600 {
            slow.update(1.0 / 60.0);
            fast.update(1.0 / 60.0);
        }
        assert!(fast.runner.x > slow.runner.x * 1.5);
        assert_eq!(fast.palette(10.0).sky_top, fast.palette(THEME_LEN * 3.9).sky_top);
        assert_eq!(fast.palette(0.0).sky_top, NIGHT.sky_top);
    }

    #[test]
    fn feet_are_on_the_ground_while_running() {
        for i in 0..100 {
            let phase = i as f32 / 100.0;
            let sk = skeleton(&run_pose(phase));
            let low = sk.foot[0][1].min(sk.foot[1][1]);
            assert!(low > -0.05, "foot sank at {phase}: {low}");
            // One foot or the other is on the ground during stance.
            let stance = (phase.fract() < STANCE - 0.02) || ((phase + 0.5).fract() < STANCE - 0.02);
            if stance {
                assert!(low.abs() < 0.05, "foot floats at {phase}: {low}");
            }
        }
    }

    #[test]
    fn themes_change_gradually_over_distance() {
        let a = palette_at(THEME_LEN * 0.5, 0);
        let b = palette_at(THEME_LEN * 0.85, 0);
        let c = palette_at(THEME_LEN * 1.5, 0);
        assert_eq!(a.sky_top, DUSK.sky_top);
        assert!(b.sky_top[2] < a.sky_top[2] && b.sky_top[2] > NIGHT.sky_top[2]);
        assert_eq!(c.sky_top, NIGHT.sky_top);
    }

    /// Write a PNG with stored blocks (no compression): enough to look at test pictures.
    fn png(path: &std::path::Path, w: usize, h: usize, rgba: &[u8], up: usize) {
        fn crc(bytes: &[u8]) -> u32 {
            let mut c = 0xFFFF_FFFFu32;
            for &b in bytes {
                c ^= b as u32;
                for _ in 0..8 {
                    c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
                }
            }
            !c
        }
        let (ow, oh) = (w * up, h * up);
        let mut raw = Vec::with_capacity((ow * 3 + 1) * oh);
        for y in 0..oh {
            raw.push(0);
            for x in 0..ow {
                let i = ((y / up) * w + x / up) * 4;
                raw.extend_from_slice(&rgba[i..i + 3]);
            }
        }
        let mut z = vec![0x78, 0x01];
        let mut chunks = raw.chunks(65_535).peekable();
        while let Some(c) = chunks.next() {
            z.push(chunks.peek().is_none() as u8);
            z.extend_from_slice(&(c.len() as u16).to_le_bytes());
            z.extend_from_slice(&(!(c.len() as u16)).to_le_bytes());
            z.extend_from_slice(c);
        }
        let (mut a, mut b) = (1u32, 0u32);
        for &v in &raw {
            a = (a + v as u32) % 65_521;
            b = (b + a) % 65_521;
        }
        z.extend_from_slice(&((b << 16) | a).to_be_bytes());
        let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        let mut put = |tag: &[u8; 4], data: &[u8]| {
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            let mut body = tag.to_vec();
            body.extend_from_slice(data);
            out.extend_from_slice(&body);
            out.extend_from_slice(&crc(&body).to_be_bytes());
        };
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&(ow as u32).to_be_bytes());
        ihdr.extend_from_slice(&(oh as u32).to_be_bytes());
        ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
        put(b"IHDR", &ihdr);
        put(b"IDAT", &z);
        put(b"IEND", &[]);
        std::fs::write(path, out).unwrap();
    }

    /// With `WM_PARKOUR_PNG=<folder>` set, writes all poses side by side.
    #[test]
    fn pose_sheet() {
        let Ok(dir) = std::env::var("WM_PARKOUR_PNG") else { return };
        let poses: Vec<Pose> = vec![
            run_pose(0.0), run_pose(0.15), run_pose(0.3), run_pose(0.42), run_pose(0.6), run_pose(0.8),
            STAND, RISE_HOP, RISE_JUMP, RISE_LONG, DESCEND, VAULTING, SPEED_VAULT, DIVE_VAULT, RISE_TUCK, SQUASH, WALLING, SLIDING, CROUCH, TUCK, HANGING, MANTLE,
        ];
        let (w, h) = (poses.len() * 28 + 8, 48);
        let mut cv = Canvas::new(w, h);
        cv.rect(0, 0, w as i32, h as i32, [200, 200, 210]);
        cv.rect(0, 40, w as i32, 8, [90, 90, 110]);
        for (i, p) in poses.iter().enumerate() {
            let sk = skeleton(p);
            draw_figure(&mut cv, &sk, [18.0 + 28.0 * i as f32, 38.6], [20, 20, 30], [70, 70, 90], [-2.0, 3.4]);
        }
        png(&std::path::Path::new(&dir).join("poses.png"), w, h, &cv.px, 5);
    }

    /// With `WM_PARKOUR_PNG=<folder>` set, writes a few frames of a run there to look at.
    #[test]
    fn render_frames_and_never_panics() {
        let mut s = Parkour::with_seed(960, 540, 3);
        let dir = std::env::var("WM_PARKOUR_PNG").ok();
        let mut n = 0;
        for frame in 0..900 {
            s.update(1.0 / 60.0);
            s.draw();
            if let Some(d) = &dir {
                if frame % 30 == 0 && n < 30 {
                    png(&std::path::Path::new(d).join(format!("parkour{n:02}.png")), s.canvas.w, s.canvas.h, &s.canvas.px, 3);
                    n += 1;
                }
            }
        }
        assert!(s.runner.x > 500.0);
    }

    /// With `WM_PARKOUR_PNG=<folder>` set, writes one frame of each special moment.
    #[test]
    fn special_moments() {
        let Ok(dir) = std::env::var("WM_PARKOUR_PNG") else { return };
        let mut got = std::collections::HashSet::new();
        for seed in 0..60u64 {
            if got.len() >= 10 {
                break;
            }
            let mut s = Parkour::with_seed(960, 540, seed);
            for _ in 0..30_000 {
                s.update(1.0 / 60.0);
                let r = &s.runner;
                let mut tags: Vec<&str> = Vec::new();
                if r.aer.mode == Mode::KickRise && r.act == Act::Air && r.ev > 0.03 {
                    tags.push("kick");
                }
                if r.aer.mode == Mode::DoubleDone && r.act == Act::Air && r.ev > 0.2 && r.ev < 0.25 {
                    tags.push("double");
                }
                if s.birds.iter().any(|b| b.alive && b.t > 0.3 && b.t < 0.6 && (s.sx(b.x) as i32) < s.canvas.w as i32) {
                    tags.push("birds");
                }
                if s.plane_on && s.palette(r.x).stars > 0.9 {
                    tags.push("plane");
                }
                if r.vx > STREAK_V + 6.0 && s.streaks.iter().filter(|k| k.age < 0.2).count() > 2 {
                    tags.push("speed");
                }
                if s.shake > 1.5 {
                    tags.push("shake");
                }
                for t in tags {
                    if got.insert(t) {
                        s.draw();
                        png(&std::path::Path::new(&dir).join(format!("moment_{t}.png")), s.canvas.w, s.canvas.h, &s.canvas.px, 4);
                    }
                }
            }
        }
        eprintln!("moments: {got:?}");
    }

    /// World positions of every joint of the pose she is drawn in.
    fn joints(s: &Parkour) -> Vec<[f32; 2]> {
        let sk = skeleton(&s.anim.shown);
        let [rx, ry] = s.runner.shown();
        let mut v = vec![sk.hip, sk.neck, sk.head];
        v.extend_from_slice(&sk.knee);
        v.extend_from_slice(&sk.foot);
        v.extend_from_slice(&sk.elbow);
        v.extend_from_slice(&sk.hand);
        v.iter().map(|p| [rx + p[0] * FIG, ry + p[1] * FIG]).collect()
    }

    /// Joints relative to where she is drawn.
    fn rel_joints(s: &Parkour) -> Vec<[f32; 2]> {
        let [rx, ry] = s.runner.shown();
        joints(s).iter().map(|p| [p[0] - rx, p[1] - ry]).collect()
    }

    #[test]
    fn she_never_teleports_and_the_pose_never_snaps() {
        let (mut frames, mut over, mut worst, mut step) = (0u32, 0u32, 0.0f32, 0.0f32);
        for seed in 0..10u64 {
            let mut s = Parkour::with_seed(480, 270, seed);
            let (mut prev, mut at) = (rel_joints(&s), s.runner.shown());
            for _ in 0..20_000 {
                s.update(1.0 / 60.0);
                let (j, p) = (rel_joints(&s), s.runner.shown());
                let w = prev.iter().zip(&j).map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1])).fold(0.0, f32::max);
                frames += 1;
                over += (w > 8.0) as u32;
                worst = worst.max(w);
                step = step.max((p[0] - at[0]).hypot(p[1] - at[1]));
                (prev, at) = (j, p);
            }
        }
        // The fastest she goes is a long jump (about 170 units/s, 2.4 per frame, a bit more while the
        // drawing catches up with a step up); that step used to be a jump of up to 8.
        assert!(step < 4.0, "she moved {step} in one frame");
        // Limbs are fast in a somersault or a roll, but nothing jumps: no frame over 16 units, and
        // the quick ones are rare (before the pose fixes this was one frame in 70).
        assert!(worst < 16.0, "a joint moved {worst} in one frame");
        assert!(over * 2000 < frames, "{over} of {frames} frames with a joint over 8 units");
    }

    /// Every substep of the runner: where she is drawn moves smoothly, and a wall run ends on the
    /// wall's top.
    #[test]
    fn the_wall_run_and_flip_are_smooth_and_land_on_their_feet() {
        let (mut runs, mut flips) = (0, 0u32);
        for seed in 0..30u64 {
            let mut w = World::new(seed);
            let mut r = Runner::new(seed);
            let mut at = r.shown();
            let mut was = Act::Run;
            let mut wall_x = f32::MIN;
            while r.x < 12_000.0 {
                w.advance(r.x, 700.0, 700.0);
                r.step(&w, SUBSTEP);
                let p = r.shown();
                assert!((p[0] - at[0]).hypot(p[1] - at[1]) < 2.0, "seed {seed}: jumped {} at x {} in {:?} vy {} snap {} p {:?} at {:?} prev {:?} cur {} {} style {:?} mode {}", (p[0] - at[0]).hypot(p[1] - at[1]), r.x, r.act, r.vy, r.snap, p, at, r.prev, r.x, r.y, r.style, r.aer.mode as u8);
                at = p;
                if r.act == Act::WallRun {
                    assert!(r.x >= wall_x - 0.001, "seed {seed}: ran backwards on the wall");
                    wall_x = r.x;
                    assert!(r.y >= r.from.1 - 0.001 && r.y <= r.ledge + 0.001, "seed {seed}: left the wall");
                }
                if was == Act::WallRun && r.act != Act::WallRun {
                    runs += 1;
                    assert_eq!(r.act, Act::Run);
                    assert!((r.y - r.ledge).abs() < 0.01 && (w.ground(r.x) - r.y).abs() < 0.6, "seed {seed}: not on the wall top");
                    wall_x = f32::MIN;
                }
                was = r.act;
            }
            assert_eq!(r.rescues, 0);
            flips += r.moves[Move::Flip as usize];
        }
        assert!(runs > 20 && flips > 0, "wall runs {runs}, flips {flips}");
    }

    #[test]
    fn the_new_moves_happen_and_replay_exactly() {
        let go = |seed| {
            let mut s = Parkour::with_seed(480, 270, seed);
            for _ in 0..30_000 {
                s.update(1.0 / 60.0);
            }
            s
        };
        let (a, b) = (go(4), go(4));
        assert_eq!(a.runner.moves, b.runner.moves);
        assert_eq!((a.runner.x.to_bits(), a.runner.y.to_bits(), a.runner.cruise.to_bits()), (b.runner.x.to_bits(), b.runner.y.to_bits(), b.runner.cruise.to_bits()));
        assert_eq!(a.anim.shown.hands, b.anim.shown.hands);
        let mut total = [0u32; MOVES];
        for seed in 0..12u64 {
            for (t, m) in total.iter_mut().zip(go(seed).runner.moves) {
                *t += m;
            }
        }
        assert!(total[Move::WallRun as usize] > 0 && total[Move::Flip as usize] > 0 && total[Move::Vault as usize] > 0, "{total:?}");
    }

    #[test]
    fn her_pace_varies_gently() {
        let mut w = World::new(2);
        let mut r = Runner::new(2);
        let (mut lo, mut hi, mut last, mut jump) = (f32::MAX, f32::MIN, r.cruise, 0.0f32);
        while r.x < 20_000.0 {
            w.advance(r.x, 700.0, 700.0);
            r.step(&w, SUBSTEP);
            lo = lo.min(r.cruise);
            hi = hi.max(r.cruise);
            jump = jump.max((r.cruise - last).abs());
            last = r.cruise;
        }
        assert!(lo >= RUN_V * CRUISE_MIN - 0.01 && hi <= RUN_V * CRUISE_MAX + 0.01, "{lo} {hi}");
        assert!(hi - lo > 8.0, "pace hardly changes: {lo}..{hi}");
        assert!(jump <= CRUISE_RATE * SUBSTEP + 1e-4, "pace changed by {jump} in one step");
    }

    #[test]
    fn landings_squash_by_their_impact_and_a_somersault_starts_and_ends_open() {
        let mut r = Runner::new(1);
        r.act = Act::Land;
        r.t = 0.0;
        r.impact = 60.0;
        let soft = r.pose(0.0).hip_h;
        r.impact = 140.0;
        let hard = r.pose(0.0).hip_h;
        assert!(hard < soft - 0.5, "{hard} vs {soft}");
        let tau = 2.0 * std::f32::consts::PI;
        let (a, b) = (tumble(DESCEND, &FLIP, 0.001), tumble(DESCEND, &FLIP, 0.999));
        assert!((a.hip_h - DESCEND.hip_h).abs() < 0.05 && a.spin.abs() < 0.01);
        assert!((b.hip_h - DESCEND.hip_h).abs() < 0.05 && (b.spin + tau).abs() < 0.01);
        assert_eq!(tumble(DESCEND, &FLIP, 1.0).spin, 0.0);
    }

}
