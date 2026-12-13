//! The desktop as the cat sees it: monitors, windows in z-order, and from them the surfaces
//! she can stand on (the taskbar, free top edges of windows), cut where something covers
//! them or leaves no room above.
//!
//! All coordinates are virtual-desktop pixels, y down. The operating-system layer fills a
//! [`Desk`]; [`World::build`] turns it into platforms.

use crate::math::*;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub l: f32,
    pub t: f32,
    pub r: f32,
    pub b: f32,
}

impl Rect {
    pub const fn new(l: f32, t: f32, r: f32, b: f32) -> Rect {
        Rect { l, t, r, b }
    }
    pub fn w(&self) -> f32 {
        self.r - self.l
    }
    pub fn h(&self) -> f32 {
        self.b - self.t
    }
    pub fn contains(&self, p: V2) -> bool {
        p.x >= self.l && p.x < self.r && p.y >= self.t && p.y < self.b
    }
    pub fn intersects(&self, o: &Rect) -> bool {
        self.l < o.r && o.l < self.r && self.t < o.b && o.t < self.b
    }
    pub fn center(&self) -> V2 {
        v2((self.l + self.r) * 0.5, (self.t + self.b) * 0.5)
    }
    pub fn expand(&self, d: f32) -> Rect {
        Rect::new(self.l - d, self.t - d, self.r + d, self.b + d)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Monitor {
    pub rect: Rect,
    /// Work area (without the taskbar).
    pub work: Rect,
    /// Pixels per centimetre of cat on this monitor (size setting × DPI).
    pub scale: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    /// Stable id (the window handle).
    pub id: u64,
    /// Visible frame (without the invisible resize borders).
    pub rect: Rect,
    pub foreground: bool,
    /// Height of the title bar, for placing the caption buttons.
    pub caption: f32,
    /// Seconds since this window last moved, resized or got focus.
    pub still: f32,
}

/// A desktop icon. She only ever looks at them: icons are never moved, renamed or opened.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Icon {
    /// Stable while the icon stays where it is.
    pub id: u32,
    /// The picture and its label.
    pub rect: Rect,
    /// The recycle bin.
    pub bin: bool,
}

/// What the operating system tells about the desktop. Windows are in z-order, topmost first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Desk {
    pub monitors: Vec<Monitor>,
    pub windows: Vec<Window>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    /// The top of the taskbar (or the bottom of a monitor).
    Floor,
    /// The top edge of a window.
    Window(u64),
    /// A ledge or level of a scene (a cat-themed wallpaper), by the scene's own id.
    Scene(u32),
    /// The ledge at the foot of a desktop icon; it only exists while she is interested in it.
    Icon(u32),
    /// The branch of a fully grown tree beside a high window (see `tree`), by the tree's id.
    Tree(u32),
    /// The top edge of an element inside a program window (see `ui`), by a stable id.
    Ui(u64),
}

/// A horizontal stretch the cat can stand on.
#[derive(Clone, Debug, PartialEq)]
pub struct Platform {
    pub y: f32,
    pub x0: f32,
    pub x1: f32,
    pub surface: Surface,
    pub monitor: usize,
    /// Index of the window in [`Desk::windows`] (z-order) for window tops.
    pub z: usize,
    /// Seconds the surface has been still (windows), large for the floor.
    pub still: f32,
    /// The active window: she does not settle there.
    pub busy: bool,
}

impl Platform {
    pub fn width(&self) -> f32 {
        self.x1 - self.x0
    }
    pub fn mid(&self) -> f32 {
        (self.x0 + self.x1) * 0.5
    }
    pub fn clamp(&self, x: f32) -> f32 {
        x.clamp(self.x0, self.x1)
    }
}

/// Remove `[a, b)` from a set of disjoint intervals.
pub(crate) fn cut(spans: &mut Vec<(f32, f32)>, a: f32, b: f32) {
    let mut out = Vec::with_capacity(spans.len() + 1);
    for &(x0, x1) in spans.iter() {
        if b <= x0 || a >= x1 {
            out.push((x0, x1));
            continue;
        }
        if a > x0 {
            out.push((x0, a));
        }
        if b < x1 {
            out.push((b, x1));
        }
    }
    *spans = out;
}

