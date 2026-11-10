//! Vigil's memory of the past days: "why was my PC slow at 14:32?".
//!
//! Every [`SAMPLE_EVERY_MS`], the ticks measured since the previous sample are
//! averaged into one compact line appended to a file per day
//! (`history/history-YYYY-MM-DD.jsonl`, UTC days). A line keeps the whole-PC
//! figures and the few apps that mattered at that moment. [`KEEP_DAYS`] days
//! are kept, a few megabytes per day.
//!
//! Time without samples (Vigil closed, PC asleep) stays a gap: nothing is
//! invented. Reading turns the lines into evenly spaced points for a chart,
//! the gaps, and the moments the PC was strained ([`Episode`]), with the apps
//! behind them in plain words.

use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::format;
use crate::model::Snapshot;

/// One line every 15 s.
pub const SAMPLE_EVERY_MS: u64 = 15_000;
/// Days of history kept on disk.
pub const KEEP_DAYS: u64 = 10;
/// No sample for longer than this: Vigil was not measuring.
pub const GAP_MS: u64 = 60_000;

const DAY_MS: u64 = 86_400_000;
const KB: u64 = 1024;
const MB: u64 = 1024 * 1024;

/// How many apps of each kind a line keeps.
const TOP_CPU: usize = 5;
const TOP_MEMORY: usize = 5;
const TOP_DISK: usize = 3;
const TOP_NET: usize = 3;

/// A strained moment: processor busy, memory or virtual memory nearly full.
const CPU_STRAINED: f32 = 85.0;
const MEMORY_STRAINED: f32 = 90.0;
const COMMIT_STRAINED: f32 = 90.0;
/// Shortest slowdown worth listing.
const MIN_EPISODE_MS: u64 = 60_000;
/// Calm samples shorter than this inside a slowdown don't split it.
const EPISODE_BRIDGE_MS: u64 = 3 * SAMPLE_EVERY_MS;

/// One app in a line: key, CPU %, memory MB, disk KB/s, network KB/s.
/// A tuple is written as a JSON array: `["ms-teams",4.2,1730,12,3]`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppEntry(pub String, pub f32, pub u64, pub u64, pub u64);

/// Background work forced on the PC during a line: processor %, disk KB/s and
/// the busiest activity (`background::Activity` key). Written as an array:
/// `[34.2,5100,"configManager"]`. Absent in files written before it existed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BgEntry(pub f32, pub u64, pub Option<String>);

/// One line of the history: averages over the 15 s that end at `t`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    /// End of the period, Unix ms.
    pub t: u64,
    /// Processor, %.
    pub c: f32,
    /// Memory used, % of RAM.
    pub m: f32,
    /// Memory used, MB.
    pub mu: u64,
    /// Virtual memory (commit), % of its limit. Windows only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub k: Option<f32>,
    /// Disk, KB/s (all apps).
    pub d: u64,
    /// Network received / sent, KB/s (whole PC).
    pub r: u64,
    pub s: u64,
    /// The apps that mattered.
    pub a: Vec<AppEntry>,
    /// Background work, when there was some (see [`BgEntry`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub b: Option<BgEntry>,
}

/// A file holds sample lines and, when an app first appears in it, a line
/// with its display name (names are not repeated on every line).
#[derive(Debug, Deserialize, Serialize)]
#[serde(untagged)]
enum Line {
    Names { names: HashMap<String, String> },
    Sample(Sample),
}

// ---------------------------------------------------------------- recording

#[derive(Default)]
struct AppAcc {
    name: String,
    cpu: f64,
    memory: f64,
    disk: f64,
    net: f64,
}

/// Ticks measured since the last line.
#[derive(Default)]
pub struct Accumulator {
    start: u64,
    n: u32,
    cpu: f64,
    memory: f64,
    memory_used: f64,
    commit: f64,
    commit_n: u32,
    disk: f64,
    received: f64,
    sent: f64,
    apps: HashMap<String, AppAcc>,
    bg_cpu: f64,
    bg_disk: f64,
    bg_by: HashMap<&'static str, f64>,
}

