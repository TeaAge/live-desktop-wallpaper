//! A brass observatory looking out over a winter pass.
use super::{
    camera::{mix, World, HALF_H, HALF_W},
    paint::*,
    town,
};
use std::f32::consts::{PI, TAU};

const MIDNIGHT: Color = 0x141b33;
const BRASS: Color = 0xc89255;
const DARK_BRASS: Color = 0x54384a;
const SNOW: Color = 0xd7e9ed;
const ICE: Color = 0x8cabc4;

pub(super) fn workshop(a: &mut Art, w: World) {
    a.grad(-181., -106., 1002., 572., 0x10162e, 0x3c2b43);
    sky(a, w);
    architecture(a);
    desk(a, w);
    village(a, w);
    a.motion(Moving::Local);
    station(a, w);
}

fn sky(a: &mut Art, w: World) {
    a.grad(-181., -106., 1002., 308., 0x10132d, 0x294164);
    a.glow(420., 87., 252., 137., 0x557091, 0.60);
    a.glow(260., 52., 170., 58., 0x417c7c, 0.38);
    // Each gauze-like auroral curtain consists of clipped, folded bands.
    for ribbon in 0..3 {
        for layer in 0..7 {
            for i in 0..23 {
                let edge = |step: i32| {
                    let x = 56. + step as f32 * 23.;
                    let u = (x - 277.) / 155.;
                    let wave = (2.6 * u + ribbon as f32 * 0.45).sin() + 0.29 * (5.4 * u).cos();
                    (x, 54. + 20. * wave + ribbon as f32 * 15. - u * 12.)
                };
                let (x, y) = edge(i);
                let (u, v) = edge(i + 1);
                let dip = layer as f32 * 3.2;
                let opacity = (1. - layer as f32 / 10.) * 0.095;
                let c = [0x6bb99a, 0x4ba5ae, 0x8d79be][ribbon];
                a.veil([(x, y - dip), (u, v - dip), (u, v + 3.45 - dip), (x, y + 3.45 - dip)], c, opacity);
            }
        }
    }
    for i in 0..152 {
        let n = mix(w.seed ^ 0x9fe0 ^ i);
        let x = -75. + (n % 7900) as f32 * 0.1;
        let y = -42. + ((n >> 15) % 1610) as f32 * 0.1;
        let r = 0.17 + ((n >> 29) % 8) as f32 * 0.071;
        a.ellipse(x, y, r, r, if i % 7 == 0 { LIGHT } else { 0xc3e6ee }, 0.27 + r * 0.64);
    }
    for group in
        [[(179., 81.), (201., 65.), (224., 68.), (248., 45.), (265., 53.)], [(362., 68.), (384., 47.), (401., 59.), (418., 49.), (432., 29.)]]
    {
        for join in group.windows(2) {
            a.stroke(join[0], join[1], 0.42, 0xabc8e0, 0.65);
        }
        for (x, y) in group {
            a.glow(x, y, 4., 4., 0x8cdbee, 0.44);
            a.oval(x, y, 0.73, 0.73, 0xe9f9ee);
            a.stroke((x - 2.2, y), (x + 2.2, y), 0.35, 0xe9f9ee, 0.62);
        }
    }
    a.glow(484., 52., 30., 25., 0xf6d9bb, 0.22);
    a.shaded_oval(484., 52., 9.5, 9.5, 0xffe6c6, 0xcfb7c0);
    for (x, y, r) in [(481., 51., 2.4), (487., 53., 1.7), (486., 46., 1.2), (481., 56., 1.3)] {
        a.ellipse(x, y, r, r * 0.85, 0x847893, 0.22);
    }
    let crests = [
        (-22., 158., 86.),
        (48., 143., 75.),
        (111., 119., 72.),
        (169., 84., 96.),
        (232., 126., 88.),
        (290., 108., 64.),
        (356., 112., 102.),
        (418., 86., 111.),
        (478., 110., 78.),
        (537., 75., 110.),
        (627., 111., 105.),
        (709., 135., 78.),
    ];
    for (i, (x, y, b)) in crests.into_iter().enumerate() {
        let left = (x - b, 184.);
        let ridge = (x + b * 0.19, y + 46.);
        let right = (x + b, 184.);
        a.tri(left, (x, y), ridge, 0x7286a1);
        a.tri((x, y), right, ridge, 0x3c4d72);
        a.tri(left, ridge, right, 0x4f6381);
        a.tri((x, y), (x + b * 0.39, y + (184. - y) * 0.39), (x + b * 0.10, y + (184. - y) * 0.32), 0x8fa6c0);
        a.tri((x, y), (x - b * 0.4, y + (184. - y) * 0.4), (x - b * 0.12, y + 25.), SNOW);
        a.tri((x, y), (x - b * 0.12, y + 25.), (x + b * 0.16, y + 39.), 0xb9cddd);
        for j in 0..11 {
            let n = mix((i * 43 + j) as u64);
            let d = 0.17 + (n % 60) as f32 * 0.01;
            let u = x - d * b * (0.25 + ((n >> 8) % 50) as f32 * 0.01);
            let v = y + (184. - y) * d;
            a.stroke((u, v), (u - b * 0.16, v + 13.), 0.78, ICE, 0.32);
        }
    }
    for i in 0..46 {
        let n = mix(i ^ 0x641);
        let x = 6. + i as f32 * 14.;
        let y = 172. + (x * 0.034).cos() * 9. + (n % 71) as f32 * 0.1;
        pine(a, x, y, 4. + ((n >> 8) % 11) as f32, false);
    }
}

