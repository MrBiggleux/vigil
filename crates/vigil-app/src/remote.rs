//! Remote access (vigil-core `remote`): someone controlling this PC from
//! elsewhere, written to Activity as it starts and ends, even when the person
//! in front of the PC doesn't notice.
//!
//! - Every few seconds: the live evidence (the processes a tool runs only
//!   during a session, Windows' Remote Desktop sessions).
//! - When a tool's log changes, when a session ends, and every minute: the
//!   logs. A session that ended is written with what its log says (who,
//!   which account, file transfer or control); a connection seen only in a
//!   log (AnyDesk, which has no live sign, or one made while Vigil wasn't
//!   running) is written from the log alone.
//!
//! Names and addresses stay in the second paragraph of an event's text: the
//! AI assistant only reads the first.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::ctx::Ctx;
use vigil_core::journal::{Event, EventKind, EventLevel};
use vigil_core::remote::{self, Live, LocalTime, Past, Proc, SessionKind, Tool};
use vigil_core::tr;

const FILE: &str = "remote-access.json";
const TICK: Duration = Duration::from_secs(5);
/// The Remote Desktop log changes without a file to watch: read this often.
const LOGS_EVERY_MS: u64 = 60_000;
/// A session that ended waits this long for its line in the tool's log.
const WAIT_FOR_LOG_MS: u64 = 90_000;
/// Connections this recent are written (on first use, without notifying).
const FIRST_RUN_MS: u64 = 30 * 86_400_000;
const MAX_SEEN: usize = 1000;

/// A live session Vigil follows.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tracked {
    #[serde(flatten)]
    pub live: Live,
    pub since_ms: u64,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Saved {
    /// Log entries already written ("tool:start ms").
    seen: Vec<String>,
}

#[derive(Default)]
pub struct RemoteState {
    live: Mutex<Vec<Tracked>>,
    installed: Mutex<Vec<Tool>>,
    /// The log entries already written (see `key`).
    seen: Mutex<HashSet<String>>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
}

fn file(app: &Ctx) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join(FILE))
}

fn load(app: &Ctx) -> Option<Saved> {
    file(app)
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
}

fn save(app: &Ctx, seen: &HashSet<String>) {
    let Some(f) = file(app) else { return };
    if let Some(dir) = f.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let mut list: Vec<&String> = seen.iter().collect();
    // Keep the newest (the key ends with the start time).
    list.sort_by_key(|k| {
        std::cmp::Reverse(k.rsplit(':').next().and_then(|t| t.parse::<u64>().ok()))
    });
    list.truncate(MAX_SEEN);
    let saved = Saved {
        seen: list.into_iter().cloned().collect(),
    };
    let _ = std::fs::write(f, serde_json::to_string(&saved).unwrap_or_default());
}

fn key(p: &Past) -> String {
    format!("{}:{}", p.tool.key(), p.started_ms)
}

/// The sessions in progress, oldest first.
pub fn live(app: &Ctx) -> Vec<Tracked> {
    app.state::<RemoteState>()
        .live
        .lock()
        .map(|l| l.clone())
        .unwrap_or_default()
}

/// The remote access tools installed and ready to accept a connection.
pub fn installed(app: &Ctx) -> Vec<Tool> {
    app.state::<RemoteState>()
        .installed
        .lock()
        .map(|l| l.clone())
        .unwrap_or_default()
}

/// A log's local time → Unix ms.
fn local_ms(t: LocalTime) -> Option<u64> {
    use chrono::{Local, NaiveDate, TimeZone};
    let naive =
        NaiveDate::from_ymd_opt(t.year, t.month, t.day)?.and_hms_opt(t.hour, t.minute, t.second)?;
    let local = Local.from_local_datetime(&naive).earliest()?;
    u64::try_from(local.timestamp_millis()).ok()
}

/// "14:32", or "Tue 1/12 14:32" for another day.
fn when(ms: u64) -> String {
    use chrono::{Datelike, Local, TimeZone};
    let Some(d) = Local.timestamp_millis_opt(ms as i64).single() else {
        return String::new();
    };
    let time = d.format("%H:%M").to_string();
    if d.date_naive() == Local::now().date_naive() {
        time
    } else if d.date_naive() == (Local::now() - chrono::Duration::days(1)).date_naive() {
        tr!(format!("yesterday {time}"), format!("hier {time}"))
    } else {
        format!("{}/{:02} {time}", d.day(), d.month())
    }
}

