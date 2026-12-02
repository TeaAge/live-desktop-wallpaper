//! Small simulations computed on the CPU and drawn as meshes: Game of Life, flocking birds,
//! double pendulums, the Lorenz attractor, Fourier epicycles, the solar system in real time
//! and a sound spectrum. All work in device pixels.

use std::collections::VecDeque;
use std::f32::consts::{PI, TAU};
use std::time::Instant;

use windmill_core::rng::Rng;

use crate::gpu::{Gpu, Texture, FMT_RGBA8};
use crate::mesh::{Color, Composite, Mesh};
use crate::scene::{Area, Ctx, Pace, Scene};

fn seed() -> u64 {
    crate::scenes::windmill::random_seed()
}

fn hsl(h: f32, s: f32, l: f32, a: f32) -> Color {
    let h = h.rem_euclid(360.0) / 60.0;
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    [r + m, g + m, b + m, a]
}

/// Background, normal layer and additive glow layer, drawn in that order.
struct Layers {
    back: Mesh,
    normal: Mesh,
    glow: Mesh,
    /// Soft glow sprites (the flash texture), additive: 6 vertices each.
    sprites: Mesh,
}

impl Layers {
    fn new() -> Self {
        Layers { back: Mesh::with_px(1.0), normal: Mesh::with_px(1.0), glow: Mesh::with_px(1.0), sprites: Mesh::with_px(1.0) }
    }

    fn begin(&mut self, w: f32, h: f32, top: Color, bottom: Color) {
        self.back.clear();
        self.normal.clear();
        self.glow.clear();
        self.sprites.clear();
        self.back.rect(0.0, 0.0, w, h, top, bottom);
    }

    fn draw(&self, ctx: &Ctx) {
        let gpu: &Gpu = ctx.gpu;
        let t = &ctx.target;
        let (w, h) = (t.w as f32, t.h as f32);
        let id = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        gpu.begin(t);
        let mut b = gpu.batch(t, w, h);
        b.add(&self.back.verts, &gpu.white, Composite::Normal, id);
        b.add(&self.normal.verts, &gpu.white, Composite::Normal, id);
        b.add(&self.glow.verts, &gpu.white, Composite::Additive, id);
        b.add(&self.sprites.verts, &gpu.flash, Composite::Additive, id);
        b.finish();
    }
}

const NIGHT_TOP: Color = [0.02, 0.03, 0.07, 1.0];
const NIGHT_BOTTOM: Color = [0.05, 0.04, 0.10, 1.0];

/// Frame time, clamped (after pauses the simulations do not jump).
fn frame_dt(last: &mut Instant, now: Instant) -> f32 {
    let dt = (now - *last).as_secs_f32().min(0.05);
    *last = now;
    dt
}

// ---- Game of Life -----------------------------------------------------------------------------

pub struct Life {
    gw: usize,
    gh: usize,
    cell: f32,
    cells: Vec<u8>,
    /// Brightness of each cell (fades after death).
    glow: Vec<f32>,
    age: Vec<u16>,
    tex: Option<Texture>,
    pixels: Vec<u8>,
    /// Color by age (0..=200), RGB.
    palette: Vec<[f32; 3]>,
    rng: Rng,
    next_step: Instant,
    history: VecDeque<usize>,
    playing: bool,
}

impl Life {
    pub fn new(area: Area) -> Self {
        let mut l = Life {
            gw: 0,
            gh: 0,
            cell: 0.0,
            cells: Vec::new(),
            glow: Vec::new(),
            age: Vec::new(),
            tex: None,
            pixels: Vec::new(),
            palette: (0..=200).map(|a| {
                let c = hsl(185.0 + a as f32 * 0.6, 0.75, 0.55, 1.0);
                [c[0], c[1], c[2]]
            }).collect(),
            rng: Rng::new(seed()),
            next_step: Instant::now(),
            history: VecDeque::new(),
            playing: true,
        };
        l.resize_grid(area.w, area.h, area.scale);
        l
    }

    fn resize_grid(&mut self, w: u32, h: u32, scale: f32) {
        self.cell = (7.0 * scale).round().max(3.0);
        self.gw = (w as f32 / self.cell).ceil() as usize;
        self.gh = (h as f32 / self.cell).ceil() as usize;
        let n = self.gw * self.gh;
        self.cells = vec![0; n];
        self.glow = vec![0.0; n];
        self.age = vec![0; n];
        self.tex = None;
        self.randomize(0.28);
    }

    fn randomize(&mut self, density: f64) {
        for c in &mut self.cells {
            *c = (self.rng.next_f64() < density) as u8;
        }
        self.history.clear();
    }

    /// A few random seeds (R-pentominoes and gliders) so a calm board comes alive again.
    fn sprinkle(&mut self) {
        for _ in 0..6 {
            let (x, y) = (self.rng.below(self.gw), self.rng.below(self.gh));
            let shape: &[(i32, i32)] = if self.rng.next_f64() < 0.5 { &[(1, 0), (2, 0), (0, 1), (1, 1), (1, 2)] } else { &[(1, 0), (2, 1), (0, 2), (1, 2), (2, 2)] };
            for &(dx, dy) in shape {
                self.set(x as i32 + dx, y as i32 + dy);
            }
        }
    }

    fn set(&mut self, x: i32, y: i32) {
        let x = x.rem_euclid(self.gw as i32) as usize;
        let y = y.rem_euclid(self.gh as i32) as usize;
        self.cells[y * self.gw + x] = 1;
    }

