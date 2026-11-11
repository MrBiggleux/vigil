//! AI assistant commands: thin wrappers around `vigil-ai`, which the native
//! version's assistant window uses too.

use std::sync::Arc;

use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};
use vigil_ai::{
    Ai, AiSettings, AiSettingsView, ChatEvent, ChatRequest, CopilotStatus, LoginEvent, ProviderKind,
};

pub struct AiState(Arc<Ai>);

impl AiState {
    pub fn load(app: &AppHandle) -> Self {
        let path = app
            .path()
            .app_config_dir()
            .ok()
            .map(|d| d.join(vigil_ai::SETTINGS_FILE));
        Self(Ai::load(path))
    }
}

#[tauri::command]
pub fn ai_get_settings(state: State<'_, AiState>) -> AiSettingsView {
    state.0.view()
}

#[tauri::command]
pub fn ai_save_settings(settings: AiSettings, state: State<'_, AiState>) -> Result<(), String> {
    state.0.save(settings)
}

/// Saves the key in the OS vault, or deletes it when `key` is empty.
#[tauri::command]
pub fn ai_set_api_key(provider: ProviderKind, key: String) -> Result<(), String> {
    vigil_ai::set_api_key(provider, &key)
}

#[tauri::command]
pub async fn ai_list_models(
    provider: ProviderKind,
    state: State<'_, AiState>,
) -> Result<Vec<String>, String> {
    state.0.list_models(provider).await
}

/// Starts a streaming answer. Events arrive on `on_event`; the call returns
/// immediately so the UI stays responsive.
#[tauri::command]
pub fn ai_chat(request: ChatRequest, on_event: Channel<ChatEvent>, state: State<'_, AiState>) {
    state.0.chat(
        request,
        move |e| {
            let _ = on_event.send(e);
        },
        |task| {
            let handle = tauri::async_runtime::spawn(task);
            Box::new(move || handle.abort())
        },
    );
}

#[tauri::command]
pub fn ai_cancel(request_id: String, state: State<'_, AiState>) {
    state.0.cancel(&request_id);
}

#[tauri::command]
pub async fn copilot_status(state: State<'_, AiState>) -> Result<CopilotStatus, ()> {
    Ok(state.0.copilot_status().await)
}

/// Stops a sign-in in progress.
#[tauri::command]
pub fn copilot_login_cancel() {
    vigil_ai::copilot_login_cancel();
}

/// Signs in to GitHub Copilot with the device flow, reporting the code.
#[tauri::command]
pub async fn copilot_login(
    on_event: Channel<LoginEvent>,
    state: State<'_, AiState>,
) -> Result<(), String> {
    state
        .0
        .copilot_login(|e| {
            let _ = on_event.send(e);
        })
        .await
}

/// Opens GitHub's device page in the browser (only GitHub URLs).
#[tauri::command]
pub fn open_github(url: String) -> Result<(), String> {
    vigil_ai::open_github(&url)
}
