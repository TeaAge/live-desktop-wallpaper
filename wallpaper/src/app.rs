//! The wallpaper program: window behind the desktop icons, frame loop, tray menu.
//!
//! Everything runs on one thread. Window procedures only queue [`Event`]s; the loop handles
//! them, so no state is borrowed re-entrantly (the tray menu runs a modal message loop).

use std::cell::RefCell;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use windmill_core::{Config, Rotation, StartMode, Windmill, STYLES};

use crate::desktop::{self, Cover, CoverCheck};
use crate::install::{self, CTRL_CLASS, WM_RELOAD_SETTINGS};
use crate::library::{self, Entry, Kind};
use crate::picture::{self, Picture};
use crate::video::{Fit, VideoPlayer};
use crate::mesh::Painter;
use crate::render::{write_bmp, GlRenderer};
use crate::progress::{self, Progress};
use crate::settings::{self, minutes, number, Settings, FPS_CHOICES, GLOW_CHOICES, POINT_CHOICES, RESEED_CHOICES, SPEED_CHOICES, STYLE_CYCLE_CHOICES, TRAIL_CHOICES};
use crate::vblank::VBlankPacer;
use crate::win32::*;

const SURFACE_CLASS: &str = "WindmillWallpaperSurface";
const WM_TRAY: u32 = WM_APP + 1;
const MANUAL_FADE: f32 = 0.6;
const AUTO_FADE: f32 = 2.5;

// ---- events from window procedures ---------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Event {
    Menu,
    Quit,
    TaskbarCreated,
    DisplayChanged,
    SurfaceLost(HWND),
    Redraw,
    Key(u32),
    Recheck,
    ReloadSettings,
}

thread_local! {
    static EVENTS: RefCell<Vec<Event>> = const { RefCell::new(Vec::new()) };
}
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

fn push(e: Event) {
    EVENTS.with(|q| q.borrow_mut().push(e));
}

fn take_events() -> Vec<Event> {
    EVENTS.with(|q| std::mem::take(&mut *q.borrow_mut()))
}

unsafe extern "system" fn ctrl_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TRAY => {
            let m = (lp as u32) & 0xFFFF;
            if m == WM_RBUTTONUP || m == WM_LBUTTONUP {
                push(Event::Menu);
            }
            0
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => {
            push(Event::DisplayChanged);
            0
        }
        WM_CLOSE => {
            push(Event::Quit);
            0
        }
        WM_RELOAD_SETTINGS => {
            push(Event::ReloadSettings);
            0
        }
        WM_ENDSESSION => {
            if wp != 0 {
                push(Event::Quit);
            }
            0
        }
        _ if msg != 0 && msg == TASKBAR_CREATED.load(Ordering::Relaxed) => {
            push(Event::TaskbarCreated);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe extern "system" fn surface_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            ValidateRect(hwnd, std::ptr::null());
            push(Event::Redraw);
            0
        }
        WM_DESTROY => {
            push(Event::SurfaceLost(hwnd));
            0
        }
        WM_CLOSE => {
            push(Event::Quit);
            0
        }
        WM_KEYDOWN => {
            push(Event::Key(wp as u32));
            0
        }
        WM_RBUTTONUP => {
            push(Event::Menu);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe extern "system" fn win_event(_: HWINEVENTHOOK, _: u32, _: HWND, object: i32, _: i32, _: u32, _: u32) {
    if object == 0 {
        push(Event::Recheck);
    }
}

// ---- log -----------------------------------------------------------------------------------

static LOG: OnceLock<(PathBuf, Instant)> = OnceLock::new();

fn log(msg: &str) {
    let Some((path, start)) = LOG.get() else { return };
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "[{:>9.2}] {}", start.elapsed().as_secs_f64(), msg);
    }
}

/// Start a fresh log file. Test runs and diagnosis get their own file, so they never wipe
/// the running wallpaper's log.
fn init_log(name: &str) {
    let dir = settings::dir();
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join(name);
    let _ = std::fs::write(&path, "");
    let _ = LOG.set((path, Instant::now()));
}

fn message_box(text: &str, error: bool) {
    let flags = if error { MB_OK | MB_ICONERROR } else { MB_OK | MB_ICONINFORMATION };
    unsafe { MessageBoxW(0, wide(text).as_ptr(), wide("Windmühle").as_ptr(), flags) };
}

// ---- command line --------------------------------------------------------------------------

#[derive(Default)]
struct Args {
    window: bool,
    quit: bool,
    uninstall: bool,
    diagnose: bool,
    screenshot: Option<PathBuf>,
    frames: u32,
    style: Option<usize>,
    preroll: f64,
    /// Debug: start as if the wallpaper had already run this many hours (exact fast-forward).
    hours: Option<f64>,
    size: Option<(i32, i32)>,
    /// Show this instead of the configured wallpaper (`windmuehle` or a media file).
    scene: Option<String>,
}

impl Args {
    fn parse() -> Result<Self, String> {
        let mut a = Args { frames: 90, ..Default::default() };
        let mut it = std::env::args().skip(1);
        while let Some(arg) = it.next() {
            let mut value = |name: &str| it.next().ok_or(format!("{name} braucht einen Wert"));
            match arg.as_str() {
                "--hintergrund" | "--background" => {}
                "--deinstallieren" | "--uninstall" => a.uninstall = true,
                "--fenster" | "--window" => a.window = true,
                "--beenden" | "--quit" => a.quit = true,
                "--diagnose" => a.diagnose = true,
                "--screenshot" => a.screenshot = Some(PathBuf::from(value("--screenshot")?)),
                "--frames" => a.frames = value("--frames")?.parse().map_err(|_| "--frames: Zahl erwartet")?,
                "--stil" | "--style" => {
                    let n: usize = value("--stil")?.parse().map_err(|_| "--stil: Zahl erwartet")?;
                    a.style = Some(n.clamp(1, STYLES.len()) - 1);
                }
                "--szene" | "--scene" => a.scene = Some(value("--szene")?),
                "--stunden" => a.hours = Some(value("--stunden")?.replace(',', ".").parse().map_err(|_| "--stunden: Zahl erwartet")?),
                "--vorlauf" => a.preroll = value("--vorlauf")?.parse().map_err(|_| "--vorlauf: Sekunden erwartet")?,
                "--groesse" | "--size" => {
                    let v = value("--groesse")?;
                    let (w, h) = v.split_once('x').ok_or("--groesse: BREITExHÖHE erwartet")?;
                    a.size = Some((w.parse().map_err(|_| "--groesse")?, h.parse().map_err(|_| "--groesse")?));
                }
                other => return Err(format!("Unbekannte Option: {other}")),
            }
        }
        Ok(a)
    }
}

// ---- the drawing surface -------------------------------------------------------------------

type SwapInterval = unsafe extern "system" fn(i32) -> BOOL;
type ChoosePixelFormatArb = unsafe extern "system" fn(HDC, *const i32, *const f32, u32, *mut i32, *mut u32) -> BOOL;

const MSAA_SAMPLES: i32 = 4;

struct Surface {
    hwnd: HWND,
    hdc: HDC,
    glrc: HGLRC,
    gl: Option<GlRenderer>,
    /// Desktop layer we are a child of (0 in window mode).
    parent: HWND,
    pw: i32,
    ph: i32,
    swap_interval: Option<SwapInterval>,
    samples: i32,
    /// Video wallpapers draw with D3D11 instead of OpenGL.
    video: Option<VideoPlayer>,
}

fn basic_pfd() -> PIXELFORMATDESCRIPTOR {
    PIXELFORMATDESCRIPTOR {
        nSize: std::mem::size_of::<PIXELFORMATDESCRIPTOR>() as u16,
        nVersion: 1,
        dwFlags: PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER | PFD_SUPPORT_COMPOSITION,
        cColorBits: 32,
        cAlphaBits: 8,
        ..Default::default()
    }
}

/// A WGL extension function, if the current context's driver has it.
unsafe fn wgl_proc(name: &[u8]) -> Option<*const std::ffi::c_void> {
    let f = wglGetProcAddress(name.as_ptr());
    match f as isize {
        -1 | 0..=3 => None,
        _ => Some(f),
    }
}

