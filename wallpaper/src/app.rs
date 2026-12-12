//! The wallpaper program: one window per monitor behind the desktop icons (or one spanned over
//! all), the frame loop, the tray menu, sound, the rules for pausing, playlists and schedule,
//! global hotkeys.
//!
//! Everything runs on one thread. Window procedures only queue [`Event`]s; the loop handles
//! them, so no state is borrowed re-entrantly (the tray menu runs a modal message loop).

use std::cell::RefCell;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use windmill_core::STYLES;

use crate::desktop::{self, Cover, CoverCheck, Monitor, NativeWallpaper};
use originals::{Originals, Target};
use crate::gpu::{write_bmp, Gpu, SwapChain, Texture, DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET, FMT_BGRA8};
use crate::house_link::{self, Link as HouseLink};
use crate::house_protocol::{Intent as HouseIntent, Report as HouseReport, Request as HouseRequest, Resident as HouseResident, Room as HouseRoom};
use crate::i18n::tr;
use crate::install::{self, CTRL_CLASS, WM_CAT_ON, WM_LOOK_FOR_UPDATE, WM_RELOAD_SETTINGS};
use crate::library::{self, Kind};
use crate::pacing::{fade_alpha, timed_min_interval};
use crate::rotate::{self, folder_advance, folder_start_pos, playlist_start};
use crate::scene::{self, Area, Ctx, Mouse, Pace, Scene};
use crate::scenes::windmill::MANUAL_FADE;
use crate::settings::{self, minutes, number, Settings, FPS_CHOICES, GLOW_CHOICES, POINT_CHOICES, RESEED_CHOICES, SPEED_CHOICES, STYLE_CYCLE_CHOICES, TRAIL_CHOICES};
use crate::sound::{Loopback, SessionWatch, SoundOut, Spectrum};
use crate::update::{self, UpdateInfo};
use crate::vblank::{VBlankClock, VBlankPacer};
use crate::win32::*;

const SURFACE_CLASS: &str = "WindmillWallpaperSurface";
const WM_TRAY: u32 = WM_APP + 1;
pub const WM_UPDATE_FOUND: u32 = WM_APP + 3;
/// The update download finished (the result is in `App::download`).
const WM_UPDATE_READY: u32 = WM_APP + 4;

const GUID_CONSOLE_DISPLAY_STATE: GUID = crate::com::guid(0x6fe69556, 0x704a, 0x47a0, [0x8f, 0x24, 0xc2, 0x8d, 0x93, 0x6f, 0xda, 0x47]);
const GUID_ACDC_POWER_SOURCE: GUID = crate::com::guid(0x5d3e9a59, 0xe9d5, 0x4b00, [0xa6, 0xbd, 0xff, 0x34, 0xff, 0x51, 0x65, 0x48]);

const HOTKEY_PAUSE: i32 = 1;
const HOTKEY_NEXT: i32 = 2;
const HOTKEY_MUTE: i32 = 3;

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
    Hotkey(i32),
    DisplayPower(bool),
    PowerSource(bool),
    Resumed,
    UpdateFound,
    LookForUpdate,
    CatOn,
    UpdateReady,
}

thread_local! {
    static EVENTS: RefCell<Vec<Event>> = const { RefCell::new(Vec::new()) };
}
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
/// This process is the wallpaper (not a window of its own), so it can take the cat in.
static HOSTS_CAT: AtomicBool = AtomicBool::new(false);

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
        WM_LOOK_FOR_UPDATE => {
            push(Event::LookForUpdate);
            0
        }
        WM_CAT_ON => {
            // Answered with 1 when taken: a wallpaper in a window draws no cat, so she has to
            // run on her own then.
            if !HOSTS_CAT.load(Ordering::Relaxed) {
                return 0;
            }
            push(Event::CatOn);
            1
        }
        WM_UPDATE_FOUND => {
            push(Event::UpdateFound);
            0
        }
        WM_UPDATE_READY => {
            push(Event::UpdateReady);
            0
        }
        WM_HOTKEY => {
            push(Event::Hotkey(wp as i32));
            0
        }
        WM_POWERBROADCAST => {
            if wp == PBT_POWERSETTINGCHANGE && lp != 0 {
                let s = &*(lp as *const POWERBROADCAST_SETTING);
                let v = *(s.Data.as_ptr() as *const u32);
                if s.PowerSetting == GUID_CONSOLE_DISPLAY_STATE {
                    push(Event::DisplayPower(v != 0));
                } else if s.PowerSetting == GUID_ACDC_POWER_SOURCE {
                    push(Event::PowerSource(v != 0));
                }
            } else if wp == PBT_APMRESUMEAUTOMATIC {
                push(Event::Resumed);
            }
            1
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

pub fn log(msg: &str) {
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

pub fn message_box(text: &str, error: bool) {
    let flags = if error { MB_OK | MB_ICONERROR } else { MB_OK | MB_ICONINFORMATION };
    unsafe { MessageBoxW(0, wide(text).as_ptr(), wide("Windmühle").as_ptr(), flags) };
}

// ---- command line --------------------------------------------------------------------------

#[derive(Default)]
struct Args {
    window: bool,
    quit: bool,
    uninstall: bool,
    update: bool,
    diagnose: bool,
    screenshot: Option<PathBuf>,
    frames: u32,
    style: Option<usize>,
    preroll: f64,
    /// Debug: start as if the wallpaper had already run this many hours (exact fast-forward).
    hours: Option<f64>,
    size: Option<(i32, i32)>,
    /// Show this instead of the configured wallpaper (a library value or a file).
    scene: Option<String>,
    /// A file dropped on the exe: becomes the wallpaper.
    file: Option<String>,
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
                "--aktualisieren" | "--update" => a.update = true,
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
                other if !other.starts_with("--") && Path::new(other).exists() => a.file = Some(other.to_string()),
                other => return Err(format!("Unbekannte Option: {other}")),
            }
        }
        Ok(a)
    }
}

const HELP: &str = "Ohne Optionen öffnen sich die Einstellungen.\n\nOptionen:\n  --hintergrund        als Hintergrundbild starten\n  --deinstallieren     Windmühle entfernen\n  --fenster            in einem normalen Fenster statt als Hintergrund\n  --beenden            laufende Windmühle beenden\n  --stil N             mit Stil N starten\n  --screenshot DATEI   nach --frames Bildern als BMP speichern und beenden\n  --vorlauf S          vorher S Sekunden simulieren\n  --stunden H          so starten, als liefe sie schon H Stunden\n  --groesse BxH        Fenstergröße\n  --szene X            X zeigen: eine Simulation (windmuehle, leben, schwarm, ...) oder eine Datei\n  --diagnose           prüfen, welche Fenster den Desktop verdecken\n  DATEI                diese Datei als Hintergrund";

// ---- one monitor (or all, spanned) -------------------------------------------------------------

struct Fade {
    snap: Texture,
    start: Instant,
    seconds: f32,
}

struct Screen {
    /// Screen coordinates of what it covers.
    rect: RECT,
    /// The monitors it covers (one, or all when spanned).
    monitors: Vec<RECT>,
    hwnd: HWND,
    parent: HWND,
    swap: Option<SwapChain>,
    scene: Option<Box<dyn Scene>>,
    /// The library value shown.
    value: String,
    title: String,
    error: Option<String>,
    fade: Option<Fade>,
    covered: Option<Cover>,
    open_windows: usize,
    last_frame: Instant,
    redraw: bool,
    playing: bool,
    /// Position in the last presented frame, used to acknowledge a drawing handoff.
    house_resident: Option<HouseResident>,
    /// One cleanup frame can remove a transferred cat from a paused scene.
    house_cleanup: bool,
    /// A still image handed to Windows' own wallpaper: no window of ours.
    native: bool,
    /// Which of Windows' wallpapers that changed (their originals are in the file).
    native_targets: Vec<Target>,
    /// "No wallpaper" (`library::NONE`): no window, no scene, nothing drawn; Windows' own
    /// wallpaper shows. Like `native`, but without a picture of ours handed over.
    blank: bool,
    /// Slide show of a folder: its items and where we are.
    folder: Vec<String>,
    folder_pos: usize,
    /// The scene value (folder) `folder`/`folder_pos` belong to; separate from `value`.
    folder_dir: String,
    folder_next: Option<Instant>,
    /// The vertical blanks of this screen's monitor, for videos (see `lock_video`).
    clock: Option<VBlankClock>,
    clock_tried: bool,
    /// The screen is on the primary monitor, whose blanks the main pacer follows.
    on_primary: bool,
    /// When the next frame goes out, for a screen paced on its own monitor's blanks.
    send_at: Option<Instant>,
    /// Statistics: where between two blanks of the monitor frames were sent (tenths), and the
    /// time between two frames (whole milliseconds).
    phases: [u32; 10],
    gaps: std::collections::BTreeMap<u32, u32>,
    last_sent: Option<Instant>,
}

impl Screen {
    fn new(rect: RECT, monitors: Vec<RECT>) -> Self {
        Screen {
            rect,
            monitors,
            hwnd: 0,
            parent: 0,
            swap: None,
            scene: None,
            value: String::new(),
            title: String::new(),
            error: None,
            fade: None,
            covered: None,
            open_windows: 0,
            last_frame: Instant::now(),
            redraw: true,
            playing: false,
            house_resident: None,
            house_cleanup: false,
            native: false,
            native_targets: Vec::new(),
            blank: false,
            folder: Vec::new(),
            folder_pos: 0,
            folder_dir: String::new(),
            folder_next: None,
            clock: None,
            clock_tried: false,
            on_primary: false,
            send_at: None,
            phases: [0; 10],
            gaps: Default::default(),
            last_sent: None,
        }
    }

    /// No window of ours is wanted: Windows shows the picture (`native`) or its own wallpaper
    /// (`blank`).
    fn windowless(&self) -> bool {
        self.native || self.blank
    }

