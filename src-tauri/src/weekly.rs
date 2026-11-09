//! The weekly report (vigil-core `weekly`): made once a week, on the chosen day
//! from 8 a.m. (or the first time the PC is on after that), stored so past
//! weeks can be read again, announced in Activity with a notification.

use std::path::PathBuf;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use chrono::{Datelike, Local, NaiveTime, TimeZone};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use vigil_core::history;
use vigil_core::journal::{Event, EventKind, EventLevel};
use vigil_core::tr;
use vigil_core::weekly::{self, DriveWeek, Input, PendingUpdate, WeeklyReport, DAY_MS, WEEK_MS};

const SETTINGS_FILE: &str = "weekly-settings.json";
const DIR: &str = "weekly";
/// Reports kept (about two months).
const KEEP: usize = 8;
/// The report is made from this hour of the chosen day.
const READY_HOUR: u32 = 8;
/// Startup is busy, and the health check runs at 90 s: wait a little more.
const FIRST_DELAY: Duration = Duration::from_secs(180);
const EVERY: Duration = Duration::from_secs(30 * 60);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WeeklySettings {
    pub enabled: bool,
    /// 0 = Monday … 6 = Sunday.
    pub day: u8,
}

impl Default for WeeklySettings {
    fn default() -> Self {
        Self {
            enabled: true,
            day: 0,
        }
    }
}

/// A stored report in the week picker.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportEntry {
    id: String,
    from: u64,
    to: u64,
    manual: bool,
    verdict: vigil_core::health::Status,
}

pub struct WeeklyState {
    dir: Option<PathBuf>,
    settings: Mutex<WeeklySettings>,
    /// One report made at a time.
    making: Mutex<()>,
}

impl WeeklyState {
    pub fn load(app: &AppHandle) -> Self {
        let dir = app.path().app_data_dir().ok();
        let settings = dir
            .as_ref()
            .and_then(|d| std::fs::read_to_string(d.join(SETTINGS_FILE)).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Self {
            dir,
            settings: Mutex::new(settings),
            making: Mutex::new(()),
        }
    }

    fn reports_dir(&self) -> Option<PathBuf> {
        self.dir.as_ref().map(|d| d.join(DIR))
    }

    /// Every stored report, oldest first.
    fn all(&self) -> Vec<WeeklyReport> {
        let Some(dir) = self.reports_dir() else {
            return Vec::new();
        };
        let mut out: Vec<WeeklyReport> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| std::fs::read_to_string(e.path()).ok())
            .filter_map(|s| serde_json::from_str(&s).ok())
            .collect();
        out.sort_by_key(|r| (r.to, r.manual));
        out
    }

