//! Which wallpaper comes when, shared by the Windows and the Linux engine: schedule, playlist
//! and folder slide shows. Pure rules; timers, clock and random numbers stay with the engine.

use crate::settings::{scheduled, Settings};

/// What screen `screen` should show now: its setting, the schedule or the playlist. `minute` is
/// the local time in minutes after midnight (only asked for with a schedule); `pos` and
/// `pick_first` are the playlist's state (see [`playlist_start`]).
pub fn wanted(s: &Settings, screen: usize, minute: impl FnOnce() -> u32, pos: usize, pick_first: bool) -> String {
    if !s.schedule.is_empty() {
        if let Some(v) = scheduled(&s.schedule, minute()) {
            return v.to_string();
        }
    }
    if !s.playlist.is_empty() && s.playlist_minutes > 0 && !pick_first {
        let offset = if s.monitor_mode == 1 { screen } else { 0 };
        return s.playlist[(pos + offset) % s.playlist.len()].clone();
    }
    if s.monitor_mode == 1 {
        s.wallpaper_for(screen).to_string()
    } else {
        s.wallpaper.clone()
    }
}

/// Where the playlist starts after the settings changed, and whether the picked wallpaper
/// comes first: a pick that is in the playlist starts it there, any other is shown first.
pub fn playlist_start(s: &Settings) -> (usize, bool) {
    let Some(pos) = s.playlist.iter().position(|p| *p == s.wallpaper) else {
        return (0, true);
    };
    let n = s.playlist.len();
    let fits = s.monitor_mode != 1
        || (1..=s.monitor_wallpapers.len()).all(|i| s.wallpaper_for(i) == s.playlist[(pos + i) % n]);
    (pos, !fits)
}

/// Whether these settings changes start the playlist over ([`playlist_start`]).
pub fn playlist_restarts(old: &Settings, new: &Settings) -> bool {
    new.playlist != old.playlist
        || new.playlist_minutes != old.playlist_minutes
        || new.wallpaper != old.wallpaper
        || new.monitor_wallpapers != old.monitor_wallpapers
}

/// Whether the playlist changes by itself (a schedule goes before it).
pub fn playlist_runs(s: &Settings) -> bool {
    !s.playlist.is_empty() && s.playlist_minutes > 0 && s.schedule.is_empty()
}

/// The playlist's time is up. `random` is only asked when shuffling.
pub fn playlist_tick(s: &Settings, pos: &mut usize, pick_first: &mut bool, random: impl FnOnce() -> usize) {
    let n = s.playlist.len();
    if *pick_first {
        // The picked wallpaper had its turn: on to the playlist.
        *pick_first = false;
        if s.shuffle && n > 1 {
            *pos = random() % n;
        }
    } else if s.shuffle && n > 1 {
        *pos = (*pos + 1 + random() % (n - 1)) % n;
    } else {
        *pos = (*pos + 1) % n.max(1);
    }
}

/// "Next wallpaper" asked by hand, with a non-empty playlist.
pub fn playlist_skip(s: &Settings, pos: &mut usize, pick_first: &mut bool) {
    if *pick_first {
        *pick_first = false;
    } else {
        *pos = (*pos + 1) % s.playlist.len().max(1);
    }
}

/// Minutes between two pictures of a folder slide show.
pub fn folder_minutes(s: &Settings) -> u32 {
    if s.playlist_minutes > 0 {
        s.playlist_minutes
    } else {
        5
    }
}

/// Position in a folder slide show when (re)showing `value`: restart only for another folder.
pub fn folder_start_pos(prev_dir: &str, value: &str, pos: usize) -> usize {
    if prev_dir == value { pos } else { 0 }
}

