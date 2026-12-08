//! Still pictures as the desktop's own background (setting `standbild_windows`; the Windows
//! counterpart is in `app.rs`): GNOME is told through `gsettings`. What it showed before is
//! kept in `original-hintergrund.txt` and only leaves that file once putting it back worked, so
//! a crash or a failed restore loses nothing.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::fit::Fit;
use crate::linux::log;

const SCHEMA: &str = "org.gnome.desktop.background";
const KEYS: [&str; 3] = ["picture-uri", "picture-uri-dark", "picture-options"];

/// The values of [`KEYS`] that make GNOME show `path`, if it can do so as we would.
pub fn wanted(path: &Path, fit: Fit, spanned: bool) -> Option<[String; 3]> {
    let extension = path.extension()?.to_string_lossy().to_ascii_lowercase();
    if !["png", "jpg", "jpeg", "bmp", "tif", "tiff"].contains(&extension.as_str()) {
        return None;
    }
    let options = match (fit, spanned) {
        (Fit::Fill, true) => "spanned",
        (Fit::Fit, true) => return None, // GNOME cannot show a whole picture across monitors
        (Fit::Fill, false) => "zoom",
        (Fit::Fit, false) => "scaled",
    };
    let uri = file_uri(&std::path::absolute(path).ok()?);
    Some([uri.clone(), uri, options.to_string()])
}

fn file_uri(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut uri = String::from("file://");
    for &b in path.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            uri.push(b as char);
        } else {
            uri.push_str(&format!("%{b:02X}"));
        }
    }
    uri
}

/// Runs `gsettings` with these arguments; its output.
type Run = fn(&[&str]) -> Result<String, String>;

fn gsettings(args: &[&str]) -> Result<String, String> {
    // Other desktops may have the keys without showing what they say.
    if !std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.split(':').any(|d| d.eq_ignore_ascii_case("GNOME"))) {
        return Err("only GNOME is supported".into());
    }
    let out = Command::new("gsettings").args(args).output().map_err(|e| format!("gsettings: {e}"))?;
    if !out.status.success() {
        return Err(format!("gsettings: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

pub struct Native {
    run: Run,
    file: PathBuf,
    /// What the desktop was last told.
    shown: Option<[String; 3]>,
    /// What did not work, not to be tried again and again.
    failed: Option<[String; 3]>,
    /// An original left by an earlier run has been looked after.
    checked: bool,
}

impl Native {
    pub fn new() -> Native {
        Native::with(gsettings, crate::settings::dir().join("original-hintergrund.txt"))
    }

    fn with(run: Run, file: PathBuf) -> Native {
        Native { run, file, shown: None, failed: None, checked: false }
    }

    /// Whether the desktop shows our picture.
    pub fn active(&self) -> bool {
        self.shown.is_some()
    }

    /// Show these values, or (None) what the desktop had before.
    pub fn show(&mut self, want: Option<[String; 3]>) {
        let Some(want) = want else {
            if self.shown.is_some() || !self.checked {
                self.restore();
            }
            return;
        };
        if self.shown.as_ref() == Some(&want) || self.failed.as_ref() == Some(&want) {
            return;
        }
        match self.save().and_then(|()| self.set(&want)) {
            Ok(()) => {
                log("the desktop shows the picture itself");
                self.shown = Some(want);
            }
            Err(e) => {
                log(&format!("picture not handed to the desktop: {e}"));
                self.failed = Some(want);
                self.restore();
            }
        }
    }

    /// The next [`Native::show`] reports and sets again (new windows).
    pub fn forget(&mut self) {
        self.shown = None;
    }

    fn set(&self, values: &[String; 3]) -> Result<(), String> {
        KEYS.iter().zip(values).try_for_each(|(key, value)| (self.run)(&["set", SCHEMA, key, value]).map(drop))
    }

    /// Keep what the desktop shows, unless an original is kept already.
    fn save(&self) -> Result<(), String> {
        if self.file.exists() {
            return Ok(());
        }
        let values = KEYS.iter().map(|key| (self.run)(&["get", SCHEMA, key])).collect::<Result<Vec<_>, _>>()?;
        let error = |e: std::io::Error| e.to_string();
        if let Some(dir) = self.file.parent() {
            std::fs::create_dir_all(dir).map_err(error)?;
        }
        std::fs::write(&self.file, values.join("\n") + "\n").map_err(error)
    }

    /// Give the desktop its own background back.
    pub fn restore(&mut self) {
        self.shown = None;
        self.checked = true;
        let Ok(text) = std::fs::read_to_string(&self.file) else { return };
        let mut lines = text.lines().map(String::from);
        let (Some(a), Some(b), Some(c)) = (lines.next(), lines.next(), lines.next()) else { return };
        match self.set(&[a, b, c]) {
            Ok(()) => {
                log("the desktop has its own background again");
                let _ = std::fs::remove_file(&self.file);
            }
            Err(e) => log(&format!("desktop background not restored: {e}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    thread_local! {
        static CALLS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }

    fn fake(args: &[&str]) -> Result<String, String> {
        CALLS.with(|c| c.borrow_mut().push(args.join(" ")));
        Ok(format!("'old {}'", args[2]))
    }

    #[test]
    fn saves_the_original_once_and_puts_it_back() {
        let file = std::env::temp_dir().join(format!("windmill-native-test-{}", std::process::id()));
        let mut n = Native::with(fake, file.clone());
        let a = wanted(Path::new("/p/a b.PNG"), Fit::Fill, false).unwrap();
        assert_eq!(a, ["file:///p/a%20b.PNG", "file:///p/a%20b.PNG", "zoom"]);
        n.show(Some(a));
        n.show(wanted(Path::new("/p/c.jpg"), Fit::Fit, false));
        assert!(n.active() && std::fs::read_to_string(&file).unwrap().starts_with("'old picture-uri'\n"));
        CALLS.with(|c| c.borrow_mut().clear());
        n.show(None);
        assert!(!n.active() && !file.exists());
        CALLS.with(|c| assert_eq!(c.borrow()[2], format!("set {SCHEMA} picture-options 'old picture-options'")));
        assert!(wanted(Path::new("/p/a.heic"), Fit::Fill, false).is_none());
        assert!(wanted(Path::new("/p/a.png"), Fit::Fit, true).is_none());
    }
}
