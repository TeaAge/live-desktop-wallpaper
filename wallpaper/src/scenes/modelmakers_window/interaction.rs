//! Optional pointer interactions. The host provides target pixels only when
//! mouse reactions are enabled. Nothing here captures input or moves focus.
use super::camera::{Journey, View, World, HALF_H, HALF_W};
use super::paint::{Art, Point, GOLD, LIGHT};
use crate::scene::Mouse;

#[derive(Default)]
pub(super) struct Controls {
    pub armed: bool,
    flight: Option<Flight>,
}

// A click brings the next room closer. Integrate the extra travel with a
// smoothstep, so camera speed rejoins its natural pace at both endpoints.
// The clock, train and weather always run at normal speed.
struct Flight {
    age: f64,
    duration: f64,
    extra: f64,
}

fn local(view: View, mouse: Mouse) -> Point {
    (((mouse.x as f64 - view.left) / view.scale) as f32, ((mouse.y as f64 - view.top) / view.scale) as f32)
}

fn on_glass(w: World, (x, y): Point) -> bool {
    (x - w.x).abs() <= HALF_W && (y - w.y).abs() <= HALF_H
}

impl Controls {
    pub fn update(&mut self, journey: &mut Journey, view: View, mouse: Option<Mouse>, dt: f64) {
        if let Some(m) = mouse {
            // Require a fresh press on the visible pane. A drag from an
            // application, holding the button or a disabled mouse is inert.
            if self.armed && m.down && self.flight.is_none() && view.zoom < 26. {
                let w = World::new(journey.id);
                if on_glass(w, local(view, m)) {
                    let left = w.seconds - journey.elapsed;
                    let duration = (left * 0.125).clamp(5., 14.);
                    if left > duration {
                        self.flight = Some(Flight { age: 0., duration, extra: left - duration });
                    }
                }
            }
        }
        self.armed = mouse.is_some_and(|m| !m.down);
        if let Some(f) = &mut self.flight {
            let ease = |u: f64| u * u * (3. - 2. * u);
            let before = f.age / f.duration;
            f.age = (f.age + dt).min(f.duration);
            journey.elapsed += f.extra * (ease(f.age / f.duration) - ease(before));
            if f.age >= f.duration {
                self.flight = None;
            }
        }
        journey.advance(dt);
    }
}

#[derive(Default, Clone, Copy)]
pub(super) struct Response {
    pub window: f32,
    pub prop: f32,
    pub gaze: f32,
    light: f32,
}

const LAMPS: [Point; 3] = [(282., 83.), (391., 78.), (344., 91.)];

impl Response {
    pub fn update(&mut self, room: World, view: View, mouse: Option<Mouse>, dt: f64) -> Option<Mouse> {
        let p = mouse.map(|m| local(view, m));
        let near = |x: f32, y: f32, rx: f32, ry: f32| p.is_some_and(|(u, v)| ((u - x) / rx).powi(2) + ((v - y) / ry).powi(2) < 1.);
        let glass = p.is_some_and(|p| on_glass(room, p));
        let ease = |value: &mut f32, active: bool| {
            let goal = if active { 1. } else { 0. };
            let rate = if active { 7. } else { 3.5 };
            *value += (goal - *value) * (1. - (-dt * rate).exp() as f32);
        };
        // At close range the pane is the whole view. Stop highlighting
        // the frame and pass the pointer through to the next workshop.
        ease(&mut self.window, glass && (0.5..26.).contains(&view.zoom));
        let (x, y, rx, ry) = [
            (115., 238., 72., 40.),
            (566., 248., 73., 40.),
            (119., 236., 72., 40.),
            (123., 127., 64., 51.),
            (91., 101., 38., 52.),
            (221., 187., 14., 24.),
        ][room.family];
        let visible = view.zoom > 0.24;
        ease(&mut self.prop, visible && near(x, y, rx, ry));
        if let Some((u, _)) = p {
            let desired = ((u - (x + 24.)) / 20.).clamp(-1., 1.);
            self.gaze += (desired - self.gaze) * (1. - (-dt * 9.).exp() as f32);
        }
        let light = match room.family {
            0..=2 => {
                let (x, y) = LAMPS[room.family];
                near(x, y - 10., 49., 31.)
            }
            4 => near(527., 78., 32., 41.),
            _ => false,
        };
        ease(&mut self.light, visible && light);
        mouse.filter(|_| glass)
    }

    pub fn lamp(&self, a: &mut Art, w: World, time: f64) {
        if self.light < 0.01 {
            return;
        }
        let (x, y) = LAMPS[w.family];
        a.glow(x, y, 80., 49., 0xffca68, 0.52 * self.light);
        for j in 0..18 {
            let h = ((time * 0.19 + j as f64 * 0.618).fract()) as f32;
            let u = x + (j as f32 * 24.3 + h * 2.1).sin() * (27. + 24. * h);
            a.ellipse(u, y + 6. + h * 64., 0.64, 0.64, LIGHT, 3. * h * (1. - h) * self.light);
        }
    }

    pub fn local(&self, a: &mut Art, w: World, time: f64) {
        if self.prop.max(self.light) < 0.01 {
            return;
        }
        match w.family {
            3 => {
                // A tiny bear constellation appears above the telescope.
                let sky = [(227., 58.), (249., 43.), (270., 45.), (289., 34.), (322., 30.), (316., 52.), (292., 55.), (289., 34.)];
                for pair in sky.windows(2) {
                    a.stroke(pair[0], pair[1], 0.75, 0xffe6ad, self.prop * 0.86);
                }
                for &(x, y) in &sky[..7] {
                    a.glow(x, y, 9., 9., 0x85e2ff, 0.66 * self.prop);
                    a.ellipse(x, y, 1.35, 1.35, 0xfff9d5, self.prop);
                }
                a.glow(175., 90., 12., 13., 0x68f9f2, 0.55 * self.prop);
            }
            4 => {
                for (x, y, k) in [(91., 101., self.prop), (527., 78., self.light)] {
                    a.glow(x, y, 83., 83., 0xff8a30, k * 0.48);
                    a.glow(x, y, 31., 46., LIGHT, k * 0.73);
                    for i in 0..11 {
                        let f = (time * 0.14 + i as f64 * 0.38197).fract() as f32;
                        let u = x + (f * 3. + i as f32 * 1.68).cos() * 36.;
                        a.ellipse(u, y + 34. - f * 82., 0.78, 1.2, LIGHT, k * 3.9 * f * (1. - f));
                    }
                }
            }
            5 => {
                let sweep = (time * 1.1).sin() as f32;
                let tip = (221. + 103. * sweep, 217.);
                a.veil([(220., 176.), (222., 176.), (tip.0 + 14., tip.1), (tip.0 - 14., tip.1)], LIGHT, 0.38 * self.prop);
                a.glow(221., 176., 16., 16., GOLD, 0.9 * self.prop);
                a.ellipse(221., 176., 2.3, 1., 0xffffe8, self.prop);
                a.glow(tip.0, tip.1, 21., 5., LIGHT, 0.59 * self.prop);
            }
            _ => {}
        }
    }
}
