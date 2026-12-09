//! `crate::gpu` for the shared simulations: the few calls of the Windows renderer they make,
//! carried out by OpenGL or by the software rasterizer.

use std::cell::RefCell;
use std::rc::Rc;

use crate::linux::gl;
use crate::linux::raster::{Frame, Texture as SoftTexture};
use crate::mesh::{flash_sprite, Composite, Vertex};

/// The only texture format they ask for.
pub const FMT_RGBA8: u32 = 28;
/// The only blend mode they ask of [`Gpu::quad`].
pub const BLEND_OPAQUE: u32 = 0;

const FLASH_SIZE: usize = 64;

/// The window or frame being drawn into.
#[derive(Clone, Copy, Debug)]
pub struct Target {
    pub w: u32,
    pub h: u32,
}

/// What a texture samples (the shader resource view of Direct3D).
pub enum View {
    /// Plain white, for meshes that only have vertex colours.
    White,
    /// The soft glow sprite.
    Flash,
    /// Pixels on the graphics chip.
    Chip(gl::Texture),
    /// RGBA pixels in memory, for the software rasterizer.
    Memory { pixels: RefCell<Vec<u8>>, w: usize, h: usize },
}

pub struct Texture {
    pub w: u32,
    pub h: u32,
    pub srv: View,
}

enum Backend {
    Chip(Rc<gl::Gpu>),
    Software { frame: RefCell<Frame>, flash: SoftTexture },
}

pub struct Gpu {
    pub white: Texture,
    pub flash: Texture,
    backend: Backend,
}

impl Gpu {
    fn new(backend: Backend) -> Gpu {
        let builtin = |size: usize, srv| Texture { w: size as u32, h: size as u32, srv };
        Gpu { white: builtin(1, View::White), flash: builtin(FLASH_SIZE, View::Flash), backend }
    }

    /// Draws into the window the engine has bound.
    pub fn chip(gpu: Rc<gl::Gpu>) -> Gpu {
        Gpu::new(Backend::Chip(gpu))
    }

    /// Draws into a frame in memory, which [`Gpu::swap_frame`] hands out.
    pub fn software(w: usize, h: usize) -> Gpu {
        Gpu::new(Backend::Software { frame: RefCell::new(Frame::new(w, h)), flash: SoftTexture::new(FLASH_SIZE, flash_sprite(FLASH_SIZE)) })
    }

    /// Exchange the finished frame for `other`, which must have the same size: the next picture is
    /// drawn into that (the simulations draw every pixel anew).
    pub fn swap_frame(&self, other: &mut Frame) {
        if let Backend::Software { frame, .. } = &self.backend {
            std::mem::swap(&mut *frame.borrow_mut(), other);
        }
    }

    /// The engine has bound the window already.
    pub fn begin(&self, _target: &Target) {}

    /// Meshes in a space `w` x `h` that covers the target.
    pub fn batch(&self, _target: &Target, w: f32, h: f32) -> Batch<'_> {
        Batch { gpu: self, size: (w, h) }
    }

    /// An empty `w` x `h` picture that [`Gpu::update`] fills.
    pub fn texture(&self, w: u32, h: u32, _format: u32, _data: Option<&[u8]>, _render_target: bool) -> Result<Texture, String> {
        let srv = match &self.backend {
            Backend::Chip(gpu) => View::Chip(gpu.texture(w, h, gl::Format::Rgba, None)?),
            Backend::Software { .. } => View::Memory { pixels: RefCell::new(vec![0; w as usize * h as usize * 4]), w: w as usize, h: h as usize },
        };
        Ok(Texture { w, h, srv })
    }

    /// Replace all pixels of a picture; rows are `stride` bytes apart.
    pub fn update(&self, texture: &Texture, data: &[u8], stride: u32) {
        match &texture.srv {
            View::Chip(t) => {
                t.update(data, stride as usize);
            }
            View::Memory { pixels, w, .. } => {
                let row = w * 4;
                for (to, from) in pixels.borrow_mut().chunks_exact_mut(row).zip(data.chunks(stride.max(1) as usize)) {
                    if let Some(from) = from.get(..row) {
                        to.copy_from_slice(from);
                    }
                }
            }
            View::White | View::Flash => {}
        }
    }

    /// Draw the part `src` (normalized left, top, right, bottom) of a picture to the rectangle
    /// `dst` (pixels). The simulations only draw opaque; with `point` pixels stay square.
    #[allow(clippy::too_many_arguments)]
    pub fn quad(&self, _target: &Target, view: &View, src: [f32; 4], dst: [f32; 4], alpha: f32, _blend: u32, point: bool) {
        match (&self.backend, view) {
            (Backend::Chip(gpu), View::Chip(t)) => {
                if point {
                    t.set_nearest();
                }
                gpu.quad(t, src, dst, alpha, gl::Blend::Opaque);
            }
            (Backend::Software { frame, .. }, View::Memory { pixels, w, h }) => frame.borrow_mut().blit_rgba(&pixels.borrow(), *w, *h, src, dst),
            _ => {}
        }
    }
}

/// Triangle lists drawn one over the other.
pub struct Batch<'a> {
    gpu: &'a Gpu,
    size: (f32, f32),
}

impl Batch<'_> {
    pub fn add(&mut self, verts: &[Vertex], texture: &Texture, blend: Composite, m: [f32; 6]) {
        let flash = matches!(texture.srv, View::Flash);
        match &self.gpu.backend {
            Backend::Chip(gpu) => gpu.triangles(verts, flash, blend, m, self.size),
            Backend::Software { frame, flash: sprite } => {
                let mut frame = frame.borrow_mut();
                let scale = frame.w as f32 / self.size.0.max(1.0);
                frame.draw(verts, flash.then_some(sprite), blend, m, scale);
            }
        }
    }

    pub fn finish(self) {}
}
