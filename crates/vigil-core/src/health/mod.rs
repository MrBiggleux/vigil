//! Hardware and system health: is everything fine, what is a problem, and
//! what change should be anticipated (a worn battery, a disk filling up, the
//! end of Windows support…).
//!
//! Collection (`gather`, WMI and the event log on Windows) is kept apart from
//! the rules (`assess`), which are plain functions over [`Facts`] and tested.

#[cfg(windows)]
pub(crate) mod windows;

use serde::{Deserialize, Serialize};

use crate::format;
use crate::tr;

// ---------- Result ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Good,
    /// Not a problem yet: something to keep an eye on or to plan for.
    Watch,
    Problem,
}

/// What a check is about; the UI picks an icon from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Area {
    Disk,
    Space,
    Battery,
    Memory,
    Stability,
    Windows,
    Restart,
    Updates,
    Security,
    Temperature,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    /// Stable identifier ("battery", "disk:0", "space:C:"), used to notice changes.
    pub id: String,
    pub area: Area,
    pub status: Status,
    pub title: String,
    /// The key figure ("74 %", "12 days", "Oct. 2027").
    pub figure: Option<String>,
    /// 0–100, drawn as a bar (wear, space used, capacity lost…).
    pub gauge: Option<f64>,
    /// One plain sentence.
    pub summary: String,
    /// What to do, when there is something to do.
    pub advice: Option<String>,
    /// A change to plan for (end of support, wear, a disk filling up), rather
    /// than something wrong today.
    pub anticipate: bool,
    /// The inventory group with the details.
    pub group: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthReport {
    pub verdict: Status,
    pub headline: String,
    pub checks: Vec<Check>,
    pub checked_at_ms: u64,
    /// Checks that could not run without administrator rights.
    pub needs_admin: Vec<String>,
}

// ---------- Facts ----------

#[derive(Debug, Clone, Default)]
pub struct DiskFacts {
    pub name: String,
    /// MSFT_PhysicalDisk.HealthStatus: 0 healthy, 1 warning, 2 unhealthy.
    pub health_status: Option<u64>,
    pub ssd: Option<bool>,
    /// Share of the rated endurance used (SSD), 0–100. Needs admin.
    pub wear: Option<u64>,
    pub temperature: Option<u64>,
    pub temperature_max: Option<u64>,
    pub uncorrected_errors: Option<u64>,
    pub power_on_hours: Option<u64>,
}

#[derive(Debug, Clone, Default)]
pub struct VolumeFacts {
    pub mount: String,
    pub total: u64,
    pub free: u64,
    pub system: bool,
}

#[derive(Debug, Clone, Default)]
pub struct BatteryFacts {
    pub design_mwh: u64,
    pub full_mwh: u64,
    pub cycles: Option<u64>,
}

#[derive(Debug, Clone, Default)]
pub struct MemoryFacts {
    pub total: u64,
    pub commit_limit: Option<u64>,
    /// Highest commit charge since Windows started.
    pub commit_peak: Option<u64>,
}

#[derive(Debug, Clone, Default)]
pub struct StabilityFacts {
    /// Kernel-Power 41 over 30 days: the PC stopped without shutting down.
    pub unexpected_shutdowns: u32,
    /// BugCheck (1001) over 30 days.
    pub blue_screens: u32,
    /// "Application Error" (1000) over 7 days, and the app crashing most.
    pub app_crashes: u32,
    pub top_crasher: Option<(String, u32)>,
}

#[derive(Debug, Clone, Default)]
pub struct WindowsFacts {
    pub product: String,
    /// "23H2", "24H2"…
    pub display_version: String,
    pub build: u32,
    /// Enterprise and Education editions get a longer support.
    pub enterprise: bool,
    pub pending_reboot: Option<bool>,
    /// Newest installed update (Win32_QuickFixEngineering), Unix ms.
    pub last_update_ms: Option<u64>,
    pub uptime_secs: u64,
}

#[derive(Debug, Clone, Default)]
pub struct SecurityFacts {
    pub defender_enabled: Option<bool>,
    pub realtime: Option<bool>,
    pub signature_age_days: Option<u64>,
    /// Other antivirus products registered with Windows Security.
    pub other_antivirus: Vec<String>,
    /// Profiles (Domain, Private, Public) with the firewall off.
    pub firewall_off: Option<Vec<String>>,
    /// Is the system drive encrypted? Needs admin.
    pub bitlocker_system: Option<bool>,
    pub laptop: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Facts {
    pub disks: Vec<DiskFacts>,
    pub volumes: Vec<VolumeFacts>,
    pub battery: Option<BatteryFacts>,
    pub memory: MemoryFacts,
    pub stability: Option<StabilityFacts>,
    pub windows: Option<WindowsFacts>,
    pub security: Option<SecurityFacts>,
    /// (sensor, °C), from the sensors Windows exposes (often none).
    pub temperatures: Vec<(String, f32)>,
    pub needs_admin: Vec<String>,
}

/// Free space of the system drive at a moment, to see the trend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpaceSample {
    pub at_ms: u64,
    pub free: u64,
}

// ---------- Collection ----------

/// Gathers the facts. Takes a second or two (WMI, event log): off the UI thread.
pub fn gather() -> Facts {
    #[cfg(windows)]
    let mut facts = windows::gather();
    #[cfg(not(windows))]
    let mut facts = Facts::default();
    common(&mut facts);
    facts
}

/// What `sysinfo` knows on every platform: drives, memory, sensors, uptime.
fn common(facts: &mut Facts) {
    use sysinfo::{Disks, System};
    if facts.volumes.is_empty() {
        let system_mount = if cfg!(windows) {
            std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into())
        } else {
            "/".into()
        };
        let disks = Disks::new_with_refreshed_list().ok();
        for d in disks.iter().flat_map(|d| d.iter()) {
            let mount = d
                .mount_point()
                .to_string_lossy()
                .trim_end_matches('\\')
                .to_owned();
            if d.total_space() == 0 || d.is_removable() {
                continue;
            }
            facts.volumes.push(VolumeFacts {
                system: mount.eq_ignore_ascii_case(&system_mount),
                mount,
                total: d.total_space(),
                free: d.available_space(),
            });
        }
    }
    if let Ok(sys) = System::new_with_specifics(
        sysinfo::RefreshKind::nothing().with_memory(sysinfo::MemoryRefreshKind::everything()),
    ) {
        facts.memory.total = sys.total_memory();
    }
    if let Some(c) = crate::platform::commit_stats() {
        facts.memory.commit_limit = Some(c.limit);
        facts.memory.commit_peak = Some(c.peak);
    }
    if facts.temperatures.is_empty() {
        // The processor, graphics card and board (crate::thermal reads them
        // without administrator rights on Windows too); the check's limits
        // (85 / 95 °C) are theirs, not a disk's or a battery's.
        facts.temperatures = crate::thermal::read(0)
            .sensors
            .into_iter()
            .filter(|s| {
                matches!(
                    s.kind,
                    crate::thermal::Kind::Cpu
                        | crate::thermal::Kind::Gpu
                        | crate::thermal::Kind::Machine
                )
            })
            .map(|s| (s.label, s.celsius))
            .collect();
    }
}

