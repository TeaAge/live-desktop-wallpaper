//! Elements inside other programs as surfaces: the tab strip of a browser, a toolbar, an address
//! bar, a row of buttons.
//!
//! The host reads them from the system's accessibility service, **geometry only**: a rectangle
//! and a role per element, never a name, a text, an address or a value (see `docs/KATZE.md`). This
//! crate gets them as plain data, one [`UiWindow`] per program window, and turns the ones that are
//! worth standing on into platforms ([`World::set_ui`]): wide, thin, stable top edges with room
//! above them, not covered by another window. Nothing here reads anything; the data is only as
//! good as what the host passes, and with none she behaves exactly as before.

use crate::math::*;
use crate::world::*;

/// What kind of element it is. Only the kinds that make a ledge are named.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiRole {
    /// The row that holds the tabs of a browser.
    TabStrip,
    Tab,
    Toolbar,
    Button,
    /// A text box, the address bar.
    Edit,
    /// A bar of controls (a video player's, a status bar).
    ControlBar,
    /// A header or title area.
    Header,
}

impl UiRole {
    /// The big ones come first when there is not room for all.
    fn rank(self) -> u8 {
        match self {
            UiRole::TabStrip | UiRole::Toolbar | UiRole::ControlBar | UiRole::Header | UiRole::Edit => 0,
            UiRole::Tab => 1,
            UiRole::Button => 2,
        }
    }

