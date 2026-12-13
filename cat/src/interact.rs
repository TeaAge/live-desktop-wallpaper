//! What she does with the things that are really on the screen: windows, desktop icons and the
//! mouse pointer.
//!
//! None of it changes anything: no window, icon or file is touched. The one exception is the
//! swat at the pointer, and even that only *asks* the host (see [`crate::pointer`]).
//!
//! These are occasional things. At most one starts every few minutes, the ones that need a walk
//! wait while she stays put, and a sleeping cat is left asleep.

use crate::anim::{EarMode, Gait, TailMode};
use crate::body::{Goal, Motion};
use crate::brain::{Act, Ctx, Kind, RestAct, Travel, User};
use crate::math::*;
use crate::mood::Stage;
use crate::nav::{Link, LinkKind};
use crate::pointer::{Nudge, TAP_MOVE, TAP_PAUSE};
use crate::rig::{Ear, Pose, FL, FR};
use crate::rng::Rng;
use crate::voice::Call;
use crate::world::{Icon, Platform, Surface, Window};

/// Something that just happened to a window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Happened {
    /// It was closed or put away; this is where it was.
    Closed(V2),
    /// It was maximised.
    Maximised(V2),
}

/// A window moving faster than this under her (cm/s) is too much: she hops off.
pub(crate) const TOO_FAST: f32 = 220.0;

/// The ones she starts on her own accord; they share one pause.
const OWN: [Kind; 15] = [
    Kind::PeekOver,
    Kind::HangEdge,
    Kind::SlideDown,
    Kind::ScratchFrame,
    Kind::TapClose,
    Kind::SniffIcon,
    Kind::PawIcon,
    Kind::SitIcon,
    Kind::StalkIcon,
    Kind::BatBin,
    Kind::StalkPointer,
    Kind::ChasePointer,
    Kind::RubPointer,
    Kind::AwaitPointer,
    Kind::SniffTree,
];

/// One of the activities of this module.
pub(crate) fn is_one(k: Kind) -> bool {
    OWN.contains(&k) || matches!(k, Kind::Ride | Kind::HopOff | Kind::Wonder | Kind::Swat)
}

/// Those that take her somewhere first: not while she stays put.
pub(crate) fn walks(k: Kind) -> bool {
    use Kind::*;
    matches!(k, SlideDown | ScratchFrame | TapClose | SniffTree | SniffIcon | PawIcon | SitIcon | StalkIcon | BatBin | StalkPointer | ChasePointer | RubPointer | AwaitPointer)
}

// ---- what is there ------------------------------------------------------------------------------

/// The window she is standing on.
fn standing_on(c: &Ctx) -> Option<(Window, Platform)> {
    let p = c.w.platforms.get(c.body.platform(c.w)?)?.clone();
    let Surface::Window(id) = p.surface else { return None };
    Some((window(c, id)?.clone(), p))
}

fn window<'a>(c: &Ctx<'a>, id: u64) -> Option<&'a Window> {
    c.w.desk.windows.iter().find(|w| w.id == id)
}

/// Is she still on top of window `id`?
fn still_on(c: &Ctx, id: u64) -> bool {
    standing_on(c).is_some_and(|(w, _)| w.id == id)
}

/// Where the close button of a window is.
fn close_button(w: &Window) -> V2 {
    v2(w.rect.r - w.caption * 0.75, w.rect.t + w.caption * 0.5)
}

/// The window top she is on, if it reaches up to the caption buttons: where to sit to paw at
/// the close button.
fn by_close_button(c: &Ctx) -> Option<(u64, Goal)> {
    let (w, p) = standing_on(c)?;
    let s = c.scale();
    if w.rect.r - p.x1 > (w.caption * 5.0).max(70.0 * s) || p.width() < 40.0 * s {
        return None;
    }
    Some((w.id, Goal { surface: p.surface, at: v2(p.x1 - 8.0 * s, p.y) }))
}

/// A way down the side of the window she is on.
fn way_down(c: &Ctx) -> Option<Link> {
    let here = c.body.platform(c.w)?;
    if !matches!(c.w.platforms[here].surface, Surface::Window(_)) {
        return None;
    }
    c.g.links.iter().find(|l| l.from == here && matches!(l.kind, LinkKind::ClimbDown { .. })).copied()
}

/// A free window side that comes down to somewhere she can stand: the window, whether it is its
/// left side, and the spot in front of it.
fn frame_spot(c: &Ctx) -> Option<(u64, bool, Goal)> {
    let here = c.body.platform(c.w)?;
    let reach = c.g.reachable(c.w.platforms.len(), here);
    let s = c.scale();
    let mut best: Option<(f32, (u64, bool, Goal))> = None;
    for (z, w) in c.w.desk.windows.iter().enumerate() {
        for left in [true, false] {
            let x = if left { w.rect.l - 17.0 * s } else { w.rect.r + 17.0 * s };
            for (i, p) in c.w.platforms.iter().enumerate() {
                // The side passes her at the height of her paws.
                if !reach[i] || x < p.x0 || x > p.x1 || p.y - w.rect.t < 45.0 * s || p.y - w.rect.b > 15.0 * s {
                    continue;
                }
                let strip = crate::world::Rect::new(x.min(x + if left { 17.0 * s } else { -17.0 * s }), p.y - 40.0 * s, x.max(x + if left { 17.0 * s } else { -17.0 * s }), p.y - 2.0);
                let d = (x - c.body.pos.x).abs() / s;
                if d > 450.0 || c.w.covered(&strip, z) {
                    continue;
                }
                if best.as_ref().is_none_or(|b| d < b.0) {
                    best = Some((d, (w.id, left, Goal { surface: p.surface, at: v2(x, p.y) })));
                }
            }
        }
    }
    best.map(|b| b.1)
}

/// Can she get to this icon from here without an expedition?
fn can_reach(c: &Ctx, reach: &[bool], icon: &Icon) -> bool {
    let s = c.scale();
    let mid = icon.rect.center().x;
    if (mid - c.body.pos.x).abs() > 500.0 * s {
        return false;
    }
    let (y, there) = c.w.level_by(icon);
    match there {
        Some(i) => reach.get(i).copied().unwrap_or(false),
        // Up (or down) from some surface under or over it, within a jump.
        None => c.w.platforms.iter().enumerate().any(|(i, p)| {
            reach.get(i).copied().unwrap_or(false) && !matches!(p.surface, Surface::Icon(_)) && mid >= p.x0 && mid <= p.x1 && p.y - y <= 118.0 * s && y - p.y <= 300.0 * s
        }),
    }
}

/// The icons within her reach.
fn icons_near(c: &Ctx) -> Vec<Icon> {
    let Some(here) = c.body.platform(c.w) else { return Vec::new() };
    if c.w.icons.is_empty() {
        return Vec::new();
    }
    // From an icon's ledge she can get wherever she could from the surfaces below.
    let reach = c.g.reachable(c.w.platforms.len(), here);
    c.w.icons.iter().filter(|i| can_reach(c, &reach, i)).copied().collect()
}

/// A growing (or grown) tree on ground she can walk to: its id.
fn tree_near(c: &Ctx) -> Option<u32> {
    let here = c.body.platform(c.w)?;
    if c.w.trees.is_empty() && c.w.sprouts.is_empty() {
        return None;
    }
    let reach = c.g.reachable(c.w.platforms.len(), here);
    let s = c.scale();
    c.w.trees
        .iter()
        .chain(c.w.sprouts.iter())
        .filter(|t| (t.x - c.body.pos.x).abs() < 700.0 * s && c.w.platforms.iter().enumerate().any(|(i, p)| reach[i] && !matches!(p.surface, Surface::Tree(_)) && (p.y - t.base).abs() <= 3.0 && t.x >= p.x0 && t.x <= p.x1))
        .min_by(|a, b| (a.x - c.body.pos.x).abs().partial_cmp(&(b.x - c.body.pos.x).abs()).unwrap_or(core::cmp::Ordering::Equal))
        .map(|t| t.id)
}

/// The pointer is about at her level, over the surface she is on.
fn pointer_level(c: &Ctx) -> bool {
    let Some(p) = c.body.platform(c.w).and_then(|i| c.w.platforms.get(i)) else { return false };
    let s = c.scale();
    let m = c.s.cursor;
    m.x > p.x0 - 10.0 * s && m.x < p.x1 + 10.0 * s && m.y > p.y - 55.0 * s && m.y < p.y + 8.0 * s
}

/// Close enough for a paw.
pub(crate) fn in_paw_reach(pos: V2, s: f32, pointer: V2) -> bool {
    (pointer.x - pos.x).abs() < 48.0 * s && pointer.y > pos.y - 48.0 * s && pointer.y < pos.y + 10.0 * s
}

// ---- when she thinks of it ------------------------------------------------------------------------

