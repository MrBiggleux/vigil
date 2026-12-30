//! Work the computer does on its own, in the background: Group Policy,
//! Configuration Manager or Intune deployments, silent installs, Windows
//! Update servicing, antivirus scans… On a work PC, IT often forces these at
//! any time of day, and they can slow everything down.
//!
//! Three layers:
//! - [`classify`]: for each process, is it background work, which activity,
//!   and which agent launched it (`powershell.exe` ← `AgentExecutor` ← Intune);
//! - [`BackgroundWatch`]: episodes, when that work takes a noticeable share of
//!   the processor or the disk for a while;
//! - plain-language names and explanations for each activity ([`Activity`]).
//!
//! The facts that need the operating system (session, account, visible
//! windows) come from [`crate::platform::process_facts`]; everything here is
//! pure and tested on synthetic snapshots.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::catalog;
use crate::format;
use crate::model::{AppGroup, Insight, ProcessInfo, Severity, Snapshot};

const MB: u64 = 1024 * 1024;

/// Background work is "noticeable" from this share of the whole processor…
pub const EPISODE_CPU: f32 = 25.0;
/// …or this much disk traffic (bytes/s)…
pub const EPISODE_DISK: u64 = 30 * MB;
/// …kept up for this long.
pub const EPISODE_START_MS: u64 = 30_000;
/// An episode ends after this long below the thresholds.
pub const EPISODE_END_MS: u64 = 60_000;
/// Longest gap between two ticks still counted as continuous time.
const MAX_TICK_MS: u64 = 5_000;
/// An app shows a managed activity only when that part of it is doing
/// something (else "Windows services" would always read "Group Policy").
const APP_ACTIVE_CPU: f32 = 1.0;
const APP_ACTIVE_DISK: u64 = MB;

// ---------------------------------------------------------------- activities

/// What a background process is doing, in a word.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Activity {
    GroupPolicy,
    ConfigManager,
    Intune,
    Installer,
    WindowsUpdate,
    Defender,
    Office,
    Updater,
    SecurityAgent,
    Telemetry,
    DotNet,
    Indexing,
    Script,
    /// Any other service or system process: background, but nothing forced.
    Service,
}

impl Activity {
    /// Maintenance or work imposed by IT / Windows, as opposed to an ordinary service.
    pub fn is_managed(self) -> bool {
        self != Activity::Service
    }

    /// Agents that launch other programs (scripts, installers) on their own.
    fn is_agent(self) -> bool {
        matches!(
            self,
            Activity::GroupPolicy
                | Activity::ConfigManager
                | Activity::Intune
                | Activity::WindowsUpdate
                | Activity::Office
                | Activity::Updater
                | Activity::SecurityAgent
        )
    }

    /// Stable key, as serialized ("configManager").
    pub fn key(self) -> &'static str {
        match self {
            Activity::GroupPolicy => "groupPolicy",
            Activity::ConfigManager => "configManager",
            Activity::Intune => "intune",
            Activity::Installer => "installer",
            Activity::WindowsUpdate => "windowsUpdate",
            Activity::Defender => "defender",
            Activity::Office => "office",
            Activity::Updater => "updater",
            Activity::SecurityAgent => "securityAgent",
            Activity::Telemetry => "telemetry",
            Activity::DotNet => "dotNet",
            Activity::Indexing => "indexing",
            Activity::Script => "script",
            Activity::Service => "service",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        ALL.iter().copied().find(|a| a.key() == key)
    }

    /// Plain name, in the current language.
    pub fn name(self) -> &'static str {
        use crate::tr;
        match self {
            Activity::GroupPolicy => tr!("Group Policy", "Stratégies de groupe"),
            Activity::ConfigManager => "Configuration Manager",
            Activity::Intune => "Microsoft Intune",
            Activity::Installer => tr!("Silent installation", "Installation silencieuse"),
            Activity::WindowsUpdate => "Windows Update",
            Activity::Defender => tr!("Antivirus scan", "Analyse antivirus"),
            Activity::Office => tr!("Office update", "Mise à jour d'Office"),
            Activity::Updater => tr!("App updater", "Mise à jour d'application"),
            Activity::SecurityAgent => tr!(
                "Security or inventory agent",
                "Agent de sécurité ou d'inventaire"
            ),
            Activity::Telemetry => tr!("Windows telemetry", "Télémétrie Windows"),
            Activity::DotNet => tr!(".NET optimisation", "Optimisation .NET"),
            Activity::Indexing => tr!("Search indexing", "Indexation de la recherche"),
            Activity::Script => tr!("Background script", "Script en arrière-plan"),
            Activity::Service => tr!("Background service", "Service en arrière-plan"),
        }
    }

    /// What it means, in one sentence.
    pub fn explain(self) -> &'static str {
        use crate::tr;
        match self {
            Activity::GroupPolicy => tr!(
                "Windows applies the rules set by your IT department: security settings, scripts, network drives.",
                "Windows applique les règles définies par le service informatique\u{202f}: réglages de sécurité, scripts, lecteurs réseau."
            ),
            Activity::ConfigManager => tr!(
                "IT's management agent: it installs apps and updates, runs scripts and checks the PC's compliance.",
                "L'agent de gestion du service informatique\u{202f}: il installe des applications et des mises à jour, lance des scripts et vérifie la conformité du PC."
            ),
            Activity::Intune => tr!(
                "IT's cloud management: it deploys apps, scripts and settings to the PC.",
                "La gestion à distance du service informatique\u{202f}: elle déploie applications, scripts et réglages sur le PC."
            ),
            Activity::Installer => tr!(
                "An app is being installed or updated without a window (Windows Installer).",
                "Une application est installée ou mise à jour sans fenêtre (Windows Installer)."
            ),
            Activity::WindowsUpdate => tr!(
                "Windows prepares or installs updates: unpacking, checking and optimising files.",
                "Windows prépare ou installe des mises à jour\u{202f}: décompression, vérification et optimisation des fichiers."
            ),
            Activity::Defender => tr!(
                "Microsoft Defender checks files for threats, sometimes a full scan planned by IT.",
                "Microsoft Defender vérifie les fichiers, parfois une analyse complète planifiée par le service informatique."
            ),
            Activity::Office => tr!(
                "Microsoft 365 / Office downloads and applies its updates.",
                "Microsoft 365 / Office télécharge et applique ses mises à jour."
            ),
            Activity::Updater => tr!(
                "An app's own updater (browser, meeting app…) checks for or installs a new version.",
                "Le programme de mise à jour d'une application (navigateur, visioconférence…) cherche ou installe une nouvelle version."
            ),
            Activity::SecurityAgent => tr!(
                "Software installed by IT to protect or inventory the PC.",
                "Un logiciel installé par le service informatique pour protéger ou inventorier le PC."
            ),
            Activity::Telemetry => tr!(
                "Windows gathers compatibility and usage data for Microsoft.",
                "Windows rassemble des données de compatibilité et d'utilisation pour Microsoft."
            ),
            Activity::DotNet => tr!(
                "After an update, Windows pre-compiles .NET programs so they start faster.",
                "Après une mise à jour, Windows précompile les programmes .NET pour qu'ils démarrent plus vite."
            ),
            Activity::Indexing => tr!(
                "Windows indexes files and e-mails so searching them is instant.",
                "Windows indexe les fichiers et les e-mails pour que la recherche soit instantanée."
            ),
            Activity::Script => tr!(
                "A script runs without a window: a scheduled task, an app, or your IT department started it.",
                "Un script tourne sans fenêtre\u{202f}: une tâche planifiée, une application ou le service informatique l'a lancé."
            ),
            Activity::Service => tr!(
                "A Windows or app service: it runs without a window, outside your session.",
                "Un service de Windows ou d'une application\u{202f}: il tourne sans fenêtre, hors de votre session."
            ),
        }
    }
}

