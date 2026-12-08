//! The cat in a cat-themed wallpaper with a fake scene map: two houses, a tree with levels, a
//! scratching post, a bed and a resident animal. The map appears after a few seconds (she is
//! happy), and she then uses it. Needs no Windows.
//!
//! cargo run --release -p windmill-cat --example home -- out [scenario]
//!   writes out.gif and out.png (a contact sheet of the moments that matter)
//! Scenarios: show (default, four minutes), day (three hours, text timeline only), gone (the map
//! disappears after a minute: she goes back to the taskbar).
//! Env: SEED, COAT, STEP (keep every n-th frame in the GIF).
use windmill_cat::brain::Kind;
use windmill_cat::math::*;
use windmill_cat::raster::Image;
use windmill_cat::scene::*;
use windmill_cat::sim::{Cat, Input, Settings};
use windmill_cat::world::{Desk, Monitor, Rect};

const W: usize = 640;
const H: usize = 400;
const FLOOR: f32 = 372.0;

fn desk() -> Desk {
    Desk { monitors: vec![Monitor { rect: Rect::new(0.0, 0.0, W as f32, H as f32), work: Rect::new(0.0, 0.0, W as f32, FLOOR), scale: 1.3 }], windows: vec![] }
}

fn map() -> SceneMap {
    SceneMap {
        houses: vec![
            House { id: 1, entrance: v2(165.0, FLOOR), door: Rect::new(128.0, FLOOR - 40.0, 152.0, FLOOR), inside: Rect::new(40.0, FLOOR - 70.0, 152.0, FLOOR) },
            House { id: 2, entrance: v2(465.0, FLOOR), door: Rect::new(488.0, FLOOR - 40.0, 512.0, FLOOR), inside: Rect::new(488.0, FLOOR - 70.0, 600.0, FLOOR) },
        ],
        posts: vec![Post { id: 1, at: v2(240.0, FLOOR), height: 62.0 }],
        // The tree: three levels.
        ledges: vec![Ledge { id: 1, x0: 280.0, x1: 410.0, y: FLOOR - 62.0 }, Ledge { id: 2, x0: 300.0, x1: 400.0, y: FLOOR - 122.0 }, Ledge { id: 3, x0: 270.0, x1: 360.0, y: FLOOR - 180.0 }],
        beds: vec![Bed { id: 1, at: v2(370.0, FLOOR - 122.0) }],
        residents: vec![Resident { id: 1, at: v2(420.0, FLOOR), dir: -1.0, scale: 1.3, asleep: false }],
    }
}

fn rect(f: &mut [u8], r: Rect, c: [u8; 4]) {
    for y in (r.t.max(0.0) as usize)..(r.b.min(H as f32) as usize) {
        for x in (r.l.max(0.0) as usize)..(r.r.min(W as f32) as usize) {
            f[(y * W + x) * 4..(y * W + x) * 4 + 4].copy_from_slice(&c);
        }
    }
}

fn blend(frame: &mut [u8], img: &Image, at: (i32, i32), opacity: f32) {
    for y in 0..img.h {
        for x in 0..img.w {
            let (sx, sy) = (at.0 + x as i32, at.1 + y as i32);
            if sx < 0 || sy < 0 || sx >= W as i32 || sy >= H as i32 {
                continue;
            }
            let s = &img.px[(y * img.w + x) * 4..(y * img.w + x) * 4 + 4];
            let a = (s[3] as f32 * opacity) as u32;
            let d = &mut frame[(sy as usize * W + sx as usize) * 4..(sy as usize * W + sx as usize) * 4 + 4];
            let o = |v: u8| (v as f32 * opacity) as u32;
            d[0] = (o(s[2]) + d[0] as u32 * (255 - a) / 255).min(255) as u8;
            d[1] = (o(s[1]) + d[1] as u32 * (255 - a) / 255).min(255) as u8;
            d[2] = (o(s[0]) + d[2] as u32 * (255 - a) / 255).min(255) as u8;
        }
    }
}

