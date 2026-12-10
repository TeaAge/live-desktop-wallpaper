//! The other animals that drop by (see [`crate::guest`]): a hedgehog that snuffles along the
//! taskbar and rolls up when someone comes too close, a robin that flies in, hops about on
//! the taskbar or a title bar and is off again, and a butterfly that flutters about, rests in
//! the sun with its wings opening and closing, and is never caught.
//!
//! They are much simpler than a cat: no needs, no memory, a handful of things to do. The second
//! half of this file is what a cat does about them.

use crate::anim::{EarMode, Gait, TailMode};
use crate::body::Goal;
use crate::brain::{Act, Bout, Ctx, Groom, Kind, Rest, RestAct};
use crate::critter_art::{self as art, Art};
use crate::math::*;
use crate::raster::Image;
use crate::rig::Pose;
use crate::rng::Rng;
use crate::sprites::{compose_lit, Light};
use crate::voice::Call;
use crate::world::World;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Species {
    Hedgehog,
    Robin,
    Butterfly,
    Snail,
    Firefly,
    Ladybird,
}

/// What a cat sees of one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sighting {
    pub species: Species,
    /// Where its feet are, in screen pixels.
    pub pos: V2,
    /// A rolled-up hedgehog, a snail in its shell.
    pub curled: bool,
    /// A robin in the air.
    pub flying: bool,
}

/// Hedgehog walking speed, cm/s.
const AMBLE: f32 = 13.0;
/// Snail gliding speed, cm/s (a slow cartoon snail: a real one would take all day).
const GLIDE: f32 = 3.5;
/// A cat closer than this (cm) makes the snail pull into its shell.
const SNAIL_SHY: f32 = 22.0;
/// Robin flight speed, cm/s.
const FLIGHT: f32 = 190.0;
/// An awake cat closer than this (cm) makes the hedgehog roll up.
const HEDGEHOG_SHY: f32 = 27.0;
/// And the robin take off.
const ROBIN_SHY: f32 = 48.0;
/// How far beyond the screen edge they start and leave, cm.
const OFFSTAGE: f32 = 24.0;
/// Butterfly speed through the air, cm/s.
const FLUTTER: f32 = 45.0;
/// Ladybird crawling speed, cm/s.
const CREEP: f32 = 2.5;
/// Firefly speed, cm/s: a slow drift.
const DRIFT: f32 = 16.0;
/// A cat or a paw closer than this (cm) sends the butterfly off its perch.
const BUTTERFLY_SHY: f32 = 30.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    /// Hedgehog (and snail): ambling to `to`.
    Amble { to: f32 },
    /// Hedgehog: nose to the ground.
    Sniff,
    /// Hedgehog: rolled up.
    Curl,
    /// Hedgehog: still rolled up, looking out.
    Peek,
    /// Robin: on its way through the air.
    Fly { from: V2, to: V2, away: bool },
    /// Robin: standing and looking.
    Stand,
    Peck,
    Hop { from: f32, to: f32 },
    /// Butterfly: fluttering from one place to the next; `perch`: it lands there.
    Flit { from: V2, to: V2, perch: bool, away: bool },
    /// Butterfly: resting on something, wings opening and closing.
    Bask,
}

pub struct Critter {
    pub species: Species,
    /// Where its feet are, in screen pixels.
    pub pos: V2,
    /// Facing: +1 right, −1 left.
    dir: f32,
    /// Pixels per centimetre.
    scale: f32,
    rng: Rng,
    state: State,
    /// Seconds in this state, and how long it lasts.
    t: f32,
    len: f32,
    age: f32,
    /// How long it means to stay, seconds.
    stay: f32,
    leaving: bool,
    gone: bool,
    /// The screen edge it came from (and goes back to): −1 left, +1 right.
    side: f32,
    /// How often it has been frightened off its perch.
    scares: u32,
    /// Seconds before it can be frightened again.
    steady: f32,
    img: Image,
    img_at: (i32, i32),
    /// Where the cat it visits was last seen (the butterfly keeps near her).
    near: V2,
}

/// The floor at the outer left (`side` −1) or right edge of the desktop: the edge's x, the
/// floor's y, and the pixels per centimetre there.
pub(crate) fn floor_edge(w: &World, side: f32) -> Option<(f32, f32, f32)> {
    let m = w.desk.monitors.iter().max_by(|a, b| {
        let key = |m: &crate::world::Monitor| if side < 0.0 { -m.rect.l } else { m.rect.r };
        key(a).partial_cmp(&key(b)).unwrap_or(core::cmp::Ordering::Equal)
    })?;
    Some((if side < 0.0 { m.rect.l } else { m.rect.r }, m.work.b, m.scale))
}

impl Critter {
    /// One that comes in from the left (`side` −1) or right edge and stays about `stay`
    /// seconds. `near`: where it would like to be (usually where the cat is).
    pub fn arrive(species: Species, w: &World, near: V2, side: f32, stay: f32, seed: u64) -> Critter {
        let mut rng = Rng::new(seed);
        let (edge, floor, scale) = floor_edge(w, side).unwrap_or((0.0, 400.0, 2.4));
        let mut c = Critter {
            species,
            pos: v2(edge + side * OFFSTAGE * scale, floor),
            dir: -side,
            scale,
            state: State::Stand,
            t: 0.0,
            len: 0.0,
            age: 0.0,
            stay,
            leaving: false,
            gone: false,
            side,
            scares: 0,
            steady: 0.0,
            img: Image::default(),
            img_at: (0, 0),
            rng: rng.clone(),
            near,
        };
        match species {
            Species::Hedgehog => {
                // Some way in: towards the cat, but not under her nose.
                let reach = ((near.x - edge).abs() / scale - rng.range(70.0, 130.0)).clamp(60.0, 320.0);
                c.state = State::Amble { to: edge - side * reach * scale };
                c.len = 60.0;
            }
            Species::Snail => {
                // It starts just out of sight, and does not go far in: it is slow.
                c.pos.x = edge + side * 7.0 * scale;
                let reach = ((near.x - edge).abs() / scale - rng.range(60.0, 110.0)).clamp(25.0, 70.0);
                c.state = State::Amble { to: edge - side * reach * scale };
                c.len = 60.0;
            }
            Species::Robin => {
                let from = v2(c.pos.x, floor - rng.range(150.0, 240.0) * scale);
                c.pos = from;
                let to = c.perch(w, near).unwrap_or(v2(edge - side * 150.0 * scale, floor));
                c.fly(to, false);
            }
            Species::Butterfly | Species::Firefly | Species::Ladybird => {
                c.pos = v2(c.pos.x, floor - rng.range(90.0, 160.0) * scale);
                c.rng = rng.clone();
                let to = c.air_near(w);
                c.flit(to, false);
                rng = c.rng.clone();
            }
        }
        c.rng = rng;
        c
    }

    pub fn gone(&self) -> bool {
        self.gone
    }

    pub fn leaving(&self) -> bool {
        self.leaving
    }

    fn flying(&self) -> bool {
        matches!(self.state, State::Fly { .. } | State::Flit { .. })
    }

    fn curled(&self) -> bool {
        matches!(self.state, State::Curl | State::Peek)
    }

    pub fn sighting(&self) -> Option<Sighting> {
        (!self.gone).then_some(Sighting { species: self.species, pos: self.pos, curled: self.curled(), flying: self.flying() })
    }

