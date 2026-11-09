//! Windows inventory from WMI and the registry. Every query is best-effort:
//! a failing one simply leaves its group out.

use std::collections::HashMap;
use std::path::PathBuf;

use winreg::enums::{
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
};
use winreg::RegKey;
use wmi::{Variant, WMIConnection};

use super::{
    cores_summary, cpu_group, date_from_compact, network_group, os_group, ram_summary, section,
    sensors_group, uptime_summary, uptime_text, volumes_group, years_since, Group, Section, Tone,
};
use crate::format;

type Row = HashMap<String, Variant>;

struct Wmi {
    cimv2: Option<WMIConnection>,
}

impl Wmi {
    fn query(&self, q: &str) -> Vec<Row> {
        self.cimv2
            .as_ref()
            .and_then(|c| c.raw_query(q).ok())
            .unwrap_or_default()
    }

    fn query_ns(namespace: &str, q: &str) -> Vec<Row> {
        WMIConnection::with_namespace_path(namespace)
            .ok()
            .and_then(|c| c.raw_query(q).ok())
            .unwrap_or_default()
    }
}

fn s(row: &Row, key: &str) -> String {
    match row.get(key) {
        Some(Variant::String(v)) => v.trim().to_owned(),
        Some(Variant::Bool(b)) => b.to_string(),
        Some(other) => n_of(other).map(|n| n.to_string()).unwrap_or_default(),
        None => String::new(),
    }
}

fn n(row: &Row, key: &str) -> Option<u64> {
    row.get(key).and_then(n_of)
}

fn n_of(v: &Variant) -> Option<u64> {
    match v {
        Variant::UI1(x) => Some(*x as u64),
        Variant::UI2(x) => Some(*x as u64),
        Variant::UI4(x) => Some(*x as u64),
        Variant::UI8(x) => Some(*x),
        Variant::I1(x) => u64::try_from(*x).ok(),
        Variant::I2(x) => u64::try_from(*x).ok(),
        Variant::I4(x) => u64::try_from(*x).ok(),
        Variant::I8(x) => u64::try_from(*x).ok(),
        // WMI hands 64-bit integers over as strings.
        Variant::String(x) => x.trim().parse().ok(),
        _ => None,
    }
}

fn b(row: &Row, key: &str) -> Option<bool> {
    match row.get(key) {
        Some(Variant::Bool(v)) => Some(*v),
        _ => None,
    }
}

fn date(row: &Row, key: &str) -> String {
    date_from_compact(&s(row, key)).unwrap_or_default()
}

pub fn collect() -> Vec<Section> {
    let wmi = Wmi {
        cimv2: WMIConnection::new().ok(),
    };

    let system = wmi.query(
        "SELECT Manufacturer, Model, SystemType, Domain, PartOfDomain FROM Win32_ComputerSystem",
    );
    let bios = wmi
        .query("SELECT Manufacturer, SMBIOSBIOSVersion, ReleaseDate, SerialNumber FROM Win32_BIOS");
    let board = wmi.query("SELECT Manufacturer, Product FROM Win32_BaseBoard");
    let cpu = wmi.query(
        "SELECT Name, NumberOfCores, NumberOfLogicalProcessors, MaxClockSpeed, L2CacheSize, L3CacheSize, \
         SocketDesignation, VirtualizationFirmwareEnabled FROM Win32_Processor",
    );
    let os = wmi.query("SELECT Caption, Version, BuildNumber, OSArchitecture, InstallDate, LastBootUpTime FROM Win32_OperatingSystem");
    let gpus = wmi.query(
        "SELECT Name, DriverVersion, DriverDate, AdapterRAM, CurrentHorizontalResolution, \
         CurrentVerticalResolution, CurrentRefreshRate FROM Win32_VideoController",
    );

    let computer = computer_group(&system, &bios, &board);
    let processor = processor_group(&cpu);
    let memory = memory_group(&wmi);
    let graphics = graphics_group(&gpus);
    let disks = physical_disks_group();
    let os_group = windows_os_group(&os);

    let summary = overview_group(&system, &bios, &cpu, &memory, &gpus, &disks, &os_group);

    vec![
        section("summary", "Summary", vec![summary]),
        section(
            "hardware",
            "Hardware",
            vec![
                computer,
                processor,
                memory,
                graphics,
                monitors_group(),
                disks,
                volumes_group(),
                battery_group(&wmi),
                network_adapters_group(&wmi),
                network_group(),
                sensors_group(),
            ],
        ),
        section(
            "software",
            "Software",
            vec![
                os_group,
                startup_group(),
                programs_group(),
                dotnet_group(),
                services_group(&wmi),
                security_group(),
            ],
        ),
    ]
}

