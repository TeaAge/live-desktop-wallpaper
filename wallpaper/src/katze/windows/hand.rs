//! The Windows side of her paw on the mouse pointer: what the system can tell about whether the
//! pointer may be touched ([`facts`]), and the one call that moves it ([`put`]). The decision
//! itself is `windmill_cat::pointer::may_push`. A question Windows does not answer counts
//! against the push.
//!
//! Nothing here sends a click or a key.
//!
//! What cannot be found out: screen sharing as such (Windows 10 has no way to ask; presentation
//! mode, and a camera, microphone or screen capture in use stand in for it), remote control by
//! programs that do not tell Windows, and a game in a window that neither hides nor confines
//! the pointer.

use std::ffi::c_void;

use windmill_cat::pointer::{Facts, Hand};
use windmill_cat::world::Rect;

use super::ffi::*;
use crate::win32::*;

/// Any mouse button is down.
pub fn any_button() -> bool {
    // Left, right, middle and the two side buttons.
    [VK_LBUTTON, VK_RBUTTON, 0x04, 0x05, 0x06].iter().any(|&k| unsafe { GetAsyncKeyState(k) } as u16 & 0x8000 != 0)
}

/// The screen the pointer is on, and its scaling (1 = 100 %).
fn screen_at(p: POINT) -> Option<(Rect, f32)> {
    unsafe {
        let monitor = MonitorFromPoint(p, MONITOR_DEFAULTTONULL);
        if monitor == 0 {
            return None;
        }
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, rcMonitor: RECT::default(), rcWork: RECT::default(), dwFlags: 0 };
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return None;
        }
        let r = info.rcMonitor;
        Some((Rect { l: r.left as f32, t: r.top as f32, r: r.right as f32, b: r.bottom as f32 }, monitor_dpi(monitor) as f32 / 96.0))
    }
}

/// What her paw sees in this frame.
pub fn look(pointer: (i32, i32), since_key: f32) -> Hand {
    let scale = screen_at(POINT { x: pointer.0, y: pointer.1 }).map_or(1.0, |s| s.1);
    Hand { pointer, button: any_button(), since_key, scale }
}

/// The screen the pointer is on; an empty one (which allows no push) if there is none.
pub fn area(p: (i32, i32)) -> Rect {
    screen_at(POINT { x: p.0, y: p.1 }).map_or(Rect { l: 0.0, t: 0.0, r: 0.0, b: 0.0 }, |s| s.0)
}

/// Move the pointer. Only for the positions `windmill_cat::pointer::Paw` hands out.
pub fn put(p: (i32, i32)) {
    unsafe { SetCursorPos(p.0, p.1) };
}

/// Everything Windows can tell, asked at the moment her paw meets the pointer. The pointer's
/// speed and the time since the last push are filled in by `Paw::strike`. `fullscreen`: any
/// screen is filled by a program (see `DeskWatch::anything_fills_a_screen`), or nobody is there.
pub fn facts(enabled: bool, fullscreen: bool, since_key: f32, explainable: bool) -> Facts {
    Facts {
        enabled,
        button: any_button(),
        since_key,
        fullscreen,
        interruptible: accepts_interruptions(),
        remote: remote(),
        on_air: on_air(),
        pointer_free: pointer_free(),
        assistive: assistive(),
        explainable,
        ..Facts::default()
    }
}

/// Not away, not in an exclusive fullscreen game or a presentation, not in quiet time.
/// "Busy" passes here: Windows also says so for invisible overlays that fill the screen, and
/// she would never be allowed. The caller looks at the windows itself, for the `fullscreen`
/// fact, whatever Windows says.
fn accepts_interruptions() -> bool {
    let mut state = 0i32;
    unsafe { SHQueryUserNotificationState(&mut state) == 0 && matches!(state, QUNS_ACCEPTS_NOTIFICATIONS | QUNS_BUSY) }
}

/// A remote desktop session, or one that is being remote controlled.
fn remote() -> bool {
    unsafe { GetSystemMetrics(SM_REMOTESESSION) != 0 || GetSystemMetrics(SM_REMOTECONTROL) != 0 }
}

