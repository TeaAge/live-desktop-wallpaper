//! The cat house: a pixel-art room with the six cats of the Pet Cats Pack (CC0, LuizMelo).
//! They wander about, sit, sleep, groom, stretch, meow and jump onto the cat tree; now and then
//! one goes into one of the little houses and disappears, and later a cat comes out of a door.
//! A click on a cat makes her sit and meow, a click on the floor calls the nearest awake cat.
//! The window shows the time of day, and at night the room gets dark around the lamp.
//!
//! Everything is drawn into a small picture, enlarged without smoothing by a whole number. That
//! number is the same one the desktop cat uses for her own pixels (`windmill_cat::sprites::zoom_for`
//! from her size setting and the display scaling), so a cat of the room and the desktop cat are
//! the same size on screen. The picture is as big as the screen needs; on a big screen the room
//! has more wall, more floor and more furniture, not bigger things.

use std::rc::Rc;
use std::time::Instant;

use windmill_cat::house::{walk_to_edge, HouseMemory};
use windmill_cat::sprites::{ambient, daylight, light_hour, shadow_at, shadow_strength, tint_for, Act, Clip, Sprites, CELL, FOOT, HOUSE_COATS};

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
    let dy = (y - (room.floor - 30)) as f32;
    // Every lamp lights its own part of the room; where they overlap the light adds up softly.
    let dark = room.lamps.iter().fold(1.0f32, |dark, &lx| {
        let dx = (x - lx) as f32;
        let d = (dx * dx / 4900.0 + dy * dy / 5000.0).sqrt();
        dark * (1.0 - (1.0 - d).max(0.0))
    });
    let glow = (1.0 - day) * (1.0 - dark) * 0.45;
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
//
// Everything is measured in picture pixels, the same pixels the cats' sprites are made of, so a
// door, a level or a bed fits a cat at every zoom. Only the size of the picture changes with the
// screen and the cat's size setting: a bigger room (more wall, more floor, more furniture) on a
// big screen, a smaller one when the cats are drawn big.

/// Rows a room needs at least: the cat tree, the lamp and a strip of floor must fit.
const MIN_ROWS: u32 = 128;
/// Columns a room needs at least: three houses, the cat tree and the lamp side by side.
const MIN_COLS: u32 = 232;

const HOUSE_W: i32 = 36;
const HOUSE_H: i32 = 36;
const ROOF_H: i32 = 12;
const DOOR_W: i32 = 16;
/// Tall enough for the walking cat (16 rows) to pass the round top of the door unclipped.
const DOOR_H: i32 = 24;
/// How far the front of a house and the furniture stand below the top of the floor.
const BASE: i32 = 14;
/// The tree's post is this wide, and its platforms are this tall.
const POST_W: i32 = 6;
const LEVEL_H: i32 = 4;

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
        (self.x + self.w / 2 - DOOR_W / 2, self.y - DOOR_H, DOOR_W, DOOR_H)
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
        let in_roof = y >= top - ROOF_H && y < top && {
            let k = (y - (top - ROOF_H)) as f32 / ROOF_H as f32;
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

    /// The columns the house takes, roof overhang included.
    fn span(&self) -> (i32, i32) {
        (self.x - 4, self.x + self.w + 4)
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

/// Things on the wall: the box is what they cover, curtains and frames included.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Hung {
    Window,
    Picture,
    Poster,
    Shelf,
}

impl Hung {
    fn size(self) -> (i32, i32) {
        match self {
            Hung::Window => (82, 64),
            Hung::Picture => (26, 20),
            Hung::Poster => (18, 28),
            Hung::Shelf => (50, 30),
        }
    }
}

/// Things that stand on the floor against the back wall, behind the cats.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Stood {
    Sofa,
    Bookcase,
    Basket,
    Plant,
    Lamp,
}

impl Stood {
    fn size(self) -> (i32, i32) {
        match self {
            Stood::Sofa => (66, 30),
            Stood::Bookcase => (30, 62),
            Stood::Basket => (34, 12),
            Stood::Plant => (16, 26),
            Stood::Lamp => (14, 78),
        }
    }
}

/// A little thing on the rug for the cats to find.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Toy {
    Yarn,
    Mouse,
}

impl Toy {
    fn size(self) -> (i32, i32) {
        match self {
            Toy::Yarn => (14, 8),
            Toy::Mouse => (11, 6),
        }
    }
}

struct Room {
    w: i32,
    h: i32,
    floor: i32,
    houses: Vec<House>,
    tree_x: i32,
    levels: Vec<Level>,
    /// The big lamp by the cat tree.
    lamp_x: i32,
    /// Every lamp that glows at night, the big one included.
    lamps: Vec<i32>,
    hung: Vec<(Hung, i32, i32)>,
    stood: Vec<(Stood, i32)>,
    rugs: Vec<[i32; 4]>,
    toys: Vec<(Toy, i32, i32)>,
    /// The walking cats' extent, for going in and out of the houses.
    reach: Reach,
}

impl Room {
    fn new(w: i32, h: i32) -> Room {
        // A deeper floor on a bigger screen: that is where the cats live.
        let floor = h - ((h as f32 * 0.38) as i32).clamp(50, 160);
        let base = floor + BASE;
        let lamp_x = ((w as f32 * 0.93) as i32).min(w - 14);
        let tree_x = ((w as f32 * 0.8) as i32).min(lamp_x - 46);
        let levels = vec![
            Level { x0: tree_x - 2, x1: tree_x + 28, y: floor - 24 },
            Level { x0: tree_x - 24, x1: tree_x + 8, y: floor - 58 },
        ];
        // The houses side by side in the room's left part, spread out as far as is pleasant.
        let free = tree_x - 38 - 8 - HOUSE_W;
        let step = (free / 2).min(130);
        let start = 8 + (free - 2 * step) / 2;
        let colors = [([168, 72, 60], [104, 44, 40]), ([72, 112, 154], [44, 70, 102]), ([201, 162, 74], [136, 104, 44])];
        let houses: Vec<House> = colors
            .iter()
            .enumerate()
            .map(|(i, &(wall, roof))| House { x: start + step * i as i32, y: base, w: HOUSE_W, h: HOUSE_H, wall, roof })
            .collect();
        let mut room = Room { w, h, floor, houses, tree_x, levels, lamp_x, lamps: vec![lamp_x], hung: Vec::new(), stood: Vec::new(), rugs: Vec::new(), toys: Vec::new(), reach: Reach { front: 18, back: 18 } };
        room.furnish();
        room
    }

