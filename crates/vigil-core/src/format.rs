//! Small helpers that turn numbers into words people actually use.
//!
//! Each helper follows the current language ([`crate::i18n`]); the `*_in`
//! variants take the language as a parameter (pure, easy to test).

use crate::i18n::{self, Lang};

const KB: f64 = 1024.0;
const MB: f64 = KB * 1024.0;
const GB: f64 = MB * 1024.0;

/// `1_288_490_189` → `"1.2 GB"` (French: `"1,2 Go"`).
pub fn bytes(value: u64) -> String {
    bytes_in(value, i18n::current())
}

/// [`bytes`] in a given language.
pub fn bytes_in(value: u64, lang: Lang) -> String {
    let fr = lang == Lang::Fr;
    let v = value as f64;
    let (text, unit) = if v >= 0.95 * GB {
        (format!("{:.1}", v / GB), if fr { "Go" } else { "GB" })
    } else if v >= MB {
        (format!("{:.0}", v / MB), if fr { "Mo" } else { "MB" })
    } else if v >= KB {
        (format!("{:.0}", v / KB), if fr { "Ko" } else { "KB" })
    } else {
        (value.to_string(), if fr { "o" } else { "B" })
    };
    let text = if fr { text.replace('.', ",") } else { text };
    format!("{text} {unit}")
}

/// A rough, human description of a percentage ("about a quarter").
pub fn share(pct: f64) -> &'static str {
    share_in(pct, i18n::current())
}

/// [`share`] in a given language (French wording matches the interface's).
pub fn share_in(pct: f64, lang: Lang) -> &'static str {
    let i = match pct {
        p if p < 2.0 => 0,
        p if p < 8.0 => 1,
        p if p < 15.0 => 2,
        p if p < 22.0 => 3,
        p if p < 29.0 => 4,
        p if p < 40.0 => 5,
        p if p < 60.0 => 6,
        p if p < 70.0 => 7,
        p if p < 85.0 => 8,
        _ => 9,
    };
    const EN: [&str; 10] = [
        "a tiny slice",
        "a small share",
        "about a tenth",
        "about a fifth",
        "about a quarter",
        "about a third",
        "about half",
        "about two thirds",
        "about three quarters",
        "almost all",
    ];
    const FR: [&str; 10] = [
        "une infime partie",
        "une petite part",
        "environ un dixième",
        "environ un cinquième",
        "environ un quart",
        "environ un tiers",
        "environ la moitié",
        "environ les deux tiers",
        "environ les trois quarts",
        "presque tout",
    ];
    match lang {
        Lang::En => EN[i],
        Lang::Fr => FR[i],
    }
}

/// `1` → `"1 process"`, `3` → `"3 processes"`.
pub fn processes(count: usize) -> String {
    processes_in(count, i18n::current())
}

/// [`processes`] in a given language ("processus" is invariable in French).
pub fn processes_in(count: usize, lang: Lang) -> String {
    match (lang, count) {
        (Lang::En, 1) => "1 process".into(),
        (Lang::En, _) => format!("{count} processes"),
        (Lang::Fr, _) => format!("{count} processus"),
    }
}

/// A whole percentage: `"94%"` (French: `"94 %"` with a narrow no-break space).
pub fn pct(value: f64) -> String {
    pct_in(value, i18n::current())
}

/// [`pct`] in a given language.
pub fn pct_in(value: f64, lang: Lang) -> String {
    match lang {
        Lang::En => format!("{value:.0}%"),
        Lang::Fr => format!("{value:.0}\u{202f}%"),
    }
}

/// `["A", "B", "C"]` → `"A, B and C"` (French: `"A, B et C"`).
pub fn list(parts: &[String]) -> String {
    list_in(parts, i18n::current())
}

/// [`list`] in a given language.
pub fn list_in(parts: &[String], lang: Lang) -> String {
    let and = match lang {
        Lang::En => "and",
        Lang::Fr => "et",
    };
    match parts {
        [] => match lang {
            Lang::En => "nothing in particular".into(),
            Lang::Fr => "rien de particulier".into(),
        },
        [one] => one.clone(),
        [init @ .., last] => format!("{} {and} {last}", init.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_bytes() {
        assert_eq!(bytes(512), "512 B");
        assert_eq!(bytes(2048), "2 KB");
        assert_eq!(bytes(300 * 1024 * 1024), "300 MB");
        assert_eq!(bytes(1_288_490_189), "1.2 GB");
        assert_eq!(bytes(1000 * 1024 * 1024), "1.0 GB");
    }

    #[test]
    fn formats_bytes_in_french() {
        assert_eq!(bytes_in(512, Lang::Fr), "512 o");
        assert_eq!(bytes_in(2048, Lang::Fr), "2 Ko");
        assert_eq!(bytes_in(300 * 1024 * 1024, Lang::Fr), "300 Mo");
        assert_eq!(bytes_in(2_791_728_742, Lang::Fr), "2,6 Go");
    }

    #[test]
    fn describes_shares() {
        assert_eq!(share(1.0), "a tiny slice");
        assert_eq!(share(25.0), "about a quarter");
        assert_eq!(share(50.0), "about half");
        assert_eq!(share(97.0), "almost all");
        assert_eq!(share_in(25.0, Lang::Fr), "environ un quart");
        assert_eq!(share_in(97.0, Lang::Fr), "presque tout");
    }

    #[test]
    fn counts_percentages_processes_and_lists() {
        assert_eq!(pct_in(93.6, Lang::En), "94%");
        assert_eq!(pct_in(93.6, Lang::Fr), "94\u{202f}%");
        assert_eq!(processes_in(1, Lang::Fr), "1 processus");
        assert_eq!(processes_in(3, Lang::En), "3 processes");
        let abc = ["a".to_string(), "b".into(), "c".into()];
        assert_eq!(list_in(&abc, Lang::En), "a, b and c");
        assert_eq!(list_in(&abc, Lang::Fr), "a, b et c");
    }
}
