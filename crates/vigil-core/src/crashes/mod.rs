//! Why did the PC crash? Blue screens, sudden stops and forced shutdowns of
//! the last 30 days, read from Windows' event logs, with what happened around
//! each one (hardware errors, disk errors, graphics driver resets, driver and
//! Windows updates, memory running out) and what Vigil itself measured just
//! before.
//!
//! Three steps, kept apart so the rules can be tested anywhere:
//! - collection (`gather`, `wevtutil` on Windows) returns raw event XML;
//! - [`parse`] turns it into [`Facts`]: incidents and clues;
//! - [`assess`] reads them in plain language (the stop code's meaning, the
//!   likely causes) and writes the [`dossier`] the AI assistant investigates
//!   from. Nothing identifying goes into it: no computer or user name, no
//!   file path, no device serial number.

mod apps;
#[cfg(windows)]
pub(crate) mod windows;

pub use apps::{
    app_figures, assess as apps_assess, exception, module_kind, AppCause, AppCrash, AppFault,
    AppView, AppsReport, Change, FaultKind, ModuleKind, SharedModule,
};

use std::collections::HashMap;

use serde::Serialize;

use crate::health::eventlog;
use crate::tr;

pub const DAYS: u64 = 30;
/// App crashes, freezes and failed starts are read over the same period.
pub const APP_DAYS: u64 = DAYS;
const MIN_MS: u64 = 60_000;
const DAY_MS: u64 = 86_400_000;
/// A blue screen is logged twice at the next start (Kernel-Power 41 and
/// BugCheck 1001), a few seconds to minutes apart: one incident.
const SAME_BOOT_MS: u64 = 10 * MIN_MS;
/// Clues this long before a crash are tied to it.
const BEFORE_MS: u64 = 30 * MIN_MS;
/// A driver or Windows update this long before a crash is worth mentioning.
const CHANGE_BEFORE_MS: u64 = 3 * DAY_MS;
/// Repeats of the same clue this close together are one clue.
const CLUE_MERGE_MS: u64 = 10 * MIN_MS;

// ---------- Facts ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Cause {
    /// Processor, motherboard, a device reporting hardware errors.
    Hardware,
    /// A driver (not graphics).
    Driver,
    Graphics,
    Disk,
    /// Memory modules, or memory running out.
    Memory,
    /// Power supply, battery, sleep and wake.
    Power,
    Heat,
    /// Windows itself, an app, an update.
    Software,
}

impl Cause {
    pub const ALL: [Cause; 8] = [
        Cause::Hardware,
        Cause::Driver,
        Cause::Graphics,
        Cause::Disk,
        Cause::Memory,
        Cause::Power,
        Cause::Heat,
        Cause::Software,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Cause::Hardware => "hardware",
            Cause::Driver => "driver",
            Cause::Graphics => "graphics",
            Cause::Disk => "disk",
            Cause::Memory => "memory",
            Cause::Power => "power",
            Cause::Heat => "heat",
            Cause::Software => "software",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Cause::Hardware => tr!("Hardware", "Matériel"),
            Cause::Driver => tr!("A driver", "Un pilote"),
            Cause::Graphics => tr!("Graphics", "Graphique"),
            Cause::Disk => tr!("Disk", "Disque"),
            Cause::Memory => tr!("Memory", "Mémoire"),
            Cause::Power => tr!("Power", "Alimentation"),
            Cause::Heat => tr!("Overheating", "Surchauffe"),
            Cause::Software => tr!("Software", "Logiciel"),
        }
    }

    fn english(self) -> &'static str {
        match self {
            Cause::Hardware => "hardware (processor, motherboard, a device)",
            Cause::Driver => "a driver",
            Cause::Graphics => "graphics card or its driver",
            Cause::Disk => "disk or storage driver",
            Cause::Memory => "memory (RAM modules, or memory running out)",
            Cause::Power => "power (power supply, battery, sleep/wake)",
            Cause::Heat => "overheating",
            Cause::Software => "software (Windows, an app, an update)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum IncidentKind {
    /// Windows stopped on an error and showed a blue screen (a stop code).
    BlueScreen,
    /// The PC stopped without warning and without a stop code: power cut,
    /// hard freeze, hardware reset.
    SuddenStop,
    /// Someone held the power button: usually because the PC was frozen.
    PowerButton,
}

/// One crash: Windows noticed it at the next start.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Incident {
    /// When Windows started again and logged it.
    pub logged_ms: u64,
    /// The last sign of life before (the last event Windows wrote, or the last
    /// thing Vigil measured), when known: the crash happened just after.
    pub last_alive_ms: Option<u64>,
    pub kind: IncidentKind,
    pub stop_code: Option<u32>,
    /// The stop code's four parameters, as Windows wrote them.
    pub params: Vec<String>,
    /// Happened while going to sleep, sleeping or waking up.
    pub during_sleep: bool,
    /// A memory dump was written (useful to IT or a technician).
    pub dump: bool,
}

impl Incident {
    /// The best guess of when it happened.
    pub fn at_ms(&self) -> u64 {
        self.last_alive_ms.unwrap_or(self.logged_ms)
    }
}

/// Something in the logs that can explain a crash.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Clue {
    pub at_ms: u64,
    pub kind: ClueKind,
    /// How many times in a row (merged repeats).
    pub count: u32,
    /// A name that goes with it: the driver's provider and version, the
    /// update's title, the live kernel event's code.
    pub what: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ClueKind {
    /// WHEA: an uncorrectable hardware error.
    HardwareFatal,
    /// WHEA: a corrected processor or bus (PCIe) error.
    HardwareCorrected,
    /// WHEA 47: a corrected memory error.
    MemoryCorrected,
    /// Windows' memory test found errors.
    MemoryTestFailed,
    MemoryTestPassed,
    /// Bad blocks, read/write errors, controller resets.
    DiskError,
    /// The file system found damage.
    FileSystemError,
    /// The crash dump could not be written (often a disk or page-file problem).
    DumpFailed,
    /// The graphics driver stopped responding and was restarted.
    GraphicsReset,
    /// A "live kernel event": a driver or device hung without a blue screen.
    LiveKernelEvent,
    /// The firmware limited the processor's speed (heat or power).
    Throttled,
    /// Windows ran low on virtual memory.
    LowMemory,
    /// A driver was installed or updated.
    DriverInstalled,
    /// A Windows update was installed.
    UpdateInstalled,
    /// A Windows service stopped unexpectedly.
    ServiceCrashed,
}

