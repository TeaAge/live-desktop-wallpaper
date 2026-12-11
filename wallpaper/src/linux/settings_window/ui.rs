//! The controls of the window: what the Windows launcher gets from user32 and comctl32, drawn
//! here. Everything is in logical (96 dpi) pixels; the [`Painter`] scales. No X11 in here.

use super::canvas::{Canvas, Rect};
use super::grid::{Grid, Hit};
use super::text::{Font, Text};
use super::theme::Palette;

/// Drawing in logical pixels.
pub struct Painter<'a> {
    pub canvas: &'a mut Canvas,
    pub text: &'a mut Text,
    pub scale: f32,
    pub pal: &'static Palette,
}

impl Painter<'_> {
    pub fn px(&self, v: i32) -> i32 {
        (v as f32 * self.scale).round() as i32
    }

    pub fn dev(&self, r: Rect) -> Rect {
        let (x, y) = (self.px(r.x), self.px(r.y));
        Rect::new(x, y, self.px(r.right()) - x, self.px(r.bottom()) - y)
    }

    pub fn fill(&mut self, r: Rect, color: u32) {
        let r = self.dev(r);
        self.canvas.fill(r, color);
    }

    pub fn frame(&mut self, r: Rect, color: u32, t: i32) {
        let (r, t) = (self.dev(r), self.px(t).max(1));
        self.canvas.frame(r, color, t);
    }

    pub fn boxed(&mut self, r: Rect, fill: u32, border: u32) {
        self.fill(r, fill);
        self.frame(r, border, 1);
    }

    pub fn line(&mut self, a: (f32, f32), b: (f32, f32), width: f32, color: u32) {
        let s = self.scale;
        self.canvas.line((a.0 * s, a.1 * s), (b.0 * s, b.1 * s), width * s, color);
    }

    /// Draw only inside `r`.
    pub fn clipped(&mut self, r: Rect, f: impl FnOnce(&mut Painter)) {
        let d = self.dev(r);
        let Painter { canvas, text, scale, pal } = self;
        canvas.clipped(d, |c| f(&mut Painter { canvas: c, text, scale: *scale, pal }));
    }

    pub fn width(&self, text: &str, font: Font) -> i32 {
        (self.text.width(text, font) / self.scale).ceil() as i32
    }

    pub fn wrap(&self, text: &str, max: i32, font: Font) -> Vec<String> {
        self.text.wrap(text, self.px(max), font)
    }

    pub fn ellipsis(&self, text: &str, max: i32, font: Font) -> String {
        self.text.ellipsis(text, self.px(max), font)
    }

    /// One line with the top of the line at `y`.
    pub fn string(&mut self, x: i32, y: i32, text: &str, color: u32, font: Font) {
        let (x, y) = (self.px(x), self.px(y) + self.text.ascent(font));
        self.text.draw(self.canvas, x, y, text, color, font);
    }

    /// One line, vertically centred in `r`, cut with "…" if too long.
    pub fn label(&mut self, r: Rect, text: &str, color: u32, centered: bool) {
        let d = self.dev(r);
        let shown = self.text.ellipsis(text, d.w, Font::Normal);
        let w = self.text.width(&shown, Font::Normal).ceil() as i32;
        let x = d.x + if centered { (d.w - w).max(0) / 2 } else { 0 };
        let y = d.y + (d.h - self.text.line_height(Font::Normal)) / 2 + self.text.ascent(Font::Normal);
        self.text.draw(self.canvas, x, y, &shown, color, Font::Normal);
    }

    /// A small "v" (combo boxes, group headers), pointing down or right.
    pub fn chevron(&mut self, cx: i32, cy: i32, down: bool, color: u32) {
        let (x, y) = (cx as f32, cy as f32);
        let points = if down { [(x - 4.0, y - 2.0), (x, y + 2.0), (x + 4.0, y - 2.0)] } else { [(x - 2.0, y - 4.0), (x + 2.0, y), (x - 2.0, y + 4.0)] };
        self.line(points[0], points[1], 1.2, color);
        self.line(points[1], points[2], 1.2, color);
    }

    /// A vertical scroll bar of `total` units of which `page` are shown from `at`.
    pub fn scrollbar(&mut self, r: Rect, at: i32, page: i32, total: i32) {
        let pal = self.pal;
        self.fill(r, pal.scroll_track);
        if total <= page {
            return;
        }
        let thumb = thumb_rect(r, at, page, total);
        self.fill(Rect::new(thumb.x + 4, thumb.y, thumb.w - 8, thumb.h), pal.scroll_thumb);
    }
}

pub const SCROLL_W: i32 = 15;

pub fn thumb_rect(r: Rect, at: i32, page: i32, total: i32) -> Rect {
    let h = (r.h * page / total.max(1)).clamp(24.min(r.h), r.h);
    let y = r.y + (r.h - h) * at.clamp(0, total - page) / (total - page).max(1);
    Rect::new(r.x, y, r.w, h)
}

pub enum Kind {
    Label { gray: bool, right: bool, title: bool },
    /// The status line: green while the wallpaper runs.
    Status { running: bool },
    Button { default: bool },
    /// A push-like radio button.
    Toggle { on: bool },
    Check { on: bool },
    Combo { items: Vec<String>, sel: usize },
    Edit { caret: usize },
    List { items: Vec<String>, sel: Option<usize>, top: usize },
    Tabs { labels: Vec<String>, sel: usize },
    Grid,
}

pub struct Widget {
    pub id: u32,
    pub rect: Rect,
    pub kind: Kind,
    pub text: String,
    pub visible: bool,
    pub enabled: bool,
}

/// A box over the window which takes all input: questions, notes, the monitor layout, the
/// preview.
pub struct Modal {
    pub rect: Rect,
    pub title: String,
    pub text: String,
    pub buttons: Vec<(Rect, String)>,
    /// Premultiplied BGRA, its size and where it goes.
    pub picture: Option<(Vec<u8>, i32, i32, Rect)>,
    pub focus: usize,
    /// The button Escape stands for.
    pub cancel: usize,
    pub tag: u32,
    /// A line to type; Enter is then the focused button (at first "OK").
    pub input: Option<Input>,
}

