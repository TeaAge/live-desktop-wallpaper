//! The cat on Linux: everything [`super::host`] needs from the system, with the same names and
//! signatures as `katze/windows/`. The host does not know which one it gets.
//!
//! She lives on X11 (under GNOME on Wayland through XWayland): her pictures are override-redirect
//! windows with an alpha channel, filled through shared memory ([`sprite`]); the desktop's map
//! comes from the window manager's lists ([`desk`]); the tray icon and its menu are a
//! StatusNotifierItem ([`crate::linux::sni`]); a right click on her opens her menu as a popup of
//! our own ([`popup`]); sound goes through PulseAudio or PipeWire ([`sound`]). Her process sleeps
//! in `ppoll` on the X connection, the bus and one eventfd until something happens or her next
//! frame is due.

pub mod chat;
mod desk;
pub mod hand;
pub mod icons;
pub mod ui;
mod popup;
mod sound;
mod sprite;

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use x11rb::connection::Connection as _;
use x11rb::protocol::xproto::{Atom, AtomEnum, ChangeWindowAttributesAux, ConnectionExt as _, EventMask, GrabMode, ImageFormat, KeyButMask, ModMask, Window};
use x11rb::protocol::Event;

use super::host::{Ev, LocalTime, Role, ScreenRect};
use crate::i18n::tr;
use crate::linux::dbus;
use crate::linux::sni::{self, Request, Sni};
use crate::linux::wake::{self, Waker};
use crate::linux::x11::X;
use crate::linux::{control, hotkeys, install};
use crate::menu::Item;

pub use desk::DeskWatch;
pub use sound::{SessionWatch, SoundOut, Stream, RATE};
pub use sprite::Sprite;

/// The cat house is a Windows program; on Linux she always lives on the desktop.
pub mod house {
    use crate::house_protocol::{Report, Request};

    /// Whether this system has the cat house.
    pub const AVAILABLE: bool = false;

    /// A link to the cat house, which never exists here.
    pub enum Link {}

    impl Link {
        pub fn open() -> Option<Link> {
            None
        }

        pub fn report(&self) -> Option<Report> {
            match *self {}
        }

        pub fn write_request(&self, _: &Request) {
            match *self {}
        }
    }

    /// Milliseconds on a clock that wraps, as `GetTickCount`.
    pub fn tick() -> u32 {
        super::tick()
    }
}

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const AUTOSTART_LABEL: (&str, &str) = ("Mit der Anmeldung starten", "Start at login");
pub const HOTKEY_LABEL: (&str, &str) = ("Strg+Alt+K", "Ctrl+Alt+K");
/// The system's name, for her AI's picture of where she lives.
pub const SYSTEM_NAME: &str = "Linux";
/// The design that follows the system's.
pub const SYSTEM_LABEL: (&str, &str) = ("Wie das System", "Like the system");
/// How a stored secret (the AI's API key) is kept, for the texts that tell the person.
pub const SECRET_KEPT: (&str, &str) = ("nur für deinen Benutzer lesbar", "readable by your user only");
/// Whether her windows can be left out of screenshots and screen sharing (X11 has no way).
pub const CAN_HIDE_FROM_CAPTURE: bool = false;

/// The switch of a second start that asks her to go to her basket or come out (her hotkey
/// where only the desktop sees keys).
const TOGGLE_ARG: [&str; 2] = ["--umschalten", "--toggle"];

thread_local! {
    static DISPLAY: OnceCell<Result<Rc<X>, String>> = const { OnceCell::new() };
    /// The monitors, until the server says they changed.
    static SCREENS: RefCell<Option<Vec<crate::linux::x11::Screen>>> = const { RefCell::new(None) };
    /// The pointer's buttons at the last [`Shell::sample`] (this frame's).
    static BUTTONS: Cell<u16> = const { Cell::new(0) };
    static ROUND_TRIPS: Cell<u64> = const { Cell::new(0) };
    static START: OnceCell<Instant> = const { OnceCell::new() };
}

/// The X connection of her process, opened by the first caller.
fn display() -> Result<Rc<X>, String> {
    DISPLAY.with(|d| d.get_or_init(|| X::connect().map(Rc::new)).clone())
}

/// A request that waits for its answer went to the server: everything sent before it is done,
/// so shared memory handed over earlier may be written again.
fn round_trip() {
    ROUND_TRIPS.with(|r| r.set(r.get() + 1));
}

fn round_trips() -> u64 {
    ROUND_TRIPS.with(Cell::get)
}

/// Milliseconds since her process started, wrapping like `GetTickCount`.
fn tick() -> u32 {
    START.with(|s| s.get_or_init(Instant::now).elapsed().as_millis() as u32)
}

fn log(text: &str) {
    super::host::log(text);
}

// ---- the system side of her process -----------------------------------------------------------

/// Pointer and input as the system sees them now.
#[derive(Clone, Copy, Default)]
pub struct Sample {
    pub cursor: (i32, i32),
    /// The primary button is down.
    pub button: bool,
    /// Milliseconds on a clock that wraps.
    pub tick: u32,
    /// The time of the last keyboard or mouse input on the same clock.
    pub last_input: u32,
}

