//! A borderless window that shows one picture with per-pixel alpha (the cat, a toy, her
//! bubble): a 32-bit ARGB window that the window manager leaves alone (override-redirect), above
//! the other windows, never focused, not in any task list. Clicks go through it unless it is
//! made clickable, and even then through the transparent parts of the picture (its input shape
//! follows her silhouette).
//!
//! Pictures go to the server through shared memory where it offers that, so a frame costs one
//! copy and a short request; the server copies them out while it handles the request, so the
//! memory may be written again after the next round trip on the same connection.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use x11rb::connection::Connection as _;
use x11rb::protocol::shape::{self, ConnectionExt as _};
use x11rb::protocol::shm::ConnectionExt as _;
use x11rb::protocol::xproto::*;
use x11rb::wrapper::ConnectionExt as _;

use crate::katze::host::{Role, ScreenRect};
use crate::linux::x11::{solid_rects, Shared, X};
use windmill_cat::raster::Image;

pub struct Sprite {
    x: Rc<X>,
    win: Window,
    gc: Gcontext,
    /// Who owns which window, for the clicks (shared with the shell).
    roles: Rc<RefCell<HashMap<Window, Role>>>,
    /// Memory shared with the server, grown in steps, and the round trip after which it is free.
    shm: Option<Shared>,
    shm_len: usize,
    put_at: Option<u64>,
    /// No shared memory: the pixels go through the socket from here.
    copy: Vec<u8>,
    shown: bool,
    clickable: bool,
    at: (i32, i32),
    size: (i32, i32),
    /// Her silhouette in the picture shown last, and whether it still has to be worked out.
    /// The picture there is faded by `opacity` (0..=255); her silhouette is not.
    opacity: u32,
    solid: Vec<Rectangle>,
    solid_stale: bool,
    /// The input shape the server has now.
    applied: Option<Vec<Rectangle>>,
}

impl Sprite {
    /// A new, hidden window. `cursor` is shown over it (0: the one below).
    pub fn new(x: Rc<X>, role: Role, cursor: u32, roles: Rc<RefCell<HashMap<Window, Role>>>) -> Result<Sprite, String> {
        let (visual, colormap) = x.argb().ok_or("the X server offers no 32-bit visual")?;
        let conn = x.conn();
        let failed = |e: &dyn std::fmt::Display| format!("X11: {e}");
        let win = conn.generate_id().map_err(|e| failed(&e))?;
        let takes_clicks = !matches!(role, Role::Other(_));
        let events = if takes_clicks { EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE } else { EventMask::NO_EVENT };
        let mut aux = CreateWindowAux::new().background_pixel(0).border_pixel(0).override_redirect(1).colormap(colormap).event_mask(events);
        if cursor != 0 {
            aux = aux.cursor(cursor);
        }
        conn.create_window(32, win, x.root(), 0, 0, 1, 1, 0, WindowClass::INPUT_OUTPUT, visual, &aux).map_err(|e| failed(&e))?;
        let gc = conn.generate_id().map_err(|e| failed(&e))?;
        conn.create_gc(gc, win, &CreateGCAux::new().graphics_exposures(0)).map_err(|e| failed(&e))?;
        let _ = conn.change_property8(PropMode::REPLACE, win, AtomEnum::WM_NAME, AtomEnum::STRING, b"Windmuehle Katze");
        let _ = conn.change_property8(PropMode::REPLACE, win, AtomEnum::WM_CLASS, AtomEnum::STRING, b"windmill-cat\0Windmill\0");
        // Compositors draw no shadow and no fade around this type.
        let (kind, dnd) = (x.atom("_NET_WM_WINDOW_TYPE"), x.atom("_NET_WM_WINDOW_TYPE_DND"));
        if kind != 0 && dnd != 0 {
            let _ = conn.change_property32(PropMode::REPLACE, win, kind, AtomEnum::ATOM, &[dnd]);
        }
        if takes_clicks {
            roles.borrow_mut().insert(win, role);
        }
        let mut s = Sprite {
            x,
            win,
            gc,
            roles,
            shm: None,
            shm_len: 0,
            put_at: None,
            copy: Vec::new(),
            shown: false,
            clickable: false,
            at: (0, 0),
            size: (0, 0),
            opacity: 255,
            solid: Vec::new(),
            solid_stale: false,
            applied: None,
        };
        s.apply_shape();
        Ok(s)
    }

