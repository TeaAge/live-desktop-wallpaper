//! Video wallpapers: the Media Foundation Media Engine decodes (in hardware, through a D3D11
//! device) and scales each frame straight into the back buffer of a DXGI swap chain on the
//! wallpaper window. Everything Windows can play works: H.264/MP4 always, WebM/VP9 and HEVC
//! when the Windows codec extensions are installed. Always without sound.

use std::ffi::c_void;
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering};
use std::sync::OnceLock;

use crate::com::{check, dll_fn, guid, Com, IID_IUNKNOWN};
use crate::dxva::HevcPlayer;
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
const IID_ID3D10_MULTITHREAD: GUID = guid(0x9b7e4e00, 0x342c, 0x4106, [0xa1, 0x9f, 0x4f, 0x27, 0x04, 0xf6, 0x89, 0xf0]);
const IID_IDXGI_DEVICE: GUID = guid(0x54ec77fa, 0x1377, 0x44e6, [0x8c, 0x32, 0x88, 0xfd, 0x5f, 0x44, 0xc8, 0x4c]);
const IID_IDXGI_FACTORY2: GUID = guid(0x50c83a1c, 0xe072, 0x4c48, [0x87, 0xb0, 0x36, 0x30, 0xfa, 0x36, 0xa6, 0xd0]);
const IID_ID3D11_TEXTURE2D: GUID = guid(0x6f15aaf2, 0xd208, 0x4e89, [0x9a, 0xb4, 0x48, 0x95, 0x35, 0xd3, 0x4f, 0x9c]);

const DXGI_FORMAT_B8G8R8A8_UNORM: u32 = 87;
const MF_MEDIA_ENGINE_FORCEMUTE: u32 = 0x4;
const MF_MEDIA_ENGINE_EVENT_ERROR: u32 = 5;
const MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA: u32 = 10;

// ---- Media Foundation and D3D11 entry points (loaded at run time) ------------------------------

type MfStartup = unsafe extern "system" fn(u32, u32) -> i32;
type MfCreateDxgiDeviceManager = unsafe extern "system" fn(*mut u32, *mut *mut c_void) -> i32;
type MfCreateAttributes = unsafe extern "system" fn(*mut *mut c_void, u32) -> i32;
type D3d11CreateDevice = unsafe extern "system" fn(
    *mut c_void,
    u32,
    isize,
    u32,
    *const u32,
    u32,
    u32,
    *mut *mut c_void,
    *mut u32,
    *mut *mut c_void,
) -> i32;

struct Api {
    create_manager: MfCreateDxgiDeviceManager,
    create_attributes: MfCreateAttributes,
    create_device: D3d11CreateDevice,
}

fn api() -> Result<&'static Api, String> {
    static API: OnceLock<Result<Api, String>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let startup: MfStartup = dll_fn("mfplat.dll", b"MFStartup\0")?;
        check(startup(0x0002_0070, 0), "MFStartup")?;
        Ok(Api {
            create_manager: dll_fn("mfplat.dll", b"MFCreateDXGIDeviceManager\0")?,
            create_attributes: dll_fn("mfplat.dll", b"MFCreateAttributes\0")?,
            create_device: dll_fn("d3d11.dll", b"D3D11CreateDevice\0")?,
        })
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

#[repr(C)]
struct SwapChainDesc1 {
    width: u32,
    height: u32,
    format: u32,
    stereo: BOOL,
    sample_count: u32,
    sample_quality: u32,
    buffer_usage: u32,
    buffer_count: u32,
    scaling: u32,
    swap_effect: u32,
    alpha_mode: u32,
    flags: u32,
}

pub struct VideoPlayer {
    /// HEVC files play on our own GPU decoder instead of the Media Engine.
    hevc: Option<HevcPlayer>,
    hevc_error: Option<String>,
    engine: Com,
    swap_chain: Com,
    _manager: Com,
    _context: Com,
    _device: Com,
    notify: *mut Notify,
    width: u32,
    height: u32,
    video_size: (u32, u32),
    fit: Fit,
    playing: bool,
    /// Frames shown so far.
    pub frames: u64,
    pub description: String,
}

