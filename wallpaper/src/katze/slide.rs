//! Windows presentation for the cat slide (#20): a tall, narrow layered window over one monitor
//! that shows the cat clawing down the glass and the fading scratch marks. The visit's logic,
//! timing and look are `windmill_cat::slide`; this file picks the monitor, the position and the
//! scale, remembers when the next visit is due and hands the scratching sound to the mixer.
//!
//! The window is the same click-through, never-activated, topmost sprite window as everywhere
//! else. Nothing here touches another program: no hooks, no injection, no game process access.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::config;
use super::host::Role;
use super::sys::{Shell, Sprite};
use windmill_cat::raster::Image;
use windmill_cat::rng::Rng;
use windmill_cat::slide::{allowed, Conditions, Frequency, Schedule, Slide};
use windmill_cat::sprites::{tint_for, Sprites};
use windmill_cat::voice;
use windmill_cat::world::{Desk, Rect};

const FILE: &str = "rutsche-gedaechtnis.txt";

struct Active {
    slide: Slide,
    mon: Rect,
    zoom: usize,
    /// Screen x of the middle of the cat.
    x: i32,
    width: usize,
}

pub struct SlideHost {
    /// The cat house wallpaper is running.
    pub room_light: bool,
    sprite: Sprite,
    sched: Schedule,
    path: PathBuf,
    sprites: Option<(usize, Sprites)>,
    active: Option<Active>,
    img: Image,
    /// The scratching of this visit and how far the mixer has taken it.
    sound: Vec<f32>,
    sound_pos: usize,
    last_raise: Instant,
}

impl SlideHost {
    pub fn new(shell: &Shell, dir: &Path, seed: u64, freq: u8, hide_from_capture: bool, now: f64) -> Result<Self, String> {
        let sprite = shell.sprite(Role::Other(-4))?;
        sprite.exclude_from_capture(hide_from_capture);
        let path = dir.join(FILE);
        let saved = std::fs::read_to_string(&path).ok().and_then(|s| s.trim().parse::<f64>().ok());
        let sched = Schedule::new(seed, Frequency::from_index(freq), now, saved);
        let host = SlideHost { sprite, sched, path, sprites: None, room_light: false, active: None, img: Image::default(), sound: Vec::new(), sound_pos: 0, last_raise: Instant::now() };
        host.save();
        Ok(host)
    }

    fn save(&self) {
        if let Err(e) = config::write_atomic(&self.path, format!("{:.0}\n", self.sched.next).as_bytes()) {
            super::host::log(&format!("Saving slide time: {e}"));
        }
    }

    pub fn set_frequency(&mut self, freq: u8, now: f64) {
        self.sched.set_frequency(Frequency::from_index(freq), now);
        self.save();
    }

    /// The master switch was turned on: draw a fresh time (a long-past one must not fire).
    pub fn reschedule(&mut self, now: f64) {
        self.sched.reschedule(now);
        self.save();
    }

    pub fn exclude_from_capture(&self, on: bool) {
        self.sprite.exclude_from_capture(on);
    }

    pub fn fps(&self) -> Option<f32> {
        self.active.as_ref().map(|_| 30.0)
    }

    /// The scratching for the mixer: fills `out` (mono, 48 kHz) and returns the screen x the
    /// sound comes from, or `None` when there is nothing to hear.
    pub fn audio(&mut self, out: &mut [f32]) -> Option<f32> {
        out.fill(0.0);
        let x = self.active.as_ref().map(|a| a.x as f32)?;
        if self.sound_pos >= self.sound.len() {
            return None;
        }
        let n = out.len().min(self.sound.len() - self.sound_pos);
        out[..n].copy_from_slice(&self.sound[self.sound_pos..self.sound_pos + n]);
        self.sound_pos += n;
        Some(x)
    }

    fn stop(&mut self) {
        self.active = None;
        self.sound = Vec::new();
        self.sound_pos = 0;
        self.sprite.hide();
    }

    /// Run one frame. `sound`: play the scratching (the cat's sound switch is on).
    pub fn frame(&mut self, dt: f32, now: f64, desk: &Desk, cond: &Conditions, coat: usize, sound: bool) {
        if self.active.is_some() && !allowed(cond) {
            // Fullscreen came up, the session was locked, the cat was hidden: gone at once.
            self.stop();
            return;
        }
        if self.active.is_none() {
            if !self.sched.due(now, cond) {
                return;
            }
            // The next time is drawn whether or not this visit can start.
            self.sched.reschedule(now);
            self.save();
            if !self.start(desk, coat, sound) {
                return;
            }
        }
        let Some(a) = self.active.as_mut() else { return };
        a.slide.step(dt);
        if a.slide.done() {
            self.stop();
            return;
        }
        let Some((_, sp)) = self.sprites.as_ref() else { return };
        a.slide.draw(sp, a.zoom, a.width, a.mon.h() as usize, &mut self.img);
        // As dark as the other cats while the cat house is running.
        if self.room_light {
            let light = windmill_cat::sprites::Light::at(super::host::local_time().0, false);
            windmill_cat::sprites::dim(&mut self.img.px, light.ambient);
        }
        let at = (a.x - a.width as i32 / 2, a.mon.t as i32);
        self.sprite.show(&self.img, at, 1.0);
        // Another always-on-top window (a fullscreen player) may have come up since.
        if self.last_raise.elapsed() > Duration::from_millis(500) {
            self.last_raise = Instant::now();
            self.sprite.raise();
        }
    }

    fn start(&mut self, desk: &Desk, coat: usize, sound: bool) -> bool {
        if desk.monitors.is_empty() {
            return false;
        }
        if self.sprites.as_ref().is_none_or(|(c, _)| *c != coat) {
            match Sprites::load(tint_for(coat)) {
                Ok(sp) => self.sprites = Some((coat, sp)),
                Err(e) => {
                    super::host::log(&format!("Slide sprites: {e}"));
                    return false;
                }
            }
        }
        let rng: &mut Rng = self.sched.rng();
        // One random monitor per visit; its own scale handles different DPI.
        let mon = &desk.monitors[rng.below(desk.monitors.len())];
        let zoom = ((mon.scale / 0.45).round() as usize).clamp(2, 12);
        let r = mon.rect;
        let x = (r.l + r.w() * rng.range(0.08, 0.92)) as i32;
        let (_, cat_h) = Slide::cat_size(&self.sprites.as_ref().unwrap().1, zoom);
        let slide = Slide::random(rng, r.h(), cat_h as f32);
        if sound {
            let spans = slide.claw_spans();
            let mut srng = Rng::new(rng.next_u64());
            self.sound = voice::scratch(&mut srng, &spans, slide.total);
            self.sound_pos = 0;
        }
        super::host::log(&format!("Slide: {:?} at x={x}", slide.variant));
        self.active = Some(Active { slide, mon: r, zoom, x, width: 52 * zoom });
        true
    }

    pub fn shutdown(&mut self) {
        self.stop();
        self.save();
    }
}
