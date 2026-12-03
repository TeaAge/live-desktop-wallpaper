//! Five more things a cat does, each clearly unlike the rest, each different every time:
//!
//! - **Tail chase** ([`Kind::TailChase`]): round and round after her own tail, sometimes
//!   caught, then a dizzy sit.
//! - **Roll over** ([`Kind::Roll`]): flops onto her side, rolls onto her back, squirms and
//!   kicks, then gets up again.
//! - **Spook** ([`Kind::Spook`]): out of nowhere (or at a window that just appeared) a freeze,
//!   a sideways hop with an arched back and a bottle-brush tail, and then she acts as if
//!   nothing had happened and washes.
//! - **Shake** ([`Kind::Shake`]): a head shake, a body shake, a sneeze, a lick of the nose, one
//!   or a few of them in a row.
//! - **Lookout** ([`Kind::Lookout`]): up on the hind legs like a meerkat, paws tucked, looking
//!   around.
//!
//! They fit into the mood-driven choice like everything else ([`urges`]): the playful and
//! energetic spin, the relaxed and affectionate roll, the timid spook, the curious stand up.
//! Duration, side, speed and intensity are rolled for every performance.

use crate::anim::{EarMode, TailMode};
use crate::brain::{posture, var, Act, Ctx, Groom, Kind, Rest, RestAct, User, Var};
use crate::math::*;
use crate::mood::Stage;
use crate::rig::{Ear, Pose, FL, FR, HL, HR};
use crate::rng::Rng;
use crate::voice::Call;

/// What these add to her scores. `since` is how long ago she last did each.
pub fn urges(c: &Ctx, since: &dyn Fn(Kind) -> f32) -> Vec<(Kind, f32)> {
    let n = &*c.needs;
    let me = c.me;
    let s = c.s;
    let work = s.user == User::Working;
    let fine = c.stage() == Stage::Fine;
    let mut v = Vec::new();
    if n.play > 0.5 && n.energy > 0.5 && !work && since(Kind::TailChase) > 2.5 * 3600.0 {
        v.push((Kind::TailChase, 0.3 + n.play * 0.3 + me.playful * 0.3));
    }
    if fine && c.mood.affection > 35.0 && n.energy > 0.3 && !work && since(Kind::Roll) > 1.5 * 3600.0 {
        v.push((Kind::Roll, 0.25 + me.cuddly * 0.35 + c.mood.affection / 100.0 * 0.2 + n.play * 0.15));
    }
    // A window that just appeared nearby, for a timid cat; and now and then for no reason.
    if s.user != User::Away && since(Kind::Spook) > 3.0 * 3600.0 {
        let news = if s.news.is_some() { 0.5 } else { 0.0 };
        v.push((Kind::Spook, 0.18 + news * (1.0 - me.bold * 0.6) + (1.0 - me.bold) * 0.1));
    }
    if since(Kind::Shake) > 1500.0 {
        v.push((Kind::Shake, 0.25 + n.groom * 0.2));
    }
    if since(Kind::Lookout) > 1800.0 {
        v.push((Kind::Lookout, 0.22 + n.explore * 0.3 + me.curious * 0.25 + if s.news.is_some() { 0.3 } else { 0.0 }));
    }
    v
}

/// Her act for one of these kinds.
pub fn make(c: &mut Ctx, k: Kind) -> Option<Box<dyn Act>> {
    Some(match k {
        Kind::TailChase => Box::new(TailChase::new(c.rng, c.needs.energy)),
        Kind::Roll => Box::new(Roll::new(c.rng, c.needs.play, c.mood.affection)),
        Kind::Spook => {
            let away = Spook::away_from(c);
            Box::new(Spook::new(c.rng, away))
        }
        Kind::Shake => Box::new(Shake::new(c.rng)),
        Kind::Lookout => Box::new(Lookout::new(c.rng)),
        _ => return None,
    })
}

