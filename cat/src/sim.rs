//! The whole cat: give it the desktop, the person's input and the time; get back pictures,
//! sounds and how often she wants to be drawn.

use crate::anim::{Animator, Drive, EarMode};
use crate::body::{Body, Motion};
use crate::brain::{Act, Brain, Ctx, Kind, Nap, Out, Part, Senses, Startle, User};
use crate::interact::{self, Happened, HopOff, Ride, Swat, Wonder};
use crate::pointer::Nudge;
use crate::sleep::{Dream, Rouse};
use crate::coat::COATS;
use crate::house::HouseMemory;
use crate::math::*;
use crate::model::{self, camera_dir, project, unproject, view_rot, Placement};
use crate::mood::{Character, Mood, Needs, Personality, Sensitivity, Stage};
use crate::nav::{Graph, Reach};
use crate::play::{Eat, Held, InBox, Petted, Play};
use crate::raster::{Image, Raster};
use crate::rig::{Anatomy, Pose, Skeleton};
use crate::rng::Rng;
use crate::scene::{Habits, SceneMap, Shelter};
use crate::social::{AnimalId, Bonds, Gesture, Peer, NOTICE_RANGE};
use crate::toys::{Toy, ToyKind};
use crate::ui::{ids_near, UiWindow};
use crate::voice::{synth, Call, Purr};
use crate::world::{Desk, Icon, Rect, Surface, World};

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Size factor (1 = normal).
    pub size: f32,
    pub coat: usize,
    /// Her individual seed: personality, markings, proportions.
    pub seed: u64,
    /// The personality chosen for her. Changing it takes effect at the next update.
    pub character: Character,
    pub sensitivity: Sensitivity,
    /// Sounds outside play (off by default: she stays in the background).
    pub sounds: bool,
    /// Sounds while playing.
    pub play_sounds: bool,
    /// 0 low, 1 medium, 2 high.
    pub quality: u8,
    /// Pixel art from the Pet Cats Pack (true) or the drawn, furred cat.
    pub pixel: bool,
    /// Trees may grow beside windows that are too high to reach (#34). Off here; the host
    /// switches it on from `katze.ini` (`baeume`) for the main cat only.
    pub trees: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { size: 1.0, coat: 0, seed: 1, character: Character::Calm, sensitivity: Sensitivity::Normal, sounds: false, play_sounds: true, quality: 1, pixel: true, trees: false }
    }
}

/// Seconds a freshly brought out toy stays even when the person types or clicks.
const PLAY_GRACE: f64 = 3.0;

/// What the person does, sampled every frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct Input {
    /// Unix seconds.
    pub now: f64,
    /// Local hour of the day (0..24) and local day number.
    pub hour: f32,
    pub day: i64,
    pub cursor: V2,
    /// Left mouse button held (anywhere).
    pub button: bool,
    /// Seconds since the last keyboard or mouse input.
    pub idle: f32,
    /// Seconds since the last key press.
    pub keys: f32,
    /// A full-screen program (game, video) is in front.
    pub fullscreen: bool,
    /// Locked, screen off, or a remote session.
    pub away: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    /// The pointer pressed / released on the cat.
    Press(V2),
    Release(V2),
    /// The pointer pressed / released on a toy (the ball).
    ToyPress(u32),
    ToyRelease(u32),
    Play(ToyKind),
    StopPlay,
    Treat,
    Call,
    /// Send her to sleep out of sight (hotkey), or bring her back.
    Hide,
    Show,
}

/// What became of an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    Ok,
    /// No more treats today.
    NoTreats,
    /// She ignores it (offended).
    Ignored,
}

/// The pointer going round her.
#[derive(Default)]
struct Circling {
    /// Radians gone round so far.
    angle: f32,
    last: Option<f32>,
    idle: f32,
}

pub struct Cat {
    pub settings: Settings,
    an: Anatomy,
    world: World,
    graph: Graph,
    grove: crate::tree::Grove,
    pub body: Body,
    anim: Animator,
    brain: Brain,
    rng: Rng,
    pub mood: Mood,
    pub house_memory: HouseMemory,
    pub needs: Needs,
    pub me: Personality,
    /// The character `me` was made from.
    character: Character,
    pub toys: Vec<Toy>,
    next_toy: u32,
    play_toy: Option<u32>,
    /// When the toy was brought out.
    play_since: f64,
    // Perception state.
    last_cursor: V2,
    cursor_speed: f32,
    cursor_still: f32,
    last_click: f64,
    button_was: bool,
    stroke: f32,
    over: Option<Part>,
    press: Option<(V2, f64)>,
    dragging: bool,
    grabbed_toy: Option<u32>,
    news: Option<(u64, V2, f32)>,
    avoid_cd: f32,
    // Presence.
    pub hidden: bool,
    fade: f32,
    paused: bool,
    // Sound.
    purr: Purr,
    purr_level: f32,
    calls: Vec<(Vec<f32>, usize)>,
    last_call: f64,
    // Drawing.
    raster: Raster,
    img: Image,
    /// The pixel look: the pack's strips for her coat (loaded for that coat), what to show.
    sprites: Option<(usize, crate::sprites::Sprites)>,
    animator: crate::sprites::Animator,
    pick: Option<crate::sprites::Pick>,
    /// The light on the pixel cat, as in the cat house.
    light: crate::sprites::Light,
    /// The cat house wallpaper is running: she is as dark at night as its cats.
    pub room_light: bool,
    img_at: (i32, i32),
    pl: Placement,
    sk: Skeleton,
    pose: Pose,
    lively: f32,
    inviting: bool,
    time: f64,
    asleep: bool,
    social_command: Option<(crate::encounter::SocialAction, V2)>,
    // Living with others (see `social`). Alone: id 0, no peers, nothing changes.
    /// Who she is within a group.
    pub id: AnimalId,
    peers: Vec<Peer>,
    bonds: Bonds,
    gesture: Gesture,
    /// Deep asleep: what her sleep looks like this frame.
    dream: Option<Dream>,
    // The things on the screen (see `interact`).
    /// Desktop icons as the host last read them.
    icons: Vec<Icon>,
    /// The icons that have a ledge to stand on just now.
    perches: Vec<u32>,
    /// Elements inside program windows as the host last read them, which of them were seen in two
    /// reads in a row, where the user clicked or types, and the ids she keeps away from.
    ui: Vec<UiWindow>,
    ui_stable: Vec<u64>,
    ui_touch: Option<(V2, f64)>,
    ui_touched: Vec<u64>,
    ui_block: Vec<u64>,
    /// When the desktop was last looked at.
    desk_at: f64,
    /// How fast the window under her was just moved (cm/s), and for how long that counts.
    drag: (f32, f32),
    moved: bool,
    /// A window was closed or maximised a moment ago.
    happened: Option<(Happened, f32)>,
    /// When she was last clicked on: again and again is annoying.
    pokes: Vec<f64>,
    circling: Circling,
    /// How this frame is drawn differently: moved, turned, a paw out; clicks passing through.
    shift: V2,
    turn: Option<i8>,
    paw: Option<(f32, f32)>,
    droop: f32,
    /// What the tail does this frame (for the pixel look).
    tail: crate::anim::TailMode,
    untouchable: bool,
    /// Her paw met the pointer this frame.
    nudge: Option<Nudge>,
    // Visiting (see `guest`).
    /// A visiting hedgehog or bird, as the host last told her.
    sighting: Option<crate::critter::Sighting>,
    /// Walking in or out through the edge of the screen.
    staged: bool,
    left: bool,
    poked: bool,
    // The scene of a cat-themed wallpaper (see `scene`), if one is shown.
    scene: Option<SceneMap>,
    habits: Habits,
    shelter: Option<Shelter>,
}

impl Cat {
    /// A new cat on `desk`, with remembered feelings from `memory` (the saved text).
    pub fn new(settings: Settings, desk: &Desk, memory: Option<&str>, now: f64) -> Cat {
        let mut rng = Rng::new(settings.seed ^ (now as u64).wrapping_mul(0x9E37));
        let character = settings.character;
        let seed = settings.seed;
        let me = character.personality(settings.seed);
        let (mut mood, needs) = match memory {
            Some(t) => Mood::load(t),
            None => (Mood::default(), Needs::default()),
        };
        let bonds = memory.map(Bonds::load).unwrap_or_default();
        let habits = memory.map(Habits::load).unwrap_or_default();
        mood.arrive(now);
        let world = World::build(desk, headroom(&settings));
        let graph = Graph::build(&world, Reach::for_cat(me.bold));
        // Start on the floor of the first monitor, towards the right.
        let start = world
            .desk
            .monitors
            .first()
            .map(|m| v2(m.rect.l + m.rect.w() * rng.range(0.55, 0.85), m.work.b))
            .unwrap_or(v2(400.0, 400.0));
        let scale = world.scale_at(start);
        let mut body = Body::new(start, scale);
        body.reach = Reach::for_cat(me.bold);
        body.surface = world.platform_at(start).map(|i| world.platforms[i].surface);
        let an = anatomy(settings.seed);
        let pose = Pose::sit();
        let anim = Animator::new(pose, settings.seed as u32);
        let mut brain = Brain::new(&mut rng);
        brain.arrived_at(now, &me);
        let pl = body.placement(&world);
        let sk = Skeleton::build(&pose, &an);
        Cat {
            social_command: None,
            icons: Vec::new(),
            perches: Vec::new(),
            ui: Vec::new(),
            ui_stable: Vec::new(),
            ui_touch: None,
            ui_touched: Vec::new(),
            ui_block: Vec::new(),
            desk_at: now,
            drag: (0.0, 0.0),
            moved: false,
            happened: None,
            pokes: Vec::new(),
            circling: Circling::default(),
            shift: v2(0.0, 0.0),
            turn: None,
            paw: None,
            droop: 0.0,
            tail: crate::anim::TailMode::Posture,
            untouchable: false,
            nudge: None,
            sighting: None,
            staged: false,
            left: false,
            poked: false,
            purr: Purr::new(settings.seed as u32),
            settings,
            an,
            world,
            graph,
            grove: crate::tree::Grove::new(seed),
            body,
            anim,
            brain,
            rng,
            mood,
            house_memory: memory.map_or_else(HouseMemory::default, HouseMemory::load),
            needs,
            me,
            character,
            toys: Vec::new(),
            next_toy: 1,
            play_toy: None,
            play_since: 0.0,
            last_cursor: v2(0.0, 0.0),
            cursor_speed: 0.0,
            cursor_still: 0.0,
            last_click: 0.0,
            button_was: false,
            stroke: 0.0,
            over: None,
            press: None,
            dragging: false,
            grabbed_toy: None,
            news: None,
            avoid_cd: 0.0,
            hidden: false,
            fade: 0.0,
            paused: false,
            purr_level: 0.0,
            calls: Vec::new(),
            last_call: 0.0,
            raster: Raster::default(),
            img: Image::default(),
            sprites: None,
            animator: Default::default(),
            pick: None,
            light: Default::default(),
            room_light: false,
            img_at: (0, 0),
            pl,
            sk,
            pose,
            lively: 0.0,
            inviting: false,
            time: now,
            asleep: false,
            id: 0,
            peers: Vec::new(),
            bonds,
            gesture: Gesture::None,
            dream: None,
            scene: None,
            habits,
            shelter: None,
        }
    }

    /// The saved memory (feelings, needs, stats).
    pub fn memory(&self) -> String {
        let mut m = self.mood.clone();
        m.last_seen = self.time;
        let mut memory = m.save(&self.needs);
        memory.push_str(&self.house_memory.save());
        memory.push_str(&self.bonds.save());
        memory.push_str(&self.habits.save());
        memory
    }

    /// Ask her to do something now (she may do it a moment later, when she is not busy with a
    /// fright or a game). For demos, tests and whatever wants to nudge her.
    pub fn suggest(&mut self, kind: Kind) {
        self.brain.want = Some(kind);
    }

