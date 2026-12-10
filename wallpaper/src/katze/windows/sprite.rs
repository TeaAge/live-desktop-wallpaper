//! A small borderless window that shows one picture with per-pixel alpha (the cat, a toy):
//! `WS_EX_LAYERED` with `UpdateLayeredWindow`, always on top, never activated, not in the
//! taskbar or Alt+Tab. Clicks go through it unless it is made clickable, and even then
//! through every fully transparent pixel.

use std::ffi::c_void;

use super::ffi::*;
use crate::katze::host::ScreenRect;
use crate::win32::*;
use windmill_cat::raster::Image;

pub struct Sprite {
    pub hwnd: HWND,
    dc: HDC,
    bmp: HBITMAP,
    old: isize,
    bits: *mut u8,
    /// Size of the bitmap (at least the picture).
    cap: (i32, i32),
    shown: bool,
    clickable: bool,
    at: (i32, i32),
    size: (i32, i32),
}

impl Sprite {
    /// A new, hidden sprite window of class `class` (registered by the caller).
    pub fn new(class: &[u16], user: isize) -> Result<Sprite, String> {
        unsafe {
            let ex = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT;
            let hwnd = CreateWindowExW(ex, class.as_ptr(), class.as_ptr(), WS_POPUP, 0, 0, 1, 1, 0, 0, GetModuleHandleW(std::ptr::null()), std::ptr::null_mut());
            if hwnd == 0 {
                return Err(format!("CreateWindowExW: {}", GetLastError()));
            }
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, user);
            let dc = CreateCompatibleDC(0);
            Ok(Sprite { hwnd, dc, bmp: 0, old: 0, bits: std::ptr::null_mut(), cap: (0, 0), shown: false, clickable: false, at: (0, 0), size: (0, 0) })
        }
    }

    fn ensure(&mut self, w: i32, h: i32) -> bool {
        if w <= self.cap.0 && h <= self.cap.1 && !self.bits.is_null() {
            return true;
        }
        // Grow in steps, so a cat that stretches doesn't reallocate every frame.
        let (cw, ch) = (((w + 63) / 64 * 64).max(self.cap.0), ((h + 63) / 64 * 64).max(self.cap.1));
        unsafe {
            let info = BITMAPINFO::top_down(cw, ch);
            let mut bits: *mut c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(self.dc, &info, DIB_RGB_COLORS, &mut bits, 0, 0);
            if bmp == 0 || bits.is_null() {
                return false;
            }
            let prev = SelectObject(self.dc, bmp);
            if self.bmp != 0 {
                DeleteObject(self.bmp);
            } else {
                self.old = prev;
            }
            self.bmp = bmp;
            self.bits = bits as *mut u8;
            self.cap = (cw, ch);
        }
        true
    }

    /// Show `img` (premultiplied BGRA) with its top-left corner at screen point `at`.
    pub fn show(&mut self, img: &Image, at: (i32, i32), opacity: f32) {
        let (w, h) = (img.w as i32, img.h as i32);
        if w <= 0 || h <= 0 || !self.ensure(w, h) {
            self.hide();
            return;
        }
        unsafe {
            let stride = self.cap.0 as usize * 4;
            for y in 0..img.h {
                let src = &img.px[y * img.w * 4..(y + 1) * img.w * 4];
                std::ptr::copy_nonoverlapping(src.as_ptr(), self.bits.add(y * stride), src.len());
            }
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER, BlendFlags: 0, SourceConstantAlpha: (opacity.clamp(0.0, 1.0) * 255.0) as u8, AlphaFormat: AC_SRC_ALPHA };
            let pt = POINT { x: at.0, y: at.1 };
            let size = SIZE { cx: w, cy: h };
            let src = POINT { x: 0, y: 0 };
            UpdateLayeredWindow(self.hwnd, 0, &pt, &size, self.dc, &src, 0, &blend, ULW_ALPHA);
            if !self.shown {
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                self.shown = true;
            }
        }
        self.at = at;
        self.size = (w, h);
    }

    pub fn hide(&mut self) {
        if self.shown {
            unsafe { ShowWindow(self.hwnd, SW_HIDE) };
            self.shown = false;
        }
    }

    pub fn shown(&self) -> bool {
        self.shown
    }

    /// Screen rectangle of what is shown.
    pub fn rect(&self) -> ScreenRect {
        ScreenRect { left: self.at.0, top: self.at.1, right: self.at.0 + self.size.0, bottom: self.at.1 + self.size.1 }
    }

    /// Let clicks land on the picture (or pass through everything).
    pub fn set_clickable(&mut self, on: bool) {
        if on == self.clickable {
            return;
        }
        self.clickable = on;
        unsafe {
            let ex = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE) as u32;
            let ex = if on { ex & !WS_EX_TRANSPARENT } else { ex | WS_EX_TRANSPARENT };
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, ex as isize);
        }
    }

    /// Keep out of screenshots and screen sharing (Windows 10 2004 and later).
    pub fn exclude_from_capture(&self, on: bool) {
        unsafe { SetWindowDisplayAffinity(self.hwnd, if on { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE }) };
    }

    /// Back to the top of the always-on-top windows (another one may have come up).
    pub fn raise(&self) {
        if self.shown {
            unsafe { SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
        }
    }
}

impl Drop for Sprite {
    fn drop(&mut self) {
        unsafe {
            if self.bmp != 0 {
                SelectObject(self.dc, self.old);
                DeleteObject(self.bmp);
            }
            DeleteDC(self.dc);
            DestroyWindow(self.hwnd);
        }
    }
}