const ALL: [Activity; 14] = [
    Activity::GroupPolicy,
    Activity::ConfigManager,
    Activity::Intune,
    Activity::Installer,
    Activity::WindowsUpdate,
    Activity::Defender,
    Activity::Office,
    Activity::Updater,
    Activity::SecurityAgent,
    Activity::Telemetry,
    Activity::DotNet,
    Activity::Indexing,
    Activity::Script,
    Activity::Service,
];

/// Executables matched exactly (lowercase, without `.exe`).
const NAMES: &[(&str, Activity)] = &[
    ("gpupdate", Activity::GroupPolicy),
    ("gpscript", Activity::GroupPolicy),
    ("ccmexec", Activity::ConfigManager),
    ("ccmeval", Activity::ConfigManager),
    ("ccmrestart", Activity::ConfigManager),
    ("ccmsetup", Activity::ConfigManager),
    ("ccmrepair", Activity::ConfigManager),
    ("tsmanager", Activity::ConfigManager),
    ("scclient", Activity::ConfigManager),
    ("intunemanagementextension", Activity::Intune),
    ("agentexecutor", Activity::Intune),
    ("omadmclient", Activity::Intune),
    ("deviceenroller", Activity::Intune),
    (
        "microsoft.management.services.intunewindowsagent",
        Activity::Intune,
    ),
    ("msiexec", Activity::Installer),
    ("tiworker", Activity::WindowsUpdate),
    ("trustedinstaller", Activity::WindowsUpdate),
    ("mousocoreworker", Activity::WindowsUpdate),
    ("usocoreworker", Activity::WindowsUpdate),
    ("usoclient", Activity::WindowsUpdate),
    ("wuauclt", Activity::WindowsUpdate),
    ("sihclient", Activity::WindowsUpdate),
    ("waasmedicagent", Activity::WindowsUpdate),
    ("setuphost", Activity::WindowsUpdate),
    ("dismhost", Activity::WindowsUpdate),
    ("windows10upgraderapp", Activity::WindowsUpdate),
    ("msmpeng", Activity::Defender),
    ("mpcmdrun", Activity::Defender),
    ("nissrv", Activity::Defender),
    ("mpdefendercoreservice", Activity::Defender),
    ("officeclicktorun", Activity::Office),
    ("officec2rclient", Activity::Office),
    ("googleupdate", Activity::Updater),
    ("microsoftedgeupdate", Activity::Updater),
    ("msedgeupdate", Activity::Updater),
    ("compattelrunner", Activity::Telemetry),
    ("devicecensus", Activity::Telemetry),
    ("aggregatorhost", Activity::Telemetry),
    ("mscorsvw", Activity::DotNet),
    ("ngen", Activity::DotNet),
    ("ngentask", Activity::DotNet),
    ("searchindexer", Activity::Indexing),
    ("searchprotocolhost", Activity::Indexing),
    ("searchfilterhost", Activity::Indexing),
    ("besclient", Activity::SecurityAgent),
    ("csfalconservice", Activity::SecurityAgent),
    ("csfalconcontainer", Activity::SecurityAgent),
    ("cyserver", Activity::SecurityAgent),
    ("dcagentservice", Activity::SecurityAgent),
    ("ccsvchst", Activity::SecurityAgent),
    ("mcshield", Activity::SecurityAgent),
];

/// Security and inventory agents, by the start of their executable name.
const AGENT_PREFIXES: &[&str] = &[
    "tanium",
    "qualys",
    "sentinel",
    "nxt",
    "stagent",
    "zsa",
    "cylance",
    "sophos",
    "mfe",
    "ivanti",
    "elastic-agent",
];

/// Interpreters: a script when they run in the background (`scripts` tells
/// when they do in the person's own session).
const SCRIPTS: &[&str] = &["powershell", "pwsh", "cmd", "wscript", "cscript", "mshta"];

/// The agent an executable (lowercase name without `.exe`) belongs to, when it
/// is one that launches scripts and installers on its own.
pub(crate) fn agent_named(name: &str, command_line: &str) -> Option<Activity> {
    by_name(name, command_line).filter(|a| a.is_agent())
}

