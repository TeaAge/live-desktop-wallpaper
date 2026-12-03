//! The cat house: a pixel-art room with the six cats of the Pet Cats Pack (CC0, LuizMelo).
//! They wander about, sit, sleep, groom, stretch, meow and jump onto the cat tree; now and then
//! one goes into one of the little houses and disappears, and later a cat comes out of a door.
//! A click on a cat makes her sit and meow, a click on the floor calls the nearest awake cat.
//! The window shows the time of day, and at night the room gets dark around the lamp.
//!
//! Everything is drawn into a small picture about 180 pixels high, enlarged without smoothing.

use std::rc::Rc;
use std::time::Instant;

use windmill_cat::sprites::{Clip, Sprites, Tint, CELL, FOOT};

use crate::gpu::{Gpu, Texture, FMT_RGBA8};
use crate::scene::{Area, Ctx, Pace, Scene};
use crate::win32::{GetLocalTime, SYSTEMTIME};

type Rgb = [u8; 3];

const ROWS: f32 = 180.0;
const WALK: f32 = 14.0;
const RUN: f32 = 42.0;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn f(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.f()
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

// ---- drawing -----------------------------------------------------------------------------------

struct Canvas {
    w: usize,
    h: usize,
    px: Vec<u8>,
}

impl Canvas {
    fn new(w: usize, h: usize) -> Canvas {
        Canvas { w, h, px: vec![255; w * h * 4] }
    }

    fn set(&mut self, x: i32, y: i32, c: Rgb) {
        if x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h {
            let i = (y as usize * self.w + x as usize) * 4;
            self.px[i..i + 3].copy_from_slice(&c);
        }
    }

    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: Rgb) {
        for yy in y.max(0)..(y + h).min(self.h as i32) {
            for xx in x.max(0)..(x + w).min(self.w as i32) {
                self.set(xx, yy, c);
            }
        }
    }

    /// A 50×50 sprite cell (straight RGBA) with its foot point at (x, y), mirrored for `left`,
    /// darkened by `light`, and only where `keep` allows.
    fn sprite(&mut self, px: &[u8], x: i32, y: i32, left: bool, light: f32, keep: &dyn Fn(i32, i32) -> bool) {
        let n = CELL as i32;
        let ox = x - if left { n - 1 - FOOT.0 } else { FOOT.0 };
        let oy = y - FOOT.1;
        for sy in 0..n {
            for sx in 0..n {
                let p = &px[((sy * n + sx) * 4) as usize..][..4];
                if p[3] < 128 {
                    continue;
                }
                let dx = if left { n - 1 - sx } else { sx };
                let (tx, ty) = (ox + dx, oy + sy);
                if keep(tx, ty) {
                    self.set(tx, ty, shade([p[0], p[1], p[2]], light));
                }
            }
        }
    }
}

fn shade(c: Rgb, k: f32) -> Rgb {
    [(c[0] as f32 * k).min(255.0) as u8, (c[1] as f32 * k).min(255.0) as u8, (c[2] as f32 * k).min(255.0) as u8]
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    let m = |i: usize| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t) as u8;
    [m(0), m(1), m(2)]
}

// ---- the room --------------------------------------------------------------------------------

struct House {
    x: i32,
    /// Bottom of the front wall.
    y: i32,
    w: i32,
    h: i32,
    wall: Rgb,
    roof: Rgb,
}

impl House {
    /// x, y (top), width and height of the door opening.
    fn door(&self) -> (i32, i32, i32, i32) {
        (self.x + self.w / 2 - 7, self.y - 15, 14, 15)
    }

    fn center(&self) -> f32 {
        (self.x + self.w / 2) as f32
    }

    /// Is (x, y) inside the round-topped door?
    fn in_door(&self, x: i32, y: i32) -> bool {
        let (dx, dy, dw, dh) = self.door();
        if x < dx || x >= dx + dw || y < dy || y >= dy + dh {
            return false;
        }
        let r = dw as f32 / 2.0;
        let cy = dy as f32 + r;
        if (y as f32) < cy {
            let cx = dx as f32 + r - 0.5;
            let (ex, ey) = (x as f32 - cx, y as f32 + 0.5 - cy);
            return ex * ex + ey * ey <= r * r;
        }
        true
    }

    /// Covered by the front wall or the roof (not the door)?
    fn covers(&self, x: i32, y: i32) -> bool {
        let top = self.y - self.h;
        let in_wall = x >= self.x && x < self.x + self.w && y >= top && y < self.y;
        let roof_h = 12;
        let in_roof = y >= top - roof_h && y < top && {
            let k = (y - (top - roof_h)) as f32 / roof_h as f32;
            let half = (self.w as f32 / 2.0 + 3.0) * k;
            let c = self.x as f32 + self.w as f32 / 2.0;
            (x as f32) >= c - half && (x as f32) < c + half
        };
        (in_wall || in_roof) && !self.in_door(x, y)
    }

    /// The area of the front and roof, for clipping.
    fn bounds(&self, x: i32, y: i32) -> bool {
        x >= self.x - 4 && x < self.x + self.w + 4 && y >= self.y - self.h - 12 && y < self.y
    }
}

