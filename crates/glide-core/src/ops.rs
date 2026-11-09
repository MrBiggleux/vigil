//! File operations: copy, move, rename, new folder, recycle bin.
//!
//! Copy and move never overwrite: when a name already exists in the
//! destination, the new item gets "name (2)" — like Explorer's "keep both".

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::listing::unique_name;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transfer {
    Copy,
    Move,
}

#[derive(Debug, Clone, Default)]
pub struct Progress {
    pub total_bytes: u64,
    pub done_bytes: u64,
    pub total_items: u64,
    pub done_items: u64,
    pub current: String,
}

#[derive(Debug, Default)]
pub struct TransferReport {
    pub done_items: u64,
    pub errors: Vec<(PathBuf, String)>,
    pub cancelled: bool,
    /// Where each source ended up (for selecting them after the operation).
    pub created: Vec<PathBuf>,
}

/// Counts bytes and files so progress can be shown as a percentage.
pub fn measure(paths: &[PathBuf]) -> (u64, u64) {
    fn walk(p: &Path, bytes: &mut u64, items: &mut u64) {
        let Ok(meta) = fs::symlink_metadata(p) else {
            return;
        };
        if meta.is_dir() {
            for e in fs::read_dir(p).into_iter().flatten().flatten() {
                walk(&e.path(), bytes, items);
            }
        } else {
            *bytes += meta.len();
            *items += 1;
        }
    }
    let (mut bytes, mut items) = (0, 0);
    for p in paths {
        walk(p, &mut bytes, &mut items);
    }
    (bytes, items)
}

/// Copies or moves `sources` into `dest_dir`.
pub fn transfer(
    mode: Transfer,
    sources: &[PathBuf],
    dest_dir: &Path,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(&Progress),
) -> TransferReport {
    let mut report = TransferReport::default();
    let (total_bytes, total_items) = measure(sources);
    let mut progress = Progress {
        total_bytes,
        total_items,
        ..Default::default()
    };

    for src in sources {
        if cancel.load(Ordering::Relaxed) {
            report.cancelled = true;
            break;
        }
        let Some(name) = src.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        if mode == Transfer::Move && src.parent() == Some(dest_dir) {
            continue; // moving into the same folder: nothing to do
        }
        if dest_dir.starts_with(src) {
            report
                .errors
                .push((src.clone(), "A folder cannot be copied into itself.".into()));
            continue;
        }
        let target = dest_dir.join(unique_name(dest_dir, &name));

        // Same-volume moves are instant renames.
        if mode == Transfer::Move && fs::rename(src, &target).is_ok() {
            let (bytes, items) = measure(std::slice::from_ref(&target));
            progress.done_bytes += bytes;
            progress.done_items += items;
            on_progress(&progress);
            report.created.push(target);
            report.done_items += 1;
            continue;
        }

        match copy_tree(src, &target, cancel, &mut progress, &mut on_progress) {
            Ok(()) => {
                if mode == Transfer::Move {
                    let removed = if src.is_dir() {
                        fs::remove_dir_all(src)
                    } else {
                        fs::remove_file(src)
                    };
                    if let Err(e) = removed {
                        report.errors.push((
                            src.clone(),
                            format!("Copied, but the original could not be removed: {e}"),
                        ));
                    }
                }
                report.created.push(target);
                report.done_items += 1;
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {
                report.cancelled = true;
                let _ = if target.is_dir() {
                    fs::remove_dir_all(&target)
                } else {
                    fs::remove_file(&target)
                };
                break;
            }
            Err(e) => report.errors.push((src.clone(), friendly(&e))),
        }
    }
    report
}

fn copy_tree(
    src: &Path,
    dst: &Path,
    cancel: &AtomicBool,
    progress: &mut Progress,
    on_progress: &mut impl FnMut(&Progress),
) -> io::Result<()> {
    let meta = fs::symlink_metadata(src)?;
    if meta.is_dir() {
        fs::create_dir(dst)?;
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            copy_tree(
                &entry.path(),
                &dst.join(entry.file_name()),
                cancel,
                progress,
                on_progress,
            )?;
        }
        return Ok(());
    }

    progress.current = src
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut input = fs::File::open(src)?;
    let mut output = fs::File::create(dst)?;
    let mut buf = vec![0u8; 1 << 20];
    loop {
        if cancel.load(Ordering::Relaxed) {
            drop(output);
            let _ = fs::remove_file(dst);
            return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
        }
        let n = input.read(&mut buf)?;
        if n == 0 {
            break;
        }
        output.write_all(&buf[..n])?;
        progress.done_bytes += n as u64;
        on_progress(progress);
    }
    // Keep the original modification date, like Explorer.
    if let Ok(modified) = meta.modified() {
        let _ = output.set_modified(modified);
    }
    progress.done_items += 1;
    on_progress(progress);
    Ok(())
}

/// Renames in place. Refuses names Windows would reject.
pub fn rename(path: &Path, new_name: &str) -> Result<PathBuf, String> {
    let new_name = new_name.trim();
    validate_name(new_name)?;
    let target = path.with_file_name(new_name);
    if target == path {
        return Ok(target);
    }
    // Allow changing only the letter case on case-insensitive file systems.
    let case_only =
        target.to_string_lossy().to_lowercase() == path.to_string_lossy().to_lowercase();
    if target.exists() && !case_only {
        return Err(format!("“{new_name}” already exists here."));
    }
    fs::rename(path, &target).map_err(|e| friendly(&e))?;
    Ok(target)
}