    /// The scene she lives in now (a map of a cat-themed wallpaper), or none. Its ledges join
    /// the windows and the taskbar as surfaces; a map that appears makes her happy; one that
    /// goes away takes its surfaces with it.
    pub fn set_scene(&mut self, scene: Option<SceneMap>) {
        let scene = scene.filter(|s| !s.is_empty());
        if scene == self.scene {
            return;
        }
        let appeared = self.scene.is_none() && scene.is_some();
        let new = self.build_world(&self.world.desk, scene.as_ref());
        self.body.rehome(&self.world, &new);
        self.graph = Graph::build(&new, self.body.reach);
        self.world = new;
        self.scene = scene;
        if self.scene.is_none() {
            self.shelter = None;
        }
        if appeared {
            self.brain.want = Some(Kind::Happy);
        }
    }

    pub fn scene(&self) -> Option<&SceneMap> {
        self.scene.as_ref()
    }

    /// Her habits in the scene (which house she likes).
    pub fn habits(&self) -> &Habits {
        &self.habits
    }

    /// Inside a cat house of the scene (or on her way in or out): which one and how far in.
    /// While she is in, the host draws only what shows in the door
    /// ([`SceneMap::hide_inside`]).
    pub fn shelter(&self) -> Option<Shelter> {
        self.shelter
    }

    /// Make her walk in through the left (`side` −1) or right edge of the desktop, as a guest.
    pub fn walk_in(&mut self, side: f32) {
        let Some((edge, floor, scale)) = crate::critter::floor_edge(&self.world, side) else { return };
        self.body.stop();
        self.body.pos = v2(edge - side * crate::guest::JUST_IN * scale, floor);
        self.body.surface = self.world.platform_at(self.body.pos).map(|i| self.world.platforms[i].surface);
        self.body.motion = Motion::Ground;
        self.body.turn(-side, false);
        self.fade = 1.0;
        self.paused = false;
        self.staged = true;
        self.shift = v2(side * crate::guest::FULLY_OUT * scale, 0.0);
        self.pl = self.body.placement(&self.world);
        self.brain.set(Box::new(crate::guest::Arrive::new(side)), self.time);
    }

    /// Make her walk to the nearer edge of the desktop and out of it.
    pub fn walk_out(&mut self) {
        self.staged = true;
        self.brain.set(Box::new(crate::guest::Depart::new()), self.time);
    }

    /// She is walking in or out through the edge.
    pub fn making_an_entrance(&self) -> bool {
        self.staged
    }

    /// She has walked out of the screen.
    pub fn has_left(&self) -> bool {
        self.left
    }

    /// A visiting hedgehog or bird the host sees (or none).
    pub fn set_sighting(&mut self, sighting: Option<crate::critter::Sighting>) {
        self.sighting = sighting;
    }

    /// Her paw (or a pounce) just reached the visiting animal; it is up to the host to tell it.
    pub fn take_poke(&mut self) -> bool {
        std::mem::take(&mut self.poked)
    }

    /// What she remembers about the other animals.
    pub fn bonds(&self) -> &Bonds {
        &self.bonds
    }

    /// Forget someone who will not be back.
    pub fn forget(&mut self, id: AnimalId) {
        self.bonds.forget(id);
    }

    /// What the others look like to her this frame (set before every `update`; leave empty
    /// when she lives alone).
    pub fn set_peers(&mut self, peers: Vec<Peer>) {
        self.peers = peers;
    }

    /// The animals that live in the scene, as she sees them.
    fn residents(&self) -> Vec<Peer> {
        self.scene.as_ref().map(|s| s.residents.iter().map(|r| r.peer()).collect()).unwrap_or_default()
    }

    /// The others as she sees them (what [`Cat::set_peers`] last gave her).
    pub fn peers(&self) -> &[Peer] {
        &self.peers
    }

    /// What the others see of her.
    pub fn peer(&self) -> Peer {
        Peer {
            id: self.id,
            pos: self.body.pos,
            dir: self.body.dir,
            scale: self.body.scale.x,
            kind: self.brain.act.kind(),
            stage: self.stage(),
            asleep: self.asleep,
            playing: self.playing(),
            moving: self.body.busy_moving(),
            gesture: self.gesture,
        }
    }

    /// Is she there to be seen (not hidden, not gone for a full-screen program)?
    pub fn visible(&self) -> bool {
        !self.hidden && self.fade > 0.3 && self.shelter.is_none_or(|s| s.depth < 0.8)
    }

    pub fn world(&self) -> &World {
        &self.world
    }

    pub fn activity(&self) -> Kind {
        self.brain.act.kind()
    }

    pub fn stage(&self) -> Stage {
        self.mood.stage(self.settings.sensitivity)
    }

    pub fn playing(&self) -> bool {
        self.play_toy.is_some()
    }

    pub fn is_asleep(&self) -> bool {
        self.asleep
    }

    /// The desktop changed (windows moved, opened, closed; monitors).
    pub fn set_desk(&mut self, desk: &Desk) {
        let since_look = (self.time - self.desk_at) as f32;
        self.desk_at = self.time;
        if *desk == self.world.desk {
            return;
        }
        self.notice_windows(desk, since_look);
        let new = self.build_world(desk, self.scene.as_ref());
        // A window pushed onto her while she sleeps, or the one under her dragged about: that
        // wakes her.
        let s = self.body.scale.x;
        let middle = self.body.pos - v2(0.0, 10.0 * s);
        let disturbed = desk.windows.iter().any(|w| match self.world.desk.windows.iter().find(|o| o.id == w.id) {
            Some(o) if o.rect == w.rect => false,
            Some(_) if self.body.surface == Some(Surface::Window(w.id)) => true,
            _ => middle.x > w.rect.l && middle.x < w.rect.r && middle.y > w.rect.t && middle.y < w.rect.b,
        });
        if disturbed {
            self.brain.act.rouse(Rouse::Touched, &mut None);
        }
        // A window that is new, or moved a lot: something to look at.
        for w in &desk.windows {
            match self.world.desk.windows.iter().find(|o| o.id == w.id) {
                None => self.news = Some((w.id, v2(w.rect.center().x, w.rect.t), 12.0)),
                Some(o) if (o.rect.center() - w.rect.center()).len() > 200.0 => self.news = Some((w.id, v2(w.rect.center().x, w.rect.t), 8.0)),
                _ => {}
            }
        }
        self.body.rehome(&self.world, &new);
        self.graph = Graph::build(&new, self.body.reach);
        self.world = new;
    }

    /// Was the window under her moved, or one closed or maximised?
    fn notice_windows(&mut self, desk: &Desk, since_look: f32) {
        let old = &self.world.desk;
        let s = self.body.scale.x;
        if let Some((id, _)) = self.window_under() {
            let before = old.windows.iter().find(|w| w.id == id);
            let after = desk.windows.iter().find(|w| w.id == id);
            if let (Some(a), Some(b)) = (before, after) {
                let by = v2(b.rect.l - a.rect.l, b.rect.t - a.rect.t).len() / s;
                if by > 2.0 {
                    self.drag = (by / since_look.clamp(0.1, 1.0), 1.2);
                    self.moved = true;
                }
            }
        }
        let big = |d: &Desk, r: &Rect| d.monitors.iter().any(|m| m.work.contains(r.center()) && r.w() > m.work.w() * 0.98 && r.h() > m.work.h() * 0.95);
        let near = |p: V2| (p - self.body.pos).len() / s < 600.0;
        for w in &desk.windows {
            let was = old.windows.iter().find(|o| o.id == w.id);
            if big(desk, &w.rect) && was.is_some_and(|o| !big(old, &o.rect)) && near(w.rect.center()) {
                self.happened = Some((Happened::Maximised(w.rect.center()), 4.0));
            }
        }
        for w in &old.windows {
            let gone = !desk.windows.iter().any(|n| n.id == w.id);
            // The one under her is another matter: she falls.
            if gone && self.body.surface != Some(Surface::Window(w.id)) && near(w.rect.center()) {
                self.happened = Some((Happened::Closed(w.rect.center()), 4.0));
            }
        }
    }

    /// The world she walks in: the desktop, a scene's surfaces, the icons and their ledges.
    fn build_world(&self, desk: &Desk, scene: Option<&SceneMap>) -> World {
        let mut w = World::build_with(desk, headroom(&self.settings), scene);
        w.set_icons(&self.icons);
        w.set_ui(&self.ui, &self.ui_stable, &self.ui_block);
        for &p in &self.perches {
            w.add_perch(p);
        }
        w.set_trees(&self.grove.all());
        w
    }

    fn rebuild_world(&mut self) {
        let new = self.build_world(&self.world.desk, self.scene.as_ref());
        self.body.rehome(&self.world, &new);
        self.graph = Graph::build(&new, self.body.reach);
        self.world = new;
    }

    /// Where the desktop icons are. She only looks at them.
    pub fn set_icons(&mut self, icons: &[Icon]) {
        if self.icons != icons {
            self.icons = icons.to_vec();
            self.rebuild_world();
        }
    }

    /// The elements inside program windows, as the host read them (geometry and role only). The
    /// ones that were in the read before too become ledges; an empty list takes them all away.
    pub fn set_ui(&mut self, ui: &[UiWindow]) {
        let ids = |l: &[UiWindow]| l.iter().flat_map(|u| u.elements.iter().map(|e| u.id_of(e))).collect::<Vec<u64>>();
        let before = ids(&self.ui);
        let stable: Vec<u64> = ids(ui).into_iter().filter(|i| before.contains(i)).collect();
        if self.ui != ui || self.ui_stable != stable {
            self.ui = ui.to_vec();
            self.ui_stable = stable;
            self.ui_touch = self.ui_touch.filter(|_| !self.ui.is_empty());
            self.rebuild_world();
        }
    }

    /// The window under her feet, and whether she stands on an element of it.
    fn window_under(&self) -> Option<(u64, bool)> {
        match self.body.surface? {
            Surface::Window(id) => Some((id, false)),
            Surface::Ui(_) => {
                let p = &self.world.platforms[self.body.platform(&self.world)?];
                self.world.desk.windows.get(p.z).map(|w| (w.id, true))
            }
            _ => None,
        }
    }

    /// Keep away from the element the user clicked or types in: the ones near the last click (or,
    /// without one, the pointer) while typing are no ledges, and if she is on one she moves off.
    fn touch_ui(&mut self, input: &Input, typing: bool, clicked: bool) {
        if self.ui.is_empty() {
            return;
        }
        if clicked {
            self.ui_touch = Some((input.cursor, input.now + 10.0));
        } else if typing {
            let at = self.ui_touch.map_or(input.cursor, |t| t.0);
            self.ui_touch = Some((at, input.now + 20.0));
        }
        if self.ui_touch.is_some_and(|t| t.1 < input.now) {
            self.ui_touch = None;
        }
        let pad = 14.0 * self.body.scale.x;
        let touched = self.ui_touch.map_or_else(Vec::new, |(p, _)| ids_near(&self.world.desk, &self.ui, p, pad));
        let here = match self.body.surface {
            Some(Surface::Ui(id)) => Some(id),
            _ => None,
        };
        // The one she stands on stays until she has left it.
        let block: Vec<u64> = touched.iter().copied().filter(|i| Some(*i) != here).collect();
        self.ui_touched = touched;
        if block != self.ui_block {
            self.ui_block = block;
            self.rebuild_world();
        }
    }

    /// Her paw just met the pointer and she would like to push it. Whether it moves is up to
    /// the host (see [`crate::pointer`]).
    pub fn take_nudge(&mut self) -> Option<Nudge> {
        self.nudge.take()
    }

