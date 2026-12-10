//! The Win32 declarations only the cat needs (layered windows, input idle time, DPI per
//! monitor, DPAPI). Everything else comes from [`crate::win32`].

#![allow(non_snake_case, non_camel_case_types, clippy::upper_case_acronyms, dead_code)]

use std::ffi::c_void;

use crate::win32::*;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SIZE {
    pub cx: i32,
    pub cy: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct BLENDFUNCTION {
    pub BlendOp: u8,
    pub BlendFlags: u8,
    pub SourceConstantAlpha: u8,
    pub AlphaFormat: u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct BITMAPINFO {
    pub bmiHeader: BITMAPINFOHEADER,
    pub bmiColors: [u32; 1],
}

impl BITMAPINFO {
    /// A 32-bit top-down DIB of `w`×`h` pixels.
    pub fn top_down(w: i32, h: i32) -> BITMAPINFO {
        BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: 0,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [0],
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct LASTINPUTINFO {
    pub cbSize: u32,
    pub dwTime: u32,
}

#[repr(C)]
pub struct DATA_BLOB {
    pub cbData: u32,
    pub pbData: *mut u8,
}

pub const WS_EX_TOPMOST: u32 = 0x0000_0008;
pub const HWND_TOPMOST: HWND = -1;
pub const SW_HIDE: i32 = 0;
pub const SW_SHOWNOACTIVATE: i32 = 4;
pub const ULW_ALPHA: u32 = 2;
pub const AC_SRC_OVER: u8 = 0;
pub const AC_SRC_ALPHA: u8 = 1;
pub const GWLP_USERDATA: i32 = -21;
pub const GW_OWNER: u32 = 4;

pub const WM_MOUSEACTIVATE: u32 = 0x0021;
pub const MA_NOACTIVATE: isize = 3;
pub const WM_LBUTTONDOWN: u32 = 0x0201;
pub const WM_RBUTTONDOWN: u32 = 0x0204;
pub const WM_CONTEXTMENU: u32 = 0x007B;
pub const WM_QUERYENDSESSION: u32 = 0x0011;

pub const IDC_ARROW: usize = 32512;
pub const IDC_HAND: usize = 32649;

pub const SM_SWAPBUTTON: i32 = 23;
pub const VK_RBUTTON: i32 = 0x02;

pub const WDA_NONE: u32 = 0;
pub const WDA_EXCLUDEFROMCAPTURE: u32 = 0x11;

pub const DWMWA_EXTENDED_FRAME_BOUNDS: u32 = 9;

pub const EVENT_OBJECT_DESTROY: u32 = 0x8001;
pub const EVENT_OBJECT_SHOW: u32 = 0x8002;
pub const EVENT_OBJECT_HIDE: u32 = 0x8003;
pub const EVENT_OBJECT_LOCATIONCHANGE: u32 = 0x800B;
pub const OBJID_WINDOW: i32 = 0;

pub const WS_CAPTION_ONLY: u32 = 0x00C0_0000;
pub const WS_THICKFRAME: u32 = 0x0004_0000;
pub const WS_EX_APPWINDOW: u32 = 0x0004_0000;

pub const CREATE_WAITABLE_TIMER_HIGH_RESOLUTION: u32 = 0x2;
pub const TIMER_ALL_ACCESS: u32 = 0x1F_0003;

pub const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;

pub const DT_CENTER: u32 = 0x1;
pub const DT_WORDBREAK: u32 = 0x10;
pub const DT_CALCRECT: u32 = 0x400;
pub const DT_NOPREFIX: u32 = 0x800;
pub const SRCCOPY: u32 = 0x00CC_0020;

pub const ES_MULTILINE: u32 = 0x4;
pub const ES_PASSWORD: u32 = 0x20;
pub const ES_AUTOVSCROLL: u32 = 0x40;
pub const ES_READONLY: u32 = 0x800;
pub const EM_SETSEL: u32 = 0xB1;
pub const EM_REPLACESEL: u32 = 0xC2;
pub const EM_SETPASSWORDCHAR: u32 = 0xCC;
pub const EM_SETLIMITTEXT: u32 = 0xC5;
pub const WM_GETTEXTLENGTH: u32 = 0x000E;
pub const WM_GETTEXT: u32 = 0x000D;
pub const DM_GETDEFID: u32 = 0x0400;
pub const DC_HASDEFID: usize = 0x534B;

/// SHQueryUserNotificationState: a full-screen program, a game or a presentation.
pub const QUNS_BUSY: i32 = 2;
pub const QUNS_RUNNING_D3D_FULL_SCREEN: i32 = 3;
pub const QUNS_PRESENTATION_MODE: i32 = 4;
pub const QUNS_ACCEPTS_NOTIFICATIONS: i32 = 5;

// ---- the mouse pointer: whether her paw may touch it -----------------------------------------

#[repr(C)]
pub struct CURSORINFO {
    pub cbSize: u32,
    pub flags: u32,
    pub hCursor: isize,
    pub ptScreenPos: POINT,
}

#[repr(C)]
pub struct GUITHREADINFO {
    pub cbSize: u32,
    pub flags: u32,
    pub hwndActive: HWND,
    pub hwndFocus: HWND,
    pub hwndCapture: HWND,
    pub hwndMenuOwner: HWND,
    pub hwndMoveSize: HWND,
    pub hwndCaret: HWND,
    pub rcCaret: RECT,
}

#[repr(C)]
pub struct MOUSEKEYS {
    pub cbSize: u32,
    pub dwFlags: u32,
    pub iMaxSpeed: u32,
    pub iTimeToMaxSpeed: u32,
    pub iCtrlSpeed: u32,
    pub dwReserved1: u32,
    pub dwReserved2: u32,
}

/// Only this: shown, and not suppressed for touch or pen.
pub const CURSOR_SHOWING: u32 = 1;
/// GUITHREADINFO flags: moving or sizing a window (2), in a menu (4, 8, 16).
pub const GUI_BUSY_WITH_THE_MOUSE: u32 = 0x2 | 0x4 | 0x8 | 0x10;
pub const SM_REMOTECONTROL: i32 = 0x2001;
pub const SPI_GETMOUSEKEYS: u32 = 0x0036;
pub const SPI_GETSCREENREADER: u32 = 0x0046;
pub const MKF_MOUSEKEYSON: u32 = 0x1;

#[link(name = "user32")]
extern "system" {
    pub fn UpdateLayeredWindow(
        hwnd: HWND,
        dst: HDC,
        pt_dst: *const POINT,
        size: *const SIZE,
        src: HDC,
        pt_src: *const POINT,
        key: u32,
        blend: *const BLENDFUNCTION,
        flags: u32,
    ) -> BOOL;
    pub fn GetLastInputInfo(info: *mut LASTINPUTINFO) -> BOOL;
    pub fn GetCapture() -> HWND;
    pub fn SetCursorPos(x: i32, y: i32) -> BOOL;
    pub fn GetCursorInfo(info: *mut CURSORINFO) -> BOOL;
    pub fn GetClipCursor(rect: *mut RECT) -> BOOL;
    pub fn GetGUIThreadInfo(thread: u32, info: *mut GUITHREADINFO) -> BOOL;
    pub fn ClientToScreen(hwnd: HWND, point: *mut POINT) -> BOOL;
    pub fn SetWindowDisplayAffinity(hwnd: HWND, affinity: u32) -> BOOL;
    pub fn GetTickCount() -> u32;
    pub fn DrawTextW(hdc: HDC, text: *const u16, len: i32, rect: *mut RECT, format: u32) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    pub fn CreateCompatibleDC(hdc: HDC) -> HDC;
    pub fn SelectObject(hdc: HDC, obj: isize) -> isize;
    pub fn BitBlt(dst: HDC, x: i32, y: i32, w: i32, h: i32, src: HDC, sx: i32, sy: i32, rop: u32) -> BOOL;
    pub fn CreateDIBSection(hdc: HDC, info: *const BITMAPINFO, usage: u32, bits: *mut *mut c_void, section: HANDLE, offset: u32) -> HBITMAP;
}

#[link(name = "shell32")]
extern "system" {
    pub fn SHQueryUserNotificationState(state: *mut i32) -> i32;
    pub fn SHGetSpecialFolderLocation(hwnd: HWND, folder: i32, pidl: *mut *mut c_void) -> i32;
    pub fn ShellExecuteW(hwnd: HWND, op: *const u16, file: *const u16, params: *const u16, dir: *const u16, show: i32) -> isize;
}

#[link(name = "crypt32")]
extern "system" {
    pub fn CryptProtectData(
        data_in: *const DATA_BLOB,
        description: *const u16,
        entropy: *const DATA_BLOB,
        reserved: *const c_void,
        prompt: *const c_void,
        flags: u32,
        data_out: *mut DATA_BLOB,
    ) -> BOOL;
    pub fn CryptUnprotectData(
        data_in: *const DATA_BLOB,
        description: *mut *mut u16,
        entropy: *const DATA_BLOB,
        reserved: *const c_void,
        prompt: *const c_void,
        flags: u32,
        data_out: *mut DATA_BLOB,
    ) -> BOOL;
}

#[link(name = "advapi32")]
extern "system" {
    pub fn RegEnumKeyExW(
        key: HKEY,
        index: u32,
        name: *mut u16,
        name_len: *mut u32,
        reserved: *mut u32,
        class: *mut u16,
        class_len: *mut u32,
        last_written: *mut u64,
    ) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    pub fn LocalFree(mem: *mut c_void) -> *mut c_void;
    pub fn GetSystemTimeAsFileTime(time: *mut u64);
}

/// WinHTTP for the local AI stages: straight to this PC, no proxy, no redirects.
pub const WINHTTP_ACCESS_TYPE_NO_PROXY: u32 = 1;
pub const WINHTTP_OPTION_REDIRECT_POLICY: u32 = 88;
pub const WINHTTP_OPTION_REDIRECT_POLICY_NEVER: u32 = 0;

#[link(name = "winhttp")]
extern "system" {
    pub fn WinHttpSetOption(handle: isize, option: u32, buffer: *const c_void, len: u32) -> BOOL;
}

// ---- functions that only newer Windows versions have, looked up at run time -----------------

type SetThreadDpiAwarenessContext = unsafe extern "system" fn(isize) -> isize;
type GetDpiForMonitor = unsafe extern "system" fn(HMONITOR, i32, *mut u32, *mut u32) -> i32;
pub type DwmGetWindowAttribute = unsafe extern "system" fn(HWND, u32, *mut c_void, u32) -> i32;

unsafe fn lookup(dll: &str, name: &[u8]) -> *const c_void {
    let lib = LoadLibraryW(wide(dll).as_ptr());
    if lib == 0 {
        return std::ptr::null();
    }
    GetProcAddress(lib, name.as_ptr())
}

/// Make this thread see real pixels on every monitor (the exe's manifest only says
/// "DPI aware" for the whole system, which would blur the cat on a second monitor with a
/// different scale). Windows 10 1607 and later; older systems keep the system DPI.
pub fn per_monitor_dpi() -> bool {
    unsafe {
        let f = lookup("user32.dll", b"SetThreadDpiAwarenessContext\0");
        if f.is_null() {
            return false;
        }
        let f = std::mem::transmute::<*const c_void, SetThreadDpiAwarenessContext>(f);
        // -4: per monitor v2, -3: per monitor.
        f(-4) != 0 || f(-3) != 0
    }
}

/// DPI of a monitor (96 = 100 %).
pub fn monitor_dpi(mon: HMONITOR) -> u32 {
    static F: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let f = *F.get_or_init(|| unsafe { lookup("shcore.dll", b"GetDpiForMonitor\0") as usize });
    if f != 0 {
        let f = unsafe { std::mem::transmute::<usize, GetDpiForMonitor>(f) };
        let (mut x, mut y) = (0u32, 0u32);
        if unsafe { f(mon, 0, &mut x, &mut y) } == 0 && x > 0 {
            return x;
        }
    }
    unsafe {
        let dc = GetDC(0);
        let d = GetDeviceCaps(dc, LOGPIXELSX);
        ReleaseDC(0, dc);
        d.max(96) as u32
    }
}

pub fn dwm_get_window_attribute() -> Option<DwmGetWindowAttribute> {
    let f = unsafe { lookup("dwmapi.dll", b"DwmGetWindowAttribute\0") };
    (!f.is_null()).then(|| unsafe { std::mem::transmute::<*const c_void, DwmGetWindowAttribute>(f) })
}

// ---- DPAPI: secrets only this Windows user can read -------------------------------------------

/// Encrypt `data` for the current Windows user.
pub fn protect(data: &[u8]) -> Option<Vec<u8>> {
    unsafe {
        let input = DATA_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut out = DATA_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
        if CryptProtectData(&input, wide("Windmuehle Katze").as_ptr(), std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out) == 0 {
            return None;
        }
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData as *mut c_void);
        Some(v)
    }
}

/// Decrypt what [`protect`] made.
pub fn unprotect(data: &[u8]) -> Option<Vec<u8>> {
    unsafe {
        let input = DATA_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut out = DATA_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
        if CryptUnprotectData(&input, std::ptr::null_mut(), std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out) == 0 {
            return None;
        }
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData as *mut c_void);
        Some(v)
    }
}
