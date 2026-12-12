//! A paper lantern atelier and its miniature hillside inn.
use super::{
    camera::{mix, World, HALF_H, HALF_W},
    paint::*,
    town,
};
use std::f32::consts::TAU;

const LACQUER: Color = 0x321d28;
const WOOD: Color = 0x52313a;
const BRASS: Color = 0xba8154;

fn sample(seed: u64, index: usize) -> f32 {
    ((mix(seed.wrapping_add(index as u64)) >> 48) as f32) / 65535.
}

pub(super) fn workshop(a: &mut Art, w: World) {
    a.grad(-181., -106., 1002., 572., 0x21172c, 0x4c2832);
    garden(a, w.seed);
    screens(a);
    lantern(a, 91., 101., 33., 43., 0xbb554e, true);
    lantern(a, 132., 75., 16., 22., 0x8e4249, false);
    lantern(a, 527., 78., 27., 35., 0xd38857, true);
    lantern(a, 573., 111., 14., 20., 0xa6544e, false);
    desk(a, w);

    a.motion(Moving::Local);
    inn(a, w);
}

fn garden(a: &mut Art, seed: u64) {
    a.grad(115., -24., 407., 237., 0x292644, 0xe9a089);
    a.glow(420., 114., 106., 82., 0xe8a389, 0.30);
    a.glow(410., 66., 38., 38., 0xffc49a, 0.38);
    a.shaded_oval(410., 66., 18., 18., 0xffdec0, 0xf3b995);
    for &(x, y, rx, ry) in &[(406., 60., 4.5, 1.5), (416., 71., 4., 2.), (402., 73., 3., 1.)] {
        a.ellipse(x, y, rx, ry, 0xaf7188, 0.17);
    }
    for i in 0..53 {
        let x = 119. + 395. * sample(seed ^ 28, i);
        let y = 12. + 76. * sample(seed ^ 36, i);
        if (x - 410.).hypot(y - 66.) > 21. {
            a.ellipse(x, y, 0.6, 0.6, 0xffd5b9, 0.2 + 0.38 * sample(seed ^ 50, i));
        }
    }
    for (layer, color) in [0xa4758c, 0x835a78, 0x634861, 0x453850].into_iter().enumerate() {
        let height = |x: f32, i: usize| {
            122. + layer as f32 * 17.
                - 17. * (x * 0.019 + layer as f32 * 1.72).sin()
                - 9. * (x * 0.044 + layer as f32 * 3.5).sin()
                - 7. * sample(seed ^ (27 + layer as u64), i)
        };
        for i in 0..37 {
            let x = 115. + i as f32 * 11.;
            let (y, yy) = (height(x, i), height(x + 11., i + 1));
            a.poly([(x, y), (x + 11., yy), (x + 11., 212.), (x, 212.)], color);
            if i % 2 == 0 {
                a.veil([(x, y + 1.), (x + 11., yy + 1.), (x + 11., yy + 7.), (x, y + 12.)], 0xe9b79e, 0.08);
            }
        }
        a.glow(330., 144. + layer as f32 * 15., 168., 10., 0xe9a28d, 0.19);
    }
    for i in 0..57 {
        let x = 116. + i as f32 * 7.1;
        let y = 175. - sample(seed ^ 26, i) * 13. + 7. * (x * 0.033).sin();
        a.line((x, y - 10.), (x, y + 23.), 1.2, 0x4e3b51);
        for j in 0..3 {
            let yy = y + j as f32 * 5.;
            a.tri((x, yy - 10.), (x + 4. + j as f32, yy), (x - 4. - j as f32, yy + 1.), 0x4e3b51);
        }
    }

    // Branches cross the sky from the upper left and cast a single dark silhouette.
    let mut origin = (105., 128.);
    for (i, end) in [(160., 99.), (195., 69.), (249., 52.), (284., 31.), (337., 26.)].into_iter().enumerate() {
        a.line(origin, end, 8. - i as f32 * 1.35, 0x3e293a);
        a.stroke((origin.0, origin.1 - 1.), (end.0, end.1 - 1.), 0.8, 0xb37476, 0.38);
        for j in 0..3 {
            let u = (j as f32 + 1.) / 4.;
            let (x, y) = (origin.0 + (end.0 - origin.0) * u, origin.1 + (end.1 - origin.1) * u);
            let dir = if j % 2 == 0 { -1. } else { 1. };
            let tip = (x + 18. + sample(seed, i * 7 + j) * 19., y + dir * (18. + 6. * j as f32));
            a.line((x, y), (tip.0 - 8., tip.1 - 2.), 1.8, 0x493041);
            a.line((tip.0 - 8., tip.1 - 2.), tip, 0.8, 0x493041);
            for k in 0..5 {
                let xx = tip.0 - 18. + 23. * sample(seed ^ 19, i * 23 + j * 7 + k);
                let yy = tip.1 - 10. + 20. * sample(seed ^ 20, i * 23 + j * 7 + k);
                if (115. ..520.).contains(&xx) {
                    flower(a, xx, yy, 1.2 + sample(seed ^ 39, i * 23 + j * 7 + k), [0xb36578, 0xd899a0, 0xedb2af][(i + j + k) % 3]);
                }
            }
        }
        origin = end;
    }
}

