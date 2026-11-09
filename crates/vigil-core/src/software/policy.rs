//! Per-app update rules, from Ressac: always take the latest version, stay
//! on a major version, or ignore updates entirely.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::ScannedApp;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "camelCase")]
pub enum Policy {
    Latest,
    /// Only updates within this major version ("128").
    Major {
        major: String,
    },
    Ignore,
}

/// Rules keyed by `manager:id` (see `Package::key`).
pub type Policies = BTreeMap<String, Policy>;

/// Compares dotted versions numerically where possible: "7.40" < "7.40.1",
/// "10.0" > "9.9", then alphabetically for non-numeric parts ("1.0b" < "1.0c").
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    let split = |v: &str| {
        v.split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let (pa, pb) = (split(a), split(b));
    for i in 0..pa.len().max(pb.len()) {
        match (pa.get(i), pb.get(i)) {
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) => {
                let ord = match (x.parse::<u64>(), y.parse::<u64>()) {
                    (Ok(nx), Ok(ny)) => nx.cmp(&ny),
                    _ => x.cmp(y),
                };
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (None, None) => break,
        }
    }
    Ordering::Equal
}

/// First run of digits: "v128.0.3" → "128".
pub fn major_of(version: &str) -> Option<String> {
    let start = version.find(|c: char| c.is_ascii_digit())?;
    Some(
        version[start..]
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect(),
    )
}

/// Newest version of `major` that is newer than `installed`.
pub fn latest_of_major(
    versions: &[String],
    major: &str,
    installed: Option<&str>,
) -> Option<String> {
    versions
        .iter()
        .filter(|v| major_of(v).as_deref() == Some(major))
        .filter(|v| installed.is_none_or(|i| compare_versions(v, i) == Ordering::Greater))
        .max_by(|a, b| compare_versions(a, b))
        .cloned()
}

/// Should this app's update be offered / announced, given its rule?
///
/// For "stay on major", an update to a newer major does not count (a newer
/// build *within* the major may still exist; the UI checks the version list
/// when the user asks).
pub fn wants_update(app: &ScannedApp, policy: Option<&Policy>) -> bool {
    if !app.has_update {
        return false;
    }
    match policy {
        None | Some(Policy::Latest) => true,
        Some(Policy::Ignore) => false,
        Some(Policy::Major { major }) => app
            .package
            .available_version
            .as_deref()
            .and_then(major_of)
            .is_some_and(|m| &m == major),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::software::Package;

    fn app(available: Option<&str>, has_update: bool) -> ScannedApp {
        ScannedApp {
            package: Package {
                name: "Firefox".into(),
                id: "Mozilla.Firefox".into(),
                manager: "winget".into(),
                installed_version: Some("128.0".into()),
                available_version: available.map(Into::into),
                source: None,
                publisher: None,
                can_upgrade: true,
            },
            has_update,
            also_in: vec![],
        }
    }

    #[test]
    fn compares_versions_like_people() {
        assert_eq!(compare_versions("7.40", "7.40.1"), Ordering::Less);
        assert_eq!(compare_versions("10.0", "9.9"), Ordering::Greater);
        assert_eq!(compare_versions("1.0b", "1.0c"), Ordering::Less);
        assert_eq!(compare_versions("2.1.0", "2.1.0"), Ordering::Equal);
    }

    #[test]
    fn finds_major_and_latest_within_it() {
        assert_eq!(major_of("v128.0.3").as_deref(), Some("128"));
        assert_eq!(major_of("beta"), None);
        let versions: Vec<String> = ["129.0", "128.0.3", "128.0.10", "127.9"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(
            latest_of_major(&versions, "128", Some("128.0")).as_deref(),
            Some("128.0.10")
        );
        assert_eq!(latest_of_major(&versions, "128", Some("128.0.10")), None);
    }

    #[test]
    fn rules_decide_what_counts() {
        let newer_major = app(Some("129.0"), true);
        let same_major = app(Some("128.0.5"), true);
        let pin = Policy::Major {
            major: "128".into(),
        };
        assert!(wants_update(&newer_major, None));
        assert!(!wants_update(&newer_major, Some(&Policy::Ignore)));
        assert!(!wants_update(&newer_major, Some(&pin)));
        assert!(wants_update(&same_major, Some(&pin)));
        assert!(!wants_update(&app(None, false), None));
    }

    #[test]
    fn policy_json_matches_ressac() {
        let p: Policy = serde_json::from_str(r#"{"mode":"major","major":"128"}"#).unwrap();
        assert_eq!(
            p,
            Policy::Major {
                major: "128".into()
            }
        );
        assert_eq!(
            serde_json::to_string(&Policy::Ignore).unwrap(),
            r#"{"mode":"ignore"}"#
        );
    }
}
