//! Vigil watching itself: with `VIGIL_PERF=1` in the environment (or a file
//! named `perf.on` in Vigil's data folder), one line per minute goes to
//! `perf.log` in the data folder with the time each measurement took, Vigil's
//! own memory and handles, the memory of its window (WebView2 processes), the
//! size of the report sent to the window and of every long-lived structure.
//!
//! On Windows the data folder is `%APPDATA%\\<identifier>` (see
//! tauri.conf.json). Made to answer "does Vigil itself grow or slow down over
//! hours?" on a real machine.

use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager};
use vigil_core::{Monitor, Report};

const EVERY: Duration = Duration::from_secs(60);
/// The log is rotated beyond this size (one `.old` kept).
const MAX_BYTES: u64 = 2 * 1024 * 1024;

pub struct PerfLog {
    file: PathBuf,
    since: Instant,
    started: Instant,
    /// Duration of `Monitor::tick` and of the whole tick (with journal,
    /// history, tray and emit), ms.
    measure: Vec<f64>,
    total: Vec<f64>,
    looking: u32,
}

impl PerfLog {
    pub fn from_env(app: &AppHandle) -> Option<Self> {
        let dir = app.path().app_data_dir().ok()?;
        let wanted = std::env::var_os("VIGIL_PERF").is_some_and(|v| v != "0")
            || dir.join("perf.on").exists();
        if !wanted {
            return None;
        }
        let _ = std::fs::create_dir_all(&dir);
        Some(Self {
            file: dir.join("perf.log"),
            since: Instant::now(),
            started: Instant::now(),
            measure: Vec::new(),
            total: Vec::new(),
            looking: 0,
        })
    }

    pub fn tick(
        &mut self,
        monitor: &Monitor,
        report: &Report,
        measure: Duration,
        total: Duration,
        looking: bool,
    ) {
        self.measure.push(measure.as_secs_f64() * 1000.0);
        self.total.push(total.as_secs_f64() * 1000.0);
        self.looking += u32::from(looking);
        if self.since.elapsed() < EVERY {
            return;
        }
        let line = self.line(monitor, report);
        self.write(&line);
        self.since = Instant::now();
        self.measure.clear();
        self.total.clear();
        self.looking = 0;
    }

    fn line(&self, monitor: &Monitor, report: &Report) -> String {
        let q = |v: &[f64], p: f64| {
            let mut s = v.to_vec();
            s.sort_by(f64::total_cmp);
            s.get(((s.len().max(1) - 1) as f64 * p) as usize)
                .copied()
                .unwrap_or(0.0)
        };
        let mb = |b: u64| b as f64 / (1024.0 * 1024.0);
        let own = vigil_core::own_usage();
        // Vigil's app group: this process plus its WebView2 helpers.
        let me = std::process::id();
        let group = report
            .snapshot
            .apps
            .iter()
            .find(|a| a.processes.iter().any(|p| p.pid == me));
        let (group_mem, group_cpu, group_procs) = group
            .map(|g| (g.memory, g.cpu, g.process_count))
            .unwrap_or_default();
        let payload = serde_json::to_vec(report).map(|v| v.len()).unwrap_or(0);
        format!(
            "{up:>7.1} min | tick p50 {m50:.2} ms p95 {m95:.2} max {mmax:.2} (with journal/history/tray/emit p50 {t50:.2} p95 {t95:.2}) \
             | ticks {n} shown {looking} | vigil private {pb:.1} MB resident {rs:.1} MB handles {h} \
             | vigil + webview {gm:.1} MB {gc:.1} % in {gp} processes | report {payload} B | {stats}",
            up = self.started.elapsed().as_secs_f64() / 60.0,
            m50 = q(&self.measure, 0.5),
            m95 = q(&self.measure, 0.95),
            mmax = q(&self.measure, 1.0),
            t50 = q(&self.total, 0.5),
            t95 = q(&self.total, 0.95),
            n = self.measure.len(),
            looking = self.looking,
            pb = mb(own.private_bytes),
            rs = mb(own.resident),
            h = own.handles,
            gm = mb(group_mem),
            gc = group_cpu,
            gp = group_procs,
            stats = monitor.stats(),
        )
    }

    fn write(&self, line: &str) {
        if std::fs::metadata(&self.file).is_ok_and(|m| m.len() > MAX_BYTES) {
            let _ = std::fs::rename(&self.file, self.file.with_extension("log.old"));
        }
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.file)
        {
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let _ = writeln!(f, "{stamp} | {line}");
        }
    }
}
