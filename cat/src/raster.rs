//! A small software renderer for soft, furry shapes.
//!
//! Every body part is a "round cone" (two circles joined by tangents) or a rounded triangle.
//! Parts of one layer melt into each other with a smooth minimum of their distance fields,
//! so joints look organic. Each pixel gets a pseudo 3D normal from the distance to the edge,
//! which gives the fur its volume, plus strands along the body and tufts at the outline.
//! Layers (far legs, body, near legs, tail, ...) are composited back to front, each casting
//! a soft shadow on what lies behind it.
//!
//! Output is premultiplied BGRA, top-down, exactly what a layered window wants.

use crate::coat::{Coat, FurTable, Region, Rgb, Spot};
use crate::math::*;

/// A part of the body in pixels.
#[derive(Clone, Copy, Debug)]
pub struct Prim {
    pub a: V2,
    pub b: V2,
    pub ra: f32,
    pub rb: f32,
    /// A rounded triangle instead of a cone (ears): corners and rounding radius `ra`.
    pub tri: Option<[V2; 3]>,
    pub region: Region,
    /// Pattern coordinate at `a` and `b` (see [`Spot::u`]).
    pub ua: f32,
    pub ub: f32,
    /// +1 if the left side of a→b (screen coordinates) is the back, -1 if it is the belly.
    pub dorsal: f32,
    /// Opacity at `a` and `b` (legs fade into the body at the top).
    pub fade_a: f32,
    pub fade_b: f32,
}

impl Prim {
    pub fn cone(a: V2, b: V2, ra: f32, rb: f32, region: Region, ua: f32, ub: f32, dorsal: f32) -> Prim {
        Prim { a, b, ra, rb, tri: None, region, ua, ub, dorsal, fade_a: 1.0, fade_b: 1.0 }
    }
    pub fn ball(c: V2, r: f32, region: Region, u: f32) -> Prim {
        Prim::cone(c, c, r, r, region, u, u, 1.0)
    }
    pub fn fade(mut self, fa: f32, fb: f32) -> Prim {
        self.fade_a = fa;
        self.fade_b = fb;
        self
    }

    fn bounds(&self) -> (V2, V2) {
        if let Some(t) = self.tri {
            let lo = v2(t[0].x.min(t[1].x).min(t[2].x), t[0].y.min(t[1].y).min(t[2].y));
            let hi = v2(t[0].x.max(t[1].x).max(t[2].x), t[0].y.max(t[1].y).max(t[2].y));
            return (lo - v2(self.ra, self.ra), hi + v2(self.ra, self.ra));
        }
        let lo = v2((self.a.x - self.ra).min(self.b.x - self.rb), (self.a.y - self.ra).min(self.b.y - self.rb));
        let hi = v2((self.a.x + self.ra).max(self.b.x + self.rb), (self.a.y + self.ra).max(self.b.y + self.rb));
        (lo, hi)
    }
}

/// Distance sample of one primitive.
#[derive(Clone, Copy)]
struct Sample {
    d: f32,
    g: V2,
    /// 0..1 along a→b.
    t: f32,
    /// Signed distance from the axis, relative to the local radius (-1..1).
    s: f32,
    r: f32,
    /// Distance along the axis in pixels (for fur strands).
    along: f32,
}

/// A primitive with everything that does not depend on the pixel computed once per frame.
#[derive(Clone, Copy)]
struct Prep {
    kind: u8,
    a: V2,
    b: V2,
    e: V2,
    n: V2,
    h: f32,
    ra: f32,
    rb: f32,
    k1: f32,
    k2: f32,
    /// Bounding circle (for a cheap lower bound of the distance).
    c: V2,
    rad: f32,
    tri: [V2; 3],
    te: [V2; 3],
    tinv: [f32; 3],
    tsign: f32,
    base: V2,
    tip_axis: V2,
    tip_inv: f32,
    half_base: f32,
}

const BALL: u8 = 0;
const CONE: u8 = 1;
const TRI: u8 = 2;

fn prepare(pr: &Prim) -> Prep {
    let mut q = Prep {
        kind: CONE,
        a: pr.a,
        b: pr.b,
        e: v2(1.0, 0.0),
        n: v2(0.0, 1.0),
        h: 0.0,
        ra: pr.ra,
        rb: pr.rb,
        k1: 0.0,
        k2: 1.0,
        c: pr.a,
        rad: pr.ra,
        tri: [V2::default(); 3],
        te: [V2::default(); 3],
        tinv: [0.0; 3],
        tsign: 1.0,
        base: V2::default(),
        tip_axis: V2::default(),
        tip_inv: 0.0,
        half_base: 0.0,
    };
    if let Some(t) = pr.tri {
        q.kind = TRI;
        q.tri = t;
        q.te = [t[1] - t[0], t[2] - t[1], t[0] - t[2]];
        for i in 0..3 {
            q.tinv[i] = 1.0 / q.te[i].len2().max(1e-9);
        }
        q.tsign = (q.te[0].x * q.te[2].y - q.te[0].y * q.te[2].x).signum();
        q.c = (t[0] + t[1] + t[2]) * (1.0 / 3.0);
        q.rad = t.iter().map(|&v| (v - q.c).len()).fold(0.0, f32::max) + pr.ra;
        q.base = (t[0] + t[1]) * 0.5;
        q.tip_axis = t[2] - q.base;
        q.tip_inv = 1.0 / q.tip_axis.len2().max(1e-6);
        q.half_base = (t[1] - t[0]).len() * 0.5;
        return q;
    }
    let ba = pr.b - pr.a;
    let h = ba.len();
    if h < 1e-4 || (pr.ra - pr.rb).abs() >= h {
        q.kind = BALL;
        let (c, r) = if pr.rb > pr.ra { (pr.b, pr.rb) } else { (pr.a, pr.ra) };
        q.c = c;
        q.rad = r;
        q.h = h;
        q.e = if h > 1e-4 { ba * (1.0 / h) } else { v2(1.0, 0.0) };
        q.ra = r;
        q.k1 = if pr.rb > pr.ra { 1.0 } else { 0.0 }; // t of the ball
        return q;
    }
    q.h = h;
    q.e = ba * (1.0 / h);
    q.n = q.e.perp();
    q.k1 = (pr.ra - pr.rb) / h;
    q.k2 = (1.0 - q.k1 * q.k1).max(0.0).sqrt();
    q.c = (pr.a + pr.b) * 0.5;
    q.rad = h * 0.5 + pr.ra.max(pr.rb);
    q
}

