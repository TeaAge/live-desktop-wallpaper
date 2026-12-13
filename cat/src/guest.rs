//! Guests: now and then someone drops by for a few minutes. Usually one of three neighbour cats
//! that she gets to know over the weeks, sometimes a cat nobody has seen before, a hedgehog in
//! the evening, a robin in the daytime, a butterfly in the warm hours or a snail in the damp
//! of the evening and the early morning, a firefly late at night, a ladybird by day. They walk in from the edge of the screen and leave the
//! way they came. Never more than one at a time.
//!
//! [`Schedule`] says when and who; [`Guest`] is the visit itself. The host only has to give it a
//! window, show what [`Guest::render`] returns, and tell the cats that live here about it
//! ([`Guest::peer`], [`Guest::sighting`]).

use crate::anim::Gait;
use crate::body::Goal;
use crate::brain::{Act, Ctx, Kind, Rest, RestAct, Travel};
use crate::critter::{floor_edge, Critter, Sighting, Species};
use crate::math::*;
use crate::raster::Image;
use crate::rig::Pose;
use crate::rng::Rng;
use crate::sim::{Cat, Event, Input, Settings};
use crate::social::{AnimalId, Notice, Peer};
use crate::world::{Desk, World};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    /// One of the neighbours, 0..[`FRIENDS`]: always the same cat, and they remember each other.
    Friend(u8),
    /// A cat from further away.
    Stranger,
    Hedgehog,
    Robin,
    Butterfly,
    Snail,
    Firefly,
    Ladybird,
}

/// How many neighbour cats there are.
pub const FRIENDS: u8 = 3;
/// The neighbours' ids start here (the cats that live here have ids below 100).
pub const FRIEND_ID: AnimalId = 101;
/// Every stranger has this id; nobody remembers them.
pub const STRANGER_ID: AnimalId = 199;

/// The shortest and longest pause between two visits, in seconds of someone being at the
/// computer: 0 rare, 1 normal, 2 often.
pub fn pause_range(frequency: u8) -> (f32, f32) {
    match frequency {
        0 => (150.0 * 60.0, 270.0 * 60.0),
        1 => (50.0 * 60.0, 110.0 * 60.0),
        _ => (20.0 * 60.0, 45.0 * 60.0),
    }
}

/// What decides whether someone may come now.
#[derive(Clone, Copy, Debug)]
pub struct Welcome {
    /// Guests are switched on.
    pub enabled: bool,
    /// A fullscreen program or game, on any screen.
    pub fullscreen: bool,
    /// Locked, screen off, remote session.
    pub away: bool,
    /// The cat is in her basket (or not on the desktop).
    pub hidden: bool,
    /// Seconds since the last keyboard or mouse input.
    pub idle: f32,
    /// Local hour, 0..24.
    pub hour: f32,
}

impl Welcome {
    pub fn now(&self) -> bool {
        self.enabled && !self.fullscreen && !self.away && !self.hidden && self.idle < 300.0
    }
}

/// Someone is at the door.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Invitation {
    pub who: Who,
    /// Seconds they mean to stay.
    pub stay: f32,
    /// For their dice.
    pub seed: u64,
}

/// When the next one comes, and who it is.
#[derive(Clone, Debug)]
pub struct Schedule {
    rng: Rng,
    frequency: u8,
    wait: f32,
    last: Option<Who>,
}

impl Schedule {
    pub fn new(seed: u64, frequency: u8) -> Schedule {
        let mut rng = Rng::new(seed);
        let (lo, hi) = pause_range(frequency);
        // The first one a little sooner.
        let wait = rng.range(lo, hi) * rng.range(0.4, 0.8);
        Schedule { rng, frequency, wait, last: None }
    }

    pub fn set_frequency(&mut self, frequency: u8) {
        if frequency != self.frequency {
            self.frequency = frequency;
            self.again();
        }
    }

    /// Draw a new pause from now.
    pub fn again(&mut self) {
        let (lo, hi) = pause_range(self.frequency);
        self.wait = self.rng.range(lo, hi);
    }

    /// The next one comes in `seconds` (for trying it out).
    pub fn soon(&mut self, seconds: f32) {
        self.wait = seconds;
    }

    /// Seconds still to go.
    pub fn wait(&self) -> f32 {
        self.wait
    }

