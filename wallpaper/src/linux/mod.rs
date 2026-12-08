//! Windmill on Linux (issue #9), on X11.
//!
//! `windmill-wallpaper` draws the windmill as the wallpaper; `--katze` starts the desktop cat: a
//! transparent window for her sprite, a map of the desktop's windows to walk on, pointer and idle
//! time. Still missing on Linux: tray icon, sound, toys, Wayland. See the issue for the plan.

mod raster;
mod wallpaper;
mod x11;

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windmill_cat::math::v2;
use windmill_cat::mood::Sensitivity;
use windmill_cat::sim::{Cat, Event, Input, Settings};
use windmill_cat::coat::COATS;

use crate::katze::config::{self, Config};
use crate::settings;

const MEMORY_FILE: &str = "katze-gedaechtnis.txt";

pub fn run() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("windmill-wallpaper [--katze]\nWithout arguments: the windmill wallpaper (X11, software rendering).\n--katze: the desktop cat (X11).\n--autostart [an|aus], --autostart-katze [an|aus]: start with the desktop session.\nQuit with Ctrl+C or `pkill windmill-wallpaper`.\nSettings: {}", settings::dir().display());
        return;
    }

    // SAFETY: the handler only stores into an atomic.
    unsafe {
        signal(2, on_signal as *const () as usize);
        signal(15, on_signal as *const () as usize);
    }
    if let Some(i) = args.iter().position(|a| a == "--autostart" || a == "--autostart-katze") {
        let cat = args[i] == "--autostart-katze";
        let on = args.get(i + 1).is_none_or(|v| v != "aus" && v != "off");
        match set_autostart(cat, on) {
            Ok(p) => println!("{}: {}", if on { "autostart on" } else { "autostart off" }, p.display()),
            Err(e) => {
                eprintln!("windmill: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    let result = if args.iter().any(|a| a == "--katze") { cat_main() } else { wallpaper::run(&STOP) };
    if let Err(e) = result {
        eprintln!("windmill: {e}");
        std::process::exit(1);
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
    fn signal(sig: i32, handler: usize) -> usize;
}

static STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

extern "C" fn on_signal(_: i32) {
    STOP.store(true, std::sync::atomic::Ordering::Relaxed);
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
        sensitivity: Sensitivity::parse(&c.sensitivity),
        sounds: c.sounds,
        play_sounds: c.play_sounds,
        quality: c.quality,
        pixel: c.pixel,
    }
}

fn cat_main() -> Result<(), String> {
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
    let mut last_key = 1e9f32;
    let mut was_down = false;
    let mut pressing = false;
    let frames_limit = std::env::var("WINDMILL_FRAMES").ok().and_then(|v| v.parse::<u64>().ok());
    let mut frames = 0u64;
    let debug = std::env::var_os("WINDMILL_DEBUG").is_some();

    while !STOP.load(std::sync::atomic::Ordering::Relaxed) {
        let dt = last.elapsed().as_secs_f32().min(0.25);
        last = Instant::now();
        let now = unix_now();
        x.drain();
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

/// The text of an XDG autostart entry (`~/.config/autostart/*.desktop`).
fn desktop_entry(exe: &str, cat: bool) -> String {
    let (name, args) = if cat { ("Windmühle Katze", " --katze") } else { ("Windmühle", "") };
    // Exec: quote the path; a literal quote, backslash, backtick or dollar needs a backslash.
    let quoted: String = exe.chars().flat_map(|c| if matches!(c, '"' | '\\' | '`' | '$') { vec!['\\', c] } else { vec![c] }).collect();
    format!("[Desktop Entry]\nType=Application\nName={name}\nExec=\"{quoted}\"{args}\nTerminal=false\nX-GNOME-Autostart-enabled=true\n")
}

fn set_autostart(cat: bool, on: bool) -> Result<std::path::PathBuf, String> {
    let base = std::env::var_os("XDG_CONFIG_HOME").map(std::path::PathBuf::from).filter(|p| p.is_absolute()).or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config"))).ok_or("no HOME")?;
    let path = base.join("autostart").join(if cat { "windmill-katze.desktop" } else { "windmill-wallpaper.desktop" });
    if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::write(&path, desktop_entry(&exe.to_string_lossy(), cat)).map_err(|e| e.to_string())?;
    } else if path.exists() {
        std::fs::remove_file(&path).map_err(|e| e.to_string())?;
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autostart_entry_quotes_the_path_and_adds_the_cat_switch() {
        let t = desktop_entry("/home/a b/$x/windmill", true);
        assert!(t.contains("Exec=\"/home/a b/\\$x/windmill\" --katze\n"), "{t}");
        assert!(desktop_entry("/bin/w", false).contains("Exec=\"/bin/w\"\n"));
        assert!(t.starts_with("[Desktop Entry]\n") && t.contains("Type=Application"));
    }
}
