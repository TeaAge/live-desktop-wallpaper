//! Preview pictures for the settings window, made on a helper thread and kept in
//! `%APPDATA%\Windmill\vorschau`: simulations and shaders are really rendered for a moment
//! (on their own D3D11 device), images are scaled down, videos use their wallpaper's preview
//! picture or Windows' thumbnail.

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::com::{guid, Com};
use crate::gpu::{Gpu, FMT_BGRA8};
use crate::library::{Entry, Kind};
use crate::scene::{self, Area, Ctx};
use crate::settings::Settings;
use crate::vcall;
use crate::win32::*;

pub const W: u32 = 256;
pub const H: u32 = 144;
/// How long a scene runs before its preview is taken: `FRAMES` frames of `FRAME` each.
const FRAMES: u32 = 45;
const FRAME: Duration = Duration::from_millis(33);

/// Posted to the window with the entry index in `wparam` when its picture is ready.
pub const WM_THUMB: u32 = WM_APP + 5;

const IID_SHELL_ITEM_IMAGE_FACTORY: GUID = guid(0xbcc18b79, 0xba16, 0x442f, [0x80, 0xc4, 0x8a, 0x59, 0xc3, 0x0c, 0x46, 0x3b]);

/// Pictures by entry index (BGRA, top-down, `W`×`H`), filled by the helper thread.
pub type Shared = Arc<Mutex<Vec<Option<Vec<u8>>>>>;

pub fn cache_dir() -> PathBuf {
    crate::settings::dir().join("vorschau")
}

fn cache_file(e: &Entry) -> PathBuf {
    // Name from the value and (for files) the modification time: a changed file gets a new one.
    let stamp = e.path().and_then(|p| std::fs::metadata(p).ok()).and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in e.value.to_lowercase().bytes().chain(stamp.to_le_bytes()) {
        h = (h ^ b as u64).wrapping_mul(0x0100_0000_01b3);
    }
    cache_dir().join(format!("{h:016x}.bgra"))
}

/// Start making the pictures of `entries` (index `first` on) for `hwnd`.
pub fn spawn(entries: Vec<Entry>, first: usize, hwnd: HWND, out: Shared, settings: Settings) {
    let _ = std::thread::Builder::new().name("vorschau".into()).spawn(move || unsafe {
        CoInitializeEx(std::ptr::null_mut(), 0x2); // apartment threaded, for the shell
        let _ = std::fs::create_dir_all(cache_dir());
        let mut gpu: Option<Rc<Gpu>> = None;
        // Cached ones first (instant), then the ones that must be made.
        let mut todo = Vec::new();
        for (i, e) in entries.iter().enumerate().skip(first) {
            match std::fs::read(cache_file(e)) {
                Ok(b) if b.len() == (W * H * 4) as usize => deliver(&out, hwnd, i, b),
                _ => todo.push(i),
            }
        }
        for i in todo {
            if IsWindow(hwnd) == 0 {
                break;
            }
            let e = &entries[i];
            let pic = make(e, &mut gpu, &settings).unwrap_or_else(|| placeholder(e));
            let _ = std::fs::write(cache_file(e), &pic);
            deliver(&out, hwnd, i, pic);
        }
        CoUninitialize();
    });
}

fn deliver(out: &Shared, hwnd: HWND, i: usize, pic: Vec<u8>) {
    if let Ok(mut v) = out.lock() {
        if v.len() <= i {
            v.resize(i + 1, None);
        }
        v[i] = Some(pic);
    }
    unsafe { PostMessageW(hwnd, WM_THUMB, i, 0) };
}

