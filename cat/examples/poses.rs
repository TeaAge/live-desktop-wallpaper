//! Renders a sheet of poses: cargo run -p windmill-cat --example poses -- out.png [scale] [coat]
use windmill_cat::coat::COATS;
use windmill_cat::math::*;
use windmill_cat::model::{self, Placement};
use windmill_cat::raster::{Image, Raster};
use windmill_cat::rig::{Anatomy, Pose, Skeleton};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = args.get(1).cloned().unwrap_or("poses.png".into());
    let scale: f32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(4.0);
    let coat_i: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(0);
    let all = [("stand", Pose::stand()), ("sit", Pose::sit()), ("loaf", Pose::loaf()), ("curl", Pose::curl()), ("side", Pose::side()), ("crouch", Pose::crouch()), ("sphinx", Pose::sphinx()), ("belly", Pose::belly_up()), ("stretchf", Pose::stretch_front()), ("stretchb", Pose::stretch_back()), ("rear", Pose::rear_up()), ("scared", Pose::scared()), ("groomleg", Pose::groom_leg()), ("knead", Pose::kneading(1.2)), ("mote", Pose::mote_pounce(0.0, 1.0)), ("swat", Pose::mote_pounce(1.0, 1.0)), ("pawl", Pose::paw_shake(1.0, -1.0)), ("pawr", Pose::paw_shake(1.0, 1.0))];
    let pick = std::env::var("POSES").unwrap_or_default();
    let poses: Vec<_> = all.iter().filter(|(n, _)| pick.is_empty() || pick.split(',').any(|p| p == *n)).cloned().collect();
    let yaws = [0.0f32, 0.55, 1.2, PI / 2.0, PI];
    let cell = (110.0 * scale) as usize;
    let (w, h) = (cell * yaws.len(), cell * poses.len());
    let mut sheet = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let light = ((x / cell) + (y / cell)) % 2 == 0;
            let g = if light { 222 } else { 52 };
            let i = (y * w + x) * 4;
            sheet[i..i + 4].copy_from_slice(&[g, g, (g as f32 * 1.04).min(255.0) as u8, 255]);
        }
    }
    let an = Anatomy::default();
    let mut ras = Raster::default();
    let mut img = Image::default();
    for (row, (_name, pose)) in poses.iter().enumerate() {
        for (col, &yaw) in yaws.iter().enumerate() {
            let sk = Skeleton::build(pose, &an);
            let ground = (row * cell) as f32 + cell as f32 * 0.8;
            let pl = Placement { pos: v2((col * cell) as f32 + cell as f32 * 0.5, ground), scale, yaw, pitch: 0.0, ground: Some(ground) };
            let mut scene = model::build(pose, &sk, &an, &COATS[coat_i], &pl, 7);
            let (lo, hi) = model::bounds(&scene);
            let lo = v2(lo.x.floor(), lo.y.floor());
            model::translate(&mut scene, -lo);
            let (iw, ih) = ((hi.x - lo.x).ceil() as usize + 1, (hi.y - lo.y).ceil() as usize + 1);
            let t = std::time::Instant::now();
            ras.render(&scene, &mut img, iw, ih);
            if row == 0 && col == 0 {
                eprintln!("render {}x{} in {:?}", iw, ih, t.elapsed());
            }
            for y in 0..ih {
                for x in 0..iw {
                    let (sx, sy) = (lo.x as i64 + x as i64, lo.y as i64 + y as i64);
                    if sx < 0 || sy < 0 || sx >= w as i64 || sy >= h as i64 {
                        continue;
                    }
                    let s = &img.px[(y * iw + x) * 4..(y * iw + x) * 4 + 4];
                    let a = s[3] as u32;
                    let d = &mut sheet[(sy as usize * w + sx as usize) * 4..(sy as usize * w + sx as usize) * 4 + 4];
                    // premultiplied BGRA over RGBA
                    d[0] = (s[2] as u32 + d[0] as u32 * (255 - a) / 255).min(255) as u8;
                    d[1] = (s[1] as u32 + d[1] as u32 * (255 - a) / 255).min(255) as u8;
                    d[2] = (s[0] as u32 + d[2] as u32 * (255 - a) / 255).min(255) as u8;
                }
            }
        }
    }
    std::fs::write(&out, windmill_cat::png::encode_rgba(w, h, &sheet)).unwrap();
}
