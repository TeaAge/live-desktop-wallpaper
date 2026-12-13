//! What the cat does next, and how she does it.
//!
//! A utility AI: about once a second (and whenever an activity ends) every possible activity
//! gets a score from her needs, her mood, her personality, the time of day and what the person
//! is doing. Activities she did recently score lower (cats have routines, not loops), the
//! current one gets a small bonus (no dithering), and the choice is random among the best, so
//! the same situation leads to different but always plausible behaviour.
//!
//! Each activity ([`Act`]) is a small state machine that moves the body and fills the
//! animation [`Drive`] every frame, with its own random variations (which paw, how long, which
//! way round, which posture).

use crate::anim::{Animator, Drive, EarMode, Gait, TailMode};
use crate::body::{Body, Goal};
use crate::math::*;
use crate::mood::{day_activity, Mood, Needs, Personality, Sensitivity, Stage};
use crate::nav::Graph;
use crate::sleep::{sleep_gap, tired_below, Dream, Rouse, Sleep};
use crate::rig::{Ear, Pose, FL, FR, HL, HR};
use crate::scene::{Habits, SceneMap, Shelter};
use crate::social::{AnimalId, Bonds, Gesture, Peer};
use crate::rng::Rng;
use crate::toys::Toy;
use crate::voice::Call;
use crate::world::{Surface, World};

/// What the person is doing, roughly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum User {
    /// No input for a long time.
    Away,
    /// At the computer but not typing or clicking much: the moment for play.
    Pause,
    /// Typing or clicking: leave them alone.
    Working,
}

/// Where the pointer touches her.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Head,
    Back,
    Rump,
    Belly,
    Tail,
    Legs,
}

/// What she perceives this frame (filled by the simulation).
#[derive(Clone, Debug)]
pub struct Senses {
    /// Her own id in a group (0 when she lives alone).
    pub id: AnimalId,
    /// The other animals she can see (empty when she lives alone).
    pub peers: Vec<Peer>,
    pub now: f64,
    pub hour: f32,
    pub day: i64,
    pub cursor: V2,
    /// Pointer in the cat frame (cm), slightly towards the viewer.
    pub cursor_cat: V3,
    /// Distance to the pointer, cm.
    pub cursor_dist: f32,
    /// Pointer speed, cm/s (smoothed).
    pub cursor_speed: f32,
    pub cursor_still: f32,
    pub user: User,
    pub typing: bool,
    pub idle: f32,
    /// Part of her under the pointer, if any.
    pub over: Option<Part>,
    /// Stroking intensity 0..1 (the pointer moving slowly over her).
    pub stroke: f32,
    /// Direction to the viewer in the cat frame.
    pub camera: V3,
    /// Head position in the cat frame.
    pub head: V3,
    /// A window that appeared or moved a moment ago.
    pub news: Option<(u64, V2)>,
    /// A mouse button is down.
    pub button: bool,
    /// How fast the window under her is being moved, cm/s (0: not at all).
    pub drag: f32,
    /// A visiting hedgehog or bird, if one is about.
    pub sighting: Option<crate::critter::Sighting>,
}

/// Things an activity sends out.
#[derive(Default)]
pub struct Out {
    pub calls: Vec<Call>,
    pub purr: f32,
    /// The play session has ended.
    pub play_over: bool,
    /// She is inviting (clicks on her accept).
    pub inviting: bool,
    pub next: Option<Box<dyn Act>>,
    /// Arousal, for the frame rate.
    pub lively: f32,
    /// What she is doing towards another animal this frame (others can see it).
    pub gesture: Gesture,
    /// She is in (or going in or out of) a cat house of the scene.
    pub shelter: Option<Shelter>,
    /// She is deep asleep.
    pub dream: Option<Dream>,
    /// Draw her this far from where she stands (pixels): hanging over an edge, leaning.
    pub shift: V2,
    /// Pixel look: the picture turned a quarter this frame (see `sprites::Pick`).
    pub turn: Option<i8>,
    /// Pixel look: a forepaw reaching out, 0..1, and how many pack pixels up (or down).
    pub paw: Option<(f32, f32)>,
    /// Pixel look: her head hanging down over an edge, 0..1.
    pub droop: f32,
    /// Clicks go through her this frame (she is over something the person may want).
    pub untouchable: bool,
    /// The desktop icon she is busy with: it needs a ledge to stand on.
    pub perch: Option<u32>,
    /// Her paw met the pointer.
    pub nudge: Option<crate::pointer::Nudge>,
    /// She is walking in or out through the edge of the screen (see `guest`).
    pub staged: bool,
    /// She has left through the edge.
    pub gone: bool,
    /// Her paw or a pounce reached the visiting animal.
    pub poke: bool,
}

pub struct Ctx<'a> {
    pub dt: f32,
    pub w: &'a World,
    pub g: &'a Graph,
    pub body: &'a mut Body,
    pub anim: &'a mut Animator,
    pub d: Drive,
    pub rng: &'a mut Rng,
    pub mood: &'a mut Mood,
    pub needs: &'a mut Needs,
    pub me: &'a Personality,
    pub s: &'a Senses,
    pub toys: &'a mut Vec<Toy>,
    pub out: &'a mut Out,
    pub sens: Sensitivity,
    /// Sounds outside play.
    pub chatty: bool,
    /// Sounds in play.
    pub play_sounds: bool,
    pub size: f32,
    pub last_call: &'a mut f64,
    /// What she remembers about the other animals.
    pub bonds: &'a mut Bonds,
    /// The scene of a cat-themed wallpaper, if there is one, and what she has got used to in it.
    pub scene: Option<&'a SceneMap>,
    pub habits: &'a mut Habits,
}

impl Ctx<'_> {
    /// Look at a screen point (cursor, toy).
    pub fn look_screen(&mut self, p: V2, head: f32) {
        let pl = self.body.placement(self.w);
        let r = crate::model::view_rot(&pl);
        self.d.look = Some(crate::model::unproject(&pl, &r, p, 25.0));
        self.d.look_head = head;
    }

    pub fn look_viewer(&mut self, head: f32) {
        self.d.look = Some(self.s.head + self.s.camera * 100.0);
        self.d.look_head = head;
    }

    /// Make a sound, if sounds are allowed and she isn't too chatty already.
    pub fn say(&mut self, call: Call, playing: bool) {
        let allowed = if playing { self.play_sounds } else { self.chatty };
        if !allowed {
            return;
        }
        let gap = 4.0 + (1.0 - self.me.vocal) * 20.0;
        if self.s.now - *self.last_call < gap as f64 && call != Call::Crunch {
            return;
        }
        *self.last_call = self.s.now;
        self.out.calls.push(call);
    }

    pub fn stage(&self) -> Stage {
        self.mood.stage(self.sens)
    }

    pub fn scale(&self) -> f32 {
        self.body.scale.x
    }

    /// Horizontal direction to the pointer (+1 right).
    pub fn cursor_side(&self) -> f32 {
        if self.s.cursor.x >= self.body.pos.x {
            1.0
        } else {
            -1.0
        }
    }

    /// Fill the drive for walking somewhere.
    pub fn walking(&mut self) {
        self.d.pose = Pose::stand();
        self.d.speed = self.body.speed;
        self.d.gait = self.body.gait;
        let happy = self.mood.affection > 45.0 && self.stage() == Stage::Fine;
        self.d.tail = if self.body.gait == Gait::Run { TailMode::Posture } else if happy { TailMode::Up } else { TailMode::Posture };
        if self.body.gait == Gait::Run {
            self.d.ears = EarMode::Back;
            self.d.arousal = 0.9;
        }
    }
}

/// Kinds of activity, for variety and for the frame rate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Rest,
    Nap,
    Groom,
    Stretch,
    Explore,
    Watch,
    WatchWork,
    Invite,
    Zoomies,
    Hunt,
    Sulk,
    Greet,
    Avoid,
    Poke,
    Chatter,
    Startle,
    Recover,
    Petted,
    Held,
    Eat,
    Play,
    Travel,
    Rake,
    EarScratch,
    Shake,
    Sneeze,
    NoseLick,
    TailChase,
    BunnyKick,
    RollInvite,
    Bunt,
    Fit,
    Bask,
    Peek,
    Yawn,
    SlowBlink,
    Mote,
    TailFlick,
    Knead,
    Wiggle,
    Doze,
    Tap,
    Scoot,
    /// Hopping into a cardboard box and sitting in it.
    InBox,
    /// Looks at another animal.
    Notice,
    /// Walks up to another animal.
    Approach,
    /// Touches noses with another animal.
    Nose,
    /// Looks the other way on purpose.
    Ignore,
    /// Hisses at another animal and backs off.
    Hiss,
    /// Goes into a cat house, rests, peeks out, comes out.
    House,
    /// Scratches the scratching post.
    Scratch,
    /// Climbs the levels of the tree and sits or sleeps up there.
    Perch,
    /// Joy when a cat scene appears.
    Happy,
    /// A long deep sleep.
    Sleep,
    /// Looks at a visiting hedgehog, goes over, sniffs it and pats it.
    Hedgehog,
    /// Stalks a visiting bird.
    Birdwatch,
    /// Watches another animal being played with, and wants a turn.
    Envy,
    /// Lies down next to a friend and sleeps (see `together`).
    NapTogether,
    /// Licks a friend, and is licked in turn.
    Allogroom,
    /// A play chase with a friend, taking turns.
    PlayChase,
    // With the things on the screen (see `interact`).
    /// Peeks down over a title bar.
    PeekOver,
    /// Hangs from a window's edge and pulls herself up.
    HangEdge,
    /// Slides down a window's side.
    SlideDown,
    /// Scratches a window frame.
    ScratchFrame,
    /// Pats at a close button (never clicks it).
    TapClose,
    /// Holds on while her window is dragged.
    Ride,
    /// Jumps off a window that moves too fast, and looks annoyed.
    HopOff,
    /// Stares after a window that was closed or maximised.
    Wonder,
    /// Sniffs a desktop icon.
    SniffIcon,
    /// Paws at a desktop icon.
    PawIcon,
    /// Sits on a desktop icon, sometimes dozes off there.
    SitIcon,
    /// Stalks a desktop icon and pounces on it.
    StalkIcon,
    /// Bats at the recycle bin.
    BatBin,
    /// Creeps up on the pointer and pounces.
    StalkPointer,
    /// Trots after the pointer.
    ChasePointer,
    /// Rubs her side along the pointer.
    RubPointer,
    /// Sits by the pointer waiting to be noticed, then turns away.
    AwaitPointer,
    /// Swipes at the pointer.
    Swat,
    // More small gestures (#10).
    /// Tilts her head at something, curious.
    HeadTilt,
    /// The tip of her tongue left out.
    Blep,
    /// Opens her mouth at the person without a sound.
    SilentMeow,
    /// The smelling face: head up, mouth a little open.
    Flehmen,
    /// Shakes a front paw.
    PawShake,
    /// Sits neatly with the tail round her paws.
    TailWrap,
    /// Watches a butterfly and bats at it.
    Butterfly,
    /// Sniffs a snail, pats it and shakes the wet off her paw.
    Snail,
    /// Watches a firefly at night and bats at it.
    Firefly,
    /// Watches a ladybird, creeps up and pats it.
    Ladybird,
    /// Sniffs a growing tree, or sits under it and looks up (#34).
    SniffTree,
}