pub struct Input {
    pub rect: Rect,
    pub text: String,
    pub caret: usize,
    /// Longest text, in characters.
    pub max: usize,
}

/// A line of a context menu; an empty text is a separator.
pub struct MenuItem {
    pub id: u32,
    pub text: String,
    pub enabled: bool,
    pub checked: bool,
}

struct Menu {
    rect: Rect,
    items: Vec<MenuItem>,
    top: usize,
    hover: Option<usize>,
}

const MENU_W: i32 = 290;
const MENU_ROWS: usize = 14;

impl Menu {
    fn rows(&self) -> usize {
        self.items.len().min(MENU_ROWS)
    }

    fn row_at(&self, x: i32, y: i32) -> Option<usize> {
        let n = self.top + ((y - self.rect.y - 1) / ROW).max(0) as usize;
        (self.rect.contains(x, y) && n < self.items.len()).then_some(n)
    }

    fn usable(&self, n: usize) -> bool {
        self.items.get(n).is_some_and(|i| i.enabled && !i.text.is_empty())
    }
}

/// The button is down on a picture: a click, or a drag once the pointer has moved away.
struct Drag {
    item: usize,
    from: (i32, i32),
    moved: bool,
}

/// How far the pointer moves before a click becomes a drag.
const DRAG_START: i32 = 4;

/// The open list of a combo box.
struct Popup {
    owner: usize,
    top: usize,
    hover: usize,
}

const ROW: i32 = 20;
const POPUP_ROWS: usize = 12;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key {
    Char(char),
    Tab { back: bool },
    Enter,
    Escape,
    Backspace,
    Delete,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    /// The menu key, or Shift+F10.
    Menu,
    /// Ctrl+V or Shift+Insert; the window fetches the clipboard.
    Paste,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// A button or check box.
    Command(u32),
    /// A combo box or list box got another choice.
    Choice(u32),
    Edited(u32),
    Tab,
    /// A picture of the grid was clicked or chosen with the keys (item number).
    Picture(usize),
    /// A button of the modal box: its tag and the button's number.
    Modal(u32, usize),
    /// Enter or Escape outside of any box.
    Default,
    Close,
    /// A context menu is wanted for the list: what it is about and where.
    Context(Hit, i32, i32),
    /// A line of the context menu was chosen.
    Menu(u32),
    /// The Delete key on a picture of the grid (item number): take it off the list, if it may be.
    Remove(usize),
    /// A picture of the grid was dragged and let go over this (None: outside the list).
    Drop(usize, Option<Hit>),
}

#[derive(Default)]
pub struct Ui {
    pub widgets: Vec<Widget>,
    pub grid: Grid,
    pub focus: Option<usize>,
    /// Focus rectangles are only shown after the keyboard was used.
    pub keyboard: bool,
    hover: Option<usize>,
    pressed: Option<usize>,
    popup: Option<Popup>,
    pub modal: Option<Modal>,
    menu: Option<Menu>,
    drag: Option<Drag>,
    pointer: (i32, i32),
}

impl Ui {
    pub fn add(&mut self, id: u32, rect: Rect, kind: Kind, text: &str) -> usize {
        self.widgets.push(Widget { id, rect, kind, text: text.to_string(), visible: true, enabled: true });
        self.widgets.len() - 1
    }

    pub fn set_text(&mut self, i: usize, text: &str) {
        let w = &mut self.widgets[i];
        w.text = text.to_string();
        if let Kind::Edit { caret } = &mut w.kind {
            *caret = text.chars().count();
        }
    }

    pub fn text(&self, i: usize) -> &str {
        &self.widgets[i].text
    }

    pub fn show(&mut self, i: usize, on: bool) {
        self.widgets[i].visible = on;
    }

    pub fn enable(&mut self, i: usize, on: bool) {
        self.widgets[i].enabled = on;
    }

    pub fn checked(&self, i: usize) -> bool {
        matches!(self.widgets[i].kind, Kind::Check { on: true } | Kind::Toggle { on: true })
    }

    pub fn check(&mut self, i: usize, value: bool) {
        if let Kind::Check { on } | Kind::Toggle { on } = &mut self.widgets[i].kind {
            *on = value;
        }
    }

    pub fn sel(&self, i: usize) -> usize {
        match &self.widgets[i].kind {
            Kind::Combo { sel, .. } | Kind::Tabs { sel, .. } => *sel,
            Kind::List { sel, .. } => sel.unwrap_or(0),
            _ => 0,
        }
    }

    pub fn select(&mut self, i: usize, value: usize) {
        let height = self.widgets[i].rect.h;
        match &mut self.widgets[i].kind {
            Kind::Combo { items, sel } => *sel = value.min(items.len().saturating_sub(1)),
            Kind::Tabs { labels, sel } => *sel = value.min(labels.len() - 1),
            Kind::List { items, sel, top } => {
                *sel = (value < items.len()).then_some(value);
                let rows = ((height - 2) / ROW) as usize;
                if value < *top || value >= *top + rows {
                    *top = value.saturating_sub(rows - 1);
                }
            }
            _ => {}
        }
    }

    pub fn set_items(&mut self, i: usize, new: Vec<String>) {
        match &mut self.widgets[i].kind {
            Kind::Combo { items, sel } => {
                *sel = (*sel).min(new.len().saturating_sub(1));
                *items = new;
            }
            Kind::List { items, sel, top } => {
                (*items, *sel, *top) = (new, None, 0);
            }
            _ => {}
        }
    }

    pub fn items(&self, i: usize) -> &[String] {
        match &self.widgets[i].kind {
            Kind::Combo { items, .. } | Kind::List { items, .. } => items,
            _ => &[],
        }
    }

