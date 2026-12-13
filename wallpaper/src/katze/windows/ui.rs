//! The layout of other programs, so that she can walk on a browser's tab strip or toolbar:
//! Chromium-based browsers and File Explorer, through UI Automation.
//!
//! **Read only, geometry only.** Per element this asks for four numbers and three flags, nothing
//! else: the bounding rectangle, the control type, and whether it is off screen, enabled or a
//! password box. Never a name, a value, a text, an address or a title is asked for, stored or
//! sent. Nothing is clicked, focused, scrolled or changed; the calls are only getters (the
//! slot numbers are in the order of `UIAutomationClient.h`).
//!
//! Left out on purpose: password boxes, disabled and off-screen elements, the page itself (the
//! walk does not go into documents, lists or trees), private windows, programs the person
//! excluded, and every program that is not on the short list below. If any step fails there are
//! simply no elements and she behaves as before.
//!
//! The work happens on a thread of its own that owns COM and the automation object and ends
//! after a minute without questions, so nothing stays around while the feature is idle.

use std::ffi::c_void;
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};

use windmill_cat::ui::{UiElement, UiRole};
use windmill_cat::world::Rect;

use super::ffi::*;
use crate::com::{check, guid, Com};
use crate::vcall;
use crate::win32::*;

/// This system can read elements.
pub const AVAILABLE: bool = true;

const CLSID_CUI_AUTOMATION: GUID = guid(0xFF48_DBA4, 0x60EF, 0x4201, [0xAA, 0x87, 0x54, 0x10, 0x3E, 0xEF, 0x59, 0x4E]);
const IID_IUI_AUTOMATION: GUID = guid(0x30CB_E57D, 0xD9D0, 0x452A, [0xAB, 0x13, 0x7A, 0xC5, 0xAC, 0x48, 0x25, 0xEE]);

const CLSCTX_INPROC_SERVER: u32 = 1;
const COINIT_MULTITHREADED: u32 = 0;

// Property ids (only the five that are cached).
const P_BOUNDING_RECTANGLE: i32 = 30001;
const P_CONTROL_TYPE: i32 = 30003;
const P_IS_ENABLED: i32 = 30010;
const P_IS_PASSWORD: i32 = 30019;
const P_IS_OFFSCREEN: i32 = 30022;

// Control types.
const CT_BUTTON: i32 = 50000;
const CT_COMBO_BOX: i32 = 50003;
const CT_EDIT: i32 = 50004;
const CT_MENU_BAR: i32 = 50010;
const CT_STATUS_BAR: i32 = 50017;
const CT_TAB: i32 = 50018;
const CT_TAB_ITEM: i32 = 50019;
const CT_TOOL_BAR: i32 = 50021;
const CT_GROUP: i32 = 50026;
const CT_SPLIT_BUTTON: i32 = 50031;
const CT_WINDOW: i32 = 50032;
const CT_PANE: i32 = 50033;
const CT_HEADER: i32 = 50034;
const CT_TITLE_BAR: i32 = 50037;
const CT_CUSTOM: i32 = 50025;

/// How deep and how far the walk goes, and how long it may take.
const MAX_DEPTH: u32 = 9;
const MAX_VISITED: u32 = 400;
const MOST_ELEMENTS: usize = 200;
const MAX_TIME: Duration = Duration::from_millis(400);
/// The worker ends after this long without a question.
const IDLE: Duration = Duration::from_secs(60);

/// The programs she may read: Chromium-based browsers and File Explorer.
const SUPPORTED: &[&str] = &["chrome", "msedge", "brave", "opera", "vivaldi", "chromium", "explorer"];

/// Is the battery saver on?
pub fn battery_saver() -> bool {
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s) != 0 && s.SystemStatusFlag & 1 != 0 }
}

