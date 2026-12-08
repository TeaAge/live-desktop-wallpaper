//! The X11 side of the window: events in, pixels out.

use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use x11rb::connection::{Connection, RequestConnection as _};
use x11rb::protocol::xproto::{
    AtomEnum, ClientMessageEvent, ConnectionExt as _, CreateGCAux, CreateWindowAux, EventMask, ImageFormat, KeyButMask, PropMode, Window, WindowClass,
};
use x11rb::protocol::Event as XEvent;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::COPY_DEPTH_FROM_PARENT;

use super::canvas::{Canvas, Rect};
use super::clipboard::Clipboard;
use super::dnd::Dnd;
use super::launcher::{Env, Launcher, Pick, HEIGHT, WIDTH};
use super::text::Text;
use super::theme;
use super::ui::{Key, Painter};
use crate::i18n::tr;
use crate::linux::wake::{self, Waker, STOP};
use crate::linux::{control, thumbs, x11};

const CLASS: &[u8] = b"windmill-settings\0Windmill-settings\0";

fn failed(e: impl std::fmt::Display) -> String {
    format!("X11: {e}")
}

fn atom(conn: &RustConnection, name: &str) -> Result<u32, String> {
    Ok(conn.intern_atom(false, name.as_bytes()).map_err(failed)?.reply().map_err(failed)?.atom)
}

/// Pixels per logical pixel from the desktop's font DPI (`Xft.dpi`).
fn scale(conn: &RustConnection) -> f32 {
    let dpi = x11rb::resource_manager::new_from_default(conn).ok().and_then(|db| db.get_value::<f32>("Xft.dpi", "Xft.Dpi").ok().flatten());
    (dpi.unwrap_or(96.0) / 96.0).clamp(1.0, 4.0)
}

fn gsetting(schema: &str, key: &str) -> String {
    Command::new("gsettings").args(["get", schema, key]).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
}

/// Whether the desktop is dark, and whether high contrast is on.
fn system_look() -> (bool, bool) {
    let dark = gsetting("org.gnome.desktop.interface", "color-scheme").contains("dark") || std::env::var("GTK_THEME").is_ok_and(|t| t.ends_with(":dark"));
    (dark, gsetting("org.gnome.desktop.a11y.interface", "high-contrast") == "true")
}

/// A second start brings the open window to the front.
fn raise_existing(conn: &RustConnection, root: Window) -> Result<(), String> {
    let list = atom(conn, "_NET_CLIENT_LIST")?;
    let active = atom(conn, "_NET_ACTIVE_WINDOW")?;
    let reply = conn.get_property(false, root, list, AtomEnum::WINDOW, 0, 4096).map_err(failed)?.reply().map_err(failed)?;
    for w in reply.value32().into_iter().flatten() {
        let class = conn.get_property(false, w, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 64).map_err(failed)?.reply();
        if class.is_ok_and(|c| c.value == CLASS) {
            let message = ClientMessageEvent::new(32, w, active, [2u32, 0, 0, 0, 0]);
            conn.send_event(false, root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, message).map_err(failed)?;
        }
    }
    conn.flush().map_err(failed)
}

/// Ask for a file or folder with zenity, on a thread of its own.
fn pick(what: Pick, parent: Window, tx: mpsc::Sender<(Pick, Result<Option<PathBuf>, String>)>, waker: Waker) {
    let mut c = Command::new("zenity");
    c.arg("--file-selection").arg(format!("--attach={parent}")).arg("--modal");
    match what {
        Pick::File => {
            c.arg(format!("--title={}", tr("Hintergrund auswählen", "Choose a wallpaper")));
            let kinds = ["mp4", "m4v", "webm", "mkv", "mov", "wmv", "avi", "gif", "png", "jpg", "jpeg", "bmp", "tif", "tiff", "webp", "heic", "glsl", "frag", "hlsl"];
            let patterns: Vec<String> = kinds.iter().flat_map(|k| [format!("*.{k}"), format!("*.{}", k.to_uppercase())]).collect();
            c.arg(format!("--file-filter={} | {}", tr("Videos, Bilder, GIFs und Shader", "Videos, images, GIFs and shaders"), patterns.join(" ")));
            c.arg(format!("--file-filter={} | *", tr("Alle Dateien", "All files")));
        }
        Pick::Folder => {
            c.arg("--directory").arg(format!("--title={}", tr("Ordner mit Videos und Bildern auswählen", "Choose a folder with videos and images")));
        }
    }
    std::thread::spawn(move || {
        let result = match c.output() {
            Ok(o) => {
                let path = String::from_utf8_lossy(&o.stdout).trim_end_matches('\n').to_string();
                Ok((o.status.success() && !path.is_empty()).then(|| PathBuf::from(path)))
            }
            Err(e) => Err(format!("{}\nzenity: {e}", tr("Der Dateidialog ließ sich nicht öffnen.", "The file dialog could not be opened."))),
        };
        let _ = tx.send((what, result));
        waker.wake();
    });
}

