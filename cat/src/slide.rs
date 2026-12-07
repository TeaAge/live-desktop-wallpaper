//! The rare cat slide: now and then a cat claws her way down the glass from the top edge of a
//! screen, scratching softly, and is gone again. Everything here is pure: the host supplies the
//! clock, the desktop state and the pixels' destination.
//!
//! * [`Schedule`] decides when the next visit is due (random, mean per frequency, minimum gap).
//! * [`allowed`] is the rule about when a visit may show at all (fullscreen, away, switches).
//! * [`Slide`] is one visit: a few variants as keyframed segments, plus the fading scratch trail.
//! * [`Slide::draw`] paints the cat (the pack sprites in her own coat) and the trail.

use crate::raster::Image;
use crate::rng::Rng;
use crate::sprites::{compose, Clip, Sprites};

/// Shortest pause between two visits, seconds.
pub const MIN_GAP: f64 = 600.0;
/// How long a scratch mark stays visible, seconds.
pub const TRAIL_LIFE: f32 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Frequency {
    Rare,
    #[default]
    Normal,
    Often,
}

impl Frequency {
    pub fn from_index(i: u8) -> Frequency {
        match i {
            0 => Frequency::Rare,
            1 => Frequency::Normal,
            _ => Frequency::Often,
        }
    }

    pub fn index(self) -> u8 {
        self as u8
    }

    /// Mean time between visits, seconds.
    pub fn mean(self) -> f64 {
        match self {
            Frequency::Rare => 7200.0,
            Frequency::Normal => 3600.0,
            Frequency::Often => 1800.0,
        }
    }
}

/// One random pause: the minimum gap plus an exponential delay, so the mean is exactly
/// [`Frequency::mean`]. Capped at five times the mean.
pub fn draw_delay(rng: &mut Rng, freq: Frequency) -> f64 {
    let mean = freq.mean();
    let u = (rng.f() as f64).clamp(1e-9, 1.0 - 1e-9);
    (MIN_GAP - (mean - MIN_GAP) * (1.0 - u).ln()).min(mean * 5.0)
}

/// What a fullscreen check found in front.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    /// Ordinary desktop windows.
    Desktop,
    /// A borderless or windowed fullscreen app, or a video player.
    Fullscreen,
    /// Exclusive fullscreen (Direct3D) or presentation mode.
    Exclusive,
}

/// Everything that decides whether a visit may show right now.
#[derive(Clone, Copy, Debug)]
pub struct Conditions {
    pub enabled: bool,
    /// Locked, remote session, display off.
    pub away: bool,
    pub screen: Screen,
    /// The checkbox "also over fullscreen apps and games".
    pub over_fullscreen: bool,
    pub cat_hidden: bool,
}

/// May a visit start or go on? Exclusive fullscreen never, borderless fullscreen only when the
/// person allowed it.
pub fn allowed(c: &Conditions) -> bool {
    c.enabled
        && !c.away
        && !c.cat_hidden
        && match c.screen {
            Screen::Desktop => true,
            Screen::Fullscreen => c.over_fullscreen,
            Screen::Exclusive => false,
        }
}

/// When the next visit is due. Times are seconds since the Unix epoch.
#[derive(Clone, Debug)]
pub struct Schedule {
    rng: Rng,
    freq: Frequency,
    pub next: f64,
}

impl Schedule {
    /// `saved`: the due time remembered from last time, if any. A restart never triggers a
    /// visit right away: a time in the past (or very near) is replaced by a fresh draw.
    pub fn new(seed: u64, freq: Frequency, now: f64, saved: Option<f64>) -> Schedule {
        let mut rng = Rng::new(seed ^ 0x51_1DE5);
        let fresh = now + draw_delay(&mut rng, freq);
        let next = match saved {
            Some(t) if t.is_finite() && t > now + 120.0 => t.min(now + freq.mean() * 5.0),
            _ => fresh,
        };
        Schedule { rng, freq, next }
    }

    pub fn set_frequency(&mut self, freq: Frequency, now: f64) {
        if freq != self.freq {
            self.freq = freq;
            self.reschedule(now);
        }
    }

    pub fn reschedule(&mut self, now: f64) {
        self.next = now + draw_delay(&mut self.rng, self.freq);
    }

    /// Is a visit due and allowed? A due visit that is not allowed waits (it does not pile up:
    /// the host calls [`Schedule::reschedule`] once a visit has started).
    pub fn due(&self, now: f64, c: &Conditions) -> bool {
        now >= self.next && allowed(c)
    }