/// The pointer is shown and belongs to nobody in particular: not hidden (games, video, touch),
/// not confined to part of the screen, not captured, no menu open, no window being moved.
fn pointer_free() -> bool {
    unsafe {
        let mut cursor = CURSORINFO { cbSize: std::mem::size_of::<CURSORINFO>() as u32, flags: 0, hCursor: 0, ptScreenPos: POINT::default() };
        if GetCursorInfo(&mut cursor) == 0 || cursor.flags != CURSOR_SHOWING {
            return false;
        }
        let (x, y) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
        let all = RECT { left: x, top: y, right: x + GetSystemMetrics(SM_CXVIRTUALSCREEN), bottom: y + GetSystemMetrics(SM_CYVIRTUALSCREEN) };
        let mut clip = RECT::default();
        if GetClipCursor(&mut clip) == 0 || clip != all {
            return false;
        }
        let mut gui: GUITHREADINFO = std::mem::zeroed();
        gui.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
        // Thread 0: whichever program is in front.
        GetGUIThreadInfo(0, &mut gui) != 0 && gui.hwndCapture == 0 && gui.flags & GUI_BUSY_WITH_THE_MOUSE == 0
    }
}

/// A screen reader or "mouse keys" is on: then the pointer is somebody's careful work.
fn assistive() -> bool {
    unsafe {
        let mut reader: BOOL = 0;
        if SystemParametersInfoW(SPI_GETSCREENREADER, 0, &mut reader as *mut BOOL as *mut c_void, 0) == 0 || reader != 0 {
            return true;
        }
        let size = std::mem::size_of::<MOUSEKEYS>() as u32;
        let mut keys: MOUSEKEYS = std::mem::zeroed();
        keys.cbSize = size;
        SystemParametersInfoW(SPI_GETMOUSEKEYS, size, &mut keys as *mut MOUSEKEYS as *mut c_void, 0) == 0 || keys.dwFlags & MKF_MOUSEKEYSON != 0
    }
}

/// An open registry key, closed on drop.
pub(super) struct Key(HKEY);

impl Key {
    pub(super) fn open(parent: HKEY, sub: &str) -> Option<Key> {
        let mut key: HKEY = 0;
        (unsafe { RegOpenKeyExW(parent, wide(sub).as_ptr(), 0, KEY_READ, &mut key) } == 0).then_some(Key(key))
    }

    fn subkeys(&self) -> Vec<String> {
        let mut names = Vec::new();
        // Registry key names have at most 255 characters.
        let mut buf = [0u16; 256];
        for i in 0..1000 {
            let mut len = buf.len() as u32;
            let none = std::ptr::null_mut();
            let r = unsafe { RegEnumKeyExW(self.0, i, buf.as_mut_ptr(), &mut len, none, std::ptr::null_mut(), none, std::ptr::null_mut()) };
            if r != 0 {
                break;
            }
            names.push(String::from_utf16_lossy(&buf[..len as usize]));
        }
        names
    }

    pub(super) fn number(&self, name: &str) -> Option<u64> {
        let (mut value, mut kind, mut len) = (0u64, 0u32, 8u32);
        let r = unsafe { RegQueryValueExW(self.0, wide(name).as_ptr(), std::ptr::null_mut(), &mut kind, &mut value as *mut u64 as *mut u8, &mut len) };
        (r == 0).then_some(value)
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        unsafe { RegCloseKey(self.0) };
    }
}

/// The camera, the microphone or screen capture is in use right now, going by the record
/// Windows keeps for its privacy settings: an entry with a start and no stop yet.
fn on_air() -> bool {
    const STORE: &str = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore";
    let Some(store) = Key::open(HKEY_CURRENT_USER, STORE) else { return true };
    let mut now = 0u64;
    let boot = unsafe {
        GetSystemTimeAsFileTime(&mut now);
        // FILETIME counts in 100 ns, the tick counter in ms.
        now.saturating_sub(GetTickCount64().saturating_mul(10_000))
    };
    ["microphone", "webcam", "graphicsCaptureProgrammatic", "graphicsCaptureWithoutBorder"]
        .iter()
        .any(|device| Key::open(store.0, device).is_some_and(|k| in_use(&k, boot)))
}

fn in_use(key: &Key, boot: u64) -> bool {
    key.subkeys().iter().any(|name| {
        let Some(app) = Key::open(key.0, name) else { return true };
        // Desktop programs are listed one level further down.
        if name == "NonPackaged" {
            return in_use(&app, boot);
        }
        // An entry from before the computer started was left behind by a program that died.
        app.number("LastUsedTimeStop") == Some(0) && app.number("LastUsedTimeStart").is_none_or(|start| start >= boot)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only asks; nothing is moved. By hand: `cargo test what_windows_says -- --ignored --nocapture`.
    #[test]
    #[ignore = "depends on the desktop it runs on"]
    fn what_windows_says() {
        let filled = crate::katze::sys::desk::DeskWatch::new(1.0, false).anything_fills_a_screen();
        println!("{:#?}", facts(true, filled, 600.0, true));
    }
}
