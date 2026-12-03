//! A cat-themed wallpaper as the cat sees it: a plain-data map of the places in it, and what
//! she does there.
//!
//! The host (or an example) describes the scene in desktop pixels as a [`SceneMap`] and gives it
//! to the cat with [`Cat::set_scene`](crate::sim::Cat::set_scene), or `None` when there is
//! none. The crate does no I/O: how the map gets from the wallpaper to the cat is the host's
//! business. The map holds:
//!
//! - **houses**: an entrance she can walk to, a door, and an inside area where she is hidden;
//! - **scratching posts**;
//! - **ledges**: platforms and tree levels, which join the windows and the taskbar as surfaces
//!   she can stand on and jump between (windows in front cover them, like anything else);
//! - **beds**: sleeping spots;
//! - **residents**: other animals living in the scene (they are seen like any other animal, so
//!   she greets them with the meetings from [`crate::social`]).
//!
//! What she does with it, chosen by her mood like everything else and never as a fixed loop:
//! [`Kind::House`] (go in, rest or sleep inside, peek out, come out), [`Kind::Scratch`]
//! (scratch the post), [`Kind::Perch`] (climb the levels and sit or sleep up there, looking
//! down) and, once, [`Kind::Happy`] when the map appears (she notices, chirps, hops, and runs to
//! her favourite spot). Which house she likes best is remembered.
//!
//! Layering is the host's job, with the help of [`SceneMap::hide_inside`] and
//! [`Cat::shelter`](crate::sim::Cat::shelter): while she is inside a house only what shows in
//! its door may be drawn.

use crate::anim::{EarMode, Gait, TailMode};
use crate::body::Goal;
use crate::brain::{posture, var, Act, Ctx, Groom, Kind, Nap, Rest, RestAct, Travel, User, Var};
use crate::math::*;
use crate::raster::Image;
use crate::rig::{Pose, FL, FR};
use crate::rng::Rng;
use crate::social::{AnimalId, Gesture, Peer};
use crate::voice::Call;
use crate::world::{Platform, Rect, Surface};

/// A cat house.
#[derive(Clone, Debug, PartialEq)]
pub struct House {
    pub id: u32,
    /// Where she stands in front of the door (on a surface of the desktop or of the scene).
    pub entrance: V2,
    /// The opening: what shows of her while she is inside.
    pub door: Rect,
    /// The inside: she is hidden there except in the door. Its bottom is the floor she walks
    /// on, level with the entrance.
    pub inside: Rect,
}

/// A scratching post.
#[derive(Clone, Debug, PartialEq)]
pub struct Post {
    pub id: u32,
    /// Where it stands (its foot, on a surface).
    pub at: V2,
    /// Height in pixels.
    pub height: f32,
}

/// A platform or level of a tree: a stretch she can stand on.
#[derive(Clone, Debug, PartialEq)]
pub struct Ledge {
    pub id: u32,
    pub x0: f32,
    pub x1: f32,
    pub y: f32,
}

/// A place to sleep (on a ledge or on the floor).
#[derive(Clone, Debug, PartialEq)]
pub struct Bed {
    pub id: u32,
    pub at: V2,
}

/// Another animal that lives in the scene.
#[derive(Clone, Debug, PartialEq)]
pub struct Resident {
    pub id: u32,
    /// Where its feet are, and which way it faces.
    pub at: V2,
    pub dir: f32,
    /// Pixels per centimetre of its body.
    pub scale: f32,
    pub asleep: bool,
}

/// Ids of residents start here, so they can never be taken for a cat of the group.
pub const RESIDENT_BASE: AnimalId = 1_000_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SceneMap {
    pub houses: Vec<House>,
    pub posts: Vec<Post>,
    pub ledges: Vec<Ledge>,
    pub beds: Vec<Bed>,
    pub residents: Vec<Resident>,
}

impl Resident {
    /// How the cats see it.
    pub fn peer(&self) -> Peer {
        Peer {
            id: RESIDENT_BASE + self.id,
            pos: self.at,
            dir: self.dir,
            scale: self.scale,
            kind: if self.asleep { Kind::Nap } else { Kind::Rest },
            stage: crate::mood::Stage::Fine,
            asleep: self.asleep,
            playing: false,
            moving: false,
            gesture: Gesture::None,
        }
    }
}

impl SceneMap {
    pub fn is_empty(&self) -> bool {
        *self == SceneMap::default()
    }

    pub fn house(&self, id: u32) -> Option<&House> {
        self.houses.iter().find(|h| h.id == id)
    }

