//! The look of the settings window: its colours (light, dark, high contrast) and a small widget
//! layer. The controls stay ordinary Win32 controls, so keyboard, screen readers and UI
//! Automation work as before; only their painting is replaced: switches for tick boxes, rounded
//! buttons and drop-downs, the side navigation, cards behind groups of settings and the pictures
//! of the gallery. In high contrast Windows draws the controls itself.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;

use crate::win32::*;

// ---- colours ------------------------------------------------------------------------------------

/// A COLORREF (0x00BBGGRR).
pub const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub window: u32,
    pub sidebar: u32,
    pub card: u32,
    /// Card borders and separators.
    pub line: u32,
    /// Background of buttons, drop-downs and text fields, and their border.
    pub field: u32,
    pub field_line: u32,
    pub text: u32,
    pub dim: u32,
    pub accent: u32,
    /// Behind what is chosen (navigation, gallery, segment).
    pub accent_soft: u32,
    pub on_accent: u32,
    pub hover: u32,
    /// "It is running."
    pub ok: u32,
}

const LIGHT: Palette = Palette {
    window: rgb(244, 245, 247),
    sidebar: rgb(233, 235, 239),
    card: rgb(255, 255, 255),
    line: rgb(222, 224, 229),
    field: rgb(251, 251, 252),
    field_line: rgb(190, 193, 200),
    text: rgb(27, 28, 31),
    dim: rgb(92, 96, 105),
    accent: rgb(0, 95, 184),
    accent_soft: rgb(216, 232, 250),
    on_accent: rgb(255, 255, 255),
    hover: rgb(238, 242, 248),
    ok: rgb(14, 112, 30),
};

const DARK: Palette = Palette {
    window: rgb(32, 32, 35),
    sidebar: rgb(25, 25, 27),
    card: rgb(43, 43, 47),
    line: rgb(61, 61, 66),
    field: rgb(55, 55, 60),
    field_line: rgb(92, 93, 100),
    text: rgb(238, 238, 241),
    dim: rgb(170, 172, 180),
    accent: rgb(96, 172, 255),
    accent_soft: rgb(42, 64, 93),
    on_accent: rgb(8, 22, 38),
    hover: rgb(64, 65, 72),
    ok: rgb(112, 206, 100),
};

#[cfg(test)]
thread_local! {
    /// The screenshot test shows what high contrast looks like without changing the system.
    pub static FORCE_PLAIN: Cell<bool> = const { Cell::new(false) };
}

/// High contrast: the system's colours, and Windows draws the controls.
pub fn plain() -> bool {
    #[cfg(test)]
    if FORCE_PLAIN.get() {
        return true;
    }
    crate::theme::high_contrast()
}

pub fn palette() -> Palette {
    if plain() {
        let c = |i| unsafe { GetSysColor(i) };
        let (window, text) = (c(COLOR_WINDOW), c(8));
        Palette { window, sidebar: window, card: window, line: text, field: window, field_line: text, text, dim: text, accent: c(COLOR_HIGHLIGHT), accent_soft: window, on_accent: c(14), hover: window, ok: text }
    } else if crate::theme::dark(false) {
        DARK
    } else {
        LIGHT
    }
}

/// A solid brush of a colour, made once.
pub fn brush(color: u32) -> HBRUSH {
    thread_local! {
        static BRUSHES: RefCell<HashMap<u32, HBRUSH>> = RefCell::new(HashMap::new());
    }
    BRUSHES.with(|b| *b.borrow_mut().entry(color).or_insert_with(|| unsafe { CreateSolidBrush(color) }))
}

// ---- Win32 only used for painting ---------------------------------------------------------------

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

#[repr(C)]
struct TrackMouse {
    size: u32,
    flags: u32,
    window: HWND,
    time: u32,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn BeginPaint(window: HWND, paint: *mut Paint) -> HDC;
    fn EndPaint(window: HWND, paint: *const Paint) -> BOOL;
    fn DrawFocusRect(dc: HDC, rect: *const RECT) -> BOOL;
    fn DrawTextW(hdc: HDC, text: *const u16, len: i32, rect: *mut RECT, format: u32) -> i32;
    fn GetFocus() -> HWND;
    fn IsWindowEnabled(window: HWND) -> BOOL;
    fn TrackMouseEvent(event: *mut TrackMouse) -> BOOL;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn SelectObject(hdc: HDC, obj: isize) -> isize;
    fn CreateCompatibleDC(hdc: HDC) -> HDC;
    fn CreateCompatibleBitmap(hdc: HDC, w: i32, h: i32) -> isize;
    fn BitBlt(dst: HDC, x: i32, y: i32, w: i32, h: i32, src: HDC, sx: i32, sy: i32, rop: u32) -> BOOL;
    fn SetDIBitsToDevice(dc: HDC, x: i32, y: i32, w: u32, h: u32, sx: i32, sy: i32, start: u32, lines: u32, bits: *const c_void, info: *const BITMAPINFOHEADER, usage: u32) -> i32;
}

type Subclass = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM, usize, usize) -> LRESULT;

