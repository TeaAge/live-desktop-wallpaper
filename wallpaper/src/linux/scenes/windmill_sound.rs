//! The windmill's notes on Linux, through `libpulse-simple` (PipeWire serves it too), loaded
//! with `dlopen`. One output for all monitors, on its own thread; the stream is only open while
//! there is something to play, and nothing at all exists before the first note.

use std::ffi::{c_char, c_int, c_void};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windmill_core::Instrument;

use crate::linux::log;
use crate::mixing::{add_voice, master, mix_voices, Notes, Voice, RATE};

/// Frames written at once (10 ms).
const BLOCK: usize = 480;
/// How much the server buffers: 40 ms of stereo floats, as the Windows output.
const BUFFER_BYTES: u32 = RATE / 25 * 8;

type Ptr = *mut c_void;

#[repr(C)]
struct SampleSpec {
    format: c_int,
    rate: u32,
    channels: u8,
}

#[repr(C)]
struct BufferAttr {
    maxlength: u32,
    tlength: u32,
    prebuf: u32,
    minreq: u32,
    fragsize: u32,
}

type New = unsafe extern "C" fn(*const c_char, *const c_char, c_int, *const c_char, *const c_char, *const SampleSpec, *const c_void, *const BufferAttr, *mut c_int) -> Ptr;
type Write = unsafe extern "C" fn(Ptr, *const c_void, usize, *mut c_int) -> c_int;
type Drain = unsafe extern "C" fn(Ptr, *mut c_int) -> c_int;
type Free = unsafe extern "C" fn(Ptr);

extern "C" {
    fn dlopen(file: *const c_char, mode: c_int) -> Ptr;
    fn dlsym(handle: Ptr, name: *const c_char) -> Ptr;
}

#[derive(Clone, Copy)]
struct Api {
    new: New,
    write: Write,
    drain: Drain,
    free: Free,
}

impl Api {
    fn load() -> Option<Api> {
        // SAFETY: RTLD_NOW; the names are NUL-terminated, the signatures are those of
        // `pulse/simple.h`, and the library stays loaded for the life of the program.
        unsafe {
            let lib = dlopen(c"libpulse-simple.so.0".as_ptr(), 2);
            if lib.is_null() {
                return None;
            }
            let get = |name: &std::ffi::CStr| Some(dlsym(lib, name.as_ptr())).filter(|p| !p.is_null());
            Some(Api {
                new: std::mem::transmute::<Ptr, New>(get(c"pa_simple_new")?),
                write: std::mem::transmute::<Ptr, Write>(get(c"pa_simple_write")?),
                drain: std::mem::transmute::<Ptr, Drain>(get(c"pa_simple_drain")?),
                free: std::mem::transmute::<Ptr, Free>(get(c"pa_simple_free")?),
            })
        }
    }
}

/// An open playback stream.
struct Stream {
    api: Api,
    handle: Ptr,
}

impl Stream {
    fn open(api: Api) -> Option<Stream> {
        // PA_SAMPLE_FLOAT32LE, PA_STREAM_PLAYBACK.
        let spec = SampleSpec { format: 5, rate: RATE, channels: 2 };
        let attr = BufferAttr { maxlength: u32::MAX, tlength: BUFFER_BYTES, prebuf: u32::MAX, minreq: u32::MAX, fragsize: u32::MAX };
        let mut error = 0;
        // SAFETY: the strings and structs live through the call.
        let handle = unsafe { (api.new)(std::ptr::null(), c"Windmill".as_ptr(), 1, std::ptr::null(), c"Windmill".as_ptr(), &spec, std::ptr::null(), &attr, &mut error) };
        (!handle.is_null()).then_some(Stream { api, handle })
    }

    /// Blocks until the server takes the samples. False when the connection is gone.
    fn write(&self, samples: &[f32]) -> bool {
        let mut error = 0;
        // SAFETY: the buffer has the length given.
        unsafe { (self.api.write)(self.handle, samples.as_ptr().cast(), std::mem::size_of_val(samples), &mut error) >= 0 }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let mut error = 0;
        // SAFETY: the handle is open and used by this thread only.
        unsafe {
            (self.api.drain)(self.handle, &mut error);
            (self.api.free)(self.handle);
        }
    }
}

#[derive(Default)]
struct State {
    voices: Vec<Voice>,
    notes: Notes,
    volume: f32,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    wake: Condvar,
}

fn shared() -> &'static Shared {
    static SHARED: OnceLock<Shared> = OnceLock::new();
    SHARED.get_or_init(Shared::default)
}

/// The thread starts with the first note; false without the library.
fn start() -> bool {
    static STARTED: OnceLock<bool> = OnceLock::new();
    *STARTED.get_or_init(|| {
        let Some(api) = Api::load() else {
            log("sound: libpulse-simple.so.0 is missing");
            return false;
        };
        std::thread::Builder::new().name("ton".into()).spawn(move || play(api, shared())).is_ok()
    })
}

/// Master volume 0..1; the output glides there.
pub fn set_volume(volume: f32) {
    shared().state.lock().unwrap_or_else(|e| e.into_inner()).volume = volume.clamp(0.0, 1.0);
}

/// Play one windmill note `delay` seconds from now; `pan` -1..1.
pub fn note(instrument: Instrument, note: u32, pan: f32, delay: f32, gain: f32) {
    let shared = shared();
    {
        let mut state = shared.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.volume <= 0.0 || !start() {
            return;
        }
        let voice = state.notes.voice(instrument, note, pan, delay, gain);
        add_voice(&mut state.voices, voice);
    }
    shared.wake.notify_one();
}

fn play(api: Api, shared: &Shared) {
    let mut stream: Option<Stream> = None;
    let mut idle_since: Option<Instant> = None;
    let mut gain = 0.0;
    let mut block = vec![0.0f32; BLOCK * 2];
    loop {
        let mut state = shared.state.lock().unwrap_or_else(|e| e.into_inner());
        if stream.is_none() {
            while state.voices.is_empty() {
                state = shared.wake.wait(state).unwrap_or_else(|e| e.into_inner());
            }
            drop(state);
            stream = Stream::open(api);
            if stream.is_none() {
                log("sound: no output");
                shared.state.lock().unwrap_or_else(|e| e.into_inner()).voices.clear();
                std::thread::sleep(Duration::from_secs(5));
                continue;
            }
            log("sound: output opened");
            gain = 0.0;
            idle_since = None;
            continue;
        }
        let busy = !state.voices.is_empty();
        block.fill(0.0);
        mix_voices(&mut state.voices, &mut block);
        let volume = state.volume;
        drop(state);
        master(&mut block, &mut gain, volume);
        let ok = stream.as_ref().is_some_and(|s| s.write(&block));
        if busy {
            idle_since = None;
        }
        if !ok || (!busy && idle_since.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(2)) {
            log("sound: output closed");
            stream = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Opens a real stream and plays silence (a note of gain 0). Needs a sound server:
    /// `cargo test -p windmill-wallpaper silent_stream -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn a_silent_stream_opens_and_takes_samples() {
        let stream = Stream::open(Api::load().expect("libpulse-simple")).expect("a sound server");
        let mut voices = vec![Notes::default().voice(Instrument::from_u32(0), 0, 0.0, 0.0, 0.0)];
        let mut block = vec![0.0f32; BLOCK * 2];
        for _ in 0..20 {
            block.fill(0.0);
            mix_voices(&mut voices, &mut block);
            assert!(block.iter().all(|&s| s == 0.0));
            assert!(stream.write(&block));
        }
    }
}
