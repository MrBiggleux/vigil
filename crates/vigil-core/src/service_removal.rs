//! Removing a Windows service: Vigil's most destructive action, so the rules
//! live here, in Rust, where the UI can't skip them.
//!
//! Two ways, chosen per service:
//! - **Uninstall the program** when the service belongs to an installed
//!   program: its own uninstaller removes the service properly, with its
//!   files. Vigil only opens it (interactively, never silently).
//! - **Delete the service** (`sc delete`) otherwise, mainly for *orphans*:
//!   services whose program no longer exists, left behind by an uninstall
//!   that went wrong. The registry key is exported first, so a deletion can
//!   be undone.
//!
//! Refused whatever the UI says: Windows' own services (essential, hosted by
//! svchost, under the Windows folder or signed by Microsoft Windows),
//! drivers, per-user service templates, and the services of security or
//! management agents (antivirus, EDR, Intune, Configuration Manager…).
//!
//! The decision (`assess`) and the path parsing are pure and tested; the
//! registry and `sc.exe` calls are in `platform`.

use serde::{Deserialize, Serialize};

use crate::identity::SignState;
use crate::tr;

/// The service's configuration, from its registry key.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServiceConfig {
    pub name: String,
    pub display_name: String,
    /// `ImagePath` as written (quotes, arguments, `%SystemRoot%`…).
    pub image_path: String,
    /// `Type`: 0x1/0x2 drivers, 0x10/0x20 services, 0x40+ per-user templates.
    pub service_type: u32,
    pub start: u32,
    pub account: String,
    pub description: String,
    /// Other services that list this one in their `DependOnService`.
    pub dependents: Vec<String>,
}

/// An installed program's uninstall entry (registry `Uninstall` key).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UninstallEntry {
    pub program: String,
    pub publisher: Option<String>,
    /// Install folder, matched against the service's program.
    pub location: String,
    /// `UninstallString` (never `QuietUninstallString`).
    pub command: String,
}

/// Everything `assess` needs.
#[derive(Debug, Clone, Default)]
pub struct Facts {
    pub config: ServiceConfig,
    /// The program the service runs, resolved from `image_path`.
    pub binary: Option<String>,
    pub binary_exists: bool,
    pub sign_state: SignState,
    pub signer: Option<String>,
    pub uninstall: Option<UninstallEntry>,
    pub running: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Plan {
    /// Open the program's own uninstaller.
    Uninstall,
    /// `sc delete`, after a registry backup.
    Delete,
    Refused,
}

/// What Vigil offers for one service, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Assessment {
    pub name: String,
    pub display_name: String,
    pub plan: Plan,
    /// Its program no longer exists.
    pub orphan: bool,
    /// Why it is refused, in plain words.
    pub refusal: Option<String>,
    /// Deleting a service that still has its program needs the name typed.
    pub typed_confirmation: bool,
    pub binary: Option<String>,
    pub binary_exists: bool,
    pub sign_state: SignState,
    pub signer: Option<String>,
    pub program: Option<String>,
    pub publisher: Option<String>,
    pub dependents: Vec<String>,
    pub running: bool,
    pub account: String,
    pub description: String,
    /// Vigil has administrator rights (needed for any removal).
    pub elevated: bool,
}

// ---------- paths ----------

/// Lowercase, backslashes, no trailing separator.
fn norm(p: &str) -> String {
    let mut s = p.replace('/', "\\").to_lowercase();
    while s.ends_with('\\') {
        s.pop();
    }
    s
}

fn under(path: &str, dir: &str) -> bool {
    !dir.is_empty() && path.starts_with(dir) && path[dir.len()..].starts_with('\\')
}

