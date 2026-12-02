//! Video wallpapers (see [`crate::video`]): plays while visible, pauses while hidden.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};

use crate::gpu::Gpu;
use crate::scene::{Area, Ctx, Pace, Scene};
use crate::settings::Settings;
use crate::sound::SoundOut;
use crate::video::{Fit, VideoPlayer};

thread_local! {
    /// Players by file: monitors showing the same video share one decoder.
    static PLAYERS: RefCell<Vec<((PathBuf, usize), Weak<RefCell<VideoPlayer>>)>> = const { RefCell::new(Vec::new()) };
}

pub struct VideoScene {
    player: Rc<RefCell<VideoPlayer>>,
    /// Frames of the shared player this scene has drawn.
    seen: u64,
    playing: bool,
    path: std::path::PathBuf,
    title: String,
    logged: bool,
    pub description: String,
}

impl VideoScene {
    pub fn new(gpu: &Rc<Gpu>, area: Area, path: &Path, settings: &Settings, sound: Option<&SoundOut>, title: &str) -> Result<Self, String> {
        let key = (path.to_path_buf(), Rc::as_ptr(gpu) as usize);
        let shared = PLAYERS.with(|p| {
            let mut p = p.borrow_mut();
            p.retain(|(_, w)| w.strong_count() > 0);
            p.iter().find(|(k, _)| *k == key).and_then(|(_, w)| w.upgrade())
        });
        let player = match shared {
            Some(p) => p,
            None => {
                let volume = sound.map_or(0.0, |s| s.volume());
                let mut player = unsafe { VideoPlayer::new(gpu, area.w, area.h, path, Fit::from_u32(settings.fit), sound, volume)? };
                // Plays once a monitor that shows it can be seen.
                player.set_playing(false);
                let p = Rc::new(RefCell::new(player));
                PLAYERS.with(|l| l.borrow_mut().push((key.clone(), Rc::downgrade(&p))));
                p
            }
        };
        let description = player.borrow().description.clone();
        Ok(VideoScene { player, seen: 0, playing: false, path: path.to_path_buf(), title: title.to_string(), logged: false, description })
    }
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

    /// Videos bring their own frame rate.
    fn pace(&self) -> Pace {
        let p = self.player.borrow();
        // Another monitor already showed the newest frame: draw it here too, now.
        if p.frames > self.seen {
            return Pace::At(std::time::Instant::now());
        }
        p.pace()
    }

    fn render(&mut self, ctx: &mut Ctx) -> Result<bool, String> {
        let mut p = self.player.borrow_mut();
        if let Some(e) = p.take_error() {
            return Err(e);
        }
        let behind = p.frames > self.seen;
        let drew = p.render(&ctx.target, ctx.force || behind);
        self.seen = p.frames;
        if drew && !self.logged {
            self.logged = true;
            let (w, h) = p.video_size();
            crate::app::log(&format!("Video läuft: {w}×{h}, {} ({})", self.description, self.path.display()));
        }
        Ok(drew)
    }

    fn set_playing(&mut self, on: bool) {
        // Shared: plays while any monitor shows it.
        if on == self.playing {
            return;
        }
        self.playing = on;
        let mut p = self.player.borrow_mut();
        p.viewers = if on { p.viewers + 1 } else { p.viewers.saturating_sub(1) };
        let play = p.viewers > 0;
        p.set_playing(play);
    }

    fn set_volume(&mut self, v: f32) {
        self.player.borrow_mut().set_volume(v);
    }

    fn settings_changed(&mut self, old: &Settings, new: &Settings) {
        if old.fit != new.fit {
            self.player.borrow_mut().set_fit(Fit::from_u32(new.fit));
        }
    }
}
