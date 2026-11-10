//! Windows services: list, control (start/stop/restart/pause/resume) and
//! start type, with plain-English advice for the common ones.
//!
//! Listing uses WMI; control goes through Windows' own `sc.exe`, so Vigil
//! never reimplements the Service Control Manager. Services Windows cannot
//! live without are refused.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceInfo {
    pub name: String,
    pub display_name: String,
    pub description: String,
    /// "Running", "Stopped", "Paused", "Start Pending", "Stop Pending"…
    pub state: String,
    pub start_type: StartType,
    pub account: String,
    pub binary_path: String,
    pub pid: u32,
    pub can_stop: bool,
    pub can_pause: bool,
    /// Shares its process with other services (svchost).
    pub shared_process: bool,
    pub third_party: bool,
    pub advice: Option<Advice>,
    /// Its program no longer exists (left behind by an uninstall).
    pub orphan: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StartType {
    Automatic,
    AutomaticDelayed,
    Manual,
    Disabled,
    /// Drivers started by the boot loader or the kernel.
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ServiceAction {
    Start,
    Stop,
    Restart,
    Pause,
    Resume,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Risk {
    /// Windows breaks without it: Vigil refuses to stop or disable it.
    Essential,
    /// Changing it has visible side effects.
    Careful,
    /// Can be set to Manual or Disabled if you don't use the feature.
    Safe,
    /// Developer/server software: keep on Manual and start it when needed.
    OnDemand,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Advice {
    pub summary: &'static str,
    pub risk: Risk,
    pub tip: &'static str,
}

/// `adv!(Risk, english summary, english tip, french summary, french tip)`.
macro_rules! adv {
    ($risk:ident, $summary:literal, $tip:literal, $summary_fr:literal, $tip_fr:literal $(,)?) => {
        Advice {
            summary: crate::tr!($summary, $summary_fr),
            risk: Risk::$risk,
            tip: crate::tr!($tip, $tip_fr),
        }
    };
}

/// Plain-English notes for services people commonly wonder about.
pub fn advice(name: &str) -> Option<Advice> {
    let n = name.to_lowercase();
    // Per-user services carry a random suffix: "OneSyncSvc_3f2a1".
    let base = n.split('_').next().unwrap_or(&n);
    Some(match base {
        "rpcss" | "dcomlaunch" | "rpceptmapper" | "lsm" | "samss" | "brokerinfrastructure" | "systemeventsbroker"
        | "coremessagingregistrar" | "power" | "plugplay" | "profsvc" | "schedule" | "gpsvc" | "eventlog" | "winmgmt"
        | "cryptsvc" | "nsi" | "dhcp" | "dnscache" | "bfe" | "mpssvc" | "windefend" | "wdnissvc" | "sense"
        | "securityhealthservice" | "appinfo" | "usermanager" | "staterepository" | "tokenbroker" | "keyiso" => adv!(
            Essential,
            "A core part of Windows (security, networking, sign-in or the system itself).",
            "Leave it as it is. Vigil won't stop or disable it.",
            "Un élément essentiel de Windows (sécurité, réseau, connexion ou le système lui-même).",
            "Laissez-le tel quel. Vigil ne l'arrêtera pas et ne le désactivera pas."
        ),
        "wuauserv" => adv!(
            Careful,
            "Windows Update: downloads and installs updates.",
            "Keep it on Manual (Windows' default). Disabling it stops security updates.",
            "Windows Update\u{202f}: télécharge et installe les mises à jour.",
            "Laissez-le sur Manuel (réglage par défaut de Windows). Le désactiver bloque les mises à jour de sécurité."
        ),
        "usosvc" => adv!(
            Careful,
            "Orchestrates Windows Update.",
            "Leave it to Windows.",
            "Coordonne Windows Update.",
            "Laissez Windows s'en occuper."
        ),
        "bits" => adv!(
            Careful,
            "Background downloads for Windows Update and other apps.",
            "Leave it on Manual; it only runs when something needs it.",
            "Téléchargements en arrière-plan pour Windows Update et d'autres applications.",
            "Laissez-le sur Manuel\u{202f}; il ne tourne que lorsqu'on en a besoin."
        ),
        "wsearch" => adv!(
            Safe,
            "Windows Search indexer: makes searching files fast, and is busy after many files change.",
            "If you never search your files from Start or Explorer, setting it to Manual saves processor and disk activity.",
            "Indexeur de Windows Search\u{202f}: accélère la recherche de fichiers, et s'active après de nombreux changements de fichiers.",
            "Si vous ne cherchez jamais vos fichiers depuis Démarrer ou l'Explorateur, le passer sur Manuel économise processeur et disque."
        ),
        "sysmain" => adv!(
            Safe,
            "SysMain (formerly Superfetch) preloads the apps you use most into memory.",
            "Useful on hard drives; on a fast SSD it brings little. Set to Manual if you see heavy disk use from it.",
            "SysMain (anciennement Superfetch) précharge en mémoire les applications que vous utilisez le plus.",
            "Utile sur un disque dur\u{202f}; sur un SSD rapide, il apporte peu. Passez-le sur Manuel s'il sollicite beaucoup le disque."
        ),
        "diagtrack" => adv!(
            Safe,
            "Sends diagnostic and usage data to Microsoft (telemetry).",
            "Can be disabled on a personal PC. On a work PC, IT may manage it.",
            "Envoie des données de diagnostic et d'utilisation à Microsoft (télémétrie).",
            "Peut être désactivé sur un PC personnel. Sur un PC professionnel, le service informatique le gère peut-être."
        ),
        "dmwappushservice" => adv!(
            Safe,
            "Routes device-management and telemetry messages.",
            "Can be set to Manual.",
            "Achemine les messages de gestion de l'appareil et de télémétrie.",
            "Peut être passé sur Manuel."
        ),
        "spooler" => adv!(
            Safe,
            "Print Spooler: manages printing.",
            "If you never print, Disabled is fine — and it closes a common attack path.",
            "Spouleur d'impression\u{202f}: gère les impressions.",
            "Si vous n'imprimez jamais, Désactivé convient — et cela ferme une voie d'attaque courante."
        ),
        "fax" => adv!(
            Safe,
            "Sends and receives faxes.",
            "Disable it if you don't fax.",
            "Envoie et reçoit des fax.",
            "Désactivez-le si vous n'utilisez pas le fax."
        ),
        "xblauthmanager" | "xblgamesave" | "xboxnetapisvc" | "xboxgipsvc" => adv!(
            Safe,
            "Xbox services for games and controllers.",
            "Disable them on a work PC with no games.",
            "Services Xbox pour les jeux et les manettes.",
            "Désactivez-les sur un PC de travail sans jeux."
        ),
        "mapsbroker" => adv!(
            Safe,
            "Downloaded Maps Manager for the Maps app.",
            "Can be disabled if you don't use offline maps.",
            "Gestionnaire des cartes téléchargées pour l'application Cartes.",
            "Peut être désactivé si vous n'utilisez pas de cartes hors connexion."
        ),
        "retaildemo" => adv!(
            Safe,
            "Store demo mode.",
            "Never needed on your own PC: disable it.",
            "Mode démo pour les magasins.",
            "Jamais utile sur votre propre PC\u{202f}: désactivez-le."
        ),
        "remoteregistry" => adv!(
            Safe,
            "Lets other computers edit this PC's registry.",
            "Disabled is safer unless IT needs it.",
            "Permet à d'autres ordinateurs de modifier le registre de ce PC.",
            "Désactivé est plus sûr, sauf si le service informatique en a besoin."
        ),
        "bthserv" | "bthavctpsvc" => adv!(
            Safe,
            "Bluetooth support.",
            "If you use no Bluetooth device (headset, mouse), Manual is fine.",
            "Prise en charge du Bluetooth.",
            "Si vous n'utilisez aucun appareil Bluetooth (casque, souris), Manuel convient."
        ),
        "wbiosrvc" => adv!(
            Careful,
            "Biometrics for Windows Hello (fingerprint, face).",
            "Needed to sign in with your face or fingerprint.",
            "Biométrie pour Windows Hello (empreinte digitale, visage).",
            "Nécessaire pour vous connecter avec votre visage ou votre empreinte."
        ),
        "textinputmanagementservice" | "tabletinputservice" => adv!(
            Careful,
            "Keyboard input, touch keyboard and emoji panel.",
            "Leave it running.",
            "Saisie au clavier, clavier tactile et panneau des émojis.",
            "Laissez-le en cours d'exécution."
        ),
        "audiosrv" | "audioendpointbuilder" => adv!(
            Careful,
            "Windows audio.",
            "Stopping it cuts all sound; restarting it often fixes audio glitches.",
            "Son de Windows.",
            "L'arrêter coupe tout le son\u{202f}; le redémarrer corrige souvent les problèmes audio."
        ),
        "themes" => adv!(
            Careful,
            "Visual themes.",
            "Leave it on; turning it off makes Windows look like Windows 2000.",
            "Thèmes visuels.",
            "Laissez-le actif\u{202f}; sans lui, Windows ressemble à Windows 2000."
        ),
        "w32time" => adv!(
            Careful,
            "Keeps the clock in sync.",
            "Leave it; a wrong clock breaks sign-ins and certificates.",
            "Garde l'horloge à l'heure.",
            "Laissez-le\u{202f}; une horloge fausse empêche les connexions et invalide les certificats."
        ),
        "termservice" => adv!(
            Careful,
            "Remote Desktop: lets people connect to this PC.",
            "Needed only if you connect to this PC remotely.",
            "Bureau à distance\u{202f}: permet de se connecter à ce PC.",
            "Utile seulement si vous vous connectez à ce PC à distance."
        ),
        "winrm" => adv!(
            Careful,
            "Remote management (PowerShell remoting).",
            "IT tools may rely on it on a work PC.",
            "Gestion à distance (PowerShell à distance).",
            "Les outils du service informatique peuvent en dépendre sur un PC professionnel."
        ),
        "mssqlserver" | "sqlserveragent" | "mssql$sqlexpress" | "sqlbrowser" | "sqlwriter" | "mysql" | "mysql80"
        | "postgresql-x64-16" | "mongodb" | "redis" => adv!(
            OnDemand,
            "A database server. It reserves memory even when you are not using it.",
            "On a workstation, set it to Manual and start it when you need it — that frees memory the rest of the time.",
            "Un serveur de base de données. Il réserve de la mémoire même quand vous ne l'utilisez pas.",
            "Sur un poste de travail, passez-le sur Manuel et démarrez-le quand vous en avez besoin — cela libère de la mémoire le reste du temps."
        ),
        "com.docker.service" | "docker" => adv!(
            OnDemand,
            "Docker Desktop's background service.",
            "Set to Manual if you don't use containers every day.",
            "Service d'arrière-plan de Docker Desktop.",
            "Passez-le sur Manuel si vous n'utilisez pas de conteneurs tous les jours."
        ),
        "vmcompute" | "vmms" | "hns" => adv!(
            OnDemand,
            "Hyper-V / containers infrastructure (used by Docker and WSL).",
            "Leave it if you use WSL or Docker.",
            "Infrastructure Hyper-V et conteneurs (utilisée par Docker et WSL).",
            "Laissez-le si vous utilisez WSL ou Docker."
        ),
        "lxssmanager" => adv!(
            OnDemand,
            "WSL (Windows Subsystem for Linux).",
            "Needed for WSL; it does little when WSL isn't running.",
            "WSL (sous-système Windows pour Linux).",
            "Nécessaire pour WSL\u{202f}; il ne fait presque rien quand WSL ne tourne pas."
        ),
        "w3svc" | "was" | "iisadmin" => adv!(
            OnDemand,
            "IIS web server.",
            "Set to Manual unless this PC serves web sites all the time.",
            "Serveur web IIS.",
            "Passez-le sur Manuel, sauf si ce PC héberge des sites web en permanence."
        ),
        "gupdate" | "gupdatem" | "googleupdaterservice" | "edgeupdate" | "edgeupdatem" | "adobearmservice"
        | "mozillamaintenance" | "brave" | "bravem" => adv!(
            Safe,
            "Keeps an app up to date in the background.",
            "Manual is fine: the app still updates itself when you open it.",
            "Tient une application à jour en arrière-plan.",
            "Manuel convient\u{202f}: l'application se met toujours à jour quand vous l'ouvrez."
        ),
        "onesyncsvc" => adv!(
            Careful,
            "Syncs mail, contacts and calendar for Windows apps.",
            "Needed by the Mail and Calendar apps.",
            "Synchronise courrier, contacts et calendrier pour les applications Windows.",
            "Nécessaire aux applications Courrier et Calendrier."
        ),
        "wpnservice" | "wpnuserservice" => adv!(
            Careful,
            "Windows notifications.",
            "Needed for notifications, including Vigil's.",
            "Notifications de Windows.",
            "Nécessaire aux notifications, y compris celles de Vigil."
        ),
        _ => return None,
    })
}

fn sc_start_value(t: StartType) -> Option<&'static str> {
    match t {
        StartType::Automatic => Some("auto"),
        StartType::AutomaticDelayed => Some("delayed-auto"),
        StartType::Manual => Some("demand"),
        StartType::Disabled => Some("disabled"),
        StartType::System => None,
    }
}

/// Service names contain only these characters; anything else is refused
/// before reaching `sc.exe`.
pub(crate) fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 256
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_-.$@{} ".contains(c))
}

fn check_allowed(name: &str, stopping_or_disabling: bool) -> Result<(), String> {
    if !valid_name(name) {
        return Err(crate::tr!(
            format!("“{name}” is not a valid service name."),
            format!("«\u{a0}{name}\u{a0}» n'est pas un nom de service valide.")
        ));
    }
    if stopping_or_disabling && advice(name).is_some_and(|a| a.risk == Risk::Essential) {
        return Err(crate::tr!(
            "This service is essential to Windows; Vigil won't stop or disable it.",
            "Ce service est essentiel à Windows\u{202f}; Vigil ne l'arrêtera pas et ne le désactivera pas."
        )
        .into());
    }
    Ok(())
}

pub fn control(name: &str, action: ServiceAction) -> Result<String, String> {
    check_allowed(
        name,
        matches!(
            action,
            ServiceAction::Stop | ServiceAction::Restart | ServiceAction::Pause
        ),
    )?;
    platform::control(name, action)
}

pub fn set_start_type(name: &str, start: StartType) -> Result<String, String> {
    check_allowed(name, start == StartType::Disabled)?;
    let value = sc_start_value(start).ok_or_else(|| {
        crate::tr!(
            "This start type can't be set from Vigil.",
            "Ce type de démarrage ne peut pas être choisi depuis Vigil."
        )
        .to_owned()
    })?;
    platform::sc(&["config", name, "start=", value])?;
    Ok(crate::tr!(
        format!("Start type set to {}.", start_label(start)),
        format!("Type de démarrage\u{202f}: {}.", start_label(start))
    ))
}

pub fn start_label(t: StartType) -> &'static str {
    match t {
        StartType::Automatic => crate::tr!("Automatic", "Automatique"),
        StartType::AutomaticDelayed => crate::tr!("Automatic (delayed)", "Automatique (différé)"),
        StartType::Manual => crate::tr!("Manual", "Manuel"),
        StartType::Disabled => crate::tr!("Disabled", "Désactivé"),
        StartType::System => crate::tr!("System", "Système"),
    }
}