impl ClueKind {
    /// What it points to, and how strongly (3 strong, 1 a hint).
    fn points(self) -> &'static [(Cause, u32)] {
        match self {
            ClueKind::HardwareFatal => &[(Cause::Hardware, 4), (Cause::Heat, 1), (Cause::Power, 1)],
            ClueKind::HardwareCorrected => &[(Cause::Hardware, 2)],
            ClueKind::MemoryCorrected | ClueKind::MemoryTestFailed => &[(Cause::Memory, 3)],
            ClueKind::MemoryTestPassed => &[],
            ClueKind::DiskError => &[(Cause::Disk, 3)],
            ClueKind::FileSystemError => &[(Cause::Disk, 2), (Cause::Software, 1)],
            ClueKind::DumpFailed => &[(Cause::Disk, 1)],
            ClueKind::GraphicsReset => &[(Cause::Graphics, 3)],
            ClueKind::LiveKernelEvent => &[(Cause::Driver, 1)],
            // Common on laptops: a hint, not proof.
            ClueKind::Throttled => &[(Cause::Heat, 1)],
            ClueKind::LowMemory => &[(Cause::Memory, 2)],
            ClueKind::DriverInstalled => &[(Cause::Driver, 2)],
            ClueKind::UpdateInstalled => &[(Cause::Software, 1), (Cause::Driver, 1)],
            ClueKind::ServiceCrashed => &[(Cause::Software, 1)],
        }
    }

    pub fn text(self) -> &'static str {
        match self {
            ClueKind::HardwareFatal => tr!(
                "The hardware reported an error it could not correct",
                "Le matériel a signalé une erreur qu'il n'a pas pu corriger"
            ),
            ClueKind::HardwareCorrected => tr!(
                "The processor or a device corrected a hardware error",
                "Le processeur ou un périphérique a corrigé une erreur matérielle"
            ),
            ClueKind::MemoryCorrected => tr!(
                "The memory corrected an error",
                "La mémoire a corrigé une erreur"
            ),
            ClueKind::MemoryTestFailed => tr!(
                "Windows' memory test found errors",
                "Le test de mémoire de Windows a trouvé des erreurs"
            ),
            ClueKind::MemoryTestPassed => tr!(
                "Windows' memory test found no error",
                "Le test de mémoire de Windows n'a trouvé aucune erreur"
            ),
            ClueKind::DiskError => tr!(
                "The disk had trouble reading or writing",
                "Le disque a eu du mal à lire ou à écrire"
            ),
            ClueKind::FileSystemError => tr!(
                "Windows found damage in the file system",
                "Windows a trouvé des dégâts dans le système de fichiers"
            ),
            ClueKind::DumpFailed => tr!(
                "Windows couldn't save the crash details",
                "Windows n'a pas pu enregistrer les détails du plantage"
            ),
            ClueKind::GraphicsReset => tr!(
                "The graphics driver stopped responding and was restarted",
                "Le pilote graphique a cessé de répondre et a été redémarré"
            ),
            ClueKind::LiveKernelEvent => tr!(
                "A driver or device hung, without a blue screen",
                "Un pilote ou un périphérique s'est bloqué, sans écran bleu"
            ),
            ClueKind::Throttled => tr!(
                "The processor was slowed down by the firmware (heat or power)",
                "Le processeur a été ralenti par le micrologiciel (chaleur ou alimentation)"
            ),
            ClueKind::LowMemory => tr!(
                "Windows ran low on virtual memory",
                "Windows a manqué de mémoire virtuelle"
            ),
            ClueKind::DriverInstalled => tr!("A driver was installed", "Un pilote a été installé"),
            ClueKind::UpdateInstalled => tr!(
                "A Windows update was installed",
                "Une mise à jour Windows a été installée"
            ),
            ClueKind::ServiceCrashed => tr!(
                "A Windows service stopped unexpectedly",
                "Un service Windows s'est arrêté de façon inattendue"
            ),
        }
    }

    fn english(self) -> &'static str {
        match self {
            ClueKind::HardwareFatal => "WHEA fatal (uncorrected) hardware error",
            ClueKind::HardwareCorrected => "WHEA corrected processor/bus (PCIe) error",
            ClueKind::MemoryCorrected => "WHEA corrected memory error",
            ClueKind::MemoryTestFailed => "Windows Memory Diagnostic detected errors",
            ClueKind::MemoryTestPassed => "Windows Memory Diagnostic found no errors",
            ClueKind::DiskError => "disk I/O error (bad block, controller error or reset)",
            ClueKind::FileSystemError => "NTFS file system corruption reported",
            ClueKind::DumpFailed => "crash dump could not be written (volmgr)",
            ClueKind::GraphicsReset => "graphics driver timeout and recovery (TDR)",
            ClueKind::LiveKernelEvent => {
                "live kernel event (a driver/device hang without a blue screen)"
            }
            ClueKind::Throttled => {
                "processor speed limited by firmware (Kernel-Processor-Power 37)"
            }
            ClueKind::LowMemory => "low virtual memory (Resource-Exhaustion-Detector 2004)",
            ClueKind::DriverInstalled => "driver installed or updated",
            ClueKind::UpdateInstalled => "Windows update installed",
            ClueKind::ServiceCrashed => "a service terminated unexpectedly",
        }
    }

    /// Changes (installs) are looked for over days before a crash, not minutes.
    fn is_change(self) -> bool {
        matches!(self, ClueKind::DriverInstalled | ClueKind::UpdateInstalled)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Facts {
    /// Could the event logs be read at all?
    pub available: bool,
    pub incidents: Vec<Incident>,
    /// Stops Windows logged as unexpected (Kernel-Power 41, no stop code)
    /// although someone had asked to shut down or restart: when it logged
    /// them. Not crashes — the shutdown didn't finish cleanly (Fast Startup,
    /// a driver that blocks the shutdown, power cut right after).
    pub unfinished_shutdowns: Vec<u64>,
    pub clues: Vec<Clue>,
    pub apps: Vec<AppCrash>,
}

/// What Vigil measured in the minutes before a crash (from its history).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadBefore {
    /// The last measurement, Unix ms.
    pub last_ms: u64,
    pub cpu_max: f32,
    pub memory_max: f32,
    pub commit_max: Option<f32>,
    /// (app, memory MB, CPU %) of the heaviest apps.
    pub apps: Vec<(String, u64, f32)>,
}

// ---------- Collection ----------

/// The raw logs, as `wevtutil qe … /f:xml` returns them.
#[derive(Debug, Default)]
pub struct Logs {
    /// Kernel-Power 41 and BugCheck 1001.
    pub crashes: String,
    /// Hardware, disk, graphics, power, memory, driver and update events.
    pub clues: String,
    /// Application log: Application Error 1000, Application Hang 1002,
    /// Windows Error Reporting 1001 (live kernel events).
    pub apps: String,
    /// Starts (Kernel-General 12) and shutdown requests: User32 1074 (an app
    /// or the Start menu asked to shut down or restart), Kernel-General 13
    /// (Windows shutting down), EventLog 6006, Kernel-Power 109.
    pub power: String,
    /// Could the System log be read?
    pub readable: bool,
}

/// Reads the event logs (a few seconds): off the UI thread.
pub fn gather() -> Facts {
    #[cfg(windows)]
    {
        windows::gather()
    }
    #[cfg(not(windows))]
    {
        Facts::default()
    }
}

// ---------- Parsing ----------

/// One `<Event>` of wevtutil's output.
struct Ev<'a>(&'a str);

impl<'a> Ev<'a> {
    fn all(xml: &'a str) -> impl Iterator<Item = Ev<'a>> {
        xml.split("<Event ").skip(1).map(Ev)
    }

    fn provider(&self) -> &'a str {
        attr(self.0, "<Provider Name=").unwrap_or("")
    }

    fn id(&self) -> u32 {
        let Some(start) = self.0.find("<EventID") else {
            return 0;
        };
        let rest = &self.0[start..];
        rest.find('>')
            .and_then(|i| rest[i + 1..].split('<').next())
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(0)
    }

    fn time(&self) -> u64 {
        eventlog::times(self.0).into_iter().next().unwrap_or(0)
    }

    /// `<Data Name='x'>v</Data>` or `<x>v</x>` (UserData).
    fn field(&self, name: &str) -> Option<String> {
        for open in [
            format!("<Data Name='{name}'>"),
            format!("<Data Name=\"{name}\">"),
            format!("<{name}>"),
        ] {
            if let Some(i) = self.0.find(&open) {
                let rest = &self.0[i + open.len()..];
                let v = rest.split('<').next().unwrap_or("").trim();
                return (!v.is_empty()).then(|| unescape(v));
            }
        }
        None
    }

