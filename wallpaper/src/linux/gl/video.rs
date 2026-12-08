//! Video frames on the GPU (owned by the video package of issue #9): YUV planes converted in a
//! shader (BT.709, limited range, as the Windows video processor is told), and the import of
//! DMABufs from a decoder.
//!
//! A DMABuf is imported plane by plane where the driver can (Y as `R8`, the colour plane as
//! `GR88`), so uploaded and shared frames go through the same conversion. Layouts it only knows
//! as a whole are imported as an external texture, converted by the driver with the same
//! BT.709 limited-range hints.

use std::cell::OnceCell;
use std::ffi::{c_char, c_int, CStr};
use std::os::fd::RawFd;
use std::ptr::null_mut;
use std::rc::Rc;

use super::{dlopen, dlsym, Format, Gpu, Program, Ptr, Texture, GL_EXTENSIONS, GL_TEXTURE0, GL_TEXTURE_2D, GL_TEXTURE_EXTERNAL_OES, GL_TRIANGLES};

/// A `DRM_FORMAT_*` code.
pub const fn fourcc(code: &[u8; 4]) -> u32 {
    u32::from_le_bytes(*code)
}

pub const NV12: u32 = fourcc(b"NV12");
pub const P010: u32 = fourcc(b"P010");
pub const R8: u32 = fourcc(b"R8  ");
pub const GR88: u32 = fourcc(b"GR88");
pub const R16: u32 = fourcc(b"R16 ");
pub const GR1616: u32 = fourcc(b"GR32");

/// What a P010 sample must be multiplied with: 10 bits in the high end of 16, so that code 64
/// is the black of 8-bit 16 and 940 the white of 235.
pub const K_P010: f32 = 65535.0 / 65280.0;
/// The same for 10 bits in the low end (`I420_10LE`).
const K_I420_10: f32 = 65535.0 / 1020.0;

macro_rules! yuv_shader {
    ($samplers:literal, $luma:literal, $chroma:literal) => {
        concat!(
            "precision highp float;\n",
            "uniform sampler2D u_texture;\n",
            $samplers,
            "uniform float u_k;\n",
            "varying vec2 v_uv;\n",
            "varying vec4 v_color;\n",
            // The two bytes of a little-endian 16-bit sample, uploaded as two channels.
            "const vec2 W = vec2(255.0 / 65535.0, 65280.0 / 65535.0);\n",
            "void main() {\n",
            "    float y = (", $luma, " * u_k - 16.0 / 255.0) * (255.0 / 219.0);\n",
            "    vec2 c = (", $chroma, " * u_k - 128.0 / 255.0) * (255.0 / 224.0);\n",
            "    vec3 rgb = vec3(y + 1.5748 * c.y, y - 0.187324 * c.x - 0.468124 * c.y, y + 1.8556 * c.x);\n",
            "    gl_FragColor = vec4(clamp(rgb, 0.0, 1.0), 1.0) * v_color;\n",
            "}\n\0"
        )
    };
}

const SHADERS: [&str; 5] = [
    // NV12 uploaded: U in the first channel, V in the alpha.
    yuv_shader!("uniform sampler2D u_u;\n", "texture2D(u_texture, v_uv).r", "texture2D(u_u, v_uv).ra"),
    // NV12 or P010 imported: U and V in red and green.
    yuv_shader!("uniform sampler2D u_u;\n", "texture2D(u_texture, v_uv).r", "texture2D(u_u, v_uv).rg"),
    // I420.
    yuv_shader!("uniform sampler2D u_u;\nuniform sampler2D u_v;\n", "texture2D(u_texture, v_uv).r", "vec2(texture2D(u_u, v_uv).r, texture2D(u_v, v_uv).r)"),
    // P010 uploaded: Y as two bytes, U and V as two bytes each of an RGBA texel.
    yuv_shader!("uniform sampler2D u_u;\n", "dot(texture2D(u_texture, v_uv).ra, W)", "vec2(dot(texture2D(u_u, v_uv).rg, W), dot(texture2D(u_u, v_uv).ba, W))"),
    // I420 with 10 bits.
    yuv_shader!("uniform sampler2D u_u;\nuniform sampler2D u_v;\n", "dot(texture2D(u_texture, v_uv).ra, W)", "vec2(dot(texture2D(u_u, v_uv).ra, W), dot(texture2D(u_v, v_uv).ra, W))"),
];

