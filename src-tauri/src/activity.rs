//! Activity journal and notifications.
//!
//! Runs on the sampler thread, so events are recorded (and system
//! notifications shown) even while the window is hidden in the tray. The
//! journal is saved to disk: what happened while you were away survives a
//! restart.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_notification::NotificationExt;
use vigil_core::journal::{self, Detector, Event, EventKind, EventLevel, Journal};
use vigil_core::Report;

const JOURNAL_FILE: &str = "activity.json";
const SETTINGS_FILE: &str = "notifications.json";
const DISK_CHECK_EVERY: Duration = Duration::from_secs(300);
const DISK_COOLDOWN_MS: u64 = 6 * 3600 * 1000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NotifySettings {
    /// Show Windows notifications at all.
    pub system: bool,
    /// Lowest level that triggers a system notification.
    pub min_level: EventLevel,
    /// Only notify the system when Vigil's window is not in front.
    pub only_in_background: bool,
    /// Also notify when things go back to normal.
    pub resolved: bool,
}

impl Default for NotifySettings {
    fn default() -> Self {
        Self {
            system: true,
            min_level: EventLevel::Warning,
            only_in_background: true,
            resolved: true,
        }
    }
}

pub struct ActivityState {
    journal: Mutex<Journal>,
    detector: Mutex<Detector>,
    settings: Mutex<NotifySettings>,
    last_disk_check: Mutex<Option<Instant>>,
    disk_alerts: Mutex<HashMap<String, u64>>,
    dir: Option<PathBuf>,
}

impl ActivityState {
    pub fn load(app: &AppHandle) -> Self {
        let dir = app.path().app_data_dir().ok();
        let read = |name: &str| {
            dir.as_ref()
                .and_then(|d| std::fs::read_to_string(d.join(name)).ok())
        };
        Self {
            journal: Mutex::new(
                read(JOURNAL_FILE)
                    .and_then(|s| serde_json::from_str(&s).ok())
                    .unwrap_or_default(),
            ),
            detector: Mutex::new(Detector::new()),
            settings: Mutex::new(
                read(SETTINGS_FILE)
                    .and_then(|s| serde_json::from_str(&s).ok())
                    .unwrap_or_default(),
            ),
            last_disk_check: Mutex::new(None),
            disk_alerts: Mutex::new(HashMap::new()),
            dir,
        }
    }

    fn save(&self, name: &str, value: &impl Serialize) {
        let Some(dir) = &self.dir else { return };
        let _ = std::fs::create_dir_all(dir);
        if let Ok(json) = serde_json::to_string(value) {
            let _ = std::fs::write(dir.join(name), json);
        }
    }

