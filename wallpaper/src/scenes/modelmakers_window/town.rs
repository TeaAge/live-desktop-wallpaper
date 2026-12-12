//! The town, at cutting-mat scale. All masonry and window furniture share
//! the units of the model, down to the last tenth of a millimetre.
use super::{
    camera::{mix, World, HALF_H, HALF_W},
    paint::*,
};
const ROOF: Color = 0x243040;
const TRIM: Color = 0x482835;
const COPPER: Color = 0x518181;

pub(super) fn model(a: &mut Art, w: World) {
    let k = w.town;
    let seed = mix(w.seed ^ 0xb1d6e);
    a.ellipse(336., 266., 195., 24., 0x110e1b, 0.77);
    // Laminated wood. Alternate the grain at the exposed end of each ply.
    a.rect(156., 270., 356., 13., 0x34212a);
    for (dy, c) in [(8., 0x956044), (6., 0x5b352f), (4., 0xb97546), (2., 0x824735), (0., 0xecac62)] {
        a.rect(156., 271. + dy, 356., 2., c);
    }
    a.poly([(223., 182.), (452., 182.), (512., 271.), (156., 271.)], 0xffd791);
    a.poly([(224., 183.), (451., 183.), (508., 269.), (160., 269.)], [0x777878, 0x758265, 0x657980][k]);
    // A row of slate backs closes the gaps in the skyline. At street
    // distance this opaque layer also hides the entire workbench.
    a.grad(243., 151., 197., 67., 0x414458, 0x2a2335);
    for j in 0..11 {
        let n = mix(seed ^ j ^ 0x7e1);
        let x = 243. + j as f32 * 18.;
        let y = 151. - (n % 10) as f32;
        a.rect(x, y - 0.15, 18.1, 152.15 - y, 0x414458);
        a.tri((x, y), (x + 8., y - 6.), (x + 18., y), 0x414458);
        a.rect(x + 11., y - 9., 2., 11., 0x414458);
        for i in 0..4 {
            a.tint(x + 2. + i as f32 * 3.7, y + 4., 1.4, 2.4, 0xffcb70, if (n >> i) & 1 == 1 { 0.52 } else { 0.12 });
        }
    }
    alley(a, w);
    a.detail = 0.6;
    for i in 0..118 {
        let n = mix(seed ^ i);
        let x = 161. + (n % 344) as f32;
        let y = 271. + ((n >> 16) % 10) as f32;
        a.tint(x, y, 1. + (n % 7) as f32, 0.45, 0x492c2a, 0.5);
    }
    a.detail = 0.;
    let x = w.x;
    // The skyline sits well behind the attic. The two sides of the
    // approach are always kept clear, even with a tall, narrow crop.
    for i in 0..10 {
        let n = mix(seed ^ i);
        let u = 226. + i as f32 * 24.;
        if (u - x).abs() < 27. {
            continue;
        }
        let h = 24. + (n % 27) as f32;
        house(a, u, 192., 22., h, n, true);
    }
    match k {
        0 => {
            tower(a, TOWER_DIAL.0, TOWER_DIAL.1 + 61., false);
        }
        1 => {
            greenhouse(a, 247., 199., 40.);
            greenhouse(a, 419., 193., 38.);
        }
        _ => {
            tower(a, 246., 200., true);
            mast(a, 292., 202., 66.);
        }
    }
    for i in 0..8 {
        let n = mix(seed ^ 51 ^ i);
        let u = 216. + i as f32 * 35.;
        if (u - x).abs() < 32. {
            continue;
        }
        if k == 1 && i % 3 == 0 {
            greenhouse(a, u, 214., 32.);
        } else {
            house(a, u, 212. + (n % 6) as f32, 27. + (n % 5) as f32, 30. + (n % 15) as f32, n, false);
        }
    }
    destination(a, w);
    balcony(a, w);
    let quay = if k == 2 { 214. } else { 222. };
    if k != 1 {
        a.poly([(207., quay), (465., quay), (504., 265.), (168., 265.)], 0x1e4958);
        a.poly([(207., quay), (465., quay), (479., quay + 16.), (193., quay + 16.)], 0x203849);
        a.motion(Moving::Water);
    } else {
        for j in 0..3 {
            let y = 226. + j as f32 * 14.;
            a.rect(204., y, 264., 7., 0x44503f);
            a.rect(205., y, 262., 1.4, 0xa6a76c);
        }
    }
    bridge(a);
    for &(u, v, s) in &[(216., 228., 16.), (244., 239., 20.), (270., 221., 12.), (308., 218., 10.), (453., 223., 18.), (466., 235., 14.), (485., 261., 17.), (188., 262., 16.)] {
        tree(a, u, v, s, seed ^ u as u64);
    }
    // Chimneys on the near bank mask the tram as it comes and goes.
    match k {
        0 => {
            house(a, 221., 258., 36., 44., seed ^ 18, false);
            house(a, 263., 261., 30., 27., seed ^ 32, false);
            house(a, 452., 262., 37., 39., seed ^ 63, false);
            boat(a, 342., 257., 1.);
        }
        1 => {
            greenhouse(a, 271., 260., 58.);
            greenhouse(a, 398., 259., 61.);
            for j in 0..7 {
                tree(a, 304. + j as f32 * 10., 260., 9., seed ^ j);
            }
        }
        _ => {
            boat(a, 246., 254., 1.5);
            mast(a, 244., 251., 64.);
            boat(a, 320., 246., 0.9);
            mast(a, 321., 244., 35.);
            house(a, 461., 263., 39., 23., seed ^ 71, false);
        }
    }
    for &u in &[201., 292., 416., 473.] {
        tree(a, u, 266., 11., seed ^ u as u64);
    }
    for u in [182., 500.] {
        a.ellipse(u, 266., 4., 1., INK, 0.6);
        a.line((u, 266.), (u - 1., 255.), 0.8, 0xc3b194);
        a.oval(u - 1., 255., 2., 2., 0xb14236);
        a.oval(u - 1.6, 254.4, 0.7, 0.7, LIGHT);
    }
}

