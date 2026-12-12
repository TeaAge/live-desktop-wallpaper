//! Rain on the attic glass, and the still life on this side of it.
use super::{
    camera::{mix, World},
    paint::*,
    town,
};
use std::f32::consts::TAU;

pub(super) fn workshop(a: &mut Art, w: World) {
    // Bleed extends all the way to the edges of the parent sash.
    a.grad(-181., -106., 1002., 572., 0x161b2c, 0x38212a);
    let f = w.family;
    let (left, right) = [(97., 542.), (68., 558.), (128., 575.)][f];
    let (sky, haze) = [(0x152944, 0x859eac), (0x163446, 0x7eb4a3), (0x39314e, 0xe29b7c)][f];
    a.grad(left, -106., right - left, 248., sky, haze);
    a.rect(left, 142., right - left, 46., haze);
    a.glow(406., 98., 107., 62., [0xf2bc9e, 0xffdb94, 0xffb378][f], 0.30);
    let seed = mix(w.seed ^ 51);
    // Two distant banks, broken up by pitched roofs, antennae and steeples.
    for j in 0..2 {
        let col = [[0x465f78, 0x253d58], [0x416870, 0x1d4149], [0x81586a, 0x43384f]][f][j];
        for i in 0..21 {
            let hash = mix(seed ^ (i + 37 * j) as u64);
            let x = left + i as f32 * 22.;
            let y = 107. + j as f32 * 31. - (hash % 36) as f32;
            a.rect(x, y - 0.2, 22.25, 186.2 - y, col);
            a.tri((x - 2., y), (x + 12., y - 7.), (x + 24., y), col);
            a.rect(x + 3., y - 12., 3., 15., col);
            if i % 7 == 0 {
                a.rect(x + 4., y - 25., 9., 28., col);
                a.tri((x + 3., y - 25.), (x + 8., y - 49.), (x + 14., y - 25.), col);
                a.line((x + 8., y - 54.), (x + 8., y - 40.), 0.8, col);
            }
            for k in 0..9 {
                if hash & (1 << (k + 10)) != 0 {
                    a.tint(x + 4. + (k % 3) as f32 * 5., y + 5. + (k / 3) as f32 * 8., 2., 3., LIGHT, if k % 2 == 0 { 0.44 } else { 0.17 });
                }
            }
        }
    }
    a.grad(left, 163., right - left, 23., 0x253649, 0x151f32);
    a.motion(Moving::Weather);
    let reflected = [282., 391., 344.][f];
    a.glow(reflected + 24., 86., 83., 52., 0xe9a665, 0.21);
    a.ellipse(reflected + 44., 74., 24., 4., 0xffd69a, 0.11);
    for &x in &[left, right, [230., 173., 295.][f], [421., 476., 497.][f]] {
        a.rect(x - 7., -106., 12., 291., 0x142033);
        a.rect(x - 5., -106., 2., 291., 0x374051);
        a.rect(x + 5., -106., 1., 291., 0x796061);
    }
    a.rect(left, [22., 50., 14.][f], right - left, 7., 0x182439);
    a.rect(left, 184., right - left, 3., 0x9e7361);
    a.rect(left, 179., right - left, 5., 0x182032);
    for &x in &[left - 21., right + 5.] {
        a.rect(x, -106., 17., 294., 0x0b1321);
        a.rect(x + 13., -106., 3., 294., 0x574044);
    }
    // The garret rafters, conservatory trusses and round chart-room window
    // change the silhouette outside the same line of sight.
    match f {
        0 => {
            for (p, q) in [((72., 76.), (263., -30.)), ((545., 64.), (432., -30.))] {
                a.line(p, q, 21., 0x11192b);
                a.line(p, q, 13., 0x372938);
                a.line(p, q, 2., 0x624244);
            }
            // Portrait framing and the parent's wider aperture reveal
            // the lintel above the usual top of the composition.
            a.rect(left - 17., -106., right - left + 34., 68., 0x13182a);
            a.rect(left - 17., -43., right - left + 34., 24., 0x11192b);
            a.rect(left - 17., -40., right - left + 34., 16., 0x372938);
            a.rect(left - 17., -25., right - left + 34., 1., 0x704442);
            for x in [253., 438.] {
                a.rect(x - 7., -43., 14., 24., 0x192132);
                a.oval(x, -32., 2.8, 2.8, 0x96603d);
                a.oval(x - 0.8, -33., 1., 1., 0xf1ba71);
            }
        }
        1 => {
            for i in 0..5 {
                let x = 74. + i as f32 * 96.;
                a.line((x, 51.), (x + 45., -8.), 4., 0x1c3539);
                a.line((x + 45., -8.), (x + 96., 51.), 4., 0x1c3539);
                a.line((x, 52.), (x + 45., -6.), 0.86, 0x899881);
            }
        }
        _ => {
            for (width, color) in [(16., 0x3c2734), (8., 0xb56b43), (1.3, 0xfbd284)] {
                a.arch(393., 158., 146., 176., width, color);
            }
            for j in 0..=12 {
                let t = std::f32::consts::PI * j as f32 / 12.;
                a.oval(393. + 146. * t.cos(), 158. - 176. * t.sin(), 2.1, 2.1, 0x633f3a);
            }
        }
    }
    // Shelves on the two dark outer edges.
    for (x, y) in [(left - 239., 130.), (right + 19., 85.), (right + 19., 169.)] {
        a.rect(x, y - 78., 219., 78., 0x101522);
        let mut u = x + 6.;
        for j in 0..13 {
            let k = mix(seed + j);
            let h = 29. + (k % 38) as f32;
            let col = [0x272435, 0x462e37, 0x273342, 0x373142, 0x603e40][k as usize % 5];
            let width = 7. + (k % 9) as f32;
            a.rect(u, y - h, width, h, col);
            a.tint(u, y - h + 5., width, 2., GOLD, 0.23);
            a.tint(u + 2., y - 13., width - 4., 7., LIGHT, 0.12);
            u += width + 2.;
        }
        a.rect(x, y, 226., 12., 0x201c2b);
        a.rect(x, y, 226., 2., 0x654342);
    }
    match f {
        0 => {
            // Brass pendulum and a rosewood case.
            a.rect(461., 77., 47., 103., 0x241e29);
            a.grad(465., 93., 39., 82., 0x543031, 0x332332);
            a.rect(472., 106., 25., 64., 0x161b29);
            a.motion(Moving::Clock);
            dial(a, 484., 83.);
            a.motion(Moving::Hands);
        }
        1 => {
            for x in [136., 431., 537.] {
                a.line((x, -108.), (x, 64.), 1., 0x2a2330);
                a.oval(x, 65., 18., 12., 0x734539);
                leaves(a, x, 61., 31., w.seed ^ x as u64);
            }
            leaves(a, 505., 172., 58., w.seed);
        }
        _ => {
            // Chart, compass rose and rolled charts on the jamb.
            a.grad(151., 27., 98., 129., 0xac7b59, 0x775045);
            for j in 0..8 {
                let h = 43. + j as f32 * 13.;
                a.tint(156., h, 87., 0.8, INK, 0.34);
                a.tint(h + 115., 35., 0.8, 116., INK, 0.28);
            }
            compass(a, 197., 85., 33.);
            for j in 0..5 {
                let x = 506. + j as f32 * 10.;
                let y = 82. + (mix(seed ^ j) % 43) as f32;
                a.grad(x, y, 11., 183. - y, 0xc79970, 0x513039);
                a.oval(x + 5.5, y, 5.5, 2., 0x4a2d32);
                a.rect(x, 146., 11., 4., 0x763639);
            }
        }
    }
    a.grad(-181., 187., 1002., 279., [0x633f3c, 0x503737, 0x69402f][f], 0x120f1c);
    for j in 0..7 {
        let y = 193. + j as f32 * 32.;
        a.rect(-181., y, 1002., 2., 0x241b29);
        a.tint(-181., y + 2., 1002., 1., 0xc48858, 0.39);
    }
    for j in 0..255 {
        let k = mix(seed ^ j);
        a.tint((k % 971) as f32 - 178., 190. + ((k >> 14) % 272) as f32, 13. + (k % 75) as f32, 0.7, if j % 3 == 0 { 0xffb980 } else { INK }, 0.12);
    }
    // Leave the covered centre unlit. Only the edges of the bench
    // receive direct light outside the cutting mat.
    a.glow(180., 213., 86., 56., 0xe28b42, 0.35);
    a.glow(475., 236., 88., 61., 0xe28b42, 0.28);
    a.glow(302., 298., 159., 44., 0xe28b42, 0.27);
    a.poly([(193., 201.), (458., 201.), (564., 297.), (109., 297.)], 0x192331);
    a.poly([(195., 202.), (455., 202.), (556., 293.), (118., 293.)], 0x345557);
    for j in 0..27 {
        let x = j as f32;
        a.stroke((195. + x * 10., 202.), (118. + x * 16.8, 293.), 0.65, 0xa7d1b3, 0.42);
    }
    for j in 0..10 {
        let t = j as f32 / 10.;
        a.tint(196. - t * 76., 203. + t * 90., 258. + t * 174., 0.7, 0xabceb1, 0.42);
    }
    // Reflected lamp light follows the grain around the mat.
    for j in 0..58 {
        let n = mix(seed ^ j);
        a.tint(91. + (n % 427) as f32, 206. + ((n >> 15) % 124) as f32, 8. + (n % 23) as f32, 0.58, 0xffbb60, 0.22);
    }
    lamp(a, w);
    a.motion(Moving::Lamplight);
    if f == 2 {
        a.ellipse(101., 259., 68., 19., 0x2a2330, 0.86);
        a.ellipse(101., 254., 68., 16., 0x965042, 1.);
        a.ellipse(101., 251., 64., 14., 0x66323a, 1.);
    }
    a.motion(Moving::Cat);
    tools(a, w);
    town::model(a, w);
    // One small cut-out from the street we just passed.
    let old = w.id.saturating_sub(1);
    let x = [414., 246., 465.][f];
    a.ellipse(x, 301., 20., 3., INK, 0.6);
    town::keepsake(a, x, 296., 9., old);
    a.glow(x, 288., 33., 18., 0xef8839, 0.16);
}
fn dial(a: &mut Art, x: f32, y: f32) {
    // Concentric turned brass and rosewood. Polished edges catch the
    // lamplight from the left, while the dial itself is inset in shadow.
    a.oval(x, y, 31., 31., 0x1b1927);
    for (r, top, bottom) in [(29.6, 0x764239, 0x2a1e2b), (27.8, 0xe59a57, 0x84442f), (26.8, 0x744132, 0x492733), (24.3, 0x39212c, 0xc07743), (22.8, 0xffca7c, 0xb06a40), (21.5, 0x151928, 0x382735)] {
        a.shaded_oval(x, y, r, r, top, bottom);
    }
    let at = |angle: f32, r: f32| (x + angle.cos() * r, y + angle.sin() * r);
    for i in 0..60 {
        let t = i as f32 * TAU / 60.;
        let (r, width, c) = if i % 15 == 0 {
            (16., 1.34, LIGHT)
        } else if i % 5 == 0 {
            (17., 0.91, GOLD)
        } else {
            (19.1, 0.32, 0xc28753)
        };
        a.line(at(t, r), at(t, 20.2), width, c);
    }
    for i in 0..4 {
        let (u, v) = at((i as f32 + 0.5) * TAU / 4., 25.6);
        a.oval(u, v, 0.76, 0.76, 0x281e28);
        a.oval(u - 0.12, v - 0.14, 0.49, 0.49, GOLD);
    }
    a.glow(x - 11., y - 10., 19., 16., 0xffbd69, 0.12);
}