    /// The columns of the big things the wall pieces and the furniture must keep clear of.
    fn obstacles(&self) -> Vec<(i32, i32)> {
        let mut v: Vec<(i32, i32)> = self.houses.iter().map(House::span).collect();
        v.push((self.tree_x - 32, self.tree_x + 34));
        v.push((self.lamp_x - 10, self.lamp_x + 12));
        v.sort_unstable();
        v
    }

    /// Windows, pictures and shelves along the wall, furniture in the gaps, rugs and toys.
    fn furnish(&mut self) {
        let (w, floor) = (self.w, self.floor);
        let obstacles = self.obstacles();
        // Furniture in every gap between the houses, the tree and the lamp.
        let order = [Stood::Sofa, Stood::Plant, Stood::Basket, Stood::Bookcase, Stood::Plant, Stood::Basket, Stood::Lamp];
        let mut edges = vec![(-1_000, 4)];
        edges.extend(obstacles.iter().copied());
        edges.push((w - 4, 100_000));
        for (gap, pair) in edges.windows(2).enumerate() {
            let mut k = [1, 0, 2, 3, 4, 5, 6][gap % 7];
            let (g0, g1) = (pair[0].1 + 4, pair[1].0 - 4);
            let mut chosen: Vec<Stood> = Vec::new();
            let mut used = 0;
            for _ in 0..order.len() {
                let item = order[k % order.len()];
                k += 1;
                let need = item.size().0 + 10;
                let one_more_lamp = item != Stood::Lamp || (self.lamps.len() < 2 && gap < 4);
                if used + need <= g1 - g0 && !chosen.contains(&item) && one_more_lamp {
                    used += need;
                    chosen.push(item);
                }
            }
            if chosen.is_empty() {
                continue;
            }
            let slack = ((g1 - g0 - used) / (chosen.len() as i32 + 1)).min(26);
            let mut cx = g0 + (g1 - g0 - used - slack * (chosen.len() as i32 - 1)) / 2 + 5;
            for item in chosen {
                self.stood.push((item, cx));
                if item == Stood::Lamp {
                    self.lamps.push(cx + 6);
                }
                cx += item.size().0 + 10 + slack;
            }
        }
        let solids = self.solids();
        let blocked = |x0: i32, x1: i32, bottom: i32| solids.iter().any(|&(a, b, top)| x1 > a && x0 < b && bottom > top);
        // Windows, pictures and posters in one row along the top. When the wall is tall enough
        // the shelves get a row of their own further down, otherwise they join the top row.
        let shelf_y = (floor - 93).max(10);
        let two_rows = shelf_y >= 10 + Hung::Window.size().1 + 10;
        let top_row: &[Hung] = if two_rows {
            &[Hung::Window, Hung::Picture, Hung::Poster, Hung::Window, Hung::Poster, Hung::Picture]
        } else {
            &[Hung::Window, Hung::Picture, Hung::Shelf, Hung::Poster, Hung::Window, Hung::Shelf, Hung::Picture]
        };
        let mut x = 14;
        let mut k = 0;
        while x + 24 < w {
            let item = top_row[k % top_row.len()];
            let (iw, ih) = item.size();
            let y = match item {
                Hung::Window => if floor < 110 { 2 } else { 10 },
                Hung::Shelf => shelf_y,
                _ => 26,
            };
            if x + iw > w - 6 || blocked(x, x + iw, y + ih) {
                x += 12;
                continue;
            }
            self.hung.push((item, x, y));
            x += iw + 12 + (k as i32 * 7) % 14;
            k += 1;
        }
        if two_rows {
            let row_b = [Hung::Shelf, Hung::Picture, Hung::Shelf, Hung::Shelf, Hung::Poster];
            let mut x = 40;
            let mut k = 0;
            while x + 30 < w {
                let item = row_b[k % row_b.len()];
                let (iw, ih) = item.size();
                let y = shelf_y + (30 - ih) / 2;
                if x + iw <= w - 6 && !blocked(x, x + iw, y + ih) {
                    self.hung.push((item, x, y));
                }
                x += iw + 36 + (k as i32 * 13) % 30;
                k += 1;
            }
        }
        // A wall taller than that gets more rows of pictures in between.
        let band_top = 10 + Hung::Window.size().1 + 10;
        let mut row = 0;
        while band_top + row * 46 + 28 <= shelf_y - 8 && two_rows {
            let y = band_top + row * 46;
            let mut x = 30 + (row * 37) % 60;
            let mut k = row as usize;
            while x + 30 < w {
                let item = if k % 3 == 1 { Hung::Poster } else { Hung::Picture };
                let (iw, ih) = item.size();
                if !blocked(x, x + iw, y + ih) {
                    self.hung.push((item, x, y + (28 - ih) / 2));
                }
                x += iw + 40 + (k as i32 * 11) % 24;
                k += 1;
            }
            row += 1;
        }
        // Rugs on the floor, and on them a ball of yarn and a toy mouse.
        let (ry0, ry1) = (floor + 22, self.h - 6);
        if ry1 - ry0 >= 16 {
            let n = if w < 420 { 1 } else { 2 };
            for i in 0..n {
                let (a, b) = if n == 1 { (0.2, 0.66) } else if i == 0 { (0.07, 0.38) } else { (0.44, 0.75) };
                self.rugs.push([(w as f32 * a) as i32, ry0, (w as f32 * b) as i32, ry1]);
            }
            for (i, r) in self.rugs.clone().iter().enumerate() {
                let (cx, cy) = ((r[0] + r[2]) / 2, (r[1] + r[3]) / 2);
                let (ty, ky) = (Toy::Yarn.size(), Toy::Mouse.size());
                self.toys.push((Toy::Yarn, cx - (r[2] - r[0]) / 4 - ty.0 / 2, cy - ty.1 / 2 + (i as i32) * 2));
                self.toys.push((Toy::Mouse, cx + (r[2] - r[0]) / 5 - ky.0 / 2, cy - ky.1 / 2 + 3));
            }
        }
    }

    /// What stands up into the wall as (left, right, top): the houses, the tree, the lamps and
    /// the furniture. Wall pieces keep clear of all of it.
    fn solids(&self) -> Vec<(i32, i32, i32)> {
        let floor = self.floor;
        // A piece may hang partly behind a roof (the houses stand in front of the wall).
        let mut solids: Vec<(i32, i32, i32)> = self.houses.iter().map(|h| (h.span().0, h.span().1, h.y - h.h - ROOF_H + 24)).collect();
        solids.push((self.tree_x - 32, self.tree_x + 34, floor - 76));
        solids.push((self.lamp_x - 10, self.lamp_x + 12, floor - 78));
        for &(item, x) in &self.stood {
            solids.push((x - 2, x + item.size().0 + 2, self.base() - item.size().1));
        }
        solids
    }