    fn store(&self, report: &WeeklyReport) {
        let Some(dir) = self.reports_dir() else {
            return;
        };
        let _ = std::fs::create_dir_all(&dir);
        let name = if report.manual {
            format!("manual-{}.json", report.id)
        } else {
            format!("week-{}.json", report.id)
        };
        if let Ok(json) = serde_json::to_string(report) {
            let _ = std::fs::write(dir.join(name), json);
        }
        // Keep the newest few.
        let mut files: Vec<(u64, PathBuf)> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| {
                let to = std::fs::read_to_string(e.path())
                    .ok()
                    .and_then(|s| serde_json::from_str::<WeeklyReport>(&s).ok())
                    .map(|r| r.to)
                    .unwrap_or(0);
                (to, e.path())
            })
            .collect();
        files.sort_by_key(|(to, _)| std::cmp::Reverse(*to));
        for (_, path) in files.into_iter().skip(KEEP) {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
}

/// Local midnight of the day containing `ms`, as Unix ms.
fn local_midnight(ms: u64) -> u64 {
    let Some(dt) = Local.timestamp_millis_opt(ms as i64).single() else {
        return ms - ms % DAY_MS;
    };
    dt.date_naive()
        .and_time(NaiveTime::MIN)
        .and_local_timezone(Local)
        .earliest()
        .map(|d| d.timestamp_millis() as u64)
        .unwrap_or(ms - ms % DAY_MS)
}

fn local_date(ms: u64) -> String {
    Local
        .timestamp_millis_opt(ms as i64)
        .single()
        .map(|d| d.format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

/// The end of the last week due (the chosen day's midnight, once 8 a.m. is
/// past on that day), or the one before.
fn due_end(now: u64, day: u8) -> u64 {
    let today = local_midnight(now);
    let weekday = Local
        .timestamp_millis_opt(now as i64)
        .single()
        .map(|d| d.weekday().num_days_from_monday() as u64)
        .unwrap_or(0);
    let back = (weekday + 7 - day.min(6) as u64) % 7;
    let mut end = local_midnight(today.saturating_sub(back * DAY_MS) + 3_600_000);
    if back == 0 && now < end + READY_HOUR as u64 * 3_600_000 {
        end = local_midnight(end.saturating_sub(WEEK_MS) + 3_600_000);
    }
    end
}

fn system_drive(app: &AppHandle, from: u64) -> Option<DriveWeek> {
    let system = std::env::var("SystemDrive")
        .map(|d| format!("{d}\\"))
        .unwrap_or_else(|_| "/".into());
    let v = vigil_core::disk::volumes()
        .into_iter()
        .find(|v| v.mount_point.eq_ignore_ascii_case(&system))?;
    let before = crate::health::space_history(app)
        .into_iter()
        .filter(|s| s.at_ms.abs_diff(from) <= 2 * DAY_MS)
        .min_by_key(|s| s.at_ms.abs_diff(from));
    Some(DriveWeek {
        mount: v.mount_point,
        free: v.available,
        total: v.total,
        change: before.map(|b| v.available as i64 - b.free as i64),
    })
}

/// Builds and stores a report for `from..to`.
fn make(app: &AppHandle, from: u64, to: u64, manual: bool) -> Option<WeeklyReport> {
    let state = app.state::<WeeklyState>();
    let _one = state.making.lock();
    let history_dir = app.path().app_data_dir().ok()?.join("history");
    // A slowdown that started before the week still counts: read a little more.
    let stored = history::read(&history_dir, from.saturating_sub(3_600_000), to);
    let events = crate::activity::events(app);
    let health = crate::health::current(app);
    let updates = crate::software::pending_updates(app)
        .into_iter()
        .map(|(name, from, to)| PendingUpdate {
            important: weekly::is_important(&name),
            name,
            from,
            to,
        })
        .collect();
    let previous = state
        .all()
        .into_iter()
        .filter(|r| !r.manual && r.to <= from)
        .max_by_key(|r| r.to)
        .map(|r| r.stats);
    let report = weekly::build(Input {
        id: local_date(to),
        from,
        to,
        now_ms: now_ms(),
        manual,
        stored: &stored,
        events: &events,
        health: health.as_ref(),
        updates,
        drive: system_drive(app, from),
        previous,
    });
    state.store(&report);
    let _ = app.emit("weekly", &report);
    Some(report)
}

fn announce(app: &AppHandle, report: &WeeklyReport) {
    crate::activity::record(
        app,
        Event {
            id: 0,
            at_ms: now_ms(),
            kind: EventKind::Report,
            level: EventLevel::Info,
            title: tr!("Your weekly report is ready", "Votre bilan de la semaine est prêt").into(),
            body: format!(
                "{}\n\n{}",
                report.headline,
                tr!(
                    "Open it to see what slowed the PC down and what is worth doing.",
                    "Ouvrez-le pour voir ce qui a ralenti le PC et ce qui vaut la peine d'être fait."
                )
            ),
            subject: Some(format!("weekly:{}", report.id)),
            read: false,
        },
    );
}

/// Makes the week's report if it is due and not made yet.
fn check(app: &AppHandle) {
    let state = app.state::<WeeklyState>();
    let settings = state.settings.lock().map(|s| s.clone()).unwrap_or_default();
    if !settings.enabled {
        return;
    }
    let now = now_ms();
    let end = due_end(now, settings.day);
    let reports = state.all();
    if reports.iter().any(|r| !r.manual && r.to == end) {
        return;
    }
    let from = local_midnight(end.saturating_sub(WEEK_MS) + 3_600_000);
    let history_dir = match app.path().app_data_dir() {
        Ok(d) => d.join("history"),
        Err(_) => return,
    };
    let stored = history::read(&history_dir, from, end);
    // Nothing measured that week: no report (an empty one says nothing).
    if stored.samples.is_empty() {
        return;
    }
    if let Some(report) = make(app, from, end, false) {
        announce(app, &report);
    }
}

pub fn start_scheduler(app: &AppHandle) {
    let app = app.clone();
    let _ = thread::Builder::new()
        .name("vigil-weekly".into())
        .spawn(move || {
            thread::sleep(FIRST_DELAY);
            loop {
                check(&app);
                thread::sleep(EVERY);
            }
        });
}

// ---------- commands ----------

/// Past reports, newest first.
#[tauri::command]
pub fn weekly_list(state: State<'_, WeeklyState>) -> Vec<ReportEntry> {
    let mut list: Vec<ReportEntry> = state
        .all()
        .into_iter()
        .map(|r| ReportEntry {
            id: r.id,
            from: r.from,
            to: r.to,
            manual: r.manual,
            verdict: r.verdict,
        })
        .collect();
    list.reverse();
    list
}

/// A stored report (the latest when `id` is `None`), worded in the current language.
#[tauri::command]
pub fn weekly_get(
    id: Option<String>,
    manual: Option<bool>,
    state: State<'_, WeeklyState>,
) -> Option<WeeklyReport> {
    let mut all = state.all();
    let mut report = match id {
        Some(id) => all
            .into_iter()
            .rfind(|r| r.id == id && manual.is_none_or(|m| r.manual == m))?,
        None => all.pop()?,
    };
    weekly::describe(&mut report);
    Some(report)
}

/// Makes a report now, over the last 7 days.
#[tauri::command]
pub async fn weekly_generate(app: AppHandle) -> Result<WeeklyReport, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let to = now_ms();
        make(&app, to.saturating_sub(WEEK_MS), to, true)
    })
    .await
    .map_err(|e| e.to_string())?
    .ok_or_else(|| "no data folder".into())
}

