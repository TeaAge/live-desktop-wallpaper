//! The GPU side of the Linux wallpaper: OpenGL ES 2 through EGL, as the Windows renderer does it
//! with Direct3D. The libraries are loaded when the program runs, so it needs no new crates and
//! still starts (with the software rasterizer) on a system without them.
//!
//! One context on one thread, shared by every window. Scenes get an `Rc<Gpu>`; the engine has
//! already called [`Gpu::begin`] for the window when a scene draws. Pixel coordinates have their
//! origin at the top left, texture coordinates run from 0 to 1 with row 0 (the top) first.
//!
//! Video frames (YUV planes, DMABuf import) are in [`video`].

use std::cell::{Cell, RefCell};
use std::ffi::{c_char, c_int, c_ulong, c_void, CStr};
use std::ptr::{null, null_mut};
use std::rc::Rc;

use crate::mesh::{flash_sprite, Composite, Painter, Vertex};

extern "C" {
    fn dlopen(file: *const c_char, mode: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
}

/// A table of C functions, looked up by name in one library.
macro_rules! library {
    ($table:ident, $($f:ident($($a:ty),*) $(-> $r:ty)?;)*) => {
        #[allow(non_snake_case)]
        struct $table {
            $($f: unsafe extern "C" fn($($a),*) $(-> $r)?,)*
        }

        impl $table {
            fn load(file: &CStr) -> Result<$table, String> {
                // SAFETY: RTLD_NOW; the library stays loaded for the life of the program.
                let lib = unsafe { dlopen(file.as_ptr(), 2) };
                if lib.is_null() {
                    return Err(format!("{} is not installed", file.to_string_lossy()));
                }
                Ok($table {
                    $($f: {
                        let name = concat!(stringify!($f), "\0");
                        // SAFETY: `name` is NUL-terminated.
                        let p = unsafe { dlsym(lib, name.as_ptr().cast()) };
                        if p.is_null() {
                            return Err(format!("{} lacks {}", file.to_string_lossy(), stringify!($f)));
                        }
                        // SAFETY: the signature is the one of the C header.
                        unsafe { std::mem::transmute::<*mut c_void, unsafe extern "C" fn($($a),*) $(-> $r)?>(p) }
                    },)*
                })
            }
        }
    };
}

pub mod effect;
pub mod video;

type Ptr = *mut c_void;

library!(Xlib,
    XOpenDisplay(*const c_char) -> Ptr;
);

library!(Egl,
    eglGetPlatformDisplay(u32, Ptr, *const isize) -> Ptr;
    eglInitialize(Ptr, *mut i32, *mut i32) -> u32;
    eglBindAPI(u32) -> u32;
    eglChooseConfig(Ptr, *const i32, *mut Ptr, i32, *mut i32) -> u32;
    eglGetConfigAttrib(Ptr, Ptr, i32, *mut i32) -> u32;
    eglCreateContext(Ptr, Ptr, Ptr, *const i32) -> Ptr;
    eglCreatePlatformWindowSurface(Ptr, Ptr, *mut c_ulong, *const isize) -> Ptr;
    eglDestroySurface(Ptr, Ptr) -> u32;
    eglMakeCurrent(Ptr, Ptr, Ptr, Ptr) -> u32;
    eglSwapInterval(Ptr, i32) -> u32;
    eglSwapBuffers(Ptr, Ptr) -> u32;
    eglGetError() -> i32;
);

library!(Gles,
    glGetString(u32) -> *const c_char;
    glGetIntegerv(u32, *mut i32);
    glGetError() -> u32;
    glCreateShader(u32) -> u32;
    glShaderSource(u32, i32, *const *const c_char, *const i32);
    glCompileShader(u32);
    glGetShaderiv(u32, u32, *mut i32);
    glCreateProgram() -> u32;
    glAttachShader(u32, u32);
    glBindAttribLocation(u32, u32, *const c_char);
    glLinkProgram(u32);
    glGetShaderInfoLog(u32, i32, *mut i32, *mut c_char);
    glGetProgramInfoLog(u32, i32, *mut i32, *mut c_char);
    glDeleteShader(u32);
    glDeleteProgram(u32);
    glUniform4f(i32, f32, f32, f32, f32);
    glGetProgramiv(u32, u32, *mut i32);
    glUseProgram(u32);
    glGetUniformLocation(u32, *const c_char) -> i32;
    glUniform1i(i32, i32);
    glUniform1f(i32, f32);
    glUniform2f(i32, f32, f32);
    glUniform3f(i32, f32, f32, f32);
    glGenBuffers(i32, *mut u32);
    glBindBuffer(u32, u32);
    glBufferData(u32, isize, *const c_void, u32);
    glVertexAttribPointer(u32, i32, u32, u8, i32, *const c_void);
    glEnableVertexAttribArray(u32);
    glGenTextures(i32, *mut u32);
    glDeleteTextures(i32, *const u32);
    glActiveTexture(u32);
    glBindTexture(u32, u32);
    glTexImage2D(u32, i32, i32, i32, i32, i32, u32, u32, *const c_void);
    glTexSubImage2D(u32, i32, i32, i32, i32, i32, u32, u32, *const c_void);
    glCopyTexSubImage2D(u32, i32, i32, i32, i32, i32, i32, i32);
    glTexParameteri(u32, u32, i32);
    glPixelStorei(u32, i32);
    glViewport(i32, i32, i32, i32);
    glEnable(u32);
    glDisable(u32);
    glBlendFunc(u32, u32);
    glClearColor(f32, f32, f32, f32);
    glClear(u32);
    glDrawArrays(u32, i32, i32);
    glReadPixels(i32, i32, i32, i32, u32, u32, *mut c_void);
);

const EGL_OPENGL_ES_API: u32 = 0x30A0;
const EGL_PLATFORM_X11: u32 = 0x31D5;
const EGL_NONE: i32 = 0x3038;
const EGL_SURFACE_TYPE: i32 = 0x3033;
const EGL_RENDERABLE_TYPE: i32 = 0x3040;
const EGL_RED_SIZE: i32 = 0x3024;
const EGL_GREEN_SIZE: i32 = 0x3023;
const EGL_BLUE_SIZE: i32 = 0x3022;
const EGL_NATIVE_VISUAL_ID: i32 = 0x302E;
const EGL_CONTEXT_CLIENT_VERSION: i32 = 0x3098;

const GL_VERTEX_SHADER: u32 = 0x8B31;
const GL_FRAGMENT_SHADER: u32 = 0x8B30;
const GL_COMPILE_STATUS: u32 = 0x8B81;
const GL_LINK_STATUS: u32 = 0x8B82;
const GL_RENDERER: u32 = 0x1F01;
const GL_EXTENSIONS: u32 = 0x1F03;
const GL_MAX_TEXTURE_SIZE: u32 = 0x0D33;
const GL_UNPACK_ALIGNMENT: u32 = 0x0CF5;
const GL_UNPACK_ROW_LENGTH_EXT: u32 = 0x0CF2;
const GL_ARRAY_BUFFER: u32 = 0x8892;
const GL_STREAM_DRAW: u32 = 0x88E0;
const GL_FLOAT: u32 = 0x1406;
const GL_UNSIGNED_BYTE: u32 = 0x1401;
const GL_TRIANGLES: u32 = 4;
const GL_TEXTURE_2D: u32 = 0x0DE1;
const GL_TEXTURE_EXTERNAL_OES: u32 = 0x8D65;
const GL_TEXTURE0: u32 = 0x84C0;
const GL_RGB: u32 = 0x1907;
const GL_RGBA: u32 = 0x1908;
const GL_LUMINANCE: u32 = 0x1909;
const GL_LUMINANCE_ALPHA: u32 = 0x190A;
const GL_LINEAR: i32 = 0x2601;
const GL_NEAREST: i32 = 0x2600;
const GL_CLAMP_TO_EDGE: i32 = 0x812F;
const GL_BLEND: u32 = 0x0BE2;
const GL_ONE: u32 = 1;
const GL_ONE_MINUS_SRC_ALPHA: u32 = 0x0303;
const GL_DST_COLOR: u32 = 0x0306;
const GL_COLOR_BUFFER_BIT: u32 = 0x4000;

const FLASH_SIZE: usize = 64;

/// `u_x` and `u_y` are the two rows of the affine transform of `raster::Frame::draw`.
const VERTEX_SHADER: &CStr = c"
attribute vec2 a_pos;
attribute vec2 a_uv;
attribute vec4 a_color;
uniform vec3 u_x;
uniform vec3 u_y;
uniform vec2 u_size;
varying vec2 v_uv;
varying vec4 v_color;
void main() {
    vec3 p = vec3(a_pos, 1.0);
    vec2 q = vec2(dot(u_x, p), dot(u_y, p)) / u_size * 2.0 - 1.0;
    gl_Position = vec4(q.x, -q.y, 0.0, 1.0);
    v_uv = a_uv;
    v_color = a_color;
}";

const FRAGMENT_SHADER: &CStr = c"
precision mediump float;
uniform sampler2D u_texture;
varying vec2 v_uv;
varying vec4 v_color;
void main() {
    gl_FragColor = v_color * texture2D(u_texture, v_uv);
}";

/// One window to draw into.
#[derive(Clone, Copy)]
pub struct Surface {
    surface: Ptr,
    w: usize,
    h: usize,
}

/// A linked shader program with the vertex shader's uniforms.
#[derive(Clone, Copy)]
struct Program {
    id: u32,
    u_x: i32,
    u_y: i32,
    u_size: i32,
}

/// The pixel layout of a [`Texture`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    /// 4 bytes per pixel, red first. Colours premultiplied with alpha.
    Rgba,
    /// 3 bytes per pixel (snapshots of a window).
    Rgb,
    /// 1 byte per pixel: a Y, U or V plane.
    Luma,
    /// 2 bytes per pixel: the interleaved UV plane of NV12.
    LumaAlpha,
    /// An imported DMABuf (`GL_TEXTURE_EXTERNAL_OES`): sampled only, never written.
    External,
}