    /// A context menu with its corner at `x`, `y`, kept inside the window.
    pub fn open_menu(&mut self, x: i32, y: i32, items: Vec<MenuItem>) {
        self.popup = None;
        self.pressed = None;
        let h = items.len().min(MENU_ROWS) as i32 * ROW + 2;
        let rect = Rect::new(x.clamp(0, 920 - MENU_W), y.clamp(0, 640 - h), MENU_W, h);
        self.menu = Some(Menu { rect, items, top: 0, hover: None });
    }

    /// The right button went down.
    pub fn context(&mut self, x: i32, y: i32) -> Vec<Event> {
        if self.cancel_drag() {
            return Vec::new();
        }
        let had = self.menu.take().is_some() | self.popup.take().is_some();
        if had || self.modal.is_some() {
            return Vec::new();
        }
        match self.at(x, y) {
            Some(i) if matches!(self.widgets[i].kind, Kind::Grid) => {
                self.focus = Some(i);
                vec![Event::Context(self.grid.hit(self.widgets[i].rect, x, y), x, y)]
            }
            _ => Vec::new(),
        }
    }

    /// The picture being dragged and what is under the pointer.
    pub fn dragging(&self) -> Option<(usize, Option<Hit>)> {
        self.drag.as_ref().filter(|d| d.moved).map(|d| (d.item, self.grid_hit(self.pointer.0, self.pointer.1)))
    }

    fn grid_hit(&self, x: i32, y: i32) -> Option<Hit> {
        let w = self.widgets.iter().find(|w| matches!(w.kind, Kind::Grid))?;
        w.rect.contains(x, y).then(|| self.grid.hit(w.rect, x, y))
    }

    fn cancel_drag(&mut self) -> bool {
        self.grid.lit = None;
        self.drag.take().is_some_and(|d| d.moved)
    }

    pub fn open_modal(&mut self, modal: Modal) {
        self.cancel_drag();
        self.menu = None;
        self.popup = None;
        self.pressed = None;
        self.modal = Some(modal);
    }

    fn focusable(&self, i: usize) -> bool {
        let w = &self.widgets[i];
        w.visible && w.enabled && !matches!(w.kind, Kind::Label { .. } | Kind::Status { .. })
    }

    fn at(&self, x: i32, y: i32) -> Option<usize> {
        // The tab control lies below its pages: it is looked at last.
        let hit = |w: &Widget| w.visible && w.enabled && w.rect.contains(x, y);
        (0..self.widgets.len())
            .find(|&i| hit(&self.widgets[i]) && !matches!(self.widgets[i].kind, Kind::Tabs { .. } | Kind::Label { .. } | Kind::Status { .. }))
            .or_else(|| (0..self.widgets.len()).find(|&i| hit(&self.widgets[i]) && matches!(self.widgets[i].kind, Kind::Tabs { .. })))
    }

    fn popup_rect(&self, owner: usize) -> (Rect, usize) {
        let w = &self.widgets[owner];
        let count = self.items(owner).len();
        let below = ((640 - w.rect.bottom() - 4) / ROW).max(0) as usize;
        let above = ((w.rect.y - 4) / ROW).max(0) as usize;
        let want = count.clamp(1, POPUP_ROWS);
        let (rows, up) = if below >= want || below >= above { (want.min(below), false) } else { (want.min(above), true) };
        let h = rows as i32 * ROW + 2;
        let y = if up { w.rect.y - h } else { w.rect.y + COMBO_H };
        (Rect::new(w.rect.x, y, w.rect.w, h), rows)
    }

    fn open_popup(&mut self, owner: usize) {
        let sel = self.sel(owner);
        let (_, rows) = self.popup_rect(owner);
        let max = self.items(owner).len().saturating_sub(rows);
        self.popup = Some(Popup { owner, top: sel.saturating_sub(rows / 2).min(max), hover: sel });
    }

    fn choose(&mut self, owner: usize, n: usize) -> Option<Event> {
        if n >= self.items(owner).len() || n == self.sel(owner) {
            return None;
        }
        self.select(owner, n);
        Some(Event::Choice(self.widgets[owner].id))
    }

    fn tab_rects(&self, i: usize, text: &Text, scale: f32) -> Vec<Rect> {
        let w = &self.widgets[i];
        let Kind::Tabs { labels, .. } = &w.kind else { return Vec::new() };
        let mut x = w.rect.x + 2;
        labels
            .iter()
            .map(|l| {
                let width = ((text.width(l, Font::Normal) / scale).ceil() as i32 + 18).max(44);
                let r = Rect::new(x, w.rect.y + 2, width, TAB_HEAD);
                x += width;
                r
            })
            .collect()
    }

    // ---- input ----------------------------------------------------------------------------------

    pub fn motion(&mut self, x: i32, y: i32) -> bool {
        self.pointer = (x, y);
        if let Some(d) = &mut self.drag {
            d.moved |= (x - d.from.0).abs() > DRAG_START || (y - d.from.1).abs() > DRAG_START;
            return d.moved;
        }
        if let Some(m) = &mut self.menu {
            let now = m.row_at(x, y).filter(|&n| m.usable(n));
            return std::mem::replace(&mut m.hover, now) != now;
        }
        if let Some(p) = &self.popup {
            let (owner, top) = (p.owner, p.top);
            let (r, _) = self.popup_rect(owner);
            if r.contains(x, y) {
                let n = top + ((y - r.y - 1) / ROW).max(0) as usize;
                if let Some(p) = &mut self.popup {
                    let changed = p.hover != n;
                    p.hover = n;
                    return changed;
                }
            }
            return false;
        }
        if self.modal.is_some() {
            return true;
        }
        let now = self.at(x, y);
        let changed = now != self.hover;
        self.hover = now;
        changed
    }