fn wash_or_rest(c: &mut Ctx) -> Box<dyn Act> {
    if c.rng.chance(0.65) {
        Box::new(Groom::new(c.rng, 1))
    } else {
        let kind = RestAct::pick(c.rng, c.needs);
        let len = c.rng.range(8.0, 30.0);
        Box::new(RestAct::new(c.rng, kind, len))
    }
}

// ---- chasing her own tail ---------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum Chase {
    Spin,
    Dizzy,
}

pub struct TailChase {
    stage: Chase,
    t: f32,
    len: f32,
    /// +1 / −1: which way round.
    dir: f32,
    /// Peak turning speed, radians per second.
    rate: f32,
    started: bool,
    v: Var,
}

impl TailChase {
    pub fn new(rng: &mut Rng, energy: f32) -> TailChase {
        TailChase {
            stage: Chase::Spin,
            t: 0.0,
            len: rng.range(3.5, 7.0) * (0.7 + energy * 0.5),
            dir: if rng.chance(0.5) { 1.0 } else { -1.0 },
            rate: rng.range(4.5, 7.5),
            started: false,
            v: var(rng),
        }
    }
}

impl Act for TailChase {
    fn kind(&self) -> Kind {
        Kind::TailChase
    }
    fn calm(&self) -> bool {
        false
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        if !self.started {
            self.started = true;
            c.body.stop();
        }
        self.t += c.dt;
        match self.stage {
            Chase::Spin => {
                // Faster and faster, then a snap at the tail.
                let ramp = smooth01(self.t / 1.2) * smooth01((self.len - self.t) / 0.8 + 0.3);
                c.body.spin(self.dir * self.rate * ramp, c.dt);
                let mut p = Pose::crouch();
                p.hip.y += 3.0;
                p.shoulder.y += 3.0;
                // Head round to the tail, the spine curved after it, the tail curled to meet it.
                p.bend = 0.75 * self.dir;
                p.head_yaw = 1.1 * self.dir;
                p.head_pitch = -0.35;
                p.neck = v2(6.0, 6.0);
                p.tail_wrap = 0.35 * self.dir;
                p.tail_curve = 0.3;
                p.tail_lift = 0.1;
                p.tail_tip = 0.5;
                // The paws shuffle on the spot.
                let ph = self.t * 9.0;
                for (leg, off) in [(FL, 0.0), (HR, 0.0), (FR, PI), (HL, PI)] {
                    let lift = (ph + off).sin().max(0.0);
                    p.feet[leg].y = 1.8 + lift * 2.2;
                }
                c.d.pose = p;
                c.d.direct_legs = true;
                c.d.ears = EarMode::Back;
                c.d.tail = TailMode::Posture;
                c.d.arousal = 1.0;
                c.out.lively = 1.0;
                if self.t > self.len {
                    self.stage = Chase::Dizzy;
                    self.t = 0.0;
                    c.body.face_dir();
                    if c.rng.chance(0.5) {
                        c.say(Call::Chirp, true);
                    }
                }
            }
            Chase::Dizzy => {
                // Sits down hard and wobbles her head, as if nothing had happened.
                let k = (1.0 - self.t / 3.0).max(0.0);
                c.d.pose = posture(Rest::Sit, &self.v);
                c.d.pose.head_roll += (self.t * 5.0).sin() * 0.35 * k;
                c.d.pose.head_yaw += (self.t * 3.3).sin() * 0.4 * k;
                c.d.direct_head = k > 0.2;
                c.d.ears = EarMode::Swivel;
                c.d.lids = 0.7;
                if self.t > 3.2 {
                    c.out.next = Some(wash_or_rest(c));
                    return false;
                }
            }
        }
        true
    }
}

// ---- rolling over -----------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum RollStage {
    Down,
    Over,
    Squirm,
    Back,
    Up,
}

