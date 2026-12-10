//! Turns what the behaviour wants (a [`Drive`]) into a living [`Pose`] every frame.
//!
//! Three layers on top of each other:
//!
//! 1. **Posture**: the behaviour gives a target pose (sitting, loafing, a grooming stroke, a
//!    jump phase …). Every value of the pose follows its target through a critically damped
//!    spring, each group of values with its own speed, so transitions are always smooth and
//!    never the same twice.
//! 2. **Gait**: while moving, the feet follow a gait generator (walk, trot, gallop, stalk)
//!    whose stride matches the speed, so planted paws never slide.
//! 3. **Life**: things a real cat does all the time without thinking: breathing, blinking
//!    (sometimes twice), single ear twitches, ears swivelling towards imaginary sounds,
//!    glances, sniffing, licking the nose, weight shifts, tail-tip flicks, and dream twitches
//!    in sleep. All on independent random timers with slow noise in between, so no two
//!    minutes look alike.

use crate::math::*;
use crate::rig::{Channel, Ear, Pose, FL, FR, HL, HR, POSE_N};
use crate::rng::Rng;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gait {
    Walk,
    Trot,
    Run,
    Stalk,
}

/// What the tail expresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TailMode {
    /// Whatever the posture says, with slow drift.
    Posture,
    /// Up with the tip hooked over: happy, greeting.
    Up,
    /// Slow sweeps: watching, mildly annoyed or thinking.
    Swish,
    /// Fast lashing: irritated, overstimulated.
    Lash,
    /// Only the tip twitches: hunting, excited.
    Twitch,
    /// Low and still: unsure, offended.
    Low,
    /// Hanging down (carried).
    Hang,
}

/// What the ears express.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EarMode {
    Posture,
    /// Both forward: alert, interested.
    Forward,
    /// Each ear wanders on its own: relaxed listening.
    Swivel,
    /// Turned sideways: irritated (“airplane ears”).
    Side,
    /// Flat against the head: scared or angry.
    Flat,
    /// Back, half flat: offended, sulking.
    Back,
}

/// The behaviour's wishes for this frame.
#[derive(Clone, Copy, Debug)]
pub struct Drive {
    pub pose: Pose,
    /// Time scale of the transition (1 normal, smaller is snappier).
    pub settle: f32,
    /// Forward speed (cm/s) and gait.
    pub speed: f32,
    pub gait: Gait,
    /// Look at a point in the cat frame, how strongly (0..1), and how much of it with the head
    /// rather than only the eyes.
    pub look: Option<V3>,
    pub look_head: f32,
    pub tail: TailMode,
    pub ears: EarMode,
    /// Upper limit of the eyelids (1 wide awake, 0.4 drowsy, 0 closed).
    pub lids: f32,
    /// Excitement 0..1: pupils, quicker micro-movements.
    pub arousal: f32,
    /// Breaths per minute.
    pub breath: f32,
    pub asleep: bool,
    /// Skip the posture spring for the head (grooming strokes, chewing).
    pub direct_head: bool,
    /// Skip the springs for the legs (pouncing, swatting).
    pub direct_legs: bool,
}

impl Drive {
    pub fn new(pose: Pose) -> Drive {
        Drive {
            pose,
            settle: 1.0,
            speed: 0.0,
            gait: Gait::Walk,
            look: None,
            look_head: 0.8,
            tail: TailMode::Posture,
            ears: EarMode::Swivel,
            lids: 1.0,
            arousal: 0.3,
            breath: 26.0,
            asleep: false,
            direct_head: false,
            direct_legs: false,
        }
    }
}

struct GaitParams {
    /// Phase offsets of FL, FR, HL, HR.
    offset: [f32; 4],
    /// Fraction of the cycle a paw is on the ground.
    duty: f32,
    /// Strides per second at a given speed: a + b·speed.
    freq: (f32, f32),
    lift: [f32; 2],
    /// Height of the body relative to standing (cm), and bobbing.
    drop: f32,
    bob: f32,
    /// Spine flexion per cycle (gallop).
    flex: f32,
}