    /// Text from the clipboard, typed into the line in use. As a Windows edit control, a
    /// single line takes only up to the first line break.
    pub fn paste(&mut self, text: &str) -> Vec<Event> {
        let line = text.split(['\r', '\n']).next().unwrap_or("");
        let insert = |into: &mut String, caret: &mut usize, max: usize| {
            let mut changed = false;
            for c in line.chars().map(|c| if c == '\t' { ' ' } else { c }).filter(|c| !c.is_control()) {
                changed |= edit_key(into, caret, Key::Char(c), max) == Some(true);
            }
            changed
        };
        if let Some(m) = &mut self.modal {
            if let Some(input) = &mut m.input {
                insert(&mut input.text, &mut input.caret, input.max);
            }
            return Vec::new();
        }
        let Some(i) = self.focus.filter(|&i| self.focusable(i) && self.menu.is_none() && self.popup.is_none()) else { return Vec::new() };
        let w = &mut self.widgets[i];
        let Kind::Edit { caret } = &mut w.kind else { return Vec::new() };
        if insert(&mut w.text, caret, 4096) {
            vec![Event::Edited(w.id)]
        } else {
            Vec::new()
        }
    }

    /// The left button went down.
    pub fn press(&mut self, x: i32, y: i32, text: &Text, scale: f32) -> Vec<Event> {
        self.keyboard = false;
        self.pointer = (x, y);
        if let Some(m) = &mut self.modal {
            if let Some(n) = m.buttons.iter().position(|(r, _)| r.contains(x, y)) {
                m.focus = n;
                self.pressed = Some(n);
            }
            if let Some(input) = m.input.as_mut().filter(|i| i.rect.contains(x, y)) {
                input.caret = caret_at(&input.text, x - input.rect.x - 5, text, scale);
            }
            return Vec::new();
        }
        if let Some(m) = self.menu.take() {
            return match m.row_at(x, y) {
                Some(n) if m.usable(n) => vec![Event::Menu(m.items[n].id)],
                // A click on a separator or grayed line leaves the menu open.
                Some(_) => {
                    self.menu = Some(m);
                    Vec::new()
                }
                None => Vec::new(),
            };
        }
        if let Some(p) = self.popup.take() {
            let (r, _) = self.popup_rect(p.owner);
            if r.contains(x, y) {
                let n = p.top + ((y - r.y - 1) / ROW).max(0) as usize;
                return self.choose(p.owner, n).into_iter().collect();
            }
            return Vec::new();
        }
        let Some(i) = self.at(x, y) else { return Vec::new() };
        self.focus = Some(i);
        let r = self.widgets[i].rect;
        match &self.widgets[i].kind {
            Kind::Button { .. } | Kind::Toggle { .. } | Kind::Check { .. } => self.pressed = Some(i),
            Kind::Combo { .. } => self.open_popup(i),
            Kind::Edit { .. } => {
                let n = caret_at(&self.widgets[i].text, x - r.x - 5, text, scale);
                if let Kind::Edit { caret } = &mut self.widgets[i].kind {
                    *caret = n;
                }
            }
            Kind::List { items, top, .. } => {
                let n = *top + ((y - r.y - 1) / ROW).max(0) as usize;
                if n < items.len() {
                    self.select(i, n);
                    return vec![Event::Choice(self.widgets[i].id)];
                }
            }
            Kind::Tabs { .. } => {
                if let Some(n) = self.tab_rects(i, text, scale).iter().position(|t| t.contains(x, y)) {
                    if n != self.sel(i) {
                        self.select(i, n);
                        return vec![Event::Tab];
                    }
                }
            }
            // A picture is chosen when the button goes up again.
            Kind::Grid => self.drag = self.grid.press(r, x, y).map(|item| Drag { item, from: (x, y), moved: false }),
            Kind::Label { .. } | Kind::Status { .. } => {}
        }
        Vec::new()
    }

    /// The left button went up.
    pub fn release(&mut self, x: i32, y: i32) -> Vec<Event> {
        self.grid.release();
        self.grid.lit = None;
        if let Some(d) = self.drag.take() {
            return vec![if d.moved { Event::Drop(d.item, self.grid_hit(x, y)) } else { Event::Picture(d.item) }];
        }
        let Some(i) = self.pressed.take() else { return Vec::new() };
        if let Some(m) = &self.modal {
            return if m.buttons.get(i).is_some_and(|(r, _)| r.contains(x, y)) { vec![Event::Modal(m.tag, i)] } else { Vec::new() };
        }
        if !self.widgets[i].rect.contains(x, y) {
            return Vec::new();
        }
        self.activate(i)
    }

    fn activate(&mut self, i: usize) -> Vec<Event> {
        if let Kind::Check { on } = &mut self.widgets[i].kind {
            *on = !*on;
        }
        vec![Event::Command(self.widgets[i].id)]
    }

    /// The pointer moved with the button held (the scroll bar of the grid).
    pub fn drag(&mut self, y: i32) -> bool {
        match self.widgets.iter().find(|w| matches!(w.kind, Kind::Grid)) {
            Some(w) => self.grid.drag(w.rect, y),
            None => false,
        }
    }

    /// The wheel: `lines` positive scrolls down.
    pub fn wheel(&mut self, x: i32, y: i32, lines: i32) {
        if let Some(m) = &mut self.menu {
            let max = (m.items.len() - m.rows()) as i32;
            m.top = (m.top as i32 + lines * 3).clamp(0, max) as usize;
            return;
        }
        if let Some(p) = &self.popup {
            let (_, rows) = self.popup_rect(p.owner);
            let max = self.items(p.owner).len().saturating_sub(rows) as i32;
            if let Some(p) = &mut self.popup {
                p.top = (p.top as i32 + lines * 3).clamp(0, max) as usize;
            }
            return;
        }
        if self.modal.is_some() {
            return;
        }
        let Some(i) = self.at(x, y) else { return };
        let r = self.widgets[i].rect;
        match &mut self.widgets[i].kind {
            Kind::List { items, top, .. } => {
                let max = items.len().saturating_sub(((r.h - 2) / ROW) as usize) as i32;
                *top = (*top as i32 + lines).clamp(0, max) as usize;
            }
            Kind::Grid => self.grid.scroll_by(r, lines * 45),
            _ => {}
        }
    }