    /// The `<Data>` values in order (named or not).
    fn values(&self) -> Vec<String> {
        let Some(data) = self.0.split("<EventData>").nth(1) else {
            return Vec::new();
        };
        let data = data.split("</EventData>").next().unwrap_or("");
        data.split("<Data")
            .skip(1)
            .map(|d| {
                let Some(close) = d.find('>') else {
                    return String::new();
                };
                if d[..close].ends_with('/') {
                    return String::new();
                }
                unescape(d[close + 1..].split("</Data>").next().unwrap_or("").trim())
            })
            .collect()
    }
}

fn attr<'a>(xml: &'a str, key: &str) -> Option<&'a str> {
    let rest = &xml[xml.find(key)? + key.len()..];
    let quote = rest.chars().next()?;
    rest.get(1..)?.split(quote).next()
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// "C:\\Program Files\\x\\app.exe" → "app.exe": never a path in the dossier.
fn file_name(s: &str) -> String {
    s.rsplit(['\\', '/']).next().unwrap_or(s).trim().to_owned()
}

/// "159", "0x9f", "0x0000009f (0x…, …)" → 0x9F.
fn parse_code(s: &str) -> Option<u32> {
    let s = s.trim();
    let first = s.split([' ', '(', ',']).next().unwrap_or("");
    if let Some(hex) = first
        .strip_prefix("0x")
        .or_else(|| first.strip_prefix("0X"))
    {
        u64::from_str_radix(hex, 16).ok().map(|v| v as u32)
    } else {
        first.parse::<u64>().ok().map(|v| v as u32)
    }
}