/// What suggests itself right now, with how much she feels like it.
pub(crate) fn urges(c: &Ctx, since: &dyn Fn(Kind) -> f32) -> Vec<(Kind, f32)> {
    let mut v = Vec::new();
    let s = c.s;
    if !c.body.on_ground() || c.body.busy_moving() || s.user == User::Working || s.typing || s.button {
        return v;
    }
    let stage = c.stage();
    let reach = in_paw_reach(c.body.pos, c.scale(), s.cursor);
    // Cross with the pointer's owner, and it is right there.
    if stage == Stage::Miffed && reach && s.cursor_speed < 25.0 && since(Kind::Swat) > 600.0 {
        v.push((Kind::Swat, 0.95));
    }
    let n = &*c.needs;
    let me = c.me;
    // One of these now and then, not one after the other.
    let pause = 420.0 / me.activity.max(0.3);
    if stage >= Stage::Offended || n.energy < 0.25 || OWN.iter().any(|&k| since(k) < pause) {
        return v;
    }
    let mut add = |k: Kind, every: f32, score: f32| {
        if since(k) > every {
            v.push((k, score));
        }
    };
    if standing_on(c).is_some() {
        add(Kind::PeekOver, 900.0, 0.45 + me.curious * 0.35);
        if n.energy > 0.5 {
            add(Kind::HangEdge, 3600.0, 0.28 + me.playful * 0.45);
        }
        if way_down(c).is_some() {
            add(Kind::SlideDown, 2400.0, 0.35 + me.playful * 0.3);
        }
        if by_close_button(c).is_some() {
            add(Kind::TapClose, 3000.0, 0.35 + me.curious * 0.3);
        }
    }
    if frame_spot(c).is_some() {
        add(Kind::ScratchFrame, 2700.0, 0.32 + n.groom * 0.3);
    }
    if tree_near(c).is_some() {
        add(Kind::SniffTree, 240.0, 0.4 + me.curious * 0.45);
    }
    let icons = icons_near(c);
    if !icons.is_empty() {
        add(Kind::SniffIcon, 1200.0, 0.38 + me.curious * 0.4);
        add(Kind::PawIcon, 1800.0, 0.28 + n.play * 0.4);
        add(Kind::SitIcon, 1800.0, 0.3 + me.cuddly * 0.2 + (1.0 - n.energy) * 0.3);
        if n.play > 0.5 && n.energy > 0.45 {
            add(Kind::StalkIcon, 3000.0, 0.2 + n.play * 0.35 + me.playful * 0.25);
        }
        if icons.iter().any(|i| i.bin) {
            add(Kind::BatBin, 3600.0, 0.35 + me.playful * 0.35);
        }
    }
    if s.user == User::Pause {
        if pointer_level(c) && s.cursor_dist < 350.0 {
            if s.cursor_still > 1.5 {
                if n.play > 0.55 && s.cursor_dist > 60.0 {
                    add(Kind::StalkPointer, 1500.0, 0.3 + n.play * 0.35 + me.playful * 0.2);
                }
                if c.mood.affection > 35.0 && s.cursor_dist > 20.0 {
                    add(Kind::RubPointer, 1800.0, 0.2 + me.cuddly * 0.55);
                }
                if n.attention > 0.45 {
                    add(Kind::AwaitPointer, 2400.0, 0.2 + n.attention * 0.5);
                }
            }
            if s.cursor_speed > 40.0 && s.cursor_speed < 600.0 && n.play > 0.6 && n.energy > 0.5 {
                add(Kind::ChasePointer, 2400.0, 0.3 + n.play * 0.3 + me.playful * 0.3);
            }
        }
        // In a playful mood, a pointer lying within reach is a toy.
        if reach && s.cursor_still > 1.5 && n.play > 0.65 {
            add(Kind::Swat, 1800.0, 0.25 + n.play * 0.3 + me.playful * 0.4);
        }
    }
    v
}

/// Build one of these, with the walk to its place; `None` if there is nothing for it here.
pub(crate) fn make(c: &mut Ctx, k: Kind) -> Option<Box<dyn Act>> {
    fn go_then(c: &Ctx, goal: Goal, then: Box<dyn Act>) -> Box<dyn Act> {
        if (goal.at - c.body.pos).len() < 4.0 * c.scale() {
            then
        } else {
            Box::new(Travel::new(goal, Gait::Walk, then))
        }
    }
    let a: Box<dyn Act> = match k {
        Kind::PeekOver => Box::new(PeekOver::new(c.rng, standing_on(c)?.0.id)),
        Kind::HangEdge => Box::new(Hang::new(c.rng, standing_on(c)?.0.id)),
        Kind::SlideDown => {
            let l = way_down(c)?;
            let p = c.w.platforms.get(l.from)?;
            let goal = Goal { surface: p.surface, at: v2(l.x0, p.y) };
            go_then(c, goal, Box::new(Slide { link: l, t: 0.0, started: false }))
        }
        Kind::TapClose => {
            let (id, goal) = by_close_button(c)?;
            let taps = 2 + c.rng.below(3) as u32;
            go_then(c, goal, Box::new(TapClose { id, t: 0.0, taps }))
        }
        Kind::ScratchFrame => {
            let (id, left, goal) = frame_spot(c)?;
            let len = c.rng.range(3.0, 6.5);
            go_then(c, goal, Box::new(ScratchFrame { id, left, t: 0.0, len }))
        }
        Kind::Ride => Box::new(Ride::new(standing_on(c)?.0.id)),
        Kind::HopOff => Box::new(HopOff::new(standing_on(c)?.0.id)),
        Kind::Wonder => {
            let at = c.body.pos + v2(c.body.dir * 120.0 * c.scale(), -60.0 * c.scale());
            Box::new(Wonder::new(c.rng, Happened::Closed(at)))
        }
        Kind::SniffIcon | Kind::PawIcon | Kind::SitIcon | Kind::StalkIcon | Kind::BatBin => {
            let mut near = icons_near(c);
            if k == Kind::BatBin {
                near.retain(|i| i.bin);
            }
            if near.is_empty() {
                return None;
            }
            // The nearer, the likelier.
            let s = c.scale();
            let w: Vec<f32> = near.iter().map(|i| 1.0 / (1.0 + ((i.rect.center() - c.body.pos).len() / s / 80.0).powi(2))).collect();
            let i = near[c.rng.weighted(&w)];
            Box::new(IconVisit::new(c.rng, k, i.id))
        }
        Kind::SniffTree => Box::new(TreeVisit { id: tree_near(c)?, stage: 0, t: 0.0, len: c.rng.range(5.0, 12.0), side: c.rng.sign(), sniff: c.rng.chance(0.6) }),
        Kind::StalkPointer => Box::new(StalkPointer { t: 0.0, stage: 0, wiggle: c.rng.range(0.8, 1.8) }),
        Kind::ChasePointer => Box::new(ChasePointer { t: 0.0, len: c.rng.range(4.0, 8.0), rest: 0.0 }),
        Kind::RubPointer => Box::new(RubPointer { t: 0.0, stage: 0, len: c.rng.range(4.0, 8.0) }),
        Kind::AwaitPointer => Box::new(AwaitPointer { t: 0.0, stage: 0, len: c.rng.range(12.0, 25.0), side: 1.0 }),
        Kind::Swat => {
            let annoyed = c.stage() >= Stage::Miffed;
            Box::new(Swat::new(c.rng, annoyed, None))
        }
        _ => return None,
    };
    Some(a)
}

/// After something she did: sit or lie there for a while.
fn settle_down(c: &mut Ctx) {
    let kind = RestAct::pick(c.rng, c.needs);
    let len = c.rng.range(15.0, 60.0);
    c.out.next = Some(Box::new(RestAct::new(c.rng, kind, len)));
}

/// 0 → 1 → 0 over a `len` long stretch, taking `edge` seconds at both ends.
fn in_and_out(t: f32, len: f32, edge: f32) -> f32 {
    smooth01((t.min(len - t) / edge).clamp(0.0, 1.0))
}

/// A forepaw reaching out: `k` from 0 (tucked) to 1 (all the way).
pub(crate) fn reach_out(p: &mut Pose, k: f32, up: f32) {
    p.feet[FR] = v3(8.0 + k * 13.0, 1.8 + k * up, 2.6);
    p.foot_angle[FR] = 0.3 + k * 1.2;
    p.paw_curl[FR] = k * 0.5;
}

// ---- windows -------------------------------------------------------------------------------------

/// Lies at the edge of a window top and peeks down over the title bar.
struct PeekOver {
    id: u64,
    t: f32,
    len: f32,
    side: f32,
}

impl PeekOver {
    fn new(rng: &mut Rng, id: u64) -> PeekOver {
        PeekOver { id, t: 0.0, len: rng.range(6.0, 14.0), side: rng.sign() }
    }
}