    pub fn key(&mut self, key: Key) -> Vec<Event> {
        self.keyboard = true;
        // Escape while dragging only cancels the drag.
        if key == Key::Escape && self.cancel_drag() {
            return Vec::new();
        }
        if let Some(m) = &mut self.modal {
            let n = m.buttons.len().max(1);
            if let Some(input) = &mut m.input {
                if edit_key(&mut input.text, &mut input.caret, key, input.max).is_some() {
                    return Vec::new();
                }
            }
            match key {
                Key::Tab { back: false } | Key::Right => m.focus = (m.focus + 1) % n,
                Key::Tab { back: true } | Key::Left => m.focus = (m.focus + n - 1) % n,
                Key::Enter | Key::Char(' ') => return vec![Event::Modal(m.tag, m.focus)],
                Key::Escape => return vec![Event::Modal(m.tag, m.cancel)],
                _ => {}
            }
            return Vec::new();
        }
        if let Some(m) = &mut self.menu {
            let n = m.items.len();
            let from = m.hover;
            let step = |m: &Menu, down: bool| {
                let start = from.unwrap_or(if down { n - 1 } else { 0 });
                (1..=n).map(|d| if down { (start + d) % n } else { (start + n - d) % n }).find(|&i| m.usable(i))
            };
            match key {
                Key::Up => m.hover = step(m, false),
                Key::Down => m.hover = step(m, true),
                Key::Enter | Key::Char(' ') => {
                    if let Some(i) = m.hover {
                        let id = m.items[i].id;
                        self.menu = None;
                        return vec![Event::Menu(id)];
                    }
                }
                Key::Escape | Key::Tab { .. } | Key::Menu => self.menu = None,
                _ => {}
            }
            if let Some(m) = &mut self.menu {
                if let Some(h) = m.hover {
                    m.top = m.top.clamp(h.saturating_sub(m.rows() - 1), h);
                }
            }
            return Vec::new();
        }
        if let Some(p) = &mut self.popup {
            let owner = p.owner;
            let mut hover = p.hover;
            match key {
                Key::Up => hover = hover.saturating_sub(1),
                Key::Down => hover += 1,
                Key::Home => hover = 0,
                Key::End => hover = usize::MAX,
                Key::Enter | Key::Char(' ') => {
                    self.popup = None;
                    return self.choose(owner, hover).into_iter().collect();
                }
                Key::Escape | Key::Tab { .. } => {
                    self.popup = None;
                    return Vec::new();
                }
                _ => return Vec::new(),
            }
            let hover = hover.min(self.items(owner).len().saturating_sub(1));
            let (_, rows) = self.popup_rect(owner);
            if let Some(p) = &mut self.popup {
                p.hover = hover;
                p.top = p.top.clamp(hover.saturating_sub(rows.saturating_sub(1)), hover);
            }
            return Vec::new();
        }
        if let Key::Tab { back } = key {
            let n = self.widgets.len();
            let from = self.focus.unwrap_or(if back { 0 } else { n - 1 });
            self.focus = (1..=n).map(|d| if back { (from + n - d) % n } else { (from + d) % n }).find(|&i| self.focusable(i));
            return Vec::new();
        }
        if key == Key::Escape {
            return vec![Event::Close];
        }
        let Some(i) = self.focus.filter(|&i| self.focusable(i)) else {
            return if key == Key::Enter { vec![Event::Default] } else { Vec::new() };
        };
        let id = self.widgets[i].id;
        let r = self.widgets[i].rect;
        let content = self.widgets[i].text.clone();
        match &mut self.widgets[i].kind {
            Kind::Button { .. } | Kind::Toggle { .. } if matches!(key, Key::Enter | Key::Char(' ')) => return self.activate(i),
            Kind::Check { .. } if key == Key::Char(' ') => return self.activate(i),
            Kind::Combo { sel, items } => {
                let n = match key {
                    Key::Up | Key::Left => sel.saturating_sub(1),
                    Key::Down | Key::Right => (*sel + 1).min(items.len().saturating_sub(1)),
                    Key::Home => 0,
                    Key::End => items.len().saturating_sub(1),
                    Key::Char(' ') => {
                        self.open_popup(i);
                        return Vec::new();
                    }
                    Key::Enter => return vec![Event::Default],
                    _ => return Vec::new(),
                };
                return self.choose(i, n).into_iter().collect();
            }
            Kind::Tabs { sel, labels } => {
                let n = match key {
                    Key::Left => sel.saturating_sub(1),
                    Key::Right => (*sel + 1).min(labels.len() - 1),
                    Key::Enter => return vec![Event::Default],
                    _ => return Vec::new(),
                };
                if n != *sel {
                    *sel = n;
                    return vec![Event::Tab];
                }
            }
            Kind::List { items, sel, .. } => {
                let n = match key {
                    Key::Up => sel.map_or(0, |s| s.saturating_sub(1)),
                    Key::Down => sel.map_or(0, |s| s + 1),
                    Key::Enter => return vec![Event::Default],
                    _ => return Vec::new(),
                };
                if n < items.len() {
                    self.select(i, n);
                    return vec![Event::Choice(id)];
                }
            }
            Kind::Edit { caret } => {
                if key == Key::Enter {
                    return vec![Event::Default];
                }
                let mut text = content;
                let edited = edit_key(&mut text, caret, key, 4096);
                self.widgets[i].text = text;
                if edited == Some(true) {
                    return vec![Event::Edited(id)];
                }
            }
            Kind::Grid => {
                if key == Key::Enter {
                    return vec![Event::Default];
                }
                if key == Key::Delete {
                    return self.grid.focus.map(Event::Remove).into_iter().collect();
                }
                if key == Key::Menu {
                    let focused = self.grid.focus.and_then(|f| Some((f, self.grid.cell(r, f)?)));
                    let (hit, x, y) = focused.map_or((Hit::Empty, r.x + 16, r.y + 16), |(f, c)| (Hit::Item(f), c.x + 8, c.y + 8));
                    return vec![Event::Context(hit, x, y)];
                }
                return self.grid.key(r, key).map(Event::Picture).into_iter().collect();
            }
            _ if key == Key::Enter => return vec![Event::Default],
            _ => {}
        }
        Vec::new()
    }

