//! What the native app needs from the system: its folders (shared with the
//! Tauri version, so history and settings carry over), starting with the
//! system, a single running copy, and the tray icon (Windows).

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;

/// Same identifier as the Tauri app (tauri.conf.json), so both read the same files.
const IDENTIFIER: &str = "app.vigil.monitor";

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

/// `%APPDATA%\app.vigil.monitor` (Windows), `~/.local/share/app.vigil.monitor` (Linux).
pub fn data_dir() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| home().map(|h| h.join(".local/share")))
    }?;
    Some(base.join(IDENTIFIER))
}

/// `%LOCALAPPDATA%\app.vigil.monitor` (Windows), `~/.cache/app.vigil.monitor` (Linux).
pub fn cache_dir() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| home().map(|h| h.join(".cache")))
    }?;
    Some(base.join(IDENTIFIER))
}

// ---------- crashes ----------

/// Vigil has no console and a panic closes it at once: write what happened
/// to `crash.log` in the data folder, so it can be reported.
pub fn log_crashes() {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(dir) = data_dir() {
            let _ = std::fs::create_dir_all(&dir);
            let text = format!(
                "{} · Vigil {} · {}\n{info}\n{}\n",
                chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
                env!("CARGO_PKG_VERSION"),
                std::env::consts::OS,
                std::backtrace::Backtrace::force_capture(),
            );
            let _ = std::fs::write(dir.join("crash.log"), text);
        }
        before(info);
    }));
}

// ---------- single instance ----------

fn port_file() -> Option<PathBuf> {
    data_dir().map(|d| d.join("native-instance.port"))
}

/// If another copy runs, asks it to show its window and returns true (this
/// copy should then quit). Otherwise starts listening for such requests:
/// `on_show` is called (from a background thread) when one arrives.
pub fn single_instance(show_existing: bool, on_show: impl Fn() + Send + 'static) -> bool {
    if let Some(port) = port_file()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|p| p.trim().parse::<u16>().ok())
    {
        if let Ok(mut stream) = TcpStream::connect(("127.0.0.1", port)) {
            let _ = stream.write_all(if show_existing { b"show" } else { b"ping" });
            return true;
        }
    }
    let Ok(listener) = TcpListener::bind(("127.0.0.1", 0)) else {
        return false;
    };
    if let (Some(file), Ok(addr)) = (port_file(), listener.local_addr()) {
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(file, addr.port().to_string());
    }
    let _ = std::thread::Builder::new()
        .name("vigil-instance".into())
        .spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut buf = [0u8; 4];
                if stream.read_exact(&mut buf).is_ok() && &buf == b"show" {
                    on_show();
                }
            }
        });
    false
}

// ---------- start with the system ----------

#[cfg(windows)]
const RUN_VALUE: &str = "Vigil (native)";

#[cfg(windows)]
pub fn autostart_enabled() -> bool {
    use winreg::enums::HKEY_CURRENT_USER;
    winreg::RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Run")
        .and_then(|k| k.get_value::<String, _>(RUN_VALUE))
        // This executable, whatever its name (`Vigil.exe` once installed) and
        // folder; a value left by a copy elsewhere doesn't count.
        .map(|v| {
            std::env::current_exe().is_ok_and(|exe| {
                v.to_lowercase()
                    .contains(&exe.display().to_string().to_lowercase())
            })
        })
        .unwrap_or(false)
}

#[cfg(windows)]
pub fn set_autostart(on: bool) -> Result<(), String> {
    use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};
    let key = winreg::RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(
            r"Software\Microsoft\Windows\CurrentVersion\Run",
            KEY_SET_VALUE,
        )
        .map_err(|e| e.to_string())?;
    if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        key.set_value(
            RUN_VALUE,
            &format!("\"{}\" {}", exe.display(), vigil_app::MINIMIZED_ARG),
        )
        .map_err(|e| e.to_string())
    } else {
        match key.delete_value(RUN_VALUE) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

#[cfg(not(windows))]
fn desktop_file() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| home().map(|h| h.join(".config")))
        .map(|d| d.join("autostart/vigil-native.desktop"))
}

