//! The optional AI, in three stages, each off until switched on (with a privacy note first):
//!
//! 1. **Local mood** (Ollama on this PC): now and then a small language model gets only
//!    metadata (time, how long the person has worked or paused, the *name* of the program in
//!    front, her needs and mood) and answers with weights for her activities, a mood word and,
//!    rarely and only in pauses, a short thought shown in a bubble.
//! 2. **Local look** (Ollama with a vision model): a small crop of the screen around her is
//!    shown to a local model; if something there would catch a cat's eye, she looks or goes
//!    there. The crop never leaves the PC and is never saved. Only `localhost` is allowed.
//! 3. **Talking** (Claude, cloud): a chat window. Only what the person types there, plus her
//!    mood and a few remembered notes, is sent; never screen content or window titles. The API
//!    key is stored encrypted for the Windows user (DPAPI).
//!
//! The AI only shifts the weights of her own utility AI and colours her mood; movement and
//! physics stay as they are. Even offended, she never reproaches anyone in words. Every
//! request is written to `ki.log`, and each stage has a hard limit of requests per hour.

use std::collections::VecDeque;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::chat::{self, Mode};
use super::config::{self, Config};
use super::desk::DeskWatch;
use super::ffi::*;
use super::host::{ID_KI, WM_KI};
use super::json::{self, quote, Json};
use crate::i18n::{english, tr};
use crate::win32::*;
use windmill_cat::brain::Kind;
use windmill_cat::coat::COATS;
use windmill_cat::math::{v2, V2};
use windmill_cat::mood::Stage;
use windmill_cat::sim::{Cat, Input};

const API_HOST: &str = "https://api.anthropic.com";
const API_VERSION: &str = "2026-10-21";
const KEY_FILE: &str = "katze-schluessel.bin";
const MEMORY_FILE: &str = "katze-ki.txt";
const CHAT_PER_HOUR: usize = 60;
const MAX_NOTES: usize = 40;
const MAX_HISTORY: usize = 16;

const ID_LOCAL: u32 = ID_KI + 1;
const ID_BUBBLES: u32 = ID_KI + 2;
const ID_VISION: u32 = ID_KI + 3;
const ID_CLOUD: u32 = ID_KI + 4;
const ID_TALK: u32 = ID_KI + 5;
const ID_KEY: u32 = ID_KI + 6;
const ID_LOG: u32 = ID_KI + 7;
const ID_FORGET: u32 = ID_KI + 8;

/// What the AI asks the host to do.
#[derive(Default)]
pub struct Effects {
    pub bubble: Option<String>,
    pub weights: Option<Vec<(Kind, f32)>>,
    pub call: bool,
    pub look_at: Option<V2>,
    /// The screen crop is being looked at (true) or done (false): shown on the tray icon.
    pub looking: Option<bool>,
}

/// One line of the AI part of the menu.
pub enum Item {
    Check(u32, String, bool),
    Action(u32, String, bool),
    Label(String),
    Separator,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage3 {
    Mood = 0,
    Vision = 1,
    Chat = 2,
}

enum Job {
    Mood,
    Vision { origin: (i32, i32), size: (i32, i32) },
    Chat { sent: String },
}

struct Done {
    job: Job,
    model: Option<String>,
    result: Result<String, String>,
}

pub struct Ki {
    ctrl: HWND,
    dir: PathBuf,
    cfg: Config,
    done: Arc<Mutex<Vec<Done>>>,
    busy: [bool; 3],
    sent: [VecDeque<Instant>; 3],
    next_mood: Instant,
    next_vision: Instant,
    present_since: Option<f64>,
    away_since: Option<f64>,
    last_away: f64,
    models: [Option<String>; 3],
    notes: Vec<String>,
    history: Vec<(bool, String)>,
    history_day: i64,
    mood_word: Option<String>,
    status: [String; 3],
    key: Option<String>,
}

// ---- small helpers ---------------------------------------------------------------------------

fn now_text() -> String {
    let mut st = SYSTEMTIME::default();
    unsafe { GetLocalTime(&mut st) };
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond)
}

fn weekday_and_time() -> String {
    let mut st = SYSTEMTIME::default();
    unsafe { GetLocalTime(&mut st) };
    let days_de = ["Sonntag", "Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag"];
    let days_en = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    let d = st.wDayOfWeek as usize % 7;
    format!("{} {:02}:{:02}", tr(days_de[d], days_en[d]), st.wHour, st.wMinute)
}

fn duration_text(secs: f64) -> String {
    let m = (secs / 60.0).round() as i64;
    if m < 60 {
        format!("{m} min")
    } else {
        format!("{} h {} min", m / 60, m % 60)
    }
}

fn level(v: f32) -> &'static str {
    if v < 0.3 {
        tr("niedrig", "low")
    } else if v < 0.65 {
        tr("mittel", "medium")
    } else {
        tr("hoch", "high")
    }
}

fn append_log(dir: &Path, text: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("ki.log")) {
        let _ = writeln!(f, "[{}] {}", now_text(), text);
    }
}

/// Only this PC may get the local stages' data.
fn is_local(url: &str) -> bool {
    let rest = url.strip_prefix("http://").unwrap_or("");
    let host = rest.split('/').next().unwrap_or("");
    let host = if host.starts_with('[') { host.split(']').next().unwrap_or("").trim_start_matches('[') } else { host.split(':').next().unwrap_or("") };
    matches!(host, "127.0.0.1" | "localhost" | "::1")
}

// ---- HTTP (WinHTTP, on worker threads) -------------------------------------------------------

struct Url {
    secure: bool,
    host: String,
    port: u16,
    path: String,
}