    // ---- painting -------------------------------------------------------------------------------

    pub fn paint(&self, p: &mut Painter, thumbs: &[Option<Vec<u8>>]) {
        let pal = p.pal;
        p.fill(Rect::new(0, 0, 920, 640), pal.window);
        // The tab control is behind its pages.
        for (i, w) in self.widgets.iter().enumerate() {
            if w.visible && matches!(w.kind, Kind::Tabs { .. }) {
                self.paint_widget(p, i, thumbs);
            }
        }
        for (i, w) in self.widgets.iter().enumerate() {
            if w.visible && !matches!(w.kind, Kind::Tabs { .. }) {
                self.paint_widget(p, i, thumbs);
            }
        }
        if let Some(pop) = &self.popup {
            let (r, rows) = self.popup_rect(pop.owner);
            p.boxed(r, pal.field, pal.field_border);
            let items = self.items(pop.owner);
            let bar = items.len() > rows;
            for (row, n) in (pop.top..items.len()).take(rows).enumerate() {
                let line = Rect::new(r.x + 1, r.y + 1 + row as i32 * ROW, r.w - 2 - if bar { SCROLL_W } else { 0 }, ROW);
                if n == pop.hover {
                    p.fill(line, pal.list_selected);
                }
                p.label(Rect::new(line.x + 4, line.y, line.w - 8, line.h), &items[n], if n == pop.hover { pal.list_selected_text } else { pal.text }, false);
            }
            if bar {
                p.scrollbar(Rect::new(r.right() - 1 - SCROLL_W, r.y + 1, SCROLL_W, r.h - 2), pop.top as i32, rows as i32, items.len() as i32);
            }
        }
        if let Some(m) = &self.menu {
            p.boxed(m.rect, pal.field, pal.field_border);
            for (row, n) in (m.top..m.items.len()).take(m.rows()).enumerate() {
                let item = &m.items[n];
                let line = Rect::new(m.rect.x + 1, m.rect.y + 1 + row as i32 * ROW, m.rect.w - 2, ROW);
                if item.text.is_empty() {
                    p.fill(Rect::new(line.x + 4, line.y + ROW / 2, line.w - 8, 1), pal.page_border);
                    continue;
                }
                let hover = m.hover == Some(n);
                if hover {
                    p.fill(line, pal.list_selected);
                }
                let color = if !item.enabled { pal.disabled_text } else if hover { pal.list_selected_text } else { pal.text };
                if item.checked {
                    let (x, y) = (line.x as f32 + 4.0, line.y as f32 + 3.0);
                    p.line((x + 3.0, y + 7.0), (x + 5.8, y + 10.0), 1.5, color);
                    p.line((x + 5.8, y + 10.0), (x + 11.0, y + 4.0), 1.5, color);
                }
                p.label(Rect::new(line.x + 22, line.y, line.w - 26 - SCROLL_W, line.h), &item.text, color, false);
            }
            if m.items.len() > m.rows() {
                p.scrollbar(Rect::new(m.rect.right() - 1 - SCROLL_W, m.rect.y + 1, SCROLL_W, m.rect.h - 2), m.top as i32, m.rows() as i32, m.items.len() as i32);
            }
        }
        if let Some(m) = &self.modal {
            // The window behind steps back.
            for px in p.canvas.px.iter_mut() {
                *px = super::canvas::mix(*px, 0, if pal.dark { 120 } else { 80 });
            }
            let r = m.rect;
            p.boxed(r, pal.window, pal.view_border);
            p.string(r.x + 20, r.y + 14, &m.title, pal.text, Font::Normal);
            p.fill(Rect::new(r.x + 1, r.y + 38, r.w - 2, 1), pal.page_border);
            let mut y = r.y + 50;
            for line in p.wrap(&m.text, r.w - 40, Font::Normal) {
                p.string(r.x + 20, y, &line, pal.text, Font::Normal);
                y += 18;
            }
            if let Some(input) = &m.input {
                paint_edit(p, input.rect, &input.text, input.caret, true, pal.text);
            }
            if let Some((bgra, w, h, at)) = &m.picture {
                let d = p.dev(*at);
                p.canvas.picture(d, bgra, *w, *h, None);
            }
            for (n, (b, label)) in m.buttons.iter().enumerate() {
                let hover = b.contains(self.pointer.0, self.pointer.1);
                paint_button(p, *b, label, ButtonLook { hover, pressed: self.pressed == Some(n) && hover, on: false, default: n == m.focus, enabled: true, focus: self.keyboard && n == m.focus });
            }
        }
    }

