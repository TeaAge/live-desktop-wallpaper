//! Where the desktop icons are, so that she can sniff them, sit beside them or bat at the
//! recycle bin.
//!
//! **Read only.** The shell is asked through its own COM interface (the desktop's folder view
//! and the positions of its items), the way tools that save icon layouts do it. Nothing is read
//! from Explorer's memory, no name or file is looked at, and nothing is selected, moved or
//! opened. If any step fails there are simply no icons for her.

use std::ffi::c_void;
use std::sync::mpsc::{channel, Receiver};

use windmill_cat::world::{Icon, Rect};

use super::ffi::*;
use super::hand::Key;
use crate::com::{check, guid, Com};
use crate::vcall;
use crate::win32::*;

/// More icons than this and the rest are left out.
const MOST: i32 = 200;

const CLSID_SHELL_WINDOWS: GUID = guid(0x9BA0_5972, 0xF6A8, 0x11CF, [0xA4, 0x42, 0x00, 0xA0, 0xC9, 0x0A, 0x8F, 0x39]);
const IID_ISHELL_WINDOWS: GUID = guid(0x85CB_6900, 0x4D95, 0x11CF, [0x96, 0x0C, 0x00, 0x80, 0xC7, 0xF4, 0xEE, 0x85]);
const IID_ISERVICE_PROVIDER: GUID = guid(0x6D51_40C1, 0x7436, 0x11CE, [0x80, 0x34, 0x00, 0xAA, 0x00, 0x60, 0x09, 0xFA]);
const SID_STOP_LEVEL_BROWSER: GUID = guid(0x4C96_BE40, 0x915C, 0x11CF, [0x99, 0xD3, 0x00, 0xAA, 0x00, 0x4A, 0xE8, 0x37]);
const IID_ISHELL_BROWSER: GUID = guid(0x0002_14E2, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
const IID_ISHELL_FOLDER: GUID = guid(0x0002_14E6, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
const IID_IFOLDER_VIEW: GUID = guid(0xCDE7_25B0, 0xCCC9, 0x4519, [0x91, 0x7E, 0x32, 0x5D, 0x72, 0xFA, 0xB4, 0xCE]);

const CLSCTX_ANY: u32 = 0x17;
const APARTMENT_THREADED: u32 = 0x2;
const SWC_DESKTOP: i32 = 8;
const SWFO_NEEDDISPATCH: i32 = 1;
const SVGIO_ALLVIEW: u32 = 2;
const CSIDL_BITBUCKET: i32 = 10;
const VT_I4: u16 = 3;
const NEAREST_MONITOR: u32 = 2;

/// A COM VARIANT, as far as it is needed here: empty, or a number.
#[repr(C)]
struct Variant {
    kind: u16,
    reserved: [u16; 3],
    value: [usize; 2],
}

/// An item ID the shell allocated for us.
struct Pidl(*mut c_void);

impl Drop for Pidl {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CoTaskMemFree(self.0) };
        }
    }
}

/// Look once, on a thread of its own: Explorer may be slow to answer and the cat must not wait.
pub fn look() -> Receiver<Vec<Icon>> {
    let (send, receive) = channel();
    // If the thread cannot start, the sender is dropped and nothing arrives.
    let _ = std::thread::Builder::new().name("icons".into()).spawn(move || {
        // So that the positions are real pixels, like everything else she sees.
        per_monitor_dpi();
        let _ = send.send(now());
    });
    receive
}

/// The icons as they are now; empty if they are hidden or the shell does not say.
fn now() -> Vec<Icon> {
    unsafe {
        if CoInitializeEx(std::ptr::null_mut(), APARTMENT_THREADED) < 0 {
            return Vec::new();
        }
        let icons = read().unwrap_or_default();
        CoUninitialize();
        icons
    }
}