pub const KINDS: usize = 89;

impl Kind {
    pub const ALL: [Kind; KINDS] = [
        Kind::Rest,
        Kind::Nap,
        Kind::Groom,
        Kind::Stretch,
        Kind::Explore,
        Kind::Watch,
        Kind::WatchWork,
        Kind::Invite,
        Kind::Zoomies,
        Kind::Hunt,
        Kind::Sulk,
        Kind::Greet,
        Kind::Avoid,
        Kind::Poke,
        Kind::Chatter,
        Kind::Startle,
        Kind::Recover,
        Kind::Petted,
        Kind::Held,
        Kind::Eat,
        Kind::Play,
        Kind::Travel,
        Kind::Rake,
        Kind::EarScratch,
        Kind::Shake,
        Kind::Sneeze,
        Kind::NoseLick,
        Kind::TailChase,
        Kind::BunnyKick,
        Kind::RollInvite,
        Kind::Bunt,
        Kind::Fit,
        Kind::Bask,
        Kind::Peek,
        Kind::Yawn,
        Kind::SlowBlink,
        Kind::Mote,
        Kind::TailFlick,
        Kind::Knead,
        Kind::Wiggle,
        Kind::Doze,
        Kind::Tap,
        Kind::Scoot,
        Kind::InBox,
        Kind::Notice,
        Kind::Approach,
        Kind::Nose,
        Kind::Ignore,
        Kind::Hiss,
        Kind::House,
        Kind::Scratch,
        Kind::Perch,
        Kind::Happy,
        Kind::Sleep,
        Kind::Hedgehog,
        Kind::Birdwatch,
        Kind::Envy,
        Kind::NapTogether,
        Kind::Allogroom,
        Kind::PlayChase,
        Kind::PeekOver,
        Kind::HangEdge,
        Kind::SlideDown,
        Kind::ScratchFrame,
        Kind::TapClose,
        Kind::Ride,
        Kind::HopOff,
        Kind::Wonder,
        Kind::SniffIcon,
        Kind::PawIcon,
        Kind::SitIcon,
        Kind::StalkIcon,
        Kind::BatBin,
        Kind::StalkPointer,
        Kind::ChasePointer,
        Kind::RubPointer,
        Kind::AwaitPointer,
        Kind::Swat,
        Kind::HeadTilt,
        Kind::Blep,
        Kind::SilentMeow,
        Kind::Flehmen,
        Kind::PawShake,
        Kind::TailWrap,
        Kind::Butterfly,
        Kind::Snail,
        Kind::Firefly,
        Kind::Ladybird,
        Kind::SniffTree,
    ];

    pub const GESTURES: [Kind; 27] = [
        Kind::Rake,
        Kind::EarScratch,
        Kind::Shake,
        Kind::Sneeze,
        Kind::NoseLick,
        Kind::TailChase,
        Kind::BunnyKick,
        Kind::RollInvite,
        Kind::Bunt,
        Kind::Fit,
        Kind::Bask,
        Kind::Peek,
        Kind::Yawn,
        Kind::SlowBlink,
        Kind::Mote,
        Kind::TailFlick,
        Kind::Knead,
        Kind::Wiggle,
        Kind::Doze,
        Kind::Tap,
        Kind::Scoot,
        Kind::HeadTilt,
        Kind::Blep,
        Kind::SilentMeow,
        Kind::Flehmen,
        Kind::PawShake,
        Kind::TailWrap,
    ];

    /// A short lowercase name (for settings, logs and the AI).
    pub fn name(self) -> &'static str {
        match self {
            Kind::Rest => "rest",
            Kind::Nap => "nap",
            Kind::Groom => "groom",
            Kind::Stretch => "stretch",
            Kind::Explore => "explore",
            Kind::Watch => "watch",
            Kind::WatchWork => "watchwork",
            Kind::Invite => "invite",
            Kind::Zoomies => "zoomies",
            Kind::Hunt => "hunt",
            Kind::Sulk => "sulk",
            Kind::Greet => "greet",
            Kind::Avoid => "avoid",
            Kind::Poke => "poke",
            Kind::Chatter => "chatter",
            Kind::Startle => "startle",
            Kind::Recover => "recover",
            Kind::Petted => "petted",
            Kind::Held => "held",
            Kind::Eat => "eat",
            Kind::Play => "play",
            Kind::Travel => "travel",
            Kind::Rake => "rake",
            Kind::EarScratch => "earscratch",
            Kind::Shake => "shake",
            Kind::Sneeze => "sneeze",
            Kind::NoseLick => "noselick",
            Kind::TailChase => "tailchase",
            Kind::BunnyKick => "bunnykick",
            Kind::RollInvite => "rollinvite",
            Kind::Bunt => "bunt",
            Kind::Fit => "fit",
            Kind::Bask => "bask",
            Kind::Peek => "peek",
            Kind::Yawn => "yawn",
            Kind::SlowBlink => "slowblink",
            Kind::Mote => "mote",
            Kind::TailFlick => "tailflick",
            Kind::Knead => "knead",
            Kind::Wiggle => "wiggle",
            Kind::Doze => "doze",
            Kind::Tap => "tap",
            Kind::Scoot => "scoot",
            Kind::InBox => "box",
            Kind::Notice => "notice",
            Kind::Approach => "approach",
            Kind::Nose => "nose",
            Kind::Ignore => "ignore",
            Kind::Hiss => "hiss",
            Kind::House => "house",
            Kind::Scratch => "scratch",
            Kind::Perch => "perch",
            Kind::Happy => "happy",
            Kind::Sleep => "sleep",
            Kind::Hedgehog => "hedgehog",
            Kind::Birdwatch => "birdwatch",
            Kind::Envy => "envy",
            Kind::NapTogether => "naptogether",
            Kind::Allogroom => "allogroom",
            Kind::PlayChase => "playchase",
            Kind::PeekOver => "peekover",
            Kind::HangEdge => "hangedge",
            Kind::SlideDown => "slidedown",
            Kind::ScratchFrame => "scratchframe",
            Kind::TapClose => "tapclose",
            Kind::Ride => "ride",
            Kind::HopOff => "hopoff",
            Kind::Wonder => "wonder",
            Kind::SniffIcon => "snifficon",
            Kind::PawIcon => "pawicon",
            Kind::SitIcon => "siticon",
            Kind::StalkIcon => "stalkicon",
            Kind::BatBin => "batbin",
            Kind::StalkPointer => "stalkpointer",
            Kind::ChasePointer => "chasepointer",
            Kind::RubPointer => "rubpointer",
            Kind::AwaitPointer => "awaitpointer",
            Kind::Swat => "swat",
            Kind::HeadTilt => "headtilt",
            Kind::Blep => "blep",
            Kind::SilentMeow => "silentmeow",
            Kind::Flehmen => "flehmen",
            Kind::PawShake => "pawshake",
            Kind::TailWrap => "tailwrap",
            Kind::Butterfly => "butterfly",
            Kind::Snail => "snail",
            Kind::Firefly => "firefly",
            Kind::Ladybird => "ladybird",
            Kind::SniffTree => "snifftree",
        }
    }

    pub fn from_name(s: &str) -> Option<Kind> {
        Kind::ALL.iter().copied().find(|k| k.name() == s.trim().to_lowercase())
    }
}

pub trait Act {
    fn kind(&self) -> Kind;
    /// Advance one frame; `false` when finished.
    fn update(&mut self, c: &mut Ctx) -> bool;
    /// May the brain replace it with something better?
    fn calm(&self) -> bool {
        true
    }
    fn asleep(&self) -> bool {
        false
    }
    /// Something wants her attention. A deep sleeper wakes up gradually and only then does
    /// `next` (which she takes); `false` means she was not asleep and `next` is untouched.
    fn rouse(&mut self, _why: Rouse, _next: &mut Option<Box<dyn Act>>) -> bool {
        false
    }
    /// Stroking does not turn into petting yet.
    fn ignores_stroke(&self) -> bool {
        false
    }
}

/// A set of random numbers for one instance of a posture.
pub type Var = [f32; 8];