fn house(a: &mut Art, x: f32, y: f32, b: f32, h: f32, n: u64, far: bool) {
    let (u, v) = (x - b / 2., y - h);
    let side = if x < 338. { -6. } else { 6. };
    let wall = if far { [0x9a7062, 0xa39078, 0x69757a, 0x795458][n as usize % 4] } else { [0xd98b5b, 0xe5b67c, 0x729290, 0x9d5151, 0x64768a, 0xd39872][n as usize % 6] };
    let roof = [0xa14132, 0x335463, 0x633947, 0x2a4250, 0xb75c39][(n >> 8) as usize % 5];
    let peak = 9. + (n % 6) as f32;
    let e = if side > 0. { u + b } else { u };
    a.ellipse(x, y, b * 0.78, 2., INK, 0.66);
    a.poly([(e, v), (e + side, v - 4.), (e + side, y - 4.), (e, y)], blend(wall, INK, 151));
    a.grad(u, v, b, h, wall, blend(wall, INK, 75));
    a.rect(u, y - 1.5, b, 1.5, TRIM);
    let chimney = x + b * 0.24;
    a.rect(chimney, v - peak - 4., 3.5, 10., TRIM);
    a.rect(chimney, v - peak - 4., 1.1, 10., 0xc57750);
    a.rect(chimney - 0.8, v - peak - 5., 5., 1.6, ROOF);
    a.rect(chimney - 0.8, v - peak - 5., 5., 0.4, GOLD);
    if n % 3 == 0 {
        a.tri((u, v), (x, v - peak), (u + b, v), wall);
        a.line((u - 2., v + 0.5), (x, v - peak - 1.), 2., ROOF);
        a.line((x, v - peak - 1.), (u + b + 2., v + 0.5), 2., roof);
        a.oval(x, v - 4., 2., 2., TRIM);
        a.oval(x, v - 4., 1.2, 1.2, 0xffac54);
    } else {
        a.poly([(u - 2., v), (u + 3., v - peak), (u + b - 1., v - peak), (u + b + 2., v)], roof);
        a.rect(u + 2., v - peak, b - 2., 0.9, 0xdf9460);
        a.rect(u - 2., v, b + 4., 1.5, ROOF);
        a.tint(u, v + 1.5, b, 2., INK, 0.37);
        a.detail = 0.55;
        for i in 1..5 {
            a.tint(u + 2. - i as f32 * 0.7, v - peak + peak * i as f32 * 0.2, b - 2. + i as f32, 0.46, INK, 0.55);
        }
        a.rect(x - 4., v - 6., 6., 6., wall);
        a.tri((x - 5., v - 6.), (x - 1., v - 10.), (x + 3., v - 6.), ROOF);
        a.rect(x - 2.5, v - 5., 3., 4., 0xffbf6a);
        a.detail = 0.;
    }
    let rows = (h / 11.) as usize;
    let step = h / rows as f32;
    for j in 0..rows {
        let t = v + j as f32 * step + 3.;
        a.tint(u, t - 2.4, b, 0.6, INK, 0.47);
        for i in 0..3 {
            let mid = u + b * (i as f32 + 0.5) / 3.;
            let lit = n & (1 << (j * 3 + i + 27)) != 0;
            if j + 1 == rows && i == 1 {
                a.rect(mid - 2.5, t - 0.7, 5., y - t, TRIM);
                a.rect(mid - 1.8, t, 3.6, y - t - 0.4, 0x2f4a51);
                a.rect(mid - 1., t + 0.8, 2., 2.8, GOLD);
                a.oval(mid + 1., y - 3., 0.33, 0.33, LIGHT);
            } else {
                a.rect(mid - 2.4, t, 4.8, 6.6, 0x432b38);
                a.rect(mid - 1.8, t + 0.7, 3.6, 5.2, if lit { [0xffc674, 0xf09b51, 0xffdb94][i] } else { 0x2c4556 });
                a.detail = 0.47;
                a.rect(mid - 2., t + 2.6, 4., 0.45, TRIM);
                a.rect(mid - 0.2, t, 0.4, 6., TRIM);
                a.rect(mid - 2.9, t + 6.6, 5.8, 0.58, 0xffbc7b);
                a.detail = 0.;
                if lit {
                    a.glow(mid, t + 4., 5.8, 7., 0xffb33e, 0.18);
                }
            }
        }
    }
    if !far {
        a.detail = 0.72;
        for j in 0..14 {
            let k = mix(n ^ j);
            let dx = if j % 2 == 0 { 0. } else { b - 2.4 };
            a.tint(u + dx, y - 3. - ((k >> 4) % (h as u64 - 5)) as f32, 2.4, 0.7, INK, 0.24);
        }
        a.rect(u + 0.65, v, 0.7, h, 0x563838);
        a.rect(u + 1., v, 0.3, h, 0xffc37b);
        a.detail = 0.;
    }
}