/// The numbers are vtable slots in the order of the Windows SDK headers. Only getters are
/// called.
///
/// # Safety
/// COM must be initialised on this thread.
unsafe fn read() -> Result<Vec<Icon>, String> {
    let mut windows = Com::null();
    check(CoCreateInstance(&CLSID_SHELL_WINDOWS, std::ptr::null_mut(), CLSCTX_ANY, &IID_ISHELL_WINDOWS, &mut windows.0), "ShellWindows")?;
    // IShellWindows::FindWindowSW: the desktop (location 0).
    let mut location = Variant { kind: VT_I4, reserved: [0; 3], value: [0; 2] };
    let mut root = Variant { kind: 0, reserved: [0; 3], value: [0; 2] };
    let mut hwnd = 0i32;
    let mut desktop = Com::null();
    let hr = vcall!(windows, 15, fn(*mut Variant, *mut Variant, i32, *mut i32, i32, *mut *mut c_void) -> i32, &mut location, &mut root, SWC_DESKTOP, &mut hwnd, SWFO_NEEDDISPATCH, &mut desktop.0);
    check(hr, "FindWindowSW")?;
    if desktop.is_null() {
        return Err("no desktop".into());
    }
    // IServiceProvider::QueryService, then IShellBrowser::QueryActiveShellView.
    let services = desktop.query(&IID_ISERVICE_PROVIDER)?;
    let mut browser = Com::null();
    check(vcall!(services, 3, fn(*const GUID, *const GUID, *mut *mut c_void) -> i32, &SID_STOP_LEVEL_BROWSER, &IID_ISHELL_BROWSER, &mut browser.0), "QueryService")?;
    if browser.is_null() {
        return Err("no browser".into());
    }
    let mut view = Com::null();
    check(vcall!(browser, 15, fn(*mut *mut c_void) -> i32, &mut view.0), "QueryActiveShellView")?;
    if view.is_null() {
        return Err("no view".into());
    }
    // IOleWindow::GetWindow. "Show desktop icons" switched off hides the list inside it.
    let mut view_window: HWND = 0;
    check(vcall!(view, 3, fn(*mut HWND) -> i32, &mut view_window), "GetWindow")?;
    let list = FindWindowExW(view_window, 0, wide("SysListView32").as_ptr(), std::ptr::null());
    if list == 0 || IsWindowVisible(list) == 0 {
        return Ok(Vec::new());
    }
    // IFolderView: GetFolder (5), Item (6), ItemCount (7), GetItemPosition (11), GetSpacing (12).
    let items = view.query(&IID_IFOLDER_VIEW)?;
    let mut cell = POINT::default();
    check(vcall!(items, 12, fn(*mut POINT) -> i32, &mut cell), "GetSpacing")?;
    let mut count = 0i32;
    check(vcall!(items, 7, fn(u32, *mut i32) -> i32, SVGIO_ALLVIEW, &mut count), "ItemCount")?;
    let mut folder = Com::null();
    let _ = vcall!(items, 5, fn(*const GUID, *mut *mut c_void) -> i32, &IID_ISHELL_FOLDER, &mut folder.0);
    let mut bin = Pidl(std::ptr::null_mut());
    let _ = SHGetSpecialFolderLocation(0, CSIDL_BITBUCKET, &mut bin.0);
    let size = icon_size();

    let mut icons = Vec::new();
    for i in 0..count.clamp(0, MOST) {
        let mut item = Pidl(std::ptr::null_mut());
        if vcall!(items, 6, fn(i32, *mut *mut c_void) -> i32, i, &mut item.0) < 0 || item.0.is_null() {
            continue;
        }
        let mut at = POINT::default();
        if vcall!(items, 11, fn(*const c_void, *mut POINT) -> i32, item.0, &mut at) != 0 || ClientToScreen(list, &mut at) == 0 {
            continue;
        }
        // IShellFolder::CompareIDs: the low word of the result is 0 for the same item.
        let is_bin = !folder.is_null() && !bin.0.is_null() && {
            let r = vcall!(folder, 7, fn(isize, *const c_void, *const c_void) -> i32, 0, item.0, bin.0);
            r >= 0 && r & 0xFFFF == 0
        };
        let scale = monitor_dpi(MonitorFromPoint(at, NEAREST_MONITOR)) as f32 / 96.0;
        icons.push(icon(at, (size as f32 * scale) as i32, cell, is_bin));
    }
    Ok(icons)
}

/// The chosen size of desktop icons at 100 % scaling: small 32, medium 48, large 96.
fn icon_size() -> i32 {
    Key::open(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\Shell\Bags\1\Desktop")
        .and_then(|k| k.number("IconSize"))
        .map_or(48, |n| n.clamp(16, 256) as i32)
}

/// The picture and its label. `at` is the top left corner of the picture on the screen,
/// `picture` its width and `cell` the grid the desktop puts icons in.
fn icon(at: POINT, picture: i32, cell: POINT, bin: bool) -> Icon {
    let w = (picture * 3 / 2).min(cell.x).max(picture);
    let h = (picture * 5 / 3).min(cell.y).max(picture);
    let l = at.x + (picture - w) / 2;
    Icon {
        // The same as long as it stays where it is.
        id: (at.x as u32) << 16 | (at.y as u32 & 0xFFFF),
        rect: Rect { l: l as f32, t: at.y as f32, r: (l + w) as f32, b: (at.y + h) as f32 },
        bin,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_icon_with_its_label_is_centred_under_the_picture() {
        let i = icon(POINT { x: 100, y: 200 }, 48, POINT { x: 76, y: 100 }, false);
        assert_eq!((i.rect.l, i.rect.t, i.rect.r, i.rect.b), (88.0, 200.0, 160.0, 280.0));
        let left = icon(POINT { x: -1800, y: 20 }, 48, POINT { x: 76, y: 100 }, true);
        assert!(left.bin && left.rect.r < 0.0, "a monitor to the left");
        assert_ne!(left.id, i.id);
        // A tight grid never makes it narrower than the picture.
        let tight = icon(POINT { x: 0, y: 0 }, 96, POINT { x: 50, y: 50 }, false);
        assert_eq!((tight.rect.w(), tight.rect.b), (96.0, 96.0));
    }

    /// Only reads, and prints only places, no names.
    /// By hand: `cargo test where_the_icons_are -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs a desktop with Explorer"]
    fn where_the_icons_are() {
        per_monitor_dpi();
        let icons = now();
        println!("{} icons", icons.len());
        for i in &icons {
            println!("{:?}{}", i.rect, if i.bin { " recycle bin" } else { "" });
        }
    }
}
