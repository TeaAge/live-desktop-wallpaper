//! Retained cut-paper shapes. Project before rasterizing, including tiny
//! details such as glazing bars. All shapes keep their world-space contours.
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
    /// The hands of the attic clock, the town's clock tower and the observatory's dome clock,
    /// at the local time.
    Hands,
    TowerHands,
    DomeHands,
    Glass,
    Local,
    Lamplight,
}

#[derive(Clone, Copy)]
pub(super) enum Shape {
    Rect,
    Oval(Color),
    Dome(Color),
    Arch(f32),
    Glow,
    Gradient(Color),
    Poly([Point; 4]),
    Motion(Moving),
    Interior,
}

pub(super) struct Mark {
    pub shape: Shape,
    pub bounds: [f32; 4],
    pub color: Color,
    pub alpha: f32,
    pub detail: f32,
}

impl Mark {
    pub fn covers(&self, view: View, clip: Clip) -> bool {
        if self.alpha < 1. || self.detail * 2. > view.zoom as f32 || !matches!(self.shape, Shape::Rect | Shape::Gradient(_)) {
            return false;
        }
        // The entire pixel footprint must be opaque, including the edge feather.
        let [l, t, r, b] = self.bounds;
        let s = view.scale;
        l as f64 * s + view.left <= clip.x as f64 - 0.1
            && t as f64 * s + view.top <= clip.y as f64 - 0.1
            && r as f64 * s + view.left >= clip.r as f64 + 0.1
            && b as f64 * s + view.top >= clip.b as f64 + 0.1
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
        self.add(Shape::Oval(c), [x - w, y - h, x + w, y + h], c, a);
    }
    pub fn shaded_oval(&mut self, x: f32, y: f32, w: f32, h: f32, top: Color, bottom: Color) {
        self.add(Shape::Oval(bottom), [x - w, y - h, x + w, y + h], top, 1.);
    }
    /// Upper half of an ellipse. The baseline stays flat at y.
    pub fn dome(&mut self, x: f32, y: f32, w: f32, h: f32, top: Color, bottom: Color) {
        self.add(Shape::Dome(bottom), [x - w, y - h, x + w, y], top, 1.);
    }
    /// A hollow upper half-ellipse with a narrow rim.
    pub fn arch(&mut self, x: f32, y: f32, w: f32, h: f32, width: f32, c: Color) {
        let (rx, ry) = (w + width * 0.5, h + width * 0.5);
        self.add(Shape::Arch(width), [x - rx, y - ry, x + rx, y], c, 1.);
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