    fn step(&mut self) {
        let (w, h) = (self.gw, self.gh);
        let mut next = vec![0u8; w * h];
        for y in 0..h {
            let (ym, yp) = ((y + h - 1) % h, (y + 1) % h);
            for x in 0..w {
                let (xm, xp) = ((x + w - 1) % w, (x + 1) % w);
                let c = &self.cells;
                let n = c[ym * w + xm] + c[ym * w + x] + c[ym * w + xp] + c[y * w + xm] + c[y * w + xp] + c[yp * w + xm] + c[yp * w + x] + c[yp * w + xp];
                let alive = c[y * w + x] == 1;
                next[y * w + x] = (n == 3 || (alive && n == 2)) as u8;
            }
        }
        self.cells = next;
        let pop: usize = self.cells.iter().map(|&c| c as usize).sum();
        self.history.push_back(pop);
        if self.history.len() > 120 {
            self.history.pop_front();
        }
        // Dead or stuck in small oscillators: wake it up.
        let n = w * h;
        if pop < n / 200 {
            self.randomize(0.25);
        } else if self.history.len() == 120 {
            let (lo, hi) = self.history.iter().fold((usize::MAX, 0), |(lo, hi), &p| (lo.min(p), hi.max(p)));
            if hi - lo < (n / 2000).max(3) {
                self.sprinkle();
                self.history.clear();
            }
        }
    }
}

impl Scene for Life {
    fn title(&self) -> String {
        crate::library::builtin_title("leben").unwrap_or_default()
    }

    fn pace(&self) -> Pace {
        if self.playing {
            Pace::Vsync(15)
        } else {
            Pace::Idle
        }
    }

    fn set_playing(&mut self, on: bool) {
        self.playing = on;
    }

    fn resize(&mut self, w: u32, h: u32, scale: f32) {
        let cell = (7.0 * scale).round().max(3.0);
        if (w as f32 / cell).ceil() as usize != self.gw || (h as f32 / cell).ceil() as usize != self.gh {
            self.resize_grid(w, h, scale);
        }
    }

    fn render(&mut self, ctx: &mut Ctx) -> Result<bool, String> {
        self.resize(ctx.target.w, ctx.target.h, ctx.scale);
        if let Some(m) = ctx.mouse.filter(|m| m.down) {
            let (cx, cy) = ((m.x / self.cell) as i32, (m.y / self.cell) as i32);
            for dy in -2..=2 {
                for dx in -2..=2 {
                    if dx * dx + dy * dy <= 5 && self.rng.next_f64() < 0.6 {
                        self.set(cx + dx, cy + dy);
                    }
                }
            }
        }
        if ctx.now >= self.next_step {
            self.step();
            self.next_step = ctx.now + std::time::Duration::from_millis(110);
        }
        // Living cells glow up quickly, dead ones fade out slowly; color by age.
        let n = self.gw * self.gh;
        self.pixels.resize(n * 4, 0);
        for i in 0..n {
            let alive = self.cells[i] == 1;
            if alive {
                self.age[i] = self.age[i].saturating_add(1);
                self.glow[i] = (self.glow[i] + 0.5).min(1.0);
            } else {
                self.age[i] = 0;
                self.glow[i] *= 0.87;
            }
            let g = self.glow[i];
            let c = self.palette[self.age[i].min(200) as usize];
            const BG: [f32; 3] = [0.03, 0.035, 0.07];
            let bg = BG;
            for k in 0..3 {
                self.pixels[i * 4 + k] = ((bg[k] + (c[k] - bg[k]) * g) * 255.0) as u8;
            }
            self.pixels[i * 4 + 3] = 255;
        }
        let gpu = ctx.gpu;
        if self.tex.as_ref().is_none_or(|t| (t.w as usize, t.h as usize) != (self.gw, self.gh)) {
            self.tex = Some(gpu.texture(self.gw as u32, self.gh as u32, FMT_RGBA8, None, false)?);
        }
        let tex = self.tex.as_ref().unwrap();
        gpu.update(tex, &self.pixels, self.gw as u32 * 4);
        let t = &ctx.target;
        gpu.begin(t);
        let (cw, ch) = (self.gw as f32 * self.cell, self.gh as f32 * self.cell);
        gpu.quad(t, &tex.srv, [0.0, 0.0, 1.0, 1.0], [0.0, 0.0, cw, ch], 1.0, crate::gpu::BLEND_OPAQUE, true);
        Ok(true)
    }

    fn gpu_changed(&mut self, _gpu: &std::rc::Rc<Gpu>) -> Result<(), String> {
        self.tex = None;
        Ok(())
    }
}

// ---- flocking birds (boids) -------------------------------------------------------------------

struct Bird {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
}

pub struct Boids {
    birds: Vec<Bird>,
    size: (f32, f32),
    scale: f32,
    layers: Layers,
    last: Instant,
    playing: bool,
    grid: Vec<Vec<u32>>,
}

impl Boids {
    pub fn new(area: Area) -> Self {
        let mut b = Boids { birds: Vec::new(), size: (0.0, 0.0), scale: area.scale, layers: Layers::new(), last: Instant::now(), playing: true, grid: Vec::new() };
        b.spawn(area.w as f32, area.h as f32);
        b
    }