const EXTERNAL_SHADER: &CStr = c"#extension GL_OES_EGL_image_external : require
precision highp float;
uniform samplerExternalOES u_texture;
varying vec2 v_uv;
varying vec4 v_color;
void main() {
    gl_FragColor = vec4(texture2D(u_texture, v_uv).rgb, 1.0) * v_color;
}";

/// The colour planes that go with a luma plane.
pub enum Chroma<'a> {
    /// One half-size [`Format::LumaAlpha`] texture: U in the first byte, V in the second.
    Nv12(&'a Texture),
    /// One half-size imported `GR88` or `GR1616` texture, with the factor of the samples
    /// (1 for 8 bits, [`K_P010`]).
    Rg(&'a Texture, f32),
    /// Two half-size [`Format::Luma`] textures, U then V.
    I420(&'a Texture, &'a Texture),
    /// 16 bits per sample: the luma texture is [`Format::LumaAlpha`], this one a half-size
    /// [`Format::Rgba`] one with U and V.
    P010(&'a Texture),
    /// 10 bits per sample in 16: luma, U and V all [`Format::LumaAlpha`].
    I42010(&'a Texture, &'a Texture),
}

/// One plane of a DMABuf.
#[derive(Clone, Copy)]
pub struct DmaPlane {
    /// Stays the caller's: EGL keeps its own reference after the import.
    pub fd: RawFd,
    pub offset: u32,
    pub stride: u32,
}

/// A frame (or one plane of it) in memory shared with a decoder.
pub struct DmaBuf<'a> {
    pub width: u32,
    pub height: u32,
    /// `DRM_FORMAT_*`.
    pub fourcc: u32,
    /// The DRM format modifier of all planes, None when the producer does not say.
    pub modifier: Option<u64>,
    pub planes: &'a [DmaPlane],
}

/// A kind of DMABuf this GPU can show.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DmaFormat {
    /// [`NV12`] or [`P010`].
    pub fourcc: u32,
    pub modifier: u64,
    /// Imported plane by plane (else whole, as an external texture).
    pub planes: bool,
}

// ---- the EGL extensions ------------------------------------------------------------------------

const EGL_EXTENSIONS: i32 = 0x3055;
const EGL_NONE: i32 = 0x3038;
const EGL_WIDTH: i32 = 0x3057;
const EGL_HEIGHT: i32 = 0x3056;
const EGL_LINUX_DMA_BUF_EXT: u32 = 0x3270;
const EGL_LINUX_DRM_FOURCC_EXT: i32 = 0x3271;
/// Per plane: fd, offset, pitch, modifier low, modifier high.
const PLANE_ATTRIBUTES: [[i32; 5]; 3] = [[0x3272, 0x3273, 0x3274, 0x3443, 0x3444], [0x3275, 0x3276, 0x3277, 0x3445, 0x3446], [0x3278, 0x3279, 0x327A, 0x3447, 0x3448]];
const EGL_YUV_COLOR_SPACE_HINT_EXT: i32 = 0x327B;
const EGL_SAMPLE_RANGE_HINT_EXT: i32 = 0x327C;
const EGL_ITU_REC709_EXT: i32 = 0x3280;
const EGL_YUV_NARROW_RANGE_EXT: i32 = 0x3283;

struct Extensions {
    create: unsafe extern "C" fn(Ptr, Ptr, u32, Ptr, *const i32) -> Ptr,
    destroy: unsafe extern "C" fn(Ptr, Ptr) -> u32,
    bind: unsafe extern "C" fn(u32, Ptr),
    formats: Vec<DmaFormat>,
    /// `EGL_EXT_image_dma_buf_import_modifiers`.
    modifiers: bool,
}

