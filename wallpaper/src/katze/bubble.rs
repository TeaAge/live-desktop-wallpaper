//! A thought bubble above the cat (only with the AI, only in pauses): a soft cloud with a few
//! words. The text comes from the system's font renderer ([`sys::text_mask`]), the shape is
//! drawn here.

use super::sys::{self, text_mask};
use windmill_cat::raster::Image;

/// Draw `text` into `img` (premultiplied BGRA). `s` = pixels per 96-DPI pixel. Returns the
/// point of the smallest trailing circle, which goes next to her head.
pub fn render(text: &str, s: f32, img: &mut Image) -> (i32, i32) {
    let (tw, th, mask) = text_mask(text, s);
    let pad = (12.0 * s) as i32;
    let tail = (24.0 * s) as i32;
    let bw = tw + 2 * pad;
    let bh = th + 2 * pad;
    let (w, h) = (bw as usize + 2, (bh + tail) as usize + 2);
    *img = Image::new(w, h);
    let r = 14.0 * s;
    let (fill, ink, line) = sys::bubble_colors();
    let c1 = (pad as f32 + 10.0 * s, bh as f32 + 8.0 * s, 5.5 * s);
    let c2 = (pad as f32 + 3.0 * s, bh as f32 + 18.0 * s, 3.2 * s);
    for y in 0..h {
        for x in 0..w {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            // Rounded rectangle, signed distance.
            let qx = (px - bw as f32 / 2.0 - 1.0).abs() - (bw as f32 / 2.0 - r);
            let qy = (py - bh as f32 / 2.0 - 1.0).abs() - (bh as f32 / 2.0 - r);
            let mut d = (qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0)) - r;
            for c in [c1, c2] {
                d = d.min((px - c.0).hypot(py - c.1) - c.2);
            }
            let cover = (0.5 - d).clamp(0.0, 1.0);
            if cover <= 0.0 {
                continue;
            }
            // A thin darker rim.
            let rim = (1.0 - (d + 1.2 * s).abs() / (0.9 * s)).clamp(0.0, 1.0) * 0.55;
            let mut col = [0.0f32; 3];
            for i in 0..3 {
                col[i] = fill[i] + (line[i] - fill[i]) * rim;
            }
            // The text.
            let (tx, ty) = (x as i32 - pad - 1, y as i32 - pad - 1);
            if tx >= 0 && ty >= 0 && tx < tw && ty < th {
                let t = mask[(ty * tw + tx) as usize] as f32 / 255.0;
                for i in 0..3 {
                    col[i] += (ink[i] - col[i]) * t;
                }
            }
            let a = cover * 0.96;
            let o = (y * w + x) * 4;
            img.px[o] = (col[0] * a) as u8;
            img.px[o + 1] = (col[1] * a) as u8;
            img.px[o + 2] = (col[2] * a) as u8;
            img.px[o + 3] = (a * 255.0) as u8;
        }
    }
    (c2.0 as i32, (c2.1 + c2.2) as i32)
}