/// A multisampled pixel format for `target`, found through a throwaway window and context
/// (the extension that lists such formats needs a current context first).
unsafe fn multisample_format(hinst: HINSTANCE, target: HDC) -> Option<(i32, i32)> {
    let tmp = CreateWindowExW(
        0,
        wide(SURFACE_CLASS).as_ptr(),
        std::ptr::null(),
        WS_POPUP,
        0,
        0,
        8,
        8,
        0,
        0,
        hinst,
        std::ptr::null_mut(),
    );
    if tmp == 0 {
        return None;
    }
    let dc = GetDC(tmp);
    let pfd = basic_pfd();
    let mut found = None;
    let f = ChoosePixelFormat(dc, &pfd);
    if f != 0 && SetPixelFormat(dc, f, &pfd) != 0 {
        let rc = wglCreateContext(dc);
        if rc != 0 && wglMakeCurrent(dc, rc) != 0 {
            if let Some(p) = wgl_proc(b"wglChoosePixelFormatARB\0") {
                let choose = std::mem::transmute::<*const std::ffi::c_void, ChoosePixelFormatArb>(p);
                for samples in [MSAA_SAMPLES, 2] {
                    let attrs = [
                        0x2001, 1, // WGL_DRAW_TO_WINDOW_ARB
                        0x2010, 1, // WGL_SUPPORT_OPENGL_ARB
                        0x2011, 1, // WGL_DOUBLE_BUFFER_ARB
                        0x2013, 0x202B, // WGL_PIXEL_TYPE_ARB = RGBA
                        0x2014, 24, // WGL_COLOR_BITS_ARB
                        0x201B, 8, // WGL_ALPHA_BITS_ARB
                        0x2041, 1, // WGL_SAMPLE_BUFFERS_ARB
                        0x2042, samples, // WGL_SAMPLES_ARB
                        0,
                    ];
                    let (mut format, mut count) = (0, 0u32);
                    if choose(target, attrs.as_ptr(), std::ptr::null(), 1, &mut format, &mut count) != 0 && count > 0 {
                        found = Some((format, samples));
                        break;
                    }
                }
            }
            wglMakeCurrent(0, 0);
        }
        if rc != 0 {
            wglDeleteContext(rc);
        }
    }
    ReleaseDC(tmp, dc);
    DestroyWindow(tmp);
    found
}

impl Surface {
    /// `msaa`: smooth edges (the windmill); pictures do not need it.
    unsafe fn init_gl(hinst: HINSTANCE, hwnd: HWND, parent: HWND, pw: i32, ph: i32, msaa: bool) -> Result<Self, String> {
        let hdc = GetDC(hwnd);
        let pfd = basic_pfd();
        let (format, samples) = match msaa.then(|| multisample_format(hinst, hdc)).flatten() {
            Some(f) => f,
            None => (ChoosePixelFormat(hdc, &pfd), 0),
        };
        if format == 0 || SetPixelFormat(hdc, format, &pfd) == 0 {
            return Err("Kein passendes Pixelformat für OpenGL".into());
        }
        let glrc = wglCreateContext(hdc);
        if glrc == 0 || wglMakeCurrent(hdc, glrc) == 0 {
            return Err("OpenGL-Kontext konnte nicht erstellt werden".into());
        }
        let swap_interval =
            wgl_proc(b"wglSwapIntervalEXT\0").map(|f| std::mem::transmute::<*const std::ffi::c_void, SwapInterval>(f));
        let gl = GlRenderer::new();
        Ok(Self { hwnd, hdc, glrc, gl: Some(gl), parent, pw, ph, swap_interval, samples, video: None })
    }

    unsafe fn init_video(hwnd: HWND, parent: HWND, pw: i32, ph: i32, path: &Path, fit: Fit) -> Result<Self, String> {
        let video = VideoPlayer::new(hwnd, pw as u32, ph as u32, path, fit)?;
        Ok(Self { hwnd, hdc: 0, glrc: 0, gl: None, parent, pw, ph, swap_interval: None, samples: 0, video: Some(video) })
    }

    unsafe fn destroy(mut self) {
        drop(self.video.take());
        drop(self.gl.take());
        if self.glrc != 0 {
            wglMakeCurrent(0, 0);
            wglDeleteContext(self.glrc);
        }
        if IsWindow(self.hwnd) != 0 {
            if self.hdc != 0 {
                ReleaseDC(self.hwnd, self.hdc);
            }
            DestroyWindow(self.hwnd);
        }
    }
}

// ---- menu ----------------------------------------------------------------------------------

const ID_STYLE: u32 = 100;
const ID_POINTS: u32 = 200;
const ID_SPEED: u32 = 300;
const ID_CLOCKWISE: u32 = 400;
const ID_COUNTER: u32 = 401;
const ID_START: u32 = 410;
const ID_TRAIL: u32 = 420;
const ID_GLOW: u32 = 440;
const ID_FPS: u32 = 460;
const ID_RESEED: u32 = 480;
const ID_STYLE_CYCLE: u32 = 500;
const ID_NEW_POINTS: u32 = 600;
const ID_PAUSE: u32 = 601;
const ID_PAUSE_COVERED: u32 = 602;
const ID_AUTOSTART: u32 = 603;
const ID_PROGRESS: u32 = 520;
const ID_PROGRESS_RESET: u32 = 521;
const ID_PROGRESS_FROM_START: u32 = 540;
const ID_PROGRESS_FROM_BOOT: u32 = 541;
const ID_SETTINGS: u32 = 604;
const ID_FIT: u32 = 610;
const ID_SCENE: u32 = 1000;
const ID_QUIT: u32 = 699;

struct Menu(HMENU);

impl Menu {
    fn new() -> Self {
        Self(unsafe { CreatePopupMenu() })
    }
    fn item(&self, id: u32, text: &str, checked: bool, radio: bool) {
        let mut flags = MF_STRING;
        if checked {
            flags |= MF_CHECKED;
        }
        if radio {
            flags |= MFT_RADIOCHECK;
        }
        unsafe { AppendMenuW(self.0, flags, id as usize, wide(text).as_ptr()) };
    }
    fn label(&self, text: &str) {
        unsafe { AppendMenuW(self.0, MF_STRING | MF_GRAYED, 0, wide(text).as_ptr()) };
    }
    fn separator(&self) {
        unsafe { AppendMenuW(self.0, MF_SEPARATOR, 0, std::ptr::null()) };
    }
    fn submenu(&self, text: &str, sub: Menu) {
        unsafe { AppendMenuW(self.0, MF_POPUP, sub.0 as usize, wide(text).as_ptr()) };
    }
}

/// Whether the autostart entry starts this exe.
fn autostart_here() -> bool {
    std::env::current_exe().is_ok_and(|exe| install::autostart_for(&exe))
}

fn random_seed() -> u64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64);
    let mut z = nanos.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    (z ^ (z >> 31)) & 0xFFFF_FFFF
}

// ---- the app -------------------------------------------------------------------------------

enum Change {
    Style(usize),
    Reset,
}

/// What the wallpaper shows.
#[derive(Clone, Debug, PartialEq)]
enum Scene {
    Windmill,
    Video(PathBuf),
    /// Image or GIF.
    Picture(PathBuf),
}

struct App {
    args: Args,
    wallpaper: bool,
    settings: Settings,
    ini: PathBuf,
    hinst: HINSTANCE,
    ctrl: HWND,
    icon: HICON,
    tray_added: bool,
    hook: HWINEVENTHOOK,
    surface: Option<Surface>,
    pacer: Option<VBlankPacer>,
    reattach_at: Option<Instant>,
    sim: Windmill,
    painter: Painter,
    scene: Scene,
    scene_title: String,
    scene_error: Option<String>,
    picture: Option<Picture>,
    picture_frame: usize,
    picture_due: Instant,
    /// Scenes offered in the tray menu (setting values), by menu position.
    menu_scenes: Vec<String>,
    next_catch_up: Instant,
    /// High-resolution waitable timer for picture frames (0 = not made yet, -1 = unavailable).
    timer: HANDLE,
    monitor: RECT,
    scale: f32,
    refresh: u32,
    cover: CoverCheck,
    covered: Option<Cover>,
    next_cover_check: Instant,
    next_tip: Instant,
    user_paused: bool,
    redraw: bool,
    pending: Option<(Change, f32)>,
    fade: f32,
    fade_seconds: f32,
    clock: Instant,
    /// Hit-driven progress display.
    progress: Progress,
    /// Simulated seconds so far, counted on the same clock as [`App::target_time`].
    sim_elapsed: f64,
    /// Seconds added to the wall clock: uptime at start ("since Windows start"), debug hours.
    time_offset: f64,
    paused_total: Duration,
    pause_start: Option<Instant>,
    last_frame: Instant,
    next_frame: Instant,
    frame_dt: f64,
    vsync: bool,
    hires_timer: bool,
    since_reseed: f64,
    since_style: f64,
    frames: u64,
    quit: bool,
}

