//! Installed software and updates — the former Ressac app, merged into Vigil.
//!
//! Package managers (winget, Chocolatey) are driven by
//! `vigil_core::software`. This layer adds what needs the app: settings and
//! scan cache on disk, the background check, progress reporting, icons, the
//! download folder, and Activity events for new updates.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::ctx::Channel;
use crate::ctx::Ctx;
use serde::{Deserialize, Serialize};
use vigil_core::journal::{EventKind, EventLevel};
use vigil_core::software::policy::{self, Policies, Policy};
use vigil_core::software::{self, changes, proc, DetailField, ScannedApp, SourceError, SourceInfo};
use vigil_core::tr;

/// The last install Vigil ran (time in ms, app name): an installer that closed
/// Explorer is the likely cause when the taskbar vanishes right after.
static LAST_INSTALL: Mutex<Option<(u64, String)>> = Mutex::new(None);

fn note_install(name: &str) {
    if let Ok(mut last) = LAST_INSTALL.lock() {
        *last = Some((now_millis(), name.to_owned()));
    }
}

/// The app Vigil installed or updated within `within_ms`, if any.
pub fn recent_install(within_ms: u64) -> Option<String> {
    let last = LAST_INSTALL.lock().ok()?.clone()?;
    (now_millis().saturating_sub(last.0) <= within_ms).then_some(last.1)
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
}

const SETTINGS_FILE: &str = "software.json";
const CACHE_FILE: &str = "software-scan.json";
const NOTIFIED_FILE: &str = "software-notified.json";
/// Let the session settle before the first background check.
const STARTUP_DELAY: Duration = Duration::from_secs(120);
const IDLE: Duration = Duration::from_secs(60 * 60 * 24 * 365);
/// Packages whose installer Vigil opened (id → when), so the version change
/// that follows isn't reported as made outside Vigil.
const OPENED_FILE: &str = "opened-installers.json";
/// An installer opened longer ago than this no longer explains a change.
const OPENED_FOR_MS: u64 = 7 * 24 * 3600 * 1000;

const INSTALLER_EXTENSIONS: &[&str] = &["exe", "msi", "msix", "msixbundle", "appx", "appxbundle"];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct BackgroundCheck {
    pub enabled: bool,
    pub interval_minutes: u32,
    pub notify: bool,
}

impl Default for BackgroundCheck {
    fn default() -> Self {
        Self {
            enabled: true,
            interval_minutes: 360,
            notify: true,
        }
    }
}