    pub fn event(&mut self, e: Event, input: &Input) -> Reply {
        match e {
            Event::Press(p) => {
                self.press = Some((p, input.now));
                Reply::Ok
            }
            Event::Release(_) => {
                let was_drag = self.dragging;
                self.dragging = false;
                if was_drag {
                    self.body.release();
                    return Reply::Ok;
                }
                if self.press.take().is_some() {
                    return self.clicked(input);
                }
                Reply::Ok
            }
            Event::ToyPress(id) => {
                if let Some(t) = self.toys.iter_mut().find(|t| t.id == id) {
                    t.grab();
                    self.grabbed_toy = Some(id);
                }
                Reply::Ok
            }
            Event::ToyRelease(id) => {
                let s = self.body.scale.x;
                if let Some(t) = self.toys.iter_mut().find(|t| t.id == id) {
                    t.throw(s);
                }
                self.grabbed_toy = None;
                Reply::Ok
            }
            Event::Play(kind) => self.start_play(kind, input),
            Event::StopPlay => {
                self.end_play();
                Reply::Ok
            }
            Event::Treat => {
                if !self.mood.treat(input.day) {
                    return Reply::NoTreats;
                }
                let s = self.body.scale.x;
                // Dropped from the pointer, or next to her if the pointer is far off.
                let mut at = input.cursor;
                if self.world.platform_below(at, 1e6).is_none() || (at - self.body.pos).len() > 900.0 * s / 2.4 {
                    at = self.body.pos + v2(self.body.dir * 40.0 * s, -60.0 * s);
                }
                let id = self.spawn(ToyKind::Treat, at);
                self.end_play();
                self.wake_for(Box::new(Eat::new(id)), input.now);
                Reply::Ok
            }
            Event::Call => {
                if self.hidden {
                    self.hidden = false;
                    self.mood.welcome = true;
                    return Reply::Ok;
                }
                if self.stage() >= Stage::Offended && self.mood.cold_shoulder > 0 {
                    self.mood.cold_shoulder -= 1;
                    return Reply::Ignored;
                }
                // Come over (the brain plans the way).
                self.mood.welcome = true;
                self.brain.want = Some(Kind::Greet);
                Reply::Ok
            }
            Event::Hide => {
                self.end_play();
                self.hidden = true;
                Reply::Ok
            }
            Event::Show => {
                self.hidden = false;
                Reply::Ok
            }
        }
    }

    fn clicked(&mut self, input: &Input) -> Reply {
        if self.poked_too_often(input) {
            return Reply::Ok;
        }
        if self.playing() {
            return Reply::Ok;
        }
        if self.inviting {
            self.mood.invite_accepted();
        }
        // Deep asleep: a click wakes her, slowly, and nothing more.
        if self.brain.act.rouse(Rouse::Touched, &mut None) {
            return Reply::Ok;
        }
        if self.asleep && self.needs.energy < 0.3 {
            // Too sleepy: an ear flick, a look, back to sleep.
            self.anim.slow_blink();
            return Reply::Ok;
        }
        let fav = self.mood.favourite();
        let kind = if self.rng.chance(0.55) { [ToyKind::Feather, ToyKind::Laser, ToyKind::Ball][fav] } else { ToyKind::Feather };
        self.start_play(kind, input)
    }

    /// Three clicks on her within a few seconds: she swipes at the pointer. A deep sleeper
    /// is only woken, the usual gentle way.
    fn poked_too_often(&mut self, input: &Input) -> bool {
        if self.brain.act.kind() == Kind::Sleep {
            self.pokes.clear();
            return false;
        }
        self.pokes.retain(|t| input.now - t < 6.0);
        self.pokes.push(input.now);
        if self.pokes.len() < 3 {
            return false;
        }
        self.pokes.clear();
        self.mood.annoyed(7.0, self.settings.sensitivity);
        self.end_play();
        self.inviting = false;
        let a = Box::new(Swat::new(&mut self.rng, true, None));
        self.set_act(a, input.now);
        true
    }

    /// The pointer going round and round a napping cat: after two rounds she has had enough,
    /// swipes at it and goes back to sleep. A deep sleeper never notices.
    fn watch_circling(&mut self, dt: f32, input: &Input) {
        let kind = self.brain.act.kind();
        let napping = matches!(kind, Kind::Nap | Kind::NapTogether) && self.asleep;
        let c = &mut self.circling;
        // Once it has begun it counts on, even when it wakes her.
        if !(napping || c.angle != 0.0 && matches!(kind, Kind::Nap | Kind::NapTogether | Kind::Petted)) {
            *c = Circling::default();
            return;
        }
        let s = self.body.scale.x;
        let rel = input.cursor - (self.body.pos - v2(0.0, 12.0 * s));
        let r = rel.len() / s;
        if r > 3.0 && r < 90.0 && self.cursor_speed > 25.0 && !input.button {
            let a = rel.y.atan2(rel.x);
            if let Some(last) = c.last {
                c.angle += wrap(a - last);
            }
            c.last = Some(a);
            c.idle = 0.0;
        } else {
            c.last = None;
            c.idle += dt;
            if c.idle > 1.5 {
                c.angle = 0.0;
            }
        }
        if c.angle.abs() > 2.0 * TAU && self.brain.since(Kind::Swat, input.now) > 120.0 && self.body.on_ground() {
            *c = Circling::default();
            self.mood.annoyed(3.0, self.settings.sensitivity);
            let nap = Box::new(Nap::new(&mut self.rng, &self.needs, &self.me, &self.mood));
            let a = Box::new(Swat::new(&mut self.rng, true, Some(nap)));
            self.set_act(a, input.now);
            self.stroke = 0.0;
        }
    }

    /// Her window is dragged about, or one was closed or maximised: she reacts, if awake and
    /// not busy with something else.
    fn react_to_windows(&mut self, dt: f32, input: &Input) {
        let kind = self.brain.act.kind();
        let moved = std::mem::take(&mut self.moved);
        let free = self.body.on_ground()
            && !self.dragging
            && !self.playing()
            && !self.asleep
            && !matches!(kind, Kind::Sleep | Kind::Nap | Kind::NapTogether | Kind::Petted | Kind::Held | Kind::Startle | Kind::Eat | Kind::InBox | Kind::Swat);
        if moved && free && !matches!(kind, Kind::Ride | Kind::HopOff) {
            if let Some((id, on_ui)) = self.window_under() {
                if self.drag.0 <= interact::TOO_FAST && !on_ui {
                    let a = Box::new(Ride::new(id));
                    self.set_act(a, input.now);
                } else if self.brain.since(Kind::HopOff, input.now) > 30.0 {
                    let a = Box::new(HopOff::new(id));
                    self.set_act(a, input.now);
                }
            }
        }
        self.drag.1 -= dt;
        if self.drag.1 <= 0.0 {
            self.drag = (0.0, 0.0);
        }
        if let Some((what, left)) = self.happened {
            // Not every window that closes is news.
            let often = 360.0 / self.me.activity.max(0.3);
            let free = free && self.brain.act.calm() && !self.body.busy_moving() && input.keys >= 2.0;
            if free && self.brain.since(Kind::Wonder, input.now) > often {
                self.happened = None;
                let a = Box::new(Wonder::new(&mut self.rng, what));
                self.set_act(a, input.now);
            } else if left <= dt {
                self.happened = None;
            } else {
                self.happened = Some((what, left - dt));
            }
        }
    }

    fn start_play(&mut self, kind: ToyKind, input: &Input) -> Reply {
        if kind == ToyKind::Treat {
            return self.event(Event::Treat, input);
        }
        self.end_play();
        self.hidden = false;
        let s = self.body.scale.x;
        if kind == ToyKind::Cardbox {
            // One box at a time; it stays where it is put, and she goes to it.
            for t in self.toys.iter_mut().filter(|t| t.kind == ToyKind::Cardbox) {
                t.alive = false;
            }
            let at = if (input.cursor - self.body.pos).len() < 500.0 * s / 2.4 { input.cursor } else { self.body.pos + v2(self.body.dir * 70.0 * s, -80.0 * s) };
            let id = self.spawn(kind, at);
            self.inviting = false;
            self.wake_for(Box::new(InBox::new(id)), input.now);
            return Reply::Ok;
        }
        let at = match kind {
            ToyKind::Ball | ToyKind::Mouse => {
                // Drops near her (from the pointer if it is close).
                if (input.cursor - self.body.pos).len() < 500.0 * s / 2.4 {
                    input.cursor
                } else {
                    self.body.pos + v2(self.body.dir * 50.0 * s, -80.0 * s)
                }
            }
            _ => input.cursor,
        };
        let id = self.spawn(kind, at);
        self.play_toy = Some(id);
        self.play_since = input.now;
        if self.inviting {
            self.inviting = false;
        }
        self.wake_for(Box::new(Play::new(id, kind)), input.now);
        Reply::Ok
    }

    /// A toy that was just brought out stays, whatever the input says: the click or key that
    /// chose it must not take it away again.
    fn just_started(&self, now: f64) -> bool {
        now - self.play_since < PLAY_GRACE
    }

    fn end_play(&mut self) {
        if let Some(id) = self.play_toy.take() {
            for t in self.toys.iter_mut() {
                if t.id == id {
                    t.alive = false;
                }
            }
        }
    }

    fn spawn(&mut self, kind: ToyKind, at: V2) -> u32 {
        let id = self.next_toy;
        self.next_toy += 1;
        self.toys.push(Toy::new(id, kind, at));
        id
    }

    fn set_act(&mut self, a: Box<dyn Act>, now: f64) {
        self.brain.set(a, now);
    }

    /// Start `a`, waking her first (quickly) if she is deep asleep.
    fn wake_for(&mut self, a: Box<dyn Act>, now: f64) {
        let mut next = Some(a);
        if !self.brain.act.rouse(Rouse::Toy, &mut next) {
            if let Some(a) = next {
                self.set_act(a, now);
            }
        }
    }

