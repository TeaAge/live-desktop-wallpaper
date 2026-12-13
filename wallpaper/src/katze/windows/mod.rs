//! The cat on Windows: everything [`super::host`] needs from the system, with the same names
//! and signatures as `katze/linux/`. No behaviour of the cat lives here, only Win32 calls:
//! the windows that show her (`sprite`), what she knows of the desktop (`desk`), her paw on
//! the pointer (`hand`), the desktop icons (`icons`), the chat window (`chat`), and in this
//! file the control window with its events, the tray icon, menus, the hotkey, autostart,
//! dialogs, HTTP for the AI and the single-instance rules.

pub mod chat;
pub mod desk;
mod ffi;
pub mod hand;
pub mod icons;
pub mod ui;
mod sprite;

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::host::{Ev, LocalTime, Role, ScreenRect};
use crate::i18n::tr;
use crate::menu::{Item, Toggle};
use crate::win32::*;
use ffi::*;

pub use desk::DeskWatch;
pub use sprite::Sprite;

/// The cat house link (shared memory with the wallpaper).
pub mod house {
    pub use crate::house_link::{tick, Link};

    /// Whether this system has the cat house.
    pub const AVAILABLE: bool = true;
}

/// The sound output (WASAPI).
pub use crate::sound::{SessionWatch, SoundOut, Stream, RATE};

pub const VERSION: &str = crate::install::VERSION;
/// The menu entry for her autostart.
pub const AUTOSTART_LABEL: (&str, &str) = ("Mit Windows starten", "Start with Windows");
/// The hotkey as the menu shows it.
pub const HOTKEY_LABEL: (&str, &str) = ("Strg+Alt+K", "Ctrl+Alt+K");
/// Where the AI's key is kept, for the texts that explain it.
/// The system's name, for her AI's picture of where she lives.
pub const SYSTEM_NAME: &str = "Windows";
/// The design that follows the system's.
pub const SYSTEM_LABEL: (&str, &str) = ("Wie Windows", "Like Windows");

const CTRL_CLASS: &str = "WindmillCatCtrl";
const CAT_CLASS: &str = "WindmillCat";
const TOY_CLASS: &str = "WindmillCatToy";
const MUTEX: &str = "Local\\WindmillCat";
const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE: &str = "WindmuehleKatze";

const WM_TRAY: u32 = WM_APP + 1;
/// From a second start (or the wallpaper's menu): come here.
const WM_CALL: u32 = WM_APP + 2;
/// From the AI worker: a result is waiting.
pub const WM_KI: u32 = WM_APP + 3;
/// The wallpaper's tray menu asks for hers (she has no icon of her own inside it).
const WM_MENU: u32 = WM_APP + 4;
/// The settings window asks for something her menu offers (`wp` is the entry's id).
const WM_DO: u32 = WM_APP + 5;
const HOTKEY_HIDE: i32 = 1;

const GUID_CONSOLE_DISPLAY_STATE: GUID = crate::com::guid(0x6fe69556, 0x704a, 0x47a0, [0x8f, 0x24, 0xc2, 0x8d, 0x93, 0x6f, 0xda, 0x47]);

