//! Which wallpaper each screen shows (owned by the playlist package of issue #9): monitor modes
//! (setting `monitore`), playlist, shuffle, schedule and folder slide shows.
//!
//! The rules are the ones of the Windows engine ([`crate::rotate`]); here are their timers.
//!
//! The engine calls [`Rotation::shows`] for every screen at the start, after settings changed,
//! after [`Rotation::next`] and when [`Rotation::deadline`] passed, and switches (with the
//! crossfade) the screens whose answer changed. [`Rotation::keep`] says how many screens exist.

use std::path::Path;
use std::time::{Duration, Instant};

use windmill_cat::world::Rect;

use crate::library;
use crate::rotate;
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

/// The folder slide show of one screen.
#[derive(Default)]
struct Folder {
    /// The setting value (`ordner:...`) this belongs to; empty: no slide show.
    dir: String,
    pos: usize,
    len: usize,
    next: Option<Instant>,
}

/// What time it is and where random numbers come from.
struct Clock<'a> {
    now: Instant,
    /// Seconds since local midnight.
    day_seconds: u32,
    random: &'a mut dyn FnMut() -> usize,
}

/// The state of playlist and slide shows.
pub struct Rotation {
    pos: usize,
    pick_first: bool,
    playlist_next: Option<Instant>,
    /// The next full minute, while a schedule is set.
    schedule_next: Option<Instant>,
    folders: Vec<Folder>,
}

impl Rotation {
    pub fn new(settings: &Settings) -> Rotation {
        let (pos, pick_first) = rotate::playlist_start(settings);
        Rotation { pos, pick_first, playlist_next: None, schedule_next: None, folders: Vec::new() }
    }

    pub fn settings_changed(&mut self, old: &Settings, new: &Settings) {
        if rotate::playlist_restarts(old, new) {
            (self.pos, self.pick_first) = rotate::playlist_start(new);
            self.playlist_next = None;
        }
    }

    /// The user picked a wallpaper by hand: it shows first, the playlist goes on later. Call
    /// before the settings take it over.
    pub fn picked(&mut self) {
        self.pick_first = true;
        self.playlist_next = None;
    }

    /// Only the first `screens` screens exist now.
    pub fn keep(&mut self, screens: usize) {
        self.folders.truncate(screens);
    }

    /// What screen `screen` shows now: a built-in name or a file. A folder is resolved to one of
    /// its files; an empty one is returned as it is (the engine reports it).
    pub fn shows(&mut self, settings: &Settings, screen: usize) -> String {
        let day_seconds = (super::local_time(super::unix_now()).0 * 3600.0).round() as u32;
        let mut random = || super::new_seed() as usize;
        self.shows_at(settings, screen, Clock { now: Instant::now(), day_seconds, random: &mut random })
    }

    fn shows_at(&mut self, s: &Settings, screen: usize, clock: Clock) -> String {
        let Clock { now, day_seconds, random } = clock;
        self.schedule_next = (!s.schedule.is_empty()).then(|| now + Duration::from_secs(60 - (day_seconds % 60) as u64));
        if !rotate::playlist_runs(s) {
            self.playlist_next = None;
        } else if self.playlist_next.is_none_or(|t| now >= t) {
            if self.playlist_next.is_some() {
                rotate::playlist_tick(s, &mut self.pos, &mut self.pick_first, &mut *random);
            }
            self.playlist_next = Some(now + Duration::from_secs(s.playlist_minutes as u64 * 60));
        }
        let value = rotate::wanted(s, screen, || day_seconds / 60, self.pos, self.pick_first);
        if self.folders.len() <= screen {
            self.folders.resize_with(screen + 1, Folder::default);
        }
        let folder = &mut self.folders[screen];
        let items = value.strip_prefix(library::FOLDER_PREFIX).map(|dir| library::folder_items(Path::new(dir))).unwrap_or_default();
        if items.is_empty() {
            *folder = Folder::default();
            return value;
        }
        let interval = Duration::from_secs(rotate::folder_minutes(s) as u64 * 60);
        if folder.dir != value || folder.next.is_none() {
            folder.pos = rotate::folder_start_pos(&folder.dir, &value, folder.pos);
            folder.dir = value;
            folder.next = Some(now + interval);
        } else if folder.next.is_some_and(|t| now >= t) {
            folder.pos = rotate::folder_advance(folder.pos, folder.len.max(1), s.shuffle, random());
            folder.next = Some(now + interval);
        }
        folder.len = items.len();
        folder.pos %= items.len();
        items[folder.pos].clone()
    }

    /// The user asked for the next wallpaper.
    pub fn next(&mut self, settings: &Settings) {
        let now = Instant::now();
        self.folders.iter_mut().filter(|f| f.next.is_some()).for_each(|f| f.next = Some(now));
        if !settings.playlist.is_empty() {
            rotate::playlist_skip(settings, &mut self.pos, &mut self.pick_first);
            self.playlist_next = None;
        }
    }

