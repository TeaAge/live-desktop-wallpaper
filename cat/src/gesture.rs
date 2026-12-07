//! Short, contextual movements that fit between the cat's longer activities.

use crate::anim::{EarMode, TailMode};
use crate::brain::{Act, Ctx, Kind};
use crate::math::*;
use crate::rig::{Pose, FL, FR, HL, HR};
use crate::rng::Rng;
use crate::toys::ToyKind;
use crate::voice::Call;

pub(crate) struct Gesture {
    kind: Kind,
    t: f32,
    duration: f32,
    rate: f32,
    side: f32,
    beat: u32,
}

impl Gesture {
    pub(crate) fn new(kind: Kind, rng: &mut Rng) -> Self {
        let duration = match kind {
            Kind::Bask => rng.range(22.0, 100.0),
            Kind::Fit | Kind::Peek => rng.range(4.0, 12.0),
            Kind::Yawn => rng.range(3.0, 3.6),
            Kind::SlowBlink => rng.range(2.6, 5.6),
            Kind::Mote => rng.range(5.0, 9.0),
            Kind::TailFlick => rng.range(2.5, 5.0),
            Kind::Knead => rng.range(6.0, 14.0),
            Kind::Sneeze | Kind::Shake | Kind::NoseLick => rng.range(0.65, 1.6),
            _ => rng.range(2.0, 4.0),
        };
        Self { kind, t: 0.0, duration, rate: rng.range(0.85, 1.25), side: if rng.chance(0.5) { -1.0 } else { 1.0 }, beat: 0 }
    }

    fn pose(&self) -> Pose {
        let t = self.t * self.rate;
        let phase = (t * TAU).sin();
        let k = smooth01((self.t * 3.0).min((self.duration - self.t) * 3.0).clamp(0.0, 1.0));
        match self.kind {
            Kind::Rake => Pose::stand().lerp(&Pose::raking(t), k),
            Kind::EarScratch => Pose::sit().lerp(&Pose::ear_scratch(t, self.side), k),
            Kind::Shake => {
                let mut p = Pose::stand();
                p.head_roll = (t * TAU * 6.0).sin() * k * 0.65;
                p.bend = (t * TAU * 5.0).sin() * k * 0.28;
                p.tail_tip = -p.head_roll;
                p
            }
            Kind::Sneeze => {
                let mut p = Pose::sit();
                let progress = self.t / self.duration;
                let sneeze = (1.0 - (progress - 0.56).abs() * 9.0).max(0.0);
                p.neck.x += 3.0 * sneeze;
                p.head_pitch = 0.4 * k - 1.0 * sneeze;
                p.mouth = sneeze;
                p
            }
            Kind::NoseLick => {
                let mut p = Pose::sit();
                p.head_pitch = 0.2 * k;
                p.mouth = k * 0.35;
                p.tongue = (t * TAU * 2.0).sin().max(0.0) * k;
                p
            }
            Kind::TailChase => {
                let mut p = Pose::crouch();
                p.bend = self.side * (0.25 + phase * 0.2);
                p.head_yaw = self.side * 0.95;
                p.tail_wrap = self.side * 0.35;
                p
            }
            Kind::BunnyKick => Pose::side().lerp(&Pose::bunny_kick(t), k),
            Kind::RollInvite => Pose::sphinx().lerp(&Pose::play_roll(self.side * phase), k),
            Kind::Bunt => {
                let mut p = Pose::stand();
                p.neck.x += k * 2.2;
                p.head_roll = phase * k * 0.46;
                p.head_pitch = -k * 0.25;
                p
            }
            Kind::Fit => Pose::sit().lerp(&Pose::compact_loaf(), k),
            Kind::Bask => {
                let p = if self.side > 0.0 { Pose::side() } else { Pose::sphinx() };
                Pose::loaf().lerp(&p, k)
            }
            Kind::Peek => {
                let mut p = Pose::crouch();
                p.neck.y += (phase * 0.5 + 0.5) * k * 3.4;
                p
            }
            Kind::Yawn => {
                // Sit up a little, stretch the neck into the yawn, sink back.
                let mut p = Pose::sit();
                p.neck.x += 0.8 * k * (1.0 - self.t / self.duration);
                p.head_pitch -= 0.1 * k;
                p
            }
            Kind::SlowBlink => {
                let mut p = Pose::sit();
                p.head_pitch = 0.1 * k;
                p
            }
            Kind::Mote => {
                // Watch it, wiggle the haunches, then swat; afterwards a puzzled look.
                let progress = self.t / self.duration;
                let wiggle = smooth01(((progress - 0.15) * 6.0).clamp(0.0, 1.0)) * (1.0 - smooth01(((progress - 0.55) * 8.0).clamp(0.0, 1.0)));
                let swat = (1.0 - (progress - 0.66).abs() * 7.0).max(0.0);
                let mut p = Pose::mote_pounce(swat, self.side);
                p.bend += (t * TAU * 3.5).sin() * 0.14 * wiggle;
                p.hip.y += (t * TAU * 3.5).sin().abs() * 0.8 * wiggle;
                p
            }
            Kind::TailFlick => {
                let mut p = Pose::sit();
                p.head_yaw = 0.0;
                p.head_pitch = -0.1 * k;
                p
            }
            Kind::Knead => Pose::loaf().lerp(&Pose::kneading(t * TAU * 1.1), k),
            _ => Pose::stand(),
        }
    }
}

