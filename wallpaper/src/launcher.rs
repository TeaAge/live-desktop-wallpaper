//! The settings window ("launcher"). It opens when the exe is started without arguments
//! (double-click, Start menu, "Einstellungen …" in the tray menu).
//!
//! "Starten" sets the wallpaper up for the current user (see [`crate::install`]), saves the
//! settings and starts it; while it runs the same button applies changes live.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

use windmill_core::STYLES;

use crate::desktop;
use crate::install;
use crate::library::{self, Entry, Kind};
use crate::settings::{self, *};
use crate::win32::*;

const CLASS: &str = "WindmillLauncher";
const TIMER_REFRESH: usize = 1;

const ID_START: u32 = IDOK;
const ID_CLOSE: u32 = IDCANCEL;
const ID_STOP: u32 = 10;
const ID_DEFAULTS: u32 = 11;
const ID_UNINSTALL: u32 = 12;
const ID_FIELD: u32 = 100;
const ID_SHOW_PROGRESS: u32 = 200;
const ID_PAUSE_COVERED: u32 = 201;
const ID_AUTOSTART: u32 = 202;
const ID_SCENE: u32 = 300;
const ID_FIT: u32 = 301;

// Layout in 96-dpi pixels (scaled to the system DPI).
const WIDTH: i32 = 660;
const HEIGHT: i32 = 498;
const SCENE_Y: i32 = 86;
const GROUP_Y: i32 = 128;
const GROUP_W: i32 = 305;
const GROUP_H: i32 = 260;
const ROW_Y: i32 = GROUP_Y + 26;
const ROW_H: i32 = 32;

// ---- the fields ---------------------------------------------------------------------------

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

const LEFT: [Field; 7] = [Field::Style, Field::Points, Field::Speed, Field::Direction, Field::Start, Field::Trail, Field::Glow];
const RIGHT: [Field; 4] = [Field::Fps, Field::Reseed, Field::StyleCycle, Field::ProgressFrom];

