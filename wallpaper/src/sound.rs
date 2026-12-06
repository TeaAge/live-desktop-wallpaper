//! Sound, all optional: a small mixer on WASAPI (shared mode) for the windmill's notes and the
//! sound of videos our own decoders play, the check whether another program is playing
//! something, and loopback capture of what the PC plays for audio-reactive scenes.
//!
//! The mixer thread only keeps the audio device open while there is something to play, so a
//! silent wallpaper costs nothing.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windmill_core::{render_note, Instrument};

use crate::com::{check, dll_fn, guid, Com};
use crate::vcall;
use crate::win32::*;

pub const RATE: u32 = 48_000;

const CLSID_MM_DEVICE_ENUMERATOR: GUID = guid(0xbcde0395, 0xe52f, 0x467c, [0x8e, 0x3d, 0xc4, 0x57, 0x92, 0x91, 0x69, 0x2e]);
const IID_IMM_DEVICE_ENUMERATOR: GUID = guid(0xa95664d2, 0x9614, 0x4f35, [0xa7, 0x46, 0xde, 0x8d, 0xb6, 0x36, 0x17, 0xe6]);
const IID_IAUDIO_CLIENT: GUID = guid(0x1cb9ad4c, 0xdbfa, 0x4c32, [0xb1, 0x78, 0xc2, 0xf5, 0x68, 0xa7, 0x03, 0xb2]);
const IID_IAUDIO_RENDER_CLIENT: GUID = guid(0xf294acfc, 0x3146, 0x4483, [0xa7, 0xbf, 0xad, 0xdc, 0xa7, 0xc2, 0x60, 0xe2]);
const IID_IAUDIO_CAPTURE_CLIENT: GUID = guid(0xc8adbd64, 0xe71e, 0x48a0, [0xa4, 0xde, 0x18, 0x5c, 0x39, 0x5c, 0xd3, 0x17]);
const IID_IAUDIO_SESSION_MANAGER2: GUID = guid(0x77aa99a0, 0x1bd6, 0x484f, [0x8b, 0xc7, 0x2c, 0x65, 0x4c, 0x9a, 0x9b, 0x6f]);
const IID_IAUDIO_SESSION_CONTROL2: GUID = guid(0xbfb7ff88, 0x7239, 0x4fc9, [0x8f, 0xa2, 0x07, 0xc9, 0x50, 0xbe, 0x9c, 0x6d]);

const MF_MT_MAJOR_TYPE: GUID = guid(0x48eba18e, 0xf8c9, 0x4687, [0xbf, 0x11, 0x0a, 0x74, 0xc9, 0xf9, 0x6a, 0x8f]);
const MF_MT_SUBTYPE: GUID = guid(0xf7e34c9a, 0x42e8, 0x4714, [0xb7, 0x4b, 0xcb, 0x29, 0xd7, 0x2c, 0x35, 0xe5]);
const MF_MT_AUDIO_NUM_CHANNELS: GUID = guid(0x37e48bf5, 0x645e, 0x4c5b, [0x89, 0xde, 0xad, 0xa9, 0xe2, 0x9b, 0x69, 0x6a]);
const MF_MT_AUDIO_SAMPLES_PER_SECOND: GUID = guid(0x5faeeae7, 0x0290, 0x4c31, [0x9e, 0x8a, 0xc5, 0x34, 0xf6, 0x8d, 0x9d, 0xba]);
const MF_MEDIA_TYPE_AUDIO: GUID = guid(0x73647561, 0x0000, 0x0010, [0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71]);
const MF_AUDIO_FORMAT_FLOAT: GUID = guid(0x00000003, 0x0000, 0x0010, [0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71]);
const SOURCE_READER_ALL_STREAMS: u32 = 0xFFFF_FFFE;
const SOURCE_READER_FIRST_AUDIO: u32 = 0xFFFF_FFFD;

const AUDCLNT_E_DEVICE_INVALIDATED: i32 = 0x8889_0004u32 as i32;

#[repr(C)]
struct WaveFormat {
    tag: u16,
    channels: u16,
    rate: u32,
    bytes_per_sec: u32,
    block_align: u16,
    bits: u16,
    extra: u16,
}

const OUR_FORMAT: WaveFormat = WaveFormat { tag: 3, channels: 2, rate: RATE, bytes_per_sec: RATE * 8, block_align: 8, bits: 32, extra: 0 };

