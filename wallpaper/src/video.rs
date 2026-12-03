//! Video wallpapers. H.264 and HEVC in MP4 play on our own decoder on the GPU ([`crate::dxva`]);
//! everything else through the Media Foundation Media Engine (in hardware, on the shared D3D11
//! device), which scales each frame straight into the target. Sound is optional.

use std::ffi::c_void;
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering};
use std::sync::OnceLock;

use crate::com::{check, dll_fn, guid, Com, IID_IUNKNOWN};
use crate::dxva::DxvaPlayer;
use crate::gpu::{Gpu, Target};
use crate::sound::{AudioTrack, SoundOut};
use crate::win32::*;

/// How the picture covers the screen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fit {
    /// Cover the whole screen, cropping what sticks out.
    Fill,
    /// Show the whole picture, black bars where the aspect ratios differ.
    Fit,
}

impl Fit {
    pub fn from_u32(v: u32) -> Self {
        if v == 1 { Fit::Fit } else { Fit::Fill }
    }

    /// The part of the picture to show (normalized, left/top/right/bottom) and where on the
    /// screen it goes (pixels), for a `pw`×`ph` picture on a `sw`×`sh` screen.
    pub fn layout(self, pw: f32, ph: f32, sw: f32, sh: f32) -> ([f32; 4], [f32; 4]) {
        if pw <= 0.0 || ph <= 0.0 || sw <= 0.0 || sh <= 0.0 {
            return ([0.0, 0.0, 1.0, 1.0], [0.0, 0.0, sw, sh]);
        }
        let (pa, sa) = (pw / ph, sw / sh);
        match self {
            Fit::Fill => {
                let src = if pa > sa {
                    let f = sa / pa;
                    [(1.0 - f) / 2.0, 0.0, (1.0 + f) / 2.0, 1.0]
                } else {
                    let f = pa / sa;
                    [0.0, (1.0 - f) / 2.0, 1.0, (1.0 + f) / 2.0]
                };
                (src, [0.0, 0.0, sw, sh])
            }
            Fit::Fit => {
                let dst = if pa > sa {
                    let h = sw / pa;
                    [0.0, (sh - h) / 2.0, sw, (sh + h) / 2.0]
                } else {
                    let w = sh * pa;
                    [(sw - w) / 2.0, 0.0, (sw + w) / 2.0, sh]
                };
                ([0.0, 0.0, 1.0, 1.0], dst)
            }
        }
    }
}

// ---- interface ids ----------------------------------------------------------------------------

const CLSID_MF_MEDIA_ENGINE_CLASS_FACTORY: GUID = guid(0xb44392da, 0x499b, 0x446b, [0xa4, 0xcb, 0x00, 0x5f, 0xea, 0xd0, 0xe6, 0xd5]);
const IID_IMF_MEDIA_ENGINE_CLASS_FACTORY: GUID = guid(0x4d645ace, 0x26aa, 0x4688, [0x9b, 0xe1, 0xdf, 0x35, 0x16, 0x99, 0x0b, 0x93]);
const IID_IMF_MEDIA_ENGINE_NOTIFY: GUID = guid(0xfee7c112, 0xe776, 0x42b5, [0x9b, 0xbf, 0x00, 0x48, 0x52, 0x4e, 0x2b, 0xd5]);
const MF_MEDIA_ENGINE_CALLBACK: GUID = guid(0xc60381b8, 0x83a4, 0x41f8, [0xa3, 0xd0, 0xde, 0x05, 0x07, 0x68, 0x49, 0xa9]);
const MF_MEDIA_ENGINE_DXGI_MANAGER: GUID = guid(0x065702da, 0x1094, 0x486d, [0x86, 0x17, 0xee, 0x7c, 0xc4, 0xee, 0x46, 0x48]);
const MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT: GUID = guid(0x5066893c, 0x8cf9, 0x42bc, [0x8b, 0x8a, 0x47, 0x22, 0x12, 0xe5, 0x27, 0x26]);

const DXGI_FORMAT_B8G8R8A8_UNORM: u32 = 87;
const MF_MEDIA_ENGINE_FORCEMUTE: u32 = 0x4;
const MF_MEDIA_ENGINE_EVENT_ERROR: u32 = 5;
const MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA: u32 = 10;