pub struct Roll {
    stage: RollStage,
    t: f32,
    /// Which side she goes down on (+1 / −1).
    side: f32,
    squirm: f32,
    /// How much she kicks (playful cats kick).
    kick: f32,
    /// Turned towards the viewer, belly and paws showing, or seen from the side.
    to_viewer: bool,
    started: bool,
}

impl Roll {
    pub fn new(rng: &mut Rng, play: f32, affection: f32) -> Roll {
        Roll {
            stage: RollStage::Down,
            t: 0.0,
            side: if rng.chance(0.5) { 1.0 } else { -1.0 },
            squirm: rng.range(3.0, 7.0) + affection / 100.0 * 4.0,
            kick: clamp01(play * 0.8 + rng.range(0.0, 0.4)),
            to_viewer: rng.chance(0.65),
            started: false,
        }
    }

    fn pose(&self, a: &Pose) -> Pose {
        if self.side < 0.0 {
            a.mirrored()
        } else {
            *a
        }
    }
}

impl Act for Roll {
    fn kind(&self) -> Kind {
        Kind::Roll
    }
    fn calm(&self) -> bool {
        matches!(self.stage, RollStage::Squirm)
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        if !self.started {
            self.started = true;
            c.body.stop();
            c.say(Call::Trill, false);
            if self.to_viewer {
                c.body.face_viewer(1.0, 0.95 * self.side);
            }
        }
        self.t += c.dt;
        let (stand, side, belly) = (Pose::stand(), self.pose(&Pose::side()), self.pose(&Pose::belly_up()));
        c.d.ears = EarMode::Swivel;
        match self.stage {
            RollStage::Down => {
                // A little crouch first, then down on the side.
                let k = smooth01(self.t / 1.3);
                c.d.pose = stand.lerp(&Pose::crouch(), smooth01(self.t / 0.5)).lerp(&side, k * k);
                c.d.settle = 0.7;
                if self.t > 1.5 {
                    self.stage = RollStage::Over;
                    self.t = 0.0;
                }
            }
            RollStage::Over => {
                c.d.pose = side.lerp(&belly, smooth01(self.t / 0.9));
                c.d.settle = 0.7;
                c.d.lids = 0.8;
                if self.t > 1.0 {
                    self.stage = RollStage::Squirm;
                    self.t = 0.0;
                }
            }
            RollStage::Squirm => {
                // On her back: wriggling from side to side, paws kicking, looking at whoever is there.
                let ph = self.t * 3.2;
                let mut p = belly;
                p.roll += (ph).sin() * 0.28 * self.side;
                p.head_roll += (ph * 0.7).sin() * 0.25;
                let kick = (self.t * 9.0).sin();
                p.feet[HL].y += kick * 5.0 * self.kick;
                p.feet[HR].y -= kick * 5.0 * self.kick;
                p.feet[FL].y += (ph * 1.3).sin() * 2.5;
                p.feet[FR].y += (ph * 1.3 + 1.0).sin() * 2.5;
                p.tail_wrap = (ph * 0.8).sin() * 0.3;
                c.d.pose = p;
                c.d.direct_legs = self.kick > 0.5;
                c.d.lids = 0.75;
                c.d.arousal = 0.3 + self.kick * 0.4;
                c.out.purr = 0.4;
                if c.s.cursor_dist < 300.0 && c.s.user != User::Working {
                    c.look_screen(c.s.cursor, 0.5);
                }
                if self.t > self.squirm {
                    self.stage = RollStage::Back;
                    self.t = 0.0;
                }
            }
            RollStage::Back => {
                c.d.pose = belly.lerp(&side, smooth01(self.t / 0.9));
                c.d.settle = 0.7;
                if self.t > 1.0 {
                    self.stage = RollStage::Up;
                    self.t = 0.0;
                }
            }
            RollStage::Up => {
                c.d.pose = side.lerp(&stand, smooth01(self.t / 1.2));
                c.d.settle = 0.8;
                if self.t > 1.4 {
                    c.body.face_dir();
                    if c.rng.chance(0.4) {
                        c.anim.yawn();
                    }
                    c.out.next = Some(wash_or_rest(c));
                    return false;
                }
            }
        }
        true
    }
}

