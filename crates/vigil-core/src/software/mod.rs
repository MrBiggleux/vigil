//! Installed software and updates, merged from the Ressac app.
//!
//! Package sources: the extension point for several package managers.
//!
//! Each manager (winget and Chocolatey today; Scoop, the Store or the registry
//! could follow) implements [`PackageSource`]. This module provides the trait,
//! the list of available sources and, above all, the MERGE: it decides that
//! winget's "Firefox" and Chocolatey's are the same software, and shows a
//! single line for it in the interface.
//!
//! Deliberately free of any Tauri dependency (progress goes through a closure):
//! the whole module is tested with a plain `cargo test`.

pub mod changes;
pub mod choco;
pub mod policy;
pub mod proc;
pub mod table;
pub mod winget;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Stable identifiers of the package managers. They appear in the keys of saved
/// settings (`manager:id`): **never rename them** without planning a migration
/// in `src/lib/settings.ts`.
pub const WINGET: &str = "winget";
pub const CHOCO: &str = "choco";

/// Sentinel for an error that belongs to no manager: the frontend then shows the
/// message as is, without a name in front.
pub const NO_SOURCE: &str = "*";

/// Order of priority for the manager that "owns" software known to several
/// sources. The first one found acts; the others are listed in `also_in`.
///
/// The list anticipates sources to come: any manager added to `all()` must
/// already have its place here (see `rank`).
pub const PRIORITY: &[&str] = &[WINGET, CHOCO, "scoop", "msstore", "registry"];

/// A software package as seen by one source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Package {
    pub name: String,
    pub id: String,
    /// Manager it comes from (`winget`, `choco`, …).
    pub manager: String,
    /// Installed version (winget's "Unknown" becomes `None`).
    pub installed_version: Option<String>,
    /// Available version, if there is an update.
    pub available_version: Option<String>,
    /// Sub-source given by the manager (winget: `winget`/`msstore`).
    pub source: Option<String>,
    /// Publisher, when the source knows it (the Windows registry gives it).
    pub publisher: Option<String>,
    /// Can Vigil start the update? False for inventory-only sources, such as
    /// the registry.
    pub can_upgrade: bool,
}

impl Package {
    /// Key that is unique across all sources.
    ///
    /// Essential since multi-source: `7zip.7zip` (winget) and `7zip.install`
    /// (Chocolatey) are two separate packages of the same software, and
    /// per-app settings must be able to tell them apart.
    pub fn key(&self) -> String {
        format!("{}:{}", self.manager, self.id)
    }
}

/// A detail field, with the label given by the manager (localised).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DetailField {
    pub label: String,
    pub value: String,
}

/// An app as shown in the interface, after merging.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScannedApp {
    #[serde(flatten)]
    pub package: Package,
    #[serde(rename = "hasUpdate")]
    pub has_update: bool,
    /// Other managers that know this same software.
    #[serde(rename = "alsoIn")]
    pub also_in: Vec<String>,
}

/// Failure of one source, reported without failing the whole scan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SourceError {
    pub manager: String,
    pub message: String,
}

/// Complete result of a scan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScanResult {
    pub apps: Vec<ScannedApp>,
    /// A broken source must not empty the list: the others are shown, and the
    /// one that failed is reported.
    pub errors: Vec<SourceError>,
}

/// Abstraction of a package manager.
pub trait PackageSource: Send + Sync {
    /// Stable identifier (see the constants above).
    fn id(&self) -> &'static str;

    /// Is the manager installed on this machine?
    fn is_available(&self) -> bool;

    /// All the apps it knows to be installed.
    fn installed(&self) -> Result<Vec<Package>, String>;

    /// Those for which a more recent version exists.
    fn upgradable(&self) -> Result<Vec<Package>, String>;

    /// Details of a package: localised label/value pairs.
    fn details(&self, _id: &str) -> Result<Vec<DetailField>, String> {
        Ok(Vec::new())
    }

