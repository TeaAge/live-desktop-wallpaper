//! Living together, second part: things two friends do side by side.
//!
//! Built on the perception and bond layer of [`social`](crate::social): every animal sees the
//! others as [`Peer`]s and nothing here moves an animal against its will. What is added are
//! three rare, optional activities between two animals that know each other well. Each one
//! begins as one animal's own wish (a utility score in the brain, never a fixed schedule) and
//! the friend answers it, from what it can see, if it is in the mood:
//!
//! - **Napping together** ([`Kind::NapTogether`]): a tired animal lies down right next to a
//!   friend (touching, not on top of it) and sleeps there with the ordinary [`Nap`]. Mostly it
//!   joins a friend that is already asleep.
//! - **Mutual grooming** ([`Kind::Allogroom`]): one sits down facing the friend and licks its
//!   head for a while (the existing lick motion), then is licked in turn.
//! - **A play chase** ([`Kind::PlayChase`]): a play bow, then one chases the other; whoever is
//!   caught starts chasing. A few rounds, and it ends by itself.
//!
//! Alone nothing of this exists: without peers there are no urges, and [`make`] has nobody to
//! do it with.

use crate::anim::{EarMode, Gait, TailMode};
use crate::body::Goal;
use crate::brain::{lick, Act, Ctx, Kind, Nap};
use crate::sleep::Rouse;
use crate::math::*;
use crate::mood::{day_activity, Stage};
use crate::rig::Pose;
use crate::social::{dist_cm, face, friendliness, look_at, peer, rest_or_groom, AnimalId, Gesture, Outcome, Peer};

/// How far a friend is looked for, in centimetres of her own body.
const RANGE: f32 = 700.0;
/// Centre distance of two cats lying side by side (touching, not overlapping), cm.
const SIDE_BY_SIDE: f32 = 40.0;
/// Centre distance of two cats grooming each other (heads meet), cm.
const FACE_TO_FACE: f32 = 34.0;
/// Close enough to be caught in a chase, cm.
const CAUGHT: f32 = 48.0;

/// A quiet dice roll that does not use the random generator: one per minute for each pair and
/// kind of activity, always the same for the same minute (so the cat does not decide anew on
/// every frame, and nothing here changes how a lone cat uses its random numbers).
fn roll(c: &Ctx, other: AnimalId, salt: u64, chance: f32) -> bool {
    let minute = (c.s.now / 60.0).floor() as i64 as u64;
    let mut h = (minute ^ ((c.s.id as u64) << 40) ^ ((other as u64) << 20) ^ salt).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    h ^= h >> 29;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 32;
    ((h >> 11) as f64 / (1u64 << 53) as f64) < chance as f64
}

/// A friend, not just an acquaintance: knows it, likes it, and both are in a good mood.
fn friend(c: &Ctx, p: &Peer, min_affinity: f32) -> bool {
    let b = c.bonds.get(p.id);
    b.affinity >= min_affinity && b.familiarity >= 0.35 && friendliness(c, p) > 0.2 && p.stage == Stage::Fine
}

/// She can walk to it (it stands on something).
fn reachable(c: &Ctx, p: &Peer) -> bool {
    dist_cm(c, p) < RANGE && c.w.platform_below(v2(p.pos.x, p.pos.y - 2.0), 4.0).is_some()
}

/// A place `cm` to the side of `p` on its surface, on the side she is on if there is room.
fn spot_beside(c: &Ctx, p: &Peer, cm: f32) -> Option<Goal> {
    let i = c.w.platform_below(v2(p.pos.x, p.pos.y - 2.0), 4.0)?;
    let pl = &c.w.platforms[i];
    let s = c.scale();
    let margin = 10.0 * s;
    let prefer = if c.body.pos.x < p.pos.x { -1.0 } else { 1.0 };
    [prefer, -prefer].into_iter().map(|side| p.pos.x + side * cm * s).find(|x| *x >= pl.x0 + margin && *x <= pl.x1 - margin).map(|x| Goal { surface: pl.surface, at: v2(x, pl.y) })
}

/// Awake and not busy: someone one can sit down next to.
fn calm_peer(p: &Peer) -> bool {
    !p.asleep
        && !p.moving
        && !p.playing
        && matches!(p.kind, Kind::Rest | Kind::Groom | Kind::Nose | Kind::Watch | Kind::WatchWork | Kind::TailWrap | Kind::Bask | Kind::Yawn | Kind::Stretch | Kind::Ignore)
}