#[cfg(not(windows))]
pub fn autostart_enabled() -> bool {
    desktop_file().is_some_and(|f| f.exists())
}

#[cfg(not(windows))]
pub fn set_autostart(on: bool) -> Result<(), String> {
    let file = desktop_file().ok_or("no config folder")?;
    if on {
        // An AppImage runs from a temporary mount: `APPIMAGE` is the file itself.
        let exe = match std::env::var_os("APPIMAGE") {
            Some(file) => PathBuf::from(file),
            None => std::env::current_exe().map_err(|e| e.to_string())?,
        };
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        std::fs::write(
            &file,
            format!(
                "[Desktop Entry]\nType=Application\nName=Vigil\nExec=\"{}\" {}\n",
                exe.display(),
                vigil_app::MINIMIZED_ARG
            ),
        )
        .map_err(|e| e.to_string())
    } else {
        match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        }
    }
}

/// Opens the web (Tauri) version for the pages not ported yet, if it is
/// installed next to this one or in its usual place.
pub fn open_web_version() -> bool {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join(if cfg!(windows) { "vigil.exe" } else { "vigil" }));
        }
    }
    if let Some(p) = std::env::var_os("LOCALAPPDATA") {
        candidates.push(PathBuf::from(p).join(r"Vigil\vigil.exe"));
    }
    if let Some(p) = std::env::var_os("ProgramFiles") {
        candidates.push(PathBuf::from(p).join(r"Vigil\vigil.exe"));
    }
    candidates
        .into_iter()
        .find(|c| c.exists())
        .is_some_and(|c| std::process::Command::new(c).spawn().is_ok())
}

// ---------- tray (Windows) ----------

#[cfg(windows)]
pub mod tray {
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{
        Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    };

    pub struct Tray {
        icon: TrayIcon,
        open: MenuItem,
        quit: MenuItem,
    }

    /// Builds the tray icon; `on_open` and `on_quit` run on the UI thread's
    /// message loop (no polling: the crate calls us back).
    pub fn build(
        on_open: impl Fn() + Send + Sync + 'static,
        on_quit: impl Fn() + Send + Sync + 'static,
    ) -> Option<Tray> {
        let (open_label, quit_label) = vigil_app::tray_labels();
        let open = MenuItem::new(open_label, true, None);
        let quit = MenuItem::new(quit_label, true, None);
        let menu = Menu::new();
        menu.append_items(&[&open, &PredefinedMenuItem::separator(), &quit])
            .ok()?;
        let (open_id, quit_id) = (open.id().clone(), quit.id().clone());
        let on_open = std::sync::Arc::new(on_open);
        let on_open2 = on_open.clone();
        MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
            if e.id == open_id {
                on_open2();
            } else if e.id == quit_id {
                on_quit();
            }
        }));
        TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = e
            {
                on_open();
            }
        }));
        let icon = TrayIconBuilder::new()
            .with_tooltip("Vigil")
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_icon(icon())
            .build()
            .ok()?;
        Some(Tray { icon, open, quit })
    }

    impl Tray {
        pub fn set_tooltip(&self, text: &str) {
            let _ = self.icon.set_tooltip(Some(text));
        }

        pub fn relabel(&self) {
            let (open, quit) = vigil_app::tray_labels();
            self.open.set_text(open);
            self.quit.set_text(quit);
        }
    }

    /// The app icon (the PNG shipped with the Tauri app), decoded at build time.
    fn icon() -> Icon {
        let (rgba, w, h) = crate::icon::rgba();
        Icon::from_rgba(rgba, w, h)
            .unwrap_or_else(|_| Icon::from_rgba(vec![0; 4], 1, 1).expect("1×1 icon"))
    }
}