fn flower(a: &mut Art, x: f32, y: f32, r: f32, c: Color) {
    for k in 0..5 {
        let theta = k as f32 * TAU / 5. - TAU * 0.25;
        a.oval(x + 0.78 * r * theta.cos(), y + 0.8 * r * theta.sin(), 0.58 * r, 0.55 * r, c);
    }
    a.oval(x, y, 0.36 * r, 0.37 * r, 0xe9aa84);
}

fn screens(a: &mut Art) {
    // Paper, narrow kumiko rails and the wood-panel wall around the view.
    for (x, width) in [(-181., 297.), (521., 300.)] {
        a.grad(x, -106., width, 310., 0x261d2e, 0x67404a);
    }
    for (x, width) in [(9., 111.), (507., 124.)] {
        a.rect(x - 6., -19., width + 15., 219., 0x2d1f2c);
        a.grad(x, -13., width, 205., 0x7d5058, 0xc38572);
        for j in 0..6 {
            for i in 0..3 {
                let xx = x + 2. + width / 3. * i as f32;
                let yy = -12. + 34. * j as f32;
                a.tint(xx, yy, width / 3. - 3., 33., 0xe4b093, 0.13 + (i + j) as f32 * 0.011);
                for k in 0..7 {
                    let hash = sample(47 + (j + i * 6) as u64, k);
                    a.stroke((xx + 3. + hash * 8., yy + k as f32 * 4.), (xx + width / 3. - 3., yy + k as f32 * 4. + 1.), 0.26, 0xe5b39a, 0.12);
                }
            }
            let y = -13. + j as f32 * 34.;
            a.rect(x, y, width, 2.6, WOOD);
            a.rect(x, y + 2.4, width, 0.6, 0xa26b64);
        }
        for i in 0..=3 {
            let xx = x + i as f32 * width / 3.;
            a.rect(xx - 1.4, -15., 3.3, 210., WOOD);
            a.rect(xx + 1.5, -12., 0.55, 207., 0x996062);
        }
        a.rect(x - 4., 188., width + 9., 8., LACQUER);
    }
    for x in [119., 309., 504.] {
        a.grad(x, -26., 9., 223., 0x30202b, 0x563340);
        a.rect(x + 7., -18., 1., 212., 0x9e665c);
    }
    a.rect(-181., -106., 1002., 133., 0x2b1d2b);
    a.grad(-181., 0., 1002., 18., 0x412b38, 0x57343d);
    a.rect(-181., 18., 1002., 2., 0x985e57);
    a.rect(-181., 20., 1002., 8., 0x34212e);
    for i in 0..116 {
        let x = -180. + i as f32 * 8.8;
        let y = 3. + sample(74, i) * 13.;
        a.stroke((x, y), (x + 6. + sample(34, i) * 13., y + 0.2), 0.42, 0xd28a6d, 0.16);
    }
    a.grad(-181., 185., 1002., 80., 0x51323d, 0x2b202f);
    a.rect(-181., 185., 1002., 3., 0x986451);
    a.rect(-181., 189., 1002., 7., 0x352330);
    a.rect(-181., 216., 1002., 1.2, 0x67404b);
    for x in [-31., 27., 96., 168., 470., 551., 626., 700.] {
        a.rect(x, 201., 3., 61., 0x37242f);
        a.rect(x + 3., 203., 0.8, 59., 0x68434c);
    }
}

