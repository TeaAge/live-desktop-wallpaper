//! The cat's skeleton: a [`Pose`] (a handful of continuous parameters that animation blends
//! smoothly) becomes 3D joint positions in the cat's own frame.
//!
//! Cat frame, in centimetres: x forward, y up, z to the cat's right; the origin is on the
//! ground below the middle of the body. Legs are solved with two-bone IK (elbows bend
//! backwards, knees forwards), the metacarpus/metatarsus follows its own angle, so the same
//! leg can stand, sit on its hock, fold under the chest or reach out for a toy.

use crate::math::*;

pub const TAIL_N: usize = 10;

/// Number of animated values in a [`Pose`].
pub const POSE_N: usize = 54;

/// Groups of pose values that move at different speeds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    Body,
    Roll,
    Head,
    Tail,
    Foot,
    Ear,
    Lid,
    Pupil,
    Gaze,
    Mouth,
    Puff,
}

/// Proportions of one individual cat (all factors around 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Anatomy {
    pub chubby: f32,
    pub legs: f32,
    pub head: f32,
    pub tail: f32,
    pub ears: f32,
    pub eyes: f32,
    /// Fur length.
    pub fluff: f32,
}

impl Default for Anatomy {
    fn default() -> Self {
        Anatomy { chubby: 0.3, legs: 1.0, head: 1.1, tail: 1.0, ears: 1.0, eyes: 1.1, fluff: 1.0 }
    }
}

/// Leg indices.
pub const FL: usize = 0;
pub const FR: usize = 1;
pub const HL: usize = 2;
pub const HR: usize = 3;

pub fn is_front(leg: usize) -> bool {
    leg < 2
}

