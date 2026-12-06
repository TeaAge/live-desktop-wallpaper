//! Desktop integration: the window layer behind the desktop icons, detecting when the desktop
//! is covered, restoring the normal wallpaper, and the autostart entry.

use std::ffi::c_void;

use crate::win32::*;

/// Where the wallpaper window goes.
pub struct Host {
    pub parent: HWND,
    pub kind: HostKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostKind {
    /// Classic: a top-level WorkerW behind the one with the icons.
    Worker,
    /// No separate WorkerW: inside Progman, at the bottom.
    InsideProgman,
    /// Windows 11 24H2 and later: Progman holds both the icons (`SHELLDLL_DefView`) and the
    /// WorkerW with the wallpaper; we go in between, right below the icons.
    Raised { defview: HWND },
}

/// Find (and if needed create) the window layer between the wallpaper and the desktop icons.
///
/// Message 0x052C asks Progman to split the desktop into a WorkerW that paints the wallpaper
/// and one that holds the icons (`SHELLDLL_DefView`). Before Windows 11 24H2 these are
/// top-level windows and our window becomes a child of the wallpaper's WorkerW. Since 24H2 the
/// WorkerW is a child of Progman next to the icons, and our window goes into Progman between
/// the two.
///
/// # Safety
/// Plain Win32 calls; safe to call from the UI thread.
pub unsafe fn find_host() -> Option<Host> {
    let progman = FindWindowW(wide("Progman").as_ptr(), std::ptr::null());
    if progman == 0 {
        return None;
    }
    let mut result = 0usize;
    SendMessageTimeoutW(progman, 0x052C, 0xD, 0x1, SMTO_NORMAL, 1000, &mut result);
    SendMessageTimeoutW(progman, 0x052C, 0, 0, SMTO_NORMAL, 1000, &mut result);

    // 24H2: icons and wallpaper layer both inside Progman.
    let defview = FindWindowExW(progman, 0, wide("SHELLDLL_DefView").as_ptr(), std::ptr::null());
    let inner_worker = FindWindowExW(progman, 0, wide("WorkerW").as_ptr(), std::ptr::null());
    if defview != 0 && inner_worker != 0 {
        return Some(Host { parent: progman, kind: HostKind::Raised { defview } });
    }
    let mut worker: HWND = 0;
    EnumWindows(find_worker, &mut worker as *mut HWND as LPARAM);
    if worker != 0 {
        Some(Host { parent: worker, kind: HostKind::Worker })
    } else {
        Some(Host { parent: progman, kind: HostKind::InsideProgman })
    }
}

unsafe extern "system" fn find_worker(hwnd: HWND, lp: LPARAM) -> BOOL {
    let defview = FindWindowExW(hwnd, 0, wide("SHELLDLL_DefView").as_ptr(), std::ptr::null());
    if defview != 0 {
        let worker = FindWindowExW(0, hwnd, wide("WorkerW").as_ptr(), std::ptr::null());
        if worker != 0 {
            *(lp as *mut HWND) = worker;
        }
    }
    1
}

/// Put `hwnd` (a child of `host.parent`, positioned at `x`/`y` in its coordinates) into the
/// right place of the desktop's window stack.
///
/// # Safety
/// `hwnd` must be our window.
pub unsafe fn place(hwnd: HWND, host: &Host, x: i32, y: i32, w: i32, h: i32) {
    let (after, z) = match host.kind {
        HostKind::Worker => (0, SWP_NOZORDER),
        HostKind::InsideProgman => (HWND_BOTTOM, 0),
        HostKind::Raised { defview } => (defview, 0),
    };
    SetWindowPos(hwnd, after, x, y, w, h, z | SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED);
}

/// One monitor: its rectangle and device name (e.g. `\\.\DISPLAY1`, NUL-terminated).
#[derive(Clone, Debug, PartialEq)]
pub struct Monitor {
    pub rect: RECT,
    pub device: Vec<u16>,
    pub primary: bool,
}

/// All monitors: the primary first, then from left to right.
pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn add(mon: HMONITOR, _: HDC, _: *mut RECT, lp: LPARAM) -> BOOL {
        let list = &mut *(lp as *mut Vec<Monitor>);
        let mut info: MONITORINFOEXW = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(mon, &mut info as *mut MONITORINFOEXW as *mut MONITORINFO) != 0 {
            let end = info.szDevice.iter().position(|&c| c == 0).unwrap_or(31);
            let mut device = info.szDevice[..end].to_vec();
            device.push(0);
            list.push(Monitor { rect: info.rcMonitor, device, primary: info.dwFlags & MONITORINFOF_PRIMARY != 0 });
        }
        1
    }
    let mut list: Vec<Monitor> = Vec::new();
    unsafe { EnumDisplayMonitors(0, std::ptr::null(), add, &mut list as *mut Vec<Monitor> as LPARAM) };
    if list.is_empty() {
        list.push(Monitor { rect: primary_monitor(), device: primary_device(), primary: true });
    }
    list.sort_by_key(|m| (!m.primary, m.rect.left, m.rect.top));
    list
}

