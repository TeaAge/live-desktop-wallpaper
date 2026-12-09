//! `crate::scene` for the shared simulations: the part of the Windows `scene.rs` they use. The
//! scenes of the Linux engine are [`crate::linux::scene`].

use std::rc::Rc;
use std::time::Instant;

use crate::gpu::{Gpu, Target};
pub use crate::linux::scene::Mouse;
pub use crate::pacing::Pace;
use crate::settings::Settings;

/// The area a scene fills.
#[derive(Clone, Copy, Debug)]
pub struct Area {
    pub w: u32,
    pub h: u32,
    pub scale: f32,
    /// No window handle on Linux; the shared tests write 0.
    #[allow(dead_code)]
    pub hwnd: usize,
}

/// The spectrum of the system sound. Linux does not capture it yet.
pub struct Spectrum {
    pub bands: [f32; 32],
}

/// Everything a scene needs to draw one frame.
pub struct Ctx<'a> {
    pub gpu: &'a Rc<Gpu>,
    pub target: Target,
    pub now: Instant,
    /// Device pixels per logical pixel.
    pub scale: f32,
    pub mouse: Option<Mouse>,
    pub audio: Option<&'a Spectrum>,
}

/// The methods of the Windows trait that the shared simulations implement.
pub trait Scene {
    fn title(&self) -> String;
    fn pace(&self) -> Pace;
    fn render(&mut self, ctx: &mut Ctx) -> Result<bool, String>;
    fn resize(&mut self, _w: u32, _h: u32, _scale: f32) {}
    fn set_playing(&mut self, _on: bool) {}
    fn settings_changed(&mut self, _old: &Settings, _new: &Settings) {}
    /// Only the spectrum wants it, and it is not offered on Linux.
    #[allow(dead_code)]
    fn wants_audio(&self) -> bool {
        false
    }
    /// Direct3D can lose its device; the OpenGL context here stays.
    #[allow(dead_code)]
    fn gpu_changed(&mut self, _gpu: &Rc<Gpu>) -> Result<(), String> {
        Err(String::new())
    }
}
