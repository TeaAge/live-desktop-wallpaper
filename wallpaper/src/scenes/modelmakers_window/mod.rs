//! The Modelmaker's Window. The cutting mat, street and next room are drawn
//! with the same projection. A third display list lets us see the next
//! room's own window before the handoff. Recycle the oldest one on entry.
mod camera;
mod paint;
mod room;
mod town;

use crate::gpu::{Gpu, Texture, BLEND_OPAQUE, FMT_RGBA8};
use crate::scene::{Area, Ctx, Pace, Scene};
use camera::{Journey, View, World, HALF_H, HALF_W};
use paint::{Art, Canvas, Clip, Moving, Shape};
use std::rc::Rc;
use std::time::Instant;

struct Layer {
    world: World,
    art: Art,
}

impl Layer {
    fn new(world: World, mut art: Art) -> Self {
        art.marks.clear();
        art.covers.clear();
        art.detail = 0.;
        room::workshop(&mut art, world);
        Self { world, art }
    }
}

pub struct ModelmakersWindow {
    journey: Journey,
    layers: [Layer; 3],
    moving: Art,
    canvas: Canvas,
    zoom: u32,
    texture: Option<Texture>,
    last: Option<Instant>,
    playing: bool,
    dirty: bool,
}

impl ModelmakersWindow {
    pub fn new(area: Area) -> Self {
        let w = World::new(0);
        let mut scene = Self {
            journey: Journey::default(),
            layers: [Layer::new(w, Art::default()), Layer::new(w.next(), Art::default()), Layer::new(w.next().next(), Art::default())],
            moving: Art::default(),
            canvas: Canvas::default(),
            zoom: 1,
            texture: None,
            last: None,
            playing: true,
            dirty: true,
        };
        scene.layout(area.w, area.h);
        scene
    }

    fn layout(&mut self, w: u32, h: u32) {
        let (w, h) = (w.max(1), h.max(1));
        // Integer texel multiples. Crop the last partial texel at the target
        // instead of alternating between thinner and thicker pixel columns.
        let z = ((h as f64 / 360.).min(w as f64 / 480.).round() as u32).max(w.div_ceil(960)).max(h.div_ceil(720));
        let size = (w.div_ceil(z) as usize, h.div_ceil(z) as usize);
        self.zoom = z;
        if size != (self.canvas.w, self.canvas.h) {
            self.canvas.resize(size.0, size.1);
            self.texture = None;
            self.dirty = true;
        }
    }

    fn tick(&mut self, now: Instant, force: bool) -> bool {
        if self.playing {
            let dt = self.last.replace(now).map_or(0., |last| now.saturating_duration_since(last).as_secs_f64());
            self.journey.advance(dt.min(0.25));
        }
        self.playing || force || self.dirty
    }

    fn draw(&mut self) {
        let world = World::new(self.journey.id);
        if self.layers[0].world != world {
            self.layers.rotate_left(1);
            let mut expected = world;
            for layer in &mut self.layers {
                if layer.world != expected {
                    *layer = Layer::new(expected, std::mem::take(&mut layer.art));
                }
                expected = expected.next();
            }
        }
        let (r, b) = (self.canvas.w, self.canvas.h);
        let view = View::at(r as f64, b as f64, world, self.journey.elapsed);
        paint_room(&mut self.canvas, &self.layers, &mut self.moving, view, Clip { x: 0, y: 0, r, b }, self.journey.time);
        self.dirty = false;
    }
}

/// The local hour and minute now, for the clock's hands. Windows and Linux ask the system for
/// local time; other systems use UTC.
fn clock_time() -> (u32, u32) {
    #[cfg(windows)]
    {
        let mut st = crate::win32::SYSTEMTIME::default();
        // SAFETY: `GetLocalTime` only writes into the struct we pass.
        unsafe { crate::win32::GetLocalTime(&mut st) };
        (st.wHour as u32, st.wMinute as u32)
    }
    #[cfg(target_os = "linux")]
    {
        let [_, _, _, _, hour, minute, _] = crate::linux::local_now();
        (hour as u32, minute as u32)
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        (((secs / 3600) % 24) as u32, ((secs / 60) % 60) as u32)
    }
}