    /// `dt` seconds have passed. `occupied`: someone is visiting already. The clock only runs
    /// while a guest would be welcome.
    pub fn tick(&mut self, dt: f32, w: &Welcome, occupied: bool) -> Option<Invitation> {
        if occupied || !w.now() {
            return None;
        }
        self.wait -= dt.clamp(0.0, 1.0);
        if self.wait > 0.0 {
            return None;
        }
        self.again();
        let who = self.pick(w.hour);
        Some(self.invite(who))
    }

    /// An invitation for `who`, now.
    pub fn invite(&mut self, who: Who) -> Invitation {
        self.last = Some(who);
        let stay = match who {
            Who::Friend(_) => self.rng.range(4.0, 8.0),
            Who::Stranger => self.rng.range(3.0, 5.0),
            Who::Hedgehog => self.rng.range(1.5, 3.0),
            Who::Robin => self.rng.range(1.0, 2.0),
            Who::Butterfly => self.rng.range(1.5, 3.0),
            Who::Snail => self.rng.range(2.0, 3.5),
            Who::Firefly => self.rng.range(1.5, 3.0),
            Who::Ladybird => self.rng.range(1.5, 3.0),
        } * 60.0;
        Invitation { who, stay, seed: (u64::from(self.rng.u32()) << 32) | u64::from(self.rng.u32()) }
    }

    /// Any of the neighbours.
    pub fn some_friend(&mut self) -> Who {
        Who::Friend(self.rng.below(FRIENDS as usize) as u8)
    }

    fn pick(&mut self, hour: f32) -> Who {
        // Hedgehogs come out in the dark, robins in daylight, butterflies in the warm hours,
        // snails when it is damp: the evening, the night and the early morning; fireflies late
        // at night, ladybirds by day.
        let evening = !(6.0..17.5).contains(&hour);
        let daytime = !evening;
        let warm = (10.0..17.0).contains(&hour);
        let damp = !(9.0..19.0).contains(&hour);
        let late = !(3.0..21.0).contains(&hour);
        let all = [Who::Friend(0), Who::Friend(1), Who::Friend(2), Who::Stranger, Who::Hedgehog, Who::Robin, Who::Butterfly, Who::Snail, Who::Firefly, Who::Ladybird];
        let mut weights = [0.2, 0.17, 0.13, 0.1, if evening { 0.4 } else { 0.08 }, if daytime { 0.32 } else { 0.03 }, if warm { 0.16 } else { 0.0 }, if damp { 0.14 } else { 0.0 }, if late { 0.14 } else { 0.0 }, if (9.0..18.0).contains(&hour) { 0.12 } else { 0.0 }];
        for (w, who) in weights.iter_mut().zip(all) {
            if self.last == Some(who) {
                *w *= 0.3;
            }
        }
        all[self.rng.weighted(&weights)]
    }
}

/// How a visiting cat looks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face {
    pub id: AnimalId,
    pub seed: u64,
    /// Never the same pack cat as the one who lives here.
    pub coat: usize,
}

fn mix(a: u64, b: u64) -> u64 {
    let mut x = a ^ b.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x ^= x >> 31;
    x = x.wrapping_mul(0xff51_afd7_ed55_8ccd);
    x ^ (x >> 29)
}

/// The face of a visiting cat. The neighbours depend only on whom they visit (`home_seed`,
/// `home_coat`), so they stay the same; a stranger depends on `draw`.
pub fn face(who: Who, home_seed: u64, home_coat: usize, draw: u64) -> Face {
    let own = crate::sprites::tint_for(home_coat).cat;
    // One coat per pack cat that is not hers.
    let mut others: Vec<usize> = Vec::new();
    for coat in [2, 3, 5, 6, 1, 8] {
        let cat = crate::sprites::tint_for(coat).cat;
        if cat != own && !others.iter().any(|&o| crate::sprites::tint_for(o).cat == cat) {
            others.push(coat);
        }
    }
    match who {
        Who::Friend(n) => {
            let n = n % FRIENDS;
            let first = (mix(home_seed, 17) % others.len() as u64) as usize;
            Face { id: FRIEND_ID + AnimalId::from(n), seed: mix(home_seed, 1000 + u64::from(n)).max(1), coat: others[(first + n as usize) % others.len()] }
        }
        _ => Face { id: STRANGER_ID, seed: draw.max(1), coat: others[(mix(draw, 3) % others.len() as u64) as usize] },
    }
}

enum Body {
    Cat(Box<Cat>),
    Critter(Box<Critter>),
}

