//! One playing file: `playbin3` with an `appsink` for the pictures.
//!
//! The appsink releases every picture at its time (the sound is the clock when there is sound,
//! else the system clock). Its callback keeps only the newest one and wakes the engine. The file
//! loops with segment seeks, so there is no gap at the end. A thread of its own sleeps on the
//! pipeline's bus: it asks for the next pass, notes errors and glides the volume. A paused
//! pipeline does nothing.

use std::ffi::{c_char, c_int, CStr, CString};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::gst::{self, Api, Ptr, Sample};
use crate::i18n::tr;
use crate::linux::wake::Waker;

/// `GstPlayFlags`: video, with sound also audio and software volume; `native-video` keeps
/// playbin from putting converters in front of our sink (they would copy the DMABufs).
const FLAGS_SILENT: &CStr = c"video+native-video";
const FLAGS_SOUND: &CStr = c"video+audio+soft-volume+native-video";

/// What may be uploaded when there is no DMABuf; `videoconvert` turns anything else into these.
const SYSTEM_CAPS: &str = "video/x-raw,format=(string){ NV12, I420, P010_10LE, I420_10LE, RGBA, RGBx }";

/// How long opening waits for the first picture before it carries on in the background.
const PREROLL: Duration = Duration::from_secs(5);

const MESSAGES: u32 = gst::MESSAGE_EOS
    | gst::MESSAGE_ERROR
    | gst::MESSAGE_CLOCK_LOST
    | gst::MESSAGE_APPLICATION
    | gst::MESSAGE_ELEMENT
    | gst::MESSAGE_SEGMENT_DONE
    | gst::MESSAGE_LATENCY
    | gst::MESSAGE_ASYNC_DONE;

/// The error for a file whose codec is not installed.
fn codec_missing(what: &str) -> String {
    format!(
        "{} ({what}). {}: sudo apt install gstreamer1.0-plugins-bad gstreamer1.0-libav intel-media-va-driver",
        tr("Codec fehlt", "Codec missing"),
        tr("Installieren mit", "Install it with")
    )
}

fn cannot_play(why: &str) -> String {
    format!("{}: {why}", tr("Video nicht abspielbar", "Cannot play the video"))
}

/// The media type in the text of a "missing-plugin" message when it is about pictures.
fn missing_video(structure: &str) -> Option<&str> {
    let at = structure.find("video/").or_else(|| structure.find("image/"))?;
    let rest = &structure[at..];
    let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || "/-+.".contains(c))).unwrap_or(rest.len());
    Some(&rest[..end])
}

/// The newest picture of a player.
#[derive(Default)]
struct Newest {
    /// Not taken yet.
    sample: Option<Sample>,
    /// Pictures so far (0 = none yet).
    serial: u64,
    arrived: Option<Instant>,
    error: Option<String>,
    /// The name of the video decoder.
    decoder: String,
}

/// What the player shares with GStreamer's threads.
struct Shared {
    api: &'static Api,
    waker: Waker,
    newest: Mutex<Newest>,
    quit: AtomicBool,
    playing: AtomicBool,
    /// Wanted volume 0..1 (f32 bits).
    volume: AtomicU32,
}

impl Shared {
    fn newest(&self) -> std::sync::MutexGuard<'_, Newest> {
        self.newest.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn picture(&self, sample: Option<Sample>) {
        let Some(sample) = sample else { return };
        let old;
        {
            let mut n = self.newest();
            n.serial += 1;
            n.arrived = Some(Instant::now());
            // An older picture nobody took goes back to the decoder (outside the lock).
            old = n.sample.replace(sample);
        }
        drop(old);
        self.waker.wake();
    }

    fn fail(&self, error: String) {
        let mut n = self.newest();
        n.error.get_or_insert(error);
        drop(n);
        self.waker.wake();
    }
}

// ---- callbacks on GStreamer's threads -----------------------------------------------------------

unsafe extern "C" fn new_preroll(sink: Ptr, data: Ptr) -> c_int {
    let shared = &*data.cast::<Shared>();
    shared.picture(Sample::new(shared.api, (shared.api.gst_app_sink_pull_preroll)(sink)));
    0 // GST_FLOW_OK
}

unsafe extern "C" fn new_sample(sink: Ptr, data: Ptr) -> c_int {
    let shared = &*data.cast::<Shared>();
    shared.picture(Sample::new(shared.api, (shared.api.gst_app_sink_pull_sample)(sink)));
    0
}

