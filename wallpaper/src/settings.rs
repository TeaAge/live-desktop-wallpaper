//! Settings, stored as a small INI-like text file in `%APPDATA%\Windmill\wallpaper.ini`.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use windmill_core::{MAX_POINTS, MIN_POINTS, STYLES};

// Choices offered in the tray menu and the launcher.
pub const POINT_CHOICES: [usize; 8] = [8, 12, 16, 24, 32, 48, 64, 80];
pub const SPEED_CHOICES: [f64; 8] = [2.0, 3.0, 5.0, 10.0, 15.0, 20.0, 30.0, 45.0];
pub const TRAIL_CHOICES: [f64; 6] = [0.0, 0.5, 1.0, 1.5, 2.0, 3.0];
pub const GLOW_CHOICES: [f32; 6] = [0.0, 0.5, 0.75, 1.0, 1.25, 1.5];
pub const FPS_CHOICES: [u32; 3] = [30, 60, 0];
pub const RESEED_CHOICES: [u32; 5] = [0, 1, 5, 15, 60];
pub const STYLE_CYCLE_CHOICES: [u32; 4] = [0, 5, 15, 60];

pub fn number(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("{v:.0}")
    } else {
        format!("{v}").replace('.', ",")
    }
}

pub fn minutes(m: u32) -> String {
    match m {
        0 => "Nie".into(),
        1 => "Jede Minute".into(),
        60 => "Jede Stunde".into(),
        m => format!("Alle {m} Minuten"),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// What is shown: [`crate::library::WINDMILL`] or the path of a video, image or GIF.
    pub wallpaper: String,
    /// How media cover the screen: 0 fill (crop), 1 fit (black bars).
    pub fit: u32,
    /// Index into `STYLES`.
    pub style: usize,
    pub points: usize,
    /// Degrees per second.
    pub speed: f64,
    pub clockwise: bool,
    /// 0 balanced, 1 random, 2 hull edge (`StartMode::from_u32`).
    pub start: u32,
    pub seed: u64,
    /// Seconds.
    pub trail: f64,
    /// 0..1.5
    pub glow: f32,
    /// Frames per second; 0 = monitor refresh rate.
    pub fps: u32,
    /// Stop drawing while a maximized or full-screen window hides the desktop.
    pub pause_when_covered: bool,
    /// New random points every n minutes (0 = never).
    pub reseed_minutes: u32,
    /// Next style every n minutes (0 = never).
    pub style_minutes: u32,
    /// Progress display (points grow and change color with every hit).
    pub progress: bool,
    /// Progress counts from Windows start instead of from the start of the wallpaper.
    pub progress_from_boot: bool,

    // ---- 1.2 ----
    /// 0 every monitor the same, 1 each monitor its own, 2 one picture spanned over all.
    pub monitor_mode: u32,
    /// Monitor 2, 3, ... in mode 1 (monitor 1 uses `wallpaper`).
    pub monitor_wallpapers: Vec<String>,
    /// Change through these every `playlist_minutes` (0 = off).
    pub playlist: Vec<String>,
    /// User-marked library values, independent of the playlist.
    pub favorites: Vec<String>,
    pub playlist_minutes: u32,
    pub shuffle: bool,
    /// From this time of day (minutes after midnight) on, show that wallpaper.
    pub schedule: Vec<(u32, String)>,
    /// Crossfade between wallpapers, seconds (0 = cut).
    pub fade: f32,
    /// Extra folders whose media appear in the library.
    pub folders: Vec<String>,
    /// Single media files the user added by hand ("Other file ..." or drag and drop). They stay in
    /// the library until the user takes them off the list; the files themselves are never touched.
    pub added_files: Vec<String>,
    /// Keys of the library groups that are folded in (`library::group_of`).
    pub collapsed: Vec<String>,
    /// The user's own library categories, in the order they are listed.
    pub categories: Vec<Category>,
    pub sound: bool,
    /// 0..100
    pub volume: u32,
    /// Windmill note sound (`Instrument::from_u32`).
    pub instrument: u32,
    /// Sound only while no window is open on the desktop.
    pub sound_only_free: bool,
    /// Sound only while the desktop itself has the focus.
    pub sound_only_focus: bool,
    /// Silent while another program plays sound.
    pub sound_yield: bool,
    /// On battery: 0 as usual, 1 half frame rate, 2 pause.
    pub battery: u32,
    /// Pause in remote desktop sessions.
    pub pause_remote: bool,
    /// Pause while one of these programs runs (exe names).
    pub pause_programs: Vec<String>,
    /// Still images go to Windows' own wallpaper (no drawing at all).
    pub static_native: bool,
    /// Ctrl+Alt+P pause, N next, M sound.
    pub hotkeys: bool,
    /// 0 system language, 1 German, 2 English.
    pub language: u32,
    /// Appearance: 0 system, 1 light, 2 dark.
    pub design: u32,
    /// Look for a new version at every start (only api.github.com is contacted).
    pub update_check: bool,
    /// Install a new version without asking (only while `update_check` is on).
    pub update_auto: bool,
    /// The version that was last installed by itself, so a failing one is tried only once.
    pub update_tried: String,
    /// Unix seconds of the last check.
    pub update_checked: u64,
    /// Also offer preview (prerelease) versions, not only the latest stable release.
    pub update_previews: bool,
    /// The one-time hint that automatic update checks are off was shown.
    pub update_hint_shown: bool,
    /// The version whose "new version" notice was shown (it is shown once per version).
    pub update_notified: String,
    /// Simulations react to the mouse.
    pub mouse: bool,
    /// For the sky: degrees, None = estimated from the time zone.
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    /// Parkour runner: 0 slow, 1 normal, 2 fast.
    pub parkour_speed: u32,
    /// Parkour runner: 0 automatic (themes change along the way), 1 dusk, 2 night, 3 sunrise.
    pub parkour_theme: u32,
    /// Parkour runner: a fixed world seed, None = a new random world at every start.
    pub parkour_seed: Option<u64>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            wallpaper: crate::library::WINDMILL.to_string(),
            fit: 0,
            style: 0,
            points: 24,
            speed: 10.0,
            clockwise: true,
            start: 0,
            seed: 1,
            trail: 1.5,
            glow: 1.0,
            fps: 60,
            pause_when_covered: true,
            reseed_minutes: 15,
            style_minutes: 0,
            progress: true,
            progress_from_boot: false,
            monitor_mode: 0,
            monitor_wallpapers: Vec::new(),
            playlist: Vec::new(),
            favorites: Vec::new(),
            playlist_minutes: 0,
            shuffle: false,
            schedule: Vec::new(),
            fade: 1.0,
            folders: Vec::new(),
            added_files: Vec::new(),
            collapsed: Vec::new(),
            categories: Vec::new(),
            sound: false,
            volume: 60,
            instrument: 2,
            sound_only_free: false,
            sound_only_focus: false,
            sound_yield: true,
            battery: 1,
            pause_remote: true,
            pause_programs: Vec::new(),
            static_native: false,
            hotkeys: true,
            language: 0,
            design: 0,
            update_check: true,
            update_auto: true,
            update_tried: String::new(),
            update_checked: 0,
            update_previews: false,
            update_hint_shown: false,
            update_notified: String::new(),
            mouse: true,
            latitude: None,
            longitude: None,
            parkour_speed: 1,
            parkour_theme: 0,
            parkour_seed: None,
        }
    }
}