// ---------- Summary ----------

fn overview_group(
    system: &[Row],
    bios: &[Row],
    cpu: &[Row],
    memory: &Group,
    gpus: &[Row],
    disks: &Group,
    os: &Group,
) -> Group {
    let model = system
        .first()
        .map(|r| format!("{} {}", s(r, "Manufacturer"), s(r, "Model")))
        .unwrap_or_default();
    let bios_date = bios
        .first()
        .map(|r| date(r, "ReleaseDate"))
        .unwrap_or_default();
    let installed = memory
        .fields
        .iter()
        .find(|f| f.label == "Installed")
        .map(|f| f.value.clone())
        .unwrap_or_default();
    let disk = disks
        .table
        .as_ref()
        .and_then(|t| t.rows.first())
        .map(|r| format!("{} ({}, {})", r[0], r[1], r[3]));
    let os_name = os
        .fields
        .iter()
        .find(|f| f.label == "Edition")
        .map(|f| f.value.clone())
        .unwrap_or_default();

    let mut group = Group::new("overview", "This computer")
        .field("Model", model)
        .field(
            "Processor",
            cpu.first().map(|r| s(r, "Name")).unwrap_or_default(),
        )
        .field("Memory", installed)
        .field(
            "Graphics",
            gpus.iter()
                .map(|r| s(r, "Name"))
                .collect::<Vec<_>>()
                .join(" + "),
        )
        .field("Main disk", disk.unwrap_or_default())
        .field("Windows", os_name);

    if let Some(age) = years_since(&bios_date) {
        let (text, tone) = match age {
            0..=2 => (format!("Firmware dated {bios_date}: a recent computer."), Tone::Good),
            3..=4 => (format!("Firmware dated {bios_date}: the computer is probably {age} years old, mid-life for a work laptop."), Tone::Neutral),
            _ => (
                format!("Firmware dated {bios_date}: the computer is probably {age} years old or more. Slowness may simply be its age."),
                Tone::Warning,
            ),
        };
        group = group.summary(text, tone);
    }
    group
}

// ---------- Hardware ----------

fn computer_group(system: &[Row], bios: &[Row], board: &[Row]) -> Group {
    let mut g = Group::new("computer", "Computer");
    if let Some(r) = system.first() {
        g = g
            .field("Manufacturer", s(r, "Manufacturer"))
            .field("Model", s(r, "Model"))
            .field("System type", s(r, "SystemType"));
        if b(r, "PartOfDomain") == Some(true) {
            g = g.private("Domain", s(r, "Domain"));
        }
    }
    if let Some(r) = board.first() {
        g = g.field(
            "Motherboard",
            format!("{} {}", s(r, "Manufacturer"), s(r, "Product")),
        );
    }
    if let Some(r) = bios.first() {
        g = g
            .field(
                "BIOS / UEFI",
                format!("{} {}", s(r, "Manufacturer"), s(r, "SMBIOSBIOSVersion")),
            )
            .field("Firmware date", date(r, "ReleaseDate"))
            .private("Serial number", s(r, "SerialNumber"));
    }
    g
}

