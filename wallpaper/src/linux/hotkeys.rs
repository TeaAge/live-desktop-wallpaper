//! Global hotkeys: Ctrl+Alt+P pause, N next, M sound. Dropping the value releases the keys; the
//! engine starts and drops it with the setting `tastenkuerzel`.
//!
//! On GNOME an X11 key grab does not see keys while a Wayland window has the focus, so the keys
//! are entered as custom keybindings (what Settings > Keyboard does, without a dialog; the
//! GlobalShortcuts portal would ask first). GNOME then runs this program with `--befehl pause`,
//! which passes the word to the running wallpaper over its control socket. Elsewhere the keys are
//! grabbed on the X server, by a thread that sleeps until one is pressed.

use std::os::fd::AsRawFd;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt, GrabMode, ModMask};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;

use super::control::{Command, Sender};
use super::log;
use super::wake::{self, Waker};
use crate::i18n::tr;

/// The key, the word of the control socket and the command.
const KEYS: [(char, &str, fn() -> Command); 3] = [('p', "pause", || Command::TogglePause), ('n', "next", || Command::Next), ('m', "sound", || Command::ToggleSound)];

pub struct Hotkeys {
    backend: Backend,
}

enum Backend {
    Gnome,
    X11 { stop: Arc<AtomicBool>, waker: Waker, thread: Option<JoinHandle<()>> },
}

impl Hotkeys {
    /// None where global hotkeys cannot be had.
    pub fn start(commands: Sender) -> Option<Hotkeys> {
        if gnome() {
            match register() {
                Ok(()) => return Some(Hotkeys { backend: Backend::Gnome }),
                Err(e) => log(&format!("GNOME keybindings not set: {e}")),
            }
        }
        match grab(commands) {
            Ok(backend) => Some(Hotkeys { backend }),
            Err(e) => {
                log(&format!("no global hotkeys: {e}"));
                None
            }
        }
    }

    /// Remove keybindings an earlier run could not take back (it was killed), for a start with the
    /// setting off.
    pub fn forget() {
        if gnome() {
            let _ = unregister();
        }
    }
}

impl Drop for Hotkeys {
    fn drop(&mut self) {
        match &mut self.backend {
            Backend::Gnome => {
                if let Err(e) = unregister() {
                    log(&format!("GNOME keybindings not removed: {e}"));
                }
            }
            Backend::X11 { stop, waker, thread } => {
                stop.store(true, Ordering::Relaxed);
                waker.wake();
                if let Some(t) = thread.take() {
                    let _ = t.join();
                }
            }
        }
    }
}

// ---- GNOME ----------------------------------------------------------------------------------

const MEDIA_KEYS: &str = "org.gnome.settings-daemon.plugins.media-keys";
const BINDING: &str = "org.gnome.settings-daemon.plugins.media-keys.custom-keybinding";
const FOLDER: &str = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/";
const OURS: &str = "windmill-";

/// Whether the desktop is GNOME, where keys go through its custom keybindings.
pub(crate) fn gnome() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.split(':').any(|d| d.eq_ignore_ascii_case("GNOME")))
}

