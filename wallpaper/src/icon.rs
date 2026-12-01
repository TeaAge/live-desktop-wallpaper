//! The windmill icon, drawn in code: dark disc, golden line through a pivot, a few points.
//! Shared by the tray icon (at run time) and the icon embedded in the exe (`build.rs`).

/// `size`×`size` pixels, rows top to bottom, as BGRA bytes with straight (not premultiplied) alpha.
pub fn windmill_bgra(size: usize) -> Vec<u8> {
    let s = size.max(16);
    let mut px = vec![[0f32; 4]; s * s]; // straight RGBA
    let k = s as f32 / 32.0;
    let c = s as f32 / 2.0;
    let cover = |d: f32| (0.5 - d).clamp(0.0, 1.0); // signed distance -> coverage
    let over = |dst: &mut [f32; 4], rgb: [f32; 3], a: f32| {
        let out_a = a + dst[3] * (1.0 - a);
        if out_a > 0.0 {
            for i in 0..3 {
                dst[i] = (rgb[i] * a + dst[i] * dst[3] * (1.0 - a)) / out_a;
            }
        }
        dst[3] = out_a;
    };
    let hex = |v: u32| [((v >> 16) & 255) as f32 / 255.0, ((v >> 8) & 255) as f32 / 255.0, (v & 255) as f32 / 255.0];
    let (dx, dy) = (0.819_f32, -0.574_f32); // line direction, about 35 degrees
    let dots = [(-8.5, -3.0), (6.0, 7.5), (-3.5, 9.0), (8.5, -8.0), (-6.5, -10.0)];
    for y in 0..s {
        for x in 0..s {
            let (fx, fy) = (x as f32 + 0.5 - c, y as f32 + 0.5 - c);
            let p = &mut px[y * s + x];
            let disc = fx.hypot(fy) - 15.5 * k;
            over(p, hex(0x0B1020), cover(disc));
            let inside = cover(disc);
            let line = (fx * dy - fy * dx).abs() - 1.1 * k;
            over(p, hex(0xFFDB99), cover(line) * inside);
            for (ox, oy) in dots {
                let d = (fx - ox * k).hypot(fy - oy * k) - 1.7 * k;
                over(p, hex(0xB3CCFF), cover(d) * inside);
            }
            let pivot = fx.hypot(fy) - 2.8 * k;
            over(p, hex(0xFFCC66), cover(pivot));
        }
    }
    px.iter()
        .flat_map(|p| {
            let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            [b(p[2]), b(p[1]), b(p[0]), b(p[3])]
        })
        .collect()
}
