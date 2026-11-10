//! Memory leaks: an app whose memory climbs steadily for hours and never
//! comes back down. Restarting it gives the memory back.
//!
//! Each app's memory is averaged per minute over the last few hours, for one
//! instance only (when its main process restarts, counting starts afresh). A
//! straight line is fitted through those minutes: a good fit, a steep enough
//! slope and a large enough total growth make a leak.

use std::collections::{HashMap, VecDeque};

use crate::format;
use crate::model::{AppGroup, Category, Insight, Severity, Snapshot};

const MB: f64 = 1024.0 * 1024.0;
const MINUTE_MS: u64 = 60_000;
const HOUR_MS: f64 = 3_600_000.0;

/// Minutes kept per app (6 h).
const KEEP_MINUTES: usize = 360;
/// Shortest climb that can be a leak.
pub const MIN_SPAN_MS: u64 = 2 * 3_600_000;
/// Total growth over the climb.
pub const MIN_GROWTH_MB: f64 = 500.0;
/// Growth per hour.
pub const MIN_RATE_MB_PER_HOUR: f64 = 150.0;
/// How well a straight line explains the minutes (R², 0–1).
pub const MIN_FIT: f64 = 0.8;
/// "Never comes back down": the last minute is still near the top.
const STILL_HIGH: f64 = 0.9;
/// Apps under this size are not followed at all.
const MIN_TRACKED_BYTES: u64 = 150 * 1024 * 1024;
/// An app not seen for this long is forgotten.
const FORGET_MS: u64 = 5 * MINUTE_MS;

#[derive(Debug, Clone, PartialEq)]
pub struct Leak {
    pub key: String,
    pub name: String,
    /// Growth over the climb, bytes.
    pub grown: u64,
    pub span_ms: u64,
    /// Bytes per hour.
    pub rate: u64,
}

#[derive(Default)]
struct Track {
    name: String,
    instance: (u32, u64),
    /// (minute start ms, average bytes)
    minutes: VecDeque<(u64, f64)>,
    current: Option<(u64, f64, u32)>,
    last_seen: u64,
}

#[derive(Default)]
pub struct LeakWatch {
    apps: HashMap<String, Track>,
    leaks: Vec<Leak>,
}

/// The app's oldest main process: it changes when the app restarts.
fn instance(app: &AppGroup) -> (u32, u64) {
    app.processes
        .iter()
        .filter(|p| p.depth == 0)
        .min_by_key(|p| (p.started_at, p.pid))
        .map(|p| (p.pid, p.started_at))
        .unwrap_or_default()
}

impl LeakWatch {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn observe(&mut self, snap: &Snapshot) {
        let now = snap.timestamp_ms;
        let mut changed = false;
        for app in &snap.apps {
            // Windows' own memory (compression, kernel, services) grows and
            // shrinks by design.
            if app.category == Category::System {
                continue;
            }
            if app.memory < MIN_TRACKED_BYTES && !self.apps.contains_key(&app.key) {
                continue;
            }
            changed |= self.feed(&app.key, &app.display_name, instance(app), now, app.memory);
        }
        let before = self.apps.len();
        self.apps
            .retain(|_, t| now.saturating_sub(t.last_seen) < FORGET_MS);
        if changed || before != self.apps.len() {
            self.leaks = self.apps.iter().filter_map(|(k, t)| detect(k, t)).collect();
            self.leaks.sort_by_key(|l| std::cmp::Reverse(l.grown));
        }
    }

    /// Adds one measurement; true when a minute was completed.
    fn feed(&mut self, key: &str, name: &str, inst: (u32, u64), now: u64, memory: u64) -> bool {
        let t = self.apps.entry(key.to_owned()).or_default();
        if t.instance != inst {
            *t = Track {
                instance: inst,
                ..Default::default()
            };
        }
        t.name = name.to_owned();
        t.last_seen = now;
        let minute = now - now % MINUTE_MS;
        let mut done = false;
        match &mut t.current {
            Some((m, sum, n)) if *m == minute => {
                *sum += memory as f64;
                *n += 1;
            }
            current => {
                if let Some((m, sum, n)) = current.take() {
                    t.minutes.push_back((m, sum / n as f64));
                    if t.minutes.len() > KEEP_MINUTES {
                        t.minutes.pop_front();
                    }
                    done = true;
                }
                *current = Some((minute, memory as f64, 1));
            }
        }
        done
    }

    /// Apps followed right now.
    pub fn tracked(&self) -> usize {
        self.apps.len()
    }

    /// Minutes kept, all apps together.
    pub fn minutes(&self) -> usize {
        self.apps.values().map(|t| t.minutes.len()).sum()
    }

    pub fn leaks(&self) -> &[Leak] {
        &self.leaks
    }

    pub fn insights(&self) -> Vec<Insight> {
        self.leaks.iter().map(insight).collect()
    }
}