pub fn new_folder(dir: &Path) -> Result<PathBuf, String> {
    let path = dir.join(unique_name(dir, "New folder"));
    fs::create_dir(&path).map_err(|e| friendly(&e))?;
    Ok(path)
}

pub fn new_text_file(dir: &Path) -> Result<PathBuf, String> {
    let path = dir.join(unique_name(dir, "New text document.txt"));
    fs::File::create(&path).map_err(|e| friendly(&e))?;
    Ok(path)
}

/// Sends to the Recycle Bin (reversible).
pub fn to_recycle_bin(paths: &[PathBuf]) -> Result<(), String> {
    trash::delete_all(paths).map_err(|e| e.to_string())
}

/// Deletes for good (Shift+Delete).
pub fn delete_permanently(paths: &[PathBuf]) -> Vec<(PathBuf, String)> {
    paths
        .iter()
        .filter_map(|p| {
            let r = if p.is_dir() {
                fs::remove_dir_all(p)
            } else {
                fs::remove_file(p)
            };
            r.err().map(|e| (p.clone(), friendly(&e)))
        })
        .collect()
}

pub fn validate_name(name: &str) -> Result<(), String> {
    const FORBIDDEN: &[char] = &['\\', '/', ':', '*', '?', '"', '<', '>', '|'];
    if name.is_empty() {
        return Err("The name cannot be empty.".into());
    }
    if let Some(c) = name
        .chars()
        .find(|c| FORBIDDEN.contains(c) || c.is_control())
    {
        return Err(format!("A name cannot contain “{c}”."));
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return Err("A name cannot end with a dot or a space.".into());
    }
    let stem = name.split('.').next().unwrap_or("").to_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str())
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit());
    if reserved {
        return Err(format!("“{stem}” is reserved by Windows."));
    }
    Ok(())
}

fn friendly(e: &io::Error) -> String {
    match e.kind() {
        io::ErrorKind::PermissionDenied => {
            "Access denied (the item may be open in another app or protected).".into()
        }
        io::ErrorKind::NotFound => "The item no longer exists.".into(),
        io::ErrorKind::AlreadyExists => "An item with this name already exists.".into(),
        _ if e.raw_os_error() == Some(32) => "The file is open in another app.".into(),
        _ if e.raw_os_error() == Some(112) => "There is not enough space on the disk.".into(),
        _ => e.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("glide-ops-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn copies_trees_and_keeps_both_on_conflict() {
        let root = scratch("copy");
        fs::create_dir_all(root.join("src/sub")).unwrap();
        fs::write(root.join("src/a.txt"), "aaa").unwrap();
        fs::write(root.join("src/sub/b.txt"), "bbbb").unwrap();
        fs::create_dir_all(root.join("dst")).unwrap();
        let cancel = AtomicBool::new(false);

        let mut last = Progress::default();
        let report = transfer(
            Transfer::Copy,
            &[root.join("src")],
            &root.join("dst"),
            &cancel,
            |p| last = p.clone(),
        );
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert_eq!(
            fs::read_to_string(root.join("dst/src/sub/b.txt")).unwrap(),
            "bbbb"
        );
        assert_eq!(
            (last.done_bytes, last.total_bytes, last.done_items),
            (7, 7, 2)
        );

        let again = transfer(
            Transfer::Copy,
            &[root.join("src")],
            &root.join("dst"),
            &cancel,
            |_| {},
        );
        assert_eq!(again.created, vec![root.join("dst/src (2)")]);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn moves_and_refuses_moving_into_itself() {
        let root = scratch("move");
        fs::create_dir_all(root.join("folder/inner")).unwrap();
        fs::write(root.join("file.txt"), "x").unwrap();
        let cancel = AtomicBool::new(false);

        let report = transfer(
            Transfer::Move,
            &[root.join("file.txt")],
            &root.join("folder"),
            &cancel,
            |_| {},
        );
        assert!(report.errors.is_empty());
        assert!(root.join("folder/file.txt").exists() && !root.join("file.txt").exists());

        let bad = transfer(
            Transfer::Copy,
            &[root.join("folder")],
            &root.join("folder/inner"),
            &cancel,
            |_| {},
        );
        assert_eq!(bad.errors.len(), 1);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn renames_and_validates() {
        let root = scratch("rename");
        fs::write(root.join("a.txt"), "").unwrap();
        fs::write(root.join("b.txt"), "").unwrap();
        assert!(rename(&root.join("a.txt"), "b.txt").is_err());
        assert!(rename(&root.join("a.txt"), "bad:name").is_err());
        assert!(rename(&root.join("a.txt"), "CON.txt").is_err());
        assert_eq!(
            rename(&root.join("a.txt"), "c.txt").unwrap(),
            root.join("c.txt")
        );
        assert_eq!(new_folder(&root).unwrap(), root.join("New folder"));
        assert_eq!(new_folder(&root).unwrap(), root.join("New folder (2)"));
        fs::remove_dir_all(&root).unwrap();
    }
}
