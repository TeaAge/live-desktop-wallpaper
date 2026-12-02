//! OpenGL 1.1 backend: uploads the meshes from [`crate::mesh::Painter`] and draws them.
//! Fixed-function GL with client-side vertex arrays runs on every Windows GPU driver and needs
//! no function loading beyond `opengl32.dll`.

use std::ffi::{c_void, CStr};

use crate::mesh::{flash_sprite, Composite, Mesh, Painter, Vertex};
use crate::win32::*;

pub struct GlRenderer {
    white: u32,
    flash: u32,
    snap: u32,
    /// Texture size of `snap` and the part of it the last snapshot covers (uv).
    snap_size: (i32, i32),
    snap_uv: (f32, f32),
    /// Image wallpaper: one texture per frame (GIFs), their allocated size, the picture size.
    frames: Vec<u32>,
    image_tex_size: (i32, i32),
    image_size: (i32, i32),
    npot: bool,
    pub description: String,
}

const FLASH_SIZE: usize = 128;

impl GlRenderer {
    /// # Safety
    /// A GL context must be current on this thread.
    pub unsafe fn new() -> Self {
        let text = |name| {
            let p = glGetString(name);
            if p.is_null() {
                String::new()
            } else {
                CStr::from_ptr(p as *const _).to_string_lossy().into_owned()
            }
        };
        let version = text(GL_VERSION);
        let major = version.split('.').next().and_then(|v| v.trim().parse::<u32>().ok()).unwrap_or(1);
        let description = format!("{} | {} | GL {}", text(GL_VENDOR), text(GL_RENDERER), version);

        glDisable(GL_DEPTH_TEST);
        glDisable(GL_CULL_FACE);
        glEnable(GL_TEXTURE_2D);
        glTexEnvi(GL_TEXTURE_ENV, GL_TEXTURE_ENV_MODE, GL_MODULATE as i32);
        glEnableClientState(GL_VERTEX_ARRAY);
        glEnableClientState(GL_TEXTURE_COORD_ARRAY);
        glEnableClientState(GL_COLOR_ARRAY);
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glPixelStorei(GL_PACK_ALIGNMENT, 4);

        let mut r = Self {
            white: 0,
            flash: 0,
            snap: 0,
            snap_size: (0, 0),
            snap_uv: (1.0, 1.0),
            frames: Vec::new(),
            image_tex_size: (0, 0),
            image_size: (0, 0),
            npot: major >= 2,
            description,
        };
        r.white = r.texture(1, 1, &[255, 255, 255, 255]);
        r.flash = r.texture(FLASH_SIZE as i32, FLASH_SIZE as i32, &flash_sprite(FLASH_SIZE));
        let mut snap = 0;
        glGenTextures(1, &mut snap);
        r.snap = snap;
        r
    }