#[link(name = "comctl32")]
unsafe extern "system" {
    fn SetWindowSubclass(window: HWND, proc: Option<Subclass>, id: usize, data: usize) -> BOOL;
    fn RemoveWindowSubclass(window: HWND, proc: Option<Subclass>, id: usize) -> BOOL;
    fn DefSubclassProc(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT;
    fn ImageList_Draw(list: isize, index: i32, dc: HDC, x: i32, y: i32, style: u32) -> BOOL;
}

const DT_CENTER: u32 = 0x1;
const DT_VCENTER: u32 = 0x4;
const DT_WORDBREAK: u32 = 0x10;
const DT_SINGLELINE: u32 = 0x20;
const DT_CALCRECT: u32 = 0x400;
const DT_NOPREFIX: u32 = 0x800;
const DT_END_ELLIPSIS: u32 = 0x8000;
const WM_PRINTCLIENT: u32 = 0x0318;
const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_GETFONT: u32 = 0x0031;
const BM_GETSTATE: u32 = 0x00F2;
const SRCCOPY: u32 = 0x00CC_0020;

// ---- drawing --------------------------------------------------------------------------------

/// `a` towards `b` by `t` (0..=1), channel by channel.
fn mix(a: u32, b: u32, t: f32) -> u32 {
    let channel = |shift: u32| {
        let (x, y) = (((a >> shift) & 0xFF) as f32, ((b >> shift) & 0xFF) as f32);
        ((x + (y - x) * t + 0.5) as u32).min(255) << shift
    };
    channel(0) | channel(8) | channel(16)
}

/// The top left corner of a rounded box, `r`×`r` pixels, row by row: `outside`, then a ring of
/// `line` pixels in `border`, then `fill`, with smooth edges.
fn corner(r: i32, line: i32, fill: u32, border: u32, outside: u32) -> Vec<u32> {
    let mut out = Vec::with_capacity((r * r).max(0) as usize);
    for y in 0..r {
        for x in 0..r {
            let (dx, dy) = (r as f32 - x as f32 - 0.5, r as f32 - y as f32 - 0.5);
            let d = (dx * dx + dy * dy).sqrt();
            let cover = |radius: i32| (radius as f32 - d + 0.5).clamp(0.0, 1.0);
            let c = mix(outside, border, cover(r));
            out.push(mix(c, fill, cover(r - line)));
        }
    }
    out
}

unsafe fn fill(dc: HDC, rect: RECT, color: u32) {
    if rect.right > rect.left && rect.bottom > rect.top {
        FillRect(dc, &rect, brush(color));
    }
}

/// Put pixels (COLORREF order, top down) on `dc`.
unsafe fn blit(dc: HDC, x: i32, y: i32, w: i32, h: i32, pixels: &[u32]) {
    // A DIB wants blue in the low byte.
    let bgr: Vec<u32> = pixels.iter().map(|&c| (c & 0x00FF00) | (c & 0xFF) << 16 | (c >> 16) & 0xFF).collect();
    let info = BITMAPINFOHEADER { biSize: 40, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: 0, biSizeImage: 0, biXPelsPerMeter: 0, biYPelsPerMeter: 0, biClrUsed: 0, biClrImportant: 0 };
    SetDIBitsToDevice(dc, x, y, w as u32, h as u32, 0, 0, 0, h as u32, bgr.as_ptr() as *const c_void, &info, DIB_RGB_COLORS);
}

/// A box with rounded corners of radius `r` and a border of `line` pixels, on `outside`.
pub unsafe fn rounded(dc: HDC, rect: RECT, r: i32, line: i32, inner: u32, border: u32, outside: u32) {
    let RECT { left, top, right, bottom } = rect;
    let r = r.min((right - left) / 2).min((bottom - top) / 2).max(0);
    fill(dc, RECT { left: left + r, top, right: right - r, bottom }, inner);
    fill(dc, RECT { left, top: top + r, right: left + r, bottom: bottom - r }, inner);
    fill(dc, RECT { left: right - r, top: top + r, right, bottom: bottom - r }, inner);
    if line > 0 {
        fill(dc, RECT { left: left + r, top, right: right - r, bottom: top + line }, border);
        fill(dc, RECT { left: left + r, top: bottom - line, right: right - r, bottom }, border);
        fill(dc, RECT { left, top: top + r, right: left + line, bottom: bottom - r }, border);
        fill(dc, RECT { left: right - line, top: top + r, right, bottom: bottom - r }, border);
    }
    if r == 0 {
        return;
    }
    let tl = corner(r, line, inner, if line > 0 { border } else { inner }, outside);
    let n = r as usize;
    for (x, y, flip_x, flip_y) in [(left, top, false, false), (right - r, top, true, false), (left, bottom - r, false, true), (right - r, bottom - r, true, true)] {
        let pixels: Vec<u32> = (0..n * n)
            .map(|i| {
                let (cx, cy) = (i % n, i / n);
                tl[(if flip_y { n - 1 - cy } else { cy }) * n + if flip_x { n - 1 - cx } else { cx }]
            })
            .collect();
        blit(dc, x, y, r, r, &pixels);
    }
}

unsafe fn text_out(dc: HDC, text: &[u16], mut rect: RECT, color: u32, flags: u32) {
    SetBkMode(dc, 1); // TRANSPARENT
    SetTextColor(dc, color);
    DrawTextW(dc, text.as_ptr(), -1, &mut rect, flags | DT_NOPREFIX);
}

/// One line, vertically centred, cut with "…" when too long.
unsafe fn line(dc: HDC, text: &str, rect: RECT, color: u32, center: bool) {
    text_out(dc, &wide(text), rect, color, DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | if center { DT_CENTER } else { 0 });
}

/// A symbol of Windows' own icon font, centred in `rect`.
unsafe fn glyph(dc: HDC, code: u16, rect: RECT, size: i32, color: u32) {
    thread_local! {
        static FONTS: RefCell<HashMap<i32, isize>> = RefCell::new(HashMap::new());
    }
    let font = FONTS.with(|f| *f.borrow_mut().entry(size).or_insert_with(|| unsafe { CreateFontW(-size, 0, 0, 0, FW_NORMAL, 0, 0, 0, 1, 0, 0, 5, 0, wide("Segoe MDL2 Assets").as_ptr()) }));
    let old = SelectObject(dc, font);
    text_out(dc, &[code, 0], rect, color, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    SelectObject(dc, old);
}

// ---- which controls look how --------------------------------------------------------------------

/// What a control sits on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Surface {
    Window,
    Sidebar,
    Card,
}

impl Surface {
    fn color(self, p: &Palette) -> u32 {
        match self {
            Surface::Window => p.window,
            Surface::Sidebar => p.sidebar,
            Surface::Card => p.card,
        }
    }
}

/// The colour of a plain text.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    Text,
    Dim,
    Good,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Widget {
    /// A tick box drawn as a switch.
    Toggle,
    Button,
    /// The one button that matters most.
    Primary,
    /// One of a row of choices.
    Segment,
    /// An entry of the side navigation, with its symbol (0 is the cat's head).
    Nav(u16),
    Combo,
    /// The picture of the cat.
    Portrait,
}

impl Widget {
    fn pack(self, surface: Surface) -> usize {
        let (kind, extra) = match self {
            Widget::Toggle => (1, 0),
            Widget::Button => (2, 0),
            Widget::Primary => (3, 0),
            Widget::Segment => (4, 0),
            Widget::Nav(g) => (5, g),
            Widget::Combo => (6, 0),
            Widget::Portrait => (7, 0),
        };
        kind | (surface as usize) << 8 | (extra as usize) << 16
    }

    fn unpack(data: usize) -> (Widget, Surface) {
        let widget = match data & 0xFF {
            1 => Widget::Toggle,
            3 => Widget::Primary,
            4 => Widget::Segment,
            5 => Widget::Nav((data >> 16) as u16),
            6 => Widget::Combo,
            7 => Widget::Portrait,
            _ => Widget::Button,
        };
        let surface = match (data >> 8) & 0xFF {
            1 => Surface::Sidebar,
            2 => Surface::Card,
            _ => Surface::Window,
        };
        (widget, surface)
    }
}

/// Paint `window` as a `widget` lying on `surface`.
pub unsafe fn dress(window: HWND, widget: Widget, surface: Surface) {
    SetWindowSubclass(window, Some(paint_widget), 1, widget.pack(surface));
}

thread_local! {
    static HOVER: Cell<HWND> = const { Cell::new(0) };
    static LABELS: RefCell<HashMap<HWND, (Surface, Role)>> = RefCell::new(HashMap::new());
    static PORTRAIT: RefCell<Option<(usize, usize, Vec<u8>)>> = const { RefCell::new(None) };
}

/// Where a plain text lies and how it is coloured (also used to change its colour).
pub fn label(window: HWND, surface: Surface, role: Role) {
    LABELS.with(|l| l.borrow_mut().insert(window, (surface, role)));
}

/// WM_CTLCOLORSTATIC / WM_CTLCOLORBTN.
pub unsafe fn label_color(dc: HDC, window: HWND) -> HBRUSH {
    let p = palette();
    let (surface, role) = LABELS.with(|l| l.borrow().get(&window).copied()).unwrap_or((Surface::Window, Role::Text));
    SetTextColor(
        dc,
        match role {
            Role::Text => p.text,
            Role::Dim => p.dim,
            Role::Good => p.ok,
        },
    );
    SetBkColor(dc, surface.color(&p));
    brush(surface.color(&p))
}

/// WM_CTLCOLOREDIT / WM_CTLCOLORLISTBOX.
pub unsafe fn field_color(dc: HDC) -> HBRUSH {
    let p = palette();
    SetTextColor(dc, p.text);
    SetBkColor(dc, p.field);
    brush(p.field)
}

// ---- the window behind the controls ----------------------------------------------------------

/// What the window paints itself: the sidebar, the cards of the shown page and the boxes around
/// text fields. All in pixels.
#[derive(Default)]
pub struct Chrome {
    pub scale: f32,
    pub sidebar: i32,
    pub footer: i32,
    pub page: usize,
    /// (page, rectangle).
    pub cards: Vec<(usize, RECT)>,
    /// Text fields and lists that get a box while they are shown.
    pub boxed: Vec<(HWND, Surface)>,
}

thread_local! {
    pub static CHROME: RefCell<Chrome> = RefCell::new(Chrome::default());
}

pub unsafe fn paint_window(window: HWND, dc: HDC) {
    let p = palette();
    let mut all = RECT::default();
    GetClientRect(window, &mut all);
    CHROME.with(|c| {
        let c = c.borrow();
        let px = |v: i32| (v as f32 * c.scale).round() as i32;
        fill(dc, all, p.window);
        fill(dc, RECT { right: c.sidebar, ..all }, p.sidebar);
        fill(dc, RECT { left: c.sidebar, top: c.footer, right: all.right, bottom: c.footer + 1 }, p.line);
        if plain() {
            fill(dc, RECT { left: c.sidebar, top: 0, right: c.sidebar + 1, bottom: all.bottom }, p.line);
        }
        for (_, r) in c.cards.iter().filter(|(page, _)| *page == c.page) {
            rounded(dc, *r, px(8), 1, p.card, p.line, p.window);
        }
        for &(h, surface) in &c.boxed {
            if IsWindowVisible(h) == 0 {
                continue;
            }
            let mut r = RECT::default();
            GetWindowRect(h, &mut r);
            let mut corners = [POINT { x: r.left, y: r.top }, POINT { x: r.right, y: r.bottom }];
            MapWindowPoints(0, window, corners.as_mut_ptr(), 2);
            let r = RECT { left: corners[0].x - px(8), top: corners[0].y - px(5), right: corners[1].x + px(8), bottom: corners[1].y + px(5) };
            rounded(dc, r, px(5), 1, p.field, p.field_line, surface.color(&p));
        }
    });
}

// ---- the controls ---------------------------------------------------------------------------

pub const DRAW_ITEM: u32 = 0x002b;
pub const MEASURE_ITEM: u32 = 0x002c;
pub const OWNER_DRAW_COMBO: u32 = 0x0210; // CBS_HASSTRINGS | CBS_OWNERDRAWFIXED

unsafe fn combo_text(window: HWND, item: usize) -> String {
    let size = SendMessageW(window, 0x0149, item, 0); // CB_GETLBTEXTLEN
    if size < 0 {
        return String::new();
    }
    let mut buffer = vec![0; size as usize + 1];
    SendMessageW(window, 0x0148, item, buffer.as_mut_ptr() as LPARAM); // CB_GETLBTEXT
    from_wide(&buffer)
}

pub unsafe fn measure_combo(item: &mut MeasureItem, dpi: u32) -> bool {
    if item.kind != 3 {
        return false;
    }
    item.height = (22 * dpi + 48) / 96;
    true
}

/// A row of an open drop-down list.
pub unsafe fn draw_combo(item: &DrawItem) -> bool {
    if item.kind != 3 {
        return false;
    }
    let p = palette();
    let selected = item.state & 1 != 0;
    let (background, foreground) = if plain() {
        (GetSysColor(if selected { COLOR_HIGHLIGHT } else { COLOR_WINDOW }), GetSysColor(if selected { 14 } else { 8 }))
    } else {
        (if selected { p.accent_soft } else { p.field }, if item.state & 4 != 0 { p.dim } else { p.text })
    };
    fill(item.dc, item.rect, background);
    if item.item != u32::MAX {
        let mut rect = item.rect;
        rect.left += 6;
        line(item.dc, &combo_text(item.window, item.item as usize), rect, foreground, false);
    }
    if item.state & 0x10 != 0 && item.state & 0x200 == 0 {
        DrawFocusRect(item.dc, &item.rect);
    }
    true
}

unsafe fn caption(window: HWND) -> String {
    crate::launcher::text(window)
}

/// Whether to show where the keyboard is (Windows hides it until a key is used).
unsafe fn keyboard_focus(window: HWND) -> bool {
    GetFocus() == window && SendMessageW(window, 0x0129, 0, 0) & 0x1 == 0 // WM_QUERYUISTATE, UISF_HIDEFOCUS
}

unsafe fn render(window: HWND, dc: HDC, widget: Widget, surface: Surface) {
    let p = palette();
    let under = surface.color(&p);
    let mut r = RECT::default();
    GetClientRect(window, &mut r);
    let font = SendMessageW(window, WM_GETFONT, 0, 0);
    let old = if font != 0 { SelectObject(dc, font) } else { 0 };
    let dpi = GetDeviceCaps(dc, LOGPIXELSX).max(96);
    // The window's own scale (the screenshot test renders other scalings than the screen's).
    let scale = CHROME.with(|c| c.borrow().scale);
    let scale = if scale > 0.0 { scale } else { dpi as f32 / 96.0 };
    let px = |v: i32| (v as f32 * scale).round() as i32;
    let enabled = IsWindowEnabled(window) != 0;
    let hover = enabled && HOVER.get() == window;
    let state = SendMessageW(window, BM_GETSTATE, 0, 0);
    let pressed = state & 0x4 != 0;
    let focus = keyboard_focus(window);
    let radius = px(6);
    let ring = |rect: RECT, inner: u32, outside: u32| rounded(dc, rect, radius, px(2).max(2), inner, p.text, outside);
    fill(dc, r, under);
    match widget {
        Widget::Button | Widget::Primary | Widget::Segment => {
            let checked = widget == Widget::Segment && SendMessageW(window, BM_GETCHECK, 0, 0) != 0;
            let (inner, border, color) = if widget == Widget::Primary && enabled {
                let c = if pressed { mix(p.accent, under, 0.25) } else if hover { mix(p.accent, p.text, 0.12) } else { p.accent };
                (c, c, p.on_accent)
            } else if checked {
                (p.accent_soft, p.accent, p.text)
            } else if !enabled {
                (under, p.line, mix(p.dim, under, 0.35))
            } else if pressed {
                (p.line, p.field_line, p.text)
            } else if hover {
                (p.hover, p.field_line, p.text)
            } else {
                (p.field, p.field_line, p.text)
            };
            if focus {
                ring(r, inner, under);
            } else {
                rounded(dc, r, radius, 1, inner, border, under);
            }
            line(dc, &caption(window), RECT { left: r.left + px(6), right: r.right - px(6), ..r }, color, true);
        }
        Widget::Nav(symbol) => {
            let checked = SendMessageW(window, BM_GETCHECK, 0, 0) != 0;
            let inner = if checked { p.accent_soft } else if hover { p.hover } else { under };
            if focus {
                ring(r, inner, under);
            } else {
                rounded(dc, r, radius, 0, inner, inner, under);
            }
            if checked {
                let h = r.height() / 2;
                rounded(dc, RECT { left: r.left, top: (r.height() - h) / 2, right: r.left + px(4), bottom: (r.height() + h) / 2 }, px(2), 0, p.accent, p.accent, inner);
            }
            let icon = RECT { left: px(12), right: px(36), ..r };
            if symbol == 0 {
                cat_head(dc, icon, px(18), inner, if checked { p.accent } else { p.text });
            } else {
                glyph(dc, symbol, icon, px(16), if checked { p.accent } else { p.text });
            }
            line(dc, &caption(window), RECT { left: px(46), right: r.right - px(4), ..r }, p.text, false);
        }
        Widget::Toggle => {
            let on = SendMessageW(window, BM_GETCHECK, 0, 0) != 0;
            let (w, h) = (px(38), px(20));
            let color = if enabled { p.text } else { p.dim };
            // The text may take two lines.
            let text = wide(&caption(window));
            let width = (r.width() - w - px(12)).max(1);
            let mut need = RECT { left: 0, top: 0, right: width, bottom: 0 };
            DrawTextW(dc, text.as_ptr(), -1, &mut need, DT_WORDBREAK | DT_CALCRECT | DT_NOPREFIX);
            let top = ((r.height() - need.bottom) / 2).max(0);
            text_out(dc, &text, RECT { left: 0, top, right: width, bottom: r.bottom }, color, DT_WORDBREAK);
            let y = (r.height() - h) / 2;
            let pill = RECT { left: r.right - w - px(1), top: y, right: r.right - px(1), bottom: y + h };
            let (inner, border, knob) = match (on, enabled) {
                (true, true) => (p.accent, p.accent, p.on_accent),
                (false, true) => (if hover { p.hover } else { p.field }, p.dim, p.dim),
                (true, false) => (p.line, p.line, under),
                (false, false) => (under, p.line, p.line),
            };
            if focus {
                rounded(dc, RECT { left: pill.left - px(3), top: pill.top - px(3), right: pill.right + px(1), bottom: pill.bottom + px(3) }, h, px(2).max(2), under, p.text, under);
            }
            rounded(dc, pill, h / 2, px(1).max(1), inner, border, under);
            let d = h - px(8);
            let x = if on { pill.right - d - px(4) } else { pill.left + px(4) };
            rounded(dc, RECT { left: x, top: y + (h - d) / 2, right: x + d, bottom: y + (h - d) / 2 + d }, d / 2, 0, knob, knob, inner);
        }
        Widget::Combo => {
            let open = SendMessageW(window, 0x0157, 0, 0) != 0; // CB_GETDROPPEDSTATE
            let inner = if hover && !open { p.hover } else { p.field };
            if focus {
                ring(r, inner, under);
            } else {
                rounded(dc, r, radius, 1, inner, if open { p.accent } else { p.field_line }, under);
            }
            glyph(dc, 0xE70D, RECT { left: r.right - px(28), right: r.right - px(6), ..r }, px(10), p.dim);
            let index = SendMessageW(window, CB_GETCURSEL, 0, 0);
            if index >= 0 {
                line(dc, &combo_text(window, index as usize), RECT { left: px(10), right: r.right - px(28), ..r }, if enabled { p.text } else { p.dim }, false);
            }
        }
        Widget::Portrait => {
            PORTRAIT.with(|portrait| {
                let portrait = portrait.borrow();
                let Some((w, h, pixels)) = portrait.as_ref() else { return };
                let zoom = (r.width() as usize / w).min(r.height() as usize / h).max(1);
                let (zw, zh) = (w * zoom, h * zoom);
                // Premultiplied BGRA over the card, enlarged without smoothing.
                let out: Vec<u32> = (0..zw * zh)
                    .map(|i| {
                        let s = &pixels[(i / zw / zoom * w + i % zw / zoom) * 4..][..4];
                        let over = |c: u8, shift: u32| (c as u32 + ((under >> shift) & 0xFF) * (255 - s[3] as u32) / 255).min(255) << shift;
                        over(s[2], 0) | over(s[1], 8) | over(s[0], 16)
                    })
                    .collect();
                blit(dc, (r.width() - zw as i32) / 2, r.height() - zh as i32, zw as i32, zh as i32, &out);
            });
        }
    }
    if old != 0 {
        SelectObject(dc, old);
    }
}

/// The cat's head of her tray icon, in one colour.
unsafe fn cat_head(dc: HDC, rect: RECT, size: i32, under: u32, color: u32) {
    let size = size.max(16);
    let channel = |shift: u32| ((color >> shift) & 0xFF) as u8;
    let bgra = crate::katze::icon_bgra(size as usize, [channel(0), channel(8), channel(16)]);
    let pixels: Vec<u32> = bgra.chunks_exact(4).map(|s| mix(under, rgb(s[2], s[1], s[0]), s[3] as f32 / 255.0)).collect();
    blit(dc, rect.left + (rect.width() - size) / 2, rect.top + (rect.height() - size) / 2, size, size, &pixels);
}

/// Show the cat of this coat in the portrait (a sitting pixel cat).
pub fn set_portrait(coat: usize) {
    use windmill_cat::sprites::{compose, Clip, Sprites};
    let picture = Sprites::for_coat(coat).ok().map(|s| {
        let mut out = Vec::new();
        let (w, h, _) = compose(s.frame(Clip::Sitting, 0), 1, false, 0, &mut out);
        (w, h, out)
    });
    PORTRAIT.with(|p| *p.borrow_mut() = picture);
}

unsafe extern "system" fn paint_widget(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM, id: usize, data: usize) -> LRESULT {
    if msg == 0x0082 {
        // WM_NCDESTROY
        RemoveWindowSubclass(window, Some(paint_widget), id);
        return DefSubclassProc(window, msg, wp, lp);
    }
    let (widget, surface) = Widget::unpack(data);
    match msg {
        // On a scrolling page the control that got the keyboard is brought into view.
        0x0007 => {
            PostMessageW(GetParent(window), crate::launcher_scroll::WM_REVEAL, window as usize, 0);
        }
        // The wheel scrolls the page, it does not turn a drop-down list that happens to be below it.
        0x020A if widget == Widget::Combo && SendMessageW(window, 0x0157, 0, 0) == 0 => {
            return SendMessageW(GetParent(window), msg, wp, lp);
        }
        _ => {}
    }
    // The portrait is not a control of Windows': it is painted in high contrast too.
    if plain() && widget != Widget::Portrait {
        return DefSubclassProc(window, msg, wp, lp);
    }
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut paint: Paint = std::mem::zeroed();
            let dc = BeginPaint(window, &mut paint);
            if dc != 0 {
                let mut r = RECT::default();
                GetClientRect(window, &mut r);
                let buffer = CreateCompatibleDC(dc);
                let bitmap = CreateCompatibleBitmap(dc, r.width().max(1), r.height().max(1));
                let old = SelectObject(buffer, bitmap);
                render(window, buffer, widget, surface);
                BitBlt(dc, 0, 0, r.width(), r.height(), buffer, 0, 0, SRCCOPY);
                SelectObject(buffer, old);
                DeleteObject(bitmap);
                DeleteDC(buffer);
            }
            EndPaint(window, &paint);
            0
        }
        WM_PRINTCLIENT => {
            render(window, wp as HDC, widget, surface);
            0
        }
        _ => {
            if msg == WM_MOUSEMOVE && HOVER.get() != window {
                let before = HOVER.replace(window);
                if before != 0 {
                    InvalidateRect(before, std::ptr::null(), 0);
                }
                let mut leave = TrackMouse { size: std::mem::size_of::<TrackMouse>() as u32, flags: 0x2, window, time: 0 };
                TrackMouseEvent(&mut leave);
                InvalidateRect(window, std::ptr::null(), 0);
            } else if msg == WM_MOUSELEAVE && HOVER.get() == window {
                HOVER.set(0);
                InvalidateRect(window, std::ptr::null(), 0);
            }
            let result = DefSubclassProc(window, msg, wp, lp);
            // The control keeps its behaviour; whatever may change its looks repaints it (Windows
            // draws buttons at once on some of these, without WM_PAINT): focus, enable, text, keys,
            // keyboard cues, mouse buttons, combo selection and list, button state and style.
            if matches!(msg, 0x0007 | 0x0008 | 0x000a | 0x000c | 0x0100 | 0x0101 | 0x0128 | 0x0201 | 0x0202 | 0x0203 | 0x0215 | 0x014b | 0x014e | 0x014f | 0x00f1 | 0x00f3 | 0x00f4) {
                InvalidateRect(window, std::ptr::null(), 0);
            }
            result
        }
    }
}