    /// Advance the simulation by `dt` seconds.
    pub fn update(&mut self, dt: f32, input: &Input) {
        let dt = dt.clamp(0.0, 0.25);
        self.time = input.now;
        self.nudge = None;
        self.apply_character();
        // Not visible: nothing to draw, she just sleeps (and time is counted as sleep).
        let invisible = input.fullscreen || input.away || self.hidden;
        self.fade = approach(self.fade, if invisible { 0.0 } else { 1.0 }, dt * 2.5);
        if invisible && self.fade <= 0.0 {
            self.paused = true;
            self.gesture = Gesture::None;
            self.dream = None;
            self.needs.tick(dt, &self.me, true, 0.0, input.hour);
            self.purr_level = 0.0;
            if self.playing() {
                self.end_play();
            }
            return;
        }
        if self.paused {
            self.paused = false;
            self.anim.snap(&self.anim.pose.clone());
        }
        let s = self.body.scale.x;

        // ---- perception ----------------------------------------------------------------------
        let moved = (input.cursor - self.last_cursor).len();
        let inst = moved / dt.max(1e-3) / s;
        self.cursor_speed += (inst - self.cursor_speed) * (1.0 - (-dt * 8.0).exp());
        self.cursor_still = if moved > 0.5 { 0.0 } else { self.cursor_still + dt };
        self.last_cursor = input.cursor;
        if input.button && !self.button_was && self.press.is_none() && self.grabbed_toy.is_none() {
            self.last_click = input.now;
            // A click somewhere else ends play (unless it's on the toy).
            if self.playing() && !self.just_started(input.now) && !self.hit(input.cursor) {
                self.end_play();
            }
        }
        self.button_was = input.button;
        let typing = input.keys < 2.0;
        let clicked = self.last_click == input.now;
        self.touch_ui(input, typing, clicked);
        if typing && self.playing() && !self.just_started(input.now) {
            self.end_play();
        }
        let user = if input.idle > 300.0 {
            User::Away
        } else if typing || input.now - self.last_click < 2.5 {
            User::Working
        } else {
            User::Pause
        };
        self.over = if self.hit(input.cursor) { Some(self.part_at(input.cursor)) } else { None };
        let gentle = self.over.is_some() && self.cursor_speed > 3.0 && self.cursor_speed < 450.0 && !input.button && !self.playing();
        self.stroke = if gentle { (self.stroke + dt * 2.2).min(1.0) } else { (self.stroke - dt * 1.2).max(0.0) };
        // Press and drag: pick her up.
        if let Some((p, _)) = self.press {
            if input.button && (input.cursor - p).len() > 8.0 && !self.dragging {
                self.dragging = true;
                self.end_play();
                self.body.grab(input.cursor);
                self.set_act(Box::new(Held::new()), input.now);
            }
            if !input.button && !self.dragging {
                self.press = None;
            }
        }
        if self.dragging {
            self.body.hold_at(input.cursor);
        }
        if let Some(n) = self.news.as_mut() {
            n.2 -= dt;
            if n.2 <= 0.0 {
                self.news = None;
            }
        }
        if user != User::Away {
            self.mood.present(dt, self.settings.sensitivity);
        }
        self.decay_bias(dt);
        self.grow_trees(dt);

        // ---- interruptions ---------------------------------------------------------------------
        let kind = self.brain.act.kind();
        if self.body.fell {
            self.body.fell = false;
            let a = Box::new(Startle::new(&mut self.rng));
            self.set_act(a, input.now);
        }
        self.watch_circling(dt, input);
        self.react_to_windows(dt, input);
        let kind_now = self.brain.act.kind();
        // Stroked while deep asleep: she opens her eyes first, then enjoys it.
        let stirring = self.brain.act.ignores_stroke();
        if self.stroke > 0.35 && !stirring && !matches!(kind_now, Kind::Petted | Kind::Held | Kind::Play | Kind::Eat | Kind::InBox | Kind::Startle) && self.body.on_ground() {
            if self.inviting {
                self.mood.invite_accepted();
                self.inviting = false;
            }
            let asleep = self.asleep;
            let mut ctx_rng = Rng::new(self.rng.u32() as u64);
            let _ = &mut ctx_rng;
            let p = {
                let mut out = Out::default();
                let senses = self.senses(input, user);
                let mut last_call = self.last_call;
                let mut c = Ctx {
                    dt,
                    w: &self.world,
                    g: &self.graph,
                    body: &mut self.body,
                    anim: &mut self.anim,
                    d: Drive::new(Pose::sit()),
                    rng: &mut self.rng,
                    mood: &mut self.mood,
                    needs: &mut self.needs,
                    me: &self.me,
                    s: &senses,
                    toys: &mut self.toys,
                    out: &mut out,
                    sens: self.settings.sensitivity,
                    chatty: self.settings.sounds,
                    play_sounds: self.settings.play_sounds,
                    size: self.settings.size,
                    last_call: &mut last_call,
                    bonds: &mut self.bonds,
                    scene: self.scene.as_ref(),
                    habits: &mut self.habits,
                };
                Petted::new(&mut c, asleep)
            };
            self.set_act(Box::new(p), input.now);
        }
        // Out of the way while someone types close by (a click elsewhere just before coming to
        // her is no reason to run off: that is someone who wants to play).
        self.avoid_cd -= dt;
        if typing && self.avoid_cd <= 0.0 && self.brain.act.calm() && self.body.on_ground() && !self.body.busy_moving() && !self.asleep {
            let near = (input.cursor - self.body.pos).len() / s < 35.0;
            let on_busy = self.body.platform(&self.world).is_some_and(|i| self.world.platforms[i].busy);
            let on_touched = matches!(self.body.surface, Some(Surface::Ui(id)) if self.ui_touched.contains(&id));
            if near || on_busy || on_touched {
                self.avoid_cd = 20.0;
                self.set_act(Box::new(crate::brain::Avoid::new()), input.now);
            }
        }
        let _ = kind;

        // Others in sight become familiar over the days.
        for p in self.peers.iter().chain(self.residents().iter()) {
            if !p.asleep && (p.pos - self.body.pos).len() / s < NOTICE_RANGE {
                self.bonds.see(p.id, dt, self.me.curious);
            }
        }

        // ---- think and move ---------------------------------------------------------------------
        let senses = self.senses(input, user);
        let mut out = Out::default();
        let mut last_call = self.last_call;
        let ov;
        // She says each frame whether she sits in the box.
        for t in self.toys.iter_mut() {
            t.occupied = false;
        }
        {
            let mut c = Ctx {
                dt,
                w: &self.world,
                g: &self.graph,
                body: &mut self.body,
                anim: &mut self.anim,
                d: Drive::new(Pose::sit()),
                rng: &mut self.rng,
                mood: &mut self.mood,
                needs: &mut self.needs,
                me: &self.me,
                s: &senses,
                toys: &mut self.toys,
                out: &mut out,
                sens: self.settings.sensitivity,
                chatty: self.settings.sounds,
                play_sounds: self.settings.play_sounds,
                size: self.settings.size,
                last_call: &mut last_call,
                    bonds: &mut self.bonds,
                    scene: self.scene.as_ref(),
                    habits: &mut self.habits,
            };
            self.brain.update(&mut c);
            let mut d = c.d;
            // She does not walk through the others (nobody else around: nothing changes).
            self.body.others.clear();
            if !self.peers.is_empty() {
                let (id, level) = (self.id, 8.0 * self.body.scale.x);
                let at = self.body.pos.y;
                self.body.apart = 30.0 * self.body.scale.x;
                self.body.others.extend(
                    self.peers.iter().filter(|p| (p.pos.y - at).abs() < level).map(|p| crate::body::Other { pos: p.pos, patience: if id > p.id { 1.5 } else { 5.0 } }),
                );
            }
            ov = self.body.update(dt, &self.world, &mut self.rng);
            if let Some(p) = ov.pose {
                d.pose = p;
                d.speed = if matches!(self.body.motion, Motion::Climb { .. }) { self.body.speed } else { 0.0 };
                d.gait = self.body.gait;
            }
            if let Some(st) = ov.settle {
                d.settle = st;
            }
            if ov.startled {
                d.ears = EarMode::Flat;
                d.arousal = 1.0;
            }
            if self.body.held() {
                d.speed = 0.0;
            }
            self.asleep = self.brain.act.asleep();
            self.tail = d.tail;
            self.pose = self.anim.update(dt, &d);
        }
        self.last_call = last_call;
        self.gesture = out.gesture;
        self.shelter = out.shelter;
        self.shift = out.shift;
        self.turn = out.turn;
        self.paw = out.paw;
        self.droop = out.droop;
        self.untouchable = out.untouchable;
        self.nudge = out.nudge;
        self.staged = out.staged;
        self.left |= out.gone;
        self.poked |= out.poke;
        self.keep_perches(out.perch);
        if out.play_over {
            self.end_play();
        }
        self.inviting = out.inviting;
        self.lively = out.lively.max(if self.body.busy_moving() { 0.6 } else { 0.0 });
        self.purr_level = out.purr;
        self.dream = out.dream;
        for call in out.calls {
            // A snore does not open the mouth.
            if call != Call::Snore {
                self.animator.meow();
            }
            let samples = synth(call, &mut self.rng, self.settings.size);
            self.calls.push((samples, 0));
        }
        let active = if self.playing() || self.body.gait == crate::anim::Gait::Run && self.body.busy_moving() { 1.0 } else { 0.0 };
        self.needs.tick(dt, &self.me, self.asleep, active, input.hour);

        // ---- toys ------------------------------------------------------------------------------
        let mouth = self.mouth();
        let cat_at = self.body.pos;
        for t in self.toys.iter_mut() {
            if t.in_mouth {
                t.pos = mouth;
            }
            t.cat = if self.fade > 0.5 && !self.hidden { Some(cat_at) } else { None };
            t.update(dt, &self.world, input.cursor, s);
        }
        // Treats and balls nobody plays with fade away eventually.
        self.toys.retain(|t| {
            let forgotten = match t.kind {
                ToyKind::Ball | ToyKind::Mouse => t.idle > 120.0,
                ToyKind::Cardbox => t.idle > 900.0 && !t.occupied,
                _ => false,
            };
            t.alive && !(forgotten && !t.grabbed)
        });
        if let Some(id) = self.play_toy {
            if !self.toys.iter().any(|t| t.id == id) {
                self.play_toy = None;
            }
        }

        // ---- the picture's geometry ------------------------------------------------------------
        self.pl = self.body.placement(&self.world);
        self.sk = Skeleton::build(&self.pose, &self.an);
        if self.settings.pixel {
            self.choose_sprite(dt, input.hour);
        }
    }

    /// Ledges at icons exist while she wants one, stands on it or is still on the way.
    fn keep_perches(&mut self, wanted: Option<u32>) {
        let mut keep: Vec<u32> = wanted.into_iter().collect();
        if !self.body.on_ground() || self.body.busy_moving() {
            keep.extend(self.perches.iter().copied());
        }
        if let Some(Surface::Icon(id)) = self.body.surface {
            keep.push(id);
        }
        keep.sort_unstable();
        keep.dedup();
        if keep != self.perches {
            self.perches = keep;
            self.rebuild_world();
        }
    }

    /// Sprite pixels per screen pixel... the other way round: how much a pack pixel is
    /// enlarged. The pack draws a cat about 22 pixels long for her ~50 cm.
    fn sprite_zoom(&self) -> usize {
        crate::sprites::sprite_zoom(self.pl.scale)
    }

    fn choose_sprite(&mut self, dt: f32, hour: f32) {
        use crate::body::Motion;
        use crate::sprites::{posture, Light, Show, Sprites};
        if self.sprites.as_ref().is_none_or(|(c, _)| *c != self.settings.coat) {
            match Sprites::for_coat(self.settings.coat) {
                Ok(sp) => self.sprites = Some((self.settings.coat, sp)),
                Err(_) => {
                    self.settings.pixel = false;
                    return;
                }
            }
        }
        let zoom = self.sprite_zoom() as f32;
        let show = Show {
            posture: posture(&self.pose),
            kind: self.brain.act.kind(),
            asleep: self.asleep,
            deep: self.dream.is_some(),
            speed: self.body.speed.abs() * self.pl.scale / zoom,
            gait: self.body.gait,
            air: matches!(self.body.motion, Motion::Air { .. }),
            climb: match self.body.motion {
                Motion::Climb { down, .. } => Some(!down),
                // Hanging by the paws at an edge: the clinging picture.
                Motion::Scramble { .. } => Some(true),
                _ => None,
            },
            held: self.body.held(),
            // The picture is mirrored when she faces left, so its swing is too.
            swing: self.body.swing() * self.body.dir.signum(),
            // Her face, with an ear flicking now and then.
            expr: crate::pixels::Expr { flick: self.anim.ear_flick(), ..crate::sprites::expr_of(&self.pose) },
            // The head sinks while she nods off, jerks down in a sneeze, or is lowered to look
            // at something below her (a lower pitch is further down).
            nod: match self.brain.act.kind() {
                Kind::Doze => self.pose.eyes[0] < 0.28,
                Kind::Sneeze => self.pose.mouth > 0.5,
                _ => self.pose.head_pitch < -0.4 && self.pose.mouth < 0.2,
            },
            tilt: if self.pose.head_roll > 0.3 { 1 } else if self.pose.head_roll < -0.3 { -1 } else { 0 },
            tail: self.tail,
        };
        // No shadow when there is nothing under her feet.
        let hanging = self.shift.y > 6.0 * self.pl.scale || self.turn.is_some();
        self.light = Light::at(hour, !show.air && show.climb.is_none() && !show.held && !hanging);
        if !self.room_light {
            self.light.ambient = 1.0;
        }
        let Some((_, sp)) = self.sprites.as_ref() else { return };
        let mut pick = self.animator.update(dt, &show, sp);
        if let Some(turn) = self.turn {
            pick.turn = turn;
        }
        self.pick = Some(pick);
    }

    fn senses(&self, input: &Input, user: User) -> Senses {
        let s = self.body.scale.x;
        let r = view_rot(&self.pl);
        let cursor_cat = unproject(&self.pl, &r, input.cursor, 25.0);
        Senses {
            id: self.id,
            peers: self.peers.iter().cloned().chain(self.residents()).collect(),
            now: input.now,
            hour: input.hour,
            day: input.day,
            cursor: input.cursor,
            cursor_cat,
            cursor_dist: (input.cursor - (self.body.pos - v2(0.0, 15.0 * s))).len() / s,
            cursor_speed: self.cursor_speed,
            cursor_still: self.cursor_still,
            user,
            typing: input.keys < 2.0,
            idle: input.idle,
            over: self.over,
            stroke: self.stroke,
            camera: camera_dir(&r),
            head: self.sk.head,
            news: self.news.map(|n| (n.0, n.1)),
            button: input.button,
            drag: self.drag.0,
            sighting: self.sighting,
        }
    }

    /// Mouth position on the screen (for carrying the ball).
    fn mouth(&self) -> V2 {
        let r = view_rot(&self.pl);
        let p = self.sk.head + self.sk.head_rot.apply(v3(4.2, -2.4, 0.0) * self.sk.head_scale);
        project(&self.pl, &r, p).0
    }

