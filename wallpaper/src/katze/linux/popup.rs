//! Her menu at the pointer: a popup of our own that looks like the Windows 10 context menu in
//! the light or dark design (Segoe UI 9 pt, or the closest installed font, a check column,
//! shortcuts after the label, submenus that open on hover). The menu itself is
//! [`crate::menu::Item`], built by the shared code; this file only shows it.
//!
//! It is modal as `TrackPopupMenu` is: her frames stop until a command is picked or the menu is
//! closed (Escape, a click elsewhere). Events of her other windows that arrive meanwhile are
//! handed back to the shell.

use std::cell::RefCell;
use std::time::{Duration, Instant};

use x11rb::connection::Connection as _;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;
use x11rb::wrapper::ConnectionExt as _;

use crate::linux::settings_window::canvas::{Canvas, Rect};
use crate::linux::settings_window::text::{Font, Text};
use crate::linux::x11::X;
use crate::menu::{Item, Toggle};

/// How long the pointer rests on an entry before its submenu opens (`SPI_GETMENUSHOWDELAY`).
const SUBMENU_DELAY: Duration = Duration::from_millis(400);

/// The colours of the Windows 10 popup menu (0x00RRGGBB).
struct Colors {
    back: u32,
    border: u32,
    text: u32,
    disabled: u32,
    hot: u32,
    separator: u32,
}

const LIGHT: Colors = Colors { back: 0xF2F2F2, border: 0xCCCCCC, text: 0x000000, disabled: 0x6D6D6D, hot: 0x91C9F7, separator: 0xD7D7D7 };
const DARK: Colors = Colors { back: 0x2B2B2B, border: 0x464646, text: 0xFFFFFF, disabled: 0x7A7A7A, hot: 0x414141, separator: 0x5A5A5A };
const HIGH_CONTRAST: Colors = Colors { back: 0xFFFFFF, border: 0x000000, text: 0x000000, disabled: 0x6D6D6D, hot: 0x37006E, separator: 0x000000 };

fn colors() -> &'static Colors {
    let (system_dark, high_contrast) = crate::linux::settings_window::system_look();
    let design = crate::settings::Settings::load(&crate::settings::path()).design;
    if high_contrast {
        &HIGH_CONTRAST
    } else if crate::linux::settings_window::theme::is_dark(design, system_dark, false) {
        &DARK
    } else {
        &LIGHT
    }
}

/// Sizes in device pixels at one scale.
#[derive(Clone, Copy)]
struct Metrics {
    s: f32,
    border: i32,
    pad: i32,
    item: i32,
    separator: i32,
    /// Where the label starts (the check column is before it).
    text_x: i32,
    shortcut_gap: i32,
    /// Room for the submenu arrow after the label.
    arrow: i32,
    min_width: i32,
}

impl Metrics {
    fn at(s: f32) -> Metrics {
        let px = |v: f32| (v * s).round() as i32;
        Metrics { s, border: px(1.0).max(1), pad: px(3.0), item: px(22.0), separator: px(9.0), text_x: px(32.0), shortcut_gap: px(36.0), arrow: px(26.0), min_width: px(150.0) }
    }
}

thread_local! {
    static FONT: RefCell<Option<(f32, Text)>> = const { RefCell::new(None) };
}

/// One open menu level.
struct Level<'a> {
    menu: &'a Item,
    win: Window,
    /// Screen rectangle.
    at: Rect,
    /// Per entry: top and height inside the window.
    rows: Vec<(i32, i32)>,
    hot: Option<usize>,
    label_width: i32,
}

struct Popup<'a> {
    x: &'a X,
    m: Metrics,
    c: &'static Colors,
    levels: Vec<Level<'a>>,
    /// The monitor the menu stays on.
    screen: Rect,
    /// A submenu to open once the pointer has rested: level, entry, when.
    pending: Option<(usize, usize, Instant)>,
    keysyms: (u8, usize, Vec<u32>),
}

