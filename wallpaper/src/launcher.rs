//! The settings window ("launcher"). It opens when the exe is started without arguments
//! (double-click, Start menu, "Einstellungen …" in the tray menu).
//!
//! Left: what should run, one wallpaper or a playlist, and every wallpaper as a preview
//! picture; one click picks it (or, for a playlist, adds or removes it). Above the pictures the
//! monitors: all the same, one of them, or spanned. Files and folders can be dropped onto the
//! window. Right: tabs for the look (the windmill's options appear when it is chosen), sound,
//! changing wallpapers and the system. "Starten" sets the wallpaper up for the current user
//! (see [`crate::install`]), saves the settings and starts it; while it runs every change is
//! saved and shown at once.

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};

use windmill_core::STYLES;

use crate::desktop;
use crate::i18n::tr;
use crate::install;
use crate::library::{self, Entry, Kind};
use crate::settings::{self, *};
use crate::thumbs::{self, WM_THUMB};
use crate::update;
use crate::win32::*;

const CLASS: &str = "WindmillLauncher";
const TIMER_REFRESH: usize = 1;
const TIMER_APPLY: usize = 2;

const ID_START: u32 = IDOK;
const ID_CLOSE: u32 = IDCANCEL;
const ID_STOP: u32 = 10;
const ID_DEFAULTS: u32 = 11;
const ID_UNINSTALL: u32 = 12;
const ID_FIELD: u32 = 100;
const ID_LIST: u32 = 300;
const ID_MODE_ONE: u32 = 305;
const ID_MODE_PLAYLIST: u32 = 306;
const ID_TARGET: u32 = 330; // 330 all, 331.. monitors, then spanned
const ID_AUTOSTART: u32 = 313;
const ID_LANGUAGE: u32 = 314;
const ID_DESIGN: u32 = 316;
const ID_SEARCH: u32 = 317;
const ID_FILTER: u32 = 318;
const ID_PREVIEW: u32 = 319;
const ID_FAVORITE: u32 = 321;
const ID_MOVE_UP: u32 = 322;
const ID_MOVE_DOWN: u32 = 323;
const ID_MONITOR_MAP: u32 = 324;
const ID_PAGE_DEFAULTS: u32 = 325;
const ID_CAT: u32 = 315;
const ID_TAB: u32 = 302;
const ID_ADD_FILE: u32 = 303;
const ID_ADD_FOLDER: u32 = 304;
const ID_FOLDERS: u32 = 326;
const ID_REMOVE_FOLDER: u32 = 327;
const ID_UPDATE_NOW: u32 = 328;
/// A background update check or download finished (the result is in `Launcher::update_slot`).
const WM_UPDATE_DONE: u32 = WM_APP + 6;
const ID_SOUND: u32 = 310;
const ID_SCHEDULE: u32 = 312;
const ID_OTHER: u32 = 320;
// Context menu of the library list (categories).
const ID_CAT_NEW: u32 = 6000;
const ID_CAT_REMOVE: u32 = 6001;
const ID_CAT_RENAME: u32 = 6002;
const ID_CAT_DELETE: u32 = 6003;
const ID_CAT_PLAY: u32 = 6004;
const ID_CAT_TOGGLE: u32 = 6100; // + category index
const ID_CAT_RENAME_AT: u32 = 6400; // + category index
const ID_CAT_DELETE_AT: u32 = 6700; // + category index
/// More categories are not offered (the menu ids above leave room for this many).
const MAX_CATEGORIES: usize = 250;
const WM_CONTEXTMENU: u32 = 0x007B;
const LVM_GETITEMRECT: u32 = 0x100E;
const LVM_GETGROUPRECT: u32 = 0x1062;
const LVM_GETFOCUSEDGROUP: u32 = 0x105D;
const LVNI_FOCUSED: u32 = 0x1;
const LVGGR_HEADER: i32 = 1;

// Layout in 96-dpi pixels (scaled to the system DPI).
const WIDTH: i32 = 920;
const HEIGHT: i32 = 670;
const LIST_X: i32 = 20;
const LIST_Y: i32 = 210;
const LIST_W: i32 = 470;
const LIST_H: i32 = 332;
const TAB_X: i32 = 508;
const TAB_Y: i32 = 84;
const TAB_W: i32 = WIDTH - 20 - TAB_X;
const TAB_H: i32 = 492;
const PAGE_X: i32 = TAB_X + 14;
const PAGE_Y: i32 = TAB_Y + 38;
const ROW_H: i32 = 30;
const LABEL_W: i32 = 150;

// ---- the windmill's fields ----------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Field {
    Style,
    Points,
    Speed,
    Direction,
    Start,
    Trail,
    Glow,
    Fps,
    Reseed,
    StyleCycle,
    ProgressFrom,
}

const FIELDS: [Field; 11] =
    [Field::Style, Field::Points, Field::Speed, Field::Direction, Field::Start, Field::Trail, Field::Glow, Field::Fps, Field::Reseed, Field::StyleCycle, Field::ProgressFrom];

impl Field {
    fn label(self) -> &'static str {
        match self {
            Field::Style => tr("Stil", "Style"),
            Field::Points => tr("Punkte", "Points"),
            Field::Speed => tr("Tempo", "Speed"),
            Field::Direction => tr("Richtung", "Direction"),
            Field::Start => tr("Startlinie", "Start line"),
            Field::Trail => tr("Spur", "Trail"),
            Field::Glow => tr("Leuchtkraft", "Glow"),
            Field::Fps => tr("Bildrate", "Frame rate"),
            Field::Reseed => tr("Neue Punkte", "New points"),
            Field::StyleCycle => tr("Stilwechsel", "Style change"),
            Field::ProgressFrom => tr("Fortschritt ab", "Progress from"),
        }
    }

    fn get(self, s: &Settings) -> f64 {
        match self {
            Field::Style => s.style as f64,
            Field::Points => s.points as f64,
            Field::Speed => s.speed,
            Field::Direction => s.clockwise as u8 as f64,
            Field::Start => s.start as f64,
            Field::Trail => s.trail,
            Field::Glow => s.glow as f64,
            Field::Fps => s.fps as f64,
            Field::Reseed => s.reseed_minutes as f64,
            Field::StyleCycle => s.style_minutes as f64,
            Field::ProgressFrom => s.progress_from_boot as u8 as f64,
        }
    }

    fn set(self, s: &mut Settings, v: f64) {
        match self {
            Field::Style => s.style = v as usize,
            Field::Points => s.points = v as usize,
            Field::Speed => s.speed = v,
            Field::Direction => s.clockwise = v != 0.0,
            Field::Start => s.start = v as u32,
            Field::Trail => s.trail = v,
            Field::Glow => s.glow = v as f32,
            Field::Fps => s.fps = v as u32,
            Field::Reseed => s.reseed_minutes = v as u32,
            Field::StyleCycle => s.style_minutes = v as u32,
            Field::ProgressFrom => s.progress_from_boot = v != 0.0,
        }
    }

    fn text(self, v: f64, refresh: u32) -> String {
        match self {
            Field::Style => {
                let st = &STYLES[(v as usize).min(STYLES.len() - 1)];
                if st.experimental {
                    format!("{} ({})", st.name, tr("experimentell", "experimental"))
                } else {
                    st.name.to_string()
                }
            }
            Field::Points => format!("{v:.0}"),
            Field::Speed => format!("{} °/s", number(v)),
            Field::Direction => if v != 0.0 { tr("Im Uhrzeigersinn", "Clockwise") } else { tr("Gegen den Uhrzeigersinn", "Counterclockwise") }.into(),
            Field::Start => [tr("Ausgewogen (Beweis)", "Balanced (proof)"), tr("Zufällig", "Random"), tr("Hüllenkante", "Hull edge")][(v as usize).min(2)].into(),
            Field::Trail => {
                if v == 0.0 {
                    tr("Aus", "Off").into()
                } else {
                    format!("{} s", number(v))
                }
            }
            Field::Glow => format!("{:.0} %", v * 100.0),
            Field::Fps => {
                if v == 0.0 {
                    format!("{} ({refresh} Hz)", tr("Wie der Monitor", "Like the monitor"))
                } else {
                    format!("{v:.0} {}", tr("Bilder/s", "fps"))
                }
            }
            Field::Reseed | Field::StyleCycle => minutes(v as u32),
            Field::ProgressFrom => if v != 0.0 { tr("Windows-Start", "Windows start") } else { tr("Start der Windmühle", "Wallpaper start") }.into(),
        }
    }

    fn values(self) -> Vec<f64> {
        match self {
            Field::Style => (0..STYLES.len()).map(|i| i as f64).collect(),
            Field::Points => POINT_CHOICES.iter().map(|&n| n as f64).collect(),
            Field::Speed => SPEED_CHOICES.to_vec(),
            Field::Direction => vec![1.0, 0.0],
            Field::Start => vec![0.0, 1.0, 2.0],
            Field::Trail => TRAIL_CHOICES.to_vec(),
            Field::Glow => GLOW_CHOICES.iter().map(|&g| g as f64).collect(),
            Field::Fps => FPS_CHOICES.iter().map(|&f| f as f64).collect(),
            Field::Reseed => RESEED_CHOICES.iter().map(|&m| m as f64).collect(),
            Field::StyleCycle => STYLE_CYCLE_CHOICES.iter().map(|&m| m as f64).collect(),
            Field::ProgressFrom => vec![0.0, 1.0],
        }
    }
}

const VOLUMES: [u32; 10] = [10, 20, 30, 40, 50, 60, 70, 80, 90, 100];
const PLAYLIST_MINUTES: [u32; 7] = [1, 5, 10, 15, 30, 60, 180];
const FADES: [f32; 5] = [0.0, 0.5, 1.0, 2.0, 3.0];

// ---- window procedure: only queues commands --------------------------------------------------

enum Msg {
    Command(u32),
    ComboChanged(u32),
    ListChanged { item: i32, new: u32, old: u32 },
    /// A click on a picture (item index).
    Clicked(i32),
    Edited,
    Tab,
    Thumb(usize),
    /// An update check or download finished.
    Update,
    Dropped(Vec<PathBuf>),
    Timer(usize),
    Theme,
    Search,
    /// Right click or the context-menu key on the list: screen position, -1/-1 from the keyboard.
    ContextMenu { x: i32, y: i32 },
    /// A picture is being dragged out of the list (item index); the mouse is captured.
    DragStart(i32),
    DragMove,
    /// The drag ended: dropped (true) or cancelled.
    DragEnd(bool),
}

