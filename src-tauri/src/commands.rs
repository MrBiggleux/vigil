//! Tauri commands: thin wrappers over vigil-app (generated from its signatures,
//! then kept by hand). Each one fetches the services context and forwards.
#![allow(clippy::too_many_arguments)]

pub mod language {
    #![allow(unused_imports)]
    use serde::Serialize;
    use std::path::PathBuf;
    use tauri::Manager;
    use vigil_app::language::*;
    use vigil_core::i18n::{self, Lang, Preference};

    #[tauri::command]
    pub fn language_get(handle: tauri::AppHandle) -> LanguageView {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        vigil_app::language::language_get(vigil)
    }

    #[tauri::command]
    pub fn language_set(preference: Preference, handle: tauri::AppHandle) -> LanguageView {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        vigil_app::language::language_set(preference, vigil)
    }
}

pub mod identity {
    #![allow(unused_imports)]
    use reqwest::{Client, Url};
    use serde::{Deserialize, Serialize};
    use std::collections::{BTreeMap, HashMap, VecDeque};
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
    use tauri::Manager;
    use vigil_app::identity::*;
    use vigil_app::AppState;
    use vigil_core::catalog;
    use vigil_core::i18n::{self, Lang};
    use vigil_core::identity::{self as id, Caution, ExeFacts, OnlineDescription, SignState};
    use vigil_core::model::AppGroup;
    use vigil_core::software;
    use vigil_core::tr;

    #[tauri::command]
    pub async fn app_identity(
        key: String,
        handle: tauri::AppHandle,
    ) -> Result<Option<AppIdentity>, String> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        vigil_app::identity::app_identity(key, vigil).await
    }

    #[tauri::command]
    pub async fn app_identity_package(
        key: String,
        handle: tauri::AppHandle,
    ) -> Result<Option<AppIdentity>, String> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        vigil_app::identity::app_identity_package(key, vigil).await
    }

    #[tauri::command]
    pub async fn app_identity_online(
        key: String,
        force: bool,
        handle: tauri::AppHandle,
    ) -> Result<Option<AppIdentity>, String> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        vigil_app::identity::app_identity_online(key, force, vigil).await
    }

    #[tauri::command]
    pub async fn exe_identities(
        pids: Vec<u32>,
        handle: tauri::AppHandle,
    ) -> Result<Vec<ExeIdentity>, String> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        vigil_app::identity::exe_identities(pids, vigil).await
    }

    #[tauri::command]
    pub fn identity_settings(handle: tauri::AppHandle) -> IdentitySettings {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        let state = vigil.state::<IdentityState>();
        vigil_app::identity::identity_settings(state)
    }

    #[tauri::command]
    pub fn identity_set_settings(
        settings: IdentitySettings,
        handle: tauri::AppHandle,
    ) -> IdentitySettings {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        vigil_app::identity::identity_set_settings(settings, vigil)
    }

    #[tauri::command]
    pub fn identity_flags(handle: tauri::AppHandle) -> Vec<IdentityFlag> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        let state = vigil.state::<IdentityState>();
        vigil_app::identity::identity_flags(state)
    }
}

pub mod storage {
    #![allow(unused_imports)]
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::Duration;
    use tauri::Manager;
    use vigil_app::storage::*;
    use vigil_core::cleanup::{self, CleanupEstimate, CleanupResult, CleanupTarget};
    use vigil_core::disk::{self, DirView, DiskTree, FileEntry, ScanProgress, VolumeInfo};
    use vigil_core::journal::EventLevel;

    #[tauri::command]
    pub fn disk_volumes() -> Vec<VolumeInfo> {
        vigil_app::storage::disk_volumes()
    }

