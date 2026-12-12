//! Retained cut-paper shapes. Project before rasterizing, including tiny
//! details such as glazing bars. Span ends carry fractional pixel coverage.
use super::camera::View;

pub(super) type Color = u32;
pub(super) type Point = (f32, f32);
pub(super) const INK: Color = 0x101725;
pub(super) const GOLD: Color = 0xe5a45c;
pub(super) const LIGHT: Color = 0xffe0a6;

#[inline]
pub(super) fn blend(a: Color, b: Color, t: u32) -> Color {
    let rb = ((a & 0xff00ff) * (256 - t) + (b & 0xff00ff) * t) & 0xff00ff00;
    let g = ((a & 0xff00) * (256 - t) + (b & 0xff00) * t) & 0xff0000;
    (rb | g) >> 8
}

#[derive(Clone, Copy)]
pub(super) enum Moving {
    Weather,
    Cat,
    Traffic,
    Water,
    Clock,
    Hands,
    Glass,
}

#[derive(Clone, Copy)]
pub(super) enum Shape {
    Rect,
    Oval,
    Glow,
    Gradient(Color),
    Poly([Point; 4]),
    Motion(Moving),
    Interior,
}

pub(super) struct Mark {
    pub shape: Shape,
    bounds: [f32; 4],
    color: Color,
    alpha: f32,
    detail: f32,
}

impl Mark {
    pub fn covers(&self, view: View, clip: Clip) -> bool {
        if self.alpha < 1. || self.detail * 2. > view.scale as f32 || !matches!(self.shape, Shape::Rect | Shape::Gradient(_)) {
            return false;
        }
        let [l, t, r, b] = self.bounds;
        let s = view.scale;
        l as f64 * s + view.left <= clip.x as f64
            && t as f64 * s + view.top <= clip.y as f64
            && r as f64 * s + view.left >= clip.r as f64
            && b as f64 * s + view.top >= clip.b as f64
    }
}

#[derive(Default)]
pub(super) struct Art {
    pub marks: Vec<Mark>,
    pub covers: Vec<usize>,
    pub detail: f32,
}

impl Art {
    fn add(&mut self, shape: Shape, bounds: [f32; 4], color: Color, alpha: f32) {
        // Suppress sub-pixel flecks in the distant room. Ramp back to
        // analytic coverage while the smaller dimension is still tiny.
        let mut detail = self.detail;
        if !matches!(shape, Shape::Interior | Shape::Motion(_)) {
            let size = (bounds[2] - bounds[0]).min(bounds[3] - bounds[1]);
            if size <= 0. {
                return;
            }
            detail = detail.max(0.055 / size);
        }
        if alpha == 1. && matches!(shape, Shape::Rect | Shape::Gradient(_)) && bounds[2] - bounds[0] >= 16. && bounds[3] - bounds[1] >= 9. {
            self.covers.push(self.marks.len());
        }
        self.marks.push(Mark { shape, bounds, color, alpha, detail });
    }
    pub fn motion(&mut self, m: Moving) {
        self.add(Shape::Motion(m), [0.; 4], 0, 0.);
    }
    pub fn interior(&mut self) {
        self.add(Shape::Interior, [0.; 4], 0, 0.);
    }
    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: Color) {
        self.tint(x, y, w, h, c, 1.);
    }
    pub fn tint(&mut self, x: f32, y: f32, w: f32, h: f32, c: Color, a: f32) {
        self.add(Shape::Rect, [x, y, x + w, y + h], c, a);
    }
    pub fn grad(&mut self, x: f32, y: f32, w: f32, h: f32, c: Color, d: Color) {
        self.add(Shape::Gradient(d), [x, y, x + w, y + h], c, 1.);
    }
    pub fn oval(&mut self, x: f32, y: f32, w: f32, h: f32, c: Color) {
        self.ellipse(x, y, w, h, c, 1.);
    }
    pub fn ellipse(&mut self, x: f32, y: f32, w: f32, h: f32, c: Color, a: f32) {
        self.add(Shape::Oval, [x - w, y - h, x + w, y + h], c, a);
    }
    pub fn glow(&mut self, x: f32, y: f32, w: f32, h: f32, c: Color, a: f32) {
        self.add(Shape::Glow, [x - w, y - h, x + w, y + h], c, a);
    }
    pub fn tri(&mut self, p: Point, q: Point, r: Point, c: Color) {
        self.poly([p, q, r, r], c);
    }
    pub fn poly(&mut self, p: [Point; 4], c: Color) {
        self.veil(p, c, 1.);
    }
    pub fn veil(&mut self, p: [Point; 4], c: Color, a: f32) {
        let (mut x, mut y) = p[0];
        let (mut r, mut b) = (x, y);
        for &(u, v) in &p[1..] {
            x = x.min(u);
            y = y.min(v);
            r = r.max(u);
            b = b.max(v);
        }
        self.add(Shape::Poly(p), [x, y, r, b], c, a);
    }
    pub fn line(&mut self, p: Point, q: Point, width: f32, c: Color) {
        self.stroke(p, q, width, c, 1.);
    }
    pub fn stroke(&mut self, (x, y): Point, (u, v): Point, width: f32, c: Color, a: f32) {
        let d = width * 0.5 / ((u - x) * (u - x) + (v - y) * (v - y)).sqrt().max(0.00001);
        let (dx, dy) = ((v - y) * d, (x - u) * d);
        self.veil([(x - dx, y - dy), (x + dx, y + dy), (u + dx, v + dy), (u - dx, v - dy)], c, a);
    }
}

