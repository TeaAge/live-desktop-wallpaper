//! Gray-Scott reaction-diffusion on the GPU: two chemicals in a ping-pong pair of float
//! textures at a third of the screen resolution, several steps per frame, then colored.

use std::rc::Rc;
use std::time::Instant;

use windmill_core::rng::Rng;

use crate::com::Com;
use crate::gpu::{Gpu, Texture, FMT_RGBA32F};
use crate::scene::{Area, Ctx, Pace, Scene};

const STEP: &str = r#"
cbuffer C : register(b0) { float2 texel; float feed; float kill; float4 mouse; };
Texture2D t0 : register(t0);
SamplerState s0 : register(s0);
float4 ps(float4 pos : SV_Position, float2 uv : TEXCOORD) : SV_Target {
    float2 c = t0.Sample(s0, uv).xy;
    float2 lap = -c;
    lap += 0.2 * (t0.Sample(s0, uv + float2(texel.x, 0)).xy + t0.Sample(s0, uv - float2(texel.x, 0)).xy
                + t0.Sample(s0, uv + float2(0, texel.y)).xy + t0.Sample(s0, uv - float2(0, texel.y)).xy);
    lap += 0.05 * (t0.Sample(s0, uv + texel).xy + t0.Sample(s0, uv - texel).xy
                 + t0.Sample(s0, uv + float2(texel.x, -texel.y)).xy + t0.Sample(s0, uv + float2(-texel.x, texel.y)).xy);
    float a = c.x, b = c.y;
    float abb = a * b * b;
    // Feed and kill drift slowly across the screen: different patterns side by side.
    float f = feed + 0.006 * (uv.x - 0.5);
    float k = kill + 0.002 * (uv.y - 0.5);
    float na = a + (1.0 * lap.x - abb + f * (1.0 - a));
    float nb = b + (0.5 * lap.y + abb - (k + f) * b);
    if (mouse.w > 0 && distance(pos.xy, mouse.xy) < mouse.z) nb = 0.9;
    return float4(saturate(na), saturate(nb), 0, 1);
}
"#;

const SHOW: &str = r#"
Texture2D t0 : register(t0);
SamplerState s0 : register(s0);
float4 ps(float4 pos : SV_Position, float2 uv : TEXCOORD) : SV_Target {
    float2 c = t0.Sample(s0, uv).xy;
    float v = saturate((c.x - c.y) * 1.25);
    float3 deep = float3(0.02, 0.03, 0.08);
    float3 mid = float3(0.05, 0.45, 0.55);
    float3 hi = float3(0.95, 0.85, 0.6);
    float3 col = v < 0.5 ? lerp(hi, mid, v * 2.0) : lerp(mid, deep, (v - 0.5) * 2.0);
    return float4(col, 1);
}
"#;

#[repr(C)]
#[derive(Clone, Copy)]
struct Params {
    texel: [f32; 2],
    feed: f32,
    kill: f32,
    mouse: [f32; 4],
}

pub struct Reaction {
    step_ps: Com,
    show_ps: Com,
    cb: Com,
    tex: [Texture; 2],
    cur: usize,
    size: (u32, u32),
    feed: f32,
    kill: f32,
    playing: bool,
    started: Instant,
}

impl Reaction {
    pub fn new(gpu: &Rc<Gpu>, area: Area) -> Result<Self, String> {
        let (w, h) = ((area.w / 3).max(64), (area.h / 3).max(64));
        let mut rng = Rng::new(crate::scenes::windmill::random_seed());
        // A few presets (feed, kill): coral, mitosis, worms, spots.
        let presets = [(0.0545, 0.062), (0.0367, 0.0649), (0.046, 0.063), (0.03, 0.062)];
        let (feed, kill) = presets[rng.below(presets.len())];
        let tex = [Self::seeded(gpu, w, h, &mut rng)?, gpu.texture(w, h, FMT_RGBA32F, None, true)?];
        Ok(Reaction {
            step_ps: gpu.fullscreen_shader(STEP)?,
            show_ps: gpu.fullscreen_shader(SHOW)?,
            cb: gpu.constant_buffer(std::mem::size_of::<Params>() as u32)?,
            tex,
            cur: 0,
            size: (w, h),
            feed,
            kill,
            playing: true,
            started: Instant::now(),
        })
    }

    fn seeded(gpu: &Gpu, w: u32, h: u32, rng: &mut Rng) -> Result<Texture, String> {
        let mut data = vec![0f32; (w * h * 4) as usize];
        for p in data.chunks_exact_mut(4) {
            p[0] = 1.0;
            p[3] = 1.0;
        }
        for _ in 0..(w * h / 4000).max(12) {
            let (cx, cy, r) = (rng.below(w as usize) as i32, rng.below(h as usize) as i32, 2 + rng.below(5) as i32);
            for y in cy - r..=cy + r {
                for x in cx - r..=cx + r {
                    if x >= 0 && y >= 0 && (x as u32) < w && (y as u32) < h {
                        data[((y as u32 * w + x as u32) * 4 + 1) as usize] = 1.0;
                    }
                }
            }
        }
        let bytes = unsafe { std::slice::from_raw_parts(data.as_ptr() as *const u8, data.len() * 4) };
        gpu.texture(w, h, FMT_RGBA32F, Some(bytes), true)
    }
}

impl Scene for Reaction {
    fn title(&self) -> String {
        crate::library::builtin_title("reaktion").unwrap_or_default()
    }

    fn pace(&self) -> Pace {
        if self.playing {
            Pace::Vsync(30)
        } else {
            Pace::Idle
        }
    }

    fn set_playing(&mut self, on: bool) {
        self.playing = on;
    }

    fn render(&mut self, ctx: &mut Ctx) -> Result<bool, String> {
        let gpu = ctx.gpu;
        let (w, h) = self.size;
        let mouse = ctx.mouse.map_or([0.0; 4], |m| {
            let (sx, sy) = (w as f32 / ctx.target.w as f32, h as f32 / ctx.target.h as f32);
            [m.x * sx, m.y * sy, 6.0, 1.0]
        });
        let params = Params { texel: [1.0 / w as f32, 1.0 / h as f32], feed: self.feed, kill: self.kill, mouse };
        gpu.upload(&self.cb, std::slice::from_ref(&params));
        let steps = if self.playing { 10 } else { 0 };
        for _ in 0..steps {
            let (src, dst) = (self.cur, 1 - self.cur);
            let target = self.tex[dst].target();
            gpu.begin(&target);
            gpu.fullscreen(&target, &self.step_ps, Some(&self.cb), &[self.tex[src].srv.0], &gpu.sampler_point, crate::gpu::BLEND_OPAQUE);
            self.cur = dst;
        }
        gpu.unbind_target();
        let t = &ctx.target;
        gpu.begin(t);
        gpu.fullscreen(t, &self.show_ps, None, &[self.tex[self.cur].srv.0], &gpu.sampler_linear, crate::gpu::BLEND_OPAQUE);
        // Start over now and then with another pattern.
        if self.started.elapsed().as_secs() > 600 {
            if let Ok(fresh) = Reaction::new(gpu, Area { w: t.w, h: t.h, scale: ctx.scale, hwnd: 0 }) {
                *self = fresh;
            }
        }
        Ok(true)
    }
}
