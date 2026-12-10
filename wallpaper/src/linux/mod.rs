//! Windmill on Linux (issue #9), on X11 (under GNOME on Wayland through XWayland).
//!
//! `windmill-wallpaper` runs the wallpaper ([`app`]); `--katze` starts the desktop cat: a
//! transparent window for her sprite, a map of the desktop's windows to walk on, pointer and idle
//! time. The wallpaper's parts: [`scene`] and [`scenes`] (what a monitor shows, drawn with
//! [`gl`] or [`raster`]; [`shared`] holds the simulations written for Windows),
//! [`rotation`] (which one), [`rest`] (when to pause), [`tray`] and
//! [`hotkeys`], [`control`] (single instance, commands), [`settings_window`], [`thumbs`] and
//! [`install`]. See the issue for what is still missing.

mod app;
mod cli;
mod control;
mod dbus;
mod gl;
mod hotkeys;
mod install;
mod native;
mod others;
mod pointer;
mod raster;
mod rest;
mod rotation;
mod scene;
mod scenes;
mod settings_window;
pub mod shared;
mod thumbs;
mod tray;
mod wake;
mod x11;

use std::io::Write as _;
use std::sync::atomic::Ordering;
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windmill_cat::math::v2;
use windmill_cat::mood::{Character, Sensitivity};
use windmill_cat::sim::{Cat, Event, Input, Settings};
use windmill_cat::coat::COATS;

use crate::i18n::tr;
use crate::katze::config::{self, Config};
use crate::settings;
use cli::Action;
use wake::STOP;

const MEMORY_FILE: &str = "katze-gedaechtnis.txt";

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
        Action::Cat => cat_main(),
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

fn cat_settings(c: &Config) -> Settings {
    Settings {
        size: c.size,
        coat: c.coat % COATS.len(),
        seed: c.seed,
        character: Character::parse(&c.character),
        sensitivity: Sensitivity::parse(&c.sensitivity),
        sounds: c.sounds,
        play_sounds: c.play_sounds,
        quality: c.quality,
        pixel: c.pixel,
    }
}

fn cat_main() -> Result<(), String> {
    // One cat per session; the tray finds her by this.
    let Some(_one) = control::claim_cat(&control::runtime_dir())? else { return Ok(()) };
    let dir = settings::dir();
    let _ = std::fs::create_dir_all(&dir);
    let cfg_path = Config::path(&dir);
    let mut cfg = Config::load(&cfg_path);
    let mut changed = false;
    if cfg.seed == 0 {
        cfg.seed = new_seed();
        changed = true;
    }
    if cfg.name.is_empty() {
        cfg.name = config::default_name(cfg.seed, crate::i18n::english());
        changed = true;
    }
    if changed {
        let _ = cfg.save(&cfg_path);
    }
    let mem_path = dir.join(MEMORY_FILE);

    let mut x = x11::X::connect()?;
    if !x.has_argb() {
        return Err("the X server offers no 32-bit visual, so there is no transparency".into());
    }
    let mut sprite = x11::Sprite::new(&mut x)?;

    let now = unix_now();
    let mut sensed = x.sense(now, cfg.size, cfg.primary_only);
    eprintln!("windmill: {} monitor(s), {} window(s)", sensed.desk.monitors.len(), sensed.desk.windows.len());
    let memory = std::fs::read_to_string(&mem_path).ok();
    let mut cat = Cat::new(cat_settings(&cfg), &sensed.desk, memory.as_deref(), now);

    let mut last = Instant::now();
    let mut last_sense = Instant::now();
    let mut last_save = Instant::now();
    let mut last_raise = Instant::now();
    let changed_at = |p: &std::path::Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let mut cfg_stamp = changed_at(&cfg_path);
    let mut last_key = 1e9f32;
    let mut was_down = false;
    let mut pressing = false;
    let frames_limit = std::env::var("WINDMILL_FRAMES").ok().and_then(|v| v.parse::<u64>().ok());
    let mut frames = 0u64;
    let debug = std::env::var_os("WINDMILL_DEBUG").is_some();

    while !STOP.load(Ordering::Relaxed) {
        let dt = last.elapsed().as_secs_f32().min(0.25);
        last = Instant::now();
        let now = unix_now();
        if !x.drain() {
            break;
        }
        if last_sense.elapsed() >= Duration::from_millis(250) {
            last_sense = Instant::now();
            sensed = x.sense(now, cfg.size, cfg.primary_only);
            cat.set_desk(&sensed.desk);
        }
        let (px, py, down) = x.pointer();
        if x.key_activity() {
            last_key = 0.0;
        }
        last_key += dt;
        let (hour, day) = local_time(now);
        let input = Input { now, hour, day, cursor: v2(px, py), button: down, idle: x.idle_secs(), keys: last_key, fullscreen: sensed.fullscreen, away: false };

        // Clicks: press on her, release anywhere.
        if down && !was_down && cat.clickable(&input) && cat.hit(input.cursor) {
            pressing = true;
            cat.event(Event::Press(input.cursor), &input);
        } else if !down && was_down && pressing {
            pressing = false;
            cat.event(Event::Release(input.cursor), &input);
        }
        was_down = down;

        cat.update(dt, &input);
        // No `cat.hit` here: the server hit-tests her silhouette itself. On XWayland the pointer
        // is only known while it is over an X window, so she must take input before she can see it.
        sprite.set_clickable(&x, pressing || sprite.shown() && cat.clickable(&input));
        match cat.render() {
            Some((img, at)) if !(input.fullscreen || input.away) => sprite.show(&x, img, at),
            _ => sprite.hide(&x),
        }
        if last_raise.elapsed() >= Duration::from_secs(2) {
            last_raise = Instant::now();
            sprite.raise(&x);
            // The tray writes her personality into katze.ini.
            let stamp = changed_at(&cfg_path);
            if stamp != cfg_stamp {
                cfg_stamp = stamp;
                cat.settings.character = Character::parse(&Config::load(&cfg_path).character);
            }
        }
        x.flush();

        if last_save.elapsed() >= Duration::from_secs(60) {
            last_save = Instant::now();
            let _ = config::write_atomic(&mem_path, cat.memory().as_bytes());
        }
        frames += 1;
        if debug && frames % 20 == 0 {
            eprintln!("windmill: frame {frames}: {:?} at {:?}, shown {}", cat.activity(), cat.pos(), sprite.shown());
        }
        if frames_limit.is_some_and(|n| frames >= n) {
            break;
        }
        let fps = cat.fps().clamp(2.0, 60.0);
        let spent = last.elapsed();
        let frame = Duration::from_secs_f32(1.0 / fps);
        if spent < frame {
            std::thread::sleep(frame - spent);
        }
    }
    let _ = config::write_atomic(&mem_path, cat.memory().as_bytes());
    Ok(())
}
