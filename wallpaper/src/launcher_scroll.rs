//! A scrolling area for a page that is longer than the window (the cat's page).
//!
//! It is a child window that holds the page's controls. It moves them when the page is scrolled
//! (mouse wheel, a thin bar at its right edge, the keyboard moving to a control that is out of
//! sight), clips them so nothing reaches over the header or the footer, and paints the cards
//! behind them (the window cannot: the area covers it). Everything the controls report
//! (commands, colours, owner-drawn drop-downs) is passed on to the window that owns the area, so
//! the pages are built and handled the same way as the others.

use std::cell::RefCell;

use crate::launcher_widgets::{self as widgets, rgb};
use crate::win32::*;

const CLASS: &str = "WindmillScroll";
/// A control got the keyboard focus (`wp`): scroll it into view. Posted by the widget layer.
pub const WM_REVEAL: u32 = WM_APP + 20;
const WM_MOUSEWHEEL: u32 = 0x020A;
const WM_LBUTTONDOWN: u32 = 0x0201;
const WM_PRINTCLIENT: u32 = 0x0318;
const WM_DRAWITEM: u32 = 0x002B;
const WM_MEASUREITEM: u32 = 0x002C;
const SW_SCROLLCHILDREN: u32 = 0x1;
const SW_INVALIDATE: u32 = 0x2;
const SW_ERASE: u32 = 0x4;
/// Width of the bar's strip at the right edge, in 96-dpi pixels, and of the thumb in it.
const STRIP: i32 = 14;
const THUMB: i32 = 6;

#[repr(C)]
struct PaintStruct {
    dc: HDC,
    erase: BOOL,
    rect: RECT,
    restore: BOOL,
    update: BOOL,
    reserved: [u8; 32],
}

#[link(name = "user32")]
unsafe extern "system" {
    fn BeginPaint(window: HWND, paint: *mut PaintStruct) -> HDC;
    fn EndPaint(window: HWND, paint: *const PaintStruct) -> BOOL;
    fn ScrollWindowEx(window: HWND, dx: i32, dy: i32, scroll: *const RECT, clip: *const RECT, region: isize, update: *mut RECT, flags: u32) -> i32;
}

