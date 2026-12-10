//! The pictures of the other animals next to the cats, on a light and a dark ground:
//! cargo run -p windmill-cat --example critters -- out.png [zoom]

use windmill_cat::critter_art as art;
use windmill_cat::png;
use windmill_cat::sprites::{compose_lit, Act, Frame, Light, Sprites};

fn put(sheet: &mut [u8], w: usize, frame: &Frame, zoom: usize, left: bool, foot: (i32, i32)) {
    let mut px = Vec::new();
    let (iw, ih, at) = compose_lit(frame, zoom, left, 0, Light::at(12.0, true), &mut px);
    let h = sheet.len() / 4 / w;
    for y in 0..ih {
        for x in 0..iw {
            let p = &px[(y * iw + x) * 4..][..4];
            let (tx, ty) = (foot.0 - at.0 + x as i32, foot.1 - at.1 + y as i32);
            if p[3] == 0 || tx < 0 || ty < 0 || tx as usize >= w || ty as usize >= h {
                continue;
            }
            let d = &mut sheet[(ty as usize * w + tx as usize) * 4..][..3];
            for c in 0..3 {
                d[c] = (p[2 - c] as u32 + d[c] as u32 * (255 - p[3] as u32) / 255).min(255) as u8;
            }
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let out = args.get(1).cloned().unwrap_or_else(|| "critters.png".into());
    let zoom: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(8);
    let (cw, ch) = (28 * zoom, 22 * zoom);
    let cols = 6;
    let mut frames: Vec<Frame> = art::ALL.iter().map(|(_, a)| art::frame(a)).collect();
    // A pack cat for scale: sitting and standing.
    let sp = Sprites::for_coat(2).map_err(std::io::Error::other)?;
    for act in [Act::Idle, Act::Sit] {
        let (c, f) = sp.show(act, 0.0);
        frames.push(Frame { px: sp.frame(c, f).px.clone() });
    }
    let rows = frames.len().div_ceil(cols);
    let (w, h) = (cw * cols, ch * rows * 2);
    let mut sheet = vec![255u8; w * h * 4];
    for (half, ground) in [[214u8, 220, 228], [38, 42, 52]].into_iter().enumerate() {
        for y in half * h / 2..(half + 1) * h / 2 {
            for x in 0..w {
                sheet[(y * w + x) * 4..][..3].copy_from_slice(&ground);
            }
        }
        for (i, f) in frames.iter().enumerate() {
            let foot = (((i % cols) * cw + cw / 2) as i32, (half * h / 2 + (i / cols) * ch + ch - 3 * zoom) as i32);
            put(&mut sheet, w, f, zoom, false, foot);
        }
    }
    std::fs::write(out, png::encode_rgba(w, h, &sheet))?;
    Ok(())
}
