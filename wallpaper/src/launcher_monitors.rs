//! The monitor chooser of the settings window. After a click on a picture of the gallery (with
//! more than one monitor) a small window of the program's own style opens: every detected monitor
//! is a box in the arrangement Windows has (relative size and position, numbered, the main one
//! marked, with what it shows now), and "All monitors" and "Spanned over all" are below. A click
//! on a box picks the wallpaper for that monitor.

use std::cell::RefCell;

use crate::i18n::tr;
use crate::launcher_widgets::{self as widgets, Role, Surface, Widget};
use crate::win32::*;

const CLASS: &str = "WindmillMonitorChoice";
const ID_ALL: u32 = 101;
const ID_SPANNED: u32 = 102;
/// The size of the window's inside and of the area for the monitors, in 96-dpi pixels.
const WIDTH: i32 = 560;
const HEIGHT: i32 = 350;
const MAP: RECT = RECT { left: 20, top: 58, right: 540, bottom: 238 };
const WM_LBUTTONDOWN: u32 = 0x0201;
const WM_PRINTCLIENT: u32 = 0x0318;
const WM_MOUSELEAVE: u32 = 0x02A3;
const DT_CENTER: u32 = 0x1;
const DT_SINGLELINE: u32 = 0x20;
const DT_NOPREFIX: u32 = 0x800;
const DT_END_ELLIPSIS: u32 = 0x8000;
const DT_VCENTER: u32 = 0x4;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Choice {
    All,
    Spanned,
    Monitor(usize),
}

/// What the chooser shows of one monitor.
#[derive(Clone)]
pub struct Shown {
    /// Where it lies on the desktop.
    pub rect: RECT,
    pub primary: bool,
    /// The title of the wallpaper it shows now.
    pub current: String,
}

#[repr(C)]
struct PaintStruct {
    dc: HDC,
    erase: BOOL,
    rect: RECT,
    restore: BOOL,
    update: BOOL,
    reserved: [u8; 32],
}

#[repr(C)]
struct TrackMouse {
    size: u32,
    flags: u32,
    window: HWND,
    time: u32,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn BeginPaint(window: HWND, paint: *mut PaintStruct) -> HDC;
    fn EndPaint(window: HWND, paint: *const PaintStruct) -> BOOL;
    fn DrawTextW(hdc: HDC, text: *const u16, len: i32, rect: *mut RECT, format: u32) -> i32;
    fn TrackMouseEvent(event: *mut TrackMouse) -> BOOL;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn SelectObject(hdc: HDC, obj: isize) -> isize;
}

