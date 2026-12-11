//! What the window shows and does: the port of the Windows `launcher.rs` (same layout, texts
//! and behaviour). No X11 in here; the window loop feeds [`Launcher::handle`] and carries out
//! what [`Launcher::pick`] and [`Launcher::want_thumbs`] ask for.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windmill_core::STYLES;

use super::canvas::Rect;
use super::grid;
use super::preview::Preview;
use super::ui::{Event, Input, Kind, MenuItem, Modal, Ui};
use crate::i18n::tr;
use crate::library::{self, Entry, Kind as Media};
use crate::linux::{control, install, thumbs};
use crate::settings::{self, *};

const VERSION: &str = env!("CARGO_PKG_VERSION");

const ID_NONE: u32 = 0;
const ID_START: u32 = 1;
const ID_STOP: u32 = 10;
const ID_DEFAULTS: u32 = 11;
const ID_UNINSTALL: u32 = 12;
const ID_FIELD: u32 = 100;
const ID_LIST: u32 = 300;
const ID_TAB: u32 = 302;
const ID_ADD_FILE: u32 = 303;
const ID_ADD_FOLDER: u32 = 304;
const ID_MODE_ONE: u32 = 305;
const ID_MODE_PLAYLIST: u32 = 306;
const ID_SOUND: u32 = 310;
const ID_SCHEDULE: u32 = 312;
const ID_AUTOSTART: u32 = 313;
const ID_LANGUAGE: u32 = 314;
const ID_CAT: u32 = 315;
const ID_DESIGN: u32 = 316;
const ID_SEARCH: u32 = 317;
const ID_FILTER: u32 = 318;
const ID_PREVIEW: u32 = 319;
const ID_OTHER: u32 = 320;
const ID_FAVORITE: u32 = 321;
const ID_MOVE_UP: u32 = 322;
const ID_MOVE_DOWN: u32 = 323;
const ID_MONITOR_MAP: u32 = 324;
const ID_PAGE_DEFAULTS: u32 = 325;
const ID_FOLDERS: u32 = 326;
const ID_REMOVE_FOLDER: u32 = 327;
const ID_UPDATE_NOW: u32 = 328;
const ID_TARGET: u32 = 330; // 330 all, 331.. monitors, then spanned

// The context menu of the list (categories), as on Windows.
const ID_CAT_NEW: u32 = 6000;
const ID_CAT_REMOVE: u32 = 6001;
const ID_CAT_PLAY: u32 = 6002;
const ID_CAT_RENAME: u32 = 6003;
const ID_CAT_DELETE: u32 = 6004;
// Lines which open a further menu.
const ID_CAT_ADD_MENU: u32 = 6005;
const ID_CAT_RENAME_MENU: u32 = 6006;
const ID_CAT_DELETE_MENU: u32 = 6007;
/// "Remove from list" on a picture: a file added by hand, or the folder a picture comes from.
const ID_FILE_REMOVE: u32 = 6008;
const ID_FOLDER_REMOVE: u32 = 6009;
const ID_CAT_TOGGLE: u32 = 6100; // + category index
const ID_CAT_RENAME_AT: u32 = 6400; // + category index
const ID_CAT_DELETE_AT: u32 = 6700; // + category index
const MAX_CATEGORIES: usize = 250;

const TAG_NOTE: u32 = 0;
const TAG_PAGE_DEFAULTS: u32 = 1;
const TAG_DEFAULTS: u32 = 2;
const TAG_UNINSTALL: u32 = 3;
const TAG_REMOVED: u32 = 5;
const TAG_MONITORS: u32 = 6;
const TAG_PREVIEW: u32 = 7;
const TAG_CAT_NAME: u32 = 8;
const TAG_CAT_DELETE: u32 = 9;

// Layout in 96-dpi pixels, as on Windows.
pub const WIDTH: i32 = 920;
pub const HEIGHT: i32 = 640;
const LIST_X: i32 = 20;
const LIST_Y: i32 = 210;
const LIST_W: i32 = 470;
const LIST_H: i32 = 332;
const TAB_X: i32 = 508;
const TAB_Y: i32 = 84;
const TAB_W: i32 = WIDTH - 20 - TAB_X;
const TAB_H: i32 = 462;
const PAGE_X: i32 = TAB_X + 14;
const PAGE_Y: i32 = TAB_Y + 38;
const ROW_H: i32 = 30;
const LABEL_W: i32 = 150;

// ---- the windmill's fields ----------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Field {
    Style,
    Points,
    Speed,
    Direction,
    Start,
    Trail,
    Glow,
    Fps,
    Reseed,
    StyleCycle,
    ProgressFrom,
}

const FIELDS: [Field; 11] =
    [Field::Style, Field::Points, Field::Speed, Field::Direction, Field::Start, Field::Trail, Field::Glow, Field::Fps, Field::Reseed, Field::StyleCycle, Field::ProgressFrom];

impl Field {
    fn label(self) -> &'static str {
        match self {
            Field::Style => tr("Stil", "Style"),
            Field::Points => tr("Punkte", "Points"),
            Field::Speed => tr("Tempo", "Speed"),
            Field::Direction => tr("Richtung", "Direction"),
            Field::Start => tr("Startlinie", "Start line"),
            Field::Trail => tr("Spur", "Trail"),
            Field::Glow => tr("Leuchtkraft", "Glow"),
            Field::Fps => tr("Bildrate", "Frame rate"),
            Field::Reseed => tr("Neue Punkte", "New points"),
            Field::StyleCycle => tr("Stilwechsel", "Style change"),
            Field::ProgressFrom => tr("Fortschritt ab", "Progress from"),
        }
    }

    fn get(self, s: &Settings) -> f64 {
        match self {
            Field::Style => s.style as f64,
            Field::Points => s.points as f64,
            Field::Speed => s.speed,
            Field::Direction => s.clockwise as u8 as f64,
            Field::Start => s.start as f64,
            Field::Trail => s.trail,
            Field::Glow => s.glow as f64,
            Field::Fps => s.fps as f64,
            Field::Reseed => s.reseed_minutes as f64,
            Field::StyleCycle => s.style_minutes as f64,
            Field::ProgressFrom => s.progress_from_boot as u8 as f64,
        }
    }

    fn set(self, s: &mut Settings, v: f64) {
        match self {
            Field::Style => s.style = v as usize,
            Field::Points => s.points = v as usize,
            Field::Speed => s.speed = v,
            Field::Direction => s.clockwise = v != 0.0,
            Field::Start => s.start = v as u32,
            Field::Trail => s.trail = v,
            Field::Glow => s.glow = v as f32,
            Field::Fps => s.fps = v as u32,
            Field::Reseed => s.reseed_minutes = v as u32,
            Field::StyleCycle => s.style_minutes = v as u32,
            Field::ProgressFrom => s.progress_from_boot = v != 0.0,
        }
    }

    fn text(self, v: f64, refresh: u32) -> String {
        match self {
            Field::Style => {
                let st = &STYLES[(v as usize).min(STYLES.len() - 1)];
                if st.experimental {
                    format!("{} ({})", st.name, tr("experimentell", "experimental"))
                } else {
                    st.name.to_string()
                }
            }
            Field::Points => format!("{v:.0}"),
            Field::Speed => format!("{} °/s", number(v)),
            Field::Direction => if v != 0.0 { tr("Im Uhrzeigersinn", "Clockwise") } else { tr("Gegen den Uhrzeigersinn", "Counterclockwise") }.into(),
            Field::Start => [tr("Ausgewogen (Beweis)", "Balanced (proof)"), tr("Zufällig", "Random"), tr("Hüllenkante", "Hull edge")][(v as usize).min(2)].into(),
            Field::Trail => {
                if v == 0.0 {
                    tr("Aus", "Off").into()
                } else {
                    format!("{} s", number(v))
                }
            }
            Field::Glow => format!("{:.0} %", v * 100.0),
            Field::Fps => {
                if v == 0.0 {
                    format!("{} ({refresh} Hz)", tr("Wie der Monitor", "Like the monitor"))
                } else {
                    format!("{v:.0} {}", tr("Bilder/s", "fps"))
                }
            }
            Field::Reseed | Field::StyleCycle => every(v as u32),
            Field::ProgressFrom => if v != 0.0 { tr("Rechnerstart", "Computer start") } else { tr("Start der Windmühle", "Wallpaper start") }.into(),
        }
    }

    fn values(self) -> Vec<f64> {
        match self {
            Field::Style => (0..STYLES.len()).map(|i| i as f64).collect(),
            Field::Points => POINT_CHOICES.iter().map(|&n| n as f64).collect(),
            Field::Speed => SPEED_CHOICES.to_vec(),
            Field::Direction => vec![1.0, 0.0],
            Field::Start => vec![0.0, 1.0, 2.0],
            Field::Trail => TRAIL_CHOICES.to_vec(),
            Field::Glow => GLOW_CHOICES.iter().map(|&g| g as f64).collect(),
            Field::Fps => FPS_CHOICES.iter().map(|&f| f as f64).collect(),
            Field::Reseed => RESEED_CHOICES.iter().map(|&m| m as f64).collect(),
            Field::StyleCycle => STYLE_CYCLE_CHOICES.iter().map(|&m| m as f64).collect(),
            Field::ProgressFrom => vec![0.0, 1.0],
        }
    }
}

const VOLUMES: [u32; 10] = [10, 20, 30, 40, 50, 60, 70, 80, 90, 100];
const PLAYLIST_MINUTES: [u32; 7] = [1, 5, 10, 15, 30, 60, 180];
const FADES: [f32; 5] = [0.0, 0.5, 1.0, 2.0, 3.0];

/// [`settings::minutes`] in the chosen language.
fn every(m: u32) -> String {
    match m {
        0 => tr("Nie", "Never").into(),
        1 => tr("Jede Minute", "Every minute").into(),
        60 => tr("Jede Stunde", "Every hour").into(),
        m => format!("{} {m} {}", tr("Alle", "Every"), tr("Minuten", "minutes")),
    }
}

fn minutes_short(m: u32) -> String {
    if m >= 60 && m % 60 == 0 {
        format!("{} {} {}", tr("alle", "every"), m / 60, if m == 60 { tr("Stunde", "hour") } else { tr("Stunden", "hours") })
    } else {
        format!("{} {m} min", tr("alle", "every"))
    }
}

fn tab_labels() -> [&'static str; 4] {
    [tr("Darstellung", "Look"), tr("Ton", "Sound"), tr("Wechsel", "Changing"), "System"]
}

fn move_playlist(items: &mut [String], value: &str, delta: i32) -> bool {
    let Some(index) = items.iter().position(|v| v.eq_ignore_ascii_case(value)) else { return false };
    let next = index as i64 + i64::from(delta);
    if !(0..items.len() as i64).contains(&next) {
        return false;
    }
    items.swap(index, next as usize);
    true
}

fn matches_filter(entry: &Entry, query: &str, kind: usize, favorites: &[String]) -> bool {
    let matches_kind = match kind {
        1 => entry.kind == Media::Simulation,
        2 => entry.kind == Media::Shader,
        3 => entry.kind == Media::Video,
        4 => entry.kind == Media::Image,
        5 => entry.kind == Media::Gif,
        6 => entry.kind == Media::Folder,
        7 => favorites.iter().any(|f| f.eq_ignore_ascii_case(&entry.value)),
        _ => true,
    };
    matches_kind && (query.is_empty() || entry.title.to_lowercase().contains(query) || entry.value.to_lowercase().contains(query))
}

/// Fit the monitors into `width` x `height` as buttons; None if they would be too small or
/// overlap.
fn monitor_layout(rects: &[Rect], width: i32, height: i32) -> Option<Vec<Rect>> {
    let left = rects.iter().map(|r| r.x).min()?;
    let top = rects.iter().map(|r| r.y).min()?;
    let right = rects.iter().map(|r| r.right()).max()?;
    let bottom = rects.iter().map(|r| r.bottom()).max()?;
    if right <= left || bottom <= top {
        return None;
    }
    let scale = (width as f64 / f64::from(right - left)).min(height as f64 / f64::from(bottom - top));
    let at = |v: i32| (f64::from(v) * scale).round() as i32;
    let out: Vec<Rect> = rects.iter().map(|r| Rect::new(at(r.x - left), at(r.y - top), at(r.right() - left) - at(r.x - left) - 3, at(r.bottom() - top) - at(r.y - top) - 3)).collect();
    if out.iter().any(|r| r.w < 80 || r.h < 35) {
        return None;
    }
    for (i, a) in out.iter().enumerate() {
        if out[i + 1..].iter().any(|b| !a.intersect(*b).is_empty()) {
            return None;
        }
    }
    Some(out)
}

/// Ask for a file or folder (zenity, run by the window loop).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pick {
    File,
    Folder,
}

/// What the machine looks like.
pub struct Env {
    /// In the order the wallpaper numbers them.
    pub monitors: Vec<Rect>,
    pub refresh: u32,
}

/// What a context menu on the list is about.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum CtxTarget {
    /// A picture (index into the entries).
    Entry(usize),
    /// The header of a category (index into the categories).
    Header(usize),
    Elsewhere,
}

/// What the open question about a category will do.
enum Pending {
    /// Make a category, and put this value into it.
    New(Option<String>),
    Rename(usize),
    Delete(usize),
}

