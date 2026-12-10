//! The windmill (IMO 2011, problem 2) on Linux: the simulation from `windmill-core`, drawn as
//! meshes by the GPU or by the software rasterizer, with the progress display and the timed
//! style and point changes and the notes of the Windows scene (`scenes/windmill.rs`).

use std::time::Instant;

use windmill_core::{Config, Instrument, Rotation, StartMode, Windmill, STYLES};

use crate::linux::gl::{Blend, Texture};
use crate::linux::raster::{fingerprint, Frame, Texture as SoftTexture};
use crate::linux::scene::{Area, Ctx, Pace, Scene};
use crate::mesh::{flash_sprite, Composite, Painter};
use crate::progress::{self, Progress};
use crate::settings::Settings;

pub const MANUAL_FADE: f32 = 0.6;
const AUTO_FADE: f32 = 2.5;
const FLASH_SIZE: usize = 64;
/// As on Windows.
const NOTES_PER_SECOND: f64 = 8.0;
const NOTE_GAIN: f32 = 0.22;

#[path = "windmill_sound.rs"]
mod sound;

fn notes_per_second(on: bool) -> f64 {
    if on {
        NOTES_PER_SECOND
    } else {
        0.0
    }
}

/// Seconds since the computer started, including the time it slept (as Windows' clocks do;
/// `Instant` stands still during suspend).
fn since_boot() -> f64 {
    #[repr(C)]
    struct Timespec {
        sec: i64,
        nsec: i64,
    }
    extern "C" {
        fn clock_gettime(clock: i32, out: *mut Timespec) -> i32;
    }
    let mut t = Timespec { sec: 0, nsec: 0 };
    // SAFETY: a valid `struct timespec` of 64-bit Linux; 7 is CLOCK_BOOTTIME.
    unsafe { clock_gettime(7, &mut t) };
    t.sec as f64 + t.nsec as f64 * 1e-9
}

#[derive(Clone, Copy, Debug)]
enum Change {
    Style(usize),
    Reset,
}

fn sim_config(s: &Settings) -> Config {
    Config {
        num_points: s.points,
        seed: s.seed,
        start_mode: StartMode::from_u32(s.start),
        speed: s.speed.to_radians(),
        rotation: if s.clockwise { Rotation::Clockwise } else { Rotation::CounterClockwise },
        trail_seconds: s.trail,
        max_sounds_per_sec: notes_per_second(s.sound),
        ..Config::default()
    }
}

/// What the software rasterizer keeps between frames.
struct Software {
    frame: Frame,
    flash: SoftTexture,
    /// The static layers, drawn once: the background on black and the overlay on nothing.
    back: Option<(u64, Frame)>,
    over: Option<(u64, Frame)>,
}

pub struct WindmillScene {
    sim: Windmill,
    painter: Painter,
    progress: Progress,
    settings: Settings,
    area: Area,
    clock: Instant,
    /// [`since_boot`] when the scene was made.
    born: f64,
    /// 0 until the engine allows sound (never for previews and thumbnails).
    volume: f32,
    /// Simulated seconds so far, on the same clock as [`WindmillScene::target_time`].
    sim_elapsed: f64,
    /// Seconds added to the wall clock: uptime at start, debug hours, pre-roll.
    time_offset: f64,
    extra_offset: f64,
    paused_total: f64,
    /// [`since_boot`] when the pause began.
    pause_start: Option<f64>,
    since_reseed: f64,
    since_style: f64,
    pending: Option<(Change, f32)>,
    fade: f32,
    fade_seconds: f32,
    snap: Option<Texture>,
    soft: Option<Software>,
    last_frame: Instant,
    frames: u64,
    /// Settings that changed and must be saved by the engine (seed, style from automatic changes).
    pub dirty: bool,
}

impl WindmillScene {
    pub fn new(area: Area, settings: &Settings) -> Self {
        let (w, h) = (area.w as f32 / area.scale, area.h as f32 / area.scale);
        let style = &STYLES[settings.style % STYLES.len()];
        let mut sim = Windmill::new(sim_config(settings), w as f64, h as f64);
        sim.apply_style(style);
        let painter = Painter::new(w, h, 1.0 / area.scale, style);
        let now = Instant::now();
        let mut s = WindmillScene {
            progress: Progress::new(sim.points().len()),
            sim,
            painter,
            settings: settings.clone(),
            area,
            clock: now,
            born: since_boot(),
            volume: 0.0,
            sim_elapsed: 0.0,
            time_offset: 0.0,
            extra_offset: 0.0,
            paused_total: 0.0,
            pause_start: None,
            since_reseed: 0.0,
            since_style: 0.0,
            pending: None,
            fade: 0.0,
            fade_seconds: MANUAL_FADE,
            snap: None,
            soft: None,
            last_frame: now,
            frames: 0,
            dirty: false,
        };
        s.time_offset = s.base_offset();
        s.catch_up();
        s
    }

