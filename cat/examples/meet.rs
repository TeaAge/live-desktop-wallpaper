//! Two cats meeting on a pretend desktop: a text timeline of what each one does towards the
//! other, a GIF, and a contact sheet (PNG) of the moments that matter.
//!
//! cargo run --release -p windmill-cat --example meet -- out [scenario]
//!   writes out.gif and out.png (the sheet)
//! Scenarios: strangers (default), friends, nap / groom / chase (friends napping together,
//! washing each other, a play chase; 45 s), grumpy (the second cat wants her peace), day
//! (three hours, text timeline only: how bonds grow and what kinds of meetings happen).
//! Env: SEED (first cat's seed), STEP (keep every n-th frame in the GIF).
use windmill_cat::brain::Kind;
use windmill_cat::group::Group;
use windmill_cat::math::*;
use windmill_cat::raster::Image;
use windmill_cat::sim::{Input, Settings};
use windmill_cat::social::{Gesture, NOTICE_RANGE};
use windmill_cat::world::{Desk, Monitor, Rect, Window};

const W: usize = 640;
const H: usize = 400;

fn desk() -> Desk {
    Desk {
        monitors: vec![Monitor { rect: Rect::new(0.0, 0.0, W as f32, H as f32), work: Rect::new(0.0, 0.0, W as f32, H as f32 - 28.0), scale: 1.3 }],
        windows: vec![Window { id: 1, rect: Rect::new(60.0, 290.0, 260.0, 372.0), foreground: false, caption: 18.0, still: 900.0 }],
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
            f[(y * W + x) * 4..(y * W + x) * 4 + 4].copy_from_slice(&[(40.0 + 30.0 * t) as u8, (70.0 + 40.0 * t) as u8, (110.0 + 30.0 * t) as u8, 255]);
        }
    }
    for w in d.windows.iter().rev() {
        for y in w.rect.t as usize..(w.rect.b as usize).min(H) {
            for x in w.rect.l as usize..(w.rect.r as usize).min(W) {
                let c = if (y as f32) < w.rect.t + w.caption { [210, 212, 216, 255] } else { [248, 248, 248, 255] };
                f[(y * W + x) * 4..(y * W + x) * 4 + 4].copy_from_slice(&c);
            }
        }
    }
    for y in H - 28..H {
        for x in 0..W {
            f[(y * W + x) * 4..(y * W + x) * 4 + 4].copy_from_slice(&[28, 30, 36, 255]);
        }
    }
    f
}