/// The bounding box of all monitors (for one picture spanned over all).
pub fn virtual_screen() -> RECT {
    unsafe {
        let (x, y) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
        RECT { left: x, top: y, right: x + GetSystemMetrics(SM_CXVIRTUALSCREEN), bottom: y + GetSystemMetrics(SM_CYVIRTUALSCREEN) }
    }
}

/// Rectangle of the primary monitor in screen coordinates.
pub fn primary_monitor() -> RECT {
    unsafe {
        let mon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, rcMonitor: RECT::default(), rcWork: RECT::default(), dwFlags: 0 };
        if GetMonitorInfoW(mon, &mut info) != 0 {
            info.rcMonitor
        } else {
            RECT { left: 0, top: 0, right: GetSystemMetrics(0), bottom: GetSystemMetrics(1) }
        }
    }
}

/// Device name of the primary monitor (e.g. `\\.\DISPLAY1`), NUL-terminated.
pub fn primary_device() -> Vec<u16> {
    unsafe {
        let mon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut info: MONITORINFOEXW = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(mon, &mut info as *mut MONITORINFOEXW as *mut MONITORINFO) != 0 {
            let end = info.szDevice.iter().position(|&c| c == 0).unwrap_or(31);
            let mut name = info.szDevice[..end].to_vec();
            name.push(0);
            name
        } else {
            wide("DISPLAY")
        }
    }
}

/// Whether the desktop (or nothing) has the keyboard focus, i.e. no program is in front.
pub fn desktop_focused() -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg == 0 {
            return true;
        }
        let class = class_name(fg);
        let mut pid = 0;
        GetWindowThreadProcessId(fg, &mut pid);
        matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") || pid == GetCurrentProcessId()
    }
}

/// Whether the screen point is over the desktop itself (not over a window).
pub fn over_desktop(pt: POINT) -> bool {
    unsafe {
        let h = WindowFromPoint(pt);
        if h == 0 {
            return false;
        }
        let root = GetAncestor(h, GA_ROOT);
        let class = class_name(if root != 0 { root } else { h });
        matches!(class.as_str(), "Progman" | "WorkerW") || class_name(h) == "SysListView32"
    }
}

/// Display scale (1.0 = 96 dpi) and refresh rate in Hz.
pub fn display_info() -> (f32, u32) {
    unsafe {
        let dc = GetDC(0);
        let dpi = GetDeviceCaps(dc, LOGPIXELSX);
        let hz = GetDeviceCaps(dc, VREFRESH);
        ReleaseDC(0, dc);
        let scale = if dpi > 0 { dpi as f32 / 96.0 } else { 1.0 };
        let hz = if (24..=500).contains(&hz) { hz as u32 } else { 60 };
        (scale, hz)
    }
}

/// Repaint the normal wallpaper where our window was.
pub fn restore_wallpaper(parent: HWND) {
    unsafe {
        if parent != 0 && IsWindow(parent) != 0 {
            RedrawWindow(parent, std::ptr::null(), 0, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_UPDATENOW);
        }
        // Setting the current wallpaper again (without saving anything) makes Explorer redraw it
        // even where the window layer kept our last frame.
        let mut buf = [0u16; 1024];
        if SystemParametersInfoW(SPI_GETDESKWALLPAPER, buf.len() as u32, buf.as_mut_ptr() as *mut c_void, 0) != 0 {
            SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, buf.as_mut_ptr() as *mut c_void, 0);
        }
    }
}

// ---- covered desktop -----------------------------------------------------------------------

type DwmGetWindowAttribute = unsafe extern "system" fn(HWND, u32, *mut c_void, u32) -> i32;

/// Decides whether the desktop on our monitor is hidden behind other windows.
pub struct CoverCheck {
    dwm_attr: Option<DwmGetWindowAttribute>,
    own_pid: u32,
}

/// A window that hides the desktop. Only its class is kept: titles carry what someone is
/// reading or searching for, and the log is no place for that.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cover {
    pub class: String,
    pub reason: &'static str,
}

