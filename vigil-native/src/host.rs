//! vigil-app's view of the native window. The services call it from their
//! own threads; everything that touches the UI is posted to the UI thread.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use vigil_app::{Host, WindowState};
use vigil_core::Report;

use crate::AppWindow;

/// What the UI thread tells the services about the window, and the latest
/// report waiting to be shown.
#[derive(Default)]
pub struct Shared {
    pub visible: AtomicBool,
    pub minimized: AtomicBool,
    pub focused: AtomicBool,
    pending: Mutex<Option<Arc<Report>>>,
}

pub struct NativeHost {
    pub shared: Arc<Shared>,
    pub ui: slint::Weak<AppWindow>,
}

impl Host for NativeHost {
    fn data_dir(&self) -> Option<PathBuf> {
        crate::platform::data_dir()
    }

    fn cache_dir(&self) -> Option<PathBuf> {
        crate::platform::cache_dir()
    }

    fn emit(&self, name: &str, _json: &dyn Fn() -> serde_json::Value) {
        // A native UI doesn't need the payload: it reads what it shows from
        // the services. Only the events that change what is on screen matter.
        let name = match name {
            "optimizer" | "language-changed" | "identity-flags" | "activity" | "weekly"
            | "software-scan" | "health" | "crashes" | "thermal" | "disk-scan-progress"
            | "disk-scan-done" | "remote" | "self-update" => name.to_owned(),
            _ => return,
        };
        let _ = self
            .ui
            .upgrade_in_event_loop(move |ui| crate::controller::on_event(&ui, &name));
    }

    fn report(&self, report: &Report) {
        if crate::mock::enabled() {
            return; // the simulated laptop replaces the real measurements
        }
        // Coalesce: if the UI hasn't drawn the previous report yet, replace
        // it rather than queueing a second redraw.
        let was_empty = {
            let Ok(mut pending) = self.shared.pending.lock() else {
                return;
            };
            let was_empty = pending.is_none();
            *pending = Some(Arc::new(report.clone()));
            was_empty
        };
        if was_empty {
            let shared = self.shared.clone();
            let _ = self.ui.upgrade_in_event_loop(move |ui| {
                let report = shared.pending.lock().ok().and_then(|mut p| p.take());
                if let Some(report) = report {
                    crate::controller::on_report(&ui, report);
                }
            });
        }
    }

    fn notify(&self, title: &str, body: &str) {
        let (title, body) = (title.to_owned(), body.to_owned());
        // The system call can block (D-Bus on Linux): never on a service thread.
        let _ = std::thread::Builder::new()
            .name("vigil-notify".into())
            .spawn(move || {
                let _ = notify_rust::Notification::new()
                    .appname("Vigil")
                    .summary(&title)
                    .body(&body)
                    .show();
            });
    }

    fn window(&self) -> WindowState {
        WindowState {
            visible: self.shared.visible.load(Ordering::Relaxed),
            focused: self.shared.focused.load(Ordering::Relaxed),
            minimized: self.shared.minimized.load(Ordering::Relaxed),
        }
    }

    fn set_tray_tooltip(&self, text: &str) {
        let text = text.to_owned();
        let _ = self
            .ui
            .upgrade_in_event_loop(move |_| crate::set_tray_tooltip(&text));
    }

    fn language_changed(&self) {
        let _ = self
            .ui
            .upgrade_in_event_loop(|ui| crate::controller::on_event(&ui, "language-changed"));
    }

    fn exit(&self, _code: i32) {
        let _ = self.ui.upgrade_in_event_loop(|_| crate::quit());
    }
}
