//! The settings window ("launcher"). It opens when the exe is started without arguments
//! (double-click, Start menu, "Einstellungen …" in the tray menu).
//!
//! A side navigation with six pages: the wallpaper (a gallery of large pictures; one click picks
//! one or, for a playlist, adds or removes it; with several monitors a click then asks where:
//! all of them, spanned, or one monitor, see [`crate::launcher_monitors`]; files and folders can
//! be dropped onto the window), the look (the windmill's options appear when it is chosen),
//! sound, changing wallpapers, the cat (everything her menu sets, on a scrolling page) and the
//! system.
//! "Starten" sets the wallpaper up for the current user (see [`crate::install`]), saves the
//! settings and starts it; while it runs every change is saved and shown at once.
//!
//! The controls are ordinary Win32 controls, painted by [`crate::launcher_widgets`].

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};

use crate::katze::character_label;
use windmill_cat::coat::COATS;
use windmill_cat::mood::Character;
use windmill_core::STYLES;

use crate::desktop;
use crate::i18n::tr;
use crate::install;
use crate::katze::config::{Config as CatConfig, COMPANION_SLOTS, SIZE_CHOICES};
use crate::launcher_monitors;
use crate::launcher_scroll;
use crate::launcher_widgets::{self as widgets, Role, Surface, Widget};
use crate::library::{self, Entry, Kind};
use crate::settings::{self, *};
use crate::thumbs::{self, WM_THUMB};
use crate::update;
use crate::win32::*;

const CLASS: &str = "WindmillLauncher";
const TIMER_REFRESH: usize = 1;
const TIMER_APPLY: usize = 2;

const ID_START: u32 = IDOK;
const ID_CLOSE: u32 = IDCANCEL;
const ID_STOP: u32 = 10;
const ID_DEFAULTS: u32 = 11;
const ID_UNINSTALL: u32 = 12;
const ID_FIELD: u32 = 100;
const ID_LIST: u32 = 300;
const ID_MODE_ONE: u32 = 305;
const ID_MODE_PLAYLIST: u32 = 306;
const ID_AUTOSTART: u32 = 313;
const ID_LANGUAGE: u32 = 314;
const ID_DESIGN: u32 = 316;
const ID_SEARCH: u32 = 317;
const ID_FILTER: u32 = 318;
const ID_PREVIEW: u32 = 319;
const ID_FAVORITE: u32 = 321;
const ID_MOVE_UP: u32 = 322;
const ID_MOVE_DOWN: u32 = 323;
const ID_PAGE_DEFAULTS: u32 = 325;
const ID_CAT: u32 = 315;
const ID_NAV: u32 = 400; // + page
const ID_CAT_COAT: u32 = 360;
const ID_CAT_SIZE: u32 = 361;
const ID_CAT_SENS: u32 = 362;
const ID_CAT_CHARACTER: u32 = 363;
const ID_CAT_SETUP: u32 = 367;
const ID_CAT_SOUND_PLAY: u32 = 364;
const ID_CAT_SOUND_ALWAYS: u32 = 365;
const ID_CAT_MENU: u32 = 366;
// The cat page: the rest of what her menu sets (370..=390), and what she can be asked to do now.
const ID_CAT_HOUSE: u32 = 370;
const ID_CAT_PRIMARY: u32 = 371;
const ID_CAT_QUALITY: u32 = 372;
const ID_CAT_PUSH: u32 = 373;
const ID_CAT_GUESTS: u32 = 374;
const ID_CAT_GUEST_FREQ: u32 = 375;
const ID_CAT_DRAGON: u32 = 376;
const ID_CAT_DRAGON_FREQ: u32 = 377;
const ID_CAT_SLIDE: u32 = 378;
const ID_CAT_SLIDE_FREQ: u32 = 379;
const ID_CAT_SLIDE_FULL: u32 = 380;
const ID_CAT_COMPANION: u32 = 381; // + slot - 2, four slots
const ID_CAT_HOTKEY: u32 = 385;
const ID_CAT_CAPTURE: u32 = 386;
const ID_CAT_AI_LOCAL: u32 = 387;
const ID_CAT_AI_BUBBLES: u32 = 388;
const ID_CAT_AI_VISION: u32 = 389;
const ID_CAT_AI_CLOUD: u32 = 390;
const ID_CAT_DO: u32 = 6800; // + index into CAT_ACTIONS
const ID_ADD_FILE: u32 = 303;
const ID_ADD_FOLDER: u32 = 304;
const ID_FOLDERS: u32 = 326;
const ID_REMOVE_FOLDER: u32 = 327;
const ID_UPDATE_NOW: u32 = 328;
/// A background update check or download finished (the result is in `Launcher::update_slot`).
const WM_UPDATE_DONE: u32 = WM_APP + 6;
const ID_SOUND: u32 = 310;
const ID_SCHEDULE: u32 = 312;
const ID_OTHER: u32 = 320;
// Context menu of the library list (categories).
const ID_CAT_NEW: u32 = 6000;
const ID_CAT_REMOVE: u32 = 6001;
const ID_CAT_RENAME: u32 = 6002;
const ID_CAT_DELETE: u32 = 6003;
const ID_CAT_PLAY: u32 = 6004;
/// "Remove from list" on a picture: a file added by hand, or the folder a picture comes from.
const ID_FILE_REMOVE: u32 = 6005;
const ID_FOLDER_REMOVE: u32 = 6006;
const ID_CAT_TOGGLE: u32 = 6100; // + category index
const ID_CAT_RENAME_AT: u32 = 6400; // + category index
const ID_CAT_DELETE_AT: u32 = 6700; // + category index
/// More categories are not offered (the menu ids above leave room for this many).
const MAX_CATEGORIES: usize = 250;
const WM_CONTEXTMENU: u32 = 0x007B;
const LVM_GETITEMRECT: u32 = 0x100E;
const LVM_GETGROUPRECT: u32 = 0x1062;
const LVM_GETFOCUSEDGROUP: u32 = 0x105D;
const LVNI_FOCUSED: u32 = 0x1;
const NM_RETURN: i32 = -4;
const LVN_KEYDOWN: i32 = -155;
const VK_DELETE: u16 = 0x2E;
const LVGGR_HEADER: i32 = 1;

// Layout in 96-dpi pixels (scaled to the window's DPI).
const WIDTH: i32 = 960;
const HEIGHT: i32 = 660;
const SIDEBAR: i32 = 200;
/// Left edge and width of what a page shows, and where it starts below the page's header.
const X: i32 = 224;
const CW: i32 = 712;
const TOP: i32 = 84;
/// The footer (status, "Stop", "Start") starts here.
const FOOTER: i32 = 598;
/// The buttons under the gallery.
const BOTTOM_ROW: i32 = 558;
const ROW_H: i32 = 36;
/// Height of a drop-down list (its closed field).
const COMBO_H: i32 = 28;
/// A picture of the gallery (the pictures are made larger, see `thumbs`).
const PICTURE_W: i32 = 196;
const PICTURE_H: i32 = 110;
const SS_NOPREFIX: u32 = 0x80;
const BS_AUTORADIOBUTTON: u32 = 0x9;

const PAGE_WALLPAPER: usize = 0;
const PAGE_LOOK: usize = 1;
const PAGE_SOUND: usize = 2;
const PAGE_CHANGING: usize = 3;
const PAGE_CAT: usize = 4;
const PAGE_SYSTEM: usize = 5;
const PAGES: usize = 6;
/// Controls that belong to no page (sidebar, header, footer): always shown.
const GLOBAL: usize = PAGES;

