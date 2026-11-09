//! Background work. Every job reports back on the UI thread through
//! `slint::invoke_from_event_loop`, then hands its result to `state`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use glide_core::kind::Kind;
use glide_core::listing::{self, Entry};
use glide_core::ops::{self, Transfer, TransferReport};
use glide_core::places::{self, Drive};
use glide_core::preview;
use glide_core::search::{SearchOptions, Searcher};

use crate::pane::Item;
use crate::state;

/// Identifies a pane across tab reordering: (tab id, pane index).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PaneRef {
    pub tab: u64,
    pub pane: usize,
}

fn to_ui(f: impl FnOnce() + Send + 'static) {
    let _ = slint::invoke_from_event_loop(f);
}

/// Lists everything (hidden included): panes filter on their side, so
/// showing hidden files is instant.
pub fn list(target: PaneRef, generation: u64, path: PathBuf) {
    thread::spawn(move || {
        let result = listing::list_dir_with(
            &path,
            listing::Visibility {
                hidden: true,
                protected: true,
            },
        )
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::PermissionDenied => {
                "You don't have permission to open this folder.".to_owned()
            }
            std::io::ErrorKind::NotFound => "This folder no longer exists.".to_owned(),
            _ => e.to_string(),
        });
        to_ui(move || state::on_listing(target, generation, result));
    });
}

pub fn drives() {
    thread::spawn(|| {
        let list: Vec<Drive> = places::drives();
        to_ui(move || state::on_drives(list));
    });
}

// ---------- Thumbnails ----------

pub const TILE: u32 = 160;
pub const PREVIEW: u32 = 600;

struct ThumbJob {
    path: PathBuf,
    kind: Kind,
    size: u32,
}

/// A small pool rendering thumbnails, newest requests first.
pub struct Thumbnailer {
    sender: Sender<ThumbJob>,
    wanted: Arc<Mutex<HashSet<(PathBuf, u32)>>>,
}

impl Thumbnailer {
    pub fn new() -> Self {
        let (sender, receiver) = channel::<ThumbJob>();
        let receiver = Arc::new(Mutex::new(receiver));
        let wanted = Arc::new(Mutex::new(HashSet::new()));
        let workers = thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(2)
            .clamp(2, 4);
        for _ in 0..workers {
            let receiver: Arc<Mutex<Receiver<ThumbJob>>> = receiver.clone();
            let wanted = wanted.clone();
            thread::spawn(move || loop {
                let job = match receiver.lock().map(|r| r.recv()) {
                    Ok(Ok(job)) => job,
                    _ => return,
                };
                let key = (job.path.clone(), job.size);
                if !wanted.lock().map(|w| w.contains(&key)).unwrap_or(false) {
                    continue; // the user moved on
                }
                let rendered = preview::thumbnail(&job.path, job.kind, job.size);
                if let Ok(mut w) = wanted.lock() {
                    w.remove(&key);
                }
                if let Some(rgba) = rendered {
                    to_ui(move || state::on_thumbnail(job.path, job.size, rgba));
                }
            });
        }
        Self { sender, wanted }
    }

    /// Replaces the wish list: anything not in it is dropped.
    pub fn request(&self, jobs: Vec<(PathBuf, Kind, u32)>) {
        let Ok(mut wanted) = self.wanted.lock() else {
            return;
        };
        wanted.clear();
        for (path, kind, size) in jobs {
            if wanted.insert((path.clone(), size)) {
                let _ = self.sender.send(ThumbJob { path, kind, size });
            }
        }
    }

    pub fn add(&self, path: PathBuf, kind: Kind, size: u32) {
        if let Ok(mut wanted) = self.wanted.lock() {
            if wanted.insert((path.clone(), size)) {
                let _ = self.sender.send(ThumbJob { path, kind, size });
            }
        }
    }
}

// ---------- Search ----------

