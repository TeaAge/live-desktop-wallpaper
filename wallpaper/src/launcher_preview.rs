//! A temporary, silent scene rendered into a window owned by the launcher.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::time::Instant;
use crate::gpu::{Gpu, SwapChain};
use crate::i18n::tr;
use crate::scene::{self, Area, Ctx, Pace, Scene};
use crate::settings::Settings;
use crate::win32::*;

const CLASS: &str = "WindmillLivePreview";
const TIMER: usize = 1;
const WM_LBUTTONDOWN: u32 = 0x0201;

struct Preview {
    hwnd: HWND,
    gpu: Rc<Gpu>,
    swap: SwapChain,
    scene: Box<dyn Scene>,
    playing: bool,
    interval: Option<u32>,
    interactive: bool,
}

impl Preview {
    unsafe fn timer(&mut self, interval: Option<u32>) {
        if interval == self.interval {
            return;
        }
        if let Some(ms) = interval {
            SetTimer(self.hwnd, TIMER, ms, std::ptr::null());
        } else {
            KillTimer(self.hwnd, TIMER);
        }
        self.interval = interval;
    }
}

thread_local! {
    static CURRENT: RefCell<Option<Preview>> = const { RefCell::new(None) };
    static PENDING: Cell<bool> = const { Cell::new(false) };
    // Keep brief presses that land between two 30 Hz preview frames.
    static PRESS: Cell<Option<scene::Mouse>> = const { Cell::new(None) };
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_LBUTTONDOWN => {
            PRESS.set(Some(scene::Mouse { x: lp as i16 as f32, y: (lp >> 16) as i16 as f32, down: true }));
            PENDING.set(true);
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_TIMER if wp == TIMER => { PENDING.set(true); 0 }
        WM_PAINT => { ValidateRect(hwnd, std::ptr::null()); PENDING.set(true); 0 }
        WM_SIZE => { PENDING.set(true); DefWindowProcW(hwnd, msg, wp, lp) }
        WM_ERASEBKGND => 1,
        WM_KEYDOWN if wp == 0x1B => { DestroyWindow(hwnd); 0 }
        WM_SETTINGCHANGE => { crate::theme::title_bar(hwnd); 0 }
        WM_CLOSE => { DestroyWindow(hwnd); 0 }
        WM_DESTROY => { KillTimer(hwnd, TIMER); PRESS.set(None); PENDING.set(true); 0 }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// Destroy the old preview before opening another. All rendering uses this process's UI thread.
pub fn open(owner: HWND, value: &str, settings: &Settings) -> Result<(), String> {
    close();
    if crate::library::is_none(value) {
        return Err(tr("Für „Kein Hintergrund“ gibt es nichts anzuzeigen.", "There is nothing to preview for \"No wallpaper\".").into());
    }
    if value.starts_with(crate::library::FOLDER_PREFIX) {
        return Err(tr("Für Diashows ist keine Live-Vorschau verfügbar. Wähle eine einzelne Datei.", "Live preview is unavailable for slide shows. Choose an individual file.").into());
    }
    let extension = Path::new(value).extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if extension == "glsl" || extension == "frag" {
        return Err(tr("Für OpenGL-Shader ist keine Live-Vorschau verfügbar.", "Live preview is unavailable for OpenGL shaders.").into());
    }
    unsafe {
        static REGISTER: std::sync::Once = std::sync::Once::new();
        REGISTER.call_once(|| {
            let class = wide(CLASS);
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: 0, lpfnWndProc: Some(window_proc), cbClsExtra: 0, cbWndExtra: 0,
                hInstance: GetModuleHandleW(std::ptr::null()), hIcon: 0,
                hCursor: LoadCursorW(0, 32512 as *const u16), hbrBackground: 0,
                lpszMenuName: std::ptr::null(), lpszClassName: class.as_ptr(), hIconSm: 0,
            };
            RegisterClassExW(&wc);
        });
        let title = wide(tr("Live-Vorschau – Windmühle", "Live preview – Windmill"));
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let hwnd = CreateWindowExW(0, wide(CLASS).as_ptr(), title.as_ptr(), style,
            CW_USEDEFAULT, CW_USEDEFAULT, 800, 490, owner, 0, GetModuleHandleW(std::ptr::null()), std::ptr::null_mut());
        if hwnd == 0 { return Err(tr("Das Vorschaufenster konnte nicht geöffnet werden.", "The preview window could not be opened.").into()); }
        let result: Result<Preview, String> = (|| {
            let gpu = Rc::new(Gpu::new()?);
            let mut r = RECT::default();
            GetClientRect(hwnd, &mut r);
            let (w, h) = (r.width().max(1) as u32, r.height().max(1) as u32);
            let swap = gpu.swap_chain(hwnd, w, h)?;
            let mut silent = settings.clone();
            silent.sound = false;
            let mut scene = scene::create(value, &gpu, Area { w, h, scale: 1.0, hwnd }, &silent, None)?;
            if scene.own_window() { return Err(tr("Diese Szene kann nicht im Vorschaufenster angezeigt werden.", "This scene cannot be shown in the preview window.").into()); }
            scene.set_volume(0.0);
            scene.set_playing(true);
            let interactive = settings.mouse && value.eq_ignore_ascii_case("modellfenster");
            Ok(Preview { hwnd, gpu, swap, scene, playing: true, interval: Some(33), interactive })
        })();
        match result {
            Ok(preview) => {
                let mut title = format!("{} – {}", tr("Live-Vorschau", "Live preview"), preview.scene.title());
                if preview.interactive {
                    title.push_str(tr("  ·  Ins helle Fenster klicken, um schneller einzutauchen", "  ·  Click the lit window to move closer"));
                }
                SetWindowTextW(hwnd, wide(&title).as_ptr());
                CURRENT.with(|p| *p.borrow_mut() = Some(preview));
                crate::theme::title_bar(hwnd);
                if SetTimer(hwnd, TIMER, 33, std::ptr::null()) == 0 {
                    close();
                    return Err(tr("Der Vorschau-Timer konnte nicht gestartet werden.", "The preview timer could not be started.").into());
                }
                ShowWindow(hwnd, SW_SHOWNORMAL);
                PENDING.set(true);
                Ok(())
            }
            Err(e) => { DestroyWindow(hwnd); Err(format!("{}\n{e}", tr("Die Live-Vorschau konnte nicht gestartet werden:", "Live preview could not be started:"))) }
        }
    }
}

/// Called after dispatching messages, outside the window procedure to avoid reentrant borrows.
pub fn pump() {
    if !PENDING.replace(false) { return; }
    let error = CURRENT.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(p) = slot.as_mut() else { return None };
        unsafe {
            if IsWindow(p.hwnd) == 0 { *slot = None; return None; }
            let playing = IsWindowVisible(p.hwnd) != 0 && IsIconic(p.hwnd) == 0;
            if playing != p.playing {
                p.scene.set_playing(playing);
                p.playing = playing;
            }
            if !playing {
                PRESS.set(None);
                p.timer(None);
                return None;
            }
            if !p.swap.ready() {
                p.timer(Some(33));
                return None;
            }
            let now = Instant::now();
            let mouse = if p.interactive { PRESS.take().or_else(|| scene::Mouse::in_window(p.hwnd)) } else { None };
            let mut ctx = Ctx { gpu: &p.gpu, target: p.swap.target(), now, scale: 1.0, mouse, audio: None, sound: None, force: true };
            match p.scene.render(&mut ctx) {
                Ok(true) => {
                    if let Err(hr) = p.swap.present() { return Some(format!("Direct3D: {hr:#x}")); }
                }
                Ok(false) => {}
                Err(e) => return Some(e),
            }
            let next = match p.scene.pace() {
                Pace::Idle => None,
                Pace::Vsync(0) => Some(33),
                Pace::Vsync(fps) => Some(1000 / fps.min(30)),
                Pace::At(time) => Some(time.saturating_duration_since(now).as_millis().clamp(33, u32::MAX as u128) as u32),
            };
            p.timer(next);
            None
        }
    });
    if let Some(error) = error {
        close();
        unsafe { MessageBoxW(0, wide(&format!("{}\n{error}", tr("Die Vorschau wurde beendet:", "The preview stopped:"))).as_ptr(), wide(tr("Live-Vorschau", "Live preview")).as_ptr(), MB_OK | MB_ICONERROR); }
    }
}

pub fn refresh_theme() {
    CURRENT.with(|p| {
        if let Some(preview) = p.borrow().as_ref() {
            crate::theme::title_bar(preview.hwnd);
        }
    });
}

pub fn close() {
    let old = CURRENT.with(|p| p.borrow_mut().take());
    if let Some(mut p) = old {
        p.scene.set_playing(false);
        unsafe { if IsWindow(p.hwnd) != 0 { DestroyWindow(p.hwnd); } }
    }
}
