//! A sunlit painter's loggia and its tiny, whitewashed coastal town.
use super::{
    camera::{mix, World, HALF_H, HALF_W},
    paint::*,
    town,
};

pub(super) fn workshop(a: &mut Art, w: World) {
    let seed = mix(w.seed ^ 0x5ea51de);
    // Plaster extends beyond the largest parent window.
    a.grad(-181., -106., 1002., 572., 0xf6e6c6, 0xc98e6d);
    a.grad(103., -80., 435., 268., 0x9edee4, 0xf8e8c1);
    a.grad(103., 102., 435., 86., 0x4caebc, 0x9fded0);
    a.glow(420., 37., 96., 71., 0xfff3bd, 0.45);
    a.oval(420., 55., 14., 14., 0xffefc6);
    a.glow(420., 55., 49., 49., 0xfff7ce, 0.43);
    for i in 0..27 {
        let n = mix(seed ^ 0x184 ^ i);
        let y = 103. + (n % 64) as f32;
        let width = (y - 99.) * 0.4;
        let x = 420. + width * ((n >> 8) % 200) as f32 * 0.01 - width;
        a.tint(x - 6., y, 5. + ((n >> 16) % 12) as f32, 0.65, 0xffefbf, 0.6);
    }
    // Distant headland and tiny sails beyond the loggia.
    a.poly([(103., 122.), (168., 105.), (224., 114.), (265., 127.)], 0x91b6aa);
    a.poly([(103., 129.), (170., 112.), (219., 121.), (268., 133.)], 0xb1cbb8);
    for i in 0..95 {
        let n = mix(seed ^ i);
        let x = 108. + (n % 425) as f32;
        let y = 116. + ((n >> 15) % 70) as f32;
        a.tint(x, y, 2. + (n % 9) as f32, 0.45, 0xfff6d4, 0.55);
    }
    for (x, y, s) in [(239., 129., 1.), (465., 145., 0.7), (298., 115., 0.45)] {
        a.line((x, y), (x, y - 24. * s), 0.7 * s, 0x806e5b);
        a.tri((x + 1. * s, y - 22. * s), (x + 1. * s, y - 3. * s), (x + 12. * s, y - 3. * s), 0xfff7df);
        a.poly([(x - 9. * s, y), (x + 13. * s, y), (x + 9. * s, y + 3. * s), (x - 5. * s, y + 3. * s)], 0x8e6553);
    }
    // Stone arch, lintel and open shutters frame the bright sea.
    for (width, c) in [(25., 0xb99171), (17., 0xf4ddba), (3., 0xfff3d9)] {
        a.arch(321., 171., 217., 183., width, c);
    }
    for x in [91., 537.] {
        a.grad(x, 65., 20., 129., 0xfbe9c8, 0xc99d78);
        a.rect(x - 3., 185., 26., 7., 0xaa795d);
        a.rect(x - 5., 192., 30., 5., 0xf3d7ac);
    }
    for j in 0..12 {
        let y = 64. + j as f32 * 10.;
        a.tint(93., y, 16., 0.7, 0xa77962, 0.35);
        a.tint(539., y + 4., 16., 0.7, 0xa77962, 0.35);
    }
    // Linen curtains fall in generous folds at the sides.
    a.poly([(110., -30.), (155., -30.), (152., 110.), (132., 182.)], 0xfff5dc);
    a.poly([(528., -30.), (484., -30.), (488., 111.), (512., 182.)], 0xfff5dc);
    for j in 0..7 {
        let d = j as f32 * 6.;
        a.stroke((116. + d, -20.), (134. + d * 0.52, 174.), 1.2, 0xd3b69a, 0.48);
        a.stroke((523. - d, -20.), (510. - d * 0.52, 174.), 1.2, 0xd3b69a, 0.48);
    }
    a.line((125., 131.), (152., 135.), 2., 0xbd9276);
    a.line((488., 135.), (516., 131.), 2., 0xbd9276);
    // Balustrade behind the table.
    a.rect(111., 173., 420., 7., 0xc69b7a);
    a.rect(111., 171., 420., 3., 0xffeed0);
    for i in 0..25 {
        let x = 114. + i as f32 * 17.;
        a.rect(x, 180., 5., 15., 0xe9ceb0);
        a.oval(x + 2.5, 184., 3.5, 3., 0xf5dfc1);
    }
    // Far left easel and a small painting of the view.
    a.line((35., 215.), (71., 55.), 5., 0x9d6947);
    a.line((118., 215.), (79., 55.), 5., 0x9d6947);
    a.line((48., 163.), (108., 163.), 5., 0xb68051);
    a.rect(35., 69., 80., 68., 0x8b5a3d);
    a.rect(39., 73., 72., 60., 0xffe6bb);
    a.grad(42., 76., 66., 27., 0x99d9dd, 0xf5e5c4);
    a.grad(42., 103., 66., 27., 0x66b7bd, 0x297e95);
    a.poly([(42., 113.), (55., 103.), (71., 111.), (82., 107.)], 0xe9d2ac);
    a.tri((86., 105.), (86., 87.), (98., 105.), 0xfff5dc);
    for i in 0..22 {
        let n = mix(seed ^ 0x8a00 ^ i);
        a.tint(43. + (n % 64) as f32, 107. + ((n >> 9) % 21) as f32, 2. + (n % 6) as f32, 0.7, 0xfdf4d7, 0.7);
    }
    // A broad honey-coloured worktable, with linen and scattered tools.
    a.grad(-181., 197., 1002., 269., 0xe3bd8f, 0x9e684c);
    for i in 0..10 {
        let y = 200. + i as f32 * 31.;
        a.rect(-181., y, 1002., 1.4, 0xb47c59);
        a.tint(-181., y + 1.5, 1002., 0.7, 0xffe5b7, 0.6);
    }
    for i in 0..220 {
        let n = mix(seed ^ 0x4130 ^ i);
        a.tint(-100. + (n % 830) as f32, 201. + ((n >> 13) % 251) as f32, 4. + (n % 35) as f32, 0.45, 0x8d614c, 0.18);
    }
    a.poly([(13., 236.), (151., 221.), (187., 324.), (22., 341.)], 0xf4e7cd);
    for i in 0..9 {
        a.stroke((21., 243. + i as f32 * 10.), (162., 229. + i as f32 * 10.), 0.5, 0xcdb89e, 0.45);
    }
    // Painter's palette, paint dabs and brushes.
    a.shaded_oval(79., 279., 49., 28., 0xd8aa75, 0xa56e48);
    a.oval(104., 281., 8., 5., 0x8d624d);
    for (x, y, c) in [
        (48., 269., 0xf9e8ba),
        (58., 258., 0xe4b14e),
        (73., 254., 0xdc7055),
        (91., 258., 0x478f9c),
        (106., 267., 0x375d84),
        (57., 286., 0x6a8b61),
        (77., 292., 0xf2eee0),
    ] {
        a.oval(x, y, 5., 3., c);
        a.oval(x - 1., y - 1., 1.7, 0.8, 0xffefcf);
    }
    for j in 0..4 {
        let y = 310. + j as f32 * 5.;
        a.line((35., y), (118., y - 18.), 2.1, 0x7d4d37);
        a.line((110., y - 16.2), (120., y - 18.5), 2.7, 0xc99d64);
        a.line((120., y - 18.5), (126., y - 20.), 2., 0x4a6170);
    }
    // Pottery, lemons and bougainvillea at the right edge.
    a.ellipse(572., 258., 47., 9., 0x6a493c, 0.3);
    a.rect(556., 255., 28., 3., 0x86594f);
    a.poly([(535., 245.), (605., 245.), (585., 256.), (555., 256.)], 0xffedc9);
    a.line((544., 249.), (596., 249.), 1.8, 0x31798c);
    a.oval(570., 245., 35., 5., 0xfff6d4);
    a.oval(570., 244., 31., 3., 0x508996);
    for (x, y) in [(555., 240.), (573., 238.), (587., 241.)] {
        a.shaded_oval(x, y, 10., 6., 0xffdc5c, 0xe39c36);
        a.oval(x - 3., y - 2., 3., 1., 0xffe9a1);
        a.line((x + 7., y - 4.), (x + 12., y - 8.), 1., 0x5c7955);
        a.tri((x + 9., y - 6.), (x + 14., y - 13.), (x + 14., y - 8.), 0x598355);
    }
    a.grad(596., 147., 31., 54., 0xce8d6a, 0x9d5d49);
    a.oval(611., 147., 17., 4., 0xe6b291);
    for i in 0..75 {
        let n = mix(seed ^ 0xb07a ^ i);
        let x = 580. + (n % 61) as f32;
        let y = 82. + ((n >> 10) % 69) as f32;
        a.line((611., 151.), (x, y), 0.7, 0x7c7450);
        a.oval(x, y, 3.8, 2.1, if i % 3 == 0 { 0x6b966b } else { 0xb24e74 });
        a.oval(x - 1., y - 1., 1.4, 1., if i % 3 == 0 { 0x9dbc83 } else { 0xea91a3 });
    }
    town::keepsake(a, 128., 218., 10., w.id.wrapping_sub(1));
    // Painted relief base, with layered wooden edging and turquoise coves.
    a.ellipse(335., 279., 192., 20., 0x755746, 0.25);
    a.rect(151., 267., 370., 14., 0x9b694c);
    a.rect(151., 267., 370., 3., 0xe2bc87);
    a.rect(151., 276., 370., 2., 0x6d4c3b);
    a.poly([(211., 183.), (458., 183.), (521., 267.), (151., 267.)], 0xe8cda5);
    a.poly([(214., 187.), (455., 187.), (516., 264.), (156., 264.)], 0x57b8b8);
    a.poly([(219., 190.), (452., 190.), (477., 218.), (194., 218.)], 0xd5c4a0);
    a.poly([(208., 210.), (290., 201.), (326., 228.), (292., 246.)], 0xe7d2a9);
    a.poly([(401., 205.), (458., 202.), (483., 233.), (447., 244.)], 0xe8d4af);
    a.poly([(329., 182.), (411., 182.), (429., 208.), (318., 208.)], 0xdac6a0);
    for i in 0..120 {
        let n = mix(seed ^ 0xc0fe ^ i);
        let y = 226. + ((n >> 12) % 37) as f32;
        let x = 161. + (264. - y) * 0.74 + (n % 288) as f32;
        a.tint(x, y, 1.5 + (n % 6) as f32, 0.4, 0xf7f8dd, 0.62);
    }
    // Stacked chalk cliffs and terraces form a miniature island.
    for j in 0..6 {
        let y = 210. + j as f32 * 5.;
        a.poly(
            [(218. - j as f32 * 4., y), (446. + j as f32 * 3., y), (450. + j as f32 * 3., y + 4.), (214. - j as f32 * 4., y + 4.)],
            if j % 2 == 0 { 0xe8d5b7 } else { 0xc9ae8e },
        );
        for i in 0..24 {
            let x = 220. + i as f32 * 9.5;
            a.tint(x + (j % 2) as f32 * 4., y + 1., 5., 0.45, 0x9c927e, 0.38);
        }
    }
    for i in 0..18 {
        let n = mix(seed ^ 0x1111 ^ i);
        let x = 220. + i as f32 * 13.;
        if (x - w.x).abs() < 32. {
            continue;
        }
        let y = 208. - ((n >> 9) % 13) as f32;
        house(a, x, y, 10. + (n % 5) as f32, 15. + ((n >> 5) % 14) as f32, n);
    }
    // Lighthouse on the western headland.
    a.ellipse(222., 208., 10., 2., 0x855b49, 0.31);
    a.poly([(217., 208.), (224., 208.), (222., 176.), (219., 176.)], 0xfff1d8);
    a.rect(218.5, 181., 4., 2., 0xd95842);
    a.rect(218., 191., 5., 3., 0xd95842);
    a.line((216., 178.), (226., 178.), 1.4, 0x374555);
    a.rect(218., 175., 6., 3., 0x596f78);
    a.dome(221., 175., 4., 4., 0xe28169, 0xb65d51);
    a.oval(221., 176., 1.4, 1.3, 0xffdb71);
    a.rect(219., 184., 2., 3., 0x437987);
    for (x, y) in [(239., 209.), (244., 211.), (318., 205.), (328., 205.), (416., 208.), (428., 207.), (451., 215.)] {
        let h = 11. + x % 8.;
        a.ellipse(x + 3., y, 6., 1.5, 0x684d40, 0.34);
        a.line((x, y), (x, y - 6.), 1.5, 0x8c644b);
        a.shaded_oval(x, y - h * 0.56, 3.2, h * 0.49, 0x759466, 0x2d6758);
        a.ellipse(x - 1., y - h * 0.71, 0.8, h * 0.17, 0xb3ba76, 0.58);
    }
    // Two jetties and striped mooring posts.
    for (x, y) in [(259., 248.), (413., 252.)] {
        a.poly([(x - 4., 232.), (x + 4., 232.), (x + 5., y), (x - 5., y)], 0x8b634b);
        for i in 0..8 {
            a.rect(x - 4.9, 233. + i as f32 * (y - 232.) / 8., 9.8, 1.6, 0xc49b70);
        }
        for u in [x - 5., x + 5.] {
            a.rect(u - 0.8, y - 5., 1.6, 7., 0x693b35);
            a.rect(u - 0.8, y - 4., 1.6, 1.2, 0xfffcde);
            a.oval(u, y - 5., 0.9, 0.5, 0xfab267);
        }
    }
    // Local animation is drawn before the destination and never over its glass.
    a.motion(Moving::Local);
    // The destination is a sun-warmed keeper's house with an open loggia.
    let x = w.x;
    let y = w.y;
    a.ellipse(x, y + 36., 33., 4., 0x876f60, 0.3);
    a.poly([(x + 27., y - 27.), (x + 34., y - 32.), (x + 34., y + 31.), (x + 27., y + 36.)], 0xc2977f);
    a.poly([(x - 27., y - 27.), (x - 22., y - 32.), (x + 30., y - 32.), (x + 27., y - 27.)], 0xc98f77);
    for i in 0..21 {
        let u = x - 28. + i as f32 * 2.7;
        a.line((u, y - 29.), (u + 4., y - 32.5), 1.9, 0xc3694d);
        a.line((u - 0.55, y - 29.), (u + 3.45, y - 32.5), 0.49, 0xffc299);
        a.oval(u, y - 29., 1.2, 0.87, 0x9a5945);
    }
    a.grad(x - 27., y - 27., 54., 63., 0xfff1da, 0xe5c9a9);
    a.rect(x - 29., y - 29., 58., 3., 0xfaf0d9);
    a.rect(x - 25., y - 25., 50., 2., 0xdabda0);
    a.rect(x - 27., y - 26., 54., 0.65, 0xa57562);
    for i in 0..15 {
        let u = x - 25.2 + i as f32 * 3.6;
        a.rect(u - 1., y - 25.8, 2.1, 2.7, 0xcbaa88);
        a.rect(u - 1.2, y - 26., 1.8, 2.2, 0xffe9c8);
    }
    for j in 0..5 {
        let yy = y - 20. + j as f32 * 10.;
        a.tint(x - 26., yy, 52., 0.35, 0xcba98f, 0.35);
    }
    // Recessed arched loggia surrounds the next room's glass.
    a.dome(x, y - 5.7, 12.7, 11.4, 0x233d52, 0x678e90);
    a.rect(x - 12.7, y - 5.7, 25.4, 14., 0x805945);
    // Fanlight with a brass sun and a blue tiled archivolt.
    for j in 1..12 {
        let angle = j as f32 * std::f32::consts::PI / 12.;
        let (s, c) = angle.sin_cos();
        a.line((x, y - HALF_H), (x + 12. * c, y - HALF_H - 10.9 * s), 0.24, 0xf9d09b);
    }
    a.arch(x, y - HALF_H, 6.6, 5.9, 0.35, 0xf9d09b);
    a.dome(x, y - HALF_H, 3.8, 3.6, 0xffea9c, 0xd78943);
    a.arch(x, y - HALF_H, 13.2, 11.9, 1.7, 0x388798);
    for j in 0..25 {
        let angle = (j as f32 + 0.5) * std::f32::consts::PI / 25.;
        let (s, c) = angle.sin_cos();
        a.oval(x + 13.5 * c, y - HALF_H - 12.2 * s, 0.31, 0.31, 0xffedbe);
    }
    a.arch(x, y - 5.7, 12.3, 11., 1.6, 0xfff5df);
    a.rect(x - 13.6, y - 5.7, 1.5, 14., 0xfff5df);
    a.rect(x + 12.1, y - 5.7, 1.5, 14., 0xfff5df);
    a.rect(x - 15., y + 7.7, 30., 1.8, 0xc69b78);
    a.rect(x - 15.5, y + 9.5, 31., 1.2, 0xfff0d7);
    a.rect(x - 11., y - 6.1, 22., 0.4, 0xfed491);
    a.rect(x - 11., y + 5.9, 22., 0.4, 0xfed491);
    for side in [-1., 1.] {
        a.rect(x + 10.75 * side - 0.2, y - HALF_H, 0.4, 12., 0xfed491);
    }
    a.dome(x, y + 20., 6.4, 6.4, 0xac8068, 0xb0856b);
    a.dome(x, y + 20., 5.6, 5.6, 0x1d5262, 0x398192);
    a.grad(x - 5.6, y + 20., 11.2, 15., 0x387e91, 0x255e70);
    for j in -3..=3 {
        a.rect(x + j as f32 * 1.6, y + 20., 0.15, 15., 0x185365);
    }
    for j in 0..7 {
        let b = 7. + j as f32 * 0.8;
        a.rect(x - b, y + 34. + j as f32 * 2., 2. * b, 2.1, 0xc79f7f);
        a.rect(x - b, y + 34. + j as f32 * 2., 2. * b, 0.85, 0xffecd4);
    }
    for side in [-1., 1.] {
        let u = x + side * 19.;
        a.rect(u - 3.1, y - 15., 6.2, 10., 0xb98d72);
        a.rect(u - 2.5, y - 14.4, 5., 8.7, 0x5597a1);
        a.line((u, y - 14.), (u, y - 6.), 0.45, 0xf5e6cf);
        a.line((u - 2.4, y - 10.), (u + 2.4, y - 10.), 0.45, 0xf5e6cf);
        a.rect(u - 3.6, y - 5.3, 7.2, 0.8, 0xfdf1d9);
        a.oval(x + side * 1.15, y + 27., 0.56, 0.56, 0xf7cb74);
        for dir in [-1., 1.] {
            let l = u + 4.4 * dir;
            a.rect(l - 1.2, y - 15., 2.4, 9.7, 0x297487);
            for j in 0..10 {
                a.rect(l - 0.93, y - 14.6 + j as f32 * 0.9, 1.86, 0.39, 0x76b7bb);
            }
        }
        a.rect(u - 3., y + 15., 6., 11., 0x6b8f91);
        a.rect(u - 2.5, y + 15.5, 5., 10., 0x86aa9e);
        a.line((u, y + 16.), (u, y + 25.), 0.4, 0xe8dfc7);
        for (v, base) in [(u, y - 4.), (u, y + 26.), (x + 11. * side, y + 7.)] {
            a.ellipse(v + 0.6, base + 2., 3.7, 0.6, 0x9e6348, 0.37);
            a.poly([(v - 2.6, base), (v + 2.6, base), (v + 2., base + 2.3), (v - 2., base + 2.3)], 0xb96c4b);
            a.rect(v - 2.85, base - 0.28, 5.7, 0.8, 0xe58a62);
            for j in 0..20 {
                let n = mix(seed ^ v.to_bits() as u64 ^ base.to_bits() as u64 ^ j);
                let t = v - 3. + (n % 600) as f32 * 0.01;
                let z = base + 0.4 - ((n >> 18) % 305) as f32 * 0.01;
                let c = [0x336755, 0x729857, 0x598954, 0x9c3365, 0xd74777, 0xff89a4][(j / 4 + j % 2) as usize];
                a.oval(t, z, 0.74, 0.55, c);
                if j >= 12 {
                    a.oval(t - 0.19, z - 0.12, 0.18, 0.15, 0xffdb9c);
                }
            }
        }
    }
    for i in 0..30 {
        let n = mix(seed ^ 0xfaca ^ i);
        let u = x - 25. + (n % 50) as f32;
        let v = y + 28. + ((n >> 8) % 6) as f32;
        a.tint(u, v, 1.5, 0.35, 0xa77b68, 0.5);
    }
    town::keepsake(a, x, y - 23., 3.2, w.id);
    // This is the sole portal, intentionally the final paint in the scene.
    a.rect(w.x - HALF_W, w.y - HALF_H, 20., 11.4, LIGHT);
    a.interior();
    a.motion(Moving::Glass);
}

