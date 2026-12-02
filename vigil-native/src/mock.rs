//! `VIGIL_MOCK=1`: a simulated work laptop instead of the real measurements,
//! the same one as the web preview (src/lib/mock.ts), so both versions can be
//! compared screen by screen. The processes go through the engine's own
//! grouping and insight rules: only the measurements are invented.

use std::cell::RefCell;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use vigil_core::background::{Activity, Background, BackgroundWatch};
use vigil_core::sampler::group_by_app;
use vigil_core::{
    CommitStats, CpuStats, InsightEngine, MachineInfo, MemoryStats, NetUsage, NetworkStats,
    ProcessInfo, Report, Snapshot,
};

const MB: u64 = 1024 * 1024;
const GB: u64 = 1024 * MB;
const TOTAL: u64 = 16 * GB;

pub fn enabled() -> bool {
    std::env::var_os("VIGIL_MOCK").is_some_and(|v| v != "0")
}

struct Seed {
    exe: &'static str,
    processes: u32,
    memory: u64,
    cpu: f32,
    disk: u64,
    net: u64,
    bg: Option<Background>,
}

const fn seed(exe: &'static str, processes: u32, memory: u64, cpu: f32) -> Seed {
    Seed {
        exe,
        processes,
        memory,
        cpu,
        disk: 0,
        net: 0,
        bg: None,
    }
}

fn seeds() -> Vec<Seed> {
    let bg = |activity, via| Some(Background { activity, via });
    vec![
        Seed {
            net: 900_000,
            ..seed("chrome.exe", 34, 2600 * MB, 6.0)
        },
        seed("vmmem", 1, 3100 * MB, 4.0),
        Seed {
            net: 350_000,
            ..seed("ms-teams.exe", 9, 1700 * MB, 3.0)
        },
        seed("devenv.exe", 1, 1400 * MB, 2.0),
        Seed {
            disk: 4 * MB,
            bg: bg(Activity::Defender, None),
            ..seed("MsMpEng.exe", 1, 380 * MB, 6.0)
        },
        Seed {
            disk: 45 * MB,
            bg: bg(Activity::ConfigManager, None),
            ..seed("CcmExec.exe", 3, 190 * MB, 31.0)
        },
        Seed {
            disk: 6 * MB,
            bg: bg(Activity::WindowsUpdate, None),
            ..seed("TiWorker.exe", 1, 240 * MB, 5.0)
        },
        seed("node.exe", 4, 900 * MB, 5.0),
        seed("Code.exe", 11, 850 * MB, 2.0),
        seed("OUTLOOK.EXE", 1, 520 * MB, 1.0),
        seed("Memory Compression", 1, 610 * MB, 0.3),
        Seed {
            bg: bg(Activity::Service, None),
            ..seed("svchost.exe", 82, 760 * MB, 1.5)
        },
        seed("dwm.exe", 1, 140 * MB, 2.0),
        seed("explorer.exe", 1, 210 * MB, 0.4),
        Seed {
            net: 1_400_000,
            ..seed("OneDrive.exe", 1, 120 * MB, 0.2)
        },
        Seed {
            bg: bg(Activity::Indexing, None),
            ..seed("SearchIndexer.exe", 1, 60 * MB, 0.6)
        },
        Seed {
            net: 40_000,
            ..seed("Spotify.exe", 6, 330 * MB, 0.5)
        },
    ]
}

/// A cheap, deterministic wobble so the charts move like real data.
fn jitter(value: f64, amount: f64, salt: u64, tick: u64) -> f64 {
    let x = ((tick.wrapping_mul(2654435761) ^ salt.wrapping_mul(40503)) % 1000) as f64 / 1000.0;
    (value * (1.0 + (x - 0.5) * amount)).max(0.0)
}

thread_local! {
    static ENGINE: RefCell<(InsightEngine, BackgroundWatch, u64)> =
        RefCell::new((InsightEngine::new(), BackgroundWatch::new(), 0));
}

pub fn report() -> Arc<Report> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default();
    ENGINE.with(|e| {
        let (engine, watch, tick) = &mut *e.borrow_mut();
        *tick += 1;
        let t = *tick;
        let mut processes = Vec::new();
        for (s, seed) in seeds().iter().enumerate() {
            let base = 1000 + s as u32 * 400;
            let memory = jitter(seed.memory as f64, 0.04, s as u64, t) as u64;
            let cpu = jitter(seed.cpu as f64, 0.9, s as u64 + 7, t) as f32;
            let disk = jitter(seed.disk as f64, 1.0, s as u64 + 3, t) as u64;
            let net = jitter(seed.net as f64, 1.2, s as u64 + 5, t) as u64;
            for i in 0..seed.processes {
                let main = i == 0;
                let weight = if seed.processes == 1 {
                    1.0
                } else if main {
                    0.4
                } else {
                    0.6 / (seed.processes - 1) as f64
                };
                processes.push(ProcessInfo {
                    pid: base + i * 4,
                    parent_pid: (!main).then_some(base),
                    name: seed.exe.into(),
                    exe: Some(format!(r"C:\Program Files\{}", seed.exe).into()),
                    cpu: (cpu as f64 * weight) as f32,
                    memory: (memory as f64 * weight) as u64,
                    working_set: (memory as f64 * weight * 1.4) as u64,
                    virtual_memory: (memory as f64 * weight * 1.6) as u64,
                    disk_read: if main { disk * 8 / 10 } else { 0 },
                    disk_write: if main { disk * 2 / 10 } else { 0 },
                    run_time_secs: 3600 + i as u64 * 120,
                    started_at: 1_700_000_000 + i as u64,
                    net: if main {
                        NetUsage {
                            received: net * 85 / 100,
                            sent: net * 15 / 100,
                            connections: if seed.net > 0 { 6 } else { 1 },
                        }
                    } else {
                        NetUsage::default()
                    },
                    command_line: format!(
                        "\"C:\\Program Files\\{}\" --type=renderer --id={i}",
                        seed.exe
                    )
                    .into(),
                    depth: u32::from(!main),
                    background: seed.bg,
                });
            }
        }
        let apps = group_by_app(processes, TOTAL);
        let used_by_apps = apps.iter().map(|a| a.memory).sum();
        let used = jitter(TOTAL as f64 * 0.84, 0.02, 99, t) as u64;
        let cpu: f32 = (apps.iter().map(|a| a.cpu).sum::<f32>() + 4.0).min(100.0);
        let network = NetworkStats {
            received: apps.iter().map(|a| a.net.received).sum::<u64>() + 20_000,
            sent: apps.iter().map(|a| a.net.sent).sum::<u64>() + 5_000,
            per_app: true,
        };
        let snapshot = Snapshot {
            timestamp_ms: now,
            uptime_secs: 4 * 86400 + 3 * 3600 + 1200,
            machine: MachineInfo {
                host_name: "WORK-LAPTOP".into(),
                os_name: "Windows 11 Enterprise 24H2".into(),
                cpu_brand: "Intel(R) Core(TM) i7-1365U".into(),
                logical_cores: 12,
                physical_cores: Some(10),
            },
            cpu: CpuStats {
                usage: cpu,
                per_core: (0..12)
                    .map(|i| jitter(cpu as f64, 1.4, i, t).min(100.0) as f32)
                    .collect(),
            },
            memory: MemoryStats {
                total: TOTAL,
                used,
                available: TOTAL - used,
                swap_total: 8 * GB,
                swap_used: GB,
                used_by_apps,
                commit: Some(CommitStats {
                    total: jitter(18.6 * GB as f64, 0.02, 98, t) as u64,
                    limit: TOTAL + 8 * GB,
                    peak: 20 * GB,
                    system_cache: 1900 * MB,
                    kernel_paged: 600 * MB,
                    kernel_nonpaged: 400 * MB,
                    handle_count: 128_400,
                    thread_count: 4310,
                }),
            },
            network,
            apps,
        };
        let (insights, health) = engine.analyze(&snapshot);
        watch.observe(&snapshot);
        let background = watch.view().clone();
        Arc::new(Report {
            snapshot,
            insights,
            health,
            background,
        })
    })
}