/// Wakes her loop from another thread (an AI answer is waiting).
#[derive(Clone)]
pub struct Notifier {
    waker: Waker,
    flag: Arc<AtomicBool>,
}

impl Notifier {
    pub fn wake(&self) {
        self.flag.store(true, Ordering::Relaxed);
        self.waker.wake();
    }
}

struct Atoms {
    stacking: Atom,
    active: Atom,
    workarea: Atom,
}

pub struct Shell {
    x: Rc<X>,
    atoms: Atoms,
    waker: Waker,
    ki: Arc<AtomicBool>,
    /// Her windows that take clicks, and whose they are.
    roles: Rc<RefCell<HashMap<Window, Role>>>,
    /// The pointer shown over her and her toys.
    hand: u32,
    /// Events read from the server before her loop asked for them.
    queue: RefCell<Vec<Event>>,
    lost: Cell<bool>,
    /// Which window the left button went down on.
    pressed: Option<Role>,
    /// The programs' windows whose moves she hears of, and whether the list changed.
    watched: HashSet<Window>,
    clients_changed: bool,
    tray: Option<Sni>,
    /// No session bus: no tray icon, and no new try every few seconds.
    tray_failed: bool,
    /// The tray has the current menu (it asks again when it opens).
    menu_sent: bool,
    /// The menu is wanted by the tray, not as a popup.
    opening: bool,
    icon: dbus::Value,
    /// For notifications when there is no tray.
    bus: RefCell<Option<dbus::Connection>>,
    /// Key codes of the grabbed hotkey.
    hotkey: Vec<u8>,
    /// The hotkey is a keybinding of the desktop (GNOME).
    desk_hotkey: bool,
    /// The last key release: a held key repeats as release and press with the same time.
    released: (u8, u32),
    /// Without XScreenSaver: when a key or the pointer last changed.
    keymap: Cell<[u8; 32]>,
    last_input: Cell<(u32, (i32, i32))>,
}

impl Shell {
    pub fn new(embedded: bool) -> Result<Shell, String> {
        debug_assert!(!embedded, "the wallpaper does not take her in on Linux");
        let shell = Shell::on(display()?)?;
        wake::wake_on_signal(&shell.waker);
        wake::catch_user_signals();
        Ok(shell)
    }

    /// Her side of the system on the connection `x`, without the process's signals.
    fn on(x: Rc<X>) -> Result<Shell, String> {
        if !x.has_argb() {
            return Err("the X server offers no 32-bit visual, so there is no transparency".into());
        }
        let waker = Waker::new()?;
        // Changes of the window stack and of the monitors.
        x.watch_desktop();
        let atoms = Atoms { stacking: x.atom("_NET_CLIENT_LIST_STACKING"), active: x.atom("_NET_ACTIVE_WINDOW"), workarea: x.atom("_NET_WORKAREA") };
        let hand = hand_cursor(&x).unwrap_or(0);
        tick();
        Ok(Shell {
            x,
            atoms,
            waker,
            ki: Arc::new(AtomicBool::new(false)),
            roles: Rc::new(RefCell::new(HashMap::new())),
            hand,
            queue: RefCell::new(Vec::new()),
            lost: Cell::new(false),
            pressed: None,
            watched: HashSet::new(),
            clients_changed: true,
            tray: None,
            tray_failed: false,
            menu_sent: false,
            opening: false,
            icon: dbus::Value::Array("(iiay)".into(), vec![]),
            bus: RefCell::new(None),
            hotkey: Vec::new(),
            desk_hotkey: false,
            released: (0, 0),
            keymap: Cell::new([0; 32]),
            last_input: Cell::new((0, (i32::MIN, i32::MIN))),
        })
    }

    pub fn notifier(&self) -> Notifier {
        Notifier { waker: self.waker.clone(), flag: self.ki.clone() }
    }

    /// A new, hidden window for one picture.
    pub fn sprite(&self, role: Role) -> Result<Sprite, String> {
        let cursor = if matches!(role, Role::Other(_)) { 0 } else { self.hand };
        Sprite::new(self.x.clone(), role, cursor, self.roles.clone())
    }

    /// Read what the server sent so far without waiting. True if something is there.
    fn poll_x(&self) -> bool {
        let mut queue = self.queue.borrow_mut();
        loop {
            match self.x.conn().poll_for_event() {
                Ok(Some(e)) => queue.push(e),
                Ok(None) => break,
                Err(_) => {
                    self.lost.set(true);
                    break;
                }
            }
        }
        !queue.is_empty() || self.lost.get()
    }

    /// Sleep until `d` has passed or something happens.
    pub fn wait(&self, d: Duration) {
        self.x.flush();
        // What x11rb or the bus read already would not wake the poll.
        if self.poll_x() || self.tray.as_ref().is_some_and(Sni::pending) || wake::STOP.load(Ordering::Relaxed) {
            return;
        }
        let mut fds = vec![self.x.fd(), self.waker.fd()];
        if let Some(t) = &self.tray {
            fds.push(t.fd());
        }
        wake::wait(&fds, Some(d));
    }