/// What the activities of two friends add to her scores: nothing when nobody is around.
pub fn urges(c: &Ctx, since: &dyn Fn(Kind) -> f32) -> Vec<(Kind, f32)> {
    let mut v = Vec::new();
    if c.s.peers.is_empty() || c.stage() != Stage::Fine {
        return v;
    }
    let me = c.s.id;
    // Answers first: a friend is licking her, or has bowed to her and wants her to run.
    for p in c.s.peers.iter().filter(|p| !p.asleep) {
        match p.gesture {
            Gesture::Groom(t) if t == me && dist_cm(c, p) < 200.0 && friendliness(c, p) > 0.1 && since(Kind::Allogroom) > 90.0 => v.push((Kind::Allogroom, 2.4)),
            Gesture::Bow(t) | Gesture::Chase(t) if t == me && dist_cm(c, p) < 500.0 && friendliness(c, p) > 0.0 && c.needs.energy > 0.3 && since(Kind::PlayChase) > 60.0 => v.push((Kind::PlayChase, 2.4)),
            _ => {}
        }
    }
    if !v.is_empty() {
        return v;
    }
    let n = &*c.needs;
    for p in c.s.peers.iter().filter(|p| reachable(c, p)) {
        // Lying down next to a friend: tired, and the friend is asleep (or at least resting).
        if since(Kind::NapTogether) > 1200.0 && friend(c, p, 0.35) {
            let asleep = p.asleep && matches!(p.kind, Kind::Nap | Kind::NapTogether | Kind::Sleep);
            if asleep && n.energy < 0.65 && roll(c, p.id, 1, 0.5) {
                v.push((Kind::NapTogether, 1.25 + c.bonds.get(p.id).affinity * 0.3));
            } else if !p.asleep && calm_peer(p) && n.energy < 0.4 && roll(c, p.id, 2, 0.06) {
                v.push((Kind::NapTogether, 1.1));
            }
        }
        if p.asleep {
            continue;
        }
        // Washing each other: calm, close friends; the cuddly ones more often.
        if since(Kind::Allogroom) > 2400.0 && friend(c, p, 0.5) && calm_peer(p) && n.energy > 0.25 && dist_cm(c, p) < 500.0 && roll(c, p.id, 3, 0.05 * (0.5 + c.me.cuddly)) {
            v.push((Kind::Allogroom, 1.15 + c.me.cuddly * 0.2));
        }
        // A game of chase: playful, rested, in the daytime, and the friend is just sitting about.
        if since(Kind::PlayChase) > 3000.0
            && friend(c, p, 0.4)
            && calm_peer(p)
            && n.play > 0.5
            && n.energy > 0.5
            && c.me.playful > 0.35
            && day_activity(c.s.hour) > 0.4
            && dist_cm(c, p) > 60.0
            && c.body.platform(c.w) == c.w.platform_at(p.pos)
            && roll(c, p.id, 4, 0.04 * (0.5 + c.me.playful))
        {
            v.push((Kind::PlayChase, 1.15 + c.me.playful * 0.3));
        }
    }
    v
}

/// The activity for one of the three kinds, or `None` if there is nobody to do it with.
pub fn make(c: &mut Ctx, k: Kind) -> Option<Box<dyn Act>> {
    let me = c.s.id;
    let answering = |c: &Ctx, wanted: fn(Gesture) -> Option<AnimalId>| c.s.peers.iter().find(|p| !p.asleep && wanted(p.gesture) == Some(me)).map(|p| p.id);
    match k {
        Kind::NapTogether => {
            // The best friend that sleeps (or else rests) somewhere she can get to.
            let best = c.s.peers.iter().filter(|p| reachable(c, p)).max_by(|a, b| {
                let key = |p: &Peer| (p.asleep as u8 as f32) * 10.0 + c.bonds.get(p.id).affinity;
                key(a).partial_cmp(&key(b)).unwrap_or(core::cmp::Ordering::Equal)
            })?;
            let id = best.id;
            let nap = Nap::new(c.rng, c.needs, c.me, c.mood);
            Some(Box::new(NapBeside { friend: id, inner: Box::new(nap), settled: false, t: 0.0, retarget: 0.0 }))
        }
        Kind::Allogroom => {
            let asked = answering(c, |g| if let Gesture::Groom(t) = g { Some(t) } else { None });
            let id = asked.or_else(|| best_friend(c, |p| !p.asleep && !p.moving))?;
            Some(Box::new(Allogroom::new(c.rng, id, asked.is_none())))
        }
        Kind::PlayChase => {
            let asked = answering(c, |g| if let Gesture::Bow(t) | Gesture::Chase(t) = g { Some(t) } else { None });
            let id = asked.or_else(|| best_friend(c, |p| !p.asleep && !p.moving && c.body.platform(c.w) == c.w.platform_at(p.pos)))?;
            Some(Box::new(PlayChase::new(id, asked.is_none())))
        }
        _ => None,
    }
}

