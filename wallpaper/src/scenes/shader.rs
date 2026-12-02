//! Pixel shader wallpapers on D3D11: the built-in ones (Mandelbrot zoom, sky by time of day,
//! aurora, plasma) and the user's own HLSL files. They get Shadertoy-like inputs: `iTime`,
//! `iResolution`, `iMouse`, `iDate`, `iFrame`, the spectrum of the system sound (`iAudio`, 32
//! bands, and `iChannel0`, Shadertoy's 512×2 audio texture) and the sun's position (`iSun`).

use std::path::Path;
use std::rc::Rc;
use std::time::Instant;

use crate::com::Com;
use crate::gpu::{Gpu, Texture, FMT_R8};
use crate::scene::{Ctx, Pace, Scene};
use crate::settings::Settings;

const PRELUDE: &str = r#"
cbuffer Globals : register(b0) {
    float3 iResolution; float iTime;
    float4 iMouse;
    float4 iDate;
    float iTimeDelta; int iFrame; float2 iPad;
    float4 iAudio[8];
    float4 iSun;
    float4 iParams;
};
Texture2D iChannel0 : register(t0);
SamplerState iSampler : register(s0);
float iBand(int i) { return iAudio[i / 4][i % 4]; }
"#;

const MAIN: &str = r#"
float4 ps(float4 pos : SV_Position, float2 uv : TEXCOORD) : SV_Target {
    float2 fc = float2(pos.x, iResolution.y - pos.y);
    float4 c = mainImage(fc);
    return float4(saturate(c.rgb), 1.0);
}
"#;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Globals {
    resolution: [f32; 3],
    time: f32,
    mouse: [f32; 4],
    date: [f32; 4],
    time_delta: f32,
    frame: i32,
    pad: [f32; 2],
    audio: [f32; 32],
    sun: [f32; 4],
    params: [f32; 4],
}

pub struct ShaderScene {
    title: String,
    ps: Com,
    cb: Com,
    audio_tex: Option<Texture>,
    uses_audio: bool,
    start: Instant,
    last: Instant,
    frame: i32,
    fps: u32,
    mouse: [f32; 4],
    name: String,
    lat_lon: (f64, f64),
    /// Soft shaders render at reduced resolution into this and are scaled up (4× fewer pixels).
    resolution: f32,
    small: Option<crate::gpu::Texture>,
}

impl ShaderScene {
    pub fn builtin(gpu: &Rc<Gpu>, name: &str, settings: &Settings) -> Result<Self, String> {
        let (body, fps) = match name {
            "mandelbrot" => (MANDELBROT, 30),
            "himmel" => (SKY, 20),
            "polarlicht" => (AURORA, 30),
            _ => (PLASMA, 30),
        };
        let mut s = Self::compile(gpu, body, crate::library::builtin_title(name).unwrap_or_default(), fps)?;
        s.name = name.to_string();
        s.resolution = if name == "mandelbrot" { 1.0 } else { 0.5 };
        s.lat_lon = location(settings);
        Ok(s)
    }

    pub fn from_file(gpu: &Rc<Gpu>, path: &Path, title: &str) -> Result<Self, String> {
        let src = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::compile(gpu, &src, title.to_string(), 0)
    }

    fn compile(gpu: &Rc<Gpu>, body: &str, title: String, fps: u32) -> Result<Self, String> {
        let src = format!("{PRELUDE}\n#line 1\n{body}\n{MAIN}");
        let ps = gpu.fullscreen_shader(&src)?;
        let cb = gpu.constant_buffer(std::mem::size_of::<Globals>() as u32)?;
        let now = Instant::now();
        Ok(ShaderScene {
            title,
            ps,
            cb,
            audio_tex: None,
            uses_audio: body.contains("iAudio") || body.contains("iBand") || body.contains("iChannel0"),
            start: now,
            last: now,
            frame: 0,
            fps,
            mouse: [0.0; 4],
            name: String::new(),
            lat_lon: (50.0, 10.0),
            resolution: 1.0,
            small: None,
        })
    }
}

/// Latitude/longitude from the settings, else estimated: longitude from the time zone,
/// latitude 50° (central Europe).
pub fn location(settings: &Settings) -> (f64, f64) {
    let lon = settings.longitude.unwrap_or_else(|| unsafe {
        let mut tz: crate::win32::TIME_ZONE_INFORMATION = std::mem::zeroed();
        crate::win32::GetTimeZoneInformation(&mut tz);
        -(tz.Bias as f64) / 4.0
    });
    (settings.latitude.unwrap_or(50.0), lon)
}