fn gait_params(g: Gait) -> GaitParams {
    match g {
        // Lateral sequence walk: hind left, fore left, hind right, fore right.
        Gait::Walk => GaitParams { offset: [0.25, 0.75, 0.0, 0.5], duty: 0.64, freq: (0.75, 0.022), lift: [3.0, 3.4], drop: 0.0, bob: 0.45, flex: 0.0 },
        Gait::Trot => GaitParams { offset: [0.5, 0.0, 0.0, 0.5], duty: 0.46, freq: (1.4, 0.011), lift: [4.0, 4.2], drop: 0.6, bob: 0.7, flex: 0.4 },
        Gait::Run => GaitParams { offset: [0.52, 0.6, 0.0, 0.07], duty: 0.3, freq: (2.3, 0.0045), lift: [6.0, 5.0], drop: 1.5, bob: 1.6, flex: 3.2 },
        Gait::Stalk => GaitParams { offset: [0.25, 0.75, 0.0, 0.5], duty: 0.78, freq: (0.45, 0.02), lift: [2.0, 2.2], drop: 6.0, bob: 0.15, flex: 0.0 },
    }
}

/// Neutral paw x of a leg in the gait.
fn neutral_x(leg: usize) -> f32 {
    if leg < 2 {
        13.2
    } else {
        -12.6
    }
}

/// A random wait with mean `mean` (exponential), so events don't tick like a clock.
fn wait(rng: &mut Rng, mean: f32) -> f32 {
    -(1.0 - rng.f()).max(1e-6).ln() * mean
}

/// A short one-off movement with a duration and a random size.
#[derive(Clone, Copy, Debug, Default)]
struct Twitch {
    t: f32,
    len: f32,
    amp: f32,
    next: f32,
}

impl Twitch {
    fn active(&self) -> bool {
        self.t < self.len
    }
    /// 0..1..0 bump over the twitch.
    fn bump(&self) -> f32 {
        if self.active() {
            (PI * self.t / self.len).sin()
        } else {
            0.0
        }
    }
    fn fire(&mut self, len: f32, amp: f32) {
        self.t = 0.0;
        self.len = len;
        self.amp = amp;
    }
    fn tick(&mut self, dt: f32) -> bool {
        self.t += dt;
        self.next -= dt;
        self.next <= 0.0
    }
}

pub struct Animator {
    springs: [Spring; POSE_N],
    pub pose: Pose,
    rng: Rng,
    time: f32,
    seed: u32,
    // Gait.
    phase: f32,
    walk_w: Spring,
    gait_blend: [Spring; 4],
    speed: Spring,
    // Breathing.
    breath_phase: f32,
    // Look.
    gaze: Spring2,
    look_yaw: Spring,
    look_pitch: Spring,
    // Life.
    blink: Twitch,
    blink_twice: bool,
    slow_blink: f32,
    ear_twitch: [Twitch; 2],
    ear_swivel: [Spring; 2],
    ear_swivel_target: [f32; 2],
    ear_swivel_next: [f32; 2],
    glance: Twitch,
    glance_dir: V3,
    sniff: Twitch,
    lick: Twitch,
    tail_flick: Twitch,
    shift: Spring2,
    shift_target: V2,
    shift_next: f32,
    dream: Twitch,
    dream_leg: usize,
    yawn: f32,
    /// How far each paw is from the ground in the gait (for footfall sounds).
    pub footfall: [bool; 4],
}

impl Animator {
    pub fn new(pose: Pose, seed: u32) -> Animator {
        let a = pose.to_array();
        let mut springs = [Spring::default(); POSE_N];
        for i in 0..POSE_N {
            springs[i] = Spring::new(a[i]);
        }
        let mut rng = Rng::new(seed as u64 ^ 0xA11A);
        let twitch = |mean: f32, rng: &mut Rng| Twitch { t: 9.0, len: 0.1, amp: 0.0, next: wait(rng, mean) };
        Animator {
            springs,
            pose,
            time: 0.0,
            seed,
            phase: 0.0,
            walk_w: Spring::new(0.0),
            gait_blend: [Spring::new(1.0), Spring::new(0.0), Spring::new(0.0), Spring::new(0.0)],
            speed: Spring::new(0.0),
            breath_phase: 0.0,
            gaze: Spring2::new(v2(0.0, 0.0)),
            look_yaw: Spring::new(0.0),
            look_pitch: Spring::new(0.0),
            blink: twitch(4.0, &mut rng),
            blink_twice: false,
            slow_blink: 0.0,
            ear_twitch: [twitch(9.0, &mut rng), twitch(9.0, &mut rng)],
            ear_swivel: [Spring::new(0.0), Spring::new(0.0)],
            ear_swivel_target: [0.0; 2],
            ear_swivel_next: [wait(&mut rng, 3.0), wait(&mut rng, 3.0)],
            glance: twitch(7.0, &mut rng),
            glance_dir: v3(1.0, 0.0, 0.0),
            sniff: twitch(12.0, &mut rng),
            lick: twitch(40.0, &mut rng),
            tail_flick: twitch(6.0, &mut rng),
            shift: Spring2::new(v2(0.0, 0.0)),
            shift_target: v2(0.0, 0.0),
            shift_next: wait(&mut rng, 8.0),
            dream: twitch(14.0, &mut rng),
            dream_leg: 0,
            yawn: -1.0,
            footfall: [false; 4],
            rng,
        }
    }