    fn base(&self) -> i32 {
        self.floor + BASE
    }

    fn floor_band(&self) -> (f32, f32) {
        ((self.floor + 20) as f32, (self.h - 5) as f32)
    }

    /// The room without the houses' fronts and the cats, lit for `hour` (0..24).
    fn draw(&self, c: &mut Canvas, hour: f32, seed: u64) {
        let (w, h, floor) = (self.w, self.h, self.floor);
        let light = daylight(hour);
        // Wallpaper: stripes and a small pattern.
        for y in 0..floor - 4 {
            for x in 0..w {
                let stripe = (x / 5) % 3 == 0;
                let mut col = if stripe { [84, 108, 116] } else { [76, 98, 106] };
                if !stripe && x % 15 == 7 && y % 12 == 6 {
                    col = [96, 122, 128];
                }
                c.set(x, y, col);
            }
        }
        c.rect(0, 0, w, 3, [58, 74, 80]);
        c.rect(0, 3, w, 1, [98, 122, 128]);
        // Baseboard.
        c.rect(0, floor - 4, w, 4, [60, 46, 40]);
        c.rect(0, floor - 4, w, 1, [96, 76, 62]);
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
                c.set(x, y, col);
            }
        }
        // Rugs, with a toy or two.
        for &[rx0, ry0, rx1, ry1] in &self.rugs {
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
                    c.set(x, y, col);
                }
            }
        }
        for &(toy, x, y) in &self.toys {
            draw_toy(c, toy, x, y);
        }
        // The wall.
        for (i, &(item, x, y)) in self.hung.iter().enumerate() {
            match item {
                Hung::Window => draw_window(c, x, y, hour, seed.wrapping_add(i as u64 * 7919)),
                Hung::Picture => draw_picture(c, x, y),
                Hung::Poster => draw_poster(c, x, y, i),
                Hung::Shelf => draw_shelf(c, x, y + 21),
            }
        }
        // The furniture.
        let base = self.base();
        for &(item, x) in &self.stood {
            draw_stood(c, item, x, base, floor, light);
        }
        // The cat tree: base, rope post, two platforms with a cushion each, and a top.
        let tx = self.tree_x;
        c.rect(tx - 14, floor + 6, 34, 5, [150, 126, 94]);
        c.rect(tx - 14, floor + 6, 34, 1, [176, 150, 114]);
        for y in floor - 70..floor + 6 {
            for k in 0..POST_W {
                c.set(tx + k, y, if (y + k) % 4 == 0 { [170, 148, 108] } else { [204, 184, 140] });
            }
        }
        for lv in &self.levels {
            c.rect(lv.x0, lv.y, lv.x1 - lv.x0, LEVEL_H, [122, 98, 140]);
            c.rect(lv.x0, lv.y, lv.x1 - lv.x0, 1, [150, 124, 168]);
            c.rect(lv.x0, lv.y + LEVEL_H, lv.x1 - lv.x0, 1, [92, 72, 106]);
            // The bed on the level: a round cushion the cat lies on.
            let mid = (lv.x0 + lv.x1) / 2;
            c.rect(mid - 9, lv.y - 2, 18, 2, [196, 104, 104]);
            c.rect(mid - 7, lv.y - 3, 14, 1, [214, 128, 124]);
        }
        c.rect(tx - 3, floor - 74, 12, 4, [122, 98, 140]);
        // The big lamp, and the warm light it gives at night.
        draw_lamp(c, self.lamp_x, floor, light);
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
        for hs in &self.houses {
            let top = hs.y - hs.h;
            for y in top - ROOF_H..hs.y {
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
                    c.set(x, y, col);
                }
            }
            // Door frame and a little name plate.
            let (dx, dy, dw, dh) = hs.door();
            for y in dy - 1..dy + dh {
                for x in dx - 1..dx + dw + 1 {
                    if !hs.in_door(x, y) && (hs.in_door(x + 1, y) || hs.in_door(x - 1, y) || hs.in_door(x, y + 1)) {
                        c.set(x, y, shade(hs.wall, 0.6));
                    }
                }
            }
            c.rect(hs.x + hs.w / 2 - 5, top + 4, 10, 4, [236, 226, 204]);
            c.rect(hs.x + hs.w / 2 - 3, top + 5, 6, 1, [120, 100, 90]);
        }
    }
}

fn draw_window(c: &mut Canvas, bx: i32, by: i32, hour: f32, seed: u64) {
    let light = daylight(hour);
    let (wx, wy, ww, wh) = (bx + 12, by + 8, 58, 46);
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
                c.set(wx + x, y, [92, 134, 88]);
            }
        }
    }
    let frame = [232, 220, 200];
    c.rect(wx - 3, wy - 3, ww + 6, 3, frame);
    c.rect(wx - 3, wy + wh, ww + 6, 3, frame);
    c.rect(wx - 3, wy, 3, wh, frame);
    c.rect(wx + ww, wy, 3, wh, frame);
    c.rect(wx + ww / 2 - 1, wy, 2, wh, frame);
    c.rect(wx, wy + wh / 2 - 1, ww, 2, frame);
    c.rect(wx - 6, wy + wh + 3, ww + 12, 2, [196, 180, 156]);
    // Curtains and rod.
    c.rect(wx - 12, wy - 8, ww + 24, 2, [90, 70, 58]);
    for (cx, flip) in [(wx - 12, 0), (wx + ww + 2, 1)] {
        for y in wy - 6..wy + wh + 10 {
            for k in 0..10 {
                let fold = (k + flip) % 3 == 0;
                c.set(cx + k, y, if fold { [150, 76, 62] } else { [182, 96, 78] });
            }
        }
    }
}

fn draw_picture(c: &mut Canvas, px0: i32, py0: i32) {
    c.rect(px0, py0, 26, 20, [132, 98, 60]);
    c.rect(px0 + 2, py0 + 2, 22, 16, [210, 196, 160]);
    for x in 0..22 {
        let y = py0 + 12 - ((x as f32 * 0.5).sin() * 3.0) as i32;
        c.rect(px0 + 2 + x, y, 1, 2, [92, 120, 140]);
    }
}

fn draw_poster(c: &mut Canvas, x: i32, y: i32, i: usize) {
    let paper = [[226, 210, 170], [196, 214, 200], [222, 190, 180]][i % 3];
    let ink = [[150, 76, 62], [72, 112, 154], [96, 120, 88]][i % 3];
    c.rect(x, y, 18, 28, [132, 98, 60]);
    c.rect(x + 2, y + 2, 14, 24, paper);
    c.rect(x + 5, y + 5, 8, 8, ink);
    c.rect(x + 4, y + 16, 10, 2, ink);
    c.rect(x + 4, y + 20, 7, 2, ink);
}