#[derive(Default)]
struct Controls {
    combos: Vec<(Field, usize, Vec<f64>)>,
    show_progress: usize,
    parkour_speed: usize,
    parkour_theme: usize,
    parkour_seed: usize,
    sound: usize,
    volume: usize,
    instrument: usize,
    only_free: usize,
    only_focus: usize,
    sound_yield: usize,
    playlist_minutes: usize,
    shuffle: usize,
    fade: usize,
    schedule: usize,
    sched_time: [usize; 2],
    sched_entry: [usize; 2],
    folders: usize,
    remove_folder: usize,
    fit: usize,
    battery: usize,
    pause_covered: usize,
    pause_remote: usize,
    programs: usize,
    static_native: usize,
    mouse: usize,
    hotkeys: usize,
    language: usize,
    design: usize,
    updates: usize,
    update_previews: usize,
    autostart: usize,
    cat: usize,
    cat_seen: Option<bool>,
}

pub struct Launcher {
    pub ui: Ui,
    env: Env,
    /// Settings as last loaded or saved; the fields not shown (seed) come from here.
    settings: Settings,
    stamp: Option<std::time::SystemTime>,
    dirty: bool,
    /// When the changes are saved and shown.
    pub apply_at: Option<Instant>,
    pub entries: Vec<Entry>,
    visible: Vec<usize>,
    pub thumbs: thumbs::Shared,
    /// Pictures are to be made for the entries from this index on.
    pub want_thumbs: Option<usize>,
    /// A file or folder dialog is wanted.
    pub pick: Option<Pick>,
    pub quit: bool,
    pub preview: Option<Preview>,
    running: bool,
    outdated: bool,
    note: Option<&'static str>,
    search: usize,
    filter: usize,
    list: usize,
    collapsed: Vec<String>,
    categories: Vec<Category>,
    /// The single files the user added by hand (working copy; saved with the other settings).
    added_files: Vec<String>,
    /// The context menu: what it is about and where it is.
    ctx: (CtxTarget, i32, i32),
    pending: Option<Pending>,
    group_search: bool,
    /// Monitors: 0 the same everywhere, 1 each its own, 2 spanned.
    mode: u32,
    target: usize,
    mode_buttons: [usize; 2],
    target_buttons: Vec<usize>,
    monitor_map: Option<usize>,
    playlist_row: Vec<usize>,
    list_hint: usize,
    picks: Vec<String>,
    playlist: Vec<String>,
    favorites: Vec<String>,
    favorite: usize,
    move_buttons: [usize; 2],
    last_preview: Option<String>,
    playlist_mode: bool,
    windmill_rows: Vec<usize>,
    windmill_note: usize,
    parkour_rows: Vec<usize>,
    tab: usize,
    tab_index: usize,
    pages: [Vec<usize>; 4],
    c: Controls,
    status: usize,
    hint: usize,
    start: usize,
    stop: usize,
    uninstall: usize,
}

fn label(gray: bool) -> Kind {
    Kind::Label { gray, right: false, title: false }
}

fn button() -> Kind {
    Kind::Button { default: false }
}

fn check() -> Kind {
    Kind::Check { on: false }
}

fn combo(items: &[&str]) -> Kind {
    Kind::Combo { items: items.iter().map(|s| s.to_string()).collect(), sel: 0 }
}

impl Launcher {
    /// The window for the settings in [`settings::path`].
    pub fn new(env: Env) -> Launcher {
        let path = settings::path();
        // Take the stamp before loading so a concurrent write is picked up by the timer.
        let stamp = settings::stamp(&path);
        let settings = Settings::load(&path);
        let entries = library::scan(&settings);
        Self::with(env, settings, entries, stamp)
    }

    fn with(env: Env, settings: Settings, entries: Vec<Entry>, stamp: Option<std::time::SystemTime>) -> Launcher {
        let mut l = Launcher {
            ui: Ui::default(),
            env,
            settings,
            stamp,
            dirty: false,
            apply_at: None,
            entries,
            visible: Vec::new(),
            thumbs: Arc::new(Mutex::new(Vec::new())),
            want_thumbs: Some(0),
            pick: None,
            quit: false,
            preview: None,
            running: false,
            outdated: false,
            note: None,
            search: 0,
            filter: 0,
            list: 0,
            collapsed: Vec::new(),
            categories: Vec::new(),
            added_files: Vec::new(),
            ctx: (CtxTarget::Elsewhere, 0, 0),
            pending: None,
            group_search: false,
            mode: 0,
            target: 0,
            mode_buttons: [0; 2],
            target_buttons: Vec::new(),
            monitor_map: None,
            playlist_row: Vec::new(),
            list_hint: 0,
            picks: Vec::new(),
            playlist: Vec::new(),
            favorites: Vec::new(),
            favorite: 0,
            move_buttons: [0; 2],
            last_preview: None,
            playlist_mode: false,
            windmill_rows: Vec::new(),
            windmill_note: 0,
            parkour_rows: Vec::new(),
            tab: 0,
            tab_index: 0,
            pages: Default::default(),
            c: Controls::default(),
            status: 0,
            hint: 0,
            start: 0,
            stop: 0,
            uninstall: 0,
        };
        l.build();
        let autostart = !install::is_installed() || install::autostart_enabled();
        let s = l.settings.clone();
        l.show(&s, autostart);
        l.running = control::running(&control::runtime_dir());
        l.outdated = l.running && install::outdated();
        l.refresh_status();
        // For screenshots of the other tabs: WINDMILL_TAB=1..3.
        let tab = std::env::var("WINDMILL_TAB").ok().and_then(|v| v.parse::<usize>().ok()).unwrap_or(0).min(3);
        l.ui.select(l.tab, tab);
        l.select_tab(tab);
        l.ui.focus = Some(l.start);
        l
    }

    /// The `design` setting as chosen in the window.
    pub fn design(&self) -> u32 {
        self.ui.sel(self.c.design) as u32
    }

    /// A note with "OK".
    pub fn message(&mut self, text: &str, tag: u32) {
        self.ask_box(text, vec!["OK"], 0, 0, tag);
    }

    pub fn error(&mut self, text: &str) {
        self.message(text, TAG_NOTE);
    }

    /// "Yes" or "No"; "No" is what Escape means.
    fn ask(&mut self, text: &str, tag: u32) {
        self.ask_box(text, vec![tr("Ja", "Yes"), tr("Nein", "No")], 1, 1, tag);
    }

    fn ask_box(&mut self, text: &str, buttons: Vec<&str>, focus: usize, cancel: usize, tag: u32) {
        let w = 440;
        // A rough count of the lines; the box only has to be large enough.
        let lines: usize = text.split('\n').map(|l| l.chars().count() / 52 + 1).sum();
        let h = 110 + lines as i32 * 18;
        let rect = Rect::new((WIDTH - w) / 2, (HEIGHT - h) / 2, w, h);
        let n = buttons.len() as i32;
        let buttons = buttons.iter().enumerate().map(|(i, t)| (Rect::new(rect.right() - 16 - (n - i as i32) * 98, rect.bottom() - 44, 90, 28), t.to_string())).collect();
        self.ui.open_modal(Modal { rect, title: "Windmühle".into(), text: text.to_string(), buttons, picture: None, input: None, focus, cancel, tag });
    }

    // ---- the controls ---------------------------------------------------------------------------

    fn add(&mut self, kind: Kind, text: &str, x: i32, y: i32, w: i32, h: i32, id: u32) -> usize {
        self.ui.add(id, Rect::new(x, y, w, h), kind, text)
    }

    /// A row on tab `page`: label left, control right. Returns the control.
    fn row_combo(&mut self, page: usize, row: i32, name: &str, items: &[&str], id: u32) -> usize {
        let y = PAGE_Y + row * ROW_H;
        let lab = self.add(label(false), name, PAGE_X, y + 4, LABEL_W, 20, ID_NONE);
        let c = self.add(combo(items), "", PAGE_X + LABEL_W, y, TAB_W - 28 - LABEL_W, 23, id);
        self.pages[page].extend([lab, c]);
        c
    }

    fn row_check(&mut self, page: usize, row: i32, text: &str, id: u32) -> usize {
        let y = PAGE_Y + row * ROW_H;
        let c = self.add(check(), text, PAGE_X, y + 1, TAB_W - 28, 22, id);
        self.pages[page].push(c);
        c
    }

    fn row_edit(&mut self, page: usize, row: i32, name: &str) -> usize {
        let y = PAGE_Y + row * ROW_H;
        let lab = self.add(label(false), name, PAGE_X, y + 4, LABEL_W, 20, ID_NONE);
        let e = self.add(Kind::Edit { caret: 0 }, "", PAGE_X + LABEL_W, y, TAB_W - 28 - LABEL_W, 24, ID_OTHER);
        self.pages[page].extend([lab, e]);
        e
    }

    fn note_text(&mut self, page: usize, row: i32, text: &str, lines: i32) -> usize {
        let y = PAGE_Y + row * ROW_H;
        let n = self.add(label(true), text, PAGE_X, y + 2, TAB_W - 28, 18 * lines, ID_NONE);
        self.pages[page].push(n);
        n
    }

