//! The wallpaper program on Linux: one window per monitor behind the desktop icons (or one
//! spanned over all), what each shows, the crossfade, settings reload and the frame loop. The
//! counterpart of the Windows `app.rs`.
//!
//! Everything runs on one thread, which sleeps until an X event, a [`Command`], a wake-up of a
//! scene or the next deadline: a still picture costs nothing. The rest of the program plugs in
//! through [`Rest`] (when to pause), [`Rotation`] (what to show), [`Tray`] and [`Hotkeys`].

use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use super::cli::Options;
use super::control::{self, Command, Inbox, Instance, Sender};
use super::gl::{Blend, Gpu, Surface, Texture};
use super::hotkeys::Hotkeys;
use super::log;
use super::rest::Rest;
use super::rotation::{self, Placement, Rotation};
use super::pointer::Pointer;
use super::scene::{self, Area, Ctx, Env, Mouse, Pace, Scene};
use super::scenes::windmill::{WindmillScene, MANUAL_FADE};
use super::tray::{ScreenState, State, Tray};
use super::wake::{self, STOP};
use super::x11::{Backdrop, Events, X};
use crate::library;
use crate::fit::Fit;
use crate::linux::native::{self, Native};
use crate::pacing::{fade_alpha, timed_min_interval};
use crate::settings::{self, Settings};

/// Software rendering costs far more than the GPU: a third of a core even at this rate.
const MAX_FPS_SOFTWARE: u32 = 24;

// ---- staying below the desktop icons --------------------------------------------------------------

/// When to ask the window manager again to put our windows at the bottom (GNOME). The icon
/// window moves below ours when a window opens or the desktop is clicked, which shows up as a
/// change of the stacking order: lower then, and twice more in case it moves after us. A slow
/// pass catches what no event announced.
struct Lowering {
    passes: Vec<Instant>,
    /// Changes until then are the echo of our own requests.
    quiet_until: Instant,
    safety: Instant,
}

impl Lowering {
    const ECHO: Duration = Duration::from_millis(100);
    const SAFETY: Duration = Duration::from_secs(5);

    fn new(now: Instant) -> Lowering {
        Lowering { passes: vec![now, now + Duration::from_millis(500), now + Duration::from_secs(2)], quiet_until: now, safety: now + Self::SAFETY }
    }

    /// The stack changed (ignored when that was our own doing).
    fn changed(&mut self, now: Instant) {
        if now >= self.quiet_until {
            self.passes = vec![now, now + Duration::from_millis(300), now + Duration::from_millis(1500)];
        }
    }

    /// Whether to lower now.
    fn due(&mut self, now: Instant) -> bool {
        let due = now >= self.safety || self.passes.iter().any(|&t| t <= now);
        if due {
            self.passes.retain(|&t| t > now);
            self.quiet_until = now + Self::ECHO;
            self.safety = now + Self::SAFETY;
        }
        due
    }

    fn next(&self) -> Instant {
        self.passes.iter().copied().fold(self.safety, Instant::min)
    }
}

// ---- frame times ------------------------------------------------------------------------------

/// Frames per second a continuous animation gets: the scene's own cap, the setting, the monitor.
fn fps_cap(cap: u32, setting: u32, refresh: u32, half: bool, software: bool) -> u32 {
    let limit = if setting == 0 { refresh } else { setting.min(refresh) };
    let cap = if cap == 0 { limit } else { cap.min(limit) };
    let cap = if half { (cap / 2).max(5) } else { cap };
    if software {
        cap.min(MAX_FPS_SOFTWARE)
    } else {
        cap.max(1)
    }
}

/// The time a continuous animation counts its next frame from, after a frame due at `due` was
/// drawn at `now`: `due` itself, so the rate does not drift; after a gap, now.
fn frame_time(due: Instant, now: Instant, period: Duration) -> Instant {
    if now.saturating_duration_since(due) < period {
        due
    } else {
        now
    }
}

// ---- one window -------------------------------------------------------------------------------

struct Fade {
    snap: Texture,
    /// Set with the first frame of the new scene.
    start: Option<Instant>,
    seconds: f32,
}