    /// Room for `len` bytes, shared with the server where it can.
    fn room(&mut self, len: usize) -> bool {
        if self.shm.is_some() && len <= self.shm_len {
            return true;
        }
        if self.shm_len != usize::MAX {
            // In steps of 256 KiB, so a cat that stretches does not allocate every frame.
            let want = len.div_ceil(1 << 18) << 18;
            if let Some(old) = self.shm.take() {
                // The server may still read it: only let go after a round trip.
                self.wait_for_server();
                old.detach(&self.x);
            }
            if let Some(s) = self.x.shared(want) {
                super::round_trip();
                self.shm = Some(s);
                self.shm_len = want;
                self.put_at = None;
                return true;
            }
            // No shared memory on this server (or over the network): never ask again.
            self.shm_len = usize::MAX;
        }
        false
    }

    /// Wait until the server has copied out the picture sent last.
    fn wait_for_server(&mut self) {
        if self.put_at == Some(super::round_trips()) {
            self.x.sync();
            super::round_trip();
        }
        self.put_at = None;
    }

    /// Show `img` (premultiplied BGRA) with its top-left corner at screen point `at`.
    pub fn show(&mut self, img: &Image, at: (i32, i32), opacity: f32) {
        let (w, h) = (img.w.min(8000), img.h.min(8000));
        let len = w * h * 4;
        if w == 0 || h == 0 || img.px.len() < len {
            self.hide();
            return;
        }
        let x = self.x.clone();
        let conn = x.conn();
        if (at, (w as i32, h as i32)) != (self.at, self.size) {
            let _ = conn.configure_window(self.win, &ConfigureWindowAux::new().x(at.0).y(at.1).width(w as u32).height(h as u32));
            self.at = at;
            self.size = (w as i32, h as i32);
        }
        let alpha = (opacity.clamp(0.0, 1.0) * 255.0).round() as u32;
        let fill = |out: &mut [u8]| {
            if alpha >= 255 {
                out.copy_from_slice(&img.px[..len]);
            } else {
                // Premultiplied: every channel fades with it.
                for (o, &p) in out.iter_mut().zip(&img.px[..len]) {
                    *o = ((u32::from(p) * alpha + 127) / 255) as u8;
                }
            }
        };
        if self.room(len) {
            self.wait_for_server();
            let Some(shm) = self.shm.as_mut() else { return };
            fill(&mut shm.bytes()[..len]);
            let seg = shm.seg();
            let _ = conn.shm_put_image(self.win, self.gc, w as u16, h as u16, 0, 0, w as u16, h as u16, 0, 0, 32, ImageFormat::Z_PIXMAP.into(), false, seg, 0);
            self.put_at = Some(super::round_trips());
        } else {
            self.copy.resize(len, 0);
            fill(&mut self.copy);
            // Rows in strips, so no request gets near the server's size limit.
            let row = w * 4;
            let strip = (120_000 / row).max(1);
            for (i, rows) in self.copy.chunks(strip * row).enumerate() {
                let _ = conn.put_image(ImageFormat::Z_PIXMAP, self.win, self.gc, w as u16, (rows.len() / row) as u16, 0, (i * strip) as i16, 0, 32, rows);
            }
        }
        self.opacity = alpha;
        self.solid_stale = true;
        self.apply_shape();
        if !self.shown {
            let _ = conn.map_window(self.win);
            self.shown = true;
        }
    }

