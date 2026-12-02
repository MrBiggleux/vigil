//! Crash facts on Windows: the System and Application event logs, read with
//! `wevtutil` (any user may run it; the Security log, which needs rights, is
//! not used).

use super::{parse, Facts, Logs, APP_DAYS, DAYS, DAY_MS};
use crate::health::eventlog;
use crate::health::windows::{wevtutil, wevtutil_works};

fn within(days: u64) -> String {
    format!("TimeCreated[timediff(@SystemTime) <= {}]", days * DAY_MS)
}

fn providers(names: &[&str]) -> String {
    names
        .iter()
        .map(|n| format!("@Name='{n}'"))
        .collect::<Vec<_>>()
        .join(" or ")
}

pub fn gather() -> Facts {
    let crashes = crashes();
    let clues = wevtutil(
        "System",
        &format!(
            "*[System[Provider[{}] and {}]]",
            providers(&[
                "Microsoft-Windows-WHEA-Logger",
                "Microsoft-Windows-MemoryDiagnostics-Results",
                "disk",
                "stornvme",
                "storahci",
                "iaStorA",
                "iaStorAC",
                "Ntfs",
                "Microsoft-Windows-Ntfs",
                "volmgr",
                "Display",
                "nvlddmkm",
                "amdkmdag",
                "amdwddmg",
                "Microsoft-Windows-Kernel-Processor-Power",
                "Microsoft-Windows-Resource-Exhaustion-Detector",
                "Microsoft-Windows-UserPnp",
                "Microsoft-Windows-WindowsUpdateClient",
                "Service Control Manager",
                "Application Popup",
            ]),
            within(DAYS)
        ),
        1500,
        true,
    );
    // Only the events the rules use: the Ntfs, UserPnp, update and service
    // providers write many harmless ones.
    let clues = keep(
        &clues,
        &[
            ("Microsoft-Windows-WHEA-Logger", &[]),
            ("Microsoft-Windows-MemoryDiagnostics-Results", &[1101, 1102]),
            ("disk", &[7, 11, 51, 52, 153, 154]),
            ("stornvme", &[11, 129]),
            ("storahci", &[11, 129]),
            ("iaStorA", &[11, 129]),
            ("iaStorAC", &[11, 129]),
            ("Ntfs", &[55, 98, 137, 140]),
            ("Microsoft-Windows-Ntfs", &[55, 98, 137, 140]),
            ("volmgr", &[46, 161, 162]),
            ("Display", &[4101]),
            ("nvlddmkm", &[13, 14, 153]),
            ("amdkmdag", &[4101]),
            ("amdwddmg", &[4101]),
            ("Microsoft-Windows-Kernel-Processor-Power", &[37]),
            ("Microsoft-Windows-Resource-Exhaustion-Detector", &[2004]),
            ("Microsoft-Windows-UserPnp", &[20001, 20003]),
            ("Microsoft-Windows-WindowsUpdateClient", &[19]),
            ("Service Control Manager", &[7031, 7034]),
            // "X.exe - System Error: … VCRUNTIME140.dll was not found": an app that couldn't start.
            ("Application Popup", &[26]),
        ],
    );
    let apps = wevtutil(
        "Application",
        &format!(
            "*[System[((Provider[@Name='Application Error'] and EventID=1000) or \
             (Provider[@Name='Application Hang'] and EventID=1002) or \
             (Provider[@Name='Windows Error Reporting'] and EventID=1001) or \
             (Provider[@Name='.NET Runtime'] and EventID=1026) or \
             (Provider[@Name='SideBySide'] and (EventID=33 or EventID=35 or EventID=59))) and {}]]",
            within(APP_DAYS.max(DAYS))
        ),
        800,
        true,
    );
    let app_cutoff = now_ms().saturating_sub(APP_DAYS * DAY_MS);
    let apps = keep_apps(&apps, app_cutoff);
    let readable = !crashes.is_empty() || !clues.is_empty() || wevtutil_works();
    let logs = Logs {
        crashes,
        clues,
        apps,
        power: power(),
        readable,
    };
    parse(&logs, &last_alive)
}