unsafe fn device_enumerator() -> Result<Com, String> {
    let mut en = Com::null();
    check(CoCreateInstance(&CLSID_MM_DEVICE_ENUMERATOR, std::ptr::null_mut(), 0x17, &IID_IMM_DEVICE_ENUMERATOR, &mut en.0), "Audio endpoint enumerator")?;
    Ok(en)
}

/// The default render device.
unsafe fn default_device() -> Result<Com, String> {
    let en = device_enumerator()?;
    let mut dev = Com::null();
    check(vcall!(en, 4, fn(u32, u32, *mut *mut c_void) -> i32, 0, 0, &mut dev.0), "Standard-Audiogerät")?;
    Ok(dev)
}

unsafe fn activate(dev: &Com, iid: &GUID) -> Result<Com, String> {
    let mut out = Com::null();
    check(vcall!(dev, 3, fn(*const GUID, u32, *const c_void, *mut *mut c_void) -> i32, iid, 0x17, std::ptr::null(), &mut out.0), "Activate")?;
    Ok(out)
}

// ---- mixer ------------------------------------------------------------------------------------

struct Voice {
    samples: Arc<Vec<f32>>,
    pos: usize,
    delay: usize,
    gl: f32,
    gr: f32,
}

/// Interleaved stereo PCM at [`RATE`] that a producer (a video's audio track) fills.
pub struct Stream {
    buf: Mutex<VecDeque<f32>>,
    pub playing: AtomicBool,
    gone: AtomicBool,
    /// Frames the mixer has played (the audio clock).
    played: std::sync::atomic::AtomicU64,
    wake: HANDLE,
}

unsafe impl Send for Stream {}
unsafe impl Sync for Stream {}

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
        // Empty -> non-empty for a stream that is meant to play: the output thread may be
        // asleep without a device (it looks again only on a wake, or after 500 ms).
        if first && self.wake != 0 && self.playing.load(Ordering::Relaxed) {
            unsafe { SetEvent(self.wake) };
        }
    }
}

#[derive(Default)]
struct Mixer {
    voices: Vec<Voice>,
    streams: Vec<Arc<Stream>>,
}

impl Mixer {
    fn has_content(&self) -> bool {
        !self.voices.is_empty() || self.streams.iter().any(|s| s.playing.load(Ordering::Relaxed) && s.buf.lock().is_ok_and(|b| !b.is_empty()))
    }

    fn mix(&mut self, out: &mut [f32]) {
        out.fill(0.0);
        let frames = out.len() / 2;
        for v in &mut self.voices {
            let mut i = 0;
            if v.delay > 0 {
                let skip = v.delay.min(frames);
                v.delay -= skip;
                i = skip;
            }
            while i < frames && v.pos < v.samples.len() {
                let s = v.samples[v.pos];
                out[2 * i] += s * v.gl;
                out[2 * i + 1] += s * v.gr;
                v.pos += 1;
                i += 1;
            }
        }
        self.voices.retain(|v| v.pos < v.samples.len());
        self.streams.retain(|s| !s.gone.load(Ordering::Relaxed));
        for s in &self.streams {
            if !s.playing.load(Ordering::Relaxed) {
                continue;
            }
            if let Ok(mut b) = s.buf.lock() {
                let n = b.len().min(frames * 2);
                for (o, x) in out.iter_mut().zip(b.drain(..n)) {
                    *o += x;
                }
                s.played.fetch_add((n / 2) as u64, Ordering::Relaxed);
            }
        }
    }
}

struct Shared {
    mixer: Mutex<Mixer>,
    /// Target master volume (f32 bits); the thread glides towards it.
    volume: AtomicU32,
    wake: HANDLE,
    quit: AtomicBool,
}

unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}

/// The wallpaper's sound output. Created when sound is switched on.
pub struct SoundOut {
    shared: Arc<Shared>,
    notes: RefCell<HashMap<(u32, u32), Arc<Vec<f32>>>>,
    thread: Option<JoinHandle<()>>,
}

impl SoundOut {
    pub fn new(volume: f32) -> Self {
        let wake = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
        let shared = Arc::new(Shared { mixer: Mutex::new(Mixer::default()), volume: AtomicU32::new(volume.to_bits()), wake, quit: AtomicBool::new(false) });
        let s = shared.clone();
        let thread = std::thread::Builder::new().name("ton".into()).spawn(move || unsafe { render_thread(&s) }).ok();
        SoundOut { shared, notes: RefCell::new(HashMap::new()), thread }
    }