/// The wallpaper behind the cat, and what stands in front of her (house walls).
fn back(m: Option<&SceneMap>) -> Vec<u8> {
    let mut f = vec![0u8; W * H * 4];
    for y in 0..H {
        for x in 0..W {
            let t = y as f32 / H as f32;
            f[(y * W + x) * 4..(y * W + x) * 4 + 4].copy_from_slice(&[(60.0 + 40.0 * t) as u8, (90.0 + 50.0 * t) as u8, (140.0 + 30.0 * t) as u8, 255]);
        }
    }
    rect(&mut f, Rect::new(0.0, FLOOR, W as f32, H as f32), [28, 30, 36, 255]);
    let Some(m) = m else { return f };
    rect(&mut f, Rect::new(318.0, FLOOR - 190.0, 334.0, FLOOR), [110, 78, 52, 255]);
    for l in &m.ledges {
        rect(&mut f, Rect::new(l.x0, l.y, l.x1, l.y + 6.0), [150, 108, 70, 255]);
    }
    for p in &m.posts {
        rect(&mut f, Rect::new(p.at.x - 5.0, p.at.y - p.height, p.at.x + 5.0, p.at.y), [200, 170, 110, 255]);
        rect(&mut f, Rect::new(p.at.x - 18.0, p.at.y - 4.0, p.at.x + 18.0, p.at.y), [130, 100, 70, 255]);
    }
    for b in &m.beds {
        rect(&mut f, Rect::new(b.at.x - 16.0, b.at.y - 5.0, b.at.x + 16.0, b.at.y), [180, 70, 80, 255]);
    }
    for h in &m.houses {
        rect(&mut f, h.inside, [30, 24, 22, 255]);
    }
    f
}

