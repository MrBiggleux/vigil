//! The memory optimizer in the app: manual runs, the Live mode (automatic,
//! without AI), Vigil lightening itself when hidden, and the real levers.
//! The rules live in vigil_core::optimizer; this file wires them to the
//! sampler, Activity, files and commands.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use vigil_core::journal::{self, EventLevel};
use vigil_core::model::Report;
use vigil_core::optimizer::{
    self as opt, IdleTracker, Lever, LiveSettings, LiveTrigger, Run, Trigger,
};
use vigil_core::tr;

const SETTINGS_FILE: &str = "optimizer.json";
const RUNS_FILE: &str = "optimizer-runs.json";
const KEEP_RUNS: usize = 20;
/// Measured again this long after a run: what came back.
const FOLLOW_UP: Duration = Duration::from_secs(3 * 60);
/// Time the system needs to account for what was given back.
const SETTLE: Duration = Duration::from_secs(2);
/// Vigil lightens its own window once it has been hidden this long.
const OWN_TRIM_AFTER: Duration = Duration::from_secs(60);
pub const SUBJECT: &str = "memory-optimizer";

#[derive(Default)]
struct Inner {
    idle: IdleTracker,
    trigger: LiveTrigger,
    /// App key → last time it was lightened.
    trimmed: HashMap<String, u64>,
    runs: VecDeque<Run>,
    hidden_since: Option<Instant>,
    own_trimmed: bool,
}

pub struct OptimizerState {
    inner: Mutex<Inner>,
    settings: Mutex<LiveSettings>,
    running: AtomicBool,
    dir: Option<PathBuf>,
}

impl OptimizerState {
    pub fn load(app: &AppHandle) -> Self {
        let dir = app.path().app_data_dir().ok();
        let read = |f: &str| {
            dir.as_ref()
                .and_then(|d| std::fs::read_to_string(d.join(f)).ok())
        };
        let settings: LiveSettings = read(SETTINGS_FILE)
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let runs: VecDeque<Run> = read(RUNS_FILE)
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Self {
            inner: Mutex::new(Inner {
                runs,
                ..Default::default()
            }),
            settings: Mutex::new(settings.clamped()),
            running: AtomicBool::new(false),
            dir,
        }
    }

    fn save<T: Serialize>(&self, file: &str, value: &T) {
        let Some(dir) = &self.dir else { return };
        let _ = std::fs::create_dir_all(dir);
        if let Ok(text) = serde_json::to_string(value) {
            let _ = std::fs::write(dir.join(file), text);
        }
    }

