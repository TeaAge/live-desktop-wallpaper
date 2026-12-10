//! The cat's own process (`Windmuehle.exe --katze`): her windows above the desktop, what she
//! learns about windows, monitors and the pointer, the tray menu, sound and saving her
//! memory. The cat herself (behaviour, animation, drawing) is `windmill-cat`.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::config::{self, Config, COMPANION_SLOTS, SIZE_CHOICES};
use super::desk::DeskWatch;
use super::dragon::DragonHost;
use super::slide::SlideHost;
use super::ffi::*;
use super::ki::{self, Ki};
use super::{bubble, chat, hand, icons};
use super::sprite::Sprite;
use crate::i18n::{english, tr};
use crate::house_guest::Handoff;
use crate::house_link::{self, Link as HouseLink};
use crate::house_protocol::{Intent, Mood as HouseMood, Request, Resident, Room};
use crate::settings;
use crate::win32::*;
use windmill_cat::brain::Kind;
use windmill_cat::coat::COATS;
use windmill_cat::guest::{Guest, Home, Schedule, Welcome};
use windmill_cat::math::v2;
use windmill_cat::mood::{Character, Sensitivity, Stage, TREATS_PER_DAY};
use windmill_cat::pointer::{Nudge, Paw};
use windmill_cat::raster::Image;
use windmill_cat::sim::{Cat, Event, Input, Reply, Settings};
use windmill_cat::toys::ToyKind;
use windmill_cat::typing::Typing;
use windmill_cat::world::Icon;

/// The command-line switch that starts the cat.
pub const ARG: &str = "--katze";
const CTRL_CLASS: &str = "WindmillCatCtrl";
const CAT_CLASS: &str = "WindmillCat";
const TOY_CLASS: &str = "WindmillCatToy";
const MUTEX: &str = "Local\\WindmillCat";
const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE: &str = "WindmuehleKatze";
const MEMORY_FILE: &str = "katze-gedaechtnis.txt";
/// How often the places of the desktop icons are asked for.
const ICONS_EVERY: Duration = Duration::from_secs(30);

const WM_TRAY: u32 = WM_APP + 1;
/// From a second start (or the wallpaper's menu): come here.
const WM_CALL: u32 = WM_APP + 2;
/// The wallpaper's tray menu asks for hers (she has no icon of her own inside it).
const WM_MENU: u32 = WM_APP + 4;
/// From the AI worker: a result is waiting.
pub const WM_KI: u32 = WM_APP + 3;
const HOTKEY_HIDE: i32 = 1;

const GUID_CONSOLE_DISPLAY_STATE: GUID = crate::com::guid(0x6fe69556, 0x704a, 0x47a0, [0x8f, 0x24, 0xc2, 0x8d, 0x93, 0x6f, 0xda, 0x47]);

// ---- menu ids --------------------------------------------------------------------------------

const ID_FEATHER: u32 = 10;
const ID_LASER: u32 = 11;
const ID_BALL: u32 = 12;
const ID_STOP_PLAY: u32 = 13;
const ID_MOUSE: u32 = 14;
const ID_BOX: u32 = 15;
const ID_TREAT: u32 = 20;
const ID_CALL: u32 = 21;
const ID_HIDE: u32 = 22;
const ID_PUSH: u32 = 23;
const ID_SIZE: u32 = 100;
const ID_COAT: u32 = 120;
const ID_SENS: u32 = 140;
const ID_CHARACTER: u32 = 150;
const ID_SOUND_PLAY: u32 = 160;
const ID_SOUND_ALWAYS: u32 = 161;
const ID_QUALITY: u32 = 170;
const ID_PRIMARY: u32 = 180;
const ID_CAPTURE: u32 = 181;
const ID_HOTKEY: u32 = 182;
const ID_AUTOSTART: u32 = 183;
const ID_OPEN_INI: u32 = 184;
const ID_NEW_CAT: u32 = 185;
const ID_CAT_HOUSE: u32 = 186;
const ID_DRAGON: u32 = 187;
const ID_SLIDE: u32 = 188;
const ID_SLIDE_FULLSCREEN: u32 = 189;
const ID_DRAGON_FREQ: u32 = 190;
const ID_SLIDE_FREQ: u32 = 200;
const ID_DESIGN: u32 = 195;
const ID_GUESTS: u32 = 205;
const ID_GUEST_FREQ: u32 = 206;
const ID_GUEST_NOW: u32 = 209;
pub const ID_KI: u32 = 300;
const ID_COMPANION_ADD: u32 = 490;
const ID_COMPANION_FIRST: u32 = 500;
const ID_QUIT: u32 = 999;

const SENSITIVITIES: [&str; 4] = ["aus", "gelassen", "normal", "diva"];
static HOUSE_TICKETS: AtomicU32 = AtomicU32::new(1);

// ---- log --------------------------------------------------------------------------------------

thread_local! {
    static LOG: RefCell<Option<(PathBuf, Instant)>> = const { RefCell::new(None) };
}

pub fn log(msg: &str) {
    use std::io::Write;
    LOG.with(|l| {
        if let Some((path, start)) = l.borrow().as_ref() {
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
                let _ = writeln!(f, "[{:>9.2}] {}", start.elapsed().as_secs_f64(), msg);
            }
        }
    });
}

fn init_log() {
    let dir = settings::dir();
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("katze.log");
    let _ = std::fs::write(&path, "");
    LOG.with(|l| *l.borrow_mut() = Some((path, Instant::now())));
}

// ---- events from the window procedures --------------------------------------------------------

enum Ev {
    Tray(u32),
    CatDown(u8),
    CatUp(u8),
    CatMenu,
    ToyDown(u32),
    ToyUp(u32),
    Hotkey,
    Desk { foreground: bool },
    Display,
    Call,
    Quit,
    Taskbar,
    EndSession,
    DisplayPower(bool),
    Ki,
}

