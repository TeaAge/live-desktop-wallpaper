//! The X11 connection of the wallpaper and the cat: the map of the desktop (monitors, windows in
//! stacking order, panels, the window in front), the pointer and idle time, the wallpaper's own
//! windows, and memory shared with the server for pictures. The cat's windows are built on it
//! in `katze/linux/`.
//!
//! x11rb speaks the protocol itself, so no system library is needed. Transparency needs a
//! compositing window manager (nearly every desktop has one); without it a window with an
//! alpha channel shows black where it is transparent.

use std::collections::HashMap;
use std::os::fd::{AsRawFd, RawFd};

use super::raster::Frame;
use windmill_cat::world::{Desk, Monitor, Rect, Window as DeskWindow};
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::randr;
use x11rb::protocol::screensaver::{self, ConnectionExt as _};
use x11rb::protocol::shm::{self, ConnectionExt as _};
use x11rb::protocol::shape::{self, ConnectionExt as _};
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;

/// Pixels per centimetre of cat at the size setting 1 and 96 dpi (the same as on Windows).
pub const PX_PER_CM: f32 = 2.4;

type Res<T> = Result<T, String>;

fn err<E: std::fmt::Display>(what: &'static str) -> impl FnOnce(E) -> String {
    move |e| format!("{what}: {e}")
}

/// Atoms looked up once.
struct Atoms {
    client_list_stacking: Atom,
    active_window: Atom,
    frame_extents: Atom,
    workarea: Atom,
    wm_state: Atom,
    state_hidden: Atom,
    state_fullscreen: Atom,
    window_type: Atom,
    type_normal: Atom,
    type_dialog: Atom,
    type_utility: Atom,
    type_dock: Atom,
    type_desktop: Atom,
    restack: Atom,
    bypass_compositor: Atom,
    pid: Atom,
}

/// Whether the desktop is GNOME.
fn gnome() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.split(':').any(|p| p.eq_ignore_ascii_case("gnome")))
}

pub struct X {
    conn: RustConnection,
    root: Window,
    atoms: Atoms,
    depth32: Option<(Visualid, Colormap)>,
    has_shape: bool,
    has_randr: bool,
    has_saver: bool,
    has_shm: bool,
    /// Windows we have seen: the last frame and when it last changed (unix seconds).
    seen: HashMap<u64, (Rect, f64)>,
    last_active: u32,
    /// Windows that belong to us (never walked on).
    own: Vec<Window>,
}

/// A monitor as the X server describes it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub rect: Rect,
    /// Without the panels, where the window manager says so.
    pub work: Rect,
    /// Dots per inch, from its size (96 when unknown).
    pub dpi: f32,
    pub primary: bool,
}

/// The window in front.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Front {
    pub window: u32,
    /// It fills its monitor (`_NET_WM_STATE_FULLSCREEN`).
    pub fullscreen: bool,
    /// It asks the compositor to step aside (`_NET_WM_BYPASS_COMPOSITOR`): games, video players.
    pub exclusive: bool,
    /// Its process, as it says itself.
    pub pid: Option<u32>,
}

/// What the wallpaper wants to hear from the server (see [`X::watch_desktop`]).
#[derive(Default, Debug)]
pub struct Events {
    /// Windows of ours whose content has to be drawn again.
    pub exposed: Vec<u32>,
    pub monitors_changed: bool,
    /// The stacking order or the active window changed (also by Wayland windows on GNOME).
    pub desktop_changed: bool,
    /// The X server is gone (logout, crashed XWayland). Nothing more will ever arrive, while the
    /// socket stays readable: the caller has to stop, or it would spin.
    pub lost: bool,
}

impl Events {
    pub fn is_empty(&self) -> bool {
        self.exposed.is_empty() && !self.monitors_changed && !self.desktop_changed && !self.lost
    }

    pub fn add(&mut self, other: Events) {
        self.exposed.extend(other.exposed);
        self.monitors_changed |= other.monitors_changed;
        self.desktop_changed |= other.desktop_changed;
        self.lost |= other.lost;
    }
}

impl X {
    pub fn connect() -> Res<X> {
        X::connect_to(None)
    }

