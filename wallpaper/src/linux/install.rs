//! Installing and starting with the session (owned by the settings package of issue #9), the
//! counterpart of the Windows `install.rs`. Done: XDG autostart entries and starting the
//! wallpaper. NOT WRITTEN YET: install and uninstall.

use std::path::{Path, PathBuf};

/// The text of an XDG autostart entry (`~/.config/autostart/*.desktop`). The switch is always
/// written out: without arguments the program is going to open its settings, as on Windows.
fn desktop_entry(exe: &str, cat: bool) -> String {
    let (name, args) = if cat { ("Windmühle Katze", "--katze") } else { ("Windmühle", "--hintergrund") };
    // Exec: quote the path; a literal quote, backslash, backtick or dollar needs a backslash.
    let quoted: String = exe.chars().flat_map(|c| if matches!(c, '"' | '\\' | '`' | '$') { vec!['\\', c] } else { vec![c] }).collect();
    format!("[Desktop Entry]\nType=Application\nName={name}\nExec=\"{quoted}\" {args}\nTerminal=false\nX-GNOME-Autostart-enabled=true\n")
}

fn autostart_path(cat: bool) -> Result<PathBuf, String> {
    let base = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config"))).ok_or("no HOME")?;
    Ok(base.join("autostart").join(if cat { "windmill-katze.desktop" } else { "windmill-wallpaper.desktop" }))
}

/// Switch starting with the session on or off, for the wallpaper or the cat. Returns the entry.
pub fn set_autostart(cat: bool, on: bool) -> Result<PathBuf, String> {
    set_autostart_for(&std::env::current_exe().map_err(|e| e.to_string())?, cat, on)
}

/// The same for the program at `exe`.
pub fn set_autostart_for(exe: &Path, cat: bool, on: bool) -> Result<PathBuf, String> {
    let path = autostart_path(cat)?;
    if on {
        write_entry(&path, &desktop_entry(&exe.to_string_lossy(), cat))?;
    } else if path.exists() {
        std::fs::remove_file(&path).map_err(|e| e.to_string())?;
    }
    Ok(path)
}

fn write_entry(path: &Path, text: &str) -> Result<(), String> {
    std::fs::create_dir_all(path.parent().ok_or("no folder")?).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| e.to_string())
}

/// An entry of an earlier version starts the wallpaper without a switch: add it.
pub fn upgrade_autostart() {
    let Ok(path) = autostart_path(false) else { return };
    let Ok(text) = std::fs::read_to_string(&path) else { return };
    if let Some(new) = with_switch(&text) {
        let _ = write_entry(&path, &new);
    }
}

/// `text` with `--hintergrund` after a bare quoted `Exec` path, or None if nothing to do.
fn with_switch(text: &str) -> Option<String> {
    let bare = |l: &str| l.starts_with("Exec=\"") && l.ends_with('"');
    text.lines().any(bare).then(|| text.lines().map(|l| if bare(l) { format!("{l} --hintergrund\n") } else { format!("{l}\n") }).collect())
}

/// Start the wallpaper as its own process, which outlives this one.
pub fn start_wallpaper() -> Result<(), String> {
    start(&std::env::current_exe().map_err(|e| e.to_string())?)
}

pub fn is_installed() -> bool {
    false
}

pub fn installed_exe() -> PathBuf {
    std::env::current_exe().unwrap_or_default()
}

pub fn autostart_enabled() -> bool {
    autostart_path(false).is_ok_and(|p| p.exists())
}

pub fn outdated() -> bool {
    false
}

pub fn runs_another(_exe: &Path) -> bool {
    false
}

pub fn install() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|e| e.to_string())
}

pub fn refresh_entries(_language: u32) {}

pub fn remove() -> Result<(), String> {
    uninstall()
}

/// Run `exe` with `switch` as its own process, which outlives this one.
fn spawn(exe: &Path, switch: &str) -> Result<(), String> {
    use std::os::unix::process::CommandExt;
    std::process::Command::new(exe)
        .arg(switch)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        // Ctrl+C in the terminal that started it does not end it.
        .process_group(0)
        .spawn()
        .map(|mut child| {
            // Reaped in the background, so an ended one is not left as a zombie.
            std::thread::spawn(move || child.wait());
        })
        .map_err(|e| e.to_string())
}

pub fn start(exe: &Path) -> Result<(), String> {
    spawn(exe, "--hintergrund")
}

pub fn start_cat(exe: &Path) -> Result<(), String> {
    spawn(exe, "--katze")
}

/// The processes of this program started with `switch`, of this user's session.
pub fn processes(switch: &str) -> Vec<u32> {
    let me = std::process::id();
    let Ok(dir) = std::fs::read_dir("/proc") else { return Vec::new() };
    let runtime = std::env::var_os("XDG_RUNTIME_DIR");
    dir.flatten()
        .filter_map(|e| e.file_name().to_string_lossy().parse::<u32>().ok())
        .filter(|&pid| pid != me)
        .filter(|&pid| {
            let Ok(line) = std::fs::read(format!("/proc/{pid}/cmdline")) else { return false };
            let mut args = line.split(|&b| b == 0);
            let program = args.next().and_then(|a| a.rsplit(|&b| b == b'/').next());
            if !program.is_some_and(|p| p.starts_with(b"windmill")) || !args.any(|a| a == switch.as_bytes()) {
                return false;
            }
            // Another session (a test with its own runtime folder) is left alone.
            let Ok(env) = std::fs::read(format!("/proc/{pid}/environ")) else { return false };
            let theirs = env.split(|&b| b == 0).find_map(|v| v.strip_prefix(b"XDG_RUNTIME_DIR="));
            theirs == runtime.as_deref().map(std::os::unix::ffi::OsStrExt::as_bytes)
        })
        .collect()
}

extern "C" {
    fn kill(pid: i32, signal: i32) -> i32;
}

pub fn stop_cat() {
    for pid in processes("--katze") {
        // SAFETY: SIGTERM to a process found just now; `kill` has no memory effects.
        unsafe { kill(pid as i32, 15) };
    }
}

/// Remove the program (`--deinstallieren`). NOT WRITTEN YET.
pub fn uninstall() -> Result<(), String> {
    Err(crate::i18n::tr("Deinstallieren gibt es unter Linux noch nicht. Programmdatei löschen und --autostart aus.", "Uninstalling is not available on Linux yet. Delete the program file and run --autostart off.").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autostart_entry_quotes_the_path_and_names_the_switch() {
        let t = desktop_entry("/home/a b/$x/windmill", true);
        assert!(t.contains("Exec=\"/home/a b/\\$x/windmill\" --katze\n"), "{t}");
        assert!(desktop_entry("/bin/w", false).contains("Exec=\"/bin/w\" --hintergrund\n"));
        assert!(t.starts_with("[Desktop Entry]\n") && t.contains("Type=Application"));
    }

    #[test]
    fn old_entries_get_the_switch_once() {
        let old = "[Desktop Entry]\nExec=\"/bin/w\"\nTerminal=false\n";
        let new = with_switch(old).unwrap();
        assert_eq!(new, "[Desktop Entry]\nExec=\"/bin/w\" --hintergrund\nTerminal=false\n");
        assert_eq!(with_switch(&new), None);
        assert_eq!(with_switch("Exec=\"/bin/w\" --katze\n"), None);
    }
}
