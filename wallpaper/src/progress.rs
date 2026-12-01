//! Progress shown by the points themselves, driven only by hits of the line, so it is exact:
//! the same hits always give the same picture, no matter whether frames were drawn meanwhile.
//! It works like an odometer with three wheels.
//!
//! 1. **Growing**: all points start pale and small. Every hit makes the hit point a little
//!    bigger, until it is [`MAX_SCALE`] times the style's point size. The step per hit is chosen
//!    so the slowest points (hit about once per half-turn) take [`GROW_MINUTES`] minutes.
//! 2. **Purple rounds**: once every point is full size, every hit turns the hit point a bit more
//!    dark purple; [`PURPLE_HITS`] hits make it fully purple. When *all* points are fully purple,
//!    one random point gets a **green blessing** and all points turn pale again.
//! 3. **Green core**: green is not a tint. A blessed point keeps a green core in the middle of
//!    the ball; every blessing makes the core bigger ([`GREEN_BLESSINGS`] for the biggest core).
//!    Around the core the ball looks like every other ball (pale, filling with purple). The
//!    green stays through the purple rounds.
//! 4. **Red**: when *all* points have the biggest green core, all cores go and the points turn
//!    pale, and one random point gets a **red blessing**. Red is kept for good: it shifts the
//!    point's purple towards red, so its purple is a bit redder from then on.
//!    [`RED_BLESSINGS`] blessings give full red. When every point is fully red, it is done.
//!
//! The random choice is a fixed pseudo-random sequence (always among the points that still
//! can take a blessing), so the result depends on the hits only.
//!
//! Point **S** (index [`S_INDEX`]) is a normal point of the windmill with the same size and
//! colors as the others, but drawn as a thin outline whose inside fills clockwise from
//! 12 o'clock: the filled share is the average size progress of all points (25 % = a quarter).

use crate::mesh::{Color, PointLook, ProgressLook};

pub const GROW_MINUTES: f64 = 40.0;
pub const PURPLE_HITS: u32 = 20;
pub const GREEN_BLESSINGS: u32 = 20;
pub const RED_BLESSINGS: u32 = 3;
pub const MIN_SCALE: f32 = 0.3;
pub const MAX_SCALE: f32 = 1.25;
/// Radius of the biggest green core relative to the ball, so a purple rim always shows.
pub const MAX_CORE: f32 = 0.75;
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
    /// Purple rounds with green and red blessings.
    Rounds,
    Done,
}

#[derive(Clone, Debug)]
pub struct Progress {
    pub phase: Phase,
    /// Size progress per point, 0..1.
    size: Vec<f32>,
    /// Hits in the current purple round, 0..=PURPLE_HITS.
    purple: Vec<u32>,
    /// Green blessings since the last red blessing, 0..=GREEN_BLESSINGS.
    green: Vec<u32>,
    /// Red blessings, 0..=RED_BLESSINGS (kept for good).
    red: Vec<u32>,
    /// Totals, for the status text.
    pub rounds: u64,
    pub green_total: u64,
    rng: u64,
}

/// Hits a point needs to reach full size at `speed_deg` degrees per second, so that a point hit
/// once per half-turn needs [`GROW_MINUTES`].
pub fn grow_hits(speed_deg: f64) -> u32 {
    let half_turn = 180.0 / speed_deg.max(0.01);
    ((GROW_MINUTES * 60.0 / half_turn).round() as u32).max(1)
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    if t >= 1.0 {
        return b;
    }
    [0, 1, 2, 3].map(|k| a[k] + (b[k] - a[k]) * t)
}

impl Progress {
    pub fn new(points: usize) -> Self {
        Self {
            phase: Phase::Grow,
            size: vec![0.0; points],
            purple: vec![0; points],
            green: vec![0; points],
            red: vec![0; points],
            rounds: 0,
            green_total: 0,
            rng: 0x5EED_0F_57A7E,
        }
    }

    /// Follow a change of the point count. New points start small in the growing phase and
    /// full size, pale and without blessings afterwards.
    pub fn resize(&mut self, points: usize) {
        let full = if self.phase == Phase::Grow { 0.0 } else { 1.0 };
        self.size.resize(points, full);
        self.purple.resize(points, 0);
        self.green.resize(points, 0);
        self.red.resize(points, 0);
    }

    /// SplitMix64: a fixed sequence, so the "random" choices are reproducible.
    fn random_below(&mut self, n: usize) -> usize {
        self.rng = self.rng.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.rng;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        (z % n.max(1) as u64) as usize
    }

