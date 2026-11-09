//! One function per wire protocol. Each streams text back through `on_text`.

use futures_util::StreamExt;
use reqwest::{Client, RequestBuilder, Response};
use serde_json::{json, Value};

use super::sse::SseParser;
use super::{ChatMessage, ProviderKind};

/// Copilot goes through its CLI (see `copilot.rs`), not HTTP.
fn copilot_elsewhere() -> String {
    vigil_core::tr!(
        "GitHub Copilot is handled by the Copilot CLI.",
        "GitHub Copilot passe par la CLI Copilot."
    )
    .into()
}

fn cut_short() -> Chunk {
    Chunk::Notice(
        vigil_core::tr!(
            "The answer was cut short (length limit reached).",
            "La réponse a été tronquée (limite de longueur atteinte)."
        )
        .into(),
    )
}
const ANTHROPIC_URL: &str = "https://api.anthropic.com/v1";
const ANTHROPIC_VERSION: &str = "2026-10-21";
const GEMINI_URL: &str = "https://generativelanguage.googleapis.com/v1beta";

/// Models that support Anthropic's server-side refusal fallback: if the
/// model declines, the API transparently retries on a suitable model.
const ANTHROPIC_FALLBACK_MODELS: &[&str] = &[
    "claude-fable-5-1",
    "claude-opus-5-5",
    "claude-opus-5",
    "claude-sonnet-5-5",
];

pub struct Endpoint<'a> {
    pub kind: ProviderKind,
    /// Base URL for OpenAI-compatible servers (OpenAI, Ollama, LM Studio…).
    pub base_url: &'a str,
    pub api_key: Option<&'a str>,
}

pub enum Chunk {
    Text(String),
    Notice(String),
}

pub async fn stream_chat(
    client: &Client,
    endpoint: &Endpoint<'_>,
    model: &str,
    system: &str,
    messages: &[ChatMessage],
    mut on_chunk: impl FnMut(Chunk),
) -> Result<(), String> {
    let request = match endpoint.kind {
        ProviderKind::Anthropic => anthropic_request(client, endpoint, model, system, messages)?,
        ProviderKind::Gemini => gemini_request(client, endpoint, model, system, messages)?,
        ProviderKind::OpenAi | ProviderKind::Local => {
            openai_request(client, endpoint, model, system, messages)
        }
        ProviderKind::Copilot => return Err(copilot_elsewhere()),
    };

    let response = check(request.send().await.map_err(network_error)?).await?;
    let mut stream = response.bytes_stream();
    let mut parser = SseParser::default();
    while let Some(bytes) = stream.next().await {
        let bytes = bytes.map_err(network_error)?;
        for event in parser.push(&bytes) {
            if event.data == "[DONE]" {
                return Ok(());
            }
            let Ok(value) = serde_json::from_str::<Value>(&event.data) else {
                continue;
            };
            match endpoint.kind {
                ProviderKind::Anthropic => anthropic_event(&value, &mut on_chunk)?,
                ProviderKind::Gemini => gemini_event(&value, &mut on_chunk)?,
                ProviderKind::OpenAi | ProviderKind::Local => openai_event(&value, &mut on_chunk)?,
                ProviderKind::Copilot => {}
            }
        }
    }
    Ok(())
}

pub async fn list_models(client: &Client, endpoint: &Endpoint<'_>) -> Result<Vec<String>, String> {
    let request = match endpoint.kind {
        ProviderKind::Anthropic => client
            .get(format!("{ANTHROPIC_URL}/models?limit=100"))
            .header("x-api-key", require_key(endpoint)?)
            .header("anthropic-version", ANTHROPIC_VERSION),
        ProviderKind::Gemini => client
            .get(format!("{GEMINI_URL}/models?pageSize=200"))
            .header("x-goog-api-key", require_key(endpoint)?),
        ProviderKind::OpenAi | ProviderKind::Local => with_bearer(
            client.get(format!("{}/models", trim(endpoint.base_url))),
            endpoint.api_key,
        ),
        ProviderKind::Copilot => return Err(copilot_elsewhere()),
    };
    let value: Value = check(request.send().await.map_err(network_error)?)
        .await?
        .json()
        .await
        .map_err(|e| {
            vigil_core::tr!(
                format!("Unexpected answer from the provider: {e}"),
                format!("Réponse inattendue du fournisseur\u{202f}: {e}")
            )
        })?;

    let mut models: Vec<String> = match endpoint.kind {
        ProviderKind::Gemini => value["models"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|m| {
                m["supportedGenerationMethods"]
                    .as_array()
                    .is_some_and(|methods| methods.iter().any(|x| x == "generateContent"))
            })
            .filter_map(|m| m["name"].as_str())
            .map(|n| n.trim_start_matches("models/").to_owned())
            .collect(),
        _ => value["data"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|m| m["id"].as_str().map(str::to_owned))
            .collect(),
    };
    models.sort();
    Ok(models)
}