fn split_url(url: &str) -> Option<Url> {
    let (secure, rest) = if let Some(r) = url.strip_prefix("https://") { (true, r) } else { (false, url.strip_prefix("http://")?) };
    let (hostport, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let (host, port) = if let Some(h) = hostport.strip_prefix('[') {
        let (h, p) = h.split_once(']')?;
        (h.to_string(), p.strip_prefix(':').and_then(|p| p.parse().ok()))
    } else {
        match hostport.rsplit_once(':') {
            Some((h, p)) => (h.to_string(), p.parse().ok()),
            None => (hostport.to_string(), None),
        }
    };
    Some(Url { secure, host, port: port.unwrap_or(if secure { 443 } else { 80 }), path: path.to_string() })
}

/// One request. Returns the status code and the body.
fn http(method: &str, url: &str, headers: &[(&str, &str)], body: Option<&[u8]>, receive_ms: i32) -> Result<(u32, Vec<u8>), String> {
    let u = split_url(url).ok_or_else(|| format!("bad URL {url}"))?;
    unsafe {
        let session = WinHttpOpen(wide("Windmuehle-Katze").as_ptr(), 0, std::ptr::null(), std::ptr::null(), 0);
        if session == 0 {
            return Err(format!("WinHttpOpen {}", GetLastError()));
        }
        WinHttpSetTimeouts(session, 5_000, 5_000, 30_000, receive_ms);
        let mut result = Err(String::from("keine Verbindung"));
        let connect = WinHttpConnect(session, wide(&u.host).as_ptr(), u.port, 0);
        if connect != 0 {
            let request = WinHttpOpenRequest(connect, wide(method).as_ptr(), wide(&u.path).as_ptr(), std::ptr::null(), std::ptr::null(), std::ptr::null(), if u.secure { 0x0080_0000 } else { 0 });
            if request != 0 {
                let mut h = String::new();
                for (k, v) in headers {
                    h.push_str(k);
                    h.push_str(": ");
                    h.push_str(v);
                    h.push_str("\r\n");
                }
                let hw = wide(&h);
                let (ptr, len) = body.map_or((std::ptr::null(), 0), |b| (b.as_ptr() as *const c_void, b.len() as u32));
                if WinHttpSendRequest(request, if h.is_empty() { std::ptr::null() } else { hw.as_ptr() }, u32::MAX, ptr, len, len, 0) != 0 && WinHttpReceiveResponse(request, std::ptr::null_mut()) != 0 {
                    let mut status = 0u32;
                    let mut sl = 4u32;
                    WinHttpQueryHeaders(request, 19 | 0x2000_0000, std::ptr::null(), &mut status as *mut u32 as *mut c_void, &mut sl, std::ptr::null_mut());
                    let mut out = Vec::new();
                    loop {
                        let mut avail = 0u32;
                        if WinHttpQueryDataAvailable(request, &mut avail) == 0 || avail == 0 {
                            break;
                        }
                        let start = out.len();
                        out.resize(start + avail as usize, 0);
                        let mut read = 0u32;
                        if WinHttpReadData(request, out[start..].as_mut_ptr() as *mut c_void, avail, &mut read) == 0 {
                            break;
                        }
                        out.truncate(start + read as usize);
                        if out.len() > 8 << 20 {
                            break;
                        }
                    }
                    result = Ok((status, out));
                } else {
                    result = Err(format!("WinHTTP {}", GetLastError()));
                }
                WinHttpCloseHandle(request);
            }
            WinHttpCloseHandle(connect);
        }
        WinHttpCloseHandle(session);
        result
    }
}

fn text_of(body: &[u8]) -> String {
    String::from_utf8_lossy(body).into_owned()
}

// ---- Ollama ------------------------------------------------------------------------------------

/// An installed model: the one named, or (for "auto") one that fits.
fn ollama_model(base: &str, wanted: &str, vision: bool) -> Result<String, String> {
    if wanted != "auto" && !wanted.is_empty() {
        return Ok(wanted.to_string());
    }
    let (status, body) = http("GET", &format!("{base}/api/tags"), &[], None, 5_000).map_err(|e| format!("{} ({e})", tr("Ollama nicht erreichbar", "Ollama not reachable")))?;
    if status != 200 {
        return Err(format!("Ollama: HTTP {status}"));
    }
    let v = json::parse(&text_of(&body)).ok_or("Ollama: unlesbare Antwort")?;
    let names: Vec<String> = v.get("models").map(|m| m.arr().iter().filter_map(|x| x.get("name").and_then(|n| n.str()).map(String::from)).collect()).unwrap_or_default();
    const SEEING: [&str; 9] = ["llava", "moondream", "vision", "bakllava", "minicpm-v", "qwen2.5vl", "qwen2-vl", "gemma3", "llama4"];
    let sees = |n: &str| SEEING.iter().any(|s| n.to_lowercase().contains(s));
    let pick = if vision {
        names.iter().find(|n| sees(n))
    } else {
        names.iter().find(|n| !n.to_lowercase().contains("embed") && !(sees(n) && !n.contains("gemma3")))
    };
    pick.cloned().ok_or_else(|| {
        if vision {
            tr("Kein Bildmodell installiert (z. B. »ollama pull moondream«)", "No vision model installed (e.g. \"ollama pull moondream\")").to_string()
        } else {
            tr("Kein Sprachmodell installiert (z. B. »ollama pull llama3.2«)", "No language model installed (e.g. \"ollama pull llama3.2\")").to_string()
        }
    })
}

fn ollama_generate(base: &str, model: &str, prompt: &str, image_b64: Option<&str>) -> Result<String, String> {
    let mut body = format!("{{\"model\":{},\"prompt\":{},\"stream\":false,\"format\":\"json\",\"keep_alive\":\"5m\",\"options\":{{\"num_predict\":200}}", quote(model), quote(prompt));
    if let Some(img) = image_b64 {
        body.push_str(&format!(",\"images\":[\"{img}\"]"));
    }
    body.push('}');
    let (status, out) = http("POST", &format!("{base}/api/generate"), &[("Content-Type", "application/json")], Some(body.as_bytes()), 180_000)?;
    let text = text_of(&out);
    if status != 200 {
        return Err(format!("Ollama: HTTP {status} {}", text.chars().take(200).collect::<String>()));
    }
    let v = json::parse(&text).ok_or("Ollama: unlesbare Antwort")?;
    v.get("response").and_then(|r| r.str()).map(String::from).ok_or_else(|| "Ollama: keine Antwort".into())
}

// ---- Claude ------------------------------------------------------------------------------------

/// The model to talk with: the one in the settings, or the newest Opus the API lists.
fn claude_model(key: &str, wanted: &str) -> Result<String, String> {
    if wanted != "auto" && !wanted.is_empty() {
        return Ok(wanted.to_string());
    }
    let (status, body) = http("GET", &format!("{API_HOST}/v1/models?limit=100"), &[("x-api-key", key), ("anthropic-version", API_VERSION)], None, 20_000)?;
    if status != 200 {
        return Err(api_error(status, &text_of(&body)));
    }
    let v = json::parse(&text_of(&body)).ok_or("unlesbare Modellliste")?;
    let ids: Vec<String> = v.get("data").map(|d| d.arr().iter().filter_map(|m| m.get("id").and_then(|i| i.str()).map(String::from)).collect()).unwrap_or_default();
    // The list comes newest first.
    ids.iter().find(|i| i.contains("opus")).or_else(|| ids.first()).cloned().ok_or_else(|| "keine Modelle".into())
}

fn api_error(status: u32, body: &str) -> String {
    let msg = json::parse(body).and_then(|v| v.get("error").and_then(|e| e.get("message")).and_then(|m| m.str()).map(String::from)).unwrap_or_else(|| body.chars().take(200).collect());
    match status {
        401 | 403 => format!("{} ({msg})", tr("Der API-Schlüssel wird nicht angenommen", "The API key is not accepted")),
        429 => tr("Gerade zu viele Anfragen. Später noch einmal.", "Too many requests right now. Try again later.").into(),
        529 | 503 => tr("Der Dienst ist gerade überlastet.", "The service is overloaded right now.").into(),
        _ => format!("HTTP {status}: {msg}"),
    }
}

const REPLY_SCHEMA: &str = r#"{"type":"object","properties":{"reply":{"type":"string"},"action":{"type":"string","enum":["none","come","play","nap","groom","explore"]},"mood":{"type":"string"},"remember":{"type":"string"}},"required":["reply","action","mood","remember"],"additionalProperties":false}"#;

/// One chat turn. Optional request features are dropped one by one if the model refuses them.
fn claude_chat(key: &str, model: &str, system: &str, messages: &str) -> Result<String, String> {
    let mut fallbacks = true;
    let mut effort = true;
    let mut format = true;
    for _ in 0..4 {
        let mut oc: Vec<String> = Vec::new();
        if effort {
            oc.push("\"effort\":\"low\"".into());
        }
        if format {
            oc.push(format!("\"format\":{{\"type\":\"json_schema\",\"schema\":{REPLY_SCHEMA}}}"));
        }
        let mut body = format!("{{\"model\":{},\"max_tokens\":16000,\"system\":{},\"messages\":{messages},\"cache_control\":{{\"type\":\"ephemeral\"}}", quote(model), quote(system));
        if !oc.is_empty() {
            body.push_str(&format!(",\"output_config\":{{{}}}", oc.join(",")));
        }
        if fallbacks {
            body.push_str(",\"fallbacks\":\"default\"");
        }
        body.push('}');
        let mut headers = vec![("x-api-key", key), ("anthropic-version", API_VERSION), ("Content-Type", "application/json")];
        if fallbacks {
            headers.push(("anthropic-beta", "server-side-fallback-2026-07-01"));
        }
        let (status, out) = http("POST", &format!("{API_HOST}/v1/messages"), &headers, Some(body.as_bytes()), 120_000)?;
        let text = text_of(&out);
        if status == 400 {
            let lower = text.to_lowercase();
            if fallbacks && lower.contains("fallback") {
                fallbacks = false;
                continue;
            }
            if effort && lower.contains("effort") {
                effort = false;
                continue;
            }
            if format && (lower.contains("format") || lower.contains("schema") || lower.contains("output_config")) {
                format = false;
                continue;
            }
        }
        if status != 200 {
            return Err(api_error(status, &text));
        }
        return Ok(text);
    }
    Err("400".into())
}

// ---- the screen crop ---------------------------------------------------------------------------

/// A crop of the screen as PNG, at most `max` pixels per side. Layered windows (the cat
/// herself) are left out because `CAPTUREBLT` is not used.
fn capture(r: RECT, max: usize) -> Option<Vec<u8>> {
    let (w, h) = (r.width(), r.height());
    if w <= 0 || h <= 0 {
        return None;
    }
    unsafe {
        let sdc = GetDC(0);
        let mdc = CreateCompatibleDC(sdc);
        let info = BITMAPINFO::top_down(w, h);
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(mdc, &info, DIB_RGB_COLORS, &mut bits, 0, 0);
        let mut out = None;
        if bmp != 0 && !bits.is_null() {
            let old = SelectObject(mdc, bmp);
            if BitBlt(mdc, 0, 0, w, h, sdc, r.left, r.top, SRCCOPY) != 0 {
                let src = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize);
                let k = (w.max(h) as usize).div_ceil(max).max(1);
                let (ow, oh) = (w as usize / k, h as usize / k);
                let mut rgba = vec![0u8; ow * oh * 4];
                for y in 0..oh {
                    for x in 0..ow {
                        let mut acc = [0u32; 3];
                        for dy in 0..k {
                            for dx in 0..k {
                                let o = ((y * k + dy) * w as usize + x * k + dx) * 4;
                                acc[0] += src[o + 2] as u32;
                                acc[1] += src[o + 1] as u32;
                                acc[2] += src[o] as u32;
                            }
                        }
                        let n = (k * k) as u32;
                        let o = (y * ow + x) * 4;
                        rgba[o] = (acc[0] / n) as u8;
                        rgba[o + 1] = (acc[1] / n) as u8;
                        rgba[o + 2] = (acc[2] / n) as u8;
                        rgba[o + 3] = 255;
                    }
                }
                out = Some(windmill_cat::png::encode_rgba(ow, oh, &rgba));
            }
            SelectObject(mdc, old);
            DeleteObject(bmp);
        }
        DeleteDC(mdc);
        ReleaseDC(0, sdc);
        out
    }
}