struct Screen {
    place: Placement,
    backdrop: Backdrop,
    /// Device pixels per logical pixel.
    scale: f32,
    surface: Option<Surface>,
    scene: Option<Box<dyn Scene>>,
    /// The library value shown.
    value: String,
    title: String,
    error: Option<String>,
    fade: Option<Fade>,
    covered: Option<String>,
    playing: bool,
    /// Draw the next frame whatever the scene's pace.
    redraw: bool,
    /// The window has a picture. Without one it is drawn even while resting.
    shown: bool,
    /// "No wallpaper" (`library::NONE`): the window is taken off the screen and nothing is drawn,
    /// the desktop's own wallpaper shows.
    blank: bool,
    last_frame: Instant,
}

impl Screen {
    fn area(&self) -> Area {
        Area { w: u32::from(self.backdrop.w), h: u32::from(self.backdrop.h), scale: self.scale }
    }
}

// ---- the engine ---------------------------------------------------------------------------------

struct App {
    options: Options,
    x: X,
    gpu: Option<Rc<Gpu>>,
    ini: PathBuf,
    settings: Settings,
    screens: Vec<Screen>,
    rotation: Rotation,
    rest: Rest,
    tray: Option<Tray>,
    hotkeys: Option<Hotkeys>,
    pointer: Pointer,
    sender: Sender,
    inbox: Inbox,
    refresh: u32,
    user_paused: bool,
    muted: bool,
    /// Why everything rests, if it does.
    resting: Option<String>,
    /// The volume the scenes were given last.
    volume: f32,
    lowering: Option<Lowering>,
    /// Still pictures shown by the desktop itself.
    native: Native,
    /// Ask the pause rules in this turn.
    check_rules: bool,
    next_rotation: Option<Instant>,
    next_background: Instant,
    next_tray: Instant,
    /// Something the tray shows has changed.
    tray_dirty: bool,
    frames: u64,
    debug: bool,
    quit: bool,
}

/// Run the wallpaper until it is told to quit.
pub fn run(instance: &Instance, options: Options) -> Result<(), String> {
    let (sender, inbox) = control::channel()?;
    wake::wake_on_signal(inbox.waker());
    instance.serve(sender.clone())?;
    // As on Windows, the cat comes with the wallpaper unless she was switched off.
    if crate::katze::wanted() && control::cat_pid(&control::runtime_dir()).is_none() {
        if let Err(e) = super::tray::start_self(crate::katze::ARG) {
            log(&format!("cat not started: {e}"));
        }
    }
    let mut app = App::new(options, sender, inbox)?;
    let result = app.run();
    app.collect_windmill_settings();
    app.native.restore();
    result
}

impl App {
    fn new(options: Options, sender: Sender, inbox: Inbox) -> Result<App, String> {
        let ini = settings::path();
        let mut settings = Settings::load(&ini);
        if let Some(style) = options.style {
            settings.style = style;
        }
        let x = X::connect()?;
        x.watch_desktop();
        let now = Instant::now();
        let refresh = x.refresh_rate();
        if !settings.hotkeys {
            Hotkeys::forget();
        }
        let lowering = x.needs_lowering().then(|| Lowering::new(now));
        let mut app = App {
            options,
            x,
            gpu: None,
            ini,
            rotation: Rotation::new(&settings),
            rest: Rest::new(sender.clone()),
            tray: Tray::start(sender.clone()),
            hotkeys: settings.hotkeys.then(|| Hotkeys::start(sender.clone())).flatten(),
            pointer: Pointer::default(),
            settings,
            screens: Vec::new(),
            sender,
            inbox,
            refresh,
            user_paused: false,
            muted: false,
            resting: None,
            volume: 0.0,
            lowering,
            native: Native::new(),
            check_rules: true,
            next_rotation: None,
            next_background: now + Duration::from_secs(10),
            next_tray: now,
            tray_dirty: true,
            frames: 0,
            debug: std::env::var_os("WINDMILL_DEBUG").is_some(),
            quit: false,
        };
        let places = rotation::layout(&app.settings, &app.x.monitor_rects());
        for place in places {
            let backdrop = app.x.backdrop(place.rect)?;
            let scale = app.x.scale();
            app.screens.push(Screen { place, backdrop, scale, surface: None, scene: None, value: String::new(), title: String::new(), error: None, fade: None, covered: None, playing: false, redraw: true, shown: false, blank: false, last_frame: now });
        }
        // The windows start on the screen: where nothing is wanted they go at once, so there is
        // no black flash before the first turn.
        for i in 0..app.screens.len() {
            if library::is_none(&app.wanted(i)) {
                app.screens[i].blank = true;
                app.x.set_visible(&app.screens[i].backdrop, false);
            }
        }
        let opened = app.open_gpu().and_then(|gpu| {
            let renderer = gpu.renderer();
            app.gpu = Some(gpu);
            app.make_surfaces().map(|()| renderer)
        });
        match opened {
            Ok(renderer) => log(&format!("wallpaper on {} monitor(s), {} Hz, drawn by {renderer}", app.screens.len(), app.refresh)),
            Err(e) => {
                app.gpu = None;
                app.screens.iter_mut().for_each(|s| s.surface = None);
                log(&format!("wallpaper on {} monitor(s), software rendering ({e})", app.screens.len()));
            }
        }
        app.rules();
        app.update_wallpapers(false);
        Ok(app)
    }

