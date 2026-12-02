//! GLSL shaders in Shadertoy's format (`mainImage(out vec4, in vec2)`), on OpenGL. This is the
//! only place OpenGL is still used: the driver loads only while such a shader is shown. It
//! draws into its own child window over the monitor's surface.

use std::ffi::c_void;
use std::path::Path;
use std::time::Instant;

use crate::scene::{Area, Ctx, Pace, Scene};
use crate::win32::*;

const GL_FRAGMENT_SHADER: u32 = 0x8B30;
const GL_VERTEX_SHADER: u32 = 0x8B31;
const GL_COMPILE_STATUS: u32 = 0x8B81;
const GL_LINK_STATUS: u32 = 0x8B82;
const GL_LUMINANCE: u32 = 0x1909;
const GL_TEXTURE0: u32 = 0x84C0;

const VERTEX: &str = "#version 330\nvoid main() { vec2 p = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2); gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0); }\n";

const PRELUDE: &str = "#version 330\n\
uniform vec3 iResolution;\nuniform float iTime;\nuniform float iTimeDelta;\nuniform int iFrame;\nuniform float iFrameRate;\n\
uniform vec4 iMouse;\nuniform vec4 iDate;\nuniform float iSampleRate;\nuniform sampler2D iChannel0;\n\
uniform vec3 iChannelResolution[4];\nuniform float iChannelTime[4];\nout vec4 shadertoy_out;\n#line 1\n";

const MAIN: &str = "\nvoid main() { vec4 c = vec4(0.0, 0.0, 0.0, 1.0); mainImage(c, gl_FragCoord.xy); shadertoy_out = vec4(c.rgb, 1.0); }\n";

#[allow(clippy::type_complexity)]
struct Gl {
    create_shader: unsafe extern "system" fn(u32) -> u32,
    shader_source: unsafe extern "system" fn(u32, i32, *const *const u8, *const i32),
    compile_shader: unsafe extern "system" fn(u32),
    get_shader_iv: unsafe extern "system" fn(u32, u32, *mut i32),
    get_shader_info_log: unsafe extern "system" fn(u32, i32, *mut i32, *mut u8),
    create_program: unsafe extern "system" fn() -> u32,
    attach_shader: unsafe extern "system" fn(u32, u32),
    link_program: unsafe extern "system" fn(u32),
    get_program_iv: unsafe extern "system" fn(u32, u32, *mut i32),
    get_program_info_log: unsafe extern "system" fn(u32, i32, *mut i32, *mut u8),
    use_program: unsafe extern "system" fn(u32),
    get_uniform_location: unsafe extern "system" fn(u32, *const u8) -> i32,
    uniform1f: unsafe extern "system" fn(i32, f32),
    uniform1i: unsafe extern "system" fn(i32, i32),
    uniform3f: unsafe extern "system" fn(i32, f32, f32, f32),
    uniform4f: unsafe extern "system" fn(i32, f32, f32, f32, f32),
    gen_vertex_arrays: Option<unsafe extern "system" fn(i32, *mut u32)>,
    bind_vertex_array: Option<unsafe extern "system" fn(u32)>,
    active_texture: Option<unsafe extern "system" fn(u32)>,
    swap_interval: Option<unsafe extern "system" fn(i32) -> BOOL>,
}

unsafe fn proc<F: Copy>(name: &str) -> Option<F> {
    let n = format!("{name}\0");
    let f = wglGetProcAddress(n.as_ptr());
    match f as isize {
        -1 | 0..=3 => None,
        _ => Some(std::mem::transmute_copy::<*const c_void, F>(&f)),
    }
}

