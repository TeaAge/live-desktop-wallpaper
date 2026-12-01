//! Turns the simulation plus a style into colored triangles.
//!
//! Pure Rust without any graphics API, so every GPU frontend (OpenGL here, later Metal,
//! Direct3D, wgpu, ...) only has to upload the vertices and draw them. It implements the same
//! style features as the browser view (`web/app.js`), with two differences that only make it
//! smoother: alphas are exact instead of bucketed, and antialiasing comes from 1-pixel
//! feathered edges, so no multisampling is needed.
//!
//! Colors are stored premultiplied, which makes the edge feathering exact and allows one
//! blend function per composite mode:
//! normal `(ONE, ONE_MINUS_SRC_ALPHA)`, additive `(ONE, ONE)`,
//! multiply `(DST_COLOR, ONE_MINUS_SRC_ALPHA)`.

use std::f64::consts::{PI, TAU};

use windmill_core::style::hue;
use windmill_core::{Blend, Grid, PointShape, Rgba, Style, Windmill};

/// One vertex: position in logical pixels, texture coordinate, premultiplied RGBA.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Vertex {
    pub x: f32,
    pub y: f32,
    pub u: f32,
    pub v: f32,
    pub rgba: [u8; 4],
}

/// How a mesh is composited onto what is already drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Composite {
    Normal,
    Additive,
    Multiply,
}

impl Composite {
    fn of(blend: Blend) -> Self {
        match blend {
            Blend::Additive => Self::Additive,
            Blend::Normal => Self::Normal,
            Blend::Multiply => Self::Multiply,
        }
    }
}

/// Straight (not premultiplied) color, 0..1.
pub type Color = [f32; 4];

const CLEAR: [u8; 4] = [0, 0, 0, 0];

fn clamp01(v: f32) -> f32 {
    if v.is_nan() {
        0.0
    } else {
        v.clamp(0.0, 1.0)
    }
}

/// Straight color to premultiplied bytes.
pub fn premul(c: Color) -> [u8; 4] {
    let a = clamp01(c[3]);
    let ch = |v: f32| (clamp01(v) * a * 255.0 + 0.5) as u8;
    [ch(c[0]), ch(c[1]), ch(c[2]), (a * 255.0 + 0.5) as u8]
}

fn rgba(c: Rgba, alpha_mul: f32) -> Color {
    [c.r, c.g, c.b, c.a * alpha_mul]
}

fn hsl(h_deg: f32, s: f32, l: f32, a: f32) -> Color {
    let h = h_deg.rem_euclid(360.0) / 60.0;
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    [r + m, g + m, b + m, a]
}

/// Orientation of a line (period π) mapped to 0..1, continuous.
fn orient(angle: f64) -> f32 {
    (0.5 - 0.5 * (2.0 * angle).cos()) as f32
}

/// A triangle list plus a few antialiased primitives.
pub struct Mesh {
    pub verts: Vec<Vertex>,
    /// Size of one device pixel in logical units (edge feather width).
    px: f32,
    circles: Vec<Vec<(f32, f32)>>,
}

impl Mesh {
    pub fn new() -> Self {
        Self { verts: Vec::new(), px: 1.0, circles: Vec::new() }
    }

    pub fn clear(&mut self) {
        self.verts.clear();
    }

    fn set_px(&mut self, px: f32) {
        self.px = px;
    }

    #[inline]
    fn v(&mut self, x: f32, y: f32, c: [u8; 4]) {
        self.verts.push(Vertex { x, y, u: 0.5, v: 0.5, rgba: c });
    }

    #[inline]
    fn tri(&mut self, a: (f32, f32), b: (f32, f32), c: (f32, f32), col: [u8; 4]) {
        self.v(a.0, a.1, col);
        self.v(b.0, b.1, col);
        self.v(c.0, c.1, col);
    }

    /// Quad strip piece between the edge `a0 -> a1` (color `ca`) and `b0 -> b1` (color `cb`).
    #[inline]
    fn band(&mut self, a0: (f32, f32), a1: (f32, f32), b0: (f32, f32), b1: (f32, f32), ca: [u8; 4], cb: [u8; 4]) {
        self.v(a0.0, a0.1, ca);
        self.v(a1.0, a1.1, ca);
        self.v(b1.0, b1.1, cb);
        self.v(a0.0, a0.1, ca);
        self.v(b1.0, b1.1, cb);
        self.v(b0.0, b0.1, cb);
    }

    /// Axis-aligned rectangle without antialiasing, with a vertical color gradient.
    pub fn rect(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, top: Color, bottom: Color) {
        let (t, b) = (premul(top), premul(bottom));
        self.band((x0, y0), (x1, y0), (x0, y1), (x1, y1), t, b);
    }