/// The side navigation: name and symbol (a character of Windows' icon font; 0 is the cat's head).
fn nav_items() -> [(&'static str, u16); PAGES] {
    [
        (tr("Hintergrund", "Wallpaper"), 0xE91B),
        (tr("Darstellung", "Look"), 0xE790),
        (tr("Ton", "Sound"), 0xE767),
        (tr("Wechsel", "Changing"), 0xE895),
        (tr("Katze", "Cat"), 0),
        ("System", 0xE713),
    ]
}

/// The title and the line under it of a page.
fn page_texts(page: usize) -> (&'static str, &'static str) {
    match page {
        PAGE_WALLPAPER => (tr("Hintergrund", "Wallpaper"), ""),
        PAGE_LOOK => (tr("Darstellung", "Look"), tr("Wie Videos, Bilder und Animationen gezeigt werden.", "How videos, pictures and animations are shown.")),
        PAGE_SOUND => (tr("Ton", "Sound"), tr("Wann und wie laut etwas zu hören ist.", "When and how loud things are heard.")),
        PAGE_CHANGING => (tr("Wechsel", "Changing"), tr("Überblenden, Zeitplan und eigene Ordner.", "Crossfade, schedule and your own folders.")),
        PAGE_CAT => (tr("Katze", "Cat"), tr("Die Katze auf deinem Desktop.", "The cat on your desktop.")),
        _ => ("System", tr("Strom, Bedienung, Sprache und Updates.", "Power, controls, language and updates.")),
    }
}

/// How big the cat can be (the sizes of `katze.ini`).
const CAT_SIZES: [(&str, &str); 4] = [("Klein", "Small"), ("Normal", "Normal"), ("Groß", "Large"), ("Sehr groß", "Very large")];
/// How easily she is offended: the word in `katze.ini`, and the labels.
/// How often visits come: the labels of the three steps, for guests, dragons and the slide.
const CAT_GUEST_FREQ: [(&str, &str); 3] = [("Selten (etwa alle 3 Stunden)", "Rare (about every 3 hours)"), ("Normal (etwa stündlich)", "Normal (about hourly)"), ("Öfter (etwa alle halbe Stunde)", "Often (about every half hour)")];
const CAT_DRAGON_FREQ: [(&str, &str); 3] = [("Selten", "Rare"), ("Gelegentlich", "Occasional"), ("Etwas öfter", "A little more often")];
const CAT_SLIDE_FREQ: [(&str, &str); 3] = [("Selten (etwa alle 2 Stunden)", "Rare (about every 2 hours)"), ("Normal (etwa stündlich)", "Normal (about hourly)"), ("Öfter (etwa alle 30 Minuten)", "Often (about every 30 minutes)")];
const CAT_QUALITY: [(&str, &str); 3] = [("Sparsam", "Light"), ("Normal", "Normal"), ("Hoch", "High")];
/// What the "Right now" card can ask the running cat to do: label, the id of her menu entry.
fn cat_actions() -> [(&'static str, &'static str, u32); 11] {
    use crate::katze::*;
    [
        ("Rufen", "Call her", ID_CALL),
        ("Leckerli geben", "Give a treat", ID_TREAT),
        ("Ins Körbchen / aufwecken", "Basket / wake her", ID_HIDE),
        ("Mit ihr reden …", "Talk to her …", ID_TALK),
        ("Besuch einladen", "Invite a guest", ID_GUEST_NOW),
        ("Federangel", "Feather wand", ID_FEATHER),
        ("Laserpunkt", "Laser dot", ID_LASER),
        ("Ball", "Ball", ID_BALL),
        ("Spielzeugmaus", "Toy mouse", ID_MOUSE),
        ("Pappkarton", "Cardboard box", ID_BOX),
        ("Spiel beenden", "Stop playing", ID_STOP_PLAY),
    ]
}

const CAT_SENSITIVITY: [(&str, &str, &str); 4] = [("aus", "Nie beleidigt", "Never offended"), ("gelassen", "Gelassen", "Relaxed"), ("normal", "Normal", "Normal"), ("diva", "Diva", "Diva")];

fn cat_path() -> PathBuf {
    CatConfig::path(&settings::dir())
}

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
            Field::Reseed | Field::StyleCycle => minutes(v as u32),
            Field::ProgressFrom => if v != 0.0 { tr("Windows-Start", "Windows start") } else { tr("Start der Windmühle", "Wallpaper start") }.into(),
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

// ---- window procedure: only queues commands --------------------------------------------------

enum Msg {
    Command(u32),
    ComboChanged(u32),
    ListChanged { item: i32, new: u32, old: u32 },
    /// A click on a picture (item index).
    Clicked(i32),
    Edited,
    Thumb(usize),
    /// An update check or download finished.
    Update,
    Dropped(Vec<PathBuf>),
    Timer(usize),
    Theme,
    Search,
    /// The Delete key in the list.
    DeleteKey,
    /// Right click or the context-menu key on the list: screen position, -1/-1 from the keyboard.
    ContextMenu { x: i32, y: i32 },
    /// A picture is being dragged out of the list (item index); the mouse is captured.
    DragStart(i32),
    DragMove,
    /// The drag ended: dropped (true) or cancelled.
    DragEnd(bool),
}

thread_local! {
    static QUEUE: RefCell<Vec<Msg>> = const { RefCell::new(Vec::new()) };
    /// Programmatic population must not look like a user edit.
    static SUPPRESS_COMMANDS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// The library list (to know whose context menu was asked for).
static LIST_HWND: AtomicIsize = AtomicIsize::new(0);
static RUNNING: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// The list is being filled or selected by code: its change notifications are not clicks.
    static FILLING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// A picture is being dragged (the main window holds the mouse capture).
    static DRAGGING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The drop would do something here (else the "no" cursor is shown).
    static DRAG_OK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The list shows tick boxes: a playlist is being put together.
    static PLAYLIST_MODE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn push(m: Msg) {
    QUEUE.with(|q| q.borrow_mut().push(m));
}

/// The texts of a list box, one per row.
unsafe fn list_texts(h: HWND) -> Vec<String> {
    let n = SendMessageW(h, LB_GETCOUNT, 0, 0).max(0) as usize;
    (0..n).filter_map(|i| list_text(h, i)).collect()
}

unsafe fn list_text(h: HWND, i: usize) -> Option<String> {
    let len = SendMessageW(h, LB_GETTEXTLEN, i, 0);
    if len < 0 {
        return None;
    }
    let mut buf = vec![0u16; len as usize + 1];
    SendMessageW(h, LB_GETTEXT, i, buf.as_mut_ptr() as LPARAM);
    Some(from_wide(&buf[..len as usize]))
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        widgets::DRAW_ITEM if lp != 0 => {
            widgets::draw_combo(&*(lp as *const widgets::DrawItem)) as LRESULT
        }
        widgets::MEASURE_ITEM if lp != 0 => {
            let dc = GetDC(hwnd);
            let dpi = GetDeviceCaps(dc, LOGPIXELSX).max(96) as u32;
            ReleaseDC(hwnd, dc);
            widgets::measure_combo(&mut *(lp as *mut widgets::MeasureItem), dpi) as LRESULT
        }
        WM_MOUSEMOVE if DRAGGING.get() => {
            // Escape cancels (its key message goes to the list, not to this window).
            if GetAsyncKeyState(0x1B) < 0 { push(Msg::DragEnd(false)); } else { push(Msg::DragMove); }
            0
        }
        WM_LBUTTONUP if DRAGGING.get() => {
            push(Msg::DragEnd(true));
            0
        }
        WM_CAPTURECHANGED if DRAGGING.get() && lp as HWND != hwnd => {
            push(Msg::DragEnd(false));
            0
        }
        WM_SETCURSOR if DRAGGING.get() => {
            SetCursor(LoadCursorW(0, if DRAG_OK.get() { 32512 } else { 32648 } as *const u16));
            1
        }
        WM_COMMAND => {
            if SUPPRESS_COMMANDS.get() { return 0; }
            // Escape (IsDialogMessage) while dragging only cancels the drag.
            if DRAGGING.get() && (wp & 0xFFFF) as u32 == IDCANCEL {
                push(Msg::DragEnd(false));
                return 0;
            }
            // Buttons (and Enter/Esc via IsDialogMessage) send notification code 0.
            let (id, code) = ((wp & 0xFFFF) as u32, (wp >> 16) & 0xFFFF);
            if code == 0 {
                push(Msg::Command(id));
            } else if code == CBN_SELCHANGE {
                push(Msg::ComboChanged(id));
            } else if code == EN_CHANGE {
                push(if id == ID_SEARCH { Msg::Search } else { Msg::Edited });
            }
            0
        }
        WM_NOTIFY => {
            let hdr = &*(lp as *const NMHDR);
            if hdr.idFrom == ID_LIST as usize {
                match hdr.code {
                    NM_CUSTOMDRAW => return draw_list_item(&*(lp as *const NMLVCUSTOMDRAW)),
                    // The list would toggle a tick on its own on a click on the box and on any
                    // double-click. A click anywhere on a picture does it instead (Msg::Clicked),
                    // so only the space bar is left to the list.
                    LVN_ITEMCHANGING if !FILLING.get() => {
                        let nm = &*(lp as *const NMLISTVIEW);
                        if nm.uChanged & 0x8 != 0 && (nm.uNewState ^ nm.uOldState) & LVIS_STATEIMAGEMASK != 0 && GetKeyState(VK_SPACE) >= 0 {
                            return 1;
                        }
                    }
                    LVN_BEGINDRAG if !FILLING.get() && !DRAGGING.get() => {
                        let nm = &*(lp as *const NMLISTVIEW);
                        if nm.iItem >= 0 {
                            DRAGGING.set(true);
                            DRAG_OK.set(false);
                            SetCapture(hwnd);
                            push(Msg::DragStart(nm.iItem));
                        }
                    }
                    NM_CLICK => {
                        let nm = &*(lp as *const NMLISTVIEW);
                        if nm.iItem >= 0 {
                            push(Msg::Clicked(nm.iItem));
                        }
                    }
                    // Delete takes a file the user added by hand off the list (see `remove_from_list`).
                    LVN_KEYDOWN => {
                        // NMLVKEYDOWN: the key code (a WORD) follows the header.
                        let key = *((lp as *const NMHDR).add(1) as *const u16);
                        if key == VK_DELETE {
                            push(Msg::DeleteKey);
                        }
                    }
                    // Enter on the keyboard's choice does what a click does.
                    NM_RETURN => {
                        let item = SendMessageW(hdr.hwndFrom, 0x100C, usize::MAX, 0x2); // LVM_GETNEXTITEM, LVNI_SELECTED
                        if item >= 0 {
                            push(Msg::Clicked(item as i32));
                        }
                    }
                    _ => {}
                }
            }
            // A picture's card reaches past the rectangle the list repaints for it (frame, name
            // line), so a changed selection, focus or tick would leave the old frame half drawn
            // for a moment: repaint the whole list instead (double-buffered, no flicker).
            if hdr.code == LVN_ITEMCHANGED && hdr.idFrom == ID_LIST as usize && (*(lp as *const NMLISTVIEW)).uChanged & 0x8 != 0 {
                InvalidateRect(hdr.hwndFrom, std::ptr::null(), 0);
            }
            // Changes made by code (FILLING) are not the user's: queued, they would only be seen
            // after the code is done, and select_current would answer them forever.
            if hdr.code == LVN_ITEMCHANGED && hdr.idFrom == ID_LIST as usize && !FILLING.get() {
                let nm = &*(lp as *const NMLISTVIEW);
                if nm.uChanged & 0x8 != 0 {
                    push(Msg::ListChanged { item: nm.iItem, new: nm.uNewState, old: nm.uOldState });
                }
            }
            0
        }
        WM_CONTEXTMENU if wp as HWND == LIST_HWND.load(Ordering::Relaxed) && wp != 0 => {
            push(Msg::ContextMenu { x: (lp & 0xFFFF) as u16 as i16 as i32, y: ((lp >> 16) & 0xFFFF) as u16 as i16 as i32 });
            0
        }
        WM_THUMB => {
            push(Msg::Thumb(wp));
            0
        }
        WM_UPDATE_DONE => {
            push(Msg::Update);
            0
        }
        WM_DROPFILES => {
            let drop = wp as HANDLE;
            let n = DragQueryFileW(drop, 0xFFFF_FFFF, std::ptr::null_mut(), 0);
            let mut files = Vec::new();
            for i in 0..n {
                let mut buf = [0u16; 1024];
                let len = DragQueryFileW(drop, i, buf.as_mut_ptr(), buf.len() as u32);
                files.push(PathBuf::from(from_wide(&buf[..len as usize])));
            }
            DragFinish(drop);
            push(Msg::Dropped(files));
            0
        }
        WM_TIMER => {
            push(Msg::Timer(wp));
            0
        }
        WM_ERASEBKGND => {
            widgets::paint_window(hwnd, wp as HDC);
            1
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => widgets::field_color(wp as HDC),
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => widgets::label_color(wp as HDC, lp as HWND),
        WM_SETTINGCHANGE => {
            push(Msg::Theme);
            0
        }
        WM_CLOSE => {
            // Through the queue: a change still waiting to be applied is saved first.
            push(Msg::Command(ID_CLOSE));
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn move_playlist(items: &mut [String], value: &str, delta: i32) -> bool {
    let Some(index) = items.iter().position(|v| v.eq_ignore_ascii_case(value)) else { return false };
    let next = index as i64 + i64::from(delta);
    if !(0..items.len() as i64).contains(&next) { return false; }
    items.swap(index, next as usize);
    true
}

fn matches_filter(entry: &Entry, query: &str, kind: usize, favorites: &[String]) -> bool {
    let matches_kind = match kind {
        1 => entry.kind == Kind::Simulation,
        2 => entry.kind == Kind::Shader,
        3 => entry.kind == Kind::Video,
        4 => entry.kind == Kind::Image,
        5 => entry.kind == Kind::Gif,
        6 => entry.kind == Kind::Folder,
        7 => favorites.iter().any(|f| f.eq_ignore_ascii_case(&entry.value)),
        _ => true,
    };
    matches_kind && (query.is_empty() || entry.title.to_lowercase().contains(query) || entry.value.to_lowercase().contains(query))
}

// ---- the launcher -----------------------------------------------------------------------------

#[derive(Default)]
struct Controls {
    // Windmill tab.
    combos: Vec<(Field, HWND, Vec<f64>)>,
    show_progress: HWND,
    // Parkour runner rows (Look tab).
    parkour_speed: HWND,
    parkour_theme: HWND,
    parkour_seed: HWND,
    // Sound tab.
    sound: HWND,
    volume: HWND,
    instrument: HWND,
    only_free: HWND,
    only_focus: HWND,
    sound_yield: HWND,
    // Playlist row (left, above the pictures).
    playlist_minutes: HWND,
    shuffle: HWND,
    // Changing tab.
    fade: HWND,
    schedule: HWND,
    sched_time: [HWND; 2],
    sched_entry: [HWND; 2],
    /// The added folders, one row each (a list box).
    folders: HWND,
    remove_folder: HWND,
    // Look tab.
    fit: HWND,
    // System tab.
    battery: HWND,
    pause_covered: HWND,
    pause_remote: HWND,
    programs: HWND,
    static_native: HWND,
    mouse: HWND,
    hotkeys: HWND,
    language: HWND,
    design: HWND,
    updates: HWND,
    update_auto: HWND,
    update_previews: HWND,
    autostart: HWND,
    /// The desktop cat (her own process): on and off at once, not with "Apply".
    cat: HWND,
    cat_seen: Option<bool>,
    // Cat page.
    cat_coat: HWND,
    cat_size: HWND,
    cat_sens: HWND,
    cat_character: HWND,
    /// The choice at the first setup (sidebar), shown only until the program is installed.
    cat_setup: HWND,
    cat_play: HWND,
    cat_always: HWND,
    cat_menu: HWND,
    cat_name: HWND,
    portrait: HWND,
    cat_quality: HWND,
    cat_house: HWND,
    cat_primary: HWND,
    cat_push: HWND,
    cat_guests: HWND,
    cat_guest_freq: HWND,
    cat_dragon: HWND,
    cat_dragon_freq: HWND,
    cat_slide: HWND,
    cat_slide_freq: HWND,
    cat_slide_full: HWND,
    cat_companions: [HWND; 4],
    cat_hotkey: HWND,
    cat_capture: HWND,
    cat_ai_local: HWND,
    cat_ai_bubbles: HWND,
    cat_ai_vision: HWND,
    cat_ai_cloud: HWND,
    /// The buttons of "Right now" (same order as `cat_actions`).
    cat_buttons: Vec<HWND>,
}

const CDRF_SKIPDEFAULT: isize = 0x4;

/// The gallery draws its pictures and group headers itself (see `launcher_widgets`).
unsafe fn draw_list_item(cd: &NMLVCUSTOMDRAW) -> LRESULT {
    if widgets::plain() {
        return draw_list_item_plain(cd);
    }
    let nm = &cd.nmcd;
    let list = nm.hdr.hwndFrom;
    match nm.dwDrawStage {
        CDDS_PREPAINT | CDDS_ITEMPREPAINT if cd.dwItemType == LVCDI_GROUP => {
            let id = nm.dwItemSpec;
            let mut r = RECT { left: 0, top: LVGGR_HEADER, right: 0, bottom: 0 };
            SendMessageW(list, LVM_GETGROUPRECT, id, &mut r as *mut RECT as LPARAM);
            let folded = SendMessageW(list, LVM_GETGROUPSTATE, id, LVGS_COLLAPSED as LPARAM) as u32 & LVGS_COLLAPSED != 0;
            widgets::draw_group(list, nm.hdc, id, folded, r);
            CDRF_SKIPDEFAULT
        }
        CDDS_PREPAINT => CDRF_NOTIFYITEMDRAW,
        CDDS_ITEMPREPAINT => {
            widgets::draw_picture(list, nm.hdc, nm.dwItemSpec, PLAYLIST_MODE.get());
            CDRF_SKIPDEFAULT
        }
        _ => 0,
    }
}

/// High contrast: Windows draws the pictures; the picked ones get a frame in its highlight colour.
unsafe fn draw_list_item_plain(cd: &NMLVCUSTOMDRAW) -> LRESULT {
    let cd = &cd.nmcd;
    match cd.dwDrawStage {
        CDDS_PREPAINT => CDRF_NOTIFYITEMDRAW,
        // A group header (not a picture): only its text must stay readable on the dark list.
        CDDS_ITEMPREPAINT if (*(cd as *const NMCUSTOMDRAW as *const NMLVCUSTOMDRAW)).dwItemType == LVCDI_GROUP => {
            if crate::theme::dark(false) {
                SetTextColor(cd.hdc, crate::theme::TEXT);
                CDRF_NEWFONT
            } else {
                0
            }
        }
        CDDS_ITEMPREPAINT => CDRF_NOTIFYPOSTPAINT,
        CDDS_ITEMPOSTPAINT => {
            let state = SendMessageW(cd.hdr.hwndFrom, LVM_GETITEMSTATE, cd.dwItemSpec, (LVIS_SELECTED | LVIS_STATEIMAGEMASK) as LPARAM) as u32;
            let marked = if PLAYLIST_MODE.get() { (state & LVIS_STATEIMAGEMASK) >> 12 == 2 } else { state & LVIS_SELECTED != 0 };
            if marked {
                let r = cd.rc;
                let t = 4;
                let brush = GetSysColorBrush(COLOR_HIGHLIGHT);
                for side in [
                    RECT { left: r.left, top: r.top, right: r.right, bottom: r.top + t },
                    RECT { left: r.left, top: r.bottom - t, right: r.right, bottom: r.bottom },
                    RECT { left: r.left, top: r.top, right: r.left + t, bottom: r.bottom },
                    RECT { left: r.right - t, top: r.top, right: r.right, bottom: r.bottom },
                ] {
                    FillRect(cd.hdc, &side, brush);
                }
            }
            0
        }
        _ => 0,
    }
}

/// Where the update button stands.
#[derive(Clone, Debug, PartialEq)]
enum UpdateState {
    Idle,
    Checking,
    Current,
    Found(update::UpdateInfo),
    Failed(String),
    Downloading(String),
}

/// What a helper thread hands back.
enum UpdateDone {
    Checked(update::Checked),
    Downloaded(Result<PathBuf, String>),
}

/// The button's and the status line's text for a state.
fn update_texts(state: &UpdateState) -> (String, String, bool) {
    match state {
        UpdateState::Idle => (tr("Jetzt nach Updates sehen", "Look for updates now").into(), format!("{} {}", tr("Installiert:", "Installed:"), install::VERSION), true),
        UpdateState::Checking => (tr("Jetzt nach Updates sehen", "Look for updates now").into(), tr("Frage GitHub …", "Asking GitHub …").into(), false),
        UpdateState::Current => (tr("Jetzt nach Updates sehen", "Look for updates now").into(), format!("{} ({})", tr("Das ist die neueste Version", "This is the latest version"), install::VERSION), true),
        UpdateState::Found(info) => (format!("{} {} …", tr("Installieren:", "Install:"), info.version), format!("{} {} → {}", tr("Neue Version:", "New version:"), install::VERSION, info.version), true),
        UpdateState::Failed(e) => (tr("Nochmal versuchen", "Try again").into(), format!("{} {e}", tr("Ging nicht:", "Did not work:")), true),
        UpdateState::Downloading(v) => (format!("{} {} …", tr("Installieren:", "Install:"), v), tr("Wird geladen und geprüft …", "Downloading and checking …").into(), false),
    }
}

struct Launcher {
    hwnd: HWND,
    hinst: HINSTANCE,
    /// While a scrolling page is built: the window the controls go into and where its top left
    /// lies in the window's (96-dpi) pixels. Else 0 and (0, 0).
    parent: HWND,
    origin: (i32, i32),
    scale: f32,
    font: isize,
    refresh: u32,
    /// Settings as last loaded or saved; the fields not shown (seed) come from here.
    settings: Settings,
    theme_stamp: Option<std::time::SystemTime>,
    dirty: bool,
    /// "Look for updates now" / "Install version X …" and the line next to it.
    update_button: HWND,
    update_status: HWND,
    update_state: UpdateState,
    update_slot: Arc<Mutex<Option<UpdateDone>>>,
    entries: Vec<Entry>,
    visible: Vec<usize>,
    search: HWND,
    filter: HWND,
    list: HWND,
    /// Folded-in groups (keys of `library::group_of`), as last read from the list.
    collapsed: Vec<String>,
    /// The user's categories (working copy; saved with the other settings).
    categories: Vec<Category>,
    /// The single files the user added by hand (working copy; saved with the other settings).
    added_files: Vec<String>,
    /// A picture dragged from the list: the entry and the category header (group id) lit up.
    drag: Option<(usize, Option<i32>)>,
    /// The groups now in the list: key and id.
    groups: Vec<(String, i32)>,
    /// A search text is entered: the groups were opened for it, their state is not the user's.
    group_search: bool,
    images: isize,
    thumbs: thumbs::Shared,
    monitors: usize,
    monitor_devices: Vec<Vec<u16>>,
    /// The monitors as the chooser shows them: where each lies, and whether it is the main one.
    monitor_rects: Vec<(RECT, bool)>,
    /// The monitors are made up (the screenshot test): they are not compared with the real ones.
    fake_monitors: bool,
    /// Monitors: 0 the same everywhere, 1 each its own, 2 spanned.
    mode: u32,
    /// The monitor a click picks for while each has its own.
    target: usize,
    /// "One wallpaper" / "Playlist".
    mode_buttons: [HWND; 2],
    /// Interval and shuffle, shown instead of the monitor buttons for a playlist.
    playlist_row: Vec<HWND>,
    /// What a click on a picture does.
    list_hint: HWND,
    /// The chosen wallpaper of each monitor (one entry unless "each its own").
    picks: Vec<String>,
    /// Ticked entries: the playlist.
    playlist: Vec<String>,
    favorites: Vec<String>,
    favorite: HWND,
    move_buttons: [HWND; 2],
    last_preview: Option<String>,
    playlist_mode: bool,
    /// The windmill's rows on the look tab, and the note shown instead when it is not chosen.
    windmill_rows: Vec<HWND>,
    windmill_note: HWND,
    parkour_rows: Vec<HWND>,
    /// The side navigation, and the page shown.
    nav: Vec<HWND>,
    page: usize,
    title: HWND,
    subtitle: HWND,
    page_reset: HWND,
    /// The heading of the card with the windmill's (or the parkour runner's) options.
    look_title: HWND,
    /// The card behind the gallery (index into the window's cards).
    list_card: usize,
    head_font: isize,
    defaults: HWND,
    cat_stamp: Option<std::time::SystemTime>,
    /// The running wallpaper is another (older) program than this one: "Übernehmen" updates it.
    outdated: bool,
    pages: [Vec<HWND>; PAGES + 1],
    c: Controls,
    status: HWND,
    hint: HWND,
    start: HWND,
    stop: HWND,
    uninstall: HWND,
    note: Option<&'static str>,
}

/// For the screenshot test (`launcher_shots.rs`): the window is made without touching this
/// computer: off screen, never focused, with the built-in animations only.
#[cfg_attr(not(test), allow(dead_code))]
#[derive(Clone, Copy)]
struct Offscreen {
    dpi: i32,
    monitors: usize,
}

pub fn run() {
    unsafe {
        // One window per settings file (a test with WINDMILL_INI gets its own).
        let existing = if std::env::var_os("WINDMILL_INI").is_some() { 0 } else { FindWindowW(wide(CLASS).as_ptr(), std::ptr::null()) };
        if existing != 0 {
            ShowWindow(existing, SW_RESTORE);
            SetForegroundWindow(existing);
            return;
        }
        SetProcessDPIAware();
        CoInitializeEx(std::ptr::null_mut(), 0x2);
        let icc = INITCOMMONCONTROLSEX { dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_STANDARD_CLASSES | ICC_LISTVIEW_CLASSES };
        InitCommonControlsEx(&icc);
        SUPPRESS_COMMANDS.set(true);
        let created = Launcher::create(None);
        SUPPRESS_COMMANDS.set(false);
        let Some(mut l) = created else {
            message_box(0, tr("Das Einstellungsfenster konnte nicht geöffnet werden.", "The settings window could not be opened."), MB_OK | MB_ICONERROR);
            return;
        };
        l.update_check_on_open();
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, 0, 0, 0) > 0 {
            if IsDialogMessageW(l.hwnd, &mut msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            for m in QUEUE.with(|q| std::mem::take(&mut *q.borrow_mut())) {
                l.handle(m);
            }
            crate::launcher_preview::pump();
        }
        crate::launcher_preview::close();
        ImageList_Destroy(l.images);
    }
}

/// `Windmuehle.exe --deinstallieren`, the uninstall command of "Apps & Features".
pub fn uninstall_interactive() {
    if confirm_uninstall(0) {
        install::uninstall();
        message_box(0, tr("Die Windmühle wurde entfernt.", "The wallpaper was removed."), MB_OK | MB_ICONINFORMATION);
    }
}

fn confirm_uninstall(owner: HWND) -> bool {
    message_box(
        owner,
        tr(
            "Windmühle entfernen?\n\nDas Hintergrundbild wird beendet. Autostart, Startmenü-Eintrag, Einstellungen und das Programm werden gelöscht.",
            "Remove the wallpaper?\n\nIt is stopped. Autostart, Start menu entry, settings and the program are deleted.",
        ),
        MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
    ) == IDYES
}

/// What the context menu of the library list was asked on.
enum CtxTarget {
    /// A picture (index into `entries`).
    Entry(usize),
    /// The header of a user category (index into the categories).
    Header(usize),
    /// The header of an automatic group.
    AutoHeader,
    Empty,
}

const INPUT_CLASS: &str = "WindmillInputBox";

#[derive(Default)]
struct InputState {
    done: bool,
    result: Option<String>,
    edit: HWND,
}

thread_local! {
    static INPUT: RefCell<InputState> = RefCell::new(InputState::default());
}

unsafe extern "system" fn input_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND => {
            let (id, code) = ((wp & 0xFFFF) as u32, (wp >> 16) & 0xFFFF);
            if code == 0 && id == IDOK {
                let edit = INPUT.with(|s| s.borrow().edit);
                let mut buf = [0u16; 256];
                let n = GetWindowTextW(edit, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
                INPUT.with(|s| {
                    let mut s = s.borrow_mut();
                    s.result = Some(from_wide(&buf[..n]));
                    s.done = true;
                });
            } else if code == 0 && id == IDCANCEL {
                INPUT.with(|s| s.borrow_mut().done = true);
            }
            0
        }
        WM_CLOSE => {
            INPUT.with(|s| s.borrow_mut().done = true);
            0
        }
        WM_ERASEBKGND if crate::theme::dark(false) => {
            let mut rect = RECT::default();
            GetClientRect(hwnd, &mut rect);
            FillRect(wp as HDC, &rect, crate::theme::brush(false));
            1
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_CTLCOLORBTN | WM_CTLCOLORSTATIC if crate::theme::dark(false) => {
            crate::theme::control_color(wp as HDC, msg == WM_CTLCOLOREDIT)
        }
        WM_CTLCOLORSTATIC => {
            SetBkColor(wp as HDC, GetSysColor(COLOR_WINDOW));
            GetSysColorBrush(COLOR_WINDOW)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn message_box(owner: HWND, text: &str, flags: u32) -> i32 {
    unsafe { MessageBoxW(owner, wide(text).as_ptr(), wide("Windmühle").as_ptr(), flags) }
}

impl Launcher {
    unsafe fn create(offscreen: Option<Offscreen>) -> Option<Self> {
        let hinst = GetModuleHandleW(std::ptr::null());
        let class = wide(CLASS);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(window_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: desktop::make_icon(32),
            hCursor: LoadCursorW(0, 32512 as *const u16),
            hbrBackground: GetSysColorBrush(COLOR_WINDOW),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class.as_ptr(),
            hIconSm: desktop::make_icon(16),
        };
        RegisterClassExW(&wc);

        let screen = GetDC(0);
        let mut dpi = GetDeviceCaps(screen, LOGPIXELSX).max(96);
        ReleaseDC(0, screen);
        if let Some(o) = offscreen {
            dpi = o.dpi;
        }
        let scale = dpi as f32 / 96.0;
        let px = |v: i32| (v as f32 * scale).round() as i32;

        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        let mut r = RECT { left: 0, top: 0, right: px(WIDTH), bottom: px(HEIGHT) };
        AdjustWindowRectEx(&mut r, style, 0, WS_EX_CONTROLPARENT);
        let m = desktop::primary_monitor();
        let (w, h) = (r.width(), r.height());
        let title = format!("Windmühle – {}", tr("Einstellungen", "Settings"));
        let path = settings::path();
        // Take the stamp before loading so a concurrent write is picked up by the timer.
        let theme_stamp = settings::stamp(&path);
        let settings = Settings::load(&path);
        crate::theme::refresh(settings.design);
        let (mut x, mut y) = (m.left + (m.width() - w) / 2, m.top + (m.height() - h) / 2);
        let mut ex = WS_EX_CONTROLPARENT;
        if offscreen.is_some() {
            (x, y) = (-32000, -32000);
            ex |= WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        }
        let hwnd = CreateWindowExW(ex, class.as_ptr(), wide(&title).as_ptr(), style, x, y, w, h, 0, 0, hinst, std::ptr::null_mut());
        if hwnd == 0 {
            return None;
        }
        crate::theme::title_bar(hwnd);
        DragAcceptFiles(hwnd, 1);
        let face = wide("Segoe UI");
        let font = |pt: i32, weight: i32| CreateFontW(-(pt * dpi + 36) / 72, 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr());
        let (entries, detected_monitors) = match offscreen {
            // No look into Steam's registry key or the Start menu: only what is built in.
            Some(o) => {
                let builtins = library::BUILTINS.iter().filter_map(|b| library::find(&[], b.0)).collect();
                // Made-up arrangements: side by side; with three, a portrait one on the left of the
                // main one and a lower one on its right.
                let r = |l: i32, t: i32, rr: i32, b: i32| RECT { left: l, top: t, right: rr, bottom: b };
                let rects = match o.monitors {
                    0 | 1 => vec![r(0, 0, 1920, 1080)],
                    2 => vec![r(0, 0, 1920, 1080), r(1920, 0, 3840, 1080)],
                    _ => vec![r(0, 0, 2560, 1440), r(-1080, -300, 0, 1620), r(2560, 240, 4480, 1320)],
                };
                (builtins, rects.into_iter().enumerate().map(|(i, rect)| desktop::Monitor { rect, device: Vec::new(), primary: i == 0 }).collect::<Vec<_>>())
            }
            None => (library::scan(&settings), desktop::monitors()),
        };
        let mut l = Launcher {
            hwnd,
            hinst,
            parent: 0,
            origin: (0, 0),
            scale,
            font: font(9, FW_NORMAL),
            refresh: desktop::display_info().1,
            settings,
            theme_stamp,
            dirty: false,
            update_button: 0,
            update_status: 0,
            update_state: UpdateState::Idle,
            update_slot: Arc::new(Mutex::new(None)),
            entries,
            visible: Vec::new(),
            search: 0,
            filter: 0,
            list: 0,
            collapsed: Vec::new(),
            categories: Vec::new(),
            added_files: Vec::new(),
            drag: None,
            groups: Vec::new(),
            group_search: false,
            images: 0,
            thumbs: Arc::new(Mutex::new(Vec::new())),
            monitors: detected_monitors.len().max(1),
            monitor_devices: detected_monitors.iter().map(|m| m.device.clone()).collect(),
            monitor_rects: detected_monitors.iter().map(|m| (m.rect, m.primary)).collect(),
            fake_monitors: offscreen.is_some(),
            mode: 0,
            target: 0,
            mode_buttons: [0; 2],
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
            nav: Vec::new(),
            page: 0,
            title: 0,
            subtitle: 0,
            page_reset: 0,
            look_title: 0,
            list_card: 0,
            head_font: font(10, FW_SEMIBOLD),
            defaults: 0,
            cat_stamp: None,
            outdated: outdated(),
            pages: Default::default(),
            c: Controls::default(),
            status: 0,
            hint: 0,
            start: 0,
            stop: 0,
            uninstall: 0,
            note: None,
        };
        l.build(font(15, FW_SEMIBOLD));
        let autostart = !install::is_installed() || install::autostart_for(&install::installed_exe());
        let s = l.settings.clone();
        l.show(&s);
        SendMessageW(l.c.autostart, BM_SETCHECK, autostart as usize, 0);
        l.refresh_status();
        // For screenshots of the other pages: WINDMILL_TAB=1..5.
        let page = std::env::var("WINDMILL_TAB").ok().and_then(|v| v.parse::<usize>().ok()).unwrap_or(0).min(PAGES - 1);
        l.select_page(page);
        l.apply_theme();
        if offscreen.is_some() {
            ShowWindow(hwnd, 8); // SW_SHOWNA: drawable, but not activated
            return Some(l);
        }
        SetTimer(hwnd, TIMER_REFRESH, 1000, std::ptr::null());
        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);
        SetFocus(l.start);
        thumbs::spawn(l.entries.clone(), 0, hwnd, l.thumbs.clone(), l.settings.clone());
        Some(l)
    }

    fn px(&self, v: i32) -> i32 {
        (v as f32 * self.scale).round() as i32
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn control_ex(&self, ex: u32, class: &str, text: &str, style: u32, x: i32, y: i32, w: i32, h: i32, id: u32) -> HWND {
        let style = if class == "COMBOBOX" { style | widgets::OWNER_DRAW_COMBO } else { style };
        let parent = if self.parent != 0 { self.parent } else { self.hwnd };
        let c = CreateWindowExW(ex, wide(class).as_ptr(), wide(text).as_ptr(), WS_CHILD | WS_VISIBLE | style, self.px(x - self.origin.0), self.px(y - self.origin.1), self.px(w), self.px(h), parent, id as HMENU, self.hinst, std::ptr::null_mut());
        SendMessageW(c, WM_SETFONT, self.font as WPARAM, 1);
        c
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn control(&self, class: &str, text: &str, style: u32, x: i32, y: i32, w: i32, h: i32, id: u32) -> HWND {
        self.control_ex(0, class, text, style, x, y, w, h, id)
    }

    // ---- the small widget layer: what a page is made of ------------------------------------------

    /// A plain text on `page`.
    #[allow(clippy::too_many_arguments)]
    unsafe fn text_on(&mut self, page: usize, text: &str, x: i32, y: i32, w: i32, h: i32, surface: Surface, role: Role) -> HWND {
        let c = self.control("STATIC", text, SS_LEFT | SS_NOPREFIX, x, y, w, h, 0);
        widgets::label(c, surface, role);
        self.pages[page].push(c);
        c
    }

    /// A card behind a group of settings, with its heading (returned).
    unsafe fn card(&mut self, page: usize, x: i32, y: i32, w: i32, h: i32, title: &str) -> HWND {
        let rect = RECT { left: self.px(x), top: self.px(y), right: self.px(x + w), bottom: self.px(y + h) };
        widgets::CHROME.with(|c| c.borrow_mut().cards.push((page, rect)));
        if title.is_empty() {
            return 0;
        }
        let t = self.text_on(page, title, x + 16, y + 12, w - 32, 22, Surface::Card, Role::Text);
        SendMessageW(t, WM_SETFONT, self.head_font as WPARAM, 1);
        t
    }

    /// A drop-down list.
    #[allow(clippy::too_many_arguments)]
    unsafe fn combo(&mut self, page: usize, x: i32, y: i32, w: i32, items: &[String], id: u32, surface: Surface) -> HWND {
        let c = self.control("COMBOBOX", "", CBS_DROPDOWNLIST | WS_VSCROLL | WS_TABSTOP, x, y, w, 300, id);
        SendMessageW(c, CB_SETMINVISIBLE, 12, 0);
        SendMessageW(c, 0x0153, usize::MAX, self.px(COMBO_H - 4) as LPARAM); // CB_SETITEMHEIGHT of the field
        for t in items {
            SendMessageW(c, CB_ADDSTRING, 0, wide(t).as_ptr() as LPARAM);
        }
        widgets::dress(c, Widget::Combo, surface);
        self.pages[page].push(c);
        c
    }

    /// A setting on a card: its name on the left, its drop-down list on the right.
    #[allow(clippy::too_many_arguments)]
    unsafe fn field(&mut self, page: usize, x: i32, y: i32, w: i32, label_w: i32, label: &str, items: &[String], id: u32) -> HWND {
        self.text_on(page, label, x, y + 5, label_w - 8, 20, Surface::Card, Role::Text);
        self.combo(page, x + label_w, y, w - label_w, items, id, Surface::Card)
    }

    /// An on/off switch with its text.
    #[allow(clippy::too_many_arguments)]
    unsafe fn switch(&mut self, page: usize, x: i32, y: i32, w: i32, h: i32, text: &str, id: u32, surface: Surface) -> HWND {
        let c = self.control("BUTTON", text, BS_AUTOCHECKBOX | WS_TABSTOP, x, y, w, h, id);
        widgets::dress(c, Widget::Toggle, surface);
        self.pages[page].push(c);
        c
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn button(&mut self, page: usize, text: &str, x: i32, y: i32, w: i32, h: i32, id: u32, widget: Widget, surface: Surface) -> HWND {
        let style = WS_TABSTOP | if widget == Widget::Primary { BS_DEFPUSHBUTTON } else { BS_PUSHBUTTON };
        let c = self.control("BUTTON", text, style, x, y, w, h, id);
        widgets::dress(c, widget, surface);
        self.pages[page].push(c);
        c
    }

    /// A one-line text field in a box of the given size (the box is drawn by the window).
    #[allow(clippy::too_many_arguments)]
    unsafe fn edit(&mut self, page: usize, x: i32, y: i32, w: i32, id: u32, surface: Surface) -> HWND {
        let c = self.control("EDIT", "", ES_AUTOHSCROLL | WS_TABSTOP, x + 8, y + 5, w - 16, 18, id);
        widgets::CHROME.with(|ch| ch.borrow_mut().boxed.push((c, surface)));
        self.pages[page].push(c);
        c
    }

    unsafe fn build(&mut self, title_font: isize) {
        widgets::CHROME.with(|c| {
            let mut c = c.borrow_mut();
            *c = widgets::Chrome { scale: self.scale, sidebar: self.px(SIDEBAR), footer: self.px(FOOTER), ..Default::default() };
        });
        // The same on every page: the sidebar, the header and the footer.
        let (side, win) = (Surface::Sidebar, Surface::Window);
        let name = self.text_on(GLOBAL, "Windmühle", 20, 20, SIDEBAR - 30, 30, side, Role::Text);
        SendMessageW(name, WM_SETFONT, title_font as WPARAM, 1);
        self.text_on(GLOBAL, &format!("Version {}", install::VERSION), 22, 52, SIDEBAR - 30, 18, side, Role::Dim);
        for (i, (label, symbol)) in nav_items().into_iter().enumerate() {
            let style = BS_AUTORADIOBUTTON | BS_PUSHLIKE | WS_TABSTOP | if i == 0 { WS_GROUP } else { 0 };
            let b = self.control("BUTTON", label, style, 10, 92 + i as i32 * 42, SIDEBAR - 20, 38, ID_NAV + i as u32);
            widgets::dress(b, Widget::Nav(symbol), side);
            self.nav.push(b);
        }
        self.hint = self.text_on(GLOBAL, "", 18, HEIGHT - 112, SIDEBAR - 32, 98, side, Role::Dim);
        self.c.autostart = self.switch(GLOBAL, 12, HEIGHT - 266, SIDEBAR - 24, 46, tr("Mit Windows starten", "Start with Windows"), ID_AUTOSTART, side);
        self.text_on(GLOBAL, tr("Zeigt den Hintergrund bei der Anmeldung.", "Show your wallpaper at sign-in."), 12, HEIGHT - 218, SIDEBAR - 24, 46, side, Role::Dim);
        // First setup also offers the desktop cat (available later on the cat page).
        self.c.cat_setup = self.switch(GLOBAL, 12, HEIGHT - 166, SIDEBAR - 24, 46, tr("Katze auf dem Desktop", "Cat on the desktop"), ID_CAT_SETUP, side);
        self.title = self.text_on(GLOBAL, "", X, 16, CW - 200, 32, win, Role::Text);
        SendMessageW(self.title, WM_SETFONT, title_font as WPARAM, 1);
        self.subtitle = self.text_on(GLOBAL, "", X, 50, CW, 22, win, Role::Dim);
        self.page_reset = self.button(GLOBAL, tr("Abschnitt zurücksetzen …", "Reset section …"), X + CW - 190, 18, 190, 30, ID_PAGE_DEFAULTS, Widget::Button, win);

        self.build_wallpaper();
        self.build_look();
        self.build_sound();
        self.build_changing();
        self.build_cat();
        self.build_system();

        self.status = self.text_on(GLOBAL, "", X, FOOTER + 13, 396, 38, win, Role::Text);
        self.stop = self.button(GLOBAL, tr("Hintergrund beenden", "Stop wallpaper"), X + CW - 130 - 8 - 170, FOOTER + 13, 170, 34, ID_STOP, Widget::Button, win);
        self.start = self.button(GLOBAL, tr("Starten", "Start"), X + CW - 130, FOOTER + 13, 130, 34, ID_START, Widget::Primary, win);
    }

    /// The gallery of everything that can be shown, and how it is shown.
    unsafe fn build_wallpaper(&mut self) {
        let (p, win) = (PAGE_WALLPAPER, Surface::Window);
        let toggle = BS_RADIOBUTTON | BS_PUSHLIKE | WS_TABSTOP;
        for (k, (label, id, x, w)) in [(tr("Ein Hintergrund", "One wallpaper"), ID_MODE_ONE, X, 150), (tr("Playlist (wechselt ab)", "Playlist (takes turns)"), ID_MODE_PLAYLIST, X + 154, 176)].into_iter().enumerate() {
            let b = self.control("BUTTON", label, toggle | if k == 0 { WS_GROUP } else { 0 }, x, TOP, w, 30, id);
            widgets::dress(b, Widget::Segment, win);
            self.mode_buttons[k] = b;
            self.pages[p].push(b);
        }
        // Search and type, on the right of the first row.
        // (An empty label before a field names it for screen readers.)
        self.text_on(p, tr("Suchen", "Search"), X + 348, TOP, 0, 0, win, Role::Text);
        self.search = self.edit(p, X + 348, TOP + 1, 216, ID_SEARCH, win);
        SendMessageW(self.search, 0x1501, 1, wide(tr("Suchen …", "Search …")).as_ptr() as LPARAM); // EM_SETCUEBANNER
        self.text_on(p, tr("Typ", "Type"), X + 576, TOP, 0, 0, win, Role::Text);
        let kinds: Vec<String> = [tr("Alle Typen", "All types"), tr("Simulationen", "Simulations"), tr("Shader", "Shaders"), tr("Videos", "Videos"), tr("Bilder", "Images"), tr("GIF", "GIF"), tr("Diashows", "Slide shows"), tr("Favoriten", "Favorites")].iter().map(|s| s.to_string()).collect();
        self.filter = self.combo(p, X + 576, TOP + 1, CW - 576, &kinds, ID_FILTER, win);
        SendMessageW(self.filter, CB_SETCURSEL, 0, 0);

        // Second row, for a playlist only: interval and order. (With one wallpaper the monitor is
        // asked after a click on a picture, see `launcher_monitors`.)
        let row = TOP + 38;
        let lab = self.text_on(p, tr("Wechsel", "Change"), X, row + 5, 60, 20, win, Role::Text);
        let mins: Vec<String> = PLAYLIST_MINUTES.iter().map(|&m| minutes_short(m)).collect();
        self.c.playlist_minutes = self.combo(p, X + 64, row, 170, &mins, ID_OTHER, win);
        self.c.shuffle = self.switch(p, X + 252, row, 250, 28, tr("Zufällige Reihenfolge", "Random order"), ID_OTHER, win);
        self.move_buttons[0] = self.button(p, tr("Hoch", "Move up"), X + CW - 190, row, 92, 28, ID_MOVE_UP, Widget::Button, win);
        self.move_buttons[1] = self.button(p, tr("Runter", "Move down"), X + CW - 94, row, 94, 28, ID_MOVE_DOWN, Widget::Button, win);
        self.playlist_row = vec![lab, self.c.playlist_minutes, self.c.shuffle];

        // What a click does stands where the other pages have their subtitle.
        self.list_hint = self.text_on(p, "", X, 50, CW, 22, win, Role::Dim);

        // The pictures: on a card whose top depends on the rows above it (see `layout_wallpaper`).
        let rect = RECT::default();
        widgets::CHROME.with(|c| c.borrow_mut().cards.push((p, rect)));
        self.list_card = widgets::CHROME.with(|c| c.borrow().cards.len() - 1);
        self.list = self.control("SysListView32", "", LVS_ICON | LVS_SINGLESEL | LVS_SHOWSELALWAYS | LVS_AUTOARRANGE | WS_TABSTOP | WS_GROUP, X + 8, TOP + 80, CW - 16, 300, ID_LIST);
        self.pages[p].push(self.list);
        LIST_HWND.store(self.list, Ordering::Relaxed);
        SendMessageW(self.list, LVM_SETEXTENDEDLISTVIEWSTYLE, LVS_EX_DOUBLEBUFFER as usize, LVS_EX_DOUBLEBUFFER as isize);
        widgets::track_gallery(self.list);
        let (pw, ph) = (self.px(PICTURE_W), self.px(PICTURE_H));
        widgets::PICTURE.set((pw, ph));
        self.images = ImageList_Create(pw, ph, ILC_COLOR32, 64, 32);
        SendMessageW(self.list, LVM_SETIMAGELIST, 0, self.images);
        let spacing = ((pw + self.px(26)) & 0xFFFF) | ((ph + self.px(46)) << 16);
        SendMessageW(self.list, LVM_SETICONSPACING, 0, spacing as isize);

        let by = BOTTOM_ROW;
        self.button(p, tr("Andere Datei …", "Other file …"), X, by, 150, 30, ID_ADD_FILE, Widget::Button, win);
        self.button(p, tr("Live-Vorschau …", "Live preview …"), X + 158, by, 150, 30, ID_PREVIEW, Widget::Button, win);
        // The same button as under "Own folders" on the page "Changing": a folder is a library source too.
        self.button(p, tr("Ordner hinzufügen …", "Add folder …"), X + 316, by, 180, 30, ID_ADD_FOLDER, Widget::Button, win);
        self.favorite = self.switch(p, X + CW - 200, by, 200, 30, tr("Favorit", "Favorite"), ID_FAVORITE, win);
    }

    /// How videos, pictures and animations are shown; the windmill's own options.
    unsafe fn build_look(&mut self) {
        let p = PAGE_LOOK;
        let (x1, x2, w) = (X + 16, X + 16 + 344, 328);
        self.card(p, X, TOP, CW, 92, tr("Für alle Hintergründe", "For every wallpaper"));
        let fits: Vec<String> = [tr("Füllen (Ränder abschneiden)", "Fill (crop the edges)"), tr("Einpassen (ganzes Bild)", "Fit (whole picture)")].iter().map(|s| s.to_string()).collect();
        self.c.fit = self.field(p, x1, TOP + 44, w, 130, tr("Videos und Bilder", "Videos and pictures"), &fits, ID_OTHER);
        // The frame rate is for every animation (windmill, simulations, shaders); videos keep their own.
        let fps_index = FIELDS.iter().position(|f| *f == Field::Fps).unwrap_or(0);
        let c = self.field(p, x2, TOP + 44, w, 130, tr("Bildrate", "Frame rate"), &[], ID_FIELD + fps_index as u32);
        self.c.combos.push((Field::Fps, c, Vec::new()));

        let y = TOP + 104;
        self.look_title = self.card(p, X, y, CW, 276, tr("Windmühle", "Windmill"));
        let before = self.pages[p].len();
        let rest: Vec<(usize, Field)> = FIELDS.iter().copied().enumerate().filter(|(_, f)| *f != Field::Fps).collect();
        for (n, (k, f)) in rest.into_iter().enumerate() {
            let (x, row) = if n < 5 { (x1, n as i32) } else { (x2, n as i32 - 5) };
            let c = self.field(p, x, y + 44 + row * ROW_H, w, 130, f.label(), &[], ID_FIELD + k as u32);
            self.c.combos.push((f, c, Vec::new()));
        }
        self.c.show_progress = self.switch(p, x1, y + 44 + 5 * ROW_H, CW - 32, 28, tr("Fortschritt anzeigen (Punkte wachsen mit jedem Treffer)", "Show progress (points grow with every hit)"), ID_OTHER, Surface::Card);
        self.windmill_rows = self.pages[p][before..].to_vec();
        self.windmill_note = self.text_on(
            p,
            tr("Die Windmühle hat hier viele eigene Einstellungen. Sie erscheinen, sobald du sie im Hintergrund wählst.", "The windmill has many settings of its own here. They appear as soon as you choose it as the wallpaper."),
            x1,
            y + 48,
            CW - 32,
            40,
            Surface::Card,
            Role::Dim,
        );
        // The parkour runner's own rows (same place as the windmill's, shown while it is chosen).
        let before = self.pages[p].len();
        let speeds: Vec<String> = [tr("Langsam", "Slow"), tr("Normal", "Normal"), tr("Schnell", "Fast")].iter().map(|s| s.to_string()).collect();
        self.c.parkour_speed = self.field(p, x1, y + 44, w, 130, tr("Tempo", "Speed"), &speeds, ID_OTHER);
        let themes: Vec<String> = [tr("Automatisch", "Automatic"), tr("Dämmerung", "Dusk"), tr("Nacht", "Night"), tr("Sonnenaufgang", "Sunrise")].iter().map(|s| s.to_string()).collect();
        self.c.parkour_theme = self.field(p, x1, y + 44 + ROW_H, w, 130, tr("Thema", "Theme"), &themes, ID_OTHER);
        self.text_on(p, tr("Strecke (Zahl)", "Course (number)"), x1, y + 49 + 2 * ROW_H, 122, 20, Surface::Card, Role::Text);
        self.c.parkour_seed = self.edit(p, x1 + 130, y + 44 + 2 * ROW_H, 198, ID_OTHER, Surface::Card);
        self.text_on(p, tr("Leer: bei jedem Start eine neue Strecke. Mit einer Zahl läuft sie immer gleich.", "Empty: a new course at every start. With a number the run always repeats."), x1, y + 50 + 3 * ROW_H, CW - 32, 40, Surface::Card, Role::Dim);
        self.parkour_rows = self.pages[p][before..].to_vec();
    }

    unsafe fn build_sound(&mut self) {
        let p = PAGE_SOUND;
        let (x, w) = (X + 16, CW - 32);
        self.card(p, X, TOP, CW, 168, tr("Ton", "Sound"));
        self.c.sound = self.switch(p, x, TOP + 40, w, 28, tr("Ton an (Videos mit Tonspur, Töne der Windmühle)", "Sound on (videos with sound, the windmill's notes)"), ID_SOUND, Surface::Card);
        let vols: Vec<String> = VOLUMES.iter().map(|v| format!("{v} %")).collect();
        self.c.volume = self.field(p, x, TOP + 78, 460, 160, tr("Lautstärke", "Volume"), &vols, ID_OTHER);
        let instruments: Vec<String> = [tr("Zupfen", "Pluck"), tr("Glocke", "Bell"), "Marimba", tr("Klick", "Click")].iter().map(|s| s.to_string()).collect();
        self.c.instrument = self.field(p, x, TOP + 78 + ROW_H, 460, 160, tr("Klang der Windmühle", "Windmill sound"), &instruments, ID_OTHER);
        let y = TOP + 180;
        self.card(p, X, y, CW, 216, tr("Ton nur, wenn …", "Sound only when …"));
        self.c.only_free = self.switch(p, x, y + 40, w, 28, tr("… kein Fenster offen ist (freier Desktop)", "… no window is open (free desktop)"), ID_OTHER, Surface::Card);
        self.c.only_focus = self.switch(p, x, y + 74, w, 28, tr("… der Desktop im Vordergrund ist", "… the desktop is in front"), ID_OTHER, Surface::Card);
        self.c.sound_yield = self.switch(p, x, y + 108, w, 28, tr("… kein anderes Programm Ton abspielt", "… no other program plays sound"), ID_OTHER, Surface::Card);
        self.text_on(
            p,
            tr(
                "Bei Vollbild, Sperre, Pause und verdecktem Desktop ist es ohnehin still. Strg+Alt+M schaltet stumm.",
                "Full screen, lock, pause and a covered desktop are silent anyway. Ctrl+Alt+M mutes.",
            ),
            x,
            y + 152,
            w,
            44,
            Surface::Card,
            Role::Dim,
        );
    }

    unsafe fn build_changing(&mut self) {
        let p = PAGE_CHANGING;
        let (x, w) = (X + 16, CW - 32);
        self.card(p, X, TOP, CW, 92, tr("Überblenden", "Crossfade"));
        let fades: Vec<String> = FADES.iter().map(|&f| if f == 0.0 { tr("Hart (kein Überblenden)", "Cut (no crossfade)").into() } else { format!("{} s", number(f as f64)) }).collect();
        self.c.fade = self.field(p, x, TOP + 44, 460, 160, tr("Beim Wechsel", "When changing"), &fades, ID_OTHER);

        let y = TOP + 104;
        self.card(p, X, y, CW, 180, tr("Zeitplan", "Schedule"));
        self.c.schedule = self.switch(p, x, y + 38, w, 28, tr("Ab dieser Uhrzeit diesen Hintergrund zeigen", "From this time show this wallpaper"), ID_SCHEDULE, Surface::Card);
        for k in 0..2 {
            let row = y + 76 + k as i32 * 36;
            let e = self.edit(p, x, row, 72, 0, Surface::Card);
            SetWindowTextW(e, wide(if k == 0 { "07:00" } else { "20:00" }).as_ptr());
            let c = self.combo(p, x + 84, row, w - 84, &[], ID_OTHER, Surface::Card);
            self.c.sched_time[k] = e;
            self.c.sched_entry[k] = c;
        }
        self.text_on(p, tr("Ein Zeitplan geht vor Playlist und Auswahl.", "A schedule comes before the playlist and the choice."), x, y + 150, w, 22, Surface::Card, Role::Dim);

        // The added folders: one row each, with "Add" and "Remove" under the list.
        let y = TOP + 296;
        self.card(p, X, y, CW, 184, tr("Eigene Ordner", "Own folders"));
        self.c.folders = self.control("LISTBOX", "", LBS_NOTIFY | LBS_NOINTEGRALHEIGHT | WS_VSCROLL | WS_TABSTOP, x + 8, y + 44, w - 16, 52, ID_FOLDERS);
        widgets::CHROME.with(|c| c.borrow_mut().boxed.push((self.c.folders, Surface::Card)));
        self.pages[p].push(self.c.folders);
        self.button(p, tr("Ordner hinzufügen …", "Add folder …"), x, y + 108, 170, 30, ID_ADD_FOLDER, Widget::Button, Surface::Card);
        self.c.remove_folder = self.button(p, tr("Ordner entfernen", "Remove folder"), x + 178, y + 108, 150, 30, ID_REMOVE_FOLDER, Widget::Button, Surface::Card);
        self.text_on(
            p,
            tr(
                "Jeder Ordner erscheint auch als Diashow. Entfernen nimmt ihn nur aus der Liste, gelöscht wird nichts.",
                "Every folder also appears as a slide show. Remove only takes it off the list; nothing is deleted.",
            ),
            x,
            y + 146,
            w,
            34,
            Surface::Card,
            Role::Dim,
        );
    }

    /// A card of the scrolling cat page, with its heading (the area paints it, see `launcher_scroll`).
    unsafe fn scroll_card(&mut self, y: i32, x: i32, w: i32, h: i32, title: &str) {
        launcher_scroll::add_card(RECT { left: self.px(x - X), top: self.px(y - TOP), right: self.px(x - X + w), bottom: self.px(y - TOP + h) });
        if !title.is_empty() {
            let t = self.text_on(PAGE_CAT, title, x + 16, y + 12, w - 32, 22, Surface::Card, Role::Text);
            SendMessageW(t, WM_SETFONT, self.head_font as WPARAM, 1);
        }
    }

    /// A switch with a drop-down list on its right (how often, while it is on).
    unsafe fn switch_with_levels(&mut self, y: i32, text: &str, id: u32, levels: &[(&str, &str)], level_id: u32) -> (HWND, HWND) {
        let x = X + 16;
        let sw = self.switch(PAGE_CAT, x, y, 392, 28, text, id, Surface::Card);
        let items: Vec<String> = levels.iter().map(|(de, en)| tr(de, en).to_string()).collect();
        let c = self.combo(PAGE_CAT, x + 412, y, CW - 32 - 412, &items, level_id, Surface::Card);
        (sw, c)
    }

    /// The cat on the desktop: everything her menu sets, in cards, and what she can be asked to
    /// do right now. What is saved here goes to her own file (`katze.ini`), which the running cat
    /// reads again by itself; the buttons ask her directly. The page is longer than the window,
    /// so it scrolls (`launcher_scroll`).
    unsafe fn build_cat(&mut self) {
        let (p, card) = (PAGE_CAT, Surface::Card);
        let (x, w) = (X + 16, CW - 32);
        let area = launcher_scroll::create(self.hwnd, self.px(X), self.px(TOP), self.px(CW + 16), self.px(FOOTER - 6 - TOP), self.scale);
        self.pages[p].push(area);
        self.parent = area;
        self.origin = (X, TOP);
        let on_off = tr("Aus und An gelten sofort.", "Off and on apply at once.");

        // Presence.
        let mut y = TOP;
        self.scroll_card(y, X, CW, 172, tr("Anwesenheit", "Presence"));
        self.c.cat = self.switch(p, x, y + 38, w, 28, tr("Katze auf dem Desktop", "Cat on the desktop"), ID_CAT, card);
        self.c.cat_house = self.switch(p, x, y + 72, w, 28, tr("Im Katzenhaus wohnen", "Live in the cat house"), ID_CAT_HOUSE, card);
        self.c.cat_primary = self.switch(p, x, y + 106, w, 28, tr("Nur auf dem Hauptmonitor", "Main monitor only"), ID_CAT_PRIMARY, card);
        self.text_on(p, &format!("{} {on_off}", tr("Sie geht über den Bildschirm, sitzt auf Fenstern und spielt.", "She walks over the screen, sits on windows and plays.")), x, y + 142, w, 22, card, Role::Dim);
        y += 184;

        // What she can be asked to do now.
        self.scroll_card(y, X, CW, 200, tr("Jetzt gerade", "Right now"));
        let (bw, gap) = ((w - 3 * 12) / 4, 12);
        self.c.cat_buttons.clear();
        for (k, (de, en, _)) in cat_actions().iter().enumerate() {
            let (col, row) = ((k % 4) as i32, (k / 4) as i32);
            let b = self.button(p, tr(de, en), x + col * (bw + gap), y + 40 + row * 38, bw, 30, ID_CAT_DO + k as u32, Widget::Button, card);
            self.c.cat_buttons.push(b);
        }
        self.text_on(p, tr("Das geht, solange sie auf dem Desktop ist. Spielzeug liegt dann auf dem Bildschirm.", "These work while she is on the desktop. Toys then appear on the screen."), x, y + 160, w, 34, card, Role::Dim);
        y += 212;

        // Looks.
        self.scroll_card(y, X, 468, 164, tr("Aussehen", "Looks"));
        let coats: Vec<String> = windmill_cat::coat::COATS.iter().map(|c| tr(c.name_de, c.name_en).to_string()).collect();
        self.c.cat_coat = self.field(p, x, y + 44, 436, 150, tr("Fell", "Coat"), &coats, ID_CAT_COAT);
        let sizes: Vec<String> = CAT_SIZES.iter().map(|(de, en)| tr(de, en).to_string()).collect();
        self.c.cat_size = self.field(p, x, y + 44 + ROW_H, 436, 150, tr("Größe", "Size"), &sizes, ID_CAT_SIZE);
        let quality: Vec<String> = CAT_QUALITY.iter().map(|(de, en)| tr(de, en).to_string()).collect();
        self.c.cat_quality = self.field(p, x, y + 44 + 2 * ROW_H, 436, 150, tr("Bildrate", "Frame rate"), &quality, ID_CAT_QUALITY);
        self.scroll_card(y, X + 480, CW - 480, 164, "");
        self.c.portrait = self.control("STATIC", "", SS_LEFT, X + 496, y + 12, CW - 480 - 32, 100, 0);
        widgets::dress(self.c.portrait, Widget::Portrait, card);
        self.pages[p].push(self.c.portrait);
        self.c.cat_name = self.text_on(p, "", X + 496, y + 124, CW - 480 - 32, 24, card, Role::Text);
        y += 176;

        // Character and behaviour.
        self.scroll_card(y, X, CW, 190, tr("Charakter und Verhalten", "Personality and behaviour"));
        let characters: Vec<String> = Character::ALL.iter().map(|c| tr(character_label(*c).0, character_label(*c).1).to_string()).collect();
        self.c.cat_character = self.field(p, x, y + 44, 440, 150, tr("Charakter", "Personality"), &characters, ID_CAT_CHARACTER);
        let sens: Vec<String> = CAT_SENSITIVITY.iter().map(|(_, de, en)| tr(de, en).to_string()).collect();
        self.c.cat_sens = self.field(p, x, y + 44 + ROW_H, 440, 150, tr("Empfindlichkeit", "Sensitivity"), &sens, ID_CAT_SENS);
        self.c.cat_push = self.switch(p, x, y + 124, w, 28, tr("Katze darf den Mauszeiger schubsen", "The cat may push the mouse pointer"), ID_CAT_PUSH, card);
        self.text_on(p, tr("Selten und nur ein Stück, nie beim Klicken, Tippen oder Spielen.", "Rarely and only a little, never while you click, type or play."), x, y + 156, w, 22, card, Role::Dim);
        y += 202;

        // Visitors.
        self.scroll_card(y, X, CW, 192, tr("Besuch", "Visitors"));
        (self.c.cat_guests, self.c.cat_guest_freq) = self.switch_with_levels(y + 40, tr("Besuch von anderen Katzen und Tieren", "Visits from other cats and animals"), ID_CAT_GUESTS, &CAT_GUEST_FREQ, ID_CAT_GUEST_FREQ);
        (self.c.cat_dragon, self.c.cat_dragon_freq) = self.switch_with_levels(y + 76, tr("Seltener Drachenbesuch", "Rare dragon visits"), ID_CAT_DRAGON, &CAT_DRAGON_FREQ, ID_CAT_DRAGON_FREQ);
        (self.c.cat_slide, self.c.cat_slide_freq) = self.switch_with_levels(y + 112, tr("Katzen-Rutsche über den Bildschirm", "Cat slide down the screen"), ID_CAT_SLIDE, &CAT_SLIDE_FREQ, ID_CAT_SLIDE_FREQ);
        self.c.cat_slide_full = self.switch(p, x, y + 148, w, 28, tr("Rutsche auch über Vollbild-Apps und Spiele (nie bei exklusivem Vollbild)", "Slide also over fullscreen apps and games (never over exclusive fullscreen)"), ID_CAT_SLIDE_FULL, card);
        y += 204;

        // More cats.
        self.scroll_card(y, X, CW, 148, tr("Weitere Katzen", "Other cats"));
        let names = [("Zweite Katze", "Second cat"), ("Dritte Katze", "Third cat"), ("Vierte Katze", "Fourth cat"), ("Fünfte Katze", "Fifth cat")];
        for (k, (de, en)) in names.iter().enumerate() {
            let (col, row) = ((k % 2) as i32, (k / 2) as i32);
            self.c.cat_companions[k] = self.switch(p, x + col * 360, y + 40 + row * 34, 320, 28, tr(de, en), ID_CAT_COMPANION + k as u32, card);
        }
        self.text_on(p, tr("Weitere Katzen teilen sich den Desktop. Rufen, Leckerli und Entfernen stehen im Menü der Katze (Rechtsklick).", "More cats share the desktop. Calling, treats and removing are in the cat's menu (right-click)."), x, y + 110, w, 32, card, Role::Dim);
        y += 160;

        // Sounds.
        self.scroll_card(y, X, CW, 112, tr("Töne", "Sounds"));
        self.c.cat_play = self.switch(p, x, y + 38, w, 28, tr("Beim Spielen", "While playing"), ID_CAT_SOUND_PLAY, card);
        self.c.cat_always = self.switch(p, x, y + 72, w, 28, tr("Auch sonst (Schnurren, Miauen)", "At other times too (purring, meowing)"), ID_CAT_SOUND_ALWAYS, card);
        y += 124;

        // Keys and screenshots.
        self.scroll_card(y, X, CW, 112, tr("Tastenkürzel und Aufnahmen", "Shortcut and screenshots"));
        self.c.cat_hotkey = self.switch(p, x, y + 38, w, 28, tr("Tastenkürzel Strg+Alt+K schickt sie ins Körbchen und weckt sie", "Shortcut Ctrl+Alt+K sends her to her basket and wakes her"), ID_CAT_HOTKEY, card);
        self.c.cat_capture = self.switch(p, x, y + 72, w, 28, tr("In Bildschirmaufnahmen verstecken", "Hide from screenshots and sharing"), ID_CAT_CAPTURE, card);
        y += 124;

        // AI.
        self.scroll_card(y, X, CW, 222, tr("KI (optional)", "AI (optional)"));
        self.c.cat_ai_local = self.switch(p, x, y + 38, w, 28, tr("Stimmung über ein lokales Modell (Ollama)", "Mood from a local model (Ollama)"), ID_CAT_AI_LOCAL, card);
        self.c.cat_ai_bubbles = self.switch(p, x + 28, y + 72, w - 28, 28, tr("Gedankenblasen in Pausen", "Thought bubbles in pauses"), ID_CAT_AI_BUBBLES, card);
        self.c.cat_ai_vision = self.switch(p, x, y + 106, w, 28, tr("Bildschirm neben ihr ansehen (lokal)", "Look at the screen next to her (local)"), ID_CAT_AI_VISION, card);
        self.c.cat_ai_cloud = self.switch(p, x, y + 140, w, 28, tr("Gespräche über Claude (Cloud)", "Talking through Claude (cloud)"), ID_CAT_AI_CLOUD, card);
        self.text_on(p, tr("Alles hier ist aus, bis du es einschaltest; jede Stufe fragt vorher. Für Gespräche braucht es einen eigenen API-Schlüssel: „Mit ihr reden …“ oben fragt danach.", "Everything here is off until you switch it on; each stage asks first. Talking needs your own API key: \"Talk to her …\" above asks for it."), x, y + 176, w, 50, card, Role::Dim);
        y += 234;

        // Her menu.
        self.c.cat_menu = self.button(p, tr("Katzenmenü öffnen …", "Open the cat's menu …"), X, y, 210, 30, ID_CAT_MENU, Widget::Button, Surface::Window);
        self.text_on(p, tr("Ihr Menü (Rechtsklick auf die Katze) bleibt, wie es ist.", "Her menu (right-click the cat) stays as it is."), X + 222, y + 5, CW - 222, 22, Surface::Window, Role::Dim);
        y += 42;
        launcher_scroll::set_content(self.px(y - TOP));
        self.parent = 0;
        self.origin = (0, 0);
    }

    /// Power, controls, language and updates.
    unsafe fn build_system(&mut self) {
        let (p, card) = (PAGE_SYSTEM, Surface::Card);
        let (left, right, cw) = (X, X + 362, 350);
        let (lx, rx, iw) = (left + 16, right + 16, 318);

        self.card(p, left, TOP, cw, 226, tr("Strom sparen", "Saving power"));
        let battery: Vec<String> = [tr("Wie am Netz", "As on mains"), tr("Halbe Bildrate", "Half frame rate"), tr("Pausieren", "Pause")].iter().map(|s| s.to_string()).collect();
        self.c.battery = self.field(p, lx, TOP + 40, iw, 118, tr("Im Akkubetrieb", "On battery"), &battery, ID_OTHER);
        self.c.pause_covered = self.switch(p, lx, TOP + 80, iw, 28, tr("Ruhen, solange der Desktop verdeckt ist", "Rest while the desktop is covered"), ID_OTHER, card);
        self.c.pause_remote = self.switch(p, lx, TOP + 112, iw, 28, tr("Ruhen bei Fernzugriff (Remotedesktop)", "Rest in remote desktop sessions"), ID_OTHER, card);
        self.text_on(p, tr("Ruhen bei Programmen", "Rest with programs"), lx, TOP + 151, 140, 20, card, Role::Text);
        self.c.programs = self.edit(p, lx + 150, TOP + 146, iw - 150, ID_OTHER, card);
        self.c.static_native = self.switch(p, lx, TOP + 184, iw, 28, tr("Standbilder an Windows übergeben (0 % CPU)", "Hand still images to Windows (0 % CPU)"), ID_OTHER, card);

        self.card(p, left, TOP + 238, cw, 118, tr("Bedienung", "Controls"));
        self.c.mouse = self.switch(p, lx, TOP + 238 + 40, iw, 28, tr("Simulationen reagieren auf die Maus", "Simulations react to the mouse"), ID_OTHER, card);
        self.c.hotkeys = self.switch(p, lx, TOP + 238 + 72, iw, 28, tr("Tastenkürzel Strg+Alt+P / N / M", "Hotkeys Ctrl+Alt+P / N / M"), ID_OTHER, card);

        self.card(p, right, TOP, cw, 124, tr("Sprache und Aussehen", "Language and appearance"));
        let langs: Vec<String> = [tr("Wie Windows", "Like Windows"), "Deutsch", "English"].iter().map(|s| s.to_string()).collect();
        self.c.language = self.field(p, rx, TOP + 40, iw, 100, tr("Sprache", "Language"), &langs, ID_LANGUAGE);
        let designs: Vec<String> = [tr("Wie Windows", "Like Windows"), tr("Hell", "Light"), tr("Dunkel", "Dark")].iter().map(|s| s.to_string()).collect();
        self.c.design = self.field(p, rx, TOP + 40 + ROW_H, iw, 100, tr("Design", "Appearance"), &designs, ID_DESIGN);

        let y = TOP + 136;
        self.card(p, right, y, cw, 232, tr("Updates", "Updates"));
        self.c.updates = self.switch(p, rx, y + 38, iw, 40, tr("Bei jedem Start nach Updates sehen (nur api.github.com)", "Look for updates at every start (only api.github.com)"), ID_OTHER, card);
        self.c.update_auto = self.switch(p, rx, y + 82, iw, 28, tr("Neue Versionen von selbst installieren", "Install new versions by itself"), ID_OTHER, card);
        self.c.update_previews = self.switch(p, rx, y + 114, iw, 28, tr("Auch Vorschauversionen anbieten", "Also offer preview versions"), ID_OTHER, card);
        self.update_button = self.button(p, tr("Jetzt nach Updates sehen", "Look for updates now"), rx, y + 152, 210, 30, ID_UPDATE_NOW, Widget::Button, card);
        self.update_status = self.text_on(p, "", rx, y + 188, iw, 36, card, Role::Dim);
        self.show_update_state();

        let y = TOP + 380;
        self.card(p, right, y, cw, 92, tr("Zurücksetzen und entfernen", "Reset and remove"));
        self.defaults = self.button(p, tr("Alles zurücksetzen …", "Reset everything …"), rx, y + 44, 156, 30, ID_DEFAULTS, Widget::Button, card);
        self.uninstall = self.button(p, tr("Deinstallieren …", "Uninstall …"), rx + 162, y + 44, 156, 30, ID_UNINSTALL, Widget::Button, card);
    }

    /// Show page `i`: its controls, its header, and the matching entry of the navigation.
    unsafe fn select_page(&mut self, i: usize) {
        let i = i.min(PAGES - 1);
        self.page = i;
        widgets::CHROME.with(|c| c.borrow_mut().page = i);
        for (k, page) in self.pages.iter().enumerate().take(PAGES) {
            for &h in page {
                ShowWindow(h, if k == i { SW_SHOW } else { 0 });
            }
        }
        for (k, &b) in self.nav.iter().enumerate() {
            SendMessageW(b, BM_SETCHECK, (k == i) as usize, 0);
        }
        let (title, about) = page_texts(i);
        SetWindowTextW(self.title, wide(title).as_ptr());
        SetWindowTextW(self.subtitle, wide(about).as_ptr());
        ShowWindow(self.subtitle, if i == PAGE_WALLPAPER { 0 } else { SW_SHOW });
        ShowWindow(self.page_reset, if matches!(i, PAGE_LOOK | PAGE_SOUND | PAGE_CHANGING | PAGE_SYSTEM) { SW_SHOW } else { 0 });
        self.layout_wallpaper();
        self.show_windmill_rows();
        if i == PAGE_CAT {
            self.show_cat();
        }
        RedrawWindow(self.hwnd, std::ptr::null(), 0, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN);
    }

    /// The windmill's rows are shown while it is chosen somewhere, the parkour runner's while it is
    /// (and the windmill is not); else a note says where they are.
    unsafe fn show_windmill_rows(&self) {
        if self.page != PAGE_LOOK {
            return;
        }
        let chosen_of = |name: &str| {
            let is = |v: &String| v.eq_ignore_ascii_case(name);
            if self.playlist_mode { self.playlist.iter().any(is) } else { self.picks.iter().take(if self.mode == 1 { self.monitors } else { 1 }).any(is) }
        };
        let chosen = chosen_of(library::WINDMILL);
        let parkour = !chosen && chosen_of("parkour");
        for &h in &self.windmill_rows {
            ShowWindow(h, if chosen { SW_SHOW } else { 0 });
        }
        for &h in &self.parkour_rows {
            ShowWindow(h, if parkour { SW_SHOW } else { 0 });
        }
        ShowWindow(self.windmill_note, if chosen || parkour { 0 } else { SW_SHOW });
        let title = if parkour {
            tr("Parkour-Läufer", "Parkour runner")
        } else if chosen {
            tr("Windmühle", "Windmill")
        } else {
            tr("Einstellungen der Animation", "Animation settings")
        };
        SetWindowTextW(self.look_title, wide(title).as_ptr());
        // The boxes around the text fields come and go with their fields.
        InvalidateRect(self.hwnd, std::ptr::null(), 1);
    }

    /// Where the gallery and the rows above it stand: a monitor or playlist row is only there
    /// when it has something to show, so the pictures get the room otherwise.
    unsafe fn layout_wallpaper(&mut self) {
        let here = self.page == PAGE_WALLPAPER;
        let show = |h: HWND, on: bool| {
            ShowWindow(h, if here && on { SW_SHOW } else { 0 });
        };
        let playlist = self.playlist_mode;
        for &h in &self.playlist_row {
            show(h, playlist);
        }
        for &b in &self.move_buttons {
            show(b, playlist);
        }
        let top = if playlist { TOP + 76 } else { TOP + 38 };
        let rect = RECT { left: self.px(X), top: self.px(top), right: self.px(X + CW), bottom: self.px(BOTTOM_ROW - 8) };
        widgets::CHROME.with(|c| {
            if let Some(card) = c.borrow_mut().cards.get_mut(self.list_card) {
                card.1 = rect;
            }
        });
        MoveWindow(self.list, self.px(X + 8), self.px(top + 8), self.px(CW - 16), self.px(BOTTOM_ROW - 8 - top - 16), 1);
    }

    // ---- what runs: one wallpaper or a playlist, and the monitors --------------------------

    /// Show the state of the mode buttons, the row under them and the hint.
    unsafe fn update_mode(&mut self) {
        PLAYLIST_MODE.set(self.playlist_mode);
        SendMessageW(self.mode_buttons[0], BM_SETCHECK, (!self.playlist_mode) as usize, 0);
        SendMessageW(self.mode_buttons[1], BM_SETCHECK, self.playlist_mode as usize, 0);
        let boxes = if self.playlist_mode { LVS_EX_CHECKBOXES } else { 0 };
        SendMessageW(self.list, LVM_SETEXTENDEDLISTVIEWSTYLE, LVS_EX_CHECKBOXES as usize, boxes as isize);
        self.layout_wallpaper();
        self.update_hint();
        self.update_favorite();
        self.fill_list();
        self.show_windmill_rows();
    }

    unsafe fn update_hint(&self) {
        let text = if self.playlist_mode {
            match self.playlist.len() {
                0 => tr("Klicke die Bilder an, die abwechselnd laufen sollen.", "Click the pictures that should take turns.").to_string(),
                1 => tr("1 Bild gewählt – klicke noch mindestens eins an.", "1 picture chosen – click at least one more.").to_string(),
                n => format!("{n} {}", tr("Bilder wechseln sich ab. Klick nimmt eins dazu oder heraus.", "pictures take turns. A click adds or removes one.")),
            }
        } else if self.monitors < 2 {
            if self.picks.first().is_some_and(|p| library::is_none(p)) {
                library::none_description().to_string()
            } else {
                tr("Klicke auf ein Bild, um es als Hintergrund zu nehmen.", "Click a picture to make it the wallpaper.").to_string()
            }
        } else {
            let now = self.monitor_summary();
            match self.mode {
                1 => now,
                _ => format!("{} {} {now}", tr("Klicke auf ein Bild und wähle dann den Monitor.", "Click a picture, then choose the monitor."), tr("Jetzt:", "Now:")),
            }
        };
        let text = if self.playlist_mode {
            if let Some((i, title)) = self.playlist_selection().and_then(|v| self.playlist.iter().position(|p| p.eq_ignore_ascii_case(v)).map(|i| (i, self.entries.iter().find(|e| e.value.eq_ignore_ascii_case(v)).map_or(v, |e| e.title.as_str())))) {
                format!("{}: {} ({}/{})", tr("Reihenfolge", "Order"), title, i + 1, self.playlist.len())
            } else { text }
        } else { text };
        SetWindowTextW(self.list_hint, wide(&text).as_ptr());
    }

    /// The title of the wallpaper with this value, shortened for a line of text.
    fn title_of(&self, value: &str, max: usize) -> String {
        let t = self.entries.iter().find(|e| e.value.eq_ignore_ascii_case(value)).map_or(value, |e| e.title.as_str());
        if t.chars().count() > max { format!("{}…", t.chars().take(max.saturating_sub(1)).collect::<String>()) } else { t.to_string() }
    }

    /// What runs where, in one line: "All monitors: X", "Spanned: X" or "Monitor 1: X · Monitor 2: Y".
    fn monitor_summary(&self) -> String {
        let first = self.picks.first().map_or("", String::as_str);
        match self.mode {
            1 => (0..self.monitors).map(|i| format!("{} {}: {}", tr("Monitor", "Monitor"), i + 1, self.title_of(self.picks.get(i).map_or(first, String::as_str), 22))).collect::<Vec<_>>().join("  ·  "),
            2 => format!("{}: {}", tr("Gespannt", "Spanned"), self.title_of(first, 30)),
            _ => format!("{}: {}", tr("Alle Monitore", "All monitors"), self.title_of(first, 30)),
        }
    }

    /// Set the wallpaper `value` where the person chose: everywhere, spanned or on one monitor.
    /// The others keep what they had (a switch to one monitor starts from "everywhere the same").
    unsafe fn apply_choice(&mut self, value: String, choice: launcher_monitors::Choice) {
        use launcher_monitors::Choice;
        let first = self.picks.first().cloned().unwrap_or_else(|| library::WINDMILL.into());
        match choice {
            Choice::All => {
                self.mode = 0;
                self.picks = vec![value];
            }
            Choice::Spanned => {
                self.mode = 2;
                self.picks = vec![value];
            }
            Choice::Monitor(k) => {
                let k = k.min(self.monitors - 1);
                if self.mode != 1 {
                    self.picks = vec![first.clone(); self.monitors];
                }
                self.picks.resize(self.monitors, first);
                self.picks[k] = value;
                self.mode = 1;
                self.target = k;
            }
        }
        self.update_hint();
        self.select_current();
        self.update_favorite();
        self.show_windmill_rows();
        self.changed();
    }

    /// Open the monitor chooser for the picture `index` (not yet run): its window and the picture's value.
    unsafe fn monitor_dialog(&self, index: usize) -> Option<(HWND, String)> {
        let (value, title) = self.entries.get(index).map(|e| (e.value.clone(), e.title.clone()))?;
        let rects = if self.fake_monitors {
            self.monitor_rects.clone()
        } else {
            let now = desktop::monitors();
            if now.len() != self.monitor_devices.len() || now.iter().map(|m| &m.device).ne(self.monitor_devices.iter()) {
                message_box(self.hwnd, tr("Die Monitore haben sich geändert. Bitte öffne die Einstellungen erneut.", "The monitors changed. Please reopen settings."), MB_OK | MB_ICONINFORMATION);
                return None;
            }
            now.iter().map(|m| (m.rect, m.primary)).collect()
        };
        let first = self.picks.first().cloned().unwrap_or_default();
        let shown: Vec<launcher_monitors::Shown> = rects
            .iter()
            .enumerate()
            .map(|(i, (rect, primary))| {
                let current = if self.mode == 1 { self.picks.get(i).unwrap_or(&first) } else { &first };
                launcher_monitors::Shown { rect: *rect, primary: *primary, current: self.title_of(current, 24) }
            })
            .collect();
        let dlg = launcher_monitors::open(self.hwnd, self.scale, self.font, self.head_font, &title, shown);
        (dlg != 0).then_some((dlg, value))
    }

    /// Ask on which monitor the picture `index` should run, and set it there.
    unsafe fn choose_monitor_for(&mut self, index: usize) {
        let Some((dlg, value)) = self.monitor_dialog(index) else { return };
        match launcher_monitors::run(dlg, self.hwnd) {
            Some(choice) => self.apply_choice(value, choice),
            // The click had moved the frame to the picture: back to what runs.
            None => self.select_current(),
        }
    }

    // ---- the list ------------------------------------------------------------------------

    /// Fill the list with every entry (pictures as far as they are made).
    unsafe fn fill_list(&mut self) {
        FILLING.set(true);
        SendMessageW(self.list, LVM_DELETEALLITEMS, 0, 0);
        ImageList_Remove(self.images, -1);
        let query = text(self.search).to_lowercase();
        let kind = SendMessageW(self.filter, CB_GETCURSEL, 0, 0).max(0) as usize;
        {
            let pics = self.thumbs.lock().ok();
            for i in 0..self.entries.len() {
                let pic = pics.as_ref().and_then(|v| v.get(i)).and_then(|p| p.as_ref());
                let bmp = self.picture_bitmap(pic);
                ImageList_Add(self.images, bmp, 0);
                DeleteObject(bmp);
            }
        }
        // The folded-in groups as the user left them, before the groups are made anew.
        self.collapsed = self.collapsed_now();
        self.group_search = !query.is_empty();
        // The shown entries, grouped: the list's item numbers are the order they are inserted in
        // (and Msg::ListChanged / Clicked give item numbers), so `visible` is the group order and
        // item n is always `entries[visible[n]]`, however the list draws the groups.
        let shown: Vec<usize> = self.entries.iter().enumerate().filter(|(_, e)| matches_filter(e, &query, kind, &self.favorites)).map(|(i, _)| i).collect();
        let folders = if self.c.folders != 0 { list_texts(self.c.folders) } else { self.settings.folders.clone() };
        let cats = self.categories.clone();
        let mut grouped: Vec<(library::Group, usize)> = shown.iter().map(|&i| (library::group_with_categories(&self.entries[i], &folders, &cats), i)).collect();
        grouped.sort_by_key(|(g, i)| (g.rank, *i));
        self.visible = grouped.iter().map(|(_, i)| *i).collect();
        // The groups in list order, with their counts.
        let mut order: Vec<(library::Group, usize)> = Vec::new();
        for (g, _) in &grouped {
            match order.last_mut() {
                Some((last, n)) if last.key == g.key => *n += 1,
                _ => order.push((g.clone(), 1)),
            }
        }
        // A category without a shown entry stays in the list while it is not narrowed down, so
        // it can still be found (renamed, deleted, filled).
        if query.is_empty() && kind == 0 {
            for i in 0..cats.len() {
                let g = library::category_group(&cats, i);
                if !order.iter().any(|(o, _)| o.key == g.key) {
                    order.push((g, 0));
                }
            }
            order.sort_by_key(|(g, _)| g.rank);
        }
        SendMessageW(self.list, LVM_REMOVEALLGROUPS, 0, 0);
        SendMessageW(self.list, LVM_ENABLEGROUPVIEW, 1, 0);
        self.groups.clear();
        widgets::GROUPS.with(|g| g.borrow_mut().clear());
        for (g, count) in &order {
            let id = self.groups.len() as i32;
            let mut header = wide(&format!("{} ({count})", g.name));
            let mut subtitle = wide(&g.subtitle);
            // A search shows the groups with hits open.
            let folded = !self.group_search && self.collapsed.iter().any(|k| k == &g.key);
            let mut group: LVGROUP = std::mem::zeroed();
            group.cbSize = std::mem::size_of::<LVGROUP>() as u32;
            group.mask = LVGF_HEADER | LVGF_GROUPID | LVGF_STATE | if g.subtitle.is_empty() { 0 } else { LVGF_SUBTITLE };
            group.pszHeader = header.as_mut_ptr();
            group.pszSubtitle = subtitle.as_mut_ptr();
            group.iGroupId = id;
            group.stateMask = LVGS_COLLAPSIBLE | LVGS_COLLAPSED;
            group.state = LVGS_COLLAPSIBLE | if folded { LVGS_COLLAPSED } else { 0 };
            SendMessageW(self.list, LVM_INSERTGROUP, -1isize as usize, &group as *const LVGROUP as LPARAM);
            self.groups.push((g.key.clone(), id));
            widgets::GROUPS.with(|list| list.borrow_mut().push((format!("{} ({count})", g.name), g.subtitle.clone())));
        }
        let group_ids: Vec<i32> = grouped.iter().map(|(g, _)| self.groups.iter().find(|(k, _)| k == &g.key).map_or(0, |(_, id)| *id)).collect();
        for (row, &i) in self.visible.iter().enumerate() {
            let e = &self.entries[i];
            let label = match e.kind {
                Kind::Simulation => e.title.clone(),
                k => format!("{} ({})", e.title, k.label()),
            };
            let mut text = wide(&label);
            let item = LVITEMW {
                mask: LVIF_TEXT | LVIF_IMAGE | LVIF_PARAM | LVIF_GROUPID,
                iItem: row as i32,
                iSubItem: 0,
                state: 0,
                stateMask: 0,
                pszText: text.as_mut_ptr(),
                cchTextMax: 0,
                iImage: i as i32,
                lParam: i as isize,
                iIndent: 0,
                iGroupId: group_ids[row],
                cColumns: 0,
                puColumns: std::ptr::null_mut(),
                piColFmt: std::ptr::null_mut(),
                iGroup: 0,
            };
            SendMessageW(self.list, LVM_INSERTITEMW, 0, &item as *const LVITEMW as LPARAM);
            if self.playlist_mode {
                let checked = self.playlist.iter().any(|p| p.eq_ignore_ascii_case(&e.value));
                self.set_state(row as i32, if checked { 2 << 12 } else { 1 << 12 }, LVIS_STATEIMAGEMASK);
            }
        }
        FILLING.set(false);
        self.select_current();
    }

    /// A gallery picture (made at `thumbs::W`×`thumbs::H`) at the size it is shown; a calm
    /// background where it is not made yet.
    unsafe fn picture_bitmap(&self, pic: Option<&Vec<u8>>) -> HBITMAP {
        let (pw, ph) = (self.px(PICTURE_W) as usize, self.px(PICTURE_H) as usize);
        let pixels = match pic {
            Some(p) => widgets::resize_bgra(p, thumbs::W as usize, thumbs::H as usize, pw, ph),
            None => {
                let c = widgets::palette().field;
                [(c >> 16) as u8, (c >> 8) as u8, c as u8, 255].repeat(pw * ph)
            }
        };
        CreateBitmap(pw as i32, ph as i32, 1, 32, pixels.as_ptr() as *const std::ffi::c_void)
    }

    /// The folded-in groups: what was known, brought up to date from the groups in the list.
    /// While a search has them open, the list says nothing about what the user chose.
    unsafe fn collapsed_now(&self) -> Vec<String> {
        let mut now = self.collapsed.clone();
        if self.group_search {
            return now;
        }
        for (key, id) in &self.groups {
            let folded = SendMessageW(self.list, LVM_GETGROUPSTATE, *id as usize, LVGS_COLLAPSED as LPARAM) as u32 & LVGS_COLLAPSED != 0;
            match (now.iter().position(|k| k == key), folded) {
                (None, true) => now.push(key.clone()),
                (Some(p), false) => {
                    now.remove(p);
                }
                _ => {}
            }
        }
        now
    }

    fn playlist_selection(&self) -> Option<&str> {
        self.last_preview.as_deref().filter(|v| self.playlist.iter().any(|p| p.eq_ignore_ascii_case(v))).or_else(|| self.playlist.first().map(String::as_str))
    }

    fn selected_value(&self) -> Option<&str> {
        if self.playlist_mode { self.last_preview.as_deref().or_else(|| self.playlist.first().map(String::as_str)) }
        else { self.picks.get(if self.mode == 1 { self.target } else { 0 }).map(String::as_str) }
    }

    unsafe fn update_favorite(&self) {
        let selected = self.selected_value();
        EnableWindow(self.favorite, selected.is_some() as BOOL);
        let checked = selected.is_some_and(|v| self.favorites.iter().any(|f| f.eq_ignore_ascii_case(v)));
        SendMessageW(self.favorite, BM_SETCHECK, checked as usize, 0);
    }

    unsafe fn set_state(&self, item: i32, state: u32, mask: u32) {
        let mut it: LVITEMW = std::mem::zeroed();
        it.state = state;
        it.stateMask = mask;
        SendMessageW(self.list, LVM_SETITEMSTATE, item as usize, &it as *const LVITEMW as LPARAM);
    }

    /// Select the chosen wallpaper of the monitor the buttons point at (none for a playlist:
    /// there the frames mark the ticked pictures).
    unsafe fn select_current(&mut self) {
        FILLING.set(true);
        self.set_state(-1, 0, LVIS_SELECTED);
        if !self.playlist_mode {
            let m = if self.mode == 1 { self.target } else { 0 };
            let value = self.picks.get(m).cloned().unwrap_or_default();
            if let Some(i) = self.visible.iter().position(|&i| self.entries[i].value.eq_ignore_ascii_case(&value)) {
                self.set_state(i as i32, LVIS_SELECTED | LVIS_FOCUSED, LVIS_SELECTED | LVIS_FOCUSED);
                SendMessageW(self.list, LVM_ENSUREVISIBLE, i, 0);
            }
        }
        FILLING.set(false);
    }

    /// Add or remove a picture from the playlist.
    unsafe fn toggle(&mut self, i: usize) {
        let Some(v) = self.entries.get(i).map(|e| e.value.clone()) else { return };
        self.last_preview = Some(v.clone());
        let on = !self.playlist.iter().any(|p| p.eq_ignore_ascii_case(&v));
        if on {
            self.playlist.push(v);
        } else {
            self.playlist.retain(|p| !p.eq_ignore_ascii_case(&v));
        }
        FILLING.set(true);
        if let Some(row) = self.visible.iter().position(|&n| n == i) {
            self.set_state(row as i32, if on { 2 << 12 } else { 1 << 12 }, LVIS_STATEIMAGEMASK);
        }
        self.set_state(-1, 0, LVIS_SELECTED);
        FILLING.set(false);
        if let Some(row) = self.visible.iter().position(|&n| n == i) {
            SendMessageW(self.list, LVM_REDRAWITEMS, row, row as isize);
        }
        self.update_hint();
        self.update_favorite();
        self.show_windmill_rows();
        self.changed();
    }

    // ---- user categories -----------------------------------------------------------------------

    /// What a context menu on the list is about.
    unsafe fn context_target(&self, x: i32, y: i32) -> (CtxTarget, POINT) {
        let list = self.list;
        let at_group = |id: i32| -> CtxTarget {
            let key = self.groups.iter().find(|(_, g)| *g == id).map(|(k, _)| k.as_str()).unwrap_or("");
            settings::category_by_key(&self.categories, key).map_or(CtxTarget::AutoHeader, CtxTarget::Header)
        };
        let group_rect = |id: i32| {
            let mut r = RECT { left: 0, top: LVGGR_HEADER, right: 0, bottom: 0 };
            let ok = SendMessageW(list, LVM_GETGROUPRECT, id as usize, &mut r as *mut RECT as LPARAM) != 0;
            ok.then_some(r)
        };
        if x == -1 && y == -1 {
            // From the keyboard: at the focused (else selected) picture, else at the focused group.
            let mut item = SendMessageW(list, LVM_GETNEXTITEM, -1isize as usize, LVNI_FOCUSED as LPARAM) as i32;
            if item < 0 {
                item = SendMessageW(list, LVM_GETNEXTITEM, -1isize as usize, LVNI_SELECTED as LPARAM) as i32;
            }
            let mut pt = POINT { x: 0, y: 0 };
            let target = if let Some(&i) = self.visible.get(item.max(0) as usize).filter(|_| item >= 0) {
                let mut r = RECT::default();
                SendMessageW(list, LVM_GETITEMRECT, item as usize, &mut r as *mut RECT as LPARAM);
                pt = POINT { x: r.left + 8, y: r.top + 8 };
                CtxTarget::Entry(i)
            } else {
                let id = SendMessageW(list, LVM_GETFOCUSEDGROUP, 0, 0) as i32;
                if id >= 0 && self.groups.iter().any(|(_, g)| *g == id) {
                    if let Some(r) = group_rect(id) {
                        pt = POINT { x: r.left + 16, y: r.top + 8 };
                    }
                    at_group(id)
                } else {
                    pt = POINT { x: 16, y: 16 };
                    CtxTarget::Empty
                }
            };
            MapWindowPoints(list, 0, &mut pt, 1);
            return (target, pt);
        }
        let screen = POINT { x, y };
        let mut cp = screen;
        ScreenToClient(list, &mut cp);
        let mut hit: LVHITTESTINFO = std::mem::zeroed();
        hit.pt = cp;
        SendMessageW(list, LVM_HITTEST, 0, &mut hit as *mut LVHITTESTINFO as LPARAM);
        if hit.iItem >= 0 {
            if let Some(&i) = self.visible.get(hit.iItem as usize) {
                return (CtxTarget::Entry(i), screen);
            }
        }
        for (_, id) in &self.groups {
            if let Some(r) = group_rect(*id) {
                if cp.x >= r.left && cp.x < r.right && cp.y >= r.top && cp.y < r.bottom {
                    return (at_group(*id), screen);
                }
            }
        }
        (CtxTarget::Empty, screen)
    }

    /// What dropping the dragged picture at the cursor would do: `Some(Some(k))` move it into
    /// category k, `Some(None)` take it out of its category, `None` nothing.
    unsafe fn drop_target(&self, entry: usize) -> (Option<Option<usize>>, Option<i32>) {
        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        let mut cp = pt;
        ScreenToClient(self.list, &mut cp);
        let mut rc = RECT::default();
        GetClientRect(self.list, &mut rc);
        if cp.x < rc.left || cp.x >= rc.right || cp.y < rc.top || cp.y >= rc.bottom {
            return (None, None);
        }
        let value = &self.entries[entry].value;
        let shown = settings::category_of(&self.categories, value);
        match self.context_target(pt.x, pt.y).0 {
            CtxTarget::Header(k) => {
                let id = self.groups.iter().find(|(key, _)| *key == settings::category_key(&self.categories[k].name)).map(|(_, g)| *g);
                ((shown != Some(k)).then_some(Some(k)), id)
            }
            CtxTarget::AutoHeader | CtxTarget::Empty => (shown.is_some().then_some(None), None),
            CtxTarget::Entry(_) => (None, None),
        }
    }

    unsafe fn set_group_lit(&self, id: i32, on: bool) {
        let mut group: LVGROUP = std::mem::zeroed();
        group.cbSize = std::mem::size_of::<LVGROUP>() as u32;
        group.mask = LVGF_STATE;
        group.stateMask = 0x20; // LVGS_SELECTED
        group.state = if on { 0x20 } else { 0 };
        SendMessageW(self.list, 0x1093, id as usize, &group as *const LVGROUP as LPARAM); // LVM_SETGROUPINFO
    }

    /// While dragging: light up the category header under the cursor, show the matching cursor.
    unsafe fn drag_move(&mut self) {
        let Some((entry, lit)) = self.drag else { return };
        let (what, id) = self.drop_target(entry);
        let id = if what.is_some() { id } else { None };
        if id != lit {
            if let Some(old) = lit { self.set_group_lit(old, false); }
            if let Some(new) = id { self.set_group_lit(new, true); }
            self.drag = Some((entry, id));
        }
        DRAG_OK.set(what.is_some());
        SetCursor(LoadCursorW(0, if what.is_some() { 32512 } else { 32648 } as *const u16));
    }

    /// The drag is over: on a drop move the entry (saved like the category menu does it).
    unsafe fn drag_end(&mut self, drop: bool) {
        if !DRAGGING.get() && self.drag.is_none() { return; }
        let state = self.drag.take();
        DRAGGING.set(false);
        DRAG_OK.set(false);
        ReleaseCapture();
        let Some((entry, lit)) = state else { return };
        if let Some(id) = lit { self.set_group_lit(id, false); }
        if !drop { return; }
        if let (Some(target), _) = self.drop_target(entry) {
            let v = self.entries[entry].value.clone();
            if settings::move_to_category(&mut self.categories, &v, target) {
                self.categories_changed();
            }
        }
    }

    /// The context menu of the list: on a picture "add to category", on a category's header
    /// rename / delete / play, elsewhere "new category" and rename / delete from a list.
    unsafe fn context_menu(&mut self, x: i32, y: i32) {
        let (target, at) = self.context_target(x, y);
        let menu = CreatePopupMenu();
        let sub = CreatePopupMenu();
        let add = |m: HMENU, flags: u32, id: u32, text: &str| {
            AppendMenuW(m, MF_STRING | flags, id as usize, wide(&text.replace('&', "&&")).as_ptr());
        };
        let new_text = tr("Neue Kategorie …", "New category …");
        let names: Vec<String> = self.categories.iter().map(|c| c.name.clone()).collect();
        match &target {
            CtxTarget::Entry(i) => {
                let value = self.entries[*i].value.clone();
                for (k, c) in self.categories.iter().enumerate() {
                    add(sub, if settings::is_member(c, &value) { MF_CHECKED } else { 0 }, ID_CAT_TOGGLE + k as u32, &c.name);
                }
                if !names.is_empty() {
                    AppendMenuW(sub, MF_SEPARATOR, 0, std::ptr::null());
                }
                add(sub, if names.len() < MAX_CATEGORIES { 0 } else { MF_GRAYED }, ID_CAT_NEW, new_text);
                AppendMenuW(menu, MF_POPUP, sub as usize, wide(tr("Zu Kategorie hinzufügen", "Add to category")).as_ptr());
                match settings::category_of(&self.categories, &value) {
                    Some(k) => add(menu, 0, ID_CAT_REMOVE, &format!("{} „{}“", tr("Aus Kategorie entfernen:", "Remove from category:"), names[k])),
                    None => add(menu, MF_GRAYED, ID_CAT_REMOVE, tr("Aus Kategorie entfernen", "Remove from category")),
                }
                // Taking it off the list never deletes anything on disk; the text says so.
                if library::is_removable(&self.entries[*i]) {
                    AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
                    add(menu, 0, ID_FILE_REMOVE, tr("Aus der Liste entfernen (die Datei bleibt erhalten)", "Remove from list (the file stays on disk)"));
                } else if self.folder_of(&self.entries[*i]).is_some() {
                    AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
                    add(menu, 0, ID_FOLDER_REMOVE, tr("Ordner aus der Liste entfernen (nichts wird gelöscht)", "Remove folder from list (nothing is deleted)"));
                }
            }
            CtxTarget::Header(k) => {
                let any = !library::present_values(&self.categories[*k], &self.entries).is_empty();
                add(menu, if any { 0 } else { MF_GRAYED }, ID_CAT_PLAY, tr("Diese Kategorie abspielen", "Play this category"));
                AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
                add(menu, 0, ID_CAT_RENAME, tr("Umbenennen …", "Rename …"));
                add(menu, 0, ID_CAT_DELETE, tr("Kategorie löschen", "Delete category"));
            }
            CtxTarget::AutoHeader | CtxTarget::Empty => {
                add(menu, if names.len() < MAX_CATEGORIES { 0 } else { MF_GRAYED }, ID_CAT_NEW, new_text);
                if !names.is_empty() {
                    let rename = CreatePopupMenu();
                    let delete = CreatePopupMenu();
                    for (k, n) in names.iter().enumerate() {
                        add(rename, 0, ID_CAT_RENAME_AT + k as u32, n);
                        add(delete, 0, ID_CAT_DELETE_AT + k as u32, n);
                    }
                    AppendMenuW(menu, MF_POPUP, rename as usize, wide(tr("Kategorie umbenennen", "Rename category")).as_ptr());
                    AppendMenuW(menu, MF_POPUP, delete as usize, wide(tr("Kategorie löschen", "Delete category")).as_ptr());
                }
            }
        }
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, at.x, at.y, 0, self.hwnd, std::ptr::null()) as u32;
        DestroyMenu(menu); // its submenus with it; `sub` only when it was attached
        if !matches!(target, CtxTarget::Entry(_)) {
            DestroyMenu(sub);
        }
        if cmd == 0 {
            return;
        }
        match (cmd, target) {
            (ID_CAT_NEW, CtxTarget::Entry(i)) => {
                if let Some(k) = self.ask_new_category() {
                    let v = self.entries[i].value.clone();
                    settings::assign(&mut self.categories, k, &v);
                    self.categories_changed();
                }
            }
            (ID_CAT_NEW, _) => {
                if self.ask_new_category().is_some() {
                    self.categories_changed();
                }
            }
            (c, CtxTarget::Entry(i)) if (ID_CAT_TOGGLE..ID_CAT_TOGGLE + MAX_CATEGORIES as u32).contains(&c) => {
                let k = (c - ID_CAT_TOGGLE) as usize;
                let v = self.entries[i].value.clone();
                if self.categories.get(k).is_some_and(|cat| settings::is_member(cat, &v)) {
                    settings::unassign(&mut self.categories, k, &v);
                } else {
                    settings::assign(&mut self.categories, k, &v);
                }
                self.categories_changed();
            }
            (ID_CAT_REMOVE, CtxTarget::Entry(i)) => {
                let v = self.entries[i].value.clone();
                if let Some(k) = settings::category_of(&self.categories, &v) {
                    settings::unassign(&mut self.categories, k, &v);
                    self.categories_changed();
                }
            }
            (ID_FILE_REMOVE, CtxTarget::Entry(i)) => self.remove_from_list(i),
            (ID_FOLDER_REMOVE, CtxTarget::Entry(i)) => {
                if let Some(dir) = self.folder_of(&self.entries[i]) {
                    self.remove_folder_named(&dir);
                }
            }
            (ID_CAT_PLAY, CtxTarget::Header(k)) => self.play_category(k),
            (ID_CAT_RENAME, CtxTarget::Header(k)) => self.rename_category_ui(k),
            (ID_CAT_DELETE, CtxTarget::Header(k)) => self.delete_category_ui(k),
            (c, _) if (ID_CAT_RENAME_AT..ID_CAT_RENAME_AT + MAX_CATEGORIES as u32).contains(&c) => self.rename_category_ui((c - ID_CAT_RENAME_AT) as usize),
            (c, _) if (ID_CAT_DELETE_AT..ID_CAT_DELETE_AT + MAX_CATEGORIES as u32).contains(&c) => self.delete_category_ui((c - ID_CAT_DELETE_AT) as usize),
            _ => {}
        }
    }

    /// Ask for a name and make that category (or find the one of that name).
    unsafe fn ask_new_category(&mut self) -> Option<usize> {
        let raw = self.input_box(tr("Neue Kategorie", "New category"), tr("Name der Kategorie:", "Category name:"), "")?;
        if self.categories.len() >= MAX_CATEGORIES && settings::find_category(&self.categories, &raw).is_none() {
            return None;
        }
        settings::new_category(&mut self.categories, &raw)
    }

    unsafe fn rename_category_ui(&mut self, k: usize) {
        let Some(old) = self.categories.get(k).map(|c| c.name.clone()) else { return };
        let Some(raw) = self.input_box(tr("Kategorie umbenennen", "Rename category"), tr("Neuer Name:", "New name:"), &old) else { return };
        let old_key = settings::category_key(&old);
        self.collapsed = self.collapsed_now();
        if !settings::rename_category(&mut self.categories, k, &raw) {
            let text = if settings::clean_name(&raw).is_empty() {
                tr("Der Name darf nicht leer sein.", "The name must not be empty.")
            } else {
                tr("Eine Kategorie mit diesem Namen gibt es schon.", "A category with this name already exists.")
            };
            message_box(self.hwnd, text, MB_OK | MB_ICONWARNING);
            return;
        }
        // The folded-in state moves to the new name.
        let new_key = settings::category_key(&self.categories[k].name);
        for key in self.collapsed.iter_mut().chain(self.groups.iter_mut().map(|(k, _)| k)) {
            if *key == old_key {
                *key = new_key.clone();
            }
        }
        self.categories_changed();
    }

    unsafe fn delete_category_ui(&mut self, k: usize) {
        let Some(name) = self.categories.get(k).map(|c| c.name.clone()) else { return };
        let ask = format!(
            "{} „{name}“ {}\n\n{}",
            tr("Kategorie", "Delete category"),
            tr("löschen?", "?"),
            tr("Die Einträge selbst (Dateien, Hintergründe) bleiben unberührt und stehen wieder in ihren Gruppen.", "The entries themselves (files, wallpapers) are not touched and are listed in their groups again."),
        );
        if message_box(self.hwnd, &ask, MB_YESNO | MB_ICONQUESTION) != IDYES {
            return;
        }
        let key = settings::category_key(&name);
        self.collapsed = self.collapsed_now();
        self.collapsed.retain(|c| c != &key);
        self.groups.retain(|(g, _)| g != &key);
        settings::delete_category(&mut self.categories, k);
        self.categories_changed();
    }

    /// The categories changed: list again, and save like any other change.
    unsafe fn categories_changed(&mut self) {
        self.fill_list();
        self.update_hint();
        self.update_favorite();
        self.changed();
    }

    /// Make the entries of a category (those that exist) the playlist; one entry is just that wallpaper.
    unsafe fn play_category(&mut self, k: usize) {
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

    /// A small modal window with one line to type; None when cancelled. It follows the dark
    /// mode like the main window.
    unsafe fn input_box(&self, title: &str, prompt: &str, initial: &str) -> Option<String> {
        let class = wide(INPUT_CLASS);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(input_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: self.hinst,
            hIcon: 0,
            hCursor: LoadCursorW(0, 32512 as *const u16),
            hbrBackground: GetSysColorBrush(COLOR_WINDOW),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class.as_ptr(),
            hIconSm: 0,
        };
        RegisterClassExW(&wc); // fails harmlessly when it exists
        let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
        let mut r = RECT { left: 0, top: 0, right: self.px(380), bottom: self.px(118) };
        AdjustWindowRectEx(&mut r, style, 0, WS_EX_CONTROLPARENT);
        let mut o = RECT::default();
        GetWindowRect(self.hwnd, &mut o);
        let (w, h) = (r.width(), r.height());
        let (x, y) = (o.left + (o.width() - w) / 2, o.top + (o.height() - h) / 2);
        let dlg = CreateWindowExW(WS_EX_CONTROLPARENT, class.as_ptr(), wide(title).as_ptr(), style, x, y, w, h, self.hwnd, 0, self.hinst, std::ptr::null_mut());
        if dlg == 0 {
            return None;
        }
        let child = |ex: u32, class: &str, text: &str, style: u32, bx: i32, by: i32, bw: i32, bh: i32, id: u32| {
            let c = CreateWindowExW(ex, wide(class).as_ptr(), wide(text).as_ptr(), WS_CHILD | WS_VISIBLE | style, self.px(bx), self.px(by), self.px(bw), self.px(bh), dlg, id as HMENU, self.hinst, std::ptr::null_mut());
            SendMessageW(c, WM_SETFONT, self.font as WPARAM, 1);
            c
        };
        child(0, "STATIC", prompt, SS_LEFT, 16, 14, 348, 20, 0);
        let edit = child(WS_EX_CLIENTEDGE, "EDIT", "", ES_AUTOHSCROLL | WS_TABSTOP, 16, 38, 348, 26, 200);
        child(0, "BUTTON", "OK", BS_DEFPUSHBUTTON | WS_TABSTOP, 196, 78, 80, 28, IDOK);
        child(0, "BUTTON", tr("Abbrechen", "Cancel"), BS_PUSHBUTTON | WS_TABSTOP, 284, 78, 80, 28, IDCANCEL);
        SendMessageW(edit, 0x00C5, settings::MAX_CATEGORY_NAME, 0); // EM_SETLIMITTEXT
        SetWindowTextW(edit, wide(initial).as_ptr());
        SendMessageW(edit, 0x00B1, 0, -1); // EM_SETSEL: all
        crate::theme::redraw(dlg);
        INPUT.with(|s| *s.borrow_mut() = InputState { done: false, result: None, edit });
        EnableWindow(self.hwnd, 0);
        ShowWindow(dlg, SW_SHOW);
        SetForegroundWindow(dlg);
        SetFocus(edit);
        let mut msg: MSG = std::mem::zeroed();
        while !INPUT.with(|s| s.borrow().done) {
            let got = GetMessageW(&mut msg, 0, 0, 0);
            if got <= 0 {
                if got == 0 {
                    PostQuitMessage(msg.wParam as i32);
                }
                break;
            }
            if IsDialogMessageW(dlg, &mut msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        EnableWindow(self.hwnd, 1);
        DestroyWindow(dlg);
        SetForegroundWindow(self.hwnd);
        SetFocus(self.list);
        INPUT.with(|s| s.borrow_mut().result.take())
    }

    /// Show the added folders in their list (one row each).
    unsafe fn fill_folders(&self, folders: &[String]) {
        SendMessageW(self.c.folders, LB_RESETCONTENT, 0, 0);
        for f in folders {
            SendMessageW(self.c.folders, LB_ADDSTRING, 0, wide(f).as_ptr() as LPARAM);
        }
        self.update_folder_buttons();
    }

    /// "Remove" works on the selected folder only.
    unsafe fn update_folder_buttons(&self) {
        let selected = SendMessageW(self.c.folders, LB_GETCURSEL, 0, 0) >= 0;
        EnableWindow(self.c.remove_folder, selected as BOOL);
    }

    /// Folders taken off the list: their values leave the playlist and the favourites, then the
    /// library is scanned again. Nothing on disk is touched.
    unsafe fn folders_removed(&mut self, removed: &[String]) {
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

    /// Scan the library for the folders now in the list. The pictures already made are carried
    /// over by value; a new store takes the place of the old one, so pictures a helper thread
    /// still makes for the old list cannot land on the wrong entry.
    unsafe fn rebuild_library(&mut self) {
        self.rebuild_library_without(None);
    }

    /// [`rebuild_library`](Self::rebuild_library); `gone` is a value that must not stay listed
    /// even if something still names it (a file just taken off the list).
    unsafe fn rebuild_library_without(&mut self, gone: Option<&str>) {
        let mut s = self.settings.clone();
        s.folders = list_texts(self.c.folders);
        s.added_files = self.added_files.clone();
        // The schedule's choices are indexes into the list: they are looked up again by value.
        let scheduled: Vec<Option<String>> = (0..2)
            .map(|k| usize::try_from(SendMessageW(self.c.sched_entry[k], CB_GETCURSEL, 0, 0)).ok().and_then(|i| self.entries.get(i)).map(|e| e.value.clone()))
            .collect();
        let mut fresh = library::scan(&s);
        // A single file that is still chosen, in the playlist or in the schedule stays listed even
        // when it is not among the added files (settings from before they were kept).
        let named: Vec<&String> = self.picks.iter().chain(&self.playlist).chain(scheduled.iter().flatten()).collect();
        for e in &self.entries {
            if e.source == "Datei" && !gone.is_some_and(|g| g.eq_ignore_ascii_case(&e.value)) && named.iter().any(|v| v.eq_ignore_ascii_case(&e.value)) && !fresh.iter().any(|f| f.value.eq_ignore_ascii_case(&e.value)) {
                fresh.push(e.clone());
            }
        }
        let old = self.thumbs.lock().map(|v| v.clone()).unwrap_or_default();
        let pics: Vec<Option<Vec<u8>>> = fresh
            .iter()
            .map(|e| self.entries.iter().position(|o| o.value.eq_ignore_ascii_case(&e.value)).and_then(|i| old.get(i).cloned().flatten()))
            .collect();
        self.entries = fresh;
        self.thumbs = Arc::new(Mutex::new(pics));
        self.fill_list();
        self.fill_schedule_entries();
        for (k, value) in scheduled.iter().enumerate() {
            let row = value.as_deref().and_then(|v| self.entries.iter().position(|e| e.value.eq_ignore_ascii_case(v))).unwrap_or(0);
            SendMessageW(self.c.sched_entry[k], CB_SETCURSEL, row, 0);
        }
        thumbs::spawn(self.entries.clone(), 0, self.hwnd, self.thumbs.clone(), self.settings.clone());
    }

    /// The library folder an entry comes from (as written in the folder list), if it comes from one.
    unsafe fn folder_of(&self, e: &Entry) -> Option<String> {
        if e.source != "Ordner" {
            return None;
        }
        let folders = list_texts(self.c.folders);
        Some(library::group_of(e, &folders).subtitle).filter(|d| !d.is_empty())
    }

    /// Take a library folder off the list (nothing on disk is touched).
    unsafe fn remove_folder_named(&mut self, dir: &str) {
        let Some(i) = list_texts(self.c.folders).iter().position(|f| f.trim().eq_ignore_ascii_case(dir)) else { return };
        SendMessageW(self.c.folders, LB_DELETESTRING, i, 0);
        self.folders_removed(&[dir.to_string()]);
        self.changed();
    }

    /// "Remove from list" on a picture: a file the user added by hand leaves the library, the
    /// playlist, the favourites and the categories, and the schedule falls back to the first
    /// entry (see `rebuild_library`). If it was the wallpaper, the windmill takes its place.
    /// The file on disk is never touched.
    unsafe fn remove_from_list(&mut self, index: usize) {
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
        self.rebuild_library_without(Some(&value));
        self.update_hint();
        self.select_current();
        self.update_favorite();
        self.show_windmill_rows();
        self.changed();
    }

    /// The Delete key: remove the picture the keyboard is on, if it is a file added by hand.
    unsafe fn delete_key(&mut self) {
        let mut item = SendMessageW(self.list, LVM_GETNEXTITEM, -1isize as usize, LVNI_FOCUSED as LPARAM) as i32;
        if item < 0 {
            item = SendMessageW(self.list, LVM_GETNEXTITEM, -1isize as usize, LVNI_SELECTED as LPARAM) as i32;
        }
        if let Some(&i) = self.visible.get(item.max(0) as usize).filter(|_| item >= 0) {
            self.remove_from_list(i);
        }
    }

    /// Files and folders that were dropped or picked. A folder becomes a library folder, exactly
    /// as "Add folder …" does it; a file is kept in the list of added files, so it is still there
    /// the next time. The first thing that is new (or already there) is chosen as the wallpaper.
    unsafe fn add_paths(&mut self, paths: Vec<PathBuf>) {
        let mut first = None;
        let mut any = false;
        let mut files = Vec::new();
        for p in paths {
            if p.is_dir() {
                any = true;
                let i = self.add_folder(&p);
                first = first.or(i);
            } else if let Some(e) = Entry::file(&p) {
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
            message_box(self.hwnd, tr("Das ist kein Video, Bild, GIF, Shader oder Ordner.", "That is no video, image, GIF, shader or folder."), MB_OK | MB_ICONINFORMATION);
        } else if let Some(i) = first {
            self.pick(i);
        }
    }

    /// Put a folder into the list of library folders (if it is not there), select it there, and
    /// list what it holds. Returns the entry to choose: the folder's slide show.
    unsafe fn add_folder(&mut self, dir: &std::path::Path) -> Option<usize> {
        let shown = dir.display().to_string();
        let mut folders = list_texts(self.c.folders);
        if !folders.iter().any(|f| f.eq_ignore_ascii_case(&shown)) {
            SendMessageW(self.c.folders, LB_ADDSTRING, 0, wide(&shown).as_ptr() as LPARAM);
            folders.push(shown.clone());
        }
        if let Some(i) = folders.iter().position(|f| f.eq_ignore_ascii_case(&shown)) {
            SendMessageW(self.c.folders, LB_SETCURSEL, i, 0);
        }
        self.update_folder_buttons();
        let mut s = self.settings.clone();
        s.folders = folders;
        s.added_files = self.added_files.clone();
        let found: Vec<Entry> = library::scan(&s).into_iter().filter(|e| e.path().is_some_and(|p| p.starts_with(dir))).collect();
        self.changed();
        self.add_entries(found)
    }

    /// Add entries (dropped or picked) unless they are there; returns the index of the first.
    unsafe fn add_entries(&mut self, new: Vec<Entry>) -> Option<usize> {
        let first_new = self.entries.len();
        let mut first = None;
        for e in new {
            match self.entries.iter().position(|x| x.value.eq_ignore_ascii_case(&e.value)) {
                Some(i) => {
                    first.get_or_insert(i);
                }
                None => {
                    first.get_or_insert(self.entries.len());
                    self.entries.push(e);
                }
            }
        }
        if self.entries.len() > first_new {
            self.fill_list();
            self.fill_schedule_entries();
            thumbs::spawn(self.entries.clone(), first_new, self.hwnd, self.thumbs.clone(), self.settings.clone());
        }
        first
    }

    unsafe fn pick(&mut self, index: usize) {
        let Some(v) = self.entries.get(index).map(|e| e.value.clone()) else { return };
        if self.playlist_mode {
            // Dropped or added files join the playlist.
            if !self.playlist.iter().any(|p| p.eq_ignore_ascii_case(&v)) {
                self.toggle(index);
            }
            return;
        }
        if self.monitors > 1 {
            self.choose_monitor_for(index);
        } else {
            self.apply_choice(v, launcher_monitors::Choice::All);
        }
    }

    unsafe fn fill_schedule_entries(&mut self) {
        for k in 0..2 {
            let c = self.c.sched_entry[k];
            let sel = SendMessageW(c, CB_GETCURSEL, 0, 0);
            SendMessageW(c, CB_RESETCONTENT, 0, 0);
            for e in &self.entries {
                SendMessageW(c, CB_ADDSTRING, 0, wide(&e.title).as_ptr() as LPARAM);
            }
            SendMessageW(c, CB_SETCURSEL, sel.max(0) as usize, 0);
        }
    }

    // ---- settings <-> controls -----------------------------------------------------------------

    /// Put `s` into the controls. Values the lists do not offer (edited by hand) are added.
    unsafe fn show(&mut self, s: &Settings) {
        let refresh = self.refresh;
        for (f, c, values) in &mut self.c.combos {
            let current = f.get(s);
            *values = f.values();
            if !values.iter().any(|v| (v - current).abs() < 1e-6) {
                values.push(current);
            }
            SendMessageW(*c, CB_RESETCONTENT, 0, 0);
            for v in values.iter() {
                SendMessageW(*c, CB_ADDSTRING, 0, wide(&f.text(*v, refresh)).as_ptr() as LPARAM);
            }
            let sel = values.iter().position(|v| (v - current).abs() < 1e-6).unwrap_or(0);
            SendMessageW(*c, CB_SETCURSEL, sel, 0);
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
        self.mode = if self.monitors > 1 { s.monitor_mode.min(2) } else { 0 };
        self.target = 0;
        self.picks = vec![s.wallpaper.clone()];
        if self.mode == 1 {
            self.picks.extend((1..self.monitors).map(|i| s.wallpaper_for(i).to_string()));
        }
        self.playlist = s.playlist.clone();
        self.favorites = s.favorites.clone();
        self.collapsed = s.collapsed.clone();
        self.categories = s.categories.clone();
        self.added_files = s.added_files.clone();
        self.groups.clear(); // the old groups must not overwrite what was just loaded
        // A "playlist" of one never changes: that is one wallpaper.
        self.playlist_mode = s.playlist.len() > 1 && s.playlist_minutes > 0;
        let set_sel = |h: HWND, i: usize| SendMessageW(h, CB_SETCURSEL, i, 0);
        let check = |h: HWND, on: bool| SendMessageW(h, BM_SETCHECK, on as usize, 0);
        set_sel(self.c.playlist_minutes, PLAYLIST_MINUTES.iter().position(|&m| m >= s.playlist_minutes.max(1)).unwrap_or(3));
        if s.playlist_minutes == 0 {
            set_sel(self.c.playlist_minutes, PLAYLIST_MINUTES.iter().position(|&m| m == 15).unwrap_or(0));
        }
        check(self.c.shuffle, s.shuffle);
        check(self.c.show_progress, s.progress);
        set_sel(self.c.parkour_speed, s.parkour_speed.min(2) as usize);
        set_sel(self.c.parkour_theme, s.parkour_theme.min(3) as usize);
        SetWindowTextW(self.c.parkour_seed, wide(&s.parkour_seed.map_or(String::new(), |v| v.to_string())).as_ptr());
        check(self.c.sound, s.sound);
        set_sel(self.c.volume, VOLUMES.iter().position(|&v| v >= s.volume).unwrap_or(VOLUMES.len() - 1));
        set_sel(self.c.instrument, s.instrument as usize);
        check(self.c.only_free, s.sound_only_free);
        check(self.c.only_focus, s.sound_only_focus);
        check(self.c.sound_yield, s.sound_yield);
        set_sel(self.c.fade, FADES.iter().position(|&f| f >= s.fade - 1e-3).unwrap_or(2));
        check(self.c.schedule, !s.schedule.is_empty());
        self.fill_schedule_entries();
        for k in 0..2 {
            let (time, value) = s.schedule.get(k).map_or_else(
                || (if k == 0 { 7 * 60 } else { 20 * 60 }, library::WINDMILL.to_string()),
                |e| (e.0, e.1.clone()),
            );
            SetWindowTextW(self.c.sched_time[k], wide(&format_time(time)).as_ptr());
            let i = self.entries.iter().position(|e| e.value.eq_ignore_ascii_case(&value)).unwrap_or(0);
            set_sel(self.c.sched_entry[k], i);
        }
        self.fill_folders(&s.folders);
        set_sel(self.c.fit, s.fit.min(1) as usize);
        set_sel(self.c.battery, s.battery as usize);
        check(self.c.pause_covered, s.pause_when_covered);
        check(self.c.pause_remote, s.pause_remote);
        SetWindowTextW(self.c.programs, wide(&s.pause_programs.join("; ")).as_ptr());
        check(self.c.static_native, s.static_native);
        check(self.c.mouse, s.mouse);
        check(self.c.hotkeys, s.hotkeys);
        set_sel(self.c.language, s.language as usize);
        set_sel(self.c.design, s.design as usize);
        check(self.c.updates, s.update_check);
        check(self.c.update_auto, s.update_auto);
        check(self.c.update_previews, s.update_previews);
        self.update_mode();
    }

    unsafe fn read(&self) -> Settings {
        let mut s = self.settings.clone();
        s.monitor_mode = self.mode;
        s.monitor_wallpapers = if self.mode == 1 { self.picks.iter().skip(1).cloned().collect() } else { Vec::new() };
        for (f, c, values) in &self.c.combos {
            let sel = SendMessageW(*c, CB_GETCURSEL, 0, 0);
            if let Some(v) = usize::try_from(sel).ok().and_then(|i| values.get(i)) {
                f.set(&mut s, *v);
            }
        }
        let sel = |h: HWND| SendMessageW(h, CB_GETCURSEL, 0, 0).max(0) as usize;
        s.progress = self.checked(self.c.show_progress);
        s.sound = self.checked(self.c.sound);
        s.volume = VOLUMES[sel(self.c.volume).min(VOLUMES.len() - 1)];
        s.instrument = sel(self.c.instrument) as u32;
        s.sound_only_free = self.checked(self.c.only_free);
        s.sound_only_focus = self.checked(self.c.only_focus);
        s.sound_yield = self.checked(self.c.sound_yield);
        // The playlist is kept when "one wallpaper" is chosen, it only stops changing.
        s.playlist = self.playlist.clone();
        s.favorites = self.favorites.clone();
        s.collapsed = self.collapsed_now();
        s.categories = self.categories.clone();
        s.added_files = self.added_files.clone();
        let first = self.picks.first().cloned().unwrap_or_else(|| library::WINDMILL.into());
        if self.playlist_mode && !s.playlist.is_empty() {
            s.playlist_minutes = PLAYLIST_MINUTES[sel(self.c.playlist_minutes).min(PLAYLIST_MINUTES.len() - 1)];
            // It starts with the picked wallpaper if that is in it, else with its first.
            s.wallpaper = if s.playlist.iter().any(|p| p.eq_ignore_ascii_case(&first)) { first } else { s.playlist[0].clone() };
        } else {
            s.playlist_minutes = 0;
            s.wallpaper = first;
        }
        s.shuffle = self.checked(self.c.shuffle);
        s.fade = FADES[sel(self.c.fade).min(FADES.len() - 1)];
        s.schedule = Vec::new();
        if self.checked(self.c.schedule) {
            for k in 0..2 {
                let time = parse_time(&text(self.c.sched_time[k])).unwrap_or(if k == 0 { 7 * 60 } else { 20 * 60 });
                if let Some(e) = self.entries.get(sel(self.c.sched_entry[k])) {
                    s.schedule.push((time, e.value.clone()));
                }
            }
        }
        s.folders = list_texts(self.c.folders);
        s.fit = sel(self.c.fit) as u32;
        s.parkour_speed = sel(self.c.parkour_speed).min(2) as u32;
        s.parkour_theme = sel(self.c.parkour_theme).min(3) as u32;
        s.parkour_seed = text(self.c.parkour_seed).trim().parse().ok();
        s.battery = sel(self.c.battery) as u32;
        s.pause_when_covered = self.checked(self.c.pause_covered);
        s.pause_remote = self.checked(self.c.pause_remote);
        s.pause_programs = text(self.c.programs).split([';', ',']).map(str::trim).filter(|x| !x.is_empty()).map(String::from).collect();
        s.static_native = self.checked(self.c.static_native);
        s.mouse = self.checked(self.c.mouse);
        s.hotkeys = self.checked(self.c.hotkeys);
        s.language = sel(self.c.language) as u32;
        s.design = sel(self.c.design) as u32;
        s.update_check = self.checked(self.c.updates);
        s.update_auto = self.checked(self.c.update_auto);
        s.update_previews = self.checked(self.c.update_previews);
        s.clamp();
        s
    }

    /// Reset only controls on the selected page, leaving external switches and other pages alone.
    unsafe fn reset_page(&mut self) {
        let d = Settings::default();
        let select = |h: HWND, i: usize| { SendMessageW(h, CB_SETCURSEL, i, 0); };
        let check = |h: HWND, b: bool| { SendMessageW(h, BM_SETCHECK, b as usize, 0); };
        match self.page {
            PAGE_LOOK => {
                select(self.c.fit, d.fit as usize);
                for (field, control, values) in &self.c.combos {
                    let wanted = field.get(&d);
                    if let Some(i) = values.iter().position(|v| (v - wanted).abs() < 1e-6) { select(*control, i); }
                }
                check(self.c.show_progress, d.progress);
                select(self.c.parkour_speed, d.parkour_speed as usize);
                select(self.c.parkour_theme, d.parkour_theme as usize);
                SetWindowTextW(self.c.parkour_seed, wide("").as_ptr());
            }
            PAGE_SOUND => {
                check(self.c.sound, d.sound);
                select(self.c.volume, VOLUMES.iter().position(|&v| v == d.volume).unwrap_or(0));
                select(self.c.instrument, d.instrument as usize);
                check(self.c.only_free, d.sound_only_free);
                check(self.c.only_focus, d.sound_only_focus);
                check(self.c.sound_yield, d.sound_yield);
            }
            PAGE_CHANGING => {
                select(self.c.fade, FADES.iter().position(|&v| (v - d.fade).abs() < 1e-6).unwrap_or(0));
                check(self.c.schedule, false);
                SetWindowTextW(self.c.sched_time[0], wide("07:00").as_ptr());
                SetWindowTextW(self.c.sched_time[1], wide("20:00").as_ptr());
                select(self.c.sched_entry[0], 0);
                select(self.c.sched_entry[1], 0);
                let removed = list_texts(self.c.folders);
                SendMessageW(self.c.folders, LB_RESETCONTENT, 0, 0);
                self.folders_removed(&removed);
            }
            PAGE_SYSTEM => {
                select(self.c.battery, d.battery as usize);
                check(self.c.pause_covered, d.pause_when_covered);
                check(self.c.pause_remote, d.pause_remote);
                SetWindowTextW(self.c.programs, wide("").as_ptr());
                check(self.c.static_native, d.static_native);
                check(self.c.mouse, d.mouse);
                check(self.c.hotkeys, d.hotkeys);
                select(self.c.language, d.language as usize);
                select(self.c.design, d.design as usize);
                check(self.c.updates, d.update_check);
                check(self.c.update_auto, d.update_auto);
                check(self.c.update_previews, d.update_previews);
                crate::theme::refresh(d.design);
                self.apply_theme();
            }
            _ => {}
        }
    }

    // ---- the cat's page ----------------------------------------------------------------------------

    /// Show what `katze.ini` says.
    unsafe fn show_cat(&mut self) {
        let path = cat_path();
        self.cat_stamp = settings::stamp(&path);
        let c = CatConfig::load(&path);
        let select = |h: HWND, i: usize| {
            SendMessageW(h, CB_SETCURSEL, i, 0);
        };
        let coat = c.coat % COATS.len();
        select(self.c.cat_coat, coat);
        select(self.c.cat_character, Character::ALL.iter().position(|k| *k == Character::parse(&c.character)).unwrap_or(1));
        // A size set by hand shows as the nearest one; it is only changed when this is.
        let nearest = SIZE_CHOICES.iter().enumerate().min_by(|a, b| (a.1 - c.size).abs().total_cmp(&(b.1 - c.size).abs())).map_or(1, |(i, _)| i);
        select(self.c.cat_size, nearest);
        select(self.c.cat_sens, CAT_SENSITIVITY.iter().position(|s| s.0 == c.sensitivity).unwrap_or(2));
        select(self.c.cat_quality, c.quality.min(2) as usize);
        select(self.c.cat_guest_freq, c.visit_frequency.min(2) as usize);
        select(self.c.cat_dragon_freq, c.dragon_frequency.min(2) as usize);
        select(self.c.cat_slide_freq, c.slide_frequency.min(2) as usize);
        let check = |h: HWND, on: bool| {
            SendMessageW(h, BM_SETCHECK, on as usize, 0);
        };
        check(self.c.cat_play, c.play_sounds);
        check(self.c.cat_always, c.sounds);
        check(self.c.cat_house, c.live_in_cat_house);
        check(self.c.cat_primary, c.primary_only);
        check(self.c.cat_push, c.push_pointer);
        check(self.c.cat_guests, c.visitors);
        check(self.c.cat_dragon, c.dragon);
        check(self.c.cat_slide, c.slide);
        check(self.c.cat_slide_full, c.slide_fullscreen);
        for (k, &h) in self.c.cat_companions.iter().enumerate() {
            check(h, c.companions.contains(&(*COMPANION_SLOTS.start() + k as u8)));
        }
        check(self.c.cat_hotkey, c.hotkey);
        check(self.c.cat_capture, c.hide_from_capture);
        check(self.c.cat_ai_local, c.ai_local);
        check(self.c.cat_ai_bubbles, c.ai_bubbles);
        check(self.c.cat_ai_vision, c.ai_vision);
        check(self.c.cat_ai_cloud, c.ai_cloud);
        self.cat_enabled(&c);
        SetWindowTextW(self.c.cat_name, wide(&c.name).as_ptr());
        widgets::set_portrait(coat);
        InvalidateRect(self.c.portrait, std::ptr::null(), 0);
    }

    /// What depends on another switch is grayed while that is off; the buttons that ask her to do
    /// something work while she is there.
    unsafe fn cat_enabled(&self, c: &CatConfig) {
        let on = |h: HWND, yes: bool| {
            EnableWindow(h, yes as BOOL);
        };
        on(self.c.cat_guest_freq, c.visitors);
        on(self.c.cat_dragon_freq, c.dragon);
        on(self.c.cat_slide_freq, c.slide);
        on(self.c.cat_slide_full, c.slide);
        on(self.c.cat_ai_bubbles, c.ai_local);
        let there = crate::katze::running() != 0;
        for (&b, (_, _, id)) in self.c.cat_buttons.iter().zip(cat_actions()) {
            on(b, there && (id != crate::katze::ID_TALK || c.ai_cloud));
        }
    }

    /// Something on the cat's page was changed: write it to her file. The running cat reads it
    /// again by itself, so it takes effect at once and nothing else is touched.
    unsafe fn cat_changed(&mut self, id: u32) {
        let path = cat_path();
        let mut c = CatConfig::load(&path);
        let sel = |h: HWND| SendMessageW(h, CB_GETCURSEL, 0, 0).max(0) as usize;
        let on = |h: HWND| SendMessageW(h, BM_GETCHECK, 0, 0) as usize == BST_CHECKED;
        // Switching on a stage of the AI asks first, with the words her menu uses.
        let consent = |h: HWND, text: String| -> bool {
            if !on(h) {
                return true;
            }
            let yes = message_box(self.hwnd, &text, MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES;
            if !yes {
                SendMessageW(h, BM_SETCHECK, 0, 0);
            }
            yes
        };
        match id {
            ID_CAT_COAT => c.coat = sel(self.c.cat_coat),
            ID_CAT_CHARACTER => c.character = Character::ALL[sel(self.c.cat_character).min(Character::ALL.len() - 1)].name().to_string(),
            ID_CAT_SIZE => c.size = SIZE_CHOICES[sel(self.c.cat_size).min(SIZE_CHOICES.len() - 1)],
            ID_CAT_SENS => c.sensitivity = CAT_SENSITIVITY[sel(self.c.cat_sens).min(CAT_SENSITIVITY.len() - 1)].0.to_string(),
            ID_CAT_QUALITY => c.quality = sel(self.c.cat_quality).min(2) as u8,
            ID_CAT_SOUND_PLAY => c.play_sounds = on(self.c.cat_play),
            ID_CAT_SOUND_ALWAYS => c.sounds = on(self.c.cat_always),
            ID_CAT_HOUSE => c.live_in_cat_house = on(self.c.cat_house),
            ID_CAT_PRIMARY => c.primary_only = on(self.c.cat_primary),
            ID_CAT_PUSH => c.push_pointer = on(self.c.cat_push),
            ID_CAT_GUESTS => c.visitors = on(self.c.cat_guests),
            ID_CAT_GUEST_FREQ => c.visit_frequency = sel(self.c.cat_guest_freq).min(2) as u8,
            ID_CAT_DRAGON => c.dragon = on(self.c.cat_dragon),
            ID_CAT_DRAGON_FREQ => c.dragon_frequency = sel(self.c.cat_dragon_freq).min(2) as u8,
            ID_CAT_SLIDE => c.slide = on(self.c.cat_slide),
            ID_CAT_SLIDE_FREQ => c.slide_frequency = sel(self.c.cat_slide_freq).min(2) as u8,
            ID_CAT_SLIDE_FULL => c.slide_fullscreen = on(self.c.cat_slide_full),
            ID_CAT_HOTKEY => c.hotkey = on(self.c.cat_hotkey),
            ID_CAT_CAPTURE => c.hide_from_capture = on(self.c.cat_capture),
            ID_CAT_AI_BUBBLES => c.ai_bubbles = on(self.c.cat_ai_bubbles),
            ID_CAT_AI_LOCAL => {
                if !consent(self.c.cat_ai_local, crate::katze::consent_local()) {
                    return;
                }
                c.ai_local = on(self.c.cat_ai_local);
            }
            ID_CAT_AI_VISION => {
                if !consent(self.c.cat_ai_vision, crate::katze::consent_vision()) {
                    return;
                }
                c.ai_vision = on(self.c.cat_ai_vision);
            }
            ID_CAT_AI_CLOUD => {
                if !consent(self.c.cat_ai_cloud, crate::katze::consent_cloud()) {
                    return;
                }
                c.ai_cloud = on(self.c.cat_ai_cloud);
            }
            x if (ID_CAT_COMPANION..ID_CAT_COMPANION + 4).contains(&x) => {
                let k = (x - ID_CAT_COMPANION) as usize;
                let slot = *COMPANION_SLOTS.start() + k as u8;
                c.companions.retain(|&n| n != slot);
                if on(self.c.cat_companions[k]) {
                    c.companions.push(slot);
                }
                c.companions.sort_unstable();
            }
            _ => return,
        }
        if let Err(e) = c.save(&path) {
            message_box(self.hwnd, &format!("{}\n{e}", tr("Die Einstellungen der Katze konnten nicht gespeichert werden:", "The cat's settings could not be saved:")), MB_OK | MB_ICONERROR);
        }
        self.cat_stamp = settings::stamp(&path);
        self.cat_enabled(&c);
        if id == ID_CAT_COAT {
            widgets::set_portrait(c.coat % COATS.len());
            InvalidateRect(self.c.portrait, std::ptr::null(), 0);
        }
    }

    unsafe fn apply_theme(&self) {
        crate::theme::redraw(self.hwnd);
        crate::launcher_preview::refresh_theme();
        let p = widgets::palette();
        SendMessageW(self.list, 0x1001, 0, p.card as isize); // LVM_SETBKCOLOR
        SendMessageW(self.list, 0x1026, 0, p.card as isize); // LVM_SETTEXTBKCOLOR
        SendMessageW(self.list, 0x1024, 0, p.text as isize); // LVM_SETTEXTCOLOR
        InvalidateRect(self.list, std::ptr::null(), 1);
        InvalidateRect(self.hwnd, std::ptr::null(), 1);
    }

    unsafe fn checked(&self, h: HWND) -> bool {
        SendMessageW(h, BM_GETCHECK, 0, 0) as usize == BST_CHECKED
    }

    /// Something was changed: while the wallpaper runs it is saved and shown shortly after
    /// (a moment later, so typing or quick clicks are taken together).
    unsafe fn changed(&mut self) {
        self.dirty = true;
        if RUNNING.load(Ordering::Relaxed) && !self.outdated {
            SetTimer(self.hwnd, TIMER_APPLY, 300, std::ptr::null());
        }
    }

    /// Save and show the changes in the running wallpaper.
    unsafe fn apply_live(&mut self) {
        KillTimer(self.hwnd, TIMER_APPLY);
        if !self.dirty || install::running() == 0 {
            return;
        }
        let s = self.read();
        if s == self.settings {
            self.dirty = false;
            return;
        }
        if let Err(e) = s.save(&settings::path()) {
            message_box(self.hwnd, &format!("{}\n{e}", tr("Die Einstellungen konnten nicht gespeichert werden:", "The settings could not be saved:")), MB_OK | MB_ICONERROR);
            return;
        }
        if s.language != self.settings.language {
            // The window keeps its language until reopened, the shortcut and entry change now.
            install::refresh_entries(s.language);
        }
        self.settings = s;
        self.dirty = false;
        install::reload_settings();
        self.note = Some(tr("Gespeichert.", "Saved."));
        self.refresh_status();
    }

    // ---- updates -------------------------------------------------------------------------------

    unsafe fn show_update_state(&self) {
        let (button, status, enabled) = update_texts(&self.update_state);
        SetWindowTextW(self.update_button, wide(&button).as_ptr());
        SetWindowTextW(self.update_status, wide(&status).as_ptr());
        EnableWindow(self.update_button, enabled as BOOL);
    }

    /// Opening the window looks for a new version too (switched on, not too often, not on a
    /// metered connection), quietly: the line only changes when there is one.
    unsafe fn update_check_on_open(&mut self) {
        if !update::due(&self.settings) || update::metered() {
            return;
        }
        // The time is not remembered (not in the file, and not in `self.settings`, which later
        // saves would write): the wallpaper's own check, the one that installs by itself, must not
        // be skipped because the window looked a moment earlier. The window looks once per opening.
        self.start_update_check();
    }

    unsafe fn start_update_check(&mut self) {
        self.update_state = UpdateState::Checking;
        self.show_update_state();
        let (slot, hwnd) = (self.update_slot.clone(), self.hwnd);
        update::spawn_check(self.checked(self.c.update_previews), move |result| {
            if let Ok(mut s) = slot.lock() {
                *s = Some(UpdateDone::Checked(result));
            }
            PostMessageW(hwnd, WM_UPDATE_DONE, 0, 0);
        });
    }

    unsafe fn update_button_pressed(&mut self) {
        let UpdateState::Found(info) = self.update_state.clone() else {
            self.start_update_check();
            return;
        };
        let text = format!(
            "{} {} → {}\n\n{}",
            tr("Windmühle aktualisieren?", "Update the wallpaper?"),
            install::VERSION,
            info.version,
            tr(
                "Die neue Version wird von GitHub geladen, geprüft und installiert; der Hintergrund startet danach neu. Deine Einstellungen bleiben, dieses Fenster schließt sich.",
                "The new version is downloaded from GitHub, checked and installed; the wallpaper starts again afterwards. Your settings stay; this window closes.",
            )
        );
        if message_box(self.hwnd, &text, MB_YESNO | MB_ICONQUESTION) != IDYES {
            return;
        }
        // Changes not saved yet go into the file first, so the update keeps them.
        if self.dirty {
            let s = self.read();
            if s.save(&settings::path()).is_ok() {
                self.settings = s;
                self.dirty = false;
                install::reload_settings();
            }
        }
        self.update_state = UpdateState::Downloading(info.version.clone());
        self.show_update_state();
        let (slot, hwnd) = (self.update_slot.clone(), self.hwnd);
        update::download_in_background(info, move |result| {
            if let Ok(mut s) = slot.lock() {
                *s = Some(UpdateDone::Downloaded(result));
            }
            PostMessageW(hwnd, WM_UPDATE_DONE, 0, 0);
        });
    }

    unsafe fn update_done(&mut self) {
        let Some(done) = self.update_slot.lock().ok().and_then(|mut s| s.take()) else { return };
        match done {
            UpdateDone::Checked(Ok(Some(info))) => {
                // A running wallpaper installs it by itself if that is switched on.
                install::tell_update_found();
                self.update_state = UpdateState::Found(info);
            }
            UpdateDone::Checked(Ok(None)) => self.update_state = UpdateState::Current,
            UpdateDone::Checked(Err(e)) => self.update_state = UpdateState::Failed(e),
            UpdateDone::Downloaded(result) => match result.and_then(|file| update::start_installer(&file)) {
                Ok(()) => {
                    // The new version stops the wallpaper, installs itself and starts it again.
                    DestroyWindow(self.hwnd);
                    return;
                }
                Err(e) => {
                    self.update_state = UpdateState::Failed(e.clone());
                    message_box(self.hwnd, &format!("{}\n{e}", tr("Das Update ging nicht:", "The update failed:")), MB_OK | MB_ICONERROR);
                }
            },
        }
        self.show_update_state();
    }

    unsafe fn refresh_status(&mut self) {
        let running = install::running() != 0;
        RUNNING.store(running, Ordering::Relaxed);
        widgets::label(self.status, Surface::Window, if running && !self.outdated { Role::Good } else { Role::Text });
        let mut text = if !running {
            tr("○  Läuft gerade nicht. „Starten“ zeigt deine Auswahl als Hintergrund.", "○  Not running. \"Start\" shows your choice as the wallpaper.").to_string()
        } else if self.outdated {
            tr("●  Eine ältere Version läuft. „Übernehmen“ ersetzt sie durch diese.", "●  An older version is running. \"Apply\" replaces it with this one.").to_string()
        } else {
            tr("●  Läuft. Jede Änderung wird sofort übernommen.", "●  Running. Every change is applied at once.").to_string()
        };
        if let Some(note) = self.note {
            text = format!("{text}  {note}");
        }
        SetWindowTextW(self.status, wide(&text).as_ptr());
        let button = if !running {
            tr("Starten", "Start")
        } else if self.outdated {
            tr("Übernehmen", "Apply")
        } else {
            tr("Fertig", "Done")
        };
        SetWindowTextW(self.start, wide(button).as_ptr());
        EnableWindow(self.stop, running as BOOL);
        EnableWindow(self.uninstall, install::is_installed() as BOOL);
        let hint = if install::is_installed() {
            tr("Das Symbol unten rechts in der Taskleiste hat ein Menü mit vielen dieser Einstellungen.", "The icon at the bottom right of the taskbar has a menu with many of these settings.")
        } else {
            tr("„Starten“ richtet alles für dein Benutzerkonto ein (ohne Adminrechte).", "\"Start\" sets everything up for your user account (no admin rights).")
        };
        SetWindowTextW(self.hint, wide(hint).as_ptr());
        let cat = crate::katze::wanted();
        if self.c.cat_seen != Some(cat) {
            self.c.cat_seen = Some(cat);
            SendMessageW(self.c.cat, BM_SETCHECK, cat as usize, 0);
            SendMessageW(self.c.cat_setup, BM_SETCHECK, cat as usize, 0);
        }
        ShowWindow(self.c.cat_setup, if install::is_installed() { 0 } else { SW_SHOW });
        if self.page == PAGE_CAT {
            self.cat_enabled(&CatConfig::load(&cat_path()));
        }
    }

    unsafe fn save_autostart(&self, exe: &std::path::Path) {
        let on = self.checked(self.c.autostart);
        if !install::set_autostart(on.then_some(exe)) {
            SendMessageW(self.c.autostart, BM_SETCHECK, install::autostart_for(exe) as usize, 0);
            message_box(self.hwnd, tr("Der Autostart-Eintrag konnte nicht geändert werden.", "The autostart entry could not be changed."), MB_OK | MB_ICONWARNING);
        }
    }

    unsafe fn handle(&mut self, m: Msg) {
        match m {
            Msg::Command(id) if (ID_NAV..ID_NAV + PAGES as u32).contains(&id) => self.select_page((id - ID_NAV) as usize),
            Msg::ComboChanged(id) if matches!(id, ID_CAT_COAT | ID_CAT_SIZE | ID_CAT_SENS | ID_CAT_CHARACTER | ID_CAT_QUALITY | ID_CAT_GUEST_FREQ | ID_CAT_DRAGON_FREQ | ID_CAT_SLIDE_FREQ) => self.cat_changed(id),
            Msg::Command(id) if matches!(id, ID_CAT_SOUND_PLAY | ID_CAT_SOUND_ALWAYS | ID_CAT_HOUSE..=ID_CAT_AI_CLOUD) && !matches!(id, ID_CAT_GUEST_FREQ | ID_CAT_DRAGON_FREQ | ID_CAT_SLIDE_FREQ | ID_CAT_QUALITY) => self.cat_changed(id),
            Msg::Command(id) if (ID_CAT_DO..ID_CAT_DO + 11).contains(&id) => {
                crate::katze::command(cat_actions()[(id - ID_CAT_DO) as usize].2);
            }
            Msg::Command(ID_CAT_MENU) => crate::katze::open_menu(),
            Msg::Theme => {
                crate::theme::refresh(SendMessageW(self.c.design, CB_GETCURSEL, 0, 0).max(0) as u32);
                self.apply_theme();
            }
            Msg::Timer(TIMER_APPLY) => self.apply_live(),
            Msg::Timer(_) => {
                let stamp = settings::stamp(&settings::path());
                if stamp != self.theme_stamp {
                    self.theme_stamp = stamp;
                    let saved = Settings::load(&settings::path()).design;
                    let selected = SendMessageW(self.c.design, CB_GETCURSEL, 0, 0).max(0) as u32;
                    if selected == self.settings.design && saved != selected {
                        self.settings.design = saved;
                        SendMessageW(self.c.design, CB_SETCURSEL, saved as usize, 0);
                        crate::theme::refresh(saved);
                        self.apply_theme();
                    }
                }
                // The tray menu can change startup while Settings is open. Until the first
                // Start, the sidebar holds the user's choice and there is no entry to read.
                let exe = install::installed_exe();
                if exe.exists() {
                    let on = install::autostart_for(&exe);
                    if self.checked(self.c.autostart) != on {
                        SendMessageW(self.c.autostart, BM_SETCHECK, on as usize, 0);
                    }
                }
                // She is changed from her own menu too.
                if settings::stamp(&cat_path()) != self.cat_stamp {
                    self.show_cat();
                }
                let running = install::running() != 0;
                if running != RUNNING.load(Ordering::Relaxed) {
                    self.note = None;
                    self.refresh_status();
                }
            }
            Msg::Thumb(i) => {
                let pic = self.thumbs.lock().ok().and_then(|v| v.get(i).cloned().flatten());
                if let Some(pic) = pic {
                    if i < self.entries.len() {
                        let bmp = self.picture_bitmap(Some(&pic));
                        ImageList_Replace(self.images, i as i32, bmp, 0);
                        DeleteObject(bmp);
                        if let Some(row) = self.visible.iter().position(|&n| n == i) {
                            SendMessageW(self.list, LVM_REDRAWITEMS, row, row as isize);
                        }
                    }
                }
            }
            Msg::ListChanged { item, new, old } => {
                if item < 0 {
                    return;
                }
                let Some(&i) = self.visible.get(item as usize) else { return };
                if self.playlist_mode {
                    if new & LVIS_SELECTED != 0 && old & LVIS_SELECTED == 0 {
                        self.last_preview = self.entries.get(i).map(|e| e.value.clone());
                        self.update_hint();
                        self.update_favorite();
                    }
                    // The space bar ticks or unticks (clicks come as Msg::Clicked).
                    let (now, was) = ((new & LVIS_STATEIMAGEMASK) >> 12, (old & LVIS_STATEIMAGEMASK) >> 12);
                    if now != was && now != 0 && was != 0 {
                        let v = self.entries.get(i).map(|e| e.value.clone()).unwrap_or_default();
                        self.last_preview = Some(v.clone());
                        if now == 2 {
                            if !self.playlist.iter().any(|p| p.eq_ignore_ascii_case(&v)) {
                                self.playlist.push(v);
                            }
                        } else {
                            self.playlist.retain(|p| !p.eq_ignore_ascii_case(&v));
                        }
                        self.update_hint();
                        self.show_windmill_rows();
                        self.changed();
                    }
                } else if self.monitors < 2 && new & LVIS_SELECTED != 0 && old & LVIS_SELECTED == 0 {
                    self.pick(i);
                }
            }
            Msg::ContextMenu { x, y } => self.context_menu(x, y),
            Msg::DragStart(item) => {
                match self.visible.get(item as usize) {
                    Some(&i) if GetKeyState(VK_LBUTTON) < 0 => {
                        self.drag = Some((i, None));
                        self.drag_move();
                    }
                    _ => self.drag_end(false),
                }
            }
            Msg::DragMove => self.drag_move(),
            Msg::DragEnd(drop) => self.drag_end(drop),
            Msg::Clicked(item) => {
                if item >= 0 {
                    if let Some(&i) = self.visible.get(item as usize) {
                        if self.playlist_mode {
                            self.toggle(i);
                        } else if self.monitors > 1 {
                            // With several monitors a click asks where; one monitor needs no asking.
                            self.pick(i);
                        }
                    }
                }
            }
            Msg::Command(ID_MODE_ONE) | Msg::Command(ID_MODE_PLAYLIST) => {
                let on = matches!(m, Msg::Command(ID_MODE_PLAYLIST));
                if on != self.playlist_mode {
                    self.playlist_mode = on;
                    if on && self.playlist.is_empty() {
                        // Start the playlist with what runs now.
                        if let Some(p) = self.picks.first().cloned() {
                            self.playlist.push(p);
                        }
                    }
                    self.update_mode();
                    self.changed();
                }
            }
            Msg::Command(ID_PAGE_DEFAULTS) => {
                let prompt = tr("Diesen Abschnitt auf die Standardwerte zurücksetzen? Andere Abschnitte bleiben erhalten. Autostart und Katze werden nicht geändert.", "Reset this section to defaults? Other sections are preserved. Autostart and the cat are not changed.");
                if message_box(self.hwnd, prompt, MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES {
                    SUPPRESS_COMMANDS.set(true);
                    self.reset_page();
                    SUPPRESS_COMMANDS.set(false);
                    self.changed();
                }
            }
            Msg::Command(ID_MOVE_UP) | Msg::Command(ID_MOVE_DOWN) => {
                let delta = if matches!(m, Msg::Command(ID_MOVE_UP)) { -1 } else { 1 };
                if let Some(value) = self.playlist_selection().map(str::to_owned) {
                    if move_playlist(&mut self.playlist, &value, delta) { self.update_hint(); self.changed(); }
                }
            }
            Msg::Command(ID_FAVORITE) => {
                if let Some(value) = self.selected_value().map(str::to_owned) {
                    if self.checked(self.favorite) {
                        if !self.favorites.iter().any(|v| v.eq_ignore_ascii_case(&value)) { self.favorites.push(value); }
                    } else { self.favorites.retain(|v| !v.eq_ignore_ascii_case(&value)); }
                    self.fill_list();
                    self.changed();
                }
            }
            Msg::Command(ID_PREVIEW) => {
                let m = if self.mode == 1 { self.target } else { 0 };
                let value = if self.playlist_mode { self.last_preview.as_ref().or_else(|| self.playlist.first()) } else { self.picks.get(m) };
                if let Some(value) = value {
                    if let Err(e) = crate::launcher_preview::open(self.hwnd, value, &self.read()) {
                        message_box(self.hwnd, &e, MB_OK | MB_ICONINFORMATION);
                    }
                }
            }
            // The first-setup choice only says whether she is wanted; the wallpaper starts her.
            Msg::Command(ID_CAT_SETUP) => {
                let on = self.checked(self.c.cat_setup);
                crate::katze::set_wanted(on);
                self.c.cat_seen = None;
                self.refresh_status();
            }
            Msg::Command(ID_CAT) => {
                if self.checked(self.c.cat) {
                    let exe = if install::is_installed() { install::installed_exe() } else { std::env::current_exe().unwrap_or_default() };
                    if let Err(e) = crate::katze::start(&exe) {
                        message_box(self.hwnd, &e, MB_OK | MB_ICONWARNING);
                    }
                } else {
                    crate::katze::set_wanted(false);
                    crate::katze::stop();
                }
            }
            Msg::Command(ID_AUTOSTART) => {
                if install::is_installed() {
                    self.save_autostart(&install::installed_exe());
                }
            }
            Msg::Search | Msg::ComboChanged(ID_FILTER) => self.fill_list(),
            Msg::ComboChanged(ID_DESIGN) => {
                crate::theme::refresh(SendMessageW(self.c.design, CB_GETCURSEL, 0, 0).max(0) as u32);
                self.apply_theme();
                self.changed();
            }
            // Choosing a folder in the list is not a change of the settings.
            Msg::ComboChanged(ID_FOLDERS) => self.update_folder_buttons(),
            Msg::ComboChanged(ID_LANGUAGE) => {
                self.note = Some(tr("Die Sprache gilt beim nächsten Öffnen.", "The language applies the next time this opens."));
                self.refresh_status();
                self.changed();
            }
            Msg::ComboChanged(_) | Msg::Edited => self.changed(),
            // Dropped files are kept in the list of added files, dropped folders become library folders.
            Msg::Dropped(files) => self.add_paths(files),
            Msg::Command(ID_ADD_FILE) => {
                if let Some(p) = pick_file(self.hwnd) {
                    self.add_paths(vec![p]);
                }
            }
            Msg::Command(ID_ADD_FOLDER) => {
                if let Some(dir) = pick_folder(self.hwnd) {
                    if let Some(i) = self.add_folder(&dir) {
                        self.pick(i);
                    }
                }
            }
            Msg::DeleteKey => self.delete_key(),
            Msg::Command(ID_UPDATE_NOW) => self.update_button_pressed(),
            Msg::Update => self.update_done(),
            Msg::Command(ID_REMOVE_FOLDER) => {
                let sel = SendMessageW(self.c.folders, LB_GETCURSEL, 0, 0);
                if let Some(dir) = usize::try_from(sel).ok().and_then(|i| list_text(self.c.folders, i).map(|d| (i, d))) {
                    SendMessageW(self.c.folders, LB_DELETESTRING, dir.0, 0);
                    self.folders_removed(std::slice::from_ref(&dir.1));
                    self.changed();
                    SetFocus(self.c.folders);
                }
            }
            Msg::Command(ID_START) => {
                if RUNNING.load(Ordering::Relaxed) && !self.outdated {
                    self.apply_live();
                    DestroyWindow(self.hwnd);
                } else {
                    self.apply();
                }
            }
            Msg::Command(ID_STOP) => {
                KillTimer(self.hwnd, TIMER_APPLY);
                install::stop_wallpaper();
                self.note = Some(tr("Beendet.", "Stopped."));
                self.refresh_status();
            }
            Msg::Command(ID_DEFAULTS) => {
                let ask = tr(
                    "Alle Einstellungen auf die Standardwerte zurücksetzen?\n\nDer gewählte Hintergrund und deine Ordner bleiben.",
                    "Reset every setting to its default?\n\nThe chosen wallpaper and your folders stay.",
                );
                if message_box(self.hwnd, ask, MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES {
                    let cur = self.read();
                    let d = Settings { seed: self.settings.seed, wallpaper: cur.wallpaper, folders: cur.folders, added_files: cur.added_files, collapsed: cur.collapsed, categories: cur.categories, ..Settings::default() };
                    SUPPRESS_COMMANDS.set(true);
                    self.show(&d);
                    SUPPRESS_COMMANDS.set(false);
                    self.changed();
                }
            }
            Msg::Command(ID_UNINSTALL) => {
                if confirm_uninstall(self.hwnd) {
                    install::uninstall();
                    message_box(self.hwnd, tr("Die Windmühle wurde entfernt.", "The wallpaper was removed."), MB_OK | MB_ICONINFORMATION);
                    DestroyWindow(self.hwnd);
                }
            }
            Msg::Command(ID_CLOSE) => {
                if RUNNING.load(Ordering::Relaxed) && !self.outdated {
                    self.apply_live();
                }
                // Folding groups in or out is no change to apply, but it is remembered.
                let folded = self.collapsed_now();
                let path = settings::path();
                if (folded != self.settings.collapsed || self.categories != self.settings.categories || self.added_files != self.settings.added_files) && !self.outdated && path.exists() {
                    let mut s = Settings::load(&path);
                    s.collapsed = folded;
                    s.categories = self.categories.clone();
                    s.added_files = self.added_files.clone();
                    let _ = s.save(&path);
                }
                DestroyWindow(self.hwnd);
            }
            // Tick boxes on the tabs.
            Msg::Command(_) => self.changed(),
        }
    }

    /// Set up (or update) the installed copy, save the settings, then apply them live or start.
    unsafe fn apply(&mut self) {
        KillTimer(self.hwnd, TIMER_APPLY);
        let s = self.read();
        let first_setup = !install::is_installed();
        let exe = match install::install() {
            Ok(exe) => exe,
            Err(e) => {
                message_box(self.hwnd, &format!("{}\n{e}", tr("Die Windmühle konnte nicht eingerichtet werden:", "The wallpaper could not be set up:")), MB_OK | MB_ICONERROR);
                return;
            }
        };
        // A wallpaper started from somewhere else (an older copy) makes way for the installed one.
        if install::running_exe().is_some_and(|r| !install::same_exe(&r, &exe)) {
            install::stop_wallpaper();
        }
        // Save only now: a wallpaper that quits writes its own settings on the way out.
        if let Err(e) = s.save(&settings::path()) {
            message_box(self.hwnd, &format!("{}\n{e}", tr("Die Einstellungen konnten nicht gespeichert werden:", "The settings could not be saved:")), MB_OK | MB_ICONERROR);
            return;
        }
        if s.language != self.settings.language {
            crate::i18n::set_language(s.language);
            // The shortcut and the "Apps & Features" entry follow the language.
            install::refresh_entries(s.language);
        }
        self.settings = s;
        // Existing installations save on click. Applying other changes must not undo
        // a more recent choice made from the tray.
        if first_setup {
            self.save_autostart(&exe);
        }
        if install::running() != 0 {
            install::reload_settings();
            self.note = Some(tr("Übernommen.", "Applied."));
        } else {
            match install::start_wallpaper(&exe) {
                Ok(()) => {
                    self.note = Some(tr("Gestartet.", "Started."));
                    // Show "running" as soon as the wallpaper is up.
                    for _ in 0..40 {
                        if install::running() != 0 {
                            break;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(50));
                    }
                }
                Err(e) => {
                    message_box(self.hwnd, &e, MB_OK | MB_ICONERROR);
                }
            }
        }
        self.outdated = outdated();
        self.refresh_status();
    }
}

/// Whether the running wallpaper is another program than this one (an older version).
fn outdated() -> bool {
    let (Some(running), Ok(me)) = (install::running_exe(), std::env::current_exe()) else { return false };
    if running.to_string_lossy().eq_ignore_ascii_case(&me.to_string_lossy()) {
        return false;
    }
    match (std::fs::read(&running), std::fs::read(&me)) {
        (Ok(a), Ok(b)) => a != b,
        _ => true,
    }
}

fn minutes_short(m: u32) -> String {
    if m >= 60 && m % 60 == 0 {
        format!("{} {} {}", tr("alle", "every"), m / 60, if m == 60 { tr("Stunde", "hour") } else { tr("Stunden", "hours") })
    } else {
        format!("{} {m} min", tr("alle", "every"))
    }
}

/// The text of an edit control.
pub(crate) fn text(h: HWND) -> String {
    unsafe {
        let n = GetWindowTextLengthW(h).max(0) as usize;
        let mut buf = vec![0u16; n + 1];
        GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32);
        from_wide(&buf)
    }
}

/// Ask for a video, image, GIF or shader.
unsafe fn pick_file(owner: HWND) -> Option<PathBuf> {
    let filter: Vec<u16> = format!(
        "{}\0*.mp4;*.m4v;*.webm;*.mkv;*.mov;*.wmv;*.avi;*.gif;*.png;*.jpg;*.jpeg;*.bmp;*.tif;*.tiff;*.webp;*.glsl;*.frag;*.hlsl\0{}\0*.*\0\0",
        tr("Videos, Bilder, GIFs und Shader", "Videos, images, GIFs and shaders"),
        tr("Alle Dateien", "All files")
    )
    .encode_utf16()
    .collect();
    let mut file = vec![0u16; 1024];
    let title = wide(tr("Hintergrund auswählen", "Choose a wallpaper"));
    let mut ofn: OPENFILENAMEW = std::mem::zeroed();
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = owner;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.nFilterIndex = 1;
    ofn.lpstrFile = file.as_mut_ptr();
    ofn.nMaxFile = file.len() as u32;
    ofn.lpstrTitle = title.as_ptr();
    ofn.Flags = OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_HIDEREADONLY;
    (GetOpenFileNameW(&mut ofn) != 0).then(|| PathBuf::from(from_wide(&file)))
}

/// Ask for a folder.
unsafe fn pick_folder(owner: HWND) -> Option<PathBuf> {
    let title = wide(tr("Ordner mit Videos und Bildern auswählen", "Choose a folder with videos and images"));
    let mut name = vec![0u16; 1024];
    let bi = BROWSEINFOW {
        hwndOwner: owner,
        pidlRoot: std::ptr::null(),
        pszDisplayName: name.as_mut_ptr(),
        lpszTitle: title.as_ptr(),
        ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE,
        lpfn: std::ptr::null(),
        lParam: 0,
        iImage: 0,
    };
    let pidl = SHBrowseForFolderW(&bi);
    if pidl.is_null() {
        return None;
    }
    let mut path = vec![0u16; 1024];
    let ok = SHGetPathFromIDListW(pidl, path.as_mut_ptr()) != 0;
    CoTaskMemFree(pidl);
    ok.then(|| PathBuf::from(from_wide(&path)))
}

#[cfg(test)]
#[path = "launcher_shots.rs"]
mod shots;

#[cfg(test)]
mod filter_tests {
    use super::*;

    #[test]
    fn playlist_order_moves_without_losing_entries() {
        let mut values = vec!["one".to_string(), "two".to_string(), "three".to_string()];
        assert!(move_playlist(&mut values, "TWO", -1));
        assert_eq!(values, ["two", "one", "three"]);
        assert!(!move_playlist(&mut values, "two", -1));
        assert!(move_playlist(&mut values, "two", 1));
        assert_eq!(values, ["one", "two", "three"]);
        assert!(!move_playlist(&mut values, "missing", 1));
    }

    #[test]
    fn search_and_type_both_limit_results() {
        let entry = Entry { title: "Sunny Forest".into(), kind: Kind::Image, source: "", value: "C:\\pictures\\Forest.png".into(), preview: None };
        assert!(matches_filter(&entry, "forest", 4, &[]));
        assert!(matches_filter(&entry, "pictures", 0, &[]));
        assert!(!matches_filter(&entry, "ocean", 4, &[]));
        assert!(!matches_filter(&entry, "forest", 3, &[]));
        assert!(!matches_filter(&entry, "", 7, &[]));
        assert!(matches_filter(&entry, "forest", 7, &[entry.value.to_uppercase()]));
    }
}
