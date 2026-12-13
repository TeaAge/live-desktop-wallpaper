//! Renders a scripted animation as a GIF: cargo run -p windmill-cat --example film -- out.gif [script]
//!
//! Scripts: walk, trot, run, stalk, idle, turn (the drawn cat, posed by hand), and
//! `screen:NAME` for what she does with windows, desktop icons and the pointer (peekover,
//! hangedge, slidedown, scratchframe, tapclose, ride, hopoff, wonder, snifficon, pawicon,
//! siticon, stalkicon, batbin, stalkpointer, chasepointer, rubpointer, awaitpointer, swat):
//! the real cat on a pretend desktop, in the pixel look (LOOK=fell for the drawn one).
//! `reach:bigjump` and `reach:tree` (#34) show how she gets up to a window that floats high: the
//! big athletic jump (LOOK, SEED and SKIP variables as below), and the growing tree (the time it
//! takes to grow is skipped), then the climb up the trunk, the sit on the branch and the jump.
//! An `out` ending in .png gives a contact sheet instead of a GIF.
use windmill_cat::anim::{Animator, Drive, EarMode, Gait, TailMode};
use windmill_cat::brain::Kind;
use windmill_cat::pointer::{Facts, Hand, Paw};
use windmill_cat::sim::{Cat, Input, Settings};
use windmill_cat::world::{Desk, Icon, Monitor, Rect, Surface, Window};
use windmill_cat::coat::COATS;
use windmill_cat::math::*;
use windmill_cat::model::{self, Placement};
use windmill_cat::raster::{Image, Raster};
use windmill_cat::rig::{Anatomy, Pose, Skeleton};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = args.get(1).cloned().unwrap_or("film.gif".into());
    let script = args.get(2).cloned().unwrap_or("walk".into());
    if let Some(name) = script.strip_prefix("screen:") {
        screen(&out, Kind::from_name(name).expect("unknown activity"));
        return;
    }
    if let Some(name) = script.strip_prefix("reach:") {
        reach(&out, name);
        return;
    }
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

const FLOOR: f32 = 1040.0;
const VIEW: (usize, usize) = (420, 260);

/// The view, or the size the VIEW variable gives ("w,h").
fn view() -> (usize, usize) {
    std::env::var("VIEW").ok().and_then(|v| v.split_once(',').map(|(a, b)| (a.parse().unwrap(), b.parse().unwrap()))).unwrap_or(VIEW)
}

/// One screen with a window on the taskbar.
fn desk() -> Desk {
    Desk {
        monitors: vec![Monitor { rect: Rect::new(0.0, 0.0, 1920.0, 1080.0), work: Rect::new(0.0, 0.0, 1920.0, FLOOR), scale: 2.4 }],
        windows: vec![Window { id: 1, rect: Rect::new(600.0, 700.0, 1300.0, FLOOR), foreground: false, caption: 31.0, still: 100.0 }],
    }
}

fn fill(frame: &mut [u8], at: (f32, f32), r: Rect, c: [u8; 3]) {
    let (w, h) = view();
    for y in (r.t - at.1).max(0.0) as usize..((r.b - at.1).max(0.0) as usize).min(h) {
        for x in (r.l - at.0).max(0.0) as usize..((r.r - at.0).max(0.0) as usize).min(w) {
            frame[(y * w + x) * 4..][..3].copy_from_slice(&c);
        }
    }
}