pub fn var(rng: &mut Rng) -> Var {
    let mut v = [0.0; 8];
    for x in v.iter_mut() {
        *x = rng.range(-1.0, 1.0);
    }
    v
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rest {
    Sit,
    SitLazy,
    Loaf,
    Sphinx,
    Stand,
    Side,
    Curl,
    Belly,
}

/// A resting posture with its individual variation.
pub fn posture(kind: Rest, v: &Var) -> Pose {
    let mut p = match kind {
        Rest::Sit | Rest::SitLazy => Pose::sit(),
        Rest::Loaf => Pose::loaf(),
        Rest::Sphinx => Pose::sphinx(),
        Rest::Stand => Pose::stand(),
        Rest::Side => Pose::side(),
        Rest::Curl => Pose::curl(),
        Rest::Belly => Pose::belly_up(),
    };
    p.head_pitch += v[0] * 0.1;
    p.head_roll += v[1] * 0.12;
    p.head_yaw += v[2] * 0.15;
    p.tail_curve += v[3] * 0.03;
    p.tail_tip += v[4] * 0.2;
    p.neck.x += v[5] * 0.5;
    p.arch += v[6] * 0.4;
    match kind {
        Rest::Sit => {
            p.feet[FL].x += v[7] * 1.2;
            p.feet[FR].x -= v[7] * 0.8;
            p.tail_lift += v[3] * 0.1;
        }
        Rest::SitLazy => {
            // Weight on one hip, a hind leg out to the side.
            p.roll = 0.22;
            p.bend = 0.1;
            p.hip.y -= 1.0;
            p.feet[HR] = v3(4.0, 1.6, 7.5);
            p.foot_angle[HR] = 1.5;
            p.shoulder.y -= 1.0;
        }
        Rest::Stand => {
            p.feet[FL].x += v[7] * 2.5;
            p.feet[HR].x -= v[7] * 2.0;
            p.tail_lift += 0.2 + v[3] * 0.2;
        }
        Rest::Loaf | Rest::Sphinx => {
            p.paw_curl[FL] += v[7] * 0.3;
        }
        _ => {}
    }
    if v[7] > 0.0 && matches!(kind, Rest::Curl | Rest::Side | Rest::Belly | Rest::Sit | Rest::Loaf | Rest::SitLazy) {
        p = p.mirrored();
    }
    p
}

fn wait(rng: &mut Rng, mean: f32) -> f32 {
    -(1.0 - rng.f()).max(1e-6).ln() * mean
}

// ---- resting in place ----------------------------------------------------------------------

pub struct RestAct {
    pub kind: Rest,
    v: Var,
    t: f32,
    len: f32,
    face: f32,
    side: f32,
    blink_cd: f32,
    changed: bool,
    started: bool,
}

impl RestAct {
    pub fn new(rng: &mut Rng, kind: Rest, len: f32) -> RestAct {
        let face = if rng.chance(0.38) { 1.0 } else { 0.0 };
        RestAct { kind, v: var(rng), t: 0.0, len, face, side: rng.range(-0.5, 0.5), blink_cd: 10.0, changed: false, started: false }
    }

    pub fn pick(rng: &mut Rng, needs: &Needs) -> Rest {
        let tired = 1.0 - needs.energy;
        let w = [3.0, 0.8 + tired, 2.5 + tired * 2.0, 0.8, 0.6 * needs.energy, 0.6 + tired, 0.0, 0.0];
        [Rest::Sit, Rest::SitLazy, Rest::Loaf, Rest::Sphinx, Rest::Stand, Rest::Side, Rest::Curl, Rest::Belly][rng.weighted(&w)]
    }
}

impl Act for RestAct {
    fn kind(&self) -> Kind {
        Kind::Rest
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        if !self.started {
            self.started = true;
            c.body.stop();
            if self.face > 0.0 {
                c.body.face_viewer(1.0, self.side);
            }
        }
        self.t += c.dt;
        // Halfway, a sitting cat often lies down.
        if !self.changed && self.t > self.len * 0.5 && matches!(self.kind, Rest::Sit | Rest::Stand) && c.rng.chance(0.004) {
            self.changed = true;
            self.kind = if c.rng.chance(0.6) { Rest::Loaf } else { Rest::Sphinx };
        }
        c.d.pose = posture(self.kind, &self.v);
        let tired = 1.0 - c.needs.energy;
        let drowsy = clamp01(self.t / self.len.max(1.0) * tired * 1.6 + tired * 0.3 - 0.2);
        c.d.lids = 1.0 - drowsy * 0.6;
        c.d.breath = 24.0 - drowsy * 4.0;
        // The pointer moving nearby catches her eye.
        if c.s.cursor_speed > 25.0 && c.s.cursor_dist < 180.0 {
            c.look_screen(c.s.cursor, 0.75);
            c.d.ears = EarMode::Forward;
            c.d.lids = c.d.lids.max(0.9);
            c.d.arousal = clamp01(0.3 + c.s.cursor_speed / 400.0 * c.needs.play);
            if c.needs.play > 0.6 {
                c.d.tail = TailMode::Twitch;
            }
        } else if c.s.cursor_dist < 60.0 && c.s.cursor_still < 4.0 {
            c.look_screen(c.s.cursor, 0.5);
        }
        // A loving slow blink at someone she likes.
        self.blink_cd -= c.dt;
        if self.blink_cd <= 0.0 {
            self.blink_cd = wait(c.rng, 25.0);
            if c.mood.affection > 55.0 && c.s.cursor_dist < 120.0 && c.s.user != User::Working && c.stage() == Stage::Fine {
                c.look_viewer(0.6);
                c.anim.slow_blink();
            }
        }
        self.t < self.len
    }
}

// ---- going somewhere first ------------------------------------------------------------------

pub struct Travel {
    goal: Goal,
    gait: Gait,
    then: Option<Box<dyn Act>>,
    started: bool,
    t: f32,
    pace: f32,
}

impl Travel {
    pub fn new(goal: Goal, gait: Gait, then: Box<dyn Act>) -> Travel {
        Travel { goal, gait, then: Some(then), started: false, t: 0.0, pace: 0.0 }
    }
    pub fn pace(mut self, p: f32) -> Travel {
        self.pace = p;
        self
    }
}

impl Act for Travel {
    fn kind(&self) -> Kind {
        self.then.as_ref().map(|t| t.kind()).unwrap_or(Kind::Travel)
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        self.t += c.dt;
        if !self.started {
            self.started = true;
            c.body.pace = self.pace;
            if !c.body.go(c.w, c.g, self.goal, self.gait) {
                c.body.pace = 0.0;
                return false;
            }
        }
        c.walking();
        if c.body.arrived || (!c.body.busy_moving() && c.body.on_ground()) {
            c.body.arrived = false;
            c.body.pace = 0.0;
            c.out.next = self.then.take();
            return false;
        }
        if c.body.stuck || self.t > 120.0 {
            c.body.pace = 0.0;
            c.body.stop();
            return false;
        }
        true
    }
}

// ---- sleeping ------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum NapStage {
    Circle,
    Knead,
    Settle,
    Sleep,
    Stir,
    Wake,
}

pub struct Nap {
    stage: NapStage,
    t: f32,
    len: f32,
    turns: u32,
    kind: Rest,
    v: Var,
    slept: f32,
    target_sleep: f32,
    next_shift: f32,
    knead_paw: f32,
}

impl Nap {
    pub fn new(rng: &mut Rng, needs: &Needs, me: &Personality, mood: &Mood) -> Nap {
        let tired = 1.0 - needs.energy;
        let mut w = [0.0, 0.0, 0.8, 0.5, 0.0, 1.6, 2.2, 0.0];
        if mood.affection > 65.0 {
            w[7] = 0.35;
        }
        let kind = [Rest::Sit, Rest::SitLazy, Rest::Loaf, Rest::Sphinx, Rest::Stand, Rest::Side, Rest::Curl, Rest::Belly][rng.weighted(&w)];
        Nap {
            stage: NapStage::Circle,
            t: 0.0,
            len: 0.0,
            turns: rng.below(3) as u32,
            kind,
            v: var(rng),
            slept: 0.0,
            target_sleep: (6.0 + tired * 40.0) * 60.0 * rng.around(1.0, 0.35),
            next_shift: rng.range(240.0, 900.0),
            knead_paw: if rng.chance(0.25 + me.cuddly * 0.4) { 1.0 } else { 0.0 },
        }
    }
}

impl Act for Nap {
    fn kind(&self) -> Kind {
        Kind::Nap
    }
    fn asleep(&self) -> bool {
        matches!(self.stage, NapStage::Sleep | NapStage::Stir)
    }
    fn calm(&self) -> bool {
        matches!(self.stage, NapStage::Wake)
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        self.t += c.dt;
        match self.stage {
            NapStage::Circle => {
                // Turn round on the spot a couple of times before lying down.
                c.d.pose = Pose::stand();
                c.d.pose.neck = v2(9.0, 6.0);
                c.d.pose.head_pitch = -0.4;
                c.d.speed = 12.0;
                if self.t > 0.9 {
                    if self.turns == 0 {
                        self.stage = if self.knead_paw > 0.0 { NapStage::Knead } else { NapStage::Settle };
                        self.t = 0.0;
                        self.len = c.rng.range(4.0, 10.0);
                    } else {
                        self.turns -= 1;
                        self.t = 0.0;
                        let d = -c.body.dir;
                        let via = c.rng.chance(0.6);
                        c.body.turn(d, via);
                    }
                }
            }
            NapStage::Knead => {
                // Kneading: the front paws press in turn, eyes half shut, maybe a purr.
                let p = Pose::kneading(self.t * TAU * 1.1);
                c.d.pose = p;
                c.d.lids = 0.35;
                c.d.direct_legs = true;
                c.d.tail = TailMode::Posture;
                c.out.purr = c.out.purr.max(0.5);
                if self.t > self.len {
                    self.stage = NapStage::Settle;
                    self.t = 0.0;
                }
            }
            NapStage::Settle => {
                c.d.pose = posture(Rest::Loaf, &self.v);
                c.d.lids = 0.55 - self.t * 0.05;
                c.d.breath = 20.0;
                if self.t > 4.0 {
                    if c.rng.chance(0.5) {
                        c.anim.yawn();
                    }
                    self.stage = NapStage::Sleep;
                    self.t = 0.0;
                }
            }
            NapStage::Sleep | NapStage::Stir => {
                self.slept += c.dt;
                c.d.pose = posture(self.kind, &self.v);
                c.d.lids = 0.0;
                c.d.asleep = true;
                c.d.breath = 17.0 + 3.0 * wander(self.slept * 0.01, 77);
                c.d.ears = EarMode::Posture;
                c.d.settle = 2.0;
                c.d.arousal = 0.0;
                c.d.pose.ears = [Ear { turn: 0.5, flat: 0.15, tilt: -0.1 }; 2];
                if self.stage == NapStage::Stir {
                    // Lift the head, blink at the world, shift, settle again.
                    let k = (self.t / 5.0).min(1.0);
                    let up = (k * PI).sin();
                    c.d.pose.neck.y += up * 4.0;
                    c.d.pose.head_pitch += up * 0.6;
                    c.d.lids = up * 0.45;
                    c.d.asleep = false;
                    if self.t > 5.0 {
                        self.stage = NapStage::Sleep;
                        self.t = 0.0;
                    }
                }
                self.next_shift -= c.dt;
                if self.next_shift < 0.0 && self.stage == NapStage::Sleep {
                    self.next_shift = c.rng.range(300.0, 1200.0);
                    self.stage = NapStage::Stir;
                    self.t = 0.0;
                    // Another way to lie.
                    let options = [Rest::Curl, Rest::Side, Rest::Loaf, Rest::Sphinx];
                    self.kind = *c.rng.pick(&options);
                    self.v = var(c.rng);
                }
                if self.slept > self.target_sleep || c.needs.energy > 0.97 {
                    self.stage = NapStage::Wake;
                    self.t = 0.0;
                }
            }
            NapStage::Wake => {
                c.d.pose = posture(Rest::Loaf, &self.v);
                c.d.lids = smooth01(self.t / 3.0) * 0.9;
                if self.t > 0.8 && self.t - c.dt <= 0.8 {
                    c.anim.yawn();
                    if c.rng.chance(0.3) {
                        c.say(Call::Trill, false);
                    }
                }
                if self.t > 4.0 {
                    if c.rng.chance(0.7) {
                        c.out.next = Some(Box::new(Stretch::new(c.rng)));
                    } else {
                        c.out.next = Some(Box::new(Groom::new(c.rng, 1)));
                    }
                    return false;
                }
            }
        }
        true
    }
}

// ---- grooming ------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Bout {
    Face,
    Paw,
    Chest,
    Flank,
    Leg,
    Scratch,
}

pub struct Groom {
    bouts: Vec<(Bout, f32, f32)>,
    i: usize,
    t: f32,
    rate: f32,
}

impl Groom {
    pub fn new(rng: &mut Rng, min: usize) -> Groom {
        let n = min.max(1) + rng.below(3);
        let all = [Bout::Face, Bout::Paw, Bout::Chest, Bout::Flank, Bout::Leg, Bout::Scratch];
        let w = [3.0, 2.0, 1.5, 1.5, 1.0, 0.8];
        let mut bouts = Vec::new();
        for _ in 0..n {
            let b = all[rng.weighted(&w)];
            if bouts.last().is_some_and(|l: &(Bout, f32, f32)| l.0 == b) {
                continue;
            }
            bouts.push((b, rng.range(3.5, 10.0), rng.sign()));
        }
        Groom { bouts, i: 0, t: 0.0, rate: rng.around(3.4, 0.12) }
    }

    pub fn only(b: Bout, len: f32, side: f32) -> Groom {
        Groom { bouts: vec![(b, len, side)], i: 0, t: 0.0, rate: 3.3 }
    }
}