// ---------- Rules ----------

const GB: u64 = 1024 * 1024 * 1024;
const DAY_MS: u64 = 86_400_000;

/// Turns facts into checks, worst first.
pub fn assess(facts: &Facts, space_history: &[SpaceSample], now_ms: u64) -> HealthReport {
    let mut checks = Vec::new();
    checks.extend(facts.disks.iter().enumerate().map(|(i, d)| disk(i, d)));
    checks.extend(space(&facts.volumes, space_history, now_ms));
    checks.extend(facts.battery.as_ref().and_then(battery));
    checks.extend(memory(&facts.memory));
    checks.extend(facts.stability.as_ref().map(stability));
    if let Some(w) = &facts.windows {
        checks.extend(windows_support(w, now_ms));
        checks.push(restart(w));
        checks.extend(updates(w, now_ms));
    }
    if let Some(s) = &facts.security {
        checks.extend(security(s));
    }
    checks.extend(temperature(&facts.temperatures));

    // Worst first; within a status, things to plan for before the rest.
    checks.sort_by_key(|c| (std::cmp::Reverse(c.status), !c.anticipate));
    let verdict = checks
        .iter()
        .map(|c| c.status)
        .max()
        .unwrap_or(Status::Good);
    HealthReport {
        headline: headline(&checks),
        verdict,
        checks,
        checked_at_ms: now_ms,
        needs_admin: facts.needs_admin.clone(),
    }
}

fn headline(checks: &[Check]) -> String {
    let problems = checks
        .iter()
        .filter(|c| c.status == Status::Problem)
        .count();
    let watch = checks.iter().filter(|c| c.status == Status::Watch).count();
    match (problems, watch) {
        (0, 0) => tr!("Everything looks fine", "Tout va bien").into(),
        (0, 1) => tr!("1 point to keep an eye on", "1 point à surveiller").into(),
        (0, w) => tr!(
            format!("{w} points to keep an eye on"),
            format!("{w} points à surveiller")
        ),
        (1, _) => tr!("1 problem to fix", "1 problème à régler").into(),
        (p, _) => tr!(
            format!("{p} problems to fix"),
            format!("{p} problèmes à régler")
        ),
    }
}

fn check(
    id: impl Into<String>,
    area: Area,
    status: Status,
    title: impl Into<String>,
    summary: impl Into<String>,
) -> Check {
    Check {
        id: id.into(),
        area,
        status,
        title: title.into(),
        figure: None,
        gauge: None,
        summary: summary.into(),
        advice: None,
        anticipate: false,
        group: None,
    }
}

impl Check {
    fn figure(mut self, f: impl Into<String>) -> Self {
        self.figure = Some(f.into());
        self
    }
    fn gauge(mut self, g: f64) -> Self {
        self.gauge = Some(g.clamp(0.0, 100.0));
        self
    }
    fn advice(mut self, a: impl Into<String>) -> Self {
        self.advice = Some(a.into());
        self
    }
    fn anticipate(mut self) -> Self {
        self.anticipate = true;
        self
    }
    fn group(mut self, g: &str) -> Self {
        self.group = Some(g.into());
        self
    }
}

fn pct(v: f64) -> String {
    format::pct(v)
}

fn disk(i: usize, d: &DiskFacts) -> Check {
    let title = if d.name.is_empty() {
        tr!(format!("Disk {}", i + 1), format!("Disque {}", i + 1))
    } else {
        d.name.clone()
    };
    let id = format!("disk:{i}");
    let failing = matches!(d.health_status, Some(1) | Some(2));
    let hot = match (d.temperature, d.temperature_max) {
        (Some(t), Some(max)) if max > 0 && t >= max => true,
        (Some(t), _) => t >= 70,
        _ => false,
    };
    let warm = d.temperature.is_some_and(|t| t >= 60);
    let errors = d.uncorrected_errors.unwrap_or(0);

    let mut c = if failing {
        check(&id, Area::Disk, Status::Problem, title, tr!(
            "Windows reports this disk as failing.",
            "Windows signale ce disque comme défaillant."
        ))
        .advice(tr!(
            "Back up your files now and contact IT: a failing disk can stop without warning.",
            "Sauvegardez vos fichiers dès maintenant et contactez le service informatique\u{202f}: un disque défaillant peut s'arrêter sans prévenir."
        ))
    } else if d.wear.is_some_and(|w| w >= 90) {
        let w = d.wear.unwrap_or(0);
        check(
            &id,
            Area::Disk,
            Status::Problem,
            title,
            tr!(
                format!("This SSD has used {w}% of its rated endurance."),
                format!("Ce SSD a consommé {w}\u{202f}% de son endurance prévue.")
            ),
        )
        .advice(tr!(
            "Plan its replacement and keep your backups up to date.",
            "Prévoyez son remplacement et gardez vos sauvegardes à jour."
        ))
        .anticipate()
    } else if hot {
        check(&id, Area::Disk, Status::Problem, title, tr!(
            "This disk is running too hot.",
            "Ce disque chauffe trop."
        ))
        .advice(tr!(
            "Check that the air vents are clear; heavy copies make it worse.",
            "Vérifiez que les aérations sont dégagées\u{202f}; les grosses copies aggravent la chauffe."
        ))
    } else if d.wear.is_some_and(|w| w >= 70) {
        let w = d.wear.unwrap_or(0);
        check(
            &id,
            Area::Disk,
            Status::Watch,
            title,
            tr!(
                format!("This SSD has used {w}% of its rated endurance: it is ageing."),
                format!(
                    "Ce SSD a consommé {w}\u{202f}% de son endurance prévue\u{202f}: il vieillit."
                )
            ),
        )
        .advice(tr!(
            "Nothing urgent. Keep backups, and plan a replacement in the coming year.",
            "Rien d'urgent. Gardez des sauvegardes et prévoyez un remplacement dans l'année."
        ))
        .anticipate()
    } else if errors > 0 {
        check(&id, Area::Disk, Status::Watch, title, tr!(
            format!("{errors} read or write errors could not be corrected."),
            format!("{errors} erreurs de lecture ou d'écriture n'ont pas pu être corrigées.")
        ))
        .advice(tr!(
            "Keep your backups up to date; if the number grows, have the disk checked.",
            "Gardez vos sauvegardes à jour\u{202f}; si le nombre augmente, faites vérifier le disque."
        ))
    } else if warm {
        check(
            &id,
            Area::Disk,
            Status::Watch,
            title,
            tr!("This disk is warm.", "Ce disque est chaud."),
        )
    } else {
        let text = match d.wear {
            Some(w) => tr!(
                format!("In good health; {w}% of its endurance used."),
                format!("En bonne santé\u{202f}; {w}\u{202f}% de son endurance consommée.")
            ),
            None => tr!(
                "Windows reports it healthy.",
                "Windows le signale en bon état."
            )
            .into(),
        };
        check(&id, Area::Disk, Status::Good, title, text)
    };
    c = c.group("disks");
    if let Some(w) = d.wear {
        c = c
            .gauge(w as f64)
            .figure(tr!(format!("{w}% worn"), format!("usé à {w}\u{202f}%")));
    } else if let Some(t) = d.temperature {
        c = c.figure(format!("{t}\u{a0}°C"));
    } else if d.health_status == Some(0) {
        c = c.figure(tr!("Healthy", "Bon état"));
    }
    c
}