fn best_friend(c: &Ctx, ok: impl Fn(&Peer) -> bool) -> Option<AnimalId> {
    c.s.peers
        .iter()
        .filter(|p| reachable(c, p) && ok(p))
        .max_by(|a, b| c.bonds.get(a.id).affinity.partial_cmp(&c.bonds.get(b.id).affinity).unwrap_or(core::cmp::Ordering::Equal))
        .map(|p| p.id)
}

/// Walk to `cm` beside the friend, looking at it. `true` once she stands there.
fn walk_beside(c: &mut Ctx, p: &Peer, cm: f32, retarget: &mut f32) -> Result<bool, ()> {
    let s = c.scale();
    *retarget -= c.dt;
    let Some(goal) = spot_beside(c, p, cm) else { return Err(()) };
    let level = (c.body.pos.y - goal.at.y).abs() < 6.0 * s;
    if level && (c.body.pos.x - goal.at.x).abs() < 3.0 * s {
        c.body.stop();
        return Ok(true);
    }
    if *retarget <= 0.0 || !c.body.busy_moving() {
        *retarget = 1.0;
        if !c.body.go(c.w, c.g, goal, Gait::Walk) {
            return Err(());
        }
    }
    c.walking();
    c.d.tail = TailMode::Up;
    look_at(c, p, 0.4);
    Ok(false)
}

// ---- napping together --------------------------------------------------------------------------------

/// Walks over, lies down beside the friend and then sleeps the ordinary way.
pub struct NapBeside {
    friend: AnimalId,
    inner: Box<dyn Act>,
    settled: bool,
    t: f32,
    retarget: f32,
}

impl Act for NapBeside {
    fn kind(&self) -> Kind {
        Kind::NapTogether
    }
    fn calm(&self) -> bool {
        self.settled && self.inner.calm()
    }
    fn asleep(&self) -> bool {
        self.settled && self.inner.asleep()
    }
    fn rouse(&mut self, why: Rouse, next: &mut Option<Box<dyn Act>>) -> bool {
        self.settled && self.inner.rouse(why, next)
    }
    fn ignores_stroke(&self) -> bool {
        self.settled && self.inner.ignores_stroke()
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        if self.settled {
            return self.inner.update(c);
        }
        self.t += c.dt;
        let Some(p) = peer(c, self.friend).cloned() else { return false };
        if self.t > 60.0 || dist_cm(c, &p) > RANGE * 1.5 {
            c.body.stop();
            return false;
        }
        match walk_beside(c, &p, SIDE_BY_SIDE, &mut self.retarget) {
            Err(()) => {
                c.body.stop();
                false
            }
            Ok(true) => {
                self.settled = true;
                c.bonds.meet(self.friend, Outcome::Good, c.s.now);
                self.inner.update(c)
            }
            Ok(false) => true,
        }
    }
}

// ---- grooming each other -----------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum Groom2 {
    Go,
    Give,
    Receive,
}

/// Licks the friend's head for a while and is licked in turn; whoever asked goes first.
pub struct Allogroom {
    friend: AnimalId,
    stage: Groom2,
    t: f32,
    len: f32,
    total: f32,
    retarget: f32,
    rate: f32,
    side: f32,
    /// The friend has licked her (she has seen it start).
    got: bool,
    /// She has licked the friend.
    gave: bool,
}

impl Allogroom {
    pub fn new(rng: &mut crate::rng::Rng, friend: AnimalId, asked_for: bool) -> Allogroom {
        Allogroom {
            friend,
            stage: if asked_for { Groom2::Go } else { Groom2::Receive },
            t: 0.0,
            len: if asked_for { 0.0 } else { 25.0 },
            total: 0.0,
            retarget: 0.0,
            rate: rng.around(3.0, 0.1),
            side: rng.sign(),
            got: false,
            gave: false,
        }
    }