    /// Handle what the system sent; what concerns her comes back.
    pub fn pump(&mut self) -> Vec<Ev> {
        self.waker.clear();
        self.poll_x();
        let mut out = Vec::new();
        let events = std::mem::take(&mut *self.queue.borrow_mut());
        for e in events {
            self.event(e, &mut out);
        }
        if std::mem::take(&mut self.clients_changed) {
            self.watch_clients();
        }
        if self.lost.get() || wake::STOP.load(Ordering::Relaxed) {
            out.push(Ev::Quit);
        }
        if wake::CALLED.swap(false, Ordering::Relaxed) {
            out.push(Ev::Call);
        }
        if wake::TOGGLED.swap(false, Ordering::Relaxed) {
            out.push(Ev::Hotkey);
        }
        if self.ki.swap(false, Ordering::Relaxed) {
            out.push(Ev::Ki);
        }
        if let Some(tray) = self.tray.as_mut() {
            let mut asked = Vec::new();
            let done = tray.receive(&mut |_, request| {
                asked.push(request);
                Ok(false)
            });
            if let Err(e) = done {
                log(&format!("Symbol im Infobereich: {e}"));
                self.tray = None;
            }
            for r in asked {
                match r {
                    Request::Clicked(id) => out.push(Ev::Command(id)),
                    // Her menu is built by the host: it comes back through `popup`.
                    Request::Opening => {
                        self.opening = true;
                        out.push(Ev::Menu);
                    }
                }
            }
        }
        // One map update for a burst of window changes; her windows go back on top if any of
        // them changed the stack.
        let front = out.iter().any(|e| matches!(e, Ev::Desk { foreground: true }));
        let mut seen = false;
        out.retain(|e| !matches!(e, Ev::Desk { .. }) || !std::mem::replace(&mut seen, true));
        for e in &mut out {
            if let Ev::Desk { foreground } = e {
                *foreground = front;
            }
        }
        out
    }

    fn event(&mut self, e: Event, out: &mut Vec<Ev>) {
        match e {
            Event::ButtonPress(b) => {
                let role = self.roles.borrow().get(&b.event).copied();
                match (role, b.detail) {
                    (Some(r @ Role::Cat(slot)), 1) => {
                        self.pressed = Some(r);
                        out.push(Ev::CatDown(slot));
                    }
                    (Some(r @ Role::Toy(id)), 1) => {
                        self.pressed = Some(r);
                        out.push(Ev::ToyDown(id));
                    }
                    _ => {}
                }
            }
            Event::ButtonRelease(b) => match b.detail {
                // The server keeps sending the pointer to the window it went down on.
                1 => match self.pressed.take() {
                    Some(Role::Cat(slot)) => out.push(Ev::CatUp(slot)),
                    Some(Role::Toy(id)) => out.push(Ev::ToyUp(id)),
                    _ => {}
                },
                3 if matches!(self.roles.borrow().get(&b.event), Some(Role::Cat(_))) => out.push(Ev::Menu),
                _ => {}
            },
            Event::KeyPress(k) if self.hotkey.contains(&k.detail) && (k.detail, k.time) != self.released => out.push(Ev::Hotkey),
            Event::KeyRelease(k) => self.released = (k.detail, k.time),
            Event::MappingNotify(_) if !self.hotkey.is_empty() => {
                self.set_hotkey(false);
                self.set_hotkey(true);
            }
            // A new window or one brought forward: on X11 it can cover her (there is no
            // "topmost"), so the stack and the window in front both put her back on top.
            Event::PropertyNotify(p) if p.window == self.x.root() && (p.atom == self.atoms.stacking || p.atom == self.atoms.active) => {
                self.clients_changed |= p.atom == self.atoms.stacking;
                out.push(Ev::Desk { foreground: true });
            }
            // A program's window moved, was resized, shown or hidden: she rides along at once.
            Event::ConfigureNotify(c) if self.watched.contains(&c.window) => out.push(Ev::Desk { foreground: false }),
            Event::MapNotify(m) if self.watched.contains(&m.window) => out.push(Ev::Desk { foreground: false }),
            Event::UnmapNotify(u) if self.watched.contains(&u.window) => out.push(Ev::Desk { foreground: false }),
            Event::PropertyNotify(p) if p.window == self.x.root() && p.atom == self.atoms.workarea => forget_screens(),
            Event::RandrScreenChangeNotify(_) => {
                forget_screens();
                out.push(Ev::Display);
            }
            _ => {}
        }
    }