struct EnumCtx<'a> {
    check: &'a CoverCheck,
    monitor: RECT,
    found: Option<Cover>,
    /// Diagnostics: every window that was looked at, with the verdict.
    log: Option<Vec<String>>,
    /// The part of the monitor no window covers yet (several windows together may hide it).
    free: isize,
    /// Normal windows on the monitor.
    open: usize,
}

const SHELL_CLASSES: &[&str] = &[
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "NotifyIconOverflowWindow",
    "Windows.UI.Core.CoreWindow",
];

impl CoverCheck {
    pub fn new() -> Self {
        let dwm_attr = unsafe {
            let lib = LoadLibraryW(wide("dwmapi.dll").as_ptr());
            if lib == 0 {
                None
            } else {
                let f = GetProcAddress(lib, b"DwmGetWindowAttribute\0".as_ptr());
                if f.is_null() {
                    None
                } else {
                    Some(std::mem::transmute::<*const c_void, DwmGetWindowAttribute>(f))
                }
            }
        };
        Self { dwm_attr, own_pid: unsafe { GetCurrentProcessId() } }
    }

    fn cloaked(&self, hwnd: HWND) -> bool {
        let Some(f) = self.dwm_attr else { return false };
        let mut v: u32 = 0;
        unsafe { f(hwnd, DWMWA_CLOAKED, &mut v as *mut u32 as *mut c_void, 4) == 0 && v != 0 }
    }

    /// The first window that hides the desktop on `monitor`, if any: a maximized window or one
    /// that covers the whole monitor (full-screen games and videos).
    pub fn covered(&self, monitor: RECT) -> Option<Cover> {
        self.run(monitor, false).0
    }

    /// The covering window (if any) and how many normal windows are open on `monitor`.
    pub fn state(&self, monitor: RECT) -> (Option<Cover>, usize) {
        let (c, open, _) = self.run(monitor, false);
        (c, open)
    }

    /// Like [`CoverCheck::covered`], but also lists every visible window with the verdict.
    pub fn diagnose(&self, monitor: RECT) -> (Option<Cover>, Vec<String>) {
        let (c, _, log) = self.run(monitor, true);
        (c, log)
    }

    fn run(&self, monitor: RECT, log: bool) -> (Option<Cover>, usize, Vec<String>) {
        let free = unsafe { CreateRectRgn(monitor.left, monitor.top, monitor.right, monitor.bottom) };
        let mut ctx = EnumCtx { check: self, monitor, found: None, log: log.then(Vec::new), free, open: 0 };
        unsafe {
            EnumWindows(cover_proc, &mut ctx as *mut EnumCtx as LPARAM);
            DeleteObject(free);
        }
        (ctx.found, ctx.open, ctx.log.unwrap_or_default())
    }
}

fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    from_wide(&buf[..n.max(0) as usize])
}

fn window_title(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    from_wide(&buf[..n.max(0) as usize])
}

unsafe extern "system" fn cover_proc(hwnd: HWND, lp: LPARAM) -> BOOL {
    let ctx = &mut *(lp as *mut EnumCtx);
    if IsWindowVisible(hwnd) == 0 {
        return 1;
    }
    let verdict = judge(ctx, hwnd);
    if let Some(log) = ctx.log.as_mut() {
        let mut r = RECT::default();
        GetWindowRect(hwnd, &mut r);
        log.push(format!(
            "{:<10} {:<28} {:<40} [{},{} {}x{}]",
            match verdict {
                Ok(reason) => reason,
                Err(skip) => skip,
            },
            class_name(hwnd),
            window_title(hwnd).chars().take(40).collect::<String>(),
            r.left,
            r.top,
            r.width(),
            r.height()
        ));
    }
    match verdict {
        Ok(reason) => {
            ctx.open += 1;
            ctx.found = Some(Cover { class: class_name(hwnd), reason });
            if ctx.log.is_some() {
                1
            } else {
                0
            }
        }
        Err("fenster") => {
            // A normal window: what it covers is no longer free. Several together may hide
            // the whole monitor.
            ctx.open += 1;
            let mut r = RECT::default();
            GetWindowRect(hwnd, &mut r);
            let rgn = CreateRectRgn(r.left, r.top, r.right, r.bottom);
            let left = CombineRgn(ctx.free, ctx.free, rgn, RGN_DIFF);
            DeleteObject(rgn);
            if left == NULLREGION && ctx.found.is_none() {
                ctx.found = Some(Cover { class: class_name(hwnd), reason: "verdeckt" });
                if ctx.log.is_none() {
                    return 0;
                }
            }
            1
        }
        Err(_) => 1,
    }
}

