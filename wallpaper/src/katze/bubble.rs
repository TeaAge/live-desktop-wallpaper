//! A thought bubble above the cat (only with the AI, only in pauses): a soft cloud with a few
//! words, the text drawn by GDI, the shape by hand.

use std::ffi::c_void;

use super::ffi::*;
use crate::win32::*;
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
    let (fill, ink, line) = if crate::theme::high_contrast() {
        let color = |index| { let c = unsafe { GetSysColor(index) }; [(c >> 16 & 255) as f32, (c >> 8 & 255) as f32, (c & 255) as f32] };
        (color(5), color(8), color(8))
    } else if crate::theme::dark(false) {
        ([42.0, 40.0, 40.0], [235.0, 235.0, 235.0], [140.0, 140.0, 140.0])
    } else {
        ([246.0, 250.0, 252.0], [70.0, 50.0, 52.0], [150.0, 140.0, 140.0])
    };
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

/// The text, word-wrapped, as 8-bit coverage. Returns width, height and the mask.
fn text_mask(text: &str, s: f32) -> (i32, i32, Vec<u8>) {
    unsafe {
        let dc = CreateCompatibleDC(0);
        let font = CreateFontW(-(15.0 * s) as i32, 0, 0, 0, FW_NORMAL, 0, 0, 0, 1, 0, 0, 4, 0, wide("Segoe UI").as_ptr());
        let old_font = SelectObject(dc, font);
        let t = wide(text);
        let flags = DT_WORDBREAK | DT_NOPREFIX | DT_CENTER;
        let mut rc = RECT { left: 0, top: 0, right: (230.0 * s) as i32, bottom: 0 };
        DrawTextW(dc, t.as_ptr(), -1, &mut rc, flags | DT_CALCRECT);
        let (w, h) = (rc.right.clamp(1, 2000), rc.bottom.clamp(1, 1000));
        let info = BITMAPINFO::top_down(w, h);
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, 0, 0);
        let mut mask = vec![0u8; (w * h) as usize];
        if bmp != 0 && !bits.is_null() {
            let old_bmp = SelectObject(dc, bmp);
            SetTextColor(dc, 0x00FF_FFFF);
            SetBkMode(dc, TRANSPARENT);
            let mut rc = RECT { left: 0, top: 0, right: w, bottom: h };
            DrawTextW(dc, t.as_ptr(), -1, &mut rc, flags);
            let px = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize);
            for (m, p) in mask.iter_mut().zip(px.chunks_exact(4)) {
                *m = p[0].max(p[1]).max(p[2]);
            }
            SelectObject(dc, old_bmp);
            DeleteObject(bmp);
        }
        SelectObject(dc, old_font);
        DeleteObject(font);
        DeleteDC(dc);
        (w, h, mask)
    }
}