/// Replaces `%NAME%` with `env(NAME)`; unknown names are left as they are.
fn expand(s: &str, env: &dyn Fn(&str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) if end > 0 => {
                let name = &after[..end];
                match env(name) {
                    Some(v) => out.push_str(&v),
                    None => {
                        out.push('%');
                        out.push_str(name);
                        out.push('%');
                    }
                }
                rest = &after[end + 1..];
            }
            _ => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The program a service runs, from its `ImagePath`: quotes and arguments
/// removed, `\??\`, `\SystemRoot\`, `%SystemRoot%` and paths relative to the
/// Windows folder (`system32\drivers\…`) resolved. `None` when empty.
pub fn resolve_image_path(
    image: &str,
    windir: &str,
    env: &dyn Fn(&str) -> Option<String>,
) -> Option<String> {
    let mut s = image.trim();
    if let Some(rest) = s.strip_prefix(r"\??\") {
        s = rest;
    }
    if s.is_empty() {
        return None;
    }
    let path = if let Some(rest) = s.strip_prefix('"') {
        rest.split('"').next().unwrap_or(rest).to_owned()
    } else {
        // Unquoted: "C:\Program Files\Foo\svc.exe -k x" — grow token by token
        // until it ends like a program.
        let tokens: Vec<&str> = s.split_whitespace().collect();
        let mut found = None;
        for i in 1..=tokens.len() {
            let candidate = tokens[..i].join(" ");
            let l = candidate.to_lowercase();
            if l.ends_with(".exe") || l.ends_with(".sys") || l.ends_with(".dll") {
                found = Some(candidate);
                break;
            }
        }
        found.unwrap_or_else(|| tokens[0].to_owned())
    };
    let windir_env = |name: &str| {
        if name.eq_ignore_ascii_case("SystemRoot") || name.eq_ignore_ascii_case("windir") {
            Some(windir.to_owned())
        } else {
            env(name)
        }
    };
    let mut p = expand(path.trim(), &windir_env);
    let lower = p.to_lowercase();
    if let Some(rest) = lower.strip_prefix(r"\systemroot\") {
        p = format!("{windir}\\{}", &p[p.len() - rest.len()..]);
    } else if lower.starts_with(r"system32\") || lower.starts_with(r"syswow64\") {
        p = format!("{windir}\\{p}");
    }
    (!p.is_empty()).then_some(p)
}

/// The uninstall entry whose install folder holds `binary` (deepest wins).
pub fn match_uninstall<'a>(
    binary: &str,
    entries: &'a [UninstallEntry],
) -> Option<&'a UninstallEntry> {
    let p = norm(binary);
    entries
        .iter()
        .filter(|e| {
            let d = norm(&e.location);
            // A drive root or a shared folder ("Program Files" itself) says nothing about the program.
            let generic = d.len() <= 3
                || [
                    "\\program files",
                    "\\program files (x86)",
                    "\\programdata",
                    "\\windows",
                ]
                .iter()
                .any(|g| d.ends_with(g));
            !generic && under(&p, &d)
        })
        .max_by_key(|e| e.location.len())
}

// ---------- the decision ----------

/// Services of security and management agents, by service or executable
/// name: removing them would weaken the PC or fight the IT department.
const AGENT_SERVICES: &[&str] = &[
    "windefend",
    "sense",
    "wdnissvc",
    "mdcoresvc",
    "securityhealthservice",
    "ccmexec",
    "ccmsetup",
    "smstsmgr",
    "intunemanagementextension",
    "microsoft.management.services.intunewindowsagent",
    "dmwappushservice",
    "csagent",
    "csfalconservice",
    "besclient",
    "cyserver",
    "cylancesvc",
    "cbdefense",
    "ekrn",
    "avp",
    "mbamservice",
    "wrsvc",
    "savservice",
    "ntrtscan",
    "tmbmsrv",
    "dcagentservice",
    "ccsvchst",
    "mcshield",
];

const AGENT_PREFIXES: &[&str] = &[
    "sentinel",
    "tanium",
    "qualys",
    "sophos",
    "mcafee",
    "mfe",
    "symantec",
    "sep",
    "zsa",
    "zscaler",
    "netskope",
    "elastic-agent",
    "carbonblack",
    "crowdstrike",
    "cylance",
    "trend",
    "kaspersky",
    "eset",
    "bitdefender",
    "ivanti",
    "nxt",
    "nexthink",
];

fn stem(path: &str) -> String {
    let file = path
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(path)
        .to_lowercase();
    file.strip_suffix(".exe").unwrap_or(&file).to_owned()
}

fn is_agent(name: &str, binary: Option<&str>) -> bool {
    let mut names = vec![name.to_lowercase()];
    if let Some(b) = binary {
        names.push(stem(b));
    }
    names.iter().any(|n| {
        AGENT_SERVICES.contains(&n.as_str())
            || AGENT_PREFIXES.iter().any(|p| n.starts_with(p))
            || crate::background::managed_agent(n).is_some()
    })
}

/// Per-user service instances carry a random suffix ("OneSyncSvc_3f2a1").
fn per_user_instance(name: &str) -> bool {
    name.rsplit_once('_').is_some_and(|(base, suffix)| {
        !base.is_empty()
            && (4..=6).contains(&suffix.len())
            && suffix.chars().all(|c| c.is_ascii_hexdigit())
    })
}

