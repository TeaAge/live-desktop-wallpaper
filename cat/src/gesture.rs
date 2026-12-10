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
            Kind::Wiggle => rng.range(2.6, 4.2),
            Kind::Doze => rng.range(5.0, 11.0),
            Kind::Tap => rng.range(3.5, 7.0),
            Kind::Scoot => rng.range(2.5, 4.5),
            Kind::Sneeze | Kind::Shake | Kind::NoseLick => rng.range(0.65, 1.6),
            Kind::HeadTilt => rng.range(1.8, 3.4),
            Kind::Blep => rng.range(4.0, 9.0),
            Kind::SilentMeow | Kind::Flehmen => rng.range(1.6, 2.6),
            Kind::PawShake => rng.range(1.4, 2.2),
            Kind::TailWrap => rng.range(10.0, 25.0),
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
            Kind::Wiggle => {
                // Low and tense, haunches swinging, then a short lunge forward.
                let progress = self.t / self.duration;
                let wiggle = smooth01((progress * 5.0).clamp(0.0, 1.0)) * (1.0 - smooth01(((progress - 0.78) * 12.0).clamp(0.0, 1.0)));
                let lunge = smooth01(((progress - 0.8) * 10.0).clamp(0.0, 1.0)) * (1.0 - smooth01(((progress - 0.94) * 16.0).clamp(0.0, 1.0)));
                Pose::stand().lerp(&Pose::wiggle_crouch((t * TAU * 2.4).sin() * wiggle, lunge), k)
            }
            Kind::Doze => {
                // The head sinks slowly, snaps up with a start, and sinks again.
                let cycle = (self.t / 3.4).fract();
                let sink = smooth01((cycle / 0.85).min(1.0));
                let mut p = Pose::sit();
                p.head_pitch = (0.15 + 0.75 * sink) * k;
                p.neck.y -= 1.6 * sink * k;
                p.head_roll = 0.2 * sink * k * self.side;
                p
            }
            Kind::Tap => Pose::sit().lerp(&Pose::paw_tap((t * TAU * 1.8).sin(), self.side), k),
            Kind::Scoot => Pose::sit().lerp(&Pose::scoot((t * TAU * 1.3).sin()), k),
            Kind::HeadTilt => {
                // Over to one side; in a longer one, over to the other side as well.
                let other = self.duration > 2.6 && self.t > self.duration * 0.55;
                let mut p = Pose::sit();
                p.head_roll = 0.5 * k * if other { -self.side } else { self.side };
                p.head_pitch = 0.05 * k;
                p
            }
            Kind::Blep => {
                let mut p = Pose::sit();
                p.mouth = 0.06 * k;
                p.tongue = 0.6 * k;
                p
            }
            Kind::SilentMeow => {
                // The mouth opens once, wide enough to see, and nothing comes out.
                let progress = self.t / self.duration;
                let open = (1.0 - ((progress - 0.45) * 4.0).abs()).max(0.0);
                let mut p = Pose::sit();
                p.head_pitch = 0.15 * k;
                p.mouth = 0.45 * smooth01(open);
                p
            }
            Kind::Flehmen => {
                // Head up, mouth a little open, lips drawn back: taking in a smell.
                let mut p = Pose::sit();
                p.head_pitch = 0.35 * k;
                p.neck.y += 0.8 * k;
                p.mouth = 0.3 * k;
                p
            }
            Kind::PawShake => Pose::stand().lerp(&Pose::paw_shake((t * TAU * 4.5).sin(), self.side), k),
            Kind::TailWrap => {
                let mut p = Pose::sit();
                p.tail_wrap = 0.9 * k * self.side;
                p.tail_lift = 0.0;
                p
            }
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
                Kind::SlowBlink | Kind::SilentMeow => c.body.turn(c.cursor_side(), true),
                Kind::HeadTilt => {
                    let at = c.s.news.map(|n| n.1).unwrap_or(c.s.cursor);
                    c.body.turn(if at.x >= c.body.pos.x { 1.0 } else { -1.0 }, true);
                }
                Kind::Yawn => {
                    c.anim.yawn();
                    c.say(Call::Yawn, false);
                }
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
        if self.kind == Kind::PawShake {
            // The paw on the side that faces the viewer, so that it can be seen.
            let pl = c.body.placement(c.w);
            let near = crate::model::view_rot(&pl).apply(v3(0.0, 0.0, 1.0)).z >= 0.0;
            self.side = if (crate::rig::leg_side(FR) > 0.0) == near { 1.0 } else { -1.0 };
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
                    c.say(Call::Sneeze, false);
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
                // Eyes shut while she rubs her head along.
                c.d.lids = 0.15;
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
            Kind::Wiggle => {
                c.look_screen(c.s.cursor, 0.9);
                c.d.ears = EarMode::Forward;
                c.d.tail = TailMode::Twitch;
                c.d.lids = 1.0;
            }
            Kind::Doze => {
                let cycle = (self.t / 3.4).fract();
                // Eyes close as the head sinks; at the start of each cycle she jerks awake.
                c.d.lids = if cycle < 0.05 { 1.0 } else { 0.25 - 0.2 * cycle };
                c.d.ears = EarMode::Side;
                c.d.breath = 19.0;
                let beat = (self.t / 3.4) as u32;
                if beat != self.beat {
                    self.beat = beat;
                    c.anim.slow_blink();
                }
            }
            Kind::Tap => {
                c.look_screen(c.s.cursor, 0.7);
                c.d.ears = EarMode::Back;
                c.d.tail = TailMode::Lash;
                c.d.lids = 0.6;
                if self.t >= self.duration {
                    c.needs.attention = (c.needs.attention - 0.1).max(0.0);
                }
            }
            Kind::Scoot => {
                c.needs.groom = (c.needs.groom - c.dt * 0.05).max(0.0);
                c.d.lids = 0.55;
                c.d.ears = EarMode::Side;
                c.d.tail = TailMode::Low;
            }
            Kind::HeadTilt => {
                let at = c.s.news.map(|n| n.1).unwrap_or(c.s.cursor);
                c.look_screen(at, 0.6);
                c.d.ears = EarMode::Forward;
                c.d.lids = 1.0;
            }
            Kind::Blep => {
                c.d.lids = 0.55;
                c.d.ears = EarMode::Swivel;
            }
            Kind::SilentMeow => {
                c.look_viewer(0.8);
                c.d.ears = EarMode::Forward;
                c.d.lids = 0.9;
                c.d.tail = TailMode::Up;
                if self.t >= self.duration {
                    c.needs.attention = (c.needs.attention - 0.1).max(0.0);
                }
            }
            Kind::Flehmen => {
                c.d.lids = 0.4;
                c.d.ears = EarMode::Side;
            }
            Kind::PawShake => {
                c.d.lids = 0.8;
                c.d.ears = EarMode::Side;
                c.d.tail = TailMode::Twitch;
            }
            Kind::TailWrap => {
                c.d.lids = 0.45;
                c.d.breath = 22.0;
                c.d.ears = EarMode::Swivel;
                // One slow blink in the middle of it.
                if self.beat == 0 && self.t > self.duration * 0.5 {
                    self.beat = 1;
                    c.anim.slow_blink();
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

    /// Crouched with the haunches swinging (`swing` -1..1) and, at the end, a lunge forward.
    pub fn wiggle_crouch(swing: f32, lunge: f32) -> Self {
        let mut p = Self::crouch();
        p.hip.y += 3.0 - 1.5 * lunge;
        p.hip.x += swing * 1.3 + 2.5 * lunge;
        p.bend = swing * 0.3;
        p.shoulder.y -= 1.0 + 1.0 * lunge;
        p.shoulder.x += 2.5 * lunge;
        for leg in [FL, FR] {
            p.feet[leg].x += 1.0 + 6.0 * lunge;
        }
        p.tail_lift = 0.35;
        p.tail_wrap = swing * 0.3;
        p
    }

    /// Sitting, one front paw lifting and tapping the floor (`phase` -1..1).
    pub fn paw_tap(phase: f32, side: f32) -> Self {
        let mut p = Self::sit();
        let paw = if side < 0.0 { FL } else { FR };
        let lift = phase.max(0.0);
        p.feet[paw].x += 3.0;
        p.feet[paw].y = 1.8 + lift * 3.5;
        p.foot_angle[paw] = 0.3 + lift * 0.4;
        p.head_roll = 0.12 * side;
        p.tail_tip = 0.6;
        p
    }

    /// Standing, a front paw (`side` −1 the left one) held up and flicked (`shake` −1..1).
    pub fn paw_shake(shake: f32, side: f32) -> Self {
        let paw = if side < 0.0 { FL } else { FR };
        let mut p = Self::stand();
        p.feet[paw].y += 7.5 + shake * 1.0;
        p.feet[paw].x += 3.0 + shake * 1.2;
        p.foot_angle[paw] = 1.0 + shake * 0.5;
        p.paw_curl[paw] = 0.5 - shake * 0.5;
        p.head_pitch = -0.3;
        p
    }

    /// Sitting back on the hindquarters with the legs pushed forward, pulling along (`phase` -1..1).
    pub fn scoot(phase: f32) -> Self {
        let mut p = Self::sit();
        p.hip.y = 3.0;
        p.hip.x += phase * 1.6;
        p.shoulder.x -= 1.0 - phase * 0.8;
        p.arch = 0.7;
        for leg in [HL, HR] {
            p.feet[leg].x = 9.0 + phase * 1.5;
            p.feet[leg].y = 1.8 + (phase * 0.5 + 0.5) * 0.6;
            p.foot_angle[leg] = 0.2;
        }
        for leg in [FL, FR] {
            p.feet[leg].x += 1.5 - phase;
            p.paw_curl[leg] = 0.4;
        }
        p.head_pitch = 0.1;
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