impl Accumulator {
    pub fn add(&mut self, snap: &Snapshot) {
        if self.n == 0 {
            self.start = snap.timestamp_ms;
        }
        self.n += 1;
        self.cpu += snap.cpu.usage as f64;
        self.memory += snap.memory.used_percent();
        self.memory_used += snap.memory.used as f64;
        if let Some(c) = snap.memory.commit_percent() {
            self.commit += c;
            self.commit_n += 1;
        }
        self.received += snap.network.received as f64;
        self.sent += snap.network.sent as f64;
        for p in snap.apps.iter().flat_map(|a| &a.processes) {
            let Some(b) = p.background.filter(|b| b.is_managed()) else {
                continue;
            };
            let disk = (p.disk_read + p.disk_write) as f64;
            self.bg_cpu += p.cpu as f64;
            self.bg_disk += disk;
            *self.bg_by.entry(b.activity.key()).or_default() += p.cpu as f64 + disk / MB as f64;
        }
        for app in &snap.apps {
            let disk = (app.disk_read + app.disk_write) as f64;
            self.disk += disk;
            // Keys and names are copied once per 15 s line, not at every tick.
            let acc = match self.apps.get_mut(&app.key) {
                Some(acc) => acc,
                None => self.apps.entry(app.key.clone()).or_insert_with(|| AppAcc {
                    name: app.display_name.clone(),
                    ..Default::default()
                }),
            };
            acc.cpu += app.cpu as f64;
            acc.memory += app.memory as f64;
            acc.disk += disk;
            acc.net += app.net.total() as f64;
        }
    }

    /// Time covered so far, ms.
    pub fn span(&self, now: u64) -> u64 {
        if self.n == 0 {
            0
        } else {
            now.saturating_sub(self.start)
        }
    }

    /// The averaged line, and the display names of its apps. Empties the accumulator.
    pub fn take(&mut self, t: u64) -> Option<(Sample, Vec<(String, String)>)> {
        if self.n == 0 {
            return None;
        }
        let acc = std::mem::take(self);
        let n = acc.n as f64;
        let avg = |v: f64| v / n;

        struct App {
            key: String,
            name: String,
            cpu: f64,
            memory: f64,
            disk: f64,
            net: f64,
        }
        let apps: Vec<App> = acc
            .apps
            .into_iter()
            .map(|(key, a)| App {
                key,
                name: a.name,
                cpu: avg(a.cpu),
                memory: avg(a.memory),
                disk: avg(a.disk),
                net: avg(a.net),
            })
            .collect();

        // The union of the top apps for each measure.
        let mut keep: HashSet<usize> = HashSet::new();
        let mut top = |by: &dyn Fn(&App) -> f64, n: usize, min: f64| {
            let mut idx: Vec<usize> = (0..apps.len()).filter(|&i| by(&apps[i]) > min).collect();
            idx.sort_by(|&x, &y| by(&apps[y]).total_cmp(&by(&apps[x])));
            keep.extend(idx.into_iter().take(n));
        };
        top(&|a| a.cpu, TOP_CPU, 0.5);
        top(&|a| a.memory, TOP_MEMORY, 0.0);
        top(&|a| a.disk, TOP_DISK, 0.0);
        top(&|a| a.net, TOP_NET, 0.0);

        let mut kept: Vec<&App> = keep.into_iter().map(|i| &apps[i]).collect();
        kept.sort_by(|x, y| {
            y.memory
                .total_cmp(&x.memory)
                .then_with(|| x.key.cmp(&y.key))
        });

        let bg_cpu = avg(acc.bg_cpu).min(100.0);
        let bg_disk = avg(acc.bg_disk);
        let b = (bg_cpu >= 0.5 || bg_disk >= 100.0 * KB as f64).then(|| {
            let main = acc
                .bg_by
                .iter()
                .max_by(|x, y| x.1.total_cmp(y.1))
                .map(|(k, _)| (*k).to_owned());
            BgEntry(round1(bg_cpu), (bg_disk / KB as f64).round() as u64, main)
        });
        let sample = Sample {
            b,
            t,
            c: round1(avg(acc.cpu)),
            m: round1(avg(acc.memory)),
            mu: (avg(acc.memory_used) / MB as f64).round() as u64,
            k: (acc.commit_n > 0).then(|| round1(acc.commit / acc.commit_n as f64)),
            d: (avg(acc.disk) / KB as f64).round() as u64,
            r: (avg(acc.received) / KB as f64).round() as u64,
            s: (avg(acc.sent) / KB as f64).round() as u64,
            a: kept
                .iter()
                .map(|a| {
                    AppEntry(
                        a.key.clone(),
                        round1(a.cpu),
                        (a.memory / MB as f64).round() as u64,
                        (a.disk / KB as f64).round() as u64,
                        (a.net / KB as f64).round() as u64,
                    )
                })
                .collect(),
        };
        let names = kept
            .iter()
            .map(|a| (a.key.clone(), a.name.clone()))
            .collect();
        Some((sample, names))
    }
}

fn round1(v: f64) -> f32 {
    ((v * 10.0).round() / 10.0) as f32
}

/// Feeds the accumulator at every tick and appends a line every 15 s.
pub struct Recorder {
    dir: PathBuf,
    acc: Accumulator,
    /// Names already written in today's file.
    named: (u64, HashSet<String>),
    cleaned_day: u64,
}

