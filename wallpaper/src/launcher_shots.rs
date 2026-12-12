//! Pictures of the settings window, for looking at changes to it:
//!
//! ```text
//! cargo test --release -p windmill-wallpaper capture_settings_window -- --ignored --nocapture
//! ```
//!
//! They are written to `WINDMILL_SHOTS` (default: `windmill-shots` in the temporary folder).
//! The test is safe to run on a computer in use: the window is made on a desktop of its own
//! that is never shown (no screen, no taskbar, no focus), settings come from a temporary
//! APPDATA, the library is only the built-in animations (no Steam lookup in the registry), and
//! nothing is started or checked for updates.

use std::ffi::c_void;
use std::path::Path;

use super::*;

#[repr(C)]
struct ActCtx {
    size: u32,
    flags: u32,
    source: *const u16,
    architecture: u16,
    language: u16,
    directory: *const u16,
    resource: *const u16,
    application: *const u16,
    module: isize,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateActCtxW(context: *const ActCtx) -> isize;
    fn ActivateActCtx(context: isize, cookie: *mut usize) -> BOOL;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn CreateDesktopW(name: *const u16, device: *const u16, mode: *const c_void, flags: u32, access: u32, attrs: *const c_void) -> isize;
    fn SetThreadDesktop(desktop: isize) -> BOOL;
    fn PrintWindow(window: HWND, dc: HDC, flags: u32) -> BOOL;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateCompatibleDC(dc: HDC) -> HDC;
    fn CreateCompatibleBitmap(dc: HDC, w: i32, h: i32) -> isize;
    fn SelectObject(dc: HDC, object: isize) -> isize;
}

/// The test binary has no manifest of its own: activate one that asks for the same common
/// controls (version 6) the program uses.
unsafe fn modern_controls(dir: &Path) {
    let manifest = dir.join("shots.manifest");
    std::fs::write(
        &manifest,
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency><dependentAssembly>
    <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
  </dependentAssembly></dependency>
</assembly>"#,
    )
    .unwrap();
    let path = wide(&manifest.display().to_string());
    let mut context: ActCtx = std::mem::zeroed();
    context.size = std::mem::size_of::<ActCtx>() as u32;
    context.source = path.as_ptr();
    let handle = CreateActCtxW(&context);
    assert_ne!(handle, -1, "activation context");
    let mut cookie = 0;
    assert_ne!(ActivateActCtx(handle, &mut cookie), 0, "activate");
}

