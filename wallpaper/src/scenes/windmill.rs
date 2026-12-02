//! The windmill (IMO 2011, problem 2): simulation from `windmill-core`, drawn as meshes, with
//! the progress display, timed style and point changes (crossfaded) and optional notes.

use std::time::{Duration, Instant};

use windmill_core::{Config, Instrument, Rotation, StartMode, Windmill, STYLES};

use crate::gpu::{Texture, FMT_BGRA8};
use crate::mesh::{Composite, Painter};
use crate::progress::{self, Progress};
use crate::scene::{Area, Ctx, Pace, Scene};
use crate::settings::Settings;

pub const MANUAL_FADE: f32 = 0.6;
const AUTO_FADE: f32 = 2.5;

#[derive(Clone, Copy, Debug)]
pub enum Change {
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
        max_sounds_per_sec: if s.sound { 8.0 } else { 0.0 },
        ..Config::default()
    }
}

pub fn random_seed() -> u64 {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
    let mut z = nanos.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    (z ^ (z >> 31)) & 0xFFFF_FFFF
}

pub struct WindmillScene {
    pub sim: Windmill,
    painter: Painter,
    pub progress: Progress,
    settings: Settings,
    scale: f32,
    size: (u32, u32),
    clock: Instant,
    /// Simulated seconds so far, on the same clock as [`WindmillScene::target_time`].
    sim_elapsed: f64,
    /// Seconds added to the wall clock: uptime at start, debug hours, pre-roll.
    time_offset: f64,
    extra_offset: f64,
    paused_total: Duration,
    pause_start: Option<Instant>,
    since_reseed: f64,
    since_style: f64,
    pending: Option<(Change, f32)>,
    fade: f32,
    fade_seconds: f32,
    snap: Option<Texture>,
    last_frame: Instant,
    frames: u64,
    /// Settings that changed and must be saved by the owner (seed, style from automatic changes).
    pub dirty: bool,
}

impl WindmillScene {
    pub fn new(area: Area, settings: &Settings) -> Self {
        let (w, h) = (area.w as f32 / area.scale, area.h as f32 / area.scale);
        let style = &STYLES[settings.style];
        let mut sim = Windmill::new(sim_config(settings), w as f64, h as f64);
        sim.apply_style(style);
        let painter = Painter::new(w, h, 1.0 / area.scale, style);
        let now = Instant::now();
        let mut s = WindmillScene {
            progress: Progress::new(sim.points().len()),
            sim,
            painter,
            settings: settings.clone(),
            scale: area.scale,
            size: (area.w, area.h),
            clock: now,
            sim_elapsed: 0.0,
            time_offset: 0.0,
            extra_offset: 0.0,
            paused_total: Duration::ZERO,
            pause_start: None,
            since_reseed: 0.0,
            since_style: 0.0,
            pending: None,
            fade: 0.0,
            fade_seconds: MANUAL_FADE,
            snap: None,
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

    pub fn style_name(&self) -> &'static str {
        STYLES[self.settings.style].name
    }

    fn base_offset(&self) -> f64 {
        let boot = if self.settings.progress_from_boot {
            let uptime = unsafe { crate::win32::GetTickCount64() } as f64 / 1000.0;
            uptime - self.clock.elapsed().as_secs_f64()
        } else {
            0.0
        };
        boot.max(0.0) + self.extra_offset
    }

    fn target_time(&self) -> f64 {
        let now = Instant::now();
        let mut paused = self.paused_total;
        if let Some(p) = self.pause_start {
            paused += now - p;
        }
        (now - self.clock).saturating_sub(paused).as_secs_f64() + self.time_offset
    }

    /// Advance exactly `dt` seconds, feeding every hit to the progress display (and the notes
    /// to `notes`, with their time offset).
    fn advance(&mut self, dt: f64, mut notes: Option<&mut Vec<(f64, u32, f64)>>) {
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
            self.advance(behind, None);
        }
    }

    pub fn progress_text(&self) -> String {
        let total = self.target_time().max(0.0) as u64 / 60;
        let since = if self.settings.progress_from_boot { crate::i18n::tr("Windows läuft seit", "Windows running for") } else { crate::i18n::tr("Läuft seit", "Running for") };
        let time = if total >= 60 { format!("{} h {} min", total / 60, total % 60) } else { format!("{total} min") };
        format!("{} · {since} {time}", self.progress.status())
    }

