//! Living together: what one animal sees of another, how well they know each other, and a
//! first small set of meetings.
//!
//! Every animal is a whole [`Cat`](crate::sim::Cat) with its own body, mood, needs, personality
//! and memory. A [`Group`](crate::group::Group) (or the host) tells each one, every frame, what
//! the others are doing: a list of [`Peer`]s. Nothing here moves an animal against its will; a
//! peer only changes what another one *wants* (its scores in the brain), and the answer to
//! "what do I do about that cat?" comes from mood, character and the [`Bond`] between them.
//!
//! The meetings, in the order they usually happen:
//!
//! 1. **Notice**: she stops, looks, ears forward.
//! 2. Then, by mood and bond, either
//!    - **Approach**: she walks over, and
//!    - **Nose**: the two touch noses (the other answers with the same activity), or
//!    - **Ignore**: she looks away, or washes, as if she had not seen anyone.
//! 3. A cat that is approached and does not want company shows it: **Hiss** (arched, ears flat,
//!    then she backs off). The one who approached sees it, takes the hint and goes away.
//!
//! Which of these happens is never a fixed sequence: it depends on how well they know each
//! other (strangers are cautious, friends are quick), on character (bold, cuddly, curious), on
//! mood (a cat that is out of sorts wants her peace) and on chance; and an animal that just
//! met someone leaves them alone for a while.

use crate::anim::{EarMode, Gait, TailMode};
use crate::body::Goal;
use crate::brain::{posture, var, Act, Ctx, Groom, Kind, Recover, Rest, RestAct};
use crate::math::*;
use crate::mood::Stage;
use crate::rig::Pose;
use crate::rng::Rng;
use crate::voice::Call;

/// Which animal (unique within a group).
pub type AnimalId = u32;

/// What an animal is visibly doing *towards* another one (body language others can read).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Gesture {
    #[default]
    None,
    /// Walking up to the animal with this id.
    Approach(AnimalId),
    /// Nose to nose.
    Nose(AnimalId),
    /// Hissing at it.
    Hiss(AnimalId),
    /// Licking it (see `together`).
    Groom(AnimalId),
    /// A play bow at it: "chase me".
    Bow(AnimalId),
    /// Chasing it in play.
    Chase(AnimalId),
}

impl Gesture {
    pub fn target(self) -> Option<AnimalId> {
        match self {
            Gesture::None => None,
            Gesture::Approach(t) | Gesture::Nose(t) | Gesture::Hiss(t) | Gesture::Groom(t) | Gesture::Bow(t) | Gesture::Chase(t) => Some(t),
        }
    }
}

/// What one animal sees of another this frame.
#[derive(Clone, Debug)]
pub struct Peer {
    pub id: AnimalId,
    /// Where its feet are (screen pixels) and which way it faces.
    pub pos: V2,
    pub dir: f32,
    /// Pixels per centimetre of its body.
    pub scale: f32,
    /// What it is doing, and how it feels about people.
    pub kind: Kind,
    pub stage: Stage,
    pub asleep: bool,
    pub playing: bool,
    pub moving: bool,
    pub gesture: Gesture,
}

/// How a meeting went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Good,
    /// Nothing happened (one looked away).
    Neutral,
    /// A hiss, a snub.
    Bad,
}

/// What one animal remembers about another.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bond {
    pub id: AnimalId,
    /// 0 = a stranger … 1 = knows it well. Grows with seeing it around.
    pub familiarity: f32,
    /// −1 dislikes … 1 loves. Grows through good meetings, shrinks through bad ones.
    pub affinity: f32,
    /// Unix seconds of the last meeting (not "seeing").
    pub last_met: f64,
}

/// Seconds of seeing each other that make a stranger a familiar face (at average curiosity).
const FAMILIAR_AFTER: f32 = 2.0 * 24.0 * 3600.0;

impl Bond {
    pub fn stranger(id: AnimalId) -> Bond {
        Bond { id, familiarity: 0.0, affinity: 0.0, last_met: -1e9 }
    }

    /// How open she is to this one before character and mood: a stranger is a little below
    /// zero (cautious), friends are well above.
    pub fn friendliness(&self) -> f32 {
        self.affinity * 0.7 + self.familiarity * 0.3 - 0.15
    }
}

/// All the bonds of one animal. Saved with its memory.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bonds {
    list: Vec<Bond>,
}