    /// The scene's surfaces for [`World`]: the ledges, minus what windows cover.
    pub fn platforms(&self, w: &crate::world::Desk, headroom_cm: f32) -> Vec<Platform> {
        let mut out = Vec::new();
        for l in &self.ledges {
            let Some(mi) = w.monitors.iter().position(|m| m.rect.contains(v2((l.x0 + l.x1) * 0.5, l.y - 1.0))).or_else(|| w.monitors.iter().position(|m| m.rect.contains(v2(l.x0 + 1.0, l.y - 1.0)))) else {
                continue;
            };
            let m = &w.monitors[mi];
            let head = headroom_cm * m.scale;
            let mut spans = vec![(l.x0.max(m.rect.l), l.x1.min(m.rect.r))];
            for o in &w.windows {
                if o.rect.t < l.y + 4.0 && o.rect.b > l.y - head {
                    let mut out_spans = Vec::new();
                    for &(a, b) in &spans {
                        if o.rect.r <= a || o.rect.l >= b {
                            out_spans.push((a, b));
                            continue;
                        }
                        if o.rect.l > a {
                            out_spans.push((a, o.rect.l));
                        }
                        if o.rect.r < b {
                            out_spans.push((o.rect.r, b));
                        }
                    }
                    spans = out_spans;
                }
            }
            for (x0, x1) in spans {
                if x1 - x0 >= 26.0 * m.scale {
                    out.push(Platform { y: l.y, x0, x1, surface: Surface::Scene(l.id), monitor: mi, z: usize::MAX, still: 1e6, busy: false });
                }
            }
        }
        out
    }

    /// Hide what the house hides: every pixel of `img` (premultiplied BGRA, top-left at screen
    /// position `at`) inside the house but outside its door becomes transparent. Draw her with
    /// this while she is inside ([`Cat::shelter`](crate::sim::Cat::shelter)); outside, nothing
    /// is hidden.
    pub fn hide_inside(&self, house: u32, img: &mut Image, at: (i32, i32)) {
        let Some(h) = self.house(house) else { return };
        for y in 0..img.h {
            for x in 0..img.w {
                let p = v2((at.0 + x as i32) as f32 + 0.5, (at.1 + y as i32) as f32 + 0.5);
                if h.inside.contains(p) && !h.door.contains(p) {
                    let o = (y * img.w + x) * 4;
                    img.px[o..o + 4].fill(0);
                }
            }
        }
    }
}

/// Where she is in relation to a house: which one, and how far in (0 outside … 1 at the back,
/// out of sight).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shelter {
    pub house: u32,
    pub depth: f32,
}

/// What she has got used to in the scene (saved with her memory): how often she went into each
/// house, so that she has a favourite.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Habits {
    visits: Vec<(u32, u32)>,
}

impl Habits {
    pub fn visits(&self, house: u32) -> u32 {
        self.visits.iter().find(|v| v.0 == house).map_or(0, |v| v.1)
    }

    pub fn visit(&mut self, house: u32) {
        match self.visits.iter_mut().find(|v| v.0 == house) {
            Some(v) => v.1 += 1,
            None => self.visits.push((house, 1)),
        }
    }

    /// The house she has been in most.
    pub fn favourite(&self) -> Option<u32> {
        self.visits.iter().max_by_key(|v| (v.1, std::cmp::Reverse(v.0))).map(|v| v.0)
    }

    /// `haus_<id>=<count>` lines for the memory text.
    pub fn save(&self) -> String {
        self.visits.iter().map(|(id, n)| format!("haus_{id}={n}\n")).collect()
    }

    pub fn load(text: &str) -> Habits {
        let mut visits = Vec::new();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let Some(id) = k.trim().strip_prefix("haus_").and_then(|n| n.parse::<u32>().ok()) else { continue };
            if let Ok(n) = v.trim().parse::<u32>() {
                visits.push((id, n));
            }
        }
        Habits { visits }
    }
}

// ---- wanting -------------------------------------------------------------------------------------

/// The places on the map she could climb to, highest first: ledges and beds.
fn high_places(c: &Ctx) -> Vec<Goal> {
    let Some(map) = c.scene else { return Vec::new() };
    let Some(here) = c.body.platform(c.w) else { return Vec::new() };
    let reach = c.g.reachable(c.w.platforms.len(), here);
    let mut v: Vec<Goal> = Vec::new();
    for (i, p) in c.w.platforms.iter().enumerate() {
        if let Surface::Scene(_) = p.surface {
            if reach[i] && p.width() > 40.0 {
                v.push(Goal { surface: p.surface, at: v2(p.mid(), p.y) });
            }
        }
    }
    for b in &map.beds {
        if let Some(i) = c.w.platform_below(v2(b.at.x, b.at.y - 2.0), 4.0) {
            if reach[i] {
                v.push(Goal { surface: c.w.platforms[i].surface, at: v2(c.w.platforms[i].clamp(b.at.x), c.w.platforms[i].y) });
            }
        }
    }
    v.sort_by(|a, b| a.at.y.partial_cmp(&b.at.y).unwrap_or(core::cmp::Ordering::Equal));
    v
}

/// The platform at a point of the map, if she can get there.
fn platform_for(c: &Ctx, at: V2) -> Option<Goal> {
    let here = c.body.platform(c.w)?;
    let reach = c.g.reachable(c.w.platforms.len(), here);
    let i = c.w.platform_below(v2(at.x, at.y - 2.0), 4.0)?;
    reach[i].then(|| Goal { surface: c.w.platforms[i].surface, at: v2(c.w.platforms[i].clamp(at.x), c.w.platforms[i].y) })
}