impl Act for PeekOver {
    fn kind(&self) -> Kind {
        Kind::PeekOver
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        if !still_on(c, self.id) {
            return false;
        }
        if self.t == 0.0 {
            c.body.stop();
        }
        self.t += c.dt;
        let k = in_and_out(self.t, self.len, 0.9);
        // Now and then she pulls her head back up for a moment.
        let up = smooth01((((self.t * 0.9).sin() - 0.75) * 6.0).clamp(0.0, 1.0));
        let down = k * (1.0 - up);
        let mut p = Pose::loaf();
        p.neck = v2(11.0, 8.0 - 13.0 * down);
        p.head_pitch = -0.9 * down;
        p.head_yaw = self.side * 0.5 * (self.t * 0.8).sin();
        c.d.pose = p;
        c.d.ears = EarMode::Forward;
        c.d.tail = TailMode::Swish;
        c.d.lids = 1.0;
        let s = c.scale();
        c.out.shift = v2(0.0, 3.0 * s * down);
        c.out.droop = down;
        c.look_screen(c.body.pos + v2(self.side * 30.0 * s * (self.t * 0.6).sin(), 120.0 * s), 0.7 * down);
        c.needs.explore = (c.needs.explore - c.dt * 0.02).max(0.0);
        if self.t >= self.len {
            settle_down(c);
            return false;
        }
        true
    }
}

/// Slips over the edge, hangs by her front paws, kicks and pulls herself up again.
struct Hang {
    id: u64,
    t: f32,
    hang: f32,
}

const SLIP: f32 = 0.5;
const PULL: f32 = 0.8;

impl Hang {
    fn new(rng: &mut Rng, id: u64) -> Hang {
        Hang { id, t: 0.0, hang: rng.range(2.0, 4.5) }
    }
}

impl Act for Hang {
    fn kind(&self) -> Kind {
        Kind::HangEdge
    }
    fn calm(&self) -> bool {
        false
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        if !still_on(c, self.id) {
            return false;
        }
        if self.t == 0.0 {
            c.body.stop();
        }
        self.t += c.dt;
        let s = c.scale();
        let up_at = SLIP + self.hang;
        let down = if self.t < SLIP { smooth01(self.t / SLIP) } else if self.t < up_at { 1.0 } else { 1.0 - smooth01((self.t - up_at) / PULL) };
        let kicking = down > 0.7 && (self.t > up_at - 0.8);
        let kick = if kicking { (self.t * TAU * 3.0).sin() } else { (self.t * TAU * 0.6).sin() * 0.4 };
        if down > 0.35 {
            let mut p = Pose::rear_up();
            p.feet[crate::rig::HL].x += kick * 4.0;
            p.feet[crate::rig::HR].x -= kick * 4.0;
            c.d.pose = p;
            c.d.direct_legs = true;
            c.out.turn = Some(-1);
        } else {
            c.d.pose = Pose::crouch();
        }
        c.out.shift = v2(kick * 1.2 * s * down, 24.0 * s * down);
        c.d.ears = EarMode::Side;
        c.d.tail = TailMode::Hang;
        c.d.arousal = 0.8;
        c.out.lively = 0.8;
        if self.t > up_at + PULL + 0.6 {
            c.needs.play = (c.needs.play - 0.15).max(0.0);
            // As if nothing had happened.
            c.out.next = Some(Box::new(crate::brain::Groom::new(c.rng, 1)));
            return false;
        }
        true
    }
}

/// Slides down the side of a window, claws scraping.
struct Slide {
    link: Link,
    t: f32,
    started: bool,
}

impl Act for Slide {
    fn kind(&self) -> Kind {
        Kind::SlideDown
    }
    fn calm(&self) -> bool {
        false
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        self.t += c.dt;
        if !self.started {
            self.started = true;
            if !c.body.slide(c.w, c.g, self.link) {
                return false;
            }
        }
        if matches!(c.body.motion, Motion::Climb { down: true, .. }) {
            // Head up, hanging on, sliding backwards.
            c.out.turn = Some(-1);
            c.out.shift = v2((self.t * TAU * 7.0).sin() * 0.7 * c.scale(), 0.0);
            c.d.ears = EarMode::Flat;
            c.out.lively = 1.0;
        } else {
            c.walking();
        }
        if !c.body.busy_moving() && self.t > 0.5 {
            settle_down(c);
            return false;
        }
        self.t < 15.0
    }
}

/// Sharpens her claws on a window frame.
struct ScratchFrame {
    id: u64,
    left: bool,
    t: f32,
    len: f32,
}

impl Act for ScratchFrame {
    fn kind(&self) -> Kind {
        Kind::ScratchFrame
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        let s = c.scale();
        let Some(w) = window(c, self.id) else { return false };
        let edge = if self.left { w.rect.l } else { w.rect.r };
        if (edge - c.body.pos.x).abs() > 30.0 * s || !c.body.on_ground() {
            return false;
        }
        let dir = if self.left { 1.0 } else { -1.0 };
        if self.t == 0.0 {
            c.body.stop();
            if c.body.dir != dir {
                c.body.turn(dir, true);
            }
        }
        self.t += c.dt;
        let up = in_and_out(self.t, self.len, 0.6);
        let rake = (self.t * TAU * 1.7).sin();
        let mut p = Pose::rear_up();
        p.feet[FL] = v3(15.0, 34.0 + rake * 6.0, -3.0);
        p.feet[FR] = v3(15.0, 34.0 - rake * 6.0, 3.0);
        c.d.pose = Pose::stand().lerp(&p, up);
        c.d.direct_legs = true;
        c.d.ears = EarMode::Side;
        c.d.tail = TailMode::Swish;
        c.d.lids = 0.7;
        c.out.shift = v2(dir * 4.0 * s * up, rake.abs() * 0.8 * s * up);
        c.needs.groom = (c.needs.groom - c.dt * 0.02).max(0.0);
        if self.t >= self.len {
            c.out.next = Some(Box::new(crate::brain::Stretch::new(c.rng)));
            return false;
        }
        true
    }
}

/// Reaches over and pats at the close button. Only a picture of a paw: nothing is clicked, and
/// she lets clicks pass through her while she is there.
struct TapClose {
    id: u64,
    t: f32,
    taps: u32,
}

const TAP_CYCLE: f32 = 0.9;

impl Act for TapClose {
    fn kind(&self) -> Kind {
        Kind::TapClose
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        if !still_on(c, self.id) {
            return false;
        }
        let Some(w) = window(c, self.id) else { return false };
        let button = close_button(w);
        let s = c.scale();
        // The pointer is coming for that button: out of the way at once.
        if c.s.button || (c.s.cursor - button).len() < 60.0 * s {
            return false;
        }
        if self.t == 0.0 {
            c.body.stop();
            if c.body.dir < 0.0 {
                c.body.turn(1.0, true);
            }
        }
        self.t += c.dt;
        let all = 0.8 + TAP_CYCLE * self.taps as f32;
        let tapping = self.t > 0.8 && self.t < all;
        let k = if tapping { (((self.t - 0.8) % TAP_CYCLE) / TAP_CYCLE * PI).sin().max(0.0) } else { 0.0 };
        let lean = smooth01(((self.t - 0.2) / 0.6).clamp(0.0, 1.0)) * (1.0 - smooth01(((self.t - all) / 0.5).clamp(0.0, 1.0)));
        let mut p = Pose::sit();
        reach_out(&mut p, k, 3.0);
        c.d.pose = p;
        c.d.direct_legs = true;
        c.d.ears = EarMode::Forward;
        let paw = c.body.pos.x + 20.0 * s;
        c.out.shift = v2((button.x - paw).clamp(0.0, 70.0 * s) * lean, 0.0);
        // Down at the title bar.
        c.out.paw = Some((k, -9.0));
        c.out.untouchable = true;
        if self.t < all {
            c.look_screen(button, 0.8);
        } else {
            // "What? I did nothing."
            c.look_viewer(0.8);
        }
        self.t < all + 1.8
    }
}

/// Her window is being dragged: she holds on and looks about.
pub(crate) struct Ride {
    id: u64,
    t: f32,
    quiet: f32,
}

impl Ride {
    pub(crate) fn new(id: u64) -> Ride {
        Ride { id, t: 0.0, quiet: 0.0 }
    }
}

impl Act for Ride {
    fn kind(&self) -> Kind {
        Kind::Ride
    }
    fn calm(&self) -> bool {
        false
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        if !still_on(c, self.id) {
            return false;
        }
        if self.t == 0.0 {
            c.body.stop();
        }
        self.t += c.dt;
        if c.s.drag > TOO_FAST {
            c.out.next = Some(Box::new(HopOff::new(self.id)));
            return false;
        }
        self.quiet = if c.s.drag > 0.0 { 0.0 } else { self.quiet + c.dt };
        let moving = self.quiet < 0.3;
        if moving {
            // Flat and braced, claws in.
            let mut p = Pose::sphinx();
            p.neck = v2(8.5, 7.0);
            c.d.pose = p;
            c.d.ears = EarMode::Side;
            c.d.tail = TailMode::Low;
            c.d.arousal = 0.7;
            c.d.lids = 1.0;
            c.out.shift = v2((self.t * TAU * 2.2).sin() * 0.8 * c.scale(), 0.0);
            c.look_screen(c.s.cursor, 0.6);
        } else {
            c.d.pose = Pose::sit();
            c.d.ears = EarMode::Swivel;
            c.look_viewer(0.7);
        }
        self.quiet < 2.0 && self.t < 60.0
    }
}