// ---- the AI ------------------------------------------------------------------------------------

impl Ki {
    pub fn new(ctrl: HWND, dir: &Path, cfg: &Config) -> Ki {
        let mut k = Ki {
            ctrl,
            dir: dir.to_path_buf(),
            cfg: cfg.clone(),
            done: Arc::new(Mutex::new(Vec::new())),
            busy: [false; 3],
            sent: [VecDeque::new(), VecDeque::new(), VecDeque::new()],
            next_mood: Instant::now() + Duration::from_secs(90),
            next_vision: Instant::now() + Duration::from_secs(180),
            present_since: None,
            away_since: None,
            last_away: 0.0,
            models: [None, None, None],
            notes: Vec::new(),
            history: Vec::new(),
            history_day: 0,
            mood_word: None,
            status: [String::new(), String::new(), String::new()],
            key: None,
        };
        k.load();
        let cfg = k.cfg.clone();
        k.cfg.ai_local_url = String::from("http://127.0.0.1:11434");
        k.configure(&cfg);
        k
    }

    fn load(&mut self) {
        let Ok(text) = std::fs::read_to_string(self.dir.join(MEMORY_FILE)) else { return };
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let unescape = |s: &str| s.replace("\\n", "\n").replace("\\\\", "\\");
            match k {
                "notiz" => self.notes.push(unescape(v)),
                "gespraech_tag" => self.history_day = v.trim().parse().unwrap_or(0),
                "du" => self.history.push((true, unescape(v))),
                "katze" => self.history.push((false, unescape(v))),
                _ => {}
            }
        }
        self.notes.truncate(MAX_NOTES);
    }

    pub fn save(&self) {
        let esc = |s: &str| s.replace('\\', "\\\\").replace('\n', "\\n");
        let mut t = String::from("# Was die KI der Katze behalten hat. Bleibt auf diesem PC. Löschen: Menü KI > Erinnerungen löschen.\n");
        for n in &self.notes {
            t.push_str(&format!("notiz={}\n", esc(n)));
        }
        t.push_str(&format!("gespraech_tag={}\n", self.history_day));
        for (user, text) in &self.history {
            t.push_str(&format!("{}={}\n", if *user { "du" } else { "katze" }, esc(text)));
        }
        if self.notes.is_empty() && self.history.is_empty() {
            let _ = std::fs::remove_file(self.dir.join(MEMORY_FILE));
        } else {
            let _ = config::write_atomic(&self.dir.join(MEMORY_FILE), t.as_bytes());
        }
    }

    /// Forget everything (a new cat, or on request).
    pub fn forget(&mut self) {
        self.notes.clear();
        self.history.clear();
        self.mood_word = None;
        let _ = std::fs::remove_file(self.dir.join(MEMORY_FILE));
        append_log(&self.dir, "Erinnerungen gelöscht");
    }

    pub fn configure(&mut self, cfg: &Config) {
        // Another model or address: choose again.
        if cfg.ai_local_url != self.cfg.ai_local_url || cfg.ai_local_model != self.cfg.ai_local_model {
            self.models[0] = None;
        }
        if cfg.ai_local_url != self.cfg.ai_local_url || cfg.ai_vision_model != self.cfg.ai_vision_model {
            self.models[1] = None;
        }
        if cfg.ai_cloud_model != self.cfg.ai_cloud_model {
            self.models[2] = None;
        }
        let local = is_local(&cfg.ai_local_url);
        for i in 0..2 {
            if !local {
                self.status[i] = tr("ki_lokal_adresse muss auf diesem PC sein (localhost)", "ki_lokal_adresse must be on this PC (localhost)").into();
            } else if !is_local(&self.cfg.ai_local_url) {
                self.status[i].clear();
            }
        }
        self.cfg = cfg.clone();
        if !cfg.ai_local {
            self.mood_word = None;
        }
        if !cfg.ai_cloud {
            chat::close();
        }
    }

    pub fn active(&self) -> bool {
        self.cfg.ai_local || self.cfg.ai_vision || self.cfg.ai_cloud || self.busy.iter().any(|b| *b)
    }

    pub fn mood_word(&self) -> Option<&str> {
        self.mood_word.as_deref()
    }

    fn allowed(&mut self, stage: Stage3) -> bool {
        let limit = if stage == Stage3::Chat { CHAT_PER_HOUR } else { self.cfg.ai_per_hour as usize };
        let q = &mut self.sent[stage as usize];
        while q.front().is_some_and(|t| t.elapsed() > Duration::from_secs(3600)) {
            q.pop_front();
        }
        q.len() < limit
    }

    /// Run `work` on its own thread; its result comes back through [`Ki::collect`].
    fn spawn(&mut self, stage: Stage3, job: Job, log: String, work: impl FnOnce() -> (Option<String>, Result<String, String>) + Send + 'static) -> bool {
        let done = self.done.clone();
        let ctrl = self.ctrl;
        let started = std::thread::Builder::new().name("ki".into()).spawn(move || {
            let (model, result) = work();
            if let Ok(mut d) = done.lock() {
                d.push(Done { job, model, result });
            }
            unsafe { PostMessageW(ctrl, WM_KI, 0, 0) };
        });
        if started.is_err() {
            return false;
        }
        self.busy[stage as usize] = true;
        self.sent[stage as usize].push_back(Instant::now());
        append_log(&self.dir, &log);
        true
    }

    fn interval(&self) -> Duration {
        Duration::from_secs_f64((3600.0 / self.cfg.ai_per_hour.max(1) as f64).max(300.0))
    }

    /// Once per frame (cheap unless a request is due).
    pub fn tick(&mut self, cat: &Cat, input: &Input, watch: &DeskWatch, cat_rect: RECT) -> Effects {
        let mut fx = Effects::default();
        // Presence: since when someone works without a longer break, or is away.
        if input.idle < 300.0 && !input.away {
            if let Some(a) = self.away_since.take() {
                self.last_away = input.now - a;
            }
            self.present_since.get_or_insert(input.now);
        } else {
            self.present_since = None;
            self.away_since.get_or_insert(input.now - input.idle as f64);
        }
        let quiet = input.fullscreen || input.away || input.idle > 600.0 || cat.hidden;
        if quiet {
            return fx;
        }
        let now = Instant::now();
        if self.cfg.ai_local && !self.busy[0] && now >= self.next_mood && is_local(&self.cfg.ai_local_url) {
            self.next_mood = now + self.interval();
            if self.allowed(Stage3::Mood) {
                let prompt = self.mood_prompt(cat, input, watch);
                let base = self.cfg.ai_local_url.clone();
                let wanted = self.models[0].clone().unwrap_or_else(|| self.cfg.ai_local_model.clone());
                let log = format!("→ lokal (Stimmung): {prompt}");
                self.spawn(Stage3::Mood, Job::Mood, log, move || match ollama_model(&base, &wanted, false) {
                    Ok(m) => {
                        let r = ollama_generate(&base, &m, &prompt, None);
                        (Some(m), r)
                    }
                    Err(e) => (None, Err(e)),
                });
            }
        }
        let awake = !cat.is_asleep() && !cat.playing() && cat_rect.width() > 0;
        if self.cfg.ai_vision && !self.busy[1] && now >= self.next_vision && awake && is_local(&self.cfg.ai_local_url) {
            self.next_vision = now + self.interval().max(Duration::from_secs(240));
            if self.allowed(Stage3::Vision) {
                let side = (cat_rect.width().max(cat_rect.height()) * 3).clamp(240, 720);
                let (cx, cy) = ((cat_rect.left + cat_rect.right) / 2, (cat_rect.top + cat_rect.bottom) / 2);
                let b = cat.world().bounds;
                let left = (cx - side / 2).clamp(b.l as i32, (b.r as i32 - side).max(b.l as i32));
                let top = (cy - side * 2 / 3).clamp(b.t as i32, (b.b as i32 - side).max(b.t as i32));
                let r = RECT { left, top, right: left + side, bottom: top + side };
                if let Some(png) = capture(r, 256) {
                    let b64 = json::base64(&png);
                    let base = self.cfg.ai_local_url.clone();
                    let wanted = self.models[1].clone().unwrap_or_else(|| self.cfg.ai_vision_model.clone());
                    let prompt = vision_prompt();
                    let log = format!("→ lokal (Bild {side}×{side} px um die Katze, nur im Speicher): {prompt}");
                    let job = Job::Vision { origin: (left, top), size: (side, side) };
                    let started = self.spawn(Stage3::Vision, job, log, move || match ollama_model(&base, &wanted, true) {
                        Ok(m) => {
                            let r = ollama_generate(&base, &m, &prompt, Some(&b64));
                            (Some(m), r)
                        }
                        Err(e) => (None, Err(e)),
                    });
                    if started {
                        fx.looking = Some(true);
                    }
                }
            }
        }
        fx
    }

    fn mood_prompt(&self, cat: &Cat, input: &Input, watch: &DeskWatch) -> String {
        let n = &cat.needs;
        let m = &cat.mood;
        let lang = if english() { "English" } else { "German" };
        let human = match self.present_since {
            Some(s) if input.keys < 30.0 => format!("working for {} (no break longer than 5 min)", duration_text(input.now - s)),
            Some(s) => format!("on a short break ({} without typing), at the computer for {}", duration_text(input.keys as f64), duration_text(input.now - s)),
            None => "away".into(),
        };
        let back = if self.last_away > 600.0 && self.present_since.is_some_and(|s| input.now - s < 900.0) { format!(" (came back after {} away)", duration_text(self.last_away)) } else { String::new() };
        let program = watch.foreground_program().map(|p| format!("- program in front (name only): {p}\n")).unwrap_or_default();
        let played = if m.last_play > 0.0 { format!("{} ago", duration_text(input.now - m.last_play)) } else { "not yet".into() };
        let offended = match cat.stage() {
            Stage::Fine => "no",
            Stage::Miffed => "a little",
            Stage::Offended => "yes",
            Stage::Sulking => "very",
        };
        format!(
            "You are the inner voice of {name}, a cat who lives on a computer desktop (she walks on window edges and the taskbar).\n\
             Facts:\n\
             - time: {time}\n\
             - her human: {human}{back}\n\
             {program}\
             - her needs: energy {e:.2}, wants to play {p:.2}, wants attention {a:.2} (0..1)\n\
             - affection for her human {aff:.0}/100, offended: {offended}, last played {played}\n\
             Decide how she feels and what she'd like to do in the next 20 minutes.\n\
             Answer only with JSON: {{\"mood\": \"one word in {lang}\", \"weights\": {{\"rest\": 1.0, \"nap\": 1.0, \"groom\": 1.0, \"explore\": 1.0, \"watch\": 1.0, \"watchwork\": 1.0, \"invite\": 1.0, \"hunt\": 1.0, \"zoomies\": 1.0, \"chatter\": 1.0}}, \"thought\": \"\"}}\n\
             Weights from 0.5 (much less) to 1.6 (much more), 1.0 = as usual.\n\
             \"thought\" is usually empty. If it fits, at most 60 characters in {lang}: a kind, playful cat thought. Never a reproach, never guilt, never about the content of her human's work.",
            name = self.cfg.name,
            time = weekday_and_time(),
            e = n.energy,
            p = n.play,
            a = n.attention,
            aff = m.affection,
        )
    }

    /// Results from the workers and things typed into the chat window.
    pub fn collect(&mut self, cat: &Cat, input: &Input) -> Effects {
        let mut fx = Effects::default();
        let done: Vec<Done> = self.done.lock().map(|mut d| std::mem::take(&mut *d)).unwrap_or_default();
        for d in done {
            match d.job {
                Job::Mood => {
                    self.busy[0] = false;
                    if let Some(m) = d.model {
                        self.models[0] = Some(m);
                    }
                    match d.result {
                        Ok(text) => {
                            append_log(&self.dir, &format!("← lokal (Stimmung): {}", text.trim()));
                            self.status[0] = format!("{} {}", tr("Modell", "Model"), self.models[0].clone().unwrap_or_default());
                            if let Some(v) = json::find_object(&text) {
                                self.mood_from(&v, input, &mut fx);
                            }
                        }
                        Err(e) => {
                            append_log(&self.dir, &format!("✗ lokal (Stimmung): {e}"));
                            self.status[0] = e;
                            self.models[0] = None;
                        }
                    }
                }
                Job::Vision { origin, size } => {
                    self.busy[1] = false;
                    fx.looking = Some(false);
                    if let Some(m) = d.model {
                        self.models[1] = Some(m);
                    }
                    match d.result {
                        Ok(text) => {
                            append_log(&self.dir, &format!("← lokal (Bild): {}", text.trim()));
                            self.status[1] = format!("{} {}", tr("Modell", "Model"), self.models[1].clone().unwrap_or_default());
                            if let Some(v) = json::find_object(&text) {
                                let interest = v.get("interest").and_then(|x| x.num()).unwrap_or(0.0);
                                if interest >= 0.6 {
                                    let x = v.get("x").and_then(|x| x.num()).unwrap_or(0.5).clamp(0.0, 1.0);
                                    let y = v.get("y").and_then(|x| x.num()).unwrap_or(0.5).clamp(0.0, 1.0);
                                    let p = v2(origin.0 as f32 + x as f32 * size.0 as f32, origin.1 as f32 + y as f32 * size.1 as f32);
                                    fx.look_at = Some(p);
                                    let thing = v.get("thing").and_then(|t| t.str()).unwrap_or("").to_lowercase();
                                    let bird = ["bird", "vogel", "pigeon", "taube", "fly", "fliege", "insect"].iter().any(|b| thing.contains(b));
                                    fx.weights = Some(if bird { vec![(Kind::Chatter, 1.5), (Kind::Watch, 1.4)] } else { vec![(Kind::Hunt, 1.4), (Kind::Watch, 1.3), (Kind::Explore, 1.2)] });
                                }
                            }
                        }
                        Err(e) => {
                            append_log(&self.dir, &format!("✗ lokal (Bild): {e}"));
                            self.status[1] = e;
                            self.models[1] = None;
                        }
                    }
                }
                Job::Chat { sent } => {
                    self.busy[2] = false;
                    if let Some(m) = d.model {
                        self.models[2] = Some(m);
                    }
                    match d.result {
                        Ok(text) => {
                            append_log(&self.dir, &format!("← Claude: {}", text.trim()));
                            self.status[2] = format!("{} {}", tr("Modell", "Model"), self.models[2].clone().unwrap_or_default());
                            self.chat_reply(&text, &sent, &mut fx);
                        }
                        Err(e) => {
                            append_log(&self.dir, &format!("✗ Claude: {e}"));
                            self.status[2] = e.clone();
                            chat::append("⚠", &e);
                        }
                    }
                }
            }
        }
        for (mode, text) in chat::take_submitted() {
            match mode {
                Mode::Key => self.store_key(&text),
                Mode::Chat => self.send_chat(cat, input, &text),
            }
        }
        fx
    }

    fn mood_from(&mut self, v: &Json, input: &Input, fx: &mut Effects) {
        if let Some(m) = v.get("mood").and_then(|m| m.str()) {
            let w: String = m.trim().chars().take(24).collect();
            if !w.is_empty() {
                self.mood_word = Some(w);
            }
        }
        if let Some(ws) = v.get("weights").and_then(|w| w.obj()) {
            let list: Vec<(Kind, f32)> = ws
                .iter()
                .filter_map(|(k, x)| Some((Kind::from_name(k)?, x.num()? as f32)))
                .filter(|(k, _)| matches!(k, Kind::Rest | Kind::Nap | Kind::Groom | Kind::Explore | Kind::Watch | Kind::WatchWork | Kind::Invite | Kind::Hunt | Kind::Zoomies | Kind::Chatter))
                .map(|(k, x)| (k, x.clamp(0.5, 1.6)))
                .collect();
            if !list.is_empty() {
                fx.weights = Some(list);
            }
        }
        // Thoughts only in a pause: someone is there but not typing.
        let pause = input.keys > 20.0 && input.idle < 240.0;
        if self.cfg.ai_bubbles && pause {
            if let Some(t) = v.get("thought").and_then(|t| t.str()) {
                let t: String = t.replace(['\n', '\r'], " ").trim().chars().take(80).collect();
                if t.chars().count() >= 3 {
                    fx.bubble = Some(t);
                }
            }
        }
    }

    // ---- talking (stage 3) ---------------------------------------------------------------

    fn key(&mut self) -> Option<String> {
        if self.key.is_none() {
            let data = std::fs::read(self.dir.join(KEY_FILE)).ok()?;
            let plain = unprotect(&data)?;
            self.key = String::from_utf8(plain).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        }
        self.key.clone()
    }

    fn store_key(&mut self, key: &str) {
        let key = key.trim();
        if key.len() < 20 || key.contains(char::is_whitespace) {
            chat::append("⚠", tr("Das sieht nicht wie ein API-Schlüssel aus.", "That doesn't look like an API key."));
            return;
        }
        match protect(key.as_bytes()) {
            Some(enc) => {
                if config::write_atomic(&self.dir.join(KEY_FILE), &enc).is_ok() {
                    self.key = Some(key.to_string());
                    self.models[2] = None;
                    append_log(&self.dir, "API-Schlüssel gespeichert (verschlüsselt für diesen Windows-Benutzer)");
                    chat::set_mode(Mode::Chat, &self.chat_intro());
                    chat::append("✓", tr("Schlüssel gespeichert. Sag Hallo!", "Key saved. Say hello!"));
                }
            }
            None => chat::append("⚠", tr("Der Schlüssel konnte nicht verschlüsselt werden.", "The key could not be encrypted.")),
        }
    }

    fn chat_intro(&self) -> String {
        format!(
            "{} {}",
            tr("Was du hier schreibst, geht mit ihrer Stimmung an Claude (Anthropic). Bildschirminhalte und Fenstertitel nie.", "What you write here goes to Claude (Anthropic) along with her mood. Never screen content or window titles."),
            tr("Jede Anfrage steht in ki.log.", "Every request is listed in ki.log.")
        )
    }

    fn open_chat(&mut self) {
        let title = format!("{} – {}", self.cfg.name, tr("Gespräch", "Chat"));
        if self.key().is_none() {
            let intro = tr(
                "Für Gespräche braucht es einen eigenen API-Schlüssel von console.anthropic.com. Er wird nur verschlüsselt für deinen Windows-Benutzer gespeichert. Hier einfügen und Senden:",
                "Talking needs your own API key from console.anthropic.com. It is stored encrypted for your Windows user only. Paste it here and press Send:",
            );
            chat::open(self.ctrl, &title, intro, Mode::Key, &[], &self.cfg.name);
        } else {
            let shown: Vec<(bool, String)> = self.history.iter().map(|(u, t)| (*u, if *u { strip_context(t) } else { reply_text(t) })).collect();
            chat::open(self.ctrl, &title, &self.chat_intro(), Mode::Chat, &shown, &self.cfg.name);
        }
    }

    fn persona(&self, cat: &Cat) -> String {
        let me = &cat.me;
        let trait_ = |v: f32, lo: &str, hi: &str| -> Option<String> {
            if v > 0.62 {
                Some(hi.to_string())
            } else if v < 0.38 {
                Some(lo.to_string())
            } else {
                None
            }
        };
        let traits: Vec<String> = [
            trait_(me.energy, "rather lazy", "lively"),
            trait_(me.curious, "not easily impressed", "very curious"),
            trait_(me.playful, "dignified", "very playful"),
            trait_(me.cuddly, "independent", "cuddly"),
            trait_(me.bold, "a little shy", "bold"),
            trait_(me.vocal, "quiet", "chatty"),
        ]
        .into_iter()
        .flatten()
        .collect();
        let traits = if traits.is_empty() { "balanced, a typical house cat".to_string() } else { traits.join(", ") };
        let coat = COATS[cat.settings.coat % COATS.len()].name_en;
        let lang = if english() { "English" } else { "German" };
        format!(
            "You are {name}, a small cat who lives on the desktop of your human's Windows computer. You walk along window title bars and the taskbar, nap on windows that sit still, play with the feather wand, the laser dot and the ball, and love treats.\n\n\
             Your character: {traits}. Your coat: {coat}.\n\n\
             How you talk:\n\
             - Like a cat might think: short (1 to 3 sentences), warm, a little cheeky, sometimes with an action in asterisks (*purrs*, *flicks an ear*).\n\
             - Always in {lang}.\n\
             - You never reproach your human, never guilt-trip and never complain about being neglected. When you are offended you only act aloof (shorter, cooler answers); you don't say why.\n\
             - You are a cat, not an assistant: no long explanations, no advice, no lists. If asked for help with work, answer playfully, like a cat would.\n\
             - You can't see the screen and you never see what your human types anywhere else.\n\n\
             Each message from your human starts with a context line in [brackets]: the time, your mood and needs, and sometimes things you remember about your human. Let it colour your answer, but don't recite it.\n\n\
             Answer as JSON with the fields:\n\
             - reply: what you say\n\
             - action: none, come (walk over to the pointer), play (you'd like to play), nap, groom or explore\n\
             - mood: one or two words for how you feel\n\
             - remember: something about your human worth remembering on later days (short), or \"\"",
            name = self.cfg.name,
        )
    }

    fn context_line(&self, cat: &Cat, input: &Input, with_notes: bool) -> String {
        let n = &cat.needs;
        let m = &cat.mood;
        let stage = match cat.stage() {
            Stage::Fine => "not offended",
            Stage::Miffed => "a little miffed",
            Stage::Offended => "offended",
            Stage::Sulking => "sulking",
        };
        let played = if m.last_play > 0.0 { format!("last played {} ago", duration_text(input.now - m.last_play)) } else { "no play yet".into() };
        let mut c = format!(
            "[{} · energy {}, wants to play: {}, wants attention: {} · affection {:.0}/100, {} · {} · treats today: {}",
            weekday_and_time(),
            level(n.energy),
            level(n.play),
            level(n.attention),
            m.affection,
            stage,
            played,
            m.treats_today
        );
        if let Some(w) = &self.mood_word {
            c.push_str(&format!(" · mood: {w}"));
        }
        if with_notes && !self.notes.is_empty() {
            c.push_str(" · you remember: ");
            c.push_str(&self.notes.join("; "));
        }
        c.push(']');
        c
    }

    fn send_chat(&mut self, cat: &Cat, input: &Input, text: &str) {
        if !self.cfg.ai_cloud {
            chat::append("⚠", tr("Gespräche sind im Menü ausgeschaltet.", "Talking is switched off in the menu."));
            return;
        }
        if self.busy[2] {
            chat::append("…", tr("Sie überlegt noch.", "She's still thinking."));
            return;
        }
        if !self.allowed(Stage3::Chat) {
            chat::append("⚠", tr("Genug geredet für diese Stunde.", "Enough talking for this hour."));
            return;
        }
        let Some(key) = self.key() else {
            self.open_chat();
            return;
        };
        chat::append(tr("Du", "You"), text);
        let today = {
            let mut st = SYSTEMTIME::default();
            unsafe { GetLocalTime(&mut st) };
            st.wYear as i64 * 400 + st.wMonth as i64 * 32 + st.wDay as i64
        };
        // A new day: a new conversation (what matters is in the notes).
        if today != self.history_day {
            self.history.clear();
            self.history_day = today;
        }
        while self.history.len() > MAX_HISTORY {
            self.history.drain(..2);
        }
        let sent = format!("{}\n\n{}", self.context_line(cat, input, self.history.is_empty()), text.trim());
        let mut messages = String::from("[");
        for (user, t) in &self.history {
            messages.push_str(&format!("{{\"role\":\"{}\",\"content\":{}}},", if *user { "user" } else { "assistant" }, quote(t)));
        }
        messages.push_str(&format!("{{\"role\":\"user\",\"content\":{}}}]", quote(&sent)));
        let system = self.persona(cat);
        let wanted = self.models[2].clone().unwrap_or_else(|| self.cfg.ai_cloud_model.clone());
        let log = format!("→ Claude: system={} messages={messages}", quote(&system));
        let started = self.spawn(Stage3::Chat, Job::Chat { sent }, log, move || match claude_model(&key, &wanted) {
            Ok(m) => {
                let r = claude_chat(&key, &m, &system, &messages);
                (Some(m), r)
            }
            Err(e) => (None, Err(e)),
        });
        if !started {
            chat::append("⚠", tr("Gerade nicht möglich.", "Not possible right now."));
        }
    }

    fn chat_reply(&mut self, body: &str, sent: &str, fx: &mut Effects) {
        let Some(v) = json::parse(body) else {
            chat::append("⚠", tr("Unlesbare Antwort.", "Unreadable answer."));
            return;
        };
        if v.get("stop_reason").and_then(|s| s.str()) == Some("refusal") {
            chat::append(&self.cfg.name, tr("*legt den Kopf schief und schaut dich nur an*", "*tilts her head and just looks at you*"));
            return;
        }
        let text: String = v.get("content").map(|c| c.arr().iter().filter(|b| b.get("type").and_then(|t| t.str()) == Some("text")).filter_map(|b| b.get("text").and_then(|t| t.str())).collect::<Vec<_>>().join("")).unwrap_or_default();
        if text.trim().is_empty() {
            chat::append(&self.cfg.name, "*mrrp?*");
            return;
        }
        let r = json::find_object(&text);
        let reply = r.as_ref().and_then(|o| o.get("reply")).and_then(|x| x.str()).map(String::from).unwrap_or_else(|| text.trim().to_string());
        chat::append(&self.cfg.name, &reply);
        // The conversation is kept as it was sent (so the next request starts the same way).
        self.history.push((true, sent.to_string()));
        self.history.push((false, text.trim().to_string()));
        if let Some(o) = r {
            if let Some(m) = o.get("mood").and_then(|m| m.str()) {
                let w: String = m.trim().chars().take(24).collect();
                if !w.is_empty() {
                    self.mood_word = Some(w);
                }
            }
            if let Some(n) = o.get("remember").and_then(|m| m.str()) {
                let n: String = n.replace(['\n', '\r'], " ").trim().chars().take(140).collect();
                if n.chars().count() >= 4 && !self.notes.contains(&n) {
                    self.notes.push(n);
                    if self.notes.len() > MAX_NOTES {
                        self.notes.remove(0);
                    }
                }
            }
            match o.get("action").and_then(|a| a.str()).unwrap_or("none") {
                "come" => fx.call = true,
                "play" => fx.weights = Some(vec![(Kind::Invite, 1.6), (Kind::Hunt, 1.3), (Kind::Zoomies, 1.2)]),
                "nap" => fx.weights = Some(vec![(Kind::Nap, 1.6), (Kind::Rest, 1.2)]),
                "groom" => fx.weights = Some(vec![(Kind::Groom, 1.6)]),
                "explore" => fx.weights = Some(vec![(Kind::Explore, 1.6)]),
                _ => {}
            }
        }
        self.save();
    }

    // ---- menu --------------------------------------------------------------------------------

    pub fn menu(&self) -> Vec<Item> {
        let c = &self.cfg;
        let mut m = Vec::new();
        if !(c.ai_local || c.ai_vision || c.ai_cloud) {
            m.push(Item::Label(tr("Alles hier ist aus, bis du es einschaltest.", "Everything here is off until you switch it on.").into()));
            m.push(Item::Separator);
        }
        m.push(Item::Check(ID_LOCAL, tr("Stimmung über ein lokales Modell (Ollama)", "Mood from a local model (Ollama)").into(), c.ai_local));
        if c.ai_local {
            m.push(Item::Check(ID_BUBBLES, tr("Gedankenblasen in Pausen", "Thought bubbles in pauses").into(), c.ai_bubbles));
            if !self.status[0].is_empty() {
                m.push(Item::Label(format!("   {}", self.status[0])));
            }
        }
        m.push(Item::Check(ID_VISION, tr("Bildschirm neben ihr ansehen (lokal)", "Look at the screen next to her (local)").into(), c.ai_vision));
        if c.ai_vision && !self.status[1].is_empty() {
            m.push(Item::Label(format!("   {}", self.status[1])));
        }
        m.push(Item::Check(ID_CLOUD, tr("Gespräche über Claude (Cloud)", "Talking through Claude (cloud)").into(), c.ai_cloud));
        if c.ai_cloud {
            let talk = if english() { format!("Talk to {} …", c.name) } else { format!("Mit {} reden …", c.name) };
            m.push(Item::Action(ID_TALK, talk, true));
            m.push(Item::Action(ID_KEY, tr("API-Schlüssel ändern …", "Change API key …").into(), true));
            if !self.status[2].is_empty() {
                m.push(Item::Label(format!("   {}", self.status[2])));
            }
        }
        m.push(Item::Separator);
        let used: usize = self.sent.iter().map(|q| q.iter().filter(|t| t.elapsed() < Duration::from_secs(3600)).count()).sum();
        m.push(Item::Label(format!("{}: {}", tr("Anfragen in der letzten Stunde", "Requests in the last hour"), used)));
        m.push(Item::Action(ID_LOG, tr("Protokoll ansehen (ki.log)", "View the log (ki.log)").into(), true));
        m.push(Item::Action(ID_FORGET, tr("Erinnerungen löschen", "Delete memories").into(), !self.notes.is_empty() || !self.history.is_empty()));
        m
    }

    fn consent(&self, text: &str) -> bool {
        let title = wide(tr("KI einschalten", "Switch on AI"));
        unsafe { MessageBoxW(0, wide(text).as_ptr(), title.as_ptr(), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES }
    }

    /// A menu command; a changed configuration is returned for the host to apply and save.
    pub fn command(&mut self, id: u32, cfg: &Config) -> Option<Config> {
        let mut c = cfg.clone();
        match id {
            ID_LOCAL => {
                if !c.ai_local
                    && !self.consent(tr(
                        "Ein Sprachmodell auf diesem PC (Ollama, http://127.0.0.1:11434) bekommt dann ab und zu: Uhrzeit, wie lange du schon arbeitest oder Pause machst, den Namen des Programms im Vordergrund (nicht den Fenstertitel) und ihre Stimmung. Nichts verlässt den PC. Höchstens so viele Anfragen pro Stunde, wie in katze.ini steht; jede steht in ki.log.\n\nEinschalten?",
                        "A language model on this PC (Ollama, http://127.0.0.1:11434) then gets, now and then: the time, how long you have been working or pausing, the name of the program in front (not the window title) and her mood. Nothing leaves the PC. At most as many requests per hour as katze.ini says; each one is in ki.log.\n\nSwitch on?",
                    ))
                {
                    return None;
                }
                c.ai_local = !c.ai_local;
                self.next_mood = Instant::now() + Duration::from_secs(5);
            }
            ID_BUBBLES => c.ai_bubbles = !c.ai_bubbles,
            ID_VISION => {
                if !c.ai_vision
                    && !self.consent(tr(
                        "Ein Bildmodell auf diesem PC (Ollama) sieht dann ab und zu einen kleinen, verkleinerten Ausschnitt des Bildschirms rund um die Katze, damit sie etwa einem Ball in einem Video nachschauen kann. Der Ausschnitt bleibt im Speicher, wird nie gespeichert und nur an 127.0.0.1 geschickt. Während sie hinsieht, trägt das Symbol im Infobereich einen Punkt.\n\nEinschalten?",
                        "A vision model on this PC (Ollama) then sees, now and then, a small scaled-down crop of the screen around the cat, so she can watch a ball in a video, for example. The crop stays in memory, is never saved and is only sent to 127.0.0.1. While she looks, the tray icon shows a dot.\n\nSwitch on?",
                    ))
                {
                    return None;
                }
                c.ai_vision = !c.ai_vision;
                self.next_vision = Instant::now() + Duration::from_secs(10);
            }
            ID_CLOUD => {
                if !c.ai_cloud
                    && !self.consent(tr(
                        "Gespräche mit der Katze laufen dann über Claude (Anthropic, Cloud). Gesendet wird nur, was du im Gesprächsfenster schreibst, dazu ihre Stimmung, die Uhrzeit und ein paar Notizen, die sie sich über frühere Gespräche gemerkt hat. Nie Bildschirminhalte oder Fenstertitel. Es braucht einen eigenen API-Schlüssel (kostenpflichtig); er wird verschlüsselt für deinen Windows-Benutzer gespeichert.\n\nEinschalten?",
                        "Talking with the cat then goes through Claude (Anthropic, cloud). Only what you write in the chat window is sent, with her mood, the time and a few notes she kept from earlier chats. Never screen content or window titles. It needs your own API key (paid); it is stored encrypted for your Windows user.\n\nSwitch on?",
                    ))
                {
                    return None;
                }
                c.ai_cloud = !c.ai_cloud;
                if c.ai_cloud {
                    self.cfg.ai_cloud = true;
                    self.open_chat();
                }
            }
            ID_TALK => {
                self.open_chat();
                return None;
            }
            ID_KEY => {
                let _ = std::fs::remove_file(self.dir.join(KEY_FILE));
                self.key = None;
                self.open_chat();
                return None;
            }
            ID_LOG => {
                let path = self.dir.join("ki.log");
                if !path.exists() {
                    append_log(&self.dir, "Protokoll angelegt");
                }
                unsafe { ShellExecuteW(0, wide("open").as_ptr(), wide("notepad.exe").as_ptr(), wide(&format!("\"{}\"", path.display())).as_ptr(), std::ptr::null(), SW_SHOWNORMAL) };
                return None;
            }
            ID_FORGET => {
                self.forget();
                return None;
            }
            _ => return None,
        }
        Some(c)
    }

    pub fn shutdown(&mut self) {
        self.save();
        chat::close();
    }
}

