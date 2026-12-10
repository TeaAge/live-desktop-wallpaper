//! Windmill on Linux (issue #9), on X11 (under GNOME on Wayland through XWayland).
//!
//! `windmill-wallpaper` runs the wallpaper ([`app`]); `--katze` starts the desktop cat, whose
//! host is the same as on Windows (`crate::katze`, with its Linux system layer in
//! `katze/linux/`, built on [`x11`], [`sni`], [`pulse`] and the rest here).
//!
//! The wallpaper's parts: [`scene`] and [`scenes`] (what a monitor shows, drawn with [`gl`] or
//! [`raster`]; [`shared`] holds the simulations written for Windows), [`rotation`] (which one),
//! [`rest`] (when to pause), [`tray`] and [`hotkeys`], [`control`] (single instance, commands),
//! [`settings_window`], [`thumbs`] and [`install`]. See the issue for what is still missing, and
//! `docs/PLATFORMS.md` for what is shared with Windows.

mod app;
mod cli;
pub(crate) mod control;
pub(crate) mod dbus;
mod gl;
pub(crate) mod hotkeys;
pub(crate) mod install;
mod native;
pub(crate) mod others;
mod pointer;
pub(crate) mod pulse;
mod raster;
mod rest;
mod rotation;
mod scene;
mod scenes;
pub(crate) mod settings_window;
pub mod shared;
pub(crate) mod sni;
mod thumbs;
mod tray;
pub(crate) mod wake;
pub(crate) mod x11;

use std::io::Write as _;
use std::sync::OnceLock;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use crate::i18n::tr;
use crate::settings;
use cli::Action;

static LOG: OnceLock<(std::path::PathBuf, Instant)> = OnceLock::new();

/// A line for the terminal (or the journal) and, once the wallpaper runs, for `wallpaper.log`.
fn log(msg: &str) {
    eprintln!("windmill: {msg}");
    let Some((path, start)) = LOG.get() else { return };
    if let Ok(mut f) = std::fs::OpenOptions::new().append(true).open(path) {
        let _ = writeln!(f, "[{:>9.2}] {msg}", start.elapsed().as_secs_f64());
    }
}

fn init_log() {
    let path = settings::dir().join("wallpaper.log");
    if std::fs::create_dir_all(settings::dir()).and_then(|()| std::fs::write(&path, "")).is_ok() {
        let _ = LOG.set((path, Instant::now()));
    }
}

fn fail(e: &str) -> ! {
    eprintln!("windmill: {e}");
    std::process::exit(1);
}

pub fn run() {
    crate::i18n::set_language(crate::settings::Settings::load(&settings::path()).language);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args = match cli::parse(&args) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("windmill: {e}\n\n{}", cli::help());
            std::process::exit(2);
        }
    };
    wake::catch_signals();
    let result = match args.action {
        Action::Help => {
            println!("{}", cli::help());
            Ok(())
        }
        Action::Quit => {
            if !control::stop(&control::runtime_dir()) {
                println!("{}", tr("Es läuft kein Hintergrundbild.", "No wallpaper is running."));
            }
            Ok(())
        }
        Action::Cat => {
            crate::katze::run();
            Ok(())
        }
        Action::Send(word) => {
            if !control::send(&control::runtime_dir(), &word) {
                eprintln!("windmill: {}", tr("Es läuft kein Hintergrundbild.", "No wallpaper is running."));
            }
            Ok(())
        }
        Action::Settings => settings_window::run(),
        Action::Uninstall => install::uninstall().map(|()| println!("{}", tr("Die Windmühle wurde entfernt.", "The wallpaper was removed."))),
        Action::Autostart { cat, on } => install::set_autostart(cat, on).map(|p| println!("{}: {}", if on { "autostart on" } else { "autostart off" }, p.display())),
        Action::SetFile(path) => set_wallpaper(&path),
        Action::Wallpaper => wallpaper(args.options),
    };
    if let Err(e) = result {
        fail(&e);
    }
}

fn wallpaper(options: cli::Options) -> Result<(), String> {
    let Some(instance) = control::claim(&control::runtime_dir())? else {
        println!("{}", tr("Die Windmühle läuft schon. Beenden mit --beenden.", "The wallpaper is already running. End it with --quit."));
        return Ok(());
    };
    init_log();
    install::upgrade_autostart();
    app::run(&instance, options)
}