/// "0x0000009f (0x0000000000000003, 0xffff…, …)" → the parameters.
fn parse_params(s: &str) -> Vec<String> {
    s.split_once('(')
        .map(|(_, rest)| {
            rest.trim_end_matches(')')
                .split(',')
                .map(|p| p.trim().to_owned())
                .filter(|p| !p.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// Turns the raw logs into incidents and clues. `last_alive` gives the last
/// sign of life before a moment (the logged time of a crash), when known.
pub fn parse(logs: &Logs, last_alive: &dyn Fn(u64) -> Option<u64>) -> Facts {
    let mut incidents: Vec<Incident> = Vec::new();
    // Kernel-Power 41 first (one per unexpected start), then BugCheck 1001
    // merged into the incident of the same start.
    let mut bugchecks = Vec::new();
    for ev in Ev::all(&logs.crashes) {
        let t = ev.time();
        match (ev.provider(), ev.id()) {
            ("Microsoft-Windows-Kernel-Power", 41) => {
                let code = ev
                    .field("BugcheckCode")
                    .and_then(|c| parse_code(&c))
                    .filter(|c| *c != 0);
                let button = ev.field("PowerButtonTimestamp").is_some_and(|v| v != "0");
                let sleep = ev
                    .field("SleepInProgress")
                    .is_some_and(|v| v != "0" && v != "false");
                let params = (1..=4)
                    .filter_map(|i| ev.field(&format!("BugcheckParameter{i}")))
                    .collect::<Vec<_>>();
                incidents.push(Incident {
                    logged_ms: t,
                    last_alive_ms: None,
                    kind: if code.is_some() {
                        IncidentKind::BlueScreen
                    } else if button {
                        IncidentKind::PowerButton
                    } else {
                        IncidentKind::SuddenStop
                    },
                    stop_code: code,
                    params: if code.is_some() { params } else { Vec::new() },
                    during_sleep: sleep,
                    dump: false,
                });
            }
            (p, 1001) if p.contains("WER-SystemErrorReporting") || p == "BugCheck" => {
                let param1 = ev.field("param1").unwrap_or_default();
                let dump = ev.field("param2").is_some_and(|d| !d.is_empty());
                bugchecks.push((t, parse_code(&param1), parse_params(&param1), dump));
            }
            _ => {}
        }
    }
    for (t, code, params, dump) in bugchecks {
        if let Some(i) = incidents
            .iter_mut()
            .filter(|i| i.logged_ms.abs_diff(t) <= SAME_BOOT_MS)
            .min_by_key(|i| i.logged_ms.abs_diff(t))
        {
            i.kind = IncidentKind::BlueScreen;
            if code.is_some() {
                i.stop_code = code;
            }
            if !params.is_empty() {
                i.params = params;
            }
            i.dump |= dump;
        } else {
            // A blue screen without Kernel-Power 41 (rare, but possible).
            incidents.push(Incident {
                logged_ms: t,
                last_alive_ms: None,
                kind: IncidentKind::BlueScreen,
                stop_code: code,
                params,
                during_sleep: false,
                dump,
            });
        }
    }
    // A stop without a stop code after a shutdown was asked for is not a
    // crash: the shutdown didn't finish cleanly.
    let (starts, requests) = power_events(&logs.power);
    let mut unfinished_shutdowns = Vec::new();
    incidents.retain(|i| {
        let asked = i.kind != IncidentKind::BlueScreen
            && shutdown_was_requested(i.logged_ms, &starts, &requests);
        if asked {
            unfinished_shutdowns.push(i.logged_ms);
        }
        !asked
    });
    unfinished_shutdowns.sort_unstable_by(|a, b| b.cmp(a));
    for i in &mut incidents {
        i.last_alive_ms = last_alive(i.logged_ms).filter(|a| *a < i.logged_ms);
    }
    incidents.sort_by_key(|i| std::cmp::Reverse(i.logged_ms));

    // Clues.
    let mut clues: Vec<Clue> = Vec::new();
    for ev in Ev::all(&logs.clues).chain(Ev::all(&logs.apps)) {
        let (p, id) = (ev.provider(), ev.id());
        let kind = match (p, id) {
            ("Microsoft-Windows-WHEA-Logger", 18 | 20 | 1) => ClueKind::HardwareFatal,
            ("Microsoft-Windows-WHEA-Logger", 47) => ClueKind::MemoryCorrected,
            ("Microsoft-Windows-WHEA-Logger", _) => ClueKind::HardwareCorrected,
            ("Microsoft-Windows-MemoryDiagnostics-Results", 1101) => ClueKind::MemoryTestPassed,
            ("Microsoft-Windows-MemoryDiagnostics-Results", 1102) => ClueKind::MemoryTestFailed,
            ("disk", 7 | 11 | 51 | 52 | 153 | 154) => ClueKind::DiskError,
            ("stornvme" | "storahci" | "iaStorA" | "iaStorAC", 11 | 129) => ClueKind::DiskError,
            ("Ntfs" | "Microsoft-Windows-Ntfs", 55 | 98 | 137 | 140) => ClueKind::FileSystemError,
            ("volmgr", 46 | 161 | 162) => ClueKind::DumpFailed,
            ("Display", 4101) | ("nvlddmkm", 13 | 14 | 153) | ("amdkmdag" | "amdwddmg", 4101) => {
                ClueKind::GraphicsReset
            }
            ("Microsoft-Windows-Kernel-Processor-Power", 37) => ClueKind::Throttled,
            ("Microsoft-Windows-Resource-Exhaustion-Detector", 2004) => ClueKind::LowMemory,
            ("Microsoft-Windows-UserPnp", 20001 | 20003) => ClueKind::DriverInstalled,
            ("Microsoft-Windows-WindowsUpdateClient", 19) => ClueKind::UpdateInstalled,
            ("Service Control Manager", 7031 | 7034) => ClueKind::ServiceCrashed,
            ("Windows Error Reporting", 1001) => {
                let v = ev.values();
                if !v.iter().take(4).any(|x| x == "LiveKernelEvent") {
                    continue;
                }
                ClueKind::LiveKernelEvent
            }
            _ => continue,
        };
        let what = match kind {
            ClueKind::DriverInstalled => {
                let parts: Vec<String> = [
                    "DriverDescription",
                    "DeviceDescription",
                    "DriverProvider",
                    "DriverVersion",
                ]
                .iter()
                .filter_map(|k| ev.field(k))
                .collect();
                (!parts.is_empty()).then(|| parts.join(" "))
            }
            ClueKind::UpdateInstalled => ev.field("updateTitle"),
            ClueKind::LiveKernelEvent => {
                let v = ev.values();
                v.get(5)
                    .filter(|c| !c.is_empty())
                    .map(|c| format!("code {c}"))
            }
            ClueKind::ServiceCrashed => ev
                .field("param1")
                .or_else(|| ev.values().into_iter().next()),
            ClueKind::DiskError | ClueKind::GraphicsReset => Some(p.to_owned()),
            _ => None,
        };
        let kind = match (kind, &what) {
            // 117 and 141: the graphics engine hung.
            (ClueKind::LiveKernelEvent, Some(w))
                if ["code 117", "code 141", "code 1a1", "code 1A1"].contains(&w.as_str()) =>
            {
                ClueKind::GraphicsReset
            }
            _ => kind,
        };
        let t = ev.time();
        if let Some(c) = clues
            .iter_mut()
            .rev()
            .find(|c| c.kind == kind && c.what == what && c.at_ms.abs_diff(t) <= CLUE_MERGE_MS)
        {
            c.count += 1;
            c.at_ms = c.at_ms.max(t);
            continue;
        }
        clues.push(Clue {
            at_ms: t,
            kind,
            count: 1,
            what,
        });
    }
    clues.sort_by_key(|c| std::cmp::Reverse(c.at_ms));

    let apps = apps::parse(logs);

    Facts {
        available: logs.readable,
        incidents,
        unfinished_shutdowns,
        clues,
        apps,
    }
}

/// The starts and the shutdown requests of the logs, oldest first.
fn power_events(xml: &str) -> (Vec<u64>, Vec<u64>) {
    let (mut starts, mut requests) = (Vec::new(), Vec::new());
    for ev in Ev::all(xml) {
        match (ev.provider(), ev.id()) {
            ("Microsoft-Windows-Kernel-General", 12) => starts.push(ev.time()),
            ("User32", 1074)
            | ("Microsoft-Windows-Kernel-General", 13)
            | ("EventLog", 6006)
            | ("Microsoft-Windows-Kernel-Power", 109) => requests.push(ev.time()),
            _ => {}
        }
    }
    starts.sort_unstable();
    requests.sort_unstable();
    (starts, requests)
}

/// Was a shutdown or restart asked for in the session that ended before the
/// start that logged `logged_ms`?
fn shutdown_was_requested(logged_ms: u64, starts: &[u64], requests: &[u64]) -> bool {
    // The start that logged it (Kernel-Power 41 comes a little after).
    let Some(start) = starts
        .iter()
        .rev()
        .find(|s| **s <= logged_ms && logged_ms - **s <= SAME_BOOT_MS * 3)
    else {
        return false;
    };
    // The session before it began at the start before (or before the logs).
    let previous = starts.iter().rev().find(|s| **s < *start).copied().unwrap_or(0);
    requests.iter().any(|r| *r > previous && *r < *start)
}

// ---------- Stop codes ----------

/// What a stop code means, in plain words.
pub struct StopCode {
    pub code: u32,
    pub name: &'static str,
    pub causes: &'static [Cause],
    pub en: &'static str,
    pub fr: &'static str,
}

const STOP_CODES: &[StopCode] = &[
    StopCode { code: 0x0A, name: "IRQL_NOT_LESS_OR_EQUAL", causes: &[Cause::Driver, Cause::Memory],
        en: "A driver touched memory it was not allowed to. Usually a faulty or outdated driver, sometimes failing memory.",
        fr: "Un pilote a touché une zone de mémoire interdite. En général un pilote défectueux ou ancien, parfois une mémoire défaillante." },
    StopCode { code: 0x19, name: "BAD_POOL_HEADER", causes: &[Cause::Driver, Cause::Memory],
        en: "Windows' memory bookkeeping was damaged, most often by a driver.",
        fr: "La comptabilité de la mémoire de Windows a été abîmée, le plus souvent par un pilote." },
    StopCode { code: 0x1A, name: "MEMORY_MANAGEMENT", causes: &[Cause::Memory, Cause::Driver],
        en: "Windows found its memory management corrupted. Failing memory modules come first, then drivers.",
        fr: "Windows a trouvé sa gestion de la mémoire corrompue. On soupçonne d'abord les barrettes de mémoire, puis les pilotes." },
    StopCode { code: 0x1E, name: "KMODE_EXCEPTION_NOT_HANDLED", causes: &[Cause::Driver],
        en: "A driver made an error Windows could not recover from.",
        fr: "Un pilote a commis une erreur dont Windows n'a pas pu se remettre." },
    StopCode { code: 0x24, name: "NTFS_FILE_SYSTEM", causes: &[Cause::Disk],
        en: "A problem reading or writing the disk's file system: a damaged file system or a failing disk.",
        fr: "Un problème de lecture ou d'écriture du système de fichiers : système de fichiers abîmé ou disque défaillant." },
    StopCode { code: 0x3B, name: "SYSTEM_SERVICE_EXCEPTION", causes: &[Cause::Driver, Cause::Graphics],
        en: "A driver failed while Windows was running a system task. Graphics and antivirus drivers are frequent culprits.",
        fr: "Un pilote a échoué pendant une tâche système. Les pilotes graphiques et d'antivirus sont souvent en cause." },
    StopCode { code: 0x50, name: "PAGE_FAULT_IN_NONPAGED_AREA", causes: &[Cause::Driver, Cause::Memory],
        en: "Something asked for memory that does not exist: a driver, an antivirus, or failing memory.",
        fr: "Quelque chose a demandé une mémoire qui n'existe pas : un pilote, un antivirus, ou une mémoire défaillante." },
    StopCode { code: 0x7A, name: "KERNEL_DATA_INPAGE_ERROR", causes: &[Cause::Disk, Cause::Memory],
        en: "Windows could not read back data it had put on the disk: a failing disk, a loose cable or a storage driver.",
        fr: "Windows n'a pas pu relire des données mises sur le disque : disque défaillant, câble mal branché ou pilote de stockage." },
    StopCode { code: 0x7B, name: "INACCESSIBLE_BOOT_DEVICE", causes: &[Cause::Disk, Cause::Driver],
        en: "Windows lost access to the disk it starts from: storage driver, disk setting in the firmware, or a failing disk.",
        fr: "Windows a perdu l'accès au disque de démarrage : pilote de stockage, réglage du disque dans le micrologiciel, ou disque défaillant." },
    StopCode { code: 0x7E, name: "SYSTEM_THREAD_EXCEPTION_NOT_HANDLED", causes: &[Cause::Driver],
        en: "A driver crashed inside Windows. Often a driver that is outdated or does not suit this Windows version.",
        fr: "Un pilote a planté dans Windows. Souvent un pilote ancien ou inadapté à cette version de Windows." },
    StopCode { code: 0x7F, name: "UNEXPECTED_KERNEL_MODE_TRAP", causes: &[Cause::Hardware, Cause::Heat, Cause::Memory],
        en: "The processor hit an error it should never meet: often hardware, overheating or memory.",
        fr: "Le processeur a rencontré une erreur qui ne devrait jamais arriver : souvent le matériel, une surchauffe ou la mémoire." },
    StopCode { code: 0x9C, name: "MACHINE_CHECK_EXCEPTION", causes: &[Cause::Hardware, Cause::Heat],
        en: "The processor reported a hardware error.",
        fr: "Le processeur a signalé une erreur matérielle." },
    StopCode { code: 0x9F, name: "DRIVER_POWER_STATE_FAILURE", causes: &[Cause::Driver, Cause::Power],
        en: "A driver did not answer while the PC was going to sleep or waking up. Updating drivers (Wi-Fi, graphics, USB, chipset) usually fixes it.",
        fr: "Un pilote n'a pas répondu pendant la mise en veille ou le réveil. Mettre à jour les pilotes (Wi-Fi, graphique, USB, chipset) règle souvent le problème." },
    StopCode { code: 0xA0, name: "INTERNAL_POWER_ERROR", causes: &[Cause::Power, Cause::Driver],
        en: "Windows' power management failed (sleep, hibernation, battery).",
        fr: "La gestion de l'alimentation de Windows a échoué (veille, mise en veille prolongée, batterie)." },
    StopCode { code: 0xBE, name: "ATTEMPTED_WRITE_TO_READONLY_MEMORY", causes: &[Cause::Driver],
        en: "A driver tried to write where it may only read.",
        fr: "Un pilote a essayé d'écrire là où il ne peut que lire." },
    StopCode { code: 0xC2, name: "BAD_POOL_CALLER", causes: &[Cause::Driver],
        en: "A driver misused Windows' memory.",
        fr: "Un pilote a mal utilisé la mémoire de Windows." },
    StopCode { code: 0xC5, name: "DRIVER_CORRUPTED_EXPOOL", causes: &[Cause::Driver],
        en: "A driver damaged Windows' memory.",
        fr: "Un pilote a abîmé la mémoire de Windows." },
    StopCode { code: 0xD1, name: "DRIVER_IRQL_NOT_LESS_OR_EQUAL", causes: &[Cause::Driver],
        en: "A driver touched memory it was not allowed to. Network (Wi-Fi, VPN) drivers are frequent culprits.",
        fr: "Un pilote a touché une zone de mémoire interdite. Les pilotes réseau (Wi-Fi, VPN) sont souvent en cause." },
    StopCode { code: 0xE2, name: "MANUALLY_INITIATED_CRASH", causes: &[Cause::Software],
        en: "The crash was triggered on purpose (by a person or a diagnostic tool).",
        fr: "Le plantage a été déclenché volontairement (par une personne ou un outil de diagnostic)." },
    StopCode { code: 0xEF, name: "CRITICAL_PROCESS_DIED", causes: &[Cause::Software, Cause::Disk],
        en: "A part of Windows it cannot live without stopped. Damaged system files or a failing disk are the usual suspects.",
        fr: "Un élément vital de Windows s'est arrêté. On soupçonne des fichiers système abîmés ou un disque défaillant." },
    StopCode { code: 0xF4, name: "CRITICAL_OBJECT_TERMINATION", causes: &[Cause::Disk, Cause::Software],
        en: "A vital Windows process ended, often because the disk stopped answering.",
        fr: "Un processus vital de Windows s'est arrêté, souvent parce que le disque ne répondait plus." },
    StopCode { code: 0xFC, name: "ATTEMPTED_EXECUTE_OF_NOEXECUTE_MEMORY", causes: &[Cause::Driver],
        en: "A driver tried to run code from memory meant for data.",
        fr: "Un pilote a essayé d'exécuter du code depuis une mémoire réservée aux données." },
    StopCode { code: 0x101, name: "CLOCK_WATCHDOG_TIMEOUT", causes: &[Cause::Hardware, Cause::Heat],
        en: "One of the processor's cores stopped answering: processor, firmware (BIOS) or overheating.",
        fr: "Un des cœurs du processeur a cessé de répondre : processeur, micrologiciel (BIOS) ou surchauffe." },
    StopCode { code: 0x109, name: "CRITICAL_STRUCTURE_CORRUPTION", causes: &[Cause::Driver, Cause::Memory],
        en: "Windows found a vital structure modified: a driver, or failing memory.",
        fr: "Windows a trouvé une structure vitale modifiée : un pilote, ou une mémoire défaillante." },
    StopCode { code: 0x116, name: "VIDEO_TDR_FAILURE", causes: &[Cause::Graphics, Cause::Heat],
        en: "The graphics card stopped answering and could not be restarted: graphics driver, or the card itself (heat, power).",
        fr: "La carte graphique a cessé de répondre et n'a pas pu être relancée : pilote graphique, ou la carte elle-même (chaleur, alimentation)." },
    StopCode { code: 0x117, name: "VIDEO_TDR_TIMEOUT_DETECTED", causes: &[Cause::Graphics],
        en: "The graphics card stopped answering for a moment.",
        fr: "La carte graphique a cessé de répondre un moment." },
    StopCode { code: 0x119, name: "VIDEO_SCHEDULER_INTERNAL_ERROR", causes: &[Cause::Graphics],
        en: "The graphics card's scheduler failed: usually the graphics driver.",
        fr: "L'ordonnanceur de la carte graphique a échoué : en général le pilote graphique." },
    StopCode { code: 0x124, name: "WHEA_UNCORRECTABLE_ERROR", causes: &[Cause::Hardware, Cause::Heat, Cause::Power],
        en: "The hardware reported an error it could not correct: processor, memory, overheating or an unstable power supply.",
        fr: "Le matériel a signalé une erreur qu'il n'a pas pu corriger : processeur, mémoire, surchauffe ou alimentation instable." },
    StopCode { code: 0x133, name: "DPC_WATCHDOG_VIOLATION", causes: &[Cause::Driver, Cause::Disk],
        en: "A driver kept the processor too long. Storage drivers and SSD firmware are frequent culprits.",
        fr: "Un pilote a monopolisé le processeur trop longtemps. Les pilotes de stockage et le micrologiciel des SSD sont souvent en cause." },
    StopCode { code: 0x139, name: "KERNEL_SECURITY_CHECK_FAILURE", causes: &[Cause::Driver, Cause::Memory],
        en: "Windows caught damaged data inside itself: a driver, or failing memory.",
        fr: "Windows a détecté des données abîmées en lui-même : un pilote, ou une mémoire défaillante." },
    StopCode { code: 0x13A, name: "KERNEL_MODE_HEAP_CORRUPTION", causes: &[Cause::Driver],
        en: "A driver damaged Windows' memory.",
        fr: "Un pilote a abîmé la mémoire de Windows." },
    StopCode { code: 0x141, name: "VIDEO_ENGINE_TIMEOUT_DETECTED", causes: &[Cause::Graphics],
        en: "The graphics engine hung.",
        fr: "Le moteur graphique s'est bloqué." },
    StopCode { code: 0x154, name: "UNEXPECTED_STORE_EXCEPTION", causes: &[Cause::Disk, Cause::Memory],
        en: "Windows' compressed memory could not be read back: often the disk (SSD firmware) or memory.",
        fr: "La mémoire compressée de Windows n'a pas pu être relue : souvent le disque (micrologiciel du SSD) ou la mémoire." },
    StopCode { code: 0x15F, name: "CONNECTED_STANDBY_WATCHDOG_TIMEOUT_LIVEDUMP", causes: &[Cause::Power, Cause::Driver],
        en: "A device did not settle while the PC was on standby.",
        fr: "Un périphérique ne s'est pas mis au repos pendant la veille." },
    StopCode { code: 0x1C8, name: "MANUALLY_INITIATED_POWER_BUTTON_HOLD", causes: &[Cause::Power],
        en: "The power button was held down, usually because the PC had frozen.",
        fr: "Le bouton d'alimentation a été maintenu enfoncé, en général parce que le PC était figé." },
    StopCode { code: 0xC000021A, name: "STATUS_SYSTEM_PROCESS_TERMINATED", causes: &[Cause::Software],
        en: "A vital part of Windows stopped: damaged system files, a bad update or a security program.",
        fr: "Un élément vital de Windows s'est arrêté : fichiers système abîmés, mise à jour ratée ou logiciel de sécurité." },
];

pub fn stop_code(code: u32) -> Option<&'static StopCode> {
    STOP_CODES.iter().find(|s| s.code == code)
}

/// "0x0000009F".
pub fn hex(code: u32) -> String {
    format!("0x{code:08X}")
}

// ---------- Assessment ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Verdict {
    Good,
    Watch,
    Problem,
}

/// A crash, read in plain language.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IncidentView {
    pub incident: Incident,
    /// "Blue screen", "Sudden stop", "Forced shutdown".
    pub title: String,
    /// "DRIVER_POWER_STATE_FAILURE (0x0000009F)".
    pub code: Option<String>,
    /// What it means.
    pub meaning: String,
    /// Most likely first.
    pub causes: Vec<Cause>,
    /// What happened just before (and changes in the days before).
    pub clues: Vec<Clue>,
    pub load: Option<LoadBefore>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Suspect {
    pub cause: Cause,
    /// 0–100, relative to the main suspect.
    pub score: u32,
    /// Why, in a sentence.
    pub why: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CrashReport {
    pub available: bool,
    pub verdict: Verdict,
    pub headline: String,
    pub summary: String,
    pub incidents: Vec<IncidentView>,
    pub suspects: Vec<Suspect>,
    pub apps: Vec<AppCrash>,
    /// Clues of the period not tied to a crash (hardware errors, disk errors…).
    pub background: Vec<(ClueKind, u32)>,
    /// Shutdowns asked for that didn't finish cleanly (not crashes).
    pub unfinished_shutdowns: usize,
    pub checked_at_ms: u64,
}

fn n(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count > 1 { many } else { one })
}

fn kind_title(k: IncidentKind) -> &'static str {
    match k {
        IncidentKind::BlueScreen => tr!("Blue screen", "Écran bleu"),
        IncidentKind::SuddenStop => tr!("Sudden stop", "Arrêt brutal"),
        IncidentKind::PowerButton => tr!("Forced shutdown", "Arrêt forcé"),
    }
}

fn kind_english(k: IncidentKind) -> &'static str {
    match k {
        IncidentKind::BlueScreen => "blue screen (bug check)",
        IncidentKind::SuddenStop => "sudden stop without a stop code (Kernel-Power 41, bug check 0)",
        IncidentKind::PowerButton => "forced shutdown: the power button was held (Kernel-Power 41 with a power button timestamp)",
    }
}

