//! The simulated laptop of `VIGIL_MOCK=1` for Services, Updates, Storage and
//! System info: the same data as the web preview (src/lib/services.ts,
//! software.ts, storage.ts, inventory.ts, health.ts), so both versions can be
//! compared screen by screen. Actions only change this memory.

use std::cell::RefCell;

use vigil_app::services::ServiceRow;
use vigil_core::identity::SignState;
use vigil_core::service_removal::{Assessment, Backup, Plan};
use vigil_core::services::{self, ServiceAction, ServiceInfo, StartType};
use vigil_core::tr;

const MB: u64 = 1024 * 1024;
const GB: u64 = 1024 * MB;

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
}

// ---------- services ----------

struct Svc {
    name: &'static str,
    display: &'static str,
    state: &'static str,
    start: StartType,
    description: &'static str,
    binary: &'static str,
    account: &'static str,
    shared: bool,
    third: bool,
    orphan: bool,
    can_stop: Option<bool>,
    memory: u64,
}

const SVCHOST: &str = r"C:\Windows\system32\svchost.exe -k netsvcs -p";

fn svc(name: &'static str, display: &'static str, state: &'static str, start: StartType) -> Svc {
    Svc {
        name,
        display,
        state,
        start,
        description: "",
        binary: SVCHOST,
        account: "LocalSystem",
        shared: true,
        third: false,
        orphan: false,
        can_stop: None,
        memory: 0,
    }
}

fn initial_services() -> Vec<Svc> {
    use StartType::*;
    vec![
        Svc {
            description: "Provides storage, processing and controlled access of data, and rapid transaction processing.",
            binary: r#""C:\Program Files\Microsoft SQL Server\MSSQL16.MSSQLSERVER\MSSQL\Binn\sqlservr.exe" -sMSSQLSERVER"#,
            account: r"NT Service\MSSQLSERVER",
            shared: false,
            third: true,
            memory: 19 * GB / 10,
            ..svc("MSSQLSERVER", "SQL Server (MSSQLSERVER)", "Running", Automatic)
        },
        Svc {
            binary: r#""C:\Program Files\Docker\Docker\com.docker.service""#,
            shared: false,
            third: true,
            memory: 48 * MB,
            ..svc("com.docker.service", "Docker Desktop Service", "Running", Automatic)
        },
        Svc {
            description: "Provides content indexing, property caching, and search results for files, e-mail, and other content.",
            binary: r"C:\Windows\system32\SearchIndexer.exe /Embedding",
            shared: false,
            memory: 62 * MB,
            ..svc("WSearch", "Windows Search", "Running", AutomaticDelayed)
        },
        Svc {
            description: "Maintains and improves system performance over time.",
            memory: 34 * MB,
            ..svc("SysMain", "SysMain", "Running", Automatic)
        },
        Svc {
            description: "This service spools print jobs and handles interaction with the printer.",
            binary: r"C:\Windows\System32\spoolsv.exe",
            shared: false,
            memory: 9 * MB,
            ..svc("Spooler", "Print Spooler", "Running", Automatic)
        },
        Svc {
            memory: 21 * MB,
            ..svc("DiagTrack", "Connected User Experiences and Telemetry", "Running", Automatic)
        },
        Svc {
            binary: r#""C:\Program Files (x86)\Google\Update\GoogleUpdate.exe" /svc"#,
            third: true,
            shared: false,
            ..svc("gupdate", "Google Update Service (gupdate)", "Stopped", AutomaticDelayed)
        },
        Svc {
            description: "Enables the detection, download, and installation of updates for Windows and other programs.",
            memory: 27 * MB,
            ..svc("wuauserv", "Windows Update", "Running", Manual)
        },
        Svc {
            memory: 12 * MB,
            ..svc("AudioSrv", "Windows Audio", "Running", Automatic)
        },
        Svc {
            can_stop: Some(false),
            memory: 14 * MB,
            ..svc("RpcSs", "Remote Procedure Call (RPC)", "Running", Automatic)
        },
        svc("XblGameSave", "Xbox Live Game Save", "Stopped", Manual),
        Svc {
            binary: r#""C:\Program Files\OldVPN\vpnsvc.exe" -service"#,
            third: true,
            shared: false,
            orphan: true,
            description: "Keeps the OldVPN tunnel available.",
            ..svc("OldVpnSvc", "OldVPN Connection Service", "Stopped", Automatic)
        },
        Svc {
            binary: r"C:\Program Files (x86)\HP\PrintHelper\hpph.exe",
            third: true,
            shared: false,
            orphan: true,
            ..svc("HPPrintHelper", "HP Print Helper", "Stopped", Manual)
        },
        Svc {
            binary: r#""C:\Program Files\CrowdStrike\CSFalconService.exe""#,
            third: true,
            shared: false,
            memory: 96 * MB,
            ..svc("CSFalconService", "CrowdStrike Falcon Sensor Service", "Running", Automatic)
        },
        Svc {
            binary: r#""C:\Program Files\Contoso\Agent\agentsvc.exe""#,
            third: true,
            shared: false,
            memory: 140 * MB,
            description: "Contoso endpoint compliance and inventory agent.",
            ..svc("CorporateAgentSvc", "Contoso Endpoint Agent", "Running", Automatic)
        },
    ]
}

struct ServicesMock {
    list: Vec<Svc>,
    elevated: bool,
    backups: Vec<Backup>,
}

thread_local! {
    static SERVICES: RefCell<Option<ServicesMock>> = const { RefCell::new(None) };
}

fn with_services<R>(f: impl FnOnce(&mut ServicesMock) -> R) -> R {
    SERVICES.with(|s| {
        let mut s = s.borrow_mut();
        let m = s.get_or_insert_with(|| ServicesMock {
            list: initial_services(),
            elevated: false,
            backups: vec![
                Backup {
                    id: "TeamViewer-1762300000000".into(),
                    name: "TeamViewer".into(),
                    display_name: "TeamViewer".into(),
                    image_path: r#""C:\Program Files\TeamViewer\TeamViewer_Service.exe""#.into(),
                    binary: Some(r"C:\Program Files\TeamViewer\TeamViewer_Service.exe".into()),
                    start: 2,
                    account: "LocalSystem".into(),
                    description: "TeamViewer Remote Software".into(),
                    deleted_ms: now_ms() - 3 * 86_400_000,
                    pending_reboot: false,
                    binary_exists: true,
                    reg_file: String::new(),
                },
                Backup {
                    id: "AdobeARMservice-1762100000000".into(),
                    name: "AdobeARMservice".into(),
                    display_name: "Adobe Acrobat Update Service".into(),
                    image_path: r#""C:\Program Files (x86)\Common Files\Adobe\ARM\1.0\armsvc.exe""#
                        .into(),
                    binary: Some(
                        r"C:\Program Files (x86)\Common Files\Adobe\ARM\1.0\armsvc.exe".into(),
                    ),
                    start: 2,
                    account: "LocalSystem".into(),
                    description: String::new(),
                    deleted_ms: now_ms() - 9 * 86_400_000,
                    pending_reboot: false,
                    binary_exists: false,
                    reg_file: String::new(),
                },
            ],
        });
        f(m)
    })
}