    fn spawn(&mut self, w: f32, h: f32) {
        let mut rng = Rng::new(seed());
        let n = ((w * h) / (9000.0 * self.scale * self.scale)).clamp(120.0, 700.0) as usize;
        self.birds = (0..n)
            .map(|_| {
                let a = rng.range(0.0, std::f64::consts::TAU) as f32;
                Bird { x: rng.range(0.0, w as f64) as f32, y: rng.range(0.0, h as f64) as f32, vx: a.cos() * 60.0, vy: a.sin() * 60.0 }
            })
            .collect();
        self.size = (w, h);
    }
}

impl Scene for Boids {
    fn title(&self) -> String {
        crate::library::builtin_title("schwarm").unwrap_or_default()
    }

    fn pace(&self) -> Pace {
        if self.playing {
            Pace::Vsync(60)
        } else {
            Pace::Idle
        }
    }

    fn set_playing(&mut self, on: bool) {
        self.playing = on;
        self.last = Instant::now();
    }

    fn render(&mut self, ctx: &mut Ctx) -> Result<bool, String> {
        let (w, h) = (ctx.target.w as f32, ctx.target.h as f32);
        self.scale = ctx.scale;
        if (w, h) != self.size {
            self.spawn(w, h);
        }
        let dt = frame_dt(&mut self.last, ctx.now);
        let s = self.scale;
        let (view, sep_r, max_v, min_v) = (48.0 * s, 16.0 * s, 150.0 * s, 70.0 * s);
        // Uniform grid for the neighbour search.
        let cols = (w / view).ceil().max(1.0) as usize;
        let rows = (h / view).ceil().max(1.0) as usize;
        self.grid.resize(cols * rows, Vec::new());
        for c in &mut self.grid {
            c.clear();
        }
        for (i, b) in self.birds.iter().enumerate() {
            let (cx, cy) = (((b.x / view) as usize).min(cols - 1), ((b.y / view) as usize).min(rows - 1));
            self.grid[cy * cols + cx].push(i as u32);
        }
        let mouse = ctx.mouse;
        let mut acc = vec![(0.0f32, 0.0f32); self.birds.len()];
        for (i, b) in self.birds.iter().enumerate() {
            let (cx, cy) = (((b.x / view) as i32).min(cols as i32 - 1), ((b.y / view) as i32).min(rows as i32 - 1));
            let (mut ax, mut ay, mut cxs, mut cys, mut vxs, mut vys, mut n) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0f32);
            for gy in cy - 1..=cy + 1 {
                for gx in cx - 1..=cx + 1 {
                    let (gx, gy) = (gx.rem_euclid(cols as i32) as usize, gy.rem_euclid(rows as i32) as usize);
                    for &j in &self.grid[gy * cols + gx] {
                        if j as usize == i {
                            continue;
                        }
                        let o = &self.birds[j as usize];
                        let (mut dx, mut dy) = (o.x - b.x, o.y - b.y);
                        // Wrap-around distance.
                        if dx > w / 2.0 {
                            dx -= w;
                        } else if dx < -w / 2.0 {
                            dx += w;
                        }
                        if dy > h / 2.0 {
                            dy -= h;
                        } else if dy < -h / 2.0 {
                            dy += h;
                        }
                        let d2 = dx * dx + dy * dy;
                        if d2 > view * view {
                            continue;
                        }
                        n += 1.0;
                        cxs += dx;
                        cys += dy;
                        vxs += o.vx;
                        vys += o.vy;
                        if d2 < sep_r * sep_r {
                            let d = d2.sqrt().max(0.1);
                            ax -= dx / d * (sep_r - d) * 6.0;
                            ay -= dy / d * (sep_r - d) * 6.0;
                        }
                    }
                }
            }
            if n > 0.0 {
                ax += cxs / n * 0.8; // cohesion
                ay += cys / n * 0.8;
                ax += (vxs / n - b.vx) * 1.5; // alignment
                ay += (vys / n - b.vy) * 1.5;
            }
            if let Some(m) = mouse {
                let (dx, dy) = (b.x - m.x, b.y - m.y);
                let d2 = dx * dx + dy * dy;
                let r = 140.0 * s;
                if d2 < r * r {
                    let d = d2.sqrt().max(1.0);
                    let push = (r - d) / r * 900.0 * s * if m.down { 2.0 } else { 1.0 };
                    ax += dx / d * push;
                    ay += dy / d * push;
                }
            }
            acc[i] = (ax, ay);
        }
        for (b, (ax, ay)) in self.birds.iter_mut().zip(acc) {
            b.vx += ax * dt;
            b.vy += ay * dt;
            let v = (b.vx * b.vx + b.vy * b.vy).sqrt().max(0.01);
            let k = v.clamp(min_v, max_v) / v;
            b.vx *= k;
            b.vy *= k;
            b.x = (b.x + b.vx * dt).rem_euclid(w);
            b.y = (b.y + b.vy * dt).rem_euclid(h);
        }
        let l = &mut self.layers;
        l.begin(w, h, NIGHT_TOP, NIGHT_BOTTOM);
        for b in &self.birds {
            let v = (b.vx * b.vx + b.vy * b.vy).sqrt().max(0.01);
            let (ux, uy) = (b.vx / v, b.vy / v);
            let len = 7.0 * s;
            let wid = 2.6 * s;
            let head = (b.x + ux * len, b.y + uy * len);
            let l1 = (b.x - ux * len * 0.6 - uy * wid, b.y - uy * len * 0.6 + ux * wid);
            let l2 = (b.x - ux * len * 0.6 + uy * wid, b.y - uy * len * 0.6 - ux * wid);
            let hue = 190.0 + uy.atan2(ux).to_degrees() * 0.25;
            l.normal.triangle(head, l1, l2, hsl(hue, 0.6, 0.7, 0.9));
            l.sprites.sprite(b.x, b.y, 7.0 * s, hsl(hue, 0.7, 0.5, 0.12));
        }
        l.draw(ctx);
        Ok(true)
    }
}

