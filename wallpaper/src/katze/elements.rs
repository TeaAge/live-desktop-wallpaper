//! Elements inside other programs, for the cat's host: when to look, at which window, and what
//! to keep. The same on every system; the reading itself is `sys::ui`.
//!
//! Off unless the person switched it on (`programm_elemente=an` in `katze.ini`). Only rectangles
//! and roles come in, only for the one window she is on or next to, at most about once a second,
//! never while she rests, with the battery saver on, over fullscreen programs or while she is
//! away, and never for programs on the exclusion list. The data stays in memory; nothing is
//! written or sent anywhere, also not to the AI.

use std::time::{Duration, Instant};

use windmill_cat::brain::Kind;
use windmill_cat::math::V2;
use windmill_cat::sim::Cat;
use windmill_cat::ui::{UiElement, UiWindow};
use windmill_cat::world::{Rect, Surface, World};

use super::config::Config;
use super::sys::ui as sys_ui;

/// Between two reads, the first two for a window and when something changed.
const QUICK: Duration = Duration::from_millis(1000);
/// When two reads in a row were the same.
const CALM: Duration = Duration::from_secs(3);
/// Elements not refreshed for this long are dropped.
const STALE: Duration = Duration::from_secs(30);
/// How far from a window she must be to count as next to it (cm).
const NEAR_CM: f32 = 150.0;
/// Every this many reads the cost is logged.
const LOG_EVERY: u32 = 30;

struct Cached {
    ui: UiWindow,
    at: Instant,
    /// The last read was the same as the one before.
    calm: bool,
}

pub struct Elements {
    reader: sys_ui::Reader,
    sets: Vec<Cached>,
    /// The window asked about and its frame at that time.
    asked: Option<(u64, Rect)>,
    last_ask: Instant,
    samples: u32,
    total_micros: u64,
    max_micros: u32,
    /// A line for the log: what a read costs.
    pub note: Option<String>,
}

/// The window she is on or next to, if she can stand on its top (maximised windows have none).
pub fn pick_target(w: &World, pos: V2) -> Option<u64> {
    let s = w.scale_at(pos);
    let on = w.platform_at(pos).and_then(|i| match w.platforms[i].surface {
        Surface::Window(id) => Some(id),
        Surface::Ui(_) => w.desk.windows.get(w.platforms[i].z).map(|x| x.id),
        _ => None,
    });
    let has_top = |id: u64| w.platforms.iter().any(|p| p.surface == Surface::Window(id));
    if let Some(id) = on.filter(|&id| has_top(id)) {
        return Some(id);
    }
    let mut best: Option<(f32, u64)> = None;
    for win in &w.desk.windows {
        if !has_top(win.id) {
            continue;
        }
        let r = win.rect;
        let d = V2 { x: (r.l - pos.x).max(pos.x - r.r).max(0.0), y: (r.t - pos.y).max(pos.y - r.b).max(0.0) };
        let d = d.len() / s;
        if d <= NEAR_CM && best.is_none_or(|b| d < b.0) {
            best = Some((d, win.id));
        }
    }
    best.map(|b| b.1)
}

impl Elements {
    pub fn new() -> Elements {
        Elements { reader: sys_ui::Reader::new(), sets: Vec::new(), asked: None, last_ask: Instant::now() - QUICK, samples: 0, total_micros: 0, max_micros: 0, note: None }
    }

