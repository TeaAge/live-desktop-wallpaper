//! The settings window and library, the counterpart of the Windows `launcher.rs`: its own X11
//! window with a software canvas. It runs as its own process (`--einstellungen`, or without
//! arguments), writes `wallpaper.ini` and tells the running wallpaper over the control socket.
//!
//! It sleeps until the X server, the preview picture thread or a dialog has something; while it
//! is open it looks once a second whether the wallpaper still runs.

pub(crate) mod canvas;
mod clipboard;
mod dnd;
mod grid;
mod launcher;
pub(super) mod preview;
pub(crate) mod text;
pub(crate) mod theme;
mod ui;
mod window;

pub(crate) use window::{gsetting, system_look};

pub use window::run;