/// Licking motion: tongue out and head bob at `rate`.
pub(crate) fn lick(p: &mut Pose, t: f32, rate: f32) {
    let ph = (t * TAU * rate).sin();
    p.tongue = (ph * 0.5 + 0.5).powf(1.5);
    p.mouth = 0.12 + 0.1 * ph.max(0.0);
    p.head_pitch += ph * 0.07;
    p.neck.x += ph * 0.25;
}

impl Act for Groom {
    fn kind(&self) -> Kind {
        Kind::Groom
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        let Some(&(bout, len, side)) = self.bouts.get(self.i) else {
            c.needs.groom = (c.needs.groom - 0.5).max(0.0);
            return false;
        };
        if self.t == 0.0 {
            c.body.stop();
        }
        self.t += c.dt;
        let t = self.t;
        let sit = Pose::sit();
        let mut p = sit;
        c.d.direct_head = true;
        c.d.lids = 0.45;
        c.d.ears = EarMode::Posture;
        let s = side; // −1 left, +1 right
        let (paw, hind) = if s < 0.0 { (FL, HL) } else { (FR, HR) };
        match bout {
            Bout::Face | Bout::Paw => {
                // Lick the paw a few times, then wipe it over the face and behind the ear.
                let cyc = if bout == Bout::Face { 2.6 } else { 1e9 };
                let k = (t % cyc) / cyc;
                let licking = k < 0.55;
                p.feet[paw] = v3(12.0, 22.0, 1.2 * s);
                p.foot_angle[paw] = 2.2;
                p.paw_curl[paw] = 1.3;
                p.neck = v2(5.6, 8.0);
                p.head_pitch = -0.35;
                if licking {
                    lick(&mut p, t, self.rate);
                } else {
                    let w = (k - 0.55) / 0.45;
                    let arc = (w * PI).sin();
                    p.feet[paw] = v3(12.5 - w * 3.0, 23.0 + arc * 7.0, (1.5 + arc * 1.2) * s);
                    p.head_pitch = -0.55 - arc * 0.2;
                    p.head_roll = 0.45 * s * arc;
                    p.head_yaw = 0.25 * s;
                    p.ears[if s < 0.0 { 0 } else { 1 }].flat = 0.5 * arc;
                    c.d.lids = 0.1;
                }
                c.d.direct_legs = true;
            }
            Bout::Chest => {
                p.neck = v2(3.5, 3.5);
                p.head_pitch = -1.05;
                p.head_yaw = 0.15 * s;
                lick(&mut p, t, self.rate);
            }
            Bout::Flank => {
                p = Pose::loaf();
                p.bend = 0.35 * -s;
                p.neck = v2(1.5, 7.0);
                p.head_yaw = 1.9 * s;
                p.head_pitch = -0.45;
                p.head_roll = 0.3 * s;
                lick(&mut p, t, self.rate * 0.9);
            }
            Bout::Leg => {
                p = Pose::groom_leg();
                if s < 0.0 {
                    p = p.mirrored();
                }
                lick(&mut p, t, self.rate);
            }
            Bout::Scratch => {
                // A hind paw scratching behind the ear, fast.
                let ph = (t * TAU * 6.5).sin();
                p.feet[hind] = v3(6.0 + ph * 1.2, 21.0 + ph * 1.5, 6.5 * s);
                p.foot_angle[hind] = 1.0;
                p.paw_curl[hind] = 0.8;
                p.hip.y -= 1.0;
                p.roll = -0.15 * s;
                p.neck = v2(4.0, 7.0);
                p.head_roll = -0.55 * s;
                p.head_pitch = -0.25;
                p.head_yaw = -0.2 * s;
                p.ears[if s < 0.0 { 0 } else { 1 }].flat = 0.6;
                c.d.lids = 0.15;
                c.d.direct_legs = true;
            }
        }
        c.d.pose = p;
        if t > len {
            self.i += 1;
            self.t = 0.0;
        }
        true
    }
}

// ---- stretching ------------------------------------------------------------------------------

pub struct Stretch {
    seq: Vec<(u8, f32)>,
    i: usize,
    t: f32,
}

impl Stretch {
    pub fn new(rng: &mut Rng) -> Stretch {
        let mut seq = vec![(0u8, rng.range(2.4, 4.2))];
        if rng.chance(0.6) {
            let first = if rng.chance(0.5) { 1u8 } else { 2 };
            seq.push((first, rng.range(1.2, 2.0)));
            if rng.chance(0.5) {
                seq.push((3 - first, rng.range(1.0, 1.8)));
            }
        }
        if rng.chance(0.3) {
            seq.insert(0, (1 + rng.below(2) as u8, rng.range(1.0, 1.6)));
        }
        Stretch { seq, i: 0, t: 0.0 }
    }
}

impl Act for Stretch {
    fn kind(&self) -> Kind {
        Kind::Stretch
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        let Some(&(k, len)) = self.seq.get(self.i) else { return false };
        if self.t == 0.0 {
            c.body.stop();
            if k == 0 && c.rng.chance(0.45) {
                c.anim.yawn();
            }
        }
        self.t += c.dt;
        let hold = smooth01(self.t / 0.6) * smooth01((len - self.t) / 0.5);
        let target = match k {
            0 => Pose::stretch_front(),
            1 => Pose::stretch_back(),
            _ => Pose::stretch_back().mirrored(),
        };
        c.d.pose = Pose::stand().lerp(&target, hold);
        c.d.settle = 1.3;
        c.d.lids = 1.0 - hold * 0.7;
        if self.t > len {
            self.i += 1;
            self.t = 0.0;
        }
        true
    }
}

// ---- looking around a new place --------------------------------------------------------------

pub struct Sniff {
    t: f32,
    len: f32,
    look_over: bool,
}

impl Sniff {
    pub fn new(rng: &mut Rng) -> Sniff {
        Sniff { t: 0.0, len: rng.range(2.5, 6.0), look_over: rng.chance(0.4) }
    }
}

impl Act for Sniff {
    fn kind(&self) -> Kind {
        Kind::Explore
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        self.t += c.dt;
        let mut p = Pose::stand();
        let k = self.t / self.len;
        if k < 0.5 {
            // Nose to the ground, sniffing along.
            p.neck = v2(8.5, 0.5);
            p.head_pitch = -0.7;
            p.head_yaw = (self.t * 0.9).sin() * 0.25;
            p.whiskers = 0.6;
            p.ears = [Ear { turn: 0.0, flat: 0.0, tilt: 0.1 }; 2];
            c.d.pose = p;
            c.d.direct_head = (self.t * 6.0).sin() > 0.0;
        } else if self.look_over {
            // Peer down over the edge.
            p.neck = v2(10.5, 2.0);
            p.head_pitch = -0.9;
            p.shoulder.y -= 2.0;
            p.feet[FL].x += 2.0;
            p.feet[FR].x += 2.0;
            c.d.pose = p;
            c.d.ears = EarMode::Forward;
        } else {
            c.d.pose = p;
            c.d.look = Some(v3(60.0, 25.0 + 20.0 * (self.t * 0.7).sin(), 80.0 * (self.t * 0.45).cos()));
            c.d.ears = EarMode::Swivel;
        }
        c.needs.explore = (c.needs.explore - c.dt * 0.03).max(0.0);
        if self.t > self.len {
            let kind = RestAct::pick(c.rng, c.needs);
            let len = c.rng.range(8.0, 40.0);
            c.out.next = Some(Box::new(RestAct::new(c.rng, kind, len)));
            return false;
        }
        true
    }
}

// ---- watching the pointer or the person working ----------------------------------------------

pub struct Watch {
    t: f32,
    len: f32,
    kind: Rest,
    v: Var,
    work: bool,
    wiggle: f32,
}

impl Watch {
    pub fn new(rng: &mut Rng, work: bool) -> Watch {
        let kind = if work { *rng.pick(&[Rest::Loaf, Rest::Sit, Rest::Sphinx]) } else { *rng.pick(&[Rest::Sit, Rest::Loaf, Rest::Stand]) };
        Watch { t: 0.0, len: rng.range(15.0, if work { 120.0 } else { 45.0 }), kind, v: var(rng), work, wiggle: 0.0 }
    }
}

impl Act for Watch {
    fn kind(&self) -> Kind {
        if self.work {
            Kind::WatchWork
        } else {
            Kind::Watch
        }
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        if self.t == 0.0 {
            c.body.stop();
            let side = c.cursor_side();
            if side != c.body.dir {
                let via = c.rng.chance(0.7);
                c.body.turn(side, via);
            }
        }
        self.t += c.dt;
        c.d.pose = posture(self.kind, &self.v);
        let target = if self.work { c.w.foreground().map(|w| w.rect.center()).unwrap_or(c.s.cursor) } else { c.s.cursor };
        c.look_screen(target, 0.8);
        c.d.ears = if self.work { EarMode::Swivel } else { EarMode::Forward };
        c.d.arousal = if self.work { 0.2 } else { clamp01(0.3 + c.s.cursor_speed / 300.0) };
        if self.work {
            let tired = 1.0 - c.needs.energy;
            c.d.lids = 1.0 - clamp01(self.t / 60.0) * (0.3 + tired * 0.5);
        } else {
            c.d.tail = if c.needs.play > 0.5 { TailMode::Twitch } else { TailMode::Swish };
            // A playful cat wiggles her rear at a busy pointer, but stays put.
            if c.needs.play > 0.65 && c.s.cursor_speed > 60.0 && c.s.cursor_dist < 90.0 {
                self.wiggle = (self.wiggle + c.dt).min(3.0);
            } else {
                self.wiggle = (self.wiggle - c.dt).max(0.0);
            }
            if self.wiggle > 0.5 {
                let mut p = Pose::crouch();
                p.hip.x += (self.t * TAU * 3.0).sin() * 0.8;
                c.d.pose = p;
                c.d.tail = TailMode::Twitch;
            }
        }
        if !self.work && c.s.cursor_still > 6.0 {
            return false;
        }
        self.t < self.len
    }
}

// ---- inviting to play -------------------------------------------------------------------------

pub struct Invite {
    t: f32,
    len: f32,
    roll: bool,
    pub accepted: bool,
}

impl Invite {
    pub fn new(rng: &mut Rng, mood: &Mood) -> Invite {
        Invite { t: 0.0, len: rng.range(30.0, 55.0), roll: rng.chance(mood.affection / 150.0), accepted: false }
    }
}

impl Act for Invite {
    fn kind(&self) -> Kind {
        Kind::Invite
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        if self.t == 0.0 {
            c.body.stop();
            c.mood.last_invite = c.s.now;
            c.body.face_viewer(1.0, 0.35 * c.cursor_side());
        }
        self.t += c.dt;
        c.out.inviting = true;
        let rolling = self.roll && self.t > 8.0 && self.t < 15.0;
        c.d.pose = if rolling { Pose::belly_up() } else { Pose::sit() };
        if rolling {
            c.d.pose.head_roll += (self.t * 1.3).sin() * 0.3;
        }
        c.look_screen(c.s.cursor, 0.9);
        c.d.tail = TailMode::Up;
        c.d.ears = EarMode::Forward;
        c.d.arousal = 0.6;
        if (self.t % 12.0) < c.dt {
            c.anim.slow_blink();
        }
        if self.t > self.len {
            // Nobody came.
            c.mood.invite_ignored(c.sens);
            c.needs.attention = (c.needs.attention + 0.2).min(1.0);
            if c.stage() >= Stage::Miffed {
                c.say(Call::Hmpf, false);
            }
            let side = -c.cursor_side();
            c.body.turn(side, false);
            return false;
        }
        true
    }
}

