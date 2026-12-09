//! Event-driven windmill simulation.
//!
//! The line is stored as a pivot index plus a continuous *oriented* angle. Instead of testing
//! for collisions every frame, the simulation computes exactly how far the line can rotate about
//! the current pivot before it meets the next point, so pivot changes are exact at any speed and
//! frame rate, and the hit time inside a frame is known (for sample-accurate sound scheduling).

use std::collections::VecDeque;
use std::f64::consts::{PI, TAU};

use crate::audio::NOTE_COUNT;
use crate::geom::Vec2;
use crate::rng::Rng;

pub const MIN_POINTS: usize = 2;
/// Point generation rejects nearly collinear triples, which is O(n^3); keep `n` reasonable.
pub const MAX_POINTS: usize = 500;

/// Safety valve for absurd speeds: at most this many pivot changes per `step`.
const MAX_HITS_PER_STEP: usize = 4096;
/// Longer frames (tab in background, debugger pause, ...) are clamped to this.
const MAX_DT: f64 = 0.25;
/// Upper bound for stored trail wedges.
const MAX_TRAIL: usize = 8192;
/// Upper bound for stored chords and ripples each.
const MAX_EFFECTS: usize = 2048;
/// A point whose remaining rotation angle is below this counts as "already on the line".
const ANGLE_EPS: f64 = 1e-12;

/// How the initial line is chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartMode {
    /// The construction from the proof: a generic direction through the median point, so the
    /// line splits the other points as evenly as possible. Every point becomes a pivot in every
    /// half-turn.
    Balanced,
    /// Random pivot and direction. May or may not visit every point.
    Random,
    /// A supporting line of the convex hull (all other points on one side). Only hull vertices
    /// are ever visited: the counterexample to "any start works".
    HullEdge,
}

impl StartMode {
    pub fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::Random,
            2 => Self::HullEdge,
            _ => Self::Balanced,
        }
    }
}

/// Rotation direction as seen on screen (y axis pointing down).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rotation {
    Clockwise,
    CounterClockwise,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub num_points: usize,
    pub seed: u64,
    pub start_mode: StartMode,
    /// Angular speed in radians per second.
    pub speed: f64,
    pub rotation: Rotation,
    /// Border kept free of points, as a fraction of `min(width, height)`.
    pub margin: f64,
    /// Time constant (seconds) of the flash a point gets when it becomes the pivot.
    pub flash_decay: f64,
    /// How long swept wedges stay in the trail (seconds). 0 disables the trail.
    pub trail_seconds: f64,
    /// Rate limit for audible hit events (token bucket). 0 mutes all events.
    pub max_sounds_per_sec: f64,
    /// How long the segment between consecutive pivots is kept (seconds). 0 = off.
    pub chord_seconds: f64,
    /// How long the ring emitted at each pivot change lives (seconds). 0 = off.
    pub ripple_seconds: f64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            num_points: 24,
            seed: 1,
            start_mode: StartMode::Balanced,
            speed: 30f64.to_radians(),
            rotation: Rotation::Clockwise,
            margin: 0.08,
            flash_decay: 0.35,
            trail_seconds: 1.5,
            max_sounds_per_sec: 8.0,
            chord_seconds: 0.0,
            ripple_seconds: 0.0,
        }
    }
}

/// Segment from the previous to the new pivot, recorded at a pivot change.
#[derive(Clone, Copy, Debug)]
pub struct Chord {
    pub from: Vec2,
    pub to: Vec2,
    pub birth: f64,
}

/// Expanding ring emitted where the line met a point.
#[derive(Clone, Copy, Debug)]
pub struct Ripple {
    pub pos: Vec2,
    pub birth: f64,
    pub note: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct Point {
    pub pos: Vec2,
    /// How often this point has been the pivot (the starting pivot counts once).
    pub visits: u64,
    /// 1.0 right after becoming the pivot, decays exponentially.
    pub flash: f64,
    /// Note index (`0..NOTE_COUNT`) for the hit sound; higher on screen = higher pitch.
    pub note: u32,
}

/// Emitted when the line meets a point and the pivot changes.
#[derive(Clone, Copy, Debug)]
pub struct HitEvent {
    /// The new pivot.
    pub point: usize,
    /// The previous pivot.
    pub from: usize,
    /// Seconds after the start of the `step` in which the hit happened (`0..=dt`).
    pub time: f64,
    pub note: u32,
    /// Stereo position `-1..=1` derived from x.
    pub pan: f64,
    /// False if the sound rate limiter dropped this event.
    pub audible: bool,
}

/// A wedge swept by the line while rotating about `pivot` (both rays of the line).
#[derive(Clone, Copy, Debug)]
pub struct Sweep {
    pub pivot: Vec2,
    pub start_angle: f64,
    /// Signed rotation; the line goes from `start_angle` to `start_angle + delta`.
    pub delta: f64,
    /// Simulation time at which this wedge was swept (end of the segment).
    pub birth: f64,
}

/// Which side of the oriented line a point is on (as seen on screen, looking along the line).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    OnLine,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SideCounts {
    pub left: usize,
    pub right: usize,
    /// Points other than the pivot lying exactly on the line (only right at a pivot change).
    pub on_line: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddPointError {
    OutOfBounds,
    TooClose,
    Collinear,
    Full,
}

pub struct Windmill {
    cfg: Config,
    width: f64,
    height: f64,
    points: Vec<Point>,
    pivot: usize,
    prev_pivot: Option<usize>,
    /// Oriented direction of the line, continuous (not wrapped).
    angle: f64,
    /// Cached next hit: (point index, absolute angle at which it is hit).
    next: Option<(usize, f64)>,
    /// Total absolute rotation since the last reset (radians).
    rotated: f64,
    events: Vec<HitEvent>,
    trail: VecDeque<Sweep>,
    chords: VecDeque<Chord>,
    ripples: VecDeque<Ripple>,
    time: f64,
    total_hits: u64,
    sound_tokens: f64,
}

impl Windmill {
    pub fn new(cfg: Config, width: f64, height: f64) -> Self {
        let mut w = Self {
            cfg,
            width: sanitize_dim(width, 1.0),
            height: sanitize_dim(height, 1.0),
            points: Vec::new(),
            pivot: 0,
            prev_pivot: None,
            angle: 0.0,
            next: None,
            rotated: 0.0,
            events: Vec::new(),
            trail: VecDeque::new(),
            chords: VecDeque::new(),
            ripples: VecDeque::new(),
            time: 0.0,
            total_hits: 0,
            sound_tokens: 1.0,
        };
        w.regenerate();
        w
    }