// ---- double pendulums ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Pendulum {
    a1: f64,
    a2: f64,
    w1: f64,
    w2: f64,
}

impl Pendulum {
    /// Equal masses and lengths (1), g = 9.81.
    fn deriv(&self) -> [f64; 4] {
        let (a1, a2, w1, w2) = (self.a1, self.a2, self.w1, self.w2);
        let g = 9.81;
        let d = a1 - a2;
        let den = 3.0 - (2.0 * d).cos();
        let dw1 = (-3.0 * g * a1.sin() - g * (a1 - 2.0 * a2).sin() - 2.0 * d.sin() * (w2 * w2 + w1 * w1 * d.cos())) / den;
        let dw2 = (2.0 * d.sin() * (2.0 * w1 * w1 + 2.0 * g * a1.cos() + w2 * w2 * d.cos())) / den;
        [w1, w2, dw1, dw2]
    }

    fn rk4(&mut self, h: f64) {
        let add = |p: &Pendulum, k: [f64; 4], f: f64| Pendulum { a1: p.a1 + k[0] * f, a2: p.a2 + k[1] * f, w1: p.w1 + k[2] * f, w2: p.w2 + k[3] * f };
        let k1 = self.deriv();
        let k2 = add(self, k1, h / 2.0).deriv();
        let k3 = add(self, k2, h / 2.0).deriv();
        let k4 = add(self, k3, h).deriv();
        self.a1 += h / 6.0 * (k1[0] + 2.0 * k2[0] + 2.0 * k3[0] + k4[0]);
        self.a2 += h / 6.0 * (k1[1] + 2.0 * k2[1] + 2.0 * k3[1] + k4[1]);
        self.w1 += h / 6.0 * (k1[2] + 2.0 * k2[2] + 2.0 * k3[2] + k4[2]);
        self.w2 += h / 6.0 * (k1[3] + 2.0 * k2[3] + 2.0 * k3[3] + k4[3]);
    }
}

pub struct Pendulums {
    p: Vec<Pendulum>,
    trails: Vec<VecDeque<(f32, f32)>>,
    layers: Layers,
    last: Instant,
    started: Instant,
    playing: bool,
}

impl Pendulums {
    pub fn new(_area: Area) -> Self {
        let mut s = Pendulums { p: Vec::new(), trails: Vec::new(), layers: Layers::new(), last: Instant::now(), started: Instant::now(), playing: true };
        s.restart();
        s
    }

    /// Seven pendulums that start a thousandth of a degree apart: chaos pulls them apart.
    fn restart(&mut self) {
        let mut rng = Rng::new(seed());
        let a1 = rng.range(1.8, 2.8);
        let a2 = rng.range(1.5, 3.0);
        self.p = (0..7).map(|k| Pendulum { a1, a2: a2 + k as f64 * 1.7e-5, w1: 0.0, w2: 0.0 }).collect();
        self.trails = vec![VecDeque::new(); 7];
        self.started = Instant::now();
    }
}

impl Scene for Pendulums {
    fn title(&self) -> String {
        crate::library::builtin_title("pendel").unwrap_or_default()
    }

    fn pace(&self) -> Pace {
        if self.playing {
            Pace::Vsync(60)
        } else {
            Pace::Idle
        }
    }

    fn set_playing(&mut self, on: bool) {
        self.playing = on;
        self.last = Instant::now();
    }

    fn render(&mut self, ctx: &mut Ctx) -> Result<bool, String> {
        let (w, h) = (ctx.target.w as f32, ctx.target.h as f32);
        let s = ctx.scale;
        let dt = frame_dt(&mut self.last, ctx.now) as f64;
        if self.started.elapsed().as_secs() > 150 {
            self.restart();
        }
        let steps = 8;
        for p in &mut self.p {
            for _ in 0..steps {
                p.rk4(dt * 0.9 / steps as f64);
            }
        }
        let (cx, cy) = (w / 2.0, h * 0.38);
        let len = h.min(w) * 0.2;
        let l = &mut self.layers;
        l.begin(w, h, NIGHT_TOP, NIGHT_BOTTOM);
        let n = self.p.len();
        for (k, (p, trail)) in self.p.iter().zip(self.trails.iter_mut()).enumerate() {
            let x1 = cx + len * p.a1.sin() as f32;
            let y1 = cy + len * p.a1.cos() as f32;
            let x2 = x1 + len * p.a2.sin() as f32;
            let y2 = y1 + len * p.a2.cos() as f32;
            trail.push_back((x2, y2));
            if trail.len() > 420 {
                trail.pop_front();
            }
            let hue = 200.0 + k as f32 * 150.0 / n as f32;
            let tn = trail.len();
            // Every second point is plenty for the fading trail (fewer vertices to upload).
            let pts: Vec<&(f32, f32)> = trail.iter().step_by(2).chain(trail.back()).collect();
            for (i, (a, b)) in pts.iter().zip(pts.iter().skip(1)).enumerate() {
                let f = (i * 2) as f32 / tn as f32;
                l.glow.line(a.0, a.1, b.0, b.1, 2.2 * s, hsl(hue, 0.8, 0.55, f * f * 0.55));
            }
            let arm = hsl(hue, 0.35, 0.8, 0.5);
            l.normal.line(cx, cy, x1, y1, 1.6 * s, arm);
            l.normal.line(x1, y1, x2, y2, 1.6 * s, arm);
            l.normal.disc(x1, y1, 4.0 * s, hsl(hue, 0.5, 0.8, 0.9));
            l.normal.disc(x2, y2, 5.5 * s, hsl(hue, 0.8, 0.65, 1.0));
        }
        l.normal.disc(cx, cy, 3.5 * s, [0.9, 0.9, 0.95, 1.0]);
        l.draw(ctx);
        Ok(true)
    }
}

