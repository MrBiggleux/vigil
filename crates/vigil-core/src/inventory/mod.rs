//! Hardware and software inventory, AIDA64-style, with plain-English notes.
//!
//! The model is deliberately generic (sections → groups → fields / tables) so
//! the UI can render any platform's findings without knowing what they are.
//! Windows gathers rich details from WMI and the registry (`windows.rs`);
//! other platforms fall back to what `sysinfo` knows.

#[cfg(windows)]
pub(crate) mod windows;

use serde::Serialize;

use crate::format;
use crate::tr;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Inventory {
    pub sections: Vec<Section>,
    pub collected_ms: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Section {
    pub id: String,
    pub title: String,
    pub groups: Vec<Group>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Tone {
    Good,
    Neutral,
    Warning,
    Bad,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    pub id: String,
    pub title: String,
    /// One or two sentences a non-expert understands.
    pub summary: Option<String>,
    pub tone: Tone,
    pub fields: Vec<Field>,
    pub table: Option<Table>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Field {
    pub label: String,
    pub value: String,
    /// Identifying data (serial numbers, MAC/IP addresses): shown locally,
    /// never sent to the AI assistant.
    pub private: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Table {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

impl Group {
    pub fn new(id: &str, title: &str) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            summary: None,
            tone: Tone::Neutral,
            fields: Vec::new(),
            table: None,
        }
    }

    pub fn summary(mut self, text: impl Into<String>, tone: Tone) -> Self {
        self.summary = Some(text.into());
        self.tone = tone;
        self
    }

    /// Adds a field, skipping empty values so groups stay tidy.
    pub fn field(mut self, label: &str, value: impl Into<String>) -> Self {
        let value = value.into();
        if !value.trim().is_empty() {
            self.fields.push(Field {
                label: label.into(),
                value: value.trim().into(),
                private: false,
            });
        }
        self
    }

    pub fn private(mut self, label: &str, value: impl Into<String>) -> Self {
        let value = value.into();
        if !value.trim().is_empty() {
            self.fields.push(Field {
                label: label.into(),
                value: value.trim().into(),
                private: true,
            });
        }
        self
    }

    pub fn table(mut self, columns: &[&str], rows: Vec<Vec<String>>) -> Self {
        if !rows.is_empty() {
            self.table = Some(Table {
                columns: columns.iter().map(|c| c.to_string()).collect(),
                rows,
            });
        }
        self
    }

    fn is_empty(&self) -> bool {
        self.fields.is_empty() && self.table.is_none() && self.summary.is_none()
    }
}

pub(crate) fn section(id: &str, title: &str, groups: Vec<Group>) -> Section {
    Section {
        id: id.into(),
        title: title.into(),
        groups: groups.into_iter().filter(|g| !g.is_empty()).collect(),
    }
}

/// Collects everything. Takes from a fraction of a second to a few seconds
/// (WMI can be slow): call it off the UI thread.
pub fn collect() -> Inventory {
    let started = std::time::Instant::now();
    #[cfg(windows)]
    let sections = windows::collect();
    #[cfg(not(windows))]
    let sections = generic();
    Inventory {
        sections,
        collected_ms: started.elapsed().as_millis() as u64,
    }
}

/// Facts `sysinfo` can provide on every platform.
#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn generic() -> Vec<Section> {
    vec![
        section(
            "hardware",
            tr!("Hardware", "Matériel"),
            vec![
                cpu_group(),
                memory_group(),
                volumes_group(),
                network_group(),
                sensors_group(),
            ],
        ),
        section("software", tr!("Software", "Logiciels"), vec![os_group()]),
    ]
}

pub(crate) fn os_group() -> Group {
    let uptime = sysinfo::System::uptime().unwrap_or_default();
    Group::new("os", tr!("Operating system", "Système d'exploitation"))
        .field(
            tr!("Name", "Nom"),
            sysinfo::System::long_os_version().unwrap_or_default(),
        )
        .field(
            tr!("Kernel", "Noyau"),
            sysinfo::System::kernel_version().unwrap_or_default(),
        )
        .field(
            tr!("Architecture", "Architecture"),
            sysinfo::System::cpu_arch(),
        )
        .private(
            tr!("Computer name", "Nom de l'ordinateur"),
            sysinfo::System::host_name().unwrap_or_default(),
        )
        .field(tr!("Running for", "Allumé depuis"), uptime_text(uptime))
        .summary(uptime_summary(uptime).0, uptime_summary(uptime).1)
}

pub(crate) fn cpu_group() -> Group {
    let Ok(mut sys) = sysinfo::System::new_with_specifics(
        sysinfo::RefreshKind::nothing().with_cpu(sysinfo::CpuRefreshKind::everything()),
    ) else {
        return Group::new("cpu", tr!("Processor", "Processeur"));
    };
    sys.refresh_cpu_frequency();
    let cpus = sys.cpus();
    let brand = cpus
        .first()
        .map(|c| c.brand().trim().to_owned())
        .unwrap_or_default();
    let physical = sysinfo::System::physical_core_count().ok();
    Group::new("cpu", tr!("Processor", "Processeur"))
        .field(tr!("Model", "Modèle"), brand)
        .field(
            tr!("Cores", "Cœurs"),
            physical.map(|p| p.to_string()).unwrap_or_default(),
        )
        .field(tr!("Threads", "Threads"), cpus.len().to_string())
        .field(
            tr!("Current speed", "Fréquence actuelle"),
            cpus.first()
                .map(|c| ghz(c.frequency() as f64 / 1000.0))
                .unwrap_or_default(),
        )
        .summary(
            cores_summary(physical.unwrap_or(cpus.len()), cpus.len()),
            Tone::Neutral,
        )
}

#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn memory_group() -> Group {
    let Ok(sys) = sysinfo::System::new_with_specifics(
        sysinfo::RefreshKind::nothing().with_memory(sysinfo::MemoryRefreshKind::everything()),
    ) else {
        return Group::new("memory", tr!("Memory", "Mémoire"));
    };
    let total = sys.total_memory();
    let (text, tone) = ram_summary(total);
    Group::new("memory", tr!("Memory", "Mémoire"))
        .field(tr!("Installed", "Installée"), format::bytes(total))
        .field(
            tr!("Swap / page file", "Fichier d'échange"),
            format::bytes(sys.total_swap()),
        )
        .summary(text, tone)
}

pub(crate) fn volumes_group() -> Group {
    let rows = crate::disk::volumes()
        .into_iter()
        .map(|v| {
            vec![
                v.mount_point,
                v.name,
                v.kind,
                v.file_system,
                format::bytes(v.total),
                format::bytes(v.available),
            ]
        })
        .collect();
    Group::new("volumes", tr!("Drives", "Lecteurs")).table(
        &[
            tr!("Drive", "Lecteur"),
            tr!("Label", "Nom"),
            tr!("Type", "Type"),
            tr!("File system", "Système de fichiers"),
            tr!("Size", "Taille"),
            tr!("Free", "Libre"),
        ],
        rows,
    )
}

pub(crate) fn network_group() -> Group {
    let Ok(networks) = sysinfo::Networks::new_with_refreshed_list() else {
        return Group::new("network", tr!("Network", "Réseau"));
    };
    let mut rows: Vec<Vec<String>> = networks
        .iter()
        .map(|(name, data)| (name.to_string_lossy().into_owned(), data))
        .filter(|(name, _)| !name.to_lowercase().contains("loopback") && name != "lo")
        .map(|(name, data)| {
            let ips: Vec<String> = data
                .ip_networks()
                .iter()
                .map(|ip| ip.addr.to_string())
                .collect();
            vec![name, ips.join(", ")]
        })
        .collect();
    rows.sort();
    Group::new("network", tr!("Network", "Réseau"))
        .table(
            &[tr!("Interface", "Interface"), tr!("Addresses", "Adresses")],
            rows,
        )
        .summary(
            tr!(
                "Addresses are only shown here; they are never sent to the AI assistant.",
                "Les adresses ne sont affichées qu'ici\u{202f}; elles ne sont jamais envoyées à l'assistant IA."
            ),
            Tone::Neutral,
        )
}

pub(crate) fn sensors_group() -> Group {
    // The same sensors as the Overview's temperatures (crate::thermal: on
    // Windows without administrator rights too).
    let reading = crate::thermal::read(0);
    let rows: Vec<Vec<String>> = reading
        .sensors
        .iter()
        .map(|s| {
            vec![
                format!("{} — {}", s.kind.label(), s.label),
                format!("{:.0} °C", s.celsius),
                s.critical.map(|x| format!("{x:.0} °C")).unwrap_or_default(),
            ]
        })
        .collect();
    let hottest = reading
        .sensors
        .iter()
        .filter(|s| {
            matches!(
                s.kind,
                crate::thermal::Kind::Cpu
                    | crate::thermal::Kind::Gpu
                    | crate::thermal::Kind::Machine
            )
        })
        .map(|s| s.celsius)
        .fold(f32::MIN, f32::max);
    let mut group = Group::new("sensors", tr!("Temperatures", "Températures")).table(
        &[
            tr!("Sensor", "Capteur"),
            tr!("Now", "Actuelle"),
            tr!("Critical", "Critique"),
        ],
        rows,
    );
    if hottest > f32::MIN {
        group = if hottest >= 90.0 {
            group.summary(
                tr!(
                    format!("The hottest sensor reads {hottest:.0} °C: the computer is probably slowing itself down to cool off."),
                    format!("Le capteur le plus chaud indique {hottest:.0} °C\u{202f}: l'ordinateur ralentit probablement pour refroidir.")
                ),
                Tone::Bad,
            )
        } else if hottest >= 80.0 {
            group.summary(
                tr!(
                    format!("Running warm ({hottest:.0} °C). Check that the vents are not blocked."),
                    format!("Plutôt chaud ({hottest:.0} °C). Vérifiez que les aérations ne sont pas obstruées.")
                ),
                Tone::Warning,
            )
        } else {
            group.summary(
                tr!(
                    format!("Temperatures look normal (hottest {hottest:.0} °C)."),
                    format!("Les températures semblent normales (maximum {hottest:.0} °C).")
                ),
                Tone::Good,
            )
        };
    }
    group
}

// ---------- plain-English helpers (shared with windows.rs) ----------

pub(crate) fn ram_summary(total: u64) -> (String, Tone) {
    let gb = total as f64 / (1024.0 * 1024.0 * 1024.0);
    if gb < 7.5 {
        (
            tr!(
                format!(
                    "{:.0} GB is tight for office work today; browsers and Teams alone can fill it.",
                    gb
                ),
                format!(
                    "{:.0}\u{a0}Go, c'est juste pour la bureautique aujourd'hui\u{202f}; les navigateurs et Teams suffisent à les remplir.",
                    gb
                )
            ),
            Tone::Bad,
        )
    } else if gb < 15.0 {
        (
            tr!(
                format!("{:.0} GB is fine for office work, but a developer workload (IDE, Docker, browsers) will often fill it.", gb),
                format!("{:.0}\u{a0}Go suffisent pour la bureautique, mais un usage de développeur (IDE, Docker, navigateurs) les remplira souvent.", gb)
            ),
            Tone::Warning,
        )
    } else {
        (
            tr!(
                format!("{:.0} GB is comfortable for most professional work.", gb),
                format!(
                    "{:.0}\u{a0}Go, c'est confortable pour la plupart des usages professionnels.",
                    gb
                )
            ),
            Tone::Good,
        )
    }
}

pub(crate) fn cores_summary(cores: usize, threads: usize) -> String {
    if threads > cores {
        tr!(
            format!("{cores} cores that can each run two tasks at once ({threads} threads), so it can juggle many apps in parallel."),
            format!("{cores} cœurs pouvant chacun mener deux tâches à la fois ({threads} threads)\u{202f}: il peut faire tourner beaucoup d'applications en parallèle.")
        )
    } else {
        tr!(
            format!("{cores} cores: it can work on {cores} things at the very same moment."),
            format!(
                "{cores} cœurs\u{202f}: il peut traiter {cores} choses exactement au même moment."
            )
        )
    }
}

pub(crate) fn uptime_text(secs: u64) -> String {
    let days = secs / 86_400;
    let hours = (secs % 86_400) / 3600;
    if days > 0 {
        tr!(
            format!("{days} days {hours} h"),
            format!("{days} jours {hours} h")
        )
    } else {
        format!("{hours} h {} min", (secs % 3600) / 60)
    }
}

pub(crate) fn uptime_summary(secs: u64) -> (String, Tone) {
    let days = secs / 86_400;
    if days >= 7 {
        (
            tr!(
                format!("Not restarted for {days} days. A restart clears leaks and finishes pending updates; \"Shut down\" with Fast Startup does not count as a restart."),
                format!("Pas redémarré depuis {days} jours. Un redémarrage libère la mémoire perdue et termine les mises à jour en attente\u{202f}; «\u{a0}Arrêter\u{a0}» avec le démarrage rapide ne compte pas comme un redémarrage.")
            ),
            Tone::Warning,
        )
    } else {
        (
            tr!("Restarted recently enough.", "Redémarré assez récemment.").into(),
            Tone::Good,
        )
    }
}

/// `2.5` → `"2.50 GHz"` (`"2,50 GHz"` in French).
pub(crate) fn ghz(value: f64) -> String {
    let text = format!("{value:.2} GHz");
    if crate::i18n::is_fr() {
        text.replace('.', ",")
    } else {
        text
    }
}

/// `"20230512000000.000000+000"` (CIM datetime) or `"20230512"` → `"2023-05-12"`.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn date_from_compact(s: &str) -> Option<String> {
    let d: String = s.chars().take(8).collect();
    if d.len() == 8 && d.chars().all(|c| c.is_ascii_digit()) {
        Some(format!("{}-{}-{}", &d[0..4], &d[4..6], &d[6..8]))
    } else {
        None
    }
}

