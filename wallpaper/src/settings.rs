//! Settings, stored as a small INI-like text file in `%APPDATA%\Windmill\wallpaper.ini`.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use windmill_core::{MAX_POINTS, MIN_POINTS, STYLES};

// Choices offered in the tray menu and the launcher.
pub const POINT_CHOICES: [usize; 8] = [8, 12, 16, 24, 32, 48, 64, 80];
pub const SPEED_CHOICES: [f64; 8] = [2.0, 3.0, 5.0, 10.0, 15.0, 20.0, 30.0, 45.0];
pub const TRAIL_CHOICES: [f64; 6] = [0.0, 0.5, 1.0, 1.5, 2.0, 3.0];
pub const GLOW_CHOICES: [f32; 6] = [0.0, 0.5, 0.75, 1.0, 1.25, 1.5];
pub const FPS_CHOICES: [u32; 3] = [30, 60, 0];
pub const RESEED_CHOICES: [u32; 5] = [0, 1, 5, 15, 60];
pub const STYLE_CYCLE_CHOICES: [u32; 4] = [0, 5, 15, 60];

pub fn number(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("{v:.0}")
    } else {
        format!("{v}").replace('.', ",")
    }
}

pub fn minutes(m: u32) -> String {
    match m {
        0 => "Nie".into(),
        1 => "Jede Minute".into(),
        60 => "Jede Stunde".into(),
        m => format!("Alle {m} Minuten"),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// What is shown: [`crate::library::WINDMILL`] or the path of a video, image or GIF.
    pub wallpaper: String,
    /// How media cover the screen: 0 fill (crop), 1 fit (black bars).
    pub fit: u32,
    /// Index into `STYLES`.
    pub style: usize,
    pub points: usize,
    /// Degrees per second.
    pub speed: f64,
    pub clockwise: bool,
    /// 0 balanced, 1 random, 2 hull edge (`StartMode::from_u32`).
    pub start: u32,
    pub seed: u64,
    /// Seconds.
    pub trail: f64,
    /// 0..1.5
    pub glow: f32,
    /// Frames per second; 0 = monitor refresh rate.
    pub fps: u32,
    /// Stop drawing while a maximized or full-screen window hides the desktop.
    pub pause_when_covered: bool,
    /// New random points every n minutes (0 = never).
    pub reseed_minutes: u32,
    /// Next style every n minutes (0 = never).
    pub style_minutes: u32,
    /// Progress display (points grow and change color with every hit).
    pub progress: bool,
    /// Progress counts from Windows start instead of from the start of the wallpaper.
    pub progress_from_boot: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            wallpaper: crate::library::WINDMILL.to_string(),
            fit: 0,
            style: 0,
            points: 24,
            speed: 10.0,
            clockwise: true,
            start: 0,
            seed: 1,
            trail: 1.5,
            glow: 1.0,
            fps: 60,
            pause_when_covered: true,
            reseed_minutes: 15,
            style_minutes: 0,
            progress: true,
            progress_from_boot: false,
        }
    }
}

pub fn dir() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("Windmill")
}

pub fn path() -> PathBuf {
    dir().join("wallpaper.ini")
}