/// One visit.
pub struct Guest {
    pub who: Who,
    body: Body,
    age: f32,
    stay: f32,
    /// Seconds since it was time to go.
    leaving: Option<f32>,
    /// Seconds nobody could see it.
    unseen: f32,
    /// For the animals' fading in and out (the cats do their own).
    fade: f32,
    hour: f32,
    gone: bool,
    /// The desktop the animals walk on (rebuilt when the windows change).
    world: World,
    /// The cat house wallpaper is running: as dark at night as its cats.
    pub room_light: bool,
}

/// What a guest needs to know about the home it visits.
#[derive(Clone, Copy)]
pub struct Home<'a> {
    /// The settings of the cat who lives here.
    pub settings: &'a Settings,
    pub desk: &'a Desk,
    /// Where she is.
    pub at: V2,
    pub now: f64,
}

impl Guest {
    /// Someone comes in. `memory`: what a neighbour remembers from last time.
    pub fn arrive(invitation: Invitation, home: Home, memory: Option<&str>) -> Guest {
        let Invitation { who, stay, seed } = invitation;
        let mut rng = Rng::new(seed);
        // Usually from the nearer side, so that they meet.
        let nearer = match (floor_edge_x(home.desk, -1.0), floor_edge_x(home.desk, 1.0)) {
            (Some(l), Some(r)) => {
                if (home.at.x - l).abs() < (home.at.x - r).abs() {
                    -1.0
                } else {
                    1.0
                }
            }
            _ => 1.0,
        };
        let side = if rng.chance(0.75) { nearer } else { -nearer };
        let world = World::build(home.desk, 32.0);
        let body = match who {
            Who::Friend(_) | Who::Stranger => {
                let f = face(who, home.settings.seed, home.settings.coat, seed);
                let settings = Settings { seed: f.seed, coat: f.coat, sounds: false, play_sounds: false, trees: false, ..home.settings.clone() };
                let mut cat = Cat::new(settings, home.desk, memory, home.now);
                cat.id = f.id;
                cat.walk_in(side);
                Body::Cat(Box::new(cat))
            }
            Who::Hedgehog | Who::Robin | Who::Butterfly | Who::Snail | Who::Firefly | Who::Ladybird => {
                let species = match who {
                    Who::Firefly => Species::Firefly,
                    Who::Ladybird => Species::Ladybird,
                    Who::Hedgehog => Species::Hedgehog,
                    Who::Robin => Species::Robin,
                    Who::Snail => Species::Snail,
                    _ => Species::Butterfly,
                };
                Body::Critter(Box::new(Critter::arrive(species, &world, home.at, side, stay, seed)))
            }
        };
        Guest { who, body, age: 0.0, stay, leaving: None, unseen: 0.0, fade: 1.0, hour: 12.0, gone: false, world, room_light: false }
    }

    /// The visiting cat, if it is one.
    pub fn cat(&self) -> Option<&Cat> {
        match &self.body {
            Body::Cat(c) => Some(c),
            Body::Critter(_) => None,
        }
    }

    pub fn cat_mut(&mut self) -> Option<&mut Cat> {
        match &mut self.body {
            Body::Cat(c) => Some(c),
            Body::Critter(_) => None,
        }
    }

    /// What the cats that live here see of a visiting cat.
    pub fn peer(&self) -> Option<Peer> {
        self.cat().filter(|c| c.visible() && !self.gone).map(Cat::peer)
    }

    /// What they see of a visiting animal.
    pub fn sighting(&self) -> Option<Sighting> {
        match &self.body {
            Body::Critter(c) if self.fade > 0.5 && !self.gone => c.sighting(),
            _ => None,
        }
    }

    /// A paw of one of the cats came close.
    pub fn poke(&mut self) {
        if let Body::Critter(c) = &mut self.body {
            c.poke(&self.world);
        }
    }

    /// The windows or screens changed.
    pub fn set_desk(&mut self, desk: &Desk) {
        self.world = World::build(desk, 32.0);
        if let Body::Cat(c) = &mut self.body {
            c.set_desk(desk);
        }
    }

    /// Time to go home.
    pub fn send_home(&mut self) {
        self.leaving.get_or_insert(0.0);
    }

    pub fn leaving(&self) -> bool {
        self.leaving.is_some()
    }

    /// The visit is over; the host can let go of its window.
    pub fn gone(&self) -> bool {
        self.gone
    }

