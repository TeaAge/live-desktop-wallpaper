//! Windmill: a small, lightweight wallpaper engine for Windows. Draws behind the
//! desktop icons: the windmill (from `windmill-core`) and other simulations, shaders,
//! videos, pictures and GIFs, on every monitor, with sound on request.

#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg_attr(not(windows), allow(dead_code))]
#[cfg(any(target_os = "linux", test))]
mod animation;
mod fit;
#[cfg_attr(not(windows), allow(dead_code))]
mod i18n;
#[cfg_attr(not(windows), allow(dead_code))]
mod katze;
#[cfg_attr(not(windows), allow(dead_code))]
mod library;
#[cfg_attr(not(windows), allow(dead_code))]
mod mesh;
#[cfg(any(windows, target_os = "linux", test))]
mod menu;
mod mixing;
#[cfg_attr(not(windows), allow(dead_code))]
mod mp4;
#[cfg_attr(not(windows), allow(dead_code))]
mod pacing;
#[cfg_attr(not(windows), allow(dead_code))]
mod progress;
mod rotate;
#[cfg_attr(not(windows), allow(dead_code))]
mod settings;

#[cfg(windows)]
mod theme;
#[cfg(target_os = "linux")]
mod linux;
// The simulations of `scenes/` also run on Linux, which gives them these under the names they
// have on Windows.
#[cfg(target_os = "linux")]
use linux::shared::{gpu, scene, scenes};

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod com;
#[cfg(windows)]
mod desktop;
#[cfg(windows)]
mod dxva;
#[cfg(any(windows, target_os = "linux"))]
mod icon;
#[cfg(windows)]
mod house_link;
#[cfg(any(windows, target_os = "linux", test))]
mod house_guest;
// The cat house is a Windows program: on Linux the cat's host only names these types.
#[cfg(any(windows, target_os = "linux", test))]
#[cfg_attr(all(target_os = "linux", not(test)), allow(dead_code))]
mod house_protocol;
#[cfg(windows)]
mod install;
#[cfg(windows)]
mod launcher;
#[cfg(windows)]
mod launcher_monitors;
#[cfg(windows)]
mod launcher_scroll;
#[cfg(windows)]
mod launcher_widgets;
#[cfg(windows)]
mod launcher_preview;
#[cfg(windows)]
mod picture;
#[cfg(windows)]
mod gpu;
#[cfg(windows)]
mod scene;
#[cfg(windows)]
mod scenes;
#[cfg(windows)]
mod sound;
#[cfg(windows)]
mod thumbs;
#[cfg(windows)]
mod update;
#[cfg(windows)]
mod vblank;
#[cfg(windows)]
mod video;
#[cfg(windows)]
mod win32;

#[cfg(windows)]
fn main() {
    // The desktop cat runs as her own process of the same exe.
    if std::env::args().nth(1).as_deref() == Some(katze::ARG) {
        katze::run();
        return;
    }
    app::run();
}

#[cfg(target_os = "linux")]
fn main() {
    linux::run();
}

#[cfg(not(any(windows, target_os = "linux")))]
fn main() {
    eprintln!("windmill-wallpaper läuft nur unter Windows und Linux.");
    std::process::exit(1);
}
