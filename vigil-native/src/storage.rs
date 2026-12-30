//! The Storage page: drives, a folder-size scan (vigil-core's parallel
//! scanner, run by vigil-app on its own thread) and the safe clean-up.
//!
//! The scan reports progress as events a few times a second; the tree is
//! read from the finished scan only for the folders on screen.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use vigil_app::storage::{self as app_storage, StorageState};
use vigil_app::{Channel, Ctx};
use vigil_core::cleanup::{CleanupEstimate, CleanupResult};
use vigil_core::disk::{DirView, FileEntry, ScanSummary, VolumeInfo};
use vigil_core::tr;

use crate::fmt::{bytes, int, num, pct};
use crate::mock;
use crate::mock_admin::{self, MockTree, Target};
use crate::{AppWindow, BigFile, CleanTarget, Crumb, StackSeg, StoragePage, TreeRow, VolumeRow};

thread_local! {
    static PAGE: RefCell<Option<Page>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut Page) -> R) -> Option<R> {
    PAGE.with(|p| p.borrow_mut().as_mut().map(f))
}

fn ss(s: impl Into<SharedString>) -> SharedString {
    s.into()
}

fn ratio(part: u64, whole: u64) -> f64 {
    if whole == 0 {
        0.0
    } else {
        part as f64 * 100.0 / whole as f64
    }
}

/// At most this many rows in the tree (a folder can hold thousands).
const MAX_ROWS: usize = 800;
/// Files listed in a folder, biggest first; the others in one line.
const FILES_SHOWN: usize = 50;

/// The files sitting directly in a folder, read from the disk when asked for
/// (the scan keeps only folders: a whole drive has millions of files).
pub(crate) enum FolderFiles {
    Loading,
    /// Biggest first: (name, size); then how many more and their size.
    Ready(Vec<(String, u64)>, u64, u64),
    Failed,
}

/// Reads a folder's files (off the UI thread).
fn read_files(path: &str) -> FolderFiles {
    let Ok(dir) = std::fs::read_dir(path) else {
        return FolderFiles::Failed;
    };
    let mut all: Vec<(String, u64)> = dir
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            // DirEntry's metadata is free on Windows (it comes with the listing).
            let m = e.metadata().ok()?;
            m.is_file()
                .then(|| (e.file_name().to_string_lossy().into_owned(), m.len()))
        })
        .collect();
    all.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let rest: Vec<(String, u64)> = all.split_off(all.len().min(FILES_SHOWN));
    FolderFiles::Ready(all, rest.len() as u64, rest.iter().map(|f| f.1).sum())
}

struct Page {
    ctx: Ctx,
    ui: slint::Weak<AppWindow>,
    volumes: Vec<VolumeInfo>,
    /// 0 nothing yet, 1 scanning, 2 done.
    phase: i32,
    scan_path: String,
    error: String,
    summary: Option<ScanSummary>,
    focus: u32,
    expanded: HashSet<u32>,
    /// Every open folder lists its files ("Show files").
    show_files: bool,
    /// Folders whose files are listed (their "N files" line was opened).
    files_open: HashSet<u32>,
    folder_files: HashMap<u32, FolderFiles>,
    /// The last tree stopped at `MAX_ROWS`.
    truncated: bool,
    cache: HashMap<u32, Vec<DirView>>,
    largest: Vec<FileEntry>,
    // The simulated drive (VIGIL_MOCK=1) and its fake scan.
    mock_tree: Option<MockTree>,
    mock_timer: slint::Timer,
    mock_step: u32,
    // Clean-up.
    targets: Vec<Target>,
    estimates: HashMap<String, CleanupEstimate>,
    selected: HashSet<String>,
    /// 0 ready, 1 cleaning, 2 done.
    clean_phase: i32,
    results: HashMap<String, CleanupResult>,
    clean_req: u64,
}

