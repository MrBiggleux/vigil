//! Hardware and system health (vigil-core `health`): checked at startup and
//! every few hours, never on the sampler's tick. A check that gets worse, or a
//! problem that goes away, is written to Activity (and notified).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use vigil_core::health::{self, Facts, HealthReport, SpaceSample, Status};
use vigil_core::journal::{Event, EventKind, EventLevel};
use vigil_core::tr;

const FILE: &str = "health.json";
/// The first check waits a little: startup is busy enough.
const FIRST_DELAY: Duration = Duration::from_secs(90);
const EVERY: Duration = Duration::from_secs(6 * 3600);
/// One free-space sample per this period, kept for this long.
const SPACE_EVERY_MS: u64 = 6 * 3600 * 1000;
const SPACE_KEEP_MS: u64 = 45 * 86_400_000;

/// What is remembered between runs.
#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Saved {
    statuses: HashMap<String, Status>,
    space: Vec<SpaceSample>,
}

#[derive(Default)]
pub struct HealthState {
    /// The last facts: checks can be re-assessed in another language without
    /// asking Windows again.
    facts: Mutex<Option<(Arc<Facts>, u64)>>,
    /// Only one collection at a time.
    running: Mutex<()>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
}

fn file(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join(FILE))
}

fn load(app: &AppHandle) -> Saved {
    file(app)
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save(app: &AppHandle, saved: &Saved) {
    if let Some(f) = file(app) {
        if let Some(dir) = f.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(f, serde_json::to_string(saved).unwrap_or_default());
    }
}

/// Asks Windows, assesses, records what changed. Blocking (a second or two).
fn run(app: &AppHandle) -> HealthReport {
    let state = app.state::<HealthState>();
    let _one = state.running.lock();
    let facts = Arc::new(health::gather());
    let now = now_ms();

    let mut saved = load(app);
    if let Some(system) = facts.volumes.iter().find(|v| v.system) {
        let last = saved.space.iter().map(|s| s.at_ms).max().unwrap_or(0);
        if now.saturating_sub(last) >= SPACE_EVERY_MS {
            saved.space.push(SpaceSample {
                at_ms: now,
                free: system.free,
            });
        }
        saved
            .space
            .retain(|s| now.saturating_sub(s.at_ms) <= SPACE_KEEP_MS);
    }

    let report = health::assess(&facts, &saved.space, now);
    for change in health::changes(&saved.statuses, &report) {
        if let Some(check) = report.checks.iter().find(|c| c.id == change.id) {
            crate::activity::record(app, event(check, change.after, now));
        }
    }
    saved.statuses = report
        .checks
        .iter()
        .map(|c| (c.id.clone(), c.status))
        .collect();
    save(app, &saved);

    if let Ok(mut cached) = state.facts.lock() {
        *cached = Some((facts, now));
    }
    let _ = app.emit("health", &report);
    report
}

fn event(check: &health::Check, status: Status, at_ms: u64) -> Event {
    let (level, kind, word) = match status {
        Status::Problem => (
            EventLevel::Critical,
            EventKind::Problem,
            tr!("problem", "problème"),
        ),
        Status::Watch => (
            EventLevel::Warning,
            EventKind::Problem,
            tr!("to keep an eye on", "à surveiller"),
        ),
        Status::Good => (
            EventLevel::Success,
            EventKind::Resolved,
            tr!("back to normal", "rentré dans l'ordre"),
        ),
    };
    let mut body = check.summary.clone();
    if let (Some(advice), true) = (&check.advice, status != Status::Good) {
        body.push_str("\n\n");
        body.push_str(advice);
    }
    Event {
        id: 0,
        at_ms,
        kind,
        level,
        title: tr!(
            format!("{}: {word}", check.title),
            format!("{}\u{202f}: {word}", check.title)
        ),
        body,
        subject: Some("health".into()),
        read: false,
    }
}

/// The last health checks, re-assessed from the cached facts (no Windows
/// query); `None` before the first check has run.
pub fn current(app: &AppHandle) -> Option<HealthReport> {
    let state = app.state::<HealthState>();
    let (facts, at) = state.facts.lock().ok().and_then(|f| f.clone())?;
    let mut report = health::assess(&facts, &load(app).space, now_ms());
    report.checked_at_ms = at;
    Some(report)
}

/// The system drive's free space over the last weeks (one sample per 6 h).
pub fn space_history(app: &AppHandle) -> Vec<SpaceSample> {
    load(app).space
}

/// Checks at startup (after a short delay) and every few hours.
pub fn start_watcher(app: &AppHandle) {
    let app = app.clone();
    let _ = thread::Builder::new()
        .name("vigil-health".into())
        .spawn(move || {
            thread::sleep(FIRST_DELAY);
            loop {
                run(&app);
                thread::sleep(EVERY);
            }
        });
}

/// The health checks. `refresh` asks Windows again; otherwise the last facts
/// are re-assessed (cheap, and in the current language).
#[tauri::command]
pub async fn health_check(
    refresh: bool,
    app: AppHandle,
    state: State<'_, HealthState>,
) -> Result<HealthReport, String> {
    if !refresh {
        let cached = state.facts.lock().ok().and_then(|f| f.clone());
        if let Some((facts, at)) = cached {
            let space = load(&app).space;
            let mut report = health::assess(&facts, &space, now_ms());
            report.checked_at_ms = at;
            return Ok(report);
        }
    }
    tauri::async_runtime::spawn_blocking(move || run(&app))
        .await
        .map_err(|e| e.to_string())
}