    /// Hear of every move and resize of the programs' windows. Their window manager tells the
    /// window itself (ICCCM), so the events come for exactly those windows: her own, which move
    /// every frame, send none.
    fn watch_clients(&mut self) {
        let conn = self.x.conn();
        let list = conn.get_property(false, self.x.root(), self.atoms.stacking, AtomEnum::WINDOW, 0, 4096).ok().and_then(|c| c.reply().ok());
        round_trip();
        let list: HashSet<Window> = list.and_then(|r| r.value32().map(Iterator::collect)).unwrap_or_default();
        for &w in list.difference(&self.watched) {
            // A window that is gone by now answers with an error event, which is ignored.
            let _ = conn.change_window_attributes(w, &ChangeWindowAttributesAux::new().event_mask(EventMask::STRUCTURE_NOTIFY));
        }
        self.watched = list;
    }

    pub fn sample(&self) -> Sample {
        use x11rb::protocol::screensaver::ConnectionExt as _;
        let (conn, root) = (self.x.conn(), self.x.root());
        // Both questions in one round trip.
        let pointer = conn.query_pointer(root);
        let idle = self.x.has_saver().then(|| conn.screensaver_query_info(root));
        let pointer = pointer.ok().and_then(|c| c.reply().ok());
        let idle = idle.and_then(|c| c.ok()?.reply().ok()).map(|r| r.ms_since_user_input);
        round_trip();
        let mask = pointer.as_ref().map_or(0, |p| u16::from(p.mask));
        BUTTONS.with(|b| b.set(mask));
        let cursor = pointer.map_or((0, 0), |p| (i32::from(p.root_x), i32::from(p.root_y)));
        let button = mask & u16::from(KeyButMask::BUTTON1) != 0;
        let tick = tick();
        let last_input = match idle {
            Some(idle) => tick.wrapping_sub(idle),
            None => {
                // Without XScreenSaver: a key that went down or up, or the pointer that moved.
                let keys = conn.query_keymap().ok().and_then(|c| c.reply().ok()).map(|k| k.keys);
                let (mut last, mut at) = self.last_input.get();
                if keys.is_some_and(|k| k != self.keymap.get()) || cursor != at || button {
                    last = tick;
                    at = cursor;
                }
                if let Some(k) = keys {
                    self.keymap.set(k);
                }
                self.last_input.set((last, at));
                last
            }
        };
        Sample { cursor, button, tick, last_input }
    }

    // ---- tray -----------------------------------------------------------------------------

    /// Whether the tray shows her icon.
    pub fn tray_shown(&self) -> bool {
        self.tray.is_some()
    }

    /// Whether [`Shell::update_tray`] wants the menu: the tray keeps it here. Once it has one, it
    /// asks for a fresh one whenever it opens.
    pub fn tray_wants_menu(&self) -> bool {
        self.tray.is_some() && !self.menu_sent
    }

    /// The icon, drawn by `draw(size)` as BGRA with straight alpha.
    pub fn set_icon(&mut self, draw: &dyn Fn(usize) -> Vec<u8>, tip: &str) {
        self.icon = sni::pixmaps(draw);
        if let Some(t) = self.tray.as_mut() {
            let done = t.set_icon(self.icon.clone()).and_then(|()| t.set_tooltip(tip));
            if let Err(e) = done {
                log(&format!("Symbol im Infobereich: {e}"));
            }
        }
    }

    /// Show the icon. False without a session bus.
    pub fn add_tray(&mut self, tip: &str) -> bool {
        if self.tray.is_some() {
            return true;
        }
        if self.tray_failed {
            return false;
        }
        let opened = dbus::session_address().ok_or_else(|| "no session bus".to_string()).and_then(|address| {
            let mut t = Sni::open(&address, "windmill-katze", tr("Windmühle Katze", "Windmill cat"), 1)?;
            t.set_icon(self.icon.clone())?;
            t.set_tooltip(tip)?;
            t.register()?;
            Ok(t)
        });
        match opened {
            Ok(t) => {
                self.tray = Some(t);
                self.menu_sent = false;
                true
            }
            Err(e) => {
                log(&format!("Symbol im Infobereich: {e}"));
                self.tray_failed = true;
                false
            }
        }
    }

    /// The tray was restarted (Windows only: the StatusNotifierItem registers itself again).
    pub fn tray_lost(&mut self) {}

    /// A new tooltip and, where the tray wants it, menu.
    pub fn update_tray(&mut self, tip: &str, menu: Option<Item>) {
        let Some(t) = self.tray.as_mut() else { return };
        let mut done = t.set_tooltip(tip);
        if let Some(menu) = menu {
            done = done.and_then(|()| t.set_menu(menu).map(|_| ()));
            self.menu_sent = true;
        }
        if let Err(e) = done {
            log(&format!("Symbol im Infobereich: {e}"));
        }
    }

    /// A message from her, as a desktop notification.
    pub fn notify(&self, title: &str, text: &str, _tip: &str) {
        let mut bus = self.bus.borrow_mut();
        if bus.is_none() {
            *bus = dbus::session_address().and_then(|a| dbus::Connection::open(&a).ok());
        }
        let sent = bus.as_mut().map_or(Err("no session bus".into()), |b| sni::notify(b, tr("Windmühle Katze", "Windmill cat"), title, text));
        if let Err(e) = sent {
            log(&format!("Mitteilung: {e}"));
            // Opened again next time (the bus may have restarted).
            *bus = None;
        }
    }

