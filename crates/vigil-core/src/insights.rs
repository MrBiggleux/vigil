//! Turns raw numbers into plain-English observations.
//!
//! The engine keeps a short rolling history so it can tell a one-second spike
//! (normal) from an app that has been hogging the processor for a minute.

use std::collections::{HashMap, VecDeque};

use crate::format;
use crate::model::{percent, AppGroup, Health, HealthStatus, Insight, Severity, Snapshot};

const GB: u64 = 1024 * 1024 * 1024;
const MB: u64 = 1024 * 1024;

/// How far back "sustained" looks.
const WINDOW_MS: u64 = 60_000;
/// Minimum history before we judge sustained usage.
const MIN_HISTORY_MS: u64 = 10_000;

struct Tick {
    at_ms: u64,
    cpu: f32,
    app_cpu: HashMap<String, f32>,
}

#[derive(Default)]
pub struct InsightEngine {
    history: VecDeque<Tick>,
}

impl InsightEngine {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn analyze(&mut self, snap: &Snapshot) -> (Vec<Insight>, Health) {
        self.record(snap);

        let mut insights = Vec::new();
        self.memory_rules(snap, &mut insights);
        self.cpu_rules(snap, &mut insights);
        app_memory_rules(snap, &mut insights);
        app_activity_rules(snap, &mut insights);

        // Most severe first; stable sort keeps rule order within a severity.
        insights.sort_by_key(|i| std::cmp::Reverse(i.severity));
        let health = health(snap, &insights);
        (insights, health)
    }

    fn record(&mut self, snap: &Snapshot) {
        self.history.push_back(Tick {
            at_ms: snap.timestamp_ms,
            cpu: snap.cpu.usage,
            app_cpu: snap
                .apps
                .iter()
                .filter(|a| a.cpu > 0.0)
                .map(|a| (a.key.clone(), a.cpu))
                .collect(),
        });
        while let Some(front) = self.history.front() {
            if snap.timestamp_ms.saturating_sub(front.at_ms) > WINDOW_MS {
                self.history.pop_front();
            } else {
                break;
            }
        }
    }

    fn covered_ms(&self) -> u64 {
        match (self.history.front(), self.history.back()) {
            (Some(first), Some(last)) => last.at_ms.saturating_sub(first.at_ms),
            _ => 0,
        }
    }

    fn average_cpu(&self) -> f32 {
        let n = self.history.len().max(1) as f32;
        self.history.iter().map(|t| t.cpu).sum::<f32>() / n
    }

    fn average_app_cpu(&self, key: &str) -> f32 {
        let n = self.history.len().max(1) as f32;
        self.history
            .iter()
            .map(|t| t.app_cpu.get(key).copied().unwrap_or(0.0))
            .sum::<f32>()
            / n
    }