    /// When `shows` may answer differently without anything else happening (None: never).
    pub fn deadline(&self) -> Option<Instant> {
        self.folders.iter().filter_map(|f| f.next).chain(self.playlist_next).chain(self.schedule_next).min()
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

    fn at(r: &mut Rotation, s: &Settings, screen: usize, now: Instant, day_seconds: u32) -> String {
        r.shows_at(s, screen, Clock { now, day_seconds, random: &mut || 0 })
    }

    fn list(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    #[test]
    fn the_playlist_follows_its_timer_and_the_hand() {
        let s = Settings { wallpaper: "x".into(), playlist: list(&["a", "b", "c"]), playlist_minutes: 2, ..Settings::default() };
        let mut r = Rotation::new(&s);
        let (t, min) = (Instant::now(), Duration::from_secs(60));
        assert_eq!(at(&mut r, &s, 0, t, 0), "x", "the hand pick first");
        assert_eq!(r.deadline(), Some(t + 2 * min));
        assert_eq!(at(&mut r, &s, 0, t + min, 0), "x");
        assert_eq!(at(&mut r, &s, 0, t + 2 * min, 0), "a");
        assert_eq!(at(&mut r, &s, 0, t + 4 * min, 0), "b");
        r.next(&s);
        assert_eq!(at(&mut r, &s, 0, t + 5 * min, 0), "c");
        assert_eq!(r.deadline(), Some(t + 7 * min), "next restarts the interval");
        r.picked();
        assert_eq!(at(&mut r, &s, 0, t + 5 * min, 0), "x");
        r.settings_changed(&s, &Settings { wallpaper: "b".into(), ..s.clone() });
        assert_eq!(at(&mut r, &Settings { wallpaper: "b".into(), ..s.clone() }, 0, t + 5 * min, 0), "b");
    }

    #[test]
    fn a_schedule_is_looked_at_every_full_minute() {
        let s = Settings { schedule: vec![(8 * 60, "day".into()), (20 * 60, "night".into())], ..Settings::default() };
        let mut r = Rotation::new(&s);
        let t = Instant::now();
        assert_eq!(at(&mut r, &s, 0, t, 20 * 3600 + 15), "night");
        assert_eq!(at(&mut r, &s, 0, t, 8 * 3600 + 45), "day");
        assert_eq!(r.deadline(), Some(t + Duration::from_secs(15)));
        assert_eq!(Rotation::new(&Settings::default()).deadline(), None);
    }

    #[test]
    fn no_wallpaper_passes_through_playlist_schedule_and_monitors() {
        let none = library::NONE;
        let mut s = Settings { wallpaper: none.into(), monitor_mode: 1, monitor_wallpapers: list(&["/a/b.png"]), ..Settings::default() };
        let mut r = Rotation::new(&s);
        assert_eq!((r.shows(&s, 0), r.shows(&s, 1)), (none.to_string(), "/a/b.png".to_string()));
        // A playlist turn of nothing, then the next entry; the timer keeps running.
        s = Settings { playlist: list(&["a", none]), playlist_minutes: 1, schedule: Vec::new(), ..Settings::default() };
        let mut r = Rotation::new(&s);
        let (t, min) = (Instant::now(), Duration::from_secs(60));
        assert_eq!(at(&mut r, &s, 0, t, 0), "windmuehle", "the pick is not in the list: it is shown first");
        let shown: Vec<String> = (1..=3).map(|n| at(&mut r, &s, 0, t + n * min, 0)).collect();
        assert_eq!(shown, ["a", none, "a"]);
        assert!(r.deadline().is_some());
        // Schedule: nothing from 22:00 on.
        let s = Settings { schedule: vec![(8 * 60, "day".into()), (22 * 60, none.into())], ..Settings::default() };
        let mut r = Rotation::new(&s);
        assert_eq!(at(&mut r, &s, 0, t, 23 * 3600), none);
        assert_eq!(at(&mut r, &s, 0, t, 9 * 3600), "day");
    }

    #[test]
    fn folder_slide_shows_move_on_per_screen() {
        let dir = std::env::temp_dir().join(format!("windmill-rotation-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["1.png", "2.png", "3.png"] {
            std::fs::write(dir.join(name), b"").unwrap();
        }
        let s = Settings { wallpaper: format!("{}{}", library::FOLDER_PREFIX, dir.display()), ..Settings::default() };
        let mut r = Rotation::new(&s);
        let (t, five) = (Instant::now(), Duration::from_secs(300));
        let first = at(&mut r, &s, 0, t, 0);
        assert!(first.ends_with("1.png"));
        assert_eq!(r.deadline(), Some(t + five));
        assert_eq!(at(&mut r, &s, 0, t + five / 2, 0), first);
        assert!(at(&mut r, &s, 0, t + five, 0).ends_with("2.png"));
        r.next(&s);
        assert!(at(&mut r, &s, 0, Instant::now(), 0).ends_with("3.png"));
        assert!(at(&mut r, &s, 1, t, 0).ends_with("1.png"));
        r.keep(0);
        assert_eq!(r.deadline(), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

}