    /// Show `menu` at the pointer; the command picked, if any. When the tray is opening her menu,
    /// it gets the menu instead.
    pub fn popup(&mut self, menu: &Item) -> Option<u32> {
        if std::mem::take(&mut self.opening) {
            if let Some(t) = self.tray.as_mut() {
                if let Err(e) = t.set_menu(menu.clone()) {
                    log(&format!("Symbol im Infobereich: {e}"));
                }
            }
            return None;
        }
        let picked = popup::show(&self.x, menu, &mut self.queue.borrow_mut());
        // The popup read events of her windows while it was open; none of them is still pending.
        self.pressed = None;
        picked
    }

    /// Ctrl+Alt+K on or off. Whether it is on now. On GNOME a key grab does not see keys while
    /// a Wayland window has the focus: there it is a keybinding of the desktop, which runs
    /// `--katze --umschalten` (a signal to her, see [`claim`]).
    pub fn set_hotkey(&mut self, on: bool) -> bool {
        if hotkeys::gnome() {
            let done = if on {
                hotkeys::command_line(&format!("{} {}", super::ARG, TOGGLE_ARG[0])).and_then(|command| hotkeys::add_binding("katze", tr("Windmühle: Katze verstecken oder zeigen", "Windmill: hide or show the cat"), "<Control><Alt>k", &command))
            } else {
                hotkeys::remove_bindings(&["katze"])
            };
            match done {
                Ok(()) => self.desk_hotkey = on,
                Err(e) => log(&format!("GNOME-Tastenkürzel: {e}")),
            }
            return self.desk_hotkey;
        }
        let conn = self.x.conn();
        let root = self.x.root();
        let base = ModMask::CONTROL | ModMask::M1;
        let locks = [ModMask::default(), ModMask::LOCK, ModMask::M2, ModMask::LOCK | ModMask::M2];
        for &code in &self.hotkey {
            for &lock in &locks {
                let _ = conn.ungrab_key(code, root, base | lock);
            }
        }
        self.hotkey.clear();
        if on {
            if let Some(code) = keycode(&self.x, 'k') {
                let ok = locks.iter().all(|&lock| conn.grab_key(false, root, base | lock, code, GrabMode::ASYNC, GrabMode::ASYNC).is_ok_and(|c| c.check().is_ok()));
                round_trip();
                if ok {
                    self.hotkey.push(code);
                } else {
                    for &lock in &locks {
                        let _ = conn.ungrab_key(code, root, base | lock);
                    }
                }
            }
        }
        self.x.flush();
        !self.hotkey.is_empty()
    }

    /// The colours changed: her menu reads them each time it opens.
    pub fn refresh_theme(&self) {}

    pub fn shutdown(&mut self, _tip: &str) {
        if self.desk_hotkey || !self.hotkey.is_empty() {
            self.set_hotkey(false);
        }
        // Closing the connection takes the icon away.
        self.tray = None;
        self.x.flush();
    }
}

/// The pointing hand of the desktop's cursor theme, as on Windows over her.
fn hand_cursor(x: &X) -> Option<u32> {
    let conn = x.conn();
    let screen = conn.setup().roots.iter().position(|r| r.root == x.root())?;
    let db = x11rb::resource_manager::new_from_default(conn).ok()?;
    let handle = x11rb::cursor::Handle::new(conn, screen, &db).ok()?.reply().ok()?;
    handle.load_cursor(conn, "hand2").ok().filter(|&c| c != 0)
}

/// The keycode that types `key` on this keyboard.
fn keycode(x: &X, key: char) -> Option<u8> {
    let conn = x.conn();
    let setup = conn.setup();
    let (first, count) = (setup.min_keycode, setup.max_keycode - setup.min_keycode + 1);
    let map = conn.get_keyboard_mapping(first, count).ok()?.reply().ok()?;
    round_trip();
    let per = map.keysyms_per_keycode as usize;
    // Latin keysyms are the character codes; take the first level before looking further.
    (0..per).find_map(|level| map.keysyms.chunks(per.max(1)).position(|k| k[level] == u32::from(key)).map(|i| first + i as u8))
}

// ---- the rest of the system ---------------------------------------------------------------------

/// Whether a program can be started.
fn have(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|paths| std::env::split_paths(&paths).any(|p| p.join(program).is_file()))
}

pub fn message_box(text: &str, error: bool) {
    let title = tr("Windmühle Katze", "Windmill cat");
    let shown = if have("zenity") {
        std::process::Command::new("zenity").args([if error { "--error" } else { "--info" }, "--title", title, "--no-markup", "--text", text]).status().is_ok()
    } else if have("kdialog") {
        std::process::Command::new("kdialog").args(["--title", title, if error { "--error" } else { "--msgbox" }, text]).status().is_ok()
    } else {
        false
    };
    if !shown {
        eprintln!("windmill: {text}");
    }
}

