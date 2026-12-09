//! The same cat in both places, to compare: cargo run -p windmill-cat --example twins -- out.png
//! One row per coat. In each half (day, night): left the cat as the cat house draws her, right
//! the desktop cat of the same coat while the cat house runs, each at the size it has on a
//! 1080p monitor at 100 % display scaling.

use windmill_cat::coat::COATS;
use windmill_cat::math::v2;
use windmill_cat::png;
use windmill_cat::sim::{Cat, Input, Settings};
use windmill_cat::sprites::{ambient, shadow_at, shadow_strength, Act, Sprites, CELL, FOOT};
use windmill_cat::world::{Desk, Monitor, Rect};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args_os().nth(1).unwrap_or_else(|| "twins.png".into());
    // The room's pack pixels on a 1080p monitor.
    let zoom = 6usize;
    let (cw, ch) = (44 * zoom, 30 * zoom);
    let (w, h) = (cw * 4, ch * COATS.len());
    let mut rgba = vec![255u8; w * h * 4];
    let desk = Desk {
        monitors: vec![Monitor { rect: Rect::new(0.0, 0.0, 1920.0, 1080.0), work: Rect::new(0.0, 0.0, 1920.0, 1040.0), scale: 2.4 }],
        windows: Vec::new(),
    };
    for coat in 0..COATS.len() {
        let sp = Sprites::for_coat(coat).map_err(std::io::Error::other)?;
        for (half, hour) in [12.0f32, 23.0].into_iter().enumerate() {
            let light = ambient(hour);
            let floor = [124u8, 90, 60].map(|c| (c as f32 * light) as u8);
            let (left, ground) = (half * 2 * cw, coat * ch + ch - 4 * zoom);
            for y in coat * ch..(coat + 1) * ch {
                for x in left..left + 2 * cw {
                    rgba[(y * w + x) * 4..][..3].copy_from_slice(&floor);
                }
            }
            // The house cat: whole pack pixels onto the room's picture, which is then enlarged.
            let (clip, frame) = sp.show(Act::Sit, 0.0);
            let px = &sp.frame(clip, frame).px;
            let foot = left + cw / 2;
            for dy in -(FOOT.1)..CELL as i32 - FOOT.1 {
                for dx in -(FOOT.0)..CELL as i32 - FOOT.0 {
                    let p = &px[(((dy + FOOT.1) * CELL as i32 + dx + FOOT.0) * 4) as usize..][..4];
                    let colour = if p[3] > 0 {
                        [0, 1, 2].map(|i| (p[i] as f32 * light) as u8)
                    } else if (-1..=1).contains(&dy) && shadow_at(dx, dy) > 0.0 {
                        floor.map(|c| (c as f32 * (1.0 - shadow_at(dx, dy) * shadow_strength(hour))) as u8)
                    } else {
                        continue;
                    };
                    for y in 0..zoom {
                        for x in 0..zoom {
                            let (tx, ty) = (foot as i32 + dx * zoom as i32 + x as i32, ground as i32 + dy * zoom as i32 + y as i32);
                            rgba[(ty as usize * w + tx as usize) * 4..][..3].copy_from_slice(&colour);
                        }
                    }
                }
            }
            // The desktop cat, exactly as her window gets her.
            let mut cat = Cat::new(Settings { coat, ..Settings::default() }, &desk, None, 1_700_000_000.0);
            cat.room_light = true;
            let mut input = Input { now: 1_700_000_000.0, hour, day: 1, cursor: v2(5.0, 5.0), keys: 1e4, idle: 5.0, ..Default::default() };
            for _ in 0..90 {
                input.now += 1.0 / 30.0;
                cat.update(1.0 / 30.0, &input);
            }
            let pos = cat.pos();
            let Some((img, at)) = cat.render() else { continue };
            let (ox, oy) = ((left + cw + cw / 2) as i32 + at.0 - pos.x.round() as i32, ground as i32 + at.1 - pos.y.round() as i32);
            for y in 0..img.h {
                for x in 0..img.w {
                    let p = &img.px[(y * img.w + x) * 4..][..4];
                    let (tx, ty) = (ox + x as i32, oy + y as i32);
                    if p[3] == 0 || tx < 0 || ty < 0 || tx as usize >= w || ty as usize >= h {
                        continue;
                    }
                    let d = &mut rgba[(ty as usize * w + tx as usize) * 4..][..3];
                    for c in 0..3 {
                        d[c] = (p[2 - c] as u32 + d[c] as u32 * (255 - p[3] as u32) / 255).min(255) as u8;
                    }
                }
            }
        }
    }
    std::fs::write(path, png::encode_rgba(w, h, &rgba))?;
    Ok(())
}