/// The security or management agent an executable belongs to (lowercase
/// name without `.exe`), for refusing to remove its service.
pub fn managed_agent(exe_stem: &str) -> Option<Activity> {
    match by_name(&exe_stem.to_lowercase(), "")? {
        a @ (Activity::ConfigManager
        | Activity::Intune
        | Activity::Defender
        | Activity::SecurityAgent
        | Activity::GroupPolicy) => Some(a),
        _ => None,
    }
}

fn by_name(name: &str, command_line: &str) -> Option<Activity> {
    if let Some(&(_, a)) = NAMES.iter().find(|(n, _)| *n == name) {
        return Some(a);
    }
    if AGENT_PREFIXES.iter().any(|p| name.starts_with(p)) {
        return Some(Activity::SecurityAgent);
    }
    // The service host running Group Policy (one service per host on recent Windows).
    if name == "svchost" && command_line.to_lowercase().contains("-s gpsvc") {
        return Some(Activity::GroupPolicy);
    }
    None
}

fn looks_like_installer(name: &str) -> bool {
    name.starts_with("setup") || name.starts_with("install") || name.starts_with("unins")
}

// ---------------------------------------------------------------- facts

/// Who a process runs as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Account {
    System,
    LocalService,
    NetworkService,
    /// The signed-in person (or another person).
    User,
    /// Could not be read (often: a protected or system process).
    #[default]
    Unknown,
}

/// What the operating system says about a process.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ProcFacts {
    /// Windows session; 0 is where services run.
    pub session: Option<u32>,
    pub account: Account,
    /// Owns a visible top-level window.
    pub window: bool,
}

impl ProcFacts {
    /// Runs outside the person's session, or as a service account.
    pub(crate) fn outside_user(&self) -> bool {
        self.session == Some(0)
            || matches!(
                self.account,
                Account::System | Account::LocalService | Account::NetworkService
            )
    }
}

/// A background process or app: its activity, and the agent that launched it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Background {
    pub activity: Activity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via: Option<Activity>,
}

impl Background {
    pub fn is_managed(&self) -> bool {
        self.activity.is_managed()
    }

    /// "Configuration Manager → Silent installation" or just "Windows Update".
    pub fn label(&self) -> String {
        match self.via {
            Some(v) if v != self.activity => format!("{} → {}", v.name(), self.activity.name()),
            _ => self.activity.name().to_owned(),
        }
    }
}

// ---------------------------------------------------------------- classification

/// Marks the background processes of a snapshot's process list (before they
/// are grouped into apps). `facts` gives, per PID, what the OS said.
pub fn classify(processes: &mut [ProcessInfo], facts: &HashMap<u32, ProcFacts>) {
    let index: HashMap<u32, usize> = processes
        .iter()
        .enumerate()
        .map(|(i, p)| (p.pid, i))
        .collect();
    let names: Vec<String> = processes
        .iter()
        .map(|p| catalog::normalize(&p.name))
        .collect();
    let own: Vec<Option<Activity>> = processes
        .iter()
        .zip(&names)
        .map(|(p, n)| by_name(n, &p.command_line))
        .collect();

    let views: Vec<crate::scripts::Proc<'_>> = processes
        .iter()
        .map(|p| crate::scripts::Proc {
            pid: p.pid,
            parent: p.parent_pid,
            started_at: p.started_at,
            name: &p.name,
            command_line: &p.command_line,
            facts: facts.get(&p.pid).copied().unwrap_or_default(),
        })
        .collect();
    let me = std::process::id();
    let is_script = |i: usize| crate::scripts::background_script(i, &views, &index, me).is_some();

    // The nearest ancestor that is an agent (a recycled PID is not an ancestor).
    let agent_above = |i: usize| -> Option<Activity> {
        let mut current = i;
        for _ in 0..32 {
            let child = &processes[current];
            let parent = child.parent_pid.and_then(|pp| index.get(&pp).copied())?;
            let p = &processes[parent];
            if p.pid == child.pid || p.started_at > child.started_at {
                return None;
            }
            if let Some(a) = own[parent].filter(|a| a.is_agent()) {
                return Some(a);
            }
            current = parent;
        }
        None
    };

    let mut result: Vec<Option<Background>> = vec![None; processes.len()];
    for i in 0..processes.len() {
        let f = facts.get(&processes[i].pid).copied().unwrap_or_default();
        let via = agent_above(i);
        let name = names[i].as_str();
        result[i] = if let Some(a) = own[i] {
            // A known activity, unless the person opened it (a window in their session).
            if f.window && !f.outside_user() && matches!(a, Activity::Installer) {
                None
            } else {
                Some(Background {
                    activity: a,
                    via: via.filter(|v| *v != a),
                })
            }
        } else if SCRIPTS.contains(&name) {
            (via.is_some() || f.outside_user() || is_script(i)).then_some(Background {
                activity: Activity::Script,
                via,
            })
        } else if is_script(i) {
            // Python with a script and no window.
            Some(Background {
                activity: Activity::Script,
                via,
            })
        } else if looks_like_installer(name) && (via.is_some() || f.outside_user()) {
            Some(Background {
                activity: Activity::Installer,
                via,
            })
        } else if name.contains("updat") && !f.window {
            Some(Background {
                activity: Activity::Updater,
                via,
            })
        } else if let Some(v) = via.filter(|_| !f.window) {
            // Something an agent started without a window is part of its work.
            Some(Background {
                activity: v,
                via: None,
            })
        } else if f.outside_user() {
            Some(Background {
                activity: Activity::Service,
                via: None,
            })
        } else {
            None
        };
    }

    // Windows Installer runs the actual install in its own service process:
    // credit the agent that asked for it when one of its installers shows it.
    let installer_via = result
        .iter()
        .flatten()
        .find(|b| b.activity == Activity::Installer && b.via.is_some())
        .and_then(|b| b.via);
    for (p, b) in processes.iter_mut().zip(result) {
        p.background = b.map(|mut b| {
            if b.activity == Activity::Installer && b.via.is_none() {
                b.via = installer_via;
            }
            b
        });
    }
}