/// A file given to the program: show it, in the running wallpaper or a new one.
fn set_wallpaper(path: &std::path::Path) -> Result<(), String> {
    let ini = settings::path();
    let mut s = crate::settings::Settings::load(&ini);
    s.wallpaper = if path.is_dir() { format!("{}{}", crate::library::FOLDER_PREFIX, path.display()) } else { path.display().to_string() };
    s.save(&ini).map_err(|e| format!("{}: {e}", ini.display()))?;
    if control::send(&control::runtime_dir(), "reload") {
        Ok(())
    } else {
        install::start_wallpaper()
    }
}

#[repr(C)]
struct Tm {
    sec: i32,
    min: i32,
    hour: i32,
    mday: i32,
    mon: i32,
    year: i32,
    wday: i32,
    yday: i32,
    isdst: i32,
    gmtoff: i64,
    zone: *const u8,
}

extern "C" {
    fn localtime_r(t: *const i64, out: *mut Tm) -> *mut Tm;
}

fn unix_now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

/// Days since 1970-01-01 of a civil date (proleptic Gregorian).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// Local hour of the day and local day number.
fn local_time(now: f64) -> (f32, i64) {
    let t = now as i64;
    let mut tm = Tm { sec: 0, min: 0, hour: 0, mday: 1, mon: 0, year: 70, wday: 0, yday: 0, isdst: 0, gmtoff: 0, zone: std::ptr::null() };
    // SAFETY: `tm` is a valid, correctly laid out `struct tm` (glibc and musl on 64-bit Linux).
    let ok = unsafe { !localtime_r(&t, &mut tm).is_null() };
    if !ok {
        return (((now / 3600.0) % 24.0) as f32, (now / 86400.0) as i64);
    }
    (tm.hour as f32 + tm.min as f32 / 60.0 + tm.sec as f32 / 3600.0, days_from_civil(tm.year as i64 + 1900, tm.mon as i64 + 1, tm.mday as i64))
}

/// The local date and time now: year, month (1-12), day, weekday (0 = Sunday), hour, minute,
/// second.
pub(crate) fn local_now() -> [i32; 7] {
    let t = unix_now() as i64;
    let mut tm = Tm { sec: 0, min: 0, hour: 0, mday: 1, mon: 0, year: 70, wday: 4, yday: 0, isdst: 0, gmtoff: 0, zone: std::ptr::null() };
    // SAFETY: as in `local_time`. On failure `tm` keeps the values above (1970-01-01, a Thursday).
    unsafe { localtime_r(&t, &mut tm) };
    [tm.year + 1900, tm.mon + 1, tm.mday, tm.wday, tm.hour, tm.min, tm.sec]
}

/// The local time now, as Shadertoy's `iDate`: year, month from 0, day, seconds of the day.
fn local_date() -> [f32; 4] {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let t = since.as_secs() as i64;
    let mut tm = Tm { sec: 0, min: 0, hour: 0, mday: 1, mon: 0, year: 70, wday: 0, yday: 0, isdst: 0, gmtoff: 0, zone: std::ptr::null() };
    // SAFETY: as in `local_time`. On failure `tm` keeps the values above.
    unsafe { localtime_r(&t, &mut tm) };
    let seconds = (tm.hour * 3600 + tm.min * 60 + tm.sec) as f32 + since.subsec_millis() as f32 / 1000.0;
    [(tm.year + 1900) as f32, tm.mon as f32, tm.mday as f32, seconds]
}

/// How far local standard time (without daylight saving) is ahead of UTC, in hours.
fn utc_offset_hours() -> f64 {
    let t = unix_now() as i64;
    let mut tm = Tm { sec: 0, min: 0, hour: 0, mday: 1, mon: 0, year: 70, wday: 0, yday: 0, isdst: 0, gmtoff: 0, zone: std::ptr::null() };
    // SAFETY: as in `local_time`. On failure `tm` keeps the values above.
    unsafe { localtime_r(&t, &mut tm) };
    (tm.gmtoff - if tm.isdst > 0 { 3600 } else { 0 }) as f64 / 3600.0
}

pub(super) fn new_seed() -> u64 {
    let t = SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
    let mut x = t ^ (std::process::id() as u64).rotate_left(32) ^ 0x9E37_79B9_7F4A_7C15;
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51_afd7_ed55_8ccd);
    x ^= x >> 33;
    x.max(1)
}
