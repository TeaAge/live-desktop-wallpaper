//! Frame pacing shared by the Windows and the Linux engine: when a scene wants its next frame,
//! how the frame rate settings limit it, and the curve of the crossfade between wallpapers.

use std::time::{Duration, Instant};

/// When a scene wants its next frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pace {
    /// Continuous animation at up to this many frames per second (0 = monitor rate).
    Vsync(u32),
    /// Nothing until then (GIF frames).
    At(Instant),
    /// Only on request (still image).
    Idle,
}

/// Shortest time between two presents for scenes with their own time (video, GIF), or None when
/// no cap applies: the frame rate setting (0 = none) and the half rate on battery. A medium
/// with `media_fps` that is not faster than the cap is left alone (None), so its pacing
/// (vertical blank phase lock) stays exactly as without a cap. A tenth is taken off the
/// interval, or timer jitter would drop every other frame of a medium at the cap.
pub fn timed_min_interval(setting_fps: u32, refresh: u32, battery_half: bool, media_fps: Option<f64>) -> Option<Duration> {
    if setting_fps == 0 && !battery_half {
        return None;
    }
    let limit = if setting_fps == 0 { refresh } else { setting_fps.min(refresh) }.max(1);
    let cap = if battery_half { (limit / 2).max(5) } else { limit };
    if media_fps.is_some_and(|m| m <= cap as f64 * 1.03) {
        return None;
    }
    Some(Duration::from_secs_f64(0.9 / cap as f64))
}

/// How opaque the old wallpaper still is at `t` (0..1) of the crossfade: a smooth step down.
pub fn fade_alpha(t: f32) -> f32 {
    1.0 - t * t * (3.0 - 2.0 * t)
}