// ---------- Activity, Timeline and Weekly report (src/lib/activity.ts,
// history.ts and weekly.ts of the web preview) ----------

use std::cell::Cell;

use chrono::{Datelike, Local, TimeZone, Timelike};
use vigil_app::weekly::ReportEntry;
use vigil_core::background::Activity as BgActivity;
use vigil_core::health::Status;
use vigil_core::history::{AppFigures, BgCause, Episode, Moment, Point, Span, Strain, Timeline};
use vigil_core::journal::{Event, EventKind, EventLevel};
use vigil_core::tr;
use vigil_core::weekly::{
    AppWeek, BackgroundWeek, Culprit, Day, DriveWeek, HealthPoint, LeakSeen, PendingUpdate,
    Recommendation, WeekStats, WeeklyReport, Worst,
};

const MIN: u64 = 60_000;
const HOUR: u64 = 60 * MIN;
const DAY: u64 = 24 * HOUR;
const SAMPLE_MS: u64 = 15_000;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
}

thread_local! {
    /// The preview's journal is read once the Activity page has been seen.
    static EVENTS_READ: Cell<bool> = const { Cell::new(false) };
    static EVENTS_CLEARED: Cell<bool> = const { Cell::new(false) };
}

thread_local! {
    /// The preview's quiet alerts (in memory only).
    static QUIET: RefCell<Vec<vigil_core::journal::QuietTopic>> = RefCell::new(vec![vigil_core::journal::QuietTopic {
        topic: "disk-space:C:\\".into(),
        label: tr!("Drive C: is almost full", "Le disque C: est presque plein").into(),
        since_ms: now_ms().saturating_sub(3 * 86_400_000),
    }]);
}

pub fn quiet_list() -> Vec<vigil_core::journal::QuietTopic> {
    QUIET.with(|q| q.borrow().clone())
}

pub fn set_quiet(topic: &str, label: &str, on: bool) {
    QUIET.with(|q| {
        let mut q = q.borrow_mut();
        q.retain(|t| t.topic != topic);
        if on {
            q.push(vigil_core::journal::QuietTopic {
                topic: topic.to_owned(),
                label: label.to_owned(),
                since_ms: now_ms(),
            });
        }
    });
}

pub fn clear() {
    EVENTS_CLEARED.with(|c| c.set(true));
}

pub fn mark_read() {
    EVENTS_READ.with(|r| r.set(true));
}

pub fn unread() -> usize {
    if EVENTS_READ.with(|r| r.get()) {
        0
    } else {
        events().len()
    }
}

