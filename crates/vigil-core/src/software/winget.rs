//! winget source: Windows' official package manager.
//!
//! winget still has no machine output for `list` / `upgrade`: it prints a table
//! with fixed-width columns, localised in the system's language. The generic
//! splitting lives in [`super::table`]; this file only keeps what is specific
//! to winget: its column names in each language, its "unknown" values, and its
//! command-line arguments.

use super::proc;
use super::table;
use super::{DetailField, Package, PackageSource, WINGET};

pub struct WingetSource;

/// Recognised header names (lower case), English and French.
const HDR_NAME: &[&str] = &["name", "nom"];
const HDR_ID: &[&str] = &["id"];
const HDR_VERSION: &[&str] = &["version"];
const HDR_AVAILABLE: &[&str] = &["available", "disponible"];
const HDR_SOURCE: &[&str] = &["source"];

/// Version values treated as "unknown".
const UNKNOWN_VERSIONS: &[&str] = &["unknown", "inconnu", "inconnue", "<", "-", ""];

/// Arguments passed to every read: never ask the user a question in a process
/// they cannot see.
const QUIET: &[&str] = &["--disable-interactivity", "--accept-source-agreements"];

impl PackageSource for WingetSource {
    fn id(&self) -> &'static str {
        WINGET
    }

    fn is_available(&self) -> bool {
        proc::is_installed("winget", "--version")
    }

    fn installed(&self) -> Result<Vec<Package>, String> {
        let mut args = vec!["list"];
        args.extend_from_slice(QUIET);
        Ok(parse_table(&run(&args)?))
    }

    fn upgradable(&self) -> Result<Vec<Package>, String> {
        let mut args = vec!["upgrade", "--include-unknown"];
        args.extend_from_slice(QUIET);
        Ok(parse_table(&run(&args)?))
    }

    fn details(&self, id: &str) -> Result<Vec<DetailField>, String> {
        let mut args = vec!["show", "--id", id, "--exact"];
        args.extend_from_slice(QUIET);
        Ok(parse_details(&run(&args)?))
    }

    fn versions(&self, id: &str) -> Result<Vec<String>, String> {
        let mut args = vec!["show", "--id", id, "--versions", "--exact"];
        args.extend_from_slice(QUIET);
        Ok(parse_versions(&run(&args)?))
    }

    /// Note: some installers trigger a UAC elevation. winget handles it;
    /// Vigil doesn't need to run as administrator.
    fn upgrade(
        &self,
        id: &str,
        version: Option<&str>,
        on_line: &mut dyn FnMut(&str),
    ) -> Result<bool, String> {
        let mut args = vec!["upgrade", "--id", id, "--exact"];
        if let Some(v) = version {
            args.push("--version");
            args.push(v);
        }
        args.extend_from_slice(&["--silent", "--accept-package-agreements"]);
        args.extend_from_slice(QUIET);
        proc::stream("winget", &args, on_line)
    }
}

fn run(args: &[&str]) -> Result<String, String> {
    proc::capture("winget", args).map_err(|e| {
        crate::tr!(
            format!("{e}. Is winget installed? (winget --version)"),
            format!("{e}. winget est-il installé\u{202f}? (winget --version)")
        )
    })
}

// ---------------------------------------------------------------------------
// Parsing
// ---------------------------------------------------------------------------

/// Converts the table of `winget list` / `winget upgrade` into packages.
pub fn parse_table(raw: &str) -> Vec<Package> {
    let Some(t) = table::parse(raw) else {
        return Vec::new(); // no table: "no update available"
    };

    let (Some(i_name), Some(i_id)) = (t.column(HDR_NAME), t.column(HDR_ID)) else {
        return Vec::new();
    };
    let i_version = t.column(HDR_VERSION);
    let i_available = t.column(HDR_AVAILABLE);
    let i_source = t.column(HDR_SOURCE);

    let mut packages = Vec::new();
    for row in &t.rows {
        let Some(id) = t.cell(row, Some(i_id)) else {
            continue;
        };
        // A real data line has an ID without a space; the sentences of a table
        // footer that overflow across several columns do not.
        if id.contains(' ') {
            continue;
        }
        // Repeated header (winget sometimes prints a second table for pinned
        // packages).
        if HDR_ID.contains(&id.to_lowercase().as_str()) {
            continue;
        }

        let version = |idx| {
            t.cell(row, idx)
                .filter(|v| !UNKNOWN_VERSIONS.contains(&v.to_lowercase().as_str()))
                .map(String::from)
        };

        packages.push(Package {
            name: t.cell(row, Some(i_name)).unwrap_or(id).to_string(),
            id: id.to_string(),
            manager: WINGET.to_string(),
            installed_version: version(i_version),
            available_version: version(i_available),
            source: t.cell(row, i_source).map(String::from),
            // winget doesn't give the publisher in the list (only in `show`,
            // one request per package: far too costly here).
            publisher: None,
            can_upgrade: true,
        });
    }
    packages
}

