//! Small vector math, easing, springs and smooth noise.

use core::ops::{Add, AddAssign, Mul, Neg, Sub, SubAssign};

pub const PI: f32 = core::f32::consts::PI;
pub const TAU: f32 = core::f32::consts::TAU;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V2 {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

pub const fn v2(x: f32, y: f32) -> V2 {
    V2 { x, y }
}

pub const fn v3(x: f32, y: f32, z: f32) -> V3 {
    V3 { x, y, z }
}

impl V2 {
    pub fn dot(self, o: V2) -> f32 {
        self.x * o.x + self.y * o.y
    }
    pub fn cross(self, o: V2) -> f32 {
        self.x * o.y - self.y * o.x
    }
    pub fn len(self) -> f32 {
        self.dot(self).sqrt()
    }
    pub fn len2(self) -> f32 {
        self.dot(self)
    }
    pub fn norm(self) -> V2 {
        let l = self.len();
        if l > 1e-9 {
            self * (1.0 / l)
        } else {
            v2(1.0, 0.0)
        }
    }
    pub fn perp(self) -> V2 {
        v2(-self.y, self.x)
    }
    pub fn rot(self, a: f32) -> V2 {
        let (s, c) = a.sin_cos();
        v2(self.x * c - self.y * s, self.x * s + self.y * c)
    }
    pub fn lerp(self, o: V2, t: f32) -> V2 {
        self + (o - self) * t
    }
    pub fn angle(self) -> f32 {
        self.y.atan2(self.x)
    }
    pub fn from_angle(a: f32) -> V2 {
        let (s, c) = a.sin_cos();
        v2(c, s)
    }
}

impl V3 {
    pub fn dot(self, o: V3) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }
    pub fn cross(self, o: V3) -> V3 {
        v3(self.y * o.z - self.z * o.y, self.z * o.x - self.x * o.z, self.x * o.y - self.y * o.x)
    }
    pub fn len(self) -> f32 {
        self.dot(self).sqrt()
    }
    pub fn norm(self) -> V3 {
        let l = self.len();
        if l > 1e-9 {
            self * (1.0 / l)
        } else {
            v3(0.0, 1.0, 0.0)
        }
    }
    pub fn lerp(self, o: V3, t: f32) -> V3 {
        self + (o - self) * t
    }
    pub fn xy(self) -> V2 {
        v2(self.x, self.y)
    }
}

macro_rules! ops {
    ($t:ident, $($f:ident),*) => {
        impl Add for $t {
            type Output = $t;
            fn add(self, o: $t) -> $t { $t { $($f: self.$f + o.$f),* } }
        }
        impl Sub for $t {
            type Output = $t;
            fn sub(self, o: $t) -> $t { $t { $($f: self.$f - o.$f),* } }
        }
        impl Mul<f32> for $t {
            type Output = $t;
            fn mul(self, s: f32) -> $t { $t { $($f: self.$f * s),* } }
        }
        impl Neg for $t {
            type Output = $t;
            fn neg(self) -> $t { $t { $($f: -self.$f),* } }
        }
        impl AddAssign for $t {
            fn add_assign(&mut self, o: $t) { $(self.$f += o.$f;)* }
        }
        impl SubAssign for $t {
            fn sub_assign(&mut self, o: $t) { $(self.$f -= o.$f;)* }
        }
    };
}
ops!(V2, x, y);
ops!(V3, x, y, z);

/// Rotation matrix (rows).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct M3 {
    pub r: [V3; 3],
}

impl Default for M3 {
    fn default() -> Self {
        M3::ID
    }
}

impl M3 {
    pub const ID: M3 = M3 { r: [v3(1.0, 0.0, 0.0), v3(0.0, 1.0, 0.0), v3(0.0, 0.0, 1.0)] };