    pub fn rng(&mut self) -> &mut Rng {
        &mut self.rng
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    /// Down in under two seconds, claws squealing.
    FastSlip,
    /// Slowly, in little hitches, the whole way.
    SlowDrag,
    /// Stops halfway, looks at the person, then lets go.
    HalfwayLook,
    /// Stops halfway, looks, and climbs back up.
    ClimbBack,
}

pub const VARIANTS: [Variant; 4] = [Variant::FastSlip, Variant::SlowDrag, Variant::HalfwayLook, Variant::ClimbBack];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pose {
    /// Legs scrabbling, claws in the glass.
    Scrabble,
    /// Slow, heavy drag.
    Drag,
    /// Hanging on by the claws.
    Hang,
    /// Hanging, head turned to the person.
    Look,
    Climb,
    /// Let go.
    Drop,
}

#[derive(Clone, Copy, Debug)]
struct Seg {
    dur: f32,
    from: f32,
    to: f32,
    pose: Pose,
    /// 0 linear, 1 accelerating (starts slow), 2 slowing down.
    ease: u8,
}

/// A scratch mark: a stretch of glass the claws went over, `age` seconds ago.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    pub y0: f32,
    pub y1: f32,
    pub age: f32,
}

impl Mark {
    /// 1 (fresh) to 0 (gone).
    pub fn alpha(&self) -> f32 {
        (1.0 - self.age / TRAIL_LIFE).clamp(0.0, 1.0)
    }
}

/// One visit. Heights are screen pixels of the monitor; `y` is the top of the cat.
#[derive(Clone, Debug)]
pub struct Slide {
    pub variant: Variant,
    segs: Vec<Seg>,
    t: f32,
    seg: usize,
    pub y: f32,
    pub pose: Pose,
    pub trail: Vec<Mark>,
    pub cat_h: f32,
    pub screen_h: f32,
    pub mirrored: bool,
    /// Whole visit, seconds.
    pub total: f32,
    /// Time inside the motion, for animation.
    anim: f32,
    open_mark: bool,
}

impl Slide {
    pub fn new(variant: Variant, rng: &mut Rng, screen_h: f32, cat_h: f32) -> Slide {
        let top = -cat_h;
        let end = screen_h + 2.0;
        let mid = screen_h * rng.range(0.3, 0.6);
        let s = |dur: f32, from: f32, to: f32, pose: Pose, ease: u8| Seg { dur, from, to, pose, ease };
        let segs = match variant {
            Variant::FastSlip => {
                // A short grab near the top, then the slip.
                let a = screen_h * rng.range(0.05, 0.15);
                vec![s(0.5, top, a, Pose::Scrabble, 2), s(1.5, a, end, Pose::Scrabble, 1)]
            }
            Variant::SlowDrag => {
                let mut v = Vec::new();
                let mut y = top;
                let steps = 5;
                for i in 0..steps {
                    let to = if i + 1 == steps { end } else { y + (end - top) / steps as f32 * rng.range(0.8, 1.1) };
                    v.push(s(rng.range(0.9, 1.3), y, to, Pose::Drag, 0));
                    if i + 1 < steps {
                        v.push(s(rng.range(0.25, 0.5), to, to, Pose::Hang, 0));
                    }
                    y = to;
                }
                v
            }
            Variant::HalfwayLook => vec![
                s(1.8, top, mid, Pose::Scrabble, 2),
                s(rng.range(2.2, 3.2), mid, mid, Pose::Look, 0),
                s(0.4, mid, mid + cat_h * 0.15, Pose::Drag, 0),
                s(1.0, mid + cat_h * 0.15, end, Pose::Drop, 1),
            ],
            Variant::ClimbBack => vec![
                s(1.8, top, mid, Pose::Scrabble, 2),
                s(rng.range(1.6, 2.4), mid, mid, Pose::Look, 0),
                s(0.5, mid, mid, Pose::Hang, 0),
                s(rng.range(3.0, 3.8), mid, top - 2.0, Pose::Climb, 0),
            ],
        };
        let total = segs.iter().map(|g| g.dur).sum();
        Slide { variant, segs, t: 0.0, seg: 0, y: top, pose: Pose::Scrabble, trail: Vec::new(), cat_h, screen_h, mirrored: rng.chance(0.5), total, anim: 0.0, open_mark: false }
    }

    pub fn random(rng: &mut Rng, screen_h: f32, cat_h: f32) -> Slide {
        let v = VARIANTS[rng.below(VARIANTS.len())];
        Slide::new(v, rng, screen_h, cat_h)
    }

