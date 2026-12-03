//! Light and dark look, shared by the wallpaper process (settings window, tray menu) and the
//! cat's process (tray menu, chat window, thought bubble).
//!
//! The rules:
//! - The setting `design` in `wallpaper.ini` is `system` (default: follow Windows), `hell` or
//!   `dunkel`. Both processes read the same file.
//! - Windows' own choice is `AppsUseLightTheme` under
//!   `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize`. It is read again when
//!   Windows broadcasts `WM_SETTINGCHANGE` with "ImmersiveColorSet" (see [`is_theme_message`]).
//! - High contrast always wins: then nothing is themed and the system colours stay.
//! - Light is exactly the look the program always had (system colours, nothing is touched).
//!   Only dark changes anything, and only dark has a palette.
//!
//! The first half of this file has no Windows code and is tested everywhere. The second half
//! (`cfg(windows)`) applies the look: title bar, popup menus, controls and colours for the
//! `WM_CTLCOLOR…` messages. Every API that older Windows versions lack is looked up at run
//! time and does nothing when it is missing.
//!
//! For the later UI rework (#12): a custom-drawn window asks [`dark()`], takes its colours from
//! [`DARK`] (or the system colours in light/high contrast) and calls [`refresh`] on
//! `WM_SETTINGCHANGE`, [`set_choice`] when the setting changes. Nothing else is needed to
//! follow the theme switch.

/// The user's choice (`design` in `wallpaper.ini`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Choice {
    /// Follow the Windows setting (the default).
    #[default]
    System,
    Light,
    Dark,
}

impl Choice {
    /// The value in the settings file.
    pub fn key(self) -> &'static str {
        match self {
            Choice::System => "system",
            Choice::Light => "hell",
            Choice::Dark => "dunkel",
        }
    }

    /// Accepts the German and English words; anything else follows Windows.
    pub fn parse(v: &str) -> Choice {
        match v.trim().to_ascii_lowercase().as_str() {
            "hell" | "light" => Choice::Light,
            "dunkel" | "dark" => Choice::Dark,
            _ => Choice::System,
        }
    }

    /// Position in the menus and drop-down boxes: system, light, dark.
    pub fn index(self) -> usize {
        self as usize
    }

    pub fn from_index(i: usize) -> Choice {
        [Choice::System, Choice::Light, Choice::Dark][i.min(2)]
    }
}

/// How things look in the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// The classic system colours (also high contrast).
    Light,
    Dark,
}

/// The look for `choice`, given what Windows says. High contrast wins over everything.
pub fn resolve(choice: Choice, system_dark: bool, high_contrast: bool) -> Look {
    if high_contrast {
        return Look::Light;
    }
    match choice {
        Choice::System if system_dark => Look::Dark,
        Choice::Dark => Look::Dark,
        _ => Look::Light,
    }
}

/// Colours as `[r, g, b]`.
pub type Rgb = [u8; 3];

/// The dark palette (the light look uses the system colours).
pub struct Palette {
    /// Window and dialog background.
    pub window: Rgb,
    /// Edit boxes, lists and the conversation: a little lighter than the window.
    pub surface: Rgb,
    pub text: Rgb,
    /// Hints and notes.
    pub dim: Rgb,
    /// "Running" in the status line.
    pub ok: Rgb,
    pub border: Rgb,
    /// The selected tab's underline.
    pub accent: Rgb,
    /// The cat's thought bubble.
    pub bubble_fill: Rgb,
    pub bubble_ink: Rgb,
    pub bubble_rim: Rgb,
}

pub const DARK: Palette = Palette {
    window: [32, 32, 32],
    surface: [43, 43, 43],
    text: [240, 240, 240],
    dim: [160, 160, 160],
    ok: [108, 203, 122],
    border: [70, 70, 70],
    accent: [96, 165, 250],
    bubble_fill: [46, 46, 52],
    bubble_ink: [236, 236, 240],
    bubble_rim: [116, 116, 126],
};

/// `0x00BBGGRR`, what GDI wants.
pub fn colorref(c: Rgb) -> u32 {
    c[0] as u32 | (c[1] as u32) << 8 | (c[2] as u32) << 16
}

/// Whether the wide string a `WM_SETTINGCHANGE` carries in `lParam` says "ImmersiveColorSet".
pub fn is_theme_message(setting: &[u16]) -> bool {
    String::from_utf16_lossy(setting) == "ImmersiveColorSet"
}

#[cfg(windows)]
pub use sys::*;

