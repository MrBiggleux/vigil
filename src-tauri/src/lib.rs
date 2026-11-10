//! Desktop shell: runs the monitor on a background thread, keeps living in the
//! system tray when the window is closed, and pushes reports to the UI.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};

mod activity;
mod ai;
mod background;
mod health;
mod history;
mod identity;
mod language;
mod optimizer;
mod perf;
mod services;
mod shell;
mod software;
mod storage;
mod weekly;
use vigil_core::{Monitor, Report};

const MAIN_WINDOW: &str = "main";
pub(crate) const TRAY_ID: &str = "vigil-tray";
const DEFAULT_INTERVAL_MS: u64 = 1500;
/// Measuring pace while the window is hidden or minimized.
const HIDDEN_INTERVAL_MS: u64 = 3000;

pub(crate) struct AppState {
    pub(crate) latest: Mutex<Option<Report>>,
    interval_ms: AtomicU64,
}

#[tauri::command]
fn latest_report(state: State<'_, Arc<AppState>>) -> Option<Report> {
    state.latest.lock().ok().and_then(|r| r.clone())
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct ProcessDetails {
    pid: u32,
    exe: Option<String>,
    command_line: String,
}

/// Paths and command lines of the given processes, from the latest sample.
/// They are not in the live report: they are often kilobytes per process
/// (browsers, Electron apps) and only matter when an app is opened.
#[tauri::command]
fn process_details(pids: Vec<u32>, state: State<'_, Arc<AppState>>) -> Vec<ProcessDetails> {
    let Ok(latest) = state.latest.lock() else {
        return Vec::new();
    };
    let Some(report) = latest.as_ref() else {
        return Vec::new();
    };
    report
        .snapshot
        .apps
        .iter()
        .flat_map(|a| &a.processes)
        .filter(|p| pids.contains(&p.pid))
        .map(|p| ProcessDetails {
            pid: p.pid,
            exe: p.exe.as_deref().map(str::to_owned),
            command_line: p.command_line.to_string(),
        })
        .collect()
}

#[tauri::command]
fn refresh_interval(state: State<'_, Arc<AppState>>) -> u64 {
    state.interval_ms.load(Ordering::Relaxed)
}

#[tauri::command]
fn set_refresh_interval(ms: u64, state: State<'_, Arc<AppState>>) -> u64 {
    let ms = ms.clamp(500, 10_000);
    state.interval_ms.store(ms, Ordering::Relaxed);
    ms
}

/// Passed by the "start with Windows" entry: stay in the tray.
const MINIMIZED_ARG: &str = "--minimized";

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

/// Passed when Vigil relaunches itself with administrator rights.
pub(crate) const ELEVATED_ARG: &str = "--elevated";

pub fn run() {
    // The non-elevated copy is still closing: give it a moment, or the
    // single-instance guard would hand control back to it.
    if std::env::args().any(|a| a == ELEVATED_ARG) {
        thread::sleep(Duration::from_millis(1500));
    }
    let state = Arc::new(AppState {
        latest: Mutex::new(None),
        interval_ms: AtomicU64::new(DEFAULT_INTERVAL_MS),
    });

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
        .manage(state.clone())
        .manage(Arc::new(storage::StorageState::default()))
        .manage(storage::InventoryState::default())
        .manage(health::HealthState::default())
        .setup(move |app| {
            language::init(app.handle());
            app.manage(ai::AiState::load(app.handle()));
            app.manage(activity::ActivityState::load(app.handle()));
            app.manage(history::HistoryState::load(app.handle()));
            app.manage(weekly::WeeklyState::load(app.handle()));
            app.manage(optimizer::OptimizerState::load(app.handle()));
            app.manage(software::SoftwareState::load(app.handle()));
            app.manage(identity::IdentityState::load(app.handle()));
            software::start_watcher(app.handle());
            health::start_watcher(app.handle());
            background::start_watcher(app.handle());
            shell::start_watcher(app.handle());
            identity::start_watcher(app.handle());
            weekly::start_scheduler(app.handle());
            build_tray(app.handle())?;
            if std::env::args().any(|a| a == MINIMIZED_ARG) {
                // Started with Windows: stay quietly in the tray.
                if let Some(w) = app.get_webview_window(MAIN_WINDOW) {
                    let _ = w.hide();
                }
            }
            spawn_sampler(app.handle().clone(), state.clone());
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
            language::language_get,
            language::language_set,
            latest_report,
            process_details,
            identity::app_identity,
            identity::app_identity_package,
            identity::app_identity_online,
            identity::exe_identities,
            identity::identity_settings,
            identity::identity_set_settings,
            identity::identity_flags,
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
            storage::disk_volumes,
            storage::disk_scan_start,
            storage::disk_scan_cancel,
            storage::disk_children,
            storage::disk_ancestors,
            storage::disk_largest_files,
            storage::reveal_path,
            storage::cleanup_targets,
            storage::cleanup_estimate,
            storage::cleanup_run,
            storage::system_inventory,
            health::health_check,
            weekly::weekly_list,
            optimizer::optimizer_state,
            optimizer::optimizer_run,
            optimizer::optimizer_set_settings,
            optimizer::optimizer_wsl_shutdown,
            weekly::weekly_get,
            weekly::weekly_generate,
            weekly::weekly_settings,
            weekly::weekly_set_settings,
            storage::end_processes,
            activity::activity_list,
            history::history_timeline,
            history::history_moment,
            activity::activity_mark_read,
            activity::activity_clear,
            activity::activity_settings,
            activity::activity_set_settings,
            activity::activity_add,
            activity::activity_test,
            services::services_list,
            services::service_control,
            services::service_set_start,
            services::relaunch_as_admin,
            services::service_removal_info,
            services::service_delete,
            services::service_uninstall,
            services::service_backups,
            services::service_restore,
            services::service_forget_backup,
            software::software_state,
            software::software_scan,
            software::software_details,
            software::software_versions,
            software::software_upgrade,
            software::software_download,
            software::software_install_interactive,
            software::software_installers,
            software::software_run_installer,
            software::software_set_policy,
            software::software_set_sources,
            software::software_set_background,
            software::software_check_now,
            software::software_set_download_dir,
            software::software_download_stats,
            software::software_clean_downloads,
            software::software_open_downloads,
            software::software_open_url,
            software::software_icons,
            autostart_enabled,
            set_autostart
        ])
        .build(tauri::generate_context!())
        .expect("error while building Vigil")
        .run(|_, event| {
            // A real-time ETW session outlives its process: end the network trace.
            if let tauri::RunEvent::Exit = event {
                vigil_core::network::shutdown();
            }
        });
}

fn spawn_sampler(app: AppHandle, state: Arc<AppState>) {
    thread::Builder::new()
        .name("vigil-sampler".into())
        .spawn(move || {
            let mut monitor = match Monitor::new() {
                Ok(monitor) => monitor,
                Err(err) => {
                    eprintln!("Vigil cannot read system information on this platform: {err}");
                    return;
                }
            };
            let mut perf = perf::PerfLog::from_env(&app);
            let mut last_tooltip = String::new();
            let mut looking = true;
            loop {
                // Hidden in the tray (most of Vigil's life), measuring every
                // 3 s is plenty for the history, insights and notifications,
                // and halves Vigil's own cost; on screen, the chosen pace.
                let interval = state.interval_ms.load(Ordering::Relaxed);
                thread::sleep(Duration::from_millis(if looking {
                    interval
                } else {
                    interval.max(HIDDEN_INTERVAL_MS)
                }));
                let started = std::time::Instant::now();
                let report = monitor.tick();
                let measured = started.elapsed();
                activity::observe(&app, &report);
                background::observe(&app, &report);
                history::observe(&app, &report);

                if let Some(tray) = app.tray_by_id(TRAY_ID) {
                    let unread = app.state::<activity::ActivityState>().unread();
                    let updates = app
                        .state::<software::SoftwareState>()
                        .update_count
                        .load(Ordering::Relaxed);
                    // The tray lives on the UI thread: only wake it when the
                    // text actually changes.
                    let tooltip = tray_tooltip(&report, unread, updates);
                    if tooltip != last_tooltip {
                        let _ = tray.set_tooltip(Some(tooltip.as_str()));
                        last_tooltip = tooltip;
                    }
                }

                // Serializing hundreds of processes is not free: only push to
                // the UI when someone is looking at it (not hidden in the
                // tray, not minimized).
                looking = app
                    .get_webview_window(MAIN_WINDOW)
                    .map(|w| w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false))
                    .unwrap_or(false);
                if looking {
                    let _ = app.emit("report", &report);
                }
                optimizer::observe(&app, &report, looking);
                if let Some(log) = perf.as_mut() {
                    log.tick(&monitor, &report, measured, started.elapsed(), looking);
                }

                if let Ok(mut latest) = state.latest.lock() {
                    *latest = Some(report);
                }
            }
        })
        .expect("failed to start the sampler thread");
}

