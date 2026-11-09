//! Source Chocolatey.
//!
//! Contrairement à winget, Chocolatey a une vraie sortie machine : `-r`
//! (`--limit-output`) produit des lignes séparées par des `|`, sans en-tête ni
//! décoration. Pas de tableau à colonnes fixes à deviner ici.
//!
//! ## Pièges de version de la CLI
//!
//! Chocolatey 2.0 a **inversé le sens de `list`** : la commande ne renvoie
//! plus que les paquets installés localement, et `--local-only` / `-lo` a été
//! retiré (l'employer provoque une erreur franche). C'est désormais `search`
//! qui interroge le dépôt distant. Le code ci-dessous vise donc Chocolatey
//! 2.0+, ce qui est raisonnable en 2026 — la 2.0 date de 2023.
//!
//! `--include-headers` n'est PAS utilisé : il n'existe qu'à partir de la
//! 2.5.0 et ferait échouer les versions antérieures. On filtre plutôt une
//! éventuelle ligne d'en-tête à la lecture.

use super::proc;
use super::{DetailField, Package, PackageSource, CHOCO};

pub struct ChocoSource;

/// Sortie machine, sans couleur. Les séquences ANSI survivraient au nettoyage
/// des caractères de contrôle (seul l'échappement lui-même est un caractère
/// de contrôle, pas le `[32m` qui suit) et s'afficheraient telles quelles
/// dans la ligne de progression.
const QUIET: &[&str] = &["--limit-output", "--no-color"];