    fn build(&mut self) {
        self.add(Kind::Label { gray: false, right: false, title: true }, "Windmühle", 20, 14, 300, 32, ID_NONE);
        self.add(Kind::Label { gray: true, right: true, title: false }, &format!("Version {VERSION}"), WIDTH - 220, 24, 200, 20, ID_NONE);
        self.status = self.add(Kind::Status { running: false }, "", 20, 50, WIDTH - 40, 22, ID_NONE);

        // Left, first row: what should run.
        let toggle = || Kind::Toggle { on: false };
        self.mode_buttons[0] = self.add(toggle(), tr("Ein Hintergrund", "One wallpaper"), LIST_X, TAB_Y, 160, 28, ID_MODE_ONE);
        self.mode_buttons[1] = self.add(toggle(), tr("Playlist (wechselt ab)", "Playlist (takes turns)"), LIST_X + 164, TAB_Y, 160, 28, ID_MODE_PLAYLIST);
        self.move_buttons[0] = self.add(button(), tr("Hoch", "Move up"), LIST_X + 328, TAB_Y, 69, 28, ID_MOVE_UP);
        self.move_buttons[1] = self.add(button(), tr("Runter", "Move down"), LIST_X + 398, TAB_Y, 72, 28, ID_MOVE_DOWN);

        // Second row: the monitors (one wallpaper) or interval and order (playlist).
        let row = TAB_Y + 34;
        let monitors = self.monitors();
        if monitors > 1 {
            let mut labels = vec![tr("Alle Monitore", "All monitors").to_string()];
            labels.extend((1..=monitors).map(|i| format!("{} {i}", tr("Nur Monitor", "Only monitor"))));
            labels.push(tr("Über alle gespannt", "Spanned over all").into());
            let n = labels.len() as i32;
            let w = (LIST_W - 94 - 4 * (n - 1)) / n;
            for (k, text) in labels.iter().enumerate() {
                let b = self.add(toggle(), text, LIST_X + k as i32 * (w + 4), row, w, 26, ID_TARGET + k as u32);
                self.target_buttons.push(b);
            }
            self.monitor_map = Some(self.add(button(), tr("Anordnung …", "Layout …"), LIST_X + LIST_W - 90, row, 90, 26, ID_MONITOR_MAP));
        }
        let lab = self.add(label(false), tr("Wechsel", "Change"), LIST_X, row + 4, 60, 20, ID_NONE);
        let mins: Vec<String> = PLAYLIST_MINUTES.iter().map(|&m| minutes_short(m)).collect();
        self.c.playlist_minutes = self.add(Kind::Combo { items: mins, sel: 0 }, "", LIST_X + 62, row, 150, 23, ID_OTHER);
        self.c.shuffle = self.add(check(), tr("Zufällige Reihenfolge", "Random order"), LIST_X + 230, row + 2, 220, 22, ID_OTHER);
        self.playlist_row = vec![lab, self.c.playlist_minutes, self.c.shuffle];

        // Third row: what a click does. Then the pictures.
        self.list_hint = self.add(label(true), "", LIST_X, row + 31, 340, 32, ID_NONE);
        self.favorite = self.add(check(), tr("Favorit", "Favorite"), LIST_X + 360, row + 31, 110, 22, ID_FAVORITE);
        self.add(label(false), tr("Suchen", "Search"), LIST_X, 185, 55, 20, ID_NONE);
        self.search = self.add(Kind::Edit { caret: 0 }, "", LIST_X + 57, 181, 166, 24, ID_SEARCH);
        self.add(label(false), tr("Typ", "Type"), LIST_X + 232, 185, 38, 20, ID_NONE);
        self.filter = self.add(
            combo(&[tr("Alle Typen", "All types"), tr("Simulationen", "Simulations"), tr("Shader", "Shaders"), tr("Videos", "Videos"), tr("Bilder", "Images"), tr("GIF", "GIF"), tr("Diashows", "Slide shows"), tr("Favoriten", "Favorites")]),
            "",
            LIST_X + 272,
            181,
            198,
            23,
            ID_FILTER,
        );
        self.list = self.add(Kind::Grid, "", LIST_X, LIST_Y, LIST_W, LIST_H, ID_LIST);
        let by = LIST_Y + LIST_H + 8;
        self.add(button(), tr("Andere Datei …", "Other file …"), LIST_X, by, 130, 28, ID_ADD_FILE);
        // The same button as under "Own folders" on the page "Changing": a folder is a library source too.
        self.add(button(), tr("Ordner hinzufügen …", "Add folder …"), LIST_X + 138, by, 158, 28, ID_ADD_FOLDER);
        self.add(button(), tr("Live-Vorschau …", "Live preview …"), LIST_X + 304, by, LIST_W - 304, 28, ID_PREVIEW);

        // Right: tabs.
        let labels = tab_labels().iter().map(|s| s.to_string()).collect();
        self.tab = self.add(Kind::Tabs { labels, sel: 0 }, "", TAB_X, TAB_Y, TAB_W, TAB_H, ID_TAB);

        // Tab 0: the look. Videos and pictures, then the windmill (only while it is chosen).
        self.c.fit = self.row_combo(0, 0, tr("Videos und Bilder", "Videos and pictures"), &[tr("Füllen (Ränder abschneiden)", "Fill (crop the edges)"), tr("Einpassen (ganzes Bild)", "Fit (whole picture)")], ID_OTHER);
        let fps_index = FIELDS.iter().position(|f| *f == Field::Fps).unwrap_or(0);
        let c = self.row_combo(0, 1, tr("Bildrate (Animationen)", "Frame rate (animations)"), &[], ID_FIELD + fps_index as u32);
        self.c.combos.push((Field::Fps, c, Vec::new()));
        let before = self.pages[0].len();
        let mut row = 2;
        for (k, f) in FIELDS.iter().enumerate() {
            if *f == Field::Fps {
                continue;
            }
            let c = self.row_combo(0, row, f.label(), &[], ID_FIELD + k as u32);
            self.c.combos.push((*f, c, Vec::new()));
            row += 1;
        }
        self.c.show_progress = self.row_check(0, row, tr("Fortschritt anzeigen (Punkte wachsen mit jedem Treffer)", "Show progress (points grow with every hit)"), ID_OTHER);
        self.windmill_rows = self.pages[0][before..].to_vec();
        self.windmill_note = self.note_text(
            0,
            2,
            tr(
                "Die Windmühle hat hier viele eigene Einstellungen. Sie erscheinen, sobald du sie links wählst.",
                "The windmill has many settings of its own here. They appear as soon as you choose it on the left.",
            ),
            2,
        );
        // The parkour runner's own rows (same place as the windmill's, shown while it is chosen).
        let before = self.pages[0].len();
        self.c.parkour_speed = self.row_combo(0, 2, tr("Tempo", "Speed"), &[tr("Langsam", "Slow"), tr("Normal", "Normal"), tr("Schnell", "Fast")], ID_OTHER);
        let themes = [tr("Automatisch (wechselt unterwegs)", "Automatic (changes along the way)"), tr("Dämmerung", "Dusk"), tr("Nacht", "Night"), tr("Sonnenaufgang", "Sunrise")];
        self.c.parkour_theme = self.row_combo(0, 3, tr("Thema", "Theme"), &themes, ID_OTHER);
        self.c.parkour_seed = self.row_edit(0, 4, tr("Strecke (Zahl)", "Course (number)"));
        self.note_text(0, 5, tr("Leer: bei jedem Start eine neue Strecke. Mit einer Zahl läuft sie immer gleich.", "Empty: a new course at every start. With a number the run always repeats."), 2);
        self.parkour_rows = self.pages[0][before..].to_vec();

        // Tab 1: sound.
        self.c.sound = self.row_check(1, 0, tr("Ton an (Videos mit Tonspur, Töne der Windmühle)", "Sound on (videos with sound, the windmill's notes)"), ID_SOUND);
        let vols: Vec<String> = VOLUMES.iter().map(|v| format!("{v} %")).collect();
        let vols: Vec<&str> = vols.iter().map(String::as_str).collect();
        self.c.volume = self.row_combo(1, 1, tr("Lautstärke", "Volume"), &vols, ID_OTHER);
        self.c.instrument = self.row_combo(1, 2, tr("Klang der Windmühle", "Windmill sound"), &[tr("Zupfen", "Pluck"), tr("Glocke", "Bell"), "Marimba", tr("Klick", "Click")], ID_OTHER);
        self.note_text(1, 3, tr("Ton nur, wenn …", "Sound only when …"), 1);
        self.c.only_free = self.row_check(1, 4, tr("… kein Fenster offen ist (freier Desktop)", "… no window is open (free desktop)"), ID_OTHER);
        self.c.only_focus = self.row_check(1, 5, tr("… der Desktop im Vordergrund ist", "… the desktop is in front"), ID_OTHER);
        self.c.sound_yield = self.row_check(1, 6, tr("… kein anderes Programm Ton abspielt", "… no other program plays sound"), ID_OTHER);
        self.note_text(1, 7, tr("Bei Vollbild, Sperre, Pause und verdecktem Desktop ist es ohnehin still. Strg+Alt+M schaltet stumm.", "Full screen, lock, pause and a covered desktop are silent anyway. Ctrl+Alt+M mutes."), 2);

        // Tab 2: changing wallpapers.
        let fades: Vec<String> = FADES.iter().map(|&f| if f == 0.0 { tr("Hart (kein Überblenden)", "Cut (no crossfade)").into() } else { format!("{} s", number(f as f64)) }).collect();
        let fades: Vec<&str> = fades.iter().map(String::as_str).collect();
        self.c.fade = self.row_combo(2, 0, tr("Überblenden", "Crossfade"), &fades, ID_OTHER);
        self.c.schedule = self.row_check(2, 2, tr("Zeitplan: ab dieser Uhrzeit diesen Hintergrund zeigen", "Schedule: from this time show this wallpaper"), ID_SCHEDULE);
        for k in 0..2 {
            let y = PAGE_Y + (3 + k as i32) * ROW_H;
            let e = self.add(Kind::Edit { caret: 0 }, "", PAGE_X + 20, y, 60, 24, ID_OTHER);
            let c = self.add(combo(&[]), "", PAGE_X + 90, y, TAB_W - 28 - 90, 23, ID_OTHER);
            self.c.sched_time[k] = e;
            self.c.sched_entry[k] = c;
            self.pages[2].extend([e, c]);
        }
        self.note_text(2, 5, tr("Ein Zeitplan geht vor Playlist und Auswahl.", "A schedule comes before the playlist and the choice."), 1);
        // The added folders: one row each, with "Add" and "Remove" under the list.
        let y = PAGE_Y + 7 * ROW_H;
        let lab = self.add(label(false), tr("Eigene Ordner", "Own folders"), PAGE_X, y + 4, TAB_W - 28, 20, ID_NONE);
        self.c.folders = self.add(Kind::List { items: Vec::new(), sel: None, top: 0 }, "", PAGE_X, y + 24, TAB_W - 28, 66, ID_FOLDERS);
        let add = self.add(button(), tr("Ordner hinzufügen …", "Add folder …"), PAGE_X, y + 96, 170, 28, ID_ADD_FOLDER);
        self.c.remove_folder = self.add(button(), tr("Ordner entfernen", "Remove folder"), PAGE_X + 180, y + 96, 140, 28, ID_REMOVE_FOLDER);
        self.pages[2].extend([lab, self.c.folders, add, self.c.remove_folder]);
        self.note_text(2, 12, tr("Jeder Ordner erscheint auch als Diashow. Entfernen nimmt ihn nur aus der Liste, gelöscht wird nichts.", "Every folder also appears as a slide show. Remove only takes it off the list; nothing is deleted."), 2);

        // Tab 3: system.
        self.c.battery = self.row_combo(3, 0, tr("Im Akkubetrieb", "On battery"), &[tr("Wie am Netz", "As on mains"), tr("Halbe Bildrate", "Half frame rate"), tr("Pausieren", "Pause")], ID_OTHER);
        self.c.pause_covered = self.row_check(3, 1, tr("Ruhen, solange der Desktop verdeckt ist", "Rest while the desktop is covered"), ID_OTHER);
        self.c.pause_remote = self.row_check(3, 2, tr("Ruhen bei Fernzugriff (Remotedesktop)", "Rest in remote desktop sessions"), ID_OTHER);
        self.c.programs = self.row_edit(3, 3, tr("Ruhen bei Programmen", "Rest with programs"));
        self.c.static_native = self.row_check(3, 4, tr("Standbilder an den Desktop übergeben (0 % CPU)", "Hand still images to the desktop (0 % CPU)"), ID_OTHER);
        self.c.mouse = self.row_check(3, 5, tr("Simulationen reagieren auf die Maus", "Simulations react to the mouse"), ID_OTHER);
        self.c.hotkeys = self.row_check(3, 6, tr("Tastenkürzel Strg+Alt+P / N / M", "Hotkeys Ctrl+Alt+P / N / M"), ID_OTHER);
        self.c.language = self.row_combo(3, 7, tr("Sprache", "Language"), &[tr("Wie das System", "Like the system"), "Deutsch", "English"], ID_LANGUAGE);
        self.c.design = self.row_combo(3, 8, tr("Design", "Appearance"), &[tr("Wie das System", "Like the system"), tr("Hell", "Light"), tr("Dunkel", "Dark")], ID_DESIGN);
        // Updates come from Windows installers only; the choices are kept for a shared file.
        self.c.updates = self.row_check(3, 9, tr("Bei jedem Start nach Updates sehen (nur api.github.com)", "Look for updates at every start (only api.github.com)"), ID_OTHER);
        self.c.update_previews = self.row_check(3, 10, tr("Auch Vorschauversionen anbieten", "Also offer preview versions"), ID_OTHER);
        self.c.autostart = self.row_check(3, 11, tr("Beim Anmelden starten", "Start when you log in"), ID_AUTOSTART);
        self.c.cat = self.row_check(3, 12, tr("Katze auf dem Desktop", "Cat on the desktop"), ID_CAT);
        let y = PAGE_Y + 13 * ROW_H;
        let update = self.add(button(), tr("Jetzt nach Updates sehen", "Look for updates now"), PAGE_X, y, 210, 28, ID_UPDATE_NOW);
        let text = format!("{} {VERSION}\n{}", tr("Installiert:", "Installed:"), tr("Noch ohne Updates", "No updates yet"));
        let update_status = self.add(label(true), &text, PAGE_X + 218, y - 1, TAB_W - 28 - 200, 34, ID_NONE);
        self.pages[3].extend([update, update_status]);
        for i in [update, self.c.updates, self.c.update_previews] {
            self.ui.enable(i, false);
        }

        self.hint = self.add(label(true), "", TAB_X, TAB_Y + TAB_H + 6, TAB_W, 36, ID_NONE);
        let y = HEIGHT - 20 - 30;
        self.add(button(), tr("Standardwerte …", "Defaults …"), 20, y, 120, 30, ID_DEFAULTS);
        self.uninstall = self.add(button(), tr("Deinstallieren …", "Uninstall …"), 148, y, 130, 30, ID_UNINSTALL);
        self.add(button(), tr("Abschnitt zurücksetzen …", "Reset section …"), 286, y, 170, 30, ID_PAGE_DEFAULTS);
        self.stop = self.add(button(), tr("Hintergrund beenden", "Stop wallpaper"), WIDTH - 20 - 130 - 8 - 160, y, 160, 30, ID_STOP);
        self.start = self.add(Kind::Button { default: true }, tr("Starten", "Start"), WIDTH - 20 - 130, y, 130, 30, ID_START);
    }

    fn monitors(&self) -> usize {
        self.env.monitors.len().max(1)
    }

    fn select_tab(&mut self, i: usize) {
        self.tab_index = i;
        for (k, page) in self.pages.iter().enumerate() {
            for &h in page {
                self.ui.show(h, k == i);
            }
        }
        self.show_windmill_rows();
    }

    /// The windmill's rows are shown while it is chosen somewhere, the parkour runner's while it
    /// is (and the windmill is not); else a note says where they are.
    fn show_windmill_rows(&mut self) {
        if self.tab_index != 0 {
            return;
        }
        let chosen_of = |name: &str| {
            let is = |v: &String| v.eq_ignore_ascii_case(name);
            if self.playlist_mode {
                self.playlist.iter().any(is)
            } else {
                self.picks.iter().take(if self.mode == 1 { self.monitors() } else { 1 }).any(is)
            }
        };
        let chosen = chosen_of(library::WINDMILL);
        let parkour = !chosen && chosen_of("parkour");
        for &h in &self.windmill_rows {
            self.ui.show(h, chosen);
        }
        for &h in &self.parkour_rows {
            self.ui.show(h, parkour);
        }
        self.ui.show(self.windmill_note, !(chosen || parkour));
    }

    // ---- what runs: one wallpaper or a playlist, and the monitors ------------------------------

