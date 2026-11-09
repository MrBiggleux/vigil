//! Version changes between two scans: how Vigil notices apps that were
//! updated without it (by their own updater, Windows Update, the Microsoft
//! Store, an administrator, another tool…).

use std::cmp::Ordering;
use std::collections::HashMap;

use super::policy::compare_versions;
use super::ScannedApp;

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

/// Apps present in both scans whose installed version changed. Apps that
/// appeared or disappeared are left out (a source may simply have failed).
pub fn version_changes(before: &[ScannedApp], after: &[ScannedApp]) -> Vec<VersionChange> {
    let old: HashMap<String, &ScannedApp> = before.iter().map(|a| (a.package.key(), a)).collect();
    let mut out: Vec<VersionChange> = after
        .iter()
        .filter_map(|now| {
            let key = now.package.key();
            let was = old.get(&key)?;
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
        })
        .collect();
    out.sort_by_key(|c| c.name.to_lowercase());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::software::Package;

    fn app(id: &str, installed: Option<&str>) -> ScannedApp {
        ScannedApp {
            package: Package {
                name: id.to_uppercase(),
                id: id.into(),
                manager: "winget".into(),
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
    fn ignores_new_removed_and_unknown_versions() {
        let before = [
            app("old", Some("1.0")),
            app("vague", Some("< 2.0")),
            app("teams", Some("Unknown")),
        ];
        let after = [
            app("new", Some("1.0")),
            app("vague", Some("2.1")),
            app("teams", Some("24.1")),
        ];
        assert!(version_changes(&before, &after).is_empty());
    }
}