fn sim_config(s: &Settings) -> Config {
    Config {
        num_points: s.points,
        seed: s.seed,
        start_mode: StartMode::from_u32(s.start),
        speed: s.speed.to_radians(),
        rotation: if s.clockwise { Rotation::Clockwise } else { Rotation::CounterClockwise },
        trail_seconds: s.trail,
        max_sounds_per_sec: 0.0,
        ..Config::default()
    }
}

pub fn run() {
    // Without arguments (double-click, Start menu) the settings window opens; the wallpaper
    // itself runs with --hintergrund (autostart, "Starten" in the settings window).
    if std::env::args().len() <= 1 {
        crate::launcher::run();
        return;
    }
    let args = match Args::parse() {
        Ok(a) => a,
        Err(e) => {
            message_box(
                &format!(
                    "{e}\n\nOhne Optionen öffnen sich die Einstellungen.\n\nOptionen:\n  --hintergrund        als Hintergrundbild starten\n  --deinstallieren     Windmühle entfernen\n  --fenster            in einem normalen Fenster statt als Hintergrund\n  --beenden            laufende Windmühle beenden\n  --stil N             mit Stil N starten (1-{})\n  --screenshot DATEI   nach --frames Bildern als BMP speichern und beenden\n  --vorlauf S          vorher S Sekunden simulieren\n  --stunden H          so starten, als liefe sie schon H Stunden\n  --groesse BxH        Fenstergröße\n  --szene X            X zeigen: windmuehle oder eine Video-, Bild- oder GIF-Datei\n  --diagnose           prüfen, welche Fenster den Desktop verdecken",
                    STYLES.len()
                ),
                true,
            );
            return;
        }
    };
    if args.quit {
        install::stop_wallpaper();
        return;
    }
    if args.uninstall {
        crate::launcher::uninstall_interactive();
        return;
    }
    unsafe { SetProcessDPIAware() };
    if args.diagnose {
        init_log("diagnose.log");
        diagnose();
        return;
    }
    init_log(if args.window { "fenster.log" } else { "wallpaper.log" });
    let wallpaper = !args.window;
    if wallpaper {
        let mutex = unsafe { CreateMutexW(std::ptr::null(), 0, wide("Local\\WindmillWallpaper").as_ptr()) };
        if mutex != 0 && unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            message_box("Die Windmühle läuft schon.\nDas Menü steckt im Symbol unten rechts im Infobereich der Taskleiste.", false);
            return;
        }
        // The mutex handle lives until the process exits.
    }
    match App::new(args, wallpaper) {
        Ok(mut app) => app.run(),
        Err(e) => {
            log(&format!("Start fehlgeschlagen: {e}"));
            message_box(&format!("Die Windmühle konnte nicht starten:\n{e}"), true);
        }
    }
}

fn diagnose() {
    let monitor = desktop::primary_monitor();
    let (scale, hz) = desktop::display_info();
    log(&format!("Monitor {monitor:?}, Skalierung {scale}, {hz} Hz"));
    match unsafe { desktop::find_host() } {
        Some(h) => log(&format!("Hintergrund-Ebene: {:#x} (in Progman: {})", h.parent, h.inside_progman)),
        None => log("Hintergrund-Ebene: nicht gefunden"),
    }
    let check = CoverCheck::new();
    let (cover, lines) = check.diagnose(monitor);
    for l in lines {
        log(&l);
    }
    log(&format!("Ergebnis: {cover:?}"));
}

impl App {
    fn new(args: Args, wallpaper: bool) -> Result<Self, String> {
        let ini = settings::path();
        let mut settings = Settings::load(&ini);
        if let Some(s) = args.style {
            settings.style = s;
        }
        let hinst = unsafe { GetModuleHandleW(std::ptr::null()) };
        unsafe {
            let cursor = LoadCursorW(0, 32512 as *const u16);
            let ctrl_class = wide(CTRL_CLASS);
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: Some(ctrl_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinst,
                hIcon: 0,
                hCursor: cursor,
                hbrBackground: 0,
                lpszMenuName: std::ptr::null(),
                lpszClassName: ctrl_class.as_ptr(),
                hIconSm: 0,
            };
            RegisterClassExW(&wc);
            let surface_class = wide(SURFACE_CLASS);
            let wc = WNDCLASSEXW {
                style: CS_OWNDC | CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(surface_proc),
                lpszClassName: surface_class.as_ptr(),
                ..wc
            };
            RegisterClassExW(&wc);
            TASKBAR_CREATED.store(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()), Ordering::Relaxed);
        }
        let ctrl = unsafe {
            CreateWindowExW(
                0,
                wide(CTRL_CLASS).as_ptr(),
                wide("Windmühle").as_ptr(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                0,
                0,
                hinst,
                std::ptr::null_mut(),
            )
        };
        if ctrl == 0 {
            return Err("Steuerfenster konnte nicht erstellt werden".into());
        }

        let monitor = desktop::primary_monitor();
        let (scale, refresh) = desktop::display_info();
        let (pw, ph) = if wallpaper { (monitor.width(), monitor.height()) } else { args.size.unwrap_or((1280, 720)) };
        let (w, h) = (pw as f32 / scale, ph as f32 / scale);
        let style = &STYLES[settings.style];
        let mut sim = Windmill::new(sim_config(&settings), w as f64, h as f64);
        sim.apply_style(style);
        let painter = Painter::new(w, h, 1.0 / scale, style);
        let now = Instant::now();
        let icon = desktop::make_icon(unsafe { GetSystemMetrics(SM_CXSMICON) });

        let mut app = Self {
            args,
            wallpaper,
            settings,
            ini,
            hinst,
            ctrl,
            icon,
            tray_added: false,
            hook: 0,
            surface: None,
            pacer: None,
            reattach_at: None,
            sim,
            painter,
            scene: Scene::Windmill,
            scene_title: "Windmühle".into(),
            scene_error: None,
            picture: None,
            picture_frame: 0,
            picture_due: now,
            menu_scenes: Vec::new(),
            next_catch_up: now,
            timer: 0,
            monitor,
            scale,
            refresh,
            cover: CoverCheck::new(),
            covered: None,
            next_cover_check: now,
            next_tip: now,
            user_paused: false,
            redraw: true,
            pending: None,
            fade: 0.0,
            fade_seconds: MANUAL_FADE,
            clock: now,
            progress: Progress::new(0),
            sim_elapsed: 0.0,
            time_offset: 0.0,
            paused_total: Duration::ZERO,
            pause_start: None,
            last_frame: now,
            next_frame: now,
            frame_dt: 1.0 / 60.0,
            vsync: false,
            hires_timer: false,
            since_reseed: 0.0,
            since_style: 0.0,
            frames: 0,
            quit: false,
        };
        log(&format!(
            "Start: Modus {}, Monitor {}x{} bei ({}, {}), Skalierung {}, {} Hz",
            if wallpaper { "Hintergrund" } else { "Fenster" },
            monitor.width(),
            monitor.height(),
            monitor.left,
            monitor.top,
            scale,
            refresh
        ));
        unsafe { CoInitializeEx(std::ptr::null_mut(), 0) }; // COINIT_MULTITHREADED, for media
        app.load_scene();
        if let Err(e) = app.attach() {
            if !wallpaper {
                return Err(e);
            }
            // Started with Windows: the desktop may not exist yet. Keep trying instead of giving up.
            log(&format!("Anbinden fehlgeschlagen: {e}, versuche es weiter"));
            app.reattach_at = Some(Instant::now() + Duration::from_secs(2));
        }
        if wallpaper {
            app.add_tray();
            app.hook = unsafe {
                SetWinEventHook(
                    EVENT_SYSTEM_FOREGROUND,
                    EVENT_SYSTEM_MINIMIZEEND,
                    0,
                    win_event,
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                )
            };
        }
        app.progress = Progress::new(app.sim.points().len());
        app.time_offset = app.base_offset();
        // Simulate everything up to now, hit by hit (Windows uptime, debug hours).
        app.catch_up();
        Ok(app)
    }

    // ---- surface lifecycle ---------------------------------------------------------------

