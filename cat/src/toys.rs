//! Toys: a feather on a string that hangs from the mouse pointer, a laser dot, a ball of wool
//! that bounces off windows and the taskbar, treats, a toy mouse that skitters away from the
//! cat and a cardboard box to sit in. Each has simple physics and draws itself into a small
//! premultiplied image for its own window.

use crate::math::*;
use crate::raster::Image;
use crate::world::World;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToyKind {
    Feather,
    Laser,
    Ball,
    Treat,
    /// A toy mouse that darts away in short runs when the cat comes near.
    Mouse,
    /// A cardboard box the cat hops into.
    Cardbox,
}

impl ToyKind {
    /// Index for preferences (feather, laser, ball).
    pub fn index(self) -> usize {
        match self {
            ToyKind::Feather => 0,
            ToyKind::Laser => 1,
            ToyKind::Ball => 2,
            ToyKind::Treat => 3,
            ToyKind::Mouse => 4,
            ToyKind::Cardbox => 5,
        }
    }
}

/// Half the width and half the height of the box, in cm.
pub const BOX_HALF_W: f32 = 12.0;
pub const BOX_HALF_H: f32 = 9.0;
/// How close the cat must be before the mouse bolts, in cm.
const MOUSE_NOTICE: f32 = 26.0;

const ROPE_N: usize = 7;

#[derive(Clone, Debug)]
pub struct Toy {
    pub id: u32,
    pub kind: ToyKind,
    /// Centre (ball, treat, laser dot) or the feather's tip end.
    pub pos: V2,
    pub vel: V2,
    pub angle: f32,
    pub spin: f32,
    /// Held by the person (ball).
    pub grabbed: bool,
    /// Carried in the cat's mouth.
    pub in_mouth: bool,
    /// Pinned under the cat's paws (seconds left).
    pub pinned: f32,
    /// Lying still on a surface.
    pub resting: bool,
    /// Feather: the string from the pointer.
    rope: [V2; ROPE_N],
    rope_old: [V2; ROPE_N],
    /// Treat: how much is eaten.
    pub eaten: f32,
    pub age: f32,
    /// Time since the person last touched or moved it.
    pub idle: f32,
    pub alive: bool,
    /// Last place the person held it (for the throw).
    grab_vel: V2,
    flutter: f32,
    /// Mouse: where the cat is (set by the simulation each frame).
    pub cat: Option<V2>,
    /// Mouse: seconds it lies still after being caught.
    pub stun: f32,
    /// Mouse: the way it faces (+1 right).
    pub face: f32,
    /// Box: the cat sits in it right now (set by her each frame).
    pub occupied: bool,
    run_left: f32,
    run_dir: f32,
    run_t: f32,
    rest_for: f32,
    /// Mouse: countdown to the next dart (it has noticed the cat or was nudged).
    alarm: Option<f32>,
    dart_dir: f32,
    seed: u32,
}

impl Toy {
    pub fn new(id: u32, kind: ToyKind, pos: V2) -> Toy {
        Toy {
            id,
            kind,
            pos,
            vel: v2(0.0, 0.0),
            angle: 0.0,
            spin: 0.0,
            grabbed: false,
            in_mouth: false,
            pinned: 0.0,
            resting: false,
            rope: [pos; ROPE_N],
            rope_old: [pos; ROPE_N],
            eaten: 0.0,
            age: 0.0,
            idle: 0.0,
            alive: true,
            grab_vel: v2(0.0, 0.0),
            flutter: 0.0,
            cat: None,
            stun: 0.0,
            face: 1.0,
            occupied: false,
            run_left: 0.0,
            run_dir: 1.0,
            run_t: 0.0,
            rest_for: 0.6,
            alarm: None,
            dart_dir: 0.0,
            seed: id.wrapping_mul(2654435761).wrapping_add(12345) | 1,
        }
    }

    fn rnd(&mut self) -> f32 {
        let mut x = self.seed;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.seed = x;
        (x >> 8) as f32 / (1u32 << 24) as f32
    }

    /// Is the mouse running right now?
    pub fn running(&self) -> bool {
        self.kind == ToyKind::Mouse && self.run_left > 0.0
    }