/// The preview journal, oldest first, in the current language.
pub fn events() -> Vec<Event> {
    if EVENTS_CLEARED.with(|c| c.get()) {
        return Vec::new();
    }
    let now = now_ms();
    let read = EVENTS_READ.with(|r| r.get());
    let elsewhere = tr!(
        "\n\nDone without Vigil: by the app itself, Windows Update, the Microsoft Store, an administrator, an installer or another tool.",
        "\n\nFait sans Vigil : par l'application elle-même, Windows Update, le Microsoft Store, un administrateur, un programme d'installation ou un autre outil."
    );
    let ev =
        |id: u64, ago: u64, kind: EventKind, level: EventLevel, title: &str, body: String| Event {
            id,
            at_ms: now.saturating_sub(ago),
            kind,
            level,
            title: title.to_owned(),
            body,
            subject: None,
            read,
            topic: None,
            quiet: false,
        };
    use EventKind as K;
    use EventLevel as L;
    let mut list = vec![
        Event {
            subject: Some("remote:anydesk".into()),
            topic: Some("remote:anydesk".into()),
            ..ev(14, 9 * HOUR + 20 * MIN, K::Problem, L::Warning, tr!("AnyDesk: connection refused", "AnyDesk\u{a0}: connexion refusée"), tr!("Someone tried to connect to this PC with AnyDesk at 3:05 AM; it was refused.\n\nBy: ID 765 432 109", "Quelqu'un a tenté de se connecter à ce PC avec AnyDesk à 03:05\u{a0}; la connexion a été refusée.\n\nPar\u{a0}: ID 765 432 109").into())
        },
        Event {
            subject: Some("remote:teamviewer".into()),
            topic: Some("remote:teamviewer".into()),
            ..ev(15, 5 * HOUR + 10 * MIN, K::Problem, L::Warning, tr!("TeamViewer: this PC is being controlled remotely", "TeamViewer\u{a0}: ce PC est contrôlé à distance"), tr!("A TeamViewer session has been open on this PC since 10:42: someone sees the screen and can use the mouse and keyboard.\n\nSeen by: process TeamViewer_Desktop.exe (PID 9184)", "Une session TeamViewer est ouverte sur ce PC depuis 10:42\u{a0}: quelqu'un voit l'écran et peut se servir de la souris et du clavier.\n\nVu par\u{a0}: processus TeamViewer_Desktop.exe (PID 9184)").into())
        },
        Event {
            subject: Some("remote:teamviewer".into()),
            topic: Some("remote:teamviewer".into()),
            ..ev(16, 4 * HOUR + 47 * MIN, K::Resolved, L::Info, tr!("TeamViewer session ended (23 min)", "Session TeamViewer terminée (23\u{a0}min)"), tr!("From 10:42 to 11:05: remote control.\n\nBy: Support IT (ID 123 456 789) · Windows account: alex", "De 10:42 à 11:05\u{a0}: contrôle à distance.\n\nPar\u{a0}: Support IT (ID 123 456 789) · Compte Windows\u{a0}: alex").into())
        },
        ev(1, 26 * HOUR, K::Action, L::Success, tr!("Cleaned up 3.6 GB", "3,6 Go libérés"), tr!("16,014 files deleted. 30 were in use or protected and were left alone.", "16 014 fichiers supprimés. 30 étaient en cours d'utilisation ou protégés et ont été laissés en place.").into()),
        Event { topic: Some("disk-space:C:\\".into()), quiet: quiet_list().iter().any(|q| q.topic == "disk-space:C:\\"), ..ev(2, 25 * HOUR, K::Problem, L::Warning, tr!("Drive C: is almost full", "Le disque C: est presque plein"), tr!("Getting full — 21.4 GB free. Keep at least 10–15% free so Windows can update and stay fast.", "Il se remplit : 21,4 Go libres. Gardez au moins 10 à 15 % d'espace libre pour que Windows puisse se mettre à jour et rester rapide.").into()) },
        Event { topic: Some("app-cpu:msmpeng".into()), ..ev(3, 3 * HOUR, K::Problem, L::Warning, tr!("Microsoft Defender Antivirus keeps the processor busy", "Microsoft Defender Antivirus occupe le processeur"), tr!("It has used 41% of the processor on average for the last 60 seconds.\n\nIf it is busy during builds, ask IT whether your source and package folders can be excluded from real-time scanning.", "Il a utilisé en moyenne 41 % du processeur ces 60 dernières secondes.\n\nS'il est très actif pendant les compilations, demandez au service informatique si vos dossiers de sources et de paquets peuvent être exclus de l'analyse en temps réel.").into()) },
        ev(4, 2 * HOUR + 40 * MIN, K::Resolved, L::Success, tr!("Resolved: Microsoft Defender Antivirus keeps the processor busy", "Résolu : Microsoft Defender Antivirus occupe le processeur"), tr!("This is no longer happening.", "Ce n'est plus le cas.").into()),
        Event { topic: Some("memory-pressure".into()), ..ev(5, 38 * MIN, K::Problem, L::Critical, tr!("Memory is almost full", "La mémoire est presque pleine"), tr!("15.1 GB of your 16.0 GB of memory is in use (94%).\n\nClose what you are not using. The biggest right now: Virtual machines (WSL / Docker) (3.1 GB) and Google Chrome (2.6 GB).", "15,1 Go de vos 16,0 Go de mémoire sont utilisés (94 %).\n\nFermez ce que vous n'utilisez pas. Les plus gourmands en ce moment : Machines virtuelles (WSL / Docker) (3,1 Go) et Google Chrome (2,6 Go).").into()) },
        ev(6, 31 * MIN, K::Action, L::Success, tr!("Ended Docker Desktop.exe (8120)", "Docker Desktop.exe (8120) arrêté"), tr!("4 process(es) ended.", "4 processus arrêtés.").into()),
        ev(7, 30 * MIN, K::Ai, L::Info, tr!("AI analysis ready", "Analyse de l'IA prête"), tr!("Memory is the bottleneck: WSL/Docker and Chrome hold more than a third of your RAM…", "La mémoire est le point faible : WSL/Docker et Chrome occupent plus d'un tiers de votre mémoire vive…").into()),
        ev(8, 24 * MIN, K::Status, L::Success, tr!("Your PC is back to normal", "Votre PC est revenu à la normale"), tr!("2.7 GB of memory is free and the processor is lightly loaded.", "2,7 Go de mémoire sont libres et le processeur est peu chargé.").into()),
        ev(9, 20 * MIN, K::Updates, L::Info, tr!("Google Chrome was updated to 131.0.6778.109", "Google Chrome a été mis à jour en 131.0.6778.109"), format!("{}{elsewhere}", tr!("Was 131.0.6778.86.", "Version précédente : 131.0.6778.86."))),
        ev(11, 8 * HOUR, K::Updates, L::Info, tr!("OBS Studio was installed", "OBS Studio a été installé"), format!("{}{elsewhere}", tr!("Version 31.0.0, by OBS Project.", "Version 31.0.0, par OBS Project."))),
        ev(12, 7 * HOUR, K::Updates, L::Info, tr!("Zoom Workplace was uninstalled", "Zoom Workplace a été désinstallé"), format!("{}{elsewhere}", tr!("It was on version 6.2.11.", "Il était en version 6.2.11."))),
        ev(10, 12 * MIN, K::Updates, L::Info, tr!("3 apps were updated", "3 applications ont été mises à jour"), format!("Microsoft Teams, Slack, Zoom Workplace\n\nMicrosoft Teams: 24295.605.3225.8804 → 24310.711.3237.1015\nSlack: 4.41.97 → 4.41.105\nZoom Workplace: 6.2.11 → 6.3.0{elsewhere}")),
        Event {
            subject: Some("bg-episode:configManager:660000".into()),
            ..ev(13, 95 * MIN, K::Problem, L::Warning, tr!("Background work: Configuration Manager (11 min)", "Tâche en arrière-plan\u{a0}: Configuration Manager (11\u{a0}min)"), tr!("Configuration Manager → Silent installation (msiexec.exe) ran for 11 min: 34% of the processor and 52 MB/s of disk on average, peaks at 71% of the processor and 140 MB/s of disk. Also busy: Windows Update.\n\nIT's management agent: it installs apps and updates, runs scripts and checks the PC's compliance.", "Configuration Manager → Installation silencieuse (msiexec.exe) a tourné 11\u{a0}min : 34\u{a0}% du processeur et 52\u{a0}Mo/s de disque en moyenne, avec des pointes à 71\u{a0}% du processeur et 140\u{a0}Mo/s de disque. Également actif : Windows Update.\n\nL'agent de gestion du service informatique : il installe des applications et des mises à jour, lance des scripts et vérifie la conformité du PC.").into())
        },
        Event {
            subject: Some("bg-episode:groupPolicy:200000".into()),
            ..ev(14, 5 * HOUR, K::Problem, L::Info, tr!("Group Policy applied: 3 min", "Application des stratégies de groupe\u{a0}: 3\u{a0}min"), tr!("Windows spent 3 min applying the computer policies set by IT. Windows applies the rules set by your IT department: security settings, scripts, network drives.", "Windows a passé 3\u{a0}min à appliquer les stratégies de l'ordinateur définies par le service informatique. Windows applique les règles définies par le service informatique : réglages de sécurité, scripts, lecteurs réseau.").into())
        },
    ];
    // Yesterday's blue screen, found when Vigil started.
    list.push(Event {
        subject: Some("crashes".into()),
        topic: Some("crashes".into()),
        ..ev(
            16,
            now.saturating_sub(local_at(1, 16, 47)),
            K::Problem,
            L::Critical,
            tr!("Your PC stopped unexpectedly", "Votre PC s'est arrêté de façon inattendue"),
            tr!(
                "Blue screen VIDEO_TDR_FAILURE (0x00000116). The graphics card stopped answering and could not be restarted: graphics driver, or the card itself (heat, power).\n\nOpen Crashes to see what happened just before, or ask the AI assistant to investigate.",
                "Écran bleu VIDEO_TDR_FAILURE (0x00000116). La carte graphique a cessé de répondre et n'a pas pu être relancée : pilote graphique, ou la carte elle-même (chaleur, alimentation).\n\nOuvrez Plantages pour voir ce qui s'est passé juste avant, ou demandez à l'assistant IA d'enquêter."
            )
            .into(),
        )
    });
    // The latest weekly report, announced like the real one.
    let latest = weekly_list().into_iter().next();
    if let Some(r) = latest {
        list.push(Event {
            subject: Some(format!("weekly:{}", r.id)),
            ..ev(
                15,
                now.saturating_sub(r.to + 8 * HOUR + 30 * MIN),
                K::Report,
                L::Info,
                tr!(
                    "Your weekly report is ready",
                    "Votre bilan de la semaine est prêt"
                ),
                tr!(
                    "A fair week, with a few things to look at",
                    "Une semaine correcte, avec quelques points à regarder"
                )
                .into(),
            )
        });
    }
    list.sort_by_key(|e| e.at_ms);
    list
}

