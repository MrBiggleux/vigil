//! Turns the stream of reports into a short list of *events* worth telling
//! someone who stepped away: "Memory became critical", "Teams kept the
//! processor busy", "…back to normal", "C: is almost full".
//!
//! Rules against noise:
//! - a problem must last a little before it is announced (no flapping);
//! - the same problem is not announced again within a cool-down;
//! - a "resolved" event only follows a problem that was announced.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::model::{HealthStatus, Report, Severity};

/// How long a problem must persist before it becomes an event.
const PERSIST_MS: u64 = 10_000;
/// How long a problem must be gone before it is declared resolved.
const RESOLVE_MS: u64 = 30_000;
/// Minimum delay between two events for the same problem.
const COOLDOWN_MS: u64 = 15 * 60_000;
/// A memory leak lasts until the app restarts: say it once, not every 15 min.
const LEAK_COOLDOWN_MS: u64 = 12 * 3_600_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EventKind {
    /// A problem appeared (from an insight).
    Problem,
    /// A previously announced problem went away.
    Resolved,
    /// The overall verdict changed.
    Status,
    /// Something the user did (ended a task, cleaned files…).
    Action,
    /// An AI analysis finished.
    Ai,
    /// New software updates are available.
    Updates,
    /// The weekly report is ready.
    Report,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EventLevel {
    Info,
    Success,
    Warning,
    Critical,
}

impl From<Severity> for EventLevel {
    fn from(s: Severity) -> Self {
        match s {
            Severity::Info => EventLevel::Info,
            Severity::Warning => EventLevel::Warning,
            Severity::Critical => EventLevel::Critical,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub id: u64,
    pub at_ms: u64,
    pub kind: EventKind,
    pub level: EventLevel,
    pub title: String,
    pub body: String,
    /// The insight / app this event is about, for navigation.
    pub subject: Option<String>,
    pub read: bool,
}

#[derive(Default)]
struct Tracked {
    first_seen: u64,
    last_seen: u64,
    announced_at: Option<u64>,
    title: String,
    level: Option<Severity>,
}

#[derive(Default)]
pub struct Detector {
    tracked: HashMap<String, Tracked>,
    status: Option<HealthStatus>,
    pending_status: Option<(HealthStatus, u64)>,
    status_announced: Option<HealthStatus>,
}

impl Detector {
    pub fn new() -> Self {
        Self::default()
    }

    /// Problems followed right now (for the `VIGIL_PERF` log and the soak test).
    pub fn tracked(&self) -> usize {
        self.tracked.len()
    }

    /// Feeds one report; returns the events it triggers (ids left at 0).
    pub fn observe(&mut self, report: &Report) -> Vec<Event> {
        let now = report.snapshot.timestamp_ms;
        let mut out = Vec::new();

        // ---- problems (warning & critical insights) ----
        for insight in report
            .insights
            .iter()
            // Background work gets one event when its episode ends (see
            // `background::episode_event`), not one when it starts.
            .filter(|i| i.severity >= Severity::Warning && i.id != crate::background::INSIGHT_ID)
        {
            let t = self
                .tracked
                .entry(insight.id.clone())
                .or_insert_with(|| Tracked {
                    first_seen: now,
                    ..Default::default()
                });
            // Came back after a resolution: start counting afresh.
            if now.saturating_sub(t.last_seen) > RESOLVE_MS {
                t.first_seen = now;
            }
            t.last_seen = now;
            let escalated =
                t.announced_at.is_some() && t.level.is_some_and(|l| insight.severity > l);
            let cooldown = if insight.id.starts_with("app-leak:") {
                LEAK_COOLDOWN_MS
            } else {
                COOLDOWN_MS
            };
            let due = now.saturating_sub(t.first_seen) >= PERSIST_MS
                && t.announced_at
                    .is_none_or(|a| now.saturating_sub(a) >= cooldown);
            if due || escalated {
                t.announced_at = Some(now);
                t.level = Some(insight.severity);
                t.title = insight.title.clone();
                let mut body = insight.detail.clone();
                if let Some(s) = &insight.suggestion {
                    body.push_str("\n\n");
                    body.push_str(s);
                }
                out.push(Event {
                    id: 0,
                    at_ms: now,
                    kind: EventKind::Problem,
                    level: insight.severity.into(),
                    title: insight.title.clone(),
                    body,
                    // Leaks keep their insight id ("app-leak:<app>"): the weekly
                    // report counts them from the journal.
                    subject: if insight.id.starts_with("app-leak:") {
                        Some(insight.id.clone())
                    } else {
                        insight.app_key.clone().or_else(|| Some(insight.id.clone()))
                    },
                    read: false,
                });
            }
        }

        // ---- resolutions ----
        let present: std::collections::HashSet<&str> =
            report.insights.iter().map(|i| i.id.as_str()).collect();
        let mut resolved = Vec::new();
        for (id, t) in &self.tracked {
            if present.contains(id.as_str()) || now.saturating_sub(t.last_seen) < RESOLVE_MS {
                continue;
            }
            if t.announced_at.is_some() {
                out.push(Event {
                    id: 0,
                    at_ms: now,
                    kind: EventKind::Resolved,
                    level: EventLevel::Success,
                    title: crate::tr!(
                        format!("Resolved: {}", lower_first(&t.title)),
                        format!("Résolu\u{202f}: {}", lower_first(&t.title))
                    ),
                    body: crate::tr!("This is no longer happening.", "Ce n'est plus le cas.")
                        .into(),
                    subject: Some(id.clone()),
                    read: false,
                });
            }
            resolved.push(id.clone());
        }
        for id in resolved {
            self.tracked.remove(&id);
        }

        // ---- overall status (must hold for a moment) ----
        let status = report.health.status;
        if self.status != Some(status) {
            self.status = Some(status);
            self.pending_status = Some((status, now));
        }
        if let Some((pending, since)) = self.pending_status {
            if now.saturating_sub(since) >= PERSIST_MS {
                self.pending_status = None;
                let changed = self.status_announced.is_some_and(|prev| prev != pending);
                let first = self.status_announced.is_none();
                self.status_announced = Some(pending);
                // Only announce changes (not the first verdict at start-up),
                // and only a return to calm explicitly (problems speak for themselves).
                if changed && !first && pending == HealthStatus::Good {
                    out.push(Event {
                        id: 0,
                        at_ms: now,
                        kind: EventKind::Status,
                        level: EventLevel::Success,
                        title: crate::tr!(
                            "Your PC is back to normal",
                            "Votre PC est revenu à la normale"
                        )
                        .into(),
                        body: report.health.subline.clone(),
                        subject: None,
                        read: false,
                    });
                }
            }
        }
        out
    }
}

/// First words of the insight titles that are not proper nouns.
const SENTENCE_STARTS: &[&str] = &[
    "Memory", "Virtual", "The", "Your", "La", "Le", "Les", "Votre",
];

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        // Keep proper nouns ("Microsoft Teams…") capitalised; only lower the
        // first word of our own sentences (English or French).
        Some(f)
            if s.split_whitespace()
                .next()
                .is_some_and(|w| SENTENCE_STARTS.contains(&w)) =>
        {
            f.to_lowercase().chain(c).collect()
        }
        _ => s.to_owned(),
    }
}

/// The persisted, bounded history of events.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Journal {
    pub events: Vec<Event>,
    next_id: u64,
}