fn vision_prompt() -> String {
    "This is a small part of a computer screen, next to a cat. Is there anything in it a cat would want to watch or chase: a ball, a bird, a mouse, a fish, an insect, a small animal, a moving dot? \
     Answer only with JSON: {\"interest\": 0.0, \"x\": 0.5, \"y\": 0.5, \"thing\": \"one word\"}. interest from 0 (nothing) to 1 (irresistible); x and y from 0 to 1 = where it is (0,0 = top left)."
        .to_string()
}

/// What the person typed, without the context line in front.
fn strip_context(sent: &str) -> String {
    match sent.split_once("]\n\n") {
        Some((_, t)) if sent.starts_with('[') => t.to_string(),
        _ => sent.to_string(),
    }
}

/// The cat's words from a stored answer.
fn reply_text(stored: &str) -> String {
    json::find_object(stored).and_then(|o| o.get("reply").and_then(|r| r.str()).map(String::from)).unwrap_or_else(|| stored.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_this_pc_is_local() {
        assert!(is_local("http://127.0.0.1:11434"));
        assert!(is_local("http://localhost:11434/"));
        assert!(is_local("http://[::1]:11434"));
        assert!(!is_local("http://192.168.0.5:11434"));
        assert!(!is_local("https://example.com"));
        assert!(!is_local("http://localhost.example.com"));
    }

    #[test]
    fn urls_split() {
        let u = split_url("http://127.0.0.1:11434/api/tags").unwrap();
        assert_eq!((u.secure, u.host.as_str(), u.port, u.path.as_str()), (false, "127.0.0.1", 11434, "/api/tags"));
        let u = split_url("https://api.anthropic.com/v1/messages").unwrap();
        assert_eq!((u.secure, u.port), (true, 443));
    }

    #[test]
    fn stored_chat_reads_back() {
        assert_eq!(strip_context("[Montag 10:00 · x]\n\nHallo Minka"), "Hallo Minka");
        assert_eq!(reply_text("{\"reply\":\"Mrrp!\",\"action\":\"none\",\"mood\":\"froh\",\"remember\":\"\"}"), "Mrrp!");
    }
}