// ---- zoomies ----------------------------------------------------------------------------------

pub struct Zoomies {
    dashes: u32,
    t: f32,
    pause: f32,
}

impl Zoomies {
    pub fn new(rng: &mut Rng) -> Zoomies {
        Zoomies { dashes: 3 + rng.below(5) as u32, t: 0.0, pause: 0.0 }
    }
}

impl Act for Zoomies {
    fn kind(&self) -> Kind {
        Kind::Zoomies
    }
    fn calm(&self) -> bool {
        false
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        self.t += c.dt;
        if self.pause > 0.0 {
            // A sudden freeze, eyes wide.
            self.pause -= c.dt;
            c.d.pose = Pose::crouch();
            c.d.arousal = 1.0;
            c.d.tail = TailMode::Twitch;
            c.d.pose.tail_puff = 0.4;
            return true;
        }
        if !c.body.busy_moving() {
            if self.dashes == 0 {
                c.needs.energy = (c.needs.energy - 0.08).max(0.0);
                c.needs.play = (c.needs.play - 0.25).max(0.0);
                c.out.next = Some(Box::new(Groom::new(c.rng, 1)));
                return false;
            }
            self.dashes -= 1;
            if c.rng.chance(0.3) {
                self.pause = c.rng.range(0.4, 1.2);
            }
            // Somewhere else, as far as possible, maybe up onto a window.
            if let Some(i) = c.body.platform(c.w) {
                let reach = c.g.reachable(c.w.platforms.len(), i);
                let opts: Vec<usize> = (0..c.w.platforms.len()).filter(|&j| reach[j] && (c.w.platforms[j].y - c.body.pos.y).abs() < 300.0 * c.scale()).collect();
                let j = if c.rng.chance(0.6) { i } else { *c.rng.pick(&opts) };
                let p = &c.w.platforms[j];
                let far = if c.body.pos.x - p.x0 > p.x1 - c.body.pos.x { p.x0 + 20.0 * c.scale() } else { p.x1 - 20.0 * c.scale() };
                let x = lerp(far, c.rng.range(p.x0, p.x1), 0.3);
                c.body.go(c.w, c.g, Goal { surface: p.surface, at: v2(x, p.y) }, Gait::Run);
            }
        }
        c.walking();
        c.d.ears = EarMode::Back;
        c.d.arousal = 1.0;
        c.d.pose.tail_puff = 0.3;
        c.d.tail = TailMode::Posture;
        c.out.lively = 1.0;
        true
    }
}

// ---- hunting nothing ---------------------------------------------------------------------------

pub struct Hunt {
    t: f32,
    spot: V2,
    stage: u8,
    wiggle: f32,
}

impl Hunt {
    pub fn new(rng: &mut Rng, body: &Body) -> Hunt {
        let s = body.scale.x;
        let spot = v2(body.pos.x + body.dir * rng.range(35.0, 80.0) * s, body.pos.y - rng.range(0.0, 3.0) * s);
        Hunt { t: 0.0, spot, stage: 0, wiggle: rng.range(0.8, 2.2) }
    }
}

impl Act for Hunt {
    fn kind(&self) -> Kind {
        Kind::Hunt
    }
    fn calm(&self) -> bool {
        self.stage == 0
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        self.t += c.dt;
        c.d.arousal = 0.9;
        match self.stage {
            0 => {
                // Something there! Stare.
                c.body.stop();
                c.d.pose = Pose::stand();
                c.look_screen(self.spot, 0.9);
                c.d.ears = EarMode::Forward;
                c.d.lids = 1.0;
                if self.t > 1.5 {
                    self.stage = 1;
                    self.t = 0.0;
                }
            }
            1 => {
                let mut p = Pose::crouch();
                p.hip.x += (self.t * TAU * 3.2).sin() * 0.9 * smooth01((self.t - 0.3) / 0.3);
                p.hip.y += 1.0;
                c.d.pose = p;
                c.d.tail = TailMode::Twitch;
                c.d.ears = EarMode::Forward;
                c.look_screen(self.spot, 0.9);
                if self.t > self.wiggle {
                    self.stage = 2;
                    self.t = 0.0;
                    if !c.body.pounce(c.w, self.spot) {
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
                // Look under the paws: nothing. Pretend nothing happened.
                let mut p = Pose::crouch();
                p.neck = v2(9.0, 1.0);
                p.head_pitch = -0.8;
                p.feet[FL].y += (self.t * 3.0).sin().max(0.0) * 4.0;
                c.d.pose = p;
                if self.t > 1.6 {
                    c.out.next = Some(Box::new(Groom::new(c.rng, 1)));
                    return false;
                }
            }
        }
        true
    }
}

// ---- being offended ----------------------------------------------------------------------------

pub struct Sulk {
    t: f32,
    len: f32,
    kind: Rest,
    v: Var,
    groom_next: f32,
}

impl Sulk {
    pub fn new(rng: &mut Rng) -> Sulk {
        Sulk { t: 0.0, len: rng.range(40.0, 120.0), kind: *rng.pick(&[Rest::Sit, Rest::Loaf]), v: var(rng), groom_next: rng.range(5.0, 20.0) }
    }
}

impl Act for Sulk {
    fn kind(&self) -> Kind {
        Kind::Sulk
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        self.t += c.dt;
        let stage = c.stage();
        // Back to the pointer (and, when really offended, to the viewer).
        let away = -c.cursor_side();
        if stage >= Stage::Offended {
            c.body.face_viewer(-1.0, 0.45 * away);
        } else if c.body.dir != away && c.body.on_ground() && !c.body.busy_moving() {
            c.body.turn(away, false);
        }
        c.d.pose = posture(self.kind, &self.v);
        c.d.ears = if stage >= Stage::Offended { EarMode::Back } else { EarMode::Side };
        c.d.tail = if stage >= Stage::Offended { TailMode::Swish } else { TailMode::Twitch };
        c.d.lids = 0.7;
        // A glance over the shoulder when the pointer comes close, then away again.
        if c.s.cursor_dist < 50.0 && (self.t % 7.0) < 1.2 {
            c.look_screen(c.s.cursor, 0.6);
        }
        self.groom_next -= c.dt;
        if stage >= Stage::Sulking && self.groom_next < 0.0 {
            // Demonstrative grooming.
            self.groom_next = c.rng.range(15.0, 40.0);
            c.out.next = Some(Box::new(Groom::new(c.rng, 1)));
            return false;
        }
        self.t < self.len
    }
}

// ---- greeting ----------------------------------------------------------------------------------

pub struct Greet {
    t: f32,
    rubs: u32,
}

impl Greet {
    pub fn new(rng: &mut Rng) -> Greet {
        Greet { t: 0.0, rubs: 2 + rng.below(3) as u32 }
    }
}

impl Act for Greet {
    fn kind(&self) -> Kind {
        Kind::Greet
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        if self.t == 0.0 {
            c.say(Call::Trill, false);
        }
        self.t += c.dt;
        // Rub against the pointer: walk past it, back and forth, tail high, head pressing.
        let s = c.scale();
        if !c.body.busy_moving() {
            if self.rubs == 0 {
                c.needs.attention = (c.needs.attention - 0.3).max(0.0);
                let len = c.rng.range(10.0, 30.0);
                c.out.next = Some(Box::new(RestAct::new(c.rng, Rest::Sit, len)));
                return false;
            }
            self.rubs -= 1;
            let side = if c.body.pos.x < c.s.cursor.x { 1.0 } else { -1.0 };
            let x = c.s.cursor.x + side * c.rng.range(14.0, 26.0) * s;
            if let Some(i) = c.body.platform(c.w) {
                let p = &c.w.platforms[i];
                c.body.walk_to(p.clamp(x), Gait::Walk);
            }
        }
        c.walking();
        c.d.tail = TailMode::Up;
        c.d.pose.head_roll = 0.35 * c.body.dir;
        c.d.pose.neck.y += 1.5;
        c.look_screen(c.s.cursor, 0.4);
        c.d.lids = 0.6;
        c.out.purr = 0.4;
        self.t < 30.0
    }
}

// ---- getting out of the way ----------------------------------------------------------------------

pub struct Avoid {
    t: f32,
    started: bool,
}

impl Avoid {
    pub fn new() -> Avoid {
        Avoid { t: 0.0, started: false }
    }
}

impl Default for Avoid {
    fn default() -> Self {
        Self::new()
    }
}

impl Act for Avoid {
    fn kind(&self) -> Kind {
        Kind::Avoid
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        self.t += c.dt;
        if !self.started {
            self.started = true;
            let s = c.scale();
            let Some(i) = c.body.platform(c.w) else { return false };
            let p = c.w.platforms[i].clone();
            let away = -c.cursor_side();
            let mut x = c.body.pos.x + away * c.rng.range(45.0, 90.0) * s;
            if x < p.x0 + 15.0 * s || x > p.x1 - 15.0 * s || p.busy {
                // Not enough room here: somewhere else, not busy.
                if let Some(goal) = pick_spot(c, Purpose::Calm) {
                    let len = c.rng.range(20.0, 60.0);
                    c.out.next = Some(Box::new(Travel::new(goal, Gait::Walk, Box::new(RestAct::new(c.rng, Rest::Loaf, len)))));
                    return false;
                }
                x = p.clamp(x);
            }
            c.body.walk_to(x, Gait::Walk);
        }
        c.walking();
        if c.body.arrived || !c.body.busy_moving() {
            c.body.arrived = false;
            let kind = RestAct::pick(c.rng, c.needs);
            let len = c.rng.range(15.0, 60.0);
            c.out.next = Some(Box::new(RestAct::new(c.rng, kind, len)));
            return false;
        }
        self.t < 20.0
    }
}

// ---- patting a window edge -------------------------------------------------------------------

pub struct Poke {
    t: f32,
    taps: u32,
    side: f32,
}

impl Poke {
    pub fn new(rng: &mut Rng, side: f32) -> Poke {
        Poke { t: 0.0, taps: 2 + rng.below(3) as u32, side }
    }
}

impl Act for Poke {
    fn kind(&self) -> Kind {
        Kind::Poke
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        if self.t == 0.0 {
            c.body.stop();
            if c.body.dir != self.side {
                c.body.turn(self.side, true);
            }
        }
        self.t += c.dt;
        let mut p = Pose::sit();
        let cycle = 0.9;
        let k = (self.t % cycle) / cycle;
        let reach = (k * PI).sin().powf(1.5);
        p.feet[FR] = v3(8.0 + reach * 10.0, 1.8 + reach * 9.0, 2.6);
        p.foot_angle[FR] = 0.3 + reach * 1.2;
        p.paw_curl[FR] = reach * 0.6;
        p.neck = v2(6.0, 9.0);
        p.head_pitch = -0.1;
        c.d.pose = p;
        c.d.direct_legs = true;
        c.d.ears = EarMode::Forward;
        c.d.look = Some(v3(30.0, 10.0, 0.0));
        if self.t > cycle * self.taps as f32 + 1.0 {
            return false;
        }
        true
    }
}

// ---- chattering at a fast pointer --------------------------------------------------------------

pub struct Chatter {
    t: f32,
    len: f32,
}

impl Chatter {
    pub fn new(rng: &mut Rng) -> Chatter {
        Chatter { t: 0.0, len: rng.range(2.5, 4.5) }
    }
}

impl Act for Chatter {
    fn kind(&self) -> Kind {
        Kind::Chatter
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        if self.t == 0.0 {
            c.body.stop();
            c.say(Call::Chatter, false);
        }
        self.t += c.dt;
        let mut p = Pose::sit();
        p.mouth = 0.15 + 0.15 * (self.t * TAU * 8.0).sin();
        p.whiskers = 0.8;
        c.d.pose = p;
        c.d.direct_head = true;
        c.look_screen(c.s.cursor, 0.9);
        c.d.ears = EarMode::Forward;
        c.d.tail = TailMode::Twitch;
        c.d.arousal = 0.9;
        self.t < self.len
    }
}

// ---- after a fright ----------------------------------------------------------------------------

pub struct Startle {
    t: f32,
    len: f32,
}

impl Startle {
    pub fn new(rng: &mut Rng) -> Startle {
        Startle { t: 0.0, len: rng.range(0.7, 1.6) }
    }
}

impl Act for Startle {
    fn kind(&self) -> Kind {
        Kind::Startle
    }
    fn calm(&self) -> bool {
        false
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        if !c.body.on_ground() {
            c.d.ears = EarMode::Flat;
            c.d.arousal = 1.0;
            return true;
        }
        self.t += c.dt;
        let k = smooth01(1.0 - self.t / self.len);
        c.d.pose = Pose::stand().lerp(&Pose::scared(), k);
        c.d.settle = 0.4;
        c.d.ears = if k > 0.3 { EarMode::Flat } else { EarMode::Swivel };
        c.d.arousal = 1.0;
        c.d.look = Some(v3(50.0, 10.0, 60.0 * (self.t * 2.0).sin()));
        if self.t > self.len + 1.5 {
            c.out.next = Some(Box::new(Recover::new(c.rng)));
            return false;
        }
        true
    }
}

/// Shake it off and groom (displacement grooming after something unsettling).
pub struct Recover {
    t: f32,
}

impl Recover {
    pub fn new(_rng: &mut Rng) -> Recover {
        Recover { t: 0.0 }
    }
}

impl Act for Recover {
    fn kind(&self) -> Kind {
        Kind::Recover
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        self.t += c.dt;
        let mut p = Pose::stand();
        if self.t < 0.7 {
            // The shake: head and body, fast.
            let sh = (self.t * TAU * 7.0).sin() * (1.0 - self.t / 0.7);
            p.head_roll = sh * 0.6;
            p.head_yaw = sh * 0.3;
            p.bend = sh * 0.06;
            p.ears[0].turn += sh.abs();
            p.ears[1].turn += sh.abs();
            c.d.direct_head = true;
        }
        c.d.pose = p;
        if self.t > 1.0 {
            c.needs.groom = (c.needs.groom + 0.3).min(1.0);
            c.out.next = Some(Box::new(Groom::new(c.rng, 1)));
            return false;
        }
        true
    }
}

// ---- choosing places ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Purpose {
    Nap,
    Calm,
    Explore,
    NearCursor,
    Far,
}

/// A good spot for something, or `None`.
pub fn pick_spot(c: &mut Ctx, why: Purpose) -> Option<Goal> {
    let here = c.body.platform(c.w)?;
    let reach = c.g.reachable(c.w.platforms.len(), here);
    let mut cands: Vec<(f32, Goal)> = Vec::new();
    let fg = c.w.foreground().map(|w| w.rect);
    for (i, p) in c.w.platforms.iter().enumerate() {
        if !reach[i] {
            continue;
        }
        let s = c.w.desk.monitors.get(p.monitor).map(|m| m.scale).unwrap_or(2.4);
        let inset = if matches!(p.surface, Surface::Ui(_)) { 5.0 * s } else { 22.0 * s };
        if p.width() < inset * 2.0 + 10.0 {
            continue;
        }
        let mon = &c.w.desk.monitors[p.monitor];
        let xs = [p.x0 + inset, p.x1 - inset, c.rng.range(p.x0 + inset, p.x1 - inset), c.rng.range(p.x0 + inset, p.x1 - inset)];
        for x in xs {
            let at = v2(x, p.y);
            let dist = (at - c.body.pos).len() / s;
            let to_cursor = (at - c.s.cursor).len() / s;
            let corner = 1.0 - clamp01(((x - mon.rect.l).min(mon.rect.r - x)) / (250.0 * s));
            let mut score = c.rng.range(0.0, 0.35);
            let is_floor = p.surface == Surface::Floor;
            // Never over the active window's content while someone works.
            let over_work = fg.is_some_and(|r| x > r.l && x < r.r && p.y > r.t - 40.0 * s && p.y < r.b + 5.0);
            if p.busy || (over_work && c.s.user == User::Working) {
                score -= 1.5;
            }
            match why {
                Purpose::Nap => {
                    score += if is_floor { 0.4 + corner * 0.5 } else { (p.still / 1200.0).min(0.7) };
                    score -= dist / 900.0;
                    score += (c.mood.affection / 100.0) * 0.4 * (1.0 - clamp01(to_cursor / 300.0));
                }
                Purpose::Calm => {
                    score += corner * 0.4 + if is_floor { 0.3 } else { 0.1 };
                    score -= dist / 400.0;
                    score += clamp01(to_cursor / 150.0) * 0.3;
                }
                Purpose::Explore => {
                    score += if is_floor { 0.0 } else { 0.35 };
                    if matches!(p.surface, Surface::Ui(_)) {
                        score += 0.2;
                    }
                    score += clamp01(dist / 300.0) * 0.5;
                    if p.monitor != c.w.monitor_at(c.body.pos).unwrap_or(0) {
                        score += 0.4;
                    }
                    if p.still < 60.0 && !is_floor {
                        score += 0.3;
                    }
                }
                Purpose::NearCursor => {
                    let below = c.s.cursor.y <= p.y + 5.0;
                    let dx = (x - c.s.cursor.x).abs() / s;
                    score += if below { 0.5 } else { -0.3 };
                    score -= (dx - 35.0).abs() / 100.0;
                    score -= (p.y - c.s.cursor.y).abs() / s / 300.0;
                }
                Purpose::Far => {
                    score += clamp01(to_cursor / 600.0) * 1.2 + corner * 0.3;
                    if p.monitor != c.w.monitor_at(c.s.cursor).unwrap_or(0) {
                        score += 0.6;
                    }
                }
            }
            cands.push((score, Goal { surface: p.surface, at }));
        }
    }
    cands.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(core::cmp::Ordering::Equal));
    cands.truncate(3);
    if cands.is_empty() {
        return None;
    }
    let w: Vec<f32> = cands.iter().map(|c| (c.0 + 2.0).max(0.01).powi(4)).collect();
    let i = c.rng.weighted(&w);
    Some(cands[i].1)
}