    /// Wide containers keep their identity when something in them moves sideways.
    fn container(self) -> bool {
        self.rank() == 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiElement {
    /// Screen pixels, as the system gave them.
    pub rect: Rect,
    pub role: UiRole,
}

/// The elements of one program window as they were read, with the window's frame at that time:
/// if the window has moved since, they move with it; if it was resized they are not used until
/// they are read again.
#[derive(Clone, Debug, PartialEq)]
pub struct UiWindow {
    /// The same id as [`Window::id`].
    pub window: u64,
    pub frame: Rect,
    pub elements: Vec<UiElement>,
}

/// At most this many ledges per window and in all: the way-finding looks at every pair.
const MOST_PER_WINDOW: usize = 14;
const MOST: usize = 20;

impl UiWindow {
    /// An id that stays the same while the element stays where it is in its window (and, for the
    /// wide ones, while it only changes its width).
    pub fn id_of(&self, e: &UiElement) -> u64 {
        let rel = |v: f32| (v.round() as i64) as u64;
        let mut h = 0xCBF2_9CE4_8422_2325u64 ^ self.window;
        let mut mix = |v: u64| {
            h = (h ^ v).wrapping_mul(0x0000_0100_0000_01B3);
        };
        mix(e.role as u64 + 1);
        mix(rel((e.rect.t - self.frame.t) / 6.0));
        if !e.role.container() {
            mix(rel((e.rect.l - self.frame.l) / 16.0));
        }
        h
    }
}

/// A browser-like window for tests and the `film` example: a tab strip with tabs, a toolbar with
/// buttons and an address bar, a bookmark bar, and a control bar at the bottom of the page.
pub fn sample_browser(window: u64, frame: Rect) -> UiWindow {
    let (l, t, r, b) = (frame.l, frame.t, frame.r, frame.b);
    let mut elements = vec![UiElement { rect: Rect::new(l + 8.0, t + 8.0, r - 150.0, t + 46.0), role: UiRole::TabStrip }];
    for i in 0..4 {
        let x = l + 12.0 + i as f32 * 190.0;
        elements.push(UiElement { rect: Rect::new(x, t + 14.0, x + 184.0, t + 46.0), role: UiRole::Tab });
    }
    elements.push(UiElement { rect: Rect::new(l, t + 46.0, r, t + 88.0), role: UiRole::Toolbar });
    for i in 0..3 {
        let x = l + 10.0 + i as f32 * 40.0;
        elements.push(UiElement { rect: Rect::new(x, t + 52.0, x + 34.0, t + 84.0), role: UiRole::Button });
    }
    elements.push(UiElement { rect: Rect::new(l + 136.0, t + 52.0, r - 140.0, t + 84.0), role: UiRole::Edit });
    for i in 0..2 {
        let x = r - 130.0 + i as f32 * 40.0;
        elements.push(UiElement { rect: Rect::new(x, t + 52.0, x + 34.0, t + 84.0), role: UiRole::Button });
    }
    elements.push(UiElement { rect: Rect::new(l, t + 88.0, r, t + 118.0), role: UiRole::Header });
    elements.push(UiElement { rect: Rect::new(l + 40.0, b - 70.0, r - 40.0, b - 24.0), role: UiRole::ControlBar });
    UiWindow { window, frame, elements }
}

/// Where an element is now: its rectangle moved along with its window, or `None` if the window
/// is gone or has a different size since the elements were read.
fn placed(desk: &Desk, u: &UiWindow, e: &UiElement) -> Option<(usize, Rect)> {
    let zi = desk.windows.iter().position(|w| w.id == u.window)?;
    let w = &desk.windows[zi];
    if (w.rect.w() - u.frame.w()).abs() > 2.0 || (w.rect.h() - u.frame.h()).abs() > 2.0 {
        return None;
    }
    let (dx, dy) = (w.rect.l - u.frame.l, w.rect.t - u.frame.t);
    Some((zi, Rect::new(e.rect.l + dx, e.rect.t + dy, e.rect.r + dx, e.rect.b + dy)))
}

/// The ids of the elements close to a point (the place the user clicked or types at).
pub fn ids_near(desk: &Desk, ui: &[UiWindow], p: V2, pad: f32) -> Vec<u64> {
    let mut out = Vec::new();
    for u in ui {
        for e in &u.elements {
            if placed(desk, u, e).is_some_and(|(_, r)| r.expand(pad).contains(p)) {
                out.push(u.id_of(e));
            }
        }
    }
    out
}

/// Who may be linked: elements only to their own window (its top and its other elements), and
/// from an element only downwards to anything else (the way down to the page). The planner
/// asks this for every pair.
pub fn linkable(a: &Platform, b: &Platform) -> bool {
    match (a.surface, b.surface) {
        (Surface::Ui(_), Surface::Ui(_)) => a.z == b.z,
        (_, Surface::Ui(_)) => a.z == b.z,
        (Surface::Ui(_), _) => b.y > a.y,
        _ => true,
    }
}

struct Cand {
    id: u64,
    rank: u8,
    y: f32,
    x0: f32,
    x1: f32,
    zi: usize,
    mi: usize,
}

impl World {
    /// Add the ledges of the elements. `stable` are the ids seen in two reads in a row (new
    /// elements wait one read, so that flickering ones never count), `blocked` the ids she must
    /// keep away from (where the user types or clicks).
    pub fn set_ui(&mut self, ui: &[UiWindow], stable: &[u64], blocked: &[u64]) {
        let mut all: Vec<Platform> = Vec::new();
        for u in ui {
            let mut cands: Vec<Cand> = Vec::new();
            for e in &u.elements {
                let id = u.id_of(e);
                if !stable.contains(&id) || blocked.contains(&id) {
                    continue;
                }
                let Some((zi, r)) = placed(&self.desk, u, e) else { continue };
                let win = &self.desk.windows[zi];
                let y = r.t;
                let Some(mi) = self.monitor_at(v2(r.center().x.clamp(win.rect.l, win.rect.r - 1.0), y + 1.0)) else { continue };
                let m = &self.desk.monitors[mi];
                let s = m.scale;
                let head = self.headroom_cm * s;
                let (min_w, max_h) = (if e.role.rank() == 2 { 10.0 * s } else { 26.0 * s }, 40.0 * s);
                // Wide enough, thin, not a hair; inside its window and below its edge (the edge
                // is a surface already); room above within the monitor.
                if r.w() < min_w || r.h() > max_h || r.h() < 2.5 * s || y - win.rect.t < 3.0 || y > win.rect.b - 10.0 * s || y - head < m.work.t {
                    continue;
                }
                let mut spans = vec![(r.l.max(win.rect.l).max(m.rect.l), r.r.min(win.rect.r).min(m.rect.r))];
                // The caption buttons are not a place to stand.
                if y < win.rect.t + win.caption * 1.6 {
                    let buttons = (win.caption * 4.2).max(46.0 * 3.0 * s / 2.4);
                    cut(&mut spans, win.rect.r - buttons, win.rect.r + 1.0);
                }
                for o in &self.desk.windows[..zi] {
                    if o.rect.l < win.rect.r && o.rect.r > win.rect.l && o.rect.t < y + 4.0 && o.rect.b > y - head {
                        cut(&mut spans, o.rect.l, o.rect.r);
                    }
                }
                for (x0, x1) in spans {
                    if x1 - x0 >= min_w {
                        cands.push(Cand { id, rank: e.role.rank(), y, x0, x1, zi, mi });
                    }
                }
            }
            cands.sort_by(|a, b| a.rank.cmp(&b.rank).then(a.y.total_cmp(&b.y)).then(a.x0.total_cmp(&b.x0)));
            let mut taken: Vec<Platform> = Vec::new();
            for c in cands {
                if taken.len() >= MOST_PER_WINDOW {
                    break;
                }
                // Another ledge at the same level over the same stretch is the same ledge, also
                // the top of the window itself.
                let same = |p: &Platform| (p.y - c.y).abs() < 3.0 && p.x0 < c.x1 && p.x1 > c.x0 && (p.x1.min(c.x1) - p.x0.max(c.x0)) > 0.3 * (p.x1 - p.x0).min(c.x1 - c.x0);
                if taken.iter().any(same) || self.platforms.iter().any(|p| p.surface == Surface::Window(u.window) && same(p)) {
                    continue;
                }
                let still = self.desk.windows[c.zi].still;
                taken.push(Platform { y: c.y, x0: c.x0, x1: c.x1, surface: Surface::Ui(c.id), monitor: c.mi, z: c.zi, still, busy: false });
            }
            all.extend(taken);
        }
        all.truncate(MOST);
        self.platforms.extend(all);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nav::{Graph, LinkKind, Reach};

    const FLOOR: f32 = 1040.0;

    fn desk() -> Desk {
        Desk {
            monitors: vec![Monitor { rect: Rect::new(0.0, 0.0, 1920.0, 1080.0), work: Rect::new(0.0, 0.0, 1920.0, FLOOR), scale: 2.4 }],
            windows: vec![Window { id: 1, rect: Rect::new(500.0, 300.0, 1500.0, 900.0), foreground: false, caption: 31.0, still: 500.0 }],
        }
    }

    fn browser(d: &Desk) -> UiWindow {
        sample_browser(1, d.windows[0].rect)
    }

    fn all_ids(u: &UiWindow) -> Vec<u64> {
        u.elements.iter().map(|e| u.id_of(e)).collect()
    }

    fn world(d: &Desk, u: &UiWindow, blocked: &[u64]) -> World {
        let mut w = World::build(d, 32.0);
        w.set_ui(std::slice::from_ref(u), &all_ids(u), blocked);
        w
    }

    fn kinds(w: &World) -> Vec<UiRole> {
        let u = browser(&w.desk);
        let mut out = Vec::new();
        for p in &w.platforms {
            if let Surface::Ui(id) = p.surface {
                if let Some(e) = u.elements.iter().find(|e| u.id_of(e) == id) {
                    if !out.contains(&e.role) {
                        out.push(e.role);
                    }
                }
            }
        }
        out
    }

    #[test]
    fn a_browser_makes_ledges_of_several_kinds() {
        let d = desk();
        let w = world(&d, &browser(&d), &[]);
        let ui: Vec<_> = w.platforms.iter().filter(|p| matches!(p.surface, Surface::Ui(_))).collect();
        assert!(ui.len() >= 6, "{ui:?}");
        let k = kinds(&w);
        assert!(k.len() >= 3, "{k:?}");
        assert!(k.contains(&UiRole::TabStrip) && k.contains(&UiRole::Toolbar), "{k:?}");
        // All of them inside the window, with room above them, none at its very edge.
        for p in &ui {
            assert!(p.x0 >= 500.0 && p.x1 <= 1500.0 && p.y > 300.0 && p.y - 77.0 >= 0.0, "{p:?}");
        }
    }

    #[test]
    fn new_tiny_covered_and_blocked_elements_are_left_out() {
        let d = desk();
        let mut u = browser(&d);
        // Tiny, and too tall to be an edge.
        u.elements.push(UiElement { rect: Rect::new(600.0, 400.0, 610.0, 416.0), role: UiRole::Button });
        u.elements.push(UiElement { rect: Rect::new(600.0, 500.0, 1400.0, 880.0), role: UiRole::Toolbar });
        let tiny = u.elements.len() - 2;
        let before = world(&d, &browser(&d), &[]).platforms.len();
        let w = world(&d, &u, &[]);
        assert_eq!(w.platforms.len(), before, "tiny and tall elements add nothing");
        assert!(!w.platforms.iter().any(|p| p.surface == Surface::Ui(u.id_of(&u.elements[tiny]))));
        // Not yet seen twice: nothing.
        let mut fresh = World::build(&d, 32.0);
        fresh.set_ui(std::slice::from_ref(&u), &[], &[]);
        assert!(!fresh.platforms.iter().any(|p| matches!(p.surface, Surface::Ui(_))));
        // Blocked: gone, the others stay.
        let b = browser(&d);
        let bar = b.elements.iter().find(|e| e.role == UiRole::Toolbar).unwrap();
        let w = world(&d, &b, &[b.id_of(bar)]);
        assert!(!kinds(&w).contains(&UiRole::Toolbar) && kinds(&w).contains(&UiRole::TabStrip));
        // Covered by a window in front.
        let mut d2 = d.clone();
        d2.windows.insert(0, Window { id: 2, rect: Rect::new(400.0, 150.0, 1600.0, 420.0), foreground: false, caption: 31.0, still: 1.0 });
        let w = world(&d2, &b, &[]);
        assert!(w.platforms.iter().all(|p| !matches!(p.surface, Surface::Ui(_)) || p.y > 420.0 + 1.0 && p.z == 1), "{:?}", w.platforms);
    }

    #[test]
    fn elements_follow_a_moved_window_and_vanish_when_it_is_resized() {
        let d = desk();
        let b = browser(&d);
        let mut d2 = d.clone();
        d2.windows[0].rect = Rect::new(600.0, 340.0, 1600.0, 940.0);
        let w = world(&d2, &b, &[]);
        let (a, m): (Vec<_>, Vec<_>) = (world(&d, &b, &[]).platforms, w.platforms);
        let first = |ps: &[Platform]| ps.iter().find(|p| matches!(p.surface, Surface::Ui(_))).map(|p| (p.x0, p.y)).unwrap();
        assert_eq!(first(&m), (first(&a).0 + 100.0, first(&a).1 + 40.0));
        d2.windows[0].rect = Rect::new(600.0, 340.0, 1700.0, 940.0);
        assert!(!world(&d2, &b, &[]).platforms.iter().any(|p| matches!(p.surface, Surface::Ui(_))));
    }

    #[test]
    fn she_finds_a_way_onto_the_tab_strip_walks_the_toolbar_and_hops_between_kinds() {
        let d = desk();
        let b = browser(&d);
        let w = world(&d, &b, &[]);
        let g = Graph::build(&w, Reach::default());
        let floor = w.platforms.iter().position(|p| p.surface == Surface::Floor).unwrap();
        let of = |role: UiRole| w.platforms.iter().position(|p| matches!(p.surface, Surface::Ui(id) if b.elements.iter().any(|e| e.role == role && b.id_of(e) == id))).unwrap();
        let (strip, bar) = (of(UiRole::TabStrip), of(UiRole::Toolbar));
        // From the floor to the tab strip: some way, ending on it.
        let way = g.path(&w, floor, 200.0, strip, 900.0).expect("a way onto the tab strip");
        assert!(!way.is_empty() && way.last().unwrap().to == strip, "{way:?}");
        // Along the toolbar: no links at all are needed.
        assert_eq!(g.path(&w, bar, 700.0, bar, 1300.0).unwrap().len(), 0);
        // Up from the toolbar to the strip, and back down.
        let up = g.path(&w, bar, 900.0, strip, 900.0).unwrap();
        assert!(up.iter().all(|l| l.kind == LinkKind::Jump) && !up.is_empty());
        assert!(g.path(&w, strip, 900.0, bar, 900.0).is_some());
        // Between at least three kinds of element: tab strip, toolbar, and a button or the address bar.
        let button = of(UiRole::Button);
        assert!(g.path(&w, strip, 900.0, button, w.platforms[button].mid()).is_some());
        assert!(g.path(&w, button, w.platforms[button].mid(), strip, 900.0).is_some());
        // Down to the page: the way down from the toolbar to the floor.
        assert!(g.path(&w, bar, 900.0, floor, 100.0).is_some());
        // The links of a window's elements never go to the elements of another window.
        let mut d2 = d.clone();
        d2.windows.push(Window { id: 2, rect: Rect::new(1550.0, 350.0, 1900.0, 800.0), foreground: false, caption: 31.0, still: 1.0 });
        let other = sample_browser(2, d2.windows[1].rect);
        let mut w2 = World::build(&d2, 32.0);
        w2.set_ui(&[b.clone(), other.clone()], &[all_ids(&b), all_ids(&other)].concat(), &[]);
        let g2 = Graph::build(&w2, Reach::default());
        for l in &g2.links {
            let (a, c) = (&w2.platforms[l.from], &w2.platforms[l.to]);
            assert!(linkable(a, c), "{a:?} -> {c:?}");
        }
    }

    #[test]
    fn the_planner_stays_cheap_with_many_ledges() {
        let d = desk();
        let b = browser(&d);
        let w = world(&d, &b, &[]);
        let t = std::time::Instant::now();
        let g = Graph::build(&w, Reach::default());
        let floor = w.platforms.iter().position(|p| p.surface == Surface::Floor).unwrap();
        for i in 0..w.platforms.len() {
            let _ = g.path(&w, floor, 100.0, i, w.platforms[i].mid());
        }
        let per = t.elapsed().as_secs_f32() * 1000.0 / w.platforms.len() as f32;
        println!("{} platforms, {} links, {per:.3} ms per graph+path", w.platforms.len(), g.links.len());
        assert!(g.links.len() < 1500, "{}", g.links.len());
    }
}

#[cfg(test)]
mod cat_tests {
    use super::*;
    use crate::sim::{Cat, Input, Settings};

    fn desk() -> Desk {
        Desk {
            monitors: vec![Monitor { rect: Rect::new(0.0, 0.0, 1920.0, 1080.0), work: Rect::new(0.0, 0.0, 1920.0, 1040.0), scale: 2.4 }],
            windows: vec![Window { id: 1, rect: Rect::new(500.0, 400.0, 1500.0, 1000.0), foreground: false, caption: 31.0, still: 900.0 }],
        }
    }

    fn standing(c: &Cat) -> Option<Surface> {
        let w = c.world();
        w.platform_at(c.pos()).map(|i| w.platforms[i].surface)
    }

    /// She walks on elements for some of the time, and when they all vanish she is never left
    /// standing in the air.
    #[test]
    fn she_uses_elements_and_leaves_cleanly_when_they_vanish() {
        let d = desk();
        let b = sample_browser(1, d.windows[0].rect);
        let (mut on_ui, mut roles) = (0, std::collections::HashSet::new());
        for seed in 1..=8u64 {
            let mut cat = Cat::new(Settings { seed, ..Settings::default() }, &d, None, 1_700_000_000.0);
            let mut input = Input { now: 1_700_000_000.0, hour: 15.0, day: 1, cursor: v2(100.0, 100.0), keys: 1e4, idle: 5.0, ..Default::default() };
            cat.set_ui(std::slice::from_ref(&b));
            cat.set_ui(std::slice::from_ref(&b));
            let dt = 1.0 / 20.0;
            let mut gone_at = None;
            for i in 0..(20 * 600) {
                input.now += dt as f64;
                cat.update(dt, &input);
                if let Some(Surface::Ui(id)) = standing(&cat) {
                    on_ui += 1;
                    if let Some(e) = b.elements.iter().find(|e| b.id_of(e) == id) {
                        roles.insert(e.role as u8);
                    }
                    if gone_at.is_none() && i > 20 * 60 * (1 + on_ui.min(4)) {
                        // Everything vanishes while she stands on it.
                        cat.set_ui(&[]);
                        gone_at = Some(i);
                    }
                }
                if gone_at.is_some_and(|g| i > g + 20 * 6) {
                    assert!(cat.world().platforms.iter().all(|p| !matches!(p.surface, Surface::Ui(_))));
                    assert!(cat.pos().y.is_finite());
                    if cat.body.on_ground() {
                        assert!(cat.world().platform_at(cat.pos()).is_some(), "seed {seed}: standing in the air at {:?}", cat.pos());
                    }
                }
            }
        }
        println!("{on_ui} frames on elements, roles {roles:?}");
        assert!(on_ui > 0, "she never used an element");
        assert!(roles.len() >= 3, "only {roles:?}");
    }

    /// Where the user clicks, no ledge is made while she is elsewhere.
    #[test]
    fn she_keeps_away_from_the_element_the_user_clicks() {
        let d = desk();
        let b = sample_browser(1, d.windows[0].rect);
        let mut cat = Cat::new(Settings::default(), &d, None, 1_700_000_000.0);
        cat.set_ui(std::slice::from_ref(&b));
        cat.set_ui(std::slice::from_ref(&b));
        let ui_count = |c: &Cat| c.world().platforms.iter().filter(|p| matches!(p.surface, Surface::Ui(_))).count();
        let before = ui_count(&cat);
        assert!(before >= 6);
        let mut input = Input { now: 1_700_000_000.0, hour: 15.0, day: 1, cursor: v2(900.0, 450.0), keys: 1e4, idle: 5.0, ..Default::default() };
        // A click on the address bar.
        cat.update(0.05, &input);
        input.button = true;
        input.now += 0.05;
        cat.update(0.05, &input);
        input.button = false;
        input.now += 0.05;
        cat.update(0.05, &input);
        assert!(ui_count(&cat) < before, "{} of {before}", ui_count(&cat));
        let bar = b.elements.iter().find(|e| e.role == UiRole::Edit).unwrap();
        assert!(!cat.world().platforms.iter().any(|p| p.surface == Surface::Ui(b.id_of(bar))));
        // Ten seconds later it is free again.
        for _ in 0..(20 * 12) {
            input.now += 0.05;
            cat.update(0.05, &input);
        }
        assert_eq!(ui_count(&cat), before);
    }
}