/// Without this answer a decoder gives no DMABufs: we take buffers with their own strides and
/// offsets (`GstVideoMeta`).
unsafe extern "C" fn propose_allocation(_sink: Ptr, query: Ptr, data: Ptr) -> c_int {
    let api = (*data.cast::<Shared>()).api;
    (api.gst_query_add_allocation_meta)(query, (api.gst_video_meta_api_get_type)(), null_mut());
    1
}

unsafe extern "C" fn release_shared(data: Ptr) {
    drop(Arc::from_raw(data.cast_const().cast::<Shared>()));
}

unsafe extern "C" fn element_setup(_playbin: Ptr, element: Ptr, data: Ptr) {
    let shared = &*data.cast::<Shared>();
    let api = shared.api;
    let factory = (api.gst_element_get_factory)(element);
    if factory.is_null() {
        return;
    }
    let class = gst::text((api.gst_element_factory_get_metadata)(factory, c"klass".as_ptr()));
    if class.contains("Decoder") && class.contains("Video") {
        let name = api.take_text((api.gst_object_get_name)(factory));
        shared.newest().decoder = name;
    }
}

// ---- the bus -----------------------------------------------------------------------------------

/// What follows the pipeline's messages.
struct Watcher {
    pipeline: Ptr,
    bus: Ptr,
    shared: Arc<Shared>,
    /// The `volume` element of the sound.
    volume: Option<Ptr>,
    /// The first segment seek was made.
    seeked: bool,
    /// Prerolled again after it.
    ready: bool,
    /// Segment seeks work; else the end of the stream seeks back.
    segments: bool,
    gain: f32,
}

// SAFETY: GStreamer's elements and bus are thread safe; the pointers live until the player,
// which joins this thread first, is dropped.
unsafe impl Send for Watcher {}

impl Watcher {
    /// Take the next message, waiting at most `timeout` nanoseconds.
    fn next(&mut self, timeout: u64) {
        let api = self.shared.api;
        // SAFETY: a live bus.
        let message = unsafe { (api.gst_bus_timed_pop_filtered)(self.bus, timeout, MESSAGES) };
        if message.is_null() {
            return;
        }
        match api.message_kind(message) {
            gst::MESSAGE_ASYNC_DONE if !self.seeked => {
                self.seeked = true;
                self.segments = api.seek(self.pipeline, gst::SEEK_FLUSH | gst::SEEK_SEGMENT, 0);
                // Not seekable: play it once and then try from the start again.
                self.ready = !self.segments;
            }
            gst::MESSAGE_ASYNC_DONE => self.ready = true,
            // The next pass is appended to this one: no gap.
            gst::MESSAGE_SEGMENT_DONE => {
                if !api.seek(self.pipeline, gst::SEEK_SEGMENT, 0) {
                    self.segments = false;
                    api.seek(self.pipeline, gst::SEEK_FLUSH, 0);
                }
            }
            gst::MESSAGE_EOS => {
                let flags = if self.segments { gst::SEEK_FLUSH | gst::SEEK_SEGMENT } else { gst::SEEK_FLUSH };
                if !api.seek(self.pipeline, flags, 0) {
                    self.shared.fail(cannot_play(tr("kann nicht von vorn beginnen", "cannot start again")));
                }
            }
            gst::MESSAGE_ERROR => {
                let (mut error, mut debug) = (null_mut(), null_mut::<std::ffi::c_void>());
                // SAFETY: an error message; both results are ours to free.
                unsafe {
                    (api.gst_message_parse_error)(message, &mut error, &mut debug);
                    (api.g_free)(debug);
                }
                self.shared.fail(cannot_play(&api.take_error(error)));
            }
            gst::MESSAGE_ELEMENT => {
                // SAFETY: the structure belongs to the message.
                let (name, all) = unsafe {
                    let s = (api.gst_message_get_structure)(message);
                    if s.is_null() {
                        (String::new(), String::new())
                    } else {
                        (gst::text((api.gst_structure_get_name)(s)), api.take_text((api.gst_structure_to_string)(s)))
                    }
                };
                // A missing sound decoder only costs the sound; a missing picture one all.
                if name == "missing-plugin" && self.shared.newest().serial == 0 {
                    if let Some(kind) = missing_video(&all) {
                        self.shared.fail(codec_missing(kind));
                    }
                }
            }
            gst::MESSAGE_CLOCK_LOST if self.shared.playing.load(Ordering::Relaxed) => {
                // SAFETY: a live pipeline. Pausing and playing picks a new clock.
                unsafe {
                    (api.gst_element_set_state)(self.pipeline, gst::STATE_PAUSED);
                    (api.gst_element_set_state)(self.pipeline, gst::STATE_PLAYING);
                }
            }
            gst::MESSAGE_LATENCY => {
                // SAFETY: a pipeline is a bin.
                unsafe { (api.gst_bin_recalculate_latency)(self.pipeline) };
            }
            _ => {}
        }
        // SAFETY: our reference.
        unsafe { (api.gst_mini_object_unref)(message) };
    }