fn lantern(a: &mut Art, x: f32, y: f32, rx: f32, ry: f32, silk: Color, decorated: bool) {
    a.line((x, 16.), (x, y - ry + 2.), 1., 0x9c6a5a);
    a.glow(x, y, rx * 2.8, ry * 2.35, 0xec8b58, 0.24);
    a.shaded_oval(x, y, rx, ry, blend(silk, LIGHT, 174), silk);
    a.ellipse(x + rx * 0.15, y, rx * 0.79, ry * 0.94, 0xffce98, 0.15);
    for j in 1..13 {
        let t = -1. + j as f32 / 7.;
        let span = rx * (1. - t * t).sqrt();
        let yy = y + t * ry;
        for i in 0..8 {
            let u = i as f32 * 0.25 - 1.;
            let v = u + 0.25;
            a.stroke((x + span * u, yy + 2.2 * (1. - u * u)), (x + span * v, yy + 2.2 * (1. - v * v)), 0.5, 0x90494c, 0.44);
        }
    }
    for (yy, dy) in [(y - ry, 1.), (y + ry, -1.)] {
        a.oval(x, yy + dy, rx * 0.4, 2.8, 0x55313c);
        a.ellipse(x, yy + dy - 1., rx * 0.35, 1.2, 0xc48b66, 0.75);
    }
    a.line((x, y + ry + 1.), (x, y + ry + 9.), 0.9, 0x8d6670);
    for i in -3..=3 {
        a.line((x, y + ry + 7.), (x + i as f32 * 0.85, y + ry + 17.), 0.58, blend(silk, GOLD, 85));
    }
    if decorated {
        a.stroke((x - rx * 0.66, y + ry * 0.45), (x + rx * 0.44, y - ry * 0.47), 1.1, 0x884653, 0.72);
        for (u, v, r) in [(-0.49, 0.21, 2.4), (-0.21, 0.09, 3.2), (0.28, -0.37, 2.8), (0.18, -0.21, 1.75)] {
            flower(a, x + rx * u, y + ry * v, r, blend(silk, 0xad5766, 178));
        }
    }
}

fn desk(a: &mut Art, w: World) {
    a.grad(-181., 237., 1002., 229., 0x7b4c42, 0x36212d);
    for j in 0..8 {
        let y = 247. + j as f32 * j as f32 * 4.6;
        a.rect(-181., y, 1002., 1.4, 0x4c2b32);
        a.rect(-181., y + 1.4, 1002., 0.6, 0xa36952);
    }
    for i in 0..126 {
        let x = -139. + sample(w.seed ^ 8, i) * 950.;
        let y = 238. + sample(w.seed ^ 9, i) * 207.;
        a.stroke((x, y), (x + 4. + sample(63, i) * 48., y + 0.4), 0.65, [0x9b624c, 0x381f2a, 0xcf8862][i % 3], 0.20);
    }
    a.glow(105., 264., 164., 75., 0xff9a62, 0.13);
    a.glow(550., 246., 150., 65., 0xf6a06d, 0.16);
    model(a, w);

    // Low tea tray with a cast-iron pot and two celadon cups.
    a.shaded_oval(82., 297., 64., 13., 0x3e2530, 0x30202a);
    a.shaded_oval(79., 292., 63., 12., 0xa46649, 0x613642);
    a.shaded_oval(79., 291., 58., 9., 0x72414a, 0x4a2c39);
    a.arch(68., 268., 13.5, 16., 2.4, 0x442d37);
    a.arch(68., 268., 15., 16., 0.7, 0xb47d64);
    a.poly([(78., 274.), (99., 257.), (104., 259.), (90., 284.)], 0x46363a);
    a.line((89., 270.), (99., 259.), 0.7, 0xa17160);
    a.shaded_oval(101., 258., 4.2, 1.4, 0xa8725e, 0x362531);
    a.shaded_oval(68., 278., 24., 13., 0x956b69, 0x382a35);
    a.oval(67., 269., 15., 4.7, 0x4a3740);
    a.shaded_oval(67., 267., 13.5, 3.2, 0xa77b6c, 0x51404a);
    a.oval(66., 263., 3., 2.7, 0x79565a);
    a.oval(65.5, 262.3, 1., 0.6, 0xd89574);
    for i in 0..25 {
        let x = 47. + i as f32 * 1.65;
        a.ellipse(x, 278. + 2. * (x * 0.25).sin(), 0.4, 0.6, 0xc89279, 0.29);
    }
    for (x, y, s) in [(114., 282., 1.), (94., 294., 0.82)] {
        a.oval(x, y + 3. * s, 12. * s, 3. * s, 0xa26b58);
        a.oval(x, y + 2.5 * s, 10. * s, 2.1 * s, 0x5e4447);
        a.poly([(x - 7. * s, y - 6. * s), (x + 7. * s, y - 6. * s), (x + 4. * s, y + 2. * s), (x - 4. * s, y + 2. * s)], 0x7b9883);
        a.oval(x, y - 6. * s, 7.2 * s, 2.25 * s, 0xbfba92);
        a.shaded_oval(x, y - 6. * s, 6.2 * s, 1.58 * s, 0x593834, 0x965a43);
    }
    town::keepsake(a, 164., 289., 8., w.id.wrapping_sub(1));

    // Washi stock, opened folds and the lacquer handle of a marking brush.
    for i in 0..8 {
        let x = 464. + i as f32 * 0.6;
        let y = 310. - i as f32 * 1.35;
        a.poly([(x + 8., y - 32.), (x + 75., y - 27.), (x + 100., y - 2.), (x, y)], [0xb76968, 0x7b4d65, 0xdcb197, 0xb98982][i % 4]);
        a.line((x, y), (x + 100., y - 2.), 0.5, 0xf3bd9e);
    }
    let paper = [(475., 291.), (506., 267.), (554., 279.), (516., 299.)];
    a.poly(paper, 0xe9bc9a);
    a.tri(paper[0], paper[1], paper[3], 0xefc8a9);
    a.tri(paper[1], (532., 278.), paper[3], 0xd6a087);
    a.line(paper[1], paper[3], 0.4, 0xffdfb8);
    for i in 0..15 {
        let t = i as f32 / 15.;
        a.stroke((485. + 19. * t, 288. - 19. * t), (505. + 26. * t, 293. - 15. * t), 0.28, 0xa87571, 0.2);
    }
    for (x, y, r) in [(507., 284., 2.7), (515., 279., 1.7), (524., 288., 2.2), (535., 281., 1.2)] {
        flower(a, x, y, r, 0xb9767a);
    }
    a.line((484., 324.), (574., 309.), 3.4, LACQUER);
    a.line((485., 323.5), (571., 309.), 0.7, 0xe2996d);
    a.line((566., 310.), (574., 309.), 4., 0xbb825f);
    a.tri((574., 307.), (575., 311.), (583., 307.), 0x342634);
    a.shaded_oval(557., 320., 8., 2.3, 0x89625e, 0x452a36);

    // Foreground lip and corners stay visible in tall and wide crops.
    a.grad(-181., 341., 1002., 36., 0x58313b, 0x2d1f2c);
    a.rect(-181., 341., 1002., 2.5, 0x9c5e4d);
    a.rect(-181., 346., 1002., 0.9, 0xbb7757);
    a.rect(-181., 354., 1002., 2., 0x70424a);
}