    /// A connection to the display `name` (None: `$DISPLAY`).
    pub fn connect_to(name: Option<&str>) -> Res<X> {
        let (conn, num) = x11rb::connect(name).map_err(err("cannot connect to the X server (is DISPLAY set? Wayland-only sessions need XWayland)"))?;
        let root = conn.setup().roots[num].root;
        let atom = |name: &str| -> Res<Atom> { Ok(conn.intern_atom(false, name.as_bytes()).map_err(err("intern_atom"))?.reply().map_err(err("intern_atom"))?.atom) };
        let atoms = Atoms {
            client_list_stacking: atom("_NET_CLIENT_LIST_STACKING")?,
            active_window: atom("_NET_ACTIVE_WINDOW")?,
            frame_extents: atom("_NET_FRAME_EXTENTS")?,
            workarea: atom("_NET_WORKAREA")?,
            wm_state: atom("_NET_WM_STATE")?,
            state_hidden: atom("_NET_WM_STATE_HIDDEN")?,
            state_fullscreen: atom("_NET_WM_STATE_FULLSCREEN")?,
            window_type: atom("_NET_WM_WINDOW_TYPE")?,
            type_normal: atom("_NET_WM_WINDOW_TYPE_NORMAL")?,
            type_dialog: atom("_NET_WM_WINDOW_TYPE_DIALOG")?,
            type_utility: atom("_NET_WM_WINDOW_TYPE_UTILITY")?,
            type_dock: atom("_NET_WM_WINDOW_TYPE_DOCK")?,
            type_desktop: atom("_NET_WM_WINDOW_TYPE_DESKTOP")?,
            restack: atom("_NET_RESTACK_WINDOW")?,
            bypass_compositor: atom("_NET_WM_BYPASS_COMPOSITOR")?,
            pid: atom("_NET_WM_PID")?,
        };
        let has = |name: &'static str| conn.extension_information(name).ok().flatten().is_some();
        let (has_shape, has_randr, has_saver, has_shm) = (has(shape::X11_EXTENSION_NAME), has(randr::X11_EXTENSION_NAME), has(screensaver::X11_EXTENSION_NAME), has(shm::X11_EXTENSION_NAME));
        // A 32-bit TrueColor visual: that is where the alpha channel lives.
        let mut depth32 = None;
        for d in &conn.setup().roots[num].allowed_depths {
            if d.depth == 32 {
                if let Some(v) = d.visuals.iter().find(|v| v.class == VisualClass::TRUE_COLOR) {
                    let cmap = conn.generate_id().map_err(err("generate_id"))?;
                    conn.create_colormap(ColormapAlloc::NONE, cmap, root, v.visual_id).map_err(err("create_colormap"))?;
                    depth32 = Some((v.visual_id, cmap));
                    break;
                }
            }
        }
        conn.flush().map_err(err("flush"))?;
        Ok(X { conn, root, atoms, depth32, has_shape, has_randr, has_saver, has_shm, seen: HashMap::new(), last_active: 0, own: Vec::new() })
    }

    /// The visual of the screen, which the backdrop windows use.
    pub fn visual(&self) -> u32 {
        self.conn.setup().roots.iter().find(|r| r.root == self.root).map_or(0, |r| r.root_visual)
    }

    pub fn has_argb(&self) -> bool {
        self.depth32.is_some()
    }

    /// The connection, for windows of other parts (the cat's sprites, her menu).
    pub fn conn(&self) -> &RustConnection {
        &self.conn
    }

    pub fn root(&self) -> Window {
        self.root
    }

    /// The 32-bit visual and its colormap: windows with an alpha channel.
    pub fn argb(&self) -> Option<(Visualid, Colormap)> {
        self.depth32
    }

    pub fn has_shape(&self) -> bool {
        self.has_shape
    }

    /// An atom by name (0 if the server does not answer).
    pub fn atom(&self, name: &str) -> Atom {
        self.conn.intern_atom(false, name.as_bytes()).ok().and_then(|c| c.reply().ok()).map_or(0, |r| r.atom)
    }

    /// Mark a window of ours, so she does not stand on it.
    pub fn own(&mut self, w: Window) {
        self.own.push(w);
    }

    fn prop32(&self, win: Window, prop: Atom, ty: impl Into<Atom>, len: u32) -> Vec<u32> {
        self.conn
            .get_property(false, win, prop, ty, 0, len)
            .ok()
            .and_then(|c| c.reply().ok())
            .and_then(|r| r.value32().map(|v| v.collect()))
            .unwrap_or_default()
    }

    // ---- pointer, keys, idle -------------------------------------------------------------------

    /// Pointer position (root coordinates) and whether the left button is down.
    pub fn pointer(&self) -> (f32, f32, bool) {
        match self.conn.query_pointer(self.root).ok().and_then(|c| c.reply().ok()) {
            Some(p) => (p.root_x as f32, p.root_y as f32, u16::from(p.mask) & u16::from(KeyButMask::BUTTON1) != 0),
            None => (0.0, 0.0, false),
        }
    }

    /// Whether the server says how long the user has been idle (XScreenSaver).
    pub fn has_saver(&self) -> bool {
        self.has_saver
    }

    /// Whether the screen saver runs (or the screen is blanked by it).
    pub fn saver_on(&self) -> bool {
        self.has_saver && self.conn.screensaver_query_info(self.root).ok().and_then(|c| c.reply().ok()).is_some_and(|r| r.state == u8::from(screensaver::State::ON))
    }