    /// New point set and start line from the current config (seed, count, start mode).
    pub fn regenerate(&mut self) {
        let mut rng = Rng::new(self.cfg.seed);
        let n = self.cfg.num_points.clamp(MIN_POINTS, MAX_POINTS);
        self.cfg.num_points = n;
        let positions = generate_points(n, self.width, self.height, self.cfg.margin, &mut rng);
        self.points = positions
            .into_iter()
            .map(|pos| Point { pos, visits: 0, flash: 0.0, note: 0 })
            .collect();
        for i in 0..self.points.len() {
            self.points[i].note = self.note_for(self.points[i].pos);
        }
        let (pivot, angle) = choose_start(&self.points, self.cfg.start_mode, &mut rng);
        self.pivot = pivot;
        self.angle = angle;
        self.prev_pivot = None;
        self.next = None;
        self.rotated = 0.0;
        self.events.clear();
        self.trail.clear();
        self.chords.clear();
        self.ripples.clear();
        self.time = 0.0;
        self.total_hits = 0;
        self.points[pivot].visits = 1;
        self.points[pivot].flash = 1.0;
    }

    pub fn reset(&mut self, num_points: usize, seed: u64, start_mode: StartMode) {
        self.cfg.num_points = num_points;
        self.cfg.seed = seed;
        self.cfg.start_mode = start_mode;
        self.regenerate();
    }

    // ----- live settings -------------------------------------------------------------------

    pub fn config(&self) -> &Config {
        &self.cfg
    }

    pub fn set_speed(&mut self, radians_per_sec: f64) {
        self.cfg.speed = if radians_per_sec.is_finite() { radians_per_sec.max(0.0) } else { 0.0 };
    }

    pub fn set_rotation(&mut self, rotation: Rotation) {
        if rotation != self.cfg.rotation {
            self.cfg.rotation = rotation;
            self.next = None;
        }
    }

    pub fn set_trail_seconds(&mut self, seconds: f64) {
        self.cfg.trail_seconds = seconds.max(0.0);
        self.prune_trail();
    }

    pub fn set_max_sounds_per_sec(&mut self, rate: f64) {
        self.cfg.max_sounds_per_sec = rate.max(0.0);
        if self.cfg.max_sounds_per_sec == 0.0 {
            self.sound_tokens = 0.0;
        }
    }

    pub fn set_chord_seconds(&mut self, seconds: f64) {
        self.cfg.chord_seconds = seconds.max(0.0);
        self.prune_effects();
    }

    pub fn set_ripple_seconds(&mut self, seconds: f64) {
        self.cfg.ripple_seconds = seconds.max(0.0);
        self.prune_effects();
    }

    /// Take over the effect lifetimes a style needs (chords, ripples).
    pub fn apply_style(&mut self, style: &crate::style::Style) {
        let chords = if style.chords.a > 0.0 { style.chord_seconds as f64 } else { 0.0 };
        let ripples = if style.ripples.a > 0.0 { style.ripple_seconds as f64 } else { 0.0 };
        self.set_chord_seconds(chords);
        self.set_ripple_seconds(ripples);
    }

