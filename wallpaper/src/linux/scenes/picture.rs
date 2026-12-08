//! Pictures and GIFs (owned by the pictures package of issue #9): decoded once on a thread of
//! their own, every frame uploaded once as a texture; animating a GIF only switches textures and
//! between frames nothing runs. The rules for GIFs are in [`crate::animation`], as on Windows
//! (`picture.rs`, `scenes/picture.rs`).

use std::cell::{OnceCell, RefCell};
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use super::heif;
use crate::animation::{self, Canvas, Patch, Playback};
use crate::fit::Fit;
use crate::i18n::tr;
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
    pub delays: Vec<u32>,
}

fn failed(e: impl std::fmt::Display) -> String {
    format!("{}: {e}", tr("Bild nicht lesbar", "Cannot read the picture"))
}

fn extension(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

/// What can be said about the file at once, without reading it.
fn supported(path: &Path) -> Result<(), String> {
    match extension(path).as_str() {
        "jxr" => Err(tr("JPEG XR (.jxr) kann Linux nicht anzeigen. Bitte als PNG oder JPEG speichern.", "Linux cannot show JPEG XR (.jxr). Please save the picture as PNG or JPEG.").to_string()),
        "heic" => heif::available(),
        _ => Ok(()),
    }
}

/// Decode the picture at `path`, scaled down to `max` pixels a side if it is larger.
pub fn decode(path: &Path, max: u32) -> Result<Picture, String> {
    supported(path)?;
    if extension(path) == "heic" {
        let (w, h, pixels) = heif::decode(path)?;
        return Ok(shrink(Picture { width: w, height: h, frames: vec![pixels], delays: vec![0] }, max));
    }
    let reader = image::ImageReader::open(path).and_then(|r| r.with_guessed_format()).map_err(failed)?;
    if reader.format() == Some(image::ImageFormat::Gif) {
        return Ok(shrink(gif_frames(reader.into_inner())?, max));
    }
    let picture = reader.decode().map_err(failed)?;
    let alpha = picture.color().has_alpha();
    let mut rgba = picture.into_rgba8();
    let (width, height) = rgba.dimensions();
    if alpha {
        // Shown over black, as Windows does with its premultiplied pixels.
        premultiply(&mut rgba);
    }
    Ok(shrink(Picture { width, height, frames: vec![rgba.into_raw()], delays: vec![0] }, max))
}

/// Every frame of a GIF, composed on its logical screen.
fn gif_frames(file: impl BufRead) -> Result<Picture, String> {
    let mut options = gif::DecodeOptions::new();
    options.set_color_output(gif::ColorOutput::RGBA);
    let mut decoder = options.read_info(file).map_err(failed)?;
    let (mut width, mut height) = (u32::from(decoder.width()).max(1), u32::from(decoder.height()).max(1));
    let mut canvas = Canvas::new(1, 1);
    // A GIF with one frame is that frame, whatever the screen says: kept until a second comes.
    let mut first = None;
    let (mut frames, mut delays) = (Vec::new(), Vec::new());
    while let Some(frame) = decoder.read_next_frame().map_err(failed)? {
        let count = frames.len() + 1 + usize::from(first.is_some());
        if count > 1 && !animation::fits(width, height, count) {
            return Err(format!("{} ({width}\u{d7}{height})", tr("GIF zu gro\u{df}", "GIF too large")));
        }
        let mut pixels = frame.buffer.to_vec();
        // GIF pixels are opaque or fully transparent; the latter become black.
        premultiply(&mut pixels);
        let patch = Patch {
            left: frame.left.into(),
            top: frame.top.into(),
            width: frame.width.into(),
            height: frame.height.into(),
            disposal: frame.dispose as u8,
            pixels: &pixels,
        };
        delays.push(animation::delay_ms(frame.delay.into()));
        if count == 1 {
            first = Some((patch.width, patch.height, patch.left, patch.top, patch.disposal, pixels));
            continue;
        }
        if let Some((w, h, left, top, disposal, pixels)) = first.take() {
            if !animation::fits(width, height, 2) {
                return Err(format!("{} ({width}\u{d7}{height})", tr("GIF zu gro\u{df}", "GIF too large")));
            }
            canvas = Canvas::new(width, height);
            frames.push(canvas.compose(&Patch { left, top, width: w, height: h, disposal, pixels: &pixels }));
        }
        frames.push(canvas.compose(&patch));
    }
    if let Some((w, h, .., pixels)) = first {
        (width, height) = (w, h);
        frames.push(pixels);
        delays = vec![0];
    }
    if frames.is_empty() || width == 0 || height == 0 {
        return Err(failed(tr("keine Bilder", "no frames")));
    }
    Ok(Picture { width, height, frames, delays })
}

/// Scale every frame down to `max` pixels a side (the largest texture of the graphics chip).
fn shrink(mut p: Picture, max: u32) -> Picture {
    if p.width <= max && p.height <= max {
        return p;
    }
    let k = f64::from(max) / f64::from(p.width.max(p.height));
    let size = |v: u32| ((f64::from(v) * k).round() as u32).clamp(1, max);
    let (w, h) = (size(p.width), size(p.height));
    for frame in &mut p.frames {
        if let Some(image) = image::RgbaImage::from_raw(p.width, p.height, std::mem::take(frame)) {
            *frame = image::imageops::resize(&image, w, h, image::imageops::FilterType::Triangle).into_raw();
        }
    }
    (p.width, p.height) = (w, h);
    p
}

pub(super) fn premultiply(rgba: &mut [u8]) {
    for p in rgba.chunks_exact_mut(4) {
        let a = p[3] as u32;
        for c in &mut p[..3] {
            *c = ((*c as u32 * a + 127) / 255) as u8;
        }
    }
}

/// The picture on the GPU.
struct Frames {
    textures: Vec<Texture>,
    delays: Vec<u32>,
    size: (u32, u32),
}

/// A file being decoded or on the GPU; monitors showing the same file share it.
struct Source {
    /// Filled by the decoder thread, emptied by the upload.
    decoded: Arc<Mutex<Option<Result<Picture, String>>>>,
    frames: OnceCell<Result<Frames, String>>,
}

impl Source {
    fn ready(&self) -> bool {
        self.frames.get().is_some() || self.decoded.lock().map_or(true, |d| d.is_some())
    }

    /// The textures, uploaded on the first call after the decoder has finished.
    fn frames(&self, gpu: &Rc<Gpu>) -> Option<&Result<Frames, String>> {
        if self.frames.get().is_none() {
            let decoded = self.decoded.lock().map_or_else(|e| Some(Err(failed(e))), |mut d| d.take())?;
            let uploaded = decoded.and_then(|p| {
                let textures = p.frames.iter().map(|f| gpu.texture(p.width, p.height, Format::Rgba, Some(f))).collect::<Result<_, _>>()?;
                Ok(Frames { textures, delays: p.delays, size: (p.width, p.height) })
            });
            let _ = self.frames.set(uploaded);
        }
        self.frames.get()
    }
}

/// What is shared: the file, its time of writing (an edited file is read again) and the device.
type Key = (PathBuf, Option<std::time::SystemTime>, usize);

thread_local! {
    static SHARED: RefCell<Vec<(Key, Weak<Source>)>> = const { RefCell::new(Vec::new()) };
}

fn shared(env: &Env, gpu: &Rc<Gpu>, path: &Path) -> Result<Rc<Source>, String> {
    let key = (path.to_path_buf(), crate::settings::stamp(path), Rc::as_ptr(gpu) as usize);
    let known = SHARED.with(|c| {
        let mut c = c.borrow_mut();
        c.retain(|(_, w)| w.strong_count() > 0);
        c.iter().find(|(k, _)| *k == key).and_then(|(_, w)| w.upgrade())
    });
    if let Some(source) = known {
        return Ok(source);
    }
    let source = Rc::new(Source { decoded: Arc::default(), frames: OnceCell::new() });
    let (slot, waker, file, max) = (source.decoded.clone(), env.waker.clone(), path.to_path_buf(), gpu.max_texture());
    std::thread::Builder::new()
        .name("picture".into())
        .spawn(move || {
            // A decoder that panics on a broken file must not leave the scene waiting for ever.
            let result = std::panic::catch_unwind(|| decode(&file, max)).unwrap_or_else(|_| Err(failed("decoder")));
            if let Ok(mut slot) = slot.lock() {
                *slot = Some(result);
            }
            waker.wake();
        })
        .map_err(failed)?;
    SHARED.with(|c| c.borrow_mut().push((key, Rc::downgrade(&source))));
    Ok(source)
}

pub struct PictureScene {
    path: PathBuf,
    title: String,
    source: Rc<Source>,
    /// Set when the first frame is drawn.
    play: Option<Playback>,
    playing: bool,
    fit: Fit,
    drawn: bool,
}

pub fn create(path: &Path, title: &str, env: &Env) -> Result<Box<dyn Scene>, String> {
    let gpu = env.gpu.ok_or_else(|| tr("Bilder brauchen eine Grafikkarte", "Pictures need a graphics chip").to_string())?;
    supported(path)?;
    Ok(Box::new(PictureScene {
        path: path.to_path_buf(),
        title: title.to_string(),
        source: shared(env, gpu, path)?,
        play: None,
        playing: false,
        fit: Fit::from_u32(env.settings.fit),
        drawn: false,
    }))
}

impl PictureScene {
    fn frames(&self) -> Option<&Frames> {
        self.source.frames.get().and_then(|f| f.as_ref().ok())
    }
}

impl Scene for PictureScene {
    fn title(&self) -> String {
        self.title.clone()
    }

    fn loading(&self) -> bool {
        !self.source.ready()
    }

    fn pace(&self) -> Pace {
        if !self.source.ready() {
            return Pace::Idle;
        }
        if !self.drawn {
            return Pace::At(Instant::now());
        }
        match self.play {
            Some(play) if self.playing && self.frames().is_some_and(|f| f.delays.len() > 1) => Pace::At(play.due),
            _ => Pace::Idle,
        }
    }

    fn render(&mut self, ctx: &mut Ctx) -> Result<bool, String> {
        let pic = match self.source.frames(ctx.gpu) {
            // Still decoding: black, if something must be drawn.
            None => {
                if ctx.force {
                    ctx.gpu.clear([0.0, 0.0, 0.0]);
                }
                return Ok(ctx.force);
            }
            Some(Err(e)) => return Err(e.clone()),
            Some(Ok(pic)) => pic,
        };
        let mut changed = ctx.force || !self.drawn;
        let play = self.play.get_or_insert_with(|| Playback::new(ctx.now));
        if self.playing && pic.delays.len() > 1 {
            // `drawn` is false after a settings change too: the frame on screen stays then.
            changed |= play.tick(&pic.delays, self.drawn, ctx.now);
        }
        if !changed {
            return Ok(false);
        }
        ctx.gpu.clear([0.0, 0.0, 0.0]);
        let (w, h) = (ctx.area.w as f32, ctx.area.h as f32);
        let (src, dst) = self.fit.layout(pic.size.0 as f32, pic.size.1 as f32, w, h);
        if let Some(tex) = pic.textures.get(play.frame) {
            ctx.gpu.quad(tex, src, dst, 1.0, Blend::Opaque);
        }
        self.drawn = true;
        Ok(true)
    }

    fn set_playing(&mut self, on: bool) {
        if on && !self.playing {
            if let Some(play) = &mut self.play {
                play.resume(Instant::now());
            }
        }
        self.playing = on;
    }

    fn settings_changed(&mut self, old: &Settings, new: &Settings) {
        if old.fit != new.fit {
            self.fit = Fit::from_u32(new.fit);
            self.drawn = false;
        }
    }

    fn still_image(&self) -> Option<&Path> {
        self.frames().filter(|f| self.drawn && f.delays.len() == 1).map(|_| self.path.as_path())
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

    #[test]
    fn gifs_are_composed_and_timed() {
        let mut file = Vec::new();
        {
            let mut e = gif::Encoder::new(&mut file, 2, 1, &[255, 0, 0, 0, 255, 0]).unwrap();
            let frame = |left, pixels: &'static [u8], delay| gif::Frame { left, width: pixels.len() as u16, height: 1, delay, transparent: Some(2), buffer: pixels.into(), ..gif::Frame::default() };
            e.write_frame(&frame(0, &[0, 2], 1)).unwrap();
            e.write_frame(&frame(1, &[1], 5)).unwrap();
        }
        let p = gif_frames(&file[..]).unwrap();
        assert_eq!((p.width, p.height, p.delays.as_slice()), (2, 1, &[100, 50][..]));
        assert_eq!(p.frames, [vec![255, 0, 0, 255, 0, 0, 0, 0], vec![255, 0, 0, 255, 0, 255, 0, 255]]);
    }

    #[test]
    fn jxr_is_explained() {
        assert!(decode(Path::new("a.JXR"), 64).err().unwrap().contains("JPEG XR"));
    }
}
