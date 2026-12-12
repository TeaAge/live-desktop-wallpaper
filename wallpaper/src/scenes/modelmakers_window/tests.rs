use super::*;
use std::time::Duration;

fn area(w: u32, h: u32) -> Area {
    Area { w, h, hwnd: 0, scale: 1. }
}

#[test]
fn each_tour_visits_all_six_rooms_and_towns() {
    for tour in 0..1024 {
        let mut rooms = [false; 6];
        let mut towns = [false; 6];
        for id in tour * 6..tour * 6 + 6 {
            let w = World::new(id);
            rooms[w.family] = true;
            towns[w.town] = true;
            assert_ne!(w.family, w.next().family);
            assert_ne!(w.town, w.next().town);
        }
        assert!(rooms.iter().all(|&x| x) && towns.iter().all(|&x| x));
    }
}

#[test]
fn one_press_visits_one_room_at_any_frame_rate() {
    let start = Instant::now();
    for fps in [15, 30, 60, 144] {
        let mut sc = ModelmakersWindow::new(area(640, 360));
        let world = World::new(0);
        let mut m = Mouse { x: world.x, y: world.y, down: false };
        sc.tick(start, false, Some(m));
        m.down = true;
        // Even a held button following the destination cannot skip a second room.
        for n in 1..=15 * fps {
            let w = World::new(sc.journey.id);
            let view = View::at(640., 360., w, sc.journey.elapsed);
            m.x = (view.left + view.scale * w.x as f64) as f32;
            m.y = (view.top + view.scale * w.y as f64) as f32;
            sc.tick(start + Duration::from_secs_f64(n as f64 / fps as f64), false, Some(m));
            if w.id != sc.journey.id {
                sc.draw();
            }
        }
        assert_eq!(sc.journey.id, 1);
        let duration = (world.seconds * 0.125).min(14.);
        assert!((sc.journey.elapsed - (15. - duration)).abs() < 1e-6);
        assert!((sc.journey.time - 15.).abs() < 1e-6);
    }
}

#[test]
fn inactive_pointer_and_drags_do_not_start_a_visit() {
    let mut scene = ModelmakersWindow::new(area(640, 360));
    let w = World::new(0);
    let down = Mouse { x: w.x, y: w.y, down: true };
    let up = Mouse { down: false, ..down };
    let outside = Mouse { x: 100., ..down };
    let start = Instant::now();
    let inputs = [Some(down), Some(up), Some(outside), Some(down), Some(up), None, Some(down), Some(up)];
    for (i, m) in inputs.into_iter().enumerate() {
        scene.tick(start + Duration::from_millis(i as u64 * 50), false, m);
    }
    scene.set_playing(false);
    scene.tick(start + Duration::from_secs(8), true, Some(down));
    scene.set_playing(true);
    scene.tick(start + Duration::from_secs(10), false, Some(down));
    scene.tick(start + Duration::from_millis(10100), false, Some(down));
    assert!((scene.journey.elapsed - 0.45).abs() < 1e-6);
}

#[test]
fn pointer_reaches_props_inside_the_glass_and_fades_away() {
    for (id, (x, y)) in [(140., 239.), (118., 131.), (591., 245.), (94., 99.), (142., 236.), (221., 181.)].into_iter().enumerate() {
        let w = World::new(id as u64);
        let view = View::at(1920., 1080., w, 0.);
        let mut response = Response::default();
        let m = Mouse { x: (view.left + view.scale * x) as f32, y: (view.top + view.scale * y) as f32, down: false };
        assert!(response.update(w, view, Some(m), 0.25).is_none());
        assert!(response.prop > 0.8);
        response.update(w, view, None, 2.);
        assert!(response.prop < 0.01);
    }
    let parent = World::new(0);
    let view = View::at(1920., 1080., parent, parent.seconds * 0.8);
    let child = view.through(parent);
    let m = Mouse { x: (child.left + child.scale * 120.) as f32, y: (child.top + child.scale * 130.) as f32, down: false };
    let mut response = Response::default();
    let through = response.update(parent, view, Some(m), 0.25);
    let mut telescope = Response::default();
    telescope.update(parent.next(), child, through, 0.25);
    assert!(telescope.prop > 0.8);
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
            sc.tick(start + Duration::from_secs_f64(n as f64 / fps as f64), false, None);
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
            assert!(sc.tick(later, true, None));
            sc.draw();
            assert_eq!((sc.frame.w, sc.frame.h), (w.max(1) as usize, h.max(1) as usize));
            assert!(!sc.frame.shapes.is_empty());
            assert!(sc.frame.shapes.len() < 12_000);
            assert!(!sc.tick(later, false, None));
        }
        assert_eq!(sc.journey.time, t);
        sc.set_playing(true);
        sc.tick(later, false, None);
        assert_eq!(sc.journey.time, t);
        sc.tick(later + Duration::from_secs(9999), false, None);
        assert_eq!(sc.journey.time, t + 0.25);
    }
}