    fn size(&self) -> (u32, u32) {
        self.swap.as_ref().map_or(((self.rect.width()).max(1) as u32, (self.rect.height()).max(1) as u32), |s| (s.w, s.h))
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
const ID_PROGRESS: u32 = 520;
const ID_PROGRESS_RESET: u32 = 521;
const ID_PROGRESS_FROM_START: u32 = 540;
const ID_PROGRESS_FROM_BOOT: u32 = 541;
const ID_NEW_POINTS: u32 = 600;
const ID_PAUSE: u32 = 601;
const ID_PAUSE_COVERED: u32 = 602;
const ID_AUTOSTART: u32 = 603;
const ID_SETTINGS: u32 = 604;
const ID_SOUND: u32 = 605;
const ID_NEXT: u32 = 606;
const ID_UPDATE: u32 = 607;
const ID_CAT: u32 = 608;
const ID_CAT_MENU: u32 = 609;
const ID_FIT: u32 = 610;
const ID_MONITORS: u32 = 620;
const ID_DESIGN: u32 = 630;
const ID_QUIT: u32 = 699;
const ID_SCENE: u32 = 1000;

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

// ---- the app -------------------------------------------------------------------------------

struct App {
    args: Args,
    wallpaper: bool,
    settings: Settings,
    ini: PathBuf,
    /// Modification stamp of the settings file when we last read or wrote it.
    ini_stamp: std::cell::Cell<Option<std::time::SystemTime>>,
    hinst: HINSTANCE,
    ctrl: HWND,
    icon: HICON,
    tray_added: bool,
    hook: HWINEVENTHOOK,
    power_notify: Vec<HANDLE>,
    gpu: Option<Rc<Gpu>>,
    screens: Vec<Screen>,
    house_link: Option<HouseLink>,
    house_request: Option<HouseRequest>,
    next_house_poll: Instant,
    scale: f32,
    refresh: u32,
    pacer: Option<VBlankPacer>,
    reattach_at: Option<Instant>,
    gpu_lost: bool,
    cover: CoverCheck,
    next_cover_check: Instant,
    next_tip: Instant,
    next_slow_check: Instant,
    next_sound_check: Instant,
    /// Statistics: seconds the last cover and sound checks took.
    took: (f64, f64),
    next_background: Instant,
    /// Playlist and schedule are compared now and then (by time: still images draw no frames).
    next_rotation_check: Instant,
    user_paused: bool,
    /// Why everything rests (locked, display off, battery, remote, program), if it does.
    resting: Option<String>,
    display_on: bool,
    on_battery: bool,
    program_running: Option<String>,
    sound: Option<SoundOut>,
    muted: bool,
    sessions: Option<SessionWatch>,
    others_playing: bool,
    loopback: Option<Loopback>,
    spectrum: Spectrum,
    playlist_pos: usize,
    /// The picked wallpaper is shown until the playlist moves on.
    pick_first: bool,
    playlist_next: Option<Instant>,
    menu_scenes: Vec<(usize, String)>,
    timer: HANDLE,
    hires_timer: bool,
    frames: u64,
    native: Option<NativeWallpaper>,
    update: std::sync::Arc<std::sync::Mutex<Option<UpdateInfo>>>,
    /// The checked update file, or why the download failed; `downloading` while it runs.
    download: std::sync::Arc<std::sync::Mutex<Option<Result<std::path::PathBuf, String>>>>,
    downloading: bool,
    /// When a running wallpaper next asks itself whether to look for an update again.
    next_update_look: Instant,
    /// The desktop cat lives on her own thread of this process.
    cat_thread: Option<std::thread::JoinHandle<bool>>,
    next_cat_check: Instant,
    /// She could not start: not tried again until somebody asks for her.
    cat_failed: bool,
    /// When a new version is to be installed by itself (it also waits for games to end).
    auto_install: Option<Instant>,
    /// The running download was not asked for: no message boxes about it.
    downloading_quietly: bool,
    /// Screens that wanted to draw but whose swap chain was still busy.
    blocked: Vec<usize>,
    /// WINDMILL_STATS: presents and busy swap chains per screen.
    counts: [u32; 4],
    /// WINDMILL_STATS: frames, loop turns and time spent per 10 s in the log.
    stats: Option<(Instant, u32, u32, Duration, Duration)>,
    quit: bool,
}

pub fn run() {
    crate::i18n::set_language(Settings::load(&settings::path()).language);
    // Without arguments (double-click, Start menu) the settings window opens; the wallpaper
    // itself runs with --hintergrund (autostart, "Starten" in the settings window).
    if std::env::args().len() <= 1 {
        crate::launcher::run();
        return;
    }
    let args = match Args::parse() {
        Ok(a) => a,
        Err(e) => {
            message_box(&format!("{e}\n\n{HELP}"), true);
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
    if args.update {
        update::finish_update();
        return;
    }
    if let Some(file) = &args.file {
        // Dropped on the exe: show it, in the running wallpaper or a new one.
        let mut s = Settings::load(&settings::path());
        s.wallpaper = file.clone();
        let _ = s.save(&settings::path());
        if !install::reload_settings() {
            if let Ok(exe) = std::env::current_exe() {
                let _ = install::start_wallpaper(&exe);
            }
        }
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
    HOSTS_CAT.store(wallpaper, Ordering::Relaxed);
    if wallpaper {
        let mutex = unsafe { CreateMutexW(std::ptr::null(), 0, wide("Local\\WindmillWallpaper").as_ptr()) };
        if mutex != 0 && unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            message_box(tr("Die Windmühle läuft schon.\nDas Menü steckt im Symbol unten rechts im Infobereich der Taskleiste.", "The wallpaper is already running.\nIts menu is in the icon at the bottom right of the taskbar."), false);
            return;
        }
        // The mutex handle lives until the process exits.
    }
    match App::new(args, wallpaper) {
        Ok(mut app) => app.run(),
        Err(e) => {
            log(&format!("Start fehlgeschlagen: {e}"));
            message_box(&format!("{}\n{e}", tr("Die Windmühle konnte nicht starten:", "The wallpaper could not start:")), true);
        }
    }
}

fn diagnose() {
    let (scale, hz) = desktop::display_info();
    for (i, m) in desktop::monitors().iter().enumerate() {
        log(&format!("Monitor {} {:?}{}, Skalierung {scale}, {hz} Hz", i + 1, m.rect, if m.primary { " (Haupt)" } else { "" }));
    }
    match unsafe { desktop::find_host() } {
        Some(h) => log(&format!("Hintergrund-Ebene: {:#x} ({:?})", h.parent, h.kind)),
        None => log("Hintergrund-Ebene: nicht gefunden"),
    }
    let check = CoverCheck::new();
    for m in desktop::monitors() {
        let (cover, lines) = check.diagnose(m.rect);
        for l in lines {
            log(&l);
        }
        log(&format!("Ergebnis {:?}: {cover:?}", m.rect));
    }
    match unsafe { Gpu::new() } {
        Ok(g) => log(&format!("Grafik: {}", g.description)),
        Err(e) => log(&format!("Grafik: {e}")),
    }
}

impl App {
    fn new(args: Args, wallpaper: bool) -> Result<Self, String> {
        let ini = settings::path();
        let ini_stamp = settings::stamp(&ini);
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
            let wc = WNDCLASSEXW { style: CS_HREDRAW | CS_VREDRAW, lpfnWndProc: Some(surface_proc), lpszClassName: surface_class.as_ptr(), ..wc };
            RegisterClassExW(&wc);
            TASKBAR_CREATED.store(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()), Ordering::Relaxed);
        }
        let ctrl = unsafe { CreateWindowExW(0, wide(CTRL_CLASS).as_ptr(), wide("Windmühle").as_ptr(), WS_POPUP, 0, 0, 0, 0, 0, 0, hinst, std::ptr::null_mut()) };
        if ctrl == 0 {
            return Err("Steuerfenster konnte nicht erstellt werden".into());
        }
        unsafe { CoInitializeEx(std::ptr::null_mut(), 0) }; // COINIT_MULTITHREADED, for media
        let (scale, refresh) = desktop::display_info();
        let now = Instant::now();
        let mut status = SYSTEM_POWER_STATUS::default();
        unsafe { GetSystemPowerStatus(&mut status) };
        let (playlist_pos, pick_first) = playlist_start(&settings);
        let mut app = App {
            args,
            wallpaper,
            settings,
            ini,
            ini_stamp: std::cell::Cell::new(ini_stamp),
            hinst,
            ctrl,
            icon: desktop::make_icon(unsafe { GetSystemMetrics(SM_CXSMICON) }),
            tray_added: false,
            hook: 0,
            power_notify: Vec::new(),
            gpu: None,
            screens: Vec::new(),
            house_link: if wallpaper { HouseLink::open() } else { None },
            house_request: None,
            next_house_poll: now,
            scale,
            refresh,
            pacer: None,
            reattach_at: None,
            gpu_lost: false,
            cover: CoverCheck::new(),
            next_cover_check: now,
            next_tip: now,
            next_slow_check: now,
            next_sound_check: now,
            took: (0.0, 0.0),
            next_background: now,
            next_rotation_check: now,
            user_paused: false,
            resting: None,
            display_on: true,
            on_battery: status.ACLineStatus == 0,
            program_running: None,
            sound: None,
            muted: false,
            sessions: None,
            others_playing: false,
            loopback: None,
            spectrum: Spectrum::default(),
            playlist_pos,
            pick_first,
            playlist_next: None,
            menu_scenes: Vec::new(),
            timer: 0,
            hires_timer: false,
            frames: 0,
            native: None,
            update: std::sync::Arc::new(std::sync::Mutex::new(None)),
            download: std::sync::Arc::new(std::sync::Mutex::new(None)),
            downloading: false,
            next_update_look: now + Duration::from_secs(600),
            cat_thread: None,
            next_cat_check: now + Duration::from_secs(2),
            cat_failed: false,
            auto_install: None,
            downloading_quietly: false,
            blocked: Vec::new(),
            counts: [0; 4],
            stats: std::env::var_os("WINDMILL_STATS").map(|_| (now, 0, 0, Duration::ZERO, Duration::ZERO)),
            quit: false,
        };
        log(&format!(
            "Start {}: Modus {}, Skalierung {scale}, {refresh} Hz, {} Monitor(e)",
            install::VERSION,
            if wallpaper { "Hintergrund" } else { "Fenster" },
            desktop::monitors().len()
        ));
        app.gpu = Some(Rc::new(unsafe { Gpu::new() }?));
        log(&format!("Grafik: {}", app.gpu.as_ref().unwrap().description));
        app.apply_sound_setting();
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
            app.hook = unsafe { SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND, 0, win_event, 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS) };
            for g in [GUID_CONSOLE_DISPLAY_STATE, GUID_ACDC_POWER_SOURCE] {
                let h = unsafe { RegisterPowerSettingNotification(ctrl, &g, 0) };
                if h != 0 {
                    app.power_notify.push(h);
                }
            }
            app.register_hotkeys();
            // Existing installs with the check switched off: say once that it can be switched on.
            if !app.settings.update_check && !app.settings.update_hint_shown && app.tray_added {
                app.settings.update_hint_shown = true;
                app.save();
                app.balloon(
                    tr("Windmühle", "Windmill"),
                    tr(
                        "Die automatische Suche nach Updates ist aus. Einschalten lässt sie sich in den Einstellungen, Reiter System.",
                        "Automatic update checks are off. You can switch them on in the settings, System tab.",
                    ),
                    true,
                );
            }
            if update::due(&app.settings) {
                app.look_for_update();
            }
        }
        Ok(app)
    }

    fn register_hotkeys(&mut self) {
        unsafe {
            for id in [HOTKEY_PAUSE, HOTKEY_NEXT, HOTKEY_MUTE] {
                UnregisterHotKey(self.ctrl, id);
            }
            if !self.settings.hotkeys {
                return;
            }
            for (id, key) in [(HOTKEY_PAUSE, b'P'), (HOTKEY_NEXT, b'N'), (HOTKEY_MUTE, b'M')] {
                if RegisterHotKey(self.ctrl, id, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, key as u32) == 0 {
                    log(&format!("Tastenkürzel Strg+Alt+{} ist schon vergeben", key as char));
                }
            }
        }
    }

    // ---- screens -------------------------------------------------------------------------------

    /// What screen `i` should show now: its setting, the schedule or the playlist.
    fn desired(&self, i: usize) -> String {
        if let Some(v) = &self.args.scene {
            return v.clone();
        }
        let minute = || {
            let mut st = SYSTEMTIME::default();
            unsafe { GetLocalTime(&mut st) };
            st.wHour as u32 * 60 + st.wMinute as u32
        };
        rotate::wanted(&self.settings, i, minute, self.playlist_pos, self.pick_first)
    }

    /// Make the screens for the monitors and attach them to the desktop.
    fn attach(&mut self) -> Result<(), String> {
        let monitors = desktop::monitors();
        let rects: Vec<RECT> = if self.wallpaper {
            if self.settings.monitor_mode == 2 {
                vec![desktop::virtual_screen()]
            } else {
                monitors.iter().map(|m| m.rect).collect()
            }
        } else {
            let (w, h) = self.args.size.unwrap_or((1280, 720));
            vec![RECT { left: 0, top: 0, right: w, bottom: h }]
        };
        let covers: Vec<Vec<RECT>> = rects
            .iter()
            .map(|rect| if self.settings.monitor_mode == 2 && self.wallpaper { monitors.iter().map(|m| m.rect).collect() } else { vec![*rect] })
            .collect();
        // Still images handed to Windows on monitors that changed: put Windows' originals back
        // first (by monitor id, so this works after the change too); they are handed over anew.
        if self.wallpaper && self.screens.iter().any(|s| s.native) && !self.natives_fit(&rects, &covers) {
            log("Monitore geändert: Windows-Hintergründe zurückgesetzt");
            self.restore_all_native();
        }
        // Keep the scenes of screens that stay (same count): the windmill keeps its state.
        let mut old: Vec<Screen> = std::mem::take(&mut self.screens);
        let keep = old.len() == rects.len();
        for (i, (rect, covers)) in rects.iter().zip(covers).enumerate() {
            let mut s = Screen::new(*rect, covers);
            if keep {
                let o = &mut old[i];
                s.scene = o.scene.take();
                s.value = std::mem::take(&mut o.value);
                s.title = std::mem::take(&mut o.title);
                s.native = o.native;
                s.native_targets = std::mem::take(&mut o.native_targets);
                s.blank = o.blank;
                s.folder = std::mem::take(&mut o.folder);
                s.folder_pos = o.folder_pos;
                s.folder_dir = std::mem::take(&mut o.folder_dir);
                s.folder_next = o.folder_next;
            }
            self.screens.push(s);
        }
        for o in old {
            self.destroy_screen_window(o);
        }
        if self.pacer.is_none() {
            let primary = monitors.iter().find(|m| m.primary).map_or_else(desktop::primary_device, |m: &Monitor| m.device.clone());
            self.pacer = VBlankPacer::new(&primary);
            if self.pacer.is_none() {
                log("Kein Zugriff auf den Bildaufbau des Monitors, Takt per Zeitgeber");
            }
        }
        let mut first_error = None;
        for i in 0..self.screens.len() {
            if let Err(e) = self.attach_screen(i) {
                log(&format!("Monitor {}: {e}", i + 1));
                first_error.get_or_insert(e);
            }
        }
        if self.screens.iter().all(|s| s.swap.is_none() && !s.windowless()) {
            return Err(first_error.unwrap_or_else(|| "keine Zeichenfläche".into()));
        }
        self.reattach_at = None;
        Ok(())
    }

    /// Window and swap chain for screen `i`, and its scene if it has none yet.
    fn attach_screen(&mut self, i: usize) -> Result<(), String> {
        let value = self.desired(i);
        if self.screens[i].scene.is_none() && !self.screens[i].windowless() {
            self.screens[i].value.clear();
        }
        if !self.screens[i].windowless() {
            self.create_window(i)?;
        }
        if self.screens[i].value != value || (self.screens[i].scene.is_none() && !self.screens[i].windowless()) {
            self.switch_to(i, &value, false);
        } else {
            let (w, h) = self.screens[i].size();
            let scale = self.scale;
            if let Some(sc) = self.screens[i].scene.as_mut() {
                sc.resize(w, h, scale);
            }
        }
        Ok(())
    }

    unsafe fn create_surface_window(&self, rect: RECT) -> Result<(HWND, HWND), String> {
        if !self.wallpaper {
            let hwnd = CreateWindowExW(
                0,
                wide(SURFACE_CLASS).as_ptr(),
                wide(tr("Windmühle (Fenster)", "Windmill (window)")).as_ptr(),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                rect.width(),
                rect.height(),
                0,
                0,
                self.hinst,
                std::ptr::null_mut(),
            );
            return if hwnd == 0 { Err("Fenster konnte nicht erstellt werden".into()) } else { Ok((hwnd, 0)) };
        }
        let host = desktop::find_host().ok_or("Der Desktop (Progman) wurde nicht gefunden")?;
        // Never activated: starting or restarting must not take the focus (e.g. from a game).
        let hwnd = CreateWindowExW(WS_EX_NOACTIVATE, wide(SURFACE_CLASS).as_ptr(), wide("Windmühle").as_ptr(), WS_POPUP, rect.left, rect.top, rect.width(), rect.height(), 0, 0, self.hinst, std::ptr::null_mut());
        if hwnd == 0 {
            return Err("Fenster konnte nicht erstellt werden".into());
        }
        SetParent(hwnd, host.parent);
        SetWindowLongPtrW(hwnd, GWL_STYLE, (WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | WS_CLIPCHILDREN) as isize);
        let mut pts = [POINT { x: rect.left, y: rect.top }, POINT { x: rect.right, y: rect.bottom }];
        MapWindowPoints(0, host.parent, pts.as_mut_ptr(), 2);
        desktop::place(hwnd, &host, pts[0].x, pts[0].y, rect.width(), rect.height());
        if self.frames == 0 {
            log(&format!("Hintergrund-Ebene {:#x} ({:?})", host.parent, host.kind));
        }
        Ok((hwnd, host.parent))
    }

    fn create_window(&mut self, i: usize) -> Result<(), String> {
        let gpu = self.gpu.clone().ok_or("keine Grafik")?;
        let rect = self.screens[i].rect;
        let (hwnd, parent) = unsafe { self.create_surface_window(rect)? };
        let (w, h) = if self.wallpaper {
            (rect.width().max(1) as u32, rect.height().max(1) as u32)
        } else {
            let mut r = RECT::default();
            unsafe { GetClientRect(hwnd, &mut r) };
            (r.width().max(1) as u32, r.height().max(1) as u32)
        };
        match gpu.swap_chain(hwnd, w, h) {
            Ok(sc) => {
                log(&format!("Monitor {}: Zeichenfläche {w}x{h} ({}-Modell)", i + 1, if sc.flip { "Flip" } else { "Blit" }));
                let s = &mut self.screens[i];
                s.hwnd = hwnd;
                s.parent = parent;
                s.swap = Some(sc);
                s.redraw = true;
                s.last_frame = Instant::now();
                Ok(())
            }
            Err(e) => {
                unsafe { DestroyWindow(hwnd) };
                Err(e)
            }
        }
    }

    fn destroy_screen_window(&self, mut s: Screen) {
        s.fade = None;
        s.swap = None;
        s.scene = None;
        if s.hwnd != 0 && unsafe { IsWindow(s.hwnd) } != 0 {
            unsafe { DestroyWindow(s.hwnd) };
        }
    }

    /// Drop all windows (Explorer restarted, display changed); scenes stay.
    fn detach_windows(&mut self) {
        for s in &mut self.screens {
            s.fade = None;
            s.swap = None;
            if s.hwnd != 0 && unsafe { IsWindow(s.hwnd) } != 0 {
                unsafe { DestroyWindow(s.hwnd) };
            }
            s.hwnd = 0;
            s.house_resident = None;
            s.house_cleanup = false;
        }
    }

