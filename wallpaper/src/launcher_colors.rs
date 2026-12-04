//! Dark painting for launcher controls while Win32 still owns their behavior and accessibility.

use crate::win32::*;

const COMBO: usize = 1;
const TABS: usize = 2;
const CHECK: usize = 3;

pub const DRAW_ITEM: u32 = 0x002b;
pub const MEASURE_ITEM: u32 = 0x002c;
pub const OWNER_DRAW_COMBO: u32 = 0x0210; // CBS_HASSTRINGS | CBS_OWNERDRAWFIXED

#[repr(C)]
struct Paint {
    dc: HDC,
    erase: BOOL,
    rect: RECT,
    restore: BOOL,
    update: BOOL,
    reserved: [u8; 32],
}

#[repr(C)]
pub struct DrawItem {
    kind: u32,
    id: u32,
    item: u32,
    action: u32,
    state: u32,
    window: HWND,
    dc: HDC,
    rect: RECT,
    data: usize,
}

#[repr(C)]
pub struct MeasureItem {
    kind: u32,
    id: u32,
    item: u32,
    width: u32,
    height: u32,
    data: usize,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn BeginPaint(window: HWND, paint: *mut Paint) -> HDC;
    fn EndPaint(window: HWND, paint: *const Paint) -> BOOL;
    fn FrameRect(dc: HDC, rect: *const RECT, brush: HBRUSH) -> i32;
    fn DrawFocusRect(dc: HDC, rect: *const RECT) -> BOOL;
    fn DrawTextW(dc: HDC, text: *const u16, count: i32, rect: *mut RECT, flags: u32) -> i32;
    fn GetFocus() -> HWND;
    fn IsWindowEnabled(window: HWND) -> BOOL;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn SelectObject(dc: HDC, object: isize) -> isize;
}

type Subclass = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM, usize, usize) -> LRESULT;