    fn attach(&mut self) -> Result<(), String> {
        // Picture pixels are dropped once on the GPU; a new window needs them again.
        if let (Scene::Picture(path), Some(p)) = (&self.scene, &self.picture) {
            if p.frames.is_empty() {
                self.picture = Some(unsafe { picture::load(path) }?);
            }
        }
        let mut surface = unsafe { if self.wallpaper { self.create_wallpaper_surface()? } else { self.create_window_surface()? } };
        if let (Some(gl), Some(p)) = (surface.gl.as_mut(), self.picture.as_mut()) {
            unsafe { gl.set_frames(p.width as i32, p.height as i32, &p.frames) };
            p.frames = Vec::new();
        }
        let gl = match (&surface.gl, &surface.video) {
            (Some(g), _) => g.description.clone(),
            (_, Some(v)) => v.description.clone(),
            _ => String::new(),
        };
        log(&format!(
            "Zeichenfläche {}x{}, Eltern {:#x}, {}x MSAA, {gl}",
            surface.pw, surface.ph, surface.parent, surface.samples
        ));
        if gl.contains("GDI Generic") {
            log("Warnung: kein Grafiktreiber, OpenGL läuft in Software");
        }
        let (pw, ph) = (surface.pw, surface.ph);
        self.surface = Some(surface);
        if self.pacer.is_none() {
            self.pacer = VBlankPacer::new(&desktop::primary_device());
            if self.pacer.is_none() {
                log("Kein Zugriff auf den Bildaufbau des Monitors, Takt per Zeitgeber");
            }
        }
        self.reattach_at = None;
        self.resize_world(pw, ph);
        self.configure_pacing();
        self.redraw = true;
        self.last_frame = Instant::now();
        Ok(())
    }

    unsafe fn create_wallpaper_surface(&self) -> Result<Surface, String> {
        let host = desktop::find_host().ok_or("Der Desktop (Progman) wurde nicht gefunden")?;
        let m = self.monitor;
        let hwnd = CreateWindowExW(
            0,
            wide(SURFACE_CLASS).as_ptr(),
            wide("Windmühle").as_ptr(),
            WS_POPUP,
            m.left,
            m.top,
            m.width(),
            m.height(),
            0,
            0,
            self.hinst,
            std::ptr::null_mut(),
        );
        if hwnd == 0 {
            return Err("Fenster konnte nicht erstellt werden".into());
        }
        SetParent(hwnd, host.parent);
        SetWindowLongPtrW(hwnd, GWL_STYLE, (WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | WS_CLIPCHILDREN) as isize);
        let mut pts = [POINT { x: m.left, y: m.top }, POINT { x: m.right, y: m.bottom }];
        MapWindowPoints(0, host.parent, pts.as_mut_ptr(), 2);
        let (after, z) = if host.inside_progman { (HWND_BOTTOM, 0) } else { (0, SWP_NOZORDER) };
        SetWindowPos(hwnd, after, pts[0].x, pts[0].y, m.width(), m.height(), z | SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED);
        match self.init_surface(hwnd, host.parent, m.width(), m.height()) {
            Ok(s) => Ok(s),
            Err(e) => {
                DestroyWindow(hwnd);
                Err(e)
            }
        }
    }

    unsafe fn create_window_surface(&self) -> Result<Surface, String> {
        let (w, h) = self.args.size.unwrap_or((1280, 720));
        let hwnd = CreateWindowExW(
            0,
            wide(SURFACE_CLASS).as_ptr(),
            wide("Windmühle (Fenster)").as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            w,
            h,
            0,
            0,
            self.hinst,
            std::ptr::null_mut(),
        );
        if hwnd == 0 {
            return Err("Fenster konnte nicht erstellt werden".into());
        }
        let mut r = RECT::default();
        GetClientRect(hwnd, &mut r);
        let s = self.init_surface(hwnd, 0, r.width().max(1), r.height().max(1));
        if s.is_err() {
            DestroyWindow(hwnd);
        }
        s
    }

    /// Set up drawing on a new window for the current scene: D3D11 for videos, else OpenGL.
    unsafe fn init_surface(&self, hwnd: HWND, parent: HWND, pw: i32, ph: i32) -> Result<Surface, String> {
        match &self.scene {
            Scene::Video(path) => Surface::init_video(hwnd, parent, pw, ph, path, Fit::from_u32(self.settings.fit)),
            Scene::Picture(_) => Surface::init_gl(self.hinst, hwnd, parent, pw, ph, false),
            Scene::Windmill => Surface::init_gl(self.hinst, hwnd, parent, pw, ph, true),
        }
    }

    fn detach(&mut self) {
        if let Some(s) = self.surface.take() {
            unsafe { s.destroy() };
        }
    }

    fn resize_world(&mut self, pw: i32, ph: i32) {
        let (w, h) = (pw as f32 / self.scale, ph as f32 / self.scale);
        self.sim.resize(w as f64, h as f64);
        self.painter.resize(w, h, 1.0 / self.scale);
        self.fade = 0.0;
    }

    fn display_changed(&mut self) {
        let monitor = desktop::primary_monitor();
        let (scale, refresh) = desktop::display_info();
        log(&format!("Anzeige geändert: {}x{}, Skalierung {scale}, {refresh} Hz", monitor.width(), monitor.height()));
        let changed = monitor != self.monitor || scale != self.scale;
        self.monitor = monitor;
        self.scale = scale;
        self.refresh = refresh;
        self.pacer = None;
        if self.wallpaper && changed {
            // Rebuild the window: the desktop layer may have changed size and position too.
            self.detach();
            if let Err(e) = self.attach() {
                log(&format!("Neu anbinden fehlgeschlagen: {e}"));
                self.reattach_at = Some(Instant::now() + Duration::from_secs(2));
            }
        } else {
            self.pacer = VBlankPacer::new(&desktop::primary_device());
            self.configure_pacing();
        }
    }

    fn configure_pacing(&mut self) {
        let hz = self.refresh as f64;
        // Videos bring their own frame rate: look for a new frame at every vertical blank.
        let target = if matches!(self.scene, Scene::Video(_)) || self.settings.fps == 0 { hz } else { (self.settings.fps as f64).min(hz) };
        // Present without driver V-Sync (some drivers spin the CPU while waiting) ...
        if let Some(f) = self.surface.as_ref().and_then(|s| s.swap_interval) {
            unsafe { f(0) };
        }
        // ... and pace on every n-th vertical blank instead: perfectly even frames, close to
        // the wanted rate (60 on a 200 Hz display becomes 66.7). Without it, a timer paces.
        let n = (hz / target).round().max(1.0);
        self.vsync = self.pacer.is_some();
        if let Some(p) = &self.pacer {
            p.set_every(n as u32);
        }
        self.frame_dt = if self.vsync { n / hz } else { 1.0 / target };
        log(&format!(
            "Bildrate: {:.1} fps ({})",
            1.0 / self.frame_dt,
            if self.vsync { format!("jeder {}. Bildaufbau bei {} Hz", n, self.refresh) } else { "Zeitgeber".into() }
        ));
    }

    // ---- tray ----------------------------------------------------------------------------

    fn tray_data(&self) -> NOTIFYICONDATAW {
        let mut d: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        d.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        d.hWnd = self.ctrl;
        d.uID = 1;
        d.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        d.uCallbackMessage = WM_TRAY;
        d.hIcon = self.icon;
        let tip = match self.scene {
            Scene::Windmill => format!("Windmühle · {}{}\n{}", self.painter.style().name, self.status_suffix(), self.progress_text()),
            _ => format!("Windmühle · {}{}", self.scene_title, self.status_suffix()),
        };
        for (dst, src) in d.szTip.iter_mut().zip(tip.encode_utf16().take(127)) {
            *dst = src;
        }
        d
    }

    /// Time already passed when the clock starts: Windows uptime if the progress counts from
    /// Windows start, plus debug hours and pre-roll.
    fn base_offset(&self) -> f64 {
        let boot = if self.settings.progress_from_boot {
            let uptime = unsafe { GetTickCount64() } as f64 / 1000.0;
            uptime - self.clock.elapsed().as_secs_f64()
        } else {
            0.0
        };
        boot.max(0.0) + self.args.hours.unwrap_or(0.0) * 3600.0 + self.args.preroll
    }

    /// Where the simulation should be now: the wall clock since start (without manual pauses)
    /// plus the offset. It keeps running while nothing is drawn.
    fn target_time(&self) -> f64 {
        let now = Instant::now();
        let mut paused = self.paused_total;
        if let Some(p) = self.pause_start {
            paused += now - p;
        }
        (now - self.clock).saturating_sub(paused).as_secs_f64() + self.time_offset
    }

    /// Advance the simulation by `dt` seconds exactly (in steps the core accepts), feeding every
    /// hit to the progress display and running the timed automatic changes.
    fn advance(&mut self, dt: f64) {
        let mut left = dt;
        while left > 1e-9 {
            let step = left.min(0.25);
            let grow = progress::grow_hits(self.settings.speed);
            for e in self.sim.step(step) {
                self.progress.hit(e.point, grow);
            }
            self.sim_elapsed += step;
            left -= step;
            self.auto_changes(step);
        }
    }