/// What Vigil may do with this service. Pure: every rule is enforced here.
pub fn assess(f: &Facts, windir: &str, elevated: bool) -> Assessment {
    let c = &f.config;
    let orphan = f.binary.is_none() || !f.binary_exists;
    let binary = f.binary.as_deref();
    let windows_dir = norm(windir);
    let refuse = |why: String| Some(why);

    let refusal = if !crate::services::valid_name(&c.name) {
        refuse(tr!(
            "This is not a valid service name.".to_owned(),
            "Ce n'est pas un nom de service valide.".to_owned()
        ))
    } else if crate::services::advice(&c.name)
        .is_some_and(|a| a.risk == crate::services::Risk::Essential)
    {
        refuse(tr!(
            "This service is essential to Windows: Vigil will never remove it.".to_owned(),
            "Ce service est essentiel à Windows\u{202f}: Vigil ne le supprimera jamais.".to_owned()
        ))
    } else if c.service_type & 0x0F != 0 {
        refuse(tr!(
            "This is a driver, not an ordinary service. Removing drivers can stop the PC from starting, so Vigil doesn't do it.".to_owned(),
            "C'est un pilote, pas un service ordinaire. Supprimer un pilote peut empêcher le PC de démarrer\u{202f}: Vigil ne le fait pas.".to_owned()
        ))
    } else if c.service_type & 0x40 != 0 || c.service_type & 0x80 != 0 || per_user_instance(&c.name)
    {
        refuse(tr!(
            "A per-user service that Windows creates for each session: it would come back at the next sign-in.".to_owned(),
            "Un service par utilisateur, que Windows recrée à chaque session\u{202f}: il reviendrait à la prochaine connexion.".to_owned()
        ))
    } else if is_agent(&c.name, binary) {
        refuse(tr!(
            "It belongs to a security or management agent: it protects your PC or is managed by your IT department. Ask them if it bothers you.".to_owned(),
            "Il appartient à un agent de sécurité ou de gestion\u{202f}: il protège votre PC ou est géré par votre service informatique. Demandez-leur s'il vous gêne.".to_owned()
        ))
    } else if binary.is_some_and(|b| {
        let b = norm(b);
        under(&b, &windows_dir) || stem(&b) == "svchost"
    }) || f
        .signer
        .as_deref()
        .is_some_and(|s| s.eq_ignore_ascii_case("Microsoft Windows"))
    {
        refuse(tr!(
            "It is part of Windows itself (its program lives in the Windows folder or is signed by Microsoft Windows). Disable it instead if you don't need it.".to_owned(),
            "Il fait partie de Windows (son programme est dans le dossier Windows ou signé par Microsoft Windows). Désactivez-le plutôt si vous n'en avez pas besoin.".to_owned()
        ))
    } else if !c.dependents.is_empty() {
        refuse(tr!(
            format!(
                "Other services depend on it ({}). Remove or disable them first.",
                c.dependents.join(", ")
            ),
            format!(
                "D'autres services en dépendent ({}). Supprimez-les ou désactivez-les d'abord.",
                c.dependents.join(", ")
            )
        ))
    } else {
        None
    };

    let uninstall = f.uninstall.as_ref().filter(|_| !orphan);
    let plan = if refusal.is_some() {
        Plan::Refused
    } else if uninstall.is_some() {
        Plan::Uninstall
    } else {
        Plan::Delete
    };

    Assessment {
        name: c.name.clone(),
        display_name: c.display_name.clone(),
        plan,
        orphan,
        refusal,
        typed_confirmation: plan == Plan::Delete && !orphan,
        binary: f.binary.clone(),
        binary_exists: f.binary_exists,
        sign_state: f.sign_state,
        signer: f.signer.clone(),
        program: f.uninstall.as_ref().map(|u| u.program.clone()),
        publisher: f
            .uninstall
            .as_ref()
            .and_then(|u| u.publisher.clone())
            .or_else(|| f.signer.clone()),
        dependents: c.dependents.clone(),
        running: f.running,
        account: c.account.clone(),
        description: c.description.clone(),
        elevated,
    }
}

/// The typed confirmation matches the service name (case and spaces aside).
pub fn typed_matches(typed: &str, name: &str) -> bool {
    typed.trim().eq_ignore_ascii_case(name.trim())
}

/// An uninstall command split into program and arguments. Windows Installer
/// entries often say `MsiExec.exe /I{GUID}` (repair/modify): turned into
/// `/X{GUID}` so it uninstalls. Always interactive: no quiet switch is added.
pub fn split_uninstall(command: &str) -> Option<(String, String)> {
    let c = command.trim();
    if c.is_empty() {
        return None;
    }
    let (program, args) = if let Some(rest) = c.strip_prefix('"') {
        let end = rest.find('"')?;
        (rest[..end].to_owned(), rest[end + 1..].trim().to_owned())
    } else if let Some(i) = c.to_lowercase().find(".exe") {
        (c[..i + 4].to_owned(), c[i + 4..].trim().to_owned())
    } else {
        let mut parts = c.splitn(2, char::is_whitespace);
        (
            parts.next()?.to_owned(),
            parts.next().unwrap_or("").trim().to_owned(),
        )
    };
    let args = if stem(&program) == "msiexec" {
        let mut out = Vec::new();
        for token in args.split_whitespace() {
            let lower = token.to_lowercase();
            if lower == "/i" {
                out.push("/X".to_owned());
            } else if let Some(rest) = token
                .strip_prefix("/I")
                .or_else(|| token.strip_prefix("/i"))
            {
                if rest.starts_with('{') {
                    out.push(format!("/X{rest}"));
                } else {
                    out.push(token.to_owned());
                }
            } else {
                out.push(token.to_owned());
            }
        }
        out.join(" ")
    } else {
        args
    };
    Some((program, args))
}

