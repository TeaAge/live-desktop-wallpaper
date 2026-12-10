//! A menu as data. The shared code builds it once; each system shows it its own way: a popup
//! menu on Windows (`TrackPopupMenu`), a D-Bus menu of the tray icon (and a popup at the pointer)
//! on Linux. New entries therefore appear on both without platform code.
//!
//! Entries that do something carry the caller's command id. Entries without one (labels,
//! submenus, separators) get ids from [`AUTO`] on, in the order they appear, when the menu is
//! [finished](Menu::finish): D-Bus menus need an id for every entry, stable while the menu keeps
//! its shape.

/// The first id given to entries without a command. Command ids stay below it.
pub const AUTO: u32 = 1 << 20;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Toggle {
    None,
    Check(bool),
    Radio(bool),
}

/// One entry; with children it is a submenu.
#[derive(Clone, PartialEq, Debug)]
pub struct Item {
    pub id: u32,
    pub label: String,
    pub separator: bool,
    pub enabled: bool,
    pub toggle: Toggle,
    pub children: Vec<Item>,
}

impl Item {
    pub fn new(id: u32, label: &str) -> Item {
        Item { id, label: label.to_string(), separator: false, enabled: true, toggle: Toggle::None, children: Vec::new() }
    }

    /// The entry with this id, here or further down.
    #[cfg_attr(windows, allow(dead_code))]
    pub fn find(&self, id: u32) -> Option<&Item> {
        if self.id == id {
            return Some(self);
        }
        self.children.iter().find_map(|c| c.find(id))
    }

    /// A command the user can pick (not a label, separator or submenu).
    pub fn is_command(&self) -> bool {
        self.id != 0 && self.id < AUTO && !self.separator && self.children.is_empty()
    }

    /// The label without the shortcut that follows a tab (`"Hide\tCtrl+Alt+K"`).
    #[cfg_attr(windows, allow(dead_code))]
    pub fn text(&self) -> &str {
        self.label.split('\t').next().unwrap_or_default()
    }

    /// The shortcut shown after the label, if any.
    #[cfg_attr(windows, allow(dead_code))]
    pub fn shortcut(&self) -> Option<&str> {
        self.label.split_once('\t').map(|(_, s)| s)
    }
}

/// Builds a menu. The method names follow the Windows menus they replace.
pub struct Menu {
    item: Item,
}

impl Default for Menu {
    fn default() -> Self {
        Self::new()
    }
}

impl Menu {
    /// A menu (or a submenu, titled when it is added).
    pub fn new() -> Menu {
        Menu { item: Item::new(0, "") }
    }

    pub fn push(&mut self, item: Item) {
        self.item.children.push(item);
    }

    /// A command; `checked` with `radio` shows a dot, without a tick.
    pub fn item(&mut self, id: u32, text: &str, checked: bool, radio: bool) {
        let toggle = match (checked, radio) {
            (on, true) => Toggle::Radio(on),
            (true, false) => Toggle::Check(true),
            (false, false) => Toggle::None,
        };
        self.push(Item { toggle, ..Item::new(id, text) });
    }

    /// A command that cannot be picked now.
    pub fn grayed(&mut self, id: u32, text: &str) {
        self.push(Item { enabled: false, ..Item::new(id, text) });
    }

    /// A line of text that does nothing.
    pub fn label(&mut self, text: &str) {
        self.grayed(0, text);
    }

    pub fn separator(&mut self) {
        self.push(Item { separator: true, ..Item::new(0, "") });
    }

    pub fn submenu(&mut self, text: &str, sub: Menu) {
        let mut item = sub.item;
        item.label = text.to_string();
        self.push(item);
    }

    /// The finished menu: every entry without a command gets its id.
    pub fn finish(self) -> Item {
        let mut root = self.item;
        let mut next = AUTO;
        number(&mut root, &mut next, true);
        root
    }
}

fn number(item: &mut Item, next: &mut u32, root: bool) {
    if !root && item.id == 0 {
        item.id = *next;
        *next += 1;
    }
    for c in &mut item.children {
        number(c, next, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_without_a_command_get_their_own_ids() {
        let mut root = Menu::new();
        root.label("status");
        root.separator();
        let mut sub = Menu::new();
        sub.item(10, "a", true, true);
        sub.item(11, "b", false, true);
        sub.item(12, "c", true, false);
        root.submenu("Sub", sub);
        root.item(13, "Hide\tCtrl+Alt+K", false, false);
        root.grayed(14, "later");
        let m = root.finish();
        assert_eq!(m.id, 0, "the root keeps 0, as D-Bus menus want");
        let ids: Vec<u32> = m.children.iter().map(|c| c.id).collect();
        assert_eq!(ids, [AUTO, AUTO + 1, AUTO + 2, 13, 14]);
        let sub = &m.children[2];
        assert_eq!(sub.label, "Sub");
        assert_eq!(sub.children.iter().map(|c| c.toggle).collect::<Vec<_>>(), [Toggle::Radio(true), Toggle::Radio(false), Toggle::Check(true)]);
        let hide = &m.children[3];
        assert!(hide.is_command() && hide.text() == "Hide" && hide.shortcut() == Some("Ctrl+Alt+K"));
        assert!(!m.children[0].is_command() && !m.children[0].enabled);
        assert!(!sub.is_command());
        assert_eq!(sub.children.iter().map(|c| c.id).collect::<Vec<_>>(), [10, 11, 12]);
    }
}