pub fn services() -> (Vec<ServiceRow>, bool) {
    with_services(|m| {
        let rows = m
            .list
            .iter()
            .map(|s| ServiceRow {
                info: ServiceInfo {
                    name: s.name.into(),
                    display_name: s.display.into(),
                    description: s.description.into(),
                    state: s.state.into(),
                    start_type: s.start,
                    account: s.account.into(),
                    binary_path: s.binary.into(),
                    pid: if s.state == "Running" {
                        1000 + s.name.len() as u32 * 37
                    } else {
                        0
                    },
                    can_stop: s.can_stop.unwrap_or(s.state == "Running"),
                    can_pause: false,
                    shared_process: s.shared,
                    third_party: s.third,
                    advice: services::advice(s.name),
                    orphan: s.orphan,
                },
                memory: s.memory,
                cpu: 0.0,
            })
            .collect();
        (rows, m.elevated)
    })
}

pub fn elevate() {
    with_services(|m| m.elevated = true);
}

pub fn control(name: &str, action: ServiceAction) -> String {
    with_services(|m| {
        if let Some(s) = m.list.iter_mut().find(|s| s.name == name) {
            s.state = match action {
                ServiceAction::Stop => "Stopped",
                ServiceAction::Pause => "Paused",
                _ => "Running",
            };
        }
    });
    match action {
        ServiceAction::Stop => tr!("Stopped.", "Arrêté.").into(),
        _ => tr!("Started.", "Démarré.").into(),
    }
}

pub fn set_start(name: &str, start: StartType) -> String {
    with_services(|m| {
        if let Some(s) = m.list.iter_mut().find(|s| s.name == name) {
            s.start = start;
        }
    });
    tr!(
        format!("Start type set to {}.", crate::services::start_label(start)),
        format!(
            "Type de démarrage réglé sur {}.",
            crate::services::start_label(start)
        )
    )
}

/// What vigil-core would decide for the simulated services.
pub fn assess(name: &str) -> Option<Assessment> {
    with_services(|m| {
        let s = m.list.iter().find(|s| s.name == name)?;
        let binary = s
            .binary
            .strip_prefix('"')
            .and_then(|b| b.split('"').next())
            .unwrap_or_else(|| s.binary.split(" -").next().unwrap_or(s.binary))
            .to_owned();
        let mut a = Assessment {
            name: s.name.into(),
            display_name: s.display.into(),
            plan: Plan::Delete,
            orphan: s.orphan,
            refusal: None,
            typed_confirmation: !s.orphan,
            binary: Some(binary),
            binary_exists: !s.orphan,
            sign_state: if s.orphan {
                SignState::Unknown
            } else {
                SignState::Signed
            },
            signer: None,
            program: None,
            publisher: None,
            dependents: Vec::new(),
            running: s.state == "Running",
            account: s.account.into(),
            description: s.description.into(),
            elevated: m.elevated,
        };
        let refuse = |a: &mut Assessment, why: &str| {
            a.plan = Plan::Refused;
            a.refusal = Some(why.into());
            a.typed_confirmation = false;
        };
        let essential =
            services::advice(s.name).is_some_and(|a| a.risk == services::Risk::Essential);
        if essential {
            refuse(
                &mut a,
                tr!(
                    "This service is essential to Windows: Vigil will never remove it.",
                    "Ce service est essentiel à Windows\u{202f}: Vigil ne le supprimera jamais."
                ),
            );
        } else if !s.third {
            refuse(&mut a, tr!(
                "It is part of Windows itself (its program lives in the Windows folder or is signed by Microsoft Windows). Disable it instead if you don't need it.",
                "Il fait partie de Windows (son programme est dans le dossier Windows ou signé par Microsoft Windows). Désactivez-le plutôt si vous n'en avez pas besoin."
            ));
            a.signer = Some("Microsoft Windows".into());
        } else if s.name == "CSFalconService" || s.name == "CorporateAgentSvc" {
            refuse(&mut a, tr!(
                "It belongs to a security or management agent: it protects your PC or is managed by your IT department. Ask them if it bothers you.",
                "Il appartient à un agent de sécurité ou de gestion\u{202f}: il protège votre PC ou est géré par votre service informatique. Demandez-leur s'il vous gêne."
            ));
            a.signer = Some(
                if s.name == "CSFalconService" {
                    "CrowdStrike, Inc."
                } else {
                    "Contoso Ltd."
                }
                .into(),
            );
        } else if let Some((program, publisher)) = match s.name {
            "com.docker.service" => Some(("Docker Desktop", "Docker Inc.")),
            "MSSQLSERVER" => Some(("Microsoft SQL Server 2022", "Microsoft Corporation")),
            _ => None,
        } {
            a.plan = Plan::Uninstall;
            a.typed_confirmation = false;
            a.program = Some(program.into());
            a.publisher = Some(publisher.into());
            a.signer = Some(publisher.into());
        } else if s.name == "gupdate" {
            a.signer = Some("Google LLC".into());
            a.publisher = Some("Google LLC".into());
        }
        Some(a)
    })
}

pub fn delete(name: &str) -> String {
    with_services(|m| {
        if let Some(i) = m.list.iter().position(|s| s.name == name) {
            let s = m.list.remove(i);
            m.backups.insert(
                0,
                Backup {
                    id: format!("{}-{}", s.name, now_ms()),
                    name: s.name.into(),
                    display_name: s.display.into(),
                    image_path: s.binary.into(),
                    binary: Some(s.binary.into()),
                    start: 2,
                    account: s.account.into(),
                    description: s.description.into(),
                    deleted_ms: now_ms(),
                    pending_reboot: false,
                    binary_exists: !s.orphan,
                    reg_file: String::new(),
                },
            );
        }
    });
    tr!("Service deleted.", "Service supprimé.").into()
}

pub fn backups() -> Vec<Backup> {
    with_services(|m| m.backups.clone())
}

pub fn forget(id: &str) {
    with_services(|m| m.backups.retain(|b| b.id != id));
}

// ---------- updates ----------

use vigil_app::software::{
    BackgroundCheck, DirStats, InstallerFile, Scan, SoftwareSettings, SoftwareView,
};
use vigil_core::software::policy::Policy;
use vigil_core::software::{DetailField, Package, ScannedApp, SourceInfo};

fn pkg(
    name: &str,
    id: &str,
    installed: &str,
    available: Option<&str>,
    publisher: &str,
    also_in: &[&str],
) -> ScannedApp {
    ScannedApp {
        package: Package {
            name: name.into(),
            id: id.into(),
            manager: "winget".into(),
            installed_version: Some(installed.into()),
            available_version: available.map(Into::into),
            source: Some("winget".into()),
            publisher: Some(publisher.into()),
            can_upgrade: true,
        },
        has_update: available.is_some(),
        also_in: also_in.iter().map(|s| (*s).to_owned()).collect(),
    }
}

struct SoftwareMock {
    apps: Vec<ScannedApp>,
    settings: SoftwareSettings,
    refreshed_ms: u64,
}

thread_local! {
    static SOFTWARE: RefCell<Option<SoftwareMock>> = const { RefCell::new(None) };
}

