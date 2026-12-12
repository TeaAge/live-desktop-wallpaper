use super::*;
use std::time::Duration;

fn area(w: u32, h: u32) -> Area {
    Area { w, h, hwnd: 0, scale: 1. }
}

#[test]
fn clock_hands_follow_the_local_time() {
    let near = |p: (f32, f32), q: (f32, f32)| (p.0 - q.0).abs() < 0.01 && (p.1 - q.1).abs() < 0.01;
    // 12:00: both hands point up.
    let (h, m) = room::hand_ends(12, 0);
    assert!(near(h, (484., 72.)) && near(m, (484., 68.)));
    // 3:00: the hour hand points right, the minute hand up.
    let (h, m) = room::hand_ends(3, 0);
    assert!(near(h, (495., 83.)) && near(m, (484., 68.)));
    // 6:30: the hour hand is halfway between 6 and 7, pointing down-left.
    let (h, m) = room::hand_ends(18, 30);
    assert!(h.0 < 484. && h.1 > 83.);
    assert!(near(m, (484., 98.)));
}

#[test]
fn same_view_on_both_sides_of_the_glass() {
    let mut path = Journey::default();
    for _ in 0..1024 {
        let w = World::new(path.id);
        let child = w.next();
        let phase = path.time + w.seconds;
        path.advance(w.seconds);
        assert_eq!(path.id, child.id);
        assert_eq!(phase, path.time);
        assert_ne!(w.family, child.family);
        assert_ne!(w.town, child.town);
        for (width, height) in [(1920., 1080.), (3440., 1440.), (3840., 2160.), (1080., 1920.), (1., 1.)] {
            let at = |t| View::at(width, height, w, t).through(w);
            let before = at(w.seconds);
            let after = View::at(width, height, child, 0.);
            let prev = at(w.seconds - 0.001);
            let next = View::at(width, height, child, 0.001);
            for (x, y) in [(0., 0.), (child.x as f64, child.y as f64), (640., 360.)] {
                let pos = |v: View| [v.left + v.scale * x, v.top + v.scale * y];
                for j in 0..2 {
                    assert!((pos(before)[j] - pos(after)[j]).abs() < 0.5);
                    assert!((pos(before)[j] - pos(prev)[j] - pos(next)[j] + pos(after)[j]).abs() < 0.001);
                }
            }
            assert!(before.left - 180. * before.scale < 0. && before.top - 105. * before.scale < 0.);
            assert!(before.left + 820. * before.scale > width && before.top + 465. * before.scale > height);
        }
    }
}

#[test]
fn frame_rates_pause_resize_and_stalls() {
    let start = Instant::now();
    for fps in [15, 30, 60, 144] {
        let mut sc = ModelmakersWindow::new(area(0, 0));
        for n in 0..=fps * 360 {
            sc.tick(start + Duration::from_secs_f64(n as f64 / fps as f64), false);
        }
        let mut reference = Journey::default();
        reference.advance(360.);
        assert_eq!(sc.journey.id, reference.id);
        assert!((sc.journey.elapsed - reference.elapsed).abs() < 1e-6);
        sc.set_playing(false);
        assert_eq!(sc.pace(), Pace::Idle);
        let later = start + Duration::from_secs(9999999);
        let t = sc.journey.time;
        for (w, h) in [(1, 1), (3440, 1440), (1080, 1920), (3840, 2160), (0, 0)] {
            sc.resize(w, h, 1.);
            assert!(sc.tick(later, true));
            sc.canvas.px.fill([0; 4]);
            sc.draw();
            assert!(sc.canvas.px.iter().all(|p| p[3] == 255));
            assert!(sc.canvas.px.len() <= 960 * 720);
            assert!(!sc.tick(later, false));
        }
        assert_eq!(sc.journey.time, t);
        sc.set_playing(true);
        sc.tick(later, false);
        assert_eq!(sc.journey.time, t);
        sc.tick(later + Duration::from_secs(9999), false);
        assert_eq!(sc.journey.time, t + 0.25);
    }
}

#[test]
fn promotion_reuses_visible_room_and_pixels() {
    let mut sc = ModelmakersWindow::new(area(1920, 1080));
    for (w, h) in [(1920, 1080), (3440, 1440), (1080, 1920), (3840, 2160), (512, 288)] {
        let world = sc.layers[0].world;
        sc.journey.advance(world.seconds - 1.);
        sc.draw();
        let child = sc.layers[1].art.marks.as_ptr();
        sc.resize(w, h, 1.);
        sc.journey.elapsed = world.seconds;
        sc.journey.time += 1.;
        sc.draw();
        let before = sc.canvas.px.clone();
        sc.journey.advance(0.);
        sc.draw();
        assert_eq!(sc.layers[0].art.marks.as_ptr(), child);
        assert_eq!(sc.layers[0].world, world.next());
        let diff = before.iter().zip(&sc.canvas.px).filter(|(p, q)| p != q).count();
        assert!(diff < 4, "{w}x{h}: {diff} pixels differ");
    }
}

fn export(name: &str, w: usize, h: usize, bytes: &[u8]) {
    let dir = std::path::PathBuf::from(std::env::var_os("MODEL_FRAMES").unwrap());
    std::fs::write(dir.join(format!("{name}-{w}x{h}.rgba")), bytes).unwrap();
}

