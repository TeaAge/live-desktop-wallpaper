//! The rules for resting, as `check_rules` and `sound_gate` of the Windows engine: locked screen,
//! display off, battery, remote session, listed programs, covered monitors, and when the sound
//! must be silent (free desktop, focus, others playing sound: `super::others`).
//!
//! The engine asks all functions at the start, after settings changed, when the stacking order
//! or the active window of the desktop changed (X11), on [`Command::Recheck`] and when
//! [`Rest::next_check`] is due. `reason` and `covered` do the work; `sound_allowed`, `half_rate`
//! and `next_check` are asked in every turn of the frame loop and only return what is known.
//!
//! Lock, display power and the window report of our GNOME extension arrive over D-Bus, read from
//! `gdbus monitor` processes on their own threads. Without the extension the windows come from
//! X11, which does not see native Wayland windows.
//!
//! [`Command::Recheck`]: super::control::Command::Recheck

use std::io::{BufRead, BufReader};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command as Process, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windmill_cat::world::Rect;
use x11rb::connection::Connection;
use x11rb::protocol::dpms::{ConnectionExt as _, DPMSMode};
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _};
use x11rb::rust_connection::RustConnection;

use super::control::{Command, Sender};
use super::others::{self, Hold, Watch};
use crate::i18n::tr;
use crate::settings::Settings;

/// What the windows leave of one monitor.
#[derive(Clone, Debug, PartialEq)]
struct Monitor {
    rect: Rect,
    covered: bool,
    /// Normal windows on it.
    open: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Windows {
    monitors: Vec<Monitor>,
    /// No program has the focus.
    desktop_focused: bool,
}

/// What the D-Bus threads have heard.
#[derive(Default)]
struct Heard {
    locked: bool,
    display_off: bool,
    /// From the GNOME extension; None without it.
    windows: Option<Windows>,
}

#[derive(Clone, Copy)]
enum Source {
    ScreenSaver(&'static str),
    DisplayPower,
    Extension,
}

pub struct Rest {
    heard: Arc<Mutex<Heard>>,
    x: Option<X>,
    gnome: bool,
    remote: bool,
    on_battery: bool,
    windows: Windows,
    next: Option<Instant>,
    commands: Sender,
    /// The other programs' sound, while ours has to give way to it.
    others: Option<Watch>,
    /// When `others` was started last.
    watched: Option<Instant>,
    /// When the silence for them ends by itself.
    release: Option<Instant>,
}

/// Between tries to reach a sound server that is not there.
const WATCH_RETRY: Duration = Duration::from_secs(10);

impl Rest {
    pub fn new(commands: Sender) -> Rest {
        let heard = Arc::new(Mutex::new(Heard::default()));
        let gnome = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.to_ascii_lowercase().contains("gnome"));
        let sources: &[Source] = if gnome {
            &[Source::ScreenSaver("org.gnome.ScreenSaver"), Source::DisplayPower, Source::Extension]
        } else {
            &[Source::ScreenSaver("org.freedesktop.ScreenSaver")]
        };
        for &source in sources {
            let (heard, commands) = (heard.clone(), commands.clone());
            std::thread::spawn(move || watch(source, &heard, &commands));
        }
        Rest { heard, x: X::connect(), gnome, remote: remote_session(), on_battery: false, windows: Windows::default(), next: None, commands, others: None, watched: None, release: None }
    }

    /// Watch the other programs' sound only while ours is on and gives way to it. True while
    /// there is no server and another try is due later.
    fn watch_others(&mut self, settings: &Settings) -> bool {
        if !(settings.sound && settings.sound_yield) {
            (self.others, self.watched) = (None, None);
            return false;
        }
        let working = |w: &Option<Watch>| w.as_ref().is_some_and(|w| !w.lost());
        if !working(&self.others) && self.watched.is_none_or(|t| t.elapsed() >= WATCH_RETRY) {
            self.watched = Some(Instant::now());
            self.others = Watch::start(self.commands.clone());
        }
        // A watch that fails from here on says so with a recheck.
        others::available() && !working(&self.others)
    }