impl Bonds {
    pub fn get(&self, id: AnimalId) -> Bond {
        self.list.iter().find(|b| b.id == id).copied().unwrap_or_else(|| Bond::stranger(id))
    }

    fn entry(&mut self, id: AnimalId) -> &mut Bond {
        if let Some(i) = self.list.iter().position(|b| b.id == id) {
            return &mut self.list[i];
        }
        self.list.push(Bond::stranger(id));
        self.list.last_mut().expect("just pushed")
    }

    pub fn iter(&self) -> impl Iterator<Item = &Bond> {
        self.list.iter()
    }

    /// `dt` seconds of having this one in sight. Curious animals get used to others sooner.
    pub fn see(&mut self, id: AnimalId, dt: f32, curious: f32) {
        let b = self.entry(id);
        b.familiarity = (b.familiarity + dt / FAMILIAR_AFTER * (0.5 + curious)).min(1.0);
    }

    /// Forget one animal (a visitor who will not be back).
    pub fn forget(&mut self, id: AnimalId) {
        self.list.retain(|b| b.id != id);
    }

    /// A meeting is over.
    pub fn meet(&mut self, id: AnimalId, outcome: Outcome, now: f64) {
        let b = self.entry(id);
        b.last_met = now;
        match outcome {
            Outcome::Good => {
                b.affinity = (b.affinity + 0.05 * (1.0 - 0.5 * b.affinity.max(0.0))).min(1.0);
                b.familiarity = (b.familiarity + 0.05).min(1.0);
            }
            Outcome::Neutral => b.familiarity = (b.familiarity + 0.02).min(1.0),
            Outcome::Bad => {
                b.affinity = (b.affinity - 0.2).max(-1.0);
                b.familiarity = (b.familiarity + 0.03).min(1.0);
            }
        }
    }

    /// For the memory text: one `bindung_<id>=familiarity,affinity,last_met` line per animal.
    pub fn save(&self) -> String {
        let mut s = String::new();
        for b in &self.list {
            s.push_str(&format!("bindung_{}={:.3},{:.3},{:.0}\n", b.id, b.familiarity, b.affinity, b.last_met.max(0.0)));
        }
        s
    }

    /// Reads what [`Bonds::save`] wrote out of a memory text (other lines are ignored).
    pub fn load(text: &str) -> Bonds {
        let mut list = Vec::new();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let Some(id) = k.trim().strip_prefix("bindung_").and_then(|n| n.parse::<AnimalId>().ok()) else { continue };
            let mut it = v.split(',').map(|x| x.trim().parse::<f64>().unwrap_or(0.0));
            let (familiarity, affinity, last_met) = (it.next().unwrap_or(0.0), it.next().unwrap_or(0.0), it.next().unwrap_or(0.0));
            list.push(Bond { id, familiarity: (familiarity as f32).clamp(0.0, 1.0), affinity: (affinity as f32).clamp(-1.0, 1.0), last_met: if last_met > 0.0 { last_met } else { -1e9 } });
        }
        Bonds { list }
    }
}

// ---- how she feels about one of them ---------------------------------------------------------

/// How far she notices another animal, in centimetres of her own body.
pub const NOTICE_RANGE: f32 = 450.0;
/// Nose-to-nose distance.
const NOSE_RANGE: f32 = 32.0;
/// Quiet time after a meeting before she notices the same one again, seconds. Old friends
/// do not need to greet each other every few minutes: they leave more time between.
fn meet_gap(b: &Bond) -> f64 {
    150.0 + 450.0 * b.familiarity as f64
}
/// Shorter: how soon after a meeting she answers someone who comes to her again.
const REPLY_GAP: f64 = 20.0;

pub(crate) fn dist_cm(c: &Ctx, p: &Peer) -> f32 {
    (p.pos - c.body.pos).len() / c.scale().max(0.1)
}

/// How open she is to `p` right now: the bond, her character and her mood together. Above
/// zero she welcomes it, around zero she is unsure, below zero she wants to be left alone.
pub fn friendliness(c: &Ctx, p: &Peer) -> f32 {
    let mood = match c.stage() {
        Stage::Fine => 0.0,
        Stage::Miffed => 0.2,
        Stage::Offended => 0.4,
        Stage::Sulking => 0.5,
    };
    let excited = if matches!(p.kind, Kind::Zoomies | Kind::Hunt | Kind::Startle) { 0.1 } else { 0.0 };
    let grumpy = if p.stage >= Stage::Offended { 0.1 } else { 0.0 };
    c.bonds.get(p.id).friendliness() + (c.me.cuddly - 0.5) * 0.5 + (c.me.bold - 0.5) * 0.25 - mood - excited - grumpy
}

