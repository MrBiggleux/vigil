//! The display language: "system" (default), English or French. Saved in the
//! app data folder and applied before anything writes text (tray, Activity).

use std::path::PathBuf;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use vigil_core::i18n::{self, Lang, Preference};

const FILE: &str = "language.json";

fn file(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join(FILE))
}

fn saved(app: &AppHandle) -> Preference {
    file(app)
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// Applies the saved preference; called once at startup.
pub fn init(app: &AppHandle) {
    i18n::set(saved(app).resolve());
}

#[derive(Serialize)]
pub struct LanguageView {
    preference: Preference,
    /// The language in use once "system" is resolved.
    resolved: Lang,
}

#[tauri::command]
pub fn language_get(app: AppHandle) -> LanguageView {
    let preference = saved(&app);
    LanguageView {
        preference,
        resolved: preference.resolve(),
    }
}

#[tauri::command]
pub fn language_set(preference: Preference, app: AppHandle) -> LanguageView {
    if let Some(f) = file(&app) {
        if let Some(dir) = f.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(f, serde_json::to_string(&preference).unwrap_or_default());
    }
    let resolved = preference.resolve();
    i18n::set(resolved);
    // The tray menu is built once: rebuild it in the new language. The
    // tooltip is rewritten by the sampler on its next tick.
    if let Some(tray) = app.tray_by_id(crate::TRAY_ID) {
        if let Ok(menu) = crate::tray_menu(&app) {
            let _ = tray.set_menu(Some(menu));
        }
    }
    let _ = app.emit("language-changed", resolved);
    LanguageView {
        preference,
        resolved,
    }
}