    fn update_mode(&mut self) {
        self.ui.check(self.mode_buttons[0], !self.playlist_mode);
        self.ui.check(self.mode_buttons[1], self.playlist_mode);
        let active = match self.mode {
            1 => 1 + self.target.min(self.monitors() - 1),
            2 => self.monitors() + 1,
            _ => 0,
        };
        for (k, &b) in self.target_buttons.iter().enumerate() {
            self.ui.check(b, k == active);
            self.ui.show(b, !self.playlist_mode);
        }
        if let Some(b) = self.monitor_map {
            self.ui.show(b, !self.playlist_mode);
        }
        for &h in &self.playlist_row {
            self.ui.show(h, self.playlist_mode);
        }
        for &b in &self.move_buttons {
            self.ui.show(b, self.playlist_mode);
        }
        self.ui.grid.boxes = self.playlist_mode;
        self.update_hint();
        self.update_favorite();
        self.fill_list();
        self.show_windmill_rows();
    }

    fn playlist_selection(&self) -> Option<&str> {
        self.last_preview.as_deref().filter(|v| self.playlist.iter().any(|p| p.eq_ignore_ascii_case(v))).or_else(|| self.playlist.first().map(String::as_str))
    }

    fn selected_value(&self) -> Option<&str> {
        if self.playlist_mode {
            self.last_preview.as_deref().or_else(|| self.playlist.first().map(String::as_str))
        } else {
            self.picks.get(if self.mode == 1 { self.target } else { 0 }).map(String::as_str)
        }
    }

    fn update_hint(&mut self) {
        let text = if self.playlist_mode {
            match self.playlist.len() {
                0 => tr("Klicke die Bilder an, die abwechselnd laufen sollen.", "Click the pictures that should take turns.").to_string(),
                1 => tr("1 Bild gewählt – klicke noch mindestens eins an.", "1 picture chosen – click at least one more.").to_string(),
                n => format!("{n} {}", tr("Bilder wechseln sich ab. Klick nimmt eins dazu oder heraus.", "pictures take turns. A click adds or removes one.")),
            }
        } else if self.monitors() < 2 {
            if self.picks.first().is_some_and(|p| library::is_none(p)) {
                library::none_description().to_string()
            } else {
                tr("Klicke auf ein Bild, um es als Hintergrund zu nehmen.", "Click a picture to make it the wallpaper.").to_string()
            }
        } else {
            match self.mode {
                1 => format!("{} {}.", tr("Klicke auf das Bild für Monitor", "Click the picture for monitor"), self.target + 1),
                2 => tr("Klicke auf ein Bild – es wird über alle Monitore gespannt.", "Click a picture – it is spanned over all monitors.").to_string(),
                _ => tr("Klicke auf ein Bild – es läuft auf allen Monitoren.", "Click a picture – it runs on all monitors.").to_string(),
            }
        };
        let order = self.playlist_mode.then(|| self.playlist_selection()).flatten().and_then(|v| {
            let i = self.playlist.iter().position(|p| p.eq_ignore_ascii_case(v))?;
            let title = self.entries.iter().find(|e| e.value.eq_ignore_ascii_case(v)).map_or(v, |e| e.title.as_str());
            Some(format!("{}: {} ({}/{})", tr("Reihenfolge", "Order"), title, i + 1, self.playlist.len()))
        });
        self.ui.set_text(self.list_hint, &order.unwrap_or(text));
    }

    fn update_favorite(&mut self) {
        let selected = self.selected_value();
        let enabled = selected.is_some();
        let checked = selected.is_some_and(|v| self.favorites.iter().any(|f| f.eq_ignore_ascii_case(v)));
        self.ui.enable(self.favorite, enabled);
        self.ui.check(self.favorite, checked);
    }

    /// A monitor button: 0 all, 1..=n one monitor, n + 1 spanned.
    fn choose_target(&mut self, k: usize) {
        let first = self.picks.first().cloned().unwrap_or_else(|| library::WINDMILL.into());
        if k == 0 {
            // Back to one for all: the one shown on the monitor picked last.
            if self.mode == 1 {
                let shown = self.picks.get(self.target).cloned().unwrap_or(first);
                self.picks = vec![shown];
            }
            self.mode = 0;
        } else if k <= self.monitors() {
            if self.mode != 1 {
                self.picks = vec![first; self.monitors()];
            }
            self.picks.resize(self.monitors(), self.picks[0].clone());
            self.mode = 1;
            self.target = k - 1;
        } else {
            if self.mode == 1 {
                self.picks.truncate(1);
            }
            self.mode = 2;
        }
        self.update_mode();
        self.changed();
    }

    // ---- the list ------------------------------------------------------------------------------

    /// The folded-in groups: what was known, brought up to date from the groups in the list.
    /// While a search has them open, the list says nothing about what the user chose.
    fn collapsed_now(&self) -> Vec<String> {
        let mut now = self.collapsed.clone();
        if self.group_search {
            return now;
        }
        for g in &self.ui.grid.groups {
            match (now.iter().position(|k| *k == g.key), g.folded) {
                (None, true) => now.push(g.key.clone()),
                (Some(p), false) => {
                    now.remove(p);
                }
                _ => {}
            }
        }
        now
    }

    fn fill_list(&mut self) {
        let query = self.ui.text(self.search).to_lowercase();
        let kind = self.ui.sel(self.filter);
        // The folded-in groups as the user left them, before the groups are made anew.
        self.collapsed = self.collapsed_now();
        self.group_search = !query.is_empty();
        let shown: Vec<usize> = self.entries.iter().enumerate().filter(|(_, e)| matches_filter(e, &query, kind, &self.favorites)).map(|(i, _)| i).collect();
        let folders = self.ui.items(self.c.folders).to_vec();
        let cats = &self.categories;
        let mut grouped: Vec<(library::Group, usize)> = shown.iter().map(|&i| (library::group_with_categories(&self.entries[i], &folders, cats), i)).collect();
        grouped.sort_by_key(|(g, i)| (g.rank, *i));
        self.visible = grouped.iter().map(|(_, i)| *i).collect();
        let mut order: Vec<library::Group> = Vec::new();
        for (g, _) in &grouped {
            if order.last().is_none_or(|last| last.key != g.key) {
                order.push(g.clone());
            }
        }
        // An empty category stays in the list while it is not narrowed down.
        if query.is_empty() && kind == 0 {
            for i in 0..cats.len() {
                let g = library::category_group(cats, i);
                if !order.iter().any(|o| o.key == g.key) {
                    order.push(g);
                }
            }
            order.sort_by_key(|g| g.rank);
        }
        let items = grouped
            .iter()
            .map(|(g, i)| {
                let e = &self.entries[*i];
                let label = match e.kind {
                    Media::Simulation => e.title.clone(),
                    k => format!("{} ({})", e.title, k.label()),
                };
                grid::Item { entry: *i, label, group: order.iter().position(|o| o.key == g.key).unwrap_or(0) }
            })
            .collect();
        // A search shows the groups with hits open.
        let groups = order.into_iter().map(|g| grid::Group { folded: !self.group_search && self.collapsed.contains(&g.key), key: g.key, name: g.name, subtitle: g.subtitle }).collect();
        self.ui.grid.items = items;
        self.ui.grid.groups = groups;
        self.ui.grid.focus = None;
        self.select_current();
        self.ui.grid.scroll_by(self.grid_rect(), 0);
    }

    fn grid_rect(&self) -> Rect {
        self.ui.widgets[self.list].rect
    }

    /// Frame the chosen wallpaper of the monitor the buttons point at, or for a playlist every
    /// picture in it.
    fn select_current(&mut self) {
        let values: Vec<&str> = if self.playlist_mode {
            self.playlist.iter().map(String::as_str).collect()
        } else {
            self.picks.get(if self.mode == 1 { self.target } else { 0 }).map(String::as_str).into_iter().collect()
        };
        let marked: Vec<usize> = self.visible.iter().enumerate().filter(|(_, &i)| values.iter().any(|v| self.entries[i].value.eq_ignore_ascii_case(v))).map(|(row, _)| row).collect();
        if !self.playlist_mode {
            if let Some(&row) = marked.first() {
                self.ui.grid.focus = Some(row);
                let r = self.grid_rect();
                self.ui.grid.reveal(r, row);
            }
        }
        self.ui.grid.marked = marked;
    }

    /// Add or remove a picture from the playlist.
    fn toggle(&mut self, i: usize) {
        let Some(v) = self.entries.get(i).map(|e| e.value.clone()) else { return };
        self.last_preview = Some(v.clone());
        if self.playlist.iter().any(|p| p.eq_ignore_ascii_case(&v)) {
            self.playlist.retain(|p| !p.eq_ignore_ascii_case(&v));
        } else {
            self.playlist.push(v);
        }
        self.select_current();
        self.update_hint();
        self.update_favorite();
        self.show_windmill_rows();
        self.changed();
    }

    fn choose(&mut self, index: usize) {
        let Some(v) = self.entries.get(index).map(|e| e.value.clone()) else { return };
        if self.playlist_mode {
            // Added files join the playlist.
            if !self.playlist.iter().any(|p| p.eq_ignore_ascii_case(&v)) {
                self.toggle(index);
            }
            return;
        }
        let m = if self.mode == 1 { self.target } else { 0 };
        if self.picks.len() <= m {
            self.picks.resize(m + 1, v.clone());
        }
        self.picks[m] = v;
        self.select_current();
        self.update_favorite();
        self.show_windmill_rows();
        self.changed();
    }

    /// Scan the library for the folders now in the list, keeping the pictures already made.
    fn rebuild_library(&mut self) {
        let mut s = self.settings.clone();
        s.folders = self.ui.items(self.c.folders).to_vec();
        s.added_files = self.added_files.clone();
        let scheduled: Vec<Option<String>> = (0..2).map(|k| self.entries.get(self.ui.sel(self.c.sched_entry[k])).map(|e| e.value.clone())).collect();
        let mut fresh = library::scan(&s);
        self.keep_named_files(&mut fresh, &scheduled);
        self.replace_entries(fresh, &scheduled);
    }

    /// A single file that is still chosen, in the playlist or in the schedule stays listed even
    /// when it is not among the added files (settings from before they were kept).
    fn keep_named_files(&self, fresh: &mut Vec<Entry>, scheduled: &[Option<String>]) {
        let named: Vec<&String> = self.picks.iter().chain(&self.playlist).chain(scheduled.iter().flatten()).collect();
        for e in &self.entries {
            if e.source == "Datei" && named.iter().any(|v| v.eq_ignore_ascii_case(&e.value)) && !fresh.iter().any(|f| f.value.eq_ignore_ascii_case(&e.value)) {
                fresh.push(e.clone());
            }
        }
    }

    /// Show `fresh` as the library; the schedule's choices (indexes into the list) are looked up
    /// again by value.
    fn replace_entries(&mut self, fresh: Vec<Entry>, scheduled: &[Option<String>]) {
        self.set_entries(fresh);
        for (k, value) in scheduled.iter().enumerate() {
            let row = value.as_deref().and_then(|v| self.entries.iter().position(|e| e.value.eq_ignore_ascii_case(v))).unwrap_or(0);
            self.ui.select(self.c.sched_entry[k], row);
        }
    }

    /// Another list of entries. A new picture store takes the place of the old one, so pictures
    /// a helper thread still makes for the old list cannot land on the wrong entry.
    fn set_entries(&mut self, fresh: Vec<Entry>) {
        let old = self.thumbs.lock().map(|v| v.clone()).unwrap_or_default();
        let pics: Vec<Option<Vec<u8>>> = fresh.iter().map(|e| self.entries.iter().position(|o| o.value.eq_ignore_ascii_case(&e.value)).and_then(|i| old.get(i).cloned().flatten())).collect();
        self.entries = fresh;
        self.thumbs = Arc::new(Mutex::new(pics));
        self.want_thumbs = Some(0);
        self.fill_list();
        self.fill_schedule_entries();
    }

    /// Add entries unless they are there; returns the index of the first.
    fn add_entries(&mut self, new: Vec<Entry>) -> Option<usize> {
        let mut entries = self.entries.clone();
        let mut first = None;
        for e in new {
            let i = entries.iter().position(|x| x.value.eq_ignore_ascii_case(&e.value)).unwrap_or_else(|| {
                entries.push(e);
                entries.len() - 1
            });
            first.get_or_insert(i);
        }
        if entries.len() > self.entries.len() {
            self.set_entries(entries);
        }
        first
    }

    fn fill_schedule_entries(&mut self) {
        let titles: Vec<String> = self.entries.iter().map(|e| e.title.clone()).collect();
        for k in 0..2 {
            self.ui.set_items(self.c.sched_entry[k], titles.clone());
        }
    }

    // ---- user categories -----------------------------------------------------------------------

    fn context_target(&self, hit: grid::Hit) -> CtxTarget {
        match hit {
            grid::Hit::Item(row) => self.visible.get(row).map_or(CtxTarget::Elsewhere, |&i| CtxTarget::Entry(i)),
            grid::Hit::Header(g) => self.ui.grid.groups.get(g).and_then(|g| settings::category_by_key(&self.categories, &g.key)).map_or(CtxTarget::Elsewhere, CtxTarget::Header),
            grid::Hit::Empty => CtxTarget::Elsewhere,
        }
    }