    /// The rectangles of the windows that lie over the desktop (panels included).
    pub fn windows_over_desktop(&self) -> Vec<Rect> {
        self.prop32(self.root, self.atoms.client_list_stacking, AtomEnum::WINDOW, 4096)
            .into_iter()
            .filter_map(|w| {
                if self.own.contains(&w) || self.prop32(w, self.atoms.window_type, AtomEnum::ATOM, 8).contains(&self.atoms.type_desktop) {
                    return None;
                }
                // Not viewable: minimized or on another workspace.
                if self.conn.get_window_attributes(w).ok()?.reply().ok()?.map_state != MapState::VIEWABLE {
                    return None;
                }
                let geo = self.conn.get_geometry(w).ok()?.reply().ok()?;
                let pos = self.conn.translate_coordinates(w, self.root, 0, 0).ok()?.reply().ok()?;
                let (l, t) = (f32::from(pos.dst_x), f32::from(pos.dst_y));
                Some(Rect::new(l, t, l + f32::from(geo.width), t + f32::from(geo.height)))
            })
            .collect()
    }

    // ---- the desktop -------------------------------------------------------------------------

    /// Pixels per logical pixel from the desktop's font DPI (`Xft.dpi`).
    pub fn scale(&self) -> f32 {
        let dpi = x11rb::resource_manager::new_from_default(&self.conn).ok().and_then(|db| db.get_value::<f32>("Xft.dpi", "Xft.Dpi").ok().flatten());
        (dpi.unwrap_or(96.0) / 96.0).clamp(1.0, 4.0)
    }

    /// The monitors, the primary one first, then from left to right.
    pub fn screens(&self) -> Vec<Screen> {
        let mut rects: Vec<(Rect, f32, bool)> = Vec::new();
        if self.has_randr {
            if let Some(reply) = randr::get_monitors(&self.conn, self.root, true).ok().and_then(|c| c.reply().ok()) {
                for m in reply.monitors {
                    if m.width == 0 || m.height == 0 {
                        continue;
                    }
                    let dpi = if m.width_in_millimeters > 0 { (m.width as f32 / (m.width_in_millimeters as f32 / 25.4)).clamp(96.0, 288.0) } else { 96.0 };
                    rects.push((Rect::new(m.x as f32, m.y as f32, m.x as f32 + m.width as f32, m.y as f32 + m.height as f32), dpi, m.primary));
                }
            }
        }
        if rects.is_empty() {
            let s = &self.conn.setup().roots.iter().find(|r| r.root == self.root);
            let (w, h) = s.map_or((1920, 1080), |s| (s.width_in_pixels, s.height_in_pixels));
            rects.push((Rect::new(0.0, 0.0, w as f32, h as f32), 96.0, true));
        }
        rects.sort_by(|a, b| b.2.cmp(&a.2).then(a.0.l.total_cmp(&b.0.l)));
        // Without a primary output (Xvfb, some setups) the leftmost one serves as it.
        if !rects.iter().any(|r| r.2) {
            rects[0].2 = true;
        }
        let area = self.prop32(self.root, self.atoms.workarea, AtomEnum::CARDINAL, 4);
        let area = (area.len() >= 4).then(|| Rect::new(area[0] as f32, area[1] as f32, (area[0] + area[2]) as f32, (area[1] + area[3]) as f32));
        rects
            .into_iter()
            .map(|(rect, dpi, primary)| {
                // _NET_WORKAREA is one rectangle for the whole desktop; cut it down to this monitor.
                let work = area.map_or(rect, |a| { let w = Rect::new(rect.l.max(a.l), rect.t.max(a.t), rect.r.min(a.r), rect.b.min(a.b)); if w.r > w.l && w.b > w.t { w } else { rect } });
                Screen { rect, work, dpi, primary }
            })
            .collect()
    }

    /// The monitors with their work areas (panels excluded where the window manager says so).
    fn monitors(&self, size: f32, primary_only: bool) -> Vec<Monitor> {
        let mut screens = self.screens();
        if primary_only {
            screens.truncate(1);
        }
        screens.into_iter().map(|s| Monitor { rect: s.rect, work: s.work, scale: size * PX_PER_CM * s.dpi / 96.0 }).collect()
    }

    /// The window in front and what it asks for.
    pub fn front(&self) -> Front {
        let window = self.prop32(self.root, self.atoms.active_window, AtomEnum::WINDOW, 1).first().copied().unwrap_or(0);
        if window == 0 {
            return Front::default();
        }
        let fullscreen = self.prop32(window, self.atoms.wm_state, AtomEnum::ATOM, 16).contains(&self.atoms.state_fullscreen);
        let exclusive = fullscreen && self.prop32(window, self.atoms.bypass_compositor, AtomEnum::CARDINAL, 1).first() == Some(&1);
        let pid = self.prop32(window, self.atoms.pid, AtomEnum::CARDINAL, 1).first().copied();
        Front { window, fullscreen, exclusive, pid }
    }