/// What the scene adds to her scores: nothing when there is no scene.
pub fn urges(c: &Ctx, since: &dyn Fn(Kind) -> f32) -> Vec<(Kind, f32)> {
    let Some(map) = c.scene else { return Vec::new() };
    let n = &*c.needs;
    let me = c.me;
    let work = c.s.user == User::Working;
    let mut v = Vec::new();
    if !map.houses.is_empty() && since(Kind::House) > 900.0 {
        v.push((Kind::House, 0.3 + (1.0 - n.energy) * 0.6 + (1.0 - me.bold) * 0.25 + if work { 0.1 } else { 0.0 }));
    }
    if !map.posts.is_empty() && since(Kind::Scratch) > 600.0 {
        v.push((Kind::Scratch, 0.25 + n.groom * 0.25 + n.energy * 0.2 + me.playful * 0.2));
    }
    if (!map.ledges.is_empty() || !map.beds.is_empty()) && since(Kind::Perch) > 900.0 {
        v.push((Kind::Perch, 0.3 + n.explore * 0.5 + me.curious * 0.3));
    }
    v
}

/// Her activity for a scene kind, or `None` if the scene has nothing for it (or she cannot
/// get there).
pub fn make(c: &mut Ctx, k: Kind) -> Option<Box<dyn Act>> {
    let map = c.scene?;
    match k {
        Kind::House => {
            // The house she likes best, mostly; sometimes another one.
            let weights: Vec<f32> = map.houses.iter().map(|h| 1.0 + c.habits.visits(h.id) as f32 * 0.8).collect();
            if weights.is_empty() {
                return None;
            }
            let mut order: Vec<usize> = (0..map.houses.len()).collect();
            let first = c.rng.weighted(&weights);
            order.swap(0, first);
            for i in order {
                let h = map.houses[i].clone();
                if let Some(goal) = platform_for(c, h.entrance) {
                    let goal = Goal { surface: goal.surface, at: v2(h.entrance.x, goal.at.y) };
                    let visit = Box::new(HouseVisit::new(c.rng, h, c.needs.energy));
                    return Some(Box::new(Travel::new(goal, Gait::Walk, visit)));
                }
            }
            None
        }
        Kind::Scratch => {
            let weights = vec![1.0; map.posts.len()];
            if weights.is_empty() {
                return None;
            }
            let post = map.posts[c.rng.weighted(&weights)].clone();
            let goal = platform_for(c, post.at)?;
            // On the side she comes from, a body length away from the post.
            let s = c.scale();
            let side = if c.body.pos.x < post.at.x { -1.0 } else { 1.0 };
            let x = goal.at.x + side * 16.0 * s;
            let goal = Goal { surface: goal.surface, at: v2(x, goal.at.y) };
            Some(Box::new(Travel::new(goal, Gait::Walk, Box::new(ScratchPost::new(c.rng, post)))))
        }
        Kind::Perch => {
            let places = high_places(c);
            if places.is_empty() {
                return None;
            }
            // Higher is better, but not always the top.
            let w: Vec<f32> = (0..places.len()).map(|i| 1.0 + (places.len() - i) as f32).collect();
            let g = places[c.rng.weighted(&w)];
            let tired = c.needs.energy < 0.55;
            let then: Box<dyn Act> = if tired && c.rng.chance(0.6) { Box::new(Nap::new(c.rng, c.needs, c.me, c.mood)) } else { Box::new(Perch::new(c.rng)) };
            let gait = if c.rng.chance(0.25 * c.needs.energy) { Gait::Trot } else { Gait::Walk };
            Some(Box::new(Travel::new(g, gait, then)))
        }
        Kind::Happy => Some(Box::new(Happy::new(c.rng))),
        _ => None,
    }
}

fn rest_after(c: &mut Ctx) -> Box<dyn Act> {
    if c.rng.chance(0.4) {
        Box::new(Groom::new(c.rng, 1))
    } else {
        let kind = RestAct::pick(c.rng, c.needs);
        let len = c.rng.range(10.0, 40.0);
        Box::new(RestAct::new(c.rng, kind, len))
    }
}

// ---- a cat house ----------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum HStage {
    Enter,
    Inside,
    Peek,
    Leave,
}

pub struct HouseVisit {
    house: House,
    stage: HStage,
    t: f32,
    len: f32,
    peeks: u32,
    started: bool,
    kind: Rest,
    v: Var,
    sleepy: bool,
    /// Where she lies when she peeks (a fraction of the way from the back to the door).
    peek_at: f32,
}

impl HouseVisit {
    pub fn new(rng: &mut Rng, house: House, energy: f32) -> HouseVisit {
        let sleepy = energy < 0.6 && rng.chance(0.7);
        HouseVisit {
            house,
            stage: HStage::Enter,
            t: 0.0,
            len: if sleepy { rng.range(40.0, 140.0) } else { rng.range(12.0, 60.0) },
            peeks: rng.below(3) as u32,
            started: false,
            kind: *rng.pick(&[Rest::Loaf, Rest::Curl, Rest::Sphinx, Rest::Sit]),
            v: var(rng),
            sleepy,
            peek_at: rng.range(0.45, 0.75),
        }
    }

