//! Reading folders quickly and sorting them the way people expect.

use std::cmp::Ordering;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::kind::{classify, describe, Kind};

#[derive(Debug, Clone)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub created: Option<SystemTime>,
    pub kind: Kind,
    /// Lower-case extension without the dot ("" for folders).
    pub ext: String,
    pub hidden: bool,
    /// Protected operating system file (hidden + system on Windows).
    pub system: bool,
    pub readonly: bool,
    pub description: String,
}

impl Entry {
    pub fn from_path(path: &Path) -> io::Result<Self> {
        let meta = fs::metadata(path)?;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        Ok(Self::build(name, path.to_path_buf(), &meta))
    }

    fn build(name: String, path: PathBuf, meta: &fs::Metadata) -> Self {
        let is_dir = meta.is_dir();
        let ext = if is_dir {
            String::new()
        } else {
            Path::new(&name)
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default()
        };
        let kind = if is_dir { Kind::Folder } else { classify(&ext) };
        let (hidden, system) = hidden_flags(&name, meta);
        Entry {
            hidden,
            system,
            readonly: meta.permissions().readonly(),
            description: describe(kind, &ext),
            size: if is_dir { 0 } else { meta.len() },
            modified: meta.modified().ok(),
            created: meta.created().ok(),
            name,
            path,
            is_dir,
            kind,
            ext,
        }
    }
}

#[cfg(windows)]
fn hidden_flags(_name: &str, meta: &fs::Metadata) -> (bool, bool) {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN: u32 = 0x2;
    const SYSTEM: u32 = 0x4;
    let attrs = meta.file_attributes();
    let hidden = attrs & HIDDEN != 0;
    (hidden, hidden && attrs & SYSTEM != 0)
}

#[cfg(not(windows))]
fn hidden_flags(name: &str, _meta: &fs::Metadata) -> (bool, bool) {
    (name.starts_with('.'), false)
}

/// What to show, following Explorer's two settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Visibility {
    pub hidden: bool,
    pub protected: bool,
}

impl Visibility {
    pub fn shows(&self, e: &Entry) -> bool {
        (!e.hidden || self.hidden) && (!e.system || self.protected)
    }
}

/// Lists a folder. Symbolic links are followed for their target's metadata,
/// like Explorer does; unreadable entries are skipped.
pub fn list_dir(dir: &Path, show_hidden: bool) -> io::Result<Vec<Entry>> {
    list_dir_with(
        dir,
        Visibility {
            hidden: show_hidden,
            protected: show_hidden,
        },
    )
}

/// Lists everything `visibility` allows. Pass both flags `true` to get every
/// entry and filter later (instant show/hide toggling).
pub fn list_dir_with(dir: &Path, visibility: Visibility) -> io::Result<Vec<Entry>> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir)? {
        let Ok(entry) = entry else { continue };
        let path = entry.path();
        let meta = match fs::metadata(&path).or_else(|_| entry.metadata()) {
            Ok(m) => m,
            Err(_) => continue,
        };
        let e = Entry::build(
            entry.file_name().to_string_lossy().into_owned(),
            path,
            &meta,
        );
        if visibility.shows(&e) {
            out.push(e);
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortKey {
    Name,
    Modified,
    Kind,
    Size,
    Created,
    Extension,
}

/// Folders first, then by `key`; ties broken by natural name order.
pub fn sort(entries: &mut [Entry], key: SortKey, ascending: bool) {
    entries.sort_by(|a, b| {
        b.is_dir.cmp(&a.is_dir).then_with(|| {
            let ord = match key {
                SortKey::Name => Ordering::Equal,
                SortKey::Modified => a.modified.cmp(&b.modified),
                SortKey::Kind => a.description.cmp(&b.description),
                SortKey::Size => a.size.cmp(&b.size),
                SortKey::Created => a.created.cmp(&b.created),
                SortKey::Extension => a.ext.cmp(&b.ext),
            }
            .then_with(|| natural_cmp(&a.name, &b.name));
            if ascending {
                ord
            } else {
                ord.reverse()
            }
        })
    });
}

/// "file2" < "file10", case-insensitive — what humans expect.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let na = take_number(&mut a);
                let nb = take_number(&mut b);
                let ord = na
                    .trim_start_matches('0')
                    .len()
                    .cmp(&nb.trim_start_matches('0').len())
                    .then_with(|| na.trim_start_matches('0').cmp(nb.trim_start_matches('0')));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(x), Some(y)) => {
                let ord = x.to_lowercase().cmp(y.to_lowercase());
                if ord != Ordering::Equal {
                    return ord;
                }
                a.next();
                b.next();
            }
        }
    }
}

fn take_number(it: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    let mut s = String::new();
    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
        s.push(c);
        it.next();
    }
    s
}

/// A name that does not exist yet in `dir`: "New folder", "New folder (2)"…
pub fn unique_name(dir: &Path, wanted: &str) -> String {
    if !dir.join(wanted).exists() {
        return wanted.to_owned();
    }
    let p = Path::new(wanted);
    let (stem, ext) = match (p.file_stem(), p.extension()) {
        (Some(s), Some(e)) => (
            s.to_string_lossy().into_owned(),
            format!(".{}", e.to_string_lossy()),
        ),
        _ => (wanted.to_owned(), String::new()),
    };
    (2..)
        .map(|n| format!("{stem} ({n}){ext}"))
        .find(|candidate| !dir.join(candidate).exists())
        .expect("an unused name exists")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_order() {
        let mut names = vec!["file10.txt", "File2.txt", "file1.txt", "alpha", "file02b"];
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(
            names,
            vec!["alpha", "file1.txt", "File2.txt", "file02b", "file10.txt"]
        );
    }

    #[test]
    fn lists_sorts_and_names() {
        let dir = std::env::temp_dir().join(format!("glide-list-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("zeta")).unwrap();
        fs::write(dir.join("b.txt"), "hello").unwrap();
        fs::write(dir.join("a10.png"), "x").unwrap();
        fs::write(dir.join("a9.png"), "xyz").unwrap();
        fs::write(dir.join(".secret"), "").unwrap();

        let mut entries = list_dir(&dir, false).unwrap();
        sort(&mut entries, SortKey::Name, true);
        let names: Vec<_> = entries.iter().map(|e| e.name.as_str()).collect();
        if cfg!(windows) {
            assert_eq!(names, vec!["zeta", ".secret", "a9.png", "a10.png", "b.txt"]);
        } else {
            assert_eq!(names, vec!["zeta", "a9.png", "a10.png", "b.txt"]);
        }
        assert_eq!(entries[0].kind, Kind::Folder);

        sort(&mut entries, SortKey::Size, false);
        assert_eq!(entries[0].name, "zeta", "folders stay first");
        assert_eq!(entries[1].name, "b.txt");

        assert_eq!(unique_name(&dir, "b.txt"), "b (2).txt");
        assert_eq!(unique_name(&dir, "zeta"), "zeta (2)");
        assert_eq!(unique_name(&dir, "new"), "new");
        fs::remove_dir_all(&dir).unwrap();
    }
}
