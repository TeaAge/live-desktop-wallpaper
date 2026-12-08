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
    let path = autostart_path(cat)?;
    if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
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
    use std::os::unix::process::CommandExt;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    std::process::Command::new(exe)
        .arg("--hintergrund")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        // Ctrl+C in the terminal that started it does not end it.
        .process_group(0)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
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
