//! The grid of preview pictures in groups, as the Windows list view in icon view shows it.

use super::canvas::Rect;
use super::text::Font;
use super::ui::{thumb_rect, Key, Painter, SCROLL_W};
use crate::linux::thumbs::{H as TH, W as TW};

const CELL_H: i32 = 134;
const HEADER_H: i32 = 30;
const SUBTITLE_H: i32 = 16;
const COLUMNS: i32 = 2;

pub struct Group {
    pub key: String,
    pub name: String,
    pub subtitle: String,
    pub folded: bool,
}

pub struct Item {
    /// Index into the library.
    pub entry: usize,
    pub label: String,
    /// Index into `groups`; items come in the order of their groups.
    pub group: usize,
}

/// What lies under a point of the list.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    Item(usize),
    /// The header of a group (index into `groups`).
    Header(usize),
    Empty,
}

#[derive(Default)]
pub struct Grid {
    pub groups: Vec<Group>,
    pub items: Vec<Item>,
    /// Item numbers framed: the picked wallpaper, or every one of the playlist.
    pub marked: Vec<usize>,
    /// Tick boxes (a playlist is being put together).
    pub boxes: bool,
    pub focus: Option<usize>,
    /// The group header a dragged picture would be dropped on.
    pub lit: Option<usize>,
    scroll: i32,
    /// Pointer offset in the scroll bar's thumb while it is dragged.
    grab: Option<i32>,
}

impl Grid {
    /// The rows from top to bottom, unscrolled: group headers with their top, items with their cell.
    fn layout(&self, width: i32) -> (Vec<(usize, Rect)>, Vec<(usize, Rect)>, i32) {
        let cell_w = (width - SCROLL_W - 2) / COLUMNS;
        let (mut headers, mut cells, mut y) = (Vec::new(), Vec::new(), 0);
        for (g, group) in self.groups.iter().enumerate() {
            let h = HEADER_H + if group.subtitle.is_empty() { 0 } else { SUBTITLE_H };
            headers.push((g, Rect::new(0, y, width - SCROLL_W - 2, h)));
            y += h;
            if group.folded {
                continue;
            }
            let mut n = 0;
            for (i, _) in self.items.iter().enumerate().filter(|(_, it)| it.group == g) {
                cells.push((i, Rect::new((n % COLUMNS) * cell_w, y + (n / COLUMNS) * CELL_H, cell_w, CELL_H)));
                n += 1;
            }
            y += (n + COLUMNS - 1) / COLUMNS * CELL_H;
        }
        (headers, cells, y)
    }

    fn view(r: Rect) -> Rect {
        r.inset(1)
    }

    fn bar(r: Rect) -> Rect {
        let v = Self::view(r);
        Rect::new(v.right() - SCROLL_W, v.y, SCROLL_W, v.h)
    }

    fn max_scroll(&self, r: Rect) -> i32 {
        (self.layout(r.w - 2).2 - (r.h - 2)).max(0)
    }

    pub fn scroll_by(&mut self, r: Rect, by: i32) {
        self.scroll = (self.scroll + by).clamp(0, self.max_scroll(r));
    }

    /// Scroll so that item `i` can be seen.
    pub fn reveal(&mut self, r: Rect, i: usize) {
        let Some((_, cell)) = self.layout(r.w - 2).1.into_iter().find(|c| c.0 == i) else { return };
        let page = r.h - 2;
        // With the first picture of a group its header comes into view too.
        let above = if cell.y <= HEADER_H + SUBTITLE_H { cell.y } else { 0 };
        if cell.y - above < self.scroll {
            self.scroll = cell.y - above;
        } else if cell.bottom() > self.scroll + page {
            self.scroll = cell.bottom() - page;
        }
        self.scroll = self.scroll.clamp(0, self.max_scroll(r));
    }

