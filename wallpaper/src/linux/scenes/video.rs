//! Video wallpapers: GStreamer (loaded with `dlopen`) decodes, in hardware where the system can,
//! and the pictures are drawn from DMABufs or uploaded planes ([`crate::linux::gl::video`]).
//! The decoder's thread wakes the engine for a new picture, so nothing polls. Monitors showing
//! the same file share one player (as on Windows).

mod frame;
mod gst;
mod player;

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::time::Instant;

use crate::fit::Fit;
use crate::linux::gl::Gpu;
use crate::linux::scene::{Ctx, Env, Pace, Scene};
use crate::linux::wake::Waker;
use crate::settings::Settings;
use player::Player;

/// A player and the picture it shows, shared by the monitors that show the file.
struct Video {
    gpu: Rc<Gpu>,
    path: PathBuf,
    sound: bool,
    waker: Waker,
    player: Player,
    picture: Option<frame::Picture>,
    /// The number of the player's picture that is on the GPU.
    serial: u64,
    /// Monitors that show this video and can be seen (it plays while there is one).
    viewers: u32,
    /// DMABufs did not work: pictures come through system memory.
    uploading: bool,
}

/// File, GPU and whether there is sound (a player made without it has none to turn on).
type Key = (PathBuf, usize, bool);

thread_local! {
    static PLAYERS: RefCell<Vec<(Key, Weak<RefCell<Video>>)>> = const { RefCell::new(Vec::new()) };
}

impl Video {
    fn open(gpu: &Rc<Gpu>, path: &Path, sound: bool, waker: &Waker) -> Result<Video, String> {
        // `WINDMILL_VIDEO_UPLOAD=1`: without DMABufs, to find out whether they are at fault.
        let dmabuf = match std::env::var_os("WINDMILL_VIDEO_UPLOAD") {
            Some(_) => Vec::new(),
            None => frame::drm_formats(gpu.dmabuf_formats()),
        };
        let player = Player::open(path, sound, &dmabuf, waker.clone())?;
        let mut video = Video { gpu: gpu.clone(), path: path.to_path_buf(), sound, waker: waker.clone(), player, picture: None, serial: 0, viewers: 0, uploading: dmabuf.is_empty() };
        video.update()?;
        if let Some(p) = &video.picture {
            let (w, h) = p.video_size();
            crate::linux::log(&format!("video: {w}x{h} {}, decoder {} ({})", p.memory(), video.player.decoder(), path.display()));
        }
        Ok(video)
    }

    /// Put the player's newest picture on the GPU.
    fn update(&mut self) -> Result<(), String> {
        if let Some(e) = self.player.error() {
            return Err(e);
        }
        let serial = self.player.serial();
        let Some(sample) = self.player.take() else { return Ok(()) };
        self.serial = serial;
        match frame::show(&self.gpu, sample, self.picture.take()) {
            Ok(p) => self.picture = Some(p),
            Err(e) if !self.uploading => {
                crate::linux::log(&format!("video without DMABufs from now on: {e}"));
                // Starts the file again, which only happens before it was ever seen.
                self.uploading = true;
                self.player = Player::open(&self.path, self.sound, &[], self.waker.clone())?;
                self.serial = 0;
                self.player.set_playing(self.viewers > 0);
                return self.update();
            }
            Err(e) => return Err(format!("{}: {e}", crate::i18n::tr("Video nicht abspielbar", "Cannot play the video"))),
        }
        Ok(())
    }

    fn view(&mut self, on: bool) {
        self.viewers = if on { self.viewers + 1 } else { self.viewers.saturating_sub(1) };
        self.player.set_playing(self.viewers > 0);
    }
}