    /// Textured quad covering the whole texture (uv 0..1).
    pub fn sprite(&mut self, cx: f32, cy: f32, half: f32, c: Color) {
        let col = premul(c);
        let (x0, y0, x1, y1) = (cx - half, cy - half, cx + half, cy + half);
        let mut q = |x: f32, y: f32, u: f32, v: f32| self.verts.push(Vertex { x, y, u, v, rgba: col });
        q(x0, y0, 0.0, 0.0);
        q(x1, y0, 1.0, 0.0);
        q(x1, y1, 1.0, 1.0);
        q(x0, y0, 0.0, 0.0);
        q(x1, y1, 1.0, 1.0);
        q(x0, y1, 0.0, 1.0);
    }

    /// Width and alpha after the sub-pixel rule: lines thinner than a pixel are drawn one
    /// pixel wide and proportionally fainter (what canvas does, too).
    fn thin(&self, width: f32, alpha: f32) -> (f32, f32) {
        if width < self.px {
            (self.px, alpha * width.max(0.0) / self.px)
        } else {
            (width, alpha)
        }
    }

    /// Antialiased line segment (butt ends).
    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, c: Color) {
        let (dx, dy) = (x1 - x0, y1 - y0);
        let len = (dx * dx + dy * dy).sqrt();
        if len < 1e-6 || c[3] <= 0.0 {
            return;
        }
        let (w, a) = self.thin(width, c[3]);
        if a < 0.002 {
            return;
        }
        let solid = premul([c[0], c[1], c[2], a]);
        let (nx, ny) = (-dy / len, dx / len);
        let inner = (w - self.px) * 0.5;
        let outer = inner + self.px;
        let off = |o: f32| ((x0 + nx * o, y0 + ny * o), (x1 + nx * o, y1 + ny * o));
        let (o0, o1) = (off(-outer), off(-inner));
        let (i0, i1) = (off(inner), off(outer));
        self.band(o0.0, o0.1, o1.0, o1.1, CLEAR, solid);
        if inner > 0.0 {
            self.band(o1.0, o1.1, i0.0, i0.1, solid, solid);
        }
        self.band(i0.0, i0.1, i1.0, i1.1, solid, CLEAR);
    }

    /// Borrow the cached unit circle with `n` segments (`n + 1` points, closed). Give it back
    /// with [`Mesh::return_circle`].
    fn take_circle(&mut self, n: usize) -> Vec<(f32, f32)> {
        if self.circles.len() <= n {
            self.circles.resize(n + 1, Vec::new());
        }
        if self.circles[n].is_empty() {
            self.circles[n] = (0..=n)
                .map(|i| {
                    let a = TAU * i as f64 / n as f64;
                    (a.cos() as f32, a.sin() as f32)
                })
                .collect();
        }
        std::mem::take(&mut self.circles[n])
    }

    fn return_circle(&mut self, n: usize, table: Vec<(f32, f32)>) {
        self.circles[n] = table;
    }

    fn segments(&self, r: f32) -> usize {
        ((r / self.px).ceil() as usize + 8).clamp(12, 160)
    }

    /// Concentric rings from `profile` (radius, color) pairs, inner to outer.
    fn rings(&mut self, cx: f32, cy: f32, profile: &[(f32, [u8; 4])]) {
        let outer = profile.last().map_or(0.0, |p| p.0);
        let n = self.segments(outer);
        let table = self.take_circle(n);
        for w in profile.windows(2) {
            let ((r0, c0), (r1, c1)) = (w[0], w[1]);
            if c0 == CLEAR && c1 == CLEAR {
                continue;
            }
            for k in 0..n {
                let (a, b) = (table[k], table[k + 1]);
                let p = |r: f32, t: (f32, f32)| (cx + t.0 * r, cy + t.1 * r);
                if r0 <= 0.0 {
                    self.v(cx, cy, c0);
                    self.v(p(r1, a).0, p(r1, a).1, c1);
                    self.v(p(r1, b).0, p(r1, b).1, c1);
                } else {
                    self.band(p(r0, a), p(r0, b), p(r1, a), p(r1, b), c0, c1);
                }
            }
        }
        self.return_circle(n, table);
    }

    /// Antialiased filled disc.
    pub fn disc(&mut self, cx: f32, cy: f32, r: f32, c: Color) {
        if c[3] <= 0.0 || r <= 0.0 {
            return;
        }
        let half = self.px * 0.5;
        let solid = premul(c);
        let inner = (r - half).max(0.0);
        if inner > 0.0 {
            self.rings(cx, cy, &[(0.0, solid), (inner, solid), (r + half, CLEAR)]);
        } else {
            let a = c[3] * (r / half).min(1.0);
            self.rings(cx, cy, &[(0.0, premul([c[0], c[1], c[2], a])), (r + half, CLEAR)]);
        }
    }

    /// Antialiased circle outline (stroke centered on radius `r`).
    pub fn ring(&mut self, cx: f32, cy: f32, r: f32, width: f32, c: Color) {
        if c[3] <= 0.0 || r <= 0.0 {
            return;
        }
        let (w, a) = self.thin(width, c[3]);
        if a < 0.002 {
            return;
        }
        let solid = premul([c[0], c[1], c[2], a]);
        let inner = (w - self.px) * 0.5;
        let outer = inner + self.px;
        let r0 = (r - outer).max(0.0);
        let r1 = (r - inner).max(0.0);
        if inner > 0.0 {
            self.rings(cx, cy, &[(r0, CLEAR), (r1, solid), (r + inner, solid), (r + outer, CLEAR)]);
        } else {
            self.rings(cx, cy, &[(r0, CLEAR), (r, solid), (r + outer, CLEAR)]);
        }
    }

    /// Radial gradient disc (center color to rim color), linear in the radius.
    pub fn radial(&mut self, cx: f32, cy: f32, r0: f32, r1: f32, c0: Color, c1: Color) {
        let n = 96;
        let table = self.take_circle(n);
        let (p0, p1) = (premul(c0), premul(c1));
        for k in 0..n {
            let (a, b) = (table[k], table[k + 1]);
            let p = |r: f32, t: (f32, f32)| (cx + t.0 * r, cy + t.1 * r);
            if r0 <= 0.0 {
                self.v(cx, cy, p0);
                self.v(p(r1, a).0, p(r1, a).1, p1);
                self.v(p(r1, b).0, p(r1, b).1, p1);
            } else {
                self.band(p(r0, a), p(r0, b), p(r1, a), p(r1, b), p0, p1);
            }
        }
        self.return_circle(n, table);
    }

    /// Antialiased axis-aligned square/rectangle centered at (cx, cy).
    pub fn rect_aa(&mut self, cx: f32, cy: f32, hw: f32, hh: f32, c: Color) {
        let half = self.px * 0.5;
        let mut a = c[3];
        let (mut hw, mut hh) = (hw, hh);
        if hw < half {
            a *= hw / half;
            hw = half;
        }
        if hh < half {
            a *= hh / half;
            hh = half;
        }
        if a < 0.002 {
            return;
        }
        let solid = premul([c[0], c[1], c[2], a]);
        let (iw, ih) = (hw - half, hh - half);
        let (ow, oh) = (hw + half, hh + half);
        let i = [(cx - iw, cy - ih), (cx + iw, cy - ih), (cx + iw, cy + ih), (cx - iw, cy + ih)];
        let o = [(cx - ow, cy - oh), (cx + ow, cy - oh), (cx + ow, cy + oh), (cx - ow, cy + oh)];
        if iw > 0.0 && ih > 0.0 {
            self.band(i[0], i[1], i[3], i[2], solid, solid);
        }
        for k in 0..4 {
            let j = (k + 1) % 4;
            self.band(i[k], i[j], o[k], o[j], solid, CLEAR);
        }
    }
}