    #[tauri::command]
    pub fn disk_scan_start(path: String, handle: tauri::AppHandle) -> Result<(), String> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        let state = vigil.state::<Arc<StorageState>>();
        vigil_app::storage::disk_scan_start(path, vigil, state)
    }

    #[tauri::command]
    pub fn disk_scan_cancel(handle: tauri::AppHandle) {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        let state = vigil.state::<Arc<StorageState>>();
        vigil_app::storage::disk_scan_cancel(state)
    }

    #[tauri::command]
    pub fn disk_children(id: u32, handle: tauri::AppHandle) -> Result<Vec<DirView>, String> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        let state = vigil.state::<Arc<StorageState>>();
        vigil_app::storage::disk_children(id, state)
    }

    #[tauri::command]
    pub fn disk_ancestors(id: u32, handle: tauri::AppHandle) -> Result<Vec<DirView>, String> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        let state = vigil.state::<Arc<StorageState>>();
        vigil_app::storage::disk_ancestors(id, state)
    }

    #[tauri::command]
    pub fn disk_largest_files(handle: tauri::AppHandle) -> Result<Vec<FileEntry>, String> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        let state = vigil.state::<Arc<StorageState>>();
        vigil_app::storage::disk_largest_files(state)
    }

    #[tauri::command]
    pub fn reveal_path(path: String) -> Result<(), String> {
        vigil_app::storage::reveal_path(path)
    }

    #[tauri::command]
    pub fn cleanup_targets() -> Vec<CleanupTarget> {
        vigil_app::storage::cleanup_targets()
    }

    #[tauri::command]
    pub async fn cleanup_estimate(id: String) -> Result<CleanupEstimate, String> {
        vigil_app::storage::cleanup_estimate(id).await
    }

    #[tauri::command]
    pub async fn cleanup_run(
        ids: Vec<String>,
        on_progress: tauri::ipc::Channel<CleanupResult>,
        handle: tauri::AppHandle,
    ) -> Result<Vec<CleanupResult>, String> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        vigil_app::storage::cleanup_run(
            ids,
            vigil_app::Channel::new(move |v| {
                let _ = on_progress.send(v);
            }),
            vigil,
        )
        .await
    }

    #[tauri::command]
    pub async fn system_inventory(
        refresh: bool,
        handle: tauri::AppHandle,
    ) -> Result<Arc<vigil_core::inventory::Inventory>, String> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        let state = vigil.state::<InventoryState>();
        vigil_app::storage::system_inventory(refresh, state).await
    }

    #[tauri::command]
    pub async fn end_processes(
        pids: Vec<u32>,
        tree: bool,
        handle: tauri::AppHandle,
    ) -> Result<vigil_core::control::EndReport, String> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        vigil_app::storage::end_processes(pids, tree, vigil).await
    }
}

pub mod health {
    #![allow(unused_imports)]
    use serde::{Deserialize, Serialize};
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};
    use tauri::Manager;
    use vigil_app::health::*;
    use vigil_core::health::{self, Facts, HealthReport, SpaceSample, Status};
    use vigil_core::journal::{Event, EventKind, EventLevel};
    use vigil_core::tr;

    #[tauri::command]
    pub async fn health_check(
        refresh: bool,
        handle: tauri::AppHandle,
    ) -> Result<HealthReport, String> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        let state = vigil.state::<HealthState>();
        vigil_app::health::health_check(refresh, vigil, state).await
    }
}

pub mod weekly {
    #![allow(unused_imports)]
    use chrono::{Datelike, Local, NaiveTime, TimeZone};
    use serde::{Deserialize, Serialize};
    use std::path::PathBuf;
    use std::sync::Mutex;
    use std::thread;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};
    use tauri::Manager;
    use vigil_app::weekly::*;
    use vigil_core::history;
    use vigil_core::journal::{Event, EventKind, EventLevel};
    use vigil_core::tr;
    use vigil_core::weekly::{
        self, DriveWeek, Input, PendingUpdate, WeeklyReport, DAY_MS, WEEK_MS,
    };

    #[tauri::command]
    pub fn weekly_list(handle: tauri::AppHandle) -> Vec<ReportEntry> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        let state = vigil.state::<WeeklyState>();
        vigil_app::weekly::weekly_list(state)
    }

    #[tauri::command]
    pub fn weekly_get(
        id: Option<String>,
        manual: Option<bool>,
        handle: tauri::AppHandle,
    ) -> Option<WeeklyReport> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        let state = vigil.state::<WeeklyState>();
        vigil_app::weekly::weekly_get(id, manual, state)
    }

    #[tauri::command]
    pub async fn weekly_generate(handle: tauri::AppHandle) -> Result<WeeklyReport, String> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        vigil_app::weekly::weekly_generate(vigil).await
    }

    #[tauri::command]
    pub fn weekly_settings(handle: tauri::AppHandle) -> WeeklySettings {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        let state = vigil.state::<WeeklyState>();
        vigil_app::weekly::weekly_settings(state)
    }

    #[tauri::command]
    pub fn weekly_set_settings(settings: WeeklySettings, handle: tauri::AppHandle) {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        let state = vigil.state::<WeeklyState>();
        vigil_app::weekly::weekly_set_settings(settings, vigil, state)
    }
}

