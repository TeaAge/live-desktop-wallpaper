//! The tray icon (owned by the tray package of issue #9): a StatusNotifierItem with the menu of
//! the Windows tray (`show_menu` in `app.rs`). NOT WRITTEN YET: there is no icon.
//!
//! Run D-Bus on a thread of your own. Everything the menu does is a [`Command`] sent on
//! `commands` (settings changes as `Command::Edit`); the engine hands over what the menu shows
//! with [`Tray::update`] whenever it changed. "Settings" starts this program with
//! `--einstellungen`.
//!
//! [`Command`]: super::control::Command

use super::control::Sender;
use crate::settings::Settings;

/// One window of the wallpaper, for the menu and tooltip.
#[derive(Clone, PartialEq, Debug)]
#[allow(dead_code)] // read by the tray
pub struct ScreenState {
    pub title: String,
    /// The library value shown.
    pub value: String,
    pub error: Option<String>,
    pub covered: Option<String>,
    /// `Scene::status` (progress of the windmill).
    pub status: String,
}

#[derive(Clone, PartialEq, Debug)]
#[allow(dead_code)] // read by the tray
pub struct State {
    pub settings: Settings,
    pub paused: bool,
    pub muted: bool,
    pub resting: Option<String>,
    pub screens: Vec<ScreenState>,
}

pub struct Tray {}

impl Tray {
    /// None where there is no tray.
    pub fn start(_commands: Sender) -> Option<Tray> {
        None
    }

    /// Called after changes and every 30 seconds (for the progress text).
    pub fn update(&mut self, _state: State) {}
}
