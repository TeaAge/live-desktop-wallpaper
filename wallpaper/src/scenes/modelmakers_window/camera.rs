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
        // Pick the first member of each trio independently. Its last
        // member must differ from both this start and the following one.
        // This permits random access without a history of prior choices.
        let pick = |salt| {
            let first = |block: u64| if block <= 1 { 0 } else { (mix(block ^ salt) % 3) as usize };
            let block = id / 3;
            let (a, b) = (first(block), first(block + 1));
            let c = if a == b { (a + 2 - (mix(block ^ salt) & 1) as usize) % 3 } else { 3 - a - b };
            [a, 3 - a - c, c][(id % 3) as usize]
        };
        let town = pick(0xfeed);
        let (x, y) = [(364., 173.), (334., 164.), (383., 179.)][town];
        Self { id, seed, family: pick(0), town, x, y, seconds: 108. + (mix(seed) % 2200) as f64 * 0.01 }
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
