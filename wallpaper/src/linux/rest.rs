//! The rules for resting (owned by the pause package of issue #9): locked screen, display off,
//! battery, remote session, listed programs, covered monitors, and when the sound must be
//! silent. NOT WRITTEN YET: nothing ever rests. The Windows rules are `check_rules`,
//! `maintain` and `sound_gate` in `app.rs`.
//!
//! The engine asks all functions at the start, after settings changed, when the stacking order
//! or the active window of the desktop changed (X11), on [`Command::Recheck`] and when
//! [`Rest::next_check`] is due. Watch other sources (D-Bus signals, ...) on a thread of your
//! own and send `Command::Recheck`; poll only through `next_check`, and as rarely as possible.
//! `reason` and `covered` do the work; `sound_allowed`, `half_rate` and `next_check` are asked
//! in every turn of the frame loop and must only return what is already known.
//!
//! [`Command::Recheck`]: super::control::Command::Recheck

use std::time::Instant;

use windmill_cat::world::Rect;

use super::control::Sender;
use crate::settings::Settings;

pub struct Rest {}

impl Rest {
    pub fn new(_commands: Sender) -> Rest {
        Rest {}
    }

    /// Why everything rests (locked, display off, battery, remote, program), if it does; a
    /// translated word for the tray (`tr("gesperrt", "locked")`).
    pub fn reason(&mut self, _settings: &Settings) -> Option<String> {
        None
    }

    /// Why the window over `monitors` (one, or all when spanned) rests because windows hide it.
    /// Only asked with the setting `pause_wenn_verdeckt`.
    pub fn covered(&mut self, _settings: &Settings, _monitors: &[Rect]) -> Option<String> {
        None
    }

    /// False while a sound rule asks for silence (free desktop, focus, others playing).
    pub fn sound_allowed(&mut self, _settings: &Settings) -> bool {
        true
    }

    /// Half the frame rate (battery with `akku = sparen`).
    pub fn half_rate(&self, _settings: &Settings) -> bool {
        false
    }

    /// When to ask again without any event (None: not at all).
    pub fn next_check(&self) -> Option<Instant> {
        None
    }
}