#[derive(Default)]
struct State {
    scale: f32,
    /// How far the content is scrolled up, in pixels.
    offset: i32,
    /// The height of everything, in pixels.
    content: i32,
    /// The cards behind the controls, in the area's own pixels with nothing scrolled.
    cards: Vec<RECT>,
    /// While the thumb is dragged: the pointer's y and the offset it started at.
    drag: Option<(i32, i32)>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn px(v: i32) -> i32 {
    STATE.with(|s| (v as f32 * s.borrow().scale).round() as i32)
}

/// Make the area, `x`, `y`, `w`, `h` in the parent's pixels. Cards and content come after.
pub unsafe fn create(parent: HWND, x: i32, y: i32, w: i32, h: i32, scale: f32) -> HWND {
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
    STATE.with(|s| *s.borrow_mut() = State { scale, ..State::default() });
    CreateWindowExW(WS_EX_CONTROLPARENT, wide(CLASS).as_ptr(), wide("").as_ptr(), WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN | WS_CLIPSIBLINGS, x, y, w, h, parent, 0, hinst, std::ptr::null_mut())
}

/// A card behind some of the controls, in the area's pixels (not scrolled).
pub fn add_card(rect: RECT) {
    STATE.with(|s| s.borrow_mut().cards.push(rect));
}

/// How tall everything is, in pixels.
pub fn set_content(height: i32) {
    STATE.with(|s| s.borrow_mut().content = height);
}

pub fn offset() -> i32 {
    STATE.with(|s| s.borrow().offset)
}

fn max_offset(view: i32) -> i32 {
    STATE.with(|s| (s.borrow().content - view).max(0))
}

unsafe fn view_height(window: HWND) -> i32 {
    let mut r = RECT::default();
    GetClientRect(window, &mut r);
    r.height()
}

/// The bar's thumb in the area's pixels, when there is something to scroll.
fn thumb(view: i32, width: i32) -> Option<RECT> {
    STATE.with(|s| {
        let s = s.borrow();
        let max = (s.content - view).max(0);
        if max == 0 || s.content <= 0 {
            return None;
        }
        let length = (view as i64 * view as i64 / s.content as i64).max(px_of(s.scale, 32) as i64) as i32;
        let travel = view - length;
        let top = (s.offset as i64 * travel as i64 / max as i64) as i32;
        let w = px_of(s.scale, THUMB);
        let right = width - px_of(s.scale, 4);
        Some(RECT { left: right - w, top, right, bottom: top + length })
    })
}

fn px_of(scale: f32, v: i32) -> i32 {
    (v as f32 * scale).round() as i32
}

/// Scroll to `offset` (pixels), within what there is.
pub unsafe fn scroll_to(window: HWND, offset: i32) {
    let view = view_height(window);
    let new = offset.clamp(0, max_offset(view));
    let old = STATE.with(|s| std::mem::replace(&mut s.borrow_mut().offset, new));
    if new == old {
        return;
    }
    ScrollWindowEx(window, 0, old - new, std::ptr::null(), std::ptr::null(), 0, std::ptr::null_mut(), SW_SCROLLCHILDREN | SW_INVALIDATE | SW_ERASE);
    // The bar is repainted whole (its old thumb was scrolled along with the rest).
    let mut r = RECT::default();
    GetClientRect(window, &mut r);
    InvalidateRect(window, &RECT { left: r.right - px(STRIP), ..r }, 1);
    UpdateWindow(window);
}

pub unsafe fn scroll_by(window: HWND, delta: i32) {
    scroll_to(window, offset() + delta);
}

unsafe fn paint(window: HWND, dc: HDC, bar_only: bool) {
    let p = widgets::palette();
    let mut r = RECT::default();
    GetClientRect(window, &mut r);
    if !bar_only {
        FillRect(dc, &r, widgets::brush(p.window));
        let (offset, cards) = STATE.with(|s| {
            let s = s.borrow();
            (s.offset, s.cards.clone())
        });
        for c in cards {
            let c = RECT { top: c.top - offset, bottom: c.bottom - offset, ..c };
            if c.bottom > 0 && c.top < r.bottom {
                widgets::rounded(dc, c, px(8), 1, p.card, p.line, p.window);
            }
        }
    }
    if let Some(t) = thumb(r.height(), r.width()) {
        let hot = STATE.with(|s| s.borrow().drag.is_some());
        let color = if hot { p.dim } else { p.field_line };
        widgets::rounded(dc, t, t.width() / 2, 0, color, color, p.window);
    }
}

unsafe fn forward(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    SendMessageW(GetParent(window), msg, wp, lp)
}

unsafe extern "system" fn proc(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND | WM_NOTIFY | WM_DRAWITEM | WM_MEASUREITEM | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => forward(window, msg, wp, lp),
        WM_ERASEBKGND => {
            // Painting it all here keeps a scroll from flickering; the bar is added by WM_PAINT.
            paint(window, wp as HDC, false);
            1
        }
        WM_PAINT => {
            let mut ps: PaintStruct = std::mem::zeroed();
            let dc = BeginPaint(window, &mut ps);
            paint(window, dc, true);
            EndPaint(window, &ps);
            0
        }
        WM_PRINTCLIENT => {
            paint(window, wp as HDC, false);
            0
        }
        WM_MOUSEWHEEL => {
            let delta = (wp >> 16) as u16 as i16 as i32;
            scroll_by(window, -delta * px(56) / 120);
            0
        }
        WM_LBUTTONDOWN => {
            let (x, y) = ((lp & 0xFFFF) as u16 as i16 as i32, ((lp >> 16) & 0xFFFF) as u16 as i16 as i32);
            let mut r = RECT::default();
            GetClientRect(window, &mut r);
            if x >= r.right - px(STRIP) {
                match thumb(r.height(), r.width()) {
                    Some(t) if y >= t.top && y < t.bottom => {
                        STATE.with(|s| s.borrow_mut().drag = Some((y, s.borrow().offset)));
                        SetCapture(window);
                    }
                    Some(t) => scroll_by(window, if y < t.top { -r.height() * 9 / 10 } else { r.height() * 9 / 10 }),
                    None => {}
                }
            }
            0
        }
        WM_MOUSEMOVE => {
            if let Some((y0, off0)) = STATE.with(|s| s.borrow().drag) {
                let y = ((lp >> 16) & 0xFFFF) as u16 as i16 as i32;
                let mut r = RECT::default();
                GetClientRect(window, &mut r);
                let view = r.height();
                if let Some(t) = thumb(view, r.width()) {
                    let travel = (view - t.height()).max(1);
                    scroll_to(window, off0 + ((y - y0) as i64 * max_offset(view) as i64 / travel as i64) as i32);
                }
            }
            0
        }
        0x0202 | 0x0215 => {
            // Button up, or the capture was taken away.
            if STATE.with(|s| s.borrow_mut().drag.take()).is_some() {
                ReleaseCapture();
                InvalidateRect(window, std::ptr::null(), 0);
            }
            0
        }
        WM_REVEAL => {
            // Not while a mouse button is down: the page must not move under a click.
            if GetAsyncKeyState(VK_LBUTTON) >= 0 {
                let child = wp as HWND;
                let (mut r, mut me) = (RECT::default(), RECT::default());
                GetWindowRect(child, &mut r);
                GetWindowRect(window, &mut me);
                let view = view_height(window);
                let margin = px(8);
                let (top, bottom) = (r.top - me.top, r.bottom - me.top);
                if top < margin {
                    scroll_by(window, top - margin);
                } else if bottom > view - margin {
                    scroll_by(window, bottom - view + margin);
                }
            }
            0
        }
        _ => DefWindowProcW(window, msg, wp, lp),
    }
}

#[allow(dead_code)]
const _: u32 = rgb(0, 0, 0);