    /// Whether any window that can be seen fills its monitor, in front or not.
    pub fn any_fullscreen(&self) -> bool {
        self.prop32(self.root, self.atoms.client_list_stacking, AtomEnum::WINDOW, 4096).into_iter().any(|w| {
            let state = self.prop32(w, self.atoms.wm_state, AtomEnum::ATOM, 16);
            state.contains(&self.atoms.state_fullscreen) && !state.contains(&self.atoms.state_hidden) && !self.own.contains(&w)
        })
    }

    fn is_walkable(&self, win: Window) -> bool {
        let types = self.prop32(win, self.atoms.window_type, AtomEnum::ATOM, 8);
        if types.iter().any(|&t| t == self.atoms.type_dock || t == self.atoms.type_desktop) {
            return false;
        }
        // No type at all means a normal window.
        types.is_empty() || types.iter().any(|&t| t == self.atoms.type_normal || t == self.atoms.type_dialog || t == self.atoms.type_utility)
    }

    /// Monitors and the windows she can walk on, topmost first.
    pub fn sense(&mut self, now: f64, size: f32, primary_only: bool) -> Desk {
        let monitors = self.monitors(size, primary_only);
        let list = self.prop32(self.root, self.atoms.client_list_stacking, AtomEnum::WINDOW, 4096);
        let active = self.prop32(self.root, self.atoms.active_window, AtomEnum::WINDOW, 1).first().copied().unwrap_or(0);
        let active_changed = active != self.last_active;
        self.last_active = active;
        let mut windows = Vec::new();
        let mut keep: HashMap<u64, (Rect, f64)> = HashMap::new();
        // The list runs from the bottom to the top.
        for &w in list.iter().rev() {
            if self.own.contains(&w) {
                continue;
            }
            let state = self.prop32(w, self.atoms.wm_state, AtomEnum::ATOM, 16);
            if state.contains(&self.atoms.state_hidden) {
                continue;
            }
            let is_fullscreen = state.contains(&self.atoms.state_fullscreen);
            if !self.is_walkable(w) {
                continue;
            }
            let Some(geo) = self.conn.get_geometry(w).ok().and_then(|c| c.reply().ok()) else { continue };
            let Some(pos) = self.conn.translate_coordinates(w, self.root, 0, 0).ok().and_then(|c| c.reply().ok()) else { continue };
            // [left, right, top, bottom] of the frame the window manager adds around the window.
            let ext = self.prop32(w, self.atoms.frame_extents, AtomEnum::CARDINAL, 4);
            let (el, er, et, eb) = if ext.len() >= 4 { (ext[0] as f32, ext[1] as f32, ext[2] as f32, ext[3] as f32) } else { (0.0, 0.0, 0.0, 0.0) };
            let rect = Rect::new(pos.dst_x as f32 - el, pos.dst_y as f32 - et, pos.dst_x as f32 + geo.width as f32 + er, pos.dst_y as f32 + geo.height as f32 + eb);
            if rect.r - rect.l < 120.0 || rect.b - rect.t < 60.0 || is_fullscreen {
                continue;
            }
            let id = u64::from(w);
            let since = match self.seen.get(&id) {
                Some(&(r, t)) if r == rect && !(active_changed && w == active) => t,
                Some(_) => now,
                None => now - if self.seen.is_empty() { 600.0 } else { 0.0 },
            };
            keep.insert(id, (rect, since));
            let dpi_scale = monitors.first().map_or(1.0, |m| m.scale / (size * PX_PER_CM));
            windows.push(DeskWindow { id, rect, foreground: w == active, caption: if et > 0.0 { et } else { 31.0 * dpi_scale }, still: (((now - since) / 5.0).floor() * 5.0) as f32 });
        }
        if keep.is_empty() {
            keep.insert(0, (Rect::new(0.0, 0.0, 0.0, 0.0), now));
        }
        self.seen = keep;
        Desk { monitors, windows }
    }

    // ---- the wallpaper's events -----------------------------------------------------------------

