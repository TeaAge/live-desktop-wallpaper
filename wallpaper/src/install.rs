//! Setting up and removing the wallpaper for the current user, without admin rights:
//! the exe in `%LOCALAPPDATA%\Programs\Windmuehle`, a Start menu entry, autostart, and an
//! entry in "Apps & Features" to remove it again. Also: finding, stopping, starting and
//! updating the running wallpaper.

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::i18n::tr;
use crate::settings;
use crate::win32::*;

/// Class of the wallpaper's hidden control window; it identifies the running wallpaper.
pub const CTRL_CLASS: &str = "WindmillWallpaperCtrl";
/// Sent to the running wallpaper: read the settings file again and apply it.
pub const WM_RELOAD_SETTINGS: u32 = WM_APP + 2;
/// "The cat is wanted": the wallpaper takes her in.
pub const WM_CAT_ON: u32 = WM_APP + 5;
/// Sent to the running wallpaper by the settings window when it found a newer version: look
/// for it now (the wallpaper is the one that installs updates by itself).
pub const WM_LOOK_FOR_UPDATE: u32 = WM_APP + 7;
/// Command-line switch that starts the wallpaper (without arguments the launcher opens).
pub const BACKGROUND_ARG: &str = "--hintergrund";
pub const UNINSTALL_ARG: &str = "--deinstallieren";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const APP_NAME: &str = "Windmühle";
const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE: &str = "Windmuehle";
const UNINSTALL_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Windmuehle";

pub fn install_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("Programs").join("Windmuehle")
}

pub fn installed_exe() -> PathBuf {
    install_dir().join("Windmuehle.exe")
}

pub fn is_installed() -> bool {
    installed_exe().exists()
}

/// The Start menu entry. Its name carries "Live Wallpaper" too, so the Windows search finds it
/// by any of the words (and without typing the umlaut).
const START_NAME: &str = "Windmühle – Live Wallpaper";

fn start_menu_dir() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA").map(PathBuf::from)?;
    Some(base.join("Microsoft\\Windows\\Start Menu\\Programs"))
}

fn shortcut_path() -> Option<PathBuf> {
    Some(start_menu_dir()?.join(format!("{START_NAME}.lnk")))
}

/// The Start menu entry of versions up to 1.4.0, named only "Windmühle".
fn old_shortcut_path() -> Option<PathBuf> {
    Some(start_menu_dir()?.join(format!("{APP_NAME}.lnk")))
}

/// The shortcut on the desktop (the user's real desktop folder, also when OneDrive moved it).
fn desktop_shortcut_path() -> Option<PathBuf> {
    const FOLDERID_DESKTOP: GUID = GUID { data1: 0xB4BF_CC3A, data2: 0xDB2C, data3: 0x424C, data4: [0xB0, 0x29, 0x7F, 0xE9, 0x9A, 0x87, 0xC6, 0x41] };
    let dir = unsafe {
        let mut p: *mut u16 = std::ptr::null_mut();
        let dir = if SHGetKnownFolderPath(&FOLDERID_DESKTOP, 0, 0, &mut p) >= 0 && !p.is_null() {
            let len = (0..).take_while(|&i| *p.add(i) != 0).count();
            Some(PathBuf::from(String::from_utf16_lossy(std::slice::from_raw_parts(p, len))))
        } else {
            None
        };
        if !p.is_null() {
            CoTaskMemFree(p as *mut c_void);
        }
        dir
    };
    let dir = dir.or_else(|| std::env::var_os("USERPROFILE").map(|u| PathBuf::from(u).join("Desktop")))?;
    Some(dir.join(format!("{APP_NAME}.lnk")))
}

/// Write the Start menu entry (and drop the one under the old name).
fn write_start_entry(target: &Path, description: &str) {
    if let Some(old) = old_shortcut_path() {
        let _ = std::fs::remove_file(old);
    }
    if let Some(lnk) = shortcut_path() {
        create_shortcut(&lnk, target, description);
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy())
}

// ---- the running wallpaper ------------------------------------------------------------------

