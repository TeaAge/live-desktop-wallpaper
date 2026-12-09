//! The long deep sleep: she settles (sits, lies down, curls up, eyes closing), sleeps for many
//! minutes with slow breathing, an ear flick or a dreaming paw now and then, and wakes up
//! gradually: ears first, then the eyes, a yawn and a stretch. Something that wants her
//! ([`Rouse`]) shortens the sleep, and the more it wants her the quicker she is up.

use crate::anim::{EarMode, TailMode};
use crate::brain::{posture, var, Act, Ctx, Kind, Rest, Stretch, Var};
use crate::math::*;
use crate::mood::{day_activity, Personality};
use crate::rig::{Ear, Pose, FL, FR, HL};
use crate::rng::Rng;
use crate::voice::Call;

/// What wakes her.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rouse {
    /// The pointer on her, a click, a window pushed against her.
    Touched,
    /// Called.
    Called,
    /// A toy or a treat.
    Toy,
}

/// What deep sleep looks like this frame, for the pixel look and the little "z"s (the drawn
/// cat gets all of it through her pose).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Dream {
    /// The chest is up.
    pub inhale: bool,
    /// An ear flicks.
    pub ear: bool,
    /// A paw twitches.
    pub paw: bool,
    /// Seconds asleep.
    pub t: f32,
}

/// The least time between waking from one deep sleep and starting the next, seconds.
pub fn sleep_gap(me: &Personality) -> f32 {
    20.0 * 60.0 / me.sleep.max(0.3)
}

/// How rested she may be and still lie down for a long sleep.
pub fn tired_below(me: &Personality) -> f32 {
    (0.75 + (me.sleep - 1.0) * 0.3).clamp(0.55, 0.95)
}

/// How long she sleeps, seconds: a lazy cat longer, and longer at night than at dawn and dusk.
fn length(rng: &mut Rng, me: &Personality, hour: f32) -> f32 {
    let night = 1.0 + (1.0 - day_activity(hour)) * 0.6;
    (rng.range(10.0, 22.0) * 60.0 * me.sleep * night).clamp(4.0 * 60.0, 60.0 * 60.0)
}

/// Seconds of settling down: sitting, then lying, then curled up with the eyes shut.
const LIE: f32 = 4.0;
const CURL: f32 = 8.0;
const SETTLED: f32 = 14.0;

/// The steps of waking, in seconds from the first ear twitch.
struct Waking {
    eyes: f32,
    yawn: Option<f32>,
    up: f32,
}

fn waking(why: Option<Rouse>) -> Waking {
    match why {
        // By herself, or touched: take it slowly.
        None | Some(Rouse::Touched) => Waking { eyes: 1.8, yawn: Some(4.2), up: 7.2 },
        Some(Rouse::Called) => Waking { eyes: 0.9, yawn: None, up: 3.0 },
        Some(Rouse::Toy) => Waking { eyes: 0.4, yawn: None, up: 1.4 },
    }
}

/// A twitch that comes back at random times.
#[derive(Clone, Copy, Default)]
struct Now {
    wait: f32,
    left: f32,
}

impl Now {
    fn tick(&mut self, dt: f32, rng: &mut Rng, pause: (f32, f32), len: (f32, f32)) -> bool {
        if self.left > 0.0 {
            self.left -= dt;
        } else {
            self.wait -= dt;
            if self.wait <= 0.0 {
                self.wait = rng.range(pause.0, pause.1);
                self.left = rng.range(len.0, len.1);
            }
        }
        self.left > 0.0
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Settle,
    Deep,
    Wake,
}

pub struct Sleep {
    phase: Phase,
    t: f32,
    len: f32,
    v: Var,
    /// Curled to the other side.
    other_side: bool,
    breath: f32,
    ear: Now,
    ear_side: usize,
    paw: Now,
    purr: Now,
    snore: f32,
    why: Option<Rouse>,
    /// What to do once she is up (a stretch if nothing else).
    next: Option<Box<dyn Act>>,
}

impl Sleep {
    pub fn new(rng: &mut Rng, me: &Personality, hour: f32) -> Sleep {
        Sleep {
            phase: Phase::Settle,
            t: 0.0,
            len: length(rng, me, hour),
            v: var(rng),
            other_side: rng.chance(0.5),
            breath: 0.0,
            ear: Now { wait: rng.range(8.0, 25.0), left: 0.0 },
            ear_side: 0,
            paw: Now { wait: rng.range(30.0, 80.0), left: 0.0 },
            purr: Now { wait: rng.range(20.0, 120.0), left: 0.0 },
            snore: rng.range(30.0, 90.0),
            why: None,
            next: None,
        }
    }

    /// Curled up, the tail round her.
    fn curled(&self) -> Pose {
        let mut p = Pose::curl();
        p.tail_wrap += 0.07;
        p.head_pitch += self.v[0] * 0.05;
        p.arch += self.v[6] * 0.3;
        p.ears = [Ear { turn: 0.55, flat: 0.2, tilt: -0.12 }; 2];
        if self.other_side {
            p.mirrored()
        } else {
            p
        }
    }

