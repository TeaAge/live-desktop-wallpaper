//! Everything with the person: being petted (with her own limits), being picked up, eating a
//! treat, and playing with the feather, the laser dot and the ball.

use crate::anim::{EarMode, Gait, TailMode};
use crate::body::Goal;
use crate::brain::{posture, var, Act, Avoid, Bout, Ctx, Groom, Kind, Part, Recover, Rest, RestAct, Var};
use crate::math::*;
use crate::mood::Stage;
use crate::rig::{Pose, FL, FR, HL, HR};
use crate::toys::{ToyKind, BOX_HALF_H};
use crate::voice::Call;

fn current_rest(p: &Pose) -> Rest {
    if p.roll.abs() > 1.0 {
        Rest::Side
    } else if p.hip.y < 9.0 && p.shoulder.y < 10.0 {
        Rest::Loaf
    } else if p.hip.y < 11.0 {
        Rest::Sit
    } else {
        Rest::Stand
    }
}

// ---- petting ---------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum PetStage {
    Enjoy,
    Trap,
    Swat,
}

pub struct Petted {
    t: f32,
    quiet: f32,
    used: f32,
    stage: PetStage,
    st: f32,
    rest: Rest,
    v: Var,
    belly_ok: bool,
    started: bool,
    pub was_asleep: bool,
    lean: f32,
}

impl Petted {
    pub fn new(c: &mut Ctx, was_asleep: bool) -> Petted {
        let rest = current_rest(&c.anim.pose);
        let belly_ok = c.mood.affection > 55.0 && c.rng.chance(0.25 + c.me.cuddly * 0.5);
        Petted { t: 0.0, quiet: 0.0, used: 0.0, stage: PetStage::Enjoy, st: 0.0, rest, v: var(c.rng), belly_ok, started: false, was_asleep, lean: 0.0 }
    }
}