fn architecture(a: &mut Art) {
    let curve = |i: usize, rx: f32, ry: f32| -> Point {
        let t = PI * i as f32 / 40.;
        (320. - rx * t.cos(), 172. - ry * t.sin())
    };
    for i in 0..40 {
        // The narrow silver inner rim catches moonlight on the open shutter.
        a.poly([curve(i, 307., 190.), curve(i + 1, 307., 190.), curve(i + 1, 275., 165.), curve(i, 275., 165.)], MIDNIGHT);
        a.poly([curve(i, 291., 178.), curve(i + 1, 291., 178.), curve(i + 1, 281., 170.), curve(i, 281., 170.)], 0x454056);
        a.line(curve(i, 280., 170.), curve(i + 1, 280., 170.), 0.85, 0x9c8b93);
        a.line(curve(i, 275., 165.), curve(i + 1, 275., 165.), 1.45, DARK_BRASS);
        if i % 2 == 0 {
            let (x, y) = curve(i, 286., 174.);
            a.oval(x, y, 1.45, 1.45, 0x242638);
            a.oval(x - 0.25, y - 0.3, 0.64, 0.64, BRASS);
        }
    }
    for (x, dx) in [(59., -1.), (581., 1.)] {
        a.poly([(x, 112.), (x + 27. * dx, 123.), (x + 39. * dx, 216.), (x, 206.)], MIDNIGHT);
        a.line((x, 112.), (x, 206.), 2.3, DARK_BRASS);
        a.line((x + 3. * dx, 116.), (x + 3. * dx, 208.), 0.72, 0x8e6e72);
        for i in 0..6 {
            let y = 133. + i as f32 * 12.;
            a.line((x + 7. * dx, y), (x + 28. * dx, y + 4.), 0.6, 0x444057);
        }
    }
    a.grad(-181., 182., 1002., 284., 0x293044, 0x5a394a);
    a.rect(-181., 182., 1002., 4.5, 0x51465a);
    a.rect(-181., 182., 1002., 0.8, 0x8f7a83);
}

fn desk(a: &mut Art, w: World) {
    a.poly([(-181., 217.), (821., 217.), (821., 360.), (-181., 360.)], 0x452e43);
    a.grad(-181., 227., 1002., 117., 0x423045, 0x654453);
    for i in 0..112 {
        let n = mix(0x71a1 ^ i);
        let x = -134. + (n % 884) as f32;
        let y = 229. + ((n >> 13) % 1120) as f32 * 0.1;
        a.stroke(
            (x, y),
            (x + 10. + ((n >> 23) % 90) as f32, y - 0.58),
            0.34 + (i % 3) as f32 * 0.18,
            if i % 3 == 0 { 0x96707a } else { 0x261f34 },
            0.39,
        );
    }
    a.grad(-181., 337., 1002., 129., 0x442d43, 0x231e35);
    a.rect(-181., 338., 1002., 2.1, 0x9c6e71);
    a.rect(-181., 346., 1002., 2.5, 0x302339);
    telescope(a);
    orrery(a);
    chart(a, 95., 281., 1.18, 0x829499);
    chart(a, 469., 286., 0.94, 0xd8bc9d);
    chart(a, 455., 306., 1.13, 0x6c839d);
    a.ellipse(177., 303., 14., 3., 0x241d32, 0.6);
    a.shaded_oval(177., 300., 13., 3.5, 0xa27562, 0x37263c);
    town::keepsake(a, 177., 294., 5., w.id.wrapping_sub(1));
}

