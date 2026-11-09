//! The application controller: owns tabs and panes, reacts to the UI's
//! callbacks and to background results, and pushes state back to the UI.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use glide_core::format;
use glide_core::kind::Kind;
use glide_core::listing::{Entry, SortKey, Visibility};
use glide_core::ops::{self, Progress, Transfer, TransferReport};
use glide_core::places::{self, Drive, Place};
use glide_core::preview::{self, Rgba};
use glide_core::search::SearchOptions;
use slint::platform::Key;
use slint::{
    ComponentHandle, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, VecModel, Weak,
};

use crate::pane::{ancestors, display_name, Item, Pane, Search};
use crate::workers::{self, PaneRef, Thumbnailer, PREVIEW, TILE};
use crate::{AppWindow, Fact, OperationData, PlaceData, Press, PreviewData, TabData};

struct Tab {
    id: u64,
    panes: [Pane; 2],
    active: usize,
}

pub struct App {
    ui: Weak<AppWindow>,
    tabs: Vec<Tab>,
    active_tab: usize,
    next_tab_id: u64,
    dual: bool,
    visibility: Visibility,
    /// The Windows setting for protected OS files, reused when toggling.
    system_visibility: Visibility,
    show_preview: bool,
    clipboard: Option<(Transfer, Vec<PathBuf>)>,
    thumbs: HashMap<(PathBuf, u32), Image>,
    thumbnailer: Thumbnailer,
    op_cancel: Option<Arc<AtomicBool>>,
    pending_delete: Vec<PathBuf>,
    places: Vec<Place>,
    drives: Vec<Drive>,
    preview_path: Option<PathBuf>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Runs `f` with the app. If the app is busy (a UI callback fired while we
/// were updating the UI), the call is retried right after.
fn dispatch(f: impl FnOnce(&mut App) + 'static) {
    let mut f = Some(f);
    let ran = APP.with(|cell| match cell.try_borrow_mut() {
        Ok(mut guard) => {
            if let Some(app) = guard.as_mut() {
                (f.take().unwrap())(app);
            }
            true
        }
        Err(_) => false,
    });
    if !ran {
        let f = f.take().unwrap();
        slint::Timer::single_shot(Duration::ZERO, move || dispatch(f));
    }
}

pub fn install(ui: &AppWindow, start: PathBuf) {
    let app = App {
        ui: ui.as_weak(),
        tabs: Vec::new(),
        active_tab: 0,
        next_tab_id: 1,
        dual: false,
        visibility: places::system_visibility(),
        system_visibility: places::system_visibility(),
        show_preview: true,
        clipboard: None,
        thumbs: HashMap::new(),
        thumbnailer: Thumbnailer::new(),
        op_cancel: None,
        pending_delete: Vec::new(),
        places: places::quick_access(),
        drives: Vec::new(),
        preview_path: None,
    };
    APP.with(|cell| *cell.borrow_mut() = Some(app));
    wire_callbacks(ui);
    dispatch(move |app| {
        app.open_tab(start);
        app.sync_places();
        app.sync();
        app.focus_active();
    });
    workers::drives();
}

fn wire_callbacks(ui: &AppWindow) {
    ui.on_tab_select(|i| dispatch(move |a| a.select_tab(i as usize)));
    ui.on_tab_close(|i| dispatch(move |a| a.close_tab(i as usize)));
    ui.on_tab_new(|| dispatch(|a| a.new_tab()));
    ui.on_place_clicked(|path| dispatch(move |a| a.navigate_active(PathBuf::from(path.as_str()))));
    ui.on_crumb_clicked(|i| dispatch(move |a| a.crumb(i as usize)));
    ui.on_address_entered(|text| dispatch(move |a| a.address(text.as_str())));
    ui.on_go_back(|| dispatch(|a| a.back(a.active_pane())));
    ui.on_go_forward(|| dispatch(|a| a.forward(a.active_pane())));
    ui.on_go_up(|| dispatch(|a| a.up(a.active_pane())));
    ui.on_refresh(|| dispatch(|a| a.reload(a.active_pane())));
    ui.on_pane_pressed(|p, i, how| dispatch(move |a| a.pressed(p as usize, i, how)));
    ui.on_pane_activated(|p, i| dispatch(move |a| a.open_item(p as usize, i, false)));
    ui.on_pane_background(|p, right| dispatch(move |a| a.background(p as usize, right)));
    ui.on_pane_sort(|p, k| dispatch(move |a| a.sort(p as usize, k)));
    ui.on_pane_key(|p, text, ctrl, shift, alt, cols| {
        // Keys must answer synchronously; when busy, report "not handled".
        let mut handled = false;
        APP.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(app) = guard.as_mut() {
                    handled = app.key(p as usize, text.as_str(), ctrl, shift, alt, cols.max(1));
                }
            }
        });
        handled
    });
    ui.on_pane_action(|p, action| dispatch(move |a| a.action(p as usize, action.as_str())));
    ui.on_rename_commit(|p, i, text| {
        dispatch(move |a| a.rename_commit(p as usize, i, text.as_str()))
    });
    ui.on_rename_cancel(|p| dispatch(move |a| a.rename_cancel(p as usize)));
    ui.on_close_search(|p| dispatch(move |a| a.close_search(p as usize)));
    ui.on_filter_changed(|text| dispatch(move |a| a.filter(text.as_str())));
    ui.on_search_submit(|text| dispatch(move |a| a.search(text.as_str())));
    ui.on_set_view(|mode| dispatch(move |a| a.set_view(mode)));
    ui.on_toggle_dual(|| dispatch(|a| a.toggle_dual()));
    ui.on_toggle_preview(|| dispatch(|a| a.toggle_preview()));
    ui.on_toggle_hidden(|| dispatch(|a| a.toggle_hidden()));
    ui.on_new_folder(|| dispatch(|a| a.new_folder(a.active_pane())));
    ui.on_cancel_operation(|| dispatch(|a| a.cancel_operation()));
    ui.on_confirm(|yes| dispatch(move |a| a.confirm(yes)));
}

