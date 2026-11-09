//! Source winget : le gestionnaire de paquets officiel de Windows.
//!
//! winget n'offre toujours pas de sortie machine pour `list` / `upgrade` : il
//! produit un tableau à colonnes de largeur fixe, localisé selon la langue du
//! système. Le découpage générique vit dans [`super::table`] ; ce fichier ne
//! garde que ce qui est propre à winget — le nom de ses colonnes dans chaque
//! langue, ses valeurs « inconnu », et ses arguments de ligne de commande.

use super::proc;
use super::table;
use super::{DetailField, Package, PackageSource, WINGET};

pub struct WingetSource;

/// Noms d'en-têtes reconnus (minuscules), anglais et français.
const HDR_NAME: &[&str] = &["name", "nom"];
const HDR_ID: &[&str] = &["id"];
const HDR_VERSION: &[&str] = &["version"];
const HDR_AVAILABLE: &[&str] = &["available", "disponible"];
const HDR_SOURCE: &[&str] = &["source"];

/// Valeurs de version considérées comme « inconnues ».
const UNKNOWN_VERSIONS: &[&str] = &["unknown", "inconnu", "inconnue", "<", "-", ""];

/// Arguments passés à toutes les lectures : jamais de question posée à
/// l'utilisateur dans un processus qu'il ne voit pas.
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

    /// Note : certains installeurs déclenchent une élévation UAC — c'est
    /// winget qui la gère, Ressac n'a pas besoin d'être lancé en
    /// administrateur (cf. lot 3 pour la détection en amont).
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

/// Convertit le tableau de `winget list` / `winget upgrade` en paquets.
pub fn parse_table(raw: &str) -> Vec<Package> {
    let Some(t) = table::parse(raw) else {
        return Vec::new(); // pas de tableau : « aucune mise à jour »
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
        // Une vraie ligne de données a un ID sans espace ; les phrases de
        // pied de tableau qui débordent sur plusieurs colonnes n'en ont pas.
        if id.contains(' ') {
            continue;
        }
        // Répétition d'en-tête (winget affiche parfois un second tableau
        // pour les paquets épinglés).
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
            // winget ne donne pas l'éditeur dans la liste (seulement dans
            // `show`, une requête par paquet — bien trop coûteux ici).
            publisher: None,
            can_upgrade: true,
        });
    }
    packages
}

/// Parse la sortie de `winget show --versions` (colonne unique « Version »).
pub fn parse_versions(raw: &str) -> Vec<String> {
    let lines: Vec<&str> = raw.lines().map(|l| l.trim_end_matches('\r')).collect();
    let Some(hi) = lines.iter().enumerate().position(|(i, _)| {
        lines
            .get(i + 1)
            .map(|next| {
                let t = next.trim();
                t.len() >= 3 && t.chars().all(|c| c == '-')
            }) // ce tableau-ci n'a qu'une colonne étroite (« Version »)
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

/// Parse la sortie de `winget show` en paires libellé/valeur.
///
/// Format observé :
/// ```text
/// Trouvé Mozilla Firefox [Mozilla.Firefox]
/// Version : 128.0.2
/// Description : Un navigateur…
///   suite de la description sur plusieurs lignes
/// Programme d'installation :
///   Type : exe
/// ```
///
/// Les libellés étant localisés, on ne cherche pas à les mapper : le
/// frontend affiche les paires telles quelles et y repère les URLs par
/// heuristique.
pub fn parse_details(raw: &str) -> Vec<DetailField> {
    let mut fields: Vec<DetailField> = Vec::new();
    let mut section: Option<String> = None;

    for line in raw.lines().map(|l| l.trim_end_matches('\r')) {
        if line.trim().is_empty() || line.contains('\u{8}') {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        let trimmed = line.trim();

        // Ligne « Trouvé <nom> [<id>] » : déjà connue, on saute.
        if trimmed.ends_with(']') && trimmed.contains('[') && !trimmed.contains(':') {
            continue;
        }

        let parsed_field = trimmed.find(':').and_then(|pos| {
            let label = trimmed[..pos].trim();
            let value = trimmed[pos + 1..].trim();
            // Garde-fous : un « libellé » contenant '/' ou trop long est en
            // réalité du texte libre (URL seule, phrase de description…).
            let is_label = !label.is_empty()
                && !label.contains('/')
                && !label.eq_ignore_ascii_case("http")
                && !label.eq_ignore_ascii_case("https")
                && label.chars().count() <= 48;
            is_label.then(|| (label.to_string(), value.to_string()))
        });

        match parsed_field {
            Some((label, value)) if value.is_empty() => {
                // En-tête de sous-section (ex. « Programme d'installation : »)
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
                // Ligne de continuation (description multi-lignes)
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
    fn parse_tableau_anglais() {
        let pkgs = parse_table(SAMPLE_EN_UPGRADE);
        assert_eq!(pkgs.len(), 3, "le pied de tableau doit être filtré");
        assert_eq!(pkgs[0].id, "Mozilla.Firefox");
        assert_eq!(pkgs[0].installed_version.as_deref(), Some("127.0"));
        assert_eq!(pkgs[0].available_version.as_deref(), Some("128.0.2"));
        assert_eq!(pkgs[0].source.as_deref(), Some("winget"));
        // Nouveau depuis le multi-source : le gestionnaire est porté par le
        // paquet, et la clé est préfixée.
        assert_eq!(pkgs[0].manager, "winget");
        assert_eq!(pkgs[0].key(), "winget:Mozilla.Firefox");
        assert!(pkgs[0].can_upgrade);
    }

    #[test]
    fn parse_tableau_francais() {
        let pkgs = parse_table(SAMPLE_FR_LIST);
        assert_eq!(pkgs.len(), 3);
        assert_eq!(pkgs[1].name, "Paint.NET");
        assert_eq!(pkgs[1].available_version, None);
        // Version « Unknown » normalisée en None
        assert_eq!(pkgs[2].installed_version, None);
    }

    /// Régression v0.5.1, reprise ici pour vérifier la chaîne complète
    /// (découpage générique + filtres winget), pas seulement le parseur.
    const SAMPLE_FR_FOOTER_OVERFLOW: &str = "\
Nom                       ID                          Version      Disponible   Source
----------------------------------------------------------------------------------------
Mozilla Firefox           Mozilla.Firefox             127.0        128.0.2      winget
3 mises à niveau disponibles.
";

    #[test]
    fn pied_de_tableau_francais_ne_devient_pas_une_application() {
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
    fn parse_details_francais() {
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
    fn parse_liste_des_versions() {
        assert_eq!(
            parse_versions(SAMPLE_VERSIONS),
            vec!["8.0.4800", "7.40.3800", "7.35.3700"]
        );
    }

    #[test]
    fn sortie_vide_donne_liste_vide() {
        assert!(parse_table("").is_empty());
        assert!(parse_table("No installed package found matching input criteria.").is_empty());
        assert!(parse_versions("").is_empty());
    }
}