#[derive(Default)]
struct State {
    done: bool,
    result: Option<Choice>,
    scale: f32,
    font: isize,
    head_font: isize,
    monitors: Vec<Shown>,
    /// Where the boxes are, in the window's pixels.
    boxes: Vec<RECT>,
    hover: Option<usize>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// Fit the monitors' rectangles (any origin, may be negative) into `w`×`h`, centred, keeping
/// their proportions, with `gap` pixels between neighbours.
pub fn fit(rects: &[RECT], w: i32, h: i32, gap: i32) -> Vec<RECT> {
    let (Some(left), Some(top), Some(right), Some(bottom)) =
        (rects.iter().map(|r| r.left).min(), rects.iter().map(|r| r.top).min(), rects.iter().map(|r| r.right).max(), rects.iter().map(|r| r.bottom).max())
    else {
        return Vec::new();
    };
    let (bw, bh) = (((right - left) as f64).max(1.0), ((bottom - top) as f64).max(1.0));
    let k = (w as f64 / bw).min(h as f64 / bh);
    let (ox, oy) = ((w as f64 - bw * k) / 2.0, (h as f64 - bh * k) / 2.0);
    rects
        .iter()
        .map(|r| {
            let (l, t) = ((r.left - left) as f64 * k + ox, (r.top - top) as f64 * k + oy);
            let (rr, b) = ((r.right - left) as f64 * k + ox, (r.bottom - top) as f64 * k + oy);
            let (l, t, rr, b) = (l.round() as i32 + gap, t.round() as i32 + gap, rr.round() as i32 - gap, b.round() as i32 - gap);
            RECT { left: l, top: t, right: rr.max(l + 1), bottom: b.max(t + 1) }
        })
        .collect()
}

fn px(v: i32) -> i32 {
    STATE.with(|s| (v as f32 * s.borrow().scale).round() as i32)
}

unsafe fn text(dc: HDC, font: isize, s: &str, rect: RECT, color: u32) {
    let old = SelectObject(dc, font);
    SetBkMode(dc, 1);
    SetTextColor(dc, color);
    let mut r = rect;
    DrawTextW(dc, wide(s).as_ptr(), -1, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);
    SelectObject(dc, old);
}

unsafe fn paint(dc: HDC) {
    let p = widgets::palette();
    STATE.with(|s| {
        let s = s.borrow();
        let line = px(16);
        for (i, (b, m)) in s.boxes.iter().zip(&s.monitors).enumerate() {
            let hot = s.hover == Some(i);
            let (inner, border) = if hot { (p.accent_soft, p.accent) } else { (p.field, p.field_line) };
            widgets::rounded(dc, *b, px(8), if hot { px(2).max(2) } else { 1 }, inner, border, p.window);
            // Number, then as many lines as fit: size, "main monitor", what it shows now.
            let mut lines: Vec<(String, u32)> = vec![(format!("{} × {}", m.rect.width(), m.rect.height()), p.dim)];
            if m.primary {
                lines.push((tr("Hauptmonitor", "Main monitor").to_string(), p.accent));
            }
            if !m.current.is_empty() {
                lines.push((m.current.clone(), p.text));
            }
            let head = px(30);
            let fit = ((b.height() - head - px(8)) / line).clamp(0, lines.len() as i32);
            let total = head + fit * line;
            let mut y = b.top + (b.height() - total) / 2;
            text(dc, s.head_font, &(i + 1).to_string(), RECT { left: b.left, top: y, right: b.right, bottom: y + head }, p.text);
            y += head;
            for (t, c) in lines.iter().take(fit as usize) {
                text(dc, s.font, t, RECT { left: b.left + px(6), top: y, right: b.right - px(6), bottom: y + line }, *c);
                y += line;
            }
        }
    });
}

unsafe fn hit(x: i32, y: i32) -> Option<usize> {
    STATE.with(|s| s.borrow().boxes.iter().position(|b| x >= b.left && x < b.right && y >= b.top && y < b.bottom))
}

fn finish(choice: Option<Choice>) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.result = choice;
        s.done = true;
    });
}