impl Page {
    fn page<'a>(&self, ui: &'a AppWindow) -> StoragePage<'a> {
        ui.global::<StoragePage>()
    }

    fn state(&self) -> &'static Arc<StorageState> {
        self.ctx.state::<Arc<StorageState>>()
    }

    fn children(&mut self, id: u32) -> Vec<DirView> {
        if let Some(c) = self.cache.get(&id) {
            return c.clone();
        }
        let list = match &self.mock_tree {
            Some(t) if mock::enabled() => t.children(id),
            _ => app_storage::disk_children(id, self.state()).unwrap_or_default(),
        };
        self.cache.insert(id, list.clone());
        list
    }

    fn ancestors(&self, id: u32) -> Vec<DirView> {
        match &self.mock_tree {
            Some(t) if mock::enabled() => t.ancestors(id),
            _ => app_storage::disk_ancestors(id, self.state()).unwrap_or_default(),
        }
    }

    fn redraw(&mut self) {
        if let Some(ui) = self.ui.upgrade() {
            self.render(&ui);
        }
    }

    fn open(&mut self) {
        self.volumes = if mock::enabled() {
            mock_admin::volumes()
        } else {
            app_storage::disk_volumes()
        };
        if self.targets.is_empty() {
            self.load_targets();
        }
        self.redraw();
    }

    // ---------- the scan ----------

    fn analyze(&mut self, path: String) {
        if self.phase == 1 {
            return;
        }
        self.error.clear();
        self.scan_path = path.clone();
        if mock::enabled() {
            self.phase = 1;
            self.mock_step = 0;
            self.mock_tree = Some(mock_admin::mock_tree());
            self.render_progress(0, 0, 0, String::new());
            self.mock_timer.start(
                slint::TimerMode::Repeated,
                Duration::from_millis(250),
                || {
                    with(|p| p.mock_tick());
                },
            );
            self.redraw();
            return;
        }
        match app_storage::disk_scan_start(path, self.ctx.clone(), self.state()) {
            Ok(()) => {
                self.phase = 1;
                self.render_progress(0, 0, 0, String::new());
            }
            Err(e) => self.error = e,
        }
        self.redraw();
    }

    fn mock_tick(&mut self) {
        self.mock_step += 1;
        let f = (self.mock_step as f64 / 14.0).min(1.0);
        let Some(tree) = self.mock_tree.as_ref() else {
            return;
        };
        let total = tree.root();
        let current = tree.nodes[((self.mock_step * 3) as usize).min(tree.nodes.len() - 1)]
            .0
            .path
            .clone();
        self.render_progress(
            (total.size as f64 * f) as u64,
            (total.files as f64 * f) as u64,
            (total.dirs as f64 * f) as u64,
            current,
        );
        if f >= 1.0 {
            self.mock_timer.stop();
            let summary = mock_admin::scan_summary(tree, false);
            self.done(summary, mock_admin::largest_files());
        }
    }

    fn render_progress(&self, measured: u64, files: u64, dirs: u64, current: String) {
        let Some(ui) = self.ui.upgrade() else { return };
        let page = self.page(&ui);
        let path = &self.scan_path;
        page.set_scan_title(ss(tr!(
            format!("Analyzing {path}"),
            format!("Analyse de {path}")
        )));
        page.set_scan_current(ss(if current.is_empty() {
            tr!("Starting…", "Démarrage…").to_owned()
        } else {
            current
        }));
        page.set_scan_measured(ss(bytes(measured)));
        page.set_scan_files(ss(int(files)));
        page.set_scan_folders(ss(int(dirs)));
    }

    fn on_progress(&self) {
        if self.phase != 1 || mock::enabled() {
            return;
        }
        if let Some(p) = self.state().progress() {
            self.render_progress(p.bytes, p.files, p.dirs, p.current);
        }
    }

    fn on_done(&mut self) {
        if mock::enabled() {
            return;
        }
        let Some(summary) = self.state().summary() else {
            return;
        };
        let largest = app_storage::disk_largest_files(self.state()).unwrap_or_default();
        self.done(summary, largest);
    }

    fn done(&mut self, summary: ScanSummary, largest: Vec<FileEntry>) {
        self.phase = 2;
        self.cache.clear();
        self.expanded.clear();
        self.files_open.clear();
        self.folder_files.clear();
        self.focus = summary.root.id;
        self.summary = Some(summary);
        self.largest = largest;
        self.publish();
        self.volumes = if mock::enabled() {
            mock_admin::volumes()
        } else {
            app_storage::disk_volumes()
        };
        self.redraw();
    }

    fn cancel(&mut self) {
        if mock::enabled() {
            self.mock_timer.stop();
            if let Some(tree) = self.mock_tree.as_ref() {
                let summary = mock_admin::scan_summary(tree, true);
                self.done(summary, mock_admin::largest_files());
            }
            return;
        }
        app_storage::disk_scan_cancel(self.state());
    }

    // ---------- what is shown ----------

    fn render(&mut self, ui: &AppWindow) {
        let page = self.page(ui);
        page.set_phase(self.phase);
        page.set_error(ss(&self.error));
        page.set_volumes(ModelRc::new(VecModel::from(
            self.volumes
                .iter()
                .map(|v| {
                    let used = ratio(v.total.saturating_sub(v.available), v.total);
                    VolumeRow {
                        mount: ss(&v.mount_point),
                        name: ss(&v.name),
                        meta: ss(format!(
                            "{} · {} · {}",
                            v.kind,
                            v.file_system,
                            bytes(v.total)
                        )),
                        fill: (used / 100.0) as f32,
                        tone: if used >= 93.0 {
                            2
                        } else if used >= 85.0 {
                            1
                        } else {
                            0
                        },
                        verdict: ss(&v.verdict),
                    }
                })
                .collect::<Vec<_>>(),
        )));
        if self.phase == 2 {
            self.result(ui);
        }
        self.cleanup(ui);
    }

    fn result(&mut self, ui: &AppWindow) {
        let Some(summary) = self.summary.clone() else {
            return;
        };
        let page = self.page(ui);
        let crumbs = self.ancestors(self.focus);
        let Some(focus) = crumbs.last().cloned() else {
            return;
        };
        page.set_focus(self.focus as i32);
        page.set_crumbs(ModelRc::new(VecModel::from(
            crumbs
                .iter()
                .map(|c| Crumb {
                    id: c.id as i32,
                    name: ss(&c.name),
                })
                .collect::<Vec<_>>(),
        )));
        let fr = vigil_core::i18n::is_fr();
        let s = |n: u64| if n > 1 || (n == 0 && !fr) { "s" } else { "" };
        page.set_focus_summary(ss(tr!(
            format!(
                "{} · {} file{} · {} folder{}",
                bytes(focus.size),
                int(focus.files),
                s(focus.files),
                int(focus.dirs),
                s(focus.dirs)
            ),
            format!(
                "{} · {} fichier{} · {} dossier{}",
                bytes(focus.size),
                int(focus.files),
                s(focus.files),
                int(focus.dirs),
                s(focus.dirs)
            )
        )));
        // The bar of the six biggest sub-folders.
        let kids = self.children(focus.id);
        let top: Vec<&DirView> = kids.iter().take(6).collect();
        let mut start = 0.0f32;
        let segs: Vec<StackSeg> = top
            .iter()
            .enumerate()
            .map(|(i, c)| StackSeg {
                start: {
                    let s = start;
                    start += (ratio(c.size, focus.size) / 100.0) as f32;
                    s
                },
                fill: (ratio(c.size, focus.size) / 100.0) as f32,
                slot: i as i32,
                label: ss(&c.name),
                share: ss(pct(ratio(c.size, focus.size), 0)),
            })
            .collect();
        let rest = focus.size.saturating_sub(top.iter().map(|c| c.size).sum());
        page.set_stack_rest((ratio(rest, focus.size) / 100.0) as f32);
        page.set_legend_a(ModelRc::new(VecModel::from(
            segs.iter().take(4).cloned().collect::<Vec<_>>(),
        )));
        page.set_legend_b(ModelRc::new(VecModel::from(
            segs.iter().skip(4).cloned().collect::<Vec<_>>(),
        )));
        page.set_stack(ModelRc::new(VecModel::from(segs)));
        let mut meta = String::new();
        if summary.cancelled {
            meta.push_str(tr!(
                "Stopped early: the figures are partial. ",
                "Analyse interrompue\u{a0}: les chiffres sont partiels. "
            ));
        }
        let secs = num(summary.duration_ms as f64 / 1000.0, 1);
        meta.push_str(&tr!(
            format!("Scanned in {secs} s."),
            format!("Analysé en {secs}\u{a0}s.")
        ));
        let n = summary.inaccessible;
        if n > 0 {
            let count = int(n);
            meta.push_str(&if n > 1 {
                tr!(
                    format!(" {count} folders couldn't be read (run Vigil as administrator to include them)."),
                    format!(" {count} dossiers n'ont pas pu être lus (lancez Vigil en tant qu'administrateur pour les inclure).")
                )
            } else {
                tr!(
                    format!(" {count} folder couldn't be read (run Vigil as administrator to include it)."),
                    format!(" {count} dossier n'a pas pu être lu (lancez Vigil en tant qu'administrateur pour l'inclure).")
                )
            });
        }
        meta.push_str(tr!(
            " Double-click a folder to zoom into it.",
            " Double-cliquez sur un dossier pour zoomer dessus."
        ));
        page.set_meta(ss(meta));
        let mut rows = Vec::new();
        self.truncated = false;
        self.tree_rows(&focus, 0, &mut rows);
        if self.truncated {
            rows.push(note_row(
                0,
                tr!(
                    format!("The list stops at {MAX_ROWS} lines: double-click a folder to zoom into it and see the rest."),
                    format!("La liste s'arrête à {MAX_ROWS}\u{a0}lignes\u{a0}: double-cliquez sur un dossier pour zoomer dessus et voir la suite.")
                ),
            ));
        }
        page.set_tree(ModelRc::new(VecModel::from(rows)));
        page.set_show_files(self.show_files);
        page.set_all_open(!self.expanded.is_empty() || !self.files_open.is_empty());
        let biggest = self.largest.first().map_or(1, |f| f.size.max(1));
        page.set_files(ModelRc::new(VecModel::from(
            self.largest
                .iter()
                .take(25)
                .map(|f| {
                    let sep = if f.path.contains('\\') { '\\' } else { '/' };
                    let (folder, name) = f.path.rsplit_once(sep).unwrap_or(("", &f.path));
                    BigFile {
                        name: ss(name),
                        folder: ss(folder),
                        size: ss(bytes(f.size)),
                        fill: (f.size as f64 / biggest as f64) as f32,
                        path: ss(&f.path),
                    }
                })
                .collect::<Vec<_>>(),
        )));
    }

    /// The tree as rows: a folder's children, the open ones followed by
    /// theirs, then the files directly in it.
    fn tree_rows(&mut self, parent: &DirView, depth: i32, out: &mut Vec<TreeRow>) {
        for c in self.children(parent.id) {
            if out.len() >= MAX_ROWS {
                self.truncated = true;
                return;
            }
            let share = ratio(c.size, parent.size);
            let open = self.expanded.contains(&c.id);
            out.push(TreeRow {
                id: c.id as i32,
                name: ss(&c.name),
                path: ss(&c.path),
                depth,
                size: ss(bytes(c.size)),
                share: ss(pct(share, 1)),
                files: ss(int(c.files)),
                bar: (share / 100.0) as f32,
                expandable: c.has_children || c.own_size > 0,
                open,
                can_zoom: c.has_children,
                incomplete: c.incomplete,
                kind: 0,
            });
            if open {
                self.tree_rows(&c, depth + 1, out);
            }
        }
        if has_files(parent) && out.len() < MAX_ROWS {
            let id = parent.id;
            let listed = self.show_files || self.files_open.contains(&id);
            let mut file_depth = depth;
            // With "Show files" off: one line for them all, opened on click.
            if !self.show_files {
                let n = parent.own_files;
                let count = int(n);
                out.push(TreeRow {
                    id: id as i32,
                    name: ss(if n > 1 {
                        tr!(
                            format!("{count} files directly in this folder"),
                            format!("{count} fichiers directement dans ce dossier")
                        )
                    } else {
                        tr!(
                            format!("{count} file directly in this folder"),
                            format!("{count} fichier directement dans ce dossier")
                        )
                    }),
                    path: SharedString::new(),
                    depth,
                    size: ss(bytes(parent.own_size)),
                    share: ss(pct(ratio(parent.own_size, parent.size), 0)),
                    files: ss(int(n)),
                    bar: 0.0,
                    expandable: true,
                    open: listed,
                    can_zoom: false,
                    incomplete: false,
                    kind: 1,
                });
                file_depth += 1;
            }
            if listed {
                self.file_rows(parent, file_depth, out);
            }
        }
        if out.len() >= MAX_ROWS {
            self.truncated = true;
        }
    }

    /// A folder's own files, read on demand.
    fn file_rows(&mut self, parent: &DirView, depth: i32, out: &mut Vec<TreeRow>) {
        let id = parent.id;
        if !self.folder_files.contains_key(&id) {
            self.load_files(parent);
        }
        let sep = if parent.path.contains('\\') {
            '\\'
        } else {
            '/'
        };
        match self.folder_files.get(&id) {
            Some(FolderFiles::Ready(files, more, more_size)) => {
                for (name, size) in files {
                    if out.len() >= MAX_ROWS {
                        self.truncated = true;
                        return;
                    }
                    let share = ratio(*size, parent.size);
                    out.push(TreeRow {
                        id: -1,
                        name: ss(name),
                        path: ss(format!("{}{sep}{name}", parent.path.trim_end_matches(sep))),
                        depth,
                        size: ss(bytes(*size)),
                        share: ss(pct(share, 1)),
                        files: SharedString::new(),
                        bar: (share / 100.0) as f32,
                        expandable: false,
                        open: false,
                        can_zoom: false,
                        incomplete: false,
                        kind: 2,
                    });
                }
                if *more > 0 && out.len() < MAX_ROWS {
                    let n = int(*more);
                    let b = bytes(*more_size);
                    out.push(note_row(
                        depth,
                        tr!(
                            format!("…and {n} smaller files ({b})"),
                            format!("…et {n}\u{a0}fichiers plus petits ({b})")
                        ),
                    ));
                }
            }
            Some(FolderFiles::Failed) => out.push(note_row(
                depth,
                tr!(
                    "The files of this folder couldn't be read.",
                    "Les fichiers de ce dossier n'ont pas pu être lus."
                )
                .to_owned(),
            )),
            _ => out.push(note_row(
                depth,
                tr!("Reading the files…", "Lecture des fichiers…").to_owned(),
            )),
        }
    }

    /// Reads a folder's files in the background, then redraws.
    fn load_files(&mut self, folder: &DirView) {
        let id = folder.id;
        if mock::enabled() {
            self.folder_files
                .insert(id, mock_admin::folder_files(folder));
            return;
        }
        self.folder_files.insert(id, FolderFiles::Loading);
        let path = folder.path.clone();
        let _ = std::thread::Builder::new()
            .name("vigil-folder-files".into())
            .spawn(move || {
                let files = read_files(&path);
                let _ = slint::invoke_from_event_loop(move || {
                    with(|p| {
                        p.folder_files.insert(id, files);
                        p.redraw();
                    });
                });
            });
    }

    /// Opens the focused folder's tree as far as the list allows, the
    /// biggest folders first (a whole drive has hundreds of thousands).
    fn expand_all(&mut self) {
        self.expanded.clear();
        self.files_open.clear();
        let files_rows = |d: &DirView, show: bool| -> usize {
            if show && has_files(d) {
                (d.own_files as usize).clamp(1, FILES_SHOWN) + 1
            } else {
                usize::from(has_files(d))
            }
        };
        let Some(focus) = self.ancestors(self.focus).last().cloned() else {
            return;
        };
        let show = self.show_files;
        let mut rows = self.children(focus.id).len() + files_rows(&focus, show);
        let mut queue = std::collections::VecDeque::from([focus.id]);
        while let Some(id) = queue.pop_front() {
            for c in self.children(id) {
                if !c.has_children && !(show && has_files(&c)) {
                    continue;
                }
                let add = self.children(c.id).len() + files_rows(&c, show);
                if rows + add > MAX_ROWS {
                    continue;
                }
                rows += add;
                self.expanded.insert(c.id);
                queue.push_back(c.id);
            }
        }
        self.redraw();
    }

    fn collapse_all(&mut self) {
        self.expanded.clear();
        self.files_open.clear();
        self.redraw();
    }

    fn toggle_files(&mut self, id: u32) {
        if !self.files_open.remove(&id) {
            self.files_open.insert(id);
        }
        self.redraw();
    }

    fn toggle(&mut self, id: u32) {
        if !self.expanded.remove(&id) {
            self.expanded.insert(id);
        }
        self.redraw();
    }

    fn focus_on(&mut self, id: u32) {
        self.focus = id;
        self.expanded.clear();
        self.files_open.clear();
        self.redraw();
    }

    // ---------- clean-up ----------

    fn load_targets(&mut self) {
        self.targets = if mock::enabled() {
            mock_admin::cleanup_targets()
        } else {
            app_storage::cleanup_targets()
                .into_iter()
                .map(|t| Target {
                    id: t.id,
                    name: t.name,
                    description: t.description,
                    note: t.note,
                    paths: t.paths,
                })
                .collect()
        };
        if self.selected.is_empty() {
            self.selected = ["user-temp", "aspnet-temp"]
                .map(String::from)
                .into_iter()
                .collect();
        }
        self.measure();
    }

    /// How much each target holds, measured off the UI thread.
    fn measure(&mut self) {
        self.estimates.clear();
        self.clean_req += 1;
        let req = self.clean_req;
        for t in &self.targets {
            let id = t.id.clone();
            if mock::enabled() {
                let delay = 500 + (id.len() as u64 * 97) % 600;
                slint::Timer::single_shot(Duration::from_millis(delay), move || {
                    with(|p| {
                        if p.clean_req == req {
                            p.estimates
                                .insert(id.clone(), mock_admin::cleanup_estimate(&id));
                            p.redraw();
                        }
                    });
                });
                continue;
            }
            let ui = self.ui.clone();
            vigil_app::rt::runtime().spawn(async move {
                let Ok(e) = app_storage::cleanup_estimate(id.clone()).await else {
                    return;
                };
                let _ = ui.upgrade_in_event_loop(move |_| {
                    with(|p| {
                        if p.clean_req == req {
                            p.estimates.insert(id, e);
                            p.redraw();
                        }
                    });
                });
            });
        }
    }

    fn chosen(&self) -> (u64, u64, usize) {
        let mut bytes = 0;
        let mut files = 0;
        let mut n = 0;
        for t in self
            .targets
            .iter()
            .filter(|t| self.selected.contains(&t.id))
        {
            n += 1;
            if let Some(e) = self.estimates.get(&t.id) {
                bytes += e.bytes;
                files += e.files;
            }
        }
        (bytes, files, n)
    }

    fn cleanup(&self, ui: &AppWindow) {
        let page = self.page(ui);
        let fr = vigil_core::i18n::is_fr();
        let s = |n: u64| if n > 1 || (n == 0 && !fr) { "s" } else { "" };
        page.set_targets(ModelRc::new(VecModel::from(
            self.targets
                .iter()
                .map(|t| {
                    let est = self.estimates.get(&t.id);
                    let mut counts = String::new();
                    if let Some(e) = est.filter(|e| e.files > 0) {
                        counts = tr!(
                            format!("{} file{}", int(e.files), s(e.files)),
                            format!("{} fichier{}", int(e.files), s(e.files))
                        );
                        if e.recent_files > 0 {
                            let (c, size) = (int(e.recent_files), bytes(e.recent_bytes));
                            counts.push_str(&if e.recent_files > 1 {
                                tr!(
                                    format!(" · {c} recent files ({size}) will be kept"),
                                    format!(" · {c} fichiers récents ({size}) seront conservés")
                                )
                            } else {
                                tr!(
                                    format!(" · {c} recent file ({size}) will be kept"),
                                    format!(" · {c} fichier récent ({size}) sera conservé")
                                )
                            });
                        }
                    }
                    let result = self.results.get(&t.id).map(|r| {
                        let mut line = tr!(
                            format!(
                                "{} freed ({} file{})",
                                bytes(r.freed_bytes),
                                int(r.deleted_files),
                                s(r.deleted_files)
                            ),
                            format!(
                                "{} libérés ({} fichier{})",
                                bytes(r.freed_bytes),
                                int(r.deleted_files),
                                s(r.deleted_files)
                            )
                        );
                        if r.in_use > 0 {
                            line.push_str(&tr!(
                                format!(" · {} in use, skipped", int(r.in_use)),
                                format!(
                                    " · {} en cours d'utilisation, ignoré{}",
                                    int(r.in_use),
                                    s(r.in_use)
                                )
                            ));
                        }
                        if r.denied > 0 {
                            line.push_str(&tr!(
                                format!(" · {} need administrator rights", int(r.denied)),
                                format!(
                                    " · {} nécessite{} les droits d'administrateur",
                                    int(r.denied),
                                    if r.denied > 1 { "nt" } else { "" }
                                )
                            ));
                        }
                        if r.failed > 0 {
                            line.push_str(&tr!(
                                format!(" · {} couldn't be deleted", int(r.failed)),
                                format!(
                                    " · {} impossible{} à supprimer",
                                    int(r.failed),
                                    s(r.failed)
                                )
                            ));
                        }
                        line
                    });
                    CleanTarget {
                        id: ss(&t.id),
                        name: ss(&t.name),
                        description: ss(&t.description),
                        size: ss(match est {
                            None => tr!("Measuring…", "Mesure en cours…").to_owned(),
                            Some(e) if e.bytes == 0 => {
                                tr!("Nothing to clean", "Rien à nettoyer").to_owned()
                            }
                            Some(e) => bytes(e.bytes),
                        }),
                        measuring: est.is_none(),
                        counts: ss(counts),
                        note: ss(t.note.clone().unwrap_or_default()),
                        paths: ModelRc::new(VecModel::from(
                            t.paths.iter().map(ss).collect::<Vec<_>>(),
                        )),
                        result: ss(result.unwrap_or_default()),
                        selected: self.selected.contains(&t.id),
                    }
                })
                .collect::<Vec<_>>(),
        )));
        let (total_bytes, total_files, places) = self.chosen();
        let measuring = self
            .targets
            .iter()
            .any(|t| !self.estimates.contains_key(&t.id));
        page.set_clean_phase(self.clean_phase);
        if self.clean_phase == 2 {
            let freed: u64 = self.results.values().map(|r| r.freed_bytes).sum();
            let skipped: u64 = self
                .results
                .values()
                .map(|r| r.in_use + r.denied + r.failed)
                .sum();
            page.set_clean_title(ss(tr!(
                format!("{} freed", bytes(freed)),
                format!("{} libérés", bytes(freed))
            )));
            page.set_clean_hint(ss(if skipped == 0 {
                tr!("Everything selected was cleaned.", "Tout ce qui était sélectionné a été nettoyé.").to_owned()
            } else if skipped > 1 {
                tr!(
                    format!("{} files were skipped because they are in use or protected — that's normal.", int(skipped)),
                    format!("{} fichiers ont été ignorés, car ils sont en cours d'utilisation ou protégés\u{a0}: c'est normal.", int(skipped))
                )
            } else {
                tr!(
                    "1 file was skipped because it is in use or protected — that's normal.",
                    "1 fichier a été ignoré, car il est en cours d'utilisation ou protégé\u{a0}: c'est normal."
                )
                .to_owned()
            }));
        } else {
            page.set_clean_title(ss(if measuring && total_bytes == 0 {
                tr!("Measuring…", "Mesure en cours…").to_owned()
            } else {
                tr!(
                    format!("{} can be freed", bytes(total_bytes)),
                    format!("{} peuvent être libérés", bytes(total_bytes))
                )
            }));
            let p = places as u64;
            page.set_clean_hint(ss(tr!(
                format!(
                    "{} file{} in {places} selected place{}. Files in use are never forced.",
                    int(total_files),
                    s(total_files),
                    s(p)
                ),
                format!(
                    "{} fichier{} dans {places} emplacement{} sélectionné{}. Les fichiers en cours d'utilisation ne sont jamais forcés.",
                    int(total_files),
                    s(total_files),
                    s(p),
                    s(p)
                )
            )));
        }
        page.set_can_clean(total_files > 0);
    }

    fn ask_clean(&self, ui: &AppWindow) {
        let (total_bytes, total_files, _) = self.chosen();
        let page = self.page(ui);
        let names = self
            .targets
            .iter()
            .filter(|t| self.selected.contains(&t.id))
            .map(|t| t.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let n = int(total_files);
        let s = if total_files > 1 { "s" } else { "" };
        page.set_confirm_title(ss(tr!(
            format!("Delete {n} file{s}?"),
            format!("Supprimer {n} fichier{s}\u{202f}?")
        )));
        let size = bytes(total_bytes);
        page.set_confirm_body(ss(tr!(
            format!("About {size} from: {names}. Deleted files don't go to the Recycle Bin and can't be recovered. Files in use won't be touched."),
            format!("Environ {size} provenant de\u{202f}: {names}. Les fichiers supprimés ne passent pas par la Corbeille et ne peuvent pas être récupérés. Les fichiers en cours d'utilisation ne seront pas touchés.")
        )));
        page.set_confirm_open(true);
    }

    fn clean(&mut self) {
        let ids: Vec<String> = self
            .targets
            .iter()
            .filter(|t| self.selected.contains(&t.id))
            .map(|t| t.id.clone())
            .collect();
        self.clean_phase = 1;
        self.results.clear();
        self.redraw();
        if mock::enabled() {
            let mut delay = 0;
            for id in ids.clone() {
                delay += 900;
                slint::Timer::single_shot(Duration::from_millis(delay), move || {
                    with(|p| {
                        p.results
                            .insert(id.clone(), mock_admin::cleanup_result(&id));
                        p.redraw();
                    });
                });
            }
            slint::Timer::single_shot(Duration::from_millis(delay + 100), || {
                with(|p| {
                    p.clean_phase = 2;
                    p.measure();
                    p.redraw();
                });
            });
            return;
        }
        let ui = self.ui.clone();
        let ctx = self.ctx.clone();
        let progress_ui = self.ui.clone();
        let channel = Channel::new(move |r: CleanupResult| {
            let _ = progress_ui.upgrade_in_event_loop(move |_| {
                with(|p| {
                    p.results.insert(r.id.clone(), r);
                    p.redraw();
                });
            });
        });
        vigil_app::rt::runtime().spawn(async move {
            let result = app_storage::cleanup_run(ids, channel, ctx).await;
            let _ = ui.upgrade_in_event_loop(move |_| {
                with(|p| {
                    match result {
                        Ok(list) => {
                            p.results = list.into_iter().map(|r| (r.id.clone(), r)).collect();
                        }
                        Err(e) => p.error = e,
                    }
                    p.clean_phase = 2;
                    p.measure();
                    p.redraw();
                });
            });
        });
    }
}

