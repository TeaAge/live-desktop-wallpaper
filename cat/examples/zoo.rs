//! Ten experimental pixel-art creatures on the cat's skeleton, each in five poses:
//! cargo run -p windmill-cat --example zoo -- out.png
//! Every creature is the same rig with other proportions, colours and a pixel treatment.
use windmill_cat::coat::{Coat, Pattern, Rgb};
use windmill_cat::math::*;
use windmill_cat::model::{self, Placement};
use windmill_cat::raster::{Image, Raster, Style};
use windmill_cat::rig::{Anatomy, Pose, Skeleton};

const fn c(r: u8, g: u8, b: u8) -> Rgb {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0]
}

const fn coat(pattern: Pattern, base: Rgb, mark: Rgb, third: Rgb, white: Rgb, eye: Rgb, pink: Rgb) -> Coat {
    Coat { name_de: "", name_en: "", pattern, base, mark, third, white, eye, nose: mark, pink, sheen: 0.0 }
}

/// What happens to the finished little sprite.
#[derive(Clone, Copy)]
enum Fx {
    Plain,
    /// A one-pixel outline in this colour.
    Outline([u8; 3]),
    /// Four greens of the old handheld, shading dithered.
    Handheld,
    /// Black body, glowing two-colour rim, on black.
    Neon,
    /// Black and white only, dithered, with an outline.
    OneBit,
    /// Deep purple fur full of twinkling star pixels.
    Galaxy,
}

struct Creature {
    name: &'static str,
    an: Anatomy,
    coat: Coat,
    /// Pixels per centimetre when drawn small (lower = chunkier).
    px_cm: f32,
    /// How much each sprite pixel is enlarged.
    zoom: usize,
    tail_puff: f32,
    fx: Fx,
    bg: [u8; 3],
}

