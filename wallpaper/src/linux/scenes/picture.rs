//! Pictures and GIFs (owned by the pictures package of issue #9): decoded once, uploaded once,
//! and nothing runs afterwards. So far every file is a still picture (a GIF shows its first
//! frame); the Windows counterpart `scenes/picture.rs` has the GIF timing.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};

use crate::fit::Fit;
use crate::linux::gl::{Blend, Format, Gpu, Texture};
use crate::linux::scene::{Ctx, Env, Pace, Scene};
use crate::settings::Settings;

/// A decoded picture: premultiplied RGBA, rows top to bottom.
pub struct Picture {
    pub width: u32,
    pub height: u32,
    /// The pixels of every frame.
    pub frames: Vec<Vec<u8>>,
    /// Display time of each frame in milliseconds (one entry per frame).
    #[allow(dead_code)] // animation
    pub delays: Vec<u32>,
}

/// Decode the picture at `path`, scaled down to `max` pixels a side if it is larger.
pub fn decode(path: &Path, max: u32) -> Result<Picture, String> {
    let failed = |e: &dyn std::fmt::Display| format!("{}: {e}", crate::i18n::tr("Bild nicht lesbar", "Cannot read the picture"));
    let reader = image::ImageReader::open(path).and_then(|r| r.with_guessed_format()).map_err(|e| failed(&e))?;
    let mut picture = reader.decode().map_err(|e| failed(&e))?;
    if picture.width() > max || picture.height() > max {
        picture = picture.resize(max, max, image::imageops::FilterType::Triangle);
    }
    let alpha = picture.color().has_alpha();
    let mut rgba = picture.into_rgba8();
    let (width, height) = rgba.dimensions();
    if alpha {
        // Shown over black, as Windows does with its premultiplied pixels.
        premultiply(&mut rgba);
    }
    Ok(Picture { width, height, frames: vec![rgba.into_raw()], delays: vec![0] })
}

fn premultiply(rgba: &mut [u8]) {
    for p in rgba.chunks_exact_mut(4) {
        let a = p[3] as u32;
        for c in &mut p[..3] {
            *c = ((*c as u32 * a + 127) / 255) as u8;
        }
    }
}

/// The picture on the GPU; monitors showing the same file share it.
struct Frames {
    textures: Vec<Texture>,
    size: (u32, u32),
}

/// What is shared: the file, its time of writing (an edited file is read again) and the device.
type Key = (PathBuf, Option<std::time::SystemTime>, usize);

thread_local! {
    static SHARED: RefCell<Vec<(Key, Weak<Frames>)>> = const { RefCell::new(Vec::new()) };
}

fn shared(gpu: &Rc<Gpu>, path: &Path) -> Result<Rc<Frames>, String> {
    let key = (path.to_path_buf(), crate::settings::stamp(path), Rc::as_ptr(gpu) as usize);
    let known = SHARED.with(|c| {
        let mut c = c.borrow_mut();
        c.retain(|(_, w)| w.strong_count() > 0);
        c.iter().find(|(k, _)| *k == key).and_then(|(_, w)| w.upgrade())
    });
    if let Some(frames) = known {
        return Ok(frames);
    }
    let picture = decode(path, gpu.max_texture())?;
    let textures = picture.frames.iter().map(|f| gpu.texture(picture.width, picture.height, Format::Rgba, Some(f))).collect::<Result<_, _>>()?;
    let frames = Rc::new(Frames { textures, size: (picture.width, picture.height) });
    SHARED.with(|c| c.borrow_mut().push((key, Rc::downgrade(&frames))));
    Ok(frames)
}

pub struct PictureScene {
    title: String,
    pic: Rc<Frames>,
    fit: Fit,
    drawn: bool,
}

pub fn create(path: &Path, title: &str, env: &Env) -> Result<Box<dyn Scene>, String> {
    let gpu = env.gpu.ok_or_else(|| crate::i18n::tr("Bilder brauchen eine Grafikkarte", "Pictures need a graphics chip").to_string())?;
    Ok(Box::new(PictureScene { title: title.to_string(), pic: shared(gpu, path)?, fit: Fit::from_u32(env.settings.fit), drawn: false }))
}

impl Scene for PictureScene {
    fn title(&self) -> String {
        self.title.clone()
    }

    fn pace(&self) -> Pace {
        if self.drawn {
            Pace::Idle
        } else {
            Pace::At(std::time::Instant::now())
        }
    }

    fn render(&mut self, ctx: &mut Ctx) -> Result<bool, String> {
        if self.drawn && !ctx.force {
            return Ok(false);
        }
        ctx.gpu.clear([0.0, 0.0, 0.0]);
        let (w, h) = (ctx.area.w as f32, ctx.area.h as f32);
        let (src, dst) = self.fit.layout(self.pic.size.0 as f32, self.pic.size.1 as f32, w, h);
        if let Some(tex) = self.pic.textures.first() {
            ctx.gpu.quad(tex, src, dst, 1.0, Blend::Opaque);
        }
        self.drawn = true;
        Ok(true)
    }

    fn settings_changed(&mut self, old: &Settings, new: &Settings) {
        if old.fit != new.fit {
            self.fit = Fit::from_u32(new.fit);
            self.drawn = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_to_premultiplied_rgba() {
        let dir = std::env::temp_dir().join(format!("windmill-picture-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.png");
        image::RgbaImage::from_raw(2, 1, vec![200, 100, 0, 255, 200, 100, 0, 128]).unwrap().save(&path).unwrap();
        let p = decode(&path, 4096).unwrap();
        assert_eq!((p.width, p.height, p.delays.as_slice()), (2, 1, &[0][..]));
        assert_eq!(p.frames[0], [200, 100, 0, 255, 100, 50, 0, 128]);
        let small = decode(&path, 1).unwrap();
        assert_eq!((small.width, small.height), (1, 1));
        assert!(decode(&dir.join("missing.png"), 4096).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