impl Recorder {
    /// `dir` is created on the first write.
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            acc: Accumulator::default(),
            named: (0, HashSet::new()),
            cleaned_day: 0,
        }
    }

    /// Call after every measurement.
    pub fn observe(&mut self, snap: &Snapshot) {
        self.acc.add(snap);
        let now = snap.timestamp_ms;
        if self.acc.span(now) + 500 < SAMPLE_EVERY_MS {
            return;
        }
        if let Some((sample, names)) = self.acc.take(now) {
            let _ = self.write(&sample, names);
        }
    }

    fn write(&mut self, sample: &Sample, names: Vec<(String, String)>) -> std::io::Result<()> {
        let day = sample.t / DAY_MS;
        if self.named.0 != day {
            self.named = (day, HashSet::new());
        }
        if self.cleaned_day != day {
            self.cleaned_day = day;
            cleanup(&self.dir, day);
        }
        fs::create_dir_all(&self.dir)?;
        let mut out = String::new();
        let new: HashMap<String, String> = names
            .into_iter()
            .filter(|(k, _)| !self.named.1.contains(k))
            .collect();
        if !new.is_empty() {
            self.named.1.extend(new.keys().cloned());
            out.push_str(&serde_json::to_string(&Line::Names { names: new })?);
            out.push('\n');
        }
        out.push_str(&serde_json::to_string(sample)?);
        out.push('\n');
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(file_for(&self.dir, day))?
            .write_all(out.as_bytes())
    }
}

/// `YYYY-MM-DD` of a day number (days since 1970-01-01, UTC).
fn civil(day: u64) -> (i64, u32, u32) {
    // Howard Hinnant's days_from_civil, inverted.
    let z = day as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

fn file_for(dir: &Path, day: u64) -> PathBuf {
    let (y, m, d) = civil(day);
    dir.join(format!("history-{y:04}-{m:02}-{d:02}.jsonl"))
}

/// Deletes the files older than [`KEEP_DAYS`].
fn cleanup(dir: &Path, today: u64) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let keep: HashSet<PathBuf> = (0..KEEP_DAYS)
        .filter_map(|i| today.checked_sub(i))
        .map(|d| file_for(dir, d))
        .collect();
    for e in entries.flatten() {
        let p = e.path();
        let ours = p
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("history-") && n.ends_with(".jsonl"));
        if ours && !keep.contains(&p) {
            let _ = fs::remove_file(p);
        }
    }
}

// ---------------------------------------------------------------- reading

/// Samples of a period, oldest first, with the apps' display names.
#[derive(Debug, Default)]
pub struct Stored {
    pub samples: Vec<Sample>,
    pub names: HashMap<String, String>,
}

impl Stored {
    pub fn name(&self, key: &str) -> String {
        self.names
            .get(key)
            .cloned()
            .unwrap_or_else(|| crate::catalog::fallback_name(key))
    }
}

/// Reads the samples between `from` and `to` (Unix ms) from the day files.
pub fn read(dir: &Path, from: u64, to: u64) -> Stored {
    let mut stored = Stored::default();
    for day in from / DAY_MS..=to / DAY_MS {
        let Ok(text) = fs::read_to_string(file_for(dir, day)) else {
            continue;
        };
        parse_into(&text, from, to, &mut stored);
    }
    stored.samples.sort_by_key(|s| s.t);
    stored.samples.dedup_by_key(|s| s.t);
    stored
}

fn parse_into(text: &str, from: u64, to: u64, stored: &mut Stored) {
    for line in text.lines() {
        // A line cut by a crash or a full disk is skipped, not fatal.
        match serde_json::from_str::<Line>(line) {
            Ok(Line::Names { names }) => stored.names.extend(names),
            Ok(Line::Sample(s)) if s.t >= from && s.t <= to => stored.samples.push(s),
            _ => {}
        }
    }
}

/// A point of the chart (averages over `step_ms`); `None` where nothing was measured.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Point {
    pub t: u64,
    pub cpu: Option<f32>,
    pub memory: Option<f32>,
    pub memory_used: Option<u64>,
    pub commit: Option<f32>,
    pub disk: Option<u64>,
    pub received: Option<u64>,
    pub sent: Option<u64>,
    /// Background work forced on the PC: processor %, disk bytes/s. `None` where
    /// unknown (nothing measured, or files from before it was recorded).
    pub background: Option<f32>,
    pub background_disk: Option<u64>,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Span {
    pub from: u64,
    pub to: u64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum Strain {
    Cpu,
    Memory,
    Commit,
}

/// An app at a moment or during a slowdown (bytes and bytes/s).
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppFigures {
    pub key: String,
    pub name: String,
    pub cpu: f32,
    pub memory: u64,
    pub disk: u64,
    pub net: u64,
}

/// A slowdown: the PC was strained for at least a minute.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Episode {
    pub from: u64,
    pub to: u64,
    /// What was saturated, the main cause first.
    pub strains: Vec<Strain>,
    pub peak_cpu: f32,
    pub peak_memory: f32,
    pub peak_commit: Option<f32>,
    pub title: String,
    /// "Why", in plain words.
    pub detail: String,
    pub culprits: Vec<AppFigures>,
    /// Background work forced on the PC caused most of it.
    pub background: Option<BgCause>,
}