fn main() {
    let out = std::env::args().nth(1).unwrap_or("zoo.png".into());
    let slate = [67, 94, 122];
    let zoo = [
        Creature { name: "Pack cat (tabby)", an: Anatomy::default(), coat: windmill_cat::coat::COATS[1], px_cm: 0.85, zoom: 5, tail_puff: 0.0, fx: Fx::Plain, bg: slate },
        Creature { name: "Fox", an: Anatomy { chubby: 0.2, legs: 1.05, head: 1.05, tail: 1.25, ears: 1.55, eyes: 1.0, fluff: 2.0 }, coat: coat(Pattern::TabbyWhite, c(222, 110, 38), c(60, 34, 26), c(250, 236, 214), c(250, 244, 232), c(40, 28, 20), c(70, 40, 34)), px_cm: 0.85, zoom: 5, tail_puff: 1.3, fx: Fx::Outline([30, 22, 26]), bg: [42, 58, 46] },
        Creature { name: "Bunny", an: Anatomy { chubby: 1.0, legs: 0.72, head: 1.35, tail: 0.12, ears: 1.7, eyes: 1.3, fluff: 1.0 }, coat: coat(Pattern::TabbyWhite, c(196, 160, 124), c(150, 116, 88), c(244, 230, 214), c(250, 246, 240), c(40, 26, 24), c(236, 168, 168)), px_cm: 0.95, zoom: 5, tail_puff: 0.0, fx: Fx::Plain, bg: [150, 196, 140] },
        Creature { name: "Handheld cat", an: Anatomy { chubby: 0.5, legs: 0.9, head: 1.35, tail: 1.0, ears: 1.2, eyes: 1.5, fluff: 0.5 }, coat: windmill_cat::coat::COATS[4], px_cm: 0.55, zoom: 8, tail_puff: 0.0, fx: Fx::Handheld, bg: [155, 188, 15] },
        Creature { name: "Neon panther", an: Anatomy { chubby: 0.05, legs: 1.2, head: 0.95, tail: 1.35, ears: 1.0, eyes: 1.2, fluff: 0.3 }, coat: coat(Pattern::Solid, c(18, 14, 28), c(18, 14, 28), c(18, 14, 28), c(18, 14, 28), c(255, 60, 200), c(18, 14, 28)), px_cm: 0.8, zoom: 5, tail_puff: 0.0, fx: Fx::Neon, bg: [8, 6, 16] },
        Creature { name: "Tiger", an: Anatomy { chubby: 0.55, legs: 1.1, head: 1.0, tail: 1.1, ears: 0.75, eyes: 0.9, fluff: 0.8 }, coat: coat(Pattern::TabbyWhite, c(236, 128, 30), c(24, 18, 16), c(252, 236, 210), c(252, 244, 230), c(250, 200, 40), c(230, 150, 140)), px_cm: 1.15, zoom: 4, tail_puff: 0.0, fx: Fx::Outline([24, 16, 14]), bg: [96, 120, 60] },
        Creature { name: "Mouse", an: Anatomy { chubby: 0.8, legs: 0.6, head: 1.3, tail: 1.5, ears: 1.45, eyes: 1.2, fluff: 0.4 }, coat: coat(Pattern::Solid, c(150, 150, 160), c(110, 110, 122), c(220, 214, 214), c(230, 226, 226), c(16, 12, 16), c(240, 170, 180)), px_cm: 0.55, zoom: 8, tail_puff: 0.0, fx: Fx::Plain, bg: [214, 196, 160] },
        Creature { name: "1-bit cat", an: Anatomy { chubby: 0.6, legs: 0.85, head: 1.45, tail: 0.9, ears: 1.25, eyes: 1.6, fluff: 0.5 }, coat: windmill_cat::coat::COATS[5], px_cm: 0.8, zoom: 5, tail_puff: 0.0, fx: Fx::OneBit, bg: [255, 255, 255] },
        Creature { name: "Bear cub", an: Anatomy { chubby: 1.0, legs: 0.85, head: 1.55, tail: 0.1, ears: 0.6, eyes: 1.0, fluff: 1.5 }, coat: coat(Pattern::TabbyWhite, c(120, 78, 50), c(96, 60, 38), c(178, 132, 92), c(190, 146, 104), c(20, 14, 12), c(60, 40, 30)), px_cm: 0.9, zoom: 5, tail_puff: 0.0, fx: Fx::Outline([36, 22, 18]), bg: [70, 110, 128] },
        Creature { name: "Galaxy cat", an: Anatomy { chubby: 0.35, legs: 1.0, head: 1.2, tail: 1.3, ears: 1.3, eyes: 1.4, fluff: 0.8 }, coat: coat(Pattern::Solid, c(52, 30, 96), c(52, 30, 96), c(52, 30, 96), c(52, 30, 96), c(90, 255, 230), c(52, 30, 96)), px_cm: 0.85, zoom: 5, tail_puff: 0.6, fx: Fx::Galaxy, bg: [14, 10, 30] },
    ];
    let poses = [(Pose::stand(), 0.0f32), (Pose::sit(), 0.25), (Pose::loaf(), 0.0), (Pose::stretch_front(), 0.0), (Pose::curl(), 0.0)];
    let cell = 300usize;
    let (w, h) = (cell * poses.len(), cell * zoo.len());
    let mut sheet = vec![0u8; w * h * 4];
    let mut ras = Raster::default();
    let mut img = Image::default();
    for (row, cr) in zoo.iter().enumerate() {
        for y in row * cell..(row + 1) * cell {
            for x in 0..w {
                let i = (y * w + x) * 4;
                sheet[i..i + 4].copy_from_slice(&[cr.bg[0], cr.bg[1], cr.bg[2], 255]);
            }
        }
        for (col, (pose, yaw)) in poses.iter().enumerate() {
            let mut pose = pose.clone();
            pose.tail_puff = cr.tail_puff;
            let sk = Skeleton::build(&pose, &cr.an);
            let pl = Placement { pos: v2(200.0, 200.0), scale: cr.px_cm, yaw: *yaw, pitch: 0.0, ground: Some(200.0) };
            let mut scene = model::build(&pose, &sk, &cr.an, &cr.coat, &pl, 7);
            scene.style = Style::Pixel;
            let (lo, hi) = model::bounds(&scene);
            let lo = v2(lo.x.floor() - 2.0, lo.y.floor() - 2.0);
            model::translate(&mut scene, -lo);
            let (sw, sh) = ((hi.x - lo.x).ceil() as usize + 3, (hi.y - lo.y).ceil() as usize + 3);
            ras.render(&scene, &mut img, sw, sh);
            // Straight RGBA, alpha 0 or 255.
            let mut spr: Vec<[u8; 4]> = (0..sw * sh)
                .map(|i| {
                    let p = &img.px[i * 4..i * 4 + 4];
                    if p[3] < 128 {
                        [0, 0, 0, 0]
                    } else {
                        let un = |v: u8| ((v as u32 * 255) / p[3] as u32).min(255) as u8;
                        [un(p[2]), un(p[1]), un(p[0]), 255]
                    }
                })
                .collect();
            apply(cr.fx, &mut spr, sw, sh, (row * 31 + col * 7) as u32);
            // Feet on a common ground line, centred in the cell.
            let gy = ((200.0 - lo.y) as usize).min(sh);
            let ox = (col * cell) as i64 + (cell as i64 - (sw * cr.zoom) as i64) / 2;
            let oy = (row * cell) as i64 + (cell as f32 * 0.78) as i64 - (gy * cr.zoom) as i64;
            for y in 0..sh * cr.zoom {
                for x in 0..sw * cr.zoom {
                    let s = spr[(y / cr.zoom) * sw + x / cr.zoom];
                    if s[3] == 0 {
                        continue;
                    }
                    let (sx, sy) = (ox + x as i64, oy + y as i64);
                    if sx < (col * cell) as i64 || sy < (row * cell) as i64 || sx >= ((col + 1) * cell) as i64 || sy >= ((row + 1) * cell) as i64 {
                        continue;
                    }
                    let i = (sy as usize * w + sx as usize) * 4;
                    sheet[i..i + 3].copy_from_slice(&s[..3]);
                }
            }
        }
        eprintln!("{}", cr.name);
    }
    std::fs::write(&out, windmill_cat::png::encode_rgba(w, h, &sheet)).unwrap();
}