    /// The gait phase (0..1), for sounds and the body's bobbing.
    pub fn phase(&self) -> f32 {
        self.phase
    }

    /// An ear that is flicking right now: −1 the first, 1 the second, 0 none.
    pub fn ear_flick(&self) -> i8 {
        if self.ear_twitch[0].active() {
            -1
        } else if self.ear_twitch[1].active() {
            1
        } else {
            0
        }
    }

    /// A slow, loving blink (the cat's “I trust you”).
    pub fn slow_blink(&mut self) {
        self.slow_blink = 0.0001;
    }

    /// Start a yawn (mouth wide, eyes shut, ears back).
    pub fn yawn(&mut self) {
        if self.yawn < 0.0 {
            self.yawn = 0.0;
        }
    }

    pub fn yawning(&self) -> bool {
        self.yawn >= 0.0
    }

    /// Jump the whole pose (no transition), e.g. after teleporting.
    pub fn snap(&mut self, pose: &Pose) {
        let a = pose.to_array();
        for (s, v) in self.springs.iter_mut().zip(a) {
            *s = Spring::new(v);
        }
        self.pose = *pose;
    }

    /// Advance by `dt` seconds. `view` is the camera direction in the cat frame (for looking at
    /// the viewer).
    pub fn update(&mut self, dt: f32, d: &Drive) -> Pose {
        let dt = dt.clamp(0.0, 0.1);
        self.time += dt;
        let t = self.time;
        let seed = self.seed;
        let mut target = d.pose;

        // ---- gait -----------------------------------------------------------------------
        let speed = self.speed.step(d.speed, 0.25, dt);
        let moving = d.speed > 0.5 || speed > 2.0;
        let w = self.walk_w.step(if moving { 1.0 } else { 0.0 }, if moving { 0.18 } else { 0.35 }, dt);
        let gi = d.gait as usize;
        for (i, g) in self.gait_blend.iter_mut().enumerate() {
            g.step(if i == gi { 1.0 } else { 0.0 }, 0.3, dt);
        }
        let blend: Vec<(f32, GaitParams)> = [Gait::Walk, Gait::Trot, Gait::Run, Gait::Stalk]
            .iter()
            .enumerate()
            .filter(|(i, _)| self.gait_blend[*i].x > 0.01)
            .map(|(i, g)| (self.gait_blend[i].x, gait_params(*g)))
            .collect();
        let total: f32 = blend.iter().map(|b| b.0).sum::<f32>().max(1e-3);
        let mix = |f: &dyn Fn(&GaitParams) -> f32| blend.iter().map(|(bw, p)| bw * f(p)).sum::<f32>() / total;
        let duty = mix(&|p| p.duty);
        let freq = mix(&|p| p.freq.0 + p.freq.1 * speed.abs());
        self.phase = (self.phase + freq * dt * w.max(0.05)).fract();
        if w > 0.01 {
            let stride = speed.abs() * duty / freq.max(0.1);
            let drop = mix(&|p| p.drop);
            let bob = mix(&|p| p.bob);
            let flex = mix(&|p| p.flex);
            let mut gp = target;
            for leg in 0..4 {
                let off = blend.iter().map(|(bw, p)| bw * p.offset[leg]).sum::<f32>() / total;
                let ph = (self.phase + off).fract();
                let front = leg < 2;
                let lift = mix(&|p| p.lift[if front { 0 } else { 1 }]);
                let nx = neutral_x(leg);
                let (x, y, curl, ang);
                if ph < duty {
                    let s = ph / duty;
                    x = nx + stride * (0.5 - s);
                    y = d.pose.feet[leg].y.min(1.8);
                    curl = 0.0;
                    ang = if front { 0.12 + 0.35 * s } else { 0.42 + 0.3 * s };
                    self.footfall[leg] = s < 0.08;
                } else {
                    let s = (ph - duty) / (1.0 - duty);
                    x = nx - stride * 0.5 + stride * ease(s);
                    y = 1.8 + lift * (PI * s).sin().powf(0.8);
                    curl = 0.9 * (PI * s.min(0.8) / 0.8).sin();
                    ang = if front { 0.47 - 0.6 * (PI * s).sin() } else { 0.72 - 0.2 * (PI * s).sin() };
                    self.footfall[leg] = false;
                }
                gp.feet[leg] = v3(x, y, d.pose.feet[leg].z.signum() * if front { 2.6 } else { 3.2 });
                gp.paw_curl[leg] = curl;
                gp.foot_angle[leg] = ang;
            }
            // Body: lower for faster gaits and the stalk, bobbing twice per stride.
            let ph2 = self.phase * TAU * 2.0;
            gp.hip.y = Pose::stand().hip.y - drop - bob * (ph2 + 0.6).cos() * 0.5;
            gp.shoulder.y = Pose::stand().shoulder.y - drop * 0.9 - bob * ph2.cos() * 0.5;
            gp.hip.x = Pose::stand().hip.x - flex * (self.phase * TAU).sin() * 0.5;
            gp.shoulder.x = Pose::stand().shoulder.x + flex * (self.phase * TAU).sin() * 0.5;
            gp.arch = Pose::stand().arch + flex * (self.phase * TAU).cos() * 0.6 - if d.gait == Gait::Stalk { 0.8 } else { 0.0 };
            gp.sag = 0.0;
            gp.roll = 0.0;
            gp.bend = 0.0;
            if d.gait == Gait::Stalk {
                gp.neck = v2(9.5, 5.5);
                gp.head_pitch = 0.0;
            } else {
                // Keep the head steady against the bobbing.
                gp.neck = v2(d.pose.neck.x, d.pose.neck.y + bob * ph2.cos() * 0.3);
            }
            target = target.lerp(&gp, w);
            // Keep the gait's own feet without lag.
            for leg in 0..4 {
                target.feet[leg] = d.pose.feet[leg].lerp(gp.feet[leg], w);
            }
        }

        // ---- breathing and weight shifts ---------------------------------------------------
        self.breath_phase = (self.breath_phase + d.breath / 60.0 * dt).fract();
        let br = (self.breath_phase * TAU).sin();
        let deep = if d.asleep { 0.55 } else { 0.3 };
        target.arch += br * deep * 0.6;
        target.sag += br * deep;
        target.shoulder.y += br * deep * 0.25;
        self.shift_next -= dt;
        if self.shift_next <= 0.0 && !moving {
            self.shift_next = wait(&mut self.rng, if d.asleep { 40.0 } else { 9.0 });
            self.shift_target = v2(self.rng.range(-0.08, 0.08), self.rng.range(-0.4, 0.4));
        }
        let sh = self.shift.step(if moving { v2(0.0, 0.0) } else { self.shift_target }, 1.2, dt);
        target.bend += sh.x;
        target.hip.x += sh.y;
        target.shoulder.x += sh.y * 0.5;

        // ---- tail ----------------------------------------------------------------------------
        let slow = wander(t * 0.23, seed ^ 0x7A11);
        let slow2 = wander(t * 0.31 + 4.0, seed ^ 0x7A12);
        match d.tail {
            TailMode::Posture => {
                target.tail_curve += slow * 0.03;
                target.tail_tip += slow2 * 0.12;
                target.tail_wrap += slow * 0.02;
                target.tail_lift += slow2 * 0.05;
            }
            TailMode::Up => {
                target.tail_lift = 1.25 + slow * 0.08;
                target.tail_curve = -0.05;
                target.tail_tip = 0.9 + slow2 * 0.3;
                target.tail_wrap = 0.02 * (t * 1.3).sin();
            }
            TailMode::Swish => {
                let s = (t * TAU * 0.35 + slow * 1.5).sin();
                target.tail_wrap += s * 0.12;
                target.tail_curve += s * 0.06;
                target.tail_tip += slow2 * 0.2;
            }
            TailMode::Lash => {
                let s = (t * TAU * 1.5 + slow * 2.0).sin();
                target.tail_wrap += s * 0.2;
                target.tail_curve += s * 0.1;
                target.tail_lift += 0.15;
                target.tail_tip += s * 0.3;
            }
            TailMode::Twitch => {
                target.tail_tip += (t * TAU * 3.0).sin() * 0.35 * (0.5 + 0.5 * wander(t * 2.0, seed));
            }
            TailMode::Low => {
                target.tail_lift = target.tail_lift.min(-0.35) + slow * 0.03;
                target.tail_curve = 0.0;
                target.tail_tip = 0.05;
            }
            TailMode::Hang => {
                target.tail_lift = -1.2 + slow * 0.1;
                target.tail_curve = 0.02;
                target.tail_wrap = 0.0;
            }
        }
        if self.tail_flick.tick(dt) {
            let mean = if d.asleep { 25.0 } else { 7.0 - 4.0 * d.arousal };
            self.tail_flick.next = wait(&mut self.rng, mean.max(1.0));
            self.tail_flick.fire(self.rng.range(0.2, 0.45), self.rng.sign() * self.rng.range(0.3, 0.8));
        }
        target.tail_tip += self.tail_flick.bump() * self.tail_flick.amp;

        // ---- ears ----------------------------------------------------------------------------
        for e in 0..2 {
            self.ear_swivel_next[e] -= dt;
            if self.ear_swivel_next[e] <= 0.0 {
                self.ear_swivel_next[e] = wait(&mut self.rng, if d.asleep { 15.0 } else { 3.5 });
                self.ear_swivel_target[e] = if self.rng.chance(0.4) { 0.0 } else { self.rng.range(-0.25, 0.9) };
            }
            let swivel = self.ear_swivel[e].step(self.ear_swivel_target[e], 0.15, dt);
            let base = d.pose.ears[e];
            let ear = &mut target.ears[e];
            match d.ears {
                EarMode::Posture => *ear = Ear { turn: base.turn + swivel * 0.2, ..base },
                EarMode::Forward => *ear = Ear { turn: -0.1 + swivel * 0.1, flat: 0.0, tilt: 0.15 },
                EarMode::Swivel => *ear = Ear { turn: base.turn + swivel * 0.7, ..base },
                EarMode::Side => *ear = Ear { turn: 1.2 + swivel * 0.1, flat: 0.35, tilt: -0.1 },
                EarMode::Flat => *ear = Ear { turn: 1.45, flat: 0.9, tilt: -0.25 },
                EarMode::Back => *ear = Ear { turn: 1.0 + swivel * 0.15, flat: 0.55, tilt: -0.15 },
            }
            if self.ear_twitch[e].tick(dt) {
                self.ear_twitch[e].next = wait(&mut self.rng, if d.asleep { 18.0 } else { 9.0 });
                self.ear_twitch[e].fire(self.rng.range(0.08, 0.16), self.rng.range(0.6, 1.2));
            }
            let b = self.ear_twitch[e].bump() * self.ear_twitch[e].amp;
            ear.turn += b * 0.8;
            ear.flat += b * 0.25;
        }

        // ---- head: looking, glancing, sniffing, licking ------------------------------------
        let head_pos = v3(target.shoulder.x - 0.3 + target.neck.x, target.shoulder.y - 0.6 + target.neck.y, 0.0);
        if self.glance.tick(dt) {
            self.glance.next = wait(&mut self.rng, if d.look.is_some() { 9.0 } else { 5.0 });
            self.glance.fire(self.rng.range(0.6, 2.2), 1.0);
            self.glance_dir = v3(self.rng.range(-0.3, 1.0), self.rng.range(-0.35, 0.4), self.rng.range(-0.9, 0.9)).norm();
        }
        let mut want: Option<V3> = d.look.map(|p| (p - head_pos).norm());
        if self.glance.active() && !d.asleep && !d.direct_head {
            want = Some(self.glance_dir);
        }
        let (mut yaw_t, mut pitch_t) = (0.0, 0.0);
        let mut gaze_t = v2(0.0, 0.0);
        if let Some(dir) = want {
            // Head forward = (cos p · cos y, sin p, −cos p · sin y) for head_yaw y and pitch p.
            let full_yaw = (-dir.z).atan2(dir.x);
            let full_pitch = dir.y.clamp(-1.0, 1.0).asin();
            let k = d.look_head;
            yaw_t = (full_yaw * k).clamp(-1.35, 1.35);
            pitch_t = (full_pitch * k).clamp(-0.7, 0.8);
            // The eyes cover the rest.
            gaze_t = v2(wrap(full_yaw - yaw_t).clamp(-0.6, 0.6), (full_pitch - pitch_t).clamp(-0.5, 0.5));
        }
        // Eyes jump first (saccade), the head follows.
        let g = self.gaze.step(gaze_t + v2(yaw_t - self.look_yaw.x, pitch_t - self.look_pitch.x) * 0.6, 0.05, dt);
        let hy = self.look_yaw.step(yaw_t, 0.32 * d.settle.max(0.3), dt);
        let hp = self.look_pitch.step(pitch_t, 0.32 * d.settle.max(0.3), dt);
        let idle_head = if want.is_none() { 1.0 } else { 0.25 };
        target.head_yaw += hy + wander(t * 0.17, seed ^ 0x4EAD) * 0.12 * idle_head;
        target.head_pitch += hp + wander(t * 0.21 + 7.0, seed ^ 0x4EAE) * 0.06 * idle_head;
        target.head_roll += wander(t * 0.13 + 3.0, seed ^ 0x4EAF) * 0.08 * idle_head;
        target.gaze = v3(1.0, (g.y).tan(), -(g.x).tan()).norm();
        if self.sniff.tick(dt) {
            self.sniff.next = wait(&mut self.rng, if d.asleep { 1e9 } else { 14.0 });
            self.sniff.fire(self.rng.range(0.5, 1.4), 1.0);
        }
        if self.sniff.active() {
            target.head_pitch += (self.sniff.t * TAU * 6.0).sin() * 0.025;
            target.whiskers += 0.3;
        }
        if self.lick.tick(dt) {
            self.lick.next = wait(&mut self.rng, if d.asleep { 1e9 } else { 45.0 });
            self.lick.fire(0.35, 1.0);
        }
        if self.lick.active() {
            target.mouth = target.mouth.max(0.12 * self.lick.bump());
            target.tongue = target.tongue.max(self.lick.bump());
        }

        // ---- eyes -----------------------------------------------------------------------------
        target.pupil = (target.pupil + d.arousal * 0.45 - 0.15).clamp(0.08, 0.95);
        let mut lids = d.lids.min(target.eyes[0].max(target.eyes[1]));
        if self.blink.tick(dt) {
            let mean = if d.lids < 0.6 { 3.0 } else { 4.5 };
            self.blink.next = if self.blink_twice { wait(&mut self.rng, mean) } else if self.rng.chance(0.18) { 0.28 } else { wait(&mut self.rng, mean) };
            self.blink_twice = !self.blink_twice && self.blink.next < 0.3;
            self.blink.fire(self.rng.range(0.11, 0.17), 1.0);
        }
        lids *= 1.0 - self.blink.bump();
        if self.slow_blink > 0.0 {
            self.slow_blink += dt;
            let s = self.slow_blink;
            // Close slowly, hold, open slowly.
            let c = if s < 0.7 { ease(s / 0.7) } else if s < 1.2 { 1.0 } else { 1.0 - ease((s - 1.2) / 0.9) };
            lids *= 1.0 - c * 0.92;
            if s > 2.1 {
                self.slow_blink = 0.0;
            }
        }
        target.eyes = [lids, lids];

        // ---- yawn -----------------------------------------------------------------------------
        if self.yawn >= 0.0 {
            self.yawn += dt;
            let y = self.yawn;
            let open = if y < 0.9 { ease(y / 0.9) } else if y < 1.9 { 1.0 } else { 1.0 - ease((y - 1.9) / 0.6) };
            target.mouth = target.mouth.max(open);
            target.tongue = target.tongue.max(open * 0.4);
            target.head_pitch += open * 0.45;
            target.eyes = [target.eyes[0] * (1.0 - open), target.eyes[1] * (1.0 - open)];
            for e in target.ears.iter_mut() {
                e.turn += open * 0.6;
                e.flat += open * 0.4;
            }
            target.whiskers -= open * 0.4;
            if y > 2.5 {
                self.yawn = -1.0;
            }
        }

        // ---- dreams ---------------------------------------------------------------------------
        if d.asleep {
            if self.dream.tick(dt) {
                self.dream.next = wait(&mut self.rng, 16.0);
                self.dream.fire(self.rng.range(0.15, 1.6), self.rng.range(0.3, 1.0));
                self.dream_leg = self.rng.below(4);
            }
            if self.dream.active() {
                let paddle = (self.dream.t * TAU * 5.0).sin() * self.dream.amp;
                let leg = self.dream_leg;
                target.paw_curl[leg] += paddle.abs() * 0.6;
                if self.dream.len > 1.0 {
                    // A running dream: all paws paddle a little.
                    for l in 0..4 {
                        target.paw_curl[l] += ((self.dream.t * TAU * 4.0) + l as f32).sin().abs() * 0.4;
                    }
                }
                target.whiskers += paddle * 0.5;
                target.mouth = target.mouth.max(paddle.max(0.0) * 0.06);
            }
        }

        // ---- springs ---------------------------------------------------------------------------
        let tgt = target.to_array();
        let mut i = 0;
        let springs = &mut self.springs;
        let settle = d.settle.max(0.05);
        let walking = w > 0.05;
        let mut out = target;
        out.channels(&mut |ch, v| {
            let time = match ch {
                Channel::Body => 0.45,
                Channel::Roll => 0.8,
                Channel::Head => {
                    if d.direct_head {
                        0.04
                    } else {
                        0.3
                    }
                }
                Channel::Tail => 0.5,
                Channel::Foot => {
                    if walking || d.direct_legs {
                        0.03
                    } else {
                        0.32
                    }
                }
                Channel::Ear => 0.09,
                Channel::Lid => 0.05,
                Channel::Pupil => 0.6,
                Channel::Gaze => 0.03,
                Channel::Mouth => 0.08,
                Channel::Puff => 0.25,
            };
            let time = match ch {
                Channel::Lid | Channel::Gaze | Channel::Ear => time,
                _ => time * settle,
            };
            *v = springs[i].step(tgt[i], time, dt);
            i += 1;
        });
        // Paws never sink into the ground.
        for leg in [FL, FR, HL, HR] {
            out.feet[leg].y = out.feet[leg].y.max(1.2);
        }
        self.pose = out;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settles_to_the_target_pose() {
        let mut a = Animator::new(Pose::stand(), 1);
        let mut d = Drive::new(Pose::sit());
        d.breath = 0.0;
        let mut p = Pose::stand();
        for _ in 0..240 {
            p = a.update(1.0 / 60.0, &d);
        }
        assert!((p.hip.y - Pose::sit().hip.y).abs() < 0.5, "{}", p.hip.y);
    }

    #[test]
    fn planted_paws_do_not_slide() {
        let mut a = Animator::new(Pose::stand(), 2);
        let mut d = Drive::new(Pose::stand());
        d.speed = 50.0;
        let dt = 1.0 / 120.0;
        for _ in 0..240 {
            a.update(dt, &d);
        }
        // Over the next frames, a paw on the ground moves backwards at the body's speed.
        let mut checked = 0;
        for _ in 0..120 {
            let before = a.pose.feet;
            a.update(dt, &d);
            for leg in 0..4 {
                if before[leg].y < 1.85 && a.pose.feet[leg].y < 1.85 {
                    let v = (a.pose.feet[leg].x - before[leg].x) / dt;
                    if v < 0.0 {
                        assert!((v + 50.0).abs() < 12.0, "paw speed {v}");
                        checked += 1;
                    }
                }
            }
        }
        assert!(checked > 50);
    }

    #[test]
    fn eyes_blink_sometimes_but_are_mostly_open() {
        let mut a = Animator::new(Pose::stand(), 3);
        let d = Drive::new(Pose::stand());
        let (mut open, mut shut) = (0, 0);
        for _ in 0..60 * 60 {
            let p = a.update(1.0 / 60.0, &d);
            if p.eyes[0] > 0.8 {
                open += 1;
            }
            if p.eyes[0] < 0.3 {
                shut += 1;
            }
        }
        assert!(shut > 5, "never blinked");
        assert!(open > shut * 10);
    }
}