fn duration(ms: u64) -> String {
    let min = (ms / 60_000).max(1);
    if min < 60 {
        format!("{min}\u{a0}min")
    } else {
        format!("{}\u{a0}h\u{a0}{:02}", min / 60, min % 60)
    }
}

/// Who, from where, which account: the event's second paragraph.
fn identity(
    who: Option<&str>,
    account: Option<&str>,
    from: Option<&str>,
    extra: Option<&str>,
) -> String {
    let mut parts = Vec::new();
    if let Some(w) = who {
        parts.push(tr!(format!("By: {w}"), format!("Par : {w}")));
    }
    if let Some(f) = from {
        parts.push(tr!(format!("From: {f}"), format!("Depuis : {f}")));
    }
    if let Some(a) = account {
        parts.push(tr!(
            format!("Windows account: {a}"),
            format!("Compte Windows : {a}")
        ));
    }
    if let Some(e) = extra {
        parts.push(e.to_owned());
    }
    parts.join(" · ")
}

fn event(
    at_ms: u64,
    kind: EventKind,
    level: EventLevel,
    tool: Tool,
    title: String,
    body: String,
) -> Event {
    Event {
        id: 0,
        at_ms,
        kind,
        level,
        title,
        body,
        subject: Some(format!("remote:{}", tool.key())),
        read: false,
        topic: Some(format!("remote:{}", tool.key())),
        quiet: false,
    }
}

fn started(t: &Tracked) -> Event {
    let l = &t.live;
    let tool = l.tool.label();
    let since = when(t.since_ms);
    let (title, text, level) = if !l.sure {
        (
            tr!(format!("{tool} opened"), format!("{tool} ouvert")),
            tr!(
                format!("{tool} is open on this PC since {since}: it lets someone see the screen and take control once you share a code. Vigil can't tell whether anyone is connected."),
                format!("{tool} est ouvert sur ce PC depuis {since} : il permet à quelqu'un de voir l'écran et d'en prendre le contrôle une fois un code partagé. Vigil ne peut pas savoir si quelqu'un est connecté.")
            ),
            EventLevel::Info,
        )
    } else if l.tool == Tool::RemoteDesktop {
        (
            tr!(
                "Remote Desktop session in progress",
                "Session Bureau à distance en cours"
            )
            .to_owned(),
            tr!(
                format!("Someone has been connected to this PC with Remote Desktop since {since}."),
                format!("Quelqu'un est connecté à ce PC avec le Bureau à distance depuis {since}.")
            ),
            EventLevel::Warning,
        )
    } else {
        (
            tr!(format!("{tool}: this PC is being controlled remotely"), format!("{tool} : ce PC est contrôlé à distance")),
            tr!(
                format!("A {tool} session has been open on this PC since {since}: someone sees the screen and can use the mouse and keyboard."),
                format!("Une session {tool} est ouverte sur ce PC depuis {since} : quelqu'un voit l'écran et peut se servir de la souris et du clavier.")
            ),
            EventLevel::Warning,
        )
    };
    let how = tr!(
        format!("Seen by: {}", l.evidence),
        format!("Vu par : {}", l.evidence)
    );
    let id = identity(None, l.account.as_deref(), l.from.as_deref(), Some(&how));
    event(
        t.since_ms,
        EventKind::Problem,
        level,
        l.tool,
        title,
        format!("{text}\n\n{id}"),
    )
}

