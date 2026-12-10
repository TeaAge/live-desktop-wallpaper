//! Her voice on Linux, as `crate::sound` on Windows: a mixer thread that plays the streams she
//! fills through PulseAudio (PipeWire serves it too) and keeps the output open only while there
//! is something to play; and whether another program plays sound right now.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::linux::others::{Hold, Watch};
use crate::linux::pulse::{self, Api};
use crate::mixing::master;

pub use crate::mixing::RATE;

/// Frames written at once (10 ms): `pa_simple_write` blocks until the server takes them, which
/// paces the thread.
const BLOCK: usize = 480;

/// Interleaved stereo PCM at [`RATE`] that she fills.
pub struct Stream {
    buf: Mutex<VecDeque<f32>>,
    shared: Arc<Shared>,
}

impl Stream {
    pub fn buffered_seconds(&self) -> f32 {
        self.buf.lock().map_or(0.0, |b| b.len() as f32 / (2 * RATE) as f32)
    }

    pub fn push(&self, samples: &[f32]) {
        let first = match self.buf.lock() {
            Ok(mut b) => {
                let was_empty = b.is_empty();
                b.extend(samples.iter().copied());
                was_empty && !b.is_empty()
            }
            Err(_) => false,
        };
        // The thread sleeps without an output until something comes.
        if first {
            self.shared.wake();
        }
    }
}

struct Shared {
    streams: Mutex<Vec<Arc<Stream>>>,
    /// Target master volume (f32 bits); the thread glides towards it.
    volume: AtomicU32,
    quit: AtomicBool,
    /// Something came since the thread last looked.
    woken: Mutex<bool>,
    wake: Condvar,
}

impl Shared {
    fn wake(&self) {
        *self.woken.lock().unwrap_or_else(|e| e.into_inner()) = true;
        self.wake.notify_one();
    }

    fn has_content(&self) -> bool {
        self.streams.lock().is_ok_and(|s| s.iter().any(|s| s.buf.lock().is_ok_and(|b| !b.is_empty())))
    }

    fn mix(&self, out: &mut [f32]) {
        out.fill(0.0);
        let Ok(streams) = self.streams.lock() else { return };
        for s in streams.iter() {
            if let Ok(mut b) = s.buf.lock() {
                let n = b.len().min(out.len());
                for (o, x) in out.iter_mut().zip(b.drain(..n)) {
                    *o += x;
                }
            }
        }
    }
}

/// Her sound output. Created when sound is switched on.
pub struct SoundOut {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl SoundOut {
    pub fn new(volume: f32) -> SoundOut {
        let shared = Arc::new(Shared { streams: Mutex::new(Vec::new()), volume: AtomicU32::new(volume.to_bits()), quit: AtomicBool::new(false), woken: Mutex::new(false), wake: Condvar::new() });
        let thread = match Api::load() {
            Some(api) => {
                let s = shared.clone();
                std::thread::Builder::new().name("ton".into()).spawn(move || play(api, &s)).ok()
            }
            None => {
                super::log("Ton: libpulse-simple.so.0 fehlt");
                None
            }
        };
        SoundOut { shared, thread }
    }

    /// Master volume 0..1 (also used to fade out when another program plays).
    pub fn set_volume(&self, v: f32) {
        self.shared.volume.store(v.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    pub fn add_stream(&self) -> Arc<Stream> {
        let s = Arc::new(Stream { buf: Mutex::new(VecDeque::new()), shared: self.shared.clone() });
        if let Ok(mut streams) = self.shared.streams.lock() {
            streams.push(s.clone());
        }
        s
    }
}

impl Drop for SoundOut {
    fn drop(&mut self) {
        self.shared.quit.store(true, Ordering::Relaxed);
        self.shared.wake();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn play(api: Api, shared: &Shared) {
    let mut out: Option<pulse::Stream> = None;
    let mut idle_since: Option<Instant> = None;
    let mut retry_at = Instant::now();
    let mut gain = 0.0f32;
    let mut block = vec![0.0f32; BLOCK * 2];
    while !shared.quit.load(Ordering::Relaxed) {
        let busy = shared.has_content();
        let Some(o) = out.as_ref() else {
            if busy && Instant::now() >= retry_at {
                out = pulse::Stream::open(api, "Windmill cat");
                if out.is_some() {
                    super::log("Ton: Ausgabe geöffnet");
                    gain = 0.0;
                    idle_since = None;
                } else {
                    super::log("Ton: keine Ausgabe");
                    retry_at = Instant::now() + Duration::from_secs(5);
                }
            } else {
                // Until she pushes something (a wake), or to look again after a failed open.
                let mut woken = shared.woken.lock().unwrap_or_else(|e| e.into_inner());
                if !*woken {
                    woken = shared.wake.wait_timeout(woken, Duration::from_millis(500)).unwrap_or_else(|e| e.into_inner()).0;
                }
                *woken = false;
            }
            continue;
        };
        shared.mix(&mut block);
        master(&mut block, &mut gain, f32::from_bits(shared.volume.load(Ordering::Relaxed)));
        let ok = o.write(&block);
        if busy {
            idle_since = None;
        }
        if !ok || (!busy && idle_since.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(2)) {
            super::log("Ton: Ausgabe geschlossen");
            out = None;
            retry_at = Instant::now() + Duration::from_millis(500);
        }
    }
}

/// Whether another program plays sound: a running stream counts however quiet it is, and for a
/// few seconds after it stops (see [`crate::linux::others`]).
pub struct SessionWatch {
    watch: RefCell<Option<Watch>>,
    retry_at: Cell<Instant>,
}

impl SessionWatch {
    pub fn new() -> Option<SessionWatch> {
        Some(SessionWatch { watch: RefCell::new(start_watch()), retry_at: Cell::new(Instant::now() + Duration::from_secs(5)) })
    }

    pub fn others_playing(&self) -> bool {
        let now = Instant::now();
        let mut watch = self.watch.borrow_mut();
        // The sound server restarted: a new watch, every few seconds at most.
        if watch.as_ref().is_none_or(Watch::lost) && now >= self.retry_at.get() {
            *watch = start_watch();
            self.retry_at.set(now + Duration::from_secs(5));
        }
        match watch.as_ref().map_or(Hold::Free, |w| w.hold(now)) {
            Hold::Free => false,
            Hold::Playing => true,
            Hold::Until(end) => now < end,
        }
    }
}

/// The watch reports changes on a channel the wallpaper reads; she asks it herself, so nobody
/// listens there (its messages are dropped).
fn start_watch() -> Option<Watch> {
    let (send, _) = crate::linux::control::channel().ok()?;
    Watch::start(send)
}