/// The player of `path`: the one another monitor has, or a new one.
fn shared(gpu: &Rc<Gpu>, path: &Path, sound: bool, waker: &Waker) -> Result<Rc<RefCell<Video>>, String> {
    let key = (path.to_path_buf(), Rc::as_ptr(gpu) as usize, sound);
    let known = PLAYERS.with(|p| {
        let mut p = p.borrow_mut();
        p.retain(|(_, w)| w.strong_count() > 0);
        // A failed player stays while old scenes hold it: never hand it out again.
        p.iter().filter(|(k, _)| *k == key).filter_map(|(_, w)| w.upgrade()).find(|v| v.borrow().player.error().is_none())
    });
    if let Some(video) = known {
        return Ok(video);
    }
    let video = Rc::new(RefCell::new(Video::open(gpu, path, sound, waker)?));
    PLAYERS.with(|p| p.borrow_mut().push((key, Rc::downgrade(&video))));
    Ok(video)
}

struct VideoScene {
    title: String,
    video: Rc<RefCell<Video>>,
    fit: Fit,
    /// The number of the picture drawn here.
    seen: u64,
    playing: bool,
    volume: f32,
}

/// The video at `path`, shown with the fit of `env.settings`.
pub fn create(path: &Path, title: &str, env: &Env) -> Result<Box<dyn Scene>, String> {
    let gpu = env.gpu.ok_or_else(|| crate::i18n::tr("Videos brauchen eine Grafikkarte", "Videos need a graphics chip").to_string())?;
    let video = shared(gpu, path, env.settings.sound, env.waker)?;
    Ok(Box::new(VideoScene { title: title.to_string(), video, fit: Fit::from_u32(env.settings.fit), seen: 0, playing: false, volume: 0.0 }))
}

impl Drop for VideoScene {
    fn drop(&mut self) {
        self.set_playing(false);
    }
}

impl Scene for VideoScene {
    fn title(&self) -> String {
        self.title.clone()
    }

    fn pace(&self) -> Pace {
        let v = self.video.borrow();
        let (serial, arrived) = v.player.latest();
        // `v.serial`: another monitor took the newest picture, draw it here too.
        if v.player.error().is_some() || serial.max(v.serial) != self.seen {
            Pace::At(arrived.unwrap_or_else(Instant::now))
        } else {
            Pace::Idle
        }
    }

    fn frame_rate(&self) -> Option<f64> {
        self.video.borrow().picture.as_ref().and_then(|p| p.fps())
    }

    fn render(&mut self, ctx: &mut Ctx) -> Result<bool, String> {
        let mut v = self.video.borrow_mut();
        v.update()?;
        if v.serial == self.seen && !ctx.force {
            return Ok(false);
        }
        let Some(picture) = &v.picture else { return Ok(false) };
        ctx.gpu.clear([0.0, 0.0, 0.0]);
        let (w, h) = picture.size();
        let (src, dst) = self.fit.layout(w, h, ctx.area.w as f32, ctx.area.h as f32);
        if !picture.draw(ctx.gpu, src, dst) {
            return Err(crate::i18n::tr("Die Grafikkarte kann keine Videobilder zeichnen", "The graphics chip cannot draw video pictures").to_string());
        }
        self.seen = v.serial;
        Ok(true)
    }

    fn set_playing(&mut self, on: bool) {
        if on != self.playing {
            self.playing = on;
            self.video.borrow_mut().view(on);
        }
    }

    fn set_volume(&mut self, volume: f32) {
        self.volume = volume;
        self.video.borrow_mut().player.set_volume(volume);
    }

    fn settings_changed(&mut self, old: &Settings, new: &Settings) {
        self.fit = Fit::from_u32(new.fit);
        if old.sound == new.sound {
            return;
        }
        // Videos are made with or without their sound: make this one again.
        let (gpu, path, waker) = {
            let v = self.video.borrow();
            (v.gpu.clone(), v.path.clone(), v.waker.clone())
        };
        match shared(&gpu, &path, new.sound, &waker) {
            Ok(video) => {
                let playing = self.playing;
                self.set_playing(false);
                self.video = video;
                self.seen = 0;
                self.set_playing(playing);
                self.set_volume(self.volume);
            }
            Err(e) => crate::linux::log(&e),
        }
    }
}