    /// Move the volume towards the wanted one: all the way in 250 ms, and heard with the same
    /// curve as on Windows (squared). True while on the way.
    fn glide(&mut self, passed: Duration) -> bool {
        let Some(element) = self.volume else { return false };
        let target = f32::from_bits(self.shared.volume.load(Ordering::Relaxed));
        if self.gain == target {
            return false;
        }
        self.gain = glide(self.gain, target, passed);
        let level = f64::from(self.gain * self.gain);
        // SAFETY: a live element; `volume` is a double; the list ends with NULL.
        unsafe { (self.shared.api.g_object_set)(element, c"volume".as_ptr(), level, null::<c_char>()) };
        self.gain != target
    }

    fn run(mut self) {
        let mut last = Instant::now();
        let mut gliding = self.glide(Duration::ZERO);
        while !self.shared.quit.load(Ordering::Acquire) {
            // Sleeps until a message, or a step of the volume away.
            self.next(if gliding { 10_000_000 } else { gst::CLOCK_TIME_NONE });
            let now = Instant::now();
            // After a long sleep the glide starts with a small step.
            gliding = self.glide(if gliding { now - last } else { Duration::from_millis(10) });
            last = now;
        }
    }
}

fn glide(gain: f32, target: f32, passed: Duration) -> f32 {
    let step = passed.as_secs_f32() / 0.25;
    gain + (target - gain).clamp(-step, step)
}

// ---- the player ---------------------------------------------------------------------------------