// ---- the gallery ----------------------------------------------------------------------------

thread_local! {
    /// Name and subtitle of the gallery's groups, by group id.
    pub static GROUPS: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
    /// Size of a picture in the gallery, in pixels.
    pub static PICTURE: Cell<(i32, i32)> = const { Cell::new((0, 0)) };
    /// The item under the mouse.
    static HOT: Cell<i32> = const { Cell::new(-1) };
}

const LVM_GETITEMRECT: u32 = 0x100E;
const LVM_GETIMAGELIST: u32 = 0x1002;
const LVM_GETITEMTEXTW: u32 = 0x1073;
const LVM_GETITEMW: u32 = 0x104B;

/// Follow the mouse over the gallery, to light up the picture under it.
pub unsafe fn track_gallery(list: HWND) {
    SetWindowSubclass(list, Some(gallery_proc), 2, 0);
}

unsafe extern "system" fn gallery_proc(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM, id: usize, _: usize) -> LRESULT {
    match msg {
        0x0082 => {
            RemoveWindowSubclass(window, Some(gallery_proc), id);
        }
        WM_MOUSEMOVE => {
            let mut hit: LVHITTESTINFO = std::mem::zeroed();
            hit.pt = POINT { x: (lp & 0xFFFF) as u16 as i16 as i32, y: ((lp >> 16) & 0xFFFF) as u16 as i16 as i32 };
            SendMessageW(window, LVM_HITTEST, 0, &mut hit as *mut LVHITTESTINFO as LPARAM);
            if HOT.replace(hit.iItem) != hit.iItem {
                let mut leave = TrackMouse { size: std::mem::size_of::<TrackMouse>() as u32, flags: 0x2, window, time: 0 };
                TrackMouseEvent(&mut leave);
                InvalidateRect(window, std::ptr::null(), 0);
            }
        }
        WM_MOUSELEAVE => {
            if HOT.replace(-1) != -1 {
                InvalidateRect(window, std::ptr::null(), 0);
            }
        }
        _ => {}
    }
    DefSubclassProc(window, msg, wp, lp)
}