// ---- the brain -----------------------------------------------------------------------------------

pub struct Brain {
    pub act: Box<dyn Act>,
    /// An activity to start next frame (requested from outside).
    pub want: Option<Kind>,
    last: [f64; KINDS],
    think: f32,
    /// Outside weights on each activity's score (1 = none): how an AI, if switched on, colours
    /// her day. It only shifts preferences; what she does stays her own decision.
    pub bias: [f32; KINDS],
    /// Seconds she still stays put before she sets off on her own again.
    stay: f32,
    /// She is on the move.
    moving: bool,
}

/// How long she stays put after going somewhere, before she sets off again by herself.
pub fn stay_put(me: &Personality) -> f32 {
    480.0 / me.activity.max(0.2).powf(1.4)
}

/// Activities that answer something going on around or inside her.
fn reacts(k: Kind) -> bool {
    use Kind::*;
    matches!(k, Nap | Watch | WatchWork | Invite | Sulk | Greet | Chatter | Notice | Approach | Nose | Ignore | Hiss | Envy | NapTogether | Allogroom | PlayChase | Hedgehog | Birdwatch | Butterfly | Snail | Firefly | Ladybird | TailFlick | Peek | SlowBlink | Bunt | RollInvite | InBox | Swat)
}

/// Activities that take her somewhere (or pounce) for no particular reason: not chosen while
/// she stays put. (The furniture of a cat scene has its own long pauses.)
fn sets_off(k: Kind) -> bool {
    matches!(k, Kind::Explore | Kind::Zoomies | Kind::Poke | Kind::Hunt) || crate::interact::walks(k)
}

fn kind_index(k: Kind) -> usize {
    k as usize
}

impl Brain {
    pub fn new(rng: &mut Rng) -> Brain {
        Brain { act: Box::new(RestAct::new(rng, Rest::Sit, 5.0)), want: None, last: [-1e9; KINDS], think: 1.0, bias: [1.0; KINDS], stay: 0.0, moving: false }
    }

    /// She has just appeared: look around a while before the first trip, and no deep sleep in
    /// the first half hour.
    pub fn arrived_at(&mut self, now: f64, me: &Personality) {
        self.stay = stay_put(me) * 0.3;
        self.last[kind_index(Kind::Sleep)] = now - sleep_gap(me) as f64 + 1800.0;
    }

    /// A new character was chosen: it counts at once, not after the old one's pause.
    pub fn new_character(&mut self, me: &Personality) {
        self.stay = self.stay.min(stay_put(me));
    }

    /// Is she staying put for now?
    pub fn staying(&self) -> bool {
        self.stay > 0.0
    }

    pub fn since(&self, k: Kind, now: f64) -> f32 {
        (now - self.last[kind_index(k)]) as f32
    }

    /// Pretend she did `k` at `now` (for tests).
    #[cfg(test)]
    pub(crate) fn mark(&mut self, k: Kind, now: f64) {
        self.last[kind_index(k)] = now;
    }

    /// Replace the current activity.
    pub fn set(&mut self, act: Box<dyn Act>, now: f64) {
        // The pause between two deep sleeps counts from waking up.
        if self.act.kind() == Kind::Sleep {
            self.last[kind_index(Kind::Sleep)] = now;
        }
        self.last[kind_index(act.kind())] = now;
        self.act = act;
        self.think = 1.0;
    }

