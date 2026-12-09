//! The cat house: a pixel-art room with the six cats of the Pet Cats Pack (CC0, LuizMelo).
//! They wander about, sit, sleep, groom, stretch, meow and jump onto the cat tree; now and then
//! one goes into one of the little houses and disappears, and later a cat comes out of a door.
//! A click on a cat makes her sit and meow, a click on the floor calls the nearest awake cat.
//! The window shows the time of day, and at night the room gets dark around the lamp.
//!
//! Everything is drawn into a small picture about 180 pixels high, enlarged without smoothing.

use std::rc::Rc;
use std::time::Instant;

use windmill_cat::house::{walk_to_edge, HouseMemory};
use windmill_cat::sprites::{ambient, daylight, light_hour, pixel_zoom, shadow_at, shadow_strength, tint_for, Act, Clip, Sprites, CELL, FOOT, HOUSE_COATS};

use crate::house_protocol::{Intent, Mood, Request, Resident, RoomMap};

use crate::gpu::{Gpu, Texture, FMT_RGBA8};
use crate::scene::{Area, Ctx, Pace, Scene};
use crate::win32::{GetLocalTime, SYSTEMTIME};

type Rgb = [u8; 3];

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
    light: Option<Rc<Vec<[f32; 4]>>>,
}

impl Canvas {
    fn new(w: usize, h: usize) -> Canvas {
        Canvas { w, h, px: vec![255; w * h * 4], light: None }
    }

    fn set(&mut self, x: i32, y: i32, c: Rgb) {
        if x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h {
            let i = (y as usize * self.w + x as usize) * 4;
            let c = self.light.as_ref().map_or(c, |light| apply_light(c, light[y as usize * self.w + x as usize]));
            self.px[i..i + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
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
    fn sprite(&mut self, px: &[u8], x: i32, y: i32, left: bool, keep: &dyn Fn(i32, i32) -> bool) {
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
                    self.set(tx, ty, [p[0], p[1], p[2]]);
                }
            }
        }
    }
}

// Ambient light and the lamp's existing warm elliptical blend, cached per canvas pixel.
fn light_at(x: i32, y: i32, room: &Room, hour: f32) -> [f32; 4] {
    let day = daylight(hour);
    let dx = (x - room.lamp_x) as f32;
    let dy = (y - (room.floor - 30)) as f32;
    let d = (dx * dx / 4900.0 + dy * dy / 5000.0).sqrt();
    let glow = (1.0 - day) * (1.0 - d).max(0.0) * 0.45;
    [ambient(hour) * (1.0 - glow), glow * 255.0, glow * 214.0, glow * 150.0]
}

fn apply_light(c: Rgb, light: [f32; 4]) -> Rgb {
    std::array::from_fn(|i| (c[i] as f32 * light[0] + light[i + 1]).clamp(0.0, 255.0) as u8)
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

    /// Where a cat stops beside the house before going in: her nose just short of the wall.
    fn approach(&self, from_left: bool, reach: Reach) -> f32 {
        (if from_left { self.x - 1 - reach.front } else { self.x + self.w + reach.front }) as f32
    }

    /// How far she walks in: until her tail has passed the door, so the front hides all of her.
    fn inside(&self, toward_left: bool, reach: Reach) -> f32 {
        let (dx, _, dw, _) = self.door();
        (if toward_left { dx - 1 - reach.back } else { dx + dw + reach.back }) as f32
    }

    /// How far she walks out sideways: until her tail is clear of the wall.
    fn exit(&self, toward_left: bool, reach: Reach) -> f32 {
        (if toward_left { self.x - 1 - reach.back } else { self.x + self.w + reach.back }) as f32
    }

    /// For a cat behind the front: is this pixel of her visible? Through the door, and on the
    /// side she comes from or goes to, past the wall. Never below or beside the far wall.
    fn shows_behind(&self, x: i32, y: i32, left_side: bool) -> bool {
        self.in_door(x, y) || if left_side { x < self.x } else { x >= self.x + self.w }
    }
}

/// How far a walking cat's pixels reach in front of and behind her foot point.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Reach {
    front: i32,
    back: i32,
}

impl Reach {
    /// Measured on the walk strips (facing right) of all looks.
    fn of(looks: &[Sprites]) -> Reach {
        let n = CELL as i32;
        let mut r = Reach { front: 0, back: 0 };
        for sp in looks {
            for f in 0..sp.len(Clip::Walk) {
                let px = &sp.frame(Clip::Walk, f).px;
                for y in 0..n {
                    for x in 0..n {
                        if px[((y * n + x) * 4 + 3) as usize] >= 128 {
                            r.front = r.front.max(x - FOOT.0);
                            r.back = r.back.max(FOOT.0 - x);
                        }
                    }
                }
            }
        }
        r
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
    /// The walking cats' extent, for going in and out of the houses.
    reach: Reach,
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
        Room { w, h, floor, houses, tree_x, levels, lamp_x: (w as f32 * 0.93) as i32, reach: Reach { front: 18, back: 18 } }
    }

    fn floor_band(&self) -> (f32, f32) {
        ((self.floor + 20) as f32, (self.h - 5) as f32)
    }

