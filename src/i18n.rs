//! Ukrainian / English. `t!("укр", "eng")` for plain text, `tf!("укр {}", "eng {}", args…)` for formatted text.
use std::sync::atomic::{AtomicBool, Ordering};

static EN: AtomicBool = AtomicBool::new(false);

pub fn en() -> bool { EN.load(Ordering::Relaxed) }

/// `choice`: "uk", "en" or "" (= follow the system language; anything but Ukrainian → English).
pub fn set(choice: &str) { EN.store(resolve(choice) == "en", Ordering::Relaxed); }

pub fn resolve(choice: &str) -> &'static str {
    match choice { "uk" => "uk", "en" => "en", _ => system() }
}

pub fn system() -> &'static str {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" { fn GetUserDefaultUILanguage() -> u16; }
        // primary language id 0x22 = Ukrainian
        if unsafe { GetUserDefaultUILanguage() } & 0x3ff == 0x22 { return "uk"; }
        "en"
    }
    #[cfg(not(windows))]
    {
        let out = std::process::Command::new("defaults").args(["read", "-g", "AppleLanguages"]).output()
            .map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
        // first preferred language
        let first = out.split(['"', ',', '(', '\n', ' ']).find(|s| s.len() >= 2 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
        if first.map(|l| l.starts_with("uk")).unwrap_or(false) { "uk" } else { "en" }
    }
}

#[macro_export]
macro_rules! t {
    ($uk:literal, $en:literal) => { (if $crate::i18n::en() { $en } else { $uk }) };
}

#[macro_export]
macro_rules! tf {
    ($uk:literal, $en:literal $(, $a:expr)* $(,)?) => {
        (if $crate::i18n::en() { format!($en $(, $a)*) } else { format!($uk $(, $a)*) })
    };
}
