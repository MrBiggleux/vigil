//! Disk space analysis, TreeSize-style: walks a folder tree in parallel and
//! keeps the size of every directory so the UI can drill down lazily.
//!
//! Symbolic links and junctions are never followed (they would count the
//! same data twice, or loop forever). Cloud placeholders (OneDrive "online
//! only" files) are counted as zero because they take no room on the disk.

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use rayon::prelude::*;
use serde::Serialize;

const LARGEST_FILES: usize = 100;
const MAX_CHILDREN: usize = 300;

/// Shared between the scanning threads and whoever displays progress.
#[derive(Default)]
pub struct ScanProgress {
    pub files: AtomicU64,
    pub dirs: AtomicU64,
    pub bytes: AtomicU64,
    pub inaccessible: AtomicU64,
    cancel: AtomicBool,
    current: Mutex<String>,
}

impl ScanProgress {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    pub fn current(&self) -> String {
        self.current.lock().map(|c| c.clone()).unwrap_or_default()
    }

    pub fn snapshot(&self) -> ScanProgressView {
        ScanProgressView {
            files: self.files.load(Ordering::Relaxed),
            dirs: self.dirs.load(Ordering::Relaxed),
            bytes: self.bytes.load(Ordering::Relaxed),
            inaccessible: self.inaccessible.load(Ordering::Relaxed),
            current: self.current(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanProgressView {
    pub files: u64,
    pub dirs: u64,
    pub bytes: u64,
    pub inaccessible: u64,
    pub current: String,
}

/// One directory, as shown in the tree.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DirView {
    pub id: u32,
    pub name: String,
    pub path: String,
    /// Total size including every sub-folder.
    pub size: u64,
    /// Number of files, recursively.
    pub files: u64,
    /// Number of sub-folders, recursively.
    pub dirs: u64,
    /// Size and count of the files sitting directly in this folder.
    pub own_size: u64,
    pub own_files: u64,
    pub has_children: bool,
    /// The folder (or part of it) could not be read.
    pub incomplete: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    pub size: u64,
    pub path: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanSummary {
    pub root: DirView,
    pub inaccessible: u64,
    pub duration_ms: u64,
    pub cancelled: bool,
}

struct Node {
    name: String,
    parent: Option<u32>,
    size: u64,
    files: u64,
    dirs: u64,
    own_size: u64,
    own_files: u64,
    incomplete: bool,
    children: Vec<u32>,
}

/// The finished scan. Directories live in a flat arena addressed by id.
pub struct DiskTree {
    root: PathBuf,
    nodes: Vec<Node>,
    largest_files: Vec<FileEntry>,
    pub summary: ScanSummary,
}

impl DiskTree {
    pub fn node(&self, id: u32) -> Option<DirView> {
        self.nodes.get(id as usize).map(|_| self.view(id))
    }

    /// Sub-folders of `id`, biggest first (already sorted during the scan).
    pub fn children(&self, id: u32) -> Vec<DirView> {
        self.nodes
            .get(id as usize)
            .map(|n| {
                n.children
                    .iter()
                    .take(MAX_CHILDREN)
                    .map(|c| self.view(*c))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// From the root down to `id`, for breadcrumbs.
    pub fn ancestors(&self, id: u32) -> Vec<DirView> {
        let mut chain = Vec::new();
        let mut current = Some(id);
        while let Some(i) = current {
            let Some(node) = self.nodes.get(i as usize) else {
                break;
            };
            chain.push(self.view(i));
            current = node.parent;
        }
        chain.reverse();
        chain
    }

    pub fn largest_files(&self) -> &[FileEntry] {
        &self.largest_files
    }

    pub fn path_of(&self, id: u32) -> PathBuf {
        let mut parts = Vec::new();
        let mut current = Some(id);
        while let Some(i) = current {
            let node = &self.nodes[i as usize];
            if node.parent.is_some() {
                parts.push(node.name.as_str());
            }
            current = node.parent;
        }
        let mut path = self.root.clone();
        for part in parts.iter().rev() {
            path.push(part);
        }
        path
    }

    fn view(&self, id: u32) -> DirView {
        let n = &self.nodes[id as usize];
        DirView {
            id,
            name: n.name.clone(),
            path: self.path_of(id).to_string_lossy().into_owned(),
            size: n.size,
            files: n.files,
            dirs: n.dirs,
            own_size: n.own_size,
            own_files: n.own_files,
            has_children: !n.children.is_empty(),
            incomplete: n.incomplete,
        }
    }
}

/// Owned tree built by the parallel walk, flattened afterwards.
struct Walked {
    name: String,
    size: u64,
    files: u64,
    dirs: u64,
    own_size: u64,
    own_files: u64,
    incomplete: bool,
    children: Vec<Walked>,
}

struct Ctx<'a> {
    progress: &'a ScanProgress,
    largest: Mutex<BinaryHeap<Reverse<(u64, PathBuf)>>>,
    /// Size a file must exceed to enter the "largest files" list.
    threshold: AtomicU64,
}

/// Scans `root` using all cores. Returns a partial tree if cancelled.
pub fn scan(root: &Path, progress: &ScanProgress) -> DiskTree {
    let started = Instant::now();
    let ctx = Ctx {
        progress,
        largest: Mutex::new(BinaryHeap::new()),
        threshold: AtomicU64::new(0),
    };
    let name = root.to_string_lossy().into_owned();
    let walked = walk(root, name, &ctx);

    let mut nodes = Vec::with_capacity(walked.dirs as usize + 1);
    flatten(walked, None, &mut nodes);

    let mut largest: Vec<FileEntry> = ctx
        .largest
        .into_inner()
        .unwrap_or_default()
        .into_iter()
        .map(|Reverse((size, path))| FileEntry {
            size,
            path: path.to_string_lossy().into_owned(),
        })
        .collect();
    largest.sort_by(|a, b| b.cmp(a));

    let mut tree = DiskTree {
        root: root.to_path_buf(),
        nodes,
        largest_files: largest,
        summary: ScanSummary {
            root: DirView {
                id: 0,
                name: String::new(),
                path: String::new(),
                size: 0,
                files: 0,
                dirs: 0,
                own_size: 0,
                own_files: 0,
                has_children: false,
                incomplete: false,
            },
            inaccessible: progress.inaccessible.load(Ordering::Relaxed),
            duration_ms: started.elapsed().as_millis() as u64,
            cancelled: progress.is_cancelled(),
        },
    };
    tree.summary.root = tree.view(0);
    tree
}

fn walk(path: &Path, name: String, ctx: &Ctx<'_>) -> Walked {
    let mut node = Walked {
        name,
        size: 0,
        files: 0,
        dirs: 0,
        own_size: 0,
        own_files: 0,
        incomplete: false,
        children: Vec::new(),
    };
    if ctx.progress.is_cancelled() {
        node.incomplete = true;
        return node;
    }
    ctx.progress.dirs.fetch_add(1, Ordering::Relaxed);
    if let Ok(mut current) = ctx.progress.current.try_lock() {
        *current = path.to_string_lossy().into_owned();
    }

    let entries = match fs::read_dir(path) {
        Ok(entries) => entries,
        Err(_) => {
            ctx.progress.inaccessible.fetch_add(1, Ordering::Relaxed);
            node.incomplete = true;
            return node;
        }
    };

    let mut subdirs = Vec::new();
    for entry in entries {
        let Ok(entry) = entry else {
            node.incomplete = true;
            continue;
        };
        // `file_type` does not follow links: junctions and symlinks are skipped.
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            subdirs.push(entry.path());
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        let size = on_disk_size(&meta);
        node.own_size += size;
        node.own_files += 1;
        ctx.progress.files.fetch_add(1, Ordering::Relaxed);
        ctx.progress.bytes.fetch_add(size, Ordering::Relaxed);
        if size > ctx.threshold.load(Ordering::Relaxed) {
            remember_large_file(ctx, size, entry.path());
        }
    }

    node.children = subdirs
        .par_iter()
        .map(|p| {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            walk(p, name, ctx)
        })
        .collect();
    node.children.sort_by_key(|c| Reverse(c.size));

    node.size = node.own_size + node.children.iter().map(|c| c.size).sum::<u64>();
    node.files = node.own_files + node.children.iter().map(|c| c.files).sum::<u64>();
    node.dirs = node.children.len() as u64 + node.children.iter().map(|c| c.dirs).sum::<u64>();
    node.incomplete |= node.children.iter().any(|c| c.incomplete);
    node
}

fn remember_large_file(ctx: &Ctx<'_>, size: u64, path: PathBuf) {
    let Ok(mut heap) = ctx.largest.lock() else {
        return;
    };
    heap.push(Reverse((size, path)));
    if heap.len() > LARGEST_FILES {
        heap.pop();
    }
    if heap.len() == LARGEST_FILES {
        if let Some(Reverse((smallest, _))) = heap.peek() {
            ctx.threshold.store(*smallest, Ordering::Relaxed);
        }
    }
}

fn flatten(walked: Walked, parent: Option<u32>, nodes: &mut Vec<Node>) -> u32 {
    let id = nodes.len() as u32;
    nodes.push(Node {
        name: walked.name,
        parent,
        size: walked.size,
        files: walked.files,
        dirs: walked.dirs,
        own_size: walked.own_size,
        own_files: walked.own_files,
        incomplete: walked.incomplete,
        children: Vec::with_capacity(walked.children.len()),
    });
    for child in walked.children {
        let child_id = flatten(child, Some(id), nodes);
        nodes[id as usize].children.push(child_id);
    }
    id
}

#[cfg(windows)]
fn on_disk_size(meta: &fs::Metadata) -> u64 {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_OFFLINE: u32 = 0x1000;
    const FILE_ATTRIBUTE_RECALL_ON_OPEN: u32 = 0x4_0000;
    const FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;
    let cloud_only = FILE_ATTRIBUTE_OFFLINE
        | FILE_ATTRIBUTE_RECALL_ON_OPEN
        | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS;
    if meta.file_attributes() & cloud_only != 0 {
        0
    } else {
        meta.len()
    }
}

#[cfg(not(windows))]
fn on_disk_size(meta: &fs::Metadata) -> u64 {
    meta.len()
}

/// A mounted drive.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VolumeInfo {
    pub name: String,
    pub mount_point: String,
    pub file_system: String,
    pub kind: String,
    pub removable: bool,
    pub total: u64,
    pub available: u64,
    /// Plain-English comment on how full it is.
    pub verdict: String,
}

pub fn volumes() -> Vec<VolumeInfo> {
    let Ok(disks) = sysinfo::Disks::new_with_refreshed_list() else {
        return Vec::new();
    };
    let mut list: Vec<VolumeInfo> = disks
        .iter()
        .filter(|d| d.total_space() > 0)
        .map(|d| {
            let total = d.total_space();
            let available = d.available_space();
            VolumeInfo {
                name: d.name().to_string_lossy().into_owned(),
                mount_point: d.mount_point().to_string_lossy().into_owned(),
                file_system: d.file_system().to_string_lossy().into_owned(),
                kind: match d.kind() {
                    sysinfo::DiskKind::SSD => "SSD".into(),
                    sysinfo::DiskKind::HDD => crate::tr!("Hard drive", "Disque dur").into(),
                    _ => crate::tr!("Drive", "Lecteur").into(),
                },
                removable: d.is_removable(),
                total,
                available,
                verdict: volume_verdict(total, available),
            }
        })
        .collect();
    list.sort_by(|a, b| a.mount_point.cmp(&b.mount_point));
    list.dedup_by(|a, b| a.mount_point == b.mount_point);
    list
}

pub fn volume_verdict(total: u64, available: u64) -> String {
    let free_pct = crate::model::percent(available, total);
    let free = crate::format::bytes(available);
    if free_pct < 5.0 {
        crate::tr!(
            format!(
                "Almost full — only {free} left. Windows updates may fail and apps can misbehave."
            ),
            format!(
                "Presque plein — plus que {free} de libre. Les mises à jour de Windows peuvent \
                 échouer et les applications mal fonctionner."
            )
        )
    } else if free_pct < 12.0 {
        crate::tr!(
            format!("Getting full — {free} free. Keep at least 10–15% free so Windows can update and stay fast."),
            format!(
                "Se remplit — {free} de libre. Gardez au moins 10 à 15\u{202f}% d'espace libre pour \
                 que Windows puisse se mettre à jour et rester rapide."
            )
        )
    } else {
        crate::tr!(
            format!("Plenty of room — {free} free."),
            format!("Largement assez de place — {free} de libre.")
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write(path: &Path, bytes: usize) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::File::create(path)
            .unwrap()
            .write_all(&vec![0u8; bytes])
            .unwrap();
    }

    #[test]
    fn sizes_add_up_and_children_are_sorted() {
        let dir = std::env::temp_dir().join(format!("vigil-disk-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        write(&dir.join("a.bin"), 100);
        write(&dir.join("small/x.bin"), 10);
        write(&dir.join("big/y.bin"), 1000);
        write(&dir.join("big/deeper/z.bin"), 500);

        let progress = ScanProgress::default();
        let tree = scan(&dir, &progress);
        let root = tree.node(0).unwrap();
        assert_eq!(root.size, 1610);
        assert_eq!(root.files, 4);
        assert_eq!(root.dirs, 3);
        assert_eq!(root.own_size, 100);

        let children = tree.children(0);
        assert_eq!(children[0].name, "big");
        assert_eq!(children[0].size, 1500);
        assert_eq!(children[1].name, "small");

        let deeper = tree.children(children[0].id)[0].clone();
        assert_eq!(
            deeper.path,
            dir.join("big").join("deeper").to_string_lossy()
        );
        assert_eq!(tree.ancestors(deeper.id).len(), 3);
        assert_eq!(tree.largest_files()[0].size, 1000);

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn missing_folder_is_reported_not_fatal() {
        let progress = ScanProgress::default();
        let tree = scan(Path::new("/definitely/not/here"), &progress);
        assert!(tree.summary.root.incomplete);
        assert_eq!(tree.summary.inaccessible, 1);
    }

    #[test]
    fn verdict_reads_naturally() {
        let gb = 1024 * 1024 * 1024;
        assert!(volume_verdict(100 * gb, 3 * gb).starts_with("Almost full"));
        assert!(volume_verdict(100 * gb, 10 * gb).starts_with("Getting full"));
        assert!(volume_verdict(100 * gb, 40 * gb).starts_with("Plenty"));
    }
}