    /// Change the world size. Points are scaled with it. Scaling is an affine map, so which side
    /// of the line each point is on (and therefore the proof's invariant) is preserved.
    pub fn resize(&mut self, width: f64, height: f64) {
        // Non-finite sizes are ignored (the old size stays), tiny ones are clamped to 1.
        let (w, h) = (sanitize_dim(width, self.width), sanitize_dim(height, self.height));
        if (w - self.width).abs() < 1e-9 && (h - self.height).abs() < 1e-9 {
            return;
        }
        let (sx, sy) = (w / self.width, h / self.height);
        let scale = |v: Vec2| Vec2::new(v.x * sx, v.y * sy);
        for p in &mut self.points {
            p.pos = scale(p.pos);
        }
        for c in &mut self.chords {
            c.from = scale(c.from);
            c.to = scale(c.to);
        }
        for r in &mut self.ripples {
            r.pos = scale(r.pos);
        }
        let mapped = Vec2::new(self.angle.cos() * sx, self.angle.sin() * sy).angle();
        self.angle += wrap_pi(mapped - self.angle);
        self.width = w;
        self.height = h;
        self.next = None;
        self.trail.clear();
    }

    /// Insert a point (e.g. from a mouse click). Rejects points that would break the
    /// "no three collinear" assumption.
    pub fn add_point(&mut self, pos: Vec2) -> Result<usize, AddPointError> {
        if self.points.len() >= MAX_POINTS {
            return Err(AddPointError::Full);
        }
        if !(pos.x >= 0.0 && pos.y >= 0.0 && pos.x <= self.width && pos.y <= self.height) {
            return Err(AddPointError::OutOfBounds);
        }
        let min_dist = 0.01 * self.width.min(self.height);
        if self.points.iter().any(|p| (p.pos - pos).length() < min_dist) {
            return Err(AddPointError::TooClose);
        }
        let positions: Vec<Vec2> = self.points.iter().map(|p| p.pos).collect();
        // Much tighter than for generated points: only guard against (numerically) exact
        // collinearity, otherwise most clicks would be rejected once there are many points.
        let tol = 0.02 * collinear_tolerance(self.width, self.height);
        if too_collinear(&positions, pos, tol) {
            return Err(AddPointError::Collinear);
        }
        let note = self.note_for(pos);
        self.points.push(Point { pos, visits: 0, flash: 0.0, note });
        self.cfg.num_points = self.points.len();
        self.next = None;
        Ok(self.points.len() - 1)
    }

    // ----- stepping ------------------------------------------------------------------------

    /// Advance the animation by `dt` seconds. Returns the pivot changes that happened.
    /// Call with `dt = 0` while paused so the event list is cleared.
    pub fn step(&mut self, dt: f64) -> &[HitEvent] {
        let dt = if dt.is_finite() { dt.clamp(0.0, MAX_DT) } else { 0.0 };
        self.advance(dt, self.cfg.speed * dt);
        &self.events
    }

    /// Rotate exactly to the next pivot change (debug stepping). Does not advance time.
    pub fn step_to_next_hit(&mut self) -> &[HitEvent] {
        self.events.clear();
        if let Some((q, target)) = self.next_hit() {
            let pivot_pos = self.points[self.pivot].pos;
            self.push_sweep(pivot_pos, self.angle, target - self.angle, self.time);
            self.rotated += (target - self.angle).abs();
            self.angle = target;
            self.hit(q, 0.0, 0.0);
            if let Some(e) = self.events.last_mut() {
                e.audible = self.cfg.max_sounds_per_sec > 0.0;
            }
        }
        &self.events
    }

    fn advance(&mut self, dt: f64, budget: f64) {
        self.events.clear();

        let decay = (-dt / self.cfg.flash_decay.max(1e-3)).exp();
        for p in &mut self.points {
            p.flash *= decay;
        }

        let rate = self.cfg.max_sounds_per_sec;
        let cap = (rate * 0.25).max(1.0);
        self.sound_tokens = if rate > 0.0 { (self.sound_tokens + dt * rate).min(cap) } else { 0.0 };

        let total = budget.max(0.0);
        let mut left = total;
        let s = self.sign();
        let t_start = self.time;
        let time_at = |used: f64| if total > 0.0 { dt * used / total } else { 0.0 };

        while left > 0.0 && self.points.len() >= MIN_POINTS {
            let Some((q, target)) = self.next_hit() else { break };
            let remaining = (s * (target - self.angle)).max(0.0);
            let pivot_pos = self.points[self.pivot].pos;
            if left < remaining {
                let delta = s * left;
                self.push_sweep(pivot_pos, self.angle, delta, t_start + dt);
                self.angle += delta;
                self.rotated += left;
                break;
            }
            left -= remaining;
            let t = time_at(total - left).min(dt);
            self.push_sweep(pivot_pos, self.angle, target - self.angle, t_start + t);
            self.angle = target;
            self.rotated += remaining;
            self.hit(q, t, dt);
            if self.events.len() >= MAX_HITS_PER_STEP {
                break;
            }
        }

        self.time += dt;
        self.prune_trail();
        self.prune_effects();
    }

