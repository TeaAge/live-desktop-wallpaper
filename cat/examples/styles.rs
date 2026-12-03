//! A sheet of the art styles, every row one style in a few poses and turns:
//! cargo run -p windmill-cat --example styles -- out.png [scale] [coat]
//! The last row is pixel art: the fur-less flat style drawn small and blown up.
use windmill_cat::coat::COATS;
use windmill_cat::math::*;
use windmill_cat::model::{self, Placement};
use windmill_cat::raster::{Image, Raster, Style};
use windmill_cat::rig::{Anatomy, Pose, Skeleton};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = args.get(1).cloned().unwrap_or("styles.png".into());
    let scale: f32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(2.4);
    let coat_i: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(0);
    let cells = [(Pose::stand(), 0.55f32), (Pose::sit(), 0.9), (Pose::loaf(), 0.3), (Pose::stretch_front(), 0.0)];
    let mut rows: Vec<(Style, usize)> = Style::ALL.iter().map(|s| (*s, 1)).collect();
    rows.push((Style::Flat, 4)); // pixel art: drawn 4x smaller, enlarged without smoothing
    let cell = (120.0 * scale) as usize;
    let (w, h) = (cell * cells.len(), cell * rows.len());
    let mut sheet = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            // Alternating light and dark backgrounds: she must work on both.
            let light = ((x / cell) + (y / cell)) % 2 == 0;
            let g = if light { 226 } else { 46 };
            let i = (y * w + x) * 4;
            sheet[i..i + 4].copy_from_slice(&[g, g, (g as f32 * 1.04).min(255.0) as u8, 255]);
        }
    }
    // Each style with the proportions that suit it: the drawn ones a little rounder and with a
    // bigger head, the cute one clearly so. Same skeleton, same animations.
    let anatomy = |st: Style| match st {
        Style::Fur => Anatomy::default(),
        Style::Silhouette => Anatomy { chubby: 0.15, legs: 1.08, head: 1.0, tail: 1.15, ears: 1.15, eyes: 1.2, fluff: 0.6 },
        Style::Pastel => Anatomy { chubby: 0.75, legs: 0.78, head: 1.5, tail: 0.85, ears: 1.1, eyes: 1.5, fluff: 0.6 },
        _ => Anatomy { chubby: 0.45, legs: 0.92, head: 1.28, tail: 1.0, ears: 1.08, eyes: 1.3, fluff: 0.7 },
    };
    let mut ras = Raster::default();
    let mut img = Image::default();
    for (row, &(style, px)) in rows.iter().enumerate() {
        for (col, (pose, yaw)) in cells.iter().enumerate() {
            let an = anatomy(style);
            let sk = Skeleton::build(pose, &an);
            let s = scale / px as f32;
            let ground = cell as f32 * 0.8 / px as f32;
            let pl = Placement { pos: v2(cell as f32 * 0.5 / px as f32, ground), scale: s, yaw: *yaw, pitch: 0.0, ground: Some(ground) };
            let mut scene = model::build(pose, &sk, &an, &COATS[coat_i], &pl, 7);
            scene.style = style;
            let (lo, hi) = model::bounds(&scene);
            let lo = v2(lo.x.floor(), lo.y.floor());
            model::translate(&mut scene, -lo);
            let (iw, ih) = ((hi.x - lo.x).ceil() as usize + 1, (hi.y - lo.y).ceil() as usize + 1);
            ras.render(&scene, &mut img, iw, ih);
            for y in 0..ih * px {
                for x in 0..iw * px {
                    let (sx, sy) = ((col * cell) as i64 + (lo.x as i64) * px as i64 + x as i64, (row * cell) as i64 + (lo.y as i64) * px as i64 + y as i64);
                    if sx < (col * cell) as i64 || sy < (row * cell) as i64 || sx >= ((col + 1) * cell) as i64 || sy >= ((row + 1) * cell) as i64 {
                        continue;
                    }
                    let k = ((y / px) * iw + x / px) * 4;
                    let src = &img.px[k..k + 4];
                    // Pixel art keeps hard edges: alpha snapped.
                    let a = if px > 1 { if src[3] > 110 { 255 } else { 0 } } else { src[3] as u32 };
                    if a == 0 {
                        continue;
                    }
                    let un = |c: u8| if px > 1 && src[3] > 0 { (c as u32 * 255 / src[3] as u32).min(255) } else { c as u32 };
                    let d = &mut sheet[(sy as usize * w + sx as usize) * 4..(sy as usize * w + sx as usize) * 4 + 4];
                    if px > 1 {
                        // Few colours: steps of 32.
                        let q = |c: u32| ((c / 32) * 32 + 16).min(255) as u8;
                        d[0] = q(un(src[2]));
                        d[1] = q(un(src[1]));
                        d[2] = q(un(src[0]));
                    } else {
                        d[0] = (src[2] as u32 + d[0] as u32 * (255 - a) / 255).min(255) as u8;
                        d[1] = (src[1] as u32 + d[1] as u32 * (255 - a) / 255).min(255) as u8;
                        d[2] = (src[0] as u32 + d[2] as u32 * (255 - a) / 255).min(255) as u8;
                    }
                }
            }
        }
    }
    std::fs::write(&out, windmill_cat::png::encode_rgba(w, h, &sheet)).unwrap();
}