    /// Where she stands inside, at the back.
    fn back(&self, c: &Ctx) -> f32 {
        let s = c.scale();
        let inner = self.house.inside;
        // Deep inside, but a body length from the wall.
        let toward = if self.house.entrance.x < inner.center().x { 1.0 } else { -1.0 };
        let wall = if toward > 0.0 { inner.r } else { inner.l };
        (wall - toward * 14.0 * s).clamp(inner.l, inner.r)
    }

    /// 0 at the entrance … 1 at the back, from where she stands.
    fn depth(&self, c: &Ctx) -> f32 {
        let span = (self.back(c) - self.house.entrance.x).abs().max(1.0);
        clamp01((c.body.pos.x - self.house.entrance.x) * (self.back(c) - self.house.entrance.x).signum() / span)
    }
}

impl Act for HouseVisit {
    fn kind(&self) -> Kind {
        Kind::House
    }
    fn asleep(&self) -> bool {
        self.stage == HStage::Inside && self.sleepy && self.t > 8.0
    }
    fn calm(&self) -> bool {
        self.stage == HStage::Inside
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        // The scene went away while she was in there.
        if c.scene.and_then(|m| m.house(self.house.id)).is_none() {
            c.body.stop();
            return false;
        }
        self.t += c.dt;
        let to_door = if self.house.entrance.x < self.back(c) { -1.0 } else { 1.0 };
        let depth = self.depth(c);
        c.out.shelter = Some(Shelter { house: self.house.id, depth });
        match self.stage {
            HStage::Enter => {
                if !self.started {
                    self.started = true;
                    c.habits.visit(self.house.id);
                    c.body.stop();
                    c.body.walk_to(self.back(c), Gait::Walk);
                }
                c.walking();
                c.d.tail = TailMode::Posture;
                if self.t > 30.0 || (!c.body.busy_moving() && c.body.on_ground()) {
                    c.body.stop();
                    c.body.turn(to_door, true);
                    self.stage = HStage::Inside;
                    self.t = 0.0;
                }
            }
            HStage::Inside => {
                c.d.pose = posture(self.kind, &self.v);
                c.d.lids = if self.sleepy { (1.0 - self.t / 8.0).clamp(0.0, 1.0) * 0.6 } else { 0.85 };
                if self.asleep() {
                    c.d.asleep = true;
                    c.d.lids = 0.0;
                    c.d.breath = 18.0;
                }
                c.d.ears = EarMode::Swivel;
                if self.t > self.len {
                    self.t = 0.0;
                    if self.peeks > 0 {
                        self.peeks -= 1;
                        self.stage = HStage::Peek;
                        let at = self.back(c) + (self.house.entrance.x - self.back(c)) * self.peek_at;
                        c.body.walk_to(at, Gait::Walk);
                        self.len = c.rng.range(3.5, 10.0);
                    } else {
                        self.stage = HStage::Leave;
                        c.body.walk_to(self.house.entrance.x + to_door * 22.0 * c.scale(), Gait::Walk);
                    }
                }
            }
            HStage::Peek => {
                if c.body.busy_moving() {
                    c.walking();
                } else {
                    // Lying in the doorway: ears and eyes out, looking around.
                    if c.body.dir != to_door {
                        c.body.turn(to_door, false);
                    }
                    c.d.pose = posture(Rest::Sphinx, &self.v);
                    c.d.ears = EarMode::Forward;
                    c.d.arousal = 0.4;
                    let look = c.body.pos + v2(to_door * 200.0, (self.t * 0.9).sin() * 30.0 - 20.0);
                    c.look_screen(if c.s.cursor_dist < 400.0 && c.s.cursor_speed > 20.0 { c.s.cursor } else { look }, 0.8);
                    if self.t > self.len {
                        // Back in for a while, or out for good.
                        self.t = 0.0;
                        if c.rng.chance(0.5) {
                            self.stage = HStage::Inside;
                            self.len = c.rng.range(8.0, 40.0);
                            let back = self.back(c);
                            c.body.walk_to(back, Gait::Walk);
                        } else {
                            self.stage = HStage::Leave;
                            c.body.walk_to(self.house.entrance.x + to_door * 22.0 * c.scale(), Gait::Walk);
                        }
                    }
                }
            }
            HStage::Leave => {
                c.walking();
                if self.t > 30.0 || (!c.body.busy_moving() && c.body.on_ground()) {
                    c.out.shelter = None;
                    c.out.next = Some(rest_after(c));
                    return false;
                }
            }
        }
        true
    }
}

// ---- a scratching post --------------------------------------------------------------------------

pub struct ScratchPost {
    post: Post,
    t: f32,
    bouts: u32,
    phase: f32,
    pause: f32,
    strokes: u32,
    started: bool,
}

