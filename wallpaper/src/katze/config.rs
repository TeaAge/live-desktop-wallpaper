//! The cat's settings file `katze.ini` (next to `wallpaper.ini`): plain `key=value` lines in
//! German, like the wallpaper's. Unknown keys are kept as they are.

use std::path::{Path, PathBuf};

pub const COMPANION_SLOTS: std::ops::RangeInclusive<u8> = 2..=5;

pub const SIZE_CHOICES: [f32; 4] = [0.75, 1.0, 1.35, 1.8];
pub const QUALITY_NAMES: [&str; 3] = ["sparsam", "normal", "hoch"];

/// Everything in `katze.ini`. Model names: "auto" picks one that is installed (local) or
/// the newest Opus model the API lists (cloud); any other value is used as it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub name: String,
    pub size: f32,
    pub coat: usize,
    /// Her individual seed (personality, markings); made up on the first start.
    pub seed: u64,
    /// Her personality, stored as "faul" (lazy), "ruhig" (calm), "neugierig" (curious),
    /// "verspielt" (playful), "wild" (lively) or "zufall" (random, from her seed).
    pub character: String,
    /// Sensitivity level, stored as "aus" (off), "gelassen" (relaxed), "normal" or "diva".
    pub sensitivity: String,
    pub sounds: bool,
    pub play_sounds: bool,
    pub volume: f32,
    pub quality: u8,
    /// Pixel art (the Pet Cats Pack) or the drawn, furred cat.
    pub pixel: bool,
    /// Other cats drop by now and then.
    pub visitors: bool,
    /// How often guests come: 0 rarely, 1 normally, 2 often.
    pub visit_frequency: u8,
    pub companions: Vec<u8>,
    /// A rare pixel-art dragon may visit the desktop.
    pub dragon: bool,
    /// Visit frequency, 0 (rare) through 2 (less rare).
    pub dragon_frequency: u8,
    /// Now and then a cat claws her way down the screen from the top edge.
    pub slide: bool,
    /// 0 rare (about every two hours), 1 normal (hourly), 2 often (every half hour).
    pub slide_frequency: u8,
    /// Also over borderless fullscreen apps and video players (never over exclusive fullscreen).
    pub slide_fullscreen: bool,
    pub live_in_cat_house: bool,
    /// Trees may grow beside windows that are too high for her ("baeume"); drawn in her own
    /// click-through overlay, never over fullscreen apps.
    pub trees: bool,
    /// She is wanted on the desktop (stored as "aktiv"); turning her off is remembered.
    pub enabled: bool,
    pub primary_only: bool,
    pub hide_from_capture: bool,
    pub hotkey: bool,
    /// Her paw may push the real mouse pointer a little, now and then (stored as
    /// "zeiger_schubsen"). The rules for when are in `windmill_cat::pointer`.
    pub push_pointer: bool,
    /// The person has been told what that was, the first time it happened ("zeiger_erklaert").
    pub push_explained: bool,
    /// She may walk on elements inside other programs (a browser's tab strip and toolbar), read
    /// as rectangles and roles only (stored as "programm_elemente"). On unless switched off.
    pub ui_elements: bool,
    /// Programs she never reads, by name without ".exe" ("programm_ausnahmen", comma separated).
    pub ui_excluded: Vec<String>,
    // ---- AI, everything off by default -------------------------------------------------------
    /// Stage 1: a local language model (Ollama) sees only metadata.
    pub ai_local: bool,
    pub ai_local_model: String,
    pub ai_local_url: String,
    /// Stage 2: a local vision model sees a small crop around her.
    pub ai_vision: bool,
    pub ai_vision_model: String,
    /// Stage 3: talk to her through Claude; the key is stored encrypted for this user.
    pub ai_cloud: bool,
    pub ai_cloud_model: String,
    /// Upper bound for requests per hour, per stage.
    pub ai_per_hour: u32,
    /// Little thought bubbles in pauses (stage 1).
    pub ai_bubbles: bool,
    other: Vec<(String, String)>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            name: String::new(),
            size: 1.0,
            coat: 0,
            seed: 0,
            character: "ruhig".into(),
            sensitivity: "normal".into(),
            sounds: false,
            play_sounds: true,
            volume: 0.6,
            quality: 1,
            pixel: true,
            visitors: true,
            visit_frequency: 1,
            companions: Vec::new(),
            dragon: true,
            dragon_frequency: 0,
            slide: true,
            slide_frequency: 1,
            slide_fullscreen: false,
            live_in_cat_house: true,
            trees: true,
            enabled: true,
            primary_only: false,
            hide_from_capture: false,
            hotkey: true,
            push_pointer: true,
            push_explained: false,
            ui_elements: true,
            ui_excluded: Vec::new(),
            ai_local: false,
            ai_local_model: "auto".into(),
            ai_local_url: "http://127.0.0.1:11434".into(),
            ai_vision: false,
            ai_vision_model: "auto".into(),
            ai_cloud: false,
            ai_cloud_model: "auto".into(),
            ai_per_hour: 12,
            ai_bubbles: true,
            other: Vec::new(),
        }
    }
}

