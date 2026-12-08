//! Whether another program plays sound, as `SessionWatch` on Windows: a running stream counts,
//! however quiet it is; our own and event sounds do not, and the silence lasts [`RELEASE`] past
//! the last stream. Here corked (paused) and muted streams do not count either.
//!
//! The PulseAudio client library (PipeWire serves it too) is loaded with `dlopen`. We subscribe
//! to changes of the playback streams and list them then, on libpulse's own thread: nothing
//! polls. Without the library or a server nobody else counts as playing.

use std::ffi::{c_char, c_int, c_void, CStr};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::control::{Command, Sender};

/// Programs briefly stop and restart their stream (`SESSION_RELEASE_DELAY` on Windows).
const RELEASE: Duration = Duration::from_secs(3);

/// Whether the others ask for silence.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hold {
    Free,
    /// As long as they play; the watch says when that changes.
    Playing,
    /// They stopped; free from then on without further notice.
    Until(Instant),
}

/// What has been heard of the others.
#[derive(Default)]
struct Activity {
    playing: bool,
    stopped: Option<Instant>,
}

impl Activity {
    /// Whether this is news.
    fn set(&mut self, playing: bool, now: Instant) -> bool {
        let changed = playing != self.playing;
        if changed && !playing {
            self.stopped = Some(now);
        }
        self.playing = playing;
        changed
    }

    fn hold(&self, now: Instant) -> Hold {
        match self.stopped.map(|t| t + RELEASE) {
            _ if self.playing => Hold::Playing,
            Some(end) if now < end => Hold::Until(end),
            _ => Hold::Free,
        }
    }
}

/// Whether one playback stream is another program's sound.
fn counts(corked: bool, muted: bool, process: Option<&str>, role: Option<&str>, own: &str) -> bool {
    !corked && !muted && process != Some(own) && role != Some("event")
}

// ---- libpulse -------------------------------------------------------------------------------

type Ptr = *mut c_void;
type StateCallback = unsafe extern "C" fn(Ptr, Ptr);
type SubscribeCallback = unsafe extern "C" fn(Ptr, u32, u32, Ptr);
type ListCallback = unsafe extern "C" fn(Ptr, *const SinkInput, c_int, Ptr);

const READY: c_int = 4;
const FAILED: c_int = 5;
const NO_AUTOSPAWN: c_int = 1;
const MASK_SINK_INPUT: u32 = 4;

#[repr(C)]
struct SampleSpec {
    format: c_int,
    rate: u32,
    channels: u8,
}

#[repr(C)]
struct ChannelMap {
    channels: u8,
    map: [c_int; 32],
}

#[repr(C)]
struct ChannelVolumes {
    channels: u8,
    values: [u32; 32],
}

/// `pa_sink_input_info`, as far as we read it.
#[repr(C)]
struct SinkInput {
    index: u32,
    name: *const c_char,
    owner_module: u32,
    client: u32,
    sink: u32,
    sample_spec: SampleSpec,
    channel_map: ChannelMap,
    volume: ChannelVolumes,
    buffer_usec: u64,
    sink_usec: u64,
    resample_method: *const c_char,
    driver: *const c_char,
    mute: c_int,
    proplist: Ptr,
    corked: c_int,
}

extern "C" {
    fn dlopen(file: *const c_char, mode: c_int) -> Ptr;
    fn dlsym(handle: Ptr, name: *const c_char) -> Ptr;
}

macro_rules! functions {
    ($($f:ident($($a:ty),*) $(-> $r:ty)?;)*) => {
        struct Api {
            $($f: unsafe extern "C" fn($($a),*) $(-> $r)?,)*
        }

        impl Api {
            fn load() -> Option<Api> {
                // SAFETY: RTLD_NOW; the library stays loaded for the life of the program.
                let lib = unsafe { dlopen(c"libpulse.so.0".as_ptr(), 2) };
                if lib.is_null() {
                    return None;
                }
                Some(Api {
                    $($f: {
                        // SAFETY: the name is NUL-terminated.
                        let p = unsafe { dlsym(lib, concat!(stringify!($f), "\0").as_ptr().cast()) };
                        if p.is_null() {
                            return None;
                        }
                        // SAFETY: the signature is the one of the C header.
                        unsafe { std::mem::transmute::<Ptr, unsafe extern "C" fn($($a),*) $(-> $r)?>(p) }
                    },)*
                })
            }
        }
    };
}

