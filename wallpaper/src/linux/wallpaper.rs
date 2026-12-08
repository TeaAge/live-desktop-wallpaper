//! The wallpaper on X11: the windmill simulation drawn by the software rasterizer into one
//! desktop-type window per monitor. Other scenes (shaders, videos, pictures) are not ported yet.

use std::time::{Duration, Instant};

use windmill_core::{Config, Rotation, StartMode, Windmill, STYLES};

use super::raster::{fingerprint, Frame, Texture};
use super::x11::{Backdrop, X};
use crate::mesh::{flash_sprite, Composite, Painter};
use crate::settings::{self, Settings};

const FLASH_SIZE: usize = 64;
const MAX_FPS: u32 = 24;

fn sim_config(s: &Settings, seed: u64) -> Config {
    Config {
        num_points: s.points,
        seed,
        start_mode: StartMode::from_u32(s.start),
        speed: s.speed.to_radians(),
        rotation: if s.clockwise { Rotation::Clockwise } else { Rotation::CounterClockwise },
        trail_seconds: s.trail,
        max_sounds_per_sec: 0.0,
        ..Config::default()
    }
}

/// One monitor's windmill.
pub struct Screen {
    pub sim: Windmill,
    pub painter: Painter,
    pub frame: Frame,
    pub backdrop: Option<Backdrop>,
    glow: f32,
    /// The static layers, drawn once: the background on black and the overlay on nothing.
    back: Option<(u64, Frame)>,
    over: Option<(u64, Frame)>,
}

impl Screen {
    pub fn new(w: usize, h: usize, s: &Settings, seed: u64) -> Screen {
        let style = &STYLES[s.style % STYLES.len()];
        let mut sim = Windmill::new(sim_config(s, seed), w as f64, h as f64);
        sim.apply_style(style);
        Screen { painter: Painter::new(w as f32, h as f32, 1.0, style), sim, frame: Frame::new(w, h), backdrop: None, glow: s.glow, back: None, over: None }
    }

    /// Advance the simulation by `dt` seconds and draw the frame.
    pub fn step(&mut self, dt: f64, seconds: f64, flash: &Texture) {
        let mut left = dt;
        while left > 1e-9 {
            let step = left.min(0.25);
            self.sim.step(step);
            left -= step;
        }
        self.painter.build(&self.sim, self.glow, seconds, None);
        let p = &self.painter;
        let id = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        let (w, h) = (self.frame.w, self.frame.h);
        // The background and the overlay only change with the style or the size: draw them
        // once and keep the result.
        let key = fingerprint(&p.background.verts);
        if self.back.as_ref().is_none_or(|(k, _)| *k != key) {
            let mut f = Frame::new(w, h);
            f.clear([0, 0, 0, 255]);
            f.draw(&p.background.verts, None, Composite::Normal, id, 1.0);
            self.back = Some((key, f));
        }
        let key = fingerprint(&p.overlay.verts);
        if self.over.as_ref().is_none_or(|(k, _)| *k != key) {
            let mut f = Frame::new(w, h);
            f.draw(&p.overlay.verts, None, Composite::Normal, id, 1.0);
            self.over = Some((key, f));
        }
        self.frame.copy_from(&self.back.as_ref().unwrap().1);
        self.frame.draw(&p.stars.verts, None, Composite::Normal, id, 1.0);
        for tr in &p.transforms {
            self.frame.draw(&p.effects.verts, None, p.effect_blend, *tr, 1.0);
            self.frame.draw(&p.flashes.verts, Some(flash), p.effect_blend, *tr, 1.0);
            self.frame.draw(&p.points.verts, None, p.point_blend, *tr, 1.0);
        }
        // The alpha byte is not shown (the window has the root's depth of 24 bits), so there
        // is nothing to fix up here.
    }
}

pub fn flash_texture() -> Texture {
    Texture::new(FLASH_SIZE, flash_sprite(FLASH_SIZE))
}