    fn memory_rules(&self, snap: &Snapshot, out: &mut Vec<Insight>) {
        let mem = &snap.memory;
        let used_pct = mem.used_percent();
        let top = top_by(&snap.apps, |a| a.memory, 2);

        if used_pct >= 80.0 {
            let critical = used_pct >= 90.0;
            out.push(Insight {
                id: "memory-pressure".into(),
                severity: if critical {
                    Severity::Critical
                } else {
                    Severity::Warning
                },
                title: if critical {
                    "Memory is almost full"
                } else {
                    "Memory is getting tight"
                }
                .into(),
                detail: format!(
                    "{} of your {} of memory is in use ({:.0}%). When memory runs out, Windows \
                     moves data to the disk, which is far slower — this is the most common \
                     reason a computer feels sluggish.",
                    format::bytes(mem.used),
                    format::bytes(mem.total),
                    used_pct
                ),
                suggestion: Some(format!(
                    "Close what you are not using. The biggest right now: {}.",
                    describe_list(&top, |a| format!(
                        "{} ({})",
                        a.display_name,
                        format::bytes(a.memory)
                    ))
                )),
                app_key: None,
            });
        }

        if let (Some(commit), Some(commit_pct)) = (&mem.commit, mem.commit_percent()) {
            if commit_pct >= 80.0 {
                let critical = commit_pct >= 90.0;
                out.push(Insight {
                    id: "commit-pressure".into(),
                    severity: if critical {
                        Severity::Critical
                    } else {
                        Severity::Warning
                    },
                    title: if critical {
                        "Virtual memory is nearly exhausted"
                    } else {
                        "Virtual memory is running low"
                    }
                    .into(),
                    detail: format!(
                        "Apps have reserved {} out of a maximum of {} (your RAM plus the page \
                         file on disk). If it reaches the limit, apps can crash or refuse to open.",
                        format::bytes(commit.total),
                        format::bytes(commit.limit)
                    ),
                    suggestion: Some(
                        "Close memory-hungry apps. If this happens often, let Windows manage the \
                         page file size automatically, or add more RAM."
                            .into(),
                    ),
                    app_key: None,
                });
            }
        } else if mem.swap_total > 0 && percent(mem.swap_used, mem.swap_total) >= 50.0 {
            out.push(Insight {
                id: "swap-pressure".into(),
                severity: Severity::Warning,
                title: "Your computer is relying on swap".into(),
                detail: format!(
                    "{} of memory has been pushed out to disk because RAM was short. Switching \
                     back to those apps will feel slow at first.",
                    format::bytes(mem.swap_used)
                ),
                suggestion: Some("Close a few heavy apps to give RAM some breathing room.".into()),
                app_key: None,
            });
        }
    }

    fn cpu_rules(&self, snap: &Snapshot, out: &mut Vec<Insight>) {
        if self.covered_ms() < MIN_HISTORY_MS {
            return;
        }
        let secs = self.covered_ms() / 1000;

        let avg = self.average_cpu();
        if avg >= 60.0 {
            let critical = avg >= 85.0;
            let mut hogs: Vec<(&AppGroup, f32)> = snap
                .apps
                .iter()
                .map(|a| (a, self.average_app_cpu(&a.key)))
                .collect();
            hogs.sort_by(|a, b| b.1.total_cmp(&a.1));
            hogs.truncate(2);
            out.push(Insight {
                id: "cpu-busy".into(),
                severity: if critical {
                    Severity::Critical
                } else {
                    Severity::Warning
                },
                title: if critical {
                    "The processor is maxed out"
                } else {
                    "The processor is busy"
                }
                .into(),
                detail: format!(
                    "Over the last {secs} seconds the processor averaged {avg:.0}% load. \
                     Everything has to queue for it, so clicks and typing can lag."
                ),
                suggestion: Some(format!(
                    "Most of the work comes from {}.",
                    describe_list(&hogs, |(a, c)| format!("{} ({c:.0}%)", a.display_name))
                )),
                app_key: None,
            });
        }

        let mut apps: Vec<(&AppGroup, f32)> = snap
            .apps
            .iter()
            .map(|a| (a, self.average_app_cpu(&a.key)))
            .collect();
        apps.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (app, app_avg) in apps.into_iter().take(3).take_while(|(_, avg)| *avg >= 20.0) {
            out.push(Insight {
                id: format!("app-cpu:{}", app.key),
                severity: if app_avg >= 40.0 {
                    Severity::Warning
                } else {
                    Severity::Info
                },
                title: format!("{} keeps the processor busy", app.display_name),
                detail: format!(
                    "It has used {app_avg:.0}% of the processor on average for the last {secs} \
                     seconds.{}",
                    app.description
                        .as_deref()
                        .map(|d| format!(" {d}"))
                        .unwrap_or_default()
                ),
                suggestion: Some(app.tip.clone().unwrap_or_else(|| {
                    "If you are not actively using it, closing it will free the processor.".into()
                })),
                app_key: Some(app.key.clone()),
            });
        }
    }
}