fn with_software<R>(f: impl FnOnce(&mut SoftwareMock) -> R) -> R {
    SOFTWARE.with(|s| {
        let mut s = s.borrow_mut();
        let m = s.get_or_insert_with(|| {
            let mut settings = SoftwareSettings::default();
            settings.policies.insert(
                "winget:Mozilla.Firefox".into(),
                Policy::Major {
                    major: "128".into(),
                },
            );
            settings
                .policies
                .insert("winget:Docker.DockerDesktop".into(), Policy::Ignore);
            settings.background = BackgroundCheck::default();
            SoftwareMock {
                apps: vec![
                    pkg(
                        "7-Zip 24.08 (x64)",
                        "7zip.7zip",
                        "24.08",
                        Some("24.09"),
                        "Igor Pavlov",
                        &["choco"],
                    ),
                    pkg(
                        "Docker Desktop",
                        "Docker.DockerDesktop",
                        "4.36.0",
                        Some("4.37.1"),
                        "Docker Inc.",
                        &[],
                    ),
                    pkg(
                        "Git",
                        "Git.Git",
                        "2.47.0",
                        Some("2.47.1"),
                        "The Git Development Community",
                        &[],
                    ),
                    pkg(
                        "Google Chrome",
                        "Google.Chrome",
                        "131.0.6778.86",
                        None,
                        "Google LLC",
                        &[],
                    ),
                    pkg(
                        "Microsoft Teams",
                        "Microsoft.Teams",
                        "24295.605.3225.8804",
                        None,
                        "Microsoft Corporation",
                        &[],
                    ),
                    pkg(
                        "Microsoft Visual Studio Code",
                        "Microsoft.VisualStudioCode",
                        "1.95.3",
                        Some("1.96.0"),
                        "Microsoft Corporation",
                        &[],
                    ),
                    pkg(
                        "Mozilla Firefox (x64 en-US)",
                        "Mozilla.Firefox",
                        "128.5.1",
                        Some("133.0"),
                        "Mozilla",
                        &[],
                    ),
                    pkg(
                        "Node.js",
                        "OpenJS.NodeJS.LTS",
                        "22.11.0",
                        Some("22.12.0"),
                        "OpenJS Foundation",
                        &[],
                    ),
                    pkg(
                        "Notepad++ (64-bit x64)",
                        "Notepad++.Notepad++",
                        "8.7.1",
                        Some("8.7.4"),
                        "Notepad++ Team",
                        &[],
                    ),
                    pkg(
                        "PowerToys (Preview) x64",
                        "Microsoft.PowerToys",
                        "0.86.0",
                        None,
                        "Microsoft Corporation",
                        &[],
                    ),
                    pkg(
                        "Slack",
                        "SlackTechnologies.Slack",
                        "4.41.97",
                        None,
                        "Slack Technologies Inc.",
                        &[],
                    ),
                    pkg(
                        "Spotify",
                        "Spotify.Spotify",
                        "1.2.50",
                        None,
                        "Spotify AB",
                        &[],
                    ),
                    pkg(
                        "VLC media player",
                        "VideoLAN.VLC",
                        "3.0.20",
                        Some("3.0.21"),
                        "VideoLAN",
                        &[],
                    ),
                    pkg(
                        "Zoom Workplace",
                        "Zoom.Zoom",
                        "6.2.11",
                        None,
                        "Zoom Communications, Inc.",
                        &[],
                    ),
                ],
                settings,
                refreshed_ms: now_ms() - 42 * 60_000,
            }
        });
        f(m)
    })
}

pub fn software_view() -> SoftwareView {
    with_software(|m| SoftwareView {
        scan: Some(Scan {
            apps: m.apps.clone(),
            errors: Vec::new(),
            refreshed_ms: m.refreshed_ms,
        }),
        settings: m.settings.clone(),
        sources: vec![
            SourceInfo {
                id: "winget",
                available: true,
            },
            SourceInfo {
                id: "choco",
                available: false,
            },
        ],
        scanning: false,
        download_dir: r"C:\Users\alex\Downloads\Vigil".into(),
    })
}

pub fn software_rescan() -> Scan {
    with_software(|m| {
        m.refreshed_ms = now_ms();
        Scan {
            apps: m.apps.clone(),
            errors: Vec::new(),
            refreshed_ms: m.refreshed_ms,
        }
    })
}

pub fn set_policy(key: &str, policy: Option<Policy>) {
    with_software(|m| match policy {
        Some(Policy::Latest) | None => {
            m.settings.policies.remove(key);
        }
        Some(p) => {
            m.settings.policies.insert(key.into(), p);
        }
    });
}

pub fn set_settings(f: impl FnOnce(&mut SoftwareSettings)) {
    with_software(|m| f(&mut m.settings));
}

/// The update went through: the app is now on `version` (or the latest).
pub fn updated(key: &str, version: Option<&str>) {
    with_software(|m| {
        if let Some(a) = m.apps.iter_mut().find(|a| a.package.key() == key) {
            a.package.installed_version = version
                .map(Into::into)
                .or_else(|| a.package.available_version.clone());
            if version.is_none() {
                a.package.available_version = None;
                a.has_update = false;
            }
        }
    });
}

pub fn upgrade_lines() -> Vec<&'static str> {
    if vigil_core::i18n::is_fr() {
        vec![
            "Paquet trouvé",
            "Téléchargement 12\u{202f}%",
            "Téléchargement 64\u{202f}%",
            "Téléchargement 100\u{202f}%",
            "Lancement de l'installation du paquet…",
            "Installation réussie",
        ]
    } else {
        vec![
            "Found package",
            "Downloading 12 %",
            "Downloading 64 %",
            "Downloading 100 %",
            "Starting package install…",
            "Successfully installed",
        ]
    }
}

pub fn details(app: &ScannedApp) -> Vec<DetailField> {
    let name = &app.package.name;
    vec![
        DetailField {
            label: tr!("Publisher", "Éditeur").into(),
            value: app.package.publisher.clone().unwrap_or_default(),
        },
        DetailField {
            label: "Description".into(),
            value: tr!(
                format!("{name} — a popular application."),
                format!("{name} : une application populaire.")
            ),
        },
        DetailField {
            label: tr!("Homepage", "Site web").into(),
            value: "https://example.com".into(),
        },
        DetailField {
            label: tr!("License", "Licence").into(),
            value: tr!("Proprietary", "Propriétaire").into(),
        },
    ]
}

pub fn versions(app: &ScannedApp) -> Vec<String> {
    if app.package.id == "Mozilla.Firefox" {
        return ["133.0", "132.0.2", "128.6.0", "128.5.2", "128.5.1"]
            .map(String::from)
            .to_vec();
    }
    match &app.package.available_version {
        Some(v) => vec![
            v.clone(),
            app.package.installed_version.clone().unwrap_or_default(),
        ],
        None => Vec::new(),
    }
}

