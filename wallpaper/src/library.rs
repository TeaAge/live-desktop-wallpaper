//! What can be shown: the built-in simulations, shaders and media files. Media come from
//! Wallpaper Alive and Wallpaper Engine (their Steam Workshop folders, found through Steam's
//! library list), Lively Wallpaper, folders the user adds and files the user picks. Nothing
//! is copied: the wallpapers are played where they are.

use crate::settings::Category;
use std::path::{Path, PathBuf};

use crate::i18n::tr;

/// Setting value of the built-in windmill simulation.
pub const WINDMILL: &str = "windmuehle";

/// Setting value for "no wallpaper": the program draws nothing, the system's own wallpaper stays
/// visible and the cat still works. It is a normal value everywhere (a monitor's wallpaper, a
/// playlist or schedule entry, a favourite), only the engines treat it as "no scene".
pub const NONE: &str = "keiner";

/// Is the settings value [`NONE`]?
pub fn is_none(value: &str) -> bool {
    value.trim().eq_ignore_ascii_case(NONE)
}

/// What [`NONE`] means, for the places that show a hint (picker, tray).
pub fn none_description() -> &'static str {
    tr(
        "Nichts wird gezeichnet: Dein eigener Hintergrund bleibt sichtbar. Die Katze läuft weiter.",
        "Nothing is drawn: your own wallpaper stays visible. The cat keeps running.",
    )
}

/// Setting values of folders shown as a slide show start with this.
pub const FOLDER_PREFIX: &str = "ordner:";

/// Steam app ids whose workshop items we can show.
const WALLPAPER_ALIVE_APP: &str = "2003310";
const WALLPAPER_ENGINE_APP: &str = "431960";

/// The built-in simulations: setting value, German and English title.
pub const BUILTINS: &[(&str, &str, &str)] = &[
    (WINDMILL, "Windmühle", "Windmill"),
    ("leben", "Spiel des Lebens", "Game of Life"),
    ("schwarm", "Vogelschwarm", "Flocking birds"),
    ("reaktion", "Reaktion und Diffusion", "Reaction-diffusion"),
    ("pendel", "Doppelpendel (Chaos)", "Double pendulums (chaos)"),
    ("lorenz", "Lorenz-Attraktor", "Lorenz attractor"),
    ("fourier", "Fourier-Epizykel", "Fourier epicycles"),
    ("sonnensystem", "Sonnensystem in Echtzeit", "Solar system in real time"),
    ("mandelbrot", "Mandelbrot-Zoom", "Mandelbrot zoom"),
    ("himmel", "Himmel nach Tageszeit", "Sky by time of day"),
    ("polarlicht", "Polarlicht", "Aurora"),
    ("plasma", "Plasma", "Plasma"),
    ("spektrum", "Klangspektrum (reagiert auf Ton)", "Sound spectrum (reacts to audio)"),
    ("katzenhaus", "Katzenhaus (Pixel-Katzen)", "Cat house (pixel cats)"),
    ("parkour", "Parkour-Läufer", "Parkour runner"),
    ("dvd", "Springendes Logo (DVD-Bildschirmschoner)", "Bouncing logo (DVD screen saver)"),
    #[cfg(windows)]
    ("modellfenster", "Das Fenster des Modellbauers", "The Modelmaker’s Window"),
];

/// The built-in simulation a setting value names.
pub fn builtin(value: &str) -> Option<&'static str> {
    BUILTINS.iter().find(|b| b.0.eq_ignore_ascii_case(value)).map(|b| b.0)
}

pub fn builtin_title(value: &str) -> Option<String> {
    BUILTINS.iter().find(|b| b.0.eq_ignore_ascii_case(value)).map(|b| tr(b.1, b.2).to_string())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Simulation,
    Shader,
    Video,
    Image,
    Gif,
    /// A folder shown as a slide show.
    Folder,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Simulation => tr("Simulation", "Simulation"),
            Kind::Shader => tr("Shader", "Shader"),
            Kind::Video => tr("Video", "Video"),
            Kind::Image => tr("Bild", "Image"),
            Kind::Gif => tr("GIF", "GIF"),
            Kind::Folder => tr("Diashow", "Slide show"),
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
        "glsl" | "frag" | "hlsl" | "fx" => Some(Kind::Shader),
        _ => None,
    }
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub title: String,
    pub kind: Kind,
    /// Where it comes from ("Wallpaper Alive", "Datei", ...).
    pub source: &'static str,
    /// The settings value: a built-in name, a file path or `ordner:` + folder.
    pub value: String,
    /// A preview picture, if the source has one.
    pub preview: Option<PathBuf>,
}

