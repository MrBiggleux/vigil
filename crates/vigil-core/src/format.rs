//! Small helpers that turn numbers into words people actually use.

const KB: f64 = 1024.0;
const MB: f64 = KB * 1024.0;
const GB: f64 = MB * 1024.0;

/// `1_288_490_189` → `"1.2 GB"`.
pub fn bytes(value: u64) -> String {
    let v = value as f64;
    if v >= 0.95 * GB {
        format!("{:.1} GB", v / GB)
    } else if v >= MB {
        format!("{:.0} MB", v / MB)
    } else if v >= KB {
        format!("{:.0} KB", v / KB)
    } else {
        format!("{value} B")
    }
}

/// A rough, human description of a percentage ("about a quarter").
pub fn share(pct: f64) -> &'static str {
    match pct {
        p if p < 2.0 => "a tiny slice",
        p if p < 8.0 => "a small share",
        p if p < 15.0 => "about a tenth",
        p if p < 22.0 => "about a fifth",
        p if p < 29.0 => "about a quarter",
        p if p < 40.0 => "about a third",
        p if p < 60.0 => "about half",
        p if p < 70.0 => "about two thirds",
        p if p < 85.0 => "about three quarters",
        _ => "almost all",
    }
}

/// `1` → `"1 process"`, `3` → `"3 processes"`.
pub fn processes(count: usize) -> String {
    if count == 1 {
        "1 process".into()
    } else {
        format!("{count} processes")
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
    fn describes_shares() {
        assert_eq!(share(1.0), "a tiny slice");
        assert_eq!(share(25.0), "about a quarter");
        assert_eq!(share(50.0), "about half");
        assert_eq!(share(97.0), "almost all");
    }
}
