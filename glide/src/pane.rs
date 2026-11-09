//! One file list: its folder, history, items, filter, selection and sorting.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use glide_core::format;
use glide_core::listing::{self, Entry, SortKey, Visibility};
use slint::{Image, Model, ModelRc, SharedString, VecModel};

use crate::{Crumb, FileRow, PaneState};

/// A row: a folder entry, or a search hit with where it was found.
pub struct Item {
    pub entry: Entry,
    pub location: String,
    pub snippet: String,
}

pub struct Search {
    pub query: String,
    pub contents: bool,
    pub running: bool,
    pub cancel: Arc<AtomicBool>,
}

pub struct Pane {
    pub path: PathBuf,
    pub back: Vec<PathBuf>,
    pub forward: Vec<PathBuf>,
    pub items: Vec<Item>,
    /// Indices into `items` after filtering: what is on screen.
    pub view: Vec<usize>,
    pub filter: String,
    pub sort_key: SortKey,
    pub sort_asc: bool,
    pub view_mode: i32,
    pub selected: HashSet<PathBuf>,
    pub cursor: i32,
    pub anchor: i32,
    pub renaming: i32,
    pub error: String,
    pub loading: bool,
    pub search: Option<Search>,
    /// Bumped on every navigation so late results from workers are ignored.
    pub generation: u64,
    /// Paths to select once the next listing arrives (after paste, rename…).
    pub select_after_load: Vec<PathBuf>,
    pub rename_after_load: bool,
    pub rows: Rc<VecModel<FileRow>>,
    /// Which hidden / protected items are shown (filtered here, no reload).
    pub visibility: Visibility,
    /// What the context menu is about: folder, file, multi, result, background.
    pub menu_kind: &'static str,
    pub menu_count: i32,
}