fn model(a: &mut Art, w: World) {
    a.glow(319., 245., 202., 34., 0x231722, 0.9);
    a.shaded_oval(321., 247., 187., 30., 0x915c4c, 0x3a202e);
    a.shaded_oval(321., 244., 187., 27., 0x4c2938, 0x291e2a);
    a.shaded_oval(321., 239., 187., 27., 0x8c5847, 0x4d2b37);
    a.shaded_oval(321., 237., 181.5, 25., 0x715242, 0x362a33);
    a.shaded_oval(321., 233., 178., 24., 0x575958, 0x403744);
    a.shaded_oval(331., 238., 153., 15., 0x526674, 0x33374b);
    a.shaded_oval(336., 239., 107., 12., 0x5e7684, 0x364654);

    for (x, y, rx, ry) in [(206., 225., 63., 13.), (386., 223., 101., 10.), (460., 226., 32., 9.)] {
        a.shaded_oval(x, y, rx, ry, 0x7e7770, 0x49474d);
    }
    a.dome(205., 226., 58., 62., 0x6a6465, 0x46424c);
    a.dome(230., 229., 66., 36., 0x6c6d63, 0x535055);
    a.dome(437., 228., 57., 61., 0x68676a, 0x443f4b);
    a.dome(412., 229., 64., 38., 0x6c6e64, 0x4e4b54);
    for i in 0..118 {
        let x = 149. + 346. * sample(w.seed, i);
        let y = 216. + 27. * sample(w.seed ^ 49, i);
        let width = 0.7 + 4.3 * sample(w.seed ^ 67, i);
        if y > 229. && (197. ..456.).contains(&x) {
            a.stroke((x, y), (x + width * 2.0, y + 0.07), 0.27, [0xa7a0a4, 0xe5a77f, 0xa1baa6][i % 3], 0.25 + 0.25 * sample(98, i));
        } else {
            a.shaded_oval(x, y, width, width * 0.29, 0x9a8b7b, 0x51494e);
        }
    }

    pagoda(a, 439., 179.);
    for &(x, y, s) in &[
        (166., 199., 0.78),
        (191., 188., 0.94),
        (220., 186., 0.84),
        (240., 201., 0.95),
        (348., 192., 0.8),
        (374., 174., 0.69),
        (386., 204., 0.95),
        (422., 204., 1.),
        (460., 196., 0.78),
        (475., 213., 0.73),
    ] {
        house(a, x, y, s);
    }
    for (i, (x, y)) in [
        (165., 215.),
        (173., 205.),
        (208., 199.),
        (226., 217.),
        (251., 217.),
        (356., 219.),
        (361., 206.),
        (399., 214.),
        (449., 199.),
        (482., 225.),
        (490., 218.),
    ]
    .into_iter()
    .enumerate()
    {
        maple(a, x, y, w.seed.wrapping_add(i as u64), if i % 3 == 2 { 0x928074 } else { 0x9f625d });
    }

    // Stepping stones descend to the near bank below the lit inn.
    for i in 0..22 {
        let u = i as f32 / 22.;
        let x = 265. + 53. * u;
        let y = 225. + 2.4 * (u * TAU).sin();
        a.shaded_oval(x, y, 1.8, 0.65, 0xa79482, 0x605359);
        a.ellipse(x - 0.25, y - 0.16, 0.6, 0.14, 0xd9ae8c, 0.6);
    }
    bridge(a, 335., 247.);
    for (x, y) in [(187., 226.), (222., 225.), (258., 230.), (308., 225.), (363., 229.), (402., 229.), (440., 229.), (474., 231.)] {
        a.line((x, y - 8.), (x, y + 1.), 0.8, 0x573039);
        a.line((x, y - 8.), (x + 3., y - 8.), 0.6, 0x69414a);
        a.glow(x + 2.5, y - 6., 5., 5., GOLD, 0.40);
        a.shaded_oval(x + 2.5, y - 6., 1.45, 1.8, LIGHT, 0xc97555);
        a.rect(x + 1.7, y - 8., 1.6, 0.5, 0x603741);
        for i in 0..3 {
            a.stroke((x + 1. - i as f32 * 0.6, y + 5. + i as f32 * 1.2), (x + 3. + i as f32 * 0.6, y + 5. + i as f32 * 1.2), 0.4, GOLD, 0.3);
        }
    }
    a.shaded_oval(302., 262.4, 25., 3.6, 0x84584d, 0x3b242d);
    a.ellipse(302., 262., 20., 2.45, 0xb28765, 0.65);
    a.ellipse(302., 261.9, 18.4, 2.05, 0x3c2935, 0.95);
    for i in 0..3 {
        a.ellipse(295. + i as f32 * 7., 261.9, 1.1, 0.65, BRASS, 0.65);
    }
}