    /// The cat has left the screen (the trail may still be fading).
    pub fn motion_done(&self) -> bool {
        self.t >= self.total
    }

    /// Cat gone and trail faded: the window can be hidden.
    pub fn done(&self) -> bool {
        self.motion_done() && self.trail.is_empty()
    }

    /// Spans (start, end seconds) in which claws are in the glass: for the sound.
    pub fn claw_spans(&self) -> Vec<(f32, f32)> {
        let mut out: Vec<(f32, f32)> = Vec::new();
        let mut t = 0.0;
        for g in &self.segs {
            let claws = matches!(g.pose, Pose::Scrabble | Pose::Drag | Pose::Climb) && (g.to - g.from).abs() > 0.5;
            if claws {
                match out.last_mut() {
                    Some(l) if (l.1 - t).abs() < 1e-4 => l.1 = t + g.dur,
                    _ => out.push((t, t + g.dur)),
                }
            }
            t += g.dur;
        }
        out
    }

    pub fn step(&mut self, dt: f32) {
        let dt = dt.clamp(0.0, 0.25);
        for m in &mut self.trail {
            m.age += dt;
        }
        self.trail.retain(|m| m.age < TRAIL_LIFE);
        if self.motion_done() {
            self.open_mark = false;
            return;
        }
        self.t = (self.t + dt).min(self.total);
        self.anim += dt;
        let mut at = 0.0;
        let mut idx = self.segs.len() - 1;
        let mut start = 0.0;
        for (i, g) in self.segs.iter().enumerate() {
            if self.t < at + g.dur {
                idx = i;
                start = at;
                break;
            }
            at += g.dur;
            start = at - g.dur;
        }
        let at = start;
        let g = self.segs[idx];
        let k = if g.dur > 0.0 { ((self.t - at) / g.dur).clamp(0.0, 1.0) } else { 1.0 };
        let k = match g.ease {
            1 => k * k,
            2 => 1.0 - (1.0 - k) * (1.0 - k),
            _ => k,
        };
        let prev = self.y;
        self.y = g.from + (g.to - g.from) * k;
        self.pose = g.pose;
        if idx != self.seg {
            self.seg = idx;
            self.open_mark = false;
        }
        // Claws in the glass while moving down on the screen: the paws are near the top of the
        // cat, so the mark starts at the cat's top plus a bit.
        let scratching = matches!(g.pose, Pose::Scrabble | Pose::Drag) && self.y > prev;
        if scratching && self.y < self.screen_h {
            let paw = self.y + self.cat_h * 0.2;
            match self.trail.last_mut() {
                Some(m) if self.open_mark => {
                    m.y1 = paw;
                    m.age = 0.0;
                }
                _ => {
                    self.trail.push(Mark { y0: paw, y1: paw, age: 0.0 });
                    self.open_mark = true;
                }
            }
        } else {
            self.open_mark = false;
        }
    }

    /// Which pack frame to show now: (clip, frame, turn). Head up is turn -1.
    fn pick(&self, sp: &Sprites) -> (Clip, usize, i8) {
        let f = |clip: Clip, fps: f32| (clip, (self.anim * fps) as usize % sp.len(clip).max(1));
        match self.pose {
            Pose::Scrabble => {
                let (c, i) = f(Clip::Walk, 16.0);
                (c, i, -1)
            }
            Pose::Drag => {
                let (c, i) = f(Clip::Walk, 5.0);
                (c, i, -1)
            }
            Pose::Hang => (Clip::Idle, ((self.anim * 4.0) as usize) % sp.len(Clip::Idle).max(1), -1),
            Pose::Look => {
                let (c, i) = f(Clip::Meow, 4.0);
                (c, i, -1)
            }
            Pose::Climb => {
                let (c, i) = f(Clip::Walk, 9.0);
                (c, i, -1)
            }
            Pose::Drop => (Clip::Run, 3, -1),
        }
    }

