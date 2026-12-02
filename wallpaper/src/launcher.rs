//! The settings window ("launcher"). It opens when the exe is started without arguments
//! (double-click, Start menu, "Einstellungen …" in the tray menu).
//!
//! Left: every wallpaper as a preview picture (a tick puts it into the playlist), files and
//! folders can be dropped onto the window. Right: tabs for the windmill, sound, changing
//! wallpapers and the system. "Starten" sets the wallpaper up for the current user (see
//! [`crate::install`]), saves the settings and starts it; while it runs the same button
//! applies changes live.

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
use crate::win32::*;

const CLASS: &str = "WindmillLauncher";
const TIMER_REFRESH: usize = 1;

const ID_START: u32 = IDOK;
const ID_CLOSE: u32 = IDCANCEL;
const ID_STOP: u32 = 10;
const ID_DEFAULTS: u32 = 11;
const ID_UNINSTALL: u32 = 12;
const ID_FIELD: u32 = 100;
const ID_LIST: u32 = 300;
const ID_FOR_MONITOR: u32 = 301;
const ID_TAB: u32 = 302;
const ID_ADD_FILE: u32 = 303;
const ID_ADD_FOLDER: u32 = 304;
const ID_SOUND: u32 = 310;
const ID_MONITOR_MODE: u32 = 311;
const ID_SCHEDULE: u32 = 312;
const ID_OTHER: u32 = 320;

// Layout in 96-dpi pixels (scaled to the system DPI).
const WIDTH: i32 = 920;
const HEIGHT: i32 = 640;
const LIST_X: i32 = 20;
const LIST_Y: i32 = 112;
const LIST_W: i32 = 470;
const LIST_H: i32 = 430;
const TAB_X: i32 = 508;
const TAB_Y: i32 = 84;
const TAB_W: i32 = WIDTH - 20 - TAB_X;
const TAB_H: i32 = 462;
const PAGE_X: i32 = TAB_X + 14;
const PAGE_Y: i32 = TAB_Y + 38;
const ROW_H: i32 = 31;
const LABEL_W: i32 = 130;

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
const PLAYLIST_MINUTES: [u32; 8] = [0, 1, 5, 10, 15, 30, 60, 180];
const FADES: [f32; 5] = [0.0, 0.5, 1.0, 2.0, 3.0];

// ---- window procedure: only queues commands --------------------------------------------------

enum Msg {
    Command(u32),
    ComboChanged(u32),
    ListChanged { item: i32, new: u32, old: u32 },
    Tab,
    Thumb(usize),
    Dropped(Vec<PathBuf>),
    Timer,
}

thread_local! {
    static QUEUE: RefCell<Vec<Msg>> = const { RefCell::new(Vec::new()) };
}
/// Static texts drawn in gray (hints).
static GRAY: Mutex<Vec<isize>> = Mutex::new(Vec::new());
static STATUS: AtomicIsize = AtomicIsize::new(0);
static RUNNING: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// The list is being filled or selected by code: its change notifications are not clicks.
    static FILLING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn gray(h: HWND) {
    if let Ok(mut g) = GRAY.lock() {
        g.push(h);
    }
}

