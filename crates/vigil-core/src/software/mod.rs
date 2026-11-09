//! Installed software and updates, merged from the Ressac app.
//!
//! Sources de paquets : le point d'extension multi-gestionnaires.
//!
//! Chaque gestionnaire (winget aujourd'hui, Chocolatey / Scoop / Store /
//! registre ensuite) implémente [`PackageSource`]. Ce module fournit le
//! trait, le registre des sources disponibles, et surtout la FUSION : c'est
//! lui qui décide que le « Firefox » de winget et celui de Chocolatey sont le
//! même logiciel, et n'en présente qu'une ligne à l'interface.
//!
//! Volontairement sans dépendance à Tauri (le suivi de progression passe par
//! une closure) : tout ce module se teste avec un simple `cargo test`.

pub mod changes;
pub mod choco;
pub mod policy;
pub mod proc;
pub mod table;
pub mod winget;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Identifiants stables des gestionnaires. Ils apparaissent dans les clés de
/// réglages persistées (`manager:id`) : **ne jamais les renommer** sans
/// prévoir une migration dans `src/lib/settings.ts`.
pub const WINGET: &str = "winget";
pub const CHOCO: &str = "choco";

/// Sentinelle pour une erreur qui n'appartient à aucun gestionnaire : le
/// frontend affiche alors le message tel quel, sans le préfixer d'un nom.
pub const NO_SOURCE: &str = "*";

/// Ordre de priorité pour désigner le gestionnaire « propriétaire » d'un
/// logiciel connu de plusieurs sources. Le premier trouvé agit ; les autres
/// sont signalés dans `also_in`.
///
/// La liste anticipe les sources à venir : `all()` n'en rend qu'une pour
/// l'instant, mais tout gestionnaire ajouté doit déjà avoir sa place ici
/// (cf. `rank`).
pub const PRIORITY: &[&str] = &[WINGET, CHOCO, "scoop", "msstore", "registry"];

/// Un paquet logiciel tel que vu par une source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Package {
    pub name: String,
    pub id: String,
    /// Gestionnaire d'origine (`winget`, `choco`, …).
    pub manager: String,
    /// Version installée (les « Unknown » de winget deviennent `None`).
    pub installed_version: Option<String>,
    /// Version disponible si une mise à jour existe.
    pub available_version: Option<String>,
    /// Sous-source déclarée par le gestionnaire (winget : `winget`/`msstore`).
    pub source: Option<String>,
    /// Éditeur, quand la source le connaît (le registre Windows le donne).
    pub publisher: Option<String>,
    /// Ressac peut-il lancer la mise à jour ? Faux pour les sources
    /// d'inventaire seul, comme le registre.
    pub can_upgrade: bool,
}

impl Package {
    /// Clé unique toutes sources confondues.
    ///
    /// Indispensable depuis le multi-source : `7zip.7zip` (winget) et
    /// `7zip.install` (Chocolatey) sont deux paquets distincts du même
    /// logiciel, et les réglages par logiciel doivent pouvoir les distinguer.
    pub fn key(&self) -> String {
        format!("{}:{}", self.manager, self.id)
    }
}

/// Un champ de détail, libellé tel que rendu par le gestionnaire (localisé).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DetailField {
    pub label: String,
    pub value: String,
}

/// Une application telle que présentée à l'interface, après fusion.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScannedApp {
    #[serde(flatten)]
    pub package: Package,
    #[serde(rename = "hasUpdate")]
    pub has_update: bool,
    /// Autres gestionnaires qui connaissent ce même logiciel.
    #[serde(rename = "alsoIn")]
    pub also_in: Vec<String>,
}

/// Échec d'une source, remonté sans faire échouer l'analyse entière.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SourceError {
    pub manager: String,
    pub message: String,
}

/// Résultat complet d'une analyse.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScanResult {
    pub apps: Vec<ScannedApp>,
    /// Une source en panne ne doit pas vider la liste : on affiche les
    /// autres et on signale celle qui a échoué.
    pub errors: Vec<SourceError>,
}