fn telescope(a: &mut Art) {
    a.ellipse(113., 222., 74., 14., 0x191b30, 0.72);
    for (x, y) in [(62., 225.), (113., 233.), (158., 220.)] {
        a.line((112., 154.), (x, y), 6.1, 0x34293f);
        a.line((111., 154.), (x - 1., y), 2.85, 0x9a6057);
        a.line((112., 167.), (x, y - 1.), 0.54, 0xe7ae71);
        a.oval(x, y, 5., 1.9, DARK_BRASS);
        a.oval(x - 0.65, y - 0.32, 3.25, 0.71, BRASS);
    }
    a.shaded_oval(112., 154., 15., 4.5, 0xe0aa71, 0x503047);
    a.line((112., 153.), (116., 123.), 10., 0x614056);
    a.line((110., 151.), (114., 123.), 3.7, BRASS);
    a.shaded_oval(115., 128., 10.5, 10.5, 0xe5b778, 0x714451);
    let at = |u: f32, v: f32| (78. + u * 0.84 + v * 0.54, 152. - u * 0.54 + v * 0.84);
    for (start, end, size) in [(-14., 3., 4.), (0., 34., 6.), (30., 91., 9.), (87., 114., 12.)] {
        for (lo, hi, c) in [
            (-1., -0.75, 0x5e3a4b),
            (-0.75, -0.42, 0xa97053),
            (-0.42, -0.11, 0xf3cb8b),
            (-0.11, 0.24, 0xcb9057),
            (0.24, 0.62, 0x915656),
            (0.62, 1., 0x57374d),
        ] {
            a.poly([at(start, lo * size), at(end, lo * size), at(end, hi * size), at(start, hi * size)], c);
        }
        for u in [start + 0.7, end - 1.8] {
            a.line(at(u, -size - 0.7), at(u, size + 0.7), 2.2, DARK_BRASS);
            a.line(at(u - 0.5, -size - 0.6), at(u - 0.5, size + 0.5), 0.73, 0xdeab72);
        }
    }
    for i in 0..15 {
        let u = 36. + i as f32 * 3.2;
        a.line(at(u, -5.), at(u, -3.2 + (i % 3 == 0) as u8 as f32), 0.32, 0x67454c);
    }
    let (x, y) = at(114., 0.);
    a.shaded_oval(x, y, 5.2, 10.1, 0xca9e71, 0x5c3c4d);
    a.shaded_oval(x + 0.9, y, 3.7, 8.3, 0x293952, 0x52757b);
    a.ellipse(x + 0.9, y - 2.5, 1.3, 3.7, 0xbfe5d6, 0.52);
    a.shaded_oval(123., 141., 5.8, 5.8, 0xab795a, 0x603a50);
    a.oval(123., 141., 3.6, 3.6, 0x3a3149);
    a.oval(123., 141., 1.6, 1.6, BRASS);
    for i in 0..10 {
        let t = i as f32 * TAU / 10.;
        a.oval(123. + t.cos() * 4.5, 141. + t.sin() * 4.5, 0.44, 0.44, LIGHT);
    }
}

fn orbit(a: &mut Art, x: f32, y: f32, rx: f32, ry: f32, tilt: f32, front: bool) {
    let point = |i: usize| {
        let t = i as f32 * TAU / 48.;
        let u = rx * t.cos();
        let v = ry * t.sin();
        (x + u * tilt.cos() - v * tilt.sin(), y + u * tilt.sin() + v * tilt.cos())
    };
    let start = if front { 0 } else { 24 };
    for i in start..start + 24 {
        a.line(point(i), point(i + 1), if front { 1.12 } else { 0.81 }, if front { BRASS } else { DARK_BRASS });
    }
}

fn orrery(a: &mut Art) {
    a.ellipse(552., 252., 51., 8., 0x19192e, 0.71);
    a.shaded_oval(552., 247., 40., 7., 0xa27561, 0x493249);
    a.shaded_oval(552., 243., 35., 5., 0x77515b, 0xc08c62);
    a.oval(552., 240., 26., 4.4, 0x302940);
    a.line((552., 241.), (552., 190.), 5.2, DARK_BRASS);
    a.line((551., 240.), (551., 186.), 1.5, BRASS);
    let rings = [(17., 6., 0.32), (31., 11., -0.37), (46., 18., 0.13), (47., 19., -0.62)];
    for (rx, ry, tilt) in rings {
        orbit(a, 552., 195., rx, ry, tilt, false);
    }
    a.glow(552., 195., 28., 24., 0xe99060, 0.4);
    a.shaded_oval(552., 195., 7.7, 7.7, 0xffdf8b, 0xbe6554);
    a.ellipse(550., 193., 4., 3.1, 0xffedb5, 0.55);
    for (rx, ry, tilt) in rings {
        orbit(a, 552., 195., rx, ry, tilt, true);
    }
    for (x, y, r, c) in [(536., 193., 2.5, 0xc75d55), (576., 184., 4., 0x72a1a5), (596., 202., 5.35, 0xcf9978), (525., 215., 3.5, 0x9993bb)] {
        a.line((x, y + 0.4), (x, y + 7.), 0.57, DARK_BRASS);
        a.shaded_oval(x, y, r, r, c, 0x49354e);
        a.ellipse(x - r * 0.29, y - r * 0.32, r * 0.38, r * 0.25, LIGHT, 0.43);
    }
    orbit(a, 596., 202., 8., 1.9, -0.35, false);
    orbit(a, 596., 202., 8., 1.9, -0.35, true);
    for i in 0..23 {
        let x = 522. + i as f32 * 2.65;
        a.line((x, 247.), (x, 248.5 + (i % 4 == 0) as u8 as f32), 0.38, 0xe2a971);
    }
}

