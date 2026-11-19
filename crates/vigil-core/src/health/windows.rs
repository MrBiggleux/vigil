//! Health facts on Windows: WMI (storage, battery, security), the registry
//! (pending restart, version) and the event log (crashes, blue screens,
//! last update) through `wevtutil`, which any user may run.
//!
//! Every query is best-effort: a failing one leaves its fact unknown, and the
//! matching check is simply not shown.

use std::collections::HashMap;
use std::process::Command;

use winreg::enums::HKEY_LOCAL_MACHINE;
use winreg::RegKey;

use super::{
    eventlog, BatteryFacts, DiskFacts, Facts, SecurityFacts, StabilityFacts, WindowsFacts,
};
use crate::inventory::windows::{b, n, s, Wmi};
use crate::tr;

const DAY_MS: u64 = 86_400_000;

pub fn gather() -> Facts {
    let wmi = Wmi {
        cimv2: wmi::WMIConnection::new().ok(),
    };
    let mut needs_admin = Vec::new();
    let disks = disks(&mut needs_admin);
    let battery = battery(&wmi);
    let laptop = !wmi.query("SELECT Name FROM Win32_Battery").is_empty();
    let security = security(laptop, &mut needs_admin);
    Facts {
        disks,
        battery,
        stability: stability(),
        windows: windows(&wmi),
        security: Some(security),
        needs_admin,
        ..Facts::default()
    }
}

fn disks(needs_admin: &mut Vec<String>) -> Vec<DiskFacts> {
    const NS: &str = "ROOT\\Microsoft\\Windows\\Storage";
    let disks = Wmi::query_ns(
        NS,
        "SELECT DeviceId, FriendlyName, MediaType, HealthStatus FROM MSFT_PhysicalDisk",
    );
    // Wear, temperature and error counters: administrators only.
    let counters = Wmi::query_ns(
        NS,
        "SELECT DeviceId, Wear, Temperature, TemperatureMax, ReadErrorsUncorrected, \
         WriteErrorsUncorrected, PowerOnHours FROM MSFT_StorageReliabilityCounter",
    );
    if !disks.is_empty() && counters.is_empty() {
        needs_admin.push(
            tr!(
                "SSD wear and disk temperature",
                "Usure des SSD et température des disques"
            )
            .into(),
        );
    }
    let by_id: HashMap<String, &crate::inventory::windows::Row> =
        counters.iter().map(|r| (s(r, "DeviceId"), r)).collect();
    disks
        .iter()
        .map(|d| {
            let c = by_id.get(&s(d, "DeviceId"));
            let get = |k: &str| c.and_then(|r| n(r, k));
            let errors = match (get("ReadErrorsUncorrected"), get("WriteErrorsUncorrected")) {
                (None, None) => None,
                (r, w) => Some(r.unwrap_or(0) + w.unwrap_or(0)),
            };
            DiskFacts {
                name: s(d, "FriendlyName"),
                health_status: n(d, "HealthStatus"),
                ssd: n(d, "MediaType").map(|m| m == 4),
                // 0 is what drives without the counter report: unknown, not "new".
                wear: get("Wear").filter(|w| *w > 0 && *w <= 100),
                temperature: get("Temperature").filter(|t| *t > 0 && *t < 150),
                temperature_max: get("TemperatureMax").filter(|t| *t > 0 && *t < 150),
                uncorrected_errors: errors,
                power_on_hours: get("PowerOnHours"),
            }
        })
        .collect()
}

fn battery(wmi: &Wmi) -> Option<BatteryFacts> {
    if wmi.query("SELECT Name FROM Win32_Battery").is_empty() {
        return None;
    }
    let sum = |q: &str, k: &str| -> u64 {
        Wmi::query_ns("ROOT\\WMI", q)
            .iter()
            .filter_map(|r| n(r, k))
            .sum()
    };
    let design = sum(
        "SELECT DesignedCapacity FROM BatteryStaticData",
        "DesignedCapacity",
    );
    let full = sum(
        "SELECT FullChargedCapacity FROM BatteryFullChargedCapacity",
        "FullChargedCapacity",
    );
    let cycles = sum("SELECT CycleCount FROM BatteryCycleCount", "CycleCount");
    Some(BatteryFacts {
        design_mwh: design,
        full_mwh: full,
        cycles: (cycles > 0).then_some(cycles),
    })
}