fn on(v: &str) -> bool {
    matches!(v.trim().to_lowercase().as_str(), "an" | "ja" | "1" | "true" | "on" | "yes")
}

fn word(b: bool) -> &'static str {
    if b {
        "an"
    } else {
        "aus"
    }
}

/// A name for a new cat, from her seed.
pub fn default_name(seed: u64, english: bool) -> String {
    const DE: [&str; 12] = ["Minka", "Mimi", "Luna", "Frieda", "Mieze", "Lotte", "Kiki", "Momo", "Nala", "Fritzi", "Pünktchen", "Socke"];
    const EN: [&str; 12] = ["Luna", "Mittens", "Cleo", "Pepper", "Willow", "Misty", "Kiki", "Momo", "Nala", "Poppy", "Biscuit", "Socks"];
    let i = (seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 59) as usize % DE.len();
    if english { EN[i] } else { DE[i] }.to_string()
}

impl Config {
    pub fn path(dir: &Path) -> PathBuf {
        dir.join("katze.ini")
    }

    pub fn parse(text: &str) -> Config {
        let mut c = Config::default();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else { continue };
            let (k, v) = (k.trim(), v.trim());
            // Only finite numbers: "NaN" and "inf" parse as f32 but would poison clamp and scaling.
            let num = |v: &str| v.replace(',', ".").parse::<f32>().ok().filter(|x| x.is_finite());
            match k {
                "aktiv" => c.enabled = !matches!(v.to_lowercase().as_str(), "aus" | "nein" | "off" | "0"),
                "name" => c.name = v.chars().take(24).collect(),
                "groesse" => c.size = num(v).unwrap_or(1.0).clamp(0.5, 2.5),
                "fell" => c.coat = v.parse().unwrap_or(0),
                "samen" => c.seed = v.parse().unwrap_or(0),
                "charakter" => c.character = v.to_lowercase(),
                "empfindlichkeit" => c.sensitivity = v.to_lowercase(),
                "toene" => c.sounds = on(v),
                "spieltoene" => c.play_sounds = on(v),
                "lautstaerke" => c.volume = num(v).unwrap_or(0.6).clamp(0.0, 1.0),
                "aussehen" => c.pixel = !v.trim().eq_ignore_ascii_case("fell"),
                "begleiter" => {
                    c.companions = v.split(',').filter_map(|s| s.trim().parse::<u8>().ok()).filter(|n| COMPANION_SLOTS.contains(n)).collect();
                    c.companions.sort_unstable();
                    c.companions.dedup();
                }
                "besuch" => c.visitors = !matches!(v.trim().to_lowercase().as_str(), "aus" | "nein" | "off" | "0"),
                "drache" => c.dragon = on(v),
                "besuchshaeufigkeit" => c.visit_frequency = v.parse().unwrap_or(1).min(2),
                "drachenhaeufigkeit" => c.dragon_frequency = v.parse().unwrap_or(0).min(2),
                "rutsche" => c.slide = !matches!(v.to_lowercase().as_str(), "aus" | "nein" | "off" | "0"),
                "rutschhaeufigkeit" => c.slide_frequency = v.parse().unwrap_or(1).min(2),
                "rutsche_vollbild" => c.slide_fullscreen = on(v),
                "katzenhaus" => c.live_in_cat_house = on(v),
                "baeume" => c.trees = !matches!(v.trim().to_lowercase().as_str(), "aus" | "nein" | "off" | "0"),
                "qualitaet" => c.quality = QUALITY_NAMES.iter().position(|q| *q == v.to_lowercase()).or_else(|| v.parse().ok()).unwrap_or(1).min(2) as u8,
                "monitore" => c.primary_only = v.eq_ignore_ascii_case("haupt"),
                "aufnahmen" => c.hide_from_capture = v.eq_ignore_ascii_case("verstecken"),
                "tastenkuerzel" => c.hotkey = on(v),
                // Anything that is not clearly "yes" leaves the pointer alone.
                "zeiger_schubsen" => c.push_pointer = on(v),
                "zeiger_erklaert" => c.push_explained = on(v),
                "programm_elemente" => c.ui_elements = on(v),
                "programm_ausnahmen" => c.ui_excluded = v.split(',').map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).collect(),
                "ki_lokal" => c.ai_local = on(v),
                "ki_lokal_modell" => c.ai_local_model = v.to_string(),
                "ki_lokal_adresse" => c.ai_local_url = v.trim_end_matches('/').to_string(),
                "ki_bild" => c.ai_vision = on(v),
                "ki_bild_modell" => c.ai_vision_model = v.to_string(),
                "ki_cloud" => c.ai_cloud = on(v),
                "ki_cloud_modell" => c.ai_cloud_model = v.to_string(),
                "ki_anfragen_pro_stunde" => c.ai_per_hour = v.parse().unwrap_or(12).clamp(1, 120),
                "ki_gedankenblasen" => c.ai_bubbles = on(v),
                _ => c.other.push((k.to_string(), v.to_string())),
            }
        }
        c
    }

    pub fn load(path: &Path) -> Config {
        std::fs::read_to_string(path).map(|t| Config::parse(&t)).unwrap_or_default()
    }

    pub fn to_text(&self) -> String {
        let mut t = String::from("# Die Katze der Windmühle. Änderungen gelten sofort, sobald die Datei gespeichert ist.\n");
        let mut kv = |k: &str, v: &str| {
            t.push_str(k);
            t.push('=');
            t.push_str(v);
            t.push('\n');
        };
        kv("name", &self.name);
        kv("aktiv", if self.enabled { "ja" } else { "nein" });
        kv("groesse", &format!("{}", self.size));
        kv("fell", &self.coat.to_string());
        kv("samen", &self.seed.to_string());
        kv("charakter", &self.character);
        kv("empfindlichkeit", &self.sensitivity);
        kv("toene", word(self.sounds));
        kv("spieltoene", word(self.play_sounds));
        kv("lautstaerke", &format!("{}", self.volume));
        kv("qualitaet", QUALITY_NAMES[self.quality.min(2) as usize]);
        kv("aussehen", if self.pixel { "pixel" } else { "fell" });
        kv("begleiter", &self.companions.iter().map(u8::to_string).collect::<Vec<_>>().join(","));
        kv("besuch", if self.visitors { "an" } else { "aus" });
        kv("drache", word(self.dragon));
        kv("besuchshaeufigkeit", &self.visit_frequency.min(2).to_string());
        kv("drachenhaeufigkeit", &self.dragon_frequency.min(2).to_string());
        kv("rutsche", word(self.slide));
        kv("rutschhaeufigkeit", &self.slide_frequency.min(2).to_string());
        kv("rutsche_vollbild", word(self.slide_fullscreen));
        kv("katzenhaus", word(self.live_in_cat_house));
        kv("baeume", word(self.trees));
        kv("monitore", if self.primary_only { "haupt" } else { "alle" });
        kv("aufnahmen", if self.hide_from_capture { "verstecken" } else { "zeigen" });
        kv("tastenkuerzel", word(self.hotkey));
        kv("zeiger_schubsen", word(self.push_pointer));
        kv("zeiger_erklaert", word(self.push_explained));
        kv("programm_elemente", word(self.ui_elements));
        kv("programm_ausnahmen", &self.ui_excluded.join(","));
        kv("ki_lokal", word(self.ai_local));
        kv("ki_lokal_modell", &self.ai_local_model);
        kv("ki_lokal_adresse", &self.ai_local_url);
        kv("ki_bild", word(self.ai_vision));
        kv("ki_bild_modell", &self.ai_vision_model);
        kv("ki_cloud", word(self.ai_cloud));
        kv("ki_cloud_modell", &self.ai_cloud_model);
        kv("ki_anfragen_pro_stunde", &self.ai_per_hour.to_string());
        kv("ki_gedankenblasen", word(self.ai_bubbles));
        for (k, v) in &self.other {
            kv(k, v);
        }
        t
    }

    /// Write atomically (temporary file, then rename).
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        write_atomic(path, self.to_text().as_bytes())
    }
}