    fn settings(&self) -> LiveSettings {
        self.settings.lock().map(|s| *s).unwrap_or_default()
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
}

/// Vigil's own processes: this one and its window's (WebView2).
fn own_pids(report: &Report) -> HashSet<u32> {
    let me = std::process::id();
    report
        .snapshot
        .apps
        .iter()
        .find(|a| a.processes.iter().any(|p| p.pid == me))
        .map(|a| a.processes.iter().map(|p| p.pid).collect())
        .unwrap_or_else(|| [me].into())
}

/// Called by the sampler at each tick: cheap bookkeeping only; any run
/// happens on its own thread.
pub fn observe(app: &AppHandle, report: &Report, looking: bool) {
    let state = app.state::<OptimizerState>();
    let settings = state.settings();
    let snap = &report.snapshot;
    let (live, own) = {
        let Ok(mut inner) = state.inner.lock() else {
            return;
        };
        inner.idle.observe(snap);
        let live = inner
            .trigger
            .observe(snap.timestamp_ms, snap.memory.used_percent(), settings);
        // Bonus: hidden for a minute, Vigil lightens its own window once.
        let own = if looking {
            inner.hidden_since = None;
            inner.own_trimmed = false;
            false
        } else {
            let since = *inner.hidden_since.get_or_insert_with(Instant::now);
            let due = !inner.own_trimmed && since.elapsed() >= OWN_TRIM_AFTER;
            if due {
                inner.own_trimmed = true;
            }
            due
        };
        (live, own)
    };
    if live {
        start_run(app, Trigger::Live, false);
    }
    if own {
        let pids: Vec<u32> = own_pids(report).into_iter().collect();
        let _ = thread::Builder::new()
            .name("vigil-own-trim".into())
            .spawn(move || {
                opt::trim(&pids);
            });
    }
}

/// Runs on a worker thread unless one is already going.
fn start_run(app: &AppHandle, trigger: Trigger, purge: bool) {
    let state = app.state::<OptimizerState>();
    if state.running.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    let _ = thread::Builder::new()
        .name("vigil-optimizer".into())
        .spawn(move || {
            run(&app, trigger, purge);
        });
}

/// One run: lighten idle apps, measure, record, then measure again later.
/// Clears `running` itself.
fn run(app: &AppHandle, trigger: Trigger, purge: bool) -> Option<Run> {
    let state = app.state::<OptimizerState>();
    let report = app
        .state::<Arc<crate::AppState>>()
        .latest
        .lock()
        .ok()
        .and_then(|r| r.clone());
    let Some(report) = report else {
        state.running.store(false, Ordering::SeqCst);
        return None;
    };
    let snap = &report.snapshot;
    let own = own_pids(&report);
    let candidates = match state.inner.lock() {
        Ok(inner) => opt::candidates(
            snap,
            &inner.idle,
            &inner.trimmed,
            opt::foreground_pid(),
            &own,
        ),
        Err(_) => Vec::new(),
    };

    let before = opt::memory_now();
    let mut result = Run {
        at_ms: now_ms(),
        trigger,
        before,
        after: None,
        later: None,
        apps: 0,
        names: Vec::new(),
        trimmed: 0,
        refused: 0,
        standby: purge.then_some(false),
        commit_pct: snap.memory.commit_percent(),
    };
    for c in &candidates {
        let t = opt::trim(&c.pids);
        result.refused += t.refused;
        result.trimmed += t.given_back;
        if t.done > 0 {
            result.apps += 1;
            if result.names.len() < 5 {
                result.names.push(c.name.clone());
            }
        }
    }
    if purge {
        result.standby = Some(opt::purge_standby());
    }
    thread::sleep(SETTLE);
    result.after = Some(opt::memory_now());

    let at = result.at_ms;
    if let Ok(mut inner) = state.inner.lock() {
        for c in &candidates {
            inner.trimmed.insert(c.key.clone(), at);
        }
        // Lightened apps that ended since are forgotten.
        let alive: HashSet<&str> = snap.apps.iter().map(|a| a.key.as_str()).collect();
        inner.trimmed.retain(|k, _| alive.contains(k.as_str()));
        inner.trigger.ran(at);
        inner.runs.push_front(result.clone());
        inner.runs.truncate(KEEP_RUNS);
        state.save(RUNS_FILE, &inner.runs);
    }
    state.running.store(false, Ordering::SeqCst);
    let (title, body) = opt::run_text(&result);
    let mut event = journal::action(
        at,
        if result.trigger == Trigger::Live {
            EventLevel::Info
        } else {
            EventLevel::Success
        },
        title,
        body,
    );
    event.subject = Some(SUBJECT.into());
    crate::activity::record(app, event);
    let _ = app.emit("optimizer", ());

    // What came back, a few minutes later.
    let app2 = app.clone();
    let _ = thread::Builder::new()
        .name("vigil-optimizer-follow-up".into())
        .spawn(move || {
            thread::sleep(FOLLOW_UP);
            let later = opt::memory_now();
            let state = app2.state::<OptimizerState>();
            if let Ok(mut inner) = state.inner.lock() {
                if let Some(r) = inner.runs.iter_mut().find(|r| r.at_ms == at) {
                    r.later = Some(later);
                }
                state.save(RUNS_FILE, &inner.runs);
            }
            let _ = app2.emit("optimizer", ());
        });
    Some(result)
}

// ---------- commands ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OptimizerView {
    settings: LiveSettings,
    elevated: bool,
    running: bool,
    runs: Vec<Run>,
    levers: Vec<Lever>,
    commit_pct: Option<f64>,
}