impl Format {
    fn gl(self) -> u32 {
        match self {
            Format::Rgba | Format::External => GL_RGBA,
            Format::Rgb => GL_RGB,
            Format::Luma => GL_LUMINANCE,
            Format::LumaAlpha => GL_LUMINANCE_ALPHA,
        }
    }

    pub fn bytes(self) -> usize {
        match self {
            Format::Rgba | Format::External => 4,
            Format::Rgb => 3,
            Format::Luma => 1,
            Format::LumaAlpha => 2,
        }
    }
}

/// A texture on the GPU, freed when dropped.
pub struct Texture {
    gpu: Rc<Gpu>,
    id: u32,
    pub w: u32,
    pub h: u32,
    format: Format,
    /// Row 0 is the bottom (copied from a window).
    flipped: bool,
    /// Dropped with the texture: what an imported one needs to live (see [`video`]).
    #[allow(dead_code)] // only held until the texture is dropped
    keep: Option<Box<dyn std::any::Any>>,
}

impl Texture {
    fn target(&self) -> u32 {
        if self.format == Format::External {
            GL_TEXTURE_EXTERNAL_OES
        } else {
            GL_TEXTURE_2D
        }
    }

    /// Replace all pixels. `stride` is the number of bytes from one row of `data` to the next.
    /// False when `data` is too short for that (nothing is uploaded then).
    pub fn update(&self, data: &[u8], stride: usize) -> bool {
        let (w, h, bpp) = (self.w as usize, self.h as usize, self.format.bytes());
        if self.format == Format::External || stride < w * bpp || data.len() < stride * (h - 1) + w * bpp {
            return false;
        }
        let gl = &self.gpu.gl;
        let (format, w, h) = (self.format.gl(), w as i32, h as i32);
        // SAFETY: the context is current; `data` holds `h` rows of `stride` bytes (checked
        // above), and GL reads at most `w * bpp` bytes of each.
        unsafe {
            (gl.glBindTexture)(GL_TEXTURE_2D, self.id);
            let row = stride / bpp;
            if stride == w as usize * bpp {
                (gl.glTexSubImage2D)(GL_TEXTURE_2D, 0, 0, 0, w, h, format, GL_UNSIGNED_BYTE, data.as_ptr().cast());
            } else if self.gpu.row_length && stride % bpp == 0 {
                (gl.glPixelStorei)(GL_UNPACK_ROW_LENGTH_EXT, row as i32);
                (gl.glTexSubImage2D)(GL_TEXTURE_2D, 0, 0, 0, w, h, format, GL_UNSIGNED_BYTE, data.as_ptr().cast());
                (gl.glPixelStorei)(GL_UNPACK_ROW_LENGTH_EXT, 0);
            } else {
                for y in 0..h {
                    (gl.glTexSubImage2D)(GL_TEXTURE_2D, 0, 0, y, w, 1, format, GL_UNSIGNED_BYTE, data[y as usize * stride..].as_ptr().cast());
                }
            }
        }
        true
    }
}