// ---- Lorenz attractor ---------------------------------------------------------------------------

pub struct Lorenz {
    pts: Vec<[f64; 3]>,
    trails: Vec<VecDeque<[f32; 3]>>,
    layers: Layers,
    last: Instant,
    angle: f32,
    playing: bool,
}

impl Lorenz {
    pub fn new(_area: Area) -> Self {
        let mut rng = Rng::new(seed());
        let base = [rng.range(-1.0, 1.0), rng.range(-1.0, 1.0), rng.range(10.0, 20.0)];
        let pts: Vec<[f64; 3]> = (0..4).map(|k| [base[0] + k as f64 * 1e-4, base[1], base[2]]).collect();
        Lorenz { trails: vec![VecDeque::new(); pts.len()], pts, layers: Layers::new(), last: Instant::now(), angle: 0.0, playing: true }
    }
}

impl Scene for Lorenz {
    fn title(&self) -> String {
        crate::library::builtin_title("lorenz").unwrap_or_default()
    }

    fn pace(&self) -> Pace {
        if self.playing {
            Pace::Vsync(60)
        } else {
            Pace::Idle
        }
    }

    fn set_playing(&mut self, on: bool) {
        self.playing = on;
        self.last = Instant::now();
    }

    fn render(&mut self, ctx: &mut Ctx) -> Result<bool, String> {
        let (w, h) = (ctx.target.w as f32, ctx.target.h as f32);
        let s = ctx.scale;
        let dt = frame_dt(&mut self.last, ctx.now);
        self.angle += dt * 0.06;
        let (sigma, rho, beta) = (10.0, 28.0, 8.0 / 3.0);
        for (p, trail) in self.pts.iter_mut().zip(self.trails.iter_mut()) {
            for _ in 0..6 {
                let hstep = dt as f64 * 0.35 / 6.0;
                let d = |q: [f64; 3]| [sigma * (q[1] - q[0]), q[0] * (rho - q[2]) - q[1], q[0] * q[1] - beta * q[2]];
                let k1 = d(*p);
                let mid = [p[0] + k1[0] * hstep / 2.0, p[1] + k1[1] * hstep / 2.0, p[2] + k1[2] * hstep / 2.0];
                let k2 = d(mid);
                for i in 0..3 {
                    p[i] += k2[i] * hstep;
                }
            }
            trail.push_back([p[0] as f32, p[1] as f32, p[2] as f32]);
            if trail.len() > 1800 {
                trail.pop_front();
            }
        }
        let k = h.min(w) / 60.0;
        let (ca, sa) = (self.angle.cos(), self.angle.sin());
        let project = |q: &[f32; 3]| {
            let x = q[0] * ca - q[1] * sa;
            (w / 2.0 + x * k, h / 2.0 + (25.0 - q[2]) * k)
        };
        let l = &mut self.layers;
        l.begin(w, h, NIGHT_TOP, NIGHT_BOTTOM);
        let n = self.trails.len();
        for (t, trail) in self.trails.iter().enumerate() {
            let hue = 20.0 + t as f32 * 70.0 / n as f32;
            let tn = trail.len();
            let mut prev = None;
            for (i, q) in trail.iter().enumerate().step_by(3).chain(trail.back().map(|q| (tn.saturating_sub(1), q))) {
                let p = project(q);
                if let Some(a) = prev {
                    let f = i as f32 / tn as f32;
                    let (ax, ay): (f32, f32) = a;
                    l.glow.line(ax, ay, p.0, p.1, 1.8 * s, hsl(hue + f * 40.0, 0.85, 0.55, 0.06 + f * 0.5));
                }
                prev = Some(p);
            }
            if let Some(p) = prev {
                l.sprites.sprite(p.0, p.1, 10.0 * s, hsl(hue, 0.9, 0.7, 0.9));
            }
        }
        l.draw(ctx);
        Ok(true)
    }
}

// ---- Fourier epicycles --------------------------------------------------------------------------

pub struct Fourier {
    coef: Vec<(i32, f32, f32)>, // frequency, amplitude, phase
    shape: usize,
    t: f32,
    trace: Vec<(f32, f32)>,
    layers: Layers,
    last: Instant,
    playing: bool,
}

const SHAPES: usize = 4;

