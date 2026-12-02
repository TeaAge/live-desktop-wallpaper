//! German or English, chosen by the setting or the Windows display language.

use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);

/// 0 = system language, 1 = German, 2 = English.
pub fn set_language(setting: u32) {
    let english = match setting {
        1 => false,
        2 => true,
        _ => system_english(),
    };
    ENGLISH.store(english, Ordering::Relaxed);
}

#[cfg(windows)]
fn system_english() -> bool {
    // Primary language 0x07 = German; everything else gets English.
    unsafe { crate::win32::GetUserDefaultUILanguage() & 0x3FF != 0x07 }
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