pub(crate) fn wevtutil(log: &str, query: &str, count: u32, newest_first: bool) -> String {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut cmd = Command::new("wevtutil");
    cmd.args([
        "qe",
        log,
        &format!("/q:{query}"),
        "/f:xml",
        &format!("/c:{count}"),
    ]);
    if newest_first {
        cmd.arg("/rd:true");
    }
    cmd.creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

fn filter(provider: &str, id: u32, days: u64) -> String {
    format!(
        "*[System[Provider[@Name='{provider}'] and (EventID={id}) and TimeCreated[timediff(@SystemTime) <= {}]]]",
        days * DAY_MS
    )
}

fn stability() -> Option<StabilityFacts> {
    let shutdowns = wevtutil(
        "System",
        &filter("Microsoft-Windows-Kernel-Power", 41, 30),
        200,
        false,
    );
    let bsod = wevtutil(
        "System",
        &filter("Microsoft-Windows-WER-SystemErrorReporting", 1001, 30),
        200,
        false,
    );
    let crashes = wevtutil(
        "Application",
        &filter("Application Error", 1000, 7),
        500,
        false,
    );
    // wevtutil missing or refused: unknown rather than "no incident".
    if shutdowns.is_empty() && bsod.is_empty() && crashes.is_empty() && !wevtutil_works() {
        return None;
    }
    let apps = eventlog::first_data_values(&crashes);
    Some(StabilityFacts {
        unexpected_shutdowns: eventlog::count(&shutdowns),
        blue_screens: eventlog::count(&bsod),
        app_crashes: apps.len() as u32,
        top_crasher: eventlog::most_common(&apps),
    })
}

pub(crate) fn wevtutil_works() -> bool {
    !wevtutil("System", "*", 1, true).is_empty()
}

fn windows(wmi: &Wmi) -> Option<WindowsFacts> {
    let os = wmi.query("SELECT Caption, BuildNumber FROM Win32_OperatingSystem");
    let r = os.first()?;
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let display_version: String = hklm
        .open_subkey("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion")
        .ok()
        .and_then(|k| k.get_value("DisplayVersion").ok())
        .unwrap_or_default();
    let exists = |path: &str| hklm.open_subkey(path).is_ok();
    let pending = exists(
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\WindowsUpdate\\Auto Update\\RebootRequired",
    ) || exists(
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Component Based Servicing\\RebootPending",
    );
    // The newest "installation successful" from the Windows Update client.
    let last_update = wevtutil(
        "System",
        "*[System[Provider[@Name='Microsoft-Windows-WindowsUpdateClient'] and (EventID=19)]]",
        1,
        true,
    );
    let caption = s(r, "Caption");
    let lower = caption.to_lowercase();
    Some(WindowsFacts {
        enterprise: lower.contains("enterprise")
            || lower.contains("education")
            || lower.contains("entreprise")
            || lower.contains("éducation"),
        product: caption,
        display_version,
        build: s(r, "BuildNumber").parse().unwrap_or(0),
        pending_reboot: Some(pending),
        last_update_ms: eventlog::times(&last_update).into_iter().max(),
        uptime_secs: sysinfo::System::uptime().unwrap_or_default(),
    })
}

fn security(laptop: bool, needs_admin: &mut Vec<String>) -> SecurityFacts {
    let defender = Wmi::query_ns(
        "ROOT\\Microsoft\\Windows\\Defender",
        "SELECT AMServiceEnabled, RealTimeProtectionEnabled, AntivirusSignatureAge FROM MSFT_MpComputerStatus",
    );
    let d = defender.first();
    // Antivirus products registered with Windows Security, other than Defender
    // and switched on (bits 12–15 of productState = 1).
    let other_antivirus = Wmi::query_ns(
        "ROOT\\SecurityCenter2",
        "SELECT displayName, productState FROM AntiVirusProduct",
    )
    .iter()
    .filter(|r| n(r, "productState").is_some_and(|p| (p >> 12) & 0xF == 1))
    .map(|r| s(r, "displayName"))
    .filter(|name| !name.to_lowercase().contains("defender"))
    .collect();
    let profiles = Wmi::query_ns(
        "ROOT\\StandardCimv2",
        "SELECT Name, Enabled FROM MSFT_NetFirewallProfile",
    );
    let firewall_off = (!profiles.is_empty()).then(|| {
        profiles
            .iter()
            .filter(|r| n(r, "Enabled") == Some(0) || b(r, "Enabled") == Some(false))
            .map(|r| match s(r, "Name").as_str() {
                "Domain" => {
                    tr!("work network (domain)", "réseau d'entreprise (domaine)").to_owned()
                }
                "Private" => tr!("private networks", "réseaux privés").to_owned(),
                "Public" => tr!("public networks", "réseaux publics").to_owned(),
                other => other.to_owned(),
            })
            .collect()
    });
    let system_drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    let volumes = Wmi::query_ns(
        "ROOT\\CIMV2\\Security\\MicrosoftVolumeEncryption",
        "SELECT DriveLetter, ProtectionStatus FROM Win32_EncryptableVolume",
    );
    let bitlocker_system = volumes
        .iter()
        .find(|r| s(r, "DriveLetter").eq_ignore_ascii_case(&system_drive))
        .and_then(|r| n(r, "ProtectionStatus"))
        .map(|p| p == 1);
    if bitlocker_system.is_none() {
        needs_admin.push(
            tr!(
                "Disk encryption (BitLocker)",
                "Chiffrement du disque (BitLocker)"
            )
            .into(),
        );
    }
    SecurityFacts {
        defender_enabled: d.and_then(|r| b(r, "AMServiceEnabled")),
        realtime: d.and_then(|r| b(r, "RealTimeProtectionEnabled")),
        signature_age_days: d
            .and_then(|r| n(r, "AntivirusSignatureAge"))
            .filter(|a| *a < 3650),
        other_antivirus,
        firewall_off,
        bitlocker_system,
        laptop,
    }
}