/// The background activity behind a slowdown: its key
/// (`background::Activity`), name and average processor share.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BgCause {
    pub activity: String,
    pub name: String,
    pub cpu: f32,
}

/// Background work explains a processor slowdown when it took at least this
/// share of the processor's average load…
const BG_CAUSE_SHARE: f64 = 0.5;
/// …and at least this much of the processor.
const BG_CAUSE_MIN: f64 = 15.0;

fn background_cause(run: &[&Sample]) -> Option<BgCause> {
    let n = run.len() as f64;
    let cpu = run.iter().map(|s| s.c as f64).sum::<f64>() / n;
    let bg = run
        .iter()
        .filter_map(|s| s.b.as_ref())
        .map(|b| b.0 as f64)
        .sum::<f64>()
        / n;
    if bg < BG_CAUSE_MIN || bg < cpu * BG_CAUSE_SHARE {
        return None;
    }
    let mut by: HashMap<&str, f64> = HashMap::new();
    for b in run.iter().filter_map(|s| s.b.as_ref()) {
        if let Some(k) = &b.2 {
            *by.entry(k.as_str()).or_default() += b.0 as f64;
        }
    }
    let key = by.into_iter().max_by(|a, b| a.1.total_cmp(&b.1))?.0;
    let activity = crate::background::Activity::from_key(key)?;
    Some(BgCause {
        activity: key.to_owned(),
        name: activity.name().to_owned(),
        cpu: round1(bg),
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Timeline {
    pub from: u64,
    pub to: u64,
    pub step_ms: u64,
    pub points: Vec<Point>,
    /// Periods without measurements (Vigil closed, PC asleep).
    pub gaps: Vec<Span>,
    pub episodes: Vec<Episode>,
}

/// What was running at one moment.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Moment {
    /// The sample's time (end of its 15 s).
    pub t: u64,
    pub point: Point,
    pub apps: Vec<AppFigures>,
    pub episode: Option<Episode>,
    /// Background work forced on the PC at that moment.
    pub background: Option<BgCause>,
}

fn point_of(s: &Sample) -> Point {
    Point {
        t: s.t,
        cpu: Some(s.c),
        memory: Some(s.m),
        memory_used: Some(s.mu * MB),
        commit: s.k,
        disk: Some(s.d * KB),
        received: Some(s.r * KB),
        sent: Some(s.s * KB),
        background: Some(s.b.as_ref().map_or(0.0, |b| b.0)),
        background_disk: Some(s.b.as_ref().map_or(0, |b| b.1 * KB)),
    }
}

fn figures(stored: &Stored, a: &AppEntry) -> AppFigures {
    AppFigures {
        key: a.0.clone(),
        name: stored.name(&a.0),
        cpu: a.1,
        memory: a.2 * MB,
        disk: a.3 * KB,
        net: a.4 * KB,
    }
}

/// Evenly spaced points (at most `max_points`), gaps and slowdowns of a period.
pub fn timeline(stored: &Stored, from: u64, to: u64, max_points: usize) -> Timeline {
    let to = to.max(from + SAMPLE_EVERY_MS);
    let span = to - from;
    let step = span.div_ceil(max_points.max(1) as u64).max(SAMPLE_EVERY_MS);
    let n = span.div_ceil(step) as usize;

    // Bucket k covers (to - (n-k)·step, to - (n-k-1)·step]; its point sits at its end.
    #[derive(Default, Clone)]
    struct Sum {
        n: u32,
        c: f64,
        m: f64,
        mu: f64,
        k: f64,
        kn: u32,
        d: f64,
        r: f64,
        s: f64,
        bc: f64,
        bd: f64,
    }
    let mut sums = vec![Sum::default(); n];
    let first = to.saturating_sub(n as u64 * step);
    for s in &stored.samples {
        if s.t <= first || s.t > to {
            continue;
        }
        let k = ((s.t - first - 1) / step) as usize;
        let b = &mut sums[k.min(n - 1)];
        b.n += 1;
        b.c += s.c as f64;
        b.m += s.m as f64;
        b.mu += s.mu as f64;
        if let Some(k) = s.k {
            b.k += k as f64;
            b.kn += 1;
        }
        b.d += s.d as f64;
        b.r += s.r as f64;
        b.s += s.s as f64;
        if let Some(bg) = &s.b {
            b.bc += bg.0 as f64;
            b.bd += bg.1 as f64;
        }
    }
    let points = sums
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let t = first + (i as u64 + 1) * step;
            if b.n == 0 {
                return Point {
                    t,
                    cpu: None,
                    memory: None,
                    memory_used: None,
                    commit: None,
                    disk: None,
                    received: None,
                    sent: None,
                    background: None,
                    background_disk: None,
                };
            }
            let n = b.n as f64;
            Point {
                t,
                cpu: Some(round1(b.c / n)),
                memory: Some(round1(b.m / n)),
                memory_used: Some((b.mu / n) as u64 * MB),
                commit: (b.kn > 0).then(|| round1(b.k / b.kn as f64)),
                disk: Some((b.d / n) as u64 * KB),
                received: Some((b.r / n) as u64 * KB),
                sent: Some((b.s / n) as u64 * KB),
                background: Some(round1(b.bc / n)),
                background_disk: Some((b.bd / n) as u64 * KB),
            }
        })
        .collect();

    Timeline {
        from,
        to,
        step_ms: step,
        points,
        gaps: gaps(&stored.samples, from, to),
        episodes: episodes(stored),
    }
}

