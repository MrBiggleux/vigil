//! Vigil's application services, independent of any UI toolkit.
//!
//! Everything Vigil does besides drawing: the sampler loop, the Activity
//! journal and its notifications, software updates, the 10-day history, the
//! health check, background work episodes, the weekly report, the memory
//! optimizer, app identity cards, the taskbar watchdog, services and storage.
//! A front end implements `ctx::Host` and calls `start`; the Tauri shell and
//! the native Slint app are two such front ends.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde::Serialize;
use vigil_core::{Monitor, Report};

pub mod activity;
pub mod background;
pub mod crashes;
pub mod ctx;
pub mod health;
pub mod history;
pub mod identity;
pub mod language;
pub mod optimizer;
pub mod perf;
pub mod remote;
pub mod rt;
pub mod scripts;
pub mod self_update;
pub mod services;
pub mod shell;
pub mod software;
pub mod storage;
pub mod thermal;
pub mod weekly;

pub use ctx::{Channel, Ctx, Host, WindowState};

pub const DEFAULT_INTERVAL_MS: u64 = 1500;
/// Measuring pace while the window is hidden or minimized.
pub const HIDDEN_INTERVAL_MS: u64 = 3000;
/// Passed by the "start with Windows" entry: stay in the tray.
pub const MINIMIZED_ARG: &str = "--minimized";
/// Passed when Vigil relaunches itself with administrator rights.
pub const ELEVATED_ARG: &str = "--elevated";

/// The latest report and the measuring pace.
pub struct AppState {
    pub latest: Mutex<Option<Report>>,
    pub interval_ms: AtomicU64,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            latest: Mutex::new(None),
            interval_ms: AtomicU64::new(DEFAULT_INTERVAL_MS),
        }
    }
}

/// Registers every service's state, then starts the watchers and the sampler.
/// Call once, from the front end's setup.
pub fn start(app: &Ctx) {
    language::init(app);
    app.manage(Arc::new(AppState::default()));
    app.manage(Arc::new(storage::StorageState::default()));
    app.manage(storage::InventoryState::default());
    app.manage(health::HealthState::default());
    app.manage(crashes::CrashState::default());
    app.manage(thermal::ThermalState::default());
    app.manage(remote::RemoteState::default());
    app.manage(activity::ActivityState::load(app));
    app.manage(history::HistoryState::load(app));
    app.manage(weekly::WeeklyState::load(app));
    app.manage(optimizer::OptimizerState::load(app));
    app.manage(software::SoftwareState::load(app));
    app.manage(identity::IdentityState::load(app));
    app.manage(self_update::UpdateState::load(app));
    software::start_watcher(app);
    health::start_watcher(app);
    crashes::start_watcher(app);
    thermal::start_watcher(app);
    remote::start_watcher(app);
    background::start_watcher(app);
    scripts::start_watcher(app);
    self_update::start_watcher(app);
    shell::start_watcher(app);
    identity::start_watcher(app);
    weekly::start_scheduler(app);
    spawn_sampler(app.clone());
}

