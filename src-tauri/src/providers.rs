//! Provider catalogue and live connection checks.
//!
//! Every network request is made here, in Rust, so the WebView never needs
//! direct internet access and API keys are never exposed to page scripts.

use std::time::{Duration, Instant};

use reqwest::redirect::Policy;
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy)]
pub struct ProviderSpec {
    pub id: &'static str,
    pub display_name: &'static str,
    pub needs_key: bool,
    pub needs_base_url: bool,
    pub default_base_url: Option<&'static str>,
    /// Verified models shown in the selector, best general-purpose model first.
    /// A model whose id is a real-time voice model (e.g. `gemini-4-live`) is
    /// listed for discovery only and is never accepted for text tasks.
    pub models: &'static [&'static str],
    /// Previously shipped model ids. They are no longer offered as new
    /// defaults but stay accepted so existing saved connections keep working.
    pub legacy_models: &'static [&'static str],
}

pub const PROVIDERS: &[ProviderSpec] = &[
    ProviderSpec {
        id: "openai",
        display_name: "OpenAI",
        needs_key: true,
        needs_base_url: false,
        default_base_url: None,
        models: &["gpt-6.3-astra", "gpt-6.2-sol", "gpt-6.1-terra", "gpt-6-luna"],
        legacy_models: &["gpt-4.1", "gpt-4o", "o3-mini"],
    },
    ProviderSpec {
        id: "gemini",
        display_name: "Google Gemini",
        needs_key: true,
        needs_base_url: false,
        default_base_url: None,
        // gemini-4-argon is deprecated by Google; kept because it is still an
        // allowed alternative. gemini-4-live is a real-time voice model
        // (Live API / BidiGenerateContent only) and is never a chat default.
        models: &["gemini-4-neon", "gemini-4-hydrogen", "gemini-4-argon", "gemini-4-live"],
        legacy_models: &["gemini-2.5-pro", "gemini-2.5-flash"],
    },
    ProviderSpec {
        id: "anthropic",
        display_name: "Anthropic",
        needs_key: true,
        needs_base_url: false,
        default_base_url: None,
        models: &["claude-sonnet-5-5", "claude-opus-5-5", "claude-fable-5-2", "claude-haiku-5-5"],
        legacy_models: &["claude-sonnet-4", "claude-opus-4"],
    },
    ProviderSpec {
        id: "openrouter",
        display_name: "OpenRouter",
        needs_key: true,
        needs_base_url: true,
        default_base_url: Some("https://openrouter.ai/api/v1"),
        // OpenRouter ids verified against the live /api/v1/models catalogue.
        // Anthropic models use dots on OpenRouter, NVIDIA's slug is shorter,
        // and gemini-4-live is not offered there.
        models: &[
            "openrouter/auto",
            "openai/gpt-6.3-astra",
            "openai/gpt-6.2-sol",
            "openai/gpt-6.1-terra",
            "openai/gpt-6-luna",
            "google/gemini-4-neon",
            "google/gemini-4-hydrogen",
            "google/gemini-4-argon",
            "anthropic/claude-sonnet-5.5",
            "anthropic/claude-opus-5.5",
            "anthropic/claude-fable-5.2",
            "anthropic/claude-haiku-5.5",
            "nvidia/nemotron-3.5-super-vl",
            "qwen/qwen4-35b-a3b",
            "z-ai/glm-5.3",
            "z-ai/glm-5.3-flash",
            "deepseek/deepseek-v4.1-flash-1214",
        ],
        legacy_models: &["anthropic/claude-sonnet-4", "openai/gpt-4.1", "google/gemini-2.5-pro"],
    },
    ProviderSpec {
        id: "nvidia",
        display_name: "NVIDIA NIM",
        needs_key: true,
        needs_base_url: true,
        default_base_url: Some("https://integrate.api.nvidia.com/v1"),
        models: &["nvidia/nemotron-3.5-super-vl-120b-a12b"],
        legacy_models: &["meta/llama-3.3-70b-instruct", "nvidia/llama-3.1-nemotron-70b-instruct"],
    },
    ProviderSpec {
        id: "ollama",
        display_name: "Ollama",
        needs_key: false,
        needs_base_url: true,
        default_base_url: Some("http://localhost:11434/v1"),
        models: &["qwen4", "glm-5.3", "glm-5.3-flash", "deepseek-v4.1-flash"],
        legacy_models: &["qwen2.5:14b", "llama3.2-vision:11b", "mistral-nemo:12b"],
    },
    ProviderSpec {
        id: "custom",
        display_name: "Custom provider",
        needs_key: true,
        needs_base_url: true,
        default_base_url: Some("https://api.enterprise.local/v1"),
        models: &["custom-model", "vllm-llama-3.3"],
        legacy_models: &[],
    },
];

/// Real-time voice / audio-only models are discovered and labelled as such but
/// must never be chosen as the default text-task model.
pub fn is_realtime_voice_model(model: &str) -> bool {
    let m = model.trim().to_ascii_lowercase();
    m.contains("-live")
        || m.contains("realtime")
        || m.contains("real-time")
        || m.ends_with("-audio")
        || m.contains("audio-preview")
        || m.starts_with("tts-")
        || m.contains("live-translate")
}

/// Basic shape check for a model id returned by a provider's own API.
pub fn is_valid_model_id(model: &str) -> bool {
    let trimmed = model.trim();
    if trimmed.is_empty()
        || trimmed != model
        || trimmed.chars().count() > 256
        || trimmed.starts_with('~')
        || trimmed.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return false;
    }
    // Colons are only allowed for Ollama-style tags such as `qwen4:latest`.
    match trimmed.split_once(':') {
        Some(_) => is_ollama_tagged_model(trimmed),
        None => true,
    }
}

fn is_ollama_tagged_model(model: &str) -> bool {
    // Ollama tags look like `qwen4:latest`; only allow a single safe suffix.
    let trimmed = model.trim();
    if trimmed.is_empty() || trimmed != model || trimmed.chars().count() > 256 || trimmed.starts_with('~') {
        return false;
    }
    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    match trimmed.split_once(':') {
        Some((name, tag)) => {
            !name.is_empty()
                && !tag.is_empty()
                && !tag.contains(':')
                && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
                && tag.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        }
        None => false,
    }
}

/// True when the model is either in the verified catalogue or kept for
/// backwards compatibility with saved connections.
pub fn is_listed_model(spec: &ProviderSpec, model: &str) -> bool {
    spec.models.contains(&model) || spec.legacy_models.contains(&model)
}

/// Models accepted when checking/loading an existing connection. Includes
/// legacy and real-time voice ids so old saved settings never break.
pub fn is_known_model(spec: &ProviderSpec, model: &str) -> bool {
    is_listed_model(spec, model) || (spec.needs_base_url && is_valid_model_id(model))
}

/// Models that may actually run text tasks. Real-time voice models are always
/// excluded. Providers with their own endpoint (OpenRouter, NVIDIA NIM,
/// Ollama, custom gateways) may use chat-capable ids returned by their API.
pub fn accepts_model(spec: &ProviderSpec, model: &str) -> bool {
    if !is_valid_model_id(model) || is_realtime_voice_model(model) {
        return false;
    }
    is_listed_model(spec, model) || spec.needs_base_url
}

pub fn find(id: &str) -> Option<&'static ProviderSpec> {
    PROVIDERS.iter().find(|p| p.id == id)
}