/// The running wallpaper's control window, or 0.
pub fn running() -> HWND {
    unsafe { FindWindowW(wide(CTRL_CLASS).as_ptr(), std::ptr::null()) }
}

/// The exe of the running wallpaper.
pub fn running_exe() -> Option<PathBuf> {
    let h = running();
    if h == 0 {
        return None;
    }
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(h, &mut pid);
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process == 0 {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut len) != 0;
        CloseHandle(process);
        ok.then(|| PathBuf::from(from_wide(&buf[..len as usize])))
    }
}

pub fn same_exe(a: &Path, b: &Path) -> bool {
    same_path(a, b)
}

/// Ask the running wallpaper to quit and wait until its process is gone (killed after 6 s).
pub fn stop_wallpaper() -> bool {
    let h = running();
    if h == 0 {
        return true;
    }
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(h, &mut pid);
        let process = OpenProcess(SYNCHRONIZE | PROCESS_TERMINATE, 0, pid);
        PostMessageW(h, WM_CLOSE, 0, 0);
        if process != 0 {
            if WaitForSingleObject(process, 6000) != WAIT_OBJECT_0 {
                TerminateProcess(process, 1);
                WaitForSingleObject(process, 2000);
            }
            CloseHandle(process);
        } else {
            let until = Instant::now() + Duration::from_secs(6);
            while running() != 0 && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
    running() == 0
}

pub fn start_wallpaper(exe: &Path) -> Result<(), String> {
    std::process::Command::new(exe)
        .arg(BACKGROUND_ARG)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("{} {}: {e}", exe.display(), tr("konnte nicht gestartet werden", "could not be started")))
}

/// Tell the running wallpaper that there is a newer version (it decides whether to install it).
pub fn tell_update_found() -> bool {
    let h = running();
    h != 0 && unsafe { PostMessageW(h, WM_LOOK_FOR_UPDATE, 0, 0) } != 0
}

/// Tell the running wallpaper to apply the settings file.
pub fn reload_settings() -> bool {
    let h = running();
    h != 0 && unsafe { PostMessageW(h, WM_RELOAD_SETTINGS, 0, 0) } != 0
}

/// Hand the cat to the running wallpaper. False if none is running.
pub fn cat_to_wallpaper() -> bool {
    let h = running();
    if h == 0 {
        return false;
    }
    // Only a wallpaper takes her (it answers 1); one in a window does not.
    let mut taken = 0usize;
    let sent = unsafe { SendMessageTimeoutW(h, WM_CAT_ON, 0, 0, SMTO_ABORTIFHUNG, 2000, &mut taken) };
    sent != 0 && taken == 1
}

// ---- setup ----------------------------------------------------------------------------------

/// Copy this exe to the install folder (unless it runs from there or the copy is identical)
/// and refresh the Start menu and "Apps & Features" entries. A running wallpaper is stopped
/// first when its exe has to be replaced. Returns the installed exe.
pub fn install() -> Result<PathBuf, String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let target = installed_exe();
    // Only a first installation puts a shortcut on the desktop: a user who deleted it does not
    // get it back with every update.
    let first = !is_installed();
    if !same_path(&me, &target) {
        let mine = std::fs::read(&me).map_err(|e| format!("{}: {e}", me.display()))?;
        let up_to_date = std::fs::read(&target).is_ok_and(|t| t == mine);
        if !up_to_date {
            std::fs::create_dir_all(install_dir()).map_err(|e| format!("{}: {e}", install_dir().display()))?;
            // Write the complete new exe next to the old one first: if that fails (disk full),
            // the installed version is untouched.
            let staged = sibling(&target, "new");
            stage_file(&staged, &mine)?;
            // Stop the old version (the wallpaper, and the desktop cat, who comes back right
            // after), then swap the files.
            stop_wallpaper();
            let cat = crate::katze::running() != 0;
            crate::katze::stop();
            let swapped = swap_in(&staged, &target);
            if cat {
                let _ = crate::katze::start(&target);
            }
            swapped?;
        }
    }
    let text = entry_text(crate::i18n::english());
    // An update from 1.4.0 or older (Start menu entry under the old name) gets it once as well.
    let from_old = old_shortcut_path().is_some_and(|p| p.exists());
    write_start_entry(&target, text.shortcut_description);
    if first || from_old {
        if let Some(lnk) = desktop_shortcut_path() {
            create_shortcut(&lnk, &target, text.shortcut_description);
        }
    }
    register_uninstall(&target, &text);
    Ok(target)
}