    /// Advance. `hosts`: the cats that live here.
    pub fn update(&mut self, dt: f32, input: &Input, hosts: &[Peer]) {
        if self.gone {
            return;
        }
        let dt = dt.clamp(0.0, 0.25);
        self.hour = input.hour;
        self.age += dt;
        let invisible = input.fullscreen || input.away;
        self.unseen = if invisible { self.unseen + dt } else { 0.0 };
        // Behind a game or a locked screen they do not wait around.
        if self.unseen > 30.0 {
            self.gone = true;
            return;
        }
        if self.age > self.stay {
            self.send_home();
        }
        if let Some(t) = self.leaving.as_mut() {
            *t += dt;
        }
        let overdue = self.leaving.is_some_and(|t| t > 150.0);
        match &mut self.body {
            Body::Cat(cat) => {
                cat.room_light = self.room_light;
                cat.set_peers(hosts.to_vec());
                if let Some(t) = self.leaving {
                    // Not in the middle of a fall or a fright, and again if something got in
                    // the way.
                    if !overdue && !cat.hidden && !cat.making_an_entrance() && cat.body.on_ground() && !cat.is_asleep() {
                        cat.walk_out();
                    }
                    // Fast asleep, or no way to the edge: she slips away.
                    if (overdue || cat.is_asleep() && t > 20.0) && !cat.hidden {
                        cat.event(Event::Hide, input);
                    }
                }
                // A guest is shy: it takes no notice of the mouse.
                let shy = Input { cursor: v2(-1e5, -1e5), button: false, ..*input };
                cat.update(dt, &shy);
                self.fade = cat.opacity();
                if cat.has_left() || cat.hidden && cat.opacity() <= 0.0 {
                    self.gone = true;
                }
            }
            Body::Critter(critter) => {
                self.fade = approach(self.fade, if invisible { 0.0 } else { 1.0 }, dt * 2.5);
                if self.leaving.is_some() {
                    critter.leave(&self.world);
                }
                // A sleeping cat frightens nobody.
                let awake: Vec<V2> = hosts.iter().filter(|p| !p.asleep).map(|p| p.pos).collect();
                critter.update(dt, &self.world, &awake, input.cursor);
                let (done, going) = (critter.gone(), critter.leaving());
                if going {
                    self.leaving.get_or_insert(0.0);
                }
                self.gone = done || overdue;
            }
        }
    }

    /// Draw the guest; `None` while there is nothing to see.
    pub fn render(&mut self) -> Option<(&Image, (i32, i32))> {
        if self.gone || self.fade <= 0.0 {
            return None;
        }
        match &mut self.body {
            Body::Cat(c) => c.render(),
            Body::Critter(c) => Some(c.render(self.hour, self.room_light)),
        }
    }

    pub fn opacity(&self) -> f32 {
        self.fade
    }

    /// Frames per second the visit needs.
    pub fn fps(&self) -> f32 {
        match &self.body {
            Body::Cat(c) => c.fps(),
            Body::Critter(c) => c.fps(),
        }
    }
}

fn floor_edge_x(desk: &Desk, side: f32) -> Option<f32> {
    let xs = desk.monitors.iter().map(|m| if side < 0.0 { m.rect.l } else { m.rect.r });
    if side < 0.0 {
        xs.reduce(f32::min)
    } else {
        xs.reduce(f32::max)
    }
}

// ---- walking in and out -----------------------------------------------------------------------

/// How far inside the screen edge she stands when she is "just in", cm.
pub(crate) const JUST_IN: f32 = 14.0;
/// How far she is shifted to be fully outside from there, cm.
pub(crate) const FULLY_OUT: f32 = 42.0;
/// Walking speed through the edge, cm/s.
const THROUGH: f32 = 30.0;

/// Walk on the spot while the picture moves: the body itself cannot leave the screen.
fn step_through(c: &mut Ctx) {
    c.d.pose = Pose::stand();
    c.d.speed = THROUGH;
    c.d.gait = Gait::Walk;
    // The body slows a cat without a goal down by this much before the picture is chosen.
    c.body.speed = THROUGH + 300.0 * c.dt;
}

/// Coming in through the side of the screen, then over to say hello.
pub(crate) struct Arrive {
    /// The edge: −1 left, +1 right.
    side: f32,
    gone: f32,
}

impl Arrive {
    pub(crate) fn new(side: f32) -> Arrive {
        Arrive { side, gone: 0.0 }
    }
}