    fn give_len(c: &mut Ctx) -> f32 {
        c.rng.range(6.0, 10.0)
    }
}

impl Act for Allogroom {
    fn kind(&self) -> Kind {
        Kind::Allogroom
    }
    fn calm(&self) -> bool {
        false
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        self.total += c.dt;
        let me = c.s.id;
        let end = |c: &mut Ctx, this: &Allogroom| {
            c.body.stop();
            if this.got || this.gave {
                c.bonds.meet(this.friend, Outcome::Good, c.s.now);
            }
            c.out.next = Some(rest_or_groom(c));
            false
        };
        let Some(p) = peer(c, self.friend).cloned() else { return end(c, self) };
        if self.total > 70.0 || p.asleep || p.stage >= Stage::Offended || matches!(p.gesture, Gesture::Hiss(_)) {
            return end(c, self);
        }
        self.t += c.dt;
        let s = c.scale();
        match self.stage {
            Groom2::Go => match walk_beside(c, &p, FACE_TO_FACE, &mut self.retarget) {
                Err(()) => return end(c, self),
                Ok(true) => {
                    face(c, &p);
                    self.stage = Groom2::Give;
                    self.t = 0.0;
                    self.len = Self::give_len(c);
                }
                Ok(false) => {
                    if self.t > 40.0 {
                        return end(c, self);
                    }
                }
            },
            Groom2::Give => {
                if dist_cm(c, &p) > FACE_TO_FACE * 2.0 {
                    return end(c, self);
                }
                face(c, &p);
                let mut pose = Pose::sit();
                pose.neck = v2(7.0, 5.5);
                pose.head_pitch = -0.4;
                pose.head_yaw = 0.0;
                lick(&mut pose, self.t, self.rate);
                c.d.pose = pose;
                c.d.direct_head = true;
                c.d.lids = 0.4;
                c.d.ears = EarMode::Forward;
                c.out.gesture = Gesture::Groom(self.friend);
                c.out.purr = 0.2;
                if self.t >= self.len {
                    self.gave = true;
                    if self.got {
                        return end(c, self);
                    }
                    self.stage = Groom2::Receive;
                    self.t = 0.0;
                    self.len = 14.0;
                }
            }
            Groom2::Receive => {
                face(c, &p);
                let being = p.gesture == Gesture::Groom(me);
                // Eyes closed, head offered, a little purr.
                let mut pose = Pose::sit();
                pose.neck = v2(4.5, 5.2);
                pose.head_pitch = 0.2;
                pose.head_roll = 0.28 * self.side + (self.t * 2.1).sin() * 0.04;
                c.d.pose = pose;
                c.d.lids = 0.1;
                c.d.ears = EarMode::Side;
                c.d.tail = TailMode::Posture;
                c.out.purr = 0.4;
                if being {
                    self.got = true;
                } else if self.got {
                    // It has finished: her turn, if she has not had it yet.
                    if self.gave {
                        return end(c, self);
                    }
                    self.stage = Groom2::Give;
                    self.t = 0.0;
                    self.len = Self::give_len(c);
                } else if self.t > self.len {
                    // Nobody came to lick her (or nobody answered).
                    return end(c, self);
                }
                if (p.pos.x - c.body.pos.x).abs() > FACE_TO_FACE * 3.0 * s && self.got {
                    return end(c, self);
                }
            }
        }
        true
    }
}

// ---- a play chase -----------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum Role {
    /// A play bow: "chase me".
    Bow,
    /// Waiting for the friend to start.
    Ready,
    Chase,
    /// Caught up: a quick lunge, then it is the other one's turn.
    Tag,
    Flee,
}

/// Bow, chase, get caught, chase back: a few rounds, and then it is over.
pub struct PlayChase {
    friend: AnimalId,
    role: Role,
    t: f32,
    total: f32,
    retarget: f32,
    rounds: u32,
    max_rounds: u32,
    /// While fleeing: the friend has been seen chasing (so it not chasing any more is a tag).
    seen_chase: bool,
    /// While fleeing: she has stopped and waits for the chaser.
    waiting: bool,
    /// How long the friend has not been playing.
    lost: f32,
}