    /// Show `value` on screen `i`, crossfading from what was there.
    fn switch_to(&mut self, i: usize, value: &str, fade: bool) {
        let Some(gpu) = self.gpu.clone() else { return };
        log(&format!("Monitor {}: Hintergrund {value}", i + 1));
        // "No wallpaper": nothing of ours is drawn. (The test window has nothing else to show.)
        if library::is_none(value) && self.wallpaper {
            self.show_nothing(i, value);
            return;
        }
        // Coming from "no wallpaper": the window is made first, so the scene can use it.
        if self.screens[i].blank {
            self.screens[i].blank = false;
            if let Err(e) = self.create_window(i) {
                // The desktop is not there (yet): try again with the next attach.
                log(&format!("Monitor {}: {e}", i + 1));
                self.screens[i].value.clear();
                self.reattach_at = Some(Instant::now() + Duration::from_secs(2));
                return;
            }
        }
        // Folder: a slide show of its items.
        let mut shown = value.to_string();
        if let Some(dir) = value.strip_prefix(library::FOLDER_PREFIX) {
            let items = library::folder_items(Path::new(dir));
            let s = &mut self.screens[i];
            if items.is_empty() {
                s.error = Some(format!("{}: {dir}", tr("Ordner leer", "Folder empty")));
                shown = library::WINDMILL.into();
            } else {
                s.folder_pos = folder_start_pos(&s.folder_dir, value, s.folder_pos);
                s.folder_dir = value.to_string();
                s.folder_pos %= items.len();
                shown = items[s.folder_pos].clone();
                s.folder = items;
                let mins = rotate::folder_minutes(&self.settings);
                s.folder_next = Some(Instant::now() + Duration::from_secs(mins as u64 * 60));
            }
        } else {
            self.screens[i].folder.clear();
            self.screens[i].folder_dir.clear();
            self.screens[i].folder_next = None;
        }
        // Keep the last frame for the crossfade.
        let fade_seconds = self.settings.fade;
        // A crossfade would keep the old cat visible after the desktop takes her back.
        let room_has_cat = self.screens[i].house_resident.is_some();
        let snap = if fade && fade_seconds > 0.0 && !room_has_cat { self.snapshot(i) } else { None };
        let was_native = self.screens[i].native;
        self.screens[i].scene = None;
        self.screens[i].error = None;
        let (w, h) = self.screens[i].size();
        let area = Area { w, h, scale: self.scale, hwnd: self.screens[i].hwnd };
        let created = scene::create(&shown, &gpu, area, &self.settings, self.sound.as_ref());
        let mut sc = match created {
            Ok(sc) => sc,
            Err(e) => {
                log(&format!("Hintergrund \"{shown}\" geht nicht: {e}. Zeige die Windmühle."));
                self.screens[i].error = Some(e);
                scene::create(library::WINDMILL, &gpu, area, &self.settings, None).expect("windmill")
            }
        };
        if let Some(w) = sc.as_windmill() {
            if let Some(hours) = self.args.hours {
                w.fast_forward(hours * 3600.0);
            }
            if self.args.preroll > 0.0 {
                w.fast_forward(self.args.preroll);
            }
        }
        // Still image and the option: Windows shows it, nothing of ours runs.
        let still = sc.still_image().map(Path::to_path_buf);
        let s = &mut self.screens[i];
        s.title = sc.title();
        s.value = value.to_string();
        s.redraw = true;
        let native_now = self.wallpaper && self.settings.static_native && still.is_some();
        if native_now {
            if let Some(path) = still {
                if self.set_native(i, &path) {
                    let s = &mut self.screens[i];
                    s.scene = None;
                    s.house_resident = None;
                    s.house_cleanup = false;
                    s.fade = None;
                    s.native = true;
                    s.swap = None;
                    if s.hwnd != 0 {
                        unsafe { DestroyWindow(s.hwnd) };
                        s.hwnd = 0;
                    }
                    self.update_tray();
                    return;
                }
            }
        }
        if was_native {
            self.restore_native(i);
            self.screens[i].native = false;
            if self.screens[i].swap.is_none() {
                if let Err(e) = self.create_window(i) {
                    log(&format!("Monitor {}: {e}", i + 1));
                }
            }
            let (w, h) = self.screens[i].size();
            sc.resize(w, h, self.scale);
        }
        let s = &mut self.screens[i];
        s.scene = Some(sc);
        s.fade = snap.map(|snap| Fade { snap, start: Instant::now(), seconds: fade_seconds });
        s.playing = false; // set again by maintain
        self.update_tray();
    }

    /// Show nothing on screen `i`: no window, no scene, Windows' own wallpaper (also the one a
    /// still image of ours had replaced) is visible. The program goes on: tray, settings, cat.
    fn show_nothing(&mut self, i: usize, value: &str) {
        if self.screens[i].native {
            self.restore_native(i);
            self.screens[i].native = false;
        }
        let s = &mut self.screens[i];
        let parent = s.parent;
        let had_window = s.hwnd != 0;
        s.fade = None;
        s.swap = None;
        s.scene = None;
        s.error = None;
        s.folder.clear();
        s.folder_dir.clear();
        s.folder_next = None;
        s.house_resident = None;
        s.house_cleanup = false;
        s.covered = None;
        s.open_windows = 0;
        s.playing = false;
        s.redraw = false;
        s.blank = true;
        s.value = value.to_string();
        s.title = library::Entry::none().title;
        if had_window {
            unsafe { DestroyWindow(s.hwnd) };
            s.hwnd = 0;
            s.parent = 0;
            // Explorer may keep our last frame on the desktop layer: have it paint its own.
            desktop::restore_wallpaper(parent);
        }
        self.update_tray();
    }

    /// Render the current scene once more and keep it as a texture (for the crossfade).
    fn snapshot(&mut self, i: usize) -> Option<Texture> {
        let gpu = self.gpu.clone()?;
        let s = &mut self.screens[i];
        let swap = s.swap.as_ref()?;
        let scene = s.scene.as_mut()?;
        if scene.own_window() {
            return None;
        }
        let target = swap.target();
        let mut ctx = Ctx { gpu: &gpu, target, now: Instant::now(), scale: self.scale, mouse: None, audio: None, sound: None, force: true };
        gpu.begin(&target);
        gpu.clear(&target, [0.0, 0.0, 0.0, 1.0]);
        scene.render(&mut ctx).ok()?;
        let tex = gpu.texture(target.w, target.h, FMT_BGRA8, None, false).ok()?;
        gpu.copy(tex.tex.0, target.tex);
        Some(tex)
    }

    // ---- Windows' own wallpaper for still images ----------------------------------------------
    // original-hintergrund.txt keeps what Windows showed before (see `originals`). Windows'
    // wallpaper is only changed once its original is safely in that file; an original leaves
    // the file only once it is back.

    fn originals_path() -> PathBuf {
        settings::dir().join("original-hintergrund.txt")
    }

    /// The saved originals; None when the file is there but cannot be read (then nothing may
    /// be written over it).
    fn load_originals() -> Option<Originals> {
        match std::fs::read_to_string(Self::originals_path()) {
            Ok(text) => Some(Originals::parse(&text)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(Originals::default()),
            Err(e) => {
                log(&format!("original-hintergrund.txt nicht lesbar: {e}"));
                None
            }
        }
    }

    fn store_originals(o: &Originals) -> bool {
        let file = Self::originals_path();
        let result = if o.is_empty() {
            std::fs::remove_file(&file).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
        } else {
            std::fs::write(&file, o.serialize())
        };
        if let Err(e) = &result {
            log(&format!("original-hintergrund.txt nicht schreibbar: {e}"));
        }
        result.is_ok()
    }

    fn ensure_native(&mut self) -> bool {
        if self.native.is_none() {
            self.native = NativeWallpaper::new();
        }
        self.native.is_some()
    }

    /// Windows' fit for our settings: DWPOS_FIT or DWPOS_FILL.
    fn native_position(&self) -> u32 {
        if self.settings.fit == 1 {
            3
        } else {
            4
        }
    }

    /// Which of Windows' wallpapers show a still image on `monitors`: each monitor by its id,
    /// or all at once where Windows names no ids (only right when all show the same picture).
    fn native_targets(&mut self, monitors: &[RECT]) -> Option<Vec<Target>> {
        if !self.ensure_native() {
            return None;
        }
        let nw = self.native.as_ref()?;
        let ids: Option<Vec<Target>> = monitors.iter().map(|m| nw.id_of(*m).map(Target::Monitor)).collect();
        match ids {
            Some(ids) if !ids.is_empty() => Some(ids),
            _ if self.settings.monitor_mode != 1 => Some(vec![Target::All]),
            _ => None,
        }
    }

    /// The screens handed to Windows would stay the same with the screens at `rects`.
    fn natives_fit(&mut self, rects: &[RECT], covers: &[Vec<RECT>]) -> bool {
        if self.screens.len() != rects.len() {
            return false;
        }
        for i in 0..rects.len() {
            let s = &self.screens[i];
            if s.rect != rects[i] || s.monitors != covers[i] {
                return false;
            }
            if s.native {
                let had = s.native_targets.clone();
                if self.native_targets(&covers[i]) != Some(had) {
                    return false;
                }
            }
        }
        true
    }

    /// Hand the still image `path` of screen `i` to Windows. False: Windows' wallpaper is as
    /// before and our own renderer shows the picture.
    fn set_native(&mut self, i: usize, path: &Path) -> bool {
        let monitors = self.screens[i].monitors.clone();
        let Some(targets) = self.native_targets(&monitors) else {
            log(&format!("Monitor {}: Windows nennt keine Monitor-Kennungen, Standbild wird selbst gezeigt", i + 1));
            return false;
        };
        let Some(nw) = self.native.as_ref() else { return false };
        // Remember what Windows showed before (once, in a file: survives a crash). Without it
        // nothing of Windows' is touched.
        let Some(mut orig) = Self::load_originals() else { return false };
        if orig.position.is_none() {
            orig.position = nw.position();
            if orig.position.is_none() {
                log(&format!("Monitor {}: Windows-Anpassung nicht lesbar, Standbild wird selbst gezeigt", i + 1));
                return false;
            }
        }
        for t in &targets {
            if orig.has(t) {
                continue;
            }
            let before = match t {
                Target::All => nw.get_all(),
                Target::Monitor(id) => nw.get_monitor(id),
                Target::Legacy(_) => None,
            };
            if !before.is_some_and(|p| orig.remember(t.clone(), p)) {
                log(&format!("Monitor {}: bisheriger Windows-Hintergrund nicht lesbar, Standbild wird selbst gezeigt", i + 1));
                return false;
            }
        }
        if !Self::store_originals(&orig) {
            return false;
        }
        if !nw.set_position(self.native_position()) {
            log(&format!("Monitor {}: Windows-Anpassung nicht gesetzt", i + 1));
        }
        let picture = path.display().to_string();
        let ok = targets.iter().fold(true, |ok, t| {
            let set = match t {
                Target::All => nw.set_all(&picture),
                Target::Monitor(id) => nw.set_monitor(id, &picture),
                Target::Legacy(_) => false,
            };
            set && ok
        });
        log(&format!(
            "Monitor {}: Standbild an Windows übergeben{} ({})",
            i + 1,
            if targets == [Target::All] { " (für alle Monitore)" } else { "" },
            if ok { "ok" } else { "fehlgeschlagen" }
        ));
        if ok {
            self.screens[i].native_targets = targets;
        } else {
            // Partly done: put back what this changed, our own renderer takes over.
            let last = self.screens.iter().enumerate().all(|(j, s)| j == i || !s.native);
            self.restore_originals(|t| targets.contains(t), last);
        }
        ok
    }

    /// Put Windows' previous wallpaper back on the monitors of screen `i`; when no other
    /// screen is handed to Windows, everything still saved and the fit too.
    fn restore_native(&mut self, i: usize) {
        let targets = std::mem::take(&mut self.screens[i].native_targets);
        let last = self.screens.iter().enumerate().all(|(j, s)| j == i || !s.native);
        if last {
            self.restore_originals(|_| true, true);
        } else {
            self.restore_originals(|t| targets.contains(t), false);
        }
    }

    /// Put back everything saved (monitor changes, exit); no screen is handed to Windows after.
    fn restore_all_native(&mut self) {
        self.restore_originals(|_| true, true);
        for s in &mut self.screens {
            if s.native {
                s.native = false;
                s.native_targets.clear();
                // Shown anew by the next attach.
                s.value.clear();
            }
        }
    }

    /// Put back the saved originals `pick` chooses (and the fit with `position`). Only what
    /// Windows took leaves the file; the rest is tried again later (at the latest on exit).
    fn restore_originals(&mut self, pick: impl Fn(&Target) -> bool, position: bool) {
        let Some(mut orig) = Self::load_originals() else { return };
        if orig.is_empty() {
            return;
        }
        if !self.ensure_native() {
            log("Windows-Hintergrund nicht erreichbar, Wiederherstellen später");
            return;
        }
        let Some(nw) = self.native.as_ref() else { return };
        let failed = orig.restore(pick, |t, p| match t {
            Target::All => nw.set_all(p),
            Target::Monitor(id) => nw.set_monitor(id, p),
            Target::Legacy([left, top, right, bottom]) => nw.set(RECT { left: *left, top: *top, right: *right, bottom: *bottom }, p),
        });
        if failed > 0 {
            log(&format!("{failed} Windows-Hintergrund/-gründe nicht zurückgesetzt, später erneut"));
        }
        // The fit is shared by all monitors: back once nothing of ours is shown.
        if position && !orig.restore_position(|p| nw.set_position(p)) {
            log("Windows-Anpassung nicht zurückgesetzt, später erneut");
        }
        Self::store_originals(&orig);
    }

    // ---- device loss, display changes ---------------------------------------------------------

    /// The GPU went away (driver update, reset): new device, new swap chains; scenes keep their
    /// state where they can.
    fn recover_gpu(&mut self) {
        log("Grafikgerät verloren, erstelle es neu");
        self.gpu_lost = false;
        for s in &mut self.screens {
            s.fade = None;
            s.swap = None;
        }
        self.gpu = None;
        let gpu = match unsafe { Gpu::new() } {
            Ok(g) => Rc::new(g),
            Err(e) => {
                log(&format!("Grafik nicht wieder verfügbar: {e}"));
                self.reattach_at = Some(Instant::now() + Duration::from_secs(3));
                self.gpu_lost = true;
                return;
            }
        };
        self.gpu = Some(gpu.clone());
        for i in 0..self.screens.len() {
            if self.screens[i].windowless() {
                continue;
            }
            if self.screens[i].hwnd != 0 {
                let rect = self.screens[i].rect;
                let (w, h) = (rect.width().max(1) as u32, rect.height().max(1) as u32);
                match gpu.swap_chain(self.screens[i].hwnd, w, h) {
                    Ok(sc) => self.screens[i].swap = Some(sc),
                    Err(e) => log(&format!("Monitor {}: {e}", i + 1)),
                }
            }
            let keep = self.screens[i].scene.as_mut().is_some_and(|sc| sc.gpu_changed(&gpu).is_ok());
            if !keep {
                let value = self.screens[i].value.clone();
                self.screens[i].value.clear();
                self.switch_to(i, &value, false);
            }
            self.screens[i].redraw = true;
        }
    }

    fn display_changed(&mut self) {
        let (scale, refresh) = desktop::display_info();
        let monitors: Vec<RECT> = desktop::monitors().iter().map(|m| m.rect).collect();
        // Windows sends this also when nothing we care about changed (e.g. at start).
        let current: Vec<RECT> = self.screens.iter().flat_map(|s| s.monitors.clone()).collect();
        if monitors == current && scale == self.scale && refresh == self.refresh && self.screens.iter().all(|s| s.swap.is_some() || s.windowless()) {
            return;
        }
        log(&format!("Anzeige geändert: {} Monitor(e), Skalierung {scale}, {refresh} Hz", monitors.len()));
        self.scale = scale;
        self.refresh = refresh;
        self.pacer = None;
        if self.wallpaper {
            // Rebuild the windows: monitors, sizes and the desktop layer may all have changed.
            self.detach_windows();
            if let Err(e) = self.attach() {
                log(&format!("Neu anbinden fehlgeschlagen: {e}"));
                self.reattach_at = Some(Instant::now() + Duration::from_secs(2));
            }
        } else {
            self.pacer = VBlankPacer::new(&desktop::primary_device());
        }
    }

    // ---- sound -----------------------------------------------------------------------------------

    fn apply_sound_setting(&mut self) {
        if self.settings.sound && self.sound.is_none() {
            self.sound = Some(SoundOut::new(0.0));
            self.sessions = SessionWatch::new();
            log("Ton an");
        } else if !self.settings.sound && self.sound.is_some() {
            self.sound = None;
            self.sessions = None;
            log("Ton aus");
        }
    }

    /// The volume the conditions allow now (0 = silent).
    fn sound_gate(&self) -> f32 {
        let s = &self.settings;
        if !s.sound || self.muted || self.user_paused || self.resting.is_some() {
            return 0.0;
        }
        if self.screens.iter().all(|sc| sc.covered.is_some() || sc.scene.is_none()) {
            return 0.0;
        }
        if s.sound_only_free && self.screens.iter().any(|sc| sc.open_windows > 0) {
            return 0.0;
        }
        if s.sound_only_focus && !desktop::desktop_focused() {
            return 0.0;
        }
        if s.sound_yield && self.others_playing {
            return 0.0;
        }
        s.volume as f32 / 100.0
    }

    // ---- tray ----------------------------------------------------------------------------

    fn status_line(&self) -> String {
        let first = self.screens.first();
        let title = first.map_or(String::new(), |s| s.title.clone());
        let mut t = format!("{title}{}", self.status_suffix());
        if let Some(status) = first.and_then(|s| s.scene.as_ref()).map(|sc| sc.status()).filter(|s| !s.is_empty()) {
            t.push('\n');
            t.push_str(&status);
        }
        t
    }

    fn status_suffix(&self) -> String {
        if let Some(e) = self.screens.iter().find_map(|s| s.error.as_ref()) {
            format!(" · {}: {e}", tr("Fehler", "Error"))
        } else if self.user_paused {
            format!(" · {}", tr("pausiert", "paused"))
        } else if let Some(r) = &self.resting {
            format!(" · {} ({r})", tr("ruht", "resting"))
        } else if let Some(c) = self.screens.iter().find_map(|s| s.covered.as_ref()) {
            if self.screens.iter().all(|s| s.covered.is_some()) {
                format!(" · {} ({})", tr("ruht", "resting"), c.reason)
            } else {
                String::new()
            }
        } else {
            String::new()
        }
    }

    fn tray_data(&self) -> NOTIFYICONDATAW {
        let mut d: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        d.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        d.hWnd = self.ctrl;
        d.uID = 1;
        d.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        d.uCallbackMessage = WM_TRAY;
        d.hIcon = self.icon;
        let tip = format!("Windmühle · {}", self.status_line());
        for (dst, src) in d.szTip.iter_mut().zip(tip.encode_utf16().take(127)) {
            *dst = src;
        }
        d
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

    /// A balloon from the tray icon.
    fn notify(&self, title: &str, text: &str) {
        self.balloon(title, text, false);
    }

    /// A balloon from the tray icon; `quiet` without the notification sound.
    fn balloon(&self, title: &str, text: &str, quiet: bool) {
        if !self.tray_added {
            return;
        }
        let mut d = self.tray_data();
        d.uFlags |= NIF_INFO;
        for (dst, src) in d.szInfo.iter_mut().zip(text.encode_utf16().take(255)) {
            *dst = src;
        }
        for (dst, src) in d.szInfoTitle.iter_mut().zip(title.encode_utf16().take(63)) {
            *dst = src;
        }
        // NIIF_INFO, plus NIIF_NOSOUND (0x10) when quiet.
        d.dwInfoFlags = if quiet { 1 | 0x10 } else { 1 };
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &d) };
    }