fn front(frame: &mut [u8], m: &SceneMap, residents: bool) {
    for h in &m.houses {
        // Walls either side of the door, and the roof.
        let (i, d) = (h.inside, h.door);
        rect(frame, Rect::new(i.l, i.t, d.l, i.b), [190, 150, 110, 255]);
        rect(frame, Rect::new(d.r, i.t, i.r, i.b), [190, 150, 110, 255]);
        rect(frame, Rect::new(d.l, i.t, d.r, d.t), [190, 150, 110, 255]);
        rect(frame, Rect::new(i.l - 6.0, i.t - 8.0, i.r + 6.0, i.t), [140, 70, 60, 255]);
    }
    if residents {
        for r in &m.residents {
            rect(frame, Rect::new(r.at.x - 22.0, r.at.y - 26.0, r.at.x + 22.0, r.at.y), [150, 110, 70, 255]);
            rect(frame, Rect::new(r.at.x - 30.0 * r.dir.signum().max(0.0) - 4.0, r.at.y - 38.0, r.at.x - 30.0 * r.dir.signum().max(0.0) + 12.0, r.at.y - 20.0), [150, 110, 70, 255]);
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = args.get(1).cloned().unwrap_or("home".into());
    let scenario = args.get(2).cloned().unwrap_or("show".into());
    let seed = std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(6u64);
    let coat = std::env::var("COAT").ok().and_then(|s| s.parse().ok()).unwrap_or(0usize);
    let d = desk();
    let now0 = 1_750_000_000.0;
    let mut cat = Cat::new(Settings { seed, coat, ..Settings::default() }, &d, None, now0);
    cat.body.pos.x = 60.0;
    let day = scenario == "day";
    let total = match scenario.as_str() {
        "day" => 3.0 * 3600.0,
        "gone" => 150.0,
        _ => 230.0,
    };
    let fps = 20.0f32;
    let dt = 1.0 / fps;
    let mut input = Input { now: now0, hour: 15.0, day: 1, cursor: v2(610.0, 30.0), keys: 1e4, idle: 5.0, ..Default::default() };
    let bg_plain = back(None);
    let bg_scene = back(Some(&map()));
    let scene = map();
    let mut frames: Vec<Vec<u8>> = Vec::new();
    let mut moments: Vec<usize> = Vec::new();
    let mut counts = std::collections::BTreeMap::<&'static str, u32>::new();
    let mut last = Kind::Rest;
    let mut last_depth = 0.0f32;
    let mut t = 0.0f32;
    let mut n = 0usize;
    let mut shown = false;
    while t < total {
        // The scene appears after 4 seconds (and, in "gone", disappears after a minute).
        let want = t >= 4.0 && !(scenario == "gone" && t >= 60.0);
        if want != shown {
            shown = want;
            cat.set_scene(if want { Some(scene.clone()) } else { None });
            eprintln!("{:8.1}s  -- scene {} --", t, if want { "appears" } else { "gone" });
        }
        input.now += dt as f64;
        input.hour = 15.0 + t / 3600.0;
        cat.update(dt, &input);
        let k = cat.activity();
        let depth = cat.shelter().map_or(0.0, |s| s.depth);
        if k != last {
            let tag = k.name();
            if matches!(k, Kind::Happy | Kind::House | Kind::Scratch | Kind::Perch | Kind::Nose | Kind::Approach | Kind::Notice | Kind::Nap) {
                *counts.entry(tag).or_default() += 1;
            }
            if !day || matches!(k, Kind::Happy | Kind::House | Kind::Scratch | Kind::Perch) {
                eprintln!("{:8.1}s  {:<9} at x {:4.0} y {:4.0}  shelter {:?}", t, tag, cat.pos().x, cat.pos().y, cat.shelter().map(|s| (s.house, (s.depth * 100.0).round() / 100.0)));
            }
            if !day && matches!(k, Kind::Happy | Kind::House | Kind::Scratch | Kind::Perch | Kind::Nose) {
                moments.push(n + 25);
            }
            last = k;
        }
        if !day && last_depth < 0.35 && (0.35..0.9).contains(&depth) {
            moments.push(n + 2);
        }
        if !day && last_depth > 0.9 && depth <= 0.9 && depth > 0.3 {
            moments.push(n);
        }
        if !day && n.is_multiple_of(40) {
            if let Some(sh) = cat.shelter() {
                eprintln!("{:8.1}s    in house {} depth {:.2} at x {:.0}", t, sh.house, sh.depth, cat.pos().x);
            }
        }
        last_depth = depth;
        if !day {
            let mut frame = if shown { bg_scene.clone() } else { bg_plain.clone() };
            let op = cat.opacity();
            let sh = cat.shelter();
            if let Some((img, at)) = cat.render() {
                let mut img = img.clone();
                if let (Some(s), Some(m)) = (sh, cat.scene()) {
                    m.hide_inside(s.house, &mut img, at);
                }
                blend(&mut frame, &img, at, op);
            }
            if shown {
                front(&mut frame, &scene, true);
            }
            frames.push(frame);
        }
        t += dt;
        n += 1;
    }
    eprintln!("started: {counts:?}");
    eprintln!("favourite house: {:?}", cat.habits().favourite());
    if day {
        return;
    }
    let step = std::env::var("STEP").ok().and_then(|s| s.parse().ok()).unwrap_or(2usize);
    let picked: Vec<Vec<u8>> = frames.iter().step_by(step).cloned().collect();
    std::fs::write(format!("{out}.gif"), windmill_cat::gif::encode(W, H, &picked, (100.0 / fps * step as f32) as u16)).unwrap();
    moments.sort_unstable();
    moments.dedup();
    moments.retain(|&m| m < frames.len());
    let want = 12usize;
    let chosen: Vec<usize> = if moments.len() <= want { moments.clone() } else { (0..want).map(|i| moments[i * moments.len() / want]).collect() };
    let (cols, cw, ch) = (2usize, W / 2, 140usize);
    let rows = chosen.len().div_ceil(cols).max(1);
    let mut sheet = vec![30u8; cols * cw * rows * ch * 4];
    for (k, &fi) in chosen.iter().enumerate() {
        let f = &frames[fi];
        // Half size, the lower part of the screen (where the scene is): y from 120 down.
        let (cx, cy) = ((k % cols) * cw, (k / cols) * ch);
        for y in 0..ch {
            for x in 0..cw {
                let (sx, sy) = (x * 2, 120 + y * 2);
                let src = (sy * W + sx) * 4;
                let dst = ((cy + y) * cols * cw + cx + x) * 4;
                sheet[dst..dst + 4].copy_from_slice(&f[src..src + 4]);
            }
        }
    }
    std::fs::write(format!("{out}.png"), windmill_cat::png::encode_rgba(cols * cw, rows * ch, &sheet)).unwrap();
    eprintln!("{} frames, {} moments on the sheet", picked.len(), chosen.len());
}