    /// Time to go.
    pub fn leave(&mut self, w: &World) {
        if self.leaving {
            return;
        }
        self.leaving = true;
        if self.species == Species::Robin && !self.flying() {
            self.fly_away(w);
        }
        if matches!(self.species, Species::Butterfly | Species::Firefly | Species::Ladybird) && !matches!(self.state, State::Flit { away: true, .. }) {
            self.flit_away(w);
        }
    }

    /// A paw (or the like) came too close.
    pub fn poke(&mut self, w: &World) {
        match self.species {
            Species::Hedgehog | Species::Snail => self.roll_up(),
            Species::Robin => self.flee(w),
            Species::Butterfly | Species::Firefly | Species::Ladybird => self.startle(w),
        }
    }

    fn set(&mut self, state: State, len: f32) {
        self.state = state;
        self.t = 0.0;
        self.len = len;
    }

    fn roll_up(&mut self) {
        let len = self.rng.range(7.0, 12.0);
        if self.curled() {
            self.set(State::Curl, len);
        } else if self.steady <= 0.0 {
            self.set(State::Curl, len);
        }
    }

    fn flee(&mut self, w: &World) {
        if self.flying() || self.steady > 0.0 {
            return;
        }
        self.scares += 1;
        // Twice it only moves somewhere else; the third time it has had enough.
        let near = self.pos + v2(self.rng.sign() * 200.0 * self.scale, 0.0);
        let elsewhere = if self.scares < 3 && !self.leaving { self.perch(w, near) } else { None };
        match elsewhere {
            Some(to) => self.fly(to, false),
            None => {
                self.leaving = true;
                self.fly_away(w);
            }
        }
    }

