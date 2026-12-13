//! The growing tree (#34): for a window that floats too high even for her big jump. A tree
//! sprouts on the ground beside the window, grows to the height of its top in about five
//! minutes, and then she can climb the trunk, sit on the branch near the window's top edge and
//! jump across. It is plain data: the planner only sees the branch (a [`Surface::Tree`]
//! platform) once the tree is grown, the host only draws it, in the cat's own click-through
//! overlay. It never touches a window, an icon or a file.
//!
//! A tree is planted only for a window that stays high and still for a while and that she cannot
//! reach otherwise, at most two at a time. It fades away when the window moves or closes, when
//! nobody used it for a long time, or a while after she used it.

use crate::math::*;
use crate::raster::Image;
use crate::rng::Rng;
use crate::world::{Rect, Surface, World};

/// From this growth on the branch is a surface she may use.
pub const FULL: f32 = 0.97;
/// About how long a tree takes from sprout to the height of the window.
pub const GROW_SECS: f32 = 300.0;
/// Trees at the same time.
pub const MAX_TREES: usize = 2;
/// A window must have been still this long before a tree is planted for it (seconds).
pub const STILL_NEEDED: f32 = 60.0;
/// How long a tree takes to fade away.
pub const FADE_SECS: f32 = 3.0;
/// A grown tree nobody used stays this long; one she used stays a shorter while after her last visit.
const LIFE_SECS: f32 = 900.0;
const AFTER_USE: f32 = 150.0;
/// A window whose tree died because it moved gets no new tree for this long.
const BAN_SECS: f32 = 600.0;
/// How often she looks for a window that needs a tree.
const LOOK_EVERY: f32 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeKind {
    Oak,
    Pine,
    Beanstalk,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tree {
    pub id: u32,
    /// The window it grew for, and where that window was then: if it moves, the tree goes.
    pub window: u64,
    pub rect: Rect,
    pub kind: TreeKind,
    /// The trunk's x, the ground at its foot and the branch's height (screen pixels).
    pub x: f32,
    pub base: f32,
    pub top: f32,
    /// The branch points right (+1) or left (−1), towards the window.
    pub dir: f32,
    /// Length of the branch from the trunk (pixels).
    pub len: f32,
    pub scale: f32,
    pub monitor: usize,
    /// 0 sprout … 1 full height. Only a tree that has grown enough is a surface.
    pub growth: f32,
    /// 1 solid … 0 gone, while it fades away.
    pub fade: f32,
    pub dying: bool,
    pub grow_secs: f32,
    pub seed: u32,
    /// She has been on its branch.
    pub used: bool,
    /// Seconds since it was last used (or since it was full).
    pub idle: f32,
}

impl Tree {
    /// Grown enough, and not on its way out: the branch is a surface.
    pub fn grown(&self) -> bool {
        !self.dying && self.growth >= FULL && self.fade >= 1.0
    }

    /// The span of the branch (a stretch of the surface she sits on).
    pub fn branch(&self) -> (f32, f32) {
        let (a, b) = (self.x + self.dir * 4.0 * self.scale, self.x + self.dir * self.len);
        (a.min(b), a.max(b))
    }

    /// Where the picture lies on the screen, with room for the crown and the branch.
    pub fn bounds(&self) -> Rect {
        let s = self.scale;
        let (l, r) = (self.x - 62.0 * s - if self.dir < 0.0 { self.len } else { 0.0 }, self.x + 62.0 * s + if self.dir > 0.0 { self.len } else { 0.0 });
        Rect::new(l, self.top - 95.0 * s, r, self.base + 3.0 * s)
    }

    /// Colour at a screen point, or nothing (see [`Tree::draw`]).
    fn sample(&self, px: f32, py: f32) -> Option<[u8; 3]> {
        let s = self.scale;
        let g = self.growth.clamp(0.0, 1.0);
        let c = smooth01((g - 0.12) / 0.88);
        let total = (self.base - self.top).max(1.0);
        let h_now = (g * total).max(7.0 * s);
        let tip = self.base - h_now;
        let noise = |a: f32, b: f32| -> f32 { (hash((a / s * 0.5) as i32, (b / s * 0.5) as i32, self.seed) % 100) as f32 / 100.0 };
        let wavy = if self.kind == TreeKind::Beanstalk { ((self.base - py) / (38.0 * s) * TAU + self.seed as f32).sin() * 2.2 * s * g.sqrt() } else { 0.0 };
        let mut out: Option<[u8; 3]> = None;
        // The trunk.
        let ty = self.base - py;
        if py <= self.base + 1.0 && py >= tip {
            let frac = (ty / total).clamp(0.0, 1.0);
            let hw = match self.kind {
                TreeKind::Beanstalk => (1.6 + 1.5 * g) * s,
                TreeKind::Pine => (1.8 + 3.2 * g) * (1.0 - 0.5 * frac) * s,
                TreeKind::Oak => (2.0 + 4.0 * g) * (1.0 - 0.4 * frac) * s,
            } + (1.0 - (ty / (14.0 * s)).clamp(0.0, 1.0)) * 2.2 * s;
            let d = (px - (self.x + wavy)) / hw;
            if d.abs() <= 1.0 {
                let n = noise(px, py);
                out = Some(match self.kind {
                    TreeKind::Beanstalk => {
                        if d < -0.35 {
                            [104, 188, 90]
                        } else if d > 0.4 {
                            [52, 122, 62]
                        } else {
                            [74, 156, 74]
                        }
                    }
                    _ => {
                        let k: i32 = if d < -0.45 { 14 } else if d > 0.45 { -18 } else { 0 };
                        let (r, gr, b) = if self.kind == TreeKind::Pine { (92, 62, 42) } else { (108, 76, 46) };
                        let dark = (n * 14.0) as i32;
                        [(r + k - dark).clamp(0, 255) as u8, (gr + k - dark).clamp(0, 255) as u8, (b + k - dark).clamp(0, 255) as u8]
                    }
                });
            }
        }
        // The branch the cat sits on: its top is the surface, `top`.
        let grown_branch = smooth01((g - 0.55) / 0.45);
        if grown_branch > 0.0 {
            let bl = self.len * grown_branch;
            let along = (px - self.x) * self.dir;
            if along >= 0.0 && along <= bl {
                let thick = lerp(5.0, 2.8, along / self.len.max(1.0)) * s;
                if py >= self.top && py <= self.top + thick {
                    out = Some(match self.kind {
                        TreeKind::Beanstalk => [86, 170, 80],
                        TreeKind::Pine => [52, 100, 62],
                        TreeKind::Oak => {
                            if py < self.top + thick * 0.4 {
                                [124, 90, 56]
                            } else {
                                [92, 64, 40]
                            }
                        }
                    });
                }
            }
        }
        // Foliage, never above the surface she stands on.
        if c > 0.0 && py <= self.top + 2.0 * s {
            if let Some(col) = self.foliage(px, py, c, tip, noise(px, py)) {
                out = Some(col);
            }
        }
        out
    }

    fn foliage(&self, px: f32, py: f32, c: f32, tip: f32, n: f32) -> Option<[u8; 3]> {
        let s = self.scale;
        let d = self.dir;
        let shade = |lit: f32| -> [u8; 3] {
            let l = (lit + (n - 0.5) * 0.35).clamp(0.0, 1.0);
            let (dark, light) = ([40.0, 98.0, 52.0], [112.0, 184.0, 92.0]);
            [lerp(dark[0], light[0], l) as u8, lerp(dark[1], light[1], l) as u8, lerp(dark[2], light[2], l) as u8]
        };
        let blob = |cx: f32, cy: f32, r: f32| -> Option<[u8; 3]> {
            let (dx, dy) = ((px - cx) / r, (py - cy) / r);
            let q = dx * dx + dy * dy;
            // Lumpy edge.
            if q <= 1.0 - 0.18 * (n - 0.3).max(0.0) {
                Some(shade(0.55 - dx * 0.25 * d - dy * 0.45))
            } else {
                None
            }
        };
        match self.kind {
            TreeKind::Oak => {
                let top = tip.max(self.top - 6.0 * s);
                // The crown, and tufts along the trunk.
                let mut out = blob(self.x + d * 12.0 * s, top - 30.0 * s * c, 34.0 * s * c).or_else(|| blob(self.x - d * 24.0 * s, top - 14.0 * s * c, 25.0 * s * c)).or_else(|| blob(self.x + d * 36.0 * s, top - 14.0 * s * c, 20.0 * s * c));
                if out.is_none() {
                    let mut k = 0;
                    while k < 8 {
                        let y = self.base - (50.0 + 52.0 * k as f32) * s;
                        if y < tip + 10.0 * s {
                            break;
                        }
                        let side = if k % 2 == 0 { d } else { -d };
                        out = blob(self.x + side * 12.0 * s, y, 11.0 * s * c);
                        if out.is_some() {
                            break;
                        }
                        k += 1;
                    }
                }
                out
            }
            TreeKind::Pine => {
                // Tiers of needles, widest at the bottom.
                for k in 0..5 {
                    let apex = tip.max(self.top - 70.0 * s) + (k as f32) * 15.0 * s - 6.0 * s * (1.0 - c);
                    let hw = (10.0 + 5.0 * k as f32) * s * c;
                    let f = (py - apex) / (26.0 * s);
                    if (0.0..=1.0).contains(&f) && (px - self.x).abs() <= hw * f {
                        return Some(shade(0.5 - (px - self.x) / hw.max(1.0) * 0.3 * d - f * 0.3 + if k % 2 == 0 { 0.0 } else { 0.1 }));
                    }
                }
                None
            }
            TreeKind::Beanstalk => {
                // Big leaves along the stem.
                let mut k = 0;
                while k < 9 {
                    let y = self.base - (40.0 + 46.0 * k as f32) * s;
                    if y < tip + 6.0 * s {
                        break;
                    }
                    let side = if k % 2 == 0 { d } else { -d };
                    let wave = ((self.base - y) / (38.0 * s) * TAU + self.seed as f32).sin() * 2.2 * s * self.growth.sqrt();
                    let (cx, cy) = (self.x + wave + side * 13.0 * s * c, y - 3.0 * s);
                    let (dx, dy) = ((px - cx) / (14.0 * s * c.max(0.05)), (py - cy) / (5.5 * s * c.max(0.05)));
                    if dx * dx + dy * dy <= 1.0 {
                        return Some(if dy.abs() < 0.12 { [150, 214, 120] } else { shade(0.65 - dy * 0.4) });
                    }
                    k += 1;
                }
                // A little crown of leaves at the top.
                let (dx, dy) = ((px - self.x) / (13.0 * s * c.max(0.05)), (py - (tip.max(self.top - 8.0 * s) - 8.0 * s * c)) / (9.0 * s * c.max(0.05)));
                if dx * dx + dy * dy <= 1.0 {
                    return Some(shade(0.7 - dy * 0.3));
                }
                None
            }
        }
    }

    /// Draw the tree in big pixels of `zoom` screen pixels (the look of the pixel cat) into
    /// `img`, which is [`Tree::bounds`] large; returns the screen position of its top left.
    pub fn draw(&self, zoom: usize, img: &mut Image) -> (i32, i32) {
        let zoom = zoom.max(1);
        let b = self.bounds();
        let (cols, rows) = ((b.w() / zoom as f32).ceil() as usize, (b.h() / zoom as f32).ceil() as usize);
        *img = Image::new(cols * zoom, rows * zoom);
        for cy in 0..rows {
            for cx in 0..cols {
                let (px, py) = (b.l + (cx as f32 + 0.5) * zoom as f32, b.t + (cy as f32 + 0.5) * zoom as f32);
                let Some([r, g, bl]) = self.sample(px, py) else { continue };
                for y in cy * zoom..(cy + 1) * zoom {
                    let row = y * img.w;
                    for x in cx * zoom..(cx + 1) * zoom {
                        img.px[(row + x) * 4..(row + x) * 4 + 4].copy_from_slice(&[bl, g, r, 255]);
                    }
                }
            }
        }
        (b.l as i32, b.t as i32)
    }
}

fn hash(a: i32, b: i32, seed: u32) -> u32 {
    let mut h = (a as u32).wrapping_mul(0x9E37_79B1) ^ (b as u32).wrapping_mul(0x85EB_CA77) ^ seed.wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^ (h >> 12)
}

/// The trees of the desktop: planting, growing and fading. The cat owns one; the world only
/// ever sees the grown ones (see [`World::set_trees`]).
#[derive(Clone, Debug)]
pub struct Grove {
    pub trees: Vec<Tree>,
    next: u32,
    rng: Rng,
    look: f32,
    banned: Vec<(u64, f32)>,
}

impl Grove {
    pub fn new(seed: u64) -> Grove {
        Grove { trees: Vec::new(), next: 1, rng: Rng::new(seed ^ 0x7233), look: LOOK_EVERY, banned: Vec::new() }
    }

    /// Time to look for a window that needs a tree (pass the reachability of the platforms to
    /// [`Grove::step`] then).
    pub fn due(&self) -> bool {
        self.look <= 0.0 && self.trees.iter().filter(|t| !t.dying).count() < MAX_TREES
    }

    /// Advance by `dt`. `reach`: which platforms of `w` she can get to by herself (only needed
    /// when [`Grove::due`]); `on`: the surface she stands on; `enabled`: trees are wanted.
    /// Returns whether the set of grown trees changed: then the world must be rebuilt.
    pub fn step(&mut self, dt: f32, w: &World, reach: Option<&[bool]>, on: Option<Surface>, enabled: bool) -> bool {
        let mut changed = false;
        let count = self.trees.len();
        self.look -= dt;
        for b in &mut self.banned {
            b.1 -= dt;
        }
        self.banned.retain(|b| b.1 > 0.0);
        let mut moved = Vec::new();
        for t in &mut self.trees {
            let was = t.grown();
            let window_ok = w.desk.windows.iter().any(|x| x.id == t.window && x.rect == t.rect);
            if !t.dying && (!enabled || !window_ok) {
                t.dying = true;
                if !window_ok {
                    moved.push(t.window);
                }
            }
            if t.dying {
                t.fade = (t.fade - dt / FADE_SECS).max(0.0);
            } else {
                t.growth = (t.growth + dt / t.grow_secs).min(1.0);
                if t.growth >= FULL {
                    match on {
                        Some(Surface::Tree(id)) if id == t.id => {
                            t.used = true;
                            t.idle = 0.0;
                        }
                        Some(Surface::Window(id)) if t.used && id == t.window => t.idle = 0.0,
                        _ => t.idle += dt,
                    }
                    if t.idle > if t.used { AFTER_USE } else { LIFE_SECS } {
                        t.dying = true;
                    }
                }
            }
            changed |= was != t.grown();
        }
        for id in moved {
            self.banned.push((id, BAN_SECS));
        }
        self.trees.retain(|t| t.fade > 0.0);
        changed |= count != self.trees.len();
        if self.look <= 0.0 && self.trees.iter().filter(|t| !t.dying).count() < MAX_TREES {
            if !enabled {
                self.look = LOOK_EVERY;
            } else if let Some(reach) = reach {
                // (Without `reach` she is due and the caller supplies it on the next frame.)
                self.look = LOOK_EVERY;
                self.plant(w, reach);
                changed |= count != self.trees.len();
            }
        }
        changed
    }

    /// Everything fades: the cat is gone or trees were switched off.
    pub fn clear(&mut self) {
        for t in &mut self.trees {
            t.dying = true;
        }
    }

    fn plant(&mut self, w: &World, reach: &[bool]) {
        let mut cands: Vec<Tree> = Vec::new();
        for (i, p) in w.platforms.iter().enumerate() {
            let Surface::Window(id) = p.surface else { continue };
            if reach.get(i).copied().unwrap_or(true) || p.still < STILL_NEEDED || p.busy || self.trees.iter().any(|t| t.window == id) || self.banned.iter().any(|b| b.0 == id) || cands.iter().any(|t| t.window == id) {
                continue;
            }
            // Any piece of the window's top counts as reached: leave it be then.
            if w.platforms.iter().enumerate().any(|(j, q)| q.surface == p.surface && reach.get(j).copied().unwrap_or(false)) {
                continue;
            }
            if let Some(t) = self.layout(w, i) {
                cands.push(t);
            }
        }
        if cands.is_empty() {
            return;
        }
        let k = self.rng.below(cands.len());
        let mut t = cands.swap_remove(k);
        t.id = self.next;
        self.next += 1;
        self.trees.push(t);
    }

    /// Where a tree for the window top `i` would stand, or `None` if there is no room for it.
    fn layout(&mut self, w: &World, i: usize) -> Option<Tree> {
        let p = &w.platforms[i];
        let Surface::Window(id) = p.surface else { return None };
        let win = w.desk.windows.iter().find(|x| x.id == id)?;
        let m = w.desk.monitors.get(p.monitor)?;
        let s = m.scale;
        let mut opts: Vec<(f32, f32, f32, f32)> = Vec::new();
        for dir in [1.0f32, -1.0] {
            // The side of the window's top edge she would jump from.
            let xe = if dir > 0.0 { p.x0 } else { p.x1 };
            let x = if dir > 0.0 { xe - 70.0 * s } else { (win.rect.r + 40.0 * s).max(xe + 70.0 * s) };
            if x < m.rect.l + 30.0 * s || x > m.rect.r - 30.0 * s {
                continue;
            }
            let top = p.y + 40.0 * s;
            let Some(floor) = w.platforms.iter().find(|f| f.surface == Surface::Floor && f.monitor == p.monitor && x >= f.x0 && x <= f.x1) else { continue };
            let len = (x - xe).abs() - 25.0 * s;
            if floor.y - top < 90.0 * s || len < 30.0 * s {
                continue;
            }
            // The branch must lie in the open (no window in front of it).
            let (a, b) = (x + dir * 4.0 * s, x + dir * len);
            if w.covered(&Rect::new(a.min(b), top - 36.0 * s, a.max(b), top + 4.0 * s), usize::MAX) {
                continue;
            }
            opts.push((dir, x, len, floor.y));
        }
        if opts.is_empty() {
            return None;
        }
        let (dir, x, len, base) = opts[self.rng.below(opts.len())];
        let kind = [TreeKind::Oak, TreeKind::Pine, TreeKind::Beanstalk][self.rng.below(3)];
        Some(Tree {
            id: 0,
            window: id,
            rect: win.rect,
            kind,
            x,
            base,
            top: p.y + 40.0 * s,
            dir,
            len,
            scale: s,
            monitor: p.monitor,
            growth: 0.0,
            fade: 1.0,
            dying: false,
            grow_secs: GROW_SECS * self.rng.range(0.9, 1.1),
            seed: self.rng.u32(),
            used: false,
            idle: 0.0,
        })
    }

    /// The trees for [`World::set_trees`]: it picks the grown ones as surfaces and keeps the
    /// young ones as something to look at.
    pub fn all(&self) -> Vec<Tree> {
        self.trees.clone()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::nav::{Graph, Reach};
    use crate::world::*;

    /// A desk with a window that floats 780 px above the taskbar: nothing under it.
    pub fn high_desk() -> Desk {
        Desk {
            monitors: vec![Monitor { rect: Rect::new(0.0, 0.0, 1920.0, 1080.0), work: Rect::new(0.0, 0.0, 1920.0, 1040.0), scale: 2.4 }],
            windows: vec![Window { id: 5, rect: Rect::new(900.0, 150.0, 1500.0, 330.0), foreground: false, caption: 31.0, still: 600.0 }],
        }
    }

    fn reach_of(w: &World) -> Vec<bool> {
        let g = Graph::build(w, Reach::default());
        let floor = w.platforms.iter().position(|p| p.surface == Surface::Floor).unwrap();
        g.reachable(w.platforms.len(), floor)
    }

    /// A tree planted for the high window and grown to `growth`.
    pub fn planted(w: &World, growth: f32) -> Tree {
        let mut grove = Grove::new(3);
        let reach = reach_of(w);
        grove.look = 0.0;
        grove.step(0.1, w, Some(&reach), None, true);
        let mut t = grove.trees.pop().expect("a tree is planted");
        t.growth = growth;
        t
    }

    #[test]
    fn a_tree_is_planted_only_for_a_window_she_cannot_reach_and_that_stays_still() {
        let w = World::build(&high_desk(), 32.0);
        let reach = reach_of(&w);
        let win = w.platforms.iter().position(|p| p.surface == Surface::Window(5)).unwrap();
        assert!(!reach[win], "nothing beneath it");
        let mut grove = Grove::new(1);
        grove.look = 0.0;
        grove.step(0.1, &w, Some(&reach), None, true);
        assert_eq!(grove.trees.len(), 1);
        let t = &grove.trees[0];
        assert_eq!(t.window, 5);
        assert!(!t.grown(), "a sprout is no surface");
        assert!(t.base > t.top && t.dir != 0.0);
        // A window that was just moved gets none.
        let mut d = high_desk();
        d.windows[0].still = 5.0;
        let w2 = World::build(&d, 32.0);
        let mut g2 = Grove::new(1);
        g2.look = 0.0;
        g2.step(0.1, &w2, Some(&reach_of(&w2)), None, true);
        assert!(g2.trees.is_empty());
        // Nor when trees are switched off.
        let mut g3 = Grove::new(1);
        g3.look = 0.0;
        g3.step(0.1, &w, Some(&reach), None, false);
        assert!(g3.trees.is_empty());
    }

    #[test]
    fn it_grows_in_about_five_minutes_and_only_then_is_a_surface() {
        let w = World::build(&high_desk(), 32.0);
        let mut grove = Grove::new(2);
        grove.look = 0.0;
        grove.step(0.1, &w, Some(&reach_of(&w)), None, true);
        let mut grown_at = None;
        let mut t = 0.0;
        while t < 400.0 {
            let changed = grove.step(1.0, &w, None, None, true);
            t += 1.0;
            if changed && grown_at.is_none() {
                grown_at = Some(t);
            }
            if grown_at.is_none() {
                assert!(!grove.trees[0].grown());
            }
        }
        let at = grown_at.expect("it grew");
        assert!((250.0..=340.0).contains(&at), "{at}");
        assert_eq!(grove.trees.iter().filter(|t| t.grown()).count(), 1);
    }

    #[test]
    fn at_most_two_trees_and_they_fade_when_the_window_moves() {
        let mut d = high_desk();
        d.windows[0].rect = Rect::new(900.0, 150.0, 1300.0, 330.0);
        for (i, x) in [450.0, 1600.0].iter().enumerate() {
            d.windows.push(Window { id: 10 + i as u64, rect: Rect::new(*x, 100.0 + i as f32 * 20.0, *x + 220.0, 300.0 + i as f32 * 20.0), foreground: false, caption: 31.0, still: 600.0 });
        }
        let w = World::build(&d, 32.0);
        let mut grove = Grove::new(5);
        for _ in 0..10 {
            grove.look = 0.0;
            grove.step(0.1, &w, Some(&reach_of(&w)), None, true);
        }
        assert_eq!(grove.trees.len(), MAX_TREES, "three high windows, at most two trees");
        // The window of the first moves: it fades and is gone after a few seconds.
        let first = grove.trees[0].window;
        let mut moved = d.clone();
        moved.windows.iter_mut().find(|x| x.id == first).unwrap().rect.l += 40.0;
        moved.windows.iter_mut().find(|x| x.id == first).unwrap().rect.r += 40.0;
        let w2 = World::build(&moved, 32.0);
        grove.step(0.5, &w2, None, None, true);
        assert!(grove.trees.iter().any(|t| t.window == first && t.dying && t.fade < 1.0));
        for _ in 0..8 {
            grove.step(0.5, &w2, None, None, true);
        }
        assert!(grove.trees.iter().all(|t| t.window != first));
    }

    #[test]
    fn draws_something_that_grows_taller() {
        let w = World::build(&high_desk(), 32.0);
        let mut t = planted(&w, 0.2);
        let mut img = Image::default();
        let count = |img: &Image| img.px.chunks_exact(4).filter(|p| p[3] > 0).count();
        t.draw(5, &mut img);
        let young = count(&img);
        assert!(young > 0);
        for kind in [TreeKind::Oak, TreeKind::Pine, TreeKind::Beanstalk] {
            t.kind = kind;
            t.growth = 1.0;
            t.draw(5, &mut img);
            assert!(count(&img) > young, "{kind:?}");
        }
    }

    #[test]
    fn the_cat_plants_grows_and_climbs_a_tree_to_a_high_window() {
        use crate::sim::{Cat, Input, Settings};
        let (mut reached, mut looked) = (0, 0);
        for seed in [1u64, 2, 3] {
            let desk = high_desk();
            let mut input = Input { now: 1_700_000_000.0, hour: 13.0, day: 1, cursor: v2(1850.0, 1000.0), keys: 1000.0, idle: 20.0, ..Default::default() };
            let mut cat = Cat::new(Settings { seed, trees: true, ..Settings::default() }, &desk, None, input.now);
            cat.needs.energy = 0.9;
            let (mut grown, mut sniffed, mut up) = (false, false, false);
            for i in 0..(1500 * 4) {
                input.now += 0.25;
                input.idle = 20.0;
                cat.update(0.25, &input);
                grown |= cat.world().platforms.iter().any(|p| matches!(p.surface, Surface::Tree(_)));
                sniffed |= cat.activity() == crate::brain::Kind::SniffTree;
                up |= cat.body.surface == Some(Surface::Window(5));
                // Now and then she is asked to go somewhere.
                if grown && i % 120 == 0 && !up {
                    cat.suggest(crate::brain::Kind::Explore);
                }
            }
            assert!(grown, "seed {seed}: the tree grew");
            assert!(cat.trees().len() <= MAX_TREES);
            reached += up as u32;
            looked += sniffed as u32;
        }
        assert!(reached >= 1, "she got up to the high window at least once");
        assert!(looked >= 1, "she looked at a tree now and then");
    }
}
