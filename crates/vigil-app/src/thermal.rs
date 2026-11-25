//! Temperatures (vigil-core `thermal`), read on their own thread: every 15 s
//! while the window is looked at, every minute otherwise (the tray, the
//! alerts). The last hour is kept for the charts. A part that stays hot for
//! two minutes is written to Activity (an alert that can be made quiet).

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::ctx::Ctx;
use vigil_core::journal::{Event, EventKind, EventLevel};
use vigil_core::thermal::{self, Level, Reading};
use vigil_core::tr;

const LOOKED_AT: Duration = Duration::from_secs(15);
const IN_BACKGROUND: Duration = Duration::from_secs(60);
const KEEP_MS: u64 = 3_600_000;
/// Hot this long before it is worth an alert (not a short burst).
const HOT_FOR_MS: u64 = 2 * 60_000;
/// One alert per part in this time, unless it was resolved meanwhile.
const ALERT_COOLDOWN_MS: u64 = 2 * 3_600_000;

/// A reading kept for the charts: when, and (sensor id, °C) of each sensor.
type Sample = (u64, Vec<(String, f32)>);

#[derive(Default)]
pub struct ThermalState {
    latest: Mutex<Option<Arc<Reading>>>,
    /// Oldest first.
    history: Mutex<VecDeque<Sample>>,
    /// By sensor: since when it has been hot, and when it was last announced.
    hot: Mutex<HashMap<String, (u64, Option<u64>)>>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
}

/// The latest reading (`None` before the first one).
pub fn latest(app: &Ctx) -> Option<Arc<Reading>> {
    app.state::<ThermalState>()
        .latest
        .lock()
        .ok()
        .and_then(|l| l.clone())
}

/// A sensor's temperatures over the last hour, oldest first.
pub fn history(app: &Ctx, id: &str) -> Vec<(u64, f32)> {
    app.state::<ThermalState>()
        .history
        .lock()
        .map(|h| {
            h.iter()
                .filter_map(|(t, values)| {
                    values.iter().find(|(i, _)| i == id).map(|(_, c)| (*t, *c))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Reads now (blocking), stores, tells the window, checks for alerts.
pub fn sample(app: &Ctx) -> Arc<Reading> {
    let now = now_ms();
    let reading = Arc::new(thermal::read(now));
    let state = app.state::<ThermalState>();
    if let Ok(mut h) = state.history.lock() {
        h.push_back((
            now,
            reading
                .sensors
                .iter()
                .map(|s| (s.id.clone(), s.celsius))
                .collect(),
        ));
        while h
            .front()
            .is_some_and(|(t, _)| now.saturating_sub(*t) > KEEP_MS)
        {
            h.pop_front();
        }
    }
    if let Ok(mut l) = state.latest.lock() {
        *l = Some(Arc::clone(&reading));
    }
    alerts(app, &reading, now);
    let _ = app.emit("thermal", ());
    reading
}

fn alerts(app: &Ctx, reading: &Reading, now: u64) {
    let report = thermal::assess(reading);
    let state = app.state::<ThermalState>();
    let mut events = Vec::new();
    if let Ok(mut hot) = state.hot.lock() {
        for v in &report.sensors {
            let id = &v.sensor.id;
            if v.level != Level::Hot {
                // Cooled down: the next hot spell is news again.
                hot.remove(id);
                continue;
            }
            let entry = hot.entry(id.clone()).or_insert((now, None));
            let lasting = now.saturating_sub(entry.0) >= HOT_FOR_MS;
            let due = entry
                .1
                .is_none_or(|at| now.saturating_sub(at) >= ALERT_COOLDOWN_MS);
            if lasting && due {
                entry.1 = Some(now);
                let s = &v.sensor;
                events.push(Event {
                    id: 0,
                    at_ms: now,
                    kind: EventKind::Problem,
                    level: EventLevel::Warning,
                    title: tr!(
                        format!("{} is very hot ({:.0}\u{a0}°C)", s.kind.label(), s.celsius),
                        format!("{} : très chaud ({:.0}\u{a0}°C)", s.kind.label(), s.celsius)
                    ),
                    body: format!(
                        "{}\n\n{}",
                        v.note.clone().unwrap_or_default(),
                        report.advice.clone().unwrap_or_default()
                    ),
                    subject: Some("temperature".into()),
                    read: false,
                    topic: Some(format!("temp:{}", s.kind.key())),
                    quiet: false,
                });
            }
        }
    }
    for e in events {
        crate::activity::record(app, e);
    }
}

/// Reads on and on, faster while someone looks.
pub fn start_watcher(app: &Ctx) {
    let app = app.clone();
    let _ = thread::Builder::new()
        .name("vigil-thermal".into())
        .spawn(move || loop {
            sample(&app);
            let w = app.host().window();
            thread::sleep(if w.visible && !w.minimized {
                LOOKED_AT
            } else {
                IN_BACKGROUND
            });
        });
}