thread_local! {
    static QUEUE: RefCell<Vec<Msg>> = const { RefCell::new(Vec::new()) };
    /// Programmatic population must not look like a user edit.
    static SUPPRESS_COMMANDS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// Static texts drawn in gray (hints).
static GRAY: Mutex<Vec<isize>> = Mutex::new(Vec::new());
static STATUS: AtomicIsize = AtomicIsize::new(0);
/// The library list (to know whose context menu was asked for).
static LIST_HWND: AtomicIsize = AtomicIsize::new(0);
static RUNNING: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// The list is being filled or selected by code: its change notifications are not clicks.
    static FILLING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// A picture is being dragged (the main window holds the mouse capture).
    static DRAGGING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The drop would do something here (else the "no" cursor is shown).
    static DRAG_OK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The list shows tick boxes: a playlist is being put together.
    static PLAYLIST_MODE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn gray(h: HWND) {
    if let Ok(mut g) = GRAY.lock() {
        g.push(h);
    }
}

fn push(m: Msg) {
    QUEUE.with(|q| q.borrow_mut().push(m));
}

/// The texts of a list box, one per row.
unsafe fn list_texts(h: HWND) -> Vec<String> {
    let n = SendMessageW(h, LB_GETCOUNT, 0, 0).max(0) as usize;
    (0..n).filter_map(|i| list_text(h, i)).collect()
}

unsafe fn list_text(h: HWND, i: usize) -> Option<String> {
    let len = SendMessageW(h, LB_GETTEXTLEN, i, 0);
    if len < 0 {
        return None;
    }
    let mut buf = vec![0u16; len as usize + 1];
    SendMessageW(h, LB_GETTEXT, i, buf.as_mut_ptr() as LPARAM);
    Some(from_wide(&buf[..len as usize]))
}

pub(crate) fn tab_labels() -> [&'static str; 4] {
    [tr("Darstellung", "Look"), tr("Ton", "Sound"), tr("Wechsel", "Changing"), "System"]
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        crate::launcher_colors::DRAW_ITEM if lp != 0 => {
            crate::launcher_colors::draw_combo(&*(lp as *const crate::launcher_colors::DrawItem)) as LRESULT
        }
        crate::launcher_colors::MEASURE_ITEM if lp != 0 => {
            let dc = GetDC(hwnd);
            let dpi = GetDeviceCaps(dc, LOGPIXELSX).max(96) as u32;
            ReleaseDC(hwnd, dc);
            crate::launcher_colors::measure_combo(&mut *(lp as *mut crate::launcher_colors::MeasureItem), dpi) as LRESULT
        }
        WM_MOUSEMOVE if DRAGGING.get() => {
            // Escape cancels (its key message goes to the list, not to this window).
            if GetAsyncKeyState(0x1B) < 0 { push(Msg::DragEnd(false)); } else { push(Msg::DragMove); }
            0
        }
        WM_LBUTTONUP if DRAGGING.get() => {
            push(Msg::DragEnd(true));
            0
        }
        WM_CAPTURECHANGED if DRAGGING.get() && lp as HWND != hwnd => {
            push(Msg::DragEnd(false));
            0
        }
        WM_SETCURSOR if DRAGGING.get() => {
            SetCursor(LoadCursorW(0, if DRAG_OK.get() { 32512 } else { 32648 } as *const u16));
            1
        }
        WM_COMMAND => {
            if SUPPRESS_COMMANDS.get() { return 0; }
            // Escape (IsDialogMessage) while dragging only cancels the drag.
            if DRAGGING.get() && (wp & 0xFFFF) as u32 == IDCANCEL {
                push(Msg::DragEnd(false));
                return 0;
            }
            // Buttons (and Enter/Esc via IsDialogMessage) send notification code 0.
            let (id, code) = ((wp & 0xFFFF) as u32, (wp >> 16) & 0xFFFF);
            if code == 0 {
                push(Msg::Command(id));
            } else if code == CBN_SELCHANGE {
                push(Msg::ComboChanged(id));
            } else if code == EN_CHANGE {
                push(if id == ID_SEARCH { Msg::Search } else { Msg::Edited });
            }
            0
        }
        WM_NOTIFY => {
            let hdr = &*(lp as *const NMHDR);
            if hdr.idFrom == ID_LIST as usize {
                match hdr.code {
                    NM_CUSTOMDRAW => return draw_list_item(&*(lp as *const NMLVCUSTOMDRAW)),
                    // The list would toggle a tick on its own on a click on the box and on any
                    // double-click. A click anywhere on a picture does it instead (Msg::Clicked),
                    // so only the space bar is left to the list.
                    LVN_ITEMCHANGING if !FILLING.get() => {
                        let nm = &*(lp as *const NMLISTVIEW);
                        if nm.uChanged & 0x8 != 0 && (nm.uNewState ^ nm.uOldState) & LVIS_STATEIMAGEMASK != 0 && GetKeyState(VK_SPACE) >= 0 {
                            return 1;
                        }
                    }
                    LVN_BEGINDRAG if !FILLING.get() && !DRAGGING.get() => {
                        let nm = &*(lp as *const NMLISTVIEW);
                        if nm.iItem >= 0 {
                            DRAGGING.set(true);
                            DRAG_OK.set(false);
                            SetCapture(hwnd);
                            push(Msg::DragStart(nm.iItem));
                        }
                    }
                    NM_CLICK => {
                        let nm = &*(lp as *const NMLISTVIEW);
                        if nm.iItem >= 0 {
                            push(Msg::Clicked(nm.iItem));
                        }
                    }
                    _ => {}
                }
            }
            // Changes made by code (FILLING) are not the user's: queued, they would only be seen
            // after the code is done, and select_current would answer them forever.
            if hdr.code == LVN_ITEMCHANGED && hdr.idFrom == ID_LIST as usize && !FILLING.get() {
                let nm = &*(lp as *const NMLISTVIEW);
                if nm.uChanged & 0x8 != 0 {
                    push(Msg::ListChanged { item: nm.iItem, new: nm.uNewState, old: nm.uOldState });
                }
            } else if hdr.code == TCN_SELCHANGE {
                push(Msg::Tab);
            }
            0
        }
        WM_CONTEXTMENU if wp as HWND == LIST_HWND.load(Ordering::Relaxed) && wp != 0 => {
            push(Msg::ContextMenu { x: (lp & 0xFFFF) as u16 as i16 as i32, y: ((lp >> 16) & 0xFFFF) as u16 as i16 as i32 });
            0
        }
        WM_THUMB => {
            push(Msg::Thumb(wp));
            0
        }
        WM_UPDATE_DONE => {
            push(Msg::Update);
            0
        }
        WM_DROPFILES => {
            let drop = wp as HANDLE;
            let n = DragQueryFileW(drop, 0xFFFF_FFFF, std::ptr::null_mut(), 0);
            let mut files = Vec::new();
            for i in 0..n {
                let mut buf = [0u16; 1024];
                let len = DragQueryFileW(drop, i, buf.as_mut_ptr(), buf.len() as u32);
                files.push(PathBuf::from(from_wide(&buf[..len as usize])));
            }
            DragFinish(drop);
            push(Msg::Dropped(files));
            0
        }
        WM_TIMER => {
            push(Msg::Timer(wp));
            0
        }
        WM_ERASEBKGND if crate::theme::dark(false) => {
            let mut rect = RECT::default();
            GetClientRect(hwnd, &mut rect);
            FillRect(wp as HDC, &rect, crate::theme::brush(false));
            1
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_CTLCOLORBTN if crate::theme::dark(false) => {
            crate::theme::control_color(wp as HDC, msg != WM_CTLCOLORBTN)
        }
        WM_CTLCOLORSTATIC if crate::theme::dark(false) => {
            crate::theme::control_color(wp as HDC, false)
        }
        WM_CTLCOLORSTATIC => {
            let hdc = wp as HDC;
            SetBkColor(hdc, GetSysColor(COLOR_WINDOW));
            if GRAY.lock().is_ok_and(|g| g.contains(&lp)) {
                SetTextColor(hdc, GetSysColor(COLOR_GRAYTEXT));
            } else if lp == STATUS.load(Ordering::Relaxed) && RUNNING.load(Ordering::Relaxed) {
                SetTextColor(hdc, 0x0050_8A1E); // green (COLORREF is 0x00BBGGRR)
            }
            GetSysColorBrush(COLOR_WINDOW)
        }
        WM_SETTINGCHANGE => {
            push(Msg::Theme);
            0
        }
        WM_CLOSE => {
            // Through the queue: a change still waiting to be applied is saved first.
            push(Msg::Command(ID_CLOSE));
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

const MONITOR_MAP_CLASS: &str = "WindmillMonitorMap";
const MAP_MONITOR_BASE: u32 = 5000;
static MONITOR_MAP_OWNER: AtomicIsize = AtomicIsize::new(0);

/// Fit actual virtual-screen coordinates, including negative origins, without overlapping buttons.
fn monitor_layout(rects: &[RECT], width: i32, height: i32) -> Option<Vec<RECT>> {
    if rects.is_empty() || width <= 0 || height <= 0 { return None; }
    let left = rects.iter().map(|r| r.left as i64).min()?;
    let top = rects.iter().map(|r| r.top as i64).min()?;
    let right = rects.iter().map(|r| r.right as i64).max()?;
    let bottom = rects.iter().map(|r| r.bottom as i64).max()?;
    if right <= left || bottom <= top { return None; }
    let scale = (width as f64 / (right - left) as f64).min(height as f64 / (bottom - top) as f64);
    let out: Vec<RECT> = rects.iter().map(|r| RECT {
        left: ((r.left as i64 - left) as f64 * scale).round() as i32,
        top: ((r.top as i64 - top) as f64 * scale).round() as i32,
        right: ((r.right as i64 - left) as f64 * scale).round() as i32 - 3,
        bottom: ((r.bottom as i64 - top) as f64 * scale).round() as i32 - 3,
    }).collect();
    if out.iter().any(|r| r.width() < 80 || r.height() < 35) { return None; }
    for (i, a) in out.iter().enumerate() {
        if out[i + 1..].iter().any(|b| a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom) { return None; }
    }
    Some(out)
}

unsafe extern "system" fn monitor_map_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND => {
            let id = (wp & 0xffff) as u32;
            if id == IDCANCEL { DestroyWindow(hwnd); return 0; }
            if (MAP_MONITOR_BASE..MAP_MONITOR_BASE + 16).contains(&id) {
                let owner = MONITOR_MAP_OWNER.load(Ordering::Relaxed);
                if owner != 0 { PostMessageW(owner, WM_COMMAND, (ID_TARGET + 1 + id - MAP_MONITOR_BASE) as usize, 0); }
                DestroyWindow(hwnd);
                return 0;
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_CLOSE => { DestroyWindow(hwnd); 0 }
        WM_KEYDOWN if wp == 0x1b => { DestroyWindow(hwnd); 0 }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe fn open_monitor_map(owner: HWND, expected: &[Vec<u16>], scale: f32) {
    let monitors = desktop::monitors();
    if monitors.len() > 16 || monitors.iter().map(|m| &m.device).ne(expected.iter()) {
        message_box(owner, tr("Die Monitore haben sich geändert. Bitte öffne die Einstellungen erneut.", "The monitors changed. Please reopen settings."), MB_OK | MB_ICONINFORMATION);
        return;
    }
    let old = FindWindowW(wide(MONITOR_MAP_CLASS).as_ptr(), std::ptr::null());
    if old != 0 { DestroyWindow(old); }
    static REGISTER: std::sync::Once = std::sync::Once::new();
    REGISTER.call_once(|| {
        let class = wide(MONITOR_MAP_CLASS);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32, style: 0, lpfnWndProc: Some(monitor_map_proc),
            cbClsExtra: 0, cbWndExtra: 0, hInstance: GetModuleHandleW(std::ptr::null()), hIcon: 0,
            hCursor: LoadCursorW(0, 32512 as *const u16), hbrBackground: GetSysColorBrush(COLOR_WINDOW),
            lpszMenuName: std::ptr::null(), lpszClassName: class.as_ptr(), hIconSm: 0,
        };
        RegisterClassExW(&wc);
    });
    let px = |n: i32| (n as f32 * scale).round() as i32;
    let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU;
    let mut bounds = RECT { left: 0, top: 0, right: px(560), bottom: px(360) };
    AdjustWindowRectEx(&mut bounds, style, 0, 0);
    let hwnd = CreateWindowExW(0, wide(MONITOR_MAP_CLASS).as_ptr(), wide(tr("Monitore wählen", "Choose monitor")).as_ptr(), style,
        CW_USEDEFAULT, CW_USEDEFAULT, bounds.width(), bounds.height(), owner, 0, GetModuleHandleW(std::ptr::null()), std::ptr::null_mut());
    if hwnd == 0 { return; }
    MONITOR_MAP_OWNER.store(owner, Ordering::Relaxed);
    let rects: Vec<RECT> = monitors.iter().map(|m| m.rect).collect();
    let layout = monitor_layout(&rects, 520, 285);
    let caption = if layout.is_some() { tr("Monitor für einen eigenen Hintergrund auswählen:", "Choose a monitor for its own wallpaper:") }
        else { tr("Anordnung zu klein oder überlappend; Monitor aus der Liste wählen:", "Layout too small or overlapping; choose a monitor from the list:") };
    let inst = GetModuleHandleW(std::ptr::null());
    CreateWindowExW(0, wide("STATIC").as_ptr(), wide(caption).as_ptr(), WS_CHILD | WS_VISIBLE | SS_LEFT, px(20), px(12), px(520), px(32), hwnd, 0, inst, std::ptr::null_mut());
    for (i, _) in monitors.iter().enumerate() {
        let r = layout.as_ref().map(|v| v[i]).unwrap_or_else(|| {
            let col = i / 8; let row = i % 8;
            RECT { left: col as i32 * 260, top: row as i32 * 35, right: col as i32 * 260 + 250, bottom: row as i32 * 35 + 31 }
        });
        let label = format!("{} {}", tr("Monitor", "Monitor"), i + 1);
        CreateWindowExW(0, wide("BUTTON").as_ptr(), wide(&label).as_ptr(), WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON,
            px(20 + r.left), px(55 + r.top), px(r.width()), px(r.height()), hwnd, (MAP_MONITOR_BASE + i as u32) as HMENU, inst, std::ptr::null_mut());
    }
    crate::theme::title_bar(hwnd);
    ShowWindow(hwnd, SW_SHOWNORMAL);
}

fn move_playlist(items: &mut [String], value: &str, delta: i32) -> bool {
    let Some(index) = items.iter().position(|v| v.eq_ignore_ascii_case(value)) else { return false };
    let next = index as i64 + i64::from(delta);
    if !(0..items.len() as i64).contains(&next) { return false; }
    items.swap(index, next as usize);
    true
}

fn matches_filter(entry: &Entry, query: &str, kind: usize, favorites: &[String]) -> bool {
    let matches_kind = match kind {
        1 => entry.kind == Kind::Simulation,
        2 => entry.kind == Kind::Shader,
        3 => entry.kind == Kind::Video,
        4 => entry.kind == Kind::Image,
        5 => entry.kind == Kind::Gif,
        6 => entry.kind == Kind::Folder,
        7 => favorites.iter().any(|f| f.eq_ignore_ascii_case(&entry.value)),
        _ => true,
    };
    matches_kind && (query.is_empty() || entry.title.to_lowercase().contains(query) || entry.value.to_lowercase().contains(query))
}

// ---- the launcher -----------------------------------------------------------------------------

#[derive(Default)]
struct Controls {
    // Windmill tab.
    combos: Vec<(Field, HWND, Vec<f64>)>,
    show_progress: HWND,
    // Parkour runner rows (Look tab).
    parkour_speed: HWND,
    parkour_theme: HWND,
    parkour_seed: HWND,
    // Sound tab.
    sound: HWND,
    volume: HWND,
    instrument: HWND,
    only_free: HWND,
    only_focus: HWND,
    sound_yield: HWND,
    // Playlist row (left, above the pictures).
    playlist_minutes: HWND,
    shuffle: HWND,
    // Changing tab.
    fade: HWND,
    schedule: HWND,
    sched_time: [HWND; 2],
    sched_entry: [HWND; 2],
    /// The added folders, one row each (a list box).
    folders: HWND,
    remove_folder: HWND,
    // Look tab.
    fit: HWND,
    // System tab.
    battery: HWND,
    pause_covered: HWND,
    pause_remote: HWND,
    programs: HWND,
    static_native: HWND,
    mouse: HWND,
    hotkeys: HWND,
    language: HWND,
    design: HWND,
    updates: HWND,
    update_auto: HWND,
    update_previews: HWND,
    autostart: HWND,
    /// The desktop cat (her own process): on and off at once, not with "Apply".
    cat: HWND,
    cat_seen: Option<bool>,
}

/// The list draws its items itself; afterwards the picked one (or, for a playlist, every ticked
/// one) gets a frame in the system's highlight colour, plain to see wherever the focus is.
unsafe fn draw_list_item(cd: &NMLVCUSTOMDRAW) -> LRESULT {
    let cd = &cd.nmcd;
    match cd.dwDrawStage {
        CDDS_PREPAINT => CDRF_NOTIFYITEMDRAW,
        // A group header (not a picture): only its text must stay readable on the dark list.
        CDDS_ITEMPREPAINT if (*(cd as *const NMCUSTOMDRAW as *const NMLVCUSTOMDRAW)).dwItemType == LVCDI_GROUP => {
            if crate::theme::dark(false) {
                SetTextColor(cd.hdc, crate::theme::TEXT);
                CDRF_NEWFONT
            } else {
                0
            }
        }
        CDDS_ITEMPREPAINT => CDRF_NOTIFYPOSTPAINT,
        CDDS_ITEMPOSTPAINT => {
            let state = SendMessageW(cd.hdr.hwndFrom, LVM_GETITEMSTATE, cd.dwItemSpec, (LVIS_SELECTED | LVIS_STATEIMAGEMASK) as LPARAM) as u32;
            let marked = if PLAYLIST_MODE.get() { (state & LVIS_STATEIMAGEMASK) >> 12 == 2 } else { state & LVIS_SELECTED != 0 };
            if marked {
                let r = cd.rc;
                let t = 4;
                let brush = GetSysColorBrush(COLOR_HIGHLIGHT);
                for side in [
                    RECT { left: r.left, top: r.top, right: r.right, bottom: r.top + t },
                    RECT { left: r.left, top: r.bottom - t, right: r.right, bottom: r.bottom },
                    RECT { left: r.left, top: r.top, right: r.left + t, bottom: r.bottom },
                    RECT { left: r.right - t, top: r.top, right: r.right, bottom: r.bottom },
                ] {
                    FillRect(cd.hdc, &side, brush);
                }
            }
            0
        }
        _ => 0,
    }
}

/// Where the update button stands.
#[derive(Clone, Debug, PartialEq)]
enum UpdateState {
    Idle,
    Checking,
    Current,
    Found(update::UpdateInfo),
    Failed(String),
    Downloading(String),
}

/// What a helper thread hands back.
enum UpdateDone {
    Checked(update::Checked),
    Downloaded(Result<PathBuf, String>),
}

/// The button's and the status line's text for a state.
fn update_texts(state: &UpdateState) -> (String, String, bool) {
    match state {
        UpdateState::Idle => (tr("Jetzt nach Updates sehen", "Look for updates now").into(), format!("{} {}", tr("Installiert:", "Installed:"), install::VERSION), true),
        UpdateState::Checking => (tr("Jetzt nach Updates sehen", "Look for updates now").into(), tr("Frage GitHub …", "Asking GitHub …").into(), false),
        UpdateState::Current => (tr("Jetzt nach Updates sehen", "Look for updates now").into(), format!("{} ({})", tr("Das ist die neueste Version", "This is the latest version"), install::VERSION), true),
        UpdateState::Found(info) => (format!("{} {} …", tr("Installieren:", "Install:"), info.version), format!("{} {} → {}", tr("Neue Version:", "New version:"), install::VERSION, info.version), true),
        UpdateState::Failed(e) => (tr("Nochmal versuchen", "Try again").into(), format!("{} {e}", tr("Ging nicht:", "Did not work:")), true),
        UpdateState::Downloading(v) => (format!("{} {} …", tr("Installieren:", "Install:"), v), tr("Wird geladen und geprüft …", "Downloading and checking …").into(), false),
    }
}

struct Launcher {
    hwnd: HWND,
    hinst: HINSTANCE,
    scale: f32,
    font: isize,
    refresh: u32,
    /// Settings as last loaded or saved; the fields not shown (seed) come from here.
    settings: Settings,
    theme_stamp: Option<std::time::SystemTime>,
    dirty: bool,
    /// "Look for updates now" / "Install version X …" and the line next to it.
    update_button: HWND,
    update_status: HWND,
    update_state: UpdateState,
    update_slot: Arc<Mutex<Option<UpdateDone>>>,
    entries: Vec<Entry>,
    visible: Vec<usize>,
    search: HWND,
    filter: HWND,
    list: HWND,
    /// Folded-in groups (keys of `library::group_of`), as last read from the list.
    collapsed: Vec<String>,
    /// The user's categories (working copy; saved with the other settings).
    categories: Vec<Category>,
    /// A picture dragged from the list: the entry and the category header (group id) lit up.
    drag: Option<(usize, Option<i32>)>,
    /// The groups now in the list: key and id.
    groups: Vec<(String, i32)>,
    /// A search text is entered: the groups were opened for it, their state is not the user's.
    group_search: bool,
    images: isize,
    thumbs: thumbs::Shared,
    monitors: usize,
    monitor_devices: Vec<Vec<u16>>,
    /// Monitors: 0 the same everywhere, 1 each its own, 2 spanned.
    mode: u32,
    /// The monitor a click picks for while each has its own.
    target: usize,
    /// "One wallpaper" / "Playlist" and the monitor buttons (all, each monitor, spanned).
    mode_buttons: [HWND; 2],
    target_buttons: Vec<HWND>,
    monitor_map: HWND,
    /// Interval and shuffle, shown instead of the monitor buttons for a playlist.
    playlist_row: Vec<HWND>,
    /// What a click on a picture does.
    list_hint: HWND,
    /// The chosen wallpaper of each monitor (one entry unless "each its own").
    picks: Vec<String>,
    /// Ticked entries: the playlist.
    playlist: Vec<String>,
    favorites: Vec<String>,
    favorite: HWND,
    move_buttons: [HWND; 2],
    last_preview: Option<String>,
    playlist_mode: bool,
    /// The windmill's rows on the look tab, and the note shown instead when it is not chosen.
    windmill_rows: Vec<HWND>,
    windmill_note: HWND,
    parkour_rows: Vec<HWND>,
    tab: HWND,
    tab_index: usize,
    /// The running wallpaper is another (older) program than this one: "Übernehmen" updates it.
    outdated: bool,
    pages: [Vec<HWND>; 4],
    c: Controls,
    status: HWND,
    hint: HWND,
    start: HWND,
    stop: HWND,
    uninstall: HWND,
    note: Option<&'static str>,
}

pub fn run() {
    unsafe {
        // One window per settings file (a test with WINDMILL_INI gets its own).
        let existing = if std::env::var_os("WINDMILL_INI").is_some() { 0 } else { FindWindowW(wide(CLASS).as_ptr(), std::ptr::null()) };
        if existing != 0 {
            ShowWindow(existing, SW_RESTORE);
            SetForegroundWindow(existing);
            return;
        }
        choose_language_on_first_run();
        SetProcessDPIAware();
        CoInitializeEx(std::ptr::null_mut(), 0x2);
        let icc = INITCOMMONCONTROLSEX { dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_STANDARD_CLASSES | ICC_LISTVIEW_CLASSES | ICC_TAB_CLASSES };
        InitCommonControlsEx(&icc);
        SUPPRESS_COMMANDS.set(true);
        let created = Launcher::create();
        SUPPRESS_COMMANDS.set(false);
        let Some(mut l) = created else {
            message_box(0, tr("Das Einstellungsfenster konnte nicht geöffnet werden.", "The settings window could not be opened."), MB_OK | MB_ICONERROR);
            return;
        };
        l.update_check_on_open();
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, 0, 0, 0) > 0 {
            let map = FindWindowW(wide(MONITOR_MAP_CLASS).as_ptr(), std::ptr::null());
            if (map == 0 || IsDialogMessageW(map, &mut msg) == 0) && IsDialogMessageW(l.hwnd, &mut msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            for m in QUEUE.with(|q| std::mem::take(&mut *q.borrow_mut())) {
                l.handle(m);
            }
            crate::launcher_preview::pump();
        }
        crate::launcher_preview::close();
        ImageList_Destroy(l.images);
    }
}

/// The language setting for the answer to the first-run question: Yes = German, No = English.
fn language_for_answer(yes: bool) -> u32 {
    if yes {
        1
    } else {
        2
    }
}

/// Fresh install (not installed yet, no settings file): ask once for German or English, with
/// the Windows display language preselected, save the choice as the language setting and use
/// it for everything that follows. When updating, the saved language is kept without asking.
fn choose_language_on_first_run() {
    if std::env::var_os("WINDMILL_INI").is_some() || install::is_installed() || settings::path().exists() {
        return;
    }
    let preselected_german = crate::i18n::system_setting() == 1;
    let flags = MB_YESNO | MB_ICONQUESTION | if preselected_german { 0 } else { MB_DEFBUTTON2 };
    let yes = message_box(
        0,
        "Welche Sprache soll die Windmühle verwenden?
Which language should the wallpaper use?

Ja / Yes  =  Deutsch
Nein / No  =  English",
        flags,
    ) == IDYES;
    let language = language_for_answer(yes);
    crate::i18n::set_language(language);
    let _ = Settings { language, ..Settings::default() }.save(&settings::path());
}

/// `Windmuehle.exe --deinstallieren`, the uninstall command of "Apps & Features".
pub fn uninstall_interactive() {
    if confirm_uninstall(0) {
        install::uninstall();
        message_box(0, tr("Die Windmühle wurde entfernt.", "The wallpaper was removed."), MB_OK | MB_ICONINFORMATION);
    }
}

fn confirm_uninstall(owner: HWND) -> bool {
    message_box(
        owner,
        tr(
            "Windmühle entfernen?\n\nDas Hintergrundbild wird beendet. Autostart, Startmenü-Eintrag, Einstellungen und das Programm werden gelöscht.",
            "Remove the wallpaper?\n\nIt is stopped. Autostart, Start menu entry, settings and the program are deleted.",
        ),
        MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
    ) == IDYES
}

/// What the context menu of the library list was asked on.
enum CtxTarget {
    /// A picture (index into `entries`).
    Entry(usize),
    /// The header of a user category (index into the categories).
    Header(usize),
    /// The header of an automatic group.
    AutoHeader,
    Empty,
}

const INPUT_CLASS: &str = "WindmillInputBox";

#[derive(Default)]
struct InputState {
    done: bool,
    result: Option<String>,
    edit: HWND,
}

thread_local! {
    static INPUT: RefCell<InputState> = RefCell::new(InputState::default());
}

unsafe extern "system" fn input_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND => {
            let (id, code) = ((wp & 0xFFFF) as u32, (wp >> 16) & 0xFFFF);
            if code == 0 && id == IDOK {
                let edit = INPUT.with(|s| s.borrow().edit);
                let mut buf = [0u16; 256];
                let n = GetWindowTextW(edit, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
                INPUT.with(|s| {
                    let mut s = s.borrow_mut();
                    s.result = Some(from_wide(&buf[..n]));
                    s.done = true;
                });
            } else if code == 0 && id == IDCANCEL {
                INPUT.with(|s| s.borrow_mut().done = true);
            }
            0
        }
        WM_CLOSE => {
            INPUT.with(|s| s.borrow_mut().done = true);
            0
        }
        WM_ERASEBKGND if crate::theme::dark(false) => {
            let mut rect = RECT::default();
            GetClientRect(hwnd, &mut rect);
            FillRect(wp as HDC, &rect, crate::theme::brush(false));
            1
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_CTLCOLORBTN | WM_CTLCOLORSTATIC if crate::theme::dark(false) => {
            crate::theme::control_color(wp as HDC, msg == WM_CTLCOLOREDIT)
        }
        WM_CTLCOLORSTATIC => {
            SetBkColor(wp as HDC, GetSysColor(COLOR_WINDOW));
            GetSysColorBrush(COLOR_WINDOW)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn message_box(owner: HWND, text: &str, flags: u32) -> i32 {
    unsafe { MessageBoxW(owner, wide(text).as_ptr(), wide("Windmühle").as_ptr(), flags) }
}

impl Launcher {
    unsafe fn create() -> Option<Self> {
        let hinst = GetModuleHandleW(std::ptr::null());
        let class = wide(CLASS);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(window_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: desktop::make_icon(32),
            hCursor: LoadCursorW(0, 32512 as *const u16),
            hbrBackground: GetSysColorBrush(COLOR_WINDOW),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class.as_ptr(),
            hIconSm: desktop::make_icon(16),
        };
        RegisterClassExW(&wc);

        let screen = GetDC(0);
        let dpi = GetDeviceCaps(screen, LOGPIXELSX).max(96);
        ReleaseDC(0, screen);
        let scale = dpi as f32 / 96.0;
        let px = |v: i32| (v as f32 * scale).round() as i32;

        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        let mut r = RECT { left: 0, top: 0, right: px(WIDTH), bottom: px(HEIGHT) };
        AdjustWindowRectEx(&mut r, style, 0, WS_EX_CONTROLPARENT);
        let m = desktop::primary_monitor();
        let (w, h) = (r.width(), r.height());
        let title = format!("Windmühle – {}", tr("Einstellungen", "Settings"));
        let path = settings::path();
        // Take the stamp before loading so a concurrent write is picked up by the timer.
        let theme_stamp = settings::stamp(&path);
        let settings = Settings::load(&path);
        crate::theme::refresh(settings.design);
        let hwnd = CreateWindowExW(WS_EX_CONTROLPARENT, class.as_ptr(), wide(&title).as_ptr(), style, m.left + (m.width() - w) / 2, m.top + (m.height() - h) / 2, w, h, 0, 0, hinst, std::ptr::null_mut());
        if hwnd == 0 {
            return None;
        }
        crate::theme::title_bar(hwnd);
        DragAcceptFiles(hwnd, 1);
        let face = wide("Segoe UI");
        let font = |pt: i32, weight: i32| CreateFontW(-(pt * dpi + 36) / 72, 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr());
        let entries = library::scan(&settings);
        let detected_monitors = desktop::monitors();
        let mut l = Launcher {
            hwnd,
            hinst,
            scale,
            font: font(9, FW_NORMAL),
            refresh: desktop::display_info().1,
            settings,
            theme_stamp,
            dirty: false,
            update_button: 0,
            update_status: 0,
            update_state: UpdateState::Idle,
            update_slot: Arc::new(Mutex::new(None)),
            entries,
            visible: Vec::new(),
            search: 0,
            filter: 0,
            list: 0,
            collapsed: Vec::new(),
            categories: Vec::new(),
            drag: None,
            groups: Vec::new(),
            group_search: false,
            images: 0,
            thumbs: Arc::new(Mutex::new(Vec::new())),
            monitors: detected_monitors.len().max(1),
            monitor_devices: detected_monitors.iter().map(|m| m.device.clone()).collect(),
            mode: 0,
            target: 0,
            mode_buttons: [0; 2],
            target_buttons: Vec::new(),
            monitor_map: 0,
            playlist_row: Vec::new(),
            list_hint: 0,
            picks: Vec::new(),
            playlist: Vec::new(),
            favorites: Vec::new(),
            favorite: 0,
            move_buttons: [0; 2],
            last_preview: None,
            playlist_mode: false,
            windmill_rows: Vec::new(),
            windmill_note: 0,
            parkour_rows: Vec::new(),
            tab: 0,
            tab_index: 0,
            outdated: outdated(),
            pages: Default::default(),
            c: Controls::default(),
            status: 0,
            hint: 0,
            start: 0,
            stop: 0,
            uninstall: 0,
            note: None,
        };
        l.build(font(15, FW_SEMIBOLD));
        let autostart = !install::is_installed() || install::autostart_for(&install::installed_exe());
        let s = l.settings.clone();
        l.show(&s, autostart);
        l.refresh_status();
        // For screenshots of the other tabs: WINDMILL_TAB=1..3.
        let tab = std::env::var("WINDMILL_TAB").ok().and_then(|v| v.parse::<usize>().ok()).unwrap_or(0).min(3);
        SendMessageW(l.tab, 0x130C, tab, 0); // TCM_SETCURSEL
        l.tab_index = tab;
        l.select_tab(tab);
        l.apply_theme();
        SetTimer(hwnd, TIMER_REFRESH, 1000, std::ptr::null());
        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);
        SetFocus(l.start);
        thumbs::spawn(l.entries.clone(), 0, hwnd, l.thumbs.clone(), l.settings.clone());
        Some(l)
    }

    fn px(&self, v: i32) -> i32 {
        (v as f32 * self.scale).round() as i32
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn control_ex(&self, ex: u32, class: &str, text: &str, style: u32, x: i32, y: i32, w: i32, h: i32, id: u32) -> HWND {
        let style = if class == "COMBOBOX" { style | crate::launcher_colors::OWNER_DRAW_COMBO } else { style };
        let c = CreateWindowExW(ex, wide(class).as_ptr(), wide(text).as_ptr(), WS_CHILD | WS_VISIBLE | style, self.px(x), self.px(y), self.px(w), self.px(h), self.hwnd, id as HMENU, self.hinst, std::ptr::null_mut());
        SendMessageW(c, WM_SETFONT, self.font as WPARAM, 1);
        crate::launcher_colors::attach(c, class, style);
        c
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn control(&self, class: &str, text: &str, style: u32, x: i32, y: i32, w: i32, h: i32, id: u32) -> HWND {
        self.control_ex(0, class, text, style, x, y, w, h, id)
    }

    /// A row on tab `page`: label left, control right. Returns the control.
    unsafe fn row_combo(&mut self, page: usize, row: i32, label: &str, items: &[String], id: u32) -> HWND {
        let y = PAGE_Y + row * ROW_H;
        let lab = self.control("STATIC", label, SS_LEFT, PAGE_X, y + 4, LABEL_W, 20, 0);
        let c = self.control("COMBOBOX", "", CBS_DROPDOWNLIST | WS_VSCROLL | WS_TABSTOP, PAGE_X + LABEL_W, y, TAB_W - 28 - LABEL_W, 300, id);
        SendMessageW(c, CB_SETMINVISIBLE, 12, 0);
        for t in items {
            SendMessageW(c, CB_ADDSTRING, 0, wide(t).as_ptr() as LPARAM);
        }
        self.pages[page].extend([lab, c]);
        c
    }

    unsafe fn row_check(&mut self, page: usize, row: i32, text: &str, id: u32) -> HWND {
        let y = PAGE_Y + row * ROW_H;
        let c = self.control("BUTTON", text, BS_AUTOCHECKBOX | WS_TABSTOP, PAGE_X, y + 1, TAB_W - 28, 22, id);
        self.pages[page].push(c);
        c
    }

    unsafe fn row_edit(&mut self, page: usize, row: i32, label: &str, x_off: i32) -> HWND {
        let y = PAGE_Y + row * ROW_H;
        let mut handles = Vec::new();
        if !label.is_empty() {
            handles.push(self.control("STATIC", label, SS_LEFT, PAGE_X, y + 4, LABEL_W, 20, 0));
        }
        let x = PAGE_X + if label.is_empty() { x_off } else { LABEL_W };
        let e = self.control_ex(WS_EX_CLIENTEDGE, "EDIT", "", ES_AUTOHSCROLL | WS_TABSTOP, x, y, PAGE_X + TAB_W - 28 - x, 24, 0);
        handles.push(e);
        self.pages[page].extend(handles);
        e
    }

    unsafe fn note_text(&mut self, page: usize, row: i32, text: &str, lines: i32) {
        let y = PAGE_Y + row * ROW_H;
        let n = self.control("STATIC", text, SS_LEFT, PAGE_X, y + 2, TAB_W - 28, 18 * lines, 0);
        gray(n);
        self.pages[page].push(n);
    }

    unsafe fn build(&mut self, title_font: isize) {
        let title = self.control("STATIC", "Windmühle", SS_LEFT, 20, 14, 300, 32, 0);
        SendMessageW(title, WM_SETFONT, title_font as WPARAM, 1);
        let version = self.control("STATIC", &format!("Version {}", install::VERSION), SS_RIGHT, WIDTH - 220, 24, 200, 20, 0);
        gray(version);
        self.status = self.control("STATIC", "", SS_LEFT, 20, 50, WIDTH - 40, 22, 0);
        STATUS.store(self.status, Ordering::Relaxed);

        // Left, first row: what should run.
        let toggle = BS_RADIOBUTTON | BS_PUSHLIKE | WS_TABSTOP;
        self.mode_buttons[0] = self.control("BUTTON", tr("Ein Hintergrund", "One wallpaper"), toggle | WS_GROUP, LIST_X, TAB_Y, 160, 28, ID_MODE_ONE);
        self.mode_buttons[1] = self.control("BUTTON", tr("Playlist (wechselt ab)", "Playlist (takes turns)"), toggle, LIST_X + 164, TAB_Y, 160, 28, ID_MODE_PLAYLIST);
        self.move_buttons[0] = self.control("BUTTON", tr("Hoch", "Move up"), BS_PUSHBUTTON | WS_TABSTOP, LIST_X + 330, TAB_Y, 67, 28, ID_MOVE_UP);
        self.move_buttons[1] = self.control("BUTTON", tr("Runter", "Move down"), BS_PUSHBUTTON | WS_TABSTOP, LIST_X + 402, TAB_Y, 68, 28, ID_MOVE_DOWN);

        // Second row: the monitors (one wallpaper) or interval and order (playlist).
        let row = TAB_Y + 34;
        if self.monitors > 1 {
            let mut labels = vec![tr("Alle Monitore", "All monitors").to_string()];
            labels.extend((1..=self.monitors).map(|i| format!("{} {i}", tr("Nur Monitor", "Only monitor"))));
            labels.push(tr("Über alle gespannt", "Spanned over all").into());
            let n = labels.len() as i32;
            let w = (LIST_W - 94 - 4 * (n - 1)) / n;
            for (k, label) in labels.iter().enumerate() {
                let style = if k == 0 { toggle | WS_GROUP } else { toggle };
                let b = self.control("BUTTON", label, style, LIST_X + k as i32 * (w + 4), row, w, 26, ID_TARGET + k as u32);
                self.target_buttons.push(b);
            }
            self.monitor_map = self.control("BUTTON", tr("Anordnung …", "Layout …"), BS_PUSHBUTTON | WS_TABSTOP, LIST_X + LIST_W - 90, row, 90, 26, ID_MONITOR_MAP);
        }
        let lab = self.control("STATIC", tr("Wechsel", "Change"), SS_LEFT, LIST_X, row + 4, 60, 20, 0);
        let mins: Vec<String> = PLAYLIST_MINUTES.iter().map(|&m| minutes_short(m)).collect();
        self.c.playlist_minutes = self.control("COMBOBOX", "", CBS_DROPDOWNLIST | WS_VSCROLL | WS_TABSTOP | WS_GROUP, LIST_X + 62, row, 150, 300, ID_OTHER);
        for t in &mins {
            SendMessageW(self.c.playlist_minutes, CB_ADDSTRING, 0, wide(t).as_ptr() as LPARAM);
        }
        self.c.shuffle = self.control("BUTTON", tr("Zufällige Reihenfolge", "Random order"), BS_AUTOCHECKBOX | WS_TABSTOP, LIST_X + 230, row + 2, 220, 22, ID_OTHER);
        self.playlist_row = vec![lab, self.c.playlist_minutes, self.c.shuffle];

        // Third row: what a click does. Then the pictures.
        self.list_hint = self.control("STATIC", "", SS_LEFT, LIST_X, row + 34, 300, 20, 0);
        self.favorite = self.control("BUTTON", tr("Favorit", "Favorite"), BS_AUTOCHECKBOX | WS_TABSTOP, LIST_X + 310, row + 32, 160, 22, ID_FAVORITE);
        gray(self.list_hint);
        self.control("STATIC", tr("Suchen", "Search"), SS_LEFT, LIST_X, 182, 55, 20, 0);
        self.search = self.control_ex(WS_EX_CLIENTEDGE, "EDIT", "", ES_AUTOHSCROLL | WS_TABSTOP, LIST_X + 57, 178, 166, 24, ID_SEARCH);
        self.control("STATIC", tr("Typ", "Type"), SS_LEFT, LIST_X + 232, 182, 38, 20, 0);
        self.filter = self.control("COMBOBOX", "", CBS_DROPDOWNLIST | WS_VSCROLL | WS_TABSTOP, LIST_X + 272, 178, 198, 250, ID_FILTER);
        for label in [tr("Alle Typen", "All types"), tr("Simulationen", "Simulations"), tr("Shader", "Shaders"), tr("Videos", "Videos"), tr("Bilder", "Images"), tr("GIF", "GIF"), tr("Diashows", "Slide shows"), tr("Favoriten", "Favorites")] {
            SendMessageW(self.filter, CB_ADDSTRING, 0, wide(label).as_ptr() as LPARAM);
        }
        SendMessageW(self.filter, CB_SETCURSEL, 0, 0);
        self.list = self.control_ex(WS_EX_CLIENTEDGE, "SysListView32", "", LVS_ICON | LVS_SINGLESEL | LVS_SHOWSELALWAYS | LVS_AUTOARRANGE | WS_TABSTOP | WS_GROUP, LIST_X, LIST_Y, LIST_W, LIST_H, ID_LIST);
        LIST_HWND.store(self.list, Ordering::Relaxed);
        SendMessageW(self.list, LVM_SETEXTENDEDLISTVIEWSTYLE, LVS_EX_DOUBLEBUFFER as usize, LVS_EX_DOUBLEBUFFER as isize);
        self.images = ImageList_Create(thumbs::W as i32, thumbs::H as i32, ILC_COLOR32, 64, 32);
        SendMessageW(self.list, LVM_SETIMAGELIST, 0, self.images);
        let spacing = ((thumbs::W as i32 + self.px(48)) & 0xFFFF) | ((thumbs::H as i32 + self.px(40)) << 16);
        SendMessageW(self.list, LVM_SETICONSPACING, 0, spacing as isize);
        let by = LIST_Y + LIST_H + 8;
        self.control("BUTTON", tr("Andere Datei …", "Other file …"), BS_PUSHBUTTON | WS_TABSTOP, LIST_X, by, 130, 28, ID_ADD_FILE);
        self.control("BUTTON", tr("Live-Vorschau …", "Live preview …"), BS_PUSHBUTTON | WS_TABSTOP, LIST_X + 138, by, LIST_W - 138, 28, ID_PREVIEW);

        // Right: tabs.
        self.tab = self.control("SysTabControl32", "", WS_TABSTOP | WS_CLIPSIBLINGS | WS_GROUP, TAB_X, TAB_Y, TAB_W, TAB_H, ID_TAB);
        for (i, name) in tab_labels().into_iter().enumerate() {
            let mut text = wide(name);
            let item = TCITEMW { mask: TCIF_TEXT, dwState: 0, dwStateMask: 0, pszText: text.as_mut_ptr(), cchTextMax: 0, iImage: -1, lParam: 0 };
            SendMessageW(self.tab, TCM_INSERTITEMW, i, &item as *const TCITEMW as LPARAM);
        }

        // Tab 0: the look. Videos and pictures, then the windmill (only while it is chosen).
        let fits: Vec<String> = [tr("Füllen (Ränder abschneiden)", "Fill (crop the edges)"), tr("Einpassen (ganzes Bild)", "Fit (whole picture)")].iter().map(|s| s.to_string()).collect();
        self.c.fit = self.row_combo(0, 0, tr("Videos und Bilder", "Videos and pictures"), &fits, ID_OTHER);
        // The frame rate is for every animation (windmill, simulations, shaders); videos keep their own.
        let fps_index = FIELDS.iter().position(|f| *f == Field::Fps).unwrap_or(0);
        let c = self.row_combo(0, 1, tr("Bildrate (Animationen)", "Frame rate (animations)"), &[], ID_FIELD + fps_index as u32);
        self.c.combos.push((Field::Fps, c, Vec::new()));
        let before = self.pages[0].len();
        let mut row = 2;
        for (k, f) in FIELDS.iter().enumerate() {
            if *f == Field::Fps {
                continue;
            }
            let c = self.row_combo(0, row, f.label(), &[], ID_FIELD + k as u32);
            self.c.combos.push((*f, c, Vec::new()));
            row += 1;
        }
        self.c.show_progress = self.row_check(0, row, tr("Fortschritt anzeigen (Punkte wachsen mit jedem Treffer)", "Show progress (points grow with every hit)"), ID_OTHER);
        self.windmill_rows = self.pages[0][before..].to_vec();
        self.note_text(
            0,
            2,
            tr(
                "Die Windmühle hat hier viele eigene Einstellungen. Sie erscheinen, sobald du sie links wählst.",
                "The windmill has many settings of its own here. They appear as soon as you choose it on the left.",
            ),
            2,
        );
        self.windmill_note = *self.pages[0].last().unwrap_or(&0);
        // The parkour runner's own rows (same place as the windmill's, shown while it is chosen).
        let before = self.pages[0].len();
        let speeds: Vec<String> = [tr("Langsam", "Slow"), tr("Normal", "Normal"), tr("Schnell", "Fast")].iter().map(|s| s.to_string()).collect();
        self.c.parkour_speed = self.row_combo(0, 2, tr("Tempo", "Speed"), &speeds, ID_OTHER);
        let themes: Vec<String> = [tr("Automatisch (wechselt unterwegs)", "Automatic (changes along the way)"), tr("Dämmerung", "Dusk"), tr("Nacht", "Night"), tr("Sonnenaufgang", "Sunrise")]
            .iter()
            .map(|s| s.to_string())
            .collect();
        self.c.parkour_theme = self.row_combo(0, 3, tr("Thema", "Theme"), &themes, ID_OTHER);
        self.c.parkour_seed = self.row_edit(0, 4, tr("Strecke (Zahl)", "Course (number)"), 0);
        self.note_text(
            0,
            5,
            tr(
                "Leer: bei jedem Start eine neue Strecke. Mit einer Zahl läuft sie immer gleich.",
                "Empty: a new course at every start. With a number the run always repeats.",
            ),
            2,
        );
        self.parkour_rows = self.pages[0][before..].to_vec();

        // Tab 1: sound.
        self.c.sound = self.row_check(1, 0, tr("Ton an (Videos mit Tonspur, Töne der Windmühle)", "Sound on (videos with sound, the windmill's notes)"), ID_SOUND);
        let vols: Vec<String> = VOLUMES.iter().map(|v| format!("{v} %")).collect();
        self.c.volume = self.row_combo(1, 1, tr("Lautstärke", "Volume"), &vols, ID_OTHER);
        let instruments: Vec<String> = [tr("Zupfen", "Pluck"), tr("Glocke", "Bell"), "Marimba", tr("Klick", "Click")].iter().map(|s| s.to_string()).collect();
        self.c.instrument = self.row_combo(1, 2, tr("Klang der Windmühle", "Windmill sound"), &instruments, ID_OTHER);
        self.note_text(1, 3, tr("Ton nur, wenn …", "Sound only when …"), 1);
        self.c.only_free = self.row_check(1, 4, tr("… kein Fenster offen ist (freier Desktop)", "… no window is open (free desktop)"), ID_OTHER);
        self.c.only_focus = self.row_check(1, 5, tr("… der Desktop im Vordergrund ist", "… the desktop is in front"), ID_OTHER);
        self.c.sound_yield = self.row_check(1, 6, tr("… kein anderes Programm Ton abspielt", "… no other program plays sound"), ID_OTHER);
        self.note_text(
            1,
            7,
            tr(
                "Bei Vollbild, Sperre, Pause und verdecktem Desktop ist es ohnehin still. Strg+Alt+M schaltet stumm.",
                "Full screen, lock, pause and a covered desktop are silent anyway. Ctrl+Alt+M mutes.",
            ),
            2,
        );

        // Tab 2: changing wallpapers.
        let fades: Vec<String> = FADES.iter().map(|&f| if f == 0.0 { tr("Hart (kein Überblenden)", "Cut (no crossfade)").into() } else { format!("{} s", number(f as f64)) }).collect();
        self.c.fade = self.row_combo(2, 0, tr("Überblenden", "Crossfade"), &fades, ID_OTHER);
        self.c.schedule = self.row_check(2, 2, tr("Zeitplan: ab dieser Uhrzeit diesen Hintergrund zeigen", "Schedule: from this time show this wallpaper"), ID_SCHEDULE);
        for k in 0..2 {
            let y = PAGE_Y + (3 + k as i32) * ROW_H;
            let e = self.control_ex(WS_EX_CLIENTEDGE, "EDIT", if k == 0 { "07:00" } else { "20:00" }, ES_AUTOHSCROLL | WS_TABSTOP, PAGE_X + 20, y, 60, 24, 0);
            let c = self.control("COMBOBOX", "", CBS_DROPDOWNLIST | WS_VSCROLL | WS_TABSTOP, PAGE_X + 90, y, TAB_W - 28 - 90, 300, ID_OTHER);
            SendMessageW(c, CB_SETMINVISIBLE, 12, 0);
            self.c.sched_time[k] = e;
            self.c.sched_entry[k] = c;
            self.pages[2].extend([e, c]);
        }
        self.note_text(2, 5, tr("Ein Zeitplan geht vor Playlist und Auswahl.", "A schedule comes before the playlist and the choice."), 1);
        // The added folders: one row each, with "Add" and "Remove" under the list.
        let y = PAGE_Y + 7 * ROW_H;
        let label = self.control("STATIC", tr("Eigene Ordner", "Own folders"), SS_LEFT, PAGE_X, y + 4, TAB_W - 28, 20, 0);
        self.c.folders = self.control_ex(WS_EX_CLIENTEDGE, "LISTBOX", "", LBS_NOTIFY | LBS_NOINTEGRALHEIGHT | WS_VSCROLL | WS_TABSTOP, PAGE_X, y + 24, TAB_W - 28, 66, ID_FOLDERS);
        let add = self.control("BUTTON", tr("Ordner hinzufügen …", "Add folder …"), BS_PUSHBUTTON | WS_TABSTOP, PAGE_X, y + 96, 170, 28, ID_ADD_FOLDER);
        self.c.remove_folder = self.control("BUTTON", tr("Ordner entfernen", "Remove folder"), BS_PUSHBUTTON | WS_TABSTOP, PAGE_X + 180, y + 96, 140, 28, ID_REMOVE_FOLDER);
        self.pages[2].extend([label, self.c.folders, add, self.c.remove_folder]);
        self.note_text(
            2,
            12,
            tr(
                "Jeder Ordner erscheint auch als Diashow. Entfernen nimmt ihn nur aus der Liste, gelöscht wird nichts.",
                "Every folder also appears as a slide show. Remove only takes it off the list; nothing is deleted.",
            ),
            2,
        );

        // Tab 3: system.
        let battery: Vec<String> = [tr("Wie am Netz", "As on mains"), tr("Halbe Bildrate", "Half frame rate"), tr("Pausieren", "Pause")].iter().map(|s| s.to_string()).collect();
        self.c.battery = self.row_combo(3, 0, tr("Im Akkubetrieb", "On battery"), &battery, ID_OTHER);
        self.c.pause_covered = self.row_check(3, 1, tr("Ruhen, solange der Desktop verdeckt ist", "Rest while the desktop is covered"), ID_OTHER);
        self.c.pause_remote = self.row_check(3, 2, tr("Ruhen bei Fernzugriff (Remotedesktop)", "Rest in remote desktop sessions"), ID_OTHER);
        self.c.programs = self.row_edit(3, 3, tr("Ruhen bei Programmen", "Rest with programs"), 0);
        self.c.static_native = self.row_check(3, 4, tr("Standbilder an Windows übergeben (0 % CPU)", "Hand still images to Windows (0 % CPU)"), ID_OTHER);
        self.c.mouse = self.row_check(3, 5, tr("Simulationen reagieren auf die Maus", "Simulations react to the mouse"), ID_OTHER);
        self.c.hotkeys = self.row_check(3, 6, tr("Tastenkürzel Strg+Alt+P / N / M", "Hotkeys Ctrl+Alt+P / N / M"), ID_OTHER);
        let langs: Vec<String> = [tr("Wie Windows", "Like Windows"), "Deutsch", "English"].iter().map(|s| s.to_string()).collect();
        self.c.language = self.row_combo(3, 7, tr("Sprache", "Language"), &langs, ID_LANGUAGE);
        let designs: Vec<String> = [tr("Wie Windows", "Like Windows"), tr("Hell", "Light"), tr("Dunkel", "Dark")].iter().map(|s| s.to_string()).collect();
        self.c.design = self.row_combo(3, 8, tr("Design", "Appearance"), &designs, ID_DESIGN);
        self.c.updates = self.row_check(3, 9, tr("Bei jedem Start nach Updates sehen (nur api.github.com)", "Look for updates at every start (only api.github.com)"), ID_OTHER);
        self.c.update_auto = self.row_check(3, 10, tr("Neue Versionen von selbst installieren", "Install new versions by itself"), ID_OTHER);
        self.c.update_previews = self.row_check(3, 11, tr("Auch Vorschauversionen anbieten", "Also offer preview versions"), ID_OTHER);
        self.c.autostart = self.row_check(3, 12, tr("Mit Windows starten", "Start with Windows"), ID_AUTOSTART);
        self.c.cat = self.row_check(3, 13, tr("Katze auf dem Desktop", "Cat on the desktop"), ID_CAT);
        let y = PAGE_Y + 14 * ROW_H;
        self.update_button = self.control("BUTTON", tr("Jetzt nach Updates sehen", "Look for updates now"), BS_PUSHBUTTON | WS_TABSTOP, PAGE_X, y, 210, 28, ID_UPDATE_NOW);
        self.update_status = self.control("STATIC", "", SS_LEFT, PAGE_X + 218, y + 1, TAB_W - 28 - 218, 32, 0);
        gray(self.update_status);
        self.pages[3].extend([self.update_button, self.update_status]);
        self.show_update_state();

        // The tab control goes below its pages (the first child is on top otherwise).
        SetWindowPos(self.tab, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        self.hint = self.control("STATIC", "", SS_LEFT, TAB_X, TAB_Y + TAB_H + 6, TAB_W, 36, 0);
        gray(self.hint);
        let y = HEIGHT - 20 - 30;
        self.control("BUTTON", tr("Standardwerte …", "Defaults …"), BS_PUSHBUTTON | WS_TABSTOP | WS_GROUP, 20, y, 120, 30, ID_DEFAULTS);
        self.uninstall = self.control("BUTTON", tr("Deinstallieren …", "Uninstall …"), BS_PUSHBUTTON | WS_TABSTOP, 148, y, 130, 30, ID_UNINSTALL);
        self.control("BUTTON", tr("Abschnitt zurücksetzen …", "Reset section …"), BS_PUSHBUTTON | WS_TABSTOP, 286, y, 170, 30, ID_PAGE_DEFAULTS);
        self.stop = self.control("BUTTON", tr("Hintergrund beenden", "Stop wallpaper"), BS_PUSHBUTTON | WS_TABSTOP, WIDTH - 20 - 130 - 8 - 160, y, 160, 30, ID_STOP);
        self.start = self.control("BUTTON", tr("Starten", "Start"), BS_DEFPUSHBUTTON | WS_TABSTOP, WIDTH - 20 - 130, y, 130, 30, ID_START);
    }

    unsafe fn select_tab(&mut self, i: usize) {
        self.tab_index = i;
        for (k, page) in self.pages.iter().enumerate() {
            for &h in page {
                ShowWindow(h, if k == i { SW_SHOW } else { 0 });
            }
        }
        self.show_windmill_rows();
    }

    /// The windmill's rows are shown while it is chosen somewhere, the parkour runner's while it is
    /// (and the windmill is not); else a note says where they are.
    unsafe fn show_windmill_rows(&self) {
        if self.tab_index != 0 {
            return;
        }
        let chosen_of = |name: &str| {
            let is = |v: &String| v.eq_ignore_ascii_case(name);
            if self.playlist_mode { self.playlist.iter().any(is) } else { self.picks.iter().take(if self.mode == 1 { self.monitors } else { 1 }).any(is) }
        };
        let chosen = chosen_of(library::WINDMILL);
        let parkour = !chosen && chosen_of("parkour");
        for &h in &self.windmill_rows {
            ShowWindow(h, if chosen { SW_SHOW } else { 0 });
        }
        for &h in &self.parkour_rows {
            ShowWindow(h, if parkour { SW_SHOW } else { 0 });
        }
        ShowWindow(self.windmill_note, if chosen || parkour { 0 } else { SW_SHOW });
    }

    // ---- what runs: one wallpaper or a playlist, and the monitors --------------------------

    /// Show the state of the mode and monitor buttons, the row under them and the hint.
    unsafe fn update_mode(&mut self) {
        PLAYLIST_MODE.set(self.playlist_mode);
        SendMessageW(self.mode_buttons[0], BM_SETCHECK, (!self.playlist_mode) as usize, 0);
        SendMessageW(self.mode_buttons[1], BM_SETCHECK, self.playlist_mode as usize, 0);
        let active = match self.mode {
            1 => 1 + self.target.min(self.monitors - 1),
            2 => self.monitors + 1,
            _ => 0,
        };
        for (k, &b) in self.target_buttons.iter().enumerate() {
            SendMessageW(b, BM_SETCHECK, (k == active) as usize, 0);
            ShowWindow(b, if self.playlist_mode { 0 } else { SW_SHOW });
        }
        if self.monitor_map != 0 { ShowWindow(self.monitor_map, if self.playlist_mode { 0 } else { SW_SHOW }); }
        for &h in &self.playlist_row {
            ShowWindow(h, if self.playlist_mode { SW_SHOW } else { 0 });
        }
        let boxes = if self.playlist_mode { LVS_EX_CHECKBOXES } else { 0 };
        SendMessageW(self.list, LVM_SETEXTENDEDLISTVIEWSTYLE, LVS_EX_CHECKBOXES as usize, boxes as isize);
        for &button in &self.move_buttons { ShowWindow(button, if self.playlist_mode { SW_SHOW } else { 0 }); }
        self.update_hint();
        self.update_favorite();
        self.fill_list();
        self.show_windmill_rows();
    }

    unsafe fn update_hint(&self) {
        let text = if self.playlist_mode {
            match self.playlist.len() {
                0 => tr("Klicke die Bilder an, die abwechselnd laufen sollen.", "Click the pictures that should take turns.").to_string(),
                1 => tr("1 Bild gewählt – klicke noch mindestens eins an.", "1 picture chosen – click at least one more.").to_string(),
                n => format!("{n} {}", tr("Bilder wechseln sich ab. Klick nimmt eins dazu oder heraus.", "pictures take turns. A click adds or removes one.")),
            }
        } else if self.monitors < 2 {
            tr("Klicke auf ein Bild, um es als Hintergrund zu nehmen.", "Click a picture to make it the wallpaper.").to_string()
        } else {
            match self.mode {
                1 => format!("{} {}.", tr("Klicke auf das Bild für Monitor", "Click the picture for monitor"), self.target + 1),
                2 => tr("Klicke auf ein Bild – es wird über alle Monitore gespannt.", "Click a picture – it is spanned over all monitors.").to_string(),
                _ => tr("Klicke auf ein Bild – es läuft auf allen Monitoren.", "Click a picture – it runs on all monitors.").to_string(),
            }
        };
        let text = if self.playlist_mode {
            if let Some((i, title)) = self.playlist_selection().and_then(|v| self.playlist.iter().position(|p| p.eq_ignore_ascii_case(v)).map(|i| (i, self.entries.iter().find(|e| e.value.eq_ignore_ascii_case(v)).map_or(v, |e| e.title.as_str())))) {
                format!("{}: {} ({}/{})", tr("Reihenfolge", "Order"), title, i + 1, self.playlist.len())
            } else { text }
        } else { text };
        SetWindowTextW(self.list_hint, wide(&text).as_ptr());
    }

    /// A monitor button: 0 all, 1..=n one monitor, n + 1 spanned.
    unsafe fn choose_target(&mut self, k: usize) {
        let first = self.picks.first().cloned().unwrap_or_else(|| library::WINDMILL.into());
        if k == 0 {
            // Back to one for all: the one shown on the monitor picked last.
            if self.mode == 1 {
                let shown = self.picks.get(self.target).cloned().unwrap_or(first);
                self.picks = vec![shown];
            }
            self.mode = 0;
        } else if k <= self.monitors {
            if self.mode != 1 {
                self.picks = vec![first; self.monitors];
            }
            self.picks.resize(self.monitors, self.picks[0].clone());
            self.mode = 1;
            self.target = k - 1;
        } else {
            if self.mode == 1 {
                self.picks.truncate(1);
            }
            self.mode = 2;
        }
        self.update_mode();
        self.changed();
    }

    // ---- the list ------------------------------------------------------------------------

    /// Fill the list with every entry (pictures as far as they are made).
    unsafe fn fill_list(&mut self) {
        FILLING.set(true);
        SendMessageW(self.list, LVM_DELETEALLITEMS, 0, 0);
        ImageList_Remove(self.images, -1);
        let blank = vec![40u8; (thumbs::W * thumbs::H * 4) as usize];
        let pics = self.thumbs.lock().map(|v| v.clone()).unwrap_or_default();
        let query = text(self.search).to_lowercase();
        let kind = SendMessageW(self.filter, CB_GETCURSEL, 0, 0).max(0) as usize;
        for i in 0..self.entries.len() {
            let pic = pics.get(i).and_then(|p| p.as_ref()).unwrap_or(&blank);
            let bmp = CreateBitmap(thumbs::W as i32, thumbs::H as i32, 1, 32, pic.as_ptr() as *const std::ffi::c_void);
            ImageList_Add(self.images, bmp, 0);
            DeleteObject(bmp);
        }
        // The folded-in groups as the user left them, before the groups are made anew.
        self.collapsed = self.collapsed_now();
        self.group_search = !query.is_empty();
        // The shown entries, grouped: the list's item numbers are the order they are inserted in
        // (and Msg::ListChanged / Clicked give item numbers), so `visible` is the group order and
        // item n is always `entries[visible[n]]`, however the list draws the groups.
        let shown: Vec<usize> = self.entries.iter().enumerate().filter(|(_, e)| matches_filter(e, &query, kind, &self.favorites)).map(|(i, _)| i).collect();
        let folders = if self.c.folders != 0 { list_texts(self.c.folders) } else { self.settings.folders.clone() };
        let cats = self.categories.clone();
        let mut grouped: Vec<(library::Group, usize)> = shown.iter().map(|&i| (library::group_with_categories(&self.entries[i], &folders, &cats), i)).collect();
        grouped.sort_by_key(|(g, i)| (g.rank, *i));
        self.visible = grouped.iter().map(|(_, i)| *i).collect();
        // The groups in list order, with their counts.
        let mut order: Vec<(library::Group, usize)> = Vec::new();
        for (g, _) in &grouped {
            match order.last_mut() {
                Some((last, n)) if last.key == g.key => *n += 1,
                _ => order.push((g.clone(), 1)),
            }
        }
        // A category without a shown entry stays in the list while it is not narrowed down, so
        // it can still be found (renamed, deleted, filled).
        if query.is_empty() && kind == 0 {
            for i in 0..cats.len() {
                let g = library::category_group(&cats, i);
                if !order.iter().any(|(o, _)| o.key == g.key) {
                    order.push((g, 0));
                }
            }
            order.sort_by_key(|(g, _)| g.rank);
        }
        SendMessageW(self.list, LVM_REMOVEALLGROUPS, 0, 0);
        SendMessageW(self.list, LVM_ENABLEGROUPVIEW, 1, 0);
        self.groups.clear();
        for (g, count) in &order {
            let id = self.groups.len() as i32;
            let mut header = wide(&format!("{} ({count})", g.name));
            let mut subtitle = wide(&g.subtitle);
            // A search shows the groups with hits open.
            let folded = !self.group_search && self.collapsed.iter().any(|k| k == &g.key);
            let mut group: LVGROUP = std::mem::zeroed();
            group.cbSize = std::mem::size_of::<LVGROUP>() as u32;
            group.mask = LVGF_HEADER | LVGF_GROUPID | LVGF_STATE | if g.subtitle.is_empty() { 0 } else { LVGF_SUBTITLE };
            group.pszHeader = header.as_mut_ptr();
            group.pszSubtitle = subtitle.as_mut_ptr();
            group.iGroupId = id;
            group.stateMask = LVGS_COLLAPSIBLE | LVGS_COLLAPSED;
            group.state = LVGS_COLLAPSIBLE | if folded { LVGS_COLLAPSED } else { 0 };
            SendMessageW(self.list, LVM_INSERTGROUP, -1isize as usize, &group as *const LVGROUP as LPARAM);
            self.groups.push((g.key.clone(), id));
        }
        let group_ids: Vec<i32> = grouped.iter().map(|(g, _)| self.groups.iter().find(|(k, _)| k == &g.key).map_or(0, |(_, id)| *id)).collect();
        for (row, &i) in self.visible.iter().enumerate() {
            let e = &self.entries[i];
            let label = match e.kind {
                Kind::Simulation => e.title.clone(),
                k => format!("{} ({})", e.title, k.label()),
            };
            let mut text = wide(&label);
            let item = LVITEMW {
                mask: LVIF_TEXT | LVIF_IMAGE | LVIF_PARAM | LVIF_GROUPID,
                iItem: row as i32,
                iSubItem: 0,
                state: 0,
                stateMask: 0,
                pszText: text.as_mut_ptr(),
                cchTextMax: 0,
                iImage: i as i32,
                lParam: i as isize,
                iIndent: 0,
                iGroupId: group_ids[row],
                cColumns: 0,
                puColumns: std::ptr::null_mut(),
                piColFmt: std::ptr::null_mut(),
                iGroup: 0,
            };
            SendMessageW(self.list, LVM_INSERTITEMW, 0, &item as *const LVITEMW as LPARAM);
            if self.playlist_mode {
                let checked = self.playlist.iter().any(|p| p.eq_ignore_ascii_case(&e.value));
                self.set_state(row as i32, if checked { 2 << 12 } else { 1 << 12 }, LVIS_STATEIMAGEMASK);
            }
        }
        FILLING.set(false);
        self.select_current();
    }

    /// The folded-in groups: what was known, brought up to date from the groups in the list.
    /// While a search has them open, the list says nothing about what the user chose.
    unsafe fn collapsed_now(&self) -> Vec<String> {
        let mut now = self.collapsed.clone();
        if self.group_search {
            return now;
        }
        for (key, id) in &self.groups {
            let folded = SendMessageW(self.list, LVM_GETGROUPSTATE, *id as usize, LVGS_COLLAPSED as LPARAM) as u32 & LVGS_COLLAPSED != 0;
            match (now.iter().position(|k| k == key), folded) {
                (None, true) => now.push(key.clone()),
                (Some(p), false) => {
                    now.remove(p);
                }
                _ => {}
            }
        }
        now
    }

    fn playlist_selection(&self) -> Option<&str> {
        self.last_preview.as_deref().filter(|v| self.playlist.iter().any(|p| p.eq_ignore_ascii_case(v))).or_else(|| self.playlist.first().map(String::as_str))
    }

    fn selected_value(&self) -> Option<&str> {
        if self.playlist_mode { self.last_preview.as_deref().or_else(|| self.playlist.first().map(String::as_str)) }
        else { self.picks.get(if self.mode == 1 { self.target } else { 0 }).map(String::as_str) }
    }

    unsafe fn update_favorite(&self) {
        let selected = self.selected_value();
        EnableWindow(self.favorite, selected.is_some() as BOOL);
        let checked = selected.is_some_and(|v| self.favorites.iter().any(|f| f.eq_ignore_ascii_case(v)));
        SendMessageW(self.favorite, BM_SETCHECK, checked as usize, 0);
    }

    unsafe fn set_state(&self, item: i32, state: u32, mask: u32) {
        let mut it: LVITEMW = std::mem::zeroed();
        it.state = state;
        it.stateMask = mask;
        SendMessageW(self.list, LVM_SETITEMSTATE, item as usize, &it as *const LVITEMW as LPARAM);
    }

    /// Select the chosen wallpaper of the monitor the buttons point at (none for a playlist:
    /// there the frames mark the ticked pictures).
    unsafe fn select_current(&mut self) {
        FILLING.set(true);
        self.set_state(-1, 0, LVIS_SELECTED);
        if !self.playlist_mode {
            let m = if self.mode == 1 { self.target } else { 0 };
            let value = self.picks.get(m).cloned().unwrap_or_default();
            if let Some(i) = self.visible.iter().position(|&i| self.entries[i].value.eq_ignore_ascii_case(&value)) {
                self.set_state(i as i32, LVIS_SELECTED | LVIS_FOCUSED, LVIS_SELECTED | LVIS_FOCUSED);
                SendMessageW(self.list, LVM_ENSUREVISIBLE, i, 0);
            }
        }
        FILLING.set(false);
    }

    /// Add or remove a picture from the playlist.
    unsafe fn toggle(&mut self, i: usize) {
        let Some(v) = self.entries.get(i).map(|e| e.value.clone()) else { return };
        self.last_preview = Some(v.clone());
        let on = !self.playlist.iter().any(|p| p.eq_ignore_ascii_case(&v));
        if on {
            self.playlist.push(v);
        } else {
            self.playlist.retain(|p| !p.eq_ignore_ascii_case(&v));
        }
        FILLING.set(true);
        if let Some(row) = self.visible.iter().position(|&n| n == i) {
            self.set_state(row as i32, if on { 2 << 12 } else { 1 << 12 }, LVIS_STATEIMAGEMASK);
        }
        self.set_state(-1, 0, LVIS_SELECTED);
        FILLING.set(false);
        if let Some(row) = self.visible.iter().position(|&n| n == i) {
            SendMessageW(self.list, LVM_REDRAWITEMS, row, row as isize);
        }
        self.update_hint();
        self.update_favorite();
        self.show_windmill_rows();
        self.changed();
    }

    // ---- user categories -----------------------------------------------------------------------

    /// What a context menu on the list is about.
    unsafe fn context_target(&self, x: i32, y: i32) -> (CtxTarget, POINT) {
        let list = self.list;
        let at_group = |id: i32| -> CtxTarget {
            let key = self.groups.iter().find(|(_, g)| *g == id).map(|(k, _)| k.as_str()).unwrap_or("");
            settings::category_by_key(&self.categories, key).map_or(CtxTarget::AutoHeader, CtxTarget::Header)
        };
        let group_rect = |id: i32| {
            let mut r = RECT { left: 0, top: LVGGR_HEADER, right: 0, bottom: 0 };
            let ok = SendMessageW(list, LVM_GETGROUPRECT, id as usize, &mut r as *mut RECT as LPARAM) != 0;
            ok.then_some(r)
        };
        if x == -1 && y == -1 {
            // From the keyboard: at the focused (else selected) picture, else at the focused group.
            let mut item = SendMessageW(list, LVM_GETNEXTITEM, -1isize as usize, LVNI_FOCUSED as LPARAM) as i32;
            if item < 0 {
                item = SendMessageW(list, LVM_GETNEXTITEM, -1isize as usize, LVNI_SELECTED as LPARAM) as i32;
            }
            let mut pt = POINT { x: 0, y: 0 };
            let target = if let Some(&i) = self.visible.get(item.max(0) as usize).filter(|_| item >= 0) {
                let mut r = RECT::default();
                SendMessageW(list, LVM_GETITEMRECT, item as usize, &mut r as *mut RECT as LPARAM);
                pt = POINT { x: r.left + 8, y: r.top + 8 };
                CtxTarget::Entry(i)
            } else {
                let id = SendMessageW(list, LVM_GETFOCUSEDGROUP, 0, 0) as i32;
                if id >= 0 && self.groups.iter().any(|(_, g)| *g == id) {
                    if let Some(r) = group_rect(id) {
                        pt = POINT { x: r.left + 16, y: r.top + 8 };
                    }
                    at_group(id)
                } else {
                    pt = POINT { x: 16, y: 16 };
                    CtxTarget::Empty
                }
            };
            MapWindowPoints(list, 0, &mut pt, 1);
            return (target, pt);
        }
        let screen = POINT { x, y };
        let mut cp = screen;
        ScreenToClient(list, &mut cp);
        let mut hit: LVHITTESTINFO = std::mem::zeroed();
        hit.pt = cp;
        SendMessageW(list, LVM_HITTEST, 0, &mut hit as *mut LVHITTESTINFO as LPARAM);
        if hit.iItem >= 0 {
            if let Some(&i) = self.visible.get(hit.iItem as usize) {
                return (CtxTarget::Entry(i), screen);
            }
        }
        for (_, id) in &self.groups {
            if let Some(r) = group_rect(*id) {
                if cp.x >= r.left && cp.x < r.right && cp.y >= r.top && cp.y < r.bottom {
                    return (at_group(*id), screen);
                }
            }
        }
        (CtxTarget::Empty, screen)
    }

    /// What dropping the dragged picture at the cursor would do: `Some(Some(k))` move it into
    /// category k, `Some(None)` take it out of its category, `None` nothing.
    unsafe fn drop_target(&self, entry: usize) -> (Option<Option<usize>>, Option<i32>) {
        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        let mut cp = pt;
        ScreenToClient(self.list, &mut cp);
        let mut rc = RECT::default();
        GetClientRect(self.list, &mut rc);
        if cp.x < rc.left || cp.x >= rc.right || cp.y < rc.top || cp.y >= rc.bottom {
            return (None, None);
        }
        let value = &self.entries[entry].value;
        let shown = settings::category_of(&self.categories, value);
        match self.context_target(pt.x, pt.y).0 {
            CtxTarget::Header(k) => {
                let id = self.groups.iter().find(|(key, _)| *key == settings::category_key(&self.categories[k].name)).map(|(_, g)| *g);
                ((shown != Some(k)).then_some(Some(k)), id)
            }
            CtxTarget::AutoHeader | CtxTarget::Empty => (shown.is_some().then_some(None), None),
            CtxTarget::Entry(_) => (None, None),
        }
    }

    unsafe fn set_group_lit(&self, id: i32, on: bool) {
        let mut group: LVGROUP = std::mem::zeroed();
        group.cbSize = std::mem::size_of::<LVGROUP>() as u32;
        group.mask = LVGF_STATE;
        group.stateMask = 0x20; // LVGS_SELECTED
        group.state = if on { 0x20 } else { 0 };
        SendMessageW(self.list, 0x1093, id as usize, &group as *const LVGROUP as LPARAM); // LVM_SETGROUPINFO
    }

    /// While dragging: light up the category header under the cursor, show the matching cursor.
    unsafe fn drag_move(&mut self) {
        let Some((entry, lit)) = self.drag else { return };
        let (what, id) = self.drop_target(entry);
        let id = if what.is_some() { id } else { None };
        if id != lit {
            if let Some(old) = lit { self.set_group_lit(old, false); }
            if let Some(new) = id { self.set_group_lit(new, true); }
            self.drag = Some((entry, id));
        }
        DRAG_OK.set(what.is_some());
        SetCursor(LoadCursorW(0, if what.is_some() { 32512 } else { 32648 } as *const u16));
    }

    /// The drag is over: on a drop move the entry (saved like the category menu does it).
    unsafe fn drag_end(&mut self, drop: bool) {
        if !DRAGGING.get() && self.drag.is_none() { return; }
        let state = self.drag.take();
        DRAGGING.set(false);
        DRAG_OK.set(false);
        ReleaseCapture();
        let Some((entry, lit)) = state else { return };
        if let Some(id) = lit { self.set_group_lit(id, false); }
        if !drop { return; }
        if let (Some(target), _) = self.drop_target(entry) {
            let v = self.entries[entry].value.clone();
            if settings::move_to_category(&mut self.categories, &v, target) {
                self.categories_changed();
            }
        }
    }

    /// The context menu of the list: on a picture "add to category", on a category's header
    /// rename / delete / play, elsewhere "new category" and rename / delete from a list.
    unsafe fn context_menu(&mut self, x: i32, y: i32) {
        let (target, at) = self.context_target(x, y);
        let menu = CreatePopupMenu();
        let sub = CreatePopupMenu();
        let add = |m: HMENU, flags: u32, id: u32, text: &str| {
            AppendMenuW(m, MF_STRING | flags, id as usize, wide(&text.replace('&', "&&")).as_ptr());
        };
        let new_text = tr("Neue Kategorie …", "New category …");
        let names: Vec<String> = self.categories.iter().map(|c| c.name.clone()).collect();
        match &target {
            CtxTarget::Entry(i) => {
                let value = self.entries[*i].value.clone();
                for (k, c) in self.categories.iter().enumerate() {
                    add(sub, if settings::is_member(c, &value) { MF_CHECKED } else { 0 }, ID_CAT_TOGGLE + k as u32, &c.name);
                }
                if !names.is_empty() {
                    AppendMenuW(sub, MF_SEPARATOR, 0, std::ptr::null());
                }
                add(sub, if names.len() < MAX_CATEGORIES { 0 } else { MF_GRAYED }, ID_CAT_NEW, new_text);
                AppendMenuW(menu, MF_POPUP, sub as usize, wide(tr("Zu Kategorie hinzufügen", "Add to category")).as_ptr());
                match settings::category_of(&self.categories, &value) {
                    Some(k) => add(menu, 0, ID_CAT_REMOVE, &format!("{} „{}“", tr("Aus Kategorie entfernen:", "Remove from category:"), names[k])),
                    None => add(menu, MF_GRAYED, ID_CAT_REMOVE, tr("Aus Kategorie entfernen", "Remove from category")),
                }
            }
            CtxTarget::Header(k) => {
                let any = !library::present_values(&self.categories[*k], &self.entries).is_empty();
                add(menu, if any { 0 } else { MF_GRAYED }, ID_CAT_PLAY, tr("Diese Kategorie abspielen", "Play this category"));
                AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
                add(menu, 0, ID_CAT_RENAME, tr("Umbenennen …", "Rename …"));
                add(menu, 0, ID_CAT_DELETE, tr("Kategorie löschen", "Delete category"));
            }
            CtxTarget::AutoHeader | CtxTarget::Empty => {
                add(menu, if names.len() < MAX_CATEGORIES { 0 } else { MF_GRAYED }, ID_CAT_NEW, new_text);
                if !names.is_empty() {
                    let rename = CreatePopupMenu();
                    let delete = CreatePopupMenu();
                    for (k, n) in names.iter().enumerate() {
                        add(rename, 0, ID_CAT_RENAME_AT + k as u32, n);
                        add(delete, 0, ID_CAT_DELETE_AT + k as u32, n);
                    }
                    AppendMenuW(menu, MF_POPUP, rename as usize, wide(tr("Kategorie umbenennen", "Rename category")).as_ptr());
                    AppendMenuW(menu, MF_POPUP, delete as usize, wide(tr("Kategorie löschen", "Delete category")).as_ptr());
                }
            }
        }
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, at.x, at.y, 0, self.hwnd, std::ptr::null()) as u32;
        DestroyMenu(menu); // its submenus with it; `sub` only when it was attached
        if !matches!(target, CtxTarget::Entry(_)) {
            DestroyMenu(sub);
        }
        if cmd == 0 {
            return;
        }
        match (cmd, target) {
            (ID_CAT_NEW, CtxTarget::Entry(i)) => {
                if let Some(k) = self.ask_new_category() {
                    let v = self.entries[i].value.clone();
                    settings::assign(&mut self.categories, k, &v);
                    self.categories_changed();
                }
            }
            (ID_CAT_NEW, _) => {
                if self.ask_new_category().is_some() {
                    self.categories_changed();
                }
            }
            (c, CtxTarget::Entry(i)) if (ID_CAT_TOGGLE..ID_CAT_TOGGLE + MAX_CATEGORIES as u32).contains(&c) => {
                let k = (c - ID_CAT_TOGGLE) as usize;
                let v = self.entries[i].value.clone();
                if self.categories.get(k).is_some_and(|cat| settings::is_member(cat, &v)) {
                    settings::unassign(&mut self.categories, k, &v);
                } else {
                    settings::assign(&mut self.categories, k, &v);
                }
                self.categories_changed();
            }
            (ID_CAT_REMOVE, CtxTarget::Entry(i)) => {
                let v = self.entries[i].value.clone();
                if let Some(k) = settings::category_of(&self.categories, &v) {
                    settings::unassign(&mut self.categories, k, &v);
                    self.categories_changed();
                }
            }
            (ID_CAT_PLAY, CtxTarget::Header(k)) => self.play_category(k),
            (ID_CAT_RENAME, CtxTarget::Header(k)) => self.rename_category_ui(k),
            (ID_CAT_DELETE, CtxTarget::Header(k)) => self.delete_category_ui(k),
            (c, _) if (ID_CAT_RENAME_AT..ID_CAT_RENAME_AT + MAX_CATEGORIES as u32).contains(&c) => self.rename_category_ui((c - ID_CAT_RENAME_AT) as usize),
            (c, _) if (ID_CAT_DELETE_AT..ID_CAT_DELETE_AT + MAX_CATEGORIES as u32).contains(&c) => self.delete_category_ui((c - ID_CAT_DELETE_AT) as usize),
            _ => {}
        }
    }

    /// Ask for a name and make that category (or find the one of that name).
    unsafe fn ask_new_category(&mut self) -> Option<usize> {
        let raw = self.input_box(tr("Neue Kategorie", "New category"), tr("Name der Kategorie:", "Category name:"), "")?;
        if self.categories.len() >= MAX_CATEGORIES && settings::find_category(&self.categories, &raw).is_none() {
            return None;
        }
        settings::new_category(&mut self.categories, &raw)
    }

    unsafe fn rename_category_ui(&mut self, k: usize) {
        let Some(old) = self.categories.get(k).map(|c| c.name.clone()) else { return };
        let Some(raw) = self.input_box(tr("Kategorie umbenennen", "Rename category"), tr("Neuer Name:", "New name:"), &old) else { return };
        let old_key = settings::category_key(&old);
        self.collapsed = self.collapsed_now();
        if !settings::rename_category(&mut self.categories, k, &raw) {
            let text = if settings::clean_name(&raw).is_empty() {
                tr("Der Name darf nicht leer sein.", "The name must not be empty.")
            } else {
                tr("Eine Kategorie mit diesem Namen gibt es schon.", "A category with this name already exists.")
            };
            message_box(self.hwnd, text, MB_OK | MB_ICONWARNING);
            return;
        }
        // The folded-in state moves to the new name.
        let new_key = settings::category_key(&self.categories[k].name);
        for key in self.collapsed.iter_mut().chain(self.groups.iter_mut().map(|(k, _)| k)) {
            if *key == old_key {
                *key = new_key.clone();
            }
        }
        self.categories_changed();
    }

    unsafe fn delete_category_ui(&mut self, k: usize) {
        let Some(name) = self.categories.get(k).map(|c| c.name.clone()) else { return };
        let ask = format!(
            "{} „{name}“ {}\n\n{}",
            tr("Kategorie", "Delete category"),
            tr("löschen?", "?"),
            tr("Die Einträge selbst (Dateien, Hintergründe) bleiben unberührt und stehen wieder in ihren Gruppen.", "The entries themselves (files, wallpapers) are not touched and are listed in their groups again."),
        );
        if message_box(self.hwnd, &ask, MB_YESNO | MB_ICONQUESTION) != IDYES {
            return;
        }
        let key = settings::category_key(&name);
        self.collapsed = self.collapsed_now();
        self.collapsed.retain(|c| c != &key);
        self.groups.retain(|(g, _)| g != &key);
        settings::delete_category(&mut self.categories, k);
        self.categories_changed();
    }

    /// The categories changed: list again, and save like any other change.
    unsafe fn categories_changed(&mut self) {
        self.fill_list();
        self.update_hint();
        self.update_favorite();
        self.changed();
    }

    /// Make the entries of a category (those that exist) the playlist; one entry is just that wallpaper.
    unsafe fn play_category(&mut self, k: usize) {
        let Some(cat) = self.categories.get(k) else { return };
        let values = library::present_values(cat, &self.entries);
        match values.len() {
            0 => return,
            1 => {
                self.playlist_mode = false;
                let m = if self.mode == 1 { self.target } else { 0 };
                if self.picks.len() <= m {
                    self.picks.resize(m + 1, values[0].clone());
                }
                self.picks[m] = values[0].clone();
            }
            _ => {
                self.last_preview = values.first().cloned();
                self.playlist = values;
                self.playlist_mode = true;
            }
        }
        self.update_mode();
        self.show_windmill_rows();
        self.changed();
    }

    /// A small modal window with one line to type; None when cancelled. It follows the dark
    /// mode like the main window.
    unsafe fn input_box(&self, title: &str, prompt: &str, initial: &str) -> Option<String> {
        let class = wide(INPUT_CLASS);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(input_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: self.hinst,
            hIcon: 0,
            hCursor: LoadCursorW(0, 32512 as *const u16),
            hbrBackground: GetSysColorBrush(COLOR_WINDOW),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class.as_ptr(),
            hIconSm: 0,
        };
        RegisterClassExW(&wc); // fails harmlessly when it exists
        let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
        let mut r = RECT { left: 0, top: 0, right: self.px(380), bottom: self.px(118) };
        AdjustWindowRectEx(&mut r, style, 0, WS_EX_CONTROLPARENT);
        let mut o = RECT::default();
        GetWindowRect(self.hwnd, &mut o);
        let (w, h) = (r.width(), r.height());
        let (x, y) = (o.left + (o.width() - w) / 2, o.top + (o.height() - h) / 2);
        let dlg = CreateWindowExW(WS_EX_CONTROLPARENT, class.as_ptr(), wide(title).as_ptr(), style, x, y, w, h, self.hwnd, 0, self.hinst, std::ptr::null_mut());
        if dlg == 0 {
            return None;
        }
        let child = |ex: u32, class: &str, text: &str, style: u32, bx: i32, by: i32, bw: i32, bh: i32, id: u32| {
            let c = CreateWindowExW(ex, wide(class).as_ptr(), wide(text).as_ptr(), WS_CHILD | WS_VISIBLE | style, self.px(bx), self.px(by), self.px(bw), self.px(bh), dlg, id as HMENU, self.hinst, std::ptr::null_mut());
            SendMessageW(c, WM_SETFONT, self.font as WPARAM, 1);
            c
        };
        child(0, "STATIC", prompt, SS_LEFT, 16, 14, 348, 20, 0);
        let edit = child(WS_EX_CLIENTEDGE, "EDIT", "", ES_AUTOHSCROLL | WS_TABSTOP, 16, 38, 348, 26, 200);
        child(0, "BUTTON", "OK", BS_DEFPUSHBUTTON | WS_TABSTOP, 196, 78, 80, 28, IDOK);
        child(0, "BUTTON", tr("Abbrechen", "Cancel"), BS_PUSHBUTTON | WS_TABSTOP, 284, 78, 80, 28, IDCANCEL);
        SendMessageW(edit, 0x00C5, settings::MAX_CATEGORY_NAME, 0); // EM_SETLIMITTEXT
        SetWindowTextW(edit, wide(initial).as_ptr());
        SendMessageW(edit, 0x00B1, 0, -1); // EM_SETSEL: all
        crate::theme::redraw(dlg);
        INPUT.with(|s| *s.borrow_mut() = InputState { done: false, result: None, edit });
        EnableWindow(self.hwnd, 0);
        ShowWindow(dlg, SW_SHOW);
        SetForegroundWindow(dlg);
        SetFocus(edit);
        let mut msg: MSG = std::mem::zeroed();
        while !INPUT.with(|s| s.borrow().done) {
            let got = GetMessageW(&mut msg, 0, 0, 0);
            if got <= 0 {
                if got == 0 {
                    PostQuitMessage(msg.wParam as i32);
                }
                break;
            }
            if IsDialogMessageW(dlg, &mut msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        EnableWindow(self.hwnd, 1);
        DestroyWindow(dlg);
        SetForegroundWindow(self.hwnd);
        SetFocus(self.list);
        INPUT.with(|s| s.borrow_mut().result.take())
    }

    /// Show the added folders in their list (one row each).
    unsafe fn fill_folders(&self, folders: &[String]) {
        SendMessageW(self.c.folders, LB_RESETCONTENT, 0, 0);
        for f in folders {
            SendMessageW(self.c.folders, LB_ADDSTRING, 0, wide(f).as_ptr() as LPARAM);
        }
        self.update_folder_buttons();
    }

    /// "Remove" works on the selected folder only.
    unsafe fn update_folder_buttons(&self) {
        let selected = SendMessageW(self.c.folders, LB_GETCURSEL, 0, 0) >= 0;
        EnableWindow(self.c.remove_folder, selected as BOOL);
    }

    /// Folders taken off the list: their values leave the playlist and the favourites, then the
    /// library is scanned again. Nothing on disk is touched.
    unsafe fn folders_removed(&mut self, removed: &[String]) {
        for dir in removed {
            library::drop_under(&mut self.playlist, dir);
            library::drop_under(&mut self.favorites, dir);
            settings::drop_folder(&mut self.categories, dir);
            if self.last_preview.as_deref().is_some_and(|v| library::is_under(v, dir)) {
                self.last_preview = None;
            }
        }
        self.rebuild_library();
        self.update_hint();
        self.update_favorite();
        self.show_windmill_rows();
        self.update_folder_buttons();
    }

    /// Scan the library for the folders now in the list. The pictures already made are carried
    /// over by value; a new store takes the place of the old one, so pictures a helper thread
    /// still makes for the old list cannot land on the wrong entry.
    unsafe fn rebuild_library(&mut self) {
        let mut s = self.settings.clone();
        s.folders = list_texts(self.c.folders);
        // The schedule's choices are indexes into the list: they are looked up again by value.
        let scheduled: Vec<Option<String>> = (0..2)
            .map(|k| usize::try_from(SendMessageW(self.c.sched_entry[k], CB_GETCURSEL, 0, 0)).ok().and_then(|i| self.entries.get(i)).map(|e| e.value.clone()))
            .collect();
        let fresh = library::scan(&s);
        let old = self.thumbs.lock().map(|v| v.clone()).unwrap_or_default();
        let pics: Vec<Option<Vec<u8>>> = fresh
            .iter()
            .map(|e| self.entries.iter().position(|o| o.value.eq_ignore_ascii_case(&e.value)).and_then(|i| old.get(i).cloned().flatten()))
            .collect();
        self.entries = fresh;
        self.thumbs = Arc::new(Mutex::new(pics));
        self.fill_list();
        self.fill_schedule_entries();
        for (k, value) in scheduled.iter().enumerate() {
            let row = value.as_deref().and_then(|v| self.entries.iter().position(|e| e.value.eq_ignore_ascii_case(v))).unwrap_or(0);
            SendMessageW(self.c.sched_entry[k], CB_SETCURSEL, row, 0);
        }
        thumbs::spawn(self.entries.clone(), 0, self.hwnd, self.thumbs.clone(), self.settings.clone());
    }

    /// Add entries (dropped or picked) unless they are there; returns the index of the first.
    unsafe fn add_entries(&mut self, new: Vec<Entry>) -> Option<usize> {
        let first_new = self.entries.len();
        let mut first = None;
        for e in new {
            match self.entries.iter().position(|x| x.value.eq_ignore_ascii_case(&e.value)) {
                Some(i) => {
                    first.get_or_insert(i);
                }
                None => {
                    first.get_or_insert(self.entries.len());
                    self.entries.push(e);
                }
            }
        }
        if self.entries.len() > first_new {
            self.fill_list();
            self.fill_schedule_entries();
            thumbs::spawn(self.entries.clone(), first_new, self.hwnd, self.thumbs.clone(), self.settings.clone());
        }
        first
    }

    unsafe fn pick(&mut self, index: usize) {
        let Some(v) = self.entries.get(index).map(|e| e.value.clone()) else { return };
        if self.playlist_mode {
            // Dropped or added files join the playlist.
            if !self.playlist.iter().any(|p| p.eq_ignore_ascii_case(&v)) {
                self.toggle(index);
            }
            return;
        }
        let m = if self.mode == 1 { self.target } else { 0 };
        if self.picks.len() <= m {
            self.picks.resize(m + 1, v.clone());
        }
        self.picks[m] = v;
        self.select_current();
        self.update_favorite();
        self.show_windmill_rows();
        self.changed();
    }

    unsafe fn fill_schedule_entries(&mut self) {
        for k in 0..2 {
            let c = self.c.sched_entry[k];
            let sel = SendMessageW(c, CB_GETCURSEL, 0, 0);
            SendMessageW(c, CB_RESETCONTENT, 0, 0);
            for e in &self.entries {
                SendMessageW(c, CB_ADDSTRING, 0, wide(&e.title).as_ptr() as LPARAM);
            }
            SendMessageW(c, CB_SETCURSEL, sel.max(0) as usize, 0);
        }
    }

    // ---- settings <-> controls -----------------------------------------------------------------

    /// Put `s` into the controls. Values the lists do not offer (edited by hand) are added.
    unsafe fn show(&mut self, s: &Settings, autostart: bool) {
        let refresh = self.refresh;
        for (f, c, values) in &mut self.c.combos {
            let current = f.get(s);
            *values = f.values();
            if !values.iter().any(|v| (v - current).abs() < 1e-6) {
                values.push(current);
            }
            SendMessageW(*c, CB_RESETCONTENT, 0, 0);
            for v in values.iter() {
                SendMessageW(*c, CB_ADDSTRING, 0, wide(&f.text(*v, refresh)).as_ptr() as LPARAM);
            }
            let sel = values.iter().position(|v| (v - current).abs() < 1e-6).unwrap_or(0);
            SendMessageW(*c, CB_SETCURSEL, sel, 0);
        }
        // Make sure every wallpaper the settings name is in the list.
        let mut named: Vec<String> = vec![s.wallpaper.clone()];
        named.extend(s.monitor_wallpapers.iter().cloned());
        named.extend(s.playlist.iter().cloned());
        named.extend(s.schedule.iter().map(|e| e.1.clone()));
        for v in named {
            if !self.entries.iter().any(|e| e.value.eq_ignore_ascii_case(&v)) {
                if let Some(e) = library::find(&self.entries, &v) {
                    self.entries.push(e);
                }
            }
        }
        self.mode = if self.monitors > 1 { s.monitor_mode.min(2) } else { 0 };
        self.target = 0;
        self.picks = vec![s.wallpaper.clone()];
        if self.mode == 1 {
            self.picks.extend((1..self.monitors).map(|i| s.wallpaper_for(i).to_string()));
        }
        self.playlist = s.playlist.clone();
        self.favorites = s.favorites.clone();
        self.collapsed = s.collapsed.clone();
        self.categories = s.categories.clone();
        self.groups.clear(); // the old groups must not overwrite what was just loaded
        // A "playlist" of one never changes: that is one wallpaper.
        self.playlist_mode = s.playlist.len() > 1 && s.playlist_minutes > 0;
        let set_sel = |h: HWND, i: usize| SendMessageW(h, CB_SETCURSEL, i, 0);
        let check = |h: HWND, on: bool| SendMessageW(h, BM_SETCHECK, on as usize, 0);
        set_sel(self.c.playlist_minutes, PLAYLIST_MINUTES.iter().position(|&m| m >= s.playlist_minutes.max(1)).unwrap_or(3));
        if s.playlist_minutes == 0 {
            set_sel(self.c.playlist_minutes, PLAYLIST_MINUTES.iter().position(|&m| m == 15).unwrap_or(0));
        }
        check(self.c.shuffle, s.shuffle);
        check(self.c.show_progress, s.progress);
        set_sel(self.c.parkour_speed, s.parkour_speed.min(2) as usize);
        set_sel(self.c.parkour_theme, s.parkour_theme.min(3) as usize);
        SetWindowTextW(self.c.parkour_seed, wide(&s.parkour_seed.map_or(String::new(), |v| v.to_string())).as_ptr());
        check(self.c.sound, s.sound);
        set_sel(self.c.volume, VOLUMES.iter().position(|&v| v >= s.volume).unwrap_or(VOLUMES.len() - 1));
        set_sel(self.c.instrument, s.instrument as usize);
        check(self.c.only_free, s.sound_only_free);
        check(self.c.only_focus, s.sound_only_focus);
        check(self.c.sound_yield, s.sound_yield);
        set_sel(self.c.fade, FADES.iter().position(|&f| f >= s.fade - 1e-3).unwrap_or(2));
        check(self.c.schedule, !s.schedule.is_empty());
        self.fill_schedule_entries();
        for k in 0..2 {
            let (time, value) = s.schedule.get(k).map_or_else(
                || (if k == 0 { 7 * 60 } else { 20 * 60 }, library::WINDMILL.to_string()),
                |e| (e.0, e.1.clone()),
            );
            SetWindowTextW(self.c.sched_time[k], wide(&format_time(time)).as_ptr());
            let i = self.entries.iter().position(|e| e.value.eq_ignore_ascii_case(&value)).unwrap_or(0);
            set_sel(self.c.sched_entry[k], i);
        }
        self.fill_folders(&s.folders);
        set_sel(self.c.fit, s.fit.min(1) as usize);
        set_sel(self.c.battery, s.battery as usize);
        check(self.c.pause_covered, s.pause_when_covered);
        check(self.c.pause_remote, s.pause_remote);
        SetWindowTextW(self.c.programs, wide(&s.pause_programs.join("; ")).as_ptr());
        check(self.c.static_native, s.static_native);
        check(self.c.mouse, s.mouse);
        check(self.c.hotkeys, s.hotkeys);
        set_sel(self.c.language, s.language as usize);
        set_sel(self.c.design, s.design as usize);
        check(self.c.updates, s.update_check);
        check(self.c.update_auto, s.update_auto);
        check(self.c.update_previews, s.update_previews);
        check(self.c.autostart, autostart);
        self.update_mode();
    }

    unsafe fn read(&self) -> Settings {
        let mut s = self.settings.clone();
        s.monitor_mode = self.mode;
        s.monitor_wallpapers = if self.mode == 1 { self.picks.iter().skip(1).cloned().collect() } else { Vec::new() };
        for (f, c, values) in &self.c.combos {
            let sel = SendMessageW(*c, CB_GETCURSEL, 0, 0);
            if let Some(v) = usize::try_from(sel).ok().and_then(|i| values.get(i)) {
                f.set(&mut s, *v);
            }
        }
        let sel = |h: HWND| SendMessageW(h, CB_GETCURSEL, 0, 0).max(0) as usize;
        s.progress = self.checked(self.c.show_progress);
        s.sound = self.checked(self.c.sound);
        s.volume = VOLUMES[sel(self.c.volume).min(VOLUMES.len() - 1)];
        s.instrument = sel(self.c.instrument) as u32;
        s.sound_only_free = self.checked(self.c.only_free);
        s.sound_only_focus = self.checked(self.c.only_focus);
        s.sound_yield = self.checked(self.c.sound_yield);
        // The playlist is kept when "one wallpaper" is chosen, it only stops changing.
        s.playlist = self.playlist.clone();
        s.favorites = self.favorites.clone();
        s.collapsed = self.collapsed_now();
        s.categories = self.categories.clone();
        let first = self.picks.first().cloned().unwrap_or_else(|| library::WINDMILL.into());
        if self.playlist_mode && !s.playlist.is_empty() {
            s.playlist_minutes = PLAYLIST_MINUTES[sel(self.c.playlist_minutes).min(PLAYLIST_MINUTES.len() - 1)];
            // It starts with the picked wallpaper if that is in it, else with its first.
            s.wallpaper = if s.playlist.iter().any(|p| p.eq_ignore_ascii_case(&first)) { first } else { s.playlist[0].clone() };
        } else {
            s.playlist_minutes = 0;
            s.wallpaper = first;
        }
        s.shuffle = self.checked(self.c.shuffle);
        s.fade = FADES[sel(self.c.fade).min(FADES.len() - 1)];
        s.schedule = Vec::new();
        if self.checked(self.c.schedule) {
            for k in 0..2 {
                let time = parse_time(&text(self.c.sched_time[k])).unwrap_or(if k == 0 { 7 * 60 } else { 20 * 60 });
                if let Some(e) = self.entries.get(sel(self.c.sched_entry[k])) {
                    s.schedule.push((time, e.value.clone()));
                }
            }
        }
        s.folders = list_texts(self.c.folders);
        s.fit = sel(self.c.fit) as u32;
        s.parkour_speed = sel(self.c.parkour_speed).min(2) as u32;
        s.parkour_theme = sel(self.c.parkour_theme).min(3) as u32;
        s.parkour_seed = text(self.c.parkour_seed).trim().parse().ok();
        s.battery = sel(self.c.battery) as u32;
        s.pause_when_covered = self.checked(self.c.pause_covered);
        s.pause_remote = self.checked(self.c.pause_remote);
        s.pause_programs = text(self.c.programs).split([';', ',']).map(str::trim).filter(|x| !x.is_empty()).map(String::from).collect();
        s.static_native = self.checked(self.c.static_native);
        s.mouse = self.checked(self.c.mouse);
        s.hotkeys = self.checked(self.c.hotkeys);
        s.language = sel(self.c.language) as u32;
        s.design = sel(self.c.design) as u32;
        s.update_check = self.checked(self.c.updates);
        s.update_auto = self.checked(self.c.update_auto);
        s.update_previews = self.checked(self.c.update_previews);
        s.clamp();
        s
    }

    /// Reset only controls on the selected page, leaving external switches and other pages alone.
    unsafe fn reset_page(&mut self) {
        let d = Settings::default();
        let select = |h: HWND, i: usize| { SendMessageW(h, CB_SETCURSEL, i, 0); };
        let check = |h: HWND, b: bool| { SendMessageW(h, BM_SETCHECK, b as usize, 0); };
        match self.tab_index {
            0 => {
                select(self.c.fit, d.fit as usize);
                for (field, control, values) in &self.c.combos {
                    let wanted = field.get(&d);
                    if let Some(i) = values.iter().position(|v| (v - wanted).abs() < 1e-6) { select(*control, i); }
                }
                check(self.c.show_progress, d.progress);
                select(self.c.parkour_speed, d.parkour_speed as usize);
                select(self.c.parkour_theme, d.parkour_theme as usize);
                SetWindowTextW(self.c.parkour_seed, wide("").as_ptr());
            }
            1 => {
                check(self.c.sound, d.sound);
                select(self.c.volume, VOLUMES.iter().position(|&v| v == d.volume).unwrap_or(0));
                select(self.c.instrument, d.instrument as usize);
                check(self.c.only_free, d.sound_only_free);
                check(self.c.only_focus, d.sound_only_focus);
                check(self.c.sound_yield, d.sound_yield);
            }
            2 => {
                select(self.c.fade, FADES.iter().position(|&v| (v - d.fade).abs() < 1e-6).unwrap_or(0));
                check(self.c.schedule, false);
                SetWindowTextW(self.c.sched_time[0], wide("07:00").as_ptr());
                SetWindowTextW(self.c.sched_time[1], wide("20:00").as_ptr());
                select(self.c.sched_entry[0], 0);
                select(self.c.sched_entry[1], 0);
                let removed = list_texts(self.c.folders);
                SendMessageW(self.c.folders, LB_RESETCONTENT, 0, 0);
                self.folders_removed(&removed);
            }
            3 => {
                select(self.c.battery, d.battery as usize);
                check(self.c.pause_covered, d.pause_when_covered);
                check(self.c.pause_remote, d.pause_remote);
                SetWindowTextW(self.c.programs, wide("").as_ptr());
                check(self.c.static_native, d.static_native);
                check(self.c.mouse, d.mouse);
                check(self.c.hotkeys, d.hotkeys);
                select(self.c.language, d.language as usize);
                select(self.c.design, d.design as usize);
                check(self.c.updates, d.update_check);
                check(self.c.update_auto, d.update_auto);
                check(self.c.update_previews, d.update_previews);
                crate::theme::refresh(d.design);
                self.apply_theme();
            }
            _ => {}
        }
    }

    unsafe fn apply_theme(&self) {
        crate::theme::redraw(self.hwnd);
        crate::launcher_preview::refresh_theme();
        let (bg, text) = if crate::theme::dark(false) { (crate::theme::BACKGROUND, crate::theme::TEXT) } else { (GetSysColor(COLOR_WINDOW), GetSysColor(8)) };
        SendMessageW(self.list, 0x1001, 0, bg as isize); // LVM_SETBKCOLOR
        SendMessageW(self.list, 0x1026, 0, bg as isize); // LVM_SETTEXTBKCOLOR
        SendMessageW(self.list, 0x1024, 0, text as isize); // LVM_SETTEXTCOLOR
        InvalidateRect(self.list, std::ptr::null(), 1);
    }

    unsafe fn checked(&self, h: HWND) -> bool {
        SendMessageW(h, BM_GETCHECK, 0, 0) as usize == BST_CHECKED
    }

    /// Something was changed: while the wallpaper runs it is saved and shown shortly after
    /// (a moment later, so typing or quick clicks are taken together).
    unsafe fn changed(&mut self) {
        self.dirty = true;
        if RUNNING.load(Ordering::Relaxed) && !self.outdated {
            SetTimer(self.hwnd, TIMER_APPLY, 300, std::ptr::null());
        }
    }

    /// Save and show the changes in the running wallpaper.
    unsafe fn apply_live(&mut self) {
        KillTimer(self.hwnd, TIMER_APPLY);
        if !self.dirty || install::running() == 0 {
            return;
        }
        let s = self.read();
        if s == self.settings {
            self.dirty = false;
            return;
        }
        if let Err(e) = s.save(&settings::path()) {
            message_box(self.hwnd, &format!("{}\n{e}", tr("Die Einstellungen konnten nicht gespeichert werden:", "The settings could not be saved:")), MB_OK | MB_ICONERROR);
            return;
        }
        if s.language != self.settings.language {
            // The window keeps its language until reopened, the shortcut and entry change now.
            install::refresh_entries(s.language);
        }
        self.settings = s;
        self.dirty = false;
        install::reload_settings();
        self.note = Some(tr("Gespeichert.", "Saved."));
        self.refresh_status();
    }

    // ---- updates -------------------------------------------------------------------------------

    unsafe fn show_update_state(&self) {
        let (button, status, enabled) = update_texts(&self.update_state);
        SetWindowTextW(self.update_button, wide(&button).as_ptr());
        SetWindowTextW(self.update_status, wide(&status).as_ptr());
        EnableWindow(self.update_button, enabled as BOOL);
    }

    /// Opening the window looks for a new version too (switched on, not too often, not on a
    /// metered connection), quietly: the line only changes when there is one.
    unsafe fn update_check_on_open(&mut self) {
        if !update::due(&self.settings) || update::metered() {
            return;
        }
        // Remember the check in the file right away, like the wallpaper does.
        let path = settings::path();
        if path.exists() {
            let mut s = Settings::load(&path);
            s.update_checked = update::now_unix();
            let _ = s.save(&path);
            self.settings.update_checked = s.update_checked;
        }
        self.start_update_check();
    }

    unsafe fn start_update_check(&mut self) {
        self.update_state = UpdateState::Checking;
        self.show_update_state();
        let (slot, hwnd) = (self.update_slot.clone(), self.hwnd);
        update::spawn_check(self.checked(self.c.update_previews), move |result| {
            if let Ok(mut s) = slot.lock() {
                *s = Some(UpdateDone::Checked(result));
            }
            PostMessageW(hwnd, WM_UPDATE_DONE, 0, 0);
        });
    }

    unsafe fn update_button_pressed(&mut self) {
        let UpdateState::Found(info) = self.update_state.clone() else {
            self.start_update_check();
            return;
        };
        let text = format!(
            "{} {} → {}\n\n{}",
            tr("Windmühle aktualisieren?", "Update the wallpaper?"),
            install::VERSION,
            info.version,
            tr(
                "Die neue Version wird von GitHub geladen, geprüft und installiert; der Hintergrund startet danach neu. Deine Einstellungen bleiben, dieses Fenster schließt sich.",
                "The new version is downloaded from GitHub, checked and installed; the wallpaper starts again afterwards. Your settings stay; this window closes.",
            )
        );
        if message_box(self.hwnd, &text, MB_YESNO | MB_ICONQUESTION) != IDYES {
            return;
        }
        // Changes not saved yet go into the file first, so the update keeps them.
        if self.dirty {
            let s = self.read();
            if s.save(&settings::path()).is_ok() {
                self.settings = s;
                self.dirty = false;
                install::reload_settings();
            }
        }
        self.update_state = UpdateState::Downloading(info.version.clone());
        self.show_update_state();
        let (slot, hwnd) = (self.update_slot.clone(), self.hwnd);
        update::download_in_background(info, move |result| {
            if let Ok(mut s) = slot.lock() {
                *s = Some(UpdateDone::Downloaded(result));
            }
            PostMessageW(hwnd, WM_UPDATE_DONE, 0, 0);
        });
    }

    unsafe fn update_done(&mut self) {
        let Some(done) = self.update_slot.lock().ok().and_then(|mut s| s.take()) else { return };
        match done {
            UpdateDone::Checked(Ok(Some(info))) => self.update_state = UpdateState::Found(info),
            UpdateDone::Checked(Ok(None)) => self.update_state = UpdateState::Current,
            UpdateDone::Checked(Err(e)) => self.update_state = UpdateState::Failed(e),
            UpdateDone::Downloaded(result) => match result.and_then(|file| update::start_installer(&file)) {
                Ok(()) => {
                    // The new version stops the wallpaper, installs itself and starts it again.
                    DestroyWindow(self.hwnd);
                    return;
                }
                Err(e) => {
                    self.update_state = UpdateState::Failed(e.clone());
                    message_box(self.hwnd, &format!("{}\n{e}", tr("Das Update ging nicht:", "The update failed:")), MB_OK | MB_ICONERROR);
                }
            },
        }
        self.show_update_state();
    }

    unsafe fn refresh_status(&mut self) {
        let running = install::running() != 0;
        RUNNING.store(running, Ordering::Relaxed);
        let mut text = if !running {
            tr("○  Läuft gerade nicht. „Starten“ zeigt deine Auswahl als Hintergrund.", "○  Not running. \"Start\" shows your choice as the wallpaper.").to_string()
        } else if self.outdated {
            tr("●  Eine ältere Version läuft. „Übernehmen“ ersetzt sie durch diese.", "●  An older version is running. \"Apply\" replaces it with this one.").to_string()
        } else {
            tr("●  Läuft. Jede Änderung wird sofort übernommen.", "●  Running. Every change is applied at once.").to_string()
        };
        if let Some(note) = self.note {
            text = format!("{text}  {note}");
        }
        SetWindowTextW(self.status, wide(&text).as_ptr());
        let button = if !running {
            tr("Starten", "Start")
        } else if self.outdated {
            tr("Übernehmen", "Apply")
        } else {
            tr("Fertig", "Done")
        };
        SetWindowTextW(self.start, wide(button).as_ptr());
        EnableWindow(self.stop, running as BOOL);
        EnableWindow(self.uninstall, install::is_installed() as BOOL);
        let hint = if install::is_installed() {
            tr("Das Symbol unten rechts in der Taskleiste hat ein Menü mit vielen dieser Einstellungen.", "The icon at the bottom right of the taskbar has a menu with many of these settings.")
        } else {
            tr("„Starten“ richtet alles für dein Benutzerkonto ein (ohne Adminrechte).", "\"Start\" sets everything up for your user account (no admin rights).")
        };
        SetWindowTextW(self.hint, wide(hint).as_ptr());
        let cat = crate::katze::wanted();
        if self.c.cat_seen != Some(cat) {
            self.c.cat_seen = Some(cat);
            SendMessageW(self.c.cat, BM_SETCHECK, cat as usize, 0);
        }
    }

    unsafe fn handle(&mut self, m: Msg) {
        match m {
            Msg::Theme => {
                crate::theme::refresh(SendMessageW(self.c.design, CB_GETCURSEL, 0, 0).max(0) as u32);
                self.apply_theme();
            }
            Msg::Timer(TIMER_APPLY) => self.apply_live(),
            Msg::Timer(_) => {
                let stamp = settings::stamp(&settings::path());
                if stamp != self.theme_stamp {
                    self.theme_stamp = stamp;
                    let saved = Settings::load(&settings::path()).design;
                    let selected = SendMessageW(self.c.design, CB_GETCURSEL, 0, 0).max(0) as u32;
                    if selected == self.settings.design && saved != selected {
                        self.settings.design = saved;
                        SendMessageW(self.c.design, CB_SETCURSEL, saved as usize, 0);
                        crate::theme::refresh(saved);
                        self.apply_theme();
                    }
                }
                let running = install::running() != 0;
                if running != RUNNING.load(Ordering::Relaxed) {
                    self.note = None;
                    self.refresh_status();
                }
            }
            Msg::Tab => {
                let i = SendMessageW(self.tab, TCM_GETCURSEL, 0, 0).max(0) as usize;
                self.select_tab(i);
            }
            Msg::Thumb(i) => {
                let pic = self.thumbs.lock().ok().and_then(|v| v.get(i).cloned().flatten());
                if let Some(pic) = pic {
                    if i < self.entries.len() {
                        let bmp = CreateBitmap(thumbs::W as i32, thumbs::H as i32, 1, 32, pic.as_ptr() as *const std::ffi::c_void);
                        ImageList_Replace(self.images, i as i32, bmp, 0);
                        DeleteObject(bmp);
                        if let Some(row) = self.visible.iter().position(|&n| n == i) {
                            SendMessageW(self.list, LVM_REDRAWITEMS, row, row as isize);
                        }
                    }
                }
            }
            Msg::ListChanged { item, new, old } => {
                if item < 0 {
                    return;
                }
                let Some(&i) = self.visible.get(item as usize) else { return };
                if self.playlist_mode {
                    if new & LVIS_SELECTED != 0 && old & LVIS_SELECTED == 0 {
                        self.last_preview = self.entries.get(i).map(|e| e.value.clone());
                        self.update_hint();
                        self.update_favorite();
                    }
                    // The space bar ticks or unticks (clicks come as Msg::Clicked).
                    let (now, was) = ((new & LVIS_STATEIMAGEMASK) >> 12, (old & LVIS_STATEIMAGEMASK) >> 12);
                    if now != was && now != 0 && was != 0 {
                        let v = self.entries.get(i).map(|e| e.value.clone()).unwrap_or_default();
                        self.last_preview = Some(v.clone());
                        if now == 2 {
                            if !self.playlist.iter().any(|p| p.eq_ignore_ascii_case(&v)) {
                                self.playlist.push(v);
                            }
                        } else {
                            self.playlist.retain(|p| !p.eq_ignore_ascii_case(&v));
                        }
                        self.update_hint();
                        self.show_windmill_rows();
                        self.changed();
                    }
                } else if new & LVIS_SELECTED != 0 && old & LVIS_SELECTED == 0 {
                    self.pick(i);
                }
            }
            Msg::ContextMenu { x, y } => self.context_menu(x, y),
            Msg::DragStart(item) => {
                match self.visible.get(item as usize) {
                    Some(&i) if GetKeyState(VK_LBUTTON) < 0 => {
                        self.drag = Some((i, None));
                        self.drag_move();
                    }
                    _ => self.drag_end(false),
                }
            }
            Msg::DragMove => self.drag_move(),
            Msg::DragEnd(drop) => self.drag_end(drop),
            Msg::Clicked(item) => {
                if self.playlist_mode && item >= 0 {
                    if let Some(&i) = self.visible.get(item as usize) { self.toggle(i); }
                }
            }
            Msg::Command(ID_MODE_ONE) | Msg::Command(ID_MODE_PLAYLIST) => {
                let on = matches!(m, Msg::Command(ID_MODE_PLAYLIST));
                if on != self.playlist_mode {
                    self.playlist_mode = on;
                    if on && self.playlist.is_empty() {
                        // Start the playlist with what runs now.
                        if let Some(p) = self.picks.first().cloned() {
                            self.playlist.push(p);
                        }
                    }
                    self.update_mode();
                    self.changed();
                }
            }
            Msg::Command(id) if (ID_TARGET..ID_TARGET + self.monitors as u32 + 2).contains(&id) => {
                self.choose_target((id - ID_TARGET) as usize);
            }
            Msg::Command(ID_MONITOR_MAP) => open_monitor_map(self.hwnd, &self.monitor_devices, self.scale),
            Msg::Command(ID_PAGE_DEFAULTS) => {
                let prompt = tr("Diesen Abschnitt auf die Standardwerte zurücksetzen? Andere Abschnitte bleiben erhalten. Autostart und Katze werden nicht geändert.", "Reset this section to defaults? Other sections are preserved. Autostart and the cat are not changed.");
                if message_box(self.hwnd, prompt, MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES {
                    SUPPRESS_COMMANDS.set(true);
                    self.reset_page();
                    SUPPRESS_COMMANDS.set(false);
                    self.changed();
                }
            }
            Msg::Command(ID_MOVE_UP) | Msg::Command(ID_MOVE_DOWN) => {
                let delta = if matches!(m, Msg::Command(ID_MOVE_UP)) { -1 } else { 1 };
                if let Some(value) = self.playlist_selection().map(str::to_owned) {
                    if move_playlist(&mut self.playlist, &value, delta) { self.update_hint(); self.changed(); }
                }
            }
            Msg::Command(ID_FAVORITE) => {
                if let Some(value) = self.selected_value().map(str::to_owned) {
                    if self.checked(self.favorite) {
                        if !self.favorites.iter().any(|v| v.eq_ignore_ascii_case(&value)) { self.favorites.push(value); }
                    } else { self.favorites.retain(|v| !v.eq_ignore_ascii_case(&value)); }
                    self.fill_list();
                    self.changed();
                }
            }
            Msg::Command(ID_PREVIEW) => {
                let m = if self.mode == 1 { self.target } else { 0 };
                let value = if self.playlist_mode { self.last_preview.as_ref().or_else(|| self.playlist.first()) } else { self.picks.get(m) };
                if let Some(value) = value {
                    if let Err(e) = crate::launcher_preview::open(self.hwnd, value, &self.read()) {
                        message_box(self.hwnd, &e, MB_OK | MB_ICONINFORMATION);
                    }
                }
            }
            Msg::Command(ID_CAT) => {
                if self.checked(self.c.cat) {
                    let exe = if install::is_installed() { install::installed_exe() } else { std::env::current_exe().unwrap_or_default() };
                    if let Err(e) = crate::katze::start(&exe) {
                        message_box(self.hwnd, &e, MB_OK | MB_ICONWARNING);
                    }
                } else {
                    crate::katze::set_wanted(false);
                    crate::katze::stop();
                }
            }
            Msg::Command(ID_AUTOSTART) => {
                if install::is_installed() {
                    let exe = install::installed_exe();
                    let on = self.checked(self.c.autostart);
                    if !install::set_autostart(if on { Some(&exe) } else { None }) {
                        message_box(self.hwnd, tr("Der Autostart-Eintrag konnte nicht geändert werden.", "The autostart entry could not be changed."), MB_OK | MB_ICONWARNING);
                    }
                }
            }
            Msg::Search | Msg::ComboChanged(ID_FILTER) => self.fill_list(),
            Msg::ComboChanged(ID_DESIGN) => {
                crate::theme::refresh(SendMessageW(self.c.design, CB_GETCURSEL, 0, 0).max(0) as u32);
                self.apply_theme();
                self.changed();
            }
            // Choosing a folder in the list is not a change of the settings.
            Msg::ComboChanged(ID_FOLDERS) => self.update_folder_buttons(),
            Msg::ComboChanged(ID_LANGUAGE) => {
                self.note = Some(tr("Die Sprache gilt beim nächsten Öffnen.", "The language applies the next time this opens."));
                self.refresh_status();
                self.changed();
            }
            Msg::ComboChanged(_) | Msg::Edited => self.changed(),
            Msg::Dropped(files) => {
                let new: Vec<Entry> = files.iter().filter_map(|p| Entry::file(p)).collect();
                if new.is_empty() {
                    message_box(self.hwnd, tr("Das ist kein Video, Bild, GIF, Shader oder Ordner.", "That is no video, image, GIF, shader or folder."), MB_OK | MB_ICONINFORMATION);
                } else if let Some(i) = self.add_entries(new) {
                    self.pick(i);
                }
            }
            Msg::Command(ID_ADD_FILE) => {
                if let Some(e) = pick_file(self.hwnd).and_then(|p| Entry::file(&p)) {
                    if let Some(i) = self.add_entries(vec![e]) {
                        self.pick(i);
                    }
                }
            }
            Msg::Command(ID_ADD_FOLDER) => {
                if let Some(dir) = pick_folder(self.hwnd) {
                    let shown = dir.display().to_string();
                    let mut folders = list_texts(self.c.folders);
                    if !folders.iter().any(|f| f.eq_ignore_ascii_case(&shown)) {
                        SendMessageW(self.c.folders, LB_ADDSTRING, 0, wide(&shown).as_ptr() as LPARAM);
                        folders.push(shown.clone());
                    }
                    if let Some(i) = folders.iter().position(|f| f.eq_ignore_ascii_case(&shown)) {
                        SendMessageW(self.c.folders, LB_SETCURSEL, i, 0);
                    }
                    self.update_folder_buttons();
                    let mut s = self.settings.clone();
                    s.folders = folders;
                    let found: Vec<Entry> = library::scan(&s).into_iter().filter(|e| e.path().is_some_and(|p| p.starts_with(&dir))).collect();
                    self.changed();
                    if let Some(i) = self.add_entries(found) {
                        self.pick(i);
                    }
                }
            }
            Msg::Command(ID_UPDATE_NOW) => self.update_button_pressed(),
            Msg::Update => self.update_done(),
            Msg::Command(ID_REMOVE_FOLDER) => {
                let sel = SendMessageW(self.c.folders, LB_GETCURSEL, 0, 0);
                if let Some(dir) = usize::try_from(sel).ok().and_then(|i| list_text(self.c.folders, i).map(|d| (i, d))) {
                    SendMessageW(self.c.folders, LB_DELETESTRING, dir.0, 0);
                    self.folders_removed(std::slice::from_ref(&dir.1));
                    self.changed();
                    SetFocus(self.c.folders);
                }
            }
            Msg::Command(ID_START) => {
                if RUNNING.load(Ordering::Relaxed) && !self.outdated {
                    self.apply_live();
                    DestroyWindow(self.hwnd);
                } else {
                    self.apply();
                }
            }
            Msg::Command(ID_STOP) => {
                KillTimer(self.hwnd, TIMER_APPLY);
                install::stop_wallpaper();
                self.note = Some(tr("Beendet.", "Stopped."));
                self.refresh_status();
            }
            Msg::Command(ID_DEFAULTS) => {
                let ask = tr(
                    "Alle Einstellungen auf die Standardwerte zurücksetzen?\n\nDer gewählte Hintergrund und deine Ordner bleiben.",
                    "Reset every setting to its default?\n\nThe chosen wallpaper and your folders stay.",
                );
                if message_box(self.hwnd, ask, MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES {
                    let cur = self.read();
                    let d = Settings { seed: self.settings.seed, wallpaper: cur.wallpaper, folders: cur.folders, collapsed: cur.collapsed, categories: cur.categories, ..Settings::default() };
                    SUPPRESS_COMMANDS.set(true);
                    self.show(&d, true);
                    SUPPRESS_COMMANDS.set(false);
                    self.changed();
                }
            }
            Msg::Command(ID_UNINSTALL) => {
                if confirm_uninstall(self.hwnd) {
                    install::uninstall();
                    message_box(self.hwnd, tr("Die Windmühle wurde entfernt.", "The wallpaper was removed."), MB_OK | MB_ICONINFORMATION);
                    DestroyWindow(self.hwnd);
                }
            }
            Msg::Command(ID_CLOSE) => {
                if RUNNING.load(Ordering::Relaxed) && !self.outdated {
                    self.apply_live();
                }
                // Folding groups in or out is no change to apply, but it is remembered.
                let folded = self.collapsed_now();
                let path = settings::path();
                if (folded != self.settings.collapsed || self.categories != self.settings.categories) && !self.outdated && path.exists() {
                    let mut s = Settings::load(&path);
                    s.collapsed = folded;
                    s.categories = self.categories.clone();
                    let _ = s.save(&path);
                }
                DestroyWindow(self.hwnd);
            }
            // Tick boxes on the tabs.
            Msg::Command(_) => self.changed(),
        }
    }

    /// Set up (or update) the installed copy, save the settings, then apply them live or start.
    unsafe fn apply(&mut self) {
        KillTimer(self.hwnd, TIMER_APPLY);
        let s = self.read();
        let exe = match install::install() {
            Ok(exe) => exe,
            Err(e) => {
                message_box(self.hwnd, &format!("{}\n{e}", tr("Die Windmühle konnte nicht eingerichtet werden:", "The wallpaper could not be set up:")), MB_OK | MB_ICONERROR);
                return;
            }
        };
        // A wallpaper started from somewhere else (an older copy) makes way for the installed one.
        if install::running_exe().is_some_and(|r| !install::same_exe(&r, &exe)) {
            install::stop_wallpaper();
        }
        // Save only now: a wallpaper that quits writes its own settings on the way out.
        if let Err(e) = s.save(&settings::path()) {
            message_box(self.hwnd, &format!("{}\n{e}", tr("Die Einstellungen konnten nicht gespeichert werden:", "The settings could not be saved:")), MB_OK | MB_ICONERROR);
            return;
        }
        if s.language != self.settings.language {
            crate::i18n::set_language(s.language);
            // The shortcut and the "Apps & Features" entry follow the language.
            install::refresh_entries(s.language);
        }
        self.settings = s;
        let autostart = self.checked(self.c.autostart);
        if !install::set_autostart(if autostart { Some(&exe) } else { None }) {
            message_box(self.hwnd, tr("Der Autostart-Eintrag konnte nicht geändert werden.", "The autostart entry could not be changed."), MB_OK | MB_ICONWARNING);
        }
        if install::running() != 0 {
            install::reload_settings();
            self.note = Some(tr("Übernommen.", "Applied."));
        } else {
            match install::start_wallpaper(&exe) {
                Ok(()) => {
                    self.note = Some(tr("Gestartet.", "Started."));
                    // Show "running" as soon as the wallpaper is up.
                    for _ in 0..40 {
                        if install::running() != 0 {
                            break;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(50));
                    }
                }
                Err(e) => {
                    message_box(self.hwnd, &e, MB_OK | MB_ICONERROR);
                }
            }
        }
        self.outdated = outdated();
        self.refresh_status();
    }
}

/// Whether the running wallpaper is another program than this one (an older version).
fn outdated() -> bool {
    let (Some(running), Ok(me)) = (install::running_exe(), std::env::current_exe()) else { return false };
    if running.to_string_lossy().eq_ignore_ascii_case(&me.to_string_lossy()) {
        return false;
    }
    match (std::fs::read(&running), std::fs::read(&me)) {
        (Ok(a), Ok(b)) => a != b,
        _ => true,
    }
}

fn minutes_short(m: u32) -> String {
    if m >= 60 && m % 60 == 0 {
        format!("{} {} {}", tr("alle", "every"), m / 60, if m == 60 { tr("Stunde", "hour") } else { tr("Stunden", "hours") })
    } else {
        format!("{} {m} min", tr("alle", "every"))
    }
}

/// The text of an edit control.
pub(crate) fn text(h: HWND) -> String {
    unsafe {
        let n = GetWindowTextLengthW(h).max(0) as usize;
        let mut buf = vec![0u16; n + 1];
        GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32);
        from_wide(&buf)
    }
}

/// Ask for a video, image, GIF or shader.
unsafe fn pick_file(owner: HWND) -> Option<PathBuf> {
    let filter: Vec<u16> = format!(
        "{}\0*.mp4;*.m4v;*.webm;*.mkv;*.mov;*.wmv;*.avi;*.gif;*.png;*.jpg;*.jpeg;*.bmp;*.tif;*.tiff;*.webp;*.glsl;*.frag;*.hlsl\0{}\0*.*\0\0",
        tr("Videos, Bilder, GIFs und Shader", "Videos, images, GIFs and shaders"),
        tr("Alle Dateien", "All files")
    )
    .encode_utf16()
    .collect();
    let mut file = vec![0u16; 1024];
    let title = wide(tr("Hintergrund auswählen", "Choose a wallpaper"));
    let mut ofn: OPENFILENAMEW = std::mem::zeroed();
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = owner;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.nFilterIndex = 1;
    ofn.lpstrFile = file.as_mut_ptr();
    ofn.nMaxFile = file.len() as u32;
    ofn.lpstrTitle = title.as_ptr();
    ofn.Flags = OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_HIDEREADONLY;
    (GetOpenFileNameW(&mut ofn) != 0).then(|| PathBuf::from(from_wide(&file)))
}

/// Ask for a folder.
unsafe fn pick_folder(owner: HWND) -> Option<PathBuf> {
    let title = wide(tr("Ordner mit Videos und Bildern auswählen", "Choose a folder with videos and images"));
    let mut name = vec![0u16; 1024];
    let bi = BROWSEINFOW {
        hwndOwner: owner,
        pidlRoot: std::ptr::null(),
        pszDisplayName: name.as_mut_ptr(),
        lpszTitle: title.as_ptr(),
        ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE,
        lpfn: std::ptr::null(),
        lParam: 0,
        iImage: 0,
    };
    let pidl = SHBrowseForFolderW(&bi);
    if pidl.is_null() {
        return None;
    }
    let mut path = vec![0u16; 1024];
    let ok = SHGetPathFromIDListW(pidl, path.as_mut_ptr()) != 0;
    CoTaskMemFree(pidl);
    ok.then(|| PathBuf::from(from_wide(&path)))
}

#[cfg(test)]
mod filter_tests {
    use super::*;

    #[test]
    fn monitor_layout_keeps_negative_and_vertical_positions() {
        let rects = [RECT { left: -1920, top: 0, right: 0, bottom: 1080 }, RECT { left: 0, top: -1080, right: 1920, bottom: 0 }];
        let layout = monitor_layout(&rects, 520, 285).unwrap();
        assert!(layout[0].left < layout[1].left);
        assert!(layout[0].top > layout[1].top);
        assert!(monitor_layout(&[rects[0], rects[0]], 520, 285).is_none());
    }

    #[test]
    fn playlist_order_moves_without_losing_entries() {
        let mut values = vec!["one".to_string(), "two".to_string(), "three".to_string()];
        assert!(move_playlist(&mut values, "TWO", -1));
        assert_eq!(values, ["two", "one", "three"]);
        assert!(!move_playlist(&mut values, "two", -1));
        assert!(move_playlist(&mut values, "two", 1));
        assert_eq!(values, ["one", "two", "three"]);
        assert!(!move_playlist(&mut values, "missing", 1));
    }

    #[test]
    fn search_and_type_both_limit_results() {
        let entry = Entry { title: "Sunny Forest".into(), kind: Kind::Image, source: "", value: "C:\\pictures\\Forest.png".into(), preview: None };
        assert!(matches_filter(&entry, "forest", 4, &[]));
        assert!(matches_filter(&entry, "pictures", 0, &[]));
        assert!(!matches_filter(&entry, "ocean", 4, &[]));
        assert!(!matches_filter(&entry, "forest", 3, &[]));
        assert!(!matches_filter(&entry, "", 7, &[]));
        assert!(matches_filter(&entry, "forest", 7, &[entry.value.to_uppercase()]));
    }
}

#[cfg(test)]
mod language_tests {
    use super::language_for_answer;

    #[test]
    fn answer_maps_to_language_setting() {
        assert_eq!(language_for_answer(true), 1);
        assert_eq!(language_for_answer(false), 2);
    }
}