impl PackageSource for ChocoSource {
    fn id(&self) -> &'static str {
        CHOCO
    }

    /// Exige Chocolatey **2.0 ou plus**.
    ///
    /// Ce n'est pas de la coquetterie : en 1.x, `choco list` interroge le
    /// dépôt DISTANT. Sur une telle machine, `installed()` rendrait les
    /// milliers de paquets du catalogue comme s'ils étaient installés — et ils
    /// partiraient en fusion, en cache disque et en notifications. Mieux vaut
    /// ignorer la source que produire un inventaire faux.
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
        // `--ignore-unfound` : un paquet installé depuis une source qui n'est
        // plus configurée ne doit pas faire échouer toute la commande.
        args.push("--ignore-unfound");
        Ok(parse_outdated(&run(&args)?))
    }

    fn details(&self, id: &str) -> Result<Vec<DetailField>, String> {
        // Sans `-r` : on veut ici la fiche lisible, pas la ligne machine.
        Ok(parse_info(&run(&["info", id, "--no-color"])?))
    }

    fn versions(&self, id: &str) -> Result<Vec<String>, String> {
        // `search` et non `list` : depuis la 2.0, `list` est local uniquement.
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
        // Pas de `--limit-output` ici : on VEUT le détail, c'est lui qui
        // alimente la ligne de progression.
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

/// Numéro de version majeur, lu sur la première ligne de `choco --version`.
fn major_version(out: &str) -> Option<u32> {
    out.lines()
        .find(|l| !l.trim().is_empty())?
        .trim()
        .split('.')
        .next()?
        .parse()
        .ok()
}

/// Une ligne d'en-tête éventuelle (`--include-headers` d'une version récente,
/// ou une configuration locale qui l'active).
fn is_header(first_field: &str) -> bool {
    matches!(
        first_field.to_lowercase().as_str(),
        "name" | "packagename" | "id"
    )
}

/// Découpe une ligne machine en champs, ou `None` si ce n'en est pas une.
fn fields(line: &str) -> Option<Vec<&str>> {
    let line = line.trim();
    if line.is_empty() || !line.contains('|') {
        return None;
    }
    let parts: Vec<&str> = line.split('|').map(str::trim).collect();
    // Un identifiant de paquet Chocolatey ne contient JAMAIS d'espace. Toute
    // ligne à pipes dont le premier champ en contient est de la prose — un
    // message d'aide, un en-tête descriptif, un texte localisé — et non des
    // données. Sans ce filtre elle deviendrait une application fantôme, comme
    // les pieds de tableau de winget avant leur correctif.
    if parts[0].is_empty() || parts[0].contains(' ') || is_header(parts[0]) {
        return None;
    }
    Some(parts)
}

/// Parse `choco list -r` / `choco search … -r` : `nom|version`.
pub fn parse_list(raw: &str) -> Vec<Package> {
    raw.lines()
        .filter_map(fields)
        .filter(|f| f.len() >= 2)
        .map(|f| Package {
            // Chocolatey n'expose pas de nom d'affichage dans sa sortie
            // machine — seulement l'identifiant du paquet. Aller chercher le
            // titre demanderait un `choco info` PAR paquet : plusieurs
            // dizaines d'appels réseau pour un libellé.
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

/// Parse `choco outdated -r` : `nom|installée|disponible|épinglé`.
pub fn parse_outdated(raw: &str) -> Vec<Package> {
    raw.lines()
        .filter_map(fields)
        .filter(|f| f.len() >= 3)
        // Un paquet épinglé par l'utilisateur dans Chocolatey ne doit pas être
        // présenté comme à mettre à jour : c'est un choix délibéré de sa part.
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

/// Parse `choco search <id> --all-versions -r` : ne garde que les versions.
///
/// Les doublons sont écartés (plusieurs sources configurées peuvent servir la
/// même version). L'ordre est celui rendu par Chocolatey : le frontend
/// retrie de toute façon avec son propre comparateur sémantique.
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

/// Parse `choco info <id>` en paires libellé/valeur.
///
/// La fiche mêle des lignes `Clé : valeur` simples et des lignes qui en
/// enchaînent plusieurs, séparées par ` | ` :
///
/// ```text
///  Title: Mozilla Firefox | Published: 12/08/2026
///  Number of Downloads: 123456 | Downloads for this version: 42
///  Description: Firefox est un navigateur…
/// ```
pub fn parse_info(raw: &str) -> Vec<DetailField> {
    let mut fields = Vec::new();

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Bandeau de version de la CLI, ligne de titre du paquet
        // (« firefox 129.0.2 [Approved] ») : pas des paires.
        if !trimmed.contains(':') {
            continue;
        }

        for chunk in trimmed.split(" | ") {
            let Some(pos) = chunk.find(':') else { continue };
            let label = chunk[..pos].trim();
            let value = chunk[pos + 1..].trim();
            // Mêmes garde-fous que pour winget : un « libellé » trop long ou
            // contenant un '/' est en réalité du texte libre (une URL seule,
            // une phrase de description).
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
    fn parse_liste_installee() {
        let pkgs = parse_list(LIST);
        assert_eq!(pkgs.len(), 4);
        assert_eq!(pkgs[0].id, "7zip");
        assert_eq!(pkgs[0].manager, "choco");
        assert_eq!(pkgs[0].key(), "choco:7zip");
        assert_eq!(pkgs[0].installed_version.as_deref(), Some("24.7.0"));
        assert_eq!(pkgs[0].available_version, None);
        // Le métapaquet et son `.install` sont bien DEUX paquets Chocolatey
        // distincts : on ne les fusionne pas d'autorité.
        assert_eq!(pkgs[1].id, "7zip.install");
    }

    const OUTDATED: &str = "\
firefox|129.0.2|130.0|false
notepadplusplus|8.6.9|8.7.1|false
vlc|3.0.20|3.0.21|true
";

    #[test]
    fn parse_paquets_perimes() {
        let pkgs = parse_outdated(OUTDATED);
        assert_eq!(pkgs.len(), 2, "le paquet épinglé doit être écarté");
        assert_eq!(pkgs[0].id, "firefox");
        assert_eq!(pkgs[0].installed_version.as_deref(), Some("129.0.2"));
        assert_eq!(pkgs[0].available_version.as_deref(), Some("130.0"));
        assert!(!pkgs.iter().any(|p| p.id == "vlc"));
    }

    #[test]
    fn en_tete_et_bruit_ignores() {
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
    fn version_majeure_de_la_cli() {
        assert_eq!(major_version("2.3.0\n"), Some(2));
        assert_eq!(major_version("\n1.4.0"), Some(1));
        assert_eq!(major_version("Chocolatey n'est pas reconnu"), None);
        assert_eq!(major_version(""), None);
    }

    #[test]
    fn ligne_de_prose_a_pipes_n_est_pas_un_paquet() {
        // En-tête descriptif de `choco outdated` : premier champ avec espaces.
        let raw = "\
Output is package name|current version|available version|pinned?
firefox|129.0.2|130.0|false
";
        let pkgs = parse_outdated(raw);
        assert_eq!(pkgs.len(), 1);
        assert_eq!(pkgs[0].id, "firefox");
    }

    #[test]
    fn parse_versions_publiees() {
        let raw = "\
firefox|130.0
firefox|129.0.2
firefox|129.0.2
";
        assert_eq!(parse_versions(raw), vec!["130.0", "129.0.2"]);
    }

    #[test]
    fn sortie_vide_donne_liste_vide() {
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
    fn parse_fiche_info() {
        let f = parse_info(INFO);
        let get = |label: &str| {
            f.iter()
                .find(|d| d.label == label)
                .map(|d| d.value.as_str())
        };
        assert_eq!(get("Title"), Some("Mozilla Firefox"));
        assert_eq!(get("Published"), Some("12/08/2026"));
        assert_eq!(get("Downloads for this version"), Some("42"));
        // L'URL complète est préservée (découpe au PREMIER ':' du fragment)
        assert_eq!(
            get("Package Url"),
            Some("https://community.chocolatey.org/packages/firefox")
        );
        assert_eq!(
            get("Description"),
            Some("Firefox est un navigateur web libre.")
        );
        // La ligne de titre du paquet n'a pas de ':' → pas une paire
        assert!(!f.iter().any(|d| d.label.contains("[Approved]")));
    }
}