    fn open_gpu(&self) -> Result<Rc<Gpu>, String> {
        if std::env::var_os("WINDMILL_SOFTWARE").is_some() {
            return Err("WINDMILL_SOFTWARE is set".into());
        }
        Gpu::new(self.x.visual())
    }

    fn make_surfaces(&mut self) -> Result<(), String> {
        let Some(gpu) = &self.gpu else { return Ok(()) };
        // The surfaces use their own connection: the server must have the windows by now.
        self.x.sync();
        for s in self.screens.iter_mut().filter(|s| s.surface.is_none()) {
            let area = s.area();
            s.surface = Some(gpu.window(s.backdrop.id(), area.w as usize, area.h as usize)?);
        }
        Ok(())
    }

    /// Make the windows fit the monitors again. Scenes stay on the window of their number.
    fn relayout(&mut self) -> Result<(), String> {
        self.refresh = self.x.refresh_rate();
        let places = rotation::layout(&self.settings, &self.x.monitor_rects());
        if places.iter().eq(self.screens.iter().map(|s| &s.place)) {
            return Ok(());
        }
        log(&format!("display changed: {} window(s), {} Hz", places.len(), self.refresh));
        let mut old = std::mem::take(&mut self.screens).into_iter();
        for place in places {
            let backdrop = self.x.backdrop(place.rect)?;
            let previous = old.next();
            let scale = self.x.scale();
            let mut s = Screen { place, backdrop, scale, surface: None, scene: None, value: String::new(), title: String::new(), error: None, fade: None, covered: None, playing: false, redraw: true, shown: false, blank: false, last_frame: Instant::now() };
            if let Some(p) = previous {
                (s.scene, s.value, s.title, s.error, s.blank) = (p.scene, p.value, p.title, p.error, p.blank);
                let area = s.area();
                if let Some(sc) = s.scene.as_mut() {
                    sc.resize(area);
                    sc.set_playing(false);
                }
                if s.blank {
                    self.x.set_visible(&s.backdrop, false);
                }
                if let (Some(gpu), Some(surface)) = (&self.gpu, p.surface) {
                    gpu.destroy(surface);
                }
                self.x.destroy_backdrop(p.backdrop);
            }
            self.screens.push(s);
        }
        for p in old {
            if let (Some(gpu), Some(surface)) = (&self.gpu, p.surface) {
                gpu.destroy(surface);
            }
            self.x.destroy_backdrop(p.backdrop);
        }
        // The new windows are visible: hand over again.
        self.native.forget();
        self.make_surfaces()?;
        if self.lowering.is_some() {
            self.lowering = Some(Lowering::new(Instant::now()));
        }
        self.check_rules = true;
        Ok(())
    }

    // ---- what the screens show --------------------------------------------------------------

    /// What screen `i` should show now: the command line's scene, else what the rotation says.
    fn wanted(&mut self, i: usize) -> String {
        match &self.options.scene {
            Some(v) => v.clone(),
            None => self.rotation.shows(&self.settings, i),
        }
    }

    /// Switch the screens whose wanted wallpaper changed (settings, playlist, schedule).
    fn update_wallpapers(&mut self, fade: bool) {
        for i in 0..self.screens.len() {
            let want = self.wanted(i);
            if self.screens[i].value != want || (self.screens[i].scene.is_none() && !self.screens[i].blank) {
                self.switch_to(i, &want, fade);
            }
        }
        self.rotation.keep(self.screens.len());
        // Never sooner than a second: a deadline in the past would keep the loop busy.
        self.next_rotation = self.rotation.deadline().map(|d| d.max(Instant::now() + Duration::from_secs(1)));
    }

