//! The tray menu: what it lists and what each entry does. A port of `show_menu`, `scene_menu`,
//! `command` and `status_line` of the Windows `app.rs`, with the same command ids.

use windmill_cat::mood::Character;
use windmill_core::STYLES;

use super::State;
use crate::i18n::tr;
use crate::library::{self, Kind};
use crate::linux::control::Command;
use crate::settings::{self, minutes, number, Settings, FPS_CHOICES, GLOW_CHOICES, POINT_CHOICES, RESEED_CHOICES, SPEED_CHOICES, STYLE_CYCLE_CHOICES, TRAIL_CHOICES};

const ID_STYLE: i32 = 100;
const ID_POINTS: i32 = 200;
const ID_SPEED: i32 = 300;
const ID_CLOCKWISE: i32 = 400;
const ID_COUNTER: i32 = 401;
const ID_START: i32 = 410;
const ID_TRAIL: i32 = 420;
const ID_GLOW: i32 = 440;
const ID_FPS: i32 = 460;
const ID_RESEED: i32 = 480;
const ID_STYLE_CYCLE: i32 = 500;
const ID_PROGRESS: i32 = 520;
const ID_PROGRESS_RESET: i32 = 521;
const ID_PROGRESS_FROM_START: i32 = 540;
const ID_PROGRESS_FROM_BOOT: i32 = 541;
const ID_NEW_POINTS: i32 = 600;
const ID_PAUSE: i32 = 601;
const ID_PAUSE_COVERED: i32 = 602;
const ID_AUTOSTART: i32 = 603;
const ID_SETTINGS: i32 = 604;
const ID_SOUND: i32 = 605;
const ID_NEXT: i32 = 606;
const ID_CAT: i32 = 608;
const ID_FIT: i32 = 610;
const ID_MONITORS: i32 = 620;
const ID_DESIGN: i32 = 630;
const ID_CHARACTER: i32 = 640;
const ID_QUIT: i32 = 699;
const ID_SCENE: i32 = 1000;
const MAX_SCENES: usize = 900;

// Entries without a command. D-Bus menus need an id for each, and it must stay the same while the
// entry stays, or an open menu rebuilds.
const SUB_WALLPAPER: i32 = 2000;
const SUB_FIT: i32 = 2001;
const SUB_MONITORS: i32 = 2002;
const SUB_WINDMILL: i32 = 2003;
const SUB_PROGRESS: i32 = 2004;
const SUB_STYLE: i32 = 2005;
const SUB_POINTS: i32 = 2006;
const SUB_SPEED: i32 = 2007;
const SUB_DIRECTION: i32 = 2008;
const SUB_START: i32 = 2009;
const SUB_TRAIL: i32 = 2010;
const SUB_GLOW: i32 = 2011;
const SUB_FPS: i32 = 2012;
const SUB_RESEED: i32 = 2013;
const SUB_CYCLE: i32 = 2014;
const SUB_DESIGN: i32 = 2015;
const SUB_CHARACTER: i32 = 2016;
const SUB_PER_MONITOR: i32 = 2100;
const LABEL_STATUS: i32 = 3000;
const LABEL_EXPERIMENTAL: i32 = 3100;
const SEPARATORS: i32 = 10_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Toggle {
    None,
    Check(bool),
    Radio(bool),
}

/// One entry; with children it is a submenu.
#[derive(Clone, PartialEq, Debug)]
pub struct Item {
    pub id: i32,
    pub label: String,
    pub separator: bool,
    pub enabled: bool,
    pub toggle: Toggle,
    pub children: Vec<Item>,
}

impl Item {
    fn new(id: i32, label: &str) -> Item {
        Item { id, label: label.to_string(), separator: false, enabled: true, toggle: Toggle::None, children: Vec::new() }
    }

    pub fn find(&self, id: i32) -> Option<&Item> {
        if self.id == id {
            return Some(self);
        }
        self.children.iter().find_map(|c| c.find(id))
    }
}

struct Menu {
    item: Item,
    separators: i32,
}