fn roof(a: &mut Art, x: f32, y: f32, half: f32, rise: f32, tiles: usize) {
    // The ridge rounds down into the field of tiles, while the eaves turn up.
    let ridge = |t: f32| (x + t * half * 0.63, y - rise + 0.7 * t * t);
    let lip = |t: f32| (x + t * half, y - rise * 0.24 * t.powi(6) + 0.45 * t * t);
    let pitch = |t: f32, v: f32| {
        let (p, q) = (ridge(t), lip(t));
        (p.0 + (q.0 - p.0) * v, p.1 + (q.1 - p.1) * v.powf(0.82))
    };
    for i in 0..tiles {
        let u = i as f32 * 2. / tiles as f32 - 1.;
        let v = (i + 1) as f32 * 2. / tiles as f32 - 1.;
        let (p, q, r, s) = (ridge(u), ridge(v), lip(v), lip(u));
        a.poly([p, q, r, s], [0x454451, 0x4e4a55, 0x585360, 0x504956][i % 4]);
        for j in 1..=3 {
            let t = j as f32 * 0.25;
            a.line(pitch(u, t), pitch(v, t), 0.34, 0x38333e);
        }
        a.stroke(p, s, 0.46, 0xa39ca0, 0.52);
        a.line(s, r, 1.05, 0x322834);
        a.stroke((s.0, s.1 - 0.55), (r.0, r.1 - 0.55), 0.40, 0xa98b83, 0.72);
        a.shaded_oval(s.0, s.1 + 0.3, 0.59, 0.60, 0x7d6a71, 0x362936);
    }
    for i in 0..6 {
        let u = i as f32 / 3. - 1.;
        a.line(ridge(u), ridge(u + 1. / 3.), 1.25, 0x322834);
    }
    for sign in [-1., 1.] {
        let (x, y) = ridge(sign);
        a.line((x - sign * 2.7, y), (x + sign * 1.9, y - 1.4), 1.35, 0x3e313d);
        a.shaded_oval(x + sign * 1.7, y - 1.3, 0.9, 0.88, 0x8e7779, 0x4c3b48);
    }
}

