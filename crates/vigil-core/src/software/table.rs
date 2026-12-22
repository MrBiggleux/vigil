//! Parser for tables with fixed-width columns.
//!
//! winget and Scoop both print an aligned text table, localised in the
//! system's language, with no machine output. The principle: find the header
//! line (the one immediately followed by a line of dashes), compute the start
//! position of each column IN CHARACTERS (not bytes: French headers have
//! accents), then split each data line at those positions.
//!
//! The module knows NOTHING about what the columns mean: it returns a generic
//! table, and each source finds its own fields in it.

/// A split table: normalised column names + rows of cells.
#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    /// Column names in lower case, in order.
    pub columns: Vec<String>,
    /// One entry per data line, one cell per column.
    pub rows: Vec<Vec<String>>,
}

impl Table {
    /// Index of the first column whose name is among `aliases`.
    /// The aliases cover the different languages ("name" / "nom"…).
    pub fn column(&self, aliases: &[&str]) -> Option<usize> {
        self.columns
            .iter()
            .position(|n| aliases.contains(&n.as_str()))
    }

    /// Non-empty cell of a row, or `None`.
    pub fn cell<'a>(&self, row: &'a [String], idx: Option<usize>) -> Option<&'a str> {
        idx.and_then(|i| row.get(i))
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
    }
}

/// Splits a fixed-width table. `None` if there is no table (a perfectly normal
/// case: "no update available").
pub fn parse(raw: &str) -> Option<Table> {
    let lines: Vec<&str> = raw
        .lines()
        .map(|l| l.trim_end_matches('\r'))
        // Remains of a progress bar (backspaces, spinner)
        .filter(|l| !l.contains('\u{8}'))
        .collect();

    // The header is the line immediately followed by a line of dashes.
    let hi = lines.iter().enumerate().position(|(i, _)| {
        lines
            .get(i + 1)
            .map(|next| {
                let t = next.trim();
                // At least 5 dashes: a data line reduced to "---" must not be
                // taken for a header's underline.
                t.len() >= 5 && t.chars().all(|c| c == '-')
            })
            .unwrap_or(false)
    })?;

    let header: Vec<char> = lines[hi].chars().collect();

    // Start of each column = position where a word starts in the header.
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
        // A REAL data line respects the column boundaries: the package manager
        // pads each cell with spaces up to the next one. A table footer's
        // sentence ("3 upgrades available.") runs across the boundaries, which
        // gives it away.
        if !is_column_aligned(line, &starts) {
            continue;
        }
        rows.push(slice_columns(line, &starts));
    }

    Some(Table { columns, rows })
}

/// Does the line respect the column boundaries? (a blank character, or the end
/// of the line, right before the start of each column)
fn is_column_aligned(line: &str, starts: &[usize]) -> bool {
    let chars: Vec<char> = line.chars().collect();

    // A real data line reaches at least the second column. A table footer
    // SHORTER than the Name column ("3 upgrades available.") stops before it,
    // and the loop below would let it through for lack of a character to check.
    // The French footer is long enough to overflow and get caught, hence a bug
    // that only showed in English.
    if let Some(&second) = starts.get(1) {
        if chars.len() <= second {
            return false;
        }
    }

    for &start in &starts[1..] {
        if start == 0 || start > chars.len() {
            break; // the line stops before this column: nothing to check
        }
        if !chars[start - 1].is_whitespace() {
            return false;
        }
    }
    true
}

/// Splits a line at the column positions (in characters).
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
    fn finds_columns_and_rows() {
        let t = parse(EN).expect("tableau attendu");
        assert_eq!(t.columns, ["name", "id", "version", "available", "source"]);
        assert_eq!(t.rows.len(), 2, "the table footer must be filtered out");
        assert_eq!(t.rows[0][1], "Mozilla.Firefox");
        assert_eq!(t.rows[1][0], "7-Zip 23.01 (x64)");
    }

    /// Counterpart of the French test: the ENGLISH footer is SHORTER than the
    /// Name column, so it has no character at the column boundary to check. It
    /// must be rejected on its length.
    #[test]
    fn short_english_footer_is_ignored() {
        let t = parse(EN).unwrap();
        assert!(
            !t.rows.iter().any(|r| r[0].starts_with('3')),
            "\"3 upgrades available.\" must not become a data line"
        );
    }

    #[test]
    fn finds_columns_in_several_languages() {
        let t = parse(EN).unwrap();
        assert_eq!(t.column(&["name", "nom"]), Some(0));
        assert_eq!(t.column(&["disponible", "available"]), Some(3));
        assert_eq!(t.column(&["éditeur"]), None);
    }

    /// Regression v0.5.1: the French table footer is longer than the Name
    /// column and overflows INTO the ID column ("bles.", without a space).
    /// Only the alignment check rejects it; a simple "ID without a space"
    /// filter would let it through as a ghost app.
    const FR_FOOTER_OVERFLOW: &str = "\
Nom                       ID                          Version      Disponible   Source
----------------------------------------------------------------------------------------
Mozilla Firefox           Mozilla.Firefox             127.0        128.0.2      winget
3 mises à niveau disponibles.
";

    #[test]
    fn overflowing_french_footer_is_ignored() {
        let t = parse(FR_FOOTER_OVERFLOW).unwrap();
        assert_eq!(t.rows.len(), 1);
        assert_eq!(t.rows[0][1], "Mozilla.Firefox");
    }

    #[test]
    fn line_shorter_than_the_table() {
        // Missing right-hand columns: empty cells, no panic.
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
    fn output_without_a_table() {
        assert!(parse("").is_none());
        assert!(parse("No installed package found matching input criteria.").is_none());
    }

    #[test]
    fn accented_headers_align_by_characters() {
        // "Éditeur" is 7 characters but 8 bytes: splitting in bytes would shift
        // all the following columns.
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