    pub fn set_paused(&mut self, paused: bool) {
        let now = Instant::now();
        match (paused, self.pause_start) {
            (true, None) => self.pause_start = Some(now),
            (false, Some(p)) => {
                self.paused_total += now - p;
                self.pause_start = None;
            }
            _ => {}
        }
        self.last_frame = now;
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

    pub fn set_style(&mut self, index: usize, fade: f32) {
        let index = index.min(STYLES.len() - 1);
        self.settings.style = index;
        self.since_style = 0.0;
        self.request(Change::Style(index), fade);
    }

    pub fn new_points(&mut self, fade: f32) {
        self.settings.seed = random_seed();
        self.since_reseed = 0.0;
        self.dirty = true;
        self.request(Change::Reset, fade);
    }

    /// The settings as this scene changed them (seed, style).
    pub fn changed_settings(&self) -> (u64, usize) {
        (self.settings.seed, self.settings.style)
    }

    fn request(&mut self, change: Change, fade: f32) {
        if self.frames > 0 && self.pause_start.is_none() {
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
        format!("{} · {}", self.style_name(), self.progress_text())
    }

    fn background(&mut self) {
        if self.pause_start.is_none() {
            self.catch_up();
        }
    }

    fn resize(&mut self, w: u32, h: u32, scale: f32) {
        if (w, h, scale) == (self.size.0, self.size.1, self.scale) {
            return;
        }
        self.size = (w, h);
        self.scale = scale;
        let (lw, lh) = (w as f32 / scale, h as f32 / scale);
        self.sim.resize(lw as f64, lh as f64);
        self.painter.resize(lw, lh, 1.0 / scale);
        self.fade = 0.0;
        self.snap = None;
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
        if new.seed != old.seed {
            self.settings.seed = new.seed;
        } else {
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
            self.sim.set_max_sounds_per_sec(if new.sound { 8.0 } else { 0.0 });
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
        let start = ctx.now;
        let real_dt = (start - self.last_frame).as_secs_f64().min(0.25);
        self.last_frame = start;
        self.resize(ctx.target.w, ctx.target.h, ctx.scale);
        // The simulation follows the clock exactly; frames normally advance it by the nominal
        // frame interval (smooth), nudged towards the clock; after a gap it catches up at once.
        let behind = self.target_time() - self.sim_elapsed;
        let fd = if self.settings.fps > 0 { 1.0 / self.settings.fps as f64 } else { real_dt.max(1.0 / 240.0) };
        let step = if self.pause_start.is_some() || behind <= 0.0 {
            0.0
        } else if (behind - fd).abs() < 0.5 * fd {
            fd + (behind - fd).clamp(-0.1 * fd, 0.1 * fd)
        } else {
            behind
        };
        let mut notes = Vec::new();
        if step > 0.0 {
            let audible = ctx.sound.is_some() && step < 0.3;
            self.advance(step, audible.then_some(&mut notes));
        } else {
            self.sim.step(0.0);
        }
        if let Some(sound) = ctx.sound {
            let instrument = Instrument::from_u32(self.settings.instrument);
            for (t, note, pan) in notes {
                sound.note(instrument, note, pan as f32, t as f32, 0.22);
            }
        }
        let look = self.settings.progress.then(|| {
            let u = self.painter.style().point_unvisited;
            self.progress.look(self.sim.points().len(), [u.r, u.g, u.b, u.a * 0.85])
        });
        self.painter.build(&self.sim, self.settings.glow, (start - self.clock).as_secs_f64(), look.as_ref());

        let gpu = ctx.gpu;
        let t = &ctx.target;
        let p = &self.painter;
        let (lw, lh) = (p.width, p.height);
        let id = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        gpu.begin(t);
        gpu.draw(t, lw, lh, &p.background.verts, &gpu.white, Composite::Normal, id, [1.0; 4]);
        gpu.draw(t, lw, lh, &p.stars.verts, &gpu.white, Composite::Normal, id, [1.0; 4]);
        for tr in &p.transforms {
            gpu.draw(t, lw, lh, &p.effects.verts, &gpu.white, p.effect_blend, *tr, [1.0; 4]);
            gpu.draw(t, lw, lh, &p.flashes.verts, &gpu.flash, p.effect_blend, *tr, [1.0; 4]);
            gpu.draw(t, lw, lh, &p.points.verts, &gpu.white, p.point_blend, *tr, [1.0; 4]);
        }
        gpu.draw(t, lw, lh, &p.overlay.verts, &gpu.white, Composite::Normal, id, [1.0; 4]);
        if self.fade > 0.0 {
            if let Some(snap) = &self.snap {
                let a = (self.fade * self.fade).clamp(0.0, 1.0);
                gpu.quad(t, &snap.srv, [0.0, 0.0, 1.0, 1.0], [0.0, 0.0, t.w as f32, t.h as f32], a, 0, true);
            }
        }
        self.frames += 1;
        if self.fade > 0.0 {
            self.fade = (self.fade - real_dt as f32 / self.fade_seconds).max(0.0);
        }
        if let Some((change, fade)) = self.pending.take() {
            // Keep this frame for the crossfade, then switch.
            if self.snap.as_ref().is_none_or(|s| (s.w, s.h) != (t.w, t.h)) {
                self.snap = gpu.texture(t.w, t.h, FMT_BGRA8, None, false).ok();
            }
            if let Some(snap) = &self.snap {
                gpu.copy(snap.tex.0, t.tex);
            }
            self.apply(change);
            self.fade = 1.0;
            self.fade_seconds = fade;
        }
        Ok(true)
    }

    fn gpu_changed(&mut self, _gpu: &std::rc::Rc<crate::gpu::Gpu>) -> Result<(), String> {
        self.snap = None;
        self.fade = 0.0;
        Ok(())
    }

    fn as_windmill(&mut self) -> Option<&mut WindmillScene> {
        Some(self)
    }
}