/// Abstraction d'un gestionnaire de paquets.
pub trait PackageSource: Send + Sync {
    /// Identifiant stable (cf. constantes ci-dessus).
    fn id(&self) -> &'static str;

    /// Le gestionnaire est-il installé sur cette machine ?
    fn is_available(&self) -> bool;

    /// Toutes les applications qu'il connaît comme installées.
    fn installed(&self) -> Result<Vec<Package>, String>;

    /// Celles pour lesquelles une version plus récente existe.
    fn upgradable(&self) -> Result<Vec<Package>, String>;

    /// Détails d'un paquet : paires libellé/valeur localisées.
    fn details(&self, _id: &str) -> Result<Vec<DetailField>, String> {
        Ok(Vec::new())
    }

    /// Versions publiées, de la plus récente à la plus ancienne. Vide quand
    /// le gestionnaire ne sait pas répondre : l'interface masque alors le
    /// choix « rester sur la version majeure ».
    fn versions(&self, _id: &str) -> Result<Vec<String>, String> {
        Ok(Vec::new())
    }

    /// Lance la mise à jour, en relayant chaque ligne de sortie à `on_line`.
    /// `version` cible une build précise (chemins de mise à jour).
    fn upgrade(
        &self,
        id: &str,
        version: Option<&str>,
        on_line: &mut dyn FnMut(&str),
    ) -> Result<bool, String>;
}

/// Toutes les sources connues, disponibles ou non.
pub fn all() -> Vec<Box<dyn PackageSource>> {
    vec![Box::new(winget::WingetSource), Box::new(choco::ChocoSource)]
}

/// Les sources réellement interrogeables : présentes sur la machine ET non
/// désactivées par l'utilisateur (une entrée absente vaut « activée »).
pub fn active(enabled: &BTreeMap<String, bool>) -> Vec<Box<dyn PackageSource>> {
    all()
        .into_iter()
        .filter(|s| *enabled.get(s.id()).unwrap_or(&true) && s.is_available())
        .collect()
}

/// État de chaque source connue, pour la page Paramètres.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SourceInfo {
    pub id: &'static str,
    /// Le gestionnaire est-il installé sur cette machine ?
    pub available: bool,
}

/// Inventaire des sources, détectées ou non — c'est ce qui permet de
/// proposer « Chocolatey n'est pas installé » plutôt qu'une case morte sans
/// explication.
pub fn describe() -> Vec<SourceInfo> {
    all()
        .into_iter()
        .map(|s| SourceInfo {
            id: s.id(),
            available: s.is_available(),
        })
        .collect()
}

/// Retrouve une source par son identifiant.
pub fn by_id(manager: &str) -> Option<Box<dyn PackageSource>> {
    all().into_iter().find(|s| s.id() == manager)
}

// ---------------------------------------------------------------------------
// Analyse et fusion
// ---------------------------------------------------------------------------

/// Interroge toutes les sources fournies **en parallèle** et fusionne.
///
/// Chaque source tourne sur son propre thread : `winget list` seul prend déjà
/// plusieurs secondes, les enchaîner ferait grimper le temps d'analyse
/// linéairement avec le nombre de gestionnaires installés.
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
            // Note : le profil release compile avec `panic = "abort"`, une
            // panique dans un thread de source abat donc tout le processus et
            // ce repli ne joue qu'en debug et sous `cargo test`.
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

    // Aucune source détectée = aucune erreur remontée, donc une liste vide qui
    // ressemble à s'y méprendre à « rien d'installé ». Il faut le dire : sans
    // ça, le watcher écraserait un cache valide et le tray remettrait son
    // compteur à zéro, sans que rien ne l'explique à l'utilisateur.
    if sources.is_empty() {
        errors.push(SourceError {
            // Sentinelle : cette erreur n'appartient à AUCUN gestionnaire.
            // L'attribuer à winget serait trompeur, surtout si c'est
            // justement winget que l'utilisateur vient de décocher.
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

/// Interroge UNE source et croise sa liste installée avec ses mises à jour.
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
                    // La commande « upgrade » a l'information la plus fraîche
                    // sur la version disponible.
                    available_version: up
                        .and_then(|u| u.available_version.clone())
                        .or(p.available_version),
                    ..p
                },
                also_in: Vec::new(),
            }
        })
        .collect();

    // Cas rare mais réel : signalé par « upgrade » et absent de « list ».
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