    /// Run the current activity; choose a new one when it ends or something better comes up.
    pub fn update(&mut self, c: &mut Ctx) {
        if c.body.busy_moving() {
            if !self.moving {
                self.moving = true;
                self.stay = stay_put(c.me) * c.rng.range(0.7, 1.3);
            }
        } else {
            self.moving = false;
            self.stay = (self.stay - c.dt).max(0.0);
        }
        if let Some(k) = self.want.take() {
            if !(k == Kind::Sleep && self.act.kind() == Kind::Sleep) {
                let mut next = Some(self.make(c, k));
                if !self.act.rouse(Rouse::Called, &mut next) {
                    if let Some(a) = next {
                        self.set(a, c.s.now);
                    }
                }
            }
        }
        let alive = self.act.update(c);
        if let Some(next) = c.out.next.take() {
            self.set(next, c.s.now);
            return;
        }
        self.think -= c.dt;
        if !alive {
            let a = self.choose(c);
            self.set(a, c.s.now);
        } else if self.think <= 0.0 {
            self.think = c.rng.range(0.8, 1.6);
            if self.act.calm() && c.body.on_ground() && !c.body.busy_moving() {
                let cur = self.act.kind();
                // A rest hardly gets old when she chooses what to do next, but something
                // that happens can still get her out of one.
                let resting = cur == Kind::Rest;
                let (best, score) = self.best(c, resting);
                let holds = match cur {
                    // What she has begun with a window, an icon or the pointer she sees
                    // through: only something big gets her off it.
                    k if crate::interact::is_one(k) => 1.1,
                    _ => self.score_of(c, cur) * if resting { 0.55 } else { 1.0 },
                };
                // Only switch for something clearly more pressing.
                if best != cur && score > holds + 0.45 {
                    let a = self.make(c, best);
                    self.set(a, c.s.now);
                }
            }
        }
    }

    fn novelty(&self, k: Kind, now: f64) -> f32 {
        let since = (now - self.last[kind_index(k)]) as f32;
        1.0 - 0.6 * (-since / 600.0).exp()
    }

    /// Score of every activity she might start on her own.
    fn scores(&self, c: &Ctx) -> Vec<(Kind, f32)> {
        let n = &*c.needs;
        let me = c.me;
        let s = c.s;
        let day = day_activity(s.hour);
        let stage = c.stage();
        let now = s.now;
        let work = s.user == User::Working;
        let pause = s.user == User::Pause;
        let mut v = vec![
            (Kind::Rest, 0.55 + (1.0 - me.energy) * 0.3 + if work { 0.15 } else { 0.0 }),
            (Kind::Nap, (1.0 - n.energy) * 1.5 + (1.0 - day) * 0.35 + if s.user == User::Away { 0.3 } else { 0.0 } - 0.25),
            (Kind::Groom, n.groom * 1.1 + 0.05),
            (Kind::Stretch, if self.since(Kind::Stretch, now) > 1800.0 { 0.25 } else { 0.0 }),
            (Kind::Explore, n.explore * (0.5 + me.curious) * 0.9 + n.energy * 0.15 + if s.news.is_some() { 0.6 * me.curious } else { 0.0 }),
            (Kind::Watch, if s.cursor_speed > 30.0 && s.cursor_dist < 250.0 { 0.45 + n.play * 0.4 } else { 0.0 }),
            (Kind::WatchWork, if s.typing { 0.35 + n.attention * 0.4 } else { 0.0 }),
        ];
        // A long deep sleep, when she is not fresh any more and has been up for a while.
        if n.energy < tired_below(me) && self.since(Kind::Sleep, now) > sleep_gap(me) && stage < Stage::Offended && !c.mood.welcome {
            v.push((Kind::Sleep, (0.55 + me.sleep * 0.2 + (1.0 - n.energy) + (1.0 - day) * 0.3 + if s.user == User::Away { 0.3 } else { 0.0 }).max(0.0)));
        }
        // Inviting: in a pause, rarely (a playful cat more often), and not when offended.
        let invite_gap = 2.0 * 3600.0 / (0.5 + c.mood.affection / 100.0) / (0.4 + 3.0 * me.playful * me.playful) * if stage >= Stage::Miffed { 2.5 } else { 1.0 };
        if pause && s.idle > 8.0 && !s.typing && (now - c.mood.last_invite) as f32 > invite_gap && stage < Stage::Offended && n.energy > 0.3 {
            v.push((Kind::Invite, n.play * 1.1 + n.attention * 0.6 - 0.3));
        }
        if n.energy > 0.65 && n.play > 0.65 && day > 0.6 && self.since(Kind::Zoomies, now) > 4.0 * 3600.0 / me.activity.max(0.2) && !work {
            v.push((Kind::Zoomies, 0.5 + n.play * 0.5));
        }
        if n.play > 0.45 && self.since(Kind::Hunt, now) > 1500.0 && n.energy > 0.4 {
            v.push((Kind::Hunt, n.play * 0.45 * me.playful * 2.0));
        }
        if stage >= Stage::Miffed {
            v.push((Kind::Sulk, 0.45 + c.mood.hurt / 100.0));
        }
        if s.cursor_speed > 250.0 && s.cursor_dist > 120.0 && self.since(Kind::Chatter, now) > 1200.0 {
            v.push((Kind::Chatter, 0.55 * me.playful * 2.0));
        }
        if n.play > 0.75 && pause && self.since(Kind::Poke, now) > 7200.0 {
            v.push((Kind::Poke, 0.35));
        }
        if c.mood.welcome {
            v.push((Kind::Greet, 2.0));
        }
        v.extend(crate::social::urges(c, now));
        v.extend(crate::together::urges(c, &|k| self.since(k, now)));
        // A pang of envy is rare: once an hour at the most.
        v.retain(|(k, _)| *k != Kind::Envy || self.since(Kind::Envy, now) > 3600.0);
        v.extend(crate::critter::urges(c, &|k| self.since(k, now)));
        v.extend(crate::scene::urges(c, &|k| self.since(k, now)));
        v.extend(crate::interact::urges(c, &|k| self.since(k, now)));
        if c.body.on_ground() && !c.body.busy_moving() {
            let platform = c.body.platform(c.w).map(|i| &c.w.platforms[i]);
            let narrow = platform.is_some_and(|p| p.width() < 65.0 * c.scale());
            let ball = c.toys.iter().any(|t| t.kind == crate::toys::ToyKind::Ball && (t.pos - c.body.pos).len() < c.scale() * 28.0);
            let cardbox = c.toys.iter().any(|t| t.kind == crate::toys::ToyKind::Cardbox && t.alive && t.resting && !t.grabbed);
            let scores = [
                (Kind::Rake, 0.35 + n.groom * 0.46),
                (Kind::EarScratch, 0.40 + n.groom * 0.50),
                (Kind::Shake, 0.44 + n.groom * 0.4),
                (Kind::Sneeze, 0.38 + me.curious * 0.22),
                (Kind::NoseLick, 0.45 + n.groom * 0.36),
                (Kind::TailChase, if !work && n.energy > 0.35 { 0.38 + me.playful * 0.55 } else { 0.0 }),
                (Kind::BunnyKick, if ball { 1.02 } else { 0.0 }),
                (Kind::RollInvite, if pause && s.cursor_dist < 110.0 { 0.51 + n.play * 0.47 } else { 0.0 }),
                (Kind::Bunt, if pause && s.cursor_dist < 40.0 && s.cursor_still > 0.6 { 0.5 + me.cuddly * 0.5 } else { 0.0 }),
                (Kind::Fit, if narrow { 0.60 + (1.0 - n.energy) * 0.44 } else { 0.0 }),
                (Kind::Bask, if (10.0..17.0).contains(&s.hour) && !work { 0.48 + (1.0 - n.energy) * 0.43 } else { 0.0 }),
                (Kind::Peek, if s.news.is_some() && self.since(Kind::Peek, now) > 400.0 { 0.69 + me.curious * 0.4 } else { 0.0 }),
                // A big yawn when she is tired, more so late and early in the day.
                (Kind::Yawn, if n.energy < 0.6 { 0.55 + (0.6 - n.energy) * 1.3 + (1.0 - day) * 0.2 } else { 0.0 }),
                // A slow blink at a pointer that rests close by: "I trust you".
                (Kind::SlowBlink, if !s.typing && s.cursor_still > 0.8 && s.cursor_dist < 90.0 && !work { 0.46 + me.cuddly * 0.4 + c.mood.affection / 100.0 * 0.25 } else { 0.0 }),
                // Batting at a dust mote only she can see (calmer than the hunt).
                (Kind::Mote, if !work && n.play > 0.35 && n.energy > 0.35 && day > 0.4 && self.since(Kind::Mote, now) > 900.0 { 0.40 + n.play * 0.3 + me.playful * 0.3 } else { 0.0 }),
                // An aloof cat flicks her tail at a window that moved; a curious one peeks instead.
                (Kind::TailFlick, if s.news.is_some() && self.since(Kind::TailFlick, now) > 200.0 { 0.62 + (1.0 - me.curious) * 0.4 } else { 0.0 }),
                // Making biscuits on a soft spot while content, now and then ending in a nap.
                (Kind::InBox, if cardbox && !work && n.energy > 0.15 { 0.62 + me.curious * 0.4 + (1.0 - n.energy) * 0.2 } else { 0.0 }),
                (Kind::Knead, if !work && c.mood.affection > 25.0 && n.energy > 0.2 && self.since(Kind::Knead, now) > 600.0 { 0.38 + me.cuddly * 0.4 + (1.0 - n.energy) * 0.25 } else { 0.0 }),
                // Butt wiggle before a pounce at the pointer, when she is full of beans.
                (Kind::Wiggle, if !work && n.play > 0.5 && n.energy > 0.5 && day > 0.4 && s.cursor_dist < 400.0 && self.since(Kind::Wiggle, now) > 1500.0 { 0.42 + n.play * 0.3 + me.playful * 0.3 } else { 0.0 }),
                // Head nodding off while sitting up, then jerking awake: tired, and not yet lying down.
                (Kind::Doze, if n.energy < 0.5 && self.since(Kind::Doze, now) > 900.0 { 0.62 + (0.5 - n.energy) * 1.2 + (1.0 - day) * 0.2 } else { 0.0 }),
                // Impatient paw-tapping at a person who ignores her.
                (Kind::Tap, if !work && n.attention > 0.6 && s.cursor_dist < 500.0 && self.since(Kind::Tap, now) > 1800.0 { 0.40 + n.attention * 0.35 + (1.0 - me.cuddly) * 0.15 } else { 0.0 }),
                // Dragging her rear along the floor: only when she needs a wash, and rarely.
                (Kind::Scoot, if !work && n.groom > 0.6 && self.since(Kind::Scoot, now) > 3600.0 { 0.36 + n.groom * 0.3 } else { 0.0 }),
                // A curious tilt of the head at a pointer that just stopped near her, or at
                // something that changed on the screen.
                (Kind::HeadTilt, if !work && self.since(Kind::HeadTilt, now) > 900.0 && (s.news.is_some() || (s.cursor_still > 0.3 && s.cursor_still < 3.0 && s.cursor_dist < 220.0)) { 0.45 + me.curious * 0.4 } else { 0.0 }),
                // The tip of the tongue left out, mostly just after a wash.
                (Kind::Blep, if n.energy < 0.85 && self.since(Kind::Blep, now) > 2400.0 { 0.30 + me.cuddly * 0.1 + if self.since(Kind::Groom, now) < 120.0 { 0.45 } else { 0.0 } } else { 0.0 }),
                // Opening her mouth at the person without a sound: asking for something.
                (Kind::SilentMeow, if !work && pause && n.attention > 0.5 && s.cursor_dist < 300.0 && self.since(Kind::SilentMeow, now) > 1800.0 { 0.40 + n.attention * 0.3 + me.cuddly * 0.2 } else { 0.0 }),
                // The "smelling face" after sniffing something interesting.
                (Kind::Flehmen, if self.since(Kind::Flehmen, now) > 600.0 && (self.since(Kind::Nose, now) < 30.0 || self.since(Kind::SniffIcon, now) < 30.0 || self.since(Kind::Hedgehog, now) < 60.0 || self.since(Kind::Snail, now) < 60.0) { 0.75 } else { 0.0 }),
                // Shaking a front paw as if she stepped in something; rare.
                (Kind::PawShake, if !work && self.since(Kind::PawShake, now) > 2400.0 { 0.28 + me.curious * 0.12 } else { 0.0 }),
                // Sitting neatly with the tail round her paws, content and drowsy.
                (Kind::TailWrap, if (0.25..0.85).contains(&n.energy) && c.mood.affection > 20.0 && self.since(Kind::TailWrap, now) > 1200.0 { 0.36 + me.cuddly * 0.2 + (1.0 - n.energy) * 0.2 } else { 0.0 }),
            ];
            v.extend(scores.into_iter().filter(|(kind, score)| *score > 0.0 && self.since(*kind, now) > 110.0));
        }
        // How lively she is: going somewhere, and the bouncier gestures.
        let trips = (0.2 + 0.8 * me.activity).min(2.5);
        let bouncy = (0.5 + 0.5 * me.activity).min(1.5);
        for e in v.iter_mut() {
            // Resting hardly gets old, and a long sleep never does.
            match e.0 {
                Kind::Rest => e.1 *= 1.0 - (1.0 - self.novelty(e.0, now)) * 0.4,
                Kind::Sleep => {}
                _ => e.1 *= self.novelty(e.0, now),
            }
            if sets_off(e.0) {
                e.1 *= trips;
            } else if matches!(e.0, Kind::TailChase | Kind::Wiggle | Kind::Mote | Kind::Rake | Kind::Shake | Kind::Scoot | Kind::BunnyKick) {
                e.1 *= bouncy;
            }
            e.1 *= self.bias[kind_index(e.0)];
        }
        v
    }