#[test]
fn promotion_reuses_visible_room_and_projected_shapes() {
    let mut sc = ModelmakersWindow::new(area(1920, 1080));
    for (w, h) in [(1920, 1080), (3440, 1440), (1080, 1920), (3840, 2160), (512, 288), (2560, 1440)] {
        let world = sc.layers[0].world;
        sc.journey.advance(world.seconds - 1.);
        sc.draw();
        let child = sc.layers[1].art.marks.as_ptr();
        sc.resize(w, h, 1.);
        sc.journey.elapsed = world.seconds;
        sc.journey.time += 1.;
        sc.draw();
        let before = sc.frame.shapes.clone();
        sc.journey.advance(0.);
        sc.draw();
        assert_eq!(sc.layers[0].art.marks.as_ptr(), child);
        assert_eq!(sc.layers[0].world, world.next());
        // The parent can still contribute its solid backing behind the pane.
        assert!(!sc.frame.shapes.is_empty());
        assert!(before.ends_with(&sc.frame.shapes), "{w}x{h}: changed geometry at the glass");
    }
}

#[test]
fn resolution_changes_sampling_only() {
    let world = World::new(0);
    for f in [0., 0.14, 0.51, 0.87, 1.] {
        let t = world.seconds * f;
        let reference = View::at(640., 360., world, t);
        for factor in [0.8, 2., 3., 4., 6.] {
            let v = View::at(640. * factor, 360. * factor, world, t);
            assert!((reference.scale * factor - v.scale).abs() < 1e-8);
            assert!((reference.left * factor - v.left).abs() < 1e-8);
            assert!((reference.top * factor - v.top).abs() < 1e-8);
            assert_eq!(v.zoom, reference.zoom);
            assert_eq!(v.through(world).zoom, reference.through(world).zoom);
        }
    }
}

// Readback is confined to the opt-in D3D11 checks below.
fn pixels(gpu: &Gpu, renderer: &Renderer, frame: &Frame) -> Vec<u8> {
    let rt = gpu.texture(frame.w as u32, frame.h as u32, crate::gpu::FMT_BGRA8, None, true).unwrap();
    let target = rt.target();
    gpu.clear(&target, [0.; 4]);
    renderer.render(gpu, &target, frame);
    let bytes = gpu.read_bgra(&target).unwrap();
    assert!(bytes.chunks_exact(4).all(|p| p[3] == 255));
    bytes
}

fn export(name: &str, gpu: &Gpu, renderer: &Renderer, frame: &Frame) {
    let dir = std::path::PathBuf::from(std::env::var_os("MODEL_FRAMES").unwrap());
    let (w, h) = (frame.w, frame.h);
    let bytes = pixels(gpu, renderer, frame);
    let mut rgba = Vec::with_capacity(bytes.len());
    for row in bytes.chunks_exact(w * 4).rev() {
        for p in row.chunks_exact(4) {
            rgba.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
        }
    }
    std::fs::write(dir.join(format!("{name}-{w}x{h}.rgba")), rgba).unwrap();
}

// Set MODEL_FRAMES to an existing scratch directory and run with --ignored
// --nocapture. Raw, top-down RGBA8 files need no extra image crate.
#[test]
#[ignore]
fn frames() {
    // SAFETY: the GPU and all its resources are dropped on this thread before COM.
    unsafe { assert!(crate::win32::CoInitializeEx(std::ptr::null_mut(), crate::win32::COINIT_APARTMENTTHREADED) >= 0) };
    {
        let gpu = unsafe { Gpu::new().unwrap() };
        export_frames(&gpu);
    }
    unsafe { crate::win32::CoUninitialize() };
}

fn export_frames(gpu: &Gpu) {
    let renderer = Renderer::new(gpu).unwrap();
    let mut sc = ModelmakersWindow::new(area(1920, 1080));
    let mut start = 0.;
    for i in 0..6 {
        let world = World::new(i);
        println!("{world:?}");
        for n in [0, 5, 20, 33, 45, 54, 62, 70, 78, 87, 95, 100] {
            sc.journey = Journey { id: i, time: start + world.seconds * n as f64 / 100., elapsed: world.seconds * n as f64 / 100. };
            sc.draw();
            export(&format!("room{i}-{n:03}"), gpu, &renderer, &sc.frame);
        }
        start += world.seconds;
    }
    let duration = World::new(0).seconds;
    for (w, h) in [(3440, 1440), (1080, 1920), (3840, 2160)] {
        for n in [0, 50, 80, 99, 100] {
            sc.layout(w, h);
            sc.journey = Journey::default();
            sc.journey.advance(duration * n as f64 / 100.);
            sc.draw();
            export(&format!("size{w}-{n:03}"), gpu, &renderer, &sc.frame);
        }
    }
    sc.layout(1920, 1080);
    for (part, t) in [("start", 0.), ("street", duration * 0.49), ("cross", duration - 1.5)] {
        for n in 0..90 {
            sc.journey = Journey::default();
            sc.journey.advance(t + n as f64 / 30.);
            sc.draw();
            export(&format!("{part}-{n:03}"), gpu, &renderer, &sc.frame);
        }
    }
}

