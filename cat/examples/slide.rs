//! Render the cat slide variants as a contact sheet: cargo run -p windmill-cat --example slide -- out.png [coat] [zoom]
//! One row per variant, one column per moment, over a dark "desktop" so the light scratch marks show.
use windmill_cat::png;
use windmill_cat::raster::Image;
use windmill_cat::rng::Rng;
use windmill_cat::slide::{Slide, VARIANTS};
use windmill_cat::sprites::{tint_for, Sprites};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let path = args.get(1).cloned().unwrap_or_else(|| "slide.png".into());
    let coat: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(0);
    let zoom: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(4).clamp(1, 12);
    let sp = Sprites::load(tint_for(coat)).expect("sprites");
    let (_, cat_h) = Slide::cat_size(&sp, zoom);
    let (cw, ch) = (24 * zoom, 90 * zoom);
    let cols = 8;
    let (w, h) = (cw * cols + cols + 1, ch * VARIANTS.len() + VARIANTS.len() + 1);
    let mut rgba = vec![0u8; w * h * 4];
    for px in rgba.chunks_exact_mut(4) {
        px.copy_from_slice(&[40, 44, 52, 255]);
    }
    for (row, variant) in VARIANTS.into_iter().enumerate() {
        let mut rng = Rng::new(3 + row as u64);
        let mut s = Slide::new(variant, &mut rng, ch as f32, cat_h as f32);
        let mut img = Image::default();
        for col in 0..cols {
            // Advance to the next moment, in steps of the animation frame rate.
            let target = s.total * (col as f32 + 0.5) / cols as f32;
            let mut t = s.total * col as f32 / cols as f32;
            while t < target {
                s.step(1.0 / 30.0);
                t += 1.0 / 30.0;
            }
            s.draw(&sp, zoom, cw, ch, &mut img);
            for y in 0..ch {
                for x in 0..cw {
                    let i = (y * cw + x) * 4;
                    let a = img.px[i + 3] as u32;
                    let d = ((row * (ch + 1) + 1 + y) * w + col * (cw + 1) + 1 + x) * 4;
                    for c in 0..3 {
                        let bg = rgba[d + c] as u32;
                        rgba[d + c] = (img.px[i + 2 - c] as u32 + bg * (255 - a) / 255).min(255) as u8;
                    }
                }
            }
        }
    }
    std::fs::write(path, png::encode_rgba(w, h, &rgba)).unwrap();
}