    /// Paint the strip: `img` is `width` × `height` pixels (premultiplied BGRA, cleared here),
    /// the cat's middle at `width / 2`, `zoom` times enlarged. Returns the cat's size in pixels.
    pub fn draw(&self, sp: &Sprites, zoom: usize, width: usize, height: usize, img: &mut Image) -> (usize, usize) {
        img.w = width;
        img.h = height;
        img.px.clear();
        img.px.resize(width * height * 4, 0);
        let mut cat = Vec::new();
        let (w, h, _) = compose_cat(sp, self, zoom, &mut cat);
        let cx = width as i32 / 2;
        // Scratch marks first, under the cat: four claw lines side by side, faint and light.
        for m in &self.trail {
            let a = m.alpha();
            if a <= 0.0 {
                continue;
            }
            for line in 0..4i32 {
                let x = cx - (zoom as i32 * 3) / 2 + line * zoom as i32;
                let y0 = m.y0.max(0.0) as i32;
                let y1 = (m.y1 as i32).min(height as i32 - 1);
                for y in y0..=y1 {
                    // Lines peter out at the top end a little.
                    let along = ((y - y0) as f32 / (zoom as f32 * 6.0)).min(1.0);
                    put(img, x, y, 230, 235, 240, a * 0.55 * (0.4 + 0.6 * along));
                }
            }
        }
        let x0 = cx - w as i32 / 2;
        let y0 = self.y as i32;
        for yy in 0..h as i32 {
            let y = y0 + yy;
            if y < 0 || y >= height as i32 {
                continue;
            }
            for xx in 0..w as i32 {
                let x = x0 + xx;
                if x < 0 || x >= width as i32 {
                    continue;
                }
                let s = (yy as usize * w + xx as usize) * 4;
                if cat[s + 3] > 0 {
                    let d = (y as usize * width + x as usize) * 4;
                    img.px[d..d + 4].copy_from_slice(&cat[s..s + 4]);
                }
            }
        }
        (w, h)
    }

    /// Pixel size of the cat at this zoom (for placing the window and starting above the top).
    pub fn cat_size(sp: &Sprites, zoom: usize) -> (usize, usize) {
        let mut scratch = Vec::new();
        let probe = Slide { variant: Variant::FastSlip, segs: Vec::new(), t: 0.0, seg: 0, y: 0.0, pose: Pose::Scrabble, trail: Vec::new(), cat_h: 0.0, screen_h: 0.0, mirrored: false, total: 0.0, anim: 0.0, open_mark: false };
        let (w, h, _) = compose_cat(sp, &probe, zoom, &mut scratch);
        (w, h)
    }
}

fn compose_cat(sp: &Sprites, s: &Slide, zoom: usize, out: &mut Vec<u8>) -> (usize, usize, (i32, i32)) {
    let (clip, frame, turn) = s.pick(sp);
    compose(sp.frame(clip, frame), zoom, s.mirrored, turn, out)
}