#[test]
#[ignore]
fn profile_scene() {
    // CPU projection and batching only. Full device timings come from the app.
    let mut sc = ModelmakersWindow::new(area(1920, 1080));
    let mut us = Vec::new();
    let mut max_bytes = 0;
    let mut total = Vec::new();
    for n in 0..1800 {
        sc.journey.advance(0.44);
        let t = Instant::now();
        sc.draw();
        std::hint::black_box(&sc.frame.shapes);
        us.push(t.elapsed().as_micros());
        let marks = sc.layers.iter().map(|l| l.art.marks.capacity()).sum::<usize>() + sc.moving.marks.capacity();
        let covers = sc.layers.iter().map(|l| l.art.covers.capacity()).sum::<usize>() + sc.moving.covers.capacity();
        max_bytes = max_bytes.max(marks * std::mem::size_of::<paint::Mark>() + covers * std::mem::size_of::<usize>() + sc.frame.shapes.capacity() * std::mem::size_of::<vector::Instance>());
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
#[ignore = "offscreen D3D11 readback"]
fn native_edges_and_window_handoff() {
    // SAFETY: create and drop both the device and its resources inside COM.
    unsafe { assert!(crate::win32::CoInitializeEx(std::ptr::null_mut(), crate::win32::COINIT_APARTMENTTHREADED) >= 0) };
    {
        let gpu = unsafe { Gpu::new().unwrap() };
        let renderer = Renderer::new(&gpu).unwrap();
        // Sweep a circle across a pixel in eight steps. Its center of light
        // must track each fractional move, with a thin fringe in every direction.
        let mut art = Art::default();
        art.rect(-10., -10., 280., 280., 0);
        art.oval(128., 128., 93., 93., 0xffffff);
        let mut frame = Frame { w: 256, h: 256, ..Default::default() };
        for step in 0..=8 {
            let dx = step as f64 / 8.;
            let view = View { left: dx, top: 0., scale: 1., zoom: 1. };
            frame.shapes.clear();
            for m in &art.marks {
                frame.draw(m, view, Clip { x: 0, y: 0, r: 256, b: 256 });
            }
            let bytes = pixels(&gpu, &renderer, &frame);
            let (mut moment, mut mass, mut fringe) = (0., 0., 0);
            for (i, p) in bytes.chunks_exact(4).enumerate() {
                let x = (i % 256) as f64 + 0.5;
                let y = (i / 256) as f64 + 0.5;
                let dist = (x - 128. - dx).hypot(y - 128.) - 93.;
                if dist.abs() > 0.6 {
                    assert_eq!(p[0], if dist < 0. { 255 } else { 0 });
                }
                fringe += usize::from(p[0] != 0 && p[0] != 255);
                mass += p[0] as f64;
                moment += p[0] as f64 * x;
            }
            assert!(fringe > 480 && fringe < 850, "unexpected fringe width: {fringe}");
            assert!((moment / mass - 128. - dx).abs() < 0.01);
        }

        let mut sc = ModelmakersWindow::new(area(1920, 1080));
        for (w, h) in [(1920, 1080), (3440, 1440), (1080, 1920), (3840, 2160), (512, 288), (2560, 1440), (1, 1)] {
            let world = World::new(sc.journey.id);
            sc.journey.elapsed = world.seconds;
            sc.journey.time += world.seconds;
            sc.resize(w, h, 1.);
            sc.draw();
            let before = pixels(&gpu, &renderer, &sc.frame);
            sc.journey.advance(0.);
            sc.draw();
            let after = pixels(&gpu, &renderer, &sc.frame);
            assert!(before == after, "{w}x{h}: changed pixels on handoff");
        }
    }
    unsafe { crate::win32::CoUninitialize() };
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

#[test]
fn clock_hands_show_the_time() {
    use std::f32::consts::{FRAC_PI_2, PI};
    let close = |a: f32, b: f32| {
        let d = (a - b).rem_euclid(2. * PI);
        d < 1e-4 || 2. * PI - d < 1e-4
    };
    // Twelve o'clock: both up. Three: hour right, minute up. Half past six: hour between six
    // and seven, minute down. 21:45 is a quarter to ten.
    let cases = [(0., -FRAC_PI_2, -FRAC_PI_2), (15., 0., -FRAC_PI_2), (6.5, FRAC_PI_2 + PI / 12., FRAC_PI_2), (21.75, -FRAC_PI_2 + 9.75 / 12. * 2. * PI, PI)];
    for (hours, hour, minute) in cases {
        let (h, m) = room::hand_angles(hours);
        assert!(close(h, hour) && close(m, minute), "{hours}: {h} {m}");
    }
    // Fixed in tests, so frames drawn twice compare equal.
    assert_eq!(room::local_hours(), room::local_hours());
}