/// `a | b | c` (paths never contain `|`).
fn list(v: &str) -> Vec<String> {
    v.split('|').map(str::trim).filter(|x| !x.is_empty()).map(String::from).collect()
}

// ---- user categories ---------------------------------------------------------------------------

/// A category the user made in the library: a name and the settings values (as in the playlist)
/// of its entries. Values of entries that are gone are kept (a drive that is not plugged in
/// today comes back); they are simply not shown, and a removed folder drops its values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Category {
    pub name: String,
    pub entries: Vec<String>,
}

/// Longest category name, in characters.
pub const MAX_CATEGORY_NAME: usize = 60;

/// Prefix of the library group key of a category (`library::group_with_categories`).
pub const CATEGORY_KEY: &str = "kategorie:";

/// A usable name: `|` and `=` (they separate the settings line) and control characters become
/// spaces, runs of spaces one space, then trimmed and cut to `MAX_CATEGORY_NAME`.
pub fn clean_name(raw: &str) -> String {
    let spaced: String = raw.chars().map(|c| if c == '|' || c == '=' || c.is_control() { ' ' } else { c }).collect();
    let joined = spaced.split_whitespace().collect::<Vec<_>>().join(" ");
    joined.chars().take(MAX_CATEGORY_NAME).collect::<String>().trim().to_string()
}

/// The key of the library group of a category (names are unique ignoring case).
pub fn category_key(name: &str) -> String {
    format!("{CATEGORY_KEY}{}", name.to_lowercase())
}

/// Index of the category called `name` (ignoring case).
pub fn find_category(cats: &[Category], name: &str) -> Option<usize> {
    let name = clean_name(name).to_lowercase();
    cats.iter().position(|c| c.name.to_lowercase() == name)
}

/// Index of the category with this group key.
pub fn category_by_key(cats: &[Category], key: &str) -> Option<usize> {
    cats.iter().position(|c| category_key(&c.name) == key)
}

/// Does the category hold this value (ignoring case, as the playlist does)?
pub fn is_member(cat: &Category, value: &str) -> bool {
    cat.entries.iter().any(|e| e.eq_ignore_ascii_case(value))
}

/// The first category that holds the value: the one an entry is listed in.
pub fn category_of(cats: &[Category], value: &str) -> Option<usize> {
    cats.iter().position(|c| is_member(c, value))
}

/// Add a category; an empty name gives None, a name that exists (ignoring case) gives that
/// category's index and changes nothing.
pub fn new_category(cats: &mut Vec<Category>, raw: &str) -> Option<usize> {
    let name = clean_name(raw);
    if name.is_empty() {
        return None;
    }
    if let Some(i) = find_category(cats, &name) {
        return Some(i);
    }
    cats.push(Category { name, entries: Vec::new() });
    Some(cats.len() - 1)
}

/// Put a value into a category (once).
pub fn assign(cats: &mut [Category], index: usize, value: &str) {
    if let Some(c) = cats.get_mut(index) {
        if !is_member(c, value) {
            c.entries.push(value.to_string());
        }
    }
}

/// Take a value out of a category.
pub fn unassign(cats: &mut [Category], index: usize, value: &str) {
    if let Some(c) = cats.get_mut(index) {
        c.entries.retain(|e| !e.eq_ignore_ascii_case(value));
    }
}

/// Drag and drop: show `value` in category `target` (None: in no user category) and nowhere
/// else among the user categories it is listed in. Dropping it where it is shown already changes
/// nothing. True if something changed.
pub fn move_to_category(cats: &mut [Category], value: &str, target: Option<usize>) -> bool {
    if target.is_some_and(|t| t >= cats.len()) {
        return false;
    }
    let shown = category_of(cats, value);
    if shown == target {
        return false;
    }
    if let Some(k) = shown {
        unassign(cats, k, value);
    }
    if let Some(t) = target {
        assign(cats, t, value);
    }
    true
}

/// Rename a category. False (nothing changed) if the new name is empty or another category has it;
/// a change of case alone is fine.
pub fn rename_category(cats: &mut [Category], index: usize, raw: &str) -> bool {
    let name = clean_name(raw);
    if name.is_empty() || index >= cats.len() || find_category(cats, &name).is_some_and(|i| i != index) {
        return false;
    }
    cats[index].name = name;
    true
}

/// Delete a category; its entries (files, wallpapers) are not touched, they are only listed in
/// their automatic group again.
pub fn delete_category(cats: &mut Vec<Category>, index: usize) {
    if index < cats.len() {
        cats.remove(index);
    }
}

/// Most single files that are kept in `Settings::added_files`.
pub const MAX_ADDED_FILES: usize = 2000;

