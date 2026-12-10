//! Shader wallpapers: the built-in ones (in `shader_builtins.rs`) and the user's own, GLSL in
//! Shadertoy's format (`mainImage(out vec4, in vec2)`), as on
//! Windows, and simple HLSL (`float4 mainImage(float2)`) through a few definitions that give the
//! HLSL names their GLSL meaning. Same inputs as on Windows; there is no audio capture on Linux,
//! so `iChannel0` and `iAudio` are silent.

use std::path::Path;
use std::rc::Rc;
use std::time::Instant;

use crate::i18n::tr;
use crate::linux::gl::effect::Effect;
use crate::linux::gl::{Blend, Format, Gpu, Texture};
use crate::linux::scene::{Ctx, Env, Pace, Scene};
use crate::settings::Settings;

#[path = "shader_builtins.rs"]
mod builtins;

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
    /// Frames per second at most (0: as the setting says).
    fps: u32,
    /// The user's shaders may follow the pointer; the built-in ones do not.
    follows_mouse: bool,
    /// Soft pictures are computed at this share of the window's size and scaled up.
    resolution: f32,
    small: Option<Texture>,
    /// `iTime` starts over after this many seconds: as a large `f32` it gets coarse.
    wrap: Option<f64>,
    /// Where `iSun` is, and the latitude and longitude it is computed for.
    sun: Option<(i32, (f64, f64))>,
}

/// A built-in shader wallpaper, or None if `name` is not one.
pub fn builtin(name: &str, env: &Env) -> Option<Result<Box<dyn Scene>, String>> {
    let known = ["mandelbrot", "himmel", "polarlicht", "plasma"].contains(&name);
    known.then(|| {
        let gpu = env.gpu.ok_or_else(needs_chip)?;
        Ok(Box::new(ShaderScene::builtin(gpu, name, env.settings)?) as Box<dyn Scene>)
    })
}

fn needs_chip() -> String {
    tr("Shader brauchen einen Grafikchip", "Shaders need a graphics chip").to_string()
}

/// Latitude and longitude from the settings, else estimated: longitude from the time zone,
/// latitude 50° (central Europe).
fn location(settings: &Settings) -> (f64, f64) {
    let longitude = settings.longitude.unwrap_or_else(|| crate::linux::utc_offset_hours() * 15.0);
    (settings.latitude.unwrap_or(50.0), longitude)
}

/// Sun elevation and azimuth (radians) at `unix` seconds for `lat`/`lon` in degrees, as on
/// Windows.
fn sun_position(unix: f64, lat: f64, lon: f64) -> (f64, f64) {
    let d = unix / 86400.0 - 10957.5; // days since J2000
    let rad = std::f64::consts::PI / 180.0;
    let g = (357.529 + 0.985_600_28 * d) * rad;
    let q = 280.459 + 0.985_647_36 * d;
    let l = (q + 1.915 * g.sin() + 0.020 * (2.0 * g).sin()) * rad;
    let e = (23.439 - 0.000_000_36 * d) * rad;
    let ra = (e.cos() * l.sin()).atan2(l.cos());
    let dec = (e.sin() * l.sin()).asin();
    let gmst = (18.697_374_558 + 24.065_709_824_419_08 * d).rem_euclid(24.0);
    let h = (gmst * 15.0 + lon) * rad - ra;
    let lat = lat * rad;
    let elevation = (lat.sin() * dec.sin() + lat.cos() * dec.cos() * h.cos()).asin();
    let azimuth = (-h.sin()).atan2(dec.tan() * lat.cos() - lat.sin() * h.cos());
    (elevation, azimuth)
}

pub fn create(path: &Path, title: &str, env: &Env) -> Result<Box<dyn Scene>, String> {
    let gpu = env.gpu.ok_or_else(needs_chip)?;
    let body = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let hlsl = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("hlsl") || e.eq_ignore_ascii_case("fx"));
    Ok(Box::new(ShaderScene::new(gpu, &body, hlsl, title)?))
}

impl ShaderScene {
    fn builtin(gpu: &Rc<Gpu>, name: &str, settings: &Settings) -> Result<ShaderScene, String> {
        // The sky moves too slowly to need more than 20 frames a second.
        let (body, fps) = match name {
            "mandelbrot" => (builtins::MANDELBROT, 0),
            "himmel" => (builtins::SKY, 20),
            "polarlicht" => (builtins::AURORA, 0),
            _ => (builtins::PLASMA, 0),
        };
        let title = crate::library::builtin_title(name).unwrap_or_default();
        let mut scene = ShaderScene::new(gpu, body, false, &title)?;
        scene.fps = fps;
        scene.follows_mouse = false;
        // The zoom has fine detail; the others are soft.
        scene.resolution = if name == "mandelbrot" { 1.0 } else { 0.5 };
        // It repeats every 20 s.
        scene.wrap = (name == "mandelbrot").then_some(240.0);
        if name == "himmel" {
            scene.sun = Some((scene.effect.uniform("iSun"), location(settings)));
        }
        Ok(scene)
    }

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
        let title = title.to_string();
        Ok(ShaderScene { title, effect, audio, at, start: now, last: now, frame: 0, mouse: [0.0; 4], fps: 0, follows_mouse: true, resolution: 1.0, small: None, wrap: None, sun: None })
    }

    /// Set the inputs for a picture of `w` x `h` pixels and compute it.
    fn fill(&self, ctx: &Ctx, w: u32, h: u32, dt: f32) {
        let e = &self.effect;
        let [resolution, time, delta, frame, mouse, date, rate] = self.at;
        let secs = ctx.now.saturating_duration_since(self.start).as_secs_f64();
        e.bind();
        e.set(resolution, &[w as f32, h as f32, 1.0]);
        e.set(time, &[self.wrap.map_or(secs, |wrap| secs.rem_euclid(wrap)) as f32]);
        e.set(delta, &[dt]);
        e.set_int(frame, self.frame);
        e.set(mouse, &self.mouse);
        let today = crate::linux::local_date();
        e.set(date, &today);
        e.set(rate, &[if dt > 0.0 { 1.0 / dt } else { 60.0 }]);
        if let Some((at, (lat, lon))) = self.sun {
            let (elevation, azimuth) = sun_position(crate::linux::unix_now(), lat, lon);
            e.set(at, &[elevation as f32, azimuth as f32, today[3] / 86400.0, lat as f32]);
        }
        e.fill(&self.audio);
    }
}