unsafe extern "system" fn proc(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (x, y) = ((lp & 0xFFFF) as u16 as i16 as i32, ((lp >> 16) & 0xFFFF) as u16 as i16 as i32);
    match msg {
        WM_COMMAND => {
            match (wp & 0xFFFF) as u32 {
                ID_ALL => finish(Some(Choice::All)),
                ID_SPANNED => finish(Some(Choice::Spanned)),
                IDCANCEL => finish(None),
                _ => {}
            }
            0
        }
        WM_CLOSE => {
            finish(None);
            0
        }
        WM_ERASEBKGND => {
            let mut r = RECT::default();
            GetClientRect(window, &mut r);
            FillRect(wp as HDC, &r, widgets::brush(widgets::palette().window));
            1
        }
        WM_PAINT => {
            let mut ps: PaintStruct = std::mem::zeroed();
            let dc = BeginPaint(window, &mut ps);
            paint(dc);
            EndPaint(window, &ps);
            0
        }
        WM_PRINTCLIENT => {
            paint(wp as HDC);
            0
        }
        WM_MOUSEMOVE => {
            let now = hit(x, y);
            if STATE.with(|s| std::mem::replace(&mut s.borrow_mut().hover, now)) != now {
                InvalidateRect(window, std::ptr::null(), 0);
                let mut leave = TrackMouse { size: std::mem::size_of::<TrackMouse>() as u32, flags: 0x2, window, time: 0 };
                TrackMouseEvent(&mut leave);
            }
            0
        }
        WM_MOUSELEAVE => {
            if STATE.with(|s| s.borrow_mut().hover.take()).is_some() {
                InvalidateRect(window, std::ptr::null(), 0);
            }
            0
        }
        WM_LBUTTONDOWN => {
            if let Some(i) = hit(x, y) {
                finish(Some(Choice::Monitor(i)));
            }
            0
        }
        WM_KEYDOWN => {
            // 1 to 9: the monitor with that number.
            let n = STATE.with(|s| s.borrow().monitors.len());
            if (0x31..=0x39).contains(&wp) && ((wp - 0x31) as usize) < n {
                finish(Some(Choice::Monitor(wp - 0x31)));
            }
            0
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => widgets::label_color(wp as HDC, lp as HWND),
        _ => DefWindowProcW(window, msg, wp, lp),
    }
}

/// Make and show the chooser for `picture` over `owner` (the caller runs it with [`run`]).
#[allow(clippy::too_many_arguments)]
pub unsafe fn open(owner: HWND, scale: f32, font: isize, head_font: isize, picture: &str, monitors: Vec<Shown>) -> HWND {
    static REGISTER: std::sync::Once = std::sync::Once::new();
    let hinst = GetModuleHandleW(std::ptr::null());
    REGISTER.call_once(|| {
        let class = wide(CLASS);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: 0,
            hCursor: LoadCursorW(0, 32512 as *const u16),
            hbrBackground: 0,
            lpszMenuName: std::ptr::null(),
            lpszClassName: class.as_ptr(),
            hIconSm: 0,
        };
        RegisterClassExW(&wc);
    });
    let rects: Vec<RECT> = monitors.iter().map(|m| m.rect).collect();
    STATE.with(|s| *s.borrow_mut() = State { scale, font, head_font, monitors, ..State::default() });
    let area = RECT { left: px(MAP.left), top: px(MAP.top), right: px(MAP.right), bottom: px(MAP.bottom) };
    let boxes = fit(&rects, area.width(), area.height(), px(4)).into_iter().map(|b| RECT { left: b.left + area.left, top: b.top + area.top, right: b.right + area.left, bottom: b.bottom + area.top }).collect();
    STATE.with(|s| s.borrow_mut().boxes = boxes);

    let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
    let mut r = RECT { left: 0, top: 0, right: px(WIDTH), bottom: px(HEIGHT) };
    AdjustWindowRectEx(&mut r, style, 0, WS_EX_CONTROLPARENT);
    let mut o = RECT::default();
    GetWindowRect(owner, &mut o);
    let (w, h) = (r.width(), r.height());
    let (x, y) = (o.left + (o.width() - w) / 2, o.top + (o.height() - h) / 2);
    let title = tr("Monitor wählen", "Choose a monitor");
    let dlg = CreateWindowExW(WS_EX_CONTROLPARENT, wide(CLASS).as_ptr(), wide(title).as_ptr(), style, x, y, w, h, owner, 0, hinst, std::ptr::null_mut());
    if dlg == 0 {
        return 0;
    }
    let child = |class: &str, text: &str, style: u32, cx: i32, cy: i32, cw: i32, ch: i32, id: u32| {
        let c = CreateWindowExW(0, wide(class).as_ptr(), wide(text).as_ptr(), WS_CHILD | WS_VISIBLE | style, px(cx), px(cy), px(cw), px(ch), dlg, id as HMENU, hinst, std::ptr::null_mut());
        SendMessageW(c, WM_SETFONT, font as WPARAM, 1);
        c
    };
    let heading = if crate::i18n::english() { format!("Where should “{picture}” run?") } else { format!("Wo soll „{picture}“ laufen?") };
    let t = child("STATIC", &heading, 0x80 /* SS_NOPREFIX */, 20, 16, 520, 24, 0);
    widgets::label(t, Surface::Window, Role::Text);
    SendMessageW(t, WM_SETFONT, head_font as WPARAM, 1);
    let t = child("STATIC", tr("Klicke einen Monitor an (oder drücke seine Nummer).", "Click a monitor (or press its number)."), 0x80, 20, 36, 520, 20, 0);
    widgets::label(t, Surface::Window, Role::Dim);
    let both = child("BUTTON", tr("Alle Monitore", "All monitors"), WS_TABSTOP | BS_PUSHBUTTON, 20, 256, 180, 34, ID_ALL);
    widgets::dress(both, Widget::Button, Surface::Window);
    let span = child("BUTTON", tr("Über alle gespannt", "Spanned over all"), WS_TABSTOP | BS_PUSHBUTTON, 208, 256, 180, 34, ID_SPANNED);
    widgets::dress(span, Widget::Button, Surface::Window);
    let cancel = child("BUTTON", tr("Abbrechen", "Cancel"), WS_TABSTOP | BS_PUSHBUTTON, 440, 256, 100, 34, IDCANCEL);
    widgets::dress(cancel, Widget::Button, Surface::Window);
    let t = child("STATIC", tr("„Alle“ zeigt es auf jedem Monitor, „gespannt“ als ein großes Bild über alle zusammen.", "“All” shows it on every monitor, “spanned” as one large picture across all of them."), 0x80, 20, 300, 520, 36, 0);
    widgets::label(t, Surface::Window, Role::Dim);
    crate::theme::redraw(dlg);
    ShowWindow(dlg, SW_SHOW);
    dlg
}