pub mod optimizer {
    #![allow(unused_imports)]
    use serde::Serialize;
    use std::collections::{HashMap, HashSet, VecDeque};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
    use tauri::Manager;
    use vigil_app::optimizer::*;
    use vigil_core::journal::{self, EventLevel};
    use vigil_core::model::Report;
    use vigil_core::optimizer::{
        self as opt, IdleTracker, Lever, LiveSettings, LiveTrigger, Run, Trigger,
    };
    use vigil_core::tr;

    #[tauri::command]
    pub fn optimizer_state(handle: tauri::AppHandle) -> OptimizerView {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        let state = vigil.state::<OptimizerState>();
        vigil_app::optimizer::optimizer_state(vigil, state)
    }

    #[tauri::command]
    pub async fn optimizer_run(purge: bool, handle: tauri::AppHandle) -> Result<Run, String> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        vigil_app::optimizer::optimizer_run(purge, vigil).await
    }

    #[tauri::command]
    pub fn optimizer_set_settings(
        settings: LiveSettings,
        handle: tauri::AppHandle,
    ) -> LiveSettings {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        let state = vigil.state::<OptimizerState>();
        vigil_app::optimizer::optimizer_set_settings(settings, vigil, state)
    }

    #[tauri::command]
    pub async fn optimizer_wsl_shutdown(handle: tauri::AppHandle) -> Result<(), String> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        vigil_app::optimizer::optimizer_wsl_shutdown(vigil).await
    }
}

pub mod activity {
    #![allow(unused_imports)]
    use serde::{Deserialize, Serialize};
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::sync::Mutex;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
    use tauri::Manager;
    use vigil_app::activity::*;
    use vigil_core::journal::{self, Detector, Event, EventKind, EventLevel, Journal};
    use vigil_core::Report;

    #[tauri::command]
    pub fn activity_list(handle: tauri::AppHandle) -> ActivityView {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        let state = vigil.state::<ActivityState>();
        vigil_app::activity::activity_list(state)
    }

    #[tauri::command]
    pub fn activity_mark_read(handle: tauri::AppHandle) {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        let state = vigil.state::<ActivityState>();
        vigil_app::activity::activity_mark_read(state)
    }

    #[tauri::command]
    pub fn activity_clear(handle: tauri::AppHandle) {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        let state = vigil.state::<ActivityState>();
        vigil_app::activity::activity_clear(state)
    }

    #[tauri::command]
    pub fn activity_settings(handle: tauri::AppHandle) -> NotifySettings {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        let state = vigil.state::<ActivityState>();
        vigil_app::activity::activity_settings(state)
    }

    #[tauri::command]
    pub fn activity_set_settings(settings: NotifySettings, handle: tauri::AppHandle) {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        let state = vigil.state::<ActivityState>();
        vigil_app::activity::activity_set_settings(settings, state)
    }

    #[tauri::command]
    pub fn activity_add(
        kind: EventKind,
        level: EventLevel,
        title: String,
        body: String,
        handle: tauri::AppHandle,
    ) {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        vigil_app::activity::activity_add(kind, level, title, body, vigil)
    }

    #[tauri::command]
    pub fn activity_test(handle: tauri::AppHandle) -> Result<(), String> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        vigil_app::activity::activity_test(vigil)
    }
}

