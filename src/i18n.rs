//! English / German UI text. Call sites carry both strings: `t("Profiles", "Profile")`.

use crate::config::Language;
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;

static GERMAN: AtomicBool = AtomicBool::new(false);

pub fn set(lang: Language) {
    let german = match lang {
        Language::German => true,
        Language::English => false,
        // Primary language id 0x07 is German.
        Language::System => (unsafe { GetUserDefaultUILanguage() } & 0x3FF) == 0x07,
    };
    GERMAN.store(german, Ordering::Relaxed);
}

pub fn t(en: &'static str, de: &'static str) -> &'static str {
    if GERMAN.load(Ordering::Relaxed) { de } else { en }
}
