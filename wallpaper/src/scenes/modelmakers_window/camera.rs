//! The glass is a coordinate system. One unit of the room behind it occupies
//! 1/SCALE units of the model. Only the current pair is ever composed in f64.
use std::f64::consts::TAU;

pub(super) const SCALE: f64 = 50.;
pub(super) const HALF_W: f32 = 10.;
pub(super) const HALF_H: f32 = 5.7;

pub(super) fn mix(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct World {
    pub id: u64,
    pub seed: u64,
    pub family: usize,
    pub town: usize,
    pub x: f32,
    pub y: f32,
    pub seconds: f64,
}

impl World {
    pub fn new(id: u64) -> Self {
        let seed = mix(id ^ 0x5ca1e_f01d);
        // Alternate the three desk workshops with the three purpose-built
        // studios. Each group of six visits all of them exactly once. Later
        // groups shuffle the rooms and the desk towns independently.
        let pick = |salt| {
            let slot = (id / 2 % 3) as usize;
            if id < 6 {
                return slot;
            }
            let bits = mix(id / 6 ^ salt);
            (bits as usize % 3 + slot * (1 + (bits >> 32) as usize % 2)) % 3
        };
        let family = if id % 2 == 0 { pick(0x651) } else { 3 + pick(0x19a) };
        let town = if family < 3 { pick(0xfeed) } else { family };
        let (x, y) = [(364., 173.), (334., 164.), (383., 179.), (340., 159.), (294., 169.), (374., 151.)][town];
        Self { id, seed, family, town, x, y, seconds: 108. + (mix(seed) % 2200) as f64 * 0.01 }
    }

    pub fn next(self) -> Self {
        Self::new(self.id.wrapping_add(1))
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct View {
    pub left: f64,
    pub top: f64,
    /// Device pixels per world unit.
    pub scale: f64,
    /// Magnification relative to the opening composition, independent of DPI.
    pub zoom: f64,
}

impl View {
    pub fn at(w: f64, h: f64, room: World, seconds: f64) -> Self {
        let base = (h / 360.).min(w / 570.).max(h / 504.).max(w / 900.);
        let cx = 320. + 33. * ((1.55 - w / h) / 0.9).clamp(0., 1.);
        let u = (seconds / room.seconds).clamp(0., 1.);
        // Integrate a raised cosine with a common floor on log velocity.
        // Rates agree even for neighbours with different durations.
        let slow = 0.014 * room.seconds;
        let l = slow * u + (SCALE.ln() - slow) * (u - (TAU * u).sin() / TAU);
        // exp(ln(SCALE)) can land one ULP short and change the rounding
        // of a projected edge on the last frame of the parent.
        let zoom = if u == 1. { SCALE } else { l.exp() };
        let scale = base * zoom;
        let k = (l / 2.45).min(1.);
        let aim = (1. - k).powi(4) * (1. + 4. * k);
        let x = room.x as f64 + (cx - 320.) / SCALE;
        let y = room.y as f64;
        Self { left: w * 0.5 - scale * (x + (cx - x) * aim), top: h * 0.5 - scale * (y + (180. - y) * aim), scale, zoom }
    }

    pub fn through(self, room: World) -> Self {
        let scale = self.scale / SCALE;
        Self { left: self.left + self.scale * room.x as f64 - 320. * scale, top: self.top + self.scale * room.y as f64 - 180. * scale, scale, zoom: self.zoom / SCALE }
    }
}

#[derive(Default)]
pub(super) struct Journey {
    pub id: u64,
    pub elapsed: f64,
    pub time: f64,
}

impl Journey {
    pub fn advance(&mut self, dt: f64) {
        self.elapsed += dt;
        self.time += dt;
        loop {
            let d = World::new(self.id).seconds;
            if self.elapsed < d {
                break;
            }
            self.elapsed -= d;
            self.id = self.id.wrapping_add(1);
        }
    }
}
