//! Toys: a feather on a string that hangs from the mouse pointer, a laser dot, a ball of wool
//! that bounces off windows and the taskbar, and treats. Each has simple physics and draws
//! itself into a small premultiplied image for its own window.

use crate::math::*;
use crate::raster::Image;
use crate::world::World;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToyKind {
    Feather,
    Laser,
    Ball,
    Treat,
}

impl ToyKind {
    /// Index for preferences (feather, laser, ball).
    pub fn index(self) -> usize {
        match self {
            ToyKind::Feather => 0,
            ToyKind::Laser => 1,
            ToyKind::Ball => 2,
            ToyKind::Treat => 3,
        }
    }
}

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
        }
    }

    /// Radius in cm (for catching).
    pub fn radius_cm(&self) -> f32 {
        match self.kind {
            ToyKind::Feather => 3.0,
            ToyKind::Laser => 0.8,
            ToyKind::Ball => 3.2,
            ToyKind::Treat => 1.2,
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
            ToyKind::Ball | ToyKind::Treat => {
                if self.grabbed {
                    let v = (cursor - self.pos) * (1.0 / dt.max(1e-3));
                    self.grab_vel = self.grab_vel.lerp(v, 0.4);
                    self.pos = cursor;
                    self.vel = self.grab_vel;
                    self.idle = 0.0;
                    self.resting = false;
                    return;
                }
                if self.in_mouth || self.pinned > 0.0 {
                    self.pinned = (self.pinned - dt).max(0.0);
                    self.vel = v2(0.0, 0.0);
                    return;
                }
                let r = self.radius_cm() * scale;
                let fr = if self.kind == ToyKind::Ball { 0.55 } else { 6.0 };
                let support = w.platforms.iter().find(|p| self.pos.x >= p.x0 && self.pos.x <= p.x1 && (self.pos.y + r - p.y).abs() < 1.5).map(|p| p.y);
                if let (Some(y), true) = (support, self.vel.y.abs() < 25.0 * scale) {
                    // Lying or rolling on a surface.
                    self.vel.y = 0.0;
                    self.vel.x *= (-fr * dt).exp();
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
                        let bounce = if self.kind == ToyKind::Ball { 0.55 } else { 0.2 };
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
                self.spin = self.vel.x / r.max(1.0);
                self.angle += self.spin * dt;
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
}