    unsafe fn texture(&self, w: i32, h: i32, rgba: &[u8]) -> u32 {
        let mut id = 0;
        glGenTextures(1, &mut id);
        glBindTexture(GL_TEXTURE_2D, id);
        Self::params();
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as i32, w, h, 0, GL_RGBA, GL_UNSIGNED_BYTE, rgba.as_ptr() as *const c_void);
        id
    }

    unsafe fn params() {
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR as i32);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR as i32);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as i32);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as i32);
    }

    unsafe fn blend(mode: Composite) {
        glEnable(GL_BLEND);
        match mode {
            Composite::Normal => glBlendFunc(GL_ONE, GL_ONE_MINUS_SRC_ALPHA),
            Composite::Additive => glBlendFunc(GL_ONE, GL_ONE),
            Composite::Multiply => glBlendFunc(GL_DST_COLOR, GL_ONE_MINUS_SRC_ALPHA),
        }
    }

    unsafe fn draw(&self, mesh: &Mesh, texture: u32, mode: Composite) {
        self.draw_verts(&mesh.verts, texture, mode);
    }

    unsafe fn draw_verts(&self, verts: &[Vertex], texture: u32, mode: Composite) {
        if verts.is_empty() {
            return;
        }
        Self::blend(mode);
        glBindTexture(GL_TEXTURE_2D, texture);
        let stride = std::mem::size_of::<Vertex>() as i32;
        let base = verts.as_ptr() as *const u8;
        glVertexPointer(2, GL_FLOAT, stride, base as *const c_void);
        glTexCoordPointer(2, GL_FLOAT, stride, base.add(8) as *const c_void);
        glColorPointer(4, GL_UNSIGNED_BYTE, stride, base.add(16) as *const c_void);
        glDrawArrays(GL_TRIANGLES, 0, verts.len() as i32);
    }

    /// Draw one frame into the back buffer. `pw`/`ph` are the device pixels of the window,
    /// the painter works in logical pixels. `fade` > 0 draws the last snapshot on top.
    ///
    /// # Safety
    /// The context this renderer was created with must be current.
    pub unsafe fn render(&self, p: &Painter, pw: i32, ph: i32, fade: f32) {
        glViewport(0, 0, pw, ph);
        glMatrixMode(GL_PROJECTION);
        glLoadIdentity();
        glOrtho(0.0, p.width as f64, p.height as f64, 0.0, -1.0, 1.0);
        glMatrixMode(GL_MODELVIEW);
        glLoadIdentity();

        self.draw(&p.background, self.white, Composite::Normal);
        self.draw(&p.stars, self.white, Composite::Normal);
        for t in &p.transforms {
            let m = [t[0], t[1], 0.0, 0.0, t[2], t[3], 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, t[4], t[5], 0.0, 1.0];
            glLoadMatrixf(m.as_ptr());
            self.draw(&p.effects, self.white, p.effect_blend);
            self.draw(&p.flashes, self.flash, p.effect_blend);
            self.draw(&p.points, self.white, p.point_blend);
        }
        glLoadIdentity();
        self.draw(&p.overlay, self.white, Composite::Normal);

        if fade > 0.0 && self.snap_size.0 > 0 {
            let a = (fade * fade).clamp(0.0, 1.0);
            let c = [(a * 255.0) as u8; 4];
            let (u, v) = self.snap_uv;
            let (w, h) = (p.width, p.height);
            // The framebuffer's row 0 is the bottom of the screen.
            let q = |x: f32, y: f32, tu: f32, tv: f32| Vertex { x, y, u: tu, v: tv, rgba: c };
            let quad = [
                q(0.0, 0.0, 0.0, v),
                q(w, 0.0, u, v),
                q(w, h, u, 0.0),
                q(0.0, 0.0, 0.0, v),
                q(w, h, u, 0.0),
                q(0.0, h, 0.0, 0.0),
            ];
            self.draw_verts(&quad, self.snap, Composite::Normal);
        }
    }

    /// Upload a picture's frames (premultiplied BGRA, rows top to bottom), each into its own
    /// texture: animating a GIF then only switches textures, nothing is uploaded per frame.
    ///
    /// # Safety
    /// The context this renderer was created with must be current.
    pub unsafe fn set_frames(&mut self, w: i32, h: i32, frames: &[Vec<u8>]) {
        if !self.frames.is_empty() {
            glDeleteTextures(self.frames.len() as i32, self.frames.as_ptr());
        }
        self.frames = vec![0; frames.len()];
        glGenTextures(frames.len() as i32, self.frames.as_mut_ptr());
        let pot = |v: i32| (v.max(1) as u32).next_power_of_two() as i32;
        let (tw, th) = if self.npot { (w, h) } else { (pot(w), pot(h)) };
        for (id, pixels) in self.frames.iter().zip(frames) {
            glBindTexture(GL_TEXTURE_2D, *id);
            Self::params();
            glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as i32, tw, th, 0, GL_BGRA_EXT, GL_UNSIGNED_BYTE, std::ptr::null());
            glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, w, h, GL_BGRA_EXT, GL_UNSIGNED_BYTE, pixels.as_ptr() as *const c_void);
        }
        self.image_tex_size = (tw, th);
        self.image_size = (w, h);
    }

    /// Draw the image on black, filling or fitting the `pw`×`ph` window.
    ///
    /// # Safety
    /// The context this renderer was created with must be current.
    pub unsafe fn render_image(&self, pw: i32, ph: i32, fit: crate::video::Fit, frame: usize) {
        glViewport(0, 0, pw, ph);
        glClearColor(0.0, 0.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
        let Some(&texture) = self.frames.get(frame) else { return };
        glMatrixMode(GL_PROJECTION);
        glLoadIdentity();
        glOrtho(0.0, pw as f64, ph as f64, 0.0, -1.0, 1.0);
        glMatrixMode(GL_MODELVIEW);
        glLoadIdentity();
        let (iw, ih) = (self.image_size.0 as f32, self.image_size.1 as f32);
        let (src, dst) = fit.layout(iw, ih, pw as f32, ph as f32);
        let (su, sv) = (iw / self.image_tex_size.0 as f32, ih / self.image_tex_size.1 as f32);
        let (u0, v0, u1, v1) = (src[0] * su, src[1] * sv, src[2] * su, src[3] * sv);
        let c = [255u8; 4];
        let q = |x: f32, y: f32, u: f32, v: f32| Vertex { x, y, u, v, rgba: c };
        let quad = [
            q(dst[0], dst[1], u0, v0),
            q(dst[2], dst[1], u1, v0),
            q(dst[2], dst[3], u1, v1),
            q(dst[0], dst[1], u0, v0),
            q(dst[2], dst[3], u1, v1),
            q(dst[0], dst[3], u0, v1),
        ];
        self.draw_verts(&quad, texture, Composite::Normal);
    }

    /// Copy the back buffer into the snapshot texture (for crossfades).
    ///
    /// # Safety
    /// The context this renderer was created with must be current.
    pub unsafe fn snapshot(&mut self, pw: i32, ph: i32) {
        let pot = |v: i32| (v.max(1) as u32).next_power_of_two() as i32;
        let (tw, th) = if self.npot { (pw, ph) } else { (pot(pw), pot(ph)) };
        glBindTexture(GL_TEXTURE_2D, self.snap);
        if self.snap_size != (tw, th) {
            Self::params();
            glTexImage2D(GL_TEXTURE_2D, 0, GL_RGB as i32, tw, th, 0, GL_RGB, GL_UNSIGNED_BYTE, std::ptr::null());
            self.snap_size = (tw, th);
        }
        glCopyTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 0, 0, pw, ph);
        self.snap_uv = (pw as f32 / tw as f32, ph as f32 / th as f32);
    }

    /// Read the back buffer as bottom-up BGRA rows (BMP order).
    ///
    /// # Safety
    /// The context this renderer was created with must be current.
    pub unsafe fn read_bgra(&self, pw: i32, ph: i32) -> Vec<u8> {
        let mut out = vec![0u8; (pw * ph * 4) as usize];
        glFinish();
        glReadPixels(0, 0, pw, ph, GL_BGRA_EXT, GL_UNSIGNED_BYTE, out.as_mut_ptr() as *mut c_void);
        out
    }
}

impl Drop for GlRenderer {
    fn drop(&mut self) {
        // Only valid while the context is current; the owner deletes the context right after.
        unsafe {
            let ids = [self.white, self.flash, self.snap];
            glDeleteTextures(ids.len() as i32, ids.as_ptr());
            if !self.frames.is_empty() {
                glDeleteTextures(self.frames.len() as i32, self.frames.as_ptr());
            }
        }
    }
}

/// Write bottom-up BGRA rows as a 32-bit BMP file.
pub fn write_bmp(path: &std::path::Path, w: i32, h: i32, bgra: &[u8]) -> std::io::Result<()> {
    let data_len = (w * h * 4) as u32;
    let mut out = Vec::with_capacity(54 + data_len as usize);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(54 + data_len).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&w.to_le_bytes());
    out.extend_from_slice(&h.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&data_len.to_le_bytes());
    out.extend_from_slice(&2835i32.to_le_bytes());
    out.extend_from_slice(&2835i32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    // The alpha channel of the back buffer is meaningless; make every pixel opaque.
    out.extend(bgra.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2], 255]));
    std::fs::write(path, out)
}