    /// Show `value` on screen `i`, crossfading from what was there.
    fn switch_to(&mut self, i: usize, value: &str, fade: bool) {
        log(&format!("monitor {}: wallpaper {value}", i + 1));
        if library::is_none(value) {
            self.show_nothing(i, value);
            return;
        }
        if self.screens[i].blank {
            // The window comes back, below everything; it has no picture yet.
            let s = &mut self.screens[i];
            (s.blank, s.shown, s.redraw) = (false, false, true);
            self.x.set_visible(&self.screens[i].backdrop, true);
        }
        let seconds = self.settings.fade;
        let snap = if fade && seconds > 0.0 && self.screens[i].shown { self.snapshot(i) } else { None };
        self.screens[i].scene = None;
        self.screens[i].error = None;
        let env = Env { gpu: self.gpu.as_ref(), area: self.screens[i].area(), settings: &self.settings, waker: self.inbox.waker() };
        let mut sc = match scene::create(value, &env) {
            Ok(sc) => sc,
            Err(e) => {
                log(&format!("wallpaper \"{value}\" does not work: {e}. Showing the windmill."));
                self.screens[i].error = Some(e);
                Box::new(WindmillScene::new(env.area, env.settings))
            }
        };
        if let Some(w) = sc.as_windmill() {
            if let Some(hours) = self.options.hours {
                w.fast_forward(hours * 3600.0);
            }
            if self.options.preroll > 0.0 {
                w.fast_forward(self.options.preroll);
            }
            w.set_paused(self.user_paused);
        }
        sc.set_volume(self.volume);
        let s = &mut self.screens[i];
        s.title = sc.title();
        s.value = value.to_string();
        s.scene = Some(sc);
        s.redraw = true;
        s.playing = false; // new scenes stand still until `maintain` starts them
        s.fade = snap.map(|snap| Fade { snap, start: None, seconds });
        self.tray_dirty = true;
    }

    /// Show nothing on screen `i`: its window goes off the screen and the desktop's own wallpaper
    /// shows. The program goes on: tray, settings, cat.
    fn show_nothing(&mut self, i: usize, value: &str) {
        let s = &mut self.screens[i];
        s.scene = None;
        s.error = None;
        s.fade = None;
        s.covered = None;
        s.playing = false;
        s.redraw = false;
        s.shown = false;
        s.blank = true;
        s.value = value.to_string();
        s.title = library::Entry::none().title;
        self.x.set_visible(&self.screens[i].backdrop, false);
        self.tray_dirty = true;
    }

    /// Draw the current scene once more and keep it as a texture (for the crossfade).
    fn snapshot(&mut self, i: usize) -> Option<Texture> {
        let gpu = self.gpu.clone()?;
        let s = &mut self.screens[i];
        let area = s.area();
        let scene = s.scene.as_mut()?;
        if !gpu.begin(s.surface?) {
            return None;
        }
        gpu.clear([0.0, 0.0, 0.0]);
        let mut ctx = Ctx { gpu: &gpu, area, now: Instant::now(), mouse: None, force: true };
        if !scene.render(&mut ctx).ok()? {
            return None;
        }
        gpu.snapshot().ok()
    }

    /// Seed and style the windmill changed by itself (automatic changes, new points).
    fn collect_windmill_settings(&mut self) {
        let mut changed = None;
        for w in self.screens.iter_mut().filter_map(|s| s.scene.as_mut()).filter_map(|sc| sc.as_windmill()) {
            if w.dirty {
                w.dirty = false;
                changed = Some(w.changed_settings());
            }
        }
        if let Some((seed, style)) = changed {
            self.settings.seed = seed;
            self.settings.style = style;
            self.save();
        }
    }

    // ---- settings and commands ----------------------------------------------------------------

    fn save(&self) {
        if let Err(e) = self.settings.save(&self.ini) {
            log(&format!("settings not saved: {e}"));
        }
    }

    /// Take over new settings: scenes, windows, rotation, hotkeys.
    fn apply_settings(&mut self, new: Settings) -> Result<(), String> {
        let old = std::mem::replace(&mut self.settings, new);
        crate::i18n::set_language(self.settings.language);
        for s in &mut self.screens {
            if let Some(sc) = s.scene.as_mut() {
                sc.settings_changed(&old, &self.settings);
            }
            s.redraw = true;
        }
        if self.settings.hotkeys != old.hotkeys {
            self.hotkeys = None;
            self.hotkeys = self.settings.hotkeys.then(|| Hotkeys::start(self.sender.clone())).flatten();
        }
        self.rotation.settings_changed(&old, &self.settings);
        if self.settings.monitor_mode != old.monitor_mode {
            self.relayout()?;
        }
        self.check_rules = true;
        self.update_wallpapers(true);
        Ok(())
    }