// Set MODEL_FRAMES to an existing scratch directory and run with --ignored
// --nocapture. Raw, top-down RGBA8 files need no extra image crate.
#[test]
#[ignore]
fn frames() {
    let mut sc = ModelmakersWindow::new(area(1920, 1080));
    let mut start = 0.;
    for i in 0..3 {
        let world = World::new(i);
        println!("{world:?}");
        for n in [0, 5, 20, 33, 45, 54, 62, 70, 78, 87, 95, 100] {
            sc.journey = Journey { id: i, time: start + world.seconds * n as f64 / 100., elapsed: world.seconds * n as f64 / 100. };
            sc.draw();
            export(&format!("room{i}-{n:03}"), sc.canvas.w, sc.canvas.h, sc.canvas.px.as_flattened());
        }
        start += world.seconds;
    }
    let duration = World::new(0).seconds;
    for (w, h) in [(3440, 1440), (1080, 1920), (3840, 2160)] {
        for n in [0, 50, 80, 99, 100] {
            sc.layout(w, h);
            sc.journey = Journey::default();
            sc.journey.advance(duration * n as f64 / 100.);
            sc.canvas.px.fill([0; 4]);
            sc.draw();
            assert!(sc.canvas.px.iter().all(|p| p[3] == 255));
            export(&format!("size{w}-{n:03}"), sc.canvas.w, sc.canvas.h, sc.canvas.px.as_flattened());
        }
    }
    sc.layout(1920, 1080);
    for (part, t) in [("start", 0.), ("street", duration * 0.49), ("cross", duration - 1.5)] {
        for n in 0..90 {
            sc.journey = Journey::default();
            sc.journey.advance(t + n as f64 / 30.);
            sc.draw();
            export(&format!("{part}-{n:03}"), sc.canvas.w, sc.canvas.h, sc.canvas.px.as_flattened());
        }
    }
}

#[test]
#[ignore]
fn profile_scene() {
    let mut sc = ModelmakersWindow::new(area(1920, 1080));
    let mut us = Vec::new();
    let mut max_bytes = 0;
    let mut total = Vec::new();
    for n in 0..1800 {
        sc.journey.advance(0.2);
        let t = Instant::now();
        sc.draw();
        std::hint::black_box(&sc.canvas.px);
        us.push(t.elapsed().as_micros());
        let marks = sc.layers.iter().map(|l| l.art.marks.capacity()).sum::<usize>() + sc.moving.marks.capacity();
        let covers = sc.layers.iter().map(|l| l.art.covers.capacity()).sum::<usize>() + sc.moving.covers.capacity();
        max_bytes = max_bytes.max(marks * std::mem::size_of::<paint::Mark>() + covers * std::mem::size_of::<usize>() + sc.canvas.px.capacity() * 4);
        total.push(*us.last().unwrap());
        if n % 600 == 599 {
            us.sort_unstable();
            println!("600 samples, CPU us p50 {} p95 {} max {}, buffer high water {} bytes", us[300], us[570], us[599], max_bytes);
            us.clear();
        }
    }
    total.sort_unstable();
    println!("1800 samples: p50 {} p95 {} max {} us", total[900], total[1710], total[1799]);
}

#[test]
#[ignore = "opens a temporary preview window and requires a Windows desktop"]
fn preview_and_device_change() {
    use crate::{launcher_preview, library, scene, settings::Settings, win32};
    let settings = Settings { sound: false, ..Settings::default() };
    // SAFETY: initialise and tear down COM on this test thread. Both devices
    // and all preview resources are released before CoUninitialize.
    unsafe {
        assert!(win32::CoInitializeEx(std::ptr::null_mut(), win32::COINIT_APARTMENTTHREADED) >= 0);
    }
    {
        let gpu = Rc::new(unsafe { Gpu::new().unwrap() });
        println!("D3D11: {}", gpu.description);
        let mut sc = scene::create("MODELLFENSTER", &gpu, area(1920, 1080), &settings, None).unwrap();
        assert_eq!(sc.title(), library::builtin_title("modellfenster").unwrap());
        assert!(sc.as_windmill().is_none() && !sc.wants_audio() && !sc.own_window());
        assert_eq!(sc.pace(), Pace::Vsync(30));
        let now = Instant::now();
        let draw = |sc: &mut dyn Scene, gpu: &Rc<Gpu>, w, h| {
            let rt = gpu.texture(w, h, crate::gpu::FMT_BGRA8, None, true).unwrap();
            let mut ctx = Ctx { gpu, target: rt.target(), now, scale: 1., mouse: None, audio: None, sound: None, force: true };
            assert!(sc.render(&mut ctx).unwrap());
            let pixels = gpu.read_bgra(&ctx.target).unwrap();
            assert!(pixels.chunks_exact(4).all(|p| p[3] == 255));
            pixels
        };
        let reference = draw(&mut *sc, &gpu, 1920, 1080);
        sc.set_playing(false);
        for (w, h) in [(3440, 1440), (1080, 1920), (3840, 2160), (19, 13)] {
            sc.resize(w, h, 1.);
            draw(&mut *sc, &gpu, w, h);
        }
        let new_gpu = Rc::new(unsafe { Gpu::new().unwrap() });
        sc.gpu_changed(&new_gpu).unwrap();
        assert!(reference == draw(&mut *sc, &new_gpu, 1920, 1080));
        for key in ["modellfenster", "dvd", "modellfenster"] {
            launcher_preview::open(0, key, &settings).unwrap();
            launcher_preview::pump();
        }
        launcher_preview::close();
    }
    unsafe {
        win32::CoUninitialize();
    }
}