// ---- events from the window procedures --------------------------------------------------------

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
            let m = lp as u32 & 0xFFFF;
            if m == WM_LBUTTONUP || m == WM_RBUTTONUP || m == WM_CONTEXTMENU {
                push(Ev::Menu);
            }
            0
        }
        WM_CALL => {
            push(Ev::Call);
            0
        }
        WM_MENU => {
            push(Ev::Menu);
            0
        }
        WM_DO => {
            push(Ev::Command(wp as u32));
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
            push(Ev::Menu);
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

// ---- the system side of her process -----------------------------------------------------------

/// Pointer and input as the system sees them now.
#[derive(Clone, Copy, Default)]
pub struct Sample {
    pub cursor: (i32, i32),
    /// The primary button is down.
    pub button: bool,
    /// Milliseconds on a clock that wraps (`GetTickCount`).
    pub tick: u32,
    /// The time of the last keyboard or mouse input on the same clock.
    pub last_input: u32,
}

/// Wakes her loop from another thread (an AI answer is waiting).
#[derive(Clone, Copy)]
pub struct Notifier(HWND);

// SAFETY: a window handle is a plain number; PostMessageW may be called from any thread.
unsafe impl Send for Notifier {}

impl Notifier {
    pub fn wake(&self) {
        unsafe { PostMessageW(self.0, WM_KI, 0, 0) };
    }
}

pub struct Shell {
    ctrl: HWND,
    cat_class: Vec<u16>,
    toy_class: Vec<u16>,
    hooks: Vec<HWINEVENTHOOK>,
    power: HANDLE,
    timer: HANDLE,
    hotkey: bool,
    embedded: bool,
    icon: HICON,
    tray: bool,
}

impl Shell {
    pub fn new(embedded: bool) -> Result<Shell, String> {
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
        crate::theme::refresh_saved();
        Ok(Shell { ctrl, cat_class, toy_class, hooks, power, timer, hotkey: false, embedded, icon: 0, tray: false })
    }

    pub fn notifier(&self) -> Notifier {
        Notifier(self.ctrl)
    }

    /// A new, hidden window for one picture.
    pub fn sprite(&self, role: Role) -> Result<Sprite, String> {
        match role {
            Role::Cat(slot) => Sprite::new(&self.cat_class, slot as isize),
            Role::Toy(id) => Sprite::new(&self.toy_class, id as isize),
            Role::Other(n) => Sprite::new(&self.toy_class, n),
        }
    }

    /// Sleep until `d` has passed or something happens.
    pub fn wait(&self, d: Duration) {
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

    /// Handle the system's messages; what concerns her comes back.
    pub fn pump(&mut self) -> Vec<Ev> {
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, 0, 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    push(Ev::Quit);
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
        take_events()
    }

    pub fn sample(&self) -> Sample {
        unsafe {
            let mut p = POINT::default();
            GetCursorPos(&mut p);
            let swap = GetSystemMetrics(SM_SWAPBUTTON) != 0;
            let button = GetAsyncKeyState(if swap { VK_RBUTTON } else { VK_LBUTTON }) as u16 & 0x8000 != 0;
            let mut lii = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
            GetLastInputInfo(&mut lii);
            Sample { cursor: (p.x, p.y), button, tick: GetTickCount(), last_input: lii.dwTime }
        }
    }

    // ---- tray -----------------------------------------------------------------------------

    /// Whether the tray shows her icon.
    pub fn tray_shown(&self) -> bool {
        self.tray
    }

    /// Whether [`Shell::tray`] wants the menu with every update (it does not on Windows: the
    /// menu is built when it opens).
    pub fn tray_wants_menu(&self) -> bool {
        false
    }

    fn tray_data(&self, tip: &str) -> NOTIFYICONDATAW {
        let mut d: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        d.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        d.hWnd = self.ctrl;
        d.uID = 1;
        d.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        d.uCallbackMessage = WM_TRAY;
        d.hIcon = self.icon;
        for (dst, src) in d.szTip.iter_mut().zip(tip.encode_utf16().take(127)) {
            *dst = src;
        }
        d
    }

    /// The icon, drawn by `draw(size)` as BGRA with straight alpha.
    pub fn set_icon(&mut self, draw: &dyn Fn(usize) -> Vec<u8>, tip: &str) {
        let s = (unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16) * 2) as usize;
        let bgra = draw(s);
        let mask = vec![0u8; s.div_ceil(16) * 2 * s];
        unsafe {
            if self.icon != 0 {
                DestroyIcon(self.icon);
            }
            let color = CreateBitmap(s as i32, s as i32, 1, 32, bgra.as_ptr() as *const c_void);
            let mask = CreateBitmap(s as i32, s as i32, 1, 1, mask.as_ptr() as *const c_void);
            let info = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
            self.icon = CreateIconIndirect(&info);
            DeleteObject(color);
            DeleteObject(mask);
            if self.tray {
                let d = self.tray_data(tip);
                Shell_NotifyIconW(NIM_MODIFY, &d);
            }
        }
    }

    /// Show the icon (not as a thread of the wallpaper, which has its own). False if the tray
    /// is not there yet.
    pub fn add_tray(&mut self, tip: &str) -> bool {
        if self.embedded {
            return false;
        }
        let d = self.tray_data(tip);
        self.tray = unsafe { Shell_NotifyIconW(NIM_ADD, &d) } != 0;
        self.tray
    }

    /// The tray was restarted: the icon has to be added again.
    pub fn tray_lost(&mut self) {
        self.tray = false;
    }

    /// A new tooltip (and, where the tray holds it, menu).
    pub fn update_tray(&mut self, tip: &str, _menu: Option<Item>) {
        if self.tray {
            let d = self.tray_data(tip);
            unsafe { Shell_NotifyIconW(NIM_MODIFY, &d) };
        }
    }

    /// A message from her: a balloon of her tray icon, or, as a thread of the wallpaper, a note
    /// the wallpaper shows.
    pub fn notify(&self, title: &str, text: &str, tip: &str) {
        if self.embedded {
            if let Ok(mut n) = NOTE.lock() {
                *n = Some((title.to_string(), text.to_string()));
            }
            return;
        }
        if !self.tray {
            return;
        }
        let mut d = self.tray_data(tip);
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

    /// Show `menu` at the pointer; the command picked, if any.
    pub fn popup(&self, menu: &Item) -> Option<u32> {
        crate::theme::refresh_saved();
        crate::theme::menu();
        let root = build_menu(menu);
        let cmd = unsafe {
            let mut pt = POINT::default();
            GetCursorPos(&mut pt);
            SetForegroundWindow(self.ctrl);
            let cmd = TrackPopupMenu(root, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, pt.x, pt.y, 0, self.ctrl, std::ptr::null());
            PostMessageW(self.ctrl, WM_NULL, 0, 0);
            DestroyMenu(root);
            cmd as u32
        };
        (cmd != 0).then_some(cmd)
    }

    /// Ctrl+Alt+K on or off. Whether it is on now.
    pub fn set_hotkey(&mut self, on: bool) -> bool {
        unsafe {
            if self.hotkey {
                UnregisterHotKey(self.ctrl, HOTKEY_HIDE);
                self.hotkey = false;
            }
            if on {
                self.hotkey = RegisterHotKey(self.ctrl, HOTKEY_HIDE, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, b'K' as u32) != 0;
            }
        }
        self.hotkey
    }

    /// The colours changed (light, dark, high contrast): windows of ours that are open follow.
    pub fn refresh_theme(&self) {
        crate::theme::refresh_saved();
        crate::theme::redraw(chat::window());
    }

    pub fn shutdown(&mut self, tip: &str) {
        if self.tray {
            let d = self.tray_data(tip);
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
                self.power = 0;
            }
            if self.hotkey {
                UnregisterHotKey(self.ctrl, HOTKEY_HIDE);
                self.hotkey = false;
            }
            if self.icon != 0 {
                DestroyIcon(self.icon);
                self.icon = 0;
            }
        }
    }
}

/// A Win32 popup menu with the entries of `item`.
fn build_menu(item: &Item) -> HMENU {
    let menu = unsafe { CreatePopupMenu() };
    for c in &item.children {
        // Labels and submenus keep id 0, as before; only commands are returned.
        let id = if c.is_command() || (c.id < crate::menu::AUTO && !c.enabled) { c.id as usize } else { 0 };
        unsafe {
            if c.separator {
                AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
            } else if !c.children.is_empty() {
                AppendMenuW(menu, MF_POPUP, build_menu(c) as usize, wide(&c.label).as_ptr());
            } else {
                let mut flags = MF_STRING;
                match c.toggle {
                    Toggle::Check(true) => flags |= MF_CHECKED,
                    Toggle::Radio(on) => flags |= MFT_RADIOCHECK | if on { MF_CHECKED } else { 0 },
                    _ => {}
                }
                if !c.enabled {
                    flags |= MF_GRAYED;
                }
                AppendMenuW(menu, flags, id, wide(&c.label).as_ptr());
            }
        }
    }
    menu
}

// ---- the rest of the system ---------------------------------------------------------------------

pub fn message_box(text: &str, error: bool) {
    crate::app::message_box(text, error);
}

/// A question with Yes and No (No is the default). True for Yes.
pub fn confirm(title: &str, text: &str) -> bool {
    unsafe { MessageBoxW(0, wide(text).as_ptr(), wide(title).as_ptr(), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES }
}

/// Open a text file in the editor.
pub fn edit_file(path: &Path) {
    unsafe { ShellExecuteW(0, wide("open").as_ptr(), wide("notepad.exe").as_ptr(), wide(&format!("\"{}\"", path.display())).as_ptr(), std::ptr::null(), SW_SHOWNORMAL) };
}

/// Tell a running wallpaper to read its settings again.
pub fn reload_wallpaper_settings() {
    crate::install::reload_settings();
}

/// Locked, or a remote session: nobody is looking at this screen.
pub fn away() -> bool {
    crate::desktop::locked() || unsafe { GetSystemMetrics(SM_REMOTESESSION) } != 0
}

/// Pixels per 96-DPI pixel on the monitor at (or nearest to) a point.
pub fn scale_at(p: (i32, i32)) -> f32 {
    unsafe { monitor_dpi(MonitorFromPoint(POINT { x: p.0, y: p.1 }, desk::MONITOR_DEFAULTTONEAREST)) as f32 / 96.0 }
}

pub fn local_now() -> LocalTime {
    let mut st = SYSTEMTIME::default();
    unsafe { GetLocalTime(&mut st) };
    LocalTime { year: st.wYear as i32, month: st.wMonth as u32, day: st.wDay as u32, weekday: st.wDayOfWeek as u32, hour: st.wHour as u32, minute: st.wMinute as u32, second: st.wSecond as u32 }
}

/// The colours of the thought bubble: fill, text and rim (RGB 0..255).
pub fn bubble_colors() -> ([f32; 3], [f32; 3], [f32; 3]) {
    if crate::theme::high_contrast() {
        let color = |index| {
            let c = unsafe { GetSysColor(index) };
            [(c >> 16 & 255) as f32, (c >> 8 & 255) as f32, (c & 255) as f32]
        };
        (color(5), color(8), color(8))
    } else if crate::theme::dark(false) {
        ([42.0, 40.0, 40.0], [235.0, 235.0, 235.0], [140.0, 140.0, 140.0])
    } else {
        ([246.0, 250.0, 252.0], [70.0, 50.0, 52.0], [150.0, 140.0, 140.0])
    }
}

/// `text` word-wrapped and centred in at most 230 × `s` pixels, as 8-bit coverage (GDI,
/// Segoe UI 15 px × `s`). Width, height and the mask.
pub fn text_mask(text: &str, s: f32) -> (i32, i32, Vec<u8>) {
    unsafe {
        let dc = CreateCompatibleDC(0);
        let font = CreateFontW(-(15.0 * s) as i32, 0, 0, 0, FW_NORMAL, 0, 0, 0, 1, 0, 0, 4, 0, wide("Segoe UI").as_ptr());
        let old_font = SelectObject(dc, font);
        let t = wide(text);
        let flags = DT_WORDBREAK | DT_NOPREFIX | DT_CENTER;
        let mut rc = RECT { left: 0, top: 0, right: (230.0 * s) as i32, bottom: 0 };
        DrawTextW(dc, t.as_ptr(), -1, &mut rc, flags | DT_CALCRECT);
        let (w, h) = (rc.right.clamp(1, 2000), rc.bottom.clamp(1, 1000));
        let info = BITMAPINFO::top_down(w, h);
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, 0, 0);
        let mut mask = vec![0u8; (w * h) as usize];
        if bmp != 0 && !bits.is_null() {
            let old_bmp = SelectObject(dc, bmp);
            SetTextColor(dc, 0x00FF_FFFF);
            SetBkMode(dc, TRANSPARENT);
            let mut rc = RECT { left: 0, top: 0, right: w, bottom: h };
            DrawTextW(dc, t.as_ptr(), -1, &mut rc, flags);
            let px = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize);
            for (m, p) in mask.iter_mut().zip(px.chunks_exact(4)) {
                *m = p[0].max(p[1]).max(p[2]);
            }
            SelectObject(dc, old_bmp);
            DeleteObject(bmp);
        }
        SelectObject(dc, old_font);
        DeleteObject(font);
        DeleteDC(dc);
        (w, h, mask)
    }
}

