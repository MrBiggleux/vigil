//! AI assistant: settings, API key storage and streaming chat commands.
//!
//! Network calls happen here, in Rust, rather than in the web view: API keys
//! never reach JavaScript, and there are no CORS limitations.

mod copilot;
mod providers;
mod sse;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::async_runtime::JoinHandle;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};

use providers::{Chunk, Endpoint};

const KEYRING_SERVICE: &str = "app.vigil.monitor";
const SETTINGS_FILE: &str = "ai-settings.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProviderKind {
    Anthropic,
    OpenAi,
    Gemini,
    Local,
    Copilot,
}

impl ProviderKind {
    const ALL: [ProviderKind; 5] = [
        Self::Anthropic,
        Self::OpenAi,
        Self::Gemini,
        Self::Local,
        Self::Copilot,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Anthropic => "Claude (Anthropic)",
            Self::OpenAi => "OpenAI",
            Self::Gemini => "Gemini (Google)",
            Self::Local => vigil_core::tr!("the local model server", "le serveur de modèles local"),
            Self::Copilot => "GitHub Copilot",
        }
    }

    fn keyring_user(self) -> &'static str {
        match self {
            Self::Anthropic => "anthropic",
            Self::OpenAi => "openai",
            Self::Gemini => "gemini",
            Self::Local => "local",
            Self::Copilot => "copilot",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AiSettings {
    pub provider: ProviderKind,
    /// Selected model per provider.
    pub models: HashMap<ProviderKind, String>,
    pub openai_base_url: String,
    pub local_base_url: String,
    /// Re-analyze automatically when the PC's health gets worse.
    pub live_analysis: bool,
    /// Path to the Copilot CLI; empty = find it automatically.
    pub copilot_path: String,
}

impl Default for AiSettings {
    fn default() -> Self {
        Self {
            provider: ProviderKind::Anthropic,
            models: HashMap::from([
                (ProviderKind::Anthropic, "claude-opus-5-5".to_owned()),
                (ProviderKind::Copilot, "auto".to_owned()),
            ]),
            openai_base_url: "https://api.openai.com/v1".into(),
            // Ollama's OpenAI-compatible endpoint. LM Studio: http://localhost:1234/v1
            local_base_url: "http://localhost:11434/v1".into(),
            live_analysis: false,
            copilot_path: String::new(),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiSettingsView {
    settings: AiSettings,
    /// Which providers have a key saved (the keys themselves never leave Rust).
    keys: HashMap<ProviderKind, bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String, // "user" | "assistant"
    pub content: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatRequest {
    request_id: String,
    provider: ProviderKind,
    model: String,
    system: String,
    messages: Vec<ChatMessage>,
}

#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ChatEvent {
    Delta { text: String },
    Notice { message: String },
    Error { message: String },
    Done,
}

pub struct AiState {
    client: reqwest::Client,
    settings: Mutex<AiSettings>,
    running: Mutex<HashMap<String, JoinHandle<()>>>,
}

impl AiState {
    pub fn load(app: &AppHandle) -> Self {
        let settings = settings_path(app)
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(180))
            .user_agent(concat!("Vigil/", env!("CARGO_PKG_VERSION")))
            .build()
            .expect("HTTP client");
        Self {
            client,
            settings: Mutex::new(settings),
            running: Mutex::new(HashMap::new()),
        }
    }

    fn settings(&self) -> AiSettings {
        self.settings.lock().map(|s| s.clone()).unwrap_or_default()
    }
}

fn settings_path(app: &AppHandle) -> Option<PathBuf> {
    app.path()
        .app_config_dir()
        .ok()
        .map(|d| d.join(SETTINGS_FILE))
}

fn keyring_entry(provider: ProviderKind) -> Result<keyring::Entry, String> {
    keyring::Entry::new(KEYRING_SERVICE, provider.keyring_user()).map_err(|e| {
        vigil_core::tr!(
            format!("Secure storage is unavailable: {e}"),
            format!("Le stockage sécurisé n'est pas disponible\u{202f}: {e}")
        )
    })
}

fn read_key(provider: ProviderKind) -> Option<String> {
    keyring_entry(provider).ok()?.get_password().ok()
}

fn base_url(settings: &AiSettings, provider: ProviderKind) -> String {
    match provider {
        ProviderKind::Local => settings.local_base_url.clone(),
        _ => settings.openai_base_url.clone(),
    }
}

// ---------- commands ----------

#[tauri::command]
pub fn ai_get_settings(state: State<'_, AiState>) -> AiSettingsView {
    AiSettingsView {
        settings: state.settings(),
        keys: ProviderKind::ALL
            .iter()
            .map(|p| (*p, read_key(*p).is_some()))
            .collect(),
    }
}

#[tauri::command]
pub fn ai_save_settings(
    settings: AiSettings,
    app: AppHandle,
    state: State<'_, AiState>,
) -> Result<(), String> {
    let path = settings_path(&app).ok_or_else(|| {
        vigil_core::tr!(
            "No configuration folder available",
            "Aucun dossier de configuration disponible"
        )
        .to_owned()
    })?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| e.to_string())?;
    if let Ok(mut current) = state.settings.lock() {
        *current = settings;
    }
    Ok(())
}

/// Saves the key in the OS vault, or deletes it when `key` is empty.
#[tauri::command]
pub fn ai_set_api_key(provider: ProviderKind, key: String) -> Result<(), String> {
    let entry = keyring_entry(provider)?;
    let key = key.trim();
    if key.is_empty() {
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    } else {
        entry.set_password(key).map_err(|e| {
            vigil_core::tr!(
                format!("Could not save the key: {e}"),
                format!("Impossible d'enregistrer la clé\u{202f}: {e}")
            )
        })
    }
}

#[tauri::command]
pub async fn ai_list_models(
    provider: ProviderKind,
    state: State<'_, AiState>,
) -> Result<Vec<String>, String> {
    let settings = state.settings();
    if provider == ProviderKind::Copilot {
        return copilot::models(&settings.copilot_path).await;
    }
    let key = read_key(provider);
    let url = base_url(&settings, provider);
    let endpoint = Endpoint {
        kind: provider,
        base_url: &url,
        api_key: key.as_deref(),
    };
    providers::list_models(&state.client, &endpoint).await
}

/// Starts a streaming answer. Events arrive on `on_event`; the call returns
/// immediately so the UI stays responsive.
#[tauri::command]
pub fn ai_chat(request: ChatRequest, on_event: Channel<ChatEvent>, app: AppHandle) {
    let state = app.state::<AiState>();
    let settings = state.settings();
    let client = state.client.clone();
    let id = request.request_id.clone();

    // Hold the lock while spawning so a very fast task cannot try to remove
    // itself before it has been registered.
    let mut running = match state.running.lock() {
        Ok(running) => running,
        Err(_) => return,
    };
    let handle = tauri::async_runtime::spawn({
        let app = app.clone();
        let id = id.clone();
        async move {
            if request.provider == ProviderKind::Copilot {
                let token = read_key(ProviderKind::Copilot);
                let prompt = copilot_prompt(&request.system, &request.messages);
                let result = copilot::chat(
                    &settings.copilot_path,
                    token.as_deref(),
                    &request.model,
                    &prompt,
                    |text| {
                        let _ = on_event.send(ChatEvent::Delta { text });
                    },
                )
                .await;
                let _ = on_event.send(match result {
                    Ok(()) => ChatEvent::Done,
                    Err(message) => ChatEvent::Error { message },
                });
                if let Ok(mut running) = app.state::<AiState>().running.lock() {
                    running.remove(&id);
                }
                return;
            }
            let key = read_key(request.provider);
            let url = base_url(&settings, request.provider);
            let endpoint = Endpoint {
                kind: request.provider,
                base_url: &url,
                api_key: key.as_deref(),
            };
            let result = providers::stream_chat(
                &client,
                &endpoint,
                &request.model,
                &request.system,
                &request.messages,
                |chunk| {
                    let _ = on_event.send(match chunk {
                        Chunk::Text(text) => ChatEvent::Delta { text },
                        Chunk::Notice(message) => ChatEvent::Notice { message },
                    });
                },
            )
            .await;
            let _ = on_event.send(match result {
                Ok(()) => ChatEvent::Done,
                Err(message) => ChatEvent::Error { message },
            });
            if let Ok(mut running) = app.state::<AiState>().running.lock() {
                running.remove(&id);
            }
        }
    });

    running.insert(id, handle);
}

#[tauri::command]
pub fn ai_cancel(request_id: String, state: State<'_, AiState>) {
    if let Some(handle) = state
        .running
        .lock()
        .ok()
        .and_then(|mut r| r.remove(&request_id))
    {
        handle.abort();
    }
}

/// Copilot CLI takes one prompt: flatten instructions and conversation.
fn copilot_prompt(system: &str, messages: &[ChatMessage]) -> String {
    let mut out = format!(
        "{system}\n\nAnswer only from the data provided below. Do not use tools, read files or run commands.\n"
    );
    for m in messages {
        let who = if m.role == "assistant" {
            "Assistant"
        } else {
            "User"
        };
        out.push_str(&format!("\n### {who}\n{}\n", m.content));
    }
    out.push_str("\n### Assistant\n");
    out
}

#[tauri::command]
pub async fn copilot_status(state: State<'_, AiState>) -> Result<copilot::CopilotStatus, ()> {
    let token_saved = read_key(ProviderKind::Copilot).is_some_and(|t| !t.is_empty());
    Ok(copilot::status(&state.settings().copilot_path, token_saved).await)
}

/// Stops a sign-in in progress.
#[tauri::command]
pub fn copilot_login_cancel() {
    copilot::cancel_login();
}

/// Signs in to GitHub Copilot with the device flow, reporting the code.
#[tauri::command]
pub async fn copilot_login(
    on_event: Channel<copilot::LoginEvent>,
    state: State<'_, AiState>,
) -> Result<(), String> {
    let path = state.settings().copilot_path;
    copilot::login(&path, |e| {
        let _ = on_event.send(e);
    })
    .await
}

/// Opens GitHub's device page in the browser (only GitHub URLs).
#[tauri::command]
pub fn open_github(url: String) -> Result<(), String> {
    if !url.starts_with("https://github.com/") {
        return Err(vigil_core::tr!(
            "Only GitHub links can be opened.",
            "Seuls les liens GitHub peuvent être ouverts."
        )
        .into());
    }
    open::that_detached(url).map_err(|e| e.to_string())
}
