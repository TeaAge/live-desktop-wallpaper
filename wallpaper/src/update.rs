//! Optional update check (on by default, switched off in the settings): at every start ask
//! GitHub for the latest release. Installing downloads the new exe, checks its SHA-256 against the release notes and
//! lets it install itself. Only GitHub is contacted, with a generic user agent.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use crate::i18n::tr;
use crate::install;
use crate::library::json_top_string;
use crate::settings::Settings;
use crate::win32::*;

const API_HOST: &str = "api.github.com";
/// The repository under its new name first, then under the old one: it is going to be renamed
/// (issue #22), and installed versions have to find updates before and after.
const REPOS: [&str; 2] = ["TeaAge/live-desktop-wallpaper", "TeaAge/windmill"];
const LATEST: &str = "releases/latest";
/// With the preview option: the newest releases, prereleases included (picked by version).
const LIST: &str = "releases?per_page=10";
const ASSET: &str = "Windmuehle.exe";
/// Minimum time between two checks, so quick restarts or a crash loop do not hammer the API.
const MIN_CHECK_INTERVAL_SECS: u64 = 10 * 60;

#[derive(Clone, Debug, PartialEq)]
pub struct UpdateInfo {
    pub version: String,
    pub url: String,
    pub sha256: Option<String>,
}

pub fn now_unix() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// While the wallpaper keeps running (for days, on a PC that is never switched off), it looks
/// again after this long.
pub const RECHECK_SECS: u64 = 12 * 3600;

/// Whether a check is due at start: switched on, and the last one at least
/// [`MIN_CHECK_INTERVAL_SECS`] ago.
pub fn due(settings: &Settings) -> bool {
    due_at(settings.update_check, settings.update_checked, now_unix())
}

/// Whether a running wallpaper should look again: switched on, the last check at least
/// [`RECHECK_SECS`] ago.
pub fn recheck_due(settings: &Settings) -> bool {
    due_after(settings.update_check, settings.update_checked, now_unix(), RECHECK_SECS)
}

/// The decision behind [`due`], with the time passed in (unix seconds).
fn due_at(enabled: bool, last: u64, now: u64) -> bool {
    due_after(enabled, last, now, MIN_CHECK_INTERVAL_SECS)
}

fn due_after(enabled: bool, last: u64, now: u64, interval: u64) -> bool {
    enabled && now.saturating_sub(last) >= interval
}

/// Whether the notice for `version` still has to be shown (it is shown once per version, not
/// at every start).
pub fn should_notify(notified: &str, version: &str) -> bool {
    !notified.eq_ignore_ascii_case(version)
}

/// Whether Windows says the current connection is metered (mobile hotspot, data plan, over its
/// limit or roaming). Automatic checks wait for a free connection then; a check or a download
/// the user asks for still goes ahead. Windows versions without the API count as not metered.
pub fn metered() -> bool {
    /// NL_NETWORK_CONNECTIVITY_HINT.
    #[repr(C)]
    #[derive(Default)]
    struct Hint {
        level: i32,
        cost: i32,
        approaching_limit: u8,
        over_limit: u8,
        roaming: u8,
    }
    unsafe {
        let dll = LoadLibraryW(wide("iphlpapi.dll").as_ptr());
        if dll == 0 {
            return false;
        }
        let proc = GetProcAddress(dll, b"GetNetworkConnectivityHint\0".as_ptr());
        if proc.is_null() {
            return false;
        }
        let get: unsafe extern "system" fn(*mut Hint) -> u32 = std::mem::transmute(proc);
        let mut hint = Hint::default();
        get(&mut hint) == 0 && metered_hint(hint.cost, hint.over_limit != 0, hint.roaming != 0)
    }
}

/// NetworkConnectivityCostHint: 0 unknown, 1 unrestricted, 2 fixed, 3 variable.
fn metered_hint(cost: i32, over_limit: bool, roaming: bool) -> bool {
    matches!(cost, 2 | 3) || over_limit || roaming
}

