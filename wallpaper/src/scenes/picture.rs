//! Images and GIFs: decoded once with WIC, every frame uploaded once as a texture; animating a
//! GIF only switches textures. Between frames nothing runs.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use crate::gpu::{Gpu, Texture, FMT_BGRA8};
use crate::picture;
use crate::scene::{Ctx, Pace, Scene};
use crate::settings::Settings;
use crate::video::Fit;

/// The decoded picture on the GPU; monitors showing the same file share it.
struct Frames {
    textures: Vec<Texture>,
    delays: Vec<u32>,
    size: (u32, u32),
}

thread_local! {
    static SHARED: RefCell<Vec<((PathBuf, usize), Weak<Frames>)>> = const { RefCell::new(Vec::new()) };
}

pub struct PictureScene {
    path: PathBuf,
    title: String,
    pic: Rc<Frames>,
    frame: usize,
    due: Instant,
    playing: bool,
    fit: Fit,
    drawn: bool,
}

impl PictureScene {
    pub fn new(gpu: &Rc<Gpu>, path: &Path, settings: &Settings, title: &str) -> Result<Self, String> {
        // Shared per file and device (after a device change nothing old is reused).
        let key = (path.to_path_buf(), Rc::as_ptr(gpu) as usize);
        let pic = SHARED.with(|c| {
            let mut c = c.borrow_mut();
            c.retain(|(_, w)| w.strong_count() > 0);
            c.iter().find(|(k, _)| *k == key).and_then(|(_, w)| w.upgrade())
        });
        let pic = match pic {
            Some(p) => p,
            None => {
                let p = Rc::new(Self::upload(gpu, path)?);
                SHARED.with(|c| c.borrow_mut().push((key.clone(), Rc::downgrade(&p))));
                p
            }
        };
        Ok(PictureScene {
            path: path.to_path_buf(),
            title: title.to_string(),
            pic,
            frame: 0,
            due: Instant::now(),
            playing: true,
            fit: Fit::from_u32(settings.fit),
            drawn: false,
        })
    }

    fn upload(gpu: &Gpu, path: &Path) -> Result<Frames, String> {
        let pic = unsafe { picture::load(path) }?;
        let mut textures = Vec::with_capacity(pic.frames.len());
        for f in &pic.frames {
            textures.push(gpu.texture(pic.width, pic.height, FMT_BGRA8, Some(f), false)?);
        }
        Ok(Frames { textures, delays: pic.delays, size: (pic.width, pic.height) })
    }

    fn animated(&self) -> bool {
        self.pic.delays.len() > 1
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
                self.frame = (self.frame + 1) % self.pic.textures.len();
            }
            let delay = Duration::from_millis(self.pic.delays[self.frame] as u64);
            let due = self.due + delay;
            // After a pause, continue from now instead of racing through missed frames.
            self.due = if due < ctx.now { ctx.now + delay } else { due };
            // Presented late (frame rate cap, battery): skip the frames whose time has passed
            // so the animation keeps its speed. A long gap (pause) restarts from now as above.
            if due < ctx.now && ctx.now - due < Duration::from_secs(1) {
                let (mut frame, mut at) = (self.frame, due);
                loop {
                    let next = (frame + 1) % self.pic.textures.len();
                    let next_at = at + Duration::from_millis(self.pic.delays[next].max(1) as u64);
                    if next_at > ctx.now {
                        self.frame = next;
                        self.due = next_at;
                        break;
                    }
                    frame = next;
                    at = next_at;
                }
            }
            changed = true;
        }
        if !changed {
            return Ok(false);
        }
        let t = &ctx.target;
        let gpu = ctx.gpu;
        gpu.begin(t);
        gpu.clear(t, [0.0, 0.0, 0.0, 1.0]);
        if let Some(tex) = self.pic.textures.get(self.frame) {
            let (src, dst) = self.fit.layout(self.pic.size.0 as f32, self.pic.size.1 as f32, t.w as f32, t.h as f32);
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

    fn gpu_changed(&mut self, _gpu: &Rc<Gpu>) -> Result<(), String> {
        // The textures lived on the old device: make the scene anew.
        Err(String::new())
    }

    fn still_image(&self) -> Option<&Path> {
        (!self.animated()).then_some(self.path.as_path())
    }
}