// ---- Media Foundation entry points (loaded at run time) ----------------------------------------

type MfStartup = unsafe extern "system" fn(u32, u32) -> i32;
type MfCreateAttributes = unsafe extern "system" fn(*mut *mut c_void, u32) -> i32;

struct Api {
    create_attributes: MfCreateAttributes,
}

fn api() -> Result<&'static Api, String> {
    static API: OnceLock<Result<Api, String>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let startup: MfStartup = dll_fn("mfplat.dll", b"MFStartup\0")?;
        check(startup(0x0002_0070, 0), "MFStartup")?;
        Ok(Api { create_attributes: dll_fn("mfplat.dll", b"MFCreateAttributes\0")? })
    })
    .as_ref()
    .map_err(|e| format!("Media Foundation nicht verfügbar: {e}"))
}

// ---- IMFMediaEngineNotify, implemented here ------------------------------------------------

/// Receives the engine's events on a Media Foundation worker thread; we only keep the last
/// error and whether the video size is known.
#[repr(C)]
struct Notify {
    vtbl: *const NotifyVtbl,
    refs: AtomicU32,
    error: AtomicI32,
    error_code: AtomicU32,
    metadata: AtomicU32,
}

#[repr(C)]
struct NotifyVtbl {
    query: unsafe extern "system" fn(*mut Notify, *const GUID, *mut *mut c_void) -> i32,
    add_ref: unsafe extern "system" fn(*mut Notify) -> u32,
    release: unsafe extern "system" fn(*mut Notify) -> u32,
    event: unsafe extern "system" fn(*mut Notify, u32, usize, u32) -> i32,
}

static NOTIFY_VTBL: NotifyVtbl = NotifyVtbl { query: notify_query, add_ref: notify_add_ref, release: notify_release, event: notify_event };

unsafe extern "system" fn notify_query(this: *mut Notify, iid: *const GUID, out: *mut *mut c_void) -> i32 {
    if *iid == IID_IUNKNOWN || *iid == IID_IMF_MEDIA_ENGINE_NOTIFY {
        notify_add_ref(this);
        *out = this as *mut c_void;
        0
    } else {
        *out = std::ptr::null_mut();
        0x8000_4002u32 as i32 // E_NOINTERFACE
    }
}

unsafe extern "system" fn notify_add_ref(this: *mut Notify) -> u32 {
    (*this).refs.fetch_add(1, Ordering::AcqRel) + 1
}

unsafe extern "system" fn notify_release(this: *mut Notify) -> u32 {
    let left = (*this).refs.fetch_sub(1, Ordering::AcqRel) - 1;
    if left == 0 {
        drop(Box::from_raw(this));
    }
    left
}

unsafe extern "system" fn notify_event(this: *mut Notify, event: u32, param1: usize, param2: u32) -> i32 {
    match event {
        MF_MEDIA_ENGINE_EVENT_ERROR => {
            (*this).error_code.store(param1 as u32, Ordering::Release);
            (*this).error.store(if param2 != 0 { param2 as i32 } else { -1 }, Ordering::Release);
        }
        MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA => (*this).metadata.store(1, Ordering::Release),
        _ => {}
    }
    0
}

// ---- the player -----------------------------------------------------------------------------

pub struct VideoPlayer {
    /// H.264 and HEVC files play on our own GPU decoder instead of the Media Engine.
    own: Option<DxvaPlayer>,
    own_error: Option<String>,
    /// The first terminal error, kept so that every monitor sharing this player sees it.
    failed: Option<String>,
    /// Sound of our own decoders' videos (the Media Engine plays its sound itself).
    audio: Option<AudioTrack>,
    engine: Com,
    notify: *mut Notify,
    video_size: (u32, u32),
    fit: Fit,
    playing: bool,
    has_frame: bool,
    /// Frames shown so far.
    pub frames: u64,
    /// Monitors that show this player and can be seen (it plays while there is one).
    pub viewers: u32,
    /// The monitor whose vertical blanks the clock follows (see `lock_phase`).
    phase_owner: Option<usize>,
    pub description: String,
}