/// Reads an incident: meaning, likely causes, the clues around it.
fn read_incident(
    i: &Incident,
    clues: &[Clue],
    load: Option<LoadBefore>,
) -> (IncidentView, HashMap<Cause, u32>) {
    let mut score: HashMap<Cause, u32> = HashMap::new();
    let mut add = |c: Cause, w: u32| *score.entry(c).or_default() += w;
    let (code, meaning) = match (i.kind, i.stop_code) {
        (_, Some(c)) => match stop_code(c) {
            Some(s) => {
                for (k, cause) in s.causes.iter().enumerate() {
                    add(*cause, if k == 0 { 5 } else { 2 });
                }
                (
                    Some(format!("{} ({})", s.name, hex(c))),
                    tr!(s.en, s.fr).to_owned(),
                )
            }
            None => {
                add(Cause::Driver, 2);
                (
                    Some(hex(c)),
                    tr!(
                        "A less common stop code. Most blue screens come from a driver; the AI assistant can look it up.",
                        "Un code d'arrêt moins courant. La plupart des écrans bleus viennent d'un pilote ; l'assistant IA peut le rechercher."
                    )
                    .to_owned(),
                )
            }
        },
        (IncidentKind::PowerButton, None) => {
            add(Cause::Driver, 1);
            add(Cause::Graphics, 1);
            add(Cause::Hardware, 1);
            (
                None,
                tr!(
                    "The power button was held down to switch the PC off — usually because it had frozen. A freeze leaves no stop code: the clues around it matter.",
                    "Le bouton d'alimentation a été maintenu pour éteindre le PC — en général parce qu'il était figé. Un blocage ne laisse pas de code d'arrêt : les indices autour comptent."
                )
                .to_owned(),
            )
        }
        _ => {
            add(Cause::Power, 3);
            add(Cause::Heat, 2);
            add(Cause::Hardware, 2);
            (
                None,
                tr!(
                    "The PC stopped at once, without a blue screen: the power was cut (unplugged, flat battery, power supply), or the hardware froze or reset itself, often from overheating.",
                    "Le PC s'est arrêté net, sans écran bleu : l'alimentation a été coupée (débranché, batterie vide, bloc d'alimentation), ou le matériel s'est figé ou réinitialisé, souvent à cause d'une surchauffe."
                )
                .to_owned(),
            )
        }
    };
    if i.during_sleep {
        add(Cause::Power, 2);
        add(Cause::Driver, 1);
    }
    let at = i.at_ms();
    let near: Vec<Clue> = clues
        .iter()
        .filter(|c| {
            let window = if c.kind.is_change() {
                CHANGE_BEFORE_MS
            } else {
                BEFORE_MS
            };
            c.at_ms <= i.logged_ms && c.at_ms + window >= at && c.kind != ClueKind::MemoryTestPassed
        })
        .cloned()
        .collect();
    // Repeats count (three graphics resets say more than one), up to three.
    for c in &near {
        let times = if c.kind.is_change() {
            1
        } else {
            c.count.min(3)
        };
        for (cause, w) in c.kind.points() {
            add(*cause, *w * times);
        }
    }
    if let Some(l) = &load {
        if l.memory_max >= 95.0 || l.commit_max.is_some_and(|k| k >= 95.0) {
            add(Cause::Memory, 1);
        }
        if l.cpu_max >= 95.0 {
            add(Cause::Heat, 1);
        }
    }
    let mut causes: Vec<(Cause, u32)> = score.iter().map(|(c, w)| (*c, *w)).collect();
    causes.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    (
        IncidentView {
            incident: i.clone(),
            title: kind_title(i.kind).to_owned(),
            code,
            meaning,
            causes: causes.iter().take(3).map(|c| c.0).collect(),
            clues: near,
            load,
        },
        score,
    )
}