    /// Debug: start as if it had already run `seconds` (exact fast-forward).
    pub fn fast_forward(&mut self, seconds: f64) {
        self.extra_offset += seconds;
        self.time_offset = self.base_offset();
        self.catch_up();
    }

    fn base_offset(&self) -> f64 {
        let boot = if self.settings.progress_from_boot { self.born } else { 0.0 };
        boot + self.extra_offset
    }

    fn target_time(&self) -> f64 {
        let now = since_boot();
        let paused = self.paused_total + self.pause_start.map_or(0.0, |p| now - p);
        (now - self.born - paused).max(0.0) + self.time_offset
    }

    /// Advance exactly `dt` seconds, feeding every hit to the progress display.
    pub fn advance(&mut self, dt: f64) {
        self.advance_noting(dt, None);
    }

    /// [`WindmillScene::advance`], collecting the audible hits (time in `dt`, note, pan).
    fn advance_noting(&mut self, dt: f64, mut notes: Option<&mut Vec<(f64, u32, f64)>>) {
        let mut left = dt;
        let mut t0 = 0.0;
        while left > 1e-9 {
            let step = left.min(0.25);
            let grow = progress::grow_hits(self.settings.speed);
            for e in self.sim.step(step) {
                self.progress.hit(e.point, grow);
                if let Some(n) = notes.as_deref_mut() {
                    if e.audible {
                        n.push((t0 + e.time, e.note, e.pan));
                    }
                }
            }
            self.sim_elapsed += step;
            left -= step;
            t0 += step;
            self.auto_changes(step);
        }
    }

    fn catch_up(&mut self) {
        let behind = self.target_time() - self.sim_elapsed;
        if behind > 0.0 {
            self.advance(behind);
        }
    }

    /// Build the meshes of the current state.
    pub fn build(&mut self, seconds: f64) {
        let look = self.settings.progress.then(|| {
            let u = self.painter.style().point_unvisited;
            self.progress.look(self.sim.points().len(), [u.r, u.g, u.b, u.a * 0.85])
        });
        self.painter.build(&self.sim, self.settings.glow, seconds, look.as_ref());
    }

    /// Follow the clock for a frame at `now` and build the meshes. The simulation follows the
    /// clock exactly; frames normally advance it by the nominal frame interval (smooth), nudged
    /// towards the clock; after a gap it catches up at once. Returns the seconds since the last
    /// frame.
    fn follow(&mut self, now: Instant) -> f64 {
        let real_dt = now.saturating_duration_since(self.last_frame).as_secs_f64().min(0.25);
        self.last_frame = now;
        let behind = self.target_time() - self.sim_elapsed;
        let fd = if self.settings.fps > 0 { 1.0 / self.settings.fps as f64 } else { real_dt.max(1.0 / 240.0) };
        let step = if self.pause_start.is_some() || behind <= 0.0 {
            0.0
        } else if (behind - fd).abs() < 0.5 * fd {
            fd + (behind - fd).clamp(-0.1 * fd, 0.1 * fd)
        } else {
            behind
        };
        if step > 0.0 {
            // No notes for a jump: they would all sound at once.
            let audible = self.volume > 0.0 && step < 0.3;
            let mut notes = Vec::new();
            self.advance_noting(step, audible.then_some(&mut notes));
            let instrument = Instrument::from_u32(self.settings.instrument);
            for (t, note, pan) in notes {
                sound::note(instrument, note, pan as f32, t as f32, NOTE_GAIN);
            }
        } else {
            self.sim.step(0.0);
        }
        self.build(now.saturating_duration_since(self.clock).as_secs_f64());
        real_dt
    }

