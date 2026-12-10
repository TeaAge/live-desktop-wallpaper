//! The Linux side of her paw on the mouse pointer: what the system can tell about whether the
//! pointer may be touched ([`facts`]), and the one call that moves it ([`put`]). The decision
//! itself is `windmill_cat::pointer::may_push`. A question that gets no answer counts against
//! the push, as on Windows.
//!
//! Nothing here sends a click or a key.
//!
//! What cannot be found out: screen sharing through the desktop portal (a camera or microphone
//! in use stands in for a call), and remote control by programs that do not show up as one of
//! the known servers. On Wayland the pointer belongs to the compositor: she never pushes it there.

use windmill_cat::pointer::{Facts, Hand};
use windmill_cat::world::Rect;
use x11rb::protocol::xproto::{ConnectionExt as _, EventMask, GrabMode, GrabStatus};

use super::{display, round_trip};

const BUTTONS: u16 = 0x1F00;

/// Any mouse button is down, asked now.
fn any_button() -> bool {
    let Ok(x) = display() else { return false };
    let reply = x.conn().query_pointer(x.root()).ok().and_then(|c| c.reply().ok());
    round_trip();
    reply.is_some_and(|p| u16::from(p.mask) & BUTTONS != 0)
}

/// The screen the pointer is on, and its scaling (1 = 100 %).
fn screen_at(p: (i32, i32)) -> Option<(Rect, f32)> {
    let x = display().ok()?;
    let (px, py) = (p.0 as f32, p.1 as f32);
    super::screens(&x).into_iter().find(|s| px >= s.rect.l && px < s.rect.r && py >= s.rect.t && py < s.rect.b).map(|s| (s.rect, s.dpi / 96.0))
}

/// What her paw sees in this frame.
pub fn look(pointer: (i32, i32), since_key: f32) -> Hand {
    let scale = screen_at(pointer).map_or(1.0, |s| s.1);
    // The buttons as the shell saw them this frame: no second question to the server.
    Hand { pointer, button: super::buttons() & BUTTONS != 0, since_key, scale }
}

/// The screen the pointer is on; an empty one (which allows no push) if there is none.
pub fn area(p: (i32, i32)) -> Rect {
    screen_at(p).map_or(Rect { l: 0.0, t: 0.0, r: 0.0, b: 0.0 }, |s| s.0)
}

/// Move the pointer. Only for the positions `windmill_cat::pointer::Paw` hands out.
pub fn put(p: (i32, i32)) {
    let Ok(x) = display() else { return };
    let (Ok(px), Ok(py)) = (i16::try_from(p.0), i16::try_from(p.1)) else { return };
    let _ = x.conn().warp_pointer(x11rb::NONE, x.root(), 0, 0, 0, 0, px, py);
    x.flush();
}

/// Everything the system can tell, asked at the moment her paw meets the pointer. The pointer's
/// speed and the time since the last push are filled in by `Paw::strike`. `fullscreen`: any
/// screen is filled by a program (see `DeskWatch::anything_fills_a_screen`), or nobody is there.
pub fn facts(enabled: bool, fullscreen: bool, since_key: f32, explainable: bool) -> Facts {
    let programs = programs();
    Facts {
        enabled,
        button: any_button(),
        since_key,
        fullscreen,
        interruptible: accepts_interruptions(),
        remote: remote(&programs),
        on_air: on_air(),
        pointer_free: pointer_free(),
        assistive: assistive(&programs),
        explainable,
        ..Facts::default()
    }
}

/// Whether the session runs on Wayland (the X server is only XWayland).
fn wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var("XDG_SESSION_TYPE").is_ok_and(|t| t == "wayland")
}

fn gsetting_on(schema: &str, key: &str) -> bool {
    crate::linux::settings_window::gsetting(schema, key) == "true"
}

/// Not in "do not disturb" (GNOME's switch; elsewhere nobody asks).
fn accepts_interruptions() -> bool {
    crate::linux::settings_window::gsetting("org.gnome.desktop.notifications", "show-banners") != "false"
}

/// The names of the programs running now.
fn programs() -> Vec<String> {
    let Ok(dir) = std::fs::read_dir("/proc") else { return Vec::new() };
    dir.flatten()
        .filter(|e| e.file_name().to_str().is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit())))
        .filter_map(|e| std::fs::read_to_string(e.path().join("comm")).ok())
        .map(|n| n.trim().to_string())
        .collect()
}

/// A session over the network, or one that a screen-sharing server shows to someone else.
fn remote(programs: &[String]) -> bool {
    const SERVERS: [&str; 7] = ["x11vnc", "x0vncserver", "Xvnc", "krfb", "vino-server", "xrdp", "rustdesk"];
    let over_network = ["SSH_CONNECTION", "SSH_CLIENT", "XRDP_SESSION"].iter().any(|v| std::env::var_os(v).is_some());
    // A display on another host (`host:0`) is drawn somewhere else.
    let elsewhere = std::env::var("DISPLAY").is_ok_and(|d| !d.starts_with(':') && !d.starts_with("unix:"));
    over_network || elsewhere || programs.iter().any(|p| SERVERS.contains(&p.as_str()))
}

/// A camera or a microphone is in use: a process of this user holds a video device, or a sound
/// device for recording, open. Where /proc cannot be read, the answer is yes.
fn on_air() -> bool {
    let Ok(dir) = std::fs::read_dir("/proc") else { return true };
    dir.flatten().filter(|e| e.file_name().to_str().is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()))).any(|process| {
        let Ok(fds) = std::fs::read_dir(process.path().join("fd")) else { return false };
        fds.flatten().any(|fd| {
            let Ok(target) = std::fs::read_link(fd.path()) else { return false };
            let Some(t) = target.to_str() else { return false };
            t.starts_with("/dev/video") || t.strip_prefix("/dev/snd/pcm").is_some_and(|rest| rest.ends_with('c'))
        })
    })
}

/// The pointer belongs to nobody in particular: no menu, game or drag holds it (they grab it,
/// so a grab of ours fails), and the session is not Wayland, where it is not ours to move.
fn pointer_free() -> bool {
    if wayland() {
        return false;
    }
    let Ok(x) = display() else { return false };
    let conn = x.conn();
    let grab = conn.grab_pointer(false, x.root(), EventMask::NO_EVENT, GrabMode::ASYNC, GrabMode::ASYNC, x11rb::NONE, x11rb::NONE, x11rb::CURRENT_TIME);
    let status = grab.ok().and_then(|c| c.reply().ok()).map(|r| r.status);
    round_trip();
    if status == Some(GrabStatus::SUCCESS) {
        let _ = conn.ungrab_pointer(x11rb::CURRENT_TIME);
        x.flush();
        return true;
    }
    false
}

/// A screen reader or "mouse keys" is on: then the pointer is somebody's careful work.
fn assistive(programs: &[String]) -> bool {
    gsetting_on("org.gnome.desktop.a11y.applications", "screen-reader-enabled")
        || gsetting_on("org.gnome.desktop.a11y.keyboard", "mousekeys-enable")
        || programs.iter().any(|p| p == "orca")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only asks; nothing is moved. By hand: `cargo test what_linux_says -- --ignored --nocapture`.
    #[test]
    #[ignore = "depends on the desktop it runs on"]
    fn what_linux_says() {
        let filled = super::super::DeskWatch::new(1.0, false).anything_fills_a_screen();
        println!("{:#?}", facts(true, filled, 600.0, true));
    }

    #[test]
    fn a_running_process_is_found() {
        assert!(!programs().is_empty());
    }
}