fn processor_group(cpu: &[Row]) -> Group {
    let Some(r) = cpu.first() else {
        return cpu_group();
    };
    let cores = n(r, "NumberOfCores").unwrap_or(0) as usize;
    let threads = n(r, "NumberOfLogicalProcessors").unwrap_or(0) as usize;
    let mut g = Group::new("cpu", "Processor")
        .field("Model", s(r, "Name"))
        .field("Cores", cores.to_string())
        .field("Threads", threads.to_string())
        .field(
            "Base speed",
            n(r, "MaxClockSpeed")
                .map(|m| format!("{:.2} GHz", m as f64 / 1000.0))
                .unwrap_or_default(),
        )
        .field(
            "L2 cache",
            n(r, "L2CacheSize")
                .map(|k| format::bytes(k * 1024))
                .unwrap_or_default(),
        )
        .field(
            "L3 cache",
            n(r, "L3CacheSize")
                .map(|k| format::bytes(k * 1024))
                .unwrap_or_default(),
        )
        .field("Socket", s(r, "SocketDesignation"));
    if let Some(v) = b(r, "VirtualizationFirmwareEnabled") {
        g = g.field(
            "Virtualization",
            if v {
                "Enabled (WSL, Docker and Hyper-V can run)"
            } else {
                "Disabled in firmware"
            },
        );
    }
    if cpu.len() > 1 {
        g = g.field("Processors", cpu.len().to_string());
    }
    g.summary(cores_summary(cores.max(1), threads.max(1)), Tone::Neutral)
}

fn memory_type(code: u64) -> &'static str {
    match code {
        20 => "DDR",
        21 => "DDR2",
        24 => "DDR3",
        26 => "DDR4",
        27 => "LPDDR",
        28 => "LPDDR2",
        29 => "LPDDR3",
        30 => "LPDDR4",
        34 => "DDR5",
        35 => "LPDDR5",
        _ => "",
    }
}

fn memory_group(wmi: &Wmi) -> Group {
    let modules = wmi.query(
        "SELECT Capacity, Speed, ConfiguredClockSpeed, Manufacturer, PartNumber, DeviceLocator, SMBIOSMemoryType \
         FROM Win32_PhysicalMemory",
    );
    let arrays = wmi.query("SELECT MemoryDevices, MaxCapacityEx FROM Win32_PhysicalMemoryArray");
    let total: u64 = modules.iter().filter_map(|r| n(r, "Capacity")).sum();
    let slots: u64 = arrays.iter().filter_map(|r| n(r, "MemoryDevices")).sum();
    let max_kb: u64 = arrays.iter().filter_map(|r| n(r, "MaxCapacityEx")).sum();
    let kind = modules
        .first()
        .map(|r| memory_type(n(r, "SMBIOSMemoryType").unwrap_or(0)))
        .unwrap_or("");

    let rows = modules
        .iter()
        .map(|r| {
            vec![
                s(r, "DeviceLocator"),
                n(r, "Capacity").map(format::bytes).unwrap_or_default(),
                memory_type(n(r, "SMBIOSMemoryType").unwrap_or(0)).to_owned(),
                n(r, "ConfiguredClockSpeed")
                    .or(n(r, "Speed"))
                    .map(|v| format!("{v} MT/s"))
                    .unwrap_or_default(),
                s(r, "Manufacturer"),
                s(r, "PartNumber"),
            ]
        })
        .collect();

    let (mut text, tone) = ram_summary(total);
    let used_slots = modules.len() as u64;
    let soldered = kind.starts_with("LP");
    if soldered {
        text.push_str(" It is soldered to the board (LPDDR), so it cannot be upgraded.");
    } else if slots > used_slots {
        text.push_str(&format!(
            " {} of {slots} slots are free: memory can be added.",
            slots - used_slots
        ));
    } else if slots > 0 {
        text.push_str(" All slots are used: upgrading means replacing modules with bigger ones.");
    }

    Group::new("memory", "Memory")
        .field("Installed", format::bytes(total))
        .field("Type", kind)
        .field(
            "Slots",
            if slots > 0 {
                format!("{used_slots} used of {slots}")
            } else {
                String::new()
            },
        )
        .field(
            "Maximum supported",
            if max_kb > 0 {
                format::bytes(max_kb * 1024)
            } else {
                String::new()
            },
        )
        .table(
            &[
                "Slot",
                "Size",
                "Type",
                "Speed",
                "Manufacturer",
                "Part number",
            ],
            rows,
        )
        .summary(text, tone)
}