/// Show `menu` at the pointer until something is picked (its command) or the menu is closed.
/// Events that are not the menu's go to `keep`.
pub fn show(x: &X, menu: &Item, keep: &mut Vec<Event>) -> Option<u32> {
    if menu.children.is_empty() {
        return None;
    }
    let conn = x.conn();
    let pointer = conn.query_pointer(x.root()).ok()?.reply().ok()?;
    super::round_trip();
    let p = (i32::from(pointer.root_x), i32::from(pointer.root_y));
    let screen = super::nearest_screen(x, p);
    let s = screen.map_or(1.0, |sc| sc.dpi / 96.0);
    let screen = screen.map_or(Rect::new(0, 0, 1920, 1080), |sc| Rect::new(sc.work.l as i32, sc.work.t as i32, (sc.work.r - sc.work.l) as i32, (sc.work.b - sc.work.t) as i32));
    let setup = conn.setup();
    let keysyms = match conn.get_keyboard_mapping(setup.min_keycode, setup.max_keycode - setup.min_keycode + 1).ok().and_then(|c| c.reply().ok()) {
        Some(map) => (setup.min_keycode, map.keysyms_per_keycode as usize, map.keysyms),
        None => (0, 0, Vec::new()),
    };
    let mut popup = Popup { x, m: Metrics::at(s), c: colors(), levels: Vec::new(), screen, pending: None, keysyms };
    popup.open(menu, p, None)?;
    let root = popup.levels[0].win;
    // A program that holds the pointer (a drag, another menu) lets go soon, or the menu cannot work.
    let mut grabbed = false;
    for _ in 0..20 {
        let mask = EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::POINTER_MOTION;
        let pointer = conn.grab_pointer(false, root, mask, GrabMode::ASYNC, GrabMode::ASYNC, x11rb::NONE, x11rb::NONE, x11rb::CURRENT_TIME).ok().and_then(|c| c.reply().ok());
        if pointer.is_some_and(|r| r.status == GrabStatus::SUCCESS) {
            let _ = conn.grab_keyboard(false, root, x11rb::CURRENT_TIME, GrabMode::ASYNC, GrabMode::ASYNC).ok().and_then(|c| c.reply().ok());
            grabbed = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    super::round_trip();
    let picked = if grabbed { popup.run(keep) } else { None };
    let _ = conn.ungrab_pointer(x11rb::CURRENT_TIME);
    let _ = conn.ungrab_keyboard(x11rb::CURRENT_TIME);
    popup.close_from(0);
    x.flush();
    picked
}

/// Ask `title` with `text` and Yes / No as her menu (when no dialog program is installed).
pub fn confirm(x: &X, title: &str, text: &str) -> bool {
    use crate::i18n::tr;
    let mut menu = Item::new(0, "");
    let mut label = |t: &str| {
        let mut l = Item::new(crate::menu::AUTO + menu.children.len() as u32, t);
        l.enabled = false;
        menu.children.push(l);
    };
    label(title);
    for paragraph in text.split('\n') {
        // Short lines: each label is one line of the menu.
        let mut line = String::new();
        for word in paragraph.split(' ') {
            if !line.is_empty() && line.chars().count() + word.chars().count() > 64 {
                label(&std::mem::take(&mut line));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        label(&line);
    }
    let mut separator = Item::new(crate::menu::AUTO + 1000, "");
    separator.separator = true;
    menu.children.push(separator);
    menu.children.push(Item::new(1, tr("Ja", "Yes")));
    menu.children.push(Item::new(2, tr("Nein", "No")));
    show(x, &menu, &mut Vec::new()) == Some(1)
}

impl<'a> Popup<'a> {
    fn with_text<R>(&self, f: impl FnOnce(&mut Text) -> R) -> Option<R> {
        FONT.with(|cache| {
            let mut cache = cache.borrow_mut();
            if cache.as_ref().is_none_or(|(at, _)| *at != self.m.s) {
                *cache = Text::load(self.m.s).ok().map(|t| (self.m.s, t));
            }
            cache.as_mut().map(|(_, t)| f(t))
        })
    }

    /// Open `menu` as a new level with its top-left corner at `p`, or beside `parent` (the
    /// screen rectangle of the entry it belongs to).
    fn open(&mut self, menu: &'a Item, p: (i32, i32), parent: Option<Rect>) -> Option<()> {
        let m = self.m;
        let (label_width, shortcut_width) = self.with_text(|t| {
            let w = |s: &str| t.width(s, Font::Normal).ceil() as i32;
            (menu.children.iter().map(|i| w(i.text())).max().unwrap_or(0), menu.children.iter().filter_map(|i| i.shortcut().map(w)).max().unwrap_or(0))
        })?;
        let mut rows = Vec::with_capacity(menu.children.len());
        let mut y = m.border + m.pad;
        for i in &menu.children {
            let h = if i.separator { m.separator } else { m.item };
            rows.push((y, h));
            y += h;
        }
        let h = y + m.pad + m.border;
        let shortcut = if shortcut_width > 0 { m.shortcut_gap + shortcut_width } else { 0 };
        let w = (m.text_x + label_width + shortcut + m.arrow + 2 * m.border).max(m.min_width);
        // On the monitor: to the left of the parent (or the pointer) where there is no room right,
        // and up where there is none below.
        let (mut left, mut top) = p;
        match parent {
            Some(r) => {
                left = r.right() - 3;
                if left + w > self.screen.right() {
                    left = r.x - w + 3;
                }
                top = r.y - m.pad - m.border;
            }
            None => {
                if left + w > self.screen.right() {
                    left -= w;
                }
                if top + h > self.screen.bottom() {
                    top -= h;
                }
            }
        }
        left = left.clamp(self.screen.x, (self.screen.right() - w).max(self.screen.x));
        top = top.clamp(self.screen.y, (self.screen.bottom() - h).max(self.screen.y));
        let x = self.x;
        let conn = x.conn();
        let (visual, colormap) = x.argb()?;
        let win = conn.generate_id().ok()?;
        let events = EventMask::EXPOSURE | EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::POINTER_MOTION | EventMask::KEY_PRESS;
        let aux = CreateWindowAux::new().background_pixel(0).border_pixel(0).override_redirect(1).save_under(1).colormap(colormap).event_mask(events);
        conn.create_window(32, win, x.root(), left as i16, top as i16, w as u16, h as u16, 0, WindowClass::INPUT_OUTPUT, visual, &aux).ok()?;
        let (kind, popup) = (x.atom("_NET_WM_WINDOW_TYPE"), x.atom("_NET_WM_WINDOW_TYPE_POPUP_MENU"));
        if kind != 0 && popup != 0 {
            let _ = conn.change_property32(PropMode::REPLACE, win, kind, AtomEnum::ATOM, &[popup]);
        }
        let _ = conn.map_window(win);
        self.levels.push(Level { menu, win, at: Rect::new(left, top, w, h), rows, hot: None, label_width });
        let i = self.levels.len() - 1;
        self.draw(i);
        x.flush();
        Some(())
    }

    /// Close level `i` and every one below it.
    fn close_from(&mut self, i: usize) {
        for level in self.levels.drain(i.min(self.levels.len())..) {
            let _ = self.x.conn().destroy_window(level.win);
        }
        if self.pending.is_some_and(|(l, _, _)| l >= i) {
            self.pending = None;
        }
    }

    fn draw(&self, i: usize) {
        let (m, c, level) = (self.m, self.c, &self.levels[i]);
        let (w, h) = (level.at.w, level.at.h);
        let mut canvas = Canvas::new(w, h);
        canvas.fill(Rect::new(0, 0, w, h), c.back);
        canvas.frame(Rect::new(0, 0, w, h), c.border, m.border);
        let inner = w - 2 * m.border;
        self.with_text(|t| {
            for (n, (item, &(y, rh))) in level.menu.children.iter().zip(&level.rows).enumerate() {
                if item.separator {
                    let line = (m.s.round() as i32).max(1);
                    canvas.fill(Rect::new(m.border + m.text_x - (4.0 * m.s) as i32, y + (rh - line) / 2, inner - m.text_x + (4.0 * m.s) as i32 - m.pad, line), c.separator);
                    continue;
                }
                let hot = level.hot == Some(n) && selectable(item);
                if hot {
                    canvas.fill(Rect::new(m.border, y, inner, rh), c.hot);
                }
                let text = if !item.enabled {
                    c.disabled
                } else if hot && std::ptr::eq(c, &HIGH_CONTRAST) {
                    0xFFFFFF
                } else {
                    c.text
                };
                let baseline = y + (rh - t.line_height(Font::Normal)) / 2 + t.ascent(Font::Normal);
                t.draw(&mut canvas, m.border + m.text_x, baseline, item.text(), text, Font::Normal);
                if let Some(s) = item.shortcut() {
                    t.draw(&mut canvas, m.border + m.text_x + level.label_width + m.shortcut_gap, baseline, s, text, Font::Normal);
                }
                let mid = (m.border as f32 + m.text_x as f32 / 2.0 - 2.0 * m.s, y as f32 + rh as f32 / 2.0);
                match item.toggle {
                    Toggle::Check(true) => check_mark(&mut canvas, mid, m.s, text),
                    Toggle::Radio(true) => dot(&mut canvas, mid, 3.5 * m.s, text),
                    _ => {}
                }
                if !item.children.is_empty() {
                    arrow(&mut canvas, (w as f32 - m.border as f32 - 14.0 * m.s, y as f32 + rh as f32 / 2.0), m.s, text);
                }
            }
        });
        put(self.x, level.win, w, h, &canvas.px);
    }

    /// The level and entry at a screen point.
    fn at(&self, p: (i32, i32)) -> Option<(usize, Option<usize>)> {
        let i = self.levels.iter().rposition(|l| l.at.contains(p.0, p.1))?;
        let l = &self.levels[i];
        let y = p.1 - l.at.y;
        Some((i, l.rows.iter().position(|&(top, h)| y >= top && y < top + h)))
    }

    fn set_hot(&mut self, i: usize, hot: Option<usize>) {
        if self.levels[i].hot != hot {
            self.levels[i].hot = hot;
            self.draw(i);
        }
    }

    /// The pointer moved to `p`.
    fn hover(&mut self, p: (i32, i32)) {
        let Some((i, row)) = self.at(p) else {
            // Outside: the deepest level forgets its entry unless it has a submenu open.
            let last = self.levels.len() - 1;
            if self.levels[last].hot.is_some_and(|r| self.levels[last].menu.children[r].children.is_empty()) {
                self.set_hot(last, None);
            }
            return;
        };
        if row == self.levels[i].hot {
            return;
        }
        self.set_hot(i, row);
        self.close_from(i + 1);
        self.pending = row.filter(|&r| self.opens(i, r)).map(|r| (i, r, Instant::now() + SUBMENU_DELAY));
    }

    fn opens(&self, i: usize, row: usize) -> bool {
        let item = &self.levels[i].menu.children[row];
        item.enabled && !item.children.is_empty()
    }

    /// Open the submenu of entry `row` in level `i` (closing what was open below).
    fn open_sub(&mut self, i: usize, row: usize) {
        self.pending = None;
        if !self.opens(i, row) {
            return;
        }
        self.close_from(i + 1);
        let level = &self.levels[i];
        let (y, h) = level.rows[row];
        let entry = Rect::new(level.at.x, level.at.y + y, level.at.w, h);
        let menu = &level.menu.children[row];
        if self.open(menu, (entry.right(), entry.y), Some(entry)).is_some() {
            self.x.flush();
        }
    }

    /// Up or down to the next entry that can be picked or opened.
    fn step(&mut self, down: bool) {
        let i = self.levels.len() - 1;
        let items = &self.levels[i].menu.children;
        let n = items.len();
        let mut r = self.levels[i].hot.unwrap_or(if down { n - 1 } else { 0 });
        for _ in 0..n {
            r = if down { (r + 1) % n } else { (r + n - 1) % n };
            if selectable(&items[r]) {
                self.set_hot(i, Some(r));
                return;
            }
        }
    }

    fn keysym(&self, code: u8) -> u32 {
        let (first, per, map) = &self.keysyms;
        let i = usize::from(code.wrapping_sub(*first)) * per;
        map.get(i).copied().unwrap_or(0)
    }

    fn run(&mut self, keep: &mut Vec<Event>) -> Option<u32> {
        let conn = self.x.conn();
        loop {
            self.x.flush();
            let event = match conn.poll_for_event() {
                Ok(Some(e)) => e,
                Ok(None) => {
                    let timeout = self.pending.map(|(_, _, t)| t.saturating_duration_since(Instant::now()));
                    if timeout == Some(Duration::ZERO) {
                        let (i, r, _) = self.pending.take()?;
                        self.open_sub(i, r);
                        continue;
                    }
                    crate::linux::wake::wait(&[self.x.fd()], timeout.or(Some(Duration::from_secs(1))));
                    if crate::linux::wake::STOP.load(std::sync::atomic::Ordering::Relaxed) {
                        return None;
                    }
                    continue;
                }
                Err(_) => return None,
            };
            let ours = |w: Window| self.levels.iter().position(|l| l.win == w);
            match event {
                Event::Expose(e) if e.count == 0 => {
                    if let Some(i) = ours(e.window) {
                        self.draw(i);
                    }
                }
                Event::MotionNotify(e) => self.hover((i32::from(e.root_x), i32::from(e.root_y))),
                Event::ButtonPress(e) if (4..=7).contains(&e.detail) => {}
                // A press outside the menu closes it.
                Event::ButtonPress(e) => {
                    self.at((i32::from(e.root_x), i32::from(e.root_y)))?;
                }
                Event::ButtonRelease(e) => {
                    let p = (i32::from(e.root_x), i32::from(e.root_y));
                    if let Some((i, Some(r))) = self.at(p) {
                        let item = &self.levels[i].menu.children[r];
                        if item.enabled && item.is_command() {
                            return Some(item.id);
                        }
                        self.open_sub(i, r);
                    }
                }
                Event::KeyPress(e) => {
                    let i = self.levels.len() - 1;
                    match self.keysym(e.detail) {
                        // Escape: one level back, or the menu closes.
                        0xff1b if i == 0 => return None,
                        0xff1b | 0xff51 if i > 0 => {
                            self.close_from(i);
                        }
                        0xff52 => self.step(false),
                        0xff54 => self.step(true),
                        0xff53 => {
                            if let Some(r) = self.levels[i].hot {
                                self.open_sub(i, r);
                                let last = self.levels.len() - 1;
                                if last > i {
                                    self.step(true);
                                }
                            }
                        }
                        0xff0d | 0xff8d | 0x20 => {
                            if let Some(r) = self.levels[i].hot {
                                let item = &self.levels[i].menu.children[r];
                                if item.enabled && item.is_command() {
                                    return Some(item.id);
                                }
                                self.open_sub(i, r);
                                if self.levels.len() - 1 > i {
                                    self.step(true);
                                }
                            }
                        }
                        _ => {}
                    }
                }
                Event::KeyRelease(_) => {}
                other => keep.push(other),
            }
        }
    }
}

/// Whether the keyboard and the pointer stop on an entry (not on separators and titles).
fn selectable(item: &Item) -> bool {
    !item.separator && (item.is_command() || !item.children.is_empty())
}

/// Send a canvas to a 32-bit window, opaque.
fn put(x: &X, win: Window, w: i32, h: i32, px: &[u32]) {
    let conn = x.conn();
    let Ok(gc) = conn.generate_id() else { return };
    if conn.create_gc(gc, win, &CreateGCAux::new().graphics_exposures(0)).is_err() {
        return;
    }
    let bytes: Vec<u8> = px.iter().flat_map(|&p| (p | 0xFF00_0000).to_le_bytes()).collect();
    let row = w as usize * 4;
    let strip = (120_000 / row).max(1);
    for (n, rows) in bytes.chunks(strip * row).enumerate() {
        let _ = conn.put_image(ImageFormat::Z_PIXMAP, win, gc, w as u16, (rows.len() / row) as u16, 0, (n * strip) as i16, 0, 32, rows);
    }
    let _ = conn.free_gc(gc);
    let _ = h;
}

/// A tick in the check column, centred on `c`.
fn check_mark(canvas: &mut Canvas, c: (f32, f32), s: f32, color: u32) {
    let p = |dx: f32, dy: f32| (c.0 + dx * s, c.1 + dy * s);
    canvas.line(p(-4.0, 0.0), p(-1.5, 2.8), 1.3 * s, color);
    canvas.line(p(-1.5, 2.8), p(4.0, -3.2), 1.3 * s, color);
}

/// A filled circle, anti-aliased.
fn dot(canvas: &mut Canvas, c: (f32, f32), r: f32, color: u32) {
    let (x0, x1, y0, y1) = ((c.0 - r - 1.0) as i32, (c.0 + r + 1.0) as i32, (c.1 - r - 1.0) as i32, (c.1 + r + 1.0) as i32);
    for y in y0..=y1 {
        for x in x0..=x1 {
            let d = ((x as f32 + 0.5 - c.0).powi(2) + (y as f32 + 0.5 - c.1).powi(2)).sqrt();
            let a = ((r + 0.5 - d).clamp(0.0, 1.0) * 255.0) as u32;
            if a > 0 {
                canvas.blend(x, y, color, a);
            }
        }
    }
}

/// The small triangle that marks a submenu, pointing right, centred on `c`.
fn arrow(canvas: &mut Canvas, c: (f32, f32), s: f32, color: u32) {
    let (half, depth) = (3.5 * s, 3.5 * s);
    let left = c.0 - depth / 2.0;
    for y in (c.1 - half - 1.0) as i32..=(c.1 + half + 1.0) as i32 {
        let dy = (y as f32 + 0.5 - c.1).abs();
        let reach = left + depth * (1.0 - dy / half);
        for x in left as i32..=(left + depth + 1.0) as i32 {
            let cover = (reach - x as f32).clamp(0.0, 1.0) * (half + 0.5 - dy).clamp(0.0, 1.0);
            if cover > 0.0 && x as f32 + 1.0 > left {
                canvas.blend(x, y, color, (cover * 255.0) as u32);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_and_separators_are_skipped_by_the_keys() {
        let mut title = Item::new(crate::menu::AUTO, "Title");
        title.enabled = false;
        let mut separator = Item::new(crate::menu::AUTO + 1, "");
        separator.separator = true;
        let mut sub = Item::new(crate::menu::AUTO + 2, "More");
        sub.children.push(Item::new(5, "Inner"));
        assert!(!selectable(&title) && !selectable(&separator));
        assert!(selectable(&Item::new(3, "Command")) && selectable(&sub));
    }

    #[test]
    fn the_metrics_grow_with_the_scale() {
        let (one, two) = (Metrics::at(1.0), Metrics::at(2.0));
        assert_eq!((one.item, one.text_x, one.border), (22, 32, 1));
        assert_eq!((two.item, two.text_x, two.border), (44, 64, 2));
    }
}