fn destination(a: &mut Art, w: World) {
    let (x, y) = (w.x, w.y);
    let k = w.town;
    let wall = [0xb9573c, 0xcf975a, 0x498088][k];
    let roof = [0x304755, 0x345c54, 0x743745][k];
    let edge = [0xf8b66d, 0xffcf88, 0xe7be82][k];
    let base = 213.;
    a.ellipse(x, base, 27., 3., INK, 0.65);
    a.grad(x - 20., y - 13., 40., base - y + 13., wall, blend(wall, INK, 108));
    a.poly([(x + 20., y - 13.), (x + 26., y - 19.), (x + 26., base - 6.), (x + 20., base)], 0x502e36);
    a.rect(x - 20., base - 3., 40., 3., TRIM);
    a.detail = 1.1;
    // Slipped courses, worn mortar and quoins. Keep the centre clear.
    for j in 0..52 {
        let v = y - 12. + j as f32 * 1.25;
        if v > base - 3. {
            break;
        }
        for i in 0..12 {
            let u = x - 20. + i as f32 * 3.43 + (j % 2) as f32 * 1.6;
            if u > x + 17. || ((u - x).abs() < 11. && (v - y).abs() < 6.) {
                continue;
            }
            let h = mix(w.seed ^ (i + j * 17));
            let c = if h % 2 == 0 { 0xffb875 } else { 0x3c2231 };
            a.tint(u, v, 2.95, 1., c, 0.04 + (h % 19) as f32 * 0.01);
            a.tint(u, v + 1., 3.45, 0.17, 0x3b2432, 0.48);
        }
        if j % 2 == 0 {
            for s in [-1., 1.] {
                a.rect(x + s * 18.6 - 1.1, v, 2.2, 1.26, blend(wall, edge, 110));
            }
        }
    }
    a.detail = 0.;
    let ridge = y - 28.;
    for off in [-15., 11.] {
        a.rect(x + off, ridge - 6., 4., 14., 0x6a3434);
        a.rect(x + off, ridge - 6., 1., 14., 0xda7348);
        a.rect(x + off - 0.7, ridge - 7., 5.4, 1.4, ROOF);
        a.rect(x + off - 0.7, ridge - 7., 5.4, 0.45, edge);
    }
    a.poly([(x - 22., y - 12.), (x - 16., ridge), (x + 18., ridge), (x + 24., y - 12.)], roof);
    a.rect(x - 17., ridge, 36., 0.9, edge);
    for j in 1..8 {
        let v = ridge + j as f32 * 2.;
        a.tint(x - 16. - j as f32 * 0.75, v, 34. + j as f32 * 1.5, 0.6, INK, 0.7);
        a.tint(x - 16. - j as f32 * 0.75, v + 0.6, 34. + j as f32 * 1.5, 0.23, COPPER, 0.85);
    }
    a.rect(x - 22., y - 13., 45., 1.4, INK);
    a.rect(x - 22., y - 13., 45., 0.46, edge);
    a.tint(x - 20., y - 11.6, 40., 2., INK, 0.4);
    // The bakery gable gives way to a stepped parapet or a ship's wheel.
    if k == 1 {
        for j in 0..5 {
            let b = 12. - j as f32 * 2.;
            a.rect(x - b, y - 15. - j as f32 * 3., b * 2., 3., wall);
            a.rect(x - b - 0.5, y - 15. - j as f32 * 3., b * 2. + 1., 0.72, edge);
        }
    } else if k == 2 {
        a.oval(x, y - 14., 10., 10., 0x402a36);
        a.oval(x, y - 14., 9.2, 9.2, edge);
        a.oval(x, y - 14., 8.5, 8.5, wall);
        for j in 0..12 {
            let t = j as f32 * std::f32::consts::TAU / 12.;
            a.line((x + 4. * t.sin(), y - 16. + 4. * t.cos()), (x + 6. * t.sin(), y - 16. + 6. * t.cos()), 0.65, edge);
        }
    } else {
        a.tri((x - 11., y - 12.), (x, y - 25.), (x + 11., y - 12.), wall);
        for s in [-1., 1.] {
            a.line((x, y - 25.), (x + s * 12., y - 12.), 1.8, INK);
            a.line((x, y - 26.), (x + s * 12., y - 13.), 0.63, edge);
        }
    }
    a.oval(x, y - 17., 2.8, 2.8, TRIM);
    a.oval(x, y - 17., 1.95, 1.95, LIGHT);
    a.rect(x - 0.25, y - 19., 0.5, 4., TRIM);
    a.rect(x - 2., y - 17., 4., 0.45, TRIM);
    a.line((x, ridge - 7.), (x, y - 25.), 0.46, TRIM);
    keepsake(a, x, ridge - 6., 2.7, w.id);
    // Street level shopfront, transoms, pleated sun blind.
    let shop = base - 15.;
    a.rect(x - 17., shop, 34., 15., 0x342739);
    for i in 0..6 {
        let u = x - 16. + i as f32 * 5.45;
        a.grad(u, shop + 1., 4.7, 10., 0xff9637, 0xffdf8c);
        a.rect(u, shop + 4., 4.7, 0.55, 0x674033);
        a.rect(u, shop + 10., 4.7, 0.7, 0x874432);
        for j in 0..3 {
            let h = (mix(w.seed ^ (i * 4 + j)) % 4) as f32 * 0.42 + 0.6;
            a.rect(u + 0.5 + j as f32 * 1.2, shop + 10. - h, 0.9, h, 0x593033);
        }
    }
    a.rect(x - 3., shop, 6., 15., 0x1b3943);
    a.rect(x - 2., shop + 2., 4., 6., GOLD);
    a.rect(x - 1., shop + 13., 8., 1., 0x8c5c4b);
    if shop - y > 15. {
        a.rect(x - 19., y + 11., 38., 0.9, TRIM);
        for i in 0..5 {
            let u = x - 16. + i as f32 * 7.;
            let h = shop - y - 15.;
            a.rect(u, y + 12.5, 4.7, h, 0x412b37);
            a.rect(u + 0.6, y + 13., 3.5, h - 1., if i % 2 == 0 { GOLD } else { 0x395367 });
            a.rect(u + 2., y + 13., 0.46, h - 1., TRIM);
            a.rect(u, y + 12.5 + h * 0.43, 4.6, 0.42, TRIM);
        }
    }
    if k == 1 {
        for j in 0..4 {
            let v = y + 17. + j as f32 * 3.;
            a.rect(x - 18., v, 36., 0.47, 0x44615b);
        }
    }
    for i in 0..15 {
        let u = x - 18. + i as f32 * 2.4;
        let c = if i % 2 == 0 { [0xc64c31, 0x528265, 0x355161][k] } else { 0xffcb81 };
        let hem = blend(c, TRIM, 54);
        a.oval(u + 1.2, shop + 2., 1.2, 1., hem);
        a.grad(u - 0.02, shop - 2., 2.44, 4.05, c, hem);
    }
    // Deep reveal, swung shutters, brass catches and window box.
    a.glow(x, y, 23., 15., 0xffac37, 0.52);
    a.rect(x - 12.5, y - 8., 25., 16., 0x482433);
    for s in [-1., 1.] {
        let u = x + s * 14.75 - 2.25;
        a.rect(u, y - 7., 4.5, 14., 0x223342);
        a.rect(u + 0.42, y - 6.7, 3.7, 13.2, 0x37605f);
        a.detail = 1.45;
        for i in 0..16 {
            a.rect(u + 0.7, y - 6.3 + i as f32 * 0.79, 3.1, 0.34, 0x192f3b);
            a.rect(u + 0.7, y - 6.2 + i as f32 * 0.79, 3.1, 0.1, 0x95ab83);
        }
        for v in [y - 4.9, y + 4.4] {
            a.rect(u + 1., v, 3., 0.54, 0x132331);
            a.oval(u + 2., v + 0.27, 0.13, 0.13, GOLD);
        }
        a.detail = 0.;
    }
    a.rect(x - 12., y - 7.7, 24., 15.4, edge);
    a.rect(x - 11.6, y - 7.35, 23.2, 14.7, 0x925135);
    a.rect(x - 11., y - 6.95, 22., 13.9, 0x502536);
    a.rect(x - 10.6, y - 6.28, 21.2, 12.56, 0xffb64c);
    a.rect(x - HALF_W, y - HALF_H, 2. * HALF_W, 2. * HALF_H, LIGHT);
    a.interior();
    a.motion(Moving::Glass);
    // The thin glazing bead covers only the boundary samples.
    for s in [-1., 1.] {
        a.rect(x + s * 10.08 - 0.17, y - 5.8, 0.34, 11.6, 0xffd485);
        a.rect(x - 10.34, y + s * 5.76 - 0.12, 20.68, 0.24, LIGHT);
    }
    a.rect(x - 13.4, y + 7.3, 26.8, 1.7, 0x6c3731);
    a.tint(x - 13., y + 9., 26., 0.74, INK, 0.49);
    a.rect(x - 13.4, y + 7.3, 26.8, 0.45, 0xffd786);
    for u in [x - 10., x + 9.] {
        a.rect(u - 1.8, y + 5.9, 3.6, 1.4, 0x9c3d2c);
        a.rect(u - 2., y + 5.65, 4., 0.45, 0xff9951);
        for j in 0..11 {
            let n = mix(w.seed ^ j);
            let d = u - 1.26 + (n % 27) as f32 * 0.1;
            let v = y + 4.82 + ((n >> 7) % 9) as f32 * 0.11;
            a.line((u, y + 5.9), (d, v), 0.23, 0x405e44);
            a.oval(d, v, 0.39, 0.28, if j % 3 == 0 { 0xf04b33 } else { 0x648146 });
            a.oval(d - 0.09, v - 0.06, 0.2, 0.12, if j % 3 == 0 { 0xffbf67 } else { 0xa4a453 });
        }
    }
}