impl Act for Arrive {
    fn kind(&self) -> Kind {
        Kind::Travel
    }
    fn calm(&self) -> bool {
        false
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        let s = c.scale();
        self.gone += THROUGH * c.dt;
        let left = (FULLY_OUT - self.gone).max(0.0);
        c.out.staged = true;
        c.out.shift = v2(self.side * left * s, 0.0);
        step_through(c);
        if left > 0.0 {
            return true;
        }
        c.body.speed = 0.0;
        c.out.next = Some(first_steps(c, self.side));
        false
    }
}

/// Inside: over towards whoever lives here (stopping at a polite distance), or just a few steps
/// in to look around.
fn first_steps(c: &mut Ctx, side: f32) -> Box<dyn Act> {
    let s = c.scale();
    let host = c.s.peers.iter().min_by(|a, b| (a.pos - c.body.pos).len().total_cmp(&(b.pos - c.body.pos).len())).cloned();
    let inward = -side;
    let (x, y, greet) = match &host {
        Some(h) if !h.asleep => {
            let stop = h.pos.x - (h.pos.x - c.body.pos.x).signum() * c.rng.range(110.0, 170.0) * s;
            (stop, h.pos.y, Some(h.id))
        }
        _ => (c.body.pos.x + inward * c.rng.range(80.0, 220.0) * s, c.body.pos.y, None),
    };
    let then: Box<dyn Act> = match greet {
        Some(id) => Box::new(Notice::new(c.rng, id)),
        None => Box::new(RestAct::new(c.rng, Rest::Sit, 12.0)),
    };
    match c.w.platform_below(v2(x, y - 2.0), 4.0).or_else(|| c.body.platform(c.w)) {
        Some(i) => {
            let p = &c.w.platforms[i];
            Box::new(Travel::new(Goal { surface: p.surface, at: v2(p.clamp(x), p.y) }, Gait::Walk, then))
        }
        None => then,
    }
}

/// To the nearer side of the screen, and out.
pub(crate) struct Depart {
    side: f32,
    /// Walking out through the edge: how far, cm.
    out: Option<f32>,
    t: f32,
    tries: u32,
}

impl Depart {
    pub(crate) fn new() -> Depart {
        Depart { side: 0.0, out: None, t: 0.0, tries: 0 }
    }
}