fn chart(a: &mut Art, x: f32, y: f32, s: f32, paper: Color) {
    let p = |u: f32, v: f32| (x + (u - 0.45 * v) * s, y + (0.045 * u + 0.58 * v) * s);
    a.poly([p(-1., 2.), p(63., 2.), p(64., 43.), p(-2., 43.)], 0x2d233b);
    a.poly([p(0., 0.), p(62., 0.), p(62., 40.), p(0., 40.)], paper);
    for (b, h) in [(2., 3.), (4., 5.)] {
        let pts = [p(b, h), p(62. - b, h), p(62. - b, 40. - h), p(b, 40. - h), p(b, h)];
        for j in pts.windows(2) {
            a.stroke(j[0], j[1], 0.45 * s, 0x404963, 0.73);
        }
    }
    for r in [7., 12., 15.] {
        for i in 0..24 {
            let point = |j| {
                let t = j as f32 * TAU / 24.;
                p(31. + r * t.cos(), 20. + r * t.sin())
            };
            a.stroke(point(i), point(i + 1), 0.37 * s, 0x3e4966, 0.63);
        }
    }
    let stars = [(19., 20.), (26., 23.), (32., 16.), (37., 20.), (42., 15.)];
    for run in stars.windows(2) {
        a.line(p(run[0].0, run[0].1), p(run[1].0, run[1].1), 0.51 * s, 0x51495d);
    }
    for (u, v) in stars {
        let (x, y) = p(u, v);
        a.oval(x, y, 1.1 * s, 0.59 * s, LIGHT);
    }
    for j in 0..7 {
        let v = 11. + j as f32 * 2.45;
        for u in [7., 49.] {
            a.stroke(p(u, v), p(u + (j % 4) as f32 + 3., v), 0.47 * s, 0x41445c, 0.72);
        }
    }
}

fn pine(a: &mut Art, x: f32, y: f32, h: f32, near: bool) {
    let (bark, needles, rim) = if near { (0x4b3b4d, 0x254652, 0xadc6d0) } else { (0x374561, 0x3e5770, 0x68839b) };
    a.rect(x - h * 0.045, y - h * 0.52, h * 0.09, h * 0.52, bark);
    for j in 0..3 {
        let v = y - h + j as f32 * h * 0.24;
        let b = h * (0.15 + j as f32 * 0.071);
        a.tri((x, v), (x + b, v + h * 0.4), (x - b, v + h * 0.4), needles);
        a.tri((x, v), (x - b, v + h * 0.4), (x + b * 0.34, v + h * 0.26), rim);
    }
}

fn chalet(a: &mut Art, x: f32, y: f32, b: f32, n: u64) {
    let eave = y - b * 0.71;
    let top = eave - b * (0.48 + ((n >> 17) % 18) as f32 * 0.01);
    let wood = [0x7f4e58, 0xd49978, 0x826474, 0xb47c6d][(n % 4) as usize];
    let side = blend(wood, MIDNIGHT, 112);
    a.ellipse(x + b * 0.13, y, b * 0.71, b * 0.15, MIDNIGHT, 0.49);
    a.rect(x - b * 0.43, eave, b * 0.82, y - eave, wood);
    a.poly([(x + b * 0.38, eave), (x + b * 0.67, eave - b * 0.14), (x + b * 0.67, y - b * 0.14), (x + b * 0.38, y)], side);
    a.rect(x + b * 0.27, top + b * 0.12, b * 0.12, b * 0.39, 0x76505b);
    a.rect(x + b * 0.24, top + b * 0.1, b * 0.18, b * 0.055, SNOW);
    let p = (x - b * 0.09, top);
    let q = (x + b * 0.24, top - b * 0.13);
    let l = (x - b * 0.54, eave + b * 0.08);
    let r = (x + b * 0.47, eave + b * 0.03);
    let s = (x + b * 0.76, eave - b * 0.12);
    a.tri(l, p, r, 0x483850);
    a.tri((l.0 + b * 0.17, l.1), (p.0, p.1 + b * 0.12), (r.0 - b * 0.16, r.1), wood);
    a.poly([p, q, s, r], 0x93afc3);
    a.line(l, p, b * 0.10, SNOW);
    a.line(p, q, b * 0.083, SNOW);
    a.line(p, r, b * 0.087, 0xd5e1e9);
    a.line(r, s, b * 0.066, 0x536e89);
    a.line((x - b * 0.42, y - b * 0.2), (x + b * 0.38, y - b * 0.2), b * 0.043, side);
    for (u, v) in [(-0.24, 0.45), (0.10, 0.45), (-0.08, 0.78)] {
        let xx = x + b * u;
        let yy = y - b * v;
        a.rect(xx - b * 0.073, yy - b * 0.08, b * 0.146, b * 0.175, 0x3c2b43);
        a.grad(xx - b * 0.05, yy - b * 0.054, b * 0.10, b * 0.121, 0xffe6aa, 0xd98b5f);
        a.rect(xx - b * 0.01, yy - b * 0.06, b * 0.02, b * 0.121, 0x6e4a4b);
        a.rect(xx - b * 0.09, yy + b * 0.08, b * 0.18, b * 0.04, 0xb5958b);
    }
    a.rect(x + b * 0.44, y - b * 0.53, b * 0.1, b * 0.13, 0xd09d6c);
}

