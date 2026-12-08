//! A small software canvas for the settings window: 0x00RRGGBB pixels (the layout of a depth 24
//! X image), rectangles, anti-aliased lines, glyph masks and pictures.

/// A rectangle in device pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }

    pub fn right(self) -> i32 {
        self.x + self.w
    }

    pub fn bottom(self) -> i32 {
        self.y + self.h
    }

    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    /// Shrunk by `n` on every side (grown for a negative `n`).
    pub fn inset(self, n: i32) -> Rect {
        Rect::new(self.x + n, self.y + n, (self.w - 2 * n).max(0), (self.h - 2 * n).max(0))
    }

    pub fn offset(self, dx: i32, dy: i32) -> Rect {
        Rect::new(self.x + dx, self.y + dy, self.w, self.h)
    }

    pub fn intersect(self, o: Rect) -> Rect {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        Rect::new(x, y, (self.right().min(o.right()) - x).max(0), (self.bottom().min(o.bottom()) - y).max(0))
    }

    pub fn is_empty(self) -> bool {
        self.w <= 0 || self.h <= 0
    }
}

/// `src` over `dst` with coverage `a` (0..=255).
#[inline]
pub fn mix(dst: u32, src: u32, a: u32) -> u32 {
    if a >= 255 {
        return src;
    }
    let ia = 255 - a;
    let rb = (src & 0xFF00FF) * a + (dst & 0xFF00FF) * ia + 0x800080;
    let rb = ((rb + ((rb >> 8) & 0xFF00FF)) >> 8) & 0xFF00FF;
    let g = (src & 0x00FF00) * a + (dst & 0x00FF00) * ia + 0x008000;
    let g = ((g + ((g >> 8) & 0x00FF00)) >> 8) & 0x00FF00;
    rb | g
}

pub struct Canvas {
    pub w: i32,
    pub px: Vec<u32>,
    clip: Rect,
}

impl Canvas {
    pub fn new(w: i32, h: i32) -> Canvas {
        let (w, h) = (w.max(1), h.max(1));
        Canvas { w, px: vec![0; (w * h) as usize], clip: Rect::new(0, 0, w, h) }
    }

    /// Draw only inside `r` (and the current clip) while `f` runs.
    pub fn clipped(&mut self, r: Rect, f: impl FnOnce(&mut Canvas)) {
        let old = self.clip;
        self.clip = old.intersect(r);
        if !self.clip.is_empty() {
            f(self);
        }
        self.clip = old;
    }

    pub fn fill(&mut self, r: Rect, color: u32) {
        let r = r.intersect(self.clip);
        if r.is_empty() {
            return;
        }
        for y in r.y..r.bottom() {
            let at = (y * self.w + r.x) as usize;
            self.px[at..at + r.w as usize].fill(color);
        }
    }

    /// A border of `t` pixels inside `r`.
    pub fn frame(&mut self, r: Rect, color: u32, t: i32) {
        self.fill(Rect::new(r.x, r.y, r.w, t), color);
        self.fill(Rect::new(r.x, r.bottom() - t, r.w, t), color);
        self.fill(Rect::new(r.x, r.y, t, r.h), color);
        self.fill(Rect::new(r.right() - t, r.y, t, r.h), color);
    }

    /// The dotted focus rectangle of Windows.
    pub fn dotted(&mut self, r: Rect, color: u32) {
        for x in r.x..r.right() {
            if (x - r.x) % 2 == 0 {
                self.blend(x, r.y, color, 255);
                self.blend(x, r.bottom() - 1, color, 255);
            }
        }
        for y in r.y..r.bottom() {
            if (y - r.y) % 2 == 0 {
                self.blend(r.x, y, color, 255);
                self.blend(r.right() - 1, y, color, 255);
            }
        }
    }

    #[inline]
    pub fn blend(&mut self, x: i32, y: i32, color: u32, a: u32) {
        if a == 0 || !self.clip.contains(x, y) {
            return;
        }
        let p = &mut self.px[(y * self.w + x) as usize];
        *p = mix(*p, color, a);
    }