impl Entry {
    fn builtin(b: &(&str, &str, &str)) -> Self {
        Entry { title: tr(b.1, b.2).to_string(), kind: Kind::Simulation, source: "eingebaut", value: b.0.to_string(), preview: None }
    }

    /// An entry for any media file the user picked.
    pub fn file(path: &Path) -> Option<Self> {
        if path.is_dir() {
            return Some(Self::folder(path));
        }
        let kind = kind_of(path)?;
        let title = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        Some(Entry { title, kind, source: "Datei", value: path.display().to_string(), preview: None })
    }

    pub fn folder(path: &Path) -> Self {
        let name = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string());
        Entry {
            title: format!("{}: {name}", tr("Diashow", "Slide show")),
            kind: Kind::Folder,
            source: "Ordner",
            value: format!("{FOLDER_PREFIX}{}", path.display()),
            preview: None,
        }
    }

    /// The entry for [`NONE`]. A simulation without a scene, listed with the built-ins.
    pub fn none() -> Self {
        Entry { title: tr("Kein Hintergrund", "No wallpaper").to_string(), kind: Kind::Simulation, source: "eingebaut", value: NONE.to_string(), preview: None }
    }

    pub fn path(&self) -> Option<PathBuf> {
        match self.kind {
            Kind::Simulation => None,
            Kind::Folder => Some(PathBuf::from(&self.value[FOLDER_PREFIX.len()..])),
            _ => Some(PathBuf::from(&self.value)),
        }
    }
}

/// A path for comparing: `/` and `\` alike, no trailing separator, lower case.
fn path_key(path: &str) -> String {
    path.trim().replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

/// Is the settings value (a file, a built-in name or `ordner:` + folder) the folder itself or
/// inside it? `D:\Wall` does not hold `D:\Wallpaper\x.mp4`.
pub fn is_under(value: &str, folder: &str) -> bool {
    let value = path_key(value.strip_prefix(FOLDER_PREFIX).unwrap_or(value));
    let folder = path_key(folder);
    if folder.is_empty() {
        return false;
    }
    value == folder || value.strip_prefix(folder.as_str()).is_some_and(|rest| rest.starts_with('\\'))
}

/// The library group an entry is listed in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    /// Stable, language independent; what the settings remember.
    pub key: String,
    pub name: String,
    /// The full path for a folder's group, else empty.
    pub subtitle: String,
    /// Position of the group in the list.
    pub rank: usize,
}

/// Rank of the group of files the user picked one by one: last.
const SINGLE_FILES_RANK: usize = 10_000;

/// The group of an entry: by its source; media of an added folder (and the folder's slide show)
/// go to that folder's group, the deepest one if folders are nested; anything else is a single
/// file.
pub fn group_of(entry: &Entry, folders: &[String]) -> Group {
    let fixed = |key: &str, name: &str, rank| Group { key: key.into(), name: name.into(), subtitle: String::new(), rank };
    match entry.source {
        "eingebaut" => fixed("eingebaut", tr("Eingebaute Animationen", "Built-in animations"), 0),
        "Shader" => fixed("shader", tr("Shader", "Shaders"), 1),
        "Wallpaper Engine" => fixed("wallpaper-engine", "Wallpaper Engine", 2),
        "Wallpaper Alive" => fixed("wallpaper-alive", "Wallpaper Alive", 3),
        "Lively" => fixed("lively", "Lively", 4),
        "Ordner" => {
            let best = folders.iter().enumerate().filter(|(_, f)| is_under(&entry.value, f)).max_by_key(|(_, f)| path_key(f).len());
            match best {
                Some((i, f)) => {
                    // Split on both separators by hand: `Path` only knows the current OS's one.
                    let name = f.trim().trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().map(str::to_string).filter(|n| !n.is_empty() && !n.ends_with(':')).unwrap_or_else(|| f.trim().to_string());
                    Group { key: format!("{FOLDER_PREFIX}{}", path_key(f)), name, subtitle: f.trim().to_string(), rank: 10 + i }
                }
                None => fixed("dateien", tr("Einzelne Dateien", "Single files"), SINGLE_FILES_RANK),
            }
        }
        _ => fixed("dateien", tr("Einzelne Dateien", "Single files"), SINGLE_FILES_RANK),
    }
}

/// The automatic groups come after the user's categories: their ranks are shifted by this.
const AUTOMATIC_RANK_OFFSET: usize = 1_000;

/// The group of the category at `index` of `cats`.
pub fn category_group(cats: &[Category], index: usize) -> Group {
    Group { key: crate::settings::category_key(&cats[index].name), name: cats[index].name.clone(), subtitle: String::new(), rank: index.min(AUTOMATIC_RANK_OFFSET - 1) }
}