    /// Report monitor changes and changes of the window stack in [`X::events`].
    pub fn watch_desktop(&self) {
        let _ = self.conn.change_window_attributes(self.root, &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE));
        if self.has_randr {
            let _ = randr::select_input(&self.conn, self.root, randr::NotifyMask::SCREEN_CHANGE);
        }
        self.flush();
    }

    /// The events that have arrived (without waiting).
    pub fn events(&self) -> Events {
        let mut found = Events::default();
        loop {
            let event = match self.conn.poll_for_event() {
                Ok(Some(event)) => event,
                Ok(None) => break,
                Err(_) => {
                    found.lost = true;
                    break;
                }
            };
            match event {
                Event::Expose(e) if e.count == 0 => found.exposed.push(e.window),
                Event::RandrScreenChangeNotify(_) => found.monitors_changed = true,
                Event::PropertyNotify(e) if e.atom == self.atoms.client_list_stacking || e.atom == self.atoms.active_window => found.desktop_changed = true,
                _ => {}
            }
        }
        found
    }

    /// The connection, to sleep on.
    pub fn fd(&self) -> RawFd {
        self.conn.stream().as_raw_fd()
    }

    /// The monitors, the primary one first.
    pub fn monitor_rects(&self) -> Vec<Rect> {
        self.monitors(1.0, false).into_iter().map(|m| m.rect).collect()
    }

    /// Frames per second of the screen (60 when the server does not say).
    pub fn refresh_rate(&self) -> u32 {
        let rate = self.has_randr.then(|| randr::get_screen_info(&self.conn, self.root).ok()?.reply().ok().map(|r| u32::from(r.rate))).flatten();
        rate.filter(|&r| r >= 20).unwrap_or(60)
    }

    /// Close a window of the wallpaper (its GPU surface must be gone already).
    pub fn destroy_backdrop(&mut self, b: Backdrop) {
        if let Some(sh) = &b.shm {
            let _ = self.conn.shm_detach(sh.seg);
        }
        let _ = self.conn.free_gc(b.gc);
        let _ = self.conn.destroy_window(b.win);
        self.own.retain(|&w| w != b.win);
    }

    /// A background window over `rect`: type DESKTOP, below everything, on every workspace,
    /// click-through. Window managers that honour the desktop type keep it under the icons.
    pub fn backdrop(&mut self, rect: Rect) -> Res<Backdrop> {
        let win = self.conn.generate_id().map_err(err("generate_id"))?;
        let (w, h) = ((rect.r - rect.l).max(1.0) as u16, (rect.b - rect.t).max(1.0) as u16);
        let aux = CreateWindowAux::new().background_pixel(0).border_pixel(0).event_mask(EventMask::EXPOSURE);
        self.conn.create_window(0, win, self.root, rect.l as i16, rect.t as i16, w, h, 0, WindowClass::INPUT_OUTPUT, 0, &aux).map_err(err("create_window"))?;
        let gc = self.conn.generate_id().map_err(err("generate_id"))?;
        self.conn.create_gc(gc, win, &CreateGCAux::new()).map_err(err("create_gc"))?;
        let atom = |name: &str| self.conn.intern_atom(false, name.as_bytes()).ok().and_then(|c| c.reply().ok()).map_or(0, |r| r.atom);
        let _ = self.conn.change_property32(PropMode::REPLACE, win, self.atoms.window_type, AtomEnum::ATOM, &[self.atoms.type_desktop]);
        let mut state = vec![atom("_NET_WM_STATE_STICKY"), atom("_NET_WM_STATE_SKIP_TASKBAR"), atom("_NET_WM_STATE_SKIP_PAGER")];
        // On GNOME "below" lifts a desktop window one layer up, over the desktop icons.
        if !gnome() {
            state.push(atom("_NET_WM_STATE_BELOW"));
        }
        let _ = self.conn.change_property32(PropMode::REPLACE, win, self.atoms.wm_state, AtomEnum::ATOM, &state);
        let _ = self.conn.change_property8(PropMode::REPLACE, win, AtomEnum::WM_NAME, AtomEnum::STRING, b"Windmuehle");
        let _ = self.conn.change_property8(PropMode::REPLACE, win, AtomEnum::WM_CLASS, AtomEnum::STRING, b"windmill\0Windmill\0");
        if self.has_shape {
            let _ = self.conn.shape_rectangles(shape::SO::SET, shape::SK::INPUT, ClipOrdering::UNSORTED, win, 0, 0, &[]);
        }
        self.conn.map_window(win).map_err(err("map_window"))?;
        let _ = self.conn.configure_window(win, &ConfigureWindowAux::new().stack_mode(StackMode::BELOW));
        self.own(win);
        let depth = self.conn.setup().roots.iter().find(|r| r.root == self.root).map_or(24, |r| r.root_depth);
        let shm = self.shared(w as usize * h as usize * 4);
        if shm.is_none() {
            eprintln!("windmill: no MIT-SHM, sending pixels through the socket (slower)");
        }
        Ok(Backdrop { win, gc, w, h, depth, shm })
    }

    /// Keep the backdrop under GNOME's desktop icons: their extension moves its window to the
    /// very bottom, below ours, whenever a window opens or the desktop is clicked, and it does
    /// not tell anyone. Mutter ignores plain restack requests of programs without the focus, so
    /// this asks the way a taskbar does. Does nothing on other desktops, whose own desktop
    /// window would then hide ours.
    /// Take a window off the screen (the desktop shows the picture) or put it back, below.
    pub fn set_visible(&self, b: &Backdrop, on: bool) {
        if on {
            let _ = self.conn.map_window(b.win);
            let _ = self.conn.configure_window(b.win, &ConfigureWindowAux::new().stack_mode(StackMode::BELOW));
            self.keep_below(b);
        } else {
            let _ = self.conn.unmap_window(b.win);
        }
    }

    pub fn keep_below(&self, b: &Backdrop) {
        if self.needs_lowering() {
            // Source 2 (pager), no sibling, stack mode "below".
            let ev = ClientMessageEvent::new(32, b.win, self.atoms.restack, [2, 0, u32::from(StackMode::BELOW), 0, 0]);
            let _ = self.conn.send_event(false, self.root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, ev);
        }
    }

    /// Whether [`X::keep_below`] does anything on this desktop.
    pub fn needs_lowering(&self) -> bool {
        gnome()
    }

    /// A memory segment shared with the server, or None where that does not work.
    pub fn shared(&self, len: usize) -> Option<Shared> {
        use std::os::fd::FromRawFd;
        if !self.has_shm {
            return None;
        }
        let version = self.conn.shm_query_version().ok()?.reply().ok()?;
        if (version.major_version, version.minor_version) < (1, 2) {
            return None;
        }
        // SAFETY: plain system calls; the descriptor is owned by `fd` below, the mapping by `Shared`.
        unsafe {
            let fd = memfd_create(c"windmill".as_ptr(), 1);
            if fd < 0 {
                return None;
            }
            let fd = std::os::fd::OwnedFd::from_raw_fd(fd);
            use std::os::fd::AsRawFd;
            if ftruncate(fd.as_raw_fd(), len as i64) != 0 {
                return None;
            }
            // PROT_READ | PROT_WRITE, MAP_SHARED
            let ptr = mmap(std::ptr::null_mut(), len, 3, 1, fd.as_raw_fd(), 0);
            if ptr as isize == -1 {
                return None;
            }
            let shared = Shared { seg: self.conn.generate_id().ok()?, ptr: ptr as *mut u8, len };
            // The server gets its own copy of the descriptor; a refusal shows up in `check`.
            let seg = shared.seg;
            self.conn.shm_attach_fd(seg, fd, false).ok()?.check().ok()?;
            Some(shared)
        }
    }

    /// Wait until the server has handled everything sent so far (it reads our shared memory
    /// asynchronously: the next frame may only overwrite it after that).
    pub fn sync(&self) {
        let _ = self.conn.get_input_focus().ok().and_then(|c| c.reply().ok());
    }

    /// Show `frame` with `layer` (the vignette) over it. With shared memory the layer is merged
    /// straight into the segment, so the frame is not copied a second time.
    pub fn present_over(&self, b: &Backdrop, frame: &Frame, layer: &Frame) {
        if let Some(sh) = &b.shm {
            if frame.px.len() >= sh.len && layer.px.len() >= sh.len {
                // SAFETY: the mapping is `sh.len` bytes long and ours alone; the server reads it
                // only after the request below, and `sync` waits for that.
                let out = unsafe { std::slice::from_raw_parts_mut(sh.ptr, sh.len) };
                frame.over_into(layer, out);
                let _ = self.conn.shm_put_image(b.win, b.gc, b.w, b.h, 0, 0, b.w, b.h, 0, 0, b.depth, ImageFormat::Z_PIXMAP.into(), false, sh.seg, 0);
                return;
            }
        }
        let mut merged = Frame { w: frame.w, h: frame.h, px: frame.px.clone() };
        merged.over(layer);
        self.present(b, &merged.px);
    }

    /// Show a finished frame (BGRA, `w` x `h` as the backdrop) in a backdrop window.
    pub fn present(&self, b: &Backdrop, px: &[u8]) {
        if let Some(sh) = &b.shm {
            if px.len() >= sh.len {
                // SAFETY: the mapping is `sh.len` bytes long and ours; the server only reads it
                // after the request below, and `sync` waits for that.
                unsafe { std::ptr::copy_nonoverlapping(px.as_ptr(), sh.ptr, sh.len) };
                let _ = self.conn.shm_put_image(b.win, b.gc, b.w, b.h, 0, 0, b.w, b.h, 0, 0, b.depth, ImageFormat::Z_PIXMAP.into(), false, sh.seg, 0);
                return;
            }
        }
        let row = b.w as usize * 4;
        if px.len() < row * b.h as usize {
            return;
        }
        let strip = (120_000 / row).max(1);
        let mut y = 0usize;
        while y < b.h as usize {
            let n = strip.min(b.h as usize - y);
            let _ = self.conn.put_image(ImageFormat::Z_PIXMAP, b.win, b.gc, b.w, n as u16, 0, y as i16, 0, b.depth, &px[y * row..(y + n) * row]);
            y += n;
        }
    }

    pub fn flush(&self) {
        let _ = self.conn.flush();
    }
}