#[inline]
fn sample(p: V2, q: &Prep) -> Sample {
    match q.kind {
        BALL => {
            let v = p - q.c;
            let l = v.len();
            let g = if l > 1e-5 { v * (1.0 / l) } else { v2(0.0, -1.0) };
            Sample { d: l - q.ra, g, t: q.k1, s: clamp(v.cross(q.e) / q.ra), r: q.ra, along: v.dot(q.e) + q.k1 * q.h }
        }
        CONE => {
            let pa = p - q.a;
            let y = pa.dot(q.e);
            let x = pa.dot(q.n);
            let ax = x.abs();
            let k = -q.k1 * ax + q.k2 * y;
            let t = clamp01(y / q.h);
            let r = q.ra + (q.rb - q.ra) * t;
            let s = clamp(-x / r.max(0.5));
            if k < 0.0 {
                let l = pa.len();
                let g = if l > 1e-5 { pa * (1.0 / l) } else { -q.e };
                Sample { d: l - q.ra, g, t: 0.0, s, r: q.ra, along: y }
            } else if k > q.k2 * q.h {
                let v = p - q.b;
                let l = v.len();
                let g = if l > 1e-5 { v * (1.0 / l) } else { q.e };
                Sample { d: l - q.rb, g, t: 1.0, s, r: q.rb, along: y }
            } else {
                let sx = if x >= 0.0 { 1.0 } else { -1.0 };
                let g = q.n * (q.k2 * sx) + q.e * q.k1;
                Sample { d: q.k2 * ax + q.k1 * y - q.ra, g, t, s, r, along: y }
            }
        }
        _ => {
            // Rounded triangle: closest edge, inside test by the edge sides.
            let mut best = f32::MAX;
            let mut bq = v2(0.0, 0.0);
            let mut inside = true;
            for i in 0..3 {
                let v = p - q.tri[i];
                let e = q.te[i];
                let tt = clamp01(v.dot(e) * q.tinv[i]);
                let w = v - e * tt;
                let l2 = w.len2();
                if l2 < best {
                    best = l2;
                    bq = w;
                }
                if q.tsign * (v.x * e.y - v.y * e.x) > 0.0 {
                    inside = false;
                }
            }
            let l = best.sqrt();
            let (d, g) = if inside { (-l, if l > 1e-5 { -bq * (1.0 / l) } else { v2(0.0, -1.0) }) } else { (l, if l > 1e-5 { bq * (1.0 / l) } else { v2(0.0, -1.0) }) };
            let tt = clamp01((p - q.base).dot(q.tip_axis) * q.tip_inv);
            let wdt = q.half_base * (1.0 - tt) + 0.5;
            Sample { d: d - q.ra, g, t: tt, s: 0.0, r: wdt.max(1.0), along: tt * q.tip_axis.len() }
        }
    }
}

fn clamp(x: f32) -> f32 {
    x.clamp(-1.0, 1.0)
}

/// Signed distance to a triangle (negative inside).
fn tri_dist(p: V2, t: &[V2; 3]) -> f32 {
    let (p0, p1, p2) = (t[0], t[1], t[2]);
    let (e0, e1, e2) = (p1 - p0, p2 - p1, p0 - p2);
    let (v0, v1, v2_) = (p - p0, p - p1, p - p2);
    let pq = |v: V2, e: V2| v - e * clamp01(v.dot(e) / e.dot(e).max(1e-9));
    let (q0, q1, q2) = (pq(v0, e0), pq(v1, e1), pq(v2_, e2));
    let s = (e0.x * e2.y - e0.y * e2.x).signum();
    let d0 = v2(q0.len2(), s * (v0.x * e0.y - v0.y * e0.x));
    let d1 = v2(q1.len2(), s * (v1.x * e1.y - v1.y * e1.x));
    let d2 = v2(q2.len2(), s * (v2_.x * e2.y - v2_.y * e2.x));
    let mut d = d0;
    for c in [d1, d2] {
        if c.x < d.x {
            d.x = c.x;
        }
        if c.y < d.y {
            d.y = c.y;
        }
    }
    -d.x.sqrt() * d.y.signum()
}