fn graphics_group(gpus: &[Row]) -> Group {
    let rows: Vec<Vec<String>> = gpus
        .iter()
        .map(|r| {
            let ram = n(r, "AdapterRAM").unwrap_or(0);
            vec![
                s(r, "Name"),
                // AdapterRAM is a 32-bit value: it caps at 4 GB.
                if ram >= 0xFFF0_0000 {
                    "4 GB or more".into()
                } else if ram > 0 {
                    format::bytes(ram)
                } else {
                    String::new()
                },
                s(r, "DriverVersion"),
                date(r, "DriverDate"),
                match (
                    n(r, "CurrentHorizontalResolution"),
                    n(r, "CurrentVerticalResolution"),
                ) {
                    (Some(w), Some(h)) => {
                        format!("{w} × {h} @ {} Hz", n(r, "CurrentRefreshRate").unwrap_or(0))
                    }
                    _ => String::new(),
                },
            ]
        })
        .collect();

    let oldest_driver = rows.iter().filter_map(|r| years_since(&r[3])).max();
    let mut g = Group::new("graphics", "Graphics").table(
        &["Adapter", "Memory", "Driver", "Driver date", "Display mode"],
        rows,
    );
    if let Some(age) = oldest_driver {
        g = if age >= 2 {
            g.summary(
                format!("A graphics driver is about {age} years old. Updating it (through your manufacturer or IT) often fixes display glitches and sluggish video calls."),
                Tone::Warning,
            )
        } else {
            g.summary("Graphics drivers are reasonably recent.", Tone::Good)
        };
    }
    g
}

fn monitors_group() -> Group {
    let monitors = Wmi::query_ns(
        "ROOT\\WMI",
        "SELECT UserFriendlyName, ManufacturerName, YearOfManufacture FROM WmiMonitorID",
    );
    let decode = |v: Option<&Variant>| -> String {
        match v {
            Some(Variant::Array(items)) => items
                .iter()
                .filter_map(n_of)
                .take_while(|c| *c != 0)
                .filter_map(|c| char::from_u32(c as u32))
                .collect(),
            _ => String::new(),
        }
    };
    let rows = monitors
        .iter()
        .map(|r| {
            vec![
                decode(r.get("UserFriendlyName")),
                decode(r.get("ManufacturerName")),
                n(r, "YearOfManufacture")
                    .map(|y| y.to_string())
                    .unwrap_or_default(),
            ]
        })
        .collect();
    Group::new("monitors", "Monitors").table(&["Name", "Maker", "Year"], rows)
}

fn physical_disks_group() -> Group {
    let disks = Wmi::query_ns(
        "ROOT\\Microsoft\\Windows\\Storage",
        "SELECT FriendlyName, MediaType, BusType, Size, HealthStatus FROM MSFT_PhysicalDisk",
    );
    let media = |c: u64| match c {
        3 => "Hard drive (HDD)",
        4 => "SSD",
        5 => "Storage-class memory",
        _ => "Unknown",
    };
    let bus = |c: u64| match c {
        1 => "SCSI",
        3 => "ATA",
        7 => "USB",
        8 => "RAID",
        11 => "SATA",
        12 => "SD",
        13 => "MMC",
        17 => "NVMe",
        _ => "Other",
    };
    let health = |c: u64| match c {
        0 => "Healthy",
        1 => "Warning",
        2 => "Unhealthy",
        _ => "Unknown",
    };
    let rows: Vec<Vec<String>> = disks
        .iter()
        .map(|r| {
            vec![
                s(r, "FriendlyName"),
                n(r, "Size").map(format::bytes).unwrap_or_default(),
                media(n(r, "MediaType").unwrap_or(0)).to_owned(),
                bus(n(r, "BusType").unwrap_or(0)).to_owned(),
                health(n(r, "HealthStatus").unwrap_or(9)).to_owned(),
            ]
        })
        .collect();

    let any_hdd = rows.iter().any(|r| r[2].starts_with("Hard"));
    let unhealthy = rows.iter().any(|r| r[4] != "Healthy");
    let nvme = rows.iter().any(|r| r[3] == "NVMe");
    let mut g = Group::new("disks", "Storage devices")
        .table(&["Disk", "Size", "Type", "Connection", "Health"], rows);
    if unhealthy {
        g = g.summary(
            "Windows reports a disk that is not healthy. Back up your files and contact IT.",
            Tone::Bad,
        );
    } else if any_hdd {
        g = g.summary("There is a spinning hard drive. It is many times slower than an SSD; keep Windows and apps on the SSD.", Tone::Warning);
    } else if nvme {
        g = g.summary("NVMe SSD: the fastest kind of storage in common use. The disk is unlikely to be a bottleneck.", Tone::Good);
    } else if g.table.is_some() {
        g = g.summary("SSD storage: fast enough for everyday work.", Tone::Good);
    }
    g
}