pub fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn companion_slots_are_bounded_and_unique() {
        let c = Config::parse("begleiter=4,2,4,0,9,broken");
        assert_eq!(c.companions, vec![2, 4]);
        assert_eq!(Config::parse(&c.to_text()).companions, vec![2, 4]);
        assert!(Config::default().companions.is_empty());
    }

    #[test]
    fn round_trip_keeps_everything() {
        let mut c = Config { name: "Minka".into(), size: 1.35, coat: 3, seed: 987654321, sounds: true, quality: 2, live_in_cat_house: false, primary_only: true, ai_cloud: true, ..Config::default() };
        c.other.push(("zukunft".into(), "42".into()));
        let back = Config::parse(&c.to_text());
        assert_eq!(back, c);
    }

    #[test]
    fn a_file_without_a_character_gives_a_calm_cat() {
        assert_eq!(Config::parse("name=Minka\nsamen=5").character, "ruhig");
        let c = Config::parse("charakter=Wild");
        assert_eq!(c.character, "wild");
        assert_eq!(Config::parse(&c.to_text()).character, "wild");
    }

    #[test]
    fn the_cat_is_on_until_switched_off() {
        assert!(Config::default().enabled);
        assert!(Config::parse("name=Minka").enabled);
        let off = Config::parse("aktiv=nein");
        assert!(!off.enabled);
        assert!(!Config::parse(&off.to_text()).enabled);
    }

    #[test]
    fn cat_house_defaults_on_and_can_be_disabled() {
        assert!(Config::default().live_in_cat_house);
        assert!(!Config::parse("katzenhaus=aus").live_in_cat_house);
        assert!(Config::parse("katzenhaus=an").live_in_cat_house);
    }

    #[test]
    fn trees_default_on_and_can_be_disabled() {
        assert!(Config::default().trees);
        let off = Config::parse("baeume=aus");
        assert!(!off.trees);
        assert!(!Config::parse(&off.to_text()).trees);
        assert!(Config::parse("baeume=an").trees);
    }

    #[test]
    fn dragon_settings_round_trip_and_frequency_is_bounded() {
        let c = Config::parse("drache=aus\ndrachenhaeufigkeit=99");
        assert!(!c.dragon);
        assert_eq!(c.dragon_frequency, 2);
        let back = Config::parse(&c.to_text());
        assert_eq!(back.dragon, c.dragon);
        assert_eq!(back.dragon_frequency, c.dragon_frequency);
        assert_eq!(Config::parse("drachenhaeufigkeit=-1").dragon_frequency, 0);
    }

    #[test]
    fn guest_settings_default_on_normal_and_round_trip() {
        let d = Config::default();
        assert!(d.visitors);
        assert_eq!(d.visit_frequency, 1);
        let c = Config::parse("besuch=aus\nbesuchshaeufigkeit=99");
        assert!(!c.visitors);
        assert_eq!(c.visit_frequency, 2);
        let back = Config::parse(&c.to_text());
        assert!(!back.visitors);
        assert_eq!(back.visit_frequency, 2);
        assert_eq!(Config::parse("besuchshaeufigkeit=x").visit_frequency, 1);
    }

    #[test]
    fn slide_settings_default_on_but_not_over_fullscreen() {
        let d = Config::default();
        assert!(d.slide && d.slide_frequency == 1 && !d.slide_fullscreen);
        let c = Config::parse("rutsche=aus\nrutschhaeufigkeit=7\nrutsche_vollbild=an");
        assert!(!c.slide && c.slide_fullscreen);
        assert_eq!(c.slide_frequency, 2);
        let back = Config::parse(&c.to_text());
        assert_eq!((back.slide, back.slide_frequency, back.slide_fullscreen), (false, 2, true));
        assert_eq!(Config::parse("rutschhaeufigkeit=-3").slide_frequency, 1);
    }

    #[test]
    fn the_pointer_push_is_on_until_switched_off() {
        let d = Config::parse("name=Minka");
        assert!(d.push_pointer && !d.push_explained);
        let c = Config::parse("zeiger_schubsen=aus
zeiger_erklaert=an");
        assert!(!c.push_pointer && c.push_explained);
        let back = Config::parse(&c.to_text());
        assert!(!back.push_pointer && back.push_explained);
        assert!(!Config::parse("zeiger_schubsen=nein").push_pointer);
        assert!(!Config::parse("zeiger_schubsen=vielleicht").push_pointer, "in doubt: off");
    }

    #[test]
    fn reading_other_programs_is_on_until_switched_off() {
        let d = Config::parse("name=Minka");
        assert!(d.ui_elements && d.ui_excluded.is_empty());
        assert!(!Config::parse("programm_elemente=aus").ui_elements);
        assert!(!Config::parse("programm_elemente=vielleicht").ui_elements, "in doubt: off");
        let c = Config::parse("programm_elemente=an\nprogramm_ausnahmen= chrome, keepass ,,");
        assert!(c.ui_elements);
        assert_eq!(c.ui_excluded, ["chrome", "keepass"]);
        let back = Config::parse(&c.to_text());
        assert!(back.ui_elements && back.ui_excluded == c.ui_excluded);
    }

    #[test]
    fn bad_values_fall_back() {
        let c = Config::parse("groesse=riesig\nqualitaet=ultra\nki_anfragen_pro_stunde=100000\n# kommentar\nmuell");
        assert_eq!(c.size, 1.0);
        assert_eq!(c.quality, 1);
        assert_eq!(c.ai_per_hour, 120);
        assert!(!c.ai_local && !c.ai_vision && !c.ai_cloud, "AI is off unless switched on");
    }

    #[test]
    fn non_finite_numbers_fall_back() {
        for bad in ["NaN", "nan", "inf", "-inf", "infinity"] {
            let c = Config::parse(&format!("groesse={bad}\nlautstaerke={bad}"));
            assert_eq!(c.size, 1.0, "groesse={bad}");
            assert_eq!(c.volume, 0.6, "lautstaerke={bad}");
            assert!(c.size.is_finite() && c.volume.is_finite());
        }
        let c = Config::parse("groesse=NaN,5\nlautstaerke=inf");
        assert_eq!(c.size, 1.0);
        assert_eq!(c.volume, 0.6);
        let ok = Config::parse("groesse=1,35\nlautstaerke=0,2");
        assert_eq!(ok.size, 1.35);
        assert_eq!(ok.volume, 0.2);
    }

    #[test]
    fn names_come_from_the_seed() {
        assert_eq!(default_name(5, false), default_name(5, false));
        assert!(!default_name(77, true).is_empty());
    }
}