/// Handle what is waiting, like the program's message loop does.
unsafe fn pump(l: &mut Launcher) {
    let mut msg: MSG = std::mem::zeroed();
    while PeekMessageW(&mut msg, 0, 0, 0, 1) != 0 {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    for m in QUEUE.with(|q| std::mem::take(&mut *q.borrow_mut())) {
        l.handle(m);
    }
}

unsafe fn capture(hwnd: HWND, file: &Path) {
    let mut r = RECT::default();
    GetClientRect(hwnd, &mut r);
    let (w, h) = (r.width(), r.height());
    let screen = GetDC(0);
    let dc = CreateCompatibleDC(screen);
    let bitmap = CreateCompatibleBitmap(screen, w, h);
    let old = SelectObject(dc, bitmap);
    RedrawWindow(hwnd, std::ptr::null(), 0, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN);
    assert_ne!(PrintWindow(hwnd, dc, 1), 0, "PrintWindow"); // PW_CLIENTONLY
    SelectObject(dc, old);
    let mut info = BITMAPINFOHEADER { biSize: 40, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: 0, biSizeImage: 0, biXPelsPerMeter: 0, biYPelsPerMeter: 0, biClrUsed: 0, biClrImportant: 0 };
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    assert!(GetDIBits(dc, bitmap, 0, h as u32, pixels.as_mut_ptr() as *mut c_void, &mut info, DIB_RGB_COLORS) > 0);
    for p in pixels.chunks_exact_mut(4) {
        p.swap(0, 2);
        p[3] = 255;
    }
    std::fs::write(file, windmill_cat::png::encode_rgba(w as usize, h as usize, &pixels)).unwrap();
    DeleteObject(bitmap);
    DeleteDC(dc);
    ReleaseDC(0, screen);
}

/// Wait for the preview pictures the helper thread makes.
unsafe fn thumbnails(l: &mut Launcher) {
    thumbs::spawn(l.entries.clone(), 0, l.hwnd, l.thumbs.clone(), l.settings.clone());
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while std::time::Instant::now() < until {
        let ready = l.thumbs.lock().map_or(0, |v| v.iter().filter(|p| p.is_some()).count());
        if ready >= l.entries.len() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    for i in 0..l.entries.len() {
        l.handle(Msg::Thumb(i));
    }
}

#[test]
#[ignore = "writes pictures of the settings window; run it by name"]
fn capture_settings_window() {
    let out = std::env::var_os("WINDMILL_SHOTS").map(PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join("windmill-shots"));
    std::fs::create_dir_all(&out).unwrap();
    let home = std::env::temp_dir().join(format!("windmill-shots-home-{}", std::process::id()));
    std::fs::create_dir_all(home.join("roaming")).unwrap();
    std::fs::create_dir_all(home.join("local")).unwrap();
    // This test runs alone (it is ignored), so changing the environment disturbs nobody.
    std::env::set_var("APPDATA", home.join("roaming"));
    std::env::set_var("LOCALAPPDATA", home.join("local"));
    std::env::remove_var("WINDMILL_INI");
    assert!(settings::path().starts_with(&home), "the real settings stay untouched");
    assert!(!install::is_installed());

    unsafe {
        let desktop_name = wide(&format!("WindmillShots{}", std::process::id()));
        let hidden = CreateDesktopW(desktop_name.as_ptr(), std::ptr::null(), std::ptr::null(), 0, 0x1000_0000, std::ptr::null());
        assert_ne!(hidden, 0, "no hidden desktop: do not go on, the window would be visible");
        assert_ne!(SetThreadDesktop(hidden), 0, "stay off the visible desktop");
        SetProcessDPIAware();
        CoInitializeEx(std::ptr::null_mut(), 0x2);
        modern_controls(&home);
        let icc = INITCOMMONCONTROLSEX { dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_STANDARD_CLASSES | ICC_LISTVIEW_CLASSES };
        InitCommonControlsEx(&icc);

        let pages = PAGE_NAMES;
        // (file suffix, language, design, dpi, monitors, wallpaper)
        let looks: [(&str, u32, u32, i32, usize, &str); 6] = [
            ("de-light", 1, 1, 96, 1, library::WINDMILL),
            ("en-dark", 2, 2, 96, 2, library::WINDMILL),
            ("de-dark", 1, 2, 96, 1, library::WINDMILL),
            ("en-light", 2, 1, 96, 3, "parkour"),
            ("de-light-150", 1, 1, 144, 2, library::WINDMILL),
            ("en-dark-200", 2, 2, 192, 1, "leben"),
        ];
        for (name, language, design, dpi, monitors, wallpaper) in looks {
            let s = Settings { language, design, wallpaper: wallpaper.into(), ..Settings::default() };
            s.save(&settings::path()).unwrap();
            crate::i18n::set_language(language);
            SUPPRESS_COMMANDS.set(true);
            let mut l = Launcher::create(Some(Offscreen { dpi, monitors })).expect("window");
            SUPPRESS_COMMANDS.set(false);
            // Exercise the real button before setup, without installing or touching the
            // user's Run key. The pending choice must survive the refresh timer and navigation.
            const BM_CLICK: u32 = 0x00F5;
            assert!(l.checked(l.c.autostart));
            assert_ne!(IsWindowVisible(l.c.autostart), 0);
            SendMessageW(l.c.autostart, BM_CLICK, 0, 0);
            pump(&mut l);
            l.handle(Msg::Timer(TIMER_REFRESH));
            for page in 0..PAGES {
                l.select_page(page);
                assert_ne!(IsWindowVisible(l.c.autostart), 0);
                assert!(!l.checked(l.c.autostart));
            }
            SendMessageW(l.c.autostart, BM_CLICK, 0, 0);
            pump(&mut l);
            assert!(l.checked(l.c.autostart));
            thumbnails(&mut l);
            for (page, page_name) in pages.iter().enumerate() {
                l.select_page(page);
                pump(&mut l);
                capture(l.hwnd, &out.join(format!("{name}-{page}-{page_name}.png")));
            }
            // The cat's page scrolls: one picture per screenful.
            l.select_page(PAGE_CAT);
            let area = l.pages[PAGE_CAT][0];
            let step = l.px(440);
            for n in 1..8 {
                launcher_scroll::scroll_to(area, n * step);
                pump(&mut l);
                capture(l.hwnd, &out.join(format!("{name}-cat-scroll{n}.png")));
                if launcher_scroll::offset() < n * step {
                    break;
                }
            }
            launcher_scroll::scroll_to(area, 0);
            // The monitor chooser, and the wallpaper page after a choice.
            if monitors > 1 {
                l.select_page(PAGE_WALLPAPER);
                let index = l.entries.iter().position(|e| e.value == "parkour").unwrap_or(1);
                let (dlg, value) = l.monitor_dialog(index).expect("chooser");
                pump(&mut l);
                capture(dlg, &out.join(format!("{name}-chooser.png")));
                // Move the (made-up) pointer over the second monitor's box.
                let boxes = launcher_monitors::box_centres();
                if let Some(&(x, y)) = boxes.get(1) {
                    // (No pump: Windows would send "pointer left" at once, the pointer is not there.)
                    SendMessageW(dlg, 0x0200, 0, ((y as isize) << 16) | (x as isize & 0xFFFF));
                    capture(dlg, &out.join(format!("{name}-chooser-hover.png")));
                }
                DestroyWindow(dlg);
                l.apply_choice(value, launcher_monitors::Choice::Monitor(1));
                pump(&mut l);
                capture(l.hwnd, &out.join(format!("{name}-after-choice.png")));
            }
            DestroyWindow(l.hwnd);
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, 0, 0, 0, 1) != 0 {}
            QUEUE.with(|q| q.borrow_mut().clear());
            ImageList_Destroy(l.images);
        }
    }
    let _ = std::fs::remove_dir_all(&home);
    println!("pictures in {}", out.display());
}

const PAGE_NAMES: [&str; PAGES] = ["wallpaper", "look", "sound", "changing", "cat", "system"];