impl Act for Petted {
    fn kind(&self) -> Kind {
        Kind::Petted
    }
    fn calm(&self) -> bool {
        false
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        if !self.started {
            self.started = true;
            c.body.stop();
            if c.mood.cold_shoulder > 0 && c.stage() >= Stage::Offended {
                // Not yet: she gets up and moves away.
                c.mood.cold_shoulder -= 1;
                c.say(Call::Hmpf, false);
                c.out.next = Some(Box::new(Avoid::new()));
                return false;
            }
        }
        self.t += c.dt;
        let stroke = c.s.stroke;
        if stroke > 0.05 {
            self.quiet = 0.0;
        } else {
            self.quiet += c.dt;
        }
        let part = c.s.over.unwrap_or(Part::Back);
        let limit = c.me.tolerance * (0.5 + c.mood.affection / 100.0) * if c.stage() >= Stage::Offended { 0.6 } else { 1.0 };
        let factor = match part {
            Part::Head => 0.6,
            Part::Back => 1.0,
            Part::Rump => 1.3,
            Part::Belly => 2.5,
            Part::Tail => 4.0,
            Part::Legs => 1.5,
        };
        self.used += c.dt * stroke * factor;
        let k = self.used / limit.max(5.0);
        let mut p = posture(self.rest, &self.v);
        c.d.lids = 0.4;
        c.d.ears = EarMode::Posture;
        c.d.breath = 22.0;
        self.st += c.dt;
        match self.stage {
            PetStage::Enjoy => {
                let joy = clamp01(stroke * 1.5) * (1.0 - clamp01((k - 0.6) * 2.5));
                c.out.purr = c.out.purr.max(joy * (0.5 + c.mood.affection / 200.0));
                c.mood.petted(c.dt * stroke);
                c.needs.attention = (c.needs.attention - c.dt * stroke * 0.01).max(0.0);
                self.lean = (self.lean + (joy - self.lean) * c.dt * 2.0).clamp(0.0, 1.0);
                match part {
                    Part::Head => {
                        // Pushing her head into the hand.
                        c.look_screen(c.s.cursor, 1.0);
                        p.neck.x += self.lean * 1.5;
                        p.neck.y += self.lean * 1.0;
                        p.head_roll += self.lean * 0.35 * (c.t_wobble());
                        c.d.lids = 0.3;
                    }
                    Part::Back => {
                        p.arch += self.lean * 2.0;
                        if self.rest == Rest::Stand {
                            c.d.tail = TailMode::Up;
                        }
                    }
                    Part::Rump => {
                        if matches!(self.rest, Rest::Stand | Rest::Sit) {
                            // The “elevator butt”.
                            p = Pose::stand();
                            p.hip.y += self.lean * 3.0;
                            p.shoulder.y -= self.lean * 1.0;
                            c.d.tail = TailMode::Up;
                            self.rest = Rest::Stand;
                        }
                    }
                    Part::Belly => {
                        let lying = matches!(self.rest, Rest::Side | Rest::Curl | Rest::Belly);
                        if !lying {
                            p.arch += self.lean * 1.0;
                        } else if !self.belly_ok {
                            self.stage = PetStage::Trap;
                            self.st = 0.0;
                        } else {
                            p.paw_curl = [1.3, 1.3, 0.8, 0.8];
                            c.d.lids = 0.25;
                        }
                    }
                    Part::Tail => {
                        c.d.tail = TailMode::Lash;
                        c.d.ears = EarMode::Side;
                        c.look_screen(c.s.cursor, 0.7);
                        c.d.lids = 0.9;
                    }
                    Part::Legs => {
                        c.d.lids = 0.7;
                    }
                }
                if k > 0.7 {
                    // Warning signs: tail lashing, ears turning, a look at the hand.
                    c.d.tail = TailMode::Lash;
                    c.d.ears = EarMode::Side;
                    c.d.lids = 0.9;
                    c.look_screen(c.s.cursor, 0.9);
                    p.puff = 0.15 * (self.t * 9.0).sin().max(0.0);
                }
                if k >= 1.0 {
                    self.stage = PetStage::Swat;
                    self.st = 0.0;
                }
            }
            PetStage::Trap => {
                // Grab the hand with the front paws, kick with the hind legs.
                p = Pose::belly_up();
                let at = c.s.cursor_cat;
                for (leg, off) in [(FL, -1.5), (FR, 1.5)] {
                    p.feet[leg] = v3(at.x.clamp(5.0, 26.0), at.y.clamp(8.0, 26.0), at.z.clamp(-6.0, 6.0) + off);
                    p.paw_curl[leg] = 1.4;
                }
                let kick = (self.st * TAU * 5.0).sin();
                p.feet[HL] = v3(-2.0 + kick * 5.0, 15.0 + kick * 2.0, -4.0);
                p.feet[HR] = v3(-3.0 - kick * 5.0, 16.0 - kick * 2.0, 4.0);
                c.d.direct_legs = true;
                c.d.ears = EarMode::Flat;
                c.d.arousal = 1.0;
                c.d.lids = 1.0;
                c.look_screen(c.s.cursor, 1.0);
                p.mouth = 0.4;
                if self.st > 1.8 {
                    c.mood.annoyed(0.5, c.sens);
                    c.out.next = Some(Box::new(Recover::new(c.rng)));
                    return false;
                }
            }
            PetStage::Swat => {
                // One quick swipe at the hand (claws in), then off she goes.
                let at = c.s.cursor_cat;
                let k = (self.st / 0.3).min(1.0);
                let strike = (k * PI).sin();
                p = Pose::sit();
                p.feet[FR] = v3(8.0, 1.8, 2.6).lerp(v3(at.x.clamp(5.0, 30.0), at.y.clamp(4.0, 30.0), at.z.clamp(-8.0, 8.0)), strike);
                p.paw_curl[FR] = 0.4;
                p.foot_angle[FR] = 0.4 + strike * 1.2;
                c.d.direct_legs = true;
                c.d.ears = EarMode::Flat;
                c.d.arousal = 1.0;
                c.d.lids = 1.0;
                c.look_screen(c.s.cursor, 1.0);
                if self.st > 0.7 {
                    c.mood.annoyed(0.8, c.sens);
                    c.out.next = Some(if c.rng.chance(0.5) { Box::new(Avoid::new()) as Box<dyn Act> } else { Box::new(Groom::only(Bout::Flank, 4.0, c.rng.sign())) });
                    return false;
                }
            }
        }
        c.d.pose = p;
        if self.quiet > 2.5 && self.stage == PetStage::Enjoy {
            let len = c.rng.range(10.0, 40.0);
            c.out.next = Some(Box::new(RestAct::new(c.rng, if self.rest == Rest::Stand { Rest::Sit } else { self.rest }, len)));
            if self.was_asleep || c.needs.energy < 0.4 {
                c.out.next = Some(Box::new(crate::brain::Nap::new(c.rng, c.needs, c.me, c.mood)));
            } else if c.rng.chance(0.35) {
                c.out.next = Some(Box::new(Groom::new(c.rng, 1)));
            }
            return false;
        }
        true
    }
}