    /// A place to land near `near`: the taskbar or a title bar nobody is working in.
    fn perch(&mut self, w: &World, near: V2) -> Option<V2> {
        let s = self.scale;
        let mut spots: Vec<(f32, V2)> = Vec::new();
        for p in w.platforms.iter().filter(|p| !p.busy && p.width() > 30.0 * s) {
            for _ in 0..3 {
                let x = self.rng.range(p.x0 + 12.0 * s, p.x1 - 12.0 * s);
                let at = v2(x, p.y);
                let far = (at - near).len() / s;
                // Somewhere the cat can see it, but not on top of her, and not where it is.
                let score = -(far - 170.0).abs() / 100.0 - if (at - self.pos).len() / s < 70.0 { 3.0 } else { 0.0 } + self.rng.f();
                spots.push((score, at));
            }
        }
        spots.into_iter().max_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(core::cmp::Ordering::Equal)).map(|s| s.1)
    }

    fn fly(&mut self, to: V2, away: bool) {
        let len = ((to - self.pos).len() / (FLIGHT * self.scale)).clamp(0.5, 4.0);
        if (to.x - self.pos.x).abs() > 1.0 {
            self.dir = (to.x - self.pos.x).signum();
        }
        self.set(State::Fly { from: self.pos, to, away }, len);
        self.steady = len + 0.5;
    }

    fn fly_away(&mut self, w: &World) {
        let side = if self.pos.x < w.bounds.center().x { -1.0 } else { 1.0 };
        let x = if side < 0.0 { w.bounds.l - OFFSTAGE * self.scale } else { w.bounds.r + OFFSTAGE * self.scale };
        let y = (self.pos.y - self.rng.range(180.0, 300.0) * self.scale).max(w.bounds.t - OFFSTAGE * self.scale);
        self.fly(v2(x, y), true);
    }

    /// Butterfly (and firefly): off somewhere else in the air; after a few frights, away for good.
    fn startle(&mut self, w: &World) {
        if self.steady > 0.0 || matches!(self.state, State::Flit { away: true, .. }) {
            return;
        }
        self.scares += 1;
        if self.scares >= 4 || self.leaving {
            self.leaving = true;
            self.flit_away(w);
        } else {
            let to = self.air_near(w);
            self.flit(to, false);
            self.steady = 1.5;
        }
    }

    /// A point in the air not far from the cat, between knee and head height of a person
    /// sitting at a desk... in cat terms: up to a metre over the floor she is on.
    fn air_near(&mut self, w: &World) -> V2 {
        let s = self.scale;
        let (lo, hi) = (w.bounds.l + 20.0 * s, (w.bounds.r - 20.0 * s).max(w.bounds.l + 21.0 * s));
        let x = (self.near.x + self.rng.sign() * self.rng.range(30.0, 160.0) * s).clamp(lo, hi);
        let y = self.near.y - self.rng.range(25.0, 110.0) * s;
        v2(x, y.max(w.bounds.t + 30.0 * s))
    }

    fn speed(&self) -> f32 {
        if self.species == Species::Firefly { DRIFT } else { FLUTTER }
    }

    fn flit(&mut self, to: V2, perch: bool) {
        let len = ((to - self.pos).len() / (self.speed() * self.scale)).clamp(0.8, 12.0);
        if (to.x - self.pos.x).abs() > 1.0 {
            self.dir = (to.x - self.pos.x).signum();
        }
        self.set(State::Flit { from: self.pos, to, perch, away: false }, len);
    }

    fn flit_away(&mut self, w: &World) {
        let side = if self.pos.x < w.bounds.center().x { -1.0 } else { 1.0 };
        let x = if side < 0.0 { w.bounds.l - OFFSTAGE * self.scale } else { w.bounds.r + OFFSTAGE * self.scale };
        let y = (self.pos.y - self.rng.range(60.0, 160.0) * self.scale).max(w.bounds.t - OFFSTAGE * self.scale);
        let to = v2(x, y);
        let len = ((to - self.pos).len() / (self.speed() * 1.6 * self.scale)).clamp(1.0, 14.0);
        self.dir = side;
        self.set(State::Flit { from: self.pos, to, perch: false, away: true }, len);
    }

    fn butterfly(&mut self, dt: f32, w: &World, frightened: bool) {
        let s = self.scale;
        if let State::Flit { from, to, perch, away } = self.state {
            let k = (self.t / self.len).min(1.0);
            // A wavering, bobbing line: never straight, slowest near the ends.
            let wobble = (PI * k).sin();
            let bob = ((self.t * 6.3).sin() * 4.0 + (self.t * 2.1).sin() * 9.0) * s * wobble;
            let sway = (self.t * 1.7).sin() * 6.0 * s * wobble;
            self.pos = from.lerp(to, ease(k)) + v2(sway, bob);
            // Never lower than where it comes from or goes to (not through the taskbar).
            self.pos.y = self.pos.y.min(from.y.max(to.y));
            if k >= 1.0 {
                self.pos = to;
                if away {
                    self.gone = true;
                } else if self.leaving {
                    self.flit_away(w);
                } else if perch {
                    // A ladybird stays a good while, crawling about.
                    let len = if self.species == Species::Ladybird { self.rng.range(20.0, 45.0) } else { self.rng.range(5.0, 16.0) };
                    self.set(State::Bask, len);
                } else if self.species == Species::Ladybird || self.species == Species::Butterfly && self.rng.chance(0.45) {
                    // A firefly never settles: it only drifts about.
                    match self.perch(w, self.near) {
                        Some(at) => self.flit(at, true),
                        None => {
                            let to = self.air_near(w);
                            self.flit(to, false);
                        }
                    }
                } else {
                    let to = self.air_near(w);
                    self.flit(to, false);
                }
            }
            return;
        }
        // Resting.
        let footing = w.platforms.iter().any(|p| (p.y - self.pos.y).abs() < 2.0 && self.pos.x >= p.x0 - 2.0 && self.pos.x <= p.x1 + 2.0);
        if self.leaving {
            self.flit_away(w);
        } else if frightened || !footing {
            self.steady = 0.0;
            self.startle(w);
        } else if self.t >= self.len {
            let to = self.air_near(w);
            self.flit(to, false);
        } else if self.species == Species::Ladybird && self.crawling() {
            self.crawl(dt, w);
        }
    }

    /// A ladybird on something: it crawls a while, stops, crawls on.
    fn crawling(&self) -> bool {
        (self.t * 0.45).sin() > -0.3
    }

    /// Along what it sits on, turning round before the end.
    fn crawl(&mut self, dt: f32, w: &World) {
        let s = self.scale;
        let Some(p) = w.platforms.iter().find(|p| (p.y - self.pos.y).abs() < 2.0 && self.pos.x >= p.x0 - 2.0 && self.pos.x <= p.x1 + 2.0) else { return };
        let (lo, hi) = (p.x0 + 6.0 * s, (p.x1 - 6.0 * s).max(p.x0 + 6.0 * s));
        self.pos.x += self.dir * CREEP * s * dt;
        if self.pos.x <= lo || self.pos.x >= hi {
            self.pos.x = self.pos.x.clamp(lo, hi);
            self.dir = -self.dir;
        }
    }

    /// Advance. `cats`: where the cats that are up and about stand. `pointer`: the mouse.
    pub fn update(&mut self, dt: f32, w: &World, cats: &[V2], pointer: V2) {
        if self.gone {
            return;
        }
        let dt = dt.clamp(0.0, 0.25);
        self.t += dt;
        self.age += dt;
        self.steady -= dt;
        if self.age > self.stay {
            self.leave(w);
        }
        // Whatever happens, no visit goes on for ever.
        if self.age > self.stay + 180.0 {
            self.gone = true;
            return;
        }
        let s = self.scale;
        if let Some(&c) = cats.first() {
            self.near = c;
        }
        let close = |range: f32| cats.iter().any(|c| (*c - self.pos).len() < range * s);
        let pointed = (pointer - (self.pos - v2(0.0, 6.0 * s))).len() < 12.0 * s;
        match self.species {
            Species::Hedgehog => {
                let frightened = close(HEDGEHOG_SHY) || pointed;
                self.hedgehog(dt, w, frightened);
            }
            Species::Snail => {
                let frightened = close(SNAIL_SHY) || pointed;
                self.hedgehog(dt, w, frightened);
            }
            Species::Robin => {
                let frightened = close(ROBIN_SHY) || (pointer - self.pos).len() < 30.0 * s;
                self.robin(w, frightened);
            }
            Species::Butterfly | Species::Firefly | Species::Ladybird => {
                let frightened = close(BUTTERFLY_SHY) || (pointer - self.pos).len() < 22.0 * s;
                self.butterfly(dt, w, frightened);
            }
        }
    }

    fn hedgehog(&mut self, dt: f32, w: &World, frightened: bool) {
        let s = self.scale;
        if frightened && !self.curled() {
            self.roll_up();
        }
        match self.state {
            State::Amble { to } => {
                let to = if self.leaving {
                    let (edge, ..) = floor_edge(w, self.side).unwrap_or((self.pos.x, 0.0, s));
                    edge + self.side * OFFSTAGE * s
                } else {
                    to
                };
                self.dir = if to >= self.pos.x { 1.0 } else { -1.0 };
                let step = if self.species == Species::Snail { GLIDE } else { AMBLE } * s * dt;
                if (to - self.pos.x).abs() <= step {
                    self.pos.x = to;
                    if self.leaving {
                        self.gone = true;
                    } else {
                        let len = self.rng.range(3.0, 9.0);
                        self.set(State::Sniff, len);
                    }
                } else {
                    self.pos.x += self.dir * step;
                    // It stops now and then on the way.
                    if !self.leaving && self.t > 4.0 && self.rng.chance(dt * 0.12) {
                        let len = self.rng.range(1.5, 4.0);
                        self.set(State::Sniff, len);
                    }
                }
            }
            State::Sniff => {
                if self.leaving {
                    self.set(State::Amble { to: self.pos.x }, 60.0);
                } else if self.t >= self.len {
                    let to = self.somewhere_near(w);
                    self.set(State::Amble { to }, 60.0);
                }
            }
            State::Curl => {
                // As long as someone stands there, it stays a ball.
                if frightened {
                    self.t = self.t.min(self.len - 3.0);
                } else if self.t >= self.len {
                    let len = self.rng.range(1.5, 3.5);
                    self.set(State::Peek, len);
                }
            }
            State::Peek => {
                if frightened {
                    let len = self.rng.range(5.0, 9.0);
                    self.set(State::Curl, len);
                } else if self.t >= self.len {
                    // A moment's grace, so that it can get away.
                    self.steady = 5.0;
                    let to = self.somewhere_near(w);
                    self.set(State::Amble { to }, 60.0);
                }
            }
            _ => self.set(State::Sniff, 2.0),
        }
    }

    fn somewhere_near(&mut self, w: &World) -> f32 {
        let far = if self.species == Species::Snail { 30.0 } else { 80.0 };
        let reach = self.rng.range(far / 4.0, far) * self.rng.sign() * self.scale;
        let margin = 15.0 * self.scale;
        let (mut lo, mut hi) = (w.bounds.l + margin, w.bounds.r - margin);
        if let Some(m) = w.desk.monitors.iter().find(|m| self.pos.x >= m.rect.l && self.pos.x < m.rect.r) {
            (lo, hi) = (m.rect.l + margin, m.rect.r - margin);
        }
        (self.pos.x + reach).clamp(lo, hi.max(lo))
    }

    fn robin(&mut self, w: &World, frightened: bool) {
        let s = self.scale;
        if let State::Fly { from, to, away } = self.state {
            let k = (self.t / self.len).min(1.0);
            let arc = (PI * k).sin() * (30.0 * s).min((to - from).len() * 0.4);
            self.pos = from.lerp(to, ease(k)) - v2(0.0, arc);
            if k >= 1.0 {
                if away {
                    self.gone = true;
                } else if self.leaving {
                    self.fly_away(w);
                } else {
                    let len = self.rng.range(0.8, 2.0);
                    self.set(State::Stand, len);
                }
            }
            return;
        }
        // The window under it was moved or closed.
        let footing = w.platforms.iter().any(|p| (p.y - self.pos.y).abs() < 2.0 && self.pos.x >= p.x0 - 2.0 && self.pos.x <= p.x1 + 2.0);
        if !footing {
            self.steady = 0.0;
        }
        if frightened || !footing {
            self.flee(w);
            if self.flying() {
                return;
            }
        }
        if self.leaving {
            self.fly_away(w);
            return;
        }
        if let State::Hop { from, to } = self.state {
            let k = (self.t / self.len).min(1.0);
            self.pos.x = lerp(from, to, k);
            if k >= 1.0 {
                let len = self.rng.range(0.4, 1.5);
                self.set(State::Stand, len);
            }
            return;
        }
        if self.t < self.len {
            return;
        }
        match self.rng.weighted(&[0.4, 0.3, 0.3]) {
            0 => {
                let len = self.rng.range(0.7, 2.6);
                self.set(State::Stand, len);
            }
            1 => {
                let len = self.rng.range(1.0, 2.8);
                self.set(State::Peck, len);
            }
            _ => {
                if self.rng.chance(0.3) {
                    self.dir = -self.dir;
                }
                let to = self.pos.x + self.dir * self.rng.range(5.0, 11.0) * s;
                let on = w.platforms.iter().any(|p| (p.y - self.pos.y).abs() < 2.0 && to > p.x0 + 6.0 * s && to < p.x1 - 6.0 * s);
                if on {
                    self.set(State::Hop { from: self.pos.x, to }, 0.2);
                } else {
                    self.dir = -self.dir;
                    self.set(State::Stand, 0.6);
                }
            }
        }
    }

    /// The picture of the moment.
    /// A firefly's light: on about half the time, in blinks of a second or two, never quite regular.
    fn glowing(&self) -> bool {
        (self.age * 2.1).sin() + 0.6 * (self.age * 0.7).sin() > -0.15
    }

    fn picture(&self) -> Art {
        if self.species == Species::Ladybird {
            return match self.state {
                State::Flit { .. } if (self.t * 14.0) as u32 % 2 == 0 => art::LADYBIRD_FLY_A,
                State::Flit { .. } => art::LADYBIRD_FLY_B,
                _ if self.crawling() && (self.t * 4.0) as u32 % 2 == 0 => art::LADYBIRD_B,
                _ => art::LADYBIRD_A,
            };
        }
        if self.species == Species::Firefly {
            return if self.glowing() { art::FIREFLY_GLOW } else { art::FIREFLY_DARK };
        }
        if self.species == Species::Snail {
            return match self.state {
                State::Amble { .. } if (self.t * 1.5) as u32 % 2 == 0 => art::SNAIL_CRAWL_A,
                State::Amble { .. } => art::SNAIL_CRAWL_B,
                // The feelers go up now and then, feeling about.
                State::Sniff if (self.t * 0.8).sin() > 0.0 => art::SNAIL_FEEL,
                State::Sniff => art::SNAIL_CRAWL_A,
                State::Peek => art::SNAIL_PEEK,
                _ => art::SNAIL_SHELL,
            };
        }
        match self.state {
            State::Amble { .. } if (self.t * 5.0) as u32 % 2 == 0 => art::HEDGEHOG_WALK_A,
            State::Amble { .. } => art::HEDGEHOG_WALK_B,
            // The nose goes up and down.
            State::Sniff if (self.t * 2.4).sin() + (self.t * 0.9).sin() > 0.2 => art::HEDGEHOG_SNIFF,
            State::Sniff => art::HEDGEHOG_WALK_A,
            State::Curl => art::HEDGEHOG_BALL,
            State::Peek => art::HEDGEHOG_PEEK,
            State::Fly { .. } if (self.t * 9.0) as u32 % 2 == 0 => art::ROBIN_FLY_UP,
            State::Fly { .. } => art::ROBIN_FLY_DOWN,
            State::Stand if (self.t * 1.3).sin() > 0.5 => art::ROBIN_LOOK,
            State::Stand => art::ROBIN_STAND,
            State::Peck if (self.t * 3.2) as u32 % 2 == 0 => art::ROBIN_PECK,
            State::Peck => art::ROBIN_STAND,
            State::Hop { .. } => art::ROBIN_HOP,
            // About eight wingbeats a second.
            State::Flit { .. } if (self.t * 16.0) as u32 % 2 == 0 => art::BUTTERFLY_UP,
            State::Flit { .. } => art::BUTTERFLY_DOWN,
            // In the sun the wings open and close slowly.
            State::Bask if (self.t * 1.4).sin() > -0.2 => art::BUTTERFLY_OPEN,
            State::Bask => art::BUTTERFLY_SHUT,
        }
    }

    /// Draw it; returns the picture and where its top-left corner goes.
    pub fn render(&mut self, hour: f32, room_light: bool) -> (&Image, (i32, i32)) {
        let zoom = ((self.scale / 0.45).round() as usize).clamp(2, 12);
        // A snail and a ladybird in finer pixels, so that they are not the size of a cat's head.
        let zoom = match self.species {
            Species::Snail => (zoom * 2 / 5).max(1),
            Species::Ladybird => (zoom * 3 / 5).max(1),
            _ => zoom,
        };
        let frame = art::frame(self.picture());
        let hop = match self.state {
            State::Hop { .. } => (PI * (self.t / self.len).min(1.0)).sin() * 4.0 * self.scale,
            _ => 0.0,
        };
        let mut light = Light::at(hour, !self.flying() && hop == 0.0);
        // Its own light does not dim at night.
        if !room_light || self.species == Species::Firefly {
            light.ambient = 1.0;
        }
        let (w, h, foot) = compose_lit(&frame, zoom, self.dir < 0.0, 0, light, &mut self.img.px);
        self.img.w = w;
        self.img.h = h;
        self.img_at = (self.pos.x.round() as i32 - foot.0, (self.pos.y - hop).round() as i32 - foot.1);
        (&self.img, self.img_at)
    }

    pub fn fps(&self) -> f32 {
        if self.species == Species::Ladybird && !self.flying() {
            return 8.0;
        }
        if self.species == Species::Firefly {
            // A slow drift and a slow blink.
            return 15.0;
        }
        if self.species == Species::Snail {
            // It moves a few pixels a second.
            return if matches!(self.state, State::Amble { .. }) { 8.0 } else { 4.0 };
        }
        match self.state {
            State::Fly { .. } | State::Hop { .. } | State::Flit { .. } => 30.0,
            State::Amble { .. } => 20.0,
            State::Curl => 4.0,
            _ => 10.0,
        }
    }
}

