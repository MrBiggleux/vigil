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
