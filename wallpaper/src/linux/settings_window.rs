//! The settings window and library (owned by the settings package of issue #9), the counterpart
//! of the Windows `launcher.rs`. NOT WRITTEN YET.
//!
//! It runs as its own process (`--einstellungen`), writes `wallpaper.ini` with
//! [`crate::settings::Settings::save`] and then tells the running wallpaper:
//! `control::send(&control::runtime_dir(), "reload")`, or starts one with
//! [`super::install::start_wallpaper`]. Once it exists, `cli.rs` should open it when the
//! program starts without arguments (autostart entries already pass `--hintergrund`).

pub fn run() -> Result<(), String> {
    Err(format!(
        "{} {}",
        crate::i18n::tr("Das Einstellungsfenster gibt es unter Linux noch nicht. Einstellungen:", "The settings window is not available on Linux yet. Settings file:"),
        crate::settings::path().display()
    ))
}