/// Periods with no sample for more than [`GAP_MS`].
pub fn gaps(samples: &[Sample], from: u64, to: u64) -> Vec<Span> {
    let mut out = Vec::new();
    // A sample covers the 15 s before its time.
    let mut covered_to = from;
    for s in samples.iter().filter(|s| s.t > from && s.t <= to) {
        let start = s.t.saturating_sub(SAMPLE_EVERY_MS);
        if start > covered_to + GAP_MS {
            out.push(Span {
                from: covered_to,
                to: start,
            });
        }
        covered_to = covered_to.max(s.t);
    }
    if to > covered_to + GAP_MS {
        out.push(Span {
            from: covered_to,
            to,
        });
    }
    out
}

fn strains_of(s: &Sample) -> Vec<Strain> {
    let mut v = Vec::new();
    if s.c >= CPU_STRAINED {
        v.push(Strain::Cpu);
    }
    if s.m >= MEMORY_STRAINED {
        v.push(Strain::Memory);
    }
    if s.k.is_some_and(|k| k >= COMMIT_STRAINED) {
        v.push(Strain::Commit);
    }
    v
}

/// The slowdowns among the samples, oldest first.
pub fn episodes(stored: &Stored) -> Vec<Episode> {
    let mut out = Vec::new();
    let mut run: Vec<&Sample> = Vec::new();
    let mut last_strained: Option<u64> = None;
    for s in &stored.samples {
        let strained = !strains_of(s).is_empty();
        if strained {
            if last_strained.is_some_and(|t| s.t.saturating_sub(t) > EPISODE_BRIDGE_MS) {
                out.extend(episode(stored, &run));
                run.clear();
            }
            last_strained = Some(s.t);
        }
        if last_strained.is_some() && (strained || !run.is_empty()) {
            run.push(s);
        }
    }
    out.extend(episode(stored, &run));
    out
}