/// Days before `free` reaches zero at the pace seen in `history` (≥ 3 days of
/// data, shrinking). None when the space doesn't shrink or there's too little data.
pub fn days_until_full(history: &[SpaceSample], free: u64, now_ms: u64) -> Option<f64> {
    let oldest = history
        .iter()
        .filter(|s| now_ms.saturating_sub(s.at_ms) <= 30 * DAY_MS)
        .min_by_key(|s| s.at_ms)?;
    let span_days = (now_ms.saturating_sub(oldest.at_ms)) as f64 / DAY_MS as f64;
    if span_days < 3.0 || oldest.free <= free {
        return None;
    }
    let per_day = (oldest.free - free) as f64 / span_days;
    // Below 200 MB a day is noise (logs, caches), not a trend.
    if per_day < 200.0 * 1024.0 * 1024.0 {
        return None;
    }
    Some(free as f64 / per_day)
}

fn space(volumes: &[VolumeFacts], history: &[SpaceSample], now_ms: u64) -> Vec<Check> {
    volumes
        .iter()
        // The system drive always; other drives only when nearly full.
        .filter(|v| v.system || v.free < v.total / 10)
        .map(|v| {
            let used = 100.0 - v.free as f64 * 100.0 / v.total.max(1) as f64;
            let free_pct = 100.0 - used;
            let title = tr!(format!("Space on {}", v.mount), format!("Espace sur {}", v.mount));
            let id = format!("space:{}", v.mount);
            let figure = tr!(format!("{} free", format::bytes(v.free)), format!("{} libres", format::bytes(v.free)));
            let full_in = if v.system { days_until_full(history, v.free, now_ms) } else { None };
            // A data drive filling up is a nuisance; the system drive filling up breaks things.
            let critical = if v.system { free_pct < 10.0 || v.free < 10 * GB } else { v.free < 2 * GB };
            let c = if critical {
                check(id, Area::Space, Status::Problem, title, tr!(
                    format!("Only {} left ({}): Windows and apps slow down and updates can fail.", format::bytes(v.free), pct(free_pct)),
                    format!("Il ne reste que {} ({})\u{202f}: Windows et les applications ralentissent et les mises à jour peuvent échouer.", format::bytes(v.free), pct(free_pct))
                ))
                .advice(tr!(
                    "Open Storage to see what fills the disk and clean up safely.",
                    "Ouvrez Stockage pour voir ce qui remplit le disque et faire le ménage sans risque."
                ))
            } else if let Some(days) = full_in.filter(|d| *d < 60.0) {
                let weeks = (days / 7.0).round().max(1.0) as u64;
                check(id, Area::Space, Status::Watch, title, tr!(
                    format!("At the pace of recent days, the disk will be full in about {}.", n(weeks, "week", "weeks")),
                    format!("Au rythme des derniers jours, le disque sera plein dans {} environ.", n(weeks, "semaine", "semaines"))
                ))
                .advice(tr!(
                    "Look at what has grown recently in Storage.",
                    "Regardez ce qui a grossi récemment dans Stockage."
                ))
                .anticipate()
            } else if free_pct < 20.0 || v.free < 25 * GB {
                check(id, Area::Space, Status::Watch, title, tr!(
                    format!("{} free: getting tight.", pct(free_pct)),
                    format!("{} d'espace libre\u{202f}: ça devient juste.", pct(free_pct))
                ))
                .advice(tr!(
                    "A cleanup in Storage would give some room.",
                    "Un nettoyage dans Stockage redonnerait de la marge."
                ))
                .anticipate()
            } else {
                check(id, Area::Space, Status::Good, title, tr!(
                    format!("{} free: plenty of room.", pct(free_pct)),
                    format!("{} d'espace libre\u{202f}: largement de quoi faire.", pct(free_pct))
                ))
            };
            c.figure(figure).gauge(used).group("volumes")
        })
        .collect()
}

fn battery(b: &BatteryFacts) -> Option<Check> {
    if b.design_mwh == 0 || b.full_mwh == 0 {
        return None;
    }
    let health = (b.full_mwh as f64 * 100.0 / b.design_mwh as f64).min(100.0);
    let title = tr!("Battery", "Batterie");
    let c = if health < 60.0 {
        check("battery", Area::Battery, Status::Problem, title, tr!(
            format!("It holds only {} of its original charge: battery life is much shorter.", pct(health)),
            format!("Elle ne garde plus que {} de sa charge d'origine\u{202f}: l'autonomie est bien plus courte.", pct(health))
        ))
        .advice(tr!(
            "Ask IT or the manufacturer for a replacement.",
            "Demandez son remplacement au service informatique ou au fabricant."
        ))
        .anticipate()
    } else if health < 80.0 {
        check("battery", Area::Battery, Status::Watch, title, tr!(
            format!("It holds {} of its original charge: worn, but usable.", pct(health)),
            format!("Elle garde {} de sa charge d'origine\u{202f}: usée, mais utilisable.", pct(health))
        ))
        .advice(tr!(
            "Below 60%, ask for a replacement. Avoiding staying at 100% all day slows the wear.",
            "En dessous de 60\u{202f}%, demandez un remplacement. Éviter de rester à 100\u{202f}% toute la journée ralentit l'usure."
        ))
        .anticipate()
    } else {
        check(
            "battery",
            Area::Battery,
            Status::Good,
            title,
            tr!(
                format!(
                    "It holds {} of its original charge: in good shape.",
                    pct(health)
                ),
                format!(
                    "Elle garde {} de sa charge d'origine\u{202f}: en bon état.",
                    pct(health)
                )
            ),
        )
    };
    let figure = match b.cycles {
        Some(n) if n > 0 => tr!(
            format!("{} · {n} cycles", pct(health)),
            format!("{} · {n} cycles", pct(health))
        ),
        _ => pct(health),
    };
    Some(c.figure(figure).gauge(health).group("battery"))
}

