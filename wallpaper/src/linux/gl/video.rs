//! Video frames on the GPU (owned by the video package of issue #9): YUV planes converted in a
//! shader (BT.709, limited range), and the import of DMABufs from a decoder.

#![allow(dead_code)] // until the video scene uses it

use std::ffi::CStr;
use std::os::fd::RawFd;
use std::rc::Rc;

use super::{Gpu, Texture, GL_TEXTURE0, GL_TEXTURE_2D, GL_TRIANGLES};

macro_rules! yuv_shader {
    ($chroma:literal, $sample:literal) => {
        concat!(
            "precision mediump float;\n",
            "uniform sampler2D u_texture;\n",
            $chroma,
            "varying vec2 v_uv;\n",
            "varying vec4 v_color;\n",
            "void main() {\n",
            "    float y = (texture2D(u_texture, v_uv).r - 16.0 / 255.0) * (255.0 / 219.0);\n",
            "    vec2 c = (", $sample, " - 128.0 / 255.0) * (255.0 / 224.0);\n",
            "    vec3 rgb = vec3(y + 1.5748 * c.y, y - 0.187324 * c.x - 0.468124 * c.y, y + 1.8556 * c.x);\n",
            "    gl_FragColor = vec4(clamp(rgb, 0.0, 1.0), 1.0) * v_color;\n",
            "}\n\0"
        )
    };
}

const NV12: &str = yuv_shader!("uniform sampler2D u_u;\n", "texture2D(u_u, v_uv).ra");
const I420: &str = yuv_shader!("uniform sampler2D u_u;\nuniform sampler2D u_v;\n", "vec2(texture2D(u_u, v_uv).r, texture2D(u_v, v_uv).r)");

/// The colour planes that go with a luma plane.
pub enum Chroma<'a> {
    /// One half-size [`super::Format::LumaAlpha`] texture: U in the first byte, V in the second.
    Nv12(&'a Texture),
    /// Two half-size [`super::Format::Luma`] textures, U then V.
    I420(&'a Texture, &'a Texture),
}

/// One plane of a DMABuf.
pub struct DmaPlane {
    /// Stays the caller's: EGL keeps its own reference after the import.
    pub fd: RawFd,
    pub offset: u32,
    pub stride: u32,
}

/// A frame in memory shared with a decoder.
pub struct DmaBuf<'a> {
    pub width: u32,
    pub height: u32,
    /// `DRM_FORMAT_*`, for example NV12 = `fourcc('N','V','1','2')`.
    pub fourcc: u32,
    /// The DRM format modifier of all planes, None when the producer does not say.
    pub modifier: Option<u64>,
    pub planes: &'a [DmaPlane],
}

impl Gpu {
    fn yuv_programs(&self) -> Option<[(u32, i32, i32, i32); 2]> {
        *self.yuv.get_or_init(|| {
            let make = |source: &str| {
                let p = self.program(CStr::from_bytes_with_nul(source.as_bytes()).ok()?).ok()?;
                // SAFETY: the context is current; the program is linked.
                unsafe {
                    (self.gl.glUseProgram)(p.id);
                    for (unit, name) in [(0, c"u_texture"), (1, c"u_u"), (2, c"u_v")] {
                        (self.gl.glUniform1i)((self.gl.glGetUniformLocation)(p.id, name.as_ptr()), unit);
                    }
                }
                Some((p.id, p.u_x, p.u_y, p.u_size))
            };
            Some([make(NV12)?, make(I420)?])
        })
    }

    /// Draw a YUV frame: the part `src` (normalized) to the rectangle `dst` (pixels), like
    /// [`Gpu::quad`]. False when the shaders are not available.
    pub fn quad_yuv(&self, y: &Texture, chroma: Chroma, src: [f32; 4], dst: [f32; 4], alpha: f32) -> bool {
        let Some([nv12, i420]) = self.yuv_programs() else { return false };
        let (program, planes) = match chroma {
            Chroma::Nv12(uv) => (nv12, [Some(uv), None]),
            Chroma::I420(u, v) => (i420, [Some(u), Some(v)]),
        };
        let vertices = Self::quad_vertices(src, dst, alpha, false);
        self.pixel_program(program, &vertices);
        self.blend(alpha >= 1.0);
        // SAFETY: the context is current; six vertices were uploaded.
        unsafe {
            for (unit, plane) in planes.iter().enumerate() {
                if let Some(t) = plane {
                    (self.gl.glActiveTexture)(GL_TEXTURE0 + 1 + unit as u32);
                    (self.gl.glBindTexture)(GL_TEXTURE_2D, t.id);
                }
            }
            (self.gl.glActiveTexture)(GL_TEXTURE0);
            (self.gl.glBindTexture)(GL_TEXTURE_2D, y.id);
            (self.gl.glDrawArrays)(GL_TRIANGLES, 0, 6);
        }
        true
    }

    /// Import a DMABuf as a texture without copying it. NOT WRITTEN YET (video package).
    ///
    /// Wanted: `eglCreateImageKHR(EGL_LINUX_DMA_BUF_EXT)` from the planes
    /// (`EGL_EXT_image_dma_buf_import`, with `..._modifiers` when `modifier` is given), bound
    /// with `glEGLImageTargetTexture2DOES(GL_TEXTURE_EXTERNAL_OES)` (both looked up with
    /// `eglGetProcAddress`). The result is a [`super::Format::External`] texture, which
    /// [`Gpu::quad`] hands to `quad_external` below; the EGLImage goes into the texture's `keep`
    /// as a value that destroys it when dropped. Return an error where the extension is missing,
    /// so the caller uploads planes.
    pub fn import_dmabuf(self: &Rc<Self>, _buf: &DmaBuf) -> Result<Texture, String> {
        Err("DMABuf import is not written yet".into())
    }

    /// [`Gpu::quad`] for an imported DMABuf (needs a `samplerExternalOES` program). NOT WRITTEN
    /// YET: no such texture exists before `import_dmabuf` does.
    pub(super) fn quad_external(&self, _t: &Texture, _src: [f32; 4], _dst: [f32; 4], _alpha: f32) {}
}

#[cfg(test)]
mod tests {
    use super::super::{test_surface, Format};
    use super::*;

    /// BT.709 limited range: 16 is black, 235 white, and the red primary comes out red.
    #[test]
    fn converts_yuv_like_bt709_limited() {
        let Some((gpu, _, _conn)) = test_surface(16, 16) else { return };
        let check = |luma: u8, u: u8, v: u8, want: [u8; 3]| {
            let y = gpu.texture(2, 2, Format::Luma, Some(&[luma; 4])).unwrap();
            let uv = gpu.texture(1, 1, Format::LumaAlpha, Some(&[u, v])).unwrap();
            let (cu, cv) = (gpu.texture(1, 1, Format::Luma, Some(&[u])).unwrap(), gpu.texture(1, 1, Format::Luma, Some(&[v])).unwrap());
            for chroma in [Chroma::Nv12(&uv), Chroma::I420(&cu, &cv)] {
                gpu.clear([0.0, 1.0, 0.0]);
                assert!(gpu.quad_yuv(&y, chroma, [0.0, 0.0, 1.0, 1.0], [0.0, 0.0, 16.0, 16.0], 1.0));
                let got = &gpu.read()[..3];
                assert!(got.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 3), "Y{luma} U{u} V{v}: {got:?}, wanted {want:?}");
            }
        };
        check(16, 128, 128, [0, 0, 0]);
        check(235, 128, 128, [255, 255, 255]);
        check(63, 102, 240, [255, 0, 0]);
    }
}