/// The local time of day in hours (0 to 24, with the minutes and seconds as fractions).
/// Tests see a fixed ten past ten, so two draws of the same moment give the same shapes.
#[cfg(test)]
pub(super) fn local_hours() -> f64 {
    10. + 10. / 60.
}

#[cfg(not(test))]
pub(super) fn local_hours() -> f64 {
    let mut st = crate::win32::SYSTEMTIME::default();
    unsafe { crate::win32::GetLocalTime(&mut st) };
    st.wHour as f64 + st.wMinute as f64 / 60. + (st.wSecond as f64 + st.wMilliseconds as f64 / 1000.) / 3600.
}

/// Angles of the hour and minute hand at `hours` (0 = pointing up, clockwise, y down).
pub(super) fn hand_angles(hours: f64) -> (f32, f32) {
    let up = -std::f64::consts::FRAC_PI_2;
    let tau = std::f64::consts::TAU;
    let hour = up + tau * (hours % 12.) / 12.;
    let minute = up + tau * (hours * 60. % 60.) / 60.;
    (hour as f32, minute as f32)
}

/// The attic clock's hands, tapered to fine points, and the boss over them.
pub(super) fn hands(a: &mut Art, hours: f64) {
    let (x, y) = (484., 83.);
    let (hour, minute) = hand_angles(hours);
    for (t, length, width) in [(hour, 11.6, 1.25), (minute, 16., 0.78)] {
        let point = |along: f32, across: f32| (x + t.cos() * along - t.sin() * across, y + t.sin() * along + t.cos() * across);
        a.poly([point(-1., 0.), point(3., width), point(length, 0.), point(3., -width)], LIGHT);
        a.line(point(-1., 0.), point(length - 1.2, 0.), width * 0.34, GOLD);
    }
    a.oval(x, y, 2.25, 2.25, 0x291e29);
    a.shaded_oval(x, y, 1.75, 1.75, LIGHT, 0xb16d3e);
    a.oval(x, y, 0.69, 0.69, 0x542a2a);
}

