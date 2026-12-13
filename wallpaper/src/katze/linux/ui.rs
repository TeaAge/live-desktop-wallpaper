//! Elements inside other programs (a browser's tab strip, a toolbar). On Linux they would come
//! from AT-SPI over D-Bus, which is not built yet (issue #36), so she finds none and walks only
//! on window edges, as before.

use windmill_cat::ui::UiElement;

/// This system cannot read elements yet.
pub const AVAILABLE: bool = false;

/// Is the battery saver on? Not asked here.
pub fn battery_saver() -> bool {
    false
}

/// The same shape as on Windows; nothing is ever asked or answered.
pub struct Reader;

impl Reader {
    pub fn new() -> Reader {
        Reader
    }

    pub fn busy(&self) -> bool {
        false
    }

    pub fn ask(&mut self, _window: u64, _excluded: &[String]) -> bool {
        false
    }

    pub fn answer(&mut self) -> Option<(u64, Vec<UiElement>, u32)> {
        None
    }
}

impl Default for Reader {
    fn default() -> Self {
        Reader::new()
    }
}