pub struct Player {
    api: &'static Api,
    pipeline: Ptr,
    bus: Ptr,
    shared: Arc<Shared>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Player {
    /// Open `path`, paused on its first picture. `dmabuf` lists the `drm-format`s the GPU can
    /// import (empty: pictures in system memory only).
    pub fn open(path: &Path, sound: bool, dmabuf: &[String], waker: Waker) -> Result<Player, String> {
        let api = gst::api()?;
        let missing = |what: &str| cannot_play(&format!("{what} {}: sudo apt install gstreamer1.0-plugins-base gstreamer1.0-plugins-good", tr("fehlt", "is missing")));
        let pipeline = api.element(c"playbin3").ok_or_else(|| missing("playbin3"))?;
        // SAFETY: a live pipeline.
        let bus = unsafe { (api.gst_element_get_bus)(pipeline) };
        let shared = Arc::new(Shared { api, waker, newest: Mutex::new(Newest::default()), quit: AtomicBool::new(false), playing: AtomicBool::new(false), volume: AtomicU32::new(0) });
        // From here on dropping the player cleans up.
        let mut player = Player { api, pipeline, bus, shared: shared.clone(), thread: None };

        let sink = api.element(c"appsink").ok_or_else(|| missing("appsink"))?;
        let convert = api.element(c"videoconvert").ok_or_else(|| missing("videoconvert"))?;
        // SAFETY: new elements, handed to the bin and the pipeline, which own them.
        let video = unsafe {
            let bin = (api.gst_bin_new)(c"windmill-video".as_ptr());
            (api.gst_bin_add)(bin, convert);
            (api.gst_bin_add)(bin, sink);
            (api.gst_element_link)(convert, sink);
            let pad = (api.gst_element_get_static_pad)(convert, c"sink".as_ptr());
            (api.gst_element_add_pad)(bin, (api.gst_ghost_pad_new)(c"sink".as_ptr(), pad));
            (api.gst_object_unref)(pad);
            bin
        };

        let mut caps = String::new();
        // `DMA_DRM` caps exist since GStreamer 1.24, as does the allocation callback.
        if !dmabuf.is_empty() && api.minor >= 24 {
            caps = format!("video/x-raw(memory:DMABuf),format=(string)DMA_DRM,drm-format=(string){{ {} }}; ", dmabuf.join(", "));
        }
        caps.push_str(SYSTEM_CAPS);
        let caps = CString::new(caps).map_err(|e| cannot_play(&e.to_string()))?;
        api.set(sink, c"caps", &caps);
        // The newest picture only, at its time; a decoder that falls behind skips.
        for (name, value) in [(c"sync", c"true"), (c"max-buffers", c"1"), (c"drop", c"true"), (c"enable-last-sample", c"false"), (c"qos", c"true"), (c"max-lateness", c"30000000")] {
            api.set(sink, name, value);
        }
        let callbacks = gst::AppSinkCallbacks { eos: None, new_preroll: Some(new_preroll), new_sample: Some(new_sample), new_event: None, propose_allocation: Some(propose_allocation), reserved: [0; 2] };
        // SAFETY: the callbacks are copied; each registration holds its own reference to
        // `shared`, released by the notify function when the object goes away.
        unsafe {
            (api.gst_app_sink_set_callbacks)(sink, &callbacks, Arc::into_raw(shared.clone()).cast_mut().cast(), release_shared);
            let handler: unsafe extern "C" fn(Ptr, Ptr, Ptr) = element_setup;
            let release: unsafe extern "C" fn(Ptr) = release_shared;
            (api.g_signal_connect_data)(pipeline, c"element-setup".as_ptr(), handler as Ptr, Arc::into_raw(shared.clone()).cast_mut().cast(), release as Ptr, 0);
        }

        api.set(pipeline, c"flags", if sound { FLAGS_SOUND } else { FLAGS_SILENT });
        api.set_element(pipeline, c"video-sink", video);
        let mut volume = None;
        if sound {
            if let Some(v) = api.element(c"volume") {
                // Silent until the engine says how loud.
                api.set(v, c"volume", c"0");
                api.set_element(pipeline, c"audio-filter", v);
                volume = Some(v);
            }
        }
        let name = CString::new(path.as_os_str().as_bytes()).map_err(|e| cannot_play(&e.to_string()))?;
        let mut error = null_mut();
        // SAFETY: a NUL-terminated absolute or relative file name.
        let uri = unsafe { (api.gst_filename_to_uri)(name.as_ptr(), &mut error) };
        if uri.is_null() {
            return Err(cannot_play(&api.take_error(error)));
        }
        let uri = CString::new(api.take_text(uri)).map_err(|e| cannot_play(&e.to_string()))?;
        api.set(pipeline, c"uri", &uri);

        let mut watcher = Watcher { pipeline, bus, shared: shared.clone(), volume, seeked: false, ready: false, segments: false, gain: 0.0 };
        // SAFETY: a live pipeline.
        if unsafe { (api.gst_element_set_state)(pipeline, gst::STATE_PAUSED) } == gst::STATE_CHANGE_FAILURE {
            // The bus says why.
            watcher.next(200_000_000);
            return Err(player.error().unwrap_or_else(|| cannot_play("GStreamer")));
        }
        let deadline = Instant::now() + PREROLL;
        loop {
            if let Some(e) = player.error() {
                return Err(e);
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if watcher.ready && player.serial() > 0 || left.is_zero() {
                break;
            }
            if watcher.ready {
                // Prerolled, but no picture: nothing to show in this file.
                return Err(cannot_play(tr("kein Bild darin", "no picture in it")));
            }
            watcher.next(left.as_nanos() as u64);
        }
        player.thread = Some(std::thread::Builder::new().name("video-bus".into()).spawn(move || watcher.run()).map_err(|e| cannot_play(&e.to_string()))?);
        Ok(player)
    }

    pub fn set_playing(&mut self, on: bool) {
        if self.shared.playing.swap(on, Ordering::Relaxed) != on {
            // SAFETY: a live pipeline.
            unsafe { (self.api.gst_element_set_state)(self.pipeline, if on { gst::STATE_PLAYING } else { gst::STATE_PAUSED }) };
        }
    }

    /// Volume 0..1 (of a player opened with sound).
    pub fn set_volume(&mut self, volume: f32) {
        let new = volume.clamp(0.0, 1.0).to_bits();
        if self.shared.volume.swap(new, Ordering::Relaxed) != new {
            self.poke();
        }
    }

    /// Wake the bus thread.
    fn poke(&self) {
        // SAFETY: the bus takes ownership of the message and its structure.
        unsafe {
            let message = (self.api.gst_message_new_application)(null_mut(), (self.api.gst_structure_new_empty)(c"windmill".as_ptr()));
            (self.api.gst_bus_post)(self.bus, message);
        }
    }

    /// Pictures so far and when the newest one arrived.
    pub fn latest(&self) -> (u64, Option<Instant>) {
        let n = self.shared.newest();
        (n.serial, n.arrived)
    }

    pub fn serial(&self) -> u64 {
        self.latest().0
    }

    /// The newest picture, once.
    pub fn take(&self) -> Option<Sample> {
        self.shared.newest().sample.take()
    }

    /// The first thing that went wrong.
    pub fn error(&self) -> Option<String> {
        self.shared.newest().error.clone()
    }

    pub fn decoder(&self) -> String {
        self.shared.newest().decoder.clone()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        if let Some(thread) = self.thread.take() {
            self.shared.quit.store(true, Ordering::Release);
            // Before the pipeline stops: its bus drops messages then.
            self.poke();
            let _ = thread.join();
        }
        // SAFETY: stopping joins GStreamer's streaming threads; then our references go.
        unsafe {
            (self.api.gst_element_set_state)(self.pipeline, gst::STATE_NULL);
        }
        let last = self.shared.newest().sample.take();
        drop(last);
        // SAFETY: as above.
        unsafe {
            (self.api.gst_object_unref)(self.bus);
            (self.api.gst_object_unref)(self.pipeline);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_missing_picture_decoder_is_fatal() {
        let h264 = "missing-plugin, type=(string)decoder, detail=(GstCaps)\"video/x-h264\\,\\ level\\=\\(string\\)4\", name=(string)\"H.264\";";
        assert_eq!(missing_video(h264), Some("video/x-h264"));
        assert_eq!(missing_video("missing-plugin, type=(string)decoder, detail=(GstCaps)\"audio/mpeg\";"), None);
        let message = codec_missing("video/x-h265");
        assert!(message.contains("video/x-h265") && message.contains("sudo apt install gstreamer1.0-plugins-bad gstreamer1.0-libav intel-media-va-driver"));
    }

    #[test]
    fn the_volume_glides_in_a_quarter_second() {
        let ms = Duration::from_millis;
        assert_eq!(glide(0.0, 1.0, ms(125)), 0.5);
        assert_eq!(glide(0.5, 1.0, ms(250)), 1.0);
        assert_eq!(glide(1.0, 0.0, ms(500)), 0.0);
        assert_eq!(glide(0.3, 0.3, ms(10)), 0.3);
    }

    /// Plays `WINDMILL_TEST_VIDEO` over several passes: no gap at the end of the file, nothing
    /// while paused, and it goes on where it was. Needs the codec; run with `--ignored`.
    #[test]
    #[ignore]
    fn loops_without_a_gap_and_pauses() {
        let Ok(file) = std::env::var("WINDMILL_TEST_VIDEO") else { return };
        let begin = Instant::now();
        let mut p = Player::open(Path::new(&file), false, &[], Waker::new().unwrap()).unwrap();
        eprintln!("opened in {:?}, decoder {}", begin.elapsed(), p.decoder());
        let watch = |p: &Player, time: Duration| {
            let (start, first) = (Instant::now(), p.serial());
            let (mut last, mut at, mut gap) = (first, start, Duration::ZERO);
            while start.elapsed() < time {
                std::thread::sleep(Duration::from_millis(2));
                drop(p.take());
                if p.serial() != last {
                    if last != first {
                        gap = gap.max(at.elapsed());
                    }
                    (last, at) = (p.serial(), Instant::now());
                }
            }
            (last - first, gap)
        };
        p.set_playing(true);
        let (pictures, gap) = watch(&p, Duration::from_secs(10));
        eprintln!("{pictures} pictures in 10 s, longest gap {gap:?}, error {:?}", p.error());
        assert!(p.error().is_none() && pictures > 200 && gap < Duration::from_millis(120));
        p.set_playing(false);
        std::thread::sleep(Duration::from_millis(200));
        assert!(watch(&p, Duration::from_secs(1)).0 == 0, "pictures while paused");
        p.set_playing(true);
        let (pictures, _) = watch(&p, Duration::from_secs(1));
        eprintln!("{pictures} pictures in the second after resuming");
        assert!((15..=70).contains(&pictures));
    }
}