    fn hit(&mut self, q: usize, t: f64, dt: f64) {
        let birth = self.time + t;
        let (from_pos, to_pos) = (self.points[self.pivot].pos, self.points[q].pos);
        if self.cfg.chord_seconds > 0.0 {
            self.chords.push_back(Chord { from: from_pos, to: to_pos, birth });
            while self.chords.len() > MAX_EFFECTS {
                self.chords.pop_front();
            }
        }
        if self.cfg.ripple_seconds > 0.0 {
            self.ripples.push_back(Ripple { pos: to_pos, birth, note: self.points[q].note });
            while self.ripples.len() > MAX_EFFECTS {
                self.ripples.pop_front();
            }
        }

        let from = self.pivot;
        self.prev_pivot = Some(from);
        self.pivot = q;
        self.next = None;
        self.total_hits += 1;

        let audible = if self.sound_tokens >= 1.0 {
            self.sound_tokens -= 1.0;
            true
        } else {
            false
        };
        let flash = (-(dt - t).max(0.0) / self.cfg.flash_decay.max(1e-3)).exp();
        let width = self.width;
        let p = &mut self.points[q];
        p.visits += 1;
        p.flash = flash;
        let pan = (p.pos.x / width * 2.0 - 1.0).clamp(-1.0, 1.0);
        let note = p.note;
        self.events.push(HitEvent { point: q, from, time: t, note, pan, audible });
    }

    fn next_hit(&mut self) -> Option<(usize, f64)> {
        if self.next.is_none() {
            self.next = self.compute_next();
        }
        self.next
    }

    /// For every other point, the rotation needed until the line passes through it is
    /// `(phi - angle) mod PI` (the line is a full line, so both rays count). The smallest wins.
    fn compute_next(&self) -> Option<(usize, f64)> {
        if self.points.len() < MIN_POINTS {
            return None;
        }
        let p = self.points[self.pivot].pos;
        let s = self.sign();
        // The angle is never wrapped, so its rounding error grows with its magnitude; the
        // "already on the line" tolerance has to grow with it, or the previous pivot (which lies
        // on the line right after a hit) could be seen as a hit that is due again at once.
        let eps = ANGLE_EPS.max(self.angle.abs() * 16.0 * f64::EPSILON);
        let mut best: Option<(usize, f64)> = None;
        for (i, q) in self.points.iter().enumerate() {
            if i == self.pivot {
                continue;
            }
            // Rotation until the line passes through `q`. A point on the line right now (the
            // previous pivot after a hit, or a point added on the line) is met after a half turn.
            // Once the line has rotated on, the previous pivot is an ordinary point again.
            let d = (s * ((q.pos - p).angle() - self.angle)).rem_euclid(PI);
            let delta = if d < eps || d >= PI { PI } else { d };
            if best.map_or(true, |(_, b)| delta < b) {
                best = Some((i, delta));
            }
        }
        best.map(|(i, d)| (i, self.angle + s * d))
    }

    fn sign(&self) -> f64 {
        match self.cfg.rotation {
            Rotation::Clockwise => 1.0,
            Rotation::CounterClockwise => -1.0,
        }
    }

    fn push_sweep(&mut self, pivot: Vec2, start_angle: f64, delta: f64, birth: f64) {
        if self.cfg.trail_seconds <= 0.0 || delta == 0.0 {
            return;
        }
        self.trail.push_back(Sweep { pivot, start_angle, delta, birth });
        while self.trail.len() > MAX_TRAIL {
            self.trail.pop_front();
        }
    }

    fn prune_trail(&mut self) {
        let keep = self.cfg.trail_seconds;
        while let Some(front) = self.trail.front() {
            if self.time - front.birth > keep {
                self.trail.pop_front();
            } else {
                break;
            }
        }
    }

    fn prune_effects(&mut self) {
        let now = self.time;
        let keep = self.cfg.chord_seconds;
        while self.chords.front().is_some_and(|c| now - c.birth > keep) {
            self.chords.pop_front();
        }
        let keep = self.cfg.ripple_seconds;
        while self.ripples.front().is_some_and(|r| now - r.birth > keep) {
            self.ripples.pop_front();
        }
    }

    fn note_for(&self, pos: Vec2) -> u32 {
        let up = (1.0 - pos.y / self.height).clamp(0.0, 1.0);
        ((up * (NOTE_COUNT - 1) as f64).round() as u32).min(NOTE_COUNT - 1)
    }

    // ----- read access for renderers --------------------------------------------------------

    pub fn width(&self) -> f64 {
        self.width
    }

    pub fn height(&self) -> f64 {
        self.height
    }

    pub fn points(&self) -> &[Point] {
        &self.points
    }

    pub fn pivot(&self) -> usize {
        self.pivot
    }

    pub fn prev_pivot(&self) -> Option<usize> {
        self.prev_pivot
    }

    /// Oriented line direction (continuous, not wrapped).
    pub fn angle(&self) -> f64 {
        self.angle
    }

    pub fn direction(&self) -> Vec2 {
        Vec2::from_angle(self.angle)
    }

    /// Events of the most recent `step`/`step_to_next_hit` call.
    pub fn events(&self) -> &[HitEvent] {
        &self.events
    }

    /// Swept wedges, oldest first. Age of a wedge = `time() - sweep.birth`.
    pub fn trail(&self) -> &VecDeque<Sweep> {
        &self.trail
    }

    /// Pivot-to-pivot segments, oldest first. Age = `time() - chord.birth`.
    pub fn chords(&self) -> &VecDeque<Chord> {
        &self.chords
    }

    /// Rings emitted at pivot changes, oldest first. Age = `time() - ripple.birth`.
    pub fn ripples(&self) -> &VecDeque<Ripple> {
        &self.ripples
    }