thread_local! {
    static EVENTS: RefCell<Vec<Ev>> = const { RefCell::new(Vec::new()) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
    static CAT_DOWN: Cell<bool> = const { Cell::new(false) };
    static TOY_DOWN: Cell<u32> = const { Cell::new(0) };
}

fn push(e: Ev) {
    EVENTS.with(|q| q.borrow_mut().push(e));
}

fn take_events() -> Vec<Ev> {
    EVENTS.with(|q| std::mem::take(&mut *q.borrow_mut()))
}

unsafe extern "system" fn ctrl_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TRAY => {
            push(Ev::Tray(lp as u32 & 0xFFFF));
            0
        }
        WM_CALL => {
            push(Ev::Call);
            0
        }
        WM_MENU => {
            push(Ev::CatMenu);
            0
        }
        WM_KI => {
            push(Ev::Ki);
            0
        }
        WM_HOTKEY => {
            if wp as i32 == HOTKEY_HIDE {
                push(Ev::Hotkey);
            }
            0
        }
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DPICHANGED => {
            push(Ev::Display);
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_POWERBROADCAST => {
            if wp == PBT_POWERSETTINGCHANGE && lp != 0 {
                let s = &*(lp as *const POWERBROADCAST_SETTING);
                if s.PowerSetting == GUID_CONSOLE_DISPLAY_STATE {
                    push(Ev::DisplayPower(s.Data[0] != 0));
                }
            }
            1
        }
        WM_QUERYENDSESSION => {
            push(Ev::EndSession);
            1
        }
        WM_ENDSESSION => {
            if wp != 0 {
                push(Ev::EndSession);
                push(Ev::Quit);
            }
            0
        }
        WM_CLOSE => {
            push(Ev::Quit);
            0
        }
        m if m != 0 && m == TASKBAR_CREATED.with(|t| t.get()) => {
            push(Ev::Taskbar);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe extern "system" fn cat_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => MA_NOACTIVATE,
        WM_LBUTTONDOWN => {
            SetCapture(hwnd);
            CAT_DOWN.with(|d| d.set(true));
            push(Ev::CatDown(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as u8));
            0
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            if CAT_DOWN.with(|d| d.replace(false)) {
                push(Ev::CatUp(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as u8));
                if msg == WM_LBUTTONUP {
                    ReleaseCapture();
                }
            }
            0
        }
        WM_RBUTTONUP => {
            push(Ev::CatMenu);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe extern "system" fn toy_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => MA_NOACTIVATE,
        WM_LBUTTONDOWN => {
            let id = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as u32;
            SetCapture(hwnd);
            TOY_DOWN.with(|d| d.set(id));
            push(Ev::ToyDown(id));
            0
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            let id = TOY_DOWN.with(|d| d.replace(0));
            if id != 0 {
                push(Ev::ToyUp(id));
                if msg == WM_LBUTTONUP {
                    ReleaseCapture();
                }
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe extern "system" fn win_event(_: HWINEVENTHOOK, event: u32, hwnd: HWND, obj: i32, child: i32, _: u32, _: u32) {
    if hwnd == 0 {
        return;
    }
    match event {
        EVENT_SYSTEM_FOREGROUND => push(Ev::Desk { foreground: true }),
        EVENT_OBJECT_LOCATIONCHANGE | EVENT_OBJECT_SHOW | EVENT_OBJECT_HIDE | EVENT_OBJECT_DESTROY => {
            // Only whole top-level windows, not carets, scrollbars or controls.
            if obj == OBJID_WINDOW && child == 0 && GetAncestor(hwnd, GA_ROOT) == hwnd {
                push(Ev::Desk { foreground: false });
            }
        }
        _ => push(Ev::Desk { foreground: false }),
    }
}

// ---- starting, stopping, autostart -------------------------------------------------------------

/// A game with the screen to itself, or a presentation: not the moment to restart anything.
pub fn game_in_front() -> bool {
    let mut state = 0;
    unsafe { SHQueryUserNotificationState(&mut state) == 0 && matches!(state, QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE) }
}

/// Whether she is wanted on the desktop (`katze.ini`, on unless switched off).
pub fn wanted() -> bool {
    Config::load(&Config::path(&settings::dir())).enabled
}

/// Remember that she is wanted, or not. Switching her off also removes her own autostart
/// entry, which would bring her back at the next sign-in.
pub fn set_wanted(on: bool) {
    let path = Config::path(&settings::dir());
    let mut c = Config::load(&path);
    if c.enabled != on {
        c.enabled = on;
        let _ = c.save(&path);
    }
    if !on {
        set_autostart(false);
    }
}

/// Call her over.
pub fn call() {
    let h = running();
    if h != 0 {
        unsafe { PostMessageW(h, WM_CALL, 0, 0) };
    }
}

/// Open her menu (at the mouse pointer).
pub fn open_menu() {
    let h = running();
    if h != 0 {
        unsafe { PostMessageW(h, WM_MENU, 0, 0) };
    }
}

/// Whether the running cat is a thread of this process.
pub fn is_embedded_here() -> bool {
    let h = running();
    let mut pid = 0;
    if h != 0 {
        unsafe { GetWindowThreadProcessId(h, &mut pid) };
    }
    h != 0 && pid == unsafe { GetCurrentProcessId() }
}

/// Something she wants said while she has no tray icon: the wallpaper shows it.
static NOTE: Mutex<Option<(String, String)>> = Mutex::new(None);

pub fn take_note() -> Option<(String, String)> {
    NOTE.lock().ok().and_then(|mut n| n.take())
}

/// The running cat's control window, or 0.
pub fn running() -> HWND {
    unsafe { FindWindowW(wide(CTRL_CLASS).as_ptr(), std::ptr::null()) }
}

/// Start the cat (or call her, if she is there already). A running wallpaper takes her in;
/// without one she runs on her own, started from `exe`.
pub fn start(exe: &Path) -> Result<(), String> {
    set_wanted(true);
    if crate::install::cat_to_wallpaper() {
        return Ok(());
    }
    std::process::Command::new(exe).arg(ARG).spawn().map(|_| ()).map_err(|e| format!("{}: {e}", exe.display()))
}

/// Ask the running cat to say goodbye (she saves her memory first). True if none is left.
pub fn stop() -> bool {
    let h = running();
    if h == 0 {
        return true;
    }
    unsafe { PostMessageW(h, WM_CLOSE, 0, 0) };
    let until = Instant::now() + Duration::from_secs(4);
    while running() != 0 && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(50));
    }
    running() == 0
}

/// Ask the running cat to go, without waiting for her.
pub fn dismiss() {
    let h = running();
    if h != 0 {
        unsafe { PostMessageW(h, WM_CLOSE, 0, 0) };
    }
}

/// Remove what the cat set up outside the settings folder (her autostart entry).
pub fn uninstall() {
    stop();
    set_autostart(false);
}

fn run_value() -> Option<String> {
    unsafe {
        let mut key: HKEY = 0;
        if RegOpenKeyExW(HKEY_CURRENT_USER, wide(RUN_KEY).as_ptr(), 0, KEY_READ, &mut key) != 0 {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = (buf.len() * 2) as u32;
        let mut kind = 0;
        let ok = RegQueryValueExW(key, wide(RUN_VALUE).as_ptr(), std::ptr::null_mut(), &mut kind, buf.as_mut_ptr() as *mut u8, &mut len) == 0;
        RegCloseKey(key);
        ok.then(|| from_wide(&buf[..(len as usize / 2).min(buf.len())]))
    }
}

/// Does Windows start the cat at sign-in (from this exe)?
pub fn autostart() -> bool {
    let Some(v) = run_value() else { return false };
    let Ok(me) = std::env::current_exe() else { return false };
    v.to_lowercase().contains(&me.display().to_string().to_lowercase())
}

pub fn set_autostart(on: bool) -> bool {
    unsafe {
        let mut key: HKEY = 0;
        if RegOpenKeyExW(HKEY_CURRENT_USER, wide(RUN_KEY).as_ptr(), 0, KEY_WRITE, &mut key) != 0 {
            return false;
        }
        let ok = if on {
            let Ok(exe) = std::env::current_exe() else {
                RegCloseKey(key);
                return false;
            };
            let value = wide(&format!("\"{}\" {ARG}", exe.display()));
            RegSetValueExW(key, wide(RUN_VALUE).as_ptr(), 0, REG_SZ, value.as_ptr() as *const u8, (value.len() * 2) as u32) == 0
        } else {
            let r = RegDeleteValueW(key, wide(RUN_VALUE).as_ptr());
            r == 0 || r == 2
        };
        RegCloseKey(key);
        ok
    }
}

// ---- time ------------------------------------------------------------------------------------

fn unix_now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

fn new_house_ticket() -> u32 {
    let counter = HOUSE_TICKETS.fetch_add(1, Ordering::Relaxed);
    let pid = unsafe { GetCurrentProcessId() };
    let ticket = pid.rotate_left(11) ^ unsafe { GetTickCount() } ^ counter.rotate_left(19);
    ticket.max(1)
}

/// Days since 1970-01-01 of a civil date (proleptic Gregorian).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// Local hour of the day and local day number.
pub(super) fn local_time() -> (f32, i64) {
    let mut st = SYSTEMTIME::default();
    unsafe { GetLocalTime(&mut st) };
    let hour = st.wHour as f32 + st.wMinute as f32 / 60.0 + st.wSecond as f32 / 3600.0;
    (hour, days_from_civil(st.wYear as i64, st.wMonth as i64, st.wDay as i64))
}

// ---- menu ------------------------------------------------------------------------------------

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
    fn grayed(&self, id: u32, text: &str) {
        unsafe { AppendMenuW(self.0, MF_STRING | MF_GRAYED, id as usize, wide(text).as_ptr()) };
    }
    fn label(&self, text: &str) {
        self.grayed(0, text);
    }
    fn separator(&self) {
        unsafe { AppendMenuW(self.0, MF_SEPARATOR, 0, std::ptr::null()) };
    }
    fn submenu(&self, text: &str, sub: Menu) {
        unsafe { AppendMenuW(self.0, MF_POPUP, sub.0 as usize, wide(text).as_ptr()) };
    }
}

/// What she is doing, for the menu and the tooltip ("Minka schläft").
fn doing(kind: Kind, asleep: bool, hidden: bool) -> &'static str {
    if hidden {
        return tr("schläft im Körbchen", "is asleep in her basket");
    }
    if asleep {
        return if kind == Kind::Sleep { tr("schläft tief", "is fast asleep") } else { tr("schläft", "is asleep") };
    }
    match kind {
        Kind::Rest => tr("ruht sich aus", "is resting"),
        Kind::Nap => tr("macht es sich gemütlich", "is getting comfy"),
        Kind::Groom => tr("putzt sich", "is grooming"),
        Kind::Stretch => tr("streckt sich", "is stretching"),
        Kind::Explore => tr("erkundet den Bildschirm", "is exploring"),
        Kind::Watch => tr("schaut sich um", "is looking around"),
        Kind::WatchWork => tr("schaut dir zu", "is watching you work"),
        Kind::Invite => tr("möchte spielen", "wants to play"),
        Kind::Zoomies => tr("rast herum", "has the zoomies"),
        Kind::Hunt => tr("jagt etwas Unsichtbares", "is hunting something invisible"),
        Kind::Sulk => tr("schmollt", "is sulking"),
        Kind::Greet => tr("kommt zu dir", "is coming to say hello"),
        Kind::Avoid => tr("macht dir Platz", "is getting out of your way"),
        Kind::Poke => tr("stupst ein Fenster an", "is poking a window"),
        Kind::Chatter => tr("keckert", "is chattering"),
        Kind::Startle => tr("hat sich erschreckt", "got a fright"),
        Kind::Recover => tr("sammelt sich", "is collecting herself"),
        Kind::Petted => tr("wird gestreichelt", "is being petted"),
        Kind::Held => tr("wird getragen", "is being carried"),
        Kind::Eat => tr("frisst ein Leckerli", "is eating a treat"),
        Kind::Play => tr("spielt", "is playing"),
        Kind::Travel => tr("ist unterwegs", "is on her way"),
        Kind::Rake => tr("kratzt mit den Vorderpfoten", "is scratching"),
        Kind::EarScratch => tr("kratzt sich am Ohr", "is scratching an ear"),
        Kind::Shake => tr("schüttelt sich", "is shaking herself"),
        Kind::Sneeze => tr("niest", "is sneezing"),
        Kind::NoseLick => tr("leckt sich die Nase", "is licking her nose"),
        Kind::TailChase => tr("jagt ihren Schwanz", "is chasing her tail"),
        Kind::BunnyKick => tr("strampelt mit den Hinterpfoten", "is bunny-kicking"),
        Kind::RollInvite => tr("rollt sich zum Spielen auf den Rücken", "is rolling over to play"),
        Kind::Bunt => tr("reibt ihren Kopf", "is rubbing her head"),
        Kind::Fit => tr("kuschelt sich in eine enge Ecke", "is settling in a tight spot"),
        Kind::Bask => tr("sonnt sich", "is basking"),
        Kind::Peek => tr("späht um die Ecke", "is peeking"),
        Kind::Yawn => tr("gähnt", "is yawning"),
        Kind::SlowBlink => tr("blinzelt dir langsam zu", "is slow-blinking at you"),
        Kind::Mote => tr("jagt ein Staubkorn", "is batting at a dust mote"),
        Kind::TailFlick => tr("zuckt genervt mit dem Schwanz", "is flicking her tail"),
        Kind::Knead => tr("macht Milchtritte", "is making biscuits"),
        Kind::Wiggle => tr("wackelt mit dem Hinterteil", "is wiggling her haunches"),
        Kind::Doze => tr("döst im Sitzen ein", "is nodding off"),
        Kind::Tap => tr("klopft ungeduldig mit der Pfote", "is tapping her paw impatiently"),
        Kind::Scoot => tr("rutscht auf dem Hinterteil", "is scooting along"),
        Kind::InBox => tr("sitzt im Karton", "is sitting in the box"),
        Kind::Notice => tr("bemerkt ein anderes Tier", "has noticed another animal"),
        Kind::Approach => tr("geht zu einem anderen Tier", "is walking over to another animal"),
        Kind::Nose => tr("begrüßt ein anderes Tier mit der Nase", "is greeting another animal nose to nose"),
        Kind::Ignore => tr("schaut absichtlich weg", "is looking the other way on purpose"),
        Kind::Hiss => tr("faucht", "is hissing"),
        Kind::Envy => tr("sieht neidisch beim Spielen zu", "is watching the play, a little envious"),
        Kind::Hedgehog => tr("beschnuppert einen Igel", "is sniffing at a hedgehog"),
        Kind::Birdwatch => tr("pirscht sich an einen Vogel heran", "is stalking a bird"),
        Kind::Butterfly => tr("beobachtet einen Schmetterling", "is watching a butterfly"),
        Kind::Snail => tr("beschnuppert eine Schnecke", "is sniffing at a snail"),
        Kind::Firefly => tr("beobachtet ein Glühwürmchen", "is watching a firefly"),
        Kind::Ladybird => tr("beobachtet einen Marienkäfer", "is watching a ladybird"),
        Kind::House => tr("ist beim Katzenhaus", "is at the cat house"),
        Kind::Scratch => tr("kratzt am Kratzbaum", "is scratching the post"),
        Kind::Perch => tr("sitzt hoch oben", "is sitting up high"),
        Kind::Happy => tr("freut sich", "is happy"),
        Kind::Sleep => tr("legt sich schlafen", "is settling down to sleep"),
        Kind::PeekOver => tr("lugt über die Fensterkante", "is peeking over the edge of a window"),
        Kind::HangEdge => tr("hängt an einer Fensterkante", "is hanging from the edge of a window"),
        Kind::SlideDown => tr("rutscht an einem Fenster hinunter", "is sliding down the side of a window"),
        Kind::ScratchFrame => tr("kratzt an einem Fensterrahmen", "is scratching a window frame"),
        Kind::TapClose => tr("beäugt den Schließen-Knopf", "is eyeing the close button"),
        Kind::Ride => tr("fährt auf einem Fenster mit", "is riding on a window"),
        Kind::HopOff => tr("ist genervt abgesprungen", "has hopped off, annoyed"),
        Kind::Wonder => tr("wundert sich über ein Fenster", "is wondering about a window"),
        Kind::SniffIcon => tr("beschnuppert ein Symbol", "is sniffing an icon"),
        Kind::PawIcon => tr("tippt ein Symbol mit der Pfote an", "is pawing at an icon"),
        Kind::SitIcon => tr("sitzt bei einem Symbol", "is sitting by an icon"),
        Kind::StalkIcon => tr("belauert ein Symbol", "is stalking an icon"),
        Kind::BatBin => tr("legt sich mit dem Papierkorb an", "is picking a fight with the recycle bin"),
        Kind::StalkPointer => tr("schleicht sich an den Mauszeiger an", "is stalking the pointer"),
        Kind::ChasePointer => tr("jagt den Mauszeiger", "is chasing the pointer"),
        Kind::RubPointer => tr("reibt sich am Mauszeiger", "is rubbing against the pointer"),
        Kind::AwaitPointer => tr("wartet auf deine Aufmerksamkeit", "is waiting for your attention"),
        Kind::Swat => tr("haut nach dem Mauszeiger", "is swatting at the pointer"),
        Kind::HeadTilt => tr("legt den Kopf schief", "is tilting her head"),
        Kind::Blep => tr("hat die Zunge vergessen", "forgot her tongue out"),
        Kind::SilentMeow => tr("miaut stumm", "is meowing silently"),
        Kind::Flehmen => tr("zieht eine Geruchsgrimasse", "is pulling a smelling face"),
        Kind::PawShake => tr("schüttelt eine Pfote", "is shaking a paw"),
        Kind::TailWrap => tr("sitzt mit Schwanz um die Pfoten", "is sitting with her tail round her paws"),
    }
}

/// The menu entry for a personality, German and English.
pub fn character_label(c: Character) -> (&'static str, &'static str) {
    match c {
        Character::Lazy => ("Faul (schläft viel)", "Lazy (sleeps a lot)"),
        Character::Calm => ("Ruhig", "Calm"),
        Character::Curious => ("Neugierig", "Curious"),
        Character::Playful => ("Verspielt", "Playful"),
        Character::Lively => ("Wild (viel unterwegs)", "Lively (on the move a lot)"),
        Character::Random => ("Zufällig (je Katze)", "Random (per cat)"),
    }
}

fn cat_settings(c: &Config) -> Settings {
    Settings {
        size: c.size,
        coat: c.coat % COATS.len(),
        seed: c.seed,
        character: Character::parse(&c.character),
        sensitivity: Sensitivity::parse(&c.sensitivity),
        sounds: c.sounds,
        play_sounds: c.play_sounds,
        quality: c.quality,
        pixel: c.pixel,
    }
}

fn new_seed() -> u64 {
    let t = SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
    let mut x = t ^ (unsafe { GetCurrentProcessId() } as u64).rotate_left(32) ^ 0x9E37_79B9_7F4A_7C15;
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51_afd7_ed55_8ccd);
    x ^= x >> 33;
    x.max(1)
}

// ---- the tray icon: a cat's head in her colour ------------------------------------------------

/// `looking`: a small blue dot while the AI looks at the screen next to her.
fn make_icon(size: i32, coat: usize, looking: bool) -> HICON {
    let s = size.max(16) as usize;
    let c = COATS[coat % COATS.len()].base;
    let rgb = [(c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8];
    let mut bgra = super::icon_bgra(s, rgb);
    if looking {
        let (cx, cy, r) = (s as f32 * 0.78, s as f32 * 0.78, s as f32 * 0.2);
        for y in 0..s {
            for x in 0..s {
                let d = (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy);
                let a = (r + 0.5 - d).clamp(0.0, 1.0);
                if a <= 0.0 {
                    continue;
                }
                let white = (d - (r - 1.5)).clamp(0.0, 1.0);
                let col = [244.0 + (255.0 - 244.0) * white, 133.0 + (255.0 - 133.0) * white, 66.0 + (255.0 - 66.0) * white];
                let o = (y * s + x) * 4;
                let da = bgra[o + 3] as f32 / 255.0;
                let oa = a + da * (1.0 - a);
                for i in 0..3 {
                    bgra[o + i] = ((col[i] * a + bgra[o + i] as f32 * da * (1.0 - a)) / oa.max(1e-3)) as u8;
                }
                bgra[o + 3] = (oa * 255.0) as u8;
            }
        }
    }
    let mask = vec![0u8; s.div_ceil(16) * 2 * s];
    unsafe {
        let color = CreateBitmap(s as i32, s as i32, 1, 32, bgra.as_ptr() as *const std::ffi::c_void);
        let mask = CreateBitmap(s as i32, s as i32, 1, 1, mask.as_ptr() as *const std::ffi::c_void);
        let info = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
        let icon = CreateIconIndirect(&info);
        DeleteObject(color);
        DeleteObject(mask);
        icon
    }
}

// ---- the app ---------------------------------------------------------------------------------

struct Audio {
    out: crate::sound::SoundOut,
    stream: Arc<crate::sound::Stream>,
    sessions: Option<crate::sound::SessionWatch>,
    others: bool,
    checked: Instant,
}

/// Someone who drops by for a while (a neighbour cat, a stranger, a hedgehog, a robin): their
/// own simulation and window. Shy: clicks go through them.
struct Visitor {
    guest: Guest,
    sprite: Sprite,
}

struct Companion {
    slot: u8,
    cfg: Config,
    cat: Cat,
    sprite: Sprite,
    toy_sprites: Vec<(u32, Sprite)>,
    memory_path: PathBuf,
    pressing: bool,
}

impl Companion {
    fn open(slot: u8, dir: &Path, class: &[u16], desk: &windmill_cat::world::Desk, template: &Config, now: f64) -> Result<Self, String> {
        let path = dir.join(format!("katze-{slot}.ini"));
        let mut cfg = Config::load(&path);
        if cfg.seed == 0 {
            cfg.seed = new_seed();
            cfg.name = config::default_name(cfg.seed, english());
            cfg.coat = (template.coat + usize::from(slot)) % COATS.len();
            cfg.sounds = template.sounds;
            cfg.save(&path).map_err(|e| e.to_string())?;
        }
        // The personality chosen in the menu is for all of them.
        cfg.character = template.character.clone();
        let memory_path = dir.join(format!("katze-{slot}-gedaechtnis.txt"));
        let memory = std::fs::read_to_string(&memory_path).ok();
        let cat = Cat::new(cat_settings(&cfg), &Self::scale_desk(desk, template.size, cfg.size), memory.as_deref(), now);
        let sprite = Sprite::new(class, slot as isize)?;
        sprite.exclude_from_capture(template.hide_from_capture);
        Ok(Self { slot, cfg, cat, sprite, toy_sprites: Vec::new(), memory_path, pressing: false })
    }

    fn scale_desk(desk: &windmill_cat::world::Desk, main_size: f32, size: f32) -> windmill_cat::world::Desk {
        let mut desk = desk.clone();
        for m in &mut desk.monitors {
            m.scale *= size / main_size.max(0.5);
        }
        desk
    }

    fn save(&self) {
        if let Err(e) = config::write_atomic(&self.memory_path, self.cat.memory().as_bytes()) {
            log(&format!("Companion {} memory: {e}", self.slot));
        }
    }

    fn frame(&mut self, dt: f32, input: &Input, toy_class: &[u16], exclude: bool, toy_img: &mut Image) {
        self.cat.update(dt, input);
        let opacity = self.cat.opacity();
        match self.cat.render() {
            Some((img, at)) => self.sprite.show(img, at, opacity),
            None => self.sprite.hide(),
        }
        self.sprite.set_clickable(self.pressing || self.sprite.shown() && self.cat.clickable(input) && self.cat.hit(input.cursor));
        self.toy_sprites.retain(|(id, _)| self.cat.toys.iter().any(|t| t.id == *id));
        let scale = self.cat.placement().scale;
        for toy in &self.cat.toys {
            let window = if let Some(i) = self.toy_sprites.iter().position(|(id, _)| *id == toy.id) {
                &mut self.toy_sprites[i].1
            } else {
                let Ok(sprite) = Sprite::new(toy_class, 0) else { continue };
                sprite.exclude_from_capture(exclude);
                self.toy_sprites.push((toy.id, sprite));
                &mut self.toy_sprites.last_mut().unwrap().1
            };
            if self.sprite.shown() {
                let at = toy.render(toy_img, scale);
                window.show(toy_img, at, opacity);
            } else {
                window.hide();
            }
        }
    }
}

#[derive(Clone, Copy)]
enum HouseAction {
    Call,
    Play(ToyKind),
    Toggle,
}

struct App {
    ctrl: HWND,
    cfg: Config,
    cfg_path: PathBuf,
    cfg_stamp: Option<SystemTime>,
    mem_path: PathBuf,
    cat: Cat,
    watch: DeskWatch,
    sprite: Sprite,
    toys: Vec<(u32, Sprite)>,
    toy_img: Image,
    toy_class: Vec<u16>,
    icon: HICON,
    tray: bool,
    tip: String,
    hooks: Vec<HWINEVENTHOOK>,
    power: HANDLE,
    hotkey: bool,
    audio: Option<Audio>,
    mono: Vec<f32>,
    stereo: Vec<f32>,
    input: Input,
    /// Tells typing from mouse use (never which key).
    typing: Typing,
    last_cursor: POINT,
    last_button: bool,
    pressing_cat: bool,
    last_frame: Instant,
    last_sense: Instant,
    desk_dirty: bool,
    last_slow: Instant,
    last_save: Instant,
    last_tip: Instant,
    fullscreen: bool,
    screen: windmill_cat::slide::Screen,
    away: bool,
    display_off: bool,
    timer: HANDLE,
    quit: bool,
    ki: Ki,
    /// The thought bubble: its window, picture, anchor point and since when / how long.
    bubble: Sprite,
    bubble_img: Image,
    bubble_anchor: (i32, i32),
    bubble_text: String,
    theme_stamp: Option<SystemTime>,
    bubble_time: Option<(Instant, f32)>,
    looking: bool,
    visitor: Option<Visitor>,
    companion_class: Vec<u16>,
    companions: Vec<Companion>,
    social: windmill_cat::encounter::SocialGroup,
    social_path: PathBuf,
    dragon: Option<DragonHost>,
    slide: Option<SlideHost>,
    schedule: Schedule,
    /// The menu asked for a guest right now.
    invite_now: bool,
    house_link: Option<HouseLink>,
    /// For the light only, also when she does not live there: the link, and the room's last sign.
    house_watch: Option<HouseLink>,
    house_seen: Option<u32>,
    handoff: Option<Handoff>,
    house_try_at: u32,
    last_house_clicks: u32,
    pending_house_actions: Vec<HouseAction>,
    /// A thread of the wallpaper: no tray icon, the wallpaper's menu opens hers.
    embedded: bool,
    /// Her paw on the mouse pointer. One for all cats, so that even several push it rarely.
    paw: Paw,
    /// The paw's clock.
    born: Instant,
    last_icons: Instant,
    /// An answer about the desktop icons that is still on its way.
    icons_coming: Option<Receiver<Vec<Icon>>>,
}

pub fn run() {
    crate::i18n::set_language(crate::settings::Settings::load(&settings::path()).language);
    let args: Vec<String> = std::env::args().skip(2).collect();
    if args.iter().any(|a| a == "--beenden" || a == "--quit") {
        set_wanted(false);
        stop();
        return;
    }
    set_wanted(true);
    if crate::install::cat_to_wallpaper() {
        return;
    }
    unsafe {
        let mutex = CreateMutexW(std::ptr::null(), 0, wide(MUTEX).as_ptr());
        if mutex != 0 && GetLastError() == ERROR_ALREADY_EXISTS {
            // She is here already: she comes when called.
            let h = running();
            if h != 0 {
                PostMessageW(h, WM_CALL, 0, 0);
            }
            return;
        }
        // The mutex lives as long as the process.
        CoInitializeEx(std::ptr::null_mut(), 0);
    }
    if !per_monitor_dpi() {
        unsafe { SetProcessDPIAware() };
    }
    live(false);
}

/// Her life as a thread of the wallpaper: the same windows and menu, no tray icon of her
/// own. Returns when she is closed; false if she could not start.
pub fn run_embedded() -> bool {
    unsafe {
        let mutex = CreateMutexW(std::ptr::null(), 0, wide(MUTEX).as_ptr());
        if mutex != 0 && GetLastError() == ERROR_ALREADY_EXISTS {
            // Another cat process is still on its way out: try again later.
            CloseHandle(mutex);
            return true;
        }
        CoInitializeEx(std::ptr::null_mut(), 0);
        // Per thread, so the wallpaper's own windows keep their setting.
        per_monitor_dpi();
        let started = live(true);
        if mutex != 0 {
            CloseHandle(mutex);
        }
        started
    }
}

fn live(embedded: bool) -> bool {
    init_log();
    log(&format!("Katze startet (Version {})", crate::install::VERSION));
    match App::new(embedded) {
        Ok(mut app) => {
            app.run();
            true
        }
        Err(e) => {
            log(&format!("Start fehlgeschlagen: {e}"));
            crate::app::message_box(&format!("{}\n{e}", tr("Die Katze konnte nicht starten:", "The cat could not start:")), true);
            false
        }
    }
}

fn register_class(name: &str, proc_: WNDPROC, cursor: usize) -> Result<Vec<u16>, String> {
    let class = wide(name);
    unsafe {
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(proc_),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: GetModuleHandleW(std::ptr::null()),
            hIcon: 0,
            hCursor: if cursor != 0 { LoadCursorW(0, cursor as *const u16) } else { 0 },
            hbrBackground: 0,
            lpszMenuName: std::ptr::null(),
            lpszClassName: class.as_ptr(),
            hIconSm: 0,
        };
        // 1410: the class is there from an earlier life in this process.
        if RegisterClassExW(&wc) == 0 && GetLastError() != 1410 {
            return Err(format!("RegisterClassExW {name}: {}", GetLastError()));
        }
    }
    Ok(class)
}

impl App {
    fn new(embedded: bool) -> Result<App, String> {
        let dir = settings::dir();
        let cfg_path = Config::path(&dir);
        let mut cfg = Config::load(&cfg_path);
        let mut changed = false;
        if cfg.seed == 0 {
            cfg.seed = new_seed();
            changed = true;
        }
        if cfg.name.is_empty() {
            cfg.name = config::default_name(cfg.seed, english());
            changed = true;
        }
        if changed {
            let _ = cfg.save(&cfg_path);
        }
        let cfg_stamp = std::fs::metadata(&cfg_path).and_then(|m| m.modified()).ok();
        let mem_path = dir.join(MEMORY_FILE);

        let ctrl_class = register_class(CTRL_CLASS, ctrl_proc, 0)?;
        let cat_class = register_class(CAT_CLASS, cat_proc, IDC_HAND)?;
        let toy_class = register_class(TOY_CLASS, toy_proc, IDC_HAND)?;
        let ctrl = unsafe {
            CreateWindowExW(0, ctrl_class.as_ptr(), wide("Windmühle Katze").as_ptr(), WS_OVERLAPPED, 0, 0, 0, 0, 0, 0, GetModuleHandleW(std::ptr::null()), std::ptr::null_mut())
        };
        if ctrl == 0 {
            return Err(format!("CreateWindowExW: {}", unsafe { GetLastError() }));
        }
        TASKBAR_CREATED.with(|t| t.set(unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) }));

        let now = unix_now();
        let mut watch = DeskWatch::new(cfg.size, cfg.primary_only);
        let desk = watch.sense(now);
        log(&format!("{} Monitor(e), {} Fenster", desk.monitors.len(), desk.windows.len()));
        let memory = std::fs::read_to_string(&mem_path).ok();
        let cat = Cat::new(cat_settings(&cfg), &desk, memory.as_deref(), now);
        let sprite = Sprite::new(&cat_class, 0)?;
        sprite.exclude_from_capture(cfg.hide_from_capture);

        let hooks = unsafe {
            let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
            vec![
                SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, 0, win_event, 0, 0, flags),
                SetWinEventHook(EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND, 0, win_event, 0, 0, flags),
                SetWinEventHook(EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND, 0, win_event, 0, 0, flags),
                SetWinEventHook(EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE, 0, win_event, 0, 0, flags),
                SetWinEventHook(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, 0, win_event, 0, 0, flags),
            ]
        };
        let power = unsafe { RegisterPowerSettingNotification(ctrl, &GUID_CONSOLE_DISPLAY_STATE, 0) };
        let timer = unsafe {
            let t = CreateWaitableTimerExW(std::ptr::null(), std::ptr::null(), CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS);
            if t != 0 {
                t
            } else {
                CreateWaitableTimerExW(std::ptr::null(), std::ptr::null(), 0, TIMER_ALL_ACCESS)
            }
        };
        let tick = unsafe { GetTickCount() };
        let ki = Ki::new(ctrl, &dir, &cfg);
        let bubble = Sprite::new(&toy_class, -1)?;
        bubble.exclude_from_capture(cfg.hide_from_capture);
        let mut dragon = match DragonHost::new(&toy_class, &dir, cfg.seed, cfg.hide_from_capture) {
            Ok(d) => Some(d),
            Err(e) => { log(&format!("Dragon window: {e}")); None }
        };
        if let Some(d) = dragon.as_mut() { d.set_frequency(cfg.dragon_frequency); }
        let slide = match SlideHost::new(&toy_class, &dir, cfg.seed, cfg.slide_frequency, cfg.hide_from_capture, unix_now()) {
            Ok(s) => Some(s),
            Err(e) => { log(&format!("Slide window: {e}")); None }
        };
        let house_link = if cfg.live_in_cat_house { HouseLink::open() } else { None };
        let social_path = dir.join("katze-beziehungen.txt");
        let social = std::fs::read_to_string(&social_path).ok().map_or_else(windmill_cat::encounter::SocialGroup::default, |s| windmill_cat::encounter::SocialGroup::load(&s));
        let schedule = {
            let mut s = Schedule::new(cfg.seed ^ (unix_now() * 1000.0) as u64, cfg.visit_frequency);
            // WINDMILL_KATZE_BESUCH: the first guest right away, for tests.
            if std::env::var_os("WINDMILL_KATZE_BESUCH").is_some() {
                s.soon(5.0);
            }
            s
        };
        let mut app = App {
            ctrl,
            icon: make_icon(unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16) * 2, cfg.coat, false),
            cfg,
            cfg_path,
            cfg_stamp,
            mem_path,
            cat,
            watch,
            sprite,
            toys: Vec::new(),
            toy_img: Image::default(),
            toy_class,
            tray: false,
            tip: String::new(),
            hooks,
            power,
            hotkey: false,
            audio: None,
            mono: Vec::new(),
            stereo: Vec::new(),
            input: Input::default(),
            typing: Typing::new(tick),
            last_cursor: POINT::default(),
            last_button: false,
            pressing_cat: false,
            last_frame: Instant::now(),
            last_sense: Instant::now(),
            desk_dirty: false,
            last_slow: Instant::now() - Duration::from_secs(5),
            last_save: Instant::now(),
            last_tip: Instant::now() - Duration::from_secs(5),
            fullscreen: false,
            screen: windmill_cat::slide::Screen::Desktop,
            away: false,
            display_off: false,
            timer,
            quit: false,
            ki,
            bubble,
            bubble_img: Image::default(),
            bubble_anchor: (0, 0),
            bubble_text: String::new(),
            theme_stamp: settings::stamp(&settings::path()),
            bubble_time: None,
            looking: false,
            visitor: None,
            companion_class: cat_class,
            companions: Vec::new(),
            social,
            social_path,
            dragon,
            slide,
            // The first visit: after a while (WINDMILL_KATZE_BESUCH: right away, for tests).
            schedule,
            invite_now: false,
            house_link,
            house_watch: HouseLink::open(),
            house_seen: None,
            handoff: None,
            house_try_at: house_link::tick(),
            last_house_clicks: 0,
            pending_house_actions: Vec::new(),
            embedded,
            paw: Paw::default(),
            born: Instant::now(),
            // The first look comes a few seconds after the start.
            last_icons: Instant::now() - (ICONS_EVERY - Duration::from_secs(5)),
            icons_coming: None,
        };
        crate::theme::refresh_saved();
        app.refresh_companions();
        app.apply_hotkey();
        app.apply_sound();
        app.add_tray();
        Ok(app)
    }

    fn run(&mut self) {
        while !self.quit {
            self.pump();
            if self.quit {
                break;
            }
            let base_fps = if self.handoff.is_some() {
                10.0
            } else {
                self.cat.fps().max(self.visitor.as_ref().map_or(0.0, |v| v.guest.fps())).clamp(1.0, 60.0)
            };
            let dragon_fps = self.dragon.as_ref()
                .filter(|_| self.cfg.dragon && !self.input.fullscreen && !self.input.away && self.handoff.is_none())
                .and_then(DragonHost::fps)
                .unwrap_or(0.0);
            let slide_fps = self.slide.as_ref().and_then(SlideHost::fps).unwrap_or(0.0);
            // A push of the pointer takes a fraction of a second and needs smooth steps.
            let push_fps = if self.paw.pushing() { 30.0 } else { 0.0 };
            let fps = self.companions.iter().fold(base_fps.max(dragon_fps).max(slide_fps).max(push_fps), |best, c| best.max(c.cat.fps())).clamp(1.0, 60.0);
            let due = self.last_frame + Duration::from_secs_f32(1.0 / fps);
            let now = Instant::now();
            if now < due {
                self.wait(due - now);
                continue;
            }
            let dt = (now - self.last_frame).as_secs_f32();
            self.last_frame = now;
            self.frame(dt);
        }
        self.shutdown();
    }

    fn wait(&self, d: Duration) {
        unsafe {
            let ms = d.as_millis().min(1000) as u32;
            if self.timer != 0 {
                let due = -((d.as_nanos() / 100).max(1) as i64);
                SetWaitableTimer(self.timer, &due, 0, std::ptr::null(), std::ptr::null(), 0);
                MsgWaitForMultipleObjectsEx(1, &self.timer, ms + 20, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            } else {
                MsgWaitForMultipleObjectsEx(0, std::ptr::null(), ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
        }
    }

    fn pump(&mut self) {
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, 0, 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    self.quit = true;
                }
                // Tab, Enter and Escape in the chat window.
                let dlg = chat::window();
                if dlg != 0 && IsDialogMessageW(dlg, &mut msg) != 0 {
                    continue;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        let events = take_events();
        if !events.is_empty() {
            self.sample_input();
        }
        for e in events {
            self.handle(e);
        }
    }

    fn handle(&mut self, e: Ev) {
        let input = self.input;
        match e {
            Ev::Tray(m) => {
                if m == WM_LBUTTONUP || m == WM_RBUTTONUP || m == WM_CONTEXTMENU {
                    self.show_menu();
                }
            }
            Ev::CatDown(0) => {
                self.pressing_cat = true;
                self.cat.event(Event::Press(input.cursor), &input);
            }
            Ev::CatUp(0) => {
                self.pressing_cat = false;
                self.cat.event(Event::Release(input.cursor), &input);
            }
            Ev::CatDown(slot) => {
                if let Some(c) = self.companions.iter_mut().find(|c| c.slot == slot) {
                    c.pressing = true;
                    c.cat.event(Event::Press(input.cursor), &input);
                }
            }
            Ev::CatUp(slot) => {
                if let Some(c) = self.companions.iter_mut().find(|c| c.slot == slot) {
                    c.pressing = false;
                    c.cat.event(Event::Release(input.cursor), &input);
                }
            }
            Ev::CatMenu => self.show_menu(),
            Ev::ToyDown(id) => {
                self.cat.event(Event::ToyPress(id), &input);
            }
            Ev::ToyUp(id) => {
                self.cat.event(Event::ToyRelease(id), &input);
            }
            Ev::Hotkey => {
                self.house_action(HouseAction::Toggle);
            }
            Ev::Desk { foreground } => {
                self.desk_dirty = true;
                if foreground {
                    self.sprite.raise();
                    for (_, s) in &self.toys {
                        s.raise();
                    }
                    for c in &self.companions {
                        c.sprite.raise();
                        for (_, toy) in &c.toy_sprites {
                            toy.raise();
                        }
                    }
                    self.bubble.raise();
                }
            }
            Ev::Display => {
                self.desk_dirty = true;
                self.refresh_theme();
            },
            Ev::Call => {
                self.house_action(HouseAction::Call);
            }
            Ev::Quit => self.quit = true,
            Ev::Taskbar => {
                self.tray = false;
                self.add_tray();
            }
            Ev::EndSession => self.save_memory(),
            Ev::DisplayPower(on) => self.display_off = !on,
            Ev::Ki => {
                let fx = self.ki.collect(&self.cat, &input);
                self.apply_ki(fx);
            }
        }
    }

    // ---- input ----------------------------------------------------------------------------

    fn sample_input(&mut self) {
        unsafe {
            let mut p = POINT::default();
            GetCursorPos(&mut p);
            let swap = GetSystemMetrics(SM_SWAPBUTTON) != 0;
            let button = GetAsyncKeyState(if swap { VK_RBUTTON } else { VK_LBUTTON }) as u16 & 0x8000 != 0;
            let mut lii = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
            GetLastInputInfo(&mut lii);
            let tick = GetTickCount();
            let mouse = p.x != self.last_cursor.x || p.y != self.last_cursor.y || button != self.last_button;
            let keys = self.typing.sample(tick, lii.dwTime, mouse);
            self.last_cursor = p;
            self.last_button = button;
            let (hour, day) = local_time();
            self.input = Input {
                now: unix_now(),
                hour,
                day,
                cursor: v2(p.x as f32, p.y as f32),
                button,
                idle: tick.wrapping_sub(lii.dwTime) as f32 / 1000.0,
                keys,
                fullscreen: self.fullscreen,
                away: self.away || self.display_off,
            };
        }
    }

    // ---- one frame --------------------------------------------------------------------------

    /// Every frame: carries a push of the pointer on, or notices that the person took over.
    fn move_pointer(&mut self, dt: f32) {
        let hand = hand::look(self.last_cursor, self.input.keys);
        if let Some(to) = self.paw.tick(self.born.elapsed().as_secs_f64(), dt, &hand) {
            hand::put(to);
        }
    }

    /// Her paw met the pointer. It only moves if every rule in `windmill_cat::pointer` agrees.
    fn swat(&mut self, nudge: Nudge) {
        let hand = hand::look(self.last_cursor, self.input.keys);
        // Asked afresh: a game may have started a moment ago. Any screen counts, not only the
        // one in front.
        let fullscreen = self.input.away || self.watch.screen() != windmill_cat::slide::Screen::Desktop || self.watch.anything_fills_a_screen();
        // The first time she has to be able to say what that was.
        let explainable = self.cfg.push_explained || self.embedded || self.tray;
        let facts = hand::facts(self.cfg.push_pointer, fullscreen, self.input.keys, explainable);
        let now = self.born.elapsed().as_secs_f64();
        if self.paw.strike(now, nudge, &hand, hand::area(hand.pointer), facts).is_ok() && !self.cfg.push_explained {
            self.notify(
                tr("Die Katze hat den Mauszeiger geschubst", "The cat swatted the mouse pointer"),
                tr(
                    "Nur selten und ein kleines Stück, nie beim Klicken, Tippen oder im Vollbild. Bewegst du die Maus, hört sie sofort auf. Abschalten im Katzenmenü: „Katze darf den Mauszeiger schubsen“.",
                    "Only rarely and a short way, never while you click, type or use fullscreen. Move the mouse and she stops at once. Turn it off in her menu: \"The cat may push the mouse pointer\".",
                ),
            );
            let mut c = self.cfg.clone();
            c.push_explained = true;
            self.apply(c, true);
        }
    }

    /// Where the desktop icons are: asked now and then, and only while she is out to see them.
    fn look_for_icons(&mut self) {
        match self.icons_coming.as_ref().map(Receiver::try_recv) {
            Some(Ok(icons)) => {
                self.cat.set_icons(&icons);
                for c in &mut self.companions {
                    c.cat.set_icons(&icons);
                }
                self.icons_coming = None;
            }
            // Explorer is taking its time: no second question until it has answered.
            Some(Err(TryRecvError::Empty)) => {}
            Some(Err(TryRecvError::Disconnected)) => self.icons_coming = None,
            None => {
                let out = !(self.input.fullscreen || self.input.away || self.cat.hidden || self.handoff.is_some());
                if out && self.last_icons.elapsed() > ICONS_EVERY {
                    self.last_icons = Instant::now();
                    self.icons_coming = Some(icons::look());
                }
            }
        }
    }

    fn frame(&mut self, dt: f32) {
        self.sample_input();
        self.move_pointer(dt);
        if self.last_slow.elapsed() > Duration::from_millis(500) {
            self.last_slow = Instant::now();
            self.screen = self.watch.screen();
            self.fullscreen = self.screen != windmill_cat::slide::Screen::Desktop;
            self.away = crate::desktop::locked() || unsafe { GetSystemMetrics(SM_REMOTESESSION) } != 0;
            self.input.fullscreen = self.fullscreen;
            self.input.away = self.away || self.display_off;
            self.check_config_file();
            // Switched off while she was still starting, or in the file by hand.
            self.quit |= !self.cfg.enabled;
            let stamp = settings::stamp(&settings::path());
            if stamp != self.theme_stamp {
                self.theme_stamp = stamp;
                self.refresh_theme();
            }
            self.look_for_icons();
        }
        let visible = self.cat.opacity() > 0.0 || !(self.input.fullscreen || self.input.away || self.cat.hidden);
        let since = self.last_sense.elapsed();
        let due = if visible { since > Duration::from_secs(1) || self.desk_dirty && since > Duration::from_millis(30) } else { since > Duration::from_secs(5) };
        if due {
            let desk = self.watch.sense(self.input.now);
            // Without a single monitor the world would be inside out: keep the last one.
            if !desk.monitors.is_empty() {
                self.cat.set_desk(&desk);
                for c in &mut self.companions {
                    c.cat.set_desk(&Companion::scale_desk(&desk, self.cfg.size, c.cfg.size));
                }
                if let Some(v) = self.visitor.as_mut() {
                    v.guest.set_desk(&desk);
                }
            }
            self.last_sense = Instant::now();
            self.desk_dirty = false;
        }
        self.house_frame();
        self.light_cats();
        self.step_companions(dt);
        let swats: Vec<Nudge> = self.companions.iter_mut().filter_map(|c| c.cat.take_nudge()).collect();
        for nudge in swats {
            self.swat(nudge);
        }
        if let Some(handoff) = &self.handoff {
            self.cat.update_in_house(dt, &self.input, handoff.last_position.is_none_or(|p| p.asleep));
        } else {
            self.cat.update(dt, &self.input);
            if let Some(nudge) = self.cat.take_nudge() {
                self.swat(nudge);
            }
            self.visits(dt, visible);
        }
        if self.ki.active() {
            let rect = match self.handoff {
                Some(_) => self.house_position().filter(|p| !p.inside).map_or(RECT::default(), |p| {
                    let z = p.zoom as i32;
                    RECT { left: p.x - 12 * z, top: p.y - 20 * z, right: p.x + 12 * z, bottom: p.y + z }
                }),
                None => self.sprite.rect(),
            };
            let fx = self.ki.tick(&self.cat, &self.input, &self.watch, rect);
            self.apply_ki(fx);
        }
        let desk_for_dragon = self.cat.world().desk.clone();
        if let Some(d) = self.dragon.as_mut() {
            d.frame(dt, &desk_for_dragon, &self.input, self.cfg.dragon && self.handoff.is_none(), self.cfg.primary_only);
        }
        if let Some(s) = self.slide.as_mut() {
            let cond = windmill_cat::slide::Conditions {
                enabled: self.cfg.slide && self.handoff.is_none(),
                away: self.input.away,
                screen: self.screen,
                over_fullscreen: self.cfg.slide_fullscreen,
                cat_hidden: self.cat.hidden,
            };
            let sound = self.cfg.sounds && self.audio.is_some();
            s.frame(dt, unix_now(), &desk_for_dragon, &cond, self.cfg.coat % COATS.len(), sound);
        }
        self.draw();
        self.sound(dt);
        if self.last_save.elapsed() > Duration::from_secs(120) {
            self.save_memory();
        }
        if self.last_tip.elapsed() > Duration::from_secs(2) {
            self.last_tip = Instant::now();
            self.update_tray();
        }
    }

    fn refresh_companions(&mut self) {
        self.companions.retain(|c| {
            let active = self.cfg.companions.contains(&c.slot);
            if !active {
                c.save();
            }
            active
        });
        let Some(dir) = self.cfg_path.parent() else { return };
        let desk = &self.cat.world().desk;
        for &slot in &self.cfg.companions {
            if self.companions.iter().any(|c| c.slot == slot) {
                continue;
            }
            match Companion::open(slot, dir, &self.companion_class, desk, &self.cfg, self.input.now.max(unix_now())) {
                Ok(c) => self.companions.push(c),
                Err(e) => log(&format!("Companion {slot}: {e}")),
            }
        }
    }

    fn step_companions(&mut self, dt: f32) {
        // Every cat sees the others (what they do, how well she knows them); a slot is her id.
        self.cat.id = 1;
        for c in &mut self.companions {
            c.cat.id = u32::from(c.slot);
        }
        let mut seen: Vec<_> = std::iter::once(&self.cat).chain(self.companions.iter().map(|c| &c.cat)).filter(|c| c.visible()).map(|c| c.peer()).collect();
        // A visiting cat is seen by everyone who lives here (the group's own meetings are decided
        // between the residents only).
        seen.extend(self.visitor.as_ref().and_then(|v| v.guest.peer()));
        let sighting = self.visitor.as_ref().and_then(|v| v.guest.sighting());
        for cat in std::iter::once(&mut self.cat).chain(self.companions.iter_mut().map(|c| &mut c.cat)) {
            let me = cat.id;
            cat.set_peers(seen.iter().filter(|p| p.id != me).cloned().collect());
            cat.set_sighting(sighting);
        }
        if self.companions.is_empty() {
            self.cat.clear_social();
            return;
        }
        let id = |slot: u8, cat: &Cat| (cat.settings.seed.rotate_left(8) & !0xff) | u64::from(slot);
        let mut views = Vec::with_capacity(self.companions.len() + 1);
        if self.handoff.is_none() {
            views.push(self.cat.social_view(id(1, &self.cat)));
        }
        views.extend(self.companions.iter().map(|c| c.cat.social_view(id(c.slot, &c.cat))));
        let signals = self.social.update(dt, self.input.day, &views);
        for (slot, cat) in std::iter::once((1, &mut self.cat)).chain(self.companions.iter_mut().map(|c| (c.slot, &mut c.cat))) {
            if let Some(&signal) = signals.iter().find(|signal| signal.id == id(slot, cat)) {
                cat.apply_social(signal, self.input.now);
            } else {
                cat.clear_social();
            }
        }
        for c in &mut self.companions {
            c.frame(dt, &self.input, &self.toy_class, self.cfg.hide_from_capture, &mut self.toy_img);
        }
    }

    fn write_house_request(&self, now: u32) {
        let Some(link) = self.house_link.as_ref() else { return };
        let (ticket, room, intent) = self.handoff.as_ref().map_or((0, 0, Intent::Offer), |h| (h.ticket, h.room, h.intent()));
        let mood = if self.cat.needs.energy < 0.28 {
            HouseMood::Sleepy
        } else if self.cat.needs.play > 0.68 {
            HouseMood::Playful
        } else {
            HouseMood::Normal
        };
        link.write_request(&Request {
            tick: now,
            ticket,
            room,
            intent,
            coat: self.cat.settings.coat % COATS.len(),
            mood,
            size: Request::size_words(self.cfg.size),
            memory: self.cat.house_memory,
        });
    }

    fn hide_house_windows(&mut self) {
        self.sprite.hide();
        self.sprite.set_clickable(false);
        for (_, s) in &mut self.toys {
            s.hide();
        }
        self.bubble.hide();
        // Nobody visits the cat house wallpaper: the guest has gone home.
        if self.visitor.take().is_some() {
            self.schedule.again();
        }
    }

    fn house_position(&self) -> Option<Resident> {
        self.handoff.as_ref().and_then(|h| h.last_position)
    }

    /// While the cat house wallpaper runs, the desktop cats get its light.
    fn light_cats(&mut self) {
        // A read that meets the writer fails; the last report then still counts.
        if let Some(report) = self.house_watch.as_ref().and_then(HouseLink::report) {
            self.house_seen = (!report.rooms.is_empty()).then_some(report.tick);
        }
        let now = house_link::tick();
        let on = self.house_seen.is_some_and(|tick| now.wrapping_sub(tick) < crate::house_protocol::TIMEOUT_MS);
        for cat in std::iter::once(&mut self.cat).chain(self.companions.iter_mut().map(|c| &mut c.cat)) {
            cat.room_light = on;
        }
        if let Some(v) = self.visitor.as_mut() {
            v.guest.room_light = on;
        }
        if let Some(s) = self.slide.as_mut() {
            s.room_light = on;
        }
    }

    fn house_frame(&mut self) {
        let Some(link) = self.house_link.as_ref() else { return };
        let report = link.report();
        let now = house_link::tick();
        if let Some(p) = report.as_ref().filter(|r| r.fresh(now)).and_then(|r| r.resident) {
            if let Some(handoff) = self.handoff.as_ref().filter(|h| h.ticket == p.ticket && h.intent() == Intent::Enter) {
                self.cat.house_memory.learn_from(p.memory);
                if p.welcomed && handoff.last_position.is_none_or(|old| !old.welcomed) {
                    self.cat.greet_house(self.input.now);
                }
                let delta = p.clicks.wrapping_sub(self.last_house_clicks).min(100);
                if delta > 0 {
                    self.cat.pet_in_house(delta, self.input.now);
                }
                self.last_house_clicks = p.clicks;
            }
        }

        if let Some(mut handoff) = self.handoff.take() {
            if handoff.observe(now, report.as_ref()) {
                self.handoff = Some(handoff);
            } else {
                if let Some(last) = handoff.last_position {
                    self.cat.return_from_house(v2(last.x as f32, last.y as f32));
                }
                // Called out by the user: she stays on the desktop for a while (4–10 minutes).
                let called_out = !self.pending_house_actions.is_empty();
                let roll = (new_house_ticket() % 1000) as f32 / 1000.0;
                self.house_try_at = now.wrapping_add(windmill_cat::house::move_in_delay_ms(called_out, roll));
                self.write_house_request(now); // Publish Offer before the next draw can show her.
                for action in std::mem::take(&mut self.pending_house_actions) {
                    self.apply_house_action(action);
                }
                if !self.cfg.live_in_cat_house {
                    self.house_link = None;
                }
            }
        } else if self.cfg.live_in_cat_house && !self.cat.hidden && !self.cat.playing() && !self.pressing_cat
            && !self.input.fullscreen && !self.input.away
            && windmill_cat::house::ready_to_move_in(self.cat.activity(), self.cat.is_asleep())
            && report.as_ref().is_some_and(|r| r.fresh(now) && r.resident.is_none())
            && now.wrapping_sub(self.house_try_at) < 0x8000_0000
        {
            if let Some(room) = report.as_ref().and_then(|r| self.choose_house_room(&r.rooms)) {
                let ticket = new_house_ticket();
                let last_host = report.as_ref().map_or(now, |r| r.tick);
                self.last_house_clicks = 0;
                self.handoff = Some(Handoff::new(room.id, ticket, now, last_host));
                self.hide_house_windows(); // Never publish the claim while still visible.
            } else {
                self.house_try_at = now.wrapping_add(5_000);
            }
        }
        self.write_house_request(now);
    }

    fn choose_house_room(&self, rooms: &[Room]) -> Option<Room> {
        let p = self.cat.pos();
        let primary = self.cat.world().desk.monitors.first().filter(|_| self.cfg.primary_only).map(|m| m.rect);
        rooms.iter().copied().filter(|r| {
            primary.is_none_or(|m| m.intersects(&windmill_cat::world::Rect::new(r.left as f32, r.top as f32, r.right as f32, r.bottom as f32)))
        }).min_by_key(|r| {
            let x = p.x.clamp(r.left as f32, r.right as f32);
            let y = p.y.clamp(r.top as f32, r.bottom as f32);
            ((p.x - x).powi(2) + (p.y - y).powi(2)) as i64
        })
    }

    fn house_action(&mut self, action: HouseAction) {
        if let Some(h) = self.handoff.as_mut() {
            h.leave();
            self.pending_house_actions.push(action);
        } else {
            self.apply_house_action(action);
        }
    }

    fn apply_house_action(&mut self, action: HouseAction) {
        let input = self.input;
        match action {
            HouseAction::Call => {
                if self.cat.event(Event::Call, &input) == Reply::Ignored {
                    log("Rufen: sie ignoriert es (beleidigt)");
                }
            }
            HouseAction::Play(kind) => {
                if self.cat.event(Event::Play(kind), &input) == Reply::Ignored {
                    log("Spielen: abgelehnt");
                }
            }
            HouseAction::Toggle => {
                let e = if self.cat.hidden { Event::Show } else { Event::Hide };
                self.cat.event(e, &input);
            }
        }
    }

    /// Now and then someone comes by for a few minutes, walks in from the edge of the screen and
    /// leaves the same way (see `windmill_cat::guest`).
    fn visits(&mut self, dt: f32, visible: bool) {
        let welcome = Welcome {
            enabled: self.cfg.visitors,
            fullscreen: self.input.fullscreen,
            away: self.input.away,
            hidden: self.cat.hidden || !visible || self.handoff.is_some(),
            idle: self.input.idle,
            hour: self.input.hour,
        };
        self.schedule.set_frequency(self.cfg.visit_frequency);
        // A paw that reached the guest: a hedgehog rolls up, a robin flies off.
        let poked = self.cat.take_poke() | self.companions.iter_mut().fold(false, |p, c| c.cat.take_poke() | p);
        if poked {
            if let Some(v) = self.visitor.as_mut() {
                v.guest.poke();
            }
        }
        if self.visitor.is_none() {
            // An invitation made during a game or a film waits until the screen is free.
            let invitation = if self.invite_now && !welcome.fullscreen && !welcome.away && !welcome.hidden {
                self.invite_now = false;
                let who = self.schedule.some_friend();
                Some(self.schedule.invite(who))
            } else {
                self.schedule.tick(dt, &welcome, false)
            };
            let Some(invitation) = invitation else { return };
            let desk = self.watch.sense(self.input.now);
            if desk.monitors.is_empty() {
                return;
            }
            let st = cat_settings(&self.cfg);
            let home = Home { settings: &st, desk: &desk, at: self.cat.pos(), now: unix_now() };
            match Sprite::new(&self.toy_class, -2) {
                Ok(sprite) => {
                    sprite.exclude_from_capture(self.cfg.hide_from_capture);
                    log(&format!("Besuch kommt: {:?}, bleibt {} min", invitation.who, (invitation.stay / 60.0) as u32));
                    let mut guest = Guest::arrive(invitation, home, None);
                    guest.room_light = self.house_seen.is_some();
                    self.visitor = Some(Visitor { guest, sprite });
                }
                Err(e) => log(&format!("Besuchsfenster: {e}")),
            }
            return;
        }
        let input = self.input;
        let others: Vec<_> = std::iter::once(&self.cat).chain(self.companions.iter().map(|c| &c.cat)).filter(|c| c.visible()).map(|c| c.peer()).collect();
        let Some(v) = self.visitor.as_mut() else { return };
        // Switched off, or the cat went into her basket: time to go home.
        if !self.cfg.visitors || self.cat.hidden {
            v.guest.send_home();
        }
        v.guest.update(dt, &input, &others);
        let op = v.guest.opacity();
        match v.guest.render() {
            Some((img, at)) => v.sprite.show(img, at, op),
            None => v.sprite.hide(),
        }
        v.sprite.set_clickable(false);
        if v.guest.gone() {
            log("Besuch ist gegangen");
            self.visitor = None;
        }
    }

    fn draw(&mut self) {
        if self.handoff.is_some() {
            let op = if self.input.fullscreen || self.input.away { 0.0 } else { 1.0 };
            self.draw_bubble(op);
            return;
        }
        let op = self.cat.opacity();
        match self.cat.render() {
            Some((img, at)) => self.sprite.show(img, at, op),
            None => self.sprite.hide(),
        }
        // She only catches clicks where she is, and never while someone is working.
        let on = self.pressing_cat || self.sprite.shown() && self.cat.clickable(&self.input) && self.cat.hit(self.input.cursor);
        self.sprite.set_clickable(on);
        // Toys: one small window each.
        let scale = self.cat.placement().scale;
        let shown = self.sprite.shown();
        for toy in &self.cat.toys {
            let i = match self.toys.iter().position(|(id, _)| *id == toy.id) {
                Some(i) => i,
                None => match Sprite::new(&self.toy_class, toy.id as isize) {
                    Ok(s) => {
                        s.exclude_from_capture(self.cfg.hide_from_capture);
                        self.toys.push((toy.id, s));
                        self.toys.len() - 1
                    }
                    Err(e) => {
                        log(&format!("Spielzeugfenster: {e}"));
                        continue;
                    }
                },
            };
            let s = &mut self.toys[i].1;
            if !shown {
                s.hide();
                continue;
            }
            let at = toy.render(&mut self.toy_img, scale);
            s.show(&self.toy_img, at, op);
            // The ball, the mouse and the box can be picked up and thrown; the rest follows the pointer.
            s.set_clickable(matches!(toy.kind, ToyKind::Ball | ToyKind::Mouse | ToyKind::Cardbox));
        }
        let alive: Vec<u32> = self.cat.toys.iter().map(|t| t.id).collect();
        self.toys.retain(|(id, _)| alive.contains(id));
        self.draw_bubble(op);
    }

    /// The thought bubble follows her head, fades in, and fades out after a while or as soon
    /// as someone types again.
    fn draw_bubble(&mut self, op: f32) {
        let Some((since, life)) = self.bubble_time else { return };
        let mut t = since.elapsed().as_secs_f32();
        if self.input.keys < 1.0 && t > 1.0 && t < life - 0.6 {
            // Someone types again: fade out from now on.
            t = (life - 0.6).max(0.0);
            self.bubble_time = Some((Instant::now() - Duration::from_secs_f32(t), life));
        }
        if t > life || (self.handoff.is_none() && !self.sprite.shown()) || self.cat.hidden {
            self.bubble.hide();
            self.bubble_time = None;
            return;
        }
        let fade = (t / 0.35).min(1.0).min((life - t) / 0.6).clamp(0.0, 1.0);
        let (head_x, head_y) = if self.handoff.is_some() {
            let Some(p) = self.house_position().filter(|p| !p.inside && op > 0.0) else {
                self.bubble.hide();
                return;
            };
            (p.x + 4 * p.zoom as i32, p.y - 23 * p.zoom as i32)
        } else {
            let pl = self.cat.placement();
            let x = pl.pos.x + (pl.yaw.cos() * 9.0 + 4.0) * pl.scale;
            (x as i32, self.sprite.rect().top + (6.0 * pl.scale) as i32)
        };
        let (ax, ay) = self.bubble_anchor;
        let (w, h) = (self.bubble_img.w as i32, self.bubble_img.h as i32);
        let b = self.cat.world().bounds;
        let x = (head_x - ax).clamp(b.l as i32, (b.r as i32 - w).max(b.l as i32));
        let y = (head_y - ay).clamp(b.t as i32, (b.b as i32 - h).max(b.t as i32));
        let img = std::mem::take(&mut self.bubble_img);
        self.bubble.show(&img, (x, y), fade * op);
        self.bubble_img = img;
    }

    fn refresh_theme(&mut self) {
        crate::theme::refresh_saved();
        crate::theme::redraw(chat::window());
        if self.bubble_time.is_some() {
            let pos = self.house_position().map_or_else(|| self.cat.pos(), |p| v2(p.x as f32, p.y as f32));
            let dpi = unsafe { monitor_dpi(MonitorFromPoint(POINT { x: pos.x as i32, y: pos.y as i32 }, super::desk::MONITOR_DEFAULTTONEAREST)) };
            self.bubble_anchor = bubble::render(&self.bubble_text, dpi as f32 / 96.0, &mut self.bubble_img);
        }
    }

    fn show_bubble(&mut self, text: &str) {
        self.bubble_text = text.to_owned();
        let pos = self.house_position().map_or_else(|| self.cat.pos(), |p| v2(p.x as f32, p.y as f32));
        let dpi = unsafe { monitor_dpi(MonitorFromPoint(POINT { x: pos.x as i32, y: pos.y as i32 }, super::desk::MONITOR_DEFAULTTONEAREST)) };
        self.bubble_anchor = bubble::render(text, dpi as f32 / 96.0, &mut self.bubble_img);
        let life = (5.0 + text.chars().count() as f32 * 0.07).min(11.0);
        self.bubble_time = Some((Instant::now(), life));
        self.bubble.raise();
        log(&format!("Gedankenblase: {text}"));
    }

    fn sound(&mut self, dt: f32) {
        const RATE: usize = crate::sound::RATE as usize;
        let want = match &self.audio {
            Some(a) => ((0.12 - a.stream.buffered_seconds()).max(0.0) * RATE as f32) as usize,
            None => (dt * RATE as f32) as usize,
        }
        .min(RATE / 4);
        if want == 0 {
            return;
        }
        self.mono.resize(want, 0.0);
        self.stereo.resize(want * 2, 0.0);
        self.stereo.fill(0.0);
        let bounds = self.cat.world().bounds;
        let house_x = self.house_position().map(|p| p.x as f32);
        let mut voices = 0;
        for (i, cat) in std::iter::once(&mut self.cat).chain(self.companions.iter_mut().map(|c| &mut c.cat)).enumerate() {
            cat.audio(&mut self.mono);
            if self.mono.iter().all(|v| v.abs() < 1e-5) {
                continue;
            }
            voices += 1;
            let position = (i == 0).then_some(house_x).flatten().unwrap_or_else(|| cat.pos().x);
            let x = ((position - bounds.l) / bounds.w().max(1.0)).clamp(0.0, 1.0);
            let angle = (0.5 + (x - 0.5) * 0.7) * std::f32::consts::FRAC_PI_2;
            let (left, right) = (angle.cos() * std::f32::consts::SQRT_2, angle.sin() * std::f32::consts::SQRT_2);
            for (frame, sample) in self.stereo.chunks_exact_mut(2).zip(&self.mono) {
                frame[0] += sample * left;
                frame[1] += sample * right;
            }
        }
        if let Some(x) = self.slide.as_mut().and_then(|s| s.audio(&mut self.mono)) {
            if self.mono.iter().any(|v| v.abs() >= 1e-5) {
                voices += 1;
                let t = ((x - bounds.l) / bounds.w().max(1.0)).clamp(0.0, 1.0);
                let angle = (0.5 + (t - 0.5) * 0.7) * std::f32::consts::FRAC_PI_2;
                let (left, right) = (angle.cos() * std::f32::consts::SQRT_2, angle.sin() * std::f32::consts::SQRT_2);
                for (frame, sample) in self.stereo.chunks_exact_mut(2).zip(&self.mono) {
                    frame[0] += sample * left;
                    frame[1] += sample * right;
                }
            }
        }
        let Some(a) = self.audio.as_mut() else { return };
        if a.checked.elapsed() > Duration::from_secs(3) {
            a.checked = Instant::now();
            a.others = a.sessions.as_ref().is_some_and(|s| s.others_playing());
        }
        a.out.set_volume(if a.others { 0.0 } else { self.cfg.volume });
        if voices == 0 {
            return; // nothing to hear: let the audio device rest
        }
        if voices > 1 {
            let gain = 1.0 / (voices as f32).sqrt();
            for s in &mut self.stereo {
                *s *= gain;
            }
        }
        a.stream.push(&self.stereo);
    }

    // ---- settings ---------------------------------------------------------------------------

    fn apply_sound(&mut self) {
        let want = self.cfg.sounds || self.cfg.play_sounds || self.companions.iter().any(|c| c.cfg.sounds || c.cfg.play_sounds);
        if want && self.audio.is_none() {
            let out = crate::sound::SoundOut::new(self.cfg.volume);
            let stream = out.add_stream();
            self.audio = Some(Audio { out, stream, sessions: crate::sound::SessionWatch::new(), others: false, checked: Instant::now() });
        } else if !want {
            self.audio = None;
        }
    }

    fn apply_hotkey(&mut self) {
        unsafe {
            if self.hotkey {
                UnregisterHotKey(self.ctrl, HOTKEY_HIDE);
                self.hotkey = false;
            }
            if self.cfg.hotkey {
                self.hotkey = RegisterHotKey(self.ctrl, HOTKEY_HIDE, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, b'K' as u32) != 0;
                if !self.hotkey {
                    log("Strg+Alt+K ist schon belegt");
                }
            }
        }
    }

    /// Take over a changed configuration.
    fn apply(&mut self, new: Config, save: bool) {
        let old = std::mem::replace(&mut self.cfg, new);
        if save {
            if let Err(e) = self.cfg.save(&self.cfg_path) {
                log(&format!("katze.ini: {e}"));
            }
            self.cfg_stamp = std::fs::metadata(&self.cfg_path).and_then(|m| m.modified()).ok();
        }
        if self.cfg.seed != old.seed {
            if let Some(h) = self.handoff.as_mut() {
                h.leave();
            }
            // Another cat: she starts with no memories.
            let _ = std::fs::remove_file(&self.mem_path);
            self.ki.forget();
            let desk = self.watch.sense(unix_now());
            self.cat = Cat::new(cat_settings(&self.cfg), &desk, None, unix_now());
            self.toys.clear();
        } else {
            self.cat.settings = cat_settings(&self.cfg);
        }
        if self.cfg.companions != old.companions {
            self.refresh_companions();
        }
        if self.cfg.character != old.character {
            for c in &mut self.companions {
                c.cfg.character = self.cfg.character.clone();
                c.cat.settings.character = Character::parse(&self.cfg.character);
            }
        }
        if self.cfg.size != old.size || self.cfg.primary_only != old.primary_only {
            self.watch.size = self.cfg.size;
            self.watch.primary_only = self.cfg.primary_only;
            self.desk_dirty = true;
            self.last_sense = Instant::now() - Duration::from_secs(2);
        }
        if self.cfg.live_in_cat_house != old.live_in_cat_house {
            if self.cfg.live_in_cat_house {
                self.house_link = HouseLink::open();
                self.house_try_at = house_link::tick();
            } else if let Some(h) = self.handoff.as_mut() {
                h.leave();
            } else {
                self.house_link = None;
            }
        }
        if self.cfg.dragon_frequency != old.dragon_frequency {
            if let Some(d) = self.dragon.as_mut() { d.set_frequency(self.cfg.dragon_frequency); }
        }
        if self.cfg.slide_frequency != old.slide_frequency {
            if let Some(s) = self.slide.as_mut() { s.set_frequency(self.cfg.slide_frequency, unix_now()); }
        }
        if self.cfg.slide && !old.slide {
            if let Some(s) = self.slide.as_mut() { s.reschedule(unix_now()); }
        }
        if self.cfg.hide_from_capture != old.hide_from_capture {
            if let Some(s) = self.slide.as_ref() { s.exclude_from_capture(self.cfg.hide_from_capture); }
            self.sprite.exclude_from_capture(self.cfg.hide_from_capture);
            for c in &self.companions {
                c.sprite.exclude_from_capture(self.cfg.hide_from_capture);
                for (_, toy) in &c.toy_sprites {
                    toy.exclude_from_capture(self.cfg.hide_from_capture);
                }
            }
            self.bubble.exclude_from_capture(self.cfg.hide_from_capture);
            for (_, s) in &self.toys {
                s.exclude_from_capture(self.cfg.hide_from_capture);
            }
        }
        if self.cfg.hotkey != old.hotkey {
            self.apply_hotkey();
        }
        if self.cfg.coat != old.coat {
            self.refresh_icon();
        }
        self.apply_sound();
        self.ki.configure(&self.cfg);
    }

    /// Someone edited katze.ini by hand: take it over.
    fn check_config_file(&mut self) {
        let stamp = std::fs::metadata(&self.cfg_path).and_then(|m| m.modified()).ok();
        if stamp.is_some() && stamp != self.cfg_stamp {
            self.cfg_stamp = stamp;
            let mut c = Config::load(&self.cfg_path);
            if c.seed == 0 {
                c.seed = self.cfg.seed;
            }
            if c.name.is_empty() {
                c.name = self.cfg.name.clone();
            }
            if c != self.cfg {
                log("katze.ini wurde geändert, übernommen");
                self.apply(c, false);
            }
        }
    }

    fn save_memory(&mut self) {
        self.last_save = Instant::now();
        let text = self.cat.memory();
        if let Err(e) = config::write_atomic(&self.mem_path, text.as_bytes()) {
            log(&format!("Gedächtnis speichern: {e}"));
        }
        self.ki.save();
        for c in &self.companions {
            c.save();
        }
        if !self.companions.is_empty() || self.social_path.is_file() {
            if let Err(e) = config::write_atomic(&self.social_path, self.social.save().as_bytes()) {
                log(&format!("Cat relationships: {e}"));
            }
        }
    }

    // ---- AI ------------------------------------------------------------------------------------

    fn apply_ki(&mut self, fx: ki::Effects) {
        if let Some(b) = fx.bubble {
            if self.handoff.is_some() || (self.sprite.shown() && !self.cat.is_asleep()) {
                self.show_bubble(&b);
            }
        }
        if let Some(l) = fx.looking {
            if l != self.looking {
                self.looking = l;
                self.refresh_icon();
            }
        }
        if let Some(w) = fx.weights {
            self.cat.set_bias(&w);
        }
        if fx.call && self.handoff.is_none() {
            self.cat.event(Event::Call, &self.input);
        }
        if let Some(p) = fx.look_at {
            self.cat.look_at(p);
        }
    }

    // ---- tray ----------------------------------------------------------------------------------

    fn status(&self) -> String {
        let mut s = format!("{} {}", self.cfg.name, doing(self.cat.activity(), self.cat.is_asleep(), self.cat.hidden));
        if self.looking {
            s.push_str(tr(" · KI sieht neben ihr hin", " · AI is looking next to her"));
        }
        s
    }

    fn refresh_icon(&mut self) {
        unsafe { DestroyIcon(self.icon) };
        self.icon = make_icon(unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16) * 2, self.cfg.coat, self.looking);
        if self.tray {
            self.tip = self.status();
            let d = self.tray_data();
            unsafe { Shell_NotifyIconW(NIM_MODIFY, &d) };
        }
    }

    fn mood_line(&self) -> String {
        let m = &self.cat.mood;
        let n = &self.cat.needs;
        let mut parts: Vec<&str> = Vec::new();
        parts.push(match self.cat.stage() {
            Stage::Sulking => tr("schmollt richtig", "really sulking"),
            Stage::Offended => tr("beleidigt", "offended"),
            Stage::Miffed => tr("etwas verstimmt", "a bit miffed"),
            Stage::Fine if m.affection > 70.0 => tr("anhänglich", "affectionate"),
            Stage::Fine if m.affection > 40.0 => tr("zufrieden", "content"),
            Stage::Fine => tr("unabhängig", "independent"),
        });
        if n.energy < 0.25 {
            parts.push(tr("müde", "tired"));
        } else if n.play > 0.7 {
            parts.push(tr("verspielt", "playful"));
        }
        if n.attention > 0.75 && self.cat.stage() == Stage::Fine {
            parts.push(tr("möchte Aufmerksamkeit", "wants attention"));
        }
        let word = self.ki.mood_word().map(|w| w.to_lowercase());
        if let Some(w) = &word {
            if !parts.iter().any(|p| p.eq_ignore_ascii_case(w)) {
                parts.push(w);
            }
        }
        format!("{}: {}", tr("Stimmung", "Mood"), parts.join(", "))
    }

    fn tray_data(&self) -> NOTIFYICONDATAW {
        let mut d: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        d.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        d.hWnd = self.ctrl;
        d.uID = 1;
        d.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        d.uCallbackMessage = WM_TRAY;
        d.hIcon = self.icon;
        for (dst, src) in d.szTip.iter_mut().zip(self.tip.encode_utf16().take(127)) {
            *dst = src;
        }
        d
    }

    fn add_tray(&mut self) {
        if self.embedded {
            return;
        }
        self.tip = self.status();
        let d = self.tray_data();
        self.tray = unsafe { Shell_NotifyIconW(NIM_ADD, &d) } != 0;
        if !self.tray {
            log("Symbol im Infobereich: noch nicht möglich");
        }
    }

    fn update_tray(&mut self) {
        if !self.tray {
            self.add_tray();
            return;
        }
        let tip = self.status();
        if tip != self.tip {
            self.tip = tip;
            let d = self.tray_data();
            unsafe { Shell_NotifyIconW(NIM_MODIFY, &d) };
        }
    }

    fn notify(&self, title: &str, text: &str) {
        if self.embedded {
            if let Ok(mut n) = NOTE.lock() {
                *n = Some((title.to_string(), text.to_string()));
            }
            return;
        }
        if !self.tray {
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
        d.dwInfoFlags = 0x10; // NIIF_NOSOUND, no icon
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &d) };
    }

    fn show_menu(&mut self) {
        crate::theme::refresh_saved();
        crate::theme::menu();
        let c = self.cfg.clone();
        let root = Menu::new();
        root.label(&self.status());
        root.label(&self.mood_line());
        root.separator();

        let play = Menu::new();
        play.item(ID_FEATHER, tr("Federangel", "Feather wand"), false, false);
        play.item(ID_LASER, tr("Laserpunkt", "Laser dot"), false, false);
        play.item(ID_BALL, tr("Ball", "Ball"), false, false);
        play.item(ID_MOUSE, tr("Spielzeugmaus", "Toy mouse"), false, false);
        play.item(ID_BOX, tr("Pappkarton", "Cardboard box"), false, false);
        if self.cat.playing() {
            play.separator();
            play.item(ID_STOP_PLAY, tr("Spiel beenden", "Stop playing"), false, false);
        }
        root.submenu(tr("Spielen", "Play"), play);
        let (_, day) = local_time();
        let used = if self.cat.mood.treat_day == day { self.cat.mood.treats_today } else { 0 };
        let left = TREATS_PER_DAY.saturating_sub(used);
        let treat = format!("{} ({} {})", tr("Leckerli geben", "Give a treat"), left, tr("übrig heute", "left today"));
        if left > 0 {
            root.item(ID_TREAT, &treat, false, false);
        } else {
            root.grayed(ID_TREAT, &treat);
        }
        root.item(ID_CALL, tr("Rufen", "Call her"), false, false);
        let hide = if self.cat.hidden { tr("Aufwecken", "Wake her up") } else { tr("Ins Körbchen schicken", "Send her to her basket") };
        let hide = if self.hotkey { format!("{hide}\t{}", tr("Strg+Alt+K", "Ctrl+Alt+K")) } else { hide.to_string() };
        root.item(ID_HIDE, &hide, false, false);
        root.separator();
        root.item(ID_PUSH, tr("Katze darf den Mauszeiger schubsen", "The cat may push the mouse pointer"), c.push_pointer, false);
        root.label(tr("Selten und nur ein Stück, nie beim Klicken, Tippen oder Spielen", "Rarely and only a little, never while you click, type or play"));
        root.separator();

        let set = Menu::new();
        let size = Menu::new();
        for (i, (s, (de, en))) in SIZE_CHOICES.iter().zip([("Klein", "Small"), ("Normal", "Normal"), ("Groß", "Large"), ("Sehr groß", "Very large")]).enumerate() {
            size.item(ID_SIZE + i as u32, tr(de, en), (c.size - s).abs() < 0.01, true);
        }
        set.submenu(tr("Größe", "Size"), size);
        let coat = Menu::new();
        for (i, co) in COATS.iter().enumerate() {
            coat.item(ID_COAT + i as u32, tr(co.name_de, co.name_en), c.coat % COATS.len() == i, true);
        }
        set.submenu(tr("Fell", "Coat"), coat);
        let character = Menu::new();
        let chosen = Character::parse(&c.character);
        for (i, k) in Character::ALL.iter().enumerate() {
            let (de, en) = character_label(*k);
            character.item(ID_CHARACTER + i as u32, tr(de, en), chosen == *k, true);
        }
        set.submenu(tr("Charakter", "Personality"), character);
        let sens = Menu::new();
        for (i, (de, en)) in [("Nie beleidigt", "Never offended"), ("Gelassen", "Relaxed"), ("Normal", "Normal"), ("Diva", "Diva")].iter().enumerate() {
            sens.item(ID_SENS + i as u32, tr(de, en), c.sensitivity == SENSITIVITIES[i], true);
        }
        set.submenu(tr("Empfindlichkeit", "Sensitivity"), sens);
        let snd = Menu::new();
        snd.item(ID_SOUND_PLAY, tr("Beim Spielen", "While playing"), c.play_sounds, false);
        snd.item(ID_SOUND_ALWAYS, tr("Auch sonst (Schnurren, Miauen)", "At other times too (purring, meowing)"), c.sounds, false);
        set.submenu(tr("Töne", "Sounds"), snd);
        let q = Menu::new();
        for (i, (de, en)) in [("Sparsam", "Light"), ("Normal", "Normal"), ("Hoch", "High")].iter().enumerate() {
            q.item(ID_QUALITY + i as u32, tr(de, en), c.quality as usize == i, true);
        }
        set.submenu(tr("Bildrate", "Frame rate"), q);
        set.separator();
        set.item(ID_CAT_HOUSE, tr("Im Katzenhaus wohnen", "Live in the cat house"), c.live_in_cat_house, false);
        set.item(ID_GUESTS, tr("Besuch von anderen Katzen und Tieren", "Visits from other cats and animals"), c.visitors, false);
        let guest_frequency = Menu::new();
        for (i, (de, en)) in [("Selten (etwa alle 3 Stunden)", "Rare (about every 3 hours)"), ("Normal (etwa stündlich)", "Normal (about hourly)"), ("Öfter (etwa alle halbe Stunde)", "Often (about every half hour)")].iter().enumerate() {
            guest_frequency.item(ID_GUEST_FREQ + i as u32, tr(de, en), c.visit_frequency as usize == i, true);
        }
        set.submenu(tr("Häufigkeit der Besuche", "Visit frequency"), guest_frequency);
        set.item(ID_GUEST_NOW, tr("Jetzt Besuch einladen", "Invite a guest now"), false, false);
        set.item(ID_DRAGON, tr("Seltenen Drachenbesuch erlauben", "Allow rare dragon visits"), c.dragon, false);
        let dragon_frequency = Menu::new();
        for (i,(de,en)) in [("Selten", "Rare"), ("Gelegentlich", "Occasional"), ("Etwas öfter", "A little more often")].iter().enumerate() {
            dragon_frequency.item(ID_DRAGON_FREQ+i as u32, tr(de,en), c.dragon_frequency as usize==i, true);
        }
        set.submenu(tr("Drachenbesuche", "Dragon visits"), dragon_frequency);
        set.item(ID_SLIDE, tr("Zufällige Katzen-Rutsche über den Bildschirm", "Random cat slide down the screen"), c.slide, false);
        let slide_frequency = Menu::new();
        for (i, (de, en)) in [("Selten (etwa alle 2 Stunden)", "Rare (about every 2 hours)"), ("Normal (etwa stündlich)", "Normal (about hourly)"), ("Öfter (etwa alle 30 Minuten)", "Often (about every 30 minutes)")].iter().enumerate() {
            slide_frequency.item(ID_SLIDE_FREQ + i as u32, tr(de, en), c.slide_frequency as usize == i, true);
        }
        set.submenu(tr("Häufigkeit der Rutsche", "Slide frequency"), slide_frequency);
        set.item(ID_SLIDE_FULLSCREEN, tr("Rutsche auch über Vollbild-Apps und Spielen (nie bei exklusivem Vollbild)", "Slide also over fullscreen apps and games (never over exclusive fullscreen)"), c.slide_fullscreen, false);
        set.item(ID_PRIMARY, tr("Nur auf dem Hauptmonitor", "Main monitor only"), c.primary_only, false);
        set.item(ID_CAPTURE, tr("In Bildschirmaufnahmen verstecken", "Hide from screenshots and sharing"), c.hide_from_capture, false);
        set.item(ID_HOTKEY, tr("Tastenkürzel Strg+Alt+K", "Shortcut Ctrl+Alt+K"), c.hotkey, false);
        if !self.embedded {
            set.item(ID_AUTOSTART, tr("Mit Windows starten", "Start with Windows"), autostart(), false);
        }
        set.separator();
        let design = Menu::new();
        let current = settings::Settings::load(&settings::path()).design;
        for (i, label) in [tr("Wie Windows", "Like Windows"), tr("Hell", "Light"), tr("Dunkel", "Dark")].iter().enumerate() {
            design.item(ID_DESIGN + i as u32, label, current == i as u32, true);
        }
        set.submenu(tr("Design", "Appearance"), design);
        set.item(ID_OPEN_INI, tr("Einstellungsdatei öffnen", "Open the settings file"), false, false);
        set.item(ID_NEW_CAT, tr("Eine andere Katze …", "A different cat …"), false, false);
        root.submenu(tr("Einstellungen", "Settings"), set);
        let companion_menu = Menu::new();
        if COMPANION_SLOTS.clone().any(|n| !c.companions.contains(&n)) {
            companion_menu.item(ID_COMPANION_ADD, tr("Katze hinzufügen …", "Add a cat …"), false, false);
        }
        for c in &self.companions {
            let pet = Menu::new();
            pet.label(&format!("{} {}", c.cfg.name, doing(c.cat.activity(), c.cat.is_asleep(), c.cat.hidden)));
            let id = ID_COMPANION_FIRST + u32::from(c.slot) * 4;
            pet.item(id, tr("Rufen", "Call"), false, false);
            pet.item(id + 1, tr("Leckerli", "Treat"), false, false);
            let title = if c.cat.hidden { tr("Zeigen", "Show") } else { tr("Verstecken", "Hide") };
            pet.item(id + 2, title, false, false);
            pet.item(id + 3, tr("Entfernen", "Remove"), false, false);
            companion_menu.submenu(&c.cfg.name, pet);
        }
        root.submenu(tr("Weitere Katzen", "Other cats"), companion_menu);
        root.submenu(tr("KI (optional)", "AI (optional)"), self.ki_menu());
        root.separator();
        root.item(ID_QUIT, tr("Katze ausschalten", "Turn the cat off"), false, false);

        let cmd = unsafe {
            let mut pt = POINT::default();
            GetCursorPos(&mut pt);
            SetForegroundWindow(self.ctrl);
            let cmd = TrackPopupMenu(root.0, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, pt.x, pt.y, 0, self.ctrl, std::ptr::null());
            PostMessageW(self.ctrl, WM_NULL, 0, 0);
            DestroyMenu(root.0);
            cmd as u32
        };
        if cmd != 0 {
            self.command(cmd);
        }
    }

    fn ki_menu(&self) -> Menu {
        let m = Menu::new();
        for item in self.ki.menu() {
            match item {
                ki::Item::Check(id, text, on) => m.item(id, &text, on, false),
                ki::Item::Action(id, text, true) => m.item(id, &text, false, false),
                ki::Item::Action(id, text, false) => m.grayed(id, &text),
                ki::Item::Label(text) => m.label(&text),
                ki::Item::Separator => m.separator(),
            }
        }
        m
    }

    fn command(&mut self, id: u32) {
        self.sample_input();
        let input = self.input;
        let mut c = self.cfg.clone();
        match id {
            ID_COMPANION_ADD => {
                if let Some(slot) = COMPANION_SLOTS.clone().find(|n| !c.companions.contains(n)) {
                    c.companions.push(slot);
                    c.companions.sort_unstable();
                    self.apply(c, true);
                }
            }
            id if (ID_COMPANION_FIRST + 8..ID_COMPANION_FIRST + 24).contains(&id) => {
                let slot = ((id - ID_COMPANION_FIRST) / 4) as u8;
                if let Some(other) = self.companions.iter_mut().find(|c| c.slot == slot) {
                    let event = match (id - ID_COMPANION_FIRST) % 4 {
                        0 => Some(Event::Call),
                        1 => Some(Event::Treat),
                        2 => Some(if other.cat.hidden { Event::Show } else { Event::Hide }),
                        _ => None,
                    };
                    if let Some(event) = event {
                        other.cat.event(event, &input);
                    } else {
                        c.companions.retain(|&n| n != slot);
                        self.apply(c, true);
                    }
                }
            }
            ID_FEATHER | ID_LASER | ID_BALL => {
                let kind = [ToyKind::Feather, ToyKind::Laser, ToyKind::Ball][(id - ID_FEATHER) as usize];
                self.house_action(HouseAction::Play(kind));
            }
            ID_MOUSE | ID_BOX => {
                let kind = if id == ID_MOUSE { ToyKind::Mouse } else { ToyKind::Cardbox };
                self.house_action(HouseAction::Play(kind));
            }
            ID_STOP_PLAY => {
                self.cat.event(Event::StopPlay, &input);
            }
            ID_PUSH => {
                c.push_pointer = !c.push_pointer;
                self.apply(c, true);
            }
            ID_TREAT => {
                let ok = if self.handoff.is_some() {
                    self.cat.mood.treat(input.day)
                } else {
                    self.cat.event(Event::Treat, &input) != Reply::NoTreats
                };
                if !ok {
                    self.notify(&self.cfg.name, tr("Für heute gab es genug Leckerli. Morgen wieder!", "That's enough treats for today. More tomorrow!"));
                }
            }
            ID_CALL => {
                self.house_action(HouseAction::Call);
            }
            ID_HIDE => {
                self.house_action(HouseAction::Toggle);
            }
            x if (ID_SIZE..ID_SIZE + SIZE_CHOICES.len() as u32).contains(&x) => {
                c.size = SIZE_CHOICES[(x - ID_SIZE) as usize];
                self.apply(c, true);
            }
            x if (ID_COAT..ID_COAT + COATS.len() as u32).contains(&x) => {
                c.coat = (x - ID_COAT) as usize;
                self.apply(c, true);
            }
            x if (ID_CHARACTER..ID_CHARACTER + Character::ALL.len() as u32).contains(&x) => {
                c.character = Character::ALL[(x - ID_CHARACTER) as usize].name().to_string();
                self.apply(c, true);
            }
            x if (ID_SENS..ID_SENS + 4).contains(&x) => {
                c.sensitivity = SENSITIVITIES[(x - ID_SENS) as usize].to_string();
                self.apply(c, true);
            }
            ID_SOUND_PLAY => {
                c.play_sounds = !c.play_sounds;
                self.apply(c, true);
            }
            ID_SOUND_ALWAYS => {
                c.sounds = !c.sounds;
                self.apply(c, true);
            }
            x if (ID_QUALITY..ID_QUALITY + 3).contains(&x) => {
                c.quality = (x - ID_QUALITY) as u8;
                self.apply(c, true);
            }
            ID_PRIMARY => {
                c.primary_only = !c.primary_only;
                self.apply(c, true);
            }
            ID_CAT_HOUSE => {
                c.live_in_cat_house = !c.live_in_cat_house;
                self.apply(c, true);
            }
            ID_GUESTS => {
                c.visitors = !c.visitors;
                self.apply(c, true);
            }
            x if (ID_GUEST_FREQ..ID_GUEST_FREQ + 3).contains(&x) => {
                c.visit_frequency = (x - ID_GUEST_FREQ) as u8;
                self.apply(c, true);
            }
            ID_GUEST_NOW => {
                self.invite_now = true;
            }
            ID_DRAGON => {
                c.dragon = !c.dragon;
                self.apply(c, true);
            }
            x if (ID_DRAGON_FREQ..ID_DRAGON_FREQ+3).contains(&x) => {
                c.dragon_frequency=(x-ID_DRAGON_FREQ) as u8;
                self.apply(c,true);
            }
            ID_SLIDE => {
                c.slide = !c.slide;
                self.apply(c, true);
            }
            ID_SLIDE_FULLSCREEN => {
                c.slide_fullscreen = !c.slide_fullscreen;
                self.apply(c, true);
            }
            x if (ID_SLIDE_FREQ..ID_SLIDE_FREQ + 3).contains(&x) => {
                c.slide_frequency = (x - ID_SLIDE_FREQ) as u8;
                self.apply(c, true);
            }
            ID_CAPTURE => {
                c.hide_from_capture = !c.hide_from_capture;
                self.apply(c, true);
            }
            ID_HOTKEY => {
                c.hotkey = !c.hotkey;
                self.apply(c, true);
            }
            ID_AUTOSTART => {
                let on = !autostart();
                if !set_autostart(on) {
                    crate::app::message_box(tr("Der Autostart-Eintrag konnte nicht geändert werden.", "The autostart entry could not be changed."), true);
                }
            }
            x if (ID_DESIGN..ID_DESIGN + 3).contains(&x) => {
                // The same `design` key the wallpaper uses; it has to be told to read it again.
                let path = settings::path();
                let mut s = settings::Settings::load(&path);
                s.design = x - ID_DESIGN;
                let _ = s.save(&path);
                crate::install::reload_settings();
                self.theme_stamp = settings::stamp(&path);
                self.refresh_theme();
            }
            ID_OPEN_INI => {
                let _ = self.cfg.save(&self.cfg_path);
                self.cfg_stamp = std::fs::metadata(&self.cfg_path).and_then(|m| m.modified()).ok();
                unsafe { ShellExecuteW(0, wide("open").as_ptr(), wide("notepad.exe").as_ptr(), wide(&format!("\"{}\"", self.cfg_path.display())).as_ptr(), std::ptr::null(), SW_SHOWNORMAL) };
            }
            ID_NEW_CAT => {
                let text = format!(
                    "{} {}",
                    self.cfg.name,
                    tr(
                        "zieht dann zu jemand anderem, mit allem, was sie sich gemerkt hat. Eine neue Katze mit eigenem Charakter kommt.\n\nWirklich?",
                        "moves to someone else then, with everything she remembers. A new cat with her own character arrives.\n\nReally?"
                    )
                );
                let r = unsafe { MessageBoxW(0, wide(&text).as_ptr(), wide(tr("Eine andere Katze", "A different cat")).as_ptr(), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) };
                if r == IDYES {
                    c.seed = new_seed();
                    c.name = config::default_name(c.seed, english());
                    self.ki.forget();
                    self.apply(c, true);
                }
            }
            ID_QUIT => {
                let mut c = self.cfg.clone();
                c.enabled = false;
                self.apply(c, true);
                set_autostart(false);
                self.quit = true;
            }
            x if (ID_KI..ID_KI + 100).contains(&x) => {
                if let Some(new) = self.ki.command(x, &self.cfg) {
                    self.apply(new, true);
                }
            }
            _ => {}
        }
    }

    fn shutdown(&mut self) {
        log("Katze beendet sich");
        if let Some(link) = &self.house_link {
            link.write_request(&Request { tick: house_link::tick(), ..Request::default() });
        }
        self.save_memory();
        if self.tray {
            let d = self.tray_data();
            unsafe { Shell_NotifyIconW(NIM_DELETE, &d) };
            self.tray = false;
        }
        unsafe {
            for h in self.hooks.drain(..) {
                if h != 0 {
                    UnhookWinEvent(h);
                }
            }
            if self.power != 0 {
                UnregisterPowerSettingNotification(self.power);
            }
            if self.hotkey {
                UnregisterHotKey(self.ctrl, HOTKEY_HIDE);
            }
            DestroyIcon(self.icon);
        }
        self.ki.shutdown();
        self.bubble.hide();
        if let Some(d) = self.dragon.as_mut() { d.shutdown(); }
        if let Some(s) = self.slide.as_mut() { s.shutdown(); }
        self.toys.clear();
        self.sprite.hide();
        self.audio = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_days() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2000, 3, 1), 11017);
        assert_eq!(days_from_civil(2026, 12, 3) - days_from_civil(2026, 12, 2), 1);
    }
}
