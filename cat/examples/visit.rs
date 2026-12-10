//! A visit, offline: a guest arrives next to the cat that lives here, they meet, the guest leaves.
//! cargo run --release -p windmill-cat --example visit -- out [friend|stranger|hedgehog|robin|butterfly|snail|firefly|ladybird] [seed]
//! Writes `out.png`, a contact sheet of twelve moments, and prints what both did when.
//! LOOK=fell draws the cats in the drawn look.

use windmill_cat::brain::Kind;
use windmill_cat::guest::{Guest, Home, Schedule, Who};
use windmill_cat::math::*;
use windmill_cat::png;
use windmill_cat::raster::Image;
use windmill_cat::sim::{Cat, Input, Settings};
use windmill_cat::world::{Desk, Monitor, Rect, Window};

const W: usize = 1920;
const H: usize = 1080;
const NOW: f64 = 1_700_000_000.0;

fn blend(frame: &mut [u8], img: &Image, at: (i32, i32), opacity: f32) {
    for y in 0..img.h {
        for x in 0..img.w {
            let p = &img.px[(y * img.w + x) * 4..][..4];
            let (tx, ty) = (at.0 + x as i32, at.1 + y as i32);
            if p[3] == 0 || tx < 0 || ty < 0 || tx as usize >= W || ty as usize >= H {
                continue;
            }
            let d = &mut frame[(ty as usize * W + tx as usize) * 4..][..3];
            let a = (p[3] as f32 * opacity) as u32;
            for c in 0..3 {
                d[c] = ((p[2 - c] as f32 * opacity) as u32 + d[c] as u32 * (255 - a) / 255).min(255) as u8;
            }
        }
    }
}