/// Files sit directly in the folder (a size without a count still means files).
fn has_files(d: &DirView) -> bool {
    d.own_files > 0 || d.own_size > 0
}

/// A line of text in the tree (reading, a note).
fn note_row(depth: i32, text: String) -> TreeRow {
    TreeRow {
        id: -1,
        name: ss(text),
        path: SharedString::new(),
        depth,
        size: SharedString::new(),
        share: SharedString::new(),
        files: SharedString::new(),
        bar: 0.0,
        expandable: false,
        open: false,
        can_zoom: false,
        incomplete: false,
        kind: 3,
    }
}

/// The panels' layout (the largest files shown, their width), kept between
/// runs in a tiny file of its own.
fn layout_file() -> Option<std::path::PathBuf> {
    crate::platform::data_dir().map(|d| d.join("native-storage.txt"))
}

fn load_layout(ui: &AppWindow) {
    let page = ui.global::<StoragePage>();
    let Some(text) = layout_file().and_then(|f| std::fs::read_to_string(f).ok()) else {
        return;
    };
    for line in text.lines() {
        match line.split_once('=') {
            Some(("files_shown", v)) => page.set_files_shown(v.trim() != "false"),
            Some(("files_width", v)) => {
                if let Ok(w) = v.trim().parse::<f32>() {
                    page.set_files_w(w);
                }
            }
            _ => {}
        }
    }
}