fn compass(a: &mut Art, x: f32, y: f32, r: f32) {
    for (s, c) in [(1., 0x4a3032), (0.96, 0xc79462), (0.85, 0x663739), (0.81, 0xd4a469)] {
        a.oval(x, y, r * s, r * s, c);
    }
    for i in 0..8 {
        let t = i as f32 * TAU / 8.;
        let d = r * if i % 2 == 0 { 0.93 } else { 0.58 };
        let p = (x + d * t.cos(), y + d * t.sin());
        a.tri(p, (x, y), (x - r * 0.15 * t.sin(), y + r * 0.15 * t.cos()), 0x37293a);
        a.tri(p, (x, y), (x + r * 0.15 * t.sin(), y - r * 0.15 * t.cos()), 0xa64e38);
    }
}
fn leaves(a: &mut Art, x: f32, y: f32, r: f32, seed: u64) {
    for j in 0..19 {
        let k = mix(seed ^ j);
        let t = (k % 628) as f32 * 0.01;
        let (u, v) = (x + r * t.cos(), y - r * (t.sin() + 0.5));
        a.line((x, y), (u, v), 1., 0x37534c);
        a.oval(u, v, 4. + r / 10., r / 4., [0x1e4244, 0x3c6560, 0x729064][k as usize % 3]);
        a.line((u, v + 4.), (u, v - r / 5.), 0.7, 0x9fab72);
    }
}