    /// On a picture "add to category", on a category's header rename / delete / play, elsewhere
    /// "new category" and rename / delete from a list.
    fn context_items(&self) -> Vec<MenuItem> {
        let item = |id: u32, text: &str, enabled: bool| MenuItem { id, text: text.to_string(), enabled, checked: false };
        match self.ctx.0 {
            CtxTarget::Entry(i) => {
                let remove = match settings::category_of(&self.categories, &self.entries[i].value) {
                    Some(k) => item(ID_CAT_REMOVE, &format!("{} „{}“", tr("Aus Kategorie entfernen:", "Remove from category:"), self.categories[k].name), true),
                    None => item(ID_CAT_REMOVE, tr("Aus Kategorie entfernen", "Remove from category"), false),
                };
                let mut items = vec![item(ID_CAT_ADD_MENU, &format!("{}  ›", tr("Zu Kategorie hinzufügen", "Add to category")), true), remove];
                // Taking it off the list never deletes anything on disk; the text says so.
                if library::is_removable(&self.entries[i]) {
                    items.push(item(ID_NONE, "", false));
                    items.push(item(ID_FILE_REMOVE, tr("Aus der Liste entfernen (die Datei bleibt erhalten)", "Remove from list (the file stays on disk)"), true));
                } else if self.folder_of(&self.entries[i]).is_some() {
                    items.push(item(ID_NONE, "", false));
                    items.push(item(ID_FOLDER_REMOVE, tr("Ordner aus der Liste entfernen (nichts wird gelöscht)", "Remove folder from list (nothing is deleted)"), true));
                }
                items
            }
            CtxTarget::Header(k) => {
                let any = !library::present_values(&self.categories[k], &self.entries).is_empty();
                vec![
                    item(ID_CAT_PLAY, tr("Diese Kategorie abspielen", "Play this category"), any),
                    item(ID_NONE, "", false),
                    item(ID_CAT_RENAME, tr("Umbenennen …", "Rename …"), true),
                    item(ID_CAT_DELETE, tr("Kategorie löschen", "Delete category"), true),
                ]
            }
            CtxTarget::Elsewhere => {
                let mut items = vec![item(ID_CAT_NEW, tr("Neue Kategorie …", "New category …"), self.categories.len() < MAX_CATEGORIES)];
                if !self.categories.is_empty() {
                    items.push(item(ID_CAT_RENAME_MENU, &format!("{}  ›", tr("Kategorie umbenennen", "Rename category")), true));
                    items.push(item(ID_CAT_DELETE_MENU, &format!("{}  ›", tr("Kategorie löschen", "Delete category")), true));
                }
                items
            }
        }
    }

    /// The further menu behind a line with "›".
    fn submenu_items(&self, id: u32) -> Vec<MenuItem> {
        let base = match id {
            ID_CAT_ADD_MENU => ID_CAT_TOGGLE,
            ID_CAT_RENAME_MENU => ID_CAT_RENAME_AT,
            _ => ID_CAT_DELETE_AT,
        };
        let value = match self.ctx.0 {
            CtxTarget::Entry(i) if id == ID_CAT_ADD_MENU => Some(&self.entries[i].value),
            _ => None,
        };
        let mut items: Vec<MenuItem> = self
            .categories
            .iter()
            .take(MAX_CATEGORIES)
            .enumerate()
            .map(|(k, c)| MenuItem { id: base + k as u32, text: c.name.clone(), enabled: true, checked: value.is_some_and(|v| settings::is_member(c, v)) })
            .collect();
        if id == ID_CAT_ADD_MENU {
            if !items.is_empty() {
                items.push(MenuItem { id: ID_NONE, text: String::new(), enabled: false, checked: false });
            }
            items.push(MenuItem { id: ID_CAT_NEW, text: tr("Neue Kategorie …", "New category …").into(), enabled: self.categories.len() < MAX_CATEGORIES, checked: false });
        }
        items
    }

    /// A line of the context menu was chosen.
    fn menu(&mut self, id: u32) {
        let (target, x, y) = self.ctx;
        let value = match target {
            CtxTarget::Entry(i) => self.entries.get(i).map(|e| e.value.clone()),
            _ => None,
        };
        let range = |base: u32| (base..base + MAX_CATEGORIES as u32).contains(&id).then(|| (id - base) as usize);
        match (id, target) {
            (ID_CAT_ADD_MENU | ID_CAT_RENAME_MENU | ID_CAT_DELETE_MENU, _) => {
                let items = self.submenu_items(id);
                self.ui.open_menu(x, y, items);
            }
            (ID_CAT_NEW, _) => {
                self.pending = Some(Pending::New(value));
                self.ask_name(tr("Neue Kategorie", "New category"), tr("Name der Kategorie:", "Category name:"), "");
            }
            (ID_CAT_REMOVE, _) => {
                if let Some(v) = value {
                    if let Some(k) = settings::category_of(&self.categories, &v) {
                        settings::unassign(&mut self.categories, k, &v);
                        self.categories_changed();
                    }
                }
            }
            (ID_FILE_REMOVE, CtxTarget::Entry(i)) => self.remove_from_list(i),
            (ID_FOLDER_REMOVE, CtxTarget::Entry(i)) => {
                if let Some(dir) = self.entries.get(i).and_then(|e| self.folder_of(e)) {
                    self.remove_folder_named(&dir);
                }
            }
            (ID_CAT_PLAY, CtxTarget::Header(k)) => self.play_category(k),
            (ID_CAT_RENAME, CtxTarget::Header(k)) => self.rename_category_ui(k),
            (ID_CAT_DELETE, CtxTarget::Header(k)) => self.delete_category_ui(k),
            _ => {
                if let Some(k) = range(ID_CAT_TOGGLE) {
                    let (Some(v), Some(cat)) = (value, self.categories.get(k)) else { return };
                    if settings::is_member(cat, &v) {
                        settings::unassign(&mut self.categories, k, &v);
                    } else {
                        settings::assign(&mut self.categories, k, &v);
                    }
                    self.categories_changed();
                } else if let Some(k) = range(ID_CAT_RENAME_AT) {
                    self.rename_category_ui(k);
                } else if let Some(k) = range(ID_CAT_DELETE_AT) {
                    self.delete_category_ui(k);
                }
            }
        }
    }

    /// What dropping the dragged picture there would do: `Some(Some(k))` move it into category
    /// k, `Some(None)` take it out of its category, `None` nothing.
    fn drop_target(&self, row: usize, hit: Option<grid::Hit>) -> Option<Option<usize>> {
        let entry = *self.visible.get(row)?;
        let shown = settings::category_of(&self.categories, &self.entries[entry].value);
        match self.context_target(hit?) {
            CtxTarget::Header(k) => (shown != Some(k)).then_some(Some(k)),
            CtxTarget::Elsewhere => shown.is_some().then_some(None),
            CtxTarget::Entry(_) => None,
        }
    }

    /// While dragging: light up the category header under the pointer. Says whether a drop
    /// would do something here; None while nothing is dragged.
    pub fn drag_over(&mut self) -> Option<bool> {
        let (row, hit) = self.ui.dragging()?;
        let target = self.drop_target(row, hit);
        self.ui.grid.lit = match (target, hit) {
            (Some(Some(_)), Some(grid::Hit::Header(g))) => Some(g),
            _ => None,
        };
        Some(target.is_some())
    }

    fn dropped_picture(&mut self, row: usize, hit: Option<grid::Hit>) {
        let Some(target) = self.drop_target(row, hit) else { return };
        let value = self.entries[self.visible[row]].value.clone();
        if settings::move_to_category(&mut self.categories, &value, target) {
            self.categories_changed();
        }
    }

    /// Files and folders dropped onto the window from a file manager.
    pub fn dropped_files(&mut self, files: &[PathBuf]) {
        self.add_paths(files);
    }

    /// The library folder an entry comes from (as written in the folder list), if it comes from one.
    fn folder_of(&self, e: &Entry) -> Option<String> {
        if e.source != "Ordner" {
            return None;
        }
        Some(library::group_of(e, self.ui.items(self.c.folders)).subtitle).filter(|d| !d.is_empty())
    }

    /// Take a library folder off the list (nothing on disk is touched).
    fn remove_folder_named(&mut self, dir: &str) {
        let mut folders = self.ui.items(self.c.folders).to_vec();
        let Some(i) = folders.iter().position(|f| f.trim().eq_ignore_ascii_case(dir)) else { return };
        folders.remove(i);
        self.ui.set_items(self.c.folders, folders);
        self.folders_removed(&[dir.to_string()]);
        self.changed();
    }

    /// "Remove from list" on a picture: a file the user added by hand leaves the library, the
    /// playlist, the favourites and the categories, and the schedule falls back to the first
    /// entry. If it was the wallpaper, the windmill takes its place. The file on disk is never
    /// touched.
    fn remove_from_list(&mut self, index: usize) {
        let Some(e) = self.entries.get(index).filter(|e| library::is_removable(e)) else { return };
        let value = e.value.clone();
        settings::remove_file(&mut self.added_files, &value);
        library::drop_value(&mut self.playlist, &value);
        library::drop_value(&mut self.favorites, &value);
        settings::drop_file(&mut self.categories, &value);
        if self.last_preview.as_deref().is_some_and(|v| v.eq_ignore_ascii_case(&value)) {
            self.last_preview = None;
        }
        for pick in self.picks.iter_mut().filter(|p| p.eq_ignore_ascii_case(&value)) {
            *pick = library::WINDMILL.to_string();
        }
        let scheduled: Vec<Option<String>> = (0..2).map(|k| self.entries.get(self.ui.sel(self.c.sched_entry[k])).map(|e| e.value.clone())).collect();
        let fresh = self.entries.iter().filter(|e| !e.value.eq_ignore_ascii_case(&value)).cloned().collect();
        self.replace_entries(fresh, &scheduled);
        self.update_hint();
        self.select_current();
        self.update_favorite();
        self.show_windmill_rows();
        self.changed();
    }

    /// Files and folders that were dropped or picked. A folder becomes a library folder, exactly
    /// as "Add folder …" does it; a file is kept in the list of added files, so it is still there
    /// the next time. The first thing that is new (or already there) is chosen as the wallpaper.
    fn add_paths(&mut self, paths: &[PathBuf]) {
        let mut first = None;
        let mut any = false;
        let mut files = Vec::new();
        for p in paths {
            if p.is_dir() {
                any = true;
                let i = self.add_folder(p);
                first = first.or(i);
            } else if let Some(e) = Entry::file(p) {
                any = true;
                files.push(e);
            }
        }
        // A file the library lists already (through a folder, for instance) is not added a second time.
        for e in &files {
            if !self.entries.iter().any(|x| x.value.eq_ignore_ascii_case(&e.value) && x.source != "Datei") {
                settings::add_file(&mut self.added_files, &e.value);
            }
        }
        if !files.is_empty() {
            let i = self.add_entries(files);
            first = first.or(i);
            self.changed();
        }
        if !any {
            self.error(tr("Das ist kein Video, Bild, GIF, Shader oder Ordner.", "That is no video, image, GIF, shader or folder."));
        } else if let Some(i) = first {
            self.choose(i);
        }
    }

    /// Put a folder into the list of library folders (if it is not there), select it there, and
    /// list what it holds. Returns the entry to choose: the folder's slide show.
    fn add_folder(&mut self, dir: &std::path::Path) -> Option<usize> {
        let shown = dir.display().to_string();
        let mut folders = self.ui.items(self.c.folders).to_vec();
        if !folders.iter().any(|f| f.eq_ignore_ascii_case(&shown)) {
            folders.push(shown.clone());
            self.ui.set_items(self.c.folders, folders.clone());
        }
        if let Some(i) = folders.iter().position(|f| f.eq_ignore_ascii_case(&shown)) {
            self.ui.select(self.c.folders, i);
        }
        self.update_folder_buttons();
        let mut s = self.settings.clone();
        s.folders = folders;
        s.added_files = self.added_files.clone();
        let found: Vec<Entry> = library::scan(&s).into_iter().filter(|e| e.path().is_some_and(|p| p.starts_with(dir))).collect();
        self.changed();
        self.add_entries(found)
    }

    /// A box with one line to type.
    fn ask_name(&mut self, title: &str, prompt: &str, initial: &str) {
        let rect = Rect::new((WIDTH - 380) / 2, 240, 380, 150);
        let at = |x: i32| Rect::new(rect.x + x, rect.bottom() - 42, 80, 28);
        self.ui.open_modal(Modal {
            rect,
            title: title.into(),
            text: prompt.into(),
            buttons: vec![(at(196), "OK".into()), (at(284), tr("Abbrechen", "Cancel").into())],
            picture: None,
            input: Some(Input { rect: Rect::new(rect.x + 20, rect.y + 72, 340, 26), text: initial.into(), caret: initial.chars().count(), max: settings::MAX_CATEGORY_NAME }),
            focus: 0,
            cancel: 1,
            tag: TAG_CAT_NAME,
        });
    }

    fn rename_category_ui(&mut self, k: usize) {
        let Some(old) = self.categories.get(k).map(|c| c.name.clone()) else { return };
        self.pending = Some(Pending::Rename(k));
        self.ask_name(tr("Kategorie umbenennen", "Rename category"), tr("Neuer Name:", "New name:"), &old);
    }