    pub fn time(&self) -> f64 {
        self.time
    }

    pub fn total_hits(&self) -> u64 {
        self.total_hits
    }

    /// Completed half-turns (rotation by PI) since the start.
    pub fn half_turns(&self) -> u64 {
        (self.rotated / PI).floor() as u64
    }

    pub fn visited_count(&self) -> usize {
        self.points.iter().filter(|p| p.visits > 0).count()
    }

    pub fn side_of(&self, i: usize) -> Side {
        self.sides().nth(i).unwrap_or(Side::OnLine)
    }

    /// Side of every point, in point order (the pivot is `OnLine`). Computes the direction once.
    pub fn sides(&self) -> impl Iterator<Item = Side> + '_ {
        let pivot = self.pivot;
        let p = self.points[pivot].pos;
        let d = self.direction();
        let eps = 1e-9 * (self.width + self.height);
        self.points.iter().enumerate().map(move |(i, q)| {
            if i == pivot {
                return Side::OnLine;
            }
            let c = d.cross(q.pos - p);
            if c > eps {
                Side::Right
            } else if c < -eps {
                Side::Left
            } else {
                Side::OnLine
            }
        })
    }

    /// Points left/right of the oriented line. By the proof this never changes while running.
    pub fn side_counts(&self) -> SideCounts {
        let mut c = SideCounts::default();
        for (i, side) in self.sides().enumerate() {
            if i == self.pivot {
                continue;
            }
            match side {
                Side::Left => c.left += 1,
                Side::Right => c.right += 1,
                Side::OnLine => c.on_line += 1,
            }
        }
        c
    }

    /// The line clipped to the world rectangle `[0, width] x [0, height]`.
    pub fn line_endpoints(&self) -> (Vec2, Vec2) {
        let p = self.points[self.pivot].pos;
        let d = self.direction();
        let (mut t0, mut t1) = (f64::NEG_INFINITY, f64::INFINITY);
        for (pc, dc, max) in [(p.x, d.x, self.width), (p.y, d.y, self.height)] {
            if dc.abs() > 1e-12 {
                let a = (0.0 - pc) / dc;
                let b = (max - pc) / dc;
                t0 = t0.max(a.min(b));
                t1 = t1.min(a.max(b));
            }
        }
        if !t0.is_finite() || !t1.is_finite() {
            return (p, p);
        }
        (p + d * t0, p + d * t1)
    }
}

/// World size: finite and at least 1; anything non-finite falls back to `fallback`.
fn sanitize_dim(v: f64, fallback: f64) -> f64 {
    if v.is_finite() { v.max(1.0) } else { fallback }
}

/// Wrap an angle to `(-PI, PI]`.
fn wrap_pi(a: f64) -> f64 {
    let w = (a + PI).rem_euclid(TAU) - PI;
    if w <= -PI { w + TAU } else { w }
}

fn collinear_tolerance(width: f64, height: f64) -> f64 {
    1.5e-3 * width.min(height)
}

/// True if the triangle `c, a, b` is too thin (smallest height below `tol`) for any pair `a, b`.
fn too_collinear(points: &[Vec2], c: Vec2, tol: f64) -> bool {
    // Squared quantities only: this is the O(n^2)-per-candidate hot spot of point generation.
    let tol2 = tol * tol;
    for (i, &a) in points.iter().enumerate() {
        let ac = c - a;
        let lac2 = ac.dot(ac);
        for &b in &points[i + 1..] {
            let ab = b - a;
            let cb = c - b;
            let twice_area = ab.cross(ac);
            let longest2 = ab.dot(ab).max(lac2).max(cb.dot(cb));
            if twice_area * twice_area < tol2 * longest2 {
                return true;
            }
        }
    }
    false
}

/// Evenly spread random points (dart throwing) with no three nearly collinear.
fn generate_points(n: usize, width: f64, height: f64, margin: f64, rng: &mut Rng) -> Vec<Vec2> {
    let margin = if margin.is_finite() { margin.clamp(0.0, 0.45) } else { Config::default().margin };
    let m = margin * width.min(height);
    let (x0, x1, y0, y1) = (m, width - m, m, height - m);
    let area = (x1 - x0).max(1.0) * (y1 - y0).max(1.0);
    let mut min_dist = 0.55 * (area / n as f64).sqrt();
    let mut tol = collinear_tolerance(width, height);
    let mut pts: Vec<Vec2> = Vec::with_capacity(n);
    let mut fails = 0;
    while pts.len() < n {
        let c = Vec2::new(rng.range(x0, x1), rng.range(y0, y1));
        let ok = pts.iter().all(|p| (*p - c).length() >= min_dist) && !too_collinear(&pts, c, tol);
        if ok {
            pts.push(c);
            fails = 0;
        } else {
            fails += 1;
            if fails > 200 {
                min_dist *= 0.85;
                tol *= 0.85;
                fails = 0;
            }
        }
    }
    pts
}

