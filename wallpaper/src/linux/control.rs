//! Telling the running wallpaper what to do: one [`Command`] channel into the engine (fed by the
//! tray, the hotkeys, the pause rules and other processes), the single instance and its control
//! socket in `$XDG_RUNTIME_DIR`.

use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use super::wake::Waker;
use crate::settings::Settings;

/// Something the engine shall do.
pub enum Command {
    Quit,
    /// Read the settings file again (after the settings window wrote it).
    Reload,
    /// Next wallpaper of the playlist or slide show.
    Next,
    TogglePause,
    ToggleSound,
    /// Show `value` (a library value) on screen `screen`, or everywhere (None).
    SetWallpaper { screen: Option<usize>, value: String },
    /// Change settings (any tray menu item): the engine applies and saves them.
    Edit(Box<dyn FnOnce(&mut Settings) + Send>),
    /// New random points for the windmill.
    NewPoints,
    ResetProgress,
    /// Ask the pause rules again now.
    Recheck,
}

/// The sending end of the engine's command channel; any thread may use it.
#[derive(Clone)]
pub struct Sender {
    tx: mpsc::Sender<Command>,
    waker: Waker,
}

impl Sender {
    pub fn send(&self, command: Command) {
        if self.tx.send(command).is_ok() {
            self.waker.wake();
        }
    }
}

/// The engine's end.
pub struct Inbox {
    rx: mpsc::Receiver<Command>,
    waker: Waker,
}

impl Inbox {
    /// Woken for every command (and by scenes, see [`Waker`]).
    pub fn waker(&self) -> &Waker {
        &self.waker
    }

    /// The commands that arrived since the last call.
    pub fn take(&self) -> Vec<Command> {
        self.waker.clear();
        self.rx.try_iter().collect()
    }
}

pub fn channel() -> Result<(Sender, Inbox), String> {
    let (tx, rx) = mpsc::channel();
    let waker = Waker::new()?;
    Ok((Sender { tx, waker: waker.clone() }, Inbox { rx, waker }))
}

// ---- single instance and socket -----------------------------------------------------------------

/// Where the socket and the lock live: per user, and per session in tests.
pub fn runtime_dir() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(crate::settings::dir)
}

const LOCK: &str = "windmill-wallpaper.lock";
const SOCKET: &str = "windmill-wallpaper.sock";

/// Held by the one running wallpaper.
pub struct Instance {
    _lock: File,
    socket: PathBuf,
}

fn lock(dir: &Path) -> Result<Option<File>, String> {
    let failed = |e: std::io::Error| format!("{}: {e}", dir.join(LOCK).display());
    std::fs::create_dir_all(dir).map_err(failed)?;
    let file = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join(LOCK)).map_err(failed)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(std::fs::TryLockError::Error(e)) => Err(failed(e)),
    }
}

/// Become the running wallpaper, or None when there is one already.
pub fn claim(dir: &Path) -> Result<Option<Instance>, String> {
    Ok(lock(dir)?.map(|file| Instance { _lock: file, socket: dir.join(SOCKET) }))
}

// ---- the cat --------------------------------------------------------------------------------

const CAT_LOCK: &str = "windmill-katze.lock";

extern "C" {
    fn kill(pid: i32, signal: i32) -> i32;
}

/// Become the cat of this session, or None when there is one already. Keep the file open.
pub fn claim_cat(dir: &Path) -> Result<Option<File>, String> {
    let path = dir.join(CAT_LOCK);
    let failed = |e: std::io::Error| format!("{}: {e}", path.display());
    std::fs::create_dir_all(dir).map_err(failed)?;
    let mut file = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(&path).map_err(failed)?;
    match file.try_lock() {
        Ok(()) => {
            file.set_len(0).and_then(|()| write!(file, "{}", std::process::id())).map_err(failed)?;
            Ok(Some(file))
        }
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(std::fs::TryLockError::Error(e)) => Err(failed(e)),
    }
}

