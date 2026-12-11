//! The pictures behind "Live preview …" (the Windows `launcher_preview.rs`), and the drawing the
//! small previews share: the windmill and the other simulations really run, pictures are shown
//! (GIFs move), and the rest (shaders, videos) has no preview on Linux yet.

use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::fit::Fit;
use crate::i18n::tr;
use crate::library::{self, Kind};
use crate::linux::scene::Area;
use crate::linux::scenes::picture::{self, Picture};
use crate::linux::scenes::simulation;
use crate::linux::scenes::windmill::WindmillScene;
use crate::settings::Settings;

/// Premultiplied RGBA `src` as opaque BGRA of `w` x `h` (black where nothing is), box filtered.
pub fn scaled(src: &[u8], sw: u32, sh: u32, w: u32, h: u32, fit: Fit) -> Vec<u8> {
    let mut out = [0u8, 0, 0, 255].repeat((w * h) as usize);
    if sw == 0 || sh == 0 || src.len() < (sw * sh * 4) as usize {
        return out;
    }
    let (part, at) = fit.layout(sw as f32, sh as f32, w as f32, h as f32);
    let (x0, y0) = (part[0] * sw as f32, part[1] * sh as f32);
    let (cw, ch) = ((part[2] - part[0]) * sw as f32, (part[3] - part[1]) * sh as f32);
    let (dx, dy) = (at[0].round() as u32, at[1].round() as u32);
    let (dw, dh) = (((at[2] - at[0]).round() as u32).clamp(1, w), ((at[3] - at[1]).round() as u32).clamp(1, h));
    for y in 0..dh.min(h.saturating_sub(dy)) {
        let ya = ((y0 + ch * y as f32 / dh as f32) as u32).min(sh - 1);
        let yb = ((y0 + ch * (y + 1) as f32 / dh as f32) as u32).max(ya + 1).min(sh);
        for x in 0..dw.min(w.saturating_sub(dx)) {
            let xa = ((x0 + cw * x as f32 / dw as f32) as u32).min(sw - 1);
            let xb = ((x0 + cw * (x + 1) as f32 / dw as f32) as u32).max(xa + 1).min(sw);
            let (mut sum, mut n) = ([0u32; 3], 0u32);
            // At most 8x8 samples per pixel: enough for a preview, fast for 4K.
            for sy in (ya..yb).step_by(((yb - ya) / 8).max(1) as usize) {
                for sx in (xa..xb).step_by(((xb - xa) / 8).max(1) as usize) {
                    let i = ((sy * sw + sx) * 4) as usize;
                    for (c, s) in sum.iter_mut().enumerate() {
                        *s += u32::from(src[i + c]);
                    }
                    n += 1;
                }
            }
            let o = (((dy + y) * w + dx + x) * 4) as usize;
            for (c, s) in sum.iter().enumerate() {
                out[o + 2 - c] = (s / n.max(1)) as u8;
            }
        }
    }
    out
}

/// The windmill drawn into `w` x `h` pixels, looking like a screen 1920 wide.
pub fn windmill(w: u32, h: u32, settings: &Settings) -> WindmillScene {
    let s = Settings { sound: false, fps: 30, progress_from_boot: false, ..settings.clone() };
    WindmillScene::new(Area { w, h, scale: w as f32 / 960.0 }, &s)
}

/// The scene as it is now, as opaque BGRA.
pub fn windmill_frame(scene: &mut WindmillScene, seconds: f64) -> Vec<u8> {
    scene.build(seconds);
    let (frame, over) = scene.rasterize();
    let mut out = vec![0u8; frame.px.len()];
    frame.over_into(over, &mut out);
    out.chunks_exact_mut(4).for_each(|p| p[3] = 255);
    out
}

enum Content {
    Windmill(Box<WindmillScene>, Instant),
    /// Another simulation and the seconds since its last frame.
    Simulation(Box<simulation::Preview>, f64),
    Picture(Picture, Fit, usize),
}

pub struct Preview {
    pub w: i32,
    pub h: i32,
    content: Content,
    last: Instant,
    /// The time until the next frame; None for a still picture.
    pub interval: Option<std::time::Duration>,
}