impl Default for Mesh {
    fn default() -> Self {
        Self::new()
    }
}

struct Star {
    x: f32,
    y: f32,
    r: f32,
    a: f32,
    phase: f32,
    speed: f32,
}

/// Everything a frontend needs to draw one frame, rebuilt by [`Painter::build`].
///
/// Draw order: `background`, `stars`, then for every transform in `transforms`: `effects`
/// (blend `effect_blend`), `flashes` (the flash sprite, `effect_blend`), `points`
/// (`point_blend`); finally `overlay`.
pub struct Painter {
    pub width: f32,
    pub height: f32,
    /// Device pixel in logical units.
    px: f32,
    /// Static layers, rebuilt on resize and style change.
    pub background: Mesh,
    pub overlay: Mesh,
    /// Per-frame layers.
    pub stars: Mesh,
    pub effects: Mesh,
    pub flashes: Mesh,
    pub points: Mesh,
    pub effect_blend: Composite,
    pub point_blend: Composite,
    /// Affine transforms `[a, b, c, d, e, f]` (canvas `setTransform` order) for symmetry.
    pub transforms: Vec<[f32; 6]>,
    star_list: Vec<Star>,
    style: Style,
}

impl Painter {
    pub fn new(width: f32, height: f32, px: f32, style: &Style) -> Self {
        let mut p = Self {
            width,
            height,
            px,
            background: Mesh::new(),
            overlay: Mesh::new(),
            stars: Mesh::new(),
            effects: Mesh::new(),
            flashes: Mesh::new(),
            points: Mesh::new(),
            effect_blend: Composite::Normal,
            point_blend: Composite::Normal,
            transforms: Vec::new(),
            star_list: Vec::new(),
            style: style.clone(),
        };
        p.rebuild();
        p
    }