pub(super) fn glass(a: &mut Art, w: World, scale: f32, time: f64, hover: f32) {
    let (x, y) = (w.x, w.y);
    let hover = hover * ((32. - scale) / 6.).clamp(0., 1.);
    // Condensation trails stay on this pane, disappearing as we go
    // through it. The snow or rain beyond belongs to the next room.
    let opacity = ((scale - 3.) / 5.).clamp(0., 1.) * ((28. - scale) / 8.).clamp(0., 1.);
    if opacity > 0. && w.family == 0 {
        for j in 0..14 {
            let hash = mix(w.seed ^ j ^ 0x721);
            let u = x - 9.4 + (hash % 1880) as f32 * 0.01;
            let phase = (time * (0.022 + ((hash >> 20) % 42) as f64 * 0.001) + (hash % 211) as f64 / 211.).fract() as f32;
            let v = y - 4.8 + 9.9 * phase;
            let fade = opacity * 4. * phase * (1. - phase);
            a.tint(u, v - 0.8, 0.038, 0.76, 0xc0d9e3, fade * 0.21);
            a.ellipse(u, v, 0.066, 0.099, 0xffefd2, fade * 0.57);
        }
    }
    let warmth = (1. - scale / 17.).clamp(0., 1.) * (1. - 0.86 * hover);
    a.tint(x - 10., y - 5.7, 20., 11.4, 0xffad43, warmth * warmth * 0.86);
    a.glow(x, y, 17., 14., 0xffc64a, warmth * warmth * 0.55);
    a.glow(x, y, 9., 5.5, 0xffec9c, warmth * warmth * 0.54);
    for (u, width) in [(-6., 1.8), (-3.7, 0.5), (7., 1.3)] {
        a.veil([(x + u, y - 5.7), (x + u + width, y - 5.7), (x + u + width - 3.7, y + 5.7), (x + u - 3.7, y + 5.7)], 0xffedb5, (1. - scale / 32.).max(0.) * 0.16 * (1. - hover));
    }
    if hover > 0.01 {
        // Catch the light in the glass and clear the view beyond it.
        for sign in [-1., 1.] {
            a.tint(x - 10.2, y + sign * HALF_H - 0.16, 20.4, 0.32, 0xfff3bd, hover);
            a.tint(x + sign * HALF_W - 0.16, y - HALF_H, 0.32, 11.4, 0xfff3bd, hover);
            let u = (time * 1.4).sin() as f32 * sign * 9.5;
            a.glow(x + u, y + sign * HALF_H, 4., 1.4, LIGHT, hover * 0.8);
            a.ellipse(x + u, y + sign * HALF_H, 0.9, 0.16, 0xffffe8, hover);
        }
    }
}