impl ScratchPost {
    pub fn new(rng: &mut Rng, post: Post) -> ScratchPost {
        ScratchPost { post, t: 0.0, bouts: 1 + rng.below(3) as u32, phase: 0.0, pause: 0.0, strokes: 6 + rng.below(6) as u32, started: false }
    }
}

impl Act for ScratchPost {
    fn kind(&self) -> Kind {
        Kind::Scratch
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        if c.scene.is_none_or(|m| !m.posts.iter().any(|p| p.id == self.post.id)) {
            return false;
        }
        if !self.started {
            self.started = true;
            c.body.stop();
            let side = if self.post.at.x >= c.body.pos.x { 1.0 } else { -1.0 };
            c.body.turn(side, true);
        }
        self.t += c.dt;
        if self.pause > 0.0 {
            // Between bouts: a look at the work, a shake.
            self.pause -= c.dt;
            c.d.pose = posture(Rest::Stand, &[0.0; 8]);
            c.d.ears = EarMode::Forward;
            c.d.tail = TailMode::Swish;
            c.look_screen(self.post.at + v2(0.0, -self.post.height * 0.5), 0.6);
            return true;
        }
        // Up against it: the front paws take turns, long strokes downwards.
        self.phase += c.dt * 4.2;
        let mut p = Pose::rear_up();
        let (a, b) = ((self.phase).sin(), (self.phase + PI).sin());
        p.feet[FL].y = 36.0 + a * 6.0;
        p.feet[FR].y = 36.0 + b * 6.0;
        p.feet[FL].x = 9.0 + (a * 0.5 + 0.5) * 2.0;
        p.feet[FR].x = 9.0 + (b * 0.5 + 0.5) * 2.0;
        p.paw_curl = [0.9 + a * 0.3, 0.9 + b * 0.3, 0.0, 0.0];
        c.d.pose = p;
        c.d.direct_legs = true;
        c.d.ears = EarMode::Forward;
        c.d.arousal = 0.5;
        c.d.lids = 0.8;
        let done = (self.phase / TAU * 2.0) as u32;
        if done >= self.strokes {
            self.phase = 0.0;
            self.strokes = 5 + c.rng.below(7) as u32;
            if self.bouts <= 1 {
                c.needs.groom = (c.needs.groom - 0.15).max(0.0);
                c.out.next = Some(rest_after(c));
                return false;
            }
            self.bouts -= 1;
            self.pause = c.rng.range(1.5, 4.0);
        }
        true
    }
}

// ---- up in the tree -------------------------------------------------------------------------------

/// Sitting or lying high up, looking down.
pub struct Perch {
    t: f32,
    len: f32,
    kind: Rest,
    v: Var,
    started: bool,
}

impl Perch {
    pub fn new(rng: &mut Rng) -> Perch {
        Perch { t: 0.0, len: rng.range(20.0, 100.0), kind: *rng.pick(&[Rest::Sit, Rest::Sit, Rest::Sphinx, Rest::Loaf]), v: var(rng), started: false }
    }
}

impl Act for Perch {
    fn kind(&self) -> Kind {
        Kind::Perch
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        if !self.started {
            self.started = true;
            c.body.stop();
            if c.rng.chance(0.4) {
                c.body.face_viewer(1.0, c.rng.range(-0.5, 0.5));
            }
        }
        self.t += c.dt;
        c.d.pose = posture(self.kind, &self.v);
        c.d.ears = EarMode::Swivel;
        c.d.tail = TailMode::Swish;
        // Looking down at the world below, now and then at the pointer.
        let down = c.body.pos + v2(c.body.dir * 160.0 * (0.5 + 0.5 * (self.t * 0.2).sin()), 260.0);
        if c.s.cursor_speed > 25.0 && c.s.cursor_dist < 300.0 {
            c.look_screen(c.s.cursor, 0.7);
        } else {
            c.look_screen(down, 0.6);
        }
        self.t < self.len
    }
}

// ---- joy when the scene appears --------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum JStage {
    Look,
    Joy,
}

/// She notices the new scene, chirps, tail up with a quiver, hops, and runs to her favourite
/// spot.
pub struct Happy {
    stage: JStage,
    t: f32,
    look: f32,
    joy: f32,
    hops: u32,
    hop_cd: f32,
}

impl Happy {
    pub fn new(rng: &mut Rng) -> Happy {
        Happy { stage: JStage::Look, t: 0.0, look: rng.range(1.2, 2.4), joy: rng.range(3.0, 5.5), hops: 1 + rng.below(3) as u32, hop_cd: rng.range(0.6, 1.4) }
    }
}