/// The texts of the Start menu shortcut and the "Apps & Features" entry in one language.
#[derive(Debug, PartialEq)]
pub struct EntryText {
    pub shortcut_description: &'static str,
    pub display_name: &'static str,
    pub comments: &'static str,
}

/// The shortcut description and uninstall entry texts for German or English. The shortcut's
/// file name (`APP_NAME`), the exe name and the command-line switches stay as they are.
pub fn entry_text(english: bool) -> EntryText {
    if english {
        EntryText {
            shortcut_description: "Windmill wallpaper settings",
            display_name: "Windmühle (live wallpaper)",
            comments: "Frugal wallpaper engine with simulations, shaders, videos and pictures",
        }
    } else {
        EntryText {
            shortcut_description: "Einstellungen der Windmühle",
            display_name: APP_NAME,
            comments: "Sparsame Wallpaper-Engine mit Simulationen, Shadern, Videos und Bildern",
        }
    }
}

/// Rewrite the Start menu shortcut and the "Apps & Features" entry in the current language
/// (`language` is the setting: 0 system, 1 German, 2 English; used after the language was
/// changed in the settings). Does nothing when not installed.
pub fn refresh_entries(language: u32) {
    if !is_installed() {
        return;
    }
    let target = installed_exe();
    let text = entry_text(crate::i18n::is_english(language));
    write_start_entry(&target, text.shortcut_description);
    // The desktop shortcut only when the user kept it.
    if let Some(lnk) = desktop_shortcut_path().filter(|l| l.exists()) {
        create_shortcut(&lnk, &target, text.shortcut_description);
    }
    register_uninstall(&target, &text);
}

/// `Windmuehle.exe` -> `Windmuehle.exe.<ext>` in the same folder.
fn sibling(path: &Path, ext: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".");
    name.push(ext);
    PathBuf::from(name)
}