    /// Why everything rests (locked, display off, battery, remote, program), if it does; a
    /// translated word for the tray.
    pub fn reason(&mut self, settings: &Settings) -> Option<String> {
        let mut wait: Option<u64> = None;
        let mut poll = |seconds: u64| wait = Some(wait.map_or(seconds, |w| w.min(seconds)));
        self.on_battery = false;
        // `sound_allowed` sets it again.
        self.release = None;
        if self.watch_others(settings) {
            poll(WATCH_RETRY.as_secs());
        }
        if settings.battery != 0 {
            let (battery, there) = power(Path::new("/sys/class/power_supply"));
            self.on_battery = battery;
            if there {
                poll(30);
            }
        }
        let program = if settings.pause_programs.is_empty() {
            None
        } else {
            poll(5);
            running_program(Path::new("/proc"), &settings.pause_programs)
        };
        let (locked, mut display_off, report) = {
            let heard = self.heard.lock().unwrap_or_else(|e| e.into_inner());
            (heard.locked, heard.display_off, heard.windows.clone())
        };
        // GNOME says when the display sleeps; elsewhere only the X server knows.
        if !self.gnome {
            if let Some(off) = self.x.as_ref().and_then(X::display_off) {
                display_off = off;
                poll(10);
            }
        }
        self.windows = Windows { monitors: Vec::new(), desktop_focused: true };
        if settings.pause_when_covered || settings.sound && (settings.sound_only_free || settings.sound_only_focus) {
            match report {
                Some(w) => self.windows = w,
                None => {
                    if let Some(x) = &self.x {
                        self.windows = x.windows();
                        // Moving and maximizing do not change the stacking order.
                        poll(2);
                    }
                }
            }
        }
        self.next = wait.map(|s| Instant::now() + Duration::from_secs(s));
        let word = |german, english| Some(tr(german, english).to_string());
        if locked {
            word("gesperrt", "locked")
        } else if display_off {
            word("Bildschirm aus", "display off")
        } else if settings.pause_remote && self.remote {
            word("Fernzugriff", "remote session")
        } else if self.on_battery && settings.battery == 2 {
            word("Akku", "battery")
        } else {
            program
        }
    }

    /// Why the window over `monitors` (one, or all when spanned) rests because windows hide it.
    /// Only asked with the setting `pause_wenn_verdeckt`.
    pub fn covered(&mut self, _settings: &Settings, monitors: &[Rect]) -> Option<String> {
        let all = self.x.as_ref().map(X::monitors).unwrap_or_default();
        all_covered(&self.windows, &all, monitors).then(|| tr("verdeckt", "covered").to_string())
    }

    /// False while a sound rule asks for silence (free desktop, focus, others playing).
    pub fn sound_allowed(&mut self, settings: &Settings) -> bool {
        let others = self.others.as_ref().filter(|_| settings.sound_yield).map_or(Hold::Free, |w| w.hold(Instant::now()));
        self.release = match others {
            Hold::Until(t) => Some(t),
            _ => None,
        };
        others == Hold::Free && !(settings.sound_only_free && self.windows.monitors.iter().any(|m| m.open > 0) || settings.sound_only_focus && !self.windows.desktop_focused)
    }

    /// Half the frame rate (battery with `akku = sparen`).
    pub fn half_rate(&self, settings: &Settings) -> bool {
        self.on_battery && settings.battery == 1
    }

