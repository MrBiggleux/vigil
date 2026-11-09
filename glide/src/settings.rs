//! Layout and view preferences, kept between runs in a tiny `key = value`
//! file (`%APPDATA%\Glide\settings.ini`). Unknown or broken lines are ignored.

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::{AppWindow, Columns};

#[derive(Debug, Default)]
pub struct Settings(BTreeMap<String, String>);

fn file() -> Option<PathBuf> {
    glide_core::places::config_dir().map(|d| d.join("settings.ini"))
}

impl Settings {
    pub fn load() -> Self {
        let text = file()
            .and_then(|f| std::fs::read_to_string(f).ok())
            .unwrap_or_default();
        Self(
            text.lines()
                .filter_map(|l| l.split_once('='))
                .map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned()))
                .collect(),
        )
    }

    pub fn save(&self) {
        let Some(f) = file() else { return };
        if let Some(dir) = f.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let text: String = self.0.iter().map(|(k, v)| format!("{k} = {v}\n")).collect();
        let _ = std::fs::write(f, text);
    }

    pub fn bool(&self, key: &str) -> Option<bool> {
        self.0.get(key).map(|v| v == "true")
    }

    pub fn num(&self, key: &str) -> Option<f32> {
        self.0.get(key).and_then(|v| v.parse().ok())
    }

    pub fn set(&mut self, key: &str, value: impl ToString) {
        self.0.insert(key.to_owned(), value.to_string());
    }

    /// Applies saved widths and columns to the window.
    pub fn apply_layout(&self, ui: &AppWindow) {
        if let Some(w) = self.num("sidebar_width") {
            ui.set_sidebar_w(w.clamp(150.0, 420.0));
        }
        if let Some(w) = self.num("tree_width") {
            ui.set_tree_w(w.clamp(160.0, 520.0));
        }
        if let Some(w) = self.num("preview_width") {
            ui.set_preview_w(w.clamp(220.0, 640.0));
        }
        let mut c = ui.get_columns();
        macro_rules! col {
            ($show:ident, $width:ident, $name:literal) => {
                if let Some(b) = self.bool(concat!("column_", $name)) {
                    c.$show = b;
                }
                if let Some(w) = self.num(concat!("column_", $name, "_width")) {
                    c.$width = w.clamp(50.0, 600.0);
                }
            };
        }
        col!(modified, modified_w, "modified");
        col!(created, created_w, "created");
        col!(kind, kind_w, "type");
        col!(size, size_w, "size");
        col!(ext, ext_w, "extension");
        col!(attrs, attrs_w, "attributes");
        col!(folder, folder_w, "folder");
        ui.set_columns(c);
    }

    /// Reads widths and columns back from the window.
    pub fn capture_layout(&mut self, ui: &AppWindow) {
        self.set("sidebar_width", ui.get_sidebar_w());
        self.set("tree_width", ui.get_tree_w());
        self.set("preview_width", ui.get_preview_w());
        let c: Columns = ui.get_columns();
        for (name, show, width) in [
            ("modified", c.modified, c.modified_w),
            ("created", c.created, c.created_w),
            ("type", c.kind, c.kind_w),
            ("size", c.size, c.size_w),
            ("extension", c.ext, c.ext_w),
            ("attributes", c.attrs, c.attrs_w),
            ("folder", c.folder, c.folder_w),
        ] {
            self.set(&format!("column_{name}"), show);
            self.set(&format!("column_{name}_width"), width.round());
        }
    }
}