// ----- Timeline -----

struct MockEpisode {
    ago: u64,
    minutes: u64,
    strain: Strain,
    level: f64,
    culprits: &'static [(&'static str, &'static str, f64, f64)],
    bg: Option<(&'static str, f64)>,
}

const EPISODES: [MockEpisode; 5] = [
    MockEpisode {
        ago: 47,
        minutes: 4,
        strain: Strain::Cpu,
        level: 94.0,
        culprits: &[
            ("ms-teams", "Microsoft Teams", 41.0, 1.8),
            ("chrome", "Google Chrome", 22.0, 2.7),
        ],
        bg: None,
    },
    MockEpisode {
        ago: 190,
        minutes: 12,
        strain: Strain::Memory,
        level: 94.0,
        culprits: &[
            ("devenv", "Visual Studio", 6.0, 3.4),
            ("chrome", "Google Chrome", 9.0, 2.9),
        ],
        bg: None,
    },
    MockEpisode {
        ago: 95,
        minutes: 5,
        strain: Strain::Cpu,
        level: 92.0,
        culprits: &[
            ("svchost", "Windows services", 46.0, 0.8),
            ("ccmexec", "Configuration Manager", 21.0, 0.2),
        ],
        bg: Some(("groupPolicy", 64.0)),
    },
    MockEpisode {
        ago: 26 * 60,
        minutes: 6,
        strain: Strain::Cpu,
        level: 97.0,
        culprits: &[("msmpeng", "Microsoft Defender Antivirus", 63.0, 0.4)],
        bg: Some(("defender", 63.0)),
    },
    MockEpisode {
        ago: 3 * 24 * 60 + 130,
        minutes: 9,
        strain: Strain::Commit,
        level: 93.0,
        culprits: &[
            ("vmmem", "Virtual machines (WSL / Docker)", 4.0, 5.1),
            ("devenv", "Visual Studio", 3.0, 3.2),
        ],
        bg: None,
    },
];

const BASE_APPS: [(&str, &str, f64, f64, f64); 7] = [
    ("chrome", "Google Chrome", 4.0, 2.4, 120_000.0),
    ("ms-teams", "Microsoft Teams", 2.5, 1.6, 60_000.0),
    ("devenv", "Visual Studio", 1.5, 1.4, 0.0),
    ("vmmem", "Virtual machines (WSL / Docker)", 2.0, 3.0, 0.0),
    ("code", "Visual Studio Code", 1.0, 0.8, 0.0),
    ("onedrive", "Microsoft OneDrive", 0.4, 0.12, 300_000.0),
    ("outlook", "Microsoft Outlook (classic)", 0.8, 0.5, 20_000.0),
];

/// Stable for a few minutes, so reopening the page shows the same story.
fn anchor() -> u64 {
    now_ms() / (5 * MIN) * 5 * MIN
}

/// A repeatable pseudo-random number in [0, 1) for a moment.
fn noise(t: u64, salt: u64) -> f64 {
    let x = (((t / SAMPLE_MS) + salt * 7919) as f64 * 12.9898).sin() * 43758.5453;
    x - x.floor()
}

fn episode_at(t: u64) -> Option<&'static MockEpisode> {
    let a = anchor();
    EPISODES.iter().find(|e| {
        t >= a.saturating_sub(e.ago * MIN) && t <= a.saturating_sub((e.ago - e.minutes) * MIN)
    })
}

/// Nights (00:30–07:30) and one closed afternoon: no measurements, like a real PC.
fn measured(t: u64) -> bool {
    let d = Local
        .timestamp_millis_opt(t as i64)
        .single()
        .unwrap_or_else(Local::now);
    let h = d.hour() as f64 + d.minute() as f64 / 60.0;
    if (0.5..7.5).contains(&h) {
        return false;
    }
    let a = anchor();
    !(t > a.saturating_sub(2 * DAY + 3 * HOUR) && t < a.saturating_sub(2 * DAY + HOUR))
}

