//! What changed between two scans: how Vigil notices apps that were updated,
//! installed or uninstalled without it (by their own updater, Windows Update,
//! the Microsoft Store, an administrator, another tool…).

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use super::policy::compare_versions;
use super::{ScannedApp, SourceError};

/// More apps than this appearing or vanishing at once for one manager looks
/// like a glitch (a source answering partially), not real installs.
const MAX_ARRIVALS: usize = 25;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionChange {
    /// `manager:id`, see `Package::key`.
    pub key: String,
    pub id: String,
    pub name: String,
    pub from: String,
    pub to: String,
    /// false when the app went back to an older version.
    pub newer: bool,
}

/// An app that appeared or disappeared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppRef {
    pub key: String,
    pub id: String,
    pub name: String,
    pub version: Option<String>,
    pub publisher: Option<String>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct InventoryChanges {
    pub versions: Vec<VersionChange>,
    pub installed: Vec<AppRef>,
    pub removed: Vec<AppRef>,
}

impl InventoryChanges {
    pub fn is_empty(&self) -> bool {
        self.versions.is_empty() && self.installed.is_empty() && self.removed.is_empty()
    }
}

/// winget shows "Unknown", "< 1.2" or "> 3.0" when it can't tell exactly:
/// such versions can't be compared.
fn exact(version: Option<&str>) -> Option<&str> {
    let v = version?.trim();
    let usable = !v.is_empty()
        && !v.starts_with(['<', '>'])
        && !v.eq_ignore_ascii_case("unknown")
        && v.chars().any(|c| c.is_ascii_digit());
    usable.then_some(v)
}

fn version_change(key: String, was: &ScannedApp, now: &ScannedApp) -> Option<VersionChange> {
    let from = exact(was.package.installed_version.as_deref())?;
    let to = exact(now.package.installed_version.as_deref())?;
    let ord = compare_versions(to, from);
    (ord != Ordering::Equal).then(|| VersionChange {
        key,
        id: now.package.id.clone(),
        name: now.package.name.clone(),
        from: from.to_owned(),
        to: to.to_owned(),
        newer: ord == Ordering::Greater,
    })
}

fn app_ref(a: &ScannedApp) -> AppRef {
    AppRef {
        key: a.package.key(),
        id: a.package.id.clone(),
        name: a.package.name.clone(),
        version: exact(a.package.installed_version.as_deref()).map(str::to_owned),
        publisher: a.package.publisher.clone(),
    }
}

/// One entry per key. Some packages are installed several times under the same
/// id: frameworks such as Windows App Runtime or VCLibs keep side-by-side
/// versions, and winget lists each one. Comparing copy by copy, in an order that
/// varies between scans, reported "updates" that never happened: keep the
/// highest version of each key instead.
fn latest_by_key(apps: &[ScannedApp]) -> (Vec<String>, HashMap<String, &ScannedApp>) {
    let mut order = Vec::new();
    let mut map: HashMap<String, &ScannedApp> = HashMap::new();
    for a in apps {
        let key = a.package.key();
        match map.get(&key) {
            None => {
                order.push(key.clone());
                map.insert(key, a);
            }
            Some(kept) => {
                let newer = match (
                    exact(a.package.installed_version.as_deref()),
                    exact(kept.package.installed_version.as_deref()),
                ) {
                    (Some(v), Some(k)) => compare_versions(v, k) == Ordering::Greater,
                    (Some(_), None) => true,
                    _ => false,
                };
                if newer {
                    map.insert(key, a);
                }
            }
        }
    }
    (order, map)
}

/// Apps present in both scans whose installed version changed.
pub fn version_changes(before: &[ScannedApp], after: &[ScannedApp]) -> Vec<VersionChange> {
    diff(before, &[], after, &[]).versions
}