/// Add `path` to the list of added files unless it is there (case does not matter). Returns
/// whether it was new.
pub fn add_file(files: &mut Vec<String>, path: &str) -> bool {
    let path = path.trim();
    if path.is_empty() || files.len() >= MAX_ADDED_FILES || files.iter().any(|f| f.trim().eq_ignore_ascii_case(path)) {
        return false;
    }
    files.push(path.to_string());
    true
}

/// Take `path` off the list of added files. Returns whether it was there.
pub fn remove_file(files: &mut Vec<String>, path: &str) -> bool {
    let before = files.len();
    files.retain(|f| !f.trim().eq_ignore_ascii_case(path.trim()));
    files.len() != before
}

/// A file taken off the list: its value leaves every category.
pub fn drop_file(cats: &mut [Category], value: &str) {
    for c in cats {
        c.entries.retain(|v| !v.eq_ignore_ascii_case(value));
    }
}

/// A removed folder: its values leave every category.
pub fn drop_folder(cats: &mut [Category], folder: &str) {
    for c in cats {
        crate::library::drop_under(&mut c.entries, folder);
    }
}

/// `Name | value | value`, the part after `kategorie =`. Names without a usable character give
/// None; a value twice is kept once.
fn parse_category(v: &str) -> Option<Category> {
    let mut parts = v.split('|');
    let name = clean_name(parts.next()?);
    if name.is_empty() {
        return None;
    }
    let mut c = Category { name, entries: Vec::new() };
    for e in parts.map(str::trim).filter(|e| !e.is_empty()) {
        if !is_member(&c, e) {
            c.entries.push(e.to_string());
        }
    }
    Some(c)
}

/// A line of the same name twice (edited by hand) is one category.
fn merge_category(cats: &mut Vec<Category>, c: Category) {
    match find_category(cats, &c.name) {
        Some(i) => {
            for e in &c.entries {
                assign(cats, i, e);
            }
        }
        None => cats.push(c),
    }
}

pub fn format_category(c: &Category) -> String {
    let mut line = format!("kategorie = {}", clean_name(&c.name));
    for e in &c.entries {
        line.push_str(" | ");
        line.push_str(e);
    }
    line
}

/// `07:30` to minutes after midnight.
pub fn parse_time(t: &str) -> Option<u32> {
    let (h, m) = t.trim().split_once(':')?;
    let (h, m): (u32, u32) = (h.trim().parse().ok()?, m.trim().parse().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

pub fn format_time(m: u32) -> String {
    format!("{:02}:{:02}", m / 60 % 24, m % 60)
}

/// The wallpaper the schedule names for `minute` of the day (the last entry before it,
/// wrapping around midnight).
pub fn scheduled(schedule: &[(u32, String)], minute: u32) -> Option<&str> {
    let mut sorted: Vec<&(u32, String)> = schedule.iter().collect();
    sorted.sort_by_key(|e| e.0);
    sorted.iter().rev().find(|e| e.0 <= minute).or(sorted.last()).map(|e| e.1.as_str())
}

#[cfg(windows)]
pub fn dir() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("Windmill")
}

/// `$XDG_CONFIG_HOME/windmill`, else `~/.config/windmill`.
#[cfg(not(windows))]
pub fn dir() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(std::env::temp_dir);
    base.join("windmill")
}

pub fn path() -> PathBuf {
    // Tests can use their own file and leave the real settings alone.
    if let Some(p) = std::env::var_os("WINDMILL_INI") {
        return PathBuf::from(p);
    }
    dir().join("wallpaper.ini")
}