/// The role an element gets, or none if it makes no ledge (a password box, a disabled or
/// off-screen element, a kind she does not use).
fn role(control_type: i32, offscreen: bool, enabled: bool, password: bool) -> Option<UiRole> {
    if password || offscreen || !enabled {
        return None;
    }
    Some(match control_type {
        CT_TAB => UiRole::TabStrip,
        CT_TAB_ITEM => UiRole::Tab,
        CT_TOOL_BAR | CT_MENU_BAR => UiRole::Toolbar,
        CT_BUTTON | CT_SPLIT_BUTTON => UiRole::Button,
        CT_EDIT | CT_COMBO_BOX => UiRole::Edit,
        CT_STATUS_BAR => UiRole::ControlBar,
        CT_HEADER | CT_TITLE_BAR => UiRole::Header,
        _ => return None,
    })
}

/// Does the walk go inside this kind of element? Not into the page, lists, trees or grids.
fn descends(control_type: i32) -> bool {
    matches!(control_type, CT_WINDOW | CT_PANE | CT_GROUP | CT_CUSTOM | CT_TOOL_BAR | CT_TAB | CT_MENU_BAR | CT_TITLE_BAR)
}

/// Does the title of a window say that it is a private one? (The title is only looked at here and
/// never kept.)
fn private_title(title: &str) -> bool {
    let t = title.to_lowercase();
    ["incognito", "inkognito", "inprivate", "private browsing", "private window", "privates fenster", "(private)", "(privat)"].iter().any(|m| t.contains(m))
}

fn private_window(hwnd: HWND) -> bool {
    let mut buf = [0u16; 256];
    let n = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    private_title(&from_wide(&buf[..n.clamp(0, 256) as usize]))
}

fn same_program(name: &str, list: &[String]) -> bool {
    let n = name.trim_end_matches(".exe").to_lowercase();
    list.iter().any(|e| e.trim().trim_end_matches(".exe").eq_ignore_ascii_case(&n))
}

/// UI Automation and what the walk needs of it; everything released on drop.
struct Automation {
    uia: Com,
    cache: Com,
    walker: Com,
}

impl Automation {
    /// # Safety
    /// COM must be initialised on this thread.
    unsafe fn new() -> Result<Automation, String> {
        let mut uia = Com::null();
        check(CoCreateInstance(&CLSID_CUI_AUTOMATION, std::ptr::null_mut(), CLSCTX_INPROC_SERVER, &IID_IUI_AUTOMATION, &mut uia.0), "UI Automation")?;
        // IUIAutomation::CreateCacheRequest (20), IUIAutomationCacheRequest::AddProperty (3).
        let mut cache = Com::null();
        check(vcall!(uia, 20, fn(*mut *mut c_void) -> i32, &mut cache.0), "CreateCacheRequest")?;
        for p in [P_BOUNDING_RECTANGLE, P_CONTROL_TYPE, P_IS_ENABLED, P_IS_PASSWORD, P_IS_OFFSCREEN] {
            check(vcall!(cache, 3, fn(i32) -> i32, p), "AddProperty")?;
        }
        // IUIAutomation::get_ControlViewWalker (14).
        let mut walker = Com::null();
        check(vcall!(uia, 14, fn(*mut *mut c_void) -> i32, &mut walker.0), "ControlViewWalker")?;
        if cache.is_null() || walker.is_null() {
            return Err("UI Automation unvollständig".into());
        }
        Ok(Automation { uia, cache, walker })
    }
}

struct Walk<'a> {
    a: &'a Automation,
    out: Vec<UiElement>,
    visited: u32,
    started: Instant,
}

