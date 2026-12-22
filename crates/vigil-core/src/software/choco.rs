//! Chocolatey source.
//!
//! Unlike winget, Chocolatey has real machine output: `-r`
//! (`--limit-output`) prints lines separated by `|`, with no header or
//! decoration. No fixed-width table to guess here.
//!
//! ## CLI version pitfalls
//!
//! Chocolatey 2.0 **reversed the meaning of `list`**: the command now only
//! returns locally installed packages, and `--local-only` / `-lo` was removed
//! (using it is an outright error). `search` is now what queries the remote
//! repository. The code below therefore targets Chocolatey 2.0+, which is
//! reasonable in 2026: 2.0 dates from 2023.
//!
//! `--include-headers` is NOT used: it only exists since 2.5.0 and would make
//! earlier versions fail. A possible header line is filtered out when reading
//! instead.

use super::proc;
use super::{DetailField, Package, PackageSource, CHOCO};

pub struct ChocoSource;

/// Machine output, without colour. ANSI sequences would survive the removal of
/// control characters (only the escape itself is a control character, not the
/// `[32m` that follows) and would show up as is in the progress line.
const QUIET: &[&str] = &["--limit-output", "--no-color"];

impl PackageSource for ChocoSource {
    fn id(&self) -> &'static str {
        CHOCO
    }

    /// Requires Chocolatey **2.0 or later**.
    ///
    /// This is not fussiness: in 1.x, `choco list` queries the REMOTE
    /// repository. On such a machine, `installed()` would return the thousands
    /// of packages of the catalogue as if they were installed, and they would
    /// go on to merging, the disk cache and notifications. Better to ignore the
    /// source than to produce a wrong inventory.
    fn is_available(&self) -> bool {
        proc::capture("choco", &["--version"])
            .ok()
            .and_then(|out| major_version(&out))
            .map(|major| major >= 2)
            .unwrap_or(false)
    }

    fn installed(&self) -> Result<Vec<Package>, String> {
        let mut args = vec!["list"];
        args.extend_from_slice(QUIET);
        Ok(parse_list(&run(&args)?))
    }

    fn upgradable(&self) -> Result<Vec<Package>, String> {
        let mut args = vec!["outdated"];
        args.extend_from_slice(QUIET);
        // `--ignore-unfound`: a package installed from a source that is no
        // longer configured must not make the whole command fail.
        args.push("--ignore-unfound");
        Ok(parse_outdated(&run(&args)?))
    }

    fn details(&self, id: &str) -> Result<Vec<DetailField>, String> {
        // Without `-r`: here we want the readable sheet, not the machine line.
        Ok(parse_info(&run(&["info", id, "--no-color"])?))
    }

    fn versions(&self, id: &str) -> Result<Vec<String>, String> {
        // `search`, not `list`: since 2.0, `list` is local only.
        let mut args = vec!["search", id, "--exact", "--all-versions"];
        args.extend_from_slice(QUIET);
        Ok(parse_versions(&run(&args)?))
    }

    fn upgrade(
        &self,
        id: &str,
        version: Option<&str>,
        on_line: &mut dyn FnMut(&str),
    ) -> Result<bool, String> {
        let mut args = vec!["upgrade", id, "--yes", "--no-color"];
        if let Some(v) = version {
            args.push("--version");
            args.push(v);
        }
        // No `--limit-output` here: we WANT the detail, it is what feeds the
        // progress line.
        proc::stream("choco", &args, on_line)
    }
}

fn run(args: &[&str]) -> Result<String, String> {
    proc::capture("choco", args).map_err(|e| {
        crate::tr!(
            format!("{e}. Is Chocolatey installed? (choco --version)"),
            format!("{e}. Chocolatey est-il installé\u{202f}? (choco --version)")
        )
    })
}

// ---------------------------------------------------------------------------
// Parsing
// ---------------------------------------------------------------------------

/// Major version number, read from the first line of `choco --version`.
fn major_version(out: &str) -> Option<u32> {
    out.lines()
        .find(|l| !l.trim().is_empty())?
        .trim()
        .split('.')
        .next()?
        .parse()
        .ok()
}