    pub fn hit(&self, r: Rect, x: i32, y: i32) -> Hit {
        let v = Self::view(r);
        let (headers, cells, _) = self.layout(r.w - 2);
        let (x, y) = (x - v.x, y - v.y + self.scroll);
        if let Some(&(g, _)) = headers.iter().find(|(_, h)| h.contains(x, y)) {
            return Hit::Header(g);
        }
        cells.iter().find(|(_, c)| c.contains(x, y)).map_or(Hit::Empty, |c| Hit::Item(c.0))
    }

    /// Where item `i` is in the window.
    pub fn cell(&self, r: Rect, i: usize) -> Option<Rect> {
        let v = Self::view(r);
        self.layout(r.w - 2).1.into_iter().find(|c| c.0 == i).map(|c| c.1.offset(v.x, v.y - self.scroll))
    }

    /// A click at `x`, `y`: folds a group, moves the scroll bar or names the picture hit.
    pub fn press(&mut self, r: Rect, x: i32, y: i32) -> Option<usize> {
        let v = Self::view(r);
        let bar = Self::bar(r);
        let total = self.layout(r.w - 2).2;
        if bar.contains(x, y) && total > v.h {
            let thumb = thumb_rect(bar, self.scroll, v.h, total);
            if thumb.contains(x, y) {
                self.grab = Some(y - thumb.y);
            } else {
                self.scroll_by(r, if y < thumb.y { -v.h } else { v.h });
            }
            return None;
        }
        match self.hit(r, x, y) {
            Hit::Header(g) => {
                self.groups[g].folded = !self.groups[g].folded;
                self.scroll = self.scroll.min(self.max_scroll(r));
                None
            }
            Hit::Item(i) => {
                self.focus = Some(i);
                Some(i)
            }
            Hit::Empty => None,
        }
    }

    pub fn drag(&mut self, r: Rect, y: i32) -> bool {
        let Some(grab) = self.grab else { return false };
        let (v, total) = (Self::view(r), self.layout(r.w - 2).2);
        let thumb = thumb_rect(Self::bar(r), self.scroll, v.h, total);
        let room = (v.h - thumb.h).max(1);
        self.scroll = ((y - grab - v.y) * (total - v.h) / room).clamp(0, (total - v.h).max(0));
        true
    }

    pub fn release(&mut self) {
        self.grab = None;
    }

    /// Arrow keys move through the pictures; returns the one to choose.
    pub fn key(&mut self, r: Rect, key: Key) -> Option<usize> {
        let cells = self.layout(r.w - 2).1;
        let order: Vec<usize> = cells.iter().map(|c| c.0).collect();
        let at = self.focus.and_then(|f| order.iter().position(|&i| i == f));
        if key == Key::Char(' ') {
            // The space bar ticks in a playlist.
            return at.filter(|_| self.boxes).map(|a| order[a]);
        }
        let step = match key {
            Key::Left => -1,
            Key::Right => 1,
            Key::Up => -COLUMNS,
            Key::Down => COLUMNS,
            Key::Home => -(order.len() as i32),
            Key::End => order.len() as i32,
            Key::PageUp => -2 * COLUMNS,
            Key::PageDown => 2 * COLUMNS,
            _ => return None,
        };
        if order.is_empty() {
            return None;
        }
        let next = order[at.map_or(0, |a| (a as i32 + step).clamp(0, order.len() as i32 - 1) as usize)];
        self.focus = Some(next);
        self.reveal(r, next);
        // In a playlist the arrows only move; the choice follows them otherwise.
        (!self.boxes).then_some(next)
    }