impl Act for Happy {
    fn kind(&self) -> Kind {
        Kind::Happy
    }
    fn calm(&self) -> bool {
        false
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        if self.t == 0.0 {
            c.body.stop();
        }
        self.t += c.dt;
        c.d.ears = EarMode::Forward;
        match self.stage {
            JStage::Look => {
                // She sees that something has changed: stands, looks around the new things.
                c.d.pose = Pose::stand();
                c.d.tail = TailMode::Twitch;
                c.d.arousal = 0.6;
                if let Some(m) = c.scene {
                    if let Some(h) = m.houses.first() {
                        let target = if (self.t * 0.8).sin() > 0.0 { h.entrance } else { m.posts.first().map_or(h.entrance, |p| p.at) };
                        c.look_screen(target, 0.8);
                    }
                }
                if self.t > self.look {
                    self.stage = JStage::Joy;
                    self.t = 0.0;
                    c.say(Call::Trill, false);
                }
            }
            JStage::Joy => {
                c.d.pose = Pose::stand();
                c.d.tail = TailMode::Up;
                // The quiver in the straight tail.
                c.d.pose.tail_tip += (self.t * 40.0).sin() * 0.25;
                c.d.arousal = 0.9;
                c.d.lids = 0.8;
                c.out.purr = 0.4;
                c.out.lively = 0.8;
                self.hop_cd -= c.dt;
                if self.hops > 0 && self.hop_cd <= 0.0 && c.body.on_ground() {
                    // A little hop on the spot.
                    self.hops -= 1;
                    self.hop_cd = c.rng.range(0.8, 1.8);
                    let s = c.scale();
                    let at = c.body.pos + v2(c.body.dir * c.rng.range(10.0, 35.0) * s, 0.0);
                    c.body.pounce(c.w, at);
                }
                if self.t > self.joy && c.body.on_ground() {
                    let next = favourite_spot(c);
                    c.out.next = Some(next);
                    return false;
                }
            }
        }
        true
    }
}