/// A possible header line (`--include-headers` of a recent version, or a local
/// configuration that turns it on).
fn is_header(first_field: &str) -> bool {
    matches!(
        first_field.to_lowercase().as_str(),
        "name" | "packagename" | "id"
    )
}

/// Splits a machine line into fields, or `None` if it isn't one.
fn fields(line: &str) -> Option<Vec<&str>> {
    let line = line.trim();
    if line.is_empty() || !line.contains('|') {
        return None;
    }
    let parts: Vec<&str> = line.split('|').map(str::trim).collect();
    // A Chocolatey package identifier NEVER contains a space. Any line with
    // pipes whose first field has one is prose (a help message, a descriptive
    // header, a localised text), not data. Without this filter it would become
    // a ghost app, like winget's table footers before their fix.
    if parts[0].is_empty() || parts[0].contains(' ') || is_header(parts[0]) {
        return None;
    }
    Some(parts)
}

/// Parses `choco list -r` / `choco search … -r`: `name|version`.
pub fn parse_list(raw: &str) -> Vec<Package> {
    raw.lines()
        .filter_map(fields)
        .filter(|f| f.len() >= 2)
        .map(|f| Package {
            // Chocolatey gives no display name in its machine output, only the
            // package identifier. Fetching the title would take one `choco info`
            // PER package: dozens of network calls for a label.
            name: f[0].to_string(),
            id: f[0].to_string(),
            manager: CHOCO.to_string(),
            installed_version: Some(f[1].to_string()).filter(|v| !v.is_empty()),
            available_version: None,
            source: None,
            publisher: None,
            can_upgrade: true,
        })
        .collect()
}

/// Parses `choco outdated -r`: `name|installed|available|pinned`.
pub fn parse_outdated(raw: &str) -> Vec<Package> {
    raw.lines()
        .filter_map(fields)
        .filter(|f| f.len() >= 3)
        // A package the user pinned in Chocolatey must not be presented as
        // having an update: it is a deliberate choice.
        .filter(|f| {
            f.get(3)
                .map(|p| !p.eq_ignore_ascii_case("true"))
                .unwrap_or(true)
        })
        .map(|f| Package {
            name: f[0].to_string(),
            id: f[0].to_string(),
            manager: CHOCO.to_string(),
            installed_version: Some(f[1].to_string()).filter(|v| !v.is_empty()),
            available_version: Some(f[2].to_string()).filter(|v| !v.is_empty()),
            source: None,
            publisher: None,
            can_upgrade: true,
        })
        .collect()
}

/// Parses `choco search <id> --all-versions -r`: keeps only the versions.
///
/// Duplicates are dropped (several configured sources can serve the same
/// version). The order is Chocolatey's: the frontend sorts again anyway with
/// its own semantic comparator.
pub fn parse_versions(raw: &str) -> Vec<String> {
    let mut versions: Vec<String> = raw
        .lines()
        .filter_map(fields)
        .filter(|f| f.len() >= 2 && !f[1].is_empty())
        .map(|f| f[1].to_string())
        .collect();
    versions.dedup();
    versions
}

