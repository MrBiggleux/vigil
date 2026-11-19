//! The weekly report ("Bilan de la semaine"): what a week looked like, from the
//! timeline samples, the Activity journal, the health checks and the pending
//! updates, with a verdict and a few things worth doing.
//!
//! [`build`] keeps only data (numbers, names, kinds of advice), so a stored
//! report can be read again in another language: [`describe`] writes the
//! sentences when the report is read.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use crate::health::{HealthReport, Status};
use crate::history::{self, Episode, Stored, Strain, SAMPLE_EVERY_MS};
use crate::journal::{Event, EventKind};
use crate::{format, tr};

pub const DAY_MS: u64 = 86_400_000;
pub const WEEK_MS: u64 = 7 * DAY_MS;
const MB: u64 = 1024 * 1024;
const KB: u64 = 1024;

/// Less measured time than this: the figures say little.
const THIN_MS: u64 = 12 * 3_600_000;
/// Apps listed per ranking.
const TOP_APPS: usize = 5;
const MAX_ADVICE: usize = 5;

// ---------------------------------------------------------------- data

/// The headline numbers, also kept to compare with the next week.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WeekStats {
    /// Time Vigil measured (it only measures while it runs).
    pub measured_ms: u64,
    pub slowdowns: u32,
    pub slowdown_ms: u64,
    pub avg_cpu: Option<f32>,
    pub avg_memory: Option<f32>,
    /// Problems announced in Activity.
    pub problems: u32,
    pub leaks: u32,
    pub updates: u32,
    pub important_updates: u32,
    /// Network data received + sent over the week, bytes.
    pub network: u64,
    /// Episodes of background work forced on the PC (see `background`), and
    /// their total duration.
    pub background_episodes: u32,
    pub background_ms: u64,
}

/// One background activity over the week.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundWeek {
    /// `background::Activity` key ("configManager").
    pub activity: String,
    pub episodes: u32,
    pub ms: u64,
    /// Written by `describe`, in the current language.
    #[serde(default)]
    pub name: String,
}

/// One day of the week (local day).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Day {
    pub start: u64,
    pub measured_ms: u64,
    pub slowdown_ms: u64,
    pub slowdowns: u32,
    pub avg_cpu: Option<f32>,
    pub avg_memory: Option<f32>,
}

/// An app over the week.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppWeek {
    pub key: String,
    pub name: String,
    /// Average share of the processor over the measured time, %.
    pub cpu: f32,
    /// Average memory while it was among the apps that mattered, bytes.
    pub memory: u64,
    /// Network data over the week, bytes.
    pub network: u64,
    /// Hours it was seen.
    pub hours: f32,
}

/// An app found among the culprits of slowdowns.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Culprit {
    pub key: String,
    pub name: String,
    pub slowdowns: u32,
    /// Time of the slowdowns it took part in.
    pub slowdown_ms: u64,
}

/// The worst slowdown (the longest).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Worst {
    pub from: u64,
    pub to: u64,
    pub strain: Strain,
    pub peak: f32,
    pub culprits: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LeakSeen {
    pub key: String,
    pub name: String,
    pub at_ms: u64,
}

/// A health check that was not fine when the report was made. Its texts stay
/// in the language of that moment (they come from the health check).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthPoint {
    pub id: String,
    pub status: Status,
    pub title: String,
    pub summary: String,
    pub anticipate: bool,
}

/// An update waiting to be installed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingUpdate {
    pub name: String,
    pub from: Option<String>,
    pub to: Option<String>,
    /// Browsers, runtimes, tools that face the Internet: security matters.
    pub important: bool,
}

/// The system drive's free space now, and how it moved during the week.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveWeek {
    pub mount: String,
    pub free: u64,
    pub total: u64,
    /// Free space now minus a week ago (negative: the disk filled up).
    pub change: Option<i64>,
}

/// Something worth doing, as data: [`describe`] words it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Advice {
    #[serde(rename_all = "camelCase")]
    HealthProblem {
        title: String,
        summary: String,
    },
    #[serde(rename_all = "camelCase")]
    Culprit {
        name: String,
        slowdowns: u32,
        of: u32,
    },
    #[serde(rename_all = "camelCase")]
    Leak {
        name: String,
    },
    #[serde(rename_all = "camelCase")]
    MemoryBound {
        slowdowns: u32,
    },
    #[serde(rename_all = "camelCase")]
    CpuBound {
        slowdowns: u32,
    },
    #[serde(rename_all = "camelCase")]
    Updates {
        count: u32,
        important: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    Disk {
        mount: String,
        free: u64,
        total: u64,
    },
    #[serde(rename_all = "camelCase")]
    Restart {
        summary: String,
    },
    #[serde(rename_all = "camelCase")]
    Anticipate {
        title: String,
        summary: String,
    },
    #[serde(rename_all = "camelCase")]
    Background {
        activity: String,
        episodes: u32,
        ms: u64,
    },
    MeasureMore,
}

