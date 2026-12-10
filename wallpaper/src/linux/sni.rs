//! A tray icon on Linux: a StatusNotifierItem whose menu is served as `com.canonical.dbusmenu`.
//! The wallpaper's tray ([`super::tray`]) and the cat's (`katze/linux/`) both use it, each with
//! a menu built as [`crate::menu::Item`]; this file only speaks the protocol.
//!
//! The owner reads the bus itself (it sleeps on [`Sni::fd`]) and hands each batch to
//! [`Sni::receive`], which answers the tray and reports clicks and the menu being opened.

use std::time::{Duration, Instant};

use super::dbus::{Connection, Message, Value, CALL, SIGNAL};
use crate::menu::{Item, Toggle};

pub const ITEM_PATH: &str = "/StatusNotifierItem";
pub const MENU_PATH: &str = "/MenuBar";
pub const ITEM: &str = "org.kde.StatusNotifierItem";
pub const MENU: &str = "com.canonical.dbusmenu";
pub const WATCHER: &str = "org.kde.StatusNotifierWatcher";
pub const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
/// The icon sizes a panel may want.
pub const ICON_SIZES: [usize; 6] = [16, 22, 24, 32, 48, 64];

/// What the tray asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    /// An entry that can be picked now was clicked.
    Clicked(u32),
    /// The menu is about to be shown (at most every 200 ms): a moment to bring it up to date.
    Opening,
}

pub struct Sni {
    bus: Connection,
    name: String,
    id: &'static str,
    title: String,
    root: Option<Item>,
    revision: u32,
    tooltip: String,
    icon: Value,
    registered: bool,
    opened: Option<Instant>,
}

/// The icon as the tray wants it: `draw(size)` gives BGRA rows with straight alpha.
pub fn pixmaps(draw: &dyn Fn(usize) -> Vec<u8>) -> Value {
    let images = ICON_SIZES.iter().map(|&size| {
        let argb = draw(size).chunks_exact(4).flat_map(|p| [p[3], p[2], p[1], p[0]]).collect();
        Value::Struct(vec![Value::I32(size as i32), Value::I32(size as i32), Value::Bytes(argb)])
    });
    Value::Array("(iiay)".into(), images.collect())
}

impl Sni {
    /// Take a name on the bus at `address`. `id` names the program to the tray, `title` is shown
    /// with the tooltip; `instance` tells two icons of one process apart.
    pub fn open(address: &str, id: &'static str, title: &str, instance: u32) -> Result<Sni, String> {
        let mut bus = Connection::open(address)?;
        let name = format!("org.kde.StatusNotifierItem-{}-{instance}", std::process::id());
        bus.bus("RequestName", vec![Value::str(&name), Value::U32(4)])?;
        // A tray that starts later (or again) must be told about us, like Explorer on Windows.
        let watch = format!("type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged',arg0='{WATCHER}'");
        bus.bus("AddMatch", vec![Value::str(watch)])?;
        Ok(Sni {
            bus,
            name,
            id,
            title: title.to_string(),
            root: None,
            revision: 1,
            tooltip: String::new(),
            icon: Value::Array("(iiay)".into(), vec![]),
            registered: false,
            opened: None,
        })
    }

    /// The connection, to sleep on.
    pub fn fd(&self) -> std::os::fd::RawFd {
        self.bus.fd()
    }

    /// Whether messages are waiting that were read already (sleeping on the socket would miss them).
    pub fn pending(&self) -> bool {
        self.bus.pending()
    }

    /// Show the icon. Without a tray this does nothing, and the tray's arrival repeats it.
    pub fn register(&mut self) -> Result<(), String> {
        self.registered = true;
        let name = Value::str(&self.name);
        // The answer does not matter, and waiting for it could deadlock with the watcher asking us.
        let mut call = Message::call(WATCHER, "/StatusNotifierWatcher", WATCHER, "RegisterStatusNotifierItem", vec![name]);
        call.flags = 1;
        self.bus.send(call).map(|_| ())
    }

    /// The entry with this id in the menu as the tray knows it.
    pub fn find(&self, id: u32) -> Option<&Item> {
        self.root.as_ref().and_then(|r| r.find(id))
    }