impl Ctx<'_> {
    fn t_wobble(&self) -> f32 {
        (self.s.now as f32 * 1.7).sin()
    }
}

// ---- held up ---------------------------------------------------------------------------------

pub struct Held {
    t: f32,
    released: bool,
}

impl Held {
    pub fn new() -> Held {
        Held { t: 0.0, released: false }
    }
}

impl Default for Held {
    fn default() -> Self {
        Self::new()
    }
}

impl Act for Held {
    fn kind(&self) -> Kind {
        Kind::Held
    }
    fn calm(&self) -> bool {
        false
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        self.t += c.dt;
        if c.body.held() {
            c.d.tail = TailMode::Hang;
            c.d.ears = if self.t < 1.0 { EarMode::Flat } else { EarMode::Back };
            c.d.arousal = 0.8;
            c.d.lids = 1.0;
            c.look_screen(c.s.cursor + v2(0.0, 200.0), 0.5);
            if self.t > 4.0 && ((self.t - 4.0) % 6.0) < c.dt {
                c.say(Call::MeowComplain, false);
            }
            return true;
        }
        if !self.released {
            self.released = true;
            if self.t > 6.0 {
                c.mood.annoyed(2.0, c.sens);
            }
        }
        if c.body.on_ground() {
            c.out.next = Some(Box::new(Recover::new(c.rng)));
            return false;
        }
        c.d.ears = EarMode::Back;
        true
    }
}

// ---- a treat ---------------------------------------------------------------------------------

pub struct Eat {
    toy: u32,
    t: f32,
    stage: u8,
    retry: f32,
}

impl Eat {
    pub fn new(toy: u32) -> Eat {
        Eat { toy, t: 0.0, stage: 0, retry: 0.0 }
    }
}

impl Act for Eat {
    fn kind(&self) -> Kind {
        Kind::Eat
    }
    fn calm(&self) -> bool {
        false
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        self.t += c.dt;
        if self.stage >= 2 {
            // Lick the lips, then wash the face.
            let mut p = Pose::sit();
            p.tongue = (self.t * TAU * 2.0).sin().max(0.0);
            p.mouth = 0.1;
            c.d.pose = p;
            c.d.direct_head = true;
            if self.t > 1.5 {
                c.out.next = Some(Box::new(Groom::only(Bout::Face, c.rng.range(4.0, 8.0), c.rng.sign())));
                return false;
            }
            return true;
        }
        let Some(ti) = c.toys.iter().position(|t| t.id == self.toy && t.alive) else { return false };
        let s = c.scale();
        let tp = c.toys[ti].pos;
        let resting = c.toys[ti].resting;
        match self.stage {
            0 => {
                // Notice it, go there.
                c.look_screen(tp, 0.9);
                c.d.ears = EarMode::Forward;
                c.d.tail = TailMode::Up;
                self.retry -= c.dt;
                if resting && self.retry <= 0.0 {
                    self.retry = 1.0;
                    let x = tp.x - c.body.dir * 13.0 * s;
                    if let Some(i) = c.w.platform_below(v2(tp.x, tp.y), 6.0 * s) {
                        let p = &c.w.platforms[i];
                        let side = if c.body.pos.x < tp.x { -1.0 } else { 1.0 };
                        let gx = p.clamp(tp.x + side * 13.0 * s);
                        let _ = x;
                        if (c.body.pos.x - gx).abs() < 3.0 && c.body.platform(c.w).is_some_and(|j| j == i) {
                            self.stage = 1;
                            self.t = 0.0;
                        } else if !c.body.busy_moving() || c.body.goal.is_some_and(|g| (g.at.x - gx).abs() > 6.0) {
                            c.body.go(c.w, c.g, Goal { surface: p.surface, at: v2(gx, p.y) }, Gait::Trot);
                        }
                    }
                }
                if c.body.busy_moving() {
                    c.walking();
                    c.d.tail = TailMode::Up;
                }
                if c.body.arrived {
                    c.body.arrived = false;
                }
                if self.t > 60.0 {
                    return false;
                }
            }
            1 => {
                // Sniff, then eat with the head down, crunching.
                let side = if tp.x > c.body.pos.x { 1.0 } else { -1.0 };
                if side != c.body.dir {
                    c.body.turn(side, true);
                }
                let mut p = Pose::stand();
                p.neck = v2(9.5, -0.5);
                p.head_pitch = -0.85;
                p.shoulder.y -= 1.5;
                if self.t < 1.2 {
                    p.whiskers = 0.7;
                } else {
                    let chew = (self.t * TAU * 3.2).sin();
                    p.mouth = 0.1 + 0.12 * chew.max(0.0);
                    p.head_roll = 0.25 * chew;
                    p.head_yaw = 0.2;
                    c.d.direct_head = true;
                    c.toys[ti].eaten = ((self.t - 1.2) / 3.5).min(1.0);
                    if (self.t * 3.2).fract() < c.dt * 3.2 {
                        c.say(Call::Crunch, true);
                    }
                }
                c.d.pose = p;
                c.d.lids = 0.6;
                if self.t > 4.9 {
                    c.toys[ti].alive = false;
                    self.stage = 2;
                    self.t = 0.0;
                }
            }
            _ => {
                // Lick the lips, then wash the face.
                let mut p = Pose::sit();
                p.tongue = (self.t * TAU * 2.0).sin().max(0.0);
                p.mouth = 0.1;
                c.d.pose = p;
                c.d.direct_head = true;
                if self.t > 1.5 {
                    c.out.next = Some(Box::new(Groom::only(Bout::Face, c.rng.range(4.0, 8.0), c.rng.sign())));
                    return false;
                }
            }
        }
        true
    }
}