impl Settings {
    /// Load from `path`; missing or broken values fall back to the defaults.
    pub fn load(path: &Path) -> Self {
        let mut s = Self::default();
        let Ok(text) = std::fs::read_to_string(path) else { return s };
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else { continue };
            s.set(key.trim(), value.trim());
        }
        s.clamp();
        s
    }

    fn set(&mut self, key: &str, v: &str) {
        let flag = |v: &str| matches!(v.to_ascii_lowercase().as_str(), "1" | "ja" | "true" | "an" | "yes" | "on");
        match key {
            "hintergrund" => self.wallpaper = v.to_string(),
            "anpassung" => self.fit = if v.eq_ignore_ascii_case("einpassen") { 1 } else { 0 },
            "stil" => {
                if let Ok(n) = v.parse::<usize>() {
                    self.style = n.saturating_sub(1);
                }
            }
            "punkte" => self.points = v.parse().unwrap_or(self.points),
            "tempo" => self.speed = v.replace(',', ".").parse().unwrap_or(self.speed),
            "uhrzeigersinn" => self.clockwise = flag(v),
            "startlinie" => self.start = v.parse().unwrap_or(self.start),
            "seed" => self.seed = v.parse().unwrap_or(self.seed),
            "spur" => self.trail = v.replace(',', ".").parse().unwrap_or(self.trail),
            "leuchtkraft" => self.glow = v.replace(',', ".").parse::<f32>().map(|p| p / 100.0).unwrap_or(self.glow),
            "bildrate" => self.fps = v.parse().unwrap_or(self.fps),
            "pause_wenn_verdeckt" => self.pause_when_covered = flag(v),
            "neue_punkte_minuten" => self.reseed_minutes = v.parse().unwrap_or(self.reseed_minutes),
            "stilwechsel_minuten" => self.style_minutes = v.parse().unwrap_or(self.style_minutes),
            "fortschritt" => self.progress = flag(v),
            "fortschritt_ab" => self.progress_from_boot = v.eq_ignore_ascii_case("systemstart"),
            "monitore" => {
                self.monitor_mode = match v.to_ascii_lowercase().as_str() {
                    "einzeln" => 1,
                    "spannen" => 2,
                    _ => 0,
                }
            }
            "playlist" => self.playlist = list(v),
            "favoriten" => self.favorites = list(v),
            "playlist_minuten" => self.playlist_minutes = v.parse().unwrap_or(self.playlist_minutes),
            "playlist_zufall" => self.shuffle = flag(v),
            "zeitplan" => {
                self.schedule = list(v)
                    .iter()
                    .filter_map(|e| {
                        let (t, w) = e.split_once(' ')?;
                        Some((parse_time(t)?, w.trim().to_string()))
                    })
                    .collect()
            }
            "ueberblenden" => self.fade = v.replace(',', ".").parse().unwrap_or(self.fade),
            "ordner" => self.folders = list(v),
            "eigene_dateien" => self.added_files = list(v),
            "zugeklappt" => self.collapsed = list(v),
            "kategorie" => {
                if let Some(c) = parse_category(v) {
                    merge_category(&mut self.categories, c);
                }
            }
            "ton" => self.sound = flag(v),
            "lautstaerke" => self.volume = v.parse().unwrap_or(self.volume),
            "klang" => self.instrument = v.parse().unwrap_or(self.instrument),
            "ton_nur_freier_desktop" => self.sound_only_free = flag(v),
            "ton_nur_desktop_im_vordergrund" => self.sound_only_focus = flag(v),
            "ton_aus_wenn_andere_ton" => self.sound_yield = flag(v),
            "akku" => {
                self.battery = match v.to_ascii_lowercase().as_str() {
                    "normal" => 0,
                    "pause" => 2,
                    _ => 1,
                }
            }
            "pause_fernzugriff" => self.pause_remote = flag(v),
            "pause_programme" => self.pause_programs = v.split([';', ',']).map(str::trim).filter(|x| !x.is_empty()).map(String::from).collect(),
            "standbild_windows" => self.static_native = flag(v),
            "tastenkuerzel" => self.hotkeys = flag(v),
            "sprache" => {
                self.language = match v.to_ascii_lowercase().as_str() {
                    "de" | "deutsch" => 1,
                    "en" | "english" | "englisch" => 2,
                    _ => 0,
                }
            }
            "design" => self.design = match v.to_ascii_lowercase().as_str() { "hell" => 1, "dunkel" => 2, _ => 0 },
            "updates" => self.update_check = flag(v),
            "updates_installieren" => self.update_auto = flag(v),
            "updates_versucht" => self.update_tried = v.trim().to_string(),
            "updates_geprueft" => self.update_checked = v.parse().unwrap_or(0),
            "updates_vorschau" => self.update_previews = flag(v),
            "updates_hinweis" => self.update_hint_shown = flag(v),
            "updates_gemeldet" => self.update_notified = v.trim().to_string(),
            "maus" => self.mouse = flag(v),
            "breitengrad" => self.latitude = v.replace(',', ".").parse().ok(),
            "laengengrad" => self.longitude = v.replace(',', ".").parse().ok(),
            "parkour_tempo" => {
                self.parkour_speed = match v.to_ascii_lowercase().as_str() {
                    "langsam" => 0,
                    "schnell" => 2,
                    _ => 1,
                }
            }
            "parkour_thema" => {
                self.parkour_theme = match v.to_ascii_lowercase().as_str() {
                    "daemmerung" | "dämmerung" => 1,
                    "nacht" => 2,
                    "sonnenaufgang" => 3,
                    _ => 0,
                }
            }
            "parkour_seed" => self.parkour_seed = v.trim().parse().ok(),
            k if k.starts_with("hintergrund_") => {
                if let Ok(n) = k["hintergrund_".len()..].parse::<usize>() {
                    if (2..=16).contains(&n) {
                        if self.monitor_wallpapers.len() < n - 1 {
                            self.monitor_wallpapers.resize(n - 1, crate::library::WINDMILL.to_string());
                        }
                        self.monitor_wallpapers[n - 2] = v.to_string();
                    }
                }
            }
            _ => {}
        }
    }

    pub fn clamp(&mut self) {
        if self.wallpaper.trim().is_empty() {
            self.wallpaper = crate::library::WINDMILL.to_string();
        }
        self.fit = self.fit.min(1);
        self.style = self.style.min(STYLES.len() - 1);
        self.points = self.points.clamp(MIN_POINTS, MAX_POINTS.min(200));
        self.speed = if self.speed.is_finite() { self.speed.clamp(0.5, 180.0) } else { 20.0 };
        self.start = self.start.min(2);
        self.trail = if self.trail.is_finite() { self.trail.clamp(0.0, 5.0) } else { 1.5 };
        self.glow = if self.glow.is_finite() { self.glow.clamp(0.0, 1.5) } else { 1.0 };
        if self.fps != 0 {
            self.fps = self.fps.clamp(10, 240);
        }
        self.reseed_minutes = self.reseed_minutes.min(24 * 60);
        self.style_minutes = self.style_minutes.min(24 * 60);
        self.monitor_mode = self.monitor_mode.min(2);
        self.playlist_minutes = self.playlist_minutes.min(24 * 60);
        self.fade = if self.fade.is_finite() { self.fade.clamp(0.0, 10.0) } else { 1.0 };
        self.volume = self.volume.min(100);
        self.instrument = self.instrument.min(3);
        self.battery = self.battery.min(2);
        self.language = self.language.min(2);
        self.design = self.design.min(2);
        self.latitude = self.latitude.filter(|v| v.is_finite() && v.abs() <= 90.0);
        self.longitude = self.longitude.filter(|v| v.is_finite() && v.abs() <= 180.0);
        self.parkour_speed = self.parkour_speed.min(2);
        self.parkour_theme = self.parkour_theme.min(3);
        // Added files: no empty entries, each file once, and a sane maximum.
        let mut seen = std::collections::HashSet::new();
        self.added_files.retain(|f| !f.trim().is_empty() && seen.insert(f.trim().to_lowercase()));
        self.added_files.truncate(MAX_ADDED_FILES);
    }

    /// The wallpaper setting of monitor `index` (0-based) in "each its own" mode.
    pub fn wallpaper_for(&self, index: usize) -> &str {
        if index == 0 {
            &self.wallpaper
        } else {
            self.monitor_wallpapers.get(index - 1).map_or(self.wallpaper.as_str(), String::as_str)
        }
    }

    pub fn set_wallpaper_for(&mut self, index: usize, value: &str) {
        if index == 0 {
            self.wallpaper = value.to_string();
        } else {
            if self.monitor_wallpapers.len() < index {
                let first = self.wallpaper.clone();
                self.monitor_wallpapers.resize(index, first);
            }
            self.monitor_wallpapers[index - 1] = value.to_string();
        }
    }

    pub fn to_text(&self) -> String {
        let mut t = String::new();
        let yes = |b: bool| if b { "ja" } else { "nein" };
        let _ = writeln!(t, "# Windmühle als Hintergrundbild. Wird beim Beenden und bei jeder Änderung");
        let _ = writeln!(t, "# im Menü neu geschrieben. Änderungen von Hand gelten nach einem Neustart.");
        let _ = writeln!(t, "#");
        let _ = writeln!(t, "# windmuehle, keiner (kein Hintergrund: der eigene von Windows bleibt) oder der Pfad eines Videos, Bilds oder GIFs");
        let _ = writeln!(t, "hintergrund = {}", self.wallpaper);
        let _ = writeln!(t, "# fuellen (ganzer Bildschirm, Ränder abgeschnitten) oder einpassen (ganzes Bild)");
        let _ = writeln!(t, "anpassung = {}", if self.fit == 1 { "einpassen" } else { "fuellen" });
        let _ = writeln!(t, "#");
        let _ = writeln!(t, "# Windmühle:");
        let _ = writeln!(t, "# stil 1-{}: {}", STYLES.len(), STYLES.iter().map(|s| s.name).collect::<Vec<_>>().join(", "));
        let _ = writeln!(t, "stil = {}", self.style + 1);
        let _ = writeln!(t, "punkte = {}", self.points);
        let _ = writeln!(t, "# Grad pro Sekunde");
        let _ = writeln!(t, "tempo = {}", self.speed);
        let _ = writeln!(t, "uhrzeigersinn = {}", yes(self.clockwise));
        let _ = writeln!(t, "# 0 ausgewogen (Beweis), 1 zufällig, 2 Hüllenkante");
        let _ = writeln!(t, "startlinie = {}", self.start);
        let _ = writeln!(t, "seed = {}", self.seed);
        let _ = writeln!(t, "# Sekunden");
        let _ = writeln!(t, "spur = {}", self.trail);
        let _ = writeln!(t, "# Prozent, 0-150");
        let _ = writeln!(t, "leuchtkraft = {}", (self.glow * 100.0).round());
        let _ = writeln!(t, "# Bilder pro Sekunde, 0 = Bildwiederholrate des Monitors");
        let _ = writeln!(t, "bildrate = {}", self.fps);
        let _ = writeln!(t, "pause_wenn_verdeckt = {}", yes(self.pause_when_covered));
        let _ = writeln!(t, "# 0 = nie");
        let _ = writeln!(t, "neue_punkte_minuten = {}", self.reseed_minutes);
        let _ = writeln!(t, "stilwechsel_minuten = {}", self.style_minutes);
        let _ = writeln!(t, "# Fortschritt: Punkte wachsen mit jedem Treffer (ca. 40 min), dann lila, grün, rot");
        let _ = writeln!(t, "fortschritt = {}", yes(self.progress));
        let _ = writeln!(t, "# start = ab Start der Windmühle, systemstart = ab Windows-Start");
        let _ = writeln!(t, "fortschritt_ab = {}", if self.progress_from_boot { "systemstart" } else { "start" });
        let _ = writeln!(t, "#");
        let _ = writeln!(t, "# Monitore: gleich (überall dasselbe), einzeln (hintergrund_2, _3, ...), spannen (ein Bild über alle)");
        let _ = writeln!(t, "monitore = {}", ["gleich", "einzeln", "spannen"][self.monitor_mode as usize]);
        for (i, w) in self.monitor_wallpapers.iter().enumerate() {
            let _ = writeln!(t, "hintergrund_{} = {w}", i + 2);
        }
        let _ = writeln!(t, "# Wechselt alle playlist_minuten durch die Liste (Einträge mit | getrennt, 0 = aus)");
        let _ = writeln!(t, "playlist = {}", self.playlist.join(" | "));
        let _ = writeln!(t, "favoriten = {}", self.favorites.join(" | "));
        let _ = writeln!(t, "playlist_minuten = {}", self.playlist_minutes);
        let _ = writeln!(t, "playlist_zufall = {}", yes(self.shuffle));
        let _ = writeln!(t, "# Zeitplan: ab Uhrzeit dieser Hintergrund, z. B. 07:00 windmuehle | 20:00 D:\\nacht.mp4");
        let _ = writeln!(t, "zeitplan = {}", self.schedule.iter().map(|(m, w)| format!("{} {w}", format_time(*m))).collect::<Vec<_>>().join(" | "));
        let _ = writeln!(t, "# Überblenden beim Wechsel, Sekunden (0 = hart)");
        let _ = writeln!(t, "ueberblenden = {}", self.fade);
        let _ = writeln!(t, "# Weitere Ordner mit Videos und Bildern (mit | getrennt)");
        let _ = writeln!(t, "ordner = {}", self.folders.join(" | "));
        let _ = writeln!(t, "# Einzeln hinzugefügte Dateien, die in der Bilderliste bleiben (mit | getrennt; die Dateien selbst bleiben unberührt)");
        let _ = writeln!(t, "eigene_dateien = {}", self.added_files.join(" | "));
        let _ = writeln!(t, "# Zugeklappte Gruppen der Bilderliste (mit | getrennt)");
        let _ = writeln!(t, "zugeklappt = {}", self.collapsed.join(" | "));
        let _ = writeln!(t, "# Eigene Kategorien der Bilderliste, eine Zeile je Kategorie: kategorie = Name | Eintrag | Eintrag");
        for c in &self.categories {
            let _ = writeln!(t, "{}", format_category(c));
        }
        let _ = writeln!(t, "#");
        let _ = writeln!(t, "# Ton (Videos mit Tonspur, Töne der Windmühle)");
        let _ = writeln!(t, "ton = {}", yes(self.sound));
        let _ = writeln!(t, "lautstaerke = {}", self.volume);
        let _ = writeln!(t, "# Klang der Windmühle: 0 Zupfen, 1 Glocke, 2 Marimba, 3 Klick");
        let _ = writeln!(t, "klang = {}", self.instrument);
        let _ = writeln!(t, "ton_nur_freier_desktop = {}", yes(self.sound_only_free));
        let _ = writeln!(t, "ton_nur_desktop_im_vordergrund = {}", yes(self.sound_only_focus));
        let _ = writeln!(t, "ton_aus_wenn_andere_ton = {}", yes(self.sound_yield));
        let _ = writeln!(t, "#");
        let _ = writeln!(t, "# Sparen: akku = normal, sparen (halbe Bildrate) oder pause");
        let _ = writeln!(t, "akku = {}", ["normal", "sparen", "pause"][self.battery as usize]);
        let _ = writeln!(t, "pause_fernzugriff = {}", yes(self.pause_remote));
        let _ = writeln!(t, "# Pausieren, solange eines dieser Programme läuft (mit ; getrennt), z. B. game.exe; obs64.exe");
        let _ = writeln!(t, "pause_programme = {}", self.pause_programs.join("; "));
        let _ = writeln!(t, "# Standbilder als normales Windows-Hintergrundbild (zeichnet dann gar nicht)");
        let _ = writeln!(t, "standbild_windows = {}", yes(self.static_native));
        let _ = writeln!(t, "#");
        let _ = writeln!(t, "# Strg+Alt+P Pause, Strg+Alt+N nächster Hintergrund, Strg+Alt+M Ton");
        let _ = writeln!(t, "tastenkuerzel = {}", yes(self.hotkeys));
        let _ = writeln!(t, "# auto, de oder en");
        let _ = writeln!(t, "sprache = {}", ["auto", "de", "en"][self.language as usize]);
        let _ = writeln!(t, "design = {}", ["system", "hell", "dunkel"][self.design as usize]);
        let _ = writeln!(t, "# Einmal am Tag auf GitHub nach einer neuen Version sehen");
        let _ = writeln!(t, "updates = {}", yes(self.update_check));
        let _ = writeln!(t, "updates_installieren = {}", yes(self.update_auto));
        let _ = writeln!(t, "updates_versucht = {}", self.update_tried);
        let _ = writeln!(t, "updates_geprueft = {}", self.update_checked);
        let _ = writeln!(t, "# Auch Vorschauversionen (z. B. 1.2.0-preview.7) anbieten");
        let _ = writeln!(t, "updates_vorschau = {}", yes(self.update_previews));
        let _ = writeln!(t, "# Hinweis, dass die Update-Suche aus ist, schon einmal gezeigt");
        let _ = writeln!(t, "updates_hinweis = {}", yes(self.update_hint_shown));
        let _ = writeln!(t, "# Version, deren Hinweis \"Neue Version\" schon gezeigt wurde");
        let _ = writeln!(t, "updates_gemeldet = {}", self.update_notified);
        let _ = writeln!(t, "# Simulationen reagieren auf die Maus");
        let _ = writeln!(t, "maus = {}", yes(self.mouse));
        let _ = writeln!(t, "# Ort für den Himmel (leer = aus der Zeitzone geschätzt)");
        let _ = writeln!(t, "breitengrad = {}", self.latitude.map_or(String::new(), |v| v.to_string()));
        let _ = writeln!(t, "laengengrad = {}", self.longitude.map_or(String::new(), |v| v.to_string()));
        let _ = writeln!(t, "# Parkour-Läufer: parkour_tempo = langsam, normal oder schnell");
        let _ = writeln!(t, "parkour_tempo = {}", ["langsam", "normal", "schnell"][self.parkour_speed as usize]);
        let _ = writeln!(t, "# parkour_thema = automatisch, daemmerung, nacht oder sonnenaufgang");
        let _ = writeln!(t, "parkour_thema = {}", ["automatisch", "daemmerung", "nacht", "sonnenaufgang"][self.parkour_theme as usize]);
        let _ = writeln!(t, "# parkour_seed: Zahl für immer dieselbe Strecke, leer = bei jedem Start neu");
        let _ = writeln!(t, "parkour_seed = {}", self.parkour_seed.map_or(String::new(), |v| v.to_string()));
        t
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        // Write a temp file next to the target and rename it over: readers never see
        // partial content and a crash cannot leave a truncated file.
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(".tmp");
        let tmp = std::path::PathBuf::from(tmp);
        std::fs::write(&tmp, self.to_text())?;
        std::fs::rename(&tmp, path).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            e
        })
    }
}