fn shape_point(shape: usize, u: f32) -> (f32, f32) {
    let a = u * TAU;
    match shape {
        0 => {
            // Heart.
            let x = 16.0 * a.sin().powi(3);
            let y = -(13.0 * a.cos() - 5.0 * (2.0 * a).cos() - 2.0 * (3.0 * a).cos() - (4.0 * a).cos());
            (x / 17.0, y / 17.0)
        }
        1 => {
            // Five-pointed star.
            let k = (u * 10.0).floor();
            let f = u * 10.0 - k;
            let r = |i: f32| if (i as i32) % 2 == 0 { 1.0 } else { 0.42 };
            let ang = |i: f32| -PI / 2.0 + i * TAU / 10.0;
            let (x0, y0) = (r(k) * ang(k).cos(), r(k) * ang(k).sin());
            let (x1, y1) = (r(k + 1.0) * ang(k + 1.0).cos(), r(k + 1.0) * ang(k + 1.0).sin());
            (x0 + (x1 - x0) * f, y0 + (y1 - y0) * f)
        }
        2 => {
            // Butterfly curve (scaled).
            let t = a * 2.0;
            let r = t.sin().exp() - 2.0 * (4.0 * t).cos() + (t / 12.0).sin().powi(5);
            (t.sin() * r / 4.2, -t.cos() * r / 4.2)
        }
        _ => {
            // Lissajous knot.
            ((3.0 * a).sin(), (2.0 * a + 0.5).sin())
        }
    }
}

impl Fourier {
    pub fn new(_area: Area) -> Self {
        let mut f = Fourier { coef: Vec::new(), shape: (seed() % SHAPES as u64) as usize, t: 0.0, trace: Vec::new(), layers: Layers::new(), last: Instant::now(), playing: true };
        f.transform();
        f
    }

    /// Discrete Fourier transform of the shape, sorted by amplitude.
    fn transform(&mut self) {
        let n = 512;
        let pts: Vec<(f32, f32)> = (0..n).map(|i| shape_point(self.shape, i as f32 / n as f32)).collect();
        let mut coef = Vec::new();
        for k in -60i32..=60 {
            let (mut re, mut im) = (0.0f32, 0.0f32);
            for (i, &(x, y)) in pts.iter().enumerate() {
                let a = -TAU * k as f32 * i as f32 / n as f32;
                re += x * a.cos() - y * a.sin();
                im += x * a.sin() + y * a.cos();
            }
            re /= n as f32;
            im /= n as f32;
            coef.push((k, (re * re + im * im).sqrt(), im.atan2(re)));
        }
        coef.sort_by(|a, b| b.1.total_cmp(&a.1));
        coef.truncate(48);
        self.coef = coef;
        self.trace.clear();
        self.t = 0.0;
    }
}

impl Scene for Fourier {
    fn title(&self) -> String {
        crate::library::builtin_title("fourier").unwrap_or_default()
    }

    fn pace(&self) -> Pace {
        if self.playing {
            Pace::Vsync(60)
        } else {
            Pace::Idle
        }
    }

    fn set_playing(&mut self, on: bool) {
        self.playing = on;
        self.last = Instant::now();
    }

    fn render(&mut self, ctx: &mut Ctx) -> Result<bool, String> {
        let (w, h) = (ctx.target.w as f32, ctx.target.h as f32);
        let s = ctx.scale;
        let dt = frame_dt(&mut self.last, ctx.now);
        let period = 24.0;
        self.t += dt / period;
        if self.t >= 1.6 {
            self.shape = (self.shape + 1) % SHAPES;
            self.transform();
        }
        let scale = h.min(w) * 0.36;
        let (cx, cy) = (w / 2.0, h / 2.0);
        let l = &mut self.layers;
        l.begin(w, h, NIGHT_TOP, NIGHT_BOTTOM);
        let (mut x, mut y) = (cx, cy);
        let u = self.t.min(1.0);
        for (i, &(k, amp, phase)) in self.coef.iter().enumerate() {
            let a = TAU * k as f32 * u + phase;
            let (nx, ny) = (x + amp * scale * a.cos(), y + amp * scale * a.sin());
            let alpha = 0.35 * (1.0 - i as f32 / self.coef.len() as f32);
            if amp * scale > 1.5 {
                l.normal.ring(x, y, amp * scale, 1.0 * s, [0.6, 0.7, 0.95, alpha * 0.6]);
            }
            l.normal.line(x, y, nx, ny, 1.4 * s, [0.85, 0.9, 1.0, alpha + 0.2]);
            x = nx;
            y = ny;
        }
        if self.t <= 1.0 {
            self.trace.push((x, y));
        }
        let fade = if self.t > 1.0 { 1.0 - (self.t - 1.0) / 0.6 } else { 1.0 };
        let trace: Vec<&(f32, f32)> = self.trace.iter().step_by(2).chain(self.trace.last()).collect();
        for (a, b) in trace.iter().zip(trace.iter().skip(1)) {
            l.glow.line(a.0, a.1, b.0, b.1, 2.6 * s, [1.0, 0.55, 0.3, 0.8 * fade]);
        }
        l.sprites.sprite(x, y, 10.0 * s, [1.0, 0.8, 0.5, 0.9]);
        l.draw(ctx);
        Ok(true)
    }
}

// ---- solar system ---------------------------------------------------------------------------------