/// The group an entry is listed in with the user's categories: the first category that holds it
/// (rank = its position), else its automatic group. An item belongs to one group of the list, so
/// an entry in a category is NOT listed in its automatic group as well.
pub fn group_with_categories(entry: &Entry, folders: &[String], cats: &[Category]) -> Group {
    match crate::settings::category_of(cats, &entry.value) {
        Some(i) => category_group(cats, i),
        None => Group { rank: AUTOMATIC_RANK_OFFSET + group_of(entry, folders).rank, ..group_of(entry, folders) },
    }
}

/// The values of a category that exist in the library (values of vanished entries are skipped),
/// in the category's order.
pub fn present_values(cat: &Category, entries: &[Entry]) -> Vec<String> {
    cat.entries.iter().filter_map(|v| entries.iter().find(|e| e.value.eq_ignore_ascii_case(v)).map(|e| e.value.clone())).collect()
}

/// Drop every value that lies in `folder` (for a removed folder: its playlist and favourites).
pub fn drop_under(list: &mut Vec<String>, folder: &str) {
    list.retain(|v| !is_under(v, folder));
}

/// The media files of a folder (for slide shows), sorted by name.
pub fn folder_items(dir: &Path) -> Vec<String> {
    let mut items: Vec<String> = std::fs::read_dir(dir)
        .map(|r| r.flatten().map(|f| f.path()).filter(|p| p.is_file() && matches!(kind_of(p), Some(Kind::Video | Kind::Image | Kind::Gif))).map(|p| p.display().to_string()).collect())
        .unwrap_or_default();
    items.sort_by_key(|p| p.to_lowercase());
    items
}

/// Folder that holds the user's own shaders (made with two examples on first use).
pub fn shader_dir() -> PathBuf {
    crate::settings::dir().join("shader")
}

/// Everything available: the simulations first, then shaders and media sorted by title.
pub fn scan(settings: &crate::settings::Settings) -> Vec<Entry> {
    let mut media = Vec::new();
    for dir in workshop_dirs(WALLPAPER_ALIVE_APP) {
        for item in read_dirs(&dir) {
            if let Some(e) = wallpaper_alive_item(&item) {
                media.push(e);
            }
        }
    }
    let mut we_dirs = workshop_dirs(WALLPAPER_ENGINE_APP);
    for lib in steam_libraries() {
        for sub in ["myprojects", "defaultprojects"] {
            let d = lib.join("steamapps").join("common").join("wallpaper_engine").join("projects").join(sub);
            if d.is_dir() {
                we_dirs.push(d);
            }
        }
    }
    for dir in we_dirs {
        for item in read_dirs(&dir) {
            if let Some(e) = wallpaper_engine_item(&item) {
                media.push(e);
            }
        }
    }
    for dir in lively_dirs() {
        for item in read_dirs(&dir) {
            if let Some(e) = lively_item(&item) {
                media.push(e);
            }
        }
    }
    let shaders = shader_dir();
    ensure_examples(&shaders);
    for p in read_files(&shaders) {
        if kind_of(&p) == Some(Kind::Shader) {
            if let Some(mut e) = Entry::file(&p) {
                e.source = "Shader";
                media.push(e);
            }
        }
    }
    let mut folders = Vec::new();
    for f in &settings.folders {
        let dir = PathBuf::from(f);
        if !dir.is_dir() {
            continue;
        }
        folders.push(Entry::folder(&dir));
        for p in read_files(&dir) {
            if let Some(mut e) = Entry::file(&p).filter(|e| e.kind != Kind::Folder) {
                e.source = "Ordner";
                media.push(e);
            }
        }
    }
    media.extend(added_file_entries(&settings.added_files, &media));
    media.sort_by_key(|e| (kind_rank(e.kind), e.title.to_lowercase()));
    let mut all = builtin_entries();
    all.extend(folders);
    all.extend(media);
    all
}

/// The entries of the single files the user added by hand. A file that is gone (or no longer a
/// media file) is skipped quietly; it comes back when the file does. A file the library already
/// lists through a folder or another source is not listed twice.
fn added_file_entries(files: &[String], listed: &[Entry]) -> Vec<Entry> {
    let mut seen: std::collections::HashSet<String> = listed.iter().map(|e| path_key(&e.value)).collect();
    let mut out = Vec::new();
    for f in files {
        let path = Path::new(f.trim());
        if !path.is_file() || !seen.insert(path_key(f)) {
            continue;
        }
        if let Some(e) = Entry::file(path) {
            out.push(e);
        }
    }
    out
}

