//! The tray icon: a StatusNotifierItem with the menu of the Windows tray (`show_menu` in
//! `app.rs`), served as `com.canonical.dbusmenu` ([`menu`] holds what it lists).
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
use std::time::{Duration, Instant};

use windmill_cat::mood::Character;

use super::control::{self, Command, Sender};
use super::dbus::{self, Connection, Message, Value, CALL, SIGNAL};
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

const ITEM_PATH: &str = "/StatusNotifierItem";
const MENU_PATH: &str = "/MenuBar";
const ITEM: &str = "org.kde.StatusNotifierItem";
const MENU: &str = "com.canonical.dbusmenu";
const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const ICON_SIZES: [usize; 6] = [16, 22, 24, 32, 48, 64];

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
fn start_self(arg: &str) -> Result<(), String> {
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
        let mut bus = Connection::open(address)?;
        let name = format!("org.kde.StatusNotifierItem-{}-1", std::process::id());
        bus.bus("RequestName", vec![Value::str(&name), Value::U32(4)])?;
        // A tray that starts later (or again) must be told about us, like Explorer on Windows.
        let watch = format!("type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged',arg0='{WATCHER}'");
        bus.bus("AddMatch", vec![Value::str(watch)])?;
        let waker = Waker::new()?;
        let (updates, inbox) = mpsc::channel();
        let server = Server { bus, name, commands, host, state: None, entries: Vec::new(), listed_for: None, root: None, scenes: Vec::new(), revision: 1, tooltip: String::new(), opened: None };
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
    bus: Connection,
    name: String,
    commands: Sender,
    host: Host,
    state: Option<State>,
    entries: Vec<library::Entry>,
    /// The folders and language `entries` was listed for.
    listed_for: Option<(Vec<String>, bool)>,
    /// The menu as the tray knows it.
    root: Option<menu::Item>,
    scenes: menu::Scenes,
    revision: u32,
    tooltip: String,
    /// When the menu was opened last.
    opened: Option<Instant>,
}