    fn delete_category_ui(&mut self, k: usize) {
        let Some(name) = self.categories.get(k).map(|c| c.name.clone()) else { return };
        let text = format!(
            "{} „{name}“ {}\n\n{}",
            tr("Kategorie", "Delete category"),
            tr("löschen?", "?"),
            tr("Die Einträge selbst (Dateien, Hintergründe) bleiben unberührt und stehen wieder in ihren Gruppen.", "The entries themselves (files, wallpapers) are not touched and are listed in their groups again."),
        );
        self.pending = Some(Pending::Delete(k));
        self.ask(&text, TAG_CAT_DELETE);
    }

    /// The name box was closed with OK.
    fn named(&mut self, raw: &str) {
        match self.pending.take() {
            Some(Pending::New(value)) => {
                if self.categories.len() >= MAX_CATEGORIES && settings::find_category(&self.categories, raw).is_none() {
                    return;
                }
                let Some(k) = settings::new_category(&mut self.categories, raw) else { return };
                if let Some(v) = value {
                    settings::assign(&mut self.categories, k, &v);
                }
                self.categories_changed();
            }
            Some(Pending::Rename(k)) => {
                let Some(old) = self.categories.get(k).map(|c| settings::category_key(&c.name)) else { return };
                self.collapsed = self.collapsed_now();
                if !settings::rename_category(&mut self.categories, k, raw) {
                    self.error(if settings::clean_name(raw).is_empty() {
                        tr("Der Name darf nicht leer sein.", "The name must not be empty.")
                    } else {
                        tr("Eine Kategorie mit diesem Namen gibt es schon.", "A category with this name already exists.")
                    });
                    return;
                }
                // The folded-in state moves to the new name.
                let new = settings::category_key(&self.categories[k].name);
                for key in self.collapsed.iter_mut().chain(self.ui.grid.groups.iter_mut().map(|g| &mut g.key)) {
                    if *key == old {
                        *key = new.clone();
                    }
                }
                self.categories_changed();
            }
            _ => {}
        }
    }

    fn delete_category(&mut self, k: usize) {
        let Some(key) = self.categories.get(k).map(|c| settings::category_key(&c.name)) else { return };
        self.collapsed = self.collapsed_now();
        self.collapsed.retain(|c| c != &key);
        // The pictures point at groups by number; the list is made anew right after.
        self.ui.grid.items.clear();
        self.ui.grid.groups.retain(|g| g.key != key);
        settings::delete_category(&mut self.categories, k);
        self.categories_changed();
    }

    /// The categories changed: list again, and save like any other change.
    fn categories_changed(&mut self) {
        self.fill_list();
        self.update_hint();
        self.update_favorite();
        self.changed();
    }

    /// Make the entries of a category (those that exist) the playlist; one entry is just that
    /// wallpaper.
    fn play_category(&mut self, k: usize) {
        let Some(cat) = self.categories.get(k) else { return };
        let values = library::present_values(cat, &self.entries);
        match values.len() {
            0 => return,
            1 => {
                self.playlist_mode = false;
                let m = if self.mode == 1 { self.target } else { 0 };
                if self.picks.len() <= m {
                    self.picks.resize(m + 1, values[0].clone());
                }
                self.picks[m] = values[0].clone();
            }
            _ => {
                self.last_preview = values.first().cloned();
                self.playlist = values;
                self.playlist_mode = true;
            }
        }
        self.update_mode();
        self.show_windmill_rows();
        self.changed();
    }

    // ---- settings <-> controls -----------------------------------------------------------------

    /// Put `s` into the controls. Values the lists do not offer (edited by hand) are added.
    fn show(&mut self, s: &Settings, autostart: bool) {
        let refresh = self.env.refresh;
        for (f, c, values) in &mut self.c.combos {
            let current = f.get(s);
            *values = f.values();
            if !values.iter().any(|v| (v - current).abs() < 1e-6) {
                values.push(current);
            }
            self.ui.set_items(*c, values.iter().map(|v| f.text(*v, refresh)).collect());
            self.ui.select(*c, values.iter().position(|v| (v - current).abs() < 1e-6).unwrap_or(0));
        }
        // Make sure every wallpaper the settings name is in the list.
        let mut named: Vec<String> = vec![s.wallpaper.clone()];
        named.extend(s.monitor_wallpapers.iter().cloned());
        named.extend(s.playlist.iter().cloned());
        named.extend(s.schedule.iter().map(|e| e.1.clone()));
        for v in named {
            if !self.entries.iter().any(|e| e.value.eq_ignore_ascii_case(&v)) {
                if let Some(e) = library::find(&self.entries, &v) {
                    self.entries.push(e);
                }
            }
        }
        self.mode = if self.monitors() > 1 { s.monitor_mode.min(2) } else { 0 };
        self.target = 0;
        self.picks = vec![s.wallpaper.clone()];
        if self.mode == 1 {
            self.picks.extend((1..self.monitors()).map(|i| s.wallpaper_for(i).to_string()));
        }
        self.playlist = s.playlist.clone();
        self.favorites = s.favorites.clone();
        self.collapsed = s.collapsed.clone();
        self.categories = s.categories.clone();
        self.added_files = s.added_files.clone();
        self.ui.grid.groups.clear(); // the old groups must not overwrite what was just loaded
        // A "playlist" of one never changes: that is one wallpaper.
        self.playlist_mode = s.playlist.len() > 1 && s.playlist_minutes > 0;
        let minutes = if s.playlist_minutes == 0 { 15 } else { s.playlist_minutes };
        let u = &mut self.ui;
        let c = &self.c;
        u.select(c.playlist_minutes, PLAYLIST_MINUTES.iter().position(|&m| m >= minutes).unwrap_or(3));
        u.check(c.shuffle, s.shuffle);
        u.check(c.show_progress, s.progress);
        u.select(c.parkour_speed, s.parkour_speed.min(2) as usize);
        u.select(c.parkour_theme, s.parkour_theme.min(3) as usize);
        u.set_text(c.parkour_seed, &s.parkour_seed.map_or(String::new(), |v| v.to_string()));
        u.check(c.sound, s.sound);
        u.select(c.volume, VOLUMES.iter().position(|&v| v >= s.volume).unwrap_or(VOLUMES.len() - 1));
        u.select(c.instrument, s.instrument as usize);
        u.check(c.only_free, s.sound_only_free);
        u.check(c.only_focus, s.sound_only_focus);
        u.check(c.sound_yield, s.sound_yield);
        u.select(c.fade, FADES.iter().position(|&f| f >= s.fade - 1e-3).unwrap_or(2));
        u.check(c.schedule, !s.schedule.is_empty());
        u.set_items(c.folders, s.folders.clone());
        self.fill_schedule_entries();
        for k in 0..2 {
            let (time, value) = s.schedule.get(k).map_or_else(|| (if k == 0 { 7 * 60 } else { 20 * 60 }, library::WINDMILL.to_string()), |e| (e.0, e.1.clone()));
            self.ui.set_text(self.c.sched_time[k], &format_time(time));
            let i = self.entries.iter().position(|e| e.value.eq_ignore_ascii_case(&value)).unwrap_or(0);
            self.ui.select(self.c.sched_entry[k], i);
        }
        self.update_folder_buttons();
        let u = &mut self.ui;
        let c = &self.c;
        u.select(c.fit, s.fit.min(1) as usize);
        u.select(c.battery, s.battery as usize);
        u.check(c.pause_covered, s.pause_when_covered);
        u.check(c.pause_remote, s.pause_remote);
        u.set_text(c.programs, &s.pause_programs.join("; "));
        u.check(c.static_native, s.static_native);
        u.check(c.mouse, s.mouse);
        u.check(c.hotkeys, s.hotkeys);
        u.select(c.language, s.language as usize);
        u.select(c.design, s.design as usize);
        u.check(c.updates, s.update_check);
        u.check(c.update_previews, s.update_previews);
        u.check(c.autostart, autostart);
        self.update_mode();
    }

    fn read(&self) -> Settings {
        let mut s = self.settings.clone();
        let u = &self.ui;
        let c = &self.c;
        s.monitor_mode = if self.monitors() > 1 { self.mode } else { s.monitor_mode };
        s.monitor_wallpapers = if self.mode == 1 { self.picks.iter().skip(1).cloned().collect() } else if self.monitors() > 1 { Vec::new() } else { s.monitor_wallpapers };
        for (f, i, values) in &c.combos {
            if let Some(v) = values.get(u.sel(*i)) {
                f.set(&mut s, *v);
            }
        }
        s.progress = u.checked(c.show_progress);
        s.sound = u.checked(c.sound);
        s.volume = VOLUMES[u.sel(c.volume).min(VOLUMES.len() - 1)];
        s.instrument = u.sel(c.instrument) as u32;
        s.sound_only_free = u.checked(c.only_free);
        s.sound_only_focus = u.checked(c.only_focus);
        s.sound_yield = u.checked(c.sound_yield);
        // The playlist is kept when "one wallpaper" is chosen, it only stops changing.
        s.playlist = self.playlist.clone();
        s.favorites = self.favorites.clone();
        s.collapsed = self.collapsed_now();
        s.categories = self.categories.clone();
        s.added_files = self.added_files.clone();
        let first = self.picks.first().cloned().unwrap_or_else(|| library::WINDMILL.into());
        if self.playlist_mode && !s.playlist.is_empty() {
            s.playlist_minutes = PLAYLIST_MINUTES[u.sel(c.playlist_minutes).min(PLAYLIST_MINUTES.len() - 1)];
            s.wallpaper = if s.playlist.iter().any(|p| p.eq_ignore_ascii_case(&first)) { first } else { s.playlist[0].clone() };
        } else {
            s.playlist_minutes = 0;
            s.wallpaper = first;
        }
        s.shuffle = u.checked(c.shuffle);
        s.fade = FADES[u.sel(c.fade).min(FADES.len() - 1)];
        s.schedule = Vec::new();
        if u.checked(c.schedule) {
            for k in 0..2 {
                let time = parse_time(u.text(c.sched_time[k])).unwrap_or(if k == 0 { 7 * 60 } else { 20 * 60 });
                if let Some(e) = self.entries.get(u.sel(c.sched_entry[k])) {
                    s.schedule.push((time, e.value.clone()));
                }
            }
        }
        s.folders = u.items(c.folders).to_vec();
        s.fit = u.sel(c.fit) as u32;
        s.parkour_speed = u.sel(c.parkour_speed).min(2) as u32;
        s.parkour_theme = u.sel(c.parkour_theme).min(3) as u32;
        s.parkour_seed = u.text(c.parkour_seed).trim().parse().ok();
        s.battery = u.sel(c.battery) as u32;
        s.pause_when_covered = u.checked(c.pause_covered);
        s.pause_remote = u.checked(c.pause_remote);
        s.pause_programs = u.text(c.programs).split([';', ',']).map(str::trim).filter(|x| !x.is_empty()).map(String::from).collect();
        s.static_native = u.checked(c.static_native);
        s.mouse = u.checked(c.mouse);
        s.hotkeys = u.checked(c.hotkeys);
        s.language = u.sel(c.language) as u32;
        s.design = u.sel(c.design) as u32;
        s.update_check = u.checked(c.updates);
        s.update_previews = u.checked(c.update_previews);
        s.clamp();
        s
    }

    /// Reset only controls on the selected page, leaving external switches and other pages alone.
    fn reset_page(&mut self) {
        let d = Settings::default();
        let u = &mut self.ui;
        let c = &self.c;
        match self.tab_index {
            0 => {
                u.select(c.fit, d.fit as usize);
                for (field, control, values) in &c.combos {
                    let wanted = field.get(&d);
                    if let Some(i) = values.iter().position(|v| (v - wanted).abs() < 1e-6) {
                        u.select(*control, i);
                    }
                }
                u.check(c.show_progress, d.progress);
                u.select(c.parkour_speed, d.parkour_speed as usize);
                u.select(c.parkour_theme, d.parkour_theme as usize);
                u.set_text(c.parkour_seed, "");
            }
            1 => {
                u.check(c.sound, d.sound);
                u.select(c.volume, VOLUMES.iter().position(|&v| v == d.volume).unwrap_or(0));
                u.select(c.instrument, d.instrument as usize);
                u.check(c.only_free, d.sound_only_free);
                u.check(c.only_focus, d.sound_only_focus);
                u.check(c.sound_yield, d.sound_yield);
            }
            2 => {
                u.select(c.fade, FADES.iter().position(|&v| (v - d.fade).abs() < 1e-6).unwrap_or(0));
                u.check(c.schedule, false);
                u.set_text(c.sched_time[0], "07:00");
                u.set_text(c.sched_time[1], "20:00");
                u.select(c.sched_entry[0], 0);
                u.select(c.sched_entry[1], 0);
                let removed = u.items(c.folders).to_vec();
                u.set_items(c.folders, Vec::new());
                self.folders_removed(&removed);
            }
            _ => {
                u.select(c.battery, d.battery as usize);
                u.check(c.pause_covered, d.pause_when_covered);
                u.check(c.pause_remote, d.pause_remote);
                u.set_text(c.programs, "");
                u.check(c.static_native, d.static_native);
                u.check(c.mouse, d.mouse);
                u.check(c.hotkeys, d.hotkeys);
                u.select(c.language, d.language as usize);
                u.select(c.design, d.design as usize);
                u.check(c.updates, d.update_check);
                u.check(c.update_previews, d.update_previews);
            }
        }
    }