fn crashes() -> String {
    wevtutil(
        "System",
        &format!(
            "*[System[((Provider[@Name='Microsoft-Windows-Kernel-Power'] and EventID=41) or \
             (Provider[{}] and EventID=1001)) and {}]]",
            providers(&["Microsoft-Windows-WER-SystemErrorReporting", "BugCheck"]),
            within(DAYS)
        ),
        200,
        true,
    )
}

/// Starts and shutdown requests: tells a crash from a shutdown that was asked
/// for but didn't finish cleanly.
fn power() -> String {
    wevtutil(
        "System",
        &format!(
            "*[System[((Provider[@Name='Microsoft-Windows-Kernel-General'] and (EventID=12 or EventID=13)) or \
             (Provider[@Name='User32'] and EventID=1074) or \
             (Provider[@Name='EventLog'] and EventID=6006) or \
             (Provider[@Name='Microsoft-Windows-Kernel-Power'] and EventID=109)) and {}]]",
            within(DAYS + 1)
        ),
        2000,
        true,
    )
}

/// Blue screens and other unexpected stops over 30 days, without the
/// shutdowns that were asked for (for the health check); `None` when the logs
/// can't be read.
pub(crate) fn stop_counts() -> Option<(u32, u32)> {
    let crashes = crashes();
    if crashes.is_empty() && !wevtutil_works() {
        return None;
    }
    let logs = Logs {
        crashes,
        power: power(),
        readable: true,
        ..Default::default()
    };
    let facts = parse(&logs, &|_| None);
    let blue = facts
        .incidents
        .iter()
        .filter(|i| i.kind == super::IncidentKind::BlueScreen)
        .count() as u32;
    Some((blue, facts.incidents.len() as u32 - blue))
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
}

/// The events of `xml` from the listed providers and ids (all ids if empty).
fn keep(xml: &str, rules: &[(&str, &[u32])]) -> String {
    xml.split("<Event ")
        .skip(1)
        .filter(|ev| {
            let provider = ev
                .split("<Provider Name=")
                .nth(1)
                .and_then(|r| r.get(1..))
                .and_then(|r| r.split(['\'', '"']).next())
                .unwrap_or("");
            let id: u32 = ev
                .split("<EventID")
                .nth(1)
                .and_then(|r| r.split('>').nth(1))
                .and_then(|r| r.split('<').next())
                .and_then(|v| v.trim().parse().ok())
                .unwrap_or(0);
            rules
                .iter()
                .any(|(p, ids)| *p == provider && (ids.is_empty() || ids.contains(&id)))
        })
        .map(|ev| format!("<Event {ev}"))
        .collect()
}

/// App crashes and hangs over a week; live kernel events over the whole period.
fn keep_apps(xml: &str, cutoff: u64) -> String {
    xml.split("<Event ")
        .skip(1)
        .filter(|ev| {
            ev.contains("Windows Error Reporting")
                || eventlog::times(ev).first().is_some_and(|t| *t >= cutoff)
        })
        .map(|ev| format!("<Event {ev}"))
        .collect()
}

/// The last event Windows wrote before the start that logged a crash: the
/// boot's own events ("the operating system started", Kernel-General 12)
/// come first, so the last event before that one.
fn last_alive(logged_ms: u64) -> Option<u64> {
    let boot = wevtutil(
        "System",
        &format!(
            "*[System[Provider[@Name='Microsoft-Windows-Kernel-General'] and EventID=12 and TimeCreated[@SystemTime<='{}']]]",
            iso(logged_ms)
        ),
        1,
        true,
    );
    let boot_ms = eventlog::times(&boot).into_iter().next()?;
    if logged_ms.saturating_sub(boot_ms) > 30 * 60_000 {
        return None;
    }
    let before = wevtutil(
        "System",
        &format!(
            "*[System[TimeCreated[@SystemTime<'{}']]]",
            iso(boot_ms.saturating_sub(1000))
        ),
        1,
        true,
    );
    eventlog::times(&before).into_iter().next()
}

/// Unix ms → "2026-11-19T14:32:10.000Z" for an event log query.
fn iso(ms: u64) -> String {
    let secs = ms / 1000;
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z",
        rem / 3600,
        rem / 60 % 60,
        rem % 60,
        ms % 1000
    )
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}