impl VideoPlayer {
    /// Start playing `path` (looped, muted) into `hwnd`, which is `width`×`height` pixels.
    ///
    /// # Safety
    /// COM must be initialized on this thread; `hwnd` must be a valid window without a GL
    /// pixel format.
    pub unsafe fn new(hwnd: HWND, width: u32, height: u32, path: &std::path::Path, fit: Fit) -> Result<Self, String> {
        let api = api()?;
        // D3D11 device with video support, protected for use from the engine's threads.
        let mut device = Com::null();
        let mut context = Com::null();
        let flags = 0x20 | 0x800; // BGRA_SUPPORT | VIDEO_SUPPORT
        check(
            (api.create_device)(std::ptr::null_mut(), 1, 0, flags, std::ptr::null(), 0, 7, &mut device.0, std::ptr::null_mut(), &mut context.0),
            "D3D11CreateDevice",
        )?;
        let multithread = device.query(&IID_ID3D10_MULTITHREAD)?;
        multithread.slot::<unsafe extern "system" fn(*mut c_void, BOOL) -> BOOL>(5)(multithread.0, 1);

        let mut token = 0u32;
        let mut manager = Com::null();
        check((api.create_manager)(&mut token, &mut manager.0), "MFCreateDXGIDeviceManager")?;
        check(manager.slot::<unsafe extern "system" fn(*mut c_void, *mut c_void, u32) -> i32>(7)(manager.0, device.0, token), "ResetDevice")?;

        // Swap chain on the window, created through the device's own DXGI factory.
        let dxgi_device = device.query(&IID_IDXGI_DEVICE)?;
        let mut adapter = Com::null();
        check(dxgi_device.slot::<unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32>(7)(dxgi_device.0, &mut adapter.0), "GetAdapter")?;
        let mut factory = Com::null();
        check(
            adapter.slot::<unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> i32>(6)(adapter.0, &IID_IDXGI_FACTORY2, &mut factory.0),
            "GetParent(IDXGIFactory2)",
        )?;
        type CreateForHwnd =
            unsafe extern "system" fn(*mut c_void, *mut c_void, HWND, *const SwapChainDesc1, *const c_void, *mut c_void, *mut *mut c_void) -> i32;
        let mut swap_chain = Com::null();
        let mut desc = SwapChainDesc1 {
            width,
            height,
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            stereo: 0,
            sample_count: 1,
            sample_quality: 0,
            buffer_usage: 0x20, // RENDER_TARGET_OUTPUT
            buffer_count: 2,
            scaling: 0,     // STRETCH
            swap_effect: 3, // FLIP_SEQUENTIAL
            alpha_mode: 0,
            flags: 0,
        };
        let create = factory.slot::<CreateForHwnd>(15);
        let mut model = "Flip";
        if create(factory.0, device.0, hwnd, &desc, std::ptr::null(), std::ptr::null_mut(), &mut swap_chain.0) < 0 {
            // Older drivers or window setups: the classic blit model.
            desc.swap_effect = 0; // DISCARD
            desc.buffer_count = 1;
            model = "Blit";
            check(create(factory.0, device.0, hwnd, &desc, std::ptr::null(), std::ptr::null_mut(), &mut swap_chain.0), "CreateSwapChainForHwnd")?;
        }

        // HEVC: our own decoder (no Windows codec extension needed).
        if crate::mp4::is_hevc(path) {
            let hevc = HevcPlayer::new(&device, &context, &swap_chain, path, width, height, fit).map_err(|e| crate::dxva::describe_error(&e))?;
            let description = format!("{} ({model}-Modell)", hevc.description);
            let notify = Box::into_raw(Box::new(Notify {
                vtbl: &NOTIFY_VTBL,
                refs: AtomicU32::new(1),
                error: AtomicI32::new(0),
                error_code: AtomicU32::new(0),
                metadata: AtomicU32::new(0),
            }));
            return Ok(VideoPlayer {
                hevc: Some(hevc),
                hevc_error: None,
                engine: Com::null(),
                swap_chain,
                _manager: Com::null(),
                _context: context,
                _device: device,
                notify,
                width,
                height,
                video_size: (0, 0),
                fit,
                playing: true,
                frames: 0,
                description,
            });
        }

        // The engine.
        let notify = Box::into_raw(Box::new(Notify {
            vtbl: &NOTIFY_VTBL,
            refs: AtomicU32::new(1),
            error: AtomicI32::new(0),
            error_code: AtomicU32::new(0),
            metadata: AtomicU32::new(0),
        }));
        let mut player = VideoPlayer {
            hevc: None,
            hevc_error: None,
            engine: Com::null(),
            swap_chain,
            _manager: Com::null(),
            _context: Com::null(),
            _device: Com::null(),
            notify,
            width,
            height,
            video_size: (0, 0),
            fit,
            playing: false,
            frames: 0,
            description: format!("D3D11-Video ({model}-Modell)"),
        };
        let mut attrs = Com::null();
        check((api.create_attributes)(&mut attrs.0, 3), "MFCreateAttributes")?;
        type SetUnknown = unsafe extern "system" fn(*mut c_void, *const GUID, *mut c_void) -> i32;
        type SetU32 = unsafe extern "system" fn(*mut c_void, *const GUID, u32) -> i32;
        check(attrs.slot::<SetUnknown>(27)(attrs.0, &MF_MEDIA_ENGINE_CALLBACK, notify as *mut c_void), "SetUnknown(Callback)")?;
        check(attrs.slot::<SetUnknown>(27)(attrs.0, &MF_MEDIA_ENGINE_DXGI_MANAGER, manager.0), "SetUnknown(DXGI)")?;
        check(attrs.slot::<SetU32>(21)(attrs.0, &MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM), "SetUINT32")?;

        let mut class_factory = Com::null();
        check(
            CoCreateInstance(
                &CLSID_MF_MEDIA_ENGINE_CLASS_FACTORY,
                std::ptr::null_mut(),
                CLSCTX_INPROC_SERVER,
                &IID_IMF_MEDIA_ENGINE_CLASS_FACTORY,
                &mut class_factory.0,
            ),
            "MediaEngine-Fabrik",
        )?;
        type CreateEngine = unsafe extern "system" fn(*mut c_void, u32, *mut c_void, *mut *mut c_void) -> i32;
        check(
            class_factory.slot::<CreateEngine>(3)(class_factory.0, MF_MEDIA_ENGINE_FORCEMUTE, attrs.0, &mut player.engine.0),
            "MediaEngine",
        )?;
        player._manager = manager;
        player._context = context;
        player._device = device;

        let e = &player.engine;
        e.slot::<unsafe extern "system" fn(*mut c_void, BOOL) -> i32>(35)(e.0, 1); // SetMuted
        e.slot::<unsafe extern "system" fn(*mut c_void, BOOL) -> i32>(31)(e.0, 1); // SetLoop
        let url = SysAllocString(wide(&path.display().to_string()).as_ptr());
        let hr = e.slot::<unsafe extern "system" fn(*mut c_void, *mut u16) -> i32>(6)(e.0, url); // SetSource
        SysFreeString(url);
        check(hr, "SetSource")?;
        player.set_playing(true);
        Ok(player)
    }