    /// What she could start now.
    fn open(&self, c: &Ctx) -> Vec<(Kind, f32)> {
        let mut v = self.scores(c);
        if self.staying() {
            v.retain(|e| !sets_off(e.0));
        }
        v
    }

    fn score_of(&self, c: &Ctx, k: Kind) -> f32 {
        self.scores(c).iter().find(|e| e.0 == k).map(|e| e.1).unwrap_or(0.3)
    }

    /// The most pressing thing she could start; `reaction`: only answers to what is going on.
    fn best(&self, c: &Ctx, reaction: bool) -> (Kind, f32) {
        // Resting and a long sleep are never an interruption: she gets to them when she is done.
        self.open(c).into_iter().filter(|e| !matches!(e.0, Kind::Rest | Kind::Sleep) && (!reaction || reacts(e.0))).fold((Kind::Rest, f32::MIN), |b, e| if e.1 > b.1 { e } else { b })
    }

    fn choose(&mut self, c: &mut Ctx) -> Box<dyn Act> {
        let mut sc = self.open(c);
        sc.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(core::cmp::Ordering::Equal));
        sc.truncate(3);
        let w: Vec<f32> = sc.iter().map(|e| e.1.max(0.01).powi(3)).collect();
        let k = sc[c.rng.weighted(&w)].0;
        self.make(c, k)
    }

    /// Build an activity (with the trip to its place, if it has one).
    pub fn make(&mut self, c: &mut Ctx, k: Kind) -> Box<dyn Act> {
        // Walking to a nicer place first is optional: not while she stays put.
        let may_go = !self.staying();
        match k {
            Kind::Sleep => {
                let sleep = Box::new(Sleep::new(c.rng, c.me, c.s.hour));
                match pick_spot(c, Purpose::Nap).filter(|_| may_go) {
                    Some(g) if (g.at - c.body.pos).len() > 30.0 => Box::new(Travel::new(g, Gait::Walk, sleep)),
                    _ => sleep,
                }
            }
            Kind::Nap => {
                let nap = Box::new(Nap::new(c.rng, c.needs, c.me, c.mood));
                match pick_spot(c, Purpose::Nap).filter(|_| may_go) {
                    Some(g) if (g.at - c.body.pos).len() > 30.0 => Box::new(Travel::new(g, Gait::Walk, nap)),
                    _ => nap,
                }
            }
            Kind::Groom => Box::new(Groom::new(c.rng, 1)),
            Kind::Stretch => Box::new(Stretch::new(c.rng)),
            Kind::Explore => {
                let sniff = Box::new(Sniff::new(c.rng));
                let gait = if c.rng.chance(0.2 * c.needs.energy * (c.me.activity - 0.5).max(0.0)) { Gait::Trot } else { Gait::Walk };
                if let Some((id, at)) = c.s.news {
                    let _ = id;
                    if let Some(i) = c.w.platform_below(v2(at.x, at.y - 2.0), 4.0) {
                        let p = &c.w.platforms[i];
                        return Box::new(Travel::new(Goal { surface: p.surface, at: v2(p.clamp(at.x), p.y) }, gait, sniff));
                    }
                }
                match pick_spot(c, Purpose::Explore) {
                    Some(g) => Box::new(Travel::new(g, gait, sniff)),
                    None => sniff,
                }
            }
            Kind::Watch => Box::new(Watch::new(c.rng, false)),
            Kind::WatchWork => {
                let w = Box::new(Watch::new(c.rng, true));
                match pick_spot(c, Purpose::Calm).filter(|_| may_go) {
                    Some(g) if (g.at - c.body.pos).len() > 200.0 => Box::new(Travel::new(g, Gait::Walk, w)),
                    _ => w,
                }
            }
            Kind::Invite => {
                let inv = Box::new(Invite::new(c.rng, c.mood));
                match pick_spot(c, Purpose::NearCursor) {
                    Some(g) => Box::new(Travel::new(g, Gait::Trot, inv)),
                    None => inv,
                }
            }
            Kind::Zoomies => Box::new(Zoomies::new(c.rng)),
            Kind::Hunt => Box::new(Hunt::new(c.rng, c.body)),
            Kind::Sulk => {
                let sulk = Box::new(Sulk::new(c.rng));
                if c.stage() >= Stage::Sulking {
                    if let Some(g) = pick_spot(c, Purpose::Far) {
                        return Box::new(Travel::new(g, Gait::Walk, sulk));
                    }
                }
                sulk
            }
            Kind::Greet => {
                c.mood.welcome = false;
                let gr = Box::new(Greet::new(c.rng));
                match pick_spot(c, Purpose::NearCursor) {
                    Some(g) => Box::new(Travel::new(g, Gait::Trot, gr)),
                    None => gr,
                }
            }
            Kind::Chatter => Box::new(Chatter::new(c.rng)),
            Kind::Poke => {
                // To the end of the surface she is on, and pat the edge.
                if let Some(i) = c.body.platform(c.w) {
                    let p = c.w.platforms[i].clone();
                    let s = c.scale();
                    let right = c.rng.chance(0.5);
                    let x = if right { p.x1 - 12.0 * s } else { p.x0 + 12.0 * s };
                    let side = if right { 1.0 } else { -1.0 };
                    return Box::new(Travel::new(Goal { surface: p.surface, at: v2(x, p.y) }, Gait::Walk, Box::new(Poke::new(c.rng, side))));
                }
                Box::new(Poke::new(c.rng, c.body.dir))
            }
            Kind::Avoid => Box::new(Avoid::new()),
            Kind::Notice | Kind::Approach | Kind::Nose | Kind::Ignore | Kind::Hiss | Kind::Envy => match crate::social::make(c, k) {
                Some(a) => a,
                // Nobody there any more: back to what she was doing.
                None => Box::new(RestAct::new(c.rng, Rest::Sit, 5.0)),
            },
            Kind::NapTogether | Kind::Allogroom | Kind::PlayChase => match crate::together::make(c, k) {
                Some(a) => a,
                // The friend has gone.
                None => Box::new(RestAct::new(c.rng, Rest::Sit, 5.0)),
            },
            Kind::House | Kind::Scratch | Kind::Perch | Kind::Happy => match crate::scene::make(c, k) {
                Some(a) => a,
                // Nothing like that in the scene (any more), or no way there.
                None => Box::new(RestAct::new(c.rng, Rest::Sit, 5.0)),
            },
            // A visitor is rare and short, so going over to look is allowed even in the middle
            // of a staying-put spell (the trip itself starts a new one).
            Kind::Hedgehog | Kind::Birdwatch | Kind::Butterfly | Kind::Snail | Kind::Firefly | Kind::Ladybird => match crate::critter::make(c, k, true) {
                Some(a) => a,
                // It has gone.
                None => Box::new(RestAct::new(c.rng, Rest::Sit, 5.0)),
            },
            k if (Kind::PeekOver as usize..=Kind::Swat as usize).contains(&(k as usize)) || k == Kind::SniffTree => match crate::interact::make(c, k) {
                Some(a) => a,
                // Nothing like that here (any more).
                None => Box::new(RestAct::new(c.rng, Rest::Sit, 5.0)),
            },
            Kind::Startle => Box::new(Startle::new(c.rng)),
            Kind::Recover => Box::new(Recover::new(c.rng)),
            Kind::InBox if c.toys.iter().any(|t| t.kind == crate::toys::ToyKind::Cardbox && t.alive) => {
                let id = c.toys.iter().find(|t| t.kind == crate::toys::ToyKind::Cardbox && t.alive).map(|t| t.id).unwrap_or(0);
                Box::new(crate::play::InBox::new(id))
            }
            k if Kind::GESTURES.contains(&k) => Box::new(crate::gesture::Gesture::new(k, c.rng)),
            _ => {
                let kind = RestAct::pick(c.rng, c.needs);
                // Long, quiet spells; a lively cat gets up sooner.
                let len = c.rng.range(12.0, 70.0) * (2.0 / c.me.activity.max(0.2)).clamp(0.8, 4.0);
                let rest = Box::new(RestAct::new(c.rng, kind, len));
                // Sometimes she wanders to a nicer place first.
                if may_go && c.rng.chance((0.1 * c.me.activity * c.me.activity).min(0.5)) {
                    if let Some(g) = pick_spot(c, Purpose::Calm) {
                        return Box::new(Travel::new(g, Gait::Walk, rest));
                    }
                }
                rest
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn postures_vary_but_stay_close() {
        let mut r = Rng::new(4);
        let a = posture(Rest::Sit, &var(&mut r));
        let b = posture(Rest::Sit, &var(&mut r));
        assert!(a != b);
        assert!((a.hip.y - b.hip.y).abs() < 2.0);
    }
}