impl Texture {
    /// Sample without smoothing from now on: pixel art stays crisp when it is scaled up.
    pub fn set_nearest(&self) {
        // SAFETY: see `Gpu::new`.
        unsafe {
            (self.gpu.gl.glBindTexture)(GL_TEXTURE_2D, self.id);
            // MIN_FILTER, MAG_FILTER
            for name in [0x2801, 0x2800] {
                (self.gpu.gl.glTexParameteri)(GL_TEXTURE_2D, name, GL_NEAREST);
            }
        }
    }
}

impl Drop for Texture {
    fn drop(&mut self) {
        // SAFETY: the context is current on this thread for the life of the program.
        unsafe { (self.gpu.gl.glDeleteTextures)(1, &self.id) };
    }
}

/// How a quad is put onto what is already there.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Blend {
    /// Replace (the texture's alpha is ignored; with `alpha` < 1 it blends anyway).
    Opaque,
    /// Premultiplied alpha over.
    #[allow(dead_code)] // for scenes with transparency
    Alpha,
}

pub struct Gpu {
    egl: Egl,
    gl: Gles,
    display: Ptr,
    config: Ptr,
    context: Ptr,
    mesh: Cell<Program>,
    /// What video frames need, made when the first one is drawn.
    video: video::State,
    white: Cell<u32>,
    flash: Cell<u32>,
    /// The size of the window being drawn into.
    size: Cell<(usize, usize)>,
    /// `GL_EXT_unpack_subimage`: rows with padding upload in one call.
    row_length: bool,
    max_texture: u32,
    /// All meshes of one frame, uploaded in one piece.
    verts: RefCell<Vec<Vertex>>,
}

impl Gpu {
    /// Open the GPU for windows of the X visual `visual`. Fails where only a software OpenGL is
    /// available: the own rasterizer is cheaper than that.
    pub fn new(visual: u32) -> Result<Rc<Gpu>, String> {
        Gpu::open(None, visual)
    }

