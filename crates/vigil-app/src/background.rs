//! Background work forced on the PC (vigil-core `background`): one Activity
//! event per episode when it ends, and the long Group Policy runs read from
//! Windows' log every half hour (never on the sampler's tick).

use std::path::PathBuf;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::ctx::Ctx;
use serde::{Deserialize, Serialize};
use vigil_core::background::{self, BgEpisode, POLICY_MIN_SECONDS};
use vigil_core::journal::{Event, EventKind, EventLevel};
use vigil_core::Report;

use crate::activity;

const FILE: &str = "group-policy.json";
const FIRST_DELAY: Duration = Duration::from_secs(120);
const EVERY: Duration = Duration::from_secs(30 * 60);
/// On the very first read, older runs are not announced (no flood at install).
const FIRST_LOOKBACK_MS: u64 = 24 * 3_600_000;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
}

/// Called after every measurement: episodes that just ended become events.
pub fn observe(app: &Ctx, report: &Report) {
    for ep in &report.background.ended {
        activity::record(app, episode_event(ep));
    }
}

fn episode_event(ep: &BgEpisode) -> Event {
    let (title, body, subject) = background::episode_event(ep);
    let long = ep.to.saturating_sub(ep.from) >= 5 * 60_000;
    Event {
        id: 0,
        at_ms: ep.to,
        kind: EventKind::Problem,
        level: if ep.peak_cpu >= 50.0 || long {
            EventLevel::Warning
        } else {
            EventLevel::Info
        },
        title,
        body,
        subject: Some(subject),
        read: false,
        topic: None,
        quiet: false,
    }
}

/// The last Group Policy record already reported.
#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Seen {
    last_record: u64,
    read_once: bool,
}

fn file(app: &Ctx) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join(FILE))
}

fn check_group_policy(app: &Ctx) {
    // Not Windows, or the log refused us: nothing to say.
    let Some(runs) = background::group_policy_runs() else {
        return;
    };
    let path = file(app);
    let mut seen: Seen = path
        .as_ref()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let now = now_ms();
    for run in runs.iter().filter(|r| r.record_id > seen.last_record) {
        let recent = seen.read_once || now.saturating_sub(run.at_ms) <= FIRST_LOOKBACK_MS;
        if run.seconds >= POLICY_MIN_SECONDS && recent {
            let (title, body) = background::policy_event(run);
            activity::record(
                app,
                Event {
                    id: 0,
                    at_ms: run.at_ms,
                    kind: EventKind::Problem,
                    level: if run.seconds >= 120 {
                        EventLevel::Warning
                    } else {
                        EventLevel::Info
                    },
                    title,
                    body,
                    subject: Some(format!(
                        "{}groupPolicy:{}",
                        background::EVENT_PREFIX,
                        run.seconds * 1000
                    )),
                    read: false,
                    topic: None,
                    quiet: false,
                },
            );
        }
    }
    seen.last_record = runs
        .iter()
        .map(|r| r.record_id)
        .max()
        .unwrap_or(0)
        .max(seen.last_record);
    seen.read_once = true;
    if let Some(f) = path {
        if let Some(dir) = f.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(f, serde_json::to_string(&seen).unwrap_or_default());
    }
}

pub fn start_watcher(app: &Ctx) {
    let app = app.clone();
    let _ = thread::Builder::new()
        .name("vigil-group-policy".into())
        .spawn(move || {
            thread::sleep(FIRST_DELAY);
            loop {
                check_group_policy(&app);
                thread::sleep(EVERY);
            }
        });
}
