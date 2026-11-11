//! Vigil's AI assistant engine: settings, API keys in the OS vault, model
//! lists and streaming answers (HTTP providers and the Copilot CLI).
//!
//! No UI framework here: the Tauri version and the native version's
//! assistant window (`vigil-assistant`) both wrap [`Ai`]. Network calls stay
//! in Rust: API keys never reach JavaScript, and there are no CORS limits.

pub mod copilot;
mod providers;
mod sse;

use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use providers::{Chunk, Endpoint};

pub use copilot::{CopilotStatus, LoginEvent};

const KEYRING_SERVICE: &str = "app.vigil.monitor";
/// File name of the settings, in the app's configuration folder.
pub const SETTINGS_FILE: &str = "ai-settings.json";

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
    pub const ALL: [ProviderKind; 5] = [
        Self::Anthropic,
        Self::OpenAi,
        Self::Gemini,
        Self::Local,
        Self::Copilot,
    ];

    pub fn label(self) -> &'static str {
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

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiSettingsView {
    pub settings: AiSettings,
    /// Which providers have a key saved (the keys themselves never leave Rust).
    pub keys: HashMap<ProviderKind, bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String, // "user" | "assistant"
    pub content: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatRequest {
    pub request_id: String,
    pub provider: ProviderKind,
    pub model: String,
    pub system: String,
    pub messages: Vec<ChatMessage>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ChatEvent {
    Delta { text: String },
    Notice { message: String },
    Error { message: String },
    Done,
}

/// A task to run on the caller's async runtime.
pub type Task = Pin<Box<dyn Future<Output = ()> + Send>>;
/// Stops a running task.
pub type Abort = Box<dyn FnOnce() + Send>;

/// The assistant's state: HTTP client, settings, answers being streamed.
pub struct Ai {
    client: reqwest::Client,
    settings_path: Option<PathBuf>,
    settings: Mutex<AiSettings>,
    running: Mutex<HashMap<String, Abort>>,
}

impl Ai {
    /// Reads the settings from `settings_path` (defaults when missing).
    pub fn load(settings_path: Option<PathBuf>) -> Arc<Self> {
        let settings = settings_path
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(180))
            .user_agent(concat!("Vigil/", env!("CARGO_PKG_VERSION")))
            .build()
            .expect("HTTP client");
        Arc::new(Self {
            client,
            settings_path,
            settings: Mutex::new(settings),
            running: Mutex::new(HashMap::new()),
        })
    }

    pub fn settings(&self) -> AiSettings {
        self.settings.lock().map(|s| s.clone()).unwrap_or_default()
    }

    pub fn view(&self) -> AiSettingsView {
        AiSettingsView {
            settings: self.settings(),
            keys: ProviderKind::ALL
                .iter()
                .map(|p| (*p, read_key(*p).is_some()))
                .collect(),
        }
    }

    pub fn save(&self, settings: AiSettings) -> Result<(), String> {
        let path = self.settings_path.as_ref().ok_or_else(|| {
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
        if let Ok(mut current) = self.settings.lock() {
            *current = settings;
        }
        Ok(())
    }

    pub async fn list_models(&self, provider: ProviderKind) -> Result<Vec<String>, String> {
        let settings = self.settings();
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
        providers::list_models(&self.client, &endpoint).await
    }

    /// Starts a streaming answer: `spawn` runs the task on the caller's
    /// runtime and returns how to stop it. Events go to `on_event`.
    pub fn chat(
        self: &Arc<Self>,
        request: ChatRequest,
        on_event: impl Fn(ChatEvent) + Send + Sync + 'static,
        spawn: impl FnOnce(Task) -> Abort,
    ) {
        let id = request.request_id.clone();
        // Hold the lock while spawning so a very fast task cannot try to
        // remove itself before it has been registered.
        let Ok(mut running) = self.running.lock() else {
            return;
        };
        let me = Arc::clone(self);
        let task_id = id.clone();
        let abort = spawn(Box::pin(async move {
            let result = me.answer(request, &on_event).await;
            on_event(match result {
                Ok(()) => ChatEvent::Done,
                Err(message) => ChatEvent::Error { message },
            });
            if let Ok(mut running) = me.running.lock() {
                running.remove(&task_id);
            }
        }));
        running.insert(id, abort);
    }

    async fn answer(
        &self,
        request: ChatRequest,
        on_event: &(impl Fn(ChatEvent) + Send + Sync),
    ) -> Result<(), String> {
        let settings = self.settings();
        if request.provider == ProviderKind::Copilot {
            let token = read_key(ProviderKind::Copilot);
            let prompt = copilot_prompt(&request.system, &request.messages);
            return copilot::chat(
                &settings.copilot_path,
                token.as_deref(),
                &request.model,
                &prompt,
                |text| on_event(ChatEvent::Delta { text }),
            )
            .await;
        }
        let key = read_key(request.provider);
        let url = base_url(&settings, request.provider);
        let endpoint = Endpoint {
            kind: request.provider,
            base_url: &url,
            api_key: key.as_deref(),
        };
        providers::stream_chat(
            &self.client,
            &endpoint,
            &request.model,
            &request.system,
            &request.messages,
            |chunk| {
                on_event(match chunk {
                    Chunk::Text(text) => ChatEvent::Delta { text },
                    Chunk::Notice(message) => ChatEvent::Notice { message },
                })
            },
        )
        .await
    }

    pub fn cancel(&self, request_id: &str) {
        if let Some(abort) = self
            .running
            .lock()
            .ok()
            .and_then(|mut r| r.remove(request_id))
        {
            abort();
        }
    }

    pub async fn copilot_status(&self) -> CopilotStatus {
        let token_saved = read_key(ProviderKind::Copilot).is_some_and(|t| !t.is_empty());
        copilot::status(&self.settings().copilot_path, token_saved).await
    }

    /// Signs in to GitHub Copilot with the device flow, reporting the code.
    pub async fn copilot_login(&self, on_event: impl Fn(LoginEvent)) -> Result<(), String> {
        copilot::login(&self.settings().copilot_path, on_event).await
    }
}

/// Saves the key in the OS vault, or deletes it when `key` is empty.
pub fn set_api_key(provider: ProviderKind, key: &str) -> Result<(), String> {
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

/// Stops a sign-in in progress.
pub fn copilot_login_cancel() {
    copilot::cancel_login();
}

/// Opens GitHub's device page in the browser (only GitHub URLs).
pub fn open_github(url: &str) -> Result<(), String> {
    if !url.starts_with("https://github.com/") {
        return Err(vigil_core::tr!(
            "Only GitHub links can be opened.",
            "Seuls les liens GitHub peuvent être ouverts."
        )
        .into());
    }
    open::that_detached(url).map_err(|e| e.to_string())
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
