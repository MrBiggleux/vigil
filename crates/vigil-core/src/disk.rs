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

/// One folder of the finished scan. A whole drive holds hundreds of
/// thousands of them and the tree stays in memory while the Storage view can
/// browse it, so the layout is compact (64 bytes plus the name): the
/// children of a folder are consecutive ids (`first_child..+child_count`,
/// see `flatten`) instead of a list of their own, counts are 32-bit.
struct Node {
    name: Box<str>,
    /// `NO_PARENT` for the root.
    parent: u32,
    first_child: u32,
    child_count: u32,
    files: u32,
    dirs: u32,
    own_files: u32,
    size: u64,
    own_size: u64,
    incomplete: bool,
}

const NO_PARENT: u32 = u32::MAX;

impl Node {
    fn parent(&self) -> Option<u32> {
        (self.parent != NO_PARENT).then_some(self.parent)
    }

    fn children(&self) -> std::ops::Range<u32> {
        self.first_child..self.first_child + self.child_count
    }
}

/// Counts beyond 4 billion (never on a real drive) are capped.
fn count(n: u64) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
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
                n.children()
                    .take(MAX_CHILDREN)
                    .map(|c| self.view(c))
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
            current = node.parent();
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
            if node.parent().is_some() {
                parts.push(&*node.name);
            }
            current = node.parent();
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
            name: n.name.to_string(),
            path: self.path_of(id).to_string_lossy().into_owned(),
            size: n.size,
            files: u64::from(n.files),
            dirs: u64::from(n.dirs),
            own_size: n.own_size,
            own_files: u64::from(n.own_files),
            has_children: n.child_count > 0,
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
    // Its own threads: all cores but one, below normal priority, so the PC (and
    // Vigil's window) stay responsive while a whole drive is read.
    let walked = match scan_threads() {
        Ok(pool) => pool.install(|| walk(root, name, &ctx)),
        Err(_) => walk(root, name, &ctx),
    };

    let nodes = flatten(walked);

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

fn scan_threads() -> Result<rayon::ThreadPool, rayon::ThreadPoolBuildError> {
    let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
    rayon::ThreadPoolBuilder::new()
        .num_threads(cores.saturating_sub(1).clamp(2, 16))
        .thread_name(|i| format!("vigil-disk-{i}"))
        // `walk` calls itself once per folder level, and rayon can stack
        // several branches on one thread.
        .stack_size(8 * 1024 * 1024)
        .start_handler(|_| crate::platform::lower_thread_priority())
        .build()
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

/// Numbers the folders breadth-first: the children of a folder get
/// consecutive ids (in the walk's order, biggest first), so a node only
/// stores where they start and how many there are. The walked tree is
/// consumed as it goes, so both don't stay in memory at full size together.
fn flatten(root: Walked) -> Vec<Node> {
    let mut nodes = Vec::with_capacity(root.dirs as usize + 1);
    let mut queue = std::collections::VecDeque::from([(root, NO_PARENT)]);
    // Ids handed out so far: the next child's id.
    let mut assigned = 1u32;
    while let Some((w, parent)) = queue.pop_front() {
        let id = nodes.len() as u32;
        let child_count = w.children.len() as u32;
        nodes.push(Node {
            name: w.name.into_boxed_str(),
            parent,
            first_child: assigned,
            child_count,
            files: count(w.files),
            dirs: count(w.dirs),
            own_files: count(w.own_files),
            size: w.size,
            own_size: w.own_size,
            incomplete: w.incomplete,
        });
        assigned += child_count;
        queue.extend(w.children.into_iter().map(|c| (c, id)));
    }
    nodes.shrink_to_fit();
    nodes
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
        .filter(|d| {
            !(cfg!(target_os = "macos")
                && is_macos_system_volume(&d.mount_point().to_string_lossy()))
        })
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

fn capitalised(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

/// APFS system volumes (macOS): `/System/Volumes/Data` is the other half of `/`
/// (same data, same space), the others (VM, Preboot, Update…) are internal.
/// Showing them would make a duplicate or pointless card.
fn is_macos_system_volume(mount: &str) -> bool {
    mount.starts_with("/System/Volumes/")
}

pub fn volume_verdict(total: u64, available: u64) -> String {
    let free_pct = crate::model::percent(available, total);
    let free = crate::format::bytes(available);
    // The system that needs room to update: named on Windows and macOS.
    let (os_en, os_fr) = if cfg!(windows) {
        ("Windows", "Windows")
    } else if cfg!(target_os = "macos") {
        ("macOS", "macOS")
    } else {
        ("the system", "le système")
    };
    if free_pct < 5.0 {
        crate::tr!(
            format!("Almost full — only {free} left. {} updates may fail and apps can misbehave.", capitalised(os_en)),
            format!(
                "Presque plein — plus que {free} de libre. Les mises à jour {} peuvent échouer et les \
                 applications mal fonctionner.",
                if os_fr == "le système" { "du système".to_string() } else { format!("de {os_fr}") }
            )
        )
    } else if free_pct < 12.0 {
        crate::tr!(
            format!("Getting full — {free} free. Keep at least 10–15% free so {os_en} can update and stay fast."),
            format!(
                "Se remplit — {free} de libre. Gardez au moins 10 à 15\u{202f}% d'espace libre pour \
                 que {os_fr} puisse se mettre à jour et rester rapide."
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
    #[test]
    fn apfs_system_volumes_are_recognised() {
        assert!(super::is_macos_system_volume("/System/Volumes/Data"));
        assert!(super::is_macos_system_volume("/System/Volumes/VM"));
        assert!(!super::is_macos_system_volume("/"));
        assert!(!super::is_macos_system_volume("/Volumes/USB"));
    }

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

    /// Folders are numbered breadth-first (children consecutive): walking
    /// down with `children` and back up with `ancestors` must agree everywhere.
    #[test]
    fn every_folder_knows_its_children_and_parents() {
        let dir = std::env::temp_dir().join(format!("vigil-disk-bfs-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for (i, top) in ["a", "b", "c"].iter().enumerate() {
            for (j, sub) in ["x", "y"].iter().enumerate() {
                write(&dir.join(top).join(sub).join("f.bin"), 10 * (i + 1) + j);
                write(&dir.join(top).join(sub).join("deep/g.bin"), 1);
            }
        }
        let tree = scan(&dir, &ScanProgress::default());
        let mut seen = 1;
        let mut stack = vec![0u32];
        while let Some(id) = stack.pop() {
            let path = tree.node(id).unwrap().path;
            for child in tree.children(id) {
                seen += 1;
                let chain = tree.ancestors(child.id);
                assert_eq!(chain.last().unwrap().id, child.id);
                assert_eq!(chain[chain.len() - 2].id, id);
                assert_eq!(
                    std::path::Path::new(&child.path).parent().unwrap(),
                    std::path::Path::new(&path)
                );
                stack.push(child.id);
            }
        }
        // root + 3 + 6 + 6 "deep" folders
        assert_eq!(seen, 16);
        assert_eq!(tree.node(0).unwrap().dirs, 15);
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
