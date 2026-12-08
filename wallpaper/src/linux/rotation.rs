//! Which wallpaper each screen shows (owned by the playlist package of issue #9): monitor modes
//! (setting `monitore`), playlist, shuffle, schedule and folder slide shows.
//!
//! Done: every monitor the same, each its own (`hintergrund_2`...), spanned, and a folder shows
//! its first file. NOT WRITTEN YET: playlist, shuffle, schedule and the slide show timer; the
//! Windows rules are `App::desired`, `advance_rotations` and `playlist_start` in `app.rs`.
//!
//! The engine calls [`Rotation::shows`] for every screen at the start, after settings changed,
//! after [`Rotation::next`] and when [`Rotation::deadline`] passed, and switches (with the
//! crossfade) the screens whose answer changed.

use std::path::Path;
use std::time::Instant;

use windmill_cat::world::Rect;

use crate::library;
use crate::settings::Settings;

/// One window of the wallpaper.
#[derive(Clone, Debug, PartialEq)]
pub struct Placement {
    /// What it covers, in screen coordinates.
    pub rect: Rect,
    /// The monitors inside it (one, or all when spanned).
    pub monitors: Vec<Rect>,
}

/// The windows for these monitors: one each, or one over all of them (`monitore = spannen`).
pub fn layout(settings: &Settings, monitors: &[Rect]) -> Vec<Placement> {
    if settings.monitor_mode == 2 && !monitors.is_empty() {
        let all = monitors.iter().skip(1).fold(monitors[0], |a, m| Rect::new(a.l.min(m.l), a.t.min(m.t), a.r.max(m.r), a.b.max(m.b)));
        return vec![Placement { rect: all, monitors: monitors.to_vec() }];
    }
    monitors.iter().map(|&m| Placement { rect: m, monitors: vec![m] }).collect()
}

/// The state of playlist and slide shows.
pub struct Rotation {}

impl Rotation {
    pub fn new(_settings: &Settings) -> Rotation {
        Rotation {}
    }

    pub fn settings_changed(&mut self, _old: &Settings, _new: &Settings) {}

    /// What screen `screen` shows now: a built-in name or a file. A folder is resolved to one of
    /// its files; an empty one is returned as it is (the engine reports it).
    pub fn shows(&mut self, settings: &Settings, screen: usize) -> String {
        let value = if settings.monitor_mode == 1 { settings.wallpaper_for(screen) } else { &settings.wallpaper };
        match value.strip_prefix(library::FOLDER_PREFIX) {
            Some(dir) => library::folder_items(Path::new(dir)).into_iter().next().unwrap_or_else(|| value.to_string()),
            None => value.to_string(),
        }
    }

    /// The user asked for the next wallpaper.
    pub fn next(&mut self, _settings: &Settings) {}

    /// When `shows` may answer differently without anything else happening (None: never).
    pub fn deadline(&self) -> Option<Instant> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_monitor_its_own_window_or_one_over_all() {
        let monitors = [Rect::new(0.0, 0.0, 1920.0, 1080.0), Rect::new(1920.0, -200.0, 3200.0, 824.0)];
        let each = layout(&Settings::default(), &monitors);
        assert_eq!(each.iter().map(|p| p.rect).collect::<Vec<_>>(), monitors);
        let spanned = layout(&Settings { monitor_mode: 2, ..Settings::default() }, &monitors);
        assert_eq!(spanned, [Placement { rect: Rect::new(0.0, -200.0, 3200.0, 1080.0), monitors: monitors.to_vec() }]);
    }

    #[test]
    fn the_monitor_mode_picks_the_setting() {
        let mut s = Settings { wallpaper: "windmuehle".into(), monitor_wallpapers: vec!["/a/b.png".into()], ..Settings::default() };
        let mut r = Rotation::new(&s);
        assert_eq!((r.shows(&s, 0), r.shows(&s, 1)), ("windmuehle".to_string(), "windmuehle".to_string()));
        s.monitor_mode = 1;
        assert_eq!((r.shows(&s, 0), r.shows(&s, 1), r.shows(&s, 2)), ("windmuehle".to_string(), "/a/b.png".to_string(), "windmuehle".to_string()));
        s.wallpaper = "ordner:/nowhere/at/all".into();
        assert_eq!(r.shows(&s, 0), "ordner:/nowhere/at/all");
    }
}
