//! A fragment shader over the whole window: what the shader wallpapers draw with.

use std::ffi::CString;
use std::ptr::null;
use std::rc::Rc;

use super::*;

const FILL_VERTEX: &str = "#version 300 es\nin vec2 a_pos;\nvoid main() { gl_Position = vec4(a_pos, 0.0, 1.0); }\n";

/// A linked program of its own, freed when dropped.
pub struct Effect {
    gpu: Rc<Gpu>,
    id: u32,
}

impl Gpu {
    /// Compile the GLSL ES 3.00 fragment shader `fragment`. The error is the driver's message.
    pub fn effect(self: &Rc<Self>, fragment: &str) -> Result<Effect, String> {
        let gl = &self.gl;
        let message = |log: &[u8], n: i32| String::from_utf8_lossy(&log[..(n.max(0) as usize).min(log.len())]).trim().to_string();
        // SAFETY: see `new`; the sources and the log buffer outlive the calls.
        unsafe {
            // Deleted again on every way out.
            let effect = Effect { gpu: self.clone(), id: (gl.glCreateProgram)() };
            for (kind, source) in [(GL_VERTEX_SHADER, FILL_VERTEX), (GL_FRAGMENT_SHADER, fragment)] {
                let source = CString::new(source).map_err(|_| "the file holds a NUL byte".to_string())?;
                let shader = (gl.glCreateShader)(kind);
                (gl.glShaderSource)(shader, 1, &source.as_ptr(), null());
                (gl.glCompileShader)(shader);
                (gl.glAttachShader)(effect.id, shader);
                // Only marked: it goes with the program.
                (gl.glDeleteShader)(shader);
                let mut ok = 0;
                (gl.glGetShaderiv)(shader, GL_COMPILE_STATUS, &mut ok);
                if ok == 0 {
                    let (mut log, mut n) = ([0u8; 2048], 0);
                    (gl.glGetShaderInfoLog)(shader, log.len() as i32, &mut n, log.as_mut_ptr().cast());
                    return Err(message(&log, n));
                }
            }
            (gl.glBindAttribLocation)(effect.id, 0, c"a_pos".as_ptr());
            (gl.glLinkProgram)(effect.id);
            let mut ok = 0;
            (gl.glGetProgramiv)(effect.id, GL_LINK_STATUS, &mut ok);
            if ok == 0 {
                let (mut log, mut n) = ([0u8; 2048], 0);
                (gl.glGetProgramInfoLog)(effect.id, log.len() as i32, &mut n, log.as_mut_ptr().cast());
                return Err(message(&log, n));
            }
            Ok(effect)
        }
    }
}

impl Effect {
    /// Where the uniform `name` is (-1: the shader does not use it, setting it does nothing).
    pub fn uniform(&self, name: &str) -> i32 {
        let name = CString::new(name).unwrap_or_default();
        // SAFETY: see `Gpu::new`.
        unsafe { (self.gpu.gl.glGetUniformLocation)(self.id, name.as_ptr()) }
    }

    /// Make this the program the `set_*` calls and `fill` work on.
    pub fn bind(&self) {
        // SAFETY: see `Gpu::new`.
        unsafe { (self.gpu.gl.glUseProgram)(self.id) };
    }

    pub fn set_int(&self, at: i32, v: i32) {
        // SAFETY: see `Gpu::new`.
        unsafe { (self.gpu.gl.glUniform1i)(at, v) };
    }

    pub fn set(&self, at: i32, v: &[f32]) {
        let gl = &self.gpu.gl;
        // SAFETY: see `Gpu::new`.
        unsafe {
            match *v {
                [a] => (gl.glUniform1f)(at, a),
                [a, b, c] => (gl.glUniform3f)(at, a, b, c),
                [a, b, c, d] => (gl.glUniform4f)(at, a, b, c, d),
                _ => {}
            }
        }
    }

    /// Run the shader for every pixel of the window, with `texture` on unit 0.
    pub fn fill(&self, texture: &Texture) {
        let v = |x: f32, y: f32| Vertex { x, y, ..Vertex::default() };
        let quad = [v(-1.0, -1.0), v(1.0, -1.0), v(-1.0, 1.0), v(-1.0, 1.0), v(1.0, -1.0), v(1.0, 1.0)];
        let gl = &self.gpu.gl;
        self.gpu.blend(true);
        // SAFETY: see `Gpu::new`; six vertices are uploaded and drawn.
        unsafe {
            (gl.glBindTexture)(GL_TEXTURE_2D, texture.id);
            (gl.glBufferData)(GL_ARRAY_BUFFER, std::mem::size_of_val(&quad) as isize, quad.as_ptr().cast(), GL_STREAM_DRAW);
            (gl.glDrawArrays)(GL_TRIANGLES, 0, 6);
        }
    }
}

impl Drop for Effect {
    fn drop(&mut self) {
        // SAFETY: the context is current on this thread for the life of the program.
        unsafe { (self.gpu.gl.glDeleteProgram)(self.id) };
    }
}