struct Level {
    x0: i32,
    x1: i32,
    y: i32,
}

struct Room {
    w: i32,
    h: i32,
    floor: i32,
    houses: Vec<House>,
    tree_x: i32,
    levels: Vec<Level>,
    lamp_x: i32,
}

impl Room {
    fn new(w: i32, h: i32) -> Room {
        let floor = h - 50;
        let hw = 36;
        let houses = vec![
            House { x: (w as f32 * 0.04) as i32, y: floor + 14, w: hw, h: 30, wall: [168, 72, 60], roof: [104, 44, 40] },
            House { x: (w as f32 * 0.36) as i32, y: floor + 14, w: hw, h: 30, wall: [72, 112, 154], roof: [44, 70, 102] },
            House { x: (w as f32 * 0.56) as i32, y: floor + 14, w: hw, h: 30, wall: [201, 162, 74], roof: [136, 104, 44] },
        ];
        let tree_x = (w as f32 * 0.8) as i32;
        let levels = vec![Level { x0: tree_x - 4, x1: tree_x + 22, y: floor - 24 }, Level { x0: tree_x - 22, x1: tree_x + 4, y: floor - 58 }];
        Room { w, h, floor, houses, tree_x, levels, lamp_x: (w as f32 * 0.93) as i32 }
    }

    fn floor_band(&self) -> (f32, f32) {
        ((self.floor + 20) as f32, (self.h - 5) as f32)
    }