impl Walk<'_> {
    fn full(&self) -> bool {
        self.visited >= MAX_VISITED || self.out.len() >= MOST_ELEMENTS || self.started.elapsed() > MAX_TIME
    }

    /// Look at one element (its cached numbers and flags), then at its children.
    ///
    /// # Safety
    /// `el` must be a live element that was fetched with the cache request.
    unsafe fn visit(&mut self, el: &Com, depth: u32) {
        self.visited += 1;
        let (mut ct, mut off, mut enabled, mut password) = (0i32, 0i32, 0i32, 0i32);
        let mut r = RECT::default();
        // IUIAutomationElement::get_CachedControlType (53), IsEnabled (60), IsPassword (67),
        // IsOffscreen (70), BoundingRectangle (75).
        let ok = vcall!(el, 53, fn(*mut i32) -> i32, &mut ct) >= 0
            && vcall!(el, 60, fn(*mut i32) -> i32, &mut enabled) >= 0
            && vcall!(el, 67, fn(*mut i32) -> i32, &mut password) >= 0
            && vcall!(el, 70, fn(*mut i32) -> i32, &mut off) >= 0
            && vcall!(el, 75, fn(*mut RECT) -> i32, &mut r) >= 0;
        if !ok || password != 0 || off != 0 {
            // Nothing is read below a password box or an element that cannot be seen.
            return;
        }
        if let Some(role) = role(ct, off != 0, enabled != 0, password != 0) {
            if r.width() > 0 && r.height() > 0 {
                self.out.push(UiElement { rect: Rect::new(r.left as f32, r.top as f32, r.right as f32, r.bottom as f32), role });
            }
        }
        if depth >= MAX_DEPTH || !descends(ct) {
            return;
        }
        // IUIAutomationTreeWalker::GetFirstChildElementBuildCache (10) and
        // GetNextSiblingElementBuildCache (12).
        let mut child = Com::null();
        if vcall!(self.a.walker, 10, fn(*mut c_void, *mut c_void, *mut *mut c_void) -> i32, el.0, self.a.cache.0, &mut child.0) < 0 {
            return;
        }
        while !child.is_null() && !self.full() {
            self.visit(&child, depth + 1);
            let mut next = Com::null();
            if vcall!(self.a.walker, 12, fn(*mut c_void, *mut c_void, *mut *mut c_void) -> i32, child.0, self.a.cache.0, &mut next.0) < 0 {
                break;
            }
            child = next;
        }
    }
}

/// The elements of one window, empty if it is not one she may read.
///
/// # Safety
/// COM must be initialised on this thread.
unsafe fn read_window(a: &Automation, hwnd: HWND) -> Vec<UiElement> {
    // IUIAutomation::ElementFromHandleBuildCache (10).
    let mut root = Com::null();
    if vcall!(a.uia, 10, fn(*mut c_void, *mut c_void, *mut *mut c_void) -> i32, hwnd as *mut c_void, a.cache.0, &mut root.0) < 0 || root.is_null() {
        return Vec::new();
    }
    let mut w = Walk { a, out: Vec::new(), visited: 0, started: Instant::now() };
    w.visit(&root, 0);
    w.out
}

/// May she read this window at all? Only the program's name and the title's look are checked.
fn allowed(hwnd: HWND, excluded: &[String]) -> bool {
    let Some(name) = super::desk::program_name(hwnd) else { return false };
    let lower = name.to_lowercase();
    SUPPORTED.contains(&lower.as_str()) && !same_program(&lower, excluded) && !private_window(hwnd)
}

struct Ask {
    window: u64,
    excluded: Vec<String>,
}

/// A window's elements, and the microseconds the read took.
type Answer = (u64, Vec<UiElement>, u32);

/// Questions to the worker and its answers. One at a time: nothing is asked while an answer is
/// still on its way.
pub struct Reader {
    tx: Option<Sender<Ask>>,
    rx: Option<Receiver<Answer>>,
    busy: bool,
}

impl Reader {
    pub fn new() -> Reader {
        Reader { tx: None, rx: None, busy: false }
    }

    /// Is an answer still on its way?
    pub fn busy(&self) -> bool {
        self.busy
    }

    /// Ask for the elements of a window. False if the worker is still busy or cannot start.
    pub fn ask(&mut self, window: u64, excluded: &[String]) -> bool {
        if self.busy {
            return false;
        }
        let ask = Ask { window, excluded: excluded.to_vec() };
        for _ in 0..2 {
            if self.tx.is_none() {
                let (tx, ask_rx) = channel::<Ask>();
                let (answer_tx, rx) = channel::<Answer>();
                if std::thread::Builder::new().name("elements".into()).spawn(move || work(ask_rx, answer_tx)).is_err() {
                    return false;
                }
                self.tx = Some(tx);
                self.rx = Some(rx);
            }
            // The worker ended after a quiet minute: start a new one.
            let sent = self.tx.as_ref().map(|t| t.send(Ask { window: ask.window, excluded: ask.excluded.clone() }).is_ok()).unwrap_or(false);
            if sent {
                self.busy = true;
                return true;
            }
            self.tx = None;
            self.rx = None;
        }
        false
    }