// ---------- backups ----------

/// What Vigil kept of a deleted service: its registry key (`.reg`) and this note.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Backup {
    /// File stem shared by the `.reg` and the `.json`.
    pub id: String,
    pub name: String,
    pub display_name: String,
    pub image_path: String,
    pub binary: Option<String>,
    pub start: u32,
    pub account: String,
    pub description: String,
    pub deleted_ms: u64,
    /// Windows only marked it for deletion: gone after the next restart.
    pub pending_reboot: bool,
    /// Filled in when listed.
    #[serde(default)]
    pub binary_exists: bool,
    #[serde(default)]
    pub reg_file: String,
}

/// File stem for a backup: the name made safe, then the date.
pub fn backup_id(name: &str, now_ms: u64) -> String {
    let safe: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "-_.".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("{safe}-{now_ms}")
}

/// A backup id from the UI: only what `backup_id` produces.
pub fn valid_backup_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 300
        && !id.contains("..")
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
}

/// Result of a deletion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Deleted {
    pub backup: String,
    pub pending_reboot: bool,
    pub message: String,
}

fn needs_admin() -> String {
    tr!(
        "Removing a service needs administrator rights. Restart Vigil as administrator, then try again.",
        "Supprimer un service exige les droits d'administrateur. Relancez Vigil en administrateur, puis réessayez."
    )
    .into()
}

pub use platform::{assess_service, backups, delete, forget, restore, uninstall_command};

#[cfg(windows)]
mod platform {
    use std::os::windows::process::CommandExt;
    use std::path::Path;
    use std::process::Command;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;

    use super::*;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const SERVICES: &str = r"SYSTEM\CurrentControlSet\Services";

