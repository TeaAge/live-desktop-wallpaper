//! The desktop cat: her own process (`Windmuehle.exe --katze`), independent of the wallpaper.
//!
//! Everything about the cat herself (body, behaviour, mood, drawing) lives in the
//! `windmill-cat` crate. Her host, the part that connects her to the desktop (her windows,
//! the map of windows and monitors she walks on, the pointer, the tray menu, sound, her
//! memory and the optional AI), is [`host`] and the files next to it, the same on every
//! system.
//!
//! The system itself is reached through `sys`: `katze/windows/` or `katze/linux/`. Both offer
//! the same names with the same signatures, so the host is compiled against whichever one is
//! there, without traits or dynamic dispatch. A new feature of the cat goes into the shared
//! files; a platform module only grows when the feature needs a new kind of system call.

pub mod config;
pub mod json;

#[cfg(any(windows, target_os = "linux"))]
mod bubble;
#[cfg(any(windows, target_os = "linux"))]
mod dragon;
#[cfg(any(windows, target_os = "linux"))]
mod elements;
#[cfg(any(windows, target_os = "linux"))]
mod host;
#[cfg(any(windows, target_os = "linux"))]
mod ki;
#[cfg(any(windows, target_os = "linux"))]
mod slide;
mod trees;

#[cfg(windows)]
#[path = "windows/mod.rs"]
mod sys;
#[cfg(target_os = "linux")]
#[path = "linux/mod.rs"]
mod sys;

/// The command-line switch that starts her process.
pub const ARG: &str = "--katze";

#[cfg(any(windows, target_os = "linux"))]
pub use host::{character_label, run, set_wanted, wanted};
/// What the settings window can ask the running cat to do (the ids of her menu entries), and the
/// words she uses before a stage of the AI is switched on.
#[cfg(windows)]
pub use host::{ID_BALL, ID_BOX, ID_CALL, ID_FEATHER, ID_GUEST_NOW, ID_HIDE, ID_LASER, ID_MOUSE, ID_STOP_PLAY, ID_TREAT};
#[cfg(windows)]
pub use ki::{consent_cloud, consent_local, consent_vision, ID_TALK};
#[cfg(windows)]
pub use sys::{command, call, dismiss, game_in_front, is_embedded_here, open_menu, run_embedded, running, start, stop, take_note, uninstall};

/// The tray icon: a cat's head in her coat colour, with ears and two eyes.
/// `size`×`size` pixels, BGRA with straight alpha (like the windmill icon).
pub fn icon_bgra(size: usize, rgb: [u8; 3]) -> Vec<u8> {
    let s = size.max(16);
    let k = s as f32 / 32.0;
    let cover = |d: f32| (0.5 - d).clamp(0.0, 1.0);
    let base = [rgb[0] as f32 / 255.0, rgb[1] as f32 / 255.0, rgb[2] as f32 / 255.0];
    let lum = 0.3 * base[0] + 0.59 * base[1] + 0.11 * base[2];
    // A dark cat gets a light outline so she stays visible on a dark taskbar.
    let rim = if lum < 0.3 { [0.85, 0.85, 0.85] } else { [0.12, 0.1, 0.1] };
    let eye = if lum < 0.3 { [0.95, 0.8, 0.25] } else { [0.12, 0.1, 0.08] };
    let pink = [0.93, 0.6, 0.62];
    // Signed distance of a triangle (an ear), points in 32-px units.
    let tri = |p: (f32, f32), a: (f32, f32), b: (f32, f32), c: (f32, f32)| -> f32 {
        let edge = |p: (f32, f32), a: (f32, f32), b: (f32, f32)| {
            let (ex, ey) = (b.0 - a.0, b.1 - a.1);
            let (wx, wy) = (p.0 - a.0, p.1 - a.1);
            let t = ((wx * ex + wy * ey) / (ex * ex + ey * ey)).clamp(0.0, 1.0);
            let (dx, dy) = (wx - ex * t, wy - ey * t);
            (dx * dx + dy * dy, ex * wy - ey * wx)
        };
        let (d1, s1) = edge(p, a, b);
        let (d2, s2) = edge(p, b, c);
        let (d3, s3) = edge(p, c, a);
        let d = d1.min(d2).min(d3).sqrt();
        let inside = (s1 >= 0.0 && s2 >= 0.0 && s3 >= 0.0) || (s1 <= 0.0 && s2 <= 0.0 && s3 <= 0.0);
        if inside {
            -d
        } else {
            d
        }
    };
    let mut out = Vec::with_capacity(s * s * 4);
    for y in 0..s {
        for x in 0..s {
            // In 32-px units.
            let (px, py) = ((x as f32 + 0.5) / k, (y as f32 + 0.5) / k);
            let head = ((px - 16.0) / 13.0).hypot((py - 18.5) / 11.0) * 11.5 - 11.5;
            let ear_l = tri((px, py), (3.5, 15.0), (6.0, 2.5), (14.0, 9.0));
            let ear_r = tri((px, py), (28.5, 15.0), (18.0, 9.0), (26.0, 2.5));
            let shape = head.min(ear_l).min(ear_r);
            // Distances are in 32-px units; coverage wants pixels.
            let a = cover(shape * k);
            if a <= 0.0 {
                out.extend_from_slice(&[0, 0, 0, 0]);
                continue;
            }
            let mut c = base;
            let mix = |c: &mut [f32; 3], to: [f32; 3], t: f32| {
                for i in 0..3 {
                    c[i] += (to[i] - c[i]) * t;
                }
            };
            // Inner ears.
            let in_l = tri((px, py), (6.5, 13.0), (7.5, 6.0), (12.0, 10.0));
            let in_r = tri((px, py), (25.5, 13.0), (20.0, 10.0), (24.5, 6.0));
            mix(&mut c, pink, cover(in_l.min(in_r) * k) * 0.8);
            // Eyes: almonds, slightly slanted.
            for (ex, dir) in [(11.0f32, 1.0f32), (21.0, -1.0)] {
                let (dx, dy) = (px - ex, py - 18.0 + (px - ex) * 0.15 * dir);
                let d = (dx / 2.6).hypot(dy / 1.6) * 1.6 - 1.6;
                mix(&mut c, eye, cover(d * k));
            }
            // Nose.
            let nose = tri((px, py), (14.3, 22.0), (17.7, 22.0), (16.0, 24.0));
            mix(&mut c, pink, cover(nose * k));
            // Outline.
            let edge = (1.0 - (shape * k + 0.9).abs() / 0.9).clamp(0.0, 1.0);
            mix(&mut c, rim, edge * 0.8);
            let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            out.extend_from_slice(&[b(c[2]), b(c[1]), b(c[0]), b(a)]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_is_a_head_with_a_clear_background() {
        let s = 32;
        let px = icon_bgra(s, [150, 122, 88]);
        assert_eq!(px.len(), s * s * 4);
        let alpha = |x: usize, y: usize| px[(y * s + x) * 4 + 3];
        assert_eq!(alpha(0, 0), 0, "corner is transparent");
        assert_eq!(alpha(16, 31), 0, "below the chin is transparent");
        assert_eq!(alpha(16, 16), 255, "the face is solid");
        assert!(alpha(6, 5) > 128, "left ear");
        assert!(alpha(26, 5) > 128, "right ear");
        assert!(alpha(16, 4) < 64, "gap between the ears");
    }
}