/// Perform one of her activities and film it.
fn screen(out: &str, kind: Kind) {
    use Kind::*;
    let pointer_kind = matches!(kind, StalkPointer | ChasePointer | RubPointer | AwaitPointer);
    let on_window = matches!(kind, PeekOver | HangEdge | SlideDown | TapClose | Ride | HopOff | Wonder);
    let start = if kind == TapClose { 1050.0 } else if on_window { 850.0 } else if pointer_kind { 1750.0 } else { 480.0 };
    let cursor = if pointer_kind {
        v2(1560.0, 1000.0)
    } else if kind == Swat {
        v2(545.0, 1005.0)
    } else {
        v2(1850.0, 120.0)
    };
    let mut input = Input { now: 1_700_000_000.0, hour: 13.0, day: 1, cursor, keys: 1000.0, idle: 20.0, ..Default::default() };
    let pixel = std::env::var("LOOK").map(|v| v != "fell").unwrap_or(true);
    let coat = std::env::var("COAT").ok().and_then(|s| s.parse().ok()).unwrap_or(2usize);
    let mut d = desk();
    let icons = [
        Icon { id: 1, rect: Rect::new(150.0, 940.0, 225.0, FLOOR - 4.0), bin: false },
        Icon { id: 2, rect: Rect::new(320.0, 820.0, 395.0, 920.0), bin: true },
    ];
    let mut cat = Cat::new(Settings { seed: 7, coat, pixel, ..Settings::default() }, &d, None, input.now);
    cat.set_icons(&icons);
    cat.body.pos = v2(start, if on_window { 700.0 } else { FLOOR });
    cat.body.surface = Some(if on_window { Surface::Window(1) } else { Surface::Floor });
    cat.needs.energy = 0.8;
    let dt = 1.0 / 20.0;
    let step = |cat: &mut Cat, input: &mut Input| {
        input.now += dt as f64;
        cat.update(dt, input);
    };
    for _ in 0..20 {
        step(&mut cat, &mut input);
    }
    cat.suggest(kind);
    let mut paw = Paw::default();
    let mut frames = Vec::new();
    let mut seen = false;
    let mut cam = cat.pos();
    for i in 0..(60.0 / dt) as usize {
        if kind == Ride && i > 10 && i < 70 && i % 4 == 0 {
            d.windows[0].rect.l -= 12.0;
            d.windows[0].rect.r -= 12.0;
            cat.set_desk(&d);
        }
        if kind == ChasePointer && i < 100 {
            input.cursor.x -= 4.0;
        }
        step(&mut cat, &mut input);
        // Her swat, carried out as the Windows host would when everything allows it.
        let hand = Hand { pointer: (input.cursor.x as i32, input.cursor.y as i32), button: false, since_key: 1000.0, scale: 1.0 };
        if let Some(n) = cat.take_nudge() {
            let fine = Facts {
                enabled: true,
                button: false,
                speed: 0.0,
                slow_for: 9.0,
                since_key: 1000.0,
                fullscreen: false,
                interruptible: true,
                remote: false,
                on_air: false,
                pointer_free: true,
                assistive: false,
                explainable: true,
                since_push: None,
                reacted: false,
            };
            let _ = paw.strike(input.now, n, &hand, d.monitors[0].rect, fine);
        }
        if let Some(p) = paw.tick(input.now, dt, &hand) {
            input.cursor = v2(p.0 as f32, p.1 as f32);
        }
        let now = cat.activity() == kind;
        seen |= now;
        if !seen {
            cam = cat.pos();
            continue;
        }
        if !now {
            break;
        }
        cam = cam.lerp(cat.pos(), 0.15);
        let at = ((cam.x - view().0 as f32 * 0.5).round(), (cam.y - view().1 as f32 * 0.65).round().min(1080.0 - view().1 as f32));
        let mut frame = vec![0u8; view().0 * view().1 * 4];
        for px in frame.chunks_exact_mut(4) {
            px.copy_from_slice(&[226, 228, 234, 255]);
        }
        for i in &cat.world().icons {
            let c = i.rect.center();
            fill(&mut frame, at, Rect::new(c.x - 24.0, i.rect.t + 6.0, c.x + 24.0, i.rect.t + 54.0), if i.bin { [120, 150, 170] } else { [230, 180, 70] });
            fill(&mut frame, at, Rect::new(c.x - 30.0, i.rect.t + 62.0, c.x + 30.0, i.rect.t + 72.0), [90, 90, 100]);
        }
        for w in &cat.world().desk.windows {
            fill(&mut frame, at, w.rect, [250, 250, 252]);
            fill(&mut frame, at, Rect::new(w.rect.l, w.rect.t, w.rect.r, w.rect.t + w.caption), [170, 190, 220]);
            let x = w.rect.r - w.caption * 0.75;
            fill(&mut frame, at, Rect::new(x - 12.0, w.rect.t + 6.0, x + 12.0, w.rect.t + 25.0), [200, 70, 60]);
        }
        fill(&mut frame, at, Rect::new(-1e4, FLOOR, 1e4, 1080.0), [200, 203, 212]);
        if let Some((img, p)) = cat.render() {
            for yy in 0..img.h {
                for xx in 0..img.w {
                    let (sx, sy) = (p.0 + xx as i32 - at.0 as i32, p.1 + yy as i32 - at.1 as i32);
                    if sx < 0 || sy < 0 || sx >= view().0 as i32 || sy >= view().1 as i32 {
                        continue;
                    }
                    let s = &img.px[(yy * img.w + xx) * 4..][..4];
                    let a = s[3] as u32;
                    let o = &mut frame[(sy as usize * view().0 + sx as usize) * 4..][..4];
                    for c in 0..3 {
                        o[c] = (s[2 - c] as u32 + o[c] as u32 * (255 - a) / 255).min(255) as u8;
                    }
                }
            }
        }
        // The pointer.
        for row in 0..18 {
            let c = input.cursor + v2(0.0, row as f32);
            fill(&mut frame, at, Rect::new(c.x, c.y, c.x + 2.0 + (row as f32 * 0.65).min(11.0), c.y + 1.0), [20, 20, 20]);
        }
        frames.push(frame);
    }
    assert!(!frames.is_empty(), "she never did it");
    if out.ends_with(".png") {
        // Contact sheet: twelve moments spread over it.
        let n: usize = std::env::var("SHOTS").ok().and_then(|s| s.parse().ok()).unwrap_or(12).min(frames.len());
        let cols = std::env::var("COLS").ok().and_then(|s| s.parse().ok()).unwrap_or(4);
        let (w, h) = (view().0, view().1);
        let rows = n.div_ceil(cols);
        let mut sheet = vec![0u8; w * cols * h * rows * 4];
        for i in 0..n {
            let f = &frames[(i * (frames.len() - 1)) / (n - 1).max(1)];
            let (cx, cy) = ((i % cols) * w, (i / cols) * h);
            for y in 0..h - 2 {
                let dst = ((cy + y) * w * cols + cx) * 4;
                sheet[dst..dst + (w - 2) * 4].copy_from_slice(&f[y * w * 4..(y * w + w - 2) * 4]);
            }
        }
        std::fs::write(out, windmill_cat::png::encode_rgba(w * cols, h * rows, &sheet)).unwrap();
    } else {
        std::fs::write(out, windmill_cat::gif::encode(view().0, view().1, &frames, 5)).unwrap();
    }
    eprintln!("{} frames", frames.len());
}

