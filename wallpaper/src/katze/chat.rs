//! A small window to talk to the cat (AI stage 3), and to enter the API key for it.

use std::cell::{Cell, RefCell};

use super::ffi::*;
use crate::i18n::tr;
use crate::win32::*;

const CLASS: &str = "WindmillCatChat";
const ID_LOG: i32 = 10;
const ID_INPUT: i32 = 11;
const ID_SEND: i32 = IDOK as i32;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// Asking for the API key.
    Key,
    Chat,
}

thread_local! {
    static WINDOW: Cell<HWND> = const { Cell::new(0) };
    static SUBMITTED: RefCell<Vec<(Mode, String)>> = const { RefCell::new(Vec::new()) };
    static NOTIFY: Cell<HWND> = const { Cell::new(0) };
    static MODE: Cell<Mode> = const { Cell::new(Mode::Chat) };
    static FONT: Cell<isize> = const { Cell::new(0) };
}

/// The open chat window (for `IsDialogMessageW` in the message loop), or 0.
pub fn window() -> HWND {
    WINDOW.with(|w| w.get())
}

/// What was typed and sent since the last call.
pub fn take_submitted() -> Vec<(Mode, String)> {
    SUBMITTED.with(|s| std::mem::take(&mut *s.borrow_mut()))
}

unsafe fn item(id: i32) -> HWND {
    GetDlgItem(window(), id)
}