pub fn run(stop: &std::sync::atomic::AtomicBool) -> Result<(), String> {
    let s = Settings::load(&settings::path());
    let mut x = X::connect()?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
    let desk = x.sense(now, 1.0, false).desk;
    let seed = if s.seed == 0 { super::new_seed() & 0xFFFF_FFFF } else { s.seed };
    let mut screens = Vec::new();
    for m in &desk.monitors {
        let (w, h) = ((m.rect.r - m.rect.l) as usize, (m.rect.b - m.rect.t) as usize);
        let mut sc = Screen::new(w, h, &s, seed);
        sc.backdrop = Some(x.backdrop(m.rect)?);
        screens.push(sc);
    }
    eprintln!("windmill: wallpaper on {} monitor(s), software rendering", screens.len());
    let flash = flash_texture();
    let started = Instant::now();
    let mut last = started;
    let frames_limit = std::env::var("WINDMILL_FRAMES").ok().and_then(|v| v.parse::<u64>().ok());
    let mut frames = 0u64;
    let debug = std::env::var_os("WINDMILL_DEBUG").is_some();
    // Software rendering costs CPU: at most 24 frames a second however high `bildrate` is
    // (the Windows default of 60 would keep a core busy); lower values are honoured.
    let fps = if s.fps == 0 { MAX_FPS } else { s.fps.clamp(5, MAX_FPS) } as f32;
    while !stop.load(std::sync::atomic::Ordering::Relaxed) {
        let t0 = Instant::now();
        let dt = (t0 - last).as_secs_f64().min(1.0);
        last = t0;
        x.drain();
        let drawn = Instant::now();
        for sc in &mut screens {
            sc.step(dt, (t0 - started).as_secs_f64(), &flash);
            if let (Some(b), Some((_, overlay))) = (&sc.backdrop, &sc.over) {
                x.present_over(b, &sc.frame, overlay);
            }
        }
        x.flush();
        // The server reads the shared memory after this point: wait before the next frame.
        x.sync();
        frames += 1;
        if debug && frames % 30 == 0 {
            eprintln!("windmill: frame {frames}: {:.1} ms to draw and show", drawn.elapsed().as_secs_f64() * 1000.0);
        }
        if frames_limit.is_some_and(|n| frames >= n) {
            break;
        }
        let frame = Duration::from_secs_f32(1.0 / fps);
        let spent = t0.elapsed();
        if spent < frame {
            std::thread::sleep(frame - spent);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Draw time per 1920x1080 frame: `cargo test --release -p windmill-wallpaper time_frame
    /// -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn time_frame() {
        let s = Settings::default();
        let flash = flash_texture();
        let mut sc = Screen::new(1920, 1080, &s, 1);
        let mut out = vec![0u8; 1920 * 1080 * 4];
        let (mut draw, mut merge) = (Duration::ZERO, Duration::ZERO);
        for i in 0..390 {
            let t0 = Instant::now();
            sc.step(1.0 / 24.0, i as f64 / 24.0, &flash);
            let t1 = Instant::now();
            sc.frame.over_into(&sc.over.as_ref().unwrap().1, &mut out);
            std::hint::black_box(&mut out);
            // The first frames build the cached layers and an empty trail.
            if i >= 90 {
                draw += t1 - t0;
                merge += t1.elapsed();
            }
        }
        eprintln!("draw {:?} + vignette {:?} per frame", draw / 300, merge / 300);
    }

    #[test]
    fn every_style_draws_something_visible_in_software() {
        let s = Settings::default();
        let flash = flash_texture();
        for (i, style) in STYLES.iter().enumerate() {
            let mut sc = Screen::new(320, 180, &Settings { style: i, ..s.clone() }, 1);
            for _ in 0..30 {
                sc.step(1.0 / 30.0, 1.0, &flash);
            }
            let lit = sc.frame.px.chunks_exact(4).filter(|p| p[0] as u32 + p[1] as u32 + p[2] as u32 > 30).count();
            assert!(lit > 50, "{} draws nothing ({lit} lit pixels)", style.name);
        }
    }
}