    /// Published versions, from the most recent to the oldest. Empty when the
    /// manager cannot answer: the interface then hides the "stay on the major
    /// version" choice.
    fn versions(&self, _id: &str) -> Result<Vec<String>, String> {
        Ok(Vec::new())
    }

    /// Starts the update, relaying each output line to `on_line`.
    /// `version` targets a specific build (update paths).
    fn upgrade(
        &self,
        id: &str,
        version: Option<&str>,
        on_line: &mut dyn FnMut(&str),
    ) -> Result<bool, String>;
}

/// All known sources, available or not.
pub fn all() -> Vec<Box<dyn PackageSource>> {
    vec![Box::new(winget::WingetSource), Box::new(choco::ChocoSource)]
}

/// The sources that can really be queried: present on the machine AND not
/// turned off by the user (a missing entry means "on").
pub fn active(enabled: &BTreeMap<String, bool>) -> Vec<Box<dyn PackageSource>> {
    all()
        .into_iter()
        .filter(|s| *enabled.get(s.id()).unwrap_or(&true) && s.is_available())
        .collect()
}

/// State of each known source, for the Settings page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SourceInfo {
    pub id: &'static str,
    /// Is the manager installed on this machine?
    pub available: bool,
}

/// Inventory of the sources, detected or not: this is what allows saying
/// "Chocolatey is not installed" rather than showing a dead checkbox without an
/// explanation.
pub fn describe() -> Vec<SourceInfo> {
    all()
        .into_iter()
        .map(|s| SourceInfo {
            id: s.id(),
            available: s.is_available(),
        })
        .collect()
}

/// Finds a source by its identifier.
pub fn by_id(manager: &str) -> Option<Box<dyn PackageSource>> {
    all().into_iter().find(|s| s.id() == manager)
}

// ---------------------------------------------------------------------------
// Scan and merge
// ---------------------------------------------------------------------------

/// Queries all the given sources **in parallel** and merges.
///
/// Each source runs on its own thread: `winget list` alone already takes several
/// seconds, and running them one after the other would make the scan time grow
/// linearly with the number of installed managers.
pub fn scan(sources: &[Box<dyn PackageSource>]) -> ScanResult {
    let mut per_source: Vec<(String, Result<Vec<ScannedApp>, String>)> = Vec::new();

    std::thread::scope(|scope| {
        let handles: Vec<_> = sources
            .iter()
            .map(|s| {
                let source = s.as_ref();
                (
                    source.id().to_string(),
                    scope.spawn(move || scan_one(source)),
                )
            })
            .collect();

        for (id, handle) in handles {
            // Note: the release profile compiles with `panic = "abort"`, so a
            // panic in a source's thread takes the whole process down, and
            // this fallback only matters in debug and under `cargo test`.
            let result = handle.join().unwrap_or_else(|_| {
                Err(crate::tr!("the source crashed", "la source a planté").to_string())
            });
            per_source.push((id, result));
        }
    });

    let mut apps = Vec::new();
    let mut errors = Vec::new();
    for (manager, result) in per_source {
        match result {
            Ok(mut found) => apps.append(&mut found),
            Err(message) => errors.push(SourceError { manager, message }),
        }
    }

    // No source detected = no error reported, so an empty list that looks
    // exactly like "nothing installed". It has to be said: otherwise the watcher
    // would overwrite a valid cache and the tray would reset its counter, with
    // nothing to explain it to the user.
    if sources.is_empty() {
        errors.push(SourceError {
            // Sentinel: this error belongs to NO manager. Blaming winget would
            // be misleading, especially if winget is precisely the one the user
            // has just turned off.
            manager: NO_SOURCE.to_string(),
            message: crate::tr!(
                "No active source: no package manager was found on this \
                 computer, or all sources are turned off in settings.",
                "Aucune source active\u{202f}: aucun gestionnaire de paquets n'a été \
                 trouvé sur cet ordinateur, ou toutes les sources sont désactivées \
                 dans les réglages."
            )
            .to_string(),
        });
    }

    ScanResult {
        apps: dedupe(apps),
        errors,
    }
}