/// Can the user take this entry off the list with "Remove from list"? Only the files added one
/// by one: everything else comes from a source (built-in, Steam, Lively, a folder) that has its
/// own way to go away.
pub fn is_removable(entry: &Entry) -> bool {
    entry.source == "Datei" && entry.kind != Kind::Folder
}

/// A file taken off the list: its value leaves a playlist or favourites list. (The same value
/// may be in the list in another case; the library compares values without regard to case.)
pub fn drop_value(list: &mut Vec<String>, value: &str) {
    list.retain(|v| !v.eq_ignore_ascii_case(value));
}

/// The built-in simulations and "no wallpaper". The latter is second, not first: the lists fall
/// back to their first entry (the windmill) when a value vanished, and a vanished file must
/// never turn into "no wallpaper".
fn builtin_entries() -> Vec<Entry> {
    let mut all: Vec<Entry> = BUILTINS.iter().map(Entry::builtin).collect();
    all.insert(1.min(all.len()), Entry::none());
    all
}

fn kind_rank(k: Kind) -> u8 {
    match k {
        Kind::Simulation => 0,
        Kind::Shader => 1,
        Kind::Folder => 2,
        _ => 3,
    }
}

thread_local! {
    /// When, for which folders and added files, and what the last scan found.
    static CACHE: std::cell::RefCell<Option<(std::time::Instant, Vec<String>, Vec<String>, Vec<Entry>)>> = const { std::cell::RefCell::new(None) };
}

/// [`scan`], at most every 20 seconds (scene changes look values up often).
pub fn scan_cached(settings: &crate::settings::Settings) -> Vec<Entry> {
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if let Some((at, folders, files, entries)) = c.as_ref() {
            if at.elapsed().as_secs() < 20 && *folders == settings.folders && *files == settings.added_files {
                return entries.clone();
            }
        }
        let entries = scan(settings);
        *c = Some((std::time::Instant::now(), settings.folders.clone(), settings.added_files.clone(), entries.clone()));
        entries
    })
}

/// The entry for a settings value: one from the library, else a plain file or folder.
pub fn find(entries: &[Entry], value: &str) -> Option<Entry> {
    if let Some(e) = entries.iter().find(|e| e.value.eq_ignore_ascii_case(value)) {
        return Some(e.clone());
    }
    if is_none(value) {
        return Some(Entry::none());
    }
    if let Some(b) = BUILTINS.iter().find(|b| b.0.eq_ignore_ascii_case(value)) {
        return Some(Entry::builtin(b));
    }
    if let Some(dir) = value.strip_prefix(FOLDER_PREFIX) {
        return Some(Entry::folder(Path::new(dir)));
    }
    Entry::file(Path::new(value))
}

fn read_dirs(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir).map(|r| r.flatten().map(|f| f.path()).filter(|p| p.is_dir()).collect()).unwrap_or_default()
}

fn read_files(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir).map(|r| r.flatten().map(|f| f.path()).filter(|p| p.is_file()).collect()).unwrap_or_default()
}

fn preview_in(dir: &Path) -> Option<PathBuf> {
    read_files(dir).into_iter().find(|p| {
        p.file_stem().is_some_and(|s| s.eq_ignore_ascii_case("preview")) && matches!(kind_of(p), Some(Kind::Image | Kind::Gif))
    })
}

/// One Wallpaper Alive item: a folder with `info.json` (`{"title": ...}`), the media file and a
/// `preview.*` image.
fn wallpaper_alive_item(dir: &Path) -> Option<Entry> {
    let files = read_files(dir);
    let is_preview = |p: &PathBuf| p.file_stem().is_some_and(|s| s.eq_ignore_ascii_case("preview"));
    // The largest media file that is not the preview.
    let media = files
        .iter()
        .filter(|p| !is_preview(p) && matches!(kind_of(p), Some(Kind::Video | Kind::Image | Kind::Gif)))
        .max_by_key(|p| std::fs::metadata(p).map_or(0, |m| m.len()))?;
    let title = std::fs::read_to_string(dir.join("info.json"))
        .ok()
        .and_then(|t| json_string(&t, "title"))
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| media.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
    Some(Entry {
        title: title.trim().to_string(),
        kind: kind_of(media)?,
        source: "Wallpaper Alive",
        value: media.display().to_string(),
        preview: preview_in(dir),
    })
}