pub(super) fn keepsake(a: &mut Art, x: f32, y: f32, r: f32, id: u64) {
    let p = |i: f32, j: f32| (x + i * r, y + j * r);
    // The emblem above each destination turns up as a little object on
    // the next desk. Keep its silhouette legible even at thumbnail size.
    match id % 6 {
        0 => {
            // Vermilion origami crane
            a.tri(p(-1.6, -0.2), p(0.5, -0.3), p(-0.2, 0.4), 0xe93924);
            a.tri(p(-0.9, -1.2), p(0.6, -0.35), p(0., 0.22), 0xff6742);
            a.tri(p(-0.5, 0.), p(0.6, -0.33), p(-0.8, 0.78), 0xa7272c);
            a.tri(p(0.38, 0.), p(0.96, -1.25), p(1., -0.8), 0xff4827);
            a.tri(p(0.96, -1.25), p(1.47, -0.86), p(0.8, -0.91), 0xffaf54);
        }
        1 => {
            a.oval(x, y, r * 0.95, r * 0.95, 0xb86536);
            a.oval(x, y, r * 0.76, r * 0.76, 0xffdf89);
            a.tri(p(-0.7, 0.55), p(0.7, -0.55), p(0.18, 0.22), 0xb22f33);
            a.tri(p(-0.7, 0.55), p(0.7, -0.55), p(-0.16, -0.23), 0x255269);
        }
        2 => {
            a.line(p(0., 0.8), p(0., -1.1), r * 0.16, 0x394135);
            for s in [-1., 1.] {
                a.tri(p(0., 0.2), p(s, -0.5), p(s * 0.7, 0.43), 0x799350);
            }
            a.oval(x, y - r * 0.8, r * 0.56, r * 0.5, 0xfe5333);
            a.oval(x - r * 0.13, y - r * 0.9, r * 0.21, r * 0.21, LIGHT);
        }
        3 => {
            a.line(p(0., 0.5), p(0., 1.12), 0.16 * r, 0xaa3e33);
            a.shaded_oval(x, y - 0.1 * r, 0.76 * r, 0.88 * r, 0xffc15c, 0xb83f34);
            for i in -2..=2 {
                let v = i as f32 * 0.24 - 0.1;
                let u = (1. - (i as f32).abs() * 0.09) * 0.77;
                a.line(p(-u, v), p(u, v), 0.05 * r, 0x993c36);
            }
            for h in [-0.95, 0.75] {
                a.line(p(-0.39, h), p(0.39, h), 0.16 * r, 0x512d35);
            }
            a.glow(x, y, r, r, 0xffdf80, 0.67);
        }
        4 => {
            a.poly([p(-1.35, 0.18), p(1.35, 0.18), p(0.68, 0.71), p(-0.69, 0.71)], 0x234d69);
            a.tri(p(-0.1, -1.24), p(-0.1, 0.1), p(-1.13, 0.1), 0xfff0cc);
            a.tri(p(0., -0.83), p(0., 0.1), p(1.01, 0.1), 0x2d99ab);
            a.line(p(-1.18, 0.29), p(1.13, 0.29), 0.13 * r, 0xea6e46);
        }
        _ => {
            for i in 0..5 {
                let angle = i as f32 * std::f32::consts::TAU / 5.;
                let (s, c) = angle.sin_cos();
                let tip = p(1.06 * s, -1.06 * c);
                a.tri(p(-0.36 * c, -0.36 * s), tip, (x, y), 0xff9a4f);
                a.tri(p(0.36 * c, 0.36 * s), tip, (x, y), 0xd95342);
                a.oval(x + 0.49 * r * s, y - 0.49 * r * c, 0.067 * r, 0.067 * r, 0xffefb5);
            }
            a.oval(x, y, r * 0.23, r * 0.23, 0xffdf8d);
        }
    }
}

