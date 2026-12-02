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
    /// The problem this event is about, the same each time it comes back
    /// ("memory", "disk-space:C:\\", "health:battery"): what lets someone make
    /// a recurring alert quiet. `None` for one-off events (actions, AI…).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic: Option<String>,
    /// Recorded quietly (see [`Quiet`]): no notification, at most once a day.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub quiet: bool,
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
                    topic: Some(insight.id.clone()),
                    quiet: false,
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
                    topic: Some(id.clone()),
                    quiet: false,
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
                        topic: None,
                        quiet: false,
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
        // Oldest first: an event about the past (a remote connection read from
        // a log) goes where it belongs.
        let at = self.events.partition_point(|e| e.at_ms <= event.at_ms);
        self.events.insert(at, event.clone());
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
        topic: None,
        quiet: false,
    }
}

// ---------- Quiet alerts ----------

/// A recurring alert someone chose to keep quiet: it still goes to Activity,
/// once a day, but never as a notification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuietTopic {
    pub topic: String,
    /// The alert's title when it was made quiet, for the list in Activity.
    pub label: String,
    pub since_ms: u64,
}

/// Quiet alerts, and what was recorded of them today.
///
/// A quiet alert is recorded at most once a day for each state it takes
/// (warning, critical, back to normal): the first time it shows up after
/// Vigil starts or a new day begins, then again only if it gets worse or goes
/// away. Saved to disk, so restarting Vigil doesn't repeat it the same day.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Quiet {
    pub topics: Vec<QuietTopic>,
    /// topic → the day ("2026-11-19", local) and the states recorded that day.
    seen: HashMap<String, (String, Vec<String>)>,
}

/// The state of an event, as far as quiet alerts go.
fn quiet_state(e: &Event) -> &'static str {
    match e.kind {
        EventKind::Resolved | EventKind::Status => "ok",
        _ => match e.level {
            EventLevel::Critical => "critical",
            EventLevel::Warning => "warning",
            _ => "info",
        },
    }
}

impl Quiet {
    pub fn is_quiet(&self, topic: &str) -> bool {
        self.topics.iter().any(|t| t.topic == topic)
    }

    /// Makes `topic` quiet (or not). `today` holds the events already in the
    /// journal for it today: they count as said, so the next check doesn't
    /// repeat what is on screen.
    pub fn set(
        &mut self,
        topic: &str,
        label: &str,
        on: bool,
        now_ms: u64,
        day: &str,
        today: &[&Event],
    ) {
        self.topics.retain(|t| t.topic != topic);
        self.seen.remove(topic);
        if !on {
            return;
        }
        self.topics.push(QuietTopic {
            topic: topic.to_owned(),
            label: label.to_owned(),
            since_ms: now_ms,
        });
        for e in today {
            self.mark(topic, quiet_state(e), day);
        }
    }

    fn mark(&mut self, topic: &str, state: &str, day: &str) -> bool {
        let entry = self
            .seen
            .entry(topic.to_owned())
            .or_insert_with(|| (day.to_owned(), Vec::new()));
        if entry.0 != day {
            *entry = (day.to_owned(), Vec::new());
        }
        if entry.1.iter().any(|s| s == state) {
            return false;
        }
        entry.1.push(state.to_owned());
        true
    }

    /// Filters an event about to be recorded. Not quiet: returned as is.
    /// Quiet: `None` if this state was already recorded today, otherwise the
    /// event marked `quiet` (recorded, but not notified).
    pub fn admit(&mut self, mut event: Event, day: &str) -> Option<Event> {
        let Some(topic) = event.topic.clone() else {
            return Some(event);
        };
        if !self.is_quiet(&topic) {
            return Some(event);
        }
        if !self.mark(&topic, quiet_state(&event), day) {
            return None;
        }
        event.quiet = true;
        Some(event)
    }

    /// Forgets the days gone by (keeps the file small).
    pub fn prune(&mut self, day: &str) {
        self.seen.retain(|_, (d, _)| d == day);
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
    fn disk_event(level: EventLevel) -> Event {
        Event {
            topic: Some("disk-space:C:".into()),
            ..action(0, level, "Drive C: is almost full", "")
        }
    }

    #[test]
    fn quiet_alerts_once_a_day_per_state() {
        let mut q = Quiet::default();
        // Not quiet: everything goes through, unchanged.
        let e = q
            .admit(disk_event(EventLevel::Warning), "2026-11-19")
            .unwrap();
        assert!(!e.quiet);

        q.set(
            "disk-space:C:",
            "Drive C: is almost full",
            true,
            0,
            "2026-11-19",
            &[],
        );
        let first = q.admit(disk_event(EventLevel::Warning), "2026-11-19");
        assert!(first.is_some_and(|e| e.quiet));
        // Same state, same day: not again.
        assert!(q
            .admit(disk_event(EventLevel::Warning), "2026-11-19")
            .is_none());
        // Worse: said once.
        assert!(q
            .admit(disk_event(EventLevel::Critical), "2026-11-19")
            .is_some());
        assert!(q
            .admit(disk_event(EventLevel::Critical), "2026-11-19")
            .is_none());
        // A new day: once more.
        assert!(q
            .admit(disk_event(EventLevel::Critical), "2026-11-20")
            .is_some());
        // Events without a topic are never held back.
        assert!(q
            .admit(action(0, EventLevel::Warning, "x", ""), "2026-11-20")
            .is_some_and(|e| !e.quiet));
    }

    #[test]
    fn quieting_counts_what_is_already_on_screen() {
        let mut q = Quiet::default();
        let shown = disk_event(EventLevel::Warning);
        q.set("disk-space:C:", "", true, 0, "2026-11-19", &[&shown]);
        assert!(q
            .admit(disk_event(EventLevel::Warning), "2026-11-19")
            .is_none());
        // Back to normal is news.
        let mut ok = disk_event(EventLevel::Success);
        ok.kind = EventKind::Resolved;
        assert!(q.admit(ok, "2026-11-19").is_some());
        // Notify again: no longer filtered.
        q.set("disk-space:C:", "", false, 0, "2026-11-19", &[]);
        assert!(q
            .admit(disk_event(EventLevel::Warning), "2026-11-19")
            .is_some_and(|e| !e.quiet));
        // Serialised and back (the file in the data folder).
        q.set("disk-space:C:", "Drive C:", true, 5, "2026-11-19", &[]);
        let back: Quiet = serde_json::from_str(&serde_json::to_string(&q).unwrap()).unwrap();
        assert!(back.is_quiet("disk-space:C:"));
    }

    #[test]
    fn detector_events_carry_the_insight_as_topic() {
        let mut d = Detector::new();
        let mut events = Vec::new();
        for t in (0..=12_000).step_by(1500) {
            events.extend(d.observe(&report(
                t,
                vec![("mem", Severity::Warning)],
                HealthStatus::Busy,
            )));
        }
        assert_eq!(events[0].topic.as_deref(), Some("mem"));
    }
}
