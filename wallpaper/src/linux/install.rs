//! Installing for the current user, starting with the session and removing it all again, the
//! counterpart of the Windows `install.rs`. Everything goes below the home folder:
//!
//! - the program: `~/.local/bin/windmill-wallpaper`
//! - the application entry and its icon: `$XDG_DATA_HOME` (`~/.local/share`)
//! - the GNOME Shell extension, embedded in the program, which is also switched on
//! - autostart entries: `$XDG_CONFIG_HOME/autostart` (`~/.config/autostart`)

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::control;
use crate::i18n::tr;

const NAME: &str = "windmill-wallpaper";
const EXTENSION: &str = "windmill@teaage.github.io";
const EXTENSION_FILES: [(&str, &str); 2] = [
    ("extension.js", include_str!("../../../packaging/linux/gnome-extension/windmill@teaage.github.io/extension.js")),
    ("metadata.json", include_str!("../../../packaging/linux/gnome-extension/windmill@teaage.github.io/metadata.json")),
];

/// Where the parts go.
struct Places {
    bin: PathBuf,
    data: PathBuf,
    config: PathBuf,
}

impl Places {
    fn get() -> Result<Places, String> {
        let var = |name: &str| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
        let home = var("HOME").ok_or("no HOME")?;
        Ok(Places {
            bin: home.join(".local/bin"),
            data: var("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local/share")),
            config: var("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config")),
        })
    }

    fn exe(&self) -> PathBuf {
        self.bin.join(NAME)
    }

    fn entry(&self) -> PathBuf {
        self.data.join("applications").join(format!("{NAME}.desktop"))
    }

    fn icon(&self, size: usize) -> PathBuf {
        self.data.join(format!("icons/hicolor/{size}x{size}/apps/{NAME}.png"))
    }

    fn extension(&self) -> PathBuf {
        self.data.join("gnome-shell/extensions").join(EXTENSION)
    }

    fn autostart(&self, cat: bool) -> PathBuf {
        self.config.join("autostart").join(if cat { "windmill-katze.desktop" } else { "windmill-wallpaper.desktop" })
    }
}

/// A path as it is written in an `Exec` line: quoted; a literal quote, backslash, backtick or
/// dollar needs a backslash.
fn quoted(path: &str) -> String {
    let inner: String = path.chars().flat_map(|c| if matches!(c, '"' | '\\' | '`' | '$') { vec!['\\', c] } else { vec![c] }).collect();
    format!("\"{inner}\"")
}

/// The text of an XDG autostart entry (`~/.config/autostart/*.desktop`). The switch is always
/// written out: without arguments the program opens its settings, as on Windows.
fn autostart_entry(exe: &str, cat: bool) -> String {
    let (name, args) = if cat { ("Windmühle Katze", "--katze") } else { ("Windmühle", "--hintergrund") };
    format!("[Desktop Entry]\nType=Application\nName={name}\nExec={} {args}\nTerminal=false\nX-GNOME-Autostart-enabled=true\n", quoted(exe))
}

/// The entry among the applications, which opens the settings.
fn application_entry(exe: &str, icon: &str) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName={}\nComment={}\nExec={} --einstellungen\nIcon={icon}\nTerminal=false\nCategories=Settings;DesktopSettings;\nStartupWMClass=Windmill-settings\n",
        tr("Windmühle", "Windmill"),
        tr("Lebendiges Hintergrundbild einstellen", "Set up the live wallpaper"),
        quoted(exe),
    )
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("{}: {e}", path.display());
    std::fs::create_dir_all(path.parent().ok_or("no folder")?).map_err(failed)?;
    std::fs::write(path, bytes).map_err(failed)
}

fn remove_file(path: &Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("{}: {e}", path.display())),
        _ => Ok(()),
    }
}

// ---- autostart ------------------------------------------------------------------------------

/// Switch starting with the session on or off, for the wallpaper or the cat. Returns the entry.
pub fn set_autostart(cat: bool, on: bool) -> Result<PathBuf, String> {
    set_autostart_for(&std::env::current_exe().map_err(|e| e.to_string())?, cat, on)
}

/// The same for the program at `exe`.
pub fn set_autostart_for(exe: &Path, cat: bool, on: bool) -> Result<PathBuf, String> {
    let path = Places::get()?.autostart(cat);
    if on {
        write(&path, autostart_entry(&exe.to_string_lossy(), cat).as_bytes())?;
    } else {
        remove_file(&path)?;
    }
    Ok(path)
}

pub fn autostart_enabled() -> bool {
    Places::get().is_ok_and(|p| p.autostart(false).exists())
}

/// Whether the cat starts with the session.
pub fn cat_autostart_enabled() -> bool {
    Places::get().is_ok_and(|p| p.autostart(true).exists())
}