/// Features painted on top of the fur.
#[derive(Clone, Copy, Debug)]
pub enum Decal {
    /// An almond eye. `axis` points from the inner to the outer corner (screen units),
    /// `half` is half width and height in pixels.
    Eye {
        center: V2,
        axis: V2,
        half: V2,
        /// 0 closed .. 1 open.
        open: f32,
        /// Pupil width relative to the eye height: 0.08 slit .. 0.9 round.
        pupil: f32,
        /// Where the pupil looks, -1..1 in eye units.
        gaze: V2,
        iris: Rgb,
        alpha: f32,
    },
    /// A filled ellipse (open mouth, tongue, nose in front view, pads).
    Ellipse { center: V2, axis: V2, half: V2, color: Rgb, alpha: f32 },
    /// A rounded triangle (nose, inner ear).
    Tri { pts: [V2; 3], round: f32, color: Rgb, alpha: f32 },
    /// A curved line (quadratic Bézier) clipped to the fur: mouth, closed eyes.
    Line { a: V2, c: V2, b: V2, width: f32, color: Rgb, alpha: f32 },
}

/// A curved line drawn on top regardless of the fur (whiskers).
#[derive(Clone, Copy, Debug)]
pub struct Stroke {
    pub a: V2,
    pub c: V2,
    pub b: V2,
    pub width: f32,
    pub color: Rgb,
    pub alpha: f32,
}

/// Head transform for patterns on the face: pixel → point on the head (cm).
#[derive(Clone, Copy, Debug)]
pub struct HeadFrame {
    pub center: V2,
    /// Pixels per cm.
    pub scale: f32,
    pub radius: f32,
    /// Rows map view direction (x right, y up, z out) to head coordinates.
    pub to_head: M3,
}

#[derive(Clone, Debug)]
pub struct Layer {
    pub prims: Vec<Prim>,
    /// Smooth union radius in pixels.
    pub k: f32,
    /// Brightness factor (far side legs are darker).
    pub shade: f32,
    /// Shadow this layer casts on the layers behind it (0..1).
    pub shadow: f32,
    /// Length of fur tufts at the outline, pixels.
    pub fuzz: f32,
    pub decals: Vec<Decal>,
    pub strokes: Vec<Stroke>,
    /// Draw order: larger is nearer.
    pub depth: f32,
}

impl Layer {
    pub fn new(depth: f32, k: f32) -> Layer {
        Layer { prims: Vec::new(), k, shade: 1.0, shadow: 0.35, fuzz: 1.0, decals: Vec::new(), strokes: Vec::new(), depth }
    }
}

/// A soft shadow on the ground or a wall.
#[derive(Clone, Copy, Debug)]
pub struct Shadow {
    pub center: V2,
    pub half: V2,
    pub alpha: f32,
}

/// Everything needed to draw one frame of the cat.
/// How the shapes are painted. The geometry (skeleton, pose, proportions) is the same for all:
/// a style only changes the colouring, so every animation and every future animal works in
/// every style.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Style {
    /// Soft fur with tufts, coat pattern, light and sheen.
    #[default]
    Fur,
    /// A dark shadow cat, only the eyes show.
    Silhouette,
    /// Ink line art on paper; the coat pattern as ink strokes.
    Ink,
    /// Vector illustration: the coat in two tones and a dark outline.
    Flat,
    /// One soft pastel colour, round shading, a warm outline.
    Pastel,
    /// Low poly: light and shade in flat facets.
    Facets,
    /// Paper cut-out: flat tones, slightly torn edges, a shadow on what lies behind.
    Paper,
    /// Watercolour: light washes, pigment gathering at the edges, paper grain.
    Wash,
    /// Pixel art: drawn small with hard edges, every pixel one of the coat's colours in three
    /// steps of light, the eyes one bright pixel each. Enlarge without smoothing.
    Pixel,
}

impl Style {
    pub const ALL: [Style; 9] = [Style::Fur, Style::Silhouette, Style::Ink, Style::Flat, Style::Pastel, Style::Facets, Style::Paper, Style::Wash, Style::Pixel];
}

#[derive(Clone, Debug)]
pub struct Scene {
    pub style: Style,
    pub layers: Vec<Layer>,
    pub shadows: Vec<Shadow>,
    pub head: Option<HeadFrame>,
    pub coat: Coat,
    pub seed: u32,
    /// Light direction in view space (x right, y up, z towards the viewer).
    pub light: V3,
    /// Extra fur volume (startled), 0..1.
    pub puff: f32,
    /// Pixels per centimetre (fur detail is sized in centimetres).
    pub scale: f32,
}

/// A premultiplied BGRA image.
#[derive(Clone, Debug, Default)]
pub struct Image {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

impl Image {
    pub fn new(w: usize, h: usize) -> Image {
        Image { w, h, px: vec![0; w * h * 4] }
    }
    pub fn alpha(&self, x: usize, y: usize) -> u8 {
        if x < self.w && y < self.h {
            self.px[(y * self.w + x) * 4 + 3]
        } else {
            0
        }
    }
}

/// Reusable buffers so a frame allocates nothing.
#[derive(Default)]
pub struct Raster {
    acc: Vec<[f32; 4]>,
    list: Vec<u16>,
    prep: Vec<Prep>,
    fur: Option<FurTable>,
}

const TILE: usize = 8;

impl Raster {
    /// Draw `scene` into a `w`×`h` image (pixel coordinates of the scene are image
    /// coordinates).
    pub fn render(&mut self, scene: &Scene, out: &mut Image, w: usize, h: usize) {
        out.w = w;
        out.h = h;
        out.px.resize(w * h * 4, 0);
        self.acc.clear();
        self.acc.resize(w * h, [0.0; 4]);
        if !self.fur.as_ref().is_some_and(|f| f.coat == scene.coat && f.seed == scene.seed) {
            self.fur = Some(FurTable::new(&scene.coat, scene.seed));
        }
        if scene.style != Style::Pixel {
            for s in &scene.shadows {
                self.shadow(s, w, h);
            }
        }
        let mut order: Vec<usize> = (0..scene.layers.len()).collect();
        order.sort_by(|&a, &b| scene.layers[a].depth.total_cmp(&scene.layers[b].depth));
        for i in order {
            self.layer(scene, &scene.layers[i], w, h);
        }
        for (o, a) in out.px.chunks_exact_mut(4).zip(&self.acc) {
            let al = a[3].clamp(0.0, 1.0);
            let q = |c: f32| (c.clamp(0.0, al) * 255.0 + 0.5) as u8;
            o[0] = q(a[2]);
            o[1] = q(a[1]);
            o[2] = q(a[0]);
            o[3] = (al * 255.0 + 0.5) as u8;
        }
    }