fn house(a: &mut Art, x: f32, y: f32, b: f32, h: f32, n: u64) {
    let wall = [0xfff2dc, 0xf5d7c6, 0xeed6ba, 0xe4e9dc][n as usize % 4];
    a.poly([(x, y - h), (x + b, y - h), (x + b + 3., y - h - 2.), (x + 3., y - h - 2.)], 0xf9edda);
    a.rect(x, y - h, b, h, wall);
    a.poly([(x + b, y - h), (x + b + 3., y - h - 2.), (x + b + 3., y - 2.), (x + b, y)], 0xc9b3a0);
    a.rect(x - 0.5, y - h - 1., b + 1., 1.4, 0xfdf3df);
    if n % 4 == 0 {
        a.dome(x + b * 0.5, y - h, b * 0.4, 5., 0x6ab5c5, 0x2c849d);
    }
    for j in 0..2 {
        let u = x + 2. + j as f32 * (b - 5.).max(2.);
        a.rect(u, y - h + 4., 2., 3., 0x488b9e);
        a.rect(u - 0.5, y - h + 7., 3., 0.5, 0xfff5df);
    }
    a.rect(x + b * 0.45, y - 5., 2.5, 5., 0x8eaa9f);
}

pub(super) fn motion(a: &mut Art, w: World, time: f64) {
    let t = time as f32;
    for (x, y, c) in [(245., 251., 0xcd583e), (281., 253., 0x276988), (397., 248., 0x315487), (431., 249., 0xda7044)] {
        let phase = t * 0.93 + x;
        let x = x + phase.sin() * 1.8;
        let y = y + (phase * 1.4).cos() * 0.72;
        a.ellipse(x + 1., y + 1.6, 10., 1.4, 0x244e5e, 0.45);
        a.poly([(x - 9., y - 2.), (x + 9., y - 2.), (x + 5.6, y + 1.), (x - 6., y + 1.)], c);
        a.line((x - 9., y - 2.), (x + 9., y - 2.), 0.9, 0xfffbdf);
        a.line((x, y - 2.), (x, y - 16.), 0.55, 0x655151);
        a.tri((x + 0.6, y - 15.), (x + 0.6, y - 3.), (x + 7., y - 3.), 0xffefd7);
        a.tri((x - 0.5, y - 12.), (x - 0.5, y - 3.6), (x - 5., y - 3.6), 0xf3cb90);
    }
    for i in 0..18 {
        let n = mix(w.seed ^ i as u64 ^ 0x5aa);
        let x = 164. + (n % 343) as f32;
        let y = 230. + ((n >> 12) % 32) as f32;
        let alpha = 0.25 + 0.35 * (0.5 + 0.5 * (t * 0.7 + i as f32).sin());
        a.tint(x, y, 2. + (n % 5) as f32, 0.45, 0xfff9df, alpha);
    }
    let x = 276. + (t * 2.).sin() * 13.;
    let y = 112. + (t * 0.6).sin() * 2.;
    a.line((x - 3., y - 1.), (x, y), 0.55, 0xfaf8e8);
    a.line((x, y), (x + 3., y - 1.), 0.55, 0xfaf8e8);
}
