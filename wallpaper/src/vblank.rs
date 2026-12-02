//! Frame pacing on the display's vertical blank without busy-waiting.
//!
//! Some OpenGL drivers spin on the CPU while `SwapBuffers` waits for V-Sync, which is too
//! expensive for a wallpaper that runs all day. Instead a helper thread sleeps in the kernel
//! until every n-th vertical blank (`D3DKMTWaitForVerticalBlankEvent`, the same mechanism
//! browsers use) and signals an event. The main thread waits on that event together with its
//! window messages and presents with swap interval 0. Windowed presents are composited by DWM,
//! so nothing tears.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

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

/// The kernel's wait for the vertical blank of one display, opened.
struct Display {
    wait: WaitFn,
    close: CloseFn,
    args: WaitArgs,
}

impl Display {
    /// `device` e.g. `\\.\DISPLAY1`, NUL-terminated.
    unsafe fn open(device: &[u16]) -> Option<Self> {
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
        Some(Display { wait, close, args: WaitArgs { adapter: req.adapter, device: 0, source: req.source } })
    }
}

impl VBlankPacer {
    /// Pacer for the display named `device` (e.g. `\\.\DISPLAY1`, NUL-terminated).
    pub fn new(device: &[u16]) -> Option<Self> {
        unsafe {
            let Display { wait, close, args } = Display::open(device)?;
            // The main thread never waits on vertical blanks itself: if a display stops
            // delivering them, only this helper thread blocks and the main loop's timeout
            // keeps the window (a child of Explorer's desktop) responsive.

            let event = CreateEventW(std::ptr::null(), 0, 0, std::ptr::null());
            if event == 0 {
                close(&CloseArgs { adapter: args.adapter });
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

/// When the vertical blanks of one display happen: a helper thread notes each one. Videos lock
/// their clock to it, so that on a 60 Hz monitor every frame of a 30 fps video stays exactly two
/// blanks (sent at random moments some would stay one blank and others three: judder).
///
/// The thread only runs while someone asked within the last second.
pub struct VBlankClock {
    shared: Arc<ClockShared>,
    thread: Option<JoinHandle<()>>,
}

struct ClockShared {
    base: Instant,
    /// Nanoseconds after `base`: the last blank, the average time between blanks, the last ask.
    last: AtomicU64,
    period: AtomicU64,
    asked: AtomicU64,
    quit: AtomicBool,
}

impl VBlankClock {
    pub fn new(device: &[u16]) -> Option<Self> {
        unsafe {
            let display = Display::open(device)?;
            let shared = Arc::new(ClockShared {
                base: Instant::now(),
                last: AtomicU64::new(0),
                period: AtomicU64::new(0),
                asked: AtomicU64::new(0),
                quit: AtomicBool::new(false),
            });
            let s = shared.clone();
            let thread = std::thread::Builder::new()
                .name("vblank-clock".into())
                .spawn(move || {
                    let ns = |s: &ClockShared| s.base.elapsed().as_nanos() as u64;
                    while !s.quit.load(Ordering::Relaxed) {
                        if ns(&s).saturating_sub(s.asked.load(Ordering::Relaxed)) > 1_000_000_000 {
                            // Nobody asked lately: rest, and start the average afresh later.
                            s.last.store(0, Ordering::Relaxed);
                            std::thread::park_timeout(Duration::from_millis(250));
                            continue;
                        }
                        if (display.wait)(&display.args) != 0 {
                            s.last.store(0, Ordering::Relaxed);
                            std::thread::sleep(Duration::from_millis(16));
                            continue;
                        }
                        let t = ns(&s);
                        let last = s.last.swap(t, Ordering::Relaxed);
                        if last == 0 {
                            continue;
                        }
                        let d = t - last;
                        let p = s.period.load(Ordering::Relaxed);
                        if p == 0 {
                            if (2_000_000..100_000_000).contains(&d) {
                                s.period.store(d, Ordering::Relaxed);
                            }
                        } else if d > p / 2 && d < p * 3 / 2 {
                            // A slow average: the moment one blank is noticed varies a little.
                            s.period.store((p * 63 + d) / 64, Ordering::Relaxed);
                        }
                    }
                    (display.close)(&CloseArgs { adapter: display.args.adapter });
                })
                .ok()?;
            Some(Self { shared, thread: Some(thread) })
        }
    }

    /// The last vertical blank and the time between two, once known.
    pub fn sample(&self) -> Option<(Instant, Duration)> {
        let s = &self.shared;
        let was = s.asked.swap(s.base.elapsed().as_nanos() as u64, Ordering::Relaxed);
        if s.base.elapsed().as_nanos() as u64 - was > 1_000_000_000 {
            if let Some(t) = &self.thread {
                t.thread().unpark();
            }
        }
        let (last, period) = (s.last.load(Ordering::Relaxed), s.period.load(Ordering::Relaxed));
        (last != 0 && period != 0).then(|| (s.base + Duration::from_nanos(last), Duration::from_nanos(period)))
    }
}

impl Drop for VBlankClock {
    fn drop(&mut self) {
        self.shared.quit.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            t.thread().unpark();
        }
    }
}