impl Act for Gesture {
    fn kind(&self) -> Kind {
        self.kind
    }

    fn calm(&self) -> bool {
        false
    }

    fn update(&mut self, c: &mut Ctx) -> bool {
        if self.t == 0.0 {
            c.body.stop();
            match self.kind {
                Kind::Bunt => {
                    c.body.turn(c.cursor_side(), true);
                    c.say(Call::Trill, false);
                }
                Kind::SlowBlink => c.body.turn(c.cursor_side(), true),
                Kind::Yawn => c.anim.yawn(),
                Kind::TailFlick => {
                    if let Some((_, at)) = c.s.news {
                        c.body.turn(if at.x >= c.body.pos.x { 1.0 } else { -1.0 }, true);
                    }
                }
                _ => {}
            }
        }
        self.t += c.dt;
        if !c.body.on_ground() {
            return false;
        }
        c.d.pose = self.pose();
        c.d.direct_legs = true;
        match self.kind {
            Kind::Rake | Kind::EarScratch => {
                c.needs.groom = (c.needs.groom - c.dt * 0.025).max(0.0);
                c.d.lids = 0.6;
            }
            Kind::Sneeze => {
                if self.beat == 0 && self.t >= self.duration * 0.5 {
                    self.beat = 1;
                    c.say(Call::Hmpf, false);
                }
                c.d.lids = 0.15;
            }
            Kind::TailChase => {
                let turn = (self.t * 2.3) as u32;
                if turn != self.beat {
                    self.beat = turn;
                    c.body.turn(-c.body.dir, self.side > 0.0);
                }
                c.d.tail = TailMode::Twitch;
            }
            Kind::BunnyKick => {
                let beat = (self.t * 3.0) as u32;
                if self.beat != beat {
                    self.beat = beat;
                    let range = 28.0 * c.scale();
                    if let Some(ball) = c.toys.iter_mut().find(|t| t.kind == ToyKind::Ball && (t.pos - c.body.pos).len() < range) {
                        ball.hit(v2(-c.body.dir * 15.0, -8.0));
                    }
                }
            }
            Kind::RollInvite => {
                c.out.inviting = true;
                c.d.tail = TailMode::Twitch;
            }
            Kind::Bunt => {
                c.d.tail = TailMode::Up;
                c.out.purr = 0.3;
            }
            Kind::Bask | Kind::Fit => {
                c.d.lids = 0.24;
                c.d.breath = 21.0;
            }
            Kind::Peek => {
                c.look_screen(c.s.cursor, 0.4);
                c.d.ears = EarMode::Forward;
                c.d.lids = 1.0;
            }
            Kind::Yawn => {
                c.d.lids = 0.5 - 0.2 * (self.t * 0.5).min(1.0);
                c.d.ears = EarMode::Swivel;
            }
            Kind::SlowBlink => {
                c.look_screen(c.s.cursor, 0.7);
                c.d.ears = EarMode::Forward;
                c.d.lids = 0.8;
                c.out.purr = c.out.purr.max(0.25);
                // One slow blink, a second one after a pause if the moment is long enough.
                let beat = if self.t < 0.3 { 0 } else if self.t < 2.9 { 1 } else { 2 };
                if beat > self.beat && (beat == 1 || self.duration > 4.0) {
                    c.anim.slow_blink();
                }
                self.beat = self.beat.max(beat);
            }
            Kind::Mote => {
                let s = c.scale();
                let progress = self.t / self.duration;
                // The mote drifts in front of her, then settles where the paw comes down.
                let drift = if progress < 0.66 { (self.t * 2.1).sin() * 12.0 + 22.0 } else { 26.0 };
                let bob = if progress < 0.66 { (self.t * 3.3).sin().max(0.0) * 6.0 } else { 0.0 };
                c.look_screen(c.body.pos + v2(c.body.dir * drift * s, -(3.0 + bob) * s), 0.8);
                c.d.ears = EarMode::Forward;
                c.d.tail = TailMode::Twitch;
                if progress > 0.8 {
                    // Puzzled afterwards: nothing there.
                    c.d.look = None;
                    c.d.lids = 0.8;
                }
            }
            Kind::TailFlick => {
                if let Some((_, at)) = c.s.news {
                    c.look_screen(at, 0.5);
                }
                c.d.ears = EarMode::Side;
                c.d.tail = TailMode::Lash;
                c.d.lids = 0.55;
            }
            Kind::Knead => {
                c.d.lids = 0.35;
                c.d.tail = TailMode::Posture;
                c.out.purr = c.out.purr.max(0.5);
                // Slow blinks while she works; a content cat may lie down afterwards.
                let beat = (self.t / 4.5) as u32;
                if beat != self.beat {
                    self.beat = beat;
                    c.anim.slow_blink();
                }
                if self.t >= self.duration && c.needs.energy < 0.55 && c.rng.chance(0.4) {
                    c.out.next = Some(Box::new(crate::brain::Nap::new(c.rng, c.needs, c.me, c.mood)));
                }
            }
            _ => {}
        }
        self.t < self.duration
    }
}