fn paint_room(canvas: &mut Canvas, layers: &[Layer], scratch: &mut Art, view: View, clip: Clip, time: f64) {
    let layer = &layers[0];
    let room = layer.world;
    // At street scale the opaque shop front covers the whole attic.
    // Later the backing of the window itself hides even that facade.
    let marks = &layer.art.marks;
    let start = layer.art.covers.iter().rev().copied().find(|&i| marks[i].covers(view, clip)).unwrap_or(0);
    for m in &marks[start..] {
        match m.shape {
            Shape::Interior if layers.len() > 1 && view.scale > 0.075 => {
                let edge = |v: f64, lo: usize, hi: usize| (v.round() as usize).clamp(lo, hi);
                let x = view.left + view.scale * room.x as f64;
                let y = view.top + view.scale * room.y as f64;
                let (w, h) = (view.scale * HALF_W as f64, view.scale * HALF_H as f64);
                let pane = Clip {
                    x: edge(x - w, clip.x, clip.r),
                    r: edge(x + w, clip.x, clip.r),
                    y: edge(y - h, clip.y, clip.b),
                    b: edge(y + h, clip.y, clip.b),
                };
                if pane.r > pane.x && pane.b > pane.y {
                    paint_room(canvas, &layers[1..], scratch, view.through(room), pane, time);
                }
            }
            Shape::Interior => {}
            Shape::Motion(kind) => {
                scratch.marks.clear();
                scratch.covers.clear();
                scratch.detail = 0.;
                match kind {
                    Moving::Weather => room::weather(scratch, room, time),
                    Moving::Cat => room::cat(scratch, room, time),
                    Moving::Traffic => town::traffic(scratch, room, time),
                    Moving::Water => town::water(scratch, room, time),
                    Moving::Clock => room::clock(scratch, room, time),
                    Moving::Hands => {
                        let (hour, minute) = clock_time();
                        room::hands(scratch, room, hour, minute);
                    }
                    Moving::Glass => town::glass(scratch, room, view.scale as f32, time),
                }
                for p in &scratch.marks {
                    canvas.draw(p, view, clip);
                }
            }
            _ => canvas.draw(m, view, clip),
        }
    }
}

impl Scene for ModelmakersWindow {
    fn title(&self) -> String {
        crate::library::builtin_title("modellfenster").unwrap_or_default()
    }
    fn pace(&self) -> Pace {
        if self.playing {
            Pace::Vsync(30)
        } else {
            Pace::Idle
        }
    }
    fn set_playing(&mut self, on: bool) {
        if self.playing != on {
            self.playing = on;
            self.last = None;
        }
    }
    fn resize(&mut self, w: u32, h: u32, _scale: f32) {
        self.layout(w, h);
        self.dirty = true;
    }
    fn gpu_changed(&mut self, _gpu: &Rc<Gpu>) -> Result<(), String> {
        self.texture = None;
        self.dirty = true;
        self.last = None;
        Ok(())
    }
    fn render(&mut self, ctx: &mut Ctx) -> Result<bool, String> {
        self.layout(ctx.target.w, ctx.target.h);
        if !self.tick(ctx.now, ctx.force) {
            return Ok(false);
        }
        self.draw();
        let gpu = ctx.gpu;
        let (w, h) = (self.canvas.w as u32, self.canvas.h as u32);
        if self.texture.is_none() {
            self.texture = Some(gpu.texture(w, h, FMT_RGBA8, None, false)?);
        }
        let tex = self.texture.as_ref().unwrap();
        gpu.update(tex, self.canvas.px.as_flattened(), w * 4);
        gpu.begin(&ctx.target);
        gpu.quad(&ctx.target, &tex.srv, [0., 0., 1., 1.], [0., 0., (w * self.zoom) as f32, (h * self.zoom) as f32], 1., BLEND_OPAQUE, true);
        Ok(true)
    }
}

#[cfg(test)]
mod tests;