fn background(night: bool) -> Vec<u8> {
    let mut b = vec![0u8; W * H * 4];
    for y in 0..H {
        for x in 0..W {
            let k = if night { 52 } else { 188 } - (y * 40 / H) as u8 / if night { 4 } else { 1 };
            let mut c = [k, k + 6, k + 18, 255];
            // The window and the taskbar.
            if (300..900).contains(&x) && (600..1040).contains(&y) {
                c = if y < 632 { [70, 90, 140, 255] } else { [240, 240, 244, 255] };
            }
            if y >= 1040 {
                c = [30, 32, 40, 255];
            }
            b[(y * W + x) * 4..][..4].copy_from_slice(&c);
        }
    }
    b
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let out = args.get(1).cloned().unwrap_or_else(|| "visit".into());
    let who = match args.get(2).map(String::as_str) {
        Some("stranger") => Who::Stranger,
        Some("hedgehog") => Who::Hedgehog,
        Some("robin") => Who::Robin,
        Some("butterfly") => Who::Butterfly,
        Some("snail") => Who::Snail,
        Some("firefly") => Who::Firefly,
        Some("ladybird") => Who::Ladybird,
        _ => Who::Friend(0),
    };
    let seed: u64 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(1);
    let desk = Desk {
        monitors: vec![Monitor { rect: Rect::new(0.0, 0.0, W as f32, H as f32), work: Rect::new(0.0, 0.0, W as f32, 1040.0), scale: 2.4 }],
        windows: vec![Window { id: 1, rect: Rect::new(300.0, 600.0, 900.0, 1040.0), foreground: false, caption: 31.0, still: 500.0 }],
    };
    // LOOK=fell: the drawn cat instead of the pixel one.
    let pixel = std::env::var("LOOK").map(|v| v != "fell").unwrap_or(true);
    let settings = Settings { seed: if seed > 100 { seed } else { 3 }, coat: 2, pixel, ..Settings::default() };
    let mut host = Cat::new(settings.clone(), &desk, None, NOW);
    host.id = 1;
    let mut schedule = Schedule::new(seed, 1);
    let critter_visit = matches!(who, Who::Hedgehog | Who::Robin | Who::Butterfly | Who::Snail | Who::Firefly | Who::Ladybird);
    let invitation = schedule.invite(who);
    let mut guest = Guest::arrive(invitation, Home { settings: &settings, desk: &desk, at: host.pos(), now: NOW }, None);
    // A firefly comes late at night: a dark desktop.
    let night = matches!(who, Who::Firefly);
    let mut input = Input { now: NOW, hour: if night { 23.0 } else { 15.0 }, day: 1, cursor: v2(1800.0, 60.0), keys: 1e4, idle: 5.0, ..Default::default() };
    let dt = 1.0 / 30.0;
    let bg = background(night);
    // Every second of the visit as a frame, kept small by cropping around the two animals.
    let mut frames: Vec<(f32, Vec<u8>, i32, i32)> = Vec::new();
    let (mut last_host, mut last_guest) = (String::new(), String::new());
    let mut t = 0.0f32;
    while !guest.gone() && t < 900.0 {
        input.now += f64::from(dt);
        t += dt;
        host.set_peers(guest.peer().into_iter().collect());
        host.set_sighting(guest.sighting());
        host.update(dt, &input);
        if host.take_poke() {
            guest.poke();
            println!("{t:7.1}s  paw reaches the guest");
        }
        guest.update(dt, &input, &[host.peer()]);
        let (h, g) = (format!("{:?}", host.activity()), guest.cat().map_or(String::new(), |c| format!("{:?}", c.activity())));
        if h != last_host {
            println!("{t:7.1}s  host: {h}");
            last_host = h;
        }
        if g != last_guest {
            println!("{t:7.1}s  guest: {g}");
            last_guest = g;
        }
        // Dense frames in the first seconds, then every few.
        let critter = guest.cat().is_none();
        let keep = critter && t < 60.0 && (t * 30.0) as u32 % 45 == 0 || t < 3.0 && (t * 30.0) as u32 % 15 == 0 || guest.cat().is_some_and(|c| c.making_an_entrance()) && guest.leaving() && (t * 30.0) as u32 % 30 == 0 || (t * 30.0) as u32 % 300 == 0;
        if keep {
            let mut f = bg.clone();
            let mut centre = host.pos().x as i32;
            let mut feet = host.pos().y.max(guest.cat().map_or(0.0, |_| 1040.0)) as i32;
            let hop = host.opacity();
            if let Some((img, at)) = host.render() {
                blend(&mut f, img, at, hop);
            }
            let gop = guest.opacity();
            let entering = guest.leaving() && guest.cat().is_some_and(|c| c.making_an_entrance());
            if let Some((img, at)) = guest.render() {
                blend(&mut f, img, at, gop);
                let mid = at.0 + img.w as i32 / 2;
                // Entering and leaving: the edge is what matters.
                centre = if !critter && (t < 4.0 || entering) { mid } else { (centre + mid) / 2 };
                feet = feet.max(at.1 + img.h as i32).min(1040);
            }
            frames.push((t, f, centre, feet));
        }
    }
    println!("{t:7.1}s  the visit is over");
    // Twelve of them, spread evenly, always with the first ones.
    let want = 8usize.min(frames.len());
    if critter_visit { let until = if matches!(who, Who::Snail) { 60.0 } else { 24.0 }; frames.retain(|f| f.0 < until); }
    let n = frames.len();
    let chosen: Vec<usize> = if n <= want { (0..n).collect() } else { (0..want).map(|i| if i < 3 { i } else if i + 2 >= want { n - (want - i) } else { 3 + (i - 3) * (n - 5) / (want - 5) }).collect() };
    let (cw, ch) = (1500usize, 520usize);
    let (cols, rows) = (1usize, chosen.len());
    let mut sheet = vec![0u8; cols * cw * rows * ch * 4];
    for (k, &fi) in chosen.iter().enumerate() {
        let (time, f, centre, feet) = &frames[fi];
        let left = (*centre - cw as i32 / 2).clamp(0, (W - cw) as i32) as usize;
        let (cx, cy) = ((k % cols) * cw, (k / cols) * ch);
        for y in 0..ch {
            let sy = ((*feet).max(0) as usize + 30 + y).saturating_sub(ch).min(H - 1);
            for x in 0..cw {
                let dst = ((cy + y) * cols * cw + cx + x) * 4;
                sheet[dst..dst + 4].copy_from_slice(&f[(sy * W + left + x) * 4..][..4]);
            }
        }
        println!("sheet {k}: {time:.1}s centre {centre} feet {feet}");
    }
    std::fs::write(format!("{out}.png"), png::encode_rgba(cols * cw, rows * ch, &sheet))?;
    let _ = Kind::Rest;
    Ok(())
}