    /// "Remove" works on the selected folder only.
    fn update_folder_buttons(&mut self) {
        let selected = matches!(self.ui.widgets[self.c.folders].kind, Kind::List { sel: Some(_), .. });
        self.ui.enable(self.c.remove_folder, selected);
    }

    /// Folders taken off the list: their values leave the playlist, the favourites and the
    /// categories, then the library is scanned again. Nothing on disk is touched.
    fn folders_removed(&mut self, removed: &[String]) {
        for dir in removed {
            library::drop_under(&mut self.playlist, dir);
            library::drop_under(&mut self.favorites, dir);
            settings::drop_folder(&mut self.categories, dir);
            if self.last_preview.as_deref().is_some_and(|v| library::is_under(v, dir)) {
                self.last_preview = None;
            }
        }
        self.rebuild_library();
        self.update_hint();
        self.update_favorite();
        self.show_windmill_rows();
        self.update_folder_buttons();
    }

    // ---- applying ------------------------------------------------------------------------------

    /// Something was changed: while the wallpaper runs it is saved and shown shortly after
    /// (a moment later, so typing or quick clicks are taken together).
    fn changed(&mut self) {
        self.dirty = true;
        if self.running && !self.outdated {
            self.apply_at = Some(Instant::now() + Duration::from_millis(300));
        }
    }

    fn save(&mut self, s: &Settings) -> bool {
        match s.save(&settings::path()) {
            Ok(()) => true,
            Err(e) => {
                self.error(&format!("{}\n{e}", tr("Die Einstellungen konnten nicht gespeichert werden:", "The settings could not be saved:")));
                false
            }
        }
    }

    /// Save and show the changes in the running wallpaper.
    pub fn apply_live(&mut self) {
        self.apply_at = None;
        if !self.dirty || !control::running(&control::runtime_dir()) {
            return;
        }
        let s = self.read();
        if s == self.settings {
            self.dirty = false;
            return;
        }
        if !self.save(&s) {
            return;
        }
        if s.language != self.settings.language {
            // The window keeps its language until reopened, the menu entry changes now.
            install::refresh_entries(s.language);
        }
        self.settings = s;
        self.dirty = false;
        control::send(&control::runtime_dir(), "reload");
        self.note = Some(tr("Gespeichert.", "Saved."));
        self.refresh_status();
    }

    /// Set up (or update) the installed copy, save the settings, then apply them live or start.
    fn apply(&mut self) {
        self.apply_at = None;
        let s = self.read();
        let install::Installed { exe, log_in_again } = match install::install() {
            Ok(installed) => installed,
            Err(e) => {
                self.error(&format!("{}\n{e}", tr("Die Windmühle konnte nicht eingerichtet werden:", "The wallpaper could not be set up:")));
                return;
            }
        };
        let runtime = control::runtime_dir();
        // A wallpaper started from somewhere else (an older copy) makes way for the installed one.
        if install::runs_another(&exe) {
            control::stop(&runtime);
        }
        // Save only now: a wallpaper that quits may write its own settings on the way out.
        if !self.save(&s) {
            return;
        }
        if s.language != self.settings.language {
            crate::i18n::set_language(s.language);
            install::refresh_entries(s.language);
        }
        self.settings = s;
        self.dirty = false;
        if let Err(e) = install::set_autostart_for(&exe, false, self.ui.checked(self.c.autostart)) {
            self.error(&format!("{}\n{e}", tr("Der Autostart-Eintrag konnte nicht geändert werden.", "The autostart entry could not be changed.")));
        }
        if control::running(&runtime) {
            control::send(&runtime, "reload");
            self.note = Some(tr("Übernommen.", "Applied."));
        } else {
            match install::start(&exe) {
                Ok(()) => {
                    self.note = Some(tr("Gestartet.", "Started."));
                    // Show "running" as soon as the wallpaper is up.
                    for _ in 0..40 {
                        if control::running(&runtime) {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(50));
                    }
                }
                Err(e) => self.error(&e),
            }
        }
        self.running = control::running(&runtime);
        self.outdated = self.running && install::outdated();
        self.refresh_status();
        if log_in_again && self.ui.modal.is_none() {
            self.message(tr("Die GNOME-Erweiterung für das Hintergrundbild ist eingerichtet. Melde dich einmal ab und wieder an, damit sie wirkt.", "The GNOME extension for the wallpaper is set up. Log out and in once so that it takes effect."), TAG_NOTE);
        }
    }

    fn refresh_status(&mut self) {
        let mut text = if !self.running {
            tr("○  Läuft gerade nicht. „Starten“ zeigt deine Auswahl als Hintergrund.", "○  Not running. \"Start\" shows your choice as the wallpaper.").to_string()
        } else if self.outdated {
            tr("●  Eine ältere Version läuft. „Übernehmen“ ersetzt sie durch diese.", "●  An older version is running. \"Apply\" replaces it with this one.").to_string()
        } else {
            tr("●  Läuft. Jede Änderung wird sofort übernommen.", "●  Running. Every change is applied at once.").to_string()
        };
        if let Some(note) = self.note {
            text = format!("{text}  {note}");
        }
        self.ui.set_text(self.status, &text);
        if let Kind::Status { running } = &mut self.ui.widgets[self.status].kind {
            *running = self.running;
        }
        let button = if !self.running {
            tr("Starten", "Start")
        } else if self.outdated {
            tr("Übernehmen", "Apply")
        } else {
            tr("Fertig", "Done")
        };
        self.ui.set_text(self.start, button);
        self.ui.enable(self.stop, self.running);
        let installed = install::is_installed();
        self.ui.enable(self.uninstall, installed);
        let hint = if installed {
            tr("Diese Einstellungen öffnest du wieder über „Windmühle“ in den Anwendungen.", "To open these settings again, look for \"Windmill\" among your applications.")
        } else {
            tr("„Starten“ richtet alles für dein Benutzerkonto ein (ohne Adminrechte).", "\"Start\" sets everything up for your user account (no admin rights).")
        };
        self.ui.set_text(self.hint, hint);
        let cat = !install::processes("--katze").is_empty();
        if self.c.cat_seen != Some(cat) {
            self.c.cat_seen = Some(cat);
            self.ui.check(self.c.cat, cat);
        }
    }

    /// Once a second: follow what others did. True if something visible changed.
    pub fn tick(&mut self) -> bool {
        let mut changed = false;
        let stamp = settings::stamp(&settings::path());
        if stamp != self.stamp {
            self.stamp = stamp;
            let saved = Settings::load(&settings::path()).design;
            if self.design() == self.settings.design && saved != self.settings.design {
                self.settings.design = saved;
                self.ui.select(self.c.design, saved as usize);
                changed = true;
            }
        }
        if control::running(&control::runtime_dir()) != self.running {
            self.running = !self.running;
            self.outdated = self.running && install::outdated();
            self.note = None;
            self.refresh_status();
            changed = true;
        }
        changed
    }

    /// The file or folder dialog ended.
    pub fn picked(&mut self, what: Pick, path: Option<PathBuf>) {
        let Some(path) = path else { return };
        match what {
            Pick::File => self.add_paths(std::slice::from_ref(&path)),
            Pick::Folder => {
                if let Some(i) = self.add_folder(&path) {
                    self.choose(i);
                }
            }
        }
    }

    pub fn close(&mut self) {
        if self.running && !self.outdated {
            self.apply_live();
        }
        // Folding groups in or out is no change to apply, but it is remembered; so are the
        // categories and the files added by hand while nothing runs.
        let folded = self.collapsed_now();
        let path = settings::path();
        if (folded != self.settings.collapsed || self.categories != self.settings.categories || self.added_files != self.settings.added_files) && !self.outdated && path.exists() {
            let mut s = Settings::load(&path);
            s.collapsed = folded;
            s.categories = self.categories.clone();
            s.added_files = self.added_files.clone();
            let _ = s.save(&path);
        }
        self.quit = true;
    }

    fn open_monitor_map(&mut self) {
        let rect = Rect::new((WIDTH - 560) / 2, 100, 560, 420);
        let layout = monitor_layout(&self.env.monitors, 520, 285);
        let caption = if layout.is_some() {
            tr("Monitor für einen eigenen Hintergrund auswählen:", "Choose a monitor for its own wallpaper:")
        } else {
            tr("Anordnung zu klein oder überlappend; Monitor aus der Liste wählen:", "Layout too small or overlapping; choose a monitor from the list:")
        };
        let mut buttons: Vec<(Rect, String)> = (0..self.monitors().min(16))
            .map(|i| {
                let r = layout.as_ref().map_or_else(|| Rect::new(i as i32 / 8 * 260, i as i32 % 8 * 35, 250, 31), |v| v[i]);
                (r.offset(rect.x + 20, rect.y + 74), format!("Monitor {}", i + 1))
            })
            .collect();
        let cancel = buttons.len();
        buttons.push((Rect::new(rect.right() - 106, rect.bottom() - 44, 90, 28), tr("Abbrechen", "Cancel").into()));
        self.ui.open_modal(Modal { rect, title: tr("Monitore wählen", "Choose monitor").into(), text: caption.into(), buttons, picture: None, input: None, focus: 0, cancel, tag: TAG_MONITORS });
    }

    fn open_preview(&mut self) {
        let Some(value) = self.selected_value().map(str::to_owned) else { return };
        match Preview::open(&value, &self.read()) {
            Ok(mut preview) => {
                let rect = Rect::new((WIDTH - 680) / 2, 70, 680, 480);
                let at = Rect::new(rect.x + 20, rect.y + 50, 640, 360);
                let title = self.entries.iter().find(|e| e.value.eq_ignore_ascii_case(&value)).map_or(value.clone(), |e| e.title.clone());
                self.ui.open_modal(Modal {
                    rect,
                    title: format!("{} – {title}", tr("Live-Vorschau", "Live preview")),
                    text: String::new(),
                    buttons: vec![(Rect::new(rect.right() - 110, rect.bottom() - 46, 90, 28), tr("Schließen", "Close").into())],
                    picture: Some((preview.frame(), preview.w, preview.h, at)),
                    input: None,
                    focus: 0,
                    cancel: 0,
                    tag: TAG_PREVIEW,
                });
                self.preview = Some(preview);
            }
            Err(e) => self.error(&e),
        }
    }

    /// The next picture of the open preview.
    pub fn animate(&mut self) {
        if let (Some(preview), Some(modal)) = (&mut self.preview, &mut self.ui.modal) {
            preview.advance();
            if let Some(p) = &mut modal.picture {
                p.0 = preview.frame();
            }
        }
    }

    fn modal(&mut self, tag: u32, button: usize) {
        let typed = self.ui.modal.take().and_then(|m| m.input).map(|i| i.text);
        match (tag, button) {
            (TAG_CAT_NAME, 0) => self.named(&typed.unwrap_or_default()),
            (TAG_CAT_DELETE, 0) => {
                if let Some(Pending::Delete(k)) = self.pending.take() {
                    self.delete_category(k);
                }
            }
            (TAG_CAT_NAME | TAG_CAT_DELETE, _) => self.pending = None,
            (TAG_PAGE_DEFAULTS, 0) => {
                self.reset_page();
                self.changed();
            }
            (TAG_DEFAULTS, 0) => {
                let cur = self.read();
                let d = Settings { seed: self.settings.seed, wallpaper: cur.wallpaper, folders: cur.folders, added_files: cur.added_files, collapsed: cur.collapsed, categories: cur.categories, ..Settings::default() };
                self.show(&d, true);
                self.changed();
            }
            (TAG_UNINSTALL, 0) => match install::uninstall() {
                Ok(()) => self.message(tr("Die Windmühle wurde entfernt.", "The wallpaper was removed."), TAG_REMOVED),
                Err(e) => self.error(&e),
            },
            (TAG_REMOVED, _) => self.quit = true,
            (TAG_MONITORS, n) if n < self.monitors() => self.choose_target(n + 1),
            (TAG_PREVIEW, _) => self.preview = None,
            _ => {}
        }
    }

    pub fn handle(&mut self, event: Event) {
        match event {
            Event::Tab => {
                let i = self.ui.sel(self.tab);
                self.select_tab(i);
            }
            Event::Picture(row) => {
                let Some(&i) = self.visible.get(row) else { return };
                if self.playlist_mode {
                    self.toggle(i);
                } else {
                    self.choose(i);
                }
            }
            Event::Modal(tag, button) => self.modal(tag, button),
            Event::Context(hit, x, y) => {
                self.ctx = (self.context_target(hit), x, y);
                let items = self.context_items();
                self.ui.open_menu(x, y, items);
            }
            Event::Menu(id) => self.menu(id),
            Event::Remove(row) => {
                if let Some(&i) = self.visible.get(row) {
                    self.remove_from_list(i);
                }
            }
            Event::Drop(row, hit) => self.dropped_picture(row, hit),
            Event::Close => self.close(),
            Event::Default => self.command(ID_START),
            Event::Edited(ID_SEARCH) | Event::Choice(ID_FILTER) => self.fill_list(),
            Event::Choice(ID_DESIGN) => self.changed(),
            // Choosing a folder in the list is not a change of the settings.
            Event::Choice(ID_FOLDERS) => self.update_folder_buttons(),
            Event::Choice(ID_LANGUAGE) => {
                self.note = Some(tr("Die Sprache gilt beim nächsten Öffnen.", "The language applies the next time this opens."));
                self.refresh_status();
                self.changed();
            }
            Event::Choice(_) | Event::Edited(_) => self.changed(),
            Event::Command(id) => self.command(id),
        }
    }