impl BackgroundCheck {
    fn interval(&self) -> Duration {
        Duration::from_secs(u64::from(self.interval_minutes.max(15)) * 60)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct SoftwareSettings {
    pub policies: Policies,
    /// Package managers turned off by the user (absent = on).
    pub sources: BTreeMap<String, bool>,
    pub download_dir: Option<String>,
    pub background: BackgroundCheck,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Scan {
    pub apps: Vec<ScannedApp>,
    pub errors: Vec<SourceError>,
    pub refreshed_ms: u64,
}

enum Msg {
    Now,
    Reconfigure,
}

pub struct SoftwareState {
    dir: Option<PathBuf>,
    settings: Mutex<SoftwareSettings>,
    cache: Mutex<Option<Scan>>,
    scanning: Mutex<bool>,
    icons: Mutex<Option<Vec<IconEntry>>>,
    tx: Mutex<Option<Sender<Msg>>>,
    opened: Mutex<BTreeMap<String, u64>>,
    /// Updates worth offering (rules applied), for the tray tooltip.
    pub update_count: AtomicU32,
}

impl SoftwareState {
    /// The package of the last scan whose name matches an installed program
    /// (winget lists programs under their "DisplayName"), for identity cards.
    pub fn find_package(&self, name: &str) -> Option<software::Package> {
        let cache = self.cache.lock().ok()?;
        let apps = &cache.as_ref()?.apps;
        let n = name.trim().to_lowercase();
        apps.iter()
            .map(|a| &a.package)
            .find(|p| p.name.to_lowercase() == n)
            .or_else(|| {
                apps.iter().map(|a| &a.package).find(|p| {
                    let pn = p.name.to_lowercase();
                    pn.len() >= 6 && (n.starts_with(&pn) || pn.starts_with(&n))
                })
            })
            .cloned()
    }

    pub fn load(app: &Ctx) -> Self {
        let dir = app.path().app_data_dir().ok();
        let read = |name: &str| {
            dir.as_ref()
                .and_then(|d| std::fs::read_to_string(d.join(name)).ok())
        };
        let settings = read(SETTINGS_FILE)
            .and_then(|s| serde_json::from_str(&s).ok())
            .or_else(|| import_ressac(dir.as_deref()))
            .unwrap_or_default();
        let cache: Option<Scan> = read(CACHE_FILE).and_then(|s| serde_json::from_str(&s).ok());
        let count = cache
            .as_ref()
            .map(|c| count_updates(&c.apps, &settings.policies))
            .unwrap_or(0);
        let opened: BTreeMap<String, u64> = read(OPENED_FILE)
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Self {
            dir,
            settings: Mutex::new(settings),
            cache: Mutex::new(cache),
            scanning: Mutex::new(false),
            icons: Mutex::new(None),
            tx: Mutex::new(None),
            opened: Mutex::new(opened),
            update_count: AtomicU32::new(count),
        }
    }

    /// Remembers that Vigil opened this package's installer.
    fn note_opened(&self, id: &str) {
        if let Ok(mut opened) = self.opened.lock() {
            let now = now_ms();
            opened.retain(|_, at| now.saturating_sub(*at) < OPENED_FOR_MS);
            opened.insert(id.to_owned(), now);
            self.write(OPENED_FILE, &*opened);
        }
    }

    /// Was this package's installer opened by Vigil lately? Forgets it.
    fn take_opened(&self, id: &str) -> bool {
        let Ok(mut opened) = self.opened.lock() else {
            return false;
        };
        let recent = opened
            .remove(id)
            .is_some_and(|at| now_ms().saturating_sub(at) < OPENED_FOR_MS);
        self.write(OPENED_FILE, &*opened);
        recent
    }

    fn write(&self, name: &str, value: &impl Serialize) {
        let Some(dir) = &self.dir else { return };
        let _ = std::fs::create_dir_all(dir);
        if let Ok(json) = serde_json::to_string_pretty(value) {
            // Write-then-rename, so a crash never leaves a half-written file.
            let tmp = dir.join(format!("{name}.tmp"));
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(&tmp, dir.join(name));
            }
        }
    }

    pub fn settings(&self) -> SoftwareSettings {
        self.settings.lock().map(|s| s.clone()).unwrap_or_default()
    }

    fn save_settings(&self, settings: SoftwareSettings) {
        self.write(SETTINGS_FILE, &settings);
        if let Ok(mut s) = self.settings.lock() {
            *s = settings;
        }
    }
}

/// First run of the merged app: bring over Ressac's rules and settings.
fn import_ressac(vigil_dir: Option<&Path>) -> Option<SoftwareSettings> {
    let ressac = vigil_dir?
        .parent()?
        .join("fr.sylvain.ressac")
        .join("settings.json");
    let raw: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(ressac).ok()?).ok()?;
    let mut s = SoftwareSettings::default();
    if let Some(p) = raw
        .get("policies")
        .and_then(|v| serde_json::from_value::<Policies>(v.clone()).ok())
    {
        s.policies = p;
    }
    if let Some(src) = raw
        .get("sources")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
    {
        s.sources = src;
    }
    s.download_dir = raw
        .get("downloadDir")
        .and_then(|v| v.as_str())
        .map(str::to_owned);
    if let Some(bg) = raw.get("background") {
        s.background.enabled = bg.get("enabled").and_then(|v| v.as_bool()).unwrap_or(true);
        s.background.notify = bg.get("notify").and_then(|v| v.as_bool()).unwrap_or(true);
        if let Some(m) = bg.get("intervalMinutes").and_then(|v| v.as_u64()) {
            s.background.interval_minutes = m as u32;
        }
    }
    Some(s)
}

/// Updates worth offering (rules applied), from the last scan: name,
/// installed version, available version.
pub fn pending_updates(app: &Ctx) -> Vec<(String, Option<String>, Option<String>)> {
    let state = app.state::<SoftwareState>();
    let policies = state
        .settings
        .lock()
        .map(|s| s.policies.clone())
        .unwrap_or_default();
    state
        .cache
        .lock()
        .ok()
        .and_then(|c| {
            c.as_ref().map(|scan| {
                scan.apps
                    .iter()
                    .filter(|a| policy::wants_update(a, policies.get(&a.package.key())))
                    .map(|a| {
                        (
                            a.package.name.clone(),
                            a.package.installed_version.clone(),
                            a.package.available_version.clone(),
                        )
                    })
                    .collect()
            })
        })
        .unwrap_or_default()
}

fn count_updates(apps: &[ScannedApp], policies: &Policies) -> u32 {
    apps.iter()
        .filter(|a| policy::wants_update(a, policies.get(&a.package.key())))
        .count() as u32
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
}

/// Runs a full scan of all active sources and stores it.
fn scan_and_store(app: &Ctx, announce: bool) -> Result<Scan, String> {
    let state = app.state::<SoftwareState>();
    {
        let mut scanning = state.scanning.lock().map_err(|e| e.to_string())?;
        if *scanning {
            return Err(tr!(
                "A check is already running.",
                "Une vérification est déjà en cours."
            )
            .into());
        }
        *scanning = true;
    }
    let settings = state.settings();
    let active = software::active(&settings.sources);
    let none_active = active.is_empty();
    let outcome = software::scan(&active);
    if let Ok(mut s) = state.scanning.lock() {
        *s = false;
    }

    // Every source failed: keep the previous list rather than show nothing.
    if !none_active && outcome.apps.is_empty() && !outcome.errors.is_empty() {
        return Err(outcome
            .errors
            .iter()
            .map(|e| e.message.clone())
            .collect::<Vec<_>>()
            .join(" "));
    }
    let scan = Scan {
        apps: outcome.apps,
        errors: outcome.errors,
        refreshed_ms: now_ms(),
    };
    state.write(CACHE_FILE, &scan);
    state.update_count.store(
        count_updates(&scan.apps, &settings.policies),
        Ordering::Relaxed,
    );
    let previous = state
        .cache
        .lock()
        .ok()
        .and_then(|mut c| c.replace(scan.clone()));
    if let Some(previous) = previous {
        report_changes(app, &previous, &scan);
    }
    let _ = app.emit("software-scan", &scan);
    if announce && settings.background.notify {
        announce_new(app, &scan.apps, &settings.policies);
    }
    Ok(scan)
}

/// After a successful update, the stored scan shows the new version right
/// away (on disk too), so leaving the Updates view and coming back, or
/// restarting Vigil, doesn't list the app again until the next check.
fn mark_updated(app: &Ctx, manager: &str, id: &str, version: Option<&str>) {
    let state = app.state::<SoftwareState>();
    let Some(scan) = state.cache.lock().ok().and_then(|mut c| {
        let scan = c.as_mut()?;
        let entry = scan
            .apps
            .iter_mut()
            .find(|a| a.package.manager == manager && a.package.id == id)?;
        let pkg = &mut entry.package;
        let installed = version
            .map(str::to_owned)
            .or_else(|| pkg.available_version.clone());
        // A specific older version: a newer one may still be available.
        entry.has_update = match (&installed, &pkg.available_version) {
            (Some(now), Some(latest)) => {
                policy::compare_versions(latest, now) == std::cmp::Ordering::Greater
            }
            _ => false,
        };
        if installed.is_some() {
            pkg.installed_version = installed;
        }
        if !entry.has_update {
            pkg.available_version = None;
        }
        Some(scan.clone())
    }) else {
        return;
    };
    state.write(CACHE_FILE, &scan);
    state.update_count.store(
        count_updates(&scan.apps, &state.settings().policies),
        Ordering::Relaxed,
    );
    let _ = app.emit("software-scan", &scan);
}

/// Puts in Activity what changed since the last check: apps updated,
/// installed or uninstalled. Vigil's own updates are already in the stored
/// scan, so what is left was done elsewhere — except installers Vigil opened,
/// which the user finished.
fn report_changes(app: &Ctx, before: &Scan, after: &Scan) {
    let state = app.state::<SoftwareState>();
    let diff = changes::diff(&before.apps, &before.errors, &after.apps, &after.errors);
    if diff.is_empty() {
        return;
    }
    let (finished, updated): (Vec<_>, Vec<_>) = diff
        .versions
        .into_iter()
        .partition(|c| state.take_opened(&c.id));
    let (finished_installs, installed): (Vec<_>, Vec<_>) = diff
        .installed
        .into_iter()
        .partition(|a| state.take_opened(&a.id));

    for c in &finished {
        crate::activity::record_software_action(
            app,
            EventLevel::Success,
            tr!(
                format!("Finished updating {}", c.name),
                format!("Mise à jour de {} terminée", c.name)
            ),
            tr!(
                format!(
                    "{} → {}, with the installer opened from Vigil.",
                    c.from, c.to
                ),
                format!(
                    "{} → {}, avec le programme d'installation ouvert depuis Vigil.",
                    c.from, c.to
                )
            ),
        );
    }
    for a in &finished_installs {
        crate::activity::record_software_action(
            app,
            EventLevel::Success,
            tr!(
                format!("Finished installing {}", a.name),
                format!("Installation de {} terminée", a.name)
            ),
            tr!(
                "With the installer opened from Vigil.",
                "Avec le programme d'installation ouvert depuis Vigil."
            )
            .to_owned(),
        );
    }

    let why = external_note();
    let version = |a: &changes::AppRef| {
        a.version
            .as_deref()
            .map(|v| format!(" {v}"))
            .unwrap_or_default()
    };
    let unknown = tr!(" unknown", " inconnue");

    if !updated.is_empty() {
        let line = |c: &changes::VersionChange| {
            let older = if c.newer {
                ""
            } else {
                tr!(" (older version)", " (version plus ancienne)")
            };
            tr!(
                format!("{}: {} → {}{older}", c.name, c.from, c.to),
                format!("{}\u{202f}: {} → {}{older}", c.name, c.from, c.to)
            )
        };
        let (title, detail) = if let [c] = updated.as_slice() {
            (
                if c.newer {
                    tr!(
                        format!("{} was updated to {}", c.name, c.to),
                        format!("{} a été mis à jour en version {}", c.name, c.to)
                    )
                } else {
                    tr!(
                        format!("{} went back to version {}", c.name, c.to),
                        format!("{} est revenu à la version {}", c.name, c.to)
                    )
                },
                tr!(
                    format!("Was {}.", c.from),
                    format!("Version précédente\u{202f}: {}.", c.from)
                ),
            )
        } else {
            (
                tr!(
                    format!("{} apps were updated", updated.len()),
                    format!("{} applications ont été mises à jour", updated.len())
                ),
                listing(
                    updated.iter().map(|c| c.name.as_str()),
                    updated.iter().map(line),
                ),
            )
        };
        record_software(app, title, format!("{detail}\n\n{why}"));
    }
    if !installed.is_empty() {
        let (title, detail) = if let [a] = installed.as_slice() {
            (
                tr!(
                    format!("{} was installed", a.name),
                    format!("{} a été installé", a.name)
                ),
                format!(
                    "Version{}{}.",
                    if version(a).is_empty() {
                        unknown.to_owned()
                    } else {
                        version(a)
                    },
                    a.publisher
                        .as_deref()
                        .map(|p| tr!(format!(", by {p}"), format!(", par {p}")))
                        .unwrap_or_default()
                ),
            )
        } else {
            (
                tr!(
                    format!("{} apps were installed", installed.len()),
                    format!("{} applications ont été installées", installed.len())
                ),
                listing(
                    installed.iter().map(|a| a.name.as_str()),
                    installed
                        .iter()
                        .map(|a| format!("{}{}", a.name, version(a))),
                ),
            )
        };
        record_software(app, title, format!("{detail}\n\n{why}"));
    }
    if !diff.removed.is_empty() {
        let removed = &diff.removed;
        let (title, detail) = if let [a] = removed.as_slice() {
            let v = if version(a).is_empty() {
                unknown.to_owned()
            } else {
                version(a)
            };
            (
                tr!(
                    format!("{} was uninstalled", a.name),
                    format!("{} a été désinstallé", a.name)
                ),
                tr!(
                    format!("It was on version{v}."),
                    format!("Il était en version{v}.")
                ),
            )
        } else {
            (
                tr!(
                    format!("{} apps were uninstalled", removed.len()),
                    format!("{} applications ont été désinstallées", removed.len())
                ),
                listing(
                    removed.iter().map(|a| a.name.as_str()),
                    removed.iter().map(|a| format!("{}{}", a.name, version(a))),
                ),
            )
        };
        record_software(app, title, format!("{detail}\n\n{why}"));
    }
}

/// The last paragraph of a change Vigil noticed but didn't make (an update,
/// an install, an uninstall), in the current language.
pub fn external_note() -> &'static str {
    tr!(
        "Done without Vigil: by the app itself, Windows Update, the Microsoft Store, an administrator, an installer or another tool.",
        "Fait sans Vigil\u{202f}: par l'application elle-même, Windows Update, le Microsoft Store, un administrateur, un programme d'installation ou un autre outil."
    )
}

