//! Crashes (vigil-core `crashes`): read from Windows' event logs a little
//! after startup — when a crash is first known, since Windows logs it as it
//! starts again — and whenever the page asks. A crash Vigil hasn't seen yet is
//! written to Activity, with a way to investigate it.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::ctx::Ctx;
use serde::{Deserialize, Serialize};
use vigil_core::crashes::{
    self, AppsReport, Change, CrashReport, Facts, FaultKind, IncidentKind, LoadBefore,
};
use vigil_core::health::Area;
use vigil_core::journal::{Event, EventKind, EventLevel};
use vigil_core::tr;

const FILE: &str = "crashes.json";
const FIRST_DELAY: Duration = Duration::from_secs(120);
/// App crashes happen any time: the logs are read again this often.
const EVERY: Duration = Duration::from_secs(3600);
/// An app that fails this many times within a day is written to Activity.
const APP_ALERT_COUNT: usize = 2;
const DAY_MS: u64 = 86_400_000;
/// On first use, crashes this recent are still news.
const FIRST_RUN_NEWS_MS: u64 = 2 * 86_400_000;
/// Vigil's measurements this long before a crash describe the load.
const LOAD_WINDOW_MS: u64 = 10 * 60_000;
/// A Vigil measurement this close before Windows' restart is a sign of life.
const ALIVE_WINDOW_MS: u64 = 6 * 3_600_000;

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Saved {
    /// The newest crash already written to Activity (its logged time).
    last_seen_ms: Option<u64>,
    /// By app (executable, lower case): its newest problem already written to Activity.
    app_seen: std::collections::HashMap<String, u64>,
}