/// A question with Yes and No (No is the default). True for Yes.
pub fn confirm(title: &str, text: &str) -> bool {
    if have("zenity") {
        let status = std::process::Command::new("zenity").args(["--question", "--default-cancel", "--no-markup", "--width", "420", "--title", title, "--text", text]).status();
        if let Ok(s) = status {
            // 0 yes, 1 no; anything else means zenity could not ask.
            if matches!(s.code(), Some(0 | 1)) {
                return s.success();
            }
        }
    }
    if have("kdialog") {
        if let Ok(s) = std::process::Command::new("kdialog").args(["--title", title, "--yesno", text]).status() {
            return s.success();
        }
    }
    // Her own menu asks.
    display().is_ok_and(|x| popup::confirm(&x, title, text))
}

/// Open a text file in the editor.
pub fn edit_file(path: &Path) {
    if let Err(e) = std::process::Command::new("xdg-open").arg(path).spawn().map(|mut c| std::thread::spawn(move || c.wait())) {
        log(&format!("xdg-open: {e}"));
    }
}

/// Tell a running wallpaper to read its settings again.
pub fn reload_wallpaper_settings() {
    control::send(&control::runtime_dir(), "reload");
}

/// Nobody is looking at this screen: the screen saver runs.
pub fn away() -> bool {
    display().is_ok_and(|x| {
        round_trip();
        x.saver_on()
    })
}

/// Pixels per 96-DPI pixel on the monitor at (or nearest to) a point.
pub fn scale_at(p: (i32, i32)) -> f32 {
    let Ok(x) = display() else { return 1.0 };
    nearest_screen(&x, p).map_or(1.0, |s| s.dpi / 96.0)
}

/// The monitors, asked once and again only after the server said they changed.
fn screens(x: &X) -> Vec<crate::linux::x11::Screen> {
    SCREENS.with(|cache| {
        cache
            .borrow_mut()
            .get_or_insert_with(|| {
                round_trip();
                x.screens()
            })
            .clone()
    })
}

fn forget_screens() {
    SCREENS.with(|cache| cache.borrow_mut().take());
}

/// The mouse buttons that were down at the last sample of the pointer.
fn buttons() -> u16 {
    BUTTONS.with(Cell::get)
}

/// The monitor at a point, or the nearest one.
fn nearest_screen(x: &X, p: (i32, i32)) -> Option<crate::linux::x11::Screen> {
    let (px, py) = (p.0 as f32, p.1 as f32);
    let distance = |r: &windmill_cat::world::Rect| (r.l - px).max(px - r.r).max(0.0) + (r.t - py).max(py - r.b).max(0.0);
    screens(x).into_iter().min_by(|a, b| distance(&a.rect).total_cmp(&distance(&b.rect)))
}

pub fn local_now() -> LocalTime {
    let [year, month, day, weekday, hour, minute, second] = crate::linux::local_now();
    LocalTime { year, month: month as u32, day: day as u32, weekday: weekday as u32, hour: hour as u32, minute: minute as u32, second: second as u32 }
}

/// The colours of the thought bubble: fill, text and rim (RGB 0..255), as on Windows.
pub fn bubble_colors() -> ([f32; 3], [f32; 3], [f32; 3]) {
    let (system_dark, high_contrast) = crate::linux::settings_window::system_look();
    let design = crate::settings::Settings::load(&crate::settings::path()).design;
    if high_contrast {
        ([255.0, 255.0, 255.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0])
    } else if crate::linux::settings_window::theme::is_dark(design, system_dark, false) {
        ([42.0, 40.0, 40.0], [235.0, 235.0, 235.0], [140.0, 140.0, 140.0])
    } else {
        ([246.0, 250.0, 252.0], [70.0, 50.0, 52.0], [150.0, 140.0, 140.0])
    }
}

/// `text` word-wrapped and centred in at most 230 × `s` pixels, as 8-bit coverage, in the
/// desktop's sans-serif at 15 px × `s` (Segoe UI on Windows). Width, height and the mask.
pub fn text_mask(text: &str, s: f32) -> (i32, i32, Vec<u8>) {
    use crate::linux::settings_window::canvas::Canvas;
    use crate::linux::settings_window::text::{Font, Text};
    thread_local! {
        static FONT: RefCell<Option<(f32, Text)>> = const { RefCell::new(None) };
    }
    FONT.with(|cache| {
        let mut cache = cache.borrow_mut();
        // `Text` draws 9 pt (12 px) at scale 1.
        let scale = s * 15.0 / 12.0;
        if cache.as_ref().is_none_or(|(at, _)| *at != scale) {
            *cache = Text::load(scale).ok().map(|t| (scale, t));
        }
        let Some((_, t)) = cache.as_mut() else { return (1, 1, vec![0]) };
        let max = (230.0 * s) as i32;
        let lines = t.wrap(text, max, Font::Normal);
        let line = t.line_height(Font::Normal);
        let w = lines.iter().map(|l| t.width(l, Font::Normal).ceil() as i32).max().unwrap_or(1).clamp(1, 2000);
        let h = (line * lines.len() as i32).clamp(1, 1000);
        let mut canvas = Canvas::new(w, h);
        for (i, l) in lines.iter().enumerate() {
            let x = (w - t.width(l, Font::Normal).round() as i32) / 2;
            t.draw(&mut canvas, x, i as i32 * line + t.ascent(Font::Normal), l, 0xFF_FFFF, Font::Normal);
        }
        (w, h, canvas.px.iter().map(|&p| (p >> 8 & 0xFF) as u8).collect())
    })
}