    /// [`Gpu::new`] on the X display of this name (None: the one of `DISPLAY`).
    fn open(name: Option<&CStr>, visual: u32) -> Result<Rc<Gpu>, String> {
        let x = Xlib::load(c"libX11.so.6")?;
        let egl = Egl::load(c"libEGL.so.1")?;
        let gl = Gles::load(c"libGLESv2.so.2")?;
        // SAFETY (all blocks below): plain EGL and GL calls with the arguments their headers
        // ask for; every pointer outlives the call it is passed to.
        let (display, config, context) = unsafe {
            let x_display = (x.XOpenDisplay)(name.map_or(null(), CStr::as_ptr));
            if x_display.is_null() {
                return Err("cannot open the X display".into());
            }
            // Named explicitly: left to guess, Mesa takes the display for a Wayland one.
            let display = (egl.eglGetPlatformDisplay)(EGL_PLATFORM_X11, x_display, null());
            if display.is_null() || (egl.eglInitialize)(display, null_mut(), null_mut()) == 0 {
                return Err("EGL does not start".into());
            }
            (egl.eglBindAPI)(EGL_OPENGL_ES_API);
            // A window or pbuffer config for OpenGL ES 2 with 8 bits per colour.
            let wanted = [EGL_SURFACE_TYPE, 4, EGL_RENDERABLE_TYPE, 4, EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8, EGL_BLUE_SIZE, 8, EGL_NONE];
            let mut configs = [null_mut(); 256];
            let mut n = 0;
            (egl.eglChooseConfig)(display, wanted.as_ptr(), configs.as_mut_ptr(), configs.len() as i32, &mut n);
            let config = configs[..n.max(0) as usize].iter().copied().find(|&c| {
                let mut id = 0;
                (egl.eglGetConfigAttrib)(display, c, EGL_NATIVE_VISUAL_ID, &mut id);
                id as u32 == visual
            });
            let Some(config) = config else {
                return Err("no OpenGL configuration fits the screen".into());
            };
            let version = [EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE];
            let context = (egl.eglCreateContext)(display, config, null_mut(), version.as_ptr());
            if context.is_null() || (egl.eglMakeCurrent)(display, null_mut(), null_mut(), context) == 0 {
                return Err(format!("no OpenGL context (EGL error {:#x})", (egl.eglGetError)()));
            }
            (display, config, context)
        };
        let text = |name: u32| {
            // SAFETY: the context is current; the string is static in the driver.
            unsafe {
                let p = (gl.glGetString)(name);
                if p.is_null() {
                    String::new()
                } else {
                    CStr::from_ptr(p).to_string_lossy().into_owned()
                }
            }
        };
        let renderer = text(GL_RENDERER);
        // The tests run on a software OpenGL too: it is all that CI has.
        if !cfg!(test) && ["llvmpipe", "softpipe", "swrast"].iter().any(|s| renderer.contains(s)) {
            return Err(format!("OpenGL runs in software here ({renderer})"));
        }
        let row_length = text(GL_EXTENSIONS).split(' ').any(|e| e == "GL_EXT_unpack_subimage");
        let mut max = 0;
        // SAFETY: as above.
        unsafe { (gl.glGetIntegerv)(GL_MAX_TEXTURE_SIZE, &mut max) };
        let none = Program { id: 0, u_x: -1, u_y: -1, u_size: -1 };
        let gpu = Gpu {
            egl,
            gl,
            display,
            config,
            context,
            mesh: Cell::new(none),
            video: video::State::default(),
            white: Cell::new(0),
            flash: Cell::new(0),
            size: Cell::new((1, 1)),
            row_length,
            max_texture: max.max(2048) as u32,
            verts: RefCell::new(Vec::new()),
        };
        gpu.setup()?;
        Ok(Rc::new(gpu))
    }

    /// The name of the graphics chip as the driver reports it.
    pub fn renderer(&self) -> String {
        // SAFETY: the context is current; the string is static in the driver.
        unsafe {
            let p = (self.gl.glGetString)(GL_RENDERER);
            if p.is_null() {
                String::new()
            } else {
                CStr::from_ptr(p).to_string_lossy().into_owned()
            }
        }
    }

    /// The longest side a texture may have.
    pub fn max_texture(&self) -> u32 {
        self.max_texture
    }

    /// Link a program of the shared vertex shader and `fragment`.
    fn program(&self, fragment: &CStr) -> Result<Program, String> {
        let gl = &self.gl;
        // SAFETY: see `new`; the context is current.
        unsafe {
            let program = (gl.glCreateProgram)();
            for (kind, source) in [(GL_VERTEX_SHADER, VERTEX_SHADER), (GL_FRAGMENT_SHADER, fragment)] {
                let shader = (gl.glCreateShader)(kind);
                (gl.glShaderSource)(shader, 1, &source.as_ptr(), null());
                (gl.glCompileShader)(shader);
                let mut ok = 0;
                (gl.glGetShaderiv)(shader, GL_COMPILE_STATUS, &mut ok);
                if ok == 0 {
                    return Err("a shader does not compile".into());
                }
                (gl.glAttachShader)(program, shader);
            }
            for (i, name) in [c"a_pos", c"a_uv", c"a_color"].into_iter().enumerate() {
                (gl.glBindAttribLocation)(program, i as u32, name.as_ptr());
            }
            (gl.glLinkProgram)(program);
            let mut ok = 0;
            (gl.glGetProgramiv)(program, GL_LINK_STATUS, &mut ok);
            if ok == 0 {
                return Err("the shaders do not link".into());
            }
            Ok(Program {
                id: program,
                u_x: (gl.glGetUniformLocation)(program, c"u_x".as_ptr()),
                u_y: (gl.glGetUniformLocation)(program, c"u_y".as_ptr()),
                u_size: (gl.glGetUniformLocation)(program, c"u_size".as_ptr()),
            })
        }
    }

    /// A new texture of the driver, with linear filtering and clamped edges.
    fn raw_texture(&self, target: u32) -> u32 {
        let mut id = 0;
        // SAFETY: see `new`.
        unsafe {
            (self.gl.glGenTextures)(1, &mut id);
            (self.gl.glBindTexture)(target, id);
            // MIN_FILTER, MAG_FILTER, WRAP_S, WRAP_T
            for (name, value) in [(0x2801, GL_LINEAR), (0x2800, GL_LINEAR), (0x2802, GL_CLAMP_TO_EDGE), (0x2803, GL_CLAMP_TO_EDGE)] {
                (self.gl.glTexParameteri)(target, name, value);
            }
        }
        id
    }