#[cfg(windows)]
mod sys {
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU8, Ordering};
    use std::sync::OnceLock;

    use super::{colorref, resolve, Choice, Look, DARK};
    use crate::win32::*;

    static CHOICE: AtomicU8 = AtomicU8::new(0);
    static DARK_NOW: AtomicBool = AtomicBool::new(false);
    static HIGH_CONTRAST: AtomicBool = AtomicBool::new(false);
    /// Dark was shown at some point: only then does going back to light have to undo anything.
    static WAS_DARK: AtomicBool = AtomicBool::new(false);

    /// Windows' own choice for apps (`AppsUseLightTheme` = 0 means dark).
    fn system_dark() -> bool {
        unsafe {
            let mut key: HKEY = 0;
            let path = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
            if RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, KEY_READ, &mut key) != 0 {
                return false;
            }
            let (mut kind, mut value, mut len) = (0u32, 1u32, 4u32);
            let r = RegQueryValueExW(key, wide("AppsUseLightTheme").as_ptr(), std::ptr::null_mut(), &mut kind, &mut value as *mut u32 as *mut u8, &mut len);
            RegCloseKey(key);
            r == 0 && kind == REG_DWORD && value == 0
        }
    }

    fn high_contrast_on() -> bool {
        unsafe {
            let mut hc = HIGHCONTRASTW { cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32, dwFlags: 0, lpszDefaultScheme: std::ptr::null_mut() };
            SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.cbSize, &mut hc as *mut HIGHCONTRASTW as *mut c_void, 0) != 0 && hc.dwFlags & HCF_HIGHCONTRASTON != 0
        }
    }

    /// The user's choice as last set (not what it resolves to).
    pub fn choice() -> Choice {
        Choice::from_index(CHOICE.load(Ordering::Relaxed) as usize)
    }

    /// Read Windows' state again and work out the look. Returns whether it changed.
    fn recompute() -> bool {
        let hc = high_contrast_on();
        let look = resolve(choice(), system_dark(), hc);
        let dark = look == Look::Dark;
        HIGH_CONTRAST.store(hc, Ordering::Relaxed);
        let changed = DARK_NOW.swap(dark, Ordering::Relaxed) != dark;
        if dark {
            WAS_DARK.store(true, Ordering::Relaxed);
        }
        apply_app_mode();
        changed
    }

    /// Call once at the start of a process, before windows and menus exist.
    pub fn init(choice: Choice) {
        CHOICE.store(choice.index() as u8, Ordering::Relaxed);
        recompute();
    }

    /// The setting changed. Returns whether the look changed with it.
    pub fn set_choice(choice: Choice) -> bool {
        CHOICE.store(choice.index() as u8, Ordering::Relaxed);
        recompute()
    }

    /// Windows' theme or colours changed (`WM_SETTINGCHANGE`, `WM_THEMECHANGED`). Returns
    /// whether the look changed with it.
    pub fn refresh() -> bool {
        recompute()
    }

    /// Whether to draw dark right now.
    pub fn dark() -> bool {
        DARK_NOW.load(Ordering::Relaxed)
    }

    pub fn high_contrast() -> bool {
        HIGH_CONTRAST.load(Ordering::Relaxed)
    }

    /// Whether a `WM_SETTINGCHANGE` is about the theme: "ImmersiveColorSet" (light/dark was
    /// switched) or high contrast going on or off (`SPI_SETHIGHCONTRAST`). Other setting
    /// changes are many and none of our business.
    pub unsafe fn is_theme_change(wp: WPARAM, lp: LPARAM) -> bool {
        if wp == SPI_SETHIGHCONTRAST as usize {
            return true;
        }
        if lp == 0 {
            return false;
        }
        let p = lp as *const u16;
        let mut n = 0;
        while n < 64 && *p.add(n) != 0 {
            n += 1;
        }
        super::is_theme_message(std::slice::from_raw_parts(p, n))
    }

    // ---- APIs that only some Windows versions have ------------------------------------------

    unsafe fn lookup(dll: &str, name: *const u8) -> *const c_void {
        let lib = LoadLibraryW(wide(dll).as_ptr());
        if lib == 0 {
            return std::ptr::null();
        }
        GetProcAddress(lib, name)
    }

    /// The Windows 10/11 build number (0 if unknown).
    fn build() -> u32 {
        static BUILD: OnceLock<u32> = OnceLock::new();
        *BUILD.get_or_init(|| unsafe {
            let f = lookup("ntdll.dll", c"RtlGetVersion".as_ptr().cast());
            if f.is_null() {
                return 0;
            }
            let f = std::mem::transmute::<*const c_void, unsafe extern "system" fn(*mut OSVERSIONINFOW) -> i32>(f);
            let mut v: OSVERSIONINFOW = std::mem::zeroed();
            v.dwOSVersionInfoSize = std::mem::size_of::<OSVERSIONINFOW>() as u32;
            if f(&mut v) == 0 {
                v.dwBuildNumber
            } else {
                0
            }
        })
    }

    /// Dark popup menus: `SetPreferredAppMode` is exported by uxtheme only by ordinal (135),
    /// and exists from Windows 10 1903 (build 18362). On older systems nothing happens.
    fn apply_app_mode() {
        if build() < 18362 {
            return;
        }
        // 0 default (light), 1 allow dark (follow Windows), 2 force dark.
        let mode = if high_contrast() {
            0
        } else {
            match choice() {
                Choice::System => 1,
                Choice::Light => 0,
                Choice::Dark => 2,
            }
        };
        unsafe {
            let set = lookup("uxtheme.dll", 135usize as *const u8);
            if set.is_null() {
                return;
            }
            let set = std::mem::transmute::<*const c_void, unsafe extern "system" fn(i32) -> i32>(set);
            set(mode);
            let flush = lookup("uxtheme.dll", 136usize as *const u8);
            if !flush.is_null() {
                std::mem::transmute::<*const c_void, unsafe extern "system" fn()>(flush)();
            }
        }
    }

    /// Dark or light title bar (`DWMWA_USE_IMMERSIVE_DARK_MODE`; 19 on early Windows 10).
    /// Light is only set when dark was shown before.
    pub fn title_bar(hwnd: HWND) {
        let dark = dark();
        if !dark && !WAS_DARK.load(Ordering::Relaxed) {
            return;
        }
        unsafe {
            let f = lookup("dwmapi.dll", c"DwmSetWindowAttribute".as_ptr().cast());
            if f.is_null() {
                return;
            }
            let f = std::mem::transmute::<*const c_void, unsafe extern "system" fn(HWND, u32, *const c_void, u32) -> i32>(f);
            let v: i32 = dark as i32;
            if f(hwnd, 20, &v as *const i32 as *const c_void, 4) != 0 {
                f(hwnd, 19, &v as *const i32 as *const c_void, 4);
            }
        }
    }

    fn set_window_theme(hwnd: HWND, app: Option<&str>, ids: Option<&str>) {
        unsafe {
            let f = lookup("uxtheme.dll", c"SetWindowTheme".as_ptr().cast());
            if f.is_null() {
                return;
            }
            let f = std::mem::transmute::<*const c_void, unsafe extern "system" fn(HWND, *const u16, *const u16) -> i32>(f);
            let (a, i) = (app.map(wide), ids.map(wide));
            f(hwnd, a.as_ref().map_or(std::ptr::null(), |v| v.as_ptr()), i.as_ref().map_or(std::ptr::null(), |v| v.as_ptr()));
        }
    }

    // ---- colours and brushes ----------------------------------------------------------------

    /// Brushes for the dark colours: window, surface. They live as long as the process.
    fn brushes() -> &'static [AtomicIsize; 2] {
        static B: [AtomicIsize; 2] = [AtomicIsize::new(0), AtomicIsize::new(0)];
        for (b, c) in B.iter().zip([DARK.window, DARK.surface]) {
            if b.load(Ordering::Relaxed) == 0 {
                b.store(unsafe { CreateSolidBrush(colorref(c)) }, Ordering::Relaxed);
            }
        }
        &B
    }

    pub fn window_brush() -> HBRUSH {
        brushes()[0].load(Ordering::Relaxed)
    }

    pub fn surface_brush() -> HBRUSH {
        brushes()[1].load(Ordering::Relaxed)
    }

    /// For `WM_CTLCOLOR…` in dark: sets the text and background colour of `hdc` and returns the
    /// brush to answer with. `kind` is the message; `dim` asks for the hint colour,
    /// `ok` for the "running" colour. In light it returns `None`: then do what you always did.
    pub fn ctl_color(msg: u32, hdc: HDC, dim: bool, ok: bool) -> Option<LRESULT> {
        if !dark() {
            return None;
        }
        unsafe {
            let surface = msg == WM_CTLCOLOREDIT || msg == WM_CTLCOLORLISTBOX;
            let text = if ok {
                DARK.ok
            } else if dim {
                DARK.dim
            } else {
                DARK.text
            };
            SetTextColor(hdc, colorref(text));
            SetBkColor(hdc, colorref(if surface { DARK.surface } else { DARK.window }));
            Some(if surface { surface_brush() } else { window_brush() })
        }
    }

    /// For `WM_ERASEBKGND` of a top-level window in dark: paints the background.
    pub fn erase_background(hwnd: HWND, hdc: HDC) -> bool {
        if !dark() {
            return false;
        }
        unsafe {
            let mut rc = RECT::default();
            GetClientRect(hwnd, &mut rc);
            FillRect(hdc, &rc, window_brush());
        }
        true
    }

    // ---- controls ---------------------------------------------------------------------------

    fn class_of(hwnd: HWND) -> String {
        let mut buf = [0u16; 64];
        let n = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) }.max(0) as usize;
        from_wide(&buf[..n])
    }

    /// Check boxes and radio buttons (not the push-like ones).
    fn is_check(hwnd: HWND) -> bool {
        let style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) } as u32;
        let kind = style & 0xF;
        style & BS_PUSHLIKE == 0 && matches!(kind, 2..=6 | 9)
    }

    unsafe extern "system" fn style_child(hwnd: HWND, _lp: LPARAM) -> BOOL {
        style_control(hwnd);
        1
    }

    /// Give one control the current look. In light, only undoes what dark did.
    pub fn style_control(hwnd: HWND) {
        let dark = dark();
        if !dark && !WAS_DARK.load(Ordering::Relaxed) {
            return;
        }
        match class_of(hwnd).as_str() {
            "Button" => {
                if is_check(hwnd) {
                    // The classic look takes its text colour from WM_CTLCOLORSTATIC/BTN; the
                    // themed one ignores it.
                    set_window_theme(hwnd, if dark { Some("") } else { None }, if dark { Some("") } else { None });
                } else {
                    set_window_theme(hwnd, if dark { Some("DarkMode_Explorer") } else { None }, None);
                }
            }
            "ComboBox" | "Edit" => set_window_theme(hwnd, if dark { Some("DarkMode_CFD") } else { None }, None),
            "SysListView32" => unsafe {
                set_window_theme(hwnd, if dark { Some("DarkMode_Explorer") } else { None }, None);
                let (bk, text) = if dark { (colorref(DARK.surface), colorref(DARK.text)) } else { (GetSysColor(COLOR_WINDOW), GetSysColor(COLOR_WINDOWTEXT)) };
                SendMessageW(hwnd, LVM_SETBKCOLOR, 0, bk as LPARAM);
                SendMessageW(hwnd, LVM_SETTEXTCOLOR, 0, text as LPARAM);
                SendMessageW(hwnd, LVM_SETTEXTBKCOLOR, 0, CLR_NONE as LPARAM);
            },
            _ => {}
        }
    }

    /// Give a whole window the current look: title bar, every control, then repaint.
    pub fn style_tree(hwnd: HWND) {
        title_bar(hwnd);
        unsafe {
            EnumChildWindows(hwnd, style_child, 0);
            RedrawWindow(hwnd, std::ptr::null(), 0, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN);
        }
    }

    // ---- the tab control --------------------------------------------------------------------
    //
    // The system's tab control has no dark look, so in dark it is painted here (its pages are
    // ordinary controls on the window, only the tab strip and the area behind them are the
    // tab control's).

    static TAB_PROC: AtomicIsize = AtomicIsize::new(0);

    /// Let the tab control paint itself dark when the look is dark. Call once per control.
    pub fn subclass_tab(tab: HWND) {
        unsafe {
            let old = SetWindowLongPtrW(tab, GWLP_WNDPROC, tab_proc as *const () as isize);
            TAB_PROC.store(old, Ordering::Relaxed);
        }
    }

    unsafe extern "system" fn tab_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if dark() {
            match msg {
                WM_ERASEBKGND => return 1,
                WM_PAINT => {
                    paint_tab(hwnd);
                    return 0;
                }
                _ => {}
            }
        }
        CallWindowProcW(TAB_PROC.load(Ordering::Relaxed), hwnd, msg, wp, lp)
    }

    unsafe fn paint_tab(hwnd: HWND) {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let hdc = BeginPaint(hwnd, &mut ps);
        let mut client = RECT::default();
        GetClientRect(hwnd, &mut client);
        FillRect(hdc, &client, window_brush());
        let font = SendMessageW(hwnd, WM_GETFONT, 0, 0);
        let old_font = if font != 0 { SelectObject(hdc, font) } else { 0 };
        SetBkMode(hdc, TRANSPARENT);
        let count = SendMessageW(hwnd, TCM_GETITEMCOUNT, 0, 0).max(0) as usize;
        let selected = SendMessageW(hwnd, TCM_GETCURSEL, 0, 0);
        let line = CreateSolidBrush(colorref(DARK.border));
        let accent = CreateSolidBrush(colorref(DARK.accent));
        let mut strip_bottom = 0;
        for i in 0..count {
            let mut rc = RECT::default();
            if SendMessageW(hwnd, TCM_GETITEMRECT, i, &mut rc as *mut RECT as LPARAM) == 0 {
                continue;
            }
            strip_bottom = strip_bottom.max(rc.bottom);
            let mut text = [0u16; 64];
            let mut item: TCITEMW = std::mem::zeroed();
            item.mask = TCIF_TEXT;
            item.pszText = text.as_mut_ptr();
            item.cchTextMax = text.len() as i32;
            SendMessageW(hwnd, TCM_GETITEMW, i, &mut item as *mut TCITEMW as LPARAM);
            let on = i as isize == selected;
            SetTextColor(hdc, colorref(if on { DARK.text } else { DARK.dim }));
            let mut label = rc;
            DrawTextW(hdc, text.as_ptr(), -1, &mut label, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
            if on {
                let bar = RECT { left: rc.left + 4, top: rc.bottom - 3, right: rc.right - 4, bottom: rc.bottom };
                FillRect(hdc, &bar, accent);
            }
        }
        if strip_bottom > 0 {
            let rule = RECT { left: client.left, top: strip_bottom, right: client.right, bottom: strip_bottom + 1 };
            FillRect(hdc, &rule, line);
        }
        DeleteObject(line);
        DeleteObject(accent);
        if old_font != 0 {
            SelectObject(hdc, old_font);
        }
        EndPaint(hwnd, &ps);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choice_words() {
        for c in [Choice::System, Choice::Light, Choice::Dark] {
            assert_eq!(Choice::parse(c.key()), c);
            assert_eq!(Choice::from_index(c.index()), c);
        }
        assert_eq!(Choice::parse(" Dark "), Choice::Dark);
        assert_eq!(Choice::parse("LIGHT"), Choice::Light);
        assert_eq!(Choice::parse("whatever"), Choice::System);
        assert_eq!(Choice::parse(""), Choice::System);
        assert_eq!(Choice::from_index(99), Choice::Dark);
    }

    #[test]
    fn default_follows_windows() {
        assert_eq!(Choice::default(), Choice::System);
        assert_eq!(resolve(Choice::System, true, false), Look::Dark);
        assert_eq!(resolve(Choice::System, false, false), Look::Light);
    }

    #[test]
    fn manual_choice_ignores_windows() {
        for system_dark in [false, true] {
            assert_eq!(resolve(Choice::Light, system_dark, false), Look::Light);
            assert_eq!(resolve(Choice::Dark, system_dark, false), Look::Dark);
        }
    }

    #[test]
    fn high_contrast_always_wins() {
        for choice in [Choice::System, Choice::Light, Choice::Dark] {
            for system_dark in [false, true] {
                assert_eq!(resolve(choice, system_dark, true), Look::Light);
            }
        }
    }

    #[test]
    fn colorref_is_bgr() {
        assert_eq!(colorref([0x11, 0x22, 0x33]), 0x0033_2211);
    }

    #[test]
    fn dark_palette_is_readable() {
        // Text on the window and on the surface must contrast clearly.
        let lum = |c: Rgb| 0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32;
        for bg in [DARK.window, DARK.surface, DARK.bubble_fill] {
            assert!(lum(DARK.text) - lum(bg) > 120.0 || lum(DARK.bubble_ink) - lum(bg) > 120.0);
        }
        assert!(lum(DARK.dim) - lum(DARK.window) > 80.0);
        assert!(lum(DARK.ok) - lum(DARK.window) > 80.0);
    }

    #[test]
    fn theme_message_name() {
        let w: Vec<u16> = "ImmersiveColorSet".encode_utf16().collect();
        assert!(is_theme_message(&w));
        let other: Vec<u16> = "Environment".encode_utf16().collect();
        assert!(!is_theme_message(&other));
        assert!(!is_theme_message(&[]));
    }
}