unsafe fn make(e: &Entry, gpu: &mut Option<Rc<Gpu>>, settings: &Settings) -> Option<Vec<u8>> {
    match e.kind {
        // Nothing to draw: the placeholder is its picture.
        Kind::Simulation if crate::library::is_none(&e.value) => None,
        Kind::Simulation => render(&e.value, gpu, settings),
        Kind::Shader => {
            let ext = Path::new(&e.value).extension().map(|x| x.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            if ext == "hlsl" || ext == "fx" {
                render(&e.value, gpu, settings)
            } else {
                None // GLSL draws into a window of its own
            }
        }
        Kind::Image | Kind::Gif => picture_file(e.preview.as_deref().unwrap_or(Path::new(&e.value))),
        Kind::Video => e.preview.as_deref().and_then(|p| picture_file(p)).or_else(|| shell_thumbnail(Path::new(&e.value))),
        Kind::Folder => {
            let items = crate::library::folder_items(Path::new(&e.value[crate::library::FOLDER_PREFIX.len()..]));
            let first = items.first()?;
            match crate::library::kind_of(Path::new(first)) {
                Some(Kind::Video) => shell_thumbnail(Path::new(first)),
                _ => picture_file(Path::new(first)),
            }
        }
    }
}

/// Render a scene off-screen for a moment and scale the last frame down.
unsafe fn render(value: &str, gpu: &mut Option<Rc<Gpu>>, settings: &Settings) -> Option<Vec<u8>> {
    if gpu.is_none() {
        *gpu = Gpu::new().ok().map(Rc::new);
    }
    let gpu = gpu.as_ref()?;
    let (w, h) = (W * 2, H * 2);
    let target = gpu.texture(w, h, FMT_BGRA8, None, true).ok()?;
    let mut s = Settings { sound: false, ..settings.clone() };
    s.fps = 30;
    let mut sc = scene::create(value, gpu, Area { w, h, scale: 0.8, hwnd: 0 }, &s, None).ok()?;
    if let Some(wm) = sc.as_windmill() {
        wm.fast_forward(600.0);
    }
    // A second and a half of the scene, but on a made-up clock: every scene takes its time from
    // `ctx.now`, so the frames follow each other as fast as the graphics card draws them instead
    // of in real time (15 built-ins took over 20 seconds before).
    let start = Instant::now();
    let t = target.target();
    for frame in 1..=FRAMES {
        let now = start + FRAME * frame;
        let mut ctx = Ctx { gpu, target: t, now, scale: 0.8, mouse: None, audio: None, sound: None, force: true };
        sc.render(&mut ctx).ok()?;
        gpu.flush();
    }
    let bottom_up = gpu.read_bgra(&t).ok()?;
    // Bottom-up to top-down, then 2:1 down.
    let mut out = vec![0u8; (W * H * 4) as usize];
    for y in 0..H as usize {
        for x in 0..W as usize {
            for c in 0..3 {
                let mut sum = 0u32;
                for (dy, dx) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                    let sy = h as usize - 1 - (2 * y + dy);
                    sum += bottom_up[(sy * w as usize + 2 * x + dx) * 4 + c] as u32;
                }
                out[(y * W as usize + x) * 4 + c] = (sum / 4) as u8;
            }
            out[(y * W as usize + x) * 4 + 3] = 255;
        }
    }
    Some(out)
}

/// An image file, cropped to fill.
unsafe fn picture_file(path: &Path) -> Option<Vec<u8>> {
    let pic = crate::picture::load(path).ok()?;
    let frame = pic.frames.first()?;
    Some(scale_fill(frame, pic.width, pic.height))
}

/// Box-filtered scale of top-down BGRA to `W`×`H`, cropping to fill.
fn scale_fill(src: &[u8], sw: u32, sh: u32) -> Vec<u8> {
    let (src_rect, _) = crate::video::Fit::Fill.layout(sw as f32, sh as f32, W as f32, H as f32);
    let (x0, y0) = (src_rect[0] * sw as f32, src_rect[1] * sh as f32);
    let (cw, ch) = ((src_rect[2] - src_rect[0]) * sw as f32, (src_rect[3] - src_rect[1]) * sh as f32);
    let mut out = vec![0u8; (W * H * 4) as usize];
    for y in 0..H {
        let ya = (y0 + ch * y as f32 / H as f32) as u32;
        let yb = ((y0 + ch * (y + 1) as f32 / H as f32) as u32).max(ya + 1).min(sh);
        for x in 0..W {
            let xa = (x0 + cw * x as f32 / W as f32) as u32;
            let xb = ((x0 + cw * (x + 1) as f32 / W as f32) as u32).max(xa + 1).min(sw);
            let mut acc = [0u32; 4];
            let mut n = 0u32;
            // At most 8×8 samples per output pixel: enough for a preview, fast for 4K.
            let sy_step = ((yb - ya) / 8).max(1);
            let sx_step = ((xb - xa) / 8).max(1);
            let mut sy = ya;
            while sy < yb {
                let mut sx = xa;
                while sx < xb {
                    let i = ((sy * sw + sx) * 4) as usize;
                    for c in 0..4 {
                        acc[c] += src[i + c] as u32;
                    }
                    n += 1;
                    sx += sx_step;
                }
                sy += sy_step;
            }
            let o = ((y * W + x) * 4) as usize;
            for c in 0..3 {
                out[o + c] = (acc[c] / n.max(1)) as u8;
            }
            out[o + 3] = 255;
        }
    }
    out
}