/// Parses the output of `winget show --versions` (a single "Version" column).
pub fn parse_versions(raw: &str) -> Vec<String> {
    let lines: Vec<&str> = raw.lines().map(|l| l.trim_end_matches('\r')).collect();
    let Some(hi) = lines.iter().enumerate().position(|(i, _)| {
        lines
            .get(i + 1)
            .map(|next| {
                let t = next.trim();
                t.len() >= 3 && t.chars().all(|c| c == '-')
            }) // this table has a single narrow column ("Version")
            .unwrap_or(false)
    }) else {
        return Vec::new();
    };
    lines[hi + 2..]
        .iter()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty() && !l.contains(' '))
        .map(String::from)
        .collect()
}

/// Parses the output of `winget show` into label/value pairs.
///
/// Format observed (on a French system):
/// ```text
/// Trouvé Mozilla Firefox [Mozilla.Firefox]
/// Version : 128.0.2
/// Description : Un navigateur…
///   suite de la description sur plusieurs lignes
/// Programme d'installation :
///   Type : exe
/// ```
///
/// The labels are localised, so we don't try to map them: the frontend shows
/// the pairs as they are and finds the URLs in them by heuristics.
pub fn parse_details(raw: &str) -> Vec<DetailField> {
    let mut fields: Vec<DetailField> = Vec::new();
    let mut section: Option<String> = None;

    for line in raw.lines().map(|l| l.trim_end_matches('\r')) {
        if line.trim().is_empty() || line.contains('\u{8}') {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        let trimmed = line.trim();

        // "Found <name> [<id>]" line: already known, skipped.
        if trimmed.ends_with(']') && trimmed.contains('[') && !trimmed.contains(':') {
            continue;
        }

        let parsed_field = trimmed.find(':').and_then(|pos| {
            let label = trimmed[..pos].trim();
            let value = trimmed[pos + 1..].trim();
            // Safeguards: a "label" that contains '/' or is too long is really
            // free text (a URL alone, a sentence of the description…).
            let is_label = !label.is_empty()
                && !label.contains('/')
                && !label.eq_ignore_ascii_case("http")
                && !label.eq_ignore_ascii_case("https")
                && label.chars().count() <= 48;
            is_label.then(|| (label.to_string(), value.to_string()))
        });

        match parsed_field {
            Some((label, value)) if value.is_empty() => {
                // Sub-section header (e.g. "Installer:")
                section = Some(label);
            }
            Some((label, value)) => {
                let full_label = if indent > 0 {
                    match &section {
                        Some(s) => format!("{s} · {label}"),
                        None => label,
                    }
                } else {
                    section = None;
                    label
                };
                fields.push(DetailField {
                    label: full_label,
                    value,
                });
            }
            None => {
                // Continuation line (multi-line description)
                if let Some(last) = fields.last_mut() {
                    if !last.value.is_empty() {
                        last.value.push('\n');
                    }
                    last.value.push_str(trimmed);
                }
            }
        }
    }
    fields
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_EN_UPGRADE: &str = "\
   -\r
Name                      Id                          Version      Available    Source
----------------------------------------------------------------------------------------
Mozilla Firefox           Mozilla.Firefox             127.0        128.0.2      winget
Visual Studio Code        Microsoft.VisualStudioCode  1.90.0       1.91.1       winget
7-Zip 23.01 (x64)         7zip.7zip                   23.01        24.07        winget
3 upgrades available.
";

    const SAMPLE_FR_LIST: &str = "\
Nom                       ID                          Version      Disponible   Source
---------------------------------------------------------------------------------------
Mozilla Firefox           Mozilla.Firefox             127.0        128.0.2      winget
Paint.NET                 dotPDN.PaintDotNet          5.0.13                    winget
Un outil interne          ARP\\Machine\\X64\\OutilXYZ    Unknown
";

    #[test]
    fn parses_english_table() {
        let pkgs = parse_table(SAMPLE_EN_UPGRADE);
        assert_eq!(pkgs.len(), 3, "the table footer must be filtered out");
        assert_eq!(pkgs[0].id, "Mozilla.Firefox");
        assert_eq!(pkgs[0].installed_version.as_deref(), Some("127.0"));
        assert_eq!(pkgs[0].available_version.as_deref(), Some("128.0.2"));
        assert_eq!(pkgs[0].source.as_deref(), Some("winget"));
        // New since multi-source: the package carries its manager, and the key
        // is prefixed.
        assert_eq!(pkgs[0].manager, "winget");
        assert_eq!(pkgs[0].key(), "winget:Mozilla.Firefox");
        assert!(pkgs[0].can_upgrade);
    }

    #[test]
    fn parses_french_table() {
        let pkgs = parse_table(SAMPLE_FR_LIST);
        assert_eq!(pkgs.len(), 3);
        assert_eq!(pkgs[1].name, "Paint.NET");
        assert_eq!(pkgs[1].available_version, None);
        // "Unknown" version normalised to None
        assert_eq!(pkgs[2].installed_version, None);
    }

    /// Regression v0.5.1, repeated here to check the whole chain (generic
    /// splitting + winget filters), not only the parser.
    const SAMPLE_FR_FOOTER_OVERFLOW: &str = "\
Nom                       ID                          Version      Disponible   Source
----------------------------------------------------------------------------------------
Mozilla Firefox           Mozilla.Firefox             127.0        128.0.2      winget
3 mises à niveau disponibles.
";

    #[test]
    fn french_footer_does_not_become_an_app() {
        let pkgs = parse_table(SAMPLE_FR_FOOTER_OVERFLOW);
        assert_eq!(pkgs.len(), 1);
        assert_eq!(pkgs[0].id, "Mozilla.Firefox");
    }

    const SAMPLE_FR_SHOW: &str = "\
Trouvé Mozilla Firefox [Mozilla.Firefox]
Version : 128.0.2
Éditeur : Mozilla
Description : Un navigateur web rapide et respectueux
  de la vie privée.
Page d'accueil : https://www.mozilla.org/firefox
Programme d'installation :
  Type du programme d'installation : exe
  URL de téléchargement : https://download.mozilla.org/fx.exe
";

    #[test]
    fn parses_french_details() {
        let fields = parse_details(SAMPLE_FR_SHOW);
        let get = |label: &str| {
            fields
                .iter()
                .find(|f| f.label == label)
                .map(|f| f.value.as_str())
        };
        assert_eq!(get("Version"), Some("128.0.2"));
        assert_eq!(
            get("Description"),
            Some("Un navigateur web rapide et respectueux\nde la vie privée.")
        );
        assert_eq!(
            get("Page d'accueil"),
            Some("https://www.mozilla.org/firefox")
        );
        assert_eq!(
            get("Programme d'installation · URL de téléchargement"),
            Some("https://download.mozilla.org/fx.exe")
        );
    }

    const SAMPLE_VERSIONS: &str = "\
Trouvé AIDA64 Extreme [FinalWire.AIDA64.Extreme]
Version
-------
8.0.4800
7.40.3800
7.35.3700
";

    #[test]
    fn parses_version_list() {
        assert_eq!(
            parse_versions(SAMPLE_VERSIONS),
            vec!["8.0.4800", "7.40.3800", "7.35.3700"]
        );
    }

    #[test]
    fn empty_output_gives_empty_list() {
        assert!(parse_table("").is_empty());
        assert!(parse_table("No installed package found matching input criteria.").is_empty());
        assert!(parse_versions("").is_empty());
    }
}