    /// A straight anti-aliased stroke of width `width` between two points.
    pub fn line(&mut self, a: (f32, f32), b: (f32, f32), width: f32, color: u32) {
        let half = width / 2.0;
        let x0 = (a.0.min(b.0) - half - 1.0).floor() as i32;
        let x1 = (a.0.max(b.0) + half + 1.0).ceil() as i32;
        let y0 = (a.1.min(b.1) - half - 1.0).floor() as i32;
        let y1 = (a.1.max(b.1) + half + 1.0).ceil() as i32;
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len2 = (dx * dx + dy * dy).max(1e-6);
        for y in y0..y1 {
            for x in x0..x1 {
                let (px, py) = (x as f32 + 0.5 - a.0, y as f32 + 0.5 - a.1);
                let t = ((px * dx + py * dy) / len2).clamp(0.0, 1.0);
                let d = (px - t * dx).hypot(py - t * dy);
                let cover = (half + 0.5 - d).clamp(0.0, 1.0);
                self.blend(x, y, color, (cover * 255.0) as u32);
            }
        }
    }

    /// A coverage mask (a glyph) with its top left corner at `x`, `y`.
    pub fn mask(&mut self, x: i32, y: i32, w: i32, h: i32, data: &[u8], color: u32) {
        let r = Rect::new(x, y, w, h).intersect(self.clip);
        for py in r.y..r.bottom() {
            let row = ((py - y) * w) as usize;
            for px in r.x..r.right() {
                let a = u32::from(data[row + (px - x) as usize]);
                if a > 0 {
                    let p = &mut self.px[(py * self.w + px) as usize];
                    *p = mix(*p, color, a);
                }
            }
        }
    }

    /// A premultiplied BGRA picture of `sw` x `sh` pixels, scaled into `dst`. `tint` blends a
    /// colour over the opaque parts (the selection of a list view).
    pub fn picture(&mut self, dst: Rect, src: &[u8], sw: i32, sh: i32, tint: Option<(u32, u32)>) {
        if sw <= 0 || sh <= 0 || src.len() < (sw * sh * 4) as usize || dst.is_empty() {
            return;
        }
        let r = dst.intersect(self.clip);
        for y in r.y..r.bottom() {
            let sy = (y - dst.y) * sh / dst.h;
            for x in r.x..r.right() {
                let sx = (x - dst.x) * sw / dst.w;
                let i = ((sy * sw + sx) * 4) as usize;
                let (b, g, red, a) = (u32::from(src[i]), u32::from(src[i + 1]), u32::from(src[i + 2]), u32::from(src[i + 3]));
                let p = &mut self.px[(y * self.w + x) as usize];
                let ia = 255 - a;
                let ch = |s: u32, d: u32| (s + (d * ia + 127) / 255).min(255);
                let mut out = ch(red, (*p >> 16) & 255) << 16 | ch(g, (*p >> 8) & 255) << 8 | ch(b, *p & 255);
                if let Some((color, strength)) = tint {
                    out = mix(out, color, strength * a / 255);
                }
                *p = out;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixing_reaches_both_ends() {
        assert_eq!(mix(0x000000, 0xFFFFFF, 0), 0x000000);
        assert_eq!(mix(0x000000, 0xFFFFFF, 255), 0xFFFFFF);
        assert_eq!(mix(0x000000, 0xFFFFFF, 128), 0x808080);
        assert_eq!(mix(0x102030, 0x102030, 77), 0x102030);
    }

    #[test]
    fn drawing_stays_inside_the_canvas_and_the_clip() {
        let mut c = Canvas::new(10, 10);
        c.fill(Rect::new(-5, -5, 100, 100), 1);
        assert!(c.px.iter().all(|&p| p == 1));
        c.clipped(Rect::new(2, 2, 3, 3), |c| {
            c.fill(Rect::new(0, 0, 10, 10), 2);
            c.line((0.0, 0.0), (20.0, 20.0), 3.0, 2);
        });
        assert_eq!(c.px.iter().filter(|&&p| p == 2).count(), 9);
        // A picture half outside and a premultiplied half transparent pixel.
        c.fill(Rect::new(0, 0, 10, 10), 0x202020);
        c.picture(Rect::new(9, 9, 2, 2), &[40, 40, 40, 40], 1, 1, None);
        assert_eq!(c.px[99], 0x434343);
    }
}