/// Picks the starting pivot and oriented direction.
fn choose_start(points: &[Point], mode: StartMode, rng: &mut Rng) -> (usize, f64) {
    let n = points.len();
    if mode == StartMode::Random {
        return (rng.below(n), rng.range(0.0, TAU));
    }
    let rank = match mode {
        // Rank k from the right leaves k points on the right: (n-1)/2 is the proof's choice
        // ((n-1)/2 per side for odd n; n/2-1 right and n/2 left for even n).
        StartMode::Balanced => (n - 1) / 2,
        StartMode::HullEdge => 0,
        StartMode::Random => unreachable!(),
    };
    let mut choice = (0, 0.0);
    for _ in 0..64 {
        let angle = rng.range(0.0, TAU);
        let dir = Vec2::from_angle(angle);
        // cross(dir, pos) grows towards the right of the oriented line.
        let mut order: Vec<(f64, usize)> =
            points.iter().enumerate().map(|(i, p)| (dir.cross(p.pos), i)).collect();
        order.sort_by(|a, b| b.0.total_cmp(&a.0));
        choice = (order[rank].1, angle);
        // Generic direction: no two points at the same offset, so the line holds only the pivot.
        if order.windows(2).all(|w| w[0].0 - w[1].0 > 1e-6) {
            break;
        }
    }
    choice
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make(n: usize, seed: u64, mode: StartMode, rotation: Rotation) -> Windmill {
        let cfg = Config {
            num_points: n,
            seed,
            start_mode: mode,
            rotation,
            speed: 2.0,
            ..Config::default()
        };
        Windmill::new(cfg, 1280.0, 720.0)
    }

    #[test]
    fn balanced_start_keeps_side_counts_and_visits_every_point() {
        for n in [2, 3, 4, 5, 8, 13, 24, 51, 100] {
            for seed in 1..6 {
                for rot in [Rotation::Clockwise, Rotation::CounterClockwise] {
                    let mut w = make(n, seed, StartMode::Balanced, rot);
                    let start = w.side_counts();
                    assert_eq!(start.left + start.right, n - 1);
                    assert!(start.left.abs_diff(start.right) <= 1);
                    for _ in 0..3000 {
                        w.step(1.0 / 60.0);
                        let c = w.side_counts();
                        if c.on_line == 0 {
                            assert_eq!(c, start, "n={n} seed={seed}");
                        }
                    }
                    assert!(w.half_turns() >= 2);
                    assert_eq!(w.visited_count(), n, "n={n} seed={seed}");
                    let min = w.points().iter().map(|p| p.visits).min().unwrap();
                    assert!(min >= w.half_turns() / 2, "min visits {min}");
                }
            }
        }
    }

    #[test]
    fn hull_edge_start_keeps_one_side_empty() {
        let mut w = make(40, 7, StartMode::HullEdge, Rotation::Clockwise);
        assert_eq!(w.side_counts().right, 0);
        for _ in 0..3000 {
            w.step(1.0 / 60.0);
            let c = w.side_counts();
            if c.on_line == 0 {
                assert_eq!(c.right, 0);
            }
        }
        assert!(w.visited_count() < 40);
    }

    #[test]
    fn generated_points_have_no_three_collinear() {
        let w = make(120, 3, StartMode::Balanced, Rotation::Clockwise);
        let pts: Vec<Vec2> = w.points().iter().map(|p| p.pos).collect();
        let tol = collinear_tolerance(1280.0, 720.0) * 0.5;
        for i in 0..pts.len() {
            assert!(!too_collinear(&pts[..i], pts[i], tol * 0.01));
        }
    }

    #[test]
    fn resize_preserves_sides() {
        let mut w = make(31, 11, StartMode::Balanced, Rotation::Clockwise);
        w.step(0.3);
        let before = w.side_counts();
        w.resize(700.0, 1300.0);
        assert_eq!(w.side_counts(), before);
        for _ in 0..600 {
            w.step(1.0 / 60.0);
            let c = w.side_counts();
            if c.on_line == 0 {
                assert_eq!(c, before);
            }
        }
    }

    #[test]
    fn step_to_next_hit_emits_one_event() {
        let mut w = make(10, 5, StartMode::Balanced, Rotation::Clockwise);
        for _ in 0..50 {
            let pivot = w.pivot();
            let ev = w.step_to_next_hit().to_vec();
            assert_eq!(ev.len(), 1);
            assert_eq!(ev[0].from, pivot);
            assert_eq!(w.pivot(), ev[0].point);
        }
    }

    #[test]
    fn huge_speed_does_not_hang() {
        let mut w = make(200, 9, StartMode::Balanced, Rotation::Clockwise);
        w.set_speed(1e6);
        for _ in 0..5 {
            assert!(w.step(0.1).len() <= MAX_HITS_PER_STEP);
        }
    }

    #[test]
    fn chords_and_ripples_follow_hits_and_expire() {
        let mut w = make(12, 4, StartMode::Balanced, Rotation::Clockwise);
        w.set_chord_seconds(2.0);
        w.set_ripple_seconds(0.5);
        let from = w.points()[w.pivot()].pos;
        let ev = w.step_to_next_hit().to_vec();
        assert_eq!(ev.len(), 1);
        let chord = *w.chords().back().unwrap();
        assert_eq!(chord.from, from);
        assert_eq!(chord.to, w.points()[ev[0].point].pos);
        assert_eq!(w.ripples().back().unwrap().pos, chord.to);
        let mut hits = 0;
        for _ in 0..600 {
            hits += w.step(1.0 / 60.0).len();
            let now = w.time();
            assert!(w.chords().iter().all(|c| now - c.birth <= 2.0 + 1e-9));
            assert!(w.ripples().iter().all(|r| now - r.birth <= 0.5 + 1e-9));
        }
        assert!(hits > 0 && !w.chords().is_empty());
        w.set_chord_seconds(0.0);
        w.set_ripple_seconds(0.0);
        assert!(w.chords().is_empty() && w.ripples().is_empty());
    }

    #[test]
    fn sides_match_side_of() {
        let mut w = make(20, 2, StartMode::Balanced, Rotation::Clockwise);
        w.step(0.7);
        let all: Vec<Side> = w.sides().collect();
        for (i, s) in all.iter().enumerate() {
            assert_eq!(*s, w.side_of(i));
        }
    }

    fn pivot_sequence(w: &mut Windmill, dts: &[f64], count: usize) -> Vec<usize> {
        let mut seq = Vec::new();
        let mut i = 0;
        while seq.len() < count {
            for e in w.step(dts[i % dts.len()]) {
                seq.push(e.point);
            }
            i += 1;
        }
        seq.truncate(count);
        seq
    }

    #[test]
    fn side_counts_are_invariant_for_every_start_mode() {
        for mode in [StartMode::Balanced, StartMode::Random, StartMode::HullEdge] {
            for n in [2, 3, 4, 7, 16, 33] {
                for seed in 0..12 {
                    let mut w = make(n, seed, mode, Rotation::Clockwise);
                    let start = w.side_counts();
                    assert_eq!(start.on_line, 0, "{mode:?} n={n} seed={seed}");
                    for _ in 0..800 {
                        w.step(1.0 / 30.0);
                        let c = w.side_counts();
                        if c.on_line == 0 {
                            assert_eq!(c, start, "{mode:?} n={n} seed={seed}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn same_seed_is_deterministic_and_independent_of_frame_size() {
        for n in [2, 3, 9, 40] {
            let mut a = make(n, 21, StartMode::Balanced, Rotation::CounterClockwise);
            let mut b = make(n, 21, StartMode::Balanced, Rotation::CounterClockwise);
            let mut c = make(n, 21, StartMode::Balanced, Rotation::CounterClockwise);
            for (pa, pb) in a.points().iter().zip(b.points()) {
                assert_eq!(pa.pos, pb.pos);
            }
            let sa = pivot_sequence(&mut a, &[0.2], 60);
            let sb = pivot_sequence(&mut b, &[0.2], 60);
            let sc = pivot_sequence(&mut c, &[0.01, 0.003, 0.049, 0.1], 60);
            assert_eq!(sa, sb);
            assert_eq!(sa, sc, "n={n}: the pivot sequence must not depend on the frame size");
        }
    }

    #[test]
    fn event_times_stay_inside_the_step() {
        for n in [2, 5, 30] {
            let mut w = make(n, 3, StartMode::Balanced, Rotation::Clockwise);
            w.set_speed(40.0);
            for k in 0..200 {
                let dt = 0.001 + 0.0013 * k as f64;
                let events = w.step(dt).to_vec();
                let mut last = 0.0;
                for e in &events {
                    assert!(e.time >= last && e.time <= dt.min(MAX_DT), "n={n} dt={dt} t={}", e.time);
                    last = e.time;
                }
            }
        }
    }

    #[test]
    fn cached_next_hit_survives_cache_invalidation_mid_rotation() {
        // After a hit the previous pivot lies on the line. Once the line has rotated on, it is
        // met again after the *remaining* part of the half-turn, not after a fresh half-turn.
        for n in [2, 3, 5] {
            for rot in [Rotation::Clockwise, Rotation::CounterClockwise] {
                let mut w = make(n, 8, StartMode::Balanced, rot);
                w.step_to_next_hit();
                w.step(0.05);
                let cached = w.next_hit().unwrap();
                w.next = None;
                let fresh = w.next_hit().unwrap();
                assert_eq!(cached.0, fresh.0, "n={n}");
                assert!((cached.1 - fresh.1).abs() < 1e-9, "n={n} {cached:?} vs {fresh:?}");
            }
        }
    }

    #[test]
    fn invalidating_the_cache_does_not_change_the_motion() {
        for n in [2, 3, 6] {
            let mut a = make(n, 12, StartMode::Balanced, Rotation::Clockwise);
            let mut b = make(n, 12, StartMode::Balanced, Rotation::Clockwise);
            let mut sa = Vec::new();
            let mut sb = Vec::new();
            for _ in 0..400 {
                sa.extend(a.step(0.013).iter().map(|e| e.point));
                b.next = None; // what resize/add_point/set_rotation do
                sb.extend(b.step(0.013).iter().map(|e| e.point));
            }
            assert_eq!(sa, sb, "n={n}");
            assert!((a.angle() - b.angle()).abs() < 1e-9);
        }
    }

    #[test]
    fn long_runs_with_a_huge_accumulated_angle_stay_correct() {
        // The oriented angle is never wrapped; after days of running it is large and its
        // rounding error must not cause the previous pivot to be hit again at once.
        for n in [3, 8, 25] {
            let mut w = make(n, 5, StartMode::Balanced, Rotation::Clockwise);
            w.angle += TAU * 3.0e6;
            w.next = None;
            let start = w.side_counts();
            let mut hits = 0;
            for _ in 0..4000 {
                let events = w.step(1.0 / 60.0).to_vec();
                for e in &events {
                    assert_ne!(e.point, e.from);
                }
                hits += events.len();
                let c = w.side_counts();
                if c.on_line == 0 {
                    assert_eq!(c, start, "n={n}");
                }
            }
            // Two half-turns per 2*PI/speed seconds: roughly n hits per half turn.
            let turns = 4000.0 / 60.0 * 2.0 / PI;
            assert!(hits as f64 > 0.8 * turns * (n - 1) as f64, "n={n} hits={hits}");
            assert_eq!(w.visited_count(), n);
        }
    }

    #[test]
    fn non_finite_sizes_and_settings_are_ignored() {
        let w = Windmill::new(Config::default(), f64::NAN, f64::INFINITY);
        assert!(w.width().is_finite() && w.height().is_finite());
        let mut w = make(10, 1, StartMode::Balanced, Rotation::Clockwise);
        w.resize(f64::INFINITY, 500.0);
        w.resize(f64::NAN, f64::NAN);
        assert_eq!((w.width(), w.height()), (1280.0, 500.0));
        w.set_speed(f64::NAN);
        w.set_trail_seconds(f64::NAN);
        w.set_chord_seconds(f64::NAN);
        w.set_ripple_seconds(f64::NAN);
        w.set_max_sounds_per_sec(f64::NAN);
        w.set_speed(2.0);
        for dt in [f64::NAN, f64::INFINITY, -1.0, 1e300, 0.0, 1e-300] {
            w.step(dt);
        }
        for p in w.points() {
            assert!(p.pos.x.is_finite() && p.pos.y.is_finite() && p.flash.is_finite());
        }
        assert!(w.angle().is_finite() && w.time().is_finite());
        let (a, b) = w.line_endpoints();
        assert!(a.x.is_finite() && a.y.is_finite() && b.x.is_finite() && b.y.is_finite());
    }

    #[test]
    fn rejects_non_finite_and_out_of_range_points() {
        let mut w = make(10, 1, StartMode::Balanced, Rotation::Clockwise);
        for (x, y) in [(f64::NAN, 5.0), (5.0, f64::NAN), (f64::INFINITY, 5.0), (-1.0, 5.0), (5.0, 721.0)] {
            assert_eq!(w.add_point(Vec2::new(x, y)), Err(AddPointError::OutOfBounds));
        }
        let p = w.points()[3].pos;
        assert_eq!(w.add_point(p), Err(AddPointError::TooClose));
        assert_eq!(w.points().len(), 10);
    }

    #[test]
    fn degenerate_margin_and_tiny_worlds_terminate() {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for margin in [f64::NAN, f64::INFINITY, -1.0, 0.0, 10.0] {
                let cfg = Config { num_points: 30, margin, ..Config::default() };
                let w = Windmill::new(cfg, 400.0, 300.0);
                assert_eq!(w.points().len(), 30);
                assert!(w.points().iter().all(|p| p.pos.x.is_finite() && p.pos.y.is_finite()));
            }
            let w = Windmill::new(Config { num_points: 60, ..Config::default() }, 1.0, 1.0);
            assert_eq!(w.points().len(), 60);
            tx.send(()).ok();
        });
        rx.recv_timeout(std::time::Duration::from_secs(20)).expect("point generation did not terminate");
    }

    #[test]
    fn adding_points_while_running_keeps_the_simulation_consistent() {
        let mut w = make(6, 4, StartMode::Balanced, Rotation::Clockwise);
        let mut added = 0;
        for k in 0..400 {
            w.step(0.02);
            if k % 20 == 0 {
                let x = 80.0 + (k * 37 % 1100) as f64;
                let y = 60.0 + (k * 53 % 600) as f64;
                if w.add_point(Vec2::new(x, y)).is_ok() {
                    added += 1;
                }
            }
            for e in w.events() {
                assert_ne!(e.point, e.from);
                assert!(e.point < w.points().len());
            }
        }
        assert!(added > 5);
        assert_eq!(w.config().num_points, w.points().len());
    }

    #[test]
    fn too_collinear_matches_the_height_definition() {
        let mut rng = Rng::new(99);
        for _ in 0..2000 {
            let mut p = || Vec2::new(rng.range(0.0, 100.0), rng.range(0.0, 100.0));
            let (a, b, c) = (p(), p(), p());
            let tol = 3.0;
            let twice_area = (b - a).cross(c - a).abs();
            let longest = (b - a).length().max((c - a).length()).max((c - b).length());
            let expected = twice_area < tol * longest;
            if (twice_area - tol * longest).abs() > 1e-9 {
                assert_eq!(too_collinear(&[a, b], c, tol), expected);
            }
        }
    }
}
