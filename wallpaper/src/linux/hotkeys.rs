//! Global hotkeys (owned by the tray package of issue #9): Ctrl+Alt+P pause, N next, M sound.
//! NOT WRITTEN YET.
//!
//! Listen on a thread of your own and send [`Command::TogglePause`], [`Command::Next`] and
//! [`Command::ToggleSound`]. Dropping the value releases the keys; the engine starts and drops
//! it with the setting `tastenkuerzel`.
//!
//! [`Command::TogglePause`]: super::control::Command::TogglePause
//! [`Command::Next`]: super::control::Command::Next
//! [`Command::ToggleSound`]: super::control::Command::ToggleSound

use super::control::Sender;

pub struct Hotkeys {}

impl Hotkeys {
    /// None where global hotkeys cannot be had.
    pub fn start(_commands: Sender) -> Option<Hotkeys> {
        None
    }
}