/// Parses `choco info <id>` into label/value pairs.
///
/// The sheet mixes simple `Key: value` lines with lines that chain several of
/// them, separated by ` | `:
///
/// ```text
///  Title: Mozilla Firefox | Published: 12/08/2026
///  Number of Downloads: 123456 | Downloads for this version: 42
///  Description: Firefox is a browser…
/// ```
pub fn parse_info(raw: &str) -> Vec<DetailField> {
    let mut fields = Vec::new();

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        // The CLI's version banner and the package's title line
        // ("firefox 129.0.2 [Approved]"): not pairs.
        if !trimmed.contains(':') {
            continue;
        }

        for chunk in trimmed.split(" | ") {
            let Some(pos) = chunk.find(':') else { continue };
            let label = chunk[..pos].trim();
            let value = chunk[pos + 1..].trim();
            // Same safeguards as for winget: a "label" that is too long or
            // contains a '/' is really free text (a URL alone, a sentence of
            // the description).
            if label.is_empty()
                || value.is_empty()
                || label.contains('/')
                || label.chars().count() > 48
            {
                continue;
            }
            fields.push(DetailField {
                label: label.to_string(),
                value: value.to_string(),
            });
        }
    }
    fields
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "\
7zip|24.7.0
7zip.install|24.7.0
firefox|129.0.2
googlechrome|127.0.6533.100
";

    #[test]
    fn parses_installed_list() {
        let pkgs = parse_list(LIST);
        assert_eq!(pkgs.len(), 4);
        assert_eq!(pkgs[0].id, "7zip");
        assert_eq!(pkgs[0].manager, "choco");
        assert_eq!(pkgs[0].key(), "choco:7zip");
        assert_eq!(pkgs[0].installed_version.as_deref(), Some("24.7.0"));
        assert_eq!(pkgs[0].available_version, None);
        // The metapackage and its `.install` really are TWO separate Chocolatey
        // packages: they are not merged on our own authority.
        assert_eq!(pkgs[1].id, "7zip.install");
    }

    const OUTDATED: &str = "\
firefox|129.0.2|130.0|false
notepadplusplus|8.6.9|8.7.1|false
vlc|3.0.20|3.0.21|true
";

    #[test]
    fn parses_outdated_packages() {
        let pkgs = parse_outdated(OUTDATED);
        assert_eq!(pkgs.len(), 2, "the pinned package must be left out");
        assert_eq!(pkgs[0].id, "firefox");
        assert_eq!(pkgs[0].installed_version.as_deref(), Some("129.0.2"));
        assert_eq!(pkgs[0].available_version.as_deref(), Some("130.0"));
        assert!(!pkgs.iter().any(|p| p.id == "vlc"));
    }

    #[test]
    fn header_and_noise_are_ignored() {
        let raw = "\
Chocolatey v2.3.0
Name|Version
firefox|129.0.2
4 packages installed.
";
        let pkgs = parse_list(raw);
        assert_eq!(pkgs.len(), 1);
        assert_eq!(pkgs[0].id, "firefox");
    }

    #[test]
    fn reads_the_cli_major_version() {
        assert_eq!(major_version("2.3.0\n"), Some(2));
        assert_eq!(major_version("\n1.4.0"), Some(1));
        assert_eq!(major_version("Chocolatey n'est pas reconnu"), None);
        assert_eq!(major_version(""), None);
    }

    #[test]
    fn prose_with_pipes_is_not_a_package() {
        // Descriptive header of `choco outdated`: first field with spaces.
        let raw = "\
Output is package name|current version|available version|pinned?
firefox|129.0.2|130.0|false
";
        let pkgs = parse_outdated(raw);
        assert_eq!(pkgs.len(), 1);
        assert_eq!(pkgs[0].id, "firefox");
    }

    #[test]
    fn parses_published_versions() {
        let raw = "\
firefox|130.0
firefox|129.0.2
firefox|129.0.2
";
        assert_eq!(parse_versions(raw), vec!["130.0", "129.0.2"]);
    }

    #[test]
    fn empty_output_gives_empty_list() {
        assert!(parse_list("").is_empty());
        assert!(parse_outdated("").is_empty());
        assert!(parse_list("0 packages installed.").is_empty());
    }

    const INFO: &str = "\
Chocolatey v2.3.0
firefox 130.0 [Approved]
 Title: Mozilla Firefox | Published: 12/08/2026
 Number of Downloads: 1234567 | Downloads for this version: 42
 Package Url: https://community.chocolatey.org/packages/firefox
 Description: Firefox est un navigateur web libre.
";

    #[test]
    fn parses_info_sheet() {
        let f = parse_info(INFO);
        let get = |label: &str| {
            f.iter()
                .find(|d| d.label == label)
                .map(|d| d.value.as_str())
        };
        assert_eq!(get("Title"), Some("Mozilla Firefox"));
        assert_eq!(get("Published"), Some("12/08/2026"));
        assert_eq!(get("Downloads for this version"), Some("42"));
        // The full URL is kept (split at the FIRST ':' of the fragment)
        assert_eq!(
            get("Package Url"),
            Some("https://community.chocolatey.org/packages/firefox")
        );
        assert_eq!(
            get("Description"),
            Some("Firefox est un navigateur web libre.")
        );
        // The package's title line has no ':' → not a pair
        assert!(!f.iter().any(|d| d.label.contains("[Approved]")));
    }
}