    /// The mouse decides what to do on a surface (`x0`..`x1`): sit, notice the cat, dart.
    fn mouse_think(&mut self, dt: f32, x0: f32, x1: f32, scale: f32) {
        if self.stun > 0.0 {
            self.stun -= dt;
            self.vel.x = 0.0;
            self.run_left = 0.0;
            self.alarm = None;
            return;
        }
        let r = self.radius_cm() * scale;
        if self.run_left > 0.0 {
            self.run_left -= dt;
            self.run_t += dt;
            let hop = 0.55 + 0.45 * (self.run_t * TAU * 6.0).sin().abs();
            self.vel.x = self.run_dir * 105.0 * scale * hop;
            self.face = self.run_dir;
            let lo = x0 + r + 2.0;
            let hi = x1 - r - 2.0;
            if self.pos.x <= lo && self.run_dir < 0.0 || self.pos.x >= hi && self.run_dir > 0.0 {
                self.run_left = 0.0;
            }
            if self.run_left <= 0.0 {
                self.vel.x = 0.0;
                self.rest_for = 0.5 + self.rnd() * 0.8;
                self.run_t = 0.0;
            }
            return;
        }
        self.vel.x = 0.0;
        self.rest_for -= dt;
        if self.alarm.is_none() && self.rest_for <= 0.0 {
            if let Some(c) = self.cat {
                let d = self.pos - c;
                if d.x.abs() < MOUSE_NOTICE * scale && d.y.abs() < 16.0 * scale {
                    self.alarm = Some(if d.x.abs() < 12.0 * scale { 0.05 } else { 0.2 + self.rnd() * 0.45 });
                    self.dart_dir = 0.0;
                }
            }
        }
        if let Some(a) = self.alarm {
            if a - dt > 0.0 {
                self.alarm = Some(a - dt);
                return;
            }
            self.alarm = None;
            let mut dir = if self.dart_dir != 0.0 {
                self.dart_dir
            } else if let Some(c) = self.cat {
                if self.pos.x >= c.x { 1.0 } else { -1.0 }
            } else if self.rnd() < 0.5 {
                1.0
            } else {
                -1.0
            };
            // Cornered against the end of the surface: slip past the cat the other way.
            let room = |d: f32, me: &Toy| if d > 0.0 { x1 - me.pos.x } else { me.pos.x - x0 };
            if room(dir, self) < 12.0 * scale {
                dir = -dir;
            }
            if room(dir, self) < 8.0 * scale {
                return;
            }
            self.run_dir = dir;
            self.face = dir;
            self.run_left = 0.26 + self.rnd() * 0.22;
            self.dart_dir = 0.0;
        }
    }

    /// Radius in cm (for catching).
    pub fn radius_cm(&self) -> f32 {
        match self.kind {
            ToyKind::Feather => 3.0,
            ToyKind::Laser => 0.8,
            ToyKind::Ball => 3.2,
            ToyKind::Treat => 1.2,
            ToyKind::Mouse => 2.5,
            ToyKind::Cardbox => BOX_HALF_H,
        }
    }

