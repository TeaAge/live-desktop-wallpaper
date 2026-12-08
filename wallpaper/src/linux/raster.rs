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

    /// Draw a triangle list. `m` is the affine transform `[a, b, c, d, e, f]` (canvas order:
    /// x' = a·x + c·y + e, y' = b·x + d·y + f), `scale` device pixels per logical unit.
    pub fn draw(&mut self, verts: &[Vertex], tex: Option<&Texture>, blend: Composite, m: [f32; 6], scale: f32) {
        for t in verts.chunks_exact(3) {
            self.triangle([t[0], t[1], t[2]], tex, blend, m, scale);
        }
    }

    fn triangle(&mut self, v: [Vertex; 3], tex: Option<&Texture>, blend: Composite, m: [f32; 6], scale: f32) {
        let p: [(f32, f32); 3] = std::array::from_fn(|i| ((m[0] * v[i].x + m[2] * v[i].y + m[4]) * scale, (m[1] * v[i].x + m[3] * v[i].y + m[5]) * scale));
        let area = (p[1].0 - p[0].0) * (p[2].1 - p[0].1) - (p[2].0 - p[0].0) * (p[1].1 - p[0].1);
        if area.abs() < 1e-6 || !area.is_finite() {
            return;
        }
        let minx = p.iter().map(|q| q.0).fold(f32::MAX, f32::min).floor().max(0.0) as usize;
        let maxx = (p.iter().map(|q| q.0).fold(f32::MIN, f32::max).ceil().min(self.w as f32 - 1.0)).max(-1.0);
        let miny = p.iter().map(|q| q.1).fold(f32::MAX, f32::min).floor().max(0.0) as usize;
        let maxy = (p.iter().map(|q| q.1).fold(f32::MIN, f32::max).ceil().min(self.h as f32 - 1.0)).max(-1.0);
        if maxx < 0.0 || maxy < 0.0 {
            return;
        }
        let (maxx, maxy) = (maxx as usize, maxy as usize);
        let inv = 1.0 / area;
        for y in miny..=maxy {
            let fy = y as f32 + 0.5;
            for x in minx..=maxx {
                let fx = x as f32 + 0.5;
                let w0 = ((p[1].0 - fx) * (p[2].1 - fy) - (p[2].0 - fx) * (p[1].1 - fy)) * inv;
                let w1 = ((p[2].0 - fx) * (p[0].1 - fy) - (p[0].0 - fx) * (p[2].1 - fy)) * inv;
                let w2 = 1.0 - w0 - w1;
                // A small tolerance keeps shared edges closed.
                if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                    continue;
                }
                let mut c = [0.0f32; 4];
                for (k, ch) in c.iter_mut().enumerate() {
                    *ch = (w0 * v[0].rgba[k] as f32 + w1 * v[1].rgba[k] as f32 + w2 * v[2].rgba[k] as f32) / 255.0;
                }
                if let Some(t) = tex {
                    let s = t.sample(w0 * v[0].u + w1 * v[1].u + w2 * v[2].u, w0 * v[0].v + w1 * v[1].v + w2 * v[2].v);
                    // Premultiplied colour times premultiplied texel (RGBA order of `c`).
                    for k in 0..4 {
                        c[k] *= s[k] / 255.0;
                    }
                }
                let i = (y * self.w + x) * 4;
                // `c` is r, g, b, a (vertex colours are RGBA); the framebuffer is B, G, R, A.
                let src = [c[2] * 255.0, c[1] * 255.0, c[0] * 255.0, c[3] * 255.0];
                let sa = c[3];
                for k in 0..4 {
                    let d = self.px[i + k] as f32;
                    let out = match blend {
                        Composite::Normal => src[k] + d * (1.0 - sa),
                        Composite::Additive => src[k] + d,
                        Composite::Multiply => src[k] * d / 255.0 + d * (1.0 - sa),
                    };
                    self.px[i + k] = out.clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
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