impl Scene for ShaderScene {
    fn title(&self) -> String {
        self.title.clone()
    }

    fn pace(&self) -> Pace {
        Pace::Vsync(self.fps)
    }

    fn wants_mouse(&self) -> bool {
        self.follows_mouse
    }

    fn settings_changed(&mut self, _old: &Settings, new: &Settings) {
        if let Some((_, place)) = &mut self.sun {
            *place = location(new);
        }
    }

    fn render(&mut self, ctx: &mut Ctx) -> Result<bool, String> {
        let (w, h) = (ctx.area.w, ctx.area.h);
        let dt = ctx.now.saturating_duration_since(self.last).as_secs_f32();
        self.last = ctx.now;
        if let Some(m) = ctx.mouse {
            // Shadertoy: xy = position (y up), z/w > 0 while pressed.
            let (x, y) = (m.x, h as f32 - m.y);
            self.mouse = [x, y, if m.down { x } else { -x.abs() }, if m.down { y } else { -y.abs() }];
        }
        if self.resolution < 1.0 {
            let share = |side: u32| ((side as f32 * self.resolution) as u32).max(1);
            let (sw, sh) = (share(w), share(h));
            let small = match self.small.take() {
                Some(t) if (t.w, t.h) == (sw, sh) => t,
                _ => ctx.gpu.snapshot_texture(sw, sh)?,
            };
            ctx.gpu.reduced(&small, || self.fill(ctx, sw, sh, dt));
            ctx.gpu.quad(&small, [0.0, 0.0, 1.0, 1.0], [0.0, 0.0, w as f32, h as f32], 1.0, Blend::Opaque);
            self.small = Some(small);
        } else {
            self.fill(ctx, w, h, dt);
        }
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
    fn sun_is_high_at_noon_in_summer_and_below_at_midnight() {
        // 2024-06-21 12:00 UTC at 0° longitude, 50° north: about 63.4° high.
        let noon = 1_718_971_200.0;
        let (el, _) = sun_position(noon, 50.0, 0.0);
        assert!((el.to_degrees() - 63.4).abs() < 1.0, "{}", el.to_degrees());
        let (el, _) = sun_position(noon + 12.0 * 3600.0, 50.0, 0.0);
        assert!(el.to_degrees() < -10.0);
    }

    /// The built-in shader after two seconds' worth of frames, as RGB.
    fn picture(gpu: &Rc<Gpu>, name: &str, settings: &Settings) -> Vec<u8> {
        let mut scene = ShaderScene::builtin(gpu, name, settings).unwrap_or_else(|e| panic!("{name}: {e}"));
        // The Mandelbrot zoom fades in over its first sixty frames.
        scene.frame = 120;
        gpu.clear([1.0, 0.0, 1.0]);
        let (w, h) = gpu.size();
        let area = Area { w, h, scale: 1.0 };
        scene.render(&mut Ctx { gpu, area, now: Instant::now(), mouse: None, force: true }).unwrap();
        gpu.read()
    }

    #[test]
    fn the_built_in_shaders_fill_the_window() {
        let (w, h) = (96usize, 54usize);
        let Some((gpu, _, _conn)) = test_surface(w, h) else { return };
        for name in ["mandelbrot", "himmel", "polarlicht", "plasma"] {
            let px = picture(&gpu, name, &Settings::default());
            let colours = px.chunks_exact(3).collect::<std::collections::HashSet<_>>().len();
            assert!(colours > 20, "{name}: only {colours} colours");
            // Nothing is left of what was there before, also where a shader is computed small.
            assert!(!px.chunks_exact(3).any(|p| p == [255, 0, 255]), "{name} leaves a part of the window undrawn");
            // The top row is drawn from the picture, not stretched from one corner of it.
            assert!(px[..w * 3] != px[(h - 1) * w * 3..], "{name}");
        }
    }

    #[test]
    fn the_sky_is_light_at_noon_and_dark_at_midnight() {
        let Some((gpu, _, _conn)) = test_surface(96, 54) else { return };
        // The longitude where the sun stands highest right now, on the equator.
        let utc_hours = crate::linux::unix_now() / 3600.0 % 24.0;
        let noon = (12.0 - utc_hours) * 15.0;
        let brightness = |longitude: f64| {
            let settings = Settings { latitude: Some(0.0), longitude: Some((longitude + 540.0).rem_euclid(360.0) - 180.0), ..Settings::default() };
            let px = picture(&gpu, "himmel", &settings);
            px.iter().map(|&c| u64::from(c)).sum::<u64>() / px.len() as u64
        };
        let (day, night) = (brightness(noon), brightness(noon + 180.0));
        assert!(day > night * 3, "day {day}, night {night}");
    }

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