/// `Ok(reason)` if this window hides the desktop, `Err(why_not)` otherwise.
unsafe fn judge(ctx: &EnumCtx, hwnd: HWND) -> Result<&'static str, &'static str> {
    if ctx.found.is_some() {
        return Err("-");
    }
    if IsIconic(hwnd) != 0 {
        return Err("minimiert");
    }
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid == ctx.check.own_pid {
        return Err("eigenes");
    }
    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
    if ex & (WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE) != 0 {
        return Err("werkzeug");
    }
    let class = class_name(hwnd);
    if SHELL_CLASSES.contains(&class.as_str()) {
        return Err("shell");
    }
    if ctx.check.cloaked(hwnd) {
        return Err("versteckt");
    }
    let mut r = RECT::default();
    if GetWindowRect(hwnd, &mut r) == 0 {
        return Err("-");
    }
    let m = ctx.monitor;
    if r.width() <= 0 || r.height() <= 0 {
        return Err("woanders");
    }
    let zoomed = IsZoomed(hwnd) != 0;
    if r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom {
        return Ok(if zoomed { "maximiert" } else { "vollbild" });
    }
    // A maximized window sticks out by its invisible resize border (about 8 px), so one
    // maximized on the neighbouring monitor overlaps this one slightly. Ask Windows which
    // monitor the window belongs to (largest overlap) instead of testing for any overlap.
    if window_monitor(hwnd) != Some(m) {
        return Err("woanders");
    }
    if zoomed {
        return Ok("maximiert");
    }
    Err("fenster")
}

/// The full rectangle of the monitor Windows assigns `hwnd` to.
unsafe fn window_monitor(hwnd: HWND) -> Option<RECT> {
    let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL);
    if mon == 0 {
        return None;
    }
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, rcMonitor: RECT::default(), rcWork: RECT::default(), dwFlags: 0 };
    (GetMonitorInfoW(mon, &mut info) != 0).then_some(info.rcMonitor)
}

// ---- tray icon -----------------------------------------------------------------------------

/// The windmill icon (see [`crate::icon`]) as an `HICON`.
pub fn make_icon(size: i32) -> HICON {
    let s = size.max(16) as usize;
    let bgra = crate::icon::windmill_bgra(s);
    let mask = vec![0u8; s.div_ceil(16) * 2 * s];
    unsafe {
        let color = CreateBitmap(s as i32, s as i32, 1, 32, bgra.as_ptr() as *const c_void);
        let mask = CreateBitmap(s as i32, s as i32, 1, 1, mask.as_ptr() as *const c_void);
        let info = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
        let icon = CreateIconIndirect(&info);
        DeleteObject(color);
        DeleteObject(mask);
        icon
    }
}

/// True while the lock screen (or another secure desktop) is shown.
pub fn locked() -> bool {
    unsafe {
        let d = OpenInputDesktop(0, 0, DESKTOP_SWITCHDESKTOP);
        if d == 0 {
            true
        } else {
            CloseDesktop(d);
            false
        }
    }
}

// ---- Windows' own wallpaper (for still images: then nothing of ours draws at all) -----------

const CLSID_DESKTOP_WALLPAPER: GUID = crate::com::guid(0xc2cf3110, 0x460e, 0x4fc1, [0xb9, 0xd0, 0x8a, 0x1c, 0x0c, 0x9c, 0xc4, 0xbd]);
const IID_IDESKTOP_WALLPAPER: GUID = crate::com::guid(0xb92b56a9, 0x8b55, 0x4e14, [0x9a, 0x89, 0x01, 0x99, 0xbb, 0xb6, 0xf9, 0x3b]);

/// Windows' wallpaper per monitor, through `IDesktopWallpaper`.
pub struct NativeWallpaper {
    dw: crate::com::Com,
}

impl NativeWallpaper {
    pub fn new() -> Option<Self> {
        let mut dw = crate::com::Com::null();
        let hr = unsafe { CoCreateInstance(&CLSID_DESKTOP_WALLPAPER, std::ptr::null_mut(), 0x4, &IID_IDESKTOP_WALLPAPER, &mut dw.0) };
        (hr >= 0).then_some(NativeWallpaper { dw })
    }

    /// The monitor id Windows uses for the monitor at `rect`.
    fn monitor_id(&self, rect: RECT) -> Option<Vec<u16>> {
        unsafe {
            let mut count = 0u32;
            crate::vcall!(self.dw, 6, fn(*mut u32) -> i32, &mut count);
            for i in 0..count {
                let mut id: *mut u16 = std::ptr::null_mut();
                if crate::vcall!(self.dw, 5, fn(u32, *mut *mut u16) -> i32, i, &mut id) < 0 || id.is_null() {
                    continue;
                }
                let mut len = 0;
                while *id.add(len) != 0 {
                    len += 1;
                }
                let mut s = std::slice::from_raw_parts(id, len).to_vec();
                s.push(0);
                CoTaskMemFree(id as *mut c_void);
                // Some systems answer with empty ids (which then mean "all monitors").
                if len == 0 {
                    continue;
                }
                let mut r = RECT::default();
                if crate::vcall!(self.dw, 7, fn(*const u16, *mut RECT) -> i32, s.as_ptr(), &mut r) >= 0 && r == rect {
                    return Some(s);
                }
            }
            None
        }
    }