fn suspect_why(c: Cause, crashes: usize, codes: &[&str], clues: &HashMap<ClueKind, u32>) -> String {
    let codes = if codes.is_empty() {
        String::new()
    } else {
        format!(" ({})", codes.join(", "))
    };
    let count = |k: ClueKind| clues.get(&k).copied().unwrap_or(0);
    match c {
        Cause::Graphics if count(ClueKind::GraphicsReset) > 0 => tr!(
            format!(
                "The graphics driver had to be restarted {} times{codes}.",
                count(ClueKind::GraphicsReset)
            ),
            format!(
                "Le pilote graphique a dû être relancé {} fois{codes}.",
                count(ClueKind::GraphicsReset)
            )
        ),
        Cause::Hardware
            if count(ClueKind::HardwareFatal) + count(ClueKind::HardwareCorrected) > 0 =>
        {
            tr!(
                format!(
                    "The hardware reported {} errors{codes}.",
                    count(ClueKind::HardwareFatal) + count(ClueKind::HardwareCorrected)
                ),
                format!(
                    "Le matériel a signalé {} erreurs{codes}.",
                    count(ClueKind::HardwareFatal) + count(ClueKind::HardwareCorrected)
                )
            )
        }
        Cause::Disk if count(ClueKind::DiskError) + count(ClueKind::FileSystemError) > 0 => tr!(
            format!(
                "The disk reported {} errors{codes}.",
                count(ClueKind::DiskError) + count(ClueKind::FileSystemError)
            ),
            format!(
                "Le disque a signalé {} erreurs{codes}.",
                count(ClueKind::DiskError) + count(ClueKind::FileSystemError)
            )
        ),
        Cause::Memory
            if count(ClueKind::MemoryCorrected) + count(ClueKind::MemoryTestFailed) > 0 =>
        {
            tr!(
                format!("The memory reported errors{codes}."),
                format!("La mémoire a signalé des erreurs{codes}.")
            )
        }
        Cause::Driver if count(ClueKind::DriverInstalled) > 0 => tr!(
            format!("A driver was installed in the days before{codes}."),
            format!("Un pilote a été installé dans les jours précédents{codes}.")
        ),
        Cause::Heat if count(ClueKind::Throttled) > 0 => tr!(
            format!("The processor was slowed down by the firmware{codes}."),
            format!("Le processeur a été ralenti par le micrologiciel{codes}.")
        ),
        _ => tr!(
            format!("Points to it in {}{codes}.", n(crashes, "crash", "crashes")),
            format!(
                "Y fait penser dans {}{codes}.",
                n(crashes, "plantage", "plantages")
            )
        ),
    }
}

