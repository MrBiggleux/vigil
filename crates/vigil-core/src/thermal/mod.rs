//! Temperatures: the processor, the graphics card, the disks, the battery, and
//! the machine itself (the board's thermal zones), with a plain-language
//! verdict per component.
//!
//! Where they come from, all readable without administrator rights:
//! - every system: what `sysinfo` knows (Linux hwmon, macOS SMC);
//! - Windows: the ACPI thermal zones (performance counters), the graphics
//!   card's own sensor (the one Task Manager shows), NVMe and SATA disks
//!   (`IOCTL_STORAGE_QUERY_PROPERTY`), and, when LibreHardwareMonitor runs,
//!   its sensors (processor cores, motherboard), which Windows doesn't expose
//!   on its own.
//!
//! Reading (`read`) is kept apart from the rules (`assess`), plain functions
//! that are tested.

#[cfg(windows)]
mod windows;

use serde::Serialize;

use crate::tr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Cpu,
    Gpu,
    Disk,
    /// The board, the chassis, the ACPI thermal zones: the machine itself.
    Machine,
    Battery,
    Memory,
    Other,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Cpu => tr!("Processor", "Processeur"),
            Kind::Gpu => tr!("Graphics card", "Carte graphique"),
            Kind::Disk => tr!("Disk", "Disque"),
            Kind::Machine => tr!("Machine", "Machine"),
            Kind::Battery => tr!("Battery", "Batterie"),
            Kind::Memory => tr!("Memory", "Mémoire"),
            Kind::Other => tr!("Other", "Autre"),
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Kind::Cpu => "cpu",
            Kind::Gpu => "gpu",
            Kind::Disk => "disk",
            Kind::Machine => "machine",
            Kind::Battery => "battery",
            Kind::Memory => "memory",
            Kind::Other => "other",
        }
    }

    /// (warm, hot) in °C: warm is worth knowing, hot slows things down or
    /// wears the part.
    pub fn thresholds(self) -> (f32, f32) {
        match self {
            Kind::Cpu => (80.0, 95.0),
            Kind::Gpu => (80.0, 90.0),
            Kind::Disk => (60.0, 70.0),
            Kind::Machine => (70.0, 85.0),
            Kind::Battery => (45.0, 55.0),
            Kind::Memory => (75.0, 85.0),
            Kind::Other => (80.0, 95.0),
        }
    }

    fn order(self) -> u8 {
        match self {
            Kind::Machine => 0,
            Kind::Cpu => 1,
            Kind::Gpu => 2,
            Kind::Disk => 3,
            Kind::Memory => 4,
            Kind::Battery => 5,
            Kind::Other => 6,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Source {
    System,
    ThermalZone,
    GraphicsDriver,
    Disk,
    HardwareMonitor,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sensor {
    /// Stable across readings ("gpu:NVIDIA GeForce RTX 4060", "zone:TZ00").
    pub id: String,
    pub kind: Kind,
    /// What it measures, as the hardware names it ("Intel Core i7-1365U",
    /// "Samsung SSD 980 PRO").
    pub label: String,
    pub celsius: f32,
    /// The part's own warning / critical thresholds, when it reports them.
    pub warning: Option<f32>,
    pub critical: Option<f32>,
    /// A fan that goes with it (graphics cards).
    pub fan_rpm: Option<u32>,
    pub source: Source,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reading {
    pub at_ms: u64,
    pub sensors: Vec<Sensor>,
    /// LibreHardwareMonitor was found (processor cores, motherboard).
    pub hardware_monitor: bool,
}

/// A plausible temperature: sensors report 0, -273 or 255 when they have nothing.
fn plausible(t: f32) -> bool {
    t.is_finite() && (5.0..=125.0).contains(&t)
}

/// Guesses what a sensor measures from its name (Linux hwmon, ACPI zones…).
pub fn kind_of(name: &str) -> Kind {
    let n = name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| n.contains(w));
    if has(&["nvme", "ssd", "hdd", "disk", "drivetemp", "sata"]) {
        Kind::Disk
    } else if has(&[
        "gpu", "amdgpu", "nouveau", "radeon", "gfx", "edge", "junction",
    ]) {
        Kind::Gpu
    } else if has(&["bat"]) {
        Kind::Battery
    } else if has(&["dimm", "memory", "ram", "spd"]) {
        Kind::Memory
    } else if has(&[
        "cpu", "core", "package", "k10temp", "coretemp", "tctl", "tdie", "zenpower", "x86_pkg",
    ]) {
        Kind::Cpu
    } else if has(&[
        "acpi",
        "tz",
        "pch",
        "board",
        "chipset",
        "skin",
        "systin",
        "auxtin",
        "ambient",
        "thermal zone",
    ]) {
        Kind::Machine
    } else {
        Kind::Other
    }
}

/// Reads every sensor (a few tens of milliseconds): off the UI thread.
pub fn read(now_ms: u64) -> Reading {
    #[cfg(windows)]
    let (mut sensors, hardware_monitor) = windows::read();
    #[cfg(not(windows))]
    let (mut sensors, hardware_monitor) = (Vec::new(), false);
    // What the system itself knows (all of it on Linux and macOS; on Windows,
    // only with administrator rights, and then duplicates of the zones).
    if sensors.is_empty() {
        sensors.extend(from_sysinfo());
    }
    sensors.retain(|s| plausible(s.celsius));
    dedup(&mut sensors);
    sensors.sort_by(|a, b| {
        a.kind
            .order()
            .cmp(&b.kind.order())
            .then(b.celsius.total_cmp(&a.celsius))
    });
    Reading {
        at_ms: now_ms,
        sensors,
        hardware_monitor,
    }
}

fn from_sysinfo() -> Vec<Sensor> {
    let Ok(components) = sysinfo::Components::new_with_refreshed_list() else {
        return Vec::new();
    };
    components
        .iter()
        .filter_map(|c| {
            let t = c.temperature()?;
            let label = c.label().to_owned();
            Some(Sensor {
                id: format!("os:{label}"),
                kind: kind_of(&label),
                label,
                celsius: t,
                warning: None,
                critical: c.critical().filter(|c| plausible(*c)),
                fan_rpm: None,
                source: Source::System,
            })
        })
        .collect()
}

/// Several sources can see the same part: keep the most precise one per kind
/// (LibreHardwareMonitor, then the part's own sensor, then the zones), and
/// collapse processor cores into the package (or the hottest core).
fn dedup(sensors: &mut Vec<Sensor>) {
    let has = |sensors: &Vec<Sensor>, kind: Kind, source: Source| {
        sensors.iter().any(|s| s.kind == kind && s.source == source)
    };
    for kind in [Kind::Gpu, Kind::Disk, Kind::Cpu] {
        if has(sensors, kind, Source::HardwareMonitor) {
            sensors.retain(|s| s.kind != kind || s.source == Source::HardwareMonitor);
        }
    }
    // Processor: one line, the package if known, else the hottest core.
    let cpus: Vec<&Sensor> = sensors.iter().filter(|s| s.kind == Kind::Cpu).collect();
    if cpus.len() > 1 {
        let keep = cpus
            .iter()
            .find(|s| {
                let l = s.label.to_lowercase();
                l.contains("package") || l.contains("tctl") || l.contains("tdie")
            })
            .or_else(|| cpus.iter().max_by(|a, b| a.celsius.total_cmp(&b.celsius)))
            .map(|s| s.id.clone());
        let hottest = cpus.iter().map(|s| s.celsius).fold(f32::MIN, f32::max);
        sensors.retain(|s| s.kind != Kind::Cpu || Some(&s.id) == keep.as_ref());
        if let Some(s) = sensors.iter_mut().find(|s| s.kind == Kind::Cpu) {
            // The package reads a little under the hottest core: show the hotter.
            s.celsius = s.celsius.max(hottest);
        }
    }
    let mut seen = std::collections::HashSet::new();
    sensors.retain(|s| seen.insert(s.id.clone()));
}

// ---------- Rules ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Level {
    Cool,
    Warm,
    Hot,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SensorView {
    pub sensor: Sensor,
    pub level: Level,
    /// 0–1, where the temperature sits between 20 °C and the hot threshold.
    pub fill: f32,
    /// One sentence, when it is warm or hot.
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThermalReport {
    pub at_ms: u64,
    pub level: Level,
    /// The machine's temperature: its thermal zones, else its hottest part.
    pub machine: Option<f32>,
    pub machine_level: Level,
    pub headline: String,
    pub summary: String,
    pub sensors: Vec<SensorView>,
    /// Why some parts are missing, and what would show them.
    pub missing: Option<String>,
    pub advice: Option<String>,
}

fn level(s: &Sensor) -> Level {
    let (warm, hot) = s.kind.thresholds();
    // The part's own thresholds, when lower, are stricter: trust them.
    let hot = s.critical.map_or(hot, |c| c.min(hot).max(warm + 1.0));
    let warm = s.warning.map_or(warm, |w| w.min(warm));
    if s.celsius >= hot {
        Level::Hot
    } else if s.celsius >= warm {
        Level::Warm
    } else {
        Level::Cool
    }
}

fn note(s: &Sensor, level: Level) -> Option<String> {
    let t = format!("{:.0}\u{a0}°C", s.celsius);
    Some(match (s.kind, level) {
        (_, Level::Cool) => return None,
        (Kind::Cpu, Level::Hot) => tr!(
            format!("{t}: the processor slows itself down to cool off."),
            format!("{t} : le processeur ralentit pour refroidir.")
        ),
        (Kind::Gpu, Level::Hot) => tr!(
            format!("{t}: the graphics card is at its limit (games, video, several screens)."),
            format!("{t} : la carte graphique est à sa limite (jeux, vidéo, plusieurs écrans).")
        ),
        (Kind::Disk, Level::Hot) => tr!(
            format!("{t}: the disk slows down to protect itself, and wears faster."),
            format!("{t} : le disque ralentit pour se protéger, et s'use plus vite.")
        ),
        (Kind::Battery, _) => tr!(
            format!("{t}: heat wears a battery out; avoid charging it in a warm place."),
            format!(
                "{t} : la chaleur use la batterie ; évitez de la charger dans un endroit chaud."
            )
        ),
        (_, Level::Hot) => tr!(format!("{t}: hot."), format!("{t} : chaud.")),
        (_, Level::Warm) => tr!(
            format!("{t}: warm, but within what it is built for."),
            format!("{t} : chaud, mais dans ce pour quoi il est conçu.")
        ),
    })
}

/// Reads the sensors in plain language.
pub fn assess(r: &Reading) -> ThermalReport {
    let sensors: Vec<SensorView> = r
        .sensors
        .iter()
        .map(|s| {
            let level = level(s);
            let (_, hot) = s.kind.thresholds();
            SensorView {
                sensor: s.clone(),
                level,
                fill: ((s.celsius - 20.0) / (hot - 20.0)).clamp(0.02, 1.0),
                note: note(s, level),
            }
        })
        .collect();
    let overall = sensors.iter().map(|v| v.level).max().unwrap_or(Level::Cool);
    let machine = r
        .sensors
        .iter()
        .filter(|s| s.kind == Kind::Machine)
        .map(|s| s.celsius)
        .reduce(f32::max)
        .or_else(|| r.sensors.iter().map(|s| s.celsius).reduce(f32::max));
    let machine_level = machine.map_or(Level::Cool, |t| {
        let (warm, hot) = Kind::Machine.thresholds();
        if t >= hot {
            Level::Hot
        } else if t >= warm {
            Level::Warm
        } else {
            Level::Cool
        }
    });
    let hottest = sensors
        .iter()
        .filter(|v| v.level == overall)
        .max_by(|a, b| a.sensor.celsius.total_cmp(&b.sensor.celsius));

    let (headline, summary) = match (sensors.is_empty(), overall, hottest) {
        (true, _, _) => (
            tr!("No temperature available", "Aucune température disponible").to_owned(),
            tr!(
                "This PC doesn't share its temperatures with ordinary apps.",
                "Ce PC ne communique pas ses températures aux applications ordinaires."
            )
            .to_owned(),
        ),
        (false, Level::Cool, _) => (
            tr!("Everything is cool", "Tout est au frais").to_owned(),
            tr!(
                "Every part is well within its normal temperature.",
                "Chaque composant est largement dans sa température normale."
            )
            .to_owned(),
        ),
        (false, Level::Warm, Some(h)) => (
            tr!(
                format!("{} is warm", h.sensor.kind.label()),
                format!("{} : chaud", h.sensor.kind.label())
            ),
            tr!(
                "Warm, not worrying: parts are built for it. Keep the vents clear.",
                "Chaud, sans gravité : les composants sont faits pour ça. Gardez les aérations dégagées."
            )
            .to_owned(),
        ),
        (false, _, Some(h)) => (
            tr!(
                format!("{} is hot ({:.0}\u{a0}°C)", h.sensor.kind.label(), h.sensor.celsius),
                format!("{} : très chaud ({:.0}\u{a0}°C)", h.sensor.kind.label(), h.sensor.celsius)
            ),
            tr!(
                "When a part gets this hot, it slows itself down: the PC feels sluggish, and the fans run loud.",
                "À cette température, le composant ralentit pour se protéger : le PC paraît lent, et les ventilateurs soufflent fort."
            )
            .to_owned(),
        ),
        (false, _, None) => (String::new(), String::new()),
    };
    let advice = (overall == Level::Hot).then(|| {
        tr!(
            "Clear the air vents, don't use a laptop on a soft surface (bed, sofa), and close what keeps the processor or the graphics card busy. If it stays hot when idle, the fans need cleaning: ask IT.",
            "Dégagez les aérations, n'utilisez pas un portable sur une surface molle (lit, canapé), et fermez ce qui occupe le processeur ou la carte graphique. S'il reste chaud au repos, les ventilateurs ont besoin d'un nettoyage : demandez au service informatique."
        )
        .to_owned()
    });
    let has_cpu = r.sensors.iter().any(|s| s.kind == Kind::Cpu);
    let missing = (cfg!(windows) && !has_cpu && !r.hardware_monitor).then(|| {
        tr!(
            "Windows doesn't give apps the processor's own temperature. Install LibreHardwareMonitor (free, open source) and leave it running: Vigil then shows the processor and the motherboard too.",
            "Windows ne donne pas aux applications la température propre du processeur. Installez LibreHardwareMonitor (gratuit, libre) et laissez-le tourner : Vigil affiche alors aussi le processeur et la carte mère."
        )
        .to_owned()
    });
    ThermalReport {
        at_ms: r.at_ms,
        level: overall,
        machine,
        machine_level,
        headline,
        summary,
        sensors,
        missing,
        advice,
    }
}

/// For the AI: one line per sensor, in English.
pub fn lines(r: &Reading) -> Vec<String> {
    r.sensors
        .iter()
        .map(|s| {
            let (warm, hot) = s.kind.thresholds();
            format!(
                "{} ({}): {:.0} °C (warm from {warm:.0}, hot from {hot:.0}){}",
                s.kind.key(),
                s.label,
                s.celsius,
                s.fan_rpm
                    .map(|f| format!(", fan {f} rpm"))
                    .unwrap_or_default()
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sensor(id: &str, kind: Kind, label: &str, t: f32, source: Source) -> Sensor {
        Sensor {
            id: id.into(),
            kind,
            label: label.into(),
            celsius: t,
            warning: None,
            critical: None,
            fan_rpm: None,
            source,
        }
    }

    #[test]
    fn names_tell_what_is_measured() {
        assert_eq!(kind_of("coretemp Package id 0"), Kind::Cpu);
        assert_eq!(kind_of("k10temp Tctl"), Kind::Cpu);
        assert_eq!(kind_of("nvme Composite Samsung SSD 980"), Kind::Disk);
        assert_eq!(kind_of("amdgpu edge"), Kind::Gpu);
        assert_eq!(kind_of("acpitz temp1"), Kind::Machine);
        assert_eq!(kind_of("BAT0"), Kind::Battery);
    }

    #[test]
    fn cores_collapse_into_the_processor_and_sources_into_the_best() {
        let mut s = vec![
            sensor(
                "lhm:cpu/pkg",
                Kind::Cpu,
                "CPU Package",
                70.0,
                Source::HardwareMonitor,
            ),
            sensor(
                "lhm:cpu/c1",
                Kind::Cpu,
                "Core #1",
                78.0,
                Source::HardwareMonitor,
            ),
            sensor(
                "lhm:cpu/c2",
                Kind::Cpu,
                "Core #2",
                74.0,
                Source::HardwareMonitor,
            ),
            sensor(
                "gpu:RTX",
                Kind::Gpu,
                "RTX 4060",
                60.0,
                Source::GraphicsDriver,
            ),
            sensor(
                "lhm:gpu",
                Kind::Gpu,
                "GPU Core",
                61.0,
                Source::HardwareMonitor,
            ),
            sensor(
                "zone:TZ00",
                Kind::Machine,
                "TZ00",
                55.0,
                Source::ThermalZone,
            ),
        ];
        dedup(&mut s);
        let cpus: Vec<_> = s.iter().filter(|x| x.kind == Kind::Cpu).collect();
        assert_eq!(cpus.len(), 1);
        assert_eq!(cpus[0].label, "CPU Package");
        assert_eq!(cpus[0].celsius, 78.0, "the hottest core shows");
        let gpus: Vec<_> = s.iter().filter(|x| x.kind == Kind::Gpu).collect();
        assert_eq!(gpus.len(), 1);
        assert_eq!(gpus[0].source, Source::HardwareMonitor);
        assert!(s.iter().any(|x| x.kind == Kind::Machine));
    }

    #[test]
    fn levels_follow_each_part() {
        let r = Reading {
            at_ms: 0,
            sensors: vec![
                sensor("zone", Kind::Machine, "TZ00", 52.0, Source::ThermalZone),
                sensor("cpu", Kind::Cpu, "CPU", 82.0, Source::HardwareMonitor),
                sensor("disk", Kind::Disk, "NVMe", 72.0, Source::Disk),
            ],
            hardware_monitor: true,
        };
        let a = assess(&r);
        assert_eq!(
            a.level,
            Level::Hot,
            "a disk at 72 °C is hot, a processor at 82 °C only warm"
        );
        assert_eq!(a.machine, Some(52.0));
        assert!(a.headline.contains("Disk"));
        assert!(a.advice.is_some());
        let cpu = a
            .sensors
            .iter()
            .find(|v| v.sensor.kind == Kind::Cpu)
            .unwrap();
        assert_eq!(cpu.level, Level::Warm);

        let cool = assess(&Reading {
            at_ms: 0,
            sensors: vec![sensor(
                "zone",
                Kind::Machine,
                "TZ00",
                45.0,
                Source::ThermalZone,
            )],
            hardware_monitor: false,
        });
        assert_eq!(cool.level, Level::Cool);
        assert!(cool.advice.is_none());
        assert!(assess(&Reading::default())
            .headline
            .contains("No temperature"));
    }

    #[test]
    fn a_part_s_own_threshold_wins_when_stricter() {
        let mut disk = sensor("disk", Kind::Disk, "NVMe", 66.0, Source::Disk);
        assert_eq!(level(&disk), Level::Warm);
        disk.critical = Some(65.0);
        assert_eq!(level(&disk), Level::Hot);
    }
}