    pub fn paint(&self, p: &mut Painter, r: Rect, thumbs: &[Option<Vec<u8>>], focus: bool) {
        let pal = p.pal;
        p.boxed(r, pal.window, pal.view_border);
        let v = Self::view(r);
        let (headers, cells, total) = self.layout(r.w - 2);
        let scroll = self.scroll.clamp(0, (total - v.h).max(0));
        p.clipped(v, |p| {
            for (g, h) in headers {
                let h = h.offset(v.x, v.y - scroll);
                if h.bottom() < v.y || h.y > v.bottom() {
                    continue;
                }
                let group = &self.groups[g];
                if self.lit == Some(g) {
                    p.frame(h.inset(1), pal.highlight, 2);
                }
                let count = self.items.iter().filter(|i| i.group == g).count();
                let title = p.ellipsis(&format!("{} ({count})", group.name), h.w - 50, Font::Normal);
                p.string(h.x + 8, h.y + 9, &title, pal.group_text, Font::Normal);
                let from = h.x + 16 + p.width(&title, Font::Normal);
                p.fill(Rect::new(from, h.y + 17, (h.right() - 28 - from).max(0), 1), pal.group_line);
                p.chevron(h.right() - 14, h.y + 17, !group.folded, pal.group_text);
                if !group.subtitle.is_empty() {
                    let sub = p.ellipsis(&group.subtitle, h.w - 16, Font::Normal);
                    p.string(h.x + 8, h.y + 27, &sub, pal.gray, Font::Normal);
                }
            }
            for (i, c) in cells {
                let c = c.offset(v.x, v.y - scroll);
                if c.bottom() < v.y || c.y > v.bottom() {
                    continue;
                }
                let item = &self.items[i];
                let marked = self.marked.contains(&i);
                let pic = Rect::new(c.x + (c.w - TW as i32) / 2, c.y + 6, TW as i32, TH as i32);
                match thumbs.get(item.entry).and_then(|t| t.as_deref()) {
                    Some(bgra) => {
                        let d = p.dev(pic);
                        p.canvas.picture(d, bgra, TW as i32, TH as i32, None);
                    }
                    None => p.fill(pic, 0x282828),
                }
                if self.boxes {
                    let b = Rect::new(pic.x - 18, pic.y + pic.h / 2 - 7, 14, 14);
                    p.boxed(b, pal.check_box, pal.check_border);
                    if marked {
                        let (x, y) = (b.x as f32, b.y as f32);
                        p.line((x + 3.0, y + 7.0), (x + 5.8, y + 10.0), 1.5, pal.check_mark);
                        p.line((x + 5.8, y + 10.0), (x + 11.0, y + 4.0), 1.5, pal.check_mark);
                    }
                }
                // Up to two lines of text.
                let max = c.w - 24;
                let mut lines = p.wrap(&item.label, max, Font::Normal);
                if lines.len() > 2 {
                    let rest = lines.split_off(1).join(" ");
                    lines.push(p.ellipsis(&rest, max, Font::Normal));
                }
                for (n, line) in lines.iter().enumerate() {
                    let w = p.width(line, Font::Normal);
                    p.string(c.x + (c.w - w) / 2, pic.bottom() + 4 + n as i32 * 15, line, pal.text, Font::Normal);
                }
                if marked {
                    p.frame(c.inset(1), pal.highlight, 4);
                }
                if focus && self.focus == Some(i) {
                    let d = p.dev(c.inset(6));
                    p.canvas.dotted(d, pal.text);
                }
            }
        });
        p.scrollbar(Self::bar(r), scroll, v.h, total);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_fold_and_keys_walk_the_pictures() {
        let group = |n: &str| Group { key: n.into(), name: n.into(), subtitle: String::new(), folded: false };
        let item = |entry, group| Item { entry, label: String::new(), group };
        let mut g = Grid { groups: vec![group("a"), group("b")], items: vec![item(0, 0), item(1, 0), item(2, 0), item(3, 1)], ..Grid::default() };
        let r = Rect::new(0, 0, 470, 332);
        assert_eq!(g.press(r, 20, 40), Some(0));
        assert_eq!(g.press(r, 300, 40), Some(1));
        assert_eq!(g.key(r, Key::Left), Some(0));
        assert_eq!(g.key(r, Key::Down), Some(2));
        assert_eq!(g.press(r, 20, 5), None);
        assert!(g.groups[0].folded);
        assert_eq!(g.layout(468).1.len(), 1);
        assert_eq!(g.press(r, 20, 5), None);
        g.reveal(r, 3);
        assert!(g.scroll > 0);
    }
}