    /// The room without the houses' fronts and the cats, lit for `hour` (0..24).
    fn draw(&self, c: &mut Canvas, hour: f32, seed: u64) {
        let (w, h, floor) = (self.w, self.h, self.floor);
        let light = daylight(hour);
        let l = |col: Rgb| shade(col, 0.45 + 0.55 * light);
        // Wallpaper: stripes and a small pattern.
        for y in 0..floor - 4 {
            for x in 0..w {
                let stripe = (x / 5) % 3 == 0;
                let mut col = if stripe { [84, 108, 116] } else { [76, 98, 106] };
                if !stripe && x % 15 == 7 && y % 12 == 6 {
                    col = [96, 122, 128];
                }
                c.set(x, y, l(col));
            }
        }
        c.rect(0, 0, w, 3, l([58, 74, 80]));
        c.rect(0, 3, w, 1, l([98, 122, 128]));
        // Baseboard.
        c.rect(0, floor - 4, w, 4, l([60, 46, 40]));
        c.rect(0, floor - 4, w, 1, l([96, 76, 62]));
        // Floor boards.
        for y in floor..h {
            let row = (y - floor) / 7;
            for x in 0..w {
                let joint = (x + row * 23) % 41 == 0;
                let top = (y - floor) % 7 == 0;
                let col = if top || joint {
                    [86, 62, 42]
                } else if row % 2 == 0 {
                    [124, 90, 60]
                } else {
                    [114, 82, 54]
                };
                c.set(x, y, l(col));
            }
        }
        // Rug.
        let (rx0, rx1, ry0, ry1) = ((w as f32 * 0.2) as i32, (w as f32 * 0.66) as i32, floor + 22, h - 6);
        for y in ry0..ry1 {
            for x in rx0..rx1 {
                let edge = y - ry0 < 2 || ry1 - y <= 2 || x - rx0 < 2 || rx1 - x <= 2;
                let inner = y - ry0 == 4 || ry1 - y == 5 || x - rx0 == 4 || rx1 - x == 5;
                let dot = (x - rx0) % 8 == 4 && (y - ry0) % 6 == 3 && !edge;
                let col = if edge {
                    [108, 48, 44]
                } else if inner || dot {
                    [204, 158, 96]
                } else {
                    [150, 70, 62]
                };
                c.set(x, y, l(col));
            }
        }
        // Window with the sky of the hour.
        let (wx, wy, ww, wh) = ((w as f32 * 0.16) as i32, 22, 58, 46);
        let (top_col, bottom_col) = (sky(hour, 0.0), sky(hour, 1.0));
        for y in 0..wh {
            for x in 0..ww {
                c.set(wx + x, wy + y, mix(top_col, bottom_col, y as f32 / wh as f32));
            }
        }
        if light < 0.35 {
            // Stars and the moon.
            let mut r = Rng(seed | 1);
            for _ in 0..14 {
                let (sx, sy) = (wx + 2 + r.below(ww as usize - 4) as i32, wy + 2 + r.below(wh as usize / 2) as i32);
                c.set(sx, sy, [230, 230, 210]);
            }
            c.rect(wx + ww - 16, wy + 7, 5, 5, [236, 232, 200]);
            c.rect(wx + ww - 15, wy + 6, 3, 7, [236, 232, 200]);
            c.rect(wx + ww - 14, wy + 7, 3, 4, top_col);
        } else {
            // The sun, lower in the morning and evening, and a hill.
            let sy = wy + 6 + ((1.0 - light) * 26.0) as i32;
            c.rect(wx + 12, sy, 6, 6, [252, 226, 130]);
            c.rect(wx + 11, sy + 1, 8, 4, [252, 226, 130]);
            for x in 0..ww {
                let hy = wy + wh - 8 + ((x as f32 * 0.12).sin() * 3.0) as i32;
                for y in hy..wy + wh {
                    c.set(wx + x, y, l([92, 134, 88]));
                }
            }
        }
        let frame = l([232, 220, 200]);
        c.rect(wx - 3, wy - 3, ww + 6, 3, frame);
        c.rect(wx - 3, wy + wh, ww + 6, 3, frame);
        c.rect(wx - 3, wy, 3, wh, frame);
        c.rect(wx + ww, wy, 3, wh, frame);
        c.rect(wx + ww / 2 - 1, wy, 2, wh, frame);
        c.rect(wx, wy + wh / 2 - 1, ww, 2, frame);
        c.rect(wx - 6, wy + wh + 3, ww + 12, 2, l([196, 180, 156]));
        // Curtains and rod.
        c.rect(wx - 12, wy - 8, ww + 24, 2, l([90, 70, 58]));
        for (cx, flip) in [(wx - 12, 0), (wx + ww + 2, 1)] {
            for y in wy - 6..wy + wh + 10 {
                for k in 0..10 {
                    let fold = (k + flip) % 3 == 0;
                    c.set(cx + k, y, l(if fold { [150, 76, 62] } else { [182, 96, 78] }));
                }
            }
        }
        // A picture on the wall.
        let (px0, py0) = ((w as f32 * 0.42) as i32, 28);
        c.rect(px0, py0, 26, 20, l([132, 98, 60]));
        c.rect(px0 + 2, py0 + 2, 22, 16, l([210, 196, 160]));
        for x in 0..22 {
            let y = py0 + 12 - ((x as f32 * 0.5).sin() * 3.0) as i32;
            c.rect(px0 + 2 + x, y, 1, 2, l([92, 120, 140]));
        }
        // Shelf with a plant and books.
        let (sx, sy) = ((w as f32 * 0.6) as i32, floor - 72);
        c.rect(sx, sy, 50, 4, l([110, 78, 52]));
        c.rect(sx, sy, 50, 1, l([144, 106, 72]));
        c.rect(sx + 6, sy + 4, 2, 5, l([80, 58, 40]));
        c.rect(sx + 42, sy + 4, 2, 5, l([80, 58, 40]));
        c.rect(sx + 4, sy - 8, 9, 8, l([184, 98, 70]));
        c.rect(sx + 3, sy - 9, 11, 2, l([160, 82, 60]));
        for (dx, dy) in [(0, -14), (3, -18), (6, -15), (9, -19), (11, -13), (1, -11), (8, -12), (5, -21)] {
            c.rect(sx + 3 + dx, sy + dy, 3, 4, l([86, 144, 82]));
        }
        for (i, col) in [[122, 66, 74], [70, 96, 128], [194, 160, 82], [96, 120, 88]].iter().enumerate() {
            let i = i as i32;
            c.rect(sx + 24 + i * 5, sy - 11 + i % 2, 4, 11 - i % 2, l(*col));
        }
        // The cat tree: base, rope post, two platforms and a top.
        let tx = self.tree_x;
        c.rect(tx - 14, floor + 6, 34, 5, l([150, 126, 94]));
        c.rect(tx - 14, floor + 6, 34, 1, l([176, 150, 114]));
        for y in floor - 70..floor + 6 {
            for k in 0..6 {
                c.set(tx + k, y, l(if (y + k) % 4 == 0 { [170, 148, 108] } else { [204, 184, 140] }));
            }
        }
        for lv in &self.levels {
            c.rect(lv.x0, lv.y, lv.x1 - lv.x0, 4, l([122, 98, 140]));
            c.rect(lv.x0, lv.y, lv.x1 - lv.x0, 1, l([150, 124, 168]));
            c.rect(lv.x0, lv.y + 4, lv.x1 - lv.x0, 1, l([92, 72, 106]));
        }
        c.rect(tx - 3, floor - 74, 12, 4, l([122, 98, 140]));
        // The lamp, and the warm light it gives at night.
        let lx = self.lamp_x;
        c.rect(lx, floor - 64, 2, 70, l([60, 52, 48]));
        c.rect(lx - 6, floor + 6, 14, 2, l([60, 52, 48]));
        let glow = (1.0 - light).clamp(0.0, 1.0);
        for k in 0..12 {
            let half = 4 + k / 2;
            c.rect(lx + 1 - half, floor - 78 + k, half * 2, 1, mix(l([226, 196, 140]), [255, 230, 160], glow));
        }
        if glow > 0.05 {
            let cy = floor - 30;
            for y in (cy - 72).max(0)..h {
                for x in (lx - 70).max(0)..(lx + 70).min(w) {
                    let d = ((((x - lx) * (x - lx)) as f32) / 4900.0 + (((y - cy) * (y - cy)) as f32) / 5000.0).sqrt();
                    if d < 1.0 {
                        let i = (y as usize * c.w + x as usize) * 4;
                        let k = glow * (1.0 - d) * 0.45;
                        for (ch, warm) in [255.0f32, 214.0, 150.0].iter().enumerate() {
                            let v = c.px[i + ch] as f32;
                            c.px[i + ch] = (v + (warm - v) * k) as u8;
                        }
                    }
                }
            }
        }
        // The dark insides of the houses, seen through the doors.
        for hs in &self.houses {
            let (dx, dy, dw, dh) = hs.door();
            for y in dy..dy + dh {
                for x in dx..dx + dw {
                    if hs.in_door(x, y) {
                        c.set(x, y, [26, 22, 26]);
                    }
                }
            }
        }
    }

