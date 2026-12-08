//! The user's own shaders: GLSL in Shadertoy's format (`mainImage(out vec4, in vec2)`), as on
//! Windows, and simple HLSL (`float4 mainImage(float2)`) through a few definitions that give the
//! HLSL names their GLSL meaning. Same inputs as on Windows; there is no audio capture on Linux,
//! so `iChannel0` and `iAudio` are silent.

use std::path::Path;
use std::rc::Rc;
use std::time::Instant;

use crate::i18n::tr;
use crate::linux::gl::effect::Effect;
use crate::linux::gl::{Format, Gpu, Texture};
use crate::linux::scene::{Ctx, Env, Pace, Scene};

const PRELUDE: &str = "#version 300 es\n\
precision highp float;\nprecision highp int;\n\
uniform vec3 iResolution;\nuniform float iTime;\nuniform float iTimeDelta;\nuniform int iFrame;\n\
uniform vec4 iMouse;\nuniform vec4 iDate;\nuniform sampler2D iChannel0;\n\
out vec4 shadertoy_out;\n";

const GLSL_INPUTS: &str = "uniform float iFrameRate;\nuniform float iSampleRate;\n\
uniform vec3 iChannelResolution[4];\nuniform float iChannelTime[4];\n";

const GLSL_MAIN: &str = "\nvoid main() { vec4 c = vec4(0.0, 0.0, 0.0, 1.0); mainImage(c, gl_FragCoord.xy); shadertoy_out = vec4(c.rgb, 1.0); }\n";

const HLSL_INPUTS: &str = "uniform vec4 iAudio[8];\nuniform vec4 iSun;\nuniform vec4 iParams;\n\
float iBand(int i) { return iAudio[i / 4][i % 4]; }\n\
#define static\n#define float2 vec2\n#define float3 vec3\n#define float4 vec4\n#define int2 ivec2\n\
#define int3 ivec3\n#define int4 ivec4\n#define float2x2 mat2\n#define float3x3 mat3\n#define float4x4 mat4\n\
#define lerp mix\n#define frac fract\n#define rsqrt inversesqrt\n#define ddx dFdx\n#define ddy dFdy\n\
#define atan2(y, x) atan(y, x)\n#define saturate(x) clamp(x, 0.0, 1.0)\n";

const HLSL_MAIN: &str = "\nvoid main() { shadertoy_out = vec4(mainImage(gl_FragCoord.xy).rgb, 1.0); }\n";

/// The complete fragment shader for the user's `body`. Line numbers in messages are the file's.
fn source(body: &str, hlsl: bool) -> String {
    let (inputs, main) = if hlsl { (HLSL_INPUTS, HLSL_MAIN) } else { (GLSL_INPUTS, GLSL_MAIN) };
    // Editors on Windows may start the file with a byte order mark.
    let body = body.trim_start_matches('\u{feff}');
    format!("{PRELUDE}{inputs}#line 1\n{body}{main}")
}

pub struct ShaderScene {
    title: String,
    effect: Effect,
    /// `iChannel0`: Shadertoy's 512x2 audio texture, silent.
    audio: Texture,
    /// iResolution, iTime, iTimeDelta, iFrame, iMouse, iDate, iFrameRate.
    at: [i32; 7],
    start: Instant,
    last: Instant,
    frame: i32,
    mouse: [f32; 4],
}

pub fn create(path: &Path, title: &str, env: &Env) -> Result<Box<dyn Scene>, String> {
    let gpu = env.gpu.ok_or_else(|| tr("Shader brauchen einen Grafikchip", "Shaders need a graphics chip").to_string())?;
    let body = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let hlsl = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("hlsl") || e.eq_ignore_ascii_case("fx"));
    Ok(Box::new(ShaderScene::new(gpu, &body, hlsl, title)?))
}

impl ShaderScene {
    fn new(gpu: &Rc<Gpu>, body: &str, hlsl: bool, title: &str) -> Result<ShaderScene, String> {
        let effect = gpu.effect(&source(body, hlsl)).map_err(|e| {
            let note = if hlsl { tr(" (unter Linux läuft nur einfaches HLSL)", " (only simple HLSL runs on Linux)") } else { "" };
            format!("{}{note}: {e}", tr("Shader lässt sich nicht übersetzen", "The shader does not compile"))
        })?;
        let at = ["iResolution", "iTime", "iTimeDelta", "iFrame", "iMouse", "iDate", "iFrameRate"].map(|n| effect.uniform(n));
        effect.bind();
        effect.set(effect.uniform("iSampleRate"), &[44100.0]);
        effect.set(effect.uniform("iChannelResolution[0]"), &[512.0, 2.0, 1.0]);
        let audio = gpu.texture(512, 2, Format::Luma, Some(&[0; 1024]))?;
        let now = Instant::now();
        Ok(ShaderScene { title: title.to_string(), effect, audio, at, start: now, last: now, frame: 0, mouse: [0.0; 4] })
    }
}

impl Scene for ShaderScene {
    fn title(&self) -> String {
        self.title.clone()
    }

    fn pace(&self) -> Pace {
        Pace::Vsync(0)
    }

    fn wants_mouse(&self) -> bool {
        true
    }

    fn render(&mut self, ctx: &mut Ctx) -> Result<bool, String> {
        let (w, h) = (ctx.area.w as f32, ctx.area.h as f32);
        let dt = ctx.now.saturating_duration_since(self.last).as_secs_f32();
        self.last = ctx.now;
        if let Some(m) = ctx.mouse {
            // Shadertoy: xy = position (y up), z/w > 0 while pressed.
            let (x, y) = (m.x, h - m.y);
            self.mouse = [x, y, if m.down { x } else { -x.abs() }, if m.down { y } else { -y.abs() }];
        }
        let e = &self.effect;
        let [resolution, time, delta, frame, mouse, date, rate] = self.at;
        e.bind();
        e.set(resolution, &[w, h, 1.0]);
        e.set(time, &[ctx.now.saturating_duration_since(self.start).as_secs_f32()]);
        e.set(delta, &[dt]);
        e.set_int(frame, self.frame);
        e.set(mouse, &self.mouse);
        e.set(date, &crate::linux::local_date());
        e.set(rate, &[if dt > 0.0 { 1.0 / dt } else { 60.0 }]);
        e.fill(&self.audio);
        self.frame = self.frame.wrapping_add(1);
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::linux::gl::test_surface;
    use crate::linux::scene::{Area, Mouse};

    #[test]
    fn the_examples_draw_and_a_broken_shader_reports_its_line() {
        let Some((gpu, _, _conn)) = test_surface(64, 36) else { return };
        for (body, hlsl) in [(crate::library::EXAMPLE_GLSL, false), (crate::library::EXAMPLE_HLSL, true)] {
            let mut scene = ShaderScene::new(&gpu, body, hlsl, "example").unwrap();
            gpu.clear([0.0, 0.0, 0.0]);
            let area = Area { w: 64, h: 36, scale: 1.0 };
            let mouse = Some(Mouse { x: 10.0, y: 10.0, down: true });
            scene.render(&mut Ctx { gpu: &gpu, area, now: Instant::now(), mouse, force: true }).unwrap();
            assert!(gpu.read().iter().any(|&c| c > 20), "all black (hlsl: {hlsl})");
        }
        let broken = "void mainImage(out vec4 c, in vec2 p) {\n    c = nothing;\n}\n";
        let error = ShaderScene::new(&gpu, broken, false, "broken").err().unwrap();
        assert!(error.contains("nothing") && error.contains("0:2"), "{error}");
    }
}