fn lamp(a: &mut Art, w: World) {
    let (bx, jx, jy, x, y) = [(186., 133., 93., 282., 67.), (503., 536., 85., 391., 62.), (210., 245., 49., 344., 75.)][w.family];
    a.ellipse(bx - 8., 213., 47., 8., INK, 0.64);
    for (dx, dy, r, h, c) in [
        (0., 209., 36., 9., 0x191725),
        (0., 206., 34., 8., 0x935335),
        (0., 204., 34., 7., 0xe9a858),
        (-1., 203., 33., 7., 0x603837),
        (0., 201., 22., 5., 0x33262b),
    ] {
        a.oval(bx + dx, dy, r, h, c);
    }
    let joint = (jx, jy);
    let pivot = (x - 9., y - 27.);
    for (p, q) in [((bx, 200.), joint), (joint, pivot), (pivot, (x, y - 12.))] {
        for (off, t, c) in [(-1., 10., INK), (0., 7., 0x79402c), (1., 4., 0xca7940), (2., 1.4, 0xffd284)] {
            a.line((p.0 + off, p.1), (q.0 + off, q.1), t, c);
        }
    }
    a.line((bx - 11., 196.), (jx - 10., jy), 2., 0x352435);
    for (u, v) in [(bx, 196.), joint, pivot] {
        for (r, c) in [(10., INK), (8., 0xb56d3a), (6., 0x4b2e2f), (3., 0xe7a352)] {
            a.oval(u, v, r, r, c);
        }
        a.rect(u - 1., v - 1., 3., 1., LIGHT);
    }
    a.veil([(x - 37., y + 15.), (x + 36., y + 15.), (x + 175., 226.), (x - 103., 226.)], 0xffcc76, 0.105);
    a.glow(x + 7., y + 53., 95., 83., 0xffb33e, 0.38);
    a.glow(x, y + 21., 80., 54., 0xffcc67, 0.58);
    let cap = [0x3e4945, 0x76513b, 0x245358][w.family];
    a.oval(x, y - 13., 15., 12., 0x352531);
    a.oval(x, y - 12., 13., 9., 0xb27540);
    a.dome(x, y + 16., 42., 34., 0x261e28, 0x261e28);
    a.dome(x, y + 16., 40., 32., blend(cap, 0x9abaaa, 60), cap);
    a.ellipse(x - 14., y - 3., 8., 6., 0x95b5a3, 0.36);
    a.line((x - 23., y + 2.), (x - 30., y + 11.), 4., 0x8c9f84);
    a.oval(x, y + 16., 43., 10., 0x35212a);
    a.shaded_oval(x, y + 16., 42., 8., 0xb76737, 0xffcf6e);
    a.oval(x, y + 16., 37., 6., 0xffe6a1);
    a.shaded_oval(x, y + 19., 10., 8., 0xffea9e, 0xfff9d8);
    a.glow(x, y + 22., 49., 26., 0xffe271, 0.44);
}