    /// The fronts of the houses, drawn over the cats walking in and out.
    fn draw_houses(&self, c: &mut Canvas, light: f32) {
        let l = |col: Rgb| shade(col, 0.45 + 0.55 * light);
        for hs in &self.houses {
            let top = hs.y - hs.h;
            for y in top - 12..hs.y {
                for x in hs.x - 4..hs.x + hs.w + 4 {
                    if !hs.covers(x, y) {
                        continue;
                    }
                    let col = if y < top {
                        if (y - top) % 3 == 0 {
                            shade(hs.roof, 0.8)
                        } else {
                            hs.roof
                        }
                    } else if x == hs.x || x == hs.x + hs.w - 1 || y == hs.y - 1 {
                        shade(hs.wall, 0.72)
                    } else if (y - top) % 6 == 0 {
                        shade(hs.wall, 0.88)
                    } else {
                        hs.wall
                    };
                    c.set(x, y, l(col));
                }
            }
            // Door frame and a little name plate.
            let (dx, dy, dw, dh) = hs.door();
            for y in dy - 1..dy + dh {
                for x in dx - 1..dx + dw + 1 {
                    if !hs.in_door(x, y) && (hs.in_door(x + 1, y) || hs.in_door(x - 1, y) || hs.in_door(x, y + 1)) {
                        c.set(x, y, l(shade(hs.wall, 0.6)));
                    }
                }
            }
            c.rect(hs.x + hs.w / 2 - 5, top + 4, 10, 4, l([236, 226, 204]));
            c.rect(hs.x + hs.w / 2 - 3, top + 5, 6, 1, l([120, 100, 90]));
        }
    }
}

/// 0 at night, 1 in daylight, smooth at dawn and dusk.
fn daylight(hour: f32) -> f32 {
    let up = ((hour - 6.0) / 1.5).clamp(0.0, 1.0);
    let down = ((20.5 - hour) / 1.5).clamp(0.0, 1.0);
    up.min(down)
}

fn sky(hour: f32, t: f32) -> Rgb {
    let day = mix([110, 170, 222], [176, 214, 236], t);
    let night = mix([14, 18, 40], [34, 40, 72], t);
    let dusk = mix([96, 90, 150], [240, 150, 96], t);
    let d = daylight(hour);
    let edge = 1.0 - (d - 0.5).abs() * 2.0;
    mix(mix(night, day, d), dusk, edge * 0.8)
}

// ---- the cats ----------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Next {
    None,
    Enter(usize),
    Climb(usize),
}

#[derive(Clone, Copy, PartialEq)]
enum St {
    Idle(f32),
    Sit(f32),
    LieDown,
    Lie(f32, bool),
    GetUp,
    Groom(f32),
    Stretch,
    Meow,
    Walk { tx: f32, ty: f32, run: bool, next: Next },
    Jump { x0: f32, y0: f32, x1: f32, y1: f32, dur: f32, level: Option<usize> },
    /// Through the door into a house, then gone.
    Enter(usize),
    /// At home, for this many more seconds at least.
    Inside(f32),
    /// Out of a house's door onto the floor.
    Emerge(usize),
}

struct Pet {
    look: usize,
    x: f32,
    y: f32,
    left: bool,
    st: St,
    t: f32,
    level: Option<usize>,
    /// The house she is walking into or out of: drawn behind its front.
    behind: Option<usize>,
    meow_t: f32,
}

impl Pet {
    fn out(&self) -> bool {
        !matches!(self.st, St::Inside(_))
    }

    fn awake(&self) -> bool {
        !matches!(self.st, St::Lie(_, true) | St::Inside(_) | St::Enter(_))
    }
}

pub struct CatHouse {
    looks: Vec<Sprites>,
    meow: Vec<Vec<u8>>,
    pets: Vec<Pet>,
    room: Option<Room>,
    bg: Option<Canvas>,
    bg_key: (i32, i32, i32),
    canvas: Canvas,
    zoom: f32,
    tex: Option<Texture>,
    rng: Rng,
    last: Option<Instant>,
    was_down: bool,
    playing: bool,
    next_swap: f32,
}