    /// Bring the simulation up to the clock, e.g. while the desktop is covered.
    fn catch_up(&mut self) {
        let behind = self.target_time() - self.sim_elapsed;
        if behind > 0.0 {
            self.advance(behind);
        }
    }

    fn progress_text(&self) -> String {
        let total = self.target_time().max(0.0) as u64 / 60;
        let since = if self.settings.progress_from_boot { "Windows läuft seit" } else { "Läuft seit" };
        let time = if total >= 60 { format!("{} h {} min", total / 60, total % 60) } else { format!("{total} min") };
        format!("{} · {since} {time}", self.progress.status())
    }

    fn set_paused(&mut self, paused: bool) {
        let now = Instant::now();
        match (paused, self.pause_start) {
            (true, None) => self.pause_start = Some(now),
            (false, Some(p)) => {
                self.paused_total += now - p;
                self.pause_start = None;
            }
            _ => {}
        }
        self.user_paused = paused;
        self.last_frame = now;
    }

    fn status_suffix(&self) -> String {
        if let Some(e) = &self.scene_error {
            format!(" · Fehler: {e}")
        } else if self.user_paused {
            " · pausiert".into()
        } else if let Some(c) = &self.covered {
            format!(" · ruht ({})", c.reason)
        } else {
            String::new()
        }
    }

    fn add_tray(&mut self) {
        let d = self.tray_data();
        self.tray_added = unsafe { Shell_NotifyIconW(NIM_ADD, &d) } != 0;
        if !self.tray_added {
            log("Symbol im Infobereich konnte nicht angelegt werden (Explorer noch nicht bereit?)");
        }
    }

    fn update_tray(&mut self) {
        if self.tray_added {
            let d = self.tray_data();
            unsafe { Shell_NotifyIconW(NIM_MODIFY, &d) };
        }
    }

    fn remove_tray(&mut self) {
        if self.tray_added {
            let d = self.tray_data();
            unsafe { Shell_NotifyIconW(NIM_DELETE, &d) };
            self.tray_added = false;
        }
    }

    fn show_menu(&mut self) {
        let s = &self.settings;
        let root = Menu::new();
        match self.scene {
            Scene::Windmill => {
                root.label(&format!("Windmühle · {}{}", self.painter.style().name, self.status_suffix()));
                root.label(&self.progress_text());
            }
            _ => root.label(&format!("{}{}", self.scene_title, self.status_suffix())),
        }
        root.separator();

        // Background: the library, grouped by kind.
        let entries = library::scan();
        let mut current = library::find(&entries, &s.wallpaper);
        let scenes = Menu::new();
        let mut menu_scenes: Vec<String> = Vec::new();
        let mut last_kind = None;
        let mut listed = entries.clone();
        if let Some(c) = current.take() {
            if !listed.iter().any(|e| e.value.eq_ignore_ascii_case(&c.value)) {
                listed.push(c);
            }
        }
        for e in &listed {
            if last_kind.is_some() && last_kind != Some(e.kind) && menu_scenes.len() < 400 {
                scenes.separator();
            }
            if menu_scenes.len() >= 400 {
                break;
            }
            last_kind = Some(e.kind);
            let id = ID_SCENE + menu_scenes.len() as u32;
            let text = match e.kind {
                Kind::Simulation => e.title.clone(),
                k => format!("{}  ({})", e.title.replace('&', "&&"), k.label()),
            };
            scenes.item(id, &text, e.value.eq_ignore_ascii_case(&s.wallpaper), true);
            menu_scenes.push(e.value.clone());
        }
        root.submenu("Hintergrund", scenes);
        let fit = Menu::new();
        fit.item(ID_FIT, "Füllen (Ränder abschneiden)", s.fit == 0, true);
        fit.item(ID_FIT + 1, "Einpassen (ganzes Bild)", s.fit == 1, true);
        root.submenu("Anpassung", fit);
        root.separator();
        let wm = Menu::new();

        let progress = Menu::new();
        progress.item(ID_PROGRESS, "Anzeigen", s.progress, false);
        progress.separator();
        progress.item(ID_PROGRESS_FROM_START, "Zählt ab Start der Windmühle", !s.progress_from_boot, true);
        progress.item(ID_PROGRESS_FROM_BOOT, "Zählt ab Windows-Start", s.progress_from_boot, true);
        progress.separator();
        progress.item(ID_PROGRESS_RESET, "Von vorn beginnen", false, false);
        wm.submenu("Fortschritt", progress);

        let styles = Menu::new();
        let mut experimental = false;
        for (i, st) in STYLES.iter().enumerate() {
            if st.experimental && !experimental {
                styles.separator();
                styles.label("Experimentell");
                experimental = true;
            }
            styles.item(ID_STYLE + i as u32, &format!("{}  {}", i + 1, st.name), i == s.style, true);
        }
        wm.submenu("Stil", styles);

        let points = Menu::new();
        for (k, &n) in POINT_CHOICES.iter().enumerate() {
            points.item(ID_POINTS + k as u32, &format!("{n} Punkte"), n == s.points, true);
        }
        wm.submenu("Punkte", points);

        let speed = Menu::new();
        for (k, &v) in SPEED_CHOICES.iter().enumerate() {
            speed.item(ID_SPEED + k as u32, &format!("{} °/s", number(v)), (v - s.speed).abs() < 1e-9, true);
        }
        wm.submenu("Tempo", speed);

        let dir = Menu::new();
        dir.item(ID_CLOCKWISE, "Im Uhrzeigersinn", s.clockwise, true);
        dir.item(ID_COUNTER, "Gegen den Uhrzeigersinn", !s.clockwise, true);
        wm.submenu("Richtung", dir);

        let start = Menu::new();
        for (k, name) in ["Ausgewogen (Beweis)", "Zufällig", "Hüllenkante"].iter().enumerate() {
            start.item(ID_START + k as u32, name, s.start == k as u32, true);
        }
        wm.submenu("Startlinie", start);

        let trail = Menu::new();
        for (k, &v) in TRAIL_CHOICES.iter().enumerate() {
            let text = if v == 0.0 { "Aus".into() } else { format!("{} s", number(v)) };
            trail.item(ID_TRAIL + k as u32, &text, (v - s.trail).abs() < 1e-9, true);
        }
        wm.submenu("Spur", trail);

        let glow = Menu::new();
        for (k, &v) in GLOW_CHOICES.iter().enumerate() {
            glow.item(ID_GLOW + k as u32, &format!("{:.0} %", v * 100.0), (v - s.glow).abs() < 1e-4, true);
        }
        wm.submenu("Leuchtkraft", glow);

        let fps = Menu::new();
        for (k, &v) in FPS_CHOICES.iter().enumerate() {
            let text = if v == 0 { format!("Monitor ({} Hz)", self.refresh) } else { format!("{v} Bilder/s") };
            fps.item(ID_FPS + k as u32, &text, v == s.fps, true);
        }
        wm.submenu("Bildrate", fps);

        let reseed = Menu::new();
        for (k, &m) in RESEED_CHOICES.iter().enumerate() {
            reseed.item(ID_RESEED + k as u32, &minutes(m), m == s.reseed_minutes, true);
        }
        wm.submenu("Neue Punkte automatisch", reseed);

        let cycle = Menu::new();
        for (k, &m) in STYLE_CYCLE_CHOICES.iter().enumerate() {
            cycle.item(ID_STYLE_CYCLE + k as u32, &minutes(m), m == s.style_minutes, true);
        }
        wm.submenu("Stil automatisch wechseln", cycle);
        wm.separator();
        wm.item(ID_NEW_POINTS, "Neue Punkte jetzt", false, false);
        root.submenu("Windmühle", wm);
        root.separator();
        root.item(ID_PAUSE, "Pause", self.user_paused, false);
        if self.wallpaper {
            root.item(ID_PAUSE_COVERED, "Ruhen, wenn verdeckt", s.pause_when_covered, false);
            root.item(ID_AUTOSTART, "Mit Windows starten", autostart_here(), false);
        }
        root.separator();
        root.item(ID_SETTINGS, "Einstellungen …", false, false);
        root.item(ID_QUIT, "Beenden", false, false);

        self.menu_scenes = menu_scenes;
        let cmd = unsafe {
            let mut pt = POINT::default();
            GetCursorPos(&mut pt);
            let owner = if self.wallpaper { self.ctrl } else { self.surface.as_ref().map_or(self.ctrl, |s| s.hwnd) };
            SetForegroundWindow(owner);
            let cmd = TrackPopupMenu(root.0, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, pt.x, pt.y, 0, owner, std::ptr::null());
            PostMessageW(owner, WM_NULL, 0, 0);
            DestroyMenu(root.0);
            cmd as u32
        };
        if cmd != 0 {
            self.command(cmd);
        }
        // The menu ran a modal loop; do not count that time as animation time.
        self.last_frame = Instant::now();
    }