    /// Play or pause (paused while the desktop is hidden).
    pub fn set_playing(&mut self, on: bool) {
        if let Some(h) = self.hevc.as_mut() {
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
        if let Some(h) = self.hevc.as_mut() {
            h.set_fit(fit);
        }
    }

    /// An error the engine reported (file unreadable, codec missing, ...), once.
    pub fn take_error(&mut self) -> Option<String> {
        if let Some(e) = self.hevc_error.take() {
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
                // MF_E_TOPO_CODEC_NOT_FOUND: usually HEVC/H.265 without the Windows extension.
                return format!("Codec fehlt, bei HEVC/H.265 die HEVC-Erweiterung von Windows (0x{:08X})", hr as u32);
            }
            format!("{what} (0x{:08X})", hr as u32)
        })
    }

    /// Present the next video frame if there is a new one. Returns whether it did.
    pub fn tick(&mut self) -> bool {
        if let Some(h) = self.hevc.as_mut() {
            return match unsafe { h.tick(&self.swap_chain) } {
                Ok(shown) => {
                    self.frames += shown as u64;
                    shown
                }
                Err(e) => {
                    self.hevc_error = Some(e);
                    false
                }
            };
        }
        unsafe {
            let e = &self.engine;
            let mut pts = 0i64;
            if e.slot::<unsafe extern "system" fn(*mut c_void, *mut i64) -> i32>(44)(e.0, &mut pts) != 0 {
                return false; // S_FALSE: no new frame (or not ready yet)
            }
            if self.video_size.0 == 0 {
                let (mut w, mut h) = (0u32, 0u32);
                e.slot::<unsafe extern "system" fn(*mut c_void, *mut u32, *mut u32) -> i32>(40)(e.0, &mut w, &mut h);
                self.video_size = (w, h);
            }
            let (src, dst) = self.fit.layout(self.video_size.0 as f32, self.video_size.1 as f32, self.width as f32, self.height as f32);
            let dst = RECT { left: dst[0].round() as i32, top: dst[1].round() as i32, right: dst[2].round() as i32, bottom: dst[3].round() as i32 };
            let mut target = Com::null();
            let sc = &self.swap_chain;
            if sc.slot::<unsafe extern "system" fn(*mut c_void, u32, *const GUID, *mut *mut c_void) -> i32>(9)(sc.0, 0, &IID_ID3D11_TEXTURE2D, &mut target.0) < 0 {
                return false;
            }
            let border: [u8; 4] = [0, 0, 0, 255]; // MFARGB: blue, green, red, alpha
            type Transfer = unsafe extern "system" fn(*mut c_void, *mut c_void, *const [f32; 4], *const RECT, *const [u8; 4]) -> i32;
            let hr = e.slot::<Transfer>(43)(e.0, target.0, &src, &dst, &border);
            drop(target);
            if hr < 0 {
                return false;
            }
            let ok = sc.slot::<unsafe extern "system" fn(*mut c_void, u32, u32) -> i32>(8)(sc.0, 0, 0) >= 0;
            self.frames += ok as u64;
            ok
        }
    }

    pub fn video_size(&self) -> (u32, u32) {
        self.hevc.as_ref().map_or(self.video_size, |h| h.video_size())
    }

    /// The window changed size (window mode).
    pub fn resize(&mut self, width: u32, height: u32) {
        if (width, height) == (self.width, self.height) || width == 0 || height == 0 {
            return;
        }
        unsafe {
            if let Some(h) = self.hevc.as_mut() {
                h.release_output();
            }
            let sc = &self.swap_chain;
            sc.slot::<unsafe extern "system" fn(*mut c_void, u32, u32, u32, u32, u32) -> i32>(13)(sc.0, 0, width, height, 0, 0);
            if let Some(h) = self.hevc.as_mut() {
                if let Err(e) = h.resize(&self.swap_chain, width, height) {
                    self.hevc_error = Some(e);
                }
            }
        }
        self.width = width;
        self.height = height;
    }
}

impl Drop for VideoPlayer {
    fn drop(&mut self) {
        self.hevc = None;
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