fn label(k: Kind, g: Gesture) -> String {
    match g.target() {
        Some(t) => format!("{} -> {t}", k.name()),
        None => k.name().to_string(),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = args.get(1).cloned().unwrap_or("meet".into());
    let scenario = args.get(2).cloned().unwrap_or("strangers".into());
    let seed = std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(11u64);
    let d = desk();
    let now0 = 1_750_000_000.0 + std::env::var("OFFSET").ok().and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
    // What each remembers about the other: (familiarity, affinity).
    let (a_of_b, b_of_a) = match scenario.as_str() {
        "friends" | "nap" | "groom" | "chase" => ("0.9,0.8,0", "0.9,0.8,0"),
        "grumpy" => ("0.1,0.0,0", "0.4,-0.9,0"),
        _ => ("0,0,0", "0,0,0"),
    };
    let mut group = Group::new();
    group.add_with_id(1, Settings { coat: 0, seed, ..Settings::default() }, &d, Some(&format!("bindung_2={a_of_b}\n")), now0);
    group.add_with_id(2, Settings { coat: 3, seed: seed + 1, ..Settings::default() }, &d, Some(&format!("bindung_1={b_of_a}\n")), now0);
    // Start well apart, on the floor, so that there is a walk to see.
    if let Some(c) = group.get_mut(1) {
        c.body.pos.x = 330.0;
    }
    if let Some(c) = group.get_mut(2) {
        c.body.pos.x = 590.0;
    }
    if scenario == "chase" {
        // Room to run on both sides.
        group.get_mut(1).unwrap().body.pos.x = 300.0;
        group.get_mut(2).unwrap().body.pos.x = 420.0;
    }
    let day = scenario == "day";
    let together = matches!(scenario.as_str(), "nap" | "groom" | "chase");
    let total = if day { 3.0 * 3600.0 } else if together { 45.0 } else { 120.0 };
    let fps = 20.0f32;
    let dt = 1.0 / fps;
    let mut input = Input { now: now0, hour: 15.0, day: 1, cursor: v2(600.0, 40.0), keys: 1e4, idle: 2.0, ..Default::default() };
    let bg = background(&d);
    let mut frames: Vec<Vec<u8>> = Vec::new();
    let mut moments: Vec<usize> = Vec::new();
    let mut last = [String::new(), String::new()];
    let mut seen = std::collections::BTreeMap::<String, u32>::new();
    let mut t = 0.0f32;
    let mut n = 0usize;
    while t < total {
        // After two seconds, when they have seen each other: ask for it. A chase is asked for
        // after half a second, before the friend starts grooming on her own.
        if together && n == if scenario == "chase" { 10 } else { 40 } {
            match scenario.as_str() {
                "nap" => {
                    group.get_mut(2).unwrap().suggest(Kind::Nap);
                    group.get_mut(1).unwrap().suggest(Kind::NapTogether);
                }
                "groom" => group.get_mut(1).unwrap().suggest(Kind::Allogroom),
                _ => group.get_mut(1).unwrap().suggest(Kind::PlayChase),
            }
        }
        input.now += dt as f64;
        input.hour = 15.0 + t / 3600.0;
        group.update(dt, &input);
        let mut now_labels = [String::new(), String::new()];
        for (i, cat) in group.iter().enumerate() {
            now_labels[i] = label(cat.activity(), cat.peer().gesture);
        }
        for i in 0..2 {
            if now_labels[i] != last[i] {
                let social = ["notice", "approach", "nose", "ignore", "hiss", "allogroom", "playchase", "naptogether"].iter().any(|k| now_labels[i].starts_with(k));
                if social {
                    *seen.entry(now_labels[i].split(' ').next().unwrap_or("").to_string()).or_default() += 1;
                    if !day {
                        moments.push(n);
                    }
                }
                if !day || social {
                    let cat = group.get(i as u32 + 1).unwrap();
                    let other = group.get(2 - i as u32).unwrap();
                    eprintln!("{:8.1}s  cat {}  {:<16}  (distance {:4.0} cm, bond affinity {:+.2}, familiarity {:.2})", t, i + 1, now_labels[i], (cat.pos() - other.pos()).len() / cat.placement().scale, cat.bonds().get(2 - i as u32).affinity, cat.bonds().get(2 - i as u32).familiarity);
                }
                last[i] = now_labels[i].clone();
            }
        }
        if !day {
            let mut frame = bg.clone();
            for cat in group.iter_mut() {
                let op = cat.opacity();
                if let Some((img, at)) = cat.render() {
                    let img = img.clone();
                    blend(&mut frame, &img, at, op);
                }
            }
            frames.push(frame);
        }
        t += dt;
        n += 1;
    }
    if day {
        eprintln!("meetings started in 3 hours: {seen:?}");
        for c in group.iter() {
            for b in c.bonds().iter() {
                eprintln!("cat {} about cat {}: familiarity {:.2}, affinity {:+.2}", c.id, b.id, b.familiarity, b.affinity);
            }
        }
        let _ = NOTICE_RANGE;
        return;
    }
    let step = std::env::var("STEP").ok().and_then(|s| s.parse().ok()).unwrap_or(1usize);
    let picked: Vec<Vec<u8>> = frames.iter().step_by(step).cloned().collect();
    std::fs::write(format!("{out}.gif"), windmill_cat::gif::encode(W, H, &picked, (100.0 / fps * step as f32) as u16)).unwrap();
    // The contact sheet: a close-up of the cats at up to 12 of the moments a meeting changed.
    if together {
        moments = (0..12).map(|i| (i + 1) * frames.len() / 13).collect();
    }
    moments.dedup();
    let want = 12usize;
    let chosen: Vec<usize> = if moments.len() <= want {
        moments.clone()
    } else {
        (0..want).map(|i| moments[i * moments.len() / want]).collect()
    };
    let (cw, ch) = (320usize, 150usize);
    let cols = 2usize;
    let rows = chosen.len().div_ceil(cols).max(1);
    let mut sheet = vec![30u8; cols * cw * rows * ch * 4];
    for (k, &fi) in chosen.iter().enumerate() {
        let f = &frames[fi.min(frames.len() - 1)];
        // Centred between the two cats.
        let mid = group.iter().map(|c| c.pos().x).sum::<f32>() / 2.0;
        let _ = mid;
        let x0 = 0usize;
        let _ = x0;
        let (cx, cy) = ((k % cols) * cw, (k / cols) * ch);
        // Find the cats in this frame by their pixels differing from the background.
        let (mut lo, mut hi) = (W, 0usize);
        for y in 230..372 {
            for x in 0..W {
                let (a, b) = (&f[(y * W + x) * 4..(y * W + x) * 4 + 3], &bg[(y * W + x) * 4..(y * W + x) * 4 + 3]);
                if a != b {
                    lo = lo.min(x);
                    hi = hi.max(x);
                }
            }
        }
        let centre = if hi > lo { (lo + hi) / 2 } else { W / 2 };
        let left = centre.saturating_sub(cw / 2).min(W - cw);
        for y in 0..ch {
            let sy = 230 + y;
            for x in 0..cw {
                let src = (sy * W + left + x) * 4;
                let dst = ((cy + y) * cols * cw + cx + x) * 4;
                sheet[dst..dst + 4].copy_from_slice(&f[src..src + 4]);
            }
        }
    }
    std::fs::write(format!("{out}.png"), windmill_cat::png::encode_rgba(cols * cw, rows * ch, &sheet)).unwrap();
    eprintln!("{} frames, {} moments on the sheet", picked.len(), chosen.len());
}