fn draw_shelf(c: &mut Canvas, sx: i32, sy: i32) {
    c.rect(sx, sy, 50, 4, [110, 78, 52]);
    c.rect(sx, sy, 50, 1, [144, 106, 72]);
    c.rect(sx + 6, sy + 4, 2, 5, [80, 58, 40]);
    c.rect(sx + 42, sy + 4, 2, 5, [80, 58, 40]);
    c.rect(sx + 4, sy - 8, 9, 8, [184, 98, 70]);
    c.rect(sx + 3, sy - 9, 11, 2, [160, 82, 60]);
    for (dx, dy) in [(0, -14), (3, -18), (6, -15), (9, -19), (11, -13), (1, -11), (8, -12), (5, -21)] {
        c.rect(sx + 3 + dx, sy + dy, 3, 4, [86, 144, 82]);
    }
    for (i, col) in [[122, 66, 74], [70, 96, 128], [194, 160, 82], [96, 120, 88]].iter().enumerate() {
        let i = i as i32;
        c.rect(sx + 24 + i * 5, sy - 11 + i % 2, 4, 11 - i % 2, *col);
    }
}

fn draw_lamp(c: &mut Canvas, lx: i32, floor: i32, light: f32) {
    c.rect(lx, floor - 64, 2, 70, [60, 52, 48]);
    c.rect(lx - 6, floor + 6, 14, 2, [60, 52, 48]);
    let glow = (1.0 - light).clamp(0.0, 1.0);
    for k in 0..12 {
        let half = 4 + k / 2;
        c.rect(lx + 1 - half, floor - 78 + k, half * 2, 1, mix([226, 196, 140], [255, 230, 160], glow));
    }
}

fn draw_stood(c: &mut Canvas, item: Stood, x: i32, base: i32, floor: i32, light: f32) {
    let (w, h) = item.size();
    match item {
        Stood::Sofa => {
            c.rect(x + 2, base - h, w - 4, 16, [132, 60, 68]);
            c.rect(x + 2, base - h, w - 4, 1, [160, 82, 88]);
            c.rect(x + 8, base - 16, w - 16, 12, [168, 84, 90]);
            c.rect(x + 8, base - 16, w - 16, 1, [190, 108, 112]);
            c.rect(x + w / 2, base - 16, 1, 12, [140, 66, 74]);
            c.rect(x, base - 22, 9, 20, [116, 52, 60]);
            c.rect(x + w - 9, base - 22, 9, 20, [116, 52, 60]);
            c.rect(x, base - 22, 9, 1, [148, 74, 80]);
            c.rect(x + w - 9, base - 22, 9, 1, [148, 74, 80]);
            c.rect(x + 3, base - 2, 2, 2, [60, 46, 40]);
            c.rect(x + w - 5, base - 2, 2, 2, [60, 46, 40]);
        }
        Stood::Bookcase => {
            c.rect(x, base - h, w, h, [110, 78, 52]);
            c.rect(x, base - h, w, 1, [144, 106, 72]);
            let colors = [[122, 66, 74], [70, 96, 128], [194, 160, 82], [96, 120, 88], [150, 110, 160]];
            for shelf in 0..4 {
                let top = base - h + 3 + shelf * 15;
                c.rect(x + 2, top, w - 4, 12, [58, 42, 32]);
                let mut bx = x + 3;
                let mut k = shelf as usize;
                while bx + 3 < x + w - 3 {
                    let bw = 3 + (k % 2) as i32;
                    let bh = 8 + (k % 3) as i32;
                    c.rect(bx, top + 12 - bh, bw, bh, colors[k % colors.len()]);
                    bx += bw;
                    k += 2;
                }
                c.rect(x + 1, top + 12, w - 2, 3, [110, 78, 52]);
            }
        }
        Stood::Basket => {
            for y in 0..h - 2 {
                for xx in 0..w {
                    let round = (xx < 2 || xx >= w - 2) && y < 2;
                    if !round {
                        c.set(x + xx, base - h + 2 + y, if (xx + y) % 4 < 2 { [176, 132, 84] } else { [150, 108, 66] });
                    }
                }
            }
            c.rect(x + 2, base - h, w - 4, 4, [196, 96, 96]);
            c.rect(x + 4, base - h, w - 8, 1, [220, 130, 124]);
            c.rect(x + 2, base - 2, w - 4, 2, [110, 78, 52]);
        }
        Stood::Plant => {
            c.rect(x + 3, base - 10, 10, 10, [184, 98, 70]);
            c.rect(x + 2, base - 11, 12, 2, [160, 82, 60]);
            for (dx, dy) in [(0, -16), (3, -22), (6, -17), (9, -23), (11, -15), (4, -12), (8, -13)] {
                c.rect(x + 1 + dx, base + dy, 3, 5, [86, 144, 82]);
            }
        }
        Stood::Lamp => draw_lamp(c, x + 6, floor, light),
    }
}