#[link(name = "comctl32")]
unsafe extern "system" {
    fn SetWindowSubclass(window: HWND, proc: Option<Subclass>, id: usize, data: usize) -> BOOL;
    fn RemoveWindowSubclass(window: HWND, proc: Option<Subclass>, id: usize) -> BOOL;
    fn DefSubclassProc(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT;
}

pub unsafe fn attach(window: HWND, class: &str, style: u32) {
    let kind = match class {
        "COMBOBOX" => COMBO,
        "SysTabControl32" => TABS,
        "BUTTON" if style & 0xf == BS_AUTOCHECKBOX => CHECK,
        _ => return,
    };
    SetWindowSubclass(window, Some(paint_control), kind, 0);
}

unsafe fn block(dc: HDC, rect: RECT, color: u32, border: Option<u32>) {
    let brush = CreateSolidBrush(color);
    FillRect(dc, &rect, brush);
    DeleteObject(brush);
    if let Some(color) = border {
        let brush = CreateSolidBrush(color);
        FrameRect(dc, &rect, brush);
        DeleteObject(brush);
    }
}

unsafe fn draw_text(dc: HDC, text: &[u16], mut rect: RECT, color: u32, center: bool) {
    SetBkMode(dc, 1);
    SetTextColor(dc, color);
    let align = u32::from(center);
    DrawTextW(dc, text.as_ptr(), -1, &mut rect, align | 0x04 | 0x20 | 0x8000);
}

unsafe fn combo_text(window: HWND, item: usize) -> Vec<u16> {
    let size = SendMessageW(window, 0x0149, item, 0);
    if size < 0 {
        return vec![0];
    }
    let mut buffer = vec![0; size as usize + 1];
    SendMessageW(window, 0x0148, item, buffer.as_mut_ptr() as LPARAM);
    buffer
}

pub unsafe fn measure_combo(item: &mut MeasureItem, dpi: u32) -> bool {
    if item.kind != 3 {
        return false;
    }
    item.height = (20 * dpi + 48) / 96;
    true
}

pub unsafe fn draw_combo(item: &DrawItem) -> bool {
    if item.kind != 3 {
        return false;
    }
    let selected = item.state & 1 != 0;
    let (background, foreground) = if crate::theme::dark(false) {
        (if selected { 0x006a_431e } else { crate::theme::FIELD }, if item.state & 4 != 0 { 0x0099_9999 } else { crate::theme::TEXT })
    } else {
        (GetSysColor(if selected { COLOR_HIGHLIGHT } else { COLOR_WINDOW }), GetSysColor(if item.state & 4 != 0 { COLOR_GRAYTEXT } else if selected { 14 } else { 8 }))
    };
    block(item.dc, item.rect, background, None);
    if item.item != u32::MAX {
        let mut rect = item.rect;
        rect.left += 4;
        draw_text(item.dc, &combo_text(item.window, item.item as usize), rect, foreground, false);
    }
    if item.state & 0x10 != 0 {
        DrawFocusRect(item.dc, &item.rect);
    }
    true
}

unsafe fn render(window: HWND, dc: HDC, kind: usize) {
    let mut rect = RECT::default();
    GetClientRect(window, &mut rect);
    let font = SendMessageW(window, 0x0031, 0, 0);
    let old = if font != 0 { SelectObject(dc, font) } else { 0 };
    let dpi = GetDeviceCaps(dc, LOGPIXELSX).max(96);
    let px = |n| (n * dpi + 48) / 96;
    let focused = GetFocus() == window;
    let border = if focused { 0x00da_a66b } else { 0x0065_6565 };
    let text = if IsWindowEnabled(window) != 0 { crate::theme::TEXT } else { 0x0099_9999 };
    match kind {
        COMBO => {
            block(dc, rect, crate::theme::FIELD, Some(border));
            let x = rect.right - px(12);
            let y = rect.height() / 2;
            for (offset, half) in [(0, 4), (1, 3), (2, 2), (3, 1)] {
                block(dc, RECT { left: x - px(half), top: y + px(offset), right: x + px(half) + 1, bottom: y + px(offset + 1) }, text, None);
            }
            rect.left += px(5);
            rect.right -= px(22);
            let index = SendMessageW(window, CB_GETCURSEL, 0, 0);
            if index >= 0 {
                draw_text(dc, &combo_text(window, index as usize), rect, text, false);
            }
        }
        CHECK => {
            block(dc, rect, crate::theme::BACKGROUND, None);
            let top = (rect.height() - px(14)) / 2;
            let ticked = SendMessageW(window, BM_GETCHECK, 0, 0) != 0;
            block(dc, RECT { left: 0, top, right: px(14), bottom: top + px(14) }, if ticked { 0x006a_431e } else { crate::theme::FIELD }, Some(border));
            if ticked {
                draw_text(dc, &wide("✓"), RECT { left: 0, top: top - px(1), right: px(14), bottom: top + px(15) }, text, true);
            }
            rect.left += px(19);
            draw_text(dc, &wide(&crate::launcher::text(window)), rect, text, false);
            if focused {
                DrawFocusRect(dc, &rect);
            }
        }
        TABS => {
            block(dc, rect, crate::theme::BACKGROUND, Some(0x0065_6565));
            let selected = SendMessageW(window, 0x130b, 0, 0);
            for (index, label) in crate::launcher::tab_labels().into_iter().enumerate() {
                let mut tab = RECT::default();
                if SendMessageW(window, 0x130a, index, &mut tab as *mut RECT as LPARAM) != 0 {
                    let active = index as isize == selected;
                    block(dc, tab, if active { 0x0044_4444 } else { crate::theme::FIELD }, Some(if active { border } else { 0x0053_5353 }));
                    draw_text(dc, &wide(label), tab, text, true);
                }
            }
        }
        _ => {}
    }
    if old != 0 {
        SelectObject(dc, old);
    }
}

unsafe extern "system" fn paint_control(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM, kind: usize, _: usize) -> LRESULT {
    if msg == 0x0082 { // WM_NCDESTROY
        RemoveWindowSubclass(window, Some(paint_control), kind);
    }
    if !crate::theme::dark(false) {
        return DefSubclassProc(window, msg, wp, lp);
    }
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut paint: Paint = std::mem::zeroed();
            let dc = BeginPaint(window, &mut paint);
            if dc != 0 {
                render(window, dc, kind);
            }
            EndPaint(window, &paint);
            0
        }
        0x0318 => { // WM_PRINTCLIENT
            render(window, wp as HDC, kind);
            0
        }
        _ => {
            let result = DefSubclassProc(window, msg, wp, lp);
            // Preserve the native selection, key, button and focus behavior.
            if matches!(msg, 0x0007 | 0x0008 | 0x000a | 0x000c | 0x0100 | 0x0101 | 0x0201 | 0x0202 | 0x014e | 0x014f | 0x00f1 | 0x130c) {
                InvalidateRect(window, std::ptr::null(), 0);
            }
            result
        }
    }
}
