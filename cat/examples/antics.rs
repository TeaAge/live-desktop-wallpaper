//! The newer behaviours, one row each on a contact sheet (PNG): tail chase, roll over, spook,
//! shake (head, body, sneeze, nose lick) and lookout. Frames are spread over the time she does it.
//!
//! cargo run --release -p windmill-cat --example antics -- out.png [kind,kind,…]
//! Env: SEED, COAT, LOOK=drawn (default: the drawn cat, which shows everything the rig can do)
//! or LOOK=pixel (the pixel-art look), FRAMES (per row, default 8), ONLY_GIF=out.gif (also write
//! the first selected kind as an animation).
use windmill_cat::brain::Kind;
use windmill_cat::math::*;
use windmill_cat::raster::Image;
use windmill_cat::sim::{Cat, Input, Settings};
use windmill_cat::world::{Desk, Monitor, Rect};

const W: usize = 480;
const H: usize = 240;
const FLOOR: f32 = 214.0;

fn desk() -> Desk {
    Desk { monitors: vec![Monitor { rect: Rect::new(0.0, 0.0, W as f32, H as f32), work: Rect::new(0.0, 0.0, W as f32, FLOOR), scale: 2.4 }], windows: vec![] }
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

fn background() -> Vec<u8> {
    let mut f = vec![0u8; W * H * 4];
    for y in 0..H {
        for x in 0..W {
            let t = y as f32 / H as f32;
            let c = if (y as f32) >= FLOOR { [28, 30, 36, 255] } else { [(70.0 + 30.0 * t) as u8, (100.0 + 40.0 * t) as u8, (140.0 + 30.0 * t) as u8, 255] };
            f[(y * W + x) * 4..(y * W + x) * 4 + 4].copy_from_slice(&c);
        }
    }
    f
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = args.get(1).cloned().unwrap_or("antics.png".into());
    let kinds: Vec<Kind> = match args.get(2) {
        Some(list) => list.split(',').filter_map(Kind::from_name).collect(),
        None => vec![Kind::TailChase, Kind::Roll, Kind::Spook, Kind::Shake, Kind::Lookout],
    };
    let seed = std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(4u64);
    let coat = std::env::var("COAT").ok().and_then(|s| s.parse().ok()).unwrap_or(0usize);
    let pixel = std::env::var("LOOK").map(|l| l == "pixel").unwrap_or(false);
    let per_row = std::env::var("FRAMES").ok().and_then(|s| s.parse().ok()).unwrap_or(8usize);
    let gif = std::env::var("ONLY_GIF").ok();
    let d = desk();
    let bg = background();
    let (cw, ch) = (200usize, 150usize);
    let mut sheet = vec![30u8; per_row * cw * kinds.len() * ch * 4];
    let now0 = 1_750_000_000.0;
    for (row, &kind) in kinds.iter().enumerate() {
        let mut cat = Cat::new(Settings { seed, coat, pixel, ..Settings::default() }, &d, None, now0);
        cat.body.pos.x = 240.0;
        let mut input = Input { now: now0, hour: 15.0, day: 1, cursor: v2(460.0, 20.0), keys: 1e4, idle: 5.0, ..Default::default() };
        let dt = 1.0 / 25.0;
        // Settle first, then ask.
        for _ in 0..50 {
            input.now += dt as f64;
            cat.update(dt, &input);
        }
        cat.suggest(kind);
        let mut frames: Vec<(Vec<u8>, V2)> = Vec::new();
        let mut started = false;
        let mut after = 0;
        for i in 0..(25 * 40) {
            input.now += dt as f64;
            cat.update(dt, &input);
            let on = cat.activity() == kind;
            if std::env::var("TRACE").is_ok() && i % 5 == 0 {
                eprintln!("{:5.2}s {}", i as f32 * dt, cat.activity().name());
            }
            started |= on;
            if started && !on {
                after += 1;
            }
            if started && after > 30 {
                break;
            }
            if started || i > 25 * 30 {
                let mut frame = bg.clone();
                let op = cat.opacity();
                if let Some((img, at)) = cat.render() {
                    let img = img.clone();
                    blend(&mut frame, &img, at, op);
                }
                if std::env::var("TRACE").is_ok() {
                    if let Some((prev, _)) = frames.last() {
                        let diff = frame.iter().zip(prev.iter()).filter(|(a, b)| a != b).count() / 4;
                        eprintln!("   frame {:3} changed pixels {diff}", frames.len());
                    }
                }
                frames.push((frame, cat.pos()));
            }
        }
        eprintln!("{:<10} {:5.1} s, {} frames", kind.name(), frames.len() as f32 / 25.0, frames.len());
        if let (Some(path), 0) = (&gif, row) {
            let all: Vec<Vec<u8>> = frames.iter().map(|f| f.0.clone()).collect();
            std::fs::write(path, windmill_cat::gif::encode(W, H, &all, 4)).unwrap();
        }
        if let Some((a, b)) = std::env::var("SPAN").ok().and_then(|v| v.split_once(':').map(|(a, b)| (a.parse::<usize>().unwrap_or(0), b.parse::<usize>().unwrap_or(usize::MAX)))) {
            let b = b.min(frames.len());
            frames = frames[a.min(b)..b].to_vec();
        }
        if frames.is_empty() {
            continue;
        }
        for k in 0..per_row {
            let (f, pos) = &frames[(k * frames.len() / per_row).min(frames.len() - 1)];
            let left = (pos.x as usize).saturating_sub(cw / 2).min(W - cw);
            let top = (FLOOR as usize + 12).saturating_sub(ch);
            for y in 0..ch {
                for x in 0..cw {
                    let src = ((top + y) * W + left + x) * 4;
                    let dst = ((row * ch + y) * per_row * cw + k * cw + x) * 4;
                    sheet[dst..dst + 4].copy_from_slice(&f[src..src + 4]);
                }
            }
        }
    }
    std::fs::write(&out, windmill_cat::png::encode_rgba(per_row * cw, kinds.len() * ch, &sheet)).unwrap();
}