fn battery_group(wmi: &Wmi) -> Group {
    let batteries =
        wmi.query("SELECT Name, EstimatedChargeRemaining, BatteryStatus FROM Win32_Battery");
    let Some(r) = batteries.first() else {
        return Group::new("battery", "Battery");
    };
    let design: u64 = Wmi::query_ns(
        "ROOT\\WMI",
        "SELECT DesignedCapacity FROM BatteryStaticData",
    )
    .iter()
    .filter_map(|r| n(r, "DesignedCapacity"))
    .sum();
    let full: u64 = Wmi::query_ns(
        "ROOT\\WMI",
        "SELECT FullChargedCapacity FROM BatteryFullChargedCapacity",
    )
    .iter()
    .filter_map(|r| n(r, "FullChargedCapacity"))
    .sum();
    let on_ac = n(r, "BatteryStatus") == Some(2);

    let mut g = Group::new("battery", "Battery")
        .field(
            "Charge",
            n(r, "EstimatedChargeRemaining")
                .map(|c| format!("{c}%"))
                .unwrap_or_default(),
        )
        .field("Power", if on_ac { "Plugged in" } else { "On battery" })
        .field(
            "Design capacity",
            if design > 0 {
                format!("{design} mWh")
            } else {
                String::new()
            },
        )
        .field(
            "Full charge capacity",
            if full > 0 {
                format!("{full} mWh")
            } else {
                String::new()
            },
        );
    if design > 0 && full > 0 {
        let health = (full as f64 * 100.0 / design as f64).min(100.0);
        g = g.field("Health", format!("{health:.0}%"));
        g = if health < 60.0 {
            g.summary(format!("The battery holds only {health:.0}% of its original capacity. It is worn out; ask IT for a replacement."), Tone::Bad)
        } else if health < 80.0 {
            g.summary(format!("The battery holds {health:.0}% of its original capacity: noticeably worn, but usable."), Tone::Warning)
        } else {
            g.summary(
                format!("The battery holds {health:.0}% of its original capacity: in good shape."),
                Tone::Good,
            )
        };
    }
    if !on_ac {
        g = g.field(
            "Tip",
            "On battery, Windows may slow the processor to save power. Plug in for full speed.",
        );
    }
    g
}

fn network_adapters_group(wmi: &Wmi) -> Group {
    let adapters = wmi.query(
        "SELECT Name, NetConnectionID, Speed, MACAddress, NetEnabled FROM Win32_NetworkAdapter WHERE PhysicalAdapter = TRUE",
    );
    let rows = adapters
        .iter()
        .map(|r| {
            let speed = n(r, "Speed").filter(|s| *s > 0 && *s < u64::MAX / 2);
            vec![
                s(r, "NetConnectionID"),
                s(r, "Name"),
                if b(r, "NetEnabled") == Some(true) {
                    "Connected".into()
                } else {
                    "Not connected".into()
                },
                speed
                    .map(|v| {
                        if v >= 1_000_000_000 {
                            format!("{} Gbit/s", v / 1_000_000_000)
                        } else {
                            format!("{} Mbit/s", v / 1_000_000)
                        }
                    })
                    .unwrap_or_default(),
            ]
        })
        .collect();
    Group::new("adapters", "Network adapters")
        .table(&["Connection", "Adapter", "Status", "Link speed"], rows)
}

