//! Where the desktop icons are. File managers that draw desktop icons on Linux (Nautilus' DING
//! extension, Nemo, PCManFM, KDE's folder view) do not tell other programs where they put them,
//! so on Linux she finds none and simply does not sniff at them.

use std::sync::mpsc::{channel, Receiver};

use windmill_cat::world::Icon;

/// The icons, as on Windows from a thread of its own; here at once and always none.
pub fn look() -> Receiver<Vec<Icon>> {
    let (send, receive) = channel();
    let _ = send.send(Vec::new());
    receive
}