/// The background label of an app: the managed activity that is busy in it,
/// else "background service" when all of it runs in the background.
pub fn app_background(processes: &[ProcessInfo]) -> Option<Background> {
    let busy =
        |p: &ProcessInfo| p.cpu >= APP_ACTIVE_CPU || p.disk_read + p.disk_write >= APP_ACTIVE_DISK;
    let managed: Vec<&ProcessInfo> = processes
        .iter()
        .filter(|p| p.background.is_some_and(|b| b.is_managed()))
        .collect();
    let all_background = processes.iter().all(|p| p.background.is_some());
    // Mixed apps (svchost hosts dozens of services) only take the label while
    // the managed part works; an app made only of it always does.
    let candidates: Vec<&&ProcessInfo> = if all_background && managed.len() == processes.len() {
        managed.iter().collect()
    } else {
        managed.iter().filter(|p| busy(p)).collect()
    };
    if let Some(top) = candidates
        .into_iter()
        .max_by(|a, b| weight(a).total_cmp(&weight(b)))
    {
        return top.background;
    }
    all_background.then_some(Background {
        activity: Activity::Service,
        via: None,
    })
}

/// How much a process weighs in "slowing the PC down": processor share plus
/// disk traffic scaled so that the two thresholds weigh the same.
fn weight(p: &ProcessInfo) -> f64 {
    p.cpu as f64 + (p.disk_read + p.disk_write) as f64 * EPISODE_CPU as f64 / EPISODE_DISK as f64
}

// ---------------------------------------------------------------- live view

/// Background work right now, sent with every report.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundView {
    /// Managed / forced work: processor %, disk bytes/s.
    pub cpu: f32,
    pub disk: u64,
    /// Ordinary background services.
    pub service_cpu: f32,
    pub service_disk: u64,
    /// The busiest managed activity right now.
    pub main: Option<Background>,
    /// The episode in progress.
    pub episode: Option<RunningEpisode>,
    /// Episodes that ended at this tick (usually none): the app turns each
    /// into one Activity event.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ended: Vec<BgEpisode>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RunningEpisode {
    pub from: u64,
    pub main: Background,
    /// Example of the chain, e.g. "msiexec.exe".
    pub process: String,
    pub cpu: f32,
    pub disk: u64,
}

/// A finished episode of background work.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BgEpisode {
    pub from: u64,
    pub to: u64,
    pub main: Background,
    pub process: String,
    pub avg_cpu: f32,
    pub peak_cpu: f32,
    pub avg_disk: u64,
    pub peak_disk: u64,
    /// Other activities that took part, busiest first.
    pub others: Vec<Activity>,
}

/// Per-tick totals of background work.
#[derive(Debug, Default)]
struct Totals {
    cpu: f32,
    disk: u64,
    service_cpu: f32,
    service_disk: u64,
    /// Weight and an example process per (activity, via).
    by: HashMap<Background, (f64, String, f64)>,
}

fn totals(snap: &Snapshot) -> Totals {
    let mut t = Totals::default();
    for p in snap.apps.iter().flat_map(|a| &a.processes) {
        let Some(b) = p.background else { continue };
        let disk = p.disk_read + p.disk_write;
        if b.is_managed() {
            t.cpu += p.cpu;
            t.disk += disk;
            let w = weight(p);
            let e = t.by.entry(b).or_insert((0.0, String::new(), -1.0));
            e.0 += w;
            if w > e.2 {
                e.1 = p.name.clone();
                e.2 = w;
            }
        } else {
            t.service_cpu += p.cpu;
            t.service_disk += disk;
        }
    }
    t.cpu = t.cpu.min(100.0);
    t.service_cpu = t.service_cpu.min(100.0);
    t
}

impl Totals {
    fn main(&self) -> Option<(Background, String)> {
        self.by
            .iter()
            .filter(|(_, (w, _, _))| *w > 0.0)
            .max_by(|a, b| a.1 .0.total_cmp(&b.1 .0))
            .map(|(b, (_, name, _))| (*b, name.clone()))
    }
}

struct Running {
    from: u64,
    last_loud: u64,
    last_tick: u64,
    time_ms: f64,
    cpu_ms: f64,
    disk_ms: f64,
    peak_cpu: f32,
    peak_disk: u64,
    by: HashMap<Background, (f64, String)>,
}

impl Running {
    fn main(&self) -> (Background, String) {
        self.by
            .iter()
            .max_by(|a, b| a.1 .0.total_cmp(&b.1 .0))
            .map(|(b, (_, n))| (*b, n.clone()))
            .unwrap_or((
                Background {
                    activity: Activity::Service,
                    via: None,
                },
                String::new(),
            ))
    }

    fn finish(self) -> BgEpisode {
        let (main, process) = self.main();
        let mut others: Vec<(Activity, f64)> = Vec::new();
        for (b, (w, _)) in &self.by {
            if b.activity == main.activity {
                continue;
            }
            match others.iter_mut().find(|(a, _)| *a == b.activity) {
                Some(o) => o.1 += w,
                None => others.push((b.activity, *w)),
            }
        }
        others.sort_by(|a, b| b.1.total_cmp(&a.1));
        let time = self.time_ms.max(1.0);
        BgEpisode {
            from: self.from,
            to: self.last_loud,
            main,
            process,
            avg_cpu: (self.cpu_ms / time) as f32,
            peak_cpu: self.peak_cpu,
            avg_disk: (self.disk_ms / time) as u64,
            peak_disk: self.peak_disk,
            others: others.into_iter().take(3).map(|(a, _)| a).collect(),
        }
    }
}

/// Follows background work from tick to tick and cuts it into episodes.
#[derive(Default)]
pub struct BackgroundWatch {
    loud_since: Option<u64>,
    running: Option<Running>,
    view: BackgroundView,
}