// ---------- Anthropic (Messages API) ----------

fn anthropic_request(
    client: &Client,
    endpoint: &Endpoint<'_>,
    model: &str,
    system: &str,
    messages: &[ChatMessage],
) -> Result<RequestBuilder, String> {
    let mut body = json!({
        "model": model,
        "max_tokens": 16000,
        "stream": true,
        "system": system,
        "messages": messages,
    });
    let mut request = client
        .post(format!("{ANTHROPIC_URL}/messages"))
        .header("x-api-key", require_key(endpoint)?)
        .header("anthropic-version", ANTHROPIC_VERSION);
    if ANTHROPIC_FALLBACK_MODELS.contains(&model) {
        body["fallbacks"] = json!("default");
        request = request.header("anthropic-beta", "server-side-fallback-2026-07-01");
    }
    Ok(request.json(&body))
}

fn anthropic_event(value: &Value, on_chunk: &mut impl FnMut(Chunk)) -> Result<(), String> {
    match value["type"].as_str() {
        Some("content_block_delta") if value["delta"]["type"] == "text_delta" => {
            if let Some(text) = value["delta"]["text"].as_str() {
                on_chunk(Chunk::Text(text.to_owned()));
            }
        }
        Some("message_delta") if value["delta"]["stop_reason"] == "refusal" => {
            on_chunk(Chunk::Notice(
                vigil_core::tr!(
                    "The model declined to answer this request.",
                    "Le modèle a refusé de répondre à cette demande."
                )
                .into(),
            ));
        }
        Some("message_delta") if value["delta"]["stop_reason"] == "max_tokens" => {
            on_chunk(cut_short());
        }
        Some("error") => return Err(error_message(value)),
        _ => {}
    }
    Ok(())
}

// ---------- Google Gemini ----------

fn gemini_request(
    client: &Client,
    endpoint: &Endpoint<'_>,
    model: &str,
    system: &str,
    messages: &[ChatMessage],
) -> Result<RequestBuilder, String> {
    let contents: Vec<Value> = messages
        .iter()
        .map(|m| {
            let role = if m.role == "assistant" {
                "model"
            } else {
                "user"
            };
            json!({ "role": role, "parts": [{ "text": m.content }] })
        })
        .collect();
    let body = json!({
        "systemInstruction": { "parts": [{ "text": system }] },
        "contents": contents,
    });
    Ok(client
        .post(format!(
            "{GEMINI_URL}/models/{model}:streamGenerateContent?alt=sse"
        ))
        .header("x-goog-api-key", require_key(endpoint)?)
        .json(&body))
}

fn gemini_event(value: &Value, on_chunk: &mut impl FnMut(Chunk)) -> Result<(), String> {
    if value.get("error").is_some() {
        return Err(error_message(value));
    }
    if let Some(reason) = value["promptFeedback"]["blockReason"].as_str() {
        on_chunk(Chunk::Notice(vigil_core::tr!(
            format!("The request was blocked by the provider ({reason})."),
            format!("La demande a été bloquée par le fournisseur ({reason}).")
        )));
    }
    let candidate = &value["candidates"][0];
    for part in candidate["content"]["parts"]
        .as_array()
        .into_iter()
        .flatten()
    {
        if let Some(text) = part["text"].as_str() {
            on_chunk(Chunk::Text(text.to_owned()));
        }
    }
    if candidate["finishReason"] == "MAX_TOKENS" {
        on_chunk(cut_short());
    }
    Ok(())
}

// ---------- OpenAI-compatible (OpenAI, Ollama, LM Studio, vLLM…) ----------

fn openai_request(
    client: &Client,
    endpoint: &Endpoint<'_>,
    model: &str,
    system: &str,
    messages: &[ChatMessage],
) -> RequestBuilder {
    let mut all = vec![json!({ "role": "system", "content": system })];
    all.extend(
        messages
            .iter()
            .map(|m| json!({ "role": m.role, "content": m.content })),
    );
    let body = json!({ "model": model, "stream": true, "messages": all });
    with_bearer(
        client.post(format!("{}/chat/completions", trim(endpoint.base_url))),
        endpoint.api_key,
    )
    .json(&body)
}