pub fn latest_report(app: &Ctx) -> Option<Report> {
    app.state::<Arc<AppState>>()
        .latest
        .lock()
        .ok()
        .and_then(|r| r.clone())
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ProcessDetails {
    pub pid: u32,
    pub exe: Option<String>,
    pub command_line: String,
}

/// Paths and command lines of the given processes, from the latest sample.
/// They are not in the live report: they are often kilobytes per process
/// (browsers, Electron apps) and only matter when an app is opened.
pub fn process_details(app: &Ctx, pids: &[u32]) -> Vec<ProcessDetails> {
    let state = app.state::<Arc<AppState>>();
    let Ok(latest) = state.latest.lock() else {
        return Vec::new();
    };
    let Some(report) = latest.as_ref() else {
        return Vec::new();
    };
    report
        .snapshot
        .apps
        .iter()
        .flat_map(|a| &a.processes)
        .filter(|p| pids.contains(&p.pid))
        .map(|p| ProcessDetails {
            pid: p.pid,
            exe: p.exe.as_deref().map(str::to_owned),
            command_line: p.command_line.to_string(),
        })
        .collect()
}

pub fn refresh_interval(app: &Ctx) -> u64 {
    app.state::<Arc<AppState>>()
        .interval_ms
        .load(Ordering::Relaxed)
}

pub fn set_refresh_interval(app: &Ctx, ms: u64) -> u64 {
    let ms = ms.clamp(500, 10_000);
    app.state::<Arc<AppState>>()
        .interval_ms
        .store(ms, Ordering::Relaxed);
    ms
}

/// Called by the front end when the app quits.
pub fn shutdown() {
    // A real-time ETW session outlives its process: end the network trace.
    vigil_core::network::shutdown();
}

fn spawn_sampler(app: Ctx) {
    let state = app.state::<Arc<AppState>>().clone();
    thread::Builder::new()
        .name("vigil-sampler".into())
        .spawn(move || {
            let mut monitor = match Monitor::new() {
                Ok(monitor) => monitor,
                Err(err) => {
                    eprintln!("Vigil cannot read system information on this platform: {err}");
                    return;
                }
            };
            let mut perf = perf::PerfLog::from_env(&app);
            let mut last_tooltip = String::new();
            let mut looking = true;
            loop {
                // Hidden in the tray (most of Vigil's life), measuring every
                // 3 s is plenty for the history, insights and notifications,
                // and halves Vigil's own cost; on screen, the chosen pace.
                let interval = state.interval_ms.load(Ordering::Relaxed);
                thread::sleep(Duration::from_millis(if looking {
                    interval
                } else {
                    interval.max(HIDDEN_INTERVAL_MS)
                }));
                let started = std::time::Instant::now();
                let report = monitor.tick();
                let measured = started.elapsed();
                activity::observe(&app, &report);
                background::observe(&app, &report);
                history::observe(&app, &report);

                let unread = app.state::<activity::ActivityState>().unread();
                let updates = app
                    .state::<software::SoftwareState>()
                    .update_count
                    .load(Ordering::Relaxed);
                // The tray lives on the UI thread: only wake it when the
                // text actually changes.
                let tooltip = tray_tooltip(&report, unread, updates);
                if tooltip != last_tooltip {
                    app.host().set_tray_tooltip(&tooltip);
                    last_tooltip = tooltip;
                }

                // Only push to the UI when someone is looking at it (not
                // hidden in the tray, not minimized).
                let window = app.host().window();
                looking = window.visible && !window.minimized;
                if looking {
                    app.host().report(&report);
                }
                optimizer::observe(&app, &report, looking);
                if let Some(log) = perf.as_mut() {
                    log.tick(&monitor, &report, measured, started.elapsed(), looking);
                }

                if let Ok(mut latest) = state.latest.lock() {
                    *latest = Some(report);
                }
            }
        })
        .expect("failed to start the sampler thread");
}

pub fn tray_tooltip(report: &Report, unread: usize, updates: u32) -> String {
    let headline = &report.health.headline;
    let cpu = report.snapshot.cpu.usage;
    let memory = report.snapshot.memory.used_percent();
    let mut text = vigil_core::tr!(
        format!("Vigil — {headline}\nProcessor {cpu:.0}% · Memory {memory:.0}%"),
        format!("Vigil — {headline}\nProcesseur {cpu:.0}\u{202f}% · Mémoire {memory:.0}\u{202f}%")
    );
    if updates > 0 {
        text.push_str(&vigil_core::tr!(
            format!(
                "\n{updates} software update{} available",
                if updates == 1 { "" } else { "s" }
            ),
            if updates == 1 {
                "\n1 mise à jour de logiciel disponible".to_string()
            } else {
                format!("\n{updates} mises à jour de logiciels disponibles")
            }
        ));
    }
    if unread > 0 {
        text.push_str(&vigil_core::tr!(
            format!(
                "\n{unread} new event{} — open Vigil to see",
                if unread == 1 { "" } else { "s" }
            ),
            if unread == 1 {
                "\n1 nouvel événement — ouvrez Vigil pour le voir".to_string()
            } else {
                format!("\n{unread} nouveaux événements — ouvrez Vigil pour les voir")
            }
        ));
    }
    text
}

/// Labels of the tray menu, in the current language.
pub fn tray_labels() -> (&'static str, &'static str) {
    (
        vigil_core::tr!("Open Vigil", "Ouvrir Vigil"),
        vigil_core::tr!("Quit Vigil", "Quitter Vigil"),
    )
}