/// Side of a leg: -1 left, +1 right (z).
pub fn leg_side(leg: usize) -> f32 {
    if leg % 2 == 0 {
        -1.0
    } else {
        1.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ear {
    /// Rotation of the ear opening: 0 forward, 1 sideways, 1.6 backwards.
    pub turn: f32,
    /// Flattened against the head (0..1): scared or angry.
    pub flat: f32,
    /// Forward tilt of the tip (radians).
    pub tilt: f32,
}

impl Default for Ear {
    fn default() -> Self {
        Ear { turn: 0.15, flat: 0.0, tilt: 0.0 }
    }
}

/// Everything the animation controls, in the cat frame. Blended smoothly by springs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    /// Hip joint (x, y).
    pub hip: V2,
    /// Shoulder joint (x, y).
    pub shoulder: V2,
    /// Hump (+) or sway (−) of the back, cm.
    pub arch: f32,
    /// Extra belly sag, cm.
    pub sag: f32,
    /// Sideways bend of the spine (curling up), radians at the chest.
    pub bend: f32,
    /// Lying on the side: 0 upright, π/2 on the left side (right side up), π belly up.
    pub roll: f32,
    /// Head centre relative to the shoulder (x, y).
    pub neck: V2,
    /// Head turned left/right (+ towards the cat's right), up/down, tilted.
    pub head_yaw: f32,
    pub head_pitch: f32,
    pub head_roll: f32,
    /// Tail: lift of the base (radians above backwards-horizontal), curve per segment,
    /// sideways wrap per segment, extra curl of the tip, bottle-brush puff (0..1).
    pub tail_lift: f32,
    pub tail_curve: f32,
    pub tail_wrap: f32,
    pub tail_tip: f32,
    pub tail_puff: f32,
    /// Paw positions in the cat frame.
    pub feet: [V3; 4],
    /// Angle of the metacarpus/metatarsus from vertical (0 standing on toes, π/2 lying flat).
    pub foot_angle: [f32; 4],
    /// Paw bent at the wrist (curled toes when lifted), radians.
    pub paw_curl: [f32; 4],
    pub ears: [Ear; 2],
    /// Eyelids open 0..1 (left, right).
    pub eyes: [f32; 2],
    /// Pupil width 0.08 (slit) .. 0.95 (round).
    pub pupil: f32,
    /// Gaze direction in head coordinates.
    pub gaze: V3,
    /// Mouth open 0..1 and tongue out 0..1.
    pub mouth: f32,
    pub tongue: f32,
    /// Whiskers forward (+) or back (−).
    pub whiskers: f32,
    /// Fur standing up (startled), 0..1.
    pub puff: f32,
}

impl Pose {
    /// Standing on all four, head up, tail relaxed.
    pub fn stand() -> Pose {
        Pose {
            hip: v2(-14.0, 19.5),
            shoulder: v2(13.0, 19.0),
            arch: 0.6,
            sag: 0.0,
            bend: 0.0,
            roll: 0.0,
            neck: v2(8.6, 8.8),
            head_yaw: 0.0,
            head_pitch: -0.05,
            head_roll: 0.0,
            tail_lift: 0.15,
            tail_curve: 0.12,
            tail_wrap: 0.0,
            tail_tip: 0.25,
            tail_puff: 0.0,
            feet: [v3(14.5, 1.8, -3.2), v3(14.5, 1.8, 3.2), v3(-13.0, 1.8, -3.4), v3(-13.0, 1.8, 3.4)],
            foot_angle: [0.12, 0.12, 0.42, 0.42],
            paw_curl: [0.0; 4],
            ears: [Ear::default(); 2],
            eyes: [1.0, 1.0],
            pupil: 0.35,
            gaze: v3(1.0, 0.0, 0.0),
            mouth: 0.0,
            tongue: 0.0,
            whiskers: 0.0,
            puff: 0.0,
        }
    }

    /// Sitting upright on the haunches, front legs straight, tail around the paws.
    pub fn sit() -> Pose {
        let mut p = Pose::stand();
        p.hip = v2(-8.5, 7.2);
        p.shoulder = v2(6.0, 20.5);
        p.arch = 1.1;
        p.neck = v2(5.0, 9.8);
        p.head_pitch = 0.0;
        p.feet = [v3(8.0, 1.8, -2.6), v3(8.0, 1.8, 2.6), v3(-1.5, 1.8, -4.4), v3(-1.5, 1.8, 4.4)];
        p.foot_angle = [0.05, 0.05, 1.45, 1.45];
        p.tail_lift = -0.35;
        p.tail_curve = -0.04;
        p.tail_wrap = 0.33;
        p.tail_tip = 0.2;
        p
    }

    /// Lying like a loaf: paws tucked under the chest, head up.
    pub fn loaf() -> Pose {
        let mut p = Pose::stand();
        p.hip = v2(-12.5, 7.2);
        p.shoulder = v2(11.5, 7.6);
        p.arch = 1.4;
        p.sag = -0.5;
        p.neck = v2(7.0, 10.0);
        p.head_pitch = -0.05;
        p.feet = [v3(12.0, 1.5, -2.4), v3(12.5, 1.5, 2.4), v3(-6.0, 1.6, -4.5), v3(-6.0, 1.6, 4.5)];
        p.foot_angle = [1.5, 1.5, 1.5, 1.5];
        p.paw_curl = [1.2, 1.2, 0.0, 0.0];
        p.tail_lift = -0.15;
        p.tail_curve = 0.02;
        p.tail_wrap = 0.18;
        p.tail_tip = 0.15;
        p
    }

    /// Curled up asleep: nose tucked under the tail.
    pub fn curl() -> Pose {
        let mut p = Pose::loaf();
        p.hip = v2(-10.0, 6.8);
        p.shoulder = v2(10.0, 6.4);
        p.arch = 3.6;
        p.bend = 0.5;
        p.neck = v2(5.5, 4.5);
        p.head_pitch = -0.55;
        p.head_yaw = 0.35;
        p.head_roll = 0.2;
        p.feet = [v3(10.0, 1.5, 1.0), v3(10.5, 1.5, 3.0), v3(-3.0, 1.6, -2.0), v3(-3.0, 1.6, 3.5)];
        p.tail_lift = -0.2;
        p.tail_curve = -0.15;
        p.tail_wrap = 0.36;
        p.tail_tip = 0.1;
        p.eyes = [0.0, 0.0];
        p.ears = [Ear { turn: 0.5, flat: 0.15, tilt: -0.1 }; 2];
        p
    }

    /// Every animated value, in a fixed order (for springs and blending).
    pub fn channels(&mut self, f: &mut impl FnMut(Channel, &mut f32)) {
        use Channel::*;
        f(Body, &mut self.hip.x);
        f(Body, &mut self.hip.y);
        f(Body, &mut self.shoulder.x);
        f(Body, &mut self.shoulder.y);
        f(Body, &mut self.arch);
        f(Body, &mut self.sag);
        f(Body, &mut self.bend);
        f(Roll, &mut self.roll);
        f(Head, &mut self.neck.x);
        f(Head, &mut self.neck.y);
        f(Head, &mut self.head_yaw);
        f(Head, &mut self.head_pitch);
        f(Head, &mut self.head_roll);
        f(Tail, &mut self.tail_lift);
        f(Tail, &mut self.tail_curve);
        f(Tail, &mut self.tail_wrap);
        f(Tail, &mut self.tail_tip);
        f(Puff, &mut self.tail_puff);
        for i in 0..4 {
            f(Foot, &mut self.feet[i].x);
            f(Foot, &mut self.feet[i].y);
            f(Foot, &mut self.feet[i].z);
            f(Foot, &mut self.foot_angle[i]);
            f(Foot, &mut self.paw_curl[i]);
        }
        for e in self.ears.iter_mut() {
            f(Ear, &mut e.turn);
            f(Ear, &mut e.flat);
            f(Ear, &mut e.tilt);
        }
        f(Lid, &mut self.eyes[0]);
        f(Lid, &mut self.eyes[1]);
        f(Pupil, &mut self.pupil);
        f(Gaze, &mut self.gaze.x);
        f(Gaze, &mut self.gaze.y);
        f(Gaze, &mut self.gaze.z);
        f(Mouth, &mut self.mouth);
        f(Mouth, &mut self.tongue);
        f(Ear, &mut self.whiskers);
        f(Puff, &mut self.puff);
    }

    pub fn to_array(&self) -> [f32; POSE_N] {
        let mut out = [0.0; POSE_N];
        let mut i = 0;
        let mut p = *self;
        p.channels(&mut |_, v| {
            out[i] = *v;
            i += 1;
        });
        out
    }

    pub fn from_array(a: &[f32; POSE_N]) -> Pose {
        let mut p = Pose::stand();
        let mut i = 0;
        p.channels(&mut |_, v| {
            *v = a[i];
            i += 1;
        });
        p
    }

    /// Blend towards `o` by `t` (0 = self, 1 = o).
    pub fn lerp(&self, o: &Pose, t: f32) -> Pose {
        let (a, b) = (self.to_array(), o.to_array());
        let mut c = [0.0; POSE_N];
        for i in 0..POSE_N {
            c[i] = a[i] + (b[i] - a[i]) * t;
        }
        Pose::from_array(&c)
    }

    /// The same pose mirrored left/right (curling the other way, the other paw first).
    pub fn mirrored(&self) -> Pose {
        let mut p = *self;
        p.bend = -p.bend;
        p.head_yaw = -p.head_yaw;
        p.head_roll = -p.head_roll;
        p.tail_wrap = -p.tail_wrap;
        p.roll = -p.roll;
        p.gaze.z = -p.gaze.z;
        p.feet = [self.feet[FR], self.feet[FL], self.feet[HR], self.feet[HL]];
        p.foot_angle = [self.foot_angle[FR], self.foot_angle[FL], self.foot_angle[HR], self.foot_angle[HL]];
        p.paw_curl = [self.paw_curl[FR], self.paw_curl[FL], self.paw_curl[HR], self.paw_curl[HL]];
        for f in p.feet.iter_mut() {
            f.z = -f.z;
        }
        p.ears = [self.ears[1], self.ears[0]];
        p.eyes = [self.eyes[1], self.eyes[0]];
        p
    }

    /// Low hunting crouch: belly near the ground, head forward, weight on the hind legs.
    pub fn crouch() -> Pose {
        let mut p = Pose::stand();
        p.hip = v2(-12.5, 11.5);
        p.shoulder = v2(12.0, 10.5);
        p.arch = 1.6;
        p.sag = -1.0;
        p.neck = v2(9.0, 6.0);
        p.head_pitch = 0.05;
        p.feet = [v3(13.5, 1.6, -2.8), v3(14.0, 1.6, 2.8), v3(-9.0, 1.7, -3.6), v3(-9.0, 1.7, 3.6)];
        p.foot_angle = [0.55, 0.55, 1.15, 1.15];
        p.tail_lift = -0.25;
        p.tail_curve = -0.02;
        p.tail_tip = 0.35;
        p.ears = [Ear { turn: -0.1, flat: 0.0, tilt: 0.15 }; 2];
        p.pupil = 0.75;
        p.whiskers = 0.8;
        p
    }

    /// Lying like a sphinx: front legs stretched out in front, head up.
    pub fn sphinx() -> Pose {
        let mut p = Pose::loaf();
        p.shoulder = v2(11.0, 8.2);
        p.neck = v2(7.5, 10.5);
        p.feet = [v3(22.5, 1.3, -2.6), v3(21.5, 1.3, 2.6), v3(-6.0, 1.6, -4.5), v3(-6.0, 1.6, 4.5)];
        p.foot_angle = [1.52, 1.52, 1.5, 1.5];
        p.paw_curl = [-0.1, -0.1, 0.0, 0.0];
        p
    }

    /// Lying on the back, paws in the air (trust, or a trap).
    pub fn belly_up() -> Pose {
        let mut p = Pose::side();
        p.roll = 2.55;
        p.bend = 0.25;
        p.hip = v2(-13.0, 9.0);
        p.shoulder = v2(12.0, 9.0);
        p.neck = v2(9.0, 3.5);
        p.head_pitch = 0.2;
        p.head_roll = 1.7;
        p.feet = [v3(17.0, 17.0, -4.0), v3(16.0, 18.0, 5.0), v3(-8.0, 18.0, -6.0), v3(-10.0, 17.0, 6.0)];
        p.foot_angle = [0.9, 1.0, 1.1, 1.0];
        p.paw_curl = [1.1, 1.1, 0.7, 0.7];
        p.tail_lift = -0.1;
        p.tail_curve = 0.1;
        p.eyes = [0.8, 0.8];
        p
    }

    /// The big front stretch: paws far forward, chest down, rear up.
    pub fn stretch_front() -> Pose {
        let mut p = Pose::stand();
        p.hip = v2(-12.0, 20.5);
        p.shoulder = v2(14.0, 8.5);
        p.arch = -2.2;
        p.sag = -1.0;
        p.neck = v2(8.5, 5.0);
        p.head_pitch = 0.25;
        p.feet = [v3(28.0, 1.3, -2.6), v3(27.0, 1.3, 2.6), v3(-12.0, 1.8, -3.4), v3(-12.0, 1.8, 3.4)];
        p.foot_angle = [1.5, 1.5, 0.5, 0.5];
        p.paw_curl = [-0.2, -0.2, 0.0, 0.0];
        p.tail_lift = 0.7;
        p.tail_curve = 0.06;
        p.tail_tip = 0.1;
        p.ears = [Ear { turn: 0.6, flat: 0.25, tilt: -0.1 }; 2];
        p.eyes = [0.25, 0.25];
        p
    }

    /// Stretching the hind legs: front up, one hind leg stretched far back.
    pub fn stretch_back() -> Pose {
        let mut p = Pose::stand();
        p.hip = v2(-13.0, 17.5);
        p.shoulder = v2(13.0, 21.0);
        p.arch = -0.6;
        p.neck = v2(9.5, 9.5);
        p.head_pitch = 0.2;
        p.feet = [v3(13.0, 1.8, -3.0), v3(13.0, 1.8, 3.0), v3(-24.0, 3.0, -3.6), v3(-14.0, 1.8, 3.4)];
        p.foot_angle = [0.05, 0.05, 1.3, 0.5];
        p.paw_curl = [0.0, 0.0, -0.4, 0.0];
        p.tail_lift = 0.35;
        p.eyes = [0.4, 0.4];
        p
    }

    /// Up on the hind legs, front paws high (batting at something above).
    pub fn rear_up() -> Pose {
        let mut p = Pose::stand();
        p.hip = v2(-9.0, 15.0);
        p.shoulder = v2(-1.0, 37.0);
        p.arch = 1.0;
        p.neck = v2(6.0, 8.0);
        p.head_pitch = 0.45;
        p.feet = [v3(8.0, 42.0, -3.0), v3(6.0, 39.0, 3.0), v3(-4.0, 1.8, -3.6), v3(-4.5, 1.8, 3.6)];
        p.foot_angle = [0.9, 0.9, 1.0, 1.0];
        p.paw_curl = [0.6, 0.6, 0.0, 0.0];
        p.tail_lift = -0.2;
        p.tail_curve = -0.05;
        p.pupil = 0.8;
        p
    }

    /// Startled “Halloween cat”: tall, back arched high, fur on end.
    pub fn scared() -> Pose {
        let mut p = Pose::stand();
        p.hip = v2(-12.0, 21.0);
        p.shoulder = v2(11.5, 20.0);
        p.arch = 5.5;
        p.neck = v2(7.5, 5.5);
        p.head_pitch = -0.1;
        p.feet = [v3(11.0, 1.8, -3.2), v3(11.0, 1.8, 3.2), v3(-10.0, 1.8, -3.4), v3(-10.0, 1.8, 3.4)];
        p.foot_angle = [0.05, 0.05, 0.25, 0.25];
        p.tail_lift = 1.1;
        p.tail_curve = -0.18;
        p.tail_tip = -0.3;
        p.tail_puff = 1.0;
        p.puff = 1.0;
        p.ears = [Ear { turn: 1.2, flat: 0.85, tilt: -0.2 }; 2];
        p.pupil = 0.95;
        p.mouth = 0.35;
        p.whiskers = -0.7;
        p
    }

    /// Sitting with one hind leg raised high (grooming the inside of the leg).
    pub fn groom_leg() -> Pose {
        let mut p = Pose::sit();
        p.hip = v2(-8.0, 6.0);
        p.shoulder = v2(4.5, 17.0);
        p.arch = 2.5;
        p.neck = v2(5.5, 3.0);
        p.head_pitch = -0.9;
        p.head_yaw = 0.35;
        p.feet[HR] = v3(4.0, 24.0, 6.0);
        p.foot_angle[HR] = 0.4;
        p.paw_curl[HR] = 0.4;
        p.feet[FR] = v3(7.0, 1.8, 3.2);
        p.tail_wrap = 0.05;
        p.tail_lift = -0.6;
        p.eyes = [0.35, 0.35];
        p
    }

    /// Lying stretched out on the side (back to the viewer when roll > 0).
    pub fn side() -> Pose {
        let mut p = Pose::stand();
        p.hip = v2(-14.0, 9.0);
        p.shoulder = v2(13.0, 9.0);
        p.arch = 0.2;
        p.roll = 1.45;
        p.neck = v2(9.5, 2.5);
        p.head_pitch = -0.25;
        p.head_roll = 0.9;
        p.feet = [v3(22.0, 9.0, 6.5), v3(23.0, 8.5, 10.0), v3(-22.0, 9.0, 7.5), v3(-20.0, 9.0, 11.0)];
        p.foot_angle = [0.6, 0.6, 0.9, 0.9];
        p.paw_curl = [0.5; 4];
        p.tail_lift = -0.05;
        p.tail_curve = 0.06;
        p.eyes = [0.0, 0.0];
        p
    }
}

/// Resolved joints in the cat frame.
#[derive(Clone, Debug, Default)]
pub struct Skeleton {
    /// Body balls/cones: haunch, lumbar, belly, thorax, chest (centre, radius).
    pub body: [(V3, f32); 5],
    /// Neck from the chest to the head.
    pub neck: [(V3, f32); 2],
    pub head: V3,
    /// Head orientation (rows map head coordinates into the cat frame when applied via
    /// [`M3::apply`]).
    pub head_rot: M3,
    pub head_scale: f32,
    /// Tail points from the base, and radii.
    pub tail: [V3; TAIL_N],
    pub tail_r: [f32; TAIL_N],
    /// Per leg: top joint, elbow/knee, wrist/hock, paw.
    pub legs: [[V3; 4]; 4],
    pub leg_r: [[f32; 4]; 4],
    /// Unit vector pointing to the back (dorsal) side of the trunk.
    pub up: V3,
}

/// Lengths of the leg bones (cm): upper, lower, foot.
pub fn bones(leg: usize, a: &Anatomy) -> [f32; 3] {
    if is_front(leg) {
        [8.6 * a.legs, 8.2 * a.legs, 2.6 * a.legs]
    } else {
        [9.2 * a.legs, 9.6 * a.legs, 7.2 * a.legs]
    }
}

/// Two-bone IK: from `root` to `target` with bone lengths `l1`, `l2`, bending towards `pole`.
pub fn ik(root: V3, target: V3, l1: f32, l2: f32, pole: V3) -> (V3, V3) {
    let d = target - root;
    let dist = d.len().clamp((l1 - l2).abs() + 0.01, l1 + l2 - 0.001);
    let dir = d.norm();
    let end = root + dir * dist;
    // Law of cosines: angle at the root.
    let cos_a = ((l1 * l1 + dist * dist - l2 * l2) / (2.0 * l1 * dist)).clamp(-1.0, 1.0);
    let sin_a = (1.0 - cos_a * cos_a).sqrt();
    let mut side = pole - dir * pole.dot(dir);
    if side.len() < 1e-4 {
        side = v3(0.0, 1.0, 0.0) - dir * dir.y;
    }
    let side = side.norm();
    let mid = root + dir * (l1 * cos_a) + side * (l1 * sin_a);
    (mid, end)
}

impl Skeleton {
    pub fn build(p: &Pose, a: &Anatomy) -> Skeleton {
        let mut s = Skeleton::default();
        let hip = v3(p.hip.x, p.hip.y, 0.0);
        let sho = v3(p.shoulder.x, p.shoulder.y, 0.0);
        let axis = (sho - hip).norm();
        let up = v3(-axis.y, axis.x, 0.0);
        s.up = up;
        let ch = a.chubby;
        // Sideways bend (curling): the front half swings towards +z.
        let bend = |t: f32, v: V3| -> V3 {
            let off = (t * t) * p.bend * 9.0;
            v3(v.x - off.abs() * 0.25 * t, v.y, v.z + off)
        };
        let lerp3 = |t: f32| hip.lerp(sho, t);
        s.body[0] = (bend(0.0, hip - axis * 1.2 + up * 0.8), 6.6 + ch * 0.8);
        s.body[1] = (bend(0.33, lerp3(0.33) + up * (p.arch + 0.6)), 6.2 + ch * 0.9);
        s.body[2] = (bend(0.3, lerp3(0.3) - up * (2.6 + p.sag + ch * 0.8)), 5.5 + ch * 1.0);
        s.body[3] = (bend(0.7, lerp3(0.7) + up * (p.arch * 0.55 + 0.3)), 6.8 + ch * 0.6);
        s.body[4] = (bend(1.0, sho - axis * 0.3 - up * 0.6), 7.2 + ch * 0.4);
        let chest = s.body[4].0;
        let head = chest + v3(p.neck.x, p.neck.y, p.bend * 9.0 * 0.6);
        s.head = head;
        s.head_scale = a.head;
        let body_yaw = p.bend * 1.2;
        s.head_rot = M3::yaw(-(p.head_yaw + body_yaw)).mul(&M3::pitch(p.head_pitch)).mul(&M3::roll(p.head_roll));
        let neck_base = chest + axis * 2.5 + up * 2.6;
        let neck_top = head + s.head_rot.apply(v3(-2.6, -1.2, 0.0)) * a.head;
        s.neck = [(neck_base, 5.0), (neck_top, 3.4 * a.head)];

        // Tail: a chain from the top of the haunch.
        let base = s.body[0].0 - axis * 4.4 + up * 2.0;
        let seg = 2.9 * a.tail;
        let mut dir_angle = PI - p.tail_lift; // in the x/y plane, measured from +x
        let mut side_angle = 0.0f32;
        let mut pt = base;
        for i in 0..TAIL_N {
            s.tail[i] = pt;
            let t = i as f32 / (TAIL_N - 1) as f32;
            s.tail_r[i] = (2.0 - 0.65 * t) * (1.0 + p.tail_puff * 1.2) * (0.9 + 0.1 * a.fluff);
            let curve = p.tail_curve + if i >= TAIL_N - 4 { p.tail_tip * 0.6 } else { 0.0 };
            dir_angle -= curve;
            side_angle += p.tail_wrap;
            let flat = v3(dir_angle.cos(), dir_angle.sin(), 0.0);
            // Wrap around the body: rotate the horizontal part towards +z.
            let d = v3(flat.x * side_angle.cos(), flat.y, flat.x.abs() * side_angle.sin());
            pt += d.norm() * seg;
            // The tail rests on the ground instead of going into it.
            let floor = 1.3 * (1.0 + p.tail_puff);
            if pt.y < floor {
                pt.y = floor;
            }
        }

        // Legs.
        for leg in 0..4 {
            let side = leg_side(leg);
            let front = is_front(leg);
            let [l1, l2, l3] = bones(leg, a);
            let top = if front { sho + v3(0.4, -0.6, side * 2.2) } else { hip + v3(-0.6, 0.0, side * 2.6) };
            let top = if front { bend(1.0, top) } else { top };
            let paw = p.feet[leg];
            // The foot bone points up from the paw, tilted back by foot_angle.
            let fa = p.foot_angle[leg];
            let back = if front { -1.0 } else { -1.0 };
            let foot_dir = v3(back * fa.sin(), fa.cos(), 0.0);
            let low = paw + foot_dir * l3;
            let pole = if front { v3(-1.0, -0.2, side * 0.15) } else { v3(1.0, 0.1, side * 0.2) };
            let (mid, low) = ik(top, low, l1, l2, pole);
            s.legs[leg] = [top, mid, low, paw];
            s.leg_r[leg] = if front { [3.1, 2.1, 1.65, 1.75] } else { [4.4, 2.5, 1.7, 1.85] };
            if front {
                // The upper arm is thick where it meets the chest.
                s.leg_r[leg][0] += ch * 0.3;
            } else {
                s.leg_r[leg][0] += ch * 0.6;
            }
        }

        // Lying on the side or back: roll everything around the spine.
        if p.roll.abs() > 1e-3 {
            let pivot = v3(0.0, hip.y.min(sho.y), 0.0);
            let r = M3::roll(p.roll);
            let rot = |v: V3| r.apply(v - pivot) + pivot;
            for b in s.body.iter_mut() {
                b.0 = rot(b.0);
            }
            for n in s.neck.iter_mut() {
                n.0 = rot(n.0);
            }
            s.head = rot(s.head);
            s.head_rot = r.mul(&s.head_rot);
            for t in s.tail.iter_mut() {
                *t = rot(*t);
            }
            for l in s.legs.iter_mut() {
                for j in l.iter_mut() {
                    *j = rot(*j);
                }
            }
            s.up = r.apply(s.up);
            // Rest on the ground.
            let mut low = f32::MAX;
            for b in &s.body {
                low = low.min(b.0.y - b.1);
            }
            let lift = 0.3 - low;
            for b in s.body.iter_mut() {
                b.0.y += lift;
            }
            for n in s.neck.iter_mut() {
                n.0.y += lift;
            }
            s.head.y += lift;
            for t in s.tail.iter_mut() {
                t.y += lift;
            }
            for l in s.legs.iter_mut() {
                for j in l.iter_mut() {
                    j.y += lift;
                }
            }
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pose_round_trips_through_an_array() {
        let mut n = 0;
        Pose::stand().channels(&mut |_, _| n += 1);
        assert_eq!(n, POSE_N);
        let p = Pose::curl();
        assert_eq!(Pose::from_array(&p.to_array()), p);
        let m = Pose::stand().lerp(&Pose::sit(), 0.5);
        assert!((m.hip.y - (19.5 + 7.2) / 2.0).abs() < 1e-4);
    }

    #[test]
    fn ik_reaches_and_keeps_lengths() {
        let (m, e) = ik(v3(0.0, 20.0, 0.0), v3(2.0, 5.0, 0.0), 9.0, 9.0, v3(1.0, 0.0, 0.0));
        assert!(((m - v3(0.0, 20.0, 0.0)).len() - 9.0).abs() < 1e-3);
        assert!(((e - m).len() - 9.0).abs() < 1e-3);
        assert!((e - v3(2.0, 5.0, 0.0)).len() < 1e-3);
        assert!(m.x > 1.0, "knee bends towards the pole: {m:?}");
    }

    #[test]
    fn standing_paws_touch_the_ground_and_legs_have_their_lengths() {
        let a = Anatomy::default();
        let s = Skeleton::build(&Pose::stand(), &a);
        for leg in 0..4 {
            let [l1, l2, _] = bones(leg, &a);
            let j = s.legs[leg];
            assert!((j[3].y - 1.8).abs() < 1e-3);
            assert!(((j[1] - j[0]).len() - l1).abs() < 0.05, "leg {leg}");
            assert!(((j[2] - j[1]).len() - l2).abs() < 0.05, "leg {leg}");
        }
        // Elbows point back, knees forward.
        assert!(s.legs[FL][1].x < s.legs[FL][0].x);
        assert!(s.legs[HL][1].x > s.legs[HL][0].x);
    }
}