#[derive(Clone, Copy)]
pub(super) struct Clip {
    pub x: usize,
    pub y: usize,
    pub r: usize,
    pub b: usize,
}

#[derive(Default)]
pub(super) struct Canvas {
    pub w: usize,
    pub h: usize,
    pub px: Vec<[u8; 4]>,
}

fn rgba(c: u32) -> u32 {
    (c.swap_bytes() >> 8) | 0xff000000
}

#[inline(always)]
fn over(p: &mut [u8; 4], c: u32, a: u32) {
    *p = (blend(u32::from_le_bytes(*p), c, a) | 0xff000000).to_le_bytes();
}

#[inline]
fn span(row: &mut [[u8; 4]], x: f32, r: f32, c: u32, a: f32) {
    if r <= x || a < 0.004 {
        return;
    }
    let i = x as usize;
    let j = r as usize;
    if i == j {
        over(&mut row[i], c, ((r - x) * a * 256.) as u32);
        return;
    }
    let from = if x > i as f32 {
        over(&mut row[i], c, ((i as f32 + 1. - x) * a * 256.) as u32);
        i + 1
    } else {
        i
    };
    if r > j as f32 {
        over(&mut row[j], c, ((r - j as f32) * a * 256.) as u32);
    }
    if a >= 1. {
        row[from..j].fill(c.to_le_bytes());
    } else {
        let alpha = (a * 256.) as u32;
        for p in &mut row[from..j] {
            over(p, c, alpha);
        }
    }
}

impl Canvas {
    pub fn resize(&mut self, w: usize, h: usize) {
        self.w = w;
        self.h = h;
        self.px.resize(w * h, [0; 4]);
    }

    pub fn draw(&mut self, m: &Mark, view: View, clip: Clip) {
        let s = view.scale as f32;
        if s <= m.detail {
            return;
        }
        let opacity = if m.detail > 0. { m.alpha * (s / m.detail - 1.).clamp(0., 1.) } else { m.alpha };
        if opacity < 0.004 {
            return;
        }
        let (tx, ty) = (view.left as f32, view.top as f32);
        let [l, t, r, b] = m.bounds;
        let (x, y, u, v) = (l * s + tx, t * s + ty, r * s + tx, b * s + ty);
        let (left, right) = (x.max(clip.x as f32), u.min(clip.r as f32));
        let (top, bottom) = (y.max(clip.y as f32), v.min(clip.b as f32));
        if left >= right || top >= bottom {
            return;
        }
        let c = rgba(m.color);
        let mut edges = [(0., 0., 0., 0.); 4];
        if let Shape::Poly(p) = m.shape {
            for i in 0..4 {
                let (x1, y1) = p[i];
                let (x2, y2) = p[(i + 1) & 3];
                let slope = if y1 == y2 { 0. } else { (x2 - x1) / (y2 - y1) };
                edges[i] = (y1.min(y2) * s + ty, y1.max(y2) * s + ty, x1 * s + tx + (y1.min(y2) - y1) * s * slope, slope);
            }
        }
        let (cx, cy) = ((x + u) * 0.5, (y + v) * 0.5);
        let (rx, ry) = ((u - x) * 0.5, (v - y) * 0.5);
        for j in top as usize..bottom.ceil() as usize {
            let jy = j as f32;
            let (low, high) = (jy.max(top), (jy + 1.).min(bottom));
            let mid = (low + high) * 0.5;
            let a = opacity * (high - low);
            let row = &mut self.px[j * self.w..(j + 1) * self.w];
            match m.shape {
                Shape::Rect => span(row, left, right, c, a),
                Shape::Gradient(d) => span(row, left, right, rgba(blend(m.color, d, ((mid - y) / (v - y) * 256.) as u32)), a),
                Shape::Poly(_) => {
                    let (mut start, mut end) = (right, left);
                    for &(y1, y2, x1, slope) in &edges {
                        if mid >= y1 && mid < y2 {
                            let at = x1 + (mid - y1) * slope;
                            start = start.min(at);
                            end = end.max(at);
                        }
                    }
                    span(row, start.max(left), end.min(right), c, a);
                }
                Shape::Oval | Shape::Glow => {
                    let dy = (mid - cy) / ry;
                    let h = (1. - dy * dy).max(0.);
                    let reach = rx * h.sqrt();
                    let (start, end) = ((cx - reach).max(left), (cx + reach).min(right));
                    if end <= start {
                        continue;
                    }
                    if matches!(m.shape, Shape::Oval) {
                        span(row, start, end, c, a);
                    } else {
                        let inv = 1. / rx;
                        let i = start as usize;
                        // Round the alpha in the low bits of an f32 to keep the
                        // inner loop vectorizable, without a saturating cast.
                        let offset = i as f32 + 0.5 - cx;
                        let intensity = a * 256.;
                        for (k, p) in row[i..end.ceil() as usize].iter_mut().enumerate() {
                            let dx = (k as i32 as f32 + offset) * inv;
                            let f = (h - dx * dx).max(0.);
                            const BIAS: f32 = (1 << 23) as f32;
                            let alpha = (f * f * intensity + BIAS).to_bits() - BIAS.to_bits();
                            over(p, c, alpha);
                        }
                    }
                }
                _ => unreachable!(),
            }
        }
    }
}
