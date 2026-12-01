//! Progress shown by the points themselves, driven only by hits of the line, so it is exact:
//! the same hits always give the same picture, no matter whether frames were drawn meanwhile.
//!
//! 1. **Growing**: all points start pale and small. Every hit makes the hit point a little
//!    bigger, until it is [`MAX_SCALE`] times the style's point size. The step per hit is chosen
//!    so the slowest points (hit about once per half-turn) take [`GROW_MINUTES`] minutes.
//! 2. **Purple**: when every point is full size, every hit turns the hit point a bit more dark
//!    purple; [`COLOR_HITS`] hits make it fully purple.
//! 3. **Green**: when every point is fully purple, the same with green.
//! 4. **Red**: when every point is fully green, the same with red. Then it stays red.
//!
//! Point **S** (index [`S_INDEX`]) is a normal point of the windmill with the same size and
//! color as the others, but it is drawn as a thin outline whose inside fills clockwise from
//! 12 o'clock: the filled share is the average size progress of all points (25 % = a quarter).

use crate::mesh::{Color, ProgressLook};

pub const GROW_MINUTES: f64 = 40.0;
pub const COLOR_HITS: u32 = 20;
pub const MIN_SCALE: f32 = 0.3;
pub const MAX_SCALE: f32 = 1.25;
pub const S_INDEX: usize = 0;

const fn hex(rgb: u32) -> Color {
    [((rgb >> 16) & 255) as f32 / 255.0, ((rgb >> 8) & 255) as f32 / 255.0, (rgb & 255) as f32 / 255.0, 1.0]
}
pub const PURPLE: Color = hex(0x5A1A8E);
pub const GREEN: Color = hex(0x1ED65A);
pub const RED: Color = hex(0xFF2A2A);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Grow,
    Purple,
    Green,
    Red,
    Done,
}