fn tray_tooltip(report: &Report, unread: usize, updates: u32) -> String {
    let headline = &report.health.headline;
    let cpu = report.snapshot.cpu.usage;
    let memory = report.snapshot.memory.used_percent();
    let mut text = vigil_core::tr!(
        format!("Vigil — {headline}\nProcessor {cpu:.0}% · Memory {memory:.0}%"),
        format!("Vigil — {headline}\nProcesseur {cpu:.0}\u{202f}% · Mémoire {memory:.0}\u{202f}%")
    );
    if updates > 0 {
        text.push_str(&vigil_core::tr!(
            format!(
                "\n{updates} software update{} available",
                if updates == 1 { "" } else { "s" }
            ),
            if updates == 1 {
                "\n1 mise à jour de logiciel disponible".to_string()
            } else {
                format!("\n{updates} mises à jour de logiciels disponibles")
            }
        ));
    }
    if unread > 0 {
        text.push_str(&vigil_core::tr!(
            format!(
                "\n{unread} new event{} — open Vigil to see",
                if unread == 1 { "" } else { "s" }
            ),
            if unread == 1 {
                "\n1 nouvel événement — ouvrez Vigil pour le voir".to_string()
            } else {
                format!("\n{unread} nouveaux événements — ouvrez Vigil pour les voir")
            }
        ));
    }
    text
}

/// The tray menu, in the current language (rebuilt when it changes).
pub(crate) fn tray_menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let open = MenuItem::with_id(
        app,
        "open",
        vigil_core::tr!("Open Vigil", "Ouvrir Vigil"),
        true,
        None::<&str>,
    )?;
    let separator = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(
        app,
        "quit",
        vigil_core::tr!("Quit Vigil", "Quitter Vigil"),
        true,
        None::<&str>,
    )?;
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
