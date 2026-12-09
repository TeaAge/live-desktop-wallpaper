//! Visual styles as plain data, so every frontend draws the same picture.
//!
//! A frontend implements each *feature* once (glow passes, swept wedges, chords, ripples,
//! stars, grids, scanlines, symmetry, point shapes); a style only chooses parameters.
//! Sizes are fractions of `min(width, height)`; colors are linear 0..1 RGBA.
//!
//! When `hue_range > 0`, the elements selected by `hue_targets` ignore their RGB and use
//! `hsl(hue, saturation, lightness)` with their own alpha. The hue follows the orientation of
//! the element (line, wedge, chord) or the note (ripple):
//! `hue = hue_base + hue_range * (0.5 - 0.5 * cos(2 * angle))`, which is continuous in the line's
//! orientation (period π).

use std::fmt::Write;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    pub const NONE: Rgba = Rgba::new(0.0, 0.0, 0.0, 0.0);

    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    /// From `0xRRGGBB` and an alpha.
    pub const fn hex(rgb: u32, a: f32) -> Self {
        Self::new(
            ((rgb >> 16) & 0xFF) as f32 / 255.0,
            ((rgb >> 8) & 0xFF) as f32 / 255.0,
            (rgb & 0xFF) as f32 / 255.0,
            a,
        )
    }
}