pub mod history {
    #![allow(unused_imports)]
    use std::path::PathBuf;
    use std::sync::Mutex;
    use tauri::Manager;
    use vigil_app::history::*;
    use vigil_core::history::{self, Moment, Recorder, Timeline};
    use vigil_core::Report;

    #[tauri::command]
    pub async fn history_timeline(
        from: u64,
        to: u64,
        handle: tauri::AppHandle,
    ) -> Result<Timeline, String> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        let state = vigil.state::<HistoryState>();
        vigil_app::history::history_timeline(from, to, state).await
    }

    #[tauri::command]
    pub async fn history_moment(
        t: u64,
        handle: tauri::AppHandle,
    ) -> Result<Option<Moment>, String> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        let state = vigil.state::<HistoryState>();
        vigil_app::history::history_moment(t, state).await
    }
}

pub mod services {
    #![allow(unused_imports)]
    use serde::Serialize;
    use std::path::PathBuf;
    use std::sync::Arc;
    use tauri::Manager;
    use vigil_app::services::*;
    use vigil_app::AppState;
    use vigil_core::journal::EventLevel;
    use vigil_core::service_removal::{self, Assessment, Backup, Deleted};
    use vigil_core::services::{self, ServiceAction, ServiceInfo, StartType};

    #[tauri::command]
    pub async fn services_list(handle: tauri::AppHandle) -> Result<ServicesView, String> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        let state = vigil.state::<Arc<AppState>>();
        vigil_app::services::services_list(state).await
    }

    #[tauri::command]
    pub async fn service_control(
        name: String,
        display: String,
        action: ServiceAction,
        handle: tauri::AppHandle,
    ) -> Result<String, String> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        vigil_app::services::service_control(name, display, action, vigil).await
    }

    #[tauri::command]
    pub async fn service_set_start(
        name: String,
        display: String,
        start: StartType,
        handle: tauri::AppHandle,
    ) -> Result<String, String> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        vigil_app::services::service_set_start(name, display, start, vigil).await
    }

    #[tauri::command]
    pub fn relaunch_as_admin(handle: tauri::AppHandle) -> Result<(), String> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        vigil_app::services::relaunch_as_admin(vigil)
    }

    #[tauri::command]
    pub async fn service_removal_info(name: String) -> Result<Assessment, String> {
        vigil_app::services::service_removal_info(name).await
    }

    #[tauri::command]
    pub async fn service_delete(
        name: String,
        display: String,
        typed: String,
        handle: tauri::AppHandle,
    ) -> Result<Deleted, String> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        vigil_app::services::service_delete(name, display, typed, vigil).await
    }

    #[tauri::command]
    pub async fn service_uninstall(
        name: String,
        display: String,
        handle: tauri::AppHandle,
    ) -> Result<String, String> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        vigil_app::services::service_uninstall(name, display, vigil).await
    }

    #[tauri::command]
    pub fn service_backups(handle: tauri::AppHandle) -> Result<Vec<Backup>, String> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        vigil_app::services::service_backups(vigil)
    }

    #[tauri::command]
    pub async fn service_restore(id: String, handle: tauri::AppHandle) -> Result<String, String> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        vigil_app::services::service_restore(id, vigil).await
    }

    #[tauri::command]
    pub fn service_forget_backup(id: String, handle: tauri::AppHandle) -> Result<(), String> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        vigil_app::services::service_forget_backup(id, vigil)
    }
}

pub mod software {
    #![allow(unused_imports)]
    use serde::{Deserialize, Serialize};
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
    use std::sync::Mutex;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
    use tauri::Manager;
    use vigil_app::software::*;
    use vigil_core::journal::{EventKind, EventLevel};
    use vigil_core::software::policy::{self, Policies, Policy};
    use vigil_core::software::{
        self, changes, proc, DetailField, ScannedApp, SourceError, SourceInfo,
    };
    use vigil_core::tr;