/// That was too fast: down she jumps, and looks at whoever did it.
pub(crate) struct HopOff {
    id: u64,
    t: f32,
    stage: u8,
    len: f32,
}

impl HopOff {
    pub(crate) fn new(id: u64) -> HopOff {
        HopOff { id, t: 0.0, stage: 0, len: 4.0 }
    }
}

impl Act for HopOff {
    fn kind(&self) -> Kind {
        Kind::HopOff
    }
    fn calm(&self) -> bool {
        false
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        self.t += c.dt;
        match self.stage {
            0 => {
                c.body.stop();
                let mut p = Pose::crouch();
                p.ears = [Ear { turn: 1.0, flat: 0.6, tilt: 0.0 }; 2];
                c.d.pose = p;
                if self.t > 0.25 && c.body.on_ground() {
                    self.stage = 1;
                    self.t = 0.0;
                    if let Some(w) = window(c, self.id) {
                        // Clear of the window, to the nearer side.
                        let s = c.scale();
                        let left = (c.body.pos.x - w.rect.l).abs() < (w.rect.r - c.body.pos.x).abs();
                        let beside = [if left { w.rect.l - 40.0 * s } else { w.rect.r + 40.0 * s }, if left { w.rect.r + 40.0 * s } else { w.rect.l - 40.0 * s }];
                        let top = w.rect.t;
                        for x in beside {
                            if c.w.platform_below(v2(x, top + 4.0), 0.0).is_some() && c.body.pounce(c.w, v2(x, top + 4.0)) {
                                break;
                            }
                        }
                        c.say(Call::Hmpf, false);
                    }
                }
            }
            1 => {
                c.d.pose = Pose::crouch();
                if c.body.on_ground() && self.t > 0.2 {
                    self.stage = 2;
                    self.t = 0.0;
                    self.len = c.rng.range(3.0, 5.0);
                    c.body.face_viewer(1.0, c.rng.range(-0.3, 0.3));
                }
            }
            _ => {
                let mut p = Pose::sit();
                p.ears = [Ear { turn: 0.9, flat: 0.45, tilt: -0.1 }; 2];
                c.d.pose = p;
                c.d.ears = EarMode::Back;
                c.d.tail = TailMode::Lash;
                c.d.lids = 0.55;
                c.look_viewer(0.9);
                return self.t < self.len;
            }
        }
        true
    }
}

/// A window vanished or filled the screen: what was that?
pub(crate) struct Wonder {
    what: Happened,
    t: f32,
    len: f32,
    tilt: f32,
}

impl Wonder {
    pub(crate) fn new(rng: &mut Rng, what: Happened) -> Wonder {
        Wonder { what, t: 0.0, len: rng.range(2.8, 5.0), tilt: rng.sign() }
    }
}

impl Act for Wonder {
    fn kind(&self) -> Kind {
        Kind::Wonder
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        if self.t == 0.0 {
            c.body.stop();
            let at = match self.what {
                Happened::Closed(p) | Happened::Maximised(p) => p,
            };
            let side = if at.x >= c.body.pos.x { 1.0 } else { -1.0 };
            if side != c.body.dir {
                c.body.turn(side, true);
            }
        }
        self.t += c.dt;
        match self.what {
            Happened::Closed(at) => {
                // Gone! A stare, then the head tilts.
                let mut p = Pose::sit();
                p.head_roll = self.tilt * 0.4 * smooth01(((self.t - 1.0) * 2.0).clamp(0.0, 1.0));
                c.d.pose = p;
                c.d.ears = EarMode::Forward;
                c.d.lids = 1.0;
                c.look_screen(at, 0.9);
            }
            Happened::Maximised(at) => {
                // Something huge: duck, then peer up at it.
                if self.t < 1.0 {
                    let mut p = Pose::crouch();
                    p.ears = [Ear { turn: 0.9, flat: 0.7, tilt: 0.0 }; 2];
                    p.puff = 0.3;
                    c.d.pose = p;
                    c.d.ears = EarMode::Flat;
                    c.d.arousal = 0.9;
                } else {
                    c.d.pose = Pose::sit();
                    c.d.ears = EarMode::Swivel;
                }
                c.look_screen(v2(at.x, at.y - 200.0 * c.scale()), 0.8);
            }
        }
        self.t < self.len
    }
}

// ---- desktop icons ---------------------------------------------------------------------------------

/// Goes to a desktop icon and sniffs it, paws at it, sits on it, stalks it, or bats at the
/// recycle bin. The icon does not move: only she does.
struct IconVisit {
    kind: Kind,
    icon: u32,
    stage: u8,
    t: f32,
    len: f32,
    /// Which side of it she stands on.
    side: f32,
    /// A different way of doing it each time.
    flavour: f32,
}

impl IconVisit {
    fn new(rng: &mut Rng, kind: Kind, icon: u32) -> IconVisit {
        let len = match kind {
            Kind::SniffIcon => rng.range(3.0, 6.0),
            Kind::PawIcon => rng.range(3.0, 5.5),
            // Sometimes she dozes off beside it.
            Kind::SitIcon => {
                if rng.chance(0.35) {
                    rng.range(40.0, 100.0)
                } else {
                    rng.range(10.0, 30.0)
                }
            }
            Kind::BatBin => rng.range(3.5, 6.0),
            _ => rng.range(1.0, 2.2),
        };
        IconVisit { kind, icon, stage: 0, t: 0.0, len, side: 0.0, flavour: rng.f() }
    }
}

impl Act for IconVisit {
    fn kind(&self) -> Kind {
        self.kind
    }
    fn calm(&self) -> bool {
        // A cat sitting by an icon can be got up; the rest she finishes.
        self.kind == Kind::SitIcon && self.stage == 2
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        // Gone, or a window is over it now.
        let Some(icon) = c.w.icon(self.icon).copied() else { return false };
        c.out.perch = Some(icon.id);
        self.t += c.dt;
        let s = c.scale();
        let mid = icon.rect.center().x;
        match self.stage {
            // One frame for the ledge to appear.
            0 => {
                c.d.pose = Pose::stand();
                c.look_screen(icon.rect.center(), 0.8);
                if self.side == 0.0 {
                    self.side = if c.body.pos.x < mid { -1.0 } else { 1.0 };
                } else {
                    let (y, there) = c.w.level_by(&icon);
                    let surface = there.map(|i| c.w.platforms[i].surface).unwrap_or(Surface::Icon(icon.id));
                    let away = match self.kind {
                        Kind::SitIcon => 0.0,
                        Kind::StalkIcon => icon.rect.w() * 0.5 + 34.0 * s,
                        _ => icon.rect.w() * 0.5 + 13.0 * s,
                    };
                    let x = c.w.platforms.iter().find(|p| p.surface == surface && mid >= p.x0 && mid <= p.x1).map(|p| p.clamp(mid + self.side * away));
                    let Some(x) = x else { return false };
                    if !c.body.go(c.w, c.g, Goal { surface, at: v2(x, y) }, Gait::Walk) {
                        return false;
                    }
                    self.stage = 1;
                    self.t = 0.0;
                }
            }
            1 => {
                c.walking();
                if c.body.stuck || self.t > 40.0 {
                    c.body.stop();
                    return false;
                }
                if c.body.arrived || (!c.body.busy_moving() && c.body.on_ground()) {
                    c.body.arrived = false;
                    self.stage = 2;
                    self.t = 0.0;
                    if self.kind == Kind::SitIcon {
                        c.body.face_viewer(1.0, self.side * 0.5);
                    } else if c.body.dir != -self.side {
                        c.body.turn(-self.side, true);
                    }
                }
            }
            2 => {
                let target = icon.rect.center();
                match self.kind {
                    Kind::SniffIcon => {
                        let mut p = Pose::stand();
                        let bob = (self.t * 7.0).sin();
                        p.neck = v2(10.0, 4.0 + 1.5 * (self.t * 1.3).sin());
                        p.head_pitch = -0.35 + bob * 0.06;
                        p.whiskers = 0.8;
                        c.d.pose = p;
                        c.d.direct_head = bob > 0.0;
                        c.d.ears = EarMode::Forward;
                        c.out.shift = v2(-self.side * (2.0 + bob.max(0.0)) * s, 0.0);
                        c.look_screen(target, 0.7);
                        // Some icons smell strange.
                        if self.flavour > 0.75 && self.t > self.len {
                            c.out.next = Some(Box::new(crate::gesture::Gesture::new(Kind::Sneeze, c.rng)));
                            return false;
                        }
                    }
                    Kind::PawIcon | Kind::BatBin => {
                        let bin = self.kind == Kind::BatBin;
                        let beat = if bin { 0.5 } else { 0.9 };
                        let k = ((self.t % beat) / beat * PI * 1.0).sin().max(0.0).powf(if bin { 1.0 } else { 1.6 });
                        // Between pats at the bin she watches whether it bites.
                        let k = if bin && (self.t / 1.6) as u32 % 2 == 1 { 0.0 } else { k };
                        let mut p = Pose::sit();
                        reach_out(&mut p, k, if bin { 14.0 } else { 9.0 });
                        c.d.pose = p;
                        c.d.direct_legs = true;
                        c.d.ears = EarMode::Forward;
                        c.d.tail = if bin { TailMode::Lash } else { TailMode::Twitch };
                        c.d.arousal = if bin { 0.9 } else { 0.5 };
                        c.out.paw = Some((k, if bin { 7.0 } else { 3.0 }));
                        c.out.lively = 0.6;
                        c.out.shift = v2(-self.side * 4.0 * s * k, 0.0);
                        c.look_screen(target, 0.8);
                    }
                    Kind::SitIcon => {
                        let doze = self.len > 35.0 && self.t > 8.0;
                        if doze {
                            c.d.pose = Pose::curl();
                            c.d.lids = 0.0;
                            c.d.breath = 18.0;
                        } else {
                            c.d.pose = Pose::sit();
                            c.d.lids = if (self.t % 7.0) > 5.5 { 0.3 } else { 0.9 };
                            c.look_viewer(0.5);
                        }
                        c.needs.energy = (c.needs.energy + c.dt * 0.0003).min(1.0);
                    }
                    _ => {
                        // Stalking: flat, wiggling, then the pounce.
                        let mut p = Pose::crouch();
                        let w = (self.t * TAU * 3.2).sin() * smooth01(((self.t - 0.3) * 3.0).clamp(0.0, 1.0));
                        p.hip.x += w * 0.9;
                        c.d.pose = p;
                        c.d.tail = TailMode::Twitch;
                        c.d.ears = EarMode::Forward;
                        c.d.arousal = 0.9;
                        c.out.shift = v2(w * 0.8 * s, 0.0);
                        c.look_screen(target, 0.9);
                        if self.t > self.len {
                            self.stage = 3;
                            self.t = 0.0;
                            if !c.body.pounce(c.w, v2(mid, c.body.pos.y)) {
                                return false;
                            }
                        }
                        return true;
                    }
                }
                if self.t > self.len {
                    c.needs.explore = (c.needs.explore - 0.15).max(0.0);
                    if self.kind != Kind::SniffIcon {
                        c.needs.play = (c.needs.play - 0.08).max(0.0);
                    }
                    settle_down(c);
                    return false;
                }
            }
            _ => {
                // Got it. It does not struggle.
                let mut p = Pose::crouch();
                p.neck = v2(9.0, 1.0);
                p.head_pitch = -0.8;
                c.d.pose = p;
                if self.t > 2.0 && c.body.on_ground() {
                    c.needs.play = (c.needs.play - 0.2).max(0.0);
                    settle_down(c);
                    return false;
                }
            }
        }
        true
    }
}