    fn setup(&self) -> Result<(), String> {
        self.mesh.set(self.program(FRAGMENT_SHADER)?);
        let gl = &self.gl;
        // SAFETY: see `new`; the attribute pointers are offsets into the one buffer, which stays
        // bound for the life of the context.
        unsafe {
            let mut buffer = 0;
            (gl.glGenBuffers)(1, &mut buffer);
            (gl.glBindBuffer)(GL_ARRAY_BUFFER, buffer);
            let stride = std::mem::size_of::<Vertex>() as i32;
            (gl.glVertexAttribPointer)(0, 2, GL_FLOAT, 0, stride, std::mem::offset_of!(Vertex, x) as *const c_void);
            (gl.glVertexAttribPointer)(1, 2, GL_FLOAT, 0, stride, std::mem::offset_of!(Vertex, u) as *const c_void);
            (gl.glVertexAttribPointer)(2, 4, GL_UNSIGNED_BYTE, 1, stride, std::mem::offset_of!(Vertex, rgba) as *const c_void);
            for i in 0..3 {
                (gl.glEnableVertexAttribArray)(i);
            }
            (gl.glPixelStorei)(GL_UNPACK_ALIGNMENT, 1);

            // Untextured meshes sample a white pixel, so one shader draws everything.
            let texture = |px: &[u8], size: usize| {
                let id = self.raw_texture(GL_TEXTURE_2D);
                (gl.glTexImage2D)(GL_TEXTURE_2D, 0, GL_RGBA as i32, size as i32, size as i32, 0, GL_RGBA, GL_UNSIGNED_BYTE, px.as_ptr().cast());
                id
            };
            self.white.set(texture(&[255; 4], 1));
            // The flash sprite is white premultiplied: its channels are all equal.
            self.flash.set(texture(&flash_sprite(FLASH_SIZE), FLASH_SIZE));
        }
        Ok(())
    }

    /// A surface for the X window `window` of `w` x `h` pixels. The X server must already know
    /// the window (the surface uses its own connection).
    pub fn window(&self, window: u32, w: usize, h: usize) -> Result<Surface, String> {
        // SAFETY: see `new`.
        unsafe {
            let mut id = window as c_ulong;
            let surface = (self.egl.eglCreatePlatformWindowSurface)(self.display, self.config, &mut id, null());
            if surface.is_null() || (self.egl.eglMakeCurrent)(self.display, surface, surface, self.context) == 0 {
                return Err(format!("cannot draw into the window (EGL error {:#x})", (self.egl.eglGetError)()));
            }
            // The caller paces the frames; waiting for the screen would hang while hidden.
            (self.egl.eglSwapInterval)(self.display, 0);
            Ok(Surface { surface, w, h })
        }
    }

    /// Free the surface of a window that is about to be destroyed.
    pub fn destroy(&self, s: Surface) {
        // SAFETY: see `new`; the context stays current, without a surface.
        unsafe {
            (self.egl.eglMakeCurrent)(self.display, null_mut(), null_mut(), self.context);
            (self.egl.eglDestroySurface)(self.display, s.surface);
        }
    }

    /// Draw into `s` from now on.
    pub fn begin(&self, s: Surface) -> bool {
        // SAFETY: see `new`.
        unsafe {
            if (self.egl.eglMakeCurrent)(self.display, s.surface, s.surface, self.context) == 0 {
                return false;
            }
            (self.gl.glViewport)(0, 0, s.w as i32, s.h as i32);
        }
        self.size.set((s.w, s.h));
        true
    }

    /// The size in pixels of the window being drawn into.
    pub fn size(&self) -> (u32, u32) {
        let (w, h) = self.size.get();
        (w as u32, h as u32)
    }

    /// Fill the window with an opaque colour.
    pub fn clear(&self, rgb: [f32; 3]) {
        // SAFETY: see `new`.
        unsafe {
            (self.gl.glClearColor)(rgb[0], rgb[1], rgb[2], 1.0);
            (self.gl.glClear)(GL_COLOR_BUFFER_BIT);
        }
    }

    /// A `w` x `h` texture, filled from `data` (tightly packed rows) or left undefined.
    pub fn texture(self: &Rc<Self>, w: u32, h: u32, format: Format, data: Option<&[u8]>) -> Result<Texture, String> {
        if w == 0 || h == 0 || w > self.max_texture || h > self.max_texture || format == Format::External {
            return Err(format!("no texture of {w}x{h} pixels"));
        }
        if data.is_some_and(|d| d.len() < w as usize * h as usize * format.bytes()) {
            return Err("too few pixels for the texture".into());
        }
        let id = self.raw_texture(GL_TEXTURE_2D);
        let texture = Texture { gpu: self.clone(), id, w, h, format, flipped: false, keep: None };
        // SAFETY: see `new`; `data` is long enough (checked above).
        unsafe {
            while (self.gl.glGetError)() != 0 {}
            let pixels = data.map_or(null(), |d| d.as_ptr().cast());
            (self.gl.glTexImage2D)(GL_TEXTURE_2D, 0, format.gl() as i32, w as i32, h as i32, 0, format.gl(), GL_UNSIGNED_BYTE, pixels);
            let error = (self.gl.glGetError)();
            if error != 0 {
                return Err(format!("no texture of {w}x{h} pixels (GL error {error:#x})"));
            }
        }
        Ok(texture)
    }