    pub fn hide(&mut self) {
        if self.shown {
            let _ = self.x.conn().unmap_window(self.win);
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
        if on != self.clickable {
            self.clickable = on;
            self.apply_shape();
        }
    }

    fn apply_shape(&mut self) {
        if !self.x.has_shape() {
            return;
        }
        if self.clickable && self.solid_stale {
            let (w, h) = (self.size.0 as usize, self.size.1 as usize);
            let px = match self.shm.as_mut() {
                // The server only reads it: looking at it is safe at any time.
                Some(s) => &s.bytes()[..w * h * 4],
                None => &self.copy[..],
            };
            self.solid = solid_rects(px, w, h, (150 * self.opacity / 255) as u8);
            self.solid_stale = false;
        }
        let want: &[Rectangle] = if self.clickable { &self.solid } else { &[] };
        let key = |r: &Rectangle| (r.x, r.y, r.width, r.height);
        if self.applied.as_ref().is_some_and(|a| a.iter().map(key).eq(want.iter().map(key))) {
            return;
        }
        let _ = self.x.conn().shape_rectangles(shape::SO::SET, shape::SK::INPUT, ClipOrdering::UNSORTED, self.win, 0, 0, want);
        self.applied = Some(want.to_vec());
    }

    /// Keep out of screenshots and screen sharing: X11 has no way to ask for that.
    pub fn exclude_from_capture(&self, _on: bool) {}

    /// Back above the other windows (a new one may have come up).
    pub fn raise(&self) {
        if self.shown {
            let _ = self.x.conn().configure_window(self.win, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE));
        }
    }

    #[cfg(test)]
    pub fn window(&self) -> Window {
        self.win
    }
}

impl Drop for Sprite {
    fn drop(&mut self) {
        self.roles.borrow_mut().remove(&self.win);
        let conn = self.x.conn();
        let _ = conn.destroy_window(self.win);
        let _ = conn.free_gc(self.gc);
        if let Some(s) = self.shm.take() {
            // The server keeps its own mapping until it has handled the detach.
            s.detach(&self.x);
        }
        self.x.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::linux::x11::TestServer;

    #[test]
    fn her_window_shows_the_picture_and_takes_clicks_only_on_her() {
        let Some(server) = TestServer::start() else {
            eprintln!("Xvfb not available, skipped");
            return;
        };
        let x = Rc::new(X::connect_to(Some(&server.1)).expect("connect"));
        let roles = Rc::new(RefCell::new(HashMap::new()));
        let mut sprite = Sprite::new(x.clone(), Role::Cat(0), 0, roles.clone()).expect("sprite");
        assert_eq!(roles.borrow().get(&sprite.window()), Some(&Role::Cat(0)));
        // A solid square in the left half, transparent on the right.
        let mut img = Image::new(40, 30);
        for y in 0..30 {
            for x in 0..20 {
                img.px[(y * 40 + x) * 4..][..4].copy_from_slice(&[10, 20, 30, 255]);
            }
        }
        sprite.show(&img, (500, 400), 1.0);
        sprite.set_clickable(true);
        // Twice: the second frame reuses the shared memory after a round trip.
        sprite.show(&img, (510, 400), 0.5);
        x.flush();
        x.sync();
        let conn = x.conn();
        let geo = conn.get_geometry(sprite.window()).unwrap().reply().unwrap();
        assert_eq!((geo.x, geo.y, geo.width, geo.height, geo.depth), (510, 400, 40, 30, 32));
        assert_eq!(sprite.rect(), ScreenRect { left: 510, top: 400, right: 550, bottom: 430 });
        // What the server holds is the picture at half opacity (premultiplied).
        let image = conn.get_image(ImageFormat::Z_PIXMAP, sprite.window(), 0, 0, 40, 30, !0).unwrap().reply().unwrap();
        assert_eq!(&image.data[..4], &[5, 10, 15, 128]);
        assert_eq!(&image.data[30 * 4..31 * 4], &[0, 0, 0, 0]);
        // Clicks reach her silhouette only (the left half).
        let input = conn.shape_get_rectangles(sprite.window(), shape::SK::INPUT).unwrap().reply().unwrap();
        let covered: i32 = input.rectangles.iter().map(|r| i32::from(r.width) * i32::from(r.height)).sum();
        assert_eq!(covered, 20 * 30);
        sprite.set_clickable(false);
        x.sync();
        assert!(conn.shape_get_rectangles(sprite.window(), shape::SK::INPUT).unwrap().reply().unwrap().rectangles.is_empty());
        sprite.hide();
        assert!(!sprite.shown());
        drop(sprite);
        assert!(roles.borrow().is_empty());
    }
}