impl Advice {
    /// The view that helps (an id of the sidebar).
    pub fn target(&self) -> &'static str {
        match self {
            Advice::HealthProblem { .. } | Advice::Restart { .. } | Advice::Anticipate { .. } => {
                "system"
            }
            Advice::Culprit { .. } | Advice::Background { .. } => "timeline",
            Advice::Leak { .. } | Advice::CpuBound { .. } => "apps",
            Advice::MemoryBound { .. } => "memory",
            Advice::Updates { .. } => "updates",
            Advice::Disk { .. } => "storage",
            Advice::MeasureMore => "overview",
        }
    }
}

/// An advice in words, for the UI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Recommendation {
    pub title: String,
    pub detail: String,
    pub target: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WeeklyReport {
    /// The local date the week ends (exclusive), "2026-11-09".
    pub id: String,
    pub from: u64,
    pub to: u64,
    pub generated_at_ms: u64,
    /// Made on request ("Faire le bilan maintenant"), over the last 7 days.
    #[serde(default)]
    pub manual: bool,
    pub verdict: Status,
    pub stats: WeekStats,
    pub previous: Option<WeekStats>,
    pub days: Vec<Day>,
    pub worst: Option<Worst>,
    pub culprits: Vec<Culprit>,
    pub top_cpu: Vec<AppWeek>,
    pub top_memory: Vec<AppWeek>,
    pub top_network: Vec<AppWeek>,
    pub leaks: Vec<LeakSeen>,
    /// Background work forced on the PC, busiest activity first.
    #[serde(default)]
    pub background: Vec<BackgroundWeek>,
    pub health: Vec<HealthPoint>,
    pub updates: Vec<PendingUpdate>,
    pub drive: Option<DriveWeek>,
    pub advice: Vec<Advice>,
    // Written by `describe`, in the current language.
    #[serde(default)]
    pub thin: bool,
    #[serde(default)]
    pub headline: String,
    #[serde(default)]
    pub subline: String,
    #[serde(default)]
    pub comparison: Option<String>,
    /// "Background work forced on the PC slowed it down 4 times…".
    #[serde(default)]
    pub background_text: Option<String>,
    #[serde(default)]
    pub recommendations: Vec<Recommendation>,
}

/// What the report is made from.
pub struct Input<'a> {
    pub id: String,
    pub from: u64,
    pub to: u64,
    pub now_ms: u64,
    pub manual: bool,
    pub stored: &'a Stored,
    pub events: &'a [Event],
    pub health: Option<&'a HealthReport>,
    pub updates: Vec<PendingUpdate>,
    pub drive: Option<DriveWeek>,
    /// The previous report's numbers, to compare.
    pub previous: Option<WeekStats>,
}

// ---------------------------------------------------------------- building

/// Names that suggest an update closes security holes: browsers, runtimes,
/// apps that open files or talk to the Internet.
const IMPORTANT: &[&str] = &[
    "chrome",
    "firefox",
    "edge",
    "brave",
    "opera",
    "vivaldi",
    "java",
    "jre",
    "jdk",
    ".net",
    "dotnet",
    "node",
    "python",
    "git",
    "zoom",
    "teams",
    "slack",
    "acrobat",
    "reader",
    "7-zip",
    "7zip",
    "vlc",
    "putty",
    "openssl",
    "vpn",
    "office",
    "outlook",
    "thunderbird",
    "winrar",
    "notepad++",
    "openvpn",
    "wireshark",
    "powershell",
    "docker",
    "virtualbox",
    "vmware",
    "webex",
    "anydesk",
    "teamviewer",
    "keepass",
    "bitwarden",
];

pub fn is_important(name: &str) -> bool {
    let n = name.to_lowercase();
    IMPORTANT.iter().any(|k| n.contains(k))
}

fn mean(values: impl Iterator<Item = f32>) -> Option<f32> {
    let (sum, n) = values.fold((0.0f64, 0u32), |(s, n), v| (s + v as f64, n + 1));
    (n > 0).then(|| (sum / n as f64) as f32)
}

fn overlap(a: (u64, u64), b: (u64, u64)) -> u64 {
    a.1.min(b.1).saturating_sub(a.0.max(b.0))
}