fn house(a: &mut Art, x: f32, y: f32, s: f32) {
    a.oval(x + 1., y + 18.5 * s, 17. * s, 3.3 * s, 0x51404a);
    a.grad(x - 11. * s, y, 22. * s, 18. * s, 0xc4997e, 0x986252);
    a.poly([(x + 10. * s, y), (x + 15. * s, y + 3. * s), (x + 15. * s, y + 15. * s), (x + 10. * s, y + 18. * s)], 0x785052);
    a.rect(x - 11. * s, y + 10. * s, 22. * s, 8. * s, 0x69414a);
    for j in 0..8 {
        a.rect(x - 10. * s + j as f32 * 2.8 * s, y + 10. * s, 0.42 * s, 7.6 * s, 0x966257);
    }
    for i in [-1., 1.] {
        let xx = x + i * 5.2 * s;
        a.rect(xx - 3.4 * s, y + 3.3 * s, 6.8 * s, 6.3 * s, 0x553742);
        a.grad(xx - 2.65 * s, y + 4.1 * s, 5.3 * s, 4.85 * s, LIGHT, 0xda914f);
        a.rect(xx - 0.24 * s, y + 4. * s, 0.48 * s, 5. * s, 0x825653);
        a.rect(xx - 2.8 * s, y + 6.1 * s, 5.6 * s, 0.39 * s, 0xa16a52);
    }
    a.rect(x - 11. * s, y + 17.2 * s, 22. * s, 1.1 * s, 0xa57c67);
    roof(a, x, y + 0.7 * s, 14.8 * s, 6.9 * s, 12);
}

fn pagoda(a: &mut Art, x: f32, y: f32) {
    a.shaded_oval(x, y + 14., 22., 3., 0x93887a, 0x504750);
    a.rect(x - 16., y + 10., 32., 3., 0x7a6461);
    a.rect(x - 14., y + 7., 28., 3., 0x9b8272);
    for i in 0..4 {
        let yy = y - i as f32 * 14.;
        let r = 11.7 - 1.65 * i as f32;
        a.grad(x - r, yy - 3., 2. * r, 10.8, 0x9f6254, 0x674148);
        for j in -2..=2 {
            let xx = x + j as f32 * r * 0.33;
            a.rect(xx - 0.8, yy - 0.3, 1.6, 5.2, 0x593744);
            a.rect(xx - 0.5, yy + 0.15, 1., 4.1, 0xebad6d);
        }
        for sign in [-1., 1.] {
            a.line((x + sign * r, yy - 1.), (x + sign * r, yy + 7.7), 1.2, 0xb7765c);
        }
        roof(a, x, yy, r + 7., 7.4, 11);
    }
    a.line((x, y - 60.), (x, y - 48.), 0.8, 0xb98968);
    a.oval(x, y - 61., 1.25, 1.5, GOLD);
    for i in 0..4 {
        a.ellipse(x, y - 58. + i as f32 * 1.6, 1.2 + i as f32 * 0.28, 0.38, 0xd0a17b, 0.9);
    }
}

fn maple(a: &mut Art, x: f32, y: f32, seed: u64, c: Color) {
    a.oval(x + 1.5, y + 0.8, 8., 1.7, 0x59484c);
    a.line((x + 1., y), (x - 1., y - 13.), 0.96, 0x543944);
    for j in 0..15 {
        let dx = sample(seed, j) * 15. - 7.5;
        let dy = sample(seed ^ 36, j) * 9. - 4.5;
        if j % 3 == 0 {
            a.line((x, y - 5.7), (x + dx, y - 12. + dy), 0.55, 0x58414a);
        }
        a.shaded_oval(
            x + dx,
            y - 12.8 + dy,
            1.8 + sample(37, j) * 1.9,
            1.4 + sample(39, j) * 1.3,
            blend(c, 0xffc891, (j % 4 * 19) as u32),
            blend(c, 0x39283c, 89),
        );
    }
}

