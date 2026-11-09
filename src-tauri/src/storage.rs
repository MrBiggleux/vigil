//! Commands for the Storage view: drive list, folder-size scan, clean-up.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, State};
use vigil_core::cleanup::{self, CleanupEstimate, CleanupResult, CleanupTarget};
use vigil_core::disk::{self, DirView, DiskTree, FileEntry, ScanProgress, VolumeInfo};
use vigil_core::journal::EventLevel;

#[derive(Default)]
pub struct StorageState {
    tree: Mutex<Option<Arc<DiskTree>>>,
    scanning: Mutex<Option<Arc<ScanProgress>>>,
}

impl StorageState {
    fn tree(&self) -> Result<Arc<DiskTree>, String> {
        self.tree
            .lock()
            .ok()
            .and_then(|t| t.clone())
            .ok_or_else(|| {
                vigil_core::tr!(
                    "No scan available yet.",
                    "Aucune analyse disponible pour l'instant."
                )
                .to_owned()
            })
    }
}

#[tauri::command]
pub fn disk_volumes() -> Vec<VolumeInfo> {
    disk::volumes()
}

/// Starts a scan in the background. Progress arrives as `disk-scan-progress`
/// events, the end as a `disk-scan-done` event carrying the summary.
#[tauri::command]
pub fn disk_scan_start(
    path: String,
    app: AppHandle,
    state: State<'_, Arc<StorageState>>,
) -> Result<(), String> {
    let root = PathBuf::from(&path);
    if !root.is_dir() {
        return Err(vigil_core::tr!(
            format!("“{path}” is not a folder."),
            format!("«\u{a0}{path}\u{a0}» n'est pas un dossier.")
        ));
    }
    let progress = {
        let mut scanning = state.scanning.lock().map_err(|e| e.to_string())?;
        if scanning.is_some() {
            return Err(vigil_core::tr!(
                "A scan is already running.",
                "Une analyse est déjà en cours."
            )
            .into());
        }
        let progress = Arc::new(ScanProgress::default());
        *scanning = Some(progress.clone());
        progress
    };

    let state = state.inner().clone();
    thread::Builder::new()
        .name("vigil-disk-scan".into())
        .spawn(move || {
            // Ticker: reports progress a few times per second while scanning.
            let ticker = {
                let app = app.clone();
                let progress = progress.clone();
                let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
                let flag = done.clone();
                let handle = thread::spawn(move || {
                    while !flag.load(std::sync::atomic::Ordering::Relaxed) {
                        let _ = app.emit("disk-scan-progress", progress.snapshot());
                        thread::sleep(Duration::from_millis(250));
                    }
                });
                (done, handle)
            };

            let tree = Arc::new(disk::scan(&root, &progress));
            ticker.0.store(true, std::sync::atomic::Ordering::Relaxed);
            let _ = ticker.1.join();

            let summary = tree.summary.clone();
            if let Ok(mut t) = state.tree.lock() {
                *t = Some(tree);
            }
            if let Ok(mut s) = state.scanning.lock() {
                *s = None;
            }
            let _ = app.emit("disk-scan-done", summary);
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn disk_scan_cancel(state: State<'_, Arc<StorageState>>) {
    if let Some(p) = state.scanning.lock().ok().and_then(|s| s.clone()) {
        p.cancel();
    }
}

#[tauri::command]
pub fn disk_children(id: u32, state: State<'_, Arc<StorageState>>) -> Result<Vec<DirView>, String> {
    Ok(state.tree()?.children(id))
}

#[tauri::command]
pub fn disk_ancestors(
    id: u32,
    state: State<'_, Arc<StorageState>>,
) -> Result<Vec<DirView>, String> {
    Ok(state.tree()?.ancestors(id))
}

#[tauri::command]
pub fn disk_largest_files(state: State<'_, Arc<StorageState>>) -> Result<Vec<FileEntry>, String> {
    Ok(state.tree()?.largest_files().to_vec())
}

/// Shows a file or folder in the system file manager.
#[tauri::command]
pub fn reveal_path(path: String) -> Result<(), String> {
    let path = PathBuf::from(path);
    if !path.exists() {
        return Err(
            vigil_core::tr!("This item no longer exists.", "Cet élément n'existe plus.").into(),
        );
    }
    #[cfg(windows)]
    let result = {
        let mut arg = std::ffi::OsString::from("/select,");
        arg.push(&path);
        std::process::Command::new("explorer").arg(arg).spawn()
    };
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("open")
        .arg("-R")
        .arg(&path)
        .spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let result = std::process::Command::new("xdg-open")
        .arg(if path.is_dir() {
            path.as_path()
        } else {
            path.parent().unwrap_or(&path)
        })
        .spawn();
    result.map(|_| ()).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn cleanup_targets() -> Vec<CleanupTarget> {
    cleanup::targets()
}

fn find_target(id: &str) -> Result<CleanupTarget, String> {
    cleanup::targets()
        .into_iter()
        .find(|t| t.id == id)
        .ok_or_else(|| {
            vigil_core::tr!(
                format!("Unknown clean-up target “{id}”."),
                format!("Cible de nettoyage inconnue\u{202f}: «\u{a0}{id}\u{a0}».")
            )
        })
}

#[tauri::command]
pub async fn cleanup_estimate(id: String) -> Result<CleanupEstimate, String> {
    let target = find_target(&id)?;
    tauri::async_runtime::spawn_blocking(move || cleanup::estimate(&target))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn cleanup_run(
    ids: Vec<String>,
    on_progress: Channel<CleanupResult>,
    app: AppHandle,
) -> Result<Vec<CleanupResult>, String> {
    let targets: Vec<CleanupTarget> = ids
        .iter()
        .map(|id| find_target(id))
        .collect::<Result<_, _>>()?;
    tauri::async_runtime::spawn_blocking(move || {
        targets
            .iter()
            .map(|t| cleanup::clean(t, |r| drop(on_progress.send(r.clone()))))
            .collect::<Vec<_>>()
    })
    .await
    .map_err(|e| e.to_string())
    .inspect(|results| {
        let freed: u64 = results.iter().map(|r| r.freed_bytes).sum();
        let files: u64 = results.iter().map(|r| r.deleted_files).sum();
        let skipped: u64 = results.iter().map(|r| r.in_use + r.denied + r.failed).sum();
        let mut body = vigil_core::tr!(
            format!("{files} files deleted."),
            format!("{files} fichiers supprimés.")
        );
        if skipped > 0 {
            body.push_str(&vigil_core::tr!(
                format!(" {skipped} were in use or protected and were left alone."),
                format!(" {skipped} étaient utilisés ou protégés et ont été laissés en place.")
            ));
        }
        let freed = vigil_core::format::bytes(freed);
        crate::activity::record_action(
            &app,
            EventLevel::Success,
            vigil_core::tr!(
                format!("Cleaned up {freed}"),
                format!("{freed} libérés par le nettoyage")
            ),
            body,
        );
    })
}

/// Hardware & software inventory. Cached: collecting takes a few seconds.
#[derive(Default)]
pub struct InventoryState(Mutex<Option<Arc<vigil_core::inventory::Inventory>>>);

#[tauri::command]
pub async fn system_inventory(
    refresh: bool,
    state: State<'_, InventoryState>,
) -> Result<Arc<vigil_core::inventory::Inventory>, String> {
    if !refresh {
        if let Some(cached) = state.0.lock().ok().and_then(|c| c.clone()) {
            return Ok(cached);
        }
    }
    let inventory = tauri::async_runtime::spawn_blocking(vigil_core::inventory::collect)
        .await
        .map(Arc::new)
        .map_err(|e| e.to_string())?;
    if let Ok(mut cached) = state.0.lock() {
        *cached = Some(inventory.clone());
    }
    Ok(inventory)
}

/// Ends processes (and optionally everything they started).
#[tauri::command]
pub async fn end_processes(
    pids: Vec<u32>,
    tree: bool,
    app: AppHandle,
) -> Result<vigil_core::control::EndReport, String> {
    let report = tauri::async_runtime::spawn_blocking(move || {
        vigil_core::control::end_processes(&pids, tree)
    })
    .await
    .map_err(|e| e.to_string())?;
    if !report.ended.is_empty() || !report.failed.is_empty() {
        let main = report
            .ended
            .first()
            .or(report.failed.first())
            .cloned()
            .unwrap_or_default();
        let level = if report.failed.is_empty() {
            EventLevel::Success
        } else {
            EventLevel::Warning
        };
        let ended = report.ended.len();
        let failed = report.failed.len();
        let mut body = vigil_core::tr!(
            format!("{ended} process(es) ended"),
            format!("{ended} processus arrêté(s)")
        );
        if failed > 0 {
            body.push_str(&vigil_core::tr!(
                format!(", {failed} could not be ended (administrator rights needed)"),
                format!(
                    ", {failed} n'ont pas pu être arrêtés (droits d'administrateur nécessaires)"
                )
            ));
        }
        crate::activity::record_action(
            &app,
            level,
            vigil_core::tr!(format!("Ended {main}"), format!("{main} arrêté")),
            body + ".",
        );
    }
    Ok(report)
}