impl CatHouse {
    pub fn new(area: Area) -> Result<CatHouse, String> {
        let mut looks = Vec::new();
        for cat in 0..6 {
            looks.push(Sprites::load(Tint { cat, hue: 0.0, mul: [1.0; 3] })?);
        }
        // The pack's little "meow" bubble: three frames of 16×16.
        let (mw, mh, mpx) = windmill_cat::unpng::decode(include_bytes!("../../../cat/assets/petcats/Meow-VFX.png"))?;
        let meow = (0..mw / 16)
            .map(|f| {
                let mut out = vec![0u8; 16 * 16 * 4];
                for y in 0..mh.min(16) {
                    for x in 0..16 {
                        let s = &mpx[(y * mw + f * 16 + x) * 4..][..4];
                        out[(y * 16 + x) * 4..][..4].copy_from_slice(s);
                    }
                }
                out
            })
            .collect();
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(7, |d| d.as_nanos() as u64) | 1;
        let mut s = CatHouse {
            looks,
            meow,
            pets: Vec::new(),
            room: None,
            bg: None,
            bg_key: (0, 0, -1),
            canvas: Canvas::new(1, 1),
            zoom: 1.0,
            tex: None,
            rng: Rng(seed),
            last: None,
            was_down: false,
            playing: false,
            next_swap: 20.0,
        };
        s.layout(area.w, area.h);
        Ok(s)
    }

    /// How many cats are out at a time, for the width of the room.
    fn wanted(&self) -> usize {
        self.room.as_ref().map_or(2, |r| ((r.w as f32 / 110.0) as usize).clamp(2, 4))
    }

    fn layout(&mut self, tw: u32, th: u32) {
        let zoom = (th as f32 / ROWS).round().max(2.0);
        let (w, h) = ((tw as f32 / zoom).ceil() as i32, (th as f32 / zoom).ceil() as i32);
        if self.room.as_ref().is_some_and(|r| (r.w, r.h) == (w, h)) && self.zoom == zoom {
            return;
        }
        self.zoom = zoom;
        let room = Room::new(w, h);
        self.canvas = Canvas::new(w as usize, h as usize);
        self.bg = None;
        let (y0, y1) = room.floor_band();
        self.room = Some(room);
        // Six cats in random order; the first few are out, the rest at home.
        let out = self.wanted();
        let mut order: Vec<usize> = (0..6).collect();
        for i in (1..order.len()).rev() {
            let j = self.rng.below(i + 1);
            order.swap(i, j);
        }
        let mut pets = Vec::new();
        for (k, &look) in order.iter().enumerate() {
            pets.push(Pet {
                look,
                x: self.rng.range(20.0, w as f32 - 20.0),
                y: self.rng.range(y0, y1),
                left: self.rng.f() < 0.5,
                st: if k < out { St::Idle(self.rng.range(1.0, 4.0)) } else { St::Inside(self.rng.range(10.0, 120.0)) },
                t: self.rng.range(0.0, 3.0),
                level: None,
                behind: None,
                meow_t: 0.0,
            });
        }
        self.pets = pets;
    }

    /// Something new to do, when the last thing is over.
    fn choose(&mut self, i: usize, night: bool) {
        let room = self.room.as_ref().unwrap();
        let (y0, y1) = room.floor_band();
        let w = room.w as f32;
        let (px, lying, level) = (self.pets[i].x, matches!(self.pets[i].st, St::Lie(..)), self.pets[i].level);
        let taken: Vec<usize> = self.pets.iter().filter_map(|q| q.level).collect();
        let busy: Vec<usize> = self.pets.iter().filter_map(|q| q.behind).collect();
        let r = self.rng.f();
        let st = if let Some(lv) = level {
            // On the cat tree: mostly rest there, then jump down.
            if lying {
                if r < 0.6 {
                    St::GetUp
                } else {
                    St::Lie(self.rng.range(10.0, 30.0), night)
                }
            } else if r < 0.55 {
                St::LieDown
            } else if r < 0.7 {
                St::Groom(self.rng.range(3.0, 7.0))
            } else {
                let x1 = room.tree_x as f32 + if lv == 0 { 32.0 } else { -32.0 };
                let y = self.pets[i].y;
                St::Jump { x0: px, y0: y, x1, y1: self.rng.range(y0, y1), dur: 0.55, level: None }
            }
        } else if lying {
            St::GetUp
        } else {
            let sleepy = if night { 0.35 } else { 0.15 };
            let run = self.rng.f() < 0.12;
            if r < 0.3 {
                St::Walk { tx: self.rng.range(14.0, w - 14.0), ty: self.rng.range(y0, y1), run, next: Next::None }
            } else if r < 0.3 + sleepy {
                St::LieDown
            } else if r < 0.55 + sleepy * 0.5 {
                St::Sit(self.rng.range(3.0, 9.0))
            } else if r < 0.65 + sleepy * 0.5 {
                St::Groom(self.rng.range(3.0, 8.0))
            } else if r < 0.7 + sleepy * 0.5 {
                St::Stretch
            } else if r < 0.75 + sleepy * 0.5 {
                St::Meow
            } else if r < 0.86 + sleepy * 0.5 {
                // Up the cat tree, if a level is free.
                match (0..room.levels.len()).find(|l| !taken.contains(l)) {
                    Some(lv) => St::Walk { tx: room.tree_x as f32 + if lv == 0 { 32.0 } else { -26.0 }, ty: y0 + 2.0, run: false, next: Next::Climb(lv) },
                    None => St::Sit(4.0),
                }
            } else {
                // Home for a while, through a door nobody else is using.
                let free: Vec<usize> = (0..room.houses.len()).filter(|h| !busy.contains(h)).collect();
                if free.is_empty() {
                    St::Idle(3.0)
                } else {
                    let h = free[self.rng.below(free.len())];
                    let c = room.houses[h].center();
                    St::Walk { tx: c + if px < c { -18.0 } else { 18.0 }, ty: room.houses[h].y as f32, run: false, next: Next::Enter(h) }
                }
            }
        };
        let p = &mut self.pets[i];
        p.st = st;
        p.t = 0.0;
    }