    pub fn apply(&self, v: V3) -> V3 {
        v3(self.r[0].dot(v), self.r[1].dot(v), self.r[2].dot(v))
    }
    pub fn mul(&self, o: &M3) -> M3 {
        let col = |j: usize| -> V3 {
            match j {
                0 => v3(o.r[0].x, o.r[1].x, o.r[2].x),
                1 => v3(o.r[0].y, o.r[1].y, o.r[2].y),
                _ => v3(o.r[0].z, o.r[1].z, o.r[2].z),
            }
        };
        let row = |i: usize| v3(self.r[i].dot(col(0)), self.r[i].dot(col(1)), self.r[i].dot(col(2)));
        M3 { r: [row(0), row(1), row(2)] }
    }
    /// Rotation about the y axis (yaw; +x turns towards +z).
    pub fn yaw(a: f32) -> M3 {
        let (s, c) = a.sin_cos();
        M3 { r: [v3(c, 0.0, -s), v3(0.0, 1.0, 0.0), v3(s, 0.0, c)] }
    }
    /// Rotation about the z axis (pitch in the side view; +x turns towards +y).
    pub fn pitch(a: f32) -> M3 {
        let (s, c) = a.sin_cos();
        M3 { r: [v3(c, -s, 0.0), v3(s, c, 0.0), v3(0.0, 0.0, 1.0)] }
    }
    /// Rotation about the x axis (roll; +y turns towards +z).
    pub fn roll(a: f32) -> M3 {
        let (s, c) = a.sin_cos();
        M3 { r: [v3(1.0, 0.0, 0.0), v3(0.0, c, -s), v3(0.0, s, c)] }
    }
}

pub fn clamp01(x: f32) -> f32 {
    x.clamp(0.0, 1.0)
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

pub fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = clamp01((x - e0) / (e1 - e0));
    t * t * (3.0 - 2.0 * t)
}

pub fn smooth01(t: f32) -> f32 {
    let t = clamp01(t);
    t * t * (3.0 - 2.0 * t)
}

/// Ease in and out with a softer start (sine).
pub fn ease(t: f32) -> f32 {
    0.5 - 0.5 * (clamp01(t) * PI).cos()
}

/// Angle difference wrapped to -π..π.
pub fn wrap(a: f32) -> f32 {
    let mut a = (a + PI).rem_euclid(TAU) - PI;
    if a < -PI {
        a += TAU;
    }
    a
}

/// Move `x` towards `target` by at most `step`.
pub fn approach(x: f32, target: f32, step: f32) -> f32 {
    if x < target {
        (x + step).min(target)
    } else {
        (x - step).max(target)
    }
}

/// Critically damped spring on one value: smooth, never overshoots, with a velocity so it
/// can be kicked. `time` is roughly the time to settle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spring {
    pub x: f32,
    pub v: f32,
}

impl Spring {
    pub const fn new(x: f32) -> Self {
        Spring { x, v: 0.0 }
    }
    pub fn step(&mut self, target: f32, time: f32, dt: f32) -> f32 {
        let omega = 4.0 / time.max(1e-3);
        // Exact solution of the critically damped oscillator over dt.
        let x = self.x - target;
        let e = (-omega * dt).exp();
        let a = self.v + omega * x;
        self.x = target + (x + a * dt) * e;
        self.v = (self.v - omega * a * dt) * e;
        self.x
    }
    /// Spring with overshoot (damping ratio `zeta` < 1), integrated in small steps.
    pub fn bouncy(&mut self, target: f32, freq: f32, zeta: f32, dt: f32) -> f32 {
        let w = TAU * freq;
        let n = (dt / (1.0 / 240.0)).ceil().max(1.0) as usize;
        let h = dt / n as f32;
        for _ in 0..n {
            let a = -w * w * (self.x - target) - 2.0 * zeta * w * self.v;
            self.v += a * h;
            self.x += self.v * h;
        }
        self.x
    }
}