// ---------- Results from workers ----------

pub fn on_listing(target: PaneRef, generation: u64, result: Result<Vec<Entry>, String>) {
    dispatch(move |app| app.apply_listing(target, generation, result));
}

pub fn on_drives(drives: Vec<Drive>) {
    dispatch(move |app| {
        app.drives = drives;
        app.sync_places();
    });
}

pub fn on_thumbnail(path: PathBuf, size: u32, rgba: Rgba) {
    dispatch(move |app| app.apply_thumbnail(path, size, rgba));
}

pub fn on_search_results(target: PaneRef, generation: u64, items: Vec<Item>, done: bool) {
    dispatch(move |app| app.apply_search(target, generation, items, done));
}

pub fn on_progress(p: Progress) {
    dispatch(move |app| {
        let Some(ui) = app.ui.upgrade() else { return };
        let mut op = ui.get_operation();
        op.progress = if p.total_bytes > 0 {
            p.done_bytes as f32 / p.total_bytes as f32
        } else {
            0.0
        };
        op.detail = format!(
            "{} of {} · {} of {} files · {}",
            format::size(p.done_bytes),
            format::size(p.total_bytes),
            p.done_items,
            p.total_items,
            p.current
        )
        .into();
        ui.set_operation(op);
    });
}

pub fn on_transfer_done(
    mode: Transfer,
    dest: PathBuf,
    source_dirs: Vec<PathBuf>,
    report: TransferReport,
) {
    dispatch(move |app| {
        app.op_cancel = None;
        if let Some(ui) = app.ui.upgrade() {
            ui.set_operation(OperationData::default());
        }
        let verb = if mode == Transfer::Copy {
            "Copied"
        } else {
            "Moved"
        };
        let msg = if report.cancelled {
            format!("Cancelled — {} item(s) done", report.done_items)
        } else if let Some((path, err)) = report.errors.first() {
            format!(
                "{} {} item(s); “{}”: {}",
                verb,
                report.done_items,
                display_name(path),
                err
            )
        } else {
            format!("{} {} item(s)", verb, report.done_items)
        };
        app.toast(&msg);
        let mut dirs = source_dirs;
        dirs.push(dest.clone());
        app.reload_showing(&dirs, Some((&dest, report.created)));
    });
}

pub fn on_deleted(parents: Vec<PathBuf>, count: usize, errors: Vec<String>, recycled: bool) {
    dispatch(move |app| {
        if let Some(err) = errors.first() {
            app.toast(&format!("Some items could not be deleted: {err}"));
        } else if recycled {
            app.toast(&format!("Moved {count} item(s) to the Recycle Bin"));
        } else {
            app.toast(&format!("Deleted {count} item(s) permanently"));
        }
        app.reload_showing(&parents, None);
    });
}

// ---------- The controller ----------

impl App {
    fn tab(&self) -> &Tab {
        &self.tabs[self.active_tab]
    }

    fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active_tab]
    }

    fn active_pane(&self) -> usize {
        if self.dual {
            self.tab().active
        } else {
            0
        }
    }

    fn pane(&mut self, p: usize) -> &mut Pane {
        &mut self.tabs[self.active_tab].panes[p]
    }

    fn pane_ref(&self, p: usize) -> PaneRef {
        PaneRef {
            tab: self.tab().id,
            pane: p,
        }
    }

    fn find(&mut self, target: PaneRef) -> Option<&mut Pane> {
        self.tabs
            .iter_mut()
            .find(|t| t.id == target.tab)
            .map(|t| &mut t.panes[target.pane])
    }

    fn toast(&self, text: &str) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_toast(text.into());
        }
    }

    fn focus_active(&self) {
        if let Some(ui) = self.ui.upgrade() {
            ui.invoke_focus_pane(self.active_pane() as i32);
        }
    }

    // ----- tabs -----

    fn open_tab(&mut self, path: PathBuf) {
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        let other = self
            .tabs
            .get(self.active_tab)
            .map(|t| t.panes[1].path.clone())
            .unwrap_or_else(|| path.clone());
        self.tabs.push(Tab {
            id,
            panes: [Pane::new(path), Pane::new(other)],
            active: 0,
        });
        self.active_tab = self.tabs.len() - 1;
        self.load(0);
        self.load(1);
    }

    fn new_tab(&mut self) {
        let path = self.tab().panes[self.active_pane()].path.clone();
        self.open_tab(path);
        self.sync();
        self.focus_active();
    }

    fn select_tab(&mut self, i: usize) {
        if i < self.tabs.len() {
            self.active_tab = i;
            self.sync();
            self.request_thumbnails();
            self.focus_active();
        }
    }

    fn close_tab(&mut self, i: usize) {
        if self.tabs.len() <= 1 || i >= self.tabs.len() {
            return;
        }
        for pane in &self.tabs[i].panes {
            if let Some(s) = &pane.search {
                s.cancel.store(true, Ordering::Relaxed);
            }
        }
        self.tabs.remove(i);
        if self.active_tab >= self.tabs.len() || self.active_tab > i {
            self.active_tab = self.active_tab.saturating_sub(1);
        }
        self.sync();
        self.focus_active();
    }

    // ----- navigation -----

    fn load(&mut self, p: usize) {
        let target = self.pane_ref(p);
        let visibility = self.visibility;
        let pane = self.pane(p);
        pane.visibility = visibility;
        pane.generation += 1;
        pane.loading = true;
        workers::list(target, pane.generation, pane.path.clone());
    }

    fn reload(&mut self, p: usize) {
        let pane = self.pane(p);
        if pane.search.is_some() {
            return;
        }
        pane.select_after_load = pane.selected.iter().cloned().collect();
        self.load(p);
    }

    /// Reloads every pane (in every tab) showing one of `dirs`.
    fn reload_showing(&mut self, dirs: &[PathBuf], select_in: Option<(&PathBuf, Vec<PathBuf>)>) {
        for tab in &mut self.tabs {
            for (i, pane) in tab.panes.iter_mut().enumerate() {
                if pane.search.is_none() && dirs.iter().any(|d| d == &pane.path) {
                    pane.select_after_load = match &select_in {
                        Some((dest, created)) if *dest == &pane.path => created.clone(),
                        _ => pane.selected.iter().cloned().collect(),
                    };
                    pane.generation += 1;
                    pane.loading = true;
                    workers::list(
                        PaneRef {
                            tab: tab.id,
                            pane: i,
                        },
                        pane.generation,
                        pane.path.clone(),
                    );
                }
            }
        }
    }

    fn navigate(&mut self, p: usize, path: PathBuf, record: bool) {
        let pane = self.pane(p);
        if let Some(s) = pane.search.take() {
            s.cancel.store(true, Ordering::Relaxed);
        }
        if record && pane.path != path {
            let old = std::mem::replace(&mut pane.path, path);
            pane.back.push(old);
            pane.forward.clear();
        } else {
            pane.path = path;
        }
        pane.filter.clear();
        pane.selected.clear();
        pane.cursor = -1;
        pane.anchor = -1;
        pane.renaming = -1;
        pane.error.clear();
        self.load(p);
        if let Some(ui) = self.ui.upgrade() {
            ui.invoke_clear_search();
            ui.set_editing_address(false);
        }
        self.sync();
    }

    fn navigate_active(&mut self, path: PathBuf) {
        let p = self.active_pane();
        self.navigate(p, path, true);
        self.focus_active();
    }

    fn back(&mut self, p: usize) {
        let pane = self.pane(p);
        if let Some(prev) = pane.back.pop() {
            let current = std::mem::replace(&mut pane.path, prev.clone());
            pane.forward.push(current.clone());
            pane.select_after_load = vec![current];
            let path = pane.path.clone();
            self.navigate(p, path, false);
        }
    }

    fn forward(&mut self, p: usize) {
        let pane = self.pane(p);
        if let Some(next) = pane.forward.pop() {
            let current = std::mem::replace(&mut pane.path, next);
            pane.back.push(current);
            let path = pane.path.clone();
            self.navigate(p, path, false);
        }
    }

    fn up(&mut self, p: usize) {
        let pane = self.pane(p);
        if pane.search.is_some() {
            self.close_search(p);
            return;
        }
        if let Some(parent) = pane.path.parent().map(Path::to_path_buf) {
            let child = pane.path.clone();
            self.navigate(p, parent, true);
            self.pane(p).select_after_load = vec![child];
        }
    }

    fn crumb(&mut self, i: usize) {
        let p = self.active_pane();
        if let Some(path) = ancestors(&self.pane(p).path).get(i).cloned() {
            self.navigate(p, path, true);
            self.focus_active();
        }
    }

    fn address(&mut self, text: &str) {
        let text = text.trim().trim_matches('"');
        let expanded = expand(text);
        let path = PathBuf::from(&expanded);
        if path.is_dir() {
            self.navigate_active(path);
        } else if path.is_file() {
            let _ = open::that_detached(&path);
            self.focus_active();
        } else {
            self.toast(&format!("Can't find “{text}”"));
        }
    }

    fn apply_listing(
        &mut self,
        target: PaneRef,
        generation: u64,
        result: Result<Vec<Entry>, String>,
    ) {
        let is_active_tab = self.tab().id == target.tab;
        let Some(pane) = self.find(target) else {
            return;
        };
        if pane.generation != generation || pane.search.is_some() {
            return;
        }
        pane.loading = false;
        match result {
            Ok(entries) => {
                pane.error.clear();
                pane.set_entries(entries);
            }
            Err(e) => {
                pane.error = e;
                pane.items.clear();
            }
        }
        let wanted: Vec<PathBuf> = std::mem::take(&mut pane.select_after_load);
        let wanted_set: std::collections::HashSet<PathBuf> = wanted.iter().cloned().collect();
        pane.selected
            .retain(|p| wanted_set.contains(p) || p.exists());
        pane.rebuild();
        if !wanted.is_empty() {
            pane.selected = wanted_set;
            pane.refresh_selection_flags();
            if let Some(first) = wanted.iter().find_map(|w| pane.index_of(w)) {
                pane.cursor = first;
                pane.anchor = first;
            }
        } else {
            pane.selected.retain(|_| false);
            pane.refresh_selection_flags();
        }
        if pane.rename_after_load {
            pane.rename_after_load = false;
            pane.renaming = pane.cursor;
        }
        if is_active_tab {
            self.sync();
            self.request_thumbnails();
        }
    }

    // ----- selection & opening -----

    fn set_active_pane(&mut self, p: usize) {
        if self.dual && self.tab().active != p {
            self.tab_mut().active = p;
            if let Some(ui) = self.ui.upgrade() {
                ui.invoke_clear_search();
            }
        }
    }

    fn pressed(&mut self, p: usize, i: i32, how: Press) {
        self.set_active_pane(p);
        let pane = self.pane(p);
        if pane.renaming >= 0 && pane.renaming != i {
            pane.renaming = -1;
        }
        match how {
            Press::Ctrl => pane.toggle(i),
            Press::Shift => pane.select_range(i),
            Press::Right => {
                let path = pane.item_at(i).map(|it| it.entry.path.clone());
                if path.is_some_and(|p| !pane.selected.contains(&p)) {
                    pane.select_only(i);
                }
                pane.cursor = i;
            }
            _ => pane.select_only(i),
        }
        pane.refresh_selection_flags();
        self.sync();
    }

    fn background(&mut self, p: usize, right: bool) {
        self.set_active_pane(p);
        if !right {
            let pane = self.pane(p);
            pane.selected.clear();
            pane.cursor = -1;
            pane.renaming = -1;
            pane.refresh_selection_flags();
        }
        self.sync();
    }

    fn open_item(&mut self, p: usize, i: i32, new_tab: bool) {
        self.set_active_pane(p);
        let Some(entry) = self.pane(p).item_at(i).map(|it| it.entry.clone()) else {
            return;
        };
        if entry.is_dir {
            if new_tab {
                self.open_tab(entry.path);
                self.sync();
            } else {
                self.navigate(p, entry.path, true);
            }
            self.focus_active();
        } else if let Err(e) = open::that_detached(&entry.path) {
            self.toast(&format!("Can't open “{}”: {e}", entry.name));
        }
    }

    fn sort(&mut self, p: usize, key: i32) {
        let key = match key {
            1 => SortKey::Modified,
            2 => SortKey::Kind,
            3 => SortKey::Size,
            _ => SortKey::Name,
        };
        let pane = self.pane(p);
        if pane.sort_key == key {
            pane.sort_asc = !pane.sort_asc;
        } else {
            pane.sort_key = key;
            // Newest / biggest first is what people usually want.
            pane.sort_asc = !matches!(key, SortKey::Modified | SortKey::Size);
        }
        let cursor_path = pane.current().map(|i| i.entry.path.clone());
        pane.resort();
        pane.rebuild();
        if let Some(path) = cursor_path {
            pane.cursor = pane.index_of(&path).unwrap_or(-1);
        }
        self.sync();
        self.request_thumbnails();
    }

    fn set_view(&mut self, mode: i32) {
        let p = self.active_pane();
        self.pane(p).view_mode = mode;
        self.sync();
        self.request_thumbnails();
        self.focus_active();
    }

    // ----- filter & search -----

    fn filter(&mut self, text: &str) {
        let p = self.active_pane();
        let pane = self.pane(p);
        pane.filter = text.to_owned();
        pane.rebuild();
        pane.cursor = if pane.view.is_empty() { -1 } else { 0 };
        self.sync();
        self.request_thumbnails();
    }

    fn search(&mut self, text: &str) {
        let p = self.active_pane();
        let query = text.trim().to_owned();
        if query.is_empty() {
            self.close_search(p);
            return;
        }
        let contents = self
            .ui
            .upgrade()
            .map(|ui| ui.get_search_contents())
            .unwrap_or(false);
        let include_hidden = self.visibility.hidden;
        let target = self.pane_ref(p);
        let pane = self.pane(p);
        if let Some(old) = pane.search.take() {
            old.cancel.store(true, Ordering::Relaxed);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        pane.search = Some(Search {
            query: query.clone(),
            contents,
            running: true,
            cancel: cancel.clone(),
        });
        pane.generation += 1;
        pane.items.clear();
        pane.filter.clear();
        pane.selected.clear();
        pane.cursor = -1;
        pane.rebuild();
        workers::search(
            target,
            pane.generation,
            pane.path.clone(),
            query,
            SearchOptions {
                contents,
                include_hidden,
            },
            cancel,
        );
        if let Some(ui) = self.ui.upgrade() {
            ui.invoke_clear_search();
        }
        self.sync();
        self.focus_active();
    }

    fn apply_search(&mut self, target: PaneRef, generation: u64, items: Vec<Item>, done: bool) {
        let is_active_tab = self.tab().id == target.tab;
        let Some(pane) = self.find(target) else {
            return;
        };
        if pane.generation != generation {
            return;
        }
        pane.append_items(items);
        if done {
            if let Some(s) = pane.search.as_mut() {
                s.running = false;
            }
        }
        if is_active_tab {
            self.sync();
            self.request_thumbnails();
        }
    }

    fn close_search(&mut self, p: usize) {
        let pane = self.pane(p);
        if let Some(s) = pane.search.take() {
            s.cancel.store(true, Ordering::Relaxed);
            pane.items.clear();
            pane.rebuild();
            self.load(p);
            self.sync();
        }
        self.focus_active();
    }

    // ----- toggles -----

    fn toggle_dual(&mut self) {
        self.dual = !self.dual;
        if !self.dual {
            self.tab_mut().active = 0;
        }
        self.sync();
        self.request_thumbnails();
        self.focus_active();
    }

    fn toggle_preview(&mut self) {
        self.show_preview = !self.show_preview;
        self.sync();
    }

    fn toggle_hidden(&mut self) {
        // Turning on shows hidden files, and protected system files only if
        // Windows is set to show them; turning off hides both.
        self.visibility = if self.visibility.hidden {
            Visibility {
                hidden: false,
                protected: false,
            }
        } else {
            Visibility {
                hidden: true,
                protected: self.system_visibility.protected,
            }
        };
        self.toast(if self.visibility.hidden {
            "Showing hidden files"
        } else {
            "Hiding hidden files"
        });
        let visibility = self.visibility;
        for tab in &mut self.tabs {
            for pane in &mut tab.panes {
                pane.visibility = visibility;
                pane.rebuild();
                pane.refresh_selection_flags();
            }
        }
        self.sync();
        self.request_thumbnails();
    }

    // ----- file operations -----

    fn other(&self, p: usize) -> usize {
        1 - p
    }

    fn action(&mut self, p: usize, action: &str) {
        self.set_active_pane(p);
        match action {
            "open" => {
                let c = self.pane(p).cursor;
                self.open_item(p, c, false);
            }
            "open-tab" => {
                let c = self.pane(p).cursor;
                self.open_item(p, c, true);
            }
            "open-external" => {
                for path in self.pane(p).targets() {
                    let _ = open::that_detached(path);
                }
            }
            "cut" => self.put_in_clipboard(p, Transfer::Move),
            "copy" => self.put_in_clipboard(p, Transfer::Copy),
            "paste" => self.paste(p),
            "copy-other" => self.send_to_other_pane(p, Transfer::Copy),
            "move-other" => self.send_to_other_pane(p, Transfer::Move),
            "rename" => self.start_rename(p),
            "delete" => self.recycle(p),
            "copy-path" => self.copy_path(p),
            "new-folder" => self.new_folder(p),
            "new-text" => self.new_text(p),
            "reveal" => {
                let dir = self.pane(p).path.clone();
                let _ = open::that_detached(dir);
            }
            _ => {}
        }
        self.sync();
    }

    fn put_in_clipboard(&mut self, p: usize, mode: Transfer) {
        let targets = self.pane(p).targets();
        if targets.is_empty() {
            return;
        }
        let n = targets.len();
        self.clipboard = Some((mode, targets));
        self.toast(&format!(
            "{} {n} item(s) — paste with Ctrl+V",
            if mode == Transfer::Copy {
                "Copied"
            } else {
                "Cut"
            }
        ));
        self.sync();
    }

    fn paste(&mut self, p: usize) {
        let Some((mode, sources)) = self.clipboard.clone() else {
            return;
        };
        if self.pane(p).search.is_some() {
            self.toast("Open a folder to paste into it.");
            return;
        }
        let dest = self.pane(p).path.clone();
        if mode == Transfer::Move {
            self.clipboard = None;
        }
        self.start_transfer(mode, sources, dest);
    }

    fn send_to_other_pane(&mut self, p: usize, mode: Transfer) {
        if !self.dual {
            self.toast("Open a second pane first (Ctrl+E).");
            return;
        }
        let sources = self.pane(p).targets();
        let o = self.other(p);
        let dest = self.pane(o).path.clone();
        if !sources.is_empty() {
            self.start_transfer(mode, sources, dest);
        }
    }

    fn start_transfer(&mut self, mode: Transfer, sources: Vec<PathBuf>, dest: PathBuf) {
        if self.op_cancel.is_some() {
            self.toast("Another copy is still running.");
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.op_cancel = Some(cancel.clone());
        if let Some(ui) = self.ui.upgrade() {
            ui.set_operation(OperationData {
                active: true,
                title: format!(
                    "{} {} item(s) to {}",
                    if mode == Transfer::Copy {
                        "Copying"
                    } else {
                        "Moving"
                    },
                    sources.len(),
                    display_name(&dest)
                )
                .into(),
                detail: "Preparing…".into(),
                progress: 0.0,
            });
        }
        workers::transfer(mode, sources, dest, cancel);
    }

    fn cancel_operation(&mut self) {
        if let Some(c) = &self.op_cancel {
            c.store(true, Ordering::Relaxed);
        }
    }

    fn recycle(&mut self, p: usize) {
        let targets = self.pane(p).targets();
        if !targets.is_empty() {
            workers::recycle(targets);
        }
    }

    fn ask_delete_permanently(&mut self, p: usize) {
        let targets = self.pane(p).targets();
        if targets.is_empty() {
            return;
        }
        let text = if targets.len() == 1 {
            format!(
                "“{}” will be deleted for good. It won't go to the Recycle Bin.",
                display_name(&targets[0])
            )
        } else {
            format!(
                "{} items will be deleted for good. They won't go to the Recycle Bin.",
                targets.len()
            )
        };
        self.pending_delete = targets;
        if let Some(ui) = self.ui.upgrade() {
            ui.set_confirm_text(text.into());
            ui.set_confirm_visible(true);
        }
    }

    fn confirm(&mut self, yes: bool) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_confirm_visible(false);
        }
        let targets = std::mem::take(&mut self.pending_delete);
        if yes && !targets.is_empty() {
            workers::delete_permanently(targets);
        }
        self.focus_active();
    }

    fn start_rename(&mut self, p: usize) {
        let pane = self.pane(p);
        if pane.search.is_none() && pane.cursor >= 0 {
            pane.renaming = pane.cursor;
        }
        self.sync();
    }

    fn rename_commit(&mut self, p: usize, i: i32, text: &str) {
        let pane = self.pane(p);
        if pane.renaming != i {
            return; // already handled (Enter, then focus loss)
        }
        pane.renaming = -1;
        let Some(entry) = pane.item_at(i).map(|it| it.entry.clone()) else {
            return;
        };
        if text.trim() == entry.name {
            self.sync();
            self.focus_active();
            return;
        }
        match ops::rename(&entry.path, text) {
            Ok(new_path) => {
                let pane = self.pane(p);
                pane.select_after_load = vec![new_path];
                self.load(p);
            }
            Err(e) => self.toast(&e),
        }
        self.sync();
        self.focus_active();
    }

    fn rename_cancel(&mut self, p: usize) {
        self.pane(p).renaming = -1;
        self.sync();
        self.focus_active();
    }

    fn new_folder(&mut self, p: usize) {
        let dir = self.pane(p).path.clone();
        match ops::new_folder(&dir) {
            Ok(path) => {
                let pane = self.pane(p);
                pane.select_after_load = vec![path];
                pane.rename_after_load = true;
                self.load(p);
            }
            Err(e) => self.toast(&e),
        }
    }

    fn new_text(&mut self, p: usize) {
        let dir = self.pane(p).path.clone();
        match ops::new_text_file(&dir) {
            Ok(path) => {
                let pane = self.pane(p);
                pane.select_after_load = vec![path];
                pane.rename_after_load = true;
                self.load(p);
            }
            Err(e) => self.toast(&e),
        }
    }

    fn copy_path(&mut self, p: usize) {
        let mut targets = self.pane(p).targets();
        if targets.is_empty() {
            targets.push(self.pane(p).path.clone());
        }
        let text = targets
            .iter()
            .map(|t| t.display().to_string())
            .collect::<Vec<_>>()
            .join("\n");
        match arboard::Clipboard::new().and_then(|mut c| c.set_text(text)) {
            Ok(()) => self.toast("Path copied"),
            Err(e) => self.toast(&format!("Couldn't use the clipboard: {e}")),
        }
    }

    // ----- keyboard -----

    fn key(&mut self, p: usize, text: &str, ctrl: bool, shift: bool, alt: bool, cols: i32) -> bool {
        if std::env::var_os("GLIDE_DEBUG_KEYS").is_some() {
            eprintln!(
                "key pane={p} text={:?} ctrl={ctrl} shift={shift} alt={alt}",
                text
            );
        }
        let is = |k: Key| text == SharedString::from(k).as_str();
        // Slint sends the letter itself with Ctrl held, and modifier keys on
        // their own as private control codes (Shift = U+0010…): ignore those.
        let letter: Option<char> = text
            .chars()
            .next()
            .filter(|c| !c.is_control())
            .map(|c| c.to_ascii_lowercase());
        if letter.is_none()
            && text
                .chars()
                .next()
                .is_some_and(|c| ('\u{10}'..='\u{18}').contains(&c))
        {
            return false;
        }
        self.set_active_pane(p);
        let count = self.pane(p).view.len() as i32;

        if ctrl {
            match letter {
                Some('a') => {
                    let pane = self.pane(p);
                    pane.select_all();
                    pane.refresh_selection_flags();
                }
                Some('c') if shift => self.copy_path(p),
                Some('c') => self.put_in_clipboard(p, Transfer::Copy),
                Some('x') => self.put_in_clipboard(p, Transfer::Move),
                Some('v') => self.paste(p),
                Some('t') => self.new_tab(),
                Some('w') => {
                    let i = self.active_tab;
                    self.close_tab(i);
                }
                Some('n') if shift => self.new_folder(p),
                Some('l') => {
                    if let Some(ui) = self.ui.upgrade() {
                        ui.invoke_focus_address();
                    }
                }
                Some('f') => {
                    if let Some(ui) = self.ui.upgrade() {
                        ui.invoke_focus_search();
                    }
                }
                Some('h') => self.toggle_hidden(),
                Some('p') => self.toggle_preview(),
                Some('e') => self.toggle_dual(),
                Some('1') => self.set_view(0),
                Some('2') => self.set_view(1),
                _ if is(Key::Tab) => {
                    let n = self.tabs.len();
                    let next = if shift {
                        (self.active_tab + n - 1) % n
                    } else {
                        (self.active_tab + 1) % n
                    };
                    self.select_tab(next);
                }
                _ => return false,
            }
            self.sync();
            return true;
        }

        if alt {
            if is(Key::LeftArrow) {
                self.back(p);
            } else if is(Key::RightArrow) {
                self.forward(p);
            } else if is(Key::UpArrow) {
                self.up(p);
            } else {
                return false;
            }
            return true;
        }

        let move_to = |app: &mut App, target: i32| {
            if count == 0 {
                return;
            }
            let target = target.clamp(0, count - 1);
            let pane = app.pane(p);
            if shift {
                pane.select_range(target);
            } else {
                pane.select_only(target);
            }
            pane.refresh_selection_flags();
            app.sync();
        };
        let cursor = self.pane(p).cursor;

        if is(Key::DownArrow) {
            move_to(self, if cursor < 0 { 0 } else { cursor + cols });
        } else if is(Key::UpArrow) {
            move_to(self, if cursor < 0 { 0 } else { cursor - cols });
        } else if is(Key::RightArrow) && cols > 1 {
            move_to(self, cursor + 1);
        } else if is(Key::LeftArrow) && cols > 1 {
            move_to(self, cursor - 1);
        } else if is(Key::Home) {
            move_to(self, 0);
        } else if is(Key::End) {
            move_to(self, count - 1);
        } else if is(Key::PageDown) {
            move_to(self, cursor.max(0) + 12 * cols);
        } else if is(Key::PageUp) {
            move_to(self, cursor - 12 * cols);
        } else if text == "\n" || text == "\r" || is(Key::Return) {
            self.open_item(p, cursor, false);
        } else if is(Key::Backspace) {
            self.up(p);
        } else if is(Key::Delete) {
            if shift {
                self.ask_delete_permanently(p);
            } else {
                self.recycle(p);
            }
        } else if is(Key::F2) {
            self.start_rename(p);
        } else if is(Key::F5) {
            self.reload(p);
        } else if is(Key::F6) {
            self.send_to_other_pane(
                p,
                if shift {
                    Transfer::Move
                } else {
                    Transfer::Copy
                },
            );
        } else if is(Key::Tab) {
            if self.dual {
                let other = self.other(p);
                self.tab_mut().active = other;
                self.sync();
                self.focus_active();
            }
        } else if is(Key::Escape) {
            let pane = self.pane(p);
            if pane.search.is_some() {
                self.close_search(p);
            } else {
                pane.selected.clear();
                pane.refresh_selection_flags();
                self.sync();
            }
        } else if let Some(c) =
            letter.filter(|c| !c.is_control() && !text.is_empty() && text.chars().count() == 1)
        {
            // Type-ahead: jump to the next item starting with this letter.
            let pane = self.pane(p);
            let n = pane.view.len();
            if n == 0 {
                return true;
            }
            let start = (pane.cursor.max(-1) + 1) as usize;
            let found = (0..n).map(|k| (start + k) % n).find(|&i| {
                pane.items[pane.view[i]]
                    .entry
                    .name
                    .chars()
                    .next()
                    .map(|f| f.to_ascii_lowercase())
                    == Some(c)
            });
            if let Some(i) = found {
                move_to(self, i as i32);
            }
        } else {
            return false;
        }
        true
    }

    // ----- thumbnails & preview -----

    fn request_thumbnails(&mut self) {
        let mut jobs = Vec::new();
        let panes: Vec<usize> = if self.dual { vec![0, 1] } else { vec![0] };
        for p in panes {
            let pane = &self.tabs[self.active_tab].panes[p];
            if pane.view_mode != 1 {
                continue;
            }
            for &i in pane.view.iter().take(4000) {
                let e = &pane.items[i].entry;
                if !e.kind.has_thumbnail() {
                    continue;
                }
                let key = (e.path.clone(), TILE);
                if let Some(img) = self.thumbs.get(&key) {
                    pane.set_thumb(&e.path, img);
                } else {
                    jobs.push((e.path.clone(), e.kind, TILE));
                }
            }
        }
        if let Some(path) = &self.preview_path {
            if !self.thumbs.contains_key(&(path.clone(), PREVIEW)) {
                let kind = glide_core::kind::classify(
                    &path
                        .extension()
                        .map(|e| e.to_string_lossy().to_lowercase())
                        .unwrap_or_default(),
                );
                if kind.has_thumbnail() {
                    jobs.insert(0, (path.clone(), kind, PREVIEW));
                }
            }
        }
        self.thumbnailer.request(jobs);
    }

    fn apply_thumbnail(&mut self, path: PathBuf, size: u32, rgba: Rgba) {
        let buffer = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
            &rgba.pixels,
            rgba.width,
            rgba.height,
        );
        let image = Image::from_rgba8(buffer);
        if self.thumbs.len() > 4000 {
            self.thumbs.clear();
        }
        self.thumbs.insert((path.clone(), size), image.clone());
        if size == TILE {
            for pane in &self.tabs[self.active_tab].panes {
                pane.set_thumb(&path, &image);
            }
        } else if self.preview_path.as_ref() == Some(&path) {
            if let Some(ui) = self.ui.upgrade() {
                let mut pv = ui.get_preview();
                pv.image = image;
                pv.has_image = true;
                ui.set_preview(pv);
            }
        }
    }

    fn update_preview(&mut self) -> PreviewData {
        let p = self.active_pane();
        let pane = &self.tabs[self.active_tab].panes[p];
        let Some(item) = pane.current() else {
            self.preview_path = None;
            return PreviewData::default();
        };
        let e = item.entry.clone();
        let changed = self.preview_path.as_ref() != Some(&e.path);
        self.preview_path = Some(e.path.clone());

        let mut facts = vec![("Type", e.description.clone())];
        if e.is_dir {
            if let Some(n) = preview::folder_item_count(&e.path) {
                facts.push((
                    "Contains",
                    format!("{n} item{}", if n == 1 { "" } else { "s" }),
                ));
            }
        } else {
            facts.push((
                "Size",
                format!("{} ({} bytes)", format::size(e.size), group_digits(e.size)),
            ));
        }
        facts.push(("Modified", format::date_long(e.modified)));
        facts.push(("Created", format::date_long(e.created)));
        facts.push((
            "Location",
            e.path
                .parent()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
        ));
        if e.hidden {
            facts.push(("Attributes", "Hidden".into()));
        }

        let (text, has_text) =
            if !e.is_dir && (e.kind.is_textual() || e.kind == Kind::Other) && e.size < 50_000_000 {
                preview::text_preview(&e.path, 32 * 1024, 120)
                    .map(|(t, cut)| (if cut { t + "\n…" } else { t }, true))
                    .unwrap_or_default()
            } else {
                (String::new(), false)
            };

        let cached = self.thumbs.get(&(e.path.clone(), PREVIEW)).cloned();
        if changed && cached.is_none() && e.kind.has_thumbnail() {
            self.thumbnailer.add(e.path.clone(), e.kind, PREVIEW);
        }
        PreviewData {
            visible: true,
            title: e.name.as_str().into(),
            kind: e.kind.id().into(),
            ext: e.ext.chars().take(4).collect::<String>().into(),
            description: e.description.as_str().into(),
            facts: ModelRc::new(VecModel::from(
                facts
                    .into_iter()
                    .filter(|(_, v)| !v.is_empty())
                    .map(|(l, v)| Fact {
                        label: l.into(),
                        value: v.into(),
                    })
                    .collect::<Vec<_>>(),
            )),
            has_image: cached.is_some(),
            image: cached.unwrap_or_default(),
            text: text.into(),
            has_text,
            is_dir: e.is_dir,
        }
    }

    // ----- pushing state to the UI -----

    fn sync(&mut self) {
        let preview = if self.show_preview {
            self.update_preview()
        } else {
            PreviewData::default()
        };
        let Some(ui) = self.ui.upgrade() else { return };
        let tab = &self.tabs[self.active_tab];
        let active = self.active_pane();
        ui.set_tabs(ModelRc::new(VecModel::from(
            self.tabs
                .iter()
                .map(|t| TabData {
                    title: t.panes[if self.dual { t.active } else { 0 }].title().into(),
                })
                .collect::<Vec<_>>(),
        )));
        ui.set_active_tab(self.active_tab as i32);
        ui.set_left(tab.panes[0].state());
        ui.set_right(tab.panes[1].state());
        ui.set_active_pane(active as i32);
        ui.set_dual(self.dual);
        ui.set_show_preview(self.show_preview);
        ui.set_show_hidden(self.visibility.hidden);
        ui.set_has_clipboard(self.clipboard.is_some());
        ui.set_current_path(tab.panes[active].path.to_string_lossy().as_ref().into());
        ui.set_preview(preview);
        let title = format!("{} — Glide", tab.panes[active].title());
        set_title(&ui, &title);
    }

    fn sync_places(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let places: Vec<PlaceData> = self
            .places
            .iter()
            .map(|p| PlaceData {
                name: p.name.as_str().into(),
                icon: p.icon.into(),
                path: p.path.to_string_lossy().as_ref().into(),
                detail: SharedString::new(),
                usage: 0.0,
                is_drive: false,
            })
            .collect();
        let drives: Vec<PlaceData> = self
            .drives
            .iter()
            .map(|d| PlaceData {
                name: d.label.as_str().into(),
                icon: "drive".into(),
                path: d.path.to_string_lossy().as_ref().into(),
                detail: if d.total > 0 {
                    format!("{} free", format::size(d.free)).into()
                } else {
                    SharedString::new()
                },
                usage: if d.total > 0 {
                    1.0 - d.free as f32 / d.total as f32
                } else {
                    0.0
                },
                is_drive: true,
            })
            .collect();
        ui.set_places(ModelRc::new(VecModel::from(places)));
        ui.set_drives(ModelRc::new(VecModel::from(drives)));
    }
}

fn set_title(ui: &AppWindow, title: &str) {
    // The window title is a property of the root Window element.
    ui.set_window_title(title.into());
}

fn group_digits(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Expands %VAR% (Windows) and a leading ~ in typed paths.
fn expand(text: &str) -> String {
    let mut out = text.to_owned();
    if let Some(rest) = out.strip_prefix('~') {
        if let Some(home) = dirs_home() {
            out = format!("{}{}", home, rest);
        }
    }
    while let Some(start) = out.find('%') {
        let Some(len) = out[start + 1..].find('%') else {
            break;
        };
        let name = &out[start + 1..start + 1 + len];
        match std::env::var(name) {
            Ok(value) => out = format!("{}{}{}", &out[..start], value, &out[start + 2 + len..]),
            Err(_) => break,
        }
    }
    out
}

fn dirs_home() -> Option<String> {
    places::quick_access()
        .into_iter()
        .find(|p| p.icon == "home")
        .map(|p| p.path.display().to_string())
}
