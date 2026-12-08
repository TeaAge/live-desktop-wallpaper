//! Files dragged from a file manager onto the window (XDND, version 5).

use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{AtomEnum, ClientMessageEvent, ConnectionExt as _, EventMask, PropMode, SelectionNotifyEvent, Window};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        XdndAware,
        XdndEnter,
        XdndPosition,
        XdndStatus,
        XdndLeave,
        XdndDrop,
        XdndFinished,
        XdndSelection,
        XdndTypeList,
        XdndActionCopy,
        URI_LIST: b"text/uri-list",
        WINDMILL_DROP,
    }
}

pub struct Dnd {
    atoms: Atoms,
    win: Window,
    /// The window dragging over us, and whether it offers files.
    source: Option<(Window, bool)>,
}

fn failed(e: impl std::fmt::Display) -> String {
    format!("X11: {e}")
}

impl Dnd {
    /// Tell file managers that the window takes drops.
    pub fn new(conn: &RustConnection, win: Window) -> Result<Dnd, String> {
        let atoms = Atoms::new(conn).map_err(failed)?.reply().map_err(failed)?;
        conn.change_property32(PropMode::REPLACE, win, atoms.XdndAware, AtomEnum::ATOM, &[5]).map_err(failed)?;
        Ok(Dnd { atoms, win, source: None })
    }

    fn reply(&self, conn: &RustConnection, kind: u32, to: Window, data: [u32; 5]) -> Result<(), String> {
        conn.send_event(false, to, EventMask::NO_EVENT, ClientMessageEvent::new(32, to, kind, data)).map_err(failed)?;
        conn.flush().map_err(failed)
    }

    fn finished(&mut self, conn: &RustConnection, taken: bool) -> Result<(), String> {
        let Some((source, _)) = self.source.take() else { return Ok(()) };
        let action = if taken { self.atoms.XdndActionCopy } else { x11rb::NONE };
        self.reply(conn, self.atoms.XdndFinished, source, [self.win, u32::from(taken), action, 0, 0])
    }

    /// A client message; `open` is false while a box is open over the window.
    pub fn message(&mut self, conn: &RustConnection, e: &ClientMessageEvent, open: bool) -> Result<(), String> {
        let a = self.atoms;
        let data = e.data.as_data32();
        if e.type_ == a.XdndEnter {
            let files = if data[1] & 1 != 0 {
                let list = conn.get_property(false, data[0], a.XdndTypeList, AtomEnum::ATOM, 0, 1024).map_err(failed)?.reply();
                list.is_ok_and(|l| l.value32().into_iter().flatten().any(|t| t == a.URI_LIST))
            } else {
                data[2..].contains(&a.URI_LIST)
            };
            self.source = Some((data[0], files));
        } else if e.type_ == a.XdndLeave {
            self.source = None;
        } else if e.type_ == a.XdndPosition {
            let take = open && self.source.is_some_and(|s| s == (data[0], true));
            let action = if take { a.XdndActionCopy } else { x11rb::NONE };
            self.reply(conn, a.XdndStatus, data[0], [self.win, u32::from(take), 0, 0, action])?;
        } else if e.type_ == a.XdndDrop {
            if open && self.source.is_some_and(|s| s == (data[0], true)) {
                conn.convert_selection(self.win, a.XdndSelection, a.URI_LIST, a.WINDMILL_DROP, data[2]).map_err(failed)?;
                conn.flush().map_err(failed)?;
            } else {
                self.finished(conn, false)?;
            }
        }
        Ok(())
    }

    /// The dropped data arrived: the files, if this notice is about a drop.
    pub fn selection(&mut self, conn: &RustConnection, e: &SelectionNotifyEvent) -> Result<Option<Vec<PathBuf>>, String> {
        if e.selection != self.atoms.XdndSelection {
            return Ok(None);
        }
        let mut files = Vec::new();
        if e.property != x11rb::NONE {
            let reply = conn.get_property(true, self.win, e.property, AtomEnum::ANY, 0, 1 << 18).map_err(failed)?.reply().map_err(failed)?;
            files = uri_paths(&reply.value);
        }
        self.finished(conn, !files.is_empty())?;
        Ok((!files.is_empty()).then_some(files))
    }
}

/// The local files of a `text/uri-list`.
fn uri_paths(list: &[u8]) -> Vec<PathBuf> {
    list.split(|&b| b == b'\n' || b == b'\r' || b == 0)
        .filter_map(|line| {
            let rest = line.strip_prefix(b"file:")?;
            let path = match rest.strip_prefix(b"//") {
                Some(r) => r.strip_prefix(b"localhost").unwrap_or(r),
                None => rest,
            };
            path.starts_with(b"/").then(|| PathBuf::from(OsString::from_vec(unescape(path))))
        })
        .collect()
}

/// Undo the `%XX` escapes of a URI.
fn unescape(s: &[u8]) -> Vec<u8> {
    let hex = |b: u8| char::from(b).to_digit(16);
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        match (s[i], s.get(i + 1).copied().and_then(hex), s.get(i + 2).copied().and_then(hex)) {
            (b'%', Some(h), Some(l)) => {
                out.push((h * 16 + l) as u8);
                i += 3;
            }
            (b, ..) => {
                out.push(b);
                i += 1;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uri_lists_give_local_paths() {
        let list = b"# comment\r\nfile:///a/b%20c%C3%BC.png\r\nfile://localhost/d%2.gif\r\nfile:/e\r\nhttp://x/y\r\nfile://other/z\r\n";
        assert_eq!(uri_paths(list), ["/a/b c\u{fc}.png", "/d%2.gif", "/e"].map(PathBuf::from));
    }
}
