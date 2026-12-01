//! Visual style as plain data, so all frontends draw the same picture.
//!
//! Sizes are fractions of `min(width, height)` of the world, so the look scales with the window.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub background: Rgba,
    /// The windmill line itself.
    pub line: Rgba,
    /// Wide, faint stroke drawn under the line.
    pub line_glow: Rgba,
    /// Fill of swept wedges at age 0 (fades to transparent at `trail_seconds`); draw additively.
    pub sweep: Rgba,
    pub point: Rgba,
    /// Points that have never been a pivot.
    pub point_unvisited: Rgba,
    pub pivot: Rgba,
    /// Radial glow around a point that just became the pivot (scaled by its `flash`).
    pub flash: Rgba,
    /// Debug coloring of points by side of the oriented line.
    pub side_left: Rgba,
    pub side_right: Rgba,
    pub point_radius: f32,
    pub pivot_radius: f32,
    pub line_width: f32,
    pub glow_width: f32,
    pub flash_radius: f32,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            background: Rgba::new(0.039, 0.055, 0.102, 1.0),
            line: Rgba::new(1.0, 0.86, 0.60, 0.95),
            line_glow: Rgba::new(1.0, 0.70, 0.35, 0.16),
            sweep: Rgba::new(1.0, 0.72, 0.38, 0.10),
            point: Rgba::new(0.70, 0.80, 1.0, 0.95),
            point_unvisited: Rgba::new(0.45, 0.50, 0.62, 0.50),
            pivot: Rgba::new(1.0, 0.80, 0.40, 1.0),
            flash: Rgba::new(1.0, 0.92, 0.70, 0.85),
            side_left: Rgba::new(0.35, 0.85, 0.80, 0.95),
            side_right: Rgba::new(0.98, 0.48, 0.55, 0.95),
            point_radius: 0.0045,
            pivot_radius: 0.0075,
            line_width: 0.0016,
            glow_width: 0.009,
            flash_radius: 0.028,
        }
    }
}

impl Theme {
    /// Number of floats written by [`Theme::pack`]: 10 colors x RGBA, then 5 sizes.
    pub const PACKED_LEN: usize = 45;

    /// Flat layout for FFI consumers, in field declaration order.
    pub fn pack(&self, out: &mut Vec<f32>) {
        out.clear();
        for c in [
            self.background,
            self.line,
            self.line_glow,
            self.sweep,
            self.point,
            self.point_unvisited,
            self.pivot,
            self.flash,
            self.side_left,
            self.side_right,
        ] {
            out.extend_from_slice(&[c.r, c.g, c.b, c.a]);
        }
        out.extend_from_slice(&[
            self.point_radius,
            self.pivot_radius,
            self.line_width,
            self.glow_width,
            self.flash_radius,
        ]);
    }
}
