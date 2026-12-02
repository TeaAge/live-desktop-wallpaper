//! What can be shown: the built-in simulations and media files. Media come from Wallpaper
//! Alive (its Steam Workshop folder, found through Steam's library list) and from files the
//! user picks. Nothing is copied: the wallpapers are played where they are.

use std::path::{Path, PathBuf};

/// Setting value of the built-in windmill simulation.
pub const WINDMILL: &str = "windmuehle";

/// Steam app id of Wallpaper Alive; its workshop items live in `workshop/content/<id>`.
const WALLPAPER_ALIVE_APP: &str = "2003310";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Simulation,
    Video,
    Image,
    Gif,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Simulation => "Simulation",
            Kind::Video => "Video",
            Kind::Image => "Bild",
            Kind::Gif => "GIF",
        }
    }
}

/// The kind of a media file, by its extension.
pub fn kind_of(path: &Path) -> Option<Kind> {
    let ext = path.extension()?.to_string_lossy().to_ascii_lowercase();
    match ext.as_str() {
        "mp4" | "m4v" | "webm" | "mkv" | "mov" | "wmv" | "avi" => Some(Kind::Video),
        "gif" => Some(Kind::Gif),
        "png" | "jpg" | "jpeg" | "bmp" | "tif" | "tiff" | "jxr" | "webp" | "heic" => Some(Kind::Image),
        _ => None,
    }
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub title: String,
    pub kind: Kind,
    /// Where it comes from ("Wallpaper Alive", "Datei", ...).
    pub source: &'static str,
    /// The settings value: [`WINDMILL`] or the media file's path.
    pub value: String,
}

impl Entry {
    pub fn windmill() -> Self {
        Entry { title: "Windmühle".into(), kind: Kind::Simulation, source: "eingebaut", value: WINDMILL.into() }
    }

    /// An entry for any media file the user picked.
    pub fn file(path: &Path) -> Option<Self> {
        let kind = kind_of(path)?;
        let title = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        Some(Entry { title, kind, source: "Datei", value: path.display().to_string() })
    }

    pub fn path(&self) -> Option<PathBuf> {
        (self.kind != Kind::Simulation).then(|| PathBuf::from(&self.value))
    }
}

/// Everything available: the simulations first, then the media sorted by title.
pub fn scan() -> Vec<Entry> {
    let mut media = Vec::new();
    for dir in wallpaper_alive_dirs() {
        let Ok(items) = std::fs::read_dir(&dir) else { continue };
        for item in items.flatten() {
            if let Some(e) = wallpaper_alive_item(&item.path()) {
                media.push(e);
            }
        }
    }
    media.sort_by_key(|e| e.title.to_lowercase());
    let mut all = vec![Entry::windmill()];
    all.extend(media);
    all
}

/// The entry for a settings value: one from the library, else a plain file.
pub fn find(entries: &[Entry], value: &str) -> Option<Entry> {
    if let Some(e) = entries.iter().find(|e| e.value.eq_ignore_ascii_case(value)) {
        return Some(e.clone());
    }
    if value == WINDMILL {
        return Some(Entry::windmill());
    }
    Entry::file(Path::new(value))
}

/// One workshop item: a folder with `info.json` (`{"title": ...}`), the media file and a
/// `preview.*` image.
fn wallpaper_alive_item(dir: &Path) -> Option<Entry> {
    let files: Vec<PathBuf> = std::fs::read_dir(dir).ok()?.flatten().map(|f| f.path()).filter(|p| p.is_file()).collect();
    let is_preview = |p: &PathBuf| p.file_stem().is_some_and(|s| s.eq_ignore_ascii_case("preview"));
    // The largest media file that is not the preview.
    let media = files
        .iter()
        .filter(|p| !is_preview(p) && kind_of(p).is_some())
        .max_by_key(|p| std::fs::metadata(p).map_or(0, |m| m.len()))?;
    let title = std::fs::read_to_string(dir.join("info.json"))
        .ok()
        .and_then(|t| json_string(&t, "title"))
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| media.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
    Some(Entry { title: title.trim().to_string(), kind: kind_of(media)?, source: "Wallpaper Alive", value: media.display().to_string() })
}

/// The string value of `"key": "..."` in a small JSON text (with the usual escapes).
pub fn json_string(text: &str, key: &str) -> Option<String> {
    let at = text.find(&format!("\"{key}\""))? + key.len() + 2;
    let rest = text[at..].trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'u' => {
                    let hex: String = chars.by_ref().take(4).collect();
                    out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?).unwrap_or('?'));
                }
                other => out.push(other),
            },
            c => out.push(c),
        }
    }
    None
}

/// `workshop/content/2003310` in every Steam library that has it.
fn wallpaper_alive_dirs() -> Vec<PathBuf> {
    let mut libs = Vec::new();
    if let Some(steam) = steam_path() {
        libs.push(steam.clone());
        if let Ok(vdf) = std::fs::read_to_string(steam.join("steamapps").join("libraryfolders.vdf")) {
            libs.extend(vdf_paths(&vdf).into_iter().map(PathBuf::from));
        }
    }
    let mut dirs: Vec<PathBuf> = Vec::new();
    for lib in libs {
        let d = lib.join("steamapps").join("workshop").join("content").join(WALLPAPER_ALIVE_APP);
        if d.is_dir() && !dirs.iter().any(|x| x.to_string_lossy().eq_ignore_ascii_case(&d.to_string_lossy())) {
            dirs.push(d);
        }
    }
    dirs
}

/// The `"path" "..."` values of Steam's `libraryfolders.vdf`.
fn vdf_paths(vdf: &str) -> Vec<String> {
    vdf.lines()
        .filter_map(|line| {
            let line = line.trim();
            let rest = line.strip_prefix("\"path\"")?.trim();
            let inner = rest.strip_prefix('"')?.strip_suffix('"')?;
            Some(inner.replace("\\\\", "\\"))
        })
        .collect()
}

#[cfg(windows)]
fn steam_path() -> Option<PathBuf> {
    use crate::win32::*;
    unsafe {
        let mut key: HKEY = 0;
        if RegOpenKeyExW(HKEY_CURRENT_USER, wide("Software\\Valve\\Steam").as_ptr(), 0, KEY_READ, &mut key) != 0 {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = (buf.len() * 2) as u32;
        let mut kind = 0;
        let ok = RegQueryValueExW(key, wide("SteamPath").as_ptr(), std::ptr::null_mut(), &mut kind, buf.as_mut_ptr() as *mut u8, &mut len) == 0;
        RegCloseKey(key);
        ok.then(|| PathBuf::from(from_wide(&buf).replace('/', "\\")))
    }
}

#[cfg(not(windows))]
fn steam_path() -> Option<PathBuf> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_titles_and_library_paths() {
        assert_eq!(json_string(r#"{"title": "Sakura trees"}"#, "title").as_deref(), Some("Sakura trees"));
        assert_eq!(json_string(r#"{"title":"Gr\u00fcn \"x\""}"#, "title").as_deref(), Some("Grün \"x\""));
        let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"Q:\\\\SteamLibrary\"\n\t}\n}";
        assert_eq!(vdf_paths(vdf), vec!["C:\\Program Files (x86)\\Steam".to_string(), "Q:\\SteamLibrary".to_string()]);
        assert_eq!(kind_of(Path::new("a/B.MP4")), Some(Kind::Video));
        assert_eq!(kind_of(Path::new("preview.gif")), Some(Kind::Gif));
        assert_eq!(kind_of(Path::new("info.json")), None);
    }
}
