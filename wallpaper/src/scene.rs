//! What a monitor shows: the [`Scene`] trait and how a library value becomes a scene.

use std::path::Path;
use std::rc::Rc;
use std::time::Instant;

use crate::gpu::{Gpu, Target};
use crate::library::{self, Kind};
use crate::settings::Settings;
use crate::sound::{SoundOut, Spectrum};

/// The mouse in target pixels while over the desktop or an interactive preview.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mouse {
    pub x: f32,
    pub y: f32,
    pub down: bool,
}

impl Mouse {
    /// Client coordinates for an interactive preview or a windowed scene.
    /// Ignore the title bar and any other window covering the preview.
    pub fn in_window(hwnd: crate::win32::HWND) -> Option<Self> {
        use crate::win32::*;
        let mut p = POINT::default();
        let mut r = RECT::default();
        // SAFETY: the two output buffers are local and Windows validates the handle.
        unsafe {
            if hwnd == 0 || GetCursorPos(&mut p) == 0 || WindowFromPoint(p) != hwnd || ScreenToClient(hwnd, &mut p) == 0 || GetClientRect(hwnd, &mut r) == 0 {
                return None;
            }
            if !(0..r.right).contains(&p.x) || !(0..r.bottom).contains(&p.y) {
                return None;
            }
            Some(Self { x: p.x as f32, y: p.y as f32, down: GetAsyncKeyState(VK_LBUTTON) < 0 })
        }
    }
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
    pub sound: Option<&'a SoundOut>,
    /// Draw even if nothing changed (fade, resize, window uncovered).
    pub force: bool,
}

pub use crate::pacing::Pace;

pub trait Scene {
    fn title(&self) -> String;
    fn pace(&self) -> Pace;
    /// Draw into `ctx.target`. Returns whether something was drawn (then it is presented).
    fn render(&mut self, ctx: &mut Ctx) -> Result<bool, String>;
    fn resize(&mut self, _w: u32, _h: u32, _scale: f32) {}
    /// Paused by the user, or hidden (covered, screen off): stop the clock and the sound.
    fn set_playing(&mut self, _on: bool) {}
    fn settings_changed(&mut self, _old: &Settings, _new: &Settings) {}
    /// A line for the tray tooltip and menu (progress of the windmill, ...).
    fn status(&self) -> String {
        String::new()
    }
    /// The scene keeps a clock that runs while it is hidden (the windmill).
    fn background(&mut self) {}
    /// Sound of the scene itself (Media Engine videos), 0..1.
    fn set_volume(&mut self, _v: f32) {}
    /// Wants the spectrum of the system sound.
    fn wants_audio(&self) -> bool {
        false
    }
    /// Draws into its own window instead of `ctx.target` (GLSL shaders on OpenGL).
    fn own_window(&self) -> bool {
        false
    }
    /// Frames per second of a video (whose frames come by its own clock), else None.
    fn frame_rate(&self) -> Option<f64> {
        None
    }
    /// Nudge the video clock so frames fall just after the vertical blanks of the monitor
    /// (`vblank` the last one, `period` between two). `owner` names the monitor: a video on two
    /// monitors follows only the first that asks.
    fn lock_phase(&mut self, _vblank: std::time::Instant, _period: std::time::Duration, _owner: usize) {}
    /// The GPU device was replaced: recreate what lived on the old one. Err = make the scene
    /// anew from its value.
    fn gpu_changed(&mut self, _gpu: &Rc<Gpu>) -> Result<(), String> {
        Err(String::new())
    }
    fn as_windmill(&mut self) -> Option<&mut crate::scenes::windmill::WindmillScene> {
        None
    }
    fn as_cat_house(&mut self) -> Option<&mut crate::scenes::cathouse::CatHouse> {
        None
    }
    /// A still image (can be handed to Windows' own wallpaper).
    fn still_image(&self) -> Option<&Path> {
        None
    }
}

/// Size and look of the area a scene fills.
#[derive(Clone, Copy, Debug)]
pub struct Area {
    pub w: u32,
    pub h: u32,
    pub scale: f32,
    pub hwnd: crate::win32::HWND,
}

/// Make the scene a library value names. Errors name what went wrong.
pub fn create(value: &str, gpu: &Rc<Gpu>, area: Area, settings: &Settings, sound: Option<&SoundOut>) -> Result<Box<dyn Scene>, String> {
    use crate::scenes::*;
    if let Some(sim) = library::builtin(value) {
        return builtin(sim, gpu, area, settings);
    }
    let entry = library::find(&library::scan_cached(settings), value).ok_or_else(|| format!("unbekannt: {value}"))?;
    let path = entry.path().ok_or("kein Pfad")?;
    if !path.exists() {
        return Err(format!("Datei fehlt: {}", path.display()));
    }
    match entry.kind {
        Kind::Video => Ok(Box::new(video::VideoScene::new(gpu, area, &path, settings, sound, &entry.title)?)),
        Kind::Image | Kind::Gif => Ok(Box::new(picture::PictureScene::new(gpu, &path, settings, &entry.title)?)),
        Kind::Shader => {
            let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            if ext == "hlsl" || ext == "fx" {
                Ok(Box::new(shader::ShaderScene::from_file(gpu, &path, &entry.title)?))
            } else {
                Ok(Box::new(glsl::GlslScene::new(area, &path, &entry.title)?))
            }
        }
        Kind::Simulation | Kind::Folder => Err(format!("unbekannt: {value}")),
    }
}

fn builtin(name: &str, gpu: &Rc<Gpu>, area: Area, settings: &Settings) -> Result<Box<dyn Scene>, String> {
    use crate::scenes::*;
    Ok(match name {
        library::WINDMILL => Box::new(windmill::WindmillScene::new(area, settings)),
        "leben" => Box::new(sims::Life::new(area)),
        "schwarm" => Box::new(sims::Boids::new(area)),
        "pendel" => Box::new(sims::Pendulums::new(area)),
        "lorenz" => Box::new(sims::Lorenz::new(area)),
        "fourier" => Box::new(sims::Fourier::new(area)),
        "sonnensystem" => Box::new(sims::Solar::new(area)),
        "spektrum" => Box::new(sims::SpectrumScene::new(area)),
        "reaktion" => Box::new(reaction::Reaction::new(gpu, area)?),
        "katzenhaus" => Box::new(cathouse::CatHouse::new(area)?),
        "parkour" => Box::new(parkour::Parkour::new(area, settings)),
        "dvd" => Box::new(dvd::Dvd::new(area)),
        "modellfenster" => Box::new(modelmakers_window::ModelmakersWindow::new(area)),
        "mandelbrot" | "himmel" | "polarlicht" | "plasma" => Box::new(shader::ShaderScene::builtin(gpu, name, settings)?),
        other => return Err(format!("unbekannte Simulation: {other}")),
    })
}