/// Everything that changed between two scans.
///
/// Installs and uninstalls are only reported for package managers that
/// answered without error both times and listed apps both times: a source
/// that failed, was just turned on or turned off would otherwise look like
/// apps appearing or vanishing.
pub fn diff(
    before: &[ScannedApp],
    before_errors: &[SourceError],
    after: &[ScannedApp],
    after_errors: &[SourceError],
) -> InventoryChanges {
    let (old_keys, old) = latest_by_key(before);
    let (new_keys, new) = latest_by_key(after);

    let mut versions: Vec<VersionChange> = new_keys
        .iter()
        .filter_map(|key| version_change(key.clone(), old.get(key)?, new[key]))
        .collect();

    let failed: HashSet<&str> = before_errors
        .iter()
        .chain(after_errors)
        .map(|e| e.manager.as_str())
        .collect();
    let managers = |apps: &[ScannedApp]| -> HashSet<String> {
        apps.iter().map(|a| a.package.manager.clone()).collect()
    };
    let eligible: HashSet<String> = if failed.contains("*") {
        HashSet::new()
    } else {
        managers(before)
            .intersection(&managers(after))
            .filter(|m| !failed.contains(m.as_str()))
            .cloned()
            .collect()
    };

    let mut arrived: Vec<&ScannedApp> = new_keys
        .iter()
        .filter(|k| !old.contains_key(*k))
        .map(|k| new[k])
        .filter(|a| eligible.contains(&a.package.manager))
        .collect();
    let mut gone: Vec<&ScannedApp> = old_keys
        .iter()
        .filter(|k| !new.contains_key(*k))
        .map(|k| old[k])
        .filter(|a| eligible.contains(&a.package.manager))
        .collect();

    // Same name under a new id (winget sometimes renames packages): the same
    // app, so at most a version change.
    let mut paired: HashSet<String> = HashSet::new();
    for now in &arrived {
        let name = now.package.name.to_lowercase();
        if let Some(was) = gone
            .iter()
            .find(|g| g.package.name.to_lowercase() == name && !paired.contains(&g.package.key()))
        {
            paired.insert(was.package.key());
            paired.insert(now.package.key());
            versions.extend(version_change(now.package.key(), was, now));
        }
    }
    arrived.retain(|a| !paired.contains(&a.package.key()));
    gone.retain(|a| !paired.contains(&a.package.key()));

    // A flood for one manager is more likely a glitch than real changes.
    let calm = |list: &mut Vec<&ScannedApp>| {
        let mut per: HashMap<&str, usize> = HashMap::new();
        for a in list.iter() {
            *per.entry(a.package.manager.as_str()).or_default() += 1;
        }
        let noisy: HashSet<String> = per
            .into_iter()
            .filter(|(_, n)| *n > MAX_ARRIVALS)
            .map(|(m, _)| m.to_owned())
            .collect();
        list.retain(|a| !noisy.contains(&a.package.manager));
    };
    calm(&mut arrived);
    calm(&mut gone);

    let by_name = |a: &AppRef| a.name.to_lowercase();
    versions.sort_by_key(|c| c.name.to_lowercase());
    let mut installed: Vec<AppRef> = arrived.into_iter().map(app_ref).collect();
    let mut removed: Vec<AppRef> = gone.into_iter().map(app_ref).collect();
    installed.sort_by_key(by_name);
    removed.sort_by_key(by_name);
    InventoryChanges {
        versions,
        installed,
        removed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::software::Package;

    fn on(manager: &str, id: &str, name: &str, installed: Option<&str>) -> ScannedApp {
        ScannedApp {
            package: Package {
                name: name.into(),
                id: id.into(),
                manager: manager.into(),
                installed_version: installed.map(Into::into),
                available_version: None,
                source: None,
                publisher: None,
                can_upgrade: true,
            },
            has_update: false,
            also_in: vec![],
        }
    }

    fn app(id: &str, installed: Option<&str>) -> ScannedApp {
        on("winget", id, &id.to_uppercase(), installed)
    }

    fn error(manager: &str) -> SourceError {
        SourceError {
            manager: manager.into(),
            message: "failed".into(),
        }
    }

    #[test]
    fn side_by_side_versions_are_not_updates() {
        // Windows App Runtime keeps several versions under one id; winget lists
        // them all, in an order that changes between scans.
        let rt = |v: &str| {
            on(
                "winget",
                "Microsoft.WindowsAppRuntime.2",
                "WindowsAppRuntime.2",
                Some(v),
            )
        };
        let before = [rt("2.6.5.0"), rt("2.4.0.0"), rt("2.5.1.0"), rt("2.6.4.0")];
        let after = [rt("2.4.0.0"), rt("2.6.4.0"), rt("2.6.5.0"), rt("2.5.1.0")];
        assert!(diff(&before, &[], &after, &[]).is_empty());

        // A real new version still shows, once, from the previous highest.
        let after = [rt("2.4.0.0"), rt("2.6.5.0"), rt("2.7.0.0"), rt("2.5.1.0")];
        let changes = diff(&before, &[], &after, &[]);
        assert_eq!(changes.versions.len(), 1);
        assert_eq!(
            (
                changes.versions[0].from.as_str(),
                changes.versions[0].to.as_str()
            ),
            ("2.6.5.0", "2.7.0.0")
        );
        assert!(changes.installed.is_empty() && changes.removed.is_empty());
    }

    #[test]
    fn finds_updates_and_downgrades() {
        let before = [
            app("firefox", Some("128.5.1")),
            app("git", Some("2.47.1")),
            app("vlc", Some("3.0.21")),
        ];
        let after = [
            app("vlc", Some("3.0.21")),
            app("git", Some("2.46.0")),
            app("firefox", Some("128.6.0")),
        ];
        let changes = version_changes(&before, &after);
        assert_eq!(changes.len(), 2);
        assert_eq!(changes[0].name, "FIREFOX");
        assert_eq!(
            (
                changes[0].from.as_str(),
                changes[0].to.as_str(),
                changes[0].newer
            ),
            ("128.5.1", "128.6.0", true)
        );
        assert!(!changes[1].newer, "git went back to an older version");
    }

    #[test]
    fn ignores_unknown_versions() {
        let before = [app("vague", Some("< 2.0")), app("teams", Some("Unknown"))];
        let after = [app("vague", Some("2.1")), app("teams", Some("24.1"))];
        assert!(version_changes(&before, &after).is_empty());
    }

    #[test]
    fn finds_installs_and_uninstalls() {
        let before = [app("git", Some("2.47.1")), app("zoom", Some("6.2"))];
        let after = [app("git", Some("2.47.1")), app("obs", Some("31.0"))];
        let d = diff(&before, &[], &after, &[]);
        assert_eq!(d.installed.len(), 1);
        assert_eq!(d.installed[0].name, "OBS");
        assert_eq!(d.installed[0].version.as_deref(), Some("31.0"));
        assert_eq!(d.removed.len(), 1);
        assert_eq!(d.removed[0].name, "ZOOM");
    }

    #[test]
    fn a_failing_new_or_disabled_source_is_not_a_mass_uninstall() {
        let before = [
            app("git", Some("1")),
            on("choco", "7zip", "7-Zip", Some("24")),
        ];
        // Chocolatey failed this time: its apps are missing, not uninstalled.
        let after = [app("git", Some("1"))];
        assert!(diff(&before, &[], &after, &[error("choco")]).is_empty());
        // Chocolatey was turned off (no error, no apps): same.
        assert!(diff(&before, &[], &after, &[]).is_empty());
        // Chocolatey was just turned on: its apps are not new installs.
        assert!(diff(&after, &[], &before, &[]).is_empty());
        // Everything failed: nothing to say.
        assert!(diff(&before, &[], &after, &[error("*")]).is_empty());
    }

    #[test]
    fn a_renamed_package_is_the_same_app() {
        let before = [
            app("git", Some("1")),
            on(
                "winget",
                "ARP\\Machine\\Zoom",
                "Zoom Workplace",
                Some("6.2"),
            ),
        ];
        let after = [
            app("git", Some("1")),
            on("winget", "Zoom.Zoom", "Zoom Workplace", Some("6.3")),
        ];
        let d = diff(&before, &[], &after, &[]);
        assert!(d.installed.is_empty() && d.removed.is_empty());
        assert_eq!(d.versions.len(), 1);
        assert_eq!(d.versions[0].to, "6.3");
    }

    #[test]
    fn a_flood_is_ignored() {
        let before: Vec<ScannedApp> = vec![app("git", Some("1"))];
        let mut after = before.clone();
        after.extend((0..40).map(|i| app(&format!("app{i}"), Some("1.0"))));
        assert!(diff(&before, &[], &after, &[]).installed.is_empty());
    }
}