impl Gl {
    unsafe fn load() -> Result<Gl, String> {
        macro_rules! need {
            ($n:expr) => {
                proc($n).ok_or(concat!("OpenGL 3.3 fehlt (", $n, ")"))?
            };
        }
        Ok(Gl {
            create_shader: need!("glCreateShader"),
            shader_source: need!("glShaderSource"),
            compile_shader: need!("glCompileShader"),
            get_shader_iv: need!("glGetShaderiv"),
            get_shader_info_log: need!("glGetShaderInfoLog"),
            create_program: need!("glCreateProgram"),
            attach_shader: need!("glAttachShader"),
            link_program: need!("glLinkProgram"),
            get_program_iv: need!("glGetProgramiv"),
            get_program_info_log: need!("glGetProgramInfoLog"),
            use_program: need!("glUseProgram"),
            get_uniform_location: need!("glGetUniformLocation"),
            uniform1f: need!("glUniform1f"),
            uniform1i: need!("glUniform1i"),
            uniform3f: need!("glUniform3f"),
            uniform4f: need!("glUniform4f"),
            gen_vertex_arrays: proc("glGenVertexArrays"),
            bind_vertex_array: proc("glBindVertexArray"),
            active_texture: proc("glActiveTexture"),
            swap_interval: proc("wglSwapIntervalEXT"),
        })
    }

    unsafe fn shader(&self, kind: u32, src: &str) -> Result<u32, String> {
        let s = (self.create_shader)(kind);
        let ptr = src.as_ptr();
        let len = src.len() as i32;
        (self.shader_source)(s, 1, &ptr, &len);
        (self.compile_shader)(s);
        let mut ok = 0;
        (self.get_shader_iv)(s, GL_COMPILE_STATUS, &mut ok);
        if ok == 0 {
            let mut log = vec![0u8; 4096];
            let mut n = 0;
            (self.get_shader_info_log)(s, log.len() as i32, &mut n, log.as_mut_ptr());
            return Err(format!("GLSL: {}", String::from_utf8_lossy(&log[..n.max(0) as usize]).trim()));
        }
        Ok(s)
    }
}

pub struct GlslScene {
    title: String,
    hwnd: HWND,
    hdc: HDC,
    glrc: HGLRC,
    gl: Gl,
    program: u32,
    audio_tex: u32,
    uses_audio: bool,
    loc: [i32; 8],
    size: (u32, u32),
    start: Instant,
    last: Instant,
    frame: i32,
    mouse: [f32; 4],
}

const CHILD_CLASS: &str = "WindmillGlslSurface";

unsafe extern "system" fn child_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            ValidateRect(hwnd, std::ptr::null());
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

