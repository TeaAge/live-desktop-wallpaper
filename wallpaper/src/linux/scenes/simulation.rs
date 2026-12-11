//! The built-in simulations besides the windmill: the ones written for Windows (see
//! [`crate::linux::shared`]) as scenes of the Linux engine, drawn by the graphics chip or,
//! without one, by the software rasterizer. Also their preview pictures.

use std::rc::Rc;
use std::time::{Duration, Instant};

use crate::gpu::{Gpu, Target};
use crate::linux::raster::Frame;
use crate::linux::scene::{Area, Ctx, Mouse, Pace, Scene};
use crate::scene::Scene as Shared;
use crate::scenes::{dvd, parkour, sims};
use crate::settings::Settings;

pub struct Simulation {
    inner: Box<dyn Shared>,
    area: Area,
    /// The renderer the simulation sees, over OpenGL or over memory; made with the first picture.
    gpu: Option<Rc<Gpu>>,
    /// The last picture drawn in software.
    frame: Frame,
    /// Reacts to the pointer.
    mouse: bool,
}

/// The simulation of this built-in name, or None if Linux has none of that name here.
fn inner(name: &str, area: Area, settings: &Settings) -> Option<(Box<dyn Shared>, bool)> {
    let a = crate::scene::Area { w: area.w, h: area.h, scale: area.scale, hwnd: 0 };
    Some(match name {
        "leben" => (Box::new(sims::Life::new(a)), true),
        "schwarm" => (Box::new(sims::Boids::new(a)), true),
        "pendel" => (Box::new(sims::Pendulums::new(a)), false),
        "lorenz" => (Box::new(sims::Lorenz::new(a)), false),
        "fourier" => (Box::new(sims::Fourier::new(a)), false),
        "sonnensystem" => (Box::new(sims::Solar::new(a)), false),
        "parkour" => (Box::new(parkour::Parkour::new(a, settings)), false),
        "dvd" => (Box::new(dvd::Dvd::new(a)), false),
        _ => return None,
    })
}

impl Simulation {
    pub fn new(name: &str, area: Area, settings: &Settings) -> Option<Simulation> {
        let (inner, mouse) = inner(name, area, settings)?;
        Some(Simulation { inner, area, gpu: None, frame: Frame::new(area.w as usize, area.h as usize), mouse })
    }

    /// One frame with the renderer in `self.gpu`.
    fn draw(&mut self, now: Instant, mouse: Option<Mouse>) -> Result<bool, String> {
        let Some(gpu) = &self.gpu else { return Ok(false) };
        let target = Target { w: self.area.w, h: self.area.h };
        self.inner.render(&mut crate::scene::Ctx { gpu, target, now, scale: self.area.scale, mouse, audio: None })
    }
}

impl Scene for Simulation {
    fn title(&self) -> String {
        self.inner.title()
    }

    fn pace(&self) -> Pace {
        self.inner.pace()
    }

    fn render(&mut self, ctx: &mut Ctx) -> Result<bool, String> {
        self.resize(ctx.area);
        if self.gpu.is_none() {
            self.gpu = Some(Rc::new(Gpu::chip(ctx.gpu.clone())));
        }
        self.draw(ctx.now, ctx.mouse)
    }

    fn render_software(&mut self, now: Instant) -> Option<(&Frame, Option<&Frame>)> {
        let (w, h) = (self.area.w as usize, self.area.h as usize);
        if self.gpu.is_none() {
            self.gpu = Some(Rc::new(Gpu::software(w, h)));
        }
        if !self.draw(now, None).ok()? {
            return None;
        }
        self.gpu.as_ref()?.swap_frame(&mut self.frame);
        Some((&self.frame, None))
    }

    fn resize(&mut self, area: Area) {
        if area == self.area {
            return;
        }
        // The frame in memory has the old size; the one on the chip is made anew just as well.
        self.gpu = None;
        self.frame = Frame::new(area.w as usize, area.h as usize);
        self.area = area;
        self.inner.resize(area.w, area.h, area.scale);
    }

    fn set_playing(&mut self, on: bool) {
        self.inner.set_playing(on);
    }

    fn settings_changed(&mut self, old: &Settings, new: &Settings) {
        self.inner.settings_changed(old, new);
    }

    fn wants_mouse(&self) -> bool {
        self.mouse
    }
}

/// A simulation running by a clock of its own, for the previews of the settings window.
pub struct Preview {
    scene: Simulation,
    clock: Instant,
}

impl Preview {
    /// `w` x `h` pixels, looking like a screen 960 wide.
    pub fn new(name: &str, w: u32, h: u32, settings: &Settings) -> Option<Preview> {
        let mut scene = Simulation::new(name, Area { w, h, scale: w as f32 / 960.0 }, settings)?;
        scene.set_playing(true);
        Some(Preview { scene, clock: Instant::now() })
    }