    /// Advance. `cursor` drives the feather and the laser; `scale` is px per cm here.
    pub fn update(&mut self, dt: f32, w: &World, cursor: V2, scale: f32) {
        self.age += dt;
        self.idle += dt;
        let g = 980.0 * scale;
        match self.kind {
            ToyKind::Laser => {
                if (cursor - self.pos).len() > 0.5 {
                    self.idle = 0.0;
                }
                self.vel = (cursor - self.pos) * (1.0 / dt.max(1e-3));
                self.pos = cursor;
            }
            ToyKind::Feather => {
                // The wand's tip is at the pointer; the string hangs from it.
                let anchor = cursor;
                if (anchor - self.rope[0]).len() > 0.5 {
                    self.idle = 0.0;
                }
                let seg = 36.0 * scale / (ROPE_N - 1) as f32;
                if self.age <= dt {
                    // Hang straight down from the start.
                    for i in 0..ROPE_N {
                        self.rope[i] = anchor + v2(i as f32 * 0.3, i as f32 * seg);
                        self.rope_old[i] = self.rope[i];
                    }
                }
                self.rope[0] = anchor;
                self.rope_old[0] = anchor;
                let pinned_at = if self.pinned > 0.0 { Some(self.pos) } else { None };
                for i in 1..ROPE_N {
                    let p = self.rope[i];
                    let drag = if i == ROPE_N - 1 { 0.9 } else { 0.97 };
                    let v = (p - self.rope_old[i]) * drag;
                    self.rope_old[i] = p;
                    self.rope[i] = p + v + v2(0.0, g * 0.35 * dt * dt);
                }
                if let Some(at) = pinned_at {
                    self.rope[ROPE_N - 1] = at;
                }
                for _ in 0..8 {
                    for i in 0..ROPE_N - 1 {
                        let d = self.rope[i + 1] - self.rope[i];
                        let l = d.len().max(1e-4);
                        let diff = (l - seg) / l;
                        let fixed_a = i == 0;
                        let fixed_b = i + 1 == ROPE_N - 1 && pinned_at.is_some();
                        match (fixed_a, fixed_b) {
                            (true, true) => {}
                            (true, false) => self.rope[i + 1] -= d * diff,
                            (false, true) => self.rope[i] += d * diff,
                            (false, false) => {
                                self.rope[i] += d * (diff * 0.5);
                                self.rope[i + 1] -= d * (diff * 0.5);
                            }
                        }
                    }
                    // The feather lies on surfaces instead of going through them.
                    for i in 1..ROPE_N {
                        let p = self.rope[i];
                        if let Some(pi) = w.platform_below(v2(p.x, p.y - 8.0), 8.0) {
                            let y = w.platforms[pi].y - 1.5 * scale;
                            if p.y > y && p.y < y + 12.0 {
                                self.rope[i].y = y;
                            }
                        }
                    }
                }
                // Pulled hard: the feather slips out from under her paws.
                if let Some(at) = pinned_at {
                    let stretch = (anchor - at).len() / (seg * (ROPE_N - 1) as f32);
                    self.pinned -= dt;
                    if stretch > 1.35 {
                        self.pinned = 0.0;
                    }
                }
                let tip = self.rope[ROPE_N - 1];
                self.vel = (tip - self.pos) * (1.0 / dt.max(1e-3));
                self.pos = tip;
                let d = self.rope[ROPE_N - 1] - self.rope[ROPE_N - 2];
                self.flutter += dt * (3.0 + self.vel.len() / scale * 0.05);
                self.angle = d.angle() + (self.flutter * 2.3).sin() * 0.15;
            }
            ToyKind::Ball | ToyKind::Treat | ToyKind::Mouse | ToyKind::Cardbox => {
                if self.grabbed {
                    let v = (cursor - self.pos) * (1.0 / dt.max(1e-3));
                    self.grab_vel = self.grab_vel.lerp(v, 0.4);
                    self.pos = cursor;
                    self.vel = self.grab_vel;
                    self.idle = 0.0;
                    self.resting = false;
                    self.run_left = 0.0;
                    self.alarm = None;
                    return;
                }
                if self.in_mouth || self.pinned > 0.0 {
                    self.pinned = (self.pinned - dt).max(0.0);
                    self.vel = v2(0.0, 0.0);
                    return;
                }
                let r = self.radius_cm() * scale;
                let fr = match self.kind {
                    ToyKind::Ball => 0.55,
                    ToyKind::Cardbox => 9.0,
                    _ => 6.0,
                };
                let support = w.platforms.iter().find(|p| self.pos.x >= p.x0 && self.pos.x <= p.x1 && (self.pos.y + r - p.y).abs() < 1.5).map(|p| (p.y, p.x0, p.x1));
                if let (Some((y, x0, x1)), true) = (support, self.vel.y.abs() < 25.0 * scale) {
                    // Lying or rolling on a surface.
                    self.vel.y = 0.0;
                    if self.kind == ToyKind::Mouse {
                        let slid = self.vel.x.abs() > 30.0 * scale && self.run_left <= 0.0;
                        if slid {
                            // Sliding after a push or a throw.
                            self.vel.x *= (-fr * dt).exp();
                        } else {
                            self.mouse_think(dt, x0, x1, scale);
                        }
                    } else {
                        self.vel.x *= (-fr * dt).exp();
                    }
                    self.pos.x += self.vel.x * dt;
                    self.pos.y = y - r;
                    self.resting = self.vel.x.abs() < 4.0 * scale;
                    if self.resting {
                        self.vel.x = 0.0;
                    }
                } else {
                    self.vel.y += g * dt;
                    let next = self.pos + self.vel * dt;
                    // Surfaces stop it from above.
                    let mut on = None;
                    for p in &w.platforms {
                        if next.x >= p.x0 && next.x <= p.x1 && self.pos.y + r <= p.y + 1.0 && next.y + r >= p.y {
                            on = Some(p.y);
                            break;
                        }
                    }
                    if let Some(y) = on {
                        self.pos = v2(next.x, y - r);
                        let bounce = match self.kind {
                            ToyKind::Ball => 0.55,
                            ToyKind::Cardbox => 0.0,
                            _ => 0.2,
                        };
                        self.vel.y = if self.vel.y > 60.0 * scale { -self.vel.y * bounce } else { 0.0 };
                        self.vel.x *= 0.85;
                    } else {
                        self.pos = next;
                    }
                    self.resting = false;
                }
                // Walls: the desktop's edges.
                if self.pos.x - r < w.bounds.l {
                    self.pos.x = w.bounds.l + r;
                    self.vel.x = self.vel.x.abs() * 0.6;
                }
                if self.pos.x + r > w.bounds.r {
                    self.pos.x = w.bounds.r - r;
                    self.vel.x = -self.vel.x.abs() * 0.6;
                }
                if self.pos.y - r < w.bounds.t {
                    self.pos.y = w.bounds.t + r;
                    self.vel.y = self.vel.y.abs() * 0.5;
                }
                if self.pos.y > w.bounds.b + 50.0 {
                    // Fell out (between monitors): put it back on a floor.
                    let x = self.pos.x.clamp(w.bounds.l + 30.0, w.bounds.r - 30.0);
                    let y = w.platform_below(v2(x, w.bounds.t), 1e6).map(|i| w.platforms[i].y).unwrap_or(w.bounds.b);
                    self.pos = v2(x, y - r);
                    self.vel = v2(0.0, 0.0);
                }
                if matches!(self.kind, ToyKind::Ball | ToyKind::Treat) {
                    self.spin = self.vel.x / r.max(1.0);
                    self.angle += self.spin * dt;
                }
                if self.vel.x.abs() > 5.0 && self.kind == ToyKind::Mouse {
                    self.face = self.vel.x.signum();
                }
                if self.vel.len() > 10.0 {
                    self.idle = 0.0;
                }
            }
        }
    }