// ---- what a cat does about them ----------------------------------------------------------------

/// How far she can see one, cm.
const SEEN: f32 = 550.0;
/// Where she stops in front of a hedgehog (her paw just reaches it), cm.
const PAW_REACH: f32 = 34.0;
/// How close she creeps to a robin before she pounces, cm.
const POUNCE_FROM: f32 = 75.0;

/// What a visiting animal adds to her scores.
pub(crate) fn urges(c: &Ctx, since: &dyn Fn(Kind) -> f32) -> Option<(Kind, f32)> {
    let v = c.s.sighting?;
    // Not before it is on the screen.
    let shown = v.pos.x > c.w.bounds.l + 4.0 * c.scale() && v.pos.x < c.w.bounds.r - 4.0 * c.scale();
    if !shown || (v.pos - c.body.pos).len() / c.scale() > SEEN || c.stage() >= crate::mood::Stage::Sulking {
        return None;
    }
    match v.species {
        // Interesting, but a poke is enough for a long while.
        Species::Hedgehog => (!v.curled && since(Kind::Hedgehog) > 150.0).then_some((Kind::Hedgehog, 1.35 + c.me.curious * 0.4)),
        Species::Snail => (!v.curled && since(Kind::Snail) > 150.0).then_some((Kind::Snail, 1.25 + c.me.curious * 0.4)),
        Species::Robin => (since(Kind::Birdwatch) > 45.0).then_some((Kind::Birdwatch, 1.35 + c.me.playful * 0.4)),
        // Watched with great interest; once it has got away, a while of something else.
        Species::Butterfly => (since(Kind::Butterfly) > 60.0).then_some((Kind::Butterfly, 1.3 + c.me.playful * 0.4)),
        Species::Firefly => (since(Kind::Firefly) > 60.0).then_some((Kind::Firefly, 1.2 + c.me.playful * 0.4)),
        Species::Ladybird => (since(Kind::Ladybird) > 90.0).then_some((Kind::Ladybird, 1.2 + c.me.curious * 0.4)),
    }
}