#[tauri::command]
pub fn weekly_settings(state: State<'_, WeeklyState>) -> WeeklySettings {
    state.settings.lock().map(|s| s.clone()).unwrap_or_default()
}

#[tauri::command]
pub fn weekly_set_settings(
    settings: WeeklySettings,
    app: AppHandle,
    state: State<'_, WeeklyState>,
) {
    if let Some(dir) = &state.dir {
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::write(
            dir.join(SETTINGS_FILE),
            serde_json::to_string(&settings).unwrap_or_default(),
        );
    }
    if let Ok(mut s) = state.settings.lock() {
        *s = settings;
    }
    // A new day may make a report due right away.
    let app = app.clone();
    let _ = thread::Builder::new()
        .name("vigil-weekly-check".into())
        .spawn(move || check(&app));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn due_week_ends_on_the_chosen_day_at_local_midnight() {
        let now = now_ms();
        for day in 0..7u8 {
            let end = due_end(now, day);
            assert!(end <= now);
            assert_eq!(end, local_midnight(end));
            let weekday = Local
                .timestamp_millis_opt(end as i64)
                .single()
                .unwrap()
                .weekday()
                .num_days_from_monday();
            assert_eq!(weekday, day as u32);
            // Never more than a week (plus the morning wait) behind.
            assert!(now - end < WEEK_MS + (READY_HOUR as u64 + 1) * 3_600_000);
        }
    }

    #[test]
    fn report_waits_for_the_morning() {
        // 6 a.m. on the chosen day: last week's end, not today's.
        let today = local_midnight(now_ms());
        let weekday = Local
            .timestamp_millis_opt(today as i64)
            .single()
            .unwrap()
            .weekday()
            .num_days_from_monday() as u8;
        assert_eq!(
            due_end(today + 6 * 3_600_000, weekday),
            local_midnight(today - WEEK_MS + 3_600_000)
        );
        assert_eq!(due_end(today + 9 * 3_600_000, weekday), today);
    }
}