    /// The cat hits it (batting the ball, swatting the feather).
    pub fn hit(&mut self, impulse: V2) {
        match self.kind {
            ToyKind::Feather => {
                let n = ROPE_N - 1;
                self.rope_old[n] = self.rope[n] - impulse * (1.0 / 60.0);
            }
            ToyKind::Ball | ToyKind::Treat => {
                self.vel += impulse;
                self.pinned = 0.0;
                self.in_mouth = false;
                self.resting = false;
            }
            ToyKind::Mouse => {
                if self.stun > 0.0 {
                    // Limp: only slides a little.
                    self.vel.x += impulse.x * 0.3;
                } else {
                    // Startled: it bolts the way it was pushed.
                    self.dart_dir = if impulse.x >= 0.0 { 1.0 } else { -1.0 };
                    self.alarm = Some(0.0);
                    self.rest_for = 0.0;
                    self.vel.y += impulse.y.min(0.0) * 0.5;
                }
            }
            ToyKind::Cardbox => {
                // Heavy: a push only shoves it along.
                self.vel.x += impulse.x * 0.3;
                self.resting = false;
            }
            ToyKind::Laser => {}
        }
    }

    /// The person grabs it (ball only).
    pub fn grab(&mut self) {
        self.grabbed = true;
        self.in_mouth = false;
        self.pinned = 0.0;
        self.grab_vel = v2(0.0, 0.0);
    }

    pub fn throw(&mut self, scale: f32) {
        self.grabbed = false;
        let max = 900.0 * scale;
        let v = self.grab_vel;
        self.vel = if v.len() > max { v.norm() * max } else { v };
        self.idle = 0.0;
    }