    /// When to ask again without any event (None: not at all).
    pub fn next_check(&self) -> Option<Instant> {
        self.next.into_iter().chain(self.release).min()
    }
}

// ---- windows ------------------------------------------------------------------------------

/// Whether every one of `ours` is covered. The compositor may count in other units than X11
/// (scaling), so a monitor without an equal rectangle is found by its place from left to right.
fn all_covered(windows: &Windows, x_monitors: &[Rect], ours: &[Rect]) -> bool {
    let order = |a: &Rect, b: &Rect| a.l.total_cmp(&b.l).then(a.t.total_cmp(&b.t));
    let mut theirs: Vec<&Monitor> = windows.monitors.iter().collect();
    theirs.sort_by(|a, b| order(&a.rect, &b.rect));
    let mut xs = x_monitors.to_vec();
    xs.sort_by(order);
    !ours.is_empty()
        && ours.iter().all(|r| {
            let found = theirs.iter().find(|m| m.rect == *r).or_else(|| {
                let rank = xs.iter().position(|x| x == r)?;
                theirs.get(rank).filter(|_| theirs.len() == xs.len())
            });
            found.is_some_and(|m| m.covered)
        })
}

/// A normal, visible window.
struct Window {
    rect: Rect,
    /// Maximized or full screen.
    fills: bool,
}

/// As `CoverCheck` on Windows: a maximized or monitor-sized window hides its monitor, and so do
/// several windows that together leave nothing free.
fn judge(monitor: Rect, windows: &[Window]) -> Monitor {
    let mut free = vec![monitor];
    let (mut covered, mut open) = (false, 0);
    for w in windows {
        let r = w.rect;
        let whole = r.l <= monitor.l && r.t <= monitor.t && r.r >= monitor.r && r.b >= monitor.b;
        // A window belongs to the monitor that holds its middle.
        let (cx, cy) = ((r.l + r.r) / 2.0, (r.t + r.b) / 2.0);
        let here = cx >= monitor.l && cx < monitor.r && cy >= monitor.t && cy < monitor.b;
        if !whole && !here {
            continue;
        }
        open += 1;
        covered |= whole || w.fills;
        free = free.iter().flat_map(|&f| subtract(f, r)).collect();
    }
    Monitor { rect: monitor, covered: covered || free.is_empty(), open }
}

/// What is left of `a` without `b`.
fn subtract(a: Rect, b: Rect) -> Vec<Rect> {
    if b.l >= a.r || b.r <= a.l || b.t >= a.b || b.b <= a.t {
        return vec![a];
    }
    let (top, bottom) = (a.t.max(b.t), a.b.min(b.b));
    [Rect::new(a.l, a.t, a.r, top), Rect::new(a.l, bottom, a.r, a.b), Rect::new(a.l, top, b.l, bottom), Rect::new(b.r, top, a.r, bottom)]
        .into_iter()
        .filter(|r| r.r > r.l && r.b > r.t)
        .collect()
}

/// A connection of our own, for questions the engine's does not answer.
struct X {
    conn: RustConnection,
    root: u32,
}

impl X {
    fn connect() -> Option<X> {
        let (conn, screen) = x11rb::connect(None).ok()?;
        let root = conn.setup().roots.get(screen)?.root;
        Some(X { conn, root })
    }

    fn atom(&self, name: &str) -> u32 {
        self.conn.intern_atom(false, name.as_bytes()).ok().and_then(|c| c.reply().ok()).map_or(0, |r| r.atom)
    }

    fn prop(&self, window: u32, atom: u32, kind: AtomEnum) -> Vec<u32> {
        let reply = self.conn.get_property(false, window, atom, kind, 0, 4096).ok().and_then(|c| c.reply().ok());
        reply.and_then(|r| r.value32().map(Iterator::collect)).unwrap_or_default()
    }

    fn monitors(&self) -> Vec<Rect> {
        let reply = self.conn.randr_get_monitors(self.root, true).ok().and_then(|c| c.reply().ok());
        let mut found: Vec<Rect> = reply.map_or_else(Vec::new, |r| {
            r.monitors.iter().map(|m| Rect::new(f32::from(m.x), f32::from(m.y), f32::from(m.x) + f32::from(m.width), f32::from(m.y) + f32::from(m.height))).collect()
        });
        if found.is_empty() {
            if let Some(s) = self.conn.setup().roots.iter().find(|s| s.root == self.root) {
                found.push(Rect::new(0.0, 0.0, f32::from(s.width_in_pixels), f32::from(s.height_in_pixels)));
            }
        }
        found
    }

    fn display_off(&self) -> Option<bool> {
        let info = self.conn.dpms_info().ok()?.reply().ok()?;
        Some(info.state && info.power_level != DPMSMode::ON)
    }