functions! {
    pa_threaded_mainloop_new() -> Ptr;
    pa_threaded_mainloop_get_api(Ptr) -> Ptr;
    pa_threaded_mainloop_start(Ptr) -> c_int;
    pa_threaded_mainloop_stop(Ptr);
    pa_threaded_mainloop_free(Ptr);
    pa_context_new(Ptr, *const c_char) -> Ptr;
    pa_context_set_state_callback(Ptr, Option<StateCallback>, Ptr);
    pa_context_set_subscribe_callback(Ptr, Option<SubscribeCallback>, Ptr);
    pa_context_connect(Ptr, *const c_char, c_int, Ptr) -> c_int;
    pa_context_get_state(Ptr) -> c_int;
    pa_context_subscribe(Ptr, u32, Ptr, Ptr) -> Ptr;
    pa_context_get_sink_input_info_list(Ptr, ListCallback, Ptr) -> Ptr;
    pa_context_disconnect(Ptr);
    pa_context_unref(Ptr);
    pa_operation_unref(Ptr);
    pa_proplist_gets(Ptr, *const c_char) -> *const c_char;
}

fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(Api::load).as_ref()
}

/// Whether there is a library to watch with at all.
pub fn available() -> bool {
    api().is_some()
}

// ---- the watch ------------------------------------------------------------------------------

/// What the callbacks work with.
struct Shared {
    api: &'static Api,
    commands: Sender,
    own: String,
    activity: Mutex<Activity>,
    /// One of the streams listed so far counts.
    found: AtomicBool,
    /// The connection is gone, or never came.
    lost: AtomicBool,
}

impl Shared {
    fn heard(&self, playing: bool) {
        let changed = self.activity.lock().unwrap_or_else(|e| e.into_inner()).set(playing, Instant::now());
        if changed {
            super::log(if playing { "another program plays sound" } else { "no other program plays sound" });
            self.commands.send(Command::Recheck);
        }
    }

    /// Ask for all playback streams; [`listed`] gets them.
    unsafe fn list(&self, context: Ptr, data: Ptr) {
        let operation = (self.api.pa_context_get_sink_input_info_list)(context, listed, data);
        if !operation.is_null() {
            (self.api.pa_operation_unref)(operation);
        }
    }
}

// The callbacks run on libpulse's thread; `data` is the `Shared` of the `Watch`, which outlives it.

unsafe extern "C" fn state_changed(context: Ptr, data: Ptr) {
    let shared = &*data.cast::<Shared>();
    match (shared.api.pa_context_get_state)(context) {
        READY => {
            let operation = (shared.api.pa_context_subscribe)(context, MASK_SINK_INPUT, null_mut(), null_mut());
            if !operation.is_null() {
                (shared.api.pa_operation_unref)(operation);
            }
            shared.list(context, data);
        }
        FAILED => {
            shared.lost.store(true, Ordering::Relaxed);
            shared.heard(false);
            // So that the rules try again later.
            shared.commands.send(Command::Recheck);
        }
        _ => {}
    }
}

unsafe extern "C" fn streams_changed(context: Ptr, _event: u32, _index: u32, data: Ptr) {
    (*data.cast::<Shared>()).list(context, data);
}

/// One stream of the list, or its end. Lists are answered one after the other.
unsafe extern "C" fn listed(_context: Ptr, info: *const SinkInput, end: c_int, data: Ptr) {
    let shared = &*data.cast::<Shared>();
    if end != 0 || info.is_null() {
        let found = shared.found.swap(false, Ordering::Relaxed);
        if end > 0 {
            shared.heard(found);
        }
        return;
    }
    let info = &*info;
    let property = |name: &CStr| {
        let value = (shared.api.pa_proplist_gets)(info.proplist, name.as_ptr());
        (!value.is_null()).then(|| CStr::from_ptr(value).to_string_lossy())
    };
    let (process, role) = (property(c"application.process.id"), property(c"media.role"));
    if counts(info.corked != 0, info.mute != 0, process.as_deref(), role.as_deref(), &shared.own) {
        shared.found.store(true, Ordering::Relaxed);
    }
}

/// Watches the playback streams until it is dropped.
pub struct Watch {
    mainloop: Ptr,
    context: Ptr,
    shared: Box<Shared>,
}

