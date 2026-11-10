//! Commands for the Services view.

use std::path::PathBuf;
use std::sync::Arc;

use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use vigil_core::journal::EventLevel;
use vigil_core::service_removal::{self, Assessment, Backup, Deleted};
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
        Ok(msg) => crate::activity::record_service_action(
            &app,
            EventLevel::Success,
            &name,
            title,
            msg.clone(),
        ),
        Err(e) => crate::activity::record_service_action(
            &app,
            EventLevel::Warning,
            &name,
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
    crate::activity::record_service_action(
        &app,
        level,
        &name,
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

// ---------- removal (uninstall the program, or delete the service) ----------

fn backup_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map(|d| d.join("deleted-services"))
        .map_err(|e| e.to_string())
}

/// What Vigil may do to remove this service, and why (every rule is in vigil-core).
#[tauri::command]
pub async fn service_removal_info(name: String) -> Result<Assessment, String> {
    tauri::async_runtime::spawn_blocking(move || service_removal::assess_service(&name))
        .await
        .map_err(|e| e.to_string())?
}

/// Deletes a service (`sc delete`) after backing up its registry key.
#[tauri::command]
pub async fn service_delete(
    name: String,
    display: String,
    typed: String,
    app: AppHandle,
) -> Result<Deleted, String> {
    let dir = backup_dir(&app)?;
    let n = name.clone();
    let result =
        tauri::async_runtime::spawn_blocking(move || service_removal::delete(&n, &typed, &dir))
            .await
            .map_err(|e| e.to_string())?;
    match &result {
        Ok(d) => crate::activity::record_service_action(
            &app,
            EventLevel::Success,
            &name,
            vigil_core::tr!(
                format!("Deleted service “{display}”"),
                format!("Service «\u{a0}{display}\u{a0}» supprimé")
            ),
            vigil_core::tr!(
                format!(
                    "{} Its configuration was saved to {} so it can be restored from the Services view.",
                    d.message, d.backup
                ),
                format!(
                    "{} Sa configuration a été sauvegardée dans {}\u{a0}: elle peut être restaurée depuis la vue Services.",
                    d.message, d.backup
                )
            ),
        ),
        Err(e) => crate::activity::record_service_action(
            &app,
            EventLevel::Warning,
            &name,
            vigil_core::tr!(
                format!("Couldn't delete service “{display}”"),
                format!("Impossible de supprimer le service «\u{a0}{display}\u{a0}»")
            ),
            e.clone(),
        ),
    }
    result
}

/// Opens the uninstaller of the program that owns the service (interactive).
#[tauri::command]
pub async fn service_uninstall(
    name: String,
    display: String,
    app: AppHandle,
) -> Result<String, String> {
    let n = name.clone();
    let (program, args, owner) =
        tauri::async_runtime::spawn_blocking(move || service_removal::uninstall_command(&n))
            .await
            .map_err(|e| e.to_string())??;
    open_program(&program, &args)?;
    let message = vigil_core::tr!(
        format!("The uninstaller of {owner} is open: follow its steps. It removes the service with the program's files."),
        format!("Le programme de désinstallation de {owner} est ouvert\u{a0}: suivez ses étapes. Il retire le service avec les fichiers du programme.")
    );
    crate::activity::record_service_action(
        &app,
        EventLevel::Info,
        &name,
        vigil_core::tr!(
            format!("Opened the uninstaller of {owner} (service “{display}”)"),
            format!("Désinstallation de {owner} lancée (service «\u{a0}{display}\u{a0}»)")
        ),
        message.clone(),
    );
    Ok(message)
}

/// Opens a program the way Explorer would: Windows asks for administrator
/// consent if the program needs it (an uninstaller usually does).
fn open_program(program: &str, args: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let wide = |s: &str| {
            s.encode_utf16()
                .chain(std::iter::once(0))
                .collect::<Vec<u16>>()
        };
        let verb = wide("open");
        let file = wide(program);
        let params = wide(args);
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
                "The uninstaller couldn't be opened (cancelled, or missing).",
                "Le programme de désinstallation n'a pas pu être ouvert (annulé, ou introuvable)."
            )
            .into());
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (program, args);
        Err(vigil_core::tr!(
            "Only available on Windows.",
            "Disponible uniquement sous Windows."
        )
        .into())
    }
}

/// Services Vigil deleted, with their backups.
#[tauri::command]
pub fn service_backups(app: AppHandle) -> Result<Vec<Backup>, String> {
    Ok(service_removal::backups(&backup_dir(&app)?))
}

/// Imports a deleted service's registry backup (Windows sees it after a restart).
#[tauri::command]
pub async fn service_restore(id: String, app: AppHandle) -> Result<String, String> {
    let dir = backup_dir(&app)?;
    let i = id.clone();
    let result = tauri::async_runtime::spawn_blocking(move || service_removal::restore(&i, &dir))
        .await
        .map_err(|e| e.to_string())?;
    match result {
        Ok(b) => {
            let message: String = vigil_core::tr!(
                "Restored. Restart the PC so Windows loads the service again.",
                "Restauré. Redémarrez le PC pour que Windows recharge le service."
            )
            .into();
            crate::activity::record_service_action(
                &app,
                EventLevel::Success,
                &b.name,
                vigil_core::tr!(
                    format!("Restored service “{}”", b.display_name),
                    format!("Service «\u{a0}{}\u{a0}» restauré", b.display_name)
                ),
                message.clone(),
            );
            Ok(message)
        }
        Err(e) => Err(e),
    }
}

/// Removes a backup (no admin needed: it only deletes Vigil's own files).
#[tauri::command]
pub fn service_forget_backup(id: String, app: AppHandle) -> Result<(), String> {
    service_removal::forget(&id, &backup_dir(&app)?)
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