    fn windows(&self) -> Windows {
        let (types, state, desktop) = (self.atom("_NET_WM_WINDOW_TYPE"), self.atom("_NET_WM_STATE"), self.atom("_NET_WM_DESKTOP"));
        let shell = [self.atom("_NET_WM_WINDOW_TYPE_DESKTOP"), self.atom("_NET_WM_WINDOW_TYPE_DOCK")];
        let (hidden, full) = (self.atom("_NET_WM_STATE_HIDDEN"), self.atom("_NET_WM_STATE_FULLSCREEN"));
        let (vert, horz) = (self.atom("_NET_WM_STATE_MAXIMIZED_VERT"), self.atom("_NET_WM_STATE_MAXIMIZED_HORZ"));
        let current = self.prop(self.root, self.atom("_NET_CURRENT_DESKTOP"), AtomEnum::CARDINAL).first().copied();
        let is_shell = |w: u32| self.prop(w, types, AtomEnum::ATOM).iter().any(|t| shell.contains(t));
        let mut windows = Vec::new();
        for w in self.prop(self.root, self.atom("_NET_CLIENT_LIST_STACKING"), AtomEnum::WINDOW) {
            let states = self.prop(w, state, AtomEnum::ATOM);
            let on = self.prop(w, desktop, AtomEnum::CARDINAL).first().copied();
            let elsewhere = matches!((on, current), (Some(a), Some(b)) if a != b && a != u32::MAX);
            if states.contains(&hidden) || elsewhere || is_shell(w) {
                continue;
            }
            let Some(geo) = self.conn.get_geometry(w).ok().and_then(|c| c.reply().ok()) else { continue };
            let Some(pos) = self.conn.translate_coordinates(w, self.root, 0, 0).ok().and_then(|c| c.reply().ok()) else { continue };
            let (l, t) = (f32::from(pos.dst_x), f32::from(pos.dst_y));
            let rect = Rect::new(l, t, l + f32::from(geo.width), t + f32::from(geo.height));
            windows.push(Window { rect, fills: states.contains(&full) || states.contains(&vert) && states.contains(&horz) });
        }
        let active = self.prop(self.root, self.atom("_NET_ACTIVE_WINDOW"), AtomEnum::WINDOW).first().copied().unwrap_or(0);
        Windows { monitors: self.monitors().into_iter().map(|m| judge(m, &windows)).collect(), desktop_focused: active == 0 || is_shell(active) }
    }
}

// ---- D-Bus --------------------------------------------------------------------------------

const EXTENSION_PATH: &str = "/io/github/teaage/Windmill";

impl Source {
    /// Bus name and object.
    fn address(self) -> (&'static str, &'static str) {
        match self {
            Source::ScreenSaver("org.gnome.ScreenSaver") => ("org.gnome.ScreenSaver", "/org/gnome/ScreenSaver"),
            Source::ScreenSaver(name) => (name, "/org/freedesktop/ScreenSaver"),
            Source::DisplayPower => ("org.gnome.Mutter.DisplayConfig", "/org/gnome/Mutter/DisplayConfig"),
            Source::Extension => ("org.gnome.Shell", EXTENSION_PATH),
        }
    }

    /// Ask for the present state; the answer in `gdbus call`'s notation.
    fn ask(self) -> Option<String> {
        let (name, path) = self.address();
        let (method, args): (String, &[&str]) = match self {
            Source::ScreenSaver(_) => (format!("{name}.GetActive"), &[]),
            Source::DisplayPower => ("org.freedesktop.DBus.Properties.Get".into(), &["org.gnome.Mutter.DisplayConfig", "PowerSaveMode"]),
            Source::Extension => ("io.github.teaage.Windmill.GetState".into(), &[]),
        };
        let out = Process::new("gdbus")
            .args(["call", "--session", "--timeout", "5", "--dest", name, "--object-path", path, "--method", &method])
            .args(args)
            .stderr(Stdio::null())
            .output()
            .ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    }

    /// Take over an answer or a signal line; None (or another line) leaves things as they are.
    fn take(self, line: &str, heard: &mut Heard) {
        match self {
            Source::ScreenSaver(_) if line.starts_with('(') || line.contains(".ActiveChanged ") => heard.locked = line.contains("(true"),
            Source::DisplayPower => {
                // "(<0>,)" or "... {'PowerSaveMode': <3>} ..."
                let at = if line.starts_with("(<") { Some(2) } else { line.find("'PowerSaveMode': <").map(|i| i + 18) };
                if let Some(mode) = at.and_then(|i| line[i..].split('>').next()?.parse::<i32>().ok()) {
                    heard.display_off = mode > 0;
                }
            }
            Source::Extension if line.starts_with('(') || line.contains(".Changed ") => heard.windows = line.split('\'').nth(1).and_then(parse_report),
            _ => {}
        }
    }

