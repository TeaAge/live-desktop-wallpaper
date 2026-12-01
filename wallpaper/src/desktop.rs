//! Desktop integration: the window layer behind the desktop icons, detecting when the desktop
//! is covered, restoring the normal wallpaper, and the autostart entry.

use std::ffi::c_void;

use crate::win32::*;

/// Where the wallpaper window goes.
pub struct Host {
    pub parent: HWND,
    /// True when no separate WorkerW exists and we sit inside Progman below the icons.
    pub inside_progman: bool,
}

/// Find (and if needed create) the window layer between the wallpaper and the desktop icons.
///
/// Message 0x052C asks Progman to split the desktop into a WorkerW that paints the wallpaper
/// and one that holds the icons (`SHELLDLL_DefView`). Our window becomes a child of the former.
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

    let mut worker: HWND = 0;
    EnumWindows(find_worker, &mut worker as *mut HWND as LPARAM);
    if worker != 0 {
        Some(Host { parent: worker, inside_progman: false })
    } else {
        Some(Host { parent: progman, inside_progman: true })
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

/// Device name of the primary monitor (e.g. `\.\DISPLAY1`), NUL-terminated.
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

/// A window that hides the desktop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cover {
    pub class: String,
    pub title: String,
    pub reason: &'static str,
}

struct EnumCtx<'a> {
    check: &'a CoverCheck,
    monitor: RECT,
    found: Option<Cover>,
    /// Diagnostics: every window that was looked at, with the verdict.
    log: Option<Vec<String>>,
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
        let mut ctx = EnumCtx { check: self, monitor, found: None, log: None };
        unsafe { EnumWindows(cover_proc, &mut ctx as *mut EnumCtx as LPARAM) };
        ctx.found
    }

    /// Like [`CoverCheck::covered`], but also lists every visible window with the verdict.
    pub fn diagnose(&self, monitor: RECT) -> (Option<Cover>, Vec<String>) {
        let mut ctx = EnumCtx { check: self, monitor, found: None, log: Some(Vec::new()) };
        unsafe { EnumWindows(cover_proc, &mut ctx as *mut EnumCtx as LPARAM) };
        (ctx.found, ctx.log.unwrap_or_default())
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
            ctx.found = Some(Cover { class: class_name(hwnd), title: window_title(hwnd), reason });
            if ctx.log.is_some() {
                1
            } else {
                0
            }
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

// ---- autostart -----------------------------------------------------------------------------

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE: &str = "Windmuehle";

/// Whether the autostart entry points at this executable.
pub fn autostart_enabled() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    unsafe {
        let mut key: HKEY = 0;
        if RegOpenKeyExW(HKEY_CURRENT_USER, wide(RUN_KEY).as_ptr(), 0, KEY_READ, &mut key) != 0 {
            return false;
        }
        let mut buf = [0u16; 1024];
        let mut len = (buf.len() * 2) as u32;
        let mut kind = 0;
        let ok = RegQueryValueExW(key, wide(RUN_VALUE).as_ptr(), std::ptr::null_mut(), &mut kind, buf.as_mut_ptr() as *mut u8, &mut len) == 0;
        RegCloseKey(key);
        ok && from_wide(&buf).trim_matches('"').eq_ignore_ascii_case(&exe.to_string_lossy())
    }
}

/// Add or remove the autostart entry (current user only).
pub fn set_autostart(on: bool) -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    unsafe {
        let mut key: HKEY = 0;
        if RegOpenKeyExW(HKEY_CURRENT_USER, wide(RUN_KEY).as_ptr(), 0, KEY_WRITE, &mut key) != 0 {
            return false;
        }
        let ok = if on {
            let value = wide(&format!("\"{}\"", exe.to_string_lossy()));
            RegSetValueExW(key, wide(RUN_VALUE).as_ptr(), 0, REG_SZ, value.as_ptr() as *const u8, (value.len() * 2) as u32) == 0
        } else {
            let r = RegDeleteValueW(key, wide(RUN_VALUE).as_ptr());
            r == 0 || r == 2 // ERROR_FILE_NOT_FOUND: already gone
        };
        RegCloseKey(key);
        ok
    }
}

// ---- tray icon -----------------------------------------------------------------------------

/// A small windmill drawn in code: dark disc, golden line through a pivot, a few points.
pub fn make_icon(size: i32) -> HICON {
    let s = size.max(16) as usize;
    let mut px = vec![[0f32; 4]; s * s]; // straight RGBA
    let k = s as f32 / 32.0;
    let c = s as f32 / 2.0;
    let cover = |d: f32| (0.5 - d).clamp(0.0, 1.0); // signed distance -> coverage
    let over = |dst: &mut [f32; 4], rgb: [f32; 3], a: f32| {
        let out_a = a + dst[3] * (1.0 - a);
        if out_a > 0.0 {
            for i in 0..3 {
                dst[i] = (rgb[i] * a + dst[i] * dst[3] * (1.0 - a)) / out_a;
            }
        }
        dst[3] = out_a;
    };
    let hex = |v: u32| [((v >> 16) & 255) as f32 / 255.0, ((v >> 8) & 255) as f32 / 255.0, (v & 255) as f32 / 255.0];
    let (dx, dy) = (0.819_f32, -0.574_f32); // line direction, about 35 degrees
    let dots = [(-8.5, -3.0), (6.0, 7.5), (-3.5, 9.0), (8.5, -8.0), (-6.5, -10.0)];
    for y in 0..s {
        for x in 0..s {
            let (fx, fy) = (x as f32 + 0.5 - c, y as f32 + 0.5 - c);
            let p = &mut px[y * s + x];
            let disc = fx.hypot(fy) - 15.5 * k;
            over(p, hex(0x0B1020), cover(disc));
            let inside = cover(disc);
            let line = (fx * dy - fy * dx).abs() - 1.1 * k;
            over(p, hex(0xFFDB99), cover(line) * inside);
            for (ox, oy) in dots {
                let d = (fx - ox * k).hypot(fy - oy * k) - 1.7 * k;
                over(p, hex(0xB3CCFF), cover(d) * inside);
            }
            let pivot = fx.hypot(fy) - 2.8 * k;
            over(p, hex(0xFFCC66), cover(pivot));
        }
    }
    let bgra: Vec<u8> = px
        .iter()
        .flat_map(|p| {
            let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            [b(p[2]), b(p[1]), b(p[0]), b(p[3])]
        })
        .collect();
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