// ---- the pointer ------------------------------------------------------------------------------------

/// Creeps up on the pointer, wiggles and pounces at it.
struct StalkPointer {
    t: f32,
    stage: u8,
    wiggle: f32,
}

impl Act for StalkPointer {
    fn kind(&self) -> Kind {
        Kind::StalkPointer
    }
    fn calm(&self) -> bool {
        self.stage == 0
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        self.t += c.dt;
        let s = c.scale();
        c.d.arousal = 0.9;
        match self.stage {
            0 => {
                // Creeping closer, belly to the ground.
                if !pointer_level(c) || self.t > 12.0 {
                    c.body.stop();
                    return false;
                }
                let side = if c.body.pos.x < c.s.cursor.x { -1.0 } else { 1.0 };
                let spot = c.s.cursor.x + side * 45.0 * s;
                let there = (c.body.pos.x - c.s.cursor.x).abs() <= 52.0 * s;
                if there {
                    c.body.stop();
                    if c.body.dir != -side {
                        c.body.turn(-side, true);
                    }
                    self.stage = 1;
                    self.t = 0.0;
                } else {
                    let x = c.body.platform(c.w).map(|i| c.w.platforms[i].clamp(spot)).unwrap_or(spot);
                    c.body.walk_to(x, Gait::Stalk);
                    // The surface may end before she is close enough.
                    if (x - c.body.pos.x).abs() < 2.0 * s {
                        self.stage = 1;
                        self.t = 0.0;
                    }
                }
                c.d.pose = Pose::crouch();
                c.d.speed = c.body.speed;
                c.d.gait = Gait::Stalk;
                c.d.tail = TailMode::Low;
                c.d.ears = EarMode::Forward;
                c.look_screen(c.s.cursor, 0.9);
            }
            1 => {
                c.body.stop();
                let mut p = Pose::crouch();
                let w = (self.t * TAU * 3.2).sin() * smooth01(((self.t - 0.2) * 3.0).clamp(0.0, 1.0));
                p.hip.x += w * 0.9;
                p.hip.y += 1.0;
                c.d.pose = p;
                c.d.tail = TailMode::Twitch;
                c.d.ears = EarMode::Forward;
                c.out.shift = v2(w * 0.8 * s, 0.0);
                c.look_screen(c.s.cursor, 0.9);
                if self.t > self.wiggle {
                    self.stage = 2;
                    self.t = 0.0;
                    let at = v2(c.s.cursor.x, c.s.cursor.y.min(c.body.pos.y));
                    if !pointer_level(c) || !c.body.pounce(c.w, at) {
                        self.stage = 3;
                    }
                }
            }
            2 => {
                c.d.pose = Pose::crouch();
                if c.body.on_ground() && self.t > 0.3 {
                    self.stage = 3;
                    self.t = 0.0;
                }
            }
            _ => {
                // Under her paws? Or did it get away?
                let caught = in_paw_reach(c.body.pos, s, c.s.cursor);
                let mut p = Pose::crouch();
                p.neck = v2(9.0, if caught { 1.0 } else { 7.0 });
                p.head_pitch = if caught { -0.8 } else { 0.1 };
                if caught {
                    p.feet[FR].y += (self.t * 5.0).sin().max(0.0) * 4.0;
                }
                c.d.pose = p;
                c.look_screen(c.s.cursor, 0.8);
                if self.t > 2.0 {
                    c.needs.play = (c.needs.play - 0.25).max(0.0);
                    settle_down(c);
                    return false;
                }
            }
        }
        true
    }
}

/// Trots after a moving pointer for a little while.
struct ChasePointer {
    t: f32,
    len: f32,
    /// How long the pointer has been still.
    rest: f32,
}

impl Act for ChasePointer {
    fn kind(&self) -> Kind {
        Kind::ChasePointer
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        self.t += c.dt;
        let s = c.scale();
        if !c.body.on_ground() {
            return self.t < self.len + 2.0;
        }
        let Some(p) = c.body.platform(c.w).and_then(|i| c.w.platforms.get(i)) else { return false };
        self.rest = if c.s.cursor_speed < 8.0 { self.rest + c.dt } else { 0.0 };
        let dx = c.s.cursor.x - c.body.pos.x;
        // Too fast or too far: not worth it.
        if self.t > self.len || self.rest > 1.5 || c.s.cursor_speed > 900.0 || dx.abs() > 450.0 * s {
            c.body.stop();
            c.needs.play = (c.needs.play - 0.2).max(0.0);
            settle_down(c);
            return false;
        }
        let near = dx.abs() < 28.0 * s;
        let x = p.clamp(c.s.cursor.x - dx.signum() * 22.0 * s);
        if near || (x - c.body.pos.x).abs() < 4.0 * s {
            c.body.stop();
            let mut pose = Pose::crouch();
            pose.feet[FR].y += (self.t * 9.0).sin().max(0.0) * 7.0;
            c.d.pose = pose;
            c.d.tail = TailMode::Twitch;
        } else {
            c.body.walk_to(x, Gait::Trot);
            c.walking();
        }
        c.d.ears = EarMode::Forward;
        c.d.arousal = 0.9;
        c.look_screen(c.s.cursor, 0.8);
        true
    }
}

/// Walks up to the resting pointer and rubs her cheek and side along it, purring.
struct RubPointer {
    t: f32,
    stage: u8,
    len: f32,
}

impl Act for RubPointer {
    fn kind(&self) -> Kind {
        Kind::RubPointer
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        self.t += c.dt;
        let s = c.scale();
        // It moved away.
        if !pointer_level(c) || c.s.cursor_speed > 200.0 {
            c.body.stop();
            return false;
        }
        if self.stage == 0 {
            let side = if c.body.pos.x < c.s.cursor.x { -1.0 } else { 1.0 };
            let spot = c.s.cursor.x + side * 17.0 * s;
            let x = c.body.platform(c.w).map(|i| c.w.platforms[i].clamp(spot)).unwrap_or(spot);
            if (c.body.pos.x - x).abs() < 3.0 * s {
                c.body.stop();
                if c.body.dir != -side {
                    c.body.turn(-side, true);
                }
                self.stage = 1;
                self.t = 0.0;
            } else {
                c.body.walk_to(x, Gait::Walk);
                c.walking();
                c.d.tail = TailMode::Up;
                return self.t < 15.0;
            }
        }
        let along = (self.t * TAU * 0.55).sin();
        let mut p = Pose::stand();
        p.neck.x += 2.0 + along * 1.5;
        p.head_roll = along * 0.5;
        p.head_pitch = -0.2;
        p.arch += 1.0 + along.abs();
        c.d.pose = p;
        c.d.tail = TailMode::Up;
        c.d.ears = EarMode::Side;
        c.d.lids = 0.25;
        c.out.purr = 0.8;
        c.out.shift = v2(along * 6.0 * s, 0.0);
        if self.t > self.len {
            c.needs.attention = (c.needs.attention - 0.2).max(0.0);
            settle_down(c);
            return false;
        }
        true
    }
}