pub fn installers() -> Vec<InstallerFile> {
    vec![
        InstallerFile {
            id: Some("Docker.DockerDesktop".into()),
            name: "Docker Desktop_4.37.1_Machine_X64_exe.exe".into(),
            path: r"C:\Users\alex\Downloads\Vigil\Docker.DockerDesktop\Docker Desktop_4.37.1_Machine_X64_exe.exe".into(),
            bytes: 498 * MB,
            modified_ms: now_ms() - 3 * 3_600_000,
        },
        InstallerFile {
            id: Some("Notepad++.Notepad++".into()),
            name: "Notepad++_8.7.4_Machine_X64_nullsoft.exe".into(),
            path: r"C:\Users\alex\Downloads\Vigil\Notepad++.Notepad++\Notepad++_8.7.4_Machine_X64_nullsoft.exe".into(),
            bytes: 5 * MB,
            modified_ms: now_ms() - 26 * 3_600_000,
        },
    ]
}

pub fn download_stats() -> DirStats {
    DirStats {
        path: r"C:\Users\alex\Downloads\Vigil".into(),
        exists: true,
        files: 6,
        bytes: 412 * MB,
    }
}

// ---------- storage ----------

use vigil_core::cleanup::{CleanupEstimate, CleanupResult};
use vigil_core::disk::{DirView, FileEntry, ScanSummary, VolumeInfo};

struct MockDir {
    name: &'static str,
    own: f64,
    kids: Vec<MockDir>,
}

fn d(name: &'static str, own_gb: f64, kids: Vec<MockDir>) -> MockDir {
    MockDir {
        name,
        own: own_gb,
        kids,
    }
}

fn l(name: &'static str, own_gb: f64) -> MockDir {
    d(name, own_gb, Vec::new())
}

fn mock_dirs() -> MockDir {
    d(
        "C:\\",
        9.1,
        vec![
            d(
                "Users",
                0.0,
                vec![
                    d(
                        "alex",
                        0.4,
                        vec![
                            d(
                                "AppData",
                                0.0,
                                vec![
                                    d(
                                        "Local",
                                        0.0,
                                        vec![
                                            d("Temp", 3.4, vec![l("Temporary ASP.NET Files", 0.9)]),
                                            d(
                                                "Microsoft",
                                                0.3,
                                                vec![
                                                    l("Teams", 1.6),
                                                    l("Edge", 1.1),
                                                    l("Outlook", 4.2),
                                                ],
                                            ),
                                            d("Google", 0.0, vec![l("Chrome", 2.8)]),
                                            d("Docker", 0.0, vec![l("wsl", 21.5)]),
                                            l("npm-cache", 3.1),
                                        ],
                                    ),
                                    d("Roaming", 1.2, vec![l("Code", 0.8)]),
                                ],
                            ),
                            d(
                                "source",
                                0.0,
                                vec![d(
                                    "repos",
                                    0.0,
                                    vec![
                                        l("ClientPortal", 6.2),
                                        l("Billing.Api", 2.4),
                                        l("vigil", 1.9),
                                    ],
                                )],
                            ),
                            d(".nuget", 0.0, vec![l("packages", 5.7)]),
                            l("Downloads", 7.8),
                            l("OneDrive - Contoso", 3.3),
                            l("Documents", 2.1),
                        ],
                    ),
                    l("Public", 0.1),
                ],
            ),
            d(
                "Windows",
                4.5,
                vec![
                    l("WinSxS", 9.8),
                    l("System32", 6.1),
                    l("Installer", 4.4),
                    l("SoftwareDistribution", 2.7),
                    l("Temp", 0.6),
                    l("Microsoft.NET", 0.9),
                ],
            ),
            d(
                "Program Files",
                0.0,
                vec![
                    l("Microsoft Visual Studio", 14.2),
                    l("Docker", 3.2),
                    l("Microsoft Office", 3.9),
                    l("dotnet", 2.6),
                ],
            ),
            d(
                "Program Files (x86)",
                0.0,
                vec![l("Microsoft SQL Server", 2.2), l("Common Files", 1.1)],
            ),
            d(
                "ProgramData",
                0.0,
                vec![l("Package Cache", 6.4), l("Microsoft", 1.9)],
            ),
            l("$Recycle.Bin", 1.7),
        ],
    )
}

/// The simulated drive as the engine's arena: views, children, parents.
pub struct MockTree {
    pub nodes: Vec<(DirView, Vec<u32>, Option<u32>)>,
}

