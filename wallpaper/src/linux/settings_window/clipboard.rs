//! Reading the clipboard: it is asked for, and arrives with a `SelectionNotify`.

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, SelectionNotifyEvent, Timestamp, Window};
use x11rb::rust_connection::RustConnection;

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        CLIPBOARD,
        UTF8_STRING,
        WINDMILL_PASTE,
    }
}

pub struct Clipboard {
    atoms: Atoms,
    win: Window,
}

fn failed(e: impl std::fmt::Display) -> String {
    format!("X11: {e}")
}

impl Clipboard {
    pub fn new(conn: &RustConnection, win: Window) -> Result<Clipboard, String> {
        let atoms = Atoms::new(conn).map_err(failed)?.reply().map_err(failed)?;
        Ok(Clipboard { atoms, win })
    }

    fn convert(&self, conn: &RustConnection, target: u32, time: Timestamp) -> Result<(), String> {
        conn.convert_selection(self.win, self.atoms.CLIPBOARD, target, self.atoms.WINDMILL_PASTE, time).map_err(failed)?;
        conn.flush().map_err(failed)
    }

    pub fn request(&self, conn: &RustConnection, time: Timestamp) -> Result<(), String> {
        self.convert(conn, self.atoms.UTF8_STRING, time)
    }

    /// The text, if this notice brings it. An owner without UTF-8 is asked for Latin-1. Texts
    /// too large for one property (`INCR`) are not taken.
    pub fn selection(&self, conn: &RustConnection, e: &SelectionNotifyEvent) -> Result<Option<String>, String> {
        if e.selection != self.atoms.CLIPBOARD {
            return Ok(None);
        }
        if e.property == x11rb::NONE {
            if e.target == self.atoms.UTF8_STRING {
                self.convert(conn, AtomEnum::STRING.into(), e.time)?;
            }
            return Ok(None);
        }
        let reply = conn.get_property(true, self.win, e.property, AtomEnum::ANY, 0, 1 << 16).map_err(failed)?.reply().map_err(failed)?;
        Ok(if reply.type_ == self.atoms.UTF8_STRING {
            Some(String::from_utf8_lossy(&reply.value).into_owned())
        } else if reply.type_ == u32::from(AtomEnum::STRING) {
            Some(reply.value.iter().map(|&b| char::from(b)).collect())
        } else {
            None
        })
    }
}
