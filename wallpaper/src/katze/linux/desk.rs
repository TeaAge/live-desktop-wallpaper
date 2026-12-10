//! What the cat knows of the desktop on X11: monitors (work area, DPI) and the normal windows in
//! front-to-back order with their frames, from the window manager's lists. Nothing is read from
//! inside a window: only positions, sizes, which one is active and the name of its program.

use crate::linux::x11::X;
use windmill_cat::world::Desk;

pub struct DeskWatch {
    /// Its own connection: [`DeskWatch::sense`] keeps what it saw last.
    x: Option<X>,
    pub size: f32,
    pub primary_only: bool,
}

impl DeskWatch {
    pub fn new(size: f32, primary_only: bool) -> DeskWatch {
        let x = X::connect().map_err(|e| super::log(&format!("X11: {e}"))).ok();
        DeskWatch { x, size, primary_only }
    }

    /// The desktop now. `now` in seconds (any clock).
    pub fn sense(&mut self, now: f64) -> Desk {
        match self.x.as_mut() {
            Some(x) => x.sense(now, self.size, self.primary_only),
            None => Desk { monitors: Vec::new(), windows: Vec::new() },
        }
    }

    /// What is in front: the desktop, a fullscreen program, or one that asks the compositor to
    /// step aside (games and video players do, as exclusive fullscreen on Windows).
    pub fn screen(&self) -> windmill_cat::slide::Screen {
        use windmill_cat::slide::Screen;
        let Some(x) = &self.x else { return Screen::Desktop };
        let front = x.front();
        match (front.fullscreen, front.exclusive) {
            (true, true) => Screen::Exclusive,
            (true, false) => Screen::Fullscreen,
            _ => Screen::Desktop,
        }
    }

    /// Is any screen filled by a window that can be seen, in front or not?
    pub fn anything_fills_a_screen(&self) -> bool {
        self.x.as_ref().is_some_and(X::any_fullscreen)
    }

    /// The program in front, by name only (for the AI's metadata).
    pub fn foreground_program(&self) -> Option<String> {
        let pid = self.x.as_ref()?.front().pid?;
        let name = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
        let name = name.trim();
        (!name.is_empty()).then(|| name.to_string())
    }
}