    pub fn unread(&self) -> usize {
        self.journal.lock().map(|j| j.unread()).unwrap_or(0)
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
}

/// Called after every measurement.
pub fn observe(app: &AppHandle, report: &Report) {
    let state = app.state::<ActivityState>();
    let mut events = state
        .detector
        .lock()
        .map(|mut d| d.observe(report))
        .unwrap_or_default();

    // Low disk space, checked every few minutes.
    let due = state
        .last_disk_check
        .lock()
        .map(|mut last| {
            let due = last.is_none_or(|t| t.elapsed() >= DISK_CHECK_EVERY);
            if due {
                *last = Some(Instant::now());
            }
            due
        })
        .unwrap_or(false);
    if due {
        let now = now_ms();
        for v in vigil_core::disk::volumes()
            .into_iter()
            .filter(|v| !v.removable && v.total > 0)
        {
            let free_pct = v.available as f64 * 100.0 / v.total as f64;
            if free_pct >= 10.0 {
                continue;
            }
            let mut alerts = state.disk_alerts.lock().unwrap_or_else(|e| e.into_inner());
            if alerts
                .get(&v.mount_point)
                .is_some_and(|t| now.saturating_sub(*t) < DISK_COOLDOWN_MS)
            {
                continue;
            }
            alerts.insert(v.mount_point.clone(), now);
            events.push(Event {
                id: 0,
                at_ms: now,
                kind: EventKind::Problem,
                level: if free_pct < 5.0 {
                    EventLevel::Critical
                } else {
                    EventLevel::Warning
                },
                title: {
                    let drive = v.mount_point.trim_end_matches('\\');
                    vigil_core::tr!(
                        format!("Drive {drive} is almost full"),
                        format!("Le lecteur {drive} est presque plein")
                    )
                },
                body: vigil_core::tr!(
                    format!(
                        "{}\n\nOpen Storage → Clean up to free some space.",
                        v.verdict
                    ),
                    format!(
                        "{}\n\nOuvrez Stockage → Nettoyage pour libérer de la place.",
                        v.verdict
                    )
                ),
                subject: Some("storage".into()),
                read: false,
            });
        }
    }

    for event in events {
        record(app, event);
    }
}

/// Adds an event: journal, UI, and (if enabled) a system notification.
pub fn record(app: &AppHandle, event: Event) {
    let state = app.state::<ActivityState>();
    let event = {
        let Ok(mut journal) = state.journal.lock() else {
            return;
        };
        let e = journal.push(event);
        state.save(JOURNAL_FILE, &*journal);
        e
    };
    let _ = app.emit("activity", &event);

    let settings = state.settings.lock().map(|s| s.clone()).unwrap_or_default();
    let in_front = app
        .get_webview_window("main")
        .map(|w| w.is_visible().unwrap_or(false) && w.is_focused().unwrap_or(false))
        .unwrap_or(false);
    let wanted = match event.kind {
        EventKind::Resolved | EventKind::Status => settings.resolved,
        // Asked for in Settings (weekly report on), so always worth a notification.
        EventKind::Report => true,
        _ => event.level >= settings.min_level,
    };
    if settings.system && wanted && !(settings.only_in_background && in_front) {
        let body = event.body.split("\n\n").next().unwrap_or("").to_owned();
        let _ = app
            .notification()
            .builder()
            .title(format!("Vigil — {}", event.title))
            .body(body)
            .show();
    }
}

/// The journal's events, oldest first (for the weekly report).
pub fn events(app: &AppHandle) -> Vec<Event> {
    app.state::<ActivityState>()
        .journal
        .lock()
        .map(|j| j.events.clone())
        .unwrap_or_default()
}

/// Records something the user did through Vigil.
pub fn record_action(
    app: &AppHandle,
    level: EventLevel,
    title: impl Into<String>,
    body: impl Into<String>,
) {
    record(app, journal::action(now_ms(), level, title, body));
}

/// Records something done to a Windows service, tagged `service:<name>` so
/// Activity's "Services" filter finds it whatever the wording.
pub fn record_service_action(
    app: &AppHandle,
    level: EventLevel,
    name: &str,
    title: impl Into<String>,
    body: impl Into<String>,
) {
    let mut event = journal::action(now_ms(), level, title, body);
    event.subject = Some(format!("service:{name}"));
    record(app, event);
}

/// Records a software action (update, installer…): tagged with the
/// "updates" subject, so Activity's filter doesn't depend on the wording.
pub fn record_software_action(
    app: &AppHandle,
    level: EventLevel,
    title: impl Into<String>,
    body: impl Into<String>,
) {
    let mut event = journal::action(now_ms(), level, title, body);
    event.subject = Some("updates".into());
    record(app, event);
}

// ---------- commands ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityView {
    events: Vec<Event>,
    unread: usize,
}

#[tauri::command]
pub fn activity_list(state: State<'_, ActivityState>) -> ActivityView {
    let journal = state.journal.lock().unwrap_or_else(|e| e.into_inner());
    ActivityView {
        events: journal.events.clone(),
        unread: journal.unread(),
    }
}

#[tauri::command]
pub fn activity_mark_read(state: State<'_, ActivityState>) {
    if let Ok(mut j) = state.journal.lock() {
        j.mark_all_read();
        state.save(JOURNAL_FILE, &*j);
    }
}

#[tauri::command]
pub fn activity_clear(state: State<'_, ActivityState>) {
    if let Ok(mut j) = state.journal.lock() {
        j.clear();
        state.save(JOURNAL_FILE, &*j);
    }
}

#[tauri::command]
pub fn activity_settings(state: State<'_, ActivityState>) -> NotifySettings {
    state.settings.lock().map(|s| s.clone()).unwrap_or_default()
}

#[tauri::command]
pub fn activity_set_settings(settings: NotifySettings, state: State<'_, ActivityState>) {
    state.save(SETTINGS_FILE, &settings);
    if let Ok(mut s) = state.settings.lock() {
        *s = settings;
    }
}

/// Lets the UI log events it alone knows about (e.g. an AI analysis ready).
#[tauri::command]
pub fn activity_add(
    kind: EventKind,
    level: EventLevel,
    title: String,
    body: String,
    app: AppHandle,
) {
    record(
        app.app_handle(),
        Event {
            id: 0,
            at_ms: now_ms(),
            kind,
            level,
            title,
            body,
            subject: None,
            read: false,
        },
    );
}

/// Sends a sample notification so the user can check Windows lets it through.
#[tauri::command]
pub fn activity_test(app: AppHandle) -> Result<(), String> {
    app.notification()
        .builder()
        .title(vigil_core::tr!(
            "Vigil — Notifications work",
            "Vigil — Les notifications fonctionnent"
        ))
        .body(vigil_core::tr!(
            "You'll be told here when something needs your attention.",
            "Vous serez prévenu ici quand quelque chose demandera votre attention."
        ))
        .show()
        .map_err(|e| e.to_string())
}