    fn forget(self, heard: &mut Heard) {
        match self {
            Source::ScreenSaver(_) => heard.locked = false,
            Source::DisplayPower => heard.display_off = false,
            Source::Extension => heard.windows = None,
        }
    }
}

/// The extension's state: `left,top,width,height,covered,open;...|desktop focused`.
fn parse_report(text: &str) -> Option<Windows> {
    let (list, focused) = text.split_once('|')?;
    let monitors = list.split(';').map(|m| {
        let n: Vec<i32> = m.split(',').map(str::parse).collect::<Result<_, _>>().ok()?;
        let &[l, t, w, h, covered, open] = n.as_slice() else { return None };
        Some(Monitor { rect: Rect::new(l as f32, t as f32, (l + w) as f32, (t + h) as f32), covered: covered != 0, open: open as u32 })
    });
    Some(Windows { monitors: monitors.collect::<Option<_>>()?, desktop_focused: focused == "1" })
}

/// Follow one D-Bus object with `gdbus monitor`, and wake the engine when something changed.
fn watch(source: Source, heard: &Mutex<Heard>, commands: &Sender) {
    let (name, path) = source.address();
    let update = |change: &dyn Fn(&mut Heard)| {
        let mut heard = heard.lock().unwrap_or_else(|e| e.into_inner());
        let before = (heard.locked, heard.display_off, heard.windows.clone());
        change(&mut heard);
        if before != (heard.locked, heard.display_off, heard.windows.clone()) {
            commands.send(Command::Recheck);
        }
    };
    // A few tries, in case gdbus dies; the bus going away ends the session anyway.
    for _ in 0..5 {
        let mut command = Process::new("gdbus");
        command.args(["monitor", "--session", "--dest", name, "--object-path", path]).env("LC_ALL", "C.UTF-8").stdout(Stdio::piped()).stderr(Stdio::null());
        // SAFETY: prctl is async-signal-safe; the child ends with this thread, i.e. with us.
        unsafe {
            command.pre_exec(|| {
                prctl(1 /* PR_SET_PDEATHSIG */, 15 /* SIGTERM */, 0, 0, 0);
                Ok(())
            });
        }
        let Ok(mut child) = command.spawn() else {
            super::log(&format!("gdbus is missing: {name} is not watched"));
            return;
        };
        let Some(out) = child.stdout.take() else { return };
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            if line.starts_with("The name ") {
                // Subscribed by now, so asking cannot miss a change.
                match line.contains(" is owned by ").then(|| source.ask()).flatten() {
                    Some(answer) => update(&|h| source.take(answer.trim(), h)),
                    None => update(&|h| source.forget(h)),
                }
            } else if line.starts_with(path) {
                update(&|h| source.take(&line, h));
            }
        }
        let _ = child.kill();
        let _ = child.wait();
        update(&|h| source.forget(h));
        std::thread::sleep(Duration::from_secs(5));
    }
}

extern "C" {
    fn prctl(option: i32, a: u64, b: u64, c: u64, d: u64) -> i32;
}

// ---- power, programs, remote --------------------------------------------------------------

/// Whether the computer runs on its battery, and whether it has one at all.
fn power(supplies: &Path) -> (bool, bool) {
    let (mut mains, mut online, mut battery, mut discharging) = (false, false, false, false);
    for dir in std::fs::read_dir(supplies).into_iter().flatten().flatten().map(|e| e.path()) {
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap_or_default().trim().to_string();
        // Mice and headsets have batteries of their own.
        if read("scope") == "Device" {
            continue;
        }
        match read("type").as_str() {
            "Battery" => {
                battery = true;
                discharging |= read("status") == "Discharging";
            }
            "Mains" | "USB" => {
                mains = true;
                online |= read("online") == "1";
            }
            _ => {}
        }
    }
    (battery && !online && (mains || discharging), battery)
}

/// The first listed program that runs. Names match the process or its command's file name,
/// with or without `.exe` (Wine).
fn running_program(proc: &Path, programs: &[String]) -> Option<String> {
    let own = std::process::id().to_string();
    for entry in std::fs::read_dir(proc).ok()?.flatten() {
        let id = entry.file_name();
        if id.to_str().is_none_or(|n| n == own || !n.bytes().all(|b| b.is_ascii_digit())) {
            continue;
        }
        // `comm` is cut off after 15 bytes; the command line is not.
        let comm = std::fs::read_to_string(entry.path().join("comm")).unwrap_or_default();
        let cmdline = std::fs::read(entry.path().join("cmdline")).unwrap_or_default();
        let first = String::from_utf8_lossy(cmdline.split(|&b| b == 0).next().unwrap_or_default()).into_owned();
        let names = [comm.trim(), first.rsplit(['/', '\\']).next().unwrap_or_default()];
        let found = programs.iter().find(|p| {
            let p = p.trim().to_lowercase();
            names.iter().map(|n| n.to_lowercase()).any(|n| !n.is_empty() && (n == p || n == format!("{p}.exe") || format!("{n}.exe") == p))
        });
        if let Some(p) = found {
            return Some(p.clone());
        }
    }
    None
}