/// Write `data` to `path` completely and check the size; on any failure the partial file is
/// removed again.
fn stage_file(path: &Path, data: &[u8]) -> Result<(), String> {
    let result = std::fs::write(path, data).map_err(|e| format!("{}: {e}", path.display())).and_then(|()| {
        match std::fs::metadata(path) {
            Ok(m) if m.len() == data.len() as u64 => Ok(()),
            Ok(m) => Err(format!(
                "{}: {} {} {} {}",
                path.display(),
                m.len(),
                tr("von", "of"),
                data.len(),
                tr("Bytes geschrieben", "bytes written")
            )),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    });
    if result.is_err() {
        let _ = std::fs::remove_file(path);
    }
    result
}

/// Replace `target` by `staged`: the old file is renamed to `.old`, the new one renamed into
/// place; if that fails the old file is renamed back. (A running exe can be renamed on Windows,
/// but not overwritten.)
fn swap_in(staged: &Path, target: &Path) -> Result<(), String> {
    let old = sibling(target, "old");
    let fail = |e: std::io::Error| {
        let _ = std::fs::remove_file(staged);
        format!("{}: {e}", target.display())
    };
    let had_old = target.exists();
    if had_old {
        let _ = std::fs::remove_file(&old);
        std::fs::rename(target, &old).map_err(fail)?;
    }
    if let Err(e) = std::fs::rename(staged, target) {
        if had_old {
            let _ = std::fs::rename(&old, target);
        }
        return Err(fail(e));
    }
    let _ = std::fs::remove_file(&old); // fails while the old exe still runs; next install retries
    Ok(())
}

/// Remove everything [`install`], the wallpaper and the cat created: stops both, deletes the
/// autostart, Start menu and "Apps & Features" entries, the settings and the program folder.
pub fn uninstall() {
    // The wallpaper first: it would bring a closed cat back.
    stop_wallpaper();
    crate::katze::uninstall();
    set_autostart(None);
    for lnk in [shortcut_path(), old_shortcut_path(), desktop_shortcut_path()].into_iter().flatten() {
        let _ = std::fs::remove_file(lnk);
    }
    unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(UNINSTALL_KEY).as_ptr()) };
    let _ = std::fs::remove_dir_all(settings::dir());
    let dir = install_dir();
    let me = std::env::current_exe().unwrap_or_default();
    if me.starts_with(&dir) {
        // A running exe cannot delete itself: let cmd remove the folder once we have exited.
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("cmd.exe")
            .raw_arg(format!("/C ping -n 3 127.0.0.1 >NUL & rmdir /S /Q \"{}\"", dir.display()))
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    } else {
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// ---- autostart ------------------------------------------------------------------------------

fn read_run_value() -> Option<String> {
    unsafe {
        let mut key: HKEY = 0;
        if RegOpenKeyExW(HKEY_CURRENT_USER, wide(RUN_KEY).as_ptr(), 0, KEY_READ, &mut key) != 0 {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = (buf.len() * 2) as u32;
        let mut kind = 0;
        let ok = RegQueryValueExW(key, wide(RUN_VALUE).as_ptr(), std::ptr::null_mut(), &mut kind, buf.as_mut_ptr() as *mut u8, &mut len) == 0;
        RegCloseKey(key);
        ok.then(|| from_wide(&buf))
    }
}

/// The exe the autostart entry starts, if there is one.
pub fn autostart_exe() -> Option<PathBuf> {
    let v = read_run_value()?;
    let v = v.trim();
    let exe = if let Some(rest) = v.strip_prefix('"') { rest.split('"').next()? } else { v.split(' ').next()? };
    Some(PathBuf::from(exe))
}

/// Whether Windows starts the wallpaper from `exe` at sign-in.
pub fn autostart_for(exe: &Path) -> bool {
    autostart_exe().is_some_and(|a| same_path(&a, exe))
}

/// Start the wallpaper from `exe` at sign-in, or (None) not at all.
pub fn set_autostart(exe: Option<&Path>) -> bool {
    unsafe {
        let mut key: HKEY = 0;
        // A new Windows profile may not have a per-user Run key yet.
        let path = wide(RUN_KEY);
        let result = if exe.is_some() {
            RegCreateKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, std::ptr::null(), 0, KEY_WRITE, std::ptr::null(), &mut key, std::ptr::null_mut())
        } else {
            RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, KEY_WRITE, &mut key)
        };
        if result != 0 {
            return exe.is_none() && result == 2; // ERROR_FILE_NOT_FOUND
        }
        let ok = match exe {
            Some(exe) => {
                let value = wide(&format!("\"{}\" {BACKGROUND_ARG}", exe.display()));
                RegSetValueExW(key, wide(RUN_VALUE).as_ptr(), 0, REG_SZ, value.as_ptr() as *const u8, (value.len() * 2) as u32) == 0
            }
            None => {
                let r = RegDeleteValueW(key, wide(RUN_VALUE).as_ptr());
                r == 0 || r == 2 // ERROR_FILE_NOT_FOUND: already gone
            }
        };
        RegCloseKey(key);
        ok
    }
}

// ---- "Apps & Features" -----------------------------------------------------------------------

fn register_uninstall(exe: &Path, names: &EntryText) {
    unsafe {
        let mut key: HKEY = 0;
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            wide(UNINSTALL_KEY).as_ptr(),
            0,
            std::ptr::null(),
            0,
            KEY_WRITE,
            std::ptr::null(),
            &mut key,
            std::ptr::null_mut(),
        ) != 0
        {
            return;
        }
        let text = |name: &str, value: &str| {
            let v = wide(value);
            RegSetValueExW(key, wide(name).as_ptr(), 0, REG_SZ, v.as_ptr() as *const u8, (v.len() * 2) as u32);
        };
        let number = |name: &str, value: u32| {
            RegSetValueExW(key, wide(name).as_ptr(), 0, REG_DWORD, &value as *const u32 as *const u8, 4);
        };
        let exe_text = exe.display().to_string();
        text("DisplayName", names.display_name);
        text("Comments", names.comments);
        text("Publisher", "TeaAge");
        text("DisplayVersion", VERSION);
        text("DisplayIcon", &exe_text);
        text("InstallLocation", &install_dir().display().to_string());
        text("UninstallString", &format!("\"{exe_text}\" {UNINSTALL_ARG}"));
        text("URLInfoAbout", "https://github.com/TeaAge/live-desktop-wallpaper");
        number("NoModify", 1);
        number("NoRepair", 1);
        let kb = std::fs::metadata(exe).map_or(0, |m| m.len().div_ceil(1024) as u32);
        number("EstimatedSize", kb);
        RegCloseKey(key);
    }
}