/// The one she is dealing with: whoever is walking up to her or touching noses with her,
/// else the nearest awake one in range.
pub fn focus<'a>(c: &'a Ctx) -> Option<&'a Peer> {
    let me = c.s.id;
    if let Some(p) = c.s.peers.iter().find(|p| p.gesture.target() == Some(me)) {
        return Some(p);
    }
    c.s.peers
        .iter()
        .filter(|p| !p.asleep && dist_cm(c, p) < NOTICE_RANGE)
        .min_by(|a, b| dist_cm(c, a).partial_cmp(&dist_cm(c, b)).unwrap_or(core::cmp::Ordering::Equal))
}

pub(crate) fn peer<'a>(c: &'a Ctx, id: AnimalId) -> Option<&'a Peer> {
    c.s.peers.iter().find(|p| p.id == id)
}

/// What the social side adds to her scores: nothing when nobody is around.
pub fn urges(c: &Ctx, now: f64) -> Vec<(Kind, f32)> {
    let mut v = Vec::new();
    let Some(p) = focus(c) else { return v };
    let me = c.s.id;
    let b = c.bonds.get(p.id);
    let f = friendliness(c, p);
    let d = dist_cm(c, p);
    let addressed = matches!(p.gesture, Gesture::Approach(t) | Gesture::Nose(t) if t == me);
    // (Not again right after a meeting: two friends would otherwise greet each other for ever.)
    if addressed && d < 240.0 && (now - b.last_met) > REPLY_GAP {
        // Someone is coming (or is already here). Her answer comes from how she feels.
        if f > 0.0 {
            v.push((Kind::Nose, 2.2 + f));
        } else if f < -0.2 {
            v.push((Kind::Hiss, 2.3 - f));
        } else {
            v.push((Kind::Ignore, 2.0));
        }
    } else if let Some(q) = c.s.peers.iter().find(|q| q.playing && !q.asleep && dist_cm(c, q) < 520.0) {
        // Someone else is being played with: she watches, and would like a turn. Only when she
        // is not busy herself, knows the other a little and wants attention.
        let known = c.bonds.get(q.id).familiarity;
        if c.needs.attention > 0.35 && known > 0.1 && c.stage() == Stage::Fine {
            v.push((Kind::Envy, 0.55 + c.needs.attention * 0.5 + c.me.cuddly * 0.3));
        }
        if !p.asleep && (now - b.last_met) > meet_gap(&b) && d < NOTICE_RANGE {
            v.push((Kind::Notice, 0.4));
        }
    } else if !p.asleep && (now - b.last_met) > meet_gap(&b) && d < NOTICE_RANGE && !matches!(p.gesture, Gesture::Hiss(_)) {
        v.push((Kind::Notice, 0.55 + c.me.curious * 0.45 + (1.0 - b.familiarity) * 0.25));
    }
    v
}

/// Her activity for a social kind, or `None` if nobody is around to do it with.
pub fn make(c: &mut Ctx, k: Kind) -> Option<Box<dyn Act>> {
    let target = focus(c)?.clone();
    Some(match k {
        Kind::Notice => Box::new(Notice::new(c.rng, target.id)),
        Kind::Approach => Box::new(Approach::new(target.id, c)),
        Kind::Nose => Box::new(Nose::new(c.rng, target.id, target.gesture.target() == Some(c.s.id))),
        Kind::Hiss => Box::new(Hiss::new(c.rng, target.id)),
        Kind::Ignore => Box::new(Ignore::new(c.rng, target.id, true)),
        Kind::Envy => {
            let who = c.s.peers.iter().find(|q| q.playing && !q.asleep)?.id;
            Box::new(Envy::new(c.rng, who))
        }
        _ => return None,
    })
}

/// Turn towards `p` (once).
pub(crate) fn face(c: &mut Ctx, p: &Peer) {
    let side = if p.pos.x >= c.body.pos.x { 1.0 } else { -1.0 };
    if side != c.body.dir {
        let via = c.rng.chance(0.7);
        c.body.turn(side, via);
    }
}