    fn step(&mut self, dt: f32, night: bool, click: Option<(f32, f32)>, hover: Option<(f32, f32)>) {
        let want = self.wanted();
        let Some(room) = self.room.as_ref() else { return };
        let (y0, y1) = room.floor_band();
        // A click: on a cat she meows; on the floor the nearest awake cat comes.
        if let Some((cx, cy)) = click {
            let hit = self.pets.iter().position(|p| p.out() && p.behind.is_none() && (cx - p.x).abs() < 12.0 && cy < p.y + 2.0 && cy > p.y - 16.0);
            if let Some(i) = hit {
                let p = &mut self.pets[i];
                if !matches!(p.st, St::Jump { .. }) {
                    p.st = St::Meow;
                    p.t = 0.0;
                    p.left = cx < p.x;
                }
            } else if cy >= y0 - 4.0 {
                let d = |p: &Pet| (p.x - cx).abs() + (p.y - cy).abs();
                let best = self
                    .pets
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| p.awake() && p.level.is_none() && p.behind.is_none() && !matches!(p.st, St::Jump { .. } | St::Emerge(_)))
                    .min_by(|a, b| d(a.1).total_cmp(&d(b.1)));
                if let Some((i, _)) = best {
                    let p = &mut self.pets[i];
                    p.st = St::Walk { tx: cx, ty: cy.clamp(y0, y1), run: (p.x - cx).abs() > 60.0, next: Next::None };
                    p.t = 0.0;
                }
            }
        }
        // Now and then one comes out of a house.
        self.next_swap -= dt;
        if self.next_swap <= 0.0 {
            self.next_swap = self.rng.range(25.0, 70.0);
            let out = self.pets.iter().filter(|p| p.out()).count();
            if out < want {
                let waiting: Vec<usize> = self.pets.iter().enumerate().filter(|(_, p)| matches!(p.st, St::Inside(t) if t <= 0.0)).map(|(i, _)| i).collect();
                let busy: Vec<usize> = self.pets.iter().filter_map(|q| q.behind).collect();
                let free: Vec<usize> = (0..room.houses.len()).filter(|h| !busy.contains(h)).collect();
                if !waiting.is_empty() && !free.is_empty() {
                    let i = waiting[self.rng.below(waiting.len())];
                    let h = free[self.rng.below(free.len())];
                    let c = room.houses[h].center();
                    let left = self.rng.f() < 0.5;
                    let p = &mut self.pets[i];
                    p.x = c + if left { 6.0 } else { -6.0 };
                    p.y = room.houses[h].y as f32;
                    p.left = left;
                    p.behind = Some(h);
                    p.level = None;
                    p.st = St::Emerge(h);
                    p.t = 0.0;
                }
            }
        }
        let mut redo = Vec::new();
        for (i, p) in self.pets.iter_mut().enumerate() {
            p.t += dt;
            p.meow_t = (p.meow_t - dt).max(0.0);
            // Turn towards the pointer when it is near and she is idle.
            if let (Some((hx, hy)), St::Idle(_) | St::Sit(_)) = (hover, p.st) {
                if (hx - p.x).abs() < 50.0 && (hy - p.y).abs() < 40.0 && (hx - p.x).abs() > 4.0 {
                    p.left = hx < p.x;
                }
            }
            let done = match p.st {
                St::Idle(d) | St::Sit(d) | St::Groom(d) | St::Lie(d, _) => p.t >= d,
                St::LieDown => {
                    if p.t >= 0.7 {
                        let sleep = night || (p.look + i) % 2 == 0;
                        p.st = St::Lie(if sleep { 40.0 } else { 12.0 } + (i as f32 * 7.3) % 20.0, sleep);
                        p.t = 0.0;
                    }
                    false
                }
                St::GetUp => p.t >= 0.6,
                St::Stretch => p.t >= 1.45,
                St::Meow => {
                    if p.t <= dt * 1.5 {
                        p.meow_t = 1.0;
                    }
                    p.t >= 0.9
                }
                St::Walk { tx, ty, run, next } => {
                    let (dx, dy) = (tx - p.x, ty - p.y);
                    let d = (dx * dx + dy * dy).sqrt();
                    let v = if run { RUN } else { WALK } * dt;
                    if d <= v {
                        p.x = tx;
                        p.y = ty;
                        match next {
                            Next::None => true,
                            Next::Enter(h) => {
                                p.behind = Some(h);
                                p.left = room.houses[h].center() < p.x;
                                p.st = St::Enter(h);
                                p.t = 0.0;
                                false
                            }
                            Next::Climb(lv) => {
                                let level = &room.levels[lv];
                                let x1 = (level.x0 + level.x1) as f32 / 2.0;
                                p.left = x1 < p.x;
                                p.st = St::Jump { x0: p.x, y0: p.y, x1, y1: level.y as f32, dur: 0.6, level: Some(lv) };
                                p.t = 0.0;
                                false
                            }
                        }
                    } else {
                        p.x += dx / d * v;
                        p.y += dy / d * v;
                        if dx.abs() > 0.5 {
                            p.left = dx < 0.0;
                        }
                        false
                    }
                }
                St::Jump { x0, y0, x1, y1, dur, level } => {
                    let k = (p.t / dur).min(1.0);
                    p.x = x0 + (x1 - x0) * k;
                    p.y = y0 + (y1 - y0) * k - k * (1.0 - k) * 4.0 * 26.0;
                    p.left = x1 < x0;
                    if k >= 1.0 {
                        p.level = level;
                        true
                    } else {
                        false
                    }
                }
                St::Enter(h) => {
                    // Sideways through the door into the dark, until the front hides her.
                    let goal = room.houses[h].center() + if p.left { -30.0 } else { 30.0 };
                    p.x += if p.left { -WALK * dt } else { WALK * dt };
                    if (p.left && p.x <= goal) || (!p.left && p.x >= goal) {
                        p.behind = None;
                        p.level = None;
                        p.st = St::Inside(40.0 + (i as f32 * 13.7) % 80.0);
                        p.t = 0.0;
                    }
                    false
                }
                St::Inside(t) => {
                    p.st = St::Inside(t - dt);
                    false
                }
                St::Emerge(h) => {
                    // Out through the door, then forward onto the floor.
                    let c = room.houses[h].center();
                    let v = WALK * dt;
                    if (p.x - c).abs() < 20.0 {
                        p.x += if p.left { -v } else { v };
                    } else {
                        p.behind = None;
                        p.y += v * 0.8;
                        if p.y >= y0 + 4.0 {
                            p.st = St::Idle(1.0);
                            p.t = 0.0;
                        }
                    }
                    false
                }
            };
            if done {
                redo.push(i);
            }
        }
        for i in redo {
            self.choose(i, night);
        }
    }

    /// The strip and frame for a cat's state.
    fn frame_of(&self, p: &Pet) -> (Clip, usize) {
        let sp = &self.looks[p.look];
        let f = |clip: Clip, fps: f32, t: f32| (clip, (t * fps) as usize % sp.len(clip).max(1));
        match p.st {
            St::Idle(_) => f(Clip::Idle, 7.0, p.t),
            St::Sit(_) => (Clip::Sitting, 0),
            St::LieDown => (Clip::Laying, ((p.t * 11.0) as usize).min(sp.len(Clip::Laying) - 1)),
            St::GetUp => {
                let n = sp.len(Clip::Laying);
                (Clip::Laying, n - 1 - ((p.t * 12.0) as usize).min(n - 1))
            }
            St::Lie(_, true) => (if (p.t * 0.7) as u32 % 2 == 0 { Clip::Sleep1 } else { Clip::Sleep2 }, 0),
            St::Lie(_, false) => (Clip::Laying, sp.len(Clip::Laying) - 1),
            St::Groom(_) => match ((p.t / 2.0) as u32) % 3 {
                0 => f(Clip::Lick1, 8.0, p.t),
                1 => f(Clip::Lick2, 8.0, p.t),
                _ => f(Clip::Itch, 9.0, p.t),
            },
            St::Stretch => (Clip::Stretching, ((p.t * 9.0) as usize).min(sp.len(Clip::Stretching) - 1)),
            St::Meow => f(Clip::Meow, 8.0, p.t),
            St::Walk { run: true, .. } => f(Clip::Run, 14.0, p.t),
            St::Walk { .. } | St::Enter(_) | St::Emerge(_) => f(Clip::Walk, 10.0, p.t),
            St::Jump { .. } => (Clip::Run, 3),
            St::Inside(_) => (Clip::Idle, 0),
        }
    }

    fn draw(&mut self, hour: f32) {
        let Some(room) = self.room.as_ref() else { return };
        let light = daylight(hour);
        let key = (room.w, room.h, (hour * 4.0) as i32);
        if self.bg.is_none() || self.bg_key != key {
            let mut bg = Canvas::new(room.w as usize, room.h as usize);
            room.draw(&mut bg, hour, 0x5EED_0000 + (key.2 / 8) as u64);
            self.bg = Some(bg);
            self.bg_key = key;
        }
        if let Some(bg) = self.bg.as_ref() {
            self.canvas.px.copy_from_slice(&bg.px);
        }
        let k = 0.5 + 0.5 * light;
        let mut order: Vec<usize> = (0..self.pets.len()).filter(|&i| self.pets[i].out()).collect();
        order.sort_by(|&a, &b| self.pets[a].y.total_cmp(&self.pets[b].y));
        // Cats going in or out: behind the fronts, seen through the door only.
        for &i in &order {
            let p = &self.pets[i];
            if let Some(h) = p.behind {
                let (clip, fr) = self.frame_of(p);
                let hs = &room.houses[h];
                let keep = |x: i32, y: i32| hs.in_door(x, y) || !hs.bounds(x, y);
                self.canvas.sprite(&self.looks[p.look].frame(clip, fr).px, p.x.round() as i32, p.y.round() as i32, p.left, k, &keep);
            }
        }
        room.draw_houses(&mut self.canvas, light);
        for &i in &order {
            let p = &self.pets[i];
            if p.behind.is_some() {
                continue;
            }
            let (clip, fr) = self.frame_of(p);
            self.canvas.sprite(&self.looks[p.look].frame(clip, fr).px, p.x.round() as i32, p.y.round() as i32, p.left, k, &|_, _| true);
            if p.meow_t > 0.0 && !self.meow.is_empty() {
                let fi = ((1.0 - p.meow_t) * 6.0) as usize % self.meow.len();
                let (mx, my) = (p.x.round() as i32 + if p.left { -14 } else { 6 }, p.y.round() as i32 - 30);
                let m = &self.meow[fi];
                for y in 0..16 {
                    for x in 0..16 {
                        let s = &m[(y * 16 + x) * 4..][..4];
                        if s[3] > 128 {
                            self.canvas.set(mx + x as i32, my + y as i32, [s[0], s[1], s[2]]);
                        }
                    }
                }
            }
        }
    }
}

