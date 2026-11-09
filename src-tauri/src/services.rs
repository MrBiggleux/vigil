//! Commands for the Services view.

use std::sync::Arc;

use serde::Serialize;
use tauri::{AppHandle, State};
use vigil_core::journal::EventLevel;
use vigil_core::services::{self, ServiceAction, ServiceInfo, StartType};

use crate::AppState;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceRow {
    #[serde(flatten)]
    info: ServiceInfo,
    /// Private memory of the hosting process (0 when unknown).
    memory: u64,
    cpu: f32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServicesView {
    services: Vec<ServiceRow>,
    elevated: bool,
}

#[tauri::command]
pub async fn services_list(state: State<'_, Arc<AppState>>) -> Result<ServicesView, String> {
    let list = tauri::async_runtime::spawn_blocking(services::list)
        .await
        .map_err(|e| e.to_string())??;
    // Resource figures come from Vigil's latest measurement.
    let by_pid: std::collections::HashMap<u32, (u64, f32)> = state
        .latest
        .lock()
        .ok()
        .and_then(|r| {
            r.as_ref().map(|r| {
                r.snapshot
                    .apps
                    .iter()
                    .flat_map(|a| &a.processes)
                    .map(|p| (p.pid, (p.memory, p.cpu)))
                    .collect()
            })
        })
        .unwrap_or_default();
    let services = list
        .into_iter()
        .map(|info| {
            let (memory, cpu) = by_pid.get(&info.pid).copied().unwrap_or_default();
            ServiceRow { info, memory, cpu }
        })
        .collect();
    Ok(ServicesView {
        services,
        elevated: services::is_elevated(),
    })
}

#[tauri::command]
pub async fn service_control(
    name: String,
    display: String,
    action: ServiceAction,
    app: AppHandle,
) -> Result<String, String> {
    let n = name.clone();
    let result = tauri::async_runtime::spawn_blocking(move || services::control(&n, action))
        .await
        .map_err(|e| e.to_string())?;
    let title = vigil_core::tr!(
        {
            let verb = match action {
                ServiceAction::Start => "Started",
                ServiceAction::Stop => "Stopped",
                ServiceAction::Restart => "Restarted",
                ServiceAction::Pause => "Paused",
                ServiceAction::Resume => "Resumed",
            };
            format!("{verb} service “{display}”")
        },
        {
            let verb = match action {
                ServiceAction::Start => "démarré",
                ServiceAction::Stop => "arrêté",
                ServiceAction::Restart => "redémarré",
                ServiceAction::Pause => "mis en pause",
                ServiceAction::Resume => "repris",
            };
            format!("Service «\u{a0}{display}\u{a0}» {verb}")
        }
    );
    match &result {
        Ok(msg) => crate::activity::record_action(&app, EventLevel::Success, title, msg.clone()),
        Err(e) => crate::activity::record_action(
            &app,
            EventLevel::Warning,
            vigil_core::tr!(
                format!("Couldn't change service “{display}”"),
                format!("Impossible de modifier le service «\u{a0}{display}\u{a0}»")
            ),
            e.clone(),
        ),
    }
    result
}

#[tauri::command]
pub async fn service_set_start(
    name: String,
    display: String,
    start: StartType,
    app: AppHandle,
) -> Result<String, String> {
    let n = name.clone();
    let result = tauri::async_runtime::spawn_blocking(move || services::set_start_type(&n, start))
        .await
        .map_err(|e| e.to_string())?;
    let level = if result.is_ok() {
        EventLevel::Success
    } else {
        EventLevel::Warning
    };
    let body = result.clone().unwrap_or_else(|e| e);
    crate::activity::record_action(
        &app,
        level,
        vigil_core::tr!(
            format!("Service “{display}”: {}", services::start_label(start)),
            format!(
                "Service «\u{a0}{display}\u{a0}»\u{202f}: {}",
                services::start_label(start)
            )
        ),
        body,
    );
    result
}

/// Restarts Vigil with administrator rights (Windows asks for consent).
#[tauri::command]
pub fn relaunch_as_admin(app: AppHandle) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let wide = |s: &std::ffi::OsStr| {
            s.encode_wide()
                .chain(std::iter::once(0))
                .collect::<Vec<u16>>()
        };
        let verb = wide("runas".as_ref());
        let file = wide(exe.as_os_str());
        let params = wide(crate::ELEVATED_ARG.as_ref());
        // SAFETY: NUL-terminated wide strings that outlive the call.
        let result = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                file.as_ptr(),
                params.as_ptr(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            )
        };
        if result as isize <= 32 {
            return Err(vigil_core::tr!(
                "Administrator rights were not granted.",
                "Les droits d'administrateur n'ont pas été accordés."
            )
            .into());
        }
        app.exit(0);
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = app;
        Err(vigil_core::tr!(
            "Only available on Windows.",
            "Disponible uniquement sous Windows."
        )
        .into())
    }
}