pub(crate) fn look_at(c: &mut Ctx, p: &Peer, head: f32) {
    c.look_screen(p.pos + v2(0.0, -10.0 * p.scale), head);
}

pub(crate) fn rest_or_groom(c: &mut Ctx) -> Box<dyn Act> {
    if c.rng.chance(0.45) {
        Box::new(Groom::new(c.rng, 1))
    } else {
        let kind = RestAct::pick(c.rng, c.needs);
        let len = c.rng.range(10.0, 40.0);
        Box::new(RestAct::new(c.rng, kind, len))
    }
}

// ---- noticing ------------------------------------------------------------------------------------

pub struct Notice {
    target: AnimalId,
    t: f32,
    len: f32,
    started: bool,
}

impl Notice {
    pub fn new(rng: &mut Rng, target: AnimalId) -> Notice {
        Notice { target, t: 0.0, len: rng.range(1.6, 4.0), started: false }
    }
}

impl Act for Notice {
    fn kind(&self) -> Kind {
        Kind::Notice
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        let Some(p) = peer(c, self.target).cloned() else { return false };
        if !self.started {
            self.started = true;
            c.body.stop();
            face(c, &p);
        }
        self.t += c.dt;
        c.d.pose = Pose::stand();
        look_at(c, &p, 0.8);
        c.d.ears = EarMode::Forward;
        c.d.tail = if c.me.bold > 0.55 { TailMode::Swish } else { TailMode::Twitch };
        c.d.arousal = 0.5;
        if self.t < self.len {
            return true;
        }
        // Decide, from how she feels about it.
        let f = friendliness(c, &p);
        let reachable = (p.pos.y - c.body.pos.y).abs() < 400.0;
        let approach = (0.15 + f * 1.1 + c.me.bold * 0.35).max(0.02) * if reachable { 1.0 } else { 0.3 };
        let ignore = 0.35 + (1.0 - c.me.curious) * 0.3 + if p.playing { 0.1 } else { 0.0 };
        if c.rng.weighted(&[approach, ignore]) == 0 {
            let a = Approach::new(self.target, c);
            c.out.next = Some(Box::new(a));
        } else {
            c.out.next = Some(Box::new(Ignore::new(c.rng, self.target, true)));
        }
        false
    }
}

// ---- envy ---------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Wish {
    Watch,
    /// Gets up and goes over to push in.
    Push,
    /// Turns her back on the whole thing.
    Sulk,
}

/// Another animal is being played with and she is not: she watches, tail lashing, and then
/// either pushes in or turns her back, offended.
pub struct Envy {
    target: AnimalId,
    stage: Wish,
    t: f32,
    len: f32,
    push: bool,
}

impl Envy {
    pub fn new(rng: &mut Rng, target: AnimalId) -> Envy {
        Envy { target, stage: Wish::Watch, t: 0.0, len: rng.range(3.5, 7.0), push: rng.chance(0.5) }
    }
}

impl Act for Envy {
    fn kind(&self) -> Kind {
        Kind::Envy
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        let Some(p) = peer(c, self.target).cloned() else {
            c.body.stop();
            return false;
        };
        self.t += c.dt;
        match self.stage {
            Wish::Watch => {
                c.body.stop();
                face(c, &p);
                c.d.pose = Pose::sit();
                look_at(c, &p, 1.0);
                c.d.ears = EarMode::Forward;
                c.d.tail = TailMode::Lash;
                c.d.arousal = 0.55;
                // She stops watching when the game is over.
                if !p.playing {
                    return false;
                }
                if self.t > self.len {
                    self.stage = if self.push { Wish::Push } else { Wish::Sulk };
                    self.t = 0.0;
                    self.len = c.rng.range(8.0, 16.0);
                    if self.stage == Wish::Push {
                        c.out.next = Some(Box::new(Approach::new(self.target, c)));
                        return false;
                    }
                    c.say(Call::Hmpf, false);
                }
            }
            Wish::Sulk => {
                c.body.stop();
                // Back to it, ears to the side.
                let side = if p.pos.x >= c.body.pos.x { -1.0 } else { 1.0 };
                if side != c.body.dir {
                    c.body.turn(side, true);
                }
                c.d.pose = Pose::sit();
                c.look_screen(c.body.pos + v2(side * 200.0, -20.0), 0.5);
                c.d.ears = EarMode::Side;
                c.d.tail = TailMode::Swish;
                if self.t > self.len {
                    c.out.next = Some(rest_or_groom(c));
                    return false;
                }
            }
            Wish::Push => return false,
        }
        true
    }
}

