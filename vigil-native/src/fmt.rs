//! Numbers for the screen, in the current language (decimal comma and a
//! narrow no-break space before % and units in French).

use vigil_core::i18n::{self, Lang};

fn fr() -> bool {
    i18n::current() == Lang::Fr
}

/// `1.5` → "1.5" / "1,5".
pub fn num(value: f64, decimals: usize) -> String {
    let s = format!("{value:.decimals$}");
    if fr() {
        s.replace('.', ",")
    } else {
        s
    }
}

/// `12.34` → "12.3%" / "12,3 %".
pub fn pct(value: f64, decimals: usize) -> String {
    if fr() {
        format!("{}\u{202f}%", num(value, decimals))
    } else {
        format!("{}%", num(value, decimals))
    }
}

pub fn bytes(value: u64) -> String {
    vigil_core::format::bytes(value)
}

/// Bytes per second; "—" for nothing.
pub fn rate(value: u64) -> String {
    if value == 0 {
        "—".into()
    } else {
        format!("{}/s", bytes(value))
    }
}

/// "il y a 5 s", "il y a 3 min" — for the charts' left edge and tooltips.
pub fn ago(ms: u64) -> String {
    let s = (ms / 1000) as u32;
    if s < 5 {
        return vigil_core::tr!("now", "maintenant").into();
    }
    if s < 60 {
        return vigil_core::tr!(format!("{s} s ago"), format!("il y a {s}\u{a0}s"));
    }
    let m = s / 60;
    if m < 60 {
        return vigil_core::tr!(format!("{m} min ago"), format!("il y a {m}\u{a0}min"));
    }
    let h = m / 60;
    vigil_core::tr!(format!("{h} h ago"), format!("il y a {h}\u{a0}h"))
}

// ---------- dates and durations (local time) ----------

use chrono::{DateTime, Datelike, Local, TimeZone};

fn local(ms: u64) -> DateTime<Local> {
    Local
        .timestamp_millis_opt(ms as i64)
        .single()
        .unwrap_or_else(Local::now)
}

const WEEKDAYS_EN: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];
const WEEKDAYS_FR: [&str; 7] = [
    "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche",
];
const WEEKDAYS_SHORT_EN: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const WEEKDAYS_SHORT_FR: [&str; 7] = ["lun.", "mar.", "mer.", "jeu.", "ven.", "sam.", "dim."];
const MONTHS_EN: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const MONTHS_FR: [&str; 12] = [
    "janvier",
    "février",
    "mars",
    "avril",
    "mai",
    "juin",
    "juillet",
    "août",
    "septembre",
    "octobre",
    "novembre",
    "décembre",
];
const MONTHS_SHORT_EN: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sept", "Oct", "Nov", "Dec",
];
const MONTHS_SHORT_FR: [&str; 12] = [
    "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.",
    "déc.",
];

/// "Monday" / "lundi" for 0 = Monday.
pub fn weekday(day: usize, long: bool) -> &'static str {
    let d = day % 7;
    match (fr(), long) {
        (true, true) => WEEKDAYS_FR[d],
        (true, false) => WEEKDAYS_SHORT_FR[d],
        (false, true) => WEEKDAYS_EN[d],
        (false, false) => WEEKDAYS_SHORT_EN[d],
    }
}

fn month(m0: usize, long: bool) -> &'static str {
    let m = m0 % 12;
    match (fr(), long) {
        (true, true) => MONTHS_FR[m],
        (true, false) => MONTHS_SHORT_FR[m],
        (false, true) => MONTHS_EN[m],
        (false, false) => MONTHS_SHORT_EN[m],
    }
}

/// Capital first letter: "lundi 9 novembre" → "Lundi 9 novembre".
pub fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

/// "14:32".
pub fn clock(ms: u64) -> String {
    local(ms).format("%H:%M").to_string()
}

fn same_day(a: &DateTime<Local>, b: &DateTime<Local>) -> bool {
    a.date_naive() == b.date_naive()
}