fn tools(a: &mut Art, w: World) {
    let f = w.family;
    // On the sill: a jam jar of brushes and some open enamel tins.
    let x = [546., 168., 555.][f];
    for j in 0..7 {
        let u = x - 28. + j as f32 * 9.;
        let v = 106. + (mix(w.seed + j) % 37) as f32;
        a.line((x, 202.), (u, v), 3., [0xbf7449, 0x673b3b, 0xd2975a][j as usize % 3]);
        a.line((u, v), (u + (u - x) * 0.07, v - 8.), 3., 0x95a3a2);
        a.oval(u + (u - x) * 0.09, v - 10., 2., 6., 0x342533);
    }
    a.ellipse(x, 229., 27., 6., INK, 0.67);
    a.grad(x - 17., 170., 34., 56., 0x536060, 0x293447);
    a.oval(x, 226., 17., 4., 0x273440);
    a.oval(x, 170., 17., 4., 0x88978c);
    a.oval(x, 170., 15., 2.8, 0x252535);
    a.rect(x - 13., 177., 2., 42., 0x899281);
    a.rect(x - 17., 187., 34., 17., 0xb28158);
    a.rect(x - 12., 190., 19., 2., 0x7d5140);
    a.rect(x - 12., 194., 13., 1., 0x7d5140);
    a.rect(x - 12., 197., 16., 1., 0x7d5140);
    a.tint(x + 7., 173., 7., 52., INK, 0.25);
    a.rect(x - 17., 175., 33., 1., 0x8d9982);
    if f == 1 {
        // Field notebook with a pressed sprig, garden twine and shears.
        a.poly([(356., 293.), (476., 281.), (504., 325.), (368., 333.)], 0x432533);
        a.poly([(356., 290.), (476., 279.), (504., 323.), (368., 330.)], 0xc5ac78);
        a.line((414., 285.), (432., 326.), 1.8, 0x8c6145);
        for i in 0..7 {
            let v = 290. + i as f32 * 4.;
            a.line((426. + i as f32 * 2., v), (468. + i as f32 * 2., v - 4.), 0.67, 0x8c734f);
        }
        a.line((377., 324.), (404., 290.), 1.3, 0x3b5845);
        for i in 0..5 {
            let x = 382. + i as f32 * 4.2;
            let y = 318. - i as f32 * 5.2;
            a.oval(x - 4., y - 3., 3.7, 5., 0x507655);
            a.oval(x + 5., y + 2., 6., 3.4, 0x79904e);
        }
        for u in [143., 161.] {
            a.oval(u, 294., 11., 7., 0xc9793d);
            a.oval(u, 294., 7., 4., 0x412436);
        }
        a.line((145., 300.), (223., 321.), 3.8, 0x7d8c85);
        a.line((163., 300.), (219., 327.), 3.8, 0xbbaf8e);
        a.oval(183., 310., 3., 3., 0xb27a45);
        return;
    }
    for (i, c) in [0x977342, 0x39676a, 0x963c37].into_iter().enumerate() {
        let u = 526. + i as f32 * 24.;
        let y = 265. - (i % 2) as f32 * 9.;
        a.ellipse(u, y, 17., 4., INK, 0.7);
        a.rect(u - 11., y - 19., 22., 18., 0x272333);
        a.oval(u, y - 1., 11., 3., 0x272333);
        a.rect(u - 10., y - 16., 20., 12., c);
        a.rect(u - 8., y - 14., 4., 8., 0xd5a66c);
        a.oval(u, y - 19., 11., 3.8, 0xc5ac87);
        a.oval(u, y - 19., 9., 2.8, c);
    }
    a.poly([(200., 299.), (329., 294.), (350., 327.), (157., 334.)], 0x211c28);
    a.poly([(193., 295.), (325., 292.), (343., 322.), (158., 329.)], 0xb48761);
    for i in 0..7 {
        let j = i as f32 * 11.;
        a.line((209. + j, 300.), (189. + j, 321.), 0.7, 0x785544);
    }
    a.line((169., 323.), (334., 317.), 0.7, 0x805642);
    a.line((238., 327.), (365., 300.), 6., 0x36212b);
    a.line((238., 324.), (365., 297.), 5., 0xd67a36);
    a.line((238., 323.), (365., 296.), 1., 0xffca72);
    a.tri((238., 321.), (240., 326.), (226., 327.), 0xe7bc84);
    a.tri((230., 325.), (230., 327.), (224., 327.), INK);
    if f == 2 {
        compass(a, 202., 303., 20.);
    }
}