    /// A copy of what is drawn in the current window now (for crossfades). Take it before `show`.
    pub fn snapshot(self: &Rc<Self>) -> Result<Texture, String> {
        let (w, h) = self.size();
        let t = self.snapshot_texture(w, h)?;
        self.snapshot_into(&t);
        Ok(t)
    }

    /// An empty texture of `w` x `h` pixels for [`Gpu::snapshot_into`] and [`Gpu::reduced`].
    pub fn snapshot_texture(self: &Rc<Self>, w: u32, h: u32) -> Result<Texture, String> {
        let mut t = self.texture(w, h, Format::Rgb, None)?;
        t.flipped = true;
        Ok(t)
    }

    /// Let `draw` fill the whole of a picture of `small`'s size instead of the window and keep it
    /// in `small` (made by [`Gpu::snapshot_texture`], not larger than the window). It overwrites
    /// the lower left corner of the window, so draw over all of it afterwards.
    pub fn reduced(&self, small: &Texture, draw: impl FnOnce()) {
        let (w, h) = self.size.get();
        // SAFETY: see `new`.
        unsafe { (self.gl.glViewport)(0, 0, small.w as i32, small.h as i32) };
        draw();
        self.snapshot_into(small);
        // SAFETY: see `new`.
        unsafe { (self.gl.glViewport)(0, 0, w as i32, h as i32) };
    }

    /// `snapshot` into a texture of an earlier call (the window must still have its size).
    pub fn snapshot_into(&self, t: &Texture) {
        // SAFETY: see `new`; the texture is at most as large as the window.
        unsafe {
            (self.gl.glBindTexture)(GL_TEXTURE_2D, t.id);
            (self.gl.glCopyTexSubImage2D)(GL_TEXTURE_2D, 0, 0, 0, 0, 0, t.w as i32, t.h as i32);
        }
    }

    /// The six vertices of a textured rectangle: `src` is the part of the texture (normalized
    /// left, top, right, bottom), `dst` where it goes (pixels, the same order).
    fn quad_vertices(src: [f32; 4], dst: [f32; 4], alpha: f32, flipped: bool) -> [Vertex; 6] {
        let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
        let (top, bottom) = if flipped { (1.0 - src[1], 1.0 - src[3]) } else { (src[1], src[3]) };
        let v = |x: usize, y: usize| Vertex {
            x: dst[x],
            y: dst[y],
            u: src[x],
            v: if y == 1 { top } else { bottom },
            rgba: [a; 4],
        };
        [v(0, 1), v(2, 1), v(0, 3), v(0, 3), v(2, 1), v(2, 3)]
    }

    /// Upload `vertices` and set the uniforms of `p` for pixel coordinates of the window.
    fn pixel_program(&self, p: (u32, i32, i32, i32), vertices: &[Vertex]) {
        let (w, h) = self.size.get();
        let (id, u_x, u_y, u_size) = p;
        // SAFETY: see `new`.
        unsafe {
            (self.gl.glUseProgram)(id);
            (self.gl.glUniform3f)(u_x, 1.0, 0.0, 0.0);
            (self.gl.glUniform3f)(u_y, 0.0, 1.0, 0.0);
            (self.gl.glUniform2f)(u_size, w as f32, h as f32);
            (self.gl.glBufferData)(GL_ARRAY_BUFFER, std::mem::size_of_val(vertices) as isize, vertices.as_ptr().cast(), GL_STREAM_DRAW);
        }
    }

    fn blend(&self, opaque: bool) {
        // SAFETY: see `new`.
        unsafe {
            if opaque {
                (self.gl.glDisable)(GL_BLEND);
            } else {
                (self.gl.glEnable)(GL_BLEND);
                (self.gl.glBlendFunc)(GL_ONE, GL_ONE_MINUS_SRC_ALPHA);
            }
        }
    }

    /// Draw the part `src` of an RGB(A) texture to the rectangle `dst` of the window. Imported
    /// DMABufs ([`Format::External`]) are drawn by [`video`].
    pub fn quad(&self, t: &Texture, src: [f32; 4], dst: [f32; 4], alpha: f32, blend: Blend) {
        if t.format == Format::External {
            return self.quad_external(t, src, dst, alpha);
        }
        let vertices = Self::quad_vertices(src, dst, alpha, t.flipped);
        let p = self.mesh.get();
        self.pixel_program((p.id, p.u_x, p.u_y, p.u_size), &vertices);
        self.blend(blend == Blend::Opaque && alpha >= 1.0);
        // SAFETY: see `new`; six vertices were uploaded.
        unsafe {
            (self.gl.glBindTexture)(t.target(), t.id);
            (self.gl.glDrawArrays)(GL_TRIANGLES, 0, 6);
        }
    }

