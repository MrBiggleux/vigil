//! The application context, independent of any UI toolkit.
//!
//! The services (journal, updates, history, health, optimizer…) were written
//! against Tauri's `AppHandle`. `Ctx` gives them the same few things — managed
//! state, the data folder, events, notifications, the window's visibility —
//! through a `Host` the front end implements: the Tauri shell forwards events
//! to the web view, the native (Slint) app reacts to them directly.

use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde::Serialize;
use vigil_core::Report;

/// What the front end looks like right now.
#[derive(Debug, Clone, Copy, Default)]
pub struct WindowState {
    pub visible: bool,
    pub focused: bool,
    pub minimized: bool,
}

/// Implemented by each front end (Tauri, native).
pub trait Host: Send + Sync + 'static {
    /// The folder for Vigil's settings, journal, history…
    fn data_dir(&self) -> Option<PathBuf>;
    /// Disposable files (icons…). By default a `cache` folder in the data folder.
    fn cache_dir(&self) -> Option<PathBuf> {
        self.data_dir().map(|d| d.join("cache"))
    }
    /// An event for the UI. `json` builds the payload for front ends that need
    /// it serialized (the web view); a native UI ignores it and reads the
    /// state it needs from the services instead.
    fn emit(&self, name: &str, json: &dyn Fn() -> serde_json::Value);
    /// A new live report, every tick while the window is looked at.
    fn report(&self, _report: &Report) {}
    /// A system notification.
    fn notify(&self, title: &str, body: &str);
    fn window(&self) -> WindowState;
    /// The tray icon's tooltip (only called when the text changes).
    fn set_tray_tooltip(&self, _text: &str) {}
    /// The display language changed: rebuild menus written in the old one.
    fn language_changed(&self) {}
    /// Quit the whole application.
    fn exit(&self, code: i32);
}

struct Inner {
    host: Arc<dyn Host>,
    states: Mutex<HashMap<TypeId, &'static (dyn Any + Send + Sync)>>,
}

/// Cheap to clone; shared by every service and thread.
#[derive(Clone)]
pub struct Ctx(Arc<Inner>);

impl Ctx {
    pub fn new(host: Arc<dyn Host>) -> Self {
        Self(Arc::new(Inner {
            host,
            states: Mutex::new(HashMap::new()),
        }))
    }

    pub fn host(&self) -> &dyn Host {
        &*self.0.host
    }

    /// Registers a piece of state for the whole life of the application.
    /// States are singletons that live until exit: they are leaked on purpose,
    /// which is what lets `state()` hand out plain references.
    pub fn manage<T: Send + Sync + 'static>(&self, value: T) {
        let leaked: &'static T = Box::leak(Box::new(value));
        if let Ok(mut states) = self.0.states.lock() {
            states.insert(TypeId::of::<T>(), leaked);
        }
    }

    /// A state registered with `manage`. Panics if it never was (a startup bug).
    pub fn state<T: Send + Sync + 'static>(&self) -> &'static T {
        self.try_state::<T>()
            .unwrap_or_else(|| panic!("state not managed: {}", std::any::type_name::<T>()))
    }

    pub fn try_state<T: Send + Sync + 'static>(&self) -> Option<&'static T> {
        let states = self.0.states.lock().ok()?;
        let any: &'static (dyn Any + Send + Sync) = *states.get(&TypeId::of::<T>())?;
        any.downcast_ref::<T>()
    }

    pub fn emit<S: Serialize>(&self, name: &str, payload: S) -> Result<(), String> {
        self.0.host.emit(name, &|| {
            serde_json::to_value(&payload).unwrap_or(serde_json::Value::Null)
        });
        Ok(())
    }

    pub fn path(&self) -> Paths<'_> {
        Paths(self)
    }

    pub fn notification(&self) -> Notifications<'_> {
        Notifications(self)
    }

    /// The main window, as the services see it (visible, focused, minimized).
    pub fn get_webview_window(&self, _label: &str) -> Option<Window<'_>> {
        Some(Window(self))
    }

    pub fn exit(&self, code: i32) {
        self.0.host.exit(code);
    }
}

pub struct Paths<'a>(&'a Ctx);

impl Paths<'_> {
    pub fn app_data_dir(&self) -> Result<PathBuf, String> {
        self.0
             .0
            .host
            .data_dir()
            .ok_or_else(|| "no data folder".to_owned())
    }

    /// Disposable files (icons…): a `cache` folder inside the data folder.
    pub fn app_cache_dir(&self) -> Result<PathBuf, String> {
        self.0
             .0
            .host
            .cache_dir()
            .ok_or_else(|| "no cache folder".to_owned())
    }
}

pub struct Notifications<'a>(&'a Ctx);

impl<'a> Notifications<'a> {
    pub fn builder(self) -> Notification<'a> {
        Notification {
            ctx: self.0,
            title: String::new(),
            body: String::new(),
        }
    }
}

pub struct Notification<'a> {
    ctx: &'a Ctx,
    title: String,
    body: String,
}

impl Notification<'_> {
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }

    pub fn body(mut self, body: impl Into<String>) -> Self {
        self.body = body.into();
        self
    }

    pub fn show(self) -> Result<(), String> {
        self.ctx.0.host.notify(&self.title, &self.body);
        Ok(())
    }
}

pub struct Window<'a>(&'a Ctx);

impl Window<'_> {
    pub fn is_visible(&self) -> Result<bool, String> {
        Ok(self.0 .0.host.window().visible)
    }

    pub fn is_focused(&self) -> Result<bool, String> {
        Ok(self.0 .0.host.window().focused)
    }

    pub fn is_minimized(&self) -> Result<bool, String> {
        Ok(self.0 .0.host.window().minimized)
    }
}

/// A progress stream from a long task to the UI (Tauri's `Channel`).
pub struct Channel<T>(Arc<dyn Fn(T) + Send + Sync>);

impl<T> Clone for Channel<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T> Channel<T> {
    pub fn new(f: impl Fn(T) + Send + Sync + 'static) -> Self {
        Self(Arc::new(f))
    }

    pub fn send(&self, value: T) -> Result<(), String> {
        (self.0)(value);
        Ok(())
    }
}