    /// Master volume 0..1 (also used to fade out when conditions mute the sound).
    pub fn set_volume(&self, v: f32) {
        self.shared.volume.store(v.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    pub fn volume(&self) -> f32 {
        f32::from_bits(self.shared.volume.load(Ordering::Relaxed))
    }

    /// Play one windmill note `delay` seconds from now; `pan` -1..1.
    pub fn note(&self, instrument: Instrument, note: u32, pan: f32, delay: f32, gain: f32) {
        if self.volume() <= 0.0 {
            return;
        }
        let key = (instrument as u32, note);
        let samples = self
            .notes
            .borrow_mut()
            .entry(key)
            .or_insert_with(|| {
                let mut v = Vec::new();
                render_note(instrument, note, RATE as f64, &mut v);
                Arc::new(v)
            })
            .clone();
        let a = (pan.clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4;
        if let Ok(mut m) = self.shared.mixer.lock() {
            if m.voices.len() < 48 {
                m.voices.push(Voice { samples, pos: 0, delay: (delay.max(0.0) * RATE as f32) as usize, gl: gain * a.cos(), gr: gain * a.sin() });
            }
        }
        unsafe { SetEvent(self.shared.wake) };
    }

    pub fn add_stream(&self) -> Arc<Stream> {
        let s = Arc::new(Stream {
            buf: Mutex::new(VecDeque::new()),
            playing: AtomicBool::new(true),
            gone: AtomicBool::new(false),
            played: std::sync::atomic::AtomicU64::new(0),
            wake: self.shared.wake,
        });
        if let Ok(mut m) = self.shared.mixer.lock() {
            m.streams.push(s.clone());
        }
        unsafe { SetEvent(self.shared.wake) };
        s
    }
}

impl Drop for SoundOut {
    fn drop(&mut self) {
        self.shared.quit.store(true, Ordering::Relaxed);
        unsafe { SetEvent(self.shared.wake) };
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        unsafe { CloseHandle(self.shared.wake) };
    }
}

struct Output {
    client: Com,
    render: Com,
    event: HANDLE,
    frames: u32,
}

impl Output {
    unsafe fn open() -> Result<Self, String> {
        let dev = default_device()?;
        let client = activate(&dev, &IID_IAUDIO_CLIENT)?;
        // Event driven, our float format converted by Windows if the device differs.
        let flags = 0x0004_0000 | 0x8000_0000 | 0x0800_0000;
        check(vcall!(client, 3, fn(u32, u32, i64, i64, *const WaveFormat, *const GUID) -> i32, 0, flags, 400_000, 0, &OUR_FORMAT, std::ptr::null()), "IAudioClient::Initialize")?;
        let event = CreateEventW(std::ptr::null(), 0, 0, std::ptr::null());
        vcall!(client, 13, fn(HANDLE) -> i32, event);
        let mut frames = 0u32;
        vcall!(client, 4, fn(*mut u32) -> i32, &mut frames);
        let mut render = Com::null();
        check(vcall!(client, 14, fn(*const GUID, *mut *mut c_void) -> i32, &IID_IAUDIO_RENDER_CLIENT, &mut render.0), "IAudioRenderClient")?;
        check(vcall!(client, 10, fn() -> i32), "Audio Start")?;
        Ok(Output { client, render, event, frames })
    }

    /// Fill what the device can take. Err when the device went away.
    unsafe fn fill(&self, shared: &Shared, gain: &mut f32, scratch: &mut Vec<f32>) -> Result<(), i32> {
        let mut padding = 0u32;
        let hr = vcall!(self.client, 6, fn(*mut u32) -> i32, &mut padding);
        if hr < 0 {
            return Err(hr);
        }
        let n = self.frames.saturating_sub(padding);
        if n == 0 {
            return Ok(());
        }
        let mut data: *mut f32 = std::ptr::null_mut();
        let hr = vcall!(self.render, 3, fn(u32, *mut *mut f32) -> i32, n, &mut data);
        if hr < 0 {
            return Err(hr);
        }
        scratch.resize(n as usize * 2, 0.0);
        if let Ok(mut m) = shared.mixer.lock() {
            m.mix(scratch);
        }
        let target = f32::from_bits(shared.volume.load(Ordering::Relaxed));
        let step = 1.0 / (RATE as f32 * 0.25); // full fade in 250 ms
        for f in scratch.chunks_exact_mut(2) {
            *gain += (target - *gain).clamp(-step, step);
            let g = *gain * *gain; // perceptual curve
            f[0] = soft_clip(f[0] * g);
            f[1] = soft_clip(f[1] * g);
        }
        std::ptr::copy_nonoverlapping(scratch.as_ptr(), data, scratch.len());
        vcall!(self.render, 4, fn(u32, u32) -> i32, n, 0);
        Ok(())
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        unsafe {
            vcall!(self.client, 11, fn() -> i32);
            CloseHandle(self.event);
        }
    }
}

fn soft_clip(x: f32) -> f32 {
    if x.abs() <= 0.8 {
        x
    } else {
        x.signum() * (0.8 + 0.2 * ((x.abs() - 0.8) / 0.2).tanh())
    }
}

unsafe fn render_thread(shared: &Shared) {
    CoInitializeEx(std::ptr::null_mut(), 0);
    let mut out: Option<Output> = None;
    let mut idle_since: Option<Instant> = None;
    let mut gain = 0.0f32;
    let mut scratch = Vec::new();
    let mut retry_at = Instant::now();
    while !shared.quit.load(Ordering::Relaxed) {
        let busy = shared.mixer.lock().is_ok_and(|m| m.has_content());
        match &out {
            None => {
                if busy && Instant::now() >= retry_at {
                    match Output::open() {
                        Ok(o) => {
                            crate::app::log(&format!("Ton: Ausgabe geöffnet ({} Bilder Puffer)", o.frames));
                            gain = 0.0;
                            out = Some(o);
                            idle_since = None;
                        }
                        Err(e) => {
                            crate::app::log(&format!("Ton: Ausgabe nicht verfügbar: {e}"));
                            retry_at = Instant::now() + Duration::from_secs(5);
                        }
                    }
                } else {
                    WaitForSingleObject(shared.wake, 500);
                }
            }
            Some(o) => {
                WaitForSingleObject(o.event, 100);
                if let Err(hr) = o.fill(shared, &mut gain, &mut scratch) {
                    // Headphones unplugged, default device changed: open the new one.
                    let _ = hr == AUDCLNT_E_DEVICE_INVALIDATED;
                    out = None;
                    retry_at = Instant::now() + Duration::from_millis(500);
                    continue;
                }
                if busy {
                    idle_since = None;
                } else if idle_since.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(2) {
                    crate::app::log("Ton: Ausgabe geschlossen (nichts zu spielen)");
                    out = None; // let the audio engine rest
                }
            }
        }
    }
    drop(out);
    CoUninitialize();
}

// ---- audio of a video file (for our own decoders) --------------------------------------------

type MfStartup = unsafe extern "system" fn(u32, u32) -> i32;
type MfCreateSourceReaderFromUrl = unsafe extern "system" fn(*const u16, *mut c_void, *mut *mut c_void) -> i32;
type MfCreateMediaType = unsafe extern "system" fn(*mut *mut c_void) -> i32;

/// Decodes a file's first audio track (looped) into a mixer stream on its own thread.
pub struct AudioTrack {
    stream: Arc<Stream>,
    quit: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl AudioTrack {
    pub fn open(path: &Path, sound: &SoundOut) -> AudioTrack {
        let stream = sound.add_stream();
        stream.playing.store(false, Ordering::Relaxed);
        let quit = Arc::new(AtomicBool::new(false));
        let (s, q, p) = (stream.clone(), quit.clone(), path.to_path_buf());
        let thread = std::thread::Builder::new().name("videoton".into()).spawn(move || unsafe { decode_thread(&p, &s, &q) }).ok();
        AudioTrack { stream, quit, thread }
    }

    pub fn set_playing(&self, on: bool) {
        self.stream.playing.store(on, Ordering::Relaxed);
        if on {
            unsafe { SetEvent(self.stream.wake) };
        }
    }

    /// Seconds of this track played so far (counting loops), once sound is coming out.
    pub fn played_seconds(&self) -> Option<f64> {
        let n = self.stream.played.load(Ordering::Relaxed);
        (n > 0).then(|| n as f64 / RATE as f64)
    }
}

impl Drop for AudioTrack {
    fn drop(&mut self) {
        self.quit.store(true, Ordering::Relaxed);
        self.stream.gone.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

unsafe fn decode_thread(path: &Path, stream: &Stream, quit: &AtomicBool) {
    CoInitializeEx(std::ptr::null_mut(), 0);
    let r = (|| -> Result<(), String> {
        let startup: MfStartup = dll_fn("mfplat.dll", b"MFStartup\0")?;
        startup(0x0002_0070, 0);
        let create: MfCreateSourceReaderFromUrl = dll_fn("mfreadwrite.dll", b"MFCreateSourceReaderFromURL\0")?;
        let media_type: MfCreateMediaType = dll_fn("mfplat.dll", b"MFCreateMediaType\0")?;
        let mut reader = Com::null();
        check(create(wide(&path.display().to_string()).as_ptr(), std::ptr::null_mut(), &mut reader.0), "SourceReader")?;
        vcall!(reader, 4, fn(u32, BOOL) -> i32, SOURCE_READER_ALL_STREAMS, 0);
        // MF_E_INVALIDSTREAMNUMBER: the video simply has no sound, nothing went wrong.
        let hr = vcall!(reader, 4, fn(u32, BOOL) -> i32, SOURCE_READER_FIRST_AUDIO, 1);
        if hr == 0xC00D_36B3_u32 as i32 {
            return Err("das Video hat keine Tonspur".into());
        }
        check(hr, "Tonspur wählen")?;
        let mut mt = Com::null();
        check(media_type(&mut mt.0), "MFCreateMediaType")?;
        vcall!(mt, 24, fn(*const GUID, *const GUID) -> i32, &MF_MT_MAJOR_TYPE, &MF_MEDIA_TYPE_AUDIO);
        vcall!(mt, 24, fn(*const GUID, *const GUID) -> i32, &MF_MT_SUBTYPE, &MF_AUDIO_FORMAT_FLOAT);
        vcall!(mt, 21, fn(*const GUID, u32) -> i32, &MF_MT_AUDIO_NUM_CHANNELS, 2);
        vcall!(mt, 21, fn(*const GUID, u32) -> i32, &MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE);
        check(vcall!(reader, 7, fn(u32, *const c_void, *mut c_void) -> i32, SOURCE_READER_FIRST_AUDIO, std::ptr::null(), mt.0), "Tonformat")?;
        crate::app::log(&format!("Videoton: Tonspur von {} wird dekodiert", path.display()));
        let mut floats: Vec<f32> = Vec::new();
        while !quit.load(Ordering::Relaxed) {
            if stream.buffered_seconds() > 0.5 {
                std::thread::sleep(Duration::from_millis(30));
                continue;
            }
            let (mut index, mut flags, mut ts) = (0u32, 0u32, 0i64);
            let mut sample = Com::null();
            let hr = vcall!(reader, 9, fn(u32, u32, *mut u32, *mut u32, *mut i64, *mut *mut c_void) -> i32, SOURCE_READER_FIRST_AUDIO, 0, &mut index, &mut flags, &mut ts, &mut sample.0);
            if hr < 0 {
                break;
            }
            if flags & 0x2 != 0 {
                // End of stream: loop like the video does.
                let pv: [u64; 3] = [20, 0, 0]; // VT_I8 = 0
                let null = GUID::default();
                vcall!(reader, 8, fn(*const GUID, *const [u64; 3]) -> i32, &null, &pv);
                continue;
            }
            if sample.is_null() {
                continue;
            }
            let mut buffer = Com::null();
            if vcall!(sample, 41, fn(*mut *mut c_void) -> i32, &mut buffer.0) < 0 {
                continue;
            }
            let (mut ptr, mut max, mut len) = (std::ptr::null_mut::<u8>(), 0u32, 0u32);
            if vcall!(buffer, 3, fn(*mut *mut u8, *mut u32, *mut u32) -> i32, &mut ptr, &mut max, &mut len) >= 0 {
                floats.clear();
                floats.extend_from_slice(std::slice::from_raw_parts(ptr as *const f32, len as usize / 4));
                vcall!(buffer, 4, fn() -> i32);
                stream.push(&floats);
            }
        }
        Ok(())
    })();
    if let Err(e) = r {
        crate::app::log(&format!("Videoton: {e}"));
    }
    CoUninitialize();
}

// ---- is another program playing something? ----------------------------------------------------

/// Small hold for applications that briefly stop and restart their audio stream.
const SESSION_RELEASE_DELAY: Duration = Duration::from_secs(3);

fn session_is_playing(last_active: Option<Instant>, now: Instant) -> bool {
    last_active.is_some_and(|last| now.saturating_duration_since(last) < SESSION_RELEASE_DELAY)
}

/// Reports playback activity independently of the audio signal level.
pub struct SessionWatch {
    playing: Arc<AtomicBool>,
    quit: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl SessionWatch {
    pub fn new() -> Option<Self> {
        let playing = Arc::new(AtomicBool::new(false));
        let quit = Arc::new(AtomicBool::new(false));
        let (p, q) = (playing.clone(), quit.clone());
        let thread = std::thread::Builder::new()
            .name("audio-sitzungen".into())
            .spawn(move || unsafe {
                CoInitializeEx(std::ptr::null_mut(), 0);
                let mut sessions = None;
                let mut refresh = Instant::now();
                let mut last_active = None;
                while !q.load(Ordering::Relaxed) {
                    let now = Instant::now();
                    if now >= refresh {
                        sessions = Sessions::new();
                        refresh = now + Duration::from_secs(3);
                    }
                    if sessions.as_ref().is_some_and(Sessions::others_playing) {
                        last_active = Some(Instant::now());
                    }
                    p.store(session_is_playing(last_active, Instant::now()), Ordering::Relaxed);
                    std::thread::park_timeout(Duration::from_millis(500));
                }
                CoUninitialize();
            })
            .ok()?;
        Some(SessionWatch { playing, quit, thread: Some(thread) })
    }

    /// True while another audio session runs and briefly after its last active sample.
    pub fn others_playing(&self) -> bool {
        self.playing.load(Ordering::Relaxed)
    }
}

impl Drop for SessionWatch {
    fn drop(&mut self) {
        self.quit.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            t.thread().unpark();
        }
    }
}

struct Sessions {
    managers: Vec<Com>,
    own_pid: u32,
}

impl Sessions {
    fn new() -> Option<Self> {
        unsafe {
            let device_enum = device_enumerator().ok()?;
            let mut collection = Com::null();
            // eRender, DEVICE_STATE_ACTIVE. Include apps routed to a different output.
            check(vcall!(device_enum, 3, fn(u32, u32, *mut *mut c_void) -> i32, 0, 1, &mut collection.0), "Audio outputs").ok()?;
            let mut count = 0u32;
            check(vcall!(collection, 3, fn(*mut u32) -> i32, &mut count), "Audio output count").ok()?;
            let managers = (0..count).filter_map(|index| {
                let mut device = Com::null();
                check(vcall!(collection, 4, fn(u32, *mut *mut c_void) -> i32, index, &mut device.0), "Audio output").ok()?;
                activate(&device, &IID_IAUDIO_SESSION_MANAGER2).ok()
            }).collect();
            Some(Sessions { managers, own_pid: GetCurrentProcessId() })
        }
    }

    /// Check stream state. Silence does not make a running stream inactive.
    fn others_playing(&self) -> bool {
        unsafe {
            // The cat and wallpaper run in separate processes of the same app.
            let peers = [crate::install::running(), crate::katze::running()].map(|window| {
                let mut pid = 0;
                if window != 0 {
                    GetWindowThreadProcessId(window, &mut pid);
                }
                pid
            });
            self.managers.iter().any(|manager| self.output_is_active(manager, &peers))
        }
    }

    unsafe fn output_is_active(&self, manager: &Com, peers: &[u32; 2]) -> bool {
        let mut en = Com::null();
        if vcall!(manager, 5, fn(*mut *mut c_void) -> i32, &mut en.0) < 0 {
            return false;
        }
        let mut count = 0i32;
        if vcall!(en, 3, fn(*mut i32) -> i32, &mut count) < 0 {
            return false;
        }
        for i in 0..count {
            let mut ctl = Com::null();
            if vcall!(en, 4, fn(i32, *mut *mut c_void) -> i32, i, &mut ctl.0) < 0 {
                continue;
            }
            let Ok(ctl2) = ctl.query(&IID_IAUDIO_SESSION_CONTROL2) else { continue };
            if vcall!(ctl2, 15, fn() -> i32) == 0 {
                continue; // system sounds
            }
            let mut pid = 0u32;
            if vcall!(ctl2, 14, fn(*mut u32) -> i32, &mut pid) < 0 || pid == self.own_pid || peers.contains(&pid) {
                continue;
            }
            let mut state = 0u32;
            if vcall!(ctl, 3, fn(*mut u32) -> i32, &mut state) < 0 || state != 1 {
                continue; // not active
            }
            return true;
        }
        false
    }
}

// ---- loopback capture: what the PC plays, as a spectrum ----------------------------------------

/// Spectrum of the system sound, updated about 50 times per second.
#[derive(Clone)]
pub struct Spectrum {
    /// 512 FFT magnitudes (0..1, smoothed, log scaled), like Shadertoy's audio texture row 0.
    pub bins: Vec<f32>,
    /// The waveform (0..1), row 1.
    pub wave: Vec<f32>,
    /// 32 logarithmic bands (0..1).
    pub bands: [f32; 32],
}

impl Default for Spectrum {
    fn default() -> Self {
        Spectrum { bins: vec![0.0; 512], wave: vec![0.5; 512], bands: [0.0; 32] }
    }
}

pub struct Loopback {
    pub spectrum: Arc<Mutex<Spectrum>>,
    quit: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Loopback {
    pub fn start() -> Loopback {
        let spectrum = Arc::new(Mutex::new(Spectrum::default()));
        let quit = Arc::new(AtomicBool::new(false));
        let (s, q) = (spectrum.clone(), quit.clone());
        let thread = std::thread::Builder::new().name("audio-eingang".into()).spawn(move || unsafe { capture_thread(&s, &q) }).ok();
        Loopback { spectrum, quit, thread }
    }

    pub fn get(&self) -> Spectrum {
        self.spectrum.lock().map(|s| s.clone()).unwrap_or_default()
    }
}

impl Drop for Loopback {
    fn drop(&mut self) {
        self.quit.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

unsafe fn capture_thread(out: &Mutex<Spectrum>, quit: &AtomicBool) {
    CoInitializeEx(std::ptr::null_mut(), 0);
    const N: usize = 1024;
    let mut ring = vec![0f32; N];
    let mut write = 0usize;
    let mut smooth = vec![0f32; N / 2];
    let mut last_analysis = Instant::now();
    while !quit.load(Ordering::Relaxed) {
        let opened = (|| -> Result<(Com, Com, u32, bool), String> {
            let dev = default_device()?;
            let client = activate(&dev, &IID_IAUDIO_CLIENT)?;
            let mut fmt: *mut WaveFormat = std::ptr::null_mut();
            check(vcall!(client, 8, fn(*mut *mut WaveFormat) -> i32, &mut fmt), "GetMixFormat")?;
            let channels = (*fmt).channels.max(1) as u32;
            // Float (tag 3, or WAVE_FORMAT_EXTENSIBLE with 32 bits) or 16-bit PCM.
            let float = (*fmt).tag == 3 || ((*fmt).tag == 0xFFFE && (*fmt).bits == 32);
            let hr = vcall!(client, 3, fn(u32, u32, i64, i64, *const WaveFormat, *const GUID) -> i32, 0, 0x0002_0000, 1_000_000, 0, fmt, std::ptr::null());
            CoTaskMemFree(fmt as *mut c_void);
            check(hr, "Loopback")?;
            let mut cap = Com::null();
            check(vcall!(client, 14, fn(*const GUID, *mut *mut c_void) -> i32, &IID_IAUDIO_CAPTURE_CLIENT, &mut cap.0), "IAudioCaptureClient")?;
            check(vcall!(client, 10, fn() -> i32), "Start")?;
            Ok((client, cap, channels, float))
        })();
        if let Ok(o) = &opened {
            crate::app::log(&format!("Audio-Eingang (Loopback) läuft, {} Kanäle", o.2));
        }
        let Ok((client, cap, channels, float)) = opened else {
            std::thread::sleep(Duration::from_secs(2));
            continue;
        };
        let mut failed = false;
        while !quit.load(Ordering::Relaxed) && !failed {
            std::thread::sleep(Duration::from_millis(15));
            loop {
                let mut packet = 0u32;
                if vcall!(cap, 5, fn(*mut u32) -> i32, &mut packet) < 0 {
                    failed = true;
                    break;
                }
                if packet == 0 {
                    break;
                }
                let (mut data, mut frames, mut flags, mut pos, mut qpc) = (std::ptr::null_mut::<u8>(), 0u32, 0u32, 0u64, 0u64);
                if vcall!(cap, 3, fn(*mut *mut u8, *mut u32, *mut u32, *mut u64, *mut u64) -> i32, &mut data, &mut frames, &mut flags, &mut pos, &mut qpc) < 0 {
                    failed = true;
                    break;
                }
                let silent = flags & 0x2 != 0;
                for f in 0..frames as usize {
                    let mut s = 0.0;
                    if !silent {
                        for c in 0..channels as usize {
                            let i = f * channels as usize + c;
                            s += if float { *(data as *const f32).add(i) } else { *(data as *const i16).add(i) as f32 / 32768.0 };
                        }
                    }
                    ring[write] = s / channels as f32;
                    write = (write + 1) % N;
                }
                vcall!(cap, 4, fn(u32) -> i32, frames);
            }
            if last_analysis.elapsed() >= Duration::from_millis(20) {
                last_analysis = Instant::now();
                let samples: Vec<f32> = (0..N).map(|i| ring[(write + i) % N]).collect();
                let spectrum = analyze(&samples, &mut smooth);
                if let Ok(mut o) = out.lock() {
                    *o = spectrum;
                }
            }
        }
        vcall!(client, 11, fn() -> i32);
    }
    CoUninitialize();
}

/// FFT magnitudes, bands and waveform of the last 1024 samples.
fn analyze(samples: &[f32], smooth: &mut [f32]) -> Spectrum {
    let n = samples.len();
    let mut re: Vec<f32> = samples.iter().enumerate().map(|(i, s)| s * (0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos())).collect();
    let mut im = vec![0f32; n];
    fft(&mut re, &mut im);
    let mut bins = vec![0f32; n / 2];
    for k in 0..n / 2 {
        let mag = (re[k] * re[k] + im[k] * im[k]).sqrt() / (n as f32 / 4.0);
        // dB from -70..0 mapped to 0..1, like the Web Audio analyser Shadertoy uses.
        let db = 20.0 * mag.max(1e-7).log10();
        let v = ((db + 70.0) / 70.0).clamp(0.0, 1.0);
        smooth[k] = (smooth[k] * 0.75).max(v);
        bins[k] = smooth[k];
    }
    let mut bands = [0f32; 32];
    for (b, band) in bands.iter_mut().enumerate() {
        // Logarithmic from ~40 Hz to ~20 kHz.
        let lo = (2f32.powf(b as f32 / 32.0 * 9.0) as usize).clamp(1, n / 2 - 1);
        let hi = (2f32.powf((b + 1) as f32 / 32.0 * 9.0) as usize).clamp(lo + 1, n / 2);
        *band = bins[lo..hi].iter().fold(0f32, |m, &x| m.max(x));
    }
    let wave = samples.iter().step_by(2).map(|s| (s * 0.5 + 0.5).clamp(0.0, 1.0)).collect();
    Spectrum { bins, wave, bands }
}

/// In-place radix-2 FFT (length a power of two).
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -std::f32::consts::TAU / len as f32;
        let (wr, wi) = (ang.cos(), ang.sin());
        for start in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0f32, 0.0f32);
            for k in 0..len / 2 {
                let (a, b) = (start + k, start + k + len / 2);
                let tr = re[b] * cr - im[b] * ci;
                let ti = re[b] * ci + im[b] * cr;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                let nr = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = nr;
            }
        }
        len <<= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fft_finds_a_sine() {
        let n = 1024;
        let k = 37;
        let s: Vec<f32> = (0..n).map(|i| (std::f32::consts::TAU * k as f32 * i as f32 / n as f32).sin()).collect();
        let (mut re, mut im) = (s.clone(), vec![0.0; n]);
        fft(&mut re, &mut im);
        let mags: Vec<f32> = (0..n / 2).map(|i| (re[i] * re[i] + im[i] * im[i]).sqrt()).collect();
        let peak = mags.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0;
        assert_eq!(peak, k);
    }

    #[test]
    fn mixer_plays_delayed_voices_and_streams() {
        let mut m = Mixer::default();
        m.voices.push(Voice { samples: Arc::new(vec![1.0; 4]), pos: 0, delay: 2, gl: 1.0, gr: 0.5 });
        let s = Arc::new(Stream {
            buf: Mutex::new(VecDeque::from(vec![0.25; 4])),
            playing: AtomicBool::new(true),
            gone: AtomicBool::new(false),
            played: std::sync::atomic::AtomicU64::new(0),
            wake: 0,
        });
        m.streams.push(s);
        let mut out = vec![0.0; 8];
        m.mix(&mut out);
        assert_eq!(out, vec![0.25, 0.25, 0.25, 0.25, 1.0, 0.5, 1.0, 0.5]);
        assert_eq!(m.voices[0].pos, 2);
        assert_eq!(m.streams[0].played.load(Ordering::Relaxed), 2);
    }
}

#[cfg(test)]
mod session_tests {
    use super::*;

    #[test]
    fn short_stream_interruptions_do_not_unmute_sound() {
        let start = Instant::now();
        assert!(!session_is_playing(None, start));
        assert!(session_is_playing(Some(start), start + Duration::from_millis(2900)));
        assert!(!session_is_playing(Some(start), start + SESSION_RELEASE_DELAY));
        let resumed = start + Duration::from_secs(2);
        assert!(session_is_playing(Some(resumed), start + SESSION_RELEASE_DELAY));
    }
}