    /// Clear the window to black and draw the painter's meshes over all of it (the windmill).
    pub fn meshes(&self, p: &Painter) {
        let mut all = self.verts.borrow_mut();
        all.clear();
        let mut add = |verts: &[Vertex]| {
            let first = all.len();
            all.extend_from_slice(verts);
            (first as i32, verts.len() as i32)
        };
        let background = add(&p.background.verts);
        let stars = add(&p.stars.verts);
        let effects = add(&p.effects.verts);
        let flashes = add(&p.flashes.verts);
        let points = add(&p.points.verts);
        let overlay = add(&p.overlay.verts);

        let gl = &self.gl;
        let program = self.mesh.get();
        let id = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        // SAFETY: see `new`; the ranges drawn lie inside the uploaded buffer.
        unsafe {
            (gl.glUseProgram)(program.id);
            self.clear([0.0, 0.0, 0.0]);
            (gl.glEnable)(GL_BLEND);
            (gl.glBufferData)(GL_ARRAY_BUFFER, std::mem::size_of_val(all.as_slice()) as isize, all.as_ptr().cast(), GL_STREAM_DRAW);
            (gl.glUniform2f)(program.u_size, p.width, p.height);
            let draw = |(first, count): (i32, i32), texture: u32, blend: Composite, m: [f32; 6]| {
                if count == 0 {
                    return;
                }
                self.composite(blend);
                (gl.glBindTexture)(GL_TEXTURE_2D, texture);
                (gl.glUniform3f)(program.u_x, m[0], m[2], m[4]);
                (gl.glUniform3f)(program.u_y, m[1], m[3], m[5]);
                (gl.glDrawArrays)(GL_TRIANGLES, first, count);
            };
            let (white, flash) = (self.white.get(), self.flash.get());
            draw(background, white, Composite::Normal, id);
            draw(stars, white, Composite::Normal, id);
            for tr in &p.transforms {
                draw(effects, white, p.effect_blend, *tr);
                draw(flashes, flash, p.effect_blend, *tr);
                draw(points, white, p.point_blend, *tr);
            }
            draw(overlay, white, Composite::Normal, id);
        }
    }

    /// How the next mesh goes onto what is there (blending must be on).
    fn composite(&self, blend: Composite) {
        let from = match blend {
            Composite::Normal | Composite::Additive => GL_ONE,
            Composite::Multiply => GL_DST_COLOR,
        };
        let to = if blend == Composite::Additive { GL_ONE } else { GL_ONE_MINUS_SRC_ALPHA };
        // SAFETY: see `new`.
        unsafe { (self.gl.glBlendFunc)(from, to) };
    }

    /// Draw a triangle list over what the window shows (the shared simulations). The positions
    /// lie in a space of `size` that covers the window, moved by `m` (`[a, b, c, d, e, f]` in
    /// canvas order). The vertex colours are multiplied with the flash sprite if `flash`.
    pub fn triangles(&self, vertices: &[Vertex], flash: bool, blend: Composite, m: [f32; 6], size: (f32, f32)) {
        if vertices.is_empty() {
            return;
        }
        let gl = &self.gl;
        let program = self.mesh.get();
        // SAFETY: see `new`; exactly the uploaded vertices are drawn.
        unsafe {
            (gl.glUseProgram)(program.id);
            (gl.glEnable)(GL_BLEND);
            self.composite(blend);
            (gl.glBindTexture)(GL_TEXTURE_2D, if flash { self.flash.get() } else { self.white.get() });
            (gl.glUniform3f)(program.u_x, m[0], m[2], m[4]);
            (gl.glUniform3f)(program.u_y, m[1], m[3], m[5]);
            (gl.glUniform2f)(program.u_size, size.0, size.1);
            (gl.glBufferData)(GL_ARRAY_BUFFER, std::mem::size_of_val(vertices) as isize, vertices.as_ptr().cast(), GL_STREAM_DRAW);
            (gl.glDrawArrays)(GL_TRIANGLES, 0, vertices.len() as i32);
        }
    }

    /// Show what was drawn into `s`.
    pub fn show(&self, s: Surface) -> bool {
        // SAFETY: see `new`.
        unsafe { (self.egl.eglSwapBuffers)(self.display, s.surface) != 0 }
    }

    /// What is drawn in the current window, as RGB rows from the top (tests and checks).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn read(&self) -> Vec<u8> {
        let (w, h) = self.size.get();
        let mut rgba = vec![0u8; w * h * 4];
        // SAFETY: the buffer holds `w` x `h` RGBA pixels.
        unsafe { (self.gl.glReadPixels)(0, 0, w as i32, h as i32, GL_RGBA, GL_UNSIGNED_BYTE, rgba.as_mut_ptr().cast()) };
        rgba.chunks_exact(w * 4).rev().flat_map(|row| row.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]])).collect()
    }
}

/// An unmapped window and the GPU on it, for tests: nothing appears on the screen. It is on a
/// private Xvfb, where Mesa draws in software; set `WINDMILL_TEST_REAL_GPU` to use the session's
/// display and graphics chip. None (with a message) where there is no X server or no OpenGL,
/// unless `WINDMILL_REQUIRE_GL` is set (CI): then that is a failure.
#[cfg(test)]
pub fn test_surface(w: usize, h: usize) -> Option<(Rc<Gpu>, Surface, x11rb::rust_connection::RustConnection)> {
    match try_test_surface(w, h) {
        Ok(surface) => Some(surface),
        Err(why) => {
            assert!(std::env::var_os("WINDMILL_REQUIRE_GL").is_none(), "no OpenGL for the test: {why}");
            eprintln!("skipped: {why}");
            None
        }
    }
}