/// Her activity for it, or `None` if there is nothing to see. `may_go`: she may walk over.
pub(crate) fn make(c: &mut Ctx, k: Kind, may_go: bool) -> Option<Box<dyn Act>> {
    let v = c.s.sighting?;
    Some(match (k, v.species) {
        (Kind::Hedgehog, Species::Hedgehog) => Box::new(Investigate::new(c.rng, may_go, Species::Hedgehog)),
        (Kind::Snail, Species::Snail) => Box::new(Investigate::new(c.rng, may_go, Species::Snail)),
        (Kind::Birdwatch, Species::Robin) => Box::new(Birdwatch::new(c.rng, may_go)),
        (Kind::Butterfly, Species::Butterfly) => Box::new(Flutterwatch::new(c.rng, may_go, Species::Butterfly)),
        (Kind::Firefly, Species::Firefly) => Box::new(Flutterwatch::new(c.rng, may_go, Species::Firefly)),
        (Kind::Ladybird, Species::Ladybird) => Box::new(Flutterwatch::new(c.rng, may_go, Species::Ladybird)),
        _ => return None,
    })
}

fn face(c: &mut Ctx, at: V2) {
    let side = if at.x >= c.body.pos.x { 1.0 } else { -1.0 };
    if side != c.body.dir {
        c.body.turn(side, true);
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Look {
    /// What is that?
    Spot,
    Go,
    Sniff,
    Pat,
    /// Ow.
    Ouch,
    Stare,
}

/// The hedgehog: she looks, walks over, sniffs, pats it, gets pricked and thinks about that.
/// The snail the same, but gently: it pulls into its shell, and she shakes the wet off her paw.
pub struct Investigate {
    species: Species,
    stage: Look,
    t: f32,
    len: f32,
    may_go: bool,
    patted: bool,
}

impl Investigate {
    pub fn new(rng: &mut Rng, may_go: bool, species: Species) -> Investigate {
        // A snail she watches for a good while first: it hardly moves.
        let len = if species == Species::Snail { rng.range(8.0, 16.0) } else { rng.range(1.8, 3.5) };
        Investigate { species, stage: Look::Spot, t: 0.0, len, may_go, patted: false }
    }

    fn next(&mut self, stage: Look, len: f32) {
        self.stage = stage;
        self.t = 0.0;
        self.len = len;
    }
}

impl Act for Investigate {
    fn kind(&self) -> Kind {
        if self.species == Species::Snail { Kind::Snail } else { Kind::Hedgehog }
    }
    fn calm(&self) -> bool {
        false
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        let snail = self.species == Species::Snail;
        let Some(v) = c.s.sighting.filter(|v| v.species == self.species) else {
            c.body.stop();
            return false;
        };
        if !c.body.on_ground() {
            return true;
        }
        self.t += c.dt;
        let s = c.scale();
        let gap = (v.pos.x - c.body.pos.x).abs() / s;
        let level = (v.pos.y - c.body.pos.y).abs() < 8.0 * s;
        c.look_screen(v.pos + v2(0.0, -5.0 * s), 0.9);
        c.d.ears = EarMode::Forward;
        c.d.arousal = 0.5;
        match self.stage {
            Look::Spot => {
                c.body.stop();
                face(c, v.pos);
                c.d.pose = Pose::sit();
                c.d.tail = TailMode::Twitch;
                if self.t > self.len {
                    if self.may_go && !v.curled {
                        self.next(Look::Go, 25.0);
                    } else {
                        // Watching from here is enough.
                        let len = c.rng.range(5.0, 11.0);
                        self.next(Look::Stare, len);
                    }
                }
            }
            Look::Go => {
                if gap <= PAW_REACH + 2.0 && level {
                    c.body.stop();
                    face(c, v.pos);
                    let len = c.rng.range(2.0, 3.5);
                    self.next(Look::Sniff, len);
                } else if self.t > self.len {
                    c.body.stop();
                    return false;
                } else {
                    let side = if c.body.pos.x < v.pos.x { -1.0 } else { 1.0 };
                    let at = v2(v.pos.x + side * PAW_REACH * s, v.pos.y);
                    let re = !c.body.busy_moving() || c.body.goal.is_some_and(|g| (g.at.x - at.x).abs() > 10.0 * s);
                    if re {
                        let Some(i) = c.w.platform_below(v2(at.x, at.y - 2.0), 4.0) else { return false };
                        let p = &c.w.platforms[i];
                        let goal = Goal { surface: p.surface, at: v2(p.clamp(at.x), p.y) };
                        // Carefully over the last stretch.
                        let gait = if gap < 80.0 { Gait::Stalk } else { Gait::Walk };
                        if !c.body.go(c.w, c.g, goal, gait) {
                            return false;
                        }
                    }
                    c.walking();
                    c.d.tail = TailMode::Low;
                }
            }
            Look::Sniff => {
                face(c, v.pos);
                let mut p = Pose::crouch();
                p.neck.x += 2.0 + (self.t * 7.0).sin() * 0.4;
                p.head_pitch = 0.35;
                c.d.pose = p;
                c.d.tail = TailMode::Low;
                if self.t > self.len {
                    self.next(Look::Pat, 1.5);
                }
            }
            Look::Pat => {
                c.d.pose = Pose::sit();
                c.d.tail = TailMode::Twitch;
                // Slowly out, and quickly back when it meets the spines.
                let reach = smooth01((self.t - 0.35) / 0.7);
                c.out.paw = Some((reach, -4.0));
                if self.t >= 1.15 && !self.patted && snail {
                    // Soft and wet: no fright, only a paw to shake.
                    self.patted = true;
                    c.out.poke = true;
                    let len = c.rng.range(1.2, 2.0);
                    self.next(Look::Ouch, len);
                } else if self.t >= 1.15 && !self.patted {
                    self.patted = true;
                    c.out.poke = true;
                    c.say(Call::Chirp, false);
                    let back = if v.pos.x >= c.body.pos.x { -1.0 } else { 1.0 };
                    if let Some(i) = c.body.platform(c.w) {
                        let x = c.w.platforms[i].clamp(c.body.pos.x + back * 22.0 * s);
                        c.body.pounce(c.w, v2(x, c.body.pos.y));
                    }
                    let len = c.rng.range(1.6, 2.4);
                    self.next(Look::Ouch, len);
                }
            }
            Look::Ouch => {
                face(c, v.pos);
                c.d.pose = Pose::sit();
                c.d.ears = if snail { EarMode::Side } else { EarMode::Flat };
                c.d.tail = if snail { TailMode::Twitch } else { TailMode::Lash };
                c.d.arousal = if snail { 0.5 } else { 0.9 };
                // Shaking the paw.
                if self.t > 0.5 {
                    c.out.paw = Some((0.45 + 0.25 * (self.t * 22.0).sin(), 2.0));
                }
                if self.t > self.len {
                    let len = c.rng.range(5.0, 9.0);
                    self.next(Look::Stare, len);
                }
            }
            Look::Stare => {
                c.body.stop();
                face(c, v.pos);
                c.d.pose = Pose::sit();
                c.d.ears = if self.patted { EarMode::Side } else { EarMode::Forward };
                c.d.tail = TailMode::Swish;
                if self.t > self.len {
                    // The pricked paw wants a lick.
                    c.out.next = Some(if self.patted {
                        Box::new(Groom::only(Bout::Paw, c.rng.range(4.0, 7.0), c.rng.sign()))
                    } else {
                        Box::new(RestAct::new(c.rng, Rest::Sit, 8.0))
                    });
                    return false;
                }
            }
        }
        true
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Stalking {
    Spot,
    Creep,
    Wiggle,
    Leap,
    /// Looking after it.
    Gaze,
}

/// The robin: she flattens herself, chatters, creeps up, wiggles, leaps, and it is gone.
pub struct Birdwatch {
    stage: Stalking,
    t: f32,
    len: f32,
    may_go: bool,
    /// Where it was last seen.
    last: V2,
}

impl Birdwatch {
    pub fn new(rng: &mut Rng, may_go: bool) -> Birdwatch {
        Birdwatch { stage: Stalking::Spot, t: 0.0, len: rng.range(2.5, 5.0), may_go, last: v2(0.0, 0.0) }
    }

    fn next(&mut self, stage: Stalking, len: f32) {
        self.stage = stage;
        self.t = 0.0;
        self.len = len;
    }
}

impl Act for Birdwatch {
    fn kind(&self) -> Kind {
        Kind::Birdwatch
    }
    fn calm(&self) -> bool {
        false
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        let v = c.s.sighting.filter(|v| v.species == Species::Robin);
        if let Some(v) = v {
            self.last = v.pos;
        } else if self.stage != Stalking::Gaze {
            let len = c.rng.range(2.0, 4.0);
            self.next(Stalking::Gaze, len);
        }
        if !c.body.on_ground() {
            return true;
        }
        if self.t == 0.0 && self.stage == Stalking::Spot {
            c.body.stop();
            face(c, self.last);
            c.say(Call::Chatter, false);
        }
        self.t += c.dt;
        let s = c.scale();
        let gap = (self.last.x - c.body.pos.x).abs() / s;
        let level = (self.last.y - c.body.pos.y).abs() < 8.0 * s;
        let flying = v.is_none_or(|v| v.flying);
        c.look_screen(self.last + v2(0.0, -4.0 * s), 1.0);
        c.d.ears = EarMode::Forward;
        c.d.tail = TailMode::Twitch;
        c.d.arousal = 0.7;
        match self.stage {
            Stalking::Spot => {
                face(c, self.last);
                c.d.pose = if flying { Pose::sit() } else { Pose::crouch() };
                if self.t > self.len {
                    if !flying && level && self.may_go {
                        self.next(Stalking::Creep, 14.0);
                    } else {
                        let len = c.rng.range(2.0, 5.0);
                        self.next(Stalking::Gaze, len);
                    }
                }
            }
            Stalking::Creep => {
                if flying || !level {
                    c.body.stop();
                    self.next(Stalking::Gaze, 3.0);
                } else if gap <= POUNCE_FROM {
                    c.body.stop();
                    let len = c.rng.range(0.9, 1.8);
                    self.next(Stalking::Wiggle, len);
                } else if self.t > self.len {
                    c.body.stop();
                    self.next(Stalking::Gaze, 3.0);
                } else {
                    let side = if c.body.pos.x < self.last.x { -1.0 } else { 1.0 };
                    if !c.body.busy_moving() {
                        let Some(i) = c.body.platform(c.w) else { return false };
                        let x = c.w.platforms[i].clamp(self.last.x + side * (POUNCE_FROM - 5.0) * s);
                        if (x - c.body.pos.x).abs() < 3.0 * s {
                            self.next(Stalking::Wiggle, 1.2);
                            return true;
                        }
                        c.body.walk_to(x, Gait::Stalk);
                    }
                    c.walking();
                    c.d.pose = Pose::crouch();
                    c.d.tail = TailMode::Low;
                }
            }
            Stalking::Wiggle => {
                face(c, self.last);
                let mut p = Pose::crouch();
                p.hip.x += (self.t * TAU * 3.4).sin() * 0.9;
                c.d.pose = p;
                if flying {
                    self.next(Stalking::Gaze, 3.0);
                } else if self.t > self.len {
                    // Off it goes, always just in time.
                    c.out.poke = true;
                    let short = self.last.x - (self.last.x - c.body.pos.x).signum() * 12.0 * s;
                    c.body.pounce(c.w, v2(short, c.body.pos.y));
                    c.needs.play = (c.needs.play - 0.1).max(0.0);
                    self.next(Stalking::Leap, 0.4);
                }
            }
            Stalking::Leap => {
                if self.t > self.len {
                    let len = c.rng.range(2.5, 4.5);
                    self.next(Stalking::Gaze, len);
                }
            }
            Stalking::Gaze => {
                c.body.stop();
                c.d.pose = Pose::sit();
                c.d.tail = TailMode::Swish;
                c.d.arousal = 0.4;
                if self.t > self.len {
                    c.out.next = Some(Box::new(RestAct::new(c.rng, Rest::Sit, 10.0)));
                    return false;
                }
            }
        }
        true
    }
}

/// The butterfly: she follows it with her eyes (and her whole head), chatters, edges closer
/// while it sits, and when it comes down within reach she sits up and bats at it. It always
/// gets away. A firefly at night and a ladybird the same way.
pub struct Flutterwatch {
    species: Species,
    stage: Fluttering,
    t: f32,
    /// Seconds altogether, and how long she keeps at it.
    age: f32,
    patience: f32,
    may_go: bool,
    swats: u32,
    last: V2,
}

#[derive(Clone, Copy, PartialEq)]
enum Fluttering {
    Watch,
    Closer,
    Swat,
    Gaze,
}

/// How high (cm over her floor) and how far to the side a butterfly may be for a swat.
const SWAT_HIGH: f32 = 45.0;
const SWAT_FAR: f32 = 30.0;

impl Flutterwatch {
    pub fn new(rng: &mut Rng, may_go: bool, species: Species) -> Flutterwatch {
        Flutterwatch { species, stage: Fluttering::Watch, t: 0.0, age: 0.0, patience: rng.range(18.0, 40.0), may_go, swats: 0, last: v2(0.0, 0.0) }
    }

    fn next(&mut self, stage: Fluttering) {
        self.stage = stage;
        self.t = 0.0;
    }
}

impl Act for Flutterwatch {
    fn kind(&self) -> Kind {
        match self.species {
            Species::Firefly => Kind::Firefly,
            Species::Ladybird => Kind::Ladybird,
            _ => Kind::Butterfly,
        }
    }
    fn calm(&self) -> bool {
        false
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        let v = c.s.sighting.filter(|v| v.species == self.species);
        if let Some(v) = v {
            self.last = v.pos;
        } else if self.stage != Fluttering::Gaze {
            self.next(Fluttering::Gaze);
        }
        if !c.body.on_ground() {
            return true;
        }
        if self.age == 0.0 {
            c.body.stop();
            face(c, self.last);
            c.say(Call::Chatter, false);
        }
        self.t += c.dt;
        self.age += c.dt;
        let s = c.scale();
        let gap = (self.last.x - c.body.pos.x).abs() / s;
        let high = (c.body.pos.y - self.last.y) / s;
        let resting = v.is_some_and(|v| !v.flying);
        c.look_screen(self.last, 1.0);
        c.d.ears = EarMode::Forward;
        c.d.tail = TailMode::Twitch;
        c.d.lids = 1.0;
        c.d.arousal = 0.7;
        if self.age > self.patience && self.stage != Fluttering::Gaze && self.stage != Fluttering::Swat {
            self.next(Fluttering::Gaze);
        }
        match self.stage {
            Fluttering::Watch => {
                c.body.stop();
                face(c, self.last);
                c.d.pose = Pose::sit();
                if gap < SWAT_FAR && (0.0..SWAT_HIGH).contains(&high) && self.swats < 3 && self.t > 0.6 {
                    self.next(Fluttering::Swat);
                } else if resting && gap > 90.0 && self.may_go && self.t > 2.0 {
                    self.next(Fluttering::Closer);
                }
            }
            Fluttering::Closer => {
                // Edges up to it while it sits, low, and stops short.
                if !resting || gap <= 60.0 || self.t > 10.0 {
                    c.body.stop();
                    self.next(Fluttering::Watch);
                } else {
                    if !c.body.busy_moving() {
                        let Some(i) = c.body.platform(c.w) else { return false };
                        let side = if c.body.pos.x < self.last.x { -1.0 } else { 1.0 };
                        let x = c.w.platforms[i].clamp(self.last.x + side * 55.0 * s);
                        if (x - c.body.pos.x).abs() < 3.0 * s {
                            self.next(Fluttering::Watch);
                            return true;
                        }
                        c.body.walk_to(x, Gait::Stalk);
                    }
                    c.walking();
                    c.d.pose = Pose::crouch();
                    c.d.tail = TailMode::Low;
                }
            }
            Fluttering::Swat => {
                // Up on her haunches, a paw up after it, once or twice.
                face(c, self.last);
                let k = (1.0 - ((self.t - 0.35) / 0.35).abs()).clamp(0.0, 1.0);
                let mut p = Pose::sit();
                crate::interact::reach_out(&mut p, k, 16.0);
                p.neck.y += 1.5 * k;
                c.d.pose = p;
                c.d.direct_legs = true;
                c.out.paw = Some((k, 10.0));
                if self.t > 0.35 && self.t - c.dt <= 0.35 {
                    self.swats += 1;
                    c.out.poke = true;
                    c.needs.play = (c.needs.play - 0.05).max(0.0);
                }
                if self.t > 0.8 {
                    self.next(Fluttering::Watch);
                }
            }
            Fluttering::Gaze => {
                c.body.stop();
                c.d.pose = Pose::sit();
                c.d.tail = TailMode::Swish;
                c.d.arousal = 0.4;
                if self.t > 3.0 {
                    c.out.next = Some(Box::new(RestAct::new(c.rng, Rest::Sit, 10.0)));
                    return false;
                }
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{Desk, Monitor, Rect, Window};

    fn world() -> World {
        let desk = Desk {
            monitors: vec![Monitor { rect: Rect::new(0.0, 0.0, 1920.0, 1080.0), work: Rect::new(0.0, 0.0, 1920.0, 1040.0), scale: 2.4 }],
            windows: vec![Window { id: 1, rect: Rect::new(300.0, 600.0, 900.0, 1040.0), foreground: false, caption: 31.0, still: 500.0 }],
        };
        World::build(&desk, 32.0)
    }

    const FAR: V2 = V2 { x: -5000.0, y: -5000.0 };

    #[test]
    fn a_snail_glides_in_slowly_hides_in_its_shell_and_comes_out_again() {
        let w = world();
        for seed in 1..6 {
            let mut s = Critter::arrive(Species::Snail, &w, v2(960.0, 1040.0), 1.0, 150.0, seed);
            let (mut t, mut seen_in, mut felt, mut fastest, mut last) = (0.0f32, false, false, 0.0f32, s.pos.x);
            while !s.gone() && t < 400.0 {
                s.update(0.1, &w, &[], FAR);
                t += 0.1;
                fastest = fastest.max((s.pos.x - last).abs() / 0.1 / s.scale);
                last = s.pos.x;
                seen_in |= s.pos.x < 1920.0 - 10.0 * s.scale;
                felt |= s.state == State::Sniff;
                assert_eq!(s.pos.y, 1040.0, "on the taskbar");
            }
            assert!(s.gone() && seen_in && felt, "seed {seed}: {t}");
            assert!(fastest <= GLIDE + 0.01, "a snail's pace: {fastest} cm/s");
            // Touched, it pulls in, stays in while someone is there, and comes out in the end.
            let mut s = Critter::arrive(Species::Snail, &w, v2(960.0, 1040.0), 1.0, 300.0, seed);
            for _ in 0..200 {
                s.update(0.1, &w, &[], FAR);
            }
            s.poke(&w);
            assert!(s.sighting().unwrap().curled);
            let cat = [s.pos + v2(-15.0 * s.scale, 0.0)];
            for _ in 0..300 {
                s.update(0.1, &w, &cat, FAR);
                assert!(s.curled(), "it stays in its shell while she is there");
            }
            let mut out = false;
            for _ in 0..300 {
                s.update(0.1, &w, &[], FAR);
                out |= !s.curled();
            }
            assert!(out);
        }
    }

    #[test]
    fn a_hedgehog_walks_in_from_the_edge_snuffles_about_and_leaves_again() {
        let w = world();
        for (seed, side) in [(1, -1.0), (2, 1.0), (3, -1.0)] {
            let mut h = Critter::arrive(Species::Hedgehog, &w, v2(960.0, 1040.0), side, 90.0, seed);
            assert!(h.pos.x < 0.0 || h.pos.x > 1920.0, "starts off the screen: {:?}", h.pos);
            let (mut inside, mut sniffed, mut t) = (0.0f32, false, 0.0);
            while !h.gone() && t < 400.0 {
                h.update(0.1, &w, &[], FAR);
                t += 0.1;
                assert_eq!(h.pos.y, 1040.0, "it stays on the taskbar");
                if h.pos.x > 0.0 && h.pos.x < 1920.0 {
                    inside += 0.1;
                }
                sniffed |= h.state == State::Sniff;
            }
            assert!(h.gone() && t > 90.0 && t < 280.0, "{t}");
            assert!(inside > 60.0 && sniffed, "{inside}");
        }
    }

    #[test]
    fn a_hedgehog_rolls_up_while_a_cat_stands_there_and_walks_on_afterwards() {
        let w = world();
        let mut h = Critter::arrive(Species::Hedgehog, &w, v2(960.0, 1040.0), -1.0, 300.0, 5);
        for _ in 0..200 {
            h.update(0.1, &w, &[], FAR);
        }
        let cat = [h.pos + v2(40.0, 0.0)];
        for _ in 0..300 {
            h.update(0.1, &w, &cat, FAR);
            assert!(h.curled(), "{:?}", h.state);
        }
        let mut walked = false;
        for _ in 0..300 {
            h.update(0.1, &w, &[], FAR);
            walked |= matches!(h.state, State::Amble { .. });
        }
        assert!(walked);
    }

    #[test]
    fn a_robin_lands_on_something_flees_a_cat_and_is_gone_in_the_end() {
        let w = world();
        for seed in 1..8 {
            let mut r = Critter::arrive(Species::Robin, &w, v2(960.0, 1040.0), 1.0, 60.0, seed);
            let mut t = 0.0;
            while r.flying() {
                r.update(0.05, &w, &[], FAR);
                t += 0.05;
                assert!(t < 5.0);
            }
            let perch = r.pos;
            assert!(w.platforms.iter().any(|p| (p.y - perch.y).abs() < 2.0 && perch.x >= p.x0 && perch.x <= p.x1), "{perch:?}");
            for _ in 0..40 {
                r.update(0.05, &w, &[], FAR);
            }
            let cat = [r.pos + v2(50.0, 0.0)];
            r.update(0.05, &w, &cat, FAR);
            assert!(r.flying(), "it takes off");
            while !r.gone() && t < 300.0 {
                r.update(0.05, &w, &[], FAR);
                t += 0.05;
            }
            assert!(r.gone() && t < 90.0, "{t}");
        }
    }

    #[test]
    fn the_pointer_shoos_them_a_hedgehog_curls_up_and_a_robin_flies_off() {
        let w = world();
        let mut h = Critter::arrive(Species::Hedgehog, &w, v2(960.0, 1040.0), -1.0, 300.0, 6);
        for _ in 0..300 {
            h.update(0.1, &w, &[], FAR);
        }
        assert!(!h.curled());
        h.update(0.1, &w, &[], h.pos + v2(5.0, -10.0));
        assert!(h.curled(), "{:?}", h.state);
        let mut r = Critter::arrive(Species::Robin, &w, v2(960.0, 1040.0), 1.0, 300.0, 6);
        for _ in 0..200 {
            r.update(0.05, &w, &[], FAR);
        }
        assert!(!r.flying());
        r.update(0.05, &w, &[], r.pos + v2(10.0, -10.0));
        assert!(r.flying());
    }

    #[test]
    fn a_butterfly_flutters_about_rests_on_something_and_is_never_caught() {
        let w = world();
        for seed in 1..8 {
            let cat = v2(960.0, 1040.0);
            let mut b = Critter::arrive(Species::Butterfly, &w, cat, if seed % 2 == 0 { 1.0 } else { -1.0 }, 90.0, seed);
            assert!(b.flying());
            let (mut t, mut rested, mut moves) = (0.0f32, 0.0f32, 0);
            let mut was_flying = true;
            while !b.gone() && t < 400.0 {
                b.update(0.05, &w, &[cat], FAR);
                t += 0.05;
                if !b.flying() {
                    rested += 0.05;
                    let p = b.pos;
                    assert!(w.platforms.iter().any(|q| (q.y - p.y).abs() < 2.0 && p.x >= q.x0 - 2.0 && p.x <= q.x1 + 2.0), "{p:?}");
                }
                moves += (was_flying != b.flying()) as u32;
                was_flying = b.flying();
                // In the air it stays up (never under the floor) and near the screen.
                assert!(b.pos.y <= 1040.5, "{:?}", b.pos);
            }
            assert!(b.gone() && t > 90.0 && t < 300.0, "seed {seed}: {t}");
            assert!(rested > 5.0 && moves >= 2, "seed {seed}: rested {rested}, {moves} changes");
        }
    }

    #[test]
    fn a_paw_or_the_pointer_sends_a_resting_butterfly_off_and_in_the_end_away() {
        let w = world();
        let cat = v2(960.0, 1040.0);
        let mut b = Critter::arrive(Species::Butterfly, &w, cat, 1.0, 600.0, 3);
        let mut t = 0.0;
        while b.flying() || t < 1.0 {
            b.update(0.05, &w, &[cat], FAR);
            t += 0.05;
            assert!(t < 200.0, "it never sat down");
        }
        b.update(0.05, &w, &[cat], b.pos + v2(5.0, -5.0));
        assert!(b.flying(), "the pointer");
        for _ in 0..3 {
            for _ in 0..60 {
                b.update(0.05, &w, &[cat], FAR);
            }
            b.poke(&w);
        }
        assert!(b.leaving(), "after four frights it has had enough");
        let mut t = 0.0;
        while !b.gone() {
            b.update(0.05, &w, &[cat], FAR);
            t += 0.05;
            assert!(t < 30.0);
        }
    }

    #[test]
    fn a_firefly_drifts_blinks_never_settles_and_goes_in_the_end() {
        let w = world();
        let cat = v2(960.0, 1040.0);
        for seed in 1..5 {
            let mut f = Critter::arrive(Species::Firefly, &w, cat, 1.0, 120.0, seed);
            let (mut t, mut lit, mut dark) = (0.0f32, 0.0f32, 0.0f32);
            while !f.gone() && t < 400.0 {
                f.update(0.1, &w, &[cat], FAR);
                t += 0.1;
                assert!(f.flying(), "it never lands");
                assert!(f.pos.y < 1040.0, "in the air");
                if f.glowing() { lit += 0.1 } else { dark += 0.1 }
            }
            assert!(f.gone() && t > 100.0, "seed {seed}: {t}");
            let share = lit / (lit + dark);
            assert!((0.3..0.75).contains(&share), "seed {seed}: lit {share}");
        }
    }

    #[test]
    fn a_ladybird_lands_crawls_about_on_what_it_sits_on_and_flies_off() {
        let w = world();
        let cat = v2(960.0, 1040.0);
        for seed in 1..5 {
            let mut b = Critter::arrive(Species::Ladybird, &w, cat, 1.0, 120.0, seed);
            let (mut t, mut sat, mut crawled, mut last) = (0.0f32, 0.0f32, 0.0f32, b.pos);
            while !b.gone() && t < 400.0 {
                b.update(0.1, &w, &[], FAR);
                t += 0.1;
                if !b.flying() {
                    sat += 0.1;
                    let p = b.pos;
                    assert!(w.platforms.iter().any(|q| (q.y - p.y).abs() < 2.0 && p.x >= q.x0 - 2.0 && p.x <= q.x1 + 2.0), "{p:?}");
                    if last.y == p.y {
                        crawled += (p.x - last.x).abs() / b.scale;
                    }
                }
                last = b.pos;
            }
            assert!(b.gone() && sat > 30.0 && crawled > 10.0, "seed {seed}: sat {sat}, crawled {crawled} cm");
        }
    }

    #[test]
    fn they_draw() {
        let w = world();
        for species in [Species::Hedgehog, Species::Robin, Species::Butterfly, Species::Snail, Species::Firefly, Species::Ladybird] {
            let mut c = Critter::arrive(species, &w, v2(960.0, 1040.0), -1.0, 60.0, 9);
            for _ in 0..50 {
                c.update(0.1, &w, &[], FAR);
                let (img, _) = c.render(12.0, false);
                assert!(img.px.chunks_exact(4).any(|p| p[3] == 255));
            }
        }
    }
}