    /// Apply the settings file (written by the settings window) to the running wallpaper.
    fn reload_settings(&mut self) -> Result<(), String> {
        let mut new = Settings::load(&self.ini);
        log("settings loaded again");
        // The windmill keeps its current points unless their number or start line changed.
        if new.points == self.settings.points && new.start == self.settings.start {
            new.seed = self.settings.seed;
        }
        if new != self.settings {
            self.apply_settings(new)?;
        }
        self.save();
        Ok(())
    }

    fn change_settings(&mut self, change: impl FnOnce(&mut Settings)) -> Result<(), String> {
        let mut new = self.settings.clone();
        change(&mut new);
        new.clamp();
        self.apply_settings(new)?;
        self.save();
        Ok(())
    }

    fn set_paused(&mut self, paused: bool) {
        self.user_paused = paused;
        for w in self.screens.iter_mut().filter_map(|s| s.scene.as_mut()).filter_map(|sc| sc.as_windmill()) {
            w.set_paused(paused);
        }
        log(if paused { "paused" } else { "resumed" });
    }

    fn handle(&mut self, command: Command) -> Result<(), String> {
        self.tray_dirty = true;
        match command {
            Command::Quit => self.quit = true,
            Command::Reload => self.reload_settings()?,
            Command::Next => {
                self.rotation.next(&self.settings);
                self.update_wallpapers(true);
            }
            Command::TogglePause => self.set_paused(!self.user_paused),
            Command::ToggleSound => {
                if self.settings.sound {
                    self.muted = !self.muted;
                } else {
                    self.muted = false;
                    self.change_settings(|s| s.sound = true)?;
                }
                log(if self.muted || !self.settings.sound { "sound off" } else { "sound on" });
            }
            Command::SetWallpaper { screen, value } => {
                self.rotation.picked();
                self.change_settings(|s| match screen {
                    Some(i) if s.monitor_mode == 1 => s.set_wallpaper_for(i, &value),
                    _ => s.wallpaper = value,
                })?;
                // Picking the one already set changes no setting, but ends the playlist's turn.
                self.update_wallpapers(true);
            }
            Command::Edit(change) => self.change_settings(change)?,
            Command::NewPoints => {
                for w in self.screens.iter_mut().filter_map(|s| s.scene.as_mut()).filter_map(|sc| sc.as_windmill()) {
                    w.new_points(MANUAL_FADE);
                }
                self.collect_windmill_settings();
            }
            Command::ResetProgress => {
                for w in self.screens.iter_mut().filter_map(|s| s.scene.as_mut()).filter_map(|sc| sc.as_windmill()) {
                    w.reset_progress();
                }
            }
            Command::Recheck => self.check_rules = true,
        }
        Ok(())
    }

    // ---- resting, playing, sound, tray ------------------------------------------------------

    /// Ask the pause rules.
    fn rules(&mut self) {
        self.check_rules = false;
        let reason = self.rest.reason(&self.settings);
        if reason != self.resting {
            match &reason {
                Some(r) => log(&format!("resting: {r}")),
                None => log("resting is over"),
            }
            self.tray_dirty = true;
            if reason.is_none() {
                self.screens.iter_mut().for_each(|s| s.redraw = true);
            }
            self.resting = reason;
        }
        for (i, s) in self.screens.iter_mut().enumerate() {
            let covered = if self.settings.pause_when_covered && !s.blank { self.rest.covered(&self.settings, &s.place.monitors) } else { None };
            if covered != s.covered {
                match &covered {
                    Some(c) => log(&format!("monitor {} rests: {c}", i + 1)),
                    None => {
                        log(&format!("monitor {}: desktop visible", i + 1));
                        s.redraw = true;
                    }
                }
                s.covered = covered;
                self.tray_dirty = true;
            }
        }
    }

    fn drawing(&self, s: &Screen) -> bool {
        s.scene.is_some() && !self.user_paused && self.resting.is_none() && s.covered.is_none()
    }

    /// The volume the conditions allow now (0 = silent).
    fn sound_gate(&mut self) -> f32 {
        let s = &self.settings;
        if !s.sound || self.muted || self.user_paused || self.resting.is_some() || self.screens.iter().all(|sc| sc.covered.is_some()) || !self.rest.sound_allowed(s) {
            return 0.0;
        }
        s.volume as f32 / 100.0
    }