fn gsettings(args: &[&str]) -> Result<String, String> {
    let out = std::process::Command::new("gsettings").args(args).stdin(Stdio::null()).output().map_err(|e| format!("gsettings: {e}"))?;
    if !out.status.success() {
        return Err(format!("gsettings {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// The paths in the text of a string array (`['/a/', '/b/']`, `@as []`). Paths hold no quotes.
fn parse_list(text: &str) -> Vec<String> {
    text.split('\'').skip(1).step_by(2).map(str::to_string).collect()
}

fn format_list(paths: &[String]) -> String {
    if paths.is_empty() {
        return "@as []".into();
    }
    format!("[{}]", paths.iter().map(|p| format!("'{p}'")).collect::<Vec<_>>().join(", "))
}

/// The text of a GVariant string.
fn quoted(s: &str) -> String {
    format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
}

/// The command line that runs this program with `args`; GNOME splits it like a shell does.
pub(crate) fn command_line(args: &str) -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // A program replaced while running is named "... (deleted)"; the new one is at the old path.
    let exe = exe.to_string_lossy().trim_end_matches(" (deleted)").to_string();
    Ok(quote_exe(&exe, args))
}

fn quote_exe(exe: &str, args: &str) -> String {
    format!("'{}' {args}", exe.replace('\'', "'\\''"))
}

fn our_path(word: &str) -> String {
    format!("{FOLDER}{OURS}{word}/")
}

/// Enter (or renew) the keybinding `word` of ours: `keys` as GNOME writes them
/// (`<Control><Alt>k`) run `command`. The wallpaper's words are those of [`KEYS`], the cat's is
/// `katze`.
pub(crate) fn add_binding(word: &str, name: &str, keys: &str, command: &str) -> Result<(), String> {
    let mut list = parse_list(&gsettings(&["get", MEDIA_KEYS, "custom-keybindings"])?);
    let path = our_path(word);
    let schema = format!("{BINDING}:{path}");
    gsettings(&["set", &schema, "name", &quoted(name)])?;
    gsettings(&["set", &schema, "command", &quoted(command)])?;
    gsettings(&["set", &schema, "binding", &quoted(keys)])?;
    if list.contains(&path) {
        return Ok(());
    }
    // Listed last, so GNOME reads a complete entry.
    list.push(path);
    gsettings(&["set", MEDIA_KEYS, "custom-keybindings", &format_list(&list)]).map(|_| ())
}

/// Take the keybindings `words` of ours away again; the others' stay as they are.
pub(crate) fn remove_bindings(words: &[&str]) -> Result<(), String> {
    let list = parse_list(&gsettings(&["get", MEDIA_KEYS, "custom-keybindings"])?);
    let (ours, others): (Vec<String>, Vec<String>) = list.into_iter().partition(|p| words.iter().any(|w| *p == our_path(w)));
    if ours.is_empty() {
        return Ok(());
    }
    gsettings(&["set", MEDIA_KEYS, "custom-keybindings", &format_list(&others)])?;
    for path in ours {
        gsettings(&["reset-recursively", &format!("{BINDING}:{path}")])?;
    }
    Ok(())
}

fn register() -> Result<(), String> {
    for (key, word, _) in KEYS {
        let name = match word {
            "pause" => tr("Windmühle: Pause", "Windmill: pause"),
            "next" => tr("Windmühle: nächster Hintergrund", "Windmill: next wallpaper"),
            _ => tr("Windmühle: Ton", "Windmill: sound"),
        };
        add_binding(word, name, &format!("<Control><Alt>{key}"), &command_line(&format!("--befehl {word}"))?)?;
    }
    Ok(())
}

fn unregister() -> Result<(), String> {
    remove_bindings(&KEYS.map(|(_, word, _)| word))
}

// ---- X11 ------------------------------------------------------------------------------------

/// The keycode that types `key` on this keyboard.
fn keycode(conn: &RustConnection, key: char) -> Option<u8> {
    let setup = conn.setup();
    let (first, count) = (setup.min_keycode, setup.max_keycode - setup.min_keycode + 1);
    let map = conn.get_keyboard_mapping(first, count).ok()?.reply().ok()?;
    let per = map.keysyms_per_keycode as usize;
    // Latin keysyms are the character codes; take the first level before looking further.
    (0..per).find_map(|level| map.keysyms.chunks(per.max(1)).position(|k| k[level] == u32::from(key)).map(|i| first + i as u8))
}

/// Grab Ctrl+Alt+key on the root window, also with Caps Lock and Num Lock on. Returns the
/// keycodes with their index into [`KEYS`].
fn grab_keys(conn: &RustConnection, root: u32) -> Vec<(u8, usize)> {
    let base = ModMask::CONTROL | ModMask::M1;
    let mut got = Vec::new();
    for (i, (key, _, _)) in KEYS.iter().enumerate() {
        let Some(code) = keycode(conn, *key) else { continue };
        let ok = [ModMask::default(), ModMask::LOCK, ModMask::M2, ModMask::LOCK | ModMask::M2]
            .iter()
            .all(|&lock| conn.grab_key(false, root, base | lock, code, GrabMode::ASYNC, GrabMode::ASYNC).is_ok_and(|c| c.check().is_ok()));
        if ok {
            got.push((code, i));
        } else {
            log(&format!("hotkey Ctrl+Alt+{} is already taken", key.to_ascii_uppercase()));
        }
    }
    got
}

fn grab(commands: Sender) -> Result<Backend, String> {
    let (conn, screen) = x11rb::connect(None).map_err(|e| e.to_string())?;
    let root = conn.setup().roots[screen].root;
    let mut keys = grab_keys(&conn, root);
    if keys.is_empty() {
        return Err("no key could be grabbed".into());
    }
    let stop = Arc::new(AtomicBool::new(false));
    let waker = Waker::new()?;
    let (stopped, wake) = (stop.clone(), waker.clone());
    let thread = std::thread::Builder::new()
        .name("hotkeys".into())
        .spawn(move || {
            // A held key repeats as release and press with the same time: only the first counts.
            let mut released = (0, 0);
            while !stopped.load(Ordering::Relaxed) {
                loop {
                    match conn.poll_for_event() {
                        Ok(Some(Event::KeyPress(e))) if (e.detail, e.time) != released => {
                            if let Some(&(_, i)) = keys.iter().find(|k| k.0 == e.detail) {
                                commands.send(KEYS[i].2());
                            }
                        }
                        Ok(Some(Event::KeyRelease(e))) => released = (e.detail, e.time),
                        Ok(Some(Event::MappingNotify(_))) => {
                            let _ = conn.ungrab_key(0, root, ModMask::ANY);
                            keys = grab_keys(&conn, root);
                        }
                        Ok(Some(_)) => {}
                        Ok(None) => break,
                        Err(_) => return,
                    }
                }
                wake::wait(&[conn.stream().as_raw_fd(), wake.fd()], None);
            }
            // Closing the connection releases the grabs.
        })
        .map_err(|e| e.to_string())?;
    Ok(Backend::X11 { stop, waker, thread: Some(thread) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_keybindings_are_left_alone() {
        let list = parse_list(&format!("['{FOLDER}custom0/', '{FOLDER}windmill-pause/']"));
        assert_eq!(list, [format!("{FOLDER}custom0/"), our_path("pause")]);
        assert_eq!(parse_list("@as []"), Vec::<String>::new());
        assert_eq!(format_list(&[]), "@as []");
        assert_eq!(format_list(&list[..1]), format!("['{FOLDER}custom0/']"));
    }

    #[test]
    fn the_command_survives_both_quotings() {
        assert_eq!(quote_exe("/a b/it's", "--befehl next"), "'/a b/it'\\''s' --befehl next");
        assert_eq!(quoted("a'b\\c"), "'a\\'b\\\\c'");
    }
}