/// Splits an event's body into the text and whether it was done without
/// Vigil (its last paragraph is [`external_note`], in either language: the
/// journal keeps the language the event was written in).
pub fn split_external(body: &str) -> (&str, bool) {
    match body.rsplit_once("\n\n") {
        Some((rest, last))
            if last.starts_with("Done without Vigil") || last.starts_with("Fait sans Vigil") =>
        {
            (rest, true)
        }
        _ => (body, false),
    }
}

/// "A, B, C…" then one line per app (at most 12).
fn listing<'a>(
    names: impl Iterator<Item = &'a str>,
    lines: impl Iterator<Item = String>,
) -> String {
    let names: Vec<&str> = names.collect();
    let mut head = names.iter().take(3).copied().collect::<Vec<_>>().join(", ");
    if names.len() > 3 {
        head.push('…');
    }
    let mut lines: Vec<String> = lines.collect();
    if lines.len() > 12 {
        let more = lines.len() - 12;
        lines.truncate(12);
        lines.push(tr!(
            format!("…and {more} more"),
            format!("…et {more} de plus")
        ));
    }
    format!("{head}\n\n{}", lines.join("\n"))
}

fn record_software(app: &Ctx, title: String, body: String) {
    crate::activity::record(
        app,
        vigil_core::journal::Event {
            id: 0,
            at_ms: now_ms(),
            kind: EventKind::Updates,
            level: EventLevel::Info,
            title,
            body,
            subject: Some("updates".into()),
            read: false,
            topic: None,
            quiet: false,
        },
    );
}