/// The screen inside `r` as BGRA rows (layered windows, the cat herself, left out).
pub fn grab(r: ScreenRect) -> Option<(usize, usize, Vec<u8>)> {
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
                out = Some((w as usize, h as usize, std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize).to_vec()));
            }
            SelectObject(mdc, old);
            DeleteObject(bmp);
        }
        DeleteDC(mdc);
        ReleaseDC(0, sdc);
        out
    }
}

/// How a stored secret (the AI's API key) is kept, for the texts that tell the person.
pub const SECRET_KEPT: (&str, &str) = ("verschlüsselt für deinen Windows-Benutzer", "encrypted for your Windows user");
/// Whether her windows can be left out of screenshots and screen sharing.
pub const CAN_HIDE_FROM_CAPTURE: bool = true;

/// Store `secret` at `path`, encrypted for the current Windows user (DPAPI).
pub fn store_secret(path: &Path, secret: &[u8]) -> Result<(), String> {
    let data = ffi::protect(secret).ok_or_else(|| tr("Der Schlüssel konnte nicht verschlüsselt werden.", "The key could not be encrypted.").to_string())?;
    super::config::write_atomic(path, &data).map_err(|e| e.to_string())
}

/// What [`store_secret`] stored at `path`.
pub fn load_secret(path: &Path) -> Option<Vec<u8>> {
    ffi::unprotect(&std::fs::read(path).ok()?)
}

