//! Friendly sizes and dates.

use chrono::{DateTime, Datelike, Local};
use std::time::SystemTime;

pub fn size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut v = bytes as f64;
    let mut unit = 0;
    while v >= 1024.0 && unit < UNITS.len() - 1 {
        v /= 1024.0;
        unit += 1;
    }
    if v >= 100.0 {
        format!("{v:.0} {}", UNITS[unit])
    } else {
        format!("{v:.1} {}", UNITS[unit])
    }
}

/// "Today 14:32", "Yesterday 09:10", "Mon 11:02" (this week), "12 Mar", "12 Mar 2023".
pub fn date(time: Option<SystemTime>) -> String {
    let Some(time) = time else {
        return String::new();
    };
    let dt: DateTime<Local> = time.into();
    let now = Local::now();
    let days = (now.date_naive() - dt.date_naive()).num_days();
    match days {
        0 => format!("Today {}", dt.format("%H:%M")),
        1 => format!("Yesterday {}", dt.format("%H:%M")),
        2..=6 => dt.format("%a %H:%M").to_string(),
        _ if dt.year() == now.year() => dt.format("%-d %b").to_string(),
        _ => dt.format("%-d %b %Y").to_string(),
    }
}

/// Full timestamp for the details panel.
pub fn date_long(time: Option<SystemTime>) -> String {
    time.map(|t| {
        DateTime::<Local>::from(t)
            .format("%-d %B %Y, %H:%M")
            .to_string()
    })
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_sizes() {
        assert_eq!(size(10), "10 B");
        assert_eq!(size(1536), "1.5 KB");
        assert_eq!(size(250 * 1024 * 1024), "250 MB");
    }

    #[test]
    fn formats_recent_dates() {
        assert!(date(Some(SystemTime::now())).starts_with("Today"));
        assert_eq!(date(None), "");
    }
}
