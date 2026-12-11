//! Preview pictures of the library, the counterpart of the Windows `thumbs.rs`: made on a
//! helper thread and kept in `~/.config/windmill/vorschau`. The windmill and the other
//! simulations are really rendered, pictures are scaled down, videos use their wallpaper's preview picture or GStreamer's
//! thumbnailer; what cannot be drawn gets the placeholder of the Windows program.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::scenes::{picture, simulation};
use super::settings_window::preview;
use super::wake::Waker;
use crate::fit::Fit;
use crate::library::{self, Entry, Kind};
use crate::settings::Settings;

pub const W: u32 = 160;
pub const H: u32 = 90;

const THUMBNAILER: &str = "/usr/bin/gst-video-thumbnailer";

/// Pictures by entry index (BGRA, top-down, `W` x `H`), filled by the helper thread.
pub type Shared = Arc<Mutex<Vec<Option<Vec<u8>>>>>;

pub fn cache_dir() -> PathBuf {
    crate::settings::dir().join("vorschau")
}

/// Named after the value and (for files) the modification time: a changed file gets a new one.
fn cache_name(e: &Entry) -> String {
    let stamp = e.path().and_then(|p| std::fs::metadata(p).ok()).and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    // Linux names differ in case, so the value is taken as it is.
    for b in e.value.bytes().chain(stamp.to_le_bytes()) {
        h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}.bgra")
}

/// Start making the pictures of `entries` (index `first` on); `waker` is woken for each. The
/// thread ends when the window drops `out`.
pub fn spawn(entries: Vec<Entry>, first: usize, out: Shared, settings: Settings, waker: Waker) {
    let _ = std::thread::Builder::new().name("vorschau".into()).spawn(move || {
        let dir = cache_dir();
        let _ = std::fs::create_dir_all(&dir);
        // Cached ones first (instant), then the ones that must be made.
        let mut todo = Vec::new();
        for (i, e) in entries.iter().enumerate().skip(first) {
            match std::fs::read(dir.join(cache_name(e))) {
                Ok(b) if b.len() == (W * H * 4) as usize => deliver(&out, &waker, i, b),
                _ => todo.push(i),
            }
        }
        for i in todo {
            if Arc::strong_count(&out) == 1 {
                break;
            }
            let e = &entries[i];
            let picture = match make(e, &settings, &dir) {
                Some(p) => {
                    let _ = std::fs::write(dir.join(cache_name(e)), &p);
                    p
                }
                // Not kept: what is missing today may be installed tomorrow.
                None => placeholder(e),
            };
            deliver(&out, &waker, i, picture);
        }
    });
}

fn deliver(out: &Shared, waker: &Waker, i: usize, picture: Vec<u8>) {
    if let Ok(mut v) = out.lock() {
        if v.len() <= i {
            v.resize(i + 1, None);
        }
        v[i] = Some(picture);
    }
    waker.wake();
}

fn make(e: &Entry, settings: &Settings, dir: &Path) -> Option<Vec<u8>> {
    match e.kind {
        // Nothing to draw: the placeholder is its picture.
        Kind::Simulation if library::is_none(&e.value) => None,
        Kind::Simulation if e.value.eq_ignore_ascii_case(library::WINDMILL) => Some(windmill(settings)),
        Kind::Simulation => simulated(&e.value, settings),
        Kind::Shader => None,
        Kind::Image | Kind::Gif => picture_file(e.preview.as_deref().unwrap_or(Path::new(&e.value))),
        Kind::Video => e.preview.as_deref().and_then(picture_file).or_else(|| video(Path::new(&e.value), dir)),
        Kind::Folder => {
            let first = library::folder_items(Path::new(&e.value[library::FOLDER_PREFIX.len()..])).into_iter().next()?;
            match library::kind_of(Path::new(&first)) {
                Some(Kind::Video) => video(Path::new(&first), dir),
                _ => picture_file(Path::new(&first)),
            }
        }
    }
}

/// The windmill after ten minutes, drawn at twice the size and scaled down.
fn windmill(settings: &Settings) -> Vec<u8> {
    let mut scene = preview::windmill(W * 2, H * 2, settings);
    scene.fast_forward(600.0);
    let mut rgba = preview::windmill_frame(&mut scene, 600.0);
    rgba.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
    preview::scaled(&rgba, W * 2, H * 2, W, H, Fit::Fill)
}

/// Another simulation after a few seconds, drawn at twice the size and scaled down.
fn simulated(value: &str, settings: &Settings) -> Option<Vec<u8>> {
    let mut running = simulation::Preview::new(library::builtin(value)?, W * 2, H * 2, settings)?;
    let mut rgba = running.warm_up(150);
    rgba.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
    Some(preview::scaled(&rgba, W * 2, H * 2, W, H, Fit::Fill))
}

/// An image file, cropped to fill.
fn picture_file(path: &Path) -> Option<Vec<u8>> {
    let p = picture::decode(path, 640).ok()?;
    Some(preview::scaled(p.frames.first()?, p.width, p.height, W, H, Fit::Fill))
}

/// A frame of a video, from GStreamer's thumbnailer.
fn video(path: &Path, dir: &Path) -> Option<Vec<u8>> {
    let png = dir.join(format!("{}.png", std::process::id()));
    let mut child = Command::new(THUMBNAILER)
        .arg("--input-path")
        .arg(path)
        .arg("--output")
        .arg(&png)
        .args(["--size", "320"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let since = Instant::now();
    let ok = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) if since.elapsed() < Duration::from_secs(20) => std::thread::sleep(Duration::from_millis(30)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
        }
    };
    let result = ok.then(|| picture_file(&png)).flatten();
    let _ = std::fs::remove_file(&png);
    result
}

/// A calm gradient with the kind's colour when nothing better is possible.
fn placeholder(e: &Entry) -> Vec<u8> {
    let c: [f32; 3] = match e.kind {
        // A neutral grey, as an empty desktop.
        Kind::Simulation if library::is_none(&e.value) => [0.45, 0.47, 0.5],
        Kind::Shader => [0.55, 0.25, 0.75],
        Kind::Video => [0.2, 0.35, 0.6],
        Kind::Folder => [0.6, 0.45, 0.2],
        _ => [0.25, 0.5, 0.45],
    };
    (0..H)
        .flat_map(|y| (0..W).map(move |x| 0.15 + 0.5 * (x + y) as f32 / (W + H) as f32))
        .flat_map(|t| [(c[2] * t * 255.0) as u8, (c[1] * t * 255.0) as u8, (c[0] * t * 255.0) as u8, 255])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_windmill_and_pictures_get_their_own_preview() {
        let e = library::find(&[], library::WINDMILL).unwrap();
        let w = make(&e, &Settings::default(), &std::env::temp_dir()).unwrap();
        assert_eq!(w.len(), (W * H * 4) as usize);
        assert_ne!(w, placeholder(&e));
        // The Game of Life is blue: red and blue are not exchanged on the way.
        let life = library::find(&[], "leben").unwrap();
        let l = make(&life, &Settings::default(), &std::env::temp_dir()).unwrap();
        assert_eq!(l.len(), w.len());
        let sum = |c: usize| l.chunks_exact(4).map(|p| u64::from(p[c])).sum::<u64>();
        assert!(sum(0) > sum(2), "BGRA: blue {} red {}", sum(0), sum(2));
        assert!(make(&library::find(&[], "plasma").unwrap(), &Settings::default(), &std::env::temp_dir()).is_none());
        assert!(picture_file(Path::new("/no/such.png")).is_none());
        assert_ne!(cache_name(&e), cache_name(&library::find(&[], "leben").unwrap()));
    }
}