/// The process of the running cat. Reads only, so it cannot get in a starting cat's way.
pub fn cat_pid(dir: &Path) -> Option<u32> {
    let pid: u32 = std::fs::read_to_string(dir.join(CAT_LOCK)).ok()?.trim().parse().ok()?;
    let line = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    line.split(|&b| b == 0).any(|a| a == b"--katze").then_some(pid)
}

/// Ask a process to end (SIGTERM: the cat saves her memory first).
pub fn end_process(pid: u32) {
    signal_process(pid, 15);
}

/// Send a signal to a process.
pub fn signal_process(pid: u32, signal: i32) {
    if let Ok(pid @ 2..) = i32::try_from(pid) {
        // SAFETY: a plain system call.
        unsafe { kill(pid, signal) };
    }
}

/// The words of the control socket.
fn parse(word: &str) -> Option<Command> {
    Some(match word {
        "quit" => Command::Quit,
        "reload" => Command::Reload,
        "next" => Command::Next,
        "pause" => Command::TogglePause,
        "sound" => Command::ToggleSound,
        _ => return None,
    })
}

impl Instance {
    /// Take words from the control socket (one per connection, a line) and pass them on.
    pub fn serve(&self, commands: Sender) -> Result<(), String> {
        let failed = |e: std::io::Error| format!("{}: {e}", self.socket.display());
        // Left over from a program that was killed: the lock says nobody uses it.
        let _ = std::fs::remove_file(&self.socket);
        let listener = UnixListener::bind(&self.socket).map_err(failed)?;
        std::thread::Builder::new()
            .name("control".into())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    let _ = answer(stream, &commands);
                }
            })
            .map_err(failed)?;
        Ok(())
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.socket);
    }
}

fn answer(stream: UnixStream, commands: &Sender) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(1)))?;
    let mut line = String::new();
    BufReader::new((&stream).take(64)).read_line(&mut line)?;
    let reply: &[u8] = match parse(line.trim()) {
        Some(command) => {
            commands.send(command);
            b"ok\n"
        }
        None => b"unknown\n",
    };
    (&stream).write_all(reply)
}

/// Whether a wallpaper is running (it listens on its socket).
pub fn running(dir: &Path) -> bool {
    UnixStream::connect(dir.join(SOCKET)).is_ok()
}

/// Send a word to the running wallpaper. False when none is running or it refused.
pub fn send(dir: &Path, word: &str) -> bool {
    let talk = || -> std::io::Result<bool> {
        let mut stream = UnixStream::connect(dir.join(SOCKET))?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        writeln!(stream, "{word}")?;
        let mut reply = String::new();
        BufReader::new(stream).read_line(&mut reply)?;
        Ok(reply.trim() == "ok")
    };
    talk().unwrap_or(false)
}

/// End the running wallpaper and wait until it is gone. False when none was running.
pub fn stop(dir: &Path) -> bool {
    if !send(dir, "quit") {
        return false;
    }
    let since = Instant::now();
    while since.elapsed() < Duration::from_secs(5) && matches!(lock(dir), Ok(None)) {
        std::thread::sleep(Duration::from_millis(20));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_instance_takes_commands_from_others() {
        let dir = std::env::temp_dir().join(format!("windmill-control-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!send(&dir, "quit"), "nothing is running");
        let first = claim(&dir).unwrap().expect("free");
        assert!(claim(&dir).unwrap().is_none(), "taken");
        let (tx, inbox) = channel().unwrap();
        assert!(!running(&dir));
        first.serve(tx).unwrap();
        assert!(running(&dir));
        for word in ["reload", "next", "pause", "sound", "quit"] {
            assert!(send(&dir, word), "{word}");
        }
        assert!(!send(&dir, "dance"));
        let got = inbox.take();
        assert!(matches!(got[..], [Command::Reload, Command::Next, Command::TogglePause, Command::ToggleSound, Command::Quit]));
        drop(first);
        assert!(!send(&dir, "quit"));
        // A process another test starts at this moment holds the lock until it has run `exec`.
        let since = Instant::now();
        while since.elapsed() < Duration::from_secs(5) && claim(&dir).unwrap().is_none() {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(claim(&dir).unwrap().is_some(), "free again");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
