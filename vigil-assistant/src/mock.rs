//! `--mock` (the native app's `VIGIL_MOCK=1`): a simulated provider, so the
//! window can be shown and measured without any paid call or network.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use vigil_ai::{
    Abort, AiSettings, AiSettingsView, ChatEvent, ChatRequest, CopilotStatus, LoginEvent,
    ProviderKind, Task,
};

#[derive(Default)]
pub struct Mock {
    settings: Mutex<Option<AiSettings>>,
    keys: Mutex<HashMap<ProviderKind, bool>>,
    running: Mutex<HashMap<String, Abort>>,
}

impl Mock {
    /// The real settings at first (read-only), with a key "saved" for Claude.
    pub fn view(&self, real: AiSettingsView) -> AiSettingsView {
        let settings = self
            .settings
            .lock()
            .ok()
            .and_then(|s| s.clone())
            .unwrap_or(real.settings);
        let mut keys: HashMap<_, _> = ProviderKind::ALL
            .iter()
            .map(|p| (*p, *p == ProviderKind::Anthropic))
            .collect();
        if let Ok(k) = self.keys.lock() {
            keys.extend(k.iter());
        }
        AiSettingsView { settings, keys }
    }

    pub fn save(&self, settings: AiSettings) {
        if let Ok(mut s) = self.settings.lock() {
            *s = Some(settings);
        }
    }

    pub fn set_key(&self, provider: ProviderKind, key: &str) {
        if let Ok(mut k) = self.keys.lock() {
            k.insert(provider, !key.trim().is_empty());
        }
    }

    pub fn chat(
        &self,
        request: ChatRequest,
        on_event: impl Fn(ChatEvent) + Send + Sync + 'static,
        spawn: impl FnOnce(Task) -> Abort,
    ) {
        let id = request.request_id.clone();
        let task: Task = Box::pin(async move {
            for word in answer(&request).split_inclusive(' ') {
                tokio::time::sleep(Duration::from_millis(28)).await;
                on_event(ChatEvent::Delta {
                    text: word.to_owned(),
                });
            }
            on_event(ChatEvent::Done);
        });
        let abort = spawn(task);
        if let Ok(mut r) = self.running.lock() {
            r.insert(id, abort);
        }
    }

    pub fn cancel(&self, id: &str) {
        if let Some(abort) = self.running.lock().ok().and_then(|mut r| r.remove(id)) {
            abort();
        }
    }
}

fn answer(request: &ChatRequest) -> String {
    let last = request
        .messages
        .last()
        .map(|m| m.content.as_str())
        .unwrap_or("");
    let focus = last
        .lines()
        .find_map(|l| l.strip_prefix("Focus app: "))
        .map(str::to_owned);
    let subject = focus.unwrap_or_else(|| vigil_core::tr!("your PC", "votre PC").into());
    vigil_core::tr!(
        format!(
            "**Simulated answer** (preview mode: nothing was sent).\n\n## Verdict\nMemory is the bottleneck for {subject}: about 84 % is in use.\n\n## What to do\n1. **Close Docker Desktop** if you don't need it: frees about 3 GB.\n2. **Restart Teams**: it has grown to 2 GB since this morning.\n3. Keep an eye on the disk: 12 % free on C:."
        ),
        format!(
            "**Réponse simulée** (mode aperçu\u{a0}: rien n'a été envoyé).\n\n## Verdict\nLa mémoire est le facteur limitant pour {subject}\u{a0}: environ 84\u{a0}% est utilisée.\n\n## Que faire\n1. **Fermez Docker Desktop** si vous n'en avez pas besoin\u{a0}: libère environ 3\u{a0}Go.\n2. **Redémarrez Teams**\u{a0}: il occupe 2\u{a0}Go depuis ce matin.\n3. Surveillez le disque\u{a0}: 12\u{a0}% libres sur C:."
        )
    )
}

pub fn models(provider: ProviderKind) -> Vec<String> {
    let list: &[&str] = match provider {
        ProviderKind::Anthropic => &["claude-haiku-5-5", "claude-opus-5-5", "claude-sonnet-5-5"],
        ProviderKind::Copilot => &["auto", "claude-sonnet-5.5", "gpt-6.1-sol"],
        _ => &["preview-model-large", "preview-model-small"],
    };
    list.iter().map(|s| (*s).to_owned()).collect()
}

pub fn copilot_status() -> CopilotStatus {
    CopilotStatus {
        installed: false,
        path: None,
        version: None,
        auth: None,
    }
}

pub async fn copilot_login(on_event: impl Fn(LoginEvent)) -> Result<(), String> {
    on_event(LoginEvent::Done {
        ok: false,
        message: vigil_core::tr!(
            "Not available in preview mode.",
            "Indisponible en mode aperçu."
        )
        .into(),
    });
    Ok(())
}