fn memory(m: &MemoryFacts) -> Option<Check> {
    if m.total == 0 {
        return None;
    }
    let gb = m.total as f64 / GB as f64;
    let size = format::bytes(m.total);
    let title = tr!("Memory", "Mémoire");
    let peak = match (m.commit_peak, m.commit_limit) {
        (Some(p), Some(l)) if l > 0 => Some(p as f64 * 100.0 / l as f64),
        _ => None,
    };
    let no_pagefile = matches!(m.commit_limit, Some(l) if l <= m.total + m.total / 50);
    let c = if gb < 5.5 {
        check("memory", Area::Memory, Status::Problem, title, tr!(
            format!("{size} of memory is too little for today's apps: the PC will often be slow."),
            format!("{size} de mémoire, c'est trop peu pour les applications actuelles\u{202f}: le PC sera souvent lent.")
        ))
        .advice(tr!("Ask IT whether memory can be added.", "Demandez au service informatique si de la mémoire peut être ajoutée."))
    } else if peak.is_some_and(|p| p >= 90.0) {
        check("memory", Area::Memory, Status::Watch, title, tr!(
            format!("Since the last start, memory use came within {} of its limit: apps may have refused to open.", pct(100.0 - peak.unwrap_or(0.0))),
            format!("Depuis le dernier démarrage, l'utilisation de la mémoire est arrivée à {} de sa limite\u{202f}: des applications ont pu refuser de s'ouvrir.", pct(100.0 - peak.unwrap_or(0.0)))
        ))
        .advice(tr!(
            "Close heavy apps you don't use, or ask IT about more memory if it happens often.",
            "Fermez les applications lourdes inutilisées, ou parlez d'un ajout de mémoire au service informatique si cela arrive souvent."
        ))
    } else if no_pagefile {
        check("memory", Area::Memory, Status::Watch, title, tr!(
            "There is no page file: when memory is full, apps crash instead of slowing down.",
            "Il n'y a pas de fichier d'échange\u{202f}: quand la mémoire est pleine, les applications plantent au lieu de ralentir."
        ))
        .advice(tr!(
            "Let Windows manage the page file size automatically.",
            "Laissez Windows gérer automatiquement la taille du fichier d'échange."
        ))
    } else if gb < 11.5 {
        check("memory", Area::Memory, Status::Watch, title, tr!(
            format!("{size} is enough for office work, tight with many apps or browser tabs."),
            format!("{size} suffit pour la bureautique, mais c'est juste avec beaucoup d'applications ou d'onglets.")
        ))
        .anticipate()
    } else {
        check(
            "memory",
            Area::Memory,
            Status::Good,
            title,
            tr!(
                format!("{size}: comfortable for professional work."),
                format!("{size}\u{202f}: confortable pour un usage professionnel.")
            ),
        )
    };
    let c = c.figure(size).group("memory");
    Some(match peak {
        Some(p) => c.gauge(p),
        None => c,
    })
}

fn stability(s: &StabilityFacts) -> Check {
    let title = tr!("Stability", "Stabilité");
    let crashes = match &s.top_crasher {
        Some((app, n)) if *n >= 3 => tr!(
            format!(
                " {} apps crashed this week, mostly {app} ({n} times).",
                s.app_crashes
            ),
            format!(
                " {} plantages d'applications cette semaine, surtout {app} ({n} fois).",
                s.app_crashes
            )
        ),
        _ if s.app_crashes > 0 => tr!(
            format!(" {} app crashes this week.", s.app_crashes),
            format!(" {} plantages d'applications cette semaine.", s.app_crashes)
        ),
        _ => String::new(),
    };
    let c = if s.blue_screens >= 2 || s.unexpected_shutdowns >= 5 {
        check("stability", Area::Stability, Status::Problem, title, tr!(
            format!(
                "{} and {} in 30 days.{crashes}",
                n(s.blue_screens, "blue screen", "blue screens"),
                n(s.unexpected_shutdowns, "unexpected shutdown", "unexpected shutdowns")
            ),
            format!(
                "{} et {} en 30 jours.{crashes}",
                n(s.blue_screens, "écran bleu", "écrans bleus"),
                n(s.unexpected_shutdowns, "arrêt inattendu", "arrêts inattendus")
            )
        ))
        .advice(tr!(
            "Install pending driver and Windows updates; if it continues, contact IT (it can be a hardware fault).",
            "Installez les mises à jour de Windows et des pilotes en attente\u{202f}; si cela continue, contactez le service informatique (cela peut venir du matériel)."
        ))
    } else if s.blue_screens == 1 || s.unexpected_shutdowns >= 2 || s.app_crashes >= 10 {
        let mut parts = Vec::new();
        if s.blue_screens == 1 {
            parts.push(tr!("1 blue screen", "1 écran bleu").to_owned());
        }
        if s.unexpected_shutdowns > 0 {
            parts.push(tr!(
                n(
                    s.unexpected_shutdowns,
                    "unexpected shutdown",
                    "unexpected shutdowns"
                ),
                n(
                    s.unexpected_shutdowns,
                    "arrêt inattendu",
                    "arrêts inattendus"
                )
            ));
        }
        let head = if parts.is_empty() {
            String::new()
        } else {
            tr!(
                format!("{} in 30 days.", format::list(&parts)),
                format!("{} en 30 jours.", format::list(&parts))
            )
        };
        check("stability", Area::Stability, Status::Watch, title, format!("{head}{crashes}").trim().to_owned()).advice(tr!(
            "Holding the power button counts as an unexpected shutdown. Otherwise, keep Windows and drivers up to date.",
            "Un appui long sur le bouton d'alimentation compte comme un arrêt inattendu. Sinon, gardez Windows et les pilotes à jour."
        ))
    } else {
        check(
            "stability",
            Area::Stability,
            Status::Good,
            title,
            format!(
                "{}{crashes}",
                tr!(
                    "No blue screen or unexpected shutdown in 30 days.",
                    "Aucun écran bleu ni arrêt inattendu en 30 jours."
                )
            ),
        )
    };
    let figure = if s.blue_screens + s.unexpected_shutdowns == 0 {
        tr!("0 incidents", "0 incident").to_owned()
    } else {
        let total = s.blue_screens + s.unexpected_shutdowns;
        tr!(
            n(total, "incident", "incidents"),
            n(total, "incident", "incidents")
        )
    };
    c.figure(figure).group("os")
}

// ---------- Windows support ----------

/// End of security updates, (year, month, day), from Microsoft's lifecycle pages.
/// Home/Pro first, then Enterprise/Education.
/// A civil date: (year, month, day).
type Ymd = (i32, u32, u32);