    /// Draw the built meshes in software: the frame and the vignette over it.
    pub fn rasterize(&mut self) -> (&Frame, &Frame) {
        let (w, h) = (self.area.w as usize, self.area.h as usize);
        let soft = self.soft.get_or_insert_with(|| Software { frame: Frame::new(w, h), flash: SoftTexture::new(FLASH_SIZE, flash_sprite(FLASH_SIZE)), back: None, over: None });
        let p = &self.painter;
        let s = self.area.scale;
        // The meshes are in logical pixels.
        let id = [s, 0.0, 0.0, s, 0.0, 0.0];
        let scaled = |m: &[f32; 6]| [m[0] * s, m[1] * s, m[2] * s, m[3] * s, m[4] * s, m[5] * s];
        // The background and the overlay only change with the style or the size: draw them
        // once and keep the result.
        let key = fingerprint(&p.background.verts);
        if soft.back.as_ref().is_none_or(|(k, _)| *k != key) {
            let mut f = Frame::new(w, h);
            f.clear([0, 0, 0, 255]);
            f.draw(&p.background.verts, None, Composite::Normal, id, 1.0);
            soft.back = Some((key, f));
        }
        let key = fingerprint(&p.overlay.verts);
        if soft.over.as_ref().is_none_or(|(k, _)| *k != key) {
            let mut f = Frame::new(w, h);
            f.draw(&p.overlay.verts, None, Composite::Normal, id, 1.0);
            soft.over = Some((key, f));
        }
        soft.frame.copy_from(&soft.back.as_ref().unwrap().1);
        soft.frame.draw(&p.stars.verts, None, Composite::Normal, id, 1.0);
        for tr in &p.transforms {
            let tr = scaled(tr);
            soft.frame.draw(&p.effects.verts, None, p.effect_blend, tr, 1.0);
            soft.frame.draw(&p.flashes.verts, Some(&soft.flash), p.effect_blend, tr, 1.0);
            soft.frame.draw(&p.points.verts, None, p.point_blend, tr, 1.0);
        }
        // The alpha byte is not shown (the window has the root's depth of 24 bits), so there
        // is nothing to fix up here.
        (&soft.frame, &soft.over.as_ref().unwrap().1)
    }

    fn progress_text(&self) -> String {
        let total = self.target_time().max(0.0) as u64 / 60;
        let since = if self.settings.progress_from_boot { crate::i18n::tr("Rechner läuft seit", "Computer running for") } else { crate::i18n::tr("Läuft seit", "Running for") };
        let time = if total >= 60 { format!("{} h {} min", total / 60, total % 60) } else { format!("{total} min") };
        format!("{} · {since} {time}", self.progress.status())
    }

    pub fn set_paused(&mut self, paused: bool) {
        match (paused, self.pause_start) {
            (true, None) => self.pause_start = Some(since_boot()),
            (false, Some(p)) => {
                self.paused_total += since_boot() - p;
                self.pause_start = None;
            }
            _ => {}
        }
        self.last_frame = Instant::now();
    }

    pub fn reset_progress(&mut self) {
        self.progress = Progress::new(self.sim.points().len());
    }

    fn set_progress_from_boot(&mut self, boot: bool) {
        if boot != self.settings.progress_from_boot {
            self.settings.progress_from_boot = boot;
            self.progress = Progress::new(self.sim.points().len());
            self.time_offset = self.base_offset();
            self.sim_elapsed = 0.0;
            self.catch_up();
        }
    }

    fn set_style(&mut self, index: usize, fade: f32) {
        let index = index.min(STYLES.len() - 1);
        self.settings.style = index;
        self.since_style = 0.0;
        self.request(Change::Style(index), fade);
    }

    pub fn new_points(&mut self, fade: f32) {
        self.settings.seed = crate::linux::new_seed() & 0xFFFF_FFFF;
        self.since_reseed = 0.0;
        self.dirty = true;
        self.request(Change::Reset, fade);
    }

    /// The settings as this scene changed them (seed, style).
    pub fn changed_settings(&self) -> (u64, usize) {
        (self.settings.seed, self.settings.style)
    }

    /// Changes crossfade once frames are drawn (not in software, which cannot).
    fn request(&mut self, change: Change, fade: f32) {
        if self.frames > 0 && self.pause_start.is_none() && self.soft.is_none() {
            self.pending = Some((change, fade));
        } else {
            self.apply(change);
        }
    }

    fn apply(&mut self, change: Change) {
        match change {
            Change::Style(i) => {
                let style = &STYLES[i];
                self.sim.apply_style(style);
                self.painter.set_style(style);
            }
            Change::Reset => {
                let s = &self.settings;
                self.sim.reset(s.points, s.seed, StartMode::from_u32(s.start));
                self.progress.resize(self.sim.points().len());
            }
        }
    }

