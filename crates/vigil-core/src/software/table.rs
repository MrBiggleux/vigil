//! Parseur de tableaux à colonnes de largeur fixe.
//!
//! winget et Scoop produisent tous deux un tableau texte aligné, localisé
//! selon la langue du système, sans sortie machine. Le principe : repérer la
//! ligne d'en-tête (celle qui est immédiatement suivie d'une ligne de
//! tirets), calculer la position de départ de chaque colonne EN CARACTÈRES
//! (pas en octets — les en-têtes français sont accentués), puis découper
//! chaque ligne de données à ces positions.
//!
//! Le module ne connaît RIEN à la sémantique des colonnes : il rend un
//! tableau générique, à charge de chaque source d'y retrouver ses champs.

/// Un tableau découpé : noms de colonnes normalisés + lignes de cellules.
#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    /// Noms de colonnes en minuscules, dans l'ordre.
    pub columns: Vec<String>,
    /// Une entrée par ligne de données, une cellule par colonne.
    pub rows: Vec<Vec<String>>,
}

impl Table {
    /// Indice de la première colonne dont le nom figure parmi `aliases`.
    /// Les alias couvrent les différentes langues (« name » / « nom »…).
    pub fn column(&self, aliases: &[&str]) -> Option<usize> {
        self.columns
            .iter()
            .position(|n| aliases.contains(&n.as_str()))
    }

    /// Cellule non vide d'une ligne, ou `None`.
    pub fn cell<'a>(&self, row: &'a [String], idx: Option<usize>) -> Option<&'a str> {
        idx.and_then(|i| row.get(i))
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
    }
}

/// Découpe un tableau à colonnes fixes. `None` s'il n'y a pas de tableau
/// (cas parfaitement normal : « aucune mise à jour disponible »).
pub fn parse(raw: &str) -> Option<Table> {
    let lines: Vec<&str> = raw
        .lines()
        .map(|l| l.trim_end_matches('\r'))
        // Restes de barre de progression (retours arrière, spinner)
        .filter(|l| !l.contains('\u{8}'))
        .collect();

    // L'en-tête est la ligne immédiatement suivie d'une ligne de tirets.
    let hi = lines.iter().enumerate().position(|(i, _)| {
        lines
            .get(i + 1)
            .map(|next| {
                let t = next.trim();
                // Au moins 5 tirets : une ligne de données réduite à « --- »
                // ne doit pas se faire prendre pour un soulignement d'en-tête.
                t.len() >= 5 && t.chars().all(|c| c == '-')
            })
            .unwrap_or(false)
    })?;

    let header: Vec<char> = lines[hi].chars().collect();

    // Début de chaque colonne = position où un mot commence dans l'en-tête.
    let mut starts: Vec<usize> = Vec::new();
    let mut prev_is_space = true;
    for (i, c) in header.iter().enumerate() {
        if !c.is_whitespace() && prev_is_space {
            starts.push(i);
        }
        prev_is_space = c.is_whitespace();
    }
    if starts.is_empty() {
        return None;
    }

    let columns: Vec<String> = starts
        .iter()
        .enumerate()
        .map(|(k, &s)| {
            let end = starts.get(k + 1).copied().unwrap_or(header.len());
            header[s..end]
                .iter()
                .collect::<String>()
                .trim()
                .to_lowercase()
        })
        .collect();

    let mut rows = Vec::new();
    for line in &lines[hi + 2..] {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.chars().all(|c| c == '-') {
            continue;
        }
        // Une VRAIE ligne de données respecte les frontières de colonnes : le
        // gestionnaire remplit chaque cellule d'espaces jusqu'à la suivante.
        // Une phrase de pied de tableau (« 3 mises à niveau disponibles. »)
        // coule à travers les frontières et se trahit là.
        if !is_column_aligned(line, &starts) {
            continue;
        }
        rows.push(slice_columns(line, &starts));
    }

    Some(Table { columns, rows })
}

/// La ligne respecte-t-elle les frontières de colonnes ? (caractère blanc —
/// ou fin de ligne — juste avant chaque début de colonne)
fn is_column_aligned(line: &str, starts: &[usize]) -> bool {
    let chars: Vec<char> = line.chars().collect();

    // Une vraie ligne de données atteint au moins la deuxième colonne. Un
    // pied de tableau PLUS COURT que la colonne Nom (« 3 upgrades
    // available. ») s'arrête avant, et la boucle ci-dessous le laisserait
    // passer faute de caractère à contrôler. Le pied français, lui, est assez
    // long pour déborder et se faire prendre — d'où un bug qui ne se voyait
    // qu'en anglais.
    if let Some(&second) = starts.get(1) {
        if chars.len() <= second {
            return false;
        }
    }

    for &start in &starts[1..] {
        if start == 0 || start > chars.len() {
            break; // la ligne s'arrête avant cette colonne : rien à vérifier
        }
        if !chars[start - 1].is_whitespace() {
            return false;
        }
    }
    true
}