    pub fn style(&self) -> &Style {
        &self.style
    }

    pub fn set_style(&mut self, style: &Style) {
        self.style = style.clone();
        self.rebuild();
    }

    pub fn resize(&mut self, width: f32, height: f32, px: f32) {
        self.width = width;
        self.height = height;
        self.px = px;
        self.rebuild();
    }

    fn min_side(&self) -> f32 {
        self.width.min(self.height)
    }

    fn diag(&self) -> f32 {
        self.width.hypot(self.height)
    }

    fn rebuild(&mut self) {
        let px = self.px;
        for m in [
            &mut self.background,
            &mut self.overlay,
            &mut self.stars,
            &mut self.effects,
            &mut self.flashes,
            &mut self.points,
        ] {
            m.set_px(px);
            m.clear();
        }
        self.effect_blend = Composite::of(self.style.blend);
        self.point_blend =
            if self.style.blend == Blend::Multiply { Composite::Multiply } else { Composite::Normal };
        self.build_transforms();
        self.build_background();
        self.build_overlay();
        self.build_star_list();
    }

    fn build_transforms(&mut self) {
        let s = &self.style;
        let n = s.symmetry.max(1);
        let (cx, cy) = (self.width / 2.0, self.height / 2.0);
        self.transforms.clear();
        if n == 1 && !s.mirror {
            self.transforms.push([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
            return;
        }
        let mirrors: &[f32] = if s.mirror { &[1.0, -1.0] } else { &[1.0] };
        for k in 0..n {
            for &m in mirrors {
                let ang = k as f64 * TAU / n as f64;
                let (a, b) = (ang.cos() as f32, ang.sin() as f32);
                let (c, d) = (-b * m, a * m);
                self.transforms.push([a, b, c, d, cx - a * cx - c * cy, cy - b * cx - d * cy]);
            }
        }
    }

    fn build_background(&mut self) {
        let (w, h, m) = (self.width, self.height, self.min_side());
        let s = &self.style;
        let bg = &mut self.background;
        bg.rect(0.0, 0.0, w, h, rgba(s.background, 1.0), rgba(s.background2, 1.0));
        let c = s.grid_color;
        if s.grid == Grid::None || c.a <= 0.0 {
            return;
        }
        let col = |mul: f32| rgba(c, mul);
        match s.grid {
            Grid::None => {}
            Grid::Square => {
                let step = (s.grid_spacing * m).max(8.0);
                let mut x = (w / 2.0) % step;
                while x < w {
                    bg.line(x + 0.5, 0.0, x + 0.5, h, 1.0, col(1.0));
                    x += step;
                }
                let mut y = (h / 2.0) % step;
                while y < h {
                    bg.line(0.0, y + 0.5, w, y + 0.5, 1.0, col(1.0));
                    y += step;
                }
            }
            Grid::Graticule => {
                let (gw, gh) = (w * 0.92, h * 0.88);
                let (x0, y0) = ((w - gw) / 2.0, (h - gh) / 2.0);
                let (dx, dy) = (gw / 10.0, gh / 8.0);
                for i in 0..=10 {
                    let x = x0 + i as f32 * dx;
                    bg.line(x, y0, x, y0 + gh, 1.0, col(1.0));
                }
                for j in 0..=8 {
                    let y = y0 + j as f32 * dy;
                    bg.line(x0, y, x0 + gw, y, 1.0, col(1.0));
                }
                let (cx, cy) = (w / 2.0, h / 2.0);
                for i in 0..=50 {
                    let x = x0 + i as f32 * dx / 5.0;
                    bg.line(x, cy - 4.0, x, cy + 4.0, 1.0, col(1.8));
                }
                for j in 0..=40 {
                    let y = y0 + j as f32 * dy / 5.0;
                    bg.line(cx - 4.0, y, cx + 4.0, y, 1.0, col(1.8));
                }
            }
            Grid::Floor => {
                let (horizon, cx) = (h * 0.62, w / 2.0);
                // Upper half of a radial glow centered on the horizon (the "sun").
                let sun = h * 0.45;
                let n = 96;
                let (c0, c1) = (premul(col(0.9)), premul(col(0.0)));
                for k in 0..n {
                    let a0 = PI + PI * k as f64 / n as f64;
                    let a1 = PI + PI * (k + 1) as f64 / n as f64;
                    let p = |a: f64| (cx + a.cos() as f32 * sun, horizon + a.sin() as f32 * sun);
                    bg.v(cx, horizon, c0);
                    let (q0, q1) = (p(a0), p(a1));
                    bg.v(q0.0, q0.1, c1);
                    bg.v(q1.0, q1.1, c1);
                }
                let step = (s.grid_spacing * m * 2.0).max(12.0);
                let n = ((w * 1.5) / step).ceil() as i32;
                for i in -n..=n {
                    bg.line(cx, horizon, cx + i as f32 * step, h, 1.0, col(1.0));
                }
                let k_max = 14;
                for k in 1..=k_max {
                    let t = k as f32 / k_max as f32;
                    let y = horizon + (h - horizon) * t.powf(2.2);
                    bg.line(0.0, y, w, y, 1.0, col(0.25 + 0.75 * t));
                }
                bg.line(0.0, horizon, w, horizon, 1.0, col(2.5));
            }
        }
    }

    fn build_overlay(&mut self) {
        let (w, h, m, diag) = (self.width, self.height, self.min_side(), self.diag());
        let s = &self.style;
        let ov = &mut self.overlay;
        if s.vignette > 0.0 {
            let b = s.background2;
            let dark = [b.r * 0.25, b.g * 0.25, b.b * 0.25];
            let (cx, cy) = (w / 2.0, h / 2.0);
            let (r0, r1) = (m * 0.25, diag * 0.62);
            ov.radial(
                cx,
                cy,
                r0,
                r1,
                [dark[0], dark[1], dark[2], 0.0],
                [dark[0], dark[1], dark[2], s.vignette],
            );
        }
        if s.scanlines > 0.0 {
            let c = [0.0, 0.0, 0.0, s.scanlines];
            let mut y = 0.0;
            while y < h {
                ov.rect(0.0, y, w, y + 1.0, c, c);
                y += 3.0;
            }
        }
    }

    fn build_star_list(&mut self) {
        self.star_list.clear();
        let n = ((self.style.stars as f32 * self.width * self.height / (1920.0 * 1080.0)).round() as usize).min(900);
        let mut seed: u32 = 0x9E37_79B9;
        let mut rnd = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as f32 / 4_294_967_296.0
        };
        for _ in 0..n {
            let x = rnd() * self.width;
            let y = rnd() * self.height;
            let r = 0.35 + rnd().powi(3) * 1.3;
            let a = 0.25 + rnd() * 0.7;
            let phase = rnd() * std::f32::consts::TAU;
            let speed = 0.4 + rnd() * 1.8;
            self.star_list.push(Star { x, y, r, a, phase, speed });
        }
    }

    fn hue_on(&self, target: u32) -> bool {
        self.style.hue_range > 0.0 && self.style.hue_targets & target != 0
    }

    /// Element color: hue-cycled when the style says so, else the style color.
    fn paint(&self, target: u32, c: Rgba, t: f32, alpha_mul: f32) -> Color {
        if self.hue_on(target) {
            let s = &self.style;
            hsl(s.hue_base + s.hue_range * t, s.saturation, s.lightness, c.a * alpha_mul)
        } else {
            rgba(c, alpha_mul)
        }
    }

    /// Build the per-frame meshes. `glow` is the user's glow factor (0..1.5), `seconds` a
    /// free-running clock for the twinkling stars. `progress` (elapsed time / progress
    /// period, may exceed 1) turns on the progress display, see [`progress_colors`].
    pub fn build(&mut self, sim: &Windmill, glow: f32, seconds: f64, progress: Option<f64>) {
        self.stars.clear();
        self.effects.clear();
        self.flashes.clear();
        self.points.clear();
        self.build_stars(seconds);
        self.build_sweeps(sim, glow);
        self.build_chords(sim);
        self.build_ripples(sim, glow);
        self.build_line(sim, glow);
        self.build_points(sim, glow, progress);
    }

    fn build_stars(&mut self, seconds: f64) {
        let t = seconds as f32;
        let mut mesh = std::mem::take(&mut self.stars);
        for s in &self.star_list {
            let a = s.a * (0.6 + 0.4 * (t * s.speed + s.phase).sin());
            mesh.rect_aa(s.x, s.y, s.r, s.r, [226.0 / 255.0, 233.0 / 255.0, 1.0, a]);
        }
        self.stars = mesh;
    }

    fn build_sweeps(&mut self, sim: &Windmill, glow: f32) {
        let trail = sim.config().trail_seconds;
        let c = self.style.sweep;
        if trail <= 0.0 || c.a * glow < 0.002 {
            return;
        }
        let now = sim.time();
        let r = self.diag() as f64 * 2.0;
        let power = self.style.trail_power;
        let max_chunk = PI / 4.0;
        let mut mesh = std::mem::take(&mut self.effects);
        for s in sim.trail() {
            let life = 1.0 - (now - s.birth) / trail;
            if life <= 0.0 || s.delta == 0.0 {
                continue;
            }
            let alpha = (life as f32).powf(power) * glow;
            let (mut start, mut delta) = (s.start_angle, s.delta);
            if delta < 0.0 {
                start += delta;
                delta = -delta;
            }
            let col = premul(self.paint(hue::SWEEP, c, orient(start + delta * 0.5), alpha));
            if col[3] == 0 {
                continue;
            }
            let (px, py) = (s.pivot.x, s.pivot.y);
            let steps = (delta / max_chunk).ceil().max(1.0) as usize;
            let (mut ca, mut sa) = (start.cos() * r, start.sin() * r);
            for k in 1..=steps {
                let a1 = start + delta * k as f64 / steps as f64;
                let (cb, sb) = (a1.cos() * r, a1.sin() * r);
                let p = (px as f32, py as f32);
                mesh.tri(p, ((px + ca) as f32, (py + sa) as f32), ((px + cb) as f32, (py + sb) as f32), col);
                mesh.tri(p, ((px - ca) as f32, (py - sa) as f32), ((px - cb) as f32, (py - sb) as f32), col);
                ca = cb;
                sa = sb;
            }
        }
        self.effects = mesh;
    }

    fn build_chords(&mut self, sim: &Windmill) {
        let seconds = sim.config().chord_seconds;
        let c = self.style.chords;
        if seconds <= 0.0 || c.a <= 0.0 {
            return;
        }
        let now = sim.time();
        let width = (self.style.chord_width * self.min_side()).max(0.6);
        let r = self.diag() * 2.0;
        let extend = self.style.chord_extend;
        let mut mesh = std::mem::take(&mut self.effects);
        for ch in sim.chords() {
            let life = 1.0 - (now - ch.birth) / seconds;
            if life <= 0.0 {
                continue;
            }
            let a = (life as f32).powf(1.5);
            let (x1, y1) = (ch.from.x as f32, ch.from.y as f32);
            let (dx, dy) = ((ch.to.x - ch.from.x) as f32, (ch.to.y - ch.from.y) as f32);
            let col = self.paint(hue::CHORDS, c, orient((dy as f64).atan2(dx as f64)), a);
            if extend {
                let len = dx.hypot(dy).max(1e-6);
                let (ux, uy) = (dx / len * r, dy / len * r);
                mesh.line(x1 - ux, y1 - uy, x1 + ux, y1 + uy, width, col);
            } else {
                mesh.line(x1, y1, x1 + dx, y1 + dy, width, col);
            }
        }
        self.effects = mesh;
    }

    fn build_ripples(&mut self, sim: &Windmill, glow: f32) {
        let seconds = sim.config().ripple_seconds;
        let c = self.style.ripples;
        if seconds <= 0.0 || c.a * glow < 0.002 {
            return;
        }
        let now = sim.time();
        let m = self.min_side();
        let max_r = self.style.ripple_radius * m;
        let lw = (0.0016 * m).max(1.0);
        let note_max = (windmill_core::NOTE_COUNT - 1).max(1) as f32;
        let mut mesh = std::mem::take(&mut self.effects);
        for rp in sim.ripples() {
            let u = ((now - rp.birth) / seconds) as f32;
            if !(0.0..1.0).contains(&u) {
                continue;
            }
            let (x, y) = (rp.pos.x as f32, rp.pos.y as f32);
            let r = 2.0 + max_r * (1.0 - (1.0 - u).powi(3));
            let col = self.paint(hue::RIPPLES, c, rp.note as f32 / note_max, (1.0 - u).powi(2) * glow);
            let w = lw * (1.0 - 0.6 * u);
            mesh.ring(x, y, r, w, col);
            if u < 0.75 {
                mesh.ring(x, y, r * 0.62, w, col);
            }
        }
        self.effects = mesh;
    }

    fn build_line(&mut self, sim: &Windmill, glow: f32) {
        let pivot = sim.points()[sim.pivot()].pos;
        let angle = sim.angle();
        let r = self.diag() * 2.0;
        let (dx, dy) = (angle.cos() as f32 * r, angle.sin() as f32 * r);
        let (px, py) = (pivot.x as f32, pivot.y as f32);
        let t = orient(angle);
        let s = self.style.clone();
        let m = self.min_side();
        let mut mesh = std::mem::take(&mut self.effects);
        if glow * s.glow.a > 0.002 {
            let passes = s.glow_passes.max(1);
            for i in 0..s.glow_passes {
                let w = (s.glow_width * m * (passes - i) as f32 / passes as f32).max(2.0);
                mesh.line(px - dx, py - dy, px + dx, py + dy, w, self.paint(hue::GLOW, s.glow, t, glow));
            }
        }
        let w = (s.line_width * m).max(1.0);
        mesh.line(px - dx, py - dy, px + dx, py + dy, w, self.paint(hue::LINE, s.line, t, 1.0));
        self.effects = mesh;
    }

    fn build_points(&mut self, sim: &Windmill, glow: f32, progress: Option<f64>) {
        let s = self.style.clone();
        let m = self.min_side();
        let r = (s.point_radius * m).max(1.5);

        // Flashes: a pre-rendered radial sprite (the frontend's flash texture).
        let fg = glow * s.flash.a;
        if fg > 0.002 {
            let fr = s.flash_radius * m;
            for p in sim.points() {
                let flash = p.flash as f32;
                if flash < 0.02 {
                    continue;
                }
                let rad = r + fr * (0.4 + 0.6 * flash);
                self.flashes.sprite(
                    p.pos.x as f32,
                    p.pos.y as f32,
                    rad,
                    [s.flash.r, s.flash.g, s.flash.b, clamp01(flash * fg)],
                );
            }
        }

        let fills = progress.map(|p| {
            let pale = rgba(s.point_unvisited, 0.85);
            progress_colors(sim, self.width / 2.0, self.height / 2.0, p, pale)
        });
        if let Some(fills) = &fills {
            // Filled points glow softly, so the progress reads even from across the room.
            for (p, &(c, f)) in sim.points().iter().zip(fills) {
                if f > 0.01 {
                    let rad = r * (2.5 + 2.5 * f);
                    self.flashes.sprite(p.pos.x as f32, p.pos.y as f32, rad, [c[0], c[1], c[2], 0.45 * f * glow.max(0.3)]);
                }
            }
        }

        let stroke = (r * 0.45).max(1.0);
        let pts = &mut self.points;
        for (i, p) in sim.points().iter().enumerate() {
            let (x, y) = (p.pos.x as f32, p.pos.y as f32);
            let (c, r) = match &fills {
                Some(f) => (f[i].0, r * (1.0 + 0.45 * f[i].1)),
                None => (rgba(if p.visits > 0 { s.point } else { s.point_unvisited }, 1.0), r),
            };
            match s.point_shape {
                PointShape::Dot => pts.disc(x, y, r, c),
                PointShape::Star => {
                    pts.disc(x, y, r, c);
                    let len = r * 3.2;
                    let spike = rgba(s.point, 0.35);
                    pts.line(x - len, y, x + len, y, 0.8, spike);
                    pts.line(x, y - len, x, y + len, 0.8, spike);
                }
                PointShape::Cross => {
                    pts.line(x - r, y, x + r, y, stroke, c);
                    pts.line(x, y - r, x, y + r, stroke, c);
                }
                PointShape::Ring => pts.ring(x, y, r, stroke, c),
                PointShape::Square => pts.rect_aa(x, y, r, r, c),
            }
        }

        let pivot = sim.points()[sim.pivot()].pos;
        let (px, py) = (pivot.x as f32, pivot.y as f32);
        let pr = (s.pivot_radius * m).max(3.0);
        pts.disc(px, py, pr, rgba(s.pivot, 1.0));
        pts.ring(px, py, pr + 4.0, 1.5, rgba(s.pivot, 0.45));
    }
}

/// Colors the points fill with, one full progress period each: red, then violet, then blue.
pub const LAP_COLORS: [Color; 3] = [[1.0, 0.16, 0.12, 1.0], [0.72, 0.28, 1.0, 1.0], [0.28, 0.52, 1.0, 1.0]];

fn mix(a: Color, b: Color, t: f32) -> Color {
    [0, 1, 2, 3].map(|k| a[k] + (b[k] - a[k]) * t)
}

/// Progress display: the points, ordered clockwise from 12 o'clock around the screen center,
/// turn from pale to red one after another, each over its share of the period. So the red part
/// grows like a clock hand and the share of red points is the share of time elapsed. After a
/// full period the next lap turns them violet, then blue.
///
/// Returns (color, fill 0..1 of the current lap's color) per point, in point order.
pub fn progress_colors(sim: &Windmill, cx: f32, cy: f32, progress: f64, pale: Color) -> Vec<(Color, f32)> {
    let points = sim.points();
    let n = points.len();
    let angle = |i: usize| {
        let p = points[i].pos;
        let a = (p.x - cx as f64).atan2(-(p.y - cy as f64));
        if a < 0.0 {
            a + TAU
        } else {
            a
        }
    };
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| angle(a).total_cmp(&angle(b)));