impl Menu {
    fn new(id: i32, title: &str) -> Menu {
        Menu { item: Item::new(id, title), separators: 0 }
    }

    fn push(&mut self, item: Item) {
        self.item.children.push(item);
    }

    fn item(&mut self, id: i32, text: &str) {
        self.push(Item::new(id, text));
    }

    fn check(&mut self, id: i32, text: &str, on: bool) {
        self.push(Item { toggle: Toggle::Check(on), ..Item::new(id, text) });
    }

    fn radio(&mut self, id: i32, text: &str, on: bool) {
        self.push(Item { toggle: Toggle::Radio(on), ..Item::new(id, text) });
    }

    fn label(&mut self, id: i32, text: &str) {
        self.push(Item { enabled: false, ..Item::new(id, text) });
    }

    fn separator(&mut self) {
        let id = SEPARATORS + self.item.id * 16 + self.separators;
        self.separators += 1;
        self.push(Item { separator: true, ..Item::new(id, "") });
    }

    fn submenu(&mut self, sub: Menu) {
        self.push(sub.item);
    }
}

/// What the menu needs besides the engine's state.
pub struct Facts<'a> {
    pub state: &'a State,
    pub entries: &'a [library::Entry],
    pub autostart: bool,
    pub cat: bool,
    /// The cat's personality, from `katze.ini`.
    pub character: Character,
    /// Minutes after local midnight, for the schedule.
    pub minute: u32,
}

/// What the scene entries stand for: the screen (None: all) and the library value.
pub type Scenes = Vec<(Option<usize>, String)>;

/// The first screen's title with what is going on, then its status line.
pub fn status_line(state: &State) -> String {
    let first = state.screens.first();
    let title = first.map_or(String::new(), |s| s.title.clone());
    let mut t = format!("{title}{}", status_suffix(state));
    if let Some(status) = first.map(|s| &s.status).filter(|s| !s.is_empty()) {
        t.push('\n');
        t.push_str(status);
    }
    t
}

fn status_suffix(state: &State) -> String {
    if let Some(e) = state.screens.iter().find_map(|s| s.error.as_ref()) {
        format!(" · {}: {e}", tr("Fehler", "Error"))
    } else if state.paused {
        format!(" · {}", tr("pausiert", "paused"))
    } else if let Some(r) = &state.resting {
        format!(" · {} ({r})", tr("ruht", "resting"))
    } else if let Some(reason) = state.screens.iter().find_map(|s| s.covered.as_ref()) {
        if state.screens.iter().all(|s| s.covered.is_some()) {
            format!(" · {} ({reason})", tr("ruht", "resting"))
        } else {
            String::new()
        }
    } else {
        String::new()
    }
}

/// Whether "Next wallpaper" has something to do: a playlist or a slide show.
fn rotating(state: &State, minute: u32) -> bool {
    let s = &state.settings;
    let folder = |v: &str| v.starts_with(library::FOLDER_PREFIX);
    let chosen = |i: usize| if s.monitor_mode == 1 { s.wallpaper_for(i) } else { &s.wallpaper };
    (!s.playlist.is_empty() && s.playlist_minutes > 0)
        || settings::scheduled(&s.schedule, minute).is_some_and(folder)
        || state.screens.iter().enumerate().any(|(i, x)| folder(&x.value) || (s.schedule.is_empty() && folder(chosen(i))))
}

fn scene_menu(mut menu: Menu, entries: &[library::Entry], current: &str, screen: Option<usize>, scenes: &mut Scenes) -> Menu {
    let mut last_kind = None;
    let mut listed: Vec<library::Entry> = entries.to_vec();
    if let Some(c) = library::find(entries, current) {
        if !listed.iter().any(|e| e.value.eq_ignore_ascii_case(&c.value)) {
            listed.push(c);
        }
    }
    for e in &listed {
        if scenes.len() >= MAX_SCENES {
            break;
        }
        if last_kind.is_some() && last_kind != Some(e.kind) {
            menu.separator();
        }
        last_kind = Some(e.kind);
        let id = ID_SCENE + scenes.len() as i32;
        let text = match e.kind {
            Kind::Simulation => e.title.clone(),
            k => format!("{}  ({})", e.title, k.label()),
        };
        menu.radio(id, &text, e.value.eq_ignore_ascii_case(current));
        scenes.push((screen, e.value.clone()));
    }
    menu
}