impl Settings {
    /// Load from `path`; missing or broken values fall back to the defaults.
    pub fn load(path: &Path) -> Self {
        let mut s = Self::default();
        let Ok(text) = std::fs::read_to_string(path) else { return s };
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else { continue };
            s.set(key.trim(), value.trim());
        }
        s.clamp();
        s
    }

    fn set(&mut self, key: &str, v: &str) {
        let flag = |v: &str| matches!(v.to_ascii_lowercase().as_str(), "1" | "ja" | "true" | "an" | "yes" | "on");
        match key {
            "hintergrund" => self.wallpaper = v.to_string(),
            "anpassung" => self.fit = if v.eq_ignore_ascii_case("einpassen") { 1 } else { 0 },
            "stil" => {
                if let Ok(n) = v.parse::<usize>() {
                    self.style = n.saturating_sub(1);
                }
            }
            "punkte" => self.points = v.parse().unwrap_or(self.points),
            "tempo" => self.speed = v.replace(',', ".").parse().unwrap_or(self.speed),
            "uhrzeigersinn" => self.clockwise = flag(v),
            "startlinie" => self.start = v.parse().unwrap_or(self.start),
            "seed" => self.seed = v.parse().unwrap_or(self.seed),
            "spur" => self.trail = v.replace(',', ".").parse().unwrap_or(self.trail),
            "leuchtkraft" => self.glow = v.replace(',', ".").parse::<f32>().map(|p| p / 100.0).unwrap_or(self.glow),
            "bildrate" => self.fps = v.parse().unwrap_or(self.fps),
            "pause_wenn_verdeckt" => self.pause_when_covered = flag(v),
            "neue_punkte_minuten" => self.reseed_minutes = v.parse().unwrap_or(self.reseed_minutes),
            "stilwechsel_minuten" => self.style_minutes = v.parse().unwrap_or(self.style_minutes),
            "fortschritt" => self.progress = flag(v),
            "fortschritt_ab" => self.progress_from_boot = v.eq_ignore_ascii_case("systemstart"),
            _ => {}
        }
    }

    pub fn clamp(&mut self) {
        if self.wallpaper.trim().is_empty() {
            self.wallpaper = crate::library::WINDMILL.to_string();
        }
        self.fit = self.fit.min(1);
        self.style = self.style.min(STYLES.len() - 1);
        self.points = self.points.clamp(MIN_POINTS, MAX_POINTS.min(200));
        self.speed = if self.speed.is_finite() { self.speed.clamp(0.5, 180.0) } else { 20.0 };
        self.start = self.start.min(2);
        self.trail = if self.trail.is_finite() { self.trail.clamp(0.0, 5.0) } else { 1.5 };
        self.glow = if self.glow.is_finite() { self.glow.clamp(0.0, 1.5) } else { 1.0 };
        if self.fps != 0 {
            self.fps = self.fps.clamp(10, 240);
        }
        self.reseed_minutes = self.reseed_minutes.min(24 * 60);
        self.style_minutes = self.style_minutes.min(24 * 60);
    }

    pub fn to_text(&self) -> String {
        let mut t = String::new();
        let yes = |b: bool| if b { "ja" } else { "nein" };
        let _ = writeln!(t, "# Windmühle als Hintergrundbild. Wird beim Beenden und bei jeder Änderung");
        let _ = writeln!(t, "# im Menü neu geschrieben. Änderungen von Hand gelten nach einem Neustart.");
        let _ = writeln!(t, "#");
        let _ = writeln!(t, "# windmuehle oder der Pfad eines Videos, Bilds oder GIFs");
        let _ = writeln!(t, "hintergrund = {}", self.wallpaper);
        let _ = writeln!(t, "# fuellen (ganzer Bildschirm, Ränder abgeschnitten) oder einpassen (ganzes Bild)");
        let _ = writeln!(t, "anpassung = {}", if self.fit == 1 { "einpassen" } else { "fuellen" });
        let _ = writeln!(t, "#");
        let _ = writeln!(t, "# Windmühle:");
        let _ = writeln!(t, "# stil 1-{}: {}", STYLES.len(), STYLES.iter().map(|s| s.name).collect::<Vec<_>>().join(", "));
        let _ = writeln!(t, "stil = {}", self.style + 1);
        let _ = writeln!(t, "punkte = {}", self.points);
        let _ = writeln!(t, "# Grad pro Sekunde");
        let _ = writeln!(t, "tempo = {}", self.speed);
        let _ = writeln!(t, "uhrzeigersinn = {}", yes(self.clockwise));
        let _ = writeln!(t, "# 0 ausgewogen (Beweis), 1 zufällig, 2 Hüllenkante");
        let _ = writeln!(t, "startlinie = {}", self.start);
        let _ = writeln!(t, "seed = {}", self.seed);
        let _ = writeln!(t, "# Sekunden");
        let _ = writeln!(t, "spur = {}", self.trail);
        let _ = writeln!(t, "# Prozent, 0-150");
        let _ = writeln!(t, "leuchtkraft = {}", (self.glow * 100.0).round());
        let _ = writeln!(t, "# Bilder pro Sekunde, 0 = Bildwiederholrate des Monitors");
        let _ = writeln!(t, "bildrate = {}", self.fps);
        let _ = writeln!(t, "pause_wenn_verdeckt = {}", yes(self.pause_when_covered));
        let _ = writeln!(t, "# 0 = nie");
        let _ = writeln!(t, "neue_punkte_minuten = {}", self.reseed_minutes);
        let _ = writeln!(t, "stilwechsel_minuten = {}", self.style_minutes);
        let _ = writeln!(t, "# Fortschritt: Punkte wachsen mit jedem Treffer (ca. 40 min), dann lila, grün, rot");
        let _ = writeln!(t, "fortschritt = {}", yes(self.progress));
        let _ = writeln!(t, "# start = ab Start der Windmühle, systemstart = ab Windows-Start");
        let _ = writeln!(t, "fortschritt_ab = {}", if self.progress_from_boot { "systemstart" } else { "start" });
        t
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, self.to_text())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let s = Settings {
            wallpaper: r"Q:\Videos\Wald im Schnee.mp4".into(),
            fit: 1,
            style: 6,
            points: 48,
            speed: 12.5,
            clockwise: false,
            start: 2,
            seed: 123456789,
            trail: 2.25,
            glow: 0.75,
            fps: 0,
            pause_when_covered: false,
            reseed_minutes: 5,
            style_minutes: 60,
            progress: false,
            progress_from_boot: true,
        };
        let dir = std::env::temp_dir().join(format!("windmill-settings-test-{}", std::process::id()));
        let path = dir.join("wallpaper.ini");
        s.save(&path).unwrap();
        let back = Settings::load(&path);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(back, s);
    }

    #[test]
    fn broken_values_fall_back() {
        let dir = std::env::temp_dir().join(format!("windmill-settings-bad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("wallpaper.ini");
        std::fs::write(&path, "stil = 99\npunkte = 1\ntempo = abc\nleuchtkraft = 900\nunbekannt = 3\n").unwrap();
        let s = Settings::load(&path);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(s.style, STYLES.len() - 1);
        assert_eq!(s.points, MIN_POINTS);
        assert_eq!(s.speed, Settings::default().speed);
        assert_eq!(s.glow, 1.5);
    }
}