/// Reads the facts. `load_before` gives what Vigil measured before a moment.
pub fn assess(
    facts: &Facts,
    load_before: &dyn Fn(u64) -> Option<LoadBefore>,
    now_ms: u64,
) -> CrashReport {
    let mut totals: HashMap<Cause, u32> = HashMap::new();
    let mut seen_in: HashMap<Cause, usize> = HashMap::new();
    let mut codes_for: HashMap<Cause, Vec<&'static str>> = HashMap::new();
    let incidents: Vec<IncidentView> = facts
        .incidents
        .iter()
        .map(|i| {
            let (view, score) = read_incident(i, &facts.clues, load_before(i.at_ms()));
            for (c, w) in &score {
                *totals.entry(*c).or_default() += w;
                *seen_in.entry(*c).or_default() += 1;
            }
            if let Some(s) = i.stop_code.and_then(stop_code) {
                for c in s.causes.iter().take(1) {
                    let v = codes_for.entry(*c).or_default();
                    if !v.contains(&s.name) {
                        v.push(s.name);
                    }
                }
            }
            view
        })
        .collect();

    // Clues over the whole period (hardware and disk errors count even far
    // from a crash).
    let mut clue_counts: HashMap<ClueKind, u32> = HashMap::new();
    for c in &facts.clues {
        *clue_counts.entry(c.kind).or_default() += c.count;
    }
    if !incidents.is_empty() {
        for (k, count) in &clue_counts {
            if k.is_change() || *k == ClueKind::ServiceCrashed {
                continue;
            }
            for (cause, w) in k.points() {
                *totals.entry(*cause).or_default() += w * (*count).min(3) / 2;
            }
        }
    }
    let top = totals.values().copied().max().unwrap_or(0).max(1);
    let mut suspects: Vec<Suspect> = totals
        .iter()
        .filter(|(_, w)| **w * 100 / top >= 25)
        .map(|(c, w)| Suspect {
            cause: *c,
            score: (*w * 100 / top).min(100),
            why: suspect_why(
                *c,
                seen_in.get(c).copied().unwrap_or(0),
                codes_for.get(c).map(|v| v.as_slice()).unwrap_or(&[]),
                &clue_counts,
            ),
        })
        .collect();
    suspects.sort_by(|a, b| b.score.cmp(&a.score).then(a.cause.cmp(&b.cause)));
    suspects.truncate(4);

    let count = incidents.len();
    let recent = incidents
        .iter()
        .filter(|i| now_ms.saturating_sub(i.incident.logged_ms) <= 7 * DAY_MS)
        .count();
    let verdict = if count == 0 {
        Verdict::Good
    } else if count >= 3 || recent >= 2 {
        Verdict::Problem
    } else {
        Verdict::Watch
    };
    let blue = incidents
        .iter()
        .filter(|i| i.incident.kind == IncidentKind::BlueScreen)
        .count();
    let headline = if !facts.available {
        tr!(
            "Windows' event logs could not be read",
            "Les journaux d'événements de Windows n'ont pas pu être lus"
        )
        .to_owned()
    } else if count == 0 {
        tr!(
            "No crash in the last 30 days",
            "Aucun plantage ces 30 derniers jours"
        )
        .to_owned()
    } else {
        let main = suspects.first().map(|s| s.cause.label().to_lowercase());
        let what = tr!(
            n(count, "crash", "crashes"),
            n(count, "plantage", "plantages")
        );
        match main {
            Some(m) => tr!(
                format!("{what} in 30 days — main suspect: {m}"),
                format!("{what} en 30 jours — principal suspect : {m}")
            ),
            None => tr!(format!("{what} in 30 days"), format!("{what} en 30 jours")),
        }
    };
    let app_total: u32 = facts.apps.iter().map(|a| a.crashes).sum();
    let summary = if !facts.available {
        tr!(
            "Vigil reads Windows' event logs to find crashes. They are only available on Windows.",
            "Vigil lit les journaux d'événements de Windows pour trouver les plantages. Ils n'existent que sous Windows."
        )
        .to_owned()
    } else if count == 0 {
        let apps = match facts.apps.first() {
            Some(a) if app_total > 0 => tr!(
                format!(
                    " Apps crashed {app_total} times in 30 days, {} most often (Apps tab).",
                    a.app
                ),
                format!(
                    " Des applications ont planté {app_total} fois en 30 jours, surtout {} (onglet Applications).",
                    a.app
                )
            ),
            _ => String::new(),
        };
        tr!(
            format!("Windows didn't stop unexpectedly: no blue screen, no sudden stop.{apps}"),
            format!("Windows ne s'est pas arrêté de façon inattendue : ni écran bleu, ni arrêt brutal.{apps}")
        )
    } else {
        let blue_part = tr!(
            format!("{} with a blue screen", blue),
            format!("{} avec écran bleu", blue)
        );
        tr!(
            format!(
                "{} — {blue_part}. Vigil compared each crash with what Windows wrote just before; the AI assistant can investigate further.",
                n(count, "crash", "crashes")
            ),
            format!(
                "{} — {blue_part}. Vigil a comparé chaque plantage à ce que Windows a écrit juste avant ; l'assistant IA peut enquêter plus loin.",
                n(count, "plantage", "plantages")
            )
        )
    };
    let unfinished = facts.unfinished_shutdowns.len();
    let summary = if facts.available && unfinished > 0 {
        let note = if unfinished >= 3 {
            tr!(
                format!(" {unfinished} shutdowns you asked for didn't finish cleanly (Windows noted them as unexpected): not counted as crashes. If it happens at almost every shutdown, turning off Fast Startup or updating the chipset drivers usually fixes it."),
                format!(" {unfinished} arrêts demandés ne se sont pas terminés proprement (Windows les a notés comme inattendus) : ils ne comptent pas comme des plantages. Si cela arrive à presque chaque arrêt, désactiver le démarrage rapide ou mettre à jour les pilotes du chipset règle souvent le problème.")
            )
        } else {
            tr!(
                format!(" {} you asked for didn't finish cleanly (Windows noted it as unexpected): not counted as a crash.", n(unfinished, "shutdown", "shutdowns")),
                format!(" {} ne s'est pas terminé proprement (Windows l'a noté comme inattendu) : ce n'est pas compté comme un plantage.", n(unfinished, "arrêt demandé", "arrêts demandés"))
            )
        };
        format!("{summary}{note}")
    } else {
        summary
    };
    let mut background: Vec<(ClueKind, u32)> = clue_counts
        .into_iter()
        .filter(|(k, _)| !k.is_change() && *k != ClueKind::MemoryTestPassed)
        .collect();
    background.sort_by_key(|b| std::cmp::Reverse(b.1));

    CrashReport {
        available: facts.available,
        verdict,
        headline,
        summary,
        incidents,
        suspects,
        apps: facts.apps.clone(),
        background,
        unfinished_shutdowns: unfinished,
        checked_at_ms: now_ms,
    }
}

