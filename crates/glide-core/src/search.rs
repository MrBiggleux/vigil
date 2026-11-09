//! Recursive search by name and, optionally, inside files (full text).
//!
//! Runs on all cores, streams hits as they are found, and stops promptly
//! when cancelled. Content search reads text files only (up to 20 MB each),
//! decoding UTF-8 and UTF-16 (common on Windows).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use aho_corasick::AhoCorasick;
use rayon::prelude::*;

use crate::kind::{classify, Kind};

const MAX_CONTENT_BYTES: u64 = 20 * 1024 * 1024;
pub const MAX_HITS: usize = 5000;

#[derive(Debug, Clone)]
pub struct SearchOptions {
    pub contents: bool,
    pub include_hidden: bool,
}

#[derive(Debug, Clone)]
pub struct Hit {
    pub path: PathBuf,
    pub is_dir: bool,
    /// For content matches: line number (1-based) and the line, trimmed.
    pub line: Option<(usize, String)>,
}

pub struct Searcher<'a> {
    matcher: AhoCorasick,
    options: SearchOptions,
    cancel: &'a AtomicBool,
    hits: AtomicUsize,
    pub scanned: AtomicUsize,
}

impl<'a> Searcher<'a> {
    pub fn new(query: &str, options: SearchOptions, cancel: &'a AtomicBool) -> Option<Self> {
        let query = query.trim();
        if query.is_empty() {
            return None;
        }
        let matcher = AhoCorasick::builder()
            .ascii_case_insensitive(true)
            .build([query])
            .ok()?;
        Some(Self {
            matcher,
            options,
            cancel,
            hits: AtomicUsize::new(0),
            scanned: AtomicUsize::new(0),
        })
    }

    /// Walks `root`, calling `sink` for every hit (from several threads).
    pub fn run(&self, root: &Path, sink: &(dyn Fn(Hit) + Sync)) {
        self.walk(root, sink);
    }

    fn done(&self) -> bool {
        self.cancel.load(Ordering::Relaxed) || self.hits.load(Ordering::Relaxed) >= MAX_HITS
    }

    fn emit(&self, hit: Hit, sink: &(dyn Fn(Hit) + Sync)) {
        if self.hits.fetch_add(1, Ordering::Relaxed) < MAX_HITS {
            sink(hit);
        }
    }

    fn walk(&self, dir: &Path, sink: &(dyn Fn(Hit) + Sync)) {
        if self.done() {
            return;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        let mut subdirs = Vec::new();
        let mut files = Vec::new();
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_symlink() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if !self.options.include_hidden && is_hidden_entry(&name, &entry) {
                continue;
            }
            let path = entry.path();
            let name_hit = self.matcher.is_match(&name);
            if kind.is_dir() {
                if name_hit {
                    self.emit(
                        Hit {
                            path: path.clone(),
                            is_dir: true,
                            line: None,
                        },
                        sink,
                    );
                }
                subdirs.push(path);
            } else if name_hit {
                self.emit(
                    Hit {
                        path,
                        is_dir: false,
                        line: None,
                    },
                    sink,
                );
            } else if self.options.contents {
                files.push(path);
            }
        }
        self.scanned
            .fetch_add(files.len() + subdirs.len(), Ordering::Relaxed);

        files.par_iter().for_each(|f| {
            if !self.done() {
                if let Some(line) = self.search_content(f) {
                    self.emit(
                        Hit {
                            path: f.clone(),
                            is_dir: false,
                            line: Some(line),
                        },
                        sink,
                    );
                }
            }
        });
        subdirs.par_iter().for_each(|d| self.walk(d, sink));
    }

    fn search_content(&self, path: &Path) -> Option<(usize, String)> {
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let kind = classify(&ext);
        if !(kind.is_textual() || kind == Kind::Other || kind == Kind::Vector || ext == "csv") {
            return None;
        }
        let meta = fs::metadata(path).ok()?;
        if meta.len() == 0 || meta.len() > MAX_CONTENT_BYTES {
            return None;
        }
        let bytes = fs::read(path).ok()?;
        let text = decode_text(&bytes)?;
        let m = self.matcher.find(&text)?;
        let line_no = text[..m.start()].bytes().filter(|b| *b == b'\n').count() + 1;
        let line_start = text[..m.start()].rfind('\n').map(|i| i + 1).unwrap_or(0);
        let line_end = text[m.start()..]
            .find('\n')
            .map(|i| m.start() + i)
            .unwrap_or(text.len());
        Some((
            line_no,
            snippet(&text[line_start..line_end], m.start() - line_start),
        ))
    }
}