impl Server {
    fn run(mut self, updates: &mpsc::Receiver<Update>, waker: &Waker) {
        loop {
            if !self.bus.pending() {
                wake::wait(&[self.bus.fd(), waker.fd()], None);
            }
            waker.clear();
            let mut newest = None;
            for u in updates.try_iter() {
                match u {
                    Update::State(s) => newest = Some(s),
                    Update::Stop => return,
                }
            }
            let done = newest.map_or(Ok(()), |s| self.take(*s)).and_then(|()| {
                for m in self.bus.receive()? {
                    self.handle(&m)?;
                }
                Ok(())
            });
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
        let tooltip: String = {
            let tip = format!("Windmühle · {}", menu::status_line(&state));
            // As long as Windows allows.
            String::from_utf16_lossy(&tip.encode_utf16().take(127).collect::<Vec<_>>())
        };
        self.state = Some(state);
        self.rebuild()?;
        if tooltip != self.tooltip {
            self.tooltip = tooltip;
            if !first {
                self.bus.send(Message::signal(ITEM_PATH, ITEM, "NewToolTip", vec![]))?;
            }
        }
        if first {
            self.register()?;
        }
        Ok(())
    }

    /// Show the icon. Without a tray this fails, and the tray's arrival calls it again.
    fn register(&mut self) -> Result<(), String> {
        let name = Value::str(&self.name);
        // The answer does not matter, and waiting for it could deadlock with the watcher asking us.
        let mut call = Message::call(WATCHER, "/StatusNotifierWatcher", WATCHER, "RegisterStatusNotifierItem", vec![name]);
        call.flags = 1;
        self.bus.send(call).map(|_| ())
    }

    /// Build the menu again and tell the tray what changed. True if entries came or went.
    fn rebuild(&mut self) -> Result<bool, String> {
        let Some(state) = &self.state else { return Ok(false) };
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
        let facts = menu::Facts { state, entries: &self.entries, autostart: (self.host.autostart)(), cat: (self.host.cat)(), character: (self.host.character)(), minute: (super::local_time(now).0 * 60.0) as u32 };
        let (root, scenes) = menu::build(&facts);
        self.scenes = scenes;
        let Some(old) = self.root.replace(root) else { return Ok(true) };
        let root = self.root.as_ref().expect("just set");
        let mut changed = Vec::new();
        changes(&old, root, &mut changed);
        let moved = !same_shape(&old, root);
        if !changed.is_empty() {
            let removed = Value::Array("(ias)".into(), Vec::new());
            self.bus.send(Message::signal(MENU_PATH, MENU, "ItemsPropertiesUpdated", vec![Value::Array("(ia{sv})".into(), changed), removed]))?;
        }
        if moved {
            self.revision += 1;
            self.bus.send(Message::signal(MENU_PATH, MENU, "LayoutUpdated", vec![Value::U32(self.revision), Value::I32(0)]))?;
        }
        Ok(moved)
    }

    /// The menu is about to be shown: look again at what may have changed unnoticed, and ask the
    /// engine for the current progress.
    fn open(&mut self) -> Result<bool, String> {
        if self.opened.replace(Instant::now()).is_some_and(|t| t.elapsed() < Duration::from_millis(200)) {
            return Ok(false);
        }
        if let Some(state) = &self.state {
            self.entries = (self.host.library)(&state.settings);
        }
        self.commands.send(Command::Recheck);
        self.rebuild()
    }

    fn clicked(&mut self, id: i32) -> Result<(), String> {
        if !self.root.as_ref().and_then(|r| r.find(id)).is_some_and(|i| i.enabled) {
            return Ok(());
        }
        let Some(state) = &self.state else { return Ok(()) };
        match menu::command(id, state, &self.scenes) {
            Some(menu::Effect::Send(command)) => self.commands.send(command),
            Some(menu::Effect::Autostart) => {
                let on = !(self.host.autostart)();
                match install::set_autostart(false, on) {
                    Ok(_) => log(if on { "autostart on" } else { "autostart off" }),
                    Err(e) => {
                        log(&format!("autostart not changed: {e}"));
                        self.notify(tr("Der Autostart-Eintrag konnte nicht geändert werden.", "The autostart entry could not be changed."))?;
                    }
                }
                self.rebuild()?;
            }
            // She is her own process.
            Some(menu::Effect::Cat) => match control::cat_pid(&control::runtime_dir()) {
                Some(pid) => control::end_process(pid),
                None => {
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
                self.rebuild()?;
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

    fn notify(&mut self, text: &str) -> Result<(), String> {
        let body = vec![Value::str("Windmühle"), Value::U32(0), Value::str(""), Value::str("Windmühle"), Value::str(text), Value::Array("s".into(), vec![]), Value::dict([]), Value::I32(-1)];
        let mut call = Message::call("org.freedesktop.Notifications", "/org/freedesktop/Notifications", "org.freedesktop.Notifications", "Notify", body);
        call.flags = 1;
        self.bus.send(call).map(|_| ())
    }

    fn handle(&mut self, m: &Message) -> Result<(), String> {
        if m.kind == SIGNAL && m.member == "NameOwnerChanged" && m.sender == "org.freedesktop.DBus" {
            let new_owner = m.body.get(2).and_then(Value::as_str).unwrap_or_default();
            if m.body.first().and_then(Value::as_str) == Some(WATCHER) && !new_owner.is_empty() && self.state.is_some() {
                self.register()?;
            }
        }
        if m.kind != CALL {
            return Ok(());
        }
        let answer = self.answer(m)?;
        if m.wants_reply() {
            let reply = match answer {
                Some(body) => Message::reply(m, body),
                None => Message::error_reply(m, "org.freedesktop.DBus.Error.UnknownMethod", &m.member),
            };
            self.bus.send(reply)?;
        }
        Ok(())
    }

    /// The body of the reply to a method call, None if we do not have it.
    fn answer(&mut self, m: &Message) -> Result<Option<Vec<Value>>, String> {
        let arg = |i: usize| m.body.get(i);
        let number = |i: usize| arg(i).and_then(Value::as_i32).unwrap_or(0);
        let text = |i: usize| arg(i).and_then(Value::as_str).unwrap_or_default();
        let numbers = |i: usize| arg(i).map_or_else(Vec::new, |v| v.items().iter().filter_map(Value::as_i32).collect::<Vec<_>>());
        let names = |i: usize| arg(i).map_or_else(Vec::new, |v| v.items().iter().filter_map(Value::as_str).map(str::to_string).collect::<Vec<_>>());
        Ok(match (m.path.as_str(), m.member.as_str()) {
            (_, "Ping") => Some(vec![]),
            (path, "Introspect") => Some(vec![Value::str(introspection(path))]),
            (ITEM_PATH | MENU_PATH, "Get") if m.interface == PROPERTIES => self.properties(&m.path).into_iter().find(|p| p.0 == text(1)).map(|p| vec![Value::variant(p.1)]),
            (ITEM_PATH | MENU_PATH, "GetAll") if m.interface == PROPERTIES => Some(vec![Value::dict(self.properties(&m.path))]),
            // The menu opens by itself (`ItemIsMenu`); trays that call these anyway get no error.
            (ITEM_PATH, "Activate" | "ContextMenu" | "SecondaryActivate" | "Scroll" | "XAyatanaSecondaryActivate" | "ProvideXdgActivationToken") => Some(vec![]),
            (MENU_PATH, "GetLayout") => {
                let wanted = names(2);
                self.root.as_ref().and_then(|r| r.find(number(0))).map(|item| vec![Value::U32(self.revision), layout(item, number(1), &wanted)])
            }
            (MENU_PATH, "GetGroupProperties") => {
                let (ids, wanted) = (numbers(0), names(1));
                let mut out = Vec::new();
                if let Some(root) = &self.root {
                    each(root, &mut |item| {
                        if ids.is_empty() || ids.contains(&item.id) {
                            out.push(Value::Struct(vec![Value::I32(item.id), Value::dict(wire_properties(item, &wanted))]));
                        }
                    });
                }
                Some(vec![Value::Array("(ia{sv})".into(), out)])
            }
            (MENU_PATH, "GetProperty") => self.root.as_ref().and_then(|r| r.find(number(0))).and_then(|item| wire_properties(item, &[]).into_iter().find(|p| p.0 == text(1))).map(|p| vec![Value::variant(p.1)]),
            (MENU_PATH, "Event") => {
                self.event(number(0), text(1))?;
                Some(vec![])
            }
            (MENU_PATH, "EventGroup") => {
                for e in arg(0).map_or(&[][..], Value::items) {
                    if let [id, kind, ..] = e.items() {
                        self.event(id.as_i32().unwrap_or(0), kind.as_str().unwrap_or_default())?;
                    }
                }
                Some(vec![Value::Array("i".into(), vec![])])
            }
            (MENU_PATH, "AboutToShow") => Some(vec![Value::Bool(number(0) == 0 && self.open()?)]),
            (MENU_PATH, "AboutToShowGroup") => {
                let update = numbers(0).contains(&0) && self.open()?;
                let ids = if update { vec![Value::I32(0)] } else { vec![] };
                Some(vec![Value::Array("i".into(), ids), Value::Array("i".into(), vec![])])
            }
            _ => None,
        })
    }

    fn event(&mut self, id: i32, kind: &str) -> Result<(), String> {
        match kind {
            "clicked" => self.clicked(id),
            "opened" if id == 0 => self.open().map(|_| ()),
            _ => Ok(()),
        }
    }

    fn properties(&self, path: &str) -> Vec<(&'static str, Value)> {
        if path == MENU_PATH {
            return vec![("Version", Value::U32(3)), ("TextDirection", Value::str("ltr")), ("Status", Value::str("normal")), ("IconThemePath", Value::Array("s".into(), vec![]))];
        }
        let none = || Value::Array("(iiay)".into(), vec![]);
        let (title, below) = self.tooltip.split_once('\n').unwrap_or((&self.tooltip, ""));
        vec![
            ("Category", Value::str("ApplicationStatus")),
            ("Id", Value::str("windmill-wallpaper")),
            ("Title", Value::str("Windmühle")),
            ("Status", Value::str("Active")),
            ("WindowId", Value::I32(0)),
            ("IconThemePath", Value::str("")),
            ("Menu", Value::Path(MENU_PATH.into())),
            ("ItemIsMenu", Value::Bool(true)),
            ("IconName", Value::str("")),
            ("IconPixmap", icon()),
            ("OverlayIconName", Value::str("")),
            ("OverlayIconPixmap", none()),
            ("AttentionIconName", Value::str("")),
            ("AttentionIconPixmap", none()),
            ("AttentionMovieName", Value::str("")),
            ("ToolTip", Value::Struct(vec![Value::str(""), none(), Value::str(title), Value::str(below)])),
        ]
    }
}

/// The Windows tray icon in the sizes a panel may want, as ARGB in network byte order.
fn icon() -> Value {
    let images = ICON_SIZES.iter().map(|&size| {
        let argb = crate::icon::windmill_bgra(size).chunks_exact(4).flat_map(|p| [p[3], p[2], p[1], p[0]]).collect();
        Value::Struct(vec![Value::I32(size as i32), Value::I32(size as i32), Value::Bytes(argb)])
    });
    Value::Array("(iiay)".into(), images.collect())
}

/// D-Bus menus read `_x` as a keyboard shortcut. The GNOME tray removes only the first such
/// underscore of a label, so exactly that one is doubled.
fn escape(label: &str) -> String {
    let b = label.as_bytes();
    match (1..b.len()).find(|&i| b[i - 1] == b'_' && b[i] != b'_') {
        Some(i) => format!("{}_{}", &label[..i - 1], &label[i - 1..]),
        None => label.to_string(),
    }
}

fn wire_properties(item: &menu::Item, wanted: &[String]) -> Vec<(&'static str, Value)> {
    let mut p = Vec::new();
    if item.separator {
        p.push(("type", Value::str("separator")));
    } else if item.id != 0 {
        p.push(("label", Value::str(escape(&item.label))));
        p.push(("enabled", Value::Bool(item.enabled)));
        let toggle = match item.toggle {
            menu::Toggle::None => None,
            menu::Toggle::Check(on) => Some(("checkmark", on)),
            menu::Toggle::Radio(on) => Some(("radio", on)),
        };
        if let Some((kind, on)) = toggle {
            p.push(("toggle-type", Value::str(kind)));
            p.push(("toggle-state", Value::I32(i32::from(on))));
        }
    }
    if !item.children.is_empty() {
        p.push(("children-display", Value::str("submenu")));
    }
    p.retain(|(name, _)| wanted.is_empty() || wanted.iter().any(|w| w == name));
    p
}

/// `(ia{sv}av)`: an entry with its children down to `depth` levels (-1: all).
fn layout(item: &menu::Item, depth: i32, wanted: &[String]) -> Value {
    let children = if depth == 0 { Vec::new() } else { item.children.iter().map(|c| Value::variant(layout(c, depth - 1, wanted))).collect() };
    Value::Struct(vec![Value::I32(item.id), Value::dict(wire_properties(item, wanted)), Value::Array("v".into(), children)])
}

fn each(item: &menu::Item, f: &mut impl FnMut(&menu::Item)) {
    f(item);
    item.children.iter().for_each(|c| each(c, f));
}

fn same_shape(a: &menu::Item, b: &menu::Item) -> bool {
    a.id == b.id && a.children.len() == b.children.len() && a.children.iter().zip(&b.children).all(|(a, b)| same_shape(a, b))
}

/// The properties of the entries that were there before and look different now.
fn changes(old: &menu::Item, new: &menu::Item, out: &mut Vec<Value>) {
    let mut before = std::collections::HashMap::new();
    each(old, &mut |i| {
        before.insert(i.id, wire_properties(i, &[]));
    });
    each(new, &mut |i| {
        let now = wire_properties(i, &[]);
        if before.get(&i.id).is_some_and(|was| *was != now) {
            out.push(Value::Struct(vec![Value::I32(i.id), Value::dict(now)]));
        }
    });
}

/// What the objects offer. `Activate` is left out on purpose: the GNOME tray would then wait for
/// a double click before opening the menu; Windows opens it at once.
fn introspection(path: &str) -> String {
    let interfaces = match path {
        ITEM_PATH => {
            r#"<interface name="org.kde.StatusNotifierItem"><method name="ContextMenu"><arg type="i" direction="in"/><arg type="i" direction="in"/></method><method name="Scroll"><arg type="i" direction="in"/><arg type="s" direction="in"/></method><signal name="NewToolTip"/></interface>"#
        }
        MENU_PATH => {
            r#"<interface name="com.canonical.dbusmenu"><method name="GetLayout"><arg type="i" direction="in"/><arg type="i" direction="in"/><arg type="as" direction="in"/><arg type="u" direction="out"/><arg type="(ia{sv}av)" direction="out"/></method><method name="GetGroupProperties"><arg type="ai" direction="in"/><arg type="as" direction="in"/><arg type="a(ia{sv})" direction="out"/></method><method name="GetProperty"><arg type="i" direction="in"/><arg type="s" direction="in"/><arg type="v" direction="out"/></method><method name="Event"><arg type="i" direction="in"/><arg type="s" direction="in"/><arg type="v" direction="in"/><arg type="u" direction="in"/></method><method name="EventGroup"><arg type="a(isvu)" direction="in"/><arg type="ai" direction="out"/></method><method name="AboutToShow"><arg type="i" direction="in"/><arg type="b" direction="out"/></method><method name="AboutToShowGroup"><arg type="ai" direction="in"/><arg type="ai" direction="out"/><arg type="ai" direction="out"/></method><signal name="ItemsPropertiesUpdated"><arg type="a(ia{sv})"/><arg type="a(ias)"/></signal><signal name="LayoutUpdated"><arg type="u"/><arg type="i"/></signal></interface>"#
        }
        _ => r#"<node name="StatusNotifierItem"/><node name="MenuBar"/>"#,
    };
    format!("<node>{interfaces}</node>")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn underscores_in_titles_survive_the_tray() {
        // What the GNOME tray does with a label.
        let shown = |s: &str| {
            let b = s.as_bytes();
            match (1..b.len()).find(|&i| b[i - 1] == b'_' && b[i] != b'_') {
                Some(i) => format!("{}{}", &s[..i - 1], &s[i..]),
                None => s.to_string(),
            }
        };
        for label in ["plain", "my_video", "a_b_c", "__x", "ends_", "_"] {
            assert_eq!(shown(&escape(label)), label);
        }
    }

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