// ---- a fright out of nowhere --------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum SpookStage {
    Freeze,
    Hop,
    Tense,
}

pub struct Spook {
    stage: SpookStage,
    t: f32,
    freeze: f32,
    tense: f32,
    /// Which way she looks and hops: away from what scared her, if there is something.
    away: f32,
    hop: f32,
    started: bool,
}

impl Spook {
    /// Which way to hop: away from a window that just appeared, if there is one.
    pub fn away_from(c: &Ctx) -> Option<f32> {
        c.s.news.map(|(_, at)| if at.x >= c.body.pos.x { -1.0 } else { 1.0 })
    }

    pub fn new(rng: &mut Rng, away: Option<f32>) -> Spook {
        let away = away.unwrap_or(if rng.chance(0.5) { 1.0 } else { -1.0 });
        Spook { stage: SpookStage::Freeze, t: 0.0, freeze: rng.range(0.25, 0.6), tense: rng.range(1.0, 2.0), away, hop: rng.range(25.0, 55.0), started: false }
    }
}

impl Act for Spook {
    fn kind(&self) -> Kind {
        Kind::Spook
    }
    fn calm(&self) -> bool {
        false
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        if !self.started {
            self.started = true;
            c.body.stop();
        }
        c.d.arousal = 1.0;
        match self.stage {
            SpookStage::Freeze => {
                self.t += c.dt;
                // Frozen, ears and eyes wide, looking at the thing.
                let k = smooth01(self.t / self.freeze.max(0.1));
                c.d.pose = Pose::stand().lerp(&Pose::scared(), k * 0.5);
                c.d.settle = 0.25;
                c.d.ears = EarMode::Forward;
                c.d.look = Some(v3(60.0, 5.0, -self.away * 40.0));
                if self.t > self.freeze && c.body.on_ground() {
                    self.stage = SpookStage::Hop;
                    self.t = 0.0;
                    let s = c.scale();
                    let at = c.body.pos + v2(self.away * self.hop * s, 0.0);
                    c.body.pounce(c.w, at);
                }
            }
            SpookStage::Hop => {
                self.t += c.dt;
                // Arched, fur on end, tail like a bottle brush, all the way down.
                c.d.pose = Pose::scared();
                c.d.settle = 0.2;
                c.d.ears = EarMode::Flat;
                if c.body.on_ground() && self.t > 0.15 {
                    self.stage = SpookStage::Tense;
                    self.t = 0.0;
                }
                if self.t > 3.0 {
                    return false;
                }
            }
            SpookStage::Tense => {
                self.t += c.dt;
                // Still on edge, then slowly down again; looks at the thing, not at us.
                let k = smooth01(1.0 - self.t / self.tense);
                c.d.pose = Pose::stand().lerp(&Pose::scared(), k);
                c.d.settle = 0.5;
                c.d.ears = if k > 0.4 { EarMode::Side } else { EarMode::Swivel };
                c.d.look = Some(v3(50.0, 8.0, self.away * -45.0 * (self.t * 1.7).sin()));
                if self.t > self.tense + 0.8 {
                    // "I meant to do that." She washes.
                    c.out.next = Some(Box::new(Groom::new(c.rng, 1)));
                    return false;
                }
            }
        }
        true
    }
}

// ---- shaking, sneezing, licking her nose ---------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum Fidget {
    Head,
    Body,
    Sneeze,
    Nose,
}

pub struct Shake {
    seq: Vec<(Fidget, f32)>,
    i: usize,
    t: f32,
    /// Sitting or standing for it.
    sit: bool,
    v: Var,
    /// Turned to the viewer (head and ears show best), and by how much to the side.
    to_viewer: Option<f32>,
    started: bool,
}