    fn scene_menu(&self, entries: &[library::Entry], current: &str, monitor: usize, menu_scenes: &mut Vec<(usize, String)>) -> Menu {
        let scenes = Menu::new();
        let mut last_kind = None;
        let mut listed: Vec<library::Entry> = entries.to_vec();
        if let Some(c) = library::find(entries, current) {
            if !listed.iter().any(|e| e.value.eq_ignore_ascii_case(&c.value)) {
                listed.push(c);
            }
        }
        for e in &listed {
            if menu_scenes.len() >= 900 {
                break;
            }
            if last_kind.is_some() && last_kind != Some(e.kind) {
                scenes.separator();
            }
            last_kind = Some(e.kind);
            let id = ID_SCENE + menu_scenes.len() as u32;
            let text = match e.kind {
                Kind::Simulation => e.title.replace('&', "&&"),
                k => format!("{}  ({})", e.title.replace('&', "&&"), k.label()),
            };
            scenes.item(id, &text, e.value.eq_ignore_ascii_case(current), true);
            menu_scenes.push((monitor, e.value.clone()));
        }
        scenes
    }

    fn show_menu(&mut self) {
        crate::theme::refresh(self.settings.design);
        crate::theme::menu();
        let s = self.settings.clone();
        let root = Menu::new();
        for line in self.status_line().lines() {
            root.label(line);
        }
        root.separator();

        let entries = library::scan_cached(&s);
        let mut menu_scenes: Vec<(usize, String)> = Vec::new();
        if s.monitor_mode == 1 && self.screens.len() > 1 {
            for i in 0..self.screens.len() {
                let m = self.scene_menu(&entries, s.wallpaper_for(i), i, &mut menu_scenes);
                root.submenu(&format!("{} – Monitor {}", tr("Hintergrund", "Wallpaper"), i + 1), m);
            }
        } else {
            let m = self.scene_menu(&entries, &s.wallpaper, usize::MAX, &mut menu_scenes);
            root.submenu(tr("Hintergrund", "Wallpaper"), m);
        }
        let rotating = (!s.playlist.is_empty() && s.playlist_minutes > 0) || self.screens.iter().any(|x| !x.folder.is_empty());
        if rotating {
            root.item(ID_NEXT, tr("Nächster Hintergrund\tStrg+Alt+N", "Next wallpaper\tCtrl+Alt+N"), false, false);
        }
        let fit = Menu::new();
        fit.item(ID_FIT, tr("Füllen (Ränder abschneiden)", "Fill (crop the edges)"), s.fit == 0, true);
        fit.item(ID_FIT + 1, tr("Einpassen (ganzes Bild)", "Fit (whole picture)"), s.fit == 1, true);
        root.submenu(tr("Anpassung", "Fit"), fit);
        if self.wallpaper && desktop::monitors().len() > 1 {
            let mm = Menu::new();
            mm.item(ID_MONITORS, tr("Überall dasselbe", "The same everywhere"), s.monitor_mode == 0, true);
            mm.item(ID_MONITORS + 1, tr("Jeder Monitor eigenes", "Each monitor its own"), s.monitor_mode == 1, true);
            mm.item(ID_MONITORS + 2, tr("Über alle gespannt", "Spanned over all"), s.monitor_mode == 2, true);
            root.submenu(tr("Monitore", "Monitors"), mm);
        }
        root.separator();
        let wm = Menu::new();
        let progress = Menu::new();
        progress.item(ID_PROGRESS, tr("Anzeigen", "Show"), s.progress, false);
        progress.separator();
        progress.item(ID_PROGRESS_FROM_START, tr("Zählt ab Start der Windmühle", "Counts from the start of the wallpaper"), !s.progress_from_boot, true);
        progress.item(ID_PROGRESS_FROM_BOOT, tr("Zählt ab Windows-Start", "Counts from Windows start"), s.progress_from_boot, true);
        progress.separator();
        progress.item(ID_PROGRESS_RESET, tr("Von vorn beginnen", "Start over"), false, false);
        wm.submenu(tr("Fortschritt", "Progress"), progress);
        let styles = Menu::new();
        let mut experimental = false;
        for (i, st) in STYLES.iter().enumerate() {
            if st.experimental && !experimental {
                styles.separator();
                styles.label(tr("Experimentell", "Experimental"));
                experimental = true;
            }
            styles.item(ID_STYLE + i as u32, &format!("{}  {}", i + 1, st.name), i == s.style, true);
        }
        wm.submenu(tr("Stil", "Style"), styles);
        let points = Menu::new();
        for (k, &n) in POINT_CHOICES.iter().enumerate() {
            points.item(ID_POINTS + k as u32, &format!("{n} {}", tr("Punkte", "points")), n == s.points, true);
        }
        wm.submenu(tr("Punkte", "Points"), points);
        let speed = Menu::new();
        for (k, &v) in SPEED_CHOICES.iter().enumerate() {
            speed.item(ID_SPEED + k as u32, &format!("{} °/s", number(v)), (v - s.speed).abs() < 1e-9, true);
        }
        wm.submenu(tr("Tempo", "Speed"), speed);
        let dir = Menu::new();
        dir.item(ID_CLOCKWISE, tr("Im Uhrzeigersinn", "Clockwise"), s.clockwise, true);
        dir.item(ID_COUNTER, tr("Gegen den Uhrzeigersinn", "Counterclockwise"), !s.clockwise, true);
        wm.submenu(tr("Richtung", "Direction"), dir);
        let start = Menu::new();
        for (k, name) in [tr("Ausgewogen (Beweis)", "Balanced (proof)"), tr("Zufällig", "Random"), tr("Hüllenkante", "Hull edge")].iter().enumerate() {
            start.item(ID_START + k as u32, name, s.start == k as u32, true);
        }
        wm.submenu(tr("Startlinie", "Start line"), start);
        let trail = Menu::new();
        for (k, &v) in TRAIL_CHOICES.iter().enumerate() {
            let text = if v == 0.0 { tr("Aus", "Off").into() } else { format!("{} s", number(v)) };
            trail.item(ID_TRAIL + k as u32, &text, (v - s.trail).abs() < 1e-9, true);
        }
        wm.submenu(tr("Spur", "Trail"), trail);
        let glow = Menu::new();
        for (k, &v) in GLOW_CHOICES.iter().enumerate() {
            glow.item(ID_GLOW + k as u32, &format!("{:.0} %", v * 100.0), (v - s.glow).abs() < 1e-4, true);
        }
        wm.submenu(tr("Leuchtkraft", "Glow"), glow);
        let fps = Menu::new();
        for (k, &v) in FPS_CHOICES.iter().enumerate() {
            let text = if v == 0 { format!("Monitor ({} Hz)", self.refresh) } else { format!("{v} {}", tr("Bilder/s", "fps")) };
            fps.item(ID_FPS + k as u32, &text, v == s.fps, true);
        }
        wm.submenu(tr("Bildrate", "Frame rate"), fps);
        let reseed = Menu::new();
        for (k, &m) in RESEED_CHOICES.iter().enumerate() {
            reseed.item(ID_RESEED + k as u32, &minutes(m), m == s.reseed_minutes, true);
        }
        wm.submenu(tr("Neue Punkte automatisch", "New points automatically"), reseed);
        let cycle = Menu::new();
        for (k, &m) in STYLE_CYCLE_CHOICES.iter().enumerate() {
            cycle.item(ID_STYLE_CYCLE + k as u32, &minutes(m), m == s.style_minutes, true);
        }
        wm.submenu(tr("Stil automatisch wechseln", "Change style automatically"), cycle);
        wm.separator();
        wm.item(ID_NEW_POINTS, tr("Neue Punkte jetzt", "New points now"), false, false);
        root.submenu(tr("Windmühle", "Windmill"), wm);
        root.separator();
        root.item(ID_SOUND, tr("Ton\tStrg+Alt+M", "Sound\tCtrl+Alt+M"), s.sound && !self.muted, false);
        root.item(ID_PAUSE, tr("Pause\tStrg+Alt+P", "Pause\tCtrl+Alt+P"), self.user_paused, false);
        if self.wallpaper {
            root.item(ID_PAUSE_COVERED, tr("Ruhen, wenn verdeckt", "Rest when covered"), s.pause_when_covered, false);
            root.item(ID_AUTOSTART, tr("Mit Windows starten", "Start with Windows"), autostart_here(), false);
        }
        let design = Menu::new();
        for (i, label) in [tr("Wie Windows", "Like Windows"), tr("Hell", "Light"), tr("Dunkel", "Dark")].iter().enumerate() {
            design.item(ID_DESIGN + i as u32, label, s.design == i as u32, true);
        }
        root.submenu(tr("Design", "Appearance"), design);
        root.item(ID_CAT, tr("Katze auf dem Desktop", "Cat on the desktop"), crate::katze::wanted(), false);
        if crate::katze::is_embedded_here() {
            root.item(ID_CAT_MENU, tr("Katzenmenü …", "Cat menu …"), false, false);
        }
        if let Some(u) = self.update.lock().ok().and_then(|u| u.clone()) {
            root.separator();
            let text = if self.downloading {
                format!("{} {} …", tr("Update wird geladen:", "Downloading update:"), u.version)
            } else {
                format!("{} {} …", tr("Update installieren:", "Install update:"), u.version)
            };
            root.item(ID_UPDATE, &text, false, false);
        }
        root.separator();
        root.item(ID_SETTINGS, tr("Einstellungen …", "Settings …"), false, false);
        root.item(ID_QUIT, tr("Beenden", "Quit"), false, false);

        self.menu_scenes = menu_scenes;
        let cmd = unsafe {
            let mut pt = POINT::default();
            GetCursorPos(&mut pt);
            let owner = if self.wallpaper { self.ctrl } else { self.screens.first().map_or(self.ctrl, |s| s.hwnd) };
            SetForegroundWindow(owner);
            let cmd = TrackPopupMenu(root.0, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, pt.x, pt.y, 0, owner, std::ptr::null());
            PostMessageW(owner, WM_NULL, 0, 0);
            DestroyMenu(root.0);
            cmd as u32
        };
        if cmd != 0 {
            self.command(cmd);
        }
    }

