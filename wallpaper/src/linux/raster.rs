//! A small software rasterizer for the meshes of `mesh.rs` (issue #9: the wallpaper on Linux
//! without a GPU API). It draws gouraud-shaded, premultiplied triangles with the three blend
//! modes of the Windows renderer onto a BGRA framebuffer.

use crate::mesh::{Composite, Vertex};

/// A premultiplied BGRA framebuffer.
pub struct Frame {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

/// The alpha-mask texture of the flash sprite (white premultiplied, `size` x `size`).
pub struct Texture {
    size: usize,
    px: Vec<u8>,
}

impl Texture {
    pub fn new(size: usize, px: Vec<u8>) -> Texture {
        assert_eq!(px.len(), size * size * 4);
        Texture { size, px }
    }

    fn sample(&self, u: f32, v: f32) -> [f32; 4] {
        let s = self.size as f32;
        let (x, y) = ((u * s - 0.5).clamp(0.0, s - 1.001), (v * s - 0.5).clamp(0.0, s - 1.001));
        let (x0, y0) = (x as usize, y as usize);
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let at = |x: usize, y: usize| -> [f32; 4] {
            let i = (y * self.size + x) * 4;
            [self.px[i] as f32, self.px[i + 1] as f32, self.px[i + 2] as f32, self.px[i + 3] as f32]
        };
        let (a, b, c, d) = (at(x0, y0), at(x0 + 1, y0), at(x0, y0 + 1), at(x0 + 1, y0 + 1));
        let mut out = [0.0; 4];
        for i in 0..4 {
            out[i] = (a[i] * (1.0 - fx) + b[i] * fx) * (1.0 - fy) + (c[i] * (1.0 - fx) + d[i] * fx) * fy;
        }
        out
    }
}

impl Frame {
    pub fn new(w: usize, h: usize) -> Frame {
        Frame { w, h, px: vec![0; w * h * 4] }
    }

    /// Fill with an opaque colour.
    pub fn clear(&mut self, bgra: [u8; 4]) {
        for p in self.px.chunks_exact_mut(4) {
            p.copy_from_slice(&bgra);
        }
    }

    /// Copy another frame of the same size over this one.
    pub fn copy_from(&mut self, other: &Frame) {
        self.px.copy_from_slice(&other.px);
    }

    /// Put a premultiplied frame (a drawn layer on a transparent background) over this one.
    pub fn over(&mut self, layer: &Frame) {
        let len = self.px.len().min(layer.px.len());
        // SAFETY: both ranges are `len` bytes inside their vectors; in place is allowed.
        unsafe { over_raw(self.px.as_mut_ptr(), self.px.as_ptr(), layer.px.as_ptr(), len) }
    }

    /// `self` with `layer` over it, written to `out` (which may be longer; only `self.px.len()`
    /// bytes are written, and nothing when `out` is too short).
    pub fn over_into(&self, layer: &Frame, out: &mut [u8]) {
        let len = self.px.len().min(layer.px.len());
        if out.len() < len {
            return;
        }
        // SAFETY: all three ranges are at least `len` bytes; `out` is a different allocation.
        unsafe { over_raw(out.as_mut_ptr(), self.px.as_ptr(), layer.px.as_ptr(), len) }
    }

    /// Draw a triangle list. `m` is the affine transform `[a, b, c, d, e, f]` (canvas order:
    /// x' = a·x + c·y + e, y' = b·x + d·y + f), `scale` device pixels per logical unit.
    pub fn draw(&mut self, verts: &[Vertex], tex: Option<&Texture>, blend: Composite, m: [f32; 6], scale: f32) {
        for t in verts.chunks_exact(3) {
            self.triangle([t[0], t[1], t[2]], tex, blend, m, scale);
        }
    }