impl Shake {
    pub fn new(rng: &mut Rng) -> Shake {
        let mut seq = Vec::new();
        for _ in 0..1 + rng.below(3) {
            let f = [Fidget::Head, Fidget::Body, Fidget::Sneeze, Fidget::Nose][rng.weighted(&[3.0, 2.0, 1.5, 2.0])];
            let len = match f {
                Fidget::Head => rng.range(0.9, 1.6),
                Fidget::Body => rng.range(0.8, 1.2),
                Fidget::Sneeze => rng.range(1.6, 2.2),
                Fidget::Nose => rng.range(1.6, 2.8),
            };
            seq.push((f, len));
            // A sneeze is often followed by a shake of the head.
            if f == Fidget::Sneeze && rng.chance(0.6) {
                seq.push((Fidget::Head, rng.range(0.8, 1.3)));
            }
        }
        Shake { seq, i: 0, t: 0.0, sit: rng.chance(0.55), v: var(rng), to_viewer: if rng.chance(0.5) { Some(rng.range(-0.8, 0.8)) } else { None }, started: false }
    }
}

impl Act for Shake {
    fn kind(&self) -> Kind {
        Kind::Shake
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        if !self.started {
            self.started = true;
            c.body.stop();
            if let Some(side) = self.to_viewer {
                c.body.face_viewer(1.0, side);
            }
        }
        let Some(&(f, len)) = self.seq.get(self.i) else {
            if self.to_viewer.is_some() {
                c.body.face_dir();
            }
            let len = c.rng.range(8.0, 25.0);
            c.out.next = Some(Box::new(RestAct::new(c.rng, if self.sit { Rest::Sit } else { Rest::Stand }, len)));
            return false;
        };
        self.t += c.dt;
        let k = self.t / len;
        let env = (k * PI).sin().max(0.0);
        let mut p = if self.sit { posture(Rest::Sit, &self.v) } else { Pose::stand() };
        match f {
            Fidget::Head => {
                // Quick left-right, ears flapping.
                let sh = (self.t * TAU * 6.5).sin() * env;
                p.head_roll += sh * 0.7;
                p.head_yaw += (self.t * TAU * 6.5 + 1.2).sin() * env * 0.6;
                p.ears[0].turn += sh.abs() * 0.9;
                p.ears[1].turn += sh.abs() * 0.9;
                p.eyes = [0.4, 0.4];
                c.d.direct_head = true;
            }
            Fidget::Body => {
                // The whole body, front to back, tail whipping.
                let sh = (self.t * TAU * 7.5).sin() * env;
                p.bend += sh * 0.1;
                p.head_roll += sh * 0.35;
                p.head_yaw += sh * 0.2;
                p.hip.x += sh * 0.8;
                p.tail_wrap += sh * 0.4;
                p.ears[0].turn += sh.abs();
                p.ears[1].turn += sh.abs();
                p.eyes = [0.3, 0.3];
                c.d.direct_head = true;
            }
            Fidget::Sneeze => {
                // Head up, eyes narrowing, then a sudden dip, mouth open, eyes shut.
                let up = smooth01(k / 0.55);
                let dip = if k > 0.55 { smooth01((k - 0.55) / 0.08) * (1.0 - smooth01((k - 0.7) / 0.3)) } else { 0.0 };
                p.head_pitch += 0.45 * up * (1.0 - dip) - 0.7 * dip;
                p.neck.y += 1.5 * up * (1.0 - dip) - 2.0 * dip;
                p.eyes = [1.0 - 0.7 * up.max(dip), 1.0 - 0.7 * up.max(dip)];
                p.mouth = 0.25 * up * (1.0 - dip) + 0.5 * dip;
                p.whiskers = 0.5 * up;
                p.ears[0].flat += dip * 0.6;
                p.ears[1].flat += dip * 0.6;
                p.arch += dip * 0.6;
                c.d.direct_head = dip > 0.1;
                if k > 0.55 && k - c.dt / len <= 0.55 {
                    // Not a sound the cat makes in earnest, but a tiny huff.
                    c.say(Call::Hmpf, false);
                }
            }
            Fidget::Nose => {
                // Down with the head, the tongue out and in twice.
                let pulse = ((k * 2.0) * PI).sin().max(0.0).powf(1.5);
                p.head_pitch -= 0.25 * env;
                p.neck.y -= 0.8 * env;
                p.tongue = pulse * env.sqrt();
                p.mouth = 0.12 * pulse;
                p.eyes = [0.45, 0.45];
                c.d.direct_head = true;
            }
        }
        c.d.pose = p;
        c.d.ears = EarMode::Posture;
        if self.t > len {
            self.i += 1;
            self.t = 0.0;
        }
        true
    }
}