    /// What follows from the state: which scenes play, how loud, what the tray shows.
    fn maintain(&mut self, now: Instant) {
        for i in 0..self.screens.len() {
            let play = self.drawing(&self.screens[i]);
            let s = &mut self.screens[i];
            if play != s.playing {
                s.playing = play;
                if let Some(sc) = s.scene.as_mut() {
                    sc.set_playing(play);
                }
                if play {
                    s.redraw = true;
                }
            }
        }
        let gate = self.sound_gate();
        if gate != self.volume {
            self.volume = gate;
            self.screens.iter_mut().filter_map(|s| s.scene.as_mut()).for_each(|sc| sc.set_volume(gate));
        }
        // Hidden scenes with their own clock (the windmill) catch up now and then, so showing
        // them again never has to simulate days at once.
        if now >= self.next_background {
            self.next_background = now + Duration::from_secs(10);
            for s in self.screens.iter_mut().filter(|s| !s.playing) {
                if let Some(sc) = s.scene.as_mut() {
                    sc.background();
                }
            }
            self.collect_windmill_settings();
        }
        if self.tray.is_some() && (self.tray_dirty || now >= self.next_tray) {
            self.next_tray = now + Duration::from_secs(30);
            self.update_tray();
        }
    }

    fn update_tray(&mut self) {
        self.tray_dirty = false;
        let screens = self
            .screens
            .iter_mut()
            .map(|s| {
                let status = s.scene.as_ref().map(|sc| sc.status()).unwrap_or_default();
                ScreenState { title: s.title.clone(), value: s.value.clone(), error: s.error.clone(), covered: s.covered.clone(), status }
            })
            .collect();
        let monitors = self.screens.iter().map(|s| s.place.monitors.len()).sum();
        let state = State { settings: self.settings.clone(), paused: self.user_paused, muted: self.muted, resting: self.resting.clone(), screens, monitors, refresh: self.refresh };
        if let Some(tray) = &mut self.tray {
            tray.update(state);
        }
    }

    // ---- still pictures on the desktop ------------------------------------------------------

    /// With `standbild_windows`: when every window shows the same still picture, the desktop
    /// shows it and our windows are taken away; otherwise the desktop gets its own back.
    fn hand_over(&mut self) {
        // While a picture is read or faded in, things stay as they are.
        if self.screens.iter().any(|s| s.fade.is_some() || s.scene.as_ref().is_some_and(|sc| sc.loading())) {
            return;
        }
        let spanned = self.settings.monitor_mode == 2;
        let mut stills = self.screens.iter().map(|s| s.scene.as_ref().and_then(|sc| sc.still_image()));
        let first = stills.next().flatten().filter(|p| stills.all(|s| s == Some(p)));
        let want = first.filter(|_| self.settings.static_native).and_then(|p| native::wanted(p, Fit::from_u32(self.settings.fit), spanned));
        let was = self.native.active();
        self.native.show(want);
        if self.native.active() != was {
            for s in self.screens.iter_mut().filter(|s| !s.blank) {
                self.x.set_visible(&s.backdrop, was);
                if was {
                    (s.redraw, s.shown) = (true, false);
                }
            }
            // Windows taken back are drawn in the next turn of the loop.
            if was {
                self.inbox.waker().wake();
            }
        }
    }

    // ---- frames -----------------------------------------------------------------------------

    fn cap(&self, cap: u32) -> u32 {
        fps_cap(cap, self.settings.fps, self.refresh, self.rest.half_rate(&self.settings), self.gpu.is_none())
    }

    /// When screen `i` gets its next frame, and the frame period for continuous animations.
    /// None: not until something happens.
    fn due(&self, i: usize) -> Option<(Instant, Option<Duration>)> {
        let s = &self.screens[i];
        let scene = s.scene.as_ref()?;
        // Nothing to draw while the window keeps its old content, or the desktop shows the picture.
        if s.shown && (!self.drawing(s) || scene.loading() || (self.native.active() && scene.still_image().is_some())) {
            return None;
        }
        let pace = if s.fade.is_some() || s.redraw { Pace::Vsync(0) } else { scene.pace() };
        match pace {
            Pace::Vsync(cap) => {
                let period = Duration::from_secs_f64(1.0 / f64::from(self.cap(cap)));
                // Asked for explicitly: at once.
                Some((if s.shown { s.last_frame + period } else { s.last_frame }, Some(period)))
            }
            Pace::At(t) => {
                // Not before the frame rate limit allows (the medium's clock keeps running).
                let gap = timed_min_interval(self.settings.fps, self.refresh, self.rest.half_rate(&self.settings), scene.frame_rate());
                Some((gap.map_or(t, |gap| t.max(s.last_frame + gap)), None))
            }
            Pace::Idle => None,
        }
    }

