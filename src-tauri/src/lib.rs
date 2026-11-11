//! Desktop shell (Tauri): the window, the tray and the web view. Everything
//! else — sampler, journal, updates, history, health… — lives in vigil-app;
//! this crate forwards its events to the web view and exposes its functions
//! as commands (commands.rs).

use std::sync::Arc;
use std::thread;
use std::time::Duration;

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WindowEvent};
use tauri_plugin_notification::NotificationExt;
use vigil_app::{Ctx, Host, WindowState, ELEVATED_ARG, MINIMIZED_ARG};
use vigil_core::Report;

mod ai;
mod commands;

const MAIN_WINDOW: &str = "main";
const TRAY_ID: &str = "vigil-tray";

/// vigil-app's view of the Tauri shell.
struct TauriHost(AppHandle);

impl Host for TauriHost {
    fn data_dir(&self) -> Option<std::path::PathBuf> {
        self.0.path().app_data_dir().ok()
    }

    fn cache_dir(&self) -> Option<std::path::PathBuf> {
        self.0.path().app_cache_dir().ok()
    }

    fn emit(&self, name: &str, json: &dyn Fn() -> serde_json::Value) {
        let _ = self.0.emit(name, json());
    }

    fn report(&self, report: &Report) {
        let _ = self.0.emit("report", report);
    }

    fn notify(&self, title: &str, body: &str) {
        let _ = self
            .0
            .notification()
            .builder()
            .title(title)
            .body(body)
            .show();
    }

    fn window(&self) -> WindowState {
        self.0
            .get_webview_window(MAIN_WINDOW)
            .map(|w| WindowState {
                visible: w.is_visible().unwrap_or(false),
                focused: w.is_focused().unwrap_or(false),
                minimized: w.is_minimized().unwrap_or(false),
            })
            .unwrap_or_default()
    }

    fn set_tray_tooltip(&self, text: &str) {
        if let Some(tray) = self.0.tray_by_id(TRAY_ID) {
            let _ = tray.set_tooltip(Some(text));
        }
    }

    fn language_changed(&self) {
        // The tray menu is built once: rebuild it in the new language.
        if let (Some(tray), Ok(menu)) = (self.0.tray_by_id(TRAY_ID), tray_menu(&self.0)) {
            let _ = tray.set_menu(Some(menu));
        }
    }

    fn exit(&self, code: i32) {
        self.0.exit(code);
    }
}

fn ctx(app: &AppHandle) -> Ctx {
    app.state::<Ctx>().inner().clone()
}

#[tauri::command]
fn latest_report(app: AppHandle) -> Option<Report> {
    vigil_app::latest_report(&ctx(&app))
}

#[tauri::command]
fn process_details(pids: Vec<u32>, app: AppHandle) -> Vec<vigil_app::ProcessDetails> {
    vigil_app::process_details(&ctx(&app), &pids)
}

#[tauri::command]
fn refresh_interval(app: AppHandle) -> u64 {
    vigil_app::refresh_interval(&ctx(&app))
}

#[tauri::command]
fn set_refresh_interval(ms: u64, app: AppHandle) -> u64 {
    vigil_app::set_refresh_interval(&ctx(&app), ms)
}

#[tauri::command]
fn autostart_enabled(app: AppHandle) -> bool {
    use tauri_plugin_autostart::ManagerExt;
    app.autolaunch().is_enabled().unwrap_or(false)
}

#[tauri::command]
fn set_autostart(enabled: bool, app: AppHandle) -> Result<(), String> {
    use tauri_plugin_autostart::ManagerExt;
    let launcher = app.autolaunch();
    if enabled {
        launcher.enable()
    } else {
        launcher.disable()
    }
    .map_err(|e| e.to_string())
}