    /// The room without the houses' fronts and the cats, lit for `hour` (0..24).
    fn draw(&self, c: &mut Canvas, hour: f32, seed: u64) {
        let (w, h, floor) = (self.w, self.h, self.floor);
        let light = daylight(hour);
        let l = |col: Rgb| col;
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
    fn draw_houses(&self, c: &mut Canvas) {
        let l = |col: Rgb| col;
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
    Scratch,
    Greet(usize),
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
    Welcome,
    Scratch,
    Greet,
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
    home: Option<usize>,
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

struct GuestPet {
    ticket: u32,
    coat: usize,
    look: usize,
    sprites: Sprites,
    mood: Mood,
    arriving: bool,
    welcomed: bool,
    memory: HouseMemory,
    leaving: bool,
    clicks: u32,
}

pub struct CatHouse {
    looks: Vec<Sprites>,
    guest: Option<GuestPet>,
    meow: Vec<Vec<u8>>,
    pets: Vec<Pet>,
    room: Option<Room>,
    bg: Option<Canvas>,
    fronts: Vec<(usize, [u8; 3])>,
    bg_key: (i32, i32, i32),
    lighting: Rc<Vec<[f32; 4]>>,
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
        for coat in HOUSE_COATS {
            looks.push(Sprites::for_coat(coat)?);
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
            guest: None,
            meow,
            pets: Vec::new(),
            room: None,
            bg: None,
            fronts: Vec::new(),
            bg_key: (0, 0, -1),
            lighting: Rc::new(Vec::new()),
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
        let zoom = pixel_zoom(th as f32) as f32;
        let (w, h) = ((tw as f32 / zoom).ceil() as i32, (th as f32 / zoom).ceil() as i32);
        if self.room.as_ref().is_some_and(|r| (r.w, r.h) == (w, h)) && self.zoom == zoom {
            return;
        }
        self.zoom = zoom;
        let mut room = Room::new(w, h);
        room.reach = Reach::of(&self.looks);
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
                home: None,
                meow_t: 0.0,
            });
        }
        self.pets = pets;
        if let Some(guest) = &mut self.guest {
            guest.arriving = true;
            let look = guest.look;
            let memory = guest.memory;
            self.place_guest(look, memory);
        }
    }

    fn place_guest(&mut self, look: usize, memory: HouseMemory) {
        let room = self.room.as_ref().unwrap();
        let i = self.pets.iter().position(|p| p.look == look).unwrap();
        let may_emerge = self.pets[i].out() || self.pets.iter().filter(|p| p.out()).count() < self.wanted();
        let free: Vec<_> = (0..room.houses.len()).filter(|&h| !self.pets.iter().any(|p| p.behind == Some(h))).collect();
        let home = memory.favourite_house(&free).or_else(|| free.get(self.rng.below(free.len())).copied());
        let p = &mut self.pets[i];
        p.level = None;
        p.home = home;
        p.behind = None;
        p.st = St::Inside(0.0);
        p.t = 0.0;
        p.meow_t = 0.0;
        if let Some(h) = home {
            p.x = room.houses[h].center();
            p.y = room.houses[h].y as f32;
            if may_emerge {
                Self::emerge(p, room, h, false);
            }
        }
        // Try again as soon as there is room if all the outdoor places were occupied.
        self.next_swap = 0.0;
    }

    fn emerge(p: &mut Pet, room: &Room, h: usize, left: bool) {
        p.x = room.houses[h].center() + if left { 6.0 } else { -6.0 };
        p.y = room.houses[h].y as f32;
        p.left = left;
        p.behind = Some(h);
        p.home = Some(h);
        p.level = None;
        p.st = St::Emerge(h);
        p.t = 0.0;
    }

    fn clear_guest(&mut self) {
        if let Some(guest) = self.guest.take() {
            if let Some(p) = self.pets.iter_mut().find(|p| p.look == guest.look) {
                // Return the pack counterpart to the roster, asleep inside until its next turn.
                p.st = St::Inside(15.0);
                p.t = 0.0;
                p.behind = None;
                p.level = None;
                p.meow_t = 0.0;
            }
        }
    }

    pub fn exchange_guest(&mut self, request: Option<Request>, animate_exit: bool) -> bool {
        if let Some(guest) = &self.guest {
            let same = request.is_some_and(|r| r.ticket == guest.ticket);
            if !same || (!animate_exit && request.is_some_and(|r| r.intent == Intent::Leave)) {
                self.clear_guest();
                return true;
            }
        }
        let Some(request) = request else { return false };
        if let Some(guest) = self.guest.as_mut() {
            guest.mood = request.mood;
            guest.leaving |= request.intent == Intent::Leave;
            if !guest.leaving && guest.coat != request.coat {
                let tint = tint_for(request.coat);
                if let Ok(sprites) = Sprites::load(tint) {
                    let old = self.pets.iter().position(|p| p.look == guest.look).unwrap();
                    let new = self.pets.iter().position(|p| p.look == tint.cat).unwrap();
                    self.pets[old].look = tint.cat;
                    self.pets[new].look = guest.look;
                    guest.coat = request.coat;
                    guest.look = tint.cat;
                    guest.sprites = sprites;
                    return true;
                }
            }
        } else if request.intent == Intent::Enter {
            let tint = tint_for(request.coat);
            if let Ok(sprites) = Sprites::load(tint) {
                self.place_guest(tint.cat, request.memory);
                self.guest = Some(GuestPet {
                    ticket: request.ticket,
                    coat: request.coat,
                    look: tint.cat,
                    sprites,
                    mood: request.mood,
                    arriving: true,
                    welcomed: false,
                    memory: request.memory,
                    leaving: false,
                    clicks: 0,
                });
                return true;
            }
        }
        false
    }

    pub fn resident(&self) -> Option<Resident> {
        let guest = self.guest.as_ref()?;
        let p = self.pets.iter().find(|p| p.look == guest.look)?;
        Some(Resident {
            ticket: guest.ticket,
            x: (p.x.round() * self.zoom) as i32,
            y: (p.y.round() * self.zoom) as i32,
            zoom: self.zoom as u32,
            inside: !p.out() || p.behind.is_some(),
            asleep: !p.out() || matches!(p.st, St::Lie(_, true)),
            clicks: guest.clicks,
            memory: guest.memory,
            welcomed: guest.welcomed,
        })
    }