/// A window of the wallpaper on one monitor.
pub struct Backdrop {
    win: Window,
    gc: Gcontext,
    pub w: u16,
    pub h: u16,
    depth: u8,
    /// Shared memory with the X server (MIT-SHM), when it works: no pixels go through the socket.
    shm: Option<Shared>,
}

impl Backdrop {
    /// The X window, for the GPU to draw into.
    pub fn id(&self) -> u32 {
        self.win
    }
}

/// Memory the X server reads pictures from (MIT-SHM).
pub struct Shared {
    seg: shm::Seg,
    ptr: *mut u8,
    len: usize,
}

impl Shared {
    pub fn seg(&self) -> shm::Seg {
        self.seg
    }

    /// The memory. The server may still be reading what an earlier request put there: write
    /// only once a round trip has passed since.
    pub fn bytes(&mut self) -> &mut [u8] {
        // SAFETY: the mapping is `len` bytes long and lives as long as `self`.
        unsafe { std::slice::from_raw_parts_mut(self.ptr, self.len) }
    }

    /// Give the segment back to the server's side too.
    pub fn detach(&self, x: &X) {
        let _ = x.conn.shm_detach(self.seg);
    }
}

extern "C" {
    fn memfd_create(name: *const std::ffi::c_char, flags: std::ffi::c_uint) -> std::ffi::c_int;
    fn ftruncate(fd: std::ffi::c_int, len: i64) -> std::ffi::c_int;
    fn mmap(addr: *mut std::ffi::c_void, len: usize, prot: std::ffi::c_int, flags: std::ffi::c_int, fd: std::ffi::c_int, off: i64) -> *mut std::ffi::c_void;
    fn munmap(addr: *mut std::ffi::c_void, len: usize) -> std::ffi::c_int;
}