/// Run to the favourite spot: her favourite house if she has one, else somewhere high or the
/// post; then rest there.
fn favourite_spot(c: &mut Ctx) -> Box<dyn Act> {
    let Some(map) = c.scene else { return rest_after(c) };
    let fav = c.habits.favourite().and_then(|id| map.house(id)).map(|h| h.entrance);
    let at = fav.or_else(|| map.posts.first().map(|p| p.at)).or_else(|| map.houses.first().map(|h| h.entrance));
    let gait = if c.needs.energy > 0.5 { Gait::Run } else { Gait::Trot };
    if let Some(g) = at.and_then(|a| platform_for(c, a)) {
        let then = rest_after(c);
        return Box::new(Travel::new(g, gait, then));
    }
    rest_after(c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{Desk, Monitor, Window, World};

    fn desk() -> Desk {
        Desk {
            monitors: vec![Monitor { rect: Rect::new(0.0, 0.0, 1920.0, 1080.0), work: Rect::new(0.0, 0.0, 1920.0, 1040.0), scale: 2.4 }],
            windows: vec![Window { id: 1, rect: Rect::new(1200.0, 400.0, 1800.0, 900.0), foreground: false, caption: 31.0, still: 500.0 }],
        }
    }

    #[test]
    fn ledges_become_surfaces_and_windows_cover_them() {
        let map = SceneMap { ledges: vec![Ledge { id: 4, x0: 300.0, x1: 700.0, y: 800.0 }, Ledge { id: 5, x0: 1000.0, x1: 1500.0, y: 600.0 }, Ledge { id: 6, x0: 5000.0, x1: 5400.0, y: 600.0 }], ..Default::default() };
        let p = map.platforms(&desk(), 30.0);
        // The first stays whole; the second is cut where the window covers it; the third is
        // not on any monitor.
        assert_eq!(p.len(), 2, "{p:?}");
        assert_eq!((p[0].x0, p[0].x1, p[0].surface), (300.0, 700.0, Surface::Scene(4)));
        assert_eq!((p[1].x0, p[1].x1, p[1].surface), (1000.0, 1200.0, Surface::Scene(5)));
        // They are part of the world next to windows and the taskbar.
        let w = World::build_with(&desk(), 30.0, Some(&map));
        assert!(w.platforms.iter().any(|p| p.surface == Surface::Floor));
        assert!(w.platforms.iter().any(|p| p.surface == Surface::Window(1)));
        assert!(w.platforms.iter().any(|p| p.surface == Surface::Scene(4)));
        assert_eq!(World::build_with(&desk(), 30.0, None).platforms, World::build(&desk(), 30.0).platforms);
    }

    #[test]
    fn a_house_hides_everything_but_the_door() {
        let map = SceneMap {
            houses: vec![House { id: 1, entrance: v2(100.0, 200.0), door: Rect::new(80.0, 150.0, 100.0, 200.0), inside: Rect::new(100.0 - 120.0, 100.0, 100.0, 200.0) }],
            ..Default::default()
        };
        let mut img = Image::new(40, 40);
        img.px.iter_mut().for_each(|b| *b = 255);
        // Image at (70, 160): covers x 70..110, y 160..200.
        map.hide_inside(1, &mut img, (70, 160));
        let alpha = |x: usize, y: usize| img.px[(y * 40 + x) * 4 + 3];
        assert_eq!(alpha(0, 0), 0, "inside the house, in front of the door: hidden (x 70)");
        assert_eq!(alpha(15, 20), 255, "in the door: visible (x 85, y 180)");
        assert_eq!(alpha(35, 20), 255, "outside the house (x 105): visible");
        // An unknown house hides nothing.
        let mut other = Image::new(4, 4);
        other.px.iter_mut().for_each(|b| *b = 7);
        map.hide_inside(99, &mut other, (0, 0));
        assert!(other.px.iter().all(|&b| b == 7));
    }

    // ---- a cat in a scene -------------------------------------------------------------------

    use crate::sim::{Cat, Input, Settings};

    const NOW: f64 = 1_700_000_000.0;
    const FLOOR: f32 = 1040.0;

    fn big_desk() -> Desk {
        Desk { monitors: vec![Monitor { rect: Rect::new(0.0, 0.0, 1920.0, 1080.0), work: Rect::new(0.0, 0.0, 1920.0, FLOOR), scale: 2.4 }], windows: vec![] }
    }

    /// Two houses, a tree of three levels with a bed on the middle one, a post and a resident.
    fn fake_map() -> SceneMap {
        SceneMap {
            houses: vec![
                House { id: 1, entrance: v2(420.0, FLOOR), door: Rect::new(340.0, FLOOR - 110.0, 400.0, FLOOR), inside: Rect::new(60.0, FLOOR - 160.0, 400.0, FLOOR) },
                House { id: 2, entrance: v2(1500.0, FLOOR), door: Rect::new(1520.0, FLOOR - 110.0, 1580.0, FLOOR), inside: Rect::new(1520.0, FLOOR - 160.0, 1860.0, FLOOR) },
            ],
            posts: vec![Post { id: 1, at: v2(800.0, FLOOR), height: 150.0 }],
            ledges: vec![Ledge { id: 1, x0: 1000.0, x1: 1300.0, y: FLOOR - 150.0 }, Ledge { id: 2, x0: 1050.0, x1: 1250.0, y: FLOOR - 290.0 }, Ledge { id: 3, x0: 980.0, x1: 1180.0, y: FLOOR - 430.0 }],
            beds: vec![Bed { id: 1, at: v2(1200.0, FLOOR - 290.0) }],
            residents: vec![Resident { id: 1, at: v2(1700.0, FLOOR), dir: -1.0, scale: 2.4, asleep: false }],
        }
    }

    fn quiet() -> Input {
        Input { now: NOW, hour: 15.0, day: 1, cursor: v2(1900.0, 30.0), keys: 1e4, idle: 5.0, ..Default::default() }
    }

    fn cat(seed: u64) -> Cat {
        let mut c = Cat::new(Settings { seed, ..Settings::default() }, &big_desk(), None, NOW);
        c.body.pos.x = 300.0;
        c
    }

    fn run(c: &mut Cat, seconds: f32, mut watch: impl FnMut(&Cat)) {
        let mut i = quiet();
        for _ in 0..(seconds / 0.25) as usize {
            i.now += 0.25;
            c.update(0.25, &i);
            watch(c);
        }
    }

    #[test]
    fn a_scene_that_appears_makes_her_happy_and_its_surfaces_join_hers() {
        let mut c = cat(3);
        let floor_only = c.world().platforms.len();
        run(&mut c, 20.0, |_| {});
        assert_ne!(c.activity(), Kind::Happy);
        c.set_scene(Some(fake_map()));
        assert!(c.world().platforms.iter().any(|p| p.surface == Surface::Scene(2)), "{:?}", c.world().platforms);
        assert!(c.world().platforms.len() >= floor_only + 3);
        let mut happy = 0.0;
        run(&mut c, 12.0, |c| {
            if c.activity() == Kind::Happy {
                happy += 0.25;
            }
        });
        assert!(happy >= 2.0, "she was happy for {happy} s");
        // The same map again changes nothing; none takes the surfaces away.
        c.set_scene(Some(fake_map()));
        c.set_scene(None);
        assert!(c.world().platforms.iter().all(|p| !matches!(p.surface, Surface::Scene(_))));
        assert_eq!(c.world().platforms.len(), floor_only);
        assert!(c.scene().is_none());
    }

    #[test]
    fn she_uses_the_whole_scene_with_variety() {
        let mut starts_per_seed = Vec::new();
        let mut all = std::collections::HashSet::new();
        for seed in 1..=4 {
            let mut c = cat(seed);
            c.set_scene(Some(fake_map()));
            let top = fake_map().ledges[2].y;
            let mut house_starts = Vec::new();
            let mut last = Kind::Rest;
            let (mut climbed, mut near_post, mut hidden, mut out_again) = (false, false, false, false);
            let mut t = 0.0;
            let mut i = quiet();
            for _ in 0..(2.5 * 3600.0 / 0.25) as usize {
                i.now += 0.25;
                t += 0.25;
                c.update(0.25, &i);
                let k = c.activity();
                if k != last {
                    if k == Kind::House {
                        house_starts.push(t as u32);
                    }
                    all.insert(k);
                    last = k;
                }
                climbed |= c.pos().y <= top + 2.0 && c.body.on_ground();
                near_post |= k == Kind::Scratch && (c.pos().x - 800.0).abs() < 60.0 * 2.4 && c.pos().y == FLOOR;
                if let Some(s) = c.shelter() {
                    hidden |= s.depth > 0.95 && !c.visible();
                } else if hidden {
                    out_again = true;
                }
            }
            assert!(climbed, "seed {seed}: never up on the top level");
            assert!(near_post, "seed {seed}: never scratched the post");
            assert!(hidden && out_again, "seed {seed}: house: hidden {hidden}, came out again {out_again}");
            assert!(house_starts.len() >= 3, "seed {seed}: {house_starts:?}");
            starts_per_seed.push(house_starts);
        }
        for k in [Kind::House, Kind::Scratch, Kind::Perch, Kind::Happy] {
            assert!(all.contains(&k), "{k:?} never happened: {all:?}");
        }
        // Not on a fixed loop: the visits come at different times for different cats, and not
        // at regular intervals.
        assert!(starts_per_seed.windows(2).all(|w| w[0] != w[1]));
        for v in &starts_per_seed {
            let gaps: std::collections::HashSet<u32> = v.windows(2).map(|w| w[1] - w[0]).collect();
            assert!(gaps.len() >= 2, "{v:?}");
        }
    }

    #[test]
    fn inside_a_house_she_is_out_of_sight_and_the_map_going_away_lets_her_out() {
        let mut c = cat(9);
        c.set_scene(Some(fake_map()));
        // Wait until she is in a house.
        let mut inside = false;
        run(&mut c, 3.0 * 3600.0, |c| {
            if c.shelter().is_some_and(|s| s.depth > 0.95) && !inside {
                inside = true;
            }
        });
        assert!(inside);
        // Go on until she is in again, then take the scene away.
        let mut i = quiet();
        i.now += 1e5;
        let mut got_in = false;
        for _ in 0..(2.0 * 3600.0 / 0.25) as usize {
            i.now += 0.25;
            c.update(0.25, &i);
            if c.shelter().is_some_and(|s| s.depth > 0.95) {
                got_in = true;
                break;
            }
        }
        assert!(got_in);
        c.set_scene(None);
        run(&mut c, 30.0, |_| {});
        assert!(c.shelter().is_none() && c.visible());
        assert!(c.pos().x.is_finite() && c.pos().y.is_finite());
        assert!(matches!(c.world().platform_at(c.pos()).map(|i| c.world().platforms[i].surface), Some(Surface::Floor)));
    }

    #[test]
    fn she_greets_the_resident_and_remembers_the_house_she_likes() {
        let mut met = 0;
        let mut noses = 0;
        for seed in 11..15 {
            let mut c = cat(seed);
            c.set_scene(Some(fake_map()));
            run(&mut c, 2.0 * 3600.0, |c| {
                if c.activity() == Kind::Nose {
                    noses += 1;
                }
            });
            let b = c.bonds().get(RESIDENT_BASE + 1);
            if b.familiarity > 0.0 {
                met += 1;
            }
            // Her favourite house is in her memory, and in the next cat made from it.
            let text = c.memory();
            let fav = c.habits().favourite();
            assert!(fav.is_some(), "seed {seed}");
            assert!(text.contains(&format!("haus_{}=", fav.unwrap())), "{text}");
            let again = Cat::new(Settings { seed, ..Settings::default() }, &big_desk(), Some(&text), NOW);
            assert_eq!(again.habits().favourite(), fav);
        }
        assert!(met >= 3 && noses >= 1, "met {met}, nose touches {noses}");
    }

    #[test]
    fn without_a_scene_nothing_changes() {
        // With no map, or an empty one, she is exactly the cat she was.
        let mut a = cat(5);
        let mut b = cat(5);
        b.set_scene(Some(SceneMap::default()));
        let mut i = quiet();
        for step in 0..8000 {
            i.now += 0.25;
            a.update(0.25, &i);
            b.update(0.25, &i);
            assert_eq!((a.pos(), a.activity()), (b.pos(), b.activity()), "step {step}");
        }
    }

    #[test]
    fn residents_are_peers_that_cannot_be_mistaken_for_cats() {
        let r = Resident { id: 3, at: v2(500.0, 1040.0), dir: -1.0, scale: 2.4, asleep: false };
        let p = r.peer();
        assert_eq!(p.id, RESIDENT_BASE + 3);
        assert!(p.id > 1000);
        assert_eq!((p.pos, p.gesture, p.asleep), (v2(500.0, 1040.0), Gesture::None, false));
    }

    #[test]
    fn habits_give_her_a_favourite_house_and_are_remembered() {
        let mut h = Habits::default();
        assert_eq!(h.favourite(), None);
        for id in [2, 7, 7, 3, 7, 2] {
            h.visit(id);
        }
        assert_eq!(h.favourite(), Some(7));
        assert_eq!((h.visits(2), h.visits(7), h.visits(9)), (2, 3, 0));
        let back = Habits::load(&format!("zuneigung=3\n{}x=1\nhaus_x=5\n", h.save()));
        assert_eq!(back.favourite(), Some(7));
        assert_eq!(back.visits(2), 2);
        assert_eq!(Habits::load("").favourite(), None);
    }
}