    fn auto_changes(&mut self, dt: f64) {
        if dt <= 0.0 || self.pending.is_some() {
            return;
        }
        self.since_reseed += dt;
        self.since_style += dt;
        let s = &self.settings;
        if s.style_minutes > 0 && self.since_style >= s.style_minutes as f64 * 60.0 {
            let next = (s.style + 1) % STYLES.len();
            self.set_style(next, AUTO_FADE);
            self.dirty = true;
        } else if s.reseed_minutes > 0 && self.since_reseed >= s.reseed_minutes as f64 * 60.0 {
            self.new_points(AUTO_FADE);
        }
    }
}

impl Scene for WindmillScene {
    fn title(&self) -> String {
        crate::library::builtin_title(crate::library::WINDMILL).unwrap_or_default()
    }

    fn pace(&self) -> Pace {
        if self.pause_start.is_some() && self.fade <= 0.0 && self.pending.is_none() {
            Pace::Idle
        } else {
            Pace::Vsync(self.settings.fps)
        }
    }

    fn status(&self) -> String {
        format!("{} · {}", STYLES[self.settings.style % STYLES.len()].name, self.progress_text())
    }

    fn set_volume(&mut self, volume: f32) {
        self.volume = volume;
        sound::set_volume(volume);
    }

    fn has_background(&self) -> bool {
        true
    }

    fn background(&mut self) {
        if self.pause_start.is_none() {
            self.catch_up();
        }
    }

    fn resize(&mut self, area: Area) {
        if area == self.area {
            return;
        }
        self.area = area;
        let (lw, lh) = (area.w as f32 / area.scale, area.h as f32 / area.scale);
        self.sim.resize(lw as f64, lh as f64);
        self.painter.resize(lw, lh, 1.0 / area.scale);
        self.fade = 0.0;
        self.snap = None;
        self.soft = None;
    }

    fn set_playing(&mut self, _on: bool) {
        // Hidden: the clock keeps running (catch_up) so it is exactly where it should be later.
        self.last_frame = Instant::now();
    }

    fn settings_changed(&mut self, old: &Settings, new: &Settings) {
        let reset = new.points != old.points || new.start != old.start;
        let seed = self.settings.seed;
        let boot = self.settings.progress_from_boot;
        self.settings = Settings { progress_from_boot: boot, ..new.clone() };
        if new.seed == old.seed {
            self.settings.seed = seed;
        }
        if new.style != old.style {
            if reset {
                self.since_style = 0.0;
                self.apply(Change::Style(new.style));
            } else {
                self.set_style(new.style, MANUAL_FADE);
            }
        }
        if reset || new.seed != old.seed {
            self.request(Change::Reset, MANUAL_FADE);
        }
        if new.speed != old.speed {
            self.sim.set_speed(new.speed.to_radians());
        }
        if new.clockwise != old.clockwise {
            self.sim.set_rotation(if new.clockwise { Rotation::Clockwise } else { Rotation::CounterClockwise });
        }
        if new.trail != old.trail {
            self.sim.set_trail_seconds(new.trail);
        }
        if new.sound != old.sound {
            self.sim.set_max_sounds_per_sec(notes_per_second(new.sound));
        }
        if new.reseed_minutes != old.reseed_minutes {
            self.since_reseed = 0.0;
        }
        if new.style_minutes != old.style_minutes {
            self.since_style = 0.0;
        }
        self.set_progress_from_boot(new.progress_from_boot);
    }

    fn render(&mut self, ctx: &mut Ctx) -> Result<bool, String> {
        self.resize(ctx.area);
        let real_dt = self.follow(ctx.now);
        let gpu = ctx.gpu;
        gpu.meshes(&self.painter);
        if self.fade > 0.0 {
            if let Some(snap) = &self.snap {
                let a = (self.fade * self.fade).clamp(0.0, 1.0);
                gpu.quad(snap, [0.0, 0.0, 1.0, 1.0], [0.0, 0.0, ctx.area.w as f32, ctx.area.h as f32], a, Blend::Opaque);
            }
        }
        self.frames += 1;
        if self.fade > 0.0 {
            self.fade = (self.fade - real_dt as f32 / self.fade_seconds).max(0.0);
            if self.fade == 0.0 {
                self.snap = None;
            }
        }
        if let Some((change, fade)) = self.pending.take() {
            // Keep this frame for the crossfade, then switch.
            match &self.snap {
                Some(s) if (s.w, s.h) == (ctx.area.w, ctx.area.h) => gpu.snapshot_into(s),
                _ => self.snap = gpu.snapshot().ok(),
            }
            self.apply(change);
            self.fade = 1.0;
            self.fade_seconds = fade;
        }
        Ok(true)
    }