pub use platform::{is_elevated, list};

/// Turns `sc.exe` failures into sentences.
#[cfg_attr(not(windows), allow(dead_code))]
fn explain_sc(code: Option<i32>, output: &str) -> String {
    let failed = output
        .split("FAILED")
        .nth(1)
        .and_then(|rest| rest.trim_start().split(':').next())
        .and_then(|n| n.trim().parse::<i32>().ok())
        .or(code);
    match failed {
        Some(5) => crate::tr!(
            "Access denied — changing services needs administrator rights. Restart Vigil as administrator.",
            "Accès refusé — modifier les services exige les droits d'administrateur. Relancez Vigil en tant qu'administrateur."
        )
        .into(),
        Some(1051) => crate::tr!(
            "Other running services depend on it; stop them first.",
            "D'autres services en cours d'exécution en dépendent\u{202f}; arrêtez-les d'abord."
        )
        .into(),
        Some(1052) => crate::tr!(
            "This service doesn't accept that request right now.",
            "Ce service n'accepte pas cette demande pour le moment."
        )
        .into(),
        Some(1056) => crate::tr!("It is already running.", "Il est déjà en cours d'exécution.").into(),
        Some(1058) => crate::tr!(
            "It is disabled. Change its start type to Manual first.",
            "Il est désactivé. Passez d'abord son type de démarrage sur Manuel."
        )
        .into(),
        Some(1060) => crate::tr!("This service doesn't exist (any more).", "Ce service n'existe pas (ou plus).").into(),
        Some(1061) => crate::tr!(
            "It is busy starting or stopping; try again in a moment.",
            "Il est en train de démarrer ou de s'arrêter\u{202f}; réessayez dans un instant."
        )
        .into(),
        Some(1062) => crate::tr!("It is not running.", "Il n'est pas en cours d'exécution.").into(),
        Some(1053) => crate::tr!("It didn't respond in time.", "Il n'a pas répondu à temps.").into(),
        _ => output
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or(crate::tr!("The request failed.", "La demande a échoué."))
            .to_owned(),
    }
}