/// Queries ONE source and crosses its installed list with its updates.
fn scan_one(source: &dyn PackageSource) -> Result<Vec<ScannedApp>, String> {
    let installed = source.installed()?;
    let upgradable = source.upgradable()?;

    let mut apps: Vec<ScannedApp> = installed
        .into_iter()
        .map(|p| {
            let up = upgradable.iter().find(|u| u.id == p.id);
            ScannedApp {
                has_update: up.is_some(),
                package: Package {
                    // The "upgrade" command has the freshest information about the
                    // available version.
                    available_version: up
                        .and_then(|u| u.available_version.clone())
                        .or(p.available_version),
                    ..p
                },
                also_in: Vec::new(),
            }
        })
        .collect();

    // Rare but real case: reported by "upgrade" and missing from "list".
    for up in upgradable {
        if !apps.iter().any(|a| a.package.id == up.id) {
            apps.push(ScannedApp {
                package: up,
                has_update: true,
                also_in: Vec::new(),
            });
        }
    }

    Ok(apps)
}

/// Merges duplicates between managers, then sorts by name.
///
/// Two entries are only merged if they come from DIFFERENT managers, have the
/// same normalised name **and** the same installed version. These safeguards
/// are deliberately strict: a duplicate on screen is a cosmetic flaw, while a
/// wrong merge makes software DISAPPEAR from the list, and nobody notices what
/// is missing.
fn dedupe(apps: Vec<ScannedApp>) -> Vec<ScannedApp> {
    let mut kept: Vec<ScannedApp> = Vec::new();

    for app in apps {
        let norm = normalize_name(&app.package.name);
        // We look for an INDEX, not a mutable reference: `kept` must stay free
        // to borrow for the `push` of the "no equivalent found" branch.
        let existing = kept.iter().position(|k| {
            k.package.manager != app.package.manager
                && k.package.installed_version == app.package.installed_version
                && same_software(&normalize_name(&k.package.name), &norm)
        });

        let Some(i) = existing else {
            kept.push(app);
            continue;
        };

        let mut app = app;
        let winner = &mut kept[i];
        // An update seen by any source counts.
        winner.has_update |= app.has_update;
        // Takes over the managers already attached to the loser: with three
        // sources, forgetting them would make "also available" wrong.
        winner.also_in.append(&mut app.also_in);

        // The manager with the highest priority stays in charge; the other is
        // only mentioned.
        if rank(&app.package.manager) < rank(&winner.package.manager) {
            let loser = std::mem::replace(&mut winner.package, app.package);
            // The new winner doesn't necessarily know the available version the
            // other had seen: `has_update` without `available_version` would
            // show "update" without saying to what.
            if winner.package.available_version.is_none() {
                winner.package.available_version = loser.available_version;
            }
            winner.also_in.push(loser.manager);
        } else {
            if winner.package.available_version.is_none() {
                winner.package.available_version = app.package.available_version;
            }
            winner.also_in.push(app.package.manager);
        }
        winner.also_in.sort();
        winner.also_in.dedup();
    }

    kept.sort_by(|a, b| {
        a.package
            .name
            .to_lowercase()
            .cmp(&b.package.name.to_lowercase())
    });
    kept
}

/// Priority rank of a manager (small = high priority).
///
/// Any manager returned by [`all`] MUST be in [`PRIORITY`]: otherwise two
/// unknown ones get the same rank and the order of arrival decides which one
/// acts, a behaviour that looks stable but would change the first time `all()`
/// is reordered.
fn rank(manager: &str) -> usize {
    debug_assert!(
        PRIORITY.contains(&manager),
        "gestionnaire absent de PRIORITY : {manager}"
    );
    PRIORITY
        .iter()
        .position(|m| *m == manager)
        .unwrap_or(usize::MAX)
}