pub fn build(input: Input<'_>) -> WeeklyReport {
    let samples: Vec<&history::Sample> = input
        .stored
        .samples
        .iter()
        .filter(|s| s.t > input.from && s.t <= input.to)
        .collect();
    let episodes: Vec<Episode> = history::episodes(input.stored)
        .into_iter()
        .filter(|e| e.to > input.from && e.from < input.to)
        .collect();

    // Per day (local days: `from` is a local midnight).
    let days: Vec<Day> = (0..((input.to.saturating_sub(input.from)).div_ceil(DAY_MS)).min(7))
        .map(|i| {
            let start = input.from + i * DAY_MS;
            let end = (start + DAY_MS).min(input.to);
            let in_day: Vec<&&history::Sample> = samples
                .iter()
                .filter(|s| s.t > start && s.t <= end)
                .collect();
            let eps: Vec<&Episode> = episodes
                .iter()
                .filter(|e| overlap((e.from, e.to), (start, end)) > 0)
                .collect();
            Day {
                start,
                measured_ms: in_day.len() as u64 * SAMPLE_EVERY_MS,
                slowdown_ms: eps
                    .iter()
                    .map(|e| overlap((e.from, e.to), (start, end)))
                    .sum(),
                slowdowns: eps.iter().filter(|e| e.from >= start).count() as u32,
                avg_cpu: mean(in_day.iter().map(|s| s.c)),
                avg_memory: mean(in_day.iter().map(|s| s.m)),
            }
        })
        .collect();

    // Apps over the week.
    #[derive(Default)]
    struct Acc {
        cpu: f64,
        memory: f64,
        seen: u64,
        net: f64,
    }
    let mut apps: HashMap<&str, Acc> = HashMap::new();
    for s in &samples {
        for a in &s.a {
            let acc = apps.entry(a.0.as_str()).or_default();
            acc.cpu += a.1 as f64;
            acc.memory += (a.2 * MB) as f64;
            acc.net += (a.4 * KB) as f64 * (SAMPLE_EVERY_MS as f64 / 1000.0);
            acc.seen += 1;
        }
    }
    let n = samples.len().max(1) as f64;
    let mut weeks: Vec<AppWeek> = apps
        .iter()
        .map(|(key, a)| AppWeek {
            key: (*key).to_owned(),
            name: input.stored.name(key),
            cpu: (a.cpu / n) as f32,
            memory: (a.memory / a.seen.max(1) as f64) as u64,
            network: a.net as u64,
            hours: (a.seen * SAMPLE_EVERY_MS) as f32 / 3_600_000.0,
        })
        .collect();
    let top = |weeks: &mut Vec<AppWeek>, key: fn(&AppWeek) -> f64, min: f64| -> Vec<AppWeek> {
        weeks.sort_by(|a, b| key(b).total_cmp(&key(a)).then_with(|| a.name.cmp(&b.name)));
        weeks
            .iter()
            .filter(|a| key(a) > min)
            .take(TOP_APPS)
            .cloned()
            .collect()
    };
    let top_cpu = top(&mut weeks, |a| a.cpu as f64, 0.1);
    // Memory: apps seen at least an hour, so a short peak doesn't lead.
    let mut long: Vec<AppWeek> = weeks.iter().filter(|a| a.hours >= 1.0).cloned().collect();
    let top_memory = top(&mut long, |a| a.memory as f64, 0.0);
    let top_network = top(&mut weeks, |a| a.network as f64, (10 * MB) as f64);

    // Culprits: how often each app was among a slowdown's culprits.
    let mut blamed: BTreeMap<String, Culprit> = BTreeMap::new();
    for e in &episodes {
        for c in &e.culprits {
            let entry = blamed.entry(c.key.clone()).or_insert_with(|| Culprit {
                key: c.key.clone(),
                name: c.name.clone(),
                slowdowns: 0,
                slowdown_ms: 0,
            });
            entry.slowdowns += 1;
            entry.slowdown_ms += e.to.saturating_sub(e.from);
        }
    }
    let mut culprits: Vec<Culprit> = blamed.into_values().collect();
    culprits.sort_by(|a, b| {
        b.slowdowns
            .cmp(&a.slowdowns)
            .then(b.slowdown_ms.cmp(&a.slowdown_ms))
            .then_with(|| a.name.cmp(&b.name))
    });
    culprits.truncate(TOP_APPS);

    let worst = episodes
        .iter()
        .max_by_key(|e| e.to.saturating_sub(e.from))
        .map(|e| {
            let strain = e.strains.first().copied().unwrap_or(Strain::Cpu);
            Worst {
                from: e.from,
                to: e.to,
                strain,
                peak: match strain {
                    Strain::Cpu => e.peak_cpu,
                    Strain::Memory => e.peak_memory,
                    Strain::Commit => e.peak_commit.unwrap_or(e.peak_memory),
                },
                culprits: e.culprits.iter().take(3).map(|c| c.name.clone()).collect(),
            }
        });

    // The journal: problems and memory leaks announced during the week.
    let week_events: Vec<&Event> = input
        .events
        .iter()
        .filter(|e| e.at_ms > input.from && e.at_ms <= input.to)
        .collect();
    let mut leaks: Vec<LeakSeen> = Vec::new();
    for e in &week_events {
        if let Some(key) = e
            .subject
            .as_deref()
            .and_then(|s| s.strip_prefix("app-leak:"))
        {
            if !leaks.iter().any(|l| l.key == key) {
                leaks.push(LeakSeen {
                    key: key.to_owned(),
                    name: input.stored.name(key),
                    at_ms: e.at_ms,
                });
            }
        }
    }
    let problems = week_events
        .iter()
        .filter(|e| e.kind == EventKind::Problem)
        .count() as u32;

    // Background work: one event per episode (and per long Group Policy run).
    let mut background: Vec<BackgroundWeek> = Vec::new();
    for (activity, ms) in week_events
        .iter()
        .filter_map(|e| e.subject.as_deref())
        .filter_map(crate::background::parse_subject)
    {
        let key = activity.key();
        match background.iter_mut().find(|b| b.activity == key) {
            Some(b) => {
                b.episodes += 1;
                b.ms += ms;
            }
            None => background.push(BackgroundWeek {
                activity: key.to_owned(),
                episodes: 1,
                ms,
                name: String::new(),
            }),
        }
    }
    background.sort_by_key(|b| std::cmp::Reverse(b.ms));

    let health: Vec<HealthPoint> = input
        .health
        .map(|h| {
            let mut points: Vec<HealthPoint> = h
                .checks
                .iter()
                .filter(|c| c.status != Status::Good)
                .map(|c| HealthPoint {
                    id: c.id.clone(),
                    status: c.status,
                    title: c.title.clone(),
                    summary: c.summary.clone(),
                    anticipate: c.anticipate,
                })
                .collect();
            points.sort_by_key(|p| std::cmp::Reverse(p.status));
            points
        })
        .unwrap_or_default();

    let mut updates = input.updates;
    updates.sort_by(|a, b| {
        b.important
            .cmp(&a.important)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    let important_updates = updates.iter().filter(|u| u.important).count() as u32;

    let stats = WeekStats {
        measured_ms: samples.len() as u64 * SAMPLE_EVERY_MS,
        slowdowns: episodes.len() as u32,
        slowdown_ms: episodes
            .iter()
            .map(|e| overlap((e.from, e.to), (input.from, input.to)))
            .sum(),
        avg_cpu: mean(samples.iter().map(|s| s.c)),
        avg_memory: mean(samples.iter().map(|s| s.m)),
        problems,
        leaks: leaks.len() as u32,
        updates: updates.len() as u32,
        important_updates,
        network: samples
            .iter()
            .map(|s| (s.r + s.s) * KB * SAMPLE_EVERY_MS / 1000)
            .sum(),
        background_episodes: background.iter().map(|b| b.episodes).sum(),
        background_ms: background.iter().map(|b| b.ms).sum(),
    };

    let mut advice = advise(
        &stats,
        &episodes,
        &culprits,
        &leaks,
        &health,
        &updates,
        input.drive.as_ref(),
    );
    // Forced background work comes right after health problems and culprits.
    if let Some(b) = background
        .first()
        .filter(|_| background_significant(&stats))
    {
        let at = advice
            .iter()
            .position(|a| !matches!(a, Advice::HealthProblem { .. } | Advice::Culprit { .. }))
            .unwrap_or(advice.len());
        advice.insert(
            at,
            Advice::Background {
                activity: b.activity.clone(),
                episodes: stats.background_episodes,
                ms: stats.background_ms,
            },
        );
        advice.truncate(MAX_ADVICE);
    }
    let verdict = verdict_of(&stats, &health, input.drive.as_ref());

    let mut report = WeeklyReport {
        id: input.id,
        from: input.from,
        to: input.to,
        generated_at_ms: input.now_ms,
        manual: input.manual,
        verdict,
        stats,
        previous: input.previous,
        days,
        worst,
        culprits,
        top_cpu,
        top_memory,
        top_network,
        leaks,
        background,
        health,
        updates,
        drive: input.drive,
        advice,
        thin: false,
        headline: String::new(),
        subline: String::new(),
        comparison: None,
        background_text: None,
        recommendations: Vec::new(),
    };
    describe(&mut report);
    report
}

fn drive_low(d: &DriveWeek) -> bool {
    d.total > 0 && (d.free as f64 / d.total as f64) < 0.15
}

fn verdict_of(stats: &WeekStats, health: &[HealthPoint], drive: Option<&DriveWeek>) -> Status {
    let hours = |ms: u64| ms as f64 / 3_600_000.0;
    if health.iter().any(|h| h.status == Status::Problem)
        || hours(stats.slowdown_ms) >= 2.0
        || stats.leaks >= 2
        || drive.is_some_and(|d| d.total > 0 && (d.free as f64 / d.total as f64) < 0.05)
    {
        Status::Problem
    } else if stats.slowdowns >= 3
        || stats.leaks > 0
        || background_significant(stats)
        || stats.important_updates > 0
        || health
            .iter()
            .any(|h| h.status == Status::Watch && !h.anticipate)
        || drive.is_some_and(drive_low)
    {
        Status::Watch
    } else {
        Status::Good
    }
}

/// Background work worth telling IT about: several episodes, or a long total.
fn background_significant(stats: &WeekStats) -> bool {
    stats.background_episodes >= BACKGROUND_EPISODES || stats.background_ms >= BACKGROUND_MS
}
const BACKGROUND_EPISODES: u32 = 3;
const BACKGROUND_MS: u64 = 20 * 60_000;

fn advise(
    stats: &WeekStats,
    episodes: &[Episode],
    culprits: &[Culprit],
    leaks: &[LeakSeen],
    health: &[HealthPoint],
    updates: &[PendingUpdate],
    drive: Option<&DriveWeek>,
) -> Vec<Advice> {
    let mut out = Vec::new();
    for h in health
        .iter()
        .filter(|h| h.status == Status::Problem)
        .take(2)
    {
        out.push(Advice::HealthProblem {
            title: h.title.clone(),
            summary: h.summary.clone(),
        });
    }
    if let Some(c) = culprits.first().filter(|c| c.slowdowns >= 2) {
        out.push(Advice::Culprit {
            name: c.name.clone(),
            slowdowns: c.slowdowns,
            of: stats.slowdowns,
        });
    }
    if let Some(l) = leaks.first() {
        out.push(Advice::Leak {
            name: l.name.clone(),
        });
    }
    if stats.slowdowns >= 3 {
        let by = |s: Strain| {
            episodes
                .iter()
                .filter(|e| e.strains.first() == Some(&s))
                .count() as u32
        };
        let memory = by(Strain::Memory) + by(Strain::Commit);
        let cpu = by(Strain::Cpu);
        if memory as f64 >= 0.6 * stats.slowdowns as f64 {
            out.push(Advice::MemoryBound { slowdowns: memory });
        } else if cpu as f64 >= 0.6 * stats.slowdowns as f64 {
            out.push(Advice::CpuBound { slowdowns: cpu });
        }
    }
    let important: Vec<String> = updates
        .iter()
        .filter(|u| u.important)
        .map(|u| u.name.clone())
        .collect();
    if !important.is_empty() || updates.len() >= 5 {
        out.push(Advice::Updates {
            count: updates.len() as u32,
            important: important.into_iter().take(3).collect(),
        });
    }
    if let Some(d) = drive.filter(|d| drive_low(d)) {
        out.push(Advice::Disk {
            mount: d.mount.clone(),
            free: d.free,
            total: d.total,
        });
    }
    if let Some(h) = health.iter().find(|h| h.id == "restart") {
        out.push(Advice::Restart {
            summary: h.summary.clone(),
        });
    }
    if let Some(h) = health
        .iter()
        .find(|h| h.anticipate && h.status != Status::Problem)
    {
        out.push(Advice::Anticipate {
            title: h.title.clone(),
            summary: h.summary.clone(),
        });
    }
    if stats.measured_ms < THIN_MS {
        out.push(Advice::MeasureMore);
    }
    out.truncate(MAX_ADVICE);
    out
}

// ---------------------------------------------------------------- words

/// "1 slowdown", "3 slowdowns".
fn count(n: u32, one: &str, many: &str) -> String {
    format!("{n} {}", if n <= 1 { one } else { many })
}

fn slowdowns_text(n: u32) -> String {
    tr!(
        count(n, "slowdown", "slowdowns"),
        count(n, "ralentissement", "ralentissements")
    )
}

fn hours_text(ms: u64) -> String {
    let h = ms as f64 / 3_600_000.0;
    if h < 1.0 {
        history::duration_text(ms)
    } else {
        format!("{}\u{a0}h", h.round() as u64)
    }
}

/// Writes the headline, the comparison and the recommendations in the
/// current language (called when a report is built and each time it is read).
pub fn describe(r: &mut WeeklyReport) {
    let s = &r.stats;
    r.thin = s.measured_ms < THIN_MS;

    r.headline = if s.measured_ms == 0 {
        tr!(
            "Vigil measured nothing this week",
            "Vigil n'a rien mesuré cette semaine"
        )
        .into()
    } else if r.thin {
        let h = hours_text(s.measured_ms);
        tr!(
            format!("Vigil only measured {h} this week"),
            format!("Vigil n'a mesuré que {h} cette semaine")
        )
    } else {
        match r.verdict {
            Status::Good => {
                tr!("A good week for your PC", "Une bonne semaine pour votre PC").into()
            }
            Status::Watch => tr!(
                "A fair week, with a few things to look at",
                "Une semaine correcte, avec quelques points à regarder"
            )
            .into(),
            Status::Problem => tr!(
                "A difficult week for your PC",
                "Une semaine difficile pour votre PC"
            )
            .into(),
        }
    };

    r.subline = if s.measured_ms == 0 {
        tr!(
            "Keep Vigil running in the tray to get a real report next week.",
            "Laissez Vigil tourner dans la zone de notification pour un vrai bilan la semaine prochaine."
        )
        .into()
    } else if s.slowdowns == 0 {
        let h = hours_text(s.measured_ms);
        tr!(
            format!("No slowdown in {h} of measurements."),
            format!("Aucun ralentissement en {h} de mesures.")
        )
    } else {
        let n = slowdowns_text(s.slowdowns);
        let total = history::duration_text(s.slowdown_ms);
        match r.culprits.first() {
            Some(c) => tr!(
                format!("{n} ({total} in all), mostly with {} involved.", c.name),
                format!("{n} ({total} au total), le plus souvent avec {}.", c.name)
            ),
            None => tr!(
                format!("{n} ({total} in all)."),
                format!("{n} ({total} au total).")
            ),
        }
    };

    r.comparison = r
        .previous
        .as_ref()
        .filter(|p| p.measured_ms >= THIN_MS && !r.thin)
        .map(|p| {
            let (now, before) = (s.slowdowns as i64, p.slowdowns as i64);
            let d = (now - before).unsigned_abs() as u32;
            match now.cmp(&before) {
                std::cmp::Ordering::Less => tr!(
                    format!("{} fewer than last week.", slowdowns_text(d)),
                    format!("{} de moins que la semaine dernière.", slowdowns_text(d))
                ),
                std::cmp::Ordering::Greater => tr!(
                    format!("{} more than last week.", slowdowns_text(d)),
                    format!("{} de plus que la semaine dernière.", slowdowns_text(d))
                ),
                std::cmp::Ordering::Equal if now == 0 => tr!(
                    "As calm as last week.",
                    "Aussi calme que la semaine dernière."
                )
                .into(),
                std::cmp::Ordering::Equal => tr!(
                    "As many slowdowns as last week.",
                    "Autant de ralentissements que la semaine dernière."
                )
                .into(),
            }
        });

    for b in &mut r.background {
        b.name = activity_name(&b.activity);
    }
    r.background_text = r.background.first().map(|b| {
        let n = s.background_episodes;
        let total = history::duration_text(s.background_ms);
        tr!(
            format!(
                "Background work forced on the PC slowed it down {} ({total} in all), mostly {}.",
                count(n, "time", "times"),
                b.name
            ),
            format!(
                "L'arrière-plan imposé a ralenti le PC {} ({total} au total), surtout {}.",
                count(n, "fois", "fois"),
                b.name
            )
        )
    });

    r.recommendations = r.advice.iter().map(recommend).collect();
}

fn activity_name(key: &str) -> String {
    crate::background::Activity::from_key(key)
        .map(|a| a.name().to_owned())
        .unwrap_or_else(|| key.to_owned())
}

fn recommend(a: &Advice) -> Recommendation {
    let (title, detail): (String, String) = match a {
        Advice::HealthProblem { title, summary } => (
            tr!(format!("Fix: {title}"), format!("À régler\u{202f}: {title}")),
            summary.clone(),
        ),
        Advice::Culprit { name, slowdowns, of } => (
            tr!(
                format!("Keep an eye on {name}"),
                format!("Surveillez {name}")
            ),
            tr!(
                format!(
                    "It was involved in {} of the week's {of}. Close it when you don't need it, or look at the Timeline to see when it happens.",
                    count(*slowdowns, "slowdown", "slowdowns")
                ),
                format!(
                    "Il était en cause dans {} sur {of} cette semaine. Fermez-le quand vous n'en avez pas besoin, ou regardez dans la Chronologie à quels moments.",
                    count(*slowdowns, "ralentissement", "ralentissements")
                )
            ),
        ),
        Advice::Background { activity, episodes, ms } => {
            let name = activity_name(activity);
            let total = history::duration_text(*ms);
            (
                tr!(
                    "Tell IT about the forced background work",
                    "Signalez l'arrière-plan imposé au service informatique"
                )
                .into(),
                tr!(
                    format!(
                        "Work started by IT or Windows ran in the background {} this week ({total} in all), mostly {name}. Copy this report and send it to IT: they can move these tasks outside working hours.",
                        count(*episodes, "time", "times")
                    ),
                    format!(
                        "Des tâches lancées par le service informatique ou par Windows ont tourné en arrière-plan {} cette semaine ({total} au total), surtout {name}. Copiez ce bilan pour le service informatique\u{202f}: il peut les décaler en dehors des heures de travail.",
                        count(*episodes, "fois", "fois")
                    )
                ),
            )
        }
        Advice::Leak { name } => (
            tr!(format!("Restart {name} now and then"), format!("Redémarrez {name} de temps en temps")),
            tr!(
                "Its memory kept growing without coming back down. Closing and reopening it gives that memory back.",
                "Sa mémoire a grimpé sans redescendre. Le fermer puis le rouvrir rend cette mémoire."
            )
            .into(),
        ),
        Advice::MemoryBound { slowdowns } => (
            tr!("Memory is the bottleneck", "La mémoire est le goulot d'étranglement").into(),
            tr!(
                format!("{} came from memory running out. Close the heaviest apps when you don't use them; if it happens every week, more RAM would help.", count(*slowdowns, "slowdown", "slowdowns")),
                format!("{} venaient d'une mémoire saturée. Fermez les applications les plus lourdes quand vous ne vous en servez pas\u{202f}; si cela revient chaque semaine, plus de mémoire vive aiderait.", count(*slowdowns, "ralentissement", "ralentissements"))
            ),
        ),
        Advice::CpuBound { slowdowns } => (
            tr!("The processor is the bottleneck", "Le processeur est le goulot d'étranglement").into(),
            tr!(
                format!("{} came from a saturated processor. See in Apps which ones keep it busy.", count(*slowdowns, "slowdown", "slowdowns")),
                format!("{} venaient d'un processeur saturé. Voyez dans Applications lesquelles l'occupent.", count(*slowdowns, "ralentissement", "ralentissements"))
            ),
        ),
        Advice::Updates { count: n, important } => {
            let names = format::list(important);
            (
                tr!(
                    format!("Install {}", count(*n, "pending update", "pending updates")),
                    format!("Installez {}", count(*n, "mise à jour en attente", "mises à jour en attente"))
                ),
                if important.is_empty() {
                    tr!("Keeping apps up to date fixes bugs and security holes.", "Garder les applications à jour corrige bugs et failles de sécurité.").into()
                } else {
                    tr!(
                        format!("Start with {names}: they face the Internet or open files, so their fixes matter most."),
                        format!("Commencez par {names}\u{202f}: ils touchent à Internet ou ouvrent des fichiers, leurs correctifs comptent le plus.")
                    )
                },
            )
        }
        Advice::Disk { mount, free, total } => {
            let m = mount.trim_end_matches(['\\', '/']);
            let m = if m.is_empty() { mount.as_str() } else { m };
            let pct = if *total > 0 { *free as f64 * 100.0 / *total as f64 } else { 0.0 };
            (
                tr!(format!("Make room on {m}"), format!("Faites de la place sur {m}")),
                tr!(
                    format!("Only {} free ({}). Clean up removes what can go safely.", format::bytes(*free), format::pct(pct)),
                    format!("Plus que {} de libre ({}). Le nettoyage retire ce qui peut partir sans risque.", format::bytes(*free), format::pct(pct))
                ),
            )
        }
        Advice::Restart { summary } => (
            tr!("Restart the PC", "Redémarrez le PC").into(),
            summary.clone(),
        ),
        Advice::Anticipate { title, summary } => (
            tr!(format!("To plan: {title}"), format!("À prévoir\u{202f}: {title}")),
            summary.clone(),
        ),
        Advice::MeasureMore => (
            tr!("Let Vigil measure the whole week", "Laissez Vigil mesurer toute la semaine").into(),
            tr!(
                "Vigil only measures while it runs. Turn on \"Start Vigil with Windows\" in Settings: it stays quietly in the tray.",
                "Vigil ne mesure que lorsqu'il tourne. Activez « Démarrer Vigil avec Windows » dans les réglages\u{202f}: il reste discrètement dans la zone de notification."
            )
            .into(),
        ),
    };
    Recommendation {
        title,
        detail,
        target: a.target().into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::health::{Area, Check};
    use crate::history::{AppEntry, Sample};
    use crate::journal::EventLevel;

    const H: u64 = 3_600_000;
    const T0: u64 = 1_700_000_000_000 - (1_700_000_000_000 % DAY_MS);

    fn sample(t: u64, cpu: f32, mem: f32, apps: Vec<AppEntry>) -> Sample {
        Sample {
            t,
            c: cpu,
            m: mem,
            mu: 8000,
            k: None,
            d: 0,
            r: 10,
            s: 2,
            a: apps,
            b: None,
        }
    }

    fn app(key: &str, cpu: f32, mb: u64) -> AppEntry {
        AppEntry(key.into(), cpu, mb, 0, 0)
    }

    /// `hours` of calm samples each day, plus `strained` minutes of high CPU
    /// on day 2 caused by "builder".
    fn stored(hours: u64, strained_min: u64) -> Stored {
        let mut st = Stored::default();
        st.names.insert("ms-teams".into(), "Microsoft Teams".into());
        st.names.insert("builder".into(), "Builder".into());
        for day in 0..7 {
            let start = T0 + day * DAY_MS + 9 * H;
            let n = hours * H / SAMPLE_EVERY_MS;
            for i in 0..n {
                let t = start + i * SAMPLE_EVERY_MS;
                let hot = day == 2 && i < strained_min * 4;
                st.samples.push(sample(
                    t,
                    if hot { 97.0 } else { 20.0 },
                    60.0,
                    vec![
                        app("ms-teams", 3.0, 1500),
                        app("builder", if hot { 80.0 } else { 0.5 }, 400),
                    ],
                ));
            }
        }
        st
    }

    fn input<'a>(
        st: &'a Stored,
        events: &'a [Event],
        health: Option<&'a HealthReport>,
    ) -> Input<'a> {
        Input {
            id: "w".into(),
            from: T0,
            to: T0 + WEEK_MS,
            now_ms: T0 + WEEK_MS + H,
            manual: false,
            stored: st,
            events,
            health,
            updates: vec![],
            drive: None,
            previous: None,
        }
    }

    #[test]
    fn calm_week_is_good() {
        let st = stored(8, 0);
        let r = build(input(&st, &[], None));
        assert_eq!(r.verdict, Status::Good);
        assert!(!r.thin);
        assert_eq!(r.stats.slowdowns, 0);
        assert_eq!(r.days.len(), 7);
        assert_eq!(r.stats.measured_ms, 7 * 8 * H);
        assert_eq!(r.top_cpu[0].key, "ms-teams");
        assert_eq!(r.top_memory[0].name, "Microsoft Teams");
        assert!(r.recommendations.is_empty());
    }

    #[test]
    fn slowdowns_name_their_culprit_and_compare() {
        let st = stored(8, 20);
        let mut i = input(&st, &[], None);
        i.previous = Some(WeekStats {
            measured_ms: 40 * H,
            slowdowns: 3,
            ..Default::default()
        });
        let r = build(i);
        assert_eq!(r.stats.slowdowns, 1);
        assert_eq!(r.days[2].slowdowns, 1);
        assert!(r.days[2].slowdown_ms >= 19 * 60_000);
        assert_eq!(r.culprits[0].key, "builder");
        assert_eq!(r.worst.as_ref().unwrap().strain, Strain::Cpu);
        assert!(r
            .comparison
            .as_deref()
            .unwrap()
            .contains("2 slowdowns fewer"));
    }

    #[test]
    fn thin_data_is_said_honestly() {
        let mut st = stored(0, 0);
        st.samples.push(sample(T0 + H, 10.0, 50.0, vec![]));
        let r = build(input(&st, &[], None));
        assert!(r.thin);
        assert!(r.headline.contains("only measured"));
        assert!(r.advice.contains(&Advice::MeasureMore));
    }

    #[test]
    fn background_work_is_summed_and_reported_to_it() {
        let st = stored(8, 0);
        let ev = |at: u64, subject: &str| Event {
            id: 0,
            at_ms: at,
            kind: EventKind::Problem,
            level: EventLevel::Warning,
            title: String::new(),
            body: String::new(),
            subject: Some(subject.into()),
            read: false,
            topic: None,
            quiet: false,
        };
        let events = [
            ev(T0 + H, "bg-episode:configManager:600000"),
            ev(T0 + 2 * H, "bg-episode:configManager:900000"),
            ev(T0 + 3 * H, "bg-episode:groupPolicy:200000"),
            ev(T0 + 4 * H, "bg-episode:windowsUpdate:300000"),
        ];
        let r = build(input(&st, &events, None));
        assert_eq!(r.stats.background_episodes, 4);
        assert_eq!(r.stats.background_ms, 2_000_000);
        assert_eq!(r.background[0].activity, "configManager");
        assert_eq!(r.background[0].episodes, 2);
        assert_eq!(r.background[0].name, "Configuration Manager");
        assert!(r
            .advice
            .iter()
            .any(|a| matches!(a, Advice::Background { episodes: 4, .. })));
        assert!(r
            .background_text
            .as_deref()
            .is_some_and(|t| t.contains("4 times") && t.contains("Configuration Manager")));
    }

    #[test]
    fn leaks_health_updates_and_disk_become_advice() {
        let st = stored(8, 0);
        let leak = Event {
            id: 1,
            at_ms: T0 + DAY_MS,
            kind: EventKind::Problem,
            level: EventLevel::Warning,
            title: "Teams leak".into(),
            body: String::new(),
            subject: Some("app-leak:ms-teams".into()),
            read: false,
            topic: None,
            quiet: false,
        };
        let health = HealthReport {
            verdict: Status::Problem,
            headline: String::new(),
            checks: vec![Check {
                id: "disk:0".into(),
                area: Area::Disk,
                status: Status::Problem,
                title: "SSD".into(),
                figure: None,
                gauge: None,
                summary: "Windows reports the disk as failing.".into(),
                advice: None,
                anticipate: false,
                group: None,
            }],
            checked_at_ms: 0,
            needs_admin: vec![],
        };
        let events = [leak];
        let mut i = input(&st, &events, Some(&health));
        i.updates = vec![
            PendingUpdate {
                name: "Google Chrome".into(),
                from: None,
                to: None,
                important: is_important("Google Chrome"),
            },
            PendingUpdate {
                name: "Some Tool".into(),
                from: None,
                to: None,
                important: false,
            },
        ];
        i.drive = Some(DriveWeek {
            mount: "C:\\".into(),
            free: 20 * 1024 * MB,
            total: 500 * 1024 * MB,
            change: Some(-5),
        });
        let r = build(i);
        assert_eq!(r.verdict, Status::Problem);
        assert_eq!(r.leaks[0].name, "Microsoft Teams");
        assert_eq!(r.stats.important_updates, 1);
        assert_eq!(r.updates[0].name, "Google Chrome");
        let kinds: Vec<&str> = r.advice.iter().map(Advice::target).collect();
        assert_eq!(kinds, ["system", "apps", "updates", "storage"]);
        assert!(r.recommendations[2].title.contains("2 pending updates"));
    }

    #[test]
    fn stored_report_reads_back_and_rewords() {
        let st = stored(8, 20);
        let r = build(input(&st, &[], None));
        let json = serde_json::to_string(&r).unwrap();
        let mut back: WeeklyReport = serde_json::from_str(&json).unwrap();
        back.headline.clear();
        describe(&mut back);
        assert_eq!(back.headline, r.headline);
        assert_eq!(back, r);
    }
}