    /// A random point whose `level` is below `max`, if any.
    fn pick(&mut self, level: fn(&Self) -> &Vec<u32>, max: u32) -> Option<usize> {
        let open: Vec<usize> = (0..level(self).len()).filter(|&i| level(self)[i] < max).collect();
        if open.is_empty() {
            return None;
        }
        let k = self.random_below(open.len());
        Some(open[k])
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
                    self.phase = Phase::Rounds;
                }
            }
            Phase::Rounds => {
                self.purple[i] = (self.purple[i] + 1).min(PURPLE_HITS);
                if self.purple.iter().all(|&p| p >= PURPLE_HITS) {
                    self.end_round();
                }
            }
            Phase::Done => {}
        }
    }

    /// All points are fully purple: one green blessing, everything pale again. If that made
    /// every core full: cores go, one red blessing.
    fn end_round(&mut self) {
        self.rounds += 1;
        self.purple.iter_mut().for_each(|p| *p = 0);
        if let Some(g) = self.pick(|s| &s.green, GREEN_BLESSINGS) {
            self.green[g] += 1;
            self.green_total += 1;
        }
        if self.green.iter().all(|&g| g >= GREEN_BLESSINGS) {
            self.green.iter_mut().for_each(|g| *g = 0);
            if let Some(r) = self.pick(|s| &s.red, RED_BLESSINGS) {
                self.red[r] += 1;
            }
            if self.red.iter().all(|&r| r >= RED_BLESSINGS) {
                self.phase = Phase::Done;
            }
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

    fn point_look(&self, i: usize, pale: Color) -> PointLook {
        let scale = Self::scale(self.size.get(i).copied().unwrap_or(0.0));
        let red = self.red.get(i).copied().unwrap_or(0) as f32 / RED_BLESSINGS as f32;
        let purple = mix(PURPLE, RED, red); // the point's own purple, redder with every red blessing
        let (color, core) = match self.phase {
            Phase::Grow => (pale, 0.0),
            Phase::Rounds => {
                let t = self.purple.get(i).copied().unwrap_or(0) as f32 / PURPLE_HITS as f32;
                let g = self.green.get(i).copied().unwrap_or(0) as f32 / GREEN_BLESSINGS as f32;
                (mix(pale, purple, t), g * MAX_CORE)
            }
            Phase::Done => (purple, 0.0),
        };
        PointLook { color, scale, core, core_color: GREEN }
    }

    /// Colors and sizes for drawing. `pale` is the style's color for unvisited points.
    pub fn look(&self, points: usize, pale: Color) -> ProgressLook {
        let looks = (0..points).map(|i| self.point_look(i, pale)).collect();
        let avg = self.average_size();
        ProgressLook { looks, s_index: S_INDEX, s_fill: avg, s_scale: Self::scale(avg) }
    }

    /// Short German status for the menu and the tooltip.
    pub fn status(&self) -> String {
        let n = self.size.len();
        match self.phase {
            Phase::Grow => format!("Wachsen: {:.0} %", self.average_size() * 100.0),
            Phase::Rounds => {
                let done = self.purple.iter().filter(|&&p| p >= PURPLE_HITS).count();
                let green: u32 = self.green.iter().sum();
                let red: u32 = self.red.iter().sum();
                format!(
                    "Lila {done}/{n} · Grün {green}/{} · Rot {red}/{}",
                    n as u32 * GREEN_BLESSINGS,
                    n as u32 * RED_BLESSINGS
                )
            }
            Phase::Done => "Fertig: alle Punkte ganz rot".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PALE: Color = [0.5, 0.5, 0.5, 0.5];

    fn full_round(p: &mut Progress) {
        for _ in 0..PURPLE_HITS {
            for i in 0..p.size.len() {
                p.hit(i, 1);
            }
        }
    }

    #[test]
    fn grow_hits_match_forty_minutes() {
        // 10 deg/s: a half-turn takes 18 s, 40 min = 2400 s = 133 half-turns.
        assert_eq!(grow_hits(10.0), 133);
        assert_eq!(grow_hits(30.0), 400);
    }

    #[test]
    fn growing_then_purple() {
        let n = 3;
        let mut p = Progress::new(n);
        p.hit(0, 4);
        assert_eq!(p.phase, Phase::Grow);
        assert!((p.look(n, PALE).looks[0].scale - (MIN_SCALE + (MAX_SCALE - MIN_SCALE) * 0.25)).abs() < 1e-6);
        for _ in 0..4 {
            for i in 0..n {
                p.hit(i, 4);
            }
        }
        assert_eq!(p.phase, Phase::Rounds);
        // 10 of 20 purple hits: half way from pale to purple.
        for _ in 0..10 {
            p.hit(1, 4);
        }
        let c = p.look(n, PALE).looks[1].color;
        assert!((c[0] - (0.5 + (PURPLE[0] - 0.5) * 0.5)).abs() < 1e-6);
    }

    #[test]
    fn round_gives_one_green_blessing_and_pales_everything() {
        let n = 4;
        let mut p = Progress::new(n);
        p.phase = Phase::Rounds;
        p.size = vec![1.0; n];
        full_round(&mut p);
        assert_eq!(p.green.iter().sum::<u32>(), 1);
        let look = p.look(n, PALE);
        assert!(look.looks.iter().all(|l| l.color == PALE), "all pale again");
        let blessed: Vec<_> = look.looks.iter().filter(|l| l.core > 0.0).collect();
        assert_eq!(blessed.len(), 1);
        assert!((blessed[0].core - MAX_CORE / GREEN_BLESSINGS as f32).abs() < 1e-6);
        // The core stays while the ball around it turns purple again.
        let g = p.green.iter().position(|&g| g == 1).unwrap();
        for _ in 0..5 {
            p.hit(g, 1);
        }
        let l = p.look(n, PALE).looks[g];
        assert!(l.core > 0.0 && l.color != PALE);
    }

    #[test]
    fn full_green_gives_red_that_stays() {
        let n = 2;
        let mut p = Progress::new(n);
        p.phase = Phase::Rounds;
        p.size = vec![1.0; n];
        // Every point needs GREEN_BLESSINGS, one per round.
        for _ in 0..(n as u32 * GREEN_BLESSINGS) {
            full_round(&mut p);
        }
        assert_eq!(p.green, vec![0; n], "cores gone");
        assert_eq!(p.red.iter().sum::<u32>(), 1);
        let r = p.red.iter().position(|&r| r == 1).unwrap();
        // Its purple is redder from now on.
        full_round(&mut p); // (also blesses green, irrelevant here)
        for _ in 0..PURPLE_HITS {
            p.hit(r, 1);
        }
        let c = p.look(n, PALE).looks[r].color;
        let expected = mix(PURPLE, RED, 1.0 / RED_BLESSINGS as f32);
        assert!((c[0] - expected[0]).abs() < 1e-6 && (c[2] - expected[2]).abs() < 1e-6);
    }

    #[test]
    fn done_after_all_red() {
        let n = 2;
        let mut p = Progress::new(n);
        p.phase = Phase::Rounds;
        p.size = vec![1.0; n];
        let rounds = n as u32 * GREEN_BLESSINGS * n as u32 * RED_BLESSINGS;
        for _ in 0..rounds {
            full_round(&mut p);
        }
        assert_eq!(p.phase, Phase::Done);
        assert_eq!(p.red, vec![RED_BLESSINGS; n]);
        assert!(p.look(n, PALE).looks.iter().all(|l| l.color == RED));
    }

    /// Drawing frame by frame or catching up in one go after the desktop was covered must
    /// give the same progress: it depends only on the hits, and they depend only on time.
    #[test]
    fn same_progress_with_and_without_drawing() {
        use windmill_core::{Config, Windmill};
        // Time in ticks of one frame (15 ms), so both runs end at exactly the same moment.
        const TOTAL: u64 = 4 * 3600 * 1000 / 15;
        let run = |chunks: &mut dyn FnMut(usize) -> u64| {
            let mut sim = Windmill::new(Config { speed: 10f64.to_radians(), ..Config::default() }, 1920.0, 1080.0);
            let mut p = Progress::new(sim.points().len());
            let (mut t, mut k) = (0u64, 0);
            while t < TOTAL {
                let ticks = chunks(k).min(TOTAL - t);
                let mut left = ticks as f64 * 0.015;
                k += 1;
                t += ticks;
                while left > 1e-9 {
                    let step = left.min(0.25);
                    for e in sim.step(step) {
                        p.hit(e.point, grow_hits(10.0));
                    }
                    left -= step;
                }
            }
            p
        };
        // 66.7 frames per second the whole time ...
        let smooth = run(&mut |_| 1);
        // ... versus frames with gaps of 10 minutes (covered desktop) in between.
        let gaps = run(&mut |k| if k % 1000 == 999 { 40_000 } else { 1 });
        assert_eq!(smooth.phase, gaps.phase);
        assert_eq!((&smooth.purple, &smooth.green, &smooth.red), (&gaps.purple, &gaps.green, &gaps.red));
        for (a, b) in smooth.size.iter().zip(&gaps.size) {
            assert!((a - b).abs() < 1e-4);
        }
        // After 4 hours at 10 deg/s: fully grown and several green blessings handed out.
        assert_eq!(smooth.phase, Phase::Rounds);
        assert!(smooth.green_total >= 20, "{}", smooth.green_total);
    }

    #[test]
    fn s_shows_average_size() {
        let mut p = Progress::new(4);
        for i in 0..4 {
            p.hit(i, 4); // every point at 25 %
        }
        let look = p.look(4, PALE);
        assert!((look.s_fill - 0.25).abs() < 1e-6);
        assert_eq!(look.s_scale, look.looks[1].scale);
    }
}