fn support_end(build: u32, version: &str) -> Option<(Ymd, Ymd)> {
    if build < 22000 {
        // Windows 10: 22H2 is the last version. Extended Security Updates
        // (paid, or free for one year for consumers) are not counted.
        return Some(((2025, 10, 14), (2025, 10, 14)));
    }
    Some(match version.to_ascii_uppercase().as_str() {
        "21H2" => ((2023, 10, 10), (2024, 10, 8)),
        "22H2" => ((2024, 10, 8), (2025, 10, 14)),
        "23H2" => ((2025, 11, 11), (2026, 11, 10)),
        "24H2" => ((2026, 10, 13), (2027, 10, 12)),
        "25H2" => ((2027, 10, 12), (2028, 10, 10)),
        _ => return None,
    })
}

/// Days since 1970-01-01 of a civil date (Howard Hinnant's algorithm).
pub(crate) fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y } as i64;
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = m as i64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn month_year(y: i32, m: u32) -> String {
    const EN: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    const FR: [&str; 12] = [
        "janvier",
        "février",
        "mars",
        "avril",
        "mai",
        "juin",
        "juillet",
        "août",
        "septembre",
        "octobre",
        "novembre",
        "décembre",
    ];
    let i = (m.clamp(1, 12) - 1) as usize;
    tr!(format!("{} {y}", EN[i]), format!("{} {y}", FR[i]))
}

fn windows_support(w: &WindowsFacts, now_ms: u64) -> Option<Check> {
    let (home, ent) = support_end(w.build, &w.display_version)?;
    let (y, m, d) = if w.enterprise { ent } else { home };
    let end_ms = days_from_civil(y, m, d) * DAY_MS as i64;
    let days_left = (end_ms - now_ms as i64) / DAY_MS as i64;
    let name = if w.build < 22000 {
        "Windows 10".to_owned()
    } else {
        format!("Windows 11 {}", w.display_version)
    };
    let when = month_year(y, m);
    let title = tr!("Windows support", "Support de Windows");
    let c = if days_left < 0 {
        check("windows", Area::Windows, Status::Problem, title, tr!(
            format!("{name} no longer receives security updates since {when}."),
            format!("{name} ne reçoit plus de mises à jour de sécurité depuis {when}.")
        ))
        .advice(if w.build < 22000 {
            tr!("Move to Windows 11, or ask IT about it.", "Passez à Windows 11, ou voyez-le avec le service informatique.")
        } else {
            tr!(
                "Install the latest Windows 11 version from Windows Update (Settings → Windows Update).",
                "Installez la dernière version de Windows 11 depuis Windows Update (Paramètres → Windows Update)."
            )
        })
        .anticipate()
    } else if days_left <= 120 {
        check("windows", Area::Windows, Status::Watch, title, tr!(
            format!("{name} stops receiving security updates in {when} (in {days_left} days)."),
            format!("{name} ne recevra plus de mises à jour de sécurité à partir de {when} (dans {days_left} jours).")
        ))
        .advice(tr!(
            "Plan the move to the next version before then; on a work PC, IT usually handles it.",
            "Prévoyez le passage à la version suivante d'ici là\u{202f}; sur un PC professionnel, le service informatique s'en charge en général."
        ))
        .anticipate()
    } else {
        check(
            "windows",
            Area::Windows,
            Status::Good,
            title,
            tr!(
                format!("{name} receives security updates until {when}."),
                format!("{name} reçoit les mises à jour de sécurité jusqu'en {when}.")
            ),
        )
    };
    Some(c.figure(when).group("os"))
}

fn restart(w: &WindowsFacts) -> Check {
    let days = w.uptime_secs / 86_400;
    let title = tr!("Restart", "Redémarrage");
    let figure = if days == 0 {
        tr!("Today", "Aujourd'hui").to_owned()
    } else {
        tr!(
            format!("{} ago", n(days, "day", "days")),
            format!("il y a {}", n(days, "jour", "jours"))
        )
    };
    let c = if w.pending_reboot == Some(true) {
        check(
            "restart",
            Area::Restart,
            Status::Watch,
            title,
            tr!(
                "Updates are waiting for a restart to finish installing.",
                "Des mises à jour attendent un redémarrage pour finir de s'installer."
            ),
        )
        .advice(tr!(
            "Restart when convenient (Start → Power → Restart).",
            "Redémarrez quand cela vous arrange (Démarrer → Marche/Arrêt → Redémarrer)."
        ))
    } else if days >= 14 {
        check("restart", Area::Restart, Status::Watch, title, tr!(
            format!("Not restarted for {days} days: memory leaks add up and updates wait."),
            format!("Pas redémarré depuis {days} jours\u{202f}: les fuites de mémoire s'accumulent et les mises à jour attendent.")
        ))
        .advice(tr!(
            "\"Shut down\" with Fast Startup doesn't count: use Restart.",
            "«\u{a0}Arrêter\u{a0}» avec le démarrage rapide ne compte pas\u{202f}: utilisez Redémarrer."
        ))
    } else {
        check(
            "restart",
            Area::Restart,
            Status::Good,
            title,
            tr!(
                "Restarted recently, nothing waiting.",
                "Redémarré récemment, rien en attente."
            ),
        )
    };
    c.figure(figure).group("os")
}

fn updates(w: &WindowsFacts, now_ms: u64) -> Option<Check> {
    let last = w.last_update_ms?;
    let days = now_ms.saturating_sub(last) / DAY_MS;
    let title = tr!("Windows updates", "Mises à jour Windows");
    let figure = tr!(
        format!("{} ago", n(days, "day", "days")),
        format!("il y a {}", n(days, "jour", "jours"))
    );
    let c = if days > 90 {
        check("updates", Area::Updates, Status::Problem, title, tr!(
            format!("No Windows update installed for {days} days: security fixes are missing."),
            format!("Aucune mise à jour de Windows installée depuis {days} jours\u{202f}: des correctifs de sécurité manquent.")
        ))
        .advice(tr!(
            "Open Settings → Windows Update and check for updates; on a work PC, tell IT.",
            "Ouvrez Paramètres → Windows Update et recherchez les mises à jour\u{202f}; sur un PC professionnel, prévenez le service informatique."
        ))
    } else if days > 45 {
        check("updates", Area::Updates, Status::Watch, title, tr!(
            format!("Last Windows update installed {days} days ago: a month's fixes may be waiting."),
            format!("Dernière mise à jour de Windows installée il y a {days} jours\u{202f}: les correctifs d'un mois attendent peut-être.")
        ))
        .advice(tr!(
            "Check Settings → Windows Update.",
            "Vérifiez Paramètres → Windows Update."
        ))
    } else {
        check(
            "updates",
            Area::Updates,
            Status::Good,
            title,
            tr!(
                "Windows installed updates recently.",
                "Windows a installé des mises à jour récemment."
            ),
        )
    };
    Some(c.figure(figure).group("os"))
}