impl Pane {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            back: Vec::new(),
            forward: Vec::new(),
            items: Vec::new(),
            view: Vec::new(),
            filter: String::new(),
            sort_key: SortKey::Name,
            sort_asc: true,
            view_mode: 0,
            selected: HashSet::new(),
            cursor: -1,
            anchor: -1,
            renaming: -1,
            error: String::new(),
            loading: true,
            search: None,
            generation: 0,
            select_after_load: Vec::new(),
            rename_after_load: false,
            rows: Rc::new(VecModel::default()),
            visibility: Visibility {
                hidden: false,
                protected: false,
            },
            menu_kind: "background",
            menu_count: 0,
        }
    }

    pub fn title(&self) -> String {
        if let Some(s) = &self.search {
            return format!("Search: {}", s.query);
        }
        display_name(&self.path)
    }

    pub fn item_at(&self, view_index: i32) -> Option<&Item> {
        usize::try_from(view_index)
            .ok()
            .and_then(|i| self.view.get(i))
            .map(|&i| &self.items[i])
    }

    pub fn current(&self) -> Option<&Item> {
        self.item_at(self.cursor)
    }

    /// Selected paths, or the item under the cursor when nothing is selected.
    pub fn targets(&self) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = self
            .view
            .iter()
            .map(|&i| &self.items[i].entry.path)
            .filter(|p| self.selected.contains(*p))
            .cloned()
            .collect();
        if out.is_empty() {
            if let Some(item) = self.current() {
                out.push(item.entry.path.clone());
            }
        }
        out
    }

    pub fn set_entries(&mut self, entries: Vec<Entry>) {
        self.items = entries
            .into_iter()
            .map(|entry| Item {
                entry,
                location: String::new(),
                snippet: String::new(),
            })
            .collect();
        self.resort();
    }

    pub fn resort(&mut self) {
        if self.search.is_some() {
            return; // search results keep their arrival order
        }
        let mut entries: Vec<Entry> = self.items.drain(..).map(|i| i.entry).collect();
        listing::sort(&mut entries, self.sort_key, self.sort_asc);
        self.items = entries
            .into_iter()
            .map(|entry| Item {
                entry,
                location: String::new(),
                snippet: String::new(),
            })
            .collect();
    }

    /// Recomputes `view` from `filter` and rebuilds the rows model.
    pub fn rebuild(&mut self) {
        let needle = self.filter.to_lowercase();
        self.view = (0..self.items.len())
            .filter(|&i| {
                let e = &self.items[i].entry;
                self.visibility.shows(e)
                    && (needle.is_empty() || e.name.to_lowercase().contains(&needle))
            })
            .collect();
        let rows: Vec<FileRow> = self
            .view
            .iter()
            .map(|&i| self.row(&self.items[i]))
            .collect();
        self.rows.set_vec(rows);
        if self.cursor >= self.view.len() as i32 {
            self.cursor = self.view.len() as i32 - 1;
        }
    }

    pub fn append_items(&mut self, items: Vec<Item>) {
        let needle = self.filter.to_lowercase();
        for item in items {
            let idx = self.items.len();
            if self.visibility.shows(&item.entry)
                && (needle.is_empty() || item.entry.name.to_lowercase().contains(&needle))
            {
                self.view.push(idx);
                self.rows.push(self.row(&item));
            }
            self.items.push(item);
        }
    }

    fn row(&self, item: &Item) -> FileRow {
        let e = &item.entry;
        let stem_len = if e.is_dir {
            e.name.chars().count()
        } else {
            e.name
                .rfind('.')
                .filter(|&i| i > 0)
                .map(|i| e.name[..i].chars().count())
                .unwrap_or(e.name.chars().count())
        };
        FileRow {
            name: e.name.as_str().into(),
            kind: e.kind.id().into(),
            ext: e.ext.chars().take(4).collect::<String>().into(),
            description: e.description.as_str().into(),
            size: if e.is_dir {
                SharedString::new()
            } else {
                format::size(e.size).into()
            },
            date: format::date(e.modified).into(),
            is_dir: e.is_dir,
            selected: self.selected.contains(&e.path),
            hidden: e.hidden,
            thumb: Image::default(),
            has_thumb: false,
            location: item.location.as_str().into(),
            snippet: item.snippet.as_str().into(),
            stem_len: stem_len as i32,
            created: format::date(e.created).into(),
            ext_full: if e.is_dir {
                SharedString::new()
            } else {
                e.ext.as_str().into()
            },
            attrs: attributes(e).into(),
            folder: e
                .path
                .parent()
                .map(|p| p.display().to_string())
                .unwrap_or_default()
                .into(),
        }
    }

    /// Updates only the rows whose selection flag changed.
    pub fn refresh_selection_flags(&self) {
        for (row_index, &item_index) in self.view.iter().enumerate() {
            let want = self.selected.contains(&self.items[item_index].entry.path);
            if let Some(mut row) = self.rows.row_data(row_index) {
                if row.selected != want {
                    row.selected = want;
                    self.rows.set_row_data(row_index, row);
                }
            }
        }
    }

    pub fn set_thumb(&self, path: &Path, image: &Image) {
        for (row_index, &item_index) in self.view.iter().enumerate() {
            if self.items[item_index].entry.path == path {
                if let Some(mut row) = self.rows.row_data(row_index) {
                    row.thumb = image.clone();
                    row.has_thumb = true;
                    self.rows.set_row_data(row_index, row);
                }
            }
        }
    }

    /// Records what a right-click is about, so the menu shows the right items.
    pub fn set_menu_target(&mut self) {
        let targets = self.targets();
        self.menu_count = targets.len() as i32;
        self.menu_kind = if targets.len() > 1 {
            "multi"
        } else if self.search.is_some() {
            "result"
        } else if self.current().is_some_and(|i| i.entry.is_dir) {
            "folder"
        } else {
            "file"
        };
    }

    pub fn select_only(&mut self, index: i32) {
        self.selected.clear();
        if let Some(item) = self.item_at(index) {
            let path = item.entry.path.clone();
            self.selected.insert(path);
        }
        self.cursor = index;
        self.anchor = index;
    }

    pub fn toggle(&mut self, index: i32) {
        if let Some(item) = self.item_at(index) {
            let path = item.entry.path.clone();
            if !self.selected.remove(&path) {
                self.selected.insert(path);
            }
        }
        self.cursor = index;
        self.anchor = index;
    }

    pub fn select_range(&mut self, to: i32) {
        let from = if self.anchor >= 0 { self.anchor } else { to };
        let (a, b) = (from.min(to).max(0), from.max(to));
        self.selected.clear();
        for i in a..=b {
            if let Some(item) = self.item_at(i) {
                let path = item.entry.path.clone();
                self.selected.insert(path);
            }
        }
        self.cursor = to;
    }

    pub fn select_all(&mut self) {
        self.selected = self
            .view
            .iter()
            .map(|&i| self.items[i].entry.path.clone())
            .collect();
    }

    pub fn index_of(&self, path: &Path) -> Option<i32> {
        self.view
            .iter()
            .position(|&i| self.items[i].entry.path == path)
            .map(|i| i as i32)
    }

    pub fn status(&self) -> String {
        if self.loading && self.items.is_empty() {
            return "Loading…".into();
        }
        let shown = self.view.len();
        let mut s = if let Some(search) = &self.search {
            format!("{} result{}", shown, if shown == 1 { "" } else { "s" })
                + if search.running { " so far" } else { "" }
        } else {
            let folders = self
                .view
                .iter()
                .filter(|&&i| self.items[i].entry.is_dir)
                .count();
            let files = shown - folders;
            format!(
                "{} folder{} · {} file{}",
                folders,
                plural(folders),
                files,
                plural(files)
            )
        };
        if !self.filter.is_empty() && self.search.is_none() {
            s.push_str(&format!(" matching “{}”", self.filter));
        }
        let selected: Vec<&Entry> = self
            .view
            .iter()
            .map(|&i| &self.items[i].entry)
            .filter(|e| self.selected.contains(&e.path))
            .collect();
        if !selected.is_empty() {
            let bytes: u64 = selected.iter().map(|e| e.size).sum();
            s.push_str(&format!("  ·  {} selected", selected.len()));
            if bytes > 0 {
                s.push_str(&format!(" ({})", format::size(bytes)));
            }
        }
        let concealed = self
            .items
            .iter()
            .filter(|it| !self.visibility.shows(&it.entry))
            .count();
        if concealed > 0 && self.search.is_none() {
            s.push_str(&format!("  ·  {concealed} hidden (Ctrl+H to show)"));
        }
        s
    }

    pub fn state(&self) -> PaneState {
        let crumbs: Vec<Crumb> = ancestors(&self.path)
            .iter()
            .map(|p| Crumb {
                label: display_name(p).into(),
            })
            .collect();
        let (search_title, searching) = match &self.search {
            Some(s) => (
                format!(
                    "{} for “{}” in {}",
                    if s.contents {
                        "Names & contents"
                    } else {
                        "Names"
                    },
                    s.query,
                    display_name(&self.path)
                ),
                s.running,
            ),
            None => (String::new(), false),
        };
        PaneState {
            path: self.path.to_string_lossy().as_ref().into(),
            crumbs: ModelRc::new(VecModel::from(crumbs)),
            rows: ModelRc::from(self.rows.clone()),
            status: self.status().into(),
            error: self.error.as_str().into(),
            view_mode: self.view_mode,
            sort_key: match self.sort_key {
                SortKey::Name => 0,
                SortKey::Modified => 1,
                SortKey::Kind => 2,
                SortKey::Size => 3,
                SortKey::Created => 4,
                SortKey::Extension => 5,
            },
            sort_asc: self.sort_asc,
            cursor: self.cursor,
            renaming: self.renaming,
            can_back: !self.back.is_empty(),
            can_forward: !self.forward.is_empty(),
            search_mode: self.search.is_some(),
            search_title: search_title.into(),
            searching,
            menu_kind: self.menu_kind.into(),
            menu_count: self.menu_count,
            empty_text: if self.search.is_some() {
                "No results".into()
            } else if !self.filter.is_empty() {
                "Nothing matches the filter".into()
            } else if self.loading {
                "".into()
            } else {
                "This folder is empty".into()
            },
        }
    }
}

/// Explorer-style attribute letters: R(ead-only), H(idden), S(ystem).
fn attributes(e: &Entry) -> String {
    [(e.readonly, 'R'), (e.hidden, 'H'), (e.system, 'S')]
        .iter()
        .filter(|(on, _)| *on)
        .map(|(_, c)| *c)
        .collect()
}

fn plural(n: usize) -> &'static str {
    if n == 1 {
        ""
    } else {
        "s"
    }
}

/// Root first: `C:\Users\Alex` → [`C:\`, `C:\Users`, `C:\Users\Alex`].
pub fn ancestors(path: &Path) -> Vec<PathBuf> {
    let mut list: Vec<PathBuf> = path.ancestors().map(Path::to_path_buf).collect();
    list.reverse();
    list
}

pub fn display_name(path: &Path) -> String {
    if let Some(name) = path.file_name() {
        return name.to_string_lossy().into_owned();
    }
    // Roots: "C:\" → "C:", "/" → "/".
    let s = path.to_string_lossy();
    let trimmed = s.trim_end_matches(['\\', '/']);
    if trimmed.is_empty() {
        "/".into()
    } else {
        trimmed.to_owned()
    }
}
