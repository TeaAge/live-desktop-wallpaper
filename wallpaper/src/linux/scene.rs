//! What a monitor shows on Linux: the [`Scene`] trait and how a library value becomes a scene
//! (the counterpart of the Windows `scene.rs`).

use std::path::Path;
use std::rc::Rc;
use std::time::Instant;

use super::gl::Gpu;
use super::raster::Frame;
use super::scenes::simulation::Simulation;
use super::scenes::{picture, shader, video, windmill::WindmillScene};
use super::wake::Waker;
use crate::i18n::tr;
use crate::library::{self, Kind};
pub use crate::pacing::Pace;
use crate::settings::Settings;

/// The area a scene fills.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub w: u32,
    pub h: u32,
    /// Device pixels per logical pixel.
    pub scale: f32,
}

/// What a scene is made with.
pub struct Env<'a> {
    /// None without a usable graphics chip: then only the windmill and the other simulations
    /// work (software rasterizer).
    pub gpu: Option<&'a Rc<Gpu>>,
    pub area: Area,
    pub settings: &'a Settings,
    /// Wakes the engine from another thread (a decoder that has a new frame): the engine then
    /// asks every scene for its [`Scene::pace`] again.
    pub waker: &'a Waker,
}

/// The mouse in window pixels (only while it is over the desktop).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mouse {
    pub x: f32,
    pub y: f32,
    pub down: bool,
}

/// Everything a scene needs to draw one frame. The window is bound already
/// ([`Gpu::begin`]); its size is `area.w` x `area.h`.
pub struct Ctx<'a> {
    pub gpu: &'a Rc<Gpu>,
    pub area: Area,
    pub now: Instant,
    /// Given to scenes that ask for it ([`Scene::wants_mouse`]) while the setting is on.
    pub mouse: Option<Mouse>,
    /// Draw even if nothing changed (fade, window uncovered): the old content is gone.
    pub force: bool,
}

pub trait Scene {
    fn title(&self) -> String;
    /// When the next frame is wanted. Asked again after every wake-up of the engine, so it must
    /// be cheap. A video returns `At(due)` while a frame waits and `Idle` until its decoder
    /// calls [`Waker::wake`].
    fn pace(&self) -> Pace;
    /// Draw into the window. Returns whether something was drawn (then it is shown).
    fn render(&mut self, ctx: &mut Ctx) -> Result<bool, String>;
    /// Draw without a graphics chip: the frame and, if the scene has one, a layer over it
    /// (BGRA, window size). None for scenes that need the GPU.
    fn render_software(&mut self, _now: Instant) -> Option<(&Frame, Option<&Frame>)> {
        None
    }
    /// The window changed (monitor layout); [`Ctx::area`] has the new size as well.
    fn resize(&mut self, _area: Area) {}
    /// Hidden or paused (`false`): stop decoding, the clock of the medium and the sound. A new
    /// scene stands still until the engine calls this with `true`; a `render` with
    /// [`Ctx::force`] may come before that and should show the first picture if there is one.
    fn set_playing(&mut self, _on: bool) {}
    fn settings_changed(&mut self, _old: &Settings, _new: &Settings) {}
    /// A line for the tray tooltip and menu (progress of the windmill, ...).
    fn status(&self) -> String {
        String::new()
    }
    /// The scene keeps a clock that runs while it is hidden (the windmill): `background` is
    /// then called now and then.
    fn has_background(&self) -> bool {
        false
    }
    fn background(&mut self) {}
    /// Reacts to the pointer: only then does the engine ask the X server for it.
    fn wants_mouse(&self) -> bool {
        false
    }
    /// Volume of the scene's own sound, 0..1 (0 = silent for now).
    fn set_volume(&mut self, _volume: f32) {}
    /// Frames per second of a video (whose frames come by its own clock), else None.
    fn frame_rate(&self) -> Option<f64> {
        None
    }
    /// Still reading its file: the window keeps what it shows and a crossfade waits. The scene
    /// calls [`Waker::wake`] when this changes.
    fn loading(&self) -> bool {
        false
    }
    /// The file, if all the scene shows is this still picture (and it has been drawn): the
    /// desktop can show it itself (`standbild_windows`).
    fn still_image(&self) -> Option<&Path> {
        None
    }
    fn as_windmill(&mut self) -> Option<&mut WindmillScene> {
        None
    }
}

/// Make the scene a library value names, as on Windows. Errors say what went wrong (shown to
/// the user and logged; the engine then shows the windmill).
pub fn create(value: &str, env: &Env) -> Result<Box<dyn Scene>, String> {
    if let Some(name) = library::builtin(value) {
        if name == library::WINDMILL {
            return Ok(Box::new(WindmillScene::new(env.area, env.settings)));
        }
        if let Some(simulation) = Simulation::new(name, env.area, env.settings) {
            return Ok(Box::new(simulation));
        }
        if let Some(scene) = shader::builtin(name, env) {
            return scene;
        }
        return Err(format!("{}: {name}", tr("Diese Simulation gibt es unter Linux noch nicht", "This simulation is not available on Linux yet")));
    }
    if let Some(dir) = value.strip_prefix(library::FOLDER_PREFIX) {
        // A folder with media arrives here as one of its files (see `rotation`).
        return Err(format!("{}: {dir}", tr("Ordner leer", "Folder empty")));
    }
    let unknown = || format!("{}: {value}", tr("unbekannt", "unknown"));
    let entry = library::find(&library::scan_cached(env.settings), value).ok_or_else(unknown)?;
    let path = entry.path().ok_or_else(unknown)?;
    // The library compares names ignoring case; Linux files may differ in case only.
    let path = if Path::new(value).is_file() { Path::new(value).to_path_buf() } else { path };
    if !path.exists() {
        return Err(format!("{}: {}", tr("Datei fehlt", "File is missing"), path.display()));
    }
    match entry.kind {
        Kind::Video => video::create(&path, &entry.title, env),
        Kind::Image | Kind::Gif => picture::create(&path, &entry.title, env),
        Kind::Shader => shader::create(&path, &entry.title, env),
        Kind::Simulation | Kind::Folder => Err(unknown()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::linux::control;

    /// What the settings offer as built-in, and what a machine without a graphics chip gets.
    #[test]
    fn built_in_animations_without_a_graphics_chip() {
        let (_commands, inbox) = control::channel().unwrap();
        let settings = Settings::default();
        let env = Env { gpu: None, area: Area { w: 160, h: 90, scale: 1.0 }, settings: &settings, waker: inbox.waker() };
        let mut missing = Vec::new();
        for &(name, _, _) in library::BUILTINS {
            match create(name, &env) {
                Ok(mut scene) => {
                    scene.set_playing(true);
                    assert!(scene.render_software(Instant::now()).is_some(), "{name} draws nothing");
                    assert_eq!(scene.title(), library::builtin_title(name).unwrap());
                }
                Err(_) => missing.push(name),
            }
        }
        // The four shaders need the chip; the other three do not exist on Linux yet.
        assert_eq!(missing, ["reaktion", "mandelbrot", "himmel", "polarlicht", "plasma", "spektrum", "katzenhaus"]);
    }
}