/// Sun elevation and azimuth (radians) at `unix` seconds for `lat`/`lon` in degrees.
pub fn sun_position(unix: f64, lat: f64, lon: f64) -> (f64, f64) {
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

impl Scene for ShaderScene {
    fn title(&self) -> String {
        self.title.clone()
    }

    fn pace(&self) -> Pace {
        Pace::Vsync(self.fps)
    }

    fn wants_audio(&self) -> bool {
        self.uses_audio
    }

    fn render(&mut self, ctx: &mut Ctx) -> Result<bool, String> {
        let gpu = ctx.gpu;
        let full = ctx.target;
        // Draw into the small texture, if the shader runs at reduced resolution.
        let small = if self.resolution < 1.0 {
            let (w, h) = (((full.w as f32 * self.resolution) as u32).max(1), ((full.h as f32 * self.resolution) as u32).max(1));
            if self.small.as_ref().is_none_or(|s| (s.w, s.h) != (w, h)) {
                self.small = Some(gpu.texture(w, h, crate::gpu::FMT_BGRA8, None, true)?);
            }
            self.small.as_ref().map(|s| s.target())
        } else {
            None
        };
        let target = small.unwrap_or(full);
        let t = &target;
        let mut g = Globals { resolution: [t.w as f32, t.h as f32, 1.0], ..Default::default() };
        g.time = (ctx.now - self.start).as_secs_f32();
        g.time_delta = (ctx.now - self.last).as_secs_f32();
        self.last = ctx.now;
        g.frame = self.frame;
        self.frame += 1;
        if let Some(m) = ctx.mouse {
            // Shadertoy: xy = position (y up), z/w > 0 while pressed.
            let (x, y) = (m.x * self.resolution, t.h as f32 - m.y * self.resolution);
            self.mouse = [x, y, if m.down { x } else { -x.abs() }, if m.down { y } else { -y.abs() }];
        }
        g.mouse = self.mouse;
        let mut st = crate::win32::SYSTEMTIME::default();
        unsafe { crate::win32::GetLocalTime(&mut st) };
        g.date = [st.wYear as f32, st.wMonth as f32 - 1.0, st.wDay as f32, st.wHour as f32 * 3600.0 + st.wMinute as f32 * 60.0 + st.wSecond as f32 + st.wMilliseconds as f32 / 1000.0];
        if self.name == "himmel" {
            let unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
            let (el, az) = sun_position(unix, self.lat_lon.0, self.lat_lon.1);
            g.sun = [el as f32, az as f32, g.date[3] / 86400.0, self.lat_lon.0 as f32];
        }
        let mut srvs = Vec::new();
        if self.uses_audio {
            if let Some(a) = ctx.audio {
                g.audio = a.bands;
                let tex = match &self.audio_tex {
                    Some(t) => t,
                    None => {
                        self.audio_tex = Some(gpu.texture(512, 2, FMT_R8, None, false)?);
                        self.audio_tex.as_ref().unwrap()
                    }
                };
                let mut bytes = Vec::with_capacity(1024);
                bytes.extend(a.bins.iter().map(|v| (v * 255.0) as u8));
                bytes.extend(a.wave.iter().map(|v| (v * 255.0) as u8));
                bytes.resize(1024, 0);
                gpu.update(tex, &bytes, 512);
                srvs.push(tex.srv.0);
            }
        }
        if srvs.is_empty() {
            srvs.push(gpu.white.srv.0);
        }
        gpu.upload(&self.cb, std::slice::from_ref(&g));
        gpu.begin(t);
        gpu.fullscreen(t, &self.ps, Some(&self.cb), &srvs, &gpu.sampler_linear, crate::gpu::BLEND_OPAQUE);
        if let Some(sm) = &self.small {
            if small.is_some() {
                gpu.unbind_target();
                gpu.begin(&full);
                gpu.quad(&full, &sm.srv, [0.0, 0.0, 1.0, 1.0], [0.0, 0.0, full.w as f32, full.h as f32], 1.0, crate::gpu::BLEND_OPAQUE, false);
            }
        }
        Ok(true)
    }

    fn gpu_changed(&mut self, _gpu: &Rc<Gpu>) -> Result<(), String> {
        Err(String::new())
    }

    fn resize(&mut self, _w: u32, _h: u32, _scale: f32) {
        self.small = None;
    }
}

const PLASMA: &str = r#"
float4 mainImage(float2 fc) {
    float2 p = fc / iResolution.y * 3.0;
    float t = iTime * 0.15;
    float v = sin(p.x + t) + sin((p.y + t) * 0.7) + sin((p.x + p.y + t) * 0.5);
    v += sin(length(p - float2(2.0 + sin(t), 1.5 + cos(t * 1.3))) * 1.5);
    float3 c = 0.5 + 0.5 * cos(v * 1.2 + float3(0.0, 2.1, 4.2) + t);
    return float4(c * 0.55, 1.0);
}
"#;

const MANDELBROT: &str = r#"
float4 mainImage(float2 fc) {
    // Slow zoom into the seahorse valley, then start over (float precision ends ~1e4).
    float cycle = 75.0;
    float t = fmod(iTime, cycle);
    float zoom = exp(t * 0.105);
    float2 center = float2(-0.743643887, 0.131825904);
    float2 p = (fc - 0.5 * iResolution.xy) / iResolution.y;
    float2 c = center + p * 3.0 / zoom;
    float2 z = 0;
    int maxIt = 90 + int(t * 4.0);
    int i;
    for (i = 0; i < 400; i++) {
        if (i >= maxIt) break;
        z = float2(z.x * z.x - z.y * z.y, 2.0 * z.x * z.y) + c;
        if (dot(z, z) > 256.0) break;
    }
    float3 col = 0;
    if (i < maxIt) {
        float sm = float(i) - log2(log2(dot(z, z))) + 4.0;
        col = 0.5 + 0.5 * cos(3.0 + sm * 0.12 + float3(0.0, 0.6, 1.0) + iTime * 0.05);
    }
    float fade = smoothstep(0.0, 2.0, t) * smoothstep(cycle, cycle - 2.0, t);
    return float4(col * fade, 1.0);
}
"#;

const AURORA: &str = r#"
float hash(float2 p) { return frac(sin(dot(p, float2(127.1, 311.7))) * 43758.5453); }
float noise(float2 p) {
    float2 i = floor(p), f = frac(p);
    float2 u = f * f * (3.0 - 2.0 * f);
    return lerp(lerp(hash(i), hash(i + float2(1, 0)), u.x), lerp(hash(i + float2(0, 1)), hash(i + float2(1, 1)), u.x), u.y);
}
float fbm(float2 p) { float v = 0, a = 0.5; for (int k = 0; k < 5; k++) { v += a * noise(p); p *= 2.03; a *= 0.5; } return v; }
float4 mainImage(float2 fc) {
    float2 uv = fc / iResolution.xy;
    float t = iTime * 0.04;
    float3 sky = lerp(float3(0.01, 0.02, 0.05), float3(0.02, 0.05, 0.10), uv.y);
    // Stars.
    float2 g = floor(fc / 3.0);
    float s = hash(g);
    sky += step(0.9985, s) * (0.5 + 0.5 * sin(iTime * 2.0 + s * 100.0)) * 0.8;
    // Curtains: bands bent by noise, rising rays.
    float3 col = 0;
    for (int k = 0; k < 3; k++) {
        float fk = float(k);
        float x = uv.x * (1.5 + fk * 0.4) + t * (1.0 + fk * 0.3);
        float band = 0.55 + 0.12 * fk + 0.15 * (fbm(float2(x, t + fk)) - 0.5);
        float d = uv.y - band;
        float rays = fbm(float2(uv.x * 40.0 + fk * 7.0, t * 3.0));
        float glow = exp(-abs(d) * 18.0) * smoothstep(-0.25, 0.0, d) * (0.4 + rays);
        float3 c = lerp(float3(0.1, 1.0, 0.5), float3(0.5, 0.2, 1.0), saturate(d * 6.0 + 0.4 + fk * 0.2));
        col += c * glow * (0.55 - fk * 0.12);
    }
    float horizon = smoothstep(0.12, 0.0, uv.y);
    float3 outc = sky + col;
    outc = lerp(outc, float3(0.0, 0.0, 0.01), horizon);
    return float4(outc, 1.0);
}
"#;

const SKY: &str = r#"
// iSun: x = elevation, y = azimuth (radians), z = day fraction, w = latitude.
float hash(float2 p) { return frac(sin(dot(p, float2(127.1, 311.7))) * 43758.5453); }
float noise(float2 p) {
    float2 i = floor(p), f = frac(p);
    float2 u = f * f * (3.0 - 2.0 * f);
    return lerp(lerp(hash(i), hash(i + float2(1, 0)), u.x), lerp(hash(i + float2(0, 1)), hash(i + float2(1, 1)), u.x), u.y);
}
float fbm(float2 p) { float v = 0, a = 0.5; for (int k = 0; k < 5; k++) { v += a * noise(p); p *= 2.0; a *= 0.5; } return v; }
float4 mainImage(float2 fc) {
    float2 uv = fc / iResolution.xy;
    float aspect = iResolution.x / iResolution.y;
    float el = iSun.x;                       // radians above the horizon
    float day = smoothstep(-0.10, 0.15, el);  // night 0 .. day 1
    float dusk = exp(-pow(el / 0.12, 2.0));   // around sunrise and sunset
    // Sun on screen: azimuth maps to x (south in the middle), elevation to y.
    float az = iSun.y;
    float sx = 0.5 + 0.5 * sin(az) * 0.9;
    float sy = 0.18 + el / 1.4;
    float2 sp = float2(sx * aspect, sy);
    float2 p = float2(uv.x * aspect, uv.y);
    float ds = length(p - sp);
    float3 zenith = lerp(float3(0.01, 0.015, 0.04), float3(0.16, 0.38, 0.78), day);
    float3 horizon = lerp(float3(0.03, 0.04, 0.08), float3(0.62, 0.78, 0.95), day);
    horizon = lerp(horizon, float3(1.0, 0.45, 0.18), dusk * 0.85);
    float h = pow(saturate(1.0 - uv.y), 2.2);
    float3 col = lerp(zenith, horizon, h);
    // Sun disk and glow.
    col += float3(1.0, 0.85, 0.6) * (exp(-ds * 9.0) * 0.6 * (day + dusk)) ;
    col += float3(1.0, 0.95, 0.85) * smoothstep(0.025, 0.018, ds) * step(-0.05, el);
    // Stars at night.
    float2 g = floor(fc / 2.5);
    float s = hash(g);
    col += (1.0 - day) * step(0.9975, s) * (0.6 + 0.4 * sin(iTime * 1.5 + s * 50.0)) * smoothstep(0.1, 0.5, uv.y);
    // Drifting clouds, lit by the sun.
    float c = fbm(float2(p.x * 2.0 + iTime * 0.006, p.y * 4.0));
    float cloud = smoothstep(0.55, 0.85, c) * smoothstep(0.2, 0.6, uv.y);
    float3 lit = lerp(float3(0.08, 0.08, 0.12), lerp(float3(1.0, 0.98, 0.95), float3(1.0, 0.55, 0.35), dusk), max(day, dusk * 0.8));
    col = lerp(col, lit, cloud * 0.75);
    // Hills.
    float hill = 0.12 + 0.04 * sin(uv.x * 6.0 + 1.3) + 0.025 * sin(uv.x * 17.0);
    float3 land = lerp(float3(0.01, 0.015, 0.02), float3(0.10, 0.22, 0.10), day) + dusk * float3(0.08, 0.03, 0.0);
    col = lerp(col, land, smoothstep(hill + 0.002, hill - 0.002, uv.y));
    return float4(col, 1.0);
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sun_is_high_at_noon_in_summer_and_below_at_midnight() {
        // 2024-06-21 12:00 UTC at 0° longitude, 50° north: about 63.4° high.
        let noon = 1_718_971_200.0;
        let (el, _) = sun_position(noon, 50.0, 0.0);
        assert!((el.to_degrees() - 63.4).abs() < 1.0, "{}", el.to_degrees());
        let (el, _) = sun_position(noon + 12.0 * 3600.0, 50.0, 0.0);
        assert!(el.to_degrees() < -10.0);
    }
}

#[cfg(test)]
mod gpu_tests {
    use super::*;
    use crate::scene::Ctx;

    /// The example HLSL shader compiles and draws something (off-screen, needs a GPU).
    #[test]
    #[ignore]
    fn example_hlsl_renders() {
        unsafe { crate::win32::CoInitializeEx(std::ptr::null_mut(), 0) };
        let gpu = Rc::new(unsafe { Gpu::new() }.expect("gpu"));
        let dir = std::env::temp_dir().join(format!("windmill-hlsl-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("ringe.hlsl");
        std::fs::write(&file, crate::library::EXAMPLE_HLSL).unwrap();
        let mut s = ShaderScene::from_file(&gpu, &file, "Ringe").expect("compile");
        let target = gpu.texture(320, 180, crate::gpu::FMT_BGRA8, None, true).unwrap();
        for _ in 0..3 {
            let mut ctx = Ctx { gpu: &gpu, target: target.target(), now: Instant::now(), scale: 1.0, mouse: None, audio: None, sound: None, force: true };
            s.render(&mut ctx).unwrap();
        }
        let px = gpu.read_bgra(&target.target()).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(px.chunks_exact(4).any(|p| p[0] > 20 || p[1] > 20 || p[2] > 20), "all black");
        // Every built-in shader compiles too.
        for name in ["mandelbrot", "himmel", "polarlicht", "plasma"] {
            ShaderScene::builtin(&gpu, name, &crate::settings::Settings::default()).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
    }
}