/// One picture of the gallery with its name: a card that lights up under the mouse and gets a
/// frame when chosen; in a playlist with a tick in its corner.
pub unsafe fn draw_picture(list: HWND, dc: HDC, item: usize, playlist: bool) {
    let p = palette();
    let scale = CHROME.with(|c| c.borrow().scale);
    let px = |v: i32| (v as f32 * scale).round() as i32;
    let (w, h) = PICTURE.get();
    let state = SendMessageW(list, LVM_GETITEMSTATE, item, (LVIS_SELECTED | LVIS_FOCUSED | LVIS_STATEIMAGEMASK) as LPARAM) as u32;
    let ticked = (state & LVIS_STATEIMAGEMASK) >> 12 == 2;
    let marked = if playlist { ticked } else { state & LVIS_SELECTED != 0 };
    let mut icon = RECT { left: 1, top: 0, right: 0, bottom: 0 }; // LVIR_ICON
    SendMessageW(list, LVM_GETITEMRECT, item, &mut icon as *mut RECT as LPARAM);
    let center = (icon.left + icon.right) / 2;
    let card = RECT { left: center - w / 2 - px(7), top: icon.top - px(3), right: center + w / 2 + px(7), bottom: icon.top + h + px(35) };
    let hot = HOT.get() == item as i32;
    let inner = if marked { p.accent_soft } else if hot { p.hover } else { p.card };
    if marked {
        rounded(dc, card, px(8), px(3).max(2), inner, p.accent, p.card);
    } else {
        rounded(dc, card, px(8), if hot { 1 } else { 0 }, inner, p.field_line, p.card);
    }
    let mut it: LVITEMW = std::mem::zeroed();
    it.mask = LVIF_IMAGE;
    it.iItem = item as i32;
    SendMessageW(list, LVM_GETITEMW, 0, &mut it as *mut LVITEMW as LPARAM);
    let images = SendMessageW(list, LVM_GETIMAGELIST, 0, 0);
    let (x, y) = (center - w / 2, icon.top + px(4));
    ImageList_Draw(images, it.iImage, dc, x, y, 0);
    let mut name = vec![0u16; 260];
    let mut it: LVITEMW = std::mem::zeroed();
    it.pszText = name.as_mut_ptr();
    it.cchTextMax = name.len() as i32;
    SendMessageW(list, LVM_GETITEMTEXTW, item, &mut it as *mut LVITEMW as LPARAM);
    line(dc, &from_wide(&name), RECT { left: card.left + px(6), top: y + h + px(4), right: card.right - px(6), bottom: card.bottom - px(3) }, p.text, true);
    if playlist {
        let d = px(22);
        let badge = RECT { left: x + w - d - px(6), top: y + px(6), right: x + w - px(6), bottom: y + px(6) + d };
        // The pictures are dark or light: a ring in white and black is seen on both.
        let (inner, ring) = if ticked { (p.accent, rgb(255, 255, 255)) } else { (rgb(30, 30, 30), rgb(235, 235, 235)) };
        rounded(dc, badge, d / 2, px(2).max(2), inner, ring, inner);
        if ticked {
            glyph(dc, 0xE73E, badge, px(13), p.on_accent);
        }
    }
    if state & LVIS_FOCUSED != 0 && keyboard_focus(list) {
        SetTextColor(dc, p.text);
        SetBkColor(dc, inner);
        DrawFocusRect(dc, &RECT { left: card.left + px(4), top: card.top + px(4), right: card.right - px(4), bottom: card.bottom - px(4) });
    }
}