    fn command(&mut self, id: u32) {
        let index = |base: u32, len: usize| (id >= base && id < base + len as u32).then(|| (id - base) as usize);
        if let Some(i) = index(ID_SCENE, self.menu_scenes.len()) {
            self.settings.wallpaper = self.menu_scenes[i].clone();
            self.switch_scene();
        } else if let Some(k) = index(ID_FIT, 2) {
            self.settings.fit = k as u32;
            self.apply_fit();
        } else if let Some(i) = index(ID_STYLE, STYLES.len()) {
            self.set_style(i, MANUAL_FADE);
        } else if let Some(k) = index(ID_POINTS, POINT_CHOICES.len()) {
            self.settings.points = POINT_CHOICES[k];
            self.request(Change::Reset, MANUAL_FADE);
        } else if let Some(k) = index(ID_SPEED, SPEED_CHOICES.len()) {
            self.settings.speed = SPEED_CHOICES[k];
            self.sim.set_speed(self.settings.speed.to_radians());
        } else if id == ID_CLOCKWISE || id == ID_COUNTER {
            self.settings.clockwise = id == ID_CLOCKWISE;
            self.sim.set_rotation(if self.settings.clockwise { Rotation::Clockwise } else { Rotation::CounterClockwise });
        } else if let Some(k) = index(ID_START, 3) {
            self.settings.start = k as u32;
            self.request(Change::Reset, MANUAL_FADE);
        } else if let Some(k) = index(ID_TRAIL, TRAIL_CHOICES.len()) {
            self.settings.trail = TRAIL_CHOICES[k];
            self.sim.set_trail_seconds(self.settings.trail);
        } else if let Some(k) = index(ID_GLOW, GLOW_CHOICES.len()) {
            self.settings.glow = GLOW_CHOICES[k];
        } else if let Some(k) = index(ID_FPS, FPS_CHOICES.len()) {
            self.settings.fps = FPS_CHOICES[k];
            self.configure_pacing();
        } else if let Some(k) = index(ID_RESEED, RESEED_CHOICES.len()) {
            self.settings.reseed_minutes = RESEED_CHOICES[k];
            self.since_reseed = 0.0;
        } else if let Some(k) = index(ID_STYLE_CYCLE, STYLE_CYCLE_CHOICES.len()) {
            self.settings.style_minutes = STYLE_CYCLE_CHOICES[k];
            self.since_style = 0.0;
        } else if id == ID_PROGRESS {
            self.settings.progress = !self.settings.progress;
        } else if id == ID_PROGRESS_FROM_START || id == ID_PROGRESS_FROM_BOOT {
            self.set_progress_from_boot(id == ID_PROGRESS_FROM_BOOT);
        } else if id == ID_PROGRESS_RESET {
            self.progress = Progress::new(self.sim.points().len());
        } else if id == ID_NEW_POINTS {
            self.new_points(MANUAL_FADE);
        } else if id == ID_PAUSE {
            self.set_paused(!self.user_paused);
        } else if id == ID_PAUSE_COVERED {
            self.settings.pause_when_covered = !self.settings.pause_when_covered;
            self.covered = None;
            self.next_cover_check = Instant::now();
        } else if id == ID_SETTINGS {
            if let Ok(exe) = std::env::current_exe() {
                if let Err(e) = std::process::Command::new(exe).spawn() {
                    log(&format!("Einstellungen nicht geöffnet: {e}"));
                }
            }
        } else if id == ID_AUTOSTART {
            let on = !autostart_here();
            let exe = std::env::current_exe().ok();
            if !install::set_autostart(if on { exe.as_deref() } else { None }) {
                message_box("Der Autostart-Eintrag konnte nicht geändert werden.", true);
            }
            log(&format!("Autostart {}", if on { "an" } else { "aus" }));
        } else if id == ID_QUIT {
            self.quit = true;
        }
        self.save();
        self.update_tray();
        self.redraw = true;
    }

    fn set_progress_from_boot(&mut self, boot: bool) {
        if boot != self.settings.progress_from_boot {
            // Start over on the new clock: every hit since then is simulated again.
            self.settings.progress_from_boot = boot;
            self.progress = Progress::new(self.sim.points().len());
            self.time_offset = self.base_offset();
            self.sim_elapsed = 0.0;
            self.catch_up();
        }
    }

    /// Apply the settings file (written by the settings window) to the running wallpaper.
    fn reload_settings(&mut self) {
        let new = Settings::load(&self.ini);
        let old = self.settings.clone();
        log("Einstellungen neu geladen");
        // The current points stay unless their number or start line changed.
        let reset = new.points != old.points || new.start != old.start;
        self.settings = Settings { seed: old.seed, progress_from_boot: old.progress_from_boot, ..new.clone() };
        if new.style != old.style {
            if reset {
                self.since_style = 0.0;
                self.apply(Change::Style(new.style));
            } else {
                self.set_style(new.style, MANUAL_FADE);
            }
        }
        if reset {
            self.request(Change::Reset, MANUAL_FADE);
        }
        if new.speed != old.speed {
            self.sim.set_speed(new.speed.to_radians());
        }
        if new.clockwise != old.clockwise {
            self.sim.set_rotation(if new.clockwise { Rotation::Clockwise } else { Rotation::CounterClockwise });
        }
        if new.trail != old.trail {
            self.sim.set_trail_seconds(new.trail);
        }
        if new.fps != old.fps {
            self.configure_pacing();
        }
        if new.reseed_minutes != old.reseed_minutes {
            self.since_reseed = 0.0;
        }
        if new.style_minutes != old.style_minutes {
            self.since_style = 0.0;
        }
        if new.pause_when_covered != old.pause_when_covered {
            self.covered = None;
            self.next_cover_check = Instant::now();
        }
        self.set_progress_from_boot(new.progress_from_boot);
        if new.wallpaper != old.wallpaper {
            self.switch_scene();
        } else if new.fit != old.fit {
            self.apply_fit();
        }
        self.save();
        self.update_tray();
        self.redraw = true;
    }

    fn key(&mut self, vk: u32) {
        match vk {
            0x31..=0x39 => self.set_style((vk - 0x31) as usize, MANUAL_FADE),
            0x25 => self.set_style((self.settings.style + STYLES.len() - 1) % STYLES.len(), MANUAL_FADE),
            0x27 => self.set_style((self.settings.style + 1) % STYLES.len(), MANUAL_FADE),
            0x20 => {
                self.set_paused(!self.user_paused);
            }
            0x52 => self.new_points(MANUAL_FADE),
            0x1B => self.quit = true,
            _ => return,
        }
        self.save();
        self.redraw = true;
    }

    fn save(&self) {
        // Test runs in a window (maybe with --szene) must not change the real settings.
        if !self.wallpaper {
            return;
        }
        if let Err(e) = self.settings.save(&self.ini) {
            log(&format!("Einstellungen nicht gespeichert: {e}"));
        }
    }

    fn set_style(&mut self, index: usize, fade: f32) {
        let index = index.min(STYLES.len() - 1);
        self.settings.style = index;
        self.since_style = 0.0;
        self.request(Change::Style(index), fade);
    }

    fn new_points(&mut self, fade: f32) {
        self.settings.seed = random_seed();
        self.since_reseed = 0.0;
        self.request(Change::Reset, fade);
    }

    /// Crossfade into the change if we are drawing, else apply it at once.
    fn request(&mut self, change: Change, fade: f32) {
        if self.drawing() && self.frames > 0 && self.scene == Scene::Windmill {
            self.pending = Some((change, fade));
        } else {
            self.apply(change);
        }
    }

    fn apply(&mut self, change: Change) {
        match change {
            Change::Style(i) => {
                let style = &STYLES[i];
                self.sim.apply_style(style);
                self.painter.set_style(style);
            }
            Change::Reset => {
                let s = &self.settings;
                self.sim.reset(s.points, s.seed, StartMode::from_u32(s.start));
                self.progress.resize(self.sim.points().len());
            }
        }
    }

    // ---- loop ----------------------------------------------------------------------------

    fn drawing(&self) -> bool {
        self.surface.is_some() && (self.covered.is_none() || self.args.screenshot.is_some())
    }