/// One Wallpaper Engine item: `project.json` with `"type": "video"` and `"file"`. Scenes and
/// web wallpapers need Wallpaper Engine itself and are left out.
fn wallpaper_engine_item(dir: &Path) -> Option<Entry> {
    let json = std::fs::read_to_string(dir.join("project.json")).ok()?;
    let kind = json_top_string(&json, "type")?;
    if !kind.eq_ignore_ascii_case("video") {
        return None;
    }
    let file = dir.join(json_top_string(&json, "file")?);
    let kind = kind_of(&file).filter(|k| *k == Kind::Video)?;
    if !file.is_file() {
        return None;
    }
    let title = json_top_string(&json, "title").filter(|t| !t.trim().is_empty()).unwrap_or_else(|| file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
    let preview = json_top_string(&json, "preview").map(|p| dir.join(p)).filter(|p| p.is_file());
    Some(Entry { title: title.trim().to_string(), kind, source: "Wallpaper Engine", value: file.display().to_string(), preview })
}

/// One Lively Wallpaper item: `LivelyInfo.json` with `"Title"` and `"FileName"`; videos,
/// GIFs and pictures only.
fn lively_item(dir: &Path) -> Option<Entry> {
    let json = std::fs::read_to_string(dir.join("LivelyInfo.json")).ok()?;
    let json = json.trim_start_matches('\u{feff}');
    let name = json_top_string(json, "FileName").or_else(|| json_top_string(json, "fileName"))?;
    let file = if Path::new(&name).is_absolute() { PathBuf::from(&name) } else { dir.join(&name) };
    let kind = kind_of(&file).filter(|k| matches!(k, Kind::Video | Kind::Image | Kind::Gif))?;
    if !file.is_file() {
        return None;
    }
    let title = json_top_string(json, "Title").or_else(|| json_top_string(json, "title")).filter(|t| !t.trim().is_empty()).unwrap_or_else(|| file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
    let preview = json_top_string(json, "Thumbnail").map(|p| if Path::new(&p).is_absolute() { PathBuf::from(p) } else { dir.join(p) }).filter(|p| p.is_file());
    Some(Entry { title: title.trim().to_string(), kind, source: "Lively", value: file.display().to_string(), preview })
}

fn lively_dirs() -> Vec<PathBuf> {
    let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) else { return Vec::new() };
    let mut dirs = vec![local.join("Lively Wallpaper").join("Library").join("wallpapers")];
    if let Ok(packages) = std::fs::read_dir(local.join("Packages")) {
        for p in packages.flatten() {
            if p.file_name().to_string_lossy().to_ascii_lowercase().contains("livelywallpaper") {
                dirs.push(p.path().join("LocalCache").join("Local").join("Lively Wallpaper").join("Library").join("wallpapers"));
            }
        }
    }
    dirs.into_iter().filter(|d| d.is_dir()).collect()
}

/// Two small example shaders, so the feature can be found.
fn ensure_examples(dir: &Path) {
    if dir.exists() {
        return;
    }
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let _ = std::fs::write(dir.join("Beispiel Wellen.glsl"), EXAMPLE_GLSL);
    let _ = std::fs::write(dir.join("Beispiel Ringe.hlsl"), EXAMPLE_HLSL);
}

pub const EXAMPLE_GLSL: &str = "// Shadertoy-kompatibel: mainImage, iTime, iResolution, iMouse, iChannel0 (Ton).\n\
// Shadertoy compatible: mainImage, iTime, iResolution, iMouse, iChannel0 (audio).\n\
void mainImage(out vec4 fragColor, in vec2 fragCoord) {\n\
    vec2 uv = fragCoord / iResolution.xy;\n\
    float bass = texture(iChannel0, vec2(0.02, 0.25)).x;\n\
    float w = sin(uv.x * 10.0 + iTime) * 0.1 + sin(uv.x * 23.0 - iTime * 1.7) * 0.05;\n\
    float d = abs(uv.y - 0.5 - w * (1.0 + bass));\n\
    vec3 col = vec3(0.05, 0.07, 0.12) + vec3(0.3, 0.6, 1.0) * 0.004 / max(d, 0.002);\n\
    fragColor = vec4(col, 1.0);\n\
}\n";

pub const EXAMPLE_HLSL: &str = "// float4 mainImage(float2 fragCoord) mit iTime, iResolution, iMouse, iAudio[8] (32 Bänder).\n\
// float4 mainImage(float2 fragCoord) with iTime, iResolution, iMouse, iAudio[8] (32 bands).\n\
float4 mainImage(float2 fragCoord) {\n\
    float2 p = (fragCoord - 0.5 * iResolution.xy) / iResolution.y;\n\
    float r = length(p);\n\
    float bass = iAudio[0].x;\n\
    float ring = 0.5 + 0.5 * sin(r * 40.0 - iTime * 2.0 + bass * 6.0);\n\
    float3 col = lerp(float3(0.04, 0.05, 0.1), float3(1.0, 0.55, 0.2), pow(ring, 8.0) * exp(-r * 2.0));\n\
    return float4(col, 1.0);\n\
}\n";

/// The string value of `"key"` in the top-level object of a JSON text (nested objects with
/// the same key, like Wallpaper Engine's property `"type"`s, are skipped).
pub fn json_top_string(text: &str, key: &str) -> Option<String> {
    let b = text.as_bytes();
    let (mut i, mut depth) = (0usize, 0i32);
    while i < b.len() {
        match b[i] {
            b'{' | b'[' => depth += 1,
            b'}' | b']' => depth -= 1,
            b'"' => {
                let (s, end) = read_json_string(text, i)?;
                i = end;
                if depth == 1 && s == key {
                    let rest = text[i..].trim_start().strip_prefix(':')?.trim_start();
                    if rest.starts_with('"') {
                        let at = text.len() - rest.len();
                        return read_json_string(text, at).map(|(v, _)| v);
                    }
                    return None;
                }
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// The JSON string starting at byte `at` (a quote) and the byte after its closing quote.
fn read_json_string(text: &str, at: usize) -> Option<(String, usize)> {
    let mut out = String::new();
    let mut chars = text[at + 1..].char_indices();
    while let Some((k, c)) = chars.next() {
        match c {
            '"' => return Some((out, at + 1 + k + 1)),
            '\\' => match chars.next()?.1 {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'u' => {
                    let hex: String = chars.by_ref().take(4).map(|x| x.1).collect();
                    out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?).unwrap_or('?'));
                }
                other => out.push(other),
            },
            c => out.push(c),
        }
    }
    None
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

/// Every Steam library folder.
fn steam_libraries() -> Vec<PathBuf> {
    let mut libs = Vec::new();
    if let Some(steam) = steam_path() {
        libs.push(steam.clone());
        if let Ok(vdf) = std::fs::read_to_string(steam.join("steamapps").join("libraryfolders.vdf")) {
            libs.extend(vdf_paths(&vdf).into_iter().map(PathBuf::from));
        }
    }
    let mut out: Vec<PathBuf> = Vec::new();
    for l in libs {
        if !out.iter().any(|x| x.to_string_lossy().eq_ignore_ascii_case(&l.to_string_lossy())) {
            out.push(l);
        }
    }
    out
}

/// `workshop/content/<app>` in every Steam library that has it.
fn workshop_dirs(app: &str) -> Vec<PathBuf> {
    steam_libraries().into_iter().map(|lib| lib.join("steamapps").join("workshop").join("content").join(app)).filter(|d| d.is_dir()).collect()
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
    use crate::settings::Category;

    #[test]
    fn categories_come_first_and_take_their_entries() {
        let folders = vec![r"D:\Wall".to_string()];
        let cats = vec![
            Category { name: "Ruhig".into(), entries: vec![r"d:\wall\a.mp4".into(), "leben".into()] },
            Category { name: "Zwei".into(), entries: vec!["leben".into(), "weg".into()] },
        ];
        let in_cat = group_with_categories(&entry("Ordner", r"D:\Wall\a.mp4"), &folders, &cats);
        assert_eq!((in_cat.key.as_str(), in_cat.name.as_str(), in_cat.rank), ("kategorie:ruhig", "Ruhig", 0));
        // In two categories: listed in the first only.
        assert_eq!(group_with_categories(&entry("eingebaut", "leben"), &folders, &cats).key, "kategorie:ruhig");
        // Not in one: the automatic group, after every category.
        let auto = group_with_categories(&entry("Ordner", r"D:\Wall\b.mp4"), &folders, &cats);
        assert_eq!(auto.key, group_of(&entry("Ordner", r"D:\Wall\b.mp4"), &folders).key);
        assert!(auto.rank > group_with_categories(&entry("Shader", "weg"), &folders, &cats).rank);
        assert!(group_with_categories(&entry("eingebaut", "x"), &folders, &cats).rank > cats.len());
        // Without categories only the offset is new.
        assert_eq!(group_with_categories(&entry("Shader", "s"), &folders, &[]).key, "shader");
        // What is gone is skipped when playing a category.
        let entries = vec![entry("eingebaut", "leben"), entry("Ordner", r"D:\Wall\a.mp4")];
        assert_eq!(present_values(&cats[0], &entries), vec![r"D:\Wall\a.mp4".to_string(), "leben".to_string()]);
        assert_eq!(present_values(&cats[1], &entries), vec!["leben".to_string()]);
    }

    #[test]
    fn values_under_a_removed_folder_are_found() {
        // The folder itself and what is inside it, with either slash and any case.
        assert!(is_under(r"D:\Wall\a.mp4", r"D:\Wall"));
        assert!(is_under(r"D:\Wall", r"D:\Wall"));
        assert!(is_under(r"ordner:D:\Wall", r"D:\Wall"));
        assert!(is_under(r"D:/Wall/sub/a.gif", r"D:\Wall"));
        assert!(is_under(r"d:\wall\A.MP4", r"D:/WALL/"));
        assert!(is_under(r"D:\Wall\a.mp4", r"D:\Wall\"));
        assert!(is_under(r"D:\a.mp4", r"D:\"));
        // Same beginning, different folder.
        assert!(!is_under(r"D:\Wallpaper\x.mp4", r"D:\Wall"));
        assert!(!is_under(r"D:\Wallpaper", r"D:\Wall"));
        assert!(!is_under(r"D:\Other\Wall\x.mp4", r"D:\Wall"));
        assert!(!is_under("windmuehle", r"D:\Wall"));
        assert!(!is_under(r"D:\Wall\a.mp4", ""));
    }

    fn entry(source: &'static str, value: &str) -> Entry {
        Entry { title: "x".into(), kind: Kind::Video, source, value: value.into(), preview: None }
    }

    #[test]
    fn entries_land_in_their_groups() {
        let folders = vec![r"D:\Wall".to_string(), r"D:\Wall\Nature".to_string(), r"E:\Clips\".to_string()];
        let g = |e: &Entry| group_of(e, &folders);
        assert_eq!(g(&entry("eingebaut", "leben")).key, "eingebaut");
        assert_eq!(g(&entry("Shader", r"C:\s\a.glsl")).key, "shader");
        assert_eq!(g(&entry("Wallpaper Engine", r"C:\we\a.mp4")).key, "wallpaper-engine");
        assert_eq!(g(&entry("Wallpaper Alive", r"C:\wa\a.mp4")).key, "wallpaper-alive");
        assert_eq!(g(&entry("Lively", r"C:\l\a.mp4")).key, "lively");
        // A folder's media and its slide show share the folder's group.
        let a = g(&entry("Ordner", r"D:\Wall\a.mp4"));
        assert_eq!(a, g(&entry("Ordner", r"ordner:D:\WALL")));
        assert_eq!((a.name.as_str(), a.subtitle.as_str(), a.rank), ("Wall", r"D:\Wall", 10));
        // The longest matching folder wins.
        let n = g(&entry("Ordner", r"D:\Wall\Nature\b.png"));
        assert_eq!((n.name.as_str(), n.rank), ("Nature", 11));
        assert_ne!(n.key, a.key);
        assert_eq!(g(&entry("Ordner", r"ordner:D:\Wall\Nature")).key, n.key);
        // Trailing separator in the folder list.
        assert_eq!(g(&entry("Ordner", r"E:\Clips\c.gif")).name, "Clips");
        // Not in any folder, or picked one by one: single files (last).
        let single = g(&entry("Datei", r"D:\Wall\a.mp4"));
        assert_eq!((single.key.as_str(), single.rank), ("dateien", SINGLE_FILES_RANK));
        assert_eq!(g(&entry("Ordner", r"Z:\gone\a.mp4")), single);
        assert_eq!(g(&entry("unbekannt", "x")), single);
        assert!(g(&entry("eingebaut", "")).rank < g(&entry("Shader", "")).rank && n.rank < single.rank);
    }

    #[test]
    fn no_wallpaper_is_a_library_entry_after_the_windmill() {
        let all = builtin_entries();
        assert_eq!(all[0].value, WINDMILL, "list fallbacks keep landing on the windmill");
        assert_eq!(all[1].value, NONE);
        assert_eq!(all.iter().filter(|e| is_none(&e.value)).count(), 1);
        let none = &all[1];
        assert_eq!((none.kind, none.source), (Kind::Simulation, "eingebaut"));
        assert!(none.path().is_none() && none.preview.is_none());
        assert_eq!(group_of(none, &[]).key, "eingebaut");
        // Found with or without a scanned library, in any case; it is no built-in simulation.
        assert_eq!(find(&all, "KEINER").map(|e| e.value), Some(NONE.to_string()));
        assert_eq!(find(&[], NONE).map(|e| e.value), Some(NONE.to_string()));
        assert_eq!(find(&[], " keiner ").map(|e| e.kind), Some(Kind::Simulation));
        assert_eq!(builtin(NONE), None);
        assert!(!is_none("keiner.mp4") && !is_none("") && !is_none(WINDMILL));
        assert!(!none_description().is_empty());
        // A category can hold it like any entry.
        let cat = Category { name: "Ruhe".into(), entries: vec![NONE.into(), "weg".into()] };
        assert_eq!(present_values(&cat, &all), vec![NONE.to_string()]);
    }

    #[test]
    fn drop_under_keeps_the_rest() {
        let mut list = vec![r"D:\Wall\a.mp4".to_string(), r"D:\Wallpaper\x.mp4".into(), "windmuehle".into(), r"ordner:D:\WALL".into()];
        drop_under(&mut list, r"d:\wall");
        assert_eq!(list, vec![r"D:\Wallpaper\x.mp4".to_string(), "windmuehle".into()]);
    }

    #[test]
    fn reads_titles_and_library_paths() {
        assert_eq!(json_string(r#"{"title": "Sakura trees"}"#, "title").as_deref(), Some("Sakura trees"));
        assert_eq!(json_string(r#"{"title":"Gr\u00fcn \"x\""}"#, "title").as_deref(), Some("Grün \"x\""));
        let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"Q:\\\\SteamLibrary\"\n\t}\n}";
        assert_eq!(vdf_paths(vdf), vec!["C:\\Program Files (x86)\\Steam".to_string(), "Q:\\SteamLibrary".to_string()]);
        assert_eq!(kind_of(Path::new("a/B.MP4")), Some(Kind::Video));
        assert_eq!(kind_of(Path::new("preview.gif")), Some(Kind::Gif));
        assert_eq!(kind_of(Path::new("info.json")), None);
        assert_eq!(kind_of(Path::new("x.frag")), Some(Kind::Shader));
    }

    #[test]
    fn reads_wallpaper_engine_and_lively_items() {
        let dir = std::env::temp_dir().join(format!("windmill-lib-test-{}", std::process::id()));
        let we = dir.join("we");
        std::fs::create_dir_all(&we).unwrap();
        std::fs::write(we.join("project.json"), r#"{"file":"clip.mp4","general":{"properties":{"c":{"type":"color"}}},"preview":"preview.jpg","title":"Waldsee","type":"video"}"#).unwrap();
        std::fs::write(we.join("clip.mp4"), b"x").unwrap();
        let e = wallpaper_engine_item(&we).unwrap();
        assert_eq!(e.title, "Waldsee");
        assert_eq!(e.kind, Kind::Video);
        std::fs::write(we.join("project.json"), r#"{"file":"scene.json","title":"S","type":"scene"}"#).unwrap();
        assert!(wallpaper_engine_item(&we).is_none());
        let lv = dir.join("lv");
        std::fs::create_dir_all(&lv).unwrap();
        std::fs::write(lv.join("LivelyInfo.json"), "\u{feff}{\"Title\": \"Regen\", \"Type\": 7, \"FileName\": \"regen.webm\"}").unwrap();
        std::fs::write(lv.join("regen.webm"), b"x").unwrap();
        let e = lively_item(&lv).unwrap();
        assert_eq!(e.title, "Regen");
        assert_eq!(e.source, "Lively");
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(builtin("Leben"), Some("leben"));
        assert!(find(&[], "ordner:C:\\x").is_some_and(|e| e.kind == Kind::Folder));
    }

    #[test]
    fn added_files_are_listed_once_and_missing_ones_skipped() {
        let dir = std::env::temp_dir().join(format!("windmill-added-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b, text) = (dir.join("a.png"), dir.join("b.mp4"), dir.join("notes.txt"));
        for f in [&a, &b, &text] {
            std::fs::write(f, b"x").unwrap();
        }
        let listed = vec![Entry::file(&b).map(|mut e| { e.source = "Ordner"; e }).unwrap()];
        let files = vec![
            a.display().to_string(),
            a.display().to_string().to_uppercase(),
            b.display().to_string(),
            text.display().to_string(),
            dir.join("gone.png").display().to_string(),
            dir.display().to_string(),
        ];
        let found = added_file_entries(&files, &listed);
        let _ = std::fs::remove_dir_all(&dir);
        // Only a.png: the upper-case copy is the same file on Windows (the key ignores case), b.mp4 is
        // listed through its folder, the text file is no media, the missing file and the folder are skipped.
        assert_eq!(found.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(), ["a"]);
        assert_eq!(found[0].source, "Datei");
        assert!(is_removable(&found[0]));
        assert!(!is_removable(&listed[0]));
        assert!(!is_removable(&Entry::folder(Path::new("D:\\x"))));
        assert!(!is_removable(&builtin_entries()[0]));
    }

    #[test]
    fn a_removed_file_leaves_the_lists() {
        let mut playlist = vec!["windmuehle".to_string(), r"D:\a.png".to_string(), r"D:\b.png".to_string()];
        drop_value(&mut playlist, r"d:\A.PNG");
        assert_eq!(playlist, ["windmuehle", r"D:\b.png"]);
    }
}