fn ridge(a: &mut Art, points: &[Point], bottom: f32, c: Color, frost: Color) {
    for pair in points.windows(2) {
        let ((x, y), (u, v)) = (pair[0], pair[1]);
        a.poly([(x, y), (u, v), (u, bottom), (x, bottom)], c);
        a.poly([(x, y), (u, v), (u, v + 3.2), (x, y + 3.2)], frost);
    }
}

fn village(a: &mut Art, w: World) {
    a.ellipse(327., 266., 201., 19., 0x211c33, 0.83);
    a.ellipse(327., 268., 171., 12., 0x211c33, 0.48);
    a.poly([(143., 236.), (512., 236.), (529., 250.), (151., 250.)], 0xaa8376);
    a.grad(151., 249., 378., 17., 0x896273, 0x423045);
    a.poly([(143., 236.), (151., 249.), (151., 266.), (143., 254.)], DARK_BRASS);
    a.rect(151., 249., 378., 1.65, 0xe7be96);
    a.rect(151., 254., 378., 0.7, 0xa97771);
    a.rect(151., 263., 378., 1.8, 0x37283f);
    a.rect(151., 264.9, 378., 0.7, 0xa77b75);
    for i in 0..64 {
        let n = mix(i ^ 0x2948);
        let x = 155. + i as f32 * 5.7;
        let y = 256. + (n % 58) as f32 * 0.10;
        a.stroke((x, y), (x + 5. + ((n >> 11) % 130) as f32 * 0.1, y - 0.26), 0.3, 0xe1a18c, 0.35);
    }
    ridge(
        a,
        &[
            (145., 235.),
            (172., 211.),
            (219., 201.),
            (256., 169.),
            (288., 168.),
            (312., 155.),
            (334., 159.),
            (369., 158.),
            (404., 181.),
            (433., 183.),
            (466., 206.),
            (493., 213.),
            (512., 235.),
        ],
        239.,
        0x788da6,
        0xc3d5df,
    );
    for i in 0..26 {
        let x = 161. + i as f32 * 13.35;
        let n = mix(w.seed ^ 0x71a1 ^ i);
        let y = 182. + (x - 336.).abs() * 0.26 + (n % 72) as f32 * 0.10;
        pine(a, x, y, 4. + ((n >> 8) % 111) as f32 * 0.1, false);
    }
    ridge(
        a,
        &[
            (151., 239.),
            (180., 224.),
            (206., 217.),
            (228., 218.),
            (257., 200.),
            (287., 200.),
            (309., 187.),
            (365., 188.),
            (400., 207.),
            (437., 205.),
            (475., 222.),
            (501., 223.),
            (521., 242.),
        ],
        243.,
        0x7f93a8,
        SNOW,
    );
    for (idx, (x, y, b)) in [
        (181., 229., 12.),
        (201., 218., 17.),
        (224., 219., 13.),
        (242., 208., 13.5),
        (259., 201., 17.5),
        (278., 205., 13.5),
        (290., 191., 14.),
        (389., 201., 15.),
        (413., 208., 14.5),
        (442., 210., 17.5),
        (465., 224., 13.),
        (189., 242., 13.),
        (215., 242., 17.5),
        (243., 234., 16.),
        (273., 229., 14.),
        (296., 222., 18.),
        (321., 221., 12.),
        (354., 226., 15.),
        (378., 231., 17.),
        (408., 238., 16.),
        (437., 239., 14.),
        (456., 240., 12.),
        (506., 242., 12.),
    ]
    .into_iter()
    .enumerate()
    {
        chalet(a, x, y, b, mix(w.seed ^ idx as u64));
    }
    a.poly([(151., 242.), (220., 244.), (220., 249.), (151., 249.)], 0x7890a6);
    a.poly([(220., 244.), (359., 240.), (359., 249.5), (220., 249.)], 0x7890a6);
    a.poly([(359., 240.), (530., 245.), (529., 250.), (359., 249.5)], 0x7890a6);
    a.line((152., 243.), (220., 245.), 1.7, SNOW);
    a.line((220., 245.), (359., 241.), 1.5, SNOW);
    a.line((359., 241.), (529., 246.), 1.75, SNOW);
    for i in 0..26 {
        let x = 157. + i as f32 * 13.8;
        let n = mix(w.seed ^ 0x11a5 ^ i);
        let y = 241. - (n % 125) as f32 * 0.1;
        pine(a, x, y, 4.6 + ((n >> 11) % 114) as f32 * 0.1, true);
    }
    // A brass rack railway rides over a cut in the stepped snow.
    a.line((365., 183.), (499., 237.), 6.2, 0x43384c);
    a.line((365., 182.), (499., 236.), 5.2, 0x9ca5ae);
    for i in 0..44 {
        let d = i as f32 / 43.;
        let x = 365. + 134. * d;
        let y = 182. + 54. * d;
        a.line((x + 1.2, y - 2.4), (x - 1.2, y + 2.4), 0.68, 0x564653);
        if i % 9 == 4 {
            a.line((x, y + 2.), (x, y + 8.), 1.2, 0x4a4e62);
            a.line((x - 2.4, y + 1.), (x + 2.4, y + 6.), 0.61, 0x616d80);
        }
    }
    for d in [-1.25, 1.25] {
        a.line((365., 182. + d), (499., 236. + d), 0.57, 0x343043);
        a.line((365., 181.7 + d), (499., 235.7 + d), 0.31, BRASS);
    }
    a.shaded_oval(327., 257.5, 23., 2.6, 0xbd966e, 0x7b525a);
    for i in 0..19 {
        let d = i as f32 - 9.;
        a.rect(327. + d * 1.94, 257.1, 0.30, if i % 3 == 0 { 1.0 } else { 0.6 }, 0xe7bf92);
    }
}