/// Modification stamp of the settings file (None if missing), to notice changes by others.
pub fn stamp(path: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let s = Settings {
            wallpaper: r"Q:\Videos\Wald im Schnee.mp4".into(),
            fit: 1,
            style: 6,
            points: 48,
            speed: 12.5,
            clockwise: false,
            start: 2,
            seed: 123456789,
            trail: 2.25,
            glow: 0.75,
            fps: 0,
            pause_when_covered: false,
            reseed_minutes: 5,
            style_minutes: 60,
            progress: false,
            progress_from_boot: true,
            monitor_mode: 1,
            monitor_wallpapers: vec!["leben".into(), r"D:\Bilder\a b.png".into()],
            playlist: vec!["windmuehle".into(), r"C:\x\y.mp4".into()],
            favorites: vec![r"C:\x\y.mp4".into()],
            playlist_minutes: 15,
            shuffle: true,
            schedule: vec![(7 * 60, "windmuehle".into()), (20 * 60 + 30, r"D:\nacht.mp4".into())],
            fade: 2.5,
            folders: vec![r"D:\Wallpaper".into()],
            added_files: vec![r"D:\Bilder\a b.png".into(), r"E:\Clips\x.mp4".into()],
            collapsed: vec!["shader".into(), r"ordner:d:\wallpaper".into()],
            categories: vec![
                Category { name: "Abend ruhig".into(), entries: vec!["windmuehle".into(), r"D:\Bilder\a b.png".into()] },
                Category { name: "Leer".into(), entries: Vec::new() },
            ],
            sound: true,
            volume: 35,
            instrument: 1,
            sound_only_free: true,
            sound_only_focus: true,
            sound_yield: false,
            battery: 2,
            pause_remote: false,
            pause_programs: vec!["game.exe".into(), "obs64.exe".into()],
            static_native: true,
            hotkeys: false,
            language: 2,
            design: 2,
            update_check: true,
            update_auto: false,
            update_tried: "1.4.0".into(),
            update_checked: 1_700_000_000,
            update_previews: true,
            update_hint_shown: true,
            update_notified: "1.3.0".into(),
            mouse: false,
            latitude: Some(52.5),
            longitude: Some(13.4),
            parkour_speed: 2,
            parkour_theme: 3,
            parkour_seed: Some(4242),
        };
        let dir = std::env::temp_dir().join(format!("windmill-settings-test-{}", std::process::id()));
        let path = dir.join("wallpaper.ini");
        s.save(&path).unwrap();
        let back = Settings::load(&path);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(back, s);
    }

    #[test]
    fn no_wallpaper_survives_load_save_and_clamp() {
        let none = crate::library::NONE;
        let s = Settings {
            wallpaper: none.into(),
            monitor_mode: 1,
            monitor_wallpapers: vec![none.into(), "leben".into()],
            playlist: vec!["windmuehle".into(), none.into()],
            favorites: vec![none.into()],
            playlist_minutes: 10,
            schedule: vec![(7 * 60, "windmuehle".into()), (23 * 60, none.into())],
            ..Settings::default()
        };
        let text = s.to_text();
        assert!(text.contains("hintergrund = keiner\n") && text.contains("hintergrund_2 = keiner\n") && text.contains("hintergrund_3 = leben\n"));
        let dir = std::env::temp_dir().join(format!("windmill-settings-none-{}", std::process::id()));
        let path = dir.join("wallpaper.ini");
        s.save(&path).unwrap();
        let back = Settings::load(&path);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(back, s);
        // Lookups and the schedule hand it out like any other value.
        assert_eq!((back.wallpaper_for(0), back.wallpaper_for(1), back.wallpaper_for(2)), (none, none, "leben"));
        assert_eq!(scheduled(&back.schedule, 23 * 60 + 30), Some(none));
        assert_eq!(scheduled(&back.schedule, 3 * 60), Some(none), "after midnight the last entry of the day before still holds");
        // Clamping neither drops nor replaces it; an empty value still becomes the windmill.
        let mut c = back.clone();
        c.clamp();
        assert_eq!(c, back);
        let mut empty = Settings { wallpaper: "  ".into(), ..Settings::default() };
        empty.clamp();
        assert_eq!(empty.wallpaper, crate::library::WINDMILL);
        // By hand, in any case, with blanks: kept as written (the engines compare without case).
        let mut by_hand = Settings::default();
        by_hand.set("hintergrund", "KEINER");
        assert!(crate::library::is_none(&by_hand.wallpaper));
    }

    #[test]
    fn parkour_options_parse_and_clamp() {
        let mut s = Settings::default();
        assert_eq!((s.parkour_speed, s.parkour_theme, s.parkour_seed), (1, 0, None));
        s.set("parkour_tempo", "Schnell");
        s.set("parkour_thema", "Nacht");
        s.set("parkour_seed", " 77 ");
        assert_eq!((s.parkour_speed, s.parkour_theme, s.parkour_seed), (2, 2, Some(77)));
        s.set("parkour_tempo", "langsam");
        s.set("parkour_thema", "sonnenaufgang");
        s.set("parkour_seed", "zufall");
        assert_eq!((s.parkour_speed, s.parkour_theme, s.parkour_seed), (0, 3, None));
        s.parkour_speed = 9;
        s.parkour_theme = 9;
        s.clamp();
        assert_eq!((s.parkour_speed, s.parkour_theme), (2, 3));
        let text = Settings { parkour_seed: Some(5), ..Settings::default() }.to_text();
        assert!(text.contains("parkour_tempo = normal\n") && text.contains("parkour_thema = automatisch\n") && text.contains("parkour_seed = 5\n"));
    }

    #[test]
    fn category_names_are_made_safe() {
        assert_eq!(clean_name("  Abend | ruhig = 1\t "), "Abend ruhig 1");
        assert_eq!(clean_name("|=|"), "");
        assert_eq!(clean_name(&"x".repeat(100)).chars().count(), MAX_CATEGORY_NAME);
    }

    #[test]
    fn categories_round_trip_through_text() {
        let s = Settings {
            categories: vec![
                Category { name: "Ruhig".into(), entries: vec!["windmuehle".into(), r"D:\a b.mp4".into()] },
                Category { name: "Leer".into(), entries: Vec::new() },
            ],
            ..Settings::default()
        };
        let text = s.to_text();
        assert!(text.contains("kategorie = Ruhig | windmuehle | D:\\a b.mp4\n"));
        let dir = std::env::temp_dir().join(format!("windmill-cats-test-{}", std::process::id()));
        let path = dir.join("wallpaper.ini");
        s.save(&path).unwrap();
        let back = Settings::load(&path);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(back.categories, s.categories);
    }

    #[test]
    fn hand_edited_category_lines_are_tolerated() {
        let mut s = Settings::default();
        s.set("kategorie", "A | x | X | y");
        s.set("kategorie", "a | z");
        s.set("kategorie", " | q");
        s.set("kategorie", "B");
        assert_eq!(s.categories.len(), 2);
        assert_eq!(s.categories[0].entries, ["x", "y", "z"]);
        assert_eq!(s.categories[1], Category { name: "B".into(), entries: vec![] });
    }

    #[test]
    fn moving_entries_between_categories() {
        let mut c = vec![
            Category { name: "A".into(), entries: vec!["x".into()] },
            Category { name: "B".into(), entries: vec![] },
        ];
        assert!(!move_to_category(&mut c, "X", Some(0)));
        assert!(move_to_category(&mut c, "X", Some(1)));
        assert!(c[0].entries.is_empty());
        assert_eq!(c[1].entries, ["X"]);
        assert!(move_to_category(&mut c, "y", Some(0)));
        assert_eq!(category_of(&c, "y"), Some(0));
        assert!(move_to_category(&mut c, "y", None));
        assert_eq!(category_of(&c, "y"), None);
        assert!(!move_to_category(&mut c, "y", None));
        assert!(!move_to_category(&mut c, "y", Some(5)));
        // Listed in two: shown in the first; a drop on the second leaves it there only.
        c[0].entries.push("z".into());
        c[1].entries.push("z".into());
        assert!(move_to_category(&mut c, "z", Some(1)));
        assert_eq!(c[0].entries.len(), 0);
        assert_eq!(category_of(&c, "z"), Some(1));
    }

    #[test]
    fn category_edits() {
        let mut c = Vec::new();
        let a = new_category(&mut c, " Abend ").unwrap();
        assert_eq!(new_category(&mut c, "ABEND"), Some(a));
        assert_eq!(new_category(&mut c, "|"), None);
        let b = new_category(&mut c, "Tag").unwrap();
        assign(&mut c, a, "x");
        assign(&mut c, a, "X");
        assign(&mut c, b, "x");
        assert_eq!(c[a].entries, ["x"]);
        assert_eq!(category_of(&c, "X"), Some(a));
        unassign(&mut c, a, "x");
        assert_eq!(category_of(&c, "x"), Some(b));
        assert!(!rename_category(&mut c, a, "tag"));
        assert!(!rename_category(&mut c, a, " "));
        assert!(rename_category(&mut c, a, "ABEND"));
        assert!(rename_category(&mut c, a, "Nacht"));
        assert_eq!(category_by_key(&c, &category_key("nacht")), Some(a));
        delete_category(&mut c, a);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].name, "Tag");
        drop_folder(&mut c, "D:\\F");
        assign(&mut c, 0, "D:\\F\\v.mp4");
        assign(&mut c, 0, "D:\\Fx\\v.mp4");
        drop_folder(&mut c, "D:\\F");
        assert_eq!(c[0].entries, ["x", "D:\\Fx\\v.mp4"]);
    }

    #[test]
    fn added_files_are_kept_once_and_taken_off_again() {
        let mut files = Vec::new();
        assert!(add_file(&mut files, r" D:\Bilder\a.png "));
        assert!(!add_file(&mut files, r"d:\bilder\A.PNG"));
        assert!(!add_file(&mut files, "  "));
        assert!(add_file(&mut files, r"E:\x.mp4"));
        assert_eq!(files, [r"D:\Bilder\a.png", r"E:\x.mp4"]);
        assert!(remove_file(&mut files, r"d:\bilder\a.png"));
        assert!(!remove_file(&mut files, r"d:\bilder\a.png"));
        assert_eq!(files, [r"E:\x.mp4"]);

        let mut c = vec![Category { name: "K".into(), entries: vec![r"E:\X.mp4".into(), "windmuehle".into()] }];
        drop_file(&mut c, r"E:\x.mp4");
        assert_eq!(c[0].entries, ["windmuehle"]);
    }

    #[test]
    fn added_files_round_trip_and_are_cleaned_when_loaded() {
        let s = Settings { added_files: vec![r"D:\a b.png".into(), r"E:\Clips\x.mp4".into()], ..Settings::default() };
        let text = s.to_text();
        assert!(text.contains("eigene_dateien = D:\\a b.png | E:\\Clips\\x.mp4\n"));
        let mut back = Settings::default();
        for line in text.lines().filter(|l| l.starts_with("eigene_dateien")) {
            back.set("eigene_dateien", line.split_once('=').unwrap().1.trim());
        }
        assert_eq!(back.added_files, s.added_files);
        // Hand-edited: doubles (any case) and empty entries go, order stays.
        back.set("eigene_dateien", r"D:\a.png | | d:\A.PNG | E:\b.png");
        back.clamp();
        assert_eq!(back.added_files, [r"D:\a.png", r"E:\b.png"]);
    }

    #[test]
    fn design_values_and_fallback() {
        let mut s = Settings::default();
        assert_eq!(s.design, 0);
        for (value, expected) in [("system", 0), ("hell", 1), ("DUNKEL", 2), ("invalid", 0)] {
            s.set("design", value);
            assert_eq!(s.design, expected);
        }
    }

    #[test]
    fn broken_values_fall_back() {
        let dir = std::env::temp_dir().join(format!("windmill-settings-bad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("wallpaper.ini");
        std::fs::write(&path, "stil = 99\npunkte = 1\ntempo = abc\nleuchtkraft = 900\nunbekannt = 3\n").unwrap();
        let s = Settings::load(&path);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(s.style, STYLES.len() - 1);
        assert_eq!(s.points, MIN_POINTS);
        assert_eq!(s.speed, Settings::default().speed);
        assert_eq!(s.glow, 1.5);
    }

    #[test]
    fn schedule_picks_the_last_entry_before_now() {
        let s = vec![(7 * 60, "tag".to_string()), (20 * 60, "nacht".to_string())];
        assert_eq!(scheduled(&s, 12 * 60), Some("tag"));
        assert_eq!(scheduled(&s, 21 * 60), Some("nacht"));
        assert_eq!(scheduled(&s, 3 * 60), Some("nacht"));
        assert_eq!(parse_time("7:05"), Some(425));
        assert_eq!(parse_time("24:00"), None);
    }

    #[test]
    fn save_is_atomic_and_leaves_no_temp_file() {
        let dir = std::env::temp_dir().join(format!("wm-save-test-{}", std::process::id()));
        let path = dir.join("wallpaper.ini");
        let s = Settings::default();
        s.save(&path).unwrap();
        s.save(&path).unwrap(); // overwrite existing
        assert_eq!(std::fs::read_to_string(&path).unwrap(), s.to_text());
        assert!(!dir.join("wallpaper.ini.tmp").exists());
        assert!(stamp(&path).is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