impl Watch {
    /// Sends [`Command::Recheck`] when the others start or stop. None without libpulse or when
    /// there is no server to try.
    pub fn start(commands: Sender) -> Option<Watch> {
        let api = api()?;
        let own = std::process::id().to_string();
        let shared = Box::new(Shared { api, commands, own, activity: Mutex::default(), found: AtomicBool::new(false), lost: AtomicBool::new(false) });
        // SAFETY: everything is set up before the mainloop thread starts; `Drop` takes it down
        // in the order libpulse asks for, whatever part of it succeeded.
        unsafe {
            let mainloop = (api.pa_threaded_mainloop_new)();
            if mainloop.is_null() {
                return None;
            }
            let context = (api.pa_context_new)((api.pa_threaded_mainloop_get_api)(mainloop), c"Windmill".as_ptr());
            if context.is_null() {
                (api.pa_threaded_mainloop_free)(mainloop);
                return None;
            }
            let watch = Watch { mainloop, context, shared };
            let data: Ptr = std::ptr::from_ref::<Shared>(&watch.shared).cast_mut().cast();
            (api.pa_context_set_state_callback)(context, Some(state_changed), data);
            (api.pa_context_set_subscribe_callback)(context, Some(streams_changed), data);
            let connected = (api.pa_context_connect)(context, null(), NO_AUTOSPAWN, null_mut()) >= 0;
            (connected && (api.pa_threaded_mainloop_start)(mainloop) >= 0).then_some(watch)
        }
    }

    pub fn hold(&self, now: Instant) -> Hold {
        self.shared.activity.lock().unwrap_or_else(|e| e.into_inner()).hold(now)
    }

    /// Whether a new watch is needed.
    pub fn lost(&self) -> bool {
        self.shared.lost.load(Ordering::Relaxed)
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        let api = self.shared.api;
        // SAFETY: after `stop` no callback runs on another thread; `shared` still lives.
        unsafe {
            (api.pa_threaded_mainloop_stop)(self.mainloop);
            (api.pa_context_set_state_callback)(self.context, None, null_mut());
            (api.pa_context_disconnect)(self.context);
            (api.pa_context_unref)(self.context);
            (api.pa_threaded_mainloop_free)(self.mainloop);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn which_streams_count() {
        assert!(counts(false, false, Some("2"), None, "1"));
        assert!(counts(false, false, None, Some("music"), "1"));
        assert!(!counts(true, false, Some("2"), None, "1"));
        assert!(!counts(false, true, Some("2"), None, "1"));
        assert!(!counts(false, false, Some("1"), None, "1"));
        assert!(!counts(false, false, Some("2"), Some("event"), "1"));
    }

    #[test]
    fn silence_lasts_a_little_past_the_last_stream() {
        let t = Instant::now();
        let mut a = Activity::default();
        assert!(!a.set(false, t));
        assert_eq!(a.hold(t), Hold::Free);
        assert!(a.set(true, t));
        let stop = t + Duration::from_secs(60);
        assert_eq!(a.hold(stop), Hold::Playing);
        assert!(a.set(false, stop));
        assert!(!a.set(false, stop + Duration::from_secs(1)));
        assert_eq!(a.hold(stop + Duration::from_secs(2)), Hold::Until(stop + RELEASE));
        assert_eq!(a.hold(stop + RELEASE), Hold::Free);
    }

    /// Needs a sound server, and no other program playing:
    /// `cargo test -p windmill-wallpaper live_watch -- --ignored --nocapture`.
    /// The stream it starts carries only zeros.
    #[test]
    #[ignore]
    fn live_watch() {
        let (commands, inbox) = super::super::control::channel().unwrap();
        let watch = Watch::start(commands).expect("libpulse and a server");
        let wait_for = |wanted: fn(Hold) -> bool| {
            let t = Instant::now();
            while !wanted(watch.hold(Instant::now())) {
                assert!(t.elapsed() < Duration::from_secs(10), "stuck at {:?}", watch.hold(Instant::now()));
                std::thread::sleep(Duration::from_millis(10));
            }
            println!("after {:?}: {:?}", t.elapsed(), watch.hold(Instant::now()));
        };
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(watch.hold(Instant::now()), Hold::Free, "something already plays");
        let mut player = std::process::Command::new("gst-launch-1.0").args(["-q", "audiotestsrc", "wave=silence", "!", "pulsesink"]).spawn().unwrap();
        wait_for(|h| h == Hold::Playing);
        assert!(!inbox.take().is_empty());
        player.kill().unwrap();
        player.wait().unwrap();
        wait_for(|h| matches!(h, Hold::Until(_)));
        wait_for(|h| h == Hold::Free);
        assert!(!watch.lost());
    }
}