fn bridge(a: &mut Art) {
    // The girders and handrail are drawn in front of the passing cars.
    for j in 0..5 {
        let x = 219. + j as f32 * 49.;
        a.rect(x - 1., 223., 51., 17., 0x4c3a40);
        // Continuous curved soffit with recessed masonry joints.
        a.dome(x + 24., 240., 22., 14., 0xe4ac74, 0x976048);
        a.dome(x + 24., 240., 19.5, 12.2, 0x512d33, 0x885341);
        a.dome(x + 24., 240., 18.7, 11.4, 0x101f31, 0x203849);
        for i in 1..13 {
            let t = i as f32 * std::f32::consts::PI / 13.;
            a.line((x + 24. + 19.5 * t.cos(), 240. - 12.2 * t.sin()), (x + 24. + 22. * t.cos(), 240. - 14. * t.sin()), 0.34, 0x6a4140);
        }
    }
    for j in 0..=5 {
        let x = 218.5 + j as f32 * 49.;
        a.grad(x - 3., 228., 6., 14., 0x8e5a48, 0x653a38);
        a.rect(x - 2.7, 228., 1.2, 14., 0xd49261);
        a.rect(x - 3.8, 227., 7.6, 1.4, 0xc98d5e);
        a.rect(x - 4.5, 241., 9., 2., TRIM);
    }
    a.rect(214., 221., 253., 4., 0x332732);
    a.motion(Moving::Traffic);
    a.rect(214., 223., 253., 1.4, 0xb87e59);
    a.rect(214., 225., 253., 1.2, 0x382a37);
    for j in 0..51 {
        a.rect(215. + j as f32 * 5., 219., 0.6, 4.2, ROOF);
    }
    a.rect(214., 219., 253., 0.7, ROOF);
    for x in [237., 285., 334., 383., 432.] {
        a.rect(x - 0.7, 204., 1.4, 19., INK);
        a.rect(x - 1.6, 219., 3.2, 4., ROOF);
        a.rect(x - 1.7, 201., 3.4, 5., TRIM);
        a.rect(x - 1.1, 201.5, 2.2, 3.8, LIGHT);
        a.tri((x - 2.5, 201.), (x, 198.), (x + 2.5, 201.), INK);
        a.glow(x, 203., 7., 8., 0xffb335, 0.5);
    }
    a.line((217., 205.), (461., 205.), 0.45, 0x452a36);
}

pub(super) fn traffic(a: &mut Art, w: World, time: f64) {
    let n = mix(w.seed ^ 63);
    let phase = if w.id == 0 { 1.35 } else { (n % 628) as f64 * 0.01 };
    let angle = time * (0.058 + (n % 10) as f64 * 0.0017) + phase;
    let x = 324. - 105. * angle.cos() as f32;
    let c = [0xc13729, 0x2d8180, 0x9d3e2d][w.town];
    for u in [x, x + 20.] {
        for v in [u + 4., u + 14.] {
            a.oval(v, 221., 1.6, 1.6, INK);
        }
        a.rect(u, 211., 19., 10., 0x422335);
        a.rect(u + 0.4, 211.5, 18.2, 8.5, c);
        a.rect(u, 210.4, 19., 1.2, ROOF);
        a.rect(u + 0.4, 212., 18.2, 5.4, 0xffdb91);
        for j in 0..5 {
            a.rect(u + 0.9 + j as f32 * 3.5, 212.4, 2.6, 3.8, 0x6d4134);
            a.rect(u + 1.1 + j as f32 * 3.5, 212.7, 2.2, 2.9, 0xffb348);
        }
        a.rect(u + 0.7, 218., 17.6, 0.42, LIGHT);
        a.rect(u + 16., 215., 2., 4., 0x69323a);
    }
    a.line((x + 8., 210.), (x + 12., 205.), 0.52, INK);
    a.line((x + 12., 205.), (x + 16., 210.), 0.52, INK);
    let direction = (angle.sin() as f32 * 6.).clamp(-1., 1.);
    for s in [-1., 1.] {
        let lamp = x + 19.5 + s * 18.5;
        let strength = 0.5 + 0.5 * direction * s;
        a.ellipse(lamp, 218., 0.85, 0.8, LIGHT, strength);
        a.glow(lamp, 218., 6., 6., 0xffab35, 0.6 * strength);
    }
}