/// Adds an Activity event (and so a notification) for updates not seen before.
fn announce_new(app: &Ctx, apps: &[ScannedApp], policies: &Policies) {
    let state = app.state::<SoftwareState>();
    let current: BTreeMap<String, String> = apps
        .iter()
        .filter(|a| policy::wants_update(a, policies.get(&a.package.key())))
        .map(|a| {
            (
                a.package.key(),
                a.package
                    .available_version
                    .clone()
                    .unwrap_or_else(|| "?".into()),
            )
        })
        .collect();
    let path = state.dir.as_ref().map(|d| d.join(NOTIFIED_FILE));
    let raw = path.as_ref().and_then(|p| std::fs::read_to_string(p).ok());
    let first_run = raw.is_none();
    let previous: BTreeMap<String, String> = raw
        .and_then(|r| serde_json::from_str(&r).ok())
        .unwrap_or_default();
    state.write(NOTIFIED_FILE, &current);
    if first_run {
        return; // don't announce everything on the very first check
    }
    let fresh: Vec<&ScannedApp> = apps
        .iter()
        .filter(|a| {
            current.contains_key(&a.package.key())
                && previous.get(&a.package.key()) != current.get(&a.package.key())
        })
        .collect();
    if fresh.is_empty() {
        return;
    }
    let names: Vec<String> = fresh
        .iter()
        .take(3)
        .map(|a| a.package.name.clone())
        .collect();
    let more = fresh.len().saturating_sub(names.len());
    let mut body = names.join(", ");
    if more > 0 {
        body.push_str(&tr!(
            format!(" and {more} more"),
            format!(" et {more} de plus")
        ));
    }
    body.push_str(tr!(
        "\n\nOpen Updates in Vigil to install them.",
        "\n\nOuvrez Mises à jour dans Vigil pour les installer."
    ));
    crate::activity::record(
        app,
        vigil_core::journal::Event {
            id: 0,
            at_ms: now_ms(),
            kind: EventKind::Updates,
            level: EventLevel::Info,
            title: if fresh.len() == 1 {
                tr!(
                    "1 new update available".to_owned(),
                    "1 nouvelle mise à jour disponible".to_owned()
                )
            } else {
                tr!(
                    format!("{} new updates available", fresh.len()),
                    format!("{} nouvelles mises à jour disponibles", fresh.len())
                )
            },
            body,
            subject: Some("updates".into()),
            read: false,
            topic: None,
            quiet: false,
        },
    );
}

/// Starts the background check thread.
pub fn start_watcher(app: &Ctx) {
    let (tx, rx) = mpsc::channel();
    if let Ok(mut t) = app.state::<SoftwareState>().tx.lock() {
        *t = Some(tx);
    }
    let app = app.clone();
    let _ = std::thread::Builder::new()
        .name("vigil-updates".into())
        .spawn(move || watch(app, rx));
}

