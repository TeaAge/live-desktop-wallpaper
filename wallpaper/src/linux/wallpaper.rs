//! The wallpaper on X11: the windmill simulation in one desktop-type window per monitor, drawn
//! by the GPU (`gl.rs`) or, where there is none, by the software rasterizer. Other scenes
//! (shaders, videos, pictures) are not ported yet.

use std::time::{Duration, Instant};

use windmill_core::{Config, Rotation, StartMode, Windmill, STYLES};

use super::gl::{Gpu, Surface};
use super::raster::{fingerprint, Frame, Texture};
use super::x11::{Backdrop, X};
use crate::mesh::{flash_sprite, Composite, Painter};
use crate::settings::{self, Settings};

const FLASH_SIZE: usize = 64;
/// The GPU leaves the CPU a percent or two at this rate.
const MAX_FPS_GPU: u32 = 30;
/// Software rendering costs far more: a third of a core even at this rate.
const MAX_FPS_SOFTWARE: u32 = 24;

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

    /// Advance the simulation by `dt` seconds and build the meshes.
    pub fn advance(&mut self, dt: f64, seconds: f64) {
        let mut left = dt;
        while left > 1e-9 {
            let step = left.min(0.25);
            self.sim.step(step);
            left -= step;
        }
        self.painter.build(&self.sim, self.glow, seconds, None);
    }

    /// `advance`, then draw the frame in software.
    pub fn step(&mut self, dt: f64, seconds: f64, flash: &Texture) {
        self.advance(dt, seconds);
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

/// The GPU with one surface per screen.
fn gpu(x: &X, screens: &[Screen]) -> Result<(Gpu, Vec<Surface>), String> {
    if std::env::var_os("WINDMILL_SOFTWARE").is_some() {
        return Err("WINDMILL_SOFTWARE is set".into());
    }
    let gpu = Gpu::new(x.visual(), &flash_sprite(FLASH_SIZE), FLASH_SIZE)?;
    // The surfaces use their own connection: the server must have the windows by now.
    x.sync();
    let surfaces = screens.iter().filter_map(|s| s.backdrop.as_ref().map(|b| gpu.window(b.id(), s.frame.w, s.frame.h))).collect::<Result<_, _>>()?;
    Ok((gpu, surfaces))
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
    let mut gpu = match gpu(&x, &screens) {
        Ok(g) => {
            eprintln!("windmill: wallpaper on {} monitor(s), drawn by {}", screens.len(), g.0.renderer());
            Some(g)
        }
        Err(e) => {
            eprintln!("windmill: wallpaper on {} monitor(s), software rendering ({e})", screens.len());
            None
        }
    };
    let flash = flash_texture();
    let started = Instant::now();
    let mut last = started;
    let frames_limit = std::env::var("WINDMILL_FRAMES").ok().and_then(|v| v.parse::<u64>().ok());
    let mut frames = 0u64;
    let mut lowered = started;
    let debug = std::env::var_os("WINDMILL_DEBUG").is_some();
    // Capped however high `bildrate` is, to spare the CPU; lower values are honoured.
    let max = if gpu.is_some() { MAX_FPS_GPU } else { MAX_FPS_SOFTWARE };
    let fps = if s.fps == 0 { max } else { s.fps.clamp(5, max) } as f32;
    while !stop.load(std::sync::atomic::Ordering::Relaxed) {
        let t0 = Instant::now();
        let dt = (t0 - last).as_secs_f64().min(1.0);
        last = t0;
        x.drain();
        if lowered.elapsed() >= Duration::from_millis(200) {
            lowered = Instant::now();
            screens.iter().filter_map(|s| s.backdrop.as_ref()).for_each(|b| x.keep_below(b));
        }
        let drawn = Instant::now();
        let seconds = (t0 - started).as_secs_f64();
        for (i, sc) in screens.iter_mut().enumerate() {
            if let Some((gpu, surfaces)) = &mut gpu {
                sc.advance(dt, seconds);
                if !(gpu.draw(surfaces[i], &sc.painter) && gpu.show(surfaces[i])) {
                    return Err("the graphics driver stopped drawing".into());
                }
            } else {
                sc.step(dt, seconds, &flash);
                if let (Some(b), Some((_, overlay))) = (&sc.backdrop, &sc.over) {
                    x.present_over(b, &sc.frame, overlay);
                }
            }
        }
        x.flush();
        if gpu.is_none() {
            // The server reads the shared memory after this point: wait before the next frame.
            x.sync();
        }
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

    /// The GPU draws what the software rasterizer draws, for every style. Needs a display and a
    /// graphics chip, so it is skipped where those are missing (CI).
    #[test]
    fn the_gpu_draws_like_the_software_rasterizer() {
        use x11rb::connection::Connection;
        use x11rb::protocol::xproto::{ConnectionExt, CreateWindowAux, WindowClass};
        let Ok((conn, num)) = x11rb::connect(None) else {
            return eprintln!("skipped: no X display");
        };
        let screen = &conn.setup().roots[num];
        let (w, h) = (320usize, 180usize);
        let mut gpu = match Gpu::new(screen.root_visual, &flash_sprite(FLASH_SIZE), FLASH_SIZE) {
            Ok(g) => g,
            Err(e) => return eprintln!("skipped: {e}"),
        };
        // Never mapped: nothing appears on the screen.
        let win = conn.generate_id().unwrap();
        conn.create_window(0, win, screen.root, 0, 0, w as u16, h as u16, 0, WindowClass::INPUT_OUTPUT, 0, &CreateWindowAux::new()).unwrap();
        conn.get_input_focus().unwrap().reply().unwrap();
        let surface = gpu.window(win, w, h).unwrap();
        let flash = flash_texture();
        let s = Settings::default();
        for (i, style) in STYLES.iter().enumerate() {
            let mut sc = Screen::new(w, h, &Settings { style: i, ..s.clone() }, 1);
            for _ in 0..60 {
                sc.step(1.0 / 30.0, 1.0, &flash);
            }
            let mut soft = vec![0u8; w * h * 4];
            sc.frame.over_into(&sc.over.as_ref().unwrap().1, &mut soft);
            assert!(gpu.draw(surface, &sc.painter));
            let hard = gpu.read(surface);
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
