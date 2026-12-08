//! The wallpaper's meshes on the GPU: OpenGL ES 2 through EGL, as the Windows renderer does it
//! with Direct3D. The libraries are loaded when the program runs, so it needs no new crates and
//! still starts (with the software rasterizer) on a system without them.

use std::ffi::{c_char, c_int, c_ulong, c_void, CStr};
use std::ptr::{null, null_mut};

use crate::mesh::{Composite, Painter, Vertex};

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
    eglMakeCurrent(Ptr, Ptr, Ptr, Ptr) -> u32;
    eglSwapInterval(Ptr, i32) -> u32;
    eglSwapBuffers(Ptr, Ptr) -> u32;
    eglGetError() -> i32;
);

library!(Gles,
    glGetString(u32) -> *const c_char;
    glCreateShader(u32) -> u32;
    glShaderSource(u32, i32, *const *const c_char, *const i32);
    glCompileShader(u32);
    glGetShaderiv(u32, u32, *mut i32);
    glCreateProgram() -> u32;
    glAttachShader(u32, u32);
    glBindAttribLocation(u32, u32, *const c_char);
    glLinkProgram(u32);
    glGetProgramiv(u32, u32, *mut i32);
    glUseProgram(u32);
    glGetUniformLocation(u32, *const c_char) -> i32;
    glUniform2f(i32, f32, f32);
    glUniform3f(i32, f32, f32, f32);
    glGenBuffers(i32, *mut u32);
    glBindBuffer(u32, u32);
    glBufferData(u32, isize, *const c_void, u32);
    glVertexAttribPointer(u32, i32, u32, u8, i32, *const c_void);
    glEnableVertexAttribArray(u32);
    glGenTextures(i32, *mut u32);
    glBindTexture(u32, u32);
    glTexImage2D(u32, i32, i32, i32, i32, i32, u32, u32, *const c_void);
    glTexParameteri(u32, u32, i32);
    glViewport(i32, i32, i32, i32);
    glEnable(u32);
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
const GL_ARRAY_BUFFER: u32 = 0x8892;
const GL_STREAM_DRAW: u32 = 0x88E0;
const GL_FLOAT: u32 = 0x1406;
const GL_UNSIGNED_BYTE: u32 = 0x1401;
const GL_TRIANGLES: u32 = 4;
const GL_TEXTURE_2D: u32 = 0x0DE1;
const GL_RGBA: u32 = 0x1908;
const GL_LINEAR: i32 = 0x2601;
const GL_CLAMP_TO_EDGE: i32 = 0x812F;
const GL_BLEND: u32 = 0x0BE2;
const GL_ONE: u32 = 1;
const GL_ONE_MINUS_SRC_ALPHA: u32 = 0x0303;
const GL_DST_COLOR: u32 = 0x0306;
const GL_COLOR_BUFFER_BIT: u32 = 0x4000;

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

pub struct Gpu {
    egl: Egl,
    gl: Gles,
    display: Ptr,
    config: Ptr,
    context: Ptr,
    u_x: i32,
    u_y: i32,
    u_size: i32,
    white: u32,
    flash: u32,
    /// All meshes of one frame, uploaded in one piece.
    verts: Vec<Vertex>,
}

impl Gpu {
    /// Open the GPU for windows of the X visual `visual`. `flash` is the `size` x `size`
    /// texture of the flash sprite. Fails where only a software OpenGL is available: the own
    /// rasterizer is cheaper than that.
    pub fn new(visual: u32, flash: &[u8], size: usize) -> Result<Gpu, String> {
        assert_eq!(flash.len(), size * size * 4);
        let x = Xlib::load(c"libX11.so.6")?;
        let egl = Egl::load(c"libEGL.so.1")?;
        let gl = Gles::load(c"libGLESv2.so.2")?;
        // SAFETY (all blocks below): plain EGL and GL calls with the arguments their headers
        // ask for; every pointer outlives the call it is passed to.
        let (display, config, context) = unsafe {
            let x_display = (x.XOpenDisplay)(null());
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
        let mut gpu = Gpu { egl, gl, display, config, context, u_x: -1, u_y: -1, u_size: -1, white: 0, flash: 0, verts: Vec::new() };
        let renderer = gpu.renderer();
        if ["llvmpipe", "softpipe", "swrast"].iter().any(|s| renderer.contains(s)) {
            return Err(format!("OpenGL runs in software here ({renderer})"));
        }
        gpu.setup(flash, size)?;
        Ok(gpu)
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

    fn setup(&mut self, flash: &[u8], size: usize) -> Result<(), String> {
        let gl = &self.gl;
        // SAFETY: see `new`; the context is current.
        unsafe {
            let program = (gl.glCreateProgram)();
            for (kind, source) in [(GL_VERTEX_SHADER, VERTEX_SHADER), (GL_FRAGMENT_SHADER, FRAGMENT_SHADER)] {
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
            (gl.glUseProgram)(program);
            self.u_x = (gl.glGetUniformLocation)(program, c"u_x".as_ptr());
            self.u_y = (gl.glGetUniformLocation)(program, c"u_y".as_ptr());
            self.u_size = (gl.glGetUniformLocation)(program, c"u_size".as_ptr());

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

            // Untextured meshes sample a white pixel, so one shader draws everything.
            let texture = |px: &[u8], size: usize| {
                let mut id = 0;
                (gl.glGenTextures)(1, &mut id);
                (gl.glBindTexture)(GL_TEXTURE_2D, id);
                // MIN_FILTER, MAG_FILTER, WRAP_S, WRAP_T
                for (name, value) in [(0x2801, GL_LINEAR), (0x2800, GL_LINEAR), (0x2802, GL_CLAMP_TO_EDGE), (0x2803, GL_CLAMP_TO_EDGE)] {
                    (gl.glTexParameteri)(GL_TEXTURE_2D, name, value);
                }
                (gl.glTexImage2D)(GL_TEXTURE_2D, 0, GL_RGBA as i32, size as i32, size as i32, 0, GL_RGBA, GL_UNSIGNED_BYTE, px.as_ptr().cast());
                id
            };
            self.white = texture(&[255; 4], 1);
            // The flash sprite is white premultiplied: its channels are all equal.
            self.flash = texture(flash, size);
            (gl.glEnable)(GL_BLEND);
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

    /// Draw the painter's meshes into `s` (not yet visible: see `show`).
    pub fn draw(&mut self, s: Surface, p: &Painter) -> bool {
        // SAFETY: see `new`.
        unsafe {
            if (self.egl.eglMakeCurrent)(self.display, s.surface, s.surface, self.context) == 0 {
                return false;
            }
        }
        self.render(s.w, s.h, p);
        true
    }

    fn render(&mut self, w: usize, h: usize, p: &Painter) {
        self.verts.clear();
        let mut add = |verts: &[Vertex]| {
            let first = self.verts.len();
            self.verts.extend_from_slice(verts);
            (first as i32, verts.len() as i32)
        };
        let background = add(&p.background.verts);
        let stars = add(&p.stars.verts);
        let effects = add(&p.effects.verts);
        let flashes = add(&p.flashes.verts);
        let points = add(&p.points.verts);
        let overlay = add(&p.overlay.verts);

        let gl = &self.gl;
        let id = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        // SAFETY: see `new`; the ranges drawn lie inside the uploaded buffer.
        unsafe {
            (gl.glViewport)(0, 0, w as i32, h as i32);
            (gl.glClearColor)(0.0, 0.0, 0.0, 1.0);
            (gl.glClear)(GL_COLOR_BUFFER_BIT);
            (gl.glBufferData)(GL_ARRAY_BUFFER, std::mem::size_of_val(self.verts.as_slice()) as isize, self.verts.as_ptr().cast(), GL_STREAM_DRAW);
            (gl.glUniform2f)(self.u_size, p.width, p.height);
            let draw = |(first, count): (i32, i32), texture: u32, blend: Composite, m: [f32; 6]| {
                if count == 0 {
                    return;
                }
                let from = match blend {
                    Composite::Normal | Composite::Additive => GL_ONE,
                    Composite::Multiply => GL_DST_COLOR,
                };
                let to = if blend == Composite::Additive { GL_ONE } else { GL_ONE_MINUS_SRC_ALPHA };
                (gl.glBlendFunc)(from, to);
                (gl.glBindTexture)(GL_TEXTURE_2D, texture);
                (gl.glUniform3f)(self.u_x, m[0], m[2], m[4]);
                (gl.glUniform3f)(self.u_y, m[1], m[3], m[5]);
                (gl.glDrawArrays)(GL_TRIANGLES, first, count);
            };
            draw(background, self.white, Composite::Normal, id);
            draw(stars, self.white, Composite::Normal, id);
            for tr in &p.transforms {
                draw(effects, self.white, p.effect_blend, *tr);
                draw(flashes, self.flash, p.effect_blend, *tr);
                draw(points, self.white, p.point_blend, *tr);
            }
            draw(overlay, self.white, Composite::Normal, id);
        }
    }

    /// Show what `draw` drew into `s`.
    pub fn show(&self, s: Surface) -> bool {
        // SAFETY: see `new`.
        unsafe { (self.egl.eglSwapBuffers)(self.display, s.surface) != 0 }
    }

    /// What was drawn into `s`, as RGB rows from the top (tests and checks).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn read(&self, s: Surface) -> Vec<u8> {
        let mut rgba = vec![0u8; s.w * s.h * 4];
        // SAFETY: the buffer holds `w` x `h` RGBA pixels.
        unsafe { (self.gl.glReadPixels)(0, 0, s.w as i32, s.h as i32, GL_RGBA, GL_UNSIGNED_BYTE, rgba.as_mut_ptr().cast()) };
        rgba.chunks_exact(s.w * 4).rev().flat_map(|row| row.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]])).collect()
    }
}