    /// One look, a couple of times a second. `may` is false while something forbids reading
    /// (fullscreen, away, hidden, a hand-over to the cat house). Returns the elements to give the
    /// cats when they changed.
    pub fn tick(&mut self, cfg: &Config, cat: &Cat, may: bool) -> Option<Vec<UiWindow>> {
        let wanted = cfg.ui_elements && sys_ui::AVAILABLE && may && !sys_ui::battery_saver();
        if !wanted {
            self.asked = None;
            let _ = self.reader.answer();
            return (!std::mem::take(&mut self.sets).is_empty()).then(Vec::new);
        }
        let mut changed = false;
        if let Some((window, micros_elems, micros)) = self.take_answer() {
            self.samples += 1;
            self.total_micros += micros as u64;
            self.max_micros = self.max_micros.max(micros);
            if self.samples % LOG_EVERY == 0 {
                self.note = Some(format!("Elemente: {} Lesungen, im Mittel {} µs, höchstens {} µs", self.samples, self.total_micros / self.samples as u64, self.max_micros));
            }
            if let Some((_, frame)) = self.asked.take().filter(|a| a.0 == window) {
                let ui = UiWindow { window, frame, elements: micros_elems };
                match self.sets.iter_mut().find(|c| c.ui.window == window) {
                    Some(c) => {
                        c.calm = c.ui == ui;
                        changed |= !c.calm;
                        c.ui = ui;
                        c.at = Instant::now();
                    }
                    None => {
                        self.sets.push(Cached { ui, at: Instant::now(), calm: false });
                        changed = true;
                    }
                }
            }
        }
        // Moved windows keep their elements (the cat moves them along); a resized or closed
        // window loses them, and old ones are dropped.
        let world = cat.world();
        let before = self.sets.len();
        self.sets.retain(|c| {
            c.at.elapsed() < STALE
                && world.desk.windows.iter().any(|w| w.id == c.ui.window && (w.rect.w() - c.ui.frame.w()).abs() <= 2.0 && (w.rect.h() - c.ui.frame.h()).abs() <= 2.0)
        });
        changed |= self.sets.len() != before;
        // Only while she is up and about.
        let resting = cat.is_asleep() || matches!(cat.activity(), Kind::Rest | Kind::Sleep | Kind::Nap | Kind::NapTogether);
        if !resting && !self.reader.busy() {
            if let Some(id) = pick_target(world, cat.pos()) {
                let calm = self.sets.iter().find(|c| c.ui.window == id).is_some_and(|c| c.calm);
                if self.last_ask.elapsed() >= if calm { CALM } else { QUICK } {
                    if let Some(w) = world.desk.windows.iter().find(|w| w.id == id) {
                        if self.reader.ask(id, &cfg.ui_excluded) {
                            self.asked = Some((id, w.rect));
                        }
                        self.last_ask = Instant::now();
                    }
                }
            }
        }
        changed.then(|| self.sets.iter().map(|c| c.ui.clone()).collect())
    }

    fn take_answer(&mut self) -> Option<(u64, Vec<UiElement>, u32)> {
        self.reader.answer()
    }
}

impl Default for Elements {
    fn default() -> Self {
        Elements::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windmill_cat::math::v2;
    use windmill_cat::world::{Desk, Monitor, Window};

    fn world() -> World {
        let desk = Desk {
            monitors: vec![Monitor { rect: Rect::new(0.0, 0.0, 1920.0, 1080.0), work: Rect::new(0.0, 0.0, 1920.0, 1040.0), scale: 2.4 }],
            windows: vec![
                Window { id: 1, rect: Rect::new(300.0, 400.0, 900.0, 1000.0), foreground: false, caption: 31.0, still: 500.0 },
                Window { id: 2, rect: Rect::new(1100.0, 400.0, 1700.0, 1000.0), foreground: false, caption: 31.0, still: 500.0 },
                // Maximised: no top to stand on, never read.
                Window { id: 3, rect: Rect::new(0.0, 0.0, 1920.0, 1040.0), foreground: false, caption: 31.0, still: 500.0 },
            ],
        };
        World::build(&desk, 32.0)
    }

    #[test]
    fn the_window_she_is_on_or_next_to_is_the_one_read() {
        let w = world();
        assert_eq!(pick_target(&w, v2(500.0, 400.0)), Some(1), "on the top");
        assert_eq!(pick_target(&w, v2(1000.0, 1040.0)), Some(1), "on the floor between two windows, nearer the first");
        // Far from every window: nothing is read.
        assert_eq!(pick_target(&w, v2(1000.0, 0.0)), None);
    }
}