#[cfg(windows)]
mod platform {
    use std::collections::HashMap;
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    use std::time::{Duration, Instant};

    use wmi::{Variant, WMIConnection};

    use super::{advice, explain_sc, ServiceAction, ServiceInfo, StartType};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    pub fn sc(args: &[&str]) -> Result<String, String> {
        let out = Command::new("sc.exe")
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| {
                crate::tr!(
                    format!("Could not run sc.exe: {e}"),
                    format!("Impossible de lancer sc.exe\u{202f}: {e}")
                )
            })?;
        let text = String::from_utf8_lossy(&out.stdout).into_owned()
            + &String::from_utf8_lossy(&out.stderr);
        if out.status.success() {
            Ok(text)
        } else {
            Err(explain_sc(out.status.code(), &text))
        }
    }

    fn state_of(name: &str) -> Option<String> {
        let text = sc(&["query", name]).ok()?;
        text.lines()
            .find(|l| l.trim_start().starts_with("STATE"))
            .and_then(|l| l.split_whitespace().last())
            .map(str::to_owned)
    }

    fn wait_for(name: &str, wanted: &str, timeout: Duration) -> bool {
        let start = Instant::now();
        while start.elapsed() < timeout {
            if state_of(name).as_deref() == Some(wanted) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(300));
        }
        false
    }

    pub fn control(name: &str, action: ServiceAction) -> Result<String, String> {
        match action {
            ServiceAction::Start => {
                sc(&["start", name])?;
                Ok(if wait_for(name, "RUNNING", Duration::from_secs(15)) {
                    crate::tr!("Started.", "Démarré.")
                } else {
                    crate::tr!("Starting…", "Démarrage…")
                }
                .into())
            }
            ServiceAction::Stop => {
                sc(&["stop", name])?;
                Ok(if wait_for(name, "STOPPED", Duration::from_secs(20)) {
                    crate::tr!("Stopped.", "Arrêté.")
                } else {
                    crate::tr!("Stopping…", "Arrêt en cours…")
                }
                .into())
            }
            ServiceAction::Restart => {
                if state_of(name).as_deref() != Some("STOPPED") {
                    sc(&["stop", name])?;
                    if !wait_for(name, "STOPPED", Duration::from_secs(30)) {
                        return Err(crate::tr!(
                            "It didn't stop in time, so it wasn't restarted.",
                            "Il ne s'est pas arrêté à temps, il n'a donc pas été redémarré."
                        )
                        .into());
                    }
                }
                sc(&["start", name])?;
                Ok(if wait_for(name, "RUNNING", Duration::from_secs(15)) {
                    crate::tr!("Restarted.", "Redémarré.")
                } else {
                    crate::tr!("Restarting…", "Redémarrage…")
                }
                .into())
            }
            ServiceAction::Pause => {
                sc(&["pause", name]).map(|_| crate::tr!("Paused.", "Mis en pause.").into())
            }
            ServiceAction::Resume => {
                sc(&["continue", name]).map(|_| crate::tr!("Resumed.", "Repris.").into())
            }
        }
    }

    type Row = HashMap<String, Variant>;

    fn s(row: &Row, key: &str) -> String {
        match row.get(key) {
            Some(Variant::String(v)) => v.trim().to_owned(),
            _ => String::new(),
        }
    }

    fn b(row: &Row, key: &str) -> bool {
        matches!(row.get(key), Some(Variant::Bool(true)))
    }

    fn u(row: &Row, key: &str) -> u32 {
        match row.get(key) {
            Some(Variant::UI4(v)) => *v,
            Some(Variant::I4(v)) => *v as u32,
            _ => 0,
        }
    }

    pub fn list() -> Result<Vec<ServiceInfo>, String> {
        let wmi = WMIConnection::new().map_err(|e| e.to_string())?;
        let rows: Vec<Row> = wmi
            .raw_query(
                "SELECT Name, DisplayName, Description, State, StartMode, DelayedAutoStart, StartName, PathName, \
                 ProcessId, AcceptStop, AcceptPause, ServiceType FROM Win32_Service",
            )
            .map_err(|e| e.to_string())?;
        let windir_raw = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
        let windir = windir_raw.to_lowercase();
        let mut pid_counts: HashMap<u32, usize> = HashMap::new();
        for r in &rows {
            *pid_counts.entry(u(r, "ProcessId")).or_default() += 1;
        }
        let mut list: Vec<ServiceInfo> = rows
            .iter()
            .map(|r| {
                let name = s(r, "Name");
                let path = s(r, "PathName");
                let exe = path.trim_start_matches('"').to_lowercase();
                let start_type = match s(r, "StartMode").as_str() {
                    "Auto" if b(r, "DelayedAutoStart") => StartType::AutomaticDelayed,
                    "Auto" => StartType::Automatic,
                    "Manual" => StartType::Manual,
                    "Disabled" => StartType::Disabled,
                    _ => StartType::System,
                };
                let pid = u(r, "ProcessId");
                ServiceInfo {
                    advice: advice(&name),
                    display_name: s(r, "DisplayName"),
                    description: s(r, "Description"),
                    state: s(r, "State"),
                    start_type,
                    account: s(r, "StartName"),
                    third_party: !exe.is_empty() && !exe.starts_with(&windir),
                    orphan: crate::service_removal::is_orphan(&path, &windir_raw),
                    binary_path: path,
                    pid,
                    can_stop: b(r, "AcceptStop"),
                    can_pause: b(r, "AcceptPause"),
                    shared_process: pid != 0 && pid_counts.get(&pid).copied().unwrap_or(0) > 1,
                    name,
                }
            })
            .collect();
        list.sort_by_key(|a| a.display_name.to_lowercase());
        Ok(list)
    }

    pub fn is_elevated() -> bool {
        use std::mem::{size_of, zeroed};
        use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
        use windows_sys::Win32::Security::{
            GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
        };
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
        // SAFETY: standard token query on our own process; handle closed.
        unsafe {
            let mut token: HANDLE = std::ptr::null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
                return false;
            }
            let mut elevation: TOKEN_ELEVATION = zeroed();
            let mut len = 0u32;
            let ok = GetTokenInformation(
                token,
                TokenElevation,
                &mut elevation as *mut _ as *mut core::ffi::c_void,
                size_of::<TOKEN_ELEVATION>() as u32,
                &mut len,
            );
            CloseHandle(token);
            ok != 0 && elevation.TokenIsElevated != 0
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use super::{ServiceAction, ServiceInfo};

    fn unsupported() -> String {
        crate::tr!(
            "Services are a Windows feature; this view is available on Windows.",
            "Les services sont une fonction de Windows\u{202f}; cette vue est disponible sous Windows."
        )
        .into()
    }

    pub fn sc(_args: &[&str]) -> Result<String, String> {
        Err(unsupported())
    }
    pub fn control(_name: &str, _action: ServiceAction) -> Result<String, String> {
        Err(unsupported())
    }
    pub fn list() -> Result<Vec<ServiceInfo>, String> {
        Err(unsupported())
    }
    pub fn is_elevated() -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advice_covers_common_services() {
        assert_eq!(advice("Spooler").unwrap().risk, Risk::Safe);
        assert_eq!(advice("RpcSs").unwrap().risk, Risk::Essential);
        assert_eq!(advice("MSSQLSERVER").unwrap().risk, Risk::OnDemand);
        assert_eq!(advice("OneSyncSvc_3f2a1").unwrap().risk, Risk::Careful);
        assert!(advice("SomeVendorService").is_none());
    }

    #[test]
    fn refuses_essential_and_invalid_names() {
        assert!(control("RpcSs", ServiceAction::Stop)
            .unwrap_err()
            .contains("essential"));
        assert!(set_start_type("WinDefend", StartType::Disabled)
            .unwrap_err()
            .contains("essential"));
        assert!(control("bad\"name & del", ServiceAction::Start)
            .unwrap_err()
            .contains("not a valid"));
    }

    #[test]
    fn explains_sc_errors() {
        assert!(
            explain_sc(Some(5), "[SC] OpenService FAILED 5:\n\nAccess is denied.")
                .contains("administrator")
        );
        assert!(explain_sc(
            Some(1),
            "[SC] ControlService FAILED 1051:\n\nA stop control…"
        )
        .contains("depend"));
    }
}
