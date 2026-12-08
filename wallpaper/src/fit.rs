//! How a picture or video covers a screen (setting `anpassung`), the same on every platform.

/// How the picture covers the screen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fit {
    /// Cover the whole screen, cropping what sticks out.
    Fill,
    /// Show the whole picture, black bars where the aspect ratios differ.
    Fit,
}

impl Fit {
    pub fn from_u32(v: u32) -> Self {
        if v == 1 { Fit::Fit } else { Fit::Fill }
    }

    /// The part of the picture to show (normalized, left/top/right/bottom) and where on the
    /// screen it goes (pixels), for a `pw`×`ph` picture on a `sw`×`sh` screen.
    pub fn layout(self, pw: f32, ph: f32, sw: f32, sh: f32) -> ([f32; 4], [f32; 4]) {
        if pw <= 0.0 || ph <= 0.0 || sw <= 0.0 || sh <= 0.0 {
            return ([0.0, 0.0, 1.0, 1.0], [0.0, 0.0, sw, sh]);
        }
        let (pa, sa) = (pw / ph, sw / sh);
        match self {
            Fit::Fill => {
                let src = if pa > sa {
                    let f = sa / pa;
                    [(1.0 - f) / 2.0, 0.0, (1.0 + f) / 2.0, 1.0]
                } else {
                    let f = pa / sa;
                    [0.0, (1.0 - f) / 2.0, 1.0, (1.0 + f) / 2.0]
                };
                (src, [0.0, 0.0, sw, sh])
            }
            Fit::Fit => {
                let dst = if pa > sa {
                    let h = sw / pa;
                    [0.0, (sh - h) / 2.0, sw, (sh + h) / 2.0]
                } else {
                    let w = sh * pa;
                    [(sw - w) / 2.0, 0.0, (sw + w) / 2.0, sh]
                };
                ([0.0, 0.0, 1.0, 1.0], dst)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_setting_picks_the_mode() {
        assert_eq!(Fit::from_u32(0), Fit::Fill);
        assert_eq!(Fit::from_u32(1), Fit::Fit);
        assert_eq!(Fit::from_u32(7), Fit::Fill);
    }

    #[test]
    fn fill_crops_the_longer_side_and_fit_adds_bars() {
        // A 4:3 picture on a 16:9 screen.
        let (src, dst) = Fit::Fill.layout(400.0, 300.0, 1600.0, 900.0);
        assert_eq!(dst, [0.0, 0.0, 1600.0, 900.0]);
        assert_eq!(src, [0.0, 0.125, 1.0, 0.875]);
        let (src, dst) = Fit::Fit.layout(400.0, 300.0, 1600.0, 900.0);
        assert_eq!(src, [0.0, 0.0, 1.0, 1.0]);
        assert_eq!(dst, [200.0, 0.0, 1400.0, 900.0]);
        // Nothing sensible to compute: the whole screen.
        assert_eq!(Fit::Fit.layout(0.0, 0.0, 10.0, 10.0), ([0.0, 0.0, 1.0, 1.0], [0.0, 0.0, 10.0, 10.0]));
    }
}
