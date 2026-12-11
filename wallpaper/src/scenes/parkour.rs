//! Parkour runner: a small figure sprints endlessly across procedurally generated rooftops,
//! jumping gaps, hurdling roof equipment, sliding under ducts and climbing walls. Nobody steers her: an
//! AI looks ahead, picks a move and times it.
//!
//! The file has three parts:
//! * the **world**: seeded generator that emits roofs in chunks ahead of the camera (chunks behind
//!   it are dropped, so memory stays constant). Every gap, step and obstacle is chosen inside
//!   what the runner can really do ([`jump_ok`], `MAX_WALL`, obstacle sizes with margin);
//! * the **runner**: fixed-step physics (120 Hz) and the look-ahead AI. The AI plans a jump by
//!   simulating it with the very same flight code it later flies, so a planned jump lands where
//!   the plan says. A catalog of techniques adds silhouettes, timed recovery and real ledge
//!   contacts without inventing unsupported forces for the visual variants;
//! * the **drawing**: everything into a small canvas (about 230 rows) that is enlarged by an
//!   integer factor without smoothing, like the cat house. Procedural limb animation with
//!   soft-edged limbs (so slow and sub-pixel movement stays smooth), parallax skyline and
//!   clouds, three colour themes that blend over distance, dust puffs.
//!
//! Units are canvas pixels, y points up. Her collision height is 22; drawn she is about 27 tall.
//! Speeds are per second of the physics, which runs `TIME_SCALE` times as fast as the clock.
//!
//! To look at it without starting the program, run the tests with `WM_PARKOUR_PNG=<folder>`: they
//! write poses, recorded film strips of every technique, a contact sheet with a row legend,
//! jumps frame by frame, landscape review frames and the documentation picture.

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
/// Her sprinting speed. Every horizontal distance of the course (gaps, roofs, spacing, look-ahead)
/// is in proportion to it, so the jumps keep their margins.
const RUN_V: f32 = 80.0;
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
const LOOK: f32 = 112.0;
/// Roof kept free of obstacles after the near edge and before the far edge, and between obstacles.
const LEAD: f32 = 68.0;
const TAIL: f32 = 90.0;
const SPACING: f32 = 90.0;
/// She wants this much flat roof ahead of where a jump lands.
const RUNOUT: f32 = 40.0;
/// Her cruising speed drifts between these multiples of `RUN_V` from section to section (easier
/// and quicker stretches), changing by at most `CRUISE_RATE` units/s per second.
const CRUISE_MIN: f32 = 0.88;
const CRUISE_MAX: f32 = 1.14;
const CRUISE_RATE: f32 = 6.0;
const SECTION: f32 = 520.0;
/// On the roof she builds up from her cruising speed to this multiple of it (a full sprint on a
/// long roof), gaining `SPRINT_ACC` units/s per second.
const SPRINT: f32 = 1.18;
const SPRINT_ACC: f32 = 34.0;
/// Below her cruising speed (after a short jump or a climb) she gets back up to it this fast.
const PICK_UP: f32 = 230.0;
/// The most speed she carries from the run into a jump.
const CARRY_MAX: f32 = 108.0;
/// A glance back over the shoulder, now and then on a free stretch (seconds).
const GLANCE_T: f32 = 0.95;
/// Wall run: the wall faces she runs up are this high (feet to ledge), and the time spent
/// getting over the edge afterwards.
const WALLRUN_MIN: f32 = 12.0;
const WALLRUN_OVER: f32 = 0.28;
/// Shortest slide, the roll, and how fast she goes up a wall face.
const SLIDE_T: f32 = 0.34;
const ROLL_T: f32 = 0.34;
/// From this share of a roll on she can jump or slide out of it.
const ROLL_OUT: f32 = 0.55;
/// The fastest the drawing catches up after her body stepped up onto an edge (units/s).
const CATCH_UP: f32 = 55.0;
const WALL_UP: f32 = 50.0;
/// How far from the wall face her body is while her feet are on it.
const WALLRUN_OFF: f32 = 7.0;
/// A jump gets a somersault when it stays in the air at least this long (seconds).
const FLIP_MIN_AIR: f32 = 0.84;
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
    /// Legacy arcade double jump: a deliberately nonphysical second impulse at the apex.
    /// Kept for replay/behaviour compatibility, not advertised as a real parkour technique.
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

const HOP: Jump = Jump { vy: 95.0, vx: 70.0, vx_min: 30.0, style: Style::Hop };
const VAULT: Jump = Jump { vy: 105.0, vx: 82.0, vx_min: 82.0, style: Style::Vault };
const JUMP: Jump = Jump { vy: 125.0, vx: 88.0, vx_min: 38.0, style: Style::Jump };
const LONG: Jump = Jump { vy: 140.0, vx: 120.0, vx_min: 50.0, style: Style::Long };
const DOUBLE: Jump = Jump { vy: 118.0, vx: 90.0, vx_min: 42.0, style: Style::Double };
const KICK: Jump = Jump { vy: 125.0, vx: 78.0, vx_min: 78.0, style: Style::Kick };
/// The second push of a double jump (set at the apex).
const DOUBLE_VY: f32 = 72.0;
/// The push off a wall face, the slow forward drift while she goes up along it, and the speed
/// she picks up again as soon as she is over the edge.
const KICK_VY: f32 = 112.0;
const KICK_PUSH: f32 = 14.0;
const KICK_EXIT: f32 = 72.0;
/// She has to be this far above her take-off before a kick can happen (feet on the wall, not floor).
const KICK_MIN_UP: f32 = 5.0;

/// Outcomes of a planned jump, better ones larger.
const FAIL: u8 = 0;
const GRAB: u8 = 1;
const CLEAN: u8 = 2;

/// Whether a gap of `gap` units to a roof `dh` higher (negative = lower) is within reach of the
/// strongest jump with margin (12 units of landing room, 10 % of speed, 6 units of apex). The
/// generator never emits anything that fails this; the AI has the full jump on top of it.
pub fn jump_ok(gap: f32, dh: f32) -> bool {
    let disc = LONG.vy * LONG.vy - 2.0 * GRAV * dh;
    if dh + 6.0 > LONG.vy * LONG.vy / (2.0 * GRAV) || disc < 0.0 {
        return false;
    }
    let t = (LONG.vy + disc.sqrt()) / GRAV;
    gap + 12.0 <= 0.9 * LONG.vx * t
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
    LowWall,
    AirConditioner,
    Skylight,
    LongCrate,
    Bulkhead,
    Sign,
    Scaffold,
    /// Back-plane details, never invisible collision geometry.
    Billboard,
    Crane,
    FireEscape,
    Railing,
}

impl Kind {
    fn solid(self) -> bool {
        matches!(self, Kind::Chimney | Kind::Crate | Kind::Vent | Kind::Wall
            | Kind::LowWall | Kind::AirConditioner | Kind::Skylight | Kind::LongCrate | Kind::Bulkhead)
    }

    fn overhead(self) -> bool {
        matches!(self, Kind::Pipe | Kind::Sign | Kind::Scaffold)
    }

    fn wall(self) -> bool {
        matches!(self, Kind::Wall | Kind::Bulkhead)
    }
}

/// Collision envelopes shared by generation and the exhaustive obstacle fixtures. Keeping
/// lengths below 32 leaves take-off and run-out margins for the existing simulated flights.
const OBSTACLES: [(Kind, f32, f32, f32, f32, f32); 12] = [
    (Kind::Chimney, 9.0, 12.0, 0.0, 15.0, 18.0),
    (Kind::Crate, 11.0, 15.0, 0.0, 8.0, 12.0),
    (Kind::Vent, 14.0, 18.0, 0.0, 7.0, 10.0),
    (Kind::Pipe, 18.0, 26.0, SLIDE_H + 5.5, 23.0, 23.0),
    (Kind::Wall, 8.0, 10.0, 0.0, 20.0, GEN_WALL),
    (Kind::LowWall, 12.0, 18.0, 0.0, 9.0, 12.0),
    (Kind::AirConditioner, 16.0, 21.0, 0.0, 8.0, 11.0),
    (Kind::Skylight, 18.0, 24.0, 0.0, 7.0, 10.0),
    (Kind::LongCrate, 28.0, 32.0, 0.0, 8.0, 10.0),
    (Kind::Bulkhead, 10.0, 14.0, 0.0, 21.0, GEN_WALL),
    (Kind::Sign, 20.0, 28.0, SLIDE_H + 5.5, 24.0, 24.0),
    (Kind::Scaffold, 24.0, 32.0, SLIDE_H + 5.5, 27.0, 27.0),
];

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
    /// Facade in the low radix-3 digit, traversable roof profile in the high digit.
    pub style: u8,
    pub obstacles: Vec<Obstacle>,
}

impl Roof {
    /// All profiles begin and end at `top`; gap feasibility therefore retains exactly the
    /// old contract. An obstacle-free central section carries the profile, with flat runway
    /// on both sides. Gradients are at most 1:8 and terrace risers are below STEP.
    fn surface(&self, x: f32) -> f32 {
        let len = self.x1 - self.x0 - LEAD - TAIL;
        if self.style < 3 || len < 48.0 {
            return self.top;
        }
        let u = ((x - self.x0 - LEAD) / len).clamp(0.0, 1.0);
        let height = (len * 0.03125).min(5.0);
        let offset = match self.style / 3 {
            1 | 4 => height * (1.0 - (2.0 * u - 1.0).abs()),
            2 => {
                if (0.25..0.75).contains(&u) { 2.0 }
                else if (0.125..0.875).contains(&u) { 1.0 }
                else { 0.0 }
            }
            // A shallow sawtooth ramp: the short return is still no steeper than 1:8.
            3 => height * if u < 0.75 { u / 0.75 } else { (1.0 - u) / 0.25 },
            _ => 0.0,
        };
        self.top + offset
    }
}

/// A stretch of the world. `end` is where the next chunk's first roof starts (so the gap after
/// the last roof belongs to this chunk).
#[derive(Clone, PartialEq, Debug)]
pub struct Chunk {
    pub end: f32,
    pub roofs: Vec<Roof>,
}