/// Years elapsed since a `YYYY-MM-DD` date, using the current year.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn years_since(date: &str) -> Option<u64> {
    let year: u64 = date.get(0..4)?.parse().ok()?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    let current_year = 1970 + now / 31_556_952;
    current_year.checked_sub(year)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cim_dates() {
        assert_eq!(
            date_from_compact("20230512000000.000000+000").as_deref(),
            Some("2023-05-12")
        );
        assert_eq!(date_from_compact("20230512").as_deref(), Some("2023-05-12"));
        assert_eq!(date_from_compact("n/a"), None);
    }

    #[test]
    fn summaries_read_naturally() {
        let gb = 1024 * 1024 * 1024;
        assert_eq!(ram_summary(8 * gb).1, Tone::Warning);
        assert_eq!(ram_summary(32 * gb).1, Tone::Good);
        assert!(cores_summary(4, 8).contains("8 threads"));
        assert_eq!(uptime_summary(10 * 86_400).1, Tone::Warning);
    }

    #[test]
    fn collects_something_everywhere() {
        let inv = collect();
        assert!(!inv.sections.is_empty());
        // The first section on Windows is the summary: look the hardware up.
        let hw = inv
            .sections
            .iter()
            .find(|s| s.id == "hardware")
            .expect("a hardware section");
        assert!(hw.groups.iter().any(|g| g.id == "cpu"));
        // Empty groups are dropped.
        assert!(inv
            .sections
            .iter()
            .flat_map(|s| &s.groups)
            .all(|g| !g.is_empty()));
    }
}