pub(super) fn water(a: &mut Art, w: World, time: f64) {
    for j in 0..106 {
        let n = mix(w.seed ^ j);
        let y = 228. + (n % 36) as f32;
        let x = 211. + ((n >> 7) % 251) as f32 + (time * 0.85 + j as f64).sin() as f32 * 2.7;
        a.tint(x, y, 1. + (n % 9) as f32, 0.7, if n % 4 == 0 { 0xffaa52 } else { 0x79b9ae }, 0.52);
    }
}
fn tree(a: &mut Art, x: f32, y: f32, h: f32, n: u64) {
    a.ellipse(x, y, h * 0.53, 1.5, INK, 0.56);
    a.rect(x - 0.6, y - h, 1.2, h, TRIM);
    let c = [0x476853, 0x8b8e3f, 0x40746a, 0xc26635][n as usize % 4];
    for (s, r) in [(0.48, 0.48), (0.73, 0.37), (0.97, 0.25)] {
        a.tri((x - h * r, y - h * s * 0.7), (x, y - h * (s + 0.37)), (x + h * r, y - h * s * 0.7), c);
        a.tri((x, y - h * s * 0.7), (x, y - h * (s + 0.37)), (x + h * r, y - h * s * 0.7), blend(c, INK, 115));
        a.line((x - h * r, y - h * s * 0.7), (x, y - h * (s + 0.37)), 0.47, 0xe3b865);
    }
}
/// Where the clock tower's dial is (only the first town has one).
const TOWER_DIAL: Point = (263., 139.);

/// The clock tower's hands at the local time.
pub(super) fn tower_hands(a: &mut Art, hours: f64) {
    let (x, y) = TOWER_DIAL;
    let (hour, minute) = super::room::hand_angles(hours);
    a.line((x, y), (x + hour.cos() * 2.6, y + hour.sin() * 2.6), 0.72, INK);
    a.line((x, y), (x + minute.cos() * 3.4, y + minute.sin() * 3.4), 0.52, INK);
    a.oval(x, y, 0.55, 0.55, TRIM);
}

fn tower(a: &mut Art, x: f32, y: f32, lighthouse: bool) {
    a.rect(x - 8., y - 69., 16., 69., 0xd49765);
    a.rect(x + 4., y - 69., 5., 69., 0x894637);
    for i in 0..3 {
        a.rect(x - 8., y - 16. - i as f32 * 16., 17., if lighthouse { 7. } else { 1.4 }, 0x944233);
        a.rect(x - 3., y - 22. - i as f32 * 16., 4., 6., ROOF);
    }
    a.rect(x - 11., y - 71., 22., 3., ROOF);
    if lighthouse {
        a.rect(x - 7., y - 80., 14., 9., GOLD);
        a.rect(x - 4., y - 80., 8., 9., LIGHT);
        a.tri((x - 11., y - 80.), (x, y - 89.), (x + 11., y - 80.), 0x8f3531);
        a.glow(x, y - 76., 24., 16., 0xffc257, 0.54);
    } else {
        a.oval(x, y - 61., 6., 6., ROOF);
        a.oval(x, y - 61., 5.3, 5.3, GOLD);
        a.shaded_oval(x, y - 61., 4.8, 4.8, LIGHT, 0xffca74);
        for i in 0..12 {
            let t = i as f32 * std::f32::consts::TAU / 12.;
            let hand = |r: f32| (x + t.cos() * r, y - 61. + t.sin() * r);
            a.line(hand(if i % 3 == 0 { 3.4 } else { 3.9 }), hand(4.5), 0.36, TRIM);
        }
        a.motion(Moving::TowerHands);
        a.tri((x - 10., y - 71.), (x, y - 96.), (x + 10., y - 71.), 0x234951);
        a.tri((x - 10., y - 71.), (x, y - 96.), (x, y - 71.), COPPER);
        a.oval(x, y - 96., 1.8, 1.8, GOLD);
    }
}

// Small glazed bays meet at the ridge. The cap stops on the foundation
// instead of carrying the lower half of an ellipse below the model.
fn greenhouse(a: &mut Art, x: f32, y: f32, b: f32) {
    let edge = |i: usize| {
        let t = i as f32 * std::f32::consts::PI / 12.;
        (x - b * 0.49 * t.cos(), y - 8. - b * 0.49 * t.sin())
    };
    a.ellipse(x, y, b * 0.57, 2., INK, 0.6);
    for j in 0..12 {
        let (p, q) = (edge(j), edge(j + 1));
        a.poly([p, q, (q.0, y - 6.), (p.0, y - 6.)], [0x3f7578, 0x538882, 0x71a198, 0x8db297, 0x94b388, 0x99b791, 0x89b18e, 0x629384, 0x44817d, 0x327278, 0x29616b, 0x215467][j]);
    }
    for i in 0..6 {
        let u = x - b * 0.34 + i as f32 * b * 0.133;
        tree(a, u, y - 5., b * (0.14 + 0.12 * (i % 2) as f32), mix(i));
    }
    for j in 0..=12 {
        let p = edge(j);
        a.line(p, (p.0, y - 6.), 0.86, 0x29414a);
    }
    let r = b * 0.49;
    a.arch(x, y - 8., r, r, 1.55, 0x203a46);
    a.arch(x, y - 8., r - 1., r - 1., 0.7, 0xf5c777);
    a.rect(x - b * 0.5, y - 7., b, 7., 0x78443a);
    a.rect(x - b * 0.5, y - 8., b, 1.2, 0xe6b768);
    a.rect(x - b * 0.5, y - 4., b, 2.4, 0xa36a44);
    a.rect(x - 4., y - 13., 8., 13., ROOF);
    a.rect(x - 3., y - 12., 6., 10., 0xffb452);
    a.rect(x - 0.4, y - 12., 0.8, 11., 0x543842);
    a.glow(x, y - 10., 10., 10., GOLD, 0.4);
    a.oval(x, y - b * 0.49 - 9., 2., 1.4, GOLD);
}