fn push(m: Msg) {
    QUEUE.with(|q| q.borrow_mut().push(m));
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND => {
            // Buttons (and Enter/Esc via IsDialogMessage) send notification code 0.
            let (id, code) = ((wp & 0xFFFF) as u32, (wp >> 16) & 0xFFFF);
            if code == 0 {
                push(Msg::Command(id));
            } else if code == CBN_SELCHANGE {
                push(Msg::ComboChanged(id));
            }
            0
        }
        WM_NOTIFY => {
            let hdr = &*(lp as *const NMHDR);
            if hdr.code == NM_CUSTOMDRAW && hdr.idFrom == ID_LIST as usize {
                return draw_list_item(&*(lp as *const NMCUSTOMDRAW));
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
        WM_THUMB => {
            push(Msg::Thumb(wp));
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
            push(Msg::Timer);
            0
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
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

// ---- the launcher -----------------------------------------------------------------------------

#[derive(Default)]
struct Controls {
    // Windmill tab.
    combos: Vec<(Field, HWND, Vec<f64>)>,
    show_progress: HWND,
    // Sound tab.
    sound: HWND,
    volume: HWND,
    instrument: HWND,
    only_free: HWND,
    only_focus: HWND,
    sound_yield: HWND,
    // Changing tab.
    playlist_minutes: HWND,
    shuffle: HWND,
    fade: HWND,
    schedule: HWND,
    sched_time: [HWND; 2],
    sched_entry: [HWND; 2],
    folders: HWND,
    // System tab.
    monitor_mode: HWND,
    fit: HWND,
    battery: HWND,
    pause_covered: HWND,
    pause_remote: HWND,
    programs: HWND,
    static_native: HWND,
    mouse: HWND,
    hotkeys: HWND,
    language: HWND,
    updates: HWND,
    autostart: HWND,
}

/// The list draws its items itself; afterwards the picked one gets a frame in the system's
/// highlight colour, so it stays plain to see while the focus is elsewhere in the window.
unsafe fn draw_list_item(cd: &NMCUSTOMDRAW) -> LRESULT {
    match cd.dwDrawStage {
        CDDS_PREPAINT => CDRF_NOTIFYITEMDRAW,
        CDDS_ITEMPREPAINT => CDRF_NOTIFYPOSTPAINT,
        CDDS_ITEMPOSTPAINT => {
            let state = SendMessageW(cd.hdr.hwndFrom, LVM_GETITEMSTATE, cd.dwItemSpec, LVIS_SELECTED as LPARAM) as u32;
            if state & LVIS_SELECTED != 0 {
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

struct Launcher {
    hwnd: HWND,
    hinst: HINSTANCE,
    scale: f32,
    font: isize,
    refresh: u32,
    /// Settings as last loaded or saved; the fields not shown (seed) come from here.
    settings: Settings,
    entries: Vec<Entry>,
    list: HWND,
    images: isize,
    thumbs: thumbs::Shared,
    for_monitor: HWND,
    monitors: usize,
    /// The chosen wallpaper of each monitor (one entry unless "each its own").
    picks: Vec<String>,
    /// Ticked entries: the playlist.
    playlist: Vec<String>,
    tab: HWND,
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
        let existing = FindWindowW(wide(CLASS).as_ptr(), std::ptr::null());
        if existing != 0 {
            ShowWindow(existing, SW_RESTORE);
            SetForegroundWindow(existing);
            return;
        }
        SetProcessDPIAware();
        CoInitializeEx(std::ptr::null_mut(), 0x2);
        let icc = INITCOMMONCONTROLSEX { dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_STANDARD_CLASSES | ICC_LISTVIEW_CLASSES | ICC_TAB_CLASSES };
        InitCommonControlsEx(&icc);
        let Some(mut l) = Launcher::create() else {
            message_box(0, tr("Das Einstellungsfenster konnte nicht geöffnet werden.", "The settings window could not be opened."), MB_OK | MB_ICONERROR);
            return;
        };
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, 0, 0, 0) > 0 {
            if IsDialogMessageW(l.hwnd, &mut msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            for m in QUEUE.with(|q| std::mem::take(&mut *q.borrow_mut())) {
                l.handle(m);
            }
        }
        ImageList_Destroy(l.images);
    }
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
        let hwnd = CreateWindowExW(WS_EX_CONTROLPARENT, class.as_ptr(), wide(&title).as_ptr(), style, m.left + (m.width() - w) / 2, m.top + (m.height() - h) / 2, w, h, 0, 0, hinst, std::ptr::null_mut());
        if hwnd == 0 {
            return None;
        }
        DragAcceptFiles(hwnd, 1);
        let face = wide("Segoe UI");
        let font = |pt: i32, weight: i32| CreateFontW(-(pt * dpi + 36) / 72, 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr());
        let settings = Settings::load(&settings::path());
        let entries = library::scan(&settings);
        let mut l = Launcher {
            hwnd,
            hinst,
            scale,
            font: font(9, FW_NORMAL),
            refresh: desktop::display_info().1,
            settings,
            entries,
            list: 0,
            images: 0,
            thumbs: Arc::new(Mutex::new(Vec::new())),
            for_monitor: 0,
            monitors: desktop::monitors().len(),
            picks: Vec::new(),
            playlist: Vec::new(),
            tab: 0,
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
        l.select_tab(tab);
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
        let c = CreateWindowExW(ex, wide(class).as_ptr(), wide(text).as_ptr(), WS_CHILD | WS_VISIBLE | style, self.px(x), self.px(y), self.px(w), self.px(h), self.hwnd, id as HMENU, self.hinst, std::ptr::null_mut());
        SendMessageW(c, WM_SETFONT, self.font as WPARAM, 1);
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

        // Left: the wallpapers.
        self.control("STATIC", tr("Hintergrund", "Wallpaper"), SS_LEFT, LIST_X, TAB_Y + 6, 100, 20, 0);
        self.for_monitor = self.control("COMBOBOX", "", CBS_DROPDOWNLIST | WS_TABSTOP, LIST_X + LIST_W - 180, TAB_Y + 2, 180, 200, ID_FOR_MONITOR);
        self.list = self.control_ex(WS_EX_CLIENTEDGE, "SysListView32", "", LVS_ICON | LVS_SINGLESEL | LVS_SHOWSELALWAYS | LVS_AUTOARRANGE | WS_TABSTOP, LIST_X, LIST_Y, LIST_W, LIST_H, ID_LIST);
        SendMessageW(self.list, LVM_SETEXTENDEDLISTVIEWSTYLE, (LVS_EX_CHECKBOXES | LVS_EX_DOUBLEBUFFER) as usize, (LVS_EX_CHECKBOXES | LVS_EX_DOUBLEBUFFER) as isize);
        self.images = ImageList_Create(thumbs::W as i32, thumbs::H as i32, ILC_COLOR32, 64, 32);
        SendMessageW(self.list, LVM_SETIMAGELIST, 0, self.images);
        let spacing = ((thumbs::W as i32 + self.px(48)) & 0xFFFF) | ((thumbs::H as i32 + self.px(40)) << 16);
        SendMessageW(self.list, LVM_SETICONSPACING, 0, spacing as isize);
        let by = LIST_Y + LIST_H + 8;
        self.control("BUTTON", tr("Andere Datei …", "Other file …"), BS_PUSHBUTTON | WS_TABSTOP, LIST_X, by, 130, 28, ID_ADD_FILE);
        self.control("BUTTON", tr("Ordner hinzufügen …", "Add folder …"), BS_PUSHBUTTON | WS_TABSTOP, LIST_X + 138, by, 150, 28, ID_ADD_FOLDER);
        let tip = self.control("STATIC", tr("Haken = Playlist
Dateien hierher ziehen", "Tick = playlist
Drop files here"), SS_RIGHT, LIST_X + 292, by - 2, LIST_W - 292, 36, 0);
        gray(tip);

        // Right: tabs.
        self.tab = self.control("SysTabControl32", "", WS_TABSTOP | WS_CLIPSIBLINGS, TAB_X, TAB_Y, TAB_W, TAB_H, ID_TAB);
        for (i, name) in [tr("Windmühle", "Windmill"), tr("Ton", "Sound"), tr("Wechsel", "Changing"), "System"].iter().enumerate() {
            let mut text = wide(name);
            let item = TCITEMW { mask: TCIF_TEXT, dwState: 0, dwStateMask: 0, pszText: text.as_mut_ptr(), cchTextMax: 0, iImage: -1, lParam: 0 };
            SendMessageW(self.tab, TCM_INSERTITEMW, i, &item as *const TCITEMW as LPARAM);
        }

        // Tab 0: windmill.
        for (row, f) in FIELDS.iter().enumerate() {
            let c = self.row_combo(0, row as i32, f.label(), &[], ID_FIELD + row as u32);
            self.c.combos.push((*f, c, Vec::new()));
        }
        self.c.show_progress = self.row_check(0, FIELDS.len() as i32, tr("Fortschritt anzeigen (Punkte wachsen mit jedem Treffer)", "Show progress (points grow with every hit)"), ID_OTHER);
        self.note_text(
            0,
            FIELDS.len() as i32 + 1,
            tr("Gilt, wenn die Windmühle gezeigt wird – auch in Playlist und Zeitplan.", "Applies whenever the windmill is shown, also in the playlist and schedule."),
            2,
        );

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
        let mins: Vec<String> = PLAYLIST_MINUTES.iter().map(|&m| if m == 0 { tr("Nie", "Never").into() } else { minutes_short(m) }).collect();
        self.c.playlist_minutes = self.row_combo(2, 0, tr("Playlist wechseln", "Change playlist"), &mins, ID_OTHER);
        self.c.shuffle = self.row_check(2, 1, tr("Zufällige Reihenfolge (auch in Diashows)", "Random order (also in slide shows)"), ID_OTHER);
        let fades: Vec<String> = FADES.iter().map(|&f| if f == 0.0 { tr("Hart (kein Überblenden)", "Cut (no crossfade)").into() } else { format!("{} s", number(f as f64)) }).collect();
        self.c.fade = self.row_combo(2, 2, tr("Überblenden", "Crossfade"), &fades, ID_OTHER);
        self.note_text(2, 3, tr("Die Playlist sind die Hintergründe mit Haken in der Liste links.", "The playlist are the wallpapers ticked on the left."), 1);
        self.c.schedule = self.row_check(2, 4, tr("Zeitplan (statt Playlist): ab Uhrzeit dieser Hintergrund", "Schedule (instead of playlist): from this time this wallpaper"), ID_SCHEDULE);
        for k in 0..2 {
            let y = PAGE_Y + (5 + k as i32) * ROW_H;
            let e = self.control_ex(WS_EX_CLIENTEDGE, "EDIT", if k == 0 { "07:00" } else { "20:00" }, ES_AUTOHSCROLL | WS_TABSTOP, PAGE_X + 20, y, 60, 24, 0);
            let c = self.control("COMBOBOX", "", CBS_DROPDOWNLIST | WS_VSCROLL | WS_TABSTOP, PAGE_X + 90, y, TAB_W - 28 - 90, 300, ID_OTHER);
            SendMessageW(c, CB_SETMINVISIBLE, 12, 0);
            self.c.sched_time[k] = e;
            self.c.sched_entry[k] = c;
            self.pages[2].extend([e, c]);
        }
        self.c.folders = self.row_edit(2, 8, tr("Eigene Ordner", "Own folders"), 0);
        self.note_text(2, 9, tr("Mehrere mit | trennen. Jeder Ordner erscheint auch als Diashow.", "Separate several with |. Every folder also appears as a slide show."), 1);

        // Tab 3: system.
        let modes: Vec<String> = [tr("Überall dasselbe", "The same everywhere"), tr("Jeder Monitor eigenes", "Each monitor its own"), tr("Über alle gespannt", "Spanned over all")].iter().map(|s| s.to_string()).collect();
        self.c.monitor_mode = self.row_combo(3, 0, tr("Monitore", "Monitors"), &modes, ID_MONITOR_MODE);
        let fits: Vec<String> = [tr("Füllen (Ränder abschneiden)", "Fill (crop the edges)"), tr("Einpassen (ganzes Bild)", "Fit (whole picture)")].iter().map(|s| s.to_string()).collect();
        self.c.fit = self.row_combo(3, 1, tr("Anpassung", "Fit"), &fits, ID_OTHER);
        let battery: Vec<String> = [tr("Wie am Netz", "As on mains"), tr("Halbe Bildrate", "Half frame rate"), tr("Pausieren", "Pause")].iter().map(|s| s.to_string()).collect();
        self.c.battery = self.row_combo(3, 2, tr("Im Akkubetrieb", "On battery"), &battery, ID_OTHER);
        self.c.pause_covered = self.row_check(3, 3, tr("Ruhen, solange der Desktop verdeckt ist", "Rest while the desktop is covered"), ID_OTHER);
        self.c.pause_remote = self.row_check(3, 4, tr("Ruhen bei Fernzugriff (Remotedesktop)", "Rest in remote desktop sessions"), ID_OTHER);
        self.c.programs = self.row_edit(3, 5, tr("Ruhen bei Programmen", "Rest with programs"), 0);
        self.c.static_native = self.row_check(3, 6, tr("Standbilder an Windows übergeben (0 % CPU)", "Hand still images to Windows (0 % CPU)"), ID_OTHER);
        self.c.mouse = self.row_check(3, 7, tr("Simulationen reagieren auf die Maus", "Simulations react to the mouse"), ID_OTHER);
        self.c.hotkeys = self.row_check(3, 8, tr("Tastenkürzel Strg+Alt+P / N / M", "Hotkeys Ctrl+Alt+P / N / M"), ID_OTHER);
        let langs: Vec<String> = [tr("Wie Windows", "Like Windows"), "Deutsch", "English"].iter().map(|s| s.to_string()).collect();
        self.c.language = self.row_combo(3, 9, tr("Sprache", "Language"), &langs, ID_OTHER);
        self.c.updates = self.row_check(3, 10, tr("Einmal am Tag auf GitHub nach Updates sehen", "Look for updates on GitHub once a day"), ID_OTHER);
        self.c.autostart = self.row_check(3, 11, tr("Mit Windows starten", "Start with Windows"), ID_OTHER);

        // The tab control goes below its pages (the first child is on top otherwise).
        SetWindowPos(self.tab, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        self.hint = self.control("STATIC", "", SS_LEFT, TAB_X, TAB_Y + TAB_H + 6, TAB_W, 36, 0);
        gray(self.hint);
        let y = HEIGHT - 20 - 30;
        self.control("BUTTON", tr("Standardwerte", "Defaults"), BS_PUSHBUTTON | WS_TABSTOP, 20, y, 120, 30, ID_DEFAULTS);
        self.uninstall = self.control("BUTTON", tr("Deinstallieren …", "Uninstall …"), BS_PUSHBUTTON | WS_TABSTOP, 148, y, 130, 30, ID_UNINSTALL);
        self.stop = self.control("BUTTON", tr("Hintergrund beenden", "Stop wallpaper"), BS_PUSHBUTTON | WS_TABSTOP, WIDTH - 20 - 130 - 8 - 160, y, 160, 30, ID_STOP);
        self.start = self.control("BUTTON", tr("Starten", "Start"), BS_DEFPUSHBUTTON | WS_TABSTOP, WIDTH - 20 - 130, y, 130, 30, ID_START);
    }

    unsafe fn select_tab(&mut self, i: usize) {
        for (k, page) in self.pages.iter().enumerate() {
            for &h in page {
                ShowWindow(h, if k == i { SW_SHOW } else { 0 });
            }
        }
    }

    // ---- the list ------------------------------------------------------------------------

    /// Fill the list with every entry (pictures as far as they are made).
    unsafe fn fill_list(&mut self) {
        FILLING.set(true);
        SendMessageW(self.list, LVM_DELETEALLITEMS, 0, 0);
        ImageList_Remove(self.images, -1);
        let blank = vec![40u8; (thumbs::W * thumbs::H * 4) as usize];
        let pics = self.thumbs.lock().map(|v| v.clone()).unwrap_or_default();
        for (i, e) in self.entries.iter().enumerate() {
            let pic = pics.get(i).and_then(|p| p.as_ref()).unwrap_or(&blank);
            let bmp = CreateBitmap(thumbs::W as i32, thumbs::H as i32, 1, 32, pic.as_ptr() as *const std::ffi::c_void);
            ImageList_Add(self.images, bmp, 0);
            DeleteObject(bmp);
            let label = match e.kind {
                Kind::Simulation => e.title.clone(),
                k => format!("{} ({})", e.title, k.label()),
            };
            let mut text = wide(&label);
            let item = LVITEMW {
                mask: LVIF_TEXT | LVIF_IMAGE | LVIF_PARAM,
                iItem: i as i32,
                iSubItem: 0,
                state: 0,
                stateMask: 0,
                pszText: text.as_mut_ptr(),
                cchTextMax: 0,
                iImage: i as i32,
                lParam: i as isize,
                iIndent: 0,
                iGroupId: 0,
                cColumns: 0,
                puColumns: std::ptr::null_mut(),
                piColFmt: std::ptr::null_mut(),
                iGroup: 0,
            };
            SendMessageW(self.list, LVM_INSERTITEMW, 0, &item as *const LVITEMW as LPARAM);
            let checked = self.playlist.iter().any(|p| p.eq_ignore_ascii_case(&e.value));
            self.set_state(i as i32, if checked { 2 << 12 } else { 1 << 12 }, LVIS_STATEIMAGEMASK);
        }
        FILLING.set(false);
        self.select_current();
    }

    unsafe fn set_state(&self, item: i32, state: u32, mask: u32) {
        let mut it: LVITEMW = std::mem::zeroed();
        it.state = state;
        it.stateMask = mask;
        SendMessageW(self.list, LVM_SETITEMSTATE, item as usize, &it as *const LVITEMW as LPARAM);
    }

    /// Select the chosen wallpaper of the monitor shown in the "for" box.
    unsafe fn select_current(&mut self) {
        let m = self.monitor_index();
        let value = self.picks.get(m).cloned().unwrap_or_default();
        let Some(i) = self.entries.iter().position(|e| e.value.eq_ignore_ascii_case(&value)) else { return };
        FILLING.set(true);
        self.set_state(-1, 0, LVIS_SELECTED);
        self.set_state(i as i32, LVIS_SELECTED | LVIS_FOCUSED, LVIS_SELECTED | LVIS_FOCUSED);
        SendMessageW(self.list, LVM_ENSUREVISIBLE, i, 0);
        FILLING.set(false);
    }

    fn monitor_index(&self) -> usize {
        if self.mode() == 1 {
            unsafe { SendMessageW(self.for_monitor, CB_GETCURSEL, 0, 0).max(0) as usize }
        } else {
            0
        }
    }

    fn mode(&self) -> u32 {
        unsafe { SendMessageW(self.c.monitor_mode, CB_GETCURSEL, 0, 0).clamp(0, 2) as u32 }
    }

    /// The "for" box: "all monitors", or one entry per monitor in "each its own".
    unsafe fn fill_for_monitor(&mut self) {
        SendMessageW(self.for_monitor, CB_RESETCONTENT, 0, 0);
        if self.mode() == 1 && self.monitors > 1 {
            for i in 0..self.monitors {
                SendMessageW(self.for_monitor, CB_ADDSTRING, 0, wide(&format!("{} Monitor {}", tr("für", "for"), i + 1)).as_ptr() as LPARAM);
            }
            EnableWindow(self.for_monitor, 1);
            let first = self.picks.first().cloned().unwrap_or_else(|| library::WINDMILL.into());
            self.picks.resize(self.monitors, first);
        } else {
            SendMessageW(self.for_monitor, CB_ADDSTRING, 0, wide(tr("für alle Monitore", "for all monitors")).as_ptr() as LPARAM);
            EnableWindow(self.for_monitor, 0);
        }
        SendMessageW(self.for_monitor, CB_SETCURSEL, 0, 0);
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
        if let Some(e) = self.entries.get(index) {
            let m = self.monitor_index();
            if self.picks.len() <= m {
                self.picks.resize(m + 1, e.value.clone());
            }
            self.picks[m] = e.value.clone();
            self.select_current();
        }
    }

    unsafe fn enable_dependent(&self) {
        let sound = self.checked(self.c.sound) as BOOL;
        for h in [self.c.volume, self.c.instrument, self.c.only_free, self.c.only_focus, self.c.sound_yield] {
            EnableWindow(h, sound);
        }
        let sched = self.checked(self.c.schedule) as BOOL;
        for k in 0..2 {
            EnableWindow(self.c.sched_time[k], sched);
            EnableWindow(self.c.sched_entry[k], sched);
        }
        EnableWindow(self.c.playlist_minutes, (sched == 0) as BOOL);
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
        self.picks = vec![s.wallpaper.clone()];
        self.picks.extend(s.monitor_wallpapers.iter().cloned());
        self.playlist = s.playlist.clone();
        let set_sel = |h: HWND, i: usize| SendMessageW(h, CB_SETCURSEL, i, 0);
        let check = |h: HWND, on: bool| SendMessageW(h, BM_SETCHECK, on as usize, 0);
        set_sel(self.c.monitor_mode, s.monitor_mode as usize);
        self.fill_for_monitor();
        self.fill_list();
        check(self.c.show_progress, s.progress);
        check(self.c.sound, s.sound);
        set_sel(self.c.volume, VOLUMES.iter().position(|&v| v >= s.volume).unwrap_or(VOLUMES.len() - 1));
        set_sel(self.c.instrument, s.instrument as usize);
        check(self.c.only_free, s.sound_only_free);
        check(self.c.only_focus, s.sound_only_focus);
        check(self.c.sound_yield, s.sound_yield);
        set_sel(self.c.playlist_minutes, PLAYLIST_MINUTES.iter().position(|&m| m >= s.playlist_minutes).unwrap_or(0));
        check(self.c.shuffle, s.shuffle);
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
        SetWindowTextW(self.c.folders, wide(&s.folders.join(" | ")).as_ptr());
        set_sel(self.c.fit, s.fit.min(1) as usize);
        set_sel(self.c.battery, s.battery as usize);
        check(self.c.pause_covered, s.pause_when_covered);
        check(self.c.pause_remote, s.pause_remote);
        SetWindowTextW(self.c.programs, wide(&s.pause_programs.join("; ")).as_ptr());
        check(self.c.static_native, s.static_native);
        check(self.c.mouse, s.mouse);
        check(self.c.hotkeys, s.hotkeys);
        set_sel(self.c.language, s.language as usize);
        check(self.c.updates, s.update_check);
        check(self.c.autostart, autostart);
        self.enable_dependent();
    }

    unsafe fn read(&self) -> Settings {
        let mut s = self.settings.clone();
        let mode = self.mode();
        s.monitor_mode = mode;
        s.wallpaper = self.picks.first().cloned().unwrap_or_else(|| library::WINDMILL.into());
        s.monitor_wallpapers = if mode == 1 { self.picks.iter().skip(1).cloned().collect() } else { Vec::new() };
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
        s.playlist = self.entries.iter().filter(|e| self.playlist.iter().any(|p| p.eq_ignore_ascii_case(&e.value))).map(|e| e.value.clone()).collect();
        s.playlist_minutes = PLAYLIST_MINUTES[sel(self.c.playlist_minutes).min(PLAYLIST_MINUTES.len() - 1)];
        if !s.playlist.is_empty() && s.playlist_minutes == 0 {
            // Ticked something but no interval: a sensible default.
            s.playlist_minutes = 15;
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
        s.folders = text(self.c.folders).split('|').map(str::trim).filter(|x| !x.is_empty()).map(String::from).collect();
        s.fit = sel(self.c.fit) as u32;
        s.battery = sel(self.c.battery) as u32;
        s.pause_when_covered = self.checked(self.c.pause_covered);
        s.pause_remote = self.checked(self.c.pause_remote);
        s.pause_programs = text(self.c.programs).split([';', ',']).map(str::trim).filter(|x| !x.is_empty()).map(String::from).collect();
        s.static_native = self.checked(self.c.static_native);
        s.mouse = self.checked(self.c.mouse);
        s.hotkeys = self.checked(self.c.hotkeys);
        s.language = sel(self.c.language) as u32;
        s.update_check = self.checked(self.c.updates);
        s.clamp();
        s
    }

    unsafe fn checked(&self, h: HWND) -> bool {
        SendMessageW(h, BM_GETCHECK, 0, 0) as usize == BST_CHECKED
    }

    unsafe fn refresh_status(&mut self) {
        let running = install::running() != 0;
        RUNNING.store(running, Ordering::Relaxed);
        let mut text = if running { tr("●  Läuft als Hintergrundbild.", "●  Running as the wallpaper.") } else { tr("○  Läuft gerade nicht.", "○  Not running.") }.to_string();
        if let Some(note) = self.note {
            text = format!("{text}  {note}");
        }
        SetWindowTextW(self.status, wide(&text).as_ptr());
        SetWindowTextW(self.start, wide(if running { tr("Übernehmen", "Apply") } else { tr("Starten", "Start") }).as_ptr());
        EnableWindow(self.stop, running as BOOL);
        EnableWindow(self.uninstall, install::is_installed() as BOOL);
        let hint = if install::is_installed() {
            tr("Das Symbol unten rechts in der Taskleiste hat ein Menü mit vielen dieser Einstellungen.", "The icon at the bottom right of the taskbar has a menu with many of these settings.")
        } else {
            tr("„Starten“ richtet alles für dein Benutzerkonto ein (ohne Adminrechte).", "\"Start\" sets everything up for your user account (no admin rights).")
        };
        SetWindowTextW(self.hint, wide(hint).as_ptr());
    }

    unsafe fn handle(&mut self, m: Msg) {
        match m {
            Msg::Timer => {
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
                        SendMessageW(self.list, LVM_REDRAWITEMS, i, i as isize);
                    }
                }
            }
            Msg::ListChanged { item, new, old } => {
                if item < 0 {
                    return;
                }
                let i = item as usize;
                if new & LVIS_SELECTED != 0 && old & LVIS_SELECTED == 0 {
                    self.pick(i);
                }
                let (now_checked, was) = ((new & LVIS_STATEIMAGEMASK) >> 12, (old & LVIS_STATEIMAGEMASK) >> 12);
                if now_checked != was && now_checked != 0 && was != 0 {
                    if let Some(e) = self.entries.get(i) {
                        let v = e.value.clone();
                        if now_checked == 2 {
                            if !self.playlist.iter().any(|p| p.eq_ignore_ascii_case(&v)) {
                                self.playlist.push(v);
                            }
                            // A playlist that never changes would be no playlist: show what will apply.
                            if SendMessageW(self.c.playlist_minutes, CB_GETCURSEL, 0, 0) <= 0 {
                                let k = PLAYLIST_MINUTES.iter().position(|&m| m == 15).unwrap_or(0);
                                SendMessageW(self.c.playlist_minutes, CB_SETCURSEL, k, 0);
                            }
                        } else {
                            self.playlist.retain(|p| !p.eq_ignore_ascii_case(&v));
                        }
                    }
                }
            }
            Msg::ComboChanged(ID_FOR_MONITOR) => self.select_current(),
            Msg::ComboChanged(ID_MONITOR_MODE) => {
                self.fill_for_monitor();
                self.select_current();
            }
            Msg::ComboChanged(_) => {}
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
                    let mut folders = text(self.c.folders);
                    if !folders.split('|').any(|f| f.trim().eq_ignore_ascii_case(&dir.display().to_string())) {
                        if !folders.trim().is_empty() {
                            folders.push_str(" | ");
                        }
                        folders.push_str(&dir.display().to_string());
                        SetWindowTextW(self.c.folders, wide(&folders).as_ptr());
                    }
                    let mut s = self.settings.clone();
                    s.folders = folders.split('|').map(str::trim).filter(|x| !x.is_empty()).map(String::from).collect();
                    let found: Vec<Entry> = library::scan(&s).into_iter().filter(|e| e.path().is_some_and(|p| p.starts_with(&dir))).collect();
                    if let Some(i) = self.add_entries(found) {
                        self.pick(i);
                    }
                }
            }
            Msg::Command(ID_SOUND) | Msg::Command(ID_SCHEDULE) => self.enable_dependent(),
            Msg::Command(ID_START) => self.apply(),
            Msg::Command(ID_STOP) => {
                install::stop_wallpaper();
                self.note = Some(tr("Beendet.", "Stopped."));
                self.refresh_status();
            }
            Msg::Command(ID_DEFAULTS) => {
                let cur = self.read();
                let d = Settings { seed: self.settings.seed, wallpaper: cur.wallpaper, folders: cur.folders, ..Settings::default() };
                self.show(&d, true);
            }
            Msg::Command(ID_UNINSTALL) => {
                if confirm_uninstall(self.hwnd) {
                    install::uninstall();
                    message_box(self.hwnd, tr("Die Windmühle wurde entfernt.", "The wallpaper was removed."), MB_OK | MB_ICONINFORMATION);
                    DestroyWindow(self.hwnd);
                }
            }
            Msg::Command(ID_CLOSE) => {
                DestroyWindow(self.hwnd);
            }
            Msg::Command(_) => {}
        }
    }

    /// Set up (or update) the installed copy, save the settings, then apply them live or start.
    unsafe fn apply(&mut self) {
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
        }
        self.settings = s;
        let autostart = self.checked(self.c.autostart);
        if !install::set_autostart(if autostart { Some(&exe) } else { None }) {
            message_box(self.hwnd, tr("Der Autostart-Eintrag konnte nicht geändert werden.", "The autostart entry could not be changed."), MB_OK | MB_ICONWARNING);
        }
        if install::running() != 0 {
            install::reload_settings();
            self.note = Some(tr("Änderungen übernommen.", "Changes applied."));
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
        self.refresh_status();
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
fn text(h: HWND) -> String {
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