#[tauri::command]
pub fn optimizer_state(app: AppHandle, state: State<'_, OptimizerState>) -> OptimizerView {
    let report = app
        .state::<Arc<crate::AppState>>()
        .latest
        .lock()
        .ok()
        .and_then(|r| r.clone());
    let (levers, commit_pct) = match &report {
        Some(r) => {
            let leaking: HashSet<String> = r
                .insights
                .iter()
                .filter_map(|i| i.id.strip_prefix("app-leak:").map(str::to_owned))
                .collect();
            let levers = state
                .inner
                .lock()
                .map(|inner| {
                    opt::levers(
                        &r.snapshot,
                        &inner.idle,
                        &leaking,
                        opt::foreground_pid(),
                        &own_pids(r),
                    )
                })
                .unwrap_or_default();
            (levers, r.snapshot.memory.commit_percent())
        }
        None => (Vec::new(), None),
    };
    OptimizerView {
        settings: state.settings(),
        elevated: opt::is_elevated(),
        running: state.running.load(Ordering::SeqCst),
        runs: state
            .inner
            .lock()
            .map(|i| i.runs.iter().cloned().collect())
            .unwrap_or_default(),
        levers,
        commit_pct,
    }
}

/// "Free memory now". Waits for the run (a couple of seconds).
#[tauri::command]
pub async fn optimizer_run(purge: bool, app: AppHandle) -> Result<Run, String> {
    let busy = tr!(
        "An optimization is already running.",
        "Une optimisation est déjà en cours."
    );
    if app
        .state::<OptimizerState>()
        .running
        .swap(true, Ordering::SeqCst)
    {
        return Err(busy.into());
    }
    let app2 = app.clone();
    tauri::async_runtime::spawn_blocking(move || run(&app2, Trigger::Manual, purge))
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| {
            tr!(
                "No measurement yet; try again in a moment.",
                "Pas encore de mesure ; réessayez dans un instant."
            )
            .into()
        })
}

#[tauri::command]
pub fn optimizer_set_settings(
    settings: LiveSettings,
    app: AppHandle,
    state: State<'_, OptimizerState>,
) -> LiveSettings {
    let settings = settings.clamped();
    if let Ok(mut s) = state.settings.lock() {
        *s = settings;
    }
    state.save(SETTINGS_FILE, &settings);
    let _ = app.emit("optimizer", ());
    settings
}

/// Stops the WSL / Docker virtual machines: everything they hold comes back.
#[tauri::command]
pub async fn optimizer_wsl_shutdown(app: AppHandle) -> Result<(), String> {
    let out = tauri::async_runtime::spawn_blocking(|| {
        vigil_core::software::proc::capture("wsl", &["--shutdown"])
    })
    .await
    .map_err(|e| e.to_string())?;
    let level = if out.is_ok() {
        EventLevel::Success
    } else {
        EventLevel::Warning
    };
    let mut event = journal::action(
        now_ms(),
        level,
        match &out {
            Ok(_) => tr!("Virtual machines stopped", "Machines virtuelles arrêtées"),
            Err(_) => tr!("Couldn't stop the virtual machines", "Impossible d'arrêter les machines virtuelles"),
        },
        match &out {
            Ok(_) => tr!(
                "WSL and Docker gave their memory back (wsl --shutdown). They start again when you use them.".to_owned(),
                "WSL et Docker ont rendu leur mémoire (wsl --shutdown). Ils redémarrent quand vous vous en servez.".to_owned()
            ),
            Err(e) => e.clone(),
        },
    );
    event.subject = Some(SUBJECT.into());
    crate::activity::record(&app, event);
    out.map(|_| ())
}