/// An angle spring (wraps around).
pub fn spring_angle(s: &mut Spring, target: f32, time: f32, dt: f32) -> f32 {
    let t = s.x + wrap(target - s.x);
    s.step(t, time, dt);
    s.x = wrap(s.x);
    s.x
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spring2 {
    pub x: Spring,
    pub y: Spring,
}

impl Spring2 {
    pub fn new(p: V2) -> Self {
        Spring2 { x: Spring::new(p.x), y: Spring::new(p.y) }
    }
    pub fn get(&self) -> V2 {
        v2(self.x.x, self.y.x)
    }
    pub fn step(&mut self, t: V2, time: f32, dt: f32) -> V2 {
        v2(self.x.step(t.x, time, dt), self.y.step(t.y, time, dt))
    }
}

// ---- noise ---------------------------------------------------------------------------------

pub fn hash32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x
}

/// Hash of an integer lattice point to -1..1.
#[inline]
pub fn hash2(ix: i32, iy: i32, seed: u32) -> f32 {
    let h = hash32((ix as u32).wrapping_mul(0x8da6_b343) ^ (iy as u32).wrapping_mul(0xd816_3841) ^ seed.wrapping_mul(0xcb1a_b31f));
    (h >> 8) as f32 * (2.0 / 16_777_216.0) - 1.0
}

/// Smooth 1D value noise, -1..1.
pub fn noise1(x: f32, seed: u32) -> f32 {
    let i = x.floor();
    let f = x - i;
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash2(i as i32, 0, seed);
    let b = hash2(i as i32 + 1, 0, seed);
    a + (b - a) * u
}

/// Smooth 2D value noise, -1..1.
#[inline]
pub fn noise2(x: f32, y: f32, seed: u32) -> f32 {
    let (ix, iy) = (x.floor(), y.floor());
    let (fx, fy) = (x - ix, y - iy);
    let (ux, uy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let (i, j) = (ix as i32, iy as i32);
    let a = hash2(i, j, seed);
    let b = hash2(i + 1, j, seed);
    let c = hash2(i, j + 1, seed);
    let d = hash2(i + 1, j + 1, seed);
    let ab = a + (b - a) * ux;
    let cd = c + (d - c) * ux;
    ab + (cd - ab) * uy
}

/// Two octaves of 1D noise, for organic wandering.
pub fn wander(t: f32, seed: u32) -> f32 {
    noise1(t, seed) * 0.7 + noise1(t * 2.3 + 17.0, seed ^ 0x55) * 0.3
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_settles() {
        let mut s = Spring::new(0.0);
        for _ in 0..200 {
            s.step(10.0, 0.3, 1.0 / 60.0);
        }
        assert!((s.x - 10.0).abs() < 1e-3);
    }

    #[test]
    fn wrap_angles() {
        assert!((wrap(3.0 * PI) - PI).abs() < 1e-5 || (wrap(3.0 * PI) + PI).abs() < 1e-5);
        assert!((wrap(0.5) - 0.5).abs() < 1e-6);
        assert!((wrap(-TAU + 0.1) - 0.1).abs() < 1e-5);
    }

    #[test]
    fn rotations_are_consistent() {
        let p = M3::yaw(PI / 2.0).apply(v3(1.0, 0.0, 0.0));
        assert!((p.z - 1.0).abs() < 1e-6, "{p:?}");
        let q = M3::pitch(PI / 2.0).apply(v3(1.0, 0.0, 0.0));
        assert!((q.y - 1.0).abs() < 1e-6, "{q:?}");
        let m = M3::yaw(0.3).mul(&M3::pitch(0.2));
        let a = m.apply(v3(0.2, 0.5, -0.4));
        let b = M3::yaw(0.3).apply(M3::pitch(0.2).apply(v3(0.2, 0.5, -0.4)));
        assert!((a - b).len() < 1e-5);
    }

    #[test]
    fn noise_is_bounded_and_smooth() {
        let mut last = noise2(0.0, 0.37, 3);
        for i in 1..1000 {
            let n = noise2(i as f32 * 0.01, 0.37, 3);
            assert!((-1.0..=1.0).contains(&n));
            assert!((n - last).abs() < 0.05);
            last = n;
        }
    }
}