/// What the video functions of [`Gpu`] make once.
#[derive(Default)]
pub(super) struct State {
    yuv: [OnceCell<Option<(Program, i32)>>; 5],
    external: OnceCell<Option<Program>>,
    extensions: OnceCell<Option<Extensions>>,
}

/// An EGLImage, destroyed with the texture made from it.
struct Image {
    display: Ptr,
    image: Ptr,
    destroy: unsafe extern "C" fn(Ptr, Ptr) -> u32,
}

impl Drop for Image {
    fn drop(&mut self) {
        // SAFETY: our image of this display.
        unsafe { (self.destroy)(self.display, self.image) };
    }
}

impl Gpu {
    fn yuv_program(&self, index: usize) -> Option<(Program, i32)> {
        *self.video.yuv[index].get_or_init(|| {
            let p = self.program(CStr::from_bytes_with_nul(SHADERS[index].as_bytes()).ok()?).ok()?;
            // SAFETY: the context is current; the program is linked.
            unsafe {
                (self.gl.glUseProgram)(p.id);
                for (unit, name) in [(0, c"u_texture"), (1, c"u_u"), (2, c"u_v")] {
                    (self.gl.glUniform1i)((self.gl.glGetUniformLocation)(p.id, name.as_ptr()), unit);
                }
                Some((p, (self.gl.glGetUniformLocation)(p.id, c"u_k".as_ptr())))
            }
        })
    }