impl PlayChase {
    pub fn new(friend: AnimalId, bows: bool) -> PlayChase {
        PlayChase {
            friend,
            role: if bows { Role::Bow } else { Role::Ready },
            t: 0.0,
            total: 0.0,
            retarget: 0.0,
            rounds: 0,
            max_rounds: 5,
            seen_chase: false,
            waiting: false,
            lost: 0.0,
        }
    }

    fn start_flee(&mut self, c: &mut Ctx, p: &Peer) {
        self.role = Role::Flee;
        self.t = 0.0;
        self.seen_chase = false;
        self.waiting = false;
        let s = c.scale();
        let Some(i) = c.body.platform(c.w) else {
            self.waiting = true;
            return;
        };
        let pl = c.w.platforms[i].clone();
        let away = if c.body.pos.x >= p.pos.x { 1.0 } else { -1.0 };
        let room = if away > 0.0 { pl.x1 - c.body.pos.x } else { c.body.pos.x - pl.x0 } - 14.0 * s;
        let run = (c.rng.range(150.0, 300.0) * s).min(room);
        if run < 40.0 * s {
            // Cornered: no way to run, so she crouches and waits to be caught.
            self.waiting = true;
            return;
        }
        let at = v2(pl.clamp(c.body.pos.x + away * run), pl.y);
        if !c.body.go(c.w, c.g, Goal { surface: pl.surface, at }, Gait::Run) {
            self.waiting = true;
        }
    }
}