fn ended(t: &Tracked, end_ms: u64, past: Option<&Past>) -> Event {
    let l = &t.live;
    let tool = l.tool.label();
    let start = past.map_or(t.since_ms, |p| p.started_ms.min(t.since_ms));
    let end = past.and_then(|p| p.ended_ms).unwrap_or(end_ms);
    let length = duration(end.saturating_sub(start));
    let what = past.map_or(SessionKind::Control, |p| p.kind).text();
    let title = if l.sure {
        tr!(
            format!("{tool} session ended ({length})"),
            format!("Session {tool} terminée ({length})")
        )
    } else {
        tr!(format!("{tool} closed"), format!("{tool} fermé"))
    };
    let text = tr!(
        format!("From {} to {}: {what}.", when(start), when(end)),
        format!("De {} à {} : {what}.", when(start), when(end))
    );
    let id = identity(
        past.and_then(|p| p.who.as_deref()),
        past.and_then(|p| p.account.as_deref())
            .or(l.account.as_deref()),
        past.and_then(|p| p.from.as_deref()).or(l.from.as_deref()),
        None,
    );
    let body = if id.is_empty() {
        text
    } else {
        format!("{text}\n\n{id}")
    };
    event(
        end,
        EventKind::Resolved,
        EventLevel::Info,
        l.tool,
        title,
        body,
    )
}