/// The journal's day headings: "Today", "Yesterday", "Monday 9 November".
pub fn day_heading(ms: u64) -> String {
    let d = local(ms);
    let now = Local::now();
    if same_day(&d, &now) {
        return vigil_core::tr!("Today", "Aujourd'hui").into();
    }
    if same_day(&d, &(now - chrono::Duration::days(1))) {
        return vigil_core::tr!("Yesterday", "Hier").into();
    }
    let wd = d.weekday().num_days_from_monday() as usize;
    capitalize(&format!(
        "{} {} {}",
        weekday(wd, true),
        d.day(),
        month(d.month0() as usize, true)
    ))
}

/// The timeline's moments: "today 14:32", "yesterday 09:05", "Tue 4 Nov 14:32".
pub fn when(ms: u64) -> String {
    let d = local(ms);
    let now = Local::now();
    let time = clock(ms);
    if same_day(&d, &now) {
        return vigil_core::tr!(format!("today {time}"), format!("aujourd'hui {time}"));
    }
    if same_day(&d, &(now - chrono::Duration::days(1))) {
        return vigil_core::tr!(format!("yesterday {time}"), format!("hier {time}"));
    }
    let wd = d.weekday().num_days_from_monday() as usize;
    format!(
        "{} {} {} {time}",
        weekday(wd, false),
        d.day(),
        month(d.month0() as usize, false)
    )
}

/// "Wednesday 4 Nov, 14:26" / "mercredi 4 nov., 14:26".
pub fn long_moment(ms: u64) -> String {
    let d = local(ms);
    let wd = d.weekday().num_days_from_monday() as usize;
    format!(
        "{} {} {}, {}",
        weekday(wd, true),
        d.day(),
        month(d.month0() as usize, false),
        clock(ms)
    )
}

/// The day of the week of a moment, 0 = Monday.
pub fn weekday_of(ms: u64) -> usize {
    local(ms).weekday().num_days_from_monday() as usize
}

/// "2 – 8 Nov 2026" for a report (its `to` is the next day's midnight).
pub fn period(from: u64, to: u64) -> String {
    let a = local(from);
    let b = local(to.saturating_sub(1));
    let end = format!(
        "{} {} {}",
        b.day(),
        month(b.month0() as usize, false),
        b.year()
    );
    if a.month() == b.month() {
        format!("{} – {end}", a.day())
    } else {
        format!("{} {} – {end}", a.day(), month(a.month0() as usize, false))
    }
}

/// "9 November 2026" / "9 novembre 2026".
pub fn date(ms: u64) -> String {
    let d = local(ms);
    format!(
        "{} {} {}",
        d.day(),
        month(d.month0() as usize, true),
        d.year()
    )
}

/// "4 minutes ago", "3 hours ago", "2 days ago" (the web's relative format).
pub fn relative(ms: u64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default();
    let s = now.saturating_sub(ms) / 1000;
    if s < 60 {
        return vigil_core::tr!("just now", "à l'instant").into();
    }
    let (n, en, fr_one, fr_many) = if s < 3600 {
        (s / 60, "minute", "minute", "minutes")
    } else if s < 86_400 {
        (s / 3600, "hour", "heure", "heures")
    } else {
        (s / 86_400, "day", "jour", "jours")
    };
    if fr() {
        format!("il y a {n}\u{a0}{}", if n > 1 { fr_many } else { fr_one })
    } else {
        format!("{n} {en}{} ago", if n > 1 { "s" } else { "" })
    }
}

/// Thousands grouped: "340 580" / "340,580".
pub fn int(n: u64) -> String {
    let digits = n.to_string();
    let sep = if fr() { "\u{202f}" } else { "," };
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push_str(sep);
        }
        out.push(c);
    }
    out
}

/// "45 min", "1 h 12", "37 h".
pub fn hours(ms: u64) -> String {
    let m = ((ms as f64) / 60_000.0).round() as u64;
    if m < 60 {
        return format!("{m}\u{a0}min");
    }
    if m >= 10 * 60 || m.is_multiple_of(60) {
        return format!("{}\u{a0}h", ((m as f64) / 60.0).round() as u64);
    }
    format!("{}\u{a0}h\u{a0}{:02}", m / 60, m % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_read_like_the_web_version() {
        assert_eq!(hours(45 * 60_000), "45\u{a0}min");
        assert_eq!(hours(72 * 60_000), "1\u{a0}h\u{a0}12");
        assert_eq!(hours(37 * 3_600_000), "37\u{a0}h");
        assert_eq!(hours(2 * 3_600_000), "2\u{a0}h");
    }
}