// A shaded alley behind the shop. Lines of wet cobbles converge towards
// the far bank, where the full-size street replaces the painted grey card.
fn alley(a: &mut Art, w: World) {
    a.poly([(227., 185.), (449., 185.), (480., 221.), (198., 221.)], 0x63535a);
    a.detail = 0.8;
    for j in 0..16 {
        let y = 189. + j as f32 * 2.;
        for i in 0..30 {
            let u = w.x - 76. + i as f32 * 5.2 + (j % 2) as f32 * 2.6;
            let n = mix(w.seed ^ (j * 41 + i));
            a.tint(u, y, 4.9, 1.72, if n % 4 == 0 { 0x392937 } else { 0xbc9070 }, 0.12 + (n % 15) as f32 * 0.019);
        }
    }
    a.detail = 0.;
    for s in [-1., 1.] {
        let u = w.x + s * 29.;
        a.glow(u, 205., 12., 16., 0xff9d49, 0.34);
        a.rect(u - 0.5, 191., 1., 18., 0x222130);
        a.rect(u - 1.6, 205., 3.2, 4., ROOF);
        a.rect(u - 1.9, 187., 3.8, 5., TRIM);
        a.rect(u - 1.35, 187.4, 2.7, 3.8, LIGHT);
        a.tri((u - 2.6, 187.), (u, 183.8), (u + 2.6, 187.), INK);
        a.glow(u, 189., 9., 10., 0xffbf4f, 0.56);
        tree(a, u + s * 4., 201., 13., mix(w.seed));
    }
}

fn balcony(a: &mut Art, w: World) {
    let (x, y) = (w.x, w.y);
    // String lights in the space between neighbouring eaves, kept out
    // of the line of sight of the single unobstructed pane.
    a.detail = 0.8;
    for s in [-1., 1.] {
        let at = |i: i32| {
            let t = i as f32 / 10.;
            (x + s * (18. + t * 25.), y - 7. + t * 8. + 4. * (t * std::f32::consts::PI).sin())
        };
        for i in 0..10 {
            let (u, v) = at(i);
            a.line((u, v), at(i + 1), 0.23, 0x1e1e2c);
            if i % 2 == 1 {
                a.rect(u - 0.28, v, 0.56, 0.69, TRIM);
                a.oval(u, v + 0.83, 0.44, 0.57, LIGHT);
                a.glow(u, v + 0.9, 2.7, 2.8, GOLD, 0.45);
            }
        }
        let u = x + s * 17.65;
        a.rect(u - 0.41, y - 12., 0.82, 213. - y + 11., 0x3b3442);
        a.rect(u - 0.17, y - 11.6, 0.17, 211. - y + 11., 0xfeae65);
        for j in 0..4 {
            a.rect(u - 0.65, y - 10. + j as f32 * 10., 1.3, 0.58, 0x392a35);
        }
        // Ivy climbing one side of the greenhouse studio and a painted
        // enamel tile beside the glass.
        if w.town == 1 {
            for j in 0..37 {
                let n = mix(w.seed ^ j);
                let m = u + s * (n % 31) as f32 * 0.1;
                let v = y - 12. + j as f32 * 0.75;
                a.line((u, v - 1.), (m, v), 0.29, 0x223b36);
                a.oval(m, v, 0.72, 0.85, [0x315644, 0x538150, 0x819045][n as usize % 3]);
            }
        }
    }
    // A projecting cornice catches three narrow ribbons of light.
    a.rect(x - 12.5, y - 9.15, 25., 1.34, 0x603039);
    a.rect(x - 12.9, y - 9.35, 25.8, 0.51, 0xffcb71);
    for i in 0..22 {
        a.rect(x - 12.4 + i as f32 * 1.14, y - 8.73, 0.73, 0.6, 0xc17a45);
    }
    for s in [-1., 1.] {
        let u = x + s * 11.37;
        for i in 0..15 {
            let v = y - 6.7 + i as f32 * 0.94;
            a.rect(u - 0.13, v, 0.28, 0.59, 0x5c3030);
        }
        for v in [y - 6.72, y + 6.72] {
            a.oval(u, v, 0.32, 0.32, 0x482337);
            a.oval(u - 0.06, v - 0.06, 0.18, 0.18, GOLD);
        }
    }
    a.detail = 0.;
}

fn mast(a: &mut Art, x: f32, y: f32, h: f32) {
    a.rect(x - 0.65, y - h, 1.3, h, TRIM);
    a.tri((x - 1., y - h + 4.), (x - 1., y - 6.), (x - h * 0.41, y - 10.), 0xffd69a);
    a.tri((x + 1., y - h + 12.), (x + 1., y - 9.), (x + h * 0.27, y - 6.), 0xc57948);
    a.tri((x, y - h), (x + 10., y - h + 2.), (x, y - h + 4.), 0xd93e2b);
}
fn boat(a: &mut Art, x: f32, y: f32, s: f32) {
    a.ellipse(x, y, 17. * s, 1.7, INK, 0.6);
    a.poly([(x - 15. * s, y - 5.), (x + 15. * s, y - 5.), (x + 11. * s, y), (x - 10. * s, y)], 0x73332d);
    a.rect(x - 15. * s, y - 5., 30. * s, 1.2, 0xffb364);
    a.rect(x - 6. * s, y - 10., 10. * s, 5., 0xead08b);
    a.rect(x - 7. * s, y - 11., 12. * s, 1.5, ROOF);
}