/// The pointer shown while a picture is dragged (glyphs of the X cursor font).
fn cursor(conn: &RustConnection, glyph: u16) -> Result<u32, String> {
    let font = conn.generate_id().map_err(failed)?;
    conn.open_font(font, b"cursor").map_err(failed)?;
    let cursor = conn.generate_id().map_err(failed)?;
    conn.create_glyph_cursor(cursor, font, font, glyph, glyph + 1, 0, 0, 0, 0xffff, 0xffff, 0xffff).map_err(failed)?;
    conn.close_font(font).map_err(failed)?;
    Ok(cursor)
}

/// The character or key of a keysym.
fn key(sym: u32, shift: bool) -> Option<Key> {
    Some(match sym {
        0xff09 => Key::Tab { back: shift },
        0xfe20 => Key::Tab { back: true },
        0xff0d | 0xff8d => Key::Enter,
        0xff1b => Key::Escape,
        0xff08 => Key::Backspace,
        0xffff => Key::Delete,
        0xff51 => Key::Left,
        0xff52 => Key::Up,
        0xff53 => Key::Right,
        0xff54 => Key::Down,
        0xff50 => Key::Home,
        0xff57 => Key::End,
        0xff55 => Key::PageUp,
        0xff56 => Key::PageDown,
        0xff67 => Key::Menu,
        0xffc7 if shift => Key::Menu,
        // The number block.
        0xffaa..=0xffb9 => Key::Char(char::from((sym - 0xff80) as u8)),
        0x20..=0x7e | 0xa0..=0xff => Key::Char(char::from_u32(sym)?),
        0x20ac => Key::Char('€'),
        0x0100_0100..=0x0110_ffff => Key::Char(char::from_u32(sym - 0x0100_0000)?),
        _ => return None,
    })
}

struct Keyboard {
    first: u8,
    per: usize,
    syms: Vec<u32>,
}

impl Keyboard {
    fn load(conn: &RustConnection) -> Result<Keyboard, String> {
        let setup = conn.setup();
        let first = setup.min_keycode;
        let map = conn.get_keyboard_mapping(first, setup.max_keycode - first + 1).map_err(failed)?.reply().map_err(failed)?;
        Ok(Keyboard { first, per: usize::from(map.keysyms_per_keycode), syms: map.keysyms })
    }

    fn key(&self, code: u8, state: KeyButMask) -> Option<Key> {
        let row = self.syms.chunks(self.per.max(1)).nth(usize::from(code.checked_sub(self.first)?))?;
        let shift = state.contains(KeyButMask::SHIFT);
        // AltGr is the third and fourth column on the usual layouts; the second group follows
        // the state's bit 13.
        let level3 = state.contains(KeyButMask::MOD5);
        let column = if level3 && self.per > 4 { 4 } else if u16::from(state) & 0x2000 != 0 && self.per > 2 { 2 } else { 0 };
        let plain = row.get(column).copied().unwrap_or(0);
        let shifted = row.get(column + 1).copied().filter(|&s| s != 0);
        let letter = char::from_u32(plain).filter(|c| c.is_alphabetic() && plain < 0x100);
        let upper = shift || (state.contains(KeyButMask::LOCK) && letter.is_some());
        // Number block keys give digits while Num Lock is on.
        if let Some(n) = shifted.filter(|s| (0xffaa..=0xffb9).contains(s) && state.contains(KeyButMask::MOD2) != shift) {
            return key(n, shift);
        }
        let sym = if !upper {
            plain
        } else {
            match (shifted, letter) {
                (Some(s), _) => s,
                (None, Some(c)) => c.to_uppercase().next().map_or(plain, u32::from),
                (None, None) => plain,
            }
        };
        let command = state.contains(KeyButMask::CONTROL) || state.contains(KeyButMask::MOD1);
        // Ctrl without Alt: AltGr combinations are not a paste.
        let ctrl = state.contains(KeyButMask::CONTROL) && !state.contains(KeyButMask::MOD1);
        if (ctrl && matches!(sym, 0x76 | 0x56)) || (shift && matches!(sym, 0xff63 | 0xff9e)) {
            return Some(Key::Paste);
        }
        key(sym, shift).filter(|k| !(command && matches!(k, Key::Char(_))))
    }
}