// ---- up on the hind legs --------------------------------------------------------------------------

/// Standing tall on the hind legs, front paws tucked against the chest: the meerkat.
pub fn lookout_pose() -> Pose {
    let mut p = Pose::rear_up();
    p.shoulder = v2(-2.0, 36.0);
    p.neck = v2(5.0, 9.5);
    p.head_pitch = 0.05;
    p.arch = 0.4;
    p.feet[FL] = v3(8.5, 24.5, -2.8);
    p.feet[FR] = v3(8.0, 24.0, 2.8);
    p.foot_angle[FL] = 0.5;
    p.foot_angle[FR] = 0.5;
    p.paw_curl[FL] = 1.2;
    p.paw_curl[FR] = 1.2;
    p.tail_lift = -0.6;
    p.pupil = 0.7;
    p.whiskers = 0.4;
    p.ears = [Ear { turn: -0.1, flat: 0.0, tilt: 0.1 }; 2];
    p
}

pub struct Lookout {
    t: f32,
    len: f32,
    started: bool,
    sweep: f32,
    phase: f32,
}

impl Lookout {
    pub fn new(rng: &mut Rng) -> Lookout {
        Lookout { t: 0.0, len: rng.range(4.5, 10.0), started: false, sweep: rng.range(0.6, 1.4), phase: rng.range(0.0, TAU) }
    }
}

