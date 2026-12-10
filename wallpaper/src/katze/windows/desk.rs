//! What the cat knows of the desktop: monitors (work area, DPI) and the normal windows in
//! front-to-back order, with their visible frames. Nothing is read from inside a window:
//! only positions, sizes and which one is active.

use std::collections::HashMap;
use std::ffi::c_void;

use super::ffi::*;
use crate::win32::*;
use windmill_cat::world::{Desk, Monitor, Rect, Window};

/// Centimetres of cat per pixel at 100 % (96 DPI) and size 1.
pub const PX_PER_CM: f32 = windmill_cat::sprites::PX_PER_CM;

const SHELL_CLASSES: &[&str] = &[
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "NotifyIconOverflowWindow",
    "Windows.UI.Core.CoreWindow",
    "TopLevelWindowForOverflowXamlIsland",
    "XamlExplorerHostIslandWindow",
    "MultitaskingViewFrame",
    "ForegroundStaging",
    "#32768",
];

pub struct DeskWatch {
    dwm: Option<DwmGetWindowAttribute>,
    own_pid: u32,
    /// Per window: last frame and when it last moved or got the focus.
    seen: HashMap<isize, (RECT, f64)>,
    last_fg: HWND,
    pub size: f32,
    pub primary_only: bool,
}

struct Found {
    hwnd: HWND,
    rect: RECT,
}

struct EnumCtx<'a> {
    watch: &'a DeskWatch,
    list: Vec<Found>,
}

fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    from_wide(&buf[..n.max(0) as usize])
}

/// The name of the program a window belongs to (`notepad`), nothing else about it.
pub fn program_name(hwnd: HWND) -> Option<String> {
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 {
            return None;
        }
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h == 0 {
            return None;
        }
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len) != 0;
        CloseHandle(h);
        if !ok {
            return None;
        }
        let path = from_wide(&buf[..len as usize]);
        let file = path.rsplit(['\\', '/']).next()?.to_string();
        Some(file.trim_end_matches(".exe").trim_end_matches(".EXE").to_string())
    }
}

impl DeskWatch {
    pub fn new(size: f32, primary_only: bool) -> DeskWatch {
        DeskWatch { dwm: dwm_get_window_attribute(), own_pid: unsafe { GetCurrentProcessId() }, seen: HashMap::new(), last_fg: 0, size, primary_only }
    }

    fn cloaked(&self, hwnd: HWND) -> bool {
        let Some(f) = self.dwm else { return false };
        let mut v: u32 = 0;
        unsafe { f(hwnd, DWMWA_CLOAKED, &mut v as *mut u32 as *mut c_void, 4) == 0 && v != 0 }
    }

    /// The visible frame (without the invisible resize borders Windows 10/11 add).
    fn frame(&self, hwnd: HWND) -> Option<RECT> {
        let mut r = RECT::default();
        if let Some(f) = self.dwm {
            if unsafe { f(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut RECT as *mut c_void, std::mem::size_of::<RECT>() as u32) } == 0 && r.width() > 0 {
                return Some(r);
            }
        }
        (unsafe { GetWindowRect(hwnd, &mut r) } != 0).then_some(r)
    }

    /// Is this a window the cat could sit on (a normal program window)?
    unsafe fn candidate(&self, hwnd: HWND) -> Option<RECT> {
        if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return None;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == self.own_pid {
            return None;
        }
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        if ex & (WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE) != 0 && ex & WS_EX_APPWINDOW == 0 {
            return None;
        }
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        // Owned popups without a caption are menus, drop-downs and the like.
        if GetWindow(hwnd, GW_OWNER) != 0 && style & WS_CAPTION_ONLY != WS_CAPTION_ONLY {
            return None;
        }
        let class = class_name(hwnd);
        if SHELL_CLASSES.contains(&class.as_str()) {
            return None;
        }
        if self.cloaked(hwnd) {
            return None;
        }
        let r = self.frame(hwnd)?;
        if r.width() < 120 || r.height() < 60 {
            return None;
        }
        Some(r)
    }