impl GlslScene {
    pub fn new(area: Area, path: &Path, title: &str) -> Result<Self, String> {
        let src = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        unsafe {
            let hinst = GetModuleHandleW(std::ptr::null());
            let class = wide(CHILD_CLASS);
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_OWNDC,
                lpfnWndProc: Some(child_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinst,
                hIcon: 0,
                hCursor: 0,
                hbrBackground: 0,
                lpszMenuName: std::ptr::null(),
                lpszClassName: class.as_ptr(),
                hIconSm: 0,
            };
            RegisterClassExW(&wc);
            let hwnd = CreateWindowExW(WS_EX_NOACTIVATE, class.as_ptr(), std::ptr::null(), WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS, 0, 0, area.w as i32, area.h as i32, area.hwnd, 0, hinst, std::ptr::null_mut());
            if hwnd == 0 {
                return Err("Fenster für den Shader fehlt".into());
            }
            let hdc = GetDC(hwnd);
            let pfd = PIXELFORMATDESCRIPTOR {
                nSize: std::mem::size_of::<PIXELFORMATDESCRIPTOR>() as u16,
                nVersion: 1,
                dwFlags: PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER | PFD_SUPPORT_COMPOSITION,
                cColorBits: 32,
                cAlphaBits: 8,
                ..Default::default()
            };
            let fmt = ChoosePixelFormat(hdc, &pfd);
            let glrc = if fmt != 0 && SetPixelFormat(hdc, fmt, &pfd) != 0 { wglCreateContext(hdc) } else { 0 };
            if glrc == 0 || wglMakeCurrent(hdc, glrc) == 0 {
                ReleaseDC(hwnd, hdc);
                DestroyWindow(hwnd);
                return Err("OpenGL-Kontext konnte nicht erstellt werden".into());
            }
            let fail = |e: String| -> Result<Self, String> {
                wglMakeCurrent(0, 0);
                wglDeleteContext(glrc);
                ReleaseDC(hwnd, hdc);
                DestroyWindow(hwnd);
                Err(e)
            };
            let gl = match Gl::load() {
                Ok(g) => g,
                Err(e) => return fail(e),
            };
            if let Some(f) = gl.swap_interval {
                f(0);
            }
            let vs = match gl.shader(GL_VERTEX_SHADER, VERTEX) {
                Ok(v) => v,
                Err(e) => return fail(e),
            };
            let fs = match gl.shader(GL_FRAGMENT_SHADER, &format!("{PRELUDE}{src}{MAIN}")) {
                Ok(v) => v,
                Err(e) => return fail(e),
            };
            let program = (gl.create_program)();
            (gl.attach_shader)(program, vs);
            (gl.attach_shader)(program, fs);
            (gl.link_program)(program);
            let mut ok = 0;
            (gl.get_program_iv)(program, GL_LINK_STATUS, &mut ok);
            if ok == 0 {
                let mut log = vec![0u8; 4096];
                let mut n = 0;
                (gl.get_program_info_log)(program, log.len() as i32, &mut n, log.as_mut_ptr());
                return fail(format!("GLSL: {}", String::from_utf8_lossy(&log[..n.max(0) as usize]).trim()));
            }
            if let (Some(gen), Some(bind)) = (gl.gen_vertex_arrays, gl.bind_vertex_array) {
                let mut vao = 0;
                gen(1, &mut vao);
                bind(vao);
            }
            let names = ["iResolution", "iTime", "iTimeDelta", "iFrame", "iMouse", "iDate", "iChannel0", "iFrameRate"];
            let mut loc = [-1; 8];
            for (l, n) in loc.iter_mut().zip(names) {
                *l = (gl.get_uniform_location)(program, format!("{n}\0").as_ptr());
            }
            let mut audio_tex = 0;
            glGenTextures(1, &mut audio_tex);
            glBindTexture(GL_TEXTURE_2D, audio_tex);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR as i32);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR as i32);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as i32);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as i32);
            glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
            let zeros = vec![0u8; 1024];
            glTexImage2D(GL_TEXTURE_2D, 0, GL_LUMINANCE as i32, 512, 2, 0, GL_LUMINANCE, GL_UNSIGNED_BYTE, zeros.as_ptr() as *const c_void);
            let now = Instant::now();
            Ok(GlslScene {
                title: title.to_string(),
                hwnd,
                hdc,
                glrc,
                gl,
                program,
                audio_tex,
                uses_audio: src.contains("iChannel0"),
                loc,
                size: (area.w, area.h),
                start: now,
                last: now,
                frame: 0,
                mouse: [0.0; 4],
            })
        }
    }
}

impl Scene for GlslScene {
    fn title(&self) -> String {
        self.title.clone()
    }

    fn pace(&self) -> Pace {
        Pace::Vsync(0)
    }

    fn own_window(&self) -> bool {
        true
    }

    fn wants_audio(&self) -> bool {
        self.uses_audio
    }

    fn resize(&mut self, w: u32, h: u32, _scale: f32) {
        if (w, h) != self.size {
            self.size = (w, h);
            unsafe { MoveWindow(self.hwnd, 0, 0, w as i32, h as i32, 0) };
        }
    }