    fn windir() -> String {
        std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into())
    }

    fn now_ms() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or_default()
    }

    /// `@%SystemRoot%\…dll,-123` resource references are not readable text.
    fn plain(s: String) -> String {
        if s.starts_with('@') {
            String::new()
        } else {
            s
        }
    }

    fn read_config(name: &str) -> Option<ServiceConfig> {
        let services = RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey(SERVICES)
            .ok()?;
        let key = services.open_subkey(name).ok()?;
        let get = |v: &str| key.get_value::<String, _>(v).unwrap_or_default();
        let lname = name.to_lowercase();
        let mut dependents = Vec::new();
        for other in services.enum_keys().flatten() {
            let Ok(k) = services.open_subkey(&other) else {
                continue;
            };
            if let Ok(deps) = k.get_value::<Vec<String>, _>("DependOnService") {
                if deps.iter().any(|d| d.to_lowercase() == lname) {
                    let display =
                        plain(k.get_value::<String, _>("DisplayName").unwrap_or_default());
                    dependents.push(if display.is_empty() { other } else { display });
                }
            }
        }
        Some(ServiceConfig {
            name: name.to_owned(),
            display_name: {
                let d = plain(get("DisplayName"));
                if d.is_empty() {
                    name.to_owned()
                } else {
                    d
                }
            },
            image_path: get("ImagePath"),
            service_type: key.get_value::<u32, _>("Type").unwrap_or(0x10),
            start: key.get_value::<u32, _>("Start").unwrap_or(3),
            account: get("ObjectName"),
            description: plain(get("Description")),
            dependents,
        })
    }

    fn uninstall_entries() -> Vec<UninstallEntry> {
        const PATHS: &[&str] = &[
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        ];
        let mut out = Vec::new();
        for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
            let root = RegKey::predef(hive);
            for path in PATHS {
                let Ok(key) = root.open_subkey(path) else {
                    continue;
                };
                for sub in key.enum_keys().flatten() {
                    let Ok(e) = key.open_subkey(&sub) else {
                        continue;
                    };
                    let get = |v: &str| {
                        e.get_value::<String, _>(v)
                            .ok()
                            .filter(|s| !s.trim().is_empty())
                    };
                    let (Some(program), Some(command)) =
                        (get("DisplayName"), get("UninstallString"))
                    else {
                        continue;
                    };
                    let location = get("InstallLocation").or_else(|| {
                        get("DisplayIcon").and_then(|i| {
                            let i = i.split(',').next()?.trim().trim_matches('"').to_owned();
                            Path::new(&i)
                                .parent()
                                .map(|p| p.to_string_lossy().into_owned())
                        })
                    });
                    if let Some(location) = location {
                        out.push(UninstallEntry {
                            program,
                            publisher: get("Publisher"),
                            location: location.trim().trim_matches('"').to_owned(),
                            command,
                        });
                    }
                }
            }
        }
        out
    }

    /// `sc.exe` with its exit code and output.
    fn sc(args: &[&str]) -> (bool, Option<i32>, String) {
        match Command::new("sc.exe")
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        {
            Ok(out) => {
                let text = String::from_utf8_lossy(&out.stdout).into_owned()
                    + &String::from_utf8_lossy(&out.stderr);
                let code = text
                    .split("FAILED")
                    .nth(1)
                    .and_then(|r| r.trim_start().split(':').next())
                    .and_then(|n| n.trim().parse::<i32>().ok())
                    .or(out.status.code());
                (out.status.success(), code, text)
            }
            Err(e) => (false, None, e.to_string()),
        }
    }

    fn state(name: &str) -> Option<String> {
        let (_, _, text) = sc(&["query", name]);
        text.lines()
            .find(|l| l.trim_start().starts_with("STATE"))
            .and_then(|l| l.split_whitespace().last())
            .map(str::to_owned)
    }

    fn facts(name: &str) -> Result<Facts, String> {
        if !crate::services::valid_name(name) {
            return Err(tr!(
                "This is not a valid service name.",
                "Ce n'est pas un nom de service valide."
            )
            .into());
        }
        let config = read_config(name).ok_or_else(|| {
            tr!(
                "This service doesn't exist (any more).",
                "Ce service n'existe pas (ou plus)."
            )
            .to_owned()
        })?;
        let windir = windir();
        let binary = resolve_image_path(&config.image_path, &windir, &|n| std::env::var(n).ok());
        let binary_exists = binary.as_deref().is_some_and(|b| Path::new(b).is_file());
        let (sign_state, signer) = match binary.as_deref().filter(|_| binary_exists) {
            Some(b) => {
                let f = crate::identity::read_facts(b);
                (f.signature.state, f.signature.signer)
            }
            None => (SignState::Unknown, None),
        };
        let entries = uninstall_entries();
        let uninstall = binary
            .as_deref()
            .and_then(|b| match_uninstall(b, &entries))
            .cloned();
        let running = state(name).is_some_and(|s| s != "STOPPED");
        Ok(Facts {
            config,
            binary,
            binary_exists,
            sign_state,
            signer,
            uninstall,
            running,
        })
    }

    pub fn assess_service(name: &str) -> Result<Assessment, String> {
        let f = facts(name)?;
        Ok(assess(&f, &windir(), crate::services::is_elevated()))
    }

    /// The uninstaller to open (program, arguments) and the program's name.
    pub fn uninstall_command(name: &str) -> Result<(String, String, String), String> {
        let f = facts(name)?;
        let a = assess(&f, &windir(), true);
        if let Some(why) = a.refusal {
            return Err(why);
        }
        let entry = f
            .uninstall
            .filter(|_| a.plan == Plan::Uninstall)
            .ok_or_else(|| {
                tr!(
                    "No installed program owns this service.",
                    "Aucun programme installé ne possède ce service."
                )
                .to_owned()
            })?;
        let (program, args) = split_uninstall(&entry.command).ok_or_else(|| {
            tr!(
                "The program's uninstall command can't be read.",
                "La commande de désinstallation du programme est illisible."
            )
            .to_owned()
        })?;
        Ok((program, args, entry.program))
    }

    fn wait_stopped(name: &str, timeout: Duration) -> bool {
        let start = Instant::now();
        while start.elapsed() < timeout {
            if state(name).as_deref() == Some("STOPPED") {
                return true;
            }
            std::thread::sleep(Duration::from_millis(400));
        }
        false
    }

    pub fn delete(name: &str, typed: &str, dir: &Path) -> Result<Deleted, String> {
        let f = facts(name)?;
        let elevated = crate::services::is_elevated();
        let a = assess(&f, &windir(), elevated);
        if let Some(why) = a.refusal {
            return Err(why);
        }
        if a.plan == Plan::Uninstall {
            return Err(tr!(
                format!(
                    "This service belongs to {}: uninstall the program instead, it removes the service properly.",
                    a.program.unwrap_or_default()
                ),
                format!(
                    "Ce service appartient à {}\u{202f}: désinstallez plutôt le programme, il retire le service proprement.",
                    a.program.unwrap_or_default()
                )
            ));
        }
        if a.typed_confirmation && !typed_matches(typed, name) {
            return Err(tr!(
                "Type the service's name to confirm.",
                "Tapez le nom du service pour confirmer."
            )
            .into());
        }
        if !elevated {
            return Err(needs_admin());
        }

        // 1. Backup: nothing is deleted if it fails.
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let now = now_ms();
        let id = backup_id(name, now);
        let reg = dir.join(format!("{id}.reg"));
        let key = format!(r"HKLM\{SERVICES}\{name}");
        let exported = Command::new("reg.exe")
            .args(["export", &key])
            .arg(&reg)
            .arg("/y")
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .is_ok_and(|s| s.success());
        if !exported || !reg.is_file() {
            return Err(tr!(
                "Vigil couldn't back up the service's configuration, so nothing was deleted.",
                "Vigil n'a pas pu sauvegarder la configuration du service\u{a0}: rien n'a été supprimé."
            )
            .into());
        }

        // 2. Stop it, then delete.
        let was_running = state(name).is_some_and(|s| s != "STOPPED");
        if was_running {
            let _ = sc(&["stop", name]);
            wait_stopped(name, Duration::from_secs(20));
        }
        let (ok, code, text) = sc(&["delete", name]);
        let pending_reboot =
            !ok && code == Some(1072) || (ok && was_running && state(name).is_some());
        if !ok && code != Some(1072) {
            let _ = std::fs::remove_file(&reg);
            return Err(match code {
                Some(5) => needs_admin(),
                Some(1060) => tr!(
                    "This service doesn't exist (any more).",
                    "Ce service n'existe pas (ou plus)."
                )
                .into(),
                _ => text
                    .lines()
                    .map(str::trim)
                    .find(|l| !l.is_empty())
                    .unwrap_or("sc delete")
                    .to_owned(),
            });
        }
        let note = Backup {
            id: id.clone(),
            name: name.to_owned(),
            display_name: f.config.display_name.clone(),
            image_path: f.config.image_path.clone(),
            binary: f.binary.clone(),
            start: f.config.start,
            account: f.config.account.clone(),
            description: f.config.description.clone(),
            deleted_ms: now,
            pending_reboot,
            binary_exists: false,
            reg_file: String::new(),
        };
        let _ = std::fs::write(
            dir.join(format!("{id}.json")),
            serde_json::to_string_pretty(&note).unwrap_or_default(),
        );
        let backup = reg.to_string_lossy().into_owned();
        let message = if pending_reboot {
            tr!(
                "Marked for deletion: Windows removes it at the next restart.",
                "Marqué pour suppression\u{a0}: Windows le retirera au prochain redémarrage."
            )
            .into()
        } else {
            tr!("Service deleted.", "Service supprimé.").into()
        };
        Ok(Deleted {
            backup,
            pending_reboot,
            message,
        })
    }

    pub fn backups(dir: &Path) -> Vec<Backup> {
        let Ok(read) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut list: Vec<Backup> = read
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .filter_map(|e| {
                let mut b: Backup =
                    serde_json::from_str(&std::fs::read_to_string(e.path()).ok()?).ok()?;
                let reg = dir.join(format!("{}.reg", b.id));
                if !reg.is_file() {
                    return None;
                }
                b.reg_file = reg.to_string_lossy().into_owned();
                b.binary_exists = b.binary.as_deref().is_some_and(|p| Path::new(p).is_file());
                Some(b)
            })
            .collect();
        list.sort_by_key(|b| std::cmp::Reverse(b.deleted_ms));
        list
    }

    pub fn restore(id: &str, dir: &Path) -> Result<Backup, String> {
        if !valid_backup_id(id) {
            return Err(tr!("Unknown backup.", "Sauvegarde inconnue.").into());
        }
        let b = backups(dir)
            .into_iter()
            .find(|b| b.id == id)
            .ok_or_else(|| {
                tr!(
                    "This backup no longer exists.",
                    "Cette sauvegarde n'existe plus."
                )
                .to_owned()
            })?;
        if !b.binary_exists {
            return Err(tr!(
                "The program is gone: restoring the service would be pointless.",
                "Le programme n'est plus là\u{a0}: restaurer le service ne servirait à rien."
            )
            .into());
        }
        if read_config(&b.name).is_some() && !b.pending_reboot {
            return Err(tr!(
                "A service with this name already exists.",
                "Un service portant ce nom existe déjà."
            )
            .into());
        }
        if !crate::services::is_elevated() {
            return Err(tr!(
                "Restoring a service needs administrator rights. Restart Vigil as administrator, then try again.",
                "Restaurer un service exige les droits d'administrateur. Relancez Vigil en administrateur, puis réessayez."
            )
            .into());
        }
        let ok = Command::new("reg.exe")
            .args(["import"])
            .arg(&b.reg_file)
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            return Err(tr!(
                "Windows refused to import the backup.",
                "Windows a refusé d'importer la sauvegarde."
            )
            .into());
        }
        let _ = forget(id, dir);
        Ok(b)
    }

    pub fn forget(id: &str, dir: &Path) -> Result<(), String> {
        if !valid_backup_id(id) {
            return Err(tr!("Unknown backup.", "Sauvegarde inconnue.").into());
        }
        let _ = std::fs::remove_file(dir.join(format!("{id}.reg")));
        let _ = std::fs::remove_file(dir.join(format!("{id}.json")));
        Ok(())
    }
}

