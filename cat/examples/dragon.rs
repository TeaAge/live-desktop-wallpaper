//! Render a simulated dragon visit: cargo run -p windmill-cat --example dragon -- out.png [scale]
use windmill_cat::dragon::{Dragon, DragonExpression, DragonInput, DragonPhase, EntryStyle, PerchKind};
use windmill_cat::png;
use windmill_cat::raster::Image;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let path = args.get(1).cloned().unwrap_or_else(|| "dragon.png".into());
    let scale: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(4).clamp(1, 16);
    let input = DragonInput { calm: true, perch_valid: true, perch: Some(PerchKind::Window), ..Default::default() };

    // Pick a deterministic seed whose first naturally scheduled visit includes a clumsy entry.
    let mut dragon = (0..64).find_map(|seed| {
        let mut d = Dragon::new(seed);
        d.set_frequency(2);
        for _ in 0..16_100 {
            d.step(0.25, input);
            if d.state.phase != DragonPhase::Away {
                return (d.state.entry == EntryStyle::Clumsy).then_some(d);
            }
        }
        None
    }).expect("one of the deterministic trial seeds should produce a clumsy visit");

    let mut frames = Vec::new();
    frames.push(render(&dragon, scale)); // entering glide toward the perch
    advance_until(&mut dragon, input, 100, |d| d.state.phase == DragonPhase::Flying);
    frames.push(render(&dragon, scale));
    advance_until(&mut dragon, input, 40, |d| d.state.phase == DragonPhase::Tumbling);
    frames.push(render(&dragon, scale)); // intentional clumsy crash
    advance_until(&mut dragon, input, 30, |d| d.state.phase == DragonPhase::Dazed);
    frames.push(render(&dragon, scale)); // dazed, with orbiting stars
    advance_until(&mut dragon, input, 100, |d| d.state.phase == DragonPhase::Perched);
    frames.push(render(&dragon, scale));

    for expression in [DragonExpression::Doze, DragonExpression::Preen, DragonExpression::Puff] {
        advance_until(&mut dragon, input, 300, |d| d.state.phase == DragonPhase::Perched && d.state.expression == expression);
        frames.push(render(&dragon, scale));
    }
    dragon.step(0.05, DragonInput { calm: true, perch_valid: true, perch: Some(PerchKind::Window), clicked: true, ..Default::default() });
    frames.push(render(&dragon, scale)); // upward departure after the click

    let cell = 24 * scale;
    let (w, h) = (cell * frames.len(), cell);
    let mut rgba = vec![0u8; w * h * 4];
    for (col, img) in frames.iter().enumerate() {
        for y in 0..cell { for x in 0..cell {
            let s = (y * cell + x) * 4;
            let d = (y * w + col * cell + x) * 4;
            let a = img.px[s + 3] as u32;
            let un = |c: u8| if a == 0 { 0 } else { ((c as u32 * 255 + a / 2) / a).min(255) as u8 };
            rgba[d..d + 4].copy_from_slice(&[un(img.px[s + 2]), un(img.px[s + 1]), un(img.px[s]), img.px[s + 3]]);
        } }
    }
    std::fs::write(path, png::encode_rgba(w, h, &rgba)).unwrap();
}

fn render(dragon: &Dragon, scale: usize) -> Image {
    let mut img = Image::default();
    dragon.draw(&mut img, scale);
    img
}

fn advance_until<F: Fn(&Dragon) -> bool>(dragon: &mut Dragon, input: DragonInput, limit: usize, done: F) {
    for _ in 0..limit {
        if done(dragon) { return; }
        dragon.step(0.05, input);
    }
    assert!(done(dragon), "the simulated dragon did not reach the requested scene in time");
}