fn security(s: &SecurityFacts) -> Vec<Check> {
    let mut out = Vec::new();
    let title = tr!("Antivirus", "Antivirus");
    let other = s.other_antivirus.first();
    let av = match (s.defender_enabled, s.realtime, other) {
        (_, _, Some(name)) if s.defender_enabled != Some(true) || s.realtime == Some(false) => Some(
            check("antivirus", Area::Security, Status::Good, title, tr!(
                format!("{name} protects this computer."),
                format!("{name} protège cet ordinateur.")
            ))
            .figure(name.clone()),
        ),
        (Some(false), _, None) | (_, Some(false), None) => Some(
            check("antivirus", Area::Security, Status::Problem, title, tr!(
                "No antivirus is protecting this computer in real time.",
                "Aucun antivirus ne protège cet ordinateur en temps réel."
            ))
            .advice(tr!(
                "Turn real-time protection back on in Windows Security → Virus & threat protection.",
                "Réactivez la protection en temps réel dans Sécurité Windows → Protection contre les virus et menaces."
            ))
            .figure(tr!("Off", "Désactivé")),
        ),
        (Some(true), _, _) => Some(match s.signature_age_days {
            Some(d) if d > 7 => check("antivirus", Area::Security, Status::Watch, title, tr!(
                format!("Defender is on, but its definitions are {d} days old."),
                format!("Defender est actif, mais ses définitions datent de {d} jours.")
            ))
            .advice(tr!(
                "Run Windows Update, or Check for updates in Windows Security.",
                "Lancez Windows Update, ou «\u{a0}Rechercher des mises à jour\u{a0}» dans Sécurité Windows."
            ))
            .figure(tr!(format!("{d} days"), format!("{d} jours"))),
            _ => check("antivirus", Area::Security, Status::Good, title, tr!(
                "Microsoft Defender protects this computer in real time.",
                "Microsoft Defender protège cet ordinateur en temps réel."
            ))
            .figure("Defender"),
        }),
        _ => None,
    };
    out.extend(av.map(|c| c.group("security")));

    if let Some(off) = &s.firewall_off {
        let c = if off.is_empty() {
            check(
                "firewall",
                Area::Security,
                Status::Good,
                tr!("Firewall", "Pare-feu"),
                tr!(
                    "The firewall is on for every network type.",
                    "Le pare-feu est actif pour tous les types de réseau."
                ),
            )
            .figure(tr!("On", "Actif"))
        } else {
            let profiles = format::list(off);
            check("firewall", Area::Security, Status::Watch, tr!("Firewall", "Pare-feu"), tr!(
                format!("The Windows firewall is off for: {profiles}."),
                format!("Le pare-feu Windows est désactivé pour\u{202f}: {profiles}.")
            ))
            .advice(tr!(
                "Unless another product handles it (often the case on work PCs), turn it back on in Windows Security.",
                "Sauf si un autre produit s'en charge (fréquent sur un PC professionnel), réactivez-le dans Sécurité Windows."
            ))
            .figure(tr!("Partly off", "Partiellement coupé"))
        };
        out.push(c.group("security"));
    }

    if let Some(encrypted) = s.bitlocker_system {
        let c = if encrypted {
            check("bitlocker", Area::Security, Status::Good, tr!("Disk encryption", "Chiffrement du disque"), tr!(
                "The system drive is encrypted with BitLocker: a lost PC doesn't expose your files.",
                "Le disque système est chiffré par BitLocker\u{202f}: un PC perdu n'expose pas vos fichiers."
            ))
            .figure("BitLocker")
        } else if s.laptop {
            check("bitlocker", Area::Security, Status::Watch, tr!("Disk encryption", "Chiffrement du disque"), tr!(
                "The system drive is not encrypted: anyone with the laptop can read its files.",
                "Le disque système n'est pas chiffré\u{202f}: quiconque a le portable peut lire ses fichiers."
            ))
            .advice(tr!(
                "Turn on BitLocker or Device encryption (Settings → Privacy & security), or ask IT.",
                "Activez BitLocker ou le chiffrement de l'appareil (Paramètres → Confidentialité et sécurité), ou demandez au service informatique."
            ))
            .figure(tr!("Off", "Désactivé"))
        } else {
            check(
                "bitlocker",
                Area::Security,
                Status::Good,
                tr!("Disk encryption", "Chiffrement du disque"),
                tr!(
                "The system drive is not encrypted; less of a risk on a desktop PC.",
                "Le disque système n'est pas chiffré\u{202f}; c'est moins risqué sur un PC fixe."
            ),
            )
            .figure(tr!("Off", "Désactivé"))
        };
        out.push(c.group("security"));
    }
    out
}

fn temperature(sensors: &[(String, f32)]) -> Option<Check> {
    let (label, t) = sensors.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
    let title = tr!("Temperature", "Température");
    let c = if *t >= 95.0 {
        check("temperature", Area::Temperature, Status::Problem, title, tr!(
            format!("{label} reaches {t:.0} °C: the processor slows itself down to cool off."),
            format!("{label} atteint {t:.0}\u{a0}°C\u{202f}: le processeur ralentit pour refroidir.")
        ))
        .advice(tr!(
            "Clear the air vents, avoid soft surfaces under a laptop; dust inside needs a cleaning.",
            "Dégagez les aérations, évitez les surfaces molles sous un portable\u{202f}; la poussière à l'intérieur demande un nettoyage."
        ))
    } else if *t >= 85.0 {
        check(
            "temperature",
            Area::Temperature,
            Status::Watch,
            title,
            tr!(
                format!("{label} is hot ({t:.0} °C)."),
                format!("{label} est chaud ({t:.0}\u{a0}°C).")
            ),
        )
    } else {
        check(
            "temperature",
            Area::Temperature,
            Status::Good,
            title,
            tr!(
                "Temperatures are normal.",
                "Les températures sont normales."
            ),
        )
    };
    Some(
        c.figure(format!("{t:.0}\u{a0}°C"))
            .gauge(*t as f64)
            .group("sensors"),
    )
}

// ---------- Event log ----------