/// One HTTP request (WinHTTP). `host` is where to connect (for the local stages the loopback
/// address, never a name); `local`: without any proxy and without following redirects.
#[allow(clippy::too_many_arguments)]
pub fn http(local: bool, secure: bool, host: &str, port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: Option<&[u8]>, receive_ms: i32) -> Result<(u32, Vec<u8>), String> {
    unsafe {
        let access = if local { WINHTTP_ACCESS_TYPE_NO_PROXY } else { 0 };
        let session = WinHttpOpen(wide("Windmuehle-Katze").as_ptr(), access, std::ptr::null(), std::ptr::null(), 0);
        if session == 0 {
            return Err(format!("WinHttpOpen {}", GetLastError()));
        }
        WinHttpSetTimeouts(session, 5_000, 5_000, 30_000, receive_ms);
        let mut result = Err(String::from("keine Verbindung"));
        let connect = WinHttpConnect(session, wide(host).as_ptr(), port, 0);
        if connect != 0 {
            let request = WinHttpOpenRequest(connect, wide(method).as_ptr(), wide(path).as_ptr(), std::ptr::null(), std::ptr::null(), std::ptr::null(), if secure { 0x0080_0000 } else { 0 });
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
                let never = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
                // Local: a redirect must not carry the data anywhere else; never follow one.
                if local && WinHttpSetOption(request, WINHTTP_OPTION_REDIRECT_POLICY, &never as *const u32 as *const c_void, 4) == 0 {
                    result = Err(format!("WinHttpSetOption {}", GetLastError()));
                } else if WinHttpSendRequest(request, if h.is_empty() { std::ptr::null() } else { hw.as_ptr() }, u32::MAX, ptr, len, len, 0) != 0 && WinHttpReceiveResponse(request, std::ptr::null_mut()) != 0 {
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

// ---- autostart ------------------------------------------------------------------------------------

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
            let value = wide(&format!("\"{}\" {}", exe.display(), super::ARG));
            RegSetValueExW(key, wide(RUN_VALUE).as_ptr(), 0, REG_SZ, value.as_ptr() as *const u8, (value.len() * 2) as u32) == 0
        } else {
            let r = RegDeleteValueW(key, wide(RUN_VALUE).as_ptr());
            r == 0 || r == 2
        };
        RegCloseKey(key);
        ok
    }
}

// ---- one cat at a time, and the others who talk to her -----------------------------------------

/// The right to be the cat of this session (as long as the process lives).
pub struct Instance;

/// Become the cat of this session. None if she is here already (she is called over then) or a
/// running wallpaper took her in.
pub fn claim() -> Option<Instance> {
    if crate::install::cat_to_wallpaper() {
        return None;
    }
    unsafe {
        let mutex = CreateMutexW(std::ptr::null(), 0, wide(MUTEX).as_ptr());
        if mutex != 0 && GetLastError() == ERROR_ALREADY_EXISTS {
            // She is here already: she comes when called.
            let h = running();
            if h != 0 {
                PostMessageW(h, WM_CALL, 0, 0);
            }
            return None;
        }
        // The mutex lives as long as the process.
        CoInitializeEx(std::ptr::null_mut(), 0);
    }
    if !per_monitor_dpi() {
        unsafe { SetProcessDPIAware() };
    }
    Some(Instance)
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
        let started = super::host::live(true);
        if mutex != 0 {
            CloseHandle(mutex);
        }
        started
    }
}

/// A game with the screen to itself, or a presentation: not the moment to restart anything.
pub fn game_in_front() -> bool {
    let mut state = 0;
    unsafe { SHQueryUserNotificationState(&mut state) == 0 && matches!(state, QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE) }
}

/// Call her over.
pub fn call() {
    let h = running();
    if h != 0 {
        unsafe { PostMessageW(h, WM_CALL, 0, 0) };
    }
}

/// Do what her menu entry `id` does, as if it had been picked there.
pub fn command(id: u32) {
    let h = running();
    if h != 0 {
        unsafe { PostMessageW(h, WM_DO, id as usize, 0) };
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
    super::set_wanted(true);
    if crate::install::cat_to_wallpaper() {
        return Ok(());
    }
    std::process::Command::new(exe).arg(super::ARG).spawn().map(|_| ()).map_err(|e| format!("{}: {e}", exe.display()))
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