impl Act for Depart {
    fn kind(&self) -> Kind {
        Kind::Travel
    }
    fn calm(&self) -> bool {
        false
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        self.t += c.dt;
        c.out.staged = true;
        let s = c.scale();
        if self.side == 0.0 {
            self.side = if c.body.pos.x < c.w.bounds.center().x { -1.0 } else { 1.0 };
        }
        if let Some(gone) = self.out.as_mut() {
            *gone += THROUGH * c.dt;
            c.out.shift = v2(self.side * gone.min(FULLY_OUT + 4.0) * s, 0.0);
            if *gone >= FULLY_OUT {
                c.out.gone = true;
            }
            step_through(c);
            return true;
        }
        let Some((edge, floor, _)) = floor_edge(c.w, self.side) else {
            c.out.gone = true;
            return true;
        };
        let door = v2(edge - self.side * JUST_IN * s, floor);
        let there = c.body.on_ground() && (c.body.pos - door).len() < 4.0 * s;
        if there && !c.body.busy_moving() {
            c.body.turn(self.side, true);
            self.out = Some(0.0);
        } else if !c.body.busy_moving() {
            self.tries += 1;
            let goal = c.w.platform_below(v2(door.x, door.y - 2.0), 4.0).map(|i| Goal { surface: c.w.platforms[i].surface, at: door });
            let going = goal.is_some_and(|g| c.body.go(c.w, c.g, g, Gait::Walk));
            if !going || self.tries > 6 {
                c.out.gone = true;
            }
        }
        // Long way: no dawdling, but no endless trek either.
        if self.t > 90.0 {
            c.out.gone = true;
        }
        c.walking();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{Monitor, Rect};

    const NOW: f64 = 1_700_000_000.0;

    fn desk() -> Desk {
        Desk { monitors: vec![Monitor { rect: Rect::new(0.0, 0.0, 1920.0, 1080.0), work: Rect::new(0.0, 0.0, 1920.0, 1040.0), scale: 2.4 }], windows: Vec::new() }
    }

    fn welcome() -> Welcome {
        Welcome { enabled: true, fullscreen: false, away: false, hidden: false, idle: 3.0, hour: 15.0 }
    }

    fn input(now: f64) -> Input {
        Input { now, hour: 15.0, day: 1, cursor: v2(1800.0, 60.0), keys: 1e4, idle: 5.0, ..Default::default() }
    }

    /// Hours of waiting, second by second: when did someone ring?
    fn rings(s: &mut Schedule, hours: u32, w: &Welcome) -> Vec<(u32, Invitation)> {
        (0..hours * 3600).filter_map(|t| s.tick(1.0, w, false).map(|i| (t, i))).collect()
    }

    #[test]
    fn guests_come_at_random_intervals_that_follow_the_setting() {
        for frequency in 0..3 {
            let mut s = Schedule::new(4, frequency);
            let rings = rings(&mut s, 200, &welcome());
            let gaps: Vec<f32> = rings.windows(2).map(|w| (w[1].0 - w[0].0) as f32).collect();
            let (lo, hi) = pause_range(frequency);
            assert!(gaps.len() > 20, "{}", gaps.len());
            assert!(gaps.iter().all(|&g| g >= lo - 2.0 && g <= hi + 2.0), "{frequency}: {gaps:?}");
            let (min, max) = gaps.iter().fold((f32::MAX, 0.0f32), |(a, b), &g| (a.min(g), b.max(g)));
            assert!(max - min > (hi - lo) * 0.5, "not always the same pause");
        }
        // Even "often" is not more than a few an hour.
        assert!(pause_range(2).0 >= 15.0 * 60.0);
    }

    #[test]
    fn different_guests_turn_up_and_hedgehogs_prefer_the_evening() {
        let count = |hour: f32| {
            let mut s = Schedule::new(8, 2);
            let all = rings(&mut s, 400, &Welcome { hour, ..welcome() });
            let of = |f: fn(Who) -> bool| all.iter().filter(|r| f(r.1.who)).count() as f32 / all.len() as f32;
            (of(|w| matches!(w, Who::Friend(_))), of(|w| w == Who::Stranger), of(|w| w == Who::Hedgehog), of(|w| w == Who::Robin))
        };
        let (friends, strangers, hedgehogs, robins) = count(12.0);
        assert!(friends > 0.35 && strangers > 0.03 && hedgehogs > 0.03 && robins > 0.15, "{friends} {strangers} {hedgehogs} {robins}");
        let evening = count(20.0);
        assert!(evening.2 > hedgehogs * 2.0 && evening.3 < robins / 2.0, "{evening:?}");
    }

    #[test]
    fn nobody_comes_while_off_hidden_away_or_in_a_game_and_never_a_second_one() {
        let no = [
            Welcome { enabled: false, ..welcome() },
            Welcome { fullscreen: true, ..welcome() },
            Welcome { away: true, ..welcome() },
            Welcome { hidden: true, ..welcome() },
            Welcome { idle: 900.0, ..welcome() },
        ];
        for w in no {
            let mut s = Schedule::new(1, 2);
            assert!(rings(&mut s, 24, &w).is_empty(), "{w:?}");
        }
        // Someone is there already.
        let mut s = Schedule::new(1, 2);
        assert!((0..24 * 3600).all(|_| s.tick(1.0, &welcome(), true).is_none()));
    }

    #[test]
    fn someone_comes_at_night_too() {
        for hour in [23.5, 2.0, 4.0] {
            let mut s = Schedule::new(1, 2);
            assert!(!rings(&mut s, 6, &Welcome { hour, ..welcome() }).is_empty(), "{hour}");
        }
    }

    #[test]
    fn the_neighbours_stay_the_same_and_never_look_like_her() {
        for home_coat in 0..9 {
            let own = crate::sprites::tint_for(home_coat).cat;
            let faces: Vec<Face> = (0..FRIENDS).map(|n| face(Who::Friend(n), 77, home_coat, 1)).collect();
            for (n, f) in faces.iter().enumerate() {
                assert_eq!(*f, face(Who::Friend(n as u8), 77, home_coat, 999), "the same next time");
                assert_ne!(crate::sprites::tint_for(f.coat).cat, own);
                assert_eq!(f.id, FRIEND_ID + n as u32);
            }
            let cats: std::collections::HashSet<usize> = faces.iter().map(|f| crate::sprites::tint_for(f.coat).cat).collect();
            assert_eq!(cats.len(), FRIENDS as usize, "each of the three looks different");
            for draw in 0..20 {
                assert_ne!(crate::sprites::tint_for(face(Who::Stranger, 77, home_coat, draw).coat).cat, own);
            }
        }
    }

    /// A visit from start to end next to a cat that lives here.
    fn visit(who: Who, seed: u64) -> (Guest, Cat, Seen) {
        let d = desk();
        let settings = Settings { seed: 3, ..Settings::default() };
        let mut host = Cat::new(settings.clone(), &d, None, NOW);
        host.id = 1;
        let mut s = Schedule::new(seed, 1);
        let invitation = s.invite(who);
        let mut g = Guest::arrive(invitation, Home { settings: &settings, desk: &d, at: host.pos(), now: NOW }, None);
        let mut seen = Seen::default();
        let mut i = input(NOW);
        let dt = 1.0 / 20.0;
        while !g.gone() && seen.seconds < 900.0 {
            i.now += f64::from(dt);
            seen.seconds += dt;
            host.set_peers(g.peer().into_iter().collect());
            host.set_sighting(g.sighting());
            host.update(dt, &i);
            if host.take_poke() {
                g.poke();
                seen.pokes += 1;
            }
            g.update(dt, &i, &[host.peer()]);
            if let Some((img, at)) = g.render() {
                let on_screen = (at.0 + img.w as i32) > 0 && at.0 < 1920;
                if on_screen {
                    seen.visible += dt;
                    seen.first.get_or_insert(at.0 + img.w as i32 / 2);
                    seen.last = at.0 + img.w as i32 / 2;
                }
            }
            seen.host.insert(format!("{:?}", host.activity()));
        }
        (g, host, seen)
    }

    #[derive(Default)]
    struct Seen {
        seconds: f32,
        visible: f32,
        first: Option<i32>,
        last: i32,
        pokes: u32,
        host: std::collections::BTreeSet<String>,
    }

    #[test]
    fn a_neighbour_walks_in_from_the_edge_meets_her_and_walks_out_again() {
        let mut met = false;
        for seed in 1..=4 {
            let (g, host, seen) = visit(Who::Friend(0), seed);
            assert!(g.gone(), "she went home after {} s", seen.seconds);
            assert!(seen.seconds > 200.0 && seen.seconds < 700.0, "{}", seen.seconds);
            assert!(seen.visible > 150.0);
            let edge = |x: i32| x < 130 || x > 1920 - 130;
            assert!(edge(seen.first.unwrap()), "comes in at the side: {:?}", seen.first);
            assert!(edge(seen.last), "leaves at the side: {}", seen.last);
            assert!(host.bonds().get(FRIEND_ID).familiarity > 0.0, "she got to know her a bit");
            met |= ["Notice", "Approach", "Nose", "Ignore", "Hiss"].iter().any(|k| seen.host.contains(*k));
        }
        assert!(met, "in some visit they took notice of each other");
    }

    #[test]
    fn she_goes_to_look_at_a_hedgehog_and_a_robin() {
        let (mut sniffed, mut watched, mut pricked) = (false, false, false);
        for seed in 1..=6 {
            let (g, _, seen) = visit(Who::Hedgehog, seed);
            assert!(g.gone(), "{}", seen.seconds);
            sniffed |= seen.host.contains("Hedgehog");
            pricked |= seen.pokes > 0;
            let (g, _, seen) = visit(Who::Robin, seed);
            assert!(g.gone(), "{}", seen.seconds);
            watched |= seen.host.contains("Birdwatch");
        }
        assert!(sniffed && pricked && watched, "{sniffed} {pricked} {watched}");
    }

    #[test]
    fn she_watches_a_butterfly_and_bats_at_it_but_never_catches_it() {
        let (mut watched, mut batted) = (0, 0);
        for seed in 1..=6 {
            let (g, _, seen) = visit(Who::Butterfly, seed);
            assert!(g.gone(), "{}", seen.seconds);
            assert!(seen.visible > 30.0, "{}", seen.visible);
            watched += seen.host.contains("Butterfly") as u32;
            batted += (seen.pokes > 0) as u32;
        }
        assert!(watched >= 4 && batted >= 2, "watched {watched}, batted {batted}");
    }

    #[test]
    fn she_sniffs_a_snail_pats_it_gently_and_is_never_frightened() {
        let (mut sniffed, mut patted) = (0, 0);
        for seed in 1..=6 {
            let (g, _, seen) = visit(Who::Snail, seed);
            assert!(g.gone(), "{}", seen.seconds);
            assert!(seen.visible > 60.0, "{}", seen.visible);
            sniffed += seen.host.contains("Snail") as u32;
            patted += (seen.pokes > 0) as u32;
            // A snail is nothing to be afraid of.
            assert!(!seen.host.contains("Hiss") && !seen.host.contains("Flee"), "{:?}", seen.host);
        }
        assert!(sniffed >= 4 && patted >= 2, "sniffed {sniffed}, patted {patted}");
    }

    #[test]
    fn snails_come_when_it_is_damp_not_in_the_day() {
        let count = |hour: f32| {
            let mut s = Schedule::new(8, 2);
            let all = rings(&mut s, 400, &Welcome { hour, ..welcome() });
            all.iter().filter(|r| r.1.who == Who::Snail).count() as f32 / all.len() as f32
        };
        assert!(count(21.0) > 0.04, "{}", count(21.0));
        assert!(count(7.0) > 0.04, "{}", count(7.0));
        assert_eq!(count(13.0), 0.0);
    }

    #[test]
    fn she_watches_a_firefly_at_night_and_it_always_gets_away() {
        let mut watched = 0;
        for seed in 1..=6 {
            let (g, _, seen) = visit(Who::Firefly, seed);
            assert!(g.gone(), "{}", seen.seconds);
            assert!(seen.visible > 30.0, "{}", seen.visible);
            watched += seen.host.contains("Firefly") as u32;
        }
        assert!(watched >= 4, "watched {watched}");
    }

    #[test]
    fn she_creeps_up_to_a_ladybird_and_pats_it_off() {
        let (mut watched, mut patted) = (0, 0);
        for seed in 1..=6 {
            let (g, _, seen) = visit(Who::Ladybird, seed);
            assert!(g.gone(), "{}", seen.seconds);
            assert!(seen.visible > 30.0, "{}", seen.visible);
            watched += seen.host.contains("Ladybird") as u32;
            patted += (seen.pokes > 0) as u32;
        }
        assert!(watched >= 4 && patted >= 2, "watched {watched}, patted {patted}");
    }

    #[test]
    fn fireflies_come_only_late_at_night() {
        let count = |hour: f32| {
            let mut s = Schedule::new(8, 2);
            let all = rings(&mut s, 400, &Welcome { hour, ..welcome() });
            all.iter().filter(|r| r.1.who == Who::Firefly).count() as f32 / all.len() as f32
        };
        assert!(count(23.0) > 0.04, "{}", count(23.0));
        assert!(count(1.0) > 0.04, "{}", count(1.0));
        assert_eq!(count(13.0), 0.0);
        assert_eq!(count(19.0), 0.0);
    }

    #[test]
    fn butterflies_come_only_in_the_warm_hours() {
        let count = |hour: f32| {
            let mut s = Schedule::new(8, 2);
            let all = rings(&mut s, 400, &Welcome { hour, ..welcome() });
            all.iter().filter(|r| r.1.who == Who::Butterfly).count() as f32 / all.len() as f32
        };
        assert!(count(13.0) > 0.05, "{}", count(13.0));
        assert_eq!(count(21.0), 0.0);
        assert_eq!(count(7.0), 0.0);
    }

    #[test]
    fn a_guest_leaves_quietly_when_a_game_starts() {
        let d = desk();
        let settings = Settings::default();
        let mut s = Schedule::new(1, 1);
        for who in [Who::Stranger, Who::Hedgehog] {
            let mut g = Guest::arrive(s.invite(who), Home { settings: &settings, desk: &d, at: v2(900.0, 1040.0), now: NOW }, None);
            let mut i = input(NOW);
            for _ in 0..200 {
                g.update(0.05, &i, &[]);
            }
            assert!(g.render().is_some());
            i.fullscreen = true;
            for _ in 0..40 {
                g.update(0.05, &i, &[]);
            }
            assert!(g.render().is_none() && !g.gone(), "out of sight at once");
            for _ in 0..800 {
                g.update(0.05, &i, &[]);
            }
            assert!(g.gone());
        }
    }

    #[test]
    fn sent_home_a_guest_goes_within_a_minute_or_two() {
        let d = desk();
        let settings = Settings::default();
        let mut s = Schedule::new(2, 1);
        for who in [Who::Friend(1), Who::Hedgehog, Who::Robin] {
            let mut g = Guest::arrive(s.invite(who), Home { settings: &settings, desk: &d, at: v2(900.0, 1040.0), now: NOW }, None);
            let mut i = input(NOW);
            for _ in 0..400 {
                i.now += 0.05;
                g.update(0.05, &i, &[]);
            }
            g.send_home();
            let mut t = 0.0;
            while !g.gone() && t < 200.0 {
                i.now += 0.05;
                t += 0.05;
                g.update(0.05, &i, &[]);
            }
            assert!(g.gone() && t < 160.0, "{who:?} {t}");
        }
    }
}