    pub fn interaction_map(&self, left: i32, top: i32) -> Option<RoomMap> {
        let room = self.room.as_ref()?;
        let z = self.zoom as i32;
        let x_at = |x| left + x * z;
        let y_at = |y| top + y * z;
        let mut map = RoomMap {
            doors: std::array::from_fn(|i| {
                let (x, y, w, h) = room.houses[i].door();
                [x_at(x), y_at(y), x_at(x + w), y_at(y + h)]
            }),
            platforms: std::array::from_fn(|i| {
                let p = &room.levels[i];
                [x_at(p.x0), y_at(p.y), x_at(p.x1), y_at(p.y + 4)]
            }),
            post: [x_at(room.tree_x + 3), y_at(room.floor + 6)],
            naps: std::array::from_fn(|i| {
                let p = &room.levels[i];
                [x_at((p.x0 + p.x1) / 2), y_at(p.y)]
            }),
            ..RoomMap::default()
        };
        for p in &self.pets {
            if p.out() && p.behind.is_none() {
                map.cats[p.look] = Some([x_at(p.x.round() as i32), y_at(p.y.round() as i32)]);
            }
        }
        Some(map)
    }

    fn sprites_for<'a>(guest: Option<&'a GuestPet>, looks: &'a [Sprites], p: &Pet) -> &'a Sprites {
        guest.filter(|g| g.look == p.look).map_or(&looks[p.look], |g| &g.sprites)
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
        let guest = self.guest.as_ref().filter(|g| g.look == self.pets[i].look);
        let mood = guest.map_or(Mood::Normal, |g| g.mood);
        let memory = guest.map_or_else(HouseMemory::default, |g| g.memory);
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
            let sleepy = match mood {
                Mood::Sleepy => 0.45,
                Mood::Playful => 0.08,
                Mood::Normal => if night { 0.35 } else { 0.15 },
            };
            let run = self.rng.f() < if mood == Mood::Playful { 0.55 } else { 0.12 };
            if r < 0.11 {
                let (tx, ty) = (room.tree_x as f32 - 9.0, y0);
                St::Walk { tx, ty, run: false, next: Next::Scratch }
            } else if r < 0.24 {
                let candidates: Vec<_> = self.pets.iter()
                    .filter(|p| p.look != self.pets[i].look && p.level.is_none() && p.behind.is_none() && matches!(p.st, St::Idle(_) | St::Sit(_)))
                    .map(|p| p.look).collect();
                let friend = (self.rng.f() < 0.7).then(|| memory.favourite_cat(&candidates)).flatten();
                let other = friend.or_else(|| candidates.get(self.rng.below(candidates.len())).copied());
                if let Some(other) = other.and_then(|look| self.pets.iter().find(|p| p.look == look)) {
                    let approach = if px < other.x { -16.0 } else { 16.0 };
                    let tx = (other.x + approach).clamp(0.0, w);
                    St::Walk { tx, ty: other.y, run: false, next: Next::Greet(other.look) }
                } else {
                    St::Idle(2.0)
                }
            } else if r < 0.36 {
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
                    let fav = (self.rng.f() < 0.7).then(|| memory.favourite_house(&free)).flatten();
                    let h = fav.unwrap_or_else(|| free[self.rng.below(free.len())]);
                    let c = room.houses[h].center();
                    St::Walk { tx: room.houses[h].approach(px < c, room.reach), ty: room.houses[h].y as f32, run: false, next: Next::Enter(h) }
                }
            }
        };
        let p = &mut self.pets[i];
        p.st = st;
        p.t = 0.0;
    }

    fn make_room(room: &Room, pets: &mut [Pet]) {
        if pets.iter().any(|p| matches!(p.st, St::Enter(_) | St::Walk { next: Next::Enter(_), .. })) {
            return;
        }
        let choice = pets.iter().enumerate()
            .filter(|(_, p)| p.out() && p.level.is_none() && p.behind.is_none() && !matches!(p.st, St::Jump { .. } | St::Emerge(_)))
            .flat_map(|(i, p)| room.houses.iter().enumerate()
                .filter(|(h, _)| !pets.iter().any(|q| q.behind == Some(*h)))
                .map(move |(h, house)| (i, h, (house.center() - p.x).abs() + (house.y as f32 - p.y).abs())))
            .min_by(|a, b| a.2.total_cmp(&b.2));
        if let Some((i, h, _)) = choice {
            let p = &mut pets[i];
            let house = &room.houses[h];
            let c = house.center();
            p.st = St::Walk { tx: house.approach(p.x < c, room.reach), ty: house.y as f32, run: true, next: Next::Enter(h) };
            p.t = 0.0;
        }
    }

    fn step(&mut self, dt: f32, night: bool, click: Option<(f32, f32)>, hover: Option<(f32, f32)>) {
        let want = self.wanted();
        let Some(room) = self.room.as_ref() else { return };
        let (y0, y1) = room.floor_band();
        let departing = self.guest.as_ref().filter(|g| g.leaving).map(|g| g.look);
        if let Some(p) = self.pets.iter_mut().find(|p| Some(p.look) == departing) {
            match p.st {
                St::Inside(_) => {
                    let h = p.home.unwrap_or(0);
                    Self::emerge(p, room, h, false);
                }
                St::Enter(h) => {
                    p.left = !p.left;
                    p.st = St::Emerge(h);
                    p.t = 0.0;
                }
                St::Emerge(_) | St::Jump { .. } => {}
                _ => {
                    self.clear_guest();
                    return;
                }
            }
        }
        // A click: on a cat she meows; on the floor the nearest awake cat comes.
        if let Some((cx, cy)) = click {
            let hit = self.pets.iter().enumerate()
                .filter(|(_, p)| p.out() && p.behind.is_none() && (cx - p.x).abs() < 12.0 && cy < p.y + 2.0 && cy > p.y - 16.0)
                .max_by(|a, b| a.1.y.total_cmp(&b.1.y))
                .map(|(i, _)| i);
            if let Some(i) = hit {
                let p = &mut self.pets[i];
                if Some(p.look) != departing && !matches!(p.st, St::Jump { .. } | St::Emerge(_)) {
                    if let Some(guest) = self.guest.as_mut().filter(|g| g.look == p.look) {
                        guest.clicks = guest.clicks.wrapping_add(1);
                    }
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
                    .filter(|(_, p)| Some(p.look) != departing && p.awake() && p.level.is_none() && p.behind.is_none() && !matches!(p.st, St::Jump { .. } | St::Emerge(_)))
                    .min_by(|a, b| d(a.1).total_cmp(&d(b.1)));
                if let Some((i, _)) = best {
                    let p = &mut self.pets[i];
                    p.st = St::Walk { tx: cx, ty: cy.clamp(y0, y1), run: (p.x - cx).abs() > 60.0, next: Next::None };
                    p.t = 0.0;
                }
            }
        }
        let guest_waiting = self.guest.as_mut().and_then(|guest| {
            let i = self.pets.iter().position(|p| p.look == guest.look)?;
            let p = &self.pets[i];
            guest.arriving &= !p.out();
            matches!(p.st, St::Inside(t) if t <= 0.0).then_some((i, guest.arriving))
        });
        // Make space for a new arrival through the usual walk-and-enter sequence.
        let out = self.pets.iter().filter(|p| p.out()).count();
        if guest_waiting.is_some_and(|(_, arriving)| arriving) && out >= want {
            Self::make_room(room, &mut self.pets);
        }
        // Check for a place for a waiting resident even between the usual random swaps.
        self.next_swap -= dt;
        if self.next_swap <= 0.0 || guest_waiting.is_some() {
            if self.next_swap <= 0.0 {
                self.next_swap = self.rng.range(25.0, 70.0);
            }
            if out < want {
                let waiting: Vec<usize> = self.pets.iter().enumerate().filter(|(_, p)| matches!(p.st, St::Inside(t) if t <= 0.0)).map(|(i, _)| i).collect();
                let busy: Vec<usize> = self.pets.iter().filter_map(|q| q.behind).collect();
                let free: Vec<usize> = (0..room.houses.len()).filter(|h| !busy.contains(h)).collect();
                if !waiting.is_empty() && !free.is_empty() {
                    let i = guest_waiting.map_or_else(|| waiting[self.rng.below(waiting.len())], |(i, _)| i);
                    let h = self.pets[i].home.filter(|h| free.contains(h)).unwrap_or_else(|| free[self.rng.below(free.len())]);
                    let left = self.rng.f() < 0.5;
                    Self::emerge(&mut self.pets[i], room, h, left);
                }
            }
        }
        let mut redo = Vec::new();
        let mut meetings = Vec::new();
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
                        let sleepy = self.guest.as_ref().is_some_and(|g| g.look == p.look && g.mood == Mood::Sleepy);
                        let sleep = night || sleepy || (p.look + i) % 2 == 0;
                        p.st = St::Lie(if sleep { 40.0 } else { 12.0 } + (i as f32 * 7.3) % 20.0, sleep);
                        p.t = 0.0;
                    }
                    false
                }
                St::GetUp => p.t >= 0.6,
                St::Stretch => p.t >= 1.45,
                St::Scratch => p.t >= 2.2,
                St::Greet => p.t >= 1.4,
                St::Welcome => {
                    if p.t >= 1.1 {
                        let home = self.guest.as_ref().and_then(|g| g.memory.favourite_house(&[0, 1, 2]));
                        let tx = home.map_or(room.tree_x as f32 - 20.0, |h| room.houses[h].center());
                        p.st = St::Walk { tx, ty: y0 + 5.0, run: true, next: Next::None };
                        p.t = 0.0;
                    }
                    false
                }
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
                            Next::Scratch => {
                                p.left = p.x > room.tree_x as f32;
                                p.st = St::Scratch;
                                p.t = 0.0;
                                false
                            }
                            Next::Greet(look) => {
                                p.st = St::Idle(1.0);
                                p.t = 0.0;
                                meetings.push((i, look));
                                false
                            }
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
                    let goal = room.houses[h].inside(p.left, room.reach);
                    let (x, reached) = walk_to_edge(p.x, goal, WALK, dt);
                    p.x = x;
                    if reached {
                        p.behind = None;
                        p.level = None;
                        p.home = Some(h);
                        if let Some(guest) = self.guest.as_mut().filter(|g| g.look == p.look) {
                            guest.memory.visited(h);
                        }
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
                    let speed = if Some(p.look) == departing { RUN } else { WALK };
                    let v = speed * dt;
                    let edge = room.houses[h].exit(p.left, room.reach);
                    if (p.left && p.x > edge) || (!p.left && p.x < edge) {
                        p.x = walk_to_edge(p.x, edge, speed, dt).0;
                    } else {
                        p.behind = None;
                        p.y += v * 0.8;
                        if p.y >= y0 + 4.0 {
                            let welcome = self.guest.as_mut().filter(|g| g.look == p.look && !g.welcomed && !g.leaving);
                            p.st = if let Some(guest) = welcome {
                                guest.welcomed = true;
                                St::Welcome
                            } else {
                                St::Idle(1.0)
                            };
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
        for (i, look) in meetings {
            let Some(j) = self.pets.iter().position(|p| p.look == look) else { continue };
            let (a, b) = (&self.pets[i], &self.pets[j]);
            if (a.x - b.x).abs() > 22.0 || (a.y - b.y).abs() > 5.0 || b.behind.is_some() || !matches!(b.st, St::Idle(_) | St::Sit(_)) {
                continue;
            }
            let left = a.x > b.x;
            let guest_look = self.guest.as_ref().map(|g| g.look);
            let greeted = if guest_look == Some(a.look) { Some(b.look) } else if guest_look == Some(b.look) { Some(a.look) } else { None };
            if let Some((guest, other)) = self.guest.as_mut().zip(greeted) {
                guest.memory.greeted(other);
            }
            for (p, left) in [(i, left), (j, !left)] {
                self.pets[p].st = St::Greet;
                self.pets[p].left = left;
                self.pets[p].t = 0.0;
            }
        }
        for i in redo {
            if matches!(self.pets[i].st, St::Greet) {
                continue;
            }
            if Some(self.pets[i].look) != departing {
                self.choose(i, night);
            } else {
                // A jump can finish on a platform; the next frame transfers her from there.
                self.pets[i].st = St::Idle(0.0);
            }
        }
    }

    /// The strip and frame for a cat's state, timed like the desktop cat's.
    fn frame_of(&self, p: &Pet) -> (Clip, usize) {
        let sp = Self::sprites_for(self.guest.as_ref(), &self.looks, p);
        let cycle = |clip: Clip, fps: f32| (clip, (p.t * fps) as usize % sp.len(clip).max(1));
        let act = match p.st {
            St::Idle(_) => Act::Idle,
            St::Sit(_) => Act::Sit,
            St::LieDown => Act::LieDown,
            St::GetUp => Act::GetUp,
            St::Lie(_, true) => Act::Sleep,
            St::Lie(_, false) => Act::Lie,
            St::Groom(_) => Act::Groom,
            St::Stretch => Act::Stretch,
            St::Welcome => return cycle(Clip::Stretching, 12.0),
            St::Scratch => Act::Scratch,
            St::Greet => return cycle(Clip::Idle, 4.0),
            St::Meow => Act::Meow,
            St::Walk { run: true, .. } => Act::Run(RUN),
            St::Walk { .. } | St::Enter(_) | St::Emerge(_) => Act::Walk(WALK),
            St::Jump { .. } => Act::Air,
            St::Inside(_) => return (Clip::Idle, 0),
        };
        sp.show(act, p.t)
    }

    fn draw(&mut self, hour: f32) {
        let Some(room) = self.room.as_ref() else { return };
        let key = (room.w, room.h, (light_hour(hour) * 4.0) as i32);
        if self.bg.is_none() || self.bg_key != key {
            let hour = key.2 as f32 / 4.0;
            self.lighting = Rc::new((0..room.h).flat_map(|y| (0..room.w).map(move |x| light_at(x, y, room, hour))).collect());
            let mut bg = Canvas::new(room.w as usize, room.h as usize);
            bg.light = Some(Rc::clone(&self.lighting));
            room.draw(&mut bg, hour, 0x5EED_0000 + (key.2 / 8) as u64);
            let mut fronts = Canvas::new(bg.w, bg.h);
            fronts.px.fill(0);
            fronts.light = bg.light.clone();
            room.draw_houses(&mut fronts);
            self.fronts.clear();
            self.fronts.extend(fronts.px.chunks_exact(4).enumerate()
                .filter(|(_, c)| c[3] != 0).map(|(i, c)| (i * 4, [c[0], c[1], c[2]])));
            self.bg = Some(bg);
            self.bg_key = key;
        }
        if let Some(bg) = self.bg.as_ref() {
            self.canvas.px.copy_from_slice(&bg.px);
        }
        self.canvas.light = Some(Rc::clone(&self.lighting));
        let mut order: Vec<usize> = (0..self.pets.len()).filter(|&i| self.pets[i].out()).collect();
        order.sort_by(|&a, &b| self.pets[a].y.total_cmp(&self.pets[b].y));
        for p in self.pets.iter().filter(|p| matches!(p.st, St::Scratch)) {
            let fall = (p.t * 14.0) as i32 % 6;
            for dy in 0..3 {
                self.canvas.set(room.tree_x + dy, room.floor + 2 - fall - dy, [228, 199, 144]);
            }
        }
        // Shadows lie on the room before any cat is drawn, even when two cats overlap.
        let strength = shadow_strength(hour);
        for &i in &order {
            let p = &self.pets[i];
            if p.behind.is_some() || matches!(p.st, St::Jump { .. }) {
                continue;
            }
            let (sx, sy) = (p.x.round() as i32, p.y.round() as i32);
            for dy in -1i32..=1 {
                for dx in -8i32..=8 {
                    let weight = shadow_at(dx, dy);
                    let (x, y) = (sx + dx, sy + dy);
                    let on_surface = p.level.map_or(y >= room.floor, |lv| {
                        let platform = &room.levels[lv];
                        x >= platform.x0 && x < platform.x1 && y >= platform.y && y < platform.y + 4
                    });
                    if weight > 0.0 && on_surface && x >= 0 && y >= 0 && x < room.w && y < room.h {
                        let index = (y as usize * self.canvas.w + x as usize) * 4;
                        let shade = 1.0 - weight * strength;
                        for value in &mut self.canvas.px[index..index + 3] {
                            *value = (*value as f32 * shade) as u8;
                        }
                    }
                }
            }
        }
        // Cats going in or out: behind the fronts, seen through the door and at the approach.
        for &i in &order {
            let p = &self.pets[i];
            if let Some(h) = p.behind {
                let (clip, fr) = self.frame_of(p);
                let hs = &room.houses[h];
                let left_side = if matches!(p.st, St::Enter(_)) { !p.left } else { p.left };
                let keep = |x: i32, y: i32| hs.shows_behind(x, y, left_side);
                self.canvas.sprite(&Self::sprites_for(self.guest.as_ref(), &self.looks, p).frame(clip, fr).px, p.x.round() as i32, p.y.round() as i32, p.left, &keep);
            }
        }
        for &(i, color) in &self.fronts {
            self.canvas.px[i..i + 3].copy_from_slice(&color);
        }
        for &i in &order {
            let p = &self.pets[i];
            if p.behind.is_some() {
                continue;
            }
            let (sx, sy) = (p.x.round() as i32, p.y.round() as i32);
            let (clip, fr) = self.frame_of(p);
            let hop = if matches!(p.st, St::Welcome) { ((p.t * 7.0).sin().max(0.0) * 2.0).round() as i32 } else { 0 };
            self.canvas.sprite(&Self::sprites_for(self.guest.as_ref(), &self.looks, p).frame(clip, fr).px, sx, sy - hop, p.left, &|_, _| true);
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
    fn as_cat_house(&mut self) -> Option<&mut CatHouse> {
        Some(self)
    }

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
        let hour = std::env::var("WINDMILL_KATZENHAUS_STUNDE").ok()
            .and_then(|v| v.parse::<f32>().ok()).filter(|h| (0.0..24.0).contains(h)).unwrap_or_else(local_hour);
        let night = daylight(hour) < 0.3;
        let z = self.zoom;
        let hover = ctx.mouse.as_ref().map(|m| (m.x / z, m.y / z));
        let down = ctx.mouse.as_ref().is_some_and(|m| m.down);
        let click = if down && !self.was_down { hover } else { None };
        self.was_down = down;
        if self.playing {
            self.step(dt, night, click, hover);
        }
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
    use windmill_cat::sprites::{compose_lit, pixel_scale, zoom_for_scale, Light};

    /// Canvas pixels a walking cat covers with her foot point at (x, y).
    fn walk_pixels(sp: &Sprites, frame: usize, x: i32, y: i32, left: bool) -> Vec<(i32, i32)> {
        let n = CELL as i32;
        let px = &sp.frame(Clip::Walk, frame).px;
        let ox = x - if left { n - 1 - FOOT.0 } else { FOOT.0 };
        let mut out = Vec::new();
        for sy in 0..n {
            for sx in 0..n {
                if px[((sy * n + sx) * 4 + 3) as usize] >= 128 {
                    out.push((ox + if left { n - 1 - sx } else { sx }, y - FOOT.1 + sy));
                }
            }
        }
        out
    }

    #[test]
    fn going_in_and_out_of_a_house_never_cuts_or_pops_a_cat() {
        let s = CatHouse::new(Area { w: 800, h: 300, scale: 1.0, hwnd: 0 }).unwrap();
        let room = s.room.as_ref().unwrap();
        let reach = room.reach;
        assert!(reach.front > 5 && reach.back > 5, "{reach:?}");
        let hs = &room.houses[1];
        let over_wall = |(x, y): (i32, i32)| x >= hs.x && x < hs.x + hs.w && y < hs.y;
        for sp in &s.looks {
            for f in 0..sp.len(Clip::Walk) {
                for from_left in [false, true] {
                    // Arriving beside the house (in front of it), facing the door: nothing over the
                    // wall, and everything stays visible once she counts as behind the front.
                    let x = hs.approach(from_left, reach).round() as i32;
                    let px = walk_pixels(sp, f, x, hs.y, !from_left);
                    assert!(!px.iter().any(|&q| over_wall(q)), "approach from_left={from_left} frame {f}");
                    assert!(px.iter().all(|&(qx, qy)| hs.shows_behind(qx, qy, from_left)), "cut on arrival, frame {f}");
                    // Deep inside: nothing of her shows any more.
                    let toward_left = !from_left;
                    let x = hs.inside(toward_left, reach).round() as i32;
                    let px = walk_pixels(sp, f, x, hs.y, toward_left);
                    assert!(!px.iter().any(|&(qx, qy)| hs.shows_behind(qx, qy, from_left)), "still visible inside, frame {f}");
                    // Coming out: when she stops counting as behind the front, none of her is over it.
                    let x = hs.exit(toward_left, reach).round() as i32;
                    let px = walk_pixels(sp, f, x, hs.y, toward_left);
                    assert!(!px.iter().any(|&q| over_wall(q)), "pops over the wall on exit, frame {f}");
                }
            }
        }
        // Nothing of a cat behind the front shows below or beside the far wall.
        assert!(!hs.shows_behind(hs.x + 2, hs.y + 1, false));
        assert!(!hs.shows_behind(hs.x - 1, hs.y - 5, false));
        assert!(hs.shows_behind(hs.x + hs.w, hs.y - 5, false));
    }

    #[test]
    fn lighting_is_shared_and_warm_near_the_lamp() {
        let room = Room::new(320, 180);
        let color = [120, 120, 120];
        let near = apply_light(color, light_at(room.lamp_x, room.floor - 30, &room, 23.0));
        let far = apply_light(color, light_at(0, room.floor - 30, &room, 23.0));
        assert!(near[0] > far[0] && near[0] - near[2] > far[0] - far[2]);
        let mut canvas = Canvas::new(320, 180);
        let room_ref = &room;
        canvas.light = Some(Rc::new((0..room.h).flat_map(|y| (0..room.w).map(move |x| light_at(x, y, room_ref, 12.0))).collect()));
        canvas.set(50, 50, color);
        assert_eq!(&canvas.px[(50 * 320 + 50) * 4..][..3], &apply_light(color, canvas.light.as_ref().unwrap()[50 * 320 + 50]));
    }

    #[test]
    fn resident_uses_her_coat_and_the_same_houses_and_capacity() {
        let mut s = CatHouse::new(Area { w: 800, h: 300, scale: 1.0, hwnd: 0 }).unwrap();
        let request = Request { ticket: 1, room: 1, intent: Intent::Enter, coat: 7, ..Request::default() };
        let tint = tint_for(request.coat);
        let room = s.room.as_ref().unwrap();
        let floor = room.houses[0].y as f32;
        let goal_inside = room.houses[0].inside(false, room.reach);
        // Put the pack counterpart out so the resident inherits its outdoor place.
        let want = s.wanted();
        let guest_index = s.pets.iter().position(|p| p.look == tint.cat).unwrap();
        let num_pets = s.pets.len();
        for (i, p) in s.pets.iter_mut().enumerate() {
            p.st = if (i + num_pets - guest_index) % num_pets < want {
                St::Idle(1000.0)
            } else {
                St::Inside(1000.0)
            };
        }
        assert!(s.exchange_guest(Some(request), true));
        assert_eq!(s.pets.iter().filter(|p| p.out()).count(), want);
        assert_eq!(s.pets.iter().filter(|p| p.look == tint.cat).count(), 1);
        let actual = CatHouse::sprites_for(s.guest.as_ref(), &s.looks, &s.pets[guest_index]);
        let expected = Sprites::load(tint).unwrap();
        assert_eq!(actual.frame(Clip::Idle, 0).px, expected.frame(Clip::Idle, 0).px);

        let pet = &mut s.pets[guest_index];
        pet.x = goal_inside - 1.0;
        pet.y = floor;
        pet.left = false;
        pet.st = St::Enter(0);
        pet.behind = Some(0);
        s.step(0.25, false, None, None);
        assert!(matches!(s.pets[guest_index].st, St::Inside(_)));
        assert!(s.resident().unwrap().inside);
        assert_eq!(s.resident().unwrap().memory.visits[0], 1);
        let map = s.interaction_map(100, -40).unwrap();
        assert_eq!(map.cats[tint.cat], None);
        let (door_x, door_y, door_w, door_h) = s.room.as_ref().unwrap().houses[0].door();
        assert_eq!(map.doors[0], [100 + door_x * 2, -40 + door_y * 2, 100 + (door_x + door_w) * 2, -40 + (door_y + door_h) * 2]);
        assert_eq!(s.pets.iter().filter(|p| p.out()).count(), want - 1);

        s.pets[guest_index].st = St::Inside(0.0);
        s.next_swap = 0.0;
        s.step(0.05, false, None, None);
        assert!(matches!(s.pets[guest_index].st, St::Emerge(0)));
        assert_eq!(s.pets.iter().filter(|p| p.out()).count(), want);

        let pet = &mut s.pets[guest_index];
        pet.behind = None;
        pet.st = St::Inside(30.0);
        s.exchange_guest(Some(Request { intent: Intent::Leave, ..request }), true);
        s.step(0.05, false, None, None);
        assert!(matches!(s.pets[guest_index].st, St::Emerge(0)));
        let mut seen_on_floor = false;
        for _ in 0..50 {
            s.step(0.05, false, None, None);
            if let Some(p) = s.resident() {
                seen_on_floor |= !p.inside;
            }
        }
        assert!(seen_on_floor, "the resident left through the doorway");
        assert!(s.resident().is_none());
    }

    /// A room on a 1080p monitor with only the cat of pack look `look` in it, standing or
    /// sitting well away from the lamp.
    fn lone_cat(coat: Option<usize>, look: usize, st: St) -> CatHouse {
        let mut s = CatHouse::new(Area { w: 1920, h: 1080, scale: 1.0, hwnd: 0 }).unwrap();
        if let Some(coat) = coat {
            assert!(s.exchange_guest(Some(Request { ticket: 1, room: 1, intent: Intent::Enter, coat, ..Request::default() }), true));
        }
        for p in &mut s.pets {
            p.st = St::Inside(1000.0);
            p.behind = None;
            p.level = None;
            if p.look == look {
                (p.st, p.x, p.y, p.left, p.t) = (st, 120.0, 160.0, false, 0.0);
            }
        }
        s
    }

    #[test]
    fn a_coat_looks_the_same_in_the_room_and_on_the_desktop() {
        // Every resident (her own coat) and every coat the desktop cat can bring along.
        let residents = HOUSE_COATS.iter().map(|&coat| (None, coat));
        let guests = (0..windmill_cat::coat::COATS.len()).map(|coat| (Some(coat), coat));
        for (guest, coat) in residents.chain(guests) {
            let mut s = lone_cat(guest, tint_for(coat).cat, St::Sit(1000.0));
            assert_eq!(s.zoom as usize, zoom_for_scale(pixel_scale(1080.0, 1.0)), "pixel size");
            let sprites = Sprites::for_coat(coat).unwrap();
            for hour in [12.0, 23.0] {
                s.draw(hour);
                let mut desk = Vec::new();
                let (w, h, _) = compose_lit(sprites.frame(Clip::Sitting, 0), 1, false, 0, Light::at(hour, true), &mut desk);
                let mut bare = Canvas::new(s.canvas.w, s.canvas.h);
                bare.px.copy_from_slice(&s.bg.as_ref().unwrap().px);
                for &(i, color) in &s.fronts {
                    bare.px[i..i + 3].copy_from_slice(&color);
                }
                // Find where the composed picture lies on the room picture.
                let mut plain = Vec::new();
                let (_, _, foot) = compose_lit(sprites.frame(Clip::Sitting, 0), 1, false, 0, Light::at(hour, true), &mut plain);
                let (ox, oy) = (120 - (foot.0), 160 - foot.1);
                for y in 0..h {
                    for x in 0..w {
                        let p = &desk[(y * w + x) * 4..][..4];
                        let i = ((oy + y as i32) as usize * s.canvas.w + (ox + x as i32) as usize) * 4;
                        let under = &bare.px[i..i + 3];
                        for c in 0..3 {
                            let seen = (p[2 - c] as u32 + under[c] as u32 * (255 - p[3] as u32) / 255).min(255) as i32;
                            let room = i32::from(s.canvas.px[i + c]);
                            let tolerance = if p[3] == 255 { 0 } else { 2 };
                            assert!((seen - room).abs() <= tolerance, "coat {coat} guest {guest:?} hour {hour} at {x},{y}: {seen} / {room}");
                        }
                    }
                }
            }
        }
    }

    /// With `WM_CATHOUSE_PNG=<folder>` set, writes house cats and desktop cats of the same coats
    /// side by side (by day above, at night below), at 1080p.
    #[test]
    fn side_by_side_picture() {
        use windmill_cat::sim::{Cat, Input, Settings};
        use windmill_cat::world::{Desk, Monitor, Rect};
        let Ok(dir) = std::env::var("WM_CATHOUSE_PNG") else { return };
        let (zoom, x0, y0, cw, ch) = (6usize, 4usize, 126usize, 228usize, 46usize);
        let (w, h) = (cw * zoom, 2 * ch * zoom);
        let mut out = vec![255u8; w * h * 4];
        let desk = Desk {
            monitors: vec![Monitor { rect: Rect::new(0.0, 0.0, 1920.0, 1080.0), work: Rect::new(0.0, 0.0, 1920.0, 1040.0), scale: pixel_scale(1080.0, 1.0) }],
            windows: Vec::new(),
        };
        // Pairs: the house cat, then the desktop cat of the same coat.
        let coats = [HOUSE_COATS[0], HOUSE_COATS[5], HOUSE_COATS[1]];
        for (row, hour) in [12.0f32, 23.0].into_iter().enumerate() {
            let mut s = lone_cat(None, tint_for(coats[0]).cat, St::Idle(1000.0));
            for p in &mut s.pets {
                if let Some(k) = coats.iter().position(|&c| tint_for(c).cat == p.look) {
                    (p.st, p.x, p.y, p.left, p.t) = (St::Sit(1000.0), 34.0 + 72.0 * k as f32, 162.0, false, 0.0);
                }
            }
            s.draw(hour);
            for y in 0..ch * zoom {
                for x in 0..w {
                    let i = ((y0 + y / zoom) * s.canvas.w + x0 + x / zoom) * 4;
                    out[((row * ch * zoom + y) * w + x) * 4..][..3].copy_from_slice(&s.canvas.px[i..i + 3]);
                }
            }
            for (k, &coat) in coats.iter().enumerate() {
                let mut cat = Cat::new(Settings { coat, ..Settings::default() }, &desk, None, 1_700_000_000.0);
                let mut input = Input { now: 1_700_000_000.0, hour, day: 1, keys: 1e4, idle: 5.0, ..Default::default() };
                for _ in 0..90 {
                    input.now += 1.0 / 30.0;
                    cat.update(1.0 / 30.0, &input);
                }
                let pos = cat.pos();
                let (img, at) = cat.render().expect("desktop cat");
                let foot = (((34 + 72 * k + 36 - x0) * zoom) as i32, ((row * ch + 162 - y0) * zoom) as i32);
                let (ox, oy) = (foot.0 + at.0 - pos.x.round() as i32, foot.1 + at.1 - pos.y.round() as i32);
                for y in 0..img.h {
                    for x in 0..img.w {
                        let p = &img.px[(y * img.w + x) * 4..][..4];
                        let (tx, ty) = (ox + x as i32, oy + y as i32);
                        if p[3] == 0 || tx < 0 || ty < 0 || tx as usize >= w || ty as usize >= h {
                            continue;
                        }
                        let d = &mut out[(ty as usize * w + tx as usize) * 4..][..3];
                        for c in 0..3 {
                            d[c] = (p[2 - c] as u32 + d[c] as u32 * (255 - p[3] as u32) / 255).min(255) as u8;
                        }
                    }
                }
            }
        }
        std::fs::write(format!("{dir}/cats-side-by-side.png"), windmill_cat::png::encode_rgba(w, h, &out)).unwrap();
    }

    #[test]
    fn a_full_room_makes_space_for_the_arrival() {
        let mut s = CatHouse::new(Area { w: 800, h: 300, scale: 1.0, hwnd: 0 }).unwrap();
        let wanted = s.wanted();
        let home = s.room.as_ref().unwrap().houses[0].center();
        let floor = s.room.as_ref().unwrap().houses[0].y as f32;
        let coat = 7;
        let look = tint_for(coat).cat;
        let mut outside = 0;
        for p in &mut s.pets {
            p.st = St::Inside(1000.0);
            if p.look != look && outside < wanted {
                p.st = St::Idle(1000.0);
                p.x = home + 18.0;
                p.y = floor;
                outside += 1;
            }
        }
        assert!(s.exchange_guest(Some(Request { ticket: 1, room: 1, coat, intent: Intent::Enter, ..Request::default() }), true));
        assert!(s.resident().unwrap().inside);
        let mut emerged = false;
        // The other cat walks all the way in before the arrival walks all the way out.
        for _ in 0..240 {
            s.step(0.05, false, None, None);
            assert!(s.pets.iter().filter(|p| p.out()).count() <= wanted);
            emerged |= !s.resident().unwrap().inside;
        }
        assert!(emerged);
    }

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
