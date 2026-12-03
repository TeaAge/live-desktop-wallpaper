//! Fur colours and patterns: tabby stripes, tuxedo white, calico patches, Siamese points.
//!
//! Patterns are evaluated in coordinates fixed to the body (along the spine, around the
//! body, along each leg), so stripes and patches move with the cat instead of sliding over
//! it.

use crate::math::*;

pub type Rgb = [f32; 3];

/// Which part of the body a point of fur belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Region {
    Body,
    Head,
    FrontLeg,
    HindLeg,
    Tail,
    Ear,
}

/// Where a pixel of fur sits on the body.
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub region: Region,
    /// Body: cm along the spine from the hips (0) to the neck (~44); tail: cm from the base
    /// (0) to the tip (negative); legs: cm from the paw (0) upwards.
    pub u: f32,
    /// Around the body: -1 belly/inside .. 1 back/outside.
    pub v: f32,
    /// Head: point on the head in head coordinates (x forward, y up, z right), in cm.
    pub head: V3,
    /// Position in pixels (for fine noise).
    pub px: V2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pattern {
    Solid,
    /// Mackerel tabby: thin stripes, rings on legs and tail, an "M" on the forehead.
    Tabby,
    /// Black and white: white chest, belly, paws and muzzle.
    Tuxedo,
    /// White with patches of orange and black.
    Calico,
    /// Pale body, dark face, ears, legs and tail.
    Points,
    /// Tabby with white chest, belly, paws.
    TabbyWhite,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Coat {
    pub name_de: &'static str,
    pub name_en: &'static str,
    pub pattern: Pattern,
    /// Main colour.
    pub base: Rgb,
    /// Stripes, patches or points.
    pub mark: Rgb,
    /// Second patch colour (calico) or belly tint.
    pub third: Rgb,
    pub white: Rgb,
    pub eye: Rgb,
    pub nose: Rgb,
    /// Inner ear and tongue.
    pub pink: Rgb,
    /// How strongly the fur shines (black fur shows more sheen).
    pub sheen: f32,
}

const fn rgb(r: u8, g: u8, b: u8) -> Rgb {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0]
}