#[cfg(test)]
pub fn ids() -> Vec<&'static str> {
    PROVIDERS.iter().map(|p| p.id).collect()
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionRequest {
    pub provider: String,
    /// Newly typed key. `None` or blank means "use the saved credential".
    pub api_key: Option<String>,
    pub model: String,
    pub base_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionResult {
    pub ok: bool,
    pub message: String,
    pub latency_ms: Option<u64>,
}

impl ConnectionResult {
    fn failure(message: impl Into<String>) -> Self {
        Self {
            ok: false,
            message: message.into(),
            latency_ms: None,
        }
    }
}

/// Absolute http(s) URL with a host and no embedded username/password.
pub fn is_valid_http_url(value: &str) -> bool {
    if value.is_empty() || value.chars().any(|c| c.is_whitespace()) {
        return false;
    }
    let Ok(url) = Url::parse(value) else {
        return false;
    };
    if url.scheme() != "http" && url.scheme() != "https" {
        return false;
    }
    if url.host_str().is_none() {
        return false;
    }
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    true
}

const OPENAI_BASE: &str = "https://api.openai.com/v1";
const GEMINI_MODELS_URL: &str = "https://generativelanguage.googleapis.com/v1beta/models?pageSize=1";
const ANTHROPIC_MODELS_URL: &str = "https://api.anthropic.com/v1/models?limit=1";
const OPENROUTER_API_BASE: &str = "https://openrouter.ai/api/v1";

/// Joins an OpenAI-compatible Base URL with an endpoint path. A bare host such
/// as `http://localhost:11434` gets `/v1` appended; URLs that already carry a
/// version segment (`.../v1`, `.../openai/v1`) are used as entered.
pub fn join_openai_compatible_url(base: &str, endpoint: &str) -> String {
    let trimmed = base.trim().trim_end_matches('/');
    let path = endpoint.trim_start_matches('/');
    let lower = trimmed.to_ascii_lowercase();
    if lower.ends_with("/v1") {
        format!("{trimmed}/{path}")
    } else {
        format!("{trimmed}/v1/{path}")
    }
}

/// The absolute URL used to verify a provider. Kept free of secrets: API keys
/// travel in headers, never in the URL.
pub fn endpoint_for(provider: &str, base_url: Option<&str>) -> Result<String, String> {
    let spec = find(provider).ok_or_else(|| "Unknown AI provider.".to_string())?;
    let base = || -> Result<&str, String> {
        let candidate = match base_url {
            Some(b) => b.trim(),
            None => spec.default_base_url.unwrap_or(""),
        };
        if candidate.is_empty() {
            return Err("Enter the provider Base URL.".to_string());
        }
        if !is_valid_http_url(candidate) {
            return Err("Enter a valid http(s) Base URL.".to_string());
        }
        Ok(candidate)
    };

    match provider {
        "openai" => Ok(format!("{OPENAI_BASE}/models")),
        "gemini" => Ok(GEMINI_MODELS_URL.to_string()),
        "anthropic" => Ok(ANTHROPIC_MODELS_URL.to_string()),
        "openrouter" => {
            let b = base()?;
            // `/models` on OpenRouter is public; `/key` actually validates the
            // key. Custom Base URLs (proxies/gateways) use the compatible path.
            if b.trim_end_matches('/') == OPENROUTER_API_BASE {
                Ok(format!("{OPENROUTER_API_BASE}/key"))
            } else {
                Ok(join_openai_compatible_url(b, "models"))
            }
        }
        "nvidia" | "ollama" | "custom" => {
            let b = base()?;
            Ok(join_openai_compatible_url(b, "models"))
        }
        _ => Err("Unknown AI provider.".to_string()),
    }
}

fn build_client() -> Result<Client, String> {
    Client::builder()
        .timeout(Duration::from_secs(12))
        .connect_timeout(Duration::from_secs(6))
        .redirect(Policy::limited(3))
        .user_agent(format!("AERO/{} (Windows)", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| "AERO could not prepare the network connection.".to_string())
}

fn provider_auth_error(name: &str) -> String {
    format!("Your API key was rejected by {name}. Check the key and try again.")
}

fn http_failure_message(provider: &str, name: &str, status: u16) -> String {
    match status {
        400 => format!("{name} rejected the request (HTTP 400). Check your API key and Base URL."),
        401 | 403 => provider_auth_error(name),
        404 => {
            if provider == "ollama" {
                "No OpenAI-compatible API was found at this Base URL. For Ollama use http://localhost:11434/v1.".to_string()
            } else if provider == "openai" || provider == "gemini" || provider == "anthropic" {
                format!("The {name} API endpoint could not be found (HTTP 404). The service may have changed; check for an AERO update.")
            } else {
                format!("The {name} endpoint was not found (HTTP 404). Check the Base URL.")
            }
        }
        408 => format!("{name} timed out waiting for the request. Try again shortly."),
        429 => format!("{name} is rate limiting requests. Try again in a moment."),
        500..=599 => format!("{name} is temporarily unavailable (HTTP {status}). Try again shortly."),
        _ => format!("{name} returned an unexpected response (HTTP {status})."),
    }
}

fn network_failure_message(provider: &str, name: &str, host: Option<&str>, error: &reqwest::Error) -> String {
    if error.is_timeout() {
        "The connection timed out after 12 seconds. Check your network and try again.".to_string()
    } else if error.is_connect() {
        if provider == "ollama" {
            "Could not reach Ollama. Make sure Ollama is running and that the Base URL and port are correct.".to_string()
        } else {
            match host {
                Some(h) => format!("Could not reach {name} at {h}. Check your network, VPN, and Base URL."),
                None => format!("Could not reach {name}. Check your network and Base URL."),
            }
        }
    } else if error.is_redirect() {
        format!("{name} returned too many redirects. Check the Base URL.")
    } else if error.is_body() || error.is_decode() {
        format!("{name} responded, but the reply could not be read. The Base URL may point to a different service.")
    } else {
        format!("The connection to {name} failed before a response arrived. Check your network and Base URL.")
    }
}

/// Validates and performs one live provider check. Never returns the key or
/// raw transport errors to the caller; errors are mapped to actionable copy.
pub async fn test_connection(request: &ConnectionRequest, resolved_key: Option<&str>) -> ConnectionResult {
    let Some(spec) = find(&request.provider) else {
        return ConnectionResult::failure("Unknown AI provider.");
    };
    let name = spec.display_name;

    if !is_known_model(spec, &request.model) {
        return ConnectionResult::failure(format!("The selected model is not available for {name}. Choose a model from the list."));
    }

    if spec.needs_base_url {
        let base = request.base_url.as_deref().map(str::trim).unwrap_or("");
        if base.is_empty() {
            return ConnectionResult::failure("Enter the provider Base URL.");
        }
        if !is_valid_http_url(base) {
            return ConnectionResult::failure("Enter a valid http(s) Base URL, for example https://api.example.com/v1.");
        }
    }

    let key = resolved_key.map(str::trim).filter(|k| !k.is_empty());
    if spec.needs_key {
        let Some(k) = key else {
            return ConnectionResult::failure(format!("Enter your API key for {name}."));
        };
        if k.chars().any(char::is_whitespace) {
            return ConnectionResult::failure("API keys cannot contain spaces.");
        }
        if k.len() > 8192 {
            return ConnectionResult::failure("That API key is too long. Paste the key issued by your provider.");
        }
    }

    let url = match endpoint_for(&request.provider, request.base_url.as_deref()) {
        Ok(url) => url,
        Err(message) => return ConnectionResult::failure(message),
    };
    let parsed = match Url::parse(&url) {
        Ok(u) => u,
        Err(_) => return ConnectionResult::failure("The provider endpoint URL could not be built. Check the Base URL."),
    };
    let host = parsed.host_str().map(str::to_string);
    let origin = parsed.origin().ascii_serialization();

    let client = match build_client() {
        Ok(c) => c,
        Err(message) => return ConnectionResult::failure(message),
    };

    let mut builder = client.get(parsed);
    match request.provider.as_str() {
        "openai" | "openrouter" | "nvidia" | "custom" => {
            if let Some(k) = key {
                builder = builder.bearer_auth(k);
            }
        }
        "gemini" => {
            if let Some(k) = key {
                builder = builder.header("x-goog-api-key", k);
            }
        }
        "anthropic" => {
            if let Some(k) = key {
                builder = builder
                    .header("x-api-key", k)
                    .header("anthropic-version", "2023-06-01");
            }
        }
        "ollama" => {}
        _ => {}
    }
    builder = builder.header("Accept", "application/json");

    let started = Instant::now();
    match builder.send().await {
        Ok(response) => {
            let latency_ms = started.elapsed().as_millis() as u64;
            let status = response.status().as_u16();
            if (200..300).contains(&status) {
                ConnectionResult {
                    ok: true,
                    message: "Connected".to_string(),
                    latency_ms: Some(latency_ms),
                }
            } else {
                ConnectionResult::failure(http_failure_message(&request.provider, name, status))
            }
        }
        Err(error) => {
            eprintln!(
                "[aero] connection test to {} failed: {}",
                origin,
                if error.is_timeout() {
                    "timeout"
                } else if error.is_connect() {
                    "connect"
                } else {
                    "transport"
                }
            );
            ConnectionResult::failure(network_failure_message(&request.provider, name, host.as_deref(), &error))
        }
    }
}
// ---------------------------------------------------------------------------
// Dynamic model discovery
// ---------------------------------------------------------------------------

/// Lists the models a provider currently offers. Only models the provider
/// itself reports as usable for chat appear as `chat`; real-time voice models
/// are reported as `realtime-voice` so the UI can label them correctly.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelListRequest {
    pub provider: String,
    /// Newly typed key, or `None` to use the saved credential.
    pub api_key: Option<String>,
    pub base_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub id: String,
    /// "chat" or "realtime-voice".
    pub category: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ModelListResult {
    pub ok: bool,
    pub models: Vec<ModelInfo>,
    pub message: String,
}

impl ModelListResult {
    fn failure(message: impl Into<String>) -> Self {
        Self { ok: false, models: Vec::new(), message: message.into() }
    }
}

fn models_endpoint(provider: &str, base_url: Option<&str>) -> Result<String, String> {
    let spec = find(provider).ok_or_else(|| "Unknown AI provider.".to_string())?;
    let base = || -> Result<&str, String> {
        let candidate = match base_url {
            Some(b) if !b.trim().is_empty() => b.trim(),
            _ => spec.default_base_url.unwrap_or(""),
        };
        if candidate.is_empty() {
            return Err("Enter the provider Base URL.".to_string());
        }
        if !is_valid_http_url(candidate) {
            return Err("Enter a valid http(s) Base URL.".to_string());
        }
        Ok(candidate)
    };

    match provider {
        "openai" => Ok(format!("{OPENAI_BASE}/models")),
        "gemini" => Ok("https://generativelanguage.googleapis.com/v1beta/models?pageSize=1000".to_string()),
        "anthropic" => Ok("https://api.anthropic.com/v1/models?limit=1000".to_string()),
        "openrouter" | "nvidia" | "ollama" | "custom" => Ok(join_openai_compatible_url(base()?, "models")),
        _ => Err("Unknown AI provider.".to_string()),
    }
}

/// Heuristic filter for plain OpenAI-compatible model lists, which carry no
/// capability metadata. Removes embedding, speech, image/video, moderation
/// and guard models so only chat-capable ids are offered.
fn is_non_chat_model_id(id: &str) -> bool {
    let m = id.to_ascii_lowercase();
    const BLOCKED: &[&str] = &[
        "embed", "tts", "whisper", "transcribe", "moderation", "dall-e", "sora", "rerank", "clip", "ocr", "guard",
        "audio", "realtime", "real-time", "image", "video", "search-preview", "computer-use", "codex-mini", "parse",
        "safety", "detector", "calibration",
    ];
    BLOCKED.iter().any(|pattern| m.contains(pattern))
}

fn openrouter_is_chat_model(item: &serde_json::Value, id: &str) -> bool {
    if is_realtime_voice_model(id) {
        return false;
    }
    let params: Vec<&str> = item
        .get("supported_parameters")
        .and_then(serde_json::Value::as_array)
        .map(|list| list.iter().filter_map(serde_json::Value::as_str).collect())
        .unwrap_or_default();
    let accepts_text_chat = params.iter().any(|p| {
        matches!(*p, "max_tokens" | "max_completion_tokens" | "temperature" | "tools" | "top_p")
    });
    let output_modalities: Vec<&str> = item
        .get("architecture")
        .and_then(|a| a.get("output_modalities"))
        .and_then(serde_json::Value::as_array)
        .map(|list| list.iter().filter_map(serde_json::Value::as_str).collect())
        .unwrap_or_default();
    let text_output = output_modalities.is_empty() || output_modalities.iter().any(|m| *m == "text");
    let audio_output = output_modalities.iter().any(|m| *m == "audio");
    accepts_text_chat && text_output && !audio_output
}

/// Pure parser over a provider's model-list response. Exposed for tests.
pub fn parse_model_list(provider: &str, spec: &ProviderSpec, body: &serde_json::Value) -> Vec<ModelInfo> {
    let mut out: Vec<ModelInfo> = Vec::new();
    // Fixed-host providers only display ids from the verified catalogue; their
    // APIs still confirm which of those are currently available.
    let closed_catalogue = !spec.needs_base_url;

    if provider == "gemini" {
        if let Some(items) = body.get("models").and_then(serde_json::Value::as_array) {
            for item in items {
                let raw = item.get("name").and_then(serde_json::Value::as_str).unwrap_or("");
                let id = raw.strip_prefix("models/").unwrap_or(raw);
                if id.is_empty() || !is_valid_model_id(id) {
                    continue;
                }
                let methods: Vec<&str> = item
                    .get("supportedGenerationMethods")
                    .and_then(serde_json::Value::as_array)
                    .map(|list| list.iter().filter_map(serde_json::Value::as_str).collect())
                    .unwrap_or_default();
                // Live API models (BidiGenerateContent only) are real-time
                // voice models, never normal generateContent chat models.
                let realtime = methods.iter().any(|m| m.eq_ignore_ascii_case("bidiGenerateContent"))
                    || is_realtime_voice_model(id);
                let chat = methods.iter().any(|m| m.eq_ignore_ascii_case("generateContent")) && !realtime;
                if closed_catalogue && !is_listed_model(spec, id) {
                    continue;
                }
                if realtime {
                    out.push(ModelInfo { id: id.to_string(), category: "realtime-voice".to_string() });
                } else if chat {
                    out.push(ModelInfo { id: id.to_string(), category: "chat".to_string() });
                }
            }
        }
    } else if let Some(items) = body.get("data").and_then(serde_json::Value::as_array) {
        for item in items {
            let Some(id) = item.get("id").and_then(serde_json::Value::as_str) else {
                continue;
            };
            // Skip OpenRouter routing variants such as `:batch` / `:free` and
            // hidden `~` aliases; keep Ollama's `name:tag` ids.
            if id.starts_with('~') || (provider != "ollama" && id.contains(':')) || !is_valid_model_id(id) {
                continue;
            }
            if closed_catalogue && !is_listed_model(spec, id) {
                continue;
            }
            let realtime = is_realtime_voice_model(id);
            // The generic/open catalogue never offers real-time voice models
            // (only Gemini's own verified catalogue exposes `gemini-4-live`).
            if realtime {
                continue;
            }
            let chat = match provider {
                "openrouter" => openrouter_is_chat_model(item, id),
                "anthropic" => true,
                _ => !is_non_chat_model_id(id),
            };
            if chat {
                out.push(ModelInfo { id: id.to_string(), category: "chat".to_string() });
            }
        }
    }

    out.sort_by(|a, b| a.id.cmp(&b.id));
    out.dedup_by(|a, b| a.id == b.id);
    out
}

/// Fetches the provider's live model list. The key is optional here because
/// OpenRouter's catalogue is public; every other provider validates it.
pub async fn list_models(request: &ModelListRequest, resolved_key: Option<&str>) -> ModelListResult {
    let Some(spec) = find(&request.provider) else {
        return ModelListResult::failure("Unknown AI provider.");
    };
    let name = spec.display_name;
    let key = resolved_key.map(str::trim).filter(|k| !k.is_empty());
    if spec.needs_key && key.is_none() && request.provider != "openrouter" {
        return ModelListResult::failure(format!("Enter your API key for {name} to refresh its model list."));
    }
    let url = match models_endpoint(&request.provider, request.base_url.as_deref()) {
        Ok(url) => url,
        Err(message) => return ModelListResult::failure(message),
    };
    let parsed = match Url::parse(&url) {
        Ok(url) => url,
        Err(_) => return ModelListResult::failure("The provider endpoint URL could not be built. Check the Base URL."),
    };
    let host = parsed.host_str().map(str::to_string);
    let client = match build_client() {
        Ok(client) => client,
        Err(message) => return ModelListResult::failure(message),
    };

    let mut builder = client.get(parsed).header("Accept", "application/json");
    match request.provider.as_str() {
        "openai" | "openrouter" | "nvidia" | "custom" => {
            if let Some(k) = key {
                builder = builder.bearer_auth(k);
            }
        }
        "gemini" => {
            if let Some(k) = key {
                builder = builder.header("x-goog-api-key", k);
            }
        }
        "anthropic" => {
            if let Some(k) = key {
                builder = builder.header("x-api-key", k).header("anthropic-version", "2023-06-01");
            }
        }
        _ => {}
    }

    match builder.send().await {
        Ok(response) => {
            let status = response.status().as_u16();
            let text = match response.text().await {
                Ok(text) => text,
                Err(_) => return ModelListResult::failure(format!("The model list from {name} could not be read. Try again.")),
            };
            if !(200..300).contains(&status) {
                return ModelListResult::failure(http_failure_message(&request.provider, name, status));
            }
            let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
                return ModelListResult::failure(format!("{name} returned a model list AERO could not read. Check the Base URL."));
            };
            let models = parse_model_list(&request.provider, spec, &json);
            if models.is_empty() {
                return ModelListResult {
                    ok: true,
                    models,
                    message: format!("{name} did not report any usable chat models. Showing the built-in verified list."),
                };
            }
            let chat_count = models.iter().filter(|m| m.category == "chat").count();
            ModelListResult {
                ok: true,
                message: format!("{chat_count} chat models reported by {name}."),
                models,
            }
        }
        Err(error) => ModelListResult::failure(network_failure_message(&request.provider, name, host.as_deref(), &error)),
    }
}

const GEMINI_API_BASE: &str = "https://generativelanguage.googleapis.com/v1beta";
const ANTHROPIC_MESSAGES_URL: &str = "https://api.anthropic.com/v1/messages";

/// Preamble given to the model for every launcher task. AERO does not pretend
/// to have touched the desktop when the conversation alone cannot do that.
#[cfg(test)]
const AERO_TASK_PREAMBLE: &str = "You are AERO, an intelligent assistant on the user's Windows desktop. Complete the user's request below as helpfully and accurately as you can. Reply with the finished result for the user, not your internal reasoning. Be concise and concrete. If the request needs something you cannot do from this conversation, say so plainly and give the user the exact next steps. Do not claim to have performed actions you did not perform.\n\nUser request:\n";

/// Preamble for the desktop agent loop. The model answers with one JSON tool
/// call or a short batch per turn; the Rust task runner executes it on the
/// real Windows desktop and feeds the outcome back until the model finishes.
const AERO_AGENT_PREAMBLE: &str = r#"You are AERO, an autonomous desktop assistant with REAL control of the user's Windows PC. You see the screen (a screenshot image is attached every turn when the provider supports vision), you receive the Windows UI Automation controls of the foreground window, and you act with the mouse, keyboard, apps and controls. NEVER say you cannot open apps or interact with the desktop. You perform actions by writing ONE short sentence in first person about what you see and what you are about to do (it is shown to the user in a bubble under AERO's cursor), then the JSON tool call. Example: I see Chrome's profile picker, so I'll choose the Muhammad profile.
{"tool":"click_element","name":"Muhammad"}

COORDINATES: click and scroll positions use a 0..1000 scale across the full screen: (0,0) is top-left, (1000,1000) is bottom-right. The UI Automation list gives each control's center on this same scale as @ (x,y).

Reply with your one-sentence thought followed by ONE JSON object per turn. Either one tool call, or a batch of up to 8 calls when they run in sequence without needing to look in between:
{"steps":[{"tool":"press_keys","keys":"ctrl+l"},{"tool":"type_text","text":"https://www.youtube.com/results?search_query=lofi+hip+hop"},{"tool":"press_keys","keys":"enter"},{"tool":"wait","seconds":2}]}

Tools:
{"tool":"open_app","app":"chrome"}  (file explorer, notepad, calculator, paint, settings, cmd, powershell, task manager, control panel, edge, chrome, word, excel, code)
{"tool":"open_path","path":"C:\\Users\\Name\\Downloads"}  (opens an existing folder or file)
{"tool":"list_dir","path":"C:\\Users\\Name\\Downloads"}  (lists real folder and file names)
{"tool":"open_url","url":"https://www.youtube.com"}
{"tool":"click","x":500,"y":320,"button":"left","clicks":1}  (x,y on 0..1000; button left or right; clicks 1 or 2)
{"tool":"click_element","name":"Muhammad","role":"button"}  (preferred when the UI Automation list shows the exact control; invokes it through Windows UI Automation or clicks its real center)
{"tool":"scroll","direction":"down","amount":3,"x":500,"y":500}  (x,y optional)
{"tool":"press_keys","keys":"ctrl+l"}  (combos such as ctrl+l, ctrl+a, win+e, alt+f4, alt+tab, enter, tab, esc, backspace, delete, arrows, f5)
{"tool":"type_text","text":"hello"}  (types into the focused window; do not put newlines in it)
{"tool":"wait","seconds":1}
{"tool":"finish","message":"Short description of what you did or what is now on screen."}

HOW TO WORK (important):
- Every turn you get a fresh screenshot (if vision is available), the foreground window title and its UI Automation controls. Use BOTH: the image shows layout; the controls list gives exact names and positions.
- NEVER open a new window when the page or app is already in front of you or the user says it is already open. If the user says "I have X opened up" or the current foreground window already shows what they mean, inspect and use THAT window directly with scroll, click_element and the UI Automation text. Opening Chrome or another window in this case is wrong and wastes the user's time.
- Keep going until the request is completely done. Do not stop after a few steps or say you stopped early. If there is a lot to read (for example a dashboard with totals), read the visible text, scroll, and read again, and only call finish once you have the actual answer or have completed every part of the request.
- Prefer click_element for a named control in the UI Automation list. Use click with 0..1000 coordinates when no named control matches or when using the image.
- Be fast: each reply should accomplish as much as safely possible with a batch of up to 8 calls, and finish as soon as the screen/title confirms success. Do not take extra steps after the goal is already visible. Searching a site is ONE batched turn, for example: {"steps":[{"tool":"press_keys","keys":"ctrl+l"},{"tool":"type_text","text":"https://www.youtube.com/results?search_query=YOUR+QUERY"},{"tool":"press_keys","keys":"enter"},{"tool":"wait","seconds":2}]}.
- Opening Chrome: {"tool":"open_app","app":"chrome"}. AERO opens a fresh Chrome window, tracks it as the task window and brings it to the foreground; another Chrome window the user already had open is NOT your window. If a profile picker appears, choose the requested profile with click_element (exact name) or click its tile. If Chrome goes straight to a New Tab or browsing window and the profile button/avatar label or UI Automation already shows the requested profile name, it is ALREADY selected: do NOT click the profile button and do NOT open the profile menu; go straight to searching. Only change profiles when the visible profile name is different.
- Searching YouTube (or any site) for a query: the fastest reliable route is a single batched turn: press_keys ctrl+l, type_text https://www.youtube.com/results?search_query=<query with + between words>, press_keys enter, wait 2 seconds. Then check the result. Do not click on the page while it is still loading; if the foreground title is still a URL or says loading, wait 2 more seconds and look again. If result videos or the results heading are visible, finish immediately. Alternatively click_element the site's search box, type_text the query, press_keys enter. Prefer the URL route over clicking random coordinates.
- After EVERY action you are told whether the screenshot or controls actually changed. If it says "No visible change was detected", NEVER repeat the same action. Switch strategy: use click_element with a UIA name, or use ctrl+l + URL + enter, or move the click to a control listed in the UIA snapshot.
- A repeated identical action after no visible change is blocked automatically. Use that feedback to change approach.
- If a page or app is still loading, {"tool":"wait","seconds":2} and look again. Use press_keys enter to submit searches, not a newline in type_text.
- If a tool reports ERROR, adapt; never repeat an identical failed call. Never claim success unless the verification screenshot/foreground title shows the result. For a question that needs no desktop action, finish with the answer.
- Writing a plain sentence with no JSON ends the task immediately; that text is shown to the user as your final answer. Only do that when you are finished and the answer is complete.
"#;
/// Absolute chat endpoint for a provider and model. Never includes secrets.
pub fn chat_endpoint(provider: &str, model: &str, base_url: Option<&str>) -> Result<String, String> {
    let spec = find(provider).ok_or_else(|| "Unknown AI provider.".to_string())?;
    let base = || -> Result<&str, String> {
        let candidate = match base_url {
            Some(b) => b.trim(),
            None => spec.default_base_url.unwrap_or(""),
        };
        if candidate.is_empty() {
            return Err("Enter the provider Base URL.".to_string());
        }
        if !is_valid_http_url(candidate) {
            return Err("Enter a valid http(s) Base URL.".to_string());
        }
        Ok(candidate)
    };

    match provider {
        "openai" => Ok(format!("{OPENAI_BASE}/chat/completions")),
        "openrouter" | "nvidia" | "ollama" | "custom" => {
            Ok(join_openai_compatible_url(base()?, "chat/completions"))
        }
        "anthropic" => Ok(ANTHROPIC_MESSAGES_URL.to_string()),
        "gemini" => {
            if is_realtime_voice_model(model) {
                return Err(format!("{model} is a real-time voice model and cannot run text tasks. Choose a chat model such as {}.", spec.models[0]));
            }
            if !is_known_model(spec, model) {
                return Err(format!("The selected model is not available for {}.", spec.display_name));
            }
            Ok(format!("{GEMINI_API_BASE}/models/{model}:generateContent"))
        }
        _ => Err("Unknown AI provider.".to_string()),
    }
}

fn build_chat_client() -> Result<Client, String> {
    shared_http_client()
}

/// One pooled HTTP client for every provider request. Reusing the TLS
/// connection between agent turns saves a full handshake on each turn, which
/// is a real speed gain when a task takes many turns.
static SHARED_CLIENT: std::sync::OnceLock<Client> = std::sync::OnceLock::new();

pub(crate) fn shared_http_client() -> Result<Client, String> {
    if let Some(client) = SHARED_CLIENT.get() {
        return Ok(client.clone());
    }
    let client = Client::builder()
        .timeout(Duration::from_secs(120))
        .connect_timeout(Duration::from_secs(8))
        .pool_idle_timeout(Duration::from_secs(90))
        .pool_max_idle_per_host(4)
        .tcp_keepalive(Duration::from_secs(45))
        .redirect(Policy::limited(3))
        .user_agent(format!("AERO/{} (Windows)", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| "AERO could not prepare the network connection.".to_string())?;
    let _ = SHARED_CLIENT.set(client.clone());
    Ok(client)
}

fn clean_detail(detail: &str, api_key: Option<&str>) -> String {
    let mut collapsed = detail.split_whitespace().collect::<Vec<_>>().join(" ");
    if let Some(key) = api_key.map(str::trim).filter(|k| k.len() >= 4) {
        if collapsed.contains(key) {
            collapsed = collapsed.replace(key, "***");
        }
    }
    if collapsed.chars().count() > 220 {
        let mut shortened: String = collapsed.chars().take(220).collect();
        shortened.push('…');
        shortened
    } else {
        collapsed
    }
}

fn provider_error_detail(body: &serde_json::Value, api_key: Option<&str>) -> Option<String> {
    let raw = body
        .get("error")
        .and_then(|e| {
            e.get("message")
                .and_then(|m| m.as_str())
                .or_else(|| e.as_str())
        })
        .or_else(|| body.get("message").and_then(|m| m.as_str()))?;
    let cleaned = clean_detail(raw, api_key);
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

fn chat_http_failure(provider: &str, name: &str, status: u16, detail: Option<&str>, api_key: Option<&str>) -> String {
    let detail = detail.map(|d| clean_detail(d, api_key)).filter(|d| !d.is_empty());
    match status {
        401 | 403 => format!("Your API key was rejected by {name}. Update it in AI Providers and try again."),
        404 => {
            if provider == "ollama" {
                "Ollama could not find that model or endpoint (HTTP 404). Check the model name and Base URL.".to_string()
            } else {
                match detail {
                    Some(d) => format!("{name} could not find the requested model or endpoint (HTTP 404): {d}"),
                    None => format!("{name} could not find the requested model or endpoint (HTTP 404). Check the model and Base URL in AI Providers."),
                }
            }
        }
        408 => format!("{name} timed out waiting for the request. Try again."),
        413 => format!("The task was too large for {name} to accept. Shorten it and try again."),
        429 => format!("{name} is rate limiting requests. Wait a moment and submit the task again."),
        400 | 422 => match detail {
            Some(d) => format!("{name} rejected the request: {d}"),
            None => format!("{name} rejected the request. Check the selected model and settings in AI Providers."),
        },
        500..=599 => match detail {
            Some(d) => format!("{name} is temporarily unavailable (HTTP {status}): {d}"),
            None => format!("{name} is temporarily unavailable (HTTP {status}). Try again shortly."),
        },
        _ => match detail {
            Some(d) => format!("{name} returned an unexpected response (HTTP {status}): {d}"),
            None => format!("{name} returned an unexpected response (HTTP {status})."),
        },
    }
}

fn chat_network_failure(provider: &str, name: &str, host: Option<&str>, error: &reqwest::Error) -> String {
    if error.is_timeout() {
        "The request timed out before the provider finished responding. Check your network and try again.".to_string()
    } else if error.is_connect() {
        if provider == "ollama" {
            "Could not reach Ollama. Make sure Ollama is running, then submit the task again.".to_string()
        } else {
            match host {
                Some(h) => format!("Could not reach {name} at {h}. Check your network, VPN, and Base URL."),
                None => format!("Could not reach {name}. Check your network and Base URL."),
            }
        }
    } else if error.is_redirect() {
        format!("{name} returned too many redirects. Check the Base URL.")
    } else {
        format!("The connection to {name} failed before a response arrived. Check your network and Base URL.")
    }
}

fn parse_openai_content(value: &serde_json::Value) -> Option<String> {
    let content = value.get("choices")?.get(0)?.get("message")?.get("content")?;
    if let Some(text) = content.as_str() {
        return Some(text.to_string());
    }
    // Some OpenAI-compatible gateways return content as typed parts.
    let parts = content.as_array()?;
    let joined = parts
        .iter()
        .filter_map(|part| part.get("text").and_then(|t| t.as_str()))
        .collect::<Vec<_>>()
        .join("");
    Some(joined)
}

fn parse_anthropic_content(value: &serde_json::Value) -> Option<String> {
    let parts = value.get("content")?.as_array()?;
    let joined = parts
        .iter()
        .filter(|part| part.get("type").and_then(|t| t.as_str()) == Some("text"))
        .filter_map(|part| part.get("text").and_then(|t| t.as_str()))
        .collect::<Vec<_>>()
        .join("");
    Some(joined)
}

fn parse_gemini_content(value: &serde_json::Value) -> Result<String, String> {
    if let Some(reason) = value
        .get("promptFeedback")
        .and_then(|feedback| feedback.get("blockReason"))
        .and_then(|reason| reason.as_str())
    {
        return Err(format!("Google Gemini blocked this request ({reason}). Try rephrasing the task."));
    }
    let candidate = value.get("candidates").and_then(|c| c.get(0));
    let Some(candidate) = candidate else {
        return Ok(String::new());
    };
    let joined = candidate
        .get("content")
        .and_then(|c| c.get("parts"))
        .and_then(|p| p.as_array())
        .map(|parts| {
            parts
                .iter()
                .filter_map(|part| part.get("text").and_then(|t| t.as_str()))
                .collect::<Vec<_>>()
                .join("")
        })
        .unwrap_or_default();
    Ok(joined)
}

/// Extracts the assistant text from a provider response body.
pub fn extract_chat_content(provider: &str, value: &serde_json::Value) -> Result<String, String> {
    match provider {
        "openai" | "openrouter" | "nvidia" | "ollama" | "custom" => {
            Ok(parse_openai_content(value).unwrap_or_default())
        }
        "anthropic" => Ok(parse_anthropic_content(value).unwrap_or_default()),
        "gemini" => parse_gemini_content(value),
        _ => Err("Unknown AI provider.".to_string()),
    }
}

/// Runs one real chat completion for the launcher's task runner. Errors are
/// actionable, user-facing messages with secrets scrubbed.
#[cfg(test)]
pub async fn complete_chat(
    provider: &str,
    model: &str,
    base_url: Option<&str>,
    api_key: Option<&str>,
    prompt: &str,
) -> Result<String, String> {
    complete_chat_inner(provider, model, base_url, api_key, prompt, AERO_TASK_PREAMBLE, None).await
}

/// One turn of the desktop agent loop for a signed-in subscription (Claude
/// Pro/Max or ChatGPT/Codex). The request format matches the official CLI.
pub async fn complete_agent_turn_subscription(
    provider: &str,
    model: &str,
    prompt: &str,
    image_data_url: Option<&str>,
) -> Result<String, String> {
    if is_realtime_voice_model(model) {
        return Err(format!("{model} is a real-time voice model and cannot run text tasks. Choose a chat model in AI Providers."));
    }
    if !is_valid_model_id(model) {
        return Err("Choose a chat model that your subscription offers in AI Providers.".to_string());
    }
    crate::subscriptions::complete(provider, model, AERO_AGENT_PREAMBLE, prompt, image_data_url).await
}

/// One turn of the desktop agent loop: the model receives the tool manual,
/// a screenshot (when supplied as an image data URL) and answers with a JSON
/// tool call (or a plain answer when no JSON is returned).
pub async fn complete_agent_turn(
    provider: &str,
    model: &str,
    base_url: Option<&str>,
    api_key: Option<&str>,
    prompt: &str,
    image_data_url: Option<&str>,
) -> Result<String, String> {
    complete_chat_inner(
        provider,
        model,
        base_url,
        api_key,
        prompt,
        AERO_AGENT_PREAMBLE,
        image_data_url,
    )
    .await
}

/// Splits `data:image/jpeg;base64,...` into (mime, base64). Returns None for
/// anything that is not a base64 image data URL.
fn split_image_data_url(url: &str) -> Option<(&str, &str)> {
    let rest = url.strip_prefix("data:")?;
    let (meta, data) = rest.split_once(',')?;
    let mime = meta.strip_suffix(";base64")?;
    if !mime.starts_with("image/") || data.is_empty() {
        return None;
    }
    Some((mime, data))
}

async fn complete_chat_inner(
    provider: &str,
    model: &str,
    base_url: Option<&str>,
    api_key: Option<&str>,
    prompt: &str,
    preamble: &str,
    image_data_url: Option<&str>,
) -> Result<String, String> {
    let spec = find(provider).ok_or_else(|| "Unknown AI provider.".to_string())?;
    let name = spec.display_name;
    let prompt = prompt.trim();
    if prompt.is_empty() {
        return Err("Enter a task for AERO first.".to_string());
    }
    if prompt.chars().count() > 20_000 {
        return Err("That task is too long. Shorten it to 20,000 characters or fewer.".to_string());
    }
    if is_realtime_voice_model(model) {
        return Err(format!(
            "{model} is a real-time voice model and cannot run text tasks. Choose a chat model such as {} in AI Providers.",
            spec.models[0]
        ));
    }
    if !accepts_model(spec, model) {
        return Err(format!("The selected model is not available for {name}. Choose a model in AI Providers."));
    }
    let key = api_key.map(str::trim).filter(|k| !k.is_empty());
    if spec.needs_key && key.is_none() {
        return Err(format!("No API key is saved for {name}. Update it in AI Providers and try again."));
    }

    let url = chat_endpoint(provider, model, base_url)?;
    let parsed = Url::parse(&url).map_err(|_| "The provider endpoint URL could not be built. Check the Base URL.".to_string())?;
    let host = parsed.host_str().map(str::to_string);
    let client = build_chat_client()?;
    let content = prompt.to_string();
    let image = image_data_url.and_then(split_image_data_url);

    let mut builder = match provider {
        "openai" | "openrouter" | "nvidia" | "custom" => {
            // Static instructions go in a system message so providers with
            // automatic prompt caching (OpenAI, OpenRouter, NVIDIA) reuse the
            // same prefix on every turn instead of reprocessing it.
            let message_content = match (image, image_data_url) {
                (Some(_), Some(url)) => serde_json::json!([
                    { "type": "text", "text": content },
                    { "type": "image_url", "image_url": { "url": url } }
                ]),
                _ => serde_json::json!(content),
            };
            let body = serde_json::json!({
                "model": model,
                "messages": [
                    { "role": "system", "content": preamble },
                    { "role": "user", "content": message_content }
                ]
            });
            let mut req = client.post(parsed.clone()).json(&body);
            if let Some(k) = key {
                req = req.bearer_auth(k);
            }
            req
        }
        "ollama" => {
            // Local Ollama chat stays text-only; the observation text guides it.
            let body = serde_json::json!({
                "model": model,
                "messages": [
                    { "role": "system", "content": preamble },
                    { "role": "user", "content": content }
                ]
            });
            client.post(parsed.clone()).json(&body)
        }
        "anthropic" => {
            let message_content = match image {
                Some((mime, data)) => serde_json::json!([
                    { "type": "image", "source": { "type": "base64", "media_type": mime, "data": data } },
                    { "type": "text", "text": content }
                ]),
                None => serde_json::json!(content),
            };
            let body = serde_json::json!({
                "model": model,
                "max_tokens": 2048,
                "system": [
                    { "type": "text", "text": preamble, "cache_control": { "type": "ephemeral" } }
                ],
                "messages": [{ "role": "user", "content": message_content }]
            });
            client
                .post(parsed.clone())
                .header("x-api-key", key.unwrap_or(""))
                .header("anthropic-version", "2023-06-01")
                .json(&body)
        }
        "gemini" => {
            let parts = match image {
                Some((mime, data)) => serde_json::json!([
                    { "inline_data": { "mime_type": mime, "data": data } },
                    { "text": content }
                ]),
                None => serde_json::json!([{ "text": content }]),
            };
            let body = serde_json::json!({
                "systemInstruction": { "parts": [{ "text": preamble }] },
                "contents": [{ "role": "user", "parts": parts }]
            });
            client
                .post(parsed.clone())
                .header("x-goog-api-key", key.unwrap_or(""))
                .json(&body)
        }
        _ => return Err("Unknown AI provider.".to_string()),
    };
    builder = builder.header("Accept", "application/json");

    let response = builder
        .send()
        .await
        .map_err(|error| chat_network_failure(provider, name, host.as_deref(), &error))?;
    let status = response.status().as_u16();
    let body_text = response.text().await.map_err(|_| {
        format!("The response from {name} was interrupted before it finished. Submit the task again.")
    })?;
    let json: serde_json::Value = serde_json::from_str(&body_text)
        .map_err(|_| format!("{name} returned a response AERO could not read. Check the Base URL points to the right API."))?;

    if !(200..300).contains(&status) {
        let detail = provider_error_detail(&json, key);
        return Err(chat_http_failure(provider, name, status, detail.as_deref(), key));
    }

    let text = extract_chat_content(provider, &json)?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(format!("{name} returned an empty response. Try again, or choose another model in AI Providers."));
    }
    Ok(trimmed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;
    use std::thread;

    fn request(provider: &str, base_url: Option<&str>) -> ConnectionRequest {
        let spec = find(provider).unwrap();
        ConnectionRequest {
            provider: provider.to_string(),
            api_key: None,
            model: spec.models[0].to_string(),
            base_url: base_url.map(str::to_string),
        }
    }

    /// Starts a one-shot HTTP server and returns (base_url, captured_request_rx).
    fn one_shot_server(status_line: &'static str) -> (String, mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 8192];
            let mut raw = Vec::new();
            // Read until the end of headers (the test requests have no body).
            loop {
                match stream.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        raw.extend_from_slice(&buf[..n]);
                        if raw.windows(4).any(|w| w == b"\r\n\r\n") {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
            let text = String::from_utf8_lossy(&raw).to_string();
            let _ = tx.send(text);
            let body = if status_line.starts_with("HTTP/1.1 200") {
                r#"{"object":"list","data":[]}"#
            } else {
                r#"{"error":{"message":"test failure"}}"#
            };
            let response = format!(
                "{status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        });
        (format!("http://127.0.0.1:{port}"), rx)
    }

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap()
    }

    #[test]
    fn catalogue_matches_stitch_provider_list_and_models() {
        assert_eq!(ids(), vec!["openai", "gemini", "anthropic", "openrouter", "nvidia", "ollama", "custom"]);
        for spec in PROVIDERS {
            assert!(!spec.models.is_empty());
            assert!(spec.needs_base_url == spec.default_base_url.is_some());
            assert!(spec.needs_key != (spec.id == "ollama"));
        }
        assert!(find("nope").is_none());
        assert!(find("OpenAI").is_none(), "provider ids are case-sensitive");
    }

    #[test]
    fn verified_default_models_and_alternatives_are_listed() {
        assert_eq!(
            find("openai").unwrap().models,
            &["gpt-6.3-astra", "gpt-6.2-sol", "gpt-6.1-terra", "gpt-6-luna"]
        );
        assert_eq!(
            find("gemini").unwrap().models,
            &["gemini-4-neon", "gemini-4-hydrogen", "gemini-4-argon", "gemini-4-live"]
        );
        assert_eq!(
            find("anthropic").unwrap().models,
            &["claude-sonnet-5-5", "claude-opus-5-5", "claude-fable-5-2", "claude-haiku-5-5"]
        );
        let openrouter = find("openrouter").unwrap();
        assert_eq!(openrouter.models[0], "openrouter/auto");
        for id in [
            "openai/gpt-6.3-astra",
            "google/gemini-4-neon",
            "anthropic/claude-sonnet-5.5",
            "anthropic/claude-fable-5.2",
            "anthropic/claude-haiku-5.5",
            "nvidia/nemotron-3.5-super-vl",
            "qwen/qwen4-35b-a3b",
            "deepseek/deepseek-v4.1-flash-1214",
        ] {
            assert!(openrouter.models.contains(&id), "OpenRouter should list {id}");
        }
        assert!(!openrouter.models.contains(&"google/gemini-4-live"), "gemini-4-live is not offered on OpenRouter");
        assert_eq!(find("nvidia").unwrap().models, &["nvidia/nemotron-3.5-super-vl-120b-a12b"]);
        assert_eq!(
            find("ollama").unwrap().models,
            &["qwen4", "glm-5.3", "glm-5.3-flash", "deepseek-v4.1-flash"]
        );
    }

    #[test]
    fn gemini_live_is_a_realtime_voice_model_and_never_a_chat_default() {
        let gemini = find("gemini").unwrap();
        assert!(is_realtime_voice_model("gemini-4-live"));
        assert!(!accepts_model(gemini, "gemini-4-live"));
        assert!(accepts_model(gemini, "gemini-4-neon"));
        assert!(is_known_model(gemini, "gemini-4-live"), "discoverable, but not usable for tasks");
        assert_ne!(gemini.models[0], "gemini-4-live");
        assert!(chat_endpoint("gemini", "gemini-4-live", None).is_err());
        assert!(chat_endpoint("gemini", "gemini-4-neon", None)
            .unwrap()
            .ends_with("/models/gemini-4-neon:generateContent"));
    }

    #[test]
    fn legacy_models_remain_accepted_but_new_unknown_ids_stay_rejected() {
        let openai = find("openai").unwrap();
        assert!(accepts_model(openai, "gpt-4.1"));
        assert!(accepts_model(openai, "o3-mini"));
        assert!(!accepts_model(openai, "gpt-7-made-up"));
        assert!(!accepts_model(openai, "gemini-4-neon"));

        let gemini = find("gemini").unwrap();
        assert!(accepts_model(gemini, "gemini-2.5-pro"));
        assert!(!accepts_model(gemini, "gemini-9-unknown"));

        let anthropic = find("anthropic").unwrap();
        assert!(accepts_model(anthropic, "claude-sonnet-4"));
        assert!(accepts_model(anthropic, "claude-sonnet-5-5"));
        assert!(!accepts_model(anthropic, "claude-made-up"));

        // Providers with their own endpoint may use chat ids returned by their API.
        assert!(accepts_model(find("openrouter").unwrap(), "x-ai/grok-future"));
        assert!(accepts_model(find("ollama").unwrap(), "qwen4:latest"));
        assert!(accepts_model(find("custom").unwrap(), "my-gateway/chat-1"));
        assert!(!accepts_model(find("custom").unwrap(), "my-realtime-voice"));
        assert!(!accepts_model(find("custom").unwrap(), "bad model id"));
        assert!(!accepts_model(find("ollama").unwrap(), "qwen4:latest:bad"));
    }

    #[test]
    fn parse_gemini_model_list_separates_live_voice_from_chat_models() {
        let gemini = find("gemini").unwrap();
        let body = serde_json::json!({
            "models": [
                { "name": "models/gemini-4-neon", "supportedGenerationMethods": ["generateContent", "countTokens"] },
                { "name": "models/gemini-4-hydrogen", "supportedGenerationMethods": ["generateContent"] },
                { "name": "models/gemini-4-live", "supportedGenerationMethods": ["bidiGenerateContent"] },
                { "name": "models/gemini-4-live-translate", "supportedGenerationMethods": ["bidiGenerateContent"] },
                { "name": "models/gemini-embedding-9", "supportedGenerationMethods": ["embedContent"] },
                { "name": "models/gemini-9-unreleased", "supportedGenerationMethods": ["generateContent"] }
            ]
        });
        let parsed = parse_model_list("gemini", gemini, &body);
        assert_eq!(
            parsed,
            vec![
                ModelInfo { id: "gemini-4-hydrogen".into(), category: "chat".into() },
                ModelInfo { id: "gemini-4-live".into(), category: "realtime-voice".into() },
                ModelInfo { id: "gemini-4-neon".into(), category: "chat".into() },
            ]
        );
    }

    #[test]
    fn parse_compatible_model_list_filters_unusable_models() {
        let custom = find("custom").unwrap();
        let body = serde_json::json!({
            "object": "list",
            "data": [
                { "id": "chat-fast" },
                { "id": "text-embedding-9" },
                { "id": "whisper-large" },
                { "id": "tts-9-hd" },
                { "id": "dall-e-9" },
                { "id": "gpt-live-realtime" },
                { "id": "chat-fast" }
            ]
        });
        let parsed = parse_model_list("custom", custom, &body);
        assert_eq!(parsed, vec![ModelInfo { id: "chat-fast".into(), category: "chat".into() }]);

        let ollama = find("ollama").unwrap();
        let tags = serde_json::json!({ "data": [ { "id": "qwen4:latest" }, { "id": "nomic-embed-text:latest" } ] });
        assert_eq!(
            parse_model_list("ollama", ollama, &tags),
            vec![ModelInfo { id: "qwen4:latest".into(), category: "chat".into() }]
        );
    }

    #[test]
    fn parse_openrouter_model_list_uses_capability_metadata() {
        let openrouter = find("openrouter").unwrap();
        let body = serde_json::json!({
            "data": [
                { "id": "openai/gpt-6.3-astra", "architecture": { "output_modalities": ["text"] }, "supported_parameters": ["max_tokens", "tools"] },
                { "id": "openai/gpt-6.3-astra:batch", "architecture": { "output_modalities": ["text"] }, "supported_parameters": ["max_tokens"] },
                { "id": "openai/gpt-image-9", "architecture": { "output_modalities": ["image"] }, "supported_parameters": ["max_tokens"] },
                { "id": "acme/no-chat-params", "architecture": { "output_modalities": ["text"] }, "supported_parameters": ["seed"] },
                { "id": "~hidden/alias", "architecture": { "output_modalities": ["text"] }, "supported_parameters": ["max_tokens"] },
                { "id": "acme/voice-live", "architecture": { "output_modalities": ["audio"] }, "supported_parameters": ["max_tokens"] }
            ]
        });
        let parsed = parse_model_list("openrouter", openrouter, &body);
        assert_eq!(
            parsed,
            vec![ModelInfo { id: "openai/gpt-6.3-astra".into(), category: "chat".into() }]
        );
    }

    #[test]
    fn endpoint_for_builtin_providers_is_static_and_secret_free() {
        assert_eq!(endpoint_for("openai", None).unwrap(), "https://api.openai.com/v1/models");
        assert_eq!(
            endpoint_for("gemini", None).unwrap(),
            "https://generativelanguage.googleapis.com/v1beta/models?pageSize=1"
        );
        assert_eq!(endpoint_for("anthropic", None).unwrap(), "https://api.anthropic.com/v1/models?limit=1");
        // OpenRouter's default host uses the authenticated /key check.
        assert_eq!(endpoint_for("openrouter", None).unwrap(), "https://openrouter.ai/api/v1/key");
        assert_eq!(
            endpoint_for("openrouter", Some("https://openrouter.ai/api/v1/")).unwrap(),
            "https://openrouter.ai/api/v1/key"
        );
    }

    #[test]
    fn endpoint_for_compatible_providers_respects_base_url() {
        assert_eq!(
            endpoint_for("nvidia", None).unwrap(),
            "https://integrate.api.nvidia.com/v1/models"
        );
        assert_eq!(
            endpoint_for("ollama", None).unwrap(),
            "http://localhost:11434/v1/models"
        );
        assert_eq!(
            endpoint_for("custom", Some("https://gateway.example.com/v1")).unwrap(),
            "https://gateway.example.com/v1/models"
        );
        assert_eq!(
            endpoint_for("custom", Some("https://gateway.example.com/")).unwrap(),
            "https://gateway.example.com/v1/models"
        );
        assert_eq!(
            endpoint_for("openrouter", Some("https://my-proxy.example.com/v1")).unwrap(),
            "https://my-proxy.example.com/v1/models"
        );
    }

    #[test]
    fn endpoint_for_rejects_bad_base_urls() {
        for bad in ["", "   ", "ftp://example.com/v1", "not a url", "http://user:pass@example.com/v1", "file:///C:/x"] {
            assert!(endpoint_for("custom", Some(bad)).is_err(), "expected rejection for {bad:?}");
        }
    }

    #[test]
    fn http_url_validation() {
        assert!(is_valid_http_url("https://api.openai.com/v1"));
        assert!(is_valid_http_url("http://localhost:11434/v1"));
        assert!(!is_valid_http_url("javascript:alert(1)"));
        assert!(!is_valid_http_url("https://exa mple.com/v1"));
        assert!(!is_valid_http_url("https://user@example.com/v1"));
        assert!(!is_valid_http_url(""));
    }

    #[test]
    fn rejects_unknown_provider_and_mismatched_model() {
        let rt = runtime();
        let unknown = rt.block_on(test_connection(
            &ConnectionRequest {
                provider: "mystery".into(),
                api_key: None,
                model: "x".into(),
                base_url: None,
            },
            Some("key"),
        ));
        assert!(!unknown.ok);
        assert!(unknown.message.contains("Unknown AI provider"));

        let mut bad_model = request("openai", None);
        bad_model.model = "gemini-2.5-pro".into();
        let result = rt.block_on(test_connection(&bad_model, Some("sk-test")));
        assert!(!result.ok);
        assert!(result.message.contains("not available for OpenAI"));
    }

    #[test]
    fn rejects_missing_or_malformed_keys_before_any_network_call() {
        let rt = runtime();
        let missing = rt.block_on(test_connection(&request("openai", None), None));
        assert!(!missing.ok);
        assert!(missing.message.contains("Enter your API key for OpenAI"));

        let spaced = rt.block_on(test_connection(&request("openai", None), Some("sk bad key")));
        assert!(!spaced.ok);
        assert!(spaced.message.contains("cannot contain spaces"));

        let blank = rt.block_on(test_connection(&request("openai", None), Some("   ")));
        assert!(!blank.ok);
    }

    #[test]
    fn rejects_invalid_base_url_before_network() {
        let rt = runtime();
        let result = rt.block_on(test_connection(&request("custom", Some("not-a-url")), Some("token")));
        assert!(!result.ok);
        assert!(result.message.contains("valid http(s) Base URL"));
    }

    #[test]
    fn custom_provider_success_sends_bearer_token_and_measures_latency() {
        let (base, rx) = one_shot_server("HTTP/1.1 200 OK");
        let rt = runtime();
        let result = rt.block_on(test_connection(&request("custom", Some(&base)), Some("token-abc-123")));
        assert!(result.ok, "unexpected failure: {}", result.message);
        assert_eq!(result.message, "Connected");
        assert!(result.latency_ms.is_some());

        let raw = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let lower = raw.to_ascii_lowercase();
        assert!(raw.starts_with("GET /v1/models HTTP/1.1"), "raw request: {raw}");
        assert!(lower.contains("authorization: bearer token-abc-123"), "raw request: {raw}");
        assert!(lower.contains("accept: application/json"));
        assert!(!raw.contains("x-api-key"));
    }

    #[test]
    fn rejected_key_maps_to_actionable_401_message() {
        let (base, rx) = one_shot_server("HTTP/1.1 401 Unauthorized");
        let rt = runtime();
        let result = rt.block_on(test_connection(&request("custom", Some(&base)), Some("bad-key")));
        assert!(!result.ok);
        assert_eq!(result.message, "Your API key was rejected by Custom provider. Check the key and try again.");
        let raw = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(raw.to_ascii_lowercase().contains("authorization: bearer bad-key"));
    }

    #[test]
    fn ollama_check_needs_no_key_and_uses_models_endpoint() {
        let (base, rx) = one_shot_server("HTTP/1.1 200 OK");
        let rt = runtime();
        let result = rt.block_on(test_connection(&request("ollama", Some(&base)), None));
        assert!(result.ok, "unexpected failure: {}", result.message);
        let raw = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(raw.starts_with("GET /v1/models HTTP/1.1"));
        assert!(!raw.to_ascii_lowercase().contains("authorization:"));
    }

    #[test]
    fn http_error_status_copy() {
        assert!(http_failure_message("openai", "OpenAI", 401).contains("rejected by OpenAI"));
        assert!(http_failure_message("openai", "OpenAI", 403).contains("rejected by OpenAI"));
        assert!(http_failure_message("custom", "Custom provider", 404).contains("Check the Base URL"));
        assert!(http_failure_message("ollama", "Ollama", 404).contains("http://localhost:11434/v1"));
        assert!(http_failure_message("openai", "OpenAI", 429).contains("rate limiting"));
        assert!(http_failure_message("openai", "OpenAI", 503).contains("temporarily unavailable (HTTP 503)"));
        assert!(http_failure_message("gemini", "Google Gemini", 400).contains("Check your API key and Base URL"));
        assert!(http_failure_message("anthropic", "Anthropic", 418).contains("unexpected response (HTTP 418)"));
    }

    #[test]
    fn connection_refused_maps_to_actionable_copy() {
        // Bind and immediately drop a listener to get a port that refuses connections.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let base = format!("http://127.0.0.1:{port}");
        let rt = runtime();
        let result = rt.block_on(test_connection(&request("ollama", Some(&base)), None));
        assert!(!result.ok);
        assert!(result.message.contains("Could not reach Ollama"), "message: {}", result.message);
        assert!(result.message.contains("running"));
    }

    fn one_shot_reply(status_line: &'static str, body: &'static str) -> (String, mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 16384];
            let mut raw = Vec::new();
            loop {
                match stream.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        raw.extend_from_slice(&buf[..n]);
                        // Wait for headers and the JSON body announced by Content-Length.
                        let text = String::from_utf8_lossy(&raw);
                        if let Some(idx) = text.find("\r\n\r\n") {
                            let headers = &text[..idx];
                            let length = headers
                                .lines()
                                .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0)))
                                .unwrap_or(0);
                            if raw.len() >= idx + 4 + length {
                                break;
                            }
                        }
                    }
                    Err(_) => break,
                }
            }
            let _ = tx.send(String::from_utf8_lossy(&raw).to_string());
            let response = format!(
                "{status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        });
        (format!("http://127.0.0.1:{port}"), rx)
    }

    #[test]
    fn chat_endpoints_cover_every_provider_shape() {
        assert_eq!(chat_endpoint("openai", "gpt-4.1", None).unwrap(), "https://api.openai.com/v1/chat/completions");
        assert_eq!(
            chat_endpoint("openrouter", "openai/gpt-4.1", None).unwrap(),
            "https://openrouter.ai/api/v1/chat/completions"
        );
        assert_eq!(
            chat_endpoint("nvidia", "meta/llama-3.3-70b-instruct", None).unwrap(),
            "https://integrate.api.nvidia.com/v1/chat/completions"
        );
        assert_eq!(
            chat_endpoint("ollama", "qwen2.5:14b", None).unwrap(),
            "http://localhost:11434/v1/chat/completions"
        );
        assert_eq!(
            chat_endpoint("custom", "custom-model", Some("https://gateway.example.com/v1/")).unwrap(),
            "https://gateway.example.com/v1/chat/completions"
        );
        assert_eq!(chat_endpoint("anthropic", "claude-sonnet-4", None).unwrap(), "https://api.anthropic.com/v1/messages");
        assert_eq!(
            chat_endpoint("gemini", "gemini-2.5-flash", None).unwrap(),
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:generateContent"
        );
        assert!(chat_endpoint("gemini", "gpt-4.1", None).is_err());
        assert!(chat_endpoint("mystery", "x", None).is_err());
        assert!(chat_endpoint("custom", "custom-model", Some("ftp://x")).is_err());
    }

    #[test]
    fn chat_response_parsers_handle_each_provider_format() {
        let openai = serde_json::json!({"choices":[{"message":{"role":"assistant","content":"Hello from GPT"}}]});
        assert_eq!(extract_chat_content("openai", &openai).unwrap(), "Hello from GPT");
        let parts = serde_json::json!({"choices":[{"message":{"content":[{"type":"text","text":"Part A "},{"type":"text","text":"Part B"}]}}]});
        assert_eq!(extract_chat_content("openrouter", &parts).unwrap(), "Part A Part B");

        let anthropic = serde_json::json!({"content":[{"type":"text","text":"Claude says hi"},{"type":"tool_use","id":"x"}]});
        assert_eq!(extract_chat_content("anthropic", &anthropic).unwrap(), "Claude says hi");

        let gemini = serde_json::json!({"candidates":[{"content":{"parts":[{"text":"Gemini "},{"text":"answer"}]}}]});
        assert_eq!(extract_chat_content("gemini", &gemini).unwrap(), "Gemini answer");
        let blocked = serde_json::json!({"promptFeedback":{"blockReason":"SAFETY"}});
        assert!(extract_chat_content("gemini", &blocked).unwrap_err().contains("blocked this request (SAFETY)"));

        let empty = serde_json::json!({"choices":[]});
        assert_eq!(extract_chat_content("openai", &empty).unwrap(), "");
    }

    #[test]
    fn complete_chat_posts_prompt_and_returns_assistant_text() {
        let (base, rx) = one_shot_reply(
            "HTTP/1.1 200 OK",
            r#"{"choices":[{"message":{"role":"assistant","content":"  Sorted 12 files into folders.  "}}]}"#,
        );
        let rt = runtime();
        let result = rt.block_on(complete_chat("custom", "custom-model", Some(&base), Some("secret-key-42"), "Organize my files"));
        assert_eq!(result.unwrap(), "Sorted 12 files into folders.");
        let raw = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(raw.starts_with("POST /v1/chat/completions HTTP/1.1"), "raw: {raw}");
        let lower = raw.to_ascii_lowercase();
        assert!(lower.contains("authorization: bearer secret-key-42"));
        assert!(raw.contains("Organize my files"));
        assert!(raw.contains("\"model\":\"custom-model\""));
    }

    #[test]
    fn complete_chat_maps_errors_and_redacts_the_key() {
        let (base, _rx) = one_shot_reply(
            "HTTP/1.1 401 Unauthorized",
            r#"{"error":{"message":"Incorrect API key provided: secret-key-42"}}"#,
        );
        let rt = runtime();
        let rejected = rt.block_on(complete_chat("custom", "custom-model", Some(&base), Some("secret-key-42"), "Do it"));
        assert!(rejected.unwrap_err().contains("API key was rejected by Custom provider"));

        let (base, _rx) = one_shot_reply(
            "HTTP/1.1 400 Bad Request",
            r#"{"error":{"message":"model not found for secret-key-42"}}"#,
        );
        let bad = rt.block_on(complete_chat("custom", "custom-model", Some(&base), Some("secret-key-42"), "Do it"));
        let message = bad.unwrap_err();
        assert!(message.contains("rejected the request: model not found for ***"), "message: {message}");
        assert!(!message.contains("secret-key-42"), "key leaked in error: {message}");

        let (base, _rx) = one_shot_reply("HTTP/1.1 200 OK", r#"{"choices":[]}"#);
        let empty = rt.block_on(complete_chat("custom", "custom-model", Some(&base), Some("secret-key-42"), "Do it"));
        assert!(empty.unwrap_err().contains("returned an empty response"));

        let (base, _rx) = one_shot_reply("HTTP/1.1 200 OK", "not json");
        let garbled = rt.block_on(complete_chat("custom", "custom-model", Some(&base), Some("secret-key-42"), "Do it"));
        assert!(garbled.unwrap_err().contains("could not read"));
    }

    #[test]
    fn complete_chat_validates_before_network() {
        let rt = runtime();
        let missing_key = rt.block_on(complete_chat("openai", "gpt-4.1", None, None, "Hello"));
        assert!(missing_key.unwrap_err().contains("No API key is saved for OpenAI"));
        let empty_prompt = rt.block_on(complete_chat("ollama", "qwen2.5:14b", None, None, "   "));
        assert!(empty_prompt.unwrap_err().contains("Enter a task"));
        let bad_model = rt.block_on(complete_chat("openai", "gpt-99", None, Some("sk-x"), "Hello"));
        assert!(bad_model.unwrap_err().contains("not available for OpenAI"));
    }
}
