//! Native-resolution drawing of the projected artwork on the existing D3D11
//! device. Send equations for visible shapes, never a screen-sized image.
use super::camera::View;
use super::paint::{Clip, Color, Mark, Shape};
use crate::com::Com;
use crate::gpu::{Gpu, Target};
use crate::vcall;
use std::ffi::c_void;

// Matches Shape in shapes.hlsl. Each field occupies one constant register.
// 512 shapes fit into 48 KiB, below the D3D11 constant-buffer limit of 64 KiB.
const BATCH: usize = 512;
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Instance {
    quad: [f32; 4],
    color: [f32; 4],
    style: [f32; 4],
    a: [f32; 4],
    b: [f32; 4],
    c: [f32; 4],
}

fn rgb(c: Color) -> [f32; 3] {
    [(c >> 16) as f32 / 255., ((c >> 8) & 255) as f32 / 255., (c & 255) as f32 / 255.]
}

#[derive(Default)]
pub(super) struct Frame {
    pub w: usize,
    pub h: usize,
    pub shapes: Vec<Instance>,
}

impl Frame {
    pub fn draw(&mut self, m: &Mark, view: View, clip: Clip) {
        let zoom = view.zoom as f32;
        if zoom <= m.detail {
            return;
        }
        let opacity = if m.detail > 0. { m.alpha * (zoom / m.detail - 1.).min(1.) } else { m.alpha };
        if opacity < 0.004 {
            return;
        }
        // Keep the projection in f64 until the large world offset has
        // cancelled out, especially on the last approach to a window.
        let x = |v: f32| (view.left + v as f64 * view.scale) as f32;
        let y = |v: f32| (view.top + v as f64 * view.scale) as f32;
        let [l, t, r, b] = m.bounds;
        let (l, t, r, b) = (x(l), y(t), x(r), y(b));
        let left = (l - 1.).max(clip.x as f32);
        let right = (r + 1.).min(clip.r as f32);
        let top = (t - 1.).max(clip.y as f32);
        let bottom = (b + 1.).min(clip.b as f32);
        if left >= right || top >= bottom || r <= l || b <= t {
            return;
        }
        let (sx, sy) = (2. / self.w as f32, 2. / self.h as f32);
        let [red, green, blue] = rgb(m.color);
        let mut s = Instance { quad: [left * sx - 1., 1. - top * sy, right * sx - 1., 1. - bottom * sy], color: [red, green, blue, opacity], style: [0.; 4], a: [l, t, r, b], b: [0.; 4], c: [0.; 4] };
        match m.shape {
            Shape::Rect => {}
            Shape::Gradient(end) => {
                let [r, g, b] = rgb(end);
                s.style = [1., r, g, b];
            }
            Shape::Poly(p) => {
                s.style[0] = 2.;
                let p = p.map(|(u, v)| (x(u), y(v)));
                // Either winding is allowed. The mean is inside each convex
                // polygon. A triangle repeats its last point, disabling one edge.
                let cx = (p[0].0 + p[1].0 + p[2].0 + p[3].0) * 0.25;
                let cy = (p[0].1 + p[1].1 + p[2].1 + p[3].1) * 0.25;
                for i in 0..4 {
                    let (u, v) = p[i];
                    let (tx, ty) = p[(i + 1) & 3];
                    let (nx, ny) = (v - ty, tx - u);
                    let length = (nx * nx + ny * ny).sqrt();
                    if length == 0. {
                        s.a[i] = 0.;
                        s.c[i] = 1.;
                        continue;
                    }
                    let flip = (nx * (cx - u) + ny * (cy - v)).signum() / length;
                    s.a[i] = nx * flip;
                    s.b[i] = ny * flip;
                    s.c[i] = -(s.a[i] * u + s.b[i] * v);
                }
            }
            Shape::Oval(_) | Shape::Dome(_) | Shape::Arch(_) | Shape::Glow => {
                let rx = (r - l) * 0.5;
                let ry = if matches!(m.shape, Shape::Dome(_) | Shape::Arch(_)) { b - t } else { (b - t) * 0.5 };
                // Keep subpixel ovals visible with area-proportional energy.
                let (w, h) = (rx.max(0.6), ry.max(0.6));
                s.color[3] *= (rx / w) * (ry / h);
                if let Shape::Oval(end) | Shape::Dome(end) = m.shape {
                    let [r, g, b] = rgb(end);
                    s.style = [if matches!(m.shape, Shape::Dome(_)) { 4. } else { 3. }, r, g, b];
                } else if let Shape::Arch(width) = m.shape {
                    s.style = [5., width * view.scale as f32, 0., 0.];
                } else {
                    s.style[0] = 6.;
                }
                s.a = [(l + r) * 0.5, t + ry, 1. / w, 1. / h];
            }
            Shape::Interior | Shape::Motion(_) => unreachable!(),
        }
        self.shapes.push(s);
    }
}

pub(super) struct Renderer {
    vs: Com,
    ps: Com,
    buffer: Com,
}

impl Renderer {
    pub fn new(gpu: &Gpu) -> Result<Self, String> {
        let src = include_str!("shapes.hlsl");
        Ok(Self {
            vs: gpu.vertex_shader(&gpu.compile(src, "vs", "vs_4_0")?)?,
            ps: gpu.pixel_shader(&gpu.compile(src, "ps", "ps_4_0")?)?,
            buffer: gpu.constant_buffer(std::mem::size_of::<[Instance; BATCH]>() as u32)?,
        })
    }

    pub fn render(&self, gpu: &Gpu, target: &Target, frame: &Frame) {
        gpu.begin(target);
        gpu.set_blend(0); // premultiplied source over
        let c = &gpu.context;
        // SAFETY: all resources belong to this device. The vertex shader
        // generates a four-corner strip from the vertex ID and indexes only
        // the uploaded instances. The buffer is mapped with WRITE_DISCARD
        // between draws, in the original back-to-front painting order.
        unsafe {
            vcall!(c, 17, fn(*mut c_void), std::ptr::null_mut()); // no vertex layout
            vcall!(c, 24, fn(u32), 5); // TRIANGLESTRIP
            vcall!(c, 11, fn(*mut c_void, *const c_void, u32), self.vs.0, std::ptr::null(), 0);
            vcall!(c, 9, fn(*mut c_void, *const c_void, u32), self.ps.0, std::ptr::null(), 0);
            vcall!(c, 7, fn(u32, u32, *const *mut c_void), 0, 1, &self.buffer.0);
            for chunk in frame.shapes.chunks(BATCH) {
                gpu.upload(&self.buffer, chunk);
                vcall!(c, 21, fn(u32, u32, u32, u32), 4, chunk.len() as u32, 0, 0);
                // DrawInstanced
            }
        }
    }
}
