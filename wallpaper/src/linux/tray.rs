//! The tray icon: a StatusNotifierItem with the menu of the Windows tray (`show_menu` in
//! `app.rs`), served as `com.canonical.dbusmenu` by [`super::sni`] ([`menu`] holds what it
//! lists).
//!
//! D-Bus runs on a thread of its own, which sleeps until the bus or the engine has something.
//! Everything the menu does is a [`Command`] sent on `commands` (settings changes as
//! `Command::Edit`), except starting with the system, the cat and the settings window, which are
//! files and processes of their own. The engine hands over what the menu shows with
//! [`Tray::update`] whenever it changed.
//!
//! [`Command`]: super::control::Command

mod menu;

use std::process::Stdio;
use std::sync::mpsc;
use std::thread::JoinHandle;

use windmill_cat::mood::Character;

use super::control::{self, Command, Sender};
use super::dbus;
use super::sni::{self, Request, Sni};
use super::wake::{self, Waker};
use super::{install, log};
use crate::i18n::tr;
use crate::katze::config::Config;
use crate::library;
use crate::settings::Settings;

/// One window of the wallpaper, for the menu and tooltip.
#[derive(Clone, PartialEq, Debug)]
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
pub struct State {
    pub settings: Settings,
    pub paused: bool,
    pub muted: bool,
    pub resting: Option<String>,
    pub screens: Vec<ScreenState>,
    /// Connected monitors (one window may span them).
    pub monitors: usize,
    /// Their refresh rate.
    pub refresh: u32,
}

/// What the tray asks the system, replaced in tests.
#[derive(Clone, Copy)]
struct Host {
    library: fn(&Settings) -> Vec<library::Entry>,
    autostart: fn() -> bool,
    cat: fn() -> bool,
    character: fn() -> Character,
}

const SYSTEM: Host = Host { library: library::scan_cached, autostart: autostart_on, cat: || control::cat_pid(&control::runtime_dir()).is_some(), character };

/// The cat's personality, from `katze.ini`.
fn character() -> Character {
    Character::parse(&Config::load(&Config::path(&crate::settings::dir())).character)
}

/// Whether the autostart entry starts this program.
fn autostart_on() -> bool {
    let Some(config) = crate::settings::dir().parent().map(|p| p.to_path_buf()) else { return false };
    let (Ok(text), Ok(exe)) = (std::fs::read_to_string(config.join("autostart/windmill-wallpaper.desktop")), std::env::current_exe()) else { return false };
    entry_starts(&text, &exe.to_string_lossy())
}

/// Whether a desktop entry as written by [`install::set_autostart`] starts `exe` and is on.
fn entry_starts(text: &str, exe: &str) -> bool {
    let quoted: String = exe.chars().flat_map(|c| if matches!(c, '"' | '\\' | '`' | '$') { vec!['\\', c] } else { vec![c] }).collect();
    let line = format!("Exec=\"{quoted}\"");
    text.lines().any(|l| l.starts_with(&line)) && !text.lines().any(|l| matches!(l.trim(), "Hidden=true" | "X-GNOME-Autostart-enabled=false"))
}

/// Start this program again with `arg`, on its own.
pub(super) fn start_self(arg: &str) -> Result<(), String> {
    use std::os::unix::process::CommandExt;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut child = std::process::Command::new(exe).arg(arg).stdin(Stdio::null()).stdout(Stdio::null()).process_group(0).spawn().map_err(|e| e.to_string())?;
    // Collect it when it ends, or it stays a zombie.
    std::thread::spawn(move || child.wait());
    Ok(())
}

enum Update {
    State(Box<State>),
    Stop,
}

pub struct Tray {
    updates: mpsc::Sender<Update>,
    waker: Waker,
    thread: Option<JoinHandle<()>>,
}

impl Tray {
    /// None where there is no tray (no session bus).
    pub fn start(commands: Sender) -> Option<Tray> {
        Self::start_on(&dbus::session_address()?, commands, SYSTEM).map_err(|e| log(&format!("no tray icon: {e}"))).ok()
    }

    fn start_on(address: &str, commands: Sender, host: Host) -> Result<Tray, String> {
        let mut sni = Sni::open(address, "windmill-wallpaper", "Windmühle", 1)?;
        sni.set_icon(sni::pixmaps(&crate::icon::windmill_bgra))?;
        let waker = Waker::new()?;
        let (updates, inbox) = mpsc::channel();
        let server = Server { sni, commands, host, state: None, entries: Vec::new(), listed_for: None, scenes: Vec::new() };
        let wake = waker.clone();
        let thread = std::thread::Builder::new().name("tray".into()).spawn(move || server.run(&inbox, &wake)).map_err(|e| e.to_string())?;
        Ok(Tray { updates, waker, thread: Some(thread) })
    }