    fn command(&mut self, id: u32) {
        let index = |base: u32, len: usize| (id >= base && id < base + len as u32).then(|| (id - base) as usize);
        let old = self.settings.clone();
        let mut new = old.clone();
        if let Some(i) = index(ID_SCENE, self.menu_scenes.len()) {
            let (monitor, value) = self.menu_scenes[i].clone();
            if monitor == usize::MAX {
                new.wallpaper = value;
            } else {
                new.set_wallpaper_for(monitor, &value);
            }
            // Picking one by hand shows it; the playlist goes on from there later.
            self.pick_first = true;
            self.playlist_next = None;
        } else if let Some(k) = index(ID_FIT, 2) {
            new.fit = k as u32;
        } else if let Some(k) = index(ID_DESIGN, 3) {
            new.design = k as u32;
        } else if let Some(k) = index(ID_MONITORS, 3) {
            new.monitor_mode = k as u32;
        } else if let Some(i) = index(ID_STYLE, STYLES.len()) {
            new.style = i;
        } else if let Some(k) = index(ID_POINTS, POINT_CHOICES.len()) {
            new.points = POINT_CHOICES[k];
        } else if let Some(k) = index(ID_SPEED, SPEED_CHOICES.len()) {
            new.speed = SPEED_CHOICES[k];
        } else if id == ID_CLOCKWISE || id == ID_COUNTER {
            new.clockwise = id == ID_CLOCKWISE;
        } else if let Some(k) = index(ID_START, 3) {
            new.start = k as u32;
        } else if let Some(k) = index(ID_TRAIL, TRAIL_CHOICES.len()) {
            new.trail = TRAIL_CHOICES[k];
        } else if let Some(k) = index(ID_GLOW, GLOW_CHOICES.len()) {
            new.glow = GLOW_CHOICES[k];
        } else if let Some(k) = index(ID_FPS, FPS_CHOICES.len()) {
            new.fps = FPS_CHOICES[k];
        } else if let Some(k) = index(ID_RESEED, RESEED_CHOICES.len()) {
            new.reseed_minutes = RESEED_CHOICES[k];
        } else if let Some(k) = index(ID_STYLE_CYCLE, STYLE_CYCLE_CHOICES.len()) {
            new.style_minutes = STYLE_CYCLE_CHOICES[k];
        } else if id == ID_PROGRESS {
            new.progress = !new.progress;
        } else if id == ID_PROGRESS_FROM_START || id == ID_PROGRESS_FROM_BOOT {
            new.progress_from_boot = id == ID_PROGRESS_FROM_BOOT;
        } else if id == ID_PROGRESS_RESET {
            for w in self.screens.iter_mut().filter_map(|s| s.scene.as_mut()).filter_map(|sc| sc.as_windmill()) {
                w.reset_progress();
            }
        } else if id == ID_NEW_POINTS {
            for w in self.screens.iter_mut().filter_map(|s| s.scene.as_mut()).filter_map(|sc| sc.as_windmill()) {
                w.new_points(MANUAL_FADE);
            }
            self.collect_windmill_settings();
            new = self.settings.clone();
        } else if id == ID_PAUSE {
            self.set_paused(!self.user_paused);
        } else if id == ID_SOUND {
            if new.sound && self.muted {
                self.muted = false;
            } else {
                new.sound = !new.sound;
            }
        } else if id == ID_NEXT {
            self.next_wallpaper();
        } else if id == ID_PAUSE_COVERED {
            new.pause_when_covered = !new.pause_when_covered;
            self.next_cover_check = Instant::now();
        } else if id == ID_UPDATE {
            self.install_update();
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
                message_box(tr("Der Autostart-Eintrag konnte nicht geändert werden.", "The autostart entry could not be changed."), true);
            }
            log(&format!("Autostart {}", if on { "an" } else { "aus" }));
        } else if id == ID_CAT {
            if crate::katze::wanted() {
                crate::katze::set_wanted(false);
                crate::katze::stop();
            } else {
                crate::katze::set_wanted(true);
                self.cat_failed = false;
                self.keep_cat();
            }
        } else if id == ID_CAT_MENU {
            crate::katze::open_menu();
        } else if id == ID_QUIT {
            self.quit = true;
        }
        if new != old {
            self.apply_settings(old, new);
        }
        self.save();
        self.update_tray();
    }

    /// Seed and style the windmill changed by itself (automatic changes, new points).
    fn collect_windmill_settings(&mut self) {
        let mut changed = None;
        for w in self.screens.iter_mut().filter_map(|s| s.scene.as_mut()).filter_map(|sc| sc.as_windmill()) {
            if w.dirty {
                w.dirty = false;
                changed = Some(w.changed_settings());
            }
        }
        if let Some((seed, style)) = changed {
            self.settings.seed = seed;
            self.settings.style = style;
            self.save();
            self.update_tray();
        }
    }

    /// Take over new settings: scenes, sound, screens, hotkeys.
    fn apply_settings(&mut self, old: Settings, new: Settings) {
        self.settings = new.clone();
        crate::i18n::set_language(new.language);
        for s in &mut self.screens {
            if let Some(sc) = s.scene.as_mut() {
                sc.settings_changed(&old, &new);
            }
            s.redraw = true;
        }
        if new.fit != old.fit && self.screens.iter().any(|s| s.native) {
            // Still images shown by Windows: its fit is one setting for all monitors. Its
            // original stays saved (set_native saved it) for the restore.
            let saved = Self::load_originals().is_some_and(|o| o.position.is_some());
            if saved && self.ensure_native() {
                let p = self.native_position();
                if !self.native.as_ref().is_some_and(|nw| nw.set_position(p)) {
                    log("Windows-Anpassung nicht gesetzt");
                }
            }
        }
        if new.sound != old.sound {
            self.apply_sound_setting();
            // Videos are made with or without their sound: make them again.
            for i in 0..self.screens.len() {
                if library::kind_of(Path::new(&self.screens[i].value)) == Some(Kind::Video) || self.screens[i].value.starts_with(library::FOLDER_PREFIX) {
                    let v = self.screens[i].value.clone();
                    self.screens[i].value.clear();
                    self.switch_to(i, &v, false);
                }
            }
        }
        if new.hotkeys != old.hotkeys {
            self.register_hotkeys();
        }
        if new.pause_when_covered != old.pause_when_covered {
            self.next_cover_check = Instant::now();
        }
        if rotate::playlist_restarts(&old, &new) {
            (self.playlist_pos, self.pick_first) = playlist_start(&new);
            self.playlist_next = None;
        }
        if new.monitor_mode != old.monitor_mode && self.wallpaper {
            self.detach_windows();
            for s in &mut self.screens {
                s.scene = None;
                s.value.clear();
            }
            if let Err(e) = self.attach() {
                log(&format!("Anbinden fehlgeschlagen: {e}"));
                self.reattach_at = Some(Instant::now() + Duration::from_secs(2));
            }
        } else if new.static_native != old.static_native {
            for i in 0..self.screens.len() {
                let v = self.screens[i].value.clone();
                self.screens[i].value.clear();
                self.switch_to(i, &v, false);
            }
        }
        self.update_wallpapers(true);
    }

    /// Apply the settings file (written by the settings window) to the running wallpaper.
    fn reload_settings(&mut self) {
        self.ini_stamp.set(settings::stamp(&self.ini));
        let mut new = Settings::load(&self.ini);
        log("Einstellungen neu geladen");
        // The windmill keeps its current points unless their number or start line changed.
        if new.points == self.settings.points && new.start == self.settings.start {
            new.seed = self.settings.seed;
        }
        let old = self.settings.clone();
        if new != old {
            self.apply_settings(old, new);
        }
        self.save();
        self.update_tray();
    }

    /// Switch screens whose wanted wallpaper changed (settings, playlist, schedule).
    fn update_wallpapers(&mut self, fade: bool) {
        for i in 0..self.screens.len() {
            let want = self.desired(i);
            if self.screens[i].value != want {
                self.switch_to(i, &want, fade);
            }
        }
    }

    fn next_wallpaper(&mut self) {
        let mut any = false;
        for i in 0..self.screens.len() {
            if !self.screens[i].folder.is_empty() {
                self.screens[i].folder_next = Some(Instant::now());
                any = true;
            }
        }
        if !self.settings.playlist.is_empty() {
            rotate::playlist_skip(&self.settings, &mut self.playlist_pos, &mut self.pick_first);
            self.playlist_next = None;
            any = true;
        }
        if any {
            self.advance_rotations(true);
        }
    }

    fn key(&mut self, vk: u32) {
        let old = self.settings.clone();
        let mut new = old.clone();
        match vk {
            0x31..=0x39 => new.style = ((vk - 0x31) as usize).min(STYLES.len() - 1),
            0x25 => new.style = (new.style + STYLES.len() - 1) % STYLES.len(),
            0x27 => new.style = (new.style + 1) % STYLES.len(),
            0x20 => self.set_paused(!self.user_paused),
            0x4E => self.next_wallpaper(),
            0x52 => {
                for w in self.screens.iter_mut().filter_map(|s| s.scene.as_mut()).filter_map(|sc| sc.as_windmill()) {
                    w.new_points(MANUAL_FADE);
                }
            }
            0x1B => self.quit = true,
            _ => return,
        }
        if new != old {
            self.apply_settings(old, new);
        }
        self.save();
    }

    fn save(&self) {
        // Test runs in a window (maybe with --szene) must not change the real settings.
        if !self.wallpaper {
            return;
        }
        if let Err(e) = self.settings.save(&self.ini) {
            log(&format!("Einstellungen nicht gespeichert: {e}"));
        }
        self.ini_stamp.set(settings::stamp(&self.ini));
    }

    fn set_paused(&mut self, paused: bool) {
        self.user_paused = paused;
        for w in self.screens.iter_mut().filter_map(|s| s.scene.as_mut()).filter_map(|sc| sc.as_windmill()) {
            w.set_paused(paused);
        }
        log(if paused { "Pause" } else { "Weiter" });
        self.update_tray();
    }

    /// Ask GitHub whether there is a newer version (on a helper thread). Automatic checks wait
    /// while the connection is metered; they are tried again later.
    fn look_for_update(&mut self) {
        if update::metered() {
            log("Update-Prüfung verschoben: getaktete Verbindung");
            return;
        }
        self.settings.update_checked = update::now_unix();
        self.save();
        update::check_in_background(self.ctrl, self.update.clone(), self.settings.update_previews);
    }

    fn install_update(&mut self) {
        if self.downloading {
            return;
        }
        let Some(info) = self.update.lock().ok().and_then(|u| u.clone()) else { return };
        let text = format!(
            "{} {} → {}\n\n{}",
            tr("Windmühle aktualisieren?", "Update the wallpaper?"),
            install::VERSION,
            info.version,
            tr("Die neue Version wird von GitHub geladen, geprüft und installiert. Deine Einstellungen bleiben.", "The new version is downloaded from GitHub, checked and installed. Your settings stay.")
        );
        let yes = unsafe { MessageBoxW(0, wide(&text).as_ptr(), wide("Windmühle").as_ptr(), MB_YESNO | MB_ICONQUESTION) } == IDYES;
        if !yes {
            return;
        }
        self.download_update(info, false);
    }

    /// Installing by itself: switched on, looked for, running from the installed copy, and not
    /// a version that was already tried (a failing one must not restart the wallpaper forever).
    fn installs_by_itself(&self, info: &update::UpdateInfo) -> bool {
        self.wallpaper
            && self.settings.update_check
            && self.settings.update_auto
            && self.settings.update_tried != info.version
            && info.sha256.is_some()
            && std::env::current_exe().is_ok_and(|exe| install::same_exe(&exe, &install::installed_exe()))
    }

    fn download_update(&mut self, info: update::UpdateInfo, quietly: bool) {
        // Downloading takes a moment: on a helper thread, so the wallpaper keeps moving.
        self.downloading_quietly = quietly;
        self.downloading = true;
        self.update_tray();
        log(&format!("Update auf {}: wird geladen", info.version));
        let (slot, hwnd) = (self.download.clone(), self.ctrl);
        update::download_in_background(info, move |result| {
            if let Ok(mut s) = slot.lock() {
                *s = Some(result);
            }
            unsafe { PostMessageW(hwnd, WM_UPDATE_READY, 0, 0) };
        });
    }

    /// The download is done: start the checked file (it installs itself and starts the
    /// wallpaper again) and make way, or say what went wrong.
    fn update_downloaded(&mut self) {
        let Some(result) = self.download.lock().ok().and_then(|mut d| d.take()) else { return };
        self.downloading = false;
        let quietly = self.downloading_quietly;
        if quietly && result.is_ok() {
            if let Some(info) = self.update.lock().ok().and_then(|u| u.clone()) {
                self.settings.update_tried = info.version;
                self.save();
            }
        }
        match result.and_then(|file| update::start_installer(&file)) {
            Ok(()) => {
                log("Update geladen und geprüft, Installation gestartet");
                self.quit = true;
            }
            Err(e) => {
                log(&format!("Update fehlgeschlagen: {e}"));
                self.update_tray();
                if quietly {
                    // Most likely the network: try again in an hour.
                    self.auto_install = Some(Instant::now() + Duration::from_secs(3600));
                } else {
                    message_box(&format!("{}\n{e}", tr("Das Update ging nicht:", "The update failed:")), true);
                }
            }
        }
    }

    // ---- loop ----------------------------------------------------------------------------

    fn drawing(&self, s: &Screen) -> bool {
        // WINDMILL_IMMER_ZEICHNEN: measurements while windows cover the desktop.
        let always = std::env::var_os("WINDMILL_IMMER_ZEICHNEN").is_some();
        s.swap.is_some() && s.scene.is_some() && !self.user_paused && (self.resting.is_none() || always) && (s.covered.is_none() || self.args.screenshot.is_some() || always)
    }

    /// Frames per second a scene gets (0 = every vertical blank).
    fn fps_cap(&self, pace: Pace) -> Option<u32> {
        self.fps_cap_at(pace, self.refresh)
    }

    /// The same for a monitor with `refresh` Hz. The frame rate setting limits every scene.
    fn fps_cap_at(&self, pace: Pace, refresh: u32) -> Option<u32> {
        let Pace::Vsync(cap) = pace else { return None };
        let limit = if self.settings.fps == 0 { refresh } else { self.settings.fps.min(refresh) };
        let cap = if cap == 0 { limit } else { cap.min(limit) };
        Some(if self.on_battery && self.settings.battery == 1 { (cap / 2).max(5) } else { cap })
    }

    /// Shortest time between two presents of a screen whose scene sets its own time (video, GIF):
    /// None without an active cap. Only the frame rate setting and battery saving count here;
    /// a medium that is not faster than the cap keeps running as before.
    fn timed_min_interval(&self, s: &Screen) -> Option<Duration> {
        let media = s.scene.as_ref().and_then(|sc| sc.frame_rate());
        timed_min_interval(self.settings.fps, self.refresh, self.on_battery && self.settings.battery == 1, media)
    }

    fn run(&mut self) {
        while !self.quit {
            let turn = Instant::now();
            if let Some((start, frames, turns, render, maint)) = self.stats.as_mut() {
                *turns += 1;
                if start.elapsed() >= Duration::from_secs(10) {
                    let secs = start.elapsed().as_secs_f64();
                    log(&format!(
                        "Statistik: {:.1} Bilder/s, {:.1} Durchläufe/s, Zeichnen {:.2} ms/Bild, Pflege {:.3} ms/Durchlauf, gezeigt M1 {:.1}/s M2 {:.1}/s, besetzt M1 {:.1}/s M2 {:.1}/s",
                        *frames as f64 / secs,
                        *turns as f64 / secs,
                        render.as_secs_f64() * 1000.0 / (*frames).max(1) as f64,
                        maint.as_secs_f64() * 1000.0 / (*turns).max(1) as f64,
                        self.counts[0] as f64 / secs,
                        self.counts[1] as f64 / secs,
                        self.counts[2] as f64 / secs,
                        self.counts[3] as f64 / secs
                    ));
                    let mut takt = String::new();
                    for (i, sc) in self.screens.iter_mut().enumerate() {
                        if sc.phases.iter().sum::<u32>() > 0 {
                            takt.push_str(&format!(" | M{}: {:?}", i + 1, sc.phases));
                        }
                        sc.phases = [0; 10];
                        if !sc.gaps.is_empty() {
                            let list: Vec<String> = sc.gaps.iter().map(|(ms, n)| format!("{ms}:{n}")).collect();
                            log(&format!("Statistik: Abstände M{} (ms:Anzahl) {}", i + 1, list.join(" ")));
                        }
                        sc.gaps.clear();
                    }
                    if !takt.is_empty() {
                        log(&format!("Statistik: Bilder nach Zehnteln zwischen zwei Bildaufbauten{takt}"));
                    }
                    self.counts = [0; 4];
                    *start = Instant::now();
                    *frames = 0;
                    *turns = 0;
                    *render = Duration::ZERO;
                    *maint = Duration::ZERO;
                }
            }
            self.pump();
            self.handle_events();
            if self.quit {
                break;
            }
            if self.gpu_lost && self.reattach_at.is_none_or(|t| Instant::now() >= t) {
                self.recover_gpu();
            }
            let m0 = Instant::now();
            self.maintain();
            self.poll_house();
            let now = Instant::now();
            if self.stats.is_some() {
                let took = now - m0;
                if took > Duration::from_millis(2) {
                    log(&format!("Statistik: Pflege dauerte {:.1} ms (Fenster {:.1}, Ton {:.1})", took.as_secs_f64() * 1000.0, self.took.0 * 1000.0, self.took.1 * 1000.0));
                }
                self.took = (0.0, 0.0);
            }
            if let Some(st) = self.stats.as_mut() {
                st.4 += now - turn;
            }
            // A monitor's last frame is still queued: wait for it in the kernel, not in a loop.
            if !self.blocked.is_empty() {
                let screens: Vec<usize> = std::mem::take(&mut self.blocked);
                let handles: Vec<HANDLE> = screens.iter().filter_map(|&i| self.screens.get(i)?.swap.as_ref()).map(|s| s.waitable()).filter(|&h| h != 0).collect();
                if !handles.is_empty() {
                    let r = unsafe { MsgWaitForMultipleObjectsEx(handles.len() as u32, handles.as_ptr(), 50, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
                    if (r as usize) < handles.len() {
                        let h = handles[r as usize];
                        for &i in &screens {
                            if let Some(sw) = self.screens.get_mut(i).and_then(|s| s.swap.as_mut()) {
                                if sw.waitable() == h {
                                    sw.grant();
                                }
                            }
                        }
                    }
                    self.frame();
                    continue;
                }
            }
            // Which screens want frames, and how often.
            let mut vsync_fps = 0u32;
            let mut next_at: Option<Instant> = None;
            for i in 0..self.screens.len() {
                self.screens[i].send_at = None;
                let s = &self.screens[i];
                if !self.drawing(s) {
                    continue;
                }
                let pace = if s.fade.is_some() || s.redraw { Pace::Vsync(0) } else { s.scene.as_ref().unwrap().pace() };
                if let Pace::Vsync(_) = pace {
                    if let Some(t) = self.own_send_time(i, pace) {
                        self.screens[i].send_at = Some(t);
                        next_at = Some(next_at.map_or(t, |n: Instant| n.min(t)));
                        continue;
                    }
                }
                match pace {
                    Pace::Vsync(_) => vsync_fps = vsync_fps.max(self.fps_cap(pace).unwrap_or(60)),
                    Pace::At(t) => {
                        // Not before the cap allows the next present (the clock keeps running).
                        let s = &self.screens[i];
                        let t = self.timed_min_interval(s).map_or(t, |gap| t.max(s.last_frame + gap));
                        next_at = Some(next_at.map_or(t, |n: Instant| n.min(t)));
                    }
                    Pace::Idle => {}
                }
            }
            if vsync_fps == 0 && next_at.is_none() {
                if let Some(p) = &self.pacer {
                    p.set_active(false);
                }
                self.set_hires_timer(false);
                if self.screens.iter().any(|s| s.house_cleanup) {
                    self.frame();
                }
                wait(if self.screens.iter().any(|s| s.covered.is_some() || s.house_resident.is_some() || s.house_cleanup) { 125 } else { 1000 });
                continue;
            }
            if vsync_fps > 0 {
                // Every n-th blank, at least as often as wanted (30 on 200 Hz: every 6th = 33).
                let n = (self.refresh / vsync_fps.max(1)).max(1);
                if let Some(event) = self.pacer.as_ref().map(|p| {
                    p.set_every(n);
                    p.set_active(true);
                    p.event()
                }) {
                    self.set_hires_timer(false);
                    let timeout = (2000 * n / self.refresh.max(1)).clamp(20, 200);
                    // Screens with their own time (other monitors, videos) wake us too.
                    let mut handles = vec![event];
                    if let Some(timer) = next_at.and_then(|t| self.arm_timer(t)) {
                        handles.push(timer);
                    }
                    let r = unsafe { MsgWaitForMultipleObjectsEx(handles.len() as u32, handles.as_ptr(), timeout, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
                    if r >= WAIT_OBJECT_0 + handles.len() as u32 && r != WAIT_TIMEOUT {
                        continue; // messages first
                    }
                } else {
                    self.set_hires_timer(true);
                    let due = now + Duration::from_secs_f64(1.0 / vsync_fps as f64);
                    self.sleep_until(next_at.map_or(due, |t| t.min(due)));
                }
            } else if let Some(t) = next_at {
                if let Some(p) = &self.pacer {
                    p.set_active(false);
                }
                if t > now {
                    self.sleep_until(t);
                    if Instant::now() < t {
                        continue; // woken by a message
                    }
                }
            }
            let t = Instant::now();
            self.frame();
            if let Some(st) = self.stats.as_mut() {
                st.1 += 1;
                st.3 += t.elapsed();
            }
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
                        self.detach_windows();
                        self.reattach_at = Some(Instant::now() + Duration::from_millis(1500));
                    }
                }
                Event::DisplayChanged => self.display_changed(),
                Event::SurfaceLost(h) => {
                    if self.screens.iter().any(|s| s.hwnd == h) {
                        log("Zeichenfläche wurde vom System entfernt, binde neu an");
                        for s in &mut self.screens {
                            if s.hwnd == h {
                                s.hwnd = 0;
                            }
                        }
                        self.detach_windows();
                        self.reattach_at = Some(Instant::now() + Duration::from_millis(1500));
                    }
                }
                Event::Redraw => self.screens.iter_mut().for_each(|s| s.redraw = true),
                Event::Key(k) => self.key(k),
                Event::ReloadSettings => self.reload_settings(),
                Event::LookForUpdate => {
                    // The settings window found a newer version: look now, whenever we last did,
                    // unless one is already known or on its way.
                    let known = self.update.lock().is_ok_and(|u| u.is_some());
                    if self.settings.update_check && !known && !self.downloading {
                        log("Einstellungsfenster meldet ein Update");
                        self.look_for_update();
                    }
                }
                Event::Recheck => {
                    let soon = Instant::now() + Duration::from_millis(100);
                    if self.next_cover_check > soon {
                        self.next_cover_check = soon;
                    }
                }
                Event::Hotkey(HOTKEY_PAUSE) => self.set_paused(!self.user_paused),
                Event::Hotkey(HOTKEY_NEXT) => self.next_wallpaper(),
                Event::Hotkey(HOTKEY_MUTE) => {
                    if self.settings.sound {
                        self.muted = !self.muted;
                    } else {
                        let old = self.settings.clone();
                        let mut new = old.clone();
                        new.sound = true;
                        self.muted = false;
                        self.apply_settings(old, new);
                        self.save();
                    }
                    log(if self.muted || !self.settings.sound { "Ton stumm" } else { "Ton an" });
                    self.update_tray();
                }
                Event::Hotkey(_) => {}
                Event::DisplayPower(on) => {
                    self.display_on = on;
                    self.next_slow_check = Instant::now();
                }
                Event::PowerSource(battery) => {
                    self.on_battery = battery;
                    log(if battery { "Akkubetrieb" } else { "Netzbetrieb" });
                    self.next_slow_check = Instant::now();
                }
                Event::Resumed => {
                    log("Aus dem Standby zurück");
                    if self.gpu.as_ref().is_some_and(|g| g.removed().is_some()) {
                        self.gpu_lost = true;
                    }
                    self.screens.iter_mut().for_each(|s| s.redraw = true);
                }
                Event::UpdateFound => {
                    if let Some(u) = self.update.lock().ok().and_then(|u| u.clone()) {
                        log(&format!("Neue Version verfügbar: {}", u.version));
                        self.update_tray();
                        if self.installs_by_itself(&u) {
                            self.auto_install = Some(Instant::now());
                            self.next_cat_check = Instant::now();
                        } else if update::should_notify(&self.settings.update_notified, &u.version) {
                            self.settings.update_notified = u.version.clone();
                            self.save();
                            self.notify(tr("Neue Version der Windmühle", "New version of the wallpaper"), &format!("{} {} – {}", tr("Version", "Version"), u.version, tr("Installieren über das Menü im Infobereich.", "Install it from the tray menu.")));
                        }
                    }
                }
                Event::UpdateReady => self.update_downloaded(),
                Event::CatOn => {
                    self.cat_failed = false;
                    // Asked for while she is here already: she comes.
                    if crate::katze::is_embedded_here() {
                        crate::katze::call();
                    }
                    self.keep_cat();
                }
            }
            if self.quit {
                return;
            }
        }
    }

    /// Keep the cat as she is wanted: start her thread, or take over from a cat that runs on
    /// her own (started before the wallpaper was).
    fn keep_cat(&mut self) {
        if !self.wallpaper {
            return;
        }
        if self.cat_thread.as_ref().is_some_and(|t| t.is_finished()) {
            let started = self.cat_thread.take().and_then(|t| t.join().ok()).unwrap_or(false);
            self.cat_failed = !started;
        }
        if let Some((title, text)) = crate::katze::take_note() {
            self.notify(&title, &text);
        }
        if self.cat_thread.is_some() || self.cat_failed || !crate::katze::wanted() {
            return;
        }
        if crate::katze::running() != 0 {
            // A cat in a process of her own makes way; ours starts at a later look.
            crate::katze::dismiss();
            return;
        }
        match std::thread::Builder::new().name("katze".into()).spawn(crate::katze::run_embedded) {
            Ok(t) => self.cat_thread = Some(t),
            Err(e) => {
                log(&format!("Katze nicht gestartet: {e}"));
                self.cat_failed = true;
            }
        }
    }

    /// Let the cat's thread end properly (she saves her memory) before the program does.
    fn stop_cat(&mut self) {
        let Some(thread) = self.cat_thread.take() else { return };
        if crate::katze::is_embedded_here() {
            crate::katze::stop();
        }
        let until = Instant::now() + Duration::from_secs(1);
        while !thread.is_finished() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Everything that is checked now and then: surfaces, covered monitors, pause rules,
    /// sound conditions, playlist and schedule.
    fn maintain(&mut self) {
        let now = Instant::now();
        if now >= self.next_cat_check {
            self.next_cat_check = now + Duration::from_secs(2);
            self.keep_cat();
            if self.auto_install.is_some_and(|at| now >= at) && !self.downloading && !crate::katze::game_in_front() {
                self.auto_install = None;
                // Asked again: it may have been switched off while waiting.
                if let Some(info) = self.update.lock().ok().and_then(|u| u.clone()).filter(|u| self.installs_by_itself(u)) {
                    self.balloon(tr("Windmühle", "Windmill"), &format!("{} {}", tr("Neue Version wird installiert:", "Installing the new version:"), info.version), true);
                    self.download_update(info, true);
                }
            }
        }
        // A wallpaper that runs for days looks for a new version twice a day (not while one is
        // already known or being downloaded).
        if now >= self.next_update_look {
            self.next_update_look = now + Duration::from_secs(600);
            let known = self.update.lock().is_ok_and(|u| u.is_some());
            if !known && !self.downloading && self.tray_added && update::recheck_due(&self.settings) {
                self.look_for_update();
            }
        }
        if self.screens.iter().all(|s| s.swap.is_none() && !s.windowless()) || self.screens.is_empty() {
            if let Some(at) = self.reattach_at {
                if now >= at && !self.gpu_lost {
                    if let Err(e) = self.attach() {
                        log(&format!("Anbinden fehlgeschlagen: {e}"));
                        self.reattach_at = Some(now + Duration::from_secs(3));
                    }
                }
            }
        } else if let Some(at) = self.reattach_at {
            if now >= at && self.screens.iter().any(|s| s.swap.is_none() && !s.windowless()) {
                self.reattach_at = None;
                let _ = self.attach();
            }
        }
        if now >= self.next_slow_check {
            self.next_slow_check = now + Duration::from_secs(3);
            self.check_rules();
        }
        if self.wallpaper && now >= self.next_cover_check {
            let t0 = Instant::now();
            for i in 0..self.screens.len() {
                // Nothing of ours on this screen: nothing to cover, no reason to look.
                if self.screens[i].blank {
                    continue;
                }
                let mut cover = None;
                let mut open = 0;
                for m in self.screens[i].monitors.clone() {
                    let (c, n) = self.cover.state(m);
                    open += n;
                    if self.settings.pause_when_covered {
                        cover = cover.or(c);
                    }
                }
                // Spanned over several monitors: rests only when all are covered.
                if self.screens[i].monitors.len() > 1 && self.settings.pause_when_covered {
                    let all = self.screens[i].monitors.iter().all(|m| self.cover.covered(*m).is_some());
                    if !all {
                        cover = None;
                    }
                }
                let s = &mut self.screens[i];
                s.open_windows = open;
                let reason = |c: &Option<Cover>| c.as_ref().map(|c| (c.reason, c.class.clone()));
                if reason(&cover) != reason(&s.covered) {
                    match &cover {
                        Some(c) => log(&format!("Monitor {} ruht: {} ({})", i + 1, c.reason, c.class)),
                        None => log(&format!("Monitor {}: Desktop sichtbar", i + 1)),
                    }
                    if cover.is_none() {
                        s.redraw = true;
                    }
                    s.covered = cover;
                    self.update_tray_later();
                }
            }
            self.took.0 = t0.elapsed().as_secs_f64();
            let any_covered = self.screens.iter().any(|s| s.covered.is_some());
            self.next_cover_check = now + Duration::from_millis(if any_covered { 500 } else { 1000 });
        }
        // Scenes play only while they can be seen.
        for i in 0..self.screens.len() {
            let play = self.drawing(&self.screens[i]);
            let s = &mut self.screens[i];
            if play != s.playing {
                s.playing = play;
                if let Some(sc) = s.scene.as_mut() {
                    sc.set_playing(play);
                }
                if play {
                    s.redraw = true;
                }
            }
        }
        // Hidden scenes with their own clock (the windmill) catch up now and then, so showing
        // them again never has to simulate days at once.
        if now >= self.next_background {
            self.next_background = now + Duration::from_secs(10);
            for s in &mut self.screens {
                if !s.playing {
                    if let Some(sc) = s.scene.as_mut() {
                        sc.background();
                    }
                }
            }
            self.collect_windmill_settings();
        }
        if now >= self.next_sound_check {
            self.next_sound_check = now + Duration::from_millis(500);
            let t0 = Instant::now();
            if let Some(w) = &self.sessions {
                self.others_playing = w.others_playing();
            }
            self.took.1 = t0.elapsed().as_secs_f64();
            let gate = self.sound_gate();
            if let Some(s) = &self.sound {
                if (s.volume() - gate).abs() > 1e-3 {
                    s.set_volume(gate);
                }
            }
            for s in &mut self.screens {
                if let Some(sc) = s.scene.as_mut() {
                    sc.set_volume(gate);
                }
            }
            // Loopback capture only while a visible scene listens.
            let wants = self.screens.iter().any(|s| s.playing && s.scene.as_ref().is_some_and(|sc| sc.wants_audio()));
            if wants && self.loopback.is_none() {
                self.loopback = Some(Loopback::start());
            } else if !wants && self.loopback.is_some() {
                self.loopback = None;
            }
        }
        self.advance_rotations(false);
        if self.wallpaper && now >= self.next_tip {
            // The tray may not have existed at start (autostart before Explorer): try again.
            if !self.tray_added {
                self.add_tray();
            }
            self.update_tray();
            self.next_tip = now + Duration::from_secs(30);
        }
    }

    fn update_tray_later(&mut self) {
        self.next_tip = Instant::now();
    }

    /// Pause rules that change slowly: lock screen, display off, remote session, battery,
    /// programs.
    fn check_rules(&mut self) {
        let s = &self.settings;
        if !s.pause_programs.is_empty() {
            self.program_running = running_program(&s.pause_programs);
        } else {
            self.program_running = None;
        }
        let reason = if !self.wallpaper {
            None
        } else if desktop::locked() {
            Some(tr("gesperrt", "locked").to_string())
        } else if !self.display_on {
            Some(tr("Bildschirm aus", "display off").to_string())
        } else if s.pause_remote && unsafe { GetSystemMetrics(SM_REMOTESESSION) } != 0 {
            Some(tr("Fernzugriff", "remote session").to_string())
        } else if self.on_battery && s.battery == 2 {
            Some(tr("Akku", "battery").to_string())
        } else {
            self.program_running.clone()
        };
        if reason != self.resting {
            match &reason {
                Some(r) => log(&format!("Ruhe: {r}")),
                None => log("Ruhe vorbei"),
            }
            if reason.is_none() {
                self.screens.iter_mut().for_each(|s| s.redraw = true);
            }
            self.resting = reason;
            self.update_tray();
        }
    }

    /// Playlist, schedule and folder slide shows.
    fn advance_rotations(&mut self, force: bool) {
        let now = Instant::now();
        let s = &self.settings;
        if rotate::playlist_runs(s) {
            match self.playlist_next {
                None => self.playlist_next = Some(now + Duration::from_secs(s.playlist_minutes as u64 * 60)),
                Some(t) if now >= t => {
                    rotate::playlist_tick(s, &mut self.playlist_pos, &mut self.pick_first, || crate::scenes::windmill::random_seed() as usize);
                    self.playlist_next = Some(now + Duration::from_secs(s.playlist_minutes as u64 * 60));
                }
                _ => {}
            }
        }
        for i in 0..self.screens.len() {
            let sc = &mut self.screens[i];
            if let Some(t) = sc.folder_next {
                if now >= t && !sc.folder.is_empty() {
                    sc.folder_pos = folder_advance(sc.folder_pos, sc.folder.len(), self.settings.shuffle, crate::scenes::windmill::random_seed() as usize);
                    let v = sc.value.clone();
                    self.switch_to(i, &v, true);
                }
            }
        }
        // Schedule and playlist: switch when the wanted value changed (checked cheaply).
        if force || now >= self.next_rotation_check {
            self.next_rotation_check = now + Duration::from_secs(2);
            self.update_wallpapers(true);
        }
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

    /// Exchange ownership at a low rate without changing the animation's frame pacing.
    fn poll_house(&mut self) {
        let Some(link) = &self.house_link else { return };
        let now = Instant::now();
        if now < self.next_house_poll {
            return;
        }
        self.next_house_poll = now + Duration::from_millis(100);
        // Keep the previous packet if the writer happened to update it during the read.
        if let Some(request) = link.request() {
            self.house_request = Some(request);
        }
        let tick = house_link::tick();
        let request = self.house_request.filter(|r| r.fresh(tick));
        let shown = self.screens.iter().find(|s| s.hwnd != 0 && s.house_resident.is_some()).map(|s| s.hwnd as u32);
        let mut report = HouseReport { tick, ..HouseReport::default() };
        for s in self.screens.iter_mut().filter(|s| s.hwnd != 0 && s.swap.is_some()) {
            let id = s.hwnd as u32;
            if let Some(room) = s.scene.as_mut().and_then(|scene| scene.as_cat_house()) {
                let active = room.resident().is_some();
                if s.playing {
                    let r = s.rect;
                    report.rooms.push(HouseRoom {
                        id, left: r.left, top: r.top, right: r.right, bottom: r.bottom,
                        map: room.interaction_map(r.left, r.top),
                    });
                }
                // The room is built at the size of the cat who may live there (see `CatHouse`).
                if let Some(r) = request {
                    s.redraw |= room.set_cat_size(r.size_factor()) && s.playing;
                }
                let desired = request.filter(|r| {
                    r.intent != HouseIntent::Offer && r.room == id && (s.playing || active) && shown.is_none_or(|visible| visible == id)
                });
                if room.exchange_guest(desired, s.playing) {
                    s.redraw |= s.playing;
                    s.house_cleanup |= s.house_resident.is_some() && room.resident().is_none();
                }
            } else if s.house_resident.is_some() {
                // A wallpaper switch also needs to replace the old frame before we release it.
                s.house_cleanup = true;
            }
            if let Some(p) = s.house_resident {
                report.resident = Some(p);
            }
        }
        link.write_report(&report);
    }

    /// Draw every screen that is due.
    fn frame(&mut self) {
        let Some(gpu) = self.gpu.clone() else { return };
        let now = Instant::now();
        if let Some(l) = &self.loopback {
            self.spectrum = l.get();
        }
        let mut pt = POINT::default();
        let mouse_pt = (self.settings.mouse && self.wallpaper && unsafe { GetCursorPos(&mut pt) != 0 }).then_some(pt);
        let over_desktop = mouse_pt.is_some_and(desktop::over_desktop);
        let mouse_down = unsafe { GetAsyncKeyState(VK_LBUTTON) } < 0;
        let mut shot = None;
        let mut lost = false;
        for i in 0..self.screens.len() {
            if !self.drawing(&self.screens[i]) && !self.screens[i].house_cleanup {
                continue;
            }
            if !self.wallpaper {
                self.track_window_size(i);
            }
            self.lock_video(i);
            let pace = self.screens[i].scene.as_ref().map_or(Pace::Idle, |sc| sc.pace());
            let s = &self.screens[i];
            let force = s.redraw || s.fade.is_some() || s.house_cleanup;
            let due = force
                || match pace {
                    Pace::Vsync(_) if s.send_at.is_some() => s.send_at.is_some_and(|t| t <= Instant::now()),
                    Pace::Vsync(_) => {
                        // The loop wakes every n-th vertical blank (n = refresh / cap, see run):
                        // on 200 Hz with 60 wanted that is every 15 ms, a little less than 1/60 s.
                        // Half a tick of slack, or every other tick would be skipped (33 instead of 60).
                        let cap = self.fps_cap(pace).unwrap_or(60).max(1);
                        let refresh = self.refresh.max(1);
                        let tick = (refresh / cap).max(1) as f64 / refresh as f64;
                        now.duration_since(s.last_frame).as_secs_f64() >= 1.0 / cap as f64 - tick / 2.0
                    }
                    // Compared with the time now: scenes may answer "right now" with Instant::now().
                    // The scene's own time, but not faster than a cap allows: frames in between
                    // are skipped (video shows the newest due frame, GIF catches up).
                    Pace::At(t) => t <= Instant::now() && self.timed_min_interval(s).is_none_or(|gap| now.saturating_duration_since(s.last_frame) >= gap),
                    Pace::Idle => false,
                };
            if !due {
                continue;
            }
            let mouse = match (mouse_pt, over_desktop) {
                _ if !self.wallpaper && self.args.screenshot.is_none() && self.settings.mouse && s.value.eq_ignore_ascii_case("modellfenster") => Mouse::in_window(s.hwnd),
                (Some(pt), true) if pt.x >= s.rect.left && pt.x < s.rect.right && pt.y >= s.rect.top && pt.y < s.rect.bottom => {
                    Some(Mouse { x: (pt.x - s.rect.left) as f32, y: (pt.y - s.rect.top) as f32, down: mouse_down })
                }
                _ => None,
            };
            let audio = self.loopback.is_some().then_some(&self.spectrum);
            let sound = self.sound.as_ref().filter(|s| s.volume() > 0.0);
            let s = &mut self.screens[i];
            let own = s.scene.as_ref().is_some_and(|sc| sc.own_window());
            let Some(swap) = s.swap.as_mut() else { continue };
            // The GPU has not shown the last frame yet: wait for it (see run).
            if !own && !swap.ready() {
                self.blocked.push(i);
                if i < 2 {
                    self.counts[2 + i] += 1;
                }
                continue;
            }
            let target = swap.target();
            let scene = s.scene.as_mut().unwrap();
            let mut ctx = Ctx { gpu: &gpu, target, now, scale: self.scale, mouse, audio, sound, force };
            if s.fade.is_some() && !own {
                gpu.begin(&target);
                gpu.clear(&target, [0.0, 0.0, 0.0, 1.0]);
            }
            let drew = match scene.render(&mut ctx) {
                Ok(d) => d,
                Err(e) => {
                    log(&format!("Monitor {}: {e}", i + 1));
                    let v = s.value.clone();
                    s.value.clear();
                    self.switch_to(i, library::WINDMILL, false);
                    self.screens[i].error = Some(e);
                    self.screens[i].value = v;
                    self.update_tray();
                    continue;
                }
            };
            let mut fade_drawn = false;
            let fade_t = s.fade.as_ref().map(|f| f.start.elapsed().as_secs_f32() / f.seconds.max(0.01));
            if let Some(t) = fade_t {
                if t >= 1.0 {
                    s.fade = None;
                } else if let (Some(f), false) = (&s.fade, own) {
                    let a = fade_alpha(t);
                    gpu.begin(&target);
                    gpu.quad(&target, &f.snap.srv, [0.0, 0.0, 1.0, 1.0], [0.0, 0.0, target.w as f32, target.h as f32], a, 0, true);
                    fade_drawn = true;
                }
            }
            if (drew || fade_drawn) && !own {
                if self.args.screenshot.is_some() && self.frames + 1 >= self.args.frames as u64 && i == 0 {
                    shot = gpu.read_bgra(&target).ok().map(|p| (p, target.w as i32, target.h as i32));
                }
                if i < 2 {
                    self.counts[i] += 1;
                }
                match swap.present() {
                    Ok(()) => {
                        s.house_resident = scene.as_cat_house().and_then(|room| room.resident()).map(|mut p| {
                            p.x += s.rect.left;
                            p.y += s.rect.top;
                            p
                        });
                        s.house_cleanup = false;
                    }
                    Err(hr) if hr == DXGI_ERROR_DEVICE_REMOVED || hr == DXGI_ERROR_DEVICE_RESET => lost = true,
                    Err(_) => {}
                }
                if self.stats.is_some() {
                    let sent = Instant::now();
                    if let Some(prev) = s.last_sent {
                        *s.gaps.entry((sent - prev).as_secs_f64().mul_add(1000.0, 0.5) as u32).or_insert(0) += 1;
                    }
                    s.last_sent = Some(sent);
                    // Where between two blanks of this monitor the frame went out.
                    if let Some((blank, period)) = s.clock.as_ref().and_then(|c| c.sample()) {
                        let since = Instant::now().saturating_duration_since(blank).as_secs_f64();
                        let tenth = ((since / period.as_secs_f64()).rem_euclid(1.0) * 10.0) as usize;
                        s.phases[tenth.min(9)] += 1;
                    }
                }
            }
            s.last_frame = now;
            s.redraw = false;
        }
        self.frames += 1;
        if lost || gpu.removed().is_some() {
            self.gpu_lost = true;
        }
        if let (Some((pixels, w, h)), Some(path)) = (shot, self.args.screenshot.clone()) {
            match write_bmp(&path, w, h, &pixels) {
                Ok(()) => log(&format!("Bildschirmfoto gespeichert: {} ({})", path.display(), self.status_line().replace('\n', " · "))),
                Err(e) => log(&format!("Bildschirmfoto fehlgeschlagen: {e}")),
            }
            self.quit = true;
        }
    }

    /// A video on one monitor whose refresh is a multiple of its frame rate (30 fps on 60 Hz)
    /// follows that monitor's vertical blanks, so every frame stays equally long.
    /// The last vertical blank of the monitor screen `i` is on and the time between two
    /// (None for a screen spread over several monitors, or until it is known).
    fn screen_clock(&mut self, i: usize) -> Option<(Instant, Duration)> {
        let s = &mut self.screens[i];
        if s.monitors.len() != 1 {
            return None;
        }
        if s.clock.is_none() && !s.clock_tried {
            s.clock_tried = true;
            let m = desktop::monitors().into_iter().find(|m| m.rect == s.monitors[0])?;
            s.on_primary = m.primary;
            s.clock = VBlankClock::new(&m.device);
        }
        s.clock.as_ref().and_then(|c| c.sample())
    }

    /// For a screen on another monitor than the primary (whose blanks pace the main loop):
    /// when its next frame should go out, on its own monitor's blanks. A fifth of a blank after
    /// one, so it is shown at the next; every k-th blank for the wanted frame rate. On 200 Hz
    /// and 60 Hz together the primary's rhythm (every 3rd blank = 66.7/s) would not fit 60 Hz:
    /// now and then a frame would stay twice as long.
    fn own_send_time(&mut self, i: usize, pace: Pace) -> Option<Instant> {
        if std::env::var_os("WINDMILL_KEIN_TAKTFANG").is_some() {
            return None;
        }
        let (blank, period) = self.screen_clock(i)?;
        if self.screens[i].on_primary {
            return None;
        }
        let p = period.as_secs_f64();
        let refresh = (1.0 / p).round().max(1.0) as u32;
        let cap = self.fps_cap_at(pace, refresh)?.max(1);
        let every = ((refresh as f64 / cap as f64).round() as u32).max(1) as f64;
        let s = &self.screens[i];
        let earliest = (s.last_frame + Duration::from_secs_f64((every - 0.5) * p)).max(Instant::now());
        let since = earliest.saturating_duration_since(blank).as_secs_f64() / p;
        let slot = (since - 0.2).ceil().max(0.0) + 0.2;
        Some(blank + Duration::from_secs_f64(slot * p))
    }

    fn lock_video(&mut self, i: usize) {
        let Some(fps) = self.screens[i].scene.as_ref().and_then(|sc| sc.frame_rate()) else { return };
        let Some((blank, period)) = self.screen_clock(i) else { return };
        let s = &mut self.screens[i];
        let ratio = 1.0 / period.as_secs_f64() / fps;
        if ratio < 0.97 || (ratio - ratio.round()).abs() > 0.03 || std::env::var_os("WINDMILL_KEIN_TAKTFANG").is_some() {
            return;
        }
        if let Some(scene) = s.scene.as_mut() {
            scene.lock_phase(blank, period, i);
        }
    }

    fn track_window_size(&mut self, i: usize) {
        let Some(gpu) = self.gpu.clone() else { return };
        let s = &mut self.screens[i];
        let mut r = RECT::default();
        unsafe { GetClientRect(s.hwnd, &mut r) };
        let (w, h) = (r.width().max(1) as u32, r.height().max(1) as u32);
        if let Some(swap) = s.swap.as_mut() {
            if (w, h) != (swap.w, swap.h) {
                if let Err(e) = swap.resize(&gpu, w, h) {
                    log(&format!("Größe ändern: {e}"));
                }
                if let Some(sc) = s.scene.as_mut() {
                    sc.resize(w, h, self.scale);
                }
                s.fade = None;
                s.redraw = true;
            }
        }
    }

    fn shutdown(&mut self) {
        log("Beende");
        self.stop_cat();
        self.collect_windmill_settings();
        // The settings window may have saved a newer choice whose reload message we never
        // processed: do not overwrite it with our older state.
        if settings::stamp(&self.ini) == self.ini_stamp.get() {
            self.save();
        } else {
            log("Einstellungen auf der Platte sind neuer, nicht überschrieben");
        }
        self.remove_tray();
        if self.hook != 0 {
            unsafe { UnhookWinEvent(self.hook) };
        }
        for h in self.power_notify.drain(..) {
            unsafe { UnregisterPowerSettingNotification(h) };
        }
        unsafe {
            for id in [HOTKEY_PAUSE, HOTKEY_NEXT, HOTKEY_MUTE] {
                UnregisterHotKey(self.ctrl, id);
            }
        }
        self.loopback = None;
        self.sound = None;
        let parents: Vec<HWND> = self.screens.iter().map(|s| s.parent).collect();
        self.pacer = None;
        self.detach_windows();
        if let Some(link) = &self.house_link {
            link.write_report(&HouseReport { tick: house_link::tick(), ..HouseReport::default() });
        }
        for s in &mut self.screens {
            s.scene = None;
        }
        if self.wallpaper {
            // Every original still saved, also of screens no longer handed over and of monitors
            // that changed; what fails stays in the file for the next exit.
            self.restore_all_native();
            for p in parents {
                desktop::restore_wallpaper(p);
            }
        }
        self.gpu = None;
        self.set_hires_timer(false);
        unsafe {
            DestroyIcon(self.icon);
            DestroyWindow(self.ctrl);
        }
    }

    /// Sleep until `when` or until a message arrives. A high-resolution waitable timer is
    /// precise without raising the system-wide timer resolution.
    /// The high-resolution timer, set to go off at `when` (None where there is none).
    fn arm_timer(&mut self, when: Instant) -> Option<HANDLE> {
        if self.timer == 0 {
            // CREATE_WAITABLE_TIMER_HIGH_RESOLUTION (Windows 10 1803+), TIMER_ALL_ACCESS
            self.timer = unsafe { CreateWaitableTimerExW(std::ptr::null(), std::ptr::null(), 0x2, 0x1F_0003) };
            if self.timer == 0 {
                self.timer = -1;
            }
        }
        if self.timer <= 0 {
            return None;
        }
        let left = when.saturating_duration_since(Instant::now());
        let due = -((left.as_nanos() / 100) as i64).max(1); // relative, in 100 ns
        unsafe { SetWaitableTimer(self.timer, &due, 0, std::ptr::null(), std::ptr::null(), 0) };
        Some(self.timer)
    }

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

/// The first of `programs` (exe names, case-insensitive) that is running.
fn running_program(programs: &[String]) -> Option<String> {
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == -1 || snap == 0 {
            return None;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut found = None;
        let mut ok = Process32FirstW(snap, &mut e) != 0;
        while ok {
            let name = from_wide(&e.szExeFile);
            if let Some(p) = programs.iter().find(|p| {
                let p = p.trim();
                name.eq_ignore_ascii_case(p) || name.eq_ignore_ascii_case(&format!("{p}.exe"))
            }) {
                found = Some(p.clone());
                break;
            }
            ok = Process32NextW(snap, &mut e) != 0;
        }
        CloseHandle(snap);
        found
    }
}

fn wait(ms: u32) {
    unsafe { MsgWaitForMultipleObjectsEx(0, std::ptr::null(), ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
}

#[cfg(test)]
mod timed_cap_tests {
    use super::timed_min_interval as gap;

    #[test]
    fn no_cap_changes_nothing() {
        assert_eq!(gap(0, 60, false, Some(60.0)), None);
        assert_eq!(gap(0, 144, false, None), None);
    }

    #[test]
    fn battery_halves_fast_media_only() {
        // 60 fps video on 60 Hz: 30 on battery.
        let g = gap(0, 60, true, Some(60.0)).unwrap().as_secs_f64();
        assert!((g - 0.9 / 30.0).abs() < 1e-9);
        // 30 and 24 fps videos are not slowed down.
        assert_eq!(gap(0, 60, true, Some(30.0)), None);
        assert_eq!(gap(0, 60, true, Some(24.0)), None);
        // Unknown rate (GIF): the cap applies.
        assert!(gap(0, 60, true, None).is_some());
    }

    #[test]
    fn fps_setting_limits_and_combines_with_battery() {
        assert!(gap(30, 60, false, Some(60.0)).is_some());
        assert_eq!(gap(30, 60, false, Some(30.0)), None);
        // 30 setting, battery: 15.
        let g = gap(30, 60, true, Some(24.0)).unwrap().as_secs_f64();
        assert!((g - 0.9 / 15.0).abs() < 1e-9);
        // Setting above the refresh rate is no cap below the media rate.
        assert_eq!(gap(120, 60, false, Some(60.0)), None);
        // Lower bound of 5 on battery.
        assert!((gap(8, 60, true, None).unwrap().as_secs_f64() - 0.9 / 5.0).abs() < 1e-9);
    }
}

/// What Windows showed before still images were handed to it, as kept in
/// original-hintergrund.txt (survives a crash). Pure bookkeeping, no Windows calls: an entry
/// leaves only once putting it back worked, so a failed restore is tried again later.
mod originals {
    /// Line with Windows' own fit setting (DWPOS_*), shared by all monitors.
    const POSITION_KEY: &str = "position|";
    /// Line with the picture of all monitors (no monitor ids known).
    const ALL_KEY: &str = "alle|";
    /// Line "monitor|<IDesktopWallpaper monitor id>|<picture>".
    const MONITOR_KEY: &str = "monitor|";

    /// Which of Windows' wallpapers an entry belongs to.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum Target {
        /// All monitors at once.
        All,
        /// One monitor, by the device path IDesktopWallpaper names it with: stays the same
        /// when monitors are added, removed or rearranged.
        Monitor(String),
        /// Written by older versions: a monitor by its rectangle (left, top, right, bottom).
        Legacy([i32; 4]),
    }

    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct Originals {
        pub position: Option<u32>,
        entries: Vec<(Target, String)>,
    }

    impl Originals {
        pub fn parse(text: &str) -> Self {
            let mut o = Originals::default();
            for line in text.lines() {
                if let Some(p) = line.strip_prefix(POSITION_KEY) {
                    if let Ok(p) = p.trim().parse() {
                        o.position.get_or_insert(p);
                    }
                } else if let Some(p) = line.strip_prefix(ALL_KEY) {
                    o.remember(Target::All, p.to_string());
                } else if let Some(rest) = line.strip_prefix(MONITOR_KEY) {
                    if let Some((id, p)) = rest.split_once('|') {
                        o.remember(Target::Monitor(id.to_string()), p.to_string());
                    }
                } else if let Some((key, p)) = line.split_once('|') {
                    let v: Vec<i32> = key.split(',').filter_map(|x| x.trim().parse().ok()).collect();
                    if let [l, t, r, b] = v[..] {
                        o.remember(Target::Legacy([l, t, r, b]), p.to_string());
                    }
                }
            }
            o
        }

        pub fn serialize(&self) -> String {
            let mut s = String::new();
            if let Some(p) = self.position {
                s.push_str(&format!("{POSITION_KEY}{p}\n"));
            }
            for (t, p) in &self.entries {
                match t {
                    Target::All => s.push_str(&format!("{ALL_KEY}{p}\n")),
                    Target::Monitor(id) => s.push_str(&format!("{MONITOR_KEY}{id}|{p}\n")),
                    Target::Legacy([l, t, r, b]) => s.push_str(&format!("{l},{t},{r},{b}|{p}\n")),
                }
            }
            s
        }

        pub fn is_empty(&self) -> bool {
            self.position.is_none() && self.entries.is_empty()
        }

        pub fn has(&self, t: &Target) -> bool {
            self.entries.iter().any(|(e, _)| e == t)
        }

        /// Keep `picture` as the original of `t`, unless one is kept already (that one is older,
        /// so it is the real original). False when it cannot be written down safely.
        pub fn remember(&mut self, t: Target, picture: String) -> bool {
            if self.has(&t) {
                return true;
            }
            let bad = |s: &str| s.contains('\n') || s.contains('\r');
            if bad(&picture) || matches!(&t, Target::Monitor(id) if id.is_empty() || id.contains('|') || bad(id)) {
                return false;
            }
            self.entries.push((t, picture));
            true
        }

        /// Put back the entries `pick` chooses with `put`; an entry leaves only when `put`
        /// worked. Returns how many failed.
        pub fn restore(&mut self, pick: impl Fn(&Target) -> bool, mut put: impl FnMut(&Target, &str) -> bool) -> usize {
            let mut failed = 0;
            self.entries.retain(|(t, p)| {
                if !pick(t) {
                    return true;
                }
                let ok = put(t, p);
                failed += usize::from(!ok);
                !ok
            });
            failed
        }

        /// Put the fit setting back; it leaves only when `put` worked.
        pub fn restore_position(&mut self, put: impl FnOnce(u32) -> bool) -> bool {
            match self.position {
                Some(p) if put(p) => {
                    self.position = None;
                    true
                }
                Some(_) => false,
                None => true,
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn id(s: &str) -> Target {
            Target::Monitor(s.into())
        }

        #[test]
        fn round_trip() {
            let mut o = Originals { position: Some(10), ..Default::default() };
            assert!(o.remember(id(r"\\?\DISPLAY#GSM5B09#5&1&UID4352#{e6f07b5f}"), r"C:\Bilder\a b.jpg".into()));
            assert!(o.remember(Target::All, String::new()));
            assert!(o.remember(Target::Legacy([0, 0, 1920, 1080]), r"C:\x.png".into()));
            assert_eq!(Originals::parse(&o.serialize()), o);
        }

        #[test]
        fn reads_the_old_format() {
            let o = Originals::parse("position|4\n0,0,1920,1080|C:\\a.jpg\n-1920,0,0,1080|C:\\b.jpg\nalle|C:\\c.jpg\nmüll\n");
            assert_eq!(o.position, Some(4));
            assert!(o.has(&Target::Legacy([0, 0, 1920, 1080])));
            assert!(o.has(&Target::Legacy([-1920, 0, 0, 1080])));
            assert!(o.has(&Target::All));
        }

        #[test]
        fn first_original_wins() {
            let mut o = Originals::default();
            assert!(o.remember(id("A"), "orig.jpg".into()));
            // Our own picture, read back later (e.g. after a crash), must not replace it.
            assert!(o.remember(id("A"), "ours.jpg".into()));
            let mut put = Vec::new();
            o.restore(|_| true, |t, p| {
                put.push((t.clone(), p.to_string()));
                true
            });
            assert_eq!(put, vec![(id("A"), "orig.jpg".to_string())]);
        }

        #[test]
        fn refuses_what_cannot_be_written() {
            let mut o = Originals::default();
            assert!(!o.remember(id("a|b"), "x".into()));
            assert!(!o.remember(id(""), "x".into()));
            assert!(!o.remember(id("A"), "x\ny".into()));
            assert!(o.is_empty());
        }

        #[test]
        fn failed_restores_stay() {
            let mut o = Originals { position: Some(3), ..Default::default() };
            o.remember(id("laptop"), "l.jpg".into());
            o.remember(id("dock"), "d.jpg".into());
            // The docked monitor is gone: Windows refuses it.
            let failed = o.restore(|_| true, |t, _| *t != id("dock"));
            assert_eq!(failed, 1);
            assert!(!o.has(&id("laptop")));
            assert!(o.has(&id("dock")));
            assert!(!o.restore_position(|_| false));
            assert_eq!(o.position, Some(3));
            // Back at the dock: now it works and everything is gone.
            assert_eq!(o.restore(|_| true, |_, _| true), 0);
            assert!(o.restore_position(|p| p == 3));
            assert!(o.is_empty());
            assert_eq!(o.serialize(), "");
        }

        #[test]
        fn restores_only_the_picked() {
            let mut o = Originals::default();
            o.remember(id("A"), "a".into());
            o.remember(id("B"), "b".into());
            let mine = [id("B")];
            let mut seen = Vec::new();
            assert_eq!(o.restore(|t| mine.contains(t), |t, _| {
                seen.push(t.clone());
                true
            }), 0);
            assert_eq!(seen, vec![id("B")]);
            assert!(o.has(&id("A")) && !o.has(&id("B")));
        }
    }
}