/// What a check found: a newer version, none, or why it failed.
pub type Checked = Result<Option<UpdateInfo>, String>;

/// Ask GitHub on a helper thread and hand the answer to `done` (on that thread).
pub fn spawn_check(previews: bool, done: impl FnOnce(Checked) + Send + 'static) {
    let _ = std::thread::Builder::new().name("update".into()).spawn(move || done(check(previews)));
}

/// Ask GitHub on a helper thread; a newer version lands in `slot` and `hwnd` gets
/// [`crate::app::WM_UPDATE_FOUND`]. The outcome goes to the log either way.
pub fn check_in_background(hwnd: HWND, slot: Arc<Mutex<Option<UpdateInfo>>>, previews: bool) {
    spawn_check(previews, move |result| match result {
        Ok(Some(info)) => {
            if let Ok(mut s) = slot.lock() {
                *s = Some(info);
            }
            unsafe { PostMessageW(hwnd, crate::app::WM_UPDATE_FOUND, 0, 0) };
        }
        Ok(None) => crate::app::log(&format!("Update-Prüfung: {} ist aktuell", install::VERSION)),
        Err(e) => crate::app::log(&format!("Update-Prüfung fehlgeschlagen: {e}")),
    });
}

/// The latest release if it is newer than this version (with `previews`: the newest one,
/// prereleases included).
pub fn check(previews: bool) -> Result<Option<UpdateInfo>, String> {
    let info = latest(previews)?;
    Ok(newer(&info.version, install::VERSION).then_some(info))
}

/// The latest release on GitHub, or with `previews` the newest of the recent releases.
fn latest(previews: bool) -> Result<UpdateInfo, String> {
    let body = from_either_name(if previews { LIST } else { LATEST }, |path| http_get(API_HOST, path))?;
    let all = String::from_utf8_lossy(&body);
    let text: &str = if previews { pick_newest(&all).ok_or(tr("kein Release gefunden", "no release found"))? } else { &all };
    let tag = json_top_string(&text, "tag_name").ok_or(tr("keine Version in der Antwort", "no version in the reply"))?;
    let version = tag.trim_start_matches(['v', 'V']).to_string();
    // The asset's download URL (inside the "assets" array).
    let url = text
        .match_indices("\"browser_download_url\"")
        .filter_map(|(at, _)| {
            let rest = text[at + 22..].trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
            Some(rest[..rest.find('"')?].to_string())
        })
        .find(|u| u.ends_with(ASSET))
        .ok_or(tr("keine Windmuehle.exe im Release", "no Windmuehle.exe in the release"))?;
    let notes = json_top_string(&text, "body").unwrap_or_default();
    Ok(UpdateInfo { version, url, sha256: find_sha256(&notes) })
}

/// Ask for `what` under each name of the repository until one of them answers.
fn from_either_name(what: &str, mut get: impl FnMut(&str) -> Result<Vec<u8>, String>) -> Result<Vec<u8>, String> {
    let mut error = String::new();
    for repo in REPOS {
        match get(&format!("/repos/{repo}/{what}")) {
            Ok(body) => return Ok(body),
            Err(e) => error = e,
        }
    }
    Err(error)
}

/// From a releases list (a JSON array), the release object with the highest version, drafts
/// skipped. Prereleases count, so `1.2.1-preview.1` beats `1.2.0`.
fn pick_newest(list: &str) -> Option<&str> {
    json_array_objects(list)
        .into_iter()
        .filter(|o| json_top_bool(o, "draft") != Some(true))
        .filter_map(|o| json_top_string(o, "tag_name").map(|tag| (o, tag)))
        .max_by(|(_, a), (_, b)| version_cmp(a, b))
        .map(|(o, _)| o)
}