// ---- the cardboard box ----------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum BoxStage {
    Go,
    Crouch,
    Hop,
    Sit,
    Out,
}

/// Walk to the box, hop in, sit in it with only the head showing for a while, hop out.
pub struct InBox {
    toy: u32,
    stage: BoxStage,
    t: f32,
    total: f32,
    retry: f32,
    stay: f32,
    v: Var,
    side: f32,
    jumped: bool,
}

impl InBox {
    pub fn new(toy: u32) -> InBox {
        InBox { toy, stage: BoxStage::Go, t: 0.0, total: 0.0, retry: 0.0, stay: 0.0, v: [0.0; 8], side: 1.0, jumped: false }
    }

    fn set(&mut self, st: BoxStage) {
        self.stage = st;
        self.t = 0.0;
    }
}

impl Act for InBox {
    fn kind(&self) -> Kind {
        Kind::InBox
    }
    fn calm(&self) -> bool {
        false
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        self.t += c.dt;
        self.total += c.dt;
        let Some(ti) = c.toys.iter().position(|t| t.id == self.toy && t.alive) else { return false };
        let s = c.scale();
        let tp = c.toys[ti].pos;
        let resting = c.toys[ti].resting;
        let plat = c.w.platform_below(v2(tp.x, tp.y), 6.0 * s);
        c.d.arousal = 0.5;
        match self.stage {
            BoxStage::Go => {
                c.look_screen(tp, 0.9);
                c.d.ears = EarMode::Forward;
                c.d.tail = TailMode::Up;
                if self.total > 50.0 || c.toys[ti].grabbed {
                    return false;
                }
                self.retry -= c.dt;
                if resting && self.retry <= 0.0 {
                    self.retry = 1.0;
                    if let Some(i) = plat {
                        let p = &c.w.platforms[i];
                        let side = if c.body.pos.x < tp.x { -1.0 } else { 1.0 };
                        let gx = p.clamp(tp.x + side * 25.0 * s);
                        if (c.body.pos.x - gx).abs() < 4.0 && c.body.platform(c.w) == Some(i) && !c.body.busy_moving() {
                            self.side = -side;
                            c.body.stop();
                            c.body.turn(-side, true);
                            self.set(BoxStage::Crouch);
                        } else if !c.body.busy_moving() || c.body.goal.is_some_and(|g| (g.at.x - gx).abs() > 6.0) {
                            c.body.go(c.w, c.g, Goal { surface: p.surface, at: v2(gx, p.y) }, Gait::Trot);
                        }
                    }
                }
                if c.body.busy_moving() {
                    c.walking();
                    c.d.tail = TailMode::Up;
                }
                c.body.arrived = false;
            }
            BoxStage::Crouch => {
                // Wiggle, then up and over the rim.
                let mut p = Pose::crouch();
                let wig = smooth01((self.t - 0.1) / 0.25);
                p.hip.x += (self.t * TAU * 3.4).sin() * 0.9 * wig;
                c.d.pose = p;
                c.d.tail = TailMode::Twitch;
                c.d.ears = EarMode::Forward;
                c.look_screen(tp, 1.0);
                if c.toys[ti].grabbed || !resting {
                    return false;
                }
                if self.t > 0.6 && c.body.pounce(c.w, v2(tp.x, tp.y - BOX_HALF_H * s - 6.0 * s)) {
                    self.set(BoxStage::Hop);
                }
                if self.t > 5.0 {
                    return false;
                }
            }
            BoxStage::Hop => {
                c.d.ears = EarMode::Forward;
                if c.body.on_ground() && self.t > 0.2 {
                    self.v = var(c.rng);
                    self.stay = c.rng.range(18.0, 45.0);
                    c.body.face_viewer(1.0, 0.25 * self.side);
                    self.set(BoxStage::Sit);
                }
            }
            BoxStage::Sit => {
                c.toys[ti].occupied = true;
                c.toys[ti].idle = 0.0;
                c.body.face_viewer(1.0, 0.25 * self.side);
                let mut p = posture(Rest::Sit, &self.v);
                p.head_pitch += 0.1;
                c.d.pose = p;
                c.d.ears = if (self.t * 0.37).sin() > 0.4 { EarMode::Swivel } else { EarMode::Forward };
                c.d.tail = TailMode::Posture;
                c.look_screen(c.s.cursor, 0.6);
                c.d.arousal = 0.3;
                // Content: she blinks slowly and half closes her eyes towards the end.
                c.d.lids = 0.55 * smooth01((self.t - self.stay * 0.5) / (self.stay * 0.5));
                c.mood.affection = (c.mood.affection + c.dt * 0.01).min(100.0);
                c.needs.play = (c.needs.play - c.dt / 600.0).max(0.0);
                if self.t > self.stay || c.toys[ti].grabbed || !resting {
                    self.set(BoxStage::Out);
                }
            }
            BoxStage::Out => {
                if !self.jumped {
                    c.toys[ti].occupied = true;
                    if let Some(i) = plat {
                        let p = &c.w.platforms[i];
                        let mut side = if c.rng.chance(0.5) { 1.0 } else { -1.0 };
                        if p.clamp(tp.x + side * 28.0 * s) == p.clamp(tp.x) {
                            side = -side;
                        }
                        let at = v2(p.clamp(tp.x + side * 28.0 * s), p.y);
                        c.body.turn(side, true);
                        if c.body.pounce(c.w, at) {
                            self.jumped = true;
                            self.t = 0.0;
                        }
                    } else if self.t > 2.0 {
                        return false;
                    }
                } else if c.body.on_ground() && self.t > 0.25 {
                    c.out.next = Some(Box::new(Groom::only(Bout::Face, c.rng.range(3.0, 6.0), c.rng.sign())));
                    return false;
                }
            }
        }
        true
    }
}