/// A connection known only from a log.
fn from_log(p: &Past, while_away: bool, level: EventLevel) -> Event {
    let tool = p.tool.label();
    let at = when(p.started_ms);
    let title = match (p.kind, while_away) {
        (SessionKind::Refused, _) => tr!(
            format!("{tool}: connection refused"),
            format!("{tool} : connexion refusée")
        ),
        (_, true) => tr!(
            format!("{tool}: this PC was controlled while Vigil wasn't running"),
            format!("{tool} : ce PC a été contrôlé pendant que Vigil ne tournait pas")
        ),
        (_, false) if p.tool == Tool::RemoteDesktop => {
            tr!("Remote Desktop connection", "Connexion Bureau à distance").to_owned()
        }
        (_, false) => tr!(
            format!("{tool}: incoming connection"),
            format!("{tool} : connexion entrante")
        ),
    };
    let text = match (p.kind, p.ended_ms) {
        (SessionKind::Refused, _) => tr!(
            format!("Someone tried to connect to this PC with {tool} at {at}; it was refused."),
            format!("Quelqu'un a tenté de se connecter à ce PC avec {tool} à {at} ; la connexion a été refusée.")
        ),
        (k, Some(end)) => tr!(
            format!("From {at} to {} ({}): {}.", when(end), duration(end.saturating_sub(p.started_ms)), k.text()),
            format!("De {at} à {} ({}) : {}.", when(end), duration(end.saturating_sub(p.started_ms)), k.text())
        ),
        (k, None) => tr!(
            format!("{} at {at}{}.", capital(k.text()), p.how.as_deref().map(|h| format!(", {h}")).unwrap_or_default()),
            format!("{} à {at}{}.", capital(k.text()), p.how.as_deref().map(|h| format!(", {h}")).unwrap_or_default())
        ),
    };
    let id = identity(
        p.who.as_deref(),
        p.account.as_deref(),
        p.from.as_deref(),
        None,
    );
    let body = if id.is_empty() {
        text
    } else {
        format!("{text}\n\n{id}")
    };
    event(p.started_ms, EventKind::Problem, level, p.tool, title, body)
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

/// Runs in the background for as long as Vigil does.
pub fn start_watcher(app: &Ctx) {
    let app = app.clone();
    let _ = thread::Builder::new()
        .name("vigil-remote".into())
        .spawn(move || watch(&app));
}

/// The processes of the latest measurement.
fn processes(app: &Ctx) -> Vec<(u32, String, String)> {
    crate::latest_report(app)
        .map(|r| {
            r.snapshot
                .apps
                .iter()
                .flat_map(|a| &a.processes)
                .map(|p| (p.pid, p.name.clone(), p.command_line.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

fn watch(app: &Ctx) {
    let state = app.state::<RemoteState>();
    let started_at = now_ms();
    let saved = load(app);
    let first_run = saved.is_none();
    if let Ok(mut seen) = state.seen.lock() {
        *seen = saved
            .map(|s| s.seen.into_iter().collect())
            .unwrap_or_default();
    }
    // Sessions that ended, waiting for their line in the log.
    let mut ending: Vec<(Tracked, u64)> = Vec::new();
    let mut logs_read_ms = 0u64;
    let mut logs_changed = 0u64;
    let mut first_reading = true;
    loop {
        let now = now_ms();
        let procs = processes(app);
        let list: Vec<Proc> = procs
            .iter()
            .map(|(pid, name, cmd)| Proc {
                pid: *pid,
                name,
                command_line: cmd,
            })
            .collect();
        // Before the first measurement, no process list: nothing to compare.
        let found = if procs.is_empty() {
            None
        } else {
            Some(remote::now(&list))
        };

        let mut changed = false;
        if let Some(found) = found {
            if let Ok(mut i) = state.installed.lock() {
                if *i != found.installed {
                    *i = found.installed;
                    changed = true;
                }
            }
            let mut news = Vec::new();
            if let Ok(mut tracked) = state.live.lock() {
                // Gone: ended now.
                let (stay, gone): (Vec<Tracked>, Vec<Tracked>) = tracked
                    .drain(..)
                    .partition(|t| found.live.iter().any(|l| l.key == t.live.key));
                *tracked = stay;
                for t in gone {
                    changed = true;
                    if t.live.sure && t.live.tool != Tool::RemoteDesktop {
                        ending.push((t, now));
                    } else {
                        news.push(ended(&t, now, None));
                    }
                }
                // New: started now.
                for l in found.live {
                    if !tracked.iter().any(|t| t.live.key == l.key) {
                        let t = Tracked {
                            live: l,
                            since_ms: now,
                        };
                        news.push(started(&t));
                        tracked.push(t);
                        changed = true;
                    }
                }
            }
            for e in news {
                crate::activity::record(app, e);
            }
        }

        // The logs.
        let stamp = remote::logs_changed_ms();
        let due = first_reading
            || stamp != logs_changed
            || !ending.is_empty()
            || now.saturating_sub(logs_read_ms) >= LOGS_EVERY_MS;
        if due {
            logs_changed = stamp;
            logs_read_ms = now;
            let history = remote::history(&remote::logs(), &local_ms);
            let live = live(app);
            let mut events = Vec::new();
            if let Ok(mut seen) = state.seen.lock() {
                let before = seen.len();
                for p in &history {
                    let k = key(p);
                    if seen.contains(&k) {
                        continue;
                    }
                    // A session that just ended: written with the log's details.
                    if let Some(i) = ending
                        .iter()
                        .position(|(t, _)| remote::same(t.since_ms, t.live.tool, p))
                    {
                        let (t, end) = ending.remove(i);
                        events.push(ended(&t, end, Some(p)));
                        seen.insert(k);
                        continue;
                    }
                    // Seen live and still going: its end will be written.
                    if live
                        .iter()
                        .any(|t| remote::same(t.since_ms, t.live.tool, p))
                        || (p.tool == Tool::RemoteDesktop
                            && p.ended_ms.is_none()
                            && live.iter().any(|t| t.live.tool == Tool::RemoteDesktop))
                    {
                        seen.insert(k);
                        continue;
                    }
                    // A Remote Desktop session still open is written live.
                    if p.tool == Tool::RemoteDesktop && p.ended_ms.is_none() {
                        continue;
                    }
                    // Older than the logs Vigil reads on first use: not news.
                    if now.saturating_sub(p.started_ms) > FIRST_RUN_MS {
                        seen.insert(k);
                        continue;
                    }
                    let away = p.ended_ms.unwrap_or(p.started_ms) < started_at;
                    let level = if first_run && away {
                        EventLevel::Info
                    } else {
                        EventLevel::Warning
                    };
                    events.push(from_log(p, away, level));
                    seen.insert(k);
                }
                if seen.len() != before {
                    save(app, &seen);
                }
            }
            first_reading = false;
            // Ended without a line in the log (or a log Vigil can't read).
            let (late, wait): (Vec<_>, Vec<_>) = ending
                .drain(..)
                .partition(|(_, end)| now.saturating_sub(*end) >= WAIT_FOR_LOG_MS);
            ending = wait;
            for (t, end) in late {
                events.push(ended(&t, end, None));
            }
            for e in events {
                crate::activity::record(app, e);
                changed = true;
            }
        }
        if changed {
            let _ = app.emit("remote", ());
        }
        thread::sleep(TICK);
    }
}