const BAYER: [[f32; 4]; 4] = [[0.0, 8.0, 2.0, 10.0], [12.0, 4.0, 14.0, 6.0], [3.0, 11.0, 1.0, 9.0], [15.0, 7.0, 13.0, 5.0]];

fn lum(p: &[u8; 4]) -> f32 {
    (p[0] as f32 * 0.3 + p[1] as f32 * 0.59 + p[2] as f32 * 0.11) / 255.0
}

fn apply(fx: Fx, spr: &mut [[u8; 4]], w: usize, h: usize, seed: u32) {
    let inside = |s: &[[u8; 4]], x: i64, y: i64| x >= 0 && y >= 0 && x < w as i64 && y < h as i64 && s[y as usize * w + x as usize][3] > 0;
    let edge_of = |s: &[[u8; 4]], x: usize, y: usize| {
        !inside(s, x as i64, y as i64) && [(-1, 0), (1, 0), (0, -1), (0, 1)].iter().any(|(dx, dy)| inside(s, x as i64 + dx, y as i64 + dy))
    };
    let rim_of = |s: &[[u8; 4]], x: usize, y: usize| {
        inside(s, x as i64, y as i64) && [(-1, 0), (1, 0), (0, -1), (0, 1)].iter().any(|(dx, dy)| !inside(s, x as i64 + dx, y as i64 + dy))
    };
    match fx {
        Fx::Plain => {}
        Fx::Outline(col) => {
            let src = spr.to_vec();
            for y in 0..h {
                for x in 0..w {
                    if edge_of(&src, x, y) {
                        spr[y * w + x] = [col[0], col[1], col[2], 255];
                    }
                }
            }
        }
        Fx::Handheld => {
            let greens = [[15, 56, 15], [48, 98, 48], [139, 172, 15], [155, 188, 15]];
            let src = spr.to_vec();
            for y in 0..h {
                for x in 0..w {
                    let p = src[y * w + x];
                    if p[3] == 0 {
                        if edge_of(&src, x, y) {
                            spr[y * w + x] = [15, 56, 15, 255];
                        }
                        continue;
                    }
                    let v = lum(&p) * 3.4 + (BAYER[y % 4][x % 4] / 16.0 - 0.5) * 0.9;
                    let g = greens[(v.round().clamp(0.0, 3.0)) as usize];
                    spr[y * w + x] = [g[0], g[1], g[2], 255];
                }
            }
        }
        Fx::Neon => {
            let src = spr.to_vec();
            for y in 0..h {
                for x in 0..w {
                    if rim_of(&src, x, y) {
                        // Cyan along the top, magenta below.
                        let t = y as f32 / h as f32;
                        spr[y * w + x] = if t < 0.55 { [60, 240, 255, 255] } else { [255, 60, 200, 255] };
                    } else if edge_of(&src, x, y) && (x + y) % 2 == 0 {
                        spr[y * w + x] = [40, 70, 120, 255];
                    }
                }
            }
        }
        Fx::OneBit => {
            let src = spr.to_vec();
            for y in 0..h {
                for x in 0..w {
                    let p = src[y * w + x];
                    if p[3] == 0 {
                        if edge_of(&src, x, y) {
                            spr[y * w + x] = [0, 0, 0, 255];
                        }
                        continue;
                    }
                    let on = lum(&p) > (BAYER[y % 4][x % 4] + 0.5) / 16.0 * 0.85 + 0.08;
                    let v = if on { 255 } else { 0 };
                    spr[y * w + x] = [v, v, v, 255];
                }
            }
        }
        Fx::Galaxy => {
            let mut r = seed.wrapping_mul(2654435761) | 1;
            let src = spr.to_vec();
            for y in 0..h {
                for x in 0..w {
                    let p = src[y * w + x];
                    if p[3] == 0 {
                        continue;
                    }
                    r ^= r << 13;
                    r ^= r >> 17;
                    r ^= r << 5;
                    let k = r % 100;
                    let eye = p[1] > 200 && p[0] < 150;
                    if eye {
                        continue;
                    }
                    if k < 4 {
                        spr[y * w + x] = [255, 250, 220, 255];
                    } else if k < 9 {
                        spr[y * w + x] = [140, 110, 230, 255];
                    } else if rim_of(&src, x, y) {
                        spr[y * w + x] = [120, 80, 200, 255];
                    }
                }
            }
        }
    }
}
