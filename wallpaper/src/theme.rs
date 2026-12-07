//! Windows appearance preference shared by the wallpaper and cat processes.

use crate::win32::*;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

static DARK: AtomicBool = AtomicBool::new(false);
static TRAY_DARK: AtomicBool = AtomicBool::new(false);

#[repr(C)]
struct HighContrast {
    size: u32,
    flags: u32,
    scheme: *mut u16,
}

/// High contrast always overrides the application preference.
pub fn high_contrast() -> bool {
    let mut hc = HighContrast { size: std::mem::size_of::<HighContrast>() as u32, flags: 0, scheme: std::ptr::null_mut() };
    unsafe { SystemParametersInfoW(0x0042, hc.size, &mut hc as *mut _ as *mut c_void, 0) != 0 && hc.flags & 1 != 0 }
}

fn system_light(name: &str) -> bool {
    unsafe {
        let mut key = 0;
        if RegOpenKeyExW(HKEY_CURRENT_USER, wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize").as_ptr(), 0, KEY_READ, &mut key) != 0 {
            return true;
        }
        let mut value = 1u32;
        let mut kind = 0u32;
        let mut len = 4u32;
        let status = RegQueryValueExW(key, wide(name).as_ptr(), std::ptr::null_mut(), &mut kind, &mut value as *mut _ as *mut u8, &mut len);
        RegCloseKey(key);
        status != 0 || kind != REG_DWORD || len != 4 || value != 0
    }
}

/// Re-read system and application preferences. Returns whether visible colors changed.
pub fn refresh(design: u32) -> bool {
    let hc = high_contrast();
    let choose = |tray| !hc && match design {
        1 => false,
        2 => true,
        _ => !system_light(if tray { "SystemUsesLightTheme" } else { "AppsUseLightTheme" }),
    };
    let dark = choose(false);
    let tray = choose(true);
    let changed = DARK.swap(dark, Ordering::Relaxed) != dark;
    let tray_changed = TRAY_DARK.swap(tray, Ordering::Relaxed) != tray;
    changed || tray_changed
}

pub fn refresh_saved() -> bool {
    refresh(crate::settings::Settings::load(&crate::settings::path()).design)
}

pub fn dark(tray: bool) -> bool {
    if tray { TRAY_DARK.load(Ordering::Relaxed) } else { DARK.load(Ordering::Relaxed) }
}

pub const BACKGROUND: u32 = 0x0020_2020;
pub const FIELD: u32 = 0x0030_3030;
pub const TEXT: u32 = 0x00ee_eeee;

pub fn brush(field: bool) -> HBRUSH {
    static BACK: OnceLock<isize> = OnceLock::new();
    static EDIT: OnceLock<isize> = OnceLock::new();
    *if field { &EDIT } else { &BACK }.get_or_init(|| unsafe { CreateSolidBrush(if field { FIELD } else { BACKGROUND }) })
}

pub unsafe fn control_color(dc: HDC, field: bool) -> HBRUSH {
    SetTextColor(dc, TEXT);
    SetBkColor(dc, if field { FIELD } else { BACKGROUND });
    brush(field)
}

unsafe extern "system" fn theme_child(hwnd: HWND, _: LPARAM) -> BOOL {
    // Edit fields and combo boxes get the dark field look (border, drop-down list).
    let mut class = [0u16; 16];
    let n = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32).max(0) as usize;
    let field = matches!(from_wide(&class[..n]).to_ascii_lowercase().as_str(), "edit" | "combobox");
    let dll = LoadLibraryW(wide("uxtheme.dll").as_ptr());
    if dll != 0 {
        let proc = GetProcAddress(dll, b"SetWindowTheme\0".as_ptr());
        if !proc.is_null() {
            let set: unsafe extern "system" fn(HWND, *const u16, *const u16) -> i32 = std::mem::transmute(proc);
            let name = wide(if field { "DarkMode_CFD" } else { "DarkMode_Explorer" });
            let _ = set(hwnd, if dark(false) { name.as_ptr() } else { std::ptr::null() }, std::ptr::null());
        }
        FreeLibrary(dll);
    }
    1
}

pub fn redraw(hwnd: HWND) {
    if hwnd == 0 { return; }
    unsafe {
        title_bar(hwnd);
        EnumChildWindows(hwnd, Some(theme_child), 0);
        RedrawWindow(hwnd, std::ptr::null(), 0, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN);
    }
}

/// Opt into native menu colors only on builds where ordinal 135 uses the app-mode signature.
pub fn menu() {
    #[repr(C)]
    struct Version { size: u32, major: u32, minor: u32, build: u32, platform: u32, text: [u16; 128] }
    unsafe {
        let ntdll = GetModuleHandleW(wide("ntdll.dll").as_ptr());
        let ver = GetProcAddress(ntdll, b"RtlGetVersion\0".as_ptr());
        if ver.is_null() { return; }
        let get: unsafe extern "system" fn(*mut Version) -> i32 = std::mem::transmute(ver);
        let mut v: Version = std::mem::zeroed();
        v.size = std::mem::size_of::<Version>() as u32;
        if get(&mut v) != 0 || v.major < 10 || (v.major == 10 && v.build < 18362) { return; }
        let dll = LoadLibraryW(wide("uxtheme.dll").as_ptr());
        if dll == 0 { return; }
        let proc = GetProcAddress(dll, 135usize as *const u8);
        if !proc.is_null() {
            let set: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(proc);
            let _ = set(if high_contrast() { 0 } else if dark(true) { 2 } else { 3 });
            let flush = GetProcAddress(dll, 136usize as *const u8);
            if !flush.is_null() {
                let flush: unsafe extern "system" fn() = std::mem::transmute(flush);
                flush();
            }
        }
        FreeLibrary(dll);
    }
}

/// Request a matching title bar on Windows versions that support it.
pub fn title_bar(hwnd: HWND) {
    unsafe {
        let dll = LoadLibraryW(wide("dwmapi.dll").as_ptr());
        if dll == 0 { return; }
        let proc = GetProcAddress(dll, b"DwmSetWindowAttribute\0".as_ptr());
        if !proc.is_null() {
            let set: unsafe extern "system" fn(HWND, u32, *const c_void, u32) -> i32 = std::mem::transmute(proc);
            let enabled = dark(false) as i32;
            if set(hwnd, 20, &enabled as *const _ as *const c_void, 4) != 0 {
                let _ = set(hwnd, 19, &enabled as *const _ as *const c_void, 4);
            }
        }
        FreeLibrary(dll);
    }
}
