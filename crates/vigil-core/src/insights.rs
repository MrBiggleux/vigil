//! Turns raw numbers into plain-language observations (English or French).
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
/// Network: an app is "taking the connection" above this rate (bytes/s)…
const NET_BUSY: u64 = MB;
/// …and this share of all the traffic (%)…
const NET_SHARE: f64 = 70.0;
/// …for this long.
const NET_SUSTAINED_MS: u64 = 30_000;

struct Tick {
    at_ms: u64,
    cpu: f32,
    app_cpu: HashMap<String, f32>,
    /// Whole-PC network bytes/s, and per app when measured (`per_app`).
    net: u64,
    app_net: HashMap<String, (u64, u64)>,
}

#[derive(Default)]
pub struct InsightEngine {
    history: VecDeque<Tick>,
    leaks: crate::leaks::LeakWatch,
    background: crate::background::BackgroundWatch,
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
        self.leaks.observe(snap);
        insights.extend(self.leaks.insights());
        self.network_rules(snap, &mut insights);
        self.background.observe(snap);
        insights.extend(self.background.insight(snap.timestamp_ms));

        // Most severe first; stable sort keeps rule order within a severity.
        insights.sort_by_key(|i| std::cmp::Reverse(i.severity));
        let health = health(snap, &insights);
        (insights, health)
    }

    /// Sizes of the engine's long-lived state, for the `VIGIL_PERF` log and
    /// the soak test: none of these may grow without bound.
    pub fn stats(&self) -> String {
        format!(
            "insight ticks {} · leak tracks {} ({} minutes)",
            self.history.len(),
            self.leaks.tracked(),
            self.leaks.minutes(),
        )
    }

    /// Background work for the report (ended episodes are handed over once).
    pub fn take_background(&mut self) -> crate::background::BackgroundView {
        self.background.take_view()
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
            net: snap.network.received + snap.network.sent,
            app_net: snap
                .apps
                .iter()
                .filter(|a| a.net.total() > 0)
                .map(|a| (a.key.clone(), (a.net.received, a.net.sent)))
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

    /// One app taking most of the connection for the last minute: video calls
    /// and web pages slow down meanwhile. Only with per-app figures.
    fn network_rules(&self, snap: &Snapshot, out: &mut Vec<Insight>) {
        if !snap.network.per_app || self.covered_ms() < NET_SUSTAINED_MS {
            return;
        }
        let n = self.history.len().max(1) as u64;
        let total = self.history.iter().map(|t| t.net).sum::<u64>() / n;
        if total < NET_BUSY {
            return;
        }
        let mut sums: HashMap<&str, (u64, u64)> = HashMap::new();
        for t in &self.history {
            for (k, (rx, tx)) in &t.app_net {
                let e = sums.entry(k.as_str()).or_default();
                e.0 += rx;
                e.1 += tx;
            }
        }
        let Some((key, (rx, tx))) = sums
            .into_iter()
            .map(|(k, (rx, tx))| (k, (rx / n, tx / n)))
            .max_by_key(|(_, (rx, tx))| rx + tx)
        else {
            return;
        };
        let share = percent(rx + tx, total.max(rx + tx));
        if rx + tx < NET_BUSY || share < NET_SHARE {
            return;
        }
        let Some(app) = snap.apps.iter().find(|a| a.key == key) else {
            return;
        };
        let name = &app.display_name;
        let (down, up, pct) = (format::bytes(rx), format::bytes(tx), format::pct(share));
        out.push(Insight {
            id: format!("app-net:{key}"),
            severity: Severity::Info,
            title: crate::tr!(
                format!("{name} is using most of your connection"),
                format!("{name} accapare votre connexion")
            ),
            detail: crate::tr!(
                format!(
                    "For the last minute it has been downloading {down}/s and sending {up}/s:                      {pct} of all your network traffic. Video calls, web pages and other                      downloads may feel slow meanwhile."
                ),
                format!(
                    "Depuis une minute, elle télécharge {down}/s et envoie {up}/s, soit {pct}                      de tout le trafic réseau. Les appels vidéo, les pages web et les autres                      téléchargements peuvent sembler lents pendant ce temps."
                )
            ),
            suggestion: Some(app.tip.clone().unwrap_or_else(|| {
                crate::tr!(
                    "If it is a sync, a backup or an update, let it finish or pause it from                      the app's own settings.",
                    "S'il s'agit d'une synchronisation, d'une sauvegarde ou d'une mise à jour,                      laissez-la finir ou mettez-la en pause depuis les réglages de l'application."
                )
                .into()
            })),
            app_key: Some(app.key.clone()),
        });
    }

    fn memory_rules(&self, snap: &Snapshot, out: &mut Vec<Insight>) {
        let mem = &snap.memory;
        let used_pct = mem.used_percent();
        let top = top_by(&snap.apps, |a| a.memory, 2);

        if used_pct >= 80.0 {
            let critical = used_pct >= 90.0;
            let (used, total, pct) = (
                format::bytes(mem.used),
                format::bytes(mem.total),
                format::pct(used_pct),
            );
            let biggest = describe_list(&top, |a| {
                format!("{} ({})", a.display_name, format::bytes(a.memory))
            });
            out.push(Insight {
                id: "memory-pressure".into(),
                severity: if critical {
                    Severity::Critical
                } else {
                    Severity::Warning
                },
                title: if critical {
                    crate::tr!("Memory is almost full", "La mémoire est presque pleine")
                } else {
                    crate::tr!("Memory is getting tight", "La mémoire commence à manquer")
                }
                .into(),
                detail: crate::tr!(
                    format!(
                        "{used} of your {total} of memory is in use ({pct}). When memory runs \
                         out, Windows moves data to the disk, which is far slower — this is the \
                         most common reason a computer feels sluggish."
                    ),
                    format!(
                        "{used} de mémoire sont utilisés sur {total} ({pct}). Quand la mémoire \
                         vive vient à manquer, Windows déplace des données sur le disque, bien \
                         plus lent\u{202f}: c'est la raison la plus fréquente d'un ordinateur qui rame."
                    )
                ),
                suggestion: Some(crate::tr!(
                    format!("Close what you are not using. The biggest right now: {biggest}."),
                    format!(
                        "Fermez ce que vous n'utilisez pas. Les plus gourmandes en ce \
                         moment\u{202f}: {biggest}."
                    )
                )),
                app_key: None,
            });
        }

        if let (Some(commit), Some(commit_pct)) = (&mem.commit, mem.commit_percent()) {
            if commit_pct >= 80.0 {
                let critical = commit_pct >= 90.0;
                let (reserved, limit) = (format::bytes(commit.total), format::bytes(commit.limit));
                out.push(Insight {
                    id: "commit-pressure".into(),
                    severity: if critical {
                        Severity::Critical
                    } else {
                        Severity::Warning
                    },
                    title: if critical {
                        crate::tr!(
                            "Virtual memory is nearly exhausted",
                            "La mémoire virtuelle est presque épuisée"
                        )
                    } else {
                        crate::tr!(
                            "Virtual memory is running low",
                            "La mémoire virtuelle commence à manquer"
                        )
                    }
                    .into(),
                    detail: crate::tr!(
                        format!(
                            "Apps have reserved {reserved} out of a maximum of {limit} (your RAM \
                             plus the page file on disk). If it reaches the limit, apps can \
                             crash or refuse to open."
                        ),
                        format!(
                            "Les applications ont réservé {reserved} sur un maximum de {limit} \
                             (votre mémoire vive plus le fichier d'échange sur le disque). Si \
                             cette limite de mémoire virtuelle est atteinte, des applications \
                             peuvent planter ou refuser de s'ouvrir."
                        )
                    ),
                    suggestion: Some(
                        crate::tr!(
                            "Close memory-hungry apps. If this happens often, let Windows manage \
                             the page file size automatically, or add more RAM.",
                            "Fermez les applications gourmandes en mémoire. Si cela arrive \
                             souvent, laissez Windows gérer automatiquement la taille du fichier \
                             d'échange, ou ajoutez de la mémoire vive."
                        )
                        .into(),
                    ),
                    app_key: None,
                });
            }
        } else if mem.swap_total > 0 && percent(mem.swap_used, mem.swap_total) >= 50.0 {
            let swapped = format::bytes(mem.swap_used);
            out.push(Insight {
                id: "swap-pressure".into(),
                severity: Severity::Warning,
                title: crate::tr!(
                    "Your computer is relying on swap",
                    "Votre ordinateur s'appuie sur l'espace d'échange"
                )
                .into(),
                detail: crate::tr!(
                    format!(
                        "{swapped} of memory has been pushed out to disk because RAM was short. \
                         Switching back to those apps will feel slow at first."
                    ),
                    format!(
                        "{swapped} de mémoire ont été déplacés sur le disque, faute de mémoire \
                         vive. Revenir à ces applications sera d'abord un peu lent."
                    )
                ),
                suggestion: Some(
                    crate::tr!(
                        "Close a few heavy apps to give RAM some breathing room.",
                        "Fermez quelques applications lourdes pour redonner de l'air à la \
                         mémoire vive."
                    )
                    .into(),
                ),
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
            let load = format::pct(avg as f64);
            let culprits = describe_list(&hogs, |(a, c)| {
                format!("{} ({})", a.display_name, format::pct(*c as f64))
            });
            out.push(Insight {
                id: "cpu-busy".into(),
                severity: if critical {
                    Severity::Critical
                } else {
                    Severity::Warning
                },
                title: if critical {
                    crate::tr!("The processor is maxed out", "Le processeur est saturé")
                } else {
                    crate::tr!("The processor is busy", "Le processeur est chargé")
                }
                .into(),
                detail: crate::tr!(
                    format!(
                        "Over the last {secs} seconds the processor averaged {load} load. \
                         Everything has to queue for it, so clicks and typing can lag."
                    ),
                    format!(
                        "Sur les {secs} dernières secondes, le processeur a été chargé à {load} \
                         en moyenne. Tout doit attendre son tour\u{202f}: les clics et la frappe \
                         peuvent prendre du retard."
                    )
                ),
                suggestion: Some(crate::tr!(
                    format!("Most of the work comes from {culprits}."),
                    format!("L'essentiel du travail vient de {culprits}.")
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
            let name = &app.display_name;
            let load = format::pct(app_avg as f64);
            let about = app
                .description
                .as_deref()
                .map(|d| format!(" {d}"))
                .unwrap_or_default();
            out.push(Insight {
                id: format!("app-cpu:{}", app.key),
                severity: if app_avg >= 40.0 {
                    Severity::Warning
                } else {
                    Severity::Info
                },
                title: crate::tr!(
                    format!("{name} keeps the processor busy"),
                    format!("{name} occupe le processeur")
                ),
                detail: crate::tr!(
                    format!(
                        "It has used {load} of the processor on average for the last {secs} \
                         seconds.{about}"
                    ),
                    format!(
                        "Cette application a utilisé {load} du processeur en moyenne sur les \
                         {secs} dernières secondes.{about}"
                    )
                ),
                suggestion: Some(app.tip.clone().unwrap_or_else(|| {
                    crate::tr!(
                        "If you are not actively using it, closing it will free the processor.",
                        "Si vous ne vous en servez pas en ce moment, la fermer libérera le \
                         processeur."
                    )
                    .into()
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
        let name = &app.display_name;
        let size = format::bytes(app.memory);
        let share = format::share(pct);
        let spread = if app.process_count > 1 {
            let n = format::processes(app.process_count);
            crate::tr!(format!(", spread over {n}"), format!(", répartie sur {n}"))
        } else {
            String::new()
        };
        let about = app
            .description
            .as_deref()
            .map(|d| format!(" {d}"))
            .unwrap_or_default();
        out.push(Insight {
            id: format!("app-mem:{}", app.key),
            severity: if pct >= 25.0 {
                Severity::Warning
            } else {
                Severity::Info
            },
            title: crate::tr!(
                format!("{name} holds {size} of memory"),
                format!("{name} occupe {size} de mémoire")
            ),
            detail: crate::tr!(
                format!("That is {share} of your RAM{spread}.{about}"),
                format!("C'est {share} de votre mémoire vive{spread}.{about}")
            ),
            suggestion: app.tip.clone(),
            app_key: Some(app.key.clone()),
        });
    }
}

fn app_activity_rules(snap: &Snapshot, out: &mut Vec<Insight>) {
    for app in &snap.apps {
        let name = &app.display_name;
        let disk = app.disk_read + app.disk_write;
        if disk >= 50 * MB {
            let (read, write) = (format::bytes(app.disk_read), format::bytes(app.disk_write));
            out.push(Insight {
                id: format!("app-disk:{}", app.key),
                severity: Severity::Info,
                title: crate::tr!(
                    format!("{name} is working the disk hard"),
                    format!("{name} sollicite beaucoup le disque")
                ),
                detail: crate::tr!(
                    format!(
                        "It is reading {read}/s and writing {write}/s. Heavy disk activity slows \
                         down everything else that needs the disk, including opening apps."
                    ),
                    format!(
                        "Cette application lit {read}/s et écrit {write}/s. Une forte activité \
                         du disque ralentit tout ce qui en a besoin, y compris l'ouverture des \
                         applications."
                    )
                ),
                suggestion: app.tip.clone(),
                app_key: Some(app.key.clone()),
            });
        }
        if app.process_count >= 25 {
            let count = app.process_count;
            out.push(Insight {
                id: format!("app-procs:{}", app.key),
                severity: Severity::Info,
                title: crate::tr!(
                    format!("{name} runs {count} processes"),
                    format!("{name} fait tourner {count} processus")
                ),
                detail: crate::tr!(
                    "Modern apps split themselves into many small processes (one per tab, \
                     extension or plugin) so that one crash does not take everything down. \
                     Each one has its own overhead, so they add up.",
                    "Les applications modernes se découpent en nombreux petits processus (un \
                     par onglet, extension ou module) pour qu'un plantage n'emporte pas tout. \
                     Chacun a son propre coût, et ils s'additionnent."
                )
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
            headline: crate::tr!("Your PC is struggling", "Votre PC est à la peine").into(),
            subline: first_title(insights, Severity::Critical),
        },
        Some(Severity::Warning) => Health {
            status: HealthStatus::Busy,
            headline: crate::tr!("Your PC is busy", "Votre PC est chargé").into(),
            subline: first_title(insights, Severity::Warning),
        },
        _ => {
            let cpu = snap.cpu.usage;
            let effort = if cpu < 10.0 {
                crate::tr!("mostly resting", "presque au repos")
            } else if cpu < 30.0 {
                crate::tr!("lightly loaded", "peu sollicité")
            } else {
                crate::tr!("doing a fair amount of work", "assez occupé")
            };
            let free = format::bytes(snap.memory.available);
            Health {
                status: HealthStatus::Good,
                headline: crate::tr!("Your PC is running smoothly", "Votre PC tourne bien").into(),
                subline: crate::tr!(
                    format!("{free} of memory is free and the processor is {effort}."),
                    format!("{free} de mémoire sont libres et le processeur est {effort}.")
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

/// `["A", "B", "C"]` → `"A, B and C"` (French: `"A, B et C"`).
fn describe_list<T>(items: &[T], f: impl Fn(&T) -> String) -> String {
    let parts: Vec<String> = items.iter().map(f).collect();
    format::list(&parts)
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
            net: Default::default(),
            run_time_secs: 60,
            started_at: 0,
            command_line: "".into(),
            depth: 0,
            background: None,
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
            network: crate::model::NetworkStats::default(),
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

    /// A snapshot where OneDrive moves `rate` bytes/s out of `total` for the PC.
    fn busy_network(at_ms: u64, rate: u64, total: u64, per_app: bool) -> Snapshot {
        let mut sync = process(1, "OneDrive.exe", 1.0, GB / 8);
        sync.net = crate::model::NetUsage {
            received: rate * 9 / 10,
            sent: rate / 10,
            connections: 4,
        };
        let mut snap = snapshot(
            at_ms,
            5.0,
            6 * GB,
            vec![sync, process(2, "code.exe", 1.0, GB / 2)],
        );
        snap.network = crate::model::NetworkStats {
            received: total * 9 / 10,
            sent: total / 10,
            per_app,
        };
        snap
    }

    fn net_insight(snaps: impl Iterator<Item = Snapshot>) -> Option<Insight> {
        let mut engine = InsightEngine::new();
        let mut last = None;
        for snap in snaps {
            last = Some(engine.analyze(&snap).0);
        }
        last?.into_iter().find(|i| i.id.starts_with("app-net:"))
    }

    #[test]
    fn notices_an_app_taking_the_connection() {
        let found = net_insight((0..25).map(|i| busy_network(i * 2000, 4 * MB, 5 * MB, true)));
        let insight = found.expect("a sustained download is reported");
        assert_eq!(insight.app_key.as_deref(), Some("onedrive"));
        assert!(
            insight.detail.contains("80 %") || insight.detail.contains("80%"),
            "{}",
            insight.detail
        );
    }

    #[test]
    fn ignores_short_bursts_shared_traffic_and_unmeasured_apps() {
        // 10 seconds only.
        assert!(
            net_insight((0..5).map(|i| busy_network(i * 2000, 4 * MB, 5 * MB, true))).is_none()
        );
        // Busy network, but this app is only a small part of it.
        assert!(
            net_insight((0..25).map(|i| busy_network(i * 2000, 2 * MB, 10 * MB, true))).is_none()
        );
        // Per-app bytes not measured (no rights for the trace).
        assert!(
            net_insight((0..25).map(|i| busy_network(i * 2000, 4 * MB, 5 * MB, false))).is_none()
        );
    }
}