fn openai_event(value: &Value, on_chunk: &mut impl FnMut(Chunk)) -> Result<(), String> {
    if value.get("error").is_some() {
        return Err(error_message(value));
    }
    let choice = &value["choices"][0];
    if let Some(text) = choice["delta"]["content"].as_str() {
        if !text.is_empty() {
            on_chunk(Chunk::Text(text.to_owned()));
        }
    }
    if choice["finish_reason"] == "length" {
        on_chunk(cut_short());
    }
    Ok(())
}

// ---------- helpers ----------

fn require_key<'a>(endpoint: &Endpoint<'a>) -> Result<&'a str, String> {
    endpoint.api_key.filter(|k| !k.is_empty()).ok_or_else(|| {
        let provider = endpoint.kind.label();
        vigil_core::tr!(
            format!("No API key saved for {provider}. Add one in AI settings."),
            format!(
                "Aucune clé d'API enregistrée pour {provider}. Ajoutez-en une dans les réglages de l'assistant IA."
            )
        )
    })
}

fn with_bearer(request: RequestBuilder, key: Option<&str>) -> RequestBuilder {
    match key.filter(|k| !k.is_empty()) {
        Some(k) => request.bearer_auth(k),
        None => request,
    }
}

fn trim(url: &str) -> &str {
    url.trim_end_matches('/')
}

async fn check(response: Response) -> Result<Response, String> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let body = response.text().await.unwrap_or_default();
    let detail = serde_json::from_str::<Value>(&body)
        .map(|v| error_message(&v))
        .unwrap_or_else(|_| body.chars().take(300).collect());
    let hint = match status.as_u16() {
        401 | 403 => vigil_core::tr!(
            " Check the API key in AI settings.",
            " Vérifiez la clé d'API dans les réglages de l'assistant IA."
        ),
        404 => vigil_core::tr!(
            " Check the model name (use 'Load models').",
            " Vérifiez le nom du modèle (utilisez «\u{a0}Charger les modèles\u{a0}»)."
        ),
        429 => vigil_core::tr!(
            " The provider is rate limiting you; wait a moment.",
            " Le fournisseur limite vos requêtes\u{202f}; patientez un instant."
        ),
        _ => "",
    };
    Err(format!("{} — {detail}.{hint}", status))
}

fn error_message(value: &Value) -> String {
    let err = &value["error"];
    err["message"]
        .as_str()
        .or_else(|| err.as_str())
        .unwrap_or(vigil_core::tr!("unknown error", "erreur inconnue"))
        .to_owned()
}

fn network_error(e: reqwest::Error) -> String {
    if e.is_connect() {
        vigil_core::tr!(
            "Could not reach the provider. Check your network, proxy, or that the local server is running.",
            "Impossible de joindre le fournisseur. Vérifiez votre réseau, le proxy, ou que le serveur local est lancé."
        )
        .into()
    } else if e.is_timeout() {
        vigil_core::tr!(
            "The provider took too long to answer.",
            "Le fournisseur a mis trop de temps à répondre."
        )
        .into()
    } else {
        vigil_core::tr!(
            format!("Network error: {e}"),
            format!("Erreur réseau\u{202f}: {e}")
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collect(f: impl Fn(&mut dyn FnMut(Chunk)) -> Result<(), String>) -> (String, Vec<String>) {
        let mut text = String::new();
        let mut notices = Vec::new();
        f(&mut |c| match c {
            Chunk::Text(t) => text.push_str(&t),
            Chunk::Notice(n) => notices.push(n),
        })
        .unwrap();
        (text, notices)
    }

    #[test]
    fn reads_anthropic_deltas() {
        let delta = json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hi"}});
        let refusal = json!({"type":"message_delta","delta":{"stop_reason":"refusal"}});
        let (text, notices) = collect(|cb| {
            anthropic_event(&delta, &mut |c| cb(c))?;
            anthropic_event(&refusal, &mut |c| cb(c))
        });
        assert_eq!(text, "Hi");
        assert_eq!(notices.len(), 1);
        let err =
            json!({"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}});
        assert_eq!(anthropic_event(&err, &mut |_| {}), Err("Overloaded".into()));
    }

    #[test]
    fn reads_gemini_and_openai_chunks() {
        let gemini = json!({"candidates":[{"content":{"parts":[{"text":"A"},{"text":"B"}],"role":"model"}}]});
        let (text, _) = collect(|cb| gemini_event(&gemini, &mut |c| cb(c)));
        assert_eq!(text, "AB");

        let openai = json!({"choices":[{"delta":{"content":"C"},"finish_reason":null}]});
        let (text, _) = collect(|cb| openai_event(&openai, &mut |c| cb(c)));
        assert_eq!(text, "C");
    }
}