/// Orbital elements at J2000 and their change per century (JPL, Standish):
/// a (AU), e, L (deg), longitude of perihelion (deg), color, radius.
const PLANETS: [(f64, f64, f64, f64, f64, f64, [f32; 3], f32); 8] = [
    (0.387_098_43, 0.205_636_6, 252.250_324, 149_472.674_112, 77.457_964, 0.160_473, [0.7, 0.65, 0.6], 2.5),
    (0.723_323_63, 0.006_776_7, 181.979_101, 58_517.815_387, 131.767_557, 0.002_684, [0.95, 0.8, 0.5], 4.0),
    (1.000_002_61, 0.016_711_2, 100.464_572, 35_999.372_449, 102.937_682, 0.323_279, [0.3, 0.55, 1.0], 4.2),
    (1.523_710_34, 0.093_394_1, -4.553_432, 19_140.302_684, -23.943_630, 0.444_410, [0.95, 0.45, 0.3], 3.2),
    (5.202_887_00, 0.048_386_2, 34.396_441, 3_034.746_128, 14.728_479, 0.212_525, [0.9, 0.75, 0.55], 8.0),
    (9.536_675_94, 0.053_862_0, 49.954_244, 1_222.493_622, 92.598_878, -0.418_972, [0.9, 0.85, 0.6], 7.0),
    (19.189_164_64, 0.047_257_4, 313.238_105, 428.482_028, 170.954_276, 0.408_052, [0.6, 0.85, 0.95], 5.5),
    (30.069_922_76, 0.008_590_5, -55.120_030, 218.459_453, 44.964_762, -0.322_414, [0.35, 0.5, 1.0], 5.5),
];

/// Heliocentric ecliptic x, y (AU) of planet `i` at `centuries` since J2000.
fn planet_xy(i: usize, centuries: f64) -> (f64, f64) {
    let (a, e, l0, ldot, w0, wdot, _, _) = PLANETS[i];
    let l = (l0 + ldot * centuries).to_radians();
    let w = (w0 + wdot * centuries).to_radians();
    let m = (l - w).rem_euclid(std::f64::consts::TAU);
    // Kepler's equation.
    let mut ea = m + e * m.sin();
    for _ in 0..6 {
        ea -= (ea - e * ea.sin() - m) / (1.0 - e * ea.cos());
    }
    let (x, y) = (a * (ea.cos() - e), a * (1.0 - e * e).sqrt() * ea.sin());
    let (sw, cw) = w.sin_cos();
    (x * cw - y * sw, x * sw + y * cw)
}

pub struct Solar {
    layers: Layers,
    stars: Vec<(f32, f32, f32)>,
    size: (f32, f32),
    start: Instant,
}

impl Solar {
    pub fn new(_area: Area) -> Self {
        Solar { layers: Layers::new(), stars: Vec::new(), size: (0.0, 0.0), start: Instant::now() }
    }
}

impl Scene for Solar {
    fn title(&self) -> String {
        crate::library::builtin_title("sonnensystem").unwrap_or_default()
    }

    /// The planets move slowly in real time: a few frames per second are plenty.
    fn pace(&self) -> Pace {
        Pace::Vsync(4)
    }

    fn render(&mut self, ctx: &mut Ctx) -> Result<bool, String> {
        let (w, h) = (ctx.target.w as f32, ctx.target.h as f32);
        let s = ctx.scale;
        if (w, h) != self.size {
            let mut rng = Rng::new(7);
            self.stars = (0..((w * h) / 4000.0) as usize).map(|_| (rng.range(0.0, w as f64) as f32, rng.range(0.0, h as f64) as f32, rng.range(0.2, 0.8) as f32)).collect();
            self.size = (w, h);
        }
        let unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
        let centuries = (unix / 86400.0 - 10957.5) / 36525.0;
        let (cx, cy) = (w / 2.0, h / 2.0);
        // Distances compressed (square root) so the inner planets are not lost.
        let k = h.min(w) * 0.47 / 30.07f32.sqrt();
        let map = |x: f64, y: f64| {
            let r = (x * x + y * y).sqrt();
            let f = if r > 0.0 { (r.sqrt() / r) as f32 * k } else { 0.0 };
            (cx + x as f32 * f, cy - y as f32 * f)
        };
        let l = &mut self.layers;
        l.begin(w, h, [0.0, 0.0, 0.02, 1.0], [0.01, 0.01, 0.04, 1.0]);
        let tw = self.start.elapsed().as_secs_f32();
        for (i, &(x, y, b)) in self.stars.iter().enumerate() {
            let a = b * (0.75 + 0.25 * (tw * 0.7 + i as f32).sin());
            l.normal.disc(x, y, 0.8 * s, [0.8, 0.85, 1.0, a]);
        }
        for i in 0..PLANETS.len() {
            // Orbit from one year of positions around now (outer ones from a full period).
            let period = PLANETS[i].0.powf(1.5) / 100.0; // centuries
            let mut prev = None;
            for j in 0..=180 {
                let t = centuries - period * (j as f64 / 180.0);
                let p = map(planet_xy(i, t).0, planet_xy(i, t).1);
                if let Some(q) = prev {
                    let (qx, qy): (f32, f32) = q;
                    let c = PLANETS[i].6;
                    let fade = 1.0 - j as f32 / 180.0;
                    l.normal.line(qx, qy, p.0, p.1, 1.0 * s, [c[0], c[1], c[2], 0.08 + 0.35 * fade * fade]);
                }
                prev = Some(p);
            }
        }
        // Sun.
        l.glow.radial(cx, cy, 0.0, 60.0 * s, [1.0, 0.75, 0.35, 0.5], [1.0, 0.5, 0.2, 0.0]);
        l.normal.disc(cx, cy, 9.0 * s, [1.0, 0.92, 0.7, 1.0]);
        for (i, p) in PLANETS.iter().enumerate() {
            let (x, y) = planet_xy(i, centuries);
            let (px, py) = map(x, y);
            let c = p.6;
            l.glow.disc(px, py, p.7 * s * 2.2, [c[0], c[1], c[2], 0.15]);
            l.normal.disc(px, py, p.7 * s, [c[0], c[1], c[2], 1.0]);
            if i == 5 {
                l.normal.ring(px, py, p.7 * s * 1.8, 1.4 * s, [0.9, 0.85, 0.65, 0.7]);
            }
        }
        l.draw(ctx);
        Ok(true)
    }
}