// ---- walking up to it -----------------------------------------------------------------------------

pub struct Approach {
    target: AnimalId,
    t: f32,
    retarget: f32,
    gait: Gait,
    timid: bool,
}

impl Approach {
    pub fn new(target: AnimalId, c: &Ctx) -> Approach {
        // Friends and energetic cats trot; a stranger walks with a low tail.
        let f = c.s.peers.iter().find(|p| p.id == target).map_or(0.0, |p| friendliness(c, p));
        let trot = f > 0.4 && c.needs.energy > 0.4;
        Approach { target, t: 0.0, retarget: 0.0, gait: if trot { Gait::Trot } else { Gait::Walk }, timid: f < 0.1 }
    }
}

impl Act for Approach {
    fn kind(&self) -> Kind {
        Kind::Approach
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        let Some(p) = peer(c, self.target).cloned() else {
            c.body.stop();
            return false;
        };
        self.t += c.dt;
        let now = c.s.now;
        // It hissed at her: she takes the hint.
        if p.gesture == Gesture::Hiss(c.s.id) {
            c.bonds.meet(self.target, Outcome::Bad, now);
            c.body.stop();
            c.out.next = Some(Box::new(Ignore::new(c.rng, self.target, false)));
            return false;
        }
        let s = c.scale();
        let d = dist_cm(c, &p);
        let level = (p.pos.y - c.body.pos.y).abs() < 30.0 * s;
        if d < NOSE_RANGE && level {
            c.body.stop();
            c.out.next = Some(Box::new(Nose::new(c.rng, self.target, false)));
            return false;
        }
        if self.t > 40.0 {
            c.body.stop();
            c.out.next = Some(Box::new(Ignore::new(c.rng, self.target, true)));
            return false;
        }
        self.retarget -= c.dt;
        if self.retarget <= 0.0 || !c.body.busy_moving() {
            self.retarget = 1.0;
            let Some(i) = c.w.platform_below(v2(p.pos.x, p.pos.y - 2.0), 4.0) else {
                c.body.stop();
                c.out.next = Some(Box::new(Ignore::new(c.rng, self.target, true)));
                return false;
            };
            let pl = c.w.platforms[i].clone();
            let side = if c.body.pos.x < p.pos.x { -1.0 } else { 1.0 };
            let at = v2(pl.clamp(p.pos.x + side * 24.0 * s), pl.y);
            if !c.body.go(c.w, c.g, Goal { surface: pl.surface, at }, self.gait) {
                c.out.next = Some(Box::new(Ignore::new(c.rng, self.target, true)));
                return false;
            }
        }
        c.walking();
        c.out.gesture = Gesture::Approach(self.target);
        c.out.lively = 0.6;
        look_at(c, &p, 0.5);
        if self.timid {
            c.d.tail = TailMode::Low;
            c.d.ears = EarMode::Swivel;
        } else {
            c.d.tail = TailMode::Up;
            c.d.ears = EarMode::Forward;
        }
        true
    }
}

// ---- touching noses -------------------------------------------------------------------------------

pub struct Nose {
    target: AnimalId,
    t: f32,
    len: f32,
    /// Waiting for the other to arrive (it was the one who got approached).
    reply: bool,
    waited: f32,
    blinked: bool,
    started: bool,
}

impl Nose {
    pub fn new(rng: &mut Rng, target: AnimalId, reply: bool) -> Nose {
        Nose { target, t: 0.0, len: rng.range(2.2, 4.2), reply, waited: 0.0, blinked: false, started: false }
    }
}

