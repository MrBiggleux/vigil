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
use crate::tr;

pub(crate) type Row = HashMap<String, Variant>;

pub(crate) struct Wmi {
    pub(crate) cimv2: Option<WMIConnection>,
}

impl Wmi {
    pub(crate) fn query(&self, q: &str) -> Vec<Row> {
        self.cimv2
            .as_ref()
            .and_then(|c| c.raw_query(q).ok())
            .unwrap_or_default()
    }

    pub(crate) fn query_ns(namespace: &str, q: &str) -> Vec<Row> {
        WMIConnection::with_namespace_path(namespace)
            .ok()
            .and_then(|c| c.raw_query(q).ok())
            .unwrap_or_default()
    }
}

pub(crate) fn s(row: &Row, key: &str) -> String {
    match row.get(key) {
        Some(Variant::String(v)) => v.trim().to_owned(),
        Some(Variant::Bool(b)) => b.to_string(),
        Some(other) => n_of(other).map(|n| n.to_string()).unwrap_or_default(),
        None => String::new(),
    }
}

pub(crate) fn n(row: &Row, key: &str) -> Option<u64> {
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

/// A number, floating point included (sensor values are `R4`).
pub(crate) fn f(row: &Row, key: &str) -> Option<f64> {
    match row.get(key)? {
        Variant::R4(x) => Some(*x as f64),
        Variant::R8(x) => Some(*x),
        Variant::String(x) => x.trim().parse().ok(),
        other => n_of(other).map(|v| v as f64),
    }
}

pub(crate) fn b(row: &Row, key: &str) -> Option<bool> {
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
        section("summary", tr!("Summary", "Résumé"), vec![summary]),
        section(
            "hardware",
            tr!("Hardware", "Matériel"),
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
            tr!("Software", "Logiciels"),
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
        .find(|f| f.label == tr!("Installed", "Installée"))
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
        .find(|f| f.label == tr!("Edition", "Édition"))
        .map(|f| f.value.clone())
        .unwrap_or_default();

    let mut group = Group::new("overview", tr!("This computer", "Cet ordinateur"))
        .field(tr!("Model", "Modèle"), model)
        .field(
            tr!("Processor", "Processeur"),
            cpu.first().map(|r| s(r, "Name")).unwrap_or_default(),
        )
        .field(tr!("Memory", "Mémoire"), installed)
        .field(
            tr!("Graphics", "Carte graphique"),
            gpus.iter()
                .map(|r| s(r, "Name"))
                .collect::<Vec<_>>()
                .join(" + "),
        )
        .field(
            tr!("Main disk", "Disque principal"),
            disk.unwrap_or_default(),
        )
        .field("Windows", os_name);

    if let Some(age) = years_since(&bios_date) {
        let (text, tone) = match age {
            0..=2 => (
                tr!(
                    format!("Firmware dated {bios_date}: a recent computer."),
                    format!("Micrologiciel daté du {bios_date}\u{202f}: un ordinateur récent.")
                ),
                Tone::Good,
            ),
            3..=4 => (
                tr!(
                    format!("Firmware dated {bios_date}: the computer is probably {age} years old, mid-life for a work laptop."),
                    format!("Micrologiciel daté du {bios_date}\u{202f}: l'ordinateur a sans doute {age}\u{a0}ans, la moitié de la vie d'un portable professionnel.")
                ),
                Tone::Neutral,
            ),
            _ => (
                tr!(
                    format!("Firmware dated {bios_date}: the computer is probably {age} years old or more. Slowness may simply be its age."),
                    format!("Micrologiciel daté du {bios_date}\u{202f}: l'ordinateur a sans doute {age}\u{a0}ans ou plus. Sa lenteur peut simplement venir de son âge.")
                ),
                Tone::Warning,
            ),
        };
        group = group.summary(text, tone);
    }
    group
}

// ---------- Hardware ----------

fn computer_group(system: &[Row], bios: &[Row], board: &[Row]) -> Group {
    let mut g = Group::new("computer", tr!("Computer", "Ordinateur"));
    if let Some(r) = system.first() {
        g = g
            .field(tr!("Manufacturer", "Fabricant"), s(r, "Manufacturer"))
            .field(tr!("Model", "Modèle"), s(r, "Model"))
            .field(tr!("System type", "Type de système"), s(r, "SystemType"));
        if b(r, "PartOfDomain") == Some(true) {
            g = g.private(tr!("Domain", "Domaine"), s(r, "Domain"));
        }
    }
    if let Some(r) = board.first() {
        g = g.field(
            tr!("Motherboard", "Carte mère"),
            format!("{} {}", s(r, "Manufacturer"), s(r, "Product")),
        );
    }
    if let Some(r) = bios.first() {
        g = g
            .field(
                "BIOS / UEFI",
                format!("{} {}", s(r, "Manufacturer"), s(r, "SMBIOSBIOSVersion")),
            )
            .field(
                tr!("Firmware date", "Date du micrologiciel"),
                date(r, "ReleaseDate"),
            )
            .private(
                tr!("Serial number", "Numéro de série"),
                s(r, "SerialNumber"),
            );
    }
    g
}

fn processor_group(cpu: &[Row]) -> Group {
    let Some(r) = cpu.first() else {
        return cpu_group();
    };
    let cores = n(r, "NumberOfCores").unwrap_or(0) as usize;
    let threads = n(r, "NumberOfLogicalProcessors").unwrap_or(0) as usize;
    let mut g = Group::new("cpu", tr!("Processor", "Processeur"))
        .field(tr!("Model", "Modèle"), s(r, "Name"))
        .field(tr!("Cores", "Cœurs"), cores.to_string())
        .field(tr!("Threads", "Threads"), threads.to_string())
        .field(
            tr!("Base speed", "Fréquence de base"),
            n(r, "MaxClockSpeed")
                .map(|m| super::ghz(m as f64 / 1000.0))
                .unwrap_or_default(),
        )
        .field(
            tr!("L2 cache", "Cache L2"),
            n(r, "L2CacheSize")
                .map(|k| format::bytes(k * 1024))
                .unwrap_or_default(),
        )
        .field(
            tr!("L3 cache", "Cache L3"),
            n(r, "L3CacheSize")
                .map(|k| format::bytes(k * 1024))
                .unwrap_or_default(),
        )
        .field(tr!("Socket", "Support"), s(r, "SocketDesignation"));
    if let Some(v) = b(r, "VirtualizationFirmwareEnabled") {
        g = g.field(
            tr!("Virtualization", "Virtualisation"),
            if v {
                tr!(
                    "Enabled (WSL, Docker and Hyper-V can run)",
                    "Activée (WSL, Docker et Hyper-V peuvent fonctionner)"
                )
            } else {
                tr!("Disabled in firmware", "Désactivée dans le micrologiciel")
            },
        );
    }
    if cpu.len() > 1 {
        g = g.field(tr!("Processors", "Processeurs"), cpu.len().to_string());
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
        text.push_str(tr!(
            " It is soldered to the board (LPDDR), so it cannot be upgraded.",
            " Elle est soudée à la carte mère (LPDDR)\u{202f}: impossible d'en ajouter."
        ));
    } else if slots > used_slots {
        let free = slots - used_slots;
        text.push_str(&tr!(
            format!(" {free} of {slots} slots are free: memory can be added."),
            format!(" {free} emplacements sur {slots} sont libres\u{202f}: on peut ajouter de la mémoire.")
        ));
    } else if slots > 0 {
        text.push_str(tr!(
            " All slots are used: upgrading means replacing modules with bigger ones.",
            " Tous les emplacements sont occupés\u{202f}: pour en ajouter, il faut remplacer les barrettes par de plus grandes."
        ));
    }

    Group::new("memory", tr!("Memory", "Mémoire"))
        .field(tr!("Installed", "Installée"), format::bytes(total))
        .field(tr!("Type", "Type"), kind)
        .field(
            tr!("Slots", "Emplacements"),
            if slots > 0 {
                tr!(
                    format!("{used_slots} used of {slots}"),
                    format!("{used_slots} occupés sur {slots}")
                )
            } else {
                String::new()
            },
        )
        .field(
            tr!("Maximum supported", "Maximum pris en charge"),
            if max_kb > 0 {
                format::bytes(max_kb * 1024)
            } else {
                String::new()
            },
        )
        .table(
            &[
                tr!("Slot", "Emplacement"),
                tr!("Size", "Taille"),
                tr!("Type", "Type"),
                tr!("Speed", "Vitesse"),
                tr!("Manufacturer", "Fabricant"),
                tr!("Part number", "Référence"),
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
                    tr!("4 GB or more", "4 Go ou plus").into()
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
    let mut g = Group::new("graphics", tr!("Graphics", "Carte graphique")).table(
        &[
            tr!("Adapter", "Carte"),
            tr!("Memory", "Mémoire"),
            tr!("Driver", "Pilote"),
            tr!("Driver date", "Date du pilote"),
            tr!("Display mode", "Mode d'affichage"),
        ],
        rows,
    );
    if let Some(age) = oldest_driver {
        g = if age >= 2 {
            g.summary(
                tr!(
                    format!("A graphics driver is about {age} years old. Updating it (through your manufacturer or IT) often fixes display glitches and sluggish video calls."),
                    format!("Un pilote graphique a environ {age}\u{a0}ans. Le mettre à jour (par le fabricant ou le service informatique) corrige souvent les défauts d'affichage et les appels vidéo saccadés.")
                ),
                Tone::Warning,
            )
        } else {
            g.summary(
                tr!(
                    "Graphics drivers are reasonably recent.",
                    "Les pilotes graphiques sont assez récents."
                ),
                Tone::Good,
            )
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
    Group::new("monitors", tr!("Monitors", "Écrans")).table(
        &[
            tr!("Name", "Nom"),
            tr!("Maker", "Fabricant"),
            tr!("Year", "Année"),
        ],
        rows,
    )
}

fn physical_disks_group() -> Group {
    let disks = Wmi::query_ns(
        "ROOT\\Microsoft\\Windows\\Storage",
        "SELECT FriendlyName, MediaType, BusType, Size, HealthStatus FROM MSFT_PhysicalDisk",
    );
    let media = |c: u64| match c {
        3 => tr!("Hard drive (HDD)", "Disque dur (HDD)"),
        4 => "SSD",
        5 => tr!("Storage-class memory", "Mémoire de stockage (SCM)"),
        _ => tr!("Unknown", "Inconnu"),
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
        _ => tr!("Other", "Autre"),
    };
    let health = |c: u64| match c {
        0 => tr!("Healthy", "Bon état"),
        1 => tr!("Warning", "Avertissement"),
        2 => tr!("Unhealthy", "Défaillant"),
        _ => tr!("Unknown", "Inconnu"),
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

    // Decided from the raw codes, not from the (translated) table text.
    let any_hdd = disks.iter().any(|r| n(r, "MediaType") == Some(3));
    let unhealthy = disks.iter().any(|r| n(r, "HealthStatus").unwrap_or(9) != 0);
    let nvme = disks.iter().any(|r| n(r, "BusType") == Some(17));
    let mut g = Group::new("disks", tr!("Storage devices", "Périphériques de stockage")).table(
        &[
            tr!("Disk", "Disque"),
            tr!("Size", "Taille"),
            tr!("Type", "Type"),
            tr!("Connection", "Connexion"),
            tr!("Health", "État"),
        ],
        rows,
    );
    if unhealthy {
        g = g.summary(
            tr!(
                "Windows reports a disk that is not healthy. Back up your files and contact IT.",
                "Windows signale un disque en mauvais état. Sauvegardez vos fichiers et contactez le service informatique."
            ),
            Tone::Bad,
        );
    } else if any_hdd {
        g = g.summary(
            tr!(
                "There is a spinning hard drive. It is many times slower than an SSD; keep Windows and apps on the SSD.",
                "Il y a un disque dur mécanique. Il est bien plus lent qu'un SSD\u{202f}; gardez Windows et les applications sur le SSD."
            ),
            Tone::Warning,
        );
    } else if nvme {
        g = g.summary(
            tr!(
                "NVMe SSD: the fastest kind of storage in common use. The disk is unlikely to be a bottleneck.",
                "SSD NVMe\u{202f}: le stockage courant le plus rapide. Le disque a peu de chances d'être un goulot d'étranglement."
            ),
            Tone::Good,
        );
    } else if g.table.is_some() {
        g = g.summary(
            tr!(
                "SSD storage: fast enough for everyday work.",
                "Stockage SSD\u{202f}: assez rapide pour le travail de tous les jours."
            ),
            Tone::Good,
        );
    }
    g
}

fn battery_group(wmi: &Wmi) -> Group {
    let batteries =
        wmi.query("SELECT Name, EstimatedChargeRemaining, BatteryStatus FROM Win32_Battery");
    let Some(r) = batteries.first() else {
        return Group::new("battery", tr!("Battery", "Batterie"));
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

    let mut g = Group::new("battery", tr!("Battery", "Batterie"))
        .field(
            tr!("Charge", "Charge"),
            n(r, "EstimatedChargeRemaining")
                .map(|c| tr!(format!("{c}%"), format!("{c}\u{202f}%")))
                .unwrap_or_default(),
        )
        .field(
            tr!("Power", "Alimentation"),
            if on_ac {
                tr!("Plugged in", "Sur secteur")
            } else {
                tr!("On battery", "Sur batterie")
            },
        )
        .field(
            tr!("Design capacity", "Capacité d'origine"),
            if design > 0 {
                format!("{design} mWh")
            } else {
                String::new()
            },
        )
        .field(
            tr!("Full charge capacity", "Capacité à pleine charge"),
            if full > 0 {
                format!("{full} mWh")
            } else {
                String::new()
            },
        );
    if design > 0 && full > 0 {
        let health = (full as f64 * 100.0 / design as f64).min(100.0);
        g = g.field(
            tr!("Health", "État"),
            tr!(format!("{health:.0}%"), format!("{health:.0}\u{202f}%")),
        );
        g = if health < 60.0 {
            g.summary(
                tr!(
                    format!("The battery holds only {health:.0}% of its original capacity. It is worn out; ask IT for a replacement."),
                    format!("La batterie ne garde plus que {health:.0}\u{202f}% de sa capacité d'origine. Elle est usée\u{202f}; demandez son remplacement au service informatique.")
                ),
                Tone::Bad,
            )
        } else if health < 80.0 {
            g.summary(
                tr!(
                    format!("The battery holds {health:.0}% of its original capacity: noticeably worn, but usable."),
                    format!("La batterie garde {health:.0}\u{202f}% de sa capacité d'origine\u{202f}: nettement usée, mais utilisable.")
                ),
                Tone::Warning,
            )
        } else {
            g.summary(
                tr!(
                    format!("The battery holds {health:.0}% of its original capacity: in good shape."),
                    format!("La batterie garde {health:.0}\u{202f}% de sa capacité d'origine\u{202f}: en bon état.")
                ),
                Tone::Good,
            )
        };
    }
    if !on_ac {
        g = g.field(
            tr!("Tip", "Conseil"),
            tr!(
                "On battery, Windows may slow the processor to save power. Plug in for full speed.",
                "Sur batterie, Windows peut ralentir le processeur pour économiser l'énergie. Branchez le secteur pour retrouver toute la vitesse."
            ),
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
                    tr!("Connected", "Connecté").into()
                } else {
                    tr!("Not connected", "Non connecté").into()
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
    Group::new("adapters", tr!("Network adapters", "Cartes réseau")).table(
        &[
            tr!("Connection", "Connexion"),
            tr!("Adapter", "Carte"),
            tr!("Status", "État"),
            tr!("Link speed", "Débit de la liaison"),
        ],
        rows,
    )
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
        .field(tr!("Edition", "Édition"), s(r, "Caption"))
        .field(tr!("Version", "Version"), display_version)
        .field(
            tr!("Build", "Build"),
            if ubr > 0 {
                format!("{}.{ubr}", s(r, "BuildNumber"))
            } else {
                s(r, "BuildNumber")
            },
        )
        .field(tr!("Architecture", "Architecture"), s(r, "OSArchitecture"))
        .field(tr!("Installed on", "Installé le"), date(r, "InstallDate"))
        .field(
            tr!("Last start", "Dernier démarrage"),
            date(r, "LastBootUpTime"),
        )
        .field(tr!("Running for", "Allumé depuis"), uptime_text(uptime))
        .private(
            tr!("Computer name", "Nom de l'ordinateur"),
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
                command: tr!("Startup folder shortcut", "Raccourci du dossier Démarrage").into(),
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
                    tr!("Enabled", "Activé").into()
                } else {
                    tr!("Disabled", "Désactivé").into()
                },
                // `scope` is an internal key ("You" / "All users").
                if e.scope == "You" {
                    tr!("You", "Vous").into()
                } else {
                    tr!("All users", "Tous les utilisateurs").into()
                },
                e.command.chars().take(120).collect(),
            ]
        })
        .collect();

    let (text, tone) = match enabled {
        0..=6 => (
            tr!(
                format!("{enabled} programs start with Windows: a lean start-up."),
                format!("{enabled} programmes démarrent avec Windows\u{202f}: un démarrage léger.")
            ),
            Tone::Good,
        ),
        7..=14 => (
            tr!(
                format!("{enabled} programs start with Windows. Each one delays start-up and keeps running in the background; disable the ones you do not need in Task Manager → Startup apps."),
                format!("{enabled} programmes démarrent avec Windows. Chacun retarde le démarrage et continue de tourner en arrière-plan\u{202f}; désactivez ceux dont vous n'avez pas besoin dans Gestionnaire des tâches → Applications de démarrage.")
            ),
            Tone::Neutral,
        ),
        _ => (
            tr!(
                format!("{enabled} programs start with Windows — a lot. They slow down start-up and use memory all day. Disable unneeded ones in Task Manager → Startup apps."),
                format!("{enabled} programmes démarrent avec Windows — c'est beaucoup. Ils ralentissent le démarrage et occupent de la mémoire toute la journée. Désactivez ceux qui sont inutiles dans Gestionnaire des tâches → Applications de démarrage.")
            ),
            Tone::Warning,
        ),
    };
    Group::new(
        "startup",
        tr!("Startup programs", "Programmes au démarrage"),
    )
    .table(
        &[
            tr!("Program", "Programme"),
            tr!("State", "État"),
            tr!("For", "Pour"),
            tr!("Command", "Commande"),
        ],
        rows,
    )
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
    Group::new("programs", tr!("Installed programs", "Programmes installés"))
        .table(
            &[
                tr!("Program", "Programme"),
                tr!("Version", "Version"),
                tr!("Publisher", "Éditeur"),
                tr!("Installed", "Installé le"),
                tr!("Size", "Taille"),
            ],
            rows.into_iter().map(|r| r.1).collect(),
        )
        .summary(
            tr!(
                format!("{count} programs installed. Programs you never use still take disk space, and some run updaters or services in the background."),
                format!("{count} programmes installés. Ceux que vous n'utilisez jamais occupent quand même de l'espace disque, et certains font tourner des services ou des outils de mise à jour en arrière-plan.")
            ),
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
    let mut g = Group::new("dotnet", ".NET").table(
        &[tr!("Component", "Composant"), tr!("Versions", "Versions")],
        rows,
    );
    if many_sdks {
        let count = sdks.len();
        g = g.summary(
            tr!(
                format!("{count} .NET SDKs are installed side by side. Old ones can be removed from Installed apps to save several hundred MB each."),
                format!("{count} SDK .NET sont installés côte à côte. Les anciens peuvent être supprimés depuis Applications installées pour gagner plusieurs centaines de Mo chacun.")
            ),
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
    Group::new("services", tr!("Running services", "Services en cours d'exécution"))
        .table(
            &[
                tr!("Service", "Service"),
                tr!("Name", "Nom"),
                tr!("Start", "Démarrage"),
            ],
            rows,
        )
        .summary(
            tr!(
                format!("{count} background services are running. Most belong to Windows; do not disable them without knowing what they do."),
                format!("{count} services tournent en arrière-plan. La plupart appartiennent à Windows\u{202f}; ne les désactivez pas sans savoir ce qu'ils font.")
            ),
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

    let mut g = Group::new("security", tr!("Security", "Sécurité"));
    let mut realtime = None;
    if let Some(r) = defender.first() {
        realtime = b(r, "RealTimeProtectionEnabled");
        g = g
            .field(
                "Microsoft Defender",
                if b(r, "AMServiceEnabled") == Some(true) {
                    tr!("Active", "Actif")
                } else {
                    tr!(
                        "Not active (another antivirus may be in charge)",
                        "Inactif (un autre antivirus est peut-être en place)"
                    )
                },
            )
            .field(
                tr!("Real-time protection", "Protection en temps réel"),
                match realtime {
                    Some(true) => tr!("On", "Activée"),
                    Some(false) => tr!("Off", "Désactivée"),
                    None => "",
                },
            )
            .field(
                tr!("Definitions updated", "Définitions mises à jour le"),
                date(r, "AntivirusSignatureLastUpdated"),
            );
    }
    if let Some(v) = secure_boot {
        g = g.field(
            tr!("Secure Boot", "Démarrage sécurisé"),
            if v == 1 {
                tr!("On", "Activé")
            } else {
                tr!("Off", "Désactivé")
            },
        );
    }
    match realtime {
        Some(false) => g.summary(
            tr!(
                "Defender's real-time protection is off. On a work computer this is usually handled by another product — check with IT.",
                "La protection en temps réel de Defender est désactivée. Sur un ordinateur professionnel, un autre produit s'en charge généralement — vérifiez auprès du service informatique."
            ),
            Tone::Warning,
        ),
        Some(true) => g.summary(
            tr!(
                "Defender is protecting this computer in real time.",
                "Defender protège cet ordinateur en temps réel."
            ),
            Tone::Good,
        ),
        None => g,
    }
}