    /// A new menu; the tray hears what changed. True if entries came, went or moved.
    pub fn set_menu(&mut self, root: Item) -> Result<bool, String> {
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

    /// The tooltip: its first line is the title, the rest the text below.
    pub fn set_tooltip(&mut self, tip: &str) -> Result<(), String> {
        // As long as Windows allows.
        let tip = String::from_utf16_lossy(&tip.encode_utf16().take(127).collect::<Vec<_>>());
        if tip == self.tooltip {
            return Ok(());
        }
        self.tooltip = tip;
        if self.registered {
            self.bus.send(Message::signal(ITEM_PATH, ITEM, "NewToolTip", vec![]))?;
        }
        Ok(())
    }

    /// The icon, made with [`pixmaps`].
    pub fn set_icon(&mut self, icon: Value) -> Result<(), String> {
        if icon == self.icon {
            return Ok(());
        }
        self.icon = icon;
        if self.registered {
            self.bus.send(Message::signal(ITEM_PATH, ITEM, "NewIcon", vec![]))?;
        }
        Ok(())
    }

    /// A desktop notification (`org.freedesktop.Notifications`), without waiting for it.
    pub fn notify(&mut self, title: &str, text: &str) -> Result<(), String> {
        notify(&mut self.bus, &self.title.clone(), title, text)
    }

    /// Answer what arrived. `on` hears each request; for [`Request::Opening`] it returns whether
    /// the menu changed its layout (it may call [`Sni::set_menu`]).
    pub fn receive(&mut self, on: &mut dyn FnMut(&mut Sni, Request) -> Result<bool, String>) -> Result<(), String> {
        for m in self.bus.receive()? {
            self.handle(&m, on)?;
        }
        Ok(())
    }

    fn handle(&mut self, m: &Message, on: &mut dyn FnMut(&mut Sni, Request) -> Result<bool, String>) -> Result<(), String> {
        if m.kind == SIGNAL && m.member == "NameOwnerChanged" && m.sender == "org.freedesktop.DBus" {
            let new_owner = m.body.get(2).and_then(Value::as_str).unwrap_or_default();
            if m.body.first().and_then(Value::as_str) == Some(WATCHER) && !new_owner.is_empty() && self.registered {
                self.register()?;
            }
        }
        if m.kind != CALL {
            return Ok(());
        }
        let answer = self.answer(m, on)?;
        if m.wants_reply() {
            let reply = match answer {
                Some(body) => Message::reply(m, body),
                None => Message::error_reply(m, "org.freedesktop.DBus.Error.UnknownMethod", &m.member),
            };
            self.bus.send(reply)?;
        }
        Ok(())
    }

    /// The menu is about to be shown: let the owner bring it up to date. True if the layout moved.
    fn opening(&mut self, on: &mut dyn FnMut(&mut Sni, Request) -> Result<bool, String>) -> Result<bool, String> {
        if self.opened.replace(Instant::now()).is_some_and(|t| t.elapsed() < Duration::from_millis(200)) {
            return Ok(false);
        }
        on(self, Request::Opening)
    }

    fn event(&mut self, id: i32, kind: &str, on: &mut dyn FnMut(&mut Sni, Request) -> Result<bool, String>) -> Result<(), String> {
        match kind {
            "clicked" => {
                let id = u32::try_from(id).unwrap_or(0);
                if self.find(id).is_some_and(|i| i.enabled && i.is_command()) {
                    on(self, Request::Clicked(id))?;
                }
                Ok(())
            }
            "opened" if id == 0 => self.opening(on).map(|_| ()),
            _ => Ok(()),
        }
    }

    /// The body of the reply to a method call, None if we do not have it.
    fn answer(&mut self, m: &Message, on: &mut dyn FnMut(&mut Sni, Request) -> Result<bool, String>) -> Result<Option<Vec<Value>>, String> {
        let arg = |i: usize| m.body.get(i);
        let number = |i: usize| arg(i).and_then(Value::as_i32).unwrap_or(0);
        let text = |i: usize| arg(i).and_then(Value::as_str).unwrap_or_default();
        let numbers = |i: usize| arg(i).map_or_else(Vec::new, |v| v.items().iter().filter_map(Value::as_i32).collect::<Vec<_>>());
        let names = |i: usize| arg(i).map_or_else(Vec::new, |v| v.items().iter().filter_map(Value::as_str).map(str::to_string).collect::<Vec<_>>());
        let find = |id: i32| u32::try_from(id).ok().and_then(|id| self.find(id));
        Ok(match (m.path.as_str(), m.member.as_str()) {
            (_, "Ping") => Some(vec![]),
            (path, "Introspect") => Some(vec![Value::str(introspection(path))]),
            (ITEM_PATH | MENU_PATH, "Get") if m.interface == PROPERTIES => self.properties(&m.path).into_iter().find(|p| p.0 == text(1)).map(|p| vec![Value::variant(p.1)]),
            (ITEM_PATH | MENU_PATH, "GetAll") if m.interface == PROPERTIES => Some(vec![Value::dict(self.properties(&m.path))]),
            // The menu opens by itself (`ItemIsMenu`); trays that call these anyway get no error.
            (ITEM_PATH, "Activate" | "ContextMenu" | "SecondaryActivate" | "Scroll" | "XAyatanaSecondaryActivate" | "ProvideXdgActivationToken") => Some(vec![]),
            (MENU_PATH, "GetLayout") => {
                let wanted = names(2);
                find(number(0)).map(|item| vec![Value::U32(self.revision), layout(item, number(1), &wanted)])
            }
            (MENU_PATH, "GetGroupProperties") => {
                let (ids, wanted) = (numbers(0), names(1));
                let mut out = Vec::new();
                if let Some(root) = &self.root {
                    each(root, &mut |item| {
                        if ids.is_empty() || ids.contains(&(item.id as i32)) {
                            out.push(Value::Struct(vec![Value::I32(item.id as i32), Value::dict(wire_properties(item, &wanted))]));
                        }
                    });
                }
                Some(vec![Value::Array("(ia{sv})".into(), out)])
            }
            (MENU_PATH, "GetProperty") => find(number(0)).and_then(|item| wire_properties(item, &[]).into_iter().find(|p| p.0 == text(1))).map(|p| vec![Value::variant(p.1)]),
            (MENU_PATH, "Event") => {
                self.event(number(0), text(1), on)?;
                Some(vec![])
            }
            (MENU_PATH, "EventGroup") => {
                for e in arg(0).map_or(&[][..], Value::items) {
                    if let [id, kind, ..] = e.items() {
                        self.event(id.as_i32().unwrap_or(0), kind.as_str().unwrap_or_default(), on)?;
                    }
                }
                Some(vec![Value::Array("i".into(), vec![])])
            }
            (MENU_PATH, "AboutToShow") => Some(vec![Value::Bool(number(0) == 0 && self.opening(on)?)]),
            (MENU_PATH, "AboutToShowGroup") => {
                let update = numbers(0).contains(&0) && self.opening(on)?;
                let ids = if update { vec![Value::I32(0)] } else { vec![] };
                Some(vec![Value::Array("i".into(), ids), Value::Array("i".into(), vec![])])
            }
            _ => None,
        })
    }

    fn properties(&self, path: &str) -> Vec<(&'static str, Value)> {
        if path == MENU_PATH {
            return vec![("Version", Value::U32(3)), ("TextDirection", Value::str("ltr")), ("Status", Value::str("normal")), ("IconThemePath", Value::Array("s".into(), vec![]))];
        }
        let none = || Value::Array("(iiay)".into(), vec![]);
        let (title, below) = self.tooltip.split_once('\n').unwrap_or((&self.tooltip, ""));
        vec![
            ("Category", Value::str("ApplicationStatus")),
            ("Id", Value::str(self.id)),
            ("Title", Value::str(&self.title)),
            ("Status", Value::str("Active")),
            ("WindowId", Value::I32(0)),
            ("IconThemePath", Value::str("")),
            ("Menu", Value::Path(MENU_PATH.into())),
            ("ItemIsMenu", Value::Bool(true)),
            ("IconName", Value::str("")),
            ("IconPixmap", self.icon.clone()),
            ("OverlayIconName", Value::str("")),
            ("OverlayIconPixmap", none()),
            ("AttentionIconName", Value::str("")),
            ("AttentionIconPixmap", none()),
            ("AttentionMovieName", Value::str("")),
            ("ToolTip", Value::Struct(vec![Value::str(""), none(), Value::str(title), Value::str(below)])),
        ]
    }
}

/// A desktop notification from `app`, without waiting for the answer.
pub fn notify(bus: &mut Connection, app: &str, title: &str, text: &str) -> Result<(), String> {
    let body = vec![Value::str(app), Value::U32(0), Value::str(""), Value::str(title), Value::str(text), Value::Array("s".into(), vec![]), Value::dict([]), Value::I32(-1)];
    let mut call = Message::call("org.freedesktop.Notifications", "/org/freedesktop/Notifications", "org.freedesktop.Notifications", "Notify", body);
    call.flags = 1;
    bus.send(call).map(|_| ())
}

/// D-Bus menus read `_x` as a keyboard shortcut. The GNOME tray removes only the first such
/// underscore of a label, so exactly that one is doubled.
pub fn escape(label: &str) -> String {
    let b = label.as_bytes();
    match (1..b.len()).find(|&i| b[i - 1] == b'_' && b[i] != b'_') {
        Some(i) => format!("{}_{}", &label[..i - 1], &label[i - 1..]),
        None => label.to_string(),
    }
}

fn wire_properties(item: &Item, wanted: &[String]) -> Vec<(&'static str, Value)> {
    let mut p = Vec::new();
    if item.separator {
        p.push(("type", Value::str("separator")));
    } else if item.id != 0 {
        p.push(("label", Value::str(escape(item.text()))));
        p.push(("enabled", Value::Bool(item.enabled)));
        let toggle = match item.toggle {
            Toggle::None => None,
            Toggle::Check(on) => Some(("checkmark", on)),
            Toggle::Radio(on) => Some(("radio", on)),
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
fn layout(item: &Item, depth: i32, wanted: &[String]) -> Value {
    let children = if depth == 0 { Vec::new() } else { item.children.iter().map(|c| Value::variant(layout(c, depth - 1, wanted))).collect() };
    Value::Struct(vec![Value::I32(item.id as i32), Value::dict(wire_properties(item, wanted)), Value::Array("v".into(), children)])
}

fn each(item: &Item, f: &mut impl FnMut(&Item)) {
    f(item);
    item.children.iter().for_each(|c| each(c, f));
}

fn same_shape(a: &Item, b: &Item) -> bool {
    a.id == b.id && a.children.len() == b.children.len() && a.children.iter().zip(&b.children).all(|(a, b)| same_shape(a, b))
}

/// The properties of the entries that were there before and look different now.
fn changes(old: &Item, new: &Item, out: &mut Vec<Value>) {
    let mut before = std::collections::HashMap::new();
    each(old, &mut |i| {
        before.insert(i.id, wire_properties(i, &[]));
    });
    each(new, &mut |i| {
        let now = wire_properties(i, &[]);
        if before.get(&i.id).is_some_and(|was| *was != now) {
            out.push(Value::Struct(vec![Value::I32(i.id as i32), Value::dict(now)]));
        }
    });
}

/// What the objects offer. `Activate` is left out on purpose: the GNOME tray would then wait for
/// a double click before opening the menu; Windows opens it at once.
fn introspection(path: &str) -> String {
    let interfaces = match path {
        ITEM_PATH => {
            r#"<interface name="org.kde.StatusNotifierItem"><method name="ContextMenu"><arg type="i" direction="in"/><arg type="i" direction="in"/></method><method name="Scroll"><arg type="i" direction="in"/><arg type="s" direction="in"/></method><signal name="NewToolTip"/><signal name="NewIcon"/></interface>"#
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
    fn a_shortcut_after_a_tab_is_not_part_of_the_label() {
        let item = Item::new(5, "Hide\tCtrl+Alt+K");
        let props = wire_properties(&item, &["label".to_string()]);
        assert_eq!(props, [("label", Value::str("Hide"))]);
    }
}