fn bridge(a: &mut Art, x: f32, y: f32) {
    a.ellipse(x + 0.5, y - 0.7, 27., 2.3, 0x282534, 0.7);
    a.arch(x, y - 0.3, 24., 13., 3.5, 0x5d363f);
    a.arch(x, y - 1.2, 24., 13., 1.45, 0xb86a50);
    a.arch(x, y - 8.8, 24., 13., 0.97, 0xc67c5d);
    a.arch(x, y - 6.0, 24., 13., 0.58, 0x8d524c);
    for j in 0..15 {
        let theta = 0.08 + j as f32 * (TAU * 0.5 - 0.16) / 14.;
        let xx = x + 24. * theta.cos();
        let yy = y - 13. * theta.sin();
        a.line((xx, yy - 1.7), (xx, yy - 9.6), 0.65, 0xaf6651);
        a.oval(xx, yy - 9.6, 0.7, 0.52, 0xd38f66);
        a.line((xx, yy + 0.7), (xx + 0.8 * theta.cos(), yy + 2.0), 0.35, 0x884a47);
    }
    for sign in [-1., 1.] {
        let xx = x + sign * 24.;
        a.rect(xx - 1.2, y - 9.6, 2.4, 10.8, 0x82464a);
        a.rect(xx - 1.55, y - 9.9, 3.1, 0.8, 0xdda076);
    }
}

fn inn(a: &mut Art, w: World) {
    let (x, y) = (w.x, w.y);
    a.ellipse(x + 2., y + 42., 39., 6., 0x312932, 0.79);
    a.dome(x - 1., y + 43., 37., 14., 0x7d7770, 0x535056);
    a.rect(x - 28., y + 37., 57., 4.2, 0x74625d);
    a.rect(x - 27.5, y + 37.2, 56., 0.67, 0xb99c84);
    a.poly([(x + 25., y - 22.), (x + 32., y - 17.), (x + 32., y + 33.), (x + 25., y + 38.)], 0x754b49);
    for j in 0..15 {
        let yy = y - 15. + j as f32 * 3.3;
        a.line((x + 25.8, yy + (yy - y) * 0.025), (x + 31.7, yy - 1.5), 0.28, 0x542e39);
    }
    a.grad(x - 26., y - 22., 52., 59., 0xc39072, 0x9a6050);
    for j in 0..16 {
        let yy = y - 20. + j as f32 * 3.5;
        a.rect(x - 25., yy, 50., 0.35, 0xa26452);
        a.rect(x - 25., yy + 0.36, 50., 0.22, 0xe7ad7d);
        let xx = -20. + sample(94, j) * 26.;
        a.stroke((x + xx, yy + 1.1), (x + xx + 13.8, yy + 1.4), 0.23, 0xecbb95, 0.42);
    }
    for dx in [-26., -13.1, 13.1, 24.9] {
        a.grad(x + dx, y - 19., 1.6, 55.8, 0x69414a, 0x56313c);
        a.rect(x + dx + 0.15, y - 19., 0.25, 55.8, 0xc59370);
    }
    for dx in [-20., 20.] {
        let xx = x + dx;
        a.glow(xx, y + 0.7, 9.5, 15., 0xf6a456, 0.39);
        a.rect(xx - 4.9, y - 7., 9.8, 15., 0x69404a);
        a.grad(xx - 3.75, y - 5.85, 7.5, 12.5, 0xf9d89b, 0xca8051);
        for j in 1..4 {
            a.rect(xx - 3.75 + j as f32 * 1.875, y - 5.85, 0.36, 12.45, 0x9c6352);
        }
        a.rect(xx - 4., y + 1., 8., 0.5, 0x985e50);
        a.rect(xx - 5.1, y + 7.8, 10.2, 0.42, 0xe2ad83);
        a.rect(xx - 6.15, y + 19.2, 12.3, 12.5, 0x65404a);
        a.grad(xx - 5.3, y + 20., 10.6, 10.4, 0xe3aa70, 0xa95d4b);
        for j in 1..5 {
            a.rect(xx - 5.3 + j as f32 * 2.12, y + 20., 0.36, 10.4, 0x8c514b);
        }
    }

    a.rect(x - 10.1, y + 19.1, 20.2, 17.9, 0x583743);
    a.grad(x - 8.5, y + 20., 17., 15.8, 0xecc78d, 0xb66e4d);
    a.rect(x - 8.5, y + 28., 17., 7.8, 0x916050);
    a.rect(x - 0.4, y + 24., 0.8, 11., 0x693e44);
    for i in 0..3 {
        let xx = x - 8.7 + i as f32 * 5.8;
        a.poly([(xx, y + 20.1), (xx + 5.6, y + 20.1), (xx + 5.4, y + 25.8), (xx + 0.22, y + 26.)], 0x805265);
        a.line((xx + 0.45, y + 20.4), (xx + 0.51, y + 25.65), 0.18, 0xba807c);
        flower(a, xx + 2.9, y + 23.2, 0.72, 0xdca181);
    }
    for j in 0..3 {
        let xx = x - 9. - j as f32 * 1.25;
        a.rect(xx, y + 36.2 + j as f32 * 1.18, 2. * (x - xx), 1.6, 0x6b5753);
        a.rect(xx + 0.36, y + 36.25 + j as f32 * 1.18, 2. * (x - xx) - 0.72, 0.42, 0xbb9680);
    }

    roof(a, x + 0.5, y - 18.7, 34.8, 12.5, 29);
    for j in 0..12 {
        let xx = x - 24. + j as f32 * 4.4;
        a.rect(xx, y - 18.1, 1.9, 1.6, 0x784a49);
        a.rect(xx + 0.19, y - 17.5, 1.49, 0.33, 0xaf785d);
    }
    roof(a, x + 0.5, y + 16., 32.5, 4.8, 24);

    // Bracket lanterns and their reflected rim on the wooden surround.
    for sign in [-1., 1.] {
        let xx = x + sign * 11.8;
        a.glow(xx, y + 9.1, 4.9, 4.5, GOLD, 0.52);
        a.line((xx, y + 5.6), (xx, y + 7.2), 0.29, 0x69404a);
        a.shaded_oval(xx, y + 8.6, 1.38, 1.84, LIGHT, 0xd17a53);
        a.rect(xx - 0.75, y + 6.76, 1.5, 0.38, 0x774547);
        a.rect(xx - 0.65, y + 10.2, 1.3, 0.4, 0x884a47);
        a.stroke((xx - 1.05, y + 8.8), (xx + 1.05, y + 8.8), 0.15, 0xa7514a, 0.62);
    }
    town::keepsake(a, x, y - 12.65, 2.8, w.id);
    a.glow(x, y + 0.7, 19.5, 11.5, GOLD, 0.32);

    // Beveled frame and the slid-open shutters sit outside the aperture.
    a.rect(x - 11.65, y - 7.3, 23.3, 14.85, 0x5b3742);
    a.rect(x - 11.3, y - 7.03, 22.6, 0.45, 0xdd9f70);
    a.rect(x - 10.95, y - 6.35, 21.9, 12.75, 0x9e6450);
    a.rect(x - 10.4, y - 5.98, 20.8, 12.03, 0x482c39);
    a.rect(x - 11.95, y + 6.96, 23.9, 1.2, 0xc88e67);
    a.rect(x - 11.95, y + 7.91, 23.9, 0.55, 0x71434a);
    for sign in [-1., 1.] {
        let xx = x + sign * 12.0;
        a.rect(xx - 0.48, y - 5.4, 0.96, 10.8, 0x744148);
        for j in 0..8 {
            let yy = y - 5.0 + j as f32 * 1.4;
            a.rect(xx - 0.48, yy, 0.56, 0.25, 0xd79c77);
        }
    }

    a.rect(w.x - HALF_W, w.y - HALF_H, 20., 11.4, LIGHT);
    a.interior();
    a.motion(Moving::Glass);
}