// ---- Start menu shortcut (IShellLinkW via COM) ------------------------------------------------

const fn shell_guid(data1: u32) -> GUID {
    GUID { data1, data2: 0, data3: 0, data4: [0xC0, 0, 0, 0, 0, 0, 0, 0x46] }
}
const CLSID_SHELL_LINK: GUID = shell_guid(0x0002_1401);
const IID_ISHELL_LINK_W: GUID = shell_guid(0x0002_14F9);
const IID_IPERSIST_FILE: GUID = shell_guid(0x0000_010B);

/// Method `index` of a COM object's vtable.
unsafe fn method(obj: *mut c_void, index: usize) -> *const c_void {
    let vtable = *(obj as *const *const *const c_void);
    *vtable.add(index)
}

fn create_shortcut(lnk: &Path, target: &Path, description: &str) -> bool {
    type SetText = unsafe extern "system" fn(*mut c_void, *const u16) -> i32;
    type SetIcon = unsafe extern "system" fn(*mut c_void, *const u16, i32) -> i32;
    type Query = unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> i32;
    type Save = unsafe extern "system" fn(*mut c_void, *const u16, BOOL) -> i32;
    type Release = unsafe extern "system" fn(*mut c_void) -> u32;
    unsafe {
        let init = CoInitializeEx(std::ptr::null_mut(), COINIT_APARTMENTTHREADED);
        let mut link: *mut c_void = std::ptr::null_mut();
        let mut ok = false;
        if CoCreateInstance(&CLSID_SHELL_LINK, std::ptr::null_mut(), CLSCTX_INPROC_SERVER, &IID_ISHELL_LINK_W, &mut link) >= 0 {
            let target_w = wide(&target.display().to_string());
            let dir_w = wide(&target.parent().unwrap_or(target).display().to_string());
            std::mem::transmute::<*const c_void, SetText>(method(link, 20))(link, target_w.as_ptr()); // SetPath
            std::mem::transmute::<*const c_void, SetText>(method(link, 7))(link, wide(description).as_ptr()); // SetDescription
            std::mem::transmute::<*const c_void, SetText>(method(link, 9))(link, dir_w.as_ptr()); // SetWorkingDirectory
            std::mem::transmute::<*const c_void, SetIcon>(method(link, 17))(link, target_w.as_ptr(), 0); // SetIconLocation
            let mut file: *mut c_void = std::ptr::null_mut();
            if std::mem::transmute::<*const c_void, Query>(method(link, 0))(link, &IID_IPERSIST_FILE, &mut file) >= 0 {
                if let Some(dir) = lnk.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let lnk_w = wide(&lnk.display().to_string());
                ok = std::mem::transmute::<*const c_void, Save>(method(file, 6))(file, lnk_w.as_ptr(), 1) >= 0;
                std::mem::transmute::<*const c_void, Release>(method(file, 2))(file);
            }
            std::mem::transmute::<*const c_void, Release>(method(link, 2))(link);
        }
        if init >= 0 {
            CoUninitialize();
        }
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entry_texts_differ_per_language() {
        let (de, en) = (entry_text(false), entry_text(true));
        assert_eq!(de.display_name, APP_NAME);
        assert_ne!(de.shortcut_description, en.shortcut_description);
        assert_ne!(de.display_name, en.display_name);
        assert_ne!(de.comments, en.comments);
        for t in [&de, &en] {
            assert!(!t.shortcut_description.is_empty() && !t.display_name.is_empty() && !t.comments.is_empty());
        }
    }
}