    /// Called after changes and every 30 seconds (for the progress text).
    pub fn update(&mut self, state: State) {
        if self.updates.send(Update::State(Box::new(state))).is_ok() {
            self.waker.wake();
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        let _ = self.updates.send(Update::Stop);
        self.waker.wake();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

// ---- the thread -----------------------------------------------------------------------------

struct Server {
    sni: Sni,
    commands: Sender,
    host: Host,
    state: Option<State>,
    entries: Vec<library::Entry>,
    /// The folders and language `entries` was listed for.
    listed_for: Option<(Vec<String>, bool)>,
    scenes: menu::Scenes,
}

impl Server {
    fn run(mut self, updates: &mpsc::Receiver<Update>, waker: &Waker) {
        loop {
            if !self.sni.pending() {
                wake::wait(&[self.sni.fd(), waker.fd()], None);
            }
            waker.clear();
            let mut newest = None;
            for u in updates.try_iter() {
                match u {
                    Update::State(s) => newest = Some(s),
                    Update::Stop => return,
                }
            }
            let done = newest.map_or(Ok(()), |s| self.take(*s)).and_then(|()| self.receive());
            if let Err(e) = done {
                log(&format!("tray: {e}"));
                return;
            }
        }
    }

    fn take(&mut self, state: State) -> Result<(), String> {
        let first = self.state.is_none();
        let key = (state.settings.folders.clone(), crate::i18n::english());
        if self.listed_for.as_ref() != Some(&key) {
            // A changed language must not come out of the cache.
            self.entries = if self.listed_for.as_ref().is_some_and(|(_, english)| *english != key.1) { library::scan(&state.settings) } else { (self.host.library)(&state.settings) };
            self.listed_for = Some(key);
        }
        let tooltip = format!("Windmühle · {}", menu::status_line(&state));
        self.state = Some(state);
        self.rebuild()?;
        self.sni.set_tooltip(&tooltip)?;
        if first {
            self.sni.register()?;
        }
        Ok(())
    }

    /// Answer the tray; clicks and the menu opening are handled here.
    fn receive(&mut self) -> Result<(), String> {
        let Server { sni, commands, host, state, entries, scenes, .. } = self;
        sni.receive(&mut |sni, request| match request {
            Request::Opening => {
                // Look again at what may have changed unnoticed, and ask the engine for the
                // current progress.
                if let Some(state) = state.as_ref() {
                    *entries = (host.library)(&state.settings);
                }
                commands.send(Command::Recheck);
                rebuild(sni, state.as_ref(), entries, host, scenes)
            }
            Request::Clicked(id) => {
                clicked(sni, id, state.as_ref(), entries, host, scenes, commands)?;
                Ok(false)
            }
        })
    }

    /// Build the menu again and tell the tray what changed. True if entries came or went.
    fn rebuild(&mut self) -> Result<bool, String> {
        rebuild(&mut self.sni, self.state.as_ref(), &self.entries, &self.host, &mut self.scenes)
    }
}

fn rebuild(sni: &mut Sni, state: Option<&State>, entries: &[library::Entry], host: &Host, scenes: &mut menu::Scenes) -> Result<bool, String> {
    let Some(state) = state else { return Ok(false) };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
    let facts = menu::Facts { state, entries, autostart: (host.autostart)(), cat: (host.cat)(), character: (host.character)(), minute: (super::local_time(now).0 * 60.0) as u32 };
    let (root, new_scenes) = menu::build(&facts);
    *scenes = new_scenes;
    sni.set_menu(root)
}

fn clicked(sni: &mut Sni, id: u32, state: Option<&State>, entries: &[library::Entry], host: &Host, scenes: &mut menu::Scenes, commands: &Sender) -> Result<(), String> {
    let Some(state) = state else { return Ok(()) };
    match menu::command(id, state, scenes) {
        Some(menu::Effect::Send(command)) => commands.send(command),
        Some(menu::Effect::Autostart) => {
            let on = !(host.autostart)();
            match install::set_autostart(false, on) {
                Ok(_) => log(if on { "autostart on" } else { "autostart off" }),
                Err(e) => {
                    log(&format!("autostart not changed: {e}"));
                    sni.notify("Windmühle", tr("Der Autostart-Eintrag konnte nicht geändert werden.", "The autostart entry could not be changed."))?;
                }
            }
            rebuild(sni, Some(state), entries, host, scenes)?;
        }
        // She is her own process; whether she is wanted is remembered as on Windows.
        Some(menu::Effect::Cat) => match control::cat_pid(&control::runtime_dir()) {
            Some(pid) => {
                crate::katze::set_wanted(false);
                control::end_process(pid);
            }
            None => {
                crate::katze::set_wanted(true);
                if let Err(e) = start_self("--katze") {
                    log(&format!("cat not started: {e}"));
                }
            }
        },
        // A running cat sees the file change.
        Some(menu::Effect::Character(chosen)) => {
            let path = Config::path(&crate::settings::dir());
            let mut cfg = Config::load(&path);
            cfg.character = chosen.name().into();
            if let Err(e) = cfg.save(&path) {
                log(&format!("katze.ini: {e}"));
            }
            rebuild(sni, Some(state), entries, host, scenes)?;
        }
        Some(menu::Effect::Settings) => {
            if let Err(e) = start_self("--einstellungen") {
                log(&format!("settings not opened: {e}"));
            }
        }
        None => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::linux::dbus::{Connection, Message, Value};
    use crate::linux::sni::{ITEM, ITEM_PATH, MENU, MENU_PATH, PROPERTIES, WATCHER};
    use std::time::Duration;

    #[test]
    fn only_an_entry_for_this_program_that_is_on_counts() {
        let on = "[Desktop Entry]\nExec=\"/a b/w\" --hintergrund\nX-GNOME-Autostart-enabled=true\n";
        assert!(entry_starts(on, "/a b/w"));
        assert!(!entry_starts(on, "/other/w"));
        assert!(!entry_starts(&format!("{on}Hidden=true\n"), "/a b/w"));
        assert!(!entry_starts(&on.replace("=true", "=false"), "/a b/w"));
    }

    /// A bus of its own, so the test never touches the session's.
    struct Bus(std::process::Child, String);

    impl Bus {
        fn start() -> Option<Bus> {
            use std::io::BufRead;
            let mut child = std::process::Command::new("dbus-daemon").args(["--session", "--nofork", "--print-address"]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
            let mut address = String::new();
            std::io::BufReader::new(child.stdout.take()?).read_line(&mut address).ok()?;
            Some(Bus(child, address.trim().to_string()))
        }
    }

    impl Drop for Bus {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    const FAKE: Host = Host {
        library: |_| vec![library::Entry { title: "Spiel".into(), kind: library::Kind::Simulation, source: "eingebaut", value: "leben".into(), preview: None }],
        autostart: || false,
        cat: || false,
        character: || Character::Calm,
    };

    #[test]
    fn a_tray_host_gets_icon_and_menu_and_its_clicks_arrive() {
        let Some(bus) = Bus::start() else { return };
        // The test plays the tray: it owns the watcher's name and calls the item.
        let mut host = Connection::open(&bus.1).unwrap();
        host.bus("RequestName", vec![Value::str(WATCHER), Value::U32(4)]).unwrap();
        let (sender, inbox) = control::channel().unwrap();
        let mut tray = Tray::start_on(&bus.1, sender, FAKE).unwrap();
        let screen = ScreenState { title: "Windmühle".into(), value: "windmuehle".into(), error: None, covered: None, status: String::new() };
        let state = State { settings: Settings::default(), paused: false, muted: false, resting: None, screens: vec![screen], monitors: 1, refresh: 60 };
        tray.update(state.clone());
        let item = format!("org.kde.StatusNotifierItem-{}-1", std::process::id());
        let registered = loop {
            wake::wait(&[host.fd()], Some(Duration::from_secs(5)));
            let messages = host.receive().unwrap();
            if let Some(m) = messages.into_iter().find(|m| m.member == "RegisterStatusNotifierItem") {
                break m;
            }
        };
        assert_eq!(registered.body[0].as_str(), Some(item.as_str()));

        let mut ask = |path: &str, interface: &str, member: &str, body| host.call(Message::call(&item, path, interface, member, body)).unwrap().body;
        let all = ask(ITEM_PATH, PROPERTIES, "GetAll", vec![Value::str(ITEM)]);
        let names: Vec<&str> = all[0].items().iter().filter_map(|e| if let Value::Entry(k, _) = e { k.as_str() } else { None }).collect();
        assert!(["Id", "IconPixmap", "Menu", "ItemIsMenu", "ToolTip"].iter().all(|n| names.contains(n)), "{names:?}");
        let tree = ask(MENU_PATH, MENU, "GetLayout", vec![Value::I32(0), Value::I32(-1), Value::Array("s".into(), vec![])]);
        assert_eq!(tree[1].items()[0], Value::I32(0));
        assert!(tree[1].items()[2].items().len() > 10);

        let click = |id| vec![Value::I32(id), Value::str("clicked"), Value::variant(Value::I32(0)), Value::U32(0)];
        ask(MENU_PATH, MENU, "Event", click(601)); // Pause
        ask(MENU_PATH, MENU, "Event", click(3000)); // the status line does nothing
        ask(MENU_PATH, MENU, "Event", click(606)); // "Next" is not in this menu
        ask(MENU_PATH, MENU, "Event", click(1000)); // the first wallpaper
        ask(MENU_PATH, MENU, "Event", click(699)); // Quit
        let got = inbox.take();
        assert!(matches!(&got[..], [Command::TogglePause, Command::SetWallpaper { screen: None, value }, Command::Quit] if value == "leben"), "{} commands", got.len());

        // Opening asks the engine for fresh state.
        ask(MENU_PATH, MENU, "AboutToShow", vec![Value::I32(0)]);
        assert!(matches!(inbox.take()[..], [Command::Recheck]));
        drop(tray);
        // The bus notices the closed connection a moment later.
        let until = std::time::Instant::now() + Duration::from_secs(5);
        let mut owned = || host.bus("NameHasOwner", vec![Value::str(&item)]).unwrap().body.contains(&Value::Bool(true));
        while owned() && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!owned(), "the icon is gone");
    }
}