impl MockTree {
    pub fn children(&self, id: u32) -> Vec<DirView> {
        self.nodes
            .get(id as usize)
            .map(|n| {
                n.1.iter()
                    .map(|c| self.nodes[*c as usize].0.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn ancestors(&self, id: u32) -> Vec<DirView> {
        let mut chain = Vec::new();
        let mut cur = Some(id);
        while let Some(i) = cur {
            let Some(n) = self.nodes.get(i as usize) else {
                break;
            };
            chain.insert(0, n.0.clone());
            cur = n.2;
        }
        chain
    }

    pub fn root(&self) -> DirView {
        self.nodes[0].0.clone()
    }
}

pub fn mock_tree() -> MockTree {
    fn add(
        t: &mut Vec<(DirView, Vec<u32>, Option<u32>)>,
        dir: &MockDir,
        parent: Option<u32>,
        parent_path: &str,
    ) -> u32 {
        let id = t.len() as u32;
        let path = match parent {
            None => dir.name.to_owned(),
            Some(_) if parent_path.ends_with('\\') => format!("{parent_path}{}", dir.name),
            Some(_) => format!("{parent_path}\\{}", dir.name),
        };
        let own = (dir.own * GB as f64) as u64;
        let own_files = (own as f64 / (450.0 * 1024.0)).round() as u64 + 3;
        t.push((
            DirView {
                id,
                name: dir.name.into(),
                path: path.clone(),
                size: 0,
                files: 0,
                dirs: 0,
                own_size: own,
                own_files,
                has_children: !dir.kids.is_empty(),
                incomplete: dir.name == "Windows",
            },
            Vec::new(),
            parent,
        ));
        let mut kids: Vec<u32> = dir
            .kids
            .iter()
            .map(|k| add(t, k, Some(id), &path))
            .collect();
        kids.sort_by_key(|k| std::cmp::Reverse(t[*k as usize].0.size));
        let size = own + kids.iter().map(|k| t[*k as usize].0.size).sum::<u64>();
        let files = own_files + kids.iter().map(|k| t[*k as usize].0.files).sum::<u64>();
        let dirs = kids.len() as u64
            + kids.iter().map(|k| t[*k as usize].0.dirs).sum::<u64>()
            + (own as f64 / (40.0 * MB as f64)).round() as u64;
        let n = &mut t[id as usize];
        n.0.size = size;
        n.0.files = files;
        n.0.dirs = dirs;
        n.1 = kids;
        id
    }
    let mut nodes = Vec::new();
    add(&mut nodes, &mock_dirs(), None, "");
    MockTree { nodes }
}

pub fn scan_summary(tree: &MockTree, cancelled: bool) -> ScanSummary {
    ScanSummary {
        root: tree.root(),
        inaccessible: if cancelled { 0 } else { 12 },
        duration_ms: if cancelled { 1000 } else { 41_300 },
        cancelled,
    }
}

pub fn volumes() -> Vec<VolumeInfo> {
    let gb = |v: f64| (v * GB as f64) as u64;
    let free = |a: u64| crate::fmt::bytes(a);
    let mut list = vec![
        VolumeInfo {
            name: "Windows".into(),
            mount_point: "C:\\".into(),
            file_system: "NTFS".into(),
            kind: "SSD".into(),
            removable: false,
            total: gb(238.0),
            available: gb(21.4),
            verdict: tr!(
                format!("Almost full: {} free. Keep at least 10–15% free so Windows can update and stay fast.", free(gb(21.4))),
                format!("Presque plein\u{202f}: {} libres. Gardez au moins 10 à 15\u{202f}% d'espace libre pour que Windows puisse se mettre à jour et rester rapide.", free(gb(21.4)))
            ),
        },
        VolumeInfo {
            name: "Data".into(),
            mount_point: "D:\\".into(),
            file_system: "NTFS".into(),
            kind: "SSD".into(),
            removable: false,
            total: gb(476.0),
            available: gb(301.0),
            verdict: tr!(
                format!("Plenty of room: {} free.", free(gb(301.0))),
                format!("Largement assez de place\u{202f}: {} libres.", free(gb(301.0)))
            ),
        },
    ];
    // Screenshots of a PC with many drives: `VIGIL_DRIVES=6`.
    let extra = std::env::var("VIGIL_DRIVES")
        .ok()
        .and_then(|n| n.parse::<usize>().ok())
        .unwrap_or(0)
        .saturating_sub(list.len());
    for (i, letter) in ('E'..='Z').take(extra).enumerate() {
        let total = gb(128.0 * (i + 1) as f64);
        let available = total / 3;
        list.push(VolumeInfo {
            name: tr!("Backup", "Sauvegarde").into(),
            mount_point: format!("{letter}:\\"),
            file_system: "exFAT".into(),
            kind: tr!("Drive", "Lecteur").into(),
            removable: true,
            total,
            available,
            verdict: tr!(
                format!("Plenty of room: {} free.", free(available)),
                format!("Largement assez de place\u{202f}: {} libres.", free(available))
            ),
        });
    }
    list
}

pub fn largest_files() -> Vec<FileEntry> {
    let gb = |v: f64| (v * GB as f64) as u64;
    let list = vec![
        FileEntry {
            size: gb(21.5),
            path: r"C:\Users\alex\AppData\Local\Docker\wsl\disk\docker_data.vhdx".into(),
        },
        FileEntry {
            size: gb(6.4),
            path: r"C:\hiberfil.sys".into(),
        },
        FileEntry {
            size: gb(2.7),
            path: r"C:\Users\alex\AppData\Local\Microsoft\Outlook\alex@contoso.com.ost".into(),
        },
        FileEntry {
            size: gb(2.1),
            path: r"C:\Users\alex\Downloads\SQLServer2022-x64-ENU-Dev.iso".into(),
        },
        FileEntry {
            size: gb(1.4),
            path: r"C:\Users\alex\Downloads\VisualStudioSetup-backup.zip".into(),
        },
        FileEntry {
            size: gb(0.9),
            path: r"C:\Users\alex\source\repos\ClientPortal\db\backup.bak".into(),
        },
    ];
    // Then smaller ones, as a real drive has (the list shows 25).
    let more = [
        r"C:\Users\alex\Downloads\VisualStudioSetup.exe",
        r"C:\Users\alex\AppData\Local\Temp\wsl-crashes\crash-1797191069.dmp",
        r"C:\Program Files\Docker\Docker\resources\docker-desktop.iso",
        r"C:\Program Files\WSL\system.vhd",
        r"C:\Users\alex\Videos\demo-sprint-42.mp4",
        r"C:\Users\alex\AppData\Local\JetBrains\Toolbox\cache\download\rider.exe",
        r"C:\Users\alex\OneDrive\Archives\photos-2025.zip",
        r"C:\Windows\Installer\9f2a1.msp",
        r"C:\Users\alex\AppData\Local\Microsoft\Teams\cache.db",
        r"C:\Users\alex\Downloads\ubuntu-24.04-desktop-amd64.iso",
        r"C:\Users\alex\source\repos\ClientPortal\node_modules.zip",
        r"C:\ProgramData\Package Cache\dotnet-sdk-9.0.100.exe",
        r"C:\Users\alex\AppData\Roaming\Slack\IndexedDB\data.ldb",
        r"C:\Users\alex\Documents\Exports\export-2026-11.csv",
        r"C:\Windows\SoftwareDistribution\Download\windows11.0-kb5046617.msu",
        r"C:\Users\alex\AppData\Local\Google\Chrome\User Data\Default\History",
        r"C:\Users\alex\Pictures\scans\contrat-signe.pdf",
        r"C:\Users\alex\AppData\Local\NuGet\v3-cache\packages.bin",
        r"C:\Users\alex\Music\podcast-episode-12.mp3",
    ];
    let mut list = list;
    for (i, path) in more.iter().enumerate() {
        list.push(FileEntry {
            size: gb(0.8 - i as f64 * 0.03),
            path: (*path).into(),
        });
    }
    list
}

/// A clean-up target as shown (the engine's type keeps its rules private).
pub struct Target {
    pub id: String,
    pub name: String,
    pub description: String,
    pub note: Option<String>,
    pub paths: Vec<String>,
}

pub fn cleanup_targets() -> Vec<Target> {
    let t = |id: &str, name: &str, description: &str, note: &str, paths: &[&str]| Target {
        id: id.into(),
        name: name.into(),
        description: description.into(),
        note: Some(note.into()),
        paths: paths.iter().map(|p| (*p).to_owned()).collect(),
    };
    vec![
        t(
            "user-temp",
            tr!("Your temporary files", "Vos fichiers temporaires"),
            tr!(
                "Leftovers from installers, updates and apps in your personal Temp folder. Apps are supposed to delete them, but often forget.",
                "Restes de programmes d'installation, de mises à jour et d'applications, dans votre dossier Temp personnel. Les applications sont censées les supprimer, mais oublient souvent."
            ),
            tr!(
                "Files changed in the last 24 hours are kept, in case an app is still using them.",
                "Les fichiers modifiés depuis moins de 24 heures sont conservés, au cas où une application les utiliserait encore."
            ),
            &[r"C:\Users\alex\AppData\Local\Temp"],
        ),
        t(
            "windows-temp",
            tr!("Windows temporary files", "Fichiers temporaires de Windows"),
            tr!(
                "Temporary files created by Windows itself and by services.",
                "Fichiers temporaires créés par Windows lui-même et par les services."
            ),
            tr!(
                "Most need administrator rights; run Vigil as administrator to include them.",
                "La plupart nécessitent les droits d'administrateur\u{202f}; lancez Vigil en tant qu'administrateur pour les inclure."
            ),
            &[r"C:\Windows\Temp"],
        ),
        t(
            "aspnet-temp",
            tr!("ASP.NET temporary files", "Fichiers ASP.NET temporaires"),
            tr!(
                "Compiled copies of ASP.NET websites. They are rebuilt automatically the next time the site starts, which takes a few extra seconds.",
                "Copies compilées de sites web ASP.NET. Elles sont recréées automatiquement au prochain démarrage du site, ce qui prend quelques secondes de plus."
            ),
            tr!(
                "Files used by a running site (IIS, IIS Express, Visual Studio debugging) are locked and skipped. Stop them first to free more.",
                "Les fichiers utilisés par un site en cours d'exécution (IIS, IIS Express, débogage Visual Studio) sont verrouillés et ignorés. Arrêtez-les d'abord pour libérer davantage."
            ),
            &[
                r"C:\Users\alex\AppData\Local\Temp\Temporary ASP.NET Files",
                r"C:\Windows\Microsoft.NET\Framework64\v4.0.30319\Temporary ASP.NET Files",
            ],
        ),
    ]
}

pub fn cleanup_estimate(id: &str) -> CleanupEstimate {
    let (files, bytes, recent_files, recent_bytes) = match id {
        "user-temp" => (11_482, 29 * GB / 10, 214, 480 * MB),
        "windows-temp" => (1_904, 610 * MB, 12, 3 * MB),
        "aspnet-temp" => (6_311, 12 * GB / 10, 0, 0),
        _ => (0, 0, 0, 0),
    };
    CleanupEstimate {
        id: id.into(),
        files,
        bytes,
        recent_files,
        recent_bytes,
    }
}

pub fn cleanup_result(id: &str) -> CleanupResult {
    let e = cleanup_estimate(id);
    CleanupResult {
        id: id.into(),
        deleted_files: e.files * 9 / 10,
        freed_bytes: e.bytes * 88 / 100,
        removed_dirs: 35,
        in_use: 15,
        denied: if id == "windows-temp" { 200 } else { 0 },
        failed: 0,
    }
}

// ---------- system info ----------

use vigil_core::health::{Area, Check, HealthReport, Status};
use vigil_core::inventory::{Field, Group, Inventory, Section, Table, Tone};

fn t(en: &str, fr: &str) -> String {
    if vigil_core::i18n::is_fr() { fr } else { en }.to_owned()
}

pub fn health() -> HealthReport {
    let mk = |id: &str,
              area: Area,
              status: Status,
              texts: [(&str, &str); 4],
              group: &str,
              gauge: Option<f64>,
              anticipate: bool| Check {
        id: id.into(),
        area,
        status,
        title: t(texts[0].0, texts[0].1),
        figure: Some(t(texts[1].0, texts[1].1)),
        gauge,
        summary: t(texts[2].0, texts[2].1),
        advice: (status != Status::Good && !texts[3].0.is_empty())
            .then(|| t(texts[3].0, texts[3].1)),
        anticipate,
        group: Some(group.into()),
    };
    use Area::*;
    use Status::*;
    HealthReport {
        verdict: Watch,
        headline: t("4 points to keep an eye on", "4 points à surveiller"),
        checked_at_ms: now_ms() - 4 * 60_000,
        needs_admin: Vec::new(),
        checks: vec![
            mk("space:C:", Space, Watch, [("Space on C:", "Espace sur C:"), ("96 GB free", "96 Go libres"), ("At the pace of recent days, the disk will be full in about 7 weeks.", "Au rythme des derniers jours, le disque sera plein dans 7 semaines environ."), ("Look at what has grown recently in Storage.", "Regardez ce qui a grossi récemment dans Stockage.")], "disks", Some(80.0), true),
            mk("battery", Battery, Watch, [("Battery", "Batterie"), ("74% · 412 cycles", "74\u{202f}% · 412 cycles"), ("It holds 74% of its original charge: worn, but usable.", "Elle garde 74\u{202f}% de sa charge d'origine\u{202f}: usée, mais utilisable."), ("Below 60%, ask for a replacement. Avoiding staying at 100% all day slows the wear.", "En dessous de 60\u{202f}%, demandez un remplacement. Éviter de rester à 100\u{202f}% toute la journée ralentit l'usure.")], "battery", Some(74.0), true),
            mk("restart", Restart, Watch, [("Restart", "Redémarrage"), ("12 days ago", "il y a 12 jours"), ("Updates are waiting for a restart to finish installing.", "Des mises à jour attendent un redémarrage pour finir de s'installer."), ("Restart when convenient (Start → Power → Restart).", "Redémarrez quand cela vous arrange (Démarrer → Marche/Arrêt → Redémarrer).")], "os", None, false),
            mk("stability", Stability, Watch, [("Stability", "Stabilité"), ("1 incident", "1 incident"), ("1 blue screen in 30 days. 11 app crashes this week, mostly ms-teams.exe (7 times).", "1 écran bleu en 30 jours. 11 plantages d'applications cette semaine, surtout ms-teams.exe (7 fois)."), ("Holding the power button counts as an unexpected shutdown. Otherwise, keep Windows and drivers up to date.", "Un appui long sur le bouton d'alimentation compte comme un arrêt inattendu. Sinon, gardez Windows et les pilotes à jour.")], "os", None, false),
            mk("disk:0", Disk, Good, [("SAMSUNG MZVL2512HCJQ", "SAMSUNG MZVL2512HCJQ"), ("6% worn", "usé à 6\u{202f}%"), ("In good health; 6% of its endurance used.", "En bonne santé\u{202f}; 6\u{202f}% de son endurance consommée."), ("", "")], "disks", Some(6.0), false),
            mk("memory", Memory, Good, [("Memory", "Mémoire"), ("16 GB", "16 Go"), ("16 GB: comfortable for professional work.", "16 Go\u{202f}: confortable pour un usage professionnel."), ("", "")], "memory", Some(71.0), false),
            mk("windows", Windows, Good, [("Windows support", "Support de Windows"), ("October 2027", "octobre 2027"), ("Windows 11 24H2 receives security updates until October 2027.", "Windows 11 24H2 reçoit les mises à jour de sécurité jusqu'en octobre 2027."), ("", "")], "os", None, false),
            mk("updates", Updates, Good, [("Windows updates", "Mises à jour Windows"), ("5 days ago", "il y a 5 jours"), ("Windows installed updates recently.", "Windows a installé des mises à jour récemment."), ("", "")], "os", None, false),
            mk("antivirus", Security, Good, [("Antivirus", "Antivirus"), ("Defender", "Defender"), ("Microsoft Defender protects this computer in real time.", "Microsoft Defender protège cet ordinateur en temps réel."), ("", "")], "security", None, false),
            mk("firewall", Security, Good, [("Firewall", "Pare-feu"), ("On", "Actif"), ("The firewall is on for every network type.", "Le pare-feu est actif pour tous les types de réseau."), ("", "")], "security", None, false),
            mk("bitlocker", Security, Good, [("Disk encryption", "Chiffrement du disque"), ("BitLocker", "BitLocker"), ("The system drive is encrypted with BitLocker: a lost PC doesn't expose your files.", "Le disque système est chiffré par BitLocker\u{202f}: un PC perdu n'expose pas vos fichiers."), ("", "")], "security", None, false),
        ],
    }
}

pub fn inventory() -> Inventory {
    let b = |v: f64| crate::fmt::bytes((v * GB as f64) as u64);
    let mb = |v: f64| crate::fmt::bytes((v * MB as f64) as u64);
    let f = |en: &str, fr: &str, value: &str| Field {
        label: t(en, fr),
        value: value.into(),
        private: false,
    };
    let fp = |en: &str, fr: &str, value: &str| Field {
        label: t(en, fr),
        value: value.into(),
        private: true,
    };
    let fv = |en: &str, fr: &str, ven: &str, vfr: &str| Field {
        label: t(en, fr),
        value: t(ven, vfr),
        private: false,
    };
    let table = |cols: &[(&str, &str)], rows: Vec<Vec<String>>| {
        Some(Table {
            columns: cols.iter().map(|(e, f)| t(e, f)).collect(),
            rows,
        })
    };
    let row = |cells: &[&str]| cells.iter().map(|c| (*c).to_owned()).collect::<Vec<_>>();
    let group = |id: &str,
                 title: (&str, &str),
                 tone: Tone,
                 summary: Option<(&str, &str)>,
                 fields: Vec<Field>,
                 table: Option<Table>| Group {
        id: id.into(),
        title: t(title.0, title.1),
        summary: summary.map(|s| t(s.0, s.1)),
        tone,
        fields,
        table,
    };
    let (enabled, you) = (t("Enabled", "Activé"), t("You", "Vous"));
    Inventory {
        collected_ms: 1840,
        sections: vec![
            Section {
                id: "summary".into(),
                title: t("Summary", "Résumé"),
                groups: vec![group("overview", ("This computer", "Cet ordinateur"), Tone::Neutral,
                    Some(("Firmware dated 2022-03-14: the computer is probably 4 years old, mid-life for a work laptop.", "Micrologiciel daté du 14/03/2022\u{202f}: l'ordinateur a probablement 4 ans, la moitié de sa vie pour un portable professionnel.")),
                    vec![
                        f("Model", "Modèle", "Contoso ProBook 640 G9"),
                        f("Processor", "Processeur", "12th Gen Intel(R) Core(TM) i7-1265U"),
                        f("Memory", "Mémoire", &b(16.0)),
                        f("Graphics", "Carte graphique", "Intel(R) Iris(R) Xe Graphics"),
                        f("Main disk", "Disque principal", &format!("SAMSUNG MZVL2512HCJQ ({}, NVMe)", b(476.9))),
                        f("Windows", "Windows", "Microsoft Windows 11 Enterprise"),
                    ], None)],
            },
            Section {
                id: "hardware".into(),
                title: t("Hardware", "Matériel"),
                groups: vec![
                    group("computer", ("Computer", "Ordinateur"), Tone::Neutral, None, vec![
                        f("Manufacturer", "Fabricant", "Contoso"), f("Model", "Modèle", "ProBook 640 G9"),
                        f("System type", "Type de système", "x64-based PC"), f("Motherboard", "Carte mère", "Contoso 8A6B"),
                        f("BIOS / UEFI", "BIOS / UEFI", "Contoso U78 Ver. 01.14.00"), f("Firmware date", "Date du micrologiciel", "2022-03-14"),
                        fp("Domain", "Domaine", "corp.contoso.com"), fp("Serial number", "Numéro de série", "5CG2131XYZ"),
                    ], None),
                    group("cpu", ("Processor", "Processeur"), Tone::Neutral,
                        Some(("10 cores that can each run two tasks at once (12 threads), so it can juggle many apps in parallel.", "10 cœurs qui peuvent chacun mener deux tâches à la fois (12 threads)\u{202f}: il peut faire tourner beaucoup d'applications en parallèle.")),
                        vec![
                            f("Model", "Modèle", "12th Gen Intel(R) Core(TM) i7-1265U"), f("Cores", "Cœurs", "10"), f("Threads", "Threads", "12"),
                            f("Base speed", "Fréquence de base", &t("1.80 GHz", "1,80\u{202f}GHz")),
                            f("L2 cache", "Cache L2", &mb(6.5)), f("L3 cache", "Cache L3", &mb(12.0)),
                            fv("Virtualization", "Virtualisation", "Enabled (WSL, Docker and Hyper-V can run)", "Activée (WSL, Docker et Hyper-V peuvent fonctionner)"),
                        ], None),
                    group("memory", ("Memory", "Mémoire"), Tone::Good,
                        Some(("16 GB is comfortable for most professional work. All slots are used: upgrading means replacing modules with bigger ones.", "16 Go, c'est confortable pour la plupart des usages professionnels. Tous les emplacements sont occupés\u{202f}: pour en ajouter, il faut remplacer les barrettes par de plus grandes.")),
                        vec![f("Installed", "Installée", &b(16.0)), f("Type", "Type", "DDR4"), fv("Slots", "Emplacements", "2 used of 2", "2 occupés sur 2"), f("Maximum supported", "Maximum pris en charge", &b(64.0))],
                        table(&[("Slot", "Emplacement"), ("Size", "Taille"), ("Type", "Type"), ("Speed", "Vitesse"), ("Manufacturer", "Fabricant"), ("Part number", "Référence")], vec![
                            row(&["DIMM 1", &b(8.0), "DDR4", "3200 MT/s", "Samsung", "M471A1K43EB1-CWE"]),
                            row(&["DIMM 2", &b(8.0), "DDR4", "3200 MT/s", "Samsung", "M471A1K43EB1-CWE"]),
                        ])),
                    group("graphics", ("Graphics", "Carte graphique"), Tone::Warning,
                        Some(("A graphics driver is about 2 years old. Updating it (through your manufacturer or IT) often fixes display glitches and sluggish video calls.", "Un pilote graphique a environ 2 ans. Le mettre à jour (via le fabricant ou votre service informatique) corrige souvent les défauts d'affichage et les appels vidéo saccadés.")),
                        vec![], table(&[("Adapter", "Carte"), ("Memory", "Mémoire"), ("Driver", "Pilote"), ("Driver date", "Date du pilote"), ("Display mode", "Mode d'affichage")], vec![
                            row(&["Intel(R) Iris(R) Xe Graphics", &b(1.0), "31.0.101.4091", "2023-01-20", "1920 × 1080 @ 60 Hz"]),
                        ])),
                    group("disks", ("Storage devices", "Disques"), Tone::Good,
                        Some(("NVMe SSD: the fastest kind of storage in common use. The disk is unlikely to be a bottleneck.", "SSD NVMe\u{202f}: le type de stockage courant le plus rapide. Le disque a peu de chances de ralentir l'ordinateur.")),
                        vec![], table(&[("Disk", "Disque"), ("Size", "Taille"), ("Type", "Type"), ("Connection", "Connexion"), ("Health", "État")], vec![
                            row(&["SAMSUNG MZVL2512HCJQ", &b(476.9), "SSD", "NVMe", &t("Healthy", "Bon")]),
                        ])),
                    group("battery", ("Battery", "Batterie"), Tone::Warning,
                        Some(("The battery holds 74% of its original capacity: noticeably worn, but usable.", "La batterie garde 74\u{202f}% de sa capacité d'origine\u{202f}: nettement usée, mais encore utilisable.")),
                        vec![f("Charge", "Charge", &crate::fmt::pct(86.0, 0)), fv("Power", "Alimentation", "Plugged in", "Sur secteur"),
                            f("Design capacity", "Capacité d'origine", "51000 mWh"), f("Full charge capacity", "Capacité à pleine charge", "37740 mWh"), f("Health", "État", &crate::fmt::pct(74.0, 0))], None),
                    group("adapters", ("Network adapters", "Cartes réseau"), Tone::Neutral, None, vec![],
                        table(&[("Connection", "Connexion"), ("Adapter", "Carte"), ("Status", "État"), ("Link speed", "Débit du lien")], vec![
                            row(&["Wi-Fi", "Intel(R) Wi-Fi 6E AX211 160MHz", &t("Connected", "Connecté"), "1 Gbit/s"]),
                            row(&["Ethernet", "Intel(R) Ethernet Connection I219-LM", &t("Not connected", "Non connecté"), ""]),
                        ])),
                ],
            },
            Section {
                id: "software".into(),
                title: t("Software", "Logiciels"),
                groups: vec![
                    group("os", ("Windows", "Windows"), Tone::Warning,
                        Some(("Not restarted for 12 days. A restart clears leaks and finishes pending updates; \"Shut down\" with Fast Startup does not count as a restart.", "Pas redémarré depuis 12 jours. Un redémarrage libère la mémoire perdue et termine les mises à jour en attente\u{202f}; «\u{a0}Arrêter\u{a0}» avec le démarrage rapide ne compte pas comme un redémarrage.")),
                        vec![f("Edition", "Édition", "Microsoft Windows 11 Enterprise"), f("Version", "Version", "24H2"), f("Build", "Build", "26100.2314"),
                            f("Architecture", "Architecture", "64-bit"), f("Installed on", "Installé le", "2024-10-02"),
                            fv("Running for", "Allumé depuis", "12 days 3 h", "12 jours 3 h"), fp("Computer name", "Nom de l'ordinateur", "WORK-LAPTOP")], None),
                    group("startup", ("Startup programs", "Programmes au démarrage"), Tone::Warning,
                        Some(("16 programs start with Windows — a lot. They slow down start-up and use memory all day. Disable unneeded ones in Task Manager → Startup apps.", "16 programmes démarrent avec Windows\u{202f}: c'est beaucoup. Ils ralentissent le démarrage et occupent de la mémoire toute la journée. Désactivez ceux qui sont inutiles dans le Gestionnaire des tâches → Applications de démarrage.")),
                        vec![], table(&[("Program", "Programme"), ("State", "État"), ("For", "Pour"), ("Command", "Commande")], vec![
                            row(&["Microsoft Teams", &enabled, &you, "\"ms-teams.exe\" msteams:system-initiated"]),
                            row(&["OneDrive", &enabled, &you, r#""C:\Program Files\Microsoft OneDrive\OneDrive.exe" /background"#]),
                            row(&["Docker Desktop", &enabled, &you, r"C:\Program Files\Docker\Docker\Docker Desktop.exe -Autostart"]),
                            row(&["Spotify", &enabled, &you, r#""C:\Users\alex\AppData\Roaming\Spotify\Spotify.exe" --autostart"#]),
                            row(&["SecurityHealth", &enabled, &t("All users", "Tous les utilisateurs"), r"%windir%\system32\SecurityHealthSystray.exe"]),
                            row(&["Zoom", &t("Disabled", "Désactivé"), &you, r#""C:\Users\alex\AppData\Roaming\Zoom\bin\Zoom.exe" --autostart"#]),
                        ])),
                    group("programs", ("Installed programs", "Programmes installés"), Tone::Neutral,
                        Some(("142 programs installed. Programs you never use still take disk space, and some run updaters or services in the background.", "142 programmes installés. Ceux que vous n'utilisez jamais prennent quand même de la place, et certains font tourner des outils de mise à jour ou des services en arrière-plan.")),
                        vec![], table(&[("Program", "Programme"), ("Version", "Version"), ("Publisher", "Éditeur"), ("Installed", "Installée"), ("Size", "Taille")], vec![
                            row(&["7-Zip 24.08 (x64)", "24.08", "Igor Pavlov", "2024-10-03", &mb(5.0)]),
                            row(&["Docker Desktop", "4.36.0", "Docker Inc.", "2024-11-02", ""]),
                            row(&["Git", "2.47.0", "The Git Development Community", "2024-10-10", &mb(339.0)]),
                            row(&["Microsoft SQL Server Management Studio - 20.2", "20.2.30.0", "Microsoft Corporation", "2024-09-12", &b(1.4)]),
                            row(&["Microsoft Visual Studio Code", "1.95.3", "Microsoft Corporation", "2024-11-14", &mb(402.0)]),
                            row(&["Node.js", "22.11.0", "Node.js Foundation", "2024-11-01", &mb(96.0)]),
                            row(&["Visual Studio Professional 2022", "17.12.0", "Microsoft Corporation", "2024-11-13", ""]),
                        ])),
                    group("dotnet", (".NET", ".NET"), Tone::Neutral,
                        Some(("6 .NET SDKs are installed side by side. Old ones can be removed from Installed apps to save several hundred MB each.", "6 SDK .NET sont installés côte à côte. Les anciens peuvent être supprimés depuis Applications installées pour gagner plusieurs centaines de Mo chacun.")),
                        vec![], table(&[("Component", "Composant"), ("Versions", "Versions")], vec![
                            row(&[".NET Framework", "4.8.1"]),
                            row(&["Microsoft.AspNetCore.App", "6.0.33, 8.0.10, 9.0.0"]),
                            row(&["Microsoft.NETCore.App", "6.0.33, 8.0.10, 9.0.0"]),
                            row(&["SDKs", "6.0.425, 7.0.410, 8.0.110, 8.0.403, 9.0.100-rc.2, 9.0.100"]),
                        ])),
                    group("security", ("Security", "Sécurité"), Tone::Good,
                        Some(("Defender is protecting this computer in real time.", "Defender protège cet ordinateur en temps réel.")),
                        vec![fv("Microsoft Defender", "Microsoft Defender", "Active", "Actif"), fv("Real-time protection", "Protection en temps réel", "On", "Activé"),
                            f("Definitions updated", "Définitions mises à jour", "2026-11-09"), fv("Secure Boot", "Démarrage sécurisé", "On", "Activé")], None),
                ],
            },
        ],
    }
}

/// The files directly in a folder of the simulated drive (Storage, "Show
/// files"): plausible names, sizes adding up to the folder's own size.
pub fn folder_files(folder: &DirView) -> crate::storage::FolderFiles {
    const NAMES: [&str; 12] = [
        "setup-backup.zip", "video-2026-11-04.mp4", "export.csv", "report-final.pdf",
        "notes.docx", "photo-0412.jpg", "build.log", "dump.bin", "archive.7z",
        "presentation.pptx", "data.sqlite", "readme.txt",
    ];
    let n = (folder.own_files as usize).max(3);
    // Sizes halving from the biggest: the first file holds about half.
    let shown = n.min(8);
    let mut left = folder.own_size.max(n as u64 * 37_000_000);
    let mut files = Vec::new();
    for i in 0..shown {
        let size = if i + 1 == n { left } else { left / 2 };
        left -= size;
        files.push((NAMES[(i + folder.id as usize) % NAMES.len()].to_string(), size));
    }
    crate::storage::FolderFiles::Ready(files, (n - shown) as u64, left)
}