impl VideoPlayer {
    /// Start playing `path` (looped). With `sound`, its audio plays at `volume`.
    ///
    /// # Safety
    /// COM must be initialized on this thread.
    pub unsafe fn new(gpu: &Gpu, width: u32, height: u32, path: &std::path::Path, fit: Fit, sound: Option<&SoundOut>, volume: f32) -> Result<Self, String> {
        let notify = Box::into_raw(Box::new(Notify {
            vtbl: &NOTIFY_VTBL,
            refs: AtomicU32::new(1),
            error: AtomicI32::new(0),
            error_code: AtomicU32::new(0),
            metadata: AtomicU32::new(0),
        }));
        let mut player = VideoPlayer {
            own: None,
            phase_owner: None,
            own_error: None,
            failed: None,
            audio: None,
            engine: Com::null(),
            notify,
            video_size: (0, 0),
            fit,
            playing: false,
            has_frame: false,
            frames: 0,
            viewers: 0,
            description: String::new(),
        };
        // H.264/HEVC in MP4: our own decoder (no Windows codec extension, less CPU).
        let mut own_failure: Option<String> = None;
        if gpu.video_support && std::env::var_os("WINDMILL_MEDIA_ENGINE").is_none() {
            match DxvaPlayer::open(gpu, path, width, height, fit) {
                Ok(Some(p)) => {
                    player.description = p.description.clone();
                    player.own = Some(p);
                    player.playing = true;
                    if let Some(s) = sound {
                        player.audio = Some(AudioTrack::open(path, s));
                        player.set_volume(volume);
                    }
                    return Ok(player);
                }
                Ok(None) => {}
                // H.264 or HEVC the GPU cannot do: the Media Engine may still manage.
                Err(e) => own_failure = Some(crate::dxva::describe_error(&e)),
            }
        }
        // If the Media Engine fails too, keep both messages.
        let both = |own: &Option<String>, e: String| match own {
            Some(o) => format!("{o}; Media Foundation: {e}"),
            None => e,
        };
        let api = api().map_err(|e| both(&own_failure, e))?;
        let manager = gpu.mf_manager().map_err(|e| both(&own_failure, e))?;
        let mut attrs = Com::null();
        check((api.create_attributes)(&mut attrs.0, 3), "MFCreateAttributes").map_err(|e| both(&own_failure, e))?;
        type SetUnknown = unsafe extern "system" fn(*mut c_void, *const GUID, *mut c_void) -> i32;
        type SetU32 = unsafe extern "system" fn(*mut c_void, *const GUID, u32) -> i32;
        check(attrs.slot::<SetUnknown>(27)(attrs.0, &MF_MEDIA_ENGINE_CALLBACK, notify as *mut c_void), "SetUnknown(Callback)").map_err(|e| both(&own_failure, e))?;
        check(attrs.slot::<SetUnknown>(27)(attrs.0, &MF_MEDIA_ENGINE_DXGI_MANAGER, manager.0), "SetUnknown(DXGI)").map_err(|e| both(&own_failure, e))?;
        check(attrs.slot::<SetU32>(21)(attrs.0, &MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM), "SetUINT32").map_err(|e| both(&own_failure, e))?;

        let mut class_factory = Com::null();
        check(
            CoCreateInstance(&CLSID_MF_MEDIA_ENGINE_CLASS_FACTORY, std::ptr::null_mut(), CLSCTX_INPROC_SERVER, &IID_IMF_MEDIA_ENGINE_CLASS_FACTORY, &mut class_factory.0),
            "MediaEngine-Fabrik",
        ).map_err(|e| both(&own_failure, e))?;
        type CreateEngine = unsafe extern "system" fn(*mut c_void, u32, *mut c_void, *mut *mut c_void) -> i32;
        let flags = if sound.is_some() { 0 } else { MF_MEDIA_ENGINE_FORCEMUTE };
        check(class_factory.slot::<CreateEngine>(3)(class_factory.0, flags, attrs.0, &mut player.engine.0), "MediaEngine").map_err(|e| both(&own_failure, e))?;
        player.description = "Media Foundation".into();
        player.engine.slot::<unsafe extern "system" fn(*mut c_void, BOOL) -> i32>(31)(player.engine.0, 1); // SetLoop
        player.set_volume(if sound.is_some() { volume } else { 0.0 });
        let e = &player.engine;
        let url = SysAllocString(wide(&path.display().to_string()).as_ptr());
        let hr = e.slot::<unsafe extern "system" fn(*mut c_void, *mut u16) -> i32>(6)(e.0, url); // SetSource
        SysFreeString(url);
        check(hr, "SetSource").map_err(|e| both(&own_failure, e))?;
        player.set_playing(true);
        Ok(player)
    }

