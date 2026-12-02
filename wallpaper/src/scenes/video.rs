//! Video wallpapers (see [`crate::video`]): plays while visible, pauses while hidden.

use std::path::Path;
use std::rc::Rc;

use crate::gpu::Gpu;
use crate::scene::{Area, Ctx, Pace, Scene};
use crate::settings::Settings;
use crate::sound::SoundOut;
use crate::video::{Fit, VideoPlayer};

pub struct VideoScene {
    player: VideoPlayer,
    path: std::path::PathBuf,
    title: String,
    logged: bool,
    pub description: String,
}

impl VideoScene {
    pub fn new(gpu: &Rc<Gpu>, area: Area, path: &Path, settings: &Settings, sound: Option<&SoundOut>, title: &str) -> Result<Self, String> {
        let volume = sound.map_or(0.0, |s| s.volume());
        let player = unsafe { VideoPlayer::new(gpu, area.w, area.h, path, Fit::from_u32(settings.fit), sound, volume)? };
        let description = player.description.clone();
        Ok(VideoScene { player, path: path.to_path_buf(), title: title.to_string(), logged: false, description })
    }
}

impl Scene for VideoScene {
    fn title(&self) -> String {
        self.title.clone()
    }

    /// Videos bring their own frame rate: look for a new frame at every vertical blank.
    fn pace(&self) -> Pace {
        Pace::Vsync(0)
    }

    fn render(&mut self, ctx: &mut Ctx) -> Result<bool, String> {
        if let Some(e) = self.player.take_error() {
            return Err(e);
        }
        let drew = self.player.render(&ctx.target, ctx.force);
        if drew && !self.logged {
            self.logged = true;
            let (w, h) = self.player.video_size();
            crate::app::log(&format!("Video läuft: {w}×{h}, {} ({})", self.description, self.path.display()));
        }
        Ok(drew)
    }

    fn set_playing(&mut self, on: bool) {
        self.player.set_playing(on);
    }

    fn set_volume(&mut self, v: f32) {
        self.player.set_volume(v);
    }

    fn settings_changed(&mut self, old: &Settings, new: &Settings) {
        if old.fit != new.fit {
            self.player.set_fit(Fit::from_u32(new.fit));
        }
    }
}