// ---- sound spectrum -----------------------------------------------------------------------------

pub struct SpectrumScene {
    layers: Layers,
    levels: [f32; 32],
    peaks: [f32; 32],
    last: Instant,
    start: Instant,
}

impl SpectrumScene {
    pub fn new(_area: Area) -> Self {
        SpectrumScene { layers: Layers::new(), levels: [0.0; 32], peaks: [0.0; 32], last: Instant::now(), start: Instant::now() }
    }
}

impl Scene for SpectrumScene {
    fn title(&self) -> String {
        crate::library::builtin_title("spektrum").unwrap_or_default()
    }

    fn pace(&self) -> Pace {
        Pace::Vsync(60)
    }

    fn wants_audio(&self) -> bool {
        true
    }

    fn render(&mut self, ctx: &mut Ctx) -> Result<bool, String> {
        let (w, h) = (ctx.target.w as f32, ctx.target.h as f32);
        let s = ctx.scale;
        let dt = frame_dt(&mut self.last, ctx.now);
        let bands = ctx.audio.map_or([0.0; 32], |a| a.bands);
        for i in 0..32 {
            // Fast attack, slow release; peaks fall slowly.
            let target = bands[i];
            self.levels[i] += (target - self.levels[i]) * if target > self.levels[i] { 0.6 } else { dt * 4.0 };
            self.peaks[i] = (self.peaks[i] - dt * 0.25).max(self.levels[i]);
        }
        let l = &mut self.layers;
        l.begin(w, h, NIGHT_TOP, NIGHT_BOTTOM);
        let t = self.start.elapsed().as_secs_f32();
        let base = h * 0.78;
        let bw = w / 32.0;
        for i in 0..32 {
            // Idle: a slow wave so the screen is not empty in silence.
            let idle = 0.04 + 0.03 * (t * 0.8 + i as f32 * 0.35).sin();
            let v = self.levels[i].max(idle);
            let bh = v * h * 0.6;
            let x = i as f32 * bw + bw * 0.15;
            let hue = 200.0 + i as f32 * 5.0;
            l.normal.rect(x, base - bh, x + bw * 0.7, base, hsl(hue + 40.0, 0.8, 0.65, 0.95), hsl(hue, 0.8, 0.4, 0.85));
            // Reflection.
            l.normal.rect(x, base, x + bw * 0.7, base + bh * 0.35, hsl(hue, 0.8, 0.4, 0.25), hsl(hue, 0.8, 0.3, 0.0));
            let py = base - self.peaks[i] * h * 0.6;
            l.glow.line(x, py, x + bw * 0.7, py, 2.0 * s, hsl(hue + 60.0, 0.9, 0.7, 0.8));
            l.glow.disc(x + bw * 0.35, base - bh, bw * 0.45, hsl(hue, 0.9, 0.5, 0.06));
        }
        l.draw(ctx);
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn earth_is_one_au_from_the_sun() {
        for c in [0.0, 0.25, 0.5] {
            let (x, y) = planet_xy(2, c);
            let r = (x * x + y * y).sqrt();
            assert!((r - 1.0).abs() < 0.02, "{r}");
        }
    }

    #[test]
    fn pendulum_keeps_its_energy() {
        let energy = |p: &Pendulum| {
            // Kinetic plus potential energy for unit masses and lengths.
            let (a1, a2, w1, w2) = (p.a1, p.a2, p.w1, p.w2);
            0.5 * (2.0 * w1 * w1 + w2 * w2 + 2.0 * w1 * w2 * (a1 - a2).cos()) - 9.81 * (2.0 * a1.cos() + a2.cos())
        };
        let mut p = Pendulum { a1: 2.0, a2: 2.5, w1: 0.0, w2: 0.0 };
        let e0 = energy(&p);
        for _ in 0..10_000 {
            p.rk4(0.001);
        }
        assert!((energy(&p) - e0).abs() < 1e-3);
    }

    #[test]
    fn fourier_reconstructs_the_heart() {
        let f = Fourier::new(Area { w: 100, h: 100, scale: 1.0, hwnd: 0 });
        let mut f = f;
        f.shape = 0;
        f.transform();
        let u = 0.3f32;
        let (mut x, mut y) = (0.0, 0.0);
        for &(k, amp, phase) in &f.coef {
            let a = TAU * k as f32 * u + phase;
            x += amp * a.cos();
            y += amp * a.sin();
        }
        let (tx, ty) = shape_point(0, u);
        assert!((x - tx).abs() < 0.02 && (y - ty).abs() < 0.02, "{x},{y} vs {tx},{ty}");
    }
}