impl BackgroundWatch {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn observe(&mut self, snap: &Snapshot) {
        let now = snap.timestamp_ms;
        let t = totals(snap);
        let loud = t.cpu >= EPISODE_CPU || t.disk >= EPISODE_DISK;
        let mut ended = Vec::new();

        if let Some(r) = &mut self.running {
            let dt = now.saturating_sub(r.last_tick).min(MAX_TICK_MS) as f64;
            r.last_tick = now;
            r.time_ms += dt;
            r.cpu_ms += t.cpu as f64 * dt;
            r.disk_ms += t.disk as f64 * dt;
            r.peak_cpu = r.peak_cpu.max(t.cpu);
            r.peak_disk = r.peak_disk.max(t.disk);
            for (b, (w, name, _)) in &t.by {
                let e = r.by.entry(*b).or_insert((0.0, name.clone()));
                e.0 += w * dt;
            }
            if loud {
                r.last_loud = now;
            } else if now.saturating_sub(r.last_loud) >= EPISODE_END_MS {
                ended.push(self.running.take().expect("running").finish());
                self.loud_since = None;
            }
        } else if loud {
            let since = *self.loud_since.get_or_insert(now);
            if now.saturating_sub(since) >= EPISODE_START_MS {
                self.running = Some(Running {
                    from: since,
                    last_loud: now,
                    last_tick: now,
                    time_ms: 0.0,
                    cpu_ms: 0.0,
                    disk_ms: 0.0,
                    peak_cpu: t.cpu,
                    peak_disk: t.disk,
                    by: t
                        .by
                        .iter()
                        .map(|(b, (w, n, _))| (*b, (*w, n.clone())))
                        .collect(),
                });
            }
        } else {
            self.loud_since = None;
        }

        let main = t.main();
        self.view = BackgroundView {
            cpu: t.cpu,
            disk: t.disk,
            service_cpu: t.service_cpu,
            service_disk: t.service_disk,
            main: main.as_ref().map(|(b, _)| *b),
            episode: self.running.as_ref().map(|r| {
                let (main, process) = r.main();
                RunningEpisode {
                    from: r.from,
                    main,
                    process,
                    cpu: t.cpu,
                    disk: t.disk,
                }
            }),
            ended,
        };
    }

    pub fn view(&self) -> &BackgroundView {
        &self.view
    }

    /// Takes the view for the report (the ended episodes are handed over once).
    pub fn take_view(&mut self) -> BackgroundView {
        let v = self.view.clone();
        self.view.ended.clear();
        v
    }

    /// The live insight while an episode runs.
    pub fn insight(&self, now: u64) -> Option<Insight> {
        let ep = self.view.episode.as_ref()?;
        let what = ep.main.label();
        let since = duration_text(now.saturating_sub(ep.from));
        let figures = figures_text(ep.cpu, ep.disk);
        let advice = match ep.main.activity {
            Activity::Defender => crate::tr!(
                "A scan is normal now and then. If it always lands during working hours, IT can schedule it at night.",
                "Une analyse de temps en temps est normale. Si elle tombe toujours en pleine journée, le service informatique peut la planifier la nuit."
            ),
            Activity::Indexing | Activity::DotNet | Activity::Telemetry => crate::tr!(
                "Windows does this on its own; it usually stops after a few minutes.",
                "Windows le fait de lui-même\u{202f}; cela s'arrête en général au bout de quelques minutes."
            ),
            _ => crate::tr!(
                "It is started by IT or by Windows: you usually can't stop it. If it keeps happening during working hours, tell IT (the weekly report sums it up).",
                "Elle est lancée par le service informatique ou par Windows\u{202f}: vous ne pouvez en général pas l'arrêter. Si cela revient souvent aux heures de travail, signalez-le au service informatique (le bilan de la semaine le résume)."
            ),
        };
        Some(Insight {
            id: INSIGHT_ID.into(),
            severity: Severity::Warning,
            title: crate::tr!(
                format!(
                    "Background work is slowing the PC: {}",
                    ep.main.activity.name()
                ),
                format!(
                    "Une tâche en arrière-plan ralentit le PC\u{a0}: {}",
                    ep.main.activity.name()
                )
            ),
            detail: crate::tr!(
                format!(
                    "{what} ({}) has been using {figures} for {since}. {}",
                    ep.process,
                    ep.main.activity.explain()
                ),
                format!(
                    "{what} ({}) utilise {figures} depuis {since}. {}",
                    ep.process,
                    ep.main.activity.explain()
                )
            ),
            suggestion: Some(advice.to_owned()),
            app_key: None,
        })
    }
}

/// Insight id of the episode in progress. The Activity journal doesn't
/// announce it: the episode gets one event of its own when it ends.
pub const INSIGHT_ID: &str = "bg-load";
/// Subject of an episode's Activity event: `bg-episode:<activity>:<duration ms>`.
pub const EVENT_PREFIX: &str = "bg-episode:";

/// "38 % of the processor and 90 MB/s of disk".
pub fn figures_text(cpu: f32, disk: u64) -> String {
    let cpu_part = (cpu >= 5.0).then(|| {
        crate::tr!(
            format!("{} of the processor", format::pct(cpu as f64)),
            format!("{} du processeur", format::pct(cpu as f64))
        )
    });
    let disk_part = (disk >= MB).then(|| {
        crate::tr!(
            format!("{}/s of disk", format::bytes(disk)),
            format!("{}/s de disque", format::bytes(disk))
        )
    });
    match (cpu_part, disk_part) {
        (Some(c), Some(d)) => crate::tr!(format!("{c} and {d}"), format!("{c} et {d}")),
        (Some(c), None) => c,
        (None, Some(d)) => d,
        (None, None) => crate::tr!("few resources", "peu de ressources").to_owned(),
    }
}