fn detect(key: &str, t: &Track) -> Option<Leak> {
    let pts = &t.minutes;
    let (first, last) = (pts.front()?, pts.back()?);
    let span_ms = last.0 - first.0 + MINUTE_MS;
    if span_ms < MIN_SPAN_MS || pts.len() < 60 {
        return None;
    }
    // Least squares of memory (MB) against time (hours).
    let n = pts.len() as f64;
    let xs: Vec<f64> = pts
        .iter()
        .map(|p| (p.0 - first.0) as f64 / HOUR_MS)
        .collect();
    let ys: Vec<f64> = pts.iter().map(|p| p.1 / MB).collect();
    let mx = xs.iter().sum::<f64>() / n;
    let my = ys.iter().sum::<f64>() / n;
    let (mut sxy, mut sxx, mut syy) = (0.0, 0.0, 0.0);
    for (x, y) in xs.iter().zip(&ys) {
        sxy += (x - mx) * (y - my);
        sxx += (x - mx) * (x - mx);
        syy += (y - my) * (y - my);
    }
    if sxx == 0.0 || syy == 0.0 {
        return None;
    }
    let slope = sxy / sxx;
    let fit = sxy * sxy / (sxx * syy);
    let hours = span_ms as f64 / HOUR_MS;
    let growth = slope * hours;
    let top = ys.iter().cloned().fold(0.0, f64::max);
    let still_high = *ys.last()? >= STILL_HIGH * top;
    (fit >= MIN_FIT && slope >= MIN_RATE_MB_PER_HOUR && growth >= MIN_GROWTH_MB && still_high).then(
        || Leak {
            key: key.to_owned(),
            name: t.name.clone(),
            grown: (growth * MB) as u64,
            span_ms,
            rate: (slope * MB) as u64,
        },
    )
}

fn insight(l: &Leak) -> Insight {
    let (name, grown, rate) = (&l.name, format::bytes(l.grown), format::bytes(l.rate));
    let during = crate::history::duration_text(l.span_ms);
    Insight {
        id: format!("app-leak:{}", l.key),
        severity: Severity::Warning,
        title: crate::tr!(
            format!("{name} has grown by {grown} in {during}, without coming back down"),
            format!("{name} a pris {grown} en {during}, sans redescendre")
        ),
        detail: crate::tr!(
            format!("Its memory has been climbing steadily (about {rate} per hour) and never goes back down. That looks like a memory leak: the app keeps memory it no longer uses."),
            format!("Sa mémoire monte régulièrement (environ {rate} par heure) et ne redescend jamais. Cela ressemble à une fuite de mémoire\u{202f}: l'application garde de la mémoire dont elle ne se sert plus.")
        ),
        suggestion: Some(crate::tr!(
            format!("Closing and reopening {name} would free about {grown}. If it keeps happening, an update of the app often fixes it."),
            format!("Fermer puis rouvrir {name} libérerait environ {grown}. Si cela revient souvent, une mise à jour de l'application corrige souvent ce genre de problème.")
        )),
        app_key: Some(l.key.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: u64 = 1_750_000_000_000;
    const MBU: u64 = 1024 * 1024;

    /// Feeds one value every 30 s for `minutes`, from `f(minute)` in MB.
    fn run(w: &mut LeakWatch, inst: (u32, u64), minutes: u64, f: impl Fn(u64) -> f64) {
        for i in 0..minutes * 2 {
            let now = T0 + i * 30_000;
            let m = (f(i / 2) * MBU as f64) as u64;
            w.feed("ms-teams", "Microsoft Teams", inst, now, m);
        }
        w.leaks = w.apps.iter().filter_map(|(k, t)| detect(k, t)).collect();
    }

    #[test]
    fn steady_climb_is_a_leak() {
        let mut w = LeakWatch::new();
        // 800 MB → 1.6 GB over 3 h, with a little noise.
        run(&mut w, (1, 1), 180, |m| {
            800.0 + m as f64 * 4.5 + ((m % 7) as f64 - 3.0) * 8.0
        });
        let l = &w.leaks()[0];
        assert_eq!(l.key, "ms-teams");
        assert!(
            l.grown > 700 * MBU && l.grown < 900 * MBU,
            "{}",
            l.grown / MBU
        );
        assert!(l.rate > 250 * MBU);
        assert_eq!(insight(l).id, "app-leak:ms-teams");
    }

    #[test]
    fn flat_or_short_or_slow_is_not() {
        let mut w = LeakWatch::new();
        run(&mut w, (1, 1), 240, |m| 1500.0 + ((m * 37) % 100) as f64);
        assert!(w.leaks().is_empty(), "flat with noise");

        let mut w = LeakWatch::new();
        run(&mut w, (1, 1), 90, |m| 500.0 + m as f64 * 10.0);
        assert!(w.leaks().is_empty(), "too short");

        let mut w = LeakWatch::new();
        run(&mut w, (1, 1), 240, |m| 500.0 + m as f64 * 1.5);
        assert!(w.leaks().is_empty(), "90 MB/h is too slow");
    }

    #[test]
    fn coming_back_down_or_restarting_is_not() {
        let mut w = LeakWatch::new();
        run(&mut w, (1, 1), 180, |m| {
            if m < 170 {
                800.0 + m as f64 * 5.0
            } else {
                900.0
            }
        });
        assert!(w.leaks().is_empty(), "came back down");

        let mut w = LeakWatch::new();
        run(&mut w, (1, 1), 100, |m| 800.0 + m as f64 * 5.0);
        // Restarted: a new main process, counting starts afresh.
        for i in 0..160 {
            let now = T0 + 100 * MINUTE_MS + i * 30_000;
            w.feed(
                "ms-teams",
                "Microsoft Teams",
                (2, 9),
                now,
                (1300 + i * 2) * MBU,
            );
        }
        w.leaks = w.apps.iter().filter_map(|(k, t)| detect(k, t)).collect();
        assert!(w.leaks().is_empty(), "restarted 80 min ago");
    }
}