fn text_of(h: HWND) -> String {
    unsafe {
        let n = SendMessageW(h, WM_GETTEXTLENGTH, 0, 0).max(0) as usize;
        let mut buf = vec![0u16; n + 1];
        SendMessageW(h, WM_GETTEXT, buf.len(), buf.as_mut_ptr() as isize);
        from_wide(&buf[..n])
    }
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        DM_GETDEFID => (DC_HASDEFID << 16 | ID_SEND as usize) as LRESULT,
        WM_COMMAND => {
            if (wp & 0xFFFF) as i32 == ID_SEND {
                let input = item(ID_INPUT);
                let t = text_of(input).trim().to_string();
                if !t.is_empty() {
                    SUBMITTED.with(|s| s.borrow_mut().push((MODE.with(|m| m.get()), t)));
                    SetWindowTextW(input, wide("").as_ptr());
                    let n = NOTIFY.with(|n| n.get());
                    if n != 0 {
                        PostMessageW(n, super::host::WM_KI, 0, 0);
                    }
                }
                SetFocus(input);
                return 0;
            }
            if (wp & 0xFFFF) as u32 == IDCANCEL {
                DestroyWindow(hwnd);
                return 0;
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_ERASEBKGND => {
            if crate::theme::erase_background(hwnd, wp as HDC) {
                1
            } else {
                DefWindowProcW(hwnd, msg, wp, lp)
            }
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_CTLCOLORBTN => match crate::theme::ctl_color(msg, wp as HDC, false, false) {
            Some(brush) => brush,
            None => DefWindowProcW(hwnd, msg, wp, lp),
        },
        WM_CTLCOLORSTATIC => {
            // The read-only conversation sits on the edit boxes' background (dark), or on
            // white as always (light).
            let is_log = lp == item(ID_LOG);
            if let Some(brush) = crate::theme::ctl_color(if is_log { WM_CTLCOLOREDIT } else { msg }, wp as HDC, false, false) {
                return brush;
            }
            if is_log {
                SetBkColor(wp as HDC, GetSysColor(COLOR_WINDOW));
                return GetSysColorBrush(COLOR_WINDOW);
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            WINDOW.with(|w| w.set(0));
            let f = FONT.with(|f| f.replace(0));
            if f != 0 {
                DeleteObject(f);
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// Open (or bring forward) the window. `notify` gets `WM_KI` when something was sent.
pub fn open(notify: HWND, title: &str, intro: &str, mode: Mode, history: &[(bool, String)], name: &str) {
    unsafe {
        let existing = window();
        if existing != 0 {
            set_mode(mode, intro);
            ShowWindow(existing, SW_RESTORE);
            SetForegroundWindow(existing);
            return;
        }
        NOTIFY.with(|n| n.set(notify));
        static REGISTERED: std::sync::Once = std::sync::Once::new();
        let class = wide(CLASS);
        REGISTERED.call_once(|| {
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: Some(proc_),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: GetModuleHandleW(std::ptr::null()),
                hIcon: 0,
                hCursor: LoadCursorW(0, IDC_ARROW as *const u16),
                hbrBackground: GetSysColorBrush(15), // COLOR_BTNFACE
                lpszMenuName: std::ptr::null(),
                lpszClassName: class.as_ptr(),
                hIconSm: 0,
            };
            RegisterClassExW(&wc);
        });
        let mut pt = POINT::default();
        GetCursorPos(&mut pt);
        let s = monitor_dpi(MonitorFromPoint(pt, MONITOR_DEFAULTTOPRIMARY)) as f32 / 96.0;
        let px = |v: f32| (v * s) as i32;
        let (w, h) = (px(440.0), px(540.0));
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        let hwnd = CreateWindowExW(
            WS_EX_CONTROLPARENT,
            class.as_ptr(),
            wide(title).as_ptr(),
            style,
            (pt.x - w / 2).max(0),
            (pt.y - h).max(0),
            w,
            h,
            0,
            0,
            GetModuleHandleW(std::ptr::null()),
            std::ptr::null_mut(),
        );
        if hwnd == 0 {
            return;
        }
        WINDOW.with(|x| x.set(hwnd));
        let mut rc = RECT::default();
        GetClientRect(hwnd, &mut rc);
        let (cw, ch) = (rc.right, rc.bottom);
        let font = CreateFontW(-px(14.0), 0, 0, 0, FW_NORMAL, 0, 0, 0, 1, 0, 0, 5, 0, wide("Segoe UI").as_ptr());
        FONT.with(|f| f.set(font));
        let inst = GetModuleHandleW(std::ptr::null());
        let mk = |class: &str, text: &str, style: u32, ex: u32, x: i32, y: i32, w: i32, h: i32, id: i32| {
            let c = CreateWindowExW(ex, wide(class).as_ptr(), wide(text).as_ptr(), WS_CHILD | WS_VISIBLE | style, x, y, w, h, hwnd, id as HMENU, inst, std::ptr::null_mut());
            SendMessageW(c, WM_SETFONT, font as usize, 1);
            c
        };
        let m = px(12.0);
        mk("STATIC", intro, SS_LEFT, 0, m, m, cw - 2 * m, px(54.0), 20);
        let log_top = m + px(60.0);
        let input_h = px(28.0);
        let log_h = ch - log_top - input_h - 2 * m;
        let log = mk("EDIT", "", ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL | WS_VSCROLL | WS_TABSTOP, WS_EX_CLIENTEDGE, m, log_top, cw - 2 * m, log_h, ID_LOG);
        let bw = px(90.0);
        let input = mk("EDIT", "", ES_AUTOHSCROLL | WS_TABSTOP, WS_EX_CLIENTEDGE, m, ch - m - input_h, cw - 3 * m - bw, input_h, ID_INPUT);
        SendMessageW(input, EM_SETLIMITTEXT, 600, 0);
        mk("BUTTON", tr("Senden", "Send"), BS_DEFPUSHBUTTON | WS_TABSTOP, 0, cw - m - bw, ch - m - input_h, bw, input_h, ID_SEND);
        let _ = log;
        MODE.with(|x| x.set(Mode::Chat));
        set_mode(mode, intro);
        for (user, text) in history {
            append(if *user { tr("Du", "You") } else { name }, text);
        }
        crate::theme::style_tree(hwnd);
        ShowWindow(hwnd, SW_SHOWNORMAL);
        SetForegroundWindow(hwnd);
        SetFocus(input);
    }
}

/// The look changed while the window is open.
pub fn retheme() {
    let w = window();
    if w != 0 {
        crate::theme::style_tree(w);
    }
}

/// Switch between entering the key (hidden input) and talking.
pub fn set_mode(mode: Mode, intro: &str) {
    unsafe {
        if window() == 0 {
            return;
        }
        MODE.with(|m| m.set(mode));
        SetWindowTextW(GetDlgItem(window(), 20), wide(intro).as_ptr());
        let input = item(ID_INPUT);
        SendMessageW(input, EM_SETPASSWORDCHAR, if mode == Mode::Key { 0x2022 } else { 0 }, 0);
        SendMessageW(input, EM_SETLIMITTEXT, if mode == Mode::Key { 300 } else { 600 }, 0);
        SetWindowTextW(input, wide("").as_ptr());
        RedrawWindow(input, std::ptr::null(), 0, RDW_INVALIDATE);
    }
}

/// Add a line to the conversation.
pub fn append(who: &str, text: &str) {
    unsafe {
        let log = item(ID_LOG);
        if log == 0 {
            return;
        }
        let n = SendMessageW(log, WM_GETTEXTLENGTH, 0, 0) as usize;
        let mut line = String::new();
        if n > 0 {
            line.push_str("\r\n\r\n");
        }
        line.push_str(who);
        line.push_str(": ");
        line.push_str(&text.replace("\r\n", "\n").replace('\n', "\r\n"));
        SendMessageW(log, EM_SETSEL, n, n as isize);
        SendMessageW(log, EM_REPLACESEL, 0, wide(&line).as_ptr() as isize);
    }
}

pub fn close() {
    let w = window();
    if w != 0 {
        unsafe { DestroyWindow(w) };
    }
}