    /// Draw into `img`; returns the image's top-left corner on the screen.
    pub fn render(&self, img: &mut Image, scale: f32) -> (i32, i32) {
        match self.kind {
            ToyKind::Laser => {
                let r = (2.6 * scale).max(6.0);
                let c = self.pos;
                paint(img, c - v2(r, r), (2.0 * r) as usize + 2, (2.0 * r) as usize + 2, |p| {
                    let d = (p - c).len() / scale;
                    let core = smoothstep(0.55, 0.35, d);
                    let glow = (-d * d * 0.9).exp() * 0.55;
                    let a = (core + glow).min(1.0);
                    let white = core * 0.7;
                    [1.0 * a, (0.12 + white) * a, (0.1 + white) * a, a]
                })
            }
            ToyKind::Ball => {
                let r = 3.2 * scale;
                let c = self.pos;
                let ang = self.angle;
                paint(img, c - v2(r + 2.0, r + 2.0), (2.0 * r) as usize + 5, (2.0 * r) as usize + 5, |p| {
                    let q = (p - c) * (1.0 / r);
                    let d = q.len();
                    let a = clamp01((1.0 - d) * r * 0.9 + 0.5);
                    if a <= 0.0 {
                        return [0.0; 4];
                    }
                    let z = (1.0 - d * d).max(0.0).sqrt();
                    // Wool strands wound in a few directions, turning with the ball.
                    let qr = q.rot(-ang);
                    let mut strand = 0.0f32;
                    for k in 0..3 {
                        let dirn = V2::from_angle(k as f32 * 1.05 + 0.3);
                        let u = qr.dot(dirn) / (z + 0.35);
                        strand = strand.max(((u * 9.0).sin() * 0.5 + 0.5).powf(3.0) * (0.6 + 0.4 * (k as f32 * 0.7 + qr.dot(dirn.perp()) * 3.0).cos()));
                    }
                    let light = (0.35 + 0.65 * (z * 0.8 + (-q.x * 0.35 - q.y * 0.45)).max(0.0)).min(1.15);
                    let base = [0.82, 0.18, 0.22];
                    let s = 0.75 + 0.35 * strand;
                    let col = [base[0] * s * light, (base[1] * s + strand * 0.05) * light, base[2] * s * light];
                    [col[0] * a, col[1] * a, col[2] * a, a]
                })
            }
            ToyKind::Mouse => {
                // A little bigger than life, so it reads next to the cat.
                let scale = scale * 1.4;
                let c = self.pos;
                let face = if self.face >= 0.0 { 1.0 } else { -1.0 };
                let stunned = self.stun > 0.0;
                let lift = if self.run_left > 0.0 { (self.run_t * TAU * 6.0).sin().abs() * 0.7 } else { 0.0 };
                let wag = if stunned { 0.0 } else { (self.age * if self.run_left > 0.0 { 16.0 } else { 3.0 }).sin() * if self.run_left > 0.0 { 0.5 } else { 0.25 } };
                // Sniffing: the nose and ear twitch now and then.
                let twitch = if !stunned && self.run_left <= 0.0 { ((self.age * 5.0).sin() * (self.age * 1.7).sin()).max(0.0) * 0.25 } else { 0.0 };
                let tilt = if stunned { 0.55 } else { 0.0 };
                let tail_y = if stunned { 1.5 } else { 0.0 };
                let tail = [(-2.8, 0.7 + tail_y * 0.3), (-4.3, 1.0 + wag + tail_y * 0.6), (-5.7, 0.3 - wag * 0.8 + tail_y), (-7.2, -0.5 + wag + tail_y)];
                let r = 8.0 * scale;
                paint(img, c - v2(r, 4.5 * scale), (2.0 * r) as usize + 2, (8.5 * scale) as usize + 2, move |p| {
                    let q = (p - c) * (1.0 / scale);
                    let q = v2(q.x * face, q.y + lift).rot(-tilt);
                    let mut acc = [0.0f32; 4];
                    let aa = |d: f32| clamp01(d * scale * 0.9 + 0.5);
                    // Tail.
                    let mut dt_ = f32::MAX;
                    for i in 0..3 {
                        dt_ = dt_.min(seg_dist(q, v2(tail[i].0, tail[i].1), v2(tail[i + 1].0, tail[i + 1].1)));
                    }
                    layer(&mut acc, [0.86, 0.58, 0.6], aa(0.3 - dt_));
                    // Body: an egg, slimmer towards the snout.
                    let t = (q.x + 3.1) / 6.5;
                    if (0.0..=1.0).contains(&t) {
                        let half = 1.8 * (1.0 - (2.0 * t - 1.0).powi(2)).max(0.0).sqrt() * (1.05 - 0.4 * t);
                        let a = aa(half - q.y.abs() * 1.0);
                        let shade = 0.82 + 0.22 * (-q.y / 1.8).clamp(-1.0, 1.0);
                        let belly = smoothstep(0.5, 1.2, q.y) * 0.18;
                        layer(&mut acc, [(0.58 + belly) * shade, (0.58 + belly) * shade, (0.63 + belly) * shade], a);
                    }
                    // Ear, with a pink middle.
                    let ear = (q - v2(0.5, -1.55 - twitch)).len();
                    layer(&mut acc, [0.5, 0.5, 0.55], aa(1.05 - ear));
                    layer(&mut acc, [0.93, 0.66, 0.7], aa(0.62 - ear));
                    // Eye and nose.
                    if stunned {
                        let e = q - v2(1.7, -0.45);
                        layer(&mut acc, [0.08, 0.06, 0.06], aa(0.12 - e.y.abs()) * clamp01((0.45 - e.x.abs()) * 4.0));
                    } else {
                        layer(&mut acc, [0.06, 0.05, 0.05], aa(0.36 - (q - v2(1.7, -0.45)).len()));
                    }
                    layer(&mut acc, [0.93, 0.5, 0.58], aa(0.4 - (q - v2(3.3 + twitch * 0.3, 0.1)).len()));
                    acc
                })
            }
            ToyKind::Cardbox => {
                let c = self.pos;
                let occupied = self.occupied;
                let (w, h) = (BOX_HALF_W, BOX_HALF_H);
                paint(img, c - v2((w + 1.0) * scale, (h + 2.5) * scale), ((2.0 * w + 2.0) * scale) as usize + 2, ((2.0 * h + 3.0) * scale) as usize + 2, move |p| {
                    let q = (p - c) * (1.0 / scale);
                    let mut acc = [0.0f32; 4];
                    let aa = |d: f32| clamp01(d * scale * 0.9 + 0.5);
                    // The dark inside, seen over the front edge (only while it is empty).
                    if !occupied {
                        let inset = 0.9 + (-h - q.y).max(0.0) * 0.25;
                        layer(&mut acc, [0.36, 0.25, 0.15], aa((w - inset - q.x.abs()).min(q.y + h + 1.8).min(-h + 0.3 - q.y)));
                    }
                    // The front: corrugated cardboard with a darker rim, a tape strip and a hand hole.
                    let edge = (w - q.x.abs()).min(h - q.y.abs());
                    let mut col = [0.74, 0.53, 0.31];
                    let ridge = 0.93 + 0.07 * (q.y * 8.0).sin();
                    col = [col[0] * ridge, col[1] * ridge, col[2] * ridge];
                    if edge < 0.45 {
                        col = [col[0] * 0.78, col[1] * 0.78, col[2] * 0.78];
                    }
                    if q.y < -h + 1.2 {
                        col = [col[0] * 1.08, col[1] * 1.08, col[2] * 1.08];
                    }
                    if q.x.abs() < 1.7 && q.y < h * 0.3 {
                        col = [0.86, 0.76, 0.52];
                    }
                    let hole = v2((q.x + 6.5) / 2.0, (q.y - 0.8) / 0.95).len();
                    if hole < 1.0 {
                        col = [0.3, 0.2, 0.12];
                    }
                    // Shade towards the floor.
                    let shade = 1.0 - 0.18 * smoothstep(-h, h, q.y);
                    layer(&mut acc, [col[0] * shade, col[1] * shade, col[2] * shade], aa(edge));
                    acc
                })
            }
            ToyKind::Treat => {
                let r = 1.6 * scale;
                let c = self.pos;
                let left = 1.0 - self.eaten;
                if left <= 0.0 {
                    img.w = 0;
                    img.h = 0;
                    img.px.clear();
                    return (c.x as i32, c.y as i32);
                }
                paint(img, c - v2(r * 1.8, r * 1.4), (r * 3.6) as usize + 2, (r * 2.8) as usize + 2, |p| {
                    let q = (p - c) * (1.0 / r);
                    // A little fish: body ellipse and a tail.
                    let body = v2(q.x / 1.0, q.y / 0.6).len() - 1.0;
                    let t = q - v2(-1.25, 0.0);
                    let tail = (t.x.abs() * 0.9 + t.y.abs() * 1.2 - 0.55).max(-t.x - 0.4);
                    let d = body.min(tail);
                    // Bitten off from the head side.
                    let bitten = q.x > 1.2 - left * 2.8;
                    let a = if bitten { 0.0 } else { clamp01(-d * r * 0.8 + 0.5) };
                    let shade = 0.75 + 0.25 * (-q.y).clamp(-1.0, 1.0);
                    let eye = smoothstep(0.2, 0.12, (q - v2(0.55, -0.12)).len());
                    let col = [0.62 * shade * (1.0 - eye), 0.38 * shade * (1.0 - eye), 0.18 * shade * (1.0 - eye)];
                    [col[0] * a, col[1] * a, col[2] * a, a]
                })
            }
            ToyKind::Feather => {
                // Bounding box of string and feather.
                let mut lo = self.rope[0];
                let mut hi = self.rope[0];
                for p in self.rope.iter() {
                    lo = v2(lo.x.min(p.x), lo.y.min(p.y));
                    hi = v2(hi.x.max(p.x), hi.y.max(p.y));
                }
                let len = 11.0 * scale;
                let dir = V2::from_angle(self.angle);
                let tip = self.pos + dir * len;
                lo = v2(lo.x.min(tip.x), lo.y.min(tip.y)) - v2(4.0 * scale, 4.0 * scale);
                hi = v2(hi.x.max(tip.x), hi.y.max(tip.y)) + v2(4.0 * scale, 4.0 * scale);
                let rope = self.rope;
                let base = self.pos;
                let flutter = self.flutter;
                paint(img, lo, (hi.x - lo.x) as usize + 2, (hi.y - lo.y) as usize + 2, move |p| {
                    // String.
                    let mut ds = f32::MAX;
                    for i in 0..ROPE_N - 1 {
                        ds = ds.min(seg_dist(p, rope[i], rope[i + 1]));
                    }
                    let sa = clamp01(0.9 - ds) * 0.85;
                    // Feather: along the quill, a vane that is widest in the middle.
                    let q = p - base;
                    let u = q.dot(dir) / len;
                    let v = q.dot(dir.perp()) / len;
                    let bend = 0.12 * u * u + 0.03 * (flutter * 3.0 + u * 6.0).sin();
                    let vv = v - bend;
                    let width = if (0.0..=1.0).contains(&u) { 0.2 * (u * PI).sin().powf(0.6) * (1.0 - 0.2 * u) } else { -1.0 };
                    let edge = width - vv.abs();
                    let fa = clamp01(edge * len * 0.8 + 0.5) * if width > 0.0 { 1.0 } else { 0.0 };
                    // Barbs and colour bands.
                    let barb = 0.75 + 0.25 * ((u * 60.0 + vv.abs() * 40.0).sin());
                    let band = smoothstep(0.55, 0.6, u) - smoothstep(0.78, 0.83, u);
                    let tipc = smoothstep(0.85, 0.95, u);
                    let col = [
                        (0.10 + band * 0.85 + tipc * 0.1) * barb,
                        (0.55 + band * 0.25 - tipc * 0.3) * barb,
                        (0.62 - band * 0.45 - tipc * 0.3) * barb,
                    ];
                    let quill = clamp01(0.7 - (vv.abs() * len)) * if (0.0..1.0).contains(&u) { 1.0 } else { 0.0 };
                    let qa = quill * 0.9;
                    // Composite: feather over string.
                    let a_f = fa.max(qa);
                    let c_f = if qa > fa { [0.92, 0.9, 0.85] } else { col };
                    let a = a_f + sa * (1.0 - a_f);
                    let c = [c_f[0] * a_f + 0.18 * sa * (1.0 - a_f), c_f[1] * a_f + 0.15 * sa * (1.0 - a_f), c_f[2] * a_f + 0.12 * sa * (1.0 - a_f)];
                    [c[0], c[1], c[2], a]
                })
            }
        }
    }
}