/// The middle of each box in the window's pixels (the screenshot test moves a pointer there).
#[cfg(test)]
pub fn box_centres() -> Vec<(i32, i32)> {
    STATE.with(|s| s.borrow().boxes.iter().map(|b| ((b.left + b.right) / 2, (b.top + b.bottom) / 2)).collect())
}

/// Run the open chooser until a choice is made (`None`: cancelled), then close it.
pub unsafe fn run(dlg: HWND, owner: HWND) -> Option<Choice> {
    EnableWindow(owner, 0);
    SetForegroundWindow(dlg);
    let mut msg: MSG = std::mem::zeroed();
    while !STATE.with(|s| s.borrow().done) {
        let got = GetMessageW(&mut msg, 0, 0, 0);
        if got <= 0 {
            if got == 0 {
                PostQuitMessage(msg.wParam as i32);
            }
            break;
        }
        if IsDialogMessageW(dlg, &mut msg) == 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    EnableWindow(owner, 1);
    DestroyWindow(dlg);
    SetForegroundWindow(owner);
    STATE.with(|s| s.borrow_mut().result.take())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT { left, top, right, bottom }
    }

    #[test]
    fn boxes_keep_the_arrangement_even_with_negative_origins() {
        // A portrait monitor to the left of the main one, a lower one to the right.
        let boxes = fit(&[r(0, 0, 1920, 1080), r(-1080, -420, 0, 1500), r(1920, 200, 3840, 1280)], 520, 180, 4);
        assert_eq!(boxes.len(), 3);
        assert!(boxes[1].right <= boxes[0].left && boxes[0].right <= boxes[2].left, "left to right as on the desktop");
        assert!(boxes[2].top > boxes[0].top, "the right one lies lower");
        assert!(boxes[1].height() > boxes[1].width(), "portrait stays portrait");
        for b in &boxes {
            assert!(b.left >= 0 && b.top >= 0 && b.right <= 520 && b.bottom <= 180, "inside the area: {b:?}");
        }
        for (i, a) in boxes.iter().enumerate() {
            for b in &boxes[i + 1..] {
                assert!(a.right <= b.left || b.right <= a.left || a.bottom <= b.top || b.bottom <= a.top, "no overlap");
            }
        }
    }
}