// ---------- Software ----------

fn windows_os_group(os: &[Row]) -> Group {
    let Some(r) = os.first() else {
        return os_group();
    };
    let current = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion")
        .ok();
    let display_version: String = current
        .as_ref()
        .and_then(|k| k.get_value("DisplayVersion").ok())
        .unwrap_or_default();
    let ubr: u32 = current
        .as_ref()
        .and_then(|k| k.get_value("UBR").ok())
        .unwrap_or_default();
    let uptime = sysinfo::System::uptime().unwrap_or_default();
    let (text, tone) = uptime_summary(uptime);

    Group::new("os", "Windows")
        .field("Edition", s(r, "Caption"))
        .field("Version", display_version)
        .field(
            "Build",
            if ubr > 0 {
                format!("{}.{ubr}", s(r, "BuildNumber"))
            } else {
                s(r, "BuildNumber")
            },
        )
        .field("Architecture", s(r, "OSArchitecture"))
        .field("Installed on", date(r, "InstallDate"))
        .field("Last start", date(r, "LastBootUpTime"))
        .field("Running for", uptime_text(uptime))
        .private(
            "Computer name",
            sysinfo::System::host_name().unwrap_or_default(),
        )
        .summary(text, tone)
}

struct StartupEntry {
    name: String,
    command: String,
    scope: &'static str,
    enabled: bool,
}