impl Pose {
    /// Kneading: the front paws press in turn on a soft spot (`phase` in radians).
    pub fn kneading(phase: f32) -> Self {
        let mut p = Self::loaf();
        p.shoulder.y += 3.5;
        p.hip.y += 1.0;
        for (leg, off) in [(FL, 0.0), (FR, PI)] {
            let lift = (phase + off).sin().max(0.0);
            p.feet[leg] = v3(11.5, 1.6 + lift * 3.0, if leg == FL { -2.6 } else { 2.6 });
            p.foot_angle[leg] = 0.4 + lift * 0.5;
            p.paw_curl[leg] = lift - 0.2;
        }
        p
    }

    /// Crouched over a dust mote, one front paw coming down on it (`swat` 0..1).
    pub fn mote_pounce(swat: f32, side: f32) -> Self {
        let mut p = Self::crouch();
        p.hip.y += 1.2;
        p.shoulder.y -= 0.5 * swat;
        let paw = if side < 0.0 { FL } else { FR };
        p.feet[paw].x += 8.0 * swat;
        p.feet[paw].y = 1.6 + 7.0 * swat;
        p.foot_angle[paw] = 0.6 * swat;
        p.paw_curl[paw] = swat * 0.8;
        p
    }

    pub fn raking(t: f32) -> Self {
        let mut p = Self::crouch();
        p.shoulder.x += 2.0;
        for (i, phase) in [(FL, 0.0), (FR, PI)] {
            let pull = ((t * 13.0 + phase).sin() + 1.0) * 0.5;
            p.feet[i].x += 7.0 - pull * 8.0;
            p.feet[i].y = 1.5 + 3.0 * pull;
            p.paw_curl[i] = pull;
        }
        p
    }

    pub fn ear_scratch(t: f32, side: f32) -> Self {
        let mut p = Self::sit();
        p.head_roll = -0.5;
        let scratch = (t * 27.0).sin();
        p.feet[HR] = v3(6.5 + scratch, 14.0 + scratch * 2.0, 4.2);
        p.foot_angle[HR] = 0.8;
        if side < 0.0 { p.mirrored() } else { p }
    }

    pub fn bunny_kick(t: f32) -> Self {
        let mut p = Self::side();
        for (i, phase) in [(HL, 0.0), (HR, PI)] {
            p.feet[i].x += (t * 22.0 + phase).sin() * 4.0;
            p.feet[i].y += 2.0;
        }
        p
    }

    pub fn play_roll(phase: f32) -> Self {
        if phase < 0.0 {
            Self::side().lerp(&Self::belly_up(), -phase * 0.8).mirrored()
        } else {
            Self::side().lerp(&Self::belly_up(), phase * 0.8)
        }
    }

    pub fn compact_loaf() -> Self {
        let mut p = Self::loaf();
        p.shoulder.x -= 2.0;
        p.hip.x += 1.7;
        p.feet[FL].x -= 2.0;
        p.feet[FR].x -= 2.0;
        p.head_pitch = 0.25;
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rig::{Anatomy, Skeleton};

    #[test]
    fn gesture_variants_are_finite_and_keep_paw_targets_above_the_floor() {
        let mut rng = Rng::new(72);
        for kind in Kind::GESTURES {
            let mut g = Gesture::new(kind, &mut rng);
            let mut poses = Vec::new();
            for frame in 0..21 {
                g.t = frame as f32 * g.duration / 20.0;
                let pose = g.pose();
                assert!(pose.to_array().iter().all(|n| n.is_finite()), "{kind:?}");
                assert!(pose.feet.iter().all(|paw| paw.y >= 0.0), "{kind:?}");
                let rig = Skeleton::build(&pose, &Anatomy::default());
                assert!(rig.head.y.is_finite());
                poses.push(pose);
            }
            assert!(poses.windows(2).any(|p| p[0] != p[1]), "{kind:?}");
            assert_eq!(Kind::from_name(kind.name()), Some(kind));
        }
    }
}