#[cfg(not(windows))]
mod platform {
    use std::path::Path;

    use super::{Assessment, Backup, Deleted};

    fn unsupported() -> String {
        crate::tr!(
            "Services are a Windows feature; this view is available on Windows.",
            "Les services sont une fonction de Windows\u{202f}; cette vue est disponible sous Windows."
        )
        .into()
    }

    pub fn assess_service(_name: &str) -> Result<Assessment, String> {
        Err(unsupported())
    }
    pub fn uninstall_command(_name: &str) -> Result<(String, String, String), String> {
        Err(unsupported())
    }
    pub fn delete(_name: &str, _typed: &str, _dir: &Path) -> Result<Deleted, String> {
        let _ = super::needs_admin;
        Err(unsupported())
    }
    pub fn backups(_dir: &Path) -> Vec<Backup> {
        Vec::new()
    }
    pub fn restore(_id: &str, _dir: &Path) -> Result<Backup, String> {
        Err(unsupported())
    }
    pub fn forget(_id: &str, _dir: &Path) -> Result<(), String> {
        Err(unsupported())
    }
}

/// Is this service's program missing? Cheap: used to flag orphans in the list.
pub fn is_orphan(image_path: &str, windir: &str) -> bool {
    match resolve_image_path(image_path, windir, &|n| std::env::var(n).ok()) {
        Some(p) => !std::path::Path::new(&p).exists(),
        None => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIN: &str = r"C:\Windows";

    fn env(name: &str) -> Option<String> {
        match name {
            "ProgramFiles" => Some(r"C:\Program Files".into()),
            _ => None,
        }
    }

    fn resolve(s: &str) -> Option<String> {
        resolve_image_path(s, WIN, &env)
    }

    #[test]
    fn parses_image_paths() {
        assert_eq!(
            resolve(r#""C:\Program Files\Foo\svc.exe" -k run"#).unwrap(),
            r"C:\Program Files\Foo\svc.exe"
        );
        assert_eq!(
            resolve(r"C:\Program Files\Foo Bar\svc.exe /service").unwrap(),
            r"C:\Program Files\Foo Bar\svc.exe"
        );
        assert_eq!(
            resolve(r"%SystemRoot%\System32\svchost.exe -k netsvcs -p").unwrap(),
            r"C:\Windows\System32\svchost.exe"
        );
        assert_eq!(
            resolve(r"\SystemRoot\System32\drivers\acpi.sys").unwrap(),
            r"C:\Windows\System32\drivers\acpi.sys"
        );
        assert_eq!(
            resolve(r"system32\drivers\foo.sys").unwrap(),
            r"C:\Windows\system32\drivers\foo.sys"
        );
        assert_eq!(
            resolve(r"\??\C:\Tools\agent.exe").unwrap(),
            r"C:\Tools\agent.exe"
        );
        assert_eq!(
            resolve(r#""%ProgramFiles%\Vendor\x.exe""#).unwrap(),
            r"C:\Program Files\Vendor\x.exe"
        );
        assert_eq!(resolve(r"C:\Odd\noext"), Some(r"C:\Odd\noext".into()));
        assert_eq!(resolve("   "), None);
    }

    fn config(name: &str, image: &str) -> ServiceConfig {
        ServiceConfig {
            name: name.into(),
            display_name: name.into(),
            image_path: image.into(),
            service_type: 0x10,
            start: 2,
            ..Default::default()
        }
    }

    fn facts(name: &str, image: &str, exists: bool) -> Facts {
        Facts {
            binary: resolve(image),
            binary_exists: exists,
            config: config(name, image),
            ..Default::default()
        }
    }

    fn plan(f: &Facts) -> (Plan, bool) {
        let a = assess(f, WIN, true);
        (a.plan, a.typed_confirmation)
    }

    #[test]
    fn orphans_are_deleted_with_a_simple_confirmation() {
        let f = facts(
            "OldVpnSvc",
            r#""C:\Program Files\OldVPN\vpnsvc.exe""#,
            false,
        );
        let a = assess(&f, WIN, true);
        assert!(a.orphan);
        assert_eq!((a.plan, a.typed_confirmation), (Plan::Delete, false));
    }

    #[test]
    fn third_party_services_need_the_name_typed() {
        let f = facts("FooUpdater", r#""C:\Program Files\Foo\upd.exe""#, true);
        assert_eq!(plan(&f), (Plan::Delete, true));
        assert!(typed_matches(" fooupdater ", "FooUpdater"));
        assert!(!typed_matches("Foo", "FooUpdater"));
    }

    #[test]
    fn installed_programs_are_uninstalled_instead() {
        let mut f = facts(
            "com.docker.service",
            r#""C:\Program Files\Docker\Docker\com.docker.service""#,
            true,
        );
        f.uninstall = Some(UninstallEntry {
            program: "Docker Desktop".into(),
            publisher: Some("Docker Inc.".into()),
            location: r"C:\Program Files\Docker\Docker".into(),
            command: r#""C:\Program Files\Docker\Docker\Docker Desktop Installer.exe" uninstall"#
                .into(),
        });
        let a = assess(&f, WIN, true);
        assert_eq!(a.plan, Plan::Uninstall);
        assert_eq!(a.program.as_deref(), Some("Docker Desktop"));
        // An orphan whose program is still listed: its uninstaller is gone, delete it.
        f.binary_exists = false;
        assert_eq!(plan(&f), (Plan::Delete, false));
    }

    #[test]
    fn refuses_windows_drivers_agents_and_dependencies() {
        let refused = |f: &Facts| assess(f, WIN, true).plan == Plan::Refused;
        // Essential.
        assert!(refused(&facts(
            "RpcSs",
            r"%SystemRoot%\system32\svchost.exe -k rpcss",
            true
        )));
        // Hosted by svchost / under the Windows folder, even when missing.
        assert!(refused(&facts(
            "SomeSvc",
            r"C:\Windows\System32\svchost.exe -k foo",
            true
        )));
        assert!(refused(&facts(
            "GoneSvc",
            r"C:\Windows\System32\gone.exe",
            false
        )));
        // Signed by Microsoft Windows elsewhere.
        let mut ms = facts("Odd", r"C:\Tools\odd.exe", true);
        ms.signer = Some("Microsoft Windows".into());
        assert!(refused(&ms));
        // Drivers.
        let mut drv = facts("foo", r"C:\Drivers\foo.sys", true);
        drv.config.service_type = 1;
        assert!(refused(&drv));
        // Per-user instances.
        assert!(refused(&facts("CDPUserSvc_3f2a1", r"C:\Tools\x.exe", true)));
        // Security and management agents, by service or executable name.
        assert!(refused(&facts(
            "CSFalconService",
            r#""C:\Program Files\CrowdStrike\CSFalconService.exe""#,
            true
        )));
        assert!(refused(&facts(
            "Agent",
            r#""C:\Program Files\Sentinel\SentinelAgent.exe""#,
            true
        )));
        assert!(refused(&facts(
            "CcmExec",
            r#""C:\Tools\CcmExec.exe""#,
            false
        )));
        // Others depend on it.
        let mut dep = facts("FooCore", r"C:\Tools\core.exe", true);
        dep.config.dependents = vec!["Foo UI".into()];
        let a = assess(&dep, WIN, true);
        assert_eq!(a.plan, Plan::Refused);
        assert!(a.refusal.unwrap().contains("Foo UI"));
        // Invalid names never reach sc.exe.
        assert!(refused(&facts("bad\"name & del", r"C:\x.exe", false)));
    }

    #[test]
    fn uninstall_commands_stay_interactive() {
        assert_eq!(
            split_uninstall("MsiExec.exe /I{1234-ABCD}").unwrap(),
            ("MsiExec.exe".into(), "/X{1234-ABCD}".into())
        );
        assert_eq!(
            split_uninstall(r#""C:\Program Files\Foo\unins000.exe" /x"#).unwrap(),
            (r"C:\Program Files\Foo\unins000.exe".into(), "/x".into())
        );
        assert_eq!(
            split_uninstall(r"C:\Program Files\Foo Bar\uninstall.exe --remove").unwrap(),
            (
                r"C:\Program Files\Foo Bar\uninstall.exe".into(),
                "--remove".into()
            )
        );
        assert!(split_uninstall("  ").is_none());
    }

    #[test]
    fn matches_the_deepest_install_folder() {
        let e = |p: &str, loc: &str| UninstallEntry {
            program: p.into(),
            publisher: None,
            location: loc.into(),
            command: "x".into(),
        };
        let entries = vec![
            e("Suite", r"C:\Program Files\Vendor"),
            e("Part", r"C:\Program Files\Vendor\Part\"),
        ];
        assert_eq!(
            match_uninstall(r"C:\Program Files\Vendor\Part\svc.exe", &entries)
                .unwrap()
                .program,
            "Part"
        );
        assert_eq!(
            match_uninstall(r"C:\Program Files\Vendor\x.exe", &entries)
                .unwrap()
                .program,
            "Suite"
        );
        // "C:\Program Files" itself or a drive root matches nothing.
        let wide = vec![e("Bad", r"C:\Program Files"), e("Root", r"C:\")];
        assert!(match_uninstall(r"C:\Program Files\Other\x.exe", &wide).is_none());
    }

    #[test]
    fn backup_ids_are_safe() {
        let id = backup_id("My Svc$x", 42);
        assert_eq!(id, "My_Svc_x-42");
        assert!(valid_backup_id(&id));
        assert!(!valid_backup_id("../evil"));
        assert!(!valid_backup_id(r"a\b"));
    }
}