/// The objects of the top-level JSON array in `text`, as slices of it.
fn json_array_objects(text: &str) -> Vec<&str> {
    let b = text.as_bytes();
    let (mut out, mut depth, mut start, mut i) = (Vec::new(), 0i32, 0usize, 0usize);
    while i < b.len() {
        match b[i] {
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
            }
            b'{' => {
                if depth == 1 {
                    start = i;
                }
                depth += 1;
            }
            b'[' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 1 {
                    out.push(&text[start..=i]);
                }
            }
            b']' => depth -= 1,
            _ => {}
        }
        i += 1;
    }
    out
}

/// The boolean value of `"key"` in the top-level object `obj` (`None` if absent or not a bool).
fn json_top_bool(obj: &str, key: &str) -> Option<bool> {
    let b = obj.as_bytes();
    let (mut i, mut depth) = (0usize, 0i32);
    while i < b.len() {
        match b[i] {
            b'{' | b'[' => depth += 1,
            b'}' | b']' => depth -= 1,
            b'"' => {
                let start = i + 1;
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
                if depth == 1 && obj.get(start..i) == Some(key) {
                    let rest = obj.get(i + 1..)?.trim_start().strip_prefix(':')?.trim_start();
                    return if rest.starts_with("true") {
                        Some(true)
                    } else if rest.starts_with("false") {
                        Some(false)
                    } else {
                        None
                    };
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// Whether version `a` is newer than `b`, compared the SemVer way: `1.10.0` > `1.9.3`, and
/// a release beats its own preview (`1.2.0` > `1.2.0-preview.6`), previews compare their
/// dot-separated identifiers (numbers numerically: `preview.10` > `preview.6`).
pub fn newer(a: &str, b: &str) -> bool {
    version_cmp(a, b) == std::cmp::Ordering::Greater
}

fn version_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    // Split into numeric core and prerelease; build metadata (`+...`) is ignored.
    fn split(v: &str) -> ([u64; 3], Option<&str>) {
        let v = v.trim().trim_start_matches(['v', 'V']);
        let v = v.split('+').next().unwrap_or("");
        let (core, pre) = match v.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (v, None),
        };
        let mut nums = core.split('.').map(|p| p.parse::<u64>().unwrap_or(0));
        let core = [nums.next().unwrap_or(0), nums.next().unwrap_or(0), nums.next().unwrap_or(0)];
        (core, pre.filter(|p| !p.is_empty()))
    }
    let ((ca, pa), (cb, pb)) = (split(a), split(b));
    ca.cmp(&cb).then_with(|| match (pa, pb) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater, // a release is newer than its preview
        (Some(_), None) => Ordering::Less,
        (Some(pa), Some(pb)) => {
            let (mut ia, mut ib) = (pa.split('.'), pb.split('.'));
            loop {
                match (ia.next(), ib.next()) {
                    (None, None) => return Ordering::Equal,
                    (None, Some(_)) => return Ordering::Less, // fewer fields = lower
                    (Some(_), None) => return Ordering::Greater,
                    (Some(x), Some(y)) => {
                        let ord = match (x.parse::<u64>(), y.parse::<u64>()) {
                            (Ok(x), Ok(y)) => x.cmp(&y),
                            (Ok(_), Err(_)) => Ordering::Less, // numbers sort before words
                            (Err(_), Ok(_)) => Ordering::Greater,
                            (Err(_), Err(_)) => x.cmp(y),
                        };
                        if ord != Ordering::Equal {
                            return ord;
                        }
                    }
                }
            }
        }
    })
}

/// The SHA-256 the release notes name (a 64-digit hex word after "SHA-256").
fn find_sha256(notes: &str) -> Option<String> {
    let at = notes.find("SHA-256")?;
    notes[at..]
        .split(|c: char| !c.is_ascii_hexdigit())
        .find(|w| w.len() == 64)
        .map(|w| w.to_ascii_lowercase())
}

/// Download the new exe and check it against the SHA-256 in the release notes; the checked
/// file is saved in the temp folder. Nothing is saved when anything does not match.
pub fn download(info: &UpdateInfo) -> Result<PathBuf, String> {
    let expected = info.sha256.clone().ok_or(tr("die Release-Notizen nennen keine Prüfsumme", "the release notes give no checksum"))?;
    let (host, path) = split_url(&info.url).ok_or(tr("ungültige Adresse", "invalid address"))?;
    let data = http_get(&host, &path)?;
    let got = hex(&sha256(&data));
    if got != expected {
        return Err(format!("{} ({got})", tr("Prüfsumme stimmt nicht", "checksum does not match")));
    }
    let file: PathBuf = std::env::temp_dir().join(format!("Windmuehle-{}.exe", file_safe(&info.version)));
    std::fs::write(&file, &data).map_err(|e| format!("{}: {e}", file.display()))?;
    Ok(file)
}

/// [`download`] on a helper thread; `done` gets the checked file or the error (on that thread).
pub fn download_in_background(info: UpdateInfo, done: impl FnOnce(Result<PathBuf, String>) + Send + 'static) {
    let _ = std::thread::Builder::new().name("update-download".into()).spawn(move || done(download(&info)));
}

/// Start the downloaded exe with `--aktualisieren`: it stops the wallpaper and the cat, installs
/// itself over the old version and starts the wallpaper again.
pub fn start_installer(file: &std::path::Path) -> Result<(), String> {
    std::process::Command::new(file).arg("--aktualisieren").spawn().map(|_| ()).map_err(|e| format!("{}: {e}", file.display()))
}

/// The version as part of a file name: only letters, digits, dots and dashes (it comes from the
/// release's tag, so it must not be able to name another folder).
fn file_safe(version: &str) -> String {
    let s: String = version.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-')).collect();
    let s = s.trim_matches('.').to_string();
    if s.is_empty() { "neu".into() } else { s }
}

/// Run by the downloaded exe: wait for the old wallpaper to end, install over it, start.
pub fn finish_update() {
    std::thread::sleep(std::time::Duration::from_millis(800));
    install::stop_wallpaper();
    match install::install() {
        Ok(exe) => {
            let _ = install::start_wallpaper(&exe);
        }
        Err(e) => {
            crate::app::message_box(&format!("{}
{e}", tr("Das Update ging nicht:", "The update failed:")), true);
            // The version installed before keeps running.
            if install::installed_exe().exists() {
                let _ = install::start_wallpaper(&install::installed_exe());
            }
        }
    }
}

fn split_url(url: &str) -> Option<(String, String)> {
    let rest = url.strip_prefix("https://")?;
    let slash = rest.find('/')?;
    Some((rest[..slash].to_string(), rest[slash..].to_string()))
}

/// HTTPS GET with WinHTTP (follows redirects). The body, if the status is 200.
fn http_get(host: &str, path: &str) -> Result<Vec<u8>, String> {
    unsafe {
        let session = WinHttpOpen(wide("Windmuehle-Updater").as_ptr(), 0, std::ptr::null(), std::ptr::null(), 0);
        if session == 0 {
            return Err(tr("WinHTTP nicht verfügbar", "WinHTTP not available").into());
        }
        WinHttpSetTimeouts(session, 10_000, 10_000, 10_000, 30_000);
        let result = (|| {
            let connect = WinHttpConnect(session, wide(host).as_ptr(), 443, 0);
            if connect == 0 {
                return Err(format!("{} {host}", tr("keine Verbindung zu", "no connection to")));
            }
            let any = wide("*/*");
            let accept = [any.as_ptr(), std::ptr::null()];
            let request = WinHttpOpenRequest(connect, wide("GET").as_ptr(), wide(path).as_ptr(), std::ptr::null(), std::ptr::null(), accept.as_ptr(), 0x0080_0000);
            let r = (|| {
                if request == 0 {
                    return Err(tr("Anfrage fehlgeschlagen", "request failed").to_string());
                }
                let headers = wide("Accept: application/vnd.github+json\r\n");
                if WinHttpSendRequest(request, headers.as_ptr(), u32::MAX, std::ptr::null(), 0, 0, 0) == 0 || WinHttpReceiveResponse(request, std::ptr::null_mut()) == 0 {
                    return Err(format!("{host} {}", tr("antwortet nicht", "does not answer")));
                }
                let mut status = 0u32;
                let mut len = 4u32;
                // WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER
                WinHttpQueryHeaders(request, 19 | 0x2000_0000, std::ptr::null(), &mut status as *mut u32 as *mut std::ffi::c_void, &mut len, std::ptr::null_mut());
                if status != 200 {
                    return Err(format!("HTTP {status}"));
                }
                let mut body = Vec::new();
                loop {
                    let mut avail = 0u32;
                    if WinHttpQueryDataAvailable(request, &mut avail) == 0 || avail == 0 {
                        break;
                    }
                    let start = body.len();
                    body.resize(start + avail as usize, 0);
                    let mut read = 0u32;
                    if WinHttpReadData(request, body[start..].as_mut_ptr() as *mut std::ffi::c_void, avail, &mut read) == 0 {
                        return Err(tr("Lesen fehlgeschlagen", "reading failed").into());
                    }
                    body.truncate(start + read as usize);
                    if body.len() > 64 << 20 {
                        return Err(tr("Antwort zu groß", "reply too large").into());
                    }
                }
                Ok(body)
            })();
            if request != 0 {
                WinHttpCloseHandle(request);
            }
            WinHttpCloseHandle(connect);
            r
        })();
        WinHttpCloseHandle(session);
        result
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// SHA-256 (FIPS 180-4).
pub fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7,
        0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147,
        0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819,
        0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208,
        0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let mut msg = data.to_vec();
    let bits = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bits.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes(chunk[i * 4..i * 4 + 4].try_into().unwrap());
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7].wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let t2 = s0.wrapping_add(maj);
            v = [t1.wrapping_add(t2), v[0], v[1], v[2], v[3].wrapping_add(t1), v[4], v[5], v[6]];
        }
        for (a, b) in h.iter_mut().zip(v) {
            *a = a.wrapping_add(b);
        }
    }
    let mut out = [0u8; 32];
    for (i, v) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&v.to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_repository_is_found_under_either_name() {
        let mut asked = Vec::new();
        let renamed = from_either_name(LATEST, |p| {
            asked.push(p.to_string());
            Ok(b"new".to_vec())
        });
        assert_eq!(renamed.unwrap(), b"new");
        assert_eq!(asked, ["/repos/TeaAge/live-desktop-wallpaper/releases/latest"]);

        let before = from_either_name(LATEST, |p| if p.contains("/windmill/") { Ok(b"old".to_vec()) } else { Err("HTTP 404".into()) });
        assert_eq!(before.unwrap(), b"old");

        assert_eq!(from_either_name(LIST, |_| Err("offline".into())), Err("offline".to_string()));
    }

    #[test]
    fn sha256_known_values() {
        assert_eq!(hex(&sha256(b"")), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(hex(&sha256(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let long = vec![b'a'; 1000];
        assert_eq!(hex(&sha256(&long)), "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3");
    }

    /// Asks the real GitHub API (run with `--ignored`).
    #[test]
    #[ignore]
    fn live_latest_release() {
        let info = latest(false).expect("GitHub");
        assert!(info.url.ends_with("/Windmuehle.exe"), "{}", info.url);
        assert!(info.sha256.as_ref().is_some_and(|h| h.len() == 64), "{:?}", info.sha256);
        println!("{info:?}");
    }

    /// Downloads the latest exe (redirect to GitHub's file host) and checks its SHA-256.
    #[test]
    #[ignore]
    fn live_newest_release_with_previews() {
        let stable = latest(false).expect("GitHub");
        let any = latest(true).expect("GitHub");
        assert!(!newer(&stable.version, &any.version), "{} vs {}", stable.version, any.version);
        assert!(any.url.ends_with("/Windmuehle.exe"), "{}", any.url);
        assert!(any.sha256.is_some(), "the newest release names its checksum");
    }

    #[test]
    #[ignore]
    fn live_download_matches_checksum() {
        let info = latest(false).expect("GitHub");
        let (host, path) = split_url(&info.url).unwrap();
        let data = http_get(&host, &path).expect("download");
        assert_eq!(Some(hex(&sha256(&data))), info.sha256);
    }

    #[test]
    fn a_running_wallpaper_looks_again_twice_a_day() {
        let now = 1_800_000_000;
        assert!(!due_after(true, now - RECHECK_SECS + 1, now, RECHECK_SECS));
        assert!(due_after(true, now - RECHECK_SECS, now, RECHECK_SECS));
        assert!(!due_after(false, 0, now, RECHECK_SECS), "switched off: never");
    }

    #[test]
    fn the_notice_comes_once_per_version() {
        assert!(should_notify("", "1.3.0"));
        assert!(!should_notify("1.3.0", "1.3.0"));
        assert!(should_notify("1.3.0", "1.3.1"));
    }

    #[test]
    fn metered_connections_are_recognised() {
        assert!(!metered_hint(0, false, false), "unknown");
        assert!(!metered_hint(1, false, false), "unrestricted");
        assert!(metered_hint(2, false, false), "fixed data plan");
        assert!(metered_hint(3, false, false), "variable (pay per use)");
        assert!(metered_hint(1, true, false), "over the limit");
        assert!(metered_hint(1, false, true), "roaming");
    }

    #[test]
    fn the_temp_file_name_cannot_leave_the_temp_folder() {
        assert_eq!(file_safe("1.3.0-preview.1"), "1.3.0-preview.1");
        assert_eq!(file_safe("../../evil"), "evil");
        assert_eq!(file_safe(r"1.2\..\x"), "1.2..x");
        assert_eq!(file_safe(r"C:\Windows\x"), "CWindowsx");
        assert_eq!(file_safe(""), "neu");
    }

    #[test]
    fn due_when_enabled_and_interval_passed() {
        let now = 1_800_000_000;
        // Switched off: never, whatever the last check was.
        assert!(!due_at(false, 0, now));
        assert!(!due_at(false, now - 10 * 3600, now));
        // Switched on, but the last check was just now (quick restart): not due.
        assert!(!due_at(true, now, now));
        assert!(!due_at(true, now - 60, now));
        assert!(!due_at(true, now - MIN_CHECK_INTERVAL_SECS + 1, now));
        // Interval passed: due, also for a check from days ago or never.
        assert!(due_at(true, now - MIN_CHECK_INTERVAL_SECS, now));
        assert!(due_at(true, now - 3 * 24 * 3600, now));
        assert!(due_at(true, 0, now));
        // A last check in the future (clock set back) is not due yet and does not panic.
        assert!(!due_at(true, now + 5, now));
    }

    #[test]
    fn version_newer_same_older() {
        assert!(newer("1.2.1", "1.2.0"));
        assert!(!newer("1.2.0", "1.2.1"));
        assert!(!newer("1.2.0", "1.2.0"));
        assert!(newer("1.2.0", "1.2.0-preview.8"));
        assert!(!newer("1.2.0-preview.8", "1.2.0"));
        assert!(!newer("1.2.0-preview.8", "1.2.0-preview.8"));
        assert!(newer("1.2.0-preview.8", "1.1.0"));
        assert!(!newer("1.1.0", "1.2.0-preview.8"));
    }

    #[test]
    fn semver_comparison_with_previews() {
        assert!(newer("1.2.0", "1.2.0-preview.6"));
        assert!(!newer("1.2.0-preview.6", "1.2.0"));
        assert!(newer("1.2.0-preview.10", "1.2.0-preview.6"));
        assert!(!newer("1.2.0-preview.6", "1.2.0-preview.10"));
        assert!(!newer("1.2.0-preview.6", "1.2.0-preview.6"));
        assert!(newer("1.2.1-preview.1", "1.2.0"));
        assert!(newer("1.3.0", "1.2.9-preview.3"));
        assert!(newer("v1.2.0", "1.2.0-preview.6"));
        assert!(!newer("1.2.0+build5", "1.2.0"));
        assert!(newer("1.2.0-preview.2", "1.2.0-preview"));
        assert!(newer("1.2.0-rc.1", "1.2.0-preview.9"));
    }

    /// A release list as GitHub sends it (newest first), with a draft and a body that has braces.
    const RELEASES: &str = r#"[
      {"tag_name": "v1.2.2-preview.1", "draft": true, "prerelease": true, "body": "{ not a [release] }", "assets": []},
      {"tag_name": "v1.2.1-preview.2", "draft": false, "prerelease": true, "body": "say \"}\" here", "assets": [{"browser_download_url": "https://github.com/TeaAge/windmill/releases/download/v1.2.1-preview.2/Windmuehle.exe"}]},
      {"tag_name": "v1.2.1-preview.1", "draft": false, "prerelease": true, "assets": []},
      {"tag_name": "v1.2.0", "draft": false, "prerelease": false, "assets": []}
    ]"#;

    #[test]
    fn picks_newest_prerelease_and_skips_drafts() {
        let picked = pick_newest(RELEASES).expect("a release");
        assert_eq!(json_top_string(picked, "tag_name").as_deref(), Some("v1.2.1-preview.2"));
        // The object is complete: its asset is still found by the parser.
        assert!(picked.contains("Windmuehle.exe"));
        assert_eq!(json_top_bool(picked, "draft"), Some(false));
    }

    #[test]
    fn picks_stable_over_older_previews_and_nothing_from_drafts_only() {
        let list = r#"[{"tag_name": "v1.2.0", "draft": false}, {"tag_name": "v1.2.0-preview.9", "draft": false}, {"tag_name": "v9.9.9", "draft": true}]"#;
        let picked = pick_newest(list).expect("a release");
        assert_eq!(json_top_string(picked, "tag_name").as_deref(), Some("v1.2.0"));
        assert_eq!(pick_newest(r#"[{"tag_name": "v2.0.0", "draft": true}]"#), None);
        assert_eq!(pick_newest("[]"), None);
        assert_eq!(pick_newest("garbage"), None);
    }

    #[test]
    fn splits_the_release_array_into_objects() {
        let objects = json_array_objects(RELEASES);
        assert_eq!(objects.len(), 4);
        assert!(objects.iter().all(|o| o.starts_with('{') && o.ends_with('}')));
        assert_eq!(json_top_string(objects[1], "tag_name").as_deref(), Some("v1.2.1-preview.2"));
        assert_eq!(json_top_string(objects[1], "body").as_deref(), Some("say \"}\" here"));
    }

    #[test]
    fn versions_and_checksums_from_notes() {
        assert!(newer("1.2.0", "1.1.0"));
        assert!(newer("1.10.0", "1.9.9"));
        assert!(!newer("1.1.0", "1.1.0"));
        let notes = "SHA-256 von `Windmuehle.exe`: `329AB9E12B7C73458DDA97A9709235E050873D65F744D970E24D79C366E14E33`";
        assert_eq!(find_sha256(notes).as_deref(), Some("329ab9e12b7c73458dda97a9709235e050873d65f744d970e24d79c366e14e33"));
        assert_eq!(split_url("https://github.com/a/b").unwrap(), ("github.com".to_string(), "/a/b".to_string()));
    }
}