pub fn build(f: &Facts) -> (Item, Scenes) {
    let state = f.state;
    let s = &state.settings;
    let mut root = Menu::new(0, "");
    for (k, line) in status_line(state).lines().take(8).enumerate() {
        root.label(LABEL_STATUS + k as i32, line);
    }
    root.separator();

    let mut scenes = Scenes::new();
    if s.monitor_mode == 1 && state.screens.len() > 1 {
        for i in 0..state.screens.len() {
            let sub = Menu::new(SUB_PER_MONITOR + i as i32, &format!("{} – Monitor {}", tr("Hintergrund", "Wallpaper"), i + 1));
            root.submenu(scene_menu(sub, f.entries, s.wallpaper_for(i), Some(i), &mut scenes));
        }
    } else {
        let sub = Menu::new(SUB_WALLPAPER, tr("Hintergrund", "Wallpaper"));
        root.submenu(scene_menu(sub, f.entries, &s.wallpaper, None, &mut scenes));
    }
    if rotating(state, f.minute) {
        root.item(ID_NEXT, tr("Nächster Hintergrund\tStrg+Alt+N", "Next wallpaper\tCtrl+Alt+N"));
    }
    let mut fit = Menu::new(SUB_FIT, tr("Anpassung", "Fit"));
    fit.radio(ID_FIT, tr("Füllen (Ränder abschneiden)", "Fill (crop the edges)"), s.fit == 0);
    fit.radio(ID_FIT + 1, tr("Einpassen (ganzes Bild)", "Fit (whole picture)"), s.fit == 1);
    root.submenu(fit);
    if state.monitors > 1 {
        let mut mm = Menu::new(SUB_MONITORS, tr("Monitore", "Monitors"));
        mm.radio(ID_MONITORS, tr("Überall dasselbe", "The same everywhere"), s.monitor_mode == 0);
        mm.radio(ID_MONITORS + 1, tr("Jeder Monitor eigenes", "Each monitor its own"), s.monitor_mode == 1);
        mm.radio(ID_MONITORS + 2, tr("Über alle gespannt", "Spanned over all"), s.monitor_mode == 2);
        root.submenu(mm);
    }
    root.separator();
    root.submenu(windmill_menu(s, state.refresh));
    root.separator();
    root.check(ID_SOUND, tr("Ton\tStrg+Alt+M", "Sound\tCtrl+Alt+M"), s.sound && !state.muted);
    root.check(ID_PAUSE, tr("Pause\tStrg+Alt+P", "Pause\tCtrl+Alt+P"), state.paused);
    root.check(ID_PAUSE_COVERED, tr("Ruhen, wenn verdeckt", "Rest when covered"), s.pause_when_covered);
    root.check(ID_AUTOSTART, tr("Mit dem System starten", "Start with the system"), f.autostart);
    let mut design = Menu::new(SUB_DESIGN, tr("Design", "Appearance"));
    for (i, label) in [tr("Wie das System", "Like the system"), tr("Hell", "Light"), tr("Dunkel", "Dark")].iter().enumerate() {
        design.radio(ID_DESIGN + i as i32, label, s.design == i as u32);
    }
    root.submenu(design);
    root.check(ID_CAT, tr("Katze auf dem Desktop", "Cat on the desktop"), f.cat);
    let mut character = Menu::new(SUB_CHARACTER, tr("Charakter der Katze", "The cat's personality"));
    for (i, k) in Character::ALL.iter().enumerate() {
        let name = match k {
            Character::Lazy => tr("Faul (schläft viel)", "Lazy (sleeps a lot)"),
            Character::Calm => tr("Ruhig", "Calm"),
            Character::Curious => tr("Neugierig", "Curious"),
            Character::Playful => tr("Verspielt", "Playful"),
            Character::Lively => tr("Wild (viel unterwegs)", "Lively (on the move a lot)"),
            Character::Random => tr("Zufällig (je Katze)", "Random (per cat)"),
        };
        character.radio(ID_CHARACTER + i as i32, name, f.character == *k);
    }
    root.submenu(character);
    root.separator();
    root.item(ID_SETTINGS, tr("Einstellungen …", "Settings …"));
    root.item(ID_QUIT, tr("Beenden", "Quit"));
    (root.item, scenes)
}