impl Act for Nose {
    fn kind(&self) -> Kind {
        Kind::Nose
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        let Some(p) = peer(c, self.target).cloned() else { return false };
        let now = c.s.now;
        if !self.started {
            self.started = true;
            c.body.stop();
            face(c, &p);
            c.say(Call::Trill, false);
        }
        if p.gesture == Gesture::Hiss(c.s.id) {
            c.bonds.meet(self.target, Outcome::Bad, now);
            c.out.next = Some(Box::new(Ignore::new(c.rng, self.target, false)));
            return false;
        }
        let s = c.scale();
        let close = dist_cm(c, &p) < NOSE_RANGE * 1.8 && (p.pos.y - c.body.pos.y).abs() < 30.0 * s;
        if !close {
            if self.reply {
                // Wait a little for it to arrive, looking at it.
                self.waited += c.dt;
                look_at(c, &p, 0.7);
                c.d.pose = Pose::stand();
                c.d.ears = EarMode::Forward;
                c.d.tail = TailMode::Up;
                if self.waited > 8.0 {
                    c.bonds.meet(self.target, Outcome::Neutral, now);
                    c.out.next = Some(rest_or_groom(c));
                    return false;
                }
                return true;
            }
            c.bonds.meet(self.target, Outcome::Neutral, now);
            c.out.next = Some(rest_or_groom(c));
            return false;
        }
        self.t += c.dt;
        let f = friendliness(c, &p);
        c.d.pose = Pose::stand();
        c.d.pose.neck.y += 1.2 * (self.t * 2.0).min(1.0);
        look_at(c, &p, 0.9);
        c.d.ears = EarMode::Forward;
        c.d.tail = if f > 0.0 { TailMode::Up } else { TailMode::Low };
        c.d.lids = 0.75;
        c.out.purr = if f > 0.2 { 0.3 } else { 0.0 };
        c.out.gesture = Gesture::Nose(self.target);
        if !self.blinked && self.t > self.len * 0.5 {
            self.blinked = true;
            c.anim.slow_blink();
        }
        if self.t < self.len {
            return true;
        }
        c.bonds.meet(self.target, Outcome::Good, now);
        c.out.next = Some(rest_or_groom(c));
        false
    }
}

// ---- looking the other way ------------------------------------------------------------------------

pub struct Ignore {
    target: AnimalId,
    t: f32,
    len: f32,
    started: bool,
    /// She chose not to react (counts as a quiet meeting), rather than being rebuffed.
    record: bool,
    kind: Rest,
    v: crate::brain::Var,
}

impl Ignore {
    pub fn new(rng: &mut Rng, target: AnimalId, record: bool) -> Ignore {
        let kind = *rng.pick(&[Rest::Sit, Rest::SitLazy, Rest::Loaf]);
        Ignore { target, t: 0.0, len: rng.range(4.0, 11.0), started: false, record, kind, v: var(rng) }
    }
}

impl Act for Ignore {
    fn kind(&self) -> Kind {
        Kind::Ignore
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        if !self.started {
            self.started = true;
            c.body.stop();
            if self.record {
                c.bonds.meet(self.target, Outcome::Neutral, c.s.now);
            }
        }
        self.t += c.dt;
        c.d.pose = posture(self.kind, &self.v);
        // Eyes on anything but the other one.
        let away = match peer(c, self.target) {
            Some(p) if p.pos.x >= c.body.pos.x => -1.0,
            Some(_) => 1.0,
            None => c.body.dir,
        };
        c.look_screen(c.body.pos + v2(away * 220.0, -20.0), 0.6);
        c.d.ears = if self.record { EarMode::Swivel } else { EarMode::Side };
        c.d.tail = TailMode::Swish;
        if self.t < self.len {
            return true;
        }
        c.out.next = Some(if self.record { rest_or_groom(c) } else { Box::new(Groom::new(c.rng, 1)) });
        false
    }
}

// ---- hissing --------------------------------------------------------------------------------------

pub struct Hiss {
    target: AnimalId,
    t: f32,
    len: f32,
    backed: bool,
}

impl Hiss {
    pub fn new(rng: &mut Rng, target: AnimalId) -> Hiss {
        Hiss { target, t: 0.0, len: rng.range(1.0, 1.9), backed: false }
    }
}

