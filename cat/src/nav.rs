//! Finding a way across the desktop: links between platforms (walk across, jump up or down,
//! climb a window's side) and a shortest path over them.

use crate::world::{Surface, World};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkKind {
    /// Same height, touching: just walk on.
    Walk,
    Jump,
    /// Up a window's side edge (`left` side of the window or not), or down it.
    Climb { left: bool },
    ClimbDown { left: bool },
    /// A big athletic jump up to a window top far above her usual reach: long crouch, flight,
    /// front paws on the edge, a scramble up (she may miss).
    BigJump,
    /// Up the trunk of a grown tree to its branch (`left`: she stands left of the trunk), and down.
    TreeUp { left: bool },
    TreeDown { left: bool },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Link {
    pub from: usize,
    pub to: usize,
    /// Where she leaves `from` and arrives on `to`.
    pub x0: f32,
    pub x1: f32,
    pub kind: LinkKind,
    /// Extra cost (cm-equivalent) besides walking.
    pub cost: f32,
}

/// Movement limits in centimetres.
#[derive(Clone, Copy, Debug)]
pub struct Reach {
    pub up: f32,
    pub down: f32,
    pub across: f32,
    /// The highest big jump (0: none); see [`Reach::for_cat`].
    pub big: f32,
    /// How bold she is (0 shy … 1 bold): a bold cat prefers the big jump, a shy one the tree.
    pub bold: f32,
}

impl Default for Reach {
    fn default() -> Self {
        Reach::for_cat(0.5)
    }
}

impl Reach {
    /// Her limits with this boldness: a bold cat jumps up to 2.5 times the usual height, a shy
    /// one only about 1.6 times.
    pub fn for_cat(bold: f32) -> Reach {
        let bold = bold.clamp(0.0, 1.0);
        Reach { up: 125.0, down: 520.0, across: 150.0, big: 125.0 * (1.6 + 0.9 * bold), bold }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Graph {
    pub links: Vec<Link>,
}

impl Graph {
    pub fn build(w: &World, reach: Reach) -> Graph {
        let mut links = Vec::new();
        let ps = &w.platforms;
        for (a, pa) in ps.iter().enumerate() {
            let s = w.desk.monitors.get(pa.monitor).map(|m| m.scale).unwrap_or(2.4);
            let margin = 9.0 * s;
            for (b, pb) in ps.iter().enumerate() {
                if a == b || !crate::ui::linkable(pa, pb) {
                    continue;
                }
                let dy = pb.y - pa.y; // > 0: b is lower
                // Walking across a seam at the same height.
                if dy.abs() <= 4.0 {
                    if (pa.x1 - pb.x0).abs() <= 4.0 {
                        links.push(Link { from: a, to: b, x0: pa.x1, x1: pb.x0, kind: LinkKind::Walk, cost: 0.0 });
                        continue;
                    }
                    if (pb.x1 - pa.x0).abs() <= 4.0 {
                        links.push(Link { from: a, to: b, x0: pa.x0, x1: pb.x1, kind: LinkKind::Walk, cost: 0.0 });
                        continue;
                    }
                }
                let lo = pa.x0.max(pb.x0);
                let hi = pa.x1.min(pb.x1);
                let up_ok = -dy <= reach.up * s;
                let down_ok = dy <= reach.down * s;
                if !(up_ok && down_ok) {
                    continue;
                }
                let height = dy.abs() / s;
                let cost = 25.0 + height * if dy < 0.0 { 1.2 } else { 0.4 };
                if hi - lo > 2.0 * margin {
                    // Overlapping: jump straight up or down near either end of the overlap
                    // (from the floor onto the top of a window, or down in front of it).
                    let xs = [lo + margin, hi - margin, (lo + hi) * 0.5];
                    for (k, &x) in xs.iter().enumerate() {
                        if k == 2 && hi - lo < 160.0 * s {
                            continue;
                        }
                        let x0 = pa.clamp(x);
                        let x1 = pb.clamp(x + if k == 0 { margin } else if k == 1 { -margin } else { 0.0 });
                        links.push(Link { from: a, to: b, x0, x1, kind: LinkKind::Jump, cost });
                    }
                } else {
                    // A gap: from the nearest ends.
                    let (x0, x1) = if pb.x0 >= pa.x1 - margin { (pa.x1, pb.x0 + margin.min(pb.width() * 0.5)) } else if pb.x1 <= pa.x0 + margin { (pa.x0, pb.x1 - margin.min(pb.width() * 0.5)) } else { continue };
                    let gap = (x1 - x0).abs() / s;
                    if gap > reach.across + if dy > 0.0 { height * 0.3 } else { 0.0 } {
                        continue;
                    }
                    links.push(Link { from: a, to: b, x0, x1, kind: LinkKind::Jump, cost: cost + gap * 0.5 });
                }
            }
        }
        // Climbing up the sides of windows to tops that are too high to jump.
        for (b, pb) in ps.iter().enumerate() {
            let Surface::Window(id) = pb.surface else { continue };
            let Some(win) = w.desk.windows.iter().find(|x| x.id == id) else { continue };
            let s = w.desk.monitors.get(pb.monitor).map(|m| m.scale).unwrap_or(2.4);
            for left in [true, false] {
                let edge = if left { win.rect.l } else { win.rect.r };
                // The platform must reach that end of the window.
                if (left && (pb.x0 - edge).abs() > 2.0) || (!left && (pb.x1 - edge).abs() > 2.0) {
                    continue;
                }
                // The side must be free in front, the cat's width next to it.
                let side = if left { crate::world::Rect::new(edge - 16.0 * s, win.rect.t, edge, win.rect.b) } else { crate::world::Rect::new(edge, win.rect.t, edge + 16.0 * s, win.rect.b) };
                if w.covered(&side, pb.z) {
                    continue;
                }
                for (a, pa) in ps.iter().enumerate() {
                    if a == b || pa.y <= pb.y + reach.up * s * 0.5 {
                        continue;
                    }
                    let x = edge + if left { -6.0 * s } else { 6.0 * s };
                    if x < pa.x0 || x > pa.x1 {
                        continue;
                    }
                    // She can reach the bottom of the side from below.
                    if pa.y - win.rect.b > reach.up * s * 0.8 {
                        continue;
                    }
                    let height = (pa.y - pb.y) / s;
                    let top = if left { pb.x0 + 10.0 * s } else { pb.x1 - 10.0 * s };
                    links.push(Link { from: a, to: b, x0: x, x1: top, kind: LinkKind::Climb { left }, cost: 60.0 + height * 1.5 });
                    links.push(Link { from: b, to: a, x0: top, x1: x, kind: LinkKind::ClimbDown { left }, cost: 70.0 + height * 1.2 });
                }
            }
        }
        big_jump_links(w, reach, &mut links);
        tree_links(w, reach, &mut links);
        Graph { links }
    }

    /// Shortest way from (`from`, `x`) to (`to`, `tx`): the links to take in order, or `None`
    /// if there is no way. An empty list means: just walk.
    pub fn path(&self, w: &World, from: usize, x: f32, to: usize, tx: f32) -> Option<Vec<Link>> {
        if from == to {
            return Some(Vec::new());
        }
        let scale = |p: usize| w.desk.monitors.get(w.platforms[p].monitor).map(|m| m.scale).unwrap_or(2.4);
        let n = self.links.len();
        // Dijkstra over “arrived through link i”.
        let mut dist = vec![f32::INFINITY; n];
        let mut prev = vec![usize::MAX; n];
        let mut done = vec![false; n];
        for (i, l) in self.links.iter().enumerate() {
            if l.from == from {
                dist[i] = (l.x0 - x).abs() / scale(from) + l.cost;
            }
        }
        let mut best: Option<(f32, usize)> = None;
        loop {
            let mut cur = usize::MAX;
            let mut cd = f32::INFINITY;
            for i in 0..n {
                if !done[i] && dist[i] < cd {
                    cd = dist[i];
                    cur = i;
                }
            }
            if cur == usize::MAX || best.is_some_and(|b| cd >= b.0) {
                break;
            }
            done[cur] = true;
            let l = self.links[cur];
            if l.to == to {
                let total = cd + (tx - l.x1).abs() / scale(to);
                if best.is_none_or(|b| total < b.0) {
                    best = Some((total, cur));
                }
                continue;
            }
            for (j, m) in self.links.iter().enumerate() {
                if m.from == l.to && !done[j] {
                    let d = cd + (m.x0 - l.x1).abs() / scale(l.to) + m.cost;
                    if d < dist[j] {
                        dist[j] = d;
                        prev[j] = cur;
                    }
                }
            }
        }
        let (_, mut i) = best?;
        let mut out = vec![self.links[i]];
        while prev[i] != usize::MAX {
            i = prev[i];
            out.push(self.links[i]);
        }
        out.reverse();
        Some(out)
    }

    /// Every platform reachable from `from`.
    pub fn reachable(&self, n_platforms: usize, from: usize) -> Vec<bool> {
        let mut seen = vec![false; n_platforms];
        let mut stack = vec![from];
        while let Some(p) = stack.pop() {
            if p >= n_platforms || seen[p] {
                continue;
            }
            seen[p] = true;
            for l in &self.links {
                if l.from == p && !seen[l.to] {
                    stack.push(l.to);
                }
            }
        }
        seen
    }
}

/// Window tops (or other surfaces) higher than the usual jump but within the big one.
fn big_jump_links(w: &World, reach: Reach, links: &mut Vec<Link>) {
    for (a, pa) in w.platforms.iter().enumerate() {
        let s = w.desk.monitors.get(pa.monitor).map(|m| m.scale).unwrap_or(2.4);
        let margin = 9.0 * s;
        for (b, pb) in w.platforms.iter().enumerate() {
            let rise = pa.y - pb.y;
            if a == b || rise <= reach.up * s || rise > reach.big * s || matches!(pb.surface, Surface::Icon(_)) || !crate::ui::linkable(pa, pb) {
                continue;
            }
            let height = rise / s;
            // Cheap for a bold cat, dear for a shy one.
            let cost = 60.0 + height * (2.4 - 1.6 * reach.bold);
            let (lo, hi) = (pa.x0.max(pb.x0), pa.x1.min(pb.x1));
            if hi - lo > 2.0 * margin {
                let x = (lo + hi) * 0.5;
                links.push(Link { from: a, to: b, x0: pa.clamp(x), x1: pb.clamp(x), kind: LinkKind::BigJump, cost });
            } else {
                let (x0, x1) = if pb.x0 >= pa.x1 - margin { (pa.x1, pb.x0 + margin) } else if pb.x1 <= pa.x0 + margin { (pa.x0, pb.x1 - margin) } else { continue };
                if (x1 - x0).abs() / s <= reach.across * 0.4 {
                    links.push(Link { from: a, to: b, x0, x1: pb.clamp(x1), kind: LinkKind::BigJump, cost: cost + (x1 - x0).abs() / s });
                }
            }
        }
    }
}

/// Up and down the trunk of every grown tree (its branch is a platform, see `World::set_trees`).
fn tree_links(w: &World, reach: Reach, links: &mut Vec<Link>) {
    for t in &w.trees {
        let Some(b) = w.platforms.iter().position(|p| p.surface == Surface::Tree(t.id)) else { continue };
        let s = t.scale;
        let Some(a) = w.platforms.iter().position(|p| !matches!(p.surface, Surface::Tree(_) | Surface::Icon(_)) && (p.y - t.base).abs() <= 3.0 && t.x - 6.0 * s * t.dir >= p.x0 && t.x - 6.0 * s * t.dir <= p.x1) else { continue };
        let height = (t.base - t.top) / s;
        let up = t.x - t.dir * 6.0 * s;
        let top = t.x + t.dir * 14.0 * s;
        let down = t.x + t.dir * 6.0 * s;
        links.push(Link { from: a, to: b, x0: up, x1: top, kind: LinkKind::TreeUp { left: t.dir > 0.0 }, cost: 120.0 + height * (0.5 + 0.8 * reach.bold) });
        links.push(Link { from: b, to: a, x0: down, x1: up, kind: LinkKind::TreeDown { left: t.dir < 0.0 }, cost: 30.0 + height * 0.3 });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::*;

    fn desk() -> Desk {
        Desk {
            monitors: vec![
                Monitor { rect: Rect::new(0.0, 0.0, 1920.0, 1080.0), work: Rect::new(0.0, 0.0, 1920.0, 1040.0), scale: 2.4 },
                Monitor { rect: Rect::new(1920.0, 0.0, 3840.0, 1080.0), work: Rect::new(1920.0, 0.0, 3840.0, 1080.0), scale: 2.4 },
            ],
            windows: vec![
                // Low window: jump up from the floor.
                Window { id: 1, rect: Rect::new(300.0, 800.0, 900.0, 1040.0), foreground: false, caption: 31.0, still: 3.0 },
                // High window: from the low one, or by climbing.
                Window { id: 2, rect: Rect::new(1000.0, 200.0, 1700.0, 1000.0), foreground: false, caption: 31.0, still: 600.0 },
            ],
        }
    }

    #[test]
    fn ways_up_and_across_monitors() {
        let w = World::build(&desk(), 32.0);
        let g = Graph::build(&w, Reach::default());
        let find = |s: Surface| w.platforms.iter().position(|p| p.surface == s).unwrap();
        let floor0 = w.platforms.iter().position(|p| p.surface == Surface::Floor && p.monitor == 0).unwrap();
        let floor1 = w.platforms.iter().position(|p| p.surface == Surface::Floor && p.monitor == 1).unwrap();
        let low = find(Surface::Window(1));
        let high = find(Surface::Window(2));
        // Floor → low window: one jump.
        let p = g.path(&w, floor0, 100.0, low, 500.0).unwrap();
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].kind, LinkKind::Jump);
        // Floor → high window (800 px = 333 cm up): needs a climb.
        let p = g.path(&w, floor0, 100.0, high, 1200.0).unwrap();
        assert!(p.iter().any(|l| matches!(l.kind, LinkKind::Climb { .. })), "{p:?}");
        // Down from the high window: possible.
        assert!(g.path(&w, high, 1200.0, floor0, 100.0).is_some());
        // Floor to the other monitor (40 px lower there): a jump down.
        let p = g.path(&w, floor0, 1800.0, floor1, 2500.0).unwrap();
        assert_eq!(p.len(), 1);
        assert!(g.reachable(w.platforms.len(), floor0).iter().all(|&r| r));
    }

    fn floor_of(w: &World) -> usize {
        w.platforms.iter().position(|p| p.surface == Surface::Floor).unwrap()
    }

    fn top_of(w: &World, id: u64) -> usize {
        w.platforms.iter().position(|p| p.surface == Surface::Window(id)).unwrap()
    }

    /// A window 220 cm up with nothing under it: out of the usual reach, within the big jump.
    fn floating() -> World {
        let mut d = desk();
        d.windows = vec![Window { id: 3, rect: Rect::new(700.0, 512.0, 1300.0, 700.0), foreground: false, caption: 31.0, still: 600.0 }];
        World::build(&d, 32.0)
    }

    #[test]
    fn a_window_with_nothing_beneath_is_reached_by_the_big_jump() {
        let w = floating();
        let (floor, win) = (floor_of(&w), top_of(&w, 3));
        let none = Graph::build(&w, Reach { big: 0.0, ..Reach::default() });
        assert!(!none.reachable(w.platforms.len(), floor)[win], "out of reach without it");
        let g = Graph::build(&w, Reach::default());
        let p = g.path(&w, floor, 200.0, win, 1000.0).expect("a way up");
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].kind, LinkKind::BigJump);
        // Down again is the usual jump or a climb, no big jump needed.
        assert!(g.path(&w, win, 1000.0, floor, 200.0).is_some());
        // A shy cat jumps less high than a bold one.
        assert!(Reach::for_cat(0.0).big < Reach::for_cat(1.0).big);
        assert!((Reach::for_cat(1.0).big / Reach::default().up - 2.5).abs() < 0.01);
    }

    /// The window of the tree tests: 371 cm up, too high even for the big jump.
    fn high() -> (World, crate::tree::Tree) {
        let w = World::build(&crate::tree::tests::high_desk(), 32.0);
        let t = crate::tree::tests::planted(&w, 1.0);
        (w, t)
    }

    #[test]
    fn the_tree_is_used_only_when_fully_grown() {
        let (mut w, mut t) = high();
        let (floor, win) = (floor_of(&w), top_of(&w, 5));
        assert!(!Graph::build(&w, Reach::for_cat(1.0)).reachable(w.platforms.len(), floor)[win], "too high for any jump");
        // Half grown: no surface, no link.
        t.growth = 0.5;
        w.set_trees(&[t.clone()]);
        assert!(!w.platforms.iter().any(|p| matches!(p.surface, Surface::Tree(_))));
        assert!(w.sprouts.len() == 1);
        assert!(!Graph::build(&w, Reach::default()).reachable(w.platforms.len(), floor)[win]);
        // Grown: up the trunk, then across to the window.
        t.growth = 1.0;
        w.set_trees(&[t.clone()]);
        let g = Graph::build(&w, Reach::default());
        let win = top_of(&w, 5);
        let p = g.path(&w, floor, 100.0, win, 1200.0).expect("by tree");
        assert!(matches!(p[0].kind, LinkKind::TreeUp { .. }), "{p:?}");
        assert!(p.iter().any(|l| l.kind == LinkKind::Jump));
        assert!(g.links.iter().any(|l| matches!(l.kind, LinkKind::TreeDown { .. })));
    }

    #[test]
    fn no_way_over_a_removed_or_orphaned_tree() {
        let (mut w, t) = high();
        let floor = floor_of(&w);
        // The tree is gone from the list: nothing left of it.
        w.set_trees(&[]);
        assert!(w.trees.is_empty() && !w.platforms.iter().any(|p| matches!(p.surface, Surface::Tree(_))));
        assert!(!Graph::build(&w, Reach::default()).links.iter().any(|l| matches!(l.kind, LinkKind::TreeUp { .. })));
        // The window moved: its tree is no surface, wherever it still stands in the list.
        let mut d = w.desk.clone();
        d.windows[0].rect.l += 30.0;
        d.windows[0].rect.r += 30.0;
        let mut moved = World::build(&d, 32.0);
        moved.set_trees(&[t.clone()]);
        assert!(moved.trees.is_empty());
        assert!(!Graph::build(&moved, Reach::default()).reachable(moved.platforms.len(), floor)[top_of(&moved, 5)]);
        // Fading: not a surface either.
        let mut fading = t;
        fading.fade = 0.5;
        w.set_trees(&[fading]);
        assert!(w.trees.is_empty());
    }
}
