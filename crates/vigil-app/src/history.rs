//! The timeline: records a compact sample every 15 s (see
//! `vigil_core::history`) and reads periods back for the Timeline view.

use std::path::PathBuf;
use std::sync::Mutex;

use crate::ctx::Ctx;
use vigil_core::history::{self, Moment, Recorder, Timeline};
use vigil_core::Report;

/// Points sent for a period, whatever its length.
const MAX_POINTS: usize = 600;

pub struct HistoryState {
    recorder: Mutex<Option<Recorder>>,
    dir: Option<PathBuf>,
}

impl HistoryState {
    pub fn load(app: &Ctx) -> Self {
        let dir = app.path().app_data_dir().ok().map(|d| d.join("history"));
        Self {
            recorder: Mutex::new(dir.clone().map(Recorder::new)),
            dir,
        }
    }
}

/// Called after every measurement, on the sampler thread.
pub fn observe(app: &Ctx, report: &Report) {
    let state = app.state::<HistoryState>();
    if let Ok(mut rec) = state.recorder.lock() {
        if let Some(rec) = rec.as_mut() {
            rec.observe(&report.snapshot);
        }
    };
}

/// The chart, gaps and slowdowns of a period (Unix ms).
pub async fn history_timeline(
    from: u64,
    to: u64,
    state: &HistoryState,
) -> Result<Timeline, String> {
    let Some(dir) = state.dir.clone() else {
        return Err("no data folder".into());
    };
    // Reading a week means parsing tens of thousands of lines: off the UI thread.
    crate::rt::spawn_blocking(move || {
        let stored = history::read(&dir, from, to);
        history::timeline(&stored, from, to, MAX_POINTS)
    })
    .await
    .map_err(|e| e.to_string())
}

/// What was running at a moment.
pub async fn history_moment(t: u64, state: &HistoryState) -> Result<Option<Moment>, String> {
    let Some(dir) = state.dir.clone() else {
        return Ok(None);
    };
    crate::rt::spawn_blocking(move || {
        // A slowdown around the moment can last a while: read enough to place it.
        let around = 2 * 3_600_000;
        let stored = history::read(&dir, t.saturating_sub(around), t + around);
        history::moment(&stored, t)
    })
    .await
    .map_err(|e| e.to_string())
}

/// The recorded samples of a period (blocking: call off the UI thread).
pub fn read(app: &Ctx, from: u64, to: u64) -> Option<history::Stored> {
    let dir = app.state::<HistoryState>().dir.clone()?;
    Some(history::read(&dir, from, to))
}
