//! A browser-like window with a tab strip, a toolbar and buttons, and the cat walking on its
//! elements (issue #36): cargo run -p windmill-cat --example browser -- out.png|out.gif
//!
//! She is sent to the tab strip, along the toolbar, onto a button and the address bar; then the
//! elements vanish (a menu opens, the page re-lays out) and she drops to where she can stand.
use windmill_cat::body::Goal;
use windmill_cat::math::*;
use windmill_cat::nav::Graph;
use windmill_cat::sim::{Cat, Input, Settings};
use windmill_cat::ui::{sample_browser, UiRole};
use windmill_cat::world::{Desk, Monitor, Rect, Surface, Window};

const FLOOR: f32 = 1040.0;
const VIEW: (usize, usize) = (640, 300);

fn fill(frame: &mut [u8], at: (f32, f32), r: Rect, c: [u8; 3]) {
    let (w, h) = VIEW;
    for y in (r.t - at.1).max(0.0) as usize..((r.b - at.1).max(0.0) as usize).min(h) {
        for x in (r.l - at.0).max(0.0) as usize..((r.r - at.0).max(0.0) as usize).min(w) {
            frame[(y * w + x) * 4..][..3].copy_from_slice(&c);
        }
    }
}

fn main() {
    let out = std::env::args().nth(1).unwrap_or("browser.png".into());
    let frame_rect = Rect::new(500.0, 520.0, 1500.0, 1000.0);
    let desk = Desk {
        monitors: vec![Monitor { rect: Rect::new(0.0, 0.0, 1920.0, 1080.0), work: Rect::new(0.0, 0.0, 1920.0, FLOOR), scale: 2.4 }],
        windows: vec![Window { id: 1, rect: frame_rect, foreground: false, caption: 31.0, still: 900.0 }],
    };
    let ui = sample_browser(1, frame_rect);
    let mut input = Input { now: 1_700_000_000.0, hour: 13.0, day: 1, cursor: v2(1850.0, 120.0), keys: 1000.0, idle: 20.0, ..Default::default() };
    let mut cat = Cat::new(Settings { seed: 7, coat: 2, ..Settings::default() }, &desk, None, input.now);
    cat.body.pos = v2(380.0, FLOOR);
    cat.body.surface = Some(Surface::Floor);
    cat.needs.energy = 0.8;
    cat.set_ui(std::slice::from_ref(&ui));
    cat.set_ui(std::slice::from_ref(&ui));
    let dt = 1.0 / 20.0;
    // Where she goes, in order: a role and the x on it.
    let tour = [(UiRole::TabStrip, 800.0), (UiRole::Toolbar, 1300.0), (UiRole::Button, 0.0), (UiRole::Edit, 900.0), (UiRole::Tab, 700.0)];
    let mut frames = Vec::new();
    let (mut stop, mut vanished) = (0usize, false);
    let mut cam = cat.pos();
    for i in 0..(36.0 / dt) as usize {
        input.now += dt as f64;
        if stop < tour.len() && !cat.body.busy_moving() && i % 20 == 0 && cat.body.on_ground() {
            let (role, x) = tour[stop];
            let w = cat.world();
            let pick = w.platforms.iter().position(|p| matches!(p.surface, Surface::Ui(id) if ui.elements.iter().any(|e| e.role == role && ui.id_of(e) == id)));
            if let Some(t) = pick {
                let g = Graph::build(w, Default::default());
                let here = w.platform_at(cat.pos()).unwrap();
                let at = if x == 0.0 { w.platforms[t].mid() } else { w.platforms[t].clamp(x) };
                if here == t || g.path(w, here, cat.pos().x, t, at).is_some() {
                    let goal = Goal { surface: w.platforms[t].surface, at: v2(at, w.platforms[t].y) };
                    let (w2, g2) = (cat.world().clone(), g);
                    if cat.body.go(&w2, &g2, goal, windmill_cat::anim::Gait::Walk) {
                        stop += 1;
                    }
                }
            }
        }
        if stop == tour.len() && !vanished && i > 24 * 20 {
            cat.set_ui(&[]);
            vanished = true;
        }
        cat.update(dt, &input);
        if i % 20 == 0 && std::env::var("TRACE").is_ok() {
            eprintln!("{:>3}s stop {stop} pos {:?} on {:?} act {:?}", i / 20, cat.pos(), cat.world().platform_at(cat.pos()).map(|p| cat.world().platforms[p].surface), cat.activity());
        }
        if i % 3 != 0 {
            continue;
        }
        cam = cam.lerp(cat.pos(), 0.2);
        let at = ((cam.x - VIEW.0 as f32 * 0.5).round(), (cam.y - VIEW.1 as f32 * 0.6).round().min(1080.0 - VIEW.1 as f32));
        let mut frame = vec![0u8; VIEW.0 * VIEW.1 * 4];
        for px in frame.chunks_exact_mut(4) {
            px.copy_from_slice(&[226, 228, 234, 255]);
        }
        for w in &cat.world().desk.windows {
            fill(&mut frame, at, w.rect, [250, 250, 252]);
            if !vanished {
                for e in &ui.elements {
                    let c = match e.role {
                        UiRole::TabStrip => [196, 208, 232],
                        UiRole::Tab => [160, 185, 230],
                        UiRole::Toolbar => [214, 220, 232],
                        UiRole::Button => [120, 140, 190],
                        UiRole::Edit => [255, 255, 255],
                        UiRole::ControlBar => [90, 90, 100],
                        UiRole::Header => [232, 236, 244],
                    };
                    fill(&mut frame, at, e.rect, c);
                }
            }
        }
        fill(&mut frame, at, Rect::new(-1e4, FLOOR, 1e4, 1080.0), [200, 203, 212]);
        if let Some((img, p)) = cat.render() {
            for yy in 0..img.h {
                for xx in 0..img.w {
                    let (sx, sy) = (p.0 + xx as i32 - at.0 as i32, p.1 + yy as i32 - at.1 as i32);
                    if sx < 0 || sy < 0 || sx >= VIEW.0 as i32 || sy >= VIEW.1 as i32 {
                        continue;
                    }
                    let s = &img.px[(yy * img.w + xx) * 4..][..4];
                    let a = s[3] as u32;
                    let o = &mut frame[(sy as usize * VIEW.0 + sx as usize) * 4..][..4];
                    for c in 0..3 {
                        o[c] = (s[2 - c] as u32 + o[c] as u32 * (255 - a) / 255).min(255) as u8;
                    }
                }
            }
        }
        frames.push(frame);
    }
    if out.ends_with(".png") {
        let (n, cols) = (12usize.min(frames.len()), 3usize);
        let (w, h) = VIEW;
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
        std::fs::write(&out, windmill_cat::png::encode_rgba(w * cols, h * rows, &sheet)).unwrap();
    } else {
        std::fs::write(&out, windmill_cat::gif::encode(VIEW.0, VIEW.1, &frames, 5)).unwrap();
    }
    eprintln!("{} frames, tour stop {stop}, vanished {vanished}", frames.len());
}