/// The screen inside `r` as BGRA rows. Her own windows are in it where a compositor draws
/// them into the screen (X11 has no way to leave them out).
pub fn grab(r: ScreenRect) -> Option<(usize, usize, Vec<u8>)> {
    let (w, h) = (r.width(), r.height());
    if w <= 0 || h <= 0 {
        return None;
    }
    let x = display().ok()?;
    let image = x.conn().get_image(ImageFormat::Z_PIXMAP, x.root(), r.left as i16, r.top as i16, w as u16, h as u16, !0).ok()?.reply().ok()?;
    round_trip();
    let (w, h) = (w as usize, h as usize);
    if image.data.len() < w * h * 4 {
        return None;
    }
    let mut px = image.data;
    px.truncate(w * h * 4);
    px.chunks_exact_mut(4).for_each(|p| p[3] = 255);
    Some((w, h, px))
}

/// Store `secret` at `path`, in a file only this user may read (mode 600).
pub fn store_secret(path: &Path, secret: &[u8]) -> Result<(), String> {
    use std::os::unix::fs::OpenOptionsExt;
    let failed = |e: std::io::Error| format!("{}: {e}", path.display());
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(failed)?;
    }
    let tmp = path.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp).map_err(failed)?;
    f.write_all(secret).and_then(|()| f.sync_all()).map_err(failed)?;
    std::fs::rename(&tmp, path).map_err(failed)
}

/// What [`store_secret`] stored at `path`.
pub fn load_secret(path: &Path) -> Option<Vec<u8>> {
    std::fs::read(path).ok()
}

/// One HTTP request. `host` is where to connect (for the local stages the loopback address,
/// never a name); `local`: without any proxy and without following redirects, which plain
/// sockets never do. HTTPS is not built in on Linux yet.
#[allow(clippy::too_many_arguments)]
pub fn http(local: bool, secure: bool, host: &str, port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: Option<&[u8]>, receive_ms: i32) -> Result<(u32, Vec<u8>), String> {
    let _ = local;
    if secure {
        return Err(tr("HTTPS ist unter Linux noch nicht eingebaut", "HTTPS is not built in on Linux yet").into());
    }
    let address = if host.contains(':') { format!("[{host}]:{port}") } else { format!("{host}:{port}") };
    let failed = |e: std::io::Error| format!("{address}: {e}");
    let addr = std::net::ToSocketAddrs::to_socket_addrs(&address).map_err(failed)?.next().ok_or_else(|| format!("{address}: ?"))?;
    let mut stream = std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(5)).map_err(failed)?;
    stream.set_write_timeout(Some(Duration::from_secs(30))).map_err(failed)?;
    stream.set_read_timeout(Some(Duration::from_millis(receive_ms.max(1000) as u64))).map_err(failed)?;
    let mut request = format!("{method} {path} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\nUser-Agent: Windmuehle-Katze\r\n");
    for (k, v) in headers {
        request.push_str(&format!("{k}: {v}\r\n"));
    }
    if let Some(b) = body {
        request.push_str(&format!("Content-Length: {}\r\n", b.len()));
    }
    request.push_str("\r\n");
    stream.write_all(request.as_bytes()).map_err(failed)?;
    if let Some(b) = body {
        stream.write_all(b).map_err(failed)?;
    }
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).map_err(failed)?;
    parse_response(&raw).ok_or_else(|| format!("{address}: {}", tr("unlesbare Antwort", "unreadable answer")))
}

/// Status and body of an HTTP/1.1 response (with or without chunked encoding).
fn parse_response(raw: &[u8]) -> Option<(u32, Vec<u8>)> {
    let end = raw.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = std::str::from_utf8(&raw[..end]).ok()?;
    let status: u32 = head.split_whitespace().nth(1)?.parse().ok()?;
    let body = &raw[end + 4..];
    let chunked = head.lines().any(|l| l.split_once(':').is_some_and(|(k, v)| k.trim().eq_ignore_ascii_case("transfer-encoding") && v.to_ascii_lowercase().contains("chunked")));
    if !chunked {
        return Some((status, body.to_vec()));
    }
    let mut out = Vec::new();
    let mut rest = body;
    loop {
        let line_end = rest.windows(2).position(|w| w == b"\r\n")?;
        let size = usize::from_str_radix(std::str::from_utf8(&rest[..line_end]).ok()?.split(';').next()?.trim(), 16).ok()?;
        rest = &rest[line_end + 2..];
        if size == 0 {
            return Some((status, out));
        }
        out.extend_from_slice(rest.get(..size)?);
        rest = rest.get(size + 2..)?;
    }
}