/// Lay a colour with coverage `a` over the premultiplied pixel `acc`.
fn layer(acc: &mut [f32; 4], col: [f32; 3], a: f32) {
    let a = a.clamp(0.0, 1.0);
    for i in 0..3 {
        acc[i] = col[i] * a + acc[i] * (1.0 - a);
    }
    acc[3] = a + acc[3] * (1.0 - a);
}

fn seg_dist(p: V2, a: V2, b: V2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.len2().max(1e-6)).clamp(0.0, 1.0);
    (p - (a + ab * t)).len()
}

/// Fill a `w`×`h` image whose top-left is at `origin` from a premultiplied-RGBA function of
/// the pixel centre; returns the integer origin.
fn paint(img: &mut Image, origin: V2, w: usize, h: usize, f: impl Fn(V2) -> [f32; 4]) -> (i32, i32) {
    let (ox, oy) = (origin.x.floor(), origin.y.floor());
    img.w = w;
    img.h = h;
    img.px.clear();
    img.px.resize(w * h * 4, 0);
    for y in 0..h {
        for x in 0..w {
            let c = f(v2(ox + x as f32 + 0.5, oy + y as f32 + 0.5));
            let a = c[3].clamp(0.0, 1.0);
            if a <= 0.002 {
                continue;
            }
            let i = (y * w + x) * 4;
            let to8 = |v: f32| (v.clamp(0.0, a) * 255.0 + 0.5) as u8;
            img.px[i] = to8(c[2]);
            img.px[i + 1] = to8(c[1]);
            img.px[i + 2] = to8(c[0]);
            img.px[i + 3] = (a * 255.0 + 0.5) as u8;
        }
    }
    (ox as i32, oy as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::*;

    fn world() -> World {
        let desk = Desk { monitors: vec![Monitor { rect: Rect::new(0.0, 0.0, 1920.0, 1080.0), work: Rect::new(0.0, 0.0, 1920.0, 1040.0), scale: 2.4 }], windows: vec![] };
        World::build(&desk, 32.0)
    }

    #[test]
    fn a_thrown_ball_bounces_and_comes_to_rest_on_the_floor() {
        let w = world();
        let mut b = Toy::new(1, ToyKind::Ball, v2(500.0, 300.0));
        b.vel = v2(900.0, -300.0);
        let mut bounced = false;
        for _ in 0..60 * 20 {
            let before = b.vel.y;
            b.update(1.0 / 60.0, &w, v2(0.0, 0.0), 2.4);
            if before > 0.0 && b.vel.y < 0.0 {
                bounced = true;
            }
        }
        assert!(bounced);
        assert!(b.resting, "{:?} {:?}", b.pos, b.vel);
        assert!((b.pos.y - (1040.0 - 3.2 * 2.4)).abs() < 1.0);
    }

    #[test]
    fn the_feather_hangs_below_the_pointer_and_draws() {
        let w = world();
        let mut f = Toy::new(2, ToyKind::Feather, v2(800.0, 500.0));
        for _ in 0..240 {
            f.update(1.0 / 60.0, &w, v2(800.0, 500.0), 2.4);
        }
        assert!((f.pos.x - 800.0).abs() < 5.0);
        assert!(f.pos.y > 560.0 && f.pos.y < 600.0, "{:?}", f.pos);
        let mut img = Image::default();
        f.render(&mut img, 2.4);
        assert!(img.px.chunks_exact(4).any(|p| p[3] > 200));
    }

    fn on_floor_y(r_cm: f32, scale: f32) -> f32 {
        1040.0 - r_cm * scale
    }

    #[test]
    fn the_mouse_sits_still_then_darts_away_in_short_runs_and_stays_on_the_surface() {
        let w = world();
        let s = 2.4;
        let mut m = Toy::new(3, ToyKind::Mouse, v2(900.0, on_floor_y(2.5, s)));
        let dt = 1.0 / 60.0;
        // Nobody near: it sits.
        for _ in 0..180 {
            m.update(dt, &w, v2(0.0, 0.0), s);
        }
        assert!((m.pos.x - 900.0).abs() < 0.5, "{:?}", m.pos);
        // The cat comes from the left.
        let cat = v2(900.0 - 20.0 * s, 1040.0);
        m.cat = Some(cat);
        let (mut runs, mut pauses, mut was_running) = (0, 0, false);
        let mut longest = 0.0f32;
        let mut start = m.pos.x;
        for _ in 0..60 * 6 {
            m.update(dt, &w, v2(0.0, 0.0), s);
            let running = m.running();
            if running && !was_running {
                runs += 1;
                start = m.pos.x;
            }
            if !running && was_running {
                pauses += 1;
                longest = longest.max((m.pos.x - start).abs() / s);
            }
            was_running = running;
            assert!((m.pos.y - on_floor_y(2.5, s)).abs() < 1.0, "stays on the floor: {:?}", m.pos);
            assert!(m.pos.x > 0.0 && m.pos.x < 1920.0);
            // Keep the cat close behind it, as in a chase.
            m.cat = Some(v2(m.pos.x - 20.0 * s * m.face, 1040.0));
        }
        assert!(m.pos.x > 900.0 + 40.0 * s, "it ran away from the cat: {:?}", m.pos);
        assert!(runs >= 3 && pauses >= 3, "runs {runs} pauses {pauses}");
        assert!(longest < 70.0, "runs are short: {longest} cm");
    }

    #[test]
    fn the_mouse_never_runs_off_the_end_of_a_window_top() {
        let desk = Desk {
            monitors: vec![Monitor { rect: Rect::new(0.0, 0.0, 1920.0, 1080.0), work: Rect::new(0.0, 0.0, 1920.0, 1040.0), scale: 2.4 }],
            windows: vec![Window { id: 1, rect: Rect::new(600.0, 600.0, 900.0, 1040.0), foreground: true, caption: 31.0, still: 100.0 }],
        };
        let w = World::build(&desk, 32.0);
        let s = 2.4;
        let top = w.platforms.iter().find(|p| p.surface == Surface::Window(1)).expect("window top").clone();
        let mut m = Toy::new(4, ToyKind::Mouse, v2(top.x0 + 40.0, top.y - 2.5 * s));
        let dt = 1.0 / 60.0;
        for i in 0..60 * 40 {
            // The cat paces around so that it keeps being frightened.
            m.cat = Some(v2(m.pos.x + if (i / 200) % 2 == 0 { 15.0 } else { -15.0 } * s, top.y));
            m.update(dt, &w, v2(0.0, 0.0), s);
            assert!(m.pos.x >= top.x0 && m.pos.x <= top.x1, "{:?} on {}..{}", m.pos, top.x0, top.x1);
            assert!((m.pos.y - (top.y - 2.5 * s)).abs() < 1.0, "{:?}", m.pos);
        }
    }

    #[test]
    fn a_nudged_mouse_bolts_and_a_caught_one_lies_still() {
        let w = world();
        let s = 2.4;
        let mut m = Toy::new(5, ToyKind::Mouse, v2(900.0, on_floor_y(2.5, s)));
        for _ in 0..120 {
            m.update(1.0 / 60.0, &w, v2(0.0, 0.0), s);
        }
        m.hit(v2(100.0, 0.0));
        for _ in 0..12 {
            m.update(1.0 / 60.0, &w, v2(0.0, 0.0), s);
        }
        assert!(m.running() && m.pos.x > 905.0, "{:?}", m.pos);
        // Caught: it lies still for the whole time, even with the cat right on top of it.
        m.stun = 3.0;
        m.cat = Some(m.pos);
        let at = m.pos.x;
        for _ in 0..60 * 2 {
            m.update(1.0 / 60.0, &w, v2(0.0, 0.0), s);
        }
        assert!(!m.running() && (m.pos.x - at).abs() < 3.0);
        let mut bolted = false;
        for _ in 0..60 * 3 {
            m.update(1.0 / 60.0, &w, v2(0.0, 0.0), s);
            bolted |= m.running();
        }
        assert!(m.stun <= 0.0 && bolted, "it bolts when it is free again");
    }

    #[test]
    fn the_box_falls_to_the_floor_rests_and_is_only_shoved_by_a_hit() {
        let w = world();
        let s = 2.4;
        let mut b = Toy::new(6, ToyKind::Cardbox, v2(700.0, 800.0));
        for _ in 0..60 * 5 {
            b.update(1.0 / 60.0, &w, v2(0.0, 0.0), s);
        }
        assert!(b.resting);
        assert!((b.pos.y - (1040.0 - BOX_HALF_H * s)).abs() < 0.5, "{:?}", b.pos);
        assert!((b.pos.x - 700.0).abs() < 0.5);
        b.hit(v2(400.0, -100.0));
        for _ in 0..60 * 3 {
            b.update(1.0 / 60.0, &w, v2(0.0, 0.0), s);
        }
        let moved = b.pos.x - 700.0;
        assert!(b.resting && moved > 3.0 && moved < 60.0 * s, "a small shove: {moved}");
        assert!((b.pos.y - (1040.0 - BOX_HALF_H * s)).abs() < 0.5);
    }

    #[test]
    fn mouse_and_box_draw_and_the_box_shows_the_inside_only_when_empty() {
        let s = 2.4;
        let mut img = Image::default();
        let mut m = Toy::new(7, ToyKind::Mouse, v2(300.0, 500.0));
        let mut b = Toy::new(8, ToyKind::Cardbox, v2(500.0, 500.0));
        let opaque = |img: &Image| img.px.chunks_exact(4).filter(|p| p[3] > 200).count();
        m.render(&mut img, s);
        let sitting = opaque(&img);
        assert!(sitting > 100, "{sitting}");
        m.stun = 2.0;
        m.render(&mut img, s);
        assert!(opaque(&img) > 100);
        b.render(&mut img, s);
        let empty = opaque(&img);
        b.occupied = true;
        b.render(&mut img, s);
        assert!(opaque(&img) < empty && opaque(&img) > (24.0 * s * 18.0 * s * 0.8) as usize, "{} {}", opaque(&img), empty);
        if let Ok(dir) = std::env::var("WM_TOY_PNG") {
            // Look at the pictures: cargo test with WM_TOY_PNG=<folder>.
            let mut put = |name: &str, t: &Toy| {
                t.render(&mut img, 6.0);
                std::fs::write(format!("{dir}/{name}.png"), crate::png::encode_bgra_premul(img.w, img.h, &img.px)).unwrap();
            };
            let mut run = Toy::new(9, ToyKind::Mouse, v2(300.0, 500.0));
            run.run_left = 0.3;
            put("mouse-sit", &Toy::new(9, ToyKind::Mouse, v2(300.0, 500.0)));
            put("mouse-run", &run);
            put("mouse-caught", &m);
            b.occupied = false;
            put("box-empty", &b);
        }
    }
}