    /// Draw the screens whose time has come.
    fn frames(&mut self) -> Result<(), String> {
        for i in 0..self.screens.len() {
            let Some((due, period)) = self.due(i) else { continue };
            let now = Instant::now();
            if due > now {
                continue;
            }
            self.frame(i, now)?;
            if let Some(s) = self.screens.get_mut(i) {
                s.last_frame = period.map_or(now, |p| frame_time(due, now, p));
                s.redraw = false;
                s.shown = true;
            }
        }
        Ok(())
    }

    /// The pointer for the scene of screen `i`, if it wants it and it is over its desktop.
    fn mouse(&mut self, i: usize, now: Instant) -> Option<Mouse> {
        let s = &self.screens[i];
        if !self.settings.mouse || !s.scene.as_ref().is_some_and(|sc| sc.wants_mouse()) {
            return None;
        }
        let (x, y, down) = self.pointer.read(&self.x, now)?;
        let r = s.place.rect;
        (x >= r.l && x < r.r && y >= r.t && y < r.b).then(|| Mouse { x: x - r.l, y: y - r.t, down })
    }

    fn frame(&mut self, i: usize, now: Instant) -> Result<(), String> {
        let gpu = self.gpu.clone();
        let mouse = self.mouse(i, now);
        let s = &mut self.screens[i];
        let area = s.area();
        let force = s.redraw || s.fade.is_some() || !s.shown;
        let Some(scene) = s.scene.as_mut() else { return Ok(()) };
        let Some(gpu) = gpu else {
            if let Some((frame, over)) = scene.render_software(now) {
                match over {
                    Some(over) => self.x.present_over(&s.backdrop, frame, over),
                    None => self.x.present(&s.backdrop, &frame.px),
                }
                // The server reads the shared memory after this point: wait before the next frame.
                self.x.sync();
                self.count(now);
            }
            return Ok(());
        };
        let stopped = || "the graphics driver stopped drawing".to_string();
        let Some(surface) = s.surface else { return Ok(()) };
        if !gpu.begin(surface) {
            return Err(stopped());
        }
        if s.fade.is_some() {
            gpu.clear([0.0, 0.0, 0.0]);
        }
        let mut ctx = Ctx { gpu: &gpu, area, now, mouse, force };
        let drew = match scene.render(&mut ctx) {
            Ok(drew) => drew,
            Err(e) => {
                log(&format!("monitor {}: {e}", i + 1));
                // Keeps the value, so the rotation does not try the broken one again at once.
                let value = std::mem::take(&mut s.value);
                self.switch_to(i, library::WINDMILL, false);
                self.screens[i].value = value;
                self.screens[i].error = Some(e);
                return Ok(());
            }
        };
        let mut faded = false;
        if let Some(f) = &mut s.fade {
            let t = f.start.get_or_insert(now).elapsed().as_secs_f32() / f.seconds.max(0.01);
            if t >= 1.0 {
                s.fade = None;
            } else {
                gpu.quad(&f.snap, [0.0, 0.0, 1.0, 1.0], [0.0, 0.0, area.w as f32, area.h as f32], fade_alpha(t), Blend::Opaque);
                faded = true;
            }
        }
        if (drew || faded) && !self.native.active() {
            if !gpu.show(surface) {
                return Err(stopped());
            }
            self.count(now);
        }
        Ok(())
    }

    fn count(&mut self, started: Instant) {
        self.frames += 1;
        if self.debug && (self.frames <= 3 || self.frames % 60 == 0) {
            log(&format!("frame {}: {:.1} ms to draw and show", self.frames, started.elapsed().as_secs_f64() * 1000.0));
        }
    }

    // ---- the loop ---------------------------------------------------------------------------