pub(super) fn clock(a: &mut Art, _: World, t: f64) {
    let dx = (t * 2.7).sin() as f32 * 8.;
    a.line((484., 99.), (484. + dx, 149.), 2., 0xc78848);
    a.oval(484. + dx, 149., 8.6, 8.6, 0x6a372f);
    a.shaded_oval(484. + dx, 149., 8., 8., 0xffd778, 0xb26437);
    a.shaded_oval(484. + dx, 149., 6.7, 6.7, 0xc47b3f, 0xf3b65b);
    a.glow(481. + dx, 145.7, 4., 3.6, LIGHT, 0.8);
}

pub(super) fn weather(a: &mut Art, w: World, time: f64) {
    let seed = mix(w.seed ^ 92);
    let f = w.family;
    let (l, r) = [(98., 540.), (70., 556.), (130., 573.)][f];
    if f == 2 {
        // Gulls riding the updraft above the harbour.
        for j in 0..5 {
            let x = l + ((time * 4.5 + j as f64 * 48.) % (r - l - 20.) as f64) as f32;
            let y = 51. + j as f32 * 8. + (time * 0.7 + j as f64).sin() as f32 * 4.;
            let flap = (time * 2.4 + j as f64).sin() as f32 * 3.;
            a.line((x - 5., y + flap), (x, y), 1.2, 0x37314a);
            a.line((x, y), (x + 6., y + flap - 1.), 1.2, 0x37314a);
        }
        return;
    }
    a.detail = 0.25;
    for i in 0..145 {
        let k = mix(seed ^ i);
        let speed = if f == 0 { 14. + (k % 100) as f64 * 0.52 } else { 5. + (k % 7) as f64 };
        let y = -94. + ((time * speed + ((k >> 12) % 273) as f64) % 273.) as f32;
        let x = l + 7. + ((k >> 19) as f32 % (r - l - 18.));
        if f == 0 {
            let h = 2. + (k % 11) as f32;
            a.stroke((x + 1.5, y - h), (x, y), 0.84, 0xbbe3f4, 0.33);
            if i % 4 == 0 {
                a.ellipse(x, y, 0.95, 1.35, 0xdbf8ff, 0.56);
            }
        } else {
            a.ellipse(x + (time * 0.6 + i as f64).sin() as f32 * 5., y, 1.5, 1.6, 0xffefd7, 0.55);
        }
    }
}