/// Does the session start the cat at login (from this program)?
pub fn autostart() -> bool {
    install::cat_autostart_enabled()
}

pub fn set_autostart(on: bool) -> bool {
    install::set_autostart(true, on).is_ok()
}

// ---- one cat at a time, and the others who talk to her -----------------------------------------

/// The right to be the cat of this session (as long as the process lives).
pub struct Instance(#[allow(dead_code)] std::fs::File);

/// Become the cat of this session. None if she is here already: she is called over then (or,
/// with `--umschalten`, sent to her basket or brought out).
pub fn claim() -> Option<Instance> {
    let dir = control::runtime_dir();
    match control::claim_cat(&dir) {
        Ok(Some(file)) => Some(Instance(file)),
        Ok(None) => {
            if let Some(pid) = control::cat_pid(&dir) {
                let toggle = std::env::args().any(|a| TOGGLE_ARG.contains(&a.as_str()));
                control::signal_process(pid, if toggle { wake::SIGUSR2 } else { wake::SIGUSR1 });
            }
            None
        }
        Err(e) => {
            eprintln!("windmill: {e}");
            None
        }
    }
}

/// Ask the running cat to say goodbye (she saves her memory first). True if none is left.
pub fn stop() -> bool {
    let dir = control::runtime_dir();
    let Some(pid) = control::cat_pid(&dir) else { return true };
    control::end_process(pid);
    let until = Instant::now() + Duration::from_secs(4);
    while control::cat_pid(&dir).is_some() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(50));
    }
    control::cat_pid(&dir).is_none()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::linux::x11::TestServer;
    use windmill_cat::raster::Image;
    use x11rb::protocol::xproto::{ConfigureWindowAux, CreateWindowAux, PropMode, WindowClass};
    use x11rb::wrapper::ConnectionExt as _;

    fn desk_changes(shell: &mut Shell) -> Vec<bool> {
        shell.pump().into_iter().filter_map(|e| if let Ev::Desk { foreground } = e { Some(foreground) } else { None }).collect()
    }

    #[test]
    fn a_program_window_that_moves_wakes_her_and_her_own_moves_do_not() {
        let Some(server) = TestServer::start() else {
            eprintln!("Xvfb not available, skipped");
            return;
        };
        let x = Rc::new(X::connect_to(Some(&server.1)).expect("connect"));
        let mut shell = Shell::on(x.clone()).expect("shell");
        // A program's window, and the window manager's list that names it.
        let program = X::connect_to(Some(&server.1)).expect("connect");
        let conn = program.conn();
        let win = conn.generate_id().unwrap();
        conn.create_window(0, win, program.root(), 100, 100, 300, 200, 0, WindowClass::INPUT_OUTPUT, 0, &CreateWindowAux::new()).unwrap();
        conn.map_window(win).unwrap();
        conn.change_property32(PropMode::REPLACE, program.root(), program.atom("_NET_CLIENT_LIST_STACKING"), AtomEnum::WINDOW, &[win]).unwrap();
        // Each side's round trip: the program's requests are done, and their events are read.
        let settle = || {
            program.sync();
            x.sync();
        };
        settle();
        assert_eq!(desk_changes(&mut shell), [true], "a new stack puts her on top");
        assert!(shell.watched.contains(&win));
        // Her own window moves every frame: no news for her.
        let mut sprite = shell.sprite(Role::Cat(0)).unwrap();
        let img = Image::new(20, 20);
        for step in 0..5 {
            sprite.show(&img, (10 + step, 10), 1.0);
        }
        settle();
        assert_eq!(desk_changes(&mut shell), [] as [bool; 0]);
        // The program's window moves, is hidden and shown: she hears of each at once.
        conn.configure_window(win, &ConfigureWindowAux::new().x(400)).unwrap();
        settle();
        assert_eq!(desk_changes(&mut shell), [false]);
        conn.unmap_window(win).unwrap();
        settle();
        assert_eq!(desk_changes(&mut shell), [false]);
        conn.map_window(win).unwrap();
        settle();
        assert_eq!(desk_changes(&mut shell), [false]);
    }

    #[test]
    fn http_answers_are_read_with_and_without_chunks() {
        let plain = b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello";
        assert_eq!(parse_response(plain), Some((200, b"hello".to_vec())));
        let chunked = b"HTTP/1.1 404 Not Found\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n2;x=y\r\nde\r\n0\r\n\r\n";
        assert_eq!(parse_response(chunked), Some((404, b"abcde".to_vec())));
        assert_eq!(parse_response(b"garbage"), None);
    }

    #[test]
    fn a_secret_is_only_for_its_owner() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("windmill-secret-{}", std::process::id()));
        let path = dir.join("key");
        store_secret(&path, b"abc").unwrap();
        assert_eq!(load_secret(&path).as_deref(), Some(&b"abc"[..]));
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        store_secret(&path, b"new").unwrap();
        assert_eq!(load_secret(&path).as_deref(), Some(&b"new"[..]));
        let _ = std::fs::remove_dir_all(dir);
    }
}