fn point(t: u64) -> Point {
    if !measured(t) {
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
    let tf = t as f64;
    let e = episode_at(t);
    let mut cpu = 13.0
        + 6.0 * (tf / (53.0 * MIN as f64)).sin()
        + 4.0 * (tf / (11.0 * MIN as f64)).sin()
        + 7.0 * noise(t, 1).powi(2);
    let mut memory = 68.0 + 7.0 * (tf / (3.0 * HOUR as f64)).sin() + 2.0 * noise(t, 2);
    let mut commit = 62.0 + 6.0 * (tf / (5.0 * HOUR as f64)).sin() + 2.0 * noise(t, 3);
    if let Some(e) = e {
        match e.strain {
            Strain::Cpu => cpu = e.level - 4.0 + 6.0 * noise(t, 4),
            Strain::Memory => memory = e.level - 2.0 + 3.0 * noise(t, 5),
            Strain::Commit => commit = e.level - 2.0 + 3.0 * noise(t, 6),
        }
    }
    let burst = if noise(t, 7) > 0.97 {
        12.0 * MB as f64 * noise(t, 11)
    } else {
        0.0
    };
    let mut background = 0.6 + 1.5 * noise(t, 12).powi(2);
    if let Some((_, share)) = e.and_then(|e| e.bg) {
        background = share - 3.0 + 6.0 * noise(t, 13);
    }
    let deploying = t > now_ms().saturating_sub(3 * MIN);
    if deploying {
        background = 30.0 + 6.0 * noise(t, 14);
        cpu = cpu.max(background + 12.0);
    }
    let memory = memory.min(100.0);
    Point {
        t,
        cpu: Some(cpu.clamp(1.0, 100.0) as f32),
        memory: Some(memory as f32),
        memory_used: Some((memory / 100.0 * TOTAL as f64) as u64),
        commit: Some(commit.min(100.0) as f32),
        disk: Some((1.5 * MB as f64 + 3.0 * MB as f64 * noise(t, 8) + burst) as u64),
        received: Some((150_000.0 + 500_000.0 * noise(t, 9).powi(3)) as u64),
        sent: Some((30_000.0 + 60_000.0 * noise(t, 10)) as u64),
        background: Some(background as f32),
        background_disk: Some(if deploying {
            40 * MB
        } else {
            (200_000.0 * noise(t, 15)) as u64
        }),
    }
}

fn bg_name(key: &str) -> String {
    BgActivity::from_key(key)
        .map(|a| a.name().to_owned())
        .unwrap_or_else(|| key.to_owned())
}

fn episode(e: &MockEpisode) -> Episode {
    let a = anchor();
    let pct = |v: f64| crate::fmt::pct(v, 0);
    let who: Vec<String> = e
        .culprits
        .iter()
        .map(|(_, name, cpu, gb)| {
            let figure = if e.strain == Strain::Cpu {
                pct(*cpu)
            } else {
                crate::fmt::bytes((*gb * GB as f64) as u64)
            };
            format!("{name} ({figure})")
        })
        .collect();
    let list = match who.len() {
        0 => String::new(),
        1 => who[0].clone(),
        _ => format!(
            "{} {} {}",
            who[..who.len() - 1].join(", "),
            tr!("and", "et"),
            who[who.len() - 1]
        ),
    };
    let level = pct(e.level);
    let minutes = format!("{}\u{a0}min", e.minutes);
    let (title, detail) = match e.strain {
        Strain::Cpu => (
            tr!("Processor saturated", "Processeur saturé").to_owned(),
            tr!(format!("The processor averaged {level} for {minutes}, mostly because of {list}."), format!("Le processeur a tourné à {level} en moyenne pendant {minutes}, surtout à cause de {list}.")),
        ),
        Strain::Memory => (
            tr!("Memory almost full", "Mémoire presque pleine").to_owned(),
            tr!(format!("Memory was {level} full for {minutes}. The biggest users: {list}."), format!("La mémoire était pleine à {level} pendant {minutes}. Les plus gros consommateurs : {list}.")),
        ),
        Strain::Commit => (
            tr!("Virtual memory near its limit", "Mémoire virtuelle proche de la limite").to_owned(),
            tr!(format!("Reserved memory reached {level} of its limit for {minutes}; apps may have failed to open. The biggest users: {list}."), format!("La mémoire réservée a atteint {level} de sa limite pendant {minutes} ; des applications ont pu refuser de s'ouvrir. Les plus gros consommateurs : {list}.")),
        ),
    };
    let (title, detail) = match e.bg {
        Some((key, share)) => {
            let name = bg_name(key);
            let share = pct(share);
            (
                tr!(format!("Processor saturated by background work: {name}"), format!("Processeur saturé par une tâche en arrière-plan\u{a0}: {name}")),
                format!(
                    "{} {detail}",
                    tr!(format!("Cause: {name}, running in the background ({share} of the processor on average)."), format!("Cause\u{a0}: {name}, en arrière-plan ({share} du processeur en moyenne)."))
                ),
            )
        }
        None => (title, detail),
    };
    Episode {
        from: a.saturating_sub(e.ago * MIN),
        to: a.saturating_sub((e.ago - e.minutes) * MIN),
        strains: vec![e.strain],
        peak_cpu: if e.strain == Strain::Cpu {
            (e.level + 3.0) as f32
        } else {
            40.0
        },
        peak_memory: if e.strain == Strain::Memory {
            (e.level + 1.0) as f32
        } else {
            75.0
        },
        peak_commit: Some(if e.strain == Strain::Commit {
            (e.level + 1.0) as f32
        } else {
            65.0
        }),
        title,
        detail,
        culprits: e
            .culprits
            .iter()
            .map(|(key, name, cpu, gb)| AppFigures {
                key: (*key).into(),
                name: (*name).into(),
                cpu: *cpu as f32,
                memory: (*gb * GB as f64) as u64,
                disk: 0,
                net: 0,
            })
            .collect(),
        background: e.bg.map(|(key, cpu)| BgCause {
            activity: key.into(),
            name: bg_name(key),
            cpu: cpu as f32,
        }),
    }
}

pub fn timeline(from: u64, to: u64) -> Timeline {
    let span = to.saturating_sub(from).max(SAMPLE_MS);
    let step = span.div_ceil(600).max(SAMPLE_MS);
    let n = span.div_ceil(step);
    let first = to.saturating_sub(n * step);
    let points: Vec<Point> = (0..n).map(|i| point(first + (i + 1) * step)).collect();
    let mut gaps = Vec::new();
    let mut open: Option<u64> = None;
    for p in &points {
        if p.cpu.is_none() && open.is_none() {
            open = Some(p.t - step);
        }
        if p.cpu.is_some() {
            if let Some(o) = open.take() {
                gaps.push(Span {
                    from: o,
                    to: p.t - step,
                });
            }
        }
    }
    if let Some(o) = open {
        gaps.push(Span { from: o, to });
    }
    let mut episodes: Vec<Episode> = EPISODES
        .iter()
        .map(episode)
        .filter(|e| e.to > from && e.from < to)
        .collect();
    episodes.sort_by_key(|e| e.from);
    Timeline {
        from,
        to,
        step_ms: step,
        points,
        gaps,
        episodes,
    }
}

pub fn moment(t: u64) -> Option<Moment> {
    let s = ((t as f64 / SAMPLE_MS as f64).round() as u64) * SAMPLE_MS;
    let p = point(s);
    p.cpu?;
    let e = episode_at(s);
    let mut apps: Vec<AppFigures> = BASE_APPS
        .iter()
        .enumerate()
        .map(|(i, (key, name, cpu, gb, net))| {
            let boost = e.and_then(|e| e.culprits.iter().find(|c| c.0 == *key));
            let i = i as u64;
            AppFigures {
                key: (*key).into(),
                name: (*name).into(),
                cpu: match (boost, e) {
                    (Some(b), Some(e)) if e.strain == Strain::Cpu => b.2 as f32,
                    _ => (cpu * (0.5 + noise(s, 20 + i))) as f32,
                },
                memory: ((match (boost, e) {
                    (Some(b), Some(e)) if e.strain != Strain::Cpu => b.3,
                    _ => *gb,
                }) * GB as f64
                    * (0.97 + 0.06 * noise(s, 30 + i))) as u64,
                disk: if noise(s, 40 + i) > 0.7 {
                    (2.0 * MB as f64 * noise(s, 50 + i)) as u64
                } else {
                    0
                },
                net: (net * noise(s, 60 + i)) as u64,
            }
        })
        .collect();
    for c in e.map(|e| e.culprits).unwrap_or(&[]) {
        if !apps.iter().any(|a| a.key == c.0) {
            apps.push(AppFigures {
                key: c.0.into(),
                name: c.1.into(),
                cpu: c.2 as f32,
                memory: (c.3 * GB as f64) as u64,
                disk: 0,
                net: 0,
            });
        }
    }
    apps.sort_by(|a, b| b.cpu.total_cmp(&a.cpu).then(b.memory.cmp(&a.memory)));
    let bg_key = e
        .and_then(|e| e.bg.map(|b| b.0))
        .or((s > now_ms().saturating_sub(3 * MIN)).then_some("configManager"));
    let background = bg_key.map(|k| BgCause {
        activity: k.into(),
        name: bg_name(k),
        cpu: p.background.unwrap_or_default(),
    });
    Some(Moment {
        t: s,
        point: p,
        apps,
        episode: e.map(episode),
        background,
    })
}

// ----- Weekly report -----

/// Last Monday's local midnight, `weeks_back` weeks earlier.
fn last_monday(weeks_back: u64) -> u64 {
    let today = Local::now().date_naive();
    let back = today.weekday().num_days_from_monday() as i64 + 7 * weeks_back as i64;
    let d = today - chrono::Duration::days(back);
    d.and_hms_opt(0, 0, 0)
        .and_then(|d| Local.from_local_datetime(&d).single())
        .map(|d| d.timestamp_millis() as u64)
        .unwrap_or_default()
}

pub fn weekly_list() -> Vec<ReportEntry> {
    [Status::Watch, Status::Problem, Status::Good]
        .into_iter()
        .enumerate()
        .map(|(w, verdict)| {
            let to = last_monday(w as u64);
            ReportEntry {
                id: Local
                    .timestamp_millis_opt(to as i64)
                    .single()
                    .map(|d| d.format("%Y-%m-%d").to_string())
                    .unwrap_or_default(),
                from: to - 7 * DAY,
                to,
                manual: false,
                verdict,
            }
        })
        .collect()
}

pub fn weekly_report(id: Option<&str>) -> WeeklyReport {
    let list = weekly_list();
    let weeks_back = id
        .and_then(|id| list.iter().position(|e| e.id == id))
        .unwrap_or(0);
    let entry = &list[weeks_back];
    let (from, to) = (entry.from, entry.to);
    let hours = [7.5, 8.2, 6.9, 8.8, 5.1, 0.0, 0.6];
    let slow = [12u64, 0, 38, 4, 18, 0, 0];
    let days: Vec<Day> = hours
        .iter()
        .zip(slow)
        .enumerate()
        .map(|(i, (h, s))| Day {
            start: from + i as u64 * DAY,
            measured_ms: (h * HOUR as f64) as u64,
            slowdown_ms: s * MIN,
            slowdowns: if s == 0 {
                0
            } else if s > 30 {
                2
            } else {
                1
            },
            avg_cpu: (*h > 0.0).then_some(14.0 + i as f32 * 2.0),
            avg_memory: (*h > 0.0).then_some(66.0 + (i % 3) as f32 * 5.0),
        })
        .collect();
    let stats = WeekStats {
        measured_ms: (hours.iter().sum::<f64>() * HOUR as f64) as u64,
        slowdowns: 4,
        slowdown_ms: 72 * MIN,
        avg_cpu: Some(17.4),
        avg_memory: Some(71.2),
        problems: 9,
        leaks: 1,
        updates: 6,
        important_updates: 3,
        network: (14.2 * GB as f64) as u64,
        background_episodes: 6,
        background_ms: 64 * MIN,
    };
    let previous = WeekStats {
        slowdowns: 6,
        slowdown_ms: 104 * MIN,
        avg_cpu: Some(19.1),
        avg_memory: Some(74.5),
        measured_ms: 33 * HOUR,
        network: (11.8 * GB as f64) as u64,
        updates: 4,
        ..stats.clone()
    };
    let bg = |key: &str, episodes: u32, minutes: u64| BackgroundWeek {
        activity: key.into(),
        episodes,
        ms: minutes * MIN,
        name: bg_name(key),
    };
    let app = |key: &str, name: &str, cpu: f32, mem: f64, net: f64, hours: f32| AppWeek {
        key: key.into(),
        name: name.into(),
        cpu,
        memory: (mem * GB as f64) as u64,
        network: (net * GB as f64) as u64,
        hours,
    };
    let rec = |title: &str, detail: &str, target: &str| Recommendation {
        title: title.into(),
        detail: detail.into(),
        target: target.into(),
    };
    let total_bg = crate::fmt::hours(stats.background_ms);
    WeeklyReport {
        id: entry.id.clone(),
        from,
        to,
        generated_at_ms: to + 8 * HOUR + 30 * MIN,
        manual: false,
        verdict: Status::Watch,
        stats: stats.clone(),
        previous: Some(previous),
        worst: Some(Worst {
            from: days[2].start + (14.4 * HOUR as f64) as u64,
            to: days[2].start + (14.4 * HOUR as f64) as u64 + 26 * MIN,
            strain: Strain::Memory,
            peak: 95.0,
            culprits: vec!["Microsoft Teams".into(), "Visual Studio".into(), "Google Chrome".into()],
        }),
        culprits: vec![
            Culprit { key: "ms-teams".into(), name: "Microsoft Teams".into(), slowdowns: 3, slowdown_ms: 58 * MIN },
            Culprit { key: "devenv".into(), name: "Visual Studio".into(), slowdowns: 2, slowdown_ms: 44 * MIN },
            Culprit { key: "chrome".into(), name: "Google Chrome".into(), slowdowns: 1, slowdown_ms: 26 * MIN },
        ],
        top_cpu: vec![app("chrome", "Google Chrome", 4.1, 2.4, 6.1, 37.0), app("ms-teams", "Microsoft Teams", 2.8, 1.7, 3.4, 35.0), app("msmpeng", "Microsoft Defender Antivirus", 1.9, 0.38, 0.0, 37.0), app("devenv", "Visual Studio", 1.6, 1.4, 0.1, 22.0), app("code", "Visual Studio Code", 0.9, 0.8, 0.2, 18.0)],
        top_memory: vec![app("vmmem", "Virtual machines (WSL / Docker)", 0.8, 3.1, 0.4, 12.0), app("chrome", "Google Chrome", 4.1, 2.4, 6.1, 37.0), app("ms-teams", "Microsoft Teams", 2.8, 1.7, 3.4, 35.0), app("devenv", "Visual Studio", 1.6, 1.4, 0.1, 22.0), app("code", "Visual Studio Code", 0.9, 0.8, 0.2, 18.0)],
        top_network: vec![app("chrome", "Google Chrome", 4.1, 2.4, 6.1, 37.0), app("ms-teams", "Microsoft Teams", 2.8, 1.7, 3.4, 35.0), app("onedrive", "Microsoft OneDrive", 0.3, 0.12, 2.9, 37.0), app("outlook", "Microsoft Outlook (classic)", 0.7, 0.5, 0.6, 33.0)],
        leaks: vec![LeakSeen { key: "ms-teams".into(), name: "Microsoft Teams".into(), at_ms: days[2].start + 16 * HOUR }],
        background: vec![bg("configManager", 3, 41), bg("defender", 1, 14), bg("groupPolicy", 2, 9)],
        health: vec![
            HealthPoint { id: "battery".into(), status: Status::Watch, title: tr!("Battery", "Batterie").into(), summary: tr!("It holds 74% of its original charge: worn, but fine.", "Elle garde 74 % de sa charge d'origine : usée, mais utilisable.").into(), anticipate: true },
            HealthPoint { id: "restart".into(), status: Status::Watch, title: tr!("Restart", "Redémarrage").into(), summary: tr!("Updates are waiting for a restart to finish installing.", "Des mises à jour attendent un redémarrage pour finir de s'installer.").into(), anticipate: false },
        ],
        updates: vec![
            PendingUpdate { name: "Google Chrome".into(), from: Some("130.0.6723.70".into()), to: Some("131.0.6778.86".into()), important: true },
            PendingUpdate { name: "Zoom Workplace".into(), from: Some("6.2.5".into()), to: Some("6.3.0".into()), important: true },
            PendingUpdate { name: "7-Zip".into(), from: Some("24.07".into()), to: Some("24.08".into()), important: true },
            PendingUpdate { name: "Notion".into(), from: Some("3.14.0".into()), to: Some("3.16.1".into()), important: false },
            PendingUpdate { name: "Spotify".into(), from: Some("1.2.48".into()), to: Some("1.2.50".into()), important: false },
            PendingUpdate { name: "Microsoft PowerToys".into(), from: Some("0.85.1".into()), to: Some("0.86.0".into()), important: false },
        ],
        drive: Some(DriveWeek { mount: "C:\\".into(), free: 96 * GB, total: 475 * GB, change: Some(-(6.4 * GB as f64) as i64) }),
        advice: Vec::new(),
        thin: false,
        headline: tr!("A fair week, with a few things to look at", "Une semaine correcte, avec quelques points à regarder").into(),
        subline: tr!("4 slowdowns (1 h 12 in all), mostly with Microsoft Teams.", "4 ralentissements (1 h 12 au total), le plus souvent avec Microsoft Teams.").into(),
        comparison: Some(tr!("2 slowdowns fewer than last week.", "2 ralentissements de moins que la semaine dernière.").into()),
        background_text: Some(tr!(
            format!("Background work forced on the PC slowed it down 6 times ({total_bg} in all), mostly Configuration Manager."),
            format!("Des tâches imposées en arrière-plan ont ralenti le PC 6 fois ({total_bg} au total), surtout Configuration Manager.")
        )),
        recommendations: vec![
            rec(tr!("Keep an eye on Microsoft Teams", "Surveillez Microsoft Teams"), tr!("It was involved in 3 slowdowns of the week's 4. Close it when you don't need it, or look at the Timeline to see when it happens.", "Il était en cause dans 3 ralentissements sur 4 cette semaine. Fermez-le quand vous n'en avez pas besoin, ou regardez dans la Chronologie à quels moments."), "timeline"),
            rec(tr!("Restart Microsoft Teams now and then", "Redémarrez Microsoft Teams de temps en temps"), tr!("Its memory kept growing without coming back down. Closing and reopening it gives that memory back.", "Sa mémoire a grimpé sans redescendre. Le fermer puis le rouvrir rend cette mémoire."), "apps"),
            rec(tr!("Memory is the bottleneck", "La mémoire est le goulot d'étranglement"), tr!("3 slowdowns came from memory running out. Close the heaviest apps when you don't use them; if it happens every week, more RAM would help.", "3 ralentissements venaient d'une mémoire saturée. Fermez les applications les plus lourdes quand vous ne vous en servez pas ; si cela revient chaque semaine, plus de mémoire vive aiderait."), "memory"),
            rec(tr!("Install 6 pending updates", "Installez 6 mises à jour en attente"), tr!("Start with Google Chrome, Zoom and 7-Zip: they face the Internet or open files, so their fixes matter most.", "Commencez par Google Chrome, Zoom et 7-Zip : ils touchent à Internet ou ouvrent des fichiers, leurs correctifs comptent le plus."), "updates"),
            rec(tr!("To plan: Battery", "À prévoir : Batterie"), tr!("It holds 74% of its original charge: worn, but fine.", "Elle garde 74 % de sa charge d'origine : usée, mais utilisable."), "system"),
        ],
        days,
    }
}

// ---------- Crashes (the simulated laptop's last 30 days) ----------

/// Today at a given local hour, `days` ago.
fn local_at(days: u64, h: u32, m: u32) -> u64 {
    let d = Local::now() - chrono::Duration::days(days as i64);
    Local
        .with_ymd_and_hms(d.year(), d.month(), d.day(), h, m, 0)
        .single()
        .map(|t| t.timestamp_millis() as u64)
        .unwrap_or_else(|| now_ms().saturating_sub(days * DAY))
}

pub fn crash_facts() -> vigil_core::crashes::Facts {
    use vigil_core::crashes::{Clue, ClueKind as C, Facts, Incident, IncidentKind as K};
    let clue = |at: u64, kind: C, count: u32, what: Option<&str>| Clue {
        at_ms: at,
        kind,
        count,
        what: what.map(str::to_owned),
    };
    let blue = local_at(1, 16, 42);
    let stop = local_at(9, 13, 5);
    let sleep = local_at(20, 8, 31);
    let driver = local_at(3, 10, 12);
    Facts {
        available: true,
        incidents: vec![
            Incident {
                logged_ms: blue + 3 * MIN,
                last_alive_ms: Some(blue),
                kind: K::BlueScreen,
                stop_code: Some(0x116),
                params: vec!["0xffffc50d3a7e3010".into(), "0xfffff8065e1b6d40".into(), "0xffffffffc000009a".into(), "0x4".into()],
                during_sleep: false,
                dump: true,
            },
            Incident {
                logged_ms: stop + 4 * MIN,
                last_alive_ms: Some(stop),
                kind: K::SuddenStop,
                stop_code: None,
                params: vec![],
                during_sleep: false,
                dump: false,
            },
            Incident {
                logged_ms: sleep + 2 * MIN,
                last_alive_ms: None,
                kind: K::BlueScreen,
                stop_code: Some(0x9F),
                params: vec!["0x3".into(), "0xffffa50f2c1e8060".into(), "0xfffff8034d2a7850".into(), "0xffffa50f39b6a010".into()],
                during_sleep: true,
                dump: true,
            },
        ],
        unfinished_shutdowns: vec![local_at(5, 8, 2)],
        clues: vec![
            clue(blue - 6 * MIN, C::GraphicsReset, 3, Some("nvlddmkm")),
            clue(blue - 25 * MIN, C::Throttled, 1, None),
            clue(driver, C::DriverInstalled, 1, Some("NVIDIA GeForce RTX 4060 Laptop GPU NVIDIA 32.0.15.6094")),
            clue(stop - 8 * MIN, C::Throttled, 4, None),
            clue(local_at(15, 11, 20), C::HardwareCorrected, 2, None),
            clue(local_at(21, 9, 2), C::UpdateInstalled, 1, Some("2026-10 Cumulative Update for Windows 11 Version 24H2 for x64-based Systems (KB5066835)")),
        ],
        apps: crash_apps(),
    }
}

/// The simulated laptop's apps in trouble: one per kind of cause.
fn crash_apps() -> Vec<vigil_core::crashes::AppCrash> {
    use vigil_core::crashes::{AppCrash, AppFault, FaultKind as F};
    let now = now_ms();
    let crash =
        |ago: u64, version: &str, module: &str, own: bool, code: u32, uptime: u64| AppFault {
            at_ms: now.saturating_sub(ago),
            kind: Some(F::Crash),
            version: Some(version.into()),
            module: Some(module.into()),
            module_version: Some("10.0.26100.2454".into()),
            own_module: own,
            code: Some(code),
            uptime_secs: Some(uptime),
            ..Default::default()
        };
    let app = |exe: &str, faults: Vec<AppFault>| {
        let count = |k: F| faults.iter().filter(|f| f.kind() == k).count() as u32;
        AppCrash {
            app: exe.into(),
            crashes: count(F::Crash),
            hangs: count(F::Hang),
            start_failures: count(F::StartFailure),
            module: faults.iter().find_map(|f| f.module.clone()),
            last_ms: faults.iter().map(|f| f.at_ms).max().unwrap_or(0),
            faults,
        }
    };
    let teams = "24310.711.3237.1015";
    vec![
        app(
            "ms-teams.exe",
            vec![
                crash(2 * HOUR, teams, "KERNELBASE.dll", false, 0xC000_0409, 6),
                crash(9 * HOUR, teams, "KERNELBASE.dll", false, 0xC000_0409, 9),
                crash(
                    DAY + 3 * HOUR,
                    teams,
                    "KERNELBASE.dll",
                    false,
                    0xC000_0409,
                    5,
                ),
                crash(
                    2 * DAY + HOUR,
                    teams,
                    "KERNELBASE.dll",
                    false,
                    0xC000_0409,
                    4_200,
                ),
            ],
        ),
        app(
            "OUTLOOK.EXE",
            vec![
                crash(
                    5 * HOUR,
                    "16.0.18129.20158",
                    "SignatureAddin64.dll",
                    false,
                    0xC000_0005,
                    7_300,
                ),
                crash(
                    3 * DAY,
                    "16.0.18129.20158",
                    "SignatureAddin64.dll",
                    false,
                    0xC000_0005,
                    11_000,
                ),
                crash(
                    6 * DAY,
                    "16.0.18129.20158",
                    "SignatureAddin64.dll",
                    false,
                    0xC000_0005,
                    2_600,
                ),
                AppFault {
                    at_ms: now.saturating_sub(8 * DAY),
                    kind: Some(F::Hang),
                    version: Some("16.0.18129.20158".into()),
                    ..Default::default()
                },
            ],
        ),
        app(
            "Timesheet.exe",
            vec![
                AppFault {
                    dotnet: Some("System.IO.FileNotFoundException".into()),
                    ..crash(
                        26 * HOUR,
                        "2.1.0.0",
                        "KERNELBASE.dll",
                        false,
                        0xE043_4352,
                        3,
                    )
                },
                AppFault {
                    dotnet: Some("System.IO.FileNotFoundException".into()),
                    ..crash(
                        27 * HOUR,
                        "2.1.0.0",
                        "KERNELBASE.dll",
                        false,
                        0xE043_4352,
                        2,
                    )
                },
            ],
        ),
        app(
            "Code.exe",
            vec![crash(
                DAY + 2 * HOUR,
                "1.95.3",
                "nvoglv64.dll",
                false,
                0xC000_0005,
                5_400,
            )],
        ),
        app(
            "chrome.exe",
            vec![crash(
                4 * DAY,
                "131.0.6778.86",
                "nvoglv64.dll",
                false,
                0xC000_0005,
                20_000,
            )],
        ),
        app(
            "ReportViewer.exe",
            vec![AppFault {
                at_ms: now.saturating_sub(12 * DAY),
                kind: Some(F::StartFailure),
                missing: Some("VCRUNTIME140.dll".into()),
                ..Default::default()
            }],
        ),
    ]
}

/// The simulated laptop's software changes, as Vigil's journal would hold them.
pub fn app_changes(name: &str, _exe: &str) -> Vec<vigil_core::crashes::Change> {
    if name == "Microsoft Teams" {
        vec![(
            now_ms().saturating_sub(3 * DAY),
            tr!(
                "Microsoft Teams was updated to 24310.711.3237.1015",
                "Microsoft Teams a été mis à jour en 24310.711.3237.1015"
            )
            .into(),
        )]
    } else {
        Vec::new()
    }
}

/// What the simulated laptop measured before its crashes (only the latest:
/// Vigil wasn't running before the others).
pub fn crash_load(at: u64) -> Option<vigil_core::crashes::LoadBefore> {
    (now_ms().saturating_sub(at) < 3 * DAY).then(|| vigil_core::crashes::LoadBefore {
        last_ms: at,
        cpu_max: 96.0,
        memory_max: 78.0,
        commit_max: Some(64.0),
        apps: vec![
            ("Microsoft Teams".into(), 1730, 31.0),
            ("Google Chrome".into(), 2650, 12.0),
            ("Visual Studio Code".into(), 940, 18.0),
        ],
    })
}

pub fn crash_time(ms: u64) -> String {
    Local
        .timestamp_millis_opt(ms as i64)
        .single()
        .map(|d| d.format("%a %Y-%m-%d %H:%M").to_string())
        .unwrap_or_default()
}

pub fn crash_context() -> Vec<String> {
    vec![
        "Graphics: NVIDIA GeForce RTX 4060 Laptop GPU, 8.0 GB, 32.0.15.6094, 2024-09-12".into(),
        "Graphics: Intel(R) UHD Graphics, 128 MB, 31.0.101.5186, 2024-01-18".into(),
        "Health check, Disk [Good]: Healthy — The SSD is in good health.".into(),
        "Health check, Battery [Watch]: 74% — The battery holds 74% of its original capacity."
            .into(),
    ]
}

// ---------- Temperatures ----------

/// The simulated laptop's sensors: a busy processor, a graphics card with its
/// fan, an NVMe drive, the board's thermal zone and the battery. They drift a
/// little from one reading to the next, like real ones.
pub fn thermal_reading() -> vigil_core::thermal::Reading {
    use vigil_core::thermal::{Kind as K, Reading, Sensor, Source as S};
    let now = now_ms();
    let wobble = |base: f32, phase: u64| base + (((now / 15_000 + phase) % 7) as f32 - 3.0) * 0.6;
    let sensor = |id: &str, kind: K, label: &str, t: f32, source: S| Sensor {
        id: id.into(),
        kind,
        label: label.into(),
        celsius: t,
        warning: None,
        critical: None,
        fan_rpm: None,
        source,
    };
    Reading {
        at_ms: now,
        sensors: vec![
            sensor(
                "zone:TZ00",
                K::Machine,
                tr!("Thermal zone TZ00", "Zone thermique TZ00"),
                wobble(54.0, 0),
                S::ThermalZone,
            ),
            sensor(
                "lhm:/intelcpu/0/temperature/0",
                K::Cpu,
                "Intel Core i7-1365U (CPU Package)",
                wobble(81.0, 2),
                S::HardwareMonitor,
            ),
            Sensor {
                fan_rpm: Some(2150),
                ..sensor(
                    "gpu:NVIDIA RTX A500 Laptop GPU",
                    K::Gpu,
                    "NVIDIA RTX A500 Laptop GPU",
                    wobble(63.0, 4),
                    S::GraphicsDriver,
                )
            },
            Sensor {
                warning: Some(80.0),
                critical: Some(85.0),
                ..sensor(
                    "disk:0:SAMSUNG MZVL2512HCJQ",
                    K::Disk,
                    "SAMSUNG MZVL2512HCJQ-00BL7",
                    wobble(47.0, 1),
                    S::Disk,
                )
            },
            sensor(
                "lhm:/battery/0/temperature/0",
                K::Battery,
                "Battery (5B10W51876)",
                wobble(33.0, 3),
                S::HardwareMonitor,
            ),
        ],
        hardware_monitor: true,
    }
}