    fn render(&mut self, ctx: &mut Ctx) -> Result<bool, String> {
        let (w, h) = (ctx.target.w, ctx.target.h);
        self.resize(w, h, ctx.scale);
        unsafe {
            wglMakeCurrent(self.hdc, self.glrc);
            glViewport(0, 0, w as i32, h as i32);
            let g = &self.gl;
            (g.use_program)(self.program);
            let t = (ctx.now - self.start).as_secs_f32();
            let dt = (ctx.now - self.last).as_secs_f32();
            self.last = ctx.now;
            (g.uniform3f)(self.loc[0], w as f32, h as f32, 1.0);
            (g.uniform1f)(self.loc[1], t);
            (g.uniform1f)(self.loc[2], dt);
            (g.uniform1i)(self.loc[3], self.frame);
            if let Some(m) = ctx.mouse {
                let (x, y) = (m.x, h as f32 - m.y);
                self.mouse = [x, y, if m.down { x } else { -x.abs() }, if m.down { y } else { -y.abs() }];
            }
            (g.uniform4f)(self.loc[4], self.mouse[0], self.mouse[1], self.mouse[2], self.mouse[3]);
            let mut st = SYSTEMTIME::default();
            GetLocalTime(&mut st);
            let secs = st.wHour as f32 * 3600.0 + st.wMinute as f32 * 60.0 + st.wSecond as f32 + st.wMilliseconds as f32 / 1000.0;
            (g.uniform4f)(self.loc[5], st.wYear as f32, st.wMonth as f32 - 1.0, st.wDay as f32, secs);
            (g.uniform1f)(self.loc[7], if dt > 0.0 { 1.0 / dt } else { 60.0 });
            if let Some(f) = g.active_texture {
                f(GL_TEXTURE0);
            }
            glBindTexture(GL_TEXTURE_2D, self.audio_tex);
            if let Some(a) = ctx.audio {
                let mut bytes = Vec::with_capacity(1024);
                bytes.extend(a.bins.iter().map(|v| (v * 255.0) as u8));
                bytes.extend(a.wave.iter().map(|v| (v * 255.0) as u8));
                bytes.resize(1024, 0);
                glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 512, 2, GL_LUMINANCE, GL_UNSIGNED_BYTE, bytes.as_ptr() as *const c_void);
            }
            (g.uniform1i)(self.loc[6], 0);
            glDisable(GL_BLEND);
            glDrawArrays(GL_TRIANGLES, 0, 3);
            SwapBuffers(self.hdc);
        }
        self.frame += 1;
        Ok(true)
    }

    fn gpu_changed(&mut self, _gpu: &std::rc::Rc<crate::gpu::Gpu>) -> Result<(), String> {
        Ok(())
    }
}

impl Drop for GlslScene {
    fn drop(&mut self) {
        unsafe {
            wglMakeCurrent(self.hdc, self.glrc);
            glDeleteTextures(1, &self.audio_tex);
            wglMakeCurrent(0, 0);
            wglDeleteContext(self.glrc);
            ReleaseDC(self.hwnd, self.hdc);
            DestroyWindow(self.hwnd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The example GLSL shader compiles and links (hidden window, never shown or activated).
    #[test]
    #[ignore]
    fn example_glsl_compiles() {
        unsafe {
            let hinst = GetModuleHandleW(std::ptr::null());
            let parent = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, wide("STATIC").as_ptr(), std::ptr::null(), WS_POPUP, 0, 0, 64, 64, 0, 0, hinst, std::ptr::null_mut());
            assert!(parent != 0);
            let dir = std::env::temp_dir().join(format!("windmill-glsl-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let file = dir.join("wellen.glsl");
            std::fs::write(&file, crate::library::EXAMPLE_GLSL).unwrap();
            let r = GlslScene::new(Area { w: 64, h: 64, scale: 1.0, hwnd: parent }, &file, "Wellen");
            let _ = std::fs::remove_dir_all(&dir);
            let scene = r.expect("GLSL");
            drop(scene);
            DestroyWindow(parent);
        }
    }
}