fn watch(app: Ctx, rx: Receiver<Msg>) {
    let state = app.state::<SoftwareState>();
    let mut cfg = state.settings().background;
    let mut next = Instant::now() + if cfg.enabled { STARTUP_DELAY } else { IDLE };
    loop {
        match rx.recv_timeout(next.saturating_duration_since(Instant::now())) {
            Ok(Msg::Now) => {
                let _ = scan_and_store(&app, true);
                next = Instant::now() + if cfg.enabled { cfg.interval() } else { IDLE };
            }
            Ok(Msg::Reconfigure) => {
                let new = state.settings().background;
                if new.enabled && !cfg.enabled {
                    next = Instant::now() + Duration::from_secs(5);
                } else if !new.enabled {
                    next = Instant::now() + IDLE;
                } else if new.interval_minutes != cfg.interval_minutes {
                    next = Instant::now() + new.interval();
                }
                cfg = new;
            }
            Err(RecvTimeoutError::Timeout) => {
                if cfg.enabled {
                    let _ = scan_and_store(&app, true);
                }
                next = Instant::now() + if cfg.enabled { cfg.interval() } else { IDLE };
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}

fn send(app: &Ctx, msg: Msg) {
    if let Some(tx) = app
        .state::<SoftwareState>()
        .tx
        .lock()
        .ok()
        .and_then(|t| t.clone())
    {
        let _ = tx.send(msg);
    }
}

// ---------- commands ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SoftwareView {
    pub scan: Option<Scan>,
    pub settings: SoftwareSettings,
    pub sources: Vec<SourceInfo>,
    pub scanning: bool,
    pub download_dir: String,
}

pub async fn software_state(app: Ctx) -> Result<SoftwareView, String> {
    let sources = crate::rt::spawn_blocking(software::describe)
        .await
        .map_err(|e| e.to_string())?;
    let state = app.state::<SoftwareState>();
    let settings = state.settings();
    Ok(SoftwareView {
        scan: state.cache.lock().ok().and_then(|c| c.clone()),
        download_dir: settings
            .download_dir
            .clone()
            .unwrap_or_else(default_download_dir),
        settings,
        sources,
        scanning: state.scanning.lock().map(|s| *s).unwrap_or(false),
    })
}

pub async fn software_scan(app: Ctx) -> Result<Scan, String> {
    crate::rt::spawn_blocking(move || scan_and_store(&app, false))
        .await
        .map_err(|e| e.to_string())?
}

pub async fn software_details(manager: String, id: String) -> Result<Vec<DetailField>, String> {
    crate::rt::spawn_blocking(move || {
        software::by_id(&manager)
            .ok_or_else(|| unknown_manager(&manager))?
            .details(&id)
    })
    .await
    .map_err(|e| e.to_string())?
}

pub async fn software_versions(manager: String, id: String) -> Result<Vec<String>, String> {
    crate::rt::spawn_blocking(move || {
        software::by_id(&manager)
            .ok_or_else(|| unknown_manager(&manager))?
            .versions(&id)
    })
    .await
    .map_err(|e| e.to_string())?
}

fn unknown_manager(manager: &str) -> String {
    tr!(
        format!("Unknown package manager: {manager}"),
        format!("Gestionnaire de paquets inconnu\u{202f}: {manager}")
    )
}

/// Throttles progress lines to ~10 per second.
fn throttled(channel: Channel<String>) -> impl FnMut(&str) {
    let mut last = Instant::now() - Duration::from_secs(1);
    move |line: &str| {
        if last.elapsed() >= Duration::from_millis(100) {
            last = Instant::now();
            let _ = channel.send(line.to_owned());
        }
    }
}

pub async fn software_upgrade(
    manager: String,
    id: String,
    name: String,
    version: Option<String>,
    on_progress: Channel<String>,
    app: Ctx,
) -> Result<bool, String> {
    let (m, i, v) = (manager.clone(), id.clone(), version.clone());
    note_install(&name);
    let result = crate::rt::spawn_blocking(move || {
        let source = software::by_id(&m).ok_or_else(|| unknown_manager(&m))?;
        let mut progress = throttled(on_progress);
        source.upgrade(&i, v.as_deref(), &mut |line| progress(line))
    })
    .await
    .map_err(|e| e.to_string())?;
    // Again at the end: the window to watch starts when the installer is done.
    note_install(&name);
    if matches!(result, Ok(true)) {
        mark_updated(&app, &manager, &id, version.as_deref());
    }
    match &result {
        Ok(true) => crate::activity::record_software_action(
            &app,
            EventLevel::Success,
            tr!(format!("Updated {name}"), format!("Mise à jour de {name} effectuée")),
            match version {
                Some(v) => tr!(format!("Now on version {v}."), format!("Désormais en version {v}.")),
                None => tr!("Now on the latest version.", "Désormais à la dernière version.").into(),
            },
        ),
        Ok(false) => crate::activity::record_software_action(
            &app,
            EventLevel::Warning,
            couldnt_update(&name),
            tr!(
                "The installer reported a failure. Close the app and try again, or install it interactively.",
                "Le programme d'installation a signalé un échec. Fermez l'application et réessayez, ou installez-la avec l'assistant d'installation."
            )
            .to_owned(),
        ),
        Err(e) => crate::activity::record_software_action(&app, EventLevel::Warning, couldnt_update(&name), e.clone()),
    }
    result
}

fn couldnt_update(name: &str) -> String {
    tr!(
        format!("Couldn't update {name}"),
        format!("Échec de la mise à jour de {name}")
    )
}

fn download_args<'a>(id: &'a str, version: Option<&'a str>, dir: &'a str) -> Vec<&'a str> {
    let mut args = vec!["download", "--id", id, "--exact"];
    if let Some(v) = version {
        args.extend_from_slice(&["--version", v]);
    }
    args.extend_from_slice(&[
        "--download-directory",
        dir,
        "--accept-package-agreements",
        "--accept-source-agreements",
        "--disable-interactivity",
    ]);
    args
}

