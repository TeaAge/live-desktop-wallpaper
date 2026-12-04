//! Render a remembered house visit without a Windows desktop.
//! cargo run -p windmill-cat --example house -- house.png

use windmill_cat::house::{walk_to_edge, HouseMemory};
use windmill_cat::png;
use windmill_cat::sprites::{tint_for, Clip, Sprites, CELL, FOOT};

const PANEL: usize = 96;
const HEIGHT: usize = 64;
const WIDTH: usize = PANEL * 4;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args_os().nth(1).unwrap_or_else(|| "house.png".into());
    let mut memory = HouseMemory::default();
    memory.visited(1);
    memory.visited(0);
    memory.visited(1);
    let preferred = memory.favourite_house(&[0, 1, 2]).unwrap_or(0);
    let door_x = [20, 48, 76][preferred];
    let (entering, _) = walk_to_edge((door_x - 22) as f32, door_x as f32, 14.0, 1.0);
    let (leaving, _) = walk_to_edge(door_x as f32, (door_x + 22) as f32, 14.0, 1.0);
    let feet = [Some(door_x - 24), Some(entering as i32), None, Some(leaving as i32)];
    let looks = Sprites::load(tint_for(7)).map_err(std::io::Error::other)?;

    let mut pixels = vec![255; WIDTH * HEIGHT * 4];
    for (panel, foot) in feet.into_iter().enumerate() {
        let start = panel * PANEL;
        for y in 0..HEIGHT {
            for x in 0..PANEL {
                let mut color = if y >= 49 { [104, 78, 59] } else { [57, 78, 83] };
                let front = (20..49).contains(&y) && (door_x - 16..=door_x + 16).contains(&(x as i32));
                let door = y >= 32 && (door_x - 7..=door_x + 7).contains(&(x as i32));
                if front {
                    color = if door { [26, 22, 23] } else { [104, 53, 61] };
                }
                if let Some(foot) = foot {
                    let sx = x as i32 - foot + FOOT.0;
                    let sy = y as i32 - 51 + FOOT.1;
                    if (0..CELL as i32).contains(&sx) && (0..CELL as i32).contains(&sy) && (!front || door) {
                        let frame = looks.frame(Clip::Walk, panel % looks.len(Clip::Walk));
                        let i = (sy as usize * CELL + sx as usize) * 4;
                        if frame.px[i + 3] >= 128 {
                            color = [frame.px[i], frame.px[i + 1], frame.px[i + 2]];
                        }
                    }
                }
                let i = (y * WIDTH + start + x) * 4;
                pixels[i..i + 3].copy_from_slice(&color);
            }
        }
    }
    std::fs::write(path, png::encode_rgba(WIDTH, HEIGHT, &pixels))?;
    Ok(())
}
