//! Images and GIFs: decoded once with WIC, every frame uploaded once as a texture; animating a
//! GIF only switches textures. Between frames nothing runs.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use crate::gpu::{Gpu, Texture, FMT_BGRA8};
use crate::picture;
use crate::scene::{Ctx, Pace, Scene};
use crate::settings::Settings;
use crate::video::Fit;

pub struct PictureScene {
    path: PathBuf,
    title: String,
    frames: Vec<Texture>,
    delays: Vec<u32>,
    size: (u32, u32),
    frame: usize,
    due: Instant,
    playing: bool,
    fit: Fit,
    drawn: bool,
}

impl PictureScene {
    pub fn new(gpu: &Rc<Gpu>, path: &Path, settings: &Settings, title: &str) -> Result<Self, String> {
        let mut s = PictureScene {
            path: path.to_path_buf(),
            title: title.to_string(),
            frames: Vec::new(),
            delays: Vec::new(),
            size: (0, 0),
            frame: 0,
            due: Instant::now(),
            playing: true,
            fit: Fit::from_u32(settings.fit),
            drawn: false,
        };
        s.upload(gpu)?;
        Ok(s)
    }

    fn upload(&mut self, gpu: &Gpu) -> Result<(), String> {
        let pic = unsafe { picture::load(&self.path) }?;
        let mut frames = Vec::with_capacity(pic.frames.len());
        for f in &pic.frames {
            frames.push(gpu.texture(pic.width, pic.height, FMT_BGRA8, Some(f), false)?);
        }
        self.frames = frames;
        self.delays = pic.delays;
        self.size = (pic.width, pic.height);
        self.frame = self.frame.min(self.frames.len().saturating_sub(1));
        self.drawn = false;
        Ok(())
    }

    fn animated(&self) -> bool {
        self.delays.len() > 1
    }
}

impl Scene for PictureScene {
    fn title(&self) -> String {
        self.title.clone()
    }

    fn pace(&self) -> Pace {
        if !self.drawn {
            Pace::At(Instant::now())
        } else if self.animated() && self.playing {
            Pace::At(self.due)
        } else {
            Pace::Idle
        }
    }

    fn render(&mut self, ctx: &mut Ctx) -> Result<bool, String> {
        let mut changed = ctx.force || !self.drawn;
        if self.animated() && self.playing && ctx.now >= self.due {
            if self.drawn {
                self.frame = (self.frame + 1) % self.frames.len();
            }
            let delay = Duration::from_millis(self.delays[self.frame] as u64);
            let due = self.due + delay;
            // After a pause, continue from now instead of racing through missed frames.
            self.due = if due < ctx.now { ctx.now + delay } else { due };
            changed = true;
        }
        if !changed {
            return Ok(false);
        }
        let t = &ctx.target;
        let gpu = ctx.gpu;
        gpu.begin(t);
        gpu.clear(t, [0.0, 0.0, 0.0, 1.0]);
        if let Some(tex) = self.frames.get(self.frame) {
            let (src, dst) = self.fit.layout(self.size.0 as f32, self.size.1 as f32, t.w as f32, t.h as f32);
            gpu.quad(t, &tex.srv, src, dst, 1.0, crate::gpu::BLEND_OPAQUE, false);
        }
        self.drawn = true;
        Ok(true)
    }

    fn set_playing(&mut self, on: bool) {
        if on && !self.playing {
            self.due = Instant::now();
        }
        self.playing = on;
    }

    fn settings_changed(&mut self, old: &Settings, new: &Settings) {
        if old.fit != new.fit {
            self.fit = Fit::from_u32(new.fit);
            self.drawn = false;
        }
    }

    fn gpu_changed(&mut self, gpu: &Rc<Gpu>) -> Result<(), String> {
        self.upload(gpu)
    }

    fn still_image(&self) -> Option<&Path> {
        (!self.animated()).then_some(self.path.as_path())
    }
}