pub fn search(
    target: PaneRef,
    generation: u64,
    root: PathBuf,
    query: String,
    options: SearchOptions,
    cancel: Arc<AtomicBool>,
) {
    thread::spawn(move || {
        let buffer: Arc<Mutex<Vec<Item>>> = Arc::new(Mutex::new(Vec::new()));
        let finished = Arc::new(AtomicBool::new(false));

        // Flusher: hands results to the UI in small batches, ~8 times a second.
        let flusher = {
            let buffer = buffer.clone();
            let finished = finished.clone();
            let cancel = cancel.clone();
            thread::spawn(move || loop {
                let done = finished.load(Ordering::Relaxed);
                thread::sleep(Duration::from_millis(120));
                let batch: Vec<Item> = buffer
                    .lock()
                    .map(|mut b| std::mem::take(&mut *b))
                    .unwrap_or_default();
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                if !batch.is_empty() || done {
                    to_ui(move || state::on_search_results(target, generation, batch, done));
                }
                if done {
                    return;
                }
            })
        };

        if let Some(searcher) = Searcher::new(&query, options, &cancel) {
            let root_for_sink = root.clone();
            let sink = move |hit: glide_core::search::Hit| {
                let Ok(entry) = Entry::from_path(&hit.path) else {
                    return;
                };
                let location = hit
                    .path
                    .parent()
                    .map(|p| relative(&root_for_sink, p))
                    .unwrap_or_default();
                let snippet = hit
                    .line
                    .map(|(n, text)| format!("Line {n}: {text}"))
                    .unwrap_or_default();
                if let Ok(mut b) = buffer.lock() {
                    b.push(Item {
                        entry,
                        location,
                        snippet,
                    });
                }
            };
            searcher.run(&root, &sink);
        }
        finished.store(true, Ordering::Relaxed);
        let _ = flusher.join();
    });
}

/// Where a hit is, from the searched folder: `demo\Invoices\2025`.
fn relative(root: &Path, dir: &Path) -> String {
    let base = crate::pane::display_name(root);
    match dir.strip_prefix(root) {
        Ok(rest) if rest.as_os_str().is_empty() => base,
        Ok(rest) => Path::new(&base).join(rest).display().to_string(),
        Err(_) => dir.display().to_string(),
    }
}

// ---------- File operations ----------

pub fn transfer(mode: Transfer, sources: Vec<PathBuf>, dest: PathBuf, cancel: Arc<AtomicBool>) {
    thread::spawn(move || {
        let mut last = Instant::now() - Duration::from_secs(1);
        let report: TransferReport = ops::transfer(mode, &sources, &dest, &cancel, |p| {
            if last.elapsed() >= Duration::from_millis(80) {
                last = Instant::now();
                let p = p.clone();
                to_ui(move || state::on_progress(p));
            }
        });
        let sources_parents: Vec<PathBuf> = sources
            .iter()
            .filter_map(|s| s.parent().map(Path::to_path_buf))
            .collect();
        to_ui(move || state::on_transfer_done(mode, dest, sources_parents, report));
    });
}

pub fn recycle(paths: Vec<PathBuf>) {
    thread::spawn(move || {
        let count = paths.len();
        let result = ops::to_recycle_bin(&paths);
        let parents: Vec<PathBuf> = paths
            .iter()
            .filter_map(|s| s.parent().map(Path::to_path_buf))
            .collect();
        to_ui(move || state::on_deleted(parents, count, result.err().into_iter().collect(), true));
    });
}

pub fn delete_permanently(paths: Vec<PathBuf>) {
    thread::spawn(move || {
        let count = paths.len();
        let errors: Vec<String> = ops::delete_permanently(&paths)
            .into_iter()
            .map(|(_, e)| e)
            .collect();
        let parents: Vec<PathBuf> = paths
            .iter()
            .filter_map(|s| s.parent().map(Path::to_path_buf))
            .collect();
        to_ui(move || state::on_deleted(parents, count, errors, false));
    });
}