const POLARIS: [[u8; 5]; 7] =
    [[6, 5, 6, 4, 4], [2, 5, 5, 5, 2], [4, 4, 4, 4, 7], [2, 5, 7, 5, 5], [6, 5, 6, 5, 5], [7, 2, 2, 2, 7], [3, 4, 2, 1, 6]];

/// The hands of the clock on the observatory's dome, at the local time.
pub(super) fn dome_hands(a: &mut Art, w: World, hours: f64) {
    let (x, y) = (w.x, w.y - 22. - 18.7);
    let (hour, minute) = super::room::hand_angles(hours);
    a.line((x, y), (x + hour.cos() * 2.3, y + hour.sin() * 2.3), 0.48, 0x50404f);
    a.line((x, y), (x + minute.cos() * 2.9, y + minute.sin() * 2.9), 0.36, 0x50404f);
    a.oval(x, y, 0.43, 0.43, 0x62485a);
}

fn station(a: &mut Art, w: World) {
    let (x, y) = (w.x, w.y);
    let roof = y - 22.;
    a.glow(x, y, 43., 31., 0xefad66, 0.45);
    a.ellipse(x + 2.9, y + 25., 35., 7.5, 0x35455c, 0.68);
    a.poly([(x + 27., roof - 2.), (x + 36., roof - 9.), (x + 36., y + 18.), (x + 26., y + 24.)], 0x6b5662);
    a.poly([(x + 28., roof - 2.), (x + 36., roof - 9.), (x + 36., roof - 7.), (x + 28., roof)], ICE);
    a.grad(x - 27., roof, 54., 46., 0xdbc0aa, 0x9a6b69);
    // Stagger the joints and let some stone faces catch the window light.
    for row in 0..16 {
        let v = roof + row as f32 * 2.86;
        let offset = (row % 2) as f32 * 1.95;
        a.stroke((x - 26.9, v), (x + 26.9, v), 0.18, 0x725660, 0.57);
        for col in 0..13 {
            let n = mix(w.seed ^ (row * 29 + col) as u64);
            let u = x - 26.9 + col as f32 * 3.95 + offset;
            a.tint(u, v + 0.29, 3.44, 2.25, if n % 2 == 0 { 0xeacdba } else { 0x80646c }, (n % 21) as f32 * 0.012);
            a.stroke((u, v + 0.1), (u, v + 2.82), 0.18, 0x765761, 0.47);
        }
        a.stroke((x + 27.1, v), (x + 35.9, v - 5.4), 0.27, 0xa48686, 0.5);
    }
    for s in [-1., 1.] {
        let u = x + s * 23.8;
        a.rect(u - 1.9, roof, 3.8, 45.7, 0x926e6d);
        a.rect(u - 1.55, roof, 0.47, 45.7, 0xe2b79a);
        for i in 0..11 {
            a.rect(u - 1.8, roof + 4.16 * i as f32, 3.6, 0.21, 0x584854);
        }
    }
    for d in [-18.8, 18.8] {
        let u = x + d;
        for v in [y - 5.3, y + 12.8] {
            a.dome(u, v - 1.5, 3.35, 3.25, 0x554553, 0x694959);
            a.rect(u - 3.35, v - 1.5, 6.7, 6.6, 0x624452);
            a.dome(u, v - 1.5, 2.45, 2.45, LIGHT, 0xf3a365);
            a.grad(u - 2.45, v - 1.5, 4.9, 5.7, 0xeb985d, 0xffd49a);
            a.rect(u - 0.35, v - 3.6, 0.7, 7.8, 0x7f4f4d);
            a.rect(u - 2.6, v - 0.1, 5.2, 0.56, 0x8e584c);
            a.rect(u - 3.75, v + 4.2, 7.5, 0.8, 0xe2bb9a);
            a.rect(u - 3.15, v + 5., 6.3, 0.45, 0x76545c);
        }
    }
    a.dome(x, roof - 0.6, 28.7, 29., 0xdba57c, 0x735361);
    a.dome(x - 1., roof - 0.7, 25.9, 27.8, 0xc88b68, 0x755264);
    for k in -4i32..=4 {
        let p = |i: usize| {
            let t = PI * i as f32 / 20.;
            (x + k as f32 * 6.9 * t.cos(), roof - 0.8 - 28.3 * t.sin())
        };
        // One quadrant of each seam runs from the cornice up to the finial.
        for i in 0..10 {
            a.line(p(i), p(i + 1), 0.42, 0x694759);
            let (u, v) = p(i);
            let (r, s) = p(i + 1);
            a.stroke((u - 0.46, v), (r - 0.46, s), 0.33, 0xf1ba8c, 0.62);
        }
    }
    for j in 0..4 {
        let y = roof - 4. - j as f32 * 5.6;
        let span = 27.0 * (1.0 - ((roof - y) / 29.0).powi(2)).sqrt();
        a.stroke((x - span, y), (x + span, y), 0.31, 0x5c4157, 0.68);
        for i in -5..=5 {
            let u = x + i as f32 * span / 5.6;
            a.oval(u, y + 0.43, 0.21, 0.25, 0xe5b38f);
        }
    }
    a.rect(x - 30., roof - 1.5, 60., 2.7, 0x564057);
    a.rect(x - 30., roof - 1.5, 60., 0.81, SNOW);
    a.rect(x - 28.2, roof + 1.4, 56.4, 1.35, 0xbd886d);
    for i in 0..19 {
        a.rect(x - 26.9 + i as f32 * 2.93, roof + 2.8, 1.2, 0.9, 0x7d5963);
    }
    a.rect(x - 0.55, roof - 33.3, 1.1, 4.5, BRASS);
    a.oval(x, roof - 33.1, 1.55, 1.55, GOLD);
    a.dome(x, roof - 19.3, 5.7, 5., 0x6b4b5c, 0x4f3d54);
    a.shaded_oval(x, roof - 18.7, 4.4, 4.4, 0xe6bf91, 0xb58579);
    for i in 0..12 {
        let t = i as f32 * TAU / 12.;
        a.oval(x + 3.52 * t.cos(), roof - 18.7 + 3.52 * t.sin(), 0.27, 0.27, 0x62485a);
    }
    a.motion(Moving::DomeHands);
    a.rect(x - 12.1, y - 15.1, 24.2, 6., 0x684d58);
    a.rect(x - 11.6, y - 14.65, 23.2, 5.0, 0xb68b71);
    a.rect(x - 10.96, y - 14.28, 21.92, 4.26, 0x443647);
    for (i, glyph) in POLARIS.iter().enumerate() {
        for (row, bits) in glyph.iter().copied().enumerate() {
            for col in 0..3 {
                if bits & (4 >> col) != 0 {
                    a.rect(x - 9.18 + i as f32 * 2.74 + col as f32 * 0.62, y - 13.74 + row as f32 * 0.62, 0.57, 0.58, 0xe9c895);
                }
            }
        }
    }
    a.oval(x - 10.1, y - 12.2, 0.22, 0.22, GOLD);
    a.oval(x + 10.1, y - 12.2, 0.22, 0.22, GOLD);
    town::keepsake(a, x, y - 18.1, 2.12, w.id);
    // Snow, stone and treads across the station's platform.
    a.rect(x - 28.4, y + 22.25, 57.4, 2.1, 0x595568);
    a.line((x - 28.4, y + 22.4), (x + 29., y + 22.4), 0.73, SNOW);
    for i in 0..5 {
        let extra = i as f32 * 1.32;
        let v = y + 20.5 + i as f32 * 1.26;
        a.rect(x - 7.7 - extra, v, 15.4 + extra * 2., 1.27, 0x6f6370);
        a.rect(x - 7.7 - extra, v, 15.4 + extra * 2., 0.49, 0xbdb7ba);
    }
    a.grad(x - 5.4, y + 9.3, 10.8, 11.2, 0x61444e, 0x40344a);
    for s in [-1., 1.] {
        a.rect(x + s * 2.4 - 1.5, y + 10.4, 3.0, 3.6, 0xf0af6c);
        a.rect(x + s * 2.4 - 1.5, y + 11.6, 3.0, 0.37, 0x896155);
        a.oval(x + s * 0.9, y + 15.5, 0.28, 0.28, GOLD);
    }
    for (dx, length) in [(-13.2, 6.), (13.2, 5.1)] {
        let u = x + dx;
        a.line((u, y + length + 8.), (u, y + 5.3), 0.39, 0x513a4a);
        a.glow(u, y + 8., 4.1, 5.1, 0xffb05e, 0.55);
        a.rect(u - 0.78, y + 6.5, 1.56, 2.9, 0x704e57);
        a.rect(u - 0.46, y + 6.86, 0.92, 1.91, LIGHT);
        a.dome(u, y + 6.7, 0.98, 0.8, BRASS, 0x5c4355);
    }
    a.rect(x - 13.4, y - 8.6, 26.8, 17.4, 0x826270);
    a.rect(x - 12.7, y - 8.18, 25.4, 16.4, 0xd5a07d);
    a.rect(x - 12.0, y - 7.62, 24.0, 15.15, 0x704f59);
    a.rect(x - 11.43, y - 7.04, 22.86, 14.18, 0x3c2f44);
    a.rect(x - 10.56, y - 6.25, 21.12, 12.5, 0xe9a46c);
    a.rect(x - 13.1, y + 7.41, 26.2, 1.06, 0xf1c399);
    a.rect(x - 13.1, y + 8.47, 26.2, 0.61, 0x8a625f);
    a.rect(w.x - HALF_W, w.y - HALF_H, 20., 11.4, LIGHT);
    a.interior();
    a.motion(Moving::Glass);
}