/// Windows' own thumbnail of a file (videos), through `IShellItemImageFactory`.
unsafe fn shell_thumbnail(path: &Path) -> Option<Vec<u8>> {
    let mut factory = Com::null();
    if SHCreateItemFromParsingName(wide(&path.display().to_string()).as_ptr(), std::ptr::null_mut(), &IID_SHELL_ITEM_IMAGE_FACTORY, &mut factory.0) < 0 {
        return None;
    }
    #[repr(C)]
    struct Size {
        cx: i32,
        cy: i32,
    }
    let mut hbm: HBITMAP = 0;
    // SIZE by value; SIIGBF_THUMBNAILONLY (no file type icon).
    if vcall!(factory, 3, fn(Size, u32, *mut HBITMAP) -> i32, Size { cx: W as i32 * 2, cy: H as i32 * 2 }, 0x8, &mut hbm) < 0 || hbm == 0 {
        return None;
    }
    let mut info = BITMAPINFOHEADER { biSize: 40, biWidth: 0, biHeight: 0, biPlanes: 1, biBitCount: 0, biCompression: 0, biSizeImage: 0, biXPelsPerMeter: 0, biYPelsPerMeter: 0, biClrUsed: 0, biClrImportant: 0 };
    let dc = GetDC(0);
    GetDIBits(dc, hbm, 0, 0, std::ptr::null_mut(), &mut info, DIB_RGB_COLORS);
    let (w, h) = (info.biWidth.max(1) as u32, info.biHeight.unsigned_abs().max(1));
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    let mut want = BITMAPINFOHEADER { biSize: 40, biWidth: w as i32, biHeight: -(h as i32), biPlanes: 1, biBitCount: 32, biCompression: 0, biSizeImage: 0, biXPelsPerMeter: 0, biYPelsPerMeter: 0, biClrUsed: 0, biClrImportant: 0 };
    let lines = GetDIBits(dc, hbm, 0, h, pixels.as_mut_ptr() as *mut c_void, &mut want, DIB_RGB_COLORS);
    ReleaseDC(0, dc);
    DeleteObject(hbm);
    (lines > 0).then(|| scale_fill(&pixels, w, h))
}

/// The picture of "no wallpaper": a neutral grey, as an empty desktop.
const NONE_COLOR: [f32; 3] = [0.45, 0.47, 0.5];

/// A calm gradient with the kind's color when nothing better is possible.
fn placeholder(e: &Entry) -> Vec<u8> {
    let c: [f32; 3] = match e.kind {
        Kind::Simulation if crate::library::is_none(&e.value) => NONE_COLOR,
        Kind::Shader => [0.55, 0.25, 0.75],
        Kind::Video => [0.2, 0.35, 0.6],
        Kind::Folder => [0.6, 0.45, 0.2],
        _ => [0.25, 0.5, 0.45],
    };
    let mut out = vec![0u8; (W * H * 4) as usize];
    for y in 0..H {
        for x in 0..W {
            let t = 0.15 + 0.5 * (x + y) as f32 / (W + H) as f32;
            let o = ((y * W + x) * 4) as usize;
            out[o] = (c[2] * t * 255.0) as u8;
            out[o + 1] = (c[1] * t * 255.0) as u8;
            out[o + 2] = (c[0] * t * 255.0) as u8;
            out[o + 3] = 255;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires a Direct3D device"]
    fn modelmakers_window_thumbnail() {
        // Exercise the real simulated clock and downsampling path, without
        // starting a launcher or writing to the user's thumbnail cache.
        let mut pixels = unsafe {
            assert!(CoInitializeEx(std::ptr::null_mut(), COINIT_APARTMENTTHREADED) >= 0);
            let image = render("modellfenster", &mut None, &Settings::default());
            CoUninitialize();
            image.unwrap()
        };
        assert_eq!(pixels.len(), (W * H * 4) as usize);
        assert!(pixels.chunks_exact(4).any(|p| p[2] > 220 && p[1] > 150));
        if let Some(dir) = std::env::var_os("MODEL_FRAMES") {
            for p in pixels.chunks_exact_mut(4) {
                p.swap(0, 2);
            }
            std::fs::write(PathBuf::from(dir).join(format!("gallery-{W}x{H}.rgba")), pixels).unwrap();
        }
    }

    #[test]
    fn scaling_crops_to_fill() {
        // A 4:1 picture, left half white, right half black: the middle crop is half and half.
        let (w, h) = (400u32, 100u32);
        let mut src = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w / 2 {
                let i = ((y * w + x) * 4) as usize;
                src[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
        let out = scale_fill(&src, w, h);
        assert_eq!(out.len(), (W * H * 4) as usize);
        assert!(out[0] > 200);
        assert!(out[((W - 1) * 4) as usize] < 50);
    }
}