    #[tauri::command]
    pub async fn software_state(handle: tauri::AppHandle) -> Result<SoftwareView, String> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        vigil_app::software::software_state(vigil).await
    }

    #[tauri::command]
    pub async fn software_scan(handle: tauri::AppHandle) -> Result<Scan, String> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        vigil_app::software::software_scan(vigil).await
    }

    #[tauri::command]
    pub async fn software_details(manager: String, id: String) -> Result<Vec<DetailField>, String> {
        vigil_app::software::software_details(manager, id).await
    }

    #[tauri::command]
    pub async fn software_versions(manager: String, id: String) -> Result<Vec<String>, String> {
        vigil_app::software::software_versions(manager, id).await
    }

    #[tauri::command]
    pub async fn software_upgrade(
        manager: String,
        id: String,
        name: String,
        version: Option<String>,
        on_progress: tauri::ipc::Channel<String>,
        handle: tauri::AppHandle,
    ) -> Result<bool, String> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        vigil_app::software::software_upgrade(
            manager,
            id,
            name,
            version,
            vigil_app::Channel::new(move |v| {
                let _ = on_progress.send(v);
            }),
            vigil,
        )
        .await
    }

    #[tauri::command]
    pub async fn software_download(
        id: String,
        version: Option<String>,
        on_progress: tauri::ipc::Channel<String>,
        handle: tauri::AppHandle,
    ) -> Result<String, String> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        vigil_app::software::software_download(
            id,
            version,
            vigil_app::Channel::new(move |v| {
                let _ = on_progress.send(v);
            }),
            vigil,
        )
        .await
    }

    #[tauri::command]
    pub async fn software_install_interactive(
        id: String,
        name: Option<String>,
        version: Option<String>,
        on_progress: tauri::ipc::Channel<String>,
        handle: tauri::AppHandle,
    ) -> Result<(), String> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        vigil_app::software::software_install_interactive(
            id,
            name,
            version,
            vigil_app::Channel::new(move |v| {
                let _ = on_progress.send(v);
            }),
            vigil,
        )
        .await
    }

    #[tauri::command]
    pub fn software_installers(handle: tauri::AppHandle) -> Vec<InstallerFile> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        vigil_app::software::software_installers(vigil)
    }

    #[tauri::command]
    pub fn software_run_installer(path: String, handle: tauri::AppHandle) -> Result<(), String> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        vigil_app::software::software_run_installer(path, vigil)
    }

    #[tauri::command]
    pub fn software_set_policy(key: String, policy: Option<Policy>, handle: tauri::AppHandle) {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        vigil_app::software::software_set_policy(key, policy, vigil)
    }

    #[tauri::command]
    pub fn software_set_sources(sources: BTreeMap<String, bool>, handle: tauri::AppHandle) {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        let state = vigil.state::<SoftwareState>();
        vigil_app::software::software_set_sources(sources, state)
    }

    #[tauri::command]
    pub fn software_set_background(background: BackgroundCheck, handle: tauri::AppHandle) {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        vigil_app::software::software_set_background(background, vigil)
    }

    #[tauri::command]
    pub fn software_check_now(handle: tauri::AppHandle) {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        vigil_app::software::software_check_now(vigil)
    }

    #[tauri::command]
    pub fn software_set_download_dir(dir: Option<String>, handle: tauri::AppHandle) {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        let state = vigil.state::<SoftwareState>();
        vigil_app::software::software_set_download_dir(dir, state)
    }

    #[tauri::command]
    pub fn software_download_stats(handle: tauri::AppHandle) -> DirStats {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        vigil_app::software::software_download_stats(vigil)
    }

    #[tauri::command]
    pub fn software_clean_downloads(handle: tauri::AppHandle) -> Result<u64, String> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        vigil_app::software::software_clean_downloads(vigil)
    }

    #[tauri::command]
    pub fn software_open_downloads(handle: tauri::AppHandle) -> Result<(), String> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        vigil_app::software::software_open_downloads(vigil)
    }

    #[tauri::command]
    pub fn software_open_url(url: String) -> Result<(), String> {
        vigil_app::software::software_open_url(url)
    }

    #[tauri::command]
    pub async fn software_icons(handle: tauri::AppHandle) -> Result<Vec<IconEntry>, String> {
        let vigil = handle.state::<vigil_app::Ctx>().inner().clone();
        vigil_app::software::software_icons(vigil).await
    }
}