    /// The next moment something has to be done without an event.
    fn next_wake(&self) -> Option<Instant> {
        let mut next: Option<Instant> = None;
        let mut add = |t: Instant| next = Some(next.map_or(t, |n| n.min(t)));
        (0..self.screens.len()).filter_map(|i| self.due(i)).for_each(|(t, _)| add(t));
        if self.screens.iter().any(|s| s.scene.as_ref().is_some_and(|sc| sc.has_background())) {
            add(self.next_background);
        }
        if let Some(l) = &self.lowering {
            add(l.next());
        }
        self.next_rotation.into_iter().for_each(&mut add);
        if let Some(t) = self.rest.next_check() {
            // At most ten times a second, even if the rules forget to move it on.
            add(t.max(Instant::now() + Duration::from_millis(100)));
        }
        if self.tray.is_some() {
            add(self.next_tray);
        }
        next
    }

    fn run(&mut self) -> Result<(), String> {
        let frames_limit = std::env::var("WINDMILL_FRAMES").ok().and_then(|v| v.parse::<u64>().ok());
        let mut events = Events::default();
        while !self.quit && !STOP.load(std::sync::atomic::Ordering::Relaxed) {
            events.add(self.x.events());
            let now = Instant::now();
            let seen = std::mem::take(&mut events);
            if seen.lost {
                eprintln!("windmill: the X server is gone, quitting");
                break;
            }
            for window in seen.exposed {
                for s in self.screens.iter_mut().filter(|s| s.backdrop.id() == window) {
                    (s.redraw, s.shown) = (true, false);
                }
            }
            if seen.monitors_changed {
                self.relayout()?;
                self.update_wallpapers(false);
            }
            if seen.desktop_changed {
                self.check_rules = true;
                if let Some(l) = &mut self.lowering {
                    l.changed(now);
                }
            }
            for command in self.inbox.take() {
                self.handle(command)?;
            }
            if self.quit {
                break;
            }
            if self.next_rotation.is_some_and(|t| t <= now) {
                self.update_wallpapers(true);
            }
            if self.check_rules || self.rest.next_check().is_some_and(|t| t <= now) {
                self.rules();
            }
            if self.lowering.as_mut().is_some_and(|l| l.due(now)) {
                self.screens.iter().filter(|s| !s.blank).for_each(|s| self.x.keep_below(&s.backdrop));
            }
            self.maintain(now);
            self.frames()?;
            self.hand_over();
            if frames_limit.is_some_and(|n| self.frames >= n) {
                break;
            }
            self.x.flush();
            // Replies may have brought events along, which the socket no longer announces.
            events = self.x.events();
            if !events.is_empty() {
                continue;
            }
            let timeout = self.next_wake().map(|t| t.saturating_duration_since(Instant::now()));
            // A signal since the check above has set the flag; a later one ends the wait.
            if timeout.is_none_or(|t| !t.is_zero()) && !STOP.load(std::sync::atomic::Ordering::Relaxed) {
                wake::wait(&[self.x.fd(), self.inbox.waker().fd()], timeout);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_rate_limits() {
        assert_eq!(fps_cap(60, 60, 144, false, false), 60);
        assert_eq!(fps_cap(0, 0, 144, false, false), 144);
        assert_eq!(fps_cap(60, 0, 50, false, false), 50);
        assert_eq!(fps_cap(60, 30, 60, false, false), 30);
        assert_eq!(fps_cap(60, 60, 60, true, false), 30);
        assert_eq!(fps_cap(60, 60, 60, false, true), MAX_FPS_SOFTWARE);
    }

    #[test]
    fn frames_keep_their_beat_until_a_gap() {
        let t = Instant::now();
        let period = Duration::from_millis(16);
        assert_eq!(frame_time(t, t + Duration::from_millis(3), period), t);
        let late = t + Duration::from_millis(40);
        assert_eq!(frame_time(t, late, period), late);
    }

    #[test]
    fn lowering_follows_changes_but_not_its_own_echo() {
        let t = Instant::now();
        let ms = |n| t + Duration::from_millis(n);
        let mut l = Lowering::new(t);
        assert!(l.due(t) && !l.due(ms(1)));
        assert!(l.due(ms(500)) && l.due(ms(2000)) && !l.due(ms(2001)));
        assert_eq!(l.next(), ms(2000) + Lowering::SAFETY, "then only the slow pass");
        l.changed(ms(3000));
        assert!(l.due(ms(3000)));
        l.changed(ms(3050));
        assert!(!l.due(ms(3051)), "our own request");
        assert!(l.due(ms(3300)) && l.due(ms(4500)) && !l.due(ms(4501)));
    }
}
