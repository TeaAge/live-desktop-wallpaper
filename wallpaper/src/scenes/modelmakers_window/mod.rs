//! The Modelmaker's Window. The cutting mat, street and next room are drawn
//! with the same projection. A third display list lets us see the next
//! room's own window before the handoff. Recycle the oldest one on entry.
mod camera;
mod paint;
mod room;
mod town;
mod vector;

use crate::gpu::Gpu;
use crate::scene::{Area, Ctx, Pace, Scene};
use camera::{Journey, View, World, HALF_H, HALF_W};
use paint::{Art, Clip, Moving, Shape};
use std::rc::Rc;
use std::time::Instant;
use vector::{Frame, Renderer};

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
    frame: Frame,
    renderer: Option<Renderer>,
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
            frame: Frame::default(),
            renderer: None,
            last: None,
            playing: true,
            dirty: true,
        };
        scene.layout(area.w, area.h);
        scene
    }

    fn layout(&mut self, w: u32, h: u32) {
        let size = (w.max(1) as usize, h.max(1) as usize);
        if size != (self.frame.w, self.frame.h) {
            (self.frame.w, self.frame.h) = size;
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
        self.frame.shapes.clear();
        let (r, b) = (self.frame.w, self.frame.h);
        let view = View::at(r as f64, b as f64, world, self.journey.elapsed);
        paint_room(&mut self.frame, &self.layers, &mut self.moving, view, Clip { x: 0, y: 0, r, b }, self.journey.time);
        self.dirty = false;
    }
}

fn paint_room(frame: &mut Frame, layers: &[Layer], scratch: &mut Art, view: View, clip: Clip, time: f64) {
    let layer = &layers[0];
    let room = layer.world;
    // At street scale the opaque shop front covers the whole attic.
    // Later the backing of the window itself hides even that facade.
    let marks = &layer.art.marks;
    let start = layer.art.covers.iter().rev().copied().find(|&i| marks[i].covers(view, clip)).unwrap_or(0);
    for m in &marks[start..] {
        match m.shape {
            Shape::Interior if layers.len() > 1 && view.zoom > 0.075 => {
                let edge = |v: f64, lo: usize, hi: usize| (v.round() as usize).clamp(lo, hi);
                let x = view.left + view.scale * room.x as f64;
                let y = view.top + view.scale * room.y as f64;
                let (w, h) = (view.scale * HALF_W as f64, view.scale * HALF_H as f64);
                let pane = Clip { x: edge(x - w, clip.x, clip.r), r: edge(x + w, clip.x, clip.r), y: edge(y - h, clip.y, clip.b), b: edge(y + h, clip.y, clip.b) };
                if pane.r > pane.x && pane.b > pane.y {
                    paint_room(frame, &layers[1..], scratch, view.through(room), pane, time);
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
                    Moving::Glass => town::glass(scratch, room, view.zoom as f32, time),
                }
                for p in &scratch.marks {
                    frame.draw(p, view, clip);
                }
            }
            _ => frame.draw(m, view, clip),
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
        self.renderer = None;
        self.dirty = true;
        self.last = None;
        Ok(())
    }
    fn render(&mut self, ctx: &mut Ctx) -> Result<bool, String> {
        self.layout(ctx.target.w, ctx.target.h);
        if !self.tick(ctx.now, ctx.force) {
            return Ok(false);
        }
        if self.renderer.is_none() {
            self.renderer = Some(Renderer::new(ctx.gpu)?);
        }
        self.draw();
        self.renderer.as_ref().unwrap().render(ctx.gpu, &ctx.target, &self.frame);
        Ok(true)
    }
}

#[cfg(test)]
mod tests;