    /// The answer, if it has come: the window, its elements and the microseconds the read took.
    pub fn answer(&mut self) -> Option<Answer> {
        match self.rx.as_ref()?.try_recv() {
            Ok(a) => {
                self.busy = false;
                Some(a)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.busy = false;
                self.tx = None;
                self.rx = None;
                None
            }
        }
    }
}

impl Default for Reader {
    fn default() -> Self {
        Reader::new()
    }
}

/// The worker: owns COM and the automation object, answers until it has been quiet for a minute.
fn work(asks: Receiver<Ask>, answers: Sender<Answer>) {
    per_monitor_dpi();
    unsafe {
        if CoInitializeEx(std::ptr::null_mut(), COINIT_MULTITHREADED) < 0 {
            return;
        }
        {
            let mut auto: Option<Automation> = None;
            while let Ok(ask) = asks.recv_timeout(IDLE) {
                let started = Instant::now();
                let hwnd = ask.window as HWND;
                let mut found = Vec::new();
                if allowed(hwnd, &ask.excluded) {
                    if auto.is_none() {
                        auto = Automation::new().ok();
                    }
                    if let Some(a) = &auto {
                        found = read_window(a, hwnd);
                    }
                }
                if answers.send((ask.window, found, started.elapsed().as_micros().min(u32::MAX as u128) as u32)).is_err() {
                    break;
                }
            }
            // The interfaces are released here, before COM is closed.
            drop(auto);
        }
        CoUninitialize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_wanted_kinds_become_elements() {
        assert_eq!(role(CT_TAB_ITEM, false, true, false), Some(UiRole::Tab));
        assert_eq!(role(CT_TAB, false, true, false), Some(UiRole::TabStrip));
        assert_eq!(role(CT_TOOL_BAR, false, true, false), Some(UiRole::Toolbar));
        assert_eq!(role(CT_EDIT, false, true, false), Some(UiRole::Edit));
        // Password boxes, off-screen and disabled elements and other kinds never.
        assert_eq!(role(CT_EDIT, false, true, true), None);
        assert_eq!(role(CT_BUTTON, true, true, false), None);
        assert_eq!(role(CT_BUTTON, false, false, false), None);
        assert_eq!(role(50030, false, true, false), None, "documents are not walked");
        assert!(!descends(50030) && !descends(CT_EDIT) && descends(CT_TOOL_BAR));
    }

    #[test]
    fn private_windows_and_excluded_programs_are_recognised() {
        assert!(private_title("New Tab - Google Chrome (Incognito)"));
        assert!(private_title("Neuer Tab - Inkognito - Google Chrome"));
        assert!(private_title("Start - [InPrivate] - Microsoft Edge"));
        assert!(!private_title("Notes - Google Chrome"));
        assert!(same_program("Chrome", &["chrome.exe".to_string()]));
        assert!(same_program("msedge", &[" MSEdge ".to_string()]));
        assert!(!same_program("brave", &["chrome".to_string()]));
    }

    /// Reads the foreground window, if it is one she may read, and prints only counts and roles.
    /// By hand: `cargo test reads_the_foreground_window -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs a desktop with a browser or File Explorer in front"]
    fn reads_the_foreground_window() {
        per_monitor_dpi();
        unsafe {
            assert!(CoInitializeEx(std::ptr::null_mut(), COINIT_MULTITHREADED) >= 0);
            {
                let a = Automation::new().expect("UI Automation");
                let hwnd = GetForegroundWindow();
                let supported = allowed(hwnd, &[]);
                println!("foreground window is a supported program: {supported}");
                // The program check is skipped here so that any window can be measured.
                let mut times = Vec::new();
                let mut found = Vec::new();
                for _ in 0..5 {
                    let t = Instant::now();
                    found = read_window(&a, hwnd);
                    times.push(t.elapsed().as_micros());
                }
                let mut roles = std::collections::BTreeMap::new();
                for e in &found {
                    *roles.entry(format!("{:?}", e.role)).or_insert(0) += 1;
                }
                println!("{} elements {roles:?}; read times in microseconds: {times:?}", found.len());
            }
            CoUninitialize();
        }
    }
}
