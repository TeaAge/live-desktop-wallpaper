//! The windmill's notes on Linux, through `libpulse-simple` (PipeWire serves it too), loaded
//! with `dlopen`. One output for all monitors, on its own thread; the stream is only open while
//! there is something to play, and nothing at all exists before the first note.

use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windmill_core::Instrument;

use crate::linux::log;
use crate::linux::pulse::{Api, Stream};
use crate::mixing::{add_voice, master, mix_voices, Notes, Voice};

/// Frames written at once (10 ms).
const BLOCK: usize = 480;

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
            stream = Stream::open(api, "Windmill");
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
        let stream = Stream::open(Api::load().expect("libpulse-simple"), "Windmill").expect("a sound server");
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