/// The header of a group of the gallery: its name, the folder's path, and the fold arrow.
pub unsafe fn draw_group(list: HWND, dc: HDC, id: usize, folded: bool, rect: RECT) {
    let p = palette();
    let scale = CHROME.with(|c| c.borrow().scale);
    let px = |v: i32| (v as f32 * scale).round() as i32;
    let Some((name, subtitle)) = GROUPS.with(|g| g.borrow().get(id).cloned()) else { return };
    fill(dc, rect, p.card);
    // The control sizes the header itself; the text must fit whatever it gave (a font that is
    // too tall is replaced by one that fits, so nothing is cut off).
    thread_local! {
        static FITTING: RefCell<HashMap<i32, isize>> = RefCell::new(HashMap::new());
    }
    let mut font = SendMessageW(list, WM_GETFONT, 0, 0);
    let fit = rect.height() - 6;
    if font != 0 {
        let old = SelectObject(dc, font);
        let mut probe = RECT::default();
        DrawTextW(dc, wide("Ag").as_ptr(), -1, &mut probe, DT_SINGLELINE | DT_CALCRECT | DT_NOPREFIX);
        SelectObject(dc, old);
        if probe.bottom - probe.top > fit && fit > 6 {
            font = FITTING.with(|f| *f.borrow_mut().entry(fit).or_insert_with(|| unsafe { CreateFontW(-fit, 0, 0, 0, FW_NORMAL, 0, 0, 0, 1, 0, 0, 5, 0, wide("Segoe UI").as_ptr()) }));
        }
    }
    let old = if font != 0 { SelectObject(dc, font) } else { 0 };
    let first = RECT { left: rect.left + px(10), top: rect.top, right: rect.right - px(34), bottom: rect.top + rect.height().min(px(28)) };
    let mut need = RECT { left: 0, top: 0, right: first.right - first.left, bottom: 0 };
    let wname = wide(&name);
    DrawTextW(dc, wname.as_ptr(), -1, &mut need, DT_SINGLELINE | DT_CALCRECT | DT_NOPREFIX);
    line(dc, &name, first, p.text, false);
    let end = (first.left + need.right + px(12)).min(first.right);
    if subtitle.is_empty() {
        let mid = (first.top + first.bottom) / 2;
        fill(dc, RECT { left: end, top: mid, right: first.right, bottom: mid + 1 }, p.line);
    } else {
        line(dc, &subtitle, RECT { left: end, ..first }, p.dim, false);
    }
    glyph(dc, if folded { 0xE70D } else { 0xE70E }, RECT { left: rect.right - px(30), right: rect.right - px(6), ..first }, px(10), p.dim);
    if old != 0 {
        SelectObject(dc, old);
    }
}