    fn wake(&mut self, why: Option<Rouse>) {
        self.phase = Phase::Wake;
        self.t = 0.0;
        self.why = why;
    }
}

impl Act for Sleep {
    fn kind(&self) -> Kind {
        Kind::Sleep
    }
    fn calm(&self) -> bool {
        false
    }
    fn asleep(&self) -> bool {
        match self.phase {
            Phase::Settle => false,
            Phase::Deep => true,
            Phase::Wake => self.t < waking(self.why).eyes,
        }
    }
    fn ignores_stroke(&self) -> bool {
        match self.phase {
            Phase::Settle => false,
            Phase::Deep => true,
            Phase::Wake => self.t < waking(self.why).up - 1.0,
        }
    }
    fn rouse(&mut self, why: Rouse, next: &mut Option<Box<dyn Act>>) -> bool {
        match self.phase {
            // Not asleep yet: she just gets on with it.
            Phase::Settle => false,
            Phase::Deep => {
                self.next = next.take();
                self.wake(Some(why));
                true
            }
            Phase::Wake => {
                // Already waking: remember what for, and hurry if it is worth it.
                if next.is_some() {
                    self.next = next.take();
                    if waking(Some(why)).up < waking(self.why).up {
                        self.why = Some(why);
                    }
                }
                true
            }
        }
    }
    fn update(&mut self, c: &mut Ctx) -> bool {
        if self.t == 0.0 && self.phase == Phase::Settle {
            c.body.stop();
        }
        self.t += c.dt;
        c.d.arousal = 0.0;
        c.d.tail = TailMode::Posture;
        c.d.ears = EarMode::Posture;
        match self.phase {
            Phase::Settle => {
                c.d.settle = 1.8;
                c.d.pose = if self.t < LIE {
                    posture(Rest::Sit, &self.v)
                } else if self.t < CURL {
                    posture(Rest::Loaf, &self.v)
                } else {
                    self.curled()
                };
                c.d.lids = 0.75 * (1.0 - smooth01(self.t / (SETTLED - 2.0)));
                c.d.breath = 18.0;
                if self.t >= LIE - 1.0 && self.t - c.dt < LIE - 1.0 && c.rng.chance(0.6) {
                    c.anim.yawn();
                }
                if self.t > SETTLED {
                    self.phase = Phase::Deep;
                    self.t = 0.0;
                }
            }
            Phase::Deep => {
                const BREATHS_PER_MINUTE: f32 = 12.0;
                self.breath = (self.breath + c.dt * BREATHS_PER_MINUTE / 60.0).fract();
                let swell = (self.breath * TAU).sin();
                let mut p = self.curled();
                p.arch += swell * 0.7;
                p.shoulder.y += swell * 0.3;
                let was = self.ear.left > 0.0;
                let ear = self.ear.tick(c.dt, c.rng, (12.0, 40.0), (0.4, 0.7));
                if ear && !was {
                    self.ear_side = c.rng.below(2);
                }
                if ear {
                    p.ears[self.ear_side].turn += 0.9;
                    p.ears[self.ear_side].flat += 0.3;
                }
                // Dreaming: a paw and the whiskers.
                let paw = self.paw.tick(c.dt, c.rng, (35.0, 110.0), (0.8, 2.0));
                if paw {
                    let k = (self.paw.left * TAU * 3.5).sin().abs();
                    for leg in [FL, FR, HL] {
                        p.paw_curl[leg] += k * if leg == FL { 0.9 } else { 0.4 };
                    }
                    p.feet[FL].x += k * 1.2;
                    p.whiskers += k * 0.6;
                }
                if self.purr.tick(c.dt, c.rng, (90.0, 300.0), (6.0, 14.0)) {
                    c.out.purr = c.out.purr.max(0.2);
                }
                self.snore -= c.dt;
                if self.snore <= 0.0 {
                    self.snore = c.rng.range(40.0, 150.0);
                    c.say(Call::Snore, false);
                }
                c.d.pose = p;
                c.d.lids = 0.0;
                c.d.asleep = true;
                c.d.breath = BREATHS_PER_MINUTE;
                c.d.settle = 1.0;
                c.out.dream = Some(Dream { inhale: swell > 0.0, ear, paw: paw && (self.paw.left * 4.0).fract() > 0.5, t: self.t });
                // The pointer moving over her.
                if c.s.over.is_some() && c.s.cursor_speed > 2.0 {
                    self.wake(Some(Rouse::Touched));
                } else if self.t > self.len {
                    self.wake(None);
                }
            }
            Phase::Wake => {
                let w = waking(self.why);
                c.d.settle = 1.3;
                c.d.breath = 20.0;
                if self.t < w.eyes {
                    // The ears hear it first.
                    let mut p = self.curled();
                    let flick = (self.t / w.eyes * TAU * 2.0).sin().max(0.0);
                    p.ears[0].turn += flick * 0.9;
                    p.ears[1].turn -= flick * 0.4;
                    p.ears[1].flat = 0.0;
                    c.d.pose = p;
                    c.d.lids = 0.0;
                    c.d.asleep = true;
                } else {
                    c.d.pose = posture(Rest::Loaf, &self.v);
                    c.d.lids = smooth01((self.t - w.eyes) / (w.up - w.eyes)) * 0.9;
                    c.d.ears = EarMode::Swivel;
                }
                if w.yawn.is_some_and(|y| self.t >= y && self.t - c.dt < y) {
                    c.anim.yawn();
                }
                if self.t >= w.up {
                    c.out.next = Some(match self.next.take() {
                        Some(a) => a,
                        None => Box::new(Stretch::new(c.rng)),
                    });
                    return false;
                }
            }
        }
        true
    }
}