/// Whether this is a remote desktop session (it stays what it is until logout).
fn remote_session() -> bool {
    if std::env::var_os("XRDP_SESSION").is_some() || std::env::var_os("SSH_CONNECTION").is_some() {
        return true;
    }
    let id = std::env::var("XDG_SESSION_ID").unwrap_or_else(|_| "auto".into());
    let out = Process::new("loginctl").args(["show-session", &id, "--property=Remote"]).stderr(Stdio::null()).output();
    out.is_ok_and(|o| o.stdout.starts_with(b"Remote=yes"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect::new(0.0, 0.0, 100.0, 100.0);

    fn window(l: f32, t: f32, r: f32, b: f32, fills: bool) -> Window {
        Window { rect: Rect::new(l, t, r, b), fills }
    }

    #[test]
    fn maximized_or_together_hides_a_monitor() {
        let m = judge(SCREEN, &[window(10.0, 10.0, 50.0, 50.0, false)]);
        assert_eq!((m.covered, m.open), (false, 1));
        assert!(judge(SCREEN, &[window(0.0, 10.0, 100.0, 100.0, true)]).covered);
        assert!(judge(SCREEN, &[window(0.0, 0.0, 60.0, 100.0, false), window(60.0, 0.0, 100.0, 100.0, false)]).covered);
        // Maximized on the neighbour, sticking over a little.
        assert_eq!(judge(SCREEN, &[window(95.0, 0.0, 205.0, 100.0, true)]).open, 0);
    }

    #[test]
    fn the_report_of_the_extension_and_matching_monitors() {
        let w = parse_report("0,0,100,100,1,2;100,0,100,100,0,0|0").unwrap();
        let (a, b) = (SCREEN, Rect::new(100.0, 0.0, 200.0, 100.0));
        assert!(all_covered(&w, &[a, b], &[a]) && !all_covered(&w, &[a, b], &[b]) && !all_covered(&w, &[a, b], &[a, b]));
        // Scaled X coordinates: the left monitor is still the left one.
        let (big, other) = (Rect::new(0.0, 0.0, 200.0, 200.0), Rect::new(200.0, 0.0, 400.0, 200.0));
        assert!(all_covered(&w, &[other, big], &[big]) && !all_covered(&w, &[other, big], &[other]));
        assert_eq!(parse_report(""), None);
    }

    #[test]
    fn gdbus_lines() {
        let mut heard = Heard::default();
        let saver = Source::ScreenSaver("org.gnome.ScreenSaver");
        saver.take("/org/gnome/ScreenSaver: org.gnome.ScreenSaver.ActiveChanged (true,)", &mut heard);
        assert!(heard.locked);
        saver.take("(false,)", &mut heard);
        assert!(!heard.locked);
        Source::DisplayPower.take("/x: org.freedesktop.DBus.Properties.PropertiesChanged ('a', {'PowerSaveMode': <3>}, @as [])", &mut heard);
        assert!(heard.display_off);
        Source::DisplayPower.take("(<0>,)", &mut heard);
        assert!(!heard.display_off);
        Source::Extension.take("/x: io.github.teaage.Windmill.Changed ('0,0,100,100,1,1|1',)", &mut heard);
        assert!(heard.windows.as_ref().is_some_and(|w| w.desktop_focused && w.monitors[0].covered));
        Source::Extension.take("/x: io.github.teaage.Windmill.Changed ('',)", &mut heard);
        assert!(heard.windows.is_none());
    }

    #[test]
    fn battery_and_programs() {
        let dir = std::env::temp_dir().join(format!("windmill-rest-{}", std::process::id()));
        let put = |path: &str, text: &str| {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        put("power/BAT0/type", "Battery\n");
        put("power/BAT0/status", "Discharging\n");
        put("power/AC/type", "Mains\n");
        put("power/AC/online", "0\n");
        assert_eq!(power(&dir.join("power")), (true, true));
        put("power/AC/online", "1\n");
        assert_eq!(power(&dir.join("power")), (false, true));
        assert_eq!(power(&dir.join("nothing")), (false, false));
        put("proc/1/comm", "wine64-preloade\n");
        put("proc/1/cmdline", "C:\\Games\\Game.exe\0-x\0");
        let find = |name: &str| running_program(&dir.join("proc"), &[name.to_string()]);
        assert_eq!(find("game").as_deref(), Some("game"));
        assert_eq!(find("game.exe").as_deref(), Some("game.exe"));
        assert_eq!(find("gam"), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