/// An entry of an earlier version starts the wallpaper without a switch: add it.
pub fn upgrade_autostart() {
    let Ok(path) = Places::get().map(|p| p.autostart(false)) else { return };
    let Ok(text) = std::fs::read_to_string(&path) else { return };
    if let Some(new) = with_switch(&text) {
        let _ = write(&path, new.as_bytes());
    }
}

/// `text` with `--hintergrund` after a bare quoted `Exec` path, or None if nothing to do.
fn with_switch(text: &str) -> Option<String> {
    let bare = |l: &str| l.starts_with("Exec=\"") && l.ends_with('"');
    text.lines().any(bare).then(|| text.lines().map(|l| if bare(l) { format!("{l} --hintergrund\n") } else { format!("{l}\n") }).collect())
}

// ---- install and uninstall ------------------------------------------------------------------

pub fn is_installed() -> bool {
    Places::get().is_ok_and(|p| p.exe().is_file() && p.entry().is_file())
}

pub fn installed_exe() -> PathBuf {
    Places::get().map(|p| p.exe()).unwrap_or_default()
}

pub struct Installed {
    pub exe: PathBuf,
    /// The GNOME extension is new or changed: GNOME loads it at the next login.
    pub log_in_again: bool,
}

/// Set up (or update) the copy of this program for the current user.
pub fn install() -> Result<Installed, String> {
    let places = Places::get()?;
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = places.exe();
    let program = std::fs::read(&me).map_err(|e| format!("{}: {e}", me.display()))?;
    if std::fs::read(&exe).ok().as_deref() != Some(&program) {
        // Beside it first, then renamed over it: a running copy cannot be written to.
        let new = places.bin.join(format!(".{NAME}.new"));
        write(&new, &program)?;
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&new, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
        std::fs::rename(&new, &exe).map_err(|e| format!("{}: {e}", exe.display()))?;
    }
    for size in [48, 256] {
        let mut rgba = crate::icon::windmill_bgra(size);
        rgba.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_raw(size as u32, size as u32, rgba).ok_or("icon")?.write_to(&mut png, image::ImageFormat::Png).map_err(|e| e.to_string())?;
        write(&places.icon(size), png.get_ref())?;
    }
    write_application_entry(&places)?;
    let mut changed = false;
    for (name, text) in EXTENSION_FILES {
        let path = places.extension().join(name);
        if std::fs::read_to_string(&path).ok().as_deref() != Some(text) {
            write(&path, text.as_bytes())?;
            changed = true;
        }
    }
    switch_extension(true);
    let gnome = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.contains("GNOME"));
    Ok(Installed { exe, log_in_again: changed && gnome })
}

fn write_application_entry(places: &Places) -> Result<(), String> {
    write(&places.entry(), application_entry(&places.exe().to_string_lossy(), &places.icon(256).to_string_lossy()).as_bytes())
}

/// The entry follows the language.
pub fn refresh_entries(language: u32) {
    if !is_installed() {
        return;
    }
    crate::i18n::set_language(language);
    if let Ok(places) = Places::get() {
        let _ = write_application_entry(&places);
    }
}