impl Act for Lookout {
    fn kind(&self) -> Kind {
        Kind::Lookout
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        if !self.started {
            self.started = true;
            c.body.stop();
        }
        self.t += c.dt;
        // Up, hold, down.
        let up = smooth01(self.t / 0.9) * smooth01((self.len - self.t) / 0.9);
        let mut p = Pose::stand().lerp(&lookout_pose(), up);
        // A slow look around, the head leading, now and then a pause.
        let sw = (self.t * self.sweep + self.phase).sin();
        p.head_yaw += sw * 0.7 * up;
        p.head_pitch += (self.t * 0.7).sin() * 0.1 * up;
        p.ears[0].turn += (self.t * 1.3).sin().abs() * 0.4 * up;
        c.d.pose = p;
        c.d.settle = 0.6;
        c.d.ears = EarMode::Swivel;
        c.d.arousal = 0.4;
        c.d.lids = 1.0;
        if c.s.cursor_speed > 25.0 && c.s.cursor_dist < 300.0 {
            c.look_screen(c.s.cursor, 0.8);
        }
        if self.t > self.len {
            let len = c.rng.range(8.0, 25.0);
            c.out.next = Some(if c.rng.chance(0.3) { Box::new(Groom::new(c.rng, 1)) } else { Box::new(RestAct::new(c.rng, Rest::Sit, len)) });
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::{Cat, Input, Settings};
    use crate::world::{Desk, Monitor, Rect};

    const NOW: f64 = 1_700_000_000.0;
    const NEW: [Kind; 5] = [Kind::TailChase, Kind::Roll, Kind::Spook, Kind::Shake, Kind::Lookout];

    fn desk() -> Desk {
        Desk { monitors: vec![Monitor { rect: Rect::new(0.0, 0.0, 1920.0, 1080.0), work: Rect::new(0.0, 0.0, 1920.0, 1040.0), scale: 2.4 }], windows: vec![] }
    }

    fn input() -> Input {
        Input { now: NOW, hour: 15.0, day: 1, cursor: v2(1850.0, 30.0), keys: 1e4, idle: 5.0, ..Default::default() }
    }

    #[test]
    fn every_one_can_be_asked_for_runs_its_course_and_ends_on_the_ground() {
        for kind in NEW {
            let mut lengths = Vec::new();
            for seed in 1..=4 {
                let mut cat = Cat::new(Settings { seed, ..Settings::default() }, &desk(), None, NOW);
                let mut i = input();
                for _ in 0..40 {
                    i.now += 0.25;
                    cat.update(0.25, &i);
                }
                cat.suggest(kind);
                let (mut began, mut len) = (false, 0.0f32);
                for _ in 0..(60.0 / 0.05) as usize {
                    i.now += 0.05;
                    cat.update(0.05, &i);
                    assert!(cat.pos().x.is_finite() && cat.pos().y.is_finite());
                    if cat.activity() == kind {
                        began = true;
                        len += 0.05;
                    } else if began {
                        break;
                    }
                }
                assert!(began, "{kind:?} seed {seed}: never started");
                assert!(cat.activity() != kind, "{kind:?} seed {seed}: never ended ({len} s)");
                for _ in 0..200 {
                    i.now += 0.05;
                    cat.update(0.05, &i);
                }
                assert!(cat.body.on_ground() && cat.world().platform_at(cat.pos()).is_some(), "{kind:?} seed {seed}: not on a surface afterwards");
                lengths.push((len * 10.0) as u32);
            }
            // Different every time.
            lengths.sort_unstable();
            lengths.dedup();
            assert!(lengths.len() >= 3, "{kind:?}: {lengths:?}");
        }
    }

    #[test]
    fn they_turn_up_in_a_day_with_sensible_frequency() {
        let mut seen = std::collections::HashMap::<Kind, f32>::new();
        let total_time = 3.0 * 12.0 * 3600.0;
        for seed in 1..=3 {
            let mut cat = Cat::new(Settings { seed, ..Settings::default() }, &desk(), None, NOW);
            let mut i = input();
            let mut r = Rng::new(seed);
            for step in 0..(12.0 * 3600.0 / 0.25) as usize {
                i.now += 0.25;
                i.hour = 8.0 + step as f32 * 0.25 / 3600.0;
                // Someone works, takes breaks, moves the mouse about.
                let phase = (step / (4 * 600)) % 3;
                i.keys = if phase == 1 { 0.5 } else { 1e4 };
                i.idle = if phase == 2 { 20.0 } else { 0.0 };
                if phase == 0 {
                    i.cursor = v2((i.cursor.x + r.range(-30.0, 30.0)).clamp(0.0, 1900.0), (i.cursor.y + r.range(-20.0, 20.0)).clamp(0.0, 1000.0));
                }
                cat.update(0.25, &i);
                if NEW.contains(&cat.activity()) {
                    *seen.entry(cat.activity()).or_default() += 0.25;
                }
            }
        }
        for kind in NEW {
            let t = seen.get(&kind).copied().unwrap_or(0.0);
            assert!(t > 10.0, "{kind:?} hardly ever happens ({t} s in 36 h)");
            assert!(t < total_time * 0.03, "{kind:?} takes over ({t} s in 36 h)");
        }
    }

    #[test]
    fn the_lookout_pose_stands_on_the_hind_legs_with_the_front_paws_up() {
        let p = lookout_pose();
        let st = Pose::stand();
        assert!(p.shoulder.y > st.shoulder.y + 10.0, "shoulders high");
        assert!(p.feet[FL].y > 15.0 && p.feet[FR].y > 15.0, "front paws off the ground");
        assert!(p.feet[HL].y < 4.0 && p.feet[HR].y < 4.0, "hind paws on it");
    }
}