fn episode(stored: &Stored, run: &[&Sample]) -> Option<Episode> {
    // Calm samples at the end belong to the bridge, not the slowdown.
    let end = run.iter().rposition(|s| !strains_of(s).is_empty())?;
    let run = &run[..=end];
    let from = run[0].t.saturating_sub(SAMPLE_EVERY_MS);
    let to = run[end].t;
    if to - from < MIN_EPISODE_MS {
        return None;
    }

    let mut counts: HashMap<Strain, usize> = HashMap::new();
    for s in run {
        for k in strains_of(s) {
            *counts.entry(k).or_default() += 1;
        }
    }
    let mut strains: Vec<(Strain, usize)> = counts.into_iter().collect();
    strains.sort_by_key(|&(k, n)| (std::cmp::Reverse(n), k as u8));
    let strains: Vec<Strain> = strains.into_iter().map(|(k, _)| k).collect();
    let main = strains[0];

    // Average figures of each app over the slowdown (absent = not among the top).
    let n = run.len() as f64;
    let mut sum: HashMap<&str, (f64, f64, f64, f64)> = HashMap::new();
    for s in run {
        for a in &s.a {
            let e = sum.entry(a.0.as_str()).or_default();
            e.0 += a.1 as f64;
            e.1 += a.2 as f64;
            e.2 += a.3 as f64;
            e.3 += a.4 as f64;
        }
    }
    let mut apps: Vec<AppFigures> = sum
        .into_iter()
        .map(|(k, (c, m, d, net))| AppFigures {
            key: k.to_owned(),
            name: stored.name(k),
            cpu: round1(c / n),
            memory: (m / n) as u64 * MB,
            disk: (d / n) as u64 * KB,
            net: (net / n) as u64 * KB,
        })
        .collect();
    match main {
        Strain::Cpu => {
            apps.retain(|a| a.cpu >= 2.0);
            apps.sort_by(|a, b| b.cpu.total_cmp(&a.cpu));
        }
        Strain::Memory | Strain::Commit => {
            apps.retain(|a| a.memory >= 200 * MB);
            apps.sort_by_key(|a| std::cmp::Reverse(a.memory));
        }
    }
    apps.truncate(3);

    let avg = |f: &dyn Fn(&Sample) -> f32| run.iter().map(|s| f(s) as f64).sum::<f64>() / n;
    let peak = |f: &dyn Fn(&Sample) -> f32| run.iter().map(|s| f(s)).fold(0.0f32, f32::max);
    let peak_commit = run.iter().filter_map(|s| s.k).reduce(f32::max);
    let minutes = duration_text(to - from);

    let named: Vec<String> = apps
        .iter()
        .map(|a| match main {
            Strain::Cpu => format!("{} ({})", a.name, format::pct(a.cpu as f64)),
            _ => format!("{} ({})", a.name, format::bytes(a.memory)),
        })
        .collect();
    let who = format::list(&named);
    let (mut title, mut detail) = match main {
        Strain::Cpu => {
            let level = format::pct(avg(&|s| s.c));
            (
                crate::tr!("Processor saturated", "Processeur saturé").to_owned(),
                if apps.is_empty() {
                    crate::tr!(
                        format!("The processor averaged {level} for {minutes}. No single app stood out: many small ones added up."),
                        format!("Le processeur a tourné à {level} en moyenne pendant {minutes}. Aucune application ne ressortait\u{202f}: beaucoup de petites se sont additionnées.")
                    )
                } else {
                    crate::tr!(
                        format!("The processor averaged {level} for {minutes}, mostly because of {who}."),
                        format!("Le processeur a tourné à {level} en moyenne pendant {minutes}, surtout à cause de {who}.")
                    )
                },
            )
        }
        Strain::Memory => {
            let level = format::pct(avg(&|s| s.m));
            (
                crate::tr!("Memory almost full", "Mémoire presque pleine").to_owned(),
                if apps.is_empty() {
                    crate::tr!(
                        format!("Memory was {level} full for {minutes}, with no single app standing out."),
                        format!("La mémoire était pleine à {level} pendant {minutes}, sans qu'une application ne ressorte.")
                    )
                } else {
                    crate::tr!(
                        format!("Memory was {level} full for {minutes}. The biggest users: {who}."),
                        format!("La mémoire était pleine à {level} pendant {minutes}. Les plus gros consommateurs\u{202f}: {who}.")
                    )
                },
            )
        }
        Strain::Commit => {
            let level = format::pct(avg(&|s| s.k.unwrap_or(0.0)));
            (
                crate::tr!(
                    "Virtual memory near its limit",
                    "Mémoire virtuelle proche de la limite"
                )
                .to_owned(),
                crate::tr!(
                    format!("Reserved memory reached {level} of its limit for {minutes}; apps may have failed to open. The biggest users: {who}."),
                    format!("La mémoire réservée a atteint {level} de sa limite pendant {minutes}\u{202f}; des applications ont pu refuser de s'ouvrir. Les plus gros consommateurs\u{202f}: {who}.")
                ),
            )
        }
    };
    // Mention a second saturated resource in a short sentence.
    if let Some(second) = strains.get(1) {
        let extra = match second {
            Strain::Cpu => crate::tr!(
                format!(
                    " The processor also peaked at {}.",
                    format::pct(peak(&|s| s.c) as f64)
                ),
                format!(
                    " Le processeur a aussi atteint {}.",
                    format::pct(peak(&|s| s.c) as f64)
                )
            ),
            Strain::Memory => crate::tr!(
                format!(
                    " Memory was also {} full.",
                    format::pct(peak(&|s| s.m) as f64)
                ),
                format!(
                    " La mémoire était aussi pleine à {}.",
                    format::pct(peak(&|s| s.m) as f64)
                )
            ),
            Strain::Commit => crate::tr!(
                " Virtual memory was also near its limit.".to_owned(),
                " La mémoire virtuelle était aussi proche de sa limite.".to_owned()
            ),
        };
        detail.push_str(&extra);
    }

    let background = (main == Strain::Cpu)
        .then(|| background_cause(run))
        .flatten();
    if let Some(cause) = &background {
        let share = format::pct(cause.cpu as f64);
        let name = &cause.name;
        title = crate::tr!(
            format!("Processor saturated by background work: {name}"),
            format!("Processeur saturé par une tâche en arrière-plan\u{a0}: {name}")
        );
        detail = crate::tr!(
            format!("Cause: {name}, running in the background ({share} of the processor on average). {detail}"),
            format!("Cause\u{a0}: {name}, en arrière-plan ({share} du processeur en moyenne). {detail}")
        );
    }

    Some(Episode {
        background,
        from,
        to,
        strains,
        peak_cpu: peak(&|s| s.c),
        peak_memory: peak(&|s| s.m),
        peak_commit,
        title,
        detail,
        culprits: apps,
    })
}