fn draw_toy(c: &mut Canvas, toy: Toy, x: i32, y: i32) {
    match toy {
        Toy::Yarn => {
            // A ball with a thread trailing from it.
            for dy in 0..6 {
                for dx in 0..6 {
                    let (ex, ey) = (dx * 2 - 5, dy * 2 - 5);
                    if ex * ex + ey * ey <= 28 {
                        c.set(x + dx, y + dy, if (dx + dy) % 3 == 0 { [92, 142, 190] } else { [120, 170, 216] });
                    }
                }
            }
            c.rect(x + 6, y + 5, 4, 1, [120, 170, 216]);
            c.rect(x + 9, y + 6, 5, 1, [120, 170, 216]);
            c.rect(x + 1, y + 6, 5, 1, [60, 50, 44]);
        }
        Toy::Mouse => {
            c.rect(x + 2, y + 1, 6, 4, [168, 168, 176]);
            c.rect(x + 7, y + 2, 2, 2, [190, 190, 196]);
            c.rect(x + 3, y, 2, 1, [220, 150, 160]);
            c.set(x + 8, y + 2, [40, 40, 44]);
            c.rect(x, y + 4, 2, 1, [220, 150, 160]);
            c.rect(x + 2, y + 5, 7, 1, [60, 50, 44]);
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
    /// The screen the room fills, in screen pixels, and the display scaling (1.0 = 100 %).
    screen: (u32, u32),
    display: f32,
    /// The desktop cat's size setting (`groesse`); the room is built as big as she is.
    cat_size: f32,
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
            screen: (area.w, area.h),
            display: area.scale.max(0.5),
            cat_size: 1.0,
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

    /// Screen pixels per picture pixel: what the desktop cat of this size uses on this display, so
    /// that the room's cats are as big as she is, but never so big that the room (the cat tree,
    /// the lamp, three houses side by side) no longer fits the screen.
    fn zoom_for(tw: u32, th: u32, cat_size: f32, display: f32) -> u32 {
        let wanted = windmill_cat::sprites::zoom_for(cat_size, display) as u32;
        let fits = (th / MIN_ROWS).min(tw / MIN_COLS);
        wanted.min(fits).max(2)
    }

    /// The size setting of the cat who may live here. Returns whether the room changed its zoom
    /// (and was built again) because of it.
    pub fn set_cat_size(&mut self, size: f32) -> bool {
        let size = size.clamp(0.25, 4.0);
        if (size - self.cat_size).abs() < 0.005 {
            return false;
        }
        self.cat_size = size;
        let before = self.zoom;
        let (tw, th) = self.screen;
        self.layout(tw, th);
        self.zoom != before
    }

    /// How many cats are out at a time, for the width of the room.
    fn wanted(&self) -> usize {
        self.room.as_ref().map_or(2, |r| ((r.w as f32 / 110.0) as usize).clamp(2, 5))
    }

    fn layout(&mut self, tw: u32, th: u32) {
        self.screen = (tw, th);
        let zoom = Self::zoom_for(tw, th, self.cat_size, self.display) as f32;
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

    fn resize(&mut self, w: u32, h: u32, scale: f32) {
        self.display = scale.max(0.5);
        self.screen = (w, h);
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
    use windmill_cat::sprites::{compose_lit, Light};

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

    /// Foot point of a cat standing on the floor of `s`, at least `from` picture pixels from every
    /// lamp, `k` slots of 70 pixels along from the left-most such place.
    fn quiet_spot(s: &CatHouse, from: i32, k: i32) -> (i32, i32) {
        let room = s.room.as_ref().unwrap();
        let x = (20..room.w - 40).find(|&x| room.lamps.iter().all(|&l| (x - l).abs() > from)).unwrap();
        (x + 70 * k, room.floor + 34)
    }

    /// A room on a 1080p monitor with only the cat of pack look `look` in it, sitting or standing
    /// at `quiet_spot`.
    fn lone_cat(coat: Option<usize>, look: usize, st: St) -> CatHouse {
        let mut s = CatHouse::new(Area { w: 1920, h: 1080, scale: 1.0, hwnd: 0 }).unwrap();
        if let Some(coat) = coat {
            assert!(s.exchange_guest(Some(Request { ticket: 1, room: 1, intent: Intent::Enter, coat, ..Request::default() }), true));
        }
        let (x, y) = quiet_spot(&s, 90, 0);
        for p in &mut s.pets {
            p.st = St::Inside(1000.0);
            p.behind = None;
            p.level = None;
            if p.look == look {
                (p.st, p.x, p.y, p.left, p.t) = (st, x as f32, y as f32, false, 0.0);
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
            let (spot_x, spot_y) = quiet_spot(&s, 90, 0);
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
                let (ox, oy) = (spot_x - foot.0, spot_y - foot.1);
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
    /// side by side (by day above, at night below), on a 1080p monitor at 100 % display scaling
    /// where both are drawn at the same size, and the same at 1440p.
    #[test]
    fn side_by_side_picture() {
        use windmill_cat::sim::{Cat, Input, Settings};
        use windmill_cat::world::{Desk, Monitor, Rect};
        let Ok(dir) = std::env::var("WM_CATHOUSE_PNG") else { return };
        for (tw, th) in [(1920u32, 1080u32), (2560, 1440)] {
            let desk = Desk {
                monitors: vec![Monitor { rect: Rect::new(0.0, 0.0, tw as f32, th as f32), work: Rect::new(0.0, 0.0, tw as f32, th as f32 - 40.0), scale: 2.4 }],
                windows: Vec::new(),
            };
            // Pairs: the house cat, then the desktop cat of the same coat.
            let coats = [HOUSE_COATS[0], HOUSE_COATS[5], HOUSE_COATS[1]];
            let (cw, ch) = (230usize, 50usize);
            let mut pictures = Vec::new();
            let mut zoom = 0usize;
            for hour in [12.0f32, 23.0] {
                let mut s = CatHouse::new(Area { w: tw, h: th, scale: 1.0, hwnd: 0 }).unwrap();
                let (x0, y) = quiet_spot(&s, 60, 0);
                for p in &mut s.pets {
                    p.st = St::Inside(1000.0);
                    if let Some(k) = coats.iter().position(|&c| tint_for(c).cat == p.look) {
                        (p.st, p.x, p.y, p.left, p.t) = (St::Sit(1000.0), (x0 + 74 * k as i32) as f32, y as f32, false, 0.0);
                    }
                }
                s.draw(hour);
                zoom = s.zoom as usize;
                let (left, top) = ((x0 - 30).max(0) as usize, (y - 40) as usize);
                let (w, h) = (cw * zoom, ch * zoom);
                let mut out = vec![255u8; w * h * 4];
                for yy in 0..h {
                    for xx in 0..w {
                        let i = ((top + yy / zoom) * s.canvas.w + left + xx / zoom) * 4;
                        out[(yy * w + xx) * 4..][..3].copy_from_slice(&s.canvas.px[i..i + 3]);
                    }
                }
                for (k, &coat) in coats.iter().enumerate() {
                    let mut cat = Cat::new(Settings { coat, ..Settings::default() }, &desk, None, 1_700_000_000.0);
                    cat.room_light = true;
                    let mut input = Input { now: 1_700_000_000.0, hour, day: 1, keys: 1e4, idle: 5.0, ..Default::default() };
                    for _ in 0..90 {
                        input.now += 1.0 / 30.0;
                        cat.update(1.0 / 30.0, &input);
                    }
                    let pos = cat.pos();
                    let (img, at) = cat.render().expect("desktop cat");
                    // Her foot point goes 37 picture pixels right of the house cat's.
                    let foot = ((((x0 + 74 * k as i32 + 37) as usize - left) * zoom) as i32, ((y as usize - top) * zoom) as i32);
                    let (ox, oy) = (foot.0 + at.0 - pos.x.round() as i32, foot.1 + at.1 - pos.y.round() as i32);
                    for yy in 0..img.h {
                        for xx in 0..img.w {
                            let p = &img.px[(yy * img.w + xx) * 4..][..4];
                            let (tx, ty) = (ox + xx as i32, oy + yy as i32);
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
                pictures.push(out);
            }
            let (w, h) = (cw * zoom, ch * zoom);
            let both: Vec<u8> = pictures.concat();
            std::fs::write(format!("{dir}/cats-side-by-side-{tw}x{th}.png"), windmill_cat::png::encode_rgba(w, 2 * h, &both)).unwrap();
        }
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

    const SCREENS: [(u32, u32); 8] = [(1920, 1080), (2560, 1440), (3840, 2160), (1366, 768), (1280, 720), (1080, 1920), (3440, 1440), (2560, 1600)];
    const DISPLAYS: [f32; 5] = [1.0, 1.25, 1.5, 1.75, 2.0];
    const SIZES: [f32; 4] = [0.75, 1.0, 1.35, 1.8];

    fn room_for(tw: u32, th: u32, display: f32, size: f32) -> CatHouse {
        let mut s = CatHouse::new(Area { w: tw, h: th, scale: display, hwnd: 0 }).unwrap();
        s.set_cat_size(size);
        s
    }

    fn overlap(a: (i32, i32), b: (i32, i32)) -> bool {
        a.0 < b.1 && b.0 < a.1
    }

    #[test]
    fn room_cats_are_as_big_as_the_desktop_cat_when_the_screen_allows() {
        // The headline case: 1440p at 100 % draws the room's pixels 5 screen pixels wide, as the
        // desktop cat's (it was 8 before).
        assert_eq!(room_for(2560, 1440, 1.0, 1.0).zoom, 5.0);
        assert_eq!(windmill_cat::sprites::zoom_for(1.0, 1.0), 5);
        // The host builds her monitor's scale as size * PX_PER_CM * dpi, the room uses the same.
        for (tw, th) in SCREENS {
            for display in DISPLAYS {
                for size in SIZES {
                    let s = room_for(tw, th, display, size);
                    let cat = windmill_cat::sprites::sprite_zoom(size * windmill_cat::sprites::PX_PER_CM * display) as u32;
                    let fits = (th / MIN_ROWS).min(tw / MIN_COLS).max(2);
                    assert_eq!(s.zoom as u32, cat.min(fits), "{tw}x{th} dpi {display} size {size}");
                    if cat <= fits {
                        assert_eq!(s.zoom as u32, cat, "the room's cats differ from the desktop cat at {tw}x{th} dpi {display} size {size}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_size_reaches_the_room_and_a_resident_stays() {
        let mut s = CatHouse::new(Area { w: 2560, h: 1440, scale: 1.0, hwnd: 0 }).unwrap();
        assert!(!s.set_cat_size(1.0), "nothing to change");
        let request = Request { ticket: 1, room: 1, intent: Intent::Enter, coat: 7, size: Request::size_words(1.8), ..Request::default() };
        assert!(s.exchange_guest(Some(request), true));
        assert!(s.set_cat_size(request.size_factor()));
        assert_eq!(s.zoom, 10.0);
        let resident = s.resident().expect("she is still in the room");
        assert_eq!(resident.zoom, 10);
        assert!(s.set_cat_size(0.75));
        assert_eq!(s.zoom, 4.0);
        assert_eq!(s.resident().unwrap().zoom, 4);
        assert_eq!(s.canvas.w as u32, 2560u32.div_ceil(4));
    }

    #[test]
    fn the_room_fits_every_screen_scaling_and_cat_size() {
        let s0 = CatHouse::new(Area { w: 800, h: 300, scale: 1.0, hwnd: 0 }).unwrap();
        let (mut max_up, mut max_cat_h) = (0, 0);
        for sp in &s0.looks {
            for clip in [Clip::Idle, Clip::Itch, Clip::Laying, Clip::Lick1, Clip::Lick2, Clip::Meow, Clip::Run, Clip::Sitting, Clip::Sleep1, Clip::Sleep2, Clip::Stretching, Clip::Walk] {
                for f in 0..sp.len(clip) {
                    let px = &sp.frame(clip, f).px;
                    for y in 0..CELL as i32 {
                        for x in 0..CELL as i32 {
                            if px[((y * CELL as i32 + x) * 4 + 3) as usize] >= 128 {
                                max_up = max_up.max(FOOT.1 - y);
                                if matches!(clip, Clip::Walk | Clip::Run) {
                                    max_cat_h = max_cat_h.max(FOOT.1 - y);
                                }
                            }
                        }
                    }
                }
            }
        }
        assert!(max_up <= 20 && max_cat_h <= DOOR_H - DOOR_W / 2, "a walking cat must clear the round top of the door: {max_cat_h}");
        for (tw, th) in SCREENS {
            for display in DISPLAYS {
                for size in SIZES {
                    let what = format!("{tw}x{th} dpi {display} size {size}");
                    let s = room_for(tw, th, display, size);
                    let room = s.room.as_ref().unwrap();
                    let z = s.zoom as u32;
                    // Whole-pixel scaling that covers the screen with less than one picture pixel to spare.
                    assert!(z >= 2 && s.zoom.fract() == 0.0, "{what}");
                    let (cw, ch) = (room.w as u32, room.h as u32);
                    assert!(cw * z >= tw && cw * z < tw + z && ch * z >= th && ch * z < th + z, "{what}: {cw}x{ch} at {z}");
                    assert!(room.h as u32 >= MIN_ROWS || z == 2, "{what}");
                    assert_eq!((s.canvas.w, s.canvas.h), (room.w as usize, room.h as usize), "{what}");
                    // The tree and the lamp fit under the ceiling, the floor has room for the cats.
                    assert!(room.floor - 78 >= 0, "{what}: lamp reaches over the top");
                    assert!(room.floor - 74 >= 0 && room.floor - 74 - 12 >= -12);
                    let (y0, y1) = room.floor_band();
                    assert!(y1 - y0 >= 20.0, "{what}: floor band {y0}..{y1}");
                    assert!(room.base() < room.h);
                    // Houses: inside the room, apart from each other and from the tree and the lamp.
                    let spans: Vec<(i32, i32)> = room.houses.iter().map(House::span).collect();
                    for (i, a) in spans.iter().enumerate() {
                        assert!(a.0 >= 0 && a.1 <= room.w, "{what}: house {i} {a:?} in {}", room.w);
                        for b in &spans[i + 1..] {
                            // Walls 6 pixels apart at least: the roofs, 3 pixels wider each side, stay apart.
                            assert!(b.0 - a.1 >= 6 - 8, "{what}: houses {a:?} and {b:?} touch");
                        }
                        assert!(!overlap(*a, (room.tree_x - 32, room.tree_x + 34)), "{what}: house in the tree");
                        assert!(!overlap(*a, (room.lamp_x - 10, room.lamp_x + 12)), "{what}: house in the lamp");
                        assert!(room.houses[i].y - room.houses[i].h - ROOF_H >= 0);
                    }
                    assert!(room.tree_x + 34 <= room.lamp_x - 10 && room.lamp_x + 12 <= room.w, "{what}: tree {} lamp {} in {}", room.tree_x, room.lamp_x, room.w);
                    // Doors: inside the front, cats pass the round top, no wall above or below that clips.
                    for hs in &room.houses {
                        let (dx, dy, dw, dh) = hs.door();
                        assert!(dx > hs.x + 4 && dx + dw < hs.x + hs.w - 4 && dy > hs.y - hs.h + 10 && dy + dh == hs.y, "{what}: door in its house");
                        assert!(hs.in_door(dx + dw / 2, dy + dh - 1) && !hs.in_door(dx, dy) && !hs.in_door(dx + dw - 1, dy));
                        assert!(dh - dw / 2 >= max_cat_h, "{what}: a cat does not fit the door");
                    }
                    // The cat tree: the platforms cover the post, stay inside the room and clear of the cap.
                    let post = (room.tree_x, room.tree_x + POST_W);
                    for (i, lv) in room.levels.iter().enumerate() {
                        assert!(lv.x0 <= post.0 && lv.x1 >= post.1, "{what}: level {i} misses the post");
                        assert!(lv.x0 >= 0 && lv.x1 <= room.w, "{what}: level {i} leaves the room");
                        assert!(lv.y - 3 - max_up >= 0, "{what}: a cat on level {i} is cut off at the top");
                        assert!(lv.y + LEVEL_H < room.floor + 6);
                        // A cat standing, sitting, lying or stretching on the middle of the level
                        // stays on it, facing either way, and nothing of her is below it.
                        let mid = (lv.x0 + lv.x1) / 2;
                        for sp in &s.looks {
                            for clip in [Clip::Idle, Clip::Itch, Clip::Laying, Clip::Lick1, Clip::Lick2, Clip::Meow, Clip::Sitting, Clip::Sleep1, Clip::Sleep2, Clip::Stretching] {
                                for f in 0..sp.len(clip) {
                                    for left in [false, true] {
                                        let px = &sp.frame(clip, f).px;
                                        let ox = mid - if left { CELL as i32 - 1 - FOOT.0 } else { FOOT.0 };
                                        for y in 0..CELL as i32 {
                                            for x in 0..CELL as i32 {
                                                if px[((y * CELL as i32 + x) * 4 + 3) as usize] >= 128 {
                                                    let tx = ox + if left { CELL as i32 - 1 - x } else { x };
                                                    assert!(tx >= lv.x0 && tx < lv.x1, "{what}: {clip:?} {f} hangs off level {i} at {tx} ({}..{})", lv.x0, lv.x1);
                                                    assert!(y < FOOT.1, "{clip:?} below her feet");
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    assert!(room.levels[0].y != room.levels[1].y && (room.levels[0].y - room.levels[1].y).abs() >= 30);
                    // Furniture: inside the room, apart from each other, the houses, the tree and the lamp.
                    let mut spans: Vec<(i32, i32)> = Vec::new();
                    for &(item, x) in &room.stood {
                        let (iw, ih) = item.size();
                        assert!(x >= 0 && x + iw <= room.w && room.base() - ih >= 0, "{what}: {item:?} leaves the room");
                        spans.push((x, x + iw));
                        for o in room.houses.iter().map(House::span).chain([(room.tree_x - 32, room.tree_x + 34), (room.lamp_x - 10, room.lamp_x + 12)]) {
                            assert!(!overlap((x - 2, x + iw + 2), o) || item == Stood::Lamp && !overlap((x, x + iw), o), "{what}: {item:?} at {x} stands in {o:?}");
                        }
                    }
                    for (i, a) in spans.iter().enumerate() {
                        for b in &spans[i + 1..] {
                            assert!(!overlap(*a, *b), "{what}: furniture overlaps {a:?} {b:?}");
                        }
                    }
                    // Wall pieces: inside the wall, not over each other, not over what stands up into it.
                    let solids = room.solids();
                    for (i, &(item, x, y)) in room.hung.iter().enumerate() {
                        let (iw, ih) = item.size();
                        assert!(x >= 0 && x + iw <= room.w && y >= 0 && y + ih <= room.floor - 4, "{what}: {item:?} at {x},{y} leaves the wall");
                        for &(a, b, top) in &solids {
                            assert!(!(overlap((x, x + iw), (a, b)) && y + ih > top), "{what}: {item:?} at {x},{y} hangs in something standing at {a}..{b} up to {top}");
                        }
                        for &(item2, x2, y2) in &room.hung[i + 1..] {
                            let (w2, h2) = item2.size();
                            assert!(!(overlap((x, x + iw), (x2, x2 + w2)) && overlap((y, y + ih), (y2, y2 + h2))), "{what}: {item:?} and {item2:?} overlap");
                        }
                    }
                    assert!(room.hung.iter().filter(|h| h.0 == Hung::Window).count() >= 1, "{what}: no window");
                    // Rugs and toys on the floor, inside the rugs and the room.
                    for r in &room.rugs {
                        assert!(r[0] >= 0 && r[2] <= room.w && r[1] >= room.floor + 20 && r[3] <= room.h, "{what}: rug {r:?}");
                    }
                    for &(toy, x, y) in &room.toys {
                        let (tw_, th_) = toy.size();
                        assert!(room.rugs.iter().any(|r| x >= r[0] && x + tw_ <= r[2] && y >= r[1] && y + th_ <= r[3]), "{what}: {toy:?} is not on a rug");
                    }
                    // The lamps' light is inside the room.
                    assert!(room.lamps.iter().all(|&l| l > 4 && l < room.w - 4));
                    // The map the host gets: every box has an area and fits the protocol.
                    let map = s.interaction_map(0, 0).unwrap();
                    let report = crate::house_protocol::Report { tick: 1, rooms: vec![crate::house_protocol::Room { id: 1, left: 0, top: 0, right: tw as i32, bottom: th as i32, map: Some(map) }], resident: None };
                    assert_eq!(crate::house_protocol::Report::decode(report.encode()), Some(report), "{what}: the map does not survive the packet");
                    for (i, d) in map.doors.iter().enumerate() {
                        assert!(d[0] >= 0 && d[2] <= (cw * z) as i32 && d[1] >= 0 && d[3] <= (ch * z) as i32, "{what}: door {i} {d:?}");
                        assert_eq!((d[2] - d[0]) % z as i32, 0);
                    }
                    for (i, n) in map.naps.iter().enumerate() {
                        let p = map.platforms[i];
                        assert!(n[0] > p[0] && n[0] < p[2] && n[1] == p[1], "{what}: nap {i} is not on its platform");
                    }
                    assert!(map.post[0] > 0 && map.post[0] < (cw * z) as i32 && map.post[1] < (ch * z) as i32);
                }
            }
        }
    }

    #[test]
    fn cats_pass_through_the_doors_whole() {
        let s = room_for(2560, 1440, 1.0, 1.0);
        let room = s.room.as_ref().unwrap();
        for hs in &room.houses {
            let (dx, _, dw, _) = hs.door();
            for sp in &s.looks {
                for clip in [Clip::Walk, Clip::Run] {
                    for f in 0..sp.len(clip) {
                        for left in [false, true] {
                            // The cat's pixels over the door's columns, at every step of her walk through.
                            for step in -30..30 {
                                let x = dx + dw / 2 + step;
                                let px = &sp.frame(clip, f).px;
                                let ox = x - if left { CELL as i32 - 1 - FOOT.0 } else { FOOT.0 };
                                for sy in 0..CELL as i32 {
                                    for sx in 0..CELL as i32 {
                                        if px[((sy * CELL as i32 + sx) * 4 + 3) as usize] < 128 {
                                            continue;
                                        }
                                        let (tx, ty) = (ox + if left { CELL as i32 - 1 - sx } else { sx }, hs.y - FOOT.1 + sy);
                                        if tx >= dx && tx < dx + dw {
                                            assert!(hs.in_door(tx, ty), "{clip:?} {f} is clipped by the door at {tx},{ty} (step {step})");
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn every_size_draws_the_whole_room_without_gaps() {
        // Draw the room for every size and look for pixels nobody painted: the wall, the floor
        // and everything on them are drawn fully opaque over a magenta start.
        for (tw, th) in [(1920, 1080), (2560, 1440), (3840, 2160), (1366, 768)] {
            for (display, size) in [(1.0, 1.0), (1.5, 1.0), (2.0, 1.0), (1.0, 0.75), (1.0, 1.8)] {
                for hour in [12.0, 23.0] {
                    let mut s = room_for(tw, th, display, size);
                    arrange(&mut s);
                    s.draw(hour);
                    let room = s.room.as_ref().unwrap();
                    let mut bare = Canvas::new(room.w as usize, room.h as usize);
                    bare.px.fill(0);
                    room.draw(&mut bare, hour, 1);
                    assert!(bare.px.chunks_exact(4).all(|p| p[3] == 255), "{tw}x{th} dpi {display} size {size}: unpainted pixels");
                    assert_eq!(s.canvas.px.len(), room.w as usize * room.h as usize * 4);
                    assert!(s.canvas.px.chunks_exact(4).all(|p| p[3] == 255));
                }
            }
        }
    }

    /// Cats spread over the room in typical poses: two on the tree's levels, the rest on the floor.
    fn arrange(s: &mut CatHouse) {
        let room = s.room.as_ref().unwrap();
        let w = room.w as f32;
        let levels: Vec<(f32, f32)> = room.levels.iter().map(|l| (((l.x0 + l.x1) / 2) as f32, l.y as f32)).collect();
        let (y0, y1) = room.floor_band();
        let sts = [St::Lie(1000.0, true), St::Sit(1000.0), St::Walk { tx: 0.0, ty: 0.0, run: false, next: Next::None }, St::Groom(1000.0), St::Meow, St::Idle(1000.0)];
        for (k, p) in s.pets.iter_mut().enumerate() {
            p.behind = None;
            p.level = None;
            p.t = 0.3 + k as f32 * 0.17;
            p.left = k % 2 == 1;
            p.st = sts[k];
            if k < 2 {
                (p.x, p.y) = levels[k];
                p.level = Some(k);
            } else {
                p.x = w * (0.1 + 0.19 * (k - 2) as f32) + 20.0;
                p.y = y0 + (y1 - y0) * (0.25 + 0.4 * ((k * 5) % 3) as f32 / 2.0);
                if let St::Walk { tx, ty, .. } = &mut p.st {
                    (*tx, *ty) = (p.x + 100.0, p.y);
                }
            }
        }
    }

    /// The room as the screen shows it: the picture enlarged by the zoom, cropped to the screen.
    fn screen_png(s: &CatHouse, tw: usize, th: usize) -> Vec<u8> {
        let z = s.zoom as usize;
        let mut out = vec![255u8; tw * th * 4];
        for y in 0..th {
            for x in 0..tw {
                let i = ((y / z) * s.canvas.w + x / z) * 4;
                out[(y * tw + x) * 4..][..4].copy_from_slice(&s.canvas.px[i..i + 4]);
            }
        }
        windmill_cat::png::encode_rgba(tw, th, &out)
    }

    /// With `WM_CATHOUSE_PNG=<folder>` set, writes pictures of the room for several screens, display
    /// scalings and cat sizes. `WM_CATHOUSE_TAG` names the set (before / after).
    #[test]
    fn room_pictures() {
        let Ok(dir) = std::env::var("WM_CATHOUSE_PNG") else { return };
        let tag = std::env::var("WM_CATHOUSE_TAG").unwrap_or_else(|_| "after".into());
        // (width, height, display scaling, cat size, hour)
        let shots: [(u32, u32, f32, f32, f32); 14] = [
            (2560, 1440, 1.0, 1.0, 12.0),
            (2560, 1440, 1.0, 1.0, 23.0),
            (1920, 1080, 1.0, 1.0, 12.0),
            (1920, 1080, 1.0, 1.0, 23.0),
            (3840, 2160, 1.0, 1.0, 12.0),
            (3840, 2160, 2.0, 1.0, 12.0),
            (1920, 1080, 1.5, 1.0, 12.0),
            (2560, 1440, 1.5, 1.0, 12.0),
            (2560, 1440, 1.0, 0.75, 12.0),
            (2560, 1440, 1.0, 1.35, 12.0),
            (2560, 1440, 1.0, 1.8, 12.0),
            (1920, 1080, 1.0, 1.8, 12.0),
            (1920, 1080, 2.0, 1.0, 12.0),
            (1080, 1920, 1.0, 1.0, 12.0),
        ];
        for (tw, th, display, size, hour) in shots {
            let mut s = CatHouse::new(Area { w: tw, h: th, scale: display, hwnd: 0 }).unwrap();
            s.set_cat_size(size);
            arrange(&mut s);
            s.draw(hour);
            let name = format!("{dir}/{tag}-{tw}x{th}-dpi{}-size{}-{}.png", (display * 100.0) as u32, (size * 100.0) as u32, if hour < 18.0 { "day" } else { "night" });
            std::fs::write(name, screen_png(&s, tw as usize, th as usize)).unwrap();
        }
    }
}