#[cfg(test)]
fn try_test_surface(w: usize, h: usize) -> Result<(Rc<Gpu>, Surface, x11rb::rust_connection::RustConnection), String> {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{ConnectionExt, CreateWindowAux, WindowClass};
    let display = test_display()?;
    let (conn, num) = x11rb::connect(Some(&display)).map_err(|e| format!("no X display {display}: {e}"))?;
    let screen = &conn.setup().roots[num];
    let name = std::ffi::CString::new(display).map_err(|e| e.to_string())?;
    let gpu = Gpu::open(Some(&name), screen.root_visual)?;
    let win = conn.generate_id().unwrap();
    conn.create_window(0, win, screen.root, 0, 0, w as u16, h as u16, 0, WindowClass::INPUT_OUTPUT, 0, &CreateWindowAux::new()).unwrap();
    // An unmapped window has no pixels of its own on every server.
    conn.map_window(win).unwrap();
    conn.get_input_focus().unwrap().reply().unwrap();
    let surface = gpu.window(win, w, h)?;
    assert!(gpu.begin(surface));
    Ok((gpu, surface, conn))
}

/// The display the GPU tests draw on. One private server for all of them; it ends by itself when
/// the test process, and with it the last connection, is gone.
#[cfg(test)]
fn test_display() -> Result<String, String> {
    use std::io::BufRead as _;
    use std::process::{Command, Stdio};
    use std::sync::OnceLock;
    type Server = (String, x11rb::rust_connection::RustConnection);
    static SERVER: OnceLock<Result<Server, String>> = OnceLock::new();
    if std::env::var_os("WINDMILL_TEST_REAL_GPU").is_some() {
        return std::env::var("DISPLAY").map_err(|_| "DISPLAY is not set".to_string());
    }
    let server = SERVER.get_or_init(|| {
        // Xvfb picks a free number and writes it to the given descriptor once it is ready.
        let mut child = Command::new("Xvfb")
            .args(["-displayfd", "1", "-screen", "0", "1280x800x24", "-nolisten", "tcp", "-terminate"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Xvfb does not start: {e}"))?;
        let mut number = String::new();
        let out = child.stdout.take().ok_or("no pipe to Xvfb")?;
        std::io::BufReader::new(out).read_line(&mut number).map_err(|e| e.to_string())?;
        let display = format!(":{}", number.trim().parse::<u32>().map_err(|_| "Xvfb names no display".to_string())?);
        // Held for good: with no connection left the server would end.
        let (conn, _) = x11rb::connect(Some(&display)).map_err(|e| format!("no X display {display}: {e}"))?;
        Ok((display, conn))
    });
    server.as_ref().map(|s| s.0.clone()).map_err(Clone::clone)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quads_map_the_source_onto_the_destination() {
        let v = Gpu::quad_vertices([0.25, 0.0, 0.75, 1.0], [10.0, 20.0, 110.0, 70.0], 1.0, false);
        assert_eq!((v[0].x, v[0].y, v[0].u, v[0].v), (10.0, 20.0, 0.25, 0.0));
        assert_eq!((v[5].x, v[5].y, v[5].u, v[5].v), (110.0, 70.0, 0.75, 1.0));
        assert_eq!(v[0].rgba, [255; 4]);
        // A snapshot is stored bottom up.
        let v = Gpu::quad_vertices([0.0, 0.0, 1.0, 1.0], [0.0, 0.0, 1.0, 1.0], 0.5, true);
        assert_eq!((v[0].v, v[5].v, v[0].rgba), (1.0, 0.0, [128; 4]));
    }

    /// Textures, quads, strides and snapshots on the real GPU.
    #[test]
    fn draws_textures_and_snapshots() {
        let Some((gpu, _, _conn)) = test_surface(64, 32) else { return };
        // Left half red, right half blue, with padding at the end of each row.
        let (red, blue) = ([255u8, 0, 0, 255], [0u8, 0, 255, 255]);
        let tex = gpu.texture(2, 2, Format::Rgba, None).unwrap();
        let row: Vec<u8> = [red, blue, [9; 4]].concat();
        assert!(tex.update(&[row.clone(), row].concat(), 12));
        assert!(!tex.update(&[0; 4], 8), "too little data is refused");
        gpu.clear([0.0, 1.0, 0.0]);
        gpu.quad(&tex, [0.0, 0.0, 1.0, 1.0], [0.0, 0.0, 64.0, 16.0], 1.0, Blend::Opaque);
        let px = |rgb: &[u8], x: usize, y: usize| [rgb[(y * 64 + x) * 3], rgb[(y * 64 + x) * 3 + 1], rgb[(y * 64 + x) * 3 + 2]];
        let first = gpu.read();
        assert_eq!(px(&first, 2, 2), [255, 0, 0]);
        assert_eq!(px(&first, 61, 2), [0, 0, 255]);
        assert_eq!(px(&first, 2, 30), [0, 255, 0], "the destination is at the top");
        // The snapshot, drawn back over black at half strength, is upright.
        let snap = gpu.snapshot().unwrap();
        gpu.clear([0.0, 0.0, 0.0]);
        gpu.quad(&snap, [0.0, 0.0, 1.0, 1.0], [0.0, 0.0, 64.0, 32.0], 0.5, Blend::Opaque);
        let half = gpu.read();
        assert!(px(&half, 2, 2)[0].abs_diff(128) <= 1, "{:?}", px(&half, 2, 2));
        assert!(px(&half, 2, 30)[1].abs_diff(128) <= 1, "{:?}", px(&half, 2, 30));
    }
}