/// Remove the program, its entries, the extension and the settings (`--deinstallieren`).
pub fn uninstall() -> Result<(), String> {
    let places = Places::get()?;
    stop_cat();
    control::stop(&control::runtime_dir());
    let mut errors = Vec::new();
    switch_extension(false);
    for path in [places.autostart(false), places.autostart(true), places.entry(), places.icon(48), places.icon(256), places.exe()] {
        errors.extend(remove_file(&path).err());
    }
    for dir in [places.extension(), crate::settings::dir()] {
        if let Err(e) = std::fs::remove_dir_all(&dir) {
            if e.kind() != std::io::ErrorKind::NotFound {
                errors.push(format!("{}: {e}", dir.display()));
            }
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

/// A list as `gsettings` prints it (`['a', 'b']`, `@as []`) with `item` in it or not; None if
/// that is how it is already.
fn list_with(list: &str, item: &str, present: bool) -> Option<String> {
    let inner = list.trim().trim_start_matches("@as").trim().strip_prefix('[')?.strip_suffix(']')?;
    let mut items: Vec<&str> = inner.split(',').map(|s| s.trim().trim_matches('\'')).filter(|s| !s.is_empty()).collect();
    if items.contains(&item) == present {
        return None;
    }
    if present {
        items.push(item);
    } else {
        items.retain(|i| *i != item);
    }
    let quoted: Vec<String> = items.iter().map(|i| format!("'{i}'")).collect();
    Some(format!("[{}]", quoted.join(", ")))
}

/// Switch the GNOME extension on or off. Without GNOME (or `gsettings`) nothing happens.
fn switch_extension(on: bool) {
    for (key, present) in [("enabled-extensions", on), ("disabled-extensions", false)] {
        let Ok(out) = Command::new("gsettings").args(["get", "org.gnome.shell", key]).stderr(Stdio::null()).output() else { return };
        if let Some(new) = list_with(&String::from_utf8_lossy(&out.stdout), EXTENSION, present) {
            let _ = Command::new("gsettings").args(["set", "org.gnome.shell", key, &new]).stdout(Stdio::null()).stderr(Stdio::null()).status();
        }
    }
}

// ---- processes ------------------------------------------------------------------------------

/// Run `exe` with `switch` as its own process, which outlives this one.
fn spawn(exe: &Path, switch: &str) -> Result<(), String> {
    use std::os::unix::process::CommandExt;
    Command::new(exe)
        .arg(switch)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // Ctrl+C in the terminal that started it does not end it.
        .process_group(0)
        .spawn()
        .map(|mut child| {
            // Reaped in the background, so an ended one is not left as a zombie.
            std::thread::spawn(move || child.wait());
        })
        .map_err(|e| format!("{}: {e}", exe.display()))
}

pub fn start(exe: &Path) -> Result<(), String> {
    spawn(exe, "--hintergrund")
}

/// Start the wallpaper from this program.
pub fn start_wallpaper() -> Result<(), String> {
    start(&std::env::current_exe().map_err(|e| e.to_string())?)
}

pub fn start_cat(exe: &Path) -> Result<(), String> {
    spawn(exe, "--katze")
}

/// The processes of this program started with `switch`, in this session.
pub fn processes(switch: &str) -> Vec<u32> {
    use std::os::unix::ffi::OsStrExt;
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
            theirs == runtime.as_deref().map(OsStrExt::as_bytes)
        })
        .collect()
}

/// Whether the running wallpaper is another program than this one (an older version).
pub fn outdated() -> bool {
    let Ok(mine) = std::env::current_exe().and_then(std::fs::read) else { return false };
    // `/proc/<pid>/exe` is the file that runs, even when it has been replaced on disk.
    processes("--hintergrund").iter().any(|pid| std::fs::read(format!("/proc/{pid}/exe")).is_ok_and(|theirs| theirs != mine))
}

/// Whether the running wallpaper was not started from the file now at `exe`.
pub fn runs_another(exe: &Path) -> bool {
    // A replaced file shows as "… (deleted)", which differs too.
    processes("--hintergrund").iter().any(|pid| std::fs::read_link(format!("/proc/{pid}/exe")).is_ok_and(|theirs| theirs != exe))
}

extern "C" {
    fn kill(pid: i32, signal: i32) -> i32;
}

/// End the cat and wait until she is gone: she saves her memory on the way out.
pub fn stop_cat() {
    let cats = processes("--katze");
    for &pid in &cats {
        // SAFETY: SIGTERM to a process found just now; `kill` has no memory effects.
        unsafe { kill(pid as i32, 15) };
    }
    // An ended process (even one not reaped yet) has an empty command line.
    let alive = |pid: &u32| std::fs::read(format!("/proc/{pid}/cmdline")).is_ok_and(|c| !c.is_empty());
    let since = std::time::Instant::now();
    while cats.iter().any(alive) && since.elapsed() < std::time::Duration::from_secs(2) {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_quote_the_path_and_name_the_switch() {
        let t = autostart_entry("/home/a b/$x/windmill", true);
        assert!(t.contains("Exec=\"/home/a b/\\$x/windmill\" --katze\n"), "{t}");
        assert!(autostart_entry("/bin/w", false).contains("Exec=\"/bin/w\" --hintergrund\n"));
        assert!(t.starts_with("[Desktop Entry]\n") && t.contains("Type=Application"));
        let a = application_entry("/bin/w", "/i.png");
        assert!(a.contains("Exec=\"/bin/w\" --einstellungen\n") && a.contains("Icon=/i.png\n"), "{a}");
    }

    #[test]
    fn old_entries_get_the_switch_once() {
        let old = "[Desktop Entry]\nExec=\"/bin/w\"\nTerminal=false\n";
        let new = with_switch(old).unwrap();
        assert_eq!(new, "[Desktop Entry]\nExec=\"/bin/w\" --hintergrund\nTerminal=false\n");
        assert_eq!(with_switch(&new), None);
        assert_eq!(with_switch("Exec=\"/bin/w\" --katze\n"), None);
    }

    #[test]
    fn the_extension_list_keeps_the_others() {
        assert_eq!(list_with("@as []\n", "w@x", true).as_deref(), Some("['w@x']"));
        assert_eq!(list_with("['a@b', 'w@x']", "w@x", true), None);
        assert_eq!(list_with("['a@b']", "w@x", true).as_deref(), Some("['a@b', 'w@x']"));
        assert_eq!(list_with("['a@b', 'w@x']", "w@x", false).as_deref(), Some("['a@b']"));
        assert_eq!(list_with("", "w@x", true), None);
    }
}
