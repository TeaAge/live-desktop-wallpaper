//! Video wallpapers (see [`crate::video`]): plays while visible, pauses while hidden.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};

use crate::gpu::Gpu;
use crate::scene::{Area, Ctx, Pace, Scene};
use crate::settings::Settings;
use crate::sound::SoundOut;
use crate::video::{Fit, VideoPlayer};

thread_local! {
    /// Players by file, GPU and whether they have sound: monitors showing the same video share one
    /// decoder (a player made without sound must not be reused once sound is on).
    static PLAYERS: RefCell<Vec<((PathBuf, usize, bool), Weak<RefCell<VideoPlayer>>)>> = const { RefCell::new(Vec::new()) };
}

pub struct VideoScene {
    player: Rc<RefCell<VideoPlayer>>,
    /// Frames of the shared player this scene has drawn.
    seen: u64,
    playing: bool,
    path: std::path::PathBuf,
    title: String,
    logged: bool,
    pub description: String,
}

impl VideoScene {
    pub fn new(gpu: &Rc<Gpu>, area: Area, path: &Path, settings: &Settings, sound: Option<&SoundOut>, title: &str) -> Result<Self, String> {
        let key = (path.to_path_buf(), Rc::as_ptr(gpu) as usize, sound.is_some());
        let shared = PLAYERS.with(|p| {
            let mut p = p.borrow_mut();
            p.retain(|(_, w)| w.strong_count() > 0);
            // A failed player stays in the cache while old scenes hold it: never hand it out again.
            p.iter().find(|(k, _)| *k == key).and_then(|(_, w)| w.upgrade()).filter(|p| !p.borrow().has_failed())
        });
        let player = match shared {
            Some(p) => p,
            None => {
                let volume = sound.map_or(0.0, |s| s.volume());
                let mut player = unsafe { VideoPlayer::new(gpu, area.w, area.h, path, Fit::from_u32(settings.fit), sound, volume)? };
                // Plays once a monitor that shows it can be seen.
                player.set_playing(false);
                let p = Rc::new(RefCell::new(player));
                PLAYERS.with(|l| l.borrow_mut().push((key.clone(), Rc::downgrade(&p))));
                p
            }
        };
        let description = player.borrow().description.clone();
        Ok(VideoScene { player, seen: 0, playing: false, path: path.to_path_buf(), title: title.to_string(), logged: false, description })
    }
}

impl Drop for VideoScene {
    fn drop(&mut self) {
        self.set_playing(false);
    }
}

impl Scene for VideoScene {
    fn title(&self) -> String {
        self.title.clone()
    }

    /// Videos bring their own frame rate.
    fn pace(&self) -> Pace {
        let p = self.player.borrow();
        // Another monitor already showed the newest frame: draw it here too, now.
        if p.frames > self.seen {
            return Pace::At(std::time::Instant::now());
        }
        p.pace()
    }

    fn frame_rate(&self) -> Option<f64> {
        self.player.borrow().frame_rate()
    }

    fn lock_phase(&mut self, vblank: std::time::Instant, period: std::time::Duration, owner: usize) {
        self.player.borrow_mut().lock_phase(vblank, period, owner);
    }

    fn render(&mut self, ctx: &mut Ctx) -> Result<bool, String> {
        let mut p = self.player.borrow_mut();
        if let Some(e) = p.take_error() {
            return Err(e);
        }
        let behind = p.frames > self.seen;
        let drew = p.render(&ctx.target, ctx.force || behind);
        self.seen = p.frames;
        if drew && !self.logged {
            self.logged = true;
            let (w, h) = p.video_size();
            crate::app::log(&format!("Video läuft: {w}×{h}, {} ({})", self.description, self.path.display()));
        }
        Ok(drew)
    }

    fn set_playing(&mut self, on: bool) {
        // Shared: plays while any monitor shows it.
        if on == self.playing {
            return;
        }
        self.playing = on;
        let mut p = self.player.borrow_mut();
        p.viewers = if on { p.viewers + 1 } else { p.viewers.saturating_sub(1) };
        let play = p.viewers > 0;
        p.set_playing(play);
    }

    fn set_volume(&mut self, v: f32) {
        self.player.borrow_mut().set_volume(v);
    }

    fn settings_changed(&mut self, old: &Settings, new: &Settings) {
        if old.fit != new.fit {
            self.player.borrow_mut().set_fit(Fit::from_u32(new.fit));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{Ctx, Pace, Scene};
    use std::time::{Duration, Instant};

    /// Two monitors sharing one decoder (off-screen): each new video frame is drawn once per
    /// monitor, and nobody spins. Needs a GPU and the test video; run with `--ignored`.
    #[test]
    #[ignore]
    fn shared_player_draws_each_frame_once_per_monitor() {
        let file = std::env::var("WINDMILL_TEST_VIDEO").unwrap_or_else(|_| r"Q:\SteamLibrary\steamapps\workshop\content\2003310\2821309182\Cat girl.mp4".into());
        let path = std::path::Path::new(&file);
        if !path.exists() {
            return;
        }
        unsafe { crate::win32::CoInitializeEx(std::ptr::null_mut(), 0) };
        let gpu = Rc::new(unsafe { crate::gpu::Gpu::new() }.expect("gpu"));
        let settings = Settings::default();
        let targets = [gpu.texture(640, 360, crate::gpu::FMT_BGRA8, None, true).unwrap(), gpu.texture(480, 270, crate::gpu::FMT_BGRA8, None, true).unwrap()];
        let area = |t: &crate::gpu::Texture| crate::scene::Area { w: t.w, h: t.h, scale: 1.0, hwnd: 0 };
        let mut scenes = [VideoScene::new(&gpu, area(&targets[0]), path, &settings, None, "a").unwrap(), VideoScene::new(&gpu, area(&targets[1]), path, &settings, None, "b").unwrap()];
        assert!(Rc::ptr_eq(&scenes[0].player, &scenes[1].player), "one decoder");
        for s in scenes.iter_mut() {
            s.set_playing(true);
        }
        let start = Instant::now();
        let (mut draws, mut turns) = ([0u32; 2], 0u32);
        while start.elapsed() < Duration::from_secs(3) {
            turns += 1;
            // Like the main loop: draw the scenes that are due, else sleep until the earliest.
            let mut next = start + Duration::from_secs(10);
            for (i, s) in scenes.iter_mut().enumerate() {
                let due = match s.pace() {
                    Pace::At(t) => t <= Instant::now(),
                    Pace::Vsync(_) => true,
                    Pace::Idle => false,
                };
                if due {
                    let mut ctx = Ctx { gpu: &gpu, target: targets[i].target(), now: Instant::now(), scale: 1.0, mouse: None, audio: None, sound: None, force: false };
                    if s.render(&mut ctx).unwrap() {
                        draws[i] += 1;
                    }
                }
                if let Pace::At(t) = s.pace() {
                    next = next.min(t);
                }
            }
            gpu.flush();
            if let Some(d) = next.checked_duration_since(Instant::now()) {
                std::thread::sleep(d.min(Duration::from_millis(40)));
            } else if let Pace::Vsync(_) = scenes[0].pace() {
                std::thread::sleep(Duration::from_millis(8));
            }
        }
        println!("Bilder {draws:?}, Durchläufe {turns}");
        // A 30 fps video for 3 s: about 90 frames each, and not thousands of loop turns.
        for d in draws {
            assert!((70..=110).contains(&d), "{draws:?}");
        }
        assert!(turns < 600, "{turns} turns");
    }
}