    fn command(&mut self, id: u32) {
        match id {
            ID_MODE_ONE | ID_MODE_PLAYLIST => {
                let on = id == ID_MODE_PLAYLIST;
                if on != self.playlist_mode {
                    self.playlist_mode = on;
                    // Start the playlist with what runs now.
                    if on && self.playlist.is_empty() {
                        self.playlist.extend(self.picks.first().cloned());
                    }
                    self.update_mode();
                    self.changed();
                }
            }
            id if (ID_TARGET..ID_TARGET + self.monitors() as u32 + 2).contains(&id) => self.choose_target((id - ID_TARGET) as usize),
            ID_MONITOR_MAP => self.open_monitor_map(),
            ID_PAGE_DEFAULTS => self.ask(tr("Diesen Abschnitt auf die Standardwerte zurücksetzen? Andere Abschnitte bleiben erhalten. Autostart und Katze werden nicht geändert.", "Reset this section to defaults? Other sections are preserved. Autostart and the cat are not changed."), TAG_PAGE_DEFAULTS),
            ID_MOVE_UP | ID_MOVE_DOWN => {
                let delta = if id == ID_MOVE_UP { -1 } else { 1 };
                if let Some(value) = self.playlist_selection().map(str::to_owned) {
                    if move_playlist(&mut self.playlist, &value, delta) {
                        self.update_hint();
                        self.changed();
                    }
                }
            }
            ID_FAVORITE => {
                if let Some(value) = self.selected_value().map(str::to_owned) {
                    if !self.ui.checked(self.favorite) {
                        self.favorites.retain(|v| !v.eq_ignore_ascii_case(&value));
                    } else if !self.favorites.iter().any(|v| v.eq_ignore_ascii_case(&value)) {
                        self.favorites.push(value);
                    }
                    self.fill_list();
                    self.changed();
                }
            }
            ID_PREVIEW => self.open_preview(),
            ID_CAT => {
                if self.ui.checked(self.c.cat) {
                    let exe = if install::is_installed() { Ok(install::installed_exe()) } else { std::env::current_exe() };
                    if let Err(e) = exe.map_err(|e| e.to_string()).and_then(|exe| install::start_cat(&exe)) {
                        self.error(&e);
                    }
                } else {
                    install::stop_cat();
                }
            }
            ID_AUTOSTART => {
                if install::is_installed() {
                    if let Err(e) = install::set_autostart_for(&install::installed_exe(), false, self.ui.checked(self.c.autostart)) {
                        self.error(&format!("{}\n{e}", tr("Der Autostart-Eintrag konnte nicht geändert werden.", "The autostart entry could not be changed.")));
                    }
                }
            }
            ID_ADD_FILE => self.pick = Some(Pick::File),
            ID_ADD_FOLDER => self.pick = Some(Pick::Folder),
            ID_REMOVE_FOLDER => {
                let mut folders = self.ui.items(self.c.folders).to_vec();
                let sel = self.ui.sel(self.c.folders);
                if sel < folders.len() {
                    let dir = folders.remove(sel);
                    self.ui.set_items(self.c.folders, folders);
                    self.folders_removed(std::slice::from_ref(&dir));
                    self.changed();
                    self.ui.focus = Some(self.c.folders);
                }
            }
            ID_START => {
                if self.running && !self.outdated {
                    self.close();
                } else {
                    self.apply();
                }
            }
            ID_STOP => {
                self.apply_at = None;
                control::stop(&control::runtime_dir());
                self.running = control::running(&control::runtime_dir());
                self.note = Some(tr("Beendet.", "Stopped."));
                self.refresh_status();
            }
            ID_DEFAULTS => self.ask(tr("Alle Einstellungen auf die Standardwerte zurücksetzen?\n\nDer gewählte Hintergrund und deine Ordner bleiben.", "Reset every setting to its default?\n\nThe chosen wallpaper and your folders stay."), TAG_DEFAULTS),
            ID_UNINSTALL => self.ask(
                tr(
                    "Windmühle entfernen?\n\nDas Hintergrundbild wird beendet. Autostart, Anwendungs-Eintrag, Einstellungen und das Programm werden gelöscht.",
                    "Remove the wallpaper?\n\nIt is stopped. Autostart, application entry, settings and the program are deleted.",
                ),
                TAG_UNINSTALL,
            ),
            // Tick boxes on the tabs.
            _ => self.changed(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::ui::Key;
    use super::*;

    fn launcher(monitors: usize) -> Launcher {
        // Nothing here saves, starts or installs anything.
        let monitors = (0..monitors as i32).map(|i| Rect::new(i * 1920, 0, 1920, 1080)).collect();
        let entries = library::BUILTINS.iter().filter_map(|b| library::find(&[], b.0)).collect();
        Launcher::with(Env { monitors, refresh: 60 }, Settings::default(), entries, None)
    }

    #[test]
    fn the_controls_hold_the_settings() {
        let mut l = launcher(2);
        let s = Settings {
            style: 1,
            speed: 7.5,
            playlist: vec![library::WINDMILL.into(), "leben".into()],
            playlist_minutes: 10,
            favorites: vec!["leben".into()],
            schedule: vec![(420, library::WINDMILL.into()), (1200, "leben".into())],
            pause_programs: vec!["a".into(), "b".into()],
            design: 2,
            ..Settings::default()
        };
        l.settings = s.clone();
        l.show(&s, true);
        assert_eq!(l.read(), s);
        assert_eq!(l.ui.grid.items.len(), l.entries.len());
        assert_eq!(l.design(), 2);
        assert_eq!(l.ui.grid.marked.len(), 2);
    }

    #[test]
    fn monitors_search_and_reset() {
        let mut l = launcher(2);
        l.show(&Settings::default(), true);
        l.choose_target(2);
        let other = l.visible.iter().position(|&i| l.entries[i].value == "leben").expect("built in");
        l.handle(Event::Picture(other));
        let s = l.read();
        assert_eq!((s.monitor_mode, s.wallpaper_for(0), s.wallpaper_for(1)), (1, library::WINDMILL, "leben"));
        l.ui.set_text(l.search, "leben");
        l.handle(Event::Edited(ID_SEARCH));
        assert!(l.visible.iter().all(|&i| l.entries[i].value.contains("leben") || l.entries[i].title.to_lowercase().contains("leben")));
        l.ui.check(l.c.sound, true);
        l.select_tab(1);
        l.reset_page();
        assert!(!l.read().sound);
    }

    #[test]
    fn categories_are_made_filled_renamed_and_deleted() {
        let mut l = launcher(1);
        l.show(&Settings::default(), true);
        let value = l.entries[l.visible[0]].value.clone();
        // From a picture: add to a new category.
        l.handle(Event::Context(grid::Hit::Item(0), 100, 300));
        l.handle(Event::Menu(ID_CAT_ADD_MENU));
        l.handle(Event::Menu(ID_CAT_NEW));
        for c in "Abend".chars() {
            l.ui.key(Key::Char(c));
        }
        for e in l.ui.key(Key::Enter) {
            l.handle(e);
        }
        assert_eq!(l.read().categories, [Category { name: "Abend".into(), entries: vec![value.clone()] }]);
        assert_eq!(l.ui.grid.groups[0].name, "Abend");
        // From its header: fold, rename (the folded state follows), play, delete.
        l.ui.grid.groups[0].folded = true;
        l.handle(Event::Context(grid::Hit::Header(0), 0, 0));
        l.handle(Event::Menu(ID_CAT_RENAME));
        l.ui.key(Key::Char('e'));
        l.handle(Event::Modal(TAG_CAT_NAME, 0));
        assert_eq!(l.categories[0].name, "Abende");
        assert_eq!(l.read().collapsed, [settings::category_key("Abende")]);
        l.handle(Event::Menu(ID_CAT_PLAY));
        assert_eq!(l.read().wallpaper, value);
        l.handle(Event::Menu(ID_CAT_DELETE));
        l.handle(Event::Modal(TAG_CAT_DELETE, 1));
        assert_eq!(l.categories.len(), 1);
        l.handle(Event::Menu(ID_CAT_DELETE));
        l.handle(Event::Modal(TAG_CAT_DELETE, 0));
        assert!(l.categories.is_empty() && l.read().collapsed.is_empty());
    }

    #[test]
    fn pictures_are_dragged_between_categories() {
        let mut l = launcher(1);
        let s = Settings { categories: vec![Category { name: "A".into(), entries: Vec::new() }], ..Settings::default() };
        l.show(&s, true);
        let value = l.entries[l.visible[0]].value.clone();
        let header = Some(grid::Hit::Header(0));
        assert_eq!(l.drop_target(0, header), Some(Some(0)));
        assert_eq!(l.drop_target(0, Some(grid::Hit::Empty)), None);
        assert_eq!(l.drop_target(0, None), None);
        l.handle(Event::Drop(0, header));
        assert_eq!(l.categories[0].entries, [value]);
        // Now listed first, in the category: dropped elsewhere it leaves it.
        l.handle(Event::Drop(0, Some(grid::Hit::Empty)));
        assert!(l.categories[0].entries.is_empty());
    }

    #[test]
    fn dropped_files_are_added_and_chosen() {
        let mut l = launcher(1);
        l.show(&Settings::default(), true);
        let before = l.entries.len();
        l.dropped_files(&["/nowhere/a.txt".into()]);
        assert!(l.ui.modal.take().is_some());
        l.dropped_files(&["/nowhere/a b.png".into()]);
        assert_eq!((l.entries.len(), l.read().wallpaper.as_str()), (before + 1, "/nowhere/a b.png"));
    }

    #[test]
    fn added_files_are_kept_and_can_be_taken_off_the_list() {
        let mut l = launcher(1);
        l.show(&Settings::default(), true);
        let before = l.entries.len();
        l.dropped_files(&["/nowhere/a b.png".into()]);
        assert_eq!(l.read().added_files, ["/nowhere/a b.png"]);
        // Dropped again: still once. A picture from the built-ins is not offered "remove".
        l.dropped_files(&["/nowhere/a b.png".into()]);
        assert_eq!((l.entries.len(), l.read().added_files.len()), (before + 1, 1));
        let builtin = l.entries.iter().position(|e| e.source == "eingebaut").unwrap();
        assert!(!library::is_removable(&l.entries[builtin]));
        l.remove_from_list(builtin);
        assert_eq!(l.entries.len(), before + 1);
        // It is the wallpaper, in the playlist, a favourite and in a category; the schedule names it.
        let value = "/nowhere/a b.png".to_string();
        l.playlist = vec![library::WINDMILL.into(), value.clone()];
        l.favorites = vec![value.clone()];
        l.categories = vec![Category { name: "K".into(), entries: vec![value.clone(), "leben".into()] }];
        let row = l.entries.iter().position(|e| e.value == value).unwrap();
        l.ui.select(l.c.sched_entry[0], row);
        l.fill_list();
        let visible = l.visible.iter().position(|&i| i == row).unwrap();
        l.handle(Event::Context(grid::Hit::Item(visible), 100, 300));
        assert!(l.context_items().iter().any(|m| m.id == ID_FILE_REMOVE && m.enabled));
        l.handle(Event::Menu(ID_FILE_REMOVE));
        let s = l.read();
        assert_eq!(l.entries.len(), before);
        assert!(s.added_files.is_empty() && s.favorites.is_empty());
        assert_eq!(s.playlist, [library::WINDMILL]);
        assert_eq!(s.categories[0].entries, ["leben"]);
        assert_eq!(s.wallpaper, library::WINDMILL);
        assert!(s.schedule.is_empty() || s.schedule.iter().all(|e| e.1 != value));
    }

    #[test]
    fn a_dropped_folder_becomes_a_library_folder() {
        let dir = std::env::temp_dir().join(format!("windmill-drop-folder-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.png"), b"x").unwrap();
        // The library scan makes its example shaders in the settings folder: keep that out of the real one.
        std::env::set_var("XDG_CONFIG_HOME", dir.join("config"));
        let mut l = launcher(1);
        l.show(&Settings::default(), true);
        l.dropped_files(std::slice::from_ref(&dir));
        let s = l.read();
        let wanted = format!("{}{}", library::FOLDER_PREFIX, dir.display());
        let _ = std::fs::remove_dir_all(&dir);
        // The folder is listed with the other folders and its slide show is chosen; the list of
        // added files is untouched.
        assert_eq!(s.folders, [dir.display().to_string()]);
        assert!(s.added_files.is_empty());
        assert_eq!(s.wallpaper, wanted);
    }

    #[test]
    fn the_monitor_layout_keeps_the_arrangement() {
        let r = monitor_layout(&[Rect::new(-1920, 0, 1920, 1080), Rect::new(0, 0, 1920, 1080)], 520, 285).unwrap();
        assert!(r[0].x == 0 && r[1].x > r[0].right());
        assert_eq!(monitor_layout(&[Rect::new(0, 0, 100, 100), Rect::new(0, 0, 100, 100)], 520, 285), None);
    }
}