    /// Which part of her is at screen point `p`.
    fn part_at(&self, p: V2) -> Part {
        let r = view_rot(&self.pl);
        let pj = |q: V3| project(&self.pl, &r, q).0;
        let s = self.pl.scale;
        let mut best = (f32::MAX, Part::Back);
        let mut consider = |d: f32, part: Part| {
            if d < best.0 {
                best = (d, part);
            }
        };
        consider((pj(self.sk.head) - p).len() / (5.0 * s), Part::Head);
        for t in self.sk.tail.iter().skip(2) {
            consider((pj(*t) - p).len() / (2.5 * s), Part::Tail);
        }
        for leg in self.sk.legs.iter() {
            for j in leg.iter().skip(1) {
                consider((pj(*j) - p).len() / (2.6 * s), Part::Legs);
            }
        }
        let up = {
            let a = pj(self.sk.body[2].0);
            let b = pj(self.sk.body[2].0 + self.sk.up * 5.0);
            (b - a).norm()
        };
        for (i, (c, rad)) in self.sk.body.iter().enumerate() {
            let cp = pj(*c);
            let d = (cp - p).len() / (rad * s);
            let dorsal = (p - cp).dot(up) > -rad * s * 0.15;
            let part = if !dorsal { Part::Belly } else if i == 0 { Part::Rump } else { Part::Back };
            consider(d * 0.9, part);
        }
        best.1
    }

    /// Is the pointer on her (not on the shadow)?
    pub fn hit(&self, p: V2) -> bool {
        if self.fade < 0.5 || self.img.w == 0 {
            return false;
        }
        let x = p.x as i32 - self.img_at.0;
        let y = p.y as i32 - self.img_at.1;
        if x < 0 || y < 0 || x >= self.img.w as i32 || y >= self.img.h as i32 {
            return false;
        }
        self.img.alpha(x as usize, y as usize) > 150
    }

    /// Should clicks on her body go to her (instead of through to the window below)?
    pub fn clickable(&self, input: &Input) -> bool {
        // While typing, she never catches a click; resting the pointer on her makes her
        // clickable for petting, picking up and starting play.
        let working = input.keys < 2.0 && !self.dragging && self.press.is_none();
        (self.dragging || self.press.is_some() || self.inviting || self.playing() || (self.cursor_still > 0.25 || self.stroke > 0.1)) && !working && !self.untouchable
    }

    /// Draw her. Returns the image and its top-left screen position, or `None` when hidden.
    pub fn render(&mut self) -> Option<(&Image, (i32, i32))> {
        self.render_cat()?;
        // Sitting in the box: everything below its rim is hidden behind the box.
        let s = self.body.scale.x;
        if let Some(rim) = self.toys.iter().find(|t| t.kind == ToyKind::Cardbox && t.occupied).map(|t| t.pos.y - (crate::toys::BOX_HALF_H - 0.5) * s) {
            let first = (rim.round() as i32 - self.img_at.1).clamp(0, self.img.h as i32) as usize;
            let w4 = self.img.w * 4;
            let start = (first * w4).min(self.img.px.len());
            for px in self.img.px[start..].iter_mut() {
                *px = 0;
            }
        }
        Some((&self.img, self.img_at))
    }

    /// The "z"s above a deep sleeper, whose head is at `head_x` in the picture.
    fn add_zzz(&mut self, head_x: i32) {
        if let Some(d) = self.dream {
            // They drift from the head back over her.
            let towards = if self.body.dir < 0.0 { 1 } else { -1 };
            let zoom = self.sprite_zoom();
            let rows = crate::sprites::zzz(&mut self.img.px, self.img.w, zoom, head_x, towards, d.t);
            self.img.h += rows;
            self.img_at.1 -= rows as i32;
        }
    }

    fn render_cat(&mut self) -> Option<()> {
        if self.fade <= 0.0 {
            return None;
        }
        if self.settings.pixel {
            if let (Some((_, sp)), Some(pick)) = (self.sprites.as_ref(), self.pick) {
                let zoom = self.sprite_zoom();
                let left = self.body.dir < 0.0;
                let dreaming = self.dream.map(|d| crate::sprites::dreaming(sp.frame(pick.clip, pick.frame), &d));
                // A paw comes out only while she sits and once it is clearly meant; she turns
                // side-on for it.
                let (clip, i) = crate::sprites::SIDE_SIT;
                let pawing = self.paw.filter(|p| p.0 > 0.12 && pick.clip == crate::sprites::Clip::Sitting).map(|p| crate::sprites::paw(sp.frame(clip, i), p.0, p.1));
                let drooping = (self.droop > 0.1).then(|| crate::sprites::droop(sp.frame(pick.clip, pick.frame), self.droop));
                // Her face (blinks, a yawn, …) over the picture she shows.
                let expressed = (dreaming.is_none() && pawing.is_none() && drooping.is_none() && !pick.expr.none()).then(|| sp.expressed(pick.clip, pick.frame, pick.expr));
                let frame = dreaming.as_ref().or(pawing.as_ref()).or(drooping.as_ref()).or(expressed.as_ref()).unwrap_or_else(|| sp.frame(pick.clip, pick.frame));
                let (w, h, foot) = crate::sprites::compose_lit(frame, zoom, left, pick.turn, self.light, &mut self.img.px);
                self.img.w = w;
                self.img.h = h;
                let at = self.body.pos + self.shift;
                self.img_at = (at.x.round() as i32 - foot.0, at.y.round() as i32 - foot.1);
                // Hanging at an edge after a big jump: the top of the picture (her front paws)
                // is at the edge, and it moves with her when she slips or pulls herself up.
                if let Motion::Scramble { at, then, .. } = self.body.motion {
                    self.img_at.1 = (then.y + self.body.pos.y - at.y).round() as i32 - 2;
                }
                // The clinging picture hangs below her paws (hind legs and tail). It never goes
                // into the ground that she climbs from or to.
                if matches!(self.body.motion, Motion::Climb { pull, .. } if pull == 0.0) || matches!(self.body.motion, Motion::Scramble { .. }) {
                    if let Some(i) = self.world.platform_below(v2(self.body.pos.x, self.body.pos.y - 2.0), 0.0) {
                        let ground = self.world.platforms[i].y.round() as i32;
                        let bottom = self.img_at.1 + h as i32;
                        if bottom > ground {
                            self.img_at.1 -= bottom - ground;
                        }
                    }
                }
                let side = if left { -1 } else { 1 };
                self.add_zzz(foot.0 + side * 7 * zoom as i32);
                return Some(());
            }
        }
        let coat = &COATS[self.settings.coat % COATS.len()];
        let mut scene = model::build(&self.pose, &self.sk, &self.an, coat, &self.pl, self.settings.seed as u32);
        let (lo, hi) = model::bounds(&scene);
        let lo = v2(lo.x.floor(), lo.y.floor());
        model::translate(&mut scene, -lo);
        let (w, h) = ((hi.x - lo.x).ceil().max(1.0) as usize + 1, (hi.y - lo.y).ceil().max(1.0) as usize + 1);
        if w > 4000 || h > 4000 {
            return None;
        }
        self.raster.render(&scene, &mut self.img, w, h);
        let head = project(&self.pl, &view_rot(&self.pl), self.sk.head).0;
        let head_x = head.x as i32 - lo.x as i32;
        self.img_at = ((lo.x + self.shift.x).round() as i32, (lo.y + self.shift.y).round() as i32);
        self.add_zzz(head_x);
        Some(())
    }

    /// Overall opacity (fading in and out), 0..1.
    pub fn opacity(&self) -> f32 {
        self.fade
    }

    /// Frames per second she needs right now (0 = nothing to draw).
    pub fn fps(&self) -> f32 {
        if self.fade <= 0.0 {
            return 2.0;
        }
        // Pixel art changes its picture about ten times a second; only moving across the screen
        // needs more.
        if self.settings.pixel {
            // A paw swipe is quick, and the pointer moves with it.
            let swiping = self.brain.act.kind() == Kind::Swat || self.staged;
            return if self.fade < 1.0 || self.dragging || !self.body.on_ground() || self.body.busy_moving() || swiping {
                30.0
            } else if self.dream.is_some() {
                // Deep asleep: hardly anything changes.
                4.0
            } else if self.asleep {
                6.0
            } else {
                12.0
            };
        }
        // Rates that divide 60 Hz: anything else (40, 24) shows each picture for an uneven
        // number of refreshes, and the motion looks mechanical.
        let q = self.settings.quality.min(2) as usize;
        if self.fade < 1.0 || self.lively > 0.5 || self.dragging || !self.body.on_ground() || self.body.busy_moving() {
            [30.0, 60.0, 60.0][q]
        } else if self.dream.is_some() {
            [8.0, 10.0, 10.0][q]
        } else if self.asleep {
            [10.0, 15.0, 15.0][q]
        } else {
            [15.0, 30.0, 30.0][q]
        }
    }

    /// Mix her voice into `out` (mono, 48 kHz), `out.len()` samples.
    pub fn audio(&mut self, out: &mut [f32]) {
        out.fill(0.0);
        let target = if self.purr_level > 0.01 && (self.settings.sounds || self.playing()) { self.purr_level } else { 0.0 };
        if target > 0.0 || self.purr.active() {
            self.purr.fill(out, target);
        }
        for (s, pos) in self.calls.iter_mut() {
            for o in out.iter_mut() {
                if *pos >= s.len() {
                    break;
                }
                *o += s[*pos];
                *pos += 1;
            }
        }
        self.calls.retain(|(s, p)| *p < s.len());
    }

    pub fn pos(&self) -> V2 {
        self.body.pos
    }

    /// Take over a newly chosen character; mood, needs and memory stay.
    fn apply_character(&mut self) {
        if self.settings.character != self.character {
            self.character = self.settings.character;
            self.me = self.character.personality(self.settings.seed);
            self.brain.new_character(&self.me);
            self.body.reach = Reach::for_cat(self.me.bold);
        }
    }

    /// The trees of the desktop (for drawing): sprouts, grown ones and fading ones.
    pub fn trees(&self) -> &[crate::tree::Tree] {
        &self.grove.trees
    }

    /// Let the trees grow, plant one for a window that is too high, and rebuild the world when a
    /// tree became a surface or stopped being one.
    fn grow_trees(&mut self, dt: f32) {
        let enabled = self.settings.trees && self.scene.is_none();
        if self.grove.trees.is_empty() && !enabled {
            return;
        }
        let reach = if enabled && self.grove.due() {
            self.world.platforms.iter().position(|p| p.surface == Surface::Floor).map(|f| self.graph.reachable(self.world.platforms.len(), f))
        } else {
            None
        };
        let on = self.body.surface;
        if self.grove.step(dt, &self.world, reach.as_deref(), on, enabled) {
            self.rebuild_world();
        }
    }

    fn decay_bias(&mut self, dt: f32) {
        let k = (-dt / 900.0).exp();
        for b in self.brain.bias.iter_mut() {
            *b = 1.0 + (*b - 1.0) * k;
        }
    }

    /// Keep the cat's feelings and needs going while the wallpaper owns her movement.
    pub fn update_in_house(&mut self, dt: f32, input: &Input, asleep: bool) {
        let dt = dt.clamp(0.0, 0.25);
        self.time = input.now;
        self.apply_character();
        self.asleep = asleep;
        self.dream = None;
        self.purr_level = 0.0;
        self.needs.tick(dt, &self.me, asleep, 0.0, input.hour);
        if !input.away && input.idle < 300.0 {
            self.mood.present(dt, self.settings.sensitivity);
        }
        self.decay_bias(dt);
    }

    /// A click on the sprite in the room is a short pet and a meow.
    pub fn pet_in_house(&mut self, clicks: u32, now: f64) {
        self.mood.petted(clicks as f32);
        if self.settings.sounds && now - self.last_call >= 0.9 {
            self.last_call = now;
            self.calls.push((synth(Call::Meow, &mut self.rng, self.settings.size), 0));
        }
    }