/// "3 min", "1 h 05".
pub fn duration_text(ms: u64) -> String {
    let s = ms / 1000;
    if s < 60 {
        return format!("{s}\u{a0}s");
    }
    let minutes = (ms as f64 / 60_000.0).round() as u64;
    if minutes < 60 {
        format!("{minutes}\u{a0}min")
    } else {
        format!("{}\u{a0}h\u{a0}{:02}", minutes / 60, minutes % 60)
    }
}

/// The Activity event of a finished episode: (title, body, subject).
pub fn episode_event(ep: &BgEpisode) -> (String, String, String) {
    let duration = ep.to.saturating_sub(ep.from);
    let title = crate::tr!(
        format!(
            "Background work: {} ({})",
            ep.main.activity.name(),
            duration_text(duration)
        ),
        format!(
            "Tâche en arrière-plan\u{a0}: {} ({})",
            ep.main.activity.name(),
            duration_text(duration)
        )
    );
    let mut body = crate::tr!(
        format!(
            "{} ({}) ran for {}: {} on average, peaks at {}.",
            ep.main.label(),
            ep.process,
            duration_text(duration),
            figures_text(ep.avg_cpu, ep.avg_disk),
            figures_text(ep.peak_cpu, ep.peak_disk)
        ),
        format!(
            "{} ({}) a tourné {}\u{a0}: {} en moyenne, avec des pointes à {}.",
            ep.main.label(),
            ep.process,
            duration_text(duration),
            figures_text(ep.avg_cpu, ep.avg_disk),
            figures_text(ep.peak_cpu, ep.peak_disk)
        )
    );
    if !ep.others.is_empty() {
        let names: Vec<String> = ep.others.iter().map(|a| a.name().to_owned()).collect();
        let list = format::list(&names);
        body.push_str(&crate::tr!(
            format!(" Also busy: {list}."),
            format!(" Également actif\u{a0}: {list}.")
        ));
    }
    body.push_str("\n\n");
    body.push_str(ep.main.activity.explain());
    let subject = format!("{EVENT_PREFIX}{}:{duration}", ep.main.activity.key());
    (title, body, subject)
}

/// Reads an episode event's subject back: (activity, duration ms).
pub fn parse_subject(subject: &str) -> Option<(Activity, u64)> {
    let rest = subject.strip_prefix(EVENT_PREFIX)?;
    let (key, ms) = rest.split_once(':')?;
    Some((Activity::from_key(key)?, ms.parse().ok()?))
}

/// Sets each app's background label from its processes.
pub fn label_apps(apps: &mut [AppGroup]) {
    for app in apps {
        app.background = app_background(&app.processes);
    }
}

// ---------------------------------------------------------------- Group Policy log

/// One Group Policy processing run, from the GroupPolicy/Operational log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyRun {
    pub record_id: u64,
    /// When it ended, Unix ms.
    pub at_ms: u64,
    pub seconds: u64,
    /// Computer policy (else: user policy).
    pub machine: bool,
}

/// Runs shorter than this are not worth an event.
pub const POLICY_MIN_SECONDS: u64 = 30;

/// Parses `wevtutil qe … /f:xml` output: the "Completed … policy processing"
/// events (8000–8007) with their duration.
pub fn parse_policy_runs(xml: &str) -> Vec<PolicyRun> {
    let mut out = Vec::new();
    for ev in xml.split("<Event ").skip(1) {
        let Some(id) = tag(ev, "EventID").and_then(|v| v.parse::<u32>().ok()) else {
            continue;
        };
        if !(8000..=8007).contains(&id) {
            continue;
        }
        let Some(record_id) = tag(ev, "EventRecordID").and_then(|v| v.parse().ok()) else {
            continue;
        };
        let Some(at_ms) = attr(ev, "TimeCreated", "SystemTime").and_then(|t| parse_time(&t)) else {
            continue;
        };
        let seconds = data(ev, "PolicyElaspedTimeInSeconds")
            .or_else(|| data(ev, "PolicyElapsedTimeInSeconds"))
            .and_then(|v| v.trim().parse::<u64>().ok());
        let Some(seconds) = seconds else { continue };
        let machine = data(ev, "IsMachine")
            .map(|v| v.trim() == "1" || v.trim().eq_ignore_ascii_case("true"))
            .unwrap_or(matches!(id, 8000 | 8002 | 8004 | 8006));
        out.push(PolicyRun {
            record_id,
            at_ms,
            seconds,
            machine,
        });
    }
    out.sort_by_key(|r| r.record_id);
    out
}

fn tag(xml: &str, name: &str) -> Option<String> {
    let open = xml.find(&format!("<{name}"))?;
    let rest = &xml[open..];
    let start = rest.find('>')? + 1;
    let end = rest.find(&format!("</{name}>"))?;
    (start <= end).then(|| rest[start..end].trim().to_owned())
}

fn attr(xml: &str, element: &str, name: &str) -> Option<String> {
    let open = xml.find(&format!("<{element}"))?;
    let rest = &xml[open..];
    let close = rest.find('>')?;
    let head = &rest[..close];
    let key = format!("{name}='");
    let key2 = format!("{name}=\"");
    let (pos, q) = head
        .find(&key)
        .map(|p| (p + key.len(), '\''))
        .or_else(|| head.find(&key2).map(|p| (p + key2.len(), '"')))?;
    let end = head[pos..].find(q)?;
    Some(head[pos..pos + end].to_owned())
}

fn data(xml: &str, name: &str) -> Option<String> {
    let key1 = format!("<Data Name='{name}'>");
    let key2 = format!("<Data Name=\"{name}\">");
    let pos = xml
        .find(&key1)
        .map(|p| p + key1.len())
        .or_else(|| xml.find(&key2).map(|p| p + key2.len()))?;
    let end = xml[pos..].find("</Data>")?;
    Some(xml[pos..pos + end].to_owned())
}