pub(super) fn motion(a: &mut Art, w: World, time: f64) {
    // Paper petals drift down the central view, beyond the bars at either side.
    for i in 0..12 {
        let p = (time * (0.023 + i as f64 * 0.0012) + sample(w.seed ^ 7, i) as f64).rem_euclid(1.) as f32;
        let x = 138. + 152. * sample(w.seed ^ 44, i) + p * 46. + 7. * (p * TAU * 1.5 + i as f32).sin();
        let y = 41. + p * 126.;
        let alpha = (p * 12.).min((1. - p) * 10.).min(1.) * 0.74;
        let r = 0.6 + 0.68 * sample(w.seed ^ 51, i);
        a.ellipse(x, y, r, 0.23 + r * 0.57 * (p * TAU * 3. + i as f32).sin().abs(), 0xf4b6a8, alpha);
    }
    for i in 0..5 {
        let p = (time * 0.33 + i as f64 * 0.2).rem_euclid(1.) as f32;
        let x = 102. + 3.2 * (p * TAU + i as f32).sin();
        a.glow(x, 256. - p * 21., 1.1 + p * 4., 1.35 + p * 3.2, 0xffd5ab, 0.24 * (p * TAU * 0.5).sin());
    }
    for i in 0..9 {
        let p = (time * 0.16 + sample(w.seed ^ 59, i) as f64).rem_euclid(1.) as f32;
        let x = 296. + i as f32 * 16. + p * 6.;
        let y = 248. - 10. * sample(w.seed ^ 61, i);
        a.stroke((x, y), (x + 1.6 + 1.3 * p, y + 0.06), 0.28, 0xffc48b, 0.36 * (p * TAU * 0.5).sin());
    }
}