/// Folder name for an app's installers: `Mozilla.Firefox` stays as is.
fn safe_name(id: &str) -> String {
    id.chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '.' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Downloads an app's installer into its own folder of the download folder.
fn download_into(
    base: &str,
    id: &str,
    version: Option<&str>,
    progress: &mut dyn FnMut(&str),
) -> Result<PathBuf, String> {
    let dir = Path::new(base).join(safe_name(id));
    std::fs::create_dir_all(&dir).map_err(|e| {
        let dir = dir.display();
        tr!(
            format!("Could not create {dir}: {e}"),
            format!("Impossible de créer {dir}\u{202f}: {e}")
        )
    })?;
    let dir_s = dir.to_string_lossy().into_owned();
    if !proc::stream("winget", &download_args(id, version, &dir_s), &mut |l| {
        progress(l)
    })? {
        return Err(tr!(
            "winget could not download the installer.",
            "winget n'a pas pu télécharger le programme d'installation."
        )
        .into());
    }
    Ok(dir)
}

/// The installer of `version` (or the newest one) already in the app's folder.
/// winget names files `<Name>_<Version>_<Scope>_<Arch>_<Type>.<ext>`.
fn downloaded_installer(base: &str, id: &str, version: Option<&str>) -> Option<PathBuf> {
    let dir = Path::new(base).join(safe_name(id));
    let mut found = installers_in(&dir, 3);
    found.sort_by_key(|f| std::cmp::Reverse(f.modified_ms));
    found
        .into_iter()
        .find(|f| version.is_none_or(|v| f.name.contains(&format!("_{v}_"))))
        .map(|f| PathBuf::from(f.path))
}

pub async fn software_download(
    id: String,
    version: Option<String>,
    on_progress: Channel<String>,
    app: Ctx,
) -> Result<String, String> {
    let base = download_dir(&app);
    crate::rt::spawn_blocking(move || {
        let mut progress = throttled(on_progress);
        let dir = download_into(&base, &id, version.as_deref(), &mut |l| progress(l))?;
        Ok(dir.to_string_lossy().into_owned())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// For installers without a silent mode: opens the installer (downloading it
/// first unless that version is already there) so the user goes through its
/// own wizard, like a double-click.
pub async fn software_install_interactive(
    id: String,
    name: Option<String>,
    version: Option<String>,
    on_progress: Channel<String>,
    app: Ctx,
) -> Result<(), String> {
    let base = download_dir(&app);
    let installer = crate::rt::spawn_blocking({
        let (id, version) = (id.clone(), version.clone());
        move || {
            if let Some(found) = downloaded_installer(&base, &id, version.as_deref()) {
                let _ = on_progress.send(
                    tr!(
                        "Using the installer downloaded earlier.",
                        "Utilisation du programme d'installation déjà téléchargé."
                    )
                    .into(),
                );
                return open_installer(&found).map(|_| found);
            }
            let mut progress = throttled(on_progress.clone());
            let dir = download_into(&base, &id, version.as_deref(), &mut |l| progress(l))?;
            let found = find_installer(&dir, 3).ok_or_else(|| {
                tr!(
                    "Downloaded, but no installer was found.",
                    "Téléchargé, mais aucun programme d'installation n'a été trouvé."
                )
                .to_owned()
            })?;
            open_installer(&found)?;
            let _ = on_progress.send(
                tr!(
                    "Installer opened — finish the installation in its window.",
                    "Programme d'installation ouvert — terminez l'installation dans sa fenêtre."
                )
                .into(),
            );
            Ok(found)
        }
    })
    .await
    .map_err(|e| e.to_string())??;
    app.state::<SoftwareState>().note_opened(&id);
    let label = name.unwrap_or(id);
    crate::activity::record_software_action(
        &app,
        EventLevel::Info,
        tr!(
            format!("Opened the installer for {label}"),
            format!("Programme d'installation de {label} ouvert")
        ),
        finish_hint(
            &installer
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
        ),
    );
    Ok(())
}

fn finish_hint(file: &str) -> String {
    tr!(
        format!("{file} — finish in its window, then press “Check now” in Updates."),
        format!(
            "{file} — terminez dans sa fenêtre, puis appuyez sur «\u{a0}Vérifier maintenant\u{a0}» dans Mises à jour."
        )
    )
}

fn open_installer(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    let started = proc::command("explorer", &[]).arg(path).spawn().map(|_| ());
    #[cfg(not(windows))]
    let started = open::that_detached(path);
    started.map_err(|e| {
        tr!(
            format!("Could not open the installer: {e}"),
            format!("Impossible d'ouvrir le programme d'installation\u{202f}: {e}")
        )
    })
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct InstallerFile {
    /// Package id (the folder it is in), when it was downloaded by Vigil.
    pub id: Option<String>,
    pub name: String,
    pub path: String,
    pub bytes: u64,
    pub modified_ms: u64,
}

fn installers_in(dir: &Path, depth: u8) -> Vec<InstallerFile> {
    let mut out = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), depth)];
    while let Some((d, depth)) = stack.pop() {
        for entry in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                if depth > 0 {
                    stack.push((path, depth - 1));
                }
                continue;
            }
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_lowercase())
                .unwrap_or_default();
            if !INSTALLER_EXTENSIONS.contains(&ext.as_str()) {
                continue;
            }
            let meta = entry.metadata().ok();
            out.push(InstallerFile {
                id: None,
                name: entry.file_name().to_string_lossy().into_owned(),
                path: path.to_string_lossy().into_owned(),
                bytes: meta.as_ref().map_or(0, |m| m.len()),
                modified_ms: meta
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_millis() as u64),
            });
        }
    }
    out
}

/// Installers in the download folder, newest first.
pub fn software_installers(app: Ctx) -> Vec<InstallerFile> {
    let base = PathBuf::from(download_dir(&app));
    let mut list = installers_in(&base, 3);
    for f in &mut list {
        // `<base>/<package id>/…`: the first folder names the package.
        f.id = Path::new(&f.path)
            .strip_prefix(&base)
            .ok()
            .and_then(|rest| rest.components().next())
            .filter(|_| Path::new(&f.path).parent() != Some(base.as_path()))
            .map(|c| {
                c.as_os_str()
                    .to_string_lossy()
                    .trim_end_matches("-interactive")
                    .to_owned()
            });
    }
    list.sort_by_key(|f| std::cmp::Reverse(f.modified_ms));
    list
}