fn startup_group() -> Group {
    let mut entries = Vec::new();
    let run = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    let approved = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved";

    let sources: [(RegKey, &str, u32, &'static str, &str); 3] = [
        (
            RegKey::predef(HKEY_CURRENT_USER),
            run,
            KEY_READ,
            "You",
            "Run",
        ),
        (
            RegKey::predef(HKEY_LOCAL_MACHINE),
            run,
            KEY_READ | KEY_WOW64_64KEY,
            "All users",
            "Run",
        ),
        (
            RegKey::predef(HKEY_LOCAL_MACHINE),
            run,
            KEY_READ | KEY_WOW64_32KEY,
            "All users",
            "Run32",
        ),
    ];
    for (hive, path, flags, scope, approved_name) in sources {
        let Ok(key) = hive.open_subkey_with_flags(path, flags) else {
            continue;
        };
        let approvals = hive
            .open_subkey(format!("{approved}\\{approved_name}"))
            .ok();
        for (name, value) in key.enum_values().flatten() {
            let command = value.to_string();
            entries.push(StartupEntry {
                enabled: is_approved(approvals.as_ref(), &name),
                name,
                command,
                scope,
            });
        }
    }

    let user_folder = std::env::var_os("APPDATA")
        .map(|a| PathBuf::from(a).join("Microsoft\\Windows\\Start Menu\\Programs\\Startup"));
    let common_folder = std::env::var_os("ProgramData")
        .map(|p| PathBuf::from(p).join("Microsoft\\Windows\\Start Menu\\Programs\\StartUp"));
    for (folder, scope) in [(user_folder, "You"), (common_folder, "All users")] {
        let Some(folder) = folder else { continue };
        let approvals = if scope == "You" {
            RegKey::predef(HKEY_CURRENT_USER)
                .open_subkey(format!("{approved}\\StartupFolder"))
                .ok()
        } else {
            RegKey::predef(HKEY_LOCAL_MACHINE)
                .open_subkey(format!("{approved}\\StartupFolder"))
                .ok()
        };
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let file = entry.file_name().to_string_lossy().into_owned();
            if file.eq_ignore_ascii_case("desktop.ini") {
                continue;
            }
            entries.push(StartupEntry {
                enabled: is_approved(approvals.as_ref(), &file),
                name: file.trim_end_matches(".lnk").to_owned(),
                command: "Startup folder shortcut".into(),
                scope,
            });
        }
    }

    entries.sort_by(|a, b| {
        b.enabled
            .cmp(&a.enabled)
            .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    let enabled = entries.iter().filter(|e| e.enabled).count();
    let rows = entries
        .iter()
        .map(|e| {
            vec![
                e.name.clone(),
                if e.enabled {
                    "Enabled".into()
                } else {
                    "Disabled".into()
                },
                e.scope.to_owned(),
                e.command.chars().take(120).collect(),
            ]
        })
        .collect();

    let (text, tone) = match enabled {
        0..=6 => (format!("{enabled} programs start with Windows: a lean start-up."), Tone::Good),
        7..=14 => (
            format!("{enabled} programs start with Windows. Each one delays start-up and keeps running in the background; disable the ones you do not need in Task Manager → Startup apps."),
            Tone::Neutral,
        ),
        _ => (
            format!("{enabled} programs start with Windows — a lot. They slow down start-up and use memory all day. Disable unneeded ones in Task Manager → Startup apps."),
            Tone::Warning,
        ),
    };
    Group::new("startup", "Startup programs")
        .table(&["Program", "State", "For", "Command"], rows)
        .summary(text, tone)
}

/// Task Manager stores enabled/disabled state here: first byte even = enabled.
fn is_approved(approvals: Option<&RegKey>, name: &str) -> bool {
    approvals
        .and_then(|k| k.get_raw_value(name).ok())
        .and_then(|v| v.bytes.first().copied())
        .map(|first| first % 2 == 0)
        .unwrap_or(true)
}

fn programs_group() -> Group {
    let uninstall = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall";
    let mut seen = std::collections::HashSet::new();
    let mut rows: Vec<(u64, Vec<String>)> = Vec::new();
    let sources = [
        (
            RegKey::predef(HKEY_LOCAL_MACHINE),
            KEY_READ | KEY_WOW64_64KEY,
        ),
        (
            RegKey::predef(HKEY_LOCAL_MACHINE),
            KEY_READ | KEY_WOW64_32KEY,
        ),
        (RegKey::predef(HKEY_CURRENT_USER), KEY_READ),
    ];
    for (hive, flags) in sources {
        let Ok(root) = hive.open_subkey_with_flags(uninstall, flags) else {
            continue;
        };
        for sub in root.enum_keys().flatten() {
            let Ok(key) = root.open_subkey_with_flags(&sub, flags) else {
                continue;
            };
            let name: String = key.get_value("DisplayName").unwrap_or_default();
            let system: u32 = key.get_value("SystemComponent").unwrap_or(0);
            let parent: Result<String, _> = key.get_value("ParentKeyName");
            if name.trim().is_empty() || system == 1 || parent.is_ok() {
                continue;
            }
            let version: String = key.get_value("DisplayVersion").unwrap_or_default();
            if !seen.insert((name.clone(), version.clone())) {
                continue;
            }
            let publisher: String = key.get_value("Publisher").unwrap_or_default();
            let installed: String = key.get_value("InstallDate").unwrap_or_default();
            let size_kb: u32 = key.get_value("EstimatedSize").unwrap_or(0);
            rows.push((
                size_kb as u64,
                vec![
                    name,
                    version,
                    publisher,
                    date_from_compact(&installed).unwrap_or_default(),
                    if size_kb > 0 {
                        format::bytes(size_kb as u64 * 1024)
                    } else {
                        String::new()
                    },
                ],
            ));
        }
    }
    rows.sort_by(|a, b| a.1[0].to_lowercase().cmp(&b.1[0].to_lowercase()));
    let count = rows.len();
    Group::new("programs", "Installed programs")
        .table(&["Program", "Version", "Publisher", "Installed", "Size"], rows.into_iter().map(|r| r.1).collect())
        .summary(
            format!("{count} programs installed. Programs you never use still take disk space, and some run updaters or services in the background."),
            Tone::Neutral,
        )
}

fn dotnet_group() -> Group {
    let mut rows = Vec::new();
    // .NET Framework 4.x: the "Release" number maps to a version.
    if let Ok(key) = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey("SOFTWARE\\Microsoft\\NET Framework Setup\\NDP\\v4\\Full")
    {
        let release: u32 = key.get_value("Release").unwrap_or(0);
        let version = match release {
            533_320.. => "4.8.1",
            528_040.. => "4.8",
            461_808.. => "4.7.2",
            461_308.. => "4.7.1",
            460_798.. => "4.7",
            394_802.. => "4.6.2",
            _ => "4.x",
        };
        rows.push(vec![".NET Framework".into(), version.into()]);
    }
    // .NET (Core) runtimes and SDKs installed side by side.
    let program_files = std::env::var_os("ProgramFiles")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("C:\\Program Files"));
    let dotnet = program_files.join("dotnet");
    for entry in std::fs::read_dir(dotnet.join("shared"))
        .into_iter()
        .flatten()
        .flatten()
    {
        let framework = entry.file_name().to_string_lossy().into_owned();
        let mut versions: Vec<String> = std::fs::read_dir(entry.path())
            .into_iter()
            .flatten()
            .flatten()
            .map(|v| v.file_name().to_string_lossy().into_owned())
            .collect();
        versions.sort();
        if !versions.is_empty() {
            rows.push(vec![framework, versions.join(", ")]);
        }
    }
    let mut sdks: Vec<String> = std::fs::read_dir(dotnet.join("sdk"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|v| v.file_name().to_string_lossy().into_owned())
        .filter(|v| v.chars().next().is_some_and(|c| c.is_ascii_digit()))
        .collect();
    sdks.sort();
    if !sdks.is_empty() {
        rows.push(vec!["SDKs".into(), sdks.join(", ")]);
    }
    let many_sdks = sdks.len() > 4;
    let mut g = Group::new("dotnet", ".NET").table(&["Component", "Versions"], rows);
    if many_sdks {
        g = g.summary(
            format!("{} .NET SDKs are installed side by side. Old ones can be removed from Installed apps to save several hundred MB each.", sdks.len()),
            Tone::Neutral,
        );
    }
    g
}

fn services_group(wmi: &Wmi) -> Group {
    let services =
        wmi.query("SELECT Name, DisplayName, StartMode FROM Win32_Service WHERE State = 'Running'");
    let mut rows: Vec<Vec<String>> = services
        .iter()
        .map(|r| vec![s(r, "DisplayName"), s(r, "Name"), s(r, "StartMode")])
        .collect();
    rows.sort_by(|a, b| a[0].to_lowercase().cmp(&b[0].to_lowercase()));
    let count = rows.len();
    Group::new("services", "Running services")
        .table(&["Service", "Name", "Start"], rows)
        .summary(
            format!("{count} background services are running. Most belong to Windows; do not disable them without knowing what they do."),
            Tone::Neutral,
        )
}

fn security_group() -> Group {
    let defender = Wmi::query_ns(
        "ROOT\\Microsoft\\Windows\\Defender",
        "SELECT AMServiceEnabled, RealTimeProtectionEnabled, AntivirusSignatureLastUpdated FROM MSFT_MpComputerStatus",
    );
    let secure_boot: Option<u32> = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey("SYSTEM\\CurrentControlSet\\Control\\SecureBoot\\State")
        .ok()
        .and_then(|k| k.get_value("UEFISecureBootEnabled").ok());

    let mut g = Group::new("security", "Security");
    let mut realtime = None;
    if let Some(r) = defender.first() {
        realtime = b(r, "RealTimeProtectionEnabled");
        g = g
            .field(
                "Microsoft Defender",
                if b(r, "AMServiceEnabled") == Some(true) {
                    "Active"
                } else {
                    "Not active (another antivirus may be in charge)"
                },
            )
            .field(
                "Real-time protection",
                match realtime {
                    Some(true) => "On",
                    Some(false) => "Off",
                    None => "",
                },
            )
            .field(
                "Definitions updated",
                date(r, "AntivirusSignatureLastUpdated"),
            );
    }
    if let Some(v) = secure_boot {
        g = g.field("Secure Boot", if v == 1 { "On" } else { "Off" });
    }
    match realtime {
        Some(false) => g.summary("Defender's real-time protection is off. On a work computer this is usually handled by another product — check with IT.", Tone::Warning),
        Some(true) => g.summary("Defender is protecting this computer in real time.", Tone::Good),
        None => g,
    }
}