/// Découpe une ligne aux positions de colonnes (en caractères).
fn slice_columns(line: &str, starts: &[usize]) -> Vec<String> {
    let chars: Vec<char> = line.chars().collect();
    starts
        .iter()
        .enumerate()
        .map(|(k, &start)| {
            let end = starts
                .get(k + 1)
                .copied()
                .unwrap_or(chars.len())
                .min(chars.len());
            if start >= chars.len() {
                String::new()
            } else {
                chars[start..end]
                    .iter()
                    .collect::<String>()
                    .trim()
                    .to_string()
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const EN: &str = "\
   -\r
Name                      Id                          Version      Available    Source
----------------------------------------------------------------------------------------
Mozilla Firefox           Mozilla.Firefox             127.0        128.0.2      winget
7-Zip 23.01 (x64)         7zip.7zip                   23.01        24.07        winget
3 upgrades available.
";

    #[test]
    fn colonnes_et_lignes_reconnues() {
        let t = parse(EN).expect("tableau attendu");
        assert_eq!(t.columns, ["name", "id", "version", "available", "source"]);
        assert_eq!(t.rows.len(), 2, "le pied de tableau doit être filtré");
        assert_eq!(t.rows[0][1], "Mozilla.Firefox");
        assert_eq!(t.rows[1][0], "7-Zip 23.01 (x64)");
    }

    /// Pendant du test français : le pied ANGLAIS est plus COURT que la
    /// colonne Nom, il n'a donc aucun caractère à la frontière de colonne à
    /// contrôler. Il faut le rejeter sur sa longueur.
    #[test]
    fn pied_de_tableau_anglais_trop_court_est_ignore() {
        let t = parse(EN).unwrap();
        assert!(
            !t.rows.iter().any(|r| r[0].starts_with('3')),
            "« 3 upgrades available. » ne doit pas devenir une ligne de données"
        );
    }

    #[test]
    fn recherche_de_colonne_multilingue() {
        let t = parse(EN).unwrap();
        assert_eq!(t.column(&["name", "nom"]), Some(0));
        assert_eq!(t.column(&["disponible", "available"]), Some(3));
        assert_eq!(t.column(&["éditeur"]), None);
    }

    /// Régression v0.5.1 : le pied de tableau français est plus long que la
    /// colonne Nom et déborde DANS la colonne ID (« bles. », sans espace).
    /// Seul le contrôle d'alignement le rejette — un simple filtre
    /// « ID sans espace » le laisserait passer comme application fantôme.
    const FR_FOOTER_OVERFLOW: &str = "\
Nom                       ID                          Version      Disponible   Source
----------------------------------------------------------------------------------------
Mozilla Firefox           Mozilla.Firefox             127.0        128.0.2      winget
3 mises à niveau disponibles.
";

    #[test]
    fn pied_de_tableau_francais_debordant_est_ignore() {
        let t = parse(FR_FOOTER_OVERFLOW).unwrap();
        assert_eq!(t.rows.len(), 1);
        assert_eq!(t.rows[0][1], "Mozilla.Firefox");
    }

    #[test]
    fn ligne_plus_courte_que_le_tableau() {
        // Colonnes de droite absentes : cellules vides, pas de panique.
        let raw = "\
Nom                       ID                          Version      Disponible
-----------------------------------------------------------------------------
Paint.NET                 dotPDN.PaintDotNet          5.0.13
";
        let t = parse(raw).unwrap();
        assert_eq!(t.rows[0].len(), 4);
        assert_eq!(t.rows[0][3], "");
        assert_eq!(t.cell(&t.rows[0], Some(3)), None);
        assert_eq!(t.cell(&t.rows[0], Some(2)), Some("5.0.13"));
    }

    #[test]
    fn sortie_sans_tableau() {
        assert!(parse("").is_none());
        assert!(parse("No installed package found matching input criteria.").is_none());
    }

    #[test]
    fn en_tetes_accentues_alignes_en_caracteres() {
        // « Éditeur » compte 7 caractères mais 8 octets : un découpage en
        // octets décalerait toutes les colonnes suivantes.
        let raw = "\
Éditeur      Version
--------------------
Mozilla      128.0.2
";
        let t = parse(raw).unwrap();
        assert_eq!(t.columns, ["éditeur", "version"]);
        assert_eq!(t.rows[0], ["Mozilla", "128.0.2"]);
    }
}