    fn shadow(&mut self, s: &Shadow, w: usize, h: usize) {
        let x0 = ((s.center.x - s.half.x * 1.3).floor().max(0.0)) as usize;
        let x1 = ((s.center.x + s.half.x * 1.3).ceil().max(0.0) as usize).min(w);
        let y0 = ((s.center.y - s.half.y * 1.3).floor().max(0.0)) as usize;
        let y1 = ((s.center.y + s.half.y * 1.3).ceil().max(0.0) as usize).min(h);
        for y in y0..y1 {
            for x in x0..x1 {
                let q = v2((x as f32 + 0.5 - s.center.x) / s.half.x, (y as f32 + 0.5 - s.center.y) / s.half.y);
                let r = q.len();
                let a = s.alpha * smoothstep(1.25, 0.2, r);
                if a > 0.0 {
                    let p = &mut self.acc[y * w + x];
                    // Over: black with alpha a.
                    p[0] *= 1.0 - a;
                    p[1] *= 1.0 - a;
                    p[2] *= 1.0 - a;
                    p[3] = p[3] + a * (1.0 - p[3]);
                }
            }
        }
    }

    fn layer(&mut self, scene: &Scene, layer: &Layer, w: usize, h: usize) {
        let fur = self.fur.take().expect("fur table");
        if layer.prims.is_empty() && layer.strokes.is_empty() {
            return;
        }
        let mut prep = std::mem::take(&mut self.prep);
        prep.clear();
        prep.extend(layer.prims.iter().map(prepare));
        let pad = layer.k + layer.fuzz * 2.0 + 4.0 + 6.0 * layer.shadow.min(1.0);
        let bounds: Vec<(V2, V2)> = layer
            .prims
            .iter()
            .map(|p| {
                let (lo, hi) = p.bounds();
                (lo - v2(pad, pad), hi + v2(pad, pad))
            })
            .collect();
        if !bounds.is_empty() {
            let mut lo = v2(f32::MAX, f32::MAX);
            let mut hi = v2(f32::MIN, f32::MIN);
            for (a, b) in &bounds {
                lo = v2(lo.x.min(a.x), lo.y.min(a.y));
                hi = v2(hi.x.max(b.x), hi.y.max(b.y));
            }
            let tx0 = (lo.x.max(0.0) as usize) / TILE;
            let ty0 = (lo.y.max(0.0) as usize) / TILE;
            let tx1 = ((hi.x.max(0.0) as usize).min(w.saturating_sub(1))) / TILE;
            let ty1 = ((hi.y.max(0.0) as usize).min(h.saturating_sub(1))) / TILE;
            let mut list = std::mem::take(&mut self.list);
            for ty in ty0..=ty1 {
                for tx in tx0..=tx1 {
                    let (bx, by) = ((tx * TILE) as f32, (ty * TILE) as f32);
                    list.clear();
                    for (i, (a, b)) in bounds.iter().enumerate() {
                        if a.x <= bx + TILE as f32 && b.x >= bx && a.y <= by + TILE as f32 && b.y >= by {
                            list.push(i as u16);
                        }
                    }
                    if list.is_empty() {
                        continue;
                    }
                    for y in ty * TILE..((ty + 1) * TILE).min(h) {
                        for x in tx * TILE..((tx + 1) * TILE).min(w) {
                            self.pixel(scene, &fur, layer, &prep, &list, x, y, w);
                        }
                    }
                }
            }
            self.list = list;
        }
        self.prep = prep;
        self.fur = Some(fur);
        // Whiskers and the like are finer than a pixel of pixel art.
        if scene.style != Style::Pixel {
            for s in &layer.strokes {
                self.stroke(s, w, h);
            }
        }
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn pixel(&mut self, scene: &Scene, fur: &FurTable, layer: &Layer, prep: &[Prep], list: &[u16], x: usize, y: usize, w: usize) {
        let p = v2(x as f32 + 0.5, y as f32 + 0.5);
        let k = layer.k.max(0.01);
        let mut d = f32::MAX;
        let mut g = v2(0.0, -1.0);
        let mut u = 0.0;
        let mut vv = 0.0;
        let mut r = 1.0;
        let mut fade = 1.0;
        let mut along = 0.0;
        let mut best: Option<&Prim> = None;
        let mut best_w = 0.0;
        let mut first = true;
        for &i in list {
            let q = &prep[i as usize];
            if !first && (p - q.c).len() - q.rad > d + k {
                continue;
            }
            let pr = &layer.prims[i as usize];
            let s = sample(p, q);
            let ui = pr.ua + (pr.ub - pr.ua) * s.t;
            let vi = s.s * pr.dorsal;
            let fi = pr.fade_a + (pr.fade_b - pr.fade_a) * s.t;
            if first {
                d = s.d;
                g = s.g;
                u = ui;
                vv = vi;
                r = s.r;
                fade = fi;
                along = s.along;
                best = Some(pr);
                best_w = 1.0;
                first = false;
                continue;
            }
            let hh = clamp01(0.5 + 0.5 * (d - s.d) / k);
            d = d + (s.d - d) * hh - k * hh * (1.0 - hh);
            g = g.lerp(s.g, hh);
            r += (s.r - r) * hh;
            fade += (fi - fade) * hh;
            if best.is_some_and(|b| b.region == pr.region) {
                u += (ui - u) * hh;
                vv += (vi - vv) * hh;
            } else if hh > 0.5 {
                u = ui;
                vv = vi;
            }
            if hh > 0.5 || hh >= best_w {
                best = Some(pr);
                best_w = hh;
                along = s.along;
            } else {
                best_w *= 1.0 - hh;
            }
        }
        let Some(best) = best else { return };
        let acc = &mut self.acc[y * w + x];
        let gn = g.norm();
        let style = scene.style;
        let cm = 1.0 / scene.scale.max(0.5);
        let df = match style {
            Style::Fur => {
                // Fur tufts at the outline: the edge is pushed outwards by soft noise along the body.
                let fuzz = layer.fuzz * (1.0 + scene.puff * 1.5);
                let tuft = if d > -fuzz * 2.0 - 2.0 { 0.5 + 0.5 * fur.tuft(along * cm * 6.4 + vv * 8.0) } else { 0.5 };
                d - fuzz * tuft
            }
            // Torn paper and bleeding paint: a slow wobble along the edge.
            Style::Paper => d - 1.1 * fur.noise(p.x * 0.3, p.y * 0.3),
            Style::Wash => d - 1.8 * fur.noise(p.x * 0.1, p.y * 0.1),
            _ => d,
        };
        // Fur edges are a little soft; drawn styles are crisp.
        let soft = match style {
            Style::Fur => 1.0 + 0.25 * scene.scale.min(6.0),
            Style::Wash => 2.2,
            _ => 1.0,
        };
        let cover = if style == Style::Pixel {
            // Hard edges: a pixel is in or out.
            if df <= 0.0 && fade > 0.5 { 1.0 } else { 0.0 }
        } else {
            clamp01(0.5 - df / soft) * fade
        };
        // Shadow cast on the layers behind, outside this layer's outline.
        let cast = match style {
            Style::Fur => 1.0,
            Style::Paper => 2.4,
            Style::Flat | Style::Facets => 0.4,
            _ => 0.0,
        };
        if cast > 0.0 && layer.shadow > 0.0 && d > -1.0 && acc[3] > 0.0 {
            let reach = 2.5 + r * 0.25;
            let sh = (layer.shadow * cast).min(1.0) * (1.0 - smoothstep(-1.0, reach, d)) * fade;
            let f = 1.0 - sh * 0.55;
            acc[0] *= f;
            acc[1] *= f;
            acc[2] *= f;
        }
        if cover <= 0.0 {
            return;
        }
        // Colour from the pattern.
        let head_pt = match (best.region, scene.head) {
            (Region::Head | Region::Ear, Some(hf)) => {
                let q = (p - hf.center) * (1.0 / hf.scale);
                let rr = hf.radius / hf.scale;
                let z = (rr * rr - q.x * q.x - q.y * q.y).max(0.0).sqrt();
                hf.to_head.apply(v3(q.x, -q.y, z))
            }
            _ => V3::default(),
        };
        let spot = Spot { region: best.region, u, v: vv, head: head_pt, px: p };
        let pattern = fur.color(&spot);
        let mut c = pattern;
        // Volume: the deeper inside, the more the normal faces the viewer.
        let depth = clamp01(-d / r.max(1.0));
        let nz = (1.0 - (1.0 - depth) * (1.0 - depth)).sqrt();
        let side = (1.0 - nz * nz).sqrt();
        let n = v3(gn.x * side, -gn.y * side, nz);
        let l = scene.light;
        let diffuse = n.dot(l).max(0.0);
        let amb = 0.58 + 0.12 * n.y;
        let half = (l + v3(0.0, 0.0, 1.0)).norm();
        let sp = n.dot(half).max(0.0);
        let sp2 = sp * sp;
        let sp4 = sp2 * sp2;
        let spec = sp4 * sp4 * sp4 * sp2 * scene.coat.sheen * 0.35;
        // Strands along the body.
        let strand = fur.noise(along * cm * 13.6, (vv * r) * cm * 72.0);
        let grain = 1.0 + strand * 0.06;
        // A darker rim keeps the outline readable on any background.
        let rim = 1.0 - 0.28 * smoothstep(-2.2, 0.3, d);
        let lit = (amb + diffuse * 0.5) * grain * rim * layer.shade;
        // Width of drawn outlines in pixels, growing a little with her size.
        let line = (0.9 + 0.12 * scene.scale).clamp(1.0, 2.6);
        let edge = clamp01((d + line) / 1.0); // 1 on the outline, 0 inside
        let lum = |c: &Rgb| c[0] * 0.3 + c[1] * 0.55 + c[2] * 0.15;
        let base_l = lum(&scene.coat.base).max(0.05);
        match style {
            Style::Fur => {
                for v in c.iter_mut() {
                    *v = *v * lit + spec;
                }
            }
            Style::Silhouette => {
                // Near black with a faint cool rim towards the light.
                let rim_light = smoothstep(-3.0, 0.0, d) * clamp01(gn.dot(v2(l.x, -l.y)) * 0.8 + 0.2);
                c = [0.07 + 0.10 * rim_light, 0.065 + 0.11 * rim_light, 0.09 + 0.16 * rim_light];
            }
            Style::Ink => {
                let paper = [0.965, 0.945, 0.9];
                let ink = [0.11, 0.1, 0.12];
                c = paper;
                // Darker parts of the coat (stripes, patches) become ink strokes.
                let mark = clamp01((base_l - lum(&pattern)) / base_l * 2.2);
                over(&mut c, ink, smoothstep(0.35, 0.6, mark) * 0.85);
                over(&mut c, ink, edge);
            }
            Style::Flat => {
                // Three colours of the coat, chosen hard, and one step of shade.
                let pl = lum(&pattern);
                let mut f = if pl < base_l * 0.72 {
                    scene.coat.mark
                } else if pl > base_l * 1.3 {
                    scene.coat.white
                } else {
                    scene.coat.base
                };
                let tone = if diffuse > 0.3 { 1.0 } else { 0.84 };
                for v in f.iter_mut() {
                    *v *= tone * layer.shade.max(0.88);
                }
                c = f;
                let outline = [scene.coat.mark[0] * 0.45, scene.coat.mark[1] * 0.45, scene.coat.mark[2] * 0.5];
                let thick = clamp01((d + line * 1.4) / 1.0);
                over(&mut c, outline, thick);
            }
            Style::Pastel => {
                let peach = [0.99, 0.82, 0.69];
                let cream = [1.0, 0.95, 0.88];
                // Lighter towards the middle of each part, warmer towards the edges.
                let mid = smoothstep(0.0, 0.8, depth);
                c = [peach[0] + (cream[0] - peach[0]) * mid * 0.6, peach[1] + (cream[1] - peach[1]) * mid * 0.6, peach[2] + (cream[2] - peach[2]) * mid * 0.6];
                let k = 0.86 + 0.14 * diffuse;
                for v in c.iter_mut() {
                    *v *= k * layer.shade.max(0.85);
                }
                over(&mut c, [0.72, 0.45, 0.4], edge);
            }
            Style::Facets => {
                // Normals snapped to a few directions: flat facets of light.
                let ang = gn.y.atan2(gn.x);
                let step = std::f32::consts::PI / 3.0;
                let qa = (ang / step).round() * step;
                let qd = (depth * 2.0).floor() / 2.0 + 0.2;
                let qz = (1.0 - (1.0 - qd.min(1.0)) * (1.0 - qd.min(1.0))).sqrt();
                let qs = (1.0 - qz * qz).sqrt();
                let qn = v3(qa.cos() * qs, -qa.sin() * qs, qz);
                let li = 0.42 + 0.8 * qn.dot(l).max(0.0);
                let mut f = scene.coat.base;
                let mark = clamp01((base_l - lum(&pattern)) / base_l * 2.0);
                for (i, v) in f.iter_mut().enumerate() {
                    *v = (*v + (scene.coat.mark[i] - *v) * if mark > 0.45 { 0.7 } else { 0.0 }) * li * layer.shade;
                }
                c = f;
            }
            Style::Paper => {
                let tint = match best.region {
                    Region::Head | Region::Ear => 1.06,
                    Region::FrontLeg | Region::HindLeg => 0.94,
                    Region::Tail => 0.97,
                    Region::Body => 1.0,
                };
                let mark = clamp01((base_l - lum(&pattern)) / base_l * 2.0);
                let mut f = scene.coat.base;
                for (i, v) in f.iter_mut().enumerate() {
                    *v = (*v + (scene.coat.mark[i] - *v) * if mark > 0.5 { 0.85 } else { 0.0 }) * tint * layer.shade.max(0.9);
                }
                // Paper fibres.
                let grain = 1.0 + 0.04 * fur.noise(p.x * 1.7, p.y * 1.7);
                for v in f.iter_mut() {
                    *v *= grain;
                }
                c = f;
            }
            Style::Pixel => {
                // The nearest of the coat's own colours, no mixtures.
                let coat = &scene.coat;
                let palette = [coat.base, coat.mark, coat.third, coat.white, coat.pink];
                let dist = |a: &Rgb, b: &Rgb| (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2);
                let mut f = palette[0];
                for q in &palette[1..] {
                    if dist(q, &pattern) < dist(&f, &pattern) {
                        f = *q;
                    }
                }
                // Three steps of light: lit top, plain, shade below; the far side a step darker.
                let mut k: f32 = if diffuse > 0.72 && depth < 0.75 { 1.14 } else if diffuse < 0.22 { 0.8 } else { 1.0 };
                if layer.shade < 0.95 {
                    k *= 0.8;
                }
                for v in f.iter_mut() {
                    *v = (*v * k).min(1.0);
                }
                c = f;
            }
            Style::Wash => {
                // A thin wash of the coat colour on paper, darker where pigment pools.
                let paper = [0.97, 0.95, 0.91];
                let wash = 0.78 + 0.18 * fur.noise(p.x * 0.08 + 7.0, p.y * 0.08);
                let mut f = [0.0; 3];
                for i in 0..3 {
                    f[i] = paper[i] + (pattern[i] - paper[i]) * wash;
                }
                let pool = smoothstep(-5.0, -0.5, df) * 0.45;
                for v in f.iter_mut() {
                    *v *= (1.0 - pool) * (0.9 + 0.1 * diffuse) * (1.0 + 0.05 * fur.noise(p.x * 2.1, p.y * 2.1));
                }
                c = f;
            }
        }
        if matches!(best.region, Region::Head | Region::Ear) {
            if style == Style::Pixel {
                // At this size an eye is one pixel: the one nearest its centre, in the iris colour.
                for dec in &layer.decals {
                    if let Decal::Eye { center, half, open, iris, alpha, .. } = *dec {
                        if open > 0.35 && alpha > 0.5 && (p - center).len() <= (half.x * 0.6).max(0.72) {
                            c = [(iris[0] * 1.2).min(1.0), (iris[1] * 1.2).min(1.0), (iris[2] * 1.2).min(1.0)];
                        }
                    }
                }
            } else {
                for dec in &layer.decals {
                    decal(dec, p, &mut c);
                }
            }
        }
        let a = cover;
        acc[0] = c[0] * a + acc[0] * (1.0 - a);
        acc[1] = c[1] * a + acc[1] * (1.0 - a);
        acc[2] = c[2] * a + acc[2] * (1.0 - a);
        acc[3] = a + acc[3] * (1.0 - a);
    }

    fn stroke(&mut self, s: &Stroke, w: usize, h: usize) {
        let pad = s.width + 2.0;
        let lo = v2(s.a.x.min(s.b.x).min(s.c.x) - pad, s.a.y.min(s.b.y).min(s.c.y) - pad);
        let hi = v2(s.a.x.max(s.b.x).max(s.c.x) + pad, s.a.y.max(s.b.y).max(s.c.y) + pad);
        let x0 = lo.x.max(0.0) as usize;
        let y0 = lo.y.max(0.0) as usize;
        let x1 = (hi.x.max(0.0) as usize).min(w);
        let y1 = (hi.y.max(0.0) as usize).min(h);
        for y in y0..y1 {
            for x in x0..x1 {
                let p = v2(x as f32 + 0.5, y as f32 + 0.5);
                let (d, t) = bezier_dist(p, s.a, s.c, s.b);
                let wid = s.width * (1.0 - 0.6 * t);
                let a = s.alpha * clamp01(0.5 - (d - wid * 0.5) / 0.9) * (1.0 - 0.5 * t);
                if a > 0.0 {
                    let acc = &mut self.acc[y * w + x];
                    acc[0] = s.color[0] * a + acc[0] * (1.0 - a);
                    acc[1] = s.color[1] * a + acc[1] * (1.0 - a);
                    acc[2] = s.color[2] * a + acc[2] * (1.0 - a);
                    acc[3] = a + acc[3] * (1.0 - a);
                }
            }
        }
    }
}

/// Distance to a quadratic Bézier (by segments) and the curve parameter of the closest point.
fn bezier_dist(p: V2, a: V2, c: V2, b: V2) -> (f32, f32) {
    const N: usize = 8;
    let at = |t: f32| a * ((1.0 - t) * (1.0 - t)) + c * (2.0 * t * (1.0 - t)) + b * (t * t);
    let mut best = (f32::MAX, 0.0);
    let mut prev = a;
    for i in 1..=N {
        let t1 = i as f32 / N as f32;
        let cur = at(t1);
        let e = cur - prev;
        let tt = clamp01((p - prev).dot(e) / e.len2().max(1e-9));
        let d = (p - (prev + e * tt)).len();
        if d < best.0 {
            best = (d, (i as f32 - 1.0 + tt) / N as f32);
        }
        prev = cur;
    }
    best
}

fn over(c: &mut Rgb, col: Rgb, a: f32) {
    if a <= 0.0 {
        return;
    }
    let a = a.min(1.0);
    for i in 0..3 {
        c[i] = c[i] * (1.0 - a) + col[i] * a;
    }
}

/// Paint one decal at pixel `p` onto the fur colour `c`.
fn decal(dec: &Decal, p: V2, c: &mut Rgb) {
    match *dec {
        Decal::Eye { center, axis, half, open, pupil, gaze, iris, alpha } => {
            let q = p - center;
            if q.len2() > (half.x + 2.0) * (half.x + 2.0) * 1.4 {
                return;
            }
            let up = v2(axis.y, -axis.x); // screen "up" of the eye (axis rotated left)
            let ex = q.dot(axis) / half.x;
            let ey = q.dot(up) / half.y;
            // Almond outline: half height at ex.
            let lens = (1.0 - ex * ex).max(0.0).powf(0.62);
            let bottom = -lens * 0.92;
            let top = bottom + (lens + lens * 0.92) * clamp01(open);
            let px = 1.0 / half.y; // one pixel in eye units
            let inside_x = clamp01((1.0 - ex.abs()) / (px * 1.2));
            let in_bottom = clamp01((ey - bottom) / px + 0.5);
            let in_top = clamp01((top - ey) / px + 0.5);
            let vis = inside_x * in_bottom * in_top;
            // Dark rim around the opening (also a line when closed).
            let rim_w = 1.25 * px;
            let near_top = clamp01(1.0 - (ey - top).abs() / rim_w);
            let near_bottom = clamp01(1.0 - (ey - bottom).abs() / rim_w) * clamp01(open * 6.0);
            let rim = (near_top.max(near_bottom)) * clamp01((1.0 - ex.abs()) / (px * 0.8) + 0.3) * (1.0 - 0.3 * ex.abs());
            if vis > 0.0 {
                // Iris with a darker ring, pupil slit, highlight.
                let r = (ex * ex * 0.85 + ey * ey * 0.35).sqrt();
                let mut col = iris;
                let ring = smoothstep(0.55, 1.0, r);
                for ch in col.iter_mut() {
                    *ch *= 1.0 - 0.45 * ring;
                }
                let g = v2(gaze.x * 0.3, gaze.y * 0.15);
                let pw = pupil.clamp(0.06, 0.95) * 0.75;
                let pq = v2((ex - g.x) / pw, (ey - g.y) / 0.95);
                let pd = pq.len();
                let pa = clamp01((1.0 - pd) * pw * half.x * 1.2 + 0.5);
                over(&mut col, [0.04, 0.03, 0.03], pa);
                let hl = v2(ex + 0.32, ey - 0.38).len();
                over(&mut col, [1.0, 1.0, 0.97], clamp01((0.2 - hl) * half.y * 1.5) * 0.85);
                // The upper lid shades the eye a little.
                let shade = smoothstep(top - 0.5, top, ey) * 0.25;
                for ch in col.iter_mut() {
                    *ch *= 1.0 - shade;
                }
                over(c, col, vis * alpha);
            }
            over(c, [0.06, 0.05, 0.05], rim * alpha);
        }
        Decal::Ellipse { center, axis, half, color, alpha } => {
            let q = p - center;
            let up = v2(axis.y, -axis.x);
            let e = v2(q.dot(axis) / half.x, q.dot(up) / half.y);
            let l = e.len();
            if l > 2.0 {
                return;
            }
            let a = clamp01((1.0 - l) * half.x.min(half.y) + 0.5);
            over(c, color, a * alpha);
        }
        Decal::Tri { pts, round, color, alpha } => {
            let lo = v2(pts[0].x.min(pts[1].x).min(pts[2].x) - round - 1.0, pts[0].y.min(pts[1].y).min(pts[2].y) - round - 1.0);
            let hi = v2(pts[0].x.max(pts[1].x).max(pts[2].x) + round + 1.0, pts[0].y.max(pts[1].y).max(pts[2].y) + round + 1.0);
            if p.x < lo.x || p.y < lo.y || p.x > hi.x || p.y > hi.y {
                return;
            }
            let d = tri_dist(p, &pts) - round;
            over(c, color, clamp01(0.5 - d) * alpha);
        }
        Decal::Line { a, c: ctrl, b, width, color, alpha } => {
            let lo = v2(a.x.min(b.x).min(ctrl.x) - width - 1.0, a.y.min(b.y).min(ctrl.y) - width - 1.0);
            let hi = v2(a.x.max(b.x).max(ctrl.x) + width + 1.0, a.y.max(b.y).max(ctrl.y) + width + 1.0);
            if p.x < lo.x || p.y < lo.y || p.x > hi.x || p.y > hi.y {
                return;
            }
            let (d, _) = bezier_dist(p, a, ctrl, b);
            over(c, color, clamp01(0.5 - (d - width * 0.5) / 0.85) * alpha);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coat::COATS;

    #[test]
    fn cone_distance_is_exact_on_simple_cases() {
        let pr = Prim::cone(v2(0.0, 0.0), v2(10.0, 0.0), 2.0, 2.0, Region::Body, 0.0, 1.0, 1.0);
        assert!((sample(v2(5.0, 5.0), &prepare(&pr)).d - 3.0).abs() < 1e-4);
        assert!((sample(v2(-4.0, 0.0), &prepare(&pr)).d - 2.0).abs() < 1e-4);
        assert!((sample(v2(5.0, 0.0), &prepare(&pr)).d + 2.0).abs() < 1e-4);
        let ball = Prim::ball(v2(3.0, 3.0), 2.0, Region::Head, 0.0);
        assert!((sample(v2(3.0, 8.0), &prepare(&ball)).d - 3.0).abs() < 1e-4);
        assert!(tri_dist(v2(1.0, 1.0), &[v2(0.0, 0.0), v2(4.0, 0.0), v2(0.0, 4.0)]) < 0.0);
        assert!(tri_dist(v2(5.0, 5.0), &[v2(0.0, 0.0), v2(4.0, 0.0), v2(0.0, 4.0)]) > 0.0);
    }

    #[test]
    fn a_ball_renders_with_soft_edges() {
        let mut layer = Layer::new(0.0, 2.0);
        layer.prims.push(Prim::ball(v2(20.0, 20.0), 10.0, Region::Body, 10.0));
        let scene = Scene { style: Style::Fur, layers: vec![layer], shadows: vec![], head: None, coat: COATS[0], seed: 1, light: v3(-0.3, 0.75, 0.6).norm(), puff: 0.0, scale: 3.0 };
        let mut img = Image::default();
        Raster::default().render(&scene, &mut img, 40, 40);
        assert_eq!(img.alpha(20, 20), 255);
        assert_eq!(img.alpha(1, 1), 0);
        // Premultiplied: colour never exceeds alpha.
        for p in img.px.chunks_exact(4) {
            assert!(p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]);
        }
    }
}