// ---- playing ---------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    Watch,
    Chase,
    Stalk,
    Leap,
    Swat,
    Caught,
    Carry,
    Wait,
    Sulky,
}

pub struct Play {
    pub toy: u32,
    kind: ToyKind,
    mode: Mode,
    t: f32,
    excite: f32,
    stalk_len: f32,
    replan: f32,
    swat_paw: usize,
    catches: u32,
    misses: u32,
    started: bool,
    leap_target: V2,
    total: f32,
}

impl Play {
    pub fn new(toy: u32, kind: ToyKind) -> Play {
        Play { toy, kind, mode: Mode::Watch, t: 0.0, excite: 0.4, stalk_len: 1.0, replan: 0.0, swat_paw: FR, catches: 0, misses: 0, started: false, leap_target: v2(0.0, 0.0), total: 0.0 }
    }

    fn set(&mut self, m: Mode) {
        self.mode = m;
        self.t = 0.0;
    }
}

impl Act for Play {
    fn kind(&self) -> Kind {
        Kind::Play
    }
    fn calm(&self) -> bool {
        false
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        let Some(ti) = c.toys.iter().position(|t| t.id == self.toy && t.alive) else {
            c.out.play_over = true;
            return false;
        };
        if !self.started {
            self.started = true;
            if c.mood.cold_shoulder > 0 && c.stage() >= Stage::Offended {
                c.mood.cold_shoulder -= 1;
                c.say(Call::Hmpf, false);
                self.set(Mode::Sulky);
            }
        }
        self.t += c.dt;
        self.total += c.dt;
        let s = c.scale();
        let toy = c.toys[ti].clone();
        let tp = toy.pos;
        let speed = toy.vel.len() / s;
        let dx = (tp.x - c.body.pos.x) / s;
        let height = (c.body.pos.y - tp.y) / s;
        self.excite = clamp01(self.excite + (speed / 250.0 - 0.15) * c.dt);
        c.d.arousal = 0.5 + self.excite * 0.5;
        c.out.lively = 1.0;
        if self.mode != Mode::Sulky {
            c.mood.played(c.dt, self.kind.index(), c.s.now);
            c.needs.play = (c.needs.play - c.dt / 400.0).max(0.0);
            c.needs.energy = (c.needs.energy - c.dt / 2400.0 * (0.5 + self.excite)).max(0.0);
        }
        // The session ends when the toy is left alone.
        let idle_limit = if self.kind == ToyKind::Ball { 45.0 } else { 30.0 };
        if toy.idle > idle_limit || (c.needs.energy < 0.08 && self.mode != Mode::Carry) {
            c.out.play_over = true;
            c.out.next = Some(if c.needs.energy < 0.3 { Box::new(crate::brain::Nap::new(c.rng, c.needs, c.me, c.mood)) as Box<dyn Act> } else { Box::new(Groom::new(c.rng, 1)) });
            return false;
        }
        let side = if dx >= 0.0 { 1.0 } else { -1.0 };
        let here = c.body.platform(c.w);
        let toy_plat = c.w.platform_below(v2(tp.x, tp.y - 2.0), 1e6);
        let same_level = match (here, toy_plat) {
            (Some(a), Some(b)) => a == b || (c.w.platforms[a].y - c.w.platforms[b].y).abs() < 4.0 && c.w.platforms[b].x0 <= c.body.pos.x.max(tp.x) && c.w.platforms[b].x1 >= c.body.pos.x.min(tp.x),
            _ => false,
        };
        match self.mode {
            Mode::Sulky => {
                c.d.pose = Pose::sit();
                c.d.ears = EarMode::Back;
                c.d.tail = TailMode::Swish;
                c.body.face_viewer(-1.0, -0.4 * side);
                if self.t > 5.0 {
                    c.out.play_over = true;
                    return false;
                }
            }
            Mode::Watch => {
                if c.body.on_ground() && !c.body.busy_moving() && side != c.body.dir && dx.abs() > 4.0 {
                    let via = c.rng.chance(0.7);
                    c.body.turn(side, via);
                }
                c.d.pose = if self.excite > 0.5 { Pose::crouch() } else { Pose::sit() };
                c.look_screen(tp, 0.9);
                c.d.ears = EarMode::Forward;
                c.d.tail = TailMode::Twitch;
                if !c.body.on_ground() {
                    return true;
                }
                let reachable = toy_plat.is_some();
                if self.kind == ToyKind::Ball && (toy.in_mouth || toy.pinned > 0.0) {
                    return true;
                }
                if (dx.abs() > 60.0 || !same_level) && reachable && self.t > 0.3 {
                    self.set(Mode::Chase);
                } else if dx.abs() <= 60.0 && same_level {
                    if self.kind == ToyKind::Ball {
                        if dx.abs() < 16.0 && height < 10.0 {
                            if toy.resting && c.rng.chance(c.me.fetch * 0.5) && self.t > 0.5 {
                                c.toys[ti].in_mouth = true;
                                self.set(Mode::Carry);
                            } else {
                                self.set(Mode::Swat);
                            }
                        } else if speed < 40.0 && self.t > 0.4 {
                            self.stalk_len = c.rng.range(0.3, 1.2) * (1.2 - self.excite);
                            self.set(Mode::Stalk);
                        } else if self.t > 0.3 {
                            self.set(Mode::Chase);
                        }
                    } else if height < 14.0 {
                        if self.t > 0.25 {
                            self.stalk_len = c.rng.range(0.35, 1.6) * (1.3 - self.excite);
                            self.set(Mode::Stalk);
                        }
                    } else if height < 48.0 && dx.abs() < 30.0 {
                        self.set(Mode::Swat);
                    } else if height < 115.0 && speed < 80.0 && self.t > 0.6 {
                        self.leap_target = tp;
                        self.set(Mode::Leap);
                    } else if dx.abs() > 25.0 && self.t > 1.0 {
                        // Get right below it.
                        self.set(Mode::Chase);
                    }
                }
            }
            Mode::Chase => {
                self.replan -= c.dt;
                if self.replan <= 0.0 {
                    self.replan = 0.35;
                    let lead = toy.vel * 0.25;
                    let at = tp + lead;
                    if let Some(i) = c.w.platform_below(v2(at.x, at.y - 2.0), 1e6) {
                        let p = &c.w.platforms[i];
                        let stop = if self.kind == ToyKind::Ball { 9.0 } else { 22.0 };
                        let gx = p.clamp(at.x - side * stop * s);
                        let far = (gx - c.body.pos.x).abs() / s;
                        let gait = if far > 120.0 || speed > 150.0 { Gait::Run } else { Gait::Trot };
                        if c.body.goal.is_none_or(|g| (g.at.x - gx).abs() > 8.0 * s || g.surface != p.surface) && c.body.on_ground() {
                            c.body.go(c.w, c.g, Goal { surface: p.surface, at: v2(gx, p.y) }, gait);
                        }
                    }
                }
                c.walking();
                c.look_screen(tp, 0.7);
                c.d.ears = EarMode::Forward;
                if c.body.arrived || (!c.body.busy_moving() && c.body.on_ground() && self.t > 0.3) {
                    c.body.arrived = false;
                    self.set(Mode::Watch);
                }
                if self.t > 15.0 {
                    c.body.stop();
                    self.set(Mode::Watch);
                }
            }
            Mode::Stalk => {
                // Low, rear wiggling, then the pounce.
                let mut p = Pose::crouch();
                let wig = smooth01((self.t - 0.2) / 0.25);
                p.hip.x += (self.t * TAU * 3.4).sin() * 0.9 * wig;
                p.hip.y += 0.8 * wig;
                c.d.pose = p;
                c.d.tail = TailMode::Twitch;
                c.d.ears = EarMode::Forward;
                c.d.arousal = 1.0;
                c.look_screen(tp, 1.0);
                if self.t > self.stalk_len {
                    let at = tp + toy.vel * 0.15;
                    if c.body.pounce(c.w, at) {
                        if c.rng.chance(0.25) {
                            c.say(Call::Chirp, true);
                        }
                        self.leap_target = at;
                        self.set(Mode::Leap);
                    } else {
                        self.set(Mode::Watch);
                    }
                }
            }
            Mode::Leap => {
                if self.t < 0.05 && c.body.on_ground() {
                    // Leap straight up at something above.
                    if !c.body.pounce(c.w, self.leap_target) {
                        self.set(Mode::Watch);
                        return true;
                    }
                }
                c.look_screen(tp, 1.0);
                c.d.ears = EarMode::Forward;
                if c.body.on_ground() && self.t > 0.15 {
                    // Did she get it?
                    let paws = c.body.pos + v2(c.body.dir * 14.0 * s, -4.0 * s);
                    let near = (tp - paws).len() / s;
                    let lucky = match self.kind {
                        ToyKind::Laser => near < 14.0 && c.rng.chance(0.55),
                        ToyKind::Feather => near < 16.0,
                        ToyKind::Mouse => near < 14.0,
                        _ => near < 12.0,
                    };
                    if lucky {
                        self.catches += 1;
                        match self.kind {
                            ToyKind::Feather | ToyKind::Ball => c.toys[ti].pinned = c.rng.range(1.0, 2.2),
                            // The mouse freezes for a while before it dares to run again.
                            ToyKind::Mouse => c.toys[ti].stun = c.rng.range(3.0, 5.5),
                            _ => {}
                        }
                        self.set(Mode::Caught);
                    } else {
                        self.misses += 1;
                        self.set(Mode::Watch);
                    }
                }
            }
            Mode::Swat => {
                // Up on the hind legs (or just a paw) batting at it.
                let at = c.s.cursor_cat;
                let _ = at;
                let pl = c.body.placement(c.w);
                let r = crate::model::view_rot(&pl);
                let tc = crate::model::unproject(&pl, &r, tp, 0.0);
                let high = height > 14.0;
                let mut p = if high { Pose::rear_up() } else { Pose::crouch() };
                let cyc = 0.38;
                let k = (self.t % cyc) / cyc;
                if (self.t - c.dt) % cyc > self.t % cyc {
                    self.swat_paw = if self.swat_paw == FL { FR } else { FL };
                }
                let strike = (k * PI).sin();
                let paw = self.swat_paw;
                let rest = p.feet[paw];
                let reach = v3(tc.x.clamp(4.0, 30.0), tc.y.clamp(2.0, 46.0), rest.z);
                p.feet[paw] = rest.lerp(reach, strike);
                p.paw_curl[paw] = 0.3 + strike * 0.5;
                p.foot_angle[paw] = 0.6 + strike * 0.9;
                c.d.pose = p;
                c.d.direct_legs = true;
                c.d.ears = EarMode::Forward;
                c.look_screen(tp, 1.0);
                // Hit?
                if strike > 0.9 && (reach - tc).len() < 7.0 {
                    let imp = v2(c.body.dir * c.rng.range(80.0, 260.0), -c.rng.range(30.0, 220.0)) * s;
                    c.toys[ti].hit(imp);
                    self.excite = (self.excite + 0.15).min(1.0);
                }
                if self.t > c.rng.range(1.2, 2.4) || dx.abs() > 32.0 || (!high && self.kind != ToyKind::Ball && height < 10.0) {
                    self.set(Mode::Watch);
                }
            }
            Mode::Caught => {
                // Got it: hold it down, bite, a few rabbit kicks or a look under the paws.
                let mut p = Pose::crouch();
                p.neck = v2(9.5, 2.5);
                p.head_pitch = -0.7;
                if self.kind == ToyKind::Laser {
                    // Where did it go? Lift a paw and look.
                    let lift = smooth01((self.t - 0.6) / 0.4);
                    p.feet[FR].y += lift * 5.0;
                    p.feet[FR].x -= lift * 2.0;
                    p.head_pitch = -0.9;
                    c.d.ears = EarMode::Forward;
                } else {
                    let kick = (self.t * TAU * 4.5).sin() * smooth01((self.t - 0.4) / 0.2);
                    p.feet[HL].x -= kick * 2.0;
                    p.feet[HR].x += kick * 2.0;
                    p.mouth = 0.25;
                    c.d.ears = EarMode::Back;
                }
                c.d.pose = p;
                c.d.direct_legs = true;
                if self.t > 1.8 || (self.kind != ToyKind::Laser && c.toys[ti].pinned <= 0.0 && self.t > 0.5) {
                    if self.kind == ToyKind::Ball && c.rng.chance(c.me.fetch) {
                        c.toys[ti].in_mouth = true;
                        c.toys[ti].pinned = 0.0;
                        self.set(Mode::Carry);
                    } else {
                        c.toys[ti].pinned = 0.0;
                        self.set(Mode::Watch);
                    }
                }
            }
            Mode::Carry => {
                // Bring it back near the pointer and drop it.
                if self.t < 0.05 {
                    if let Some(i) = c.w.platform_below(v2(c.s.cursor.x, c.s.cursor.y - 2.0), 1e6) {
                        let p = &c.w.platforms[i];
                        let gx = p.clamp(c.s.cursor.x + c.rng.range(-30.0, 30.0) * s);
                        c.body.go(c.w, c.g, Goal { surface: p.surface, at: v2(gx, p.y) }, Gait::Trot);
                    }
                }
                c.walking();
                c.d.tail = TailMode::Up;
                if (c.body.arrived || !c.body.busy_moving()) && self.t > 0.3 || self.t > 20.0 {
                    c.body.arrived = false;
                    c.body.stop();
                    c.toys[ti].in_mouth = false;
                    c.toys[ti].vel = v2(c.body.dir * 30.0 * s, 0.0);
                    c.toys[ti].idle = 0.0;
                    self.set(Mode::Wait);
                }
            }
            Mode::Wait => {
                // Sit and look up: throw it again!
                c.body.face_viewer(1.0, 0.3 * side);
                c.d.pose = Pose::sit();
                c.look_screen(c.s.cursor, 0.9);
                c.d.tail = TailMode::Up;
                c.d.ears = EarMode::Forward;
                if (self.t % 9.0) < c.dt && self.t > 1.0 {
                    c.say(Call::MeowAsk, true);
                }
                if speed > 40.0 || toy.grabbed {
                    self.set(Mode::Watch);
                }
            }
        }
        // Laser: chasing a dot that is never caught is frustrating.
        if self.kind == ToyKind::Laser && self.total > 120.0 && self.catches == 0 && c.rng.chance(c.dt * 0.02) {
            c.d.tail = TailMode::Lash;
        }
        true
    }
}