/// Reading `wevtutil qe … /f:xml` output: events are concatenated `<Event>`
/// elements. Plain string scanning is enough for the few fields needed.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) mod eventlog {
    use std::collections::HashMap;

    #[cfg(test)]
    pub fn count(xml: &str) -> u32 {
        xml.matches("<Event ").count() as u32
    }

    /// `TimeCreated SystemTime='2026-11-08T10:12:33.1234567Z'` of each event, Unix ms.
    pub fn times(xml: &str) -> Vec<u64> {
        xml.split("SystemTime=")
            .skip(1)
            .filter_map(|rest| {
                let quote = rest.chars().next()?;
                let value = rest.get(1..)?.split(quote).next()?;
                iso_ms(value)
            })
            .collect()
    }

    /// "2026-11-08T10:12:33.123Z" → Unix ms (UTC).
    pub fn iso_ms(v: &str) -> Option<u64> {
        let num = |a: usize, b: usize| v.get(a..b)?.parse::<u32>().ok();
        let (y, mo, d) = (num(0, 4)? as i32, num(5, 7)?, num(8, 10)?);
        let (h, mi, s) = (num(11, 13)?, num(14, 16)?, num(17, 19)?);
        let days = super::days_from_civil(y, mo, d);
        u64::try_from(days)
            .ok()
            .map(|days| (days * 86_400 + (h * 3600 + mi * 60 + s) as u64) * 1000)
    }

    /// The first `<Data>` value of each event: the crashing app for
    /// "Application Error" (1000).
    pub fn first_data_values(xml: &str) -> Vec<String> {
        xml.split("<Event ")
            .skip(1)
            .filter_map(|event| {
                let data = event.split("<EventData>").nth(1)?;
                let start = data.find("<Data")?;
                let after = &data[start..];
                let open_end = after.find('>')?;
                if after[..open_end].ends_with('/') {
                    return None;
                }
                let value = after[open_end + 1..].split("</Data>").next()?.trim();
                (!value.is_empty()).then(|| value.to_owned())
            })
            .collect()
    }

    /// The most frequent value and how often it appears.
    pub fn most_common(values: &[String]) -> Option<(String, u32)> {
        let mut counts: HashMap<&str, u32> = HashMap::new();
        for v in values {
            *counts.entry(v.as_str()).or_default() += 1;
        }
        counts
            .into_iter()
            .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(a.0)))
            .map(|(v, n)| (v.to_owned(), n))
    }
}

// ---------- Changes worth telling ----------

/// A check that got worse (or a problem that went away) since the last time.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub id: String,
    pub before: Option<Status>,
    pub after: Status,
}

/// Compares with the statuses saved last time. On the very first run (nothing
/// saved), only problems are reported, so a new install doesn't flood Activity.
pub fn changes(
    previous: &std::collections::HashMap<String, Status>,
    report: &HealthReport,
) -> Vec<Change> {
    let first_run = previous.is_empty();
    report
        .checks
        .iter()
        .filter_map(|c| {
            let before = previous.get(&c.id).copied();
            let worse = match before {
                Some(b) => c.status > b,
                None => {
                    (!first_run && c.status != Status::Good)
                        || (first_run && c.status == Status::Problem)
                }
            };
            let healed = before == Some(Status::Problem) && c.status == Status::Good;
            (worse || healed).then(|| Change {
                id: c.id.clone(),
                before,
                after: c.status,
            })
        })
        .collect()
}