fn windmill_menu(s: &Settings, refresh: u32) -> Menu {
    let mut wm = Menu::new(SUB_WINDMILL, tr("Windmühle", "Windmill"));
    let mut progress = Menu::new(SUB_PROGRESS, tr("Fortschritt", "Progress"));
    progress.check(ID_PROGRESS, tr("Anzeigen", "Show"), s.progress);
    progress.separator();
    progress.radio(ID_PROGRESS_FROM_START, tr("Zählt ab Start der Windmühle", "Counts from the start of the wallpaper"), !s.progress_from_boot);
    progress.radio(ID_PROGRESS_FROM_BOOT, tr("Zählt ab Systemstart", "Counts from system start"), s.progress_from_boot);
    progress.separator();
    progress.item(ID_PROGRESS_RESET, tr("Von vorn beginnen", "Start over"));
    wm.submenu(progress);
    let mut styles = Menu::new(SUB_STYLE, tr("Stil", "Style"));
    let mut experimental = false;
    for (i, st) in STYLES.iter().enumerate() {
        if st.experimental && !experimental {
            styles.separator();
            styles.label(LABEL_EXPERIMENTAL, tr("Experimentell", "Experimental"));
            experimental = true;
        }
        styles.radio(ID_STYLE + i as i32, &format!("{}  {}", i + 1, st.name), i == s.style);
    }
    wm.submenu(styles);
    let mut points = Menu::new(SUB_POINTS, tr("Punkte", "Points"));
    for (k, &n) in POINT_CHOICES.iter().enumerate() {
        points.radio(ID_POINTS + k as i32, &format!("{n} {}", tr("Punkte", "points")), n == s.points);
    }
    wm.submenu(points);
    let mut speed = Menu::new(SUB_SPEED, tr("Tempo", "Speed"));
    for (k, &v) in SPEED_CHOICES.iter().enumerate() {
        speed.radio(ID_SPEED + k as i32, &format!("{} °/s", number(v)), (v - s.speed).abs() < 1e-9);
    }
    wm.submenu(speed);
    let mut dir = Menu::new(SUB_DIRECTION, tr("Richtung", "Direction"));
    dir.radio(ID_CLOCKWISE, tr("Im Uhrzeigersinn", "Clockwise"), s.clockwise);
    dir.radio(ID_COUNTER, tr("Gegen den Uhrzeigersinn", "Counterclockwise"), !s.clockwise);
    wm.submenu(dir);
    let mut start = Menu::new(SUB_START, tr("Startlinie", "Start line"));
    for (k, name) in [tr("Ausgewogen (Beweis)", "Balanced (proof)"), tr("Zufällig", "Random"), tr("Hüllenkante", "Hull edge")].iter().enumerate() {
        start.radio(ID_START + k as i32, name, s.start == k as u32);
    }
    wm.submenu(start);
    let mut trail = Menu::new(SUB_TRAIL, tr("Spur", "Trail"));
    for (k, &v) in TRAIL_CHOICES.iter().enumerate() {
        let text = if v == 0.0 { tr("Aus", "Off").into() } else { format!("{} s", number(v)) };
        trail.radio(ID_TRAIL + k as i32, &text, (v - s.trail).abs() < 1e-9);
    }
    wm.submenu(trail);
    let mut glow = Menu::new(SUB_GLOW, tr("Leuchtkraft", "Glow"));
    for (k, &v) in GLOW_CHOICES.iter().enumerate() {
        glow.radio(ID_GLOW + k as i32, &format!("{:.0} %", v * 100.0), (v - s.glow).abs() < 1e-4);
    }
    wm.submenu(glow);
    let mut fps = Menu::new(SUB_FPS, tr("Bildrate", "Frame rate"));
    for (k, &v) in FPS_CHOICES.iter().enumerate() {
        let text = if v == 0 { format!("Monitor ({refresh} Hz)") } else { format!("{v} {}", tr("Bilder/s", "fps")) };
        fps.radio(ID_FPS + k as i32, &text, v == s.fps);
    }
    wm.submenu(fps);
    let mut reseed = Menu::new(SUB_RESEED, tr("Neue Punkte automatisch", "New points automatically"));
    for (k, &m) in RESEED_CHOICES.iter().enumerate() {
        reseed.radio(ID_RESEED + k as i32, &minutes(m), m == s.reseed_minutes);
    }
    wm.submenu(reseed);
    let mut cycle = Menu::new(SUB_CYCLE, tr("Stil automatisch wechseln", "Change style automatically"));
    for (k, &m) in STYLE_CYCLE_CHOICES.iter().enumerate() {
        cycle.radio(ID_STYLE_CYCLE + k as i32, &minutes(m), m == s.style_minutes);
    }
    wm.submenu(cycle);
    wm.separator();
    wm.item(ID_NEW_POINTS, tr("Neue Punkte jetzt", "New points now"));
    wm
}