/// "2026-11-09T10:42:13.1234567Z" → Unix ms (UTC).
fn parse_time(s: &str) -> Option<u64> {
    let s = s.trim().trim_end_matches('Z');
    let (date, time) = s.split_once('T')?;
    let mut d = date.split('-').map(|v| v.parse::<i64>().ok());
    let (y, m, day) = (d.next()??, d.next()??, d.next()??);
    let mut t = time.split(':');
    let h: i64 = t.next()?.parse().ok()?;
    let min: i64 = t.next()?.parse().ok()?;
    let sec: f64 = t.next()?.parse().ok()?;
    // days_from_civil (Howard Hinnant).
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let ms = ((days * 86_400 + h * 3600 + min * 60) as f64 + sec) * 1000.0;
    (ms >= 0.0).then_some(ms as u64)
}

/// The Group Policy runs of the last two days, newest last. `None` when the
/// log can't be read (not Windows, or access refused).
#[cfg(windows)]
pub fn group_policy_runs() -> Option<Vec<PolicyRun>> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("wevtutil")
        .args([
            "qe",
            "Microsoft-Windows-GroupPolicy/Operational",
            "/q:*[System[(EventID>=8000 and EventID<=8007) and TimeCreated[timediff(@SystemTime) <= 172800000]]]",
            "/f:xml",
            "/c:200",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| parse_policy_runs(&String::from_utf8_lossy(&out.stdout)))
}

#[cfg(not(windows))]
pub fn group_policy_runs() -> Option<Vec<PolicyRun>> {
    None
}