impl Field {
    fn label(self) -> &'static str {
        match self {
            Field::Style => "Stil",
            Field::Points => "Punkte",
            Field::Speed => "Tempo",
            Field::Direction => "Richtung",
            Field::Start => "Startlinie",
            Field::Trail => "Spur",
            Field::Glow => "Leuchtkraft",
            Field::Fps => "Bildrate",
            Field::Reseed => "Neue Punkte",
            Field::StyleCycle => "Stilwechsel",
            Field::ProgressFrom => "Fortschritt ab",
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
                if st.experimental { format!("{} (experimentell)", st.name) } else { st.name.to_string() }
            }
            Field::Points => format!("{v:.0}"),
            Field::Speed => format!("{} °/s", number(v)),
            Field::Direction => if v != 0.0 { "Im Uhrzeigersinn" } else { "Gegen den Uhrzeigersinn" }.into(),
            Field::Start => ["Ausgewogen (Beweis)", "Zufällig", "Hüllenkante"][(v as usize).min(2)].into(),
            Field::Trail => if v == 0.0 { "Aus".into() } else { format!("{} s", number(v)) },
            Field::Glow => format!("{:.0} %", v * 100.0),
            Field::Fps => if v == 0.0 { format!("Wie der Monitor ({refresh} Hz)") } else { format!("{v:.0} Bilder/s") },
            Field::Reseed | Field::StyleCycle => minutes(v as u32),
            Field::ProgressFrom => if v != 0.0 { "Windows-Start" } else { "Start der Windmühle" }.into(),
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

// ---- window procedure: only queues commands --------------------------------------------------

enum Msg {
    Command(u32),
    SceneChanged,
    Timer,
}

thread_local! {
    static QUEUE: RefCell<Vec<Msg>> = const { RefCell::new(Vec::new()) };
}
static GRAY_A: AtomicIsize = AtomicIsize::new(0);
static GRAY_B: AtomicIsize = AtomicIsize::new(0);
static STATUS: AtomicIsize = AtomicIsize::new(0);
static RUNNING: AtomicBool = AtomicBool::new(false);

fn push(m: Msg) {
    QUEUE.with(|q| q.borrow_mut().push(m));
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND => {
            // Buttons (and Enter/Esc via IsDialogMessage) send notification code 0.
            let (id, code) = ((wp & 0xFFFF) as u32, (wp >> 16) & 0xFFFF);
            if code == 0 {
                push(Msg::Command(id));
            } else if code == CBN_SELCHANGE && id == ID_SCENE {
                push(Msg::SceneChanged);
            }
            0
        }
        WM_TIMER => {
            push(Msg::Timer);
            0
        }
        WM_CTLCOLORSTATIC => {
            let hdc = wp as HDC;
            SetBkColor(hdc, GetSysColor(COLOR_WINDOW));
            if lp == GRAY_A.load(Ordering::Relaxed) || lp == GRAY_B.load(Ordering::Relaxed) {
                SetTextColor(hdc, GetSysColor(COLOR_GRAYTEXT));
            } else if lp == STATUS.load(Ordering::Relaxed) && RUNNING.load(Ordering::Relaxed) {
                SetTextColor(hdc, 0x0050_8A1E); // green (COLORREF is 0x00BBGGRR)
            }
            GetSysColorBrush(COLOR_WINDOW)
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

// ---- the launcher -----------------------------------------------------------------------------

struct Launcher {
    hwnd: HWND,
    hinst: HINSTANCE,
    scale: f32,
    font: isize,
    refresh: u32,
    /// Settings as last loaded or saved; the fields not shown (seed) come from here.
    settings: Settings,
    combos: Vec<(Field, HWND, Vec<f64>)>,
    /// Background choice: the library entries in the list, then "Andere Datei …".
    scene: HWND,
    scenes: Vec<Entry>,
    scene_sel: usize,
    fit: HWND,
    show_progress: HWND,
    pause_covered: HWND,
    autostart: HWND,
    status: HWND,
    hint: HWND,
    start: HWND,
    stop: HWND,
    uninstall: HWND,
    note: Option<&'static str>,
}

pub fn run() {
    unsafe {
        let existing = FindWindowW(wide(CLASS).as_ptr(), std::ptr::null());
        if existing != 0 {
            ShowWindow(existing, SW_RESTORE);
            SetForegroundWindow(existing);
            return;
        }
        SetProcessDPIAware();
        let icc = INITCOMMONCONTROLSEX { dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_STANDARD_CLASSES };
        InitCommonControlsEx(&icc);
        let Some(mut l) = Launcher::create() else {
            message_box(0, "Das Einstellungsfenster konnte nicht geöffnet werden.", MB_OK | MB_ICONERROR);
            return;
        };
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, 0, 0, 0) > 0 {
            if IsDialogMessageW(l.hwnd, &mut msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            for m in QUEUE.with(|q| std::mem::take(&mut *q.borrow_mut())) {
                l.handle(m);
            }
        }
    }
}

/// `Windmuehle.exe --deinstallieren`, the uninstall command of "Apps & Features".
pub fn uninstall_interactive() {
    if confirm_uninstall(0) {
        install::uninstall();
        message_box(0, "Die Windmühle wurde entfernt.", MB_OK | MB_ICONINFORMATION);
    }
}

fn confirm_uninstall(owner: HWND) -> bool {
    message_box(
        owner,
        "Windmühle entfernen?\n\nDas Hintergrundbild wird beendet. Autostart, Startmenü-Eintrag, Einstellungen und das Programm werden gelöscht.",
        MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
    ) == IDYES
}

fn message_box(owner: HWND, text: &str, flags: u32) -> i32 {
    unsafe { MessageBoxW(owner, wide(text).as_ptr(), wide("Windmühle").as_ptr(), flags) }
}

impl Launcher {
    unsafe fn create() -> Option<Self> {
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
        let dpi = GetDeviceCaps(screen, LOGPIXELSX).max(96);
        ReleaseDC(0, screen);
        let scale = dpi as f32 / 96.0;
        let px = |v: i32| (v as f32 * scale).round() as i32;

        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        let mut r = RECT { left: 0, top: 0, right: px(WIDTH), bottom: px(HEIGHT) };
        AdjustWindowRectEx(&mut r, style, 0, WS_EX_CONTROLPARENT);
        let m = desktop::primary_monitor();
        let (w, h) = (r.width(), r.height());
        let hwnd = CreateWindowExW(
            WS_EX_CONTROLPARENT,
            class.as_ptr(),
            wide("Windmühle – Einstellungen").as_ptr(),
            style,
            m.left + (m.width() - w) / 2,
            m.top + (m.height() - h) / 2,
            w,
            h,
            0,
            0,
            hinst,
            std::ptr::null_mut(),
        );
        if hwnd == 0 {
            return None;
        }
        let face = wide("Segoe UI");
        let font = |pt: i32, weight: i32| CreateFontW(-(pt * dpi + 36) / 72, 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr());
        let mut l = Launcher {
            hwnd,
            hinst,
            scale,
            font: font(9, FW_NORMAL),
            refresh: desktop::display_info().1,
            settings: Settings::load(&settings::path()),
            combos: Vec::new(),
            scene: 0,
            scenes: library::scan(&Settings::load(&settings::path())),
            scene_sel: 0,
            fit: 0,
            show_progress: 0,
            pause_covered: 0,
            autostart: 0,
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
        l.show(&s, autostart);
        l.refresh_status();
        SetTimer(hwnd, TIMER_REFRESH, 1000, std::ptr::null());
        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);
        SetFocus(l.start);
        Some(l)
    }

    fn px(&self, v: i32) -> i32 {
        (v as f32 * self.scale).round() as i32
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn control(&self, class: &str, text: &str, style: u32, x: i32, y: i32, w: i32, h: i32, id: u32) -> HWND {
        let c = CreateWindowExW(
            0,
            wide(class).as_ptr(),
            wide(text).as_ptr(),
            WS_CHILD | WS_VISIBLE | style,
            self.px(x),
            self.px(y),
            self.px(w),
            self.px(h),
            self.hwnd,
            id as HMENU,
            self.hinst,
            std::ptr::null_mut(),
        );
        SendMessageW(c, WM_SETFONT, self.font as WPARAM, 1);
        c
    }

    unsafe fn build(&mut self, title_font: isize) {
        let title = self.control("STATIC", "Windmühle", SS_LEFT, 20, 14, 300, 32, 0);
        SendMessageW(title, WM_SETFONT, title_font as WPARAM, 1);
        let version = self.control("STATIC", &format!("Version {}", install::VERSION), SS_RIGHT, WIDTH - 220, 24, 200, 20, 0);
        GRAY_A.store(version, Ordering::Relaxed);
        self.status = self.control("STATIC", "", SS_LEFT, 20, 50, WIDTH - 40, 22, 0);
        STATUS.store(self.status, Ordering::Relaxed);

        self.control("STATIC", "Hintergrund", SS_LEFT, 34, SCENE_Y + 4, 84, 20, 0);
        self.scene = self.control("COMBOBOX", "", CBS_DROPDOWNLIST | WS_VSCROLL | WS_TABSTOP, 118, SCENE_Y, 360, 400, ID_SCENE);
        SendMessageW(self.scene, CB_SETMINVISIBLE, 16, 0);
        self.control("STATIC", "Anpassung", SS_LEFT, 494, SCENE_Y + 4, 70, 20, 0);
        self.fit = self.control("COMBOBOX", "", CBS_DROPDOWNLIST | WS_TABSTOP, 564, SCENE_Y, WIDTH - 20 - 564, 200, ID_FIT);
        for text in ["Füllen", "Einpassen"] {
            SendMessageW(self.fit, CB_ADDSTRING, 0, wide(text).as_ptr() as LPARAM);
        }

        let left = 20;
        let right = WIDTH - 20 - GROUP_W;
        self.control("BUTTON", "Windmühle", BS_GROUPBOX, left, GROUP_Y, GROUP_W, GROUP_H, 0);
        self.control("BUTTON", "Verhalten", BS_GROUPBOX, right, GROUP_Y, GROUP_W, GROUP_H, 0);
        let mut n = 0;
        for (row, f) in LEFT.iter().enumerate() {
            self.combo(*f, left, row as i32, n);
            n += 1;
        }
        for (row, f) in RIGHT.iter().enumerate() {
            self.combo(*f, right, row as i32, n);
            n += 1;
        }
        let check = |l: &Self, text: &str, row: i32, id: u32| {
            l.control("BUTTON", text, BS_AUTOCHECKBOX | WS_TABSTOP, right + 14, ROW_Y + row * ROW_H + 1, GROUP_W - 28, 22, id)
        };
        self.show_progress = check(self, "Fortschritt anzeigen", 4, ID_SHOW_PROGRESS);
        self.pause_covered = check(self, "Ruhen, solange ein Fenster im Vollbild ist", 5, ID_PAUSE_COVERED);
        self.autostart = check(self, "Mit Windows starten", 6, ID_AUTOSTART);

        self.hint = self.control("STATIC", "", SS_LEFT, 20, GROUP_Y + GROUP_H + 12, WIDTH - 40, 36, 0);
        GRAY_B.store(self.hint, Ordering::Relaxed);

        let y = HEIGHT - 20 - 30;
        self.control("BUTTON", "Standardwerte", BS_PUSHBUTTON | WS_TABSTOP, 20, y, 120, 30, ID_DEFAULTS);
        self.uninstall = self.control("BUTTON", "Deinstallieren …", BS_PUSHBUTTON | WS_TABSTOP, 148, y, 130, 30, ID_UNINSTALL);
        self.stop = self.control("BUTTON", "Hintergrund beenden", BS_PUSHBUTTON | WS_TABSTOP, WIDTH - 20 - 130 - 8 - 160, y, 160, 30, ID_STOP);
        self.start = self.control("BUTTON", "Starten", BS_DEFPUSHBUTTON | WS_TABSTOP, WIDTH - 20 - 130, y, 130, 30, ID_START);
    }

    unsafe fn combo(&mut self, f: Field, group_x: i32, row: i32, n: u32) {
        let y = ROW_Y + row * ROW_H;
        self.control("STATIC", f.label(), SS_LEFT, group_x + 14, y + 4, 100, 20, 0);
        let c = self.control("COMBOBOX", "", CBS_DROPDOWNLIST | WS_VSCROLL | WS_TABSTOP, group_x + 118, y, GROUP_W - 132, 300, ID_FIELD + n);
        SendMessageW(c, CB_SETMINVISIBLE, 12, 0);
        self.combos.push((f, c, Vec::new()));
    }

    /// Put `s` into the controls. Values the lists do not offer (edited by hand) are added.
    unsafe fn show(&mut self, s: &Settings, autostart: bool) {
        let refresh = self.refresh;
        for (f, c, values) in &mut self.combos {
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
        if library::find(&self.scenes, &s.wallpaper).is_some_and(|e| !self.scenes.iter().any(|x| x.value.eq_ignore_ascii_case(&e.value))) {
            self.scenes.push(library::find(&self.scenes, &s.wallpaper).unwrap());
        }
        self.fill_scenes(&s.wallpaper);
        SendMessageW(self.fit, CB_SETCURSEL, s.fit.min(1) as usize, 0);
        let set = |h: HWND, on: bool| SendMessageW(h, BM_SETCHECK, on as usize, 0);
        set(self.show_progress, s.progress);
        set(self.pause_covered, s.pause_when_covered);
        set(self.autostart, autostart);
    }

    /// Fill the background list and select `value`.
    unsafe fn fill_scenes(&mut self, value: &str) {
        SendMessageW(self.scene, CB_RESETCONTENT, 0, 0);
        for e in &self.scenes {
            let text = match e.kind {
                Kind::Simulation => format!("{}  (Simulation)", e.title),
                k => format!("{}  ({}, {})", e.title, k.label(), e.source),
            };
            SendMessageW(self.scene, CB_ADDSTRING, 0, wide(&text).as_ptr() as LPARAM);
        }
        SendMessageW(self.scene, CB_ADDSTRING, 0, wide("Andere Datei …").as_ptr() as LPARAM);
        self.scene_sel = self.scenes.iter().position(|e| e.value.eq_ignore_ascii_case(value)).unwrap_or(0);
        SendMessageW(self.scene, CB_SETCURSEL, self.scene_sel, 0);
        self.enable_windmill();
    }

    /// The windmill's own options only matter while the windmill is chosen.
    unsafe fn enable_windmill(&self) {
        let on = self.scenes.get(self.scene_sel).is_some_and(|e| e.kind == Kind::Simulation) as BOOL;
        for (_, c, _) in &self.combos {
            EnableWindow(*c, on);
        }
        EnableWindow(self.show_progress, on);
    }

    /// The background list changed; "Andere Datei …" opens a file dialog.
    unsafe fn scene_changed(&mut self) {
        let sel = SendMessageW(self.scene, CB_GETCURSEL, 0, 0) as usize;
        if sel < self.scenes.len() {
            self.scene_sel = sel;
            self.enable_windmill();
            return;
        }
        match pick_file(self.hwnd).and_then(|p| Entry::file(&p)) {
            Some(e) => {
                let value = e.value.clone();
                if !self.scenes.iter().any(|x| x.value.eq_ignore_ascii_case(&value)) {
                    self.scenes.push(e);
                }
                self.fill_scenes(&value);
            }
            None => {
                SendMessageW(self.scene, CB_SETCURSEL, self.scene_sel, 0);
            }
        }
    }

    unsafe fn read(&self) -> Settings {
        let mut s = self.settings.clone();
        if let Some(e) = self.scenes.get(self.scene_sel) {
            s.wallpaper = e.value.clone();
        }
        s.fit = SendMessageW(self.fit, CB_GETCURSEL, 0, 0).clamp(0, 1) as u32;
        for (f, c, values) in &self.combos {
            let sel = SendMessageW(*c, CB_GETCURSEL, 0, 0);
            if let Some(v) = usize::try_from(sel).ok().and_then(|i| values.get(i)) {
                f.set(&mut s, *v);
            }
        }
        s.progress = self.checked(self.show_progress);
        s.pause_when_covered = self.checked(self.pause_covered);
        s.clamp();
        s
    }

    unsafe fn checked(&self, h: HWND) -> bool {
        SendMessageW(h, BM_GETCHECK, 0, 0) as usize == BST_CHECKED
    }

    unsafe fn refresh_status(&mut self) {
        let running = install::running() != 0;
        RUNNING.store(running, Ordering::Relaxed);
        let mut text = if running { "●  Läuft als Hintergrundbild." } else { "○  Läuft gerade nicht." }.to_string();
        if let Some(note) = self.note {
            text = format!("{text}  {note}");
        }
        SetWindowTextW(self.status, wide(&text).as_ptr());
        SetWindowTextW(self.start, wide(if running { "Übernehmen" } else { "Starten" }).as_ptr());
        EnableWindow(self.stop, running as BOOL);
        EnableWindow(self.uninstall, install::is_installed() as BOOL);
        let hint = if install::is_installed() {
            "Das Windmühlen-Symbol unten rechts in der Taskleiste hat ein Menü mit denselben Einstellungen. \
             Dieses Fenster findest du im Startmenü unter „Windmühle“."
        } else {
            "„Starten“ richtet die Windmühle für dein Benutzerkonto ein (ohne Adminrechte, mit Eintrag im \
             Startmenü) und startet sie als Hintergrundbild."
        };
        SetWindowTextW(self.hint, wide(hint).as_ptr());
    }

    unsafe fn handle(&mut self, m: Msg) {
        match m {
            Msg::Timer => {
                let running = install::running() != 0;
                if running != RUNNING.load(Ordering::Relaxed) {
                    self.note = None;
                    self.refresh_status();
                }
            }
            Msg::SceneChanged => self.scene_changed(),
            Msg::Command(ID_START) => self.apply(),
            Msg::Command(ID_STOP) => {
                install::stop_wallpaper();
                self.note = Some("Beendet.");
                self.refresh_status();
            }
            Msg::Command(ID_DEFAULTS) => {
                let d = Settings { seed: self.settings.seed, wallpaper: self.read().wallpaper, ..Settings::default() };
                self.show(&d, true);
            }
            Msg::Command(ID_UNINSTALL) => {
                if confirm_uninstall(self.hwnd) {
                    install::uninstall();
                    message_box(self.hwnd, "Die Windmühle wurde entfernt.", MB_OK | MB_ICONINFORMATION);
                    DestroyWindow(self.hwnd);
                }
            }
            Msg::Command(ID_CLOSE) => {
                DestroyWindow(self.hwnd);
            }
            Msg::Command(_) => {}
        }
    }

    /// Set up (or update) the installed copy, save the settings, then apply them live or start.
    unsafe fn apply(&mut self) {
        let s = self.read();
        let exe = match install::install() {
            Ok(exe) => exe,
            Err(e) => {
                message_box(self.hwnd, &format!("Die Windmühle konnte nicht eingerichtet werden:\n{e}"), MB_OK | MB_ICONERROR);
                return;
            }
        };
        // A wallpaper started from somewhere else (an older copy) makes way for the installed one.
        if install::running_exe().is_some_and(|r| !install::same_exe(&r, &exe)) {
            install::stop_wallpaper();
        }
        // Save only now: a wallpaper that quits writes its own settings on the way out.
        if let Err(e) = s.save(&settings::path()) {
            message_box(self.hwnd, &format!("Die Einstellungen konnten nicht gespeichert werden:\n{e}"), MB_OK | MB_ICONERROR);
            return;
        }
        self.settings = s;
        let autostart = self.checked(self.autostart);
        if !install::set_autostart(if autostart { Some(&exe) } else { None }) {
            message_box(self.hwnd, "Der Autostart-Eintrag konnte nicht geändert werden.", MB_OK | MB_ICONWARNING);
        }
        if install::running() != 0 {
            install::reload_settings();
            self.note = Some("Änderungen übernommen.");
        } else {
            match install::start_wallpaper(&exe) {
                Ok(()) => {
                    self.note = Some("Gestartet.");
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
        self.refresh_status();
    }
}

/// Ask for a video, image or GIF.
unsafe fn pick_file(owner: HWND) -> Option<std::path::PathBuf> {
    let filter: Vec<u16> = "Videos, Bilder und GIFs\0*.mp4;*.m4v;*.webm;*.mkv;*.mov;*.wmv;*.avi;*.gif;*.png;*.jpg;*.jpeg;*.bmp;*.tif;*.tiff;*.webp\0Alle Dateien\0*.*\0\0"
        .encode_utf16()
        .collect();
    let mut file = vec![0u16; 1024];
    let title = wide("Hintergrund auswählen");
    let mut ofn: OPENFILENAMEW = std::mem::zeroed();
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = owner;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.nFilterIndex = 1;
    ofn.lpstrFile = file.as_mut_ptr();
    ofn.nMaxFile = file.len() as u32;
    ofn.lpstrTitle = title.as_ptr();
    ofn.Flags = OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_HIDEREADONLY;
    (GetOpenFileNameW(&mut ofn) != 0).then(|| std::path::PathBuf::from(from_wide(&file)))
}