impl Drop for Shared {
    fn drop(&mut self) {
        // SAFETY: `ptr`/`len` are exactly what mmap returned and nothing uses them any more.
        unsafe { munmap(self.ptr as *mut std::ffi::c_void, self.len) };
    }
}

/// The pixels of a BGRA picture whose alpha is above `limit` (150 is the limit of `Cat::hit`;
/// a faded picture keeps her silhouette with a lower one), as rectangles: runs per row, equal
/// neighbouring rows merged.
pub fn solid_rects(px: &[u8], w: usize, h: usize, limit: u8) -> Vec<Rectangle> {
    let mut out: Vec<Rectangle> = Vec::new();
    let (mut previous, mut band) = (Vec::new(), 0);
    for (y, row) in px.chunks_exact(w.max(1) * 4).take(h).enumerate() {
        let mut runs: Vec<(usize, usize)> = Vec::new();
        for (x, p) in row.chunks_exact(4).enumerate() {
            if p[3] <= limit {
                continue;
            }
            match runs.last_mut() {
                Some(run) if run.1 == x => run.1 = x + 1,
                _ => runs.push((x, x + 1)),
            }
        }
        if runs == previous {
            out[band..].iter_mut().for_each(|r| r.height += 1);
        } else {
            band = out.len();
            out.extend(runs.iter().map(|&(a, b)| Rectangle { x: a as i16, y: y as i16, width: (b - a) as u16, height: 1 }));
            previous = runs;
        }
    }
    out
}

/// A private X server for tests; None (the test is skipped) where Xvfb is not installed.
#[cfg(test)]
pub struct TestServer(std::process::Child, pub String);