const MAX_EVENTS: usize = 500;

impl Journal {
    pub fn push(&mut self, mut event: Event) -> Event {
        self.next_id += 1;
        event.id = self.next_id;
        self.events.push(event.clone());
        if self.events.len() > MAX_EVENTS {
            let excess = self.events.len() - MAX_EVENTS;
            self.events.drain(..excess);
        }
        event
    }

    pub fn unread(&self) -> usize {
        self.events.iter().filter(|e| !e.read).count()
    }

    pub fn mark_all_read(&mut self) {
        for e in &mut self.events {
            e.read = true;
        }
    }

    pub fn clear(&mut self) {
        self.events.clear();
    }
}

/// Builds an "action" event (things the user did through Vigil).
pub fn action(
    at_ms: u64,
    level: EventLevel,
    title: impl Into<String>,
    body: impl Into<String>,
) -> Event {
    Event {
        id: 0,
        at_ms,
        kind: EventKind::Action,
        level,
        title: title.into(),
        body: body.into(),
        subject: None,
        read: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;

    fn report(at_ms: u64, insights: Vec<(&str, Severity)>, status: HealthStatus) -> Report {
        Report {
            snapshot: Snapshot {
                timestamp_ms: at_ms,
                uptime_secs: 0,
                machine: MachineInfo {
                    host_name: String::new(),
                    os_name: String::new(),
                    cpu_brand: String::new(),
                    logical_cores: 1,
                    physical_cores: None,
                },
                cpu: CpuStats {
                    usage: 0.0,
                    per_core: vec![],
                },
                memory: MemoryStats {
                    total: 1,
                    used: 0,
                    available: 1,
                    swap_total: 0,
                    swap_used: 0,
                    used_by_apps: 0,
                    commit: None,
                },
                network: NetworkStats::default(),
                apps: vec![],
            },
            insights: insights
                .into_iter()
                .map(|(id, severity)| Insight {
                    id: id.into(),
                    severity,
                    title: format!("Memory is tight ({id})"),
                    detail: "detail".into(),
                    suggestion: Some("close things".into()),
                    app_key: None,
                })
                .collect(),
            health: Health {
                status,
                headline: String::new(),
                subline: "All calm.".into(),
            },
            background: Default::default(),
        }
    }

    #[test]
    fn short_blips_are_ignored() {
        let mut d = Detector::new();
        assert!(d
            .observe(&report(
                0,
                vec![("mem", Severity::Warning)],
                HealthStatus::Busy
            ))
            .is_empty());
        assert!(d
            .observe(&report(3_000, vec![], HealthStatus::Good))
            .is_empty());
        assert!(
            d.observe(&report(60_000, vec![], HealthStatus::Good))
                .is_empty(),
            "never announced, so no resolution"
        );
    }

    #[test]
    fn lasting_problems_are_announced_once_then_resolved() {
        let mut d = Detector::new();
        let mut events = Vec::new();
        for t in (0..=20_000).step_by(1500) {
            events.extend(d.observe(&report(
                t,
                vec![("mem", Severity::Warning)],
                HealthStatus::Busy,
            )));
        }
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, EventKind::Problem);
        assert!(events[0].body.contains("close things"));

        // Escalation to critical is announced straight away.
        let e = d.observe(&report(
            21_000,
            vec![("mem", Severity::Critical)],
            HealthStatus::Strained,
        ));
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].level, EventLevel::Critical);

        // Gone for 30 s: resolved, and back to normal.
        let mut later = Vec::new();
        for t in (22_000..=70_000).step_by(1500) {
            later.extend(d.observe(&report(t, vec![], HealthStatus::Good)));
        }
        assert!(later
            .iter()
            .any(|e| e.kind == EventKind::Resolved && e.title.starts_with("Resolved: memory")));
        assert!(later.iter().any(|e| e.kind == EventKind::Status));
    }

    #[test]
    fn journal_is_bounded_and_counts_unread() {
        let mut j = Journal::default();
        for i in 0..(MAX_EVENTS + 10) {
            j.push(action(i as u64, EventLevel::Info, "x", ""));
        }
        assert_eq!(j.events.len(), MAX_EVENTS);
        assert_eq!(j.events.last().unwrap().id, (MAX_EVENTS + 10) as u64);
        assert_eq!(j.unread(), MAX_EVENTS);
        j.mark_all_read();
        assert_eq!(j.unread(), 0);
    }
}
