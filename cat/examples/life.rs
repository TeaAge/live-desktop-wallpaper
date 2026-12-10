//! The cat on a pretend desktop, recorded as a GIF (or a timeline of what she does).
//!
//! cargo run --release -p windmill-cat --example life -- out.gif [scenario]
//! Scenarios: play (feather, treat, petting, ball, picked up), laser, mouse, box, day (text
//! timeline), held (picked up by the scruff and carried), sleep (she settles down for a long sleep; a pointer wakes her), moves (a table:
//! how much each personality moves and sleeps; no GIF). CHARACTER=faul|ruhig|neugierig|
//! verspielt|wild|zufall picks the personality, COAT and SEED the cat, LOOK=fell the drawn
//! cat instead of the pixel one. With SHOT=3,9.5 the frames at those seconds are also written as PNG next to `out`.
use windmill_cat::brain::Kind;
use windmill_cat::math::*;
use windmill_cat::mood::Character;
use windmill_cat::raster::Image;
use windmill_cat::rng::Rng;
use windmill_cat::sim::{Cat, Event, Input, Settings};
use windmill_cat::toys::ToyKind;
use windmill_cat::world::{Desk, Monitor, Rect, Window};

const W: usize = 640;
const H: usize = 400;

fn desk() -> Desk {
    Desk {
        monitors: vec![Monitor { rect: Rect::new(0.0, 0.0, W as f32, H as f32), work: Rect::new(0.0, 0.0, W as f32, H as f32 - 28.0), scale: 1.3 }],
        windows: vec![
            Window { id: 1, rect: Rect::new(40.0, 250.0, 300.0, 372.0), foreground: false, caption: 18.0, still: 900.0 },
            Window { id: 2, rect: Rect::new(360.0, 120.0, 610.0, 300.0), foreground: true, caption: 18.0, still: 30.0 },
        ],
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

fn background(d: &Desk) -> Vec<u8> {
    let mut f = vec![0u8; W * H * 4];
    for y in 0..H {
        for x in 0..W {
            let t = y as f32 / H as f32;
            let c = [(40.0 + 30.0 * t) as u8, (70.0 + 40.0 * t) as u8, (110.0 + 30.0 * t) as u8, 255];
            f[(y * W + x) * 4..(y * W + x) * 4 + 4].copy_from_slice(&c);
        }
    }
    // Windows, back to front.
    for w in d.windows.iter().rev() {
        for y in w.rect.t as usize..(w.rect.b as usize).min(H) {
            for x in w.rect.l as usize..(w.rect.r as usize).min(W) {
                let title = (y as f32) < w.rect.t + w.caption;
                let c = if title {
                    if w.foreground {
                        [232, 236, 242, 255]
                    } else {
                        [210, 212, 216, 255]
                    }
                } else {
                    [248, 248, 248, 255]
                };
                f[(y * W + x) * 4..(y * W + x) * 4 + 4].copy_from_slice(&c);
            }
        }
    }
    // Taskbar.
    for y in H - 28..H {
        for x in 0..W {
            f[(y * W + x) * 4..(y * W + x) * 4 + 4].copy_from_slice(&[28, 30, 36, 255]);
        }
    }
    f
}

fn cursor(frame: &mut [u8], p: V2, down: bool) {
    for dy in 0..12i32 {
        for dx in 0..=(dy / 2 + 1) {
            let (x, y) = (p.x as i32 + dx, p.y as i32 + dy);
            if x < 0 || y < 0 || x >= W as i32 || y >= H as i32 {
                continue;
            }
            let edge = dx == 0 || dx == dy / 2 + 1 || dy == 11;
            let c = if edge { [0, 0, 0, 255] } else if down { [255, 220, 120, 255] } else { [255, 255, 255, 255] };
            frame[(y as usize * W + x as usize) * 4..(y as usize * W + x as usize) * 4 + 4].copy_from_slice(&c);
        }
    }
}

/// Eight hours at the computer (mouse, typing, breaks in turn, ten minutes each) on a full HD
/// screen with two windows, eight cats: moving seconds, trips and sleep of one of them.
fn eight_hours(character: Character, seed: u64) -> (f64, u32, f64) {
    let d = Desk {
        monitors: vec![Monitor { rect: Rect::new(0.0, 0.0, 1920.0, 1080.0), work: Rect::new(0.0, 0.0, 1920.0, 1040.0), scale: 2.4 }],
        windows: vec![
            Window { id: 1, rect: Rect::new(200.0, 700.0, 900.0, 1040.0), foreground: false, caption: 31.0, still: 500.0 },
            Window { id: 2, rect: Rect::new(1000.0, 300.0, 1700.0, 900.0), foreground: true, caption: 31.0, still: 20.0 },
        ],
    };
    let dt = 0.05;
    let mut cat = Cat::new(Settings { seed, character, ..Settings::default() }, &d, None, 1_700_000_000.0);
    let mut input = Input { now: 1_700_000_000.0, hour: 9.0, day: 1, cursor: v2(800.0, 500.0), ..Default::default() };
    let mut r = Rng::new(5 + seed);
    let (mut moving, mut trips, mut asleep) = (0.0, 0, 0.0);
    let mut still = 100.0f32;
    for i in 0..(8.0 * 3600.0 / dt) as usize {
        let t = i as f32 * dt;
        input.now += dt as f64;
        input.hour = 9.0 + t / 3600.0;
        match (t / 600.0) as u32 % 3 {
            0 => {
                input.cursor = input.cursor + v2(r.range(-6.0, 6.0), r.range(-4.0, 4.0));
                input.cursor = v2(input.cursor.x.clamp(0.0, 1919.0), input.cursor.y.clamp(0.0, 1079.0));
                (input.idle, input.keys) = (0.0, 100.0);
            }
            1 => (input.idle, input.keys) = (0.0, 0.5),
            _ => (input.idle, input.keys) = (input.idle + dt, 1000.0),
        }
        cat.update(dt, &input);
        if cat.body.busy_moving() {
            moving += dt as f64;
            trips += (still > 2.0) as u32;
            still = 0.0;
        } else {
            still += dt;
        }
        if cat.is_asleep() {
            asleep += dt as f64;
        }
    }
    (moving, trips, asleep)
}

fn moves() {
    println!("personality   moving s/h   trips/h   asleep min/h");
    for character in Character::ALL {
        let runs: Vec<_> = std::thread::scope(|s| {
            let threads: Vec<_> = (1..=8).map(|seed| s.spawn(move || eight_hours(character, seed))).collect();
            threads.into_iter().map(|t| t.join().expect("simulation")).collect()
        });
        let h = 8.0 * runs.len() as f64;
        let sum = runs.iter().fold((0.0, 0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1, a.2 + b.2));
        println!("{:<12}{:>11.1}{:>10.1}{:>15.1}", character.name(), sum.0 / h, sum.1 as f64 / h, sum.2 / h / 60.0);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = args.get(1).cloned().unwrap_or("life.gif".into());
    let scenario = args.get(2).cloned().unwrap_or("play".into());
    let coat = std::env::var("COAT").ok().and_then(|s| s.parse().ok()).unwrap_or(0usize);
    let seed = std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(7u64);
    if scenario == "moves" {
        return moves();
    }
    let d = desk();
    let character = Character::parse(&std::env::var("CHARACTER").unwrap_or_default());
    let pixel = std::env::var("LOOK").map_or(true, |v| v != "fell");
    let settings = Settings { coat, seed, character, pixel, ..Settings::default() };
    let now0 = 1_750_000_000.0;
    let mut cat = Cat::new(settings, &d, None, now0);
    let bg = background(&d);
    let fps = 20.0f32;
    let dt = 1.0 / fps;
    let mut input = Input { now: now0, hour: 19.0, day: 1, cursor: v2(500.0, 340.0), keys: 1e4, idle: 2.0, ..Default::default() };
    let mut frames = Vec::new();
    let mut toy_img = Image::default();
    let mut rng = Rng::new(3);
    let total = match scenario.as_str() {
        "day" => 3600.0 * 3.0,
        "laser" => 40.0,
        "held" => 18.0,
        "sleep" => 70.0,
        "mouse" | "box" => 60.0,
        _ => 75.0,
    };
    let shots: Vec<f32> = std::env::var("SHOT").map(|v| v.split(',').filter_map(|x| x.parse().ok()).collect()).unwrap_or_default();
    let mut last_kind = String::new();
    let mut t = 0.0f32;
    let mut held_ball = false;
    while t < total {
        // The script.
        let at = |a: f32| t >= a && t < a + dt;
        match scenario.as_str() {
            "mouse" => {
                if at(2.0) {
                    cat.event(Event::Play(ToyKind::Mouse), &input);
                }
            }
            "box" => {
                if at(2.0) {
                    cat.event(Event::Play(ToyKind::Cardbox), &input);
                }
            }
            "play" => {
                if at(2.0) {
                    cat.event(Event::Play(ToyKind::Feather), &input);
                }
                if (2.0..24.0).contains(&t) {
                    // Dangle it near the floor, then twitch it about.
                    let k = t - 2.0;
                    let x = 320.0 + (k * 0.55).sin() * 220.0 + (k * 2.3).sin() * 20.0;
                    let y = 300.0 + (k * 0.9).sin() * 25.0;
                    input.cursor = v2(x, y);
                }
                if at(24.0) {
                    cat.event(Event::StopPlay, &input);
                    input.cursor = v2(cat.pos().x + 60.0, 300.0);
                }
                if at(26.0) {
                    cat.event(Event::Treat, &input);
                }
                if (40.0..50.0).contains(&t) {
                    // Stroke her back, slowly.
                    let p = cat.pos();
                    let s = cat.placement().scale;
                    input.cursor = v2(p.x + (t * 1.6).sin() * 12.0 * s, p.y - 22.0 * s);
                }
                if at(51.0) {
                    input.cursor = v2(cat.pos().x, 200.0);
                    cat.event(Event::Play(ToyKind::Ball), &input);
                }
                if at(53.0) || at(61.0) {
                    // Pick the ball up and throw it.
                    if let Some(b) = cat.toys.iter().find(|b| b.kind == ToyKind::Ball) {
                        input.cursor = b.pos;
                        let id = b.id;
                        cat.event(Event::ToyPress(id), &input);
                        held_ball = true;
                    }
                }
                if held_ball && ((53.0..53.6).contains(&t) || (61.0..61.6).contains(&t)) {
                    input.cursor = input.cursor + v2(-14.0, -6.0);
                }
                if held_ball && (at(53.6) || at(61.6)) {
                    if let Some(b) = cat.toys.iter().find(|b| b.kind == ToyKind::Ball) {
                        let id = b.id;
                        cat.event(Event::ToyRelease(id), &input);
                    }
                    held_ball = false;
                    input.cursor = v2(560.0, 200.0);
                }
                if at(68.0) {
                    cat.event(Event::StopPlay, &input);
                    let p = cat.pos();
                    let s = cat.placement().scale;
                    input.cursor = v2(p.x + 8.0 * s, p.y - 25.0 * s);
                    input.button = true;
                    cat.event(Event::Press(input.cursor), &input);
                }
                if (68.0..71.0).contains(&t) {
                    input.cursor = input.cursor + v2(1.5, -2.5);
                }
                if at(71.0) {
                    input.button = false;
                    cat.event(Event::Release(input.cursor), &input);
                }
            }
            "held" => {
                // Picked up by the scruff, carried about with a jerk or two, then put down.
                if at(3.0) {
                    let p = cat.pos();
                    let s = cat.placement().scale;
                    input.cursor = v2(p.x + 8.0 * s, p.y - 25.0 * s);
                    input.button = true;
                    cat.event(Event::Press(input.cursor), &input);
                }
                if (3.0..5.0).contains(&t) {
                    input.cursor = input.cursor + v2(0.0, -1.5);
                }
                if (6.0..6.4).contains(&t) {
                    input.cursor = input.cursor + v2(9.0, 0.0);
                }
                if (8.0..8.4).contains(&t) {
                    input.cursor = input.cursor + v2(-9.0, 0.0);
                }
                if (10.0..13.0).contains(&t) {
                    input.cursor = input.cursor + v2((t * 4.0).sin() * 3.0, 0.0);
                }
                if at(15.0) {
                    input.button = false;
                    cat.event(Event::Release(input.cursor), &input);
                }
            }
            "sleep" => {
                input.cursor = v2(20.0, 20.0);
                if at(1.0) {
                    cat.suggest(Kind::Sleep);
                }
                if (50.0..53.0).contains(&t) {
                    // The pointer brushes over her.
                    let s = cat.placement().scale;
                    input.cursor = v2(cat.pos().x + (t * 5.0).sin() * 4.0 * s, cat.pos().y - 6.0 * s);
                }
            }
            "laser" => {
                if at(1.0) {
                    cat.event(Event::Play(ToyKind::Laser), &input);
                }
                let k = t;
                input.cursor = v2(320.0 + (k * 0.4).sin() * 260.0, 362.0 - ((k * 0.7).sin().max(0.0)) * 90.0);
            }
            _ => {
                input.cursor = input.cursor + v2(rng.range(-3.0, 3.0), rng.range(-2.0, 2.0));
                input.cursor = v2(input.cursor.x.clamp(0.0, W as f32 - 1.0), input.cursor.y.clamp(0.0, H as f32 - 1.0));
                input.keys = if (t / 600.0) as i32 % 2 == 0 { 0.5 } else { 1e4 };
            }
        }
        input.now += dt as f64;
        input.hour = 19.0 + t / 3600.0;
        cat.update(dt, &input);
        let kind = format!("{:?}", cat.activity());
        if kind != last_kind {
            eprintln!("{:7.1}s  {:<10} energy {:.2} play {:.2} affection {:.0} hurt {:.0}", t, kind, cat.needs.energy, cat.needs.play, cat.mood.affection, cat.mood.hurt);
            last_kind = kind;
        }
        if scenario != "day" {
            let mut frame = bg.clone();
            let op = cat.opacity();
            let world_toys: Vec<_> = cat.toys.clone();
            if let Some((img, at)) = cat.render() {
                let img = img.clone();
                blend(&mut frame, &img, at, op);
            }
            for toy in &world_toys {
                let at = toy.render(&mut toy_img, cat.placement().scale);
                blend(&mut frame, &toy_img, at, 1.0);
            }
            cursor(&mut frame, input.cursor, input.button);
            if shots.iter().any(|&s| t >= s && t < s + dt) {
                // Doubled in size, to look at the pixels.
                let mut big = vec![0u8; W * 2 * H * 2 * 4];
                for y in 0..H * 2 {
                    for x in 0..W * 2 {
                        let (s, d) = (((y / 2) * W + x / 2) * 4, (y * W * 2 + x) * 4);
                        big[d..d + 4].copy_from_slice(&frame[s..s + 4]);
                    }
                }
                let name = format!("{}_{:.1}.png", out.trim_end_matches(".gif"), t);
                std::fs::write(name, windmill_cat::png::encode_rgba(W * 2, H * 2, &big)).unwrap();
            }
            frames.push(frame);
        }
        t += dt;
    }
    if !frames.is_empty() {
        let step = std::env::var("STEP").ok().and_then(|s| s.parse().ok()).unwrap_or(1usize);
        let picked: Vec<Vec<u8>> = frames.into_iter().step_by(step).collect();
        std::fs::write(&out, windmill_cat::gif::encode(W, H, &picked, (100.0 / fps * step as f32) as u16)).unwrap();
        eprintln!("{} frames written", picked.len());
    }
}