#[derive(Clone, Debug, Default)]
pub struct World {
    pub desk: Desk,
    pub platforms: Vec<Platform>,
    /// Height the cat needs above a surface (pixels, at scale 1 cm = 1 px; scaled per monitor).
    pub headroom_cm: f32,
    /// Bounding box of all monitors.
    pub bounds: Rect,
    /// The desktop icons that no window covers.
    pub icons: Vec<Icon>,
    /// The grown trees she can climb (see `tree`); one that is still growing is not here.
    pub trees: Vec<crate::tree::Tree>,
    /// Trees that are still growing (not surfaces): she may look at them.
    pub sprouts: Vec<crate::tree::Tree>,
}

impl World {
    /// Platforms from the desk. `headroom_cm`: free space needed above a surface.
    pub fn build(desk: &Desk, headroom_cm: f32) -> World {
        World::build_with(desk, headroom_cm, None)
    }

    /// The same, plus the surfaces of a scene (they join the windows and the taskbar).
    pub fn build_with(desk: &Desk, headroom_cm: f32, scene: Option<&crate::scene::SceneMap>) -> World {
        let mut platforms = Vec::new();
        let mut bounds = Rect::new(f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for m in &desk.monitors {
            bounds = Rect::new(bounds.l.min(m.rect.l), bounds.t.min(m.rect.t), bounds.r.max(m.rect.r), bounds.b.max(m.rect.b));
        }
        let monitor_at = |p: V2| -> Option<usize> { desk.monitors.iter().position(|m| m.rect.contains(p)) };
        // Floors: one per monitor at the bottom of the work area.
        for (mi, m) in desk.monitors.iter().enumerate() {
            let y = m.work.b;
            let head = headroom_cm * m.scale;
            // In front of the active window she would sit on its content: that stretch of the
            // floor is only for passing through.
            let fg = desk.windows.iter().find(|w| w.foreground && w.rect.b > y - head * 0.5 && w.rect.t < y && w.rect.r > m.rect.l && w.rect.l < m.rect.r);
            let mut pieces: Vec<(f32, f32, bool)> = Vec::new();
            match fg {
                Some(w) => {
                    let (a, b) = (w.rect.l.max(m.rect.l), w.rect.r.min(m.rect.r));
                    if a > m.rect.l {
                        pieces.push((m.rect.l, a, false));
                    }
                    pieces.push((a, b, true));
                    if b < m.rect.r {
                        pieces.push((b, m.rect.r, false));
                    }
                }
                None => pieces.push((m.rect.l, m.rect.r, false)),
            }
            for (x0, x1, busy) in pieces {
                if x1 - x0 > 1.0 {
                    platforms.push(Platform { y, x0, x1, surface: Surface::Floor, monitor: mi, z: usize::MAX, still: 1e6, busy });
                }
            }
        }
        // Window tops.
        for (zi, w) in desk.windows.iter().enumerate() {
            let y = w.rect.t;
            let Some(mi) = monitor_at(v2(w.rect.center().x, y + 1.0)).or_else(|| monitor_at(v2(w.rect.l + 1.0, y + 1.0))) else {
                continue;
            };
            let m = &desk.monitors[mi];
            let head = headroom_cm * m.scale;
            // Needs room above within the monitor, and must not be maximised.
            if y - head < m.work.t || w.rect.w() > m.work.w() * 0.98 && w.rect.h() > m.work.h() * 0.95 {
                continue;
            }
            if w.rect.w() < 30.0 * m.scale {
                continue;
            }
            let mut spans = vec![(w.rect.l.max(m.rect.l), w.rect.r.min(m.rect.r))];
            // Keep off the caption buttons of every window.
            let buttons = (w.caption * 4.2).max(46.0 * 3.0 * m.scale / 2.4);
            cut(&mut spans, w.rect.r - buttons, w.rect.r + 1.0);
            // Cut where windows in front cover the edge or the room above it.
            for o in &desk.windows[..zi] {
                if o.rect.l < w.rect.r && o.rect.r > w.rect.l && o.rect.t < y + 4.0 && o.rect.b > y - head {
                    cut(&mut spans, o.rect.l, o.rect.r);
                }
            }
            for (x0, x1) in spans {
                // Narrow pieces are no use.
                if x1 - x0 >= 26.0 * m.scale {
                    platforms.push(Platform { y, x0, x1, surface: Surface::Window(w.id), monitor: mi, z: zi, still: w.still, busy: w.foreground });
                }
            }
        }
        if let Some(scene) = scene {
            platforms.extend(scene.platforms(desk, headroom_cm));
        }
        World { desk: desk.clone(), platforms, headroom_cm, bounds, icons: Vec::new(), trees: Vec::new(), sprouts: Vec::new() }
    }

    /// Show her the desktop icons: only those that are free to see.
    pub fn set_icons(&mut self, icons: &[Icon]) {
        self.icons = icons.iter().filter(|i| self.monitor_at(i.rect.center()).is_some() && !self.covered(&i.rect, usize::MAX)).copied().collect();
    }

    /// Give her the trees that are grown and still beside the window they grew for: each adds
    /// its branch as a surface. A tree that is half grown, fading, or whose window moved or
    /// closed adds nothing, so no way leads over it.
    pub fn set_trees(&mut self, trees: &[crate::tree::Tree]) {
        self.platforms.retain(|p| !matches!(p.surface, Surface::Tree(_)));
        self.trees.clear();
        self.sprouts = trees.iter().filter(|t| !t.dying && !t.grown() && t.growth > 0.03).cloned().collect();
        for t in trees {
            if !t.grown() || !self.desk.windows.iter().any(|w| w.id == t.window && w.rect == t.rect) || t.monitor >= self.desk.monitors.len() {
                continue;
            }
            let (x0, x1) = t.branch();
            self.platforms.push(Platform { y: t.top, x0, x1, surface: Surface::Tree(t.id), monitor: t.monitor, z: usize::MAX, still: 1e6, busy: false });
            self.trees.push(t.clone());
        }
    }

    /// The free icon with this id.
    pub fn icon(&self, id: u32) -> Option<&Icon> {
        self.icons.iter().find(|i| i.id == id)
    }

    /// Where she stands to be next to an icon: the level of its foot, and the surface already
    /// there, if one is close enough (otherwise [`World::add_perch`] makes one).
    pub fn level_by(&self, icon: &Icon) -> (f32, Option<usize>) {
        let s = self.scale_at(icon.rect.center());
        let x = icon.rect.center().x;
        let there = self
            .platforms
            .iter()
            .position(|p| !matches!(p.surface, Surface::Icon(_)) && x >= p.x0 && x <= p.x1 && (p.y - icon.rect.b).abs() <= 12.0 * s);
        match there {
            Some(i) => (self.platforms[i].y, Some(i)),
            None => (icon.rect.b, None),
        }
    }

    /// A little ledge at the foot of an icon, wide enough to stand beside it.
    pub fn add_perch(&mut self, id: u32) {
        let Some(icon) = self.icon(id).copied() else { return };
        if self.level_by(&icon).1.is_some() {
            return;
        }
        let Some(monitor) = self.monitor_at(icon.rect.center()) else { return };
        let m = &self.desk.monitors[monitor];
        let wide = 30.0 * m.scale;
        let (x0, x1) = ((icon.rect.l - wide).max(m.rect.l), (icon.rect.r + wide).min(m.rect.r));
        self.platforms.push(Platform { y: icon.rect.b, x0, x1, surface: Surface::Icon(id), monitor, z: usize::MAX, still: 1e6, busy: false });
    }

    pub fn monitor_at(&self, p: V2) -> Option<usize> {
        self.desk.monitors.iter().position(|m| m.rect.contains(p))
    }

    /// Scale (px per cm) at a point.
    pub fn scale_at(&self, p: V2) -> f32 {
        let m = self.monitor_at(p).or_else(|| self.nearest_monitor(p)).unwrap_or(0);
        self.desk.monitors.get(m).map(|m| m.scale).unwrap_or(2.4)
    }

    pub fn nearest_monitor(&self, p: V2) -> Option<usize> {
        let mut best = (f32::MAX, None);
        for (i, m) in self.desk.monitors.iter().enumerate() {
            let c = v2(p.x.clamp(m.rect.l, m.rect.r), p.y.clamp(m.rect.t, m.rect.b));
            let d = (c - p).len();
            if d < best.0 {
                best = (d, Some(i));
            }
        }
        best.1
    }

    /// The platform under a point: the nearest surface at or below `p`; if there is none, the
    /// nearest one at most `tol` pixels above it.
    pub fn platform_below(&self, p: V2, tol: f32) -> Option<usize> {
        let mut below: Option<(f32, usize)> = None;
        let mut above: Option<(f32, usize)> = None;
        for (i, pl) in self.platforms.iter().enumerate() {
            if p.x < pl.x0 - 1.0 || p.x > pl.x1 + 1.0 {
                continue;
            }
            let d = pl.y - p.y;
            if d >= 0.0 {
                if below.is_none_or(|b| d < b.0) {
                    below = Some((d, i));
                }
            } else if d >= -tol && above.is_none_or(|b| d > b.0) {
                above = Some((d, i));
            }
        }
        below.or(above).map(|b| b.1)
    }

    /// The platform the cat stands on at `p` (feet within a few pixels).
    pub fn platform_at(&self, p: V2) -> Option<usize> {
        self.platform_below(p, 3.0).filter(|&i| (self.platforms[i].y - p.y).abs() <= 3.0)
    }

    /// Is any part of this rectangle covered by a window in front of window index `z`
    /// (or by any window when `z` is the floor)?
    pub fn covered(&self, r: &Rect, z: usize) -> bool {
        let n = z.min(self.desk.windows.len());
        self.desk.windows[..n].iter().any(|w| w.rect.intersects(r))
    }

    /// The window under a screen point (topmost first).
    pub fn window_at(&self, p: V2) -> Option<&Window> {
        self.desk.windows.iter().find(|w| w.rect.contains(p))
    }

    pub fn foreground(&self) -> Option<&Window> {
        self.desk.windows.iter().find(|w| w.foreground)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn desk() -> Desk {
        Desk {
            monitors: vec![
                Monitor { rect: Rect::new(0.0, 0.0, 1920.0, 1080.0), work: Rect::new(0.0, 0.0, 1920.0, 1040.0), scale: 2.4 },
                Monitor { rect: Rect::new(1920.0, 100.0, 3200.0, 1124.0), work: Rect::new(1920.0, 100.0, 3200.0, 1124.0), scale: 2.0 },
            ],
            windows: vec![
                Window { id: 1, rect: Rect::new(300.0, 500.0, 1100.0, 900.0), foreground: true, caption: 31.0, still: 3.0 },
                Window { id: 2, rect: Rect::new(800.0, 300.0, 1600.0, 800.0), foreground: false, caption: 31.0, still: 600.0 },
                Window { id: 3, rect: Rect::new(0.0, 0.0, 1920.0, 1040.0), foreground: false, caption: 31.0, still: 600.0 },
            ],
        }
    }

    #[test]
    fn platforms_from_windows_and_taskbars() {
        let w = World::build(&desk(), 32.0);
        let floors: Vec<_> = w.platforms.iter().filter(|p| p.surface == Surface::Floor).collect();
        assert_eq!(floors.len(), 2);
        assert!(!floors[0].busy);
        assert_eq!(floors[0].y, 1040.0);
        assert_eq!(floors[1].y, 1124.0);
        // Window 1 is in front: its top is complete except the caption buttons.
        let w1: Vec<_> = w.platforms.iter().filter(|p| p.surface == Surface::Window(1)).collect();
        assert_eq!(w1.len(), 1);
        assert_eq!(w1[0].x0, 300.0);
        assert!(w1[0].x1 < 1100.0 - 100.0);
        assert!(w1[0].busy);
        // Window 2's top is free (window 1 is below its edge and the headroom).
        let w2: Vec<_> = w.platforms.iter().filter(|p| p.surface == Surface::Window(2)).collect();
        assert_eq!(w2.len(), 1);
        // The maximised window has no platform.
        assert!(!w.platforms.iter().any(|p| p.surface == Surface::Window(3)));
        // Finding the surface below a point.
        let i = w.platform_below(v2(500.0, 450.0), 5.0).unwrap();
        assert_eq!(w.platforms[i].surface, Surface::Window(1));
        let i = w.platform_below(v2(200.0, 450.0), 5.0).unwrap();
        assert_eq!(w.platforms[i].surface, Surface::Floor);
    }

    #[test]
    fn windows_in_front_cut_edges() {
        let mut d = desk();
        // Window 4 in front of window 2's top edge, in the middle.
        d.windows.insert(0, Window { id: 4, rect: Rect::new(1100.0, 200.0, 1300.0, 600.0), foreground: false, caption: 31.0, still: 9.0 });
        let w = World::build(&d, 32.0);
        let w2: Vec<_> = w.platforms.iter().filter(|p| p.surface == Surface::Window(2)).collect();
        assert_eq!(w2.len(), 2, "{w2:?}");
        assert!(w2[0].x1 <= 1100.0 && w2[1].x0 >= 1300.0);
    }
}
