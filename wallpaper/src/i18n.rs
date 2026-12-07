//! German or English, chosen by the setting or the Windows display language.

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

#[cfg(not(windows))]
fn system_english() -> bool {
    false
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
    fn langid_picks_german_only_for_german() {
        assert_eq!(setting_for_langid(0x0407), 1); // de-DE
        assert_eq!(setting_for_langid(0x0C07), 1); // de-AT
        assert_eq!(setting_for_langid(0x0409), 2); // en-US
        assert_eq!(setting_for_langid(0x040C), 2); // fr-FR
    }
}