    fn triangle(&mut self, mut v: [Vertex; 3], tex: Option<&Texture>, blend: Composite, m: [f32; 6], scale: f32) {
        let mut p: [(f32, f32); 3] = std::array::from_fn(|i| ((m[0] * v[i].x + m[2] * v[i].y + m[4]) * scale, (m[1] * v[i].x + m[3] * v[i].y + m[5]) * scale));
        let mut area = (p[1].0 - p[0].0) * (p[2].1 - p[0].1) - (p[2].0 - p[0].0) * (p[1].1 - p[0].1);
        if area.abs() < 1e-6 || !area.is_finite() {
            return;
        }
        if area < 0.0 {
            v.swap(1, 2);
            p.swap(1, 2);
            area = -area;
        }
        let miny = p.iter().map(|q| q.1).fold(f32::MAX, f32::min).floor().max(0.0);
        let maxy = p.iter().map(|q| q.1).fold(f32::MIN, f32::max).ceil().min(self.h as f32 - 1.0);
        if maxy < miny {
            return;
        }
        let inv = 1.0 / area;
        // Barycentric weights as planes w = a·x + b·y + c (x, y of the pixel centre).
        let planes = [
            ((p[1].1 - p[2].1) * inv, (p[2].0 - p[1].0) * inv, (p[1].0 * p[2].1 - p[2].0 * p[1].1) * inv),
            ((p[2].1 - p[0].1) * inv, (p[0].0 - p[2].0) * inv, (p[2].0 * p[0].1 - p[0].0 * p[2].1) * inv),
            (0.0, 0.0, 0.0),
        ];
        let planes = [planes[0], planes[1], (-planes[0].0 - planes[1].0, -planes[0].1 - planes[1].1, 1.0 - planes[0].2 - planes[1].2)];
        // Each colour channel (r, g, b, a) is a plane of its own; so are u and v.
        let chan = |f: &dyn Fn(&Vertex) -> f32| -> (f32, f32, f32) {
            let c = [f(&v[0]), f(&v[1]), f(&v[2])];
            (
                planes[0].0 * c[0] + planes[1].0 * c[1] + planes[2].0 * c[2],
                planes[0].1 * c[0] + planes[1].1 * c[1] + planes[2].1 * c[2],
                planes[0].2 * c[0] + planes[1].2 * c[1] + planes[2].2 * c[2],
            )
        };
        let flat = v[0].rgba == v[1].rgba && v[1].rgba == v[2].rgba;
        let col: [(f32, f32, f32); 4] = [chan(&|q| q.rgba[0] as f32), chan(&|q| q.rgba[1] as f32), chan(&|q| q.rgba[2] as f32), chan(&|q| q.rgba[3] as f32)];
        let (pu, pv) = (chan(&|q| q.u), chan(&|q| q.v));
        let wmax = self.w as f32 - 1.0;
        for y in miny as usize..=maxy as usize {
            let fy = y as f32 + 0.5;
            // The pixels of this row inside the triangle: every weight must be >= 0 (a small
            // tolerance keeps shared edges closed).
            let (mut lo, mut hi) = (f32::NEG_INFINITY, f32::INFINITY);
            let mut empty = false;
            for &(a, b, c) in &planes {
                let k = b * fy + c + 1e-4;
                if a > 1e-12 {
                    lo = lo.max(-k / a);
                } else if a < -1e-12 {
                    hi = hi.min(-k / a);
                } else if k < 0.0 {
                    empty = true;
                    break;
                }
            }
            if empty {
                continue;
            }
            let xs = (lo - 0.5).ceil().max(0.0);
            let xe = (hi - 0.5).floor().min(wmax);
            if xs > xe {
                continue;
            }
            let fx0 = xs + 0.5;
            let mut c = [0.0f32; 4];
            for k in 0..4 {
                c[k] = col[k].0 * fx0 + col[k].1 * fy + col[k].2;
            }
            let mut uv = (pu.0 * fx0 + pu.1 * fy + pu.2, pv.0 * fx0 + pv.1 * fy + pv.2);
            let row = &mut self.px[(y * self.w + xs as usize) * 4..(y * self.w + xe as usize + 1) * 4];
            for px in row.chunks_exact_mut(4) {
                let mut s = c;
                if let Some(t) = tex {
                    let t = t.sample(uv.0, uv.1);
                    for k in 0..4 {
                        s[k] *= t[k] * (1.0 / 255.0);
                    }
                }
                // `s` is r, g, b, a (vertex colours are RGBA); the framebuffer is B, G, R, A.
                let sa = s[3];
                match blend {
                    Composite::Normal => {
                        if sa >= 254.5 {
                            px[0] = s[2] as u8;
                            px[1] = s[1] as u8;
                            px[2] = s[0] as u8;
                            px[3] = 255;
                        } else {
                            let k = 1.0 - sa * (1.0 / 255.0);
                            px[0] = (s[2] + px[0] as f32 * k) as u8;
                            px[1] = (s[1] + px[1] as f32 * k) as u8;
                            px[2] = (s[0] + px[2] as f32 * k) as u8;
                            px[3] = (sa + px[3] as f32 * k) as u8;
                        }
                    }
                    Composite::Additive => {
                        px[0] = (s[2] + px[0] as f32) as u8;
                        px[1] = (s[1] + px[1] as f32) as u8;
                        px[2] = (s[0] + px[2] as f32) as u8;
                        px[3] = (sa + px[3] as f32) as u8;
                    }
                    Composite::Multiply => {
                        let k = 1.0 - sa * (1.0 / 255.0);
                        let g = 1.0 / 255.0;
                        px[0] = (s[2] * px[0] as f32 * g + px[0] as f32 * k) as u8;
                        px[1] = (s[1] * px[1] as f32 * g + px[1] as f32 * k) as u8;
                        px[2] = (s[0] * px[2] as f32 * g + px[2] as f32 * k) as u8;
                        px[3] = (sa * px[3] as f32 * g + px[3] as f32 * k) as u8;
                    }
                }
                if !flat {
                    for k in 0..4 {
                        c[k] += col[k].0;
                    }
                }
                if tex.is_some() {
                    uv.0 += pu.0;
                    uv.1 += pv.0;
                }
            }
        }
    }
}

/// `out = layer over base` for `len` bytes (whole pixels), `out` may equal `base`.
///
/// # Safety
/// All three pointers must be valid for `len` bytes; `out` may alias `base` exactly but not
/// partly.
unsafe fn over_raw(out: *mut u8, base: *const u8, layer: *const u8, len: usize) {
    let n = len & !15;
    #[cfg(target_arch = "x86_64")]
    over_sse2(out, base, layer, n);
    #[cfg(not(target_arch = "x86_64"))]
    over_scalar(out, base, layer, n);
    // The rest (less than four pixels).
    over_scalar(out.add(n), base.add(n), layer.add(n), len - n);
}

/// 16-bit integer maths per pixel (255·255 + 128 still fits).
unsafe fn over_scalar(out: *mut u8, base: *const u8, layer: *const u8, len: usize) {
    let mut i = 0;
    while i + 4 <= len {
        let k = 255 - *layer.add(i + 3) as u16;
        for c in 0..4 {
            let t = *base.add(i + c) as u16 * k + 128;
            *out.add(i + c) = (((t + (t >> 8)) >> 8) as u8).saturating_add(*layer.add(i + c));
        }
        i += 4;
    }
}

/// The same four pixels at a time with SSE2.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "sse2")]
unsafe fn over_sse2(out: *mut u8, base: *const u8, layer: *const u8, len: usize) {
    use std::arch::x86_64::*;
    let zero = _mm_setzero_si128();
    let c255 = _mm_set1_epi16(255);
    let c128 = _mm_set1_epi16(128);
    let mut i = 0;
    while i + 16 <= len {
        let dv = _mm_loadu_si128(base.add(i) as *const __m128i);
        let sv = _mm_loadu_si128(layer.add(i) as *const __m128i);
        let mut res = [zero; 2];
        for (h, o) in res.iter_mut().enumerate() {
            let (d16, s16) = if h == 0 { (_mm_unpacklo_epi8(dv, zero), _mm_unpacklo_epi8(sv, zero)) } else { (_mm_unpackhi_epi8(dv, zero), _mm_unpackhi_epi8(sv, zero)) };
            // The alpha lane (3 and 7) of each pixel, spread over its four channels.
            let a = _mm_shufflehi_epi16(_mm_shufflelo_epi16(s16, 0xFF), 0xFF);
            let k = _mm_sub_epi16(c255, a);
            let t = _mm_add_epi16(_mm_mullo_epi16(d16, k), c128);
            let t = _mm_srli_epi16(_mm_add_epi16(t, _mm_srli_epi16(t, 8)), 8);
            *o = _mm_add_epi16(t, s16);
        }
        _mm_storeu_si128(out.add(i) as *mut __m128i, _mm_packus_epi16(res[0], res[1]));
        i += 16;
    }
}

/// A cheap fingerprint of a vertex list, to notice when a static layer changed.
pub fn fingerprint(verts: &[Vertex]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64 ^ verts.len() as u64;
    for v in verts {
        for bits in [v.x.to_bits(), v.y.to_bits(), v.u.to_bits(), v.v.to_bits(), u32::from_le_bytes(v.rgba)] {
            h = (h ^ bits as u64).wrapping_mul(0x100_0000_01b3);
        }
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vert(x: f32, y: f32, rgba: [u8; 4]) -> Vertex {
        Vertex { x, y, u: 0.0, v: 0.0, rgba }
    }
    const ID: [f32; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

    fn quad(c: [u8; 4]) -> Vec<Vertex> {
        vec![vert(0.0, 0.0, c), vert(8.0, 0.0, c), vert(0.0, 8.0, c), vert(8.0, 0.0, c), vert(8.0, 8.0, c), vert(0.0, 8.0, c)]
    }

    #[test]
    fn a_quad_fills_exactly_its_pixels_either_winding() {
        let mut f = Frame::new(10, 10);
        f.draw(&quad([255, 0, 0, 255]), None, Composite::Normal, ID, 1.0);
        let px = |x: usize, y: usize| &f.px[(y * 10 + x) * 4..(y * 10 + x) * 4 + 4];
        // RGBA red is BGRA (0, 0, 255, 255).
        assert_eq!(px(0, 0), [0, 0, 255, 255]);
        assert_eq!(px(7, 7), [0, 0, 255, 255]);
        assert_eq!(px(8, 3), [0, 0, 0, 0]);
        assert_eq!(px(3, 8), [0, 0, 0, 0]);
        // No seam along the shared diagonal.
        assert!((0..8).all(|i| px(i, 7 - i) == [0, 0, 255, 255]));
    }

    #[test]
    fn blend_modes() {
        let mut f = Frame::new(10, 10);
        f.clear([100, 100, 100, 255]);
        f.draw(&quad([128, 128, 128, 128]), None, Composite::Normal, ID, 1.0);
        let n = f.px[0];
        assert!((n as i32 - 178).abs() <= 2, "normal {n}");
        let mut f = Frame::new(10, 10);
        f.clear([100, 100, 100, 255]);
        f.draw(&quad([60, 60, 60, 60]), None, Composite::Additive, ID, 1.0);
        assert!((f.px[0] as i32 - 160).abs() <= 2);
        let mut f = Frame::new(10, 10);
        f.clear([200, 200, 200, 255]);
        f.draw(&quad([128, 128, 128, 255]), None, Composite::Multiply, ID, 1.0);
        assert!((f.px[0] as i32 - 100).abs() <= 2);
    }

    #[test]
    fn transform_scale_and_clipping() {
        let mut f = Frame::new(10, 10);
        // Moved by (6, 6): only a 4x4 corner is inside.
        f.draw(&quad([255, 255, 255, 255]), None, Composite::Normal, [1.0, 0.0, 0.0, 1.0, 6.0, 6.0], 1.0);
        assert_eq!(f.px[(9 * 10 + 9) * 4 + 3], 255);
        assert_eq!(f.px[(5 * 10 + 5) * 4 + 3], 0);
        // Completely outside, and degenerate: nothing and no panic.
        f.draw(&quad([255, 255, 255, 255]), None, Composite::Normal, [1.0, 0.0, 0.0, 1.0, -50.0, 50.0], 1.0);
        f.draw(&[vert(1.0, 1.0, [1; 4]); 3], None, Composite::Normal, ID, 1.0);
    }

    #[test]
    fn simd_and_scalar_agree() {
        let mut state = 12345u32;
        let mut rnd = || {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            (state >> 24) as u8
        };
        // 1003 pixels: not a multiple of four, to reach the tail as well. Layers are premultiplied.
        let mut a = Frame::new(1003, 1);
        let mut l = Frame::new(1003, 1);
        a.px.iter_mut().for_each(|b| *b = rnd());
        for p in l.px.chunks_exact_mut(4) {
            let al = rnd();
            for c in p[..3].iter_mut() {
                *c = (rnd() as u32 * al as u32 / 255) as u8;
            }
            p[3] = al;
        }
        let original = a.px.clone();
        let mut expected = original.clone();
        // SAFETY: equal lengths; in place.
        unsafe { over_scalar(expected.as_mut_ptr(), expected.as_ptr(), l.px.as_ptr(), expected.len()) };
        // Written to a separate buffer (what the shared-memory path does).
        let mut out = vec![0u8; original.len()];
        a.over_into(&l, &mut out);
        assert_eq!(out, expected);
        assert_eq!(a.px, original, "the base frame is not touched");
        // In place, with SSE2 where there is one.
        a.over(&l);
        assert_eq!(a.px, expected);
    }

    #[test]
    fn a_layer_goes_over_a_frame() {
        let mut f = Frame::new(4, 1);
        f.clear([100, 100, 100, 255]);
        let mut l = Frame::new(4, 1);
        // Pixel 0 untouched; pixel 1 half-transparent white (premultiplied 128); pixel 2 opaque red.
        l.px[4..8].copy_from_slice(&[128, 128, 128, 128]);
        l.px[8..12].copy_from_slice(&[0, 0, 255, 255]);
        f.over(&l);
        assert_eq!(&f.px[0..4], &[100, 100, 100, 255]);
        assert!((f.px[4] as i32 - 178).abs() <= 1 && f.px[7] == 255);
        assert_eq!(&f.px[8..12], &[0, 0, 255, 255]);
    }

    #[test]
    fn texture_modulates() {
        let tex = Texture::new(2, vec![255, 255, 255, 255, 0, 0, 0, 0, 255, 255, 255, 255, 0, 0, 0, 0]);
        let mut f = Frame::new(10, 10);
        let mut q = quad([255, 255, 255, 255]);
        for (i, v) in q.iter_mut().enumerate() {
            v.u = if [1, 3, 4].contains(&i) { 1.0 } else { 0.0 };
            v.v = if [2, 4, 5].contains(&i) { 1.0 } else { 0.0 };
        }
        f.draw(&q, Some(&tex), Composite::Normal, ID, 1.0);
        assert!(f.px[(4 * 10) * 4 + 3] > 200, "left edge opaque");
        assert!(f.px[(4 * 10 + 7) * 4 + 3] < 60, "right edge transparent");
    }
}

#[cfg(test)]
mod bench {
    use super::*;

    #[test]
    #[ignore]
    fn time_over() {
        let mut f = Frame::new(1920, 1080);
        f.clear([30, 40, 50, 255]);
        let mut l = Frame::new(1920, 1080);
        for (i, p) in l.px.chunks_exact_mut(4).enumerate() {
            let a = (i % 200) as u8;
            p.copy_from_slice(&[a / 2, a / 2, a / 2, a]);
        }
        let t = std::time::Instant::now();
        for _ in 0..20 {
            f.over(&l);
        }
        eprintln!("over: {:?} each", t.elapsed() / 20);
        let t = std::time::Instant::now();
        for _ in 0..20 {
            f.copy_from(&l);
        }
        eprintln!("copy: {:?} each", t.elapsed() / 20);
    }
}