pub fn run() {
    // The non-elevated copy is still closing: give it a moment, or the
    // single-instance guard would hand control back to it.
    if std::env::args().any(|a| a == ELEVATED_ARG) {
        thread::sleep(Duration::from_millis(1500));
    }
    tauri::Builder::default()
        // Launching Vigil a second time just brings the existing window back.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            // A second copy started at login must not pop the window up.
            if !args.iter().any(|a| a == MINIMIZED_ARG) {
                show_main_window(app)
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        // Starts with Windows in the tray (`--minimized`), like Ressac did.
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec![MINIMIZED_ARG]),
        ))
        .setup(move |app| {
            let vigil = Ctx::new(Arc::new(TauriHost(app.handle().clone())));
            app.manage(vigil.clone());
            app.manage(ai::AiState::load(app.handle()));
            vigil_app::start(&vigil);
            build_tray(app.handle())?;
            if std::env::args().any(|a| a == MINIMIZED_ARG) {
                // Started with Windows: stay quietly in the tray.
                if let Some(w) = app.get_webview_window(MAIN_WINDOW) {
                    let _ = w.hide();
                }
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing the window hides it: monitoring continues from the tray.
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == MAIN_WINDOW {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::language::language_get,
            commands::language::language_set,
            latest_report,
            process_details,
            commands::identity::app_identity,
            commands::identity::app_identity_package,
            commands::identity::app_identity_online,
            commands::identity::exe_identities,
            commands::identity::identity_settings,
            commands::identity::identity_set_settings,
            commands::identity::identity_flags,
            refresh_interval,
            set_refresh_interval,
            ai::ai_get_settings,
            ai::ai_save_settings,
            ai::ai_set_api_key,
            ai::ai_list_models,
            ai::ai_chat,
            ai::ai_cancel,
            ai::copilot_status,
            ai::copilot_login,
            ai::copilot_login_cancel,
            ai::open_github,
            commands::storage::disk_volumes,
            commands::storage::disk_scan_start,
            commands::storage::disk_scan_cancel,
            commands::storage::disk_children,
            commands::storage::disk_ancestors,
            commands::storage::disk_largest_files,
            commands::storage::reveal_path,
            commands::storage::cleanup_targets,
            commands::storage::cleanup_estimate,
            commands::storage::cleanup_run,
            commands::storage::system_inventory,
            commands::health::health_check,
            commands::weekly::weekly_list,
            commands::optimizer::optimizer_state,
            commands::optimizer::optimizer_run,
            commands::optimizer::optimizer_set_settings,
            commands::optimizer::optimizer_wsl_shutdown,
            commands::weekly::weekly_get,
            commands::weekly::weekly_generate,
            commands::weekly::weekly_settings,
            commands::weekly::weekly_set_settings,
            commands::storage::end_processes,
            commands::activity::activity_list,
            commands::history::history_timeline,
            commands::history::history_moment,
            commands::activity::activity_mark_read,
            commands::activity::activity_clear,
            commands::activity::activity_settings,
            commands::activity::activity_set_settings,
            commands::activity::activity_add,
            commands::activity::activity_test,
            commands::services::services_list,
            commands::services::service_control,
            commands::services::service_set_start,
            commands::services::relaunch_as_admin,
            commands::services::service_removal_info,
            commands::services::service_delete,
            commands::services::service_uninstall,
            commands::services::service_backups,
            commands::services::service_restore,
            commands::services::service_forget_backup,
            commands::software::software_state,
            commands::software::software_scan,
            commands::software::software_details,
            commands::software::software_versions,
            commands::software::software_upgrade,
            commands::software::software_download,
            commands::software::software_install_interactive,
            commands::software::software_installers,
            commands::software::software_run_installer,
            commands::software::software_set_policy,
            commands::software::software_set_sources,
            commands::software::software_set_background,
            commands::software::software_check_now,
            commands::software::software_set_download_dir,
            commands::software::software_download_stats,
            commands::software::software_clean_downloads,
            commands::software::software_open_downloads,
            commands::software::software_open_url,
            commands::software::software_icons,
            autostart_enabled,
            set_autostart
        ])
        .build(tauri::generate_context!())
        .expect("error while building Vigil")
        .run(|_, event| {
            // A real-time ETW session outlives its process: end the network trace.
            if let tauri::RunEvent::Exit = event {
                vigil_app::shutdown();
            }
        });
}

/// The tray menu, in the current language (rebuilt when it changes).
fn tray_menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let (open_label, quit_label) = vigil_app::tray_labels();
    let open = MenuItem::with_id(app, "open", open_label, true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", quit_label, true, None::<&str>)?;
    Menu::with_items(app, &[&open, &separator, &quit])
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let menu = tray_menu(app)?;

    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("Vigil")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => show_main_window(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}