struct Screen {
    conn: RustConnection,
    win: Window,
    gc: u32,
    canvas: Canvas,
    text: Text,
    scale: f32,
    dark_bar: Option<bool>,
    bytes: Vec<u8>,
}

impl Screen {
    fn paint(&mut self, launcher: &Launcher, look: (bool, bool)) -> Result<(), String> {
        let dark = theme::is_dark(launcher.design(), look.0, look.1);
        if self.dark_bar != Some(dark) {
            self.dark_bar = Some(dark);
            let variant = atom(&self.conn, "_GTK_THEME_VARIANT")?;
            let utf8 = atom(&self.conn, "UTF8_STRING")?;
            self.conn.change_property8(PropMode::REPLACE, self.win, variant, utf8, if dark { b"dark" } else { b"light" }).map_err(failed)?;
        }
        let thumbs = launcher.thumbs.lock().map_err(failed)?;
        let mut painter = Painter { canvas: &mut self.canvas, text: &mut self.text, scale: self.scale, pal: theme::palette(dark) };
        launcher.ui.paint(&mut painter, &thumbs);
        drop(thumbs);
        // In as few requests as the server takes, so that no half-painted window is seen.
        let width = self.canvas.w as usize;
        let strip = (self.conn.maximum_request_bytes().saturating_sub(64) / (width * 4)).max(1);
        self.bytes.clear();
        self.bytes.extend(self.canvas.px.iter().flat_map(|p| p.to_le_bytes()));
        for (n, rows) in self.bytes.chunks(strip * width * 4).enumerate() {
            let height = (rows.len() / (width * 4)) as u16;
            self.conn.put_image(ImageFormat::Z_PIXMAP, self.win, self.gc, width as u16, height, 0, (n * strip) as i16, 0, 24, rows).map_err(failed)?;
        }
        self.conn.flush().map_err(failed)
    }
}