/// "4 min", "1 h 20" (French: "1 h 20").
pub(crate) fn duration_text(ms: u64) -> String {
    let minutes = (ms as f64 / 60_000.0).round().max(1.0) as u64;
    if minutes < 60 {
        format!("{minutes}\u{a0}min")
    } else if minutes.is_multiple_of(60) {
        format!("{}\u{a0}h", minutes / 60)
    } else {
        format!("{}\u{a0}h\u{a0}{:02}", minutes / 60, minutes % 60)
    }
}

/// What was running at `t`: the nearest sample (within two samples), and the
/// slowdown it belongs to, if any.
pub fn moment(stored: &Stored, t: u64) -> Option<Moment> {
    let s = stored
        .samples
        .iter()
        .min_by_key(|s| s.t.abs_diff(t))
        .filter(|s| s.t.abs_diff(t) <= 2 * SAMPLE_EVERY_MS)?;
    let mut apps: Vec<AppFigures> = s.a.iter().map(|a| figures(stored, a)).collect();
    apps.sort_by(|a, b| {
        b.cpu
            .total_cmp(&a.cpu)
            .then_with(|| b.memory.cmp(&a.memory))
    });
    let episode = episodes(stored)
        .into_iter()
        .find(|e| s.t >= e.from && s.t <= e.to);
    let background = s.b.as_ref().and_then(|b| {
        let key = b.2.as_deref()?;
        let activity = crate::background::Activity::from_key(key)?;
        (b.0 >= 1.0 || b.1 >= 1024).then(|| BgCause {
            activity: key.to_owned(),
            name: activity.name().to_owned(),
            cpu: b.0,
        })
    });
    Some(Moment {
        t: s.t,
        point: point_of(s),
        apps,
        episode,
        background,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(t: u64, c: f32, m: f32, apps: Vec<AppEntry>) -> Sample {
        Sample {
            t,
            c,
            m,
            mu: 8000,
            k: Some(50.0),
            d: 0,
            r: 0,
            s: 0,
            a: apps,
            b: None,
        }
    }

    fn app(key: &str, cpu: f32, mem_mb: u64) -> AppEntry {
        AppEntry(key.into(), cpu, mem_mb, 0, 0)
    }

    fn stored(samples: Vec<Sample>) -> Stored {
        let mut names = HashMap::new();
        names.insert("ms-teams".to_owned(), "Microsoft Teams".to_owned());
        names.insert("chrome".to_owned(), "Google Chrome".to_owned());
        Stored { samples, names }
    }

    const T0: u64 = 1_750_000_000_000;

    #[test]
    fn background_work_is_recorded_and_blamed() {
        // A line written before background work was recorded still reads.
        let old = r#"{"t":1,"c":10.0,"m":50.0,"mu":8000,"d":0,"r":0,"s":0,"a":[]}"#;
        let mut st = Stored::default();
        parse_into(old, 0, 10, &mut st);
        assert_eq!(st.samples.len(), 1);
        assert_eq!(st.samples[0].b, None);

        // Five minutes at 95 % CPU, 70 points of it Configuration Manager.
        let run: Vec<Sample> = (0..20)
            .map(|i| {
                let mut s = sample(T0 + i * SAMPLE_EVERY_MS, 95.0, 50.0, vec![]);
                s.b = Some(BgEntry(70.0, 2000, Some("configManager".into())));
                s
            })
            .collect();
        let ep = &episodes(&stored(run.clone()))[0];
        let cause = ep.background.as_ref().expect("background cause");
        assert_eq!(cause.activity, "configManager");
        assert_eq!(cause.cpu, 70.0);
        assert!(ep.title.contains("Configuration Manager"));
        let line = serde_json::to_string(&run[0]).unwrap();
        assert!(
            line.ends_with(r#""b":[70.0,2000,"configManager"]}"#),
            "{line}"
        );

        // Background work that is only a small part of the load is not blamed.
        let run: Vec<Sample> = (0..20)
            .map(|i| {
                let mut s = sample(T0 + i * SAMPLE_EVERY_MS, 95.0, 50.0, vec![]);
                s.b = Some(BgEntry(10.0, 0, Some("windowsUpdate".into())));
                s
            })
            .collect();
        assert!(episodes(&stored(run))[0].background.is_none());
    }

    #[test]
    fn civil_dates() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(19_723), (2024, 1, 1));
        assert_eq!(civil(19_782), (2024, 2, 29));
    }

    #[test]
    fn lines_round_trip_and_survive_garbage() {
        let s = sample(T0, 12.5, 61.0, vec![app("chrome", 3.0, 900)]);
        let mut text = serde_json::to_string(&Line::Names {
            names: [("chrome".to_owned(), "Google Chrome".to_owned())].into(),
        })
        .unwrap();
        text.push('\n');
        text.push_str(&serde_json::to_string(&s).unwrap());
        text.push_str("\n{\"t\":12,\"c\":");
        let mut st = Stored::default();
        parse_into(&text, 0, u64::MAX, &mut st);
        assert_eq!(st.samples, vec![s]);
        assert_eq!(st.name("chrome"), "Google Chrome");
    }

    #[test]
    fn a_minute_of_saturated_processor_is_an_episode() {
        // English: tests never switch the global language.
        {
            let mut samples = Vec::new();
            for i in 0..20 {
                let busy = (4..10).contains(&i); // 6 samples = 90 s
                let c = if busy { 96.0 } else { 20.0 };
                let teams = if busy { 60.0 } else { 2.0 };
                samples.push(sample(
                    T0 + i * SAMPLE_EVERY_MS,
                    c,
                    60.0,
                    vec![app("ms-teams", teams, 1500), app("chrome", 10.0, 2000)],
                ));
            }
            let eps = episodes(&stored(samples));
            assert_eq!(eps.len(), 1);
            let e = &eps[0];
            assert_eq!(e.strains, vec![Strain::Cpu]);
            assert_eq!(e.to - e.from, 90_000);
            assert_eq!(e.culprits[0].name, "Microsoft Teams");
            assert!(e.detail.contains("Microsoft Teams (60%)"), "{}", e.detail);
        }
    }

    #[test]
    fn short_spikes_are_not_episodes_and_short_dips_dont_split() {
        let mut samples = Vec::new();
        for i in 0..30u64 {
            // A 30 s spike, then a long one with a single calm sample inside.
            let c = match i {
                2 | 3 => 95.0,
                10..=13 | 15..=18 => 95.0,
                _ => 10.0,
            };
            samples.push(sample(T0 + i * SAMPLE_EVERY_MS, c, 50.0, vec![]));
        }
        let eps = episodes(&stored(samples));
        assert_eq!(eps.len(), 1);
        assert_eq!(eps[0].from, T0 + 9 * SAMPLE_EVERY_MS);
        assert_eq!(eps[0].to, T0 + 18 * SAMPLE_EVERY_MS);
    }

    #[test]
    fn gaps_are_kept_honest() {
        let samples = vec![
            sample(T0 + 15_000, 5.0, 40.0, vec![]),
            sample(T0 + 30_000, 5.0, 40.0, vec![]),
            // Vigil closed for 10 minutes.
            sample(T0 + 630_000, 5.0, 40.0, vec![]),
        ];
        let g = gaps(&samples, T0, T0 + 645_000);
        assert_eq!(
            g,
            vec![Span {
                from: T0 + 30_000,
                to: T0 + 615_000
            }]
        );
        // And the chart shows nothing there.
        let tl = timeline(&stored(samples), T0, T0 + 645_000, 1000);
        assert_eq!(tl.step_ms, SAMPLE_EVERY_MS);
        assert!(tl.points.iter().filter(|p| p.cpu.is_some()).count() == 3);
    }

    #[test]
    fn long_ranges_are_downsampled() {
        let samples: Vec<Sample> = (1..=2880)
            .map(|i| sample(T0 + i * SAMPLE_EVERY_MS, (i % 100) as f32, 50.0, vec![]))
            .collect();
        let tl = timeline(&stored(samples), T0, T0 + 2880 * SAMPLE_EVERY_MS, 600);
        assert!(tl.points.len() <= 600);
        assert!(tl.points.iter().all(|p| p.cpu.is_some()));
        assert!(tl.gaps.is_empty());
    }

    #[test]
    fn recorder_writes_and_reads_back() {
        let dir = std::env::temp_dir().join(format!("vigil-history-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mut rec = Recorder::new(dir.clone());
        let s = sample(T0, 30.0, 50.0, vec![app("chrome", 3.0, 900)]);
        rec.write(&s, vec![("chrome".into(), "Google Chrome".into())])
            .unwrap();
        let s2 = sample(T0 + 15_000, 31.0, 50.0, vec![app("chrome", 2.0, 910)]);
        rec.write(&s2, vec![("chrome".into(), "Google Chrome".into())])
            .unwrap();
        let back = read(&dir, T0 - 1000, T0 + 20_000);
        assert_eq!(back.samples, vec![s, s2]);
        let text = fs::read_to_string(file_for(&dir, T0 / DAY_MS)).unwrap();
        assert_eq!(text.matches("names").count(), 1, "names written once");
        let m = moment(&back, T0 + 14_000).unwrap();
        assert_eq!(m.apps[0].name, "Google Chrome");
        let _ = fs::remove_dir_all(&dir);
    }
}