/// Next position of a folder slide show (random but never the same entry when shuffling).
pub fn folder_advance(pos: usize, len: usize, shuffle: bool, rnd: usize) -> usize {
    if shuffle && len > 1 {
        (pos + 1 + rnd % (len - 1)) % len
    } else {
        (pos + 1) % len
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    #[test]
    fn folder_advances_instead_of_restarting() {
        let dir = "folder:C:/pics";
        // Timer and "next wallpaper" both advance the position and re-show the same folder.
        for shuffle in [false, true] {
            let mut pos = folder_start_pos("", dir, 0); // first show of this folder
            assert_eq!(pos, 0);
            let mut seen = vec![pos];
            for step in 0..6 {
                let next = folder_advance(pos, 3, shuffle, step * 7 + 1);
                assert_ne!(next, pos);
                pos = folder_start_pos(dir, dir, next);
                assert_eq!(pos, next, "same folder keeps the advanced position");
                seen.push(pos);
            }
            assert!(seen.iter().any(|&p| p != 0));
        }
        assert_eq!(folder_advance(1, 3, false, 0), 2);
        assert_eq!(folder_advance(2, 3, false, 0), 0);
        // Another folder starts at the beginning.
        assert_eq!(folder_start_pos(dir, "folder:C:/other", 2), 0);
    }

    #[test]
    fn the_schedule_goes_before_the_playlist_and_the_playlist_before_the_setting() {
        let mut s = Settings { wallpaper: "x".into(), playlist: list(&["a", "b", "c"]), playlist_minutes: 5, ..Settings::default() };
        let never = || panic!("no schedule, no clock");
        assert_eq!(wanted(&s, 0, never, 1, false), "b");
        assert_eq!(wanted(&s, 2, never, 1, false), "b", "same on every monitor");
        assert_eq!(wanted(&s, 0, never, 1, true), "x", "a hand pick shows first");
        assert!(playlist_runs(&s));
        s.schedule = vec![(8 * 60, "day".into()), (20 * 60, "night".into())];
        assert_eq!(wanted(&s, 0, || 12 * 60, 1, false), "day");
        assert_eq!(wanted(&s, 1, || 3 * 60, 1, false), "night", "wraps around midnight");
        assert!(!playlist_runs(&s));
        s.schedule.clear();
        s.playlist_minutes = 0;
        assert_eq!(wanted(&s, 0, never, 1, false), "x", "an interval of 0 switches the playlist off");
    }

    #[test]
    fn each_monitor_its_own_is_offset_in_the_playlist() {
        let s = Settings { monitor_mode: 1, wallpaper: "x".into(), monitor_wallpapers: list(&["y"]), playlist: list(&["a", "b", "c"]), playlist_minutes: 1, ..Settings::default() };
        let m = || 0;
        assert_eq!([0, 1, 2, 3].map(|i| wanted(&s, i, m, 1, false)), ["b", "c", "a", "b"]);
        assert_eq!([0, 1].map(|i| wanted(&s, i, m, 1, true)), ["x", "y"]);
    }

    #[test]
    fn no_wallpaper_is_a_value_like_any_other() {
        use crate::library::NONE;
        let never = || panic!("no schedule, no clock");
        // Picked: also on its own monitor.
        let mut s = Settings { wallpaper: NONE.into(), monitor_mode: 1, monitor_wallpapers: list(&["a"]), ..Settings::default() };
        assert_eq!([0, 1].map(|i| wanted(&s, i, never, 0, true)), [NONE, "a"]);
        s.monitor_wallpapers = list(&[NONE]);
        s.wallpaper = "x".into();
        assert_eq!([0, 1].map(|i| wanted(&s, i, never, 0, true)), ["x", NONE]);
        // In a playlist it is one turn like the others: the system wallpaper shows for that long,
        // then the next entry follows; it can be picked first and continues the list from there.
        let mut s = Settings { wallpaper: NONE.into(), playlist: list(&["a", NONE, "c"]), playlist_minutes: 5, ..Settings::default() };
        assert_eq!(playlist_start(&s), (1, false));
        assert_eq!([0, 1, 2].map(|p| wanted(&s, 0, never, p, false)), ["a", NONE, "c"]);
        let (mut pos, mut first) = playlist_start(&s);
        playlist_tick(&s, &mut pos, &mut first, || 0);
        assert_eq!(wanted(&s, 0, never, pos, first), "c");
        // Each monitor its own: the offset moves it from monitor to monitor.
        s.monitor_mode = 1;
        assert_eq!([0, 1, 2].map(|i| wanted(&s, i, never, 0, false)), ["a", NONE, "c"]);
        // A playlist of only this stays blank, whatever the timer does.
        let only = Settings { playlist: list(&[NONE]), playlist_minutes: 1, ..Settings::default() };
        let (mut pos, mut first) = (0, false);
        playlist_tick(&only, &mut pos, &mut first, || 0);
        assert_eq!(wanted(&only, 0, never, pos, first), NONE);
        // Schedule: "from 22:00 nothing", also across midnight.
        let s = Settings { schedule: vec![(8 * 60, "day".into()), (22 * 60, NONE.into())], ..Settings::default() };
        assert_eq!([12 * 60, 23 * 60, 3 * 60].map(|m| wanted(&s, 0, || m, 0, false)), ["day", NONE, NONE]);
    }

    #[test]
    fn a_pick_from_the_playlist_continues_there() {
        let mut s = Settings { wallpaper: "b".into(), playlist: list(&["a", "b", "c"]), ..Settings::default() };
        assert_eq!(playlist_start(&s), (1, false));
        s.wallpaper = "x".into();
        assert_eq!(playlist_start(&s), (0, true));
        // Own wallpapers per monitor that the playlist would not show are shown first.
        s = Settings { wallpaper: "a".into(), monitor_mode: 1, monitor_wallpapers: list(&["b"]), ..s };
        assert_eq!(playlist_start(&s), (0, false));
        s.monitor_wallpapers = list(&["c"]);
        assert_eq!(playlist_start(&s), (0, true));
        let other = Settings { wallpaper: "c".into(), ..s.clone() };
        assert!(playlist_restarts(&s, &other) && !playlist_restarts(&s, &Settings { volume: 1, ..s.clone() }));
    }

    #[test]
    fn timer_and_hand_move_on() {
        let mut s = Settings { playlist: list(&["a", "b", "c"]), playlist_minutes: 1, ..Settings::default() };
        let (mut pos, mut first) = (0, true);
        playlist_tick(&s, &mut pos, &mut first, || panic!("not shuffling"));
        assert_eq!((pos, first), (0, false), "the pick had its turn: the playlist starts");
        playlist_tick(&s, &mut pos, &mut first, || 0);
        assert_eq!(pos, 1);
        playlist_skip(&s, &mut pos, &mut first);
        playlist_skip(&s, &mut pos, &mut first);
        assert_eq!(pos, 0);
        first = true;
        playlist_skip(&s, &mut pos, &mut first);
        assert_eq!((pos, first), (0, false));
        s.shuffle = true;
        for r in 0..10 {
            let before = pos;
            playlist_tick(&s, &mut pos, &mut first, || r);
            assert!(pos != before && pos < 3);
        }
        first = true;
        playlist_tick(&s, &mut pos, &mut first, || 5);
        assert_eq!(pos, 2);
        assert_eq!((folder_minutes(&s), folder_minutes(&Settings::default())), (1, 5));
    }
}