fn app_memory_rules(snap: &Snapshot, out: &mut Vec<Insight>) {
    let total = snap.memory.total;
    for app in snap.apps.iter().take(3) {
        let pct = percent(app.memory, total);
        if pct < 10.0 && app.memory < 2 * GB {
            continue;
        }
        out.push(Insight {
            id: format!("app-mem:{}", app.key),
            severity: if pct >= 25.0 {
                Severity::Warning
            } else {
                Severity::Info
            },
            title: format!(
                "{} holds {} of memory",
                app.display_name,
                format::bytes(app.memory)
            ),
            detail: format!(
                "That is {} of your RAM{}.{}",
                format::share(pct),
                if app.process_count > 1 {
                    format!(", spread over {}", format::processes(app.process_count))
                } else {
                    String::new()
                },
                app.description
                    .as_deref()
                    .map(|d| format!(" {d}"))
                    .unwrap_or_default()
            ),
            suggestion: app.tip.clone(),
            app_key: Some(app.key.clone()),
        });
    }
}

fn app_activity_rules(snap: &Snapshot, out: &mut Vec<Insight>) {
    for app in &snap.apps {
        let disk = app.disk_read + app.disk_write;
        if disk >= 50 * MB {
            out.push(Insight {
                id: format!("app-disk:{}", app.key),
                severity: Severity::Info,
                title: format!("{} is working the disk hard", app.display_name),
                detail: format!(
                    "It is reading {}/s and writing {}/s. Heavy disk activity slows down \
                     everything else that needs the disk, including opening apps.",
                    format::bytes(app.disk_read),
                    format::bytes(app.disk_write)
                ),
                suggestion: app.tip.clone(),
                app_key: Some(app.key.clone()),
            });
        }
        if app.process_count >= 25 {
            out.push(Insight {
                id: format!("app-procs:{}", app.key),
                severity: Severity::Info,
                title: format!("{} runs {} processes", app.display_name, app.process_count),
                detail: "Modern apps split themselves into many small processes (one per tab, \
                         extension or plugin) so that one crash does not take everything down. \
                         Each one has its own overhead, so they add up."
                    .into(),
                suggestion: app.tip.clone(),
                app_key: Some(app.key.clone()),
            });
        }
    }
}

fn health(snap: &Snapshot, insights: &[Insight]) -> Health {
    let worst = insights.iter().map(|i| i.severity).max();
    match worst {
        Some(Severity::Critical) => Health {
            status: HealthStatus::Strained,
            headline: "Your PC is struggling".into(),
            subline: first_title(insights, Severity::Critical),
        },
        Some(Severity::Warning) => Health {
            status: HealthStatus::Busy,
            headline: "Your PC is busy".into(),
            subline: first_title(insights, Severity::Warning),
        },
        _ => {
            let cpu = snap.cpu.usage;
            let effort = if cpu < 10.0 {
                "mostly resting"
            } else if cpu < 30.0 {
                "lightly loaded"
            } else {
                "doing a fair amount of work"
            };
            Health {
                status: HealthStatus::Good,
                headline: "Your PC is running smoothly".into(),
                subline: format!(
                    "{} of memory is free and the processor is {effort}.",
                    format::bytes(snap.memory.available)
                ),
            }
        }
    }
}

fn first_title(insights: &[Insight], severity: Severity) -> String {
    insights
        .iter()
        .find(|i| i.severity == severity)
        .map(|i| format!("{}.", i.title))
        .unwrap_or_default()
}

fn top_by(apps: &[AppGroup], key: impl Fn(&AppGroup) -> u64, n: usize) -> Vec<&AppGroup> {
    let mut sorted: Vec<&AppGroup> = apps.iter().collect();
    sorted.sort_by_key(|a| std::cmp::Reverse(key(a)));
    sorted.truncate(n);
    sorted
}