pub const COATS: [Coat; 9] = [
    Coat {
        name_de: "Getigert (braun)",
        name_en: "Tabby (brown)",
        pattern: Pattern::Tabby,
        base: rgb(150, 122, 88),
        mark: rgb(52, 40, 30),
        third: rgb(214, 196, 164),
        white: rgb(238, 232, 220),
        eye: rgb(150, 178, 60),
        nose: rgb(190, 110, 100),
        pink: rgb(226, 150, 150),
        sheen: 0.25,
    },
    Coat {
        name_de: "Getigert (grau)",
        name_en: "Tabby (grey)",
        pattern: Pattern::Tabby,
        base: rgb(150, 150, 146),
        mark: rgb(48, 48, 50),
        third: rgb(212, 208, 200),
        white: rgb(240, 238, 232),
        eye: rgb(190, 168, 60),
        nose: rgb(170, 110, 112),
        pink: rgb(226, 156, 160),
        sheen: 0.25,
    },
    Coat {
        name_de: "Rot getigert",
        name_en: "Ginger tabby",
        pattern: Pattern::Tabby,
        base: rgb(226, 146, 68),
        mark: rgb(170, 84, 30),
        third: rgb(244, 200, 140),
        white: rgb(250, 240, 222),
        eye: rgb(200, 150, 40),
        nose: rgb(220, 130, 120),
        pink: rgb(240, 160, 156),
        sheen: 0.3,
    },
    Coat {
        name_de: "Schwarz",
        name_en: "Black",
        pattern: Pattern::Solid,
        base: rgb(28, 26, 28),
        mark: rgb(20, 18, 20),
        third: rgb(40, 36, 38),
        white: rgb(235, 232, 226),
        eye: rgb(214, 170, 40),
        nose: rgb(36, 32, 34),
        pink: rgb(150, 96, 104),
        sheen: 0.6,
    },
    Coat {
        name_de: "Smoking (schwarz-weiß)",
        name_en: "Tuxedo",
        pattern: Pattern::Tuxedo,
        base: rgb(30, 28, 30),
        mark: rgb(22, 20, 22),
        third: rgb(40, 38, 40),
        white: rgb(242, 240, 236),
        eye: rgb(140, 184, 70),
        nose: rgb(220, 140, 150),
        pink: rgb(226, 150, 158),
        sheen: 0.55,
    },
    Coat {
        name_de: "Glückskatze",
        name_en: "Calico",
        pattern: Pattern::Calico,
        base: rgb(244, 240, 232),
        mark: rgb(212, 128, 56),
        third: rgb(46, 40, 38),
        white: rgb(246, 242, 236),
        eye: rgb(176, 150, 50),
        nose: rgb(222, 140, 138),
        pink: rgb(236, 160, 160),
        sheen: 0.25,
    },
    Coat {
        name_de: "Siam",
        name_en: "Siamese",
        pattern: Pattern::Points,
        base: rgb(236, 222, 196),
        mark: rgb(72, 54, 44),
        third: rgb(210, 190, 160),
        white: rgb(248, 242, 230),
        eye: rgb(90, 150, 230),
        nose: rgb(70, 52, 48),
        pink: rgb(190, 140, 130),
        sheen: 0.3,
    },
    Coat {
        name_de: "Grau (Kartäuser)",
        name_en: "Grey (blue)",
        pattern: Pattern::Solid,
        base: rgb(124, 130, 140),
        mark: rgb(110, 116, 126),
        third: rgb(140, 146, 156),
        white: rgb(230, 232, 236),
        eye: rgb(210, 150, 40),
        nose: rgb(96, 100, 112),
        pink: rgb(196, 150, 160),
        sheen: 0.4,
    },
    Coat {
        name_de: "Getigert mit Weiß",
        name_en: "Tabby and white",
        pattern: Pattern::TabbyWhite,
        base: rgb(156, 132, 100),
        mark: rgb(58, 46, 34),
        third: rgb(214, 198, 168),
        white: rgb(244, 240, 232),
        eye: rgb(130, 170, 70),
        nose: rgb(214, 132, 128),
        pink: rgb(232, 156, 156),
        sheen: 0.25,
    },
];

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = clamp01(t);
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