    /// The picture `seconds` after the last one, as opaque BGRA.
    pub fn frame(&mut self, seconds: f64) -> Vec<u8> {
        self.clock += Duration::from_secs_f64(seconds.max(0.0));
        let mut px = match self.scene.render_software(self.clock) {
            Some((frame, _)) => frame.px.clone(),
            None => vec![0; self.scene.frame.px.len()],
        };
        px.chunks_exact_mut(4).for_each(|p| p[3] = 255);
        px
    }

    /// Let it run for a while, so trails and flocks have formed.
    pub fn warm_up(&mut self, frames: usize) -> Vec<u8> {
        for _ in 1..frames {
            self.frame(1.0 / 30.0);
        }
        self.frame(1.0 / 30.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::linux::gl::test_surface;

    const NAMES: [&str; 8] = ["leben", "schwarm", "pendel", "lorenz", "fourier", "sonnensystem", "parkour", "dvd"];

    fn colours(px: &[u8]) -> usize {
        px.chunks_exact(4).map(|p| [p[0], p[1], p[2]]).collect::<std::collections::HashSet<_>>().len()
    }

    #[test]
    fn every_simulation_draws_and_moves_in_software() {
        for name in NAMES {
            let mut p = Preview::new(name, 320, 180, &Settings::default()).unwrap();
            let first = p.warm_up(45);
            assert_eq!(first.len(), 320 * 180 * 4, "{name}");
            assert!(colours(&first) > 10, "{name} draws next to nothing ({} colours)", colours(&first));
            let bright = first.chunks_exact(4).filter(|p| p[0].max(p[1]).max(p[2]) > 60).count();
            assert!(bright > 20, "{name} stays dark ({bright} bright pixels)");
            // The planets move in real time: nothing to see within seconds.
            if name != "sonnensystem" {
                assert!(p.warm_up(45) != first, "{name} stands still");
            }
        }
    }

    #[test]
    fn paused_they_ask_for_no_frames_and_resizing_works() {
        for name in NAMES {
            let mut s = Simulation::new(name, Area { w: 320, h: 180, scale: 1.0 }, &Settings::default()).unwrap();
            assert_eq!(s.title(), crate::library::builtin_title(name).unwrap(), "{name}");
            s.set_playing(true);
            assert!(matches!(s.pace(), Pace::Vsync(_)), "{name}");
            let now = Instant::now();
            assert!(s.render_software(now).is_some(), "{name}");
            s.set_playing(false);
            // The solar system keeps its few frames a second.
            if name != "sonnensystem" {
                assert_eq!(s.pace(), Pace::Idle, "{name}");
            }
            // A monitor change, then a settings change, between two frames.
            s.resize(Area { w: 200, h: 300, scale: 2.0 });
            s.settings_changed(&Settings::default(), &Settings { parkour_seed: Some(5), parkour_theme: 2, ..Settings::default() });
            s.set_playing(true);
            let (frame, _) = s.render_software(now + Duration::from_millis(40)).unwrap();
            assert_eq!((frame.w, frame.h, frame.px.len()), (200, 300, 200 * 300 * 4), "{name}");
            // The Game of Life has just started to light up its cells.
            assert!(colours(&frame.px) > 1, "{name} after resizing");
        }
    }

    #[test]
    fn names_without_a_simulation_are_refused() {
        for name in ["windmuehle", "plasma", "spektrum", "katzenhaus", "nothing"] {
            assert!(Simulation::new(name, Area { w: 64, h: 36, scale: 1.0 }, &Settings::default()).is_none(), "{name}");
        }
    }

    /// Both ways of drawing give the same picture.
    #[test]
    fn the_gpu_draws_the_simulations_like_the_software_rasterizer() {
        let (w, h) = (320u32, 180u32);
        let Some((gpu, _, _conn)) = test_surface(w as usize, h as usize) else { return };
        let area = Area { w, h, scale: 1.0 };
        for name in NAMES {
            let mut s = Simulation::new(name, area, &Settings::default()).unwrap();
            s.set_playing(true);
            let mut now = Instant::now();
            for _ in 0..30 {
                now += Duration::from_millis(33);
                s.render_software(now).unwrap();
            }
            // The same moment again and again: nothing moves (the fading cells of the Game of
            // Life settle after a few pictures).
            for _ in 0..40 {
                s.render_software(now).unwrap();
            }
            let soft = s.render_software(now).unwrap().0.px.clone();
            // The same simulation, now on the chip.
            s.gpu = None;
            let chip = Rc::new(Gpu::chip(gpu.clone()));
            let _ = s.inner.gpu_changed(&chip);
            gpu.clear([1.0, 0.0, 1.0]);
            assert!(s.render(&mut Ctx { gpu: &gpu, area, now, mouse: None, force: true }).unwrap(), "{name}");
            let hard = gpu.read();
            let diff: u64 = soft.chunks_exact(4).zip(hard.chunks_exact(3)).map(|(a, b)| (0..3).map(|k| a[2 - k].abs_diff(b[k]) as u64).sum::<u64>()).sum();
            let mean = diff as f64 / (w * h * 3) as f64;
            assert!(mean < 4.0, "{name}: the GPU picture differs by {mean:.2} levels on average");
        }
    }
}