/// Composite a premultiplied BGRA picture onto an RGBA frame; `pos` is its screen position and
/// `at` the screen position of the frame's top left corner.
fn blit(frame: &mut [u8], at: (f32, f32), img: &windmill_cat::raster::Image, pos: (i32, i32)) {
    let (w, h) = view();
    for yy in 0..img.h {
        for xx in 0..img.w {
            let (sx, sy) = (pos.0 + xx as i32 - at.0 as i32, pos.1 + yy as i32 - at.1 as i32);
            if sx < 0 || sy < 0 || sx >= w as i32 || sy >= h as i32 {
                continue;
            }
            let s = &img.px[(yy * img.w + xx) * 4..][..4];
            let a = s[3] as u32;
            let o = &mut frame[(sy as usize * w + sx as usize) * 4..][..4];
            for c in 0..3 {
                o[c] = (s[2 - c] as u32 + o[c] as u32 * (255 - a) / 255).min(255) as u8;
            }
        }
    }
}

/// How she reaches a window that floats high: `bigjump` (a window 170 cm up) or `tree` (371 cm up,
/// too high for any jump: a tree grows, the time is skipped).
fn reach(out: &str, which: &str) {
    use windmill_cat::raster::Image;
    let tree = which == "tree";
    let pixel = std::env::var("LOOK").map(|v| v != "fell").unwrap_or(true);
    let coat = std::env::var("COAT").ok().and_then(|s| s.parse().ok()).unwrap_or(2usize);
    let seed = std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(7u64);
    let top = if tree { 150.0 } else { 632.0 };
    let desk = Desk {
        monitors: vec![Monitor { rect: Rect::new(0.0, 0.0, 1920.0, 1080.0), work: Rect::new(0.0, 0.0, 1920.0, FLOOR), scale: 2.4 }],
        windows: vec![Window { id: 5, rect: Rect::new(900.0, top, 1500.0, top + 70.0), foreground: false, caption: 31.0, still: 600.0 }],
    };
    let mut input = Input { now: 1_700_000_000.0, hour: 13.0, day: 1, cursor: v2(1850.0, 1000.0), keys: 1000.0, idle: 20.0, ..Default::default() };
    let mut cat = Cat::new(Settings { seed, coat, pixel, trees: tree, ..Settings::default() }, &desk, None, input.now);
    cat.needs.energy = 0.9;
    cat.body.pos = v2(500.0, FLOOR);
    cat.body.surface = Some(Surface::Floor);
    // Skip the waiting: a tree needs about five minutes (she is somewhere on the floor meanwhile).
    let skip: f32 = if tree { 330.0 } else { 5.0 };
    let mut t = 0.0;
    while t < skip {
        input.now += 0.25;
        cat.update(0.25, &input);
        t += 0.25;
    }
    let dt = 1.0 / 20.0;
    let mut frames = Vec::new();
    let mut cam = cat.pos();
    let (mut started, mut up_at) = (None::<usize>, None::<usize>);
    let mut zoom_img = Image::default();
    for i in 0..(150.0 / dt) as usize {
        if i % 20 == 0 && up_at.is_none() && started.is_none() && !cat.body.busy_moving() && cat.body.surface == Some(Surface::Floor) {
            // She should go and look for the way up (the brain decides when she does; this asks).
            cat.suggest(Kind::Explore);
        }
        input.now += dt as f64;
        cat.update(dt, &input);
        let moving = !cat.body.on_ground() || matches!(cat.body.motion, windmill_cat::body::Motion::Climb { .. });
        if started.is_none() && moving && cat.body.pos.y < FLOOR - 20.0 || started.is_none() && matches!(cat.body.motion, windmill_cat::body::Motion::Climb { .. }) {
            started = Some(frames.len());
        }
        if cat.body.surface == Some(Surface::Window(5)) && up_at.is_none() && cat.body.on_ground() {
            up_at = Some(frames.len());
        }
        if std::env::var("DEBUG").is_ok() {
            eprintln!("{i} {:?} speed {:.0} pos {:?} {:?}", cat.body.motion, cat.body.speed, cat.body.pos, cat.activity());
        }
        cam = cam.lerp(cat.pos(), 0.35);
        let at = ((cam.x - view().0 as f32 * 0.5).round(), (cam.y - view().1 as f32 * 0.6).round().min(1080.0 - view().1 as f32));
        let mut frame = vec![0u8; view().0 * view().1 * 4];
        for px in frame.chunks_exact_mut(4) {
            px.copy_from_slice(&[226, 228, 234, 255]);
        }
        for w in &cat.world().desk.windows {
            fill(&mut frame, at, w.rect, [250, 250, 252]);
            fill(&mut frame, at, Rect::new(w.rect.l, w.rect.t, w.rect.r, w.rect.t + w.caption), [170, 190, 220]);
        }
        fill(&mut frame, at, Rect::new(-1e4, FLOOR, 1e4, 1080.0), [200, 203, 212]);
        for t in cat.trees() {
            let pos = t.draw(5, &mut zoom_img);
            blit(&mut frame, at, &zoom_img, pos);
        }
        if let Some((img, p)) = cat.render() {
            blit(&mut frame, at, img, p);
        }
        frames.push(frame);
        if let Some(u) = up_at {
            if frames.len() > u + 30 {
                break;
            }
        }
    }
    let from = started.map_or(0, |s| s.saturating_sub(30));
    let frames: Vec<Vec<u8>> = frames.into_iter().skip(from).collect();
    assert!(!frames.is_empty() && started.is_some(), "she never set off ({which})");
    eprintln!("{} frames, up at {:?}", frames.len(), up_at.map(|u| u - from));
    if out.ends_with(".png") {
        let n: usize = std::env::var("SHOTS").ok().and_then(|s| s.parse().ok()).unwrap_or(12).min(frames.len());
        let cols = std::env::var("COLS").ok().and_then(|s| s.parse().ok()).unwrap_or(4);
        let (w, h) = (view().0, view().1);
        let rows = n.div_ceil(cols);
        let mut sheet = vec![0u8; w * cols * h * rows * 4];
        for i in 0..n {
            let f = &frames[(i * (frames.len() - 1)) / (n - 1).max(1)];
            let (cx, cy) = ((i % cols) * w, (i / cols) * h);
            for y in 0..h - 2 {
                let dst = ((cy + y) * w * cols + cx) * 4;
                sheet[dst..dst + (w - 2) * 4].copy_from_slice(&f[y * w * 4..(y * w + w - 2) * 4]);
            }
        }
        std::fs::write(out, windmill_cat::png::encode_rgba(w * cols, h * rows, &sheet)).unwrap();
    } else {
        std::fs::write(out, windmill_cat::gif::encode(view().0, view().1, &frames, 5)).unwrap();
    }
}