    fn needs_frame(&self) -> bool {
        self.drawing()
            && match self.scene {
                Scene::Windmill => !self.user_paused || self.redraw || self.fade > 0.0 || self.pending.is_some(),
                Scene::Video(_) => !self.user_paused || self.redraw,
                Scene::Picture(_) => self.redraw || (!self.user_paused && self.picture.as_ref().is_some_and(|p| p.animated())),
            }
    }

    fn run(&mut self) {
        while !self.quit {
            self.pump();
            self.handle_events();
            if self.quit {
                break;
            }
            self.maintain();
            let now = Instant::now();
            if !self.needs_frame() {
                if let Some(p) = &self.pacer {
                    p.set_active(false);
                }
                // Not drawing (covered, no surface): the simulation keeps running anyway, so
                // when drawing resumes everything is exactly where it would have been.
                if !self.user_paused {
                    self.catch_up();
                }
                self.set_hires_timer(false);
                self.last_frame = now;
                wait(250);
                continue;
            }
            if let Scene::Picture(_) = self.scene {
                // Pictures change rarely: sleep exactly until the next GIF frame is due.
                if let Some(p) = &self.pacer {
                    p.set_active(false);
                }
                if !self.redraw && now < self.picture_due {
                    self.sleep_until(self.picture_due);
                    if Instant::now() < self.picture_due && !self.redraw {
                        continue; // woken by a message
                    }
                }
                self.frame();
                continue;
            }
            if let Some(p) = &self.pacer {
                p.set_active(true);
                let event = p.event();
                let timeout = ((self.frame_dt * 2000.0) as u32).clamp(20, 100);
                let r = unsafe { MsgWaitForMultipleObjectsEx(1, &event, timeout, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
                if r != WAIT_OBJECT_0 && r != WAIT_TIMEOUT {
                    continue; // messages first
                }
                self.frame();
                continue;
            }
            self.set_hires_timer(true);
            if now < self.next_frame {
                let ms = (self.next_frame - now).as_millis() as u32;
                if ms > 0 {
                    wait(ms);
                }
                if Instant::now() < self.next_frame {
                    continue;
                }
            }
            self.frame();
        }
        self.shutdown();
    }

    fn pump(&mut self) {
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, 0, 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    self.quit = true;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }

    fn handle_events(&mut self) {
        for e in take_events() {
            match e {
                Event::Menu => self.show_menu(),
                Event::Quit => self.quit = true,
                Event::TaskbarCreated => {
                    log("Explorer wurde neu gestartet");
                    self.tray_added = false;
                    self.add_tray();
                    if self.wallpaper {
                        self.detach();
                        self.reattach_at = Some(Instant::now() + Duration::from_millis(1500));
                    }
                }
                Event::DisplayChanged => self.display_changed(),
                Event::SurfaceLost(h) => {
                    if self.surface.as_ref().is_some_and(|s| s.hwnd == h) {
                        log("Zeichenfläche wurde vom System entfernt, binde neu an");
                        self.detach();
                        self.reattach_at = Some(Instant::now() + Duration::from_millis(1500));
                    }
                }
                Event::Redraw => self.redraw = true,
                Event::Key(k) => self.key(k),
                Event::ReloadSettings => self.reload_settings(),
                Event::Recheck => {
                    let soon = Instant::now() + Duration::from_millis(100);
                    if self.next_cover_check > soon {
                        self.next_cover_check = soon;
                    }
                }
            }
            if self.quit {
                return;
            }
        }
    }

    fn maintain(&mut self) {
        let now = Instant::now();
        if self.surface.is_none() {
            if let Some(at) = self.reattach_at {
                if now >= at {
                    if let Err(e) = self.attach() {
                        log(&format!("Anbinden fehlgeschlagen: {e}"));
                        self.reattach_at = Some(now + Duration::from_secs(3));
                    }
                }
            }
        }
        // Videos only play while they can be seen.
        let play = self.drawing() && !self.user_paused;
        if let Some(v) = self.surface.as_mut().and_then(|s| s.video.as_mut()) {
            v.set_playing(play);
        }
        // The windmill's clock keeps running behind other wallpapers; catch up now and then so
        // switching back never has to simulate days at once.
        if self.scene != Scene::Windmill && now >= self.next_catch_up {
            if !self.user_paused {
                self.catch_up();
            }
            self.next_catch_up = now + Duration::from_secs(10);
        }
        if self.wallpaper && !self.tray_added && self.frames % 600 == 599 {
            self.add_tray();
        }
        if self.wallpaper && now >= self.next_tip {
            // The tooltip shows the running time.
            self.update_tray();
            self.next_tip = now + Duration::from_secs(30);
        }
        if !self.wallpaper || now < self.next_cover_check {
            return;
        }
        let cover = if !self.settings.pause_when_covered {
            None
        } else if desktop::locked() {
            Some(Cover { class: String::new(), title: String::new(), reason: "gesperrt" })
        } else {
            self.cover.covered(self.monitor)
        };
        // Log and update only when resting starts, ends or its reason changes (window titles
        // such as a video player's change all the time).
        let reason = |c: &Option<Cover>| c.as_ref().map(|c| (c.reason, c.class.clone()));
        if reason(&cover) != reason(&self.covered) {
            match &cover {
                Some(c) => log(&format!("Ruhe: {} ({} \"{}\")", c.reason, c.class, c.title)),
                None => log("Desktop sichtbar, zeichne weiter"),
            }
            if cover.is_none() {
                self.last_frame = now;
                self.redraw = true;
                if let Some((change, _)) = self.pending.take() {
                    self.apply(change);
                }
            }
            self.covered = cover;
            self.update_tray();
        }
        let every = if self.covered.is_some() { 500 } else { 1000 };
        self.next_cover_check = now + Duration::from_millis(every);
    }

    fn set_hires_timer(&mut self, on: bool) {
        if on != self.hires_timer {
            unsafe {
                if on {
                    timeBeginPeriod(1);
                } else {
                    timeEndPeriod(1);
                }
            }
            self.hires_timer = on;
        }
    }

    fn auto_changes(&mut self, dt: f64) {
        if dt <= 0.0 || self.pending.is_some() {
            return;
        }
        self.since_reseed += dt;
        self.since_style += dt;
        let s = &self.settings;
        if s.style_minutes > 0 && self.since_style >= s.style_minutes as f64 * 60.0 {
            let next = (s.style + 1) % STYLES.len();
            log(&format!("Automatischer Stilwechsel zu {}", STYLES[next].name));
            self.set_style(next, AUTO_FADE);
            self.save();
            self.update_tray();
        } else if s.reseed_minutes > 0 && self.since_reseed >= s.reseed_minutes as f64 * 60.0 {
            self.new_points(AUTO_FADE);
            self.save();
        }
    }

    fn frame(&mut self) {
        if self.scene != Scene::Windmill {
            self.frame_media();
            return;
        }
        let start = Instant::now();
        let real_dt = (start - self.last_frame).as_secs_f64().min(0.25);
        self.last_frame = start;
        // Frames arrive at the display rate; using the nominal interval removes timer jitter.
        // The simulation follows the clock exactly. Frames normally advance it by the nominal
        // frame interval (smooth), nudged by at most 10 % towards the clock; after a gap it
        // catches up in one go.
        if !self.wallpaper {
            self.track_window_size();
        }
        let behind = self.target_time() - self.sim_elapsed;
        let fd = self.frame_dt;
        let step = if self.user_paused || behind <= 0.0 {
            0.0
        } else if (behind - fd).abs() < 0.5 * fd {
            fd + (behind - fd).clamp(-0.1 * fd, 0.1 * fd)
        } else {
            behind
        };
        if step > 0.0 {
            self.advance(step);
        } else {
            self.sim.step(0.0);
        }
        let look = self.settings.progress.then(|| {
            let s = self.painter.style();
            let u = s.point_unvisited;
            self.progress.look(self.sim.points().len(), [u.r, u.g, u.b, u.a * 0.85])
        });
        self.painter.build(&self.sim, self.settings.glow, (start - self.clock).as_secs_f64(), look.as_ref());

        let pending = self.pending.take();
        let mut shot = None;
        let Some(surface) = self.surface.as_mut() else { return };
        let (pw, ph, hdc) = (surface.pw, surface.ph, surface.hdc);
        if let Some(gl) = surface.gl.as_mut() {
            unsafe {
                gl.render(&self.painter, pw, ph, self.fade);
                if pending.is_some() {
                    gl.snapshot(pw, ph);
                }
                if self.args.screenshot.is_some() && self.frames + 1 >= self.args.frames as u64 {
                    shot = Some(gl.read_bgra(pw, ph));
                }
                SwapBuffers(hdc);
            }
        }
        self.frames += 1;
        self.redraw = false;

        if self.fade > 0.0 {
            self.fade = (self.fade - real_dt as f32 / self.fade_seconds).max(0.0);
        }
        if let Some((change, fade)) = pending {
            self.apply(change);
            self.fade = 1.0;
            self.fade_seconds = fade;
        }
        if let (Some(pixels), Some(path)) = (shot, self.args.screenshot.clone()) {
            match write_bmp(&path, pw, ph, &pixels) {
                Ok(()) => {
                    let sp = self.sim.points()[crate::progress::S_INDEX].pos;
                    log(&format!(
                        "Bildschirmfoto gespeichert: {} ({}, Punkt S bei {:.0},{:.0})",
                        path.display(),
                        self.progress_text(),
                        sp.x * self.scale as f64,
                        sp.y * self.scale as f64
                    ))
                }
                Err(e) => log(&format!("Bildschirmfoto fehlgeschlagen: {e}")),
            }
            self.quit = true;
        }

        // Timer pacing (only used without the vertical-blank pacer).
        self.next_frame = start + Duration::from_secs_f64(self.frame_dt);
    }

    /// Read the scene from the settings (or --szene) and decode pictures. Falls back to the
    /// windmill when the file is missing or unreadable.
    fn load_scene(&mut self) {
        let value = self.args.scene.clone().unwrap_or_else(|| self.settings.wallpaper.clone());
        self.picture = None;
        self.picture_frame = 0;
        self.scene_error = None;
        let entry = library::find(&library::scan(), &value).unwrap_or_else(Entry::windmill);
        self.scene_title = entry.title.clone();
        self.scene = match (entry.kind, entry.path()) {
            (Kind::Simulation, _) | (_, None) => Scene::Windmill,
            (_, Some(p)) if !p.is_file() => {
                self.fail_scene(format!("Datei fehlt: {}", p.display()));
                Scene::Windmill
            }
            (Kind::Video, Some(p)) => Scene::Video(p),
            (_, Some(p)) => match unsafe { picture::load(&p) } {
                Ok(pic) => {
                    log(&format!("Bild {}×{}, {} Einzelbild(er)", pic.width, pic.height, pic.frames.len()));
                    self.picture = Some(pic);
                    self.picture_due = Instant::now();
                    Scene::Picture(p)
                }
                Err(e) => {
                    self.fail_scene(e);
                    Scene::Windmill
                }
            },
        };
        log(&format!("Hintergrund: {} ({:?})", self.scene_title, self.scene));
    }

    fn fail_scene(&mut self, e: String) {
        log(&format!("Hintergrund \"{}\" geht nicht: {e}. Zeige die Windmühle.", self.scene_title));
        self.scene_error = Some(e);
        self.scene_title = "Windmühle".into();
    }

    /// Show the wallpaper the settings now name: rebuild the window for it.
    fn switch_scene(&mut self) {
        self.args.scene = None;
        let old = self.scene.clone();
        self.load_scene();
        if self.scene == old && !matches!(old, Scene::Picture(_)) {
            return;
        }
        self.pending = None;
        self.fade = 0.0;
        self.detach();
        if let Err(e) = self.attach() {
            self.fail_scene(e);
            self.scene = Scene::Windmill;
            self.picture = None;
            if let Err(e) = self.attach() {
                log(&format!("Anbinden fehlgeschlagen: {e}"));
                self.reattach_at = Some(Instant::now() + Duration::from_secs(2));
            }
        }
        self.update_tray();
    }

    fn apply_fit(&mut self) {
        let fit = Fit::from_u32(self.settings.fit);
        if let Some(v) = self.surface.as_mut().and_then(|s| s.video.as_mut()) {
            v.set_fit(fit);
        }
        self.redraw = true;
    }

    /// One frame of a video or picture wallpaper.
    fn frame_media(&mut self) {
        let start = Instant::now();
        self.last_frame = start;
        self.next_frame = start + Duration::from_secs_f64(self.frame_dt);
        if !self.wallpaper {
            self.track_window_size();
        }
        let fit = Fit::from_u32(self.settings.fit);
        let mut failed = None;
        let mut shot = None;
        let Some(surface) = self.surface.as_mut() else { return };
        let (pw, ph, hdc) = (surface.pw, surface.ph, surface.hdc);
        if let Some(v) = surface.video.as_mut() {
            failed = v.take_error();
            if v.tick() && v.frames == 1 {
                let (w, h) = v.video_size();
                log(&format!("Video läuft: {w}×{h}"));
            }
        } else if let (Some(gl), Some(p)) = (surface.gl.as_mut(), self.picture.as_ref()) {
            let mut changed = self.redraw;
            if p.animated() && !self.user_paused && start >= self.picture_due {
                if self.frames > 0 {
                    self.picture_frame = (self.picture_frame + 1) % p.frame_count();
                }
                let delay = Duration::from_millis(p.delays[self.picture_frame] as u64);
                // After a pause, continue from now instead of racing through the missed frames.
                let due = self.picture_due + delay;
                self.picture_due = if due < start { start + delay } else { due };
                changed = true;
            }
            if changed {
                unsafe {
                    gl.render_image(pw, ph, fit, self.picture_frame);
                    if self.args.screenshot.is_some() && self.frames + 1 >= self.args.frames as u64 {
                        shot = Some(gl.read_bgra(pw, ph));
                    }
                    SwapBuffers(hdc);
                }
            }
        }
        self.frames += 1;
        self.redraw = false;
        if let Some(e) = failed {
            self.fail_scene(e);
            self.scene = Scene::Windmill;
            self.detach();
            if let Err(e) = self.attach() {
                log(&format!("Anbinden fehlgeschlagen: {e}"));
                self.reattach_at = Some(Instant::now() + Duration::from_secs(2));
            }
            self.update_tray();
        }
        if let (Some(pixels), Some(path)) = (shot, self.args.screenshot.clone()) {
            match write_bmp(&path, pw, ph, &pixels) {
                Ok(()) => log(&format!("Bildschirmfoto gespeichert: {}", path.display())),
                Err(e) => log(&format!("Bildschirmfoto fehlgeschlagen: {e}")),
            }
            self.quit = true;
        }
    }

    fn track_window_size(&mut self) {
        let Some(s) = self.surface.as_mut() else { return };
        let mut r = RECT::default();
        unsafe { GetClientRect(s.hwnd, &mut r) };
        let (w, h) = (r.width().max(1), r.height().max(1));
        if (w, h) != (s.pw, s.ph) {
            s.pw = w;
            s.ph = h;
            if let Some(v) = s.video.as_mut() {
                v.resize(w as u32, h as u32);
            }
            self.redraw = true;
            self.resize_world(w, h);
        }
    }

    fn shutdown(&mut self) {
        log("Beende");
        self.save();
        self.remove_tray();
        if self.hook != 0 {
            unsafe { UnhookWinEvent(self.hook) };
        }
        let parent = self.surface.as_ref().map_or(0, |s| s.parent);
        self.pacer = None;
        self.detach();
        if self.wallpaper {
            desktop::restore_wallpaper(parent);
        }
        self.set_hires_timer(false);
        unsafe {
            DestroyIcon(self.icon);
            DestroyWindow(self.ctrl);
        }
    }
}

impl App {
    /// Sleep until `when` or until a message arrives. A high-resolution waitable timer is
    /// precise without raising the system-wide timer resolution.
    fn sleep_until(&mut self, when: Instant) {
        let left = when.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return;
        }
        if self.timer == 0 {
            // CREATE_WAITABLE_TIMER_HIGH_RESOLUTION (Windows 10 1803+), TIMER_ALL_ACCESS
            self.timer = unsafe { CreateWaitableTimerExW(std::ptr::null(), std::ptr::null(), 0x2, 0x1F_0003) };
            if self.timer == 0 {
                self.timer = -1;
            }
        }
        if self.timer > 0 {
            let due = -((left.as_nanos() / 100) as i64).max(1); // relative, in 100 ns
            unsafe {
                SetWaitableTimer(self.timer, &due, 0, std::ptr::null(), std::ptr::null(), 0);
                MsgWaitForMultipleObjectsEx(1, &self.timer, INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
        } else {
            wait(left.as_millis().max(1) as u32);
        }
    }
}

fn wait(ms: u32) {
    unsafe { MsgWaitForMultipleObjectsEx(0, std::ptr::null(), ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
}