/// Minimum length for a short name to be recognised in a long one. Below it, the
/// risk of collision becomes real ("git" is found in "github desktop", "vlc" has
/// nothing to do with anything else).
const MIN_CONTAINED_LEN: usize = 4;

/// Do two normalised names refer to the same software?
///
/// Strict equality is not enough: Chocolatey only gives the package identifier
/// ("firefox") where winget gives the commercial name ("Mozilla Firefox"). So a
/// short name may be CONTAINED in a longer one, as long as it is distinctive
/// enough.
///
/// The caller also requires an identical installed version, which is what makes
/// the heuristic workable: "Firefox Developer Edition" does contain "firefox",
/// but never has the same version number as Firefox.
fn same_software(a: &str, b: &str) -> bool {
    if a.is_empty() || b.is_empty() {
        return false;
    }
    if a == b {
        return true;
    }
    // Sorted by bytes: if one is contained in the other, it is necessarily the
    // shorter one in bytes too, so the order can't be wrong where an inclusion
    // is possible.
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    short.chars().count() >= MIN_CONTAINED_LEN && long.contains(short)
}

/// Reduces an app's name to a form comparable between managers.
///
/// "7-Zip 23.01 (x64)" (winget) and "7zip" (Chocolatey) must meet: architecture
/// suffixes, tokens that are version numbers, then all punctuation are removed.
fn normalize_name(name: &str) -> String {
    let mut s = name.trim().to_lowercase();

    for suffix in [
        "(x64)", "(x86)", "(64-bit)", "(32-bit)", "(64 bit)", "(32 bit)", "(arm64)",
    ] {
        s = s.replace(suffix, " ");
    }
    // winget truncates names that are too long with an ellipsis: nothing reliable
    // can be made of them, so better to refuse the merge. Tested on the TRIMMED
    // string: removing the suffixes above leaves trailing spaces, which would
    // hide the ellipsis.
    let trimmed = s.trim_end();
    if trimmed.ends_with('…') || trimmed.ends_with("...") {
        return String::new();
    }

    s.split_whitespace()
        .filter(|token| !looks_like_version(token))
        .collect::<String>()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

/// Does the token look like a version number ("23.01", "v5.0")?
fn looks_like_version(token: &str) -> bool {
    let t = token.trim_start_matches('v');
    !t.is_empty()
        && t.chars().any(|c| c.is_ascii_digit())
        && t.chars().all(|c| c.is_ascii_digit() || c == '.')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pkg(manager: &str, name: &str, id: &str, installed: &str) -> Package {
        Package {
            name: name.into(),
            id: id.into(),
            manager: manager.into(),
            installed_version: Some(installed.into()),
            available_version: None,
            source: None,
            publisher: None,
            can_upgrade: true,
        }
    }

    fn app(p: Package, has_update: bool) -> ScannedApp {
        ScannedApp {
            package: p,
            has_update,
            also_in: Vec::new(),
        }
    }

    #[test]
    fn key_is_prefixed_by_the_manager() {
        assert_eq!(
            pkg("winget", "7-Zip", "7zip.7zip", "23.01").key(),
            "winget:7zip.7zip"
        );
        assert_eq!(
            pkg("choco", "7zip", "7zip.install", "23.01").key(),
            "choco:7zip.install"
        );
    }

    #[test]
    fn normalisation_brings_variants_together() {
        assert_eq!(normalize_name("7-Zip 23.01 (x64)"), "7zip");
        assert_eq!(normalize_name("7zip"), "7zip");
        assert_eq!(normalize_name("Mozilla Firefox"), "mozillafirefox");
        assert_eq!(
            normalize_name("Visual Studio Code (64-bit)"),
            "visualstudiocode"
        );
    }

    #[test]
    fn name_truncated_by_winget_is_not_merged() {
        // Without the full name, any merge would be a roll of the dice.
        assert_eq!(
            normalize_name("Microsoft Visual C++ 2015-2022 Redistri…"),
            ""
        );
    }

    #[test]
    fn leading_digit_in_a_name_is_not_a_version() {
        assert_eq!(normalize_name("1Password"), "1password");
        assert!(looks_like_version("23.01"));
        assert!(looks_like_version("v5.0"));
        assert!(!looks_like_version("7-zip"));
        assert!(!looks_like_version("x64"));
    }

    #[test]
    fn short_name_is_found_in_a_long_name() {
        // Chocolatey only knows "firefox", winget "Mozilla Firefox".
        assert!(same_software("firefox", "mozillafirefox"));
        assert!(same_software("7zip", "7zip"));
        // Too short to be distinctive: refused.
        assert!(!same_software("git", "githubdesktop"));
        assert!(!same_software("", "firefox"));
        assert!(!same_software("audacity", "notepadplusplus"));
    }

    #[test]
    fn choco_and_winget_firefox_merge() {
        let apps = vec![
            app(pkg("choco", "firefox", "firefox", "130.0"), true),
            app(
                pkg("winget", "Mozilla Firefox", "Mozilla.Firefox", "130.0"),
                true,
            ),
        ];
        let out = dedupe(apps);
        assert_eq!(out.len(), 1, "un seul Firefox attendu");
        assert_eq!(out[0].package.manager, "winget");
        assert_eq!(out[0].also_in, ["choco"]);
    }

    #[test]
    fn version_keeps_different_editions_apart() {
        // "Firefox Developer Edition" CONTAINS "firefox": the installed version
        // is what separates them, hence the importance of the safeguard.
        let apps = vec![
            app(pkg("choco", "firefox", "firefox", "130.0"), false),
            app(
                pkg(
                    "winget",
                    "Firefox Developer Edition",
                    "Mozilla.Firefox.DeveloperEdition",
                    "131.0b3",
                ),
                false,
            ),
        ];
        assert_eq!(dedupe(apps).len(), 2);
    }

    #[test]
    fn merges_between_two_managers() {
        let apps = vec![
            app(pkg("choco", "7zip", "7zip.install", "23.01"), false),
            app(
                pkg("winget", "7-Zip 23.01 (x64)", "7zip.7zip", "23.01"),
                true,
            ),
        ];
        let out = dedupe(apps);
        assert_eq!(out.len(), 1, "un seul 7-Zip attendu");
        // winget has priority: it is the one that will act
        assert_eq!(out[0].package.manager, "winget");
        assert_eq!(out[0].also_in, ["choco"]);
        // The update winget saw is kept
        assert!(out[0].has_update);
    }

    #[test]
    fn never_merges_within_one_source() {
        // Two versions of Python installed side by side: two lines.
        let apps = vec![
            app(
                pkg("winget", "Python 3.11", "Python.Python.3.11", "3.11.9"),
                false,
            ),
            app(
                pkg("winget", "Python 3.12", "Python.Python.3.12", "3.12.4"),
                false,
            ),
        ];
        assert_eq!(dedupe(apps).len(), 2);
    }

    #[test]
    fn different_installed_versions_do_not_merge() {
        let apps = vec![
            app(pkg("winget", "Firefox", "Mozilla.Firefox", "130.0"), false),
            app(pkg("choco", "Firefox", "firefox", "128.0"), false),
        ];
        assert_eq!(
            dedupe(apps).len(),
            2,
            "different versions = two installations"
        );
    }

    #[test]
    fn sorts_alphabetically_ignoring_case() {
        let apps = vec![
            app(pkg("winget", "zoom", "Zoom.Zoom", "6.0"), false),
            app(pkg("winget", "Audacity", "Audacity.Audacity", "3.5"), false),
        ];
        let out = dedupe(apps);
        assert_eq!(out[0].package.name, "Audacity");
        assert_eq!(out[1].package.name, "zoom");
    }
}