pub(super) fn cat(a: &mut Art, w: World, time: f64, response: super::Response) {
    let (x, y) = [(105., 246.), (566., 256.), (109., 244.)][w.family];
    let breath = (time * 1.67).sin() as f32 * 1.2;
    let (fur, rim, shade) = [(0x9d5035, 0xe59958, 0x643237), (0x50516a, 0xa48b7e, 0x342e45), (0xb37759, 0xf3bd7a, 0x694040)][w.family];
    a.ellipse(x, y + 15., 79., 14., 0x100f1f, 0.81);
    for (s, c) in [(4., INK), (2., rim), (0., fur)] {
        a.oval(x - 8., y - 10., 53. + s, 28. + breath + s, c);
    }
    for i in 0..4 {
        let u = x - 31. + i as f32 * 12.;
        let v = y - 37. - breath + (i as f32 - 2.).powi(2) * 0.8;
        a.tri((u - 6., v + 1.), (u + 2., v), (u + 3., v + 12.), shade);
    }
    a.oval(x - 5., y, 48., 18., shade);
    // Folded paws, tipped ears, cheek tufts and shut eyes.
    a.oval(x + 35., y + 8., 21., 7., 0xf0b77d);
    let (u, v) = (x + 34., y - 10.);
    for d in [-1., 1.] {
        let p = (u + d * 22., v - 29.);
        a.tri((u + d * 26., v - 4.), p, (u + d * 4., v - 14.), INK);
        a.tri((u + d * 23., v - 4.), (p.0, v - 25.), (u + d * 6., v - 12.), rim);
        a.tri((u + d * 20., v - 6.), (u + d * 20., v - 20.), (u + d * 11., v - 12.), shade);
    }
    a.oval(u, v, 25., 17., rim);
    a.oval(u - 2., v - 1., 22., 15., fur);
    for d in [-1., 1.] {
        a.oval(u + d * 6., v + 7., 8., 6., 0xf4c28a);
        let open = response.prop;
        let eye = u + d * 10.;
        a.line((u + d * 5., v), (eye, v + 2. - open * 3.), 1.8, INK);
        a.line((eye, v + 2. - open * 3.), (u + d * 15., v - 1.), 1.8, INK);
        if open > 0.01 {
            let iris = eye + response.gaze * 1.9;
            a.ellipse(eye, v, 4.8, 3.9 * open, INK, open);
            a.ellipse(eye, v, 4.1, 3.2 * open, 0xb9c578, open);
            a.ellipse(iris, v, 1.8, 3.1 * open, INK, open);
            a.ellipse(iris - 0.55, v - 1.35 * open, 0.7, 0.7 * open, 0xfff8d7, open);
        }
        a.tri((u + d * 2., v - 16.), (u + d * 7., v - 16.), (u + d * 3., v - 6.), shade);
        for j in 0..2 {
            a.stroke((u + d * 10., v + 6. + j as f32 * 2.), (u + d * 28., v + 5. + j as f32 * 5.), 0.65, LIGHT, 0.77);
        }
    }
    a.tri((u - 3., v + 5.), (u + 3., v + 5.), (u, v + 8.), 0x532c36);
    for i in 0..17 {
        let t = i as f32 * 0.115;
        let (u, v) = (x - 8. - 46. * t.cos(), y - 5. + 19. * t.sin());
        a.oval(
            u,
            v,
            11.,
            8.,
            if i >= 14 {
                0xe5a46d
            } else if i % 5 < 2 {
                shade
            } else {
                fur
            },
        );
    }
}