// ---------- The AI's dossier ----------

/// The text the AI assistant investigates from, in English (the answer follows
/// the user's language). `local` formats a moment in local time; `extra` adds
/// context from elsewhere in Vigil (health checks, graphics driver…).
pub fn dossier(
    report: &CrashReport,
    facts: &Facts,
    apps: Option<&AppsReport>,
    local: &dyn Fn(u64) -> String,
    extra: &[String],
) -> String {
    let mut out: Vec<String> = Vec::new();
    if !report.available {
        out.push("Windows event logs could not be read: no crash data.".into());
        return out.join("\n");
    }
    out.push(format!(
        "System crashes over the last {DAYS} days, from the Windows event logs ({} found), newest first:",
        report.incidents.len()
    ));
    if report.incidents.is_empty() {
        out.push("- none: no blue screen, no unexpected shutdown.".into());
    }
    if !facts.unfinished_shutdowns.is_empty() {
        out.push(format!(
            "Not counted as crashes: {} Kernel-Power 41 event(s) without a stop code that followed a shutdown or restart the user asked for (User32 1074 / Kernel-General 13 in the session before), logged at {}. The shutdown didn't finish cleanly: often Fast Startup (hybrid shutdown), a driver blocking the shutdown, or power removed right after.",
            facts.unfinished_shutdowns.len(),
            facts.unfinished_shutdowns.iter().take(5).map(|t| local(*t)).collect::<Vec<_>>().join(", ")
        ));
    }
    for (k, v) in report.incidents.iter().enumerate() {
        let i = &v.incident;
        let mut line = format!(
            "{}. Logged at restart {}: {}",
            k + 1,
            local(i.logged_ms),
            kind_english(i.kind)
        );
        if let Some(c) = i.stop_code {
            let name = stop_code(c).map(|s| s.name).unwrap_or("unknown name");
            line.push_str(&format!(", stop code {} {name}", hex(c)));
            if !i.params.is_empty() {
                line.push_str(&format!(" (parameters {})", i.params.join(", ")));
            }
        }
        if let Some(a) = i.last_alive_ms {
            line.push_str(&format!("; last sign of life {}", local(a)));
        }
        if i.during_sleep {
            line.push_str("; happened during sleep, hibernation or wake-up");
        }
        if i.dump {
            line.push_str("; a memory dump was written");
        }
        out.push(line);
        if v.clues.is_empty() {
            out.push("   No hardware, disk, graphics or power event in the 30 minutes before, and no driver or Windows update in the 3 days before.".into());
        }
        for c in &v.clues {
            out.push(format!(
                "   - {} {}{}{}",
                local(c.at_ms),
                c.kind.english(),
                times(c.count),
                what(&c.what)
            ));
        }
        if let Some(l) = &v.load {
            let apps = l
                .apps
                .iter()
                .map(|(a, mb, cpu)| format!("{a} {mb} MB {cpu:.0}% CPU"))
                .collect::<Vec<_>>()
                .join("; ");
            out.push(format!(
                "   Vigil's measurements in the 10 minutes before (last at {}): processor up to {:.0}%, memory up to {:.0}%{}{}",
                local(l.last_ms),
                l.cpu_max,
                l.memory_max,
                l.commit_max.map(|k| format!(", virtual memory up to {k:.0}%")).unwrap_or_default(),
                if apps.is_empty() { String::new() } else { format!("; heaviest apps: {apps}") }
            ));
        } else {
            out.push("   Vigil was not measuring just before (not running or no history).".into());
        }
    }
    out.push(String::new());

    let mut counts: Vec<(ClueKind, u32, u64)> = Vec::new();
    for c in &facts.clues {
        match counts.iter_mut().find(|x| x.0 == c.kind) {
            Some(x) => {
                x.1 += c.count;
                x.2 = x.2.max(c.at_ms);
            }
            None => counts.push((c.kind, c.count, c.at_ms)),
        }
    }
    out.push(format!("Other events over the last {DAYS} days:"));
    if counts.is_empty() {
        out.push("- no hardware (WHEA), disk, file system, graphics reset, throttling or low-memory event.".into());
    }
    for (k, count, last) in &counts {
        if k.is_change() {
            continue;
        }
        out.push(format!(
            "- {}: {count} time(s), latest {}",
            k.english(),
            local(*last)
        ));
    }
    let changes: Vec<&Clue> = facts
        .clues
        .iter()
        .filter(|c| c.kind.is_change())
        .take(15)
        .collect();
    if !changes.is_empty() {
        out.push("Drivers and Windows updates installed (newest first):".into());
        for c in changes {
            out.push(format!(
                "- {} {}{}",
                local(c.at_ms),
                c.kind.english(),
                what(&c.what)
            ));
        }
    }
    out.push(String::new());

    match apps {
        Some(apps) => out.extend(apps::dossier_lines(apps, APP_DAYS, local)),
        None => {
            out.push(format!(
                "App crashes and hangs over the last {APP_DAYS} days:"
            ));
            if facts.apps.is_empty() {
                out.push("- none".into());
            }
            for a in facts.apps.iter().take(10) {
                out.push(format!(
                    "- {}: {} crash(es), {} hang(s){}, latest {}",
                    a.app,
                    a.crashes,
                    a.hangs,
                    a.module
                        .as_ref()
                        .map(|m| format!(", faulting module {m}"))
                        .unwrap_or_default(),
                    local(a.last_ms)
                ));
            }
        }
    }
    if !extra.is_empty() {
        out.push(String::new());
        out.push("Hardware and system context (from Vigil's health check and inventory):".into());
        out.extend(extra.iter().map(|l| format!("- {l}")));
    }
    out.push(String::new());
    if report.suspects.is_empty() {
        out.push("Vigil's first reading: no suspect.".into());
    } else {
        out.push(format!(
            "Vigil's first reading (simple rules, to be checked): {}",
            report
                .suspects
                .iter()
                .map(|s| format!("{} {}%", s.cause.english(), s.score))
                .collect::<Vec<_>>()
                .join("; ")
        ));
    }
    out.join("\n")
}

fn times(n: u32) -> String {
    if n > 1 {
        format!(" (×{n})")
    } else {
        String::new()
    }
}

fn what(w: &Option<String>) -> String {
    w.as_ref().map(|w| format!(": {w}")).unwrap_or_default()
}

#[cfg(test)]
mod tests;