    /// The id (device path) Windows names the monitor at `rect` with; it stays the same when
    /// other monitors come or go.
    pub fn id_of(&self, rect: RECT) -> Option<String> {
        let id = self.monitor_id(rect)?;
        Some(String::from_utf16_lossy(&id[..id.len() - 1]))
    }

    /// The picture of the monitor with the id `id`.
    pub fn get_monitor(&self, id: &str) -> Option<String> {
        self.get_raw(wide(id).as_ptr())
    }

    /// The picture of all monitors (when they show the same).
    pub fn get_all(&self) -> Option<String> {
        self.get_raw(std::ptr::null())
    }

    fn get_raw(&self, id: *const u16) -> Option<String> {
        unsafe {
            let mut p: *mut u16 = std::ptr::null_mut();
            if crate::vcall!(self.dw, 4, fn(*const u16, *mut *mut u16) -> i32, id, &mut p) < 0 || p.is_null() {
                return None;
            }
            let mut len = 0;
            while *p.add(len) != 0 {
                len += 1;
            }
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
            CoTaskMemFree(p as *mut c_void);
            Some(s)
        }
    }

    /// Show `path` on the monitor at `rect`.
    pub fn set(&self, rect: RECT, path: &str) -> bool {
        let Some(id) = self.monitor_id(rect) else { return false };
        unsafe { crate::vcall!(self.dw, 3, fn(*const u16, *const u16) -> i32, id.as_ptr(), wide(path).as_ptr()) >= 0 }
    }

    /// Show `path` on the monitor with the id `id` (fails when that monitor is not attached).
    pub fn set_monitor(&self, id: &str, path: &str) -> bool {
        unsafe { crate::vcall!(self.dw, 3, fn(*const u16, *const u16) -> i32, wide(id).as_ptr(), wide(path).as_ptr()) >= 0 }
    }

    /// Show `path` on every monitor.
    pub fn set_all(&self, path: &str) -> bool {
        unsafe { crate::vcall!(self.dw, 3, fn(*const u16, *const u16) -> i32, std::ptr::null(), wide(path).as_ptr()) >= 0 }
    }

    /// How Windows fits its wallpapers (one setting for all monitors): DWPOS_* (3 fit, 4 fill).
    pub fn position(&self) -> Option<u32> {
        let mut p = 0u32;
        (unsafe { crate::vcall!(self.dw, 11, fn(*mut u32) -> i32, &mut p) } >= 0).then_some(p)
    }

    pub fn set_position(&self, p: u32) -> bool {
        unsafe { crate::vcall!(self.dw, 10, fn(u32) -> i32, p) >= 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Prints how IDesktopWallpaper and EnumDisplayMonitors see the monitors (cargo test -- --ignored --nocapture).
    #[test]
    #[ignore]
    fn native_monitors() {
        unsafe {
            SetProcessDPIAware();
            CoInitializeEx(std::ptr::null_mut(), 0x2);
            let nw = NativeWallpaper::new().expect("IDesktopWallpaper");
            let mut count = 0u32;
            crate::vcall!(nw.dw, 6, fn(*mut u32) -> i32, &mut count);
            for i in 0..count {
                let mut id: *mut u16 = std::ptr::null_mut();
                let hr = crate::vcall!(nw.dw, 5, fn(u32, *mut *mut u16) -> i32, i, &mut id);
                let mut len = 0;
                while !id.is_null() && *id.add(len) != 0 {
                    len += 1;
                }
                let s = if id.is_null() { Vec::new() } else { std::slice::from_raw_parts(id, len + 1).to_vec() };
                let mut r = RECT::default();
                let hr2 = crate::vcall!(nw.dw, 7, fn(*const u16, *mut RECT) -> i32, s.as_ptr(), &mut r);
                println!("{i}: hr={hr:#x} rect hr={hr2:#x} {},{},{},{} id={}", r.left, r.top, r.right, r.bottom, String::from_utf16_lossy(&s[..len]));
            }
            for m in monitors() {
                println!("monitor {},{},{},{}", m.rect.left, m.rect.top, m.rect.right, m.rect.bottom);
            }
        }
    }
}