fn put(img: &mut Image, x: i32, y: i32, r: u8, g: u8, b: u8, a: f32) {
    if x < 0 || y < 0 || x >= img.w as i32 || y >= img.h as i32 {
        return;
    }
    let i = (y as usize * img.w + x as usize) * 4;
    let a = a.clamp(0.0, 1.0);
    let pm = |c: u8| (c as f32 * a) as u8;
    let old = img.px[i + 3];
    if (a * 255.0) as u8 > old {
        img.px[i..i + 4].copy_from_slice(&[pm(b), pm(g), pm(r), (a * 255.0) as u8]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sprites::tint_for;

    fn conds() -> Conditions {
        Conditions { enabled: true, away: false, screen: Screen::Desktop, over_fullscreen: false, cat_hidden: false }
    }

    #[test]
    fn mean_interval_matches_the_frequency() {
        for freq in [Frequency::Rare, Frequency::Normal, Frequency::Often] {
            let mut rng = Rng::new(42);
            let n = 40_000;
            let delays: Vec<f64> = (0..n).map(|_| draw_delay(&mut rng, freq)).collect();
            let mean = delays.iter().sum::<f64>() / n as f64;
            assert!((mean / freq.mean() - 1.0).abs() < 0.05, "{freq:?}: {mean}");
            assert!(delays.iter().all(|d| *d >= MIN_GAP), "minimum gap");
            assert!(delays.iter().all(|d| *d <= freq.mean() * 5.0 + 1e-6));
        }
        assert_eq!(Frequency::Normal.mean(), 3600.0);
        assert_eq!(Frequency::from_index(9), Frequency::Often);
    }

    #[test]
    fn schedule_waits_and_respects_the_switches() {
        let mut s = Schedule::new(7, Frequency::Normal, 1000.0, None);
        assert!(s.next >= 1000.0 + MIN_GAP);
        assert!(!s.due(1000.0 + MIN_GAP - 1.0, &conds()));
        let late = s.next + 1.0;
        assert!(s.due(late, &conds()));
        assert!(!s.due(late, &Conditions { enabled: false, ..conds() }), "off switch");
        assert!(!s.due(late, &Conditions { away: true, ..conds() }));
        assert!(!s.due(late, &Conditions { cat_hidden: true, ..conds() }));
        s.reschedule(late);
        assert!(s.next >= late + MIN_GAP);
    }

    #[test]
    fn restart_does_not_trigger_at_once() {
        let now = 50_000.0;
        // Saved time in the past or right now: replaced by a fresh draw.
        for saved in [Some(now - 5000.0), Some(now), Some(now + 30.0), Some(f64::NAN), None] {
            let s = Schedule::new(3, Frequency::Normal, now, saved);
            assert!(s.next >= now + MIN_GAP, "{saved:?}");
        }
        // A sensible saved time in the future is kept.
        assert_eq!(Schedule::new(3, Frequency::Normal, now, Some(now + 2000.0)).next, now + 2000.0);
        // An absurd one is capped.
        assert!(Schedule::new(3, Frequency::Rare, now, Some(now + 1e9)).next <= now + 5.0 * 7200.0);
    }

    #[test]
    fn fullscreen_rule() {
        let c = conds();
        assert!(allowed(&c));
        assert!(!allowed(&Conditions { screen: Screen::Fullscreen, ..c }), "default: not over fullscreen");
        assert!(allowed(&Conditions { screen: Screen::Fullscreen, over_fullscreen: true, ..c }));
        for over in [false, true] {
            assert!(!allowed(&Conditions { screen: Screen::Exclusive, over_fullscreen: over, ..c }), "exclusive fullscreen: never");
        }
    }

    #[test]
    fn every_variant_ends_and_leaves_the_screen() {
        for variant in VARIANTS {
            for seed in 0..20 {
                let mut rng = Rng::new(seed);
                let (screen_h, cat_h) = (1080.0, 90.0);
                let mut s = Slide::new(variant, &mut rng, screen_h, cat_h);
                assert!(s.total <= 12.0, "{variant:?} is short ({})", s.total);
                let mut gone = false;
                let mut steps = 0;
                while !s.done() {
                    s.step(1.0 / 30.0);
                    steps += 1;
                    assert!(steps < 30 * 30, "{variant:?} never ends");
                    assert!(s.y.is_finite());
                    if s.motion_done() {
                        gone = s.y >= screen_h || s.y <= -cat_h;
                    }
                }
                assert!(gone, "{variant:?} (seed {seed}) ends on screen at y={}", s.y);
                assert!(s.trail.is_empty());
            }
        }
    }

    #[test]
    fn variants_differ_and_leave_a_trail() {
        let mut totals = Vec::new();
        for variant in VARIANTS {
            let mut rng = Rng::new(1);
            let mut s = Slide::new(variant, &mut rng, 1080.0, 90.0);
            let mut marked = false;
            while !s.motion_done() {
                s.step(0.05);
                marked |= !s.trail.is_empty();
            }
            assert!(marked, "{variant:?} leaves marks");
            assert!(!s.claw_spans().is_empty());
            totals.push(s.total);
        }
        let mut sorted = totals.clone();
        sorted.sort_by(f32::total_cmp);
        sorted.dedup();
        assert!(sorted.len() >= 3, "{totals:?}");
        // Only the climbing variant leaves upwards.
        let mut rng = Rng::new(1);
        let mut s = Slide::new(Variant::ClimbBack, &mut rng, 1080.0, 90.0);
        while !s.motion_done() {
            s.step(0.05);
        }
        assert!(s.y < 0.0);
    }

    #[test]
    fn trail_fades() {
        let m = Mark { y0: 0.0, y1: 10.0, age: 0.0 };
        assert_eq!(m.alpha(), 1.0);
        assert_eq!(Mark { age: TRAIL_LIFE, ..m }.alpha(), 0.0);
    }

    #[test]
    fn draws_something_in_the_strip() {
        let sp = Sprites::load(tint_for(0)).unwrap();
        let mut rng = Rng::new(5);
        let (cw, ch) = Slide::cat_size(&sp, 3);
        assert!(cw > 0 && ch > 0);
        let mut s = Slide::new(Variant::FastSlip, &mut rng, 600.0, ch as f32);
        for _ in 0..30 {
            s.step(0.05);
        }
        let mut img = Image::default();
        s.draw(&sp, 3, 120, 600, &mut img);
        assert_eq!(img.px.len(), 120 * 600 * 4);
        assert!(img.px.chunks_exact(4).any(|p| p[3] > 0));
    }
}