/// Opens an installer from the download folder (and only from there).
pub fn software_run_installer(path: String, app: Ctx) -> Result<(), String> {
    let base = Path::new(&download_dir(&app)).canonicalize().map_err(|_| {
        tr!(
            "The download folder doesn't exist.",
            "Le dossier de téléchargement n'existe pas."
        )
        .to_owned()
    })?;
    let file = Path::new(&path).canonicalize().map_err(|_| {
        tr!(
            "This installer no longer exists.",
            "Ce programme d'installation n'existe plus."
        )
        .to_owned()
    })?;
    let ext = file
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_lowercase())
        .unwrap_or_default();
    if !file.starts_with(&base) || !INSTALLER_EXTENSIONS.contains(&ext.as_str()) {
        return Err(tr!(
            "Vigil only opens installers from its download folder.",
            "Vigil n'ouvre que les programmes d'installation de son dossier de téléchargement."
        )
        .into());
    }
    open_installer(&file)?;
    // `<download folder>/<package id>/…`: remember which package it updates.
    if let Some(id) = file
        .strip_prefix(&base)
        .ok()
        .filter(|rest| rest.components().count() > 1)
        .and_then(|rest| rest.components().next())
    {
        let id = id.as_os_str().to_string_lossy();
        app.state::<SoftwareState>()
            .note_opened(id.trim_end_matches("-interactive"));
    }
    crate::activity::record_software_action(
        &app,
        EventLevel::Info,
        tr!(
            "Opened a downloaded installer",
            "Programme d'installation téléchargé ouvert"
        )
        .to_owned(),
        finish_hint(
            &file
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
        ),
    );
    Ok(())
}

fn find_installer(dir: &Path, depth: u8) -> Option<PathBuf> {
    let mut best: Option<(u64, PathBuf)> = None;
    let mut stack = vec![(dir.to_path_buf(), depth)];
    while let Some((d, depth)) = stack.pop() {
        for entry in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                if depth > 0 {
                    stack.push((path, depth - 1));
                }
                continue;
            }
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_lowercase())
                .unwrap_or_default();
            if INSTALLER_EXTENSIONS.contains(&ext.as_str()) {
                let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                if best.as_ref().is_none_or(|(s, _)| size > *s) {
                    best = Some((size, path));
                }
            }
        }
    }
    best.map(|(_, p)| p)
}

pub fn software_set_policy(key: String, policy: Option<Policy>, app: Ctx) {
    let state = app.state::<SoftwareState>();
    let mut s = state.settings();
    match policy {
        Some(Policy::Latest) | None => {
            s.policies.remove(&key);
        }
        Some(p) => {
            s.policies.insert(key, p);
        }
    }
    let count = state
        .cache
        .lock()
        .ok()
        .and_then(|c| c.as_ref().map(|c| count_updates(&c.apps, &s.policies)));
    if let Some(count) = count {
        state.update_count.store(count, Ordering::Relaxed);
    }
    state.save_settings(s);
}

pub fn software_set_sources(sources: BTreeMap<String, bool>, state: &SoftwareState) {
    let mut s = state.settings();
    s.sources = sources;
    state.save_settings(s);
}

pub fn software_set_background(background: BackgroundCheck, app: Ctx) {
    let state = app.state::<SoftwareState>();
    let mut s = state.settings();
    s.background = background;
    state.save_settings(s);
    send(&app, Msg::Reconfigure);
}

pub fn software_check_now(app: Ctx) {
    send(&app, Msg::Now);
}

// ---------- download folder ----------

fn default_download_dir() -> String {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_else(|_| ".".into());
    Path::new(&home)
        .join("Downloads")
        .join("Vigil")
        .to_string_lossy()
        .into_owned()
}

fn download_dir(app: &Ctx) -> String {
    app.state::<SoftwareState>()
        .settings()
        .download_dir
        .unwrap_or_else(default_download_dir)
}

pub fn software_set_download_dir(dir: Option<String>, state: &SoftwareState) {
    let mut s = state.settings();
    s.download_dir = dir.filter(|d| !d.trim().is_empty());
    state.save_settings(s);
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct DirStats {
    pub path: String,
    pub exists: bool,
    pub files: u64,
    pub bytes: u64,
}

fn walk(dir: &Path) -> (u64, u64) {
    let (mut files, mut bytes) = (0, 0);
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(md) = e.path().symlink_metadata() else {
            continue;
        };
        if md.is_dir() {
            let (f, b) = walk(&e.path());
            files += f;
            bytes += b;
        } else if md.is_file() {
            files += 1;
            bytes += md.len();
        }
    }
    (files, bytes)
}

pub fn software_download_stats(app: Ctx) -> DirStats {
    let path = download_dir(&app);
    let p = Path::new(&path);
    let (files, bytes) = if p.is_dir() { walk(p) } else { (0, 0) };
    DirStats {
        exists: p.is_dir(),
        path,
        files,
        bytes,
    }
}

/// Empties the download folder. Refuses folders that are not dedicated to
/// installers (drive roots, the profile, Downloads/Desktop/Documents).
pub fn software_clean_downloads(app: Ctx) -> Result<u64, String> {
    let path = download_dir(&app);
    let canon = Path::new(&path).canonicalize().map_err(|_| {
        tr!(
            "The folder doesn't exist yet.",
            "Le dossier n'existe pas encore."
        )
        .to_owned()
    })?;
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .ok()
        .map(PathBuf::from);
    let protected: Vec<PathBuf> = home
        .iter()
        .flat_map(|h| {
            [
                h.clone(),
                h.join("Downloads"),
                h.join("Desktop"),
                h.join("Documents"),
            ]
        })
        .filter_map(|p| p.canonicalize().ok())
        .collect();
    if canon.components().count() < 4 || protected.contains(&canon) {
        return Err(tr!(
            "For safety, Vigil only empties a folder dedicated to installers. Choose a sub-folder.",
            "Par sécurité, Vigil ne vide qu'un dossier réservé aux programmes d'installation. Choisissez un sous-dossier."
        )
        .into());
    }
    let (_, freed) = walk(&canon);
    for e in std::fs::read_dir(&canon)
        .map_err(|e| e.to_string())?
        .flatten()
    {
        let p = e.path();
        let is_dir = p.symlink_metadata().map(|m| m.is_dir()).unwrap_or(false);
        let r = if is_dir {
            std::fs::remove_dir_all(&p)
        } else {
            std::fs::remove_file(&p)
        };
        r.map_err(|err| {
            let p = p.display();
            tr!(
                format!("Could not delete {p}: {err}"),
                format!("Impossible de supprimer {p}\u{202f}: {err}")
            )
        })?;
    }
    Ok(freed)
}

