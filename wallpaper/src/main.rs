//! Windmühle als Live-Hintergrundbild für Windows: zeichnet hinter die Desktop-Symbole, ohne
//! Ton. Die Simulation und die Stile kommen unverändert aus `windmill-core`.

#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg_attr(not(windows), allow(dead_code))]
mod library;
#[cfg_attr(not(windows), allow(dead_code))]
mod mesh;
#[cfg_attr(not(windows), allow(dead_code))]
mod mp4;
#[cfg_attr(not(windows), allow(dead_code))]
mod progress;
#[cfg_attr(not(windows), allow(dead_code))]
mod settings;

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod com;
#[cfg(windows)]
mod desktop;
#[cfg(windows)]
mod dxva;
#[cfg(windows)]
mod icon;
#[cfg(windows)]
mod install;
#[cfg(windows)]
mod launcher;
#[cfg(windows)]
mod picture;
#[cfg(windows)]
mod render;
#[cfg(windows)]
mod vblank;
#[cfg(windows)]
mod video;
#[cfg(windows)]
mod win32;

#[cfg(windows)]
fn main() {
    app::run();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("windmill-wallpaper läuft nur unter Windows.");
    std::process::exit(1);
}