// ---- pictures -------------------------------------------------------------------------------

/// `src` (BGRA, `sw`×`sh`) scaled to `dw`×`dh` with a box filter (smooth down, plain up).
pub fn resize_bgra(src: &[u8], sw: usize, sh: usize, dw: usize, dh: usize) -> Vec<u8> {
    let mut out = vec![255u8; dw * dh * 4];
    if sw == 0 || sh == 0 || dw == 0 || dh == 0 || src.len() < sw * sh * 4 {
        return out;
    }
    for y in 0..dh {
        let (y0, y1) = (y * sh / dh, ((y + 1) * sh).div_ceil(dh).clamp(y * sh / dh + 1, sh));
        for x in 0..dw {
            let (x0, x1) = (x * sw / dw, ((x + 1) * sw).div_ceil(dw).clamp(x * sw / dw + 1, sw));
            let mut sum = [0u32; 3];
            for sy in y0..y1 {
                for sx in x0..x1 {
                    for (c, s) in sum.iter_mut().enumerate() {
                        *s += src[(sy * sw + sx) * 4 + c] as u32;
                    }
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u32;
            for (c, s) in sum.iter().enumerate() {
                out[(y * dw + x) * 4 + c] = (s / n) as u8;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_go_from_outside_over_the_border_to_the_inside() {
        let (inner, border, outside) = (rgb(10, 200, 30), rgb(200, 10, 30), rgb(0, 0, 0));
        let r = 12;
        let c = corner(r, 2, inner, border, outside);
        let at = |x: i32, y: i32| c[(y * r + x) as usize];
        assert_eq!(at(0, 0), outside, "the very corner is cut away");
        assert_eq!(at(r - 1, r - 1), inner);
        // The edge pixels are anti-aliased: the border colour, give or take a rounding step.
        let near = |a: u32, b: u32| (0..3).all(|k| ((a >> (8 * k)) & 255).abs_diff((b >> (8 * k)) & 255) <= 4);
        assert!(near(at(0, r - 1), border), "left edge");
        assert!(near(at(r - 1, 0), border), "top edge");
    }

    #[test]
    fn mixing_colours_keeps_the_ends() {
        let (a, b) = (rgb(0, 100, 255), rgb(255, 0, 100));
        assert_eq!(mix(a, b, 0.0), a);
        assert_eq!(mix(a, b, 1.0), b);
    }

    #[test]
    fn a_widget_survives_packing() {
        for w in [Widget::Toggle, Widget::Button, Widget::Primary, Widget::Segment, Widget::Nav(0xE767), Widget::Combo, Widget::Portrait] {
            for s in [Surface::Window, Surface::Sidebar, Surface::Card] {
                assert_eq!(Widget::unpack(w.pack(s)), (w, s));
            }
        }
    }

    #[test]
    fn resizing_keeps_colours_and_size() {
        // Left half blue, right half red (BGRA).
        let (w, h) = (8, 4);
        let src: Vec<u8> = (0..w * h).flat_map(|i| if i % w < w / 2 { [200, 0, 0, 255] } else { [0, 0, 200, 255] }).collect();
        let down = resize_bgra(&src, w, h, 4, 2);
        assert_eq!(down.len(), 4 * 2 * 4);
        assert_eq!(&down[0..4], &[200, 0, 0, 255]);
        assert_eq!(&down[12..16], &[0, 0, 200, 255]);
        let up = resize_bgra(&src, w, h, 16, 8);
        assert_eq!(up.len(), 16 * 8 * 4);
        assert_eq!(&up[0..4], &[200, 0, 0, 255]);
        assert!(resize_bgra(&[], 0, 0, 4, 4).iter().all(|&b| b == 255));
    }
}