/// Sits down next to the pointer and waits to be noticed; turns her back when she is not.
struct AwaitPointer {
    t: f32,
    stage: u8,
    len: f32,
    side: f32,
}

impl Act for AwaitPointer {
    fn kind(&self) -> Kind {
        Kind::AwaitPointer
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        self.t += c.dt;
        let s = c.scale();
        match self.stage {
            0 => {
                if !pointer_level(c) || self.t > 15.0 {
                    c.body.stop();
                    return false;
                }
                self.side = if c.body.pos.x < c.s.cursor.x { -1.0 } else { 1.0 };
                let spot = c.s.cursor.x + self.side * 32.0 * s;
                let x = c.body.platform(c.w).map(|i| c.w.platforms[i].clamp(spot)).unwrap_or(spot);
                if (c.body.pos.x - x).abs() < 3.0 * s {
                    c.body.stop();
                    if c.body.dir != -self.side {
                        c.body.turn(-self.side, true);
                    }
                    self.stage = 1;
                    self.t = 0.0;
                } else {
                    c.body.walk_to(x, Gait::Walk);
                    c.walking();
                }
            }
            1 => {
                c.d.pose = Pose::sit();
                c.d.ears = EarMode::Forward;
                // The pointer, you, the pointer.
                if (self.t % 5.0) < 3.0 {
                    c.look_screen(c.s.cursor, 0.8);
                } else {
                    c.look_viewer(0.8);
                }
                if self.t > 4.0 && self.t - c.dt <= 4.0 {
                    c.say(Call::MeowAsk, false);
                }
                if self.t > self.len {
                    self.stage = 2;
                    self.t = 0.0;
                    self.len = c.rng.range(6.0, 12.0);
                    c.body.turn(self.side, false);
                }
            }
            _ => {
                // Fine. She was not interested anyway.
                let mut p = Pose::sit();
                p.head_pitch = 0.15;
                c.d.pose = p;
                c.d.ears = EarMode::Back;
                c.d.tail = TailMode::Twitch;
                c.d.lids = 0.5;
                if self.t > self.len {
                    c.needs.attention = (c.needs.attention - 0.15).max(0.0);
                    return false;
                }
            }
        }
        true
    }
}

/// Goes to the foot of a growing tree, sniffs the sprout or sits there and looks up at the crown.
struct TreeVisit {
    id: u32,
    stage: u8,
    t: f32,
    len: f32,
    side: f32,
    sniff: bool,
}

impl Act for TreeVisit {
    fn kind(&self) -> Kind {
        Kind::SniffTree
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        // Gone: the window moved, or it faded away.
        let Some(tree) = c.w.trees.iter().chain(c.w.sprouts.iter()).find(|t| t.id == self.id).cloned() else { return false };
        self.t += c.dt;
        let s = c.scale();
        match self.stage {
            0 => {
                let x = tree.x + self.side * 16.0 * s;
                let Some(p) = c.w.platforms.iter().find(|p| !matches!(p.surface, Surface::Tree(_)) && (p.y - tree.base).abs() <= 3.0 && x >= p.x0 && x <= p.x1) else { return false };
                if !c.body.go(c.w, c.g, Goal { surface: p.surface, at: v2(x, p.y) }, Gait::Walk) {
                    return false;
                }
                self.stage = 1;
                self.t = 0.0;
            }
            1 => {
                c.walking();
                if c.body.stuck || self.t > 60.0 {
                    c.body.stop();
                    return false;
                }
                if c.body.arrived || (!c.body.busy_moving() && c.body.on_ground()) {
                    c.body.arrived = false;
                    self.stage = 2;
                    self.t = 0.0;
                    if c.body.dir != -self.side {
                        c.body.turn(-self.side, true);
                    }
                }
            }
            _ => {
                let low = v2(tree.x, tree.base - (12.0 + 30.0 * tree.growth.min(1.0)) * s);
                if self.sniff && tree.growth < 0.6 {
                    // Nose to the sprout.
                    let mut p = Pose::stand();
                    let bob = (self.t * 6.0).sin();
                    p.neck = v2(10.0, 3.5 + 1.2 * (self.t * 1.1).sin());
                    p.head_pitch = -0.4 + bob * 0.06;
                    p.whiskers = 0.8;
                    c.d.pose = p;
                    c.d.direct_head = bob > 0.0;
                    c.d.ears = EarMode::Forward;
                    c.look_screen(low, 0.7);
                } else {
                    // Sits and looks up at the crown.
                    c.d.pose = Pose::sit();
                    c.d.ears = EarMode::Forward;
                    c.d.lids = 0.9;
                    c.look_screen(v2(tree.x, tree.base - (tree.base - tree.top) * tree.growth.min(1.0) - 20.0 * s), 0.9);
                }
                if self.t > self.len {
                    c.needs.explore = (c.needs.explore - 0.12).max(0.0);
                    settle_down(c);
                    return false;
                }
            }
        }
        true
    }
}

/// A paw swipe at the pointer. When the paw lands she asks the host to nudge it; the host
/// decides (see [`crate::pointer`]). Playful: one swipe or a few little taps. Annoyed: one
/// good one, and then her back.
pub(crate) struct Swat {
    stage: u8,
    t: f32,
    annoyed: bool,
    taps: u8,
    asked: bool,
    /// What she was doing before (back to sleep, for one).
    then: Option<Box<dyn Act>>,
}

impl Swat {
    pub(crate) fn new(rng: &mut Rng, annoyed: bool, then: Option<Box<dyn Act>>) -> Swat {
        let taps = if annoyed || rng.chance(0.4) { 1 } else { 2 + rng.below(2) as u8 };
        Swat { stage: 0, t: 0.0, annoyed, taps, asked: false, then }
    }

    fn finish(&mut self, c: &mut Ctx) -> bool {
        match self.then.take() {
            Some(a) => c.out.next = Some(a),
            None => settle_down(c),
        }
        false
    }
}

/// The paw is up this long before it comes down.
const RAISE: f32 = 0.35;

