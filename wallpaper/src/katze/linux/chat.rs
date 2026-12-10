//! The window to talk to the cat (AI stage 3) is not built for Linux yet. Talking through Claude
//! also needs HTTPS, which [`super::http`] does not speak here; the menu leaves both out while
//! [`AVAILABLE`] is false.

/// Whether this system has the chat window.
pub const AVAILABLE: bool = false;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// Asking for the API key.
    Key,
    Chat,
}

/// What was typed and sent since the last call: nothing without a window.
pub fn take_submitted() -> Vec<(Mode, String)> {
    Vec::new()
}

pub fn open(_notify: &super::Notifier, _title: &str, _intro: &str, _mode: Mode, _history: &[(bool, String)], _name: &str) {}

pub fn set_mode(_mode: Mode, _intro: &str) {}

pub fn append(_who: &str, _text: &str) {}

pub fn close() {}