pub fn run() -> Result<(), String> {
    let (conn, num) = x11rb::connect(None).map_err(failed)?;
    let screen = conn.setup().roots[num].clone();
    if screen.root_depth != 24 {
        return Err(format!("X11: depth {}", screen.root_depth));
    }
    // One window per user (a test with WINDMILL_INI gets its own).
    let _instance = if std::env::var_os("WINDMILL_INI").is_none() {
        let dir = control::runtime_dir().join("windmill-settings");
        match control::claim(&dir)? {
            Some(instance) => Some(instance),
            None => return raise_existing(&conn, screen.root),
        }
    } else {
        None
    };

    let sense = x11::X::connect()?;
    let monitors: Vec<Rect> = sense.monitor_rects().iter().map(|r| Rect::new(r.l as i32, r.t as i32, (r.r - r.l) as i32, (r.b - r.t) as i32)).collect();
    let refresh = sense.refresh_rate();
    drop(sense);
    let scale = scale(&conn);
    let (w, h) = ((WIDTH as f32 * scale).round() as i32, (HEIGHT as f32 * scale).round() as i32);
    let primary = monitors.first().copied().unwrap_or(Rect::new(0, 0, w, h));
    let text = Text::load(scale)?;
    let win = conn.generate_id().map_err(failed)?;
    let events = EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::POINTER_MOTION | EventMask::LEAVE_WINDOW | EventMask::FOCUS_CHANGE;
    let aux = CreateWindowAux::new().event_mask(events).background_pixmap(x11rb::NONE);
    let (x, y) = (primary.x + (primary.w - w).max(0) / 2, primary.y + (primary.h - h).max(0) / 2);
    conn.create_window(COPY_DEPTH_FROM_PARENT, win, screen.root, x as i16, y as i16, w as u16, h as u16, 0, WindowClass::INPUT_OUTPUT, 0, &aux).map_err(failed)?;
    let utf8 = atom(&conn, "UTF8_STRING")?;
    let title = format!("Windmühle – {}", tr("Einstellungen", "Settings"));
    conn.change_property8(PropMode::REPLACE, win, atom(&conn, "_NET_WM_NAME")?, utf8, title.as_bytes()).map_err(failed)?;
    conn.change_property8(PropMode::REPLACE, win, AtomEnum::WM_NAME, utf8, title.as_bytes()).map_err(failed)?;
    conn.change_property8(PropMode::REPLACE, win, AtomEnum::WM_CLASS, AtomEnum::STRING, CLASS).map_err(failed)?;
    conn.change_property32(PropMode::REPLACE, win, atom(&conn, "_NET_WM_PID")?, AtomEnum::CARDINAL, &[std::process::id()]).map_err(failed)?;
    // A fixed size: WM_NORMAL_HINTS with equal smallest and largest size.
    let mut hints = [0u32; 18];
    hints[0] = 4 | 16 | 32; // position, smallest and largest size
    (hints[5], hints[6], hints[7], hints[8]) = (w as u32, h as u32, w as u32, h as u32);
    conn.change_property32(PropMode::REPLACE, win, AtomEnum::WM_NORMAL_HINTS, AtomEnum::WM_SIZE_HINTS, &hints).map_err(failed)?;
    let protocols = atom(&conn, "WM_PROTOCOLS")?;
    let delete = atom(&conn, "WM_DELETE_WINDOW")?;
    conn.change_property32(PropMode::REPLACE, win, protocols, AtomEnum::ATOM, &[delete]).map_err(failed)?;
    let icon: Vec<u32> = [32usize, 64]
        .iter()
        .flat_map(|&s| [s as u32, s as u32].into_iter().chain(crate::icon::windmill_bgra(s).chunks_exact(4).map(|p| u32::from_le_bytes([p[0], p[1], p[2], p[3]])).collect::<Vec<_>>()))
        .collect();
    conn.change_property32(PropMode::REPLACE, win, atom(&conn, "_NET_WM_ICON")?, AtomEnum::CARDINAL, &icon).map_err(failed)?;
    let gc = conn.generate_id().map_err(failed)?;
    conn.create_gc(gc, win, &CreateGCAux::new()).map_err(failed)?;
    let keyboard = Keyboard::load(&conn)?;
    let mut dnd = Dnd::new(&conn, win)?;
    let clipboard = Clipboard::new(&conn, win)?;
    // XC_left_ptr and XC_X_cursor.
    let cursors = [cursor(&conn, 68)?, cursor(&conn, 0)?];
    let mut dragging = None;

    let waker = Waker::new()?;
    wake::wake_on_signal(&waker);
    let (tx, rx) = mpsc::channel::<(Pick, Result<Option<PathBuf>, String>)>();
    let mut look = system_look();
    let mut launcher = Launcher::new(Env { monitors, refresh });
    launcher.ask_language();

    conn.map_window(win).map_err(failed)?;
    let mut screen = Screen { conn, win, gc, canvas: Canvas::new(w, h), text, scale, dark_bar: None, bytes: Vec::new() };

    let mut redraw = true;
    let mut shown = 0;
    let mut picking = false;
    let mut button_down = false;
    let mut next_tick = Instant::now() + Duration::from_secs(1);
    let mut next_frame: Option<Instant> = None;
    while !launcher.quit && !STOP.load(std::sync::atomic::Ordering::Relaxed) {
        while let Some(event) = screen.conn.poll_for_event().map_err(failed)? {
            let logical = |v: i16| (f32::from(v) / scale).floor() as i32;
            let mut out = Vec::new();
            match event {
                XEvent::Expose(_) => redraw = true,
                XEvent::MotionNotify(e) => {
                    let (x, y) = (logical(e.event_x), logical(e.event_y));
                    redraw |= launcher.ui.motion(x, y);
                    if button_down {
                        redraw |= launcher.ui.drag(y);
                    }
                }
                XEvent::LeaveNotify(_) => redraw |= launcher.ui.motion(-1, -1),
                XEvent::ButtonPress(e) if !picking => {
                    let (x, y) = (logical(e.event_x), logical(e.event_y));
                    match e.detail {
                        1 => {
                            button_down = true;
                            out = launcher.ui.press(x, y, &screen.text, scale);
                        }
                        3 => out = launcher.ui.context(x, y),
                        4 => launcher.ui.wheel(x, y, -1),
                        5 => launcher.ui.wheel(x, y, 1),
                        _ => {}
                    }
                    redraw = true;
                }
                XEvent::ButtonRelease(e) if e.detail == 1 => {
                    button_down = false;
                    if !picking {
                        out = launcher.ui.release(logical(e.event_x), logical(e.event_y));
                    }
                    redraw = true;
                }
                XEvent::KeyPress(e) if !picking => {
                    if let Some(k) = keyboard.key(e.detail, e.state) {
                        if k == Key::Paste {
                            clipboard.request(&screen.conn, e.time)?;
                        } else {
                            out = launcher.ui.key(k);
                        }
                        redraw = true;
                    }
                }
                XEvent::FocusIn(_) => {
                    // The desktop's appearance may have changed while we were away.
                    look = system_look();
                    redraw = true;
                }
                XEvent::ClientMessage(e) if e.type_ == protocols && e.data.as_data32()[0] == delete => launcher.close(),
                XEvent::ClientMessage(e) => dnd.message(&screen.conn, &e, !picking && launcher.ui.modal.is_none())?,
                XEvent::SelectionNotify(e) => {
                    if let Some(text) = clipboard.selection(&screen.conn, &e)? {
                        out = launcher.ui.paste(&text);
                        redraw = true;
                    }
                    if let Some(files) = dnd.selection(&screen.conn, &e)? {
                        launcher.dropped_files(&files);
                        redraw = true;
                    }
                }
                XEvent::DestroyNotify(_) => launcher.quit = true,
                _ => {}
            }
            for e in out {
                launcher.handle(e);
            }
        }
        while let Ok((what, result)) = rx.try_recv() {
            picking = false;
            match result {
                Ok(path) => launcher.picked(what, path),
                Err(e) => launcher.error(&e),
            }
            redraw = true;
        }
        if let Some(what) = launcher.pick.take() {
            if !picking {
                picking = true;
                pick(what, screen.win, tx.clone(), waker.clone());
            }
        }
        if let Some(first) = launcher.want_thumbs.take() {
            thumbs::spawn(launcher.entries.clone(), first, launcher.thumbs.clone(), crate::settings::Settings::load(&crate::settings::path()), waker.clone());
        }
        let now = Instant::now();
        if launcher.apply_at.is_some_and(|t| now >= t) {
            launcher.apply_live();
            redraw = true;
        }
        if now >= next_tick {
            next_tick = now + Duration::from_secs(1);
            redraw |= launcher.tick();
        }
        match launcher.preview.as_ref().and_then(|p| p.interval) {
            Some(interval) => {
                if next_frame.is_none_or(|t| now >= t) {
                    if next_frame.is_some() {
                        launcher.animate();
                        redraw = true;
                    }
                    next_frame = Some(now + interval);
                }
            }
            None => next_frame = None,
        }
        // The "no" cursor where a drop would do nothing.
        let drag = launcher.drag_over();
        if drag != dragging {
            dragging = drag;
            let shown = drag.map_or(x11rb::NONE, |ok| cursors[usize::from(!ok)]);
            screen.conn.change_window_attributes(screen.win, &x11rb::protocol::xproto::ChangeWindowAttributesAux::new().cursor(shown)).map_err(failed)?;
            redraw = true;
        }
        if launcher.quit {
            break;
        }
        if redraw {
            redraw = false;
            screen.paint(&launcher, look)?;
            // Replies read while painting may have brought events along.
            continue;
        }
        let due = [launcher.apply_at, next_frame, Some(next_tick)].into_iter().flatten().min().unwrap_or(next_tick);
        screen.conn.flush().map_err(failed)?;
        wake::wait(&[std::os::fd::AsRawFd::as_raw_fd(screen.conn.stream()), waker.fd()], Some(due.saturating_duration_since(Instant::now())));
        waker.clear();
        // Pictures that arrived are shown.
        let have = launcher.thumbs.lock().map_or(0, |t| t.iter().flatten().count());
        redraw |= std::mem::replace(&mut shown, have) != have;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctrl_v_and_shift_insert_paste() {
        let keyboard = Keyboard { first: 8, per: 2, syms: vec![0x76, 0x56, 0xff63, 0] };
        let ctrl = KeyButMask::CONTROL;
        assert_eq!(keyboard.key(8, ctrl), Some(Key::Paste));
        assert_eq!(keyboard.key(9, KeyButMask::SHIFT), Some(Key::Paste));
        assert_eq!(keyboard.key(8, KeyButMask::default()), Some(Key::Char('v')));
        assert_eq!(keyboard.key(8, ctrl | KeyButMask::MOD1), None);
    }
}