pub(super) fn motion(a: &mut Art, w: World, time: f64) {
    // Smooth turnaround lets the two counterbalanced cars meet at mid-track.
    let phase = (0.5 - 0.5 * (time * 0.14).cos()) as f32;
    for (u, shift, car) in [(phase, -2.0, 0x9c5156), (1.0 - phase, 2.0, 0x426b70)] {
        let d = 0.18 + u * 0.79;
        let x = 365. + 134. * d;
        let y = 180. + 54. * d + shift;
        a.ellipse(x, y + 0.9, 5.6, 1.24, MIDNIGHT, 0.74);
        a.line((x - 3., y), (x + 4., y + 2.), 1.12, 0x312c43);
        for dx in [-2.7, 3.2] {
            a.oval(x + dx, y + 0.9, 0.92, 0.92, DARK_BRASS);
            a.oval(x + dx, y + 0.8, 0.35, 0.35, GOLD);
        }
        a.grad(x - 5.2, y - 5.1, 10.4, 5.9, car, blend(car, MIDNIGHT, 95));
        a.rect(x - 5.75, y - 5.45, 11.5, 0.76, 0x5c4353);
        a.dome(x, y - 5.27, 5.63, 1.22, ICE, 0x7c7482);
        for dx in [-3.6, -0.75, 2.1] {
            a.rect(x + dx, y - 4.23, 1.77, 2.57, 0x4f384b);
            a.grad(x + dx + 0.21, y - 4.01, 1.36, 2.07, 0xffdda0, 0xdc9760);
        }
        a.rect(x - 4.9, y - 0.6, 9.8, 0.34, GOLD);
        a.glow(x + 5.15, y - 1.35, 2.65, 1.78, LIGHT, 0.81);
    }
    for j in 0..8 {
        let n = mix(w.seed ^ 0x19a6 ^ j);
        let x = 176. + (n % 2900) as f32 * 0.1;
        let y = 22. + ((n >> 16) % 430) as f32 * 0.1;
        let s = 0.35 + (0.5 + 0.5 * (time * 0.72 + j as f64 * 2.1).cos()) as f32 * 0.65;
        a.glow(x, y, 3.1 * s, 3.1 * s, 0xa9dce6, s * 0.56);
        a.ellipse(x, y, 0.65, 0.65, 0xcdeff0, s);
    }
}