impl Coat {
    pub fn by_index(i: usize) -> &'static Coat {
        &COATS[i.min(COATS.len() - 1)]
    }

    /// How much white fur covers this spot (tuxedo, calico and tabby-white masks).
    fn white_amount(&self, s: &Spot, wiggle: f32) -> f32 {
        let socks = |u: f32, h: f32| smoothstep(h + 1.0, h - 1.0, u + wiggle * 1.5);
        match self.pattern {
            Pattern::Tuxedo | Pattern::TabbyWhite | Pattern::Calico => {
                let amount = match self.pattern {
                    Pattern::Calico => 1.25,
                    Pattern::Tuxedo => 1.0,
                    _ => 0.85,
                };
                match s.region {
                    Region::Body => {
                        // Belly and chest; the chest bib reaches higher at the front.
                        let front = smoothstep(26.0, 38.0, s.u);
                        let line = -0.15 + 0.5 * front + 0.25 * (amount - 1.0);
                        smoothstep(line + 0.12, line - 0.12, s.v + wiggle * 0.25)
                    }
                    Region::FrontLeg => socks(s.u, 5.0 * amount + 2.0),
                    Region::HindLeg => socks(s.u, 6.0 * amount + 1.0),
                    Region::Head => {
                        // Muzzle, chin and a blaze up the nose.
                        let h = s.head;
                        let muzzle = smoothstep(2.6, 4.2, h.x + wiggle * 0.4) * smoothstep(1.2, -0.6, h.y);
                        let chin = smoothstep(-0.8, -2.4, h.y) * smoothstep(0.0, 2.0, h.x);
                        let blaze = if self.pattern == Pattern::Tuxedo { smoothstep(1.6, 0.4, h.z.abs()) * smoothstep(3.0, 4.6, h.x) } else { 0.0 };
                        (muzzle + chin + blaze).min(1.0) * amount.min(1.0)
                    }
                    Region::Tail => {
                        if self.pattern == Pattern::Calico {
                            0.0
                        } else {
                            0.0
                        }
                    }
                    Region::Ear => 0.0,
                }
            }
            _ => 0.0,
        }
    }

    /// The fur colour at a spot (before lighting).
    pub fn color(&self, s: &Spot, seed: u32) -> Rgb {
        let wiggle = noise2(s.u * 0.25 + 3.0, s.v * 1.7, seed ^ 0x77);
        let mut c = self.base;
        // Lighter underside, darker back.
        match s.region {
            Region::Body | Region::Tail => {
                c = mix(c, self.third, smoothstep(-0.2, -0.9, s.v) * 0.75);
                c = mix(c, self.mark, smoothstep(0.55, 1.0, s.v) * 0.35);
            }
            Region::FrontLeg | Region::HindLeg => {
                c = mix(c, self.third, smoothstep(0.2, -0.9, s.v) * 0.35);
            }
            _ => {}
        }
        match self.pattern {
            Pattern::Tabby | Pattern::TabbyWhite => {
                let stripe = match s.region {
                    // Vertical stripes along the flanks, a dark line along the spine.
                    Region::Body => {
                        // Narrow, slightly broken mackerel stripes running down the flank.
                        let wave = (s.u * 1.55 + wiggle * 1.8 + s.v * 0.9).sin();
                        let broken = smoothstep(-0.55, 0.1, noise2(s.u * 0.45, s.v * 2.5, seed ^ 0xB1));
                        let flank = smoothstep(-0.8, -0.3, s.v);
                        let st = smoothstep(0.5, 0.86, wave) * flank * (0.55 + 0.45 * broken);
                        let spine = smoothstep(0.7, 0.95, s.v) * 0.8;
                        st.max(spine)
                    }
                    Region::Tail => smoothstep(0.35, 0.8, (s.u * 1.25 + wiggle).sin()).max(smoothstep(-25.0, -27.5, s.u)),
                    Region::FrontLeg | Region::HindLeg => smoothstep(0.5, 0.9, (s.u * 1.5 + wiggle * 0.8).sin()) * smoothstep(-0.9, 0.0, s.v) * smoothstep(2.0, 6.0, s.u) * 0.8,
                    Region::Head => {
                        // The "M" on the forehead and lines on the cheeks.
                        let h = s.head;
                        let forehead = smoothstep(1.0, 3.0, h.y) * smoothstep(3.5, 1.0, h.x);
                        let lines = smoothstep(0.3, 0.85, (h.z * 2.6 + wiggle * 0.5).sin().abs() * 1.0) * forehead;
                        let cheek = smoothstep(0.2, 0.8, ((h.y + h.x * 0.4) * 2.2 + wiggle).sin()) * smoothstep(1.6, 3.2, h.z.abs()) * smoothstep(2.0, -0.5, h.y);
                        lines.max(cheek * 0.8)
                    }
                    Region::Ear => 0.4,
                };
                c = mix(c, self.mark, stripe * 0.72);
            }
            Pattern::Calico => {
                let p = noise2(s.u * 0.09 + s.v * 0.6 + if s.region == Region::Head { 40.0 } else { 0.0 }, s.v * 0.8 + s.u * 0.02, seed ^ 0x99)
                    + 0.35 * noise2(s.u * 0.3, s.v * 2.0, seed ^ 0x33);
                let q = noise2(s.u * 0.13 + 11.0, s.v * 1.1 + 5.0, seed ^ 0x123);
                let patch = smoothstep(-0.05, 0.12, p);
                let black = smoothstep(0.1, 0.25, q) * patch;
                c = mix(c, self.mark, patch);
                c = mix(c, self.third, black);
            }
            Pattern::Points => {
                let point = match s.region {
                    Region::Ear => 1.0,
                    Region::Tail => smoothstep(-2.0, -10.0, s.u),
                    Region::FrontLeg | Region::HindLeg => smoothstep(16.0, 6.0, s.u),
                    Region::Head => {
                        let h = s.head;
                        smoothstep(1.5, 4.0, h.x + 0.7 * (1.0 - h.y.abs() * 0.3)) * smoothstep(3.6, 1.0, h.y.abs() + h.z.abs() * 0.4)
                    }
                    Region::Body => smoothstep(0.7, 1.0, s.v) * 0.15,
                };
                c = mix(c, self.mark, point);
            }
            Pattern::Solid | Pattern::Tuxedo => {}
        }
        let w = self.white_amount(s, wiggle);
        if w > 0.0 {
            c = mix(c, self.white, w);
        }
        c
    }
}