/// Fusionne les doublons entre gestionnaires, puis trie par nom.
///
/// Deux entrées ne sont fusionnées que si elles viennent de gestionnaires
/// DIFFÉRENTS, portent le même nom normalisé **et** la même version
/// installée. Ces garde-fous sont volontairement stricts : un doublon
/// affiché est un défaut cosmétique, une fusion abusive fait DISPARAÎTRE un
/// logiciel de la liste — et personne ne remarque ce qui manque.
fn dedupe(apps: Vec<ScannedApp>) -> Vec<ScannedApp> {
    let mut kept: Vec<ScannedApp> = Vec::new();

    for app in apps {
        let norm = normalize_name(&app.package.name);
        // On cherche un INDICE et non une référence mutable : `kept` doit
        // rester librement empruntable pour le `push` de la branche « aucun
        // équivalent trouvé ».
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
        // Une mise à jour vue par n'importe quelle source compte.
        winner.has_update |= app.has_update;
        // Reprend les gestionnaires déjà rattachés au perdant : à trois
        // sources, les oublier ferait mentir la mention « aussi disponible ».
        winner.also_in.append(&mut app.also_in);

        // Le gestionnaire le plus prioritaire garde la main ; l'autre est
        // simplement mentionné.
        if rank(&app.package.manager) < rank(&winner.package.manager) {
            let loser = std::mem::replace(&mut winner.package, app.package);
            // Le nouveau vainqueur ne connaît pas forcément la version
            // disponible que l'autre avait vue : `has_update` sans
            // `available_version` afficherait « mise à jour » sans dire vers
            // quoi.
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

/// Rang de priorité d'un gestionnaire (petit = prioritaire).
///
/// Tout gestionnaire rendu par [`all`] DOIT figurer dans [`PRIORITY`] : sans
/// ça, deux inconnus obtiennent le même rang et c'est l'ordre d'arrivée qui
/// décide lequel agit — un comportement stable en apparence, mais qui
/// changerait au premier réordonnancement de `all()`.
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

/// Longueur minimale pour qu'un nom court soit reconnu dans un nom long.
/// En dessous, le risque de collision devient réel (« git » se retrouve dans
/// « github desktop », « vlc » n'a rien à voir avec autre chose).
const MIN_CONTAINED_LEN: usize = 4;

/// Deux noms normalisés désignent-ils le même logiciel ?
///
/// L'égalité stricte ne suffit pas : Chocolatey n'expose que l'identifiant du
/// paquet (« firefox ») là où winget donne le nom commercial (« Mozilla
/// Firefox »). On accepte donc qu'un nom court soit CONTENU dans un plus
/// long, à condition qu'il soit assez distinctif.
///
/// L'appelant impose en plus une version installée identique, et c'est ce qui
/// rend l'heuristique tenable : « Firefox Developer Edition » contient bien
/// « firefox », mais n'a jamais le même numéro de version que Firefox.
fn same_software(a: &str, b: &str) -> bool {
    if a.is_empty() || b.is_empty() {
        return false;
    }
    if a == b {
        return true;
    }
    // Tri par octets : si l'un est contenu dans l'autre, il est forcément le
    // plus court en octets aussi — l'ordre ne peut donc pas se tromper là où
    // une inclusion est possible.
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    short.chars().count() >= MIN_CONTAINED_LEN && long.contains(short)
}

/// Ramène un nom d'application à une forme comparable entre gestionnaires.
///
/// « 7-Zip 23.01 (x64) » (winget) et « 7zip » (Chocolatey) doivent se
/// rejoindre : on retire les suffixes d'architecture, les jetons qui sont des
/// numéros de version, puis toute la ponctuation.
fn normalize_name(name: &str) -> String {
    let mut s = name.trim().to_lowercase();

    for suffix in [
        "(x64)", "(x86)", "(64-bit)", "(32-bit)", "(64 bit)", "(32 bit)", "(arm64)",
    ] {
        s = s.replace(suffix, " ");
    }
    // winget tronque les noms trop longs par une ellipse : on ne peut plus
    // rien en tirer de fiable, mieux vaut refuser la fusion. Test sur la
    // chaîne ÉBARBÉE : le retrait des suffixes ci-dessus laisse des espaces
    // en fin, qui masqueraient l'ellipse.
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

/// Le jeton ressemble-t-il à un numéro de version (« 23.01 », « v5.0 ») ?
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
    fn cle_prefixee_par_le_gestionnaire() {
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
    fn normalisation_rapproche_les_variantes() {
        assert_eq!(normalize_name("7-Zip 23.01 (x64)"), "7zip");
        assert_eq!(normalize_name("7zip"), "7zip");
        assert_eq!(normalize_name("Mozilla Firefox"), "mozillafirefox");
        assert_eq!(
            normalize_name("Visual Studio Code (64-bit)"),
            "visualstudiocode"
        );
    }

    #[test]
    fn nom_tronque_par_winget_refuse_la_fusion() {
        // Sans le nom complet, toute fusion serait un coup de dé.
        assert_eq!(
            normalize_name("Microsoft Visual C++ 2015-2022 Redistri…"),
            ""
        );
    }

    #[test]
    fn un_chiffre_en_tete_de_nom_n_est_pas_une_version() {
        assert_eq!(normalize_name("1Password"), "1password");
        assert!(looks_like_version("23.01"));
        assert!(looks_like_version("v5.0"));
        assert!(!looks_like_version("7-zip"));
        assert!(!looks_like_version("x64"));
    }

    #[test]
    fn nom_court_reconnu_dans_un_nom_long() {
        // Chocolatey ne connaît que « firefox », winget « Mozilla Firefox ».
        assert!(same_software("firefox", "mozillafirefox"));
        assert!(same_software("7zip", "7zip"));
        // Trop court pour être distinctif : on refuse.
        assert!(!same_software("git", "githubdesktop"));
        assert!(!same_software("", "firefox"));
        assert!(!same_software("audacity", "notepadplusplus"));
    }

    #[test]
    fn firefox_choco_et_winget_fusionnent() {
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
    fn edition_differente_ne_fusionne_pas_grace_a_la_version() {
        // « Firefox Developer Edition » CONTIENT « firefox » : c'est la
        // version installée qui les sépare, d'où l'importance du garde-fou.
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
    fn fusion_entre_deux_gestionnaires() {
        let apps = vec![
            app(pkg("choco", "7zip", "7zip.install", "23.01"), false),
            app(
                pkg("winget", "7-Zip 23.01 (x64)", "7zip.7zip", "23.01"),
                true,
            ),
        ];
        let out = dedupe(apps);
        assert_eq!(out.len(), 1, "un seul 7-Zip attendu");
        // winget est prioritaire : c'est lui qui agira
        assert_eq!(out[0].package.manager, "winget");
        assert_eq!(out[0].also_in, ["choco"]);
        // La mise à jour vue par winget est conservée
        assert!(out[0].has_update);
    }

    #[test]
    fn jamais_de_fusion_a_l_interieur_d_une_meme_source() {
        // Deux versions de Python installées côte à côte : deux lignes.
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
    fn versions_installees_differentes_ne_fusionnent_pas() {
        let apps = vec![
            app(pkg("winget", "Firefox", "Mozilla.Firefox", "130.0"), false),
            app(pkg("choco", "Firefox", "firefox", "128.0"), false),
        ];
        assert_eq!(
            dedupe(apps).len(),
            2,
            "versions différentes = deux installations"
        );
    }

    #[test]
    fn tri_alphabetique_insensible_a_la_casse() {
        let apps = vec![
            app(pkg("winget", "zoom", "Zoom.Zoom", "6.0"), false),
            app(pkg("winget", "Audacity", "Audacity.Audacity", "3.5"), false),
        ];
        let out = dedupe(apps);
        assert_eq!(out[0].package.name, "Audacity");
        assert_eq!(out[1].package.name, "zoom");
    }
}
