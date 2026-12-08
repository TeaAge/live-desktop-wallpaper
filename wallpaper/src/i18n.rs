//! German or English, chosen by the setting or the display language of the system.

use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);

/// 0 = system language, 1 = German, 2 = English.
pub fn set_language(setting: u32) {
    ENGLISH.store(is_english(setting), Ordering::Relaxed);
}

/// Whether a language setting (0 system, 1 German, 2 English) means English.
pub fn is_english(setting: u32) -> bool {
    match setting {
        1 => false,
        2 => true,
        _ => system_english(),
    }
}

/// The language setting (1 German, 2 English) that fits a Windows language id: primary
/// language 0x07 is German, everything else gets English.
pub fn setting_for_langid(langid: u16) -> u32 {
    if langid & 0x3FF == 0x07 {
        1
    } else {
        2
    }
}

/// The language setting that fits the Windows display language (for the installer's choice).
#[cfg(windows)]
pub fn system_setting() -> u32 {
    setting_for_langid(unsafe { crate::win32::GetUserDefaultUILanguage() })
}

#[cfg(windows)]
fn system_english() -> bool {
    system_setting() == 2
}

/// Linux: the locale of the session. Unit tests stay German whatever machine they run on.
#[cfg(all(target_os = "linux", not(test)))]
fn system_english() -> bool {
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|v| std::env::var(v).ok().filter(|s| !s.is_empty()));
    locale.is_some_and(|l| !german_locale(&l))
}

#[cfg(not(any(windows, all(target_os = "linux", not(test)))))]
fn system_english() -> bool {
    false
}

/// Whether a POSIX locale name (`de_AT.UTF-8`, `C`) asks for German.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn german_locale(name: &str) -> bool {
    name.split(['_', '.', '@']).next() == Some("de")
}

pub fn english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

/// The text in the current language.
pub fn tr<'a>(de: &'a str, en: &'a str) -> &'a str {
    if english() {
        en
    } else {
        de
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locale_names() {
        assert!(german_locale("de_DE.UTF-8") && german_locale("de") && german_locale("de@euro"));
        assert!(!german_locale("en_US.UTF-8") && !german_locale("C") && !german_locale("den_X"));
    }

    #[test]
    fn langid_picks_german_only_for_german() {
        assert_eq!(setting_for_langid(0x0407), 1); // de-DE
        assert_eq!(setting_for_langid(0x0C07), 1); // de-AT
        assert_eq!(setting_for_langid(0x0409), 2); // en-US
        assert_eq!(setting_for_langid(0x040C), 2); // fr-FR
    }
}