impl Phase {
    fn next(self) -> Self {
        match self {
            Phase::Grow => Phase::Purple,
            Phase::Purple => Phase::Green,
            Phase::Green => Phase::Red,
            Phase::Red | Phase::Done => Phase::Done,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Progress {
    pub phase: Phase,
    /// Size progress per point, 0..1.
    size: Vec<f32>,
    /// Hits per point in the current color phase, 0..=COLOR_HITS.
    hits: Vec<u32>,
}

/// Hits a point needs to reach full size at `speed_deg` degrees per second, so that a point hit
/// once per half-turn needs [`GROW_MINUTES`].
pub fn grow_hits(speed_deg: f64) -> u32 {
    let half_turn = 180.0 / speed_deg.max(0.01);
    ((GROW_MINUTES * 60.0 / half_turn).round() as u32).max(1)
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    [0, 1, 2, 3].map(|k| a[k] + (b[k] - a[k]) * t)
}

impl Progress {
    pub fn new(points: usize) -> Self {
        Self { phase: Phase::Grow, size: vec![0.0; points], hits: vec![0; points] }
    }

    /// Follow a change of the point count (new points start at the current phase's beginning).
    pub fn resize(&mut self, points: usize) {
        let full = if self.phase == Phase::Grow { 0.0 } else { 1.0 };
        self.size.resize(points, full);
        self.hits.resize(points, 0);
    }

    /// The line hit point `i`. `grow_hits` from [`grow_hits`] for the current speed.
    pub fn hit(&mut self, i: usize, grow_hits: u32) {
        if i >= self.size.len() {
            self.resize(i + 1);
        }
        match self.phase {
            Phase::Grow => {
                self.size[i] = (self.size[i] + 1.0 / grow_hits.max(1) as f32).min(1.0);
                if self.size.iter().all(|&s| s >= 1.0) {
                    self.phase = Phase::Purple;
                }
            }
            Phase::Purple | Phase::Green | Phase::Red => {
                self.hits[i] = (self.hits[i] + 1).min(COLOR_HITS);
                if self.hits.iter().all(|&h| h >= COLOR_HITS) {
                    self.phase = self.phase.next();
                    if self.phase != Phase::Done {
                        self.hits.iter_mut().for_each(|h| *h = 0);
                    }
                }
            }
            Phase::Done => {}
        }
    }

    pub fn average_size(&self) -> f32 {
        if self.size.is_empty() {
            0.0
        } else {
            self.size.iter().sum::<f32>() / self.size.len() as f32
        }
    }

    fn scale(size: f32) -> f32 {
        MIN_SCALE + (MAX_SCALE - MIN_SCALE) * size
    }

    fn color(&self, i: usize, pale: Color) -> Color {
        let t = self.hits.get(i).copied().unwrap_or(0) as f32 / COLOR_HITS as f32;
        match self.phase {
            Phase::Grow => pale,
            Phase::Purple => mix(pale, PURPLE, t),
            Phase::Green => mix(PURPLE, GREEN, t),
            Phase::Red => mix(GREEN, RED, t),
            Phase::Done => RED,
        }
    }

    /// Colors and sizes for drawing. `pale` is the style's color for unvisited points.
    pub fn look(&self, points: usize, pale: Color) -> ProgressLook {
        let looks = (0..points)
            .map(|i| (self.color(i, pale), Self::scale(self.size.get(i).copied().unwrap_or(0.0))))
            .collect();
        let avg = self.average_size();
        ProgressLook { looks, s_index: S_INDEX, s_fill: avg, s_scale: Self::scale(avg) }
    }

    /// Short German status for the menu and the tooltip.
    pub fn status(&self) -> String {
        let done = self.hits.iter().filter(|&&h| h >= COLOR_HITS).count();
        let n = self.hits.len();
        match self.phase {
            Phase::Grow => format!("Wachsen: {:.0} %", self.average_size() * 100.0),
            Phase::Purple => format!("Lila: {done} von {n} Punkten"),
            Phase::Green => format!("Grün: {done} von {n} Punkten"),
            Phase::Red => format!("Rot: {done} von {n} Punkten"),
            Phase::Done => "Fertig: alle Punkte rot".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grow_hits_match_forty_minutes() {
        // 10 deg/s: a half-turn takes 18 s, 40 min = 2400 s = 133 half-turns.
        assert_eq!(grow_hits(10.0), 133);
        assert_eq!(grow_hits(30.0), 400);
    }

    #[test]
    fn phases_in_order() {
        let n = 3;
        let mut p = Progress::new(n);
        let pale = [0.5, 0.5, 0.5, 0.5];
        // Growing: one hit is a small step.
        p.hit(0, 4);
        assert_eq!(p.phase, Phase::Grow);
        assert!((p.look(n, pale).looks[0].1 - (MIN_SCALE + (MAX_SCALE - MIN_SCALE) * 0.25)).abs() < 1e-6);
        assert!((p.average_size() - 0.25 / 3.0).abs() < 1e-6);
        for _ in 0..4 {
            for i in 0..n {
                p.hit(i, 4);
            }
        }
        assert_eq!(p.phase, Phase::Purple);
        // Purple: 20 hits per point; 10 hits are half way.
        for _ in 0..10 {
            p.hit(1, 4);
        }
        let c = p.look(n, pale).looks[1].0;
        assert!((c[0] - (0.5 + (PURPLE[0] - 0.5) * 0.5)).abs() < 1e-6);
        for _ in 0..COLOR_HITS {
            for i in 0..n {
                p.hit(i, 4);
            }
        }
        assert_eq!(p.phase, Phase::Green);
        assert!(p.look(n, pale).looks.iter().all(|l| l.0 == PURPLE));
        for _ in 0..COLOR_HITS {
            for i in 0..n {
                p.hit(i, 4);
            }
        }
        assert_eq!(p.phase, Phase::Red);
        for _ in 0..COLOR_HITS {
            for i in 0..n {
                p.hit(i, 4);
            }
        }
        assert_eq!(p.phase, Phase::Done);
        assert!(p.look(n, pale).looks.iter().all(|l| l.0 == RED));
    }

    /// Drawing frame by frame or catching up in one go after the desktop was covered must
    /// give the same progress: it depends only on the hits, and they depend only on time.
    #[test]
    fn same_progress_with_and_without_drawing() {
        use windmill_core::{Config, Windmill};
        let run = |chunks: &mut dyn FnMut(usize) -> f64| {
            let mut sim = Windmill::new(Config { speed: 10f64.to_radians(), ..Config::default() }, 1920.0, 1080.0);
            let mut p = Progress::new(sim.points().len());
            let (mut t, mut k) = (0.0, 0);
            while t < 3.0 * 3600.0 {
                let mut left = chunks(k);
                k += 1;
                t += left;
                while left > 1e-9 {
                    let step = left.min(0.25);
                    for e in sim.step(step) {
                        p.hit(e.point, grow_hits(10.0));
                    }
                    left -= step;
                }
            }
            (p.phase, p.size.clone(), p.hits.clone())
        };
        // 66.7 frames per second the whole time ...
        let smooth = run(&mut |_| 0.015);
        // ... versus frames with gaps of 10 minutes (covered desktop) in between.
        let gaps = run(&mut |k| if k % 1000 == 999 { 600.0 } else { 0.015 });
        assert_eq!(smooth.0, gaps.0);
        assert_eq!(smooth.2, gaps.2);
        for (a, b) in smooth.1.iter().zip(&gaps.1) {
            assert!((a - b).abs() < 1e-4);
        }
        // After 3 hours at 10 deg/s every point is fully grown (about 40 minutes).
        assert_ne!(smooth.0, Phase::Grow);
    }

    #[test]
    fn s_shows_average_size() {
        let mut p = Progress::new(4);
        for i in 0..4 {
            p.hit(i, 4); // every point at 25 %
        }
        let look = p.look(4, [0.5; 4]);
        assert!((look.s_fill - 0.25).abs() < 1e-6);
        assert_eq!(look.s_scale, look.looks[1].1);
    }
}