/// How the dynamic layers (wedges, chords, ripples, line, flashes) are composited.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blend {
    Additive,
    Normal,
    /// For light backgrounds (ink on paper).
    Multiply,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointShape {
    Dot,
    /// Dot with four diffraction spikes.
    Star,
    Cross,
    Ring,
    Square,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grid {
    None,
    /// Uniform square grid, `grid_spacing` apart.
    Square,
    /// Oscilloscope graticule: 10 x 8 divisions with minor ticks on the axes.
    Graticule,
    /// Perspective floor below a horizon (synthwave).
    Floor,
}

/// Bits for [`Style::hue_targets`].
pub mod hue {
    pub const LINE: u32 = 1;
    pub const GLOW: u32 = 2;
    pub const SWEEP: u32 = 4;
    pub const CHORDS: u32 = 8;
    pub const RIPPLES: u32 = 16;
    pub const ALL: u32 = 31;
}

#[derive(Clone, Debug, PartialEq)]
pub struct Style {
    pub name: &'static str,
    pub description: &'static str,
    pub experimental: bool,

    // background (static; frontends can pre-render it)
    /// Top of a vertical gradient.
    pub background: Rgba,
    /// Bottom of the gradient.
    pub background2: Rgba,
    /// Darkening towards the edges, 0..1.
    pub vignette: f32,
    /// Twinkling background stars per 1920x1080 area.
    pub stars: u32,
    pub grid: Grid,
    pub grid_color: Rgba,
    pub grid_spacing: f32,
    /// Alpha of horizontal CRT scanlines, 0 = off.
    pub scanlines: f32,
    /// Strength of a static paper texture (fine grain, cloudy formation, a few fibres), 0..1,
    /// 0 = off. Meant for light backgrounds.
    pub paper: f32,

    // color cycling
    pub hue_targets: u32,
    pub hue_base: f32,
    pub hue_range: f32,
    pub saturation: f32,
    pub lightness: f32,

    pub blend: Blend,

    // the line
    pub line: Rgba,
    pub line_width: f32,
    pub glow: Rgba,
    /// Width of the widest glow stroke.
    pub glow_width: f32,
    /// Number of glow strokes, each narrower than the previous one. 0 = no glow.
    pub glow_passes: u32,

    // swept-wedge trail (alpha 0 = off); wedge alpha = sweep.a * (1 - age / trail)^trail_power
    pub sweep: Rgba,
    pub trail_power: f32,

    // segment from the old to the new pivot at each pivot change (alpha 0 = off)
    pub chords: Rgba,
    pub chord_seconds: f32,
    pub chord_width: f32,
    /// Draw the whole line through both pivots instead of the segment.
    pub chord_extend: bool,

    // expanding ring at each new pivot (alpha 0 = off)
    pub ripples: Rgba,
    pub ripple_seconds: f32,
    pub ripple_radius: f32,
    /// Draw each ripple as a watercolour bloom instead of a ring: an irregular disc that spreads
    /// quickly, then dries with a darker rim and fades slowly.
    pub ripple_bloom: bool,

    // points
    pub point: Rgba,
    pub point_unvisited: Rgba,
    pub pivot: Rgba,
    pub flash: Rgba,
    pub side_left: Rgba,
    pub side_right: Rgba,
    /// Labels (visit counts).
    pub text: Rgba,
    pub point_shape: PointShape,
    pub point_radius: f32,
    pub pivot_radius: f32,
    pub flash_radius: f32,

    /// n-fold rotational symmetry about the center (1 = off).
    pub symmetry: u32,
    /// Also mirror each copy (dihedral symmetry).
    pub mirror: bool,
}

const BASE: Style = Style {
    name: "Klassik",
    description: "Goldene Linie mit weichem Fächer auf Nachtblau.",
    experimental: false,
    background: Rgba::hex(0x0B1020, 1.0),
    background2: Rgba::hex(0x05070F, 1.0),
    vignette: 0.35,
    stars: 0,
    grid: Grid::None,
    grid_color: Rgba::NONE,
    grid_spacing: 0.08,
    scanlines: 0.0,
    paper: 0.0,
    hue_targets: 0,
    hue_base: 0.0,
    hue_range: 0.0,
    saturation: 0.8,
    lightness: 0.6,
    blend: Blend::Additive,
    line: Rgba::hex(0xFFDB99, 0.95),
    line_width: 0.0016,
    glow: Rgba::hex(0xFFB35A, 0.14),
    glow_width: 0.012,
    glow_passes: 2,
    sweep: Rgba::hex(0xFFB861, 0.11),
    trail_power: 2.0,
    chords: Rgba::NONE,
    chord_seconds: 0.0,
    chord_width: 0.001,
    chord_extend: false,
    ripples: Rgba::NONE,
    ripple_seconds: 0.0,
    ripple_radius: 0.06,
    ripple_bloom: false,
    point: Rgba::hex(0xB3CCFF, 0.95),
    point_unvisited: Rgba::hex(0x737F9E, 0.5),
    pivot: Rgba::hex(0xFFCC66, 1.0),
    flash: Rgba::hex(0xFFE7B0, 0.85),
    side_left: Rgba::hex(0x59D9CC, 0.95),
    side_right: Rgba::hex(0xFA7A8C, 0.95),
    text: Rgba::hex(0xDCE6FA, 0.8),
    point_shape: PointShape::Dot,
    point_radius: 0.0045,
    pivot_radius: 0.0075,
    flash_radius: 0.03,
    symmetry: 1,
    mirror: false,
};

pub const KLASSIK: Style = BASE;

pub const AURORA: Style = Style {
    name: "Aurora",
    description: "Polarlicht: Die Farbe folgt der Richtung der Linie, der Fächer leuchtet lange nach.",
    background: Rgba::hex(0x020611, 1.0),
    background2: Rgba::hex(0x0B1A2B, 1.0),
    vignette: 0.45,
    stars: 70,
    hue_targets: hue::LINE | hue::GLOW | hue::SWEEP | hue::RIPPLES,
    hue_base: 140.0,
    hue_range: 150.0,
    saturation: 0.85,
    lightness: 0.62,
    line: Rgba::hex(0xFFFFFF, 0.9),
    line_width: 0.0015,
    glow: Rgba::hex(0xFFFFFF, 0.13),
    glow_width: 0.024,
    glow_passes: 3,
    sweep: Rgba::hex(0xFFFFFF, 0.15),
    trail_power: 1.4,
    ripples: Rgba::hex(0xFFFFFF, 0.28),
    ripple_seconds: 1.6,
    ripple_radius: 0.08,
    point: Rgba::hex(0xE6F0FF, 0.9),
    point_unvisited: Rgba::hex(0x6A7A90, 0.45),
    pivot: Rgba::hex(0xFFFFFF, 1.0),
    flash: Rgba::hex(0xBFF5E6, 0.8),
    point_radius: 0.004,
    pivot_radius: 0.0065,
    flash_radius: 0.035,
    ..BASE
};

pub const TINTE: Style = Style {
    name: "Tinte",
    description: "Tusche auf Papier: lavierter Fächer, Tintenringe bei jedem Treffer, roter Siegelpunkt.",
    background: Rgba::hex(0xF4EFE4, 1.0),
    background2: Rgba::hex(0xE6DDCA, 1.0),
    vignette: 0.22,
    blend: Blend::Multiply,
    line: Rgba::hex(0x1C1D24, 0.9),
    line_width: 0.0014,
    glow: Rgba::hex(0x1C1D24, 0.05),
    glow_width: 0.006,
    glow_passes: 1,
    sweep: Rgba::hex(0x55627F, 0.09),
    trail_power: 1.6,
    ripples: Rgba::hex(0x23304D, 0.5),
    ripple_seconds: 2.2,
    ripple_radius: 0.07,
    point: Rgba::hex(0x1C1D24, 0.85),
    point_unvisited: Rgba::hex(0x9A9384, 0.7),
    pivot: Rgba::hex(0xB3261E, 1.0),
    flash: Rgba::hex(0xC9463A, 0.45),
    side_left: Rgba::hex(0x2F7A72, 0.95),
    side_right: Rgba::hex(0xB3261E, 0.95),
    text: Rgba::hex(0x3A3A40, 0.85),
    point_radius: 0.004,
    pivot_radius: 0.007,
    flash_radius: 0.025,
    ..BASE
};

pub const NEON: Style = Style {
    name: "Neon",
    description: "Synthwave: pinke Neonlinie, Cyan-Fächer, Gitterboden bis zum Horizont.",
    background: Rgba::hex(0x07010F, 1.0),
    background2: Rgba::hex(0x1C0636, 1.0),
    vignette: 0.5,
    grid: Grid::Floor,
    grid_color: Rgba::hex(0xFF2BD6, 0.28),
    grid_spacing: 0.08,
    line: Rgba::hex(0xFFF0FF, 0.95),
    line_width: 0.0018,
    glow: Rgba::hex(0xFF2BD6, 0.22),
    glow_width: 0.02,
    glow_passes: 3,
    sweep: Rgba::hex(0x00E5FF, 0.09),
    trail_power: 2.0,
    ripples: Rgba::hex(0x00E5FF, 0.55),
    ripple_seconds: 0.9,
    ripple_radius: 0.06,
    point: Rgba::hex(0x00E5FF, 0.95),
    point_unvisited: Rgba::hex(0x3A3F66, 0.7),
    pivot: Rgba::hex(0xFF2BD6, 1.0),
    flash: Rgba::hex(0xFF7AE8, 0.9),
    point_shape: PointShape::Ring,
    point_radius: 0.0055,
    pivot_radius: 0.008,
    flash_radius: 0.035,
    ..BASE
};

pub const MINIMAL: Style = Style {
    name: "Minimal",
    description: "Schwarz und Weiß, keine Effekte. Ruhig genug für ein Hintergrundbild.",
    background: Rgba::hex(0x000000, 1.0),
    background2: Rgba::hex(0x000000, 1.0),
    vignette: 0.0,
    line: Rgba::hex(0xFFFFFF, 0.9),
    line_width: 0.0012,
    glow: Rgba::NONE,
    glow_passes: 0,
    sweep: Rgba::hex(0xFFFFFF, 0.04),
    trail_power: 2.0,
    point: Rgba::hex(0xFFFFFF, 0.85),
    point_unvisited: Rgba::hex(0x555555, 0.9),
    pivot: Rgba::hex(0xFFFFFF, 1.0),
    flash: Rgba::hex(0xFFFFFF, 0.45),
    side_left: Rgba::hex(0xBBBBBB, 0.95),
    side_right: Rgba::hex(0x666666, 0.95),
    text: Rgba::hex(0xBBBBBB, 0.8),
    point_radius: 0.0035,
    pivot_radius: 0.006,
    flash_radius: 0.02,
    ..BASE
};

pub const FADENKUNST: Style = Style {
    name: "Fadenkunst",
    description: "Experimentell: Bei jedem Treffer bleibt die ganze Linie als Faden stehen. Daraus wachsen Hüllkurven.",
    experimental: true,
    background: Rgba::hex(0x0B0B0D, 1.0),
    background2: Rgba::hex(0x16121B, 1.0),
    vignette: 0.5,
    hue_targets: hue::CHORDS,
    hue_base: 20.0,
    hue_range: 200.0,
    saturation: 0.8,
    lightness: 0.6,
    line: Rgba::hex(0xFFFFFF, 0.55),
    line_width: 0.001,
    glow: Rgba::hex(0xFFFFFF, 0.08),
    glow_width: 0.006,
    glow_passes: 1,
    sweep: Rgba::NONE,
    chords: Rgba::hex(0xFFFFFF, 0.3),
    chord_seconds: 45.0,
    chord_width: 0.001,
    chord_extend: true,
    point: Rgba::hex(0xD8D2C4, 0.9),
    point_unvisited: Rgba::hex(0x6B6660, 0.8),
    pivot: Rgba::hex(0xFFD27A, 1.0),
    flash: Rgba::hex(0xFFE0A0, 0.6),
    point_radius: 0.004,
    ..BASE
};

pub const KOSMOS: Style = Style {
    name: "Kosmos",
    description: "Experimentell: Sternenhimmel. Aufeinanderfolgende Drehpunkte werden zu Sternbildern verbunden.",
    experimental: true,
    background: Rgba::hex(0x01020A, 1.0),
    background2: Rgba::hex(0x080C26, 1.0),
    vignette: 0.55,
    stars: 420,
    hue_targets: hue::SWEEP,
    hue_base: 215.0,
    hue_range: 95.0,
    saturation: 0.7,
    lightness: 0.6,
    line: Rgba::hex(0xDFE8FF, 0.45),
    line_width: 0.001,
    glow: Rgba::hex(0x8FB0FF, 0.1),
    glow_width: 0.014,
    glow_passes: 2,
    sweep: Rgba::hex(0xFFFFFF, 0.07),
    trail_power: 1.2,
    chords: Rgba::hex(0xBCD0FF, 0.5),
    chord_seconds: 16.0,
    chord_width: 0.0011,
    point: Rgba::hex(0xF5F7FF, 0.95),
    point_unvisited: Rgba::hex(0x8890B0, 0.55),
    pivot: Rgba::hex(0xFFF1C9, 1.0),
    flash: Rgba::hex(0xCFE0FF, 0.9),
    point_shape: PointShape::Star,
    point_radius: 0.0035,
    pivot_radius: 0.006,
    flash_radius: 0.04,
    ..BASE
};

pub const KALEIDOSKOP: Style = Style {
    name: "Kaleidoskop",
    description: "Experimentell: sechsfach gedreht und gespiegelt, in allen Regenbogenfarben.",
    experimental: true,
    background: Rgba::hex(0x000000, 1.0),
    background2: Rgba::hex(0x0A0414, 1.0),
    vignette: 0.6,
    hue_targets: hue::ALL,
    hue_base: 0.0,
    hue_range: 330.0,
    saturation: 0.9,
    lightness: 0.6,
    line: Rgba::hex(0xFFFFFF, 0.4),
    line_width: 0.0012,
    glow: Rgba::hex(0xFFFFFF, 0.07),
    glow_width: 0.008,
    glow_passes: 1,
    sweep: Rgba::hex(0xFFFFFF, 0.04),
    trail_power: 1.5,
    chords: Rgba::hex(0xFFFFFF, 0.12),
    chord_seconds: 8.0,
    chord_width: 0.0008,
    point: Rgba::hex(0xFFFFFF, 0.4),
    point_unvisited: Rgba::hex(0xFFFFFF, 0.15),
    pivot: Rgba::hex(0xFFFFFF, 0.8),
    flash: Rgba::hex(0xFFFFFF, 0.5),
    point_radius: 0.0025,
    pivot_radius: 0.004,
    flash_radius: 0.02,
    symmetry: 6,
    mirror: true,
    ..BASE
};

pub const OSZILLOSKOP: Style = Style {
    name: "Oszilloskop",
    description: "Experimentell: grüner Phosphor mit Raster und Scanlines, der Fächer klingt wie eine Bildröhre nach.",
    experimental: true,
    background: Rgba::hex(0x020A05, 1.0),
    background2: Rgba::hex(0x04140A, 1.0),
    vignette: 0.6,
    grid: Grid::Graticule,
    grid_color: Rgba::hex(0x2BFF88, 0.14),
    scanlines: 0.18,
    line: Rgba::hex(0x9DFFC4, 0.95),
    line_width: 0.0016,
    glow: Rgba::hex(0x2BFF88, 0.2),
    glow_width: 0.016,
    glow_passes: 3,
    sweep: Rgba::hex(0x2BFF88, 0.13),
    trail_power: 3.0,
    point: Rgba::hex(0x7DFFB0, 0.9),
    point_unvisited: Rgba::hex(0x1F6B3D, 0.9),
    pivot: Rgba::hex(0xD9FFE8, 1.0),
    flash: Rgba::hex(0x7DFFB0, 0.8),
    side_left: Rgba::hex(0x9DFFC4, 0.95),
    side_right: Rgba::hex(0xFFC34D, 0.95),
    text: Rgba::hex(0x7DFFB0, 0.8),
    point_shape: PointShape::Cross,
    point_radius: 0.006,
    pivot_radius: 0.008,
    flash_radius: 0.03,
    ..BASE
};

/// Watercolour on rough paper. The hue range runs from burnt sienna (horizontal line) through
/// ochre and sap green to cerulean (vertical line): earth, meadow and sky around a windmill.
/// Multiply blending lets overlapping washes glaze like real pigment layers.
pub const AQUARELL: Style = Style {
    name: "Aquarell",
    description: "Wasserfarbe auf Büttenpapier: Der Fächer legt Lasuren in Erd-, Wiesen- und Himmelstönen, jeder Treffer setzt einen Farbtropfen mit trockenem Rand.",
    background: Rgba::hex(0xF8F3E9, 1.0),
    background2: Rgba::hex(0xECE2CF, 1.0),
    vignette: 0.16,
    paper: 0.6,
    hue_targets: hue::GLOW | hue::SWEEP | hue::RIPPLES,
    hue_base: 22.0,
    hue_range: 180.0,
    saturation: 0.6,
    lightness: 0.56,
    blend: Blend::Multiply,
    line: Rgba::hex(0x36302E, 0.75),
    line_width: 0.0011,
    glow: Rgba::hex(0xFFFFFF, 0.1),
    glow_width: 0.01,
    glow_passes: 2,
    sweep: Rgba::hex(0xFFFFFF, 0.16),
    trail_power: 1.3,
    ripples: Rgba::hex(0xFFFFFF, 0.5),
    ripple_seconds: 4.0,
    ripple_radius: 0.045,
    ripple_bloom: true,
    point: Rgba::hex(0x3B3530, 0.8),
    point_unvisited: Rgba::hex(0xA89F8E, 0.7),
    pivot: Rgba::hex(0x263A5E, 1.0),
    flash: Rgba::hex(0xC8645A, 0.35),
    side_left: Rgba::hex(0x3D7A8C, 0.95),
    side_right: Rgba::hex(0xB0503A, 0.95),
    text: Rgba::hex(0x3A3430, 0.85),
    point_radius: 0.0038,
    pivot_radius: 0.0065,
    flash_radius: 0.03,
    ..BASE
};

/// All presets, in menu order. Frontends map the number keys 1-9 and 0 to the first ten.
pub const STYLES: [Style; 10] = [
    KLASSIK,
    AURORA,
    TINTE,
    NEON,
    MINIMAL,
    FADENKUNST,
    KOSMOS,
    KALEIDOSKOP,
    OSZILLOSKOP,
    AQUARELL,
];

impl Style {
    /// Hand-written JSON (the core has no dependencies), for FFI hosts.
    pub fn to_json(&self) -> String {
        let mut j = Json::new();
        j.str("name", self.name);
        j.str("description", self.description);
        j.bool("experimental", self.experimental);
        j.color("background", self.background);
        j.color("background2", self.background2);
        j.num("vignette", self.vignette);
        j.int("stars", self.stars);
        j.str(
            "grid",
            match self.grid {
                Grid::None => "none",
                Grid::Square => "square",
                Grid::Graticule => "graticule",
                Grid::Floor => "floor",
            },
        );
        j.color("grid_color", self.grid_color);
        j.num("grid_spacing", self.grid_spacing);
        j.num("scanlines", self.scanlines);
        j.num("paper", self.paper);
        j.int("hue_targets", self.hue_targets);
        j.num("hue_base", self.hue_base);
        j.num("hue_range", self.hue_range);
        j.num("saturation", self.saturation);
        j.num("lightness", self.lightness);
        j.str(
            "blend",
            match self.blend {
                Blend::Additive => "additive",
                Blend::Normal => "normal",
                Blend::Multiply => "multiply",
            },
        );
        j.color("line", self.line);
        j.num("line_width", self.line_width);
        j.color("glow", self.glow);
        j.num("glow_width", self.glow_width);
        j.int("glow_passes", self.glow_passes);
        j.color("sweep", self.sweep);
        j.num("trail_power", self.trail_power);
        j.color("chords", self.chords);
        j.num("chord_seconds", self.chord_seconds);
        j.num("chord_width", self.chord_width);
        j.bool("chord_extend", self.chord_extend);
        j.color("ripples", self.ripples);
        j.num("ripple_seconds", self.ripple_seconds);
        j.num("ripple_radius", self.ripple_radius);
        j.bool("ripple_bloom", self.ripple_bloom);
        j.color("point", self.point);
        j.color("point_unvisited", self.point_unvisited);
        j.color("pivot", self.pivot);
        j.color("flash", self.flash);
        j.color("side_left", self.side_left);
        j.color("side_right", self.side_right);
        j.color("text", self.text);
        j.str(
            "point_shape",
            match self.point_shape {
                PointShape::Dot => "dot",
                PointShape::Star => "star",
                PointShape::Cross => "cross",
                PointShape::Ring => "ring",
                PointShape::Square => "square",
            },
        );
        j.num("point_radius", self.point_radius);
        j.num("pivot_radius", self.pivot_radius);
        j.num("flash_radius", self.flash_radius);
        j.int("symmetry", self.symmetry.max(1));
        j.bool("mirror", self.mirror);
        j.finish()
    }
}

struct Json {
    buf: String,
    first: bool,
}

impl Json {
    fn new() -> Self {
        Self { buf: String::from("{"), first: true }
    }

    fn key(&mut self, k: &str) {
        if !self.first {
            self.buf.push(',');
        }
        self.first = false;
        self.buf.push('"');
        self.buf.push_str(k);
        self.buf.push_str("\":");
    }

    fn num(&mut self, k: &str, v: f32) {
        self.key(k);
        let _ = write!(self.buf, "{}", if v.is_finite() { v } else { 0.0 });
    }

    fn int(&mut self, k: &str, v: u32) {
        self.key(k);
        let _ = write!(self.buf, "{v}");
    }

    fn bool(&mut self, k: &str, v: bool) {
        self.key(k);
        self.buf.push_str(if v { "true" } else { "false" });
    }

    fn str(&mut self, k: &str, v: &str) {
        self.key(k);
        self.buf.push('"');
        for c in v.chars() {
            match c {
                '"' => self.buf.push_str("\\\""),
                '\\' => self.buf.push_str("\\\\"),
                c if (c as u32) < 0x20 => {
                    let _ = write!(self.buf, "\\u{:04x}", c as u32);
                }
                c => self.buf.push(c),
            }
        }
        self.buf.push('"');
    }

    fn color(&mut self, k: &str, c: Rgba) {
        self.key(k);
        let _ = write!(self.buf, "[{},{},{},{}]", c.r, c.g, c.b, c.a);
    }

    fn finish(mut self) -> String {
        self.buf.push('}');
        self.buf
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_is_well_formed_enough() {
        for s in &STYLES {
            let j = s.to_json();
            assert!(j.starts_with('{') && j.ends_with('}'));
            assert_eq!(j.matches('[').count(), j.matches(']').count());
            assert!(j.contains(&format!("\"name\":\"{}\"", s.name)));
            assert!(!j.contains("NaN") && !j.contains("inf"));
            assert!(j.contains("\"paper\":") && j.contains("\"ripple_bloom\":"));
        }
    }

    #[test]
    fn every_style_has_a_number_key() {
        // keys 1-9 and 0 select a style directly
        assert!(STYLES.len() <= 10);
    }

    #[test]
    fn values_are_in_range() {
        for s in &STYLES {
            assert!((0.0..=1.0).contains(&s.paper), "{}", s.name);
            assert!((0.0..=1.0).contains(&s.vignette), "{}", s.name);
            assert!(s.hue_range >= 0.0 && s.symmetry >= 1, "{}", s.name);
            if s.ripples.a > 0.0 {
                assert!(s.ripple_seconds > 0.0 && s.ripple_radius > 0.0, "{}", s.name);
            }
        }
    }

    #[test]
    fn names_are_unique() {
        for (i, a) in STYLES.iter().enumerate() {
            for b in &STYLES[i + 1..] {
                assert_ne!(a.name, b.name);
            }
        }
    }
}