const CHUNK_LEN: f32 = 300.0;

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
        let a = 0.5 + 0.5 * (x * 0.0034 + self.phase).sin();
        let b = 0.5 + 0.5 * (x * 0.00136 + self.phase * 1.7).sin();
        let mut d = ((0.6 * a + 0.4 * b - 0.2) / 0.65).clamp(0.0, 1.0);
        let m = (x + self.phase * 375.0).rem_euclid(3000.0);
        if m > 2550.0 {
            let w = (m - 2550.0) / 450.0;
            d *= 1.0 - 0.85 * (std::f32::consts::PI * w).sin();
        }
        d * (x / 1125.0).clamp(0.3, 1.0)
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
            gap = rng.range(8.0, 20.0 + 62.0 * d as f64) as f32;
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
        let w = 80.0 + rng.range(0.0, 62.0 + 162.0 * (1.0 - 0.6 * d as f64)) as f32;
        let x1 = x0 + w;
        let style = rng.below(if w >= 240.0 { 15 } else { 3 }) as u8;
        let mut obstacles = Vec::new();
        // Obstacles only on roofs with room for take-off, landing and rolling around them.
        if style < 3 && w >= LEAD + 32.0 + TAIL {
            let mut cur = x0 + LEAD + rng.range(0.0, 17.0) as f32;
            let end_lim = x1 - TAIL;
            loop {
                let (kind, w0, w1, lo, h0, h1) = OBSTACLES[rng.below(OBSTACLES.len())];
                let ow = rng.range(w0 as f64, w1 as f64) as f32;
                let hi = rng.range(h0 as f64, h1 as f64) as f32;
                if cur + ow > end_lim {
                    break;
                }
                // Easy stretches have fewer of them.
                if rng.next_f64() < 0.75 - 0.3 * (1.0 - d as f64) {
                    obstacles.push(Obstacle { kind, x: cur, w: ow, lo, hi });
                }
                cur += ow + SPACING + rng.range(0.0, 62.0 * (1.0 - d as f64) + 12.0) as f32;
            }
        }
        // Scenery behind the runner.
        if rng.next_f64() < 0.4 {
            let ax = x0 + rng.range(6.0, (w - 8.0) as f64) as f32;
            obstacles.push(Obstacle { kind: Kind::Antenna, x: ax, w: 1.0, lo: 0.0, hi: rng.range(16.0, 32.0) as f32 });
        }
        if w >= 150.0 && rng.next_f64() < 0.18 {
            let tx = x0 + rng.range(10.0, (w - 30.0) as f64) as f32;
            obstacles.push(Obstacle { kind: Kind::Tower, x: tx, w: 16.0, lo: 0.0, hi: 26.0 });
        }
        if w >= 180.0 && rng.next_f64() < 0.45 {
            let kind = [Kind::Billboard, Kind::Crane, Kind::FireEscape, Kind::Railing][rng.below(4) as usize];
            obstacles.push(Obstacle { kind, x: x0 + w * 0.65, w: 26.0, lo: 0.0, hi: 30.0 });
        }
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
        r.surface(x) + h
    }

    /// An overhead obstacle at `x`: absolute lower and upper edge.
    fn overhead(&self, x: f32) -> Option<(f32, f32)> {
        let r = self.roof_at(x)?;
        r.obstacles.iter().find(|o| o.kind.overhead() && x >= o.x && x < o.x + o.w).map(|o| (r.surface(o.x) + o.lo, r.surface(o.x) + o.hi))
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

/// Animation repertoire, separate from the legacy public physics-family counters above.
/// Hurdles are ballistic clearances, not hand-supported vaults. There are no imaginary
/// rail/bar contacts: only the roof, wall face and ledge can support a limb.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(usize)]
enum Technique {
    RunningHop,
    TwoFootHop,
    StagHop,
    HeelFlick,
    KneeDrive,
    TuckJump,
    PikeJump,
    ScissorJump,
    ArmCircleJump,
    SplitLeap,
    HitchKick,
    SailLeap,
    StrideBound,
    SpeedHurdle,
    SafetyHurdle,
    DiveHurdle,
    LazyHurdle,
    TuckSomersault,
    LayoutSomersault,
    PikeSomersault,
    SitSlide,
    FlatSlide,
    KneeSlide,
    ForwardRoll,
    ShoulderRoll,
    SoftLanding,
    SplitLanding,
    HandLanding,
    StepOffDrop,
    FeetFirstDrop,
    DeadHang,
    BracedHang,
    PullMantle,
    HighStepMantle,
    WallAscent,
    WallKick,
    LegacyDouble,
}

const TECHNIQUES: usize = Technique::LegacyDouble as usize + 1;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Family {
    Hop,
    Jump,
    Long,
    Hurdle,
    Flip,
    Slide,
    Roll,
    Land,
    Drop,
    Hang,
    Climb,
    Wall,
    Kick,
    Legacy,
}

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
    /// Over the wall, getting her speed back.
    KickDone,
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
/// pushes again at the apex, the wall kick pushes off a wall face she meets on the way up, then
/// goes up along it (no grabbing) until she is over the ledge and carries on forward.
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
    let mut ev = air_step(w, b, h, body_h, a.mode != Mode::KickRise);
    if a.mode == Mode::KickRise {
        // Her feet against the face are what carries her up: not an obstacle.
        if matches!(ev, Flight::Blocked) {
            b.vx = keep;
            ev = Flight::Flying;
        }
        if b.vy <= 0.0 {
            a.mode = Mode::KickDone;
        }
    }
    if matches!(a.mode, Mode::KickRise | Mode::KickDone) && w.ground(b.x + 2.0) <= b.y {
        b.vx = approach(b.vx, KICK_EXIT, 320.0 * h);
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
    technique: Technique,
    /// Counted at execution, not while considering a plan. Fixed-size, deterministic storage.
    performed: [u32; TECHNIQUES],
    move_key: i32,
    /// World-space palm planted by a three-point landing (released before resuming the stride).
    palm: [f32; 2],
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
    /// Index within the selected family; retained for the legacy film-strip selectors.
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
    /// How hard she is speeding up (-1..1, smoothed): she leans into it.
    drive: f32,
    /// Nothing to deal with as far as she looks.
    clear: bool,
    /// Seconds into a glance over the shoulder (negative: none), and where she last had one.
    glance: f32,
    glanced: i32,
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
    fn spec(&self, family: Family) -> &MoveSpec {
        let spec = &REPERTOIRE[self.technique as usize];
        debug_assert_eq!(spec.technique, self.technique, "misordered repertoire: {}", spec.name);
        if spec.family == family {
            spec
        } else {
            // Also lets pose tests inspect an act without manufacturing its entire history.
            REPERTOIRE.iter().find(|s| s.family == family).unwrap()
        }
    }

    fn air_family(&self) -> Family {
        if self.flip > 0.0 {
            return Family::Flip;
        }
        match self.style {
            Style::Fall => Family::Drop,
            Style::Hop => Family::Hop,
            Style::Vault => Family::Hurdle,
            Style::Jump => Family::Jump,
            Style::Long => Family::Long,
            Style::Kick => Family::Kick,
            Style::Double => Family::Legacy,
        }
    }

    /// Move a reachable palm to a real world-space support. Fade near the reach limit rather
    /// than stretching an arm or snapping to a different IK branch.
    fn plant_hand(&self, p: &mut Pose, hand: usize, target: [f32; 2], weight: f32) {
        let [x, y] = self.shown();
        let shoulder = [TORSO * p.lean.sin(), p.hip_h + TORSO * p.lean.cos()];
        let aim = [(target[0] - x) / FIG - shoulder[0], (target[1] - y) / FIG - shoulder[1]];
        let reach = smooth((2.0 * ARM - 0.04 - aim[0].hypot(aim[1])) / 1.0);
        let k = weight * reach;
        for (v, to) in p.hands[hand].iter_mut().zip(aim) {
            *v = lerp(*v, to, k);
        }
    }

    fn ledge_hands(&self, mut p: Pose, weight: f32) -> Pose {
        self.plant_hand(&mut p, 0, [self.face, self.ledge], weight);
        self.plant_hand(&mut p, 1, [self.face + 1.2, self.ledge], weight);
        p
    }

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
            technique: Technique::RunningHop,
            performed: [0; TECHNIQUES],
            move_key: 0,
            palm: [0.0; 2],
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
            drive: 0.0,
            clear: false,
            glance: -1.0,
            glanced: 0,
        }
    }

    fn count(&mut self, m: Move) {
        self.moves[m as usize] += 1;
    }

    fn select_technique(&mut self, family: Family, key: i32) {
        let count = REPERTOIRE.iter().filter(|s| s.family == family).count();
        let pick = hash(key, family as i32 + 0x135, self.salt) as usize % count;
        let spec = REPERTOIRE.iter().filter(|s| s.family == family).nth(pick).unwrap();
        self.technique = spec.technique;
        self.alt = pick as u8;
        self.move_key = key;
    }

    fn perform(&mut self) {
        self.performed[self.technique as usize] += 1;
    }

    fn begin_technique(&mut self, family: Family, key: i32) {
        self.select_technique(family, key);
        self.perform();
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
        self.snap = approach(self.snap, 0.0, (self.snap.abs() * 14.0).min(CATCH_UP) * h);
        if self.snap.abs() < 0.01 {
            self.snap = 0.0;
        }
        // Cruising speed: each stretch of the course has its own, eased into.
        let section = unit(hash((self.x / SECTION).floor() as i32, 0x91, self.salt));
        self.cruise = approach(self.cruise, RUN_V * lerp(CRUISE_MIN, CRUISE_MAX, section), CRUISE_RATE * h);
        let before = self.vx;
        self.act_step(w, h);
        // Only what her own legs do counts for the lean, not the sudden speed of a take-off.
        let push = if matches!(self.act, Act::Run | Act::Land) { ((self.vx - before) / h / 120.0).clamp(-1.0, 1.0) } else { 0.0 };
        self.drive += (push - self.drive) * (5.0 * h).min(1.0);
        if self.act != Act::Run {
            self.glance = -1.0;
        }
    }

    /// Speed on the roof: back up to cruising quickly, then building up to a full sprint.
    fn speed_up(&mut self, h: f32) {
        let top = self.cruise * SPRINT;
        self.vx = if self.vx < self.cruise {
            approach(self.vx, self.cruise, PICK_UP * h)
        } else {
            approach(self.vx, top, SPRINT_ACC * h)
        };
    }

    /// Now and then on a free stretch she looks back over her shoulder.
    fn look_back(&mut self, h: f32) {
        if self.glance >= 0.0 {
            self.glance += h;
            if self.glance >= GLANCE_T {
                self.glance = -1.0;
            }
        } else if self.clear && self.t > 0.45 && self.vx >= self.cruise {
            // At most one in each stretch of the course.
            let stretch = (self.x / 380.0).floor() as i32;
            if stretch != self.glanced && unit(hash(stretch, 0x2B, self.salt)) < 0.6 {
                self.glanced = stretch;
                self.glance = 0.0;
            }
        }
    }

    fn act_step(&mut self, w: &World, h: f32) {
        match self.act {
            Act::Run => {
                self.speed_up(h);
                self.ant = approach(self.ant, self.ant_to, 5.0 * h);
                if self.plan(w) {
                    return;
                }
                self.look_back(h);
                self.advance_ground(w, h);
            }
            Act::Land => {
                self.speed_up(h);
                // She can take off again straight out of a landing: at a sprint there is often
                // no room to wait.
                if self.plan(w) {
                    return;
                }
                self.advance_ground(w, h);
                if self.t >= 0.12 + 0.04 * self.squash() {
                    self.set(Act::Run);
                }
            }
            Act::Roll => {
                self.speed_up(h);
                // Out of the end of a roll too.
                if self.t >= ROLL_T * ROLL_OUT && self.plan(w) {
                    return;
                }
                self.advance_ground(w, h);
                if self.t >= ROLL_T {
                    self.set(Act::Run);
                }
            }
            Act::Slide => {
                // The slide keeps her speed; only a long one scrubs a little off.
                let k = (self.t / 0.6).min(1.0);
                self.vx = approach(self.vx, self.cruise * (1.16 - 0.12 * k), 120.0 * h);
                self.advance_ground(w, h);
                if self.t >= SLIDE_T && self.x >= self.slide_end {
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
                    self.begin_technique(Family::Climb, self.move_key);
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
                self.begin_technique(Family::Hang, (self.face * 4.0) as i32);
                self.set(Act::Hang);
            } else {
                self.rescue(w);
            }
            return;
        }
        self.x = nx;
        let g = w.ground(self.x);
        // A continuous slope is already smooth through fixed-step interpolation. Applying
        // edge catch-up on every tiny rise would drag the drawn soles beneath the ramp.
        if g > self.y + 0.5 {
            self.lift(g - self.y);
        }
        if g < self.y - STEP {
            self.vy = 0.0;
            self.style = Style::Fall;
            self.aer = Aerial::new(Style::Fall, self.y);
            self.flip = 0.0;
            self.flight = 0.0;
            self.count(Move::Drop);
            self.begin_technique(Family::Drop, (self.x * 4.0) as i32);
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
            self.perform();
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
                self.palm = [self.x + 8.0, self.y];
                // A hard landing rolls out; after a flip she rolls out a bit sooner.
                let roll = v >= ROLL_V || (self.flip > 0.0 && v >= ROLL_V * 0.7);
                self.flip = 0.0;
                if roll {
                    self.count(Move::Roll);
                    self.begin_technique(Family::Roll, self.move_key);
                    self.set(Act::Roll);
                } else {
                    // The stride starts again with a footfall.
                    self.phase = 0.0;
                    self.begin_technique(Family::Land, self.move_key);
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
                self.begin_technique(Family::Hang, self.move_key);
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
                while w.ground(l) == NO_GROUND && l < xs + 175.0 {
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
                    (r.obstacles.iter().any(|o| o.kind.wall() && xs >= o.x - 0.01 && xs < o.x + o.w), r.id as i32 * 4 + 1)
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
                    let beyond = match hz.kind {
                        HKind::Gap => hz.end + 4.0,
                        _ => hz.end + 3.0,
                    };
                    let past = b.x >= beyond && flat(w, b.x, b.y, RUNOUT);
                    // A wall kick may also end on top of the wall, but it has to be one: the
                    // wall really gets kicked.
                    let ok = if style == Style::Kick { aer.mode != Mode::Kick && (past || (b.y - hz.top).abs() < 0.5) } else { past };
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
        let found = self.scan(w);
        self.clear = found.is_none();
        let Some(hz) = found else { return false };
        // Gathering herself for what is ahead: the closer, the more.
        self.ant_to = (1.0 - (hz.edge - self.x) / 24.0).clamp(0.0, 1.0);
        if hz.kind == HKind::Slide {
            // Finish lowering the drawn body before its leading extremity reaches the
            // obstacle. The collider alone being low is not enough for a readable slide.
            if hz.edge - self.x <= self.vx * 0.18 + 8.0 {
                self.slide_end = hz.end + 12.0;
                self.count(Move::Slide);
                self.begin_technique(Family::Slide, (hz.end * 4.0) as i32);
                self.set(Act::Slide);
                return true;
            }
            return false;
        }
        if hz.edge - self.x > if hz.kind == HKind::Gap { 45.0 } else { 65.0 } {
            return false;
        }
        // Some walls she runs up instead of jumping (decided once per wall).
        if hz.kind == HKind::Rise && hz.wall && (WALLRUN_MIN..=GEN_WALL + 0.5).contains(&hz.rise) && hz.edge - WALLRUN_OFF - self.x >= -0.5 && unit(hash(hz.key, 0x77, self.salt)) < 0.3 {
            return self.start_wall_run(&hz);
        }
        // Now and then (decided once per obstacle) she picks a showier move where one fits.
        let roll = unit(hash(hz.key, 0x44, self.salt));
        let options: &[Jump] = match hz.kind {
            HKind::Gap if roll < 0.4 && hz.end - hz.edge >= 28.0 => &[DOUBLE, HOP, JUMP, LONG],
            HKind::Gap => &[HOP, JUMP, LONG],
            _ if hz.rise <= 14.0 => &[VAULT, JUMP],
            _ if hz.wall && hz.rise >= 20.0 && roll < 0.6 => &[KICK, JUMP, LONG],
            _ => &[JUMP, LONG],
        };
        let next_x = self.x + self.vx * SUBSTEP;
        // A wall kick only works from close to the wall. If it will, she runs on to that spot
        // instead of taking an ordinary jump before it.
        if options[0].style == Style::Kick && !self.launch(&hz, KICK, self.x).is_some_and(|b| Self::works(w, &hz, b, Style::Kick) == CLEAN) && self.clean_later(w, &hz, &[KICK]) {
            return false;
        }
        // Candidates in order of preference: first the ones that keep the speed she has (a jump
        // that slows her down in the air looks hesitant), then the move at nearly its own
        // speed, then whatever works. A showy move goes before all of that.
        let carry = self.vx.min(CARRY_MAX);
        let mut cands = [(HOP, FAIL, FAIL); 12];
        let mut n = 0;
        let showy = matches!(options[0].style, Style::Double | Style::Kick) as usize;
        let (first, rest) = options.split_at(showy);
        for group in [first, rest] {
            for tier in 0..3 {
                for &mj in group {
                    let v = match tier {
                        0 if carry > mj.vx && mj.style != Style::Kick => Jump { vx: carry, vx_min: carry * 0.92, ..mj },
                        1 if hz.kind == HKind::Gap => Jump { vx_min: mj.vx_min.max(mj.vx * 0.9), ..mj },
                        2 => mj,
                        _ => continue,
                    };
                    let (Some(now), Some(next)) = (self.launch(&hz, v, self.x), self.launch(&hz, v, next_x)) else { continue };
                    let a = Self::works(w, &hz, now, v.style);
                    // Only needed when this one works now.
                    let b = if a == FAIL { FAIL } else { Self::works(w, &hz, next, v.style) };
                    cands[n] = (v, a, b);
                    n += 1;
                }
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
            // A somersault only on a flight with enough time to reopen before contact.
            self.flight = Self::flight_time(w, now, mj.style);
            self.flip = 0.0;
            if matches!(mj.style, Style::Jump | Style::Long) && want == CLEAN && self.flight >= FLIP_MIN_AIR && unit(hash(hz.key, 0x66, self.salt)) < 0.5 {
                self.flip = self.flight;
                self.count(Move::Flip);
            }
            // Width and rise distinguish hazards without depending on decorative obstacle names.
            let key = hz.key ^ ((hz.end - hz.edge).round() as i32).wrapping_mul(31) ^ (hz.rise.round() as i32).wrapping_mul(131);
            let family = if self.flip > 0.0 {
                Family::Flip
            } else {
                match mj.style {
                    Style::Hop => Family::Hop,
                    Style::Vault => Family::Hurdle,
                    Style::Long => Family::Long,
                    Style::Kick => Family::Kick,
                    Style::Double => Family::Legacy,
                    _ => Family::Jump,
                }
            };
            self.select_technique(family, key);
            // A wall kick/double is not credited until aerial_step actually applies the impulse.
            if !matches!(mj.style, Style::Kick | Style::Double) {
                self.perform();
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
        self.wall = WallRun { t0, t1: rise / WALL_UP, xt: self.x + d, v0: self.vx };
        self.from = (self.x, self.y);
        self.face = face;
        self.ledge = ledge;
        self.count(Move::WallRun);
        self.begin_technique(Family::Wall, hz.key);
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
    /// How far her head is turned to look back (0..1).
    turn: f32,
    feet: [[f32; 2]; 2],
    hands: [[f32; 2]; 2],
}

/// Directions (radians from straight ahead, counterclockwise) a leg and an arm never blend
/// through: a leg never goes over the top of the hip, an arm never past up and behind.
const LEG_NEVER: f32 = 1.8;
const ARM_NEVER: f32 = 2.95;
const LEG: f32 = 5.6;
const ARM: f32 = 4.5;
const TORSO: f32 = 7.0;
/// Half the way the planted foot travels under her, and the share of a stride it is planted.
/// The rest of the time it swings; both feet are off the roof between the steps.
const STRIDE: f32 = 4.0;
const STANCE: f32 = 0.24;
/// The planted foot is mostly behind the hip: she lands under herself and pushes off far back.
const PLANT: f32 = -0.8;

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
        // knee would flip to the other side in a single frame. It always goes round the same
        // side, never through `never` (a direction the limb does not point in): taking the
        // shorter way would switch sides between two frames when the ends are about opposite,
        // and the limb would jump across.
        let m = |p: [f32; 2], q: [f32; 2], never: f32| {
            let (rp, rq) = (p[0].hypot(p[1]), q[0].hypot(q[1]));
            if rp < 0.5 || rq < 0.5 {
                return [lerp(p[0], q[0], t), lerp(p[1], q[1], t)];
            }
            let angle = |v: [f32; 2]| never - (never - v[1].atan2(v[0])).rem_euclid(2.0 * std::f32::consts::PI);
            let (r, a) = (lerp(rp, rq, t), lerp(angle(p), angle(q), t));
            [r * a.cos(), r * a.sin()]
        };
        Pose {
            hip_h: lerp(a.hip_h, b.hip_h, t),
            lean: lerp(a.lean, b.lean, t),
            head: lerp(a.head, b.head, t),
            spin: lerp(a.spin, b.spin, t),
            turn: lerp(a.turn, b.turn, t),
            feet: [m(a.feet[0], b.feet[0], LEG_NEVER), m(a.feet[1], b.feet[1], LEG_NEVER)],
            hands: [m(a.hands[0], b.hands[0], ARM_NEVER), m(a.hands[1], b.hands[1], ARM_NEVER)],
        }
    }
}

const STAND: Pose = Pose { hip_h: 9.6, lean: 0.05, head: 0.0, spin: 0.0, turn: 0.0, feet: [[1.5, -9.6], [-1.5, -9.6]], hands: [[1.0, -7.0], [-1.0, -7.0]] };
/// Leaving the roof: the knee drives up, the other leg is stretched out behind, arms opposite.
const TAKEOFF: Pose = Pose { hip_h: 9.4, lean: 0.35, head: -0.15, spin: 0.0, turn: 0.0, feet: [[5.0, -4.2], [-6.6, -7.8]], hands: [[-6.0, -5.0], [5.6, -0.6]] };
const RISE_HOP: Pose = Pose { hip_h: 9.4, lean: 0.3, head: -0.15, spin: 0.0, turn: 0.0, feet: [[5.6, -4.4], [-6.6, -6.2]], hands: [[-6.0, -4.6], [6.0, -0.6]] };
const RISE_JUMP: Pose = Pose { hip_h: 9.4, lean: 0.22, head: -0.05, spin: 0.0, turn: 0.0, feet: [[6.2, -3.8], [-7.8, -5.0]], hands: [[-6.8, -4.2], [6.8, 1.6]] };
/// A split leap.
const RISE_LONG: Pose = Pose { hip_h: 9.4, lean: 0.3, head: -0.15, spin: 0.0, turn: 0.0, feet: [[9.6, -3.8], [-9.4, -4.4]], hands: [[-7.4, -3.4], [7.4, 1.8]] };
/// Reaching for the roof: legs ahead, arms out for balance.
const DESCEND: Pose = Pose { hip_h: 9.6, lean: 0.14, head: 0.0, spin: 0.0, turn: 0.0, feet: [[6.4, -8.0], [-4.4, -7.0]], hands: [[-6.6, -3.8], [6.2, 0.2]] };
const VAULTING: Pose = Pose { hip_h: 8.0, lean: 0.95, head: -0.3, spin: 0.0, turn: 0.0, feet: [[-3.0, -4.0], [-5.5, -3.0]], hands: [[4.0, -7.5], [2.0, -8.0]] };
/// One leg shot out, the near one bent with the knee up, a hand skimming the roof behind.
const SLIDING: Pose = Pose { hip_h: 2.8, lean: -1.08, head: 0.32, spin: 0.0, turn: 0.0, feet: [[4.8, -1.8], [10.4, -2.0]], hands: [[-2.6, -5.4], [5.8, 0.2]] };
const CROUCH: Pose = Pose { hip_h: 6.4, lean: 0.55, head: -0.2, spin: 0.0, turn: 0.0, feet: [[3.0, -6.4], [-2.0, -6.4]], hands: [[3.5, -1.5], [-0.5, -3.0]] };
const TUCK: Pose = Pose { hip_h: 4.6, lean: 1.0, head: -0.5, spin: 0.0, turn: 0.0, feet: [[3.0, -2.6], [1.5, -3.2]], hands: [[3.5, -3.0], [2.0, -4.0]] };
const HANGING: Pose = Pose { hip_h: 9.0, lean: 0.0, head: -0.2, spin: 0.0, turn: 0.0, feet: [[-0.5, -9.2], [-2.5, -9.0]], hands: [[3.2, 8.4], [2.2, 8.6]] };
const MANTLE: Pose = Pose { hip_h: 6.0, lean: 0.5, head: -0.2, spin: 0.0, turn: 0.0, feet: [[4.5, -4.5], [-2.5, -8.0]], hands: [[3.5, -4.5], [2.5, -5.0]] };
const KICKING: Pose = Pose { hip_h: 8.2, lean: -0.2, head: 0.1, spin: 0.0, turn: 0.0, feet: [[5.8, -3.0], [-1.6, -8.4]], hands: [[-5.8, -3.6], [5.6, 5.8]] };
/// Vault variants: a speed vault (one hand down, legs swung over to the side), a dive over it
/// (both hands forward, knees tucked).
const SPEED_VAULT: Pose = Pose { hip_h: 8.4, lean: 0.45, head: -0.15, spin: 0.0, turn: 0.0, feet: [[4.0, -3.0], [-6.5, -5.0]], hands: [[4.2, -7.0], [-2.5, -2.5]] };
const DIVE_VAULT: Pose = Pose { hip_h: 7.6, lean: 1.2, head: -0.4, spin: 0.0, turn: 0.0, feet: [[-1.0, -3.8], [-3.0, -3.4]], hands: [[5.0, -5.5], [3.8, -6.5]] };
/// A jump with the knees pulled up.
const RISE_TUCK: Pose = Pose { hip_h: 8.4, lean: 0.35, head: -0.15, spin: 0.0, turn: 0.0, feet: [[4.0, -3.4], [0.2, -3.2]], hands: [[5.2, -2.4], [4.0, -0.6]] };
/// Taking the impact of a hard landing.
const SQUASH: Pose = Pose { hip_h: 5.2, lean: 0.75, head: -0.3, spin: 0.0, turn: 0.0, feet: [[3.5, -5.2], [-2.5, -5.2]], hands: [[4.0, -1.5], [0.5, -3.5]] };
/// Feet on a wall face, reaching up; the feet step by `wall_pose`.
const WALLING: Pose = Pose { hip_h: 8.6, lean: 0.15, head: -0.1, spin: 0.0, turn: 0.0, feet: [[5.2, -6.8], [4.2, -6.8]], hands: [[6.6, 3.2], [4.4, 7.4]] };
const FLIP: Pose = Pose { hip_h: 9.0, lean: 0.9, head: -0.4, spin: 0.0, turn: 0.0, feet: [[3.0, -3.2], [1.5, -3.8]], hands: [[3.5, -3.0], [2.0, -4.0]] };
/// The other somersault: stretched out, legs apart, arms wide.
const LAYOUT: Pose = Pose { hip_h: 9.2, lean: 0.15, head: -0.1, spin: 0.0, turn: 0.0, feet: [[4.2, -8.8], [-6.2, -7.4]], hands: [[-6.4, 2.6], [5.8, 4.0]] };
/// A lazy vault: leaning back over it on one hand, both legs swung forward.
const LAZY_VAULT: Pose = Pose { hip_h: 8.6, lean: -0.45, head: 0.35, spin: 0.0, turn: 0.0, feet: [[9.4, -2.6], [7.6, -0.8]], hands: [[-3.6, -7.2], [5.4, 0.6]] };
/// The other slide: both legs out together, one arm thrown up.
const SLIDING_FLAT: Pose = Pose { hip_h: 2.8, lean: -1.12, head: 0.36, spin: 0.0, turn: 0.0, feet: [[10.6, -1.7], [8.8, -2.1]], hands: [[-3.4, -4.6], [-4.8, 2.6]] };

const PIKE: Pose = Pose { hip_h: 8.6, lean: 0.65, head: -0.3, spin: 0.0, turn: 0.0, feet: [[9.5, -3.2], [8.6, -4.4]], hands: [[6.0, -3.0], [5.5, -4.5]] };
const KNEE_SLIDE: Pose = Pose { hip_h: 3.0, lean: 1.4, head: -0.45, spin: 0.0, turn: 0.0, feet: [[-6.0, 2.5], [-5.0, 3.8]], hands: [[3.5, -3.7], [5.5, -1.8]] };
const SHOULDER_ROLL: Pose = Pose { hip_h: 4.8, lean: 0.65, head: -0.45, spin: 0.0, turn: 0.0, feet: [[-1.6, -3.0], [4.6, -2.4]], hands: [[-3.2, -4.3], [5.5, -1.5]] };
const HIGH_STEP: Pose = Pose { hip_h: 7.3, lean: 0.8, head: -0.35, spin: 0.0, turn: 0.0, feet: [[6.2, -1.5], [-5.0, -7.6]], hands: [[1.0, -7.0], [5.0, -3.5]] };

/// Each entry has its own silhouette and recovery, with the action reached at `peak` of the
/// ascent/entry. The dynamics below add leg exchanges, arm circles, rotations and contacts.
/// A catalog entry is a technique only when the corresponding physical state is entered.
struct MoveSpec {
    technique: Technique,
    name: &'static str,
    family: Family,
    action: Pose,
    recovery: Pose,
    peak: f32,
}

impl MoveSpec {
    const fn new(technique: Technique, name: &'static str, family: Family, action: Pose, recovery: Pose, peak: f32) -> Self {
        Self { technique, name, family, action, recovery, peak }
    }
}

const REPERTOIRE: [MoveSpec; TECHNIQUES] = [
    MoveSpec::new(Technique::RunningHop, "running-hop", Family::Hop, RISE_HOP, DESCEND, 0.16),
    MoveSpec::new(Technique::TwoFootHop, "two-foot-hop", Family::Hop,
        Pose { lean: 0.08, feet: [[2.2, -5.2], [-0.8, -5.2]], hands: [[5.5, 3.8], [4.2, 4.5]], ..RISE_HOP },
        Pose { feet: [[2.0, -9.0], [-1.0, -9.0]], ..DESCEND }, 0.13),
    MoveSpec::new(Technique::StagHop, "stag-hop", Family::Hop,
        Pose { lean: 0.1, feet: [[2.8, -1.6], [-8.8, -3.0]], hands: [[-7.5, 1.0], [3.8, 6.0]], ..RISE_HOP },
        Pose { hands: [[-7.2, -1.5], [6.8, -1.5]], ..DESCEND }, 0.18),
    MoveSpec::new(Technique::HeelFlick, "heel-flick", Family::Hop,
        Pose { lean: 0.6, feet: [[-5.8, -1.3], [-3.6, -3.0]], hands: [[-4.0, -5.6], [6.8, 2.0]], ..RISE_HOP },
        Pose { feet: [[4.2, -8.8], [-3.0, -8.5]], ..DESCEND }, 0.14),
    MoveSpec::new(Technique::KneeDrive, "knee-drive", Family::Jump, RISE_JUMP, DESCEND, 0.16),
    MoveSpec::new(Technique::TuckJump, "tuck-jump", Family::Jump, RISE_TUCK,
        Pose { hands: [[-6.0, 0.0], [6.0, 0.0]], ..DESCEND }, 0.19),
    MoveSpec::new(Technique::PikeJump, "pike-jump", Family::Jump, PIKE,
        Pose { feet: [[5.6, -8.8], [2.4, -9.0]], ..DESCEND }, 0.22),
    MoveSpec::new(Technique::ScissorJump, "scissor-jump", Family::Jump,
        Pose { lean: 0.05, feet: [[6.6, -5.4], [-6.6, -5.4]], hands: [[-5.2, 3.0], [5.2, 3.0]], ..RISE_JUMP },
        Pose { feet: [[-3.5, -7.5], [6.4, -8.0]], ..DESCEND }, 0.24),
    MoveSpec::new(Technique::ArmCircleJump, "arm-circle-jump", Family::Jump,
        Pose { lean: -0.1, feet: [[4.8, -6.0], [-2.4, -8.8]], hands: [[6.4, 4.6], [-5.8, -4.2]], ..RISE_JUMP },
        Pose { hands: [[-6.8, -2.0], [6.8, 1.8]], ..DESCEND }, 0.15),
    MoveSpec::new(Technique::SplitLeap, "split-leap", Family::Long, RISE_LONG, DESCEND, 0.17),
    MoveSpec::new(Technique::HitchKick, "hitch-kick", Family::Long,
        Pose { lean: 0.2, feet: [[6.0, -3.0], [-5.5, -7.5]], hands: [[-5.8, -4.0], [5.8, 4.0]], ..RISE_LONG },
        Pose { hands: [[-5.6, 2.0], [5.6, -2.0]], ..DESCEND }, 0.16),
    MoveSpec::new(Technique::SailLeap, "sail-leap", Family::Long,
        Pose { lean: 0.7, feet: [[-6.8, -6.2], [-3.8, -7.8]], hands: [[6.6, 4.8], [5.2, 5.8]], ..RISE_LONG },
        Pose { feet: [[6.4, -7.8], [3.8, -8.2]], ..DESCEND }, 0.2),
    MoveSpec::new(Technique::StrideBound, "stride-bound", Family::Long,
        Pose { lean: -0.15, feet: [[8.8, -4.2], [-3.0, -9.5]], hands: [[2.6, 8.0], [-3.0, 7.0]], ..RISE_LONG },
        Pose { hands: [[-7.6, -0.5], [7.6, -0.5]], ..DESCEND }, 0.21),
    // Historical "vault" physics clears the obstacle ballistically; these labels deliberately
    // do not promise a planted palm or a force that is absent from the flight simulator.
    MoveSpec::new(Technique::SpeedHurdle, "speed-hurdle", Family::Hurdle, SPEED_VAULT, DESCEND, 0.13),
    MoveSpec::new(Technique::SafetyHurdle, "safety-hurdle", Family::Hurdle,
        Pose { lean: 0.35, feet: [[6.6, -1.2], [-1.5, -6.5]], hands: [[3.5, -7.0], [-5.0, 2.4]], ..VAULTING },
        Pose { feet: [[5.8, -8.4], [-2.0, -6.5]], ..DESCEND }, 0.15),
    MoveSpec::new(Technique::DiveHurdle, "dive-hurdle", Family::Hurdle, DIVE_VAULT,
        Pose { lean: 0.35, hands: [[-6.5, -2.5], [6.0, -2.5]], ..DESCEND }, 0.17),
    MoveSpec::new(Technique::LazyHurdle, "lazy-hurdle", Family::Hurdle, LAZY_VAULT,
        Pose { lean: -0.1, feet: [[6.0, -8.0], [1.5, -9.0]], ..DESCEND }, 0.18),
    MoveSpec::new(Technique::TuckSomersault, "tuck-somersault", Family::Flip, FLIP, DESCEND, 0.18),
    MoveSpec::new(Technique::LayoutSomersault, "layout-somersault", Family::Flip, LAYOUT, DESCEND, 0.18),
    MoveSpec::new(Technique::PikeSomersault, "pike-somersault", Family::Flip,
        Pose { hip_h: 9.0, lean: 1.1, feet: [[9.5, -1.2], [8.6, -2.8]], hands: [[4.5, -5.2], [3.8, -6.4]], ..PIKE }, DESCEND, 0.18),
    MoveSpec::new(Technique::SitSlide, "sit-slide", Family::Slide, SLIDING, CROUCH, 0.18),
    MoveSpec::new(Technique::FlatSlide, "flat-slide", Family::Slide, SLIDING_FLAT, CROUCH, 0.18),
    MoveSpec::new(Technique::KneeSlide, "knee-slide", Family::Slide, KNEE_SLIDE, HIGH_STEP, 0.18),
    MoveSpec::new(Technique::ForwardRoll, "forward-roll", Family::Roll, TUCK, CROUCH, 0.09),
    MoveSpec::new(Technique::ShoulderRoll, "shoulder-roll", Family::Roll, SHOULDER_ROLL, CROUCH, 0.09),
    MoveSpec::new(Technique::SoftLanding, "soft-landing", Family::Land, CROUCH, STAND, 0.04),
    MoveSpec::new(Technique::SplitLanding, "split-landing", Family::Land,
        Pose { hip_h: 6.0, lean: 0.35, feet: [[5.0, -6.0], [-4.5, -6.0]], hands: [[-6.5, 1.0], [5.5, 2.0]], ..CROUCH },
        TAKEOFF, 0.05),
    MoveSpec::new(Technique::HandLanding, "hand-landing", Family::Land,
        Pose { hip_h: 4.8, lean: 1.1, feet: [[3.5, -4.8], [-0.8, -4.8]], hands: [[2.0, -8.0], [-5.0, 1.5]], ..CROUCH },
        HIGH_STEP, 0.05),
    MoveSpec::new(Technique::StepOffDrop, "step-off-drop", Family::Drop,
        Pose { lean: 0.15, feet: [[3.8, -9.0], [-5.5, -4.0]], hands: [[-7.4, 1.4], [6.5, 3.5]], ..RISE_HOP },
        DESCEND, 0.12),
    MoveSpec::new(Technique::FeetFirstDrop, "feet-first-drop", Family::Drop,
        Pose { lean: -0.08, feet: [[0.8, -8.5], [-1.5, -8.5]], hands: [[-4.0, 5.0], [4.0, 5.0]], ..RISE_HOP },
        Pose { feet: [[2.4, -8.8], [-0.6, -8.8]], hands: [[-6.8, 1.0], [6.8, 1.0]], ..DESCEND }, 0.14),
    MoveSpec::new(Technique::DeadHang, "dead-hang", Family::Hang, HANGING, MANTLE, 0.08),
    MoveSpec::new(Technique::BracedHang, "braced-hang", Family::Hang,
        Pose { lean: -0.1, feet: [[5.6, -3.0], [4.2, -7.8]], ..HANGING }, HIGH_STEP, 0.08),
    MoveSpec::new(Technique::PullMantle, "pull-mantle", Family::Climb, MANTLE, CROUCH, 0.18),
    MoveSpec::new(Technique::HighStepMantle, "high-step-mantle", Family::Climb, HIGH_STEP, TAKEOFF, 0.2),
    MoveSpec::new(Technique::WallAscent, "wall-ascent", Family::Wall, WALLING, MANTLE, 0.1),
    MoveSpec::new(Technique::WallKick, "wall-kick", Family::Kick, KICKING, RISE_JUMP, 0.1),
    MoveSpec::new(Technique::LegacyDouble, "legacy-arcade-double", Family::Legacy,
        Pose { hip_h: 9.0, lean: 0.3, feet: [[5.4, -3.2], [-7.0, -5.6]], ..RISE_JUMP }, FLIP, 0.16),
];

/// `base` with a somersault: `u` is how far the turn is (0..1); she tucks in during the middle
/// and is open again at both ends, so the pose does not jump when it starts or ends.
fn tumble(base: Pose, tuck: &Pose, u: f32) -> Pose {
    if u <= 0.0 || u >= 1.0 {
        return base;
    }
    let w = smooth(u / 0.25) * (1.0 - smooth((u - 0.75) / 0.25));
    let mut p = Pose::mix(&base, tuck, w);
    p.spin = -2.0 * std::f32::consts::PI * smooth(u);
    p
}

/// Where the swinging foot goes: (share of the swing, x from the hip, height off the roof).
/// Kicked up behind, folded through under the seat, knee driven forward, then pawed back down.
const SWING: [[f32; 3]; 6] = [[0.0, -STRIDE + PLANT, 0.0], [0.18, -7.0, 3.2], [0.4, -3.2, 5.9], [0.64, 3.2, 5.0], [0.83, 5.8, 2.7], [1.0, STRIDE + PLANT, 0.0]];

/// The swinging foot at `k` (0..1): a smooth curve through `SWING` that leaves and meets the
/// planted path at the planted foot's speed, so the foot never jerks.
fn swing(k: f32) -> [f32; 2] {
    let i = (1..SWING.len() - 1).take_while(|&i| SWING[i][0] <= k).count();
    let (a, b) = (SWING[i], SWING[i + 1]);
    let h = b[0] - a[0];
    let s = ((k - a[0]) / h).clamp(0.0, 1.0);
    // Slope per share of the swing at point `j` for coordinate `c`.
    let slope = |j: usize, c: usize| {
        if j == 0 || j == SWING.len() - 1 {
            if c == 1 {
                -2.0 * STRIDE * (1.0 - STANCE) / STANCE
            } else {
                0.0
            }
        } else {
            (SWING[j + 1][c] - SWING[j - 1][c]) / (SWING[j + 1][0] - SWING[j - 1][0])
        }
    };
    let (s2, s3) = (s * s, s * s * s);
    let at = |c: usize| (2.0 * s3 - 3.0 * s2 + 1.0) * a[c] + (s3 - 2.0 * s2 + s) * h * slope(i, c) + (-2.0 * s3 + 3.0 * s2) * b[c] + (s3 - s2) * h * slope(i + 1, c);
    [at(1), at(2).max(0.0)]
}

/// The sprint cycle at `phase`: the foot on the ground slides back exactly as fast as she runs,
/// the arms pump bent at the elbow against the legs.
fn run_pose(phase: f32) -> Pose {
    let tau = 2.0 * std::f32::consts::PI;
    let mut feet = [[0.0; 2]; 2];
    let mut hands = [[0.0; 2]; 2];
    // Low in the middle of a step, high between steps.
    let bob = -0.65 * (2.0 * tau * (phase - STANCE * 0.5)).cos();
    let hip_h = 9.2 + bob;
    for i in 0..2 {
        let u = (phase + 0.5 * i as f32).fract();
        feet[i] = if u < STANCE {
            [STRIDE + PLANT - 2.0 * STRIDE * u / STANCE, -hip_h]
        } else {
            let [x, lift] = swing((u - STANCE) / (1.0 - STANCE));
            [x, -hip_h + lift]
        };
        // The arm is back while the leg of the same side is forward.
        let c = (tau * (u - 0.04)).cos();
        let upper = -0.25 - 1.0 * c;
        let fore = upper + 1.5 - 0.2 * c;
        hands[i] = [ARM * (upper.sin() + fore.sin()), -ARM * (upper.cos() + fore.cos())];
    }
    let lean = 0.4 + 0.03 * (2.0 * tau * phase).sin();
    Pose { hip_h, lean, head: -0.26, spin: 0.0, turn: 0.0, feet, hands }
}

impl Runner {
    /// The time into the current act at the moment that is drawn (see `shown`), so turns and
    /// swings advance evenly from frame to frame.
    fn shown_t(&self) -> f32 {
        (self.t + self.acc - SUBSTEP).max(0.0)
    }

    /// Her running stride now: the faster she is and the harder she speeds up, the more she
    /// leans into it and the further her arms swing.
    fn stride(&self) -> Pose {
        let mut p = run_pose(self.phase);
        let fast = (self.vx / RUN_V - 1.0).clamp(-0.3, 0.35);
        let lean = 0.45 * fast + 0.16 * self.drive;
        p.lean += lean;
        // The head stays level.
        p.head -= 0.6 * lean;
        for h in &mut p.hands {
            h[0] *= 1.0 + 0.35 * fast;
        }
        p
    }

    /// How far her head is turned back (0..1).
    fn turned(&self) -> f32 {
        if self.glance < 0.0 {
            0.0
        } else {
            let u = self.glance / GLANCE_T;
            smooth(u / 0.25) * (1.0 - smooth((u - 0.75) / 0.25))
        }
    }

    /// Her pose now (before blending from the previous one).
    fn pose(&self, clock: f32) -> Pose {
        let t = self.shown_t();
        match self.act {
            Act::Run => {
                if self.vx < 8.0 {
                    STAND
                } else {
                    // Gathering for a take-off: a little lower and leaning in, feet still on the roof.
                    let mut p = self.stride();
                    let a = smooth(self.ant);
                    p.hip_h -= 1.6 * a;
                    p.lean += 0.3 * a;
                    for f in &mut p.feet {
                        f[1] += 1.6 * a;
                    }
                    // Looking back: the head turns, the shoulders open a little.
                    p.turn = self.turned() * (1.0 - a);
                    p.lean -= 0.1 * p.turn;
                    p.head -= 0.12 * p.turn;
                    p
                }
            }
            Act::Air => {
                if self.aer.mode == Mode::KickRise {
                    return KICKING;
                }
                let spec = self.spec(self.air_family());
                // A flip has an ordinary open take-off; its distinct shape develops in the turn.
                let mut rise = if self.flip > 0.0 { RISE_JUMP } else { spec.action };
                if self.technique == Technique::ScissorJump {
                    let mut exchanged = rise;
                    exchanged.feet.swap(0, 1);
                    exchanged.hands.swap(0, 1);
                    rise = Pose::mix(&rise, &exchanged, smooth((t / self.flight.max(0.1) - 0.22) / 0.5));
                } else if self.technique == Technique::HitchKick {
                    rise = Pose::mix(&rise, &run_pose((t * 2.4).fract()), smooth((t - 0.12) / 0.18));
                }
                let mut base = if self.style == Style::Fall {
                    Pose::mix(&rise, &spec.recovery, smooth((-self.vy - 25.0) / 95.0))
                } else {
                    // Push off, the move itself, then reach for the roof (a vault sooner).
                    let takeoff = if self.technique == Technique::TwoFootHop { CROUCH } else { TAKEOFF };
                    let push = Pose::mix(&takeoff, &rise, smooth((t - 0.03) / spec.peak));
                    // A vault is over as soon as she is past the thing, long before the top of
                    // the arc is behind her.
                    let open = if self.style == Style::Vault { (t - 0.22) / 0.24 } else { (-self.vy + 10.0) / 100.0 };
                    let recovery = if matches!(spec.family, Family::Legacy | Family::Kick) { DESCEND } else { spec.recovery };
                    Pose::mix(&push, &recovery, smooth(open))
                };
                // Never a frozen picture in the air: the arms circle for balance, and now and then
                // her legs keep running through a long one. Fades in and out with the flight.
                if self.flight > 0.0 && (self.style != Style::Vault || t > 0.3) {
                    let from = if self.style == Style::Vault { 0.3 } else { 0.0 };
                    let w = smooth((t - from) / 0.2) * smooth((self.flight - t - 0.08) / 0.22);
                    let turn = 2.0 * std::f32::consts::PI * t / self.flight;
                    let kick = if self.style == Style::Long && self.alt == 1 { 3.0 } else { 1.3 };
                    for i in 0..2 {
                        let side = if i == 0 { 1.0 } else { -1.0 };
                        let (sn, cs) = (turn * 1.5).sin_cos();
                        base.hands[i][0] += w * 1.8 * side * sn;
                        base.hands[i][1] += w * 1.5 * side * cs;
                        let (sn, cs) = turn.sin_cos();
                        base.feet[i][0] -= w * kick * side * sn;
                        base.feet[i][1] += w * 0.6 * kick * side * (1.0 - cs);
                    }
                    if self.technique == Technique::ArmCircleJump {
                        for (i, hand) in base.hands.iter_mut().enumerate() {
                            let angle = turn + i as f32 * std::f32::consts::PI;
                            hand[0] += w * 2.5 * angle.cos();
                            hand[1] += w * 3.2 * angle.sin();
                        }
                    }
                }
                // The somersault of a double jump (after the push at the apex) or of a flip
                // (a jump with time to spare, tucked or stretched out); it ends before she lands.
                if self.aer.mode == Mode::DoubleDone {
                    let room = self.flight - (self.t - self.ev) - FLIP_TAIL;
                    let dur = room.min(0.5);
                    // A shorter turn would spin her limbs faster than the eye can follow at the
                    // 20 % faster tempo; then she just opens up for the landing.
                    if dur >= 0.34 {
                        return tumble(base, &FLIP, (self.ev + self.acc - SUBSTEP).max(0.0) / dur);
                    }
                } else if self.flip > 0.0 {
                    let len = self.flip - FLIP_LEAD - FLIP_TAIL;
                    return tumble(base, &spec.action, (t - FLIP_LEAD) / len);
                }
                base
            }
            Act::Land => {
                let k = self.squash();
                let spec = self.spec(Family::Land);
                let mut catch = spec.action;
                let sink = (CROUCH.hip_h - SQUASH.hip_h) * k;
                catch.hip_h -= sink;
                catch.lean += (SQUASH.lean - CROUCH.lean) * k;
                for foot in &mut catch.feet {
                    foot[1] += sink;
                    foot[0] *= 1.0 - 0.6 * k;
                }
                let u = smooth(t / (0.14 + 0.04 * k));
                let mut p = Pose::mix(&catch, &self.stride(), u);
                if self.technique == Technique::HandLanding {
                    self.plant_hand(&mut p, 0, self.palm, 1.0 - smooth((t - 0.035) / 0.07));
                }
                p
            }
            Act::WallRun => {
                let WallRun { t0, t1, .. } = self.wall;
                let spec = self.spec(Family::Wall);
                let mut p = spec.action;
                // Feet step up the face.
                let s = (t * 22.0).sin();
                p.feet[0][1] += 2.4 * s;
                p.feet[1][1] -= 2.4 * s;
                p.hands[0][1] -= 1.6 * s;
                p.hands[1][1] += 1.6 * s;
                // Both soles meet the actual face, not a decorative wall imagined by the pose.
                for foot in &mut p.feet {
                    foot[0] = (self.face - self.shown()[0]) / FIG;
                }
                let v = (t - t0 - t1) / WALLRUN_OVER;
                if t < t0 {
                    Pose::mix(&self.stride(), &p, smooth(t / t0))
                } else if v < 0.0 {
                    p
                } else if v < 0.55 {
                    let over = Pose::mix(&p, &spec.recovery, smooth(v / 0.55));
                    self.ledge_hands(over, smooth(v / 0.12) * (1.0 - smooth((v - 0.3) / 0.25)))
                } else {
                    // Straight back into her stride.
                    Pose::mix(&spec.recovery, &self.stride(), smooth((v - 0.55) / 0.45))
                }
            }
            Act::Roll => {
                let u = (t / ROLL_T).min(1.0);
                let spec = self.spec(Family::Roll);
                let mut p = Pose::mix(&spec.action, &spec.recovery, smooth((u - 0.78) / 0.22));
                p.spin = -2.0 * std::f32::consts::PI * smooth(u);
                // Rolling over her back, not through the roof.
                p.hip_h += (-lowest(&skeleton(&p))).max(0.0);
                p
            }
            Act::Slide => {
                let spec = self.spec(Family::Slide);
                // Stay low until the rear of the body has cleared the pipe. Recovery is handled
                // by the normal act blend only after advance_ground reaches slide_end.
                let mut p = Pose::mix(&CROUCH, &spec.action, smooth(t / spec.peak));
                p.hip_h += (-lowest(&skeleton(&p))).max(0.0);
                p
            }
            Act::Hang => {
                let spec = self.spec(Family::Hang);
                let mut p = spec.action;
                let sway = (clock * 7.0).sin();
                p.feet[0][0] += 0.8 * sway;
                p.feet[1][0] -= 0.8 * sway;
                // Low ledges are palm presses rather than an impossible straight-armed hang.
                let height = (self.ledge - self.shown()[1]) / FIG;
                let hip = p.hip_h.min((height - 2.0).max(3.0));
                for foot in &mut p.feet {
                    foot[1] += p.hip_h - hip;
                }
                p.hip_h = hip;
                self.ledge_hands(p, 1.0)
            }
            Act::Climb => {
                let u = (t / CLIMB_T).min(1.0);
                let spec = self.spec(Family::Climb);
                if u < 0.55 {
                    let p = Pose::mix(&HANGING, &spec.action, smooth(u / 0.5));
                    self.ledge_hands(p, 1.0 - smooth((u - 0.3) / 0.25))
                } else {
                    Pose::mix(&spec.action, &self.stride(), smooth((u - 0.55) / 0.45))
                }
            }
        }
    }

    /// Which pose family she is in (a change starts a short blend).
    fn key(&self) -> u8 {
        match self.act {
            Act::Air => {
                let stage = match self.aer.mode {
                    Mode::KickRise => 1,
                    Mode::DoubleDone => 2,
                    _ => 0,
                };
                16 + 3 * self.technique as u8 + stage
            }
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
    /// Angle of the head's up axis from vertical (positive = forward) and body spin, for the head
    /// and shoes.
    tilt: f32,
    spin: f32,
    /// How far the head is turned back (0..1).
    turn: f32,
}

/// The lowest point of the drawn body above the ground anchor (negative: below it).
fn lowest(s: &Skel) -> f32 {
    let mut low = (s.head[1] - 1.7).min(s.hip[1] - 1.1).min(s.neck[1] - 1.1);
    for i in 0..2 {
        low = low.min(s.knee[i][1] - 0.7).min(s.foot[i][1]).min(s.elbow[i][1] - 0.5).min(s.hand[i][1] - 0.5);
    }
    low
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
    let head = [neck[0] + 3.1 * (p.lean + p.head).sin(), neck[1] + 3.1 * (p.lean + p.head).cos()];
    let mut s = Skel { hip, neck, head, tilt: p.lean + p.head + p.spin, spin: p.spin, turn: p.turn, ..Skel::default() };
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

/// Her colours: a bright jacket and shoes over dark leggings, so every limb reads, with a dark
/// outline that lifts her off any background.
#[derive(Clone, Copy)]
struct Look {
    jacket: Col,
    pants: Col,
    skin: Col,
    hair: Col,
    shoe: Col,
    scarf: Col,
    outline: Col,
}

#[derive(Clone, Copy)]
struct Palette {
    sky_top: Col,
    sky_mid: Col,
    sky_bot: Col,
    orb: Col,
    orb_pos: [f32; 2],
    orb_r: f32,
    far: Col,
    mid: Col,
    near: Col,
    face: [Col; 3],
    roof_top: Col,
    /// The light that catches the edges she runs on.
    rim: Col,
    win_lit: Col,
    win_dark: Col,
    cloud: Col,
    look: Look,
    stars: f32,
    lit: f32,
}

fn lerp3(a: Col, b: Col, t: f32) -> Col {
    [lerp(a[0], b[0], t), lerp(a[1], b[1], t), lerp(a[2], b[2], t)]
}

impl Palette {
    fn mix(a: &Palette, b: &Palette, t: f32) -> Palette {
        let (p, q) = (&a.look, &b.look);
        Palette {
            sky_top: lerp3(a.sky_top, b.sky_top, t),
            sky_mid: lerp3(a.sky_mid, b.sky_mid, t),
            sky_bot: lerp3(a.sky_bot, b.sky_bot, t),
            orb: lerp3(a.orb, b.orb, t),
            orb_pos: [lerp(a.orb_pos[0], b.orb_pos[0], t), lerp(a.orb_pos[1], b.orb_pos[1], t)],
            orb_r: lerp(a.orb_r, b.orb_r, t),
            far: lerp3(a.far, b.far, t),
            mid: lerp3(a.mid, b.mid, t),
            near: lerp3(a.near, b.near, t),
            face: [lerp3(a.face[0], b.face[0], t), lerp3(a.face[1], b.face[1], t), lerp3(a.face[2], b.face[2], t)],
            roof_top: lerp3(a.roof_top, b.roof_top, t),
            rim: lerp3(a.rim, b.rim, t),
            win_lit: lerp3(a.win_lit, b.win_lit, t),
            win_dark: lerp3(a.win_dark, b.win_dark, t),
            cloud: lerp3(a.cloud, b.cloud, t),
            look: Look {
                jacket: lerp3(p.jacket, q.jacket, t),
                pants: lerp3(p.pants, q.pants, t),
                skin: lerp3(p.skin, q.skin, t),
                hair: lerp3(p.hair, q.hair, t),
                shoe: lerp3(p.shoe, q.shoe, t),
                scarf: lerp3(p.scarf, q.scarf, t),
                outline: lerp3(p.outline, q.outline, t),
            },
            stars: lerp(a.stars, b.stars, t),
            lit: lerp(a.lit, b.lit, t),
        }
    }
}

const DUSK: Palette = Palette {
    sky_top: [34.0, 30.0, 86.0],
    sky_mid: [132.0, 64.0, 128.0],
    sky_bot: [255.0, 152.0, 104.0],
    orb: [255.0, 214.0, 148.0],
    orb_pos: [0.72, 0.30],
    orb_r: 9.0,
    far: [166.0, 88.0, 132.0],
    mid: [112.0, 62.0, 118.0],
    near: [72.0, 44.0, 98.0],
    face: [[40.0, 30.0, 68.0], [56.0, 34.0, 72.0], [32.0, 32.0, 66.0]],
    roof_top: [104.0, 70.0, 118.0],
    rim: [255.0, 156.0, 122.0],
    win_lit: [255.0, 204.0, 118.0],
    win_dark: [24.0, 20.0, 46.0],
    cloud: [255.0, 148.0, 128.0],
    look: Look {
        jacket: [255.0, 94.0, 84.0],
        pants: [46.0, 44.0, 92.0],
        skin: [244.0, 180.0, 146.0],
        hair: [74.0, 30.0, 48.0],
        shoe: [252.0, 244.0, 232.0],
        scarf: [255.0, 208.0, 96.0],
        outline: [14.0, 8.0, 28.0],
    },
    stars: 0.0,
    lit: 0.25,
};

const NIGHT: Palette = Palette {
    sky_top: [6.0, 8.0, 28.0],
    sky_mid: [20.0, 30.0, 76.0],
    sky_bot: [56.0, 70.0, 132.0],
    orb: [234.0, 240.0, 255.0],
    orb_pos: [0.24, 0.20],
    orb_r: 6.0,
    far: [44.0, 56.0, 108.0],
    mid: [30.0, 40.0, 84.0],
    near: [20.0, 28.0, 62.0],
    face: [[19.0, 23.0, 48.0], [28.0, 24.0, 52.0], [14.0, 26.0, 46.0]],
    roof_top: [46.0, 60.0, 106.0],
    rim: [110.0, 172.0, 232.0],
    win_lit: [255.0, 222.0, 138.0],
    win_dark: [8.0, 11.0, 28.0],
    cloud: [64.0, 80.0, 140.0],
    look: Look {
        jacket: [248.0, 80.0, 114.0],
        pants: [84.0, 102.0, 172.0],
        skin: [214.0, 170.0, 166.0],
        hair: [48.0, 28.0, 62.0],
        shoe: [222.0, 234.0, 255.0],
        scarf: [96.0, 224.0, 232.0],
        outline: [2.0, 3.0, 12.0],
    },
    stars: 1.0,
    lit: 0.55,
};

const SUNRISE: Palette = Palette {
    sky_top: [90.0, 148.0, 214.0],
    sky_mid: [176.0, 184.0, 222.0],
    sky_bot: [255.0, 200.0, 150.0],
    orb: [255.0, 240.0, 184.0],
    orb_pos: [0.30, 0.32],
    orb_r: 10.0,
    far: [196.0, 154.0, 178.0],
    mid: [152.0, 114.0, 152.0],
    near: [110.0, 84.0, 124.0],
    face: [[78.0, 62.0, 100.0], [104.0, 70.0, 100.0], [66.0, 70.0, 104.0]],
    roof_top: [150.0, 116.0, 148.0],
    rim: [255.0, 224.0, 182.0],
    win_lit: [255.0, 236.0, 176.0],
    win_dark: [52.0, 44.0, 78.0],
    cloud: [255.0, 240.0, 228.0],
    look: Look {
        jacket: [228.0, 56.0, 76.0],
        pants: [48.0, 40.0, 78.0],
        skin: [240.0, 178.0, 140.0],
        hair: [76.0, 36.0, 40.0],
        shoe: [255.0, 255.0, 250.0],
        scarf: [28.0, 168.0, 172.0],
        outline: [30.0, 16.0, 40.0],
    },
    stars: 0.0,
    lit: 0.05,
};

/// The themes a user can pick (`parkour_theme` 1..=3).
const THEMES: [&Palette; 3] = [&DUSK, &NIGHT, &SUNRISE];
/// Distance of one whole day along the way.
const THEME_LEN: f32 = 30_000.0;
/// The day along the way: deep night most of it (the owner likes it best), then a short sunrise
/// and a short dusk. Each is (theme, share of the day); the shares add up to 1.
const DAY: [(&Palette, f32); 3] = [(&NIGHT, 0.9), (&SUNRISE, 0.05), (&DUSK, 0.05)];
/// Distance over which one theme blends into the next, at the end of each part.
const THEME_BLEND: f32 = 900.0;

/// The colours at distance `dist`. `first` (0..3, from the seed) only moves where in the night
/// a run starts, so every run starts at night.
fn palette_at(dist: f32, first: usize) -> Palette {
    let d = (dist.max(0.0) + first as f32 * 1500.0) % THEME_LEN;
    let mut start = 0.0;
    for (i, &(theme, share)) in DAY.iter().enumerate() {
        let end = start + share * THEME_LEN;
        if d < end || i == DAY.len() - 1 {
            let next = DAY[(i + 1) % DAY.len()].0;
            let t = smooth((d - (end - THEME_BLEND)) / THEME_BLEND);
            return Palette::mix(theme, next, t);
        }
        start = end;
    }
    unreachable!()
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
        let (x0, x1) = (x.clamp(0, self.w as i32) as usize, (x + w).clamp(0, self.w as i32) as usize);
        if x1 <= x0 {
            return;
        }
        for yy in y.max(0)..(y + h).min(self.h as i32) {
            let i = yy as usize * self.w;
            for p in self.px[(i + x0) * 4..(i + x1) * 4].chunks_exact_mut(4) {
                p.copy_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
    }

    /// A soft-edged thick line from `a` (radius `ra`) to `b` (radius `rb`), in canvas
    /// coordinates: the edge pixels are blended by how much of them is covered, so a limb
    /// moves smoothly instead of jumping from pixel to pixel.
    fn limb(&mut self, a: [f32; 2], b: [f32; 2], ra: f32, rb: f32, c: Col, alpha: f32) {
        let r = ra.max(rb);
        let (x0, x1) = (((a[0].min(b[0]) - r - 0.5).floor() as i32).max(0), ((a[0].max(b[0]) + r + 0.5).ceil() as i32).min(self.w as i32 - 1));
        let (y0, y1) = (((a[1].min(b[1]) - r - 0.5).floor() as i32).max(0), ((a[1].max(b[1]) + r + 0.5).ceil() as i32).min(self.h as i32 - 1));
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l2 = (dx * dx + dy * dy).max(1e-6);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let (px, py) = (x as f32 + 0.5 - a[0], y as f32 + 0.5 - a[1]);
                let t = ((px * dx + py * dy) / l2).clamp(0.0, 1.0);
                let (qx, qy) = (px - dx * t, py - dy * t);
                let cover = ra + (rb - ra) * t + 0.5 - (qx * qx + qy * qy).sqrt();
                if cover > 0.0 {
                    self.blend(x, y, c, alpha * cover.min(1.0));
                }
            }
        }
    }

    /// A round glow, strongest in the middle.
    fn glow(&mut self, cx: f32, cy: f32, r: f32, c: Col, a: f32) {
        for y in ((cy - r).floor() as i32).max(0)..=((cy + r).ceil() as i32).min(self.h as i32 - 1) {
            for x in ((cx - r).floor() as i32).max(0)..=((cx + r).ceil() as i32).min(self.w as i32 - 1) {
                let (u, v) = ((x as f32 + 0.5 - cx) / r, (y as f32 + 0.5 - cy) / r);
                let f = 1.0 - (u * u + v * v);
                if f > 0.0 {
                    self.blend(x, y, c, a * f * f);
                }
            }
        }
    }

    /// `c` over a rectangle with opacity `a`.
    fn tint(&mut self, x: i32, y: i32, w: i32, h: i32, c: Col, a: f32) {
        for yy in y.max(0)..(y + h).min(self.h as i32) {
            for xx in x.max(0)..(x + w).min(self.w as i32) {
                self.blend(xx, yy, c, a);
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

    /// Column `x` filled from `top` (fractional) to `bottom`, `cover` of its width, each row in
    /// its colour from `rows`.
    fn column(&mut self, x: i32, top: f32, bottom: f32, cover: f32, rows: &[Rgb]) {
        let t = top.max(0.0);
        let full = t.ceil() as i32;
        let end = (bottom.ceil() as i32).clamp(0, self.h as i32);
        if full > 0 && full <= end {
            let c = rows[(full - 1).min(self.h as i32 - 1) as usize];
            self.blend(x, full - 1, [c[0] as f32, c[1] as f32, c[2] as f32], cover * (full as f32 - t));
        }
        for y in full..end {
            let c = rows[y as usize];
            if cover >= 0.999 {
                self.put(x, y, c);
            } else {
                self.blend(x, y, [c[0] as f32, c[1] as f32, c[2] as f32], cover);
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
/// How long the camera's dip after a hard landing takes.
const DIP_T: f32 = 0.42;
/// Speed from which the lines show: only at the very top of a sprint or in a long leap.
const STREAK_V: f32 = 101.0;

/// How she moves through the animation: blending from the previous pose, the scarf.
struct Anim {
    key: u8,
    from: Pose,
    blend: f32,
    shown: Pose,
    scarf: [[f32; 2]; SCARF],
    /// The ponytail, a short chain like the scarf.
    tail: [[f32; 2]; TAIL_N],
    clock: f32,
}

const SCARF: usize = 6;
const TAIL_N: usize = 4;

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
    /// Camera spring velocity and the last target, for an exact critically damped step
    /// against a linearly moving target (no frame-count-dependent soft clamping).
    cam_velocity: [f32; 2],
    cam_target: [f32; 2],
    /// What the canvas is drawn shifted by on screen (canvas pixels, 0..1): drawing snaps the
    /// camera to whole pixels and the shift puts back the rest, so the scrolling is smooth.
    sub: [f32; 2],
    anim: Anim,
    puffs: [Puff; PUFFS],
    puff_next: usize,
    dust_clock: f32,
    /// One colour per canvas row and the first solid row of each column, filled anew for each far
    /// layer (kept to avoid allocating).
    rows: Vec<Rgb>,
    edge: Vec<i32>,
    birds: [Bird; BIRDS],
    bird_clock: u32,
    streaks: [Streak; STREAKS],
    streak_next: usize,
    streak_clock: f32,
    /// The camera's dip after a hard landing: depth (canvas pixels), time since, offset now.
    shake: f32,
    shake_t: f32,
    shake_off: [f32; 2],
    /// Plane lights in the night sky: x, y in canvas pixels, direction; `plane_wait` counts down.
    plane: [f32; 3],
    plane_on: bool,
    plane_wait: f32,
    last: Option<Instant>,
    playing: bool,
    size: (u32, u32),
}

/// Move a chain after its first point `base`: each link keeps its length `len`, drifts toward
/// `drift` and points at most `up` upward.
fn trail(chain: &mut [[f32; 2]], base: [f32; 2], len: f32, drift: [f32; 2], dt: f32, up: f32) {
    chain[0] = base;
    for i in 1..chain.len() {
        let prev = chain[i - 1];
        let d = [chain[i][0] - prev[0] + drift[0] * dt * 8.0, chain[i][1] - prev[1] + drift[1] * dt * 8.0 - 3.0 * dt];
        let l = (d[0] * d[0] + d[1] * d[1]).sqrt().max(1e-3);
        let (x, mut y) = (d[0] / l, d[1] / l);
        y = y.min(up);
        let l = (x * x + y * y).sqrt().max(1e-3);
        chain[i] = [prev[0] + x / l * len, prev[1] + y / l * len];
    }
}

/// Exact critical spring solution over a linearly moving target. Velocity is continuous,
/// including when a landing changes the target's velocity; there is no position clamp.
fn follow(position: &mut f32, velocity: &mut f32, from: f32, to: f32, omega: f32, dt: f32) {
    if dt <= 0.0 {
        return;
    }
    let target_v = (to - from) / dt;
    let offset = *position - from;
    // Damping is in world space, not relative to the target: a target velocity discontinuity
    // does not become an instantaneous acceleration kick. Shift by the steady tracking lag.
    let lag = 2.0 * target_v / omega;
    let error = offset + lag;
    let j = *velocity - target_v + omega * error;
    let decay = (-omega * dt).exp();
    *position = to - lag + (error + j * dt) * decay;
    *velocity = target_v + (*velocity - target_v - omega * j * dt) * decay;
}

/// Quicker than the physics' own pace: a quick cadence and snappy jumps instead of floating
/// ones. With it she covers about five times her height a second in a full sprint.
const TIME_SCALE: f32 = 1.44;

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
            cam_velocity: [RUN_V, 0.0],
            cam_target: [0.0, 60.0],
            sub: [0.0; 2],
            anim: Anim { key: 0, from: STAND, blend: 1.0, shown: STAND, scarf: [[0.0; 2]; SCARF], tail: [[0.0; 2]; TAIL_N], clock: 0.0 },
            puffs: [Puff::default(); PUFFS],
            puff_next: 0,
            dust_clock: 0.0,
            // One entry each, like the canvas before `layout` has a size.
            rows: vec![[0; 3]],
            edge: vec![0],
            birds: [Bird::default(); BIRDS],
            bird_clock: 0,
            streaks: [Streak::default(); STREAKS],
            streak_next: 0,
            streak_clock: 0.0,
            shake: 0.0,
            shake_t: 0.0,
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
        s.cam_target = s.cam;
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
        self.canvas.w as f32 + 300.0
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
        self.rows = vec![[0; 3]; self.canvas.h];
        self.edge = vec![0; self.canvas.w];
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
            let before = self.runner.phase;
            self.runner.phase = (before + dt / t_cycle).fract();
            // A puff where a foot strikes.
            if self.runner.act == Act::Run && (before * 2.0) as u32 != (self.runner.phase * 2.0) as u32 {
                let (x, y) = (self.runner.x + (STRIDE + PLANT) * FIG - 2.0, self.runner.y + 0.5);
                self.spawn_puff(x, y, -9.0, 5.0, 0.9, 0.34);
            }
        }
        // Dust.
        if let Some(v) = self.runner.landed.take() {
            // Not while the last dip is still going: starting over would jerk the picture.
            if v >= 115.0 && self.shake == 0.0 {
                self.shake = ((v - 95.0) / 45.0).min(1.6);
                self.shake_t = 0.0;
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
        // A critically damped camera, with measured target velocity integrated analytically.
        // The slow vertical spring ignores most of a jump's arc. Horizontal look-ahead
        // compensates tracking lag and never follows a landing impulse directly.
        let [rx, ry] = self.runner.shown();
        let kv = 1.0 - (-1.2 * dt).exp();
        self.cam_v += (self.runner.vx - self.cam_v) * kv;
        let cols = self.canvas.w as f32;
        let target = [rx + cols * 0.12 + 0.42 * self.cam_v, ry];
        for (axis, omega) in [5.0, 2.8].into_iter().enumerate() {
            follow(&mut self.cam[axis], &mut self.cam_velocity[axis], self.cam_target[axis], target[axis], omega, dt);
        }
        self.cam_target = target;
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
        // A hard landing dips the camera once. The dip starts and ends at rest, so the picture
        // never jolts.
        if self.shake > 0.0 {
            self.shake_t += dt;
            let k = self.shake_t / DIP_T;
            if k >= 1.0 {
                self.shake = 0.0;
                self.shake_off = [0.0; 2];
            } else {
                let s = (std::f32::consts::PI * k).sin();
                self.shake_off = [0.0, -self.shake * s * s];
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
        // Getting up from low down (out of a slide or a roll) is a longer way for her limbs.
        // So is dropping off an edge straight out of a stride.
        let falling = self.runner.act == Act::Air && self.runner.style == Style::Fall;
        let blend_t = if a.from.hip_h < 5.5 { 0.22 } else if falling { 0.2 } else { 0.14 };
        a.blend = (a.blend + dt / blend_t).min(1.0);
        let mut target = target;
        if a.blend < 1.0 && a.from.spin < -0.05 {
            // Cut short in the middle of a somersault: turn on to the full circle (the same
            // upright pose) instead of winding back.
            target.spin = -2.0 * std::f32::consts::PI;
        }
        a.shown = if a.blend < 1.0 { Pose::mix(&a.from, &target, smooth(a.blend)) } else { target };
        // Scarf and ponytail: chains that trail behind her.
        let r = &self.runner;
        let sk = skeleton(&a.shown);
        let [rx, ry] = r.shown();
        let at = |p: [f32; 2]| [rx + p[0] * FIG, ry + p[1] * FIG];
        let pull = r.vx.max(20.0) * 0.08;
        let neck = at([sk.neck[0], sk.neck[1] - 0.4]);
        trail(&mut a.scarf, neck, 2.3, [-pull, 0.5], dt, f32::MAX);
        // The ponytail starts high at the back of the head and never stands up (that reads as ears).
        let (st, ct) = sk.tilt.sin_cos();
        let head = at(sk.head);
        let root = [head[0] - 2.0 * ct + 0.9 * st, head[1] + 2.0 * st + 0.9 * ct];
        trail(&mut a.tail, root, 1.8, [-pull * 0.6, -2.6], dt, 0.25);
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
        self.draw_skylines(&pal);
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
        let c = rgb(lerp3(pal.look.outline, pal.near, 0.35));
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
            let t = y as f32 / h as f32;
            let c = if t < 0.32 { lerp3(pal.sky_top, pal.sky_mid, t / 0.32) } else { lerp3(pal.sky_mid, pal.sky_bot, smooth((t - 0.32) / 0.32)) };
            self.canvas.rect(0, y as i32, w as i32, 1, rgb(c));
        }
        // Stars.
        if pal.stars > 0.02 {
            for i in 0..90u32 {
                let hx = hash(i as i32, 1, self.seed as u32);
                let hy = hash(i as i32, 2, self.seed as u32);
                let x = (unit(hx) * w as f32 * 1.4 - self.cam[0] * 0.02).rem_euclid(w as f32) + self.sub[0];
                let y = unit(hy) * h as f32 * 0.5 + self.sub[1];
                let tw = 0.6 + 0.4 * (self.anim.clock * 2.0 + i as f32).sin();
                let bright = if i % 11 == 0 { 1.0 } else { 0.65 };
                self.canvas.dot(x, y, [255.0, 255.0, 240.0], (pal.stars * tw * bright).clamp(0.0, 1.0));
            }
        }
        // Sun or moon with its halo.
        let (ox, oy) = (pal.orb_pos[0] * w as f32 + self.sub[0], pal.orb_pos[1] * h as f32 + self.sub[1]);
        let r = pal.orb_r;
        self.canvas.glow(ox, oy, r * 3.0, pal.orb, 0.32);
        self.canvas.ellipse(ox, oy, r, r, pal.orb, 0.96);
        if pal.stars > 0.02 {
            // Seas on the moon.
            let c = lerp3(pal.orb, pal.sky_mid, 0.35);
            self.canvas.ellipse(ox - r * 0.3, oy - r * 0.2, r * 0.3, r * 0.26, c, 0.5 * pal.stars);
            self.canvas.ellipse(ox + r * 0.25, oy + r * 0.28, r * 0.2, r * 0.2, c, 0.45 * pal.stars);
            self.canvas.ellipse(ox + r * 0.3, oy - r * 0.4, r * 0.14, r * 0.14, c, 0.4 * pal.stars);
        }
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

    /// Long thin evening clouds in two depths.
    fn draw_clouds(&mut self, pal: &Palette) {
        let w = self.canvas.w as f32;
        for (layer, par, y_frac, a) in [(0u32, 0.025f32, 0.13f32, 0.24f32), (1, 0.06, 0.27, 0.36)] {
            let cell = 120.0;
            let left = self.cam[0] * par - w * 0.5 - self.sub[0];
            let first = (left / cell).floor() as i32 - 1;
            for ci in first..first + (w / cell) as i32 + 3 {
                let h = hash(ci, layer as i32, self.seed as u32);
                if unit(h) < 0.3 {
                    continue;
                }
                let cx = ci as f32 * cell + unit(h >> 3) * cell * 0.5 - left;
                let cy = self.canvas.h as f32 * (y_frac + 0.1 * unit(h >> 5)) + self.sub[1];
                let s = 0.7 + unit(h >> 7) * 0.8;
                let c = pal.cloud;
                self.canvas.ellipse(cx, cy, 18.0 * s, 2.2 * s, c, a);
                self.canvas.ellipse(cx - 6.0 * s, cy - 2.0 * s, 9.0 * s, 2.2 * s, c, a);
                self.canvas.ellipse(cx + 9.0 * s, cy + 2.2 * s, 11.0 * s, 1.4 * s, c, a);
            }
        }
    }

    /// The three layers of far buildings, each hiding the foot of the one behind it.
    fn draw_skylines(&mut self, pal: &Palette) {
        let h = self.canvas.h as f32;
        // Speed, height of the base on screen, vertical parallax, building heights.
        let layers: [[f32; 5]; 3] = [[0.12, 0.62, 0.05, 26.0, 20.0], [0.25, 0.74, 0.09, 30.0, 26.0], [0.42, 0.86, 0.14, 34.0, 28.0]];
        let base = layers.map(|l| h * l[1] * 0.9 + (self.cam[1] - 60.0) * l[2] + self.sub[1]);
        for (i, color) in [pal.far, pal.mid, pal.near].into_iter().enumerate() {
            // From here down the next layer covers everything.
            let hidden = layers.get(i + 1).map_or(h, |next| (base[i + 1] - next[3] + 1.0).ceil().clamp(0.0, h));
            self.draw_skyline(pal, layers[i], base[i], hidden as i32, color, i as u32);
        }
    }

    /// One layer of far buildings, scrolling at its share of the camera speed, down to row `bottom`.
    fn draw_skyline(&mut self, pal: &Palette, [par, _, _, hmin, hvar]: [f32; 5], base: f32, bottom: i32, color: Col, layer: u32) {
        let (w, h) = (self.canvas.w, self.canvas.h);
        // Positions are kept fractional and edges drawn with partial cover, so a layer that
        // scrolls slower than the roofs still glides instead of stepping a pixel at a time.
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
        // The outline of the roofs: setbacks, spires, slants and tanks.
        let top_at = |wx: f32| -> f32 {
            let (x0, x1, top, hb) = at(wx);
            let u = (wx - x0) / (x1 - x0);
            let mid = (wx - (x0 + x1) * 0.5).abs();
            top - match (hb >> 3) % 9 {
                0 if (0.18..0.82).contains(&u) => 6.0,
                1 if (0.36..0.64).contains(&u) => 10.0,
                1 if (0.16..0.84).contains(&u) => 5.0,
                2 if mid < 0.6 => 15.0,
                2 if mid < 4.0 => 4.0,
                3 => 8.0 * u,
                4 if (0.55..0.85).contains(&u) => 5.0,
                _ => 0.0,
            }
        };
        // Haze rises from the ground: the layers get lighter toward their feet.
        let haze = [0.55, 0.42, 0.3][layer as usize % 3];
        let from = base - hmin - 10.0;
        for (y, c) in self.rows.iter_mut().enumerate() {
            *c = rgb(lerp3(color, pal.sky_bot, haze * smooth((y as f32 - from) / (hmin + 34.0))));
        }
        let lit = pal.lit * (0.4 + 0.2 * layer as f32);
        let win = lerp3(pal.win_lit, color, 0.45);
        for x in 0..w as i32 {
            let wx = left + x as f32;
            let mut t = [top_at(wx + 0.125), top_at(wx + 0.375), top_at(wx + 0.625), top_at(wx + 0.875)];
            t.sort_unstable_by(|a, b| a.total_cmp(b));
            // The pixel the roof ends in, then above it by how much of the pixel's width is
            // built up at that height.
            self.canvas.column(x, t[3], t[3], 1.0, &self.rows);
            for k in 0..3 {
                if t[k] < t[k + 1] - 0.01 {
                    self.canvas.column(x, t[k], t[k + 1], 0.25 * (k + 1) as f32, &self.rows);
                }
            }
            self.edge[x as usize] = t[3].max(0.0).ceil() as i32;
        }
        // The solid part, row by row.
        let first = self.edge.iter().copied().min().unwrap_or(0);
        for y in first..bottom.min(h as i32) {
            let c = self.rows[y as usize];
            let row = &mut self.canvas.px[y as usize * w * 4..(y as usize + 1) * w * 4];
            for (p, &from) in row.chunks_exact_mut(4).zip(&self.edge) {
                if y >= from {
                    p[..3].copy_from_slice(&c);
                }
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
                    while top + y < bottom as f32 {
                        if unit(hash(i >> 2, (y as i32) / 5, hb)) < lit {
                            for dy in [0.5, 1.5] {
                                self.canvas.dot(sx + 0.5, top + y + dy, win, 0.9);
                            }
                        }
                        y += 5.0;
                    }
                }
                i += 4;
            }
        }
    }

    /// The buildings she runs on.
    fn draw_roofs(&mut self, pal: &Palette) {
        let v = self.view();
        let h = self.canvas.h as i32;
        let cw = self.canvas.w as i32;
        // Facade colours by depth below the roof (the sky lights the upper floors), and their
        // shaded side.
        let mut face = [[[0u8; 3]; 2]; 3 * FACE_ROWS];
        for style in 0..3 {
            for d in 0..FACE_ROWS {
                let c = lerp3(lerp3(pal.face[style], pal.sky_mid, 0.2), pal.face[style], smooth(d as f32 / (FACE_ROWS - 1) as f32));
                face[style * FACE_ROWS + d] = [rgb(c), rgb(lerp3(c, [0.0; 3], 0.26))];
            }
        }
        let cool = lerp3(pal.win_lit, [150.0, 220.0, 255.0], 0.7);
        for r in self.world.chunks.iter().flat_map(|c| c.roofs.iter()) {
            if !v.visible(r.x0 - 3.0, r.x1 + 3.0) {
                continue;
            }
            let (sx0, sx1) = (v.sx(r.x0).round() as i32, v.sx(r.x1).round() as i32);
            let sy = v.sy(r.top).round() as i32;
            let style = r.style as usize % 3;
            let side = (sx1 - 7).max(sx0);
            for y in sy.max(0)..h {
                let c = face[style * FACE_ROWS + ((y - sy) as usize).min(FACE_ROWS - 1)];
                self.canvas.rect(sx0, y, side - sx0, 1, c[0]);
                self.canvas.rect(side, y, sx1 - side, 1, c[1]);
            }
            self.canvas.rect(sx0, sy, 1, h - sy, rgb(lerp3(pal.face[style], pal.rim, 0.35)));
            let lit_share = pal.lit * 0.8 + 0.04;
            let light = |i: i32, j: i32| -> Rgb {
                let k = hash(r.id as i32 * 31 + i, j, 0x51);
                if unit(k) >= lit_share {
                    rgb(pal.win_dark)
                } else if k % 7 == 0 {
                    rgb(cool)
                } else {
                    rgb(pal.win_lit)
                }
            };
            let width = side - sx0;
            let cv = &mut self.canvas;
            match style {
                // A grid of small windows.
                0 => {
                    let n = (width - 4) / 7;
                    let pad = (width - n * 7 + 4) / 2;
                    for j in 0.. {
                        let wy = sy + 9 + j * 9;
                        if wy >= h {
                            break;
                        }
                        for i in 0..n {
                            let wx = sx0 + pad + i * 7;
                            if wx + 3 >= 0 && wx <= cw {
                                cv.rect(wx, wy, 3, 4, light(i, j));
                            }
                        }
                    }
                }
                // Ribbon windows: bands across the floor, lit office by office.
                1 => {
                    let n = (width - 6) / 8;
                    let pad = (width - n * 8 + 1) / 2;
                    for j in 0.. {
                        let wy = sy + 9 + j * 9;
                        if wy >= h {
                            break;
                        }
                        for i in 0..n {
                            let wx = sx0 + pad + i * 8;
                            if wx + 7 >= 0 && wx <= cw {
                                cv.rect(wx, wy, 7, 2, light(i, j));
                            }
                        }
                        cv.tint(sx0 + 1, wy + 3, width - 1, 1, pal.rim, 0.12);
                    }
                }
                // Tall slim windows between pilasters.
                _ => {
                    let n = (width - 4) / 7;
                    let pad = (width - n * 7 + 5) / 2;
                    for i in 0..n {
                        let wx = sx0 + pad + i * 7;
                        if wx + 5 < 0 || wx > cw {
                            continue;
                        }
                        cv.tint(wx - 2, sy + 5, 1, h - sy - 5, pal.rim, 0.1);
                        for j in 0.. {
                            let wy = sy + 9 + j * 10;
                            if wy >= h {
                                break;
                            }
                            cv.rect(wx, wy, 2, 6, light(i, j));
                        }
                    }
                }
            }
            // A neon sign on a few of them.
            let k = hash(r.id as i32, 0x4E, 0x51);
            if k % 5 == 0 && width > 70 {
                let x = sx0 + 8 + ((k >> 8) % (width - 24) as u32) as i32;
                let c = if k & 64 == 0 { [255.0, 84.0, 170.0] } else { [64.0, 226.0, 220.0] };
                let a = (0.45 + pal.lit).min(1.0);
                cv.glow(x as f32 + 3.0, sy as f32 + 22.0, 18.0, c, 0.28 * a);
                cv.rect(x, sy + 9, 7, 27, rgb(pal.win_dark));
                for g in 0..3 {
                    let bits = hash(r.id as i32, g, 0x4F);
                    for p in 0..15 {
                        if bits >> p & 1 != 0 {
                            cv.tint(x + 2 + p % 3, sy + 11 + g * 8 + p / 3, 1, 1, c, a);
                        }
                    }
                }
            }
            // The roof's edge: a cornice with the light on it and its shadow below.
            cv.rect(sx0 - 1, sy, sx1 - sx0 + 2, 1, rgb(pal.rim));
            cv.rect(sx0 - 1, sy + 1, sx1 - sx0 + 2, 2, rgb(pal.roof_top));
            cv.tint(sx0, sy + 3, sx1 - sx0, 2, [0.0; 3], 0.35);
            // Profile and collision are the same function, not decorative slopes over a
            // hidden flat floor. Clip by column so the extra work is bounded by the canvas.
            if r.style >= 3 {
                for x in sx0.max(0)..sx1.min(cw) {
                    let wx = x as f32 - v.w * 0.5 + v.cx;
                    let top = v.sy(r.surface(wx)).round() as i32;
                    let glass = r.style / 3 == 4;
                    let c = if glass { rgb(lerp3(pal.roof_top, cool, 0.4)) } else { rgb(pal.roof_top) };
                    cv.rect(x, top, 1, sy - top + 3, c);
                    cv.rect(x, top, 1, 1, rgb(pal.rim));
                    if glass && (wx - r.x0) as i32 % 9 == 0 {
                        cv.rect(x, top + 1, 1, sy - top + 2, rgb(pal.face[1]));
                    }
                }
            }
        }
    }

    /// Haze toward the bottom: depth between the buildings.
    fn draw_fog(&mut self, pal: &Palette) {
        let (w, h) = (self.canvas.w as i32, self.canvas.h as i32);
        let start = (h as f32 * 0.76) as i32;
        let c = rgb(pal.sky_bot);
        for y in start..h {
            // Opacity in 256ths.
            let a = (y - start) as u32 * 128 / (h - start) as u32;
            let add = c.map(|v| v as u32 * a);
            for p in self.canvas.px[(y * w) as usize * 4..((y + 1) * w) as usize * 4].chunks_exact_mut(4) {
                for k in 0..3 {
                    p[k] = ((p[k] as u32 * (256 - a) + add[k]) >> 8) as u8;
                }
            }
        }
    }

    /// What stands on the roofs. Everything she can step on has the same lit edge as the roofs.
    fn draw_scenery(&mut self, pal: &Palette) {
        let v = self.view();
        let clock = self.anim.clock;
        let dark = |k: f32| rgb(lerp3(pal.face[0], [0.0; 3], k));
        let body = |style: usize, k: f32| rgb(lerp3(pal.face[style], pal.roof_top, k));
        let rim = rgb(pal.rim);
        for r in self.world.chunks.iter().flat_map(|c| c.roofs.iter()) {
            if !v.visible(r.x0, r.x1) {
                continue;
            }
            let base = v.sy(r.surface(r.x1 - 20.0)).round() as i32;
            let cv = &mut self.canvas;
            // A pennant that flutters in the wind at the end of some roofs.
            let k = hash(r.id as i32, 0xF1, 0x51);
            if k % 4 == 0 {
                let x = v.sx(r.x1 - 14.0 - ((k >> 8) % 20) as f32).round() as i32;
                cv.rect(x, base - 19, 1, 19, dark(0.35));
                for i in 1..12 {
                    let wave = (clock * 8.0 - i as f32 * 0.7).sin() * i as f32 * 0.17;
                    let at = [x as f32 + 0.5 - i as f32, base as f32 - 16.0 + wave];
                    let half = 2.6 - i as f32 * 0.18;
                    cv.limb([at[0], at[1] - half], [at[0], at[1] + half], 0.6, 0.6, pal.look.scarf, 0.6);
                }
            }
            for o in &r.obstacles {
                let base = v.sy(r.surface(o.x)).round() as i32;
                let x = v.sx(o.x).round() as i32;
                let w = o.w.round() as i32;
                let hi = o.hi.round() as i32;
                let top = base - hi;
                match o.kind {
                    Kind::Antenna => {
                        let c = dark(0.4);
                        cv.rect(x, top, 1, hi, c);
                        cv.rect(x - 3, top + 3, 7, 1, c);
                        cv.rect(x - 2, top + 6, 5, 1, c);
                        cv.rect(x - 1, top + 9, 3, 1, c);
                        if pal.stars > 0.3 {
                            let blink = (clock * 2.4 + o.x).sin().max(0.0);
                            cv.glow(x as f32 + 0.5, top as f32 - 0.5, 5.0, [255.0, 60.0, 60.0], 0.6 * blink);
                            cv.rect(x, top - 1, 1, 1, [255, 96, 80]);
                        }
                    }
                    // Not behind a duct, where the two would read as one thing.
                    Kind::Tower if r.obstacles.iter().any(|p| p.kind.overhead() && p.x < o.x + o.w + 4.0 && p.x + p.w + 4.0 > o.x) => {}
                    Kind::Tower => {
                        // A water tank on braced legs.
                        let c = dark(0.35);
                        cv.rect(x + 2, base - 11, 1, 11, c);
                        cv.rect(x + w - 3, base - 11, 1, 11, c);
                        let (l, rr, y) = (x as f32 + 2.5, (x + w) as f32 - 2.5, base as f32);
                        let brace = lerp3(pal.face[0], [0.0; 3], 0.35);
                        cv.limb([l, y - 1.0], [rr, y - 10.0], 0.4, 0.4, brace, 1.0);
                        cv.limb([rr, y - 1.0], [l, y - 10.0], 0.4, 0.4, brace, 1.0);
                        cv.rect(x, top + 7, w, 9, body(1, 0.22));
                        cv.rect(x + w - 4, top + 7, 4, 9, dark(0.2));
                        cv.rect(x, top + 9, w, 1, c);
                        cv.rect(x, top + 13, w, 1, c);
                        for i in 0..5 {
                            cv.rect(x - 1 + i * 2, top + 6 - i, w + 2 - i * 4, 1, if i == 4 { rim } else { body(1, 0.5) });
                        }
                    }
                    Kind::Chimney => {
                        cv.rect(x, top, w, hi, body(1, 0.3));
                        let mut yy = top + 5;
                        while yy < base - 1 {
                            cv.rect(x, yy, w, 1, body(1, 0.05));
                            yy += 3;
                        }
                        cv.rect(x + w - 3, top, 3, hi, dark(0.1));
                        cv.rect(x - 1, top + 1, w + 2, 2, rgb(pal.roof_top));
                        cv.rect(x - 1, top, w + 2, 1, rim);
                    }
                    Kind::Crate | Kind::LongCrate => {
                        cv.rect(x, top, w, hi, body(2, 0.45));
                        cv.rect(x + 1, top + 2, w - 2, hi - 3, body(2, 0.2));
                        let c = lerp3(pal.face[2], pal.roof_top, 0.65);
                        cv.limb([x as f32 + 1.5, base as f32 - 1.5], [(x + w) as f32 - 1.5, top as f32 + 2.5], 0.5, 0.5, c, 1.0);
                        cv.rect(x, top, w, 1, rim);
                        if o.kind == Kind::LongCrate {
                            for band in [w / 3, 2 * w / 3] {
                                cv.rect(x + band, top + 1, 2, hi - 1, dark(0.25));
                            }
                        }
                    }
                    Kind::Vent => {
                        cv.rect(x, top, w, hi, body(0, 0.45));
                        let mut yy = top + 2;
                        while yy < base - 1 {
                            cv.rect(x + 2, yy, w - 5, 1, dark(0.4));
                            yy += 2;
                        }
                        cv.rect(x + w - 2, top, 2, hi, dark(0.1));
                        cv.rect(x - 1, top, w + 2, 1, rim);
                        // Steam drifting up and back.
                        let c = lerp3(pal.sky_bot, [255.0; 3], 0.4);
                        for i in 0..3 {
                            let p = (clock * 0.4 + i as f32 / 3.0 + (o.x * 0.13).fract()).fract();
                            let at = [x as f32 + w as f32 * 0.6 - 9.0 * p * p + 1.5 * (p * 7.0).sin(), top as f32 - 2.0 - 18.0 * p];
                            cv.glow(at[0], at[1], 3.0 + 5.0 * p, c, 0.3 * (1.0 - p) * (p * 6.0).min(1.0));
                        }
                    }
                    Kind::Wall | Kind::LowWall | Kind::Bulkhead => {
                        cv.rect(x, top, w, hi, body(1, 0.32));
                        let mut yy = top + 4;
                        let mut odd = 0;
                        while yy < base - 1 {
                            cv.rect(x, yy, w, 1, body(1, 0.02));
                            cv.rect(x + 3 + 3 * odd, yy - 3, 1, 3, body(1, 0.02));
                            odd = 1 - odd;
                            yy += 4;
                        }
                        cv.rect(x + w - 2, top, 2, hi, dark(0.15));
                        cv.rect(x, top + 1, w, 1, rgb(pal.roof_top));
                        cv.rect(x, top, w, 1, rim);
                        if o.kind == Kind::Bulkhead {
                            cv.rect(x + 2, top + 4, (w - 5).max(1), hi - 4, dark(0.35));
                            cv.rect(x + 3, top + hi / 2, 2, 1, rim);
                        }
                    }
                    Kind::AirConditioner => {
                        cv.rect(x, top, w, hi, body(0, 0.6));
                        cv.rect(x, top, w, 1, rim);
                        let fan = [x as f32 + 6.0, top as f32 + hi as f32 * 0.55];
                        cv.ellipse(fan[0], fan[1], 3.4, 3.4, pal.face[0], 1.0);
                        for k in 0..3 {
                            let a = k as f32 * 2.094 + clock * 4.0;
                            cv.limb(fan, [fan[0] + a.cos() * 2.5, fan[1] + a.sin() * 2.5], 0.45, 0.6, pal.rim, 0.65);
                        }
                        for yy in (top + 2..base - 1).step_by(2) {
                            cv.rect(x + w - 6, yy, 4, 1, dark(0.3));
                        }
                    }
                    Kind::Skylight => {
                        // The protective perimeter frame is the collision box; the glazing
                        // is inset, so there is no invisible sloped collision surface.
                        cv.rect(x, top, w, hi, body(1, 0.5));
                        cv.rect(x + 2, top + 2, w - 4, hi - 3, rgb(lerp3(pal.sky_mid, pal.win_lit, 0.25)));
                        cv.rect(x, top, w, 1, rim);
                        for xx in (x + 5..x + w - 2).step_by(5) {
                            cv.rect(xx, top + 1, 1, hi - 1, rim);
                        }
                    }
                    Kind::Billboard => {
                        for xx in [x + 3, x + w - 4] {
                            cv.rect(xx, top + 13, 1, hi - 13, dark(0.4));
                        }
                        cv.rect(x, top, w, 14, body(2, 0.3));
                        cv.rect(x, top, w, 1, rim);
                        // Abstract original graphic, no borrowed logos or lettering.
                        cv.ellipse(x as f32 + 7.0, top as f32 + 6.5, 3.0, 3.0, pal.rim, 0.7);
                        for i in 0..3 {
                            cv.rect(x + 13, top + 3 + i * 3, w - 17 - i, 1, rgb(pal.win_lit));
                        }
                    }
                    Kind::Crane => {
                        let c = lerp3(pal.face[1], pal.rim, 0.2);
                        cv.rect(x + 5, top - 12, 2, hi + 12, rgb(c));
                        cv.limb([x as f32 - 12.0, top as f32 - 8.0], [(x + w + 12) as f32, top as f32 - 8.0], 0.8, 0.8, c, 1.0);
                        cv.limb([(x + 6) as f32, top as f32 - 12.0], [(x + w + 12) as f32, top as f32 - 8.0], 0.4, 0.4, pal.rim, 0.8);
                        cv.rect(x + w + 8, top - 8, 1, 18, rgb(c));
                        cv.rect(x + w + 6, top + 10, 4, 2, rgb(c));
                        for yy in (top - 8..base).step_by(6) {
                            cv.limb([(x + 4) as f32, yy as f32], [(x + 8) as f32, (yy + 6) as f32], 0.4, 0.4, pal.rim, 0.6);
                        }
                    }
                    Kind::FireEscape => {
                        // A facade detail below the course, not a blocking ladder.
                        for xx in [x, x + 7] {
                            cv.rect(xx, base + 3, 1, 40, dark(0.2));
                        }
                        for yy in (base + 4..base + 42).step_by(4) {
                            cv.rect(x, yy, 8, 1, rim);
                        }
                        for yy in [base + 18, base + 36] {
                            cv.rect(x - 4, yy, 18, 2, dark(0.3));
                        }
                    }
                    Kind::Railing => {
                        let c = lerp3(pal.face[1], pal.sky_bot, 0.25);
                        for xx in (x..x + w).step_by(5) {
                            cv.rect(xx, base - 8, 1, 8, rgb(c));
                        }
                        cv.rect(x, base - 8, w, 1, rgb(c));
                    }
                    Kind::Pipe | Kind::Sign | Kind::Scaffold => {}
                }
            }
        }
    }

    /// Ducts are drawn in front of her: she slides under them.
    fn draw_overhead(&mut self, pal: &Palette) {
        let v = self.view();
        let pipe = rgb(lerp3(pal.roof_top, pal.rim, 0.3));
        let under = rgb(lerp3(pal.face[1], pal.roof_top, 0.6));
        let shade = rgb(lerp3(pal.face[1], [0.0; 3], 0.2));
        let post = rgb(lerp3(pal.roof_top, pal.face[1], 0.3));
        for r in self.world.chunks.iter().flat_map(|c| c.roofs.iter()) {
            if !v.visible(r.x0, r.x1) {
                continue;
            }
            for o in r.obstacles.iter().filter(|o| o.kind.overhead()) {
                let base = v.sy(r.surface(o.x)).round() as i32;
                let x = v.sx(o.x).round() as i32;
                let w = o.w.round() as i32;
                let lo = o.lo.ceil() as i32;
                let cv = &mut self.canvas;
                let top = base - o.hi.round() as i32;
                let bottom = base - o.lo.round() as i32;
                // Posts at the back plane, the duct across with a flange at each end and middle.
                cv.rect(x + 2, base - lo, 2, lo, post);
                cv.rect(x + w - 4, base - lo, 2, lo, post);
                cv.rect(x, top, w, bottom - top, pipe);
                cv.rect(x, bottom - 2, w, 2, under);
                cv.rect(x, top, w, 1, rgb(pal.rim));
                for fx in [x - 1, x + w / 2 - 1, x + w - 1] {
                    cv.rect(fx, base - lo - 5, 2, 5, shade);
                }
                if o.kind == Kind::Sign {
                    cv.rect(x + 2, top + 2, w - 4, (bottom - top - 4).max(1), shade);
                    for i in 0..3 {
                        cv.rect(x + 4 + i * 5, top + 3, 3, 2, rgb(pal.win_lit));
                    }
                } else if o.kind == Kind::Scaffold {
                    for xx in (x + 2..x + w - 2).step_by(6) {
                        cv.limb([xx as f32, (bottom - 1) as f32], [(xx + 5) as f32, (top + 1) as f32], 0.45, 0.45, pal.face[1], 1.0);
                    }
                }
            }
        }
    }

    fn draw_runner(&mut self, pal: &Palette) {
        let sk = skeleton(&self.anim.shown);
        // Anchor: feet touch the surface (the shoe's radius is about 1, so lift by that).
        let [rx, ry] = self.runner.shown();
        let origin = [self.sx(rx), self.sy(ry) - 1.1];
        let clock = self.anim.clock;
        // The chains in canvas coordinates, with a wave running down them.
        let v = self.view();
        let mut scarf = [[0.0; 2]; SCARF];
        for (i, (to, p)) in scarf.iter_mut().zip(self.anim.scarf).enumerate() {
            *to = [v.sx(p[0]), v.sy(p[1]) + 0.2 * i as f32 * (clock * 15.0 - 1.1 * i as f32).sin()];
        }
        let mut tail = [[0.0; 2]; TAIL_N];
        for (i, (to, p)) in tail.iter_mut().zip(self.anim.tail).enumerate() {
            *to = [v.sx(p[0]), v.sy(p[1]) + 0.18 * i as f32 * (clock * 12.0 - 1.3 * i as f32).sin()];
        }
        draw_figure(&mut self.canvas, &sk, origin, &pal.look, &scarf, &tail);
    }

    fn draw_puffs(&mut self, pal: &Palette) {
        let c = lerp3(pal.rim, [255.0; 3], 0.35);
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

/// A part of the figure: ends, radii and colour (canvas coordinates).
type Part = ([f32; 2], [f32; 2], f32, f32, Col);

/// Parts that belong together get one outline around them.
fn outlined(cv: &mut Canvas, outline: Col, parts: &[Part]) {
    for &(a, b, ra, rb, _) in parts {
        cv.limb(a, b, ra + 0.7, rb + 0.7, outline, 0.78);
    }
    for &(a, b, ra, rb, c) in parts {
        cv.limb(a, b, ra, rb, c, 1.0);
    }
}

/// The figure with its ground anchor at `origin` (canvas coordinates), drawn `FIG` times larger
/// than the skeleton. `scarf` and `tail` are the points of the two chains on the canvas.
fn draw_figure(cv: &mut Canvas, sk: &Skel, origin: [f32; 2], look: &Look, scarf: &[[f32; 2]], tail: &[[f32; 2]]) {
    let at = |p: [f32; 2]| [origin[0] + p[0] * FIG, origin[1] - p[1] * FIG];
    let part = |a: [f32; 2], b: [f32; 2], t: f32| [lerp(a[0], b[0], t), lerp(a[1], b[1], t)];
    // The far side is a shade darker.
    let dim = |c: Col| lerp3(c, look.outline, 0.38);
    // The foot points across the shin; on the ground the toe does not sink in.
    let toe = |i: usize| {
        let (k, f) = (sk.knee[i], sk.foot[i]);
        let l = (f[0] - k[0]).hypot(f[1] - k[1]).max(1e-3);
        let d = [(f[0] - k[0]) / l, (f[1] - k[1]) / l];
        let mut t = [f[0] - 2.0 * d[1], f[1] + 2.0 * d[0]];
        if sk.spin == 0.0 && f[1] < 1.2 {
            t[1] = t[1].max(0.0);
        }
        t
    };
    let hip = at(sk.hip);
    let neck = at(sk.neck);
    let shoulder = part(hip, neck, 0.86);
    let leg = |i: usize, c: &dyn Fn(Col) -> Col| -> [Part; 3] {
        let (knee, foot) = (at(sk.knee[i]), at(sk.foot[i]));
        [(hip, knee, 1.45, 1.05, c(look.pants)), (knee, foot, 1.05, 0.7, c(look.pants)), (foot, at(toe(i)), 0.95, 0.75, c(look.shoe))]
    };
    let arm = |i: usize, c: &dyn Fn(Col) -> Col| -> [Part; 3] {
        let (elbow, hand) = (at(sk.elbow[i]), at(sk.hand[i]));
        [(shoulder, elbow, 1.15, 0.85, c(look.jacket)), (elbow, hand, 0.75, 0.55, c(look.skin)), (hand, hand, 0.85, 0.85, c(look.skin))]
    };
    // The scarf behind everything, thinning to its end.
    let n = scarf.len().max(2) as f32 - 1.0;
    for pass in 0..2 {
        for (i, w) in scarf.windows(2).enumerate() {
            let (ra, rb) = (1.3 - 0.9 * i as f32 / n, 1.3 - 0.9 * (i + 1) as f32 / n);
            if pass == 0 {
                cv.limb(w[0], w[1], ra + 0.6, rb + 0.6, look.outline, 0.5);
            } else {
                cv.limb(w[0], w[1], ra, rb, look.scarf, 1.0);
            }
        }
    }
    outlined(cv, look.outline, &arm(1, &dim));
    outlined(cv, look.outline, &leg(1, &dim));
    if tail.len() >= 4 {
        let c = look.hair;
        // When she looks back the ponytail swings round with her head, to the other side.
        let hx = at(sk.head)[0];
        let swung = |i: usize| [hx + (tail[i][0] - hx) * (1.0 - 1.75 * sk.turn), tail[i][1] + 0.7 * sk.turn * i as f32];
        let t = [swung(0), swung(1), swung(2), swung(3)];
        outlined(cv, look.outline, &[(t[0], t[1], 1.05, 1.2, c), (t[1], t[2], 1.2, 0.85, c), (t[2], t[3], 0.85, 0.35, c)]);
    }
    let chest = part(hip, neck, 0.78);
    outlined(cv, look.outline, &[(hip, chest, 1.5, 2.05, look.jacket), (hip, part(hip, neck, 0.1), 1.6, 1.55, look.pants)]);
    outlined(cv, look.outline, &leg(0, &|c| c));
    // Head: face to the front, hair over the top and back.
    let hd = at(sk.head);
    let (st, ct) = sk.tilt.sin_cos();
    // `f` along the face, `u` out of the crown, on the canvas.
    let off = |f: f32, u: f32| [hd[0] + ct * f + st * u, hd[1] + st * f - ct * u];
    outlined(cv, look.outline, &[(shoulder, hd, 0.8, 0.8, look.skin), (hd, hd, 2.35, 2.35, look.skin)]);
    // Looking back mirrors the head: `s` goes from 1 (ahead) through 0 (at us) to -1 (behind).
    let s = 1.0 - 2.0 * sk.turn;
    cv.limb(off(-0.7 * s, 0.8), off(0.6 * s, 1.25), 1.85, 1.35, look.hair, 1.0);
    cv.limb(off(-1.0 * s, 0.6), off(-1.2 * s, -0.5), 1.4, 1.0, look.hair, 1.0);
    // An eye shows where she is looking.
    cv.limb(off(1.25 * s, -0.1), off(1.25 * s, -0.1), 0.4, 0.4, look.outline, 0.85);
    // Hair band in the scarf's colour.
    cv.limb(off(-1.9 * s, 1.1), off(-1.9 * s, 1.1), 0.75, 0.75, look.scarf, 1.0);
    // The knot at the neck.
    let knot = part(hip, neck, 0.94);
    cv.limb([knot[0] - 1.0, knot[1]], [knot[0] + 0.8, knot[1] + 0.2], 1.1, 1.2, look.scarf, 1.0);
    outlined(cv, look.outline, &arm(0, &|c| c));
}

/// Height of the facade's shading below a roof edge.
const FACE_ROWS: usize = 64;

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
        let mut kinds = [false; OBSTACLES.len()];
        let mut profiles = [false; 5];
        for seed in 0..200u64 {
            let rs = roofs(seed, 50_000.0);
            for pair in rs.windows(2) {
                let (a, b) = (&pair[0], &pair[1]);
                let gap = b.x0 - a.x1;
                let dh = b.top - a.top;
                assert!(gap >= -0.001, "seed {seed}: overlap");
                assert!(b.x1 - b.x0 >= 80.0, "seed {seed}: roof too narrow");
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
                profiles[(r.style / 3) as usize] = true;
                let mut last_end = r.x0 + LEAD - 1.0;
                for o in r.obstacles.iter().filter(|o| o.kind.solid() || o.kind.overhead()) {
                    let index = OBSTACLES.iter().position(|spec| spec.0 == o.kind).unwrap();
                    kinds[index] = true;
                    let (_, w0, w1, lo, h0, h1) = OBSTACLES[index];
                    assert!(o.w >= w0 && o.w <= w1 && o.hi >= h0 && o.hi <= h1 && o.lo == lo);
                    assert_eq!(r.style / 3, 0, "blocking equipment must have a flat runway");
                    assert!(o.x >= r.x0 + LEAD - 0.01 && o.x + o.w <= r.x1 - TAIL + 0.01, "seed {seed}: obstacle outside its zone");
                    assert!(o.x >= last_end + SPACING - 1.0 || o.x >= last_end && last_end < r.x0 + LEAD, "seed {seed}: obstacles too close");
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
        // Over all seeds together (one roof cannot hold every kind).
        assert!(kinds.into_iter().all(|seen| seen), "a declared obstacle was never generated");
        assert!(profiles.into_iter().all(|seen| seen), "a declared roof profile was never generated");
    }

    /// How many seeds a long simulation covers: all of them in a release build, a sample in a
    /// debug build (which CI runs), where each takes many times longer.
    fn seeds(release: u64, debug: u64) -> u64 {
        if cfg!(debug_assertions) {
            debug
        } else {
            release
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
        let mut techniques = [0u32; TECHNIQUES];
        for seed in 0..seeds(100, 16) {
            let r = run(seed, 30_000.0, if seed % 2 == 0 { 1.0 / 60.0 } else { 1.0 / 25.0 });
            for (t, m) in total.iter_mut().zip(r.moves) {
                *t += m;
            }
            for (t, m) in techniques.iter_mut().zip(r.performed) {
                *t += m;
            }
        }
        eprintln!("MOVES {total:?}");
        // Every move was used somewhere (the hang and climb are too rare to ask for in a sample).
        for (i, n) in total.iter().enumerate() {
            assert!(*n > 0 || i == Move::Grab as usize || i == Move::Climb as usize, "move {i} never happened: {total:?}");
        }
        // Catching a ledge by the hands is the one move that stops her: the rare exception.
        let jumps: u32 = [Move::Hop, Move::Vault, Move::Jump, Move::Long, Move::Double, Move::Kick].iter().map(|&m| total[m as usize]).sum();
        assert!(total[Move::Grab as usize] * 500 < jumps, "{} grabs in {jumps} jumps", total[Move::Grab as usize]);
        // A planned clean landing deliberately wins over hanging/mantling. Those four rare
        // techniques have mandatory execution fixtures below, not a random frequency quota.
        for spec in &REPERTOIRE {
            assert!(techniques[spec.technique as usize] > 0 || matches!(spec.family, Family::Hang | Family::Climb),
                "{} never occurred in the seeded run: {techniques:?}", spec.name);
        }
    }

    /// The whole scene as it runs on screen, at every tempo setting and at the frame rates of a
    /// 60 Hz monitor, a battery (half rate), a fast monitor and an irregular one.
    #[test]
    fn she_keeps_going_at_every_tempo_and_frame_rate() {
        for speed in 0..3u32 {
            for seed in 100..100 + seeds(40, 8) {
                let mut s = Parkour::with_seed(480, 270, seed);
                s.set_options(&Settings { parkour_speed: speed, ..Settings::default() });
                let fps = [60.0f32, 30.0, 144.0, 0.0][seed as usize % 4];
                let (mut t, mut mark, mut from, mut n) = (0.0f32, 0.0f32, s.runner.x, 0u32);
                while t < 75.0 {
                    n += 1;
                    let dt = if fps > 0.0 { 1.0 / fps } else { 0.004 + 0.06 * unit(hash(n as i32, 3, seed as u32)) };
                    s.update(dt);
                    t += dt;
                    assert!(s.runner.y >= 0.0, "tempo {speed} seed {seed}: fell at x {}", s.runner.x);
                    if t - mark >= 2.0 {
                        // Even the slow tempo covers far more than this in two seconds.
                        assert!(s.runner.x - from > 60.0, "tempo {speed} seed {seed}: only {} in 2 s at x {} ({:?})", s.runner.x - from, s.runner.x, s.runner.act);
                        (mark, from) = (t, s.runner.x);
                    }
                }
                assert_eq!(s.runner.rescues, 0, "tempo {speed} seed {seed}: missed a jump");
            }
        }
    }

    /// The scrolling never jolts: from one frame to the next it only ever changes a little, also
    /// through take-offs, hard landings and the camera's dip.
    #[test]
    fn the_picture_scrolls_without_jolts() {
        for speed in 0..3u32 {
            // The faster she runs, the more may change between two frames.
            let tempo = [0.6f32, 1.0, 1.4][speed as usize] * TIME_SCALE / 1.2;
            for seed in 0..seeds(6, 2) {
                let mut s = Parkour::with_seed(1920, 1080, seed);
                s.set_options(&Settings { parkour_speed: speed, ..Settings::default() });
                let at = |s: &Parkour| [s.cam[0] + s.shake_off[0], s.cam[1] + s.shake_off[1]];
                for _ in 0..60 {
                    s.update(1.0 / 60.0);
                }
                let mut prev = at(&s);
                s.update(1.0 / 60.0);
                let mut now = at(&s);
                for frame in 0..5_000 {
                    s.update(1.0 / 60.0);
                    let next = at(&s);
                    let jolt = [0, 1].map(|k| (next[k] - 2.0 * now[k] + prev[k]).abs());
                    assert!(jolt[0] < 0.2 * tempo * tempo + 0.05, "tempo {speed} seed {seed} frame {frame}: sideways {}", jolt[0]);
                    assert!(jolt[1] < 0.2 * tempo * tempo + 0.05, "tempo {speed} seed {seed} frame {frame}: up and down {}", jolt[1]);
                    assert!(next[0] > now[0], "tempo {speed} seed {seed} frame {frame}: scrolled backwards");
                    (prev, now) = (now, next);
                }
            }
        }
    }

    /// While a foot is on the roof it stays where it was put down, however fast she is.
    #[test]
    fn the_planted_foot_does_not_slide() {
        let (mut checked, mut worst) = (0u32, 0.0f32);
        for seed in 0..seeds(8, 3) {
            let mut s = Parkour::with_seed(480, 270, seed);
            let mut prev: Option<[Option<f32>; 2]> = None;
            for _ in 0..6_000 {
                s.update(1.0 / 60.0);
                let r = &s.runner;
                // Plain running: not just after a move (the pose still blends) or gathering.
                if r.act != Act::Run || s.anim.blend < 1.0 || r.ant > 0.0 {
                    prev = None;
                    continue;
                }
                let sk = skeleton(&s.anim.shown);
                let x = r.shown()[0];
                let planted = [0, 1].map(|i| {
                    let u = (r.phase + 0.5 * i as f32).fract();
                    (u > 0.02 && u < STANCE - 0.02).then(|| x + sk.foot[i][0] * FIG)
                });
                if let Some(p) = prev {
                    for i in 0..2 {
                        if let (Some(a), Some(b)) = (p[i], planted[i]) {
                            worst = worst.max((a - b).abs());
                            checked += 1;
                        }
                    }
                }
                prev = Some(planted);
            }
        }
        // She moves about 2 units a frame.
        assert!(checked > 1000 && worst < 0.25, "slid {worst} in a frame ({checked} checked)");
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
    fn a_scene_without_a_size_still_draws() {
        let mut p = Parkour::with_seed(0, 0, 1);
        p.update(1.0 / 60.0);
        p.draw();
        p.resize(640, 360, 1.0);
        p.draw();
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
    fn she_sprints_with_both_feet_off_the_roof_between_steps() {
        // On screen she covers about five times her own height each second, and more in a full
        // sprint. (The version before this ran 55 units a second, 77 on the fast setting.)
        let mut s = Parkour::with_seed(480, 270, 5);
        let from = s.runner.x;
        let mut top = 0.0f32;
        for _ in 0..3600 {
            s.update(1.0 / 60.0);
            if s.runner.act == Act::Run {
                top = top.max(s.runner.vx * TIME_SCALE);
            }
        }
        let speed = (s.runner.x - from) / 60.0;
        assert!(speed > 4.5 * BODY_H, "only {speed} units a second");
        assert!(top > 5.5 * BODY_H, "top speed only {top}");
        let off = (0..100).filter(|&i| skeleton(&run_pose(i as f32 / 100.0)).foot.iter().all(|f| f[1] > 0.1)).count();
        assert!(off >= 30, "in the air only {off} % of the stride");
    }

    /// Short jumps do not slow her down: she keeps the speed she came with.
    #[test]
    fn moves_do_not_brake_her() {
        let (mut frames, mut slow) = (0u32, 0u32);
        for seed in 0..seeds(12, 4) {
            let mut w = World::new(seed);
            let mut r = Runner::new(seed);
            while r.x < 15_000.0 {
                w.advance(r.x, 700.0, 700.0);
                r.step(&w, 1.0 / 60.0);
                frames += 1;
                slow += (r.vx < 0.8 * RUN_V) as u32;
            }
        }
        assert!(slow * 100 < frames, "{slow} of {frames} frames well below her running speed");
    }

    /// Blending between two poses never makes a limb jump, even when it has to go half way round.
    #[test]
    fn blending_limbs_goes_round_the_same_way() {
        let at = |angle: f32| Pose { hands: [[6.0 * angle.cos(), 6.0 * angle.sin()]; 2], ..STAND };
        let from = at(2.7);
        let mut last: Option<[f32; 2]> = None;
        // The far end swings past the point that is exactly opposite.
        for i in 0..=40 {
            let hand = Pose::mix(&from, &at(-0.1 - 0.025 * i as f32), 0.5).hands[0];
            if let Some(l) = last {
                assert!((hand[0] - l[0]).hypot(hand[1] - l[1]) < 0.2, "jumped from {l:?} to {hand:?}");
            }
            last = Some(hand);
        }
    }

    /// The foot's path over a stride has no jumps, also where it leaves and meets the roof, and
    /// there it moves back as fast as the planted foot.
    #[test]
    fn the_swinging_foot_never_jerks() {
        let planted = -2.0 * STRIDE / STANCE;
        let x = |phase: f32| run_pose(phase.rem_euclid(1.0)).feet[0][0];
        let d = 1.0e-3;
        for edge in [0.0, STANCE] {
            for side in [-1.0, 1.0] {
                let at = edge + side * 2.0 * d;
                let v = (x(at + d) - x(at - d)) / (2.0 * d);
                assert!((v - planted).abs() < 0.15 * planted.abs(), "foot speed {v} at {at}, planted {planted}");
            }
        }
        let mut prev = swing(0.0);
        for i in 1..=1000 {
            let p = swing(i as f32 / 1000.0);
            assert!((p[0] - prev[0]).hypot(p[1] - prev[1]) < 0.08 && p[1] >= 0.0, "at {i}: {prev:?} to {p:?}");
            prev = p;
        }
    }

    /// Sliding, her head passes just under the duct (it is drawn in front of her).
    #[test]
    fn a_roll_stays_on_top_of_the_roof() {
        let mut r = Runner::new(1);
        r.act = Act::Roll;
        for i in 0..=40 {
            r.t = SUBSTEP + ROLL_T * i as f32 / 40.0;
            let low = lowest(&skeleton(&r.pose(0.0)));
            assert!(low > -0.01, "through the roof by {low} at {i}");
        }
    }

    #[test]
    fn the_slide_fits_under_the_duct() {
        for pose in [SLIDING, SLIDING_FLAT] {
            let sk = skeleton(&pose);
            let top = sk.head[1] * FIG + 1.1 + 2.35;
            assert!(top <= SLIDE_H + 4.0 + 1.5, "head top {top}");
        }
    }

    #[test]
    fn themes_change_gradually_over_distance() {
        // Night at the start, through most of the day, and again on the next day.
        for x in [0.0, THEME_LEN * 0.5, THEME_LEN * 0.85, THEME_LEN * 1.2] {
            assert_eq!(palette_at(x, 0).sky_top, NIGHT.sky_top, "at {x}");
        }
        assert_eq!(palette_at(THEME_LEN * 0.915, 0).sky_top, SUNRISE.sky_top);
        assert_eq!(palette_at(THEME_LEN * 0.965, 0).sky_top, DUSK.sky_top);
        // In between, a blend: no jump from one frame to the next.
        let (mut night, mut worst) = (0, 0.0f32);
        let mut prev = palette_at(0.0, 0).sky_top;
        for i in 1..=30_000 {
            let c = palette_at(i as f32, 0).sky_top;
            night += (c == NIGHT.sky_top) as u32;
            worst = worst.max((0..3).map(|k| (c[k] - prev[k]).abs()).fold(0.0, f32::max));
            prev = c;
        }
        assert!(worst < 1.0, "theme jumped by {worst}");
        assert!(night >= 30_000 * 85 / 100, "night only {night} of 30000");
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
            run_pose(0.0), run_pose(0.12), run_pose(0.24), run_pose(0.36), run_pose(0.48), run_pose(0.62), run_pose(0.74), run_pose(0.88),
            STAND, TAKEOFF, RISE_HOP, RISE_JUMP, RISE_LONG, DESCEND, VAULTING, SPEED_VAULT, DIVE_VAULT, RISE_TUCK, SQUASH, WALLING, SLIDING, CROUCH, TUCK, HANGING, MANTLE,
            LAZY_VAULT, SLIDING_FLAT, LAYOUT, KICKING, FLIP,
            // Looking back over her shoulder: ahead, half way, turned.
            run_pose(0.3), Pose { turn: 0.5, ..run_pose(0.3) }, Pose { turn: 1.0, ..run_pose(0.3) },
        ];
        let per = 11;
        let lines = poses.len().div_ceil(per);
        let (w, h) = (per * 34 + 8, 48 * lines);
        let mut cv = Canvas::new(w, h);
        cv.rect(0, 0, w as i32, h as i32, [200, 200, 210]);
        for line in 0..lines as i32 {
            cv.rect(0, 40 + 48 * line, w as i32, 8, [90, 90, 110]);
        }
        for (i, p) in poses.iter().enumerate() {
            let sk = skeleton(p);
            let origin = [22.0 + 34.0 * (i % per) as f32, 38.9 + 48.0 * (i / per) as f32];
            let at = |p: [f32; 2]| [origin[0] + p[0] * FIG, origin[1] - p[1] * FIG];
            let (neck, head) = (at(sk.neck), at(sk.head));
            let scarf: Vec<[f32; 2]> = (0..SCARF).map(|k| [neck[0] - 2.4 * k as f32, neck[1] + 0.2 * k as f32]).collect();
            let tail: Vec<[f32; 2]> = (0..TAIL_N).map(|k| [head[0] - 2.2 - 1.6 * k as f32, head[1] - 0.6 + 0.6 * k as f32]).collect();
            draw_figure(&mut cv, &sk, origin, &DUSK.look, &scarf, &tail);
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

    /// With `WM_PARKOUR_TIME=1` set, prints what a frame costs at 1920x1080 (update and draw).
    #[test]
    fn draw_time() {
        if std::env::var("WM_PARKOUR_TIME").is_err() {
            return;
        }
        let (mut update, mut draw, mut frames) = (0.0f64, 0.0f64, 0u32);
        for theme in 1..=3 {
            let mut s = Parkour::with_seed(1920, 1080, 3);
            s.set_options(&Settings { parkour_theme: theme, ..Settings::default() });
            for _ in 0..3000 {
                let a = Instant::now();
                s.update(1.0 / 60.0);
                let b = Instant::now();
                s.draw();
                std::hint::black_box(&s.canvas.px);
                update += (b - a).as_secs_f64();
                draw += b.elapsed().as_secs_f64();
                frames += 1;
            }
        }
        eprintln!("TIME per frame: update {:.1} us, draw {:.1} us", 1e6 * update / frames as f64, 1e6 * draw / frames as f64);
    }

    /// With `WM_PARKOUR_PNG=<folder>` set, writes film strips: one row per move, the picture around
    /// her every few frames from where the move starts, for judging the motion.
    #[test]
    fn film_strips() {
        let Ok(dir) = std::env::var("WM_PARKOUR_PNG") else { return };
        const CW: usize = 72;
        const CH: usize = 56;
        const COLS: usize = 12;
        type Starts = fn(&Runner) -> bool;
        let rows: [(&str, Starts); 14] = [
            ("sprint", |r| r.act == Act::Run && r.t > 0.5 && r.glance < 0.0),
            ("glance", |r| r.act == Act::Run && r.glance >= 0.0),
            ("vault", |r| r.act == Act::Air && r.style == Style::Vault && r.alt != 3),
            ("lazy vault", |r| r.act == Act::Air && r.style == Style::Vault && r.alt == 3),
            ("long", |r| r.act == Act::Air && r.style == Style::Long && r.flip == 0.0),
            ("flip", |r| r.act == Act::Air && r.flip > 0.0 && r.alt % 2 == 0),
            ("layout flip", |r| r.act == Act::Air && r.flip > 0.0 && r.alt % 2 == 1),
            ("double", |r| r.act == Act::Air && r.style == Style::Double && r.t > 0.2),
            ("kick", |r| r.act == Act::Air && r.aer.mode == Mode::KickRise),
            ("wallrun", |r| r.act == Act::WallRun),
            ("climb", |r| r.act == Act::Hang),
            ("slide", |r| r.act == Act::Slide && r.alt == 0),
            ("flat slide", |r| r.act == Act::Slide && r.alt == 1),
            ("roll", |r| r.act == Act::Roll),
        ];
        for (page, theme) in [("dusk", 1), ("night", 2), ("sunrise", 3)] {
            let mut sheet = vec![0u8; CW * COLS * CH * rows.len() * 4];
            for (line, &(name, starts)) in rows.iter().enumerate() {
                let mut found = None;
                for seed in theme as u64..60 {
                    let mut s = Parkour::with_seed(960, 540, seed);
                    s.set_options(&Settings { parkour_theme: theme, ..Settings::default() });
                    if (0..20_000).any(|_| {
                        s.update(1.0 / 60.0);
                        starts(&s.runner)
                    }) {
                        found = Some(s);
                        break;
                    }
                }
                let Some(mut s) = found else { panic!("no {name}") };
                for n in 0..COLS {
                    s.draw();
                    let [rx, ry] = s.runner.shown();
                    let (cx, cy) = (s.sx(rx) as i32 - CW as i32 / 2, s.sy(ry) as i32 - CH as i32 * 3 / 4);
                    for y in 0..CH {
                        for x in 0..CW {
                            let px = (cx + x as i32).clamp(0, s.canvas.w as i32 - 1) as usize;
                            let py = (cy + y as i32).clamp(0, s.canvas.h as i32 - 1) as usize;
                            let from = (py * s.canvas.w + px) * 4;
                            let to = ((line * CH + y) * CW * COLS + n * CW + x) * 4;
                            sheet[to..to + 4].copy_from_slice(&s.canvas.px[from..from + 4]);
                        }
                    }
                    for _ in 0..3 {
                        s.update(1.0 / 60.0);
                    }
                }
            }
            png(&std::path::Path::new(&dir).join(format!("moves_{page}.png")), CW * COLS, CH * rows.len(), &sheet, 2);
        }
    }

    /// With `WM_PARKOUR_PNG=<folder>` set, writes every single frame (at 60 a second) through a
    /// few jumps, from just before the take-off to after the landing.
    #[test]
    fn jumps_frame_by_frame() {
        let Ok(dir) = std::env::var("WM_PARKOUR_PNG") else { return };
        const CW: usize = 96;
        const CH: usize = 72;
        const COLS: usize = 8;
        const ROWS_N: usize = 8;
        type Wanted = fn(&Runner) -> bool;
        let jumps: [(&str, Wanted); 4] = [
            ("jump", |r| r.style == Style::Jump && r.flip == 0.0 && r.flight > 0.7),
            ("hop", |r| r.style == Style::Hop),
            ("vault", |r| r.style == Style::Vault),
            ("drop", |r| matches!(r.style, Style::Long | Style::Jump) && r.flight > 0.84),
        ];
        for (name, wanted) in jumps {
            let mut s = Parkour::with_seed(960, 540, 3);
            // Find the take-off, then play the same run again up to a few frames before it.
            let mut frame = 0;
            while !(s.runner.act == Act::Air && s.runner.t < 0.02 && wanted(&s.runner)) {
                s.update(1.0 / 60.0);
                frame += 1;
                assert!(frame < 100_000, "no {name}");
            }
            let mut s = Parkour::with_seed(960, 540, 3);
            for _ in 0..frame - 6 {
                s.update(1.0 / 60.0);
            }
            let mut sheet = vec![0u8; CW * COLS * CH * ROWS_N * 4];
            for n in 0..COLS * ROWS_N {
                s.draw();
                let [rx, ry] = s.runner.shown();
                let (cx, cy) = (s.sx(rx) as i32 - CW as i32 / 2, s.sy(ry) as i32 - CH as i32 * 3 / 4);
                for y in 0..CH {
                    for x in 0..CW {
                        let px = (cx + x as i32).clamp(0, s.canvas.w as i32 - 1) as usize;
                        let py = (cy + y as i32).clamp(0, s.canvas.h as i32 - 1) as usize;
                        let from = (py * s.canvas.w + px) * 4;
                        let to = ((n / COLS * CH + y) * CW * COLS + n % COLS * CW + x) * 4;
                        sheet[to..to + 4].copy_from_slice(&s.canvas.px[from..from + 4]);
                    }
                }
                s.update(1.0 / 60.0);
            }
            png(&std::path::Path::new(&dir).join(format!("frames_{name}.png")), CW * COLS, CH * ROWS_N, &sheet, 3);
        }
    }

    /// With `WM_PARKOUR_PNG=<folder>` set, writes the picture for the documentation: part of the
    /// screen around her in mid-leap, enlarged.
    #[test]
    fn documentation_picture() {
        let Ok(dir) = std::env::var("WM_PARKOUR_PNG") else { return };
        const CW: usize = 256;
        const CH: usize = 144;
        let mut s = Parkour::with_seed(960, 540, 3);
        s.set_options(&Settings { parkour_theme: 1, ..Settings::default() });
        let leaping = |s: &Parkour| {
            let r = &s.runner;
            let over_gap = s.world.ground(r.x) == NO_GROUND;
            r.act == Act::Air && r.style == Style::Long && r.flip == 0.0 && over_gap && r.t > 0.3
        };
        let found = (0..200_000).any(|_| {
            s.update(1.0 / 60.0);
            leaping(&s)
        });
        assert!(found);
        s.draw();
        let [rx, ry] = s.runner.shown();
        let (cx, cy) = (s.sx(rx) as i32 - CW as i32 * 2 / 5, s.sy(ry) as i32 - CH as i32 / 2);
        let mut out = vec![0u8; CW * CH * 4];
        for y in 0..CH {
            for x in 0..CW {
                let px = (cx + x as i32).clamp(0, s.canvas.w as i32 - 1) as usize;
                let py = (cy + y as i32).clamp(0, s.canvas.h as i32 - 1) as usize;
                let from = (py * s.canvas.w + px) * 4;
                out[(y * CW + x) * 4..(y * CW + x) * 4 + 4].copy_from_slice(&s.canvas.px[from..from + 4]);
            }
        }
        png(&std::path::Path::new(&dir).join("docs_parkour.png"), CW, CH, &out, 3);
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
        for seed in 0..seeds(10, 3) {
            let mut s = Parkour::with_seed(480, 270, seed);
            let (mut prev, mut at) = (rel_joints(&s), s.runner.shown());
            for _ in 0..20_000 {
                s.update(1.0 / 60.0);
                let (j, p) = (rel_joints(&s), s.runner.shown());
                let w = prev.iter().zip(&j).map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1])).fold(0.0, f32::max);
                frames += 1;
                // 8 units at the old tempo; the run is 20 % faster since `TIME_SCALE` 1.44.
                over += (w > 9.6) as u32;
                worst = worst.max(w);
                step = step.max((p[0] - at[0]).hypot(p[1] - at[1]));
                (prev, at) = (j, p);
            }
        }
        // The fastest she goes is a long jump (about 185 units/s, 3.2 per frame, more while the drawing
        // catches up with a step up); that step used to be a jump of up to 8.
        // 1.4.1 made the whole run 20 % faster (`TIME_SCALE` 1.2 -> 1.44), so the limit grows with it.
        assert!(step < 6.0, "she moved {step} in one frame");
        // Limbs are fast in a somersault or a roll, but nothing jumps: no frame over 16 units, and
        // the quick ones are rare (before the pose fixes this was one frame in 70).
        assert!(worst < 16.0, "a joint moved {worst} in one frame");
        assert!(over * 2000 < frames, "{over} of {frames} frames with a joint over 9.6 units");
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
        // Walls now have several answers (wall ascent, kick, ledge catch), so fewer are wall runs.
        assert!(runs > 10 && flips > 0, "wall runs {runs}, flips {flips}");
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
        assert_eq!(a.runner.performed, b.runner.performed);
        assert_eq!((a.runner.x.to_bits(), a.runner.y.to_bits(), a.runner.cruise.to_bits()), (b.runner.x.to_bits(), b.runner.y.to_bits(), b.runner.cruise.to_bits()));
        assert_eq!(a.anim.shown.hands, b.anim.shown.hands);
        let mut total = [0u32; MOVES];
        for seed in 0..seeds(12, 3) {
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

    /// Small, deterministic courses exercise decisions, rather than assigning a technique to
    /// the runner and mistaking a pose-sheet entry for a move that actually happens.
    fn movement_fixture(case: usize) -> (World, f32) {
        let (gap, rise) = match case {
            0 => (18.0, 0.0),
            1 => (68.0, 0.0),
            2 => (82.0, 0.0),
            3 => (82.0, -26.0),
            4 => (40.0, 16.0),
            9 => (0.0, -18.0),
            10 => (0.0, -34.0),
            _ => (0.0, 0.0),
        };
        let obstacles = match case {
            5 => vec![Obstacle { kind: Kind::Crate, x: 40.0, w: 18.0, lo: 0.0, hi: 10.0 }],
            6 => vec![Obstacle { kind: Kind::Wall, x: 40.0, w: 18.0, lo: 0.0, hi: 24.0 }],
            7 | 11 => vec![Obstacle { kind: Kind::Wall, x: 40.0, w: 30.0, lo: 0.0, hi: 26.0 }],
            8 => vec![Obstacle { kind: Kind::Pipe, x: 40.0, w: 38.0, lo: 14.0, hi: 22.0 }],
            _ => Vec::new(),
        };
        let mut world = World::new(0);
        world.chunks.push_back(Chunk {
            end: 1600.0,
            roofs: vec![
                Roof { id: 1, x0: -100.0, x1: 100.0, top: 60.0, style: 0, obstacles },
                Roof { id: 2, x0: 100.0 + gap, x1: 1600.0, top: 60.0 + rise, style: 0, obstacles: Vec::new() },
            ],
        });
        (world, if case == 11 { 39.0 } else { 0.0 })
    }

    fn check_bones(pose: &Pose) {
        let sk = skeleton(pose);
        let distance = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
        assert!((distance(sk.hip, sk.neck) - TORSO).abs() < 0.001);
        for i in 0..2 {
            for (a, b, length) in [
                (sk.hip, sk.knee[i], LEG), (sk.knee[i], sk.foot[i], LEG),
                (sk.neck, sk.elbow[i], ARM), (sk.elbow[i], sk.hand[i], ARM),
            ] {
                let d = distance(a, b);
                assert!(d.is_finite() && (d - length).abs() < 0.001, "bone length {d} in {pose:?}");
            }
        }
    }

    #[test]
    fn repertoire_has_distinct_silhouettes_and_constrained_limbs() {
        for (i, spec) in REPERTOIRE.iter().enumerate() {
            assert_eq!(spec.technique as usize, i, "{}", spec.name);
            check_bones(&spec.action);
            check_bones(&spec.recovery);
            for j in 0..=40 {
                check_bones(&Pose::mix(&spec.action, &spec.recovery, j as f32 / 40.0));
            }
            let a = skeleton(&spec.action);
            for other in &REPERTOIRE[..i] {
                let b = skeleton(&other.action);
                let distance = [a.hip, a.neck, a.foot[0], a.foot[1], a.hand[0], a.hand[1]].iter()
                    .zip([b.hip, b.neck, b.foot[0], b.foot[1], b.hand[0], b.hand[1]])
                    .map(|(p, q)| (p[0] - q[0]).hypot(p[1] - q[1])).fold(0.0, f32::max);
                assert!(distance > 0.5, "{} duplicates {}", spec.name, other.name);
            }
            if spec.family == Family::Slide {
                let top = a.head[1] * FIG + 1.1 + 2.35;
                assert!(top <= SLIDE_H + 5.5, "{} head height {top}", spec.name);
            }
        }
    }

    #[test]
    fn planning_and_execution_share_every_flight_impulse() {
        let mut checked = [false; 6];
        let (mut kicked, mut doubled) = (false, false);
        for case in 0..8 {
            let (w, _) = movement_fixture(case);
            for (i, jump) in [HOP, VAULT, JUMP, LONG, KICK, DOUBLE].iter().enumerate() {
                for x in [8.0, 22.0, 28.0, 68.0, 82.0, 92.0] {
                    if w.ground(x) != 60.0 {
                        continue;
                    }
                    let mut r = Runner::new(7);
                    r.x = x;
                    r.prev = [x, r.y];
                    r.vx = jump.vx;
                    r.vy = jump.vy;
                    r.style = jump.style;
                    r.aer = Aerial::new(jump.style, r.y);
                    r.select_technique(r.air_family(), case as i32);
                    r.set(Act::Air);
                    let mut reference = Body { x, y: r.y, vx: r.vx, vy: r.vy };
                    let mut aerial = r.aer;
                    let predicted = Runner::flight_time(&w, reference, jump.style);
                    for step in 1..=240 {
                        let event = aerial_step(&w, &mut reference, SUBSTEP, BODY_H, &mut aerial);
                        r.step(&w, SUBSTEP);
                        kicked |= aerial.mode == Mode::KickRise;
                        doubled |= aerial.mode == Mode::DoubleDone;
                        // Catching/loss transfers control to a non-flight state and may zero
                        // velocity or invoke the rescue. Only compare actual flight endpoints.
                        if matches!(event, Flight::Grab(..) | Flight::Lost) {
                            break;
                        }
                        assert_eq!((r.x.to_bits(), r.y.to_bits(), r.vx.to_bits(), r.vy.to_bits()),
                            (reference.x.to_bits(), reference.y.to_bits(), reference.vx.to_bits(), reference.vy.to_bits()),
                            "case {case}, {:?}, step {step}", jump.style);
                        if matches!(event, Flight::Landed(_)) {
                            assert!((predicted - step as f32 * SUBSTEP).abs() < SUBSTEP * 0.5);
                            checked[i] = true;
                            break;
                        }
                        if !matches!(event, Flight::Flying) {
                            break;
                        }
                    }
                }
            }
        }
        assert!(checked.into_iter().all(|hit| hit), "not every flight was compared");
        assert!(kicked && doubled, "both mid-air impulses must really fire");
    }

    #[test]
    fn palms_really_meet_a_caught_ledge() {
        let (w, start) = movement_fixture(11);
        let mut r = Runner::new(3);
        r.x = start;
        r.prev = [start, r.y];
        let mut contacts = 0;
        for _ in 0..120 {
            r.step(&w, SUBSTEP);
            if r.act == Act::Hang && r.t > 0.03 {
                let sk = skeleton(&r.pose(0.0));
                let [x, y] = r.shown();
                for (i, hand) in sk.hand.iter().enumerate() {
                    assert!((x + hand[0] * FIG - r.face - i as f32 * 1.2).abs() < 0.05);
                    assert!((y + hand[1] * FIG - r.ledge).abs() < 0.05);
                    contacts += 1;
                }
            }
        }
        assert!(contacts >= 8, "ledge grab never established contact");
        assert_eq!(r.rescues, 0);
    }

    #[test]
    fn wall_soles_and_landing_palms_use_world_contacts() {
        let (mut soles, mut palms) = (0, 0);
        for seed in 0..32 {
            for case in [0, 6] {
                let (w, _) = movement_fixture(case);
                let mut r = Runner::new(seed);
                for _ in 0..400 {
                    r.step(&w, SUBSTEP);
                    let sk = skeleton(&r.pose(0.0));
                    let [x, y] = r.shown();
                    if r.act == Act::WallRun && r.t > r.wall.t0 + 0.03 && r.t < r.wall.t0 + r.wall.t1 - 0.03 {
                        for foot in sk.foot {
                            assert!((x + foot[0] * FIG - r.face).abs() < 0.05, "sole missed the wall");
                            soles += 1;
                        }
                    }
                    if r.act == Act::Land && r.technique == Technique::HandLanding && r.t <= 0.026 {
                        let error = (x + sk.hand[0][0] * FIG - r.palm[0]).hypot(y + sk.hand[0][1] * FIG - r.palm[1]);
                        if error < 0.05 {
                            palms += 1;
                        }
                    }
                }
                assert_eq!(r.rescues, 0);
            }
            if soles > 10 && palms > 2 {
                break;
            }
        }
        assert!(soles > 10 && palms > 2, "wall sole contacts {soles}, landing palm contacts {palms}");
    }

    #[derive(Clone, Copy)]
    struct TechniqueFrame {
        pose: Pose,
        position: [f32; 2],
        scarf: [[f32; 2]; SCARF],
        tail: [[f32; 2]; TAIL_N],
    }

    struct TechniqueFilm {
        frames: Vec<TechniqueFrame>,
        roofs: Vec<Roof>,
    }

    /// These are recordings of actual decisions and the scene's final blended pose, with
    /// pre-roll and recovery. No directly assigned poses count towards repertoire coverage.
    #[test]
    fn every_technique_executes_and_has_a_film_strip() {
        const COLS: usize = 14;
        const INTERVAL: usize = 12;
        let mut films: Vec<Option<TechniqueFilm>> = (0..TECHNIQUES).map(|_| None).collect();
        let mut total = [0u32; TECHNIQUES];
        'seeds: for seed in 0..96 {
            for case in 0..12 {
                let (w, start) = movement_fixture(case);
                let mut s = Parkour::with_seed(480, 270, seed);
                s.world = w;
                // Discard the constructor's six-second warm-up. Otherwise the counters and
                // pose would "cover" moves from an unrelated generated course.
                s.runner = Runner::new(seed);
                s.runner.x = start;
                s.runner.prev = [start, s.runner.y];
                s.anim.key = u8::MAX;
                s.anim.from = STAND;
                s.anim.shown = STAND;
                s.anim.blend = 1.0;
                s.anim.clock = 0.0;
                s.anim.scarf = [[0.0; 2]; SCARF];
                s.anim.tail = [[0.0; 2]; TAIL_N];
                let mut frames = Vec::new();
                let mut starts = Vec::new();
                let mut before = [0u32; TECHNIQUES];
                for _ in 0..900 {
                    s.update(SUBSTEP / TIME_SCALE);
                    for i in 0..TECHNIQUES {
                        if s.runner.performed[i] > before[i] && films[i].is_none() {
                            starts.push((i, frames.len()));
                        }
                    }
                    before = s.runner.performed;
                    check_bones(&s.anim.shown);
                    frames.push(TechniqueFrame { pose: s.anim.shown, position: s.runner.shown(), scarf: s.anim.scarf, tail: s.anim.tail });
                    if s.runner.x > 400.0 {
                        break;
                    }
                }
                assert_eq!(s.runner.rescues, 0, "fixture {case}, seed {seed}");
                assert!(s.runner.x > 250.0, "fixture {case}, seed {seed} got stuck");
                for (sum, count) in total.iter_mut().zip(s.runner.performed) {
                    *sum += count;
                }
                for (i, start) in starts {
                    if films[i].is_some() {
                        continue;
                    }
                    let pre = start.saturating_sub(INTERVAL);
                    let snapshots = (0..COLS).map(|c| frames[(pre + c * INTERVAL).min(frames.len() - 1)]).collect();
                    films[i] = Some(TechniqueFilm {
                        frames: snapshots,
                        roofs: s.world.chunks.iter().flat_map(|c| c.roofs.iter().cloned()).collect(),
                    });
                }
                if films.iter().all(Option::is_some) {
                    break 'seeds;
                }
            }
        }
        let missing: Vec<_> = REPERTOIRE.iter().filter(|s| total[s.technique as usize] == 0).map(|s| s.name).collect();
        assert!(missing.is_empty(), "never executed: {missing:?}; counters {total:?}");
        let Ok(dir) = std::env::var("WM_PARKOUR_PNG") else { return };
        let dir = std::path::Path::new(&dir);
        std::fs::create_dir_all(dir).unwrap();
        const CELL: usize = 72;
        let mut sheet = Canvas::new(CELL * COLS, CELL * TECHNIQUES);
        for (row, (spec, film)) in REPERTOIRE.iter().zip(films).enumerate() {
            let film = film.unwrap();
            let mut strip = Canvas::new(CELL * COLS, CELL);
            strip.rect(0, 0, strip.w as i32, strip.h as i32, [195, 199, 215]);
            for (col, frame) in film.frames.iter().enumerate() {
                let mut cell = Canvas::new(CELL, CELL);
                cell.rect(0, 0, CELL as i32, CELL as i32, [195, 199, 215]);
                let origin = [26.0, 48.0];
                let [rx, ry] = frame.position;
                for roof in &film.roofs {
                    let left = (origin[0] + roof.x0 - rx).floor() as i32;
                    let right = (origin[0] + roof.x1 - rx).ceil() as i32;
                    let top = (origin[1] - roof.top + ry).round() as i32;
                    cell.rect(left, top, right - left, CELL as i32 - top, [90, 94, 115]);
                    for obstacle in &roof.obstacles {
                        let x = (origin[0] + obstacle.x - rx).round() as i32;
                        let y = (origin[1] - roof.top - obstacle.hi + ry).round() as i32;
                        cell.rect(x, y, obstacle.w.ceil() as i32, (obstacle.hi - obstacle.lo).ceil() as i32, [122, 114, 132]);
                    }
                }
                let sk = skeleton(&frame.pose);
                let at = |p: [f32; 2]| [origin[0] + p[0] - rx, origin[1] - p[1] + ry];
                let scarf = frame.scarf.map(at);
                let tail = frame.tail.map(at);
                draw_figure(&mut cell, &sk, origin, &DUSK.look, &scarf, &tail);
                for y in 0..CELL {
                    let target = (y * strip.w + col * CELL) * 4;
                    strip.px[target..target + CELL * 4].copy_from_slice(&cell.px[y * CELL * 4..(y + 1) * CELL * 4]);
                }
            }
            png(&dir.join(format!("technique_{row:02}_{}.png", spec.name)), strip.w, strip.h, &strip.px, 2);
            let start = row * CELL * sheet.w * 4;
            sheet.px[start..start + strip.px.len()].copy_from_slice(&strip.px);
        }
        png(&dir.join("techniques_contact_sheet.png"), sheet.w, sheet.h, &sheet.px, 2);
        let legend: String = REPERTOIRE.iter().enumerate().map(|(i, s)| format!("{i:02} {}\n", s.name)).collect();
        std::fs::write(dir.join("techniques-rows.txt"), legend).unwrap();
    }

    #[test]
    fn all_generated_obstacle_envelopes_have_executable_plans() {
        for &(kind, w0, w1, lo, h0, h1) in &OBSTACLES {
            for width in [w0, w1] {
                for height in [h0, h1] {
                    for seed in 0..12 {
                        let obstacle = Obstacle { kind, x: 100.0, w: width, lo, hi: height };
                        let mut w = World::new(seed);
                        w.chunks.push_back(Chunk { end: 1000.0, roofs: vec![
                            Roof { id: 1, x0: -100.0, x1: 1000.0, top: 60.0, style: 0, obstacles: vec![obstacle] },
                        ] });
                        let mut r = Runner::new(seed);
                        let mut planned = false;
                        for _ in 0..900 {
                            let before = r.act;
                            let hazard = r.scan(&w);
                            r.step(&w, SUBSTEP);
                            if r.act != before {
                                match r.act {
                                    Act::Air if r.style != Style::Fall => {
                                        let hazard = hazard.expect("a planned launch must have a hazard");
                                        let body = Body { x: r.x, y: r.y, vx: r.vx, vy: r.vy };
                                        assert!(Runner::works(&w, &hazard, body, r.style) != FAIL,
                                            "{kind:?} width {width}, height {height}, seed {seed}: invalid plan");
                                        planned = true;
                                    }
                                    Act::Slide => {
                                        assert!(kind.overhead());
                                        planned = true;
                                    }
                                    Act::WallRun => {
                                        assert!(kind.wall());
                                        planned = true;
                                    }
                                    _ => {}
                                }
                            }
                            if matches!(r.act, Act::Run | Act::Land | Act::Roll | Act::Slide) {
                                assert!(r.y >= w.ground(r.x) - 0.01, "{kind:?}: below the supporting surface");
                            }
                            if kind.overhead() && r.x >= obstacle.x && r.x < obstacle.x + obstacle.w {
                                assert_eq!(r.act, Act::Slide, "{kind:?}: no low-clearance action");
                                assert!(r.y + SLIDE_H < 60.0 + lo);
                            }
                            if r.x > obstacle.x + obstacle.w + RUNOUT && r.act != Act::Air {
                                break;
                            }
                        }
                        assert!(planned && r.x > 100.0 + width + RUNOUT, "{kind:?} seed {seed}: no completed clearance");
                        assert_eq!(r.rescues, 0, "{kind:?} seed {seed}: rescue used");
                    }
                }
            }
        }
    }

    #[test]
    fn roof_profiles_share_their_collision_surface_and_safe_endpoints() {
        for shape in 0..5 {
            let r = Roof { id: 1, x0: 0.0, x1: 300.0, top: 60.0, style: shape * 3, obstacles: Vec::new() };
            let mut w = World::new(1);
            w.chunks.push_back(Chunk { end: 300.0, roofs: vec![r.clone()] });
            for x in [0.0, LEAD, r.x1 - TAIL, r.x1 - 0.01] {
                assert_eq!(r.surface(x), r.top, "shape {shape}: lost flat runway");
            }
            for i in 1..1200 {
                let x = i as f32 * 0.25;
                let y = r.surface(x);
                assert_eq!(w.ground(x), y);
                assert!(y >= r.top && y <= r.top + 5.0);
                assert!((y - r.surface(x - 0.25)).abs() <= 1.01, "shape {shape}: unsafe riser");
            }
            let mut runner = Runner::new(1);
            for _ in 0..600 {
                runner.step(&w, SUBSTEP);
                if runner.x > 275.0 {
                    break;
                }
            }
            assert!(runner.x > 275.0, "shape {shape}: no progress");
            assert_eq!(runner.rescues, 0, "shape {shape}: rescue");
        }
    }

    #[test]
    fn long_runs_cover_all_speeds_frame_rates_and_stay_on_screen() {
        for seed in [2, 19, 73, 211] {
            for speed in 0..3 {
                for fps in [30, 60, 144, 240] {
                    let mut s = Parkour::with_seed(1920, 1080, seed);
                    s.set_options(&Settings { parkour_speed: speed, ..Settings::default() });
                    let (mut last, mut mark) = (s.runner.x, 0);
                    for frame in 0..fps * 90 {
                        s.update(1.0 / fps as f32);
                        let r = &s.runner;
                        assert_eq!(r.rescues, 0, "seed {seed}, speed {speed}, fps {fps}");
                        assert!(r.x.is_finite() && r.y.is_finite() && r.y >= 0.0);
                        if matches!(r.act, Act::Run | Act::Land | Act::Roll | Act::Slide) {
                            assert!(r.y >= s.world.ground(r.x) - 0.01);
                        }
                        let v = s.view();
                        let [x, y] = r.shown();
                        let sk = skeleton(&s.anim.shown);
                        for p in [sk.head, sk.hip, sk.hand[0], sk.hand[1], sk.foot[0], sk.foot[1]] {
                            let sx = v.sx(x + p[0] * FIG);
                            let sy = v.sy(y + p[1] * FIG);
                            assert!(sx >= 2.0 && sx < v.w - 2.0 && sy >= 2.0 && sy < v.h - 2.0,
                                "off screen: seed {seed}, speed {speed}, fps {fps}, ({sx}, {sy})");
                        }
                        if frame - mark >= fps * 3 {
                            assert!(r.x - last > 80.0, "stalled: seed {seed}, speed {speed}, fps {fps}");
                            (last, mark) = (r.x, frame);
                        }
                        assert!(s.world.chunk_count() <= 12);
                    }
                }
            }
        }
    }

    #[test]
    fn critical_camera_is_partition_independent_and_has_no_overshoot() {
        let mut reference: Option<(f32, f32)> = None;
        for fps in [30, 60, 144, 240] {
            let (mut x, mut v) = (0.0, 0.0);
            let dt = 1.0 / fps as f32;
            for _ in 0..fps * 4 {
                let before = x;
                follow(&mut x, &mut v, 80.0, 80.0, 5.0, dt);
                assert!(x >= before && x <= 80.001);
                assert!(v >= -0.001);
            }
            let mut moving = 0.0;
            let mut velocity = 70.0;
            for i in 0..fps * 4 {
                follow(&mut moving, &mut velocity, i as f32 * dt * 70.0, (i + 1) as f32 * dt * 70.0, 5.0, dt);
            }
            if let Some((rx, rv)) = reference {
                assert!((moving - rx).abs() < 0.02 && (velocity - rv).abs() < 0.02);
            } else {
                reference = Some((moving, velocity));
            }
        }
    }

    #[test]
    fn physics_replays_across_display_frame_rates() {
        for seed in [3, 41, 101] {
            for speed in [0.6, 1.0, 1.4] {
                let mut reference: Option<(f32, f32, [u32; TECHNIQUES])> = None;
                for fps in [30, 60, 144, 240] {
                    let mut w = World::new(seed);
                    let mut r = Runner::new(seed);
                    for _ in 0..fps * 60 {
                        w.advance(r.x, 700.0, 700.0);
                        r.step(&w, TIME_SCALE * speed / fps as f32);
                    }
                    assert_eq!(r.rescues, 0);
                    if let Some((x, y, counts)) = reference {
                        // A float accumulator may retain one final 120 Hz step. That is not
                        // a different plan: allow one step of travel, and at most one event.
                        assert!((r.x - x).abs() < 2.0 && (r.y - y).abs() < 2.0,
                            "seed {seed}, speed {speed}, fps {fps}: different flight history");
                        let events: u32 = r.performed.iter().zip(counts).map(|(a, b)| a.abs_diff(b)).sum();
                        assert!(events <= 1, "seed {seed}, speed {speed}, fps {fps}: different moves");
                    } else {
                        reference = Some((r.x, r.y, r.performed));
                    }
                }
            }
        }
    }

    #[test]
    fn landscape_review_frames() {
        let Ok(dir) = std::env::var("WM_PARKOUR_PNG") else { return };
        let dir = std::path::Path::new(&dir);
        std::fs::create_dir_all(dir).unwrap();
        for (i, seed) in [5, 37, 89].into_iter().enumerate() {
            let mut s = Parkour::with_seed(1280, 720, seed);
            s.locked_theme = Some(i);
            for _ in 0..(600 + i * 120) {
                s.update(1.0 / 60.0);
            }
            s.draw();
            png(&dir.join(format!("landscape-{i}.png")), s.canvas.w, s.canvas.h, &s.canvas.px, 3);
        }
    }

}