/// `["A", "B", "C"]` → `"A, B and C"`.
fn describe_list<T>(items: &[T], f: impl Fn(&T) -> String) -> String {
    let parts: Vec<String> = items.iter().map(f).collect();
    match parts.as_slice() {
        [] => "nothing in particular".into(),
        [one] => one.clone(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ProcessInfo;
    use crate::model::{CpuStats, MachineInfo, MemoryStats};
    use crate::sampler::group_by_app;

    fn process(pid: u32, name: &str, cpu: f32, memory: u64) -> ProcessInfo {
        ProcessInfo {
            pid,
            parent_pid: None,
            name: name.into(),
            exe: None,
            cpu,
            memory,
            virtual_memory: memory,
            working_set: memory,
            disk_read: 0,
            disk_write: 0,
            run_time_secs: 60,
            started_at: 0,
            command_line: String::new(),
            depth: 0,
        }
    }

    fn snapshot(at_ms: u64, cpu: f32, used: u64, procs: Vec<ProcessInfo>) -> Snapshot {
        let total = 16 * GB;
        Snapshot {
            timestamp_ms: at_ms,
            uptime_secs: 3600,
            machine: MachineInfo {
                host_name: "test".into(),
                os_name: "test".into(),
                cpu_brand: "test".into(),
                logical_cores: 8,
                physical_cores: Some(4),
            },
            cpu: CpuStats {
                usage: cpu,
                per_core: vec![cpu; 8],
            },
            memory: MemoryStats {
                total,
                used,
                available: total - used,
                swap_total: 0,
                swap_used: 0,
                used_by_apps: procs.iter().map(|p| p.memory).sum(),
                commit: None,
            },
            apps: group_by_app(procs, total),
        }
    }

    #[test]
    fn calm_machine_is_healthy() {
        let mut engine = InsightEngine::new();
        let snap = snapshot(0, 4.0, 6 * GB, vec![process(1, "code.exe", 1.0, GB / 2)]);
        let (insights, health) = engine.analyze(&snap);
        assert!(insights.is_empty(), "{insights:?}");
        assert_eq!(health.status, HealthStatus::Good);
        assert!(health.subline.contains("mostly resting"));
    }

    #[test]
    fn full_memory_is_critical_and_names_the_culprits() {
        let mut engine = InsightEngine::new();
        let snap = snapshot(
            0,
            10.0,
            15 * GB,
            vec![
                process(1, "ms-teams.exe", 1.0, 3 * GB),
                process(2, "chrome.exe", 1.0, 2 * GB),
            ],
        );
        let (insights, health) = engine.analyze(&snap);
        assert_eq!(health.status, HealthStatus::Strained);
        let mem = insights.iter().find(|i| i.id == "memory-pressure").unwrap();
        assert_eq!(mem.severity, Severity::Critical);
        let suggestion = mem.suggestion.as_deref().unwrap();
        assert!(
            suggestion.contains("Microsoft Teams (3.0 GB) and Google Chrome"),
            "{suggestion}"
        );
    }

    #[test]
    fn short_spikes_are_ignored_but_sustained_load_is_reported() {
        let mut engine = InsightEngine::new();
        let busy = || vec![process(1, "MsMpEng.exe", 70.0, GB / 4)];

        let (insights, _) = engine.analyze(&snapshot(0, 90.0, 4 * GB, busy()));
        assert!(
            insights.iter().all(|i| i.id != "cpu-busy"),
            "a single spike should not alarm"
        );

        let mut last = None;
        for t in 1..=12 {
            last = Some(engine.analyze(&snapshot(t * 1000, 90.0, 4 * GB, busy())));
        }
        let (insights, health) = last.unwrap();
        assert_eq!(health.status, HealthStatus::Strained);
        assert!(insights.iter().any(|i| i.id == "cpu-busy"));
        let app = insights.iter().find(|i| i.id == "app-cpu:msmpeng").unwrap();
        assert!(app.title.contains("Microsoft Defender"));
        assert!(app.suggestion.as_deref().unwrap().contains("excluded"));
    }

    #[test]
    fn history_window_slides() {
        let mut engine = InsightEngine::new();
        for t in 0..200 {
            engine.analyze(&snapshot(t * 1000, 5.0, 4 * GB, vec![]));
        }
        assert!(engine.covered_ms() <= WINDOW_MS);
    }

    #[test]
    fn lists_read_naturally() {
        assert_eq!(describe_list(&["a"], |s| s.to_string()), "a");
        assert_eq!(
            describe_list(&["a", "b", "c"], |s| s.to_string()),
            "a, b and c"
        );
    }
}