    fn paint_widget(&self, p: &mut Painter, i: usize, thumbs: &[Option<Vec<u8>>]) {
        let pal = p.pal;
        let w = &self.widgets[i];
        let r = w.rect;
        let focus = self.keyboard && self.focus == Some(i) && self.popup.is_none();
        let hover = self.hover == Some(i) && self.popup.is_none() && self.modal.is_none();
        let color = if w.enabled { pal.text } else { pal.disabled_text };
        match &w.kind {
            Kind::Label { gray, right, title } => {
                let font = if *title { Font::Title } else { Font::Normal };
                let color = if *gray { pal.gray } else { pal.text };
                let step = if *title { 28 } else { 16 };
                p.clipped(r, |p| {
                    for (n, line) in p.wrap(&w.text, r.w, font).iter().enumerate() {
                        let x = if *right { r.right() - p.width(line, font) } else { r.x };
                        p.string(x, r.y + n as i32 * step, line, color, font);
                    }
                });
            }
            Kind::Status { running } => {
                let color = if *running { pal.green } else { pal.text };
                // The dot in front is drawn: not every font has it.
                let mut text = w.text.as_str();
                let mut x = r.x;
                if let Some(rest) = text.strip_prefix(['●', '○']) {
                    let c = (r.x as f32 + 4.0, r.y as f32 + 8.5);
                    p.line(c, c, 8.0, color);
                    if text.starts_with('○') {
                        p.line(c, c, 5.5, pal.window);
                    }
                    (text, x) = (rest.trim_start(), r.x + 15);
                }
                let shown = p.ellipsis(text, r.right() - x, Font::Normal);
                p.string(x, r.y, &shown, color, Font::Normal);
            }
            Kind::Button { default } => {
                let pressed = self.pressed == Some(i) && hover && self.modal.is_none();
                paint_button(p, r, &w.text, ButtonLook { hover, pressed, on: false, default: *default, enabled: w.enabled, focus });
            }
            Kind::Toggle { on } => {
                let pressed = self.pressed == Some(i) && hover;
                paint_button(p, r, &w.text, ButtonLook { hover, pressed, on: *on, default: false, enabled: w.enabled, focus });
            }
            Kind::Check { on } => {
                let b = Rect::new(r.x, r.y + (r.h - 14) / 2, 14, 14);
                let border = if hover { pal.check_hover_border } else { pal.check_border };
                p.boxed(b, if *on { pal.check_box_checked } else { pal.check_box }, border);
                if *on {
                    let (x, y) = (b.x as f32, b.y as f32);
                    p.line((x + 3.0, y + 7.0), (x + 5.8, y + 10.0), 1.5, pal.check_mark);
                    p.line((x + 5.8, y + 10.0), (x + 11.0, y + 4.0), 1.5, pal.check_mark);
                }
                let label = Rect::new(r.x + 19, r.y, r.w - 19, r.h);
                p.label(label, &w.text, color, false);
                if focus {
                    let width = p.width(&w.text, Font::Normal).min(label.w);
                    let d = p.dev(Rect::new(label.x - 2, label.y + 2, width + 4, label.h - 4));
                    p.canvas.dotted(d, pal.text);
                }
            }
            Kind::Combo { items, sel } => {
                let b = Rect::new(r.x, r.y, r.w, COMBO_H);
                let border = if focus { pal.field_focus_border } else if hover { pal.button_hover_border } else { pal.combo_border };
                p.boxed(b, if hover && !pal.dark { pal.button_hover } else { pal.combo }, border);
                p.chevron(b.right() - 12, b.y + b.h / 2, true, color);
                if let Some(item) = items.get(*sel) {
                    p.label(Rect::new(b.x + 6, b.y, b.w - 28, b.h), item, color, false);
                }
            }
            Kind::Edit { caret } => {
                let focused = self.focus == Some(i) && self.modal.is_none();
                paint_edit(p, r, &w.text, *caret, focused, color);
            }
            Kind::List { items, sel, top } => {
                p.boxed(r, pal.field, if focus { pal.field_focus_border } else { pal.field_border });
                let rows = ((r.h - 2) / ROW) as usize;
                let bar = items.len() > rows;
                for (row, n) in (*top..items.len()).take(rows).enumerate() {
                    let line = Rect::new(r.x + 1, r.y + 1 + row as i32 * ROW, r.w - 2 - if bar { SCROLL_W } else { 0 }, ROW);
                    let selected = *sel == Some(n);
                    if selected {
                        p.fill(line, pal.list_selected);
                    }
                    p.label(Rect::new(line.x + 4, line.y, line.w - 8, line.h), &items[n], if selected { pal.list_selected_text } else { pal.text }, false);
                }
                if bar {
                    p.scrollbar(Rect::new(r.right() - 1 - SCROLL_W, r.y + 1, SCROLL_W, r.h - 2), *top as i32, rows as i32, items.len() as i32);
                }
            }
            Kind::Tabs { labels, sel } => {
                p.boxed(Rect::new(r.x, r.y + TAB_HEAD + 1, r.w, r.h - TAB_HEAD - 1), pal.page, pal.page_border);
                for (n, t) in self.tab_rects(i, p.text, p.scale).into_iter().enumerate() {
                    let active = n == *sel;
                    let t = if active { Rect::new(t.x - 2, t.y - 2, t.w + 4, t.h + 2) } else { t };
                    if !active {
                        let over = hover && t.contains(self.pointer.0, self.pointer.1);
                        p.boxed(Rect::new(t.x, t.y, t.w + 1, t.h), if over { pal.tab_hover } else { pal.tab }, pal.tab_border);
                        p.label(t, &labels[n], pal.text, true);
                    }
                }
                // The chosen tab lies over its neighbours and opens into the page.
                if let Some(t) = self.tab_rects(i, p.text, p.scale).get(*sel) {
                    let t = Rect::new(t.x - 2, t.y - 2, t.w + 4, t.h + 2);
                    p.boxed(Rect::new(t.x, t.y, t.w, t.h + 2), pal.tab_active, pal.tab_active_border);
                    p.fill(Rect::new(t.x + 1, t.bottom(), t.w - 2, 2), pal.page);
                    p.label(t, &labels[*sel], pal.text, true);
                    if focus {
                        let d = p.dev(t.inset(3));
                        p.canvas.dotted(d, pal.text);
                    }
                }
            }
            Kind::Grid => self.grid.paint(p, r, thumbs, focus),
        }
    }
}

/// A key in a line of text: None if it is not for the line, else whether the text changed.
fn edit_key(text: &mut String, caret: &mut usize, key: Key, max: usize) -> Option<bool> {
    let mut chars: Vec<char> = text.chars().collect();
    let mut at = (*caret).min(chars.len());
    let mut edited = false;
    match key {
        Key::Char(c) => {
            if chars.len() < max {
                chars.insert(at, c);
                at += 1;
                edited = true;
            }
        }
        Key::Backspace => {
            if at > 0 {
                at -= 1;
                chars.remove(at);
                edited = true;
            }
        }
        Key::Delete => {
            if at < chars.len() {
                chars.remove(at);
                edited = true;
            }
        }
        Key::Left => at = at.saturating_sub(1),
        Key::Right => at = (at + 1).min(chars.len()),
        Key::Home => at = 0,
        Key::End => at = chars.len(),
        _ => return None,
    }
    *caret = at;
    *text = chars.into_iter().collect();
    Some(edited)
}

