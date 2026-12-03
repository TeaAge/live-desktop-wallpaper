//! Renders a scripted animation as a GIF: cargo run -p windmill-cat --example film -- out.gif [script]
use windmill_cat::anim::{Animator, Drive, EarMode, Gait, TailMode};
use windmill_cat::coat::COATS;
use windmill_cat::math::*;
use windmill_cat::model::{self, Placement};
use windmill_cat::raster::{Image, Raster};
use windmill_cat::rig::{Anatomy, Pose, Skeleton};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = args.get(1).cloned().unwrap_or("film.gif".into());
    let script = args.get(2).cloned().unwrap_or("walk".into());
    let coat = std::env::var("COAT").ok().and_then(|s| s.parse().ok()).unwrap_or(0usize);
    let scale = std::env::var("SCALE").ok().and_then(|s| s.parse().ok()).unwrap_or(2.4f32);
    let (w, h) = (std::env::var("W").ok().and_then(|s| s.parse().ok()).unwrap_or(480usize), 200usize);
    let fps = 25.0;
    let an = Anatomy::default();
    let mut anim = Animator::new(Pose::sit(), 5);
    let mut ras = Raster::default();
    let mut img = Image::default();
    let mut frames = Vec::new();
    let mut x = 60.0f32;
    let mut yaw = 0.0f32;
    // (seconds, pose, speed, gait, tail, ears, yaw)
    let steps: Vec<(f32, Pose, f32, Gait, TailMode, EarMode, f32)> = match script.as_str() {
        "walk" => vec![(1.0, Pose::sit(), 0.0, Gait::Walk, TailMode::Posture, EarMode::Swivel, 0.0), (5.0, Pose::stand(), 45.0, Gait::Walk, TailMode::Up, EarMode::Swivel, 0.0)],
        "trot" => vec![(4.0, Pose::stand(), 95.0, Gait::Trot, TailMode::Posture, EarMode::Forward, 0.0)],
        "run" => vec![(3.0, Pose::stand(), 260.0, Gait::Run, TailMode::Posture, EarMode::Back, 0.0)],
        "stalk" => vec![(4.0, Pose::crouch(), 18.0, Gait::Stalk, TailMode::Twitch, EarMode::Forward, 0.0)],
        "idle" => vec![(2.0, Pose::sit(), 0.0, Gait::Walk, TailMode::Swish, EarMode::Swivel, 0.4), (2.0, Pose::loaf(), 0.0, Gait::Walk, TailMode::Posture, EarMode::Swivel, 0.4), (2.0, Pose::stand(), 0.0, Gait::Walk, TailMode::Up, EarMode::Forward, 0.4), (2.5, Pose::stretch_front(), 0.0, Gait::Walk, TailMode::Posture, EarMode::Posture, 0.2), (2.0, Pose::sit(), 0.0, Gait::Walk, TailMode::Posture, EarMode::Swivel, 1.2)],
        "turn" => vec![(1.5, Pose::stand(), 45.0, Gait::Walk, TailMode::Up, EarMode::Swivel, 0.0), (1.5, Pose::stand(), 20.0, Gait::Walk, TailMode::Up, EarMode::Swivel, PI), (1.5, Pose::stand(), 45.0, Gait::Walk, TailMode::Up, EarMode::Swivel, PI)],
        _ => panic!("unknown script"),
    };
    let dt = 1.0 / fps;
    for (secs, pose, speed, gait, tail, ears, target_yaw) in steps {
        let n = (secs * fps) as usize;
        for i in 0..n {
            let mut d = Drive::new(pose);
            d.speed = speed;
            d.gait = gait;
            d.tail = tail;
            d.ears = ears;
            if script == "idle" && i == 10 && pose == Pose::loaf() {
                anim.yawn();
            }
            let p = anim.update(dt, &d);
            yaw += wrap(target_yaw - yaw) * (1.0 - (-dt * 6.0).exp());
            let dir = yaw.cos();
            x += speed * scale * dt * dir;
            if x > w as f32 + 80.0 {
                x = -80.0;
            }
            if x < -80.0 {
                x = w as f32 + 80.0;
            }
            let sk = Skeleton::build(&p, &an);
            let ground = h as f32 - 30.0;
            let pl = Placement { pos: v2(x, ground), scale, yaw, pitch: 0.0, ground: Some(ground) };
            let mut scene = model::build(&p, &sk, &an, &COATS[coat], &pl, 7);
            let (lo, hi) = model::bounds(&scene);
            let lo = v2(lo.x.floor(), lo.y.floor());
            model::translate(&mut scene, -lo);
            let (iw, ih) = ((hi.x - lo.x).ceil() as usize + 1, (hi.y - lo.y).ceil() as usize + 1);
            ras.render(&scene, &mut img, iw, ih);
            let mut frame = vec![0u8; w * h * 4];
            for px in frame.chunks_exact_mut(4) {
                px.copy_from_slice(&[226, 228, 234, 255]);
            }
            for yy in 0..h {
                let gy = ground as usize;
                if yy >= gy {
                    for xx in 0..w {
                        frame[(yy * w + xx) * 4..(yy * w + xx) * 4 + 3].copy_from_slice(&[200, 203, 212]);
                    }
                }
            }
            for yy in 0..ih {
                for xx in 0..iw {
                    let (sx, sy) = (lo.x as i64 + xx as i64, lo.y as i64 + yy as i64);
                    if sx < 0 || sy < 0 || sx >= w as i64 || sy >= h as i64 {
                        continue;
                    }
                    let s = &img.px[(yy * iw + xx) * 4..(yy * iw + xx) * 4 + 4];
                    let a = s[3] as u32;
                    let d = &mut frame[(sy as usize * w + sx as usize) * 4..(sy as usize * w + sx as usize) * 4 + 4];
                    d[0] = (s[2] as u32 + d[0] as u32 * (255 - a) / 255).min(255) as u8;
                    d[1] = (s[1] as u32 + d[1] as u32 * (255 - a) / 255).min(255) as u8;
                    d[2] = (s[0] as u32 + d[2] as u32 * (255 - a) / 255).min(255) as u8;
                }
            }
            frames.push(frame);
        }
    }
    if out.ends_with(".png") {
        // Contact sheet: every 3rd frame, 4 columns.
        let pick: Vec<&Vec<u8>> = frames.iter().step_by(3).take(16).collect();
        let cols = 4;
        let rows = pick.len().div_ceil(cols);
        let (sw, sh) = (w * cols, h * rows);
        let mut sheet = vec![255u8; sw * sh * 4];
        for (i, f) in pick.iter().enumerate() {
            let (cx, cy) = ((i % cols) * w, (i / cols) * h);
            for y in 0..h {
                let src = &f[y * w * 4..(y + 1) * w * 4];
                let dst = ((cy + y) * sw + cx) * 4;
                sheet[dst..dst + w * 4].copy_from_slice(src);
            }
        }
        std::fs::write(&out, windmill_cat::png::encode_rgba(sw, sh, &sheet)).unwrap();
    } else {
        std::fs::write(&out, windmill_cat::gif::encode(w, h, &frames, (100.0 / fps) as u16)).unwrap();
    }
    eprintln!("{} frames", frames.len());
}