/// "1 day", "3 days": the count with the right form of the word (French and
/// English both use the singular for 0 and 1… except English says "0 days";
/// counts of 0 are worded separately where they appear).
fn n(count: impl Into<u64>, one: &str, many: &str) -> String {
    let count = count.into();
    format!("{count} {}", if count <= 1 { one } else { many })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_793_000_000_000; // 2026-10-26

    fn ids(r: &HealthReport) -> Vec<(&str, Status)> {
        r.checks.iter().map(|c| (c.id.as_str(), c.status)).collect()
    }

    fn status(r: &HealthReport, id: &str) -> Status {
        r.checks
            .iter()
            .find(|c| c.id == id)
            .unwrap_or_else(|| panic!("no {id} in {:?}", ids(r)))
            .status
    }

    fn base() -> Facts {
        Facts {
            volumes: vec![VolumeFacts {
                mount: "C:".into(),
                total: 500 * GB,
                free: 200 * GB,
                system: true,
            }],
            memory: MemoryFacts {
                total: 16 * GB,
                commit_limit: Some(24 * GB),
                commit_peak: Some(14 * GB),
            },
            ..Facts::default()
        }
    }

    #[test]
    fn healthy_pc_is_fine() {
        let r = assess(&base(), &[], NOW);
        assert_eq!(r.verdict, Status::Good);
        assert_eq!(r.headline, "Everything looks fine");
    }

    #[test]
    fn battery_wear_thresholds() {
        let mut f = base();
        for (full, want) in [
            (45_000, Status::Good),
            (37_000, Status::Watch),
            (25_000, Status::Problem),
        ] {
            f.battery = Some(BatteryFacts {
                design_mwh: 50_000,
                full_mwh: full,
                cycles: Some(300),
            });
            assert_eq!(
                status(&assess(&f, &[], NOW), "battery"),
                want,
                "full={full}"
            );
        }
    }

    #[test]
    fn disk_rules() {
        let mut f = base();
        f.disks = vec![
            DiskFacts {
                name: "A".into(),
                health_status: Some(0),
                wear: Some(5),
                ..Default::default()
            },
            DiskFacts {
                name: "B".into(),
                health_status: Some(0),
                wear: Some(75),
                ..Default::default()
            },
            DiskFacts {
                name: "C".into(),
                health_status: Some(1),
                ..Default::default()
            },
            DiskFacts {
                name: "D".into(),
                health_status: Some(0),
                temperature: Some(72),
                ..Default::default()
            },
        ];
        let r = assess(&f, &[], NOW);
        assert_eq!(status(&r, "disk:0"), Status::Good);
        assert_eq!(status(&r, "disk:1"), Status::Watch);
        assert!(
            r.checks
                .iter()
                .find(|c| c.id == "disk:1")
                .unwrap()
                .anticipate
        );
        assert_eq!(status(&r, "disk:2"), Status::Problem);
        assert_eq!(status(&r, "disk:3"), Status::Problem);
        assert_eq!(r.checks[0].status, Status::Problem, "worst first");
        assert_eq!(r.headline, "2 problems to fix");
    }

    #[test]
    fn space_levels_and_trend() {
        let mut f = base();
        f.volumes[0].free = 8 * GB;
        assert_eq!(status(&assess(&f, &[], NOW), "space:C:"), Status::Problem);
        f.volumes[0].free = 60 * GB; // 12 %
        assert_eq!(status(&assess(&f, &[], NOW), "space:C:"), Status::Watch);

        // 200 GB free, but 5 GB a day gone over 10 days: full in 40 days.
        f.volumes[0].free = 200 * GB;
        let history = [SpaceSample {
            at_ms: NOW - 10 * DAY_MS,
            free: 250 * GB,
        }];
        let r = assess(&f, &history, NOW);
        assert_eq!(status(&r, "space:C:"), Status::Watch);
        let days = days_until_full(&history, 200 * GB, NOW).unwrap();
        assert!((days - 40.0).abs() < 0.5, "{days}");
        // Too recent to say anything.
        assert!(days_until_full(
            &[SpaceSample {
                at_ms: NOW - DAY_MS,
                free: 250 * GB
            }],
            200 * GB,
            NOW
        )
        .is_none());
    }

    #[test]
    fn other_drives_only_when_nearly_full() {
        let mut f = base();
        f.volumes.push(VolumeFacts {
            mount: "D:".into(),
            total: 1000 * GB,
            free: 500 * GB,
            system: false,
        });
        f.volumes.push(VolumeFacts {
            mount: "E:".into(),
            total: 1000 * GB,
            free: 20 * GB,
            system: false,
        });
        let r = assess(&f, &[], NOW);
        assert!(!r.checks.iter().any(|c| c.id == "space:D:"));
        assert_eq!(status(&r, "space:E:"), Status::Watch);
    }

    #[test]
    fn windows_support_dates() {
        let mut f = base();
        let w = |build, v: &str, enterprise| WindowsFacts {
            build,
            display_version: v.into(),
            enterprise,
            uptime_secs: 3600,
            ..Default::default()
        };
        f.windows = Some(w(19045, "22H2", false));
        assert_eq!(status(&assess(&f, &[], NOW), "windows"), Status::Problem);
        // 24H2 Home/Pro ends 2026-10-13: before NOW (2026-10-26).
        f.windows = Some(w(26100, "24H2", false));
        assert_eq!(status(&assess(&f, &[], NOW), "windows"), Status::Problem);
        f.windows = Some(w(26100, "24H2", true));
        assert_eq!(status(&assess(&f, &[], NOW), "windows"), Status::Good);
        // 23H2 Enterprise ends 2026-11-10: in 15 days.
        f.windows = Some(w(22631, "23H2", true));
        assert_eq!(status(&assess(&f, &[], NOW), "windows"), Status::Watch);
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2000, 3, 1), 11_017);
    }

    #[test]
    fn restart_and_updates() {
        let mut f = base();
        f.windows = Some(WindowsFacts {
            build: 26100,
            display_version: "25H2".into(),
            uptime_secs: 20 * 86_400,
            last_update_ms: Some(NOW - 100 * DAY_MS),
            ..Default::default()
        });
        let r = assess(&f, &[], NOW);
        assert_eq!(status(&r, "restart"), Status::Watch);
        assert_eq!(status(&r, "updates"), Status::Problem);
        f.windows.as_mut().unwrap().uptime_secs = 3600;
        f.windows.as_mut().unwrap().pending_reboot = Some(true);
        assert_eq!(status(&assess(&f, &[], NOW), "restart"), Status::Watch);
    }

    #[test]
    fn security_rules() {
        let mut f = base();
        f.security = Some(SecurityFacts {
            defender_enabled: Some(true),
            realtime: Some(true),
            signature_age_days: Some(1),
            firewall_off: Some(vec![]),
            bitlocker_system: Some(false),
            laptop: true,
            ..Default::default()
        });
        let r = assess(&f, &[], NOW);
        assert_eq!(status(&r, "antivirus"), Status::Good);
        assert_eq!(status(&r, "firewall"), Status::Good);
        assert_eq!(status(&r, "bitlocker"), Status::Watch);

        let s = f.security.as_mut().unwrap();
        s.realtime = Some(false);
        assert_eq!(status(&assess(&f, &[], NOW), "antivirus"), Status::Problem);
        // Another antivirus took over: fine.
        f.security.as_mut().unwrap().other_antivirus = vec!["Contoso Endpoint".into()];
        assert_eq!(status(&assess(&f, &[], NOW), "antivirus"), Status::Good);
    }

    #[test]
    fn stability_rules() {
        let mut f = base();
        f.stability = Some(StabilityFacts {
            app_crashes: 12,
            top_crasher: Some(("ms-teams.exe".into(), 8)),
            ..Default::default()
        });
        let r = assess(&f, &[], NOW);
        assert_eq!(status(&r, "stability"), Status::Watch);
        assert!(r
            .checks
            .iter()
            .find(|c| c.id == "stability")
            .unwrap()
            .summary
            .contains("ms-teams.exe"));
        f.stability = Some(StabilityFacts {
            blue_screens: 2,
            ..Default::default()
        });
        assert_eq!(status(&assess(&f, &[], NOW), "stability"), Status::Problem);
    }

    #[test]
    fn memory_rules() {
        let mut f = base();
        f.memory = MemoryFacts {
            total: 4 * GB,
            ..Default::default()
        };
        assert_eq!(status(&assess(&f, &[], NOW), "memory"), Status::Problem);
        f.memory = MemoryFacts {
            total: 16 * GB,
            commit_limit: Some(20 * GB),
            commit_peak: Some(19 * GB),
        };
        assert_eq!(status(&assess(&f, &[], NOW), "memory"), Status::Watch);
        f.memory = MemoryFacts {
            total: 16 * GB,
            commit_limit: Some(16 * GB),
            commit_peak: Some(8 * GB),
        };
        assert_eq!(
            status(&assess(&f, &[], NOW), "memory"),
            Status::Watch,
            "no page file"
        );
    }

    #[test]
    fn reads_event_log_xml() {
        let xml = "<Event xmlns='http://schemas.microsoft.com/win/2004/08/events/event'><System><Provider Name='Application Error'/><EventID>1000</EventID>\
<TimeCreated SystemTime='2026-11-08T10:12:33.1234567Z'/></System><EventData><Data Name='AppName'>ms-teams.exe</Data><Data Name='AppVersion'>1.0</Data></EventData></Event>\
<Event xmlns='x'><System><TimeCreated SystemTime='2026-11-09T00:00:00.0Z'/></System><EventData><Data>ms-teams.exe</Data></EventData></Event>\
<Event xmlns='x'><System><TimeCreated SystemTime='2026-11-09T00:00:01.0Z'/></System><EventData><Data>code.exe</Data></EventData></Event>";
        assert_eq!(eventlog::count(xml), 3);
        let apps = eventlog::first_data_values(xml);
        assert_eq!(apps, ["ms-teams.exe", "ms-teams.exe", "code.exe"]);
        assert_eq!(
            eventlog::most_common(&apps),
            Some(("ms-teams.exe".into(), 2))
        );
        let t = eventlog::times(xml);
        assert_eq!(t.len(), 3);
        assert_eq!(t[1], eventlog::iso_ms("2026-11-09T00:00:00Z").unwrap());
        assert_eq!(eventlog::iso_ms("1970-01-02T00:00:01Z"), Some(86_401_000));
        assert_eq!(eventlog::count(""), 0);
    }

    #[test]
    fn changes_are_noticed() {
        let mut f = base();
        f.battery = Some(BatteryFacts {
            design_mwh: 50_000,
            full_mwh: 37_000,
            cycles: None,
        });
        let r = assess(&f, &[], NOW);
        // First run: a mere "watch" is not announced.
        assert!(changes(&Default::default(), &r).is_empty());
        let previous = r
            .checks
            .iter()
            .map(|c| (c.id.clone(), Status::Good))
            .collect();
        let found = changes(&previous, &r);
        assert_eq!(
            found,
            vec![Change {
                id: "battery".into(),
                before: Some(Status::Good),
                after: Status::Watch
            }]
        );
        // Same statuses: nothing.
        let same = r.checks.iter().map(|c| (c.id.clone(), c.status)).collect();
        assert!(changes(&same, &r).is_empty());
    }
}