#[cfg(test)]
impl TestServer {
    pub fn start() -> Option<TestServer> {
        use std::io::BufRead as _;
        use std::process::{Command, Stdio};
        // Xvfb picks a free number and writes it to the given descriptor once it is ready.
        let mut child = Command::new("Xvfb")
            .args(["-displayfd", "1", "-screen", "0", "1280x800x24", "+extension", "RANDR", "-nolisten", "tcp", "-noreset"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let mut number = String::new();
        let out = child.stdout.take()?;
        let read = std::io::BufReader::new(out).read_line(&mut number);
        let server = TestServer(child, format!(":{}", number.trim()));
        (read.is_ok() && number.trim().parse::<u32>().is_ok()).then_some(server)
    }
}

#[cfg(test)]
impl Drop for TestServer {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_click_region_is_her_silhouette() {
        // 4 x 4: a bar over two equal rows, a gap, then two separate pixels; faint ones do not count.
        let alpha: [u8; 16] = [0, 255, 255, 0, 150, 200, 200, 100, 0, 0, 0, 0, 255, 0, 0, 255];
        let px: Vec<u8> = alpha.iter().flat_map(|&a| [0, 0, 0, a]).collect();
        let got: Vec<_> = solid_rects(&px, 4, 4, 150).iter().map(|r| (r.x, r.y, r.width, r.height)).collect();
        assert_eq!(got, [(1, 0, 2, 2), (0, 3, 1, 1), (3, 3, 1, 1)]);
        assert!(solid_rects(&[0; 64], 4, 4, 150).is_empty());
    }

    #[test]
    fn finds_windows_in_stacking_order_and_the_one_in_front() {
        let Some(server) = TestServer::start() else {
            eprintln!("Xvfb not available, skipped");
            return;
        };
        std::env::set_var("DISPLAY", &server.1);
        let mut x = (0..40)
            .find_map(|_| X::connect().ok().or_else(|| {
                std::thread::sleep(std::time::Duration::from_millis(50));
                None
            }))
            .expect("connect");
        assert!(x.has_argb());
        // Play window manager: two windows, and the stacking list on the root window.
        let (conn, num) = x11rb::connect(Some(&server.1)).unwrap();
        let root = conn.setup().roots[num].root;
        let mk = |x: i16, y: i16, w: u16, h: u16| {
            let id = conn.generate_id().unwrap();
            conn.create_window(0, id, root, x, y, w, h, 0, WindowClass::INPUT_OUTPUT, 0, &CreateWindowAux::new()).unwrap();
            conn.map_window(id).unwrap();
            id
        };
        let (bottom, top) = (mk(100, 200, 400, 300), mk(300, 150, 500, 400));
        let atom = |n: &str| conn.intern_atom(false, n.as_bytes()).unwrap().reply().unwrap().atom;
        conn.change_property32(PropMode::REPLACE, root, atom("_NET_CLIENT_LIST_STACKING"), AtomEnum::WINDOW, &[bottom, top]).unwrap();
        conn.change_property32(PropMode::REPLACE, root, atom("_NET_ACTIVE_WINDOW"), AtomEnum::WINDOW, &[top]).unwrap();
        conn.change_property32(PropMode::REPLACE, top, atom("_NET_FRAME_EXTENTS"), AtomEnum::CARDINAL, &[2, 2, 30, 2]).unwrap();
        conn.change_property32(PropMode::REPLACE, root, atom("_NET_WORKAREA"), AtomEnum::CARDINAL, &[0, 0, 1280, 760]).unwrap();
        // A round trip, not just a flush: `x` reads over its own connection, which the server may
        // serve before it has handled the requests above.
        conn.get_input_focus().unwrap().reply().unwrap();
        let desk = x.sense(1000.0, 1.0, false);
        assert_eq!(desk.monitors.len(), 1);
        let m = &desk.monitors[0];
        assert_eq!((m.rect.r, m.rect.b), (1280.0, 800.0));
        assert_eq!(m.work.b, 760.0, "the panel is outside the work area");
        assert_eq!(desk.windows.len(), 2);
        assert_eq!(desk.windows[0].id, u64::from(top), "topmost first");
        assert!(desk.windows[0].foreground && !desk.windows[1].foreground);
        let r = desk.windows[0].rect;
        assert_eq!((r.l, r.t, r.r, r.b), (298.0, 120.0, 802.0, 552.0), "frame extents are included");
        assert_eq!(desk.windows[0].caption, 30.0);
        // Our own windows never count, even when a window manager lists them.
        x.own(bottom);
        assert_eq!(x.sense(1001.0, 1.0, false).windows.len(), 1);

        // The window in front, and when it fills its monitor.
        assert_eq!(x.front(), Front { window: top, fullscreen: false, exclusive: false, pid: None });
        assert!(!x.any_fullscreen());
        conn.change_property32(PropMode::REPLACE, top, atom("_NET_WM_STATE"), AtomEnum::ATOM, &[atom("_NET_WM_STATE_FULLSCREEN")]).unwrap();
        conn.change_property32(PropMode::REPLACE, top, atom("_NET_WM_BYPASS_COMPOSITOR"), AtomEnum::CARDINAL, &[1]).unwrap();
        conn.change_property32(PropMode::REPLACE, top, atom("_NET_WM_PID"), AtomEnum::CARDINAL, &[4242]).unwrap();
        conn.get_input_focus().unwrap().reply().unwrap();
        assert_eq!(x.front(), Front { window: top, fullscreen: true, exclusive: true, pid: Some(4242) });
        assert!(x.any_fullscreen());
        let screens = x.screens();
        assert!(screens.len() == 1 && screens[0].primary && screens[0].dpi >= 96.0);

        // The pointer answers without failing.
        let (px, py, down) = x.pointer();
        assert!(px >= 0.0 && py >= 0.0 && !down);
        // A server that goes away is reported, so no loop keeps waking on the dead socket.
        assert!(!x.events().lost);
        drop(server);
        assert!(x.events().lost);
    }
}