impl Act for PlayChase {
    fn kind(&self) -> Kind {
        Kind::PlayChase
    }
    fn calm(&self) -> bool {
        false
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        self.total += c.dt;
        self.t += c.dt;
        let me = c.s.id;
        let done = |c: &mut Ctx, this: &PlayChase| {
            c.body.stop();
            if this.rounds > 0 {
                c.bonds.meet(this.friend, Outcome::Good, c.s.now);
            }
            c.needs.play = (c.needs.play - 0.35).max(0.0);
            c.out.next = Some(rest_or_groom(c));
            false
        };
        let Some(p) = peer(c, self.friend).cloned() else { return done(c, self) };
        let s = c.scale();
        if self.total > 45.0 || p.stage >= Stage::Offended || matches!(p.gesture, Gesture::Hiss(_)) || c.w.platform_below(v2(p.pos.x, p.pos.y - 2.0), 4.0).is_none() {
            return done(c, self);
        }
        // It has stopped playing (or never started).
        if !matches!(self.role, Role::Bow | Role::Ready) {
            self.lost = if p.kind == Kind::PlayChase { 0.0 } else { self.lost + c.dt };
            if self.lost > 2.5 {
                return done(c, self);
            }
        }
        let level = (p.pos.y - c.body.pos.y).abs() < 12.0 * s;
        let close = level && (p.pos.x - c.body.pos.x).abs() <= CAUGHT * s;
        match self.role {
            Role::Bow => {
                c.body.stop();
                face(c, &p);
                let k = smooth01((self.t * 4.0).min(1.0));
                c.d.pose = Pose::stand().lerp(&Pose::wiggle_crouch((self.t * TAU * 2.4).sin() * k, 0.0), k);
                c.d.ears = EarMode::Forward;
                c.d.tail = TailMode::Twitch;
                c.d.arousal = 0.8;
                look_at(c, &p, 0.9);
                c.out.gesture = Gesture::Bow(self.friend);
                if self.t > 2.2 {
                    self.role = Role::Chase;
                    self.t = 0.0;
                }
            }
            Role::Ready => {
                c.body.stop();
                face(c, &p);
                c.d.pose = Pose::crouch();
                c.d.ears = EarMode::Forward;
                c.d.tail = TailMode::Twitch;
                c.d.arousal = 0.7;
                look_at(c, &p, 0.9);
                if p.gesture == Gesture::Chase(me) {
                    self.start_flee(c, &p);
                } else if self.t > 8.0 {
                    return done(c, self);
                }
            }
            Role::Chase => {
                // (The one who ran gets a second's head start.)
                if close && self.t > 1.0 {
                    c.body.stop();
                    self.role = Role::Tag;
                    self.t = 0.0;
                    c.say(crate::voice::Call::Trill, true);
                } else if self.t > 10.0 {
                    return done(c, self);
                } else {
                    self.retarget -= c.dt;
                    if self.retarget <= 0.0 || !c.body.busy_moving() {
                        self.retarget = 0.4;
                        match spot_beside(c, &p, 38.0) {
                            Some(goal) if c.body.go(c.w, c.g, goal, Gait::Run) => {}
                            _ => return done(c, self),
                        }
                    }
                    c.walking();
                    c.out.gesture = Gesture::Chase(self.friend);
                    c.out.lively = 1.0;
                    look_at(c, &p, 0.6);
                }
            }
            Role::Tag => {
                face(c, &p);
                let k = smooth01((self.t * 10.0).min(1.0)) * (1.0 - smooth01(((self.t - 0.2) * 12.0).clamp(0.0, 1.0)));
                c.d.pose = Pose::stand().lerp(&Pose::wiggle_crouch(0.0, k), 1.0);
                c.d.direct_legs = true;
                c.d.ears = EarMode::Forward;
                c.d.arousal = 1.0;
                c.out.gesture = Gesture::Chase(self.friend);
                if self.t > 0.4 {
                    self.rounds += 1;
                    if self.rounds >= self.max_rounds {
                        return done(c, self);
                    }
                    self.start_flee(c, &p);
                }
            }
            Role::Flee => {
                if p.gesture == Gesture::Chase(me) {
                    self.seen_chase = true;
                }
                if self.seen_chase && p.gesture != Gesture::Chase(me) {
                    // Caught, and the friend has stopped: her turn.
                    c.body.stop();
                    self.rounds += 1;
                    if self.rounds >= self.max_rounds {
                        return done(c, self);
                    }
                    self.role = Role::Chase;
                    self.t = 0.0;
                    self.retarget = 0.0;
                } else if !self.waiting && (c.body.busy_moving() || self.t < 0.3) && !c.body.stuck {
                    c.walking();
                    c.out.lively = 1.0;
                    look_at(c, &p, 0.5);
                } else {
                    // At the end of her run: turn round and crouch, ready to be caught.
                    self.waiting = true;
                    c.body.stop();
                    face(c, &p);
                    c.d.pose = Pose::crouch();
                    c.d.ears = EarMode::Forward;
                    c.d.tail = TailMode::Twitch;
                    c.d.arousal = 0.9;
                    look_at(c, &p, 0.9);
                    if !self.seen_chase && self.t > 9.0 {
                        return done(c, self);
                    }
                }
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::group::Group;
    use crate::sim::{Input, Settings};
    use crate::world::{Desk, Monitor, Rect, Window};

    const NOW: f64 = 1_700_000_000.0;
    const FRIENDS: &str = "0.9,0.8,0";

    fn desk() -> Desk {
        Desk {
            monitors: vec![Monitor { rect: Rect::new(0.0, 0.0, 1920.0, 1080.0), work: Rect::new(0.0, 0.0, 1920.0, 1040.0), scale: 2.4 }],
            windows: vec![Window { id: 1, rect: Rect::new(200.0, 700.0, 900.0, 1040.0), foreground: false, caption: 31.0, still: 500.0 }],
        }
    }

    fn input(now: f64) -> Input {
        Input { now, hour: 15.0, day: 1, cursor: v2(1800.0, 60.0), keys: 1e4, idle: 5.0, ..Default::default() }
    }

    fn pair(seed: u64, bond: &str) -> Group {
        let d = desk();
        let mut g = Group::new();
        g.add_with_id(1, Settings { seed, ..Settings::default() }, &d, Some(&format!("bindung_2={bond}\n")), NOW);
        g.add_with_id(2, Settings { seed: seed + 100, coat: 3, ..Settings::default() }, &d, Some(&format!("bindung_1={bond}\n")), NOW);
        // Both on the floor, well apart.
        g.get_mut(1).unwrap().body.pos.x = 900.0;
        g.get_mut(2).unwrap().body.pos.x = 1200.0;
        g
    }

    fn gap_cm(g: &Group) -> f32 {
        let (a, b) = (g.get(1).unwrap(), g.get(2).unwrap());
        (a.pos().x - b.pos().x).abs() / a.placement().scale
    }

    /// Let the cats fade in and see each other before anyone is asked to do anything.
    fn warm_up(g: &mut Group, i: &mut Input) {
        run(g, i, 3.0, |_, _| {});
    }

    /// Run `seconds`, calling `watch(now_seconds, group, input)` after every step.
    fn run(g: &mut Group, from: &mut Input, seconds: f32, mut watch: impl FnMut(f32, &mut Group)) {
        let dt = 0.1;
        let mut t = 0.0;
        while t < seconds {
            from.now += dt as f64;
            g.update(dt, from);
            t += dt;
            watch(t, g);
        }
    }

    #[test]
    fn cats_do_not_walk_through_each_other_and_nobody_freezes() {
        // One sleeps in the middle of the floor, the other wants to go across.
        let mut g = pair(5, "0.5,0.3,0");
        g.get_mut(2).unwrap().suggest(Kind::Nap);
        let mut i = input(NOW);
        run(&mut g, &mut i, 20.0, |_, _| {});
        let target = g.get(2).unwrap().pos().x + 400.0;
        let mut min_gap = f32::MAX;
        let mut longest_wait = 0.0f32;
        let mut turned = false;
        for step in 0..600 {
            let a = g.get_mut(1).unwrap();
            if a.body.pos.x < target - 50.0 && step % 20 == 0 && !a.body.busy_moving() && step < 300 {
                a.body.walk_to(target, crate::anim::Gait::Walk);
            }
            i.now += 0.1;
            g.update(0.1, &i);
            min_gap = min_gap.min(gap_cm(&g));
            let a = g.get(1).unwrap();
            longest_wait = longest_wait.max(a.body.held_back);
            turned |= a.body.gave_way;
        }
        assert!(min_gap >= 29.0, "walked into the other: {min_gap} cm apart");
        assert!(longest_wait < 8.0, "waited {longest_wait} s");
        assert!(turned, "she should have given up and turned away");
    }

    #[test]
    fn two_cats_meeting_head_on_resolve_it() {
        let mut g = pair(8, "0.5,0.3,0");
        let mut i = input(NOW);
        let mut min_gap = f32::MAX;
        for step in 0..400 {
            for (id, to) in [(1u32, 1300.0), (2, 800.0)] {
                let c = g.get_mut(id).unwrap();
                if !c.body.busy_moving() && step < 300 && c.body.held_back == 0.0 {
                    c.body.walk_to(to, crate::anim::Gait::Walk);
                }
            }
            i.now += 0.1;
            g.update(0.1, &i);
            min_gap = min_gap.min(gap_cm(&g));
        }
        assert!(min_gap >= 26.0, "{min_gap}");
        assert!(g.iter().all(|c| c.body.held_back < 8.0));
    }

    #[test]
    fn a_tired_friend_lies_down_next_to_a_sleeping_one() {
        // Not every time (she may have her own plans or a nap of her own first), but in most
        // afternoons; and when it happens they lie touching, not on top of each other.
        let mut joined = 0;
        for seed in 3..9u64 {
            let mut g = pair(seed, FRIENDS);
            g.get_mut(2).unwrap().needs.energy = 0.2;
            g.get_mut(2).unwrap().suggest(Kind::Nap);
            g.get_mut(1).unwrap().needs.energy = 0.6;
            let mut i = input(NOW);
            let (mut both, mut closest) = (false, f32::MAX);
            run(&mut g, &mut i, 1800.0, |_, g| {
                let (a, b) = (g.get(1).unwrap(), g.get(2).unwrap());
                if a.is_asleep() && b.is_asleep() && a.activity() == Kind::NapTogether {
                    both = true;
                    closest = closest.min(gap_cm(g));
                }
            });
            if both {
                joined += 1;
                assert!((34.0..=46.0).contains(&closest), "seed {seed}: touching, not overlapping: {closest} cm");
            }
        }
        assert!(joined >= 3, "only {joined} of 6 joined their sleeping friend");
    }

    #[test]
    fn strangers_do_not_nap_together() {
        let mut g = pair(3, "0,0,0");
        g.get_mut(2).unwrap().needs.energy = 0.2;
        g.get_mut(2).unwrap().suggest(Kind::Nap);
        g.get_mut(1).unwrap().needs.energy = 0.6;
        let mut i = input(NOW);
        run(&mut g, &mut i, 1800.0, |_, g| assert!(g.iter().all(|c| c.activity() != Kind::NapTogether)));
    }

    #[test]
    fn friends_groom_each_other_in_turn_and_it_ends() {
        let mut g = pair(4, FRIENDS);
        let mut i = input(NOW);
        warm_up(&mut g, &mut i);
        g.get_mut(1).unwrap().suggest(Kind::Allogroom);
        let (mut gave, mut closest) = ([false; 2], f32::MAX);
        let (mut started, mut ended) = (None, None);
        run(&mut g, &mut i, 90.0, |t, g| {
            let both = g.iter().all(|c| c.activity() == Kind::Allogroom);
            if both {
                started.get_or_insert(t);
                closest = closest.min(gap_cm(g));
                for c in g.iter() {
                    if matches!(c.peer().gesture, Gesture::Groom(_)) {
                        gave[c.id as usize - 1] = true;
                    }
                }
            } else if started.is_some() && ended.is_none() && g.iter().all(|c| c.activity() != Kind::Allogroom) {
                ended = Some(t);
            }
        });
        assert!(gave[0] && gave[1], "both should lick: {gave:?}");
        assert!(closest >= 29.0 && closest < 45.0, "{closest}");
        let (s, e) = (started.unwrap(), ended.expect("grooming never ended"));
        assert!(e - s < 60.0, "{} s", e - s);
        assert!(g.get(1).unwrap().bonds().get(2).affinity > 0.8);
    }

    #[test]
    fn a_play_chase_swaps_roles_and_ends_on_its_own() {
        let mut g = pair(6, FRIENDS);
        let mut i = input(NOW);
        warm_up(&mut g, &mut i);
        g.get_mut(1).unwrap().suggest(Kind::PlayChase);
        let (mut chased, mut started, mut ended, mut min_gap) = ([false; 2], None, None, f32::MAX);
        run(&mut g, &mut i, 90.0, |t, g| {
            if g.iter().any(|c| c.activity() == Kind::PlayChase) {
                started.get_or_insert(t);
                min_gap = min_gap.min(gap_cm(g));
                for c in g.iter() {
                    if matches!(c.peer().gesture, Gesture::Chase(_)) {
                        chased[c.id as usize - 1] = true;
                    }
                }
            } else if started.is_some() && ended.is_none() {
                ended = Some(t);
            }
        });
        assert!(chased[0] && chased[1], "both should have chased: {chased:?}");
        assert!(min_gap >= 29.0, "{min_gap}");
        let e = ended.expect("the chase never ended") - started.unwrap();
        assert!(e < 50.0, "{e} s");
    }

    #[test]
    fn friends_do_these_things_now_and_then_but_rarely() {
        let mut starts = [0u32; 3];
        for seed in [11u64, 12] {
            let mut g = pair(seed, FRIENDS);
            for c in g.iter_mut() {
                c.needs.energy = 0.45;
            }
            let mut i = input(NOW);
            let mut last = [Kind::Rest; 2];
            run(&mut g, &mut i, 3.0 * 3600.0, |_, g| {
                for c in g.iter() {
                    let (k, slot) = (c.activity(), c.id as usize - 1);
                    if k != last[slot] {
                        match k {
                            Kind::NapTogether => starts[0] += 1,
                            Kind::Allogroom => starts[1] += 1,
                            Kind::PlayChase => starts[2] += 1,
                            _ => {}
                        }
                        last[slot] = k;
                    }
                }
            });
        }
        // Six cat-hours in all: each at most a handful of times, and together they do happen.
        assert!(starts.iter().all(|&n| n <= 24), "{starts:?}");
        assert!(starts.iter().sum::<u32>() > 0, "{starts:?}");
    }

    #[test]
    fn a_single_cat_never_does_any_of_it() {
        let d = desk();
        let mut g = Group::new();
        g.add_with_id(0, Settings { seed: 9, ..Settings::default() }, &d, None, NOW);
        let mut i = input(NOW);
        run(&mut g, &mut i, 4.0 * 3600.0, |_, g| {
            let c = g.get(0).unwrap();
            assert!(!matches!(c.activity(), Kind::NapTogether | Kind::Allogroom | Kind::PlayChase));
            assert!(c.body.others.is_empty());
        });
        // Even when asked, with nobody there it comes to nothing.
        g.get_mut(0).unwrap().suggest(Kind::PlayChase);
        run(&mut g, &mut i, 10.0, |_, g| assert_ne!(g.get(0).unwrap().activity(), Kind::PlayChase));
    }
}