    /// Greet the room once its welcome animation is visible.
    pub fn greet_house(&mut self, now: f64) {
        if self.settings.sounds && now - self.last_call >= 0.9 {
            self.last_call = now;
            self.calls.push((synth(Call::Trill, &mut self.rng, self.settings.size), 0));
        }
    }

    /// Resume the desktop simulation at the house-reported feet position.
    pub fn return_from_house(&mut self, pos: V2) {
        let pos = self.world.nearest_monitor(pos).map_or(pos, |i| {
            let r = self.world.desk.monitors[i].rect;
            v2(pos.x.clamp(r.l, r.r - 1.0), pos.y.clamp(r.t, r.b - 1.0))
        });
        self.body.rehome_falling(pos);
        self.paused = false;
        self.asleep = false;
    }

    /// Snapshot for the host's shared social group; stable IDs belong to the host.
    pub fn social_view(&self, id: u64) -> crate::encounter::AnimalView {
        let busy = matches!(self.activity(), Kind::Petted | Kind::Held | Kind::Play | Kind::Eat | Kind::InBox | Kind::Startle | Kind::Recover | Kind::Sleep);
        crate::encounter::AnimalView {
            id, pos: self.body.pos, surface: self.body.surface, scale: self.body.scale.x,
            ready: !self.hidden && !self.paused && !self.dragging && self.body.on_ground() && !busy,
        }
    }

    /// Apply one group signal. Existing direct user interactions always take precedence.
    pub fn apply_social(&mut self, signal: crate::encounter::SocialSignal, now: f64) {
        use crate::encounter::SocialAction;
        if !self.social_view(signal.id).ready { self.social_command = None; return; }
        let changed = self.social_command.map_or(true, |(action, target)| action != signal.action || (target - signal.target).len() > 25.0);
        if !changed { return; }
        self.social_command = Some((signal.action, signal.target));
        // Having just been somewhere, she stays where she is (but still makes room).
        if self.brain.staying() && matches!(signal.action, SocialAction::Approach | SocialAction::Chase) {
            return;
        }
        match signal.action {
            SocialAction::Approach | SocialAction::Chase | SocialAction::Avoid => {
                let Some(surface) = self.body.surface else { return };
                let goal = crate::body::Goal { surface, at: signal.target };
                let gait = if signal.action == SocialAction::Chase { crate::anim::Gait::Trot } else { crate::anim::Gait::Walk };
                let rest = Box::new(crate::brain::RestAct::new(&mut self.rng, crate::brain::Rest::Sit, 2.0));
                self.set_act(Box::new(crate::brain::Travel::new(goal, gait, rest)), now);
            }
            SocialAction::Greet => {
                self.body.turn(if signal.partner.x >= self.body.pos.x { 1.0 } else { -1.0 }, false);
                let act = Box::new(crate::brain::Greet::new(&mut self.rng));
                self.set_act(act, now);
            }
            SocialAction::Groom => {
                let act = Box::new(crate::brain::Groom::new(&mut self.rng, 1));
                self.set_act(act, now);
            }
            SocialAction::Nap => {
                let act = Box::new(crate::brain::Nap::new(&mut self.rng, &self.needs, &self.me, &self.mood));
                self.set_act(act, now);
            }
        }
    }

    /// Release a previous social command when the group no longer emits a signal for this cat.
    pub fn clear_social(&mut self) { self.social_command = None; }

    /// Weights from outside (an AI) on her activities, each 0.5..1.6; they fade back to
    /// neutral within about half an hour.
    pub fn set_bias(&mut self, w: &[(Kind, f32)]) {
        for &(k, f) in w {
            self.brain.bias[k as usize] = f.clamp(0.5, 1.6);
        }
    }

    pub fn bias(&self) -> &[f32] {
        &self.brain.bias
    }

    /// Something worth a look at screen point `p` (she may go there and sniff).
    pub fn look_at(&mut self, p: V2) {
        if self.world.platform_below(p, 1e6).is_some() {
            self.news = Some((0, p, 10.0));
        }
    }

    /// Drawing position of the screen, for tests and previews.
    pub fn placement(&self) -> Placement {
        self.pl
    }
}

fn headroom(s: &Settings) -> f32 {
    let _ = s;
    34.0
}