#[derive(Default)]
pub struct CrashState {
    facts: Mutex<Option<(Arc<Facts>, u64)>>,
    running: Mutex<()>,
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

fn load(app: &Ctx) -> Saved {
    file(app)
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save(app: &Ctx, saved: &Saved) {
    if let Some(f) = file(app) {
        if let Some(dir) = f.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(f, serde_json::to_string(saved).unwrap_or_default());
    }
}

/// The last thing Vigil measured before `t`, if it was running then.
fn vigil_alive(app: &Ctx, t: u64) -> Option<u64> {
    let stored = crate::history::read(app, t.saturating_sub(ALIVE_WINDOW_MS), t)?;
    stored.samples.last().map(|s| s.t).filter(|s| *s < t)
}

/// What Vigil measured in the minutes before a moment.
pub fn load_before(app: &Ctx, at: u64) -> Option<LoadBefore> {
    let stored = crate::history::read(app, at.saturating_sub(LOAD_WINDOW_MS), at + 30_000)?;
    let samples: Vec<_> = stored
        .samples
        .iter()
        .filter(|s| s.t <= at + 30_000)
        .collect();
    let last = samples.last()?;
    let mut apps: Vec<(String, u64, f32)> = last
        .a
        .iter()
        .map(|a| (stored.name(&a.0), a.2, a.1))
        .collect();
    apps.sort_by_key(|a| std::cmp::Reverse(a.1));
    apps.truncate(4);
    Some(LoadBefore {
        last_ms: last.t,
        cpu_max: samples.iter().map(|s| s.c).fold(0.0, f32::max),
        memory_max: samples.iter().map(|s| s.m).fold(0.0, f32::max),
        commit_max: samples.iter().filter_map(|s| s.k).reduce(f32::max),
        apps,
    })
}

/// Reads the logs (a few seconds), records new crashes in Activity.
fn run(app: &Ctx) -> Arc<Facts> {
    let state = app.state::<CrashState>();
    let _one = state.running.lock();
    let mut facts = crashes::gather();
    // Vigil's own history may know a later sign of life than Windows' logs.
    for i in &mut facts.incidents {
        if let Some(v) = vigil_alive(app, i.logged_ms) {
            if i.last_alive_ms.is_none_or(|a| v > a) {
                i.last_alive_ms = Some(v);
            }
        }
    }
    let facts = Arc::new(facts);
    let now = now_ms();

    let mut saved = load(app);
    let since = saved
        .last_seen_ms
        .unwrap_or(now.saturating_sub(FIRST_RUN_NEWS_MS));
    let mut new: Vec<_> = facts
        .incidents
        .iter()
        .filter(|i| i.logged_ms > since)
        .collect();
    new.sort_by_key(|i| i.logged_ms);
    if let Some(newest) = facts.incidents.iter().map(|i| i.logged_ms).max() {
        saved.last_seen_ms = Some(saved.last_seen_ms.unwrap_or(0).max(newest));
    } else if saved.last_seen_ms.is_none() {
        saved.last_seen_ms = Some(now);
    }
    save(app, &saved);
    if let Ok(mut cached) = state.facts.lock() {
        *cached = Some((facts.clone(), now));
    }
    for i in new {
        crate::activity::record(app, event(i, now));
    }
    app_events(app, &facts, now);
    let _ = app.emit("crashes", ());
    facts
}

/// Apps that failed several times within a day, not yet told: one Activity
/// event each (it can be made quiet like any recurring alert).
fn app_events(app: &Ctx, facts: &Facts, now: u64) {
    let mut saved = load(app);
    let mut changed = false;
    let report = assess_apps(app, facts);
    for v in &report.apps {
        let key = v.crash.app.to_lowercase();
        let recent: Vec<_> = v
            .crash
            .faults
            .iter()
            .filter(|f| now.saturating_sub(f.at_ms) <= DAY_MS)
            .collect();
        let newest = recent.iter().map(|f| f.at_ms).max().unwrap_or(0);
        if recent.len() < APP_ALERT_COUNT || saved.app_seen.get(&key).is_some_and(|s| *s >= newest)
        {
            continue;
        }
        saved.app_seen.insert(key.clone(), newest);
        changed = true;
        let n = recent.len();
        let only_hangs = recent.iter().all(|f| f.kind() == FaultKind::Hang);
        let title = if only_hangs {
            tr!(
                format!("{} froze {n} times in 24 hours", v.name),
                format!("{} s'est figée {n} fois en 24 heures", v.name)
            )
        } else {
            tr!(
                format!("{} crashed {n} times in 24 hours", v.name),
                format!("{} a planté {n} fois en 24 heures", v.name)
            )
        };
        let mut body = v.explanation.clone();
        if let Some(advice) = v.advice.first() {
            body.push_str("\n\n");
            body.push_str(advice);
        }
        crate::activity::record(
            app,
            Event {
                id: 0,
                at_ms: now,
                kind: EventKind::Problem,
                level: EventLevel::Warning,
                title,
                body,
                subject: Some("crashes:apps".into()),
                read: false,
                topic: Some(format!("app-crash:{key}")),
                quiet: false,
            },
        );
    }
    // Forget apps that have been quiet for a month.
    saved
        .app_seen
        .retain(|_, at| now.saturating_sub(*at) <= crashes::APP_DAYS * DAY_MS);
    if changed {
        save(app, &saved);
    }
}

/// The software changes Vigil recorded for an app (updates, installs), from
/// the Activity journal: matched by the app's display name.
fn app_changes(app: &Ctx, name: &str) -> Vec<Change> {
    let needle = name.to_lowercase();
    crate::activity::events(app)
        .into_iter()
        .filter(|e| {
            (e.kind == EventKind::Updates || e.subject.as_deref() == Some("updates"))
                && (e.title.to_lowercase().contains(&needle)
                    || e.body
                        .to_lowercase()
                        .lines()
                        .any(|l| l.starts_with(&needle)))
        })
        .map(|e| (e.at_ms, e.title))
        .collect()
}

/// The apps read in the current language (blocking: history files).
pub fn assess_apps(app: &Ctx, facts: &Facts) -> AppsReport {
    crashes::apps_assess(
        &facts.apps,
        &|t| load_before(app, t),
        &|name, _exe| app_changes(app, name),
        &|ms| when(ms),
    )
}

/// "today 14:32", "yesterday 09:05", "Tue 4 Nov 14:32".
fn when(ms: u64) -> String {
    use chrono::{Datelike, Local, TimeZone};
    let Some(d) = Local.timestamp_millis_opt(ms as i64).single() else {
        return String::new();
    };
    let now = Local::now();
    let time = d.format("%H:%M").to_string();
    if d.date_naive() == now.date_naive() {
        tr!(format!("today {time}"), format!("aujourd'hui {time}"))
    } else if d.date_naive() == (now - chrono::Duration::days(1)).date_naive() {
        tr!(format!("yesterday {time}"), format!("hier {time}"))
    } else {
        format!("{}/{:02} {time}", d.day(), d.month())
    }
}

fn event(i: &crashes::Incident, now: u64) -> Event {
    let code = i.stop_code.map(|c| match crashes::stop_code(c) {
        Some(s) => (
            format!("{} ({})", s.name, crashes::hex(c)),
            tr!(s.en, s.fr).to_owned(),
        ),
        None => (crashes::hex(c), String::new()),
    });
    let what = match (i.kind, &code) {
        (IncidentKind::BlueScreen, Some((name, meaning))) => tr!(
            format!("Blue screen {name}. {meaning}"),
            format!("Écran bleu {name}. {meaning}")
        ),
        (IncidentKind::BlueScreen, None) => {
            tr!("Windows showed a blue screen.", "Windows a affiché un écran bleu.").to_owned()
        }
        (IncidentKind::PowerButton, _) => tr!(
            "The power button was held down to switch it off, usually because it had frozen.",
            "Le bouton d'alimentation a été maintenu pour l'éteindre, en général parce qu'il était figé."
        )
        .to_owned(),
        (IncidentKind::SuddenStop, _) => tr!(
            "It stopped at once, without a blue screen: power cut, freeze or overheating.",
            "Il s'est arrêté net, sans écran bleu : coupure d'alimentation, blocage ou surchauffe."
        )
        .to_owned(),
    };
    Event {
        id: 0,
        at_ms: now,
        kind: EventKind::Problem,
        level: if i.kind == IncidentKind::BlueScreen {
            EventLevel::Critical
        } else {
            EventLevel::Warning
        },
        title: tr!(
            "Your PC stopped unexpectedly",
            "Votre PC s'est arrêté de façon inattendue"
        )
        .into(),
        body: format!(
            "{what}\n\n{}",
            tr!(
                "Open Crashes to see what happened just before, or ask the AI assistant to investigate.",
                "Ouvrez Plantages pour voir ce qui s'est passé juste avant, ou demandez à l'assistant IA d'enquêter."
            )
        ),
        subject: Some("crashes".into()),
        read: false,
        topic: Some("crashes".into()),
        quiet: false,
    }
}

/// Reads the logs a little after startup.
pub fn start_watcher(app: &Ctx) {
    let app = app.clone();
    let _ = thread::Builder::new()
        .name("vigil-crashes".into())
        .spawn(move || {
            thread::sleep(FIRST_DELAY);
            loop {
                run(&app);
                thread::sleep(EVERY);
            }
        });
}

/// The facts, read again when `refresh` (blocking: off the UI thread).
pub fn facts(app: &Ctx, refresh: bool) -> Arc<Facts> {
    if !refresh {
        let cached = app
            .state::<CrashState>()
            .facts
            .lock()
            .ok()
            .and_then(|f| f.clone());
        if let Some((facts, _)) = cached {
            return facts;
        }
    }
    run(app)
}

/// The cached facts, without asking Windows (`None` before the first read).
pub fn cached(app: &Ctx) -> Option<(Arc<Facts>, u64)> {
    app.state::<CrashState>()
        .facts
        .lock()
        .ok()
        .and_then(|f| f.clone())
}

/// Reads the facts in the current language (blocking: history files).
pub fn assess(app: &Ctx, facts: &Facts, checked_at_ms: u64) -> CrashReport {
    let mut report = crashes::assess(facts, &|t| load_before(app, t), now_ms());
    report.checked_at_ms = checked_at_ms;
    report
}

/// What else Vigil knows that helps the investigation: health checks about
/// the hardware, the graphics drivers (the machine itself is in the live report). No identifying
/// detail (serial numbers, names) is included.
pub fn context_lines(app: &Ctx) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(r) = crate::thermal::latest(app) {
        out.extend(
            vigil_core::thermal::lines(&r)
                .into_iter()
                .map(|l| format!("Temperature now: {l}")),
        );
    }
    if let Some(health) = crate::health::current(app) {
        for c in health.checks.iter().filter(|c| {
            matches!(
                c.area,
                Area::Disk
                    | Area::Memory
                    | Area::Temperature
                    | Area::Battery
                    | Area::Windows
                    | Area::Restart
            )
        }) {
            out.push(format!(
                "Health check, {} [{:?}]: {}{}",
                c.title,
                c.status,
                c.figure
                    .as_ref()
                    .map(|f| format!("{f} — "))
                    .unwrap_or_default(),
                c.summary
            ));
        }
    }
    let inventory = app
        .state::<crate::storage::InventoryState>()
        .0
        .lock()
        .ok()
        .and_then(|i| i.clone());
    if let Some(inv) = inventory {
        for g in inv
            .sections
            .iter()
            .flat_map(|s| &s.groups)
            .filter(|g| g.id == "graphics")
        {
            if let Some(t) = &g.table {
                for row in &t.rows {
                    // Adapter, memory, driver, driver date (the display mode is not needed).
                    out.push(format!(
                        "Graphics: {}",
                        row.iter()
                            .take(4)
                            .filter(|c| !c.is_empty())
                            .cloned()
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                }
            }
        }
    }
    out
}

/// The text the AI assistant investigates from (English, nothing identifying).
pub fn dossier(app: &Ctx, report: &CrashReport, facts: &Facts, apps: &AppsReport) -> String {
    use chrono::TimeZone;
    let local = |ms: u64| {
        chrono::Local
            .timestamp_millis_opt(ms as i64)
            .single()
            .map(|d| d.format("%a %Y-%m-%d %H:%M").to_string())
            .unwrap_or_default()
    };
    crashes::dossier(report, facts, Some(apps), &local, &context_lines(app))
}