/// What clicking an entry asks for.
pub enum Effect {
    Send(Command),
    Autostart,
    Cat,
    Character(Character),
    Settings,
}

fn edit(change: impl FnOnce(&mut Settings) + Send + 'static) -> Option<Effect> {
    Some(Effect::Send(Command::Edit(Box::new(change))))
}

pub fn command(id: i32, state: &State, scenes: &Scenes) -> Option<Effect> {
    let index = |base: i32, len: usize| (id >= base && id < base + len as i32).then(|| (id - base) as usize);
    if let Some(i) = index(ID_SCENE, scenes.len()) {
        let (screen, value) = scenes[i].clone();
        Some(Effect::Send(Command::SetWallpaper { screen, value }))
    } else if let Some(k) = index(ID_FIT, 2) {
        edit(move |s| s.fit = k as u32)
    } else if let Some(k) = index(ID_CHARACTER, Character::ALL.len()) {
        Some(Effect::Character(Character::ALL[k]))
    } else if let Some(k) = index(ID_DESIGN, 3) {
        edit(move |s| s.design = k as u32)
    } else if let Some(k) = index(ID_MONITORS, 3) {
        edit(move |s| s.monitor_mode = k as u32)
    } else if let Some(i) = index(ID_STYLE, STYLES.len()) {
        edit(move |s| s.style = i)
    } else if let Some(k) = index(ID_POINTS, POINT_CHOICES.len()) {
        edit(move |s| s.points = POINT_CHOICES[k])
    } else if let Some(k) = index(ID_SPEED, SPEED_CHOICES.len()) {
        edit(move |s| s.speed = SPEED_CHOICES[k])
    } else if id == ID_CLOCKWISE || id == ID_COUNTER {
        edit(move |s| s.clockwise = id == ID_CLOCKWISE)
    } else if let Some(k) = index(ID_START, 3) {
        edit(move |s| s.start = k as u32)
    } else if let Some(k) = index(ID_TRAIL, TRAIL_CHOICES.len()) {
        edit(move |s| s.trail = TRAIL_CHOICES[k])
    } else if let Some(k) = index(ID_GLOW, GLOW_CHOICES.len()) {
        edit(move |s| s.glow = GLOW_CHOICES[k])
    } else if let Some(k) = index(ID_FPS, FPS_CHOICES.len()) {
        edit(move |s| s.fps = FPS_CHOICES[k])
    } else if let Some(k) = index(ID_RESEED, RESEED_CHOICES.len()) {
        edit(move |s| s.reseed_minutes = RESEED_CHOICES[k])
    } else if let Some(k) = index(ID_STYLE_CYCLE, STYLE_CYCLE_CHOICES.len()) {
        edit(move |s| s.style_minutes = STYLE_CYCLE_CHOICES[k])
    } else {
        match id {
            ID_PROGRESS => edit(|s| s.progress = !s.progress),
            ID_PROGRESS_FROM_START | ID_PROGRESS_FROM_BOOT => edit(move |s| s.progress_from_boot = id == ID_PROGRESS_FROM_BOOT),
            ID_PROGRESS_RESET => Some(Effect::Send(Command::ResetProgress)),
            ID_NEW_POINTS => Some(Effect::Send(Command::NewPoints)),
            ID_PAUSE => Some(Effect::Send(Command::TogglePause)),
            // Muted by the hotkey: the entry unmutes; else it switches the setting.
            ID_SOUND if state.settings.sound && state.muted => Some(Effect::Send(Command::ToggleSound)),
            ID_SOUND => edit(|s| s.sound = !s.sound),
            ID_NEXT => Some(Effect::Send(Command::Next)),
            ID_PAUSE_COVERED => edit(|s| s.pause_when_covered = !s.pause_when_covered),
            ID_AUTOSTART => Some(Effect::Autostart),
            ID_CAT => Some(Effect::Cat),
            ID_SETTINGS => Some(Effect::Settings),
            ID_QUIT => Some(Effect::Send(Command::Quit)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::linux::tray::ScreenState;

    fn screen() -> ScreenState {
        ScreenState { title: "Windmühle".into(), value: library::WINDMILL.into(), error: None, covered: None, status: "Klassisch · Wachsen: 3 %".into() }
    }

    fn state() -> State {
        State { settings: Settings::default(), paused: false, muted: false, resting: None, screens: vec![screen()], monitors: 1, refresh: 60 }
    }

    fn entries() -> Vec<library::Entry> {
        let builtin = |v: &str, t: &str| library::Entry { title: t.into(), kind: Kind::Simulation, source: "eingebaut", value: v.into(), preview: None };
        vec![builtin("windmuehle", "Windmühle"), builtin("leben", "Spiel des Lebens"), library::Entry { title: "Meer".into(), kind: Kind::Video, source: "Datei", value: "/v/meer.mp4".into(), preview: None }]
    }

    fn built(state: &State) -> (Item, Scenes) {
        build(&Facts { state, entries: &entries(), autostart: true, cat: false, character: Character::Calm, minute: 0 })
    }

    fn labels(item: &Item) -> Vec<&str> {
        item.children.iter().map(|c| if c.separator { "-" } else { &c.label }).collect()
    }

    fn ids(item: &Item, out: &mut Vec<i32>) {
        out.push(item.id);
        item.children.iter().for_each(|c| ids(c, out));
    }

    #[test]
    fn the_entries_and_their_order_are_those_of_windows() {
        let (root, _) = built(&state());
        assert_eq!(
            labels(&root),
            ["Windmühle", "Klassisch · Wachsen: 3 %", "-", "Hintergrund", "Anpassung", "-", "Windmühle", "-", "Ton\tStrg+Alt+M", "Pause\tStrg+Alt+P", "Ruhen, wenn verdeckt", "Mit dem System starten", "Design", "Katze auf dem Desktop", "Charakter der Katze", "-", "Einstellungen …", "Beenden"]
        );
        assert!(!root.children[0].enabled && !root.children[1].enabled);
        assert_eq!(
            labels(root.find(SUB_WINDMILL).unwrap()),
            ["Fortschritt", "Stil", "Punkte", "Tempo", "Richtung", "Startlinie", "Spur", "Leuchtkraft", "Bildrate", "Neue Punkte automatisch", "Stil automatisch wechseln", "-", "Neue Punkte jetzt"]
        );
        assert_eq!(labels(root.find(SUB_WALLPAPER).unwrap()), ["Windmühle", "Spiel des Lebens", "-", "Meer  (Video)"]);
        assert_eq!(root.find(ID_AUTOSTART).unwrap().toggle, Toggle::Check(true));
        assert_eq!(root.find(ID_SCENE).unwrap().toggle, Toggle::Radio(true));
        let mut all = Vec::new();
        ids(&root, &mut all);
        let count = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), count, "ids are unique");
    }

    #[test]
    fn next_and_monitors_only_when_they_mean_something() {
        let mut s = state();
        s.settings.playlist = vec!["leben".into()];
        assert!(built(&s).0.find(ID_NEXT).is_none(), "playlist switched off");
        s.settings.playlist_minutes = 5;
        s.screens.push(screen());
        s.monitors = 2;
        s.settings.monitor_mode = 1;
        let (root, scenes) = built(&s);
        assert!(root.find(ID_NEXT).is_some() && root.find(SUB_MONITORS).is_some() && root.find(SUB_WALLPAPER).is_none());
        assert_eq!(root.find(SUB_PER_MONITOR + 1).unwrap().label, "Hintergrund – Monitor 2");
        assert_eq!(scenes.len(), 6);
        assert_eq!(scenes[4], (Some(1), "leben".to_string()));
        let mut folder = state();
        folder.settings.wallpaper = "ordner:/x".into();
        assert!(built(&folder).0.find(ID_NEXT).is_some(), "slide show");
        folder.settings.wallpaper = "leben".into();
        folder.settings.schedule = vec![(0, "ordner:/x".into())];
        assert!(built(&folder).0.find(ID_NEXT).is_some(), "scheduled slide show");
    }

    #[test]
    fn the_status_line_says_what_is_going_on() {
        let mut s = state();
        s.screens.push(ScreenState { covered: Some("Vollbild".into()), ..screen() });
        assert_eq!(status_line(&s), "Windmühle\nKlassisch · Wachsen: 3 %", "one monitor still visible");
        s.screens[0].covered = Some("verdeckt".into());
        assert!(status_line(&s).starts_with("Windmühle · ruht (verdeckt)\n"));
        s.resting = Some("gesperrt".into());
        assert!(status_line(&s).starts_with("Windmühle · ruht (gesperrt)\n"));
        s.paused = true;
        assert!(status_line(&s).starts_with("Windmühle · pausiert\n"));
        s.screens[1].error = Some("kaputt".into());
        assert!(status_line(&s).starts_with("Windmühle · Fehler: kaputt\n"));
    }

    fn applied(id: i32, state: &State) -> Settings {
        let (_, scenes) = built(state);
        let Some(Effect::Send(Command::Edit(change))) = command(id, state, &scenes) else { panic!("{id} does not edit") };
        let mut s = state.settings.clone();
        change(&mut s);
        s
    }

    #[test]
    fn entries_change_the_settings_as_on_windows() {
        let s = state();
        assert_eq!(applied(ID_FIT + 1, &s).fit, 1);
        assert_eq!(applied(ID_STYLE + 2, &s).style, 2);
        assert_eq!(applied(ID_POINTS + 7, &s).points, 80);
        assert_eq!(applied(ID_SPEED, &s).speed, 2.0);
        assert!(!applied(ID_COUNTER, &s).clockwise);
        assert_eq!(applied(ID_GLOW + 5, &s).glow, 1.5);
        assert_eq!(applied(ID_FPS + 2, &s).fps, 0);
        assert_eq!(applied(ID_RESEED, &s).reseed_minutes, 0);
        assert_eq!(applied(ID_STYLE_CYCLE + 1, &s).style_minutes, 5);
        assert!(!applied(ID_PROGRESS, &s).progress);
        assert!(applied(ID_PROGRESS_FROM_BOOT, &s).progress_from_boot);
        assert!(applied(ID_SOUND, &s).sound);
        assert!(!applied(ID_PAUSE_COVERED, &s).pause_when_covered);
        let mut muted = state();
        (muted.settings.sound, muted.muted) = (true, true);
        assert!(matches!(command(ID_SOUND, &muted, &Vec::new()), Some(Effect::Send(Command::ToggleSound))), "only unmute");
        let (_, scenes) = built(&s);
        assert!(matches!(command(ID_SCENE + 1, &s, &scenes), Some(Effect::Send(Command::SetWallpaper { screen: None, value })) if value == "leben"));
        assert!(command(ID_SCENE + 3, &s, &scenes).is_none());
        assert!(matches!(command(ID_QUIT, &s, &scenes), Some(Effect::Send(Command::Quit))));
    }
}