/// Her proportions, from her seed.
pub fn anatomy(seed: u64) -> Anatomy {
    let mut r = Rng::new(seed ^ 0xA7A7);
    Anatomy {
        chubby: r.range(0.0, 0.7),
        legs: r.range(0.95, 1.06),
        head: r.range(1.05, 1.16),
        tail: r.range(0.9, 1.1),
        ears: r.range(0.92, 1.1),
        eyes: r.range(1.02, 1.16),
        fluff: r.range(0.85, 1.3),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::*;

    fn desk() -> Desk {
        Desk {
            monitors: vec![Monitor { rect: Rect::new(0.0, 0.0, 1920.0, 1080.0), work: Rect::new(0.0, 0.0, 1920.0, 1040.0), scale: 2.4 }],
            windows: vec![
                Window { id: 1, rect: Rect::new(200.0, 700.0, 900.0, 1040.0), foreground: false, caption: 31.0, still: 500.0 },
                Window { id: 2, rect: Rect::new(1000.0, 300.0, 1700.0, 900.0), foreground: true, caption: 31.0, still: 20.0 },
            ],
        }
    }

    /// A whole simulated day in fast motion: she must stay on surfaces, keep her needs in
    /// range, do many different things and never panic.
    #[test]
    fn a_day_in_the_life() {
        let d = desk();
        let mut cat = Cat::new(Settings::default(), &d, None, 1_700_000_000.0);
        let mut input = Input { now: 1_700_000_000.0, hour: 8.0, day: 1, cursor: v2(800.0, 500.0), ..Default::default() };
        let mut kinds = std::collections::HashSet::new();
        let dt = 1.0 / 20.0;
        let mut r = Rng::new(5);
        for i in 0..(20 * 60 * 40) {
            input.now += dt as f64;
            input.hour = 8.0 + (i as f32 * dt) / 3600.0 * 6.0;
            // Someone moves the mouse now and then, types sometimes, takes breaks.
            let phase = (i / (20 * 120)) % 3;
            if phase == 0 {
                input.cursor = input.cursor + v2(r.range(-6.0, 6.0), r.range(-4.0, 4.0));
                input.cursor = v2(input.cursor.x.clamp(0.0, 1919.0), input.cursor.y.clamp(0.0, 1079.0));
                input.idle = 0.0;
                input.keys = 100.0;
            } else if phase == 1 {
                input.keys = 0.5;
                input.idle = 0.0;
            } else {
                input.keys = 1000.0;
                input.idle += dt;
            }
            cat.update(dt, &input);
            if i % 2000 == 0 {
                let _ = cat.render();
            }
            kinds.insert(cat.activity());
            assert!(cat.pos().x.is_finite() && cat.pos().y.is_finite());
        }
        assert!(kinds.len() >= 5, "{kinds:?}");
        let short_gestures = Kind::GESTURES.iter().filter(|kind| kinds.contains(kind)).count();
        assert!(short_gestures >= 3, "too little spontaneous variety: {kinds:?}");
        assert!(cat.body.on_ground() || !cat.body.busy_moving());
    }

    /// A focused window that stands on the floor splits the floor into two stretches joined by
    /// walk links. She used to stop at the join and stay there "exploring" (she never slowed
    /// below the speed at which a link is taken). Seen on a real desktop on Linux.
    #[test]
    fn walking_past_a_window_that_stands_on_the_floor() {
        let d = Desk {
            monitors: vec![Monitor { rect: Rect::new(0.0, 0.0, 1920.0, 1080.0), work: Rect::new(0.0, 0.0, 1920.0, 1080.0), scale: 3.58 }],
            windows: vec![Window { id: 1, rect: Rect::new(900.0, 743.0, 1600.0, 1080.0), foreground: true, caption: 31.0, still: 5.0 }],
        };
        let dt = 1.0 / 20.0;
        for seed in 1..=10u64 {
            let mut cat = Cat::new(Settings { seed, ..Settings::default() }, &d, None, 1_700_000_000.0);
            let mut input = Input { now: 1_700_000_000.0, hour: 15.0, day: 1, cursor: v2(100.0, 100.0), keys: 1e4, idle: 5.0, ..Default::default() };
            let (mut last_x, mut still_for, mut longest) = (f32::MAX, 0.0f32, 0.0f32);
            for _ in 0..(20 * 190) {
                input.now += dt as f64;
                cat.update(dt, &input);
                // Standing still is fine while she rests; being stuck is not: count the time she
                // wants to go somewhere (exploring or travelling) but does not move.
                let going = matches!(cat.activity(), Kind::Explore | Kind::Travel);
                if going && (cat.pos().x - last_x).abs() < 0.5 {
                    still_for += dt;
                    longest = longest.max(still_for);
                } else {
                    still_for = 0.0;
                }
                last_x = cat.pos().x;
            }
            assert!(longest < 20.0, "seed {seed}: stuck while going somewhere for {longest} s");
        }
    }

    #[test]
    fn knows_where_she_is_touched() {
        let d = desk();
        let mut cat = Cat::new(Settings::default(), &d, None, 1_700_000_000.0);
        cat.pose = Pose::stand();
        cat.body.yaw = Spring::new(0.0);
        cat.pl = cat.body.placement(&cat.world);
        cat.pl.yaw = 0.0;
        cat.sk = Skeleton::build(&cat.pose, &cat.an);
        let s = cat.pl.scale;
        let at = |x: f32, y: f32| cat.body.pos + v2(x * s, -y * s);
        assert_eq!(cat.part_at(at(0.0, 27.0)), Part::Back);
        assert_eq!(cat.part_at(at(0.0, 12.5)), Part::Belly);
        assert_eq!(cat.part_at(at(-15.0, 26.0)), Part::Rump);
        let head = project(&cat.pl, &view_rot(&cat.pl), cat.sk.head).0;
        assert_eq!(cat.part_at(head), Part::Head);
        assert_eq!(cat.part_at(at(-40.0, 30.0)), Part::Tail);
    }

    #[test]
    fn a_toy_from_the_menu_stays() {
        let d = desk();
        let dt = 1.0 / 30.0;
        for kind in [ToyKind::Feather, ToyKind::Laser, ToyKind::Ball, ToyKind::Mouse, ToyKind::Cardbox] {
            let mut cat = Cat::new(Settings::default(), &d, None, 1_700_000_000.0);
            let mut input = Input { now: 1_700_000_000.0, hour: 15.0, day: 3, cursor: v2(1300.0, 1000.0), keys: 1000.0, idle: 3.0, ..Default::default() };
            assert_eq!(cat.event(Event::Play(kind), &input), Reply::Ok);
            for i in 0..30 * 10 {
                input.now += dt as f64;
                // Whatever chose the toy may look like a key or a click right after.
                input.keys = if i < 60 { 0.1 } else { 1000.0 };
                input.button = i == 5;
                cat.update(dt, &input);
                assert!(cat.toys.iter().any(|t| t.kind == kind && t.alive), "{kind:?} vanished after {} s", i as f32 * dt);
            }
        }
    }

    #[test]
    fn typing_later_ends_play() {
        let d = desk();
        let mut cat = Cat::new(Settings::default(), &d, None, 1_700_000_000.0);
        let mut input = Input { now: 1_700_000_000.0, hour: 15.0, day: 3, cursor: v2(1300.0, 1000.0), keys: 1000.0, idle: 3.0, ..Default::default() };
        cat.event(Event::Play(ToyKind::Feather), &input);
        input.now += 5.0;
        input.keys = 0.1;
        cat.update(1.0 / 30.0, &input);
        assert!(!cat.playing());
    }

    #[test]
    fn play_treats_and_petting() {
        let d = desk();
        let mut cat = Cat::new(Settings::default(), &d, None, 1_700_000_000.0);
        let mut input = Input { now: 1_700_000_000.0, hour: 18.0, day: 3, cursor: v2(600.0, 600.0), keys: 1000.0, idle: 3.0, ..Default::default() };
        let dt = 1.0 / 30.0;
        assert_eq!(cat.event(Event::Play(ToyKind::Feather), &input), Reply::Ok);
        assert!(cat.playing());
        let mut moved = 0.0;
        for i in 0..(30 * 40) {
            input.now += dt as f64;
            input.cursor = v2(600.0 + (i as f32 * 0.05).sin() * 300.0, 950.0 + (i as f32 * 0.13).sin() * 60.0);
            let before = cat.pos();
            cat.update(dt, &input);
            moved += (cat.pos() - before).len();
            let _ = cat.render();
        }
        assert!(moved > 200.0, "she chased the feather: {moved}");
        // Treats.
        for _ in 0..crate::mood::TREATS_PER_DAY {
            assert_eq!(cat.event(Event::Treat, &input), Reply::Ok);
        }
        assert_eq!(cat.event(Event::Treat, &input), Reply::NoTreats);
        assert_eq!(cat.activity(), Kind::Eat);
        assert!(!cat.playing());
    }

    #[test]
    fn she_hops_into_the_box_sits_in_it_and_hops_out_again() {
        let d = desk();
        let mut cat = Cat::new(Settings::default(), &d, None, 1_700_000_000.0);
        let mut input = Input { now: 1_700_000_000.0, hour: 15.0, day: 3, cursor: v2(1300.0, 1000.0), keys: 1000.0, idle: 3.0, ..Default::default() };
        assert_eq!(cat.event(Event::Play(ToyKind::Cardbox), &input), Reply::Ok);
        assert_eq!(cat.activity(), Kind::InBox);
        assert!(!cat.playing(), "the box is not a play session");
        let dt = 1.0 / 30.0;
        let (mut sat, mut sat_for, mut hopped_out) = (false, 0.0, false);
        for _ in 0..(30 * 90) {
            input.now += dt as f64;
            cat.update(dt, &input);
            let _ = cat.render();
            let b = cat.toys.iter().find(|t| t.kind == ToyKind::Cardbox).expect("the box stays");
            if b.occupied {
                sat = true;
                sat_for += dt;
                assert!((cat.pos().x - b.pos.x).abs() < 8.0 * cat.pl.scale, "she is in it: {:?} {:?}", cat.pos(), b.pos);
            } else if sat && cat.activity() != Kind::InBox {
                hopped_out = true;
            }
            assert!(cat.pos().x.is_finite() && cat.pos().y.is_finite());
        }
        assert!(sat && sat_for > 10.0, "she sat in it for {sat_for} s");
        assert!(hopped_out);
        // Only one box at a time.
        cat.event(Event::Play(ToyKind::Cardbox), &input);
        cat.update(dt, &input);
        assert_eq!(cat.toys.iter().filter(|t| t.kind == ToyKind::Cardbox).count(), 1);
    }

    #[test]
    fn the_cat_hides_what_is_below_the_box_rim_while_she_sits_in_it() {
        let d = desk();
        let mut cat = Cat::new(Settings::default(), &d, None, 1_700_000_000.0);
        let mut input = Input { now: 1_700_000_000.0, hour: 15.0, day: 3, cursor: v2(1300.0, 1000.0), keys: 1000.0, idle: 3.0, ..Default::default() };
        cat.event(Event::Play(ToyKind::Cardbox), &input);
        let dt = 1.0 / 30.0;
        for _ in 0..(30 * 40) {
            input.now += dt as f64;
            cat.update(dt, &input);
            let rim = cat.toys.iter().find(|t| t.occupied).map(|t| t.pos.y - (crate::toys::BOX_HALF_H - 0.5) * cat.pl.scale);
            if let (Some(rim), Some((img, at))) = (rim, cat.render()) {
                let first = (rim.round() as i32 - at.1).clamp(0, img.h as i32) as usize;
                assert!(img.px[first * img.w * 4..].iter().all(|&b| b == 0), "nothing of her below the rim");
                assert!(img.px[..first * img.w * 4].chunks_exact(4).any(|p| p[3] > 0), "head and ears show above it");
                return;
            }
        }
        panic!("she never sat in the box");
    }

    #[test]
    fn she_stalks_and_catches_the_mouse_which_freezes_and_stays_on_surfaces() {
        let d = desk();
        let mut cat = Cat::new(Settings::default(), &d, None, 1_700_000_000.0);
        let mut input = Input { now: 1_700_000_000.0, hour: 15.0, day: 3, cursor: v2(1300.0, 1000.0), keys: 1000.0, idle: 3.0, ..Default::default() };
        assert_eq!(cat.event(Event::Play(ToyKind::Mouse), &input), Reply::Ok);
        assert!(cat.playing());
        let dt = 1.0 / 30.0;
        let (mut caught, mut ran) = (false, false);
        for _ in 0..(30 * 120) {
            input.now += dt as f64;
            cat.update(dt, &input);
            let _ = cat.render();
            if let Some(m) = cat.toys.iter().find(|t| t.kind == ToyKind::Mouse) {
                caught |= m.stun > 0.0;
                ran |= m.running();
                assert!(m.pos.x.is_finite() && m.pos.y.is_finite());
                if m.resting || m.running() {
                    assert!(cat.world.platforms.iter().any(|p| m.pos.x >= p.x0 && m.pos.x <= p.x1 && (m.pos.y + m.radius_cm() * cat.pl.scale - p.y).abs() < 2.0), "on a surface: {:?}", m.pos);
                }
            }
        }
        assert!(ran, "the mouse darted away");
        assert!(caught, "she caught the mouse");
    }

    /// Run her for `secs` seconds under fixed conditions; the set of activities she showed.
    fn watch(cat: &mut Cat, input: &mut Input, secs: f32, mut each: impl FnMut(&mut Cat, &mut Input)) -> std::collections::HashSet<Kind> {
        let dt = 1.0 / 20.0;
        let mut kinds = std::collections::HashSet::new();
        for _ in 0..(secs / dt) as usize {
            input.now += dt as f64;
            each(cat, input);
            cat.update(dt, input);
            kinds.insert(cat.activity());
        }
        kinds
    }

    fn calm_cat(energy: f32) -> (Cat, Input) {
        calm_seeded(energy, Settings::default().seed)
    }

    fn calm_seeded(energy: f32, seed: u64) -> (Cat, Input) {
        let mut cat = Cat::new(Settings { seed, ..Settings::default() }, &desk(), None, 1_700_000_000.0);
        cat.needs.energy = energy;
        cat.mood.affection = 80.0;
        let input = Input { now: 1_700_000_000.0, hour: 13.0, day: 1, cursor: v2(900.0, 1000.0), keys: 1000.0, idle: 20.0, ..Default::default() };
        (cat, input)
    }

    #[test]
    fn new_gestures_can_be_asked_for_and_end() {
        for kind in [Kind::Yawn, Kind::SlowBlink, Kind::Mote, Kind::TailFlick, Kind::Knead, Kind::Wiggle, Kind::Doze, Kind::Tap, Kind::Scoot, Kind::HeadTilt, Kind::Blep, Kind::SilentMeow, Kind::Flehmen, Kind::PawShake, Kind::TailWrap] {
            let (mut cat, mut input) = calm_cat(0.9);
            let _ = watch(&mut cat, &mut input, 3.0, |_, _| {});
            cat.brain.want = Some(kind);
            let mut shown = false;
            let mut ended = false;
            let dt = 1.0 / 20.0;
            for _ in 0..(40.0 / dt) as usize {
                input.now += dt as f64;
                cat.update(dt, &input);
                if cat.activity() == kind {
                    shown = true;
                } else if shown {
                    ended = true;
                    break;
                }
            }
            assert!(shown && ended, "{kind:?} shown {shown} ended {ended}");
            assert!(cat.body.on_ground());
        }
    }

    #[test]
    fn tired_cat_yawns() {
        let (mut cat, mut input) = calm_cat(0.5);
        input.hour = 22.0;
        let kinds = watch(&mut cat, &mut input, 3600.0, |c, _| c.needs.energy = c.needs.energy.clamp(0.45, 0.52));
        assert!(kinds.contains(&Kind::Yawn), "{kinds:?}");
        // A rested cat in the middle of the day does not.
        let (mut cat, mut input) = calm_cat(1.0);
        let kinds = watch(&mut cat, &mut input, 1800.0, |c, _| c.needs.energy = 1.0);
        assert!(!kinds.contains(&Kind::Yawn), "{kinds:?}");
    }

    #[test]
    fn slow_blinks_at_a_resting_pointer_that_is_close() {
        let (mut cat, mut input) = calm_cat(0.8);
        let at = cat.pos();
        input.cursor = at + v2(50.0, -30.0);
        let kinds = watch(&mut cat, &mut input, 3600.0, |c, i| {
            i.cursor = c.pos() + v2(50.0, -30.0);
            c.needs.energy = 0.8;
        });
        assert!(kinds.contains(&Kind::SlowBlink), "{kinds:?}");
    }

    #[test]
    fn flicks_her_tail_at_a_window_that_moved() {
        let mut cat = Cat::new(Settings { seed: 11, ..Default::default() }, &desk(), None, 1_700_000_000.0);
        cat.me.curious = 0.0;
        cat.needs.energy = 0.8;
        let mut input = Input { now: 1_700_000_000.0, hour: 13.0, day: 1, cursor: v2(900.0, 1000.0), keys: 1000.0, idle: 20.0, ..Default::default() };
        let mut seen = false;
        for round in 0..40 {
            let kinds = watch(&mut cat, &mut input, 30.0, |c, _| {
                if c.news.is_none() {
                    c.news = Some((9, v2(600.0, 300.0), 10.0));
                }
            });
            seen |= kinds.contains(&Kind::TailFlick);
            if seen {
                break;
            }
            let _ = round;
        }
        assert!(seen);
    }

    #[test]
    fn kneads_and_bats_at_motes_when_content_and_playful() {
        let (mut cat, mut input) = calm_cat(0.8);
        cat.needs.play = 0.8;
        let kinds = watch(&mut cat, &mut input, 3.0 * 3600.0, |c, _| {
            c.needs.energy = c.needs.energy.clamp(0.6, 0.9);
            c.needs.play = c.needs.play.max(0.6);
        });
        assert!(kinds.contains(&Kind::Knead), "{kinds:?}");
        assert!(kinds.contains(&Kind::Mote), "{kinds:?}");
    }

    #[test]
    fn wiggles_when_playful_dozes_when_tired_taps_when_ignored() {
        let (mut cat, mut input) = calm_cat(0.9);
        input.cursor = cat.pos() + v2(150.0, -40.0);
        let kinds = watch(&mut cat, &mut input, 4.0 * 3600.0, |c, i| {
            c.needs.energy = 0.9;
            c.needs.play = 0.8;
            i.cursor = c.pos() + v2(150.0, -40.0);
        });
        assert!(kinds.contains(&Kind::Wiggle), "{kinds:?}");
        assert!(!kinds.contains(&Kind::Doze), "{kinds:?}");

        let (mut cat, mut input) = calm_cat(0.42);
        input.hour = 23.0;
        let kinds = watch(&mut cat, &mut input, 3.0 * 3600.0, |c, _| c.needs.energy = c.needs.energy.clamp(0.38, 0.46));
        assert!(kinds.contains(&Kind::Doze), "{kinds:?}");
        assert!(!kinds.contains(&Kind::Wiggle), "{kinds:?}");

        let (mut cat, mut input) = calm_cat(0.8);
        input.cursor = cat.pos() + v2(200.0, -40.0);
        let kinds = watch(&mut cat, &mut input, 4.0 * 3600.0, |c, i| {
            c.needs.energy = 0.8;
            c.needs.attention = 0.9;
            i.cursor = c.pos() + v2(200.0, -40.0);
        });
        assert!(kinds.contains(&Kind::Tap), "{kinds:?}");
    }

    #[test]
    fn scoots_only_when_she_needs_a_wash() {
        let (mut cat, mut input) = calm_cat(0.8);
        let kinds = watch(&mut cat, &mut input, 6.0 * 3600.0, |c, _| {
            c.needs.energy = 0.8;
            c.needs.groom = c.needs.groom.max(0.8);
        });
        assert!(kinds.contains(&Kind::Scoot), "{kinds:?}");
        let (mut cat, mut input) = calm_cat(0.8);
        let kinds = watch(&mut cat, &mut input, 3600.0, |c, _| {
            c.needs.energy = 0.8;
            c.needs.groom = 0.0;
        });
        assert!(!kinds.contains(&Kind::Scoot), "{kinds:?}");
    }

    #[test]
    fn nothing_new_while_the_user_is_working() {
        let (mut cat, mut input) = calm_cat(0.8);
        input.keys = 0.1;
        input.idle = 0.0;
        let kinds = watch(&mut cat, &mut input, 1800.0, |_, i| {
            i.keys = 0.1;
            i.idle = 0.0;
        });
        for k in [Kind::Knead, Kind::Mote, Kind::SlowBlink, Kind::Wiggle, Kind::Tap, Kind::Scoot, Kind::HeadTilt, Kind::SilentMeow, Kind::PawShake] {
            assert!(!kinds.contains(&k), "{k:?}");
        }
    }

    /// How often each activity began.
    fn starts(cat: &mut Cat, input: &mut Input, secs: f32, mut each: impl FnMut(&mut Cat, &mut Input)) -> std::collections::HashMap<Kind, usize> {
        let dt = 1.0 / 20.0;
        let mut n = std::collections::HashMap::new();
        let mut last = cat.activity();
        for _ in 0..(secs / dt) as usize {
            input.now += dt as f64;
            each(cat, input);
            cat.update(dt, input);
            let now = cat.activity();
            if now != last {
                *n.entry(now).or_insert(0) += 1;
                last = now;
            }
        }
        n
    }

    #[test]
    fn the_smelling_face_comes_only_after_a_sniff() {
        let (mut cat, mut input) = calm_cat(0.8);
        let kinds = watch(&mut cat, &mut input, 3.0 * 3600.0, |c, _| c.needs.energy = 0.8);
        assert!(!kinds.contains(&Kind::Flehmen), "{kinds:?}");
        // Right after she sniffed something, now and then.
        let mut seen = 0;
        for round in 0..12 {
            let (mut cat, mut input) = calm_seeded(0.8, round as u64);
            let _ = watch(&mut cat, &mut input, 2.0, |_, _| {});
            cat.brain.mark(Kind::SniffIcon, input.now);
            seen += watch(&mut cat, &mut input, 40.0, |c, _| c.needs.energy = 0.8).contains(&Kind::Flehmen) as usize;
        }
        assert!(seen >= 2, "{seen} of 12");
    }

    #[test]
    fn tilts_her_head_at_a_pointer_that_stops_near_her() {
        let (mut cat, mut input) = calm_cat(0.8);
        cat.me.curious = 1.0;
        let at = cat.pos();
        // The pointer comes over, stops for a few seconds, goes away again; once a minute.
        let mut t = 0.0f32;
        let kinds = watch(&mut cat, &mut input, 3.0 * 3600.0, |c, i| {
            t += 1.0 / 20.0;
            i.cursor = if t % 60.0 < 6.0 { at + v2(120.0, -60.0) } else { at + v2(900.0 + t % 60.0 * 10.0, -400.0) };
            c.needs.energy = 0.8;
        });
        assert!(kinds.contains(&Kind::HeadTilt), "{kinds:?}");
    }

    #[test]
    fn a_blep_mostly_after_a_wash() {
        let after = |groomed: bool| {
            let mut n = 0;
            for round in 0..30 {
                let (mut cat, mut input) = calm_seeded(0.7, round as u64);
                let _ = watch(&mut cat, &mut input, 2.0, |_, _| {});
                if groomed {
                    cat.brain.mark(Kind::Groom, input.now);
                }
                n += watch(&mut cat, &mut input, 60.0, |c, _| c.needs.energy = 0.7).contains(&Kind::Blep) as usize;
            }
            n
        };
        let (with, without) = (after(true), after(false));
        assert!(with > without, "after a wash {with}, otherwise {without}");
    }

    #[test]
    fn asks_without_a_sound_only_when_she_wants_attention() {
        let (mut cat, mut input) = calm_cat(0.8);
        input.cursor = cat.pos() + v2(150.0, -40.0);
        let kinds = watch(&mut cat, &mut input, 4.0 * 3600.0, |c, i| {
            c.needs.energy = 0.8;
            c.needs.attention = 0.9;
            i.cursor = c.pos() + v2(150.0, -40.0);
        });
        assert!(kinds.contains(&Kind::SilentMeow), "{kinds:?}");
        let (mut cat, mut input) = calm_cat(0.8);
        let kinds = watch(&mut cat, &mut input, 2.0 * 3600.0, |c, i| {
            c.needs.energy = 0.8;
            c.needs.attention = 0.0;
            i.cursor = c.pos() + v2(150.0, -40.0);
        });
        assert!(!kinds.contains(&Kind::SilentMeow), "{kinds:?}");
    }

    #[test]
    fn the_new_gestures_stay_occasional() {
        // A long, quiet afternoon with someone at the computer now and then: each of the new
        // gestures is seen, and none of them more than a few times an hour.
        let (hours, mut seen) = (8.0f32, std::collections::HashMap::new());
        for seed in 0..3 {
            let (mut cat, mut input) = calm_seeded(0.7, seed as u64);
            let home = cat.pos();
            let mut t = 0.0f32;
            let n = starts(&mut cat, &mut input, hours * 3600.0 / 3.0, |c, i| {
                t += 1.0 / 20.0;
                c.needs.energy = c.needs.energy.clamp(0.4, 0.8);
                c.needs.attention = c.needs.attention.min(0.7);
                // The pointer rests near her for a while every few minutes.
                i.cursor = if t % 300.0 < 20.0 { home + v2(140.0, -50.0) } else { home + v2(1200.0, -600.0) };
            });
            for (k, v) in n {
                *seen.entry(k).or_insert(0usize) += v;
            }
        }
        for k in [Kind::HeadTilt, Kind::Blep, Kind::SilentMeow, Kind::PawShake, Kind::TailWrap] {
            let per_hour = *seen.get(&k).unwrap_or(&0) as f32 / hours;
            assert!(per_hour <= 4.0, "{k:?}: {per_hour} an hour");
        }
        let total: usize = [Kind::HeadTilt, Kind::Blep, Kind::SilentMeow, Kind::PawShake, Kind::TailWrap].iter().map(|k| *seen.get(k).unwrap_or(&0)).sum();
        assert!(total > 0, "{seen:?}");
    }

    /// Seconds per hour she is on the move, over a few cats and afternoons at the computer.
    fn moving_per_hour(character: Character) -> f32 {
        let (hours, dt) = (4.0f32, 0.05f32);
        let mut moving = 0.0;
        for seed in 1..=3 {
            let mut cat = Cat::new(Settings { seed, character, ..Settings::default() }, &desk(), None, 1_700_000_000.0);
            let mut input = Input { now: 1_700_000_000.0, hour: 13.0, day: 1, cursor: v2(900.0, 100.0), keys: 1000.0, idle: 20.0, ..Default::default() };
            for _ in 0..(hours * 3600.0 / dt) as usize {
                input.now += dt as f64;
                cat.update(dt, &input);
                if cat.body.busy_moving() {
                    moving += dt;
                }
            }
        }
        moving / (hours * 3.0)
    }

    #[test]
    fn personalities_differ_in_how_much_she_moves() {
        let [lazy, calm, lively] = [Character::Lazy, Character::Calm, Character::Lively].map(moving_per_hour);
        assert!(lazy < calm * 0.6 && calm * 1.6 < lively, "lazy {lazy}, calm {calm}, lively {lively} s/h");
        // Moving is the exception for the cat she is by default: under two minutes an hour.
        assert!(calm < 90.0, "calm {calm} s/h");
        assert!(lively < 300.0, "lively {lively} s/h");
    }

    /// Send her to sleep and wait until she is fast asleep.
    fn fast_asleep() -> (Cat, Input) {
        let (mut cat, mut input) = calm_cat(0.6);
        input.cursor = v2(20.0, 20.0);
        let _ = watch(&mut cat, &mut input, 3.0, |_, _| {});
        cat.suggest(Kind::Sleep);
        let _ = watch(&mut cat, &mut input, 40.0, |_, _| {});
        assert!(cat.activity() == Kind::Sleep && cat.is_asleep(), "{:?}", cat.activity());
        (cat, input)
    }

    /// Step until she is no longer in the long sleep: seconds her eyes stayed shut, seconds
    /// until she was up, and what she did then.
    fn wake_up(cat: &mut Cat, input: &mut Input, mut each: impl FnMut(&mut Cat, &mut Input)) -> (f32, f32, Kind) {
        let dt = 1.0 / 20.0;
        let (mut shut, mut t) = (0.0, 0.0);
        while cat.activity() == Kind::Sleep {
            input.now += dt as f64;
            each(cat, input);
            cat.update(dt, input);
            t += dt;
            if cat.is_asleep() {
                shut += dt;
            }
            assert!(t < 20.0, "she does not wake");
        }
        (shut, t, cat.activity())
    }

    #[test]
    fn she_sleeps_deeply_for_a_long_time_and_wakes_by_herself() {
        let (mut cat, mut input) = calm_cat(0.4);
        input.cursor = v2(20.0, 20.0);
        let dt = 0.1;
        let (mut run, mut longest, mut woke) = (0.0f32, 0.0f32, false);
        let (mut spot, mut crept) = (None, 0.0f32);
        for _ in 0..(5.0 * 3600.0 / dt) as usize {
            input.now += dt as f64;
            cat.update(dt, &input);
            if cat.activity() == Kind::Sleep && cat.is_asleep() {
                run += dt;
                crept = crept.max((cat.pos() - *spot.get_or_insert(cat.pos())).len());
                assert!(cat.fps() <= 12.0, "{} frames/s", cat.fps());
            } else {
                woke |= longest > 0.0 && cat.activity() != Kind::Sleep && !cat.is_asleep();
                run = 0.0;
                spot = None;
            }
            longest = longest.max(run);
        }
        assert!(longest > 5.0 * 60.0, "longest sleep {longest} s");
        assert!(woke, "she never woke up again");
        assert!(crept < 1.0, "moved {crept} px in her sleep");
    }

    #[test]
    fn she_wakes_gradually() {
        // Called: ears and eyes first, then she comes.
        let (mut cat, mut input) = fast_asleep();
        assert_eq!(cat.event(Event::Call, &input), Reply::Ok);
        let (shut, up, then) = wake_up(&mut cat, &mut input, |_, _| {});
        assert!(shut > 0.5 && up > 2.0, "eyes shut {shut} s, up after {up} s");
        assert_ne!(then, Kind::Rest, "she forgot that she was called");
        // A toy wakes her quicker.
        let (mut cat, mut input) = fast_asleep();
        cat.event(Event::Play(ToyKind::Ball), &input);
        let (_, quick, then) = wake_up(&mut cat, &mut input, |_, _| {});
        assert!(quick > 0.5 && quick < up, "{quick} s");
        assert_eq!(then, Kind::Play);
        // The pointer brushing over her: slowest, with a stretch at the end.
        let (mut cat, mut input) = fast_asleep();
        cat.render();
        let mut t = 0.0f32;
        let (shut, up, then) = wake_up(&mut cat, &mut input, |c, i| {
            t += 0.05;
            let s = c.placement().scale;
            i.cursor = if t < 2.0 { c.pos() + v2((t * 7.0).sin() * 3.0 * s, -4.0 * s) } else { v2(20.0, 20.0) };
            c.render();
        });
        assert!(shut > 1.0 && up > 5.0, "eyes shut {shut} s, up after {up} s");
        assert_eq!(then, Kind::Stretch);
    }

    #[test]
    fn a_new_personality_counts_at_once_and_she_remembers() {
        let (mut cat, mut input) = calm_cat(0.8);
        let _ = watch(&mut cat, &mut input, 3.0, |_, _| {});
        let (before, affection) = (cat.me.activity, cat.mood.affection);
        cat.settings.character = Character::Lively;
        let _ = watch(&mut cat, &mut input, 0.1, |_, _| {});
        assert!(cat.me.activity > before * 2.0);
        assert!((cat.mood.affection - affection).abs() < 0.1);
    }
}