/// The Activity event of a long policy run: (title, body).
pub fn policy_event(run: &PolicyRun) -> (String, String) {
    let d = duration_text(run.seconds * 1000);
    let scope = if run.machine {
        crate::tr!("computer", "ordinateur")
    } else {
        crate::tr!("user", "utilisateur")
    };
    (
        crate::tr!(
            format!("Group Policy applied: {d}"),
            format!("Application des stratégies de groupe\u{a0}: {d}")
        ),
        crate::tr!(
            format!(
                "Windows spent {d} applying the {scope} policies set by IT. {}",
                Activity::GroupPolicy.explain()
            ),
            format!(
                "Windows a mis {d} à appliquer les stratégies {scope} du service informatique. {}",
                Activity::GroupPolicy.explain()
            )
        ),
    )
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;

    fn proc(pid: u32, parent: Option<u32>, name: &str, cpu: f32) -> ProcessInfo {
        ProcessInfo {
            pid,
            parent_pid: parent,
            name: name.into(),
            exe: None,
            cpu,
            memory: 50 * MB,
            working_set: 50 * MB,
            virtual_memory: 50 * MB,
            disk_read: 0,
            disk_write: 0,
            net: NetUsage::default(),
            run_time_secs: 60,
            started_at: pid as u64,
            command_line: "".into(),
            depth: 0,
            background: None,
        }
    }

    fn service() -> ProcFacts {
        ProcFacts {
            session: Some(0),
            account: Account::System,
            window: false,
        }
    }

    fn user(window: bool) -> ProcFacts {
        ProcFacts {
            session: Some(1),
            account: Account::User,
            window,
        }
    }

    fn bg(p: &ProcessInfo) -> Option<(Activity, Option<Activity>)> {
        p.background.map(|b| (b.activity, b.via))
    }

    #[test]
    fn follows_the_launcher_chain() {
        let mut ps = vec![
            proc(10, Some(4), "services.exe", 0.0),
            proc(20, Some(10), "IntuneManagementExtension.exe", 1.0),
            proc(30, Some(20), "AgentExecutor.exe", 1.0),
            proc(40, Some(30), "powershell.exe", 20.0),
            proc(50, Some(40), "random-tool.exe", 5.0),
            proc(60, Some(1), "explorer.exe", 0.0),
            proc(70, Some(60), "powershell.exe", 3.0),
        ];
        let facts: HashMap<u32, ProcFacts> = [
            (10, service()),
            (20, service()),
            (30, service()),
            (40, service()),
            (50, service()),
            (60, user(true)),
            (70, user(true)),
        ]
        .into();
        classify(&mut ps, &facts);
        assert_eq!(bg(&ps[1]), Some((Activity::Intune, None)));
        // AgentExecutor is Intune itself: no "Intune → Intune".
        assert_eq!(bg(&ps[2]), Some((Activity::Intune, None)));
        assert_eq!(bg(&ps[3]), Some((Activity::Script, Some(Activity::Intune))));
        // Unknown program started by the agent, without a window: part of its work.
        assert_eq!(bg(&ps[4]), Some((Activity::Intune, None)));
        // The person's own PowerShell window is not background work.
        assert_eq!(bg(&ps[6]), None);
        assert_eq!(bg(&ps[5]), None);
        assert_eq!(bg(&ps[0]), Some((Activity::Service, None)));
    }

    #[test]
    fn credits_the_agent_behind_windows_installer() {
        let mut ps = vec![
            proc(10, Some(4), "services.exe", 0.0),
            proc(20, Some(10), "CcmExec.exe", 2.0),
            proc(30, Some(20), "msiexec.exe", 0.0),
            // The actual install runs in Windows Installer's service process.
            proc(40, Some(10), "msiexec.exe", 30.0),
        ];
        let facts: HashMap<u32, ProcFacts> = [
            (10, service()),
            (20, service()),
            (30, service()),
            (40, service()),
        ]
        .into();
        classify(&mut ps, &facts);
        assert_eq!(
            bg(&ps[2]),
            Some((Activity::Installer, Some(Activity::ConfigManager)))
        );
        assert_eq!(
            bg(&ps[3]),
            Some((Activity::Installer, Some(Activity::ConfigManager)))
        );
        assert_eq!(
            ps[3].background.unwrap().label(),
            "Configuration Manager → Silent installation"
        );
    }

    #[test]
    fn group_policy_service_host_and_recycled_pids() {
        let mut gp = proc(10, None, "svchost.exe", 12.0);
        gp.command_line = r"C:\Windows\system32\svchost.exe -k netsvcs -p -s gpsvc".into();
        // A parent that started after its "child" is a recycled PID.
        let mut late_parent = proc(90, None, "CcmExec.exe", 0.0);
        late_parent.started_at = 1_000;
        let mut child = proc(91, Some(90), "cmd.exe", 1.0);
        child.started_at = 10;
        let mut ps = vec![gp, late_parent, child];
        let facts: HashMap<u32, ProcFacts> =
            [(10, service()), (90, service()), (91, user(false))].into();
        classify(&mut ps, &facts);
        assert_eq!(bg(&ps[0]), Some((Activity::GroupPolicy, None)));
        // Not launched by the agent, in the user's session: not a background script.
        assert_eq!(bg(&ps[2]), None);
    }

    #[test]
    fn mixed_apps_take_a_managed_label_only_while_it_works() {
        let mut gp = proc(10, None, "svchost.exe", 0.0);
        gp.background = Some(Background {
            activity: Activity::GroupPolicy,
            via: None,
        });
        let mut other = proc(11, None, "svchost.exe", 0.5);
        other.background = Some(Background {
            activity: Activity::Service,
            via: None,
        });
        let mut procs = vec![gp, other];
        assert_eq!(
            app_background(&procs).map(|b| b.activity),
            Some(Activity::Service)
        );
        procs[0].cpu = 15.0;
        assert_eq!(
            app_background(&procs).map(|b| b.activity),
            Some(Activity::GroupPolicy)
        );
        // A user app with a background helper is not a background app.
        procs[1].background = None;
        procs[0].cpu = 0.0;
        assert_eq!(app_background(&procs), None);
    }

    fn snapshot(t: u64, cpu: f32, disk: u64) -> Snapshot {
        let mut p = proc(40, None, "TiWorker.exe", cpu);
        p.disk_write = disk;
        p.background = Some(Background {
            activity: Activity::WindowsUpdate,
            via: None,
        });
        let apps = crate::sampler::group_by_app(vec![p], 16 * 1024 * MB);
        Snapshot {
            timestamp_ms: t,
            uptime_secs: 0,
            machine: MachineInfo {
                host_name: String::new(),
                os_name: String::new(),
                cpu_brand: String::new(),
                logical_cores: 8,
                physical_cores: None,
            },
            cpu: CpuStats {
                usage: cpu,
                per_core: vec![],
            },
            memory: MemoryStats {
                total: 16 * 1024 * MB,
                used: 8 * 1024 * MB,
                available: 8 * 1024 * MB,
                swap_total: 0,
                swap_used: 0,
                used_by_apps: 0,
                commit: None,
            },
            network: NetworkStats::default(),
            apps,
        }
    }

    #[test]
    fn episodes_need_30_s_and_end_after_a_calm_minute() {
        let mut w = BackgroundWatch::new();
        let mut ended = Vec::new();
        let mut t = 0;
        // A 20 s burst: no episode.
        for _ in 0..10 {
            w.observe(&snapshot(t, 40.0, 0));
            t += 2000;
        }
        for _ in 0..10 {
            w.observe(&snapshot(t, 2.0, 0));
            t += 2000;
        }
        assert!(w.view().episode.is_none());
        // Three minutes of heavy disk work, then calm.
        for _ in 0..90 {
            w.observe(&snapshot(t, 10.0, 60 * MB));
            assert!(w.insight(t).is_none() || w.view().episode.is_some());
            ended.extend(w.take_view().ended);
            t += 2000;
        }
        assert!(w.view().episode.is_some());
        assert!(w.insight(t).is_some());
        for _ in 0..40 {
            w.observe(&snapshot(t, 1.0, 0));
            ended.extend(w.take_view().ended);
            t += 2000;
        }
        assert!(w.view().episode.is_none());
        assert_eq!(ended.len(), 1);
        let ep = &ended[0];
        assert_eq!(ep.main.activity, Activity::WindowsUpdate);
        assert_eq!(ep.process, "TiWorker.exe");
        assert_eq!(ep.peak_disk, 60 * MB);
        assert!((ep.to - ep.from) >= 170_000, "{}", ep.to - ep.from);
        let (_, _, subject) = episode_event(ep);
        let (a, ms) = parse_subject(&subject).unwrap();
        assert_eq!(a, Activity::WindowsUpdate);
        assert_eq!(ms, ep.to - ep.from);
    }

    #[test]
    fn reads_group_policy_runs() {
        let xml = r#"<Events><Event xmlns='http://schemas.microsoft.com/win/2004/08/events/event'><System><Provider Name='Microsoft-Windows-GroupPolicy'/><EventID>8004</EventID><TimeCreated SystemTime='2026-11-09T10:45:33.5000000Z'/><EventRecordID>4521</EventRecordID></System><EventData><Data Name='PolicyElaspedTimeInSeconds'>200</Data><Data Name='ErrorCode'>0</Data><Data Name='PrincipalSamName'>CORP\PC01$</Data><Data Name='IsMachine'>1</Data></EventData></Event><Event xmlns='x'><System><EventID>4004</EventID><TimeCreated SystemTime='2026-11-09T10:42:13Z'/><EventRecordID>4519</EventRecordID></System></Event><Event xmlns='x'><System><EventID>8005</EventID><TimeCreated SystemTime='2026-11-09T11:00:00Z'/><EventRecordID>4530</EventRecordID></System><EventData><Data Name='PolicyElaspedTimeInSeconds'>4</Data><Data Name='IsMachine'>0</Data></EventData></Event></Events>"#;
        let runs = parse_policy_runs(xml);
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].record_id, 4521);
        assert_eq!(runs[0].seconds, 200);
        assert!(runs[0].machine);
        assert!(!runs[1].machine);
        // 2026-11-09T10:45:33.5Z
        assert_eq!(runs[0].at_ms, 1_794_221_133_500);
        assert_eq!(duration_text(200_000), "3\u{a0}min");
    }
}