/// Decodes UTF-8 / UTF-16 text; returns None for binary files.
pub fn decode_text(bytes: &[u8]) -> Option<String> {
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let units: Vec<u16> = rest
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return Some(String::from_utf16_lossy(&units));
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let units: Vec<u16> = rest
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        return Some(String::from_utf16_lossy(&units));
    }
    let head = &bytes[..bytes.len().min(8192)];
    if memchr::memchr(0, head).is_some() {
        return None; // NUL bytes: binary
    }
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    Some(String::from_utf8_lossy(bytes).into_owned())
}

/// Up to ~120 characters of the line, centred on the match.
fn snippet(line: &str, match_at: usize) -> String {
    let line = line.trim_end_matches('\r');
    let chars: Vec<(usize, char)> = line.char_indices().collect();
    let pos = chars.iter().position(|(i, _)| *i >= match_at).unwrap_or(0);
    let start = pos.saturating_sub(40);
    let end = (start + 120).min(chars.len());
    let mut s: String = chars[start..end]
        .iter()
        .map(|(_, c)| *c)
        .collect::<String>()
        .trim()
        .to_owned();
    if start > 0 {
        s.insert(0, '…');
    }
    if end < chars.len() {
        s.push('…');
    }
    s.replace('\t', " ")
}

#[cfg(windows)]
fn is_hidden_entry(_name: &str, entry: &fs::DirEntry) -> bool {
    use std::os::windows::fs::MetadataExt;
    entry
        .metadata()
        .map(|m| m.file_attributes() & 0x6 != 0)
        .unwrap_or(false)
}

#[cfg(not(windows))]
fn is_hidden_entry(name: &str, _entry: &fs::DirEntry) -> bool {
    name.starts_with('.')
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn finds_names_and_contents() {
        let root = std::env::temp_dir().join(format!("glide-search-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("Invoices/2024")).unwrap();
        fs::write(
            root.join("Invoices/2024/march.txt"),
            "Total due\nPayment to ACME Corp by Friday\n",
        )
        .unwrap();
        fs::write(root.join("notes.md"), "nothing here").unwrap();
        fs::write(root.join("acme-logo.png"), [0u8, 1, 2]).unwrap();
        let utf16: Vec<u8> = [0xFF, 0xFE]
            .into_iter()
            .chain("hello acme".encode_utf16().flat_map(|u| u.to_le_bytes()))
            .collect();
        fs::write(root.join("wide.log"), utf16).unwrap();

        let cancel = AtomicBool::new(false);
        let hits = Mutex::new(Vec::new());
        let sink = |h: Hit| hits.lock().unwrap().push(h);

        let names = Searcher::new(
            "acme",
            SearchOptions {
                contents: false,
                include_hidden: false,
            },
            &cancel,
        )
        .unwrap();
        names.run(&root, &sink);
        assert_eq!(hits.lock().unwrap().len(), 1, "only the file name matches");

        hits.lock().unwrap().clear();
        let full = Searcher::new(
            "ACME",
            SearchOptions {
                contents: true,
                include_hidden: false,
            },
            &cancel,
        )
        .unwrap();
        full.run(&root, &sink);
        let hits = hits.into_inner().unwrap();
        assert_eq!(hits.len(), 3);
        let march = hits.iter().find(|h| h.path.ends_with("march.txt")).unwrap();
        assert_eq!(march.line.as_ref().unwrap().0, 2);
        assert!(march.line.as_ref().unwrap().1.contains("ACME Corp"));
        assert!(hits.iter().any(|h| h.path.ends_with("wide.log")));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn snippets_are_trimmed() {
        let long = format!("{}needle{}", "a".repeat(100), "b".repeat(100));
        let s = snippet(&long, 100);
        assert!(s.starts_with('…') && s.ends_with('…') && s.contains("needle"));
    }
}