    /// Draw a YUV frame: the part `src` (normalized) to the rectangle `dst` (pixels), like
    /// [`Gpu::quad`]. False when the shaders are not available.
    pub fn quad_yuv(&self, y: &Texture, chroma: Chroma, src: [f32; 4], dst: [f32; 4], alpha: f32) -> bool {
        let (index, planes, k) = match chroma {
            Chroma::Nv12(uv) => (0, [Some(uv), None], 1.0),
            Chroma::Rg(uv, k) => (1, [Some(uv), None], k),
            Chroma::I420(u, v) => (2, [Some(u), Some(v)], 1.0),
            Chroma::P010(uv) => (3, [Some(uv), None], K_P010),
            Chroma::I42010(u, v) => (4, [Some(u), Some(v)], K_I420_10),
        };
        let Some((p, u_k)) = self.yuv_program(index) else { return false };
        let vertices = Self::quad_vertices(src, dst, alpha, false);
        self.pixel_program((p.id, p.u_x, p.u_y, p.u_size), &vertices);
        self.blend(alpha >= 1.0);
        // SAFETY: the context is current; six vertices were uploaded.
        unsafe {
            (self.gl.glUniform1f)(u_k, k);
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

    fn extensions(&self) -> Option<&Extensions> {
        self.video.extensions.get_or_init(|| self.load_extensions()).as_ref()
    }

    fn load_extensions(&self) -> Option<Extensions> {
        // SAFETY: RTLD_NOW; EGL is loaded already.
        let lib = unsafe { dlopen(c"libEGL.so.1".as_ptr(), 2) };
        let symbol = |name: &CStr| {
            // SAFETY: a loaded library and a NUL-terminated name.
            let p = unsafe { dlsym(lib, name.as_ptr()) };
            (!p.is_null()).then_some(p)
        };
        // SAFETY (all transmutes): the signatures of <EGL/egl.h> and the extension headers.
        let get_proc: unsafe extern "C" fn(*const c_char) -> Ptr = unsafe { std::mem::transmute(symbol(c"eglGetProcAddress")?) };
        let query_string: unsafe extern "C" fn(Ptr, i32) -> *const c_char = unsafe { std::mem::transmute(symbol(c"eglQueryString")?) };
        let text = |p: *const c_char| {
            // SAFETY: NULL or a static string of the driver.
            if p.is_null() { String::new() } else { unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned() }
        };
        // SAFETY: the display is initialized; the context is current.
        let (egl, gl) = unsafe { (text(query_string(self.display, EGL_EXTENSIONS)), text((self.gl.glGetString)(GL_EXTENSIONS))) };
        let has = |list: &str, name: &str| list.split(' ').any(|e| e == name);
        if !has(&egl, "EGL_EXT_image_dma_buf_import") || !has(&gl, "GL_OES_EGL_image") {
            return None;
        }
        let function = |name: &CStr| {
            // SAFETY: a NUL-terminated name.
            let p = unsafe { get_proc(name.as_ptr()) };
            (!p.is_null()).then_some(p)
        };
        let create = unsafe { std::mem::transmute::<Ptr, unsafe extern "C" fn(Ptr, Ptr, u32, Ptr, *const i32) -> Ptr>(function(c"eglCreateImageKHR")?) };
        let destroy = unsafe { std::mem::transmute::<Ptr, unsafe extern "C" fn(Ptr, Ptr) -> u32>(function(c"eglDestroyImageKHR")?) };
        let bind = unsafe { std::mem::transmute::<Ptr, unsafe extern "C" fn(u32, Ptr)>(function(c"glEGLImageTargetTexture2DOES")?) };
        let modifiers = has(&egl, "EGL_EXT_image_dma_buf_import_modifiers");
        let mut formats = Vec::new();
        if modifiers {
            type Query = unsafe extern "C" fn(Ptr, c_int, c_int, *mut u64, *mut u32, *mut c_int) -> u32;
            let query = unsafe { std::mem::transmute::<Ptr, Query>(function(c"eglQueryDmaBufModifiersEXT")?) };
            // The modifiers of a format, with whether it only works as an external texture.
            let of = |format: u32| -> Vec<(u64, bool)> {
                let mut n = 0;
                // SAFETY: first the number, then at most that many into buffers of that size.
                unsafe {
                    if query(self.display, format as c_int, 0, null_mut(), null_mut(), &mut n) == 0 || n <= 0 {
                        return Vec::new();
                    }
                    let mut list = vec![0u64; n as usize];
                    let mut external = vec![0u32; n as usize];
                    query(self.display, format as c_int, n, list.as_mut_ptr(), external.as_mut_ptr(), &mut n);
                    list.into_iter().zip(external).take(n.max(0) as usize).map(|(m, e)| (m, e != 0)).collect()
                }
            };
            let external_ok = has(&gl, "GL_OES_EGL_image_external");
            for (whole, luma, chroma) in [(NV12, R8, GR88), (P010, R16, GR1616)] {
                let (y, uv) = (of(luma), of(chroma));
                let by_plane: Vec<u64> = y.iter().filter(|(m, e)| !e && uv.iter().any(|(n, e)| n == m && !e)).map(|(m, _)| *m).collect();
                formats.extend(by_plane.iter().map(|&modifier| DmaFormat { fourcc: whole, modifier, planes: true }));
                if external_ok {
                    formats.extend(of(whole).into_iter().filter(|(m, _)| !by_plane.contains(m)).map(|(modifier, _)| DmaFormat { fourcc: whole, modifier, planes: false }));
                }
            }
        }
        Some(Extensions { create, destroy, bind, formats, modifiers })
    }

    /// The DMABuf layouts of video frames this GPU can show (empty: upload planes).
    pub fn dmabuf_formats(&self) -> &[DmaFormat] {
        self.extensions().map_or(&[], |e| &e.formats)
    }

    /// Import a DMABuf as a texture without copying it: `external` for a whole YUV frame (drawn
    /// by [`Gpu::quad`]), else for one plane of `R8`, `GR88`, `R16` or `GR1616`.
    pub fn import_dmabuf(self: &Rc<Self>, buf: &DmaBuf, external: bool) -> Result<Texture, String> {
        let ext = self.extensions().ok_or("the driver cannot import DMABufs")?;
        if buf.planes.is_empty() || buf.planes.len() > PLANE_ATTRIBUTES.len() {
            return Err("a DMABuf with an unexpected number of planes".into());
        }
        let mut a = vec![EGL_WIDTH, buf.width as i32, EGL_HEIGHT, buf.height as i32, EGL_LINUX_DRM_FOURCC_EXT, buf.fourcc as i32];
        for (plane, names) in buf.planes.iter().zip(PLANE_ATTRIBUTES) {
            a.extend([names[0], plane.fd, names[1], plane.offset as i32, names[2], plane.stride as i32]);
            match buf.modifier {
                Some(m) if ext.modifiers => a.extend([names[3], m as u32 as i32, names[4], (m >> 32) as u32 as i32]),
                // Without the extension only the plain layout can be described.
                Some(0) | None => {}
                Some(m) => return Err(format!("the driver cannot import modifier {m:#x}")),
            }
        }
        if external {
            a.extend([EGL_YUV_COLOR_SPACE_HINT_EXT, EGL_ITU_REC709_EXT, EGL_SAMPLE_RANGE_HINT_EXT, EGL_YUV_NARROW_RANGE_EXT]);
        }
        a.push(EGL_NONE);
        // SAFETY: no context and no client buffer, as the extension wants; the list is ended.
        let image = unsafe { (ext.create)(self.display, null_mut(), EGL_LINUX_DMA_BUF_EXT, null_mut(), a.as_ptr()) };
        if image.is_null() {
            // SAFETY: the display is initialized.
            let error = unsafe { (self.egl.eglGetError)() };
            return Err(format!("the DMABuf is not accepted (EGL error {error:#x})"));
        }
        let keep = Image { display: self.display, image, destroy: ext.destroy };
        let (target, format) = match (external, buf.fourcc) {
            (true, _) => (GL_TEXTURE_EXTERNAL_OES, Format::External),
            (false, GR88) => (GL_TEXTURE_2D, Format::LumaAlpha),
            (false, GR1616) => (GL_TEXTURE_2D, Format::Rgba),
            _ => (GL_TEXTURE_2D, Format::Luma),
        };
        let id = self.raw_texture(target);
        let texture = Texture { gpu: self.clone(), id, w: buf.width, h: buf.height, format, flipped: false, keep: Some(Box::new(keep)) };
        // SAFETY: the texture is bound to `target`; the image lives as long as the texture.
        unsafe {
            while (self.gl.glGetError)() != 0 {}
            (ext.bind)(target, image);
            let error = (self.gl.glGetError)();
            if error != 0 {
                return Err(format!("the DMABuf cannot be a texture (GL error {error:#x})"));
            }
        }
        Ok(texture)
    }

    /// [`Gpu::quad`] for an imported whole frame.
    pub(super) fn quad_external(&self, t: &Texture, src: [f32; 4], dst: [f32; 4], alpha: f32) {
        let Some(p) = *self.video.external.get_or_init(|| self.program(EXTERNAL_SHADER).ok()) else { return };
        let vertices = Self::quad_vertices(src, dst, alpha, false);
        self.pixel_program((p.id, p.u_x, p.u_y, p.u_size), &vertices);
        self.blend(alpha >= 1.0);
        // SAFETY: the context is current; six vertices were uploaded; the sampler is unit 0.
        unsafe {
            (self.gl.glBindTexture)(GL_TEXTURE_EXTERNAL_OES, t.id);
            (self.gl.glDrawArrays)(GL_TRIANGLES, 0, 6);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{test_surface, Blend};
    use super::*;

    fn pixel(gpu: &Gpu) -> [u8; 3] {
        let all = gpu.read();
        [all[0], all[1], all[2]]
    }

    fn close(got: [u8; 3], want: [u8; 3]) -> bool {
        got.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 3)
    }

    /// BT.709 limited range: 16 is black, 235 white, and the primaries come out pure. The same
    /// for 10 bits in either end of 16.
    #[test]
    fn converts_yuv_like_bt709_limited() {
        let Some((gpu, _, _conn)) = test_surface(16, 16) else { return };
        let all = [0.0, 0.0, 1.0, 1.0];
        let dst = [0.0, 0.0, 16.0, 16.0];
        let check = |luma: u8, u: u8, v: u8, want: [u8; 3]| {
            let tex = |w, f, data: &[u8]| gpu.texture(w, w, f, Some(data)).unwrap();
            let y = tex(2, Format::Luma, &[luma; 4]);
            let uv = tex(1, Format::LumaAlpha, &[u, v]);
            let (cu, cv) = (tex(1, Format::Luma, &[u]), tex(1, Format::Luma, &[v]));
            // 10 bits: the 8-bit code times 4, in the high bits (P010) or the low ones.
            let high = |c: u8| (u16::from(c) << 8).to_le_bytes();
            let low = |c: u8| (u16::from(c) << 2).to_le_bytes();
            let y_high = tex(2, Format::LumaAlpha, &high(luma).repeat(4));
            let y_low = tex(2, Format::LumaAlpha, &low(luma).repeat(4));
            let uv_high = tex(1, Format::Rgba, &[high(u), high(v)].concat());
            let (u_low, v_low) = (tex(1, Format::LumaAlpha, &low(u)), tex(1, Format::LumaAlpha, &low(v)));
            let cases = [
                ("NV12", &y, Chroma::Nv12(&uv)),
                ("I420", &y, Chroma::I420(&cu, &cv)),
                ("P010", &y_high, Chroma::P010(&uv_high)),
                ("I420_10", &y_low, Chroma::I42010(&u_low, &v_low)),
            ];
            for (name, y, chroma) in cases {
                gpu.clear([0.0, 1.0, 0.0]);
                assert!(gpu.quad_yuv(y, chroma, all, dst, 1.0));
                assert!(close(pixel(&gpu), want), "{name} Y{luma} U{u} V{v}: {:?}, wanted {want:?}", pixel(&gpu));
            }
        };
        check(16, 128, 128, [0, 0, 0]);
        check(235, 128, 128, [255, 255, 255]);
        check(63, 102, 240, [255, 0, 0]);
        check(173, 42, 26, [0, 255, 0]);
        check(32, 240, 118, [0, 0, 255]);
        check(126, 128, 128, [128, 128, 128]);
        // The imported colour planes have U and V in red and green.
        let y = gpu.texture(2, 2, Format::Luma, Some(&[63; 4])).unwrap();
        let uv = gpu.texture(1, 1, Format::Rgba, Some(&[102, 240, 0, 255])).unwrap();
        gpu.clear([0.0, 1.0, 0.0]);
        assert!(gpu.quad_yuv(&y, Chroma::Rg(&uv, 1.0), all, dst, 1.0));
        assert!(close(pixel(&gpu), [255, 0, 0]), "{:?}", pixel(&gpu));
        // A normal quad still works after the video programs.
        let white = gpu.texture(1, 1, Format::Rgba, Some(&[255; 4])).unwrap();
        gpu.quad(&white, all, dst, 1.0, Blend::Opaque);
        assert_eq!(pixel(&gpu), [255, 255, 255]);
    }

    #[test]
    fn drm_codes() {
        assert_eq!(NV12, 0x3231564e);
        assert_eq!(GR88, 0x38385247);
        assert_eq!(R8, 0x20203852);
    }

    /// On this kind of GPU there is a layout to import without copying.
    #[test]
    fn lists_dmabuf_layouts() {
        let Some((gpu, _, _conn)) = test_surface(16, 16) else { return };
        let formats = gpu.dmabuf_formats();
        eprintln!("DMABuf layouts: {formats:x?}");
        assert!(formats.iter().all(|f| f.fourcc == NV12 || f.fourcc == P010));
    }
}
