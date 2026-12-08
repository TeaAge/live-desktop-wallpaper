//! The pointer as the scenes see it: only while it is over the desktop, like on Windows.
//!
//! Under Wayland the X server learns the pointer's position only while it is over an X window, so
//! over the bare desktop it usually stands still at an old place. A position that has not moved
//! for a while is therefore not passed on there.

use std::time::{Duration, Instant};

use windmill_cat::world::Rect;

use super::x11::X;

/// How often the list of windows over the desktop is read again.
const LIST: Duration = Duration::from_millis(500);
/// Wayland: how long a position counts after it last changed.
const FRESH: Duration = Duration::from_secs(3);

#[derive(Default)]
pub struct Pointer {
    windows: Vec<Rect>,
    listed: Option<Instant>,
    last: Option<(f32, f32)>,
    moved: Option<Instant>,
}

impl Pointer {
    /// Root coordinates and whether the left button is down.
    pub fn read(&mut self, x: &X, now: Instant) -> Option<(f32, f32, bool)> {
        let (px, py, down) = x.pointer();
        if down || self.last.is_some_and(|p| p != (px, py)) {
            self.moved = Some(now);
        }
        self.last = Some((px, py));
        let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
        if wayland && self.moved.is_none_or(|t| now.saturating_duration_since(t) > FRESH) {
            return None;
        }
        if self.listed.is_none_or(|t| now.saturating_duration_since(t) >= LIST) {
            self.windows = x.windows_over_desktop();
            self.listed = Some(now);
        }
        let covered = self.windows.iter().any(|r| px >= r.l && px < r.r && py >= r.t && py < r.b);
        (!covered).then_some((px, py, down))
    }
}