    /// Volume 0..1 (0 = muted).
    pub fn set_volume(&mut self, v: f32) {
        if !self.engine.is_null() {
            unsafe {
                let e = &self.engine;
                e.slot::<unsafe extern "system" fn(*mut c_void, BOOL) -> i32>(35)(e.0, (v <= 0.0) as BOOL); // SetMuted
                e.slot::<unsafe extern "system" fn(*mut c_void, f64) -> i32>(37)(e.0, v.clamp(0.0, 1.0) as f64); // SetVolume
            }
        }
    }

    /// Play or pause (paused while the desktop is hidden).
    pub fn set_playing(&mut self, on: bool) {
        if let Some(a) = &self.audio {
            a.set_playing(on);
        }
        if let Some(h) = self.own.as_mut() {
            h.set_playing(on);
            self.playing = on;
            return;
        }
        if on != self.playing {
            let slot = if on { 32 } else { 33 }; // Play / Pause
            unsafe { self.engine.slot::<unsafe extern "system" fn(*mut c_void) -> i32>(slot)(self.engine.0) };
            self.playing = on;
        }
    }

    pub fn set_fit(&mut self, fit: Fit) {
        self.fit = fit;
        if let Some(h) = self.own.as_mut() {
            h.set_fit(fit);
        }
    }

    /// Whether the player hit a terminal error (see `take_error`).
    pub fn has_failed(&self) -> bool {
        self.failed.is_some()
    }

    /// An error the engine reported (file unreadable, codec missing, ...). Sticky: every scene
    /// sharing this player gets it, so all monitors fall back, not just the first one asking.
    pub fn take_error(&mut self) -> Option<String> {
        if self.failed.is_none() {
            self.failed = self.poll_error();
        }
        self.failed.clone()
    }

    fn poll_error(&mut self) -> Option<String> {
        if let Some(e) = self.own_error.take() {
            return Some(crate::dxva::describe_error(&e));
        }
        let n = unsafe { &*self.notify };
        let hr = n.error.swap(0, Ordering::AcqRel);
        (hr != 0).then(|| {
            let what = match n.error_code.load(Ordering::Acquire) {
                1 => "abgebrochen",
                2 => "Netzwerk- oder Lesefehler",
                3 => "Video kann nicht dekodiert werden",
                4 => "Format oder Codec wird nicht unterstützt",
                5 => "verschlüsselt",
                _ => "unbekannter Fehler",
            };
            if hr as u32 == 0xC00D_5212 {
                // MF_E_TOPO_CODEC_NOT_FOUND: e.g. VP9/AV1 without the Windows extension.
                return format!("Codec fehlt (0x{:08X})", hr as u32);
            }
            format!("{what} (0x{:08X})", hr as u32)
        })
    }

    /// Frames per second, for our own decoder (the Media Engine keeps its own time).
    pub fn frame_rate(&self) -> Option<f64> {
        self.own.as_ref().map(|h| h.frame_rate()).filter(|&f| f > 1.0)
    }

    /// Keep the next frame due a fifth of a blank after a vertical blank of the monitor: it is
    /// sent at once and shown at the following blank, every time, far from the edge where
    /// small delays would decide between one blank and the next. Moves the clock by at most
    /// a millisecond at a time, so nobody sees it; it also follows a display that runs a
    /// little slow (59.94 Hz) or fast.
    pub fn lock_phase(&mut self, vblank: std::time::Instant, period: std::time::Duration, owner: usize) {
        if *self.phase_owner.get_or_insert(owner) != owner {
            return;
        }
        let Some(h) = self.own.as_mut() else { return };
        let Some(due) = h.next_due() else { return };
        let p = period.as_secs_f64();
        if p <= 0.0 {
            return;
        }
        let since = if due >= vblank { due.duration_since(vblank).as_secs_f64() } else { -vblank.duration_since(due).as_secs_f64() };
        let mut error = (since / p).rem_euclid(1.0) - 0.2;
        if error > 0.5 {
            error -= 1.0;
        }
        // Positive: due too late after the blank, so the picture moves ahead a little.
        h.shift_clock((error * p * 0.25).clamp(-0.001, 0.001));
    }