pub fn software_open_downloads(app: Ctx) -> Result<(), String> {
    let path = download_dir(&app);
    std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
    crate::storage::reveal_path(path)
}

/// Opens a product or publisher page (http/https only).
pub fn software_open_url(url: String) -> Result<(), String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err(tr!(
            "Only web links can be opened.",
            "Seuls les liens web peuvent être ouverts."
        )
        .into());
    }
    open::that_detached(url).map_err(|e| e.to_string())
}

// ---------- icons ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IconEntry {
    pub name: String,
    /// PNG as a data URL.
    pub url: String,
}

/// Official app icons from the registry (DisplayIcon), extracted once by
/// PowerShell and cached on disk; returned as data URLs.
pub async fn software_icons(app: Ctx) -> Result<Vec<IconEntry>, String> {
    if let Some(icons) = app
        .state::<SoftwareState>()
        .icons
        .lock()
        .ok()
        .and_then(|i| i.clone())
    {
        return Ok(icons);
    }
    let cache = app
        .path()
        .app_cache_dir()
        .map_err(|e| e.to_string())?
        .join("icons");
    let icons = crate::rt::spawn_blocking(move || extract_icons(&cache))
        .await
        .map_err(|e| e.to_string())?;
    if let Ok(mut i) = app.state::<SoftwareState>().icons.lock() {
        *i = Some(icons.clone());
    }
    Ok(icons)
}

#[cfg(windows)]
fn extract_icons(cache: &Path) -> Vec<IconEntry> {
    use std::io::Write;
    use std::process::Stdio;
    const SCRIPT: &str = include_str!("software_icons.ps1");
    let script = SCRIPT.replace(
        "__CACHE_DIR__",
        &cache.to_string_lossy().replace('\'', "''"),
    );
    let Ok(mut child) = proc::command(
        "powershell",
        &["-NoProfile", "-NonInteractive", "-Command", "-"],
    )
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .spawn() else {
        return Vec::new();
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(script.as_bytes());
    }
    let Ok(out) = child.wait_with_output() else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let json = match (text.find('['), text.rfind(']')) {
        (Some(a), Some(b)) if b >= a => &text[a..=b],
        _ => return Vec::new(),
    };
    #[derive(Deserialize)]
    struct Raw {
        name: String,
        path: String,
    }
    let raw: Vec<Raw> = serde_json::from_str(json).unwrap_or_default();
    raw.into_iter()
        .filter_map(|r| {
            let bytes = std::fs::read(&r.path).ok()?;
            Some(IconEntry {
                name: r.name,
                url: format!("data:image/png;base64,{}", base64(&bytes)),
            })
        })
        .collect()
}

#[cfg(not(windows))]
fn extract_icons(_cache: &Path) -> Vec<IconEntry> {
    Vec::new()
}

#[cfg_attr(not(windows), allow(dead_code))]
fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_base64() {
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"M"), "TQ==");
    }

    #[test]
    fn changes_made_without_vigil_are_recognised_in_both_languages() {
        let en = "Was 1.0.\n\nDone without Vigil: by the app itself, Windows Update…";
        assert_eq!(split_external(en), ("Was 1.0.", true));
        let fr = "A, B\n\nA : 1 → 2\n\nFait sans Vigil\u{202f}: par l'application elle-même…";
        assert_eq!(split_external(fr), ("A, B\n\nA : 1 → 2", true));
        assert_eq!(
            split_external("Updated by Vigil."),
            ("Updated by Vigil.", false)
        );
    }

    #[test]
    fn download_arguments() {
        let args = download_args("Mozilla.Firefox", Some("128.0"), "C:/dl");
        assert!(args.starts_with(&["download", "--id", "Mozilla.Firefox", "--exact"]));
        assert!(args.windows(2).any(|w| w == ["--version", "128.0"]));
    }

    #[test]
    fn imports_ressac_settings() {
        let root = std::env::temp_dir().join(format!("vigil-import-{}", std::process::id()));
        let ressac = root.join("fr.sylvain.ressac");
        std::fs::create_dir_all(&ressac).unwrap();
        std::fs::write(
            ressac.join("settings.json"),
            r#"{"policies":{"winget:Mozilla.Firefox":{"mode":"major","major":"128"}},"sources":{"choco":false},
                "downloadDir":"D:\\Installers","background":{"enabled":true,"intervalMinutes":120,"notify":false}}"#,
        )
        .unwrap();
        let s = import_ressac(Some(&root.join("app.vigil.monitor"))).unwrap();
        assert_eq!(
            s.policies["winget:Mozilla.Firefox"],
            Policy::Major {
                major: "128".into()
            }
        );
        assert!(!s.sources["choco"]);
        assert_eq!(s.download_dir.as_deref(), Some("D:\\Installers"));
        assert_eq!(
            (s.background.interval_minutes, s.background.notify),
            (120, false)
        );
        std::fs::remove_dir_all(&root).unwrap();
    }
}