    fn monitors(&self) -> Vec<(Monitor, bool)> {
        struct Ctx {
            list: Vec<(Monitor, bool)>,
            size: f32,
        }
        unsafe extern "system" fn add(mon: HMONITOR, _: HDC, _: *mut RECT, lp: LPARAM) -> BOOL {
            let ctx = &mut *(lp as *mut Ctx);
            let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, rcMonitor: RECT::default(), rcWork: RECT::default(), dwFlags: 0 };
            if GetMonitorInfoW(mon, &mut info) != 0 {
                let dpi = monitor_dpi(mon) as f32;
                let r = |r: RECT| Rect::new(r.left as f32, r.top as f32, r.right as f32, r.bottom as f32);
                ctx.list.push((Monitor { rect: r(info.rcMonitor), work: r(info.rcWork), scale: ctx.size * PX_PER_CM * dpi / 96.0 }, info.dwFlags & MONITORINFOF_PRIMARY != 0));
            }
            1
        }
        let mut ctx = Ctx { list: Vec::new(), size: self.size };
        unsafe { EnumDisplayMonitors(0, std::ptr::null(), add, &mut ctx as *mut Ctx as LPARAM) };
        // Primary first, then left to right (the cat starts on the primary monitor).
        ctx.list.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.rect.l.total_cmp(&b.0.rect.l)));
        ctx.list
    }

    /// The desktop now. `now` in seconds (any clock).
    pub fn sense(&mut self, now: f64) -> Desk {
        let all = self.monitors();
        let mut monitors: Vec<Monitor> = all.iter().filter(|(_, primary)| *primary || !self.primary_only).map(|(m, _)| m.clone()).collect();
        if monitors.is_empty() {
            monitors.extend(all.into_iter().take(1).map(|(m, _)| m));
        }
        unsafe extern "system" fn each(hwnd: HWND, lp: LPARAM) -> BOOL {
            let ctx = &mut *(lp as *mut EnumCtx);
            if let Some(rect) = ctx.watch.candidate(hwnd) {
                ctx.list.push(Found { hwnd, rect });
            }
            1
        }
        let mut ctx = EnumCtx { watch: self, list: Vec::new() };
        unsafe { EnumWindows(each, &mut ctx as *mut EnumCtx as LPARAM) };
        let found = ctx.list;
        let fg = unsafe {
            let f = GetForegroundWindow();
            let root = GetAncestor(f, GA_ROOT);
            if root != 0 {
                root
            } else {
                f
            }
        };
        let fg_changed = fg != self.last_fg;
        self.last_fg = fg;
        let mut windows = Vec::with_capacity(found.len());
        let mut keep: HashMap<isize, (RECT, f64)> = HashMap::with_capacity(found.len());
        for f in found {
            let since = match self.seen.get(&f.hwnd) {
                // Moved, resized or just activated: it starts being "still" again.
                Some(&(r, t)) if r == f.rect && !(fg_changed && f.hwnd == fg) => t,
                Some(_) => now,
                // Already there when the cat came: as if it had been still for a while.
                None => now - if self.seen.is_empty() { 600.0 } else { 0.0 },
            };
            keep.insert(f.hwnd, (f.rect, since));
            let dpi = unsafe { monitor_dpi(MonitorFromWindow(f.hwnd, MONITOR_DEFAULTTONEAREST)) } as f32;
            windows.push(Window {
                id: f.hwnd as u64,
                rect: Rect::new(f.rect.left as f32, f.rect.top as f32, f.rect.right as f32, f.rect.bottom as f32),
                foreground: f.hwnd == fg,
                caption: 31.0 * dpi / 96.0,
                // In steps of 5 s, so an unchanged desktop compares equal for a while.
                still: (((now - since) / 5.0).floor() * 5.0) as f32,
            });
        }
        // Remember even an empty desktop as "seen", so later windows count as new.
        if keep.is_empty() {
            keep.insert(0, (RECT::default(), now));
        }
        self.seen = keep;
        Desk { monitors, windows }
    }

    /// What is in front: the desktop, a borderless or windowed fullscreen program (or a video
    /// player), or an exclusive fullscreen game or presentation (as Windows reports it).
    pub fn screen(&self) -> windmill_cat::slide::Screen {
        use windmill_cat::slide::Screen;
        unsafe {
            let mut state = 0i32;
            // "Busy" alone is not enough: Windows also says so for a monitor-sized window that
            // cannot be seen, such as the hidden window of Wallpaper Alive, and the cat would stay
            // away for good. Then the window in front has to really cover a monitor (below).
            if SHQueryUserNotificationState(&mut state) == 0 && matches!(state, QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE) {
                return Screen::Exclusive;
            }
        }
        if self.covers_monitor() { Screen::Fullscreen } else { Screen::Desktop }
    }

    /// Is the window in front a fullscreen one?
    fn covers_monitor(&self) -> bool {
        let fg = unsafe { GetForegroundWindow() };
        fg != 0 && Self::fills_a_screen(fg)
    }

    /// Is any screen filled by something that can be seen, in front or not: a fullscreen
    /// program or video, a game, a slideshow? Click-through overlays (graphics drivers keep
    /// such windows around all the time) and the shell's own windows do not count.
    pub fn anything_fills_a_screen(&self) -> bool {
        struct Ctx<'a> {
            watch: &'a DeskWatch,
            found: bool,
        }
        unsafe extern "system" fn each(hwnd: HWND, lp: LPARAM) -> BOOL {
            let ctx = &mut *(lp as *mut Ctx);
            if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 || ctx.watch.cloaked(hwnd) {
                return 1;
            }
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            let overlay = ex & (WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE) != 0 && ex & WS_EX_APPWINDOW == 0;
            ctx.found = !overlay && DeskWatch::fills_a_screen(hwnd);
            i32::from(!ctx.found)
        }
        let mut ctx = Ctx { watch: self, found: false };
        unsafe { EnumWindows(each, &mut ctx as *mut Ctx as LPARAM) };
        ctx.found
    }

    fn fills_a_screen(hwnd: HWND) -> bool {
        unsafe {
            let class = class_name(hwnd);
            if SHELL_CLASSES.contains(&class.as_str()) {
                return false;
            }
            let mut r = RECT::default();
            if GetWindowRect(hwnd, &mut r) == 0 {
                return false;
            }
            let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL);
            if mon == 0 {
                return false;
            }
            let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, rcMonitor: RECT::default(), rcWork: RECT::default(), dwFlags: 0 };
            if GetMonitorInfoW(mon, &mut info) == 0 {
                return false;
            }
            let m = info.rcMonitor;
            // Maximised windows stop at the taskbar; only a window over the whole monitor
            // (caption-less) counts.
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
            r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom && style & WS_CAPTION_ONLY != WS_CAPTION_ONLY
        }
    }

    /// The program in front, by name only (for the AI's metadata).
    pub fn foreground_program(&self) -> Option<String> {
        let fg = unsafe { GetForegroundWindow() };
        if fg == 0 || SHELL_CLASSES.contains(&class_name(fg).as_str()) {
            return None;
        }
        program_name(fg)
    }
}

pub const MONITOR_DEFAULTTONEAREST: u32 = 2;