fn local_hour() -> f32 {
    let mut st = SYSTEMTIME::default();
    unsafe { GetLocalTime(&mut st) };
    st.wHour as f32 + st.wMinute as f32 / 60.0
}

impl Scene for CatHouse {
    fn title(&self) -> String {
        crate::library::builtin_title("katzenhaus").unwrap_or_default()
    }

    fn pace(&self) -> Pace {
        if self.playing {
            Pace::Vsync(20)
        } else {
            Pace::Idle
        }
    }

    fn set_playing(&mut self, on: bool) {
        self.playing = on;
        if !on {
            self.last = None;
        }
    }

    fn resize(&mut self, w: u32, h: u32, _scale: f32) {
        self.layout(w, h);
    }

    fn render(&mut self, ctx: &mut Ctx) -> Result<bool, String> {
        self.layout(ctx.target.w, ctx.target.h);
        let dt = self.last.map_or(0.0, |l| (ctx.now - l).as_secs_f32()).min(0.25);
        self.last = Some(ctx.now);
        // WINDMILL_KATZENHAUS_STUNDE: a fixed hour, for pictures of day and night.
        let hour = std::env::var("WINDMILL_KATZENHAUS_STUNDE").ok().and_then(|v| v.parse().ok()).unwrap_or_else(local_hour);
        let night = daylight(hour) < 0.3;
        let z = self.zoom;
        let hover = ctx.mouse.as_ref().map(|m| (m.x / z, m.y / z));
        let down = ctx.mouse.as_ref().is_some_and(|m| m.down);
        let click = if down && !self.was_down { hover } else { None };
        self.was_down = down;
        self.step(dt, night, click, hover);
        self.draw(hour);
        let gpu = ctx.gpu;
        let (w, h) = (self.canvas.w, self.canvas.h);
        if self.tex.as_ref().is_none_or(|t| (t.w as usize, t.h as usize) != (w, h)) {
            self.tex = Some(gpu.texture(w as u32, h as u32, FMT_RGBA8, None, false)?);
        }
        let tex = self.tex.as_ref().unwrap();
        gpu.update(tex, &self.canvas.px, w as u32 * 4);
        let t = &ctx.target;
        gpu.begin(t);
        gpu.quad(t, &tex.srv, [0.0, 0.0, 1.0, 1.0], [0.0, 0.0, w as f32 * z, h as f32 * z], 1.0, crate::gpu::BLEND_OPAQUE, true);
        Ok(true)
    }

    fn gpu_changed(&mut self, _gpu: &Rc<Gpu>) -> Result<(), String> {
        self.tex = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_cat_emerges_once_the_wanted_number_is_out() {
        let mut s = CatHouse::new(Area { w: 800, h: 300, scale: 1.0, hwnd: 0 }).unwrap();
        let want = s.wanted();
        assert!(want < 6, "the test needs cats at home");
        // `want` cats out and idle, the rest at home with their time up, so they could emerge.
        for (k, p) in s.pets.iter_mut().enumerate() {
            p.st = if k < want { St::Idle(1000.0) } else { St::Inside(0.0) };
            p.behind = None;
            p.level = None;
        }
        s.next_swap = 0.0;
        s.step(0.0, false, None, None);
        let out = s.pets.iter().filter(|p| p.out()).count();
        assert_eq!(out, want, "one more cat came out than the room wants");
        assert!(!s.pets.iter().any(|p| matches!(p.st, St::Emerge(_))));
    }
}