    /// Draw the current video frame into `target` if there is a new one (or always with
    /// `force`). Returns whether it drew.
    pub fn render(&mut self, target: &Target, force: bool) -> bool {
        // The sound is the clock: keep the picture within a frame of it.
        if let (Some(h), Some(a)) = (self.own.as_mut(), self.audio.as_ref()) {
            if let Some(sound) = a.played_seconds() {
                let (pic, length) = h.position();
                if length > 0.0 {
                    let mut diff = sound.rem_euclid(length) - pic.rem_euclid(length);
                    if diff > length / 2.0 {
                        diff -= length;
                    } else if diff < -length / 2.0 {
                        diff += length;
                    }
                    if diff.abs() > 0.04 {
                        h.shift_clock(diff);
                    }
                }
            }
        }
        if let Some(h) = self.own.as_mut() {
            return match unsafe { h.tick(target, force) } {
                Ok(shown) => {
                    // Only new frames count (a forced redraw of the same frame does not), else
                    // two monitors sharing the player would wake each other forever.
                    self.frames = h.frames;
                    shown
                }
                Err(e) => {
                    self.own_error = Some(e);
                    false
                }
            };
        }
        unsafe {
            let e = &self.engine;
            let mut pts = 0i64;
            let new = e.slot::<unsafe extern "system" fn(*mut c_void, *mut i64) -> i32>(44)(e.0, &mut pts) == 0;
            if !new && !(force && self.has_frame) {
                return false;
            }
            if self.video_size.0 == 0 {
                let (mut w, mut h) = (0u32, 0u32);
                e.slot::<unsafe extern "system" fn(*mut c_void, *mut u32, *mut u32) -> i32>(40)(e.0, &mut w, &mut h);
                self.video_size = (w, h);
            }
            let (src, dst) = self.fit.layout(self.video_size.0 as f32, self.video_size.1 as f32, target.w as f32, target.h as f32);
            let dst = RECT { left: dst[0].round() as i32, top: dst[1].round() as i32, right: dst[2].round() as i32, bottom: dst[3].round() as i32 };
            let border: [u8; 4] = [0, 0, 0, 255]; // MFARGB: blue, green, red, alpha
            type Transfer = unsafe extern "system" fn(*mut c_void, *mut c_void, *const [f32; 4], *const RECT, *const [u8; 4]) -> i32;
            if e.slot::<Transfer>(43)(e.0, target.tex, &src, &dst, &border) < 0 {
                return false;
            }
            self.has_frame = true;
            self.frames += new as u64;
            true
        }
    }

    pub fn video_size(&self) -> (u32, u32) {
        self.own.as_ref().map_or(self.video_size, |h| h.video_size())
    }

    /// When to look for the next frame: our decoder knows exactly; the Media Engine is polled
    /// (at most 120 times a second, not at every blank of a 200 Hz display).
    pub fn pace(&self) -> crate::scene::Pace {
        match &self.own {
            Some(p) => p.next_due().map_or(crate::scene::Pace::Vsync(120), crate::scene::Pace::At),
            None => crate::scene::Pace::Vsync(120),
        }
    }
}

impl Drop for VideoPlayer {
    fn drop(&mut self) {
        self.own = None;
        self.audio = None;
        unsafe {
            if !self.engine.is_null() {
                self.engine.slot::<unsafe extern "system" fn(*mut c_void) -> i32>(42)(self.engine.0); // Shutdown
            }
            self.engine = Com::null();
            notify_release(self.notify);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_crops_and_fit_letterboxes() {
        // A 16:9 picture on a 4:3 screen.
        let (src, dst) = Fit::Fill.layout(1920.0, 1080.0, 1600.0, 1200.0);
        let visible = src[2] - src[0];
        assert!((visible - (4.0 / 3.0) / (16.0 / 9.0)).abs() < 1e-5);
        assert_eq!(dst, [0.0, 0.0, 1600.0, 1200.0]);
        let (src, dst) = Fit::Fit.layout(1920.0, 1080.0, 1600.0, 1200.0);
        assert_eq!(src, [0.0, 0.0, 1.0, 1.0]);
        assert!((dst[3] - dst[1] - 900.0).abs() < 1e-3);
        assert!((dst[1] - 150.0).abs() < 1e-3);
    }
}
