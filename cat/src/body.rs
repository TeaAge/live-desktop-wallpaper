//! Where the cat is and how she gets somewhere: walking along surfaces, turning (through a
//! glance at the viewer), jumping with anticipation and a ballistic flight, climbing the side
//! of a window, falling when the ground disappears, riding along on a window that is moved,
//! and dangling when she is picked up.

use crate::anim::Gait;
use crate::math::*;
use crate::model::{project, view_rot, Placement};
use crate::nav::{Graph, Link, LinkKind, Reach};
use crate::rig::{Ear, Pose, HL, HR};
use crate::rng::Rng;
use crate::world::{Surface, World};

/// Gravity in cm/s².
const G: f32 = 980.0;

/// Where she wants to be.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Goal {
    pub surface: Surface,
    /// A point on that surface (screen x, and y to tell apart pieces of the same window top).
    pub at: V2,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum JumpPhase {
    /// Crouching and gathering, looking at the target.
    Prep { t: f32, len: f32 },
    Flight { t: f32, len: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Motion {
    /// Standing or walking on a surface.
    Ground,
    /// Ballistic: jumping (`to` known) or falling.
    Air { vel: V2, to: Option<V2>, t: f32, len: f32, startled: bool },
    /// On the side of a window: x of the edge, feet height, the window's left side or not,
    /// going down or not, and where it ends.
    Climb { x: f32, y: f32, left: bool, down: bool, end: f32, then: V2, pull: f32 },
    /// After a big jump: hanging by the front paws at `at` (the body's ground point), then either
    /// scrambling up to `then` or, if she misses, slipping off and dropping.
    Scramble { at: V2, then: V2, t: f32, miss: bool },
    /// Held by the scruff at the cursor.
    Held { swing: f32, swing_v: f32, last: V2, vel: V2, t: f32 },
}

/// How the body wants to be drawn this frame (on top of the behaviour's pose).
#[derive(Clone, Copy, Debug, Default)]
pub struct Overlay {
    /// Replaces the behaviour's posture with this one (jumps, climbing, dangling).
    pub pose: Option<Pose>,
    /// Snappier transitions.
    pub settle: Option<f32>,
    /// Ears and eyes of a startled cat.
    pub startled: bool,
}

pub struct Body {
    /// The point on the ground below the middle of the body, in screen pixels.
    pub pos: V2,
    pub surface: Option<Surface>,
    /// Window she stands on and her offset from its top-left corner.
    ride: Option<(u64, V2)>,
    pub motion: Motion,
    /// Facing: +1 right, −1 left.
    pub dir: f32,
    /// Continuous facing angle (0 right, π left, π/2 to the viewer), unwrapped.
    pub yaw: Spring,
    yaw_target: f32,
    /// Extra turn towards the viewer while walking (a three-quarter view), slowly drifting.
    pub bias: f32,
    pub pitch: Spring,
    pub scale: Spring,
    /// Current forward speed, cm/s.
    pub speed: f32,
    pub gait: Gait,
    /// Wanted top speed, cm/s (0: use the gait's normal speed).
    pub pace: f32,
    path: Vec<Link>,
    pub goal: Option<Goal>,
    walk_to: Option<f32>,
    jump: Option<(Link, JumpPhase)>,
    /// Seconds since landing (for the absorbing crouch), and how hard.
    pub landed: f32,
    pub land_force: f32,
    /// Set when a goal was reached, cleared by the reader.
    pub arrived: bool,
    /// Set when she could not get to the goal.
    pub stuck: bool,
    /// She fell (the ground vanished); cleared by the reader.
    pub fell: bool,
    /// The climb down is a slide: much faster.
    sliding: bool,
    pub time: f32,
    /// Other animals on the same surface (set by the simulation each frame; empty alone): she
    /// does not walk through them (see [`Other`]).
    pub others: Vec<Other>,
    /// How close she may come to another animal while walking, screen pixels.
    pub apart: f32,
    /// Seconds she has been held back by another animal, and whether she was this frame.
    pub held_back: f32,
    held_now: bool,
    /// She gave up waiting and turned away (cleared by the reader).
    pub gave_way: bool,
    /// Her limits and boldness for planning (the cat sets them).
    pub reach: Reach,
    /// Seconds before she tries a big jump again after missing one, and how often she missed.
    pub big_cool: f32,
    big_miss: u8,
    /// The big jump in progress will miss the edge.
    will_miss: bool,
    /// The tree whose trunk she is climbing.
    tree: Option<u32>,
}

/// Another animal on her surface that she must not walk through.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Other {
    /// Where its feet are (screen pixels).
    pub pos: V2,
    /// How long she waits for it to move before she gives up and turns away.
    pub patience: f32,
}

/// Normal speeds per gait, cm/s.
pub fn gait_speed(g: Gait) -> f32 {
    match g {
        Gait::Walk => 42.0,
        Gait::Trot => 95.0,
        Gait::Run => 290.0,
        Gait::Stalk => 16.0,
    }
}

impl Body {
    pub fn new(pos: V2, scale: f32) -> Body {
        Body {
            pos,
            surface: None,
            ride: None,
            motion: Motion::Ground,
            dir: 1.0,
            yaw: Spring::new(0.25),
            yaw_target: 0.25,
            bias: 0.25,
            pitch: Spring::new(0.0),
            scale: Spring::new(scale),
            speed: 0.0,
            gait: Gait::Walk,
            pace: 0.0,
            path: Vec::new(),
            goal: None,
            walk_to: None,
            jump: None,
            landed: 10.0,
            land_force: 0.0,
            arrived: false,
            stuck: false,
            fell: false,
            sliding: false,
            time: 0.0,
            others: Vec::new(),
            apart: 0.0,
            held_back: 0.0,
            held_now: false,
            gave_way: false,
            reach: Reach::default(),
            big_cool: 0.0,
            big_miss: 0,
            will_miss: false,
            tree: None,
        }
    }

    pub fn on_ground(&self) -> bool {
        matches!(self.motion, Motion::Ground) && self.jump.is_none()
    }

    pub fn busy_moving(&self) -> bool {
        self.goal.is_some() || self.walk_to.is_some() || !self.on_ground()
    }

    pub fn held(&self) -> bool {
        matches!(self.motion, Motion::Held { .. })
    }

    /// How far the held cat swings (−1..1, negative when her lower body swings to the left of
    /// the screen); 0 when she is not held.
    pub fn swing(&self) -> f32 {
        match self.motion {
            Motion::Held { swing, .. } => swing,
            _ => 0.0,
        }
    }

    /// The platform index she stands on in `w`.
    pub fn platform(&self, w: &World) -> Option<usize> {
        if !matches!(self.motion, Motion::Ground) {
            return None;
        }
        let i = w.platform_at(self.pos)?;
        Some(i)
    }

    /// Placement for drawing.
    pub fn placement(&self, w: &World) -> Placement {
        let scale = self.scale.x;
        let mut pl = Placement { pos: self.pos, scale, yaw: self.yaw.x, pitch: self.pitch.x, ground: None };
        match self.motion {
            Motion::Ground => pl.ground = Some(self.pos.y),
            Motion::Air { .. } => {
                pl.ground = w.platform_below(self.pos, 0.0).map(|i| w.platforms[i].y).filter(|gy| gy - self.pos.y < 120.0 * scale);
            }
            Motion::Climb { x, y, .. } => {
                // Paws on the edge line.
                pl.pos = v2(0.0, 0.0);
                let r = view_rot(&pl);
                let (o, _) = project(&pl, &r, v3(0.0, 0.0, 0.0));
                pl.pos = v2(x, y) - o;
            }
            Motion::Scramble { .. } => {}
            Motion::Held { .. } => {
                pl.pos = v2(0.0, 0.0);
                let r = view_rot(&pl);
                let (o, _) = project(&pl, &r, SCRUFF);
                pl.pos = self.pos - o;
            }
        }
        pl
    }

    /// Facing angle for a direction, with the three-quarter turn towards the viewer.
    fn facing(&self, dir: f32) -> f32 {
        if dir > 0.0 {
            self.bias
        } else {
            PI - self.bias
        }
    }

    /// Turn to face `dir` (±1). `via_viewer`: turn round through facing the viewer (usual) or
    /// with the back to the viewer.
    pub fn turn(&mut self, dir: f32, via_viewer: bool) {
        let dir = if dir >= 0.0 { 1.0 } else { -1.0 };
        let cur = self.yaw_target;
        let mut d = wrap(self.facing(dir) - cur);
        if d.abs() > 1.0 && ((cur + d * 0.5).sin() > 0.0) != via_viewer {
            // Go the other way round.
            d -= d.signum() * TAU;
        }
        self.yaw_target = cur + d;
        self.dir = dir;
    }

    /// Face the viewer (`k` = 1) or away (`k` = −1), with an offset to the side.
    pub fn face_viewer(&mut self, k: f32, side: f32) {
        let want = if k > 0.0 { PI / 2.0 } else { -PI / 2.0 } + side;
        let cur = self.yaw_target;
        self.yaw_target = cur + wrap(want - cur);
        self.dir = if self.yaw_target.cos() >= 0.0 { 1.0 } else { -1.0 };
    }

    /// Face along the current direction again (after facing the viewer).
    pub fn face_dir(&mut self) {
        let want = self.facing(self.dir);
        let cur = self.yaw_target;
        self.yaw_target = cur + wrap(want - cur);
    }

    pub fn facing_viewer(&self) -> f32 {
        self.yaw.x.sin()
    }

    /// Walk to `x` on the current surface.
    pub fn walk_to(&mut self, x: f32, gait: Gait) {
        self.goal = None;
        self.path.clear();
        self.walk_to = Some(x);
        self.gait = gait;
        self.arrived = false;
        self.stuck = false;
    }

    /// Go to a goal anywhere, finding the way.
    pub fn go(&mut self, w: &World, g: &Graph, goal: Goal, gait: Gait) -> bool {
        self.gait = gait;
        self.arrived = false;
        self.stuck = false;
        let Some(from) = self.platform(w) else {
            self.goal = Some(goal);
            return true;
        };
        let Some(to) = find_platform(w, goal) else {
            self.stuck = true;
            return false;
        };
        match g.path(w, from, self.pos.x, to, goal.at.x) {
            Some(p) => {
                self.path = p;
                self.goal = Some(goal);
                self.walk_to = None;
                true
            }
            None => {
                self.stuck = true;
                false
            }
        }
    }

    pub fn stop(&mut self) {
        self.goal = None;
        self.path.clear();
        self.walk_to = None;
        self.sliding = false;
    }

    /// Slide down the window side of a climbing-down link, from where she stands.
    pub fn slide(&mut self, w: &World, g: &Graph, link: Link) -> bool {
        let here = self.platform(w);
        // The desktop may have changed since the link was looked up.
        if here != Some(link.from) || !g.links.contains(&link) || !matches!(link.kind, LinkKind::ClimbDown { .. }) {
            return false;
        }
        let Some(to) = w.platforms.get(link.to) else { return false };
        self.goal = Some(Goal { surface: to.surface, at: v2(link.x1, to.y) });
        self.path = vec![link];
        self.walk_to = None;
        self.gait = Gait::Walk;
        self.arrived = false;
        self.stuck = false;
        self.sliding = true;
        true
    }

    /// Rehome at a reported ground point and let gravity find the current desktop below.
    pub fn rehome_falling(&mut self, pos: V2) {
        self.stop();
        self.jump = None;
        self.ride = None;
        self.surface = None;
        self.motion = Motion::Air { vel: v2(0.0, 0.0), to: None, t: 0.0, len: 0.0, startled: false };
        self.pos = pos;
        self.landed = 0.0;
    }

    /// Picked up at the scruff.
    pub fn grab(&mut self, cursor: V2) {
        self.stop();
        self.jump = None;
        self.ride = None;
        self.surface = None;
        self.motion = Motion::Held { swing: 0.0, swing_v: 0.0, last: cursor, vel: v2(0.0, 0.0), t: 0.0 };
        self.pos = cursor;
    }

    /// Let go: she falls from where she is, with the throw's speed.
    pub fn release(&mut self) {
        if let Motion::Held { vel, swing, .. } = self.motion {
            let s = self.scale.x;
            let v = v2(vel.x.clamp(-500.0 * s, 500.0 * s), vel.y.clamp(-600.0 * s, 400.0 * s));
            // The fall starts from the body's ground point, below the scruff.
            let pl = Placement { pos: v2(0.0, 0.0), scale: s, yaw: self.yaw.x, pitch: self.pitch.x, ground: None };
            let r = view_rot(&pl);
            let (scruff, _) = project(&pl, &r, SCRUFF);
            let (origin, _) = project(&pl, &r, v3(0.0, 0.0, 0.0));
            self.pos = self.pos - scruff + origin;
            self.motion = Motion::Air { vel: v, to: None, t: 0.0, len: 0.0, startled: false };
            let _ = swing;
            if v.x.abs() > 20.0 {
                self.dir = v.x.signum();
            }
        }
    }

    /// Move the held cat.
    pub fn hold_at(&mut self, cursor: V2) {
        if let Motion::Held { .. } = self.motion {
            self.pos = cursor;
        }
    }

    /// The desktop changed: ride along with a moved window, or fall if the ground is gone.
    pub fn rehome(&mut self, old: &World, new: &World) {
        match self.motion {
            Motion::Ground => {
                // Crouching for a big jump at a window that has gone: she gives it up.
                if let Some((l, JumpPhase::Prep { .. })) = self.jump {
                    let target = old.platforms.get(l.to).map(|p| v2(l.x1, p.y));
                    if l.kind == LinkKind::BigJump && target.is_none_or(|at| new.platform_at(at).is_none()) {
                        self.stop();
                        self.jump = None;
                        self.stuck = true;
                    }
                }
            }
            // Up a tree whose window moved or closed: she lets go.
            Motion::Climb { x, y, .. } if self.tree.is_some() => {
                if !new.platforms.iter().any(|p| Some(p.surface) == self.tree.map(Surface::Tree)) {
                    self.drop_from(v2(x, y));
                }
                return;
            }
            // Hanging at an edge that is no longer there.
            Motion::Scramble { then, .. } => {
                if new.platform_at(then).is_none() {
                    self.drop_from(self.pos);
                }
                return;
            }
            // In flight towards a window that has gone: no landing in mid-air, she falls.
            Motion::Air { vel, to: Some(_), t, len, .. } if self.jump.is_some_and(|(l, _)| l.kind == LinkKind::BigJump) => {
                if let Some((l, _)) = self.jump {
                    let target = old.platforms.get(l.to).map(|p| v2(l.x1, p.y));
                    if target.is_none_or(|at| new.platform_at(at).is_none()) {
                        self.stop();
                        self.jump = None;
                        self.motion = Motion::Air { vel, to: None, t, len, startled: true };
                        self.fell = true;
                    }
                }
                return;
            }
            _ => return,
        }
        // The window she is on (or the one an element she is on belongs to) moved: ride along.
        let ridden = match self.surface {
            Some(Surface::Window(id)) => Some(id),
            Some(Surface::Ui(_)) => old.platform_at(self.pos).and_then(|i| old.desk.windows.get(old.platforms[i].z)).map(|w| w.id),
            _ => None,
        };
        if let Some(id) = ridden {
            let before = old.desk.windows.iter().find(|w| w.id == id).map(|w| v2(w.rect.l, w.rect.t));
            let after = new.desk.windows.iter().find(|w| w.id == id).map(|w| v2(w.rect.l, w.rect.t));
            if let (Some(a), Some(b)) = (before, after) {
                self.pos += b - a;
                if let Some(g) = self.goal.as_mut() {
                    if g.surface == Surface::Window(id) {
                        g.at += b - a;
                    }
                }
            }
        }
        match new.platform_at(self.pos) {
            Some(i) => {
                let p = &new.platforms[i];
                self.pos.y = p.y;
                self.surface = Some(p.surface);
                // Re-plan: platform indices changed.
                if let Some(goal) = self.goal {
                    if self.jump.is_none() {
                        self.path.clear();
                        let g = Graph::build(new, self.reach);
                        if let Some(to) = find_platform(new, goal) {
                            if let Some(path) = g.path(new, i, self.pos.x, to, goal.at.x) {
                                self.path = path;
                            } else {
                                self.goal = None;
                                self.stuck = true;
                            }
                        } else {
                            self.goal = None;
                            self.stuck = true;
                        }
                    }
                }
            }
            None => {
                // The window was closed, minimised or covered: fall.
                self.stop();
                self.jump = None;
                self.motion = Motion::Air { vel: v2(0.0, -40.0 * self.scale.x), to: None, t: 0.0, len: 0.0, startled: true };
                self.surface = None;
                self.fell = true;
            }
        }
    }

    /// Let go at `at` and fall (the window or tree she was on has gone).
    fn drop_from(&mut self, at: V2) {
        self.stop();
        self.jump = None;
        self.tree = None;
        self.surface = None;
        self.pos = at;
        self.motion = Motion::Air { vel: v2(0.0, -20.0 * self.scale.x), to: None, t: 0.0, len: 0.0, startled: true };
        self.fell = true;
    }

    /// Advance; returns the posture overlay for jumps, climbing and dangling.
    pub fn update(&mut self, dt: f32, w: &World, rng: &mut Rng) -> Overlay {
        self.time += dt;
        let target_scale = w.scale_at(self.pos);
        self.scale.step(target_scale, 0.6, dt);
        let s = self.scale.x;
        self.bias = 0.22 + 0.12 * wander(self.time * 0.02, 0xB1A5);
        self.landed += dt;
        self.big_cool = (self.big_cool - dt).max(0.0);
        let mut ov = Overlay::default();
        match self.motion {
            Motion::Ground => {
                self.pitch.step(0.0, 0.2, dt);
                self.held_now = false;
                self.ground_move(dt, w, rng, &mut ov);
                self.wait_for_others(dt, rng);
            }
            Motion::Air { mut vel, to, mut t, len, startled } => {
                t += dt;
                vel.y += G * s * dt;
                let next = self.pos + vel * dt;
                // Body follows the flight path a little (nose up rising, down falling).
                let big = self.jump.is_some_and(|(l, _)| l.kind == LinkKind::BigJump);
                let tilt = (-vel.y / (vel.x.abs() + 200.0 * s)).atan() * if big { 0.8 } else { 0.45 } * if to.is_some() { 1.0 } else { 0.4 };
                let lim = if big { 1.1 } else { 0.6 };
                self.pitch.step(tilt.clamp(-lim, lim), 0.12, dt);
                let progress = if len > 0.0 { t / len } else { 0.5 };
                ov.pose = Some(if to.is_some() { flight_pose(progress, vel.y) } else { fall_pose(t) });
                ov.settle = Some(0.25);
                ov.startled = startled;
                // Landing: crossing a surface downwards.
                let mut landed = None;
                if vel.y > 0.0 {
                    if let Some(target) = to {
                        if progress >= 1.0 || (next.y >= target.y && self.pos.y <= target.y + 1.0) {
                            landed = Some(target);
                        }
                    }
                    if landed.is_none() {
                        for p in &w.platforms {
                            if next.x >= p.x0 && next.x <= p.x1 && self.pos.y <= p.y && next.y >= p.y && (to.is_none() || progress > 0.9) {
                                landed = Some(v2(next.x, p.y));
                                break;
                            }
                        }
                    }
                }
                // Never fall out of the world.
                if landed.is_none() && next.y > w.bounds.b + 10.0 {
                    let x = next.x.clamp(w.bounds.l + 20.0, w.bounds.r - 20.0);
                    let floor = w.platform_below(v2(x, w.bounds.t), 1e6).map(|i| w.platforms[i].y).unwrap_or(w.bounds.b);
                    landed = Some(v2(x, floor));
                }
                // A big jump ends hanging from the edge, not standing.
                let grab = match (landed, self.jump) {
                    (Some(at), Some((l, _))) if l.kind == LinkKind::BigJump && to == Some(at) => Some((at, l)),
                    _ => None,
                };
                if let Some((at, l)) = grab {
                    let then = v2(l.x1, w.platforms.get(l.to).map(|p| p.y).unwrap_or(at.y));
                    self.pos = at;
                    self.speed = 0.0;
                    self.surface = None;
                    self.motion = Motion::Scramble { at, then, t: 0.0, miss: self.will_miss };
                } else if let Some(at) = landed {
                    self.pos = at;
                    self.motion = Motion::Ground;
                    self.land_force = (vel.y / (s * 600.0)).clamp(0.2, 1.0);
                    self.landed = 0.0;
                    self.surface = w.platform_at(at).map(|i| w.platforms[i].surface);
                    if let Some((link, _)) = self.jump.take() {
                        if link.kind == LinkKind::BigJump {
                            // Landed somewhere else than the edge: the plan is off.
                            self.stop();
                            self.stuck = true;
                        } else if !self.path.is_empty() && self.path[0] == link {
                            self.path.remove(0);
                        }
                    }
                    self.speed *= 0.3;
                } else {
                    self.pos = next;
                    // Bounce off monitor sides.
                    if self.pos.x < w.bounds.l + 10.0 && vel.x < 0.0 || self.pos.x > w.bounds.r - 10.0 && vel.x > 0.0 {
                        vel.x = -vel.x * 0.3;
                    }
                    self.motion = Motion::Air { vel, to, t, len, startled };
                }
            }
            Motion::Climb { x, mut y, left, down, end, then, mut pull } => {
                let up_pitch = PI / 2.0;
                // Facing the wall: the window is right of a left edge.
                let face_right = left;
                let want_pitch = if down { -up_pitch } else { up_pitch };
                self.pitch.step(want_pitch, 0.15, dt);
                // Yaw: belly to the wall.
                let want_yaw = if down { if face_right { PI } else { 0.0 } } else if face_right { 0.0 } else { PI };
                self.yaw_target = self.yaw.x + wrap(want_yaw - self.yaw.x);
                if pull > 0.0 {
                    // Pulling up over the edge (or hopping off at the bottom).
                    pull += dt / 0.45;
                    // From where her picture was at the end of the climb (see below).
                    let from = v2(x, end + if down { -14.0 } else { 14.0 } * s);
                    let k = ease(pull.min(1.0));
                    self.pos = from.lerp(then, k) - v2(0.0, (PI * k).sin() * 8.0 * s);
                    self.pitch.step(0.0, 0.12, dt);
                    ov.pose = Some(flight_pose(0.3 + k * 0.6, 0.0));
                    if pull >= 1.0 {
                        self.motion = Motion::Ground;
                        self.pos = then;
                        self.surface = w.platform_at(then).map(|i| w.platforms[i].surface);
                        self.pitch = Spring::new(0.0);
                        self.yaw = Spring::new(self.facing(self.dir));
                        self.yaw_target = self.yaw.x;
                        if !self.path.is_empty() {
                            self.path.remove(0);
                        }
                        self.landed = 0.0;
                        self.land_force = 0.3;
                        self.sliding = false;
                        self.tree = None;
                    } else {
                        self.motion = Motion::Climb { x, y, left, down, end, then, pull };
                    }
                } else {
                    let speed = if down && self.sliding { 130.0 } else if self.tree.is_some() { 75.0 } else { 55.0 };
                    let v = speed * s * dt;
                    y = if down { (y + v).min(end) } else { (y - v).max(end) };
                    // Her position stays at a fixed distance from her paws (below them going up,
                    // above them going down): the pixel look is drawn at `pos`. A climb can start
                    // higher than her feet (at a window's bottom edge), so the distance is set
                    // here and not carried along from where she stood.
                    self.pos = v2(self.pos.x, y + if down { -14.0 } else { 14.0 } * s);
                    if (y - end).abs() < 0.5 {
                        pull = 1e-4;
                    }
                    self.speed = speed;
                    self.gait = Gait::Trot;
                    let mut p = Pose::stand();
                    p.neck = v2(8.0, 6.0);
                    p.tail_lift = -0.4;
                    p.tail_curve = 0.05;
                    p.ears = [Ear { turn: 0.0, flat: 0.0, tilt: 0.1 }; 2];
                    ov.pose = Some(p);
                    self.motion = Motion::Climb { x, y, left, down, end, then, pull };
                }
            }
            Motion::Scramble { at, then, mut t, miss } => {
                t += dt;
                self.pitch.step(0.0, 0.15, dt);
                self.yaw_target = self.yaw.x + wrap(self.facing(self.dir) - self.yaw.x);
                ov.settle = Some(0.25);
                let hold = if miss { 1.9 } else { 0.5 };
                let kick = (t * TAU * 3.0).sin();
                let mut p = Pose::rear_up();
                if t < hold {
                    // Hanging by the front paws; a miss slips a little before she lets go.
                    let slip = if miss { smooth01((t - (hold - 0.8)) / 0.8) * 9.0 * s } else { 0.0 };
                    self.pos = at + v2(0.0, smooth01(t / 0.2) * 3.0 * s + slip);
                    p.feet[HL].x += kick * if miss { 5.0 } else { 2.0 };
                    p.feet[HR].x -= kick * if miss { 5.0 } else { 2.0 };
                    p.feet[HL].y += 2.0 + kick.max(0.0) * 2.0;
                    p.feet[HR].y += 2.0 + (-kick).max(0.0) * 2.0;
                    ov.pose = Some(p);
                    self.motion = Motion::Scramble { at, then, t, miss };
                } else if miss {
                    // Let go: fall back down.
                    self.jump = None;
                    self.stop();
                    self.stuck = true;
                    self.big_miss = self.big_miss.saturating_add(1);
                    self.big_cool = 90.0;
                    self.motion = Motion::Air { vel: v2(-self.dir * 20.0 * s, 0.0), to: None, t: 0.0, len: 0.0, startled: true };
                } else {
                    // Pull up: first the body over the edge, then onto the surface.
                    let k = clamp01((t - hold) / 0.9);
                    let up = smooth01(k / 0.7);
                    let over = smooth01((k - 0.45) / 0.55);
                    self.pos = v2(lerp(at.x, then.x, over), lerp(at.y + 3.0 * s, then.y, up) - (PI * k).sin() * 5.0 * s);
                    let mut pose = p.lerp(&Pose::stand(), smooth01((k - 0.3) / 0.7));
                    let work = (1.0 - k) * kick;
                    pose.feet[HL].x += work * 4.0;
                    pose.feet[HR].x -= work * 4.0;
                    ov.pose = Some(pose);
                    if k >= 1.0 {
                        self.motion = Motion::Ground;
                        self.pos = then;
                        self.surface = w.platform_at(then).map(|i| w.platforms[i].surface);
                        if let Some((link, _)) = self.jump.take() {
                            if !self.path.is_empty() && self.path[0] == link {
                                self.path.remove(0);
                            }
                        }
                        self.big_miss = 0;
                        self.landed = 0.0;
                        self.land_force = 0.4;
                    } else {
                        self.motion = Motion::Scramble { at, then, t, miss };
                    }
                }
            }
            Motion::Held { mut swing, mut swing_v, last, mut vel, mut t } => {
                t += dt;
                let d = self.pos - last;
                if dt > 0.0 {
                    vel = vel.lerp(d * (1.0 / dt), 0.35);
                }
                // A pendulum driven by the hand's acceleration.
                let accel_x = d.x / dt.max(1e-3) - vel.x;
                swing_v += (-swing * 18.0 - accel_x * 0.0006 / s.max(0.5)) * dt - swing_v * 2.2 * dt;
                swing += swing_v * dt;
                swing = swing.clamp(-1.0, 1.0);
                self.pitch.step(PI / 2.0 * 0.92 + swing * self.dir, 0.08, dt);
                self.yaw_target = self.yaw.x + wrap(self.facing(self.dir) - self.yaw.x);
                ov.pose = Some(hang_pose(t, swing));
                ov.settle = Some(0.5);
                self.motion = Motion::Held { swing, swing_v, last: self.pos, vel, t };
            }
        }
        self.yaw.step(self.yaw_target, 0.42, dt);
        ov
    }

    fn ground_move(&mut self, dt: f32, w: &World, rng: &mut Rng, ov: &mut Overlay) {
        let s = self.scale.x;
        // Landing: absorb.
        if self.landed < 0.35 {
            let k = (1.0 - self.landed / 0.35) * self.land_force;
            let mut p = Pose::crouch().lerp(&Pose::stand(), 1.0 - k);
            p.feet = Pose::stand().feet;
            ov.pose = Some(p);
            ov.settle = Some(0.3);
        }
        // A jump in progress: crouch, then launch.
        if let Some((link, phase)) = self.jump {
            match phase {
                JumpPhase::Prep { t, len } => {
                    let t = t + dt;
                    let k = smooth01(t / len.min(0.25));
                    let wiggle = if len > 0.6 { (t * TAU * 3.5).sin() * 0.6 * smooth01((t - 0.2) / 0.3) } else { 0.0 };
                    let mut p = Pose::crouch().lerp(&Pose::stand(), 1.0 - k);
                    p.hip.x += wiggle * 0.8;
                    p.hip.y += wiggle * 0.3 - k * 1.0;
                    p.tail_tip += wiggle * 0.4;
                    ov.pose = Some(p);
                    ov.settle = Some(0.35);
                    self.speed = 0.0;
                    if t >= len {
                        self.launch(link, w);
                    } else {
                        self.jump = Some((link, JumpPhase::Prep { t, len }));
                    }
                }
                JumpPhase::Flight { .. } => {}
            }
            return;
        }
        // Next step on the path, or the final walk.
        let target_x = if let Some(l) = self.path.first().copied() {
            // A walk link is only a join between two stretches at the same height: take it at any
            // speed (she does not slow down for it, so waiting for a low speed leaves her stuck).
            if (self.pos.x - l.x0).abs() < 2.0 && (self.speed < 30.0 || l.kind == LinkKind::Walk) {
                match l.kind {
                    LinkKind::Walk => {
                        self.pos.x = l.x1;
                        self.pos.y = w.platforms.get(l.to).map(|p| p.y).unwrap_or(self.pos.y);
                        self.path.remove(0);
                    }
                    LinkKind::Jump => {
                        let dir = if (l.x1 - l.x0).abs() > 4.0 { (l.x1 - l.x0).signum() } else { self.dir };
                        if dir != self.dir {
                            self.turn(dir, rng.chance(0.75));
                        }
                        let dy = (w.platforms.get(l.from).map(|p| p.y).unwrap_or(0.0) - w.platforms.get(l.to).map(|p| p.y).unwrap_or(0.0)) / s;
                        let len = 0.2 + (dy.max(0.0) / 120.0) * 0.6 + rng.range(0.0, 0.35);
                        self.jump = Some((l, JumpPhase::Prep { t: 0.0, len }));
                    }
                    LinkKind::BigJump => {
                        // Tired of trying: she lets it be for a while.
                        if self.big_cool > 0.0 {
                            self.stop();
                            self.stuck = true;
                            return;
                        }
                        let dir = if (l.x1 - l.x0).abs() > 4.0 { (l.x1 - l.x0).signum() } else { self.dir };
                        if dir != self.dir {
                            self.turn(dir, rng.chance(0.75));
                        }
                        self.will_miss = rng.chance(if self.big_miss == 0 { 0.14 } else { 0.05 });
                        self.jump = Some((l, JumpPhase::Prep { t: 0.0, len: rng.range(1.2, 1.8) }));
                    }
                    LinkKind::TreeUp { left } | LinkKind::TreeDown { left } => {
                        let down = matches!(l.kind, LinkKind::TreeDown { .. });
                        let edge_x = l.x0 + if left { 6.0 * s } else { -6.0 * s };
                        let to_y = w.platforms.get(l.to).map(|p| p.y).unwrap_or(self.pos.y);
                        let branch = w.platforms.get(if down { l.from } else { l.to }).map(|p| p.surface);
                        if let Some(Surface::Tree(id)) = branch {
                            self.tree = Some(id);
                        }
                        if down {
                            let start = self.pos.y + 14.0 * s;
                            self.motion = Motion::Climb { x: edge_x, y: start, left, down, end: (to_y - 12.0 * s).max(start), then: v2(l.x1, to_y), pull: 0.0 };
                        } else {
                            self.motion = Motion::Climb { x: edge_x, y: self.pos.y - 14.0 * s, left, down, end: to_y + 16.0 * s, then: v2(l.x1, to_y), pull: 0.0 };
                        }
                        self.speed = 0.0;
                    }
                    LinkKind::Climb { left } | LinkKind::ClimbDown { left } => {
                        let down = matches!(l.kind, LinkKind::ClimbDown { .. });
                        let edge_x = l.x0 + if left { 6.0 * s } else { -6.0 * s };
                        let to_y = w.platforms.get(l.to).map(|p| p.y).unwrap_or(self.pos.y);
                        let win_bottom = w.platforms.get(if down { l.from } else { l.to }).and_then(|p| match p.surface {
                            Surface::Window(id) => w.desk.windows.iter().find(|x| x.id == id).map(|x| x.rect.b),
                            _ => None,
                        });
                        if down {
                            let end = win_bottom.unwrap_or(to_y).min(to_y) - 12.0 * s;
                            let start = self.pos.y + 14.0 * s;
                            self.motion = Motion::Climb { x: edge_x, y: start, left, down, end: end.max(start), then: v2(l.x1, to_y), pull: 0.0 };
                        } else {
                            let start = (self.pos.y - 14.0 * s).min(win_bottom.unwrap_or(self.pos.y));
                            self.motion = Motion::Climb { x: edge_x, y: start, left, down, end: to_y + 16.0 * s, then: v2(l.x1, to_y), pull: 0.0 };
                        }
                        self.speed = 0.0;
                    }
                }
                return;
            }
            Some(l.x0)
        } else if let Some(g) = self.goal {
            Some(g.at.x)
        } else {
            self.walk_to
        };
        let Some(tx) = target_x else {
            self.speed = approach(self.speed, 0.0, 300.0 * dt);
            return;
        };
        let dx = tx - self.pos.x;
        let dist = dx.abs() / s;
        if dist < 0.6 && self.path.is_empty() {
            self.pos.x = tx;
            self.speed = approach(self.speed, 0.0, 400.0 * dt);
            if self.goal.take().is_some() || self.walk_to.take().is_some() {
                self.arrived = true;
            }
            return;
        }
        let dir = dx.signum();
        if dir != self.dir && dist > 1.5 {
            if self.speed > 25.0 {
                // Brake before turning round.
                self.speed = approach(self.speed, 0.0, 500.0 * dt);
                self.advance(dt, w);
                return;
            }
            self.turn(dir, rng.chance(0.75));
        }
        // Slow while still turning.
        let align = ((self.yaw.x - self.yaw_target).cos()).max(0.0).powi(4);
        let top = if self.pace > 0.0 { self.pace } else { gait_speed(self.gait) };
        let brake = if self.gait == Gait::Run { 700.0 } else { 250.0 };
        let stop_speed = if self.path.first().is_some_and(|l| l.kind == LinkKind::Walk) { top } else { (2.0 * brake * dist).sqrt() };
        let want = top.min(stop_speed) * align;
        let accel = if self.gait == Gait::Run { 900.0 } else { 260.0 };
        self.speed = approach(self.speed, want, accel * dt);
        let step = self.speed * s * dt;
        if step >= dx.abs() {
            self.pos.x = tx;
        } else {
            self.advance(dt, w);
        }
    }

    /// Waiting for another animal that is in the way: after her patience runs out she stops
    /// and turns away (so that two cats meeting on a narrow title bar never freeze).
    fn wait_for_others(&mut self, dt: f32, rng: &mut Rng) {
        if !self.held_now {
            self.held_back = 0.0;
            return;
        }
        self.held_back += dt;
        let patience = self.others.iter().filter(|o| (o.pos.x - self.pos.x) * self.dir > 0.0).map(|o| o.patience).fold(f32::MAX, f32::min);
        if self.held_back >= patience.min(8.0) {
            self.held_back = 0.0;
            self.gave_way = true;
            self.stop();
            let away = -self.dir;
            self.turn(away, rng.chance(0.75));
        }
    }

    /// Would a step from `from` to the current x walk into another animal?
    fn walks_into_other(&self, from: f32) -> bool {
        self.others.iter().any(|o| {
            let ahead = (o.pos.x - from) * self.dir > 0.0;
            let (before, after) = ((o.pos.x - from).abs(), (o.pos.x - self.pos.x).abs());
            ahead && after < self.apart && after < before
        })
    }

    fn advance(&mut self, dt: f32, w: &World) {
        let s = self.scale.x;
        let from = self.pos.x;
        self.pos.x += self.dir * self.speed * s * dt;
        if !self.others.is_empty() && self.walks_into_other(from) {
            self.pos.x = from;
            self.speed = 0.0;
            self.held_now = true;
            return;
        }
        // Keep on the surface (walking off an end into nothing is not allowed).
        if let Some(i) = w.platform_below(v2(self.pos.x, self.pos.y - 2.0), 6.0) {
            let p = &w.platforms[i];
            if (p.y - self.pos.y).abs() <= 6.0 {
                self.pos.y = p.y;
                self.surface = Some(p.surface);
                return;
            }
        }
        // Step back onto the last surface.
        self.pos.x -= self.dir * self.speed * s * dt;
        self.speed = 0.0;
    }

    fn launch(&mut self, link: Link, w: &World) {
        let s = self.scale.x;
        let from = self.pos;
        let to = v2(link.x1, w.platforms.get(link.to).map(|p| p.y).unwrap_or(from.y));
        // A big jump aims for the edge: paws up there at the top of the arc.
        let (to, (vel, len)) = if link.kind == LinkKind::BigJump {
            let hang = v2(to.x, to.y + 38.0 * s);
            (hang, big_arc(from, hang, s))
        } else {
            (to, ballistic(from, to, s))
        };
        self.motion = Motion::Air { vel, to: Some(to), t: 0.0, len, startled: false };
        self.jump = Some((link, JumpPhase::Flight { t: 0.0, len }));
        self.speed = 0.0;
        self.surface = None;
    }

    /// Jump straight at a point (pouncing); lands on the surface below it.
    pub fn pounce(&mut self, w: &World, at: V2) -> bool {
        if !self.on_ground() {
            return false;
        }
        let Some(i) = w.platform_below(v2(at.x, at.y - 2.0), 4.0) else { return false };
        let to = v2(w.platforms[i].clamp(at.x), w.platforms[i].y);
        let s = self.scale.x;
        let (mut vel, len) = ballistic(self.pos, to, s);
        if at.y < to.y - 5.0 {
            // Reach up through the target point: a higher arc.
            let h = (self.pos.y.min(to.y) - at.y).max(0.0) + 6.0 * s;
            let vy = -(2.0 * G * s * h).sqrt();
            let t_up = -vy / (G * s);
            let t_down = (2.0 * (to.y - (self.pos.y.min(to.y) - h)).max(1.0) / (G * s)).sqrt();
            let total = t_up + t_down;
            vel = v2((to.x - self.pos.x) / total, vy);
            self.motion = Motion::Air { vel, to: Some(to), t: 0.0, len: total, startled: false };
        } else {
            self.motion = Motion::Air { vel, to: Some(to), t: 0.0, len, startled: false };
        }
        if (to.x - self.pos.x).abs() > 2.0 {
            self.dir = (to.x - self.pos.x).signum();
        }
        self.stop();
        self.surface = None;
        true
    }
}

/// Where she is held: the scruff, behind the head.
pub const SCRUFF: V3 = v3(15.0, 27.0, 0.0);

/// Launch velocity and flight time from `a` to `b` (screen px, y down) with a natural arc.
pub fn ballistic(a: V2, b: V2, s: f32) -> (V2, f32) {
    let g = G * s;
    let dx = (b.x - a.x).abs();
    let apex = a.y.min(b.y) - (8.0 * s + dx * 0.22);
    let up = (a.y - apex).max(1.0);
    let down = (b.y - apex).max(1.0);
    let vy = -(2.0 * g * up).sqrt();
    let t = (2.0 * up / g).sqrt() + (2.0 * down / g).sqrt();
    (v2((b.x - a.x) / t, vy), t)
}

/// Launch velocity and flight time for a big jump: the top of the arc is just above `b`, so she
/// arrives with almost no speed, paws on the edge.
pub fn big_arc(a: V2, b: V2, s: f32) -> (V2, f32) {
    let g = G * s;
    let apex = b.y - 3.0 * s;
    let up = (a.y - apex).max(1.0);
    let down = (b.y - apex).max(1.0);
    let t = (2.0 * up / g).sqrt() + (2.0 * down / g).sqrt();
    (v2((b.x - a.x) / t, -(2.0 * g * up).sqrt()), t)
}

fn find_platform(w: &World, g: Goal) -> Option<usize> {
    let mut best: Option<(f32, usize)> = None;
    for (i, p) in w.platforms.iter().enumerate() {
        if p.surface != g.surface {
            continue;
        }
        let d = (p.y - g.at.y).abs() + if g.at.x < p.x0 { p.x0 - g.at.x } else if g.at.x > p.x1 { g.at.x - p.x1 } else { 0.0 };
        if best.is_none_or(|b| d < b.0) {
            best = Some((d, i));
        }
    }
    best.map(|b| b.1)
}

/// Body in flight: stretched out after take-off, front paws reaching for the landing.
pub fn flight_pose(k: f32, vy: f32) -> Pose {
    let mut p = Pose::stand();
    let reach = smooth01((k - 0.45) / 0.4);
    let ext = 1.0 - reach;
    p.hip = v2(-14.5, 18.5);
    p.shoulder = v2(14.0, 20.0);
    p.arch = -0.5 * ext + 1.0 * reach;
    p.feet = [
        v3(24.0 - reach * 6.0, 10.0 - reach * 8.0, -2.6),
        v3(25.0 - reach * 6.0, 11.0 - reach * 8.0, 2.6),
        v3(-27.0 + reach * 12.0, 9.0 - reach * 4.0, -3.4),
        v3(-26.0 + reach * 12.0, 8.0 - reach * 4.0, 3.4),
    ];
    p.foot_angle = [0.9 - reach * 0.6, 0.9 - reach * 0.6, 1.4 - reach * 0.6, 1.4 - reach * 0.6];
    p.paw_curl = [0.2, 0.2, -0.3, -0.3];
    p.tail_lift = 0.25 + (vy * 0.0005).clamp(-0.3, 0.3);
    p.tail_curve = -0.04;
    p.neck = v2(9.5, 7.0);
    p.head_pitch = -0.2 * reach;
    p.ears = [Ear { turn: 0.2, flat: 0.1, tilt: 0.0 }; 2];
    p.pupil = 0.7;
    p
}

/// Falling unexpectedly: legs spread for balance, righting herself.
pub fn fall_pose(t: f32) -> Pose {
    let mut p = flight_pose(0.75, 0.0);
    let flail = (t * TAU * 3.0).sin() * (1.0 - smooth01(t / 0.6));
    p.feet[0].y += flail * 3.0;
    p.feet[2].y -= flail * 3.0;
    p.tail_lift = 0.6 + flail * 0.3;
    p.tail_puff = 0.5;
    p.puff = 0.4;
    p.ears = [Ear { turn: 1.0, flat: 0.6, tilt: -0.1 }; 2];
    p.pupil = 0.95;
    p
}

/// Dangling from the scruff: legs hanging, tail down, a squirm now and then.
pub fn hang_pose(t: f32, swing: f32) -> Pose {
    let mut p = Pose::stand();
    let squirm = if t > 3.5 { ((t * 1.1).sin().max(0.0)).powi(3) } else { 0.0 };
    let kick = (t * TAU * 2.2).sin() * squirm;
    p.hip = v2(-13.0, 16.0);
    p.shoulder = v2(12.0, 18.5);
    p.arch = -0.6;
    p.neck = v2(7.5, 9.0);
    p.head_pitch = -0.9 - swing * 0.2;
    // Paws hang "down" = backwards in the cat frame (the body is vertical).
    p.feet = [v3(3.0 + kick * 4.0, 9.5, -2.8), v3(2.0 - kick * 4.0, 10.5, 2.8), v3(-29.0 - kick * 3.0, 11.0, -3.2), v3(-28.0 + kick * 3.0, 12.0, 3.2)];
    p.foot_angle = [1.5, 1.5, 1.4, 1.4];
    p.paw_curl = [0.7, 0.7, 0.4, 0.4];
    p.tail_lift = 0.1;
    p.tail_curve = 0.0;
    p.ears = [Ear { turn: 0.9, flat: 0.35, tilt: -0.1 }; 2];
    p.eyes = [0.9, 0.9];
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::*;

    fn world() -> World {
        let desk = Desk {
            monitors: vec![Monitor { rect: Rect::new(0.0, 0.0, 1920.0, 1080.0), work: Rect::new(0.0, 0.0, 1920.0, 1040.0), scale: 2.4 }],
            windows: vec![Window { id: 7, rect: Rect::new(600.0, 800.0, 1300.0, 1040.0), foreground: false, caption: 31.0, still: 100.0 }],
        };
        World::build(&desk, 32.0)
    }

    fn run(b: &mut Body, w: &World, secs: f32) {
        let mut rng = Rng::new(1);
        for _ in 0..(secs * 60.0) as usize {
            b.update(1.0 / 60.0, w, &mut rng);
        }
    }

    #[test]
    fn walks_jumps_up_and_arrives() {
        let w = world();
        let g = Graph::build(&w, Default::default());
        let mut b = Body::new(v2(200.0, 1040.0), 2.4);
        assert!(b.go(&w, &g, Goal { surface: Surface::Window(7), at: v2(900.0, 800.0) }, Gait::Walk));
        run(&mut b, &w, 30.0);
        assert!(b.arrived, "{:?} {:?}", b.pos, b.motion);
        assert!((b.pos - v2(900.0, 800.0)).len() < 2.0, "{:?}", b.pos);
        assert_eq!(b.surface, Some(Surface::Window(7)));
    }

    #[test]
    fn falls_when_the_window_closes_and_rides_when_it_moves() {
        let w = world();
        let mut b = Body::new(v2(900.0, 800.0), 2.4);
        b.surface = Some(Surface::Window(7));
        // Moved by 100 px right and 50 up.
        let mut d = w.desk.clone();
        d.windows[0].rect = Rect::new(700.0, 750.0, 1400.0, 990.0);
        let w2 = World::build(&d, 32.0);
        b.rehome(&w, &w2);
        assert_eq!(b.pos, v2(1000.0, 750.0));
        // Closed.
        let mut d3 = d.clone();
        d3.windows.clear();
        let w3 = World::build(&d3, 32.0);
        b.rehome(&w2, &w3);
        assert!(b.fell);
        run(&mut b, &w3, 3.0);
        assert!(b.on_ground());
        assert_eq!(b.pos.y, 1040.0);
    }

    #[test]
    fn thrown_cats_land_on_the_floor() {
        let w = world();
        let mut b = Body::new(v2(300.0, 1040.0), 2.4);
        b.grab(v2(300.0, 400.0));
        run(&mut b, &w, 0.5);
        b.hold_at(v2(340.0, 380.0));
        run(&mut b, &w, 0.1);
        b.release();
        run(&mut b, &w, 4.0);
        assert!(b.on_ground(), "{:?}", b.motion);
        assert!(w.platform_at(b.pos).is_some());
    }

    /// Run a body with a given seed; `each` sees it every frame.
    fn run_seed(b: &mut Body, w: &World, secs: f32, seed: u64, mut each: impl FnMut(&mut Body)) {
        let mut rng = Rng::new(seed);
        for _ in 0..(secs * 60.0) as usize {
            b.update(1.0 / 60.0, w, &mut rng);
            each(b);
        }
    }

    fn floating() -> World {
        let desk = Desk {
            monitors: vec![Monitor { rect: Rect::new(0.0, 0.0, 1920.0, 1080.0), work: Rect::new(0.0, 0.0, 1920.0, 1040.0), scale: 2.4 }],
            windows: vec![Window { id: 3, rect: Rect::new(700.0, 512.0, 1300.0, 700.0), foreground: false, caption: 31.0, still: 600.0 }],
        };
        World::build(&desk, 32.0)
    }

    #[test]
    fn the_big_jump_pulls_her_up_or_she_misses_and_drops_back() {
        let w = floating();
        let g = Graph::build(&w, Reach::default());
        let (mut made, mut missed) = (0, 0);
        for seed in 1..60u64 {
            let mut b = Body::new(v2(900.0, 1040.0), 2.4);
            b.surface = Some(Surface::Floor);
            assert!(b.go(&w, &g, Goal { surface: Surface::Window(3), at: v2(1000.0, 512.0) }, Gait::Walk));
            let mut hung = false;
            run_seed(&mut b, &w, 40.0, seed, |b| hung |= matches!(b.motion, Motion::Scramble { .. }));
            assert!(hung, "she always reaches for the edge");
            if b.arrived {
                made += 1;
                assert_eq!(b.surface, Some(Surface::Window(3)));
                assert!((b.pos - v2(1000.0, 512.0)).len() < 3.0, "{:?}", b.pos);
            } else {
                missed += 1;
                assert!(b.stuck && b.on_ground() && b.big_cool > 0.0, "{:?} {:?}", b.motion, b.pos);
                assert_eq!(b.pos.y, 1040.0, "back on the floor");
                assert!(b.pos.y.is_finite());
            }
        }
        assert!(made > 30 && missed > 0, "{made} made it, {missed} missed");
    }

    #[test]
    fn she_tires_after_a_miss_and_tries_again_later() {
        let w = floating();
        let g = Graph::build(&w, Reach::default());
        let mut b = Body::new(v2(900.0, 1040.0), 2.4);
        b.surface = Some(Surface::Floor);
        b.big_cool = 90.0;
        assert!(b.go(&w, &g, Goal { surface: Surface::Window(3), at: v2(1000.0, 512.0) }, Gait::Walk));
        run_seed(&mut b, &w, 20.0, 1, |_| {});
        assert!(b.stuck && !b.arrived, "no jump while tired");
        assert_eq!(b.pos.y, 1040.0);
        b.big_cool = 0.0;
        assert!(b.go(&w, &g, Goal { surface: Surface::Window(3), at: v2(1000.0, 512.0) }, Gait::Walk));
        b.will_miss = false;
        run_seed(&mut b, &w, 40.0, 5, |_| {});
        assert!(b.arrived || b.big_cool > 0.0);
    }

    #[test]
    fn the_window_closing_during_the_big_jump_drops_her_gracefully() {
        let w = floating();
        let g = Graph::build(&w, Reach::default());
        for (when, label) in [(1.0f32, "crouching"), (1.9, "in flight or hanging")] {
            let mut b = Body::new(v2(900.0, 1040.0), 2.4);
            b.surface = Some(Surface::Floor);
            assert!(b.go(&w, &g, Goal { surface: Surface::Window(3), at: v2(1000.0, 512.0) }, Gait::Walk));
            // Walk to the jump, then wait for `when` seconds after the crouch begins.
            let mut rng = Rng::new(3);
            let mut since = None;
            for _ in 0..(30.0 * 60.0) as usize {
                b.update(1.0 / 60.0, &w, &mut rng);
                if since.is_none() && b.jump.is_some() {
                    since = Some(0.0f32);
                }
                if let Some(t) = since.as_mut() {
                    *t += 1.0 / 60.0;
                    if *t >= when {
                        break;
                    }
                }
            }
            let mut d = w.desk.clone();
            d.windows.clear();
            let gone = World::build(&d, 32.0);
            b.rehome(&w, &gone);
            run_seed(&mut b, &gone, 6.0, 4, |b| assert!(b.pos.x.is_finite() && b.pos.y.is_finite() && b.pos.y <= 1041.0, "{label}: {:?} {:?}", b.pos, b.motion));
            assert!(b.on_ground(), "{label}: {:?}", b.motion);
            assert_eq!(b.pos.y, 1040.0, "{label}: landed on the floor");
            assert!(!b.busy_moving(), "{label}");
        }
    }

    fn with_tree() -> (World, crate::tree::Tree) {
        let mut w = World::build(&crate::tree::tests::high_desk(), 32.0);
        let t = crate::tree::tests::planted(&w, 1.0);
        w.set_trees(&[t.clone()]);
        (w, t)
    }

    #[test]
    fn she_climbs_the_trunk_sits_on_the_branch_and_jumps_to_the_window() {
        let (w, t) = with_tree();
        let g = Graph::build(&w, Reach::default());
        let mut b = Body::new(v2(t.x - 150.0, 1040.0), 2.4);
        b.surface = Some(Surface::Floor);
        let goal = Goal { surface: Surface::Window(5), at: v2(1200.0, 150.0) };
        assert!(b.go(&w, &g, goal, Gait::Walk));
        let (mut climbed, mut on_branch) = (false, false);
        run_seed(&mut b, &w, 90.0, 1, |b| {
            climbed |= matches!(b.motion, Motion::Climb { .. });
            on_branch |= b.surface == Some(Surface::Tree(t.id));
        });
        assert!(climbed && on_branch && b.arrived, "{:?} {:?}", b.pos, b.motion);
        assert_eq!(b.surface, Some(Surface::Window(5)));
        // And down again by the trunk.
        assert!(b.go(&w, &g, Goal { surface: Surface::Floor, at: v2(300.0, 1040.0) }, Gait::Walk));
        let mut down = false;
        run_seed(&mut b, &w, 90.0, 2, |b| down |= matches!(b.motion, Motion::Climb { down: true, .. }));
        assert!(down && b.arrived);
    }

    #[test]
    fn the_window_moving_or_closing_during_the_climb_makes_her_let_go() {
        for close in [false, true] {
            let (w, t) = with_tree();
            let g = Graph::build(&w, Reach::default());
            let mut b = Body::new(v2(t.x - 150.0, 1040.0), 2.4);
            b.surface = Some(Surface::Floor);
            assert!(b.go(&w, &g, Goal { surface: Surface::Window(5), at: v2(1200.0, 150.0) }, Gait::Walk));
            let mut rng = Rng::new(1);
            for _ in 0..(60 * 60) {
                b.update(1.0 / 60.0, &w, &mut rng);
                if matches!(b.motion, Motion::Climb { y, .. } if y < 700.0) {
                    break;
                }
            }
            assert!(matches!(b.motion, Motion::Climb { .. }), "{:?}", b.motion);
            let mut d = w.desk.clone();
            if close {
                d.windows.clear();
            } else {
                d.windows[0].rect.l += 50.0;
                d.windows[0].rect.r += 50.0;
            }
            let mut after = World::build(&d, 32.0);
            after.set_trees(&[t.clone()]);
            b.rehome(&w, &after);
            assert!(b.fell, "she lets go");
            run_seed(&mut b, &after, 8.0, 2, |_| {});
            assert!(b.on_ground() && b.pos.y == 1040.0 && !b.busy_moving(), "{:?} {:?}", b.motion, b.pos);
        }
    }
}