/// The coat's pattern sampled once on a grid in body coordinates, plus tileable noise, so a
/// frame only does table look-ups.
pub struct FurTable {
    pub coat: Coat,
    pub seed: u32,
    /// Body (u ≥ 0) and tail (u < 0): `TRUNK_U` × `V_N`.
    trunk: Vec<Rgb>,
    front: Vec<Rgb>,
    hind: Vec<Rgb>,
    ear: Rgb,
    noise: Vec<f32>,
    tuft: Vec<f32>,
}

const U_STEP: f32 = 0.25;
const TRUNK_U0: f32 = -34.0;
const TRUNK_U: usize = 352;
const LEG_U: usize = 112;
const V_N: usize = 33;
const NOISE_N: usize = 64;
const TUFT_N: usize = 256;

impl FurTable {
    pub fn new(coat: &Coat, seed: u32) -> FurTable {
        let grid = |region: Region, u0: f32, nu: usize| -> Vec<Rgb> {
            let mut out = Vec::with_capacity(nu * V_N);
            for j in 0..V_N {
                let v = -1.0 + 2.0 * j as f32 / (V_N - 1) as f32;
                for i in 0..nu {
                    let u = u0 + i as f32 * U_STEP;
                    let region = if region == Region::Body && u < 0.0 { Region::Tail } else { region };
                    out.push(coat.color(&Spot { region, u, v, head: V3::default(), px: V2::default() }, seed));
                }
            }
            out
        };
        let trunk = grid(Region::Body, TRUNK_U0, TRUNK_U);
        let front = grid(Region::FrontLeg, 0.0, LEG_U);
        let hind = grid(Region::HindLeg, 0.0, LEG_U);
        let ear = coat.color(&Spot { region: Region::Ear, u: 0.0, v: 0.0, head: V3::default(), px: V2::default() }, seed);
        // Tileable noise: value noise on a wrapping 8×8 lattice, two octaves.
        let mut noise = vec![0.0; NOISE_N * NOISE_N];
        for y in 0..NOISE_N {
            for x in 0..NOISE_N {
                let f = |scale: usize, oct: u32| -> f32 {
                    let cell = NOISE_N / scale;
                    let (gx, gy) = (x / cell, y / cell);
                    let (fx, fy) = ((x % cell) as f32 / cell as f32, (y % cell) as f32 / cell as f32);
                    let h = |ix: usize, iy: usize| hash2((ix % scale) as i32, (iy % scale) as i32, seed ^ 0x5A5A ^ oct);
                    let (ux, uy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
                    let a = h(gx, gy) + (h(gx + 1, gy) - h(gx, gy)) * ux;
                    let b = h(gx, gy + 1) + (h(gx + 1, gy + 1) - h(gx, gy + 1)) * ux;
                    a + (b - a) * uy
                };
                noise[y * NOISE_N + x] = f(8, 1) * 0.65 + f(16, 2) * 0.35;
            }
        }
        let tuft = (0..TUFT_N)
            .map(|i| {
                let t = i as f32 / TUFT_N as f32;
                // Periodic: blend the noise with a shifted copy.
                let a = noise1(t * 64.0, seed ^ 0x2F) * 0.7 + noise1(t * 160.0, seed ^ 0x3A) * 0.3;
                let b = noise1((t - 1.0) * 64.0, seed ^ 0x2F) * 0.7 + noise1((t - 1.0) * 160.0, seed ^ 0x3A) * 0.3;
                a * (1.0 - t) + b * t
            })
            .collect();
        FurTable { coat: *coat, seed, trunk, front, hind, ear, noise, tuft }
    }

    fn lookup(table: &[Rgb], nu: usize, u0: f32, u: f32, v: f32) -> Rgb {
        let fu = ((u - u0) / U_STEP).clamp(0.0, (nu - 1) as f32 - 0.001);
        let fv = ((v + 1.0) * 0.5 * (V_N - 1) as f32).clamp(0.0, (V_N - 1) as f32 - 0.001);
        let (iu, iv) = (fu as usize, fv as usize);
        let (tu, tv) = (fu - iu as f32, fv - iv as f32);
        let at = |i: usize, j: usize| table[j * nu + i];
        let (a, b, c, d) = (at(iu, iv), at(iu + 1, iv), at(iu, iv + 1), at(iu + 1, iv + 1));
        let mut out = [0.0; 3];
        for k in 0..3 {
            let ab = a[k] + (b[k] - a[k]) * tu;
            let cd = c[k] + (d[k] - c[k]) * tu;
            out[k] = ab + (cd - ab) * tv;
        }
        out
    }

    /// Fur colour (head spots are computed directly, the face is small).
    pub fn color(&self, s: &Spot) -> Rgb {
        match s.region {
            Region::Body | Region::Tail => Self::lookup(&self.trunk, TRUNK_U, TRUNK_U0, if s.region == Region::Tail { s.u.min(-0.01) } else { s.u.max(0.0) }, s.v),
            Region::FrontLeg => Self::lookup(&self.front, LEG_U, 0.0, s.u, s.v),
            Region::HindLeg => Self::lookup(&self.hind, LEG_U, 0.0, s.u, s.v),
            Region::Ear => self.ear,
            Region::Head => self.coat.color(s, self.seed),
        }
    }

    /// Tileable 2D noise, -1..1, period 64.
    #[inline]
    pub fn noise(&self, x: f32, y: f32) -> f32 {
        let (fx, fy) = (x.rem_euclid(NOISE_N as f32), y.rem_euclid(NOISE_N as f32));
        let (ix, iy) = (fx as usize % NOISE_N, fy as usize % NOISE_N);
        let (tx, ty) = (fx - fx.floor(), fy - fy.floor());
        let at = |i: usize, j: usize| self.noise[(j % NOISE_N) * NOISE_N + (i % NOISE_N)];
        let a = at(ix, iy) + (at(ix + 1, iy) - at(ix, iy)) * tx;
        let b = at(ix, iy + 1) + (at(ix + 1, iy + 1) - at(ix, iy + 1)) * tx;
        a + (b - a) * ty
    }

    /// Periodic 1D noise for fur tufts, -1..1, period 256.
    #[inline]
    pub fn tuft(&self, x: f32) -> f32 {
        let f = x.rem_euclid(TUFT_N as f32);
        let i = f as usize % TUFT_N;
        let t = f - f.floor();
        let a = self.tuft[i];
        let b = self.tuft[(i + 1) % TUFT_N];
        a + (b - a) * t
    }
}
