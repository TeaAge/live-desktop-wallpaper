//! Frame pacing on the display's vertical blank without busy-waiting.
//!
//! Some OpenGL drivers spin on the CPU while `SwapBuffers` waits for V-Sync, which is too
//! expensive for a wallpaper that runs all day. Instead a helper thread sleeps in the kernel
//! until every n-th vertical blank (`D3DKMTWaitForVerticalBlankEvent`, the same mechanism
//! browsers use) and signals an event. The main thread waits on that event together with its
//! window messages and presents with swap interval 0. Windowed presents are composited by DWM,
//! so nothing tears.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use crate::win32::*;

#[repr(C)]
struct OpenAdapterFromHdc {
    hdc: HDC,
    adapter: u32,
    luid_low: u32,
    luid_high: i32,
    source: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct WaitArgs {
    adapter: u32,
    device: u32,
    source: u32,
}

#[repr(C)]
struct CloseArgs {
    adapter: u32,
}

type OpenFn = unsafe extern "system" fn(*mut OpenAdapterFromHdc) -> i32;
type WaitFn = unsafe extern "system" fn(*const WaitArgs) -> i32;
type CloseFn = unsafe extern "system" fn(*const CloseArgs) -> i32;

struct Shared {
    every: AtomicU32,
    active: AtomicBool,
    quit: AtomicBool,
}

pub struct VBlankPacer {
    event: HANDLE,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl VBlankPacer {
    /// Pacer for the display named `device` (e.g. `\\.\DISPLAY1`, NUL-terminated).
    pub fn new(device: &[u16]) -> Option<Self> {
        unsafe {
            let gdi = LoadLibraryW(wide("gdi32.dll").as_ptr());
            if gdi == 0 {
                return None;
            }
            let get = |name: &[u8]| {
                let f = GetProcAddress(gdi, name.as_ptr());
                (!f.is_null()).then_some(f)
            };
            let open = std::mem::transmute::<*const c_void, OpenFn>(get(b"D3DKMTOpenAdapterFromHdc\0")?);
            let wait = std::mem::transmute::<*const c_void, WaitFn>(get(b"D3DKMTWaitForVerticalBlankEvent\0")?);
            let close = std::mem::transmute::<*const c_void, CloseFn>(get(b"D3DKMTCloseAdapter\0")?);

            let dc = CreateDCW(device.as_ptr(), device.as_ptr(), std::ptr::null(), std::ptr::null());
            if dc == 0 {
                return None;
            }
            let mut req = OpenAdapterFromHdc { hdc: dc, adapter: 0, luid_low: 0, luid_high: 0, source: 0 };
            let status = open(&mut req);
            DeleteDC(dc);
            if status != 0 {
                return None;
            }
            let args = WaitArgs { adapter: req.adapter, device: 0, source: req.source };
            // The main thread never waits on vertical blanks itself: if a display stops
            // delivering them, only this helper thread blocks and the main loop's timeout
            // keeps the window (a child of Explorer's desktop) responsive.

            let event = CreateEventW(std::ptr::null(), 0, 0, std::ptr::null());
            if event == 0 {
                close(&CloseArgs { adapter: req.adapter });
                return None;
            }
            let shared = Arc::new(Shared { every: AtomicU32::new(1), active: AtomicBool::new(false), quit: AtomicBool::new(false) });
            let s = shared.clone();
            let thread = std::thread::Builder::new()
                .name("vblank".into())
                .spawn(move || {
                    while !s.quit.load(Ordering::Relaxed) {
                        if !s.active.load(Ordering::Relaxed) {
                            std::thread::park_timeout(Duration::from_millis(250));
                            continue;
                        }
                        for _ in 0..s.every.load(Ordering::Relaxed).max(1) {
                            if wait(&args) != 0 {
                                // Display gone or asleep: fall back to a coarse tick.
                                std::thread::sleep(Duration::from_millis(16));
                            }
                        }
                        SetEvent(event);
                    }
                    close(&CloseArgs { adapter: args.adapter });
                    // The thread owns the event: closing it here means no one can signal a
                    // recycled handle after the pacer is gone.
                    CloseHandle(event);
                })
                .ok()?;
            Some(Self { event, shared, thread: Some(thread) })
        }
    }

    /// Signal every `n` vertical blanks.
    pub fn set_every(&self, n: u32) {
        self.shared.every.store(n.max(1), Ordering::Relaxed);
    }

    pub fn set_active(&self, on: bool) {
        let was = self.shared.active.swap(on, Ordering::Relaxed);
        if on && !was {
            if let Some(t) = &self.thread {
                t.thread().unpark();
            }
        }
    }

    /// Auto-reset event, signaled when the next frame is due.
    pub fn event(&self) -> HANDLE {
        self.event
    }
}

impl Drop for VBlankPacer {
    fn drop(&mut self) {
        self.shared.quit.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            t.thread().unpark();
            // Not joined: a wait on a display that just went away may take a moment, and the
            // thread cleans up after itself.
        }
    }
}