/// The caret position nearest to `x` logical pixels from the start of the text.
fn caret_at(shown: &str, x: i32, text: &Text, scale: f32) -> usize {
    let want = x as f32 * scale;
    (0..=shown.chars().count()).min_by_key(|&n| (text.width(&shown.chars().take(n).collect::<String>(), Font::Normal) - want).abs() as i32).unwrap_or(0)
}

fn paint_edit(p: &mut Painter, r: Rect, text: &str, caret: usize, focused: bool, color: u32) {
    let pal = p.pal;
    p.boxed(r, pal.field, if focused { pal.field_focus_border } else { pal.field_border });
    let inner = Rect::new(r.x + 5, r.y + 1, r.w - 10, r.h - 2);
    let before: String = text.chars().take(caret).collect();
    let at = p.width(&before, Font::Normal);
    // Long texts scroll so the caret stays in sight.
    let shift = if focused { (at - inner.w + 2).max(0) } else { 0 };
    let y = r.y + (r.h - 15) / 2;
    p.clipped(inner, |p| {
        p.string(inner.x - shift, y, text, color, Font::Normal);
        if focused {
            p.fill(Rect::new(inner.x - shift + at, y, 1, 15), pal.text);
        }
    });
}

const COMBO_H: i32 = 23;
const TAB_HEAD: i32 = 20;

struct ButtonLook {
    hover: bool,
    pressed: bool,
    on: bool,
    default: bool,
    enabled: bool,
    focus: bool,
}

fn paint_button(p: &mut Painter, r: Rect, label: &str, look: ButtonLook) {
    let pal = p.pal;
    let (fill, border) = if !look.enabled {
        (pal.button_disabled, pal.button_disabled_border)
    } else if look.pressed || look.on {
        (pal.button_pressed, pal.button_pressed_border)
    } else if look.hover {
        (pal.button_hover, pal.button_hover_border)
    } else {
        (pal.button, pal.button_border)
    };
    // The Windows button leaves a pixel free around its face.
    let face = r.inset(1);
    p.boxed(face, fill, border);
    if look.default && look.enabled {
        p.frame(face, pal.default_border, 2);
    }
    let color = if look.enabled { pal.text } else { pal.disabled_text };
    p.label(face.inset(2), label, color, true);
    if look.focus {
        let d = p.dev(face.inset(3));
        p.canvas.dotted(d, pal.text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_on_a_picture_is_a_click_or_a_drag() {
        let mut ui = Ui::default();
        ui.add(1, Rect::new(0, 0, 470, 332), Kind::Grid, "");
        ui.drag = Some(Drag { item: 0, from: (10, 50), moved: false });
        assert!(!ui.motion(12, 50));
        assert_eq!(ui.release(12, 50), [Event::Picture(0)]);
        ui.drag = Some(Drag { item: 0, from: (10, 50), moved: false });
        assert!(ui.motion(40, 50));
        assert_eq!(ui.dragging(), Some((0, Some(Hit::Empty))));
        assert_eq!(ui.release(600, 50), [Event::Drop(0, None)]);
        ui.drag = Some(Drag { item: 0, from: (10, 50), moved: true });
        assert_eq!(ui.key(Key::Escape), []);
        assert_eq!(ui.release(40, 50), []);
    }

    #[test]
    fn pasting_inserts_one_line_at_the_caret() {
        let mut ui = Ui::default();
        let edit = ui.add(3, Rect::new(0, 0, 100, 24), Kind::Edit { caret: 0 }, "");
        assert_eq!(ui.paste("x"), []);
        ui.focus = Some(edit);
        ui.set_text(edit, "ad");
        ui.key(Key::Left);
        assert_eq!(ui.paste("b\tc\u{1}\r\nmore"), [Event::Edited(3)]);
        assert_eq!(ui.text(edit), "ab cd");
        assert_eq!(ui.paste(""), []);
        ui.open_modal(Modal { rect: Rect::new(0, 0, 10, 10), title: String::new(), text: String::new(), buttons: Vec::new(), picture: None, focus: 0, cancel: 0, tag: 0, input: Some(Input { rect: Rect::new(0, 0, 10, 10), text: "n".into(), caret: 1, max: 3 }) });
        assert_eq!(ui.paste("ame"), []);
        assert_eq!(ui.modal.unwrap().input.unwrap().text, "nam");
    }

    #[test]
    fn keys_work_the_controls() {
        let mut ui = Ui::default();
        ui.add(1, Rect::new(0, 0, 100, 20), Kind::Check { on: false }, "a");
        let combo = ui.add(2, Rect::new(0, 30, 100, 23), Kind::Combo { items: vec!["x".into(), "y".into()], sel: 0 }, "");
        let edit = ui.add(3, Rect::new(0, 60, 100, 24), Kind::Edit { caret: 0 }, "");
        ui.key(Key::Tab { back: false });
        assert_eq!(ui.key(Key::Char(' ')), [Event::Command(1)]);
        assert!(ui.checked(0));
        ui.key(Key::Tab { back: false });
        assert_eq!(ui.key(Key::Down), [Event::Choice(2)]);
        assert_eq!(ui.sel(combo), 1);
        assert_eq!(ui.key(Key::Down), []);
        ui.key(Key::Tab { back: false });
        ui.key(Key::Char('a'));
        ui.key(Key::Char('ü'));
        ui.key(Key::Left);
        assert_eq!(ui.key(Key::Backspace), [Event::Edited(3)]);
        assert_eq!(ui.text(edit), "ü");
        assert_eq!(ui.key(Key::Enter), [Event::Default]);
        assert_eq!(ui.key(Key::Escape), [Event::Close]);
    }
}
