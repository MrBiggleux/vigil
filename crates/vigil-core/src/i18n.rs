//! The language of the texts Vigil writes (insights, Activity, notifications…).
//!
//! One language for the whole process, chosen in Settings (or the system's).
//! Texts are written inline with [`tr!`](crate::tr): English first, French
//! second, so both stay side by side and only the needed one is built.

use std::sync::atomic::{AtomicU8, Ordering};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    #[default]
    En,
    Fr,
}

/// What the user picked: a language, or "follow the system".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Preference {
    #[default]
    System,
    En,
    Fr,
}

impl Preference {
    pub fn resolve(self) -> Lang {
        match self {
            Self::System => system(),
            Self::En => Lang::En,
            Self::Fr => Lang::Fr,
        }
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn set(lang: Lang) {
    CURRENT.store(lang as u8, Ordering::Relaxed);
}

pub fn current() -> Lang {
    match CURRENT.load(Ordering::Relaxed) {
        1 => Lang::Fr,
        _ => Lang::En,
    }
}

pub fn is_fr() -> bool {
    current() == Lang::Fr
}

/// The system's display language, when Vigil supports it (else English).
pub fn system() -> Lang {
    match sys_locale::get_locale() {
        Some(l) if l.to_lowercase().starts_with("fr") => Lang::Fr,
        _ => Lang::En,
    }
}

/// `tr!(english, french)`: the text in the current language. Both arguments
/// are expressions of the same type (`&str`, `String`, `format!(…)`); only the
/// chosen one is evaluated.
///
/// ```
/// use vigil_core::tr;
/// let n = 3;
/// let s: String = tr!(format!("{n} apps"), format!("{n} applications"));
/// assert_eq!(s, "3 apps");
/// ```
#[macro_export]
macro_rules! tr {
    ($en:expr, $fr:expr $(,)?) => {
        if $crate::i18n::is_fr() {
            $fr
        } else {
            $en
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    // The language is global: tests never switch it (they run in parallel).
    #[test]
    fn english_by_default_and_preferences_resolve() {
        assert_eq!(tr!("Memory", "Mémoire"), "Memory");
        assert_eq!(Preference::Fr.resolve(), Lang::Fr);
        assert_eq!(Preference::En.resolve(), Lang::En);
    }
}