    fn render_software(&mut self, now: Instant) -> Option<(&Frame, Option<&Frame>)> {
        self.follow(now);
        self.frames += 1;
        let (frame, over) = self.rasterize();
        Some((frame, Some(over)))
    }

    fn as_windmill(&mut self) -> Option<&mut WindmillScene> {
        Some(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::linux::gl::test_surface;
    use std::time::Duration;

    fn scene(w: u32, h: u32, style: usize) -> WindmillScene {
        WindmillScene::new(Area { w, h, scale: 1.0 }, &Settings { style, ..Settings::default() })
    }

    /// `frames` steps of the simulation at 30 per second, then the meshes.
    fn run(sc: &mut WindmillScene, frames: usize) {
        for _ in 0..frames {
            sc.advance(1.0 / 30.0);
        }
        sc.build(1.0);
    }

    /// Draw time per 1920x1080 frame: `cargo test --release -p windmill-wallpaper time_frame
    /// -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn time_frame() {
        let mut sc = scene(1920, 1080, 0);
        let mut out = vec![0u8; 1920 * 1080 * 4];
        let (mut draw, mut merge) = (Duration::ZERO, Duration::ZERO);
        for i in 0..390 {
            let t0 = Instant::now();
            run(&mut sc, 1);
            let (frame, over) = sc.rasterize();
            let t1 = Instant::now();
            frame.over_into(over, &mut out);
            std::hint::black_box(&mut out);
            // The first frames build the cached layers and an empty trail.
            if i >= 90 {
                draw += t1 - t0;
                merge += t1.elapsed();
            }
        }
        eprintln!("draw {:?} + vignette {:?} per frame", draw / 300, merge / 300);
    }

    /// The GPU draws what the software rasterizer draws, for every style. Needs a display and a
    /// graphics chip, so it is skipped where those are missing (CI).
    #[test]
    fn the_gpu_draws_like_the_software_rasterizer() {
        let (w, h) = (320usize, 180usize);
        let Some((gpu, _, _conn)) = test_surface(w, h) else { return };
        for (i, style) in STYLES.iter().enumerate() {
            let mut sc = scene(w as u32, h as u32, i);
            run(&mut sc, 60);
            let mut soft = vec![0u8; w * h * 4];
            let (frame, over) = sc.rasterize();
            frame.over_into(over, &mut soft);
            gpu.meshes(&sc.painter);
            let hard = gpu.read();
            if let Some(dir) = std::env::var_os("WINDMILL_DUMP") {
                let soft_rgb: Vec<u8> = soft.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0]]).collect();
                for (name, px) in [("gpu", &hard), ("software", &soft_rgb)] {
                    let mut out = format!("P6 {w} {h} 255\n").into_bytes();
                    out.extend_from_slice(px);
                    std::fs::write(std::path::Path::new(&dir).join(format!("{i:02}-{name}.ppm")), out).unwrap();
                }
            }
            let diff: u64 = soft.chunks_exact(4).zip(hard.chunks_exact(3)).map(|(a, b)| (0..3).map(|k| a[2 - k].abs_diff(b[k]) as u64).sum::<u64>()).sum();
            let mean = diff as f64 / (w * h * 3) as f64;
            assert!(mean < 3.0, "{}: the GPU picture differs by {mean:.2} levels on average", style.name);
        }
    }

    #[test]
    fn every_style_draws_something_visible_in_software() {
        for (i, style) in STYLES.iter().enumerate() {
            let mut sc = scene(320, 180, i);
            run(&mut sc, 30);
            let (frame, _) = sc.rasterize();
            let lit = frame.px.chunks_exact(4).filter(|p| p[0] as u32 + p[1] as u32 + p[2] as u32 > 30).count();
            assert!(lit > 50, "{} draws nothing ({lit} lit pixels)", style.name);
        }
    }

    #[test]
    fn paused_it_stands_still_and_asks_for_no_frames() {
        let mut sc = scene(320, 180, 0);
        assert_eq!(sc.pace(), Pace::Vsync(60));
        sc.set_paused(true);
        assert_eq!(sc.pace(), Pace::Idle);
        sc.set_paused(false);
        assert_eq!(sc.pace(), Pace::Vsync(60));
    }
}