impl Act for Hiss {
    fn kind(&self) -> Kind {
        Kind::Hiss
    }
    fn calm(&self) -> bool {
        false
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        let now = c.s.now;
        let p = peer(c, self.target).cloned();
        if self.t == 0.0 {
            c.body.stop();
            if let Some(p) = &p {
                face(c, p);
            }
            c.say(Call::Hiss, false);
        }
        self.t += c.dt;
        let k = smooth01((self.t / 0.25).min(1.0));
        c.d.pose = Pose::stand().lerp(&Pose::scared(), k);
        c.d.settle = 0.3;
        c.d.ears = EarMode::Flat;
        c.d.tail = TailMode::Lash;
        c.d.arousal = 1.0;
        c.out.gesture = Gesture::Hiss(self.target);
        if let Some(p) = &p {
            look_at(c, p, 0.8);
        }
        if self.t < self.len {
            return true;
        }
        if !self.backed {
            // Back off: away from it, along the surface she is on.
            self.backed = true;
            c.bonds.meet(self.target, Outcome::Bad, now);
            if let (Some(p), Some(i)) = (&p, c.body.platform(c.w)) {
                let away = if p.pos.x >= c.body.pos.x { -1.0 } else { 1.0 };
                let s = c.scale();
                let x = c.w.platforms[i].clamp(c.body.pos.x + away * c.rng.range(45.0, 95.0) * s);
                c.body.walk_to(x, Gait::Walk);
            }
        }
        // Still hissing while she goes; done once she has stopped.
        if c.body.busy_moving() && self.t < self.len + 6.0 {
            c.d.pose = Pose::stand().lerp(&Pose::scared(), 0.35);
            c.d.speed = c.body.speed;
            c.d.gait = c.body.gait;
            return true;
        }
        c.out.next = Some(Box::new(Recover::new(c.rng)));
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strangers_become_familiar_by_seeing_each_other() {
        let mut b = Bonds::default();
        assert_eq!(b.get(7), Bond::stranger(7));
        // A day in sight is not yet enough, a few days are.
        for _ in 0..(24 * 3600) {
            b.see(7, 1.0, 0.5);
        }
        let day = b.get(7).familiarity;
        assert!(day > 0.3 && day < 0.7, "{day}");
        for _ in 0..(3 * 24 * 3600) {
            b.see(7, 1.0, 0.5);
        }
        assert_eq!(b.get(7).familiarity, 1.0);
        // Seeing never makes friends or enemies.
        assert_eq!(b.get(7).affinity, 0.0);
    }

    #[test]
    fn curious_animals_get_used_to_others_sooner() {
        let (mut a, mut b) = (Bonds::default(), Bonds::default());
        for _ in 0..3600 {
            a.see(1, 1.0, 0.9);
            b.see(1, 1.0, 0.1);
        }
        assert!(a.get(1).familiarity > b.get(1).familiarity);
    }

    #[test]
    fn good_meetings_make_friends_and_bad_ones_enemies() {
        let mut b = Bonds::default();
        let mut last = b.get(3).friendliness();
        assert!(last < 0.0, "a stranger is cautious");
        for i in 0..20 {
            b.meet(3, Outcome::Good, 100.0 + i as f64);
            let now = b.get(3).friendliness();
            assert!(now > last);
            last = now;
        }
        // It takes many good meetings, not a few.
        assert!(b.get(3).friendliness() > 0.3, "{}", b.get(3).friendliness());
        let mut few = Bonds::default();
        for i in 0..3 {
            few.meet(3, Outcome::Good, i as f64);
        }
        assert!(few.get(3).friendliness() < 0.0, "three greetings do not make friends: {}", few.get(3).friendliness());
        assert!(b.get(3).affinity <= 1.0);
        for _ in 0..10 {
            b.meet(4, Outcome::Bad, 5.0);
        }
        assert_eq!(b.get(4).affinity, -1.0);
        assert!(b.get(4).friendliness() < b.get(3).friendliness());
        // A snub or a hiss does not erase a long friendship at once.
        let before = b.get(3).affinity;
        b.meet(3, Outcome::Bad, 200.0);
        assert!(b.get(3).affinity > before - 0.3 && b.get(3).affinity > 0.2);
    }

    #[test]
    fn bonds_survive_the_memory_text() {
        let mut b = Bonds::default();
        b.meet(2, Outcome::Good, 1_700_000_000.0);
        b.meet(9, Outcome::Bad, 1_700_000_100.0);
        b.see(2, 5000.0, 0.5);
        let text = format!("zuneigung=40\n{}energie=0.5\n", b.save());
        let back = Bonds::load(&text);
        for id in [2, 9] {
            let (x, y) = (b.get(id), back.get(id));
            assert!((x.familiarity - y.familiarity).abs() < 1e-3 && (x.affinity - y.affinity).abs() < 1e-3 && x.last_met == y.last_met, "{x:?} {y:?}");
        }
        // Old memory files without any bonds, and junk, are fine.
        assert_eq!(Bonds::load("zuneigung=3\nbindung_x=1,2\nbindung_5=oops\n").get(5), Bond { familiarity: 0.0, affinity: 0.0, ..Bond::stranger(5) });
        assert_eq!(Bonds::load("").iter().count(), 0);
    }
}