impl Act for Swat {
    fn kind(&self) -> Kind {
        Kind::Swat
    }
    fn calm(&self) -> bool {
        false
    }
    fn ignores_stroke(&self) -> bool {
        self.stage < 3
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        self.t += c.dt;
        let s = c.scale();
        let reach = in_paw_reach(c.body.pos, s, c.s.cursor);
        let mut p = Pose::sit();
        p.ears = if self.annoyed { [Ear { turn: 1.0, flat: 0.55, tilt: 0.0 }; 2] } else { [Ear { turn: -0.1, flat: 0.0, tilt: 0.15 }; 2] };
        c.d.ears = if self.annoyed { EarMode::Back } else { EarMode::Forward };
        c.d.tail = if self.annoyed { TailMode::Lash } else { TailMode::Twitch };
        c.d.arousal = 0.9;
        c.out.lively = 1.0;
        match self.stage {
            0 => {
                // Eyes on it.
                c.body.stop();
                let side = c.cursor_side();
                if (c.s.cursor.x - c.body.pos.x).abs() > 4.0 * s && c.body.dir != side {
                    c.body.turn(side, true);
                }
                c.d.pose = p;
                c.look_screen(c.s.cursor, 0.95);
                // She waits until it holds still; gone or never still, she lets it be.
                if self.t > 0.9 && reach && c.s.cursor_speed < 25.0 && !c.s.button {
                    self.stage = 1;
                    self.t = 0.0;
                } else if self.t > 6.0 || (self.t > 0.9 && !reach) {
                    return self.finish(c);
                }
            }
            1 => {
                let k = smooth01(self.t / RAISE);
                reach_out(&mut p, k * 0.4, 18.0);
                c.d.pose = p;
                c.d.direct_legs = true;
                // Wound up high before it comes down.
                c.out.paw = Some((k * 0.4, 14.0));
                c.look_screen(c.s.cursor, 0.95);
                if !reach || c.s.button {
                    // It got away.
                    return self.finish(c);
                }
                if self.t > RAISE {
                    self.stage = 2;
                    self.t = 0.0;
                }
            }
            2 => {
                let beat = TAP_MOVE + TAP_PAUSE;
                let into = self.t % beat;
                let k = if into < TAP_MOVE { 1.0 } else { 1.0 - smooth01((into - TAP_MOVE) / TAP_PAUSE) * 0.6 };
                reach_out(&mut p, k, 12.0);
                c.d.pose = p;
                c.d.direct_legs = true;
                // The paw ends about where the pointer is.
                let high = ((c.body.pos.y - c.s.cursor.y) / s / 2.5 - 4.0).clamp(-3.0, 9.0);
                c.out.paw = Some((k, high));
                c.out.shift = v2(c.body.dir * 6.0 * s * k, 0.0);
                if !self.asked {
                    self.asked = true;
                    if reach && !c.s.button {
                        let strength = if self.annoyed { c.rng.range(0.65, 1.0) } else { c.rng.range(0.1, 0.55) };
                        c.out.nudge = Some(Nudge { dir: c.body.dir, strength, taps: self.taps });
                    }
                }
                if self.t > beat * self.taps as f32 {
                    self.stage = 3;
                    self.t = 0.0;
                    if self.annoyed {
                        c.say(Call::Hmpf, false);
                        c.body.turn(-c.body.dir, false);
                    } else {
                        c.say(Call::Chirp, false);
                    }
                }
            }
            _ => {
                if self.annoyed {
                    p.head_pitch = 0.15;
                    c.d.pose = p;
                    c.d.lids = 0.5;
                } else {
                    // Ready for it to fight back.
                    c.d.pose = Pose::crouch();
                    c.look_screen(c.s.cursor, 0.9);
                }
                if self.t > 2.5 {
                    c.needs.play = (c.needs.play - 0.15).max(0.0);
                    return self.finish(c);
                }
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mood::Character;
    use crate::sim::{Cat, Event, Input, Settings};
    use crate::world::{Desk, Monitor, Rect};

    const DT: f32 = 1.0 / 30.0;
    const FLOOR: f32 = 1040.0;

    /// One screen, a window standing on the taskbar.
    fn desk() -> Desk {
        Desk {
            monitors: vec![Monitor { rect: Rect::new(0.0, 0.0, 1920.0, 1080.0), work: Rect::new(0.0, 0.0, 1920.0, FLOOR), scale: 2.4 }],
            windows: vec![Window { id: 1, rect: Rect::new(600.0, 700.0, 1300.0, FLOOR), foreground: false, caption: 31.0, still: 100.0 }],
        }
    }

    /// An icon by the taskbar and the recycle bin a little above it.
    fn icons() -> Vec<Icon> {
        vec![
            Icon { id: 1, rect: Rect::new(150.0, 940.0, 225.0, FLOOR - 4.0), bin: false },
            Icon { id: 2, rect: Rect::new(320.0, 820.0, 395.0, 920.0), bin: true },
        ]
    }

    fn quiet(cursor: V2) -> Input {
        Input { now: 1_700_000_000.0, hour: 13.0, day: 1, cursor, keys: 1000.0, idle: 20.0, ..Default::default() }
    }

    fn cat_at(x: f32, y: f32, surface: Surface, input: &mut Input) -> Cat {
        let mut cat = Cat::new(Settings { seed: 7, ..Settings::default() }, &desk(), None, input.now);
        cat.set_icons(&icons());
        cat.body.pos = v2(x, y);
        cat.body.surface = Some(surface);
        cat.needs.energy = 0.8;
        run(&mut cat, input, 1.0);
        cat
    }

    fn on_floor(x: f32, input: &mut Input) -> Cat {
        cat_at(x, FLOOR, Surface::Floor, input)
    }

    fn on_window(x: f32, input: &mut Input) -> Cat {
        cat_at(x, 700.0, Surface::Window(1), input)
    }

    fn run(cat: &mut Cat, input: &mut Input, secs: f32) {
        for _ in 0..(secs / DT) as usize {
            input.now += DT as f64;
            cat.update(DT, input);
            let _ = cat.render();
        }
    }

    /// Ask for `k` and watch until it is over: how long it lasted, and what she asked of the
    /// pointer meanwhile.
    fn perform(cat: &mut Cat, input: &mut Input, k: Kind) -> (f32, Vec<Nudge>) {
        cat.suggest(k);
        let (mut lasted, mut nudges) = (0.0, Vec::new());
        for _ in 0..(150.0 / DT) as usize {
            input.now += DT as f64;
            cat.update(DT, input);
            let _ = cat.render();
            nudges.extend(cat.take_nudge());
            let p = cat.pos();
            assert!(p.x > -50.0 && p.x < 1970.0 && p.y > -50.0 && p.y <= 1081.0, "{k:?}: she is at {p:?}");
            if cat.activity() == k {
                lasted += DT;
            } else if lasted > 0.0 {
                break;
            }
        }
        (lasted, nudges)
    }

    #[test]
    fn what_she_does_with_windows() {
        for k in [Kind::PeekOver, Kind::HangEdge, Kind::SlideDown, Kind::TapClose, Kind::Ride, Kind::HopOff, Kind::Wonder] {
            let mut input = quiet(v2(1800.0, 100.0));
            let mut cat = on_window(850.0, &mut input);
            let (lasted, nudges) = perform(&mut cat, &mut input, k);
            assert!(lasted > 1.0, "{k:?} lasted {lasted} s");
            assert!(nudges.is_empty());
            if matches!(k, Kind::SlideDown | Kind::HopOff) {
                assert!((cat.pos().y - FLOOR).abs() < 1.0, "{k:?} ends on the taskbar, not at {:?}", cat.pos());
            }
        }
        let mut input = quiet(v2(1800.0, 100.0));
        let mut cat = on_floor(480.0, &mut input);
        let (lasted, _) = perform(&mut cat, &mut input, Kind::ScratchFrame);
        assert!(lasted > 3.0, "scratching lasted {lasted} s");
    }

    #[test]
    fn what_she_does_with_icons() {
        for k in [Kind::SniffIcon, Kind::PawIcon, Kind::SitIcon, Kind::StalkIcon, Kind::BatBin] {
            let mut input = quiet(v2(1800.0, 100.0));
            let mut cat = on_floor(480.0, &mut input);
            let before = cat.world().icons.clone();
            cat.suggest(k);
            let mut closest = f32::MAX;
            let mut lasted = 0.0;
            for _ in 0..(150.0 / DT) as usize {
                input.now += DT as f64;
                cat.update(DT, &input);
                let _ = cat.render();
                if cat.activity() == k {
                    lasted += DT;
                    for i in &before {
                        if k != Kind::BatBin || i.bin {
                            closest = closest.min((v2(i.rect.center().x, i.rect.b) - cat.pos()).len());
                        }
                    }
                } else if lasted > 0.0 {
                    break;
                }
            }
            assert!(lasted > 2.0, "{k:?} lasted {lasted} s");
            assert!(closest < 110.0, "{k:?} never got to an icon ({closest} px)");
            // Looking is all: the icons are as they were.
            assert_eq!(cat.world().icons, before);
        }
    }

    #[test]
    fn the_ledge_at_an_icon_goes_when_she_has_left() {
        let mut input = quiet(v2(1800.0, 100.0));
        let mut cat = on_floor(480.0, &mut input);
        let perched = |c: &Cat| c.world().platforms.iter().any(|p| matches!(p.surface, Surface::Icon(_)));
        assert!(!perched(&cat), "no ledges while she does not care");
        cat.suggest(Kind::BatBin);
        run(&mut cat, &mut input, 1.0);
        assert!(perched(&cat));
        run(&mut cat, &mut input, 20.0);
        // Back down to the floor.
        cat.body.stop();
        cat.body.pos = v2(900.0, FLOOR);
        cat.body.surface = Some(Surface::Floor);
        run(&mut cat, &mut input, 2.0);
        assert!(!perched(&cat), "{:?}", cat.activity());
    }

    #[test]
    fn covered_or_missing_icons_are_ignored() {
        let mut input = quiet(v2(1800.0, 100.0));
        let mut cat = on_floor(480.0, &mut input);
        let mut d = desk();
        d.windows.insert(0, Window { id: 9, rect: Rect::new(0.0, 700.0, 450.0, FLOOR), foreground: true, caption: 31.0, still: 1.0 });
        cat.set_desk(&d);
        assert!(cat.world().icons.is_empty());
        for k in [Kind::SniffIcon, Kind::BatBin] {
            let (lasted, _) = perform(&mut cat, &mut input, k);
            assert_eq!(lasted, 0.0, "{k:?}");
        }
        cat.set_desk(&desk());
        cat.set_icons(&[]);
        assert_eq!(perform(&mut cat, &mut input, Kind::PawIcon).0, 0.0);
    }

    #[test]
    fn what_she_does_with_the_pointer() {
        for k in [Kind::StalkPointer, Kind::RubPointer, Kind::AwaitPointer] {
            let mut input = quiet(v2(1550.0, 1000.0));
            let mut cat = on_floor(1750.0, &mut input);
            let (lasted, nudges) = perform(&mut cat, &mut input, k);
            assert!(lasted > 3.0, "{k:?} lasted {lasted} s");
            assert!(nudges.is_empty(), "only a swat asks to push");
        }
        // A chase wants a moving pointer.
        let mut input = quiet(v2(1550.0, 1000.0));
        let mut cat = on_floor(1750.0, &mut input);
        cat.suggest(Kind::ChasePointer);
        let (mut lasted, x) = (0.0, cat.pos().x);
        for i in 0..(5.0 / DT) as usize {
            input.now += DT as f64;
            input.cursor.x = 1550.0 - i as f32 * 2.0;
            cat.update(DT, &input);
            if cat.activity() == Kind::ChasePointer {
                lasted += DT;
            }
        }
        assert!(lasted > 2.0 && cat.pos().x < x - 80.0, "chased for {lasted} s to {}", cat.pos().x);
    }

    #[test]
    fn a_swat_asks_once_towards_the_pointer() {
        for side in [-1.0, 1.0] {
            let mut input = quiet(v2(900.0 + side * 60.0, 1010.0));
            let mut cat = on_floor(900.0, &mut input);
            let (lasted, nudges) = perform(&mut cat, &mut input, Kind::Swat);
            assert!(lasted > 1.0);
            assert_eq!(nudges.len(), 1, "{nudges:?}");
            assert_eq!(nudges[0].dir, side);
            assert!((0.0..=1.0).contains(&nudges[0].strength) && (1..=3).contains(&nudges[0].taps));
        }
    }

    #[test]
    fn no_swat_with_a_button_down_a_busy_hand_or_a_pointer_out_of_reach() {
        let mut input = quiet(v2(960.0, 1010.0));
        let mut cat = on_floor(900.0, &mut input);
        input.button = true;
        assert!(perform(&mut cat, &mut input, Kind::Swat).1.is_empty());
        input.button = false;
        input.cursor = v2(1800.0, 100.0);
        assert!(perform(&mut cat, &mut input, Kind::Swat).1.is_empty());
        // Waving about: she waits, then lets it be.
        cat.suggest(Kind::Swat);
        for i in 0..(10.0 / DT) as usize {
            input.now += DT as f64;
            input.cursor = v2(cat.pos().x + if i % 2 == 0 { 60.0 } else { -60.0 }, 1010.0);
            cat.update(DT, &input);
            assert_eq!(cat.take_nudge(), None);
        }
    }

    /// Click on her: press and release at the same spot.
    fn click(cat: &mut Cat, input: &mut Input) {
        let p = input.cursor;
        cat.event(Event::Press(p), input);
        cat.event(Event::Release(p), input);
        run(cat, input, 0.3);
    }

    #[test]
    fn poked_again_and_again_she_swats() {
        let mut input = quiet(v2(940.0, 1010.0));
        let mut cat = on_floor(900.0, &mut input);
        click(&mut cat, &mut input);
        assert_ne!(cat.activity(), Kind::Swat);
        click(&mut cat, &mut input);
        click(&mut cat, &mut input);
        assert_eq!(cat.activity(), Kind::Swat);
    }

    /// Send the pointer round her `rounds` times, not touching her; returns what she did.
    fn circle(cat: &mut Cat, input: &mut Input, rounds: f32) -> Vec<Kind> {
        let mut seen = Vec::new();
        let steps = (rounds * 1.6 / DT) as usize;
        for i in 0..steps {
            let a = i as f32 * DT / 1.6 * TAU;
            input.now += DT as f64;
            input.cursor = cat.pos() + v2(a.cos() * 130.0, a.sin() * 90.0 - 30.0);
            cat.update(DT, input);
            seen.push(cat.activity());
        }
        // The hand comes to rest beside her.
        input.cursor = cat.pos() + v2(70.0, -20.0);
        for _ in 0..(5.0 / DT) as usize {
            input.now += DT as f64;
            cat.update(DT, input);
            seen.push(cat.activity());
        }
        seen
    }

    #[test]
    fn circling_over_a_napping_cat_gets_a_swat_and_she_sleeps_on() {
        let mut input = quiet(v2(1800.0, 100.0));
        let mut cat = on_floor(900.0, &mut input);
        cat.needs.energy = 0.25;
        cat.suggest(Kind::Nap);
        run(&mut cat, &mut input, 40.0);
        assert!(cat.is_asleep(), "{:?}", cat.activity());
        let seen = circle(&mut cat, &mut input, 4.0);
        assert!(seen.contains(&Kind::Swat), "{seen:?}");
        run(&mut cat, &mut input, 30.0);
        assert_eq!(cat.activity(), Kind::Nap);
    }

    #[test]
    fn a_deep_sleeper_stays_asleep() {
        let mut input = quiet(v2(1800.0, 100.0));
        let mut cat = on_floor(900.0, &mut input);
        cat.needs.energy = 0.2;
        cat.suggest(Kind::Sleep);
        run(&mut cat, &mut input, 60.0);
        assert!(cat.is_asleep() && cat.activity() == Kind::Sleep);
        circle(&mut cat, &mut input, 6.0);
        assert!(cat.is_asleep() && cat.activity() == Kind::Sleep, "{:?}", cat.activity());
        // Windows closing and growing around her do not wake her either.
        let mut d = desk();
        d.windows[0].rect = Rect::new(0.0, 0.0, 1920.0, FLOOR);
        d.windows[0].rect.l = 1200.0;
        cat.set_desk(&d);
        run(&mut cat, &mut input, 2.0);
        d.windows.clear();
        cat.set_desk(&d);
        run(&mut cat, &mut input, 5.0);
        assert_eq!(cat.activity(), Kind::Sleep);
    }

    /// Drag her window `step` pixels, ten times a second for a second.
    fn drag(cat: &mut Cat, input: &mut Input, step: f32) -> Vec<Kind> {
        let mut d = desk();
        let mut seen = Vec::new();
        for _ in 0..10 {
            d.windows[0].rect.l += step;
            d.windows[0].rect.r += step;
            cat.set_desk(&d);
            for _ in 0..3 {
                input.now += DT as f64;
                cat.update(DT, input);
                seen.push(cat.activity());
            }
        }
        for _ in 0..(6.0 / DT) as usize {
            input.now += DT as f64;
            cat.update(DT, input);
            seen.push(cat.activity());
        }
        seen
    }

    #[test]
    fn rides_a_slow_window_and_leaves_a_fast_one() {
        let mut input = quiet(v2(1800.0, 100.0));
        let mut cat = on_window(900.0, &mut input);
        let seen = drag(&mut cat, &mut input, 15.0);
        assert!(seen.contains(&Kind::Ride) && !seen.contains(&Kind::HopOff), "{seen:?}");
        assert_eq!(cat.body.surface, Some(Surface::Window(1)));

        let mut input = quiet(v2(1800.0, 100.0));
        let mut cat = on_window(900.0, &mut input);
        let seen = drag(&mut cat, &mut input, 70.0);
        assert!(seen.contains(&Kind::HopOff), "{seen:?}");
        assert!((cat.pos().y - FLOOR).abs() < 1.0, "she is at {:?}", cat.pos());
    }

    #[test]
    fn looks_up_when_a_window_closes_or_is_maximised() {
        let closed = Desk { windows: Vec::new(), ..desk() };
        let mut big = desk();
        big.windows[0].rect = Rect::new(0.0, 0.0, 1920.0, FLOOR);
        for after in [closed, big] {
            let mut input = quiet(v2(1800.0, 100.0));
            let mut cat = on_floor(480.0, &mut input);
            cat.set_desk(&after);
            run(&mut cat, &mut input, 0.2);
            assert_eq!(cat.activity(), Kind::Wonder);
            // Once is enough for a while.
            run(&mut cat, &mut input, 10.0);
            cat.set_desk(&desk());
            run(&mut cat, &mut input, 1.0);
            cat.set_desk(&after);
            run(&mut cat, &mut input, 0.2);
            assert_ne!(cat.activity(), Kind::Wonder);
        }
    }

    /// Seconds per hour on the move with a pointer lying by her and icons around.
    #[test]
    fn she_stays_calm_with_all_of_it_around() {
        let (hours, dt) = (4.0f32, 0.05f32);
        let (mut moving, mut own) = (0.0, 0);
        for seed in 1..=3 {
            let mut cat = Cat::new(Settings { seed, character: Character::Calm, ..Settings::default() }, &desk(), None, 1_700_000_000.0);
            cat.set_icons(&icons());
            let mut input = quiet(v2(500.0, 1000.0));
            let mut before = Kind::Rest;
            for _ in 0..(hours * 3600.0 / dt) as usize {
                input.now += dt as f64;
                cat.update(dt, &input);
                if cat.body.busy_moving() {
                    moving += dt;
                }
                let k = cat.activity();
                if k != before && OWN.contains(&k) {
                    own += 1;
                }
                before = k;
            }
        }
        let (moving, own) = (moving / (hours * 3.0), own as f32 / (hours * 3.0));
        assert!(moving < 90.0, "{moving} s/h on the move");
        // They happen, but only now and then.
        assert!(own > 0.2 && own < 8.0, "{own} an hour");
    }
}