fn save_layout(ui: &AppWindow) {
    let page = ui.global::<StoragePage>();
    let Some(f) = layout_file() else { return };
    if let Some(dir) = f.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(
        f,
        format!(
            "files_shown={}\nfiles_width={}\n",
            page.get_files_shown(),
            page.get_files_w().round()
        ),
    );
}

fn home() -> String {
    std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_default()
}

pub fn install(ctx: Ctx, ui: &AppWindow) {
    PAGE.with(|p| {
        *p.borrow_mut() = Some(Page {
            ctx,
            ui: ui.as_weak(),
            volumes: Vec::new(),
            phase: 0,
            scan_path: String::new(),
            error: String::new(),
            summary: None,
            focus: 0,
            expanded: HashSet::new(),
            show_files: false,
            files_open: HashSet::new(),
            folder_files: HashMap::new(),
            truncated: false,
            cache: HashMap::new(),
            largest: Vec::new(),
            mock_tree: None,
            mock_timer: slint::Timer::default(),
            mock_step: 0,
            targets: Vec::new(),
            estimates: HashMap::new(),
            selected: HashSet::new(),
            clean_phase: 0,
            results: HashMap::new(),
            clean_req: 0,
        })
    });
    let page = ui.global::<StoragePage>();
    load_layout(ui);
    page.on_layout_changed({
        let weak = ui.as_weak();
        move || {
            if let Some(ui) = weak.upgrade() {
                save_layout(&ui);
            }
        }
    });
    page.on_tab_changed(|_| {
        with(|p| p.redraw());
    });
    page.on_analyze(|path| {
        with(|p| p.analyze(path.to_string()));
    });
    page.on_pick({
        let weak = ui.as_weak();
        move || {
            if let Some(ui) = weak.upgrade() {
                let page = ui.global::<StoragePage>();
                if page.get_pick_path().is_empty() {
                    page.set_pick_path(ss(if mock::enabled() {
                        r"C:\Users\alex".to_owned()
                    } else {
                        home()
                    }));
                }
                page.set_pick_open(true);
            }
        }
    });
    page.on_cancel(|| {
        with(|p| p.cancel());
    });
    page.on_focus_on(|id| {
        with(|p| p.focus_on(id.max(0) as u32));
    });
    page.on_toggle(|id| {
        with(|p| p.toggle(id.max(0) as u32));
    });
    page.on_toggle_files(|id| {
        with(|p| p.toggle_files(id.max(0) as u32));
    });
    page.on_expand_all(|| {
        with(|p| p.expand_all());
    });
    page.on_collapse_all(|| {
        with(|p| p.collapse_all());
    });
    page.on_show_files_changed(|on| {
        with(|p| {
            p.show_files = on;
            p.files_open.clear();
            p.redraw();
        });
    });
    page.on_reveal(|path| {
        if !mock::enabled() {
            let _ = app_storage::reveal_path(path.to_string());
        }
    });
    page.on_toggle_target(|id| {
        with(|p| {
            if p.clean_phase == 1 {
                return;
            }
            let id = id.to_string();
            if !p.selected.remove(&id) {
                p.selected.insert(id);
            }
            if p.clean_phase == 2 {
                p.clean_phase = 0;
                p.results.clear();
            }
            p.redraw();
        });
    });
    page.on_clean({
        let weak = ui.as_weak();
        move || {
            if let Some(ui) = weak.upgrade() {
                with(|p| p.ask_clean(&ui));
            }
        }
    });
    page.on_confirm_clean(|| {
        with(|p| p.clean());
    });
}

pub fn open() {
    with(|p| p.open());
}

pub fn on_progress() {
    with(|p| p.on_progress());
}

pub fn on_done() {
    with(|p| p.on_done());
}

pub fn relabel(ui: &AppWindow) {
    with(|p| {
        // Clean-up texts come from the engine in the current language.
        if !p.targets.is_empty() && p.clean_phase != 1 {
            p.load_targets();
        }
        if !p.volumes.is_empty() {
            p.volumes = if mock::enabled() {
                mock_admin::volumes()
            } else {
                app_storage::disk_volumes()
            };
        }
        p.render(ui);
    });
}

impl Page {
    /// The last scan for the AI assistant's context: the web keeps the root,
    /// its children and the largest files (scanStore).
    fn publish(&mut self) {
        let Some(summary) = self.summary.clone() else {
            return;
        };
        if !crate::assistant::is_open() {
            return;
        }
        let top = self.children(summary.root.id);
        let largest = &self.largest;
        crate::assistant::context(
            "storage",
            || serde_json::json!({ "summary": summary, "topFolders": top, "largestFiles": largest }),
        );
    }
}

/// The Storage page's data for the AI assistant's context.
pub fn publish_context() {
    with(Page::publish);
}