impl Preview {
    pub fn open(value: &str, settings: &Settings) -> Result<Preview, String> {
        let (w, h) = (640u32, 360u32);
        let unavailable = || tr("Dafür gibt es unter Linux noch keine Vorschau.", "There is no preview for this on Linux yet.").to_string();
        if library::is_none(value) {
            return Err(tr("Für „Kein Hintergrund“ gibt es nichts anzuzeigen.", "There is nothing to preview for \"No wallpaper\".").to_string());
        }
        let content = if value.eq_ignore_ascii_case(library::WINDMILL) {
            Content::Windmill(Box::new(windmill(w, h, settings)), Instant::now())
        } else if let Some(p) = library::builtin(value).and_then(|name| simulation::Preview::new(name, w, h, settings)) {
            Content::Simulation(Box::new(p), 0.0)
        } else {
            let path = match value.strip_prefix(library::FOLDER_PREFIX) {
                Some(dir) => library::folder_items(Path::new(dir)).first().map(PathBuf::from).ok_or_else(unavailable)?,
                None => PathBuf::from(value),
            };
            if !matches!(library::kind_of(&path), Some(Kind::Image | Kind::Gif)) {
                return Err(unavailable());
            }
            Content::Picture(picture::decode(&path, 1280)?, Fit::from_u32(settings.fit), 0)
        };
        let mut preview = Preview { w: w as i32, h: h as i32, content, last: Instant::now(), interval: None };
        preview.interval = preview.frame_time();
        Ok(preview)
    }

    fn frame_time(&self) -> Option<std::time::Duration> {
        let ms = |n: u64| Some(std::time::Duration::from_millis(n));
        match &self.content {
            Content::Windmill(..) | Content::Simulation(..) => ms(33),
            Content::Picture(p, _, at) if p.frames.len() > 1 => ms(u64::from(p.delays.get(*at).copied().unwrap_or(100)).max(20)),
            Content::Picture(..) => None,
        }
    }

    pub fn advance(&mut self) {
        let dt = self.last.elapsed().as_secs_f64().min(0.25);
        self.last = Instant::now();
        match &mut self.content {
            Content::Windmill(scene, _) => scene.advance(dt),
            Content::Simulation(_, since) => *since += dt,
            Content::Picture(p, _, at) => *at = (*at + 1) % p.frames.len(),
        }
        self.interval = self.frame_time();
    }

    pub fn frame(&mut self) -> Vec<u8> {
        let (w, h) = (self.w as u32, self.h as u32);
        match &mut self.content {
            Content::Windmill(scene, start) => windmill_frame(scene, start.elapsed().as_secs_f64()),
            Content::Simulation(p, since) => p.frame(std::mem::take(since)),
            Content::Picture(p, fit, at) => scaled(&p.frames[*at], p.width, p.height, w, h, *fit),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaling_crops_to_fill_or_leaves_bars() {
        // A 4:1 picture, left half red, right half black.
        let src: Vec<u8> = (0..400 * 100).flat_map(|i| if i % 400 < 200 { [255, 0, 0, 255] } else { [0, 0, 0, 255] }).collect();
        let fill = scaled(&src, 400, 100, 160, 90, Fit::Fill);
        assert_eq!((&fill[..4], &fill[159 * 4..160 * 4]), (&[0, 0, 255, 255][..], &[0, 0, 0, 255][..]));
        let fit = scaled(&src, 400, 100, 160, 90, Fit::Fit);
        assert_eq!(&fit[..4], &[0, 0, 0, 255]);
        assert_eq!(&fit[45 * 160 * 4..45 * 160 * 4 + 4], &[0, 0, 255, 255]);
    }

    #[test]
    fn simulations_have_a_moving_preview_and_shaders_none() {
        let mut p = Preview::open("parkour", &Settings::default()).unwrap();
        assert!(p.interval.is_some());
        let first = p.frame();
        assert_eq!(first.len(), 640 * 360 * 4);
        std::thread::sleep(std::time::Duration::from_millis(120));
        p.advance();
        assert!(p.frame() != first, "the preview stands still");
        assert!(Preview::open("plasma", &Settings::default()).is_err());
    }

    #[test]
    fn the_windmill_draws_something() {
        let mut p = Preview::open(library::WINDMILL, &Settings::default()).unwrap();
        p.advance();
        let f = p.frame();
        assert_eq!(f.len(), 640 * 360 * 4);
        assert!(f.chunks_exact(4).any(|px| px[0] > 40 || px[1] > 40 || px[2] > 40));
    }
}