    let progress = if progress.is_finite() { progress.max(0.0) } else { 0.0 };
    let lap = progress.floor() as usize;
    let mut out = vec![(pale, 0.0); n];
    if lap >= LAP_COLORS.len() {
        out.iter_mut().for_each(|o| *o = (LAP_COLORS[LAP_COLORS.len() - 1], 1.0));
        return out;
    }
    let from = if lap == 0 { pale } else { LAP_COLORS[lap - 1] };
    let to = LAP_COLORS[lap];
    let filled = (progress - lap as f64) * n as f64;
    for (rank, &i) in order.iter().enumerate() {
        let f = (filled - rank as f64).clamp(0.0, 1.0) as f32;
        // From the second lap on every point is already fully colored.
        let glow = if lap == 0 { f } else { 1.0 };
        out[i] = (mix(from, to, f), glow);
    }
    out
}

/// Alpha mask of the flash sprite (radial gradient with stops 0 → 1, 0.3 → 0.35, 1 → 0),
/// premultiplied white, `size` x `size`, row-major RGBA.
pub fn flash_sprite(size: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(size * size * 4);
    let c = size as f32 / 2.0;
    for y in 0..size {
        for x in 0..size {
            let d = ((x as f32 + 0.5 - c).hypot(y as f32 + 0.5 - c) / c).min(1.0);
            let a = if d < 0.3 { 1.0 - (1.0 - 0.35) * d / 0.3 } else { 0.35 * (1.0 - (d - 0.3) / 0.7) };
            let v = (clamp01(a) * 255.0 + 0.5) as u8;
            out.extend_from_slice(&[v, v, v, v]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use windmill_core::{Config, STYLES};

    #[test]
    fn every_style_builds_triangles() {
        for style in STYLES.iter() {
            let mut sim = Windmill::new(Config::default(), 1280.0, 720.0);
            sim.apply_style(style);
            let mut painter = Painter::new(1280.0, 720.0, 1.0, style);
            for _ in 0..120 {
                sim.step(1.0 / 60.0);
            }
            painter.build(&sim, 1.0, 2.0, Some(0.4));
            assert_eq!(painter.effects.verts.len() % 3, 0, "{}", style.name);
            assert_eq!(painter.points.verts.len() % 3, 0, "{}", style.name);
            assert!(!painter.points.verts.is_empty(), "{}", style.name);
            assert!(!painter.background.verts.is_empty(), "{}", style.name);
            assert!(!painter.transforms.is_empty(), "{}", style.name);
        }
    }

    #[test]
    fn progress_fills_points_in_order() {
        let sim = Windmill::new(Config::default(), 1000.0, 1000.0);
        let n = sim.points().len();
        let pale = [0.5, 0.5, 0.5, 0.5];
        let fill = |p: f64| progress_colors(&sim, 500.0, 500.0, p, pale).iter().map(|c| c.1).sum::<f32>();
        assert_eq!(fill(0.0), 0.0);
        assert!((fill(0.25) - n as f32 * 0.25).abs() < 1e-3);
        assert!((fill(0.999_999) - n as f32).abs() < 1e-3);
        // Second lap: everything red, filling towards violet.
        let lap2 = progress_colors(&sim, 500.0, 500.0, 1.0, pale);
        assert!(lap2.iter().all(|c| c.0 == LAP_COLORS[0]));
        let done = progress_colors(&sim, 500.0, 500.0, 7.0, pale);
        assert!(done.iter().all(|c| c.0 == LAP_COLORS[2]));
    }

    #[test]
    fn premultiplied_colors() {
        assert_eq!(premul([1.0, 0.5, 0.0, 0.5]), [128, 64, 0, 128]);
        assert_eq!(premul([1.0, 1.0, 1.0, 0.0]), [0, 0, 0, 0]);
    }

    #[test]
    fn hsl_primaries() {
        let red = hsl(0.0, 1.0, 0.5, 1.0);
        assert!((red[0] - 1.0).abs() < 1e-6 && red[1].abs() < 1e-6 && red[2].abs() < 1e-6);
        let blue = hsl(240.0, 1.0, 0.5, 1.0);
        assert!((blue[2] - 1.0).abs() < 1e-6 && blue[0].abs() < 1e-6);
    }
}
