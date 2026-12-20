//! Subscription sign-in for providers the user already pays for.
//!
//! AERO can use a Claude Pro/Max subscription for the Anthropic provider and a
//! ChatGPT Plus/Pro (Codex) subscription for the OpenAI provider, instead of a
//! pay-as-you-go API key. Both use the same public OAuth PKCE flow as the
//! official Claude Code and Codex command-line tools:
//!
//!   1. AERO opens the provider's sign-in page in the default browser.
//!   2. A short-lived local server receives the one-time code on loopback.
//!   3. AERO exchanges it for access + refresh tokens and keeps them in the
//!      user's private app-data folder (`%APPDATA%\com.aero.desktop`).
//!   4. Tokens are refreshed automatically before they expire.
//!
//! Requests are made directly from Rust, exactly like the CLI tools, so the
//! user's subscription is used without any extra software or API key.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine;
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use uuid::Uuid;

const CREDENTIALS_FILE: &str = "subscriptions.json";
const REFRESH_MARGIN_MS: u64 = 90_000;

// Claude Code public OAuth client (same values the official CLI uses).
const CLAUDE_CLIENT_ID: &str = "9d1c250a-e61b-44d9-88ed-5944d1962f5e";
const CLAUDE_AUTHORIZE_URL: &str = "https://claude.com/cai/oauth/authorize";
const CLAUDE_TOKEN_URL: &str = "https://platform.claude.com/v1/oauth/token";
const CLAUDE_SCOPES: &str = "user:file_upload user:inference user:mcp_servers user:profile user:sessions:claude_code";
const CLAUDE_MODELS_URL: &str = "https://api.anthropic.com/v1/models?limit=100";
const CLAUDE_MESSAGES_URL: &str = "https://api.anthropic.com/v1/messages";
const CLAUDE_BETA_HEADER: &str = "oauth-2025-04-20,claude-code-20250219";
const CLAUDE_USER_AGENT: &str = "claude-cli/2.1.233 (external, cli)";

// Codex CLI public OAuth client (same values the official CLI uses).
const CODEX_CLIENT_ID: &str = "app_EMoamEEZ73f0CkXaXp7hrann";
const CODEX_AUTHORIZE_URL: &str = "https://auth.openai.com/oauth/authorize";
const CODEX_TOKEN_URL: &str = "https://auth.openai.com/oauth/token";
const CODEX_REDIRECT_PORT: u16 = 1455;
const CODEX_REDIRECT_URI: &str = "http://localhost:1455/auth/callback";
const CODEX_SCOPE: &str = "openid profile email offline_access";
const CODEX_BASE: &str = "https://chatgpt.com/backend-api/codex";
const CODEX_CLIENT_VERSION: &str = "0.173.0";
const CODEX_ORIGINATOR: &str = "codex_cli_rs";
const CODEX_USER_AGENT: &str = "codex_cli_rs/0.173.0 (Windows 10.0.26200; x86_64) aero";

/// Stored subscription credential. Kept in a per-user file in APPDATA, the
/// same way the official Codex and Claude Code tools keep their sign-ins.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionCredential {
    pub kind: String,
    pub provider: String,
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: String,
    /// Unix milliseconds when the access token expires.
    #[serde(default)]
    pub expires_at: u64,
    #[serde(default)]
    pub account_id: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub plan: Option<String>,
}

/// Public status for the Settings / onboarding screens.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionStatus {
    pub provider: String,
    pub supported: bool,
    pub signed_in: bool,
    pub account: Option<String>,
    pub plan: Option<String>,
    pub expires_at: Option<u64>,
}

pub fn supports(provider: &str) -> bool {
    matches!(provider, "openai" | "anthropic")
}

fn account_label(provider: &str) -> &'static str {
    match provider {
        "openai" => "ChatGPT (Codex)",
        "anthropic" => "Claude",
        _ => "subscription",
    }
}

fn credentials_path() -> Result<PathBuf, String> {
    let appdata = std::env::var("APPDATA").map_err(|_| "AERO could not find your Windows app-data folder.".to_string())?;
    Ok(PathBuf::from(appdata).join("com.aero.desktop").join(CREDENTIALS_FILE))
}

fn load_all() -> BTreeMap<String, SubscriptionCredential> {
    let Ok(path) = credentials_path() else {
        return BTreeMap::new();
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return BTreeMap::new();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

fn store_all(map: &BTreeMap<String, SubscriptionCredential>) -> Result<(), String> {
    let path = credentials_path()?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|_| "AERO could not prepare its settings folder.".to_string())?;
    }
    let json = serde_json::to_string_pretty(map).map_err(|_| "AERO could not save the sign-in.".to_string())?;
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, json).map_err(|_| "AERO could not save the sign-in on disk.".to_string())?;
    std::fs::rename(&temp, &path).map_err(|_| "AERO could not save the sign-in on disk.".to_string())?;
    Ok(())
}

fn save_credential(credential: &SubscriptionCredential) -> Result<(), String> {
    let mut map = load_all();
    map.insert(credential.provider.clone(), credential.clone());
    store_all(&map)
}

/// The saved subscription credential for a provider, if signed in.
pub fn credential(provider: &str) -> Option<SubscriptionCredential> {
    load_all().remove(provider).filter(|cred| cred.kind == "subscription" && cred.provider == provider)
}

pub fn is_signed_in(provider: &str) -> bool {
    credential(provider).is_some()
}

pub fn clear_all() -> Result<(), String> {
    let path = credentials_path()?;
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err("AERO could not remove the saved subscription sign-ins.".to_string()),
    }
}

pub fn status(provider: &str) -> SubscriptionStatus {
    let Some(cred) = credential(provider) else {
        return SubscriptionStatus {
            provider: provider.to_string(),
            supported: supports(provider),
            signed_in: false,
            account: None,
            plan: None,
            expires_at: None,
        };
    };
    SubscriptionStatus {
        provider: provider.to_string(),
        supported: supports(provider),
        signed_in: true,
        account: cred.email.clone().or(cred.account_id.clone()),
        plan: cred.plan.clone(),
        expires_at: Some(cred.expires_at),
    }
}

pub fn sign_out(provider: &str) -> Result<(), String> {
    if !supports(provider) {
        return Err("This provider does not support subscription sign-in.".to_string());
    }
    let mut map = load_all();
    map.remove(provider);
    store_all(&map)
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn make_verifier() -> String {
    format!("{}{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

fn code_challenge(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest)
}

fn decode_jwt_claims(token: &str) -> Option<serde_json::Value> {
    let payload = token.split('.').nth(1)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload)
        .or_else(|_| base64::engine::general_purpose::URL_SAFE.decode(payload))
        .ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn client() -> Result<Client, String> {
    crate::providers::shared_http_client()
}

/* -------------------------------------------------------------------------- */
/* OAuth browser sign-in                                                       */
/* -------------------------------------------------------------------------- */

fn authorize_url(provider: &str, redirect_uri: &str, challenge: &str, state: &str) -> Result<Url, String> {
    match provider {
        "anthropic" => Url::parse_with_params(
            CLAUDE_AUTHORIZE_URL,
            &[
                ("code", "true"),
                ("client_id", CLAUDE_CLIENT_ID),
                ("response_type", "code"),
                ("redirect_uri", redirect_uri),
                ("scope", CLAUDE_SCOPES),
                ("code_challenge", challenge),
                ("code_challenge_method", "S256"),
                ("state", state),
            ],
        )
        .map_err(|_| "AERO could not build the Claude sign-in address.".to_string()),
        "openai" => Url::parse_with_params(
            CODEX_AUTHORIZE_URL,
            &[
                ("response_type", "code"),
                ("client_id", CODEX_CLIENT_ID),
                ("redirect_uri", redirect_uri),
                ("scope", CODEX_SCOPE),
                ("code_challenge", challenge),
                ("code_challenge_method", "S256"),
                ("state", state),
                ("id_token_add_organizations", "true"),
                ("codex_cli_simplified_flow", "true"),
                ("originator", CODEX_ORIGINATOR),
            ],
        )
        .map_err(|_| "AERO could not build the ChatGPT sign-in address.".to_string()),
        _ => Err("This provider does not support subscription sign-in.".to_string()),
    }
}

fn query_pairs(query: &str) -> Vec<(String, String)> {
    query
        .split('&')
        .filter_map(|pair| {
            let (key, value) = pair.split_once('=')?;
            let decode = |text: &str| {
                let plus = text.replace('+', " ");
                let bytes = plus.as_bytes();
                let mut out = Vec::with_capacity(bytes.len());
                let mut index = 0;
                while index < bytes.len() {
                    if bytes[index] == b'%' && index + 2 < bytes.len() {
                        if let Ok(value) = u8::from_str_radix(&plus[index + 1..index + 3], 16) {
                            out.push(value);
                            index += 3;
                            continue;
                        }
                    }
                    out.push(bytes[index]);
                    index += 1;
                }
                String::from_utf8_lossy(&out).to_string()
            };
            Some((decode(key), decode(value)))
        })
        .collect()
}

async fn wait_for_code(listener: TcpListener, expected_state: &str) -> Result<String, String> {
    let sign_in = async {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                return Err("AERO could not receive the sign-in response.".to_string());
            };
            let mut buffer = vec![0u8; 16 * 1024];
            let Ok(read) = tokio::time::timeout(Duration::from_secs(5), stream.read(&mut buffer)).await else {
                continue;
            };
            let Ok(count) = read else {
                continue;
            };
            let request = String::from_utf8_lossy(&buffer[..count]);
            let Some(first_line) = request.lines().next() else {
                continue;
            };
            let mut parts = first_line.split_whitespace();
            let _method = parts.next().unwrap_or("");
            let target = parts.next().unwrap_or("");
            let (path, query) = target.split_once('?').unwrap_or((target, ""));
            let is_callback = path == "/callback" || path == "/auth/callback";
            if !is_callback {
                let response = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                let _ = stream.write_all(response.as_bytes()).await;
                let _ = stream.shutdown().await;
                continue;
            }
            let params = query_pairs(query);
            let lookup = |name: &str| {
                params
                    .iter()
                    .find(|(key, _)| key == name)
                    .map(|(_, value)| value.clone())
            };
            let html = "<!doctype html><html><head><meta charset=\"utf-8\"><title>AERO sign-in</title><style>body{font-family:system-ui,sans-serif;background:#f4faff;color:#001e2c;display:flex;align-items:center;justify-content:center;min-height:100vh;margin:0}main{background:#fff;border:1px solid #c3d6e0;border-radius:16px;padding:32px 40px;text-align:center;max-width:420px}h1{font-size:22px;margin:0 0 8px}p{color:#3f6478;margin:0}</style></head><body><main><h1>Signed in to AERO</h1><p>You can close this tab and return to AERO.</p></main></body></html>";
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                html.len(),
                html
            );
            let _ = stream.write_all(response.as_bytes()).await;
            let _ = stream.shutdown().await;
            if let Some(error) = lookup("error") {
                let description = lookup("error_description").unwrap_or(error);
                return Err(format!("Sign-in was cancelled: {description}"));
            }
            let Some(code) = lookup("code") else {
                return Err("The sign-in page did not return an authorisation code. Try again.".to_string());
            };
            let state = lookup("state").unwrap_or_default();
            if state != expected_state {
                return Err("Sign-in could not be verified because the request did not match. Try again.".to_string());
            }
            return Ok(code);
        }
    };
    match tokio::time::timeout(Duration::from_secs(300), sign_in).await {
        Ok(result) => result,
        Err(_) => Err("Sign-in timed out after 5 minutes. Click the sign-in button to try again.".to_string()),
    }
}

async fn exchange_code(
    provider: &str,
    code: &str,
    verifier: &str,
    redirect_uri: &str,
    state: &str,
) -> Result<SubscriptionCredential, String> {
    let name = account_label(provider);
    let http = client()?;
    let body = match provider {
        "anthropic" => serde_json::json!({
            "grant_type": "authorization_code",
            "code": code,
            "redirect_uri": redirect_uri,
            "client_id": CLAUDE_CLIENT_ID,
            "code_verifier": verifier,
            "state": state
        }),
        "openai" => serde_json::json!({
            "grant_type": "authorization_code",
            "code": code,
            "redirect_uri": redirect_uri,
            "client_id": CODEX_CLIENT_ID,
            "code_verifier": verifier
        }),
        _ => return Err("This provider does not support subscription sign-in.".to_string()),
    };
    let url = if provider == "anthropic" { CLAUDE_TOKEN_URL } else { CODEX_TOKEN_URL };
    let response = http
        .post(url)
        .header("Accept", "application/json")
        .json(&body)
        .send()
        .await
        .map_err(|error| {
            if error.is_timeout() {
                format!("{name} took too long to finish sign-in. Try again.")
            } else {
                format!("AERO could not reach {name} to finish sign-in. Check your internet connection and try again.")
            }
        })?;
    let status = response.status().as_u16();
    let text = response.text().await.unwrap_or_default();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);
    if !(200..300).contains(&status) {
        let detail = json
            .get("error_description")
            .and_then(|v| v.as_str())
            .or_else(|| json.get("error").and_then(|e| e.get("message").and_then(|m| m.as_str())))
            .or_else(|| json.get("error").and_then(|e| e.as_str()))
            .unwrap_or("");
        return Err(if detail.is_empty() {
            format!("{name} did not accept the sign-in (HTTP {status}). Try again.")
        } else {
            format!("{name} did not accept the sign-in: {detail}")
        });
    }
    let access_token = json
        .get("access_token")
        .and_then(|v| v.as_str())
        .filter(|v| !v.is_empty())
        .ok_or_else(|| format!("{name} did not return an access token. Try signing in again."))?
        .to_string();
    let refresh_token = json
        .get("refresh_token")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let expires_in = json.get("expires_in").and_then(|v| v.as_u64()).unwrap_or(3600);
    let id_token = json.get("id_token").and_then(|v| v.as_str()).unwrap_or("");
    let claims = decode_jwt_claims(id_token);

    let mut email = json
        .get("email")
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .or_else(|| claims.as_ref().and_then(|c| c.get("email")).and_then(|v| v.as_str()).map(str::to_string));
    let mut plan = json
        .get("plan")
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .or_else(|| {
            json.get("account")
                .and_then(|a| a.get("subscription_type").or_else(|| a.get("plan")).and_then(|v| v.as_str()))
                .map(str::to_string)
        });
    if email.is_none() {
        email = json
            .get("account")
            .and_then(|a| a.get("email_address").or_else(|| a.get("email")).and_then(|v| v.as_str()))
            .map(str::to_string);
    }
    let mut account_id = json
        .get("account_id")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    if let Some(claims) = &claims {
        if let Some(auth) = claims.get("https://api.openai.com/auth") {
            if account_id.is_none() {
                account_id = auth.get("chatgpt_account_id").and_then(|v| v.as_str()).map(str::to_string);
            }
            if plan.is_none() {
                plan = auth.get("chatgpt_plan_type").and_then(|v| v.as_str()).map(str::to_string);
            }
        }
        if email.is_none() {
            email = claims
                .get("https://api.openai.com/profile")
                .and_then(|p| p.get("email"))
                .and_then(|v| v.as_str())
                .map(str::to_string);
        }
    }

    Ok(SubscriptionCredential {
        kind: "subscription".to_string(),
        provider: provider.to_string(),
        access_token,
        refresh_token,
        expires_at: now_ms() + expires_in.saturating_mul(1000),
        account_id,
        email,
        plan,
    })
}

/// Runs the full browser sign-in for a provider and stores the result.
pub async fn login(provider: &str) -> Result<SubscriptionStatus, String> {
    if !supports(provider) {
        return Err("This provider does not support subscription sign-in.".to_string());
    }
    let state = Uuid::new_v4().simple().to_string();
    let verifier = make_verifier();
    let challenge = code_challenge(&verifier);

    let (listener, redirect_uri) = if provider == "anthropic" {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .map_err(|_| "AERO could not open a local port for the Claude sign-in. Try again.".to_string())?;
        let port = listener
            .local_addr()
            .map_err(|_| "AERO could not open a local port for the Claude sign-in. Try again.".to_string())?
            .port();
        (listener, format!("http://localhost:{port}/callback"))
    } else {
        let listener = TcpListener::bind(("127.0.0.1", CODEX_REDIRECT_PORT)).await.map_err(|_| {
            format!(
                "Port {CODEX_REDIRECT_PORT} needed for ChatGPT sign-in is already in use. Close the other program and try again."
            )
        })?;
        (listener, CODEX_REDIRECT_URI.to_string())
    };

    let url = authorize_url(provider, &redirect_uri, &challenge, &state)?;
    crate::desktop::launch_external_url(url.as_str())?;

    let code = wait_for_code(listener, &state).await?;
    let credential = exchange_code(provider, &code, &verifier, &redirect_uri, &state).await?;
    save_credential(&credential)?;
    Ok(status(provider))
}

/* -------------------------------------------------------------------------- */
/* Token refresh                                                               */
/* -------------------------------------------------------------------------- */

async fn ensure_fresh(provider: &str, current: SubscriptionCredential) -> Result<SubscriptionCredential, String> {
    if !current.access_token.is_empty() && current.expires_at > now_ms() + REFRESH_MARGIN_MS {
        return Ok(current);
    }
    if current.refresh_token.is_empty() {
        return Err(format!(
            "Your {} sign-in has expired. Sign in again in AI Providers.",
            account_label(provider)
        ));
    }
    let http = client()?;
    let body = match provider {
        "anthropic" => serde_json::json!({
            "grant_type": "refresh_token",
            "refresh_token": current.refresh_token,
            "client_id": CLAUDE_CLIENT_ID,
            "scope": CLAUDE_SCOPES
        }),
        "openai" => serde_json::json!({
            "grant_type": "refresh_token",
            "refresh_token": current.refresh_token,
            "client_id": CODEX_CLIENT_ID,
            "scope": CODEX_SCOPE
        }),
        _ => return Err("This provider does not support subscription sign-in.".to_string()),
    };
    let url = if provider == "anthropic" { CLAUDE_TOKEN_URL } else { CODEX_TOKEN_URL };
    let response = http
        .post(url)
        .header("Accept", "application/json")
        .json(&body)
        .send()
        .await
        .map_err(|error| {
            if error.is_timeout() {
                format!("{} took too long to renew your sign-in. Try again.", account_label(provider))
            } else {
                format!(
                    "AERO could not reach {} to renew your sign-in. Check your internet connection.",
                    account_label(provider)
                )
            }
        })?;
    let status = response.status().as_u16();
    let json: serde_json::Value = response.json().await.unwrap_or(serde_json::Value::Null);
    if !(200..300).contains(&status) {
        return Err(format!(
            "Your {} sign-in expired. Sign in again in AI Providers.",
            account_label(provider)
        ));
    }
    let access_token = json
        .get("access_token")
        .and_then(|v| v.as_str())
        .filter(|v| !v.is_empty())
        .ok_or_else(|| format!("{} did not renew the sign-in. Sign in again in AI Providers.", account_label(provider)))?
        .to_string();
    let refresh_token = json
        .get("refresh_token")
        .and_then(|v| v.as_str())
        .filter(|v| !v.is_empty())
        .map(str::to_string)
        .unwrap_or(current.refresh_token.clone());
    let expires_in = json.get("expires_in").and_then(|v| v.as_u64()).unwrap_or(3600);
    let mut updated = current;
    updated.access_token = access_token;
    updated.refresh_token = refresh_token;
    updated.expires_at = now_ms() + expires_in.saturating_mul(1000);
    if let Some(id_token) = json.get("id_token").and_then(|v| v.as_str()) {
        if let Some(claims) = decode_jwt_claims(id_token) {
            if updated.email.is_none() {
                updated.email = claims.get("email").and_then(|v| v.as_str()).map(str::to_string);
            }
            if let Some(auth) = claims.get("https://api.openai.com/auth") {
                if updated.account_id.is_none() {
                    updated.account_id = auth.get("chatgpt_account_id").and_then(|v| v.as_str()).map(str::to_string);
                }
                if updated.plan.is_none() {
                    updated.plan = auth.get("chatgpt_plan_type").and_then(|v| v.as_str()).map(str::to_string);
                }
            }
        }
    }
    save_credential(&updated)?;
    Ok(updated)
}

async fn fresh_credential(provider: &str) -> Result<SubscriptionCredential, String> {
    let current = credential(provider).ok_or_else(|| {
        format!(
            "Sign in with your {} subscription in AI Providers first.",
            account_label(provider)
        )
    })?;
    ensure_fresh(provider, current).await
}

/* -------------------------------------------------------------------------- */
/* Model listing                                                               */
/* -------------------------------------------------------------------------- */

fn parse_model_ids(provider: &str, body: &serde_json::Value) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let items = body
        .get("models")
        .and_then(|v| v.as_array())
        .or_else(|| body.get("data").and_then(|v| v.as_array()));
    if let Some(items) = items {
        for item in items {
            let id = item
                .get("id")
                .and_then(|v| v.as_str())
                .or_else(|| item.get("slug").and_then(|v| v.as_str()))
                .or_else(|| item.get("model").and_then(|v| v.as_str()));
            let Some(id) = id else {
                continue;
            };
            if item.get("supported_in_api").and_then(|v| v.as_bool()) == Some(false) {
                continue;
            }
            if item.get("visibility").and_then(|v| v.as_str()) == Some("hide") {
                continue;
            }
            if item.get("supported_in_api").is_none() && item.get("visibility").is_none() {
                // Anthropic / plain lists: nothing else needed.
            }
            if provider == "openrouter" && id.starts_with('~') {
                continue;
            }
            out.push(id.to_string());
        }
    }
    if provider == "anthropic" {
        if let Some(models) = body.get("data").and_then(|v| v.as_array()) {
            // Already handled above; kept for clarity.
            let _ = models;
        }
    }
    out
}

pub async fn list_models(provider: &str) -> Result<Vec<String>, String> {
    let cred = fresh_credential(provider).await?;
    let http = client()?;
    let (url, builder) = match provider {
        "anthropic" => (
            CLAUDE_MODELS_URL.to_string(),
            http.get(CLAUDE_MODELS_URL)
                .bearer_auth(&cred.access_token)
                .header("anthropic-beta", CLAUDE_BETA_HEADER)
                .header("anthropic-version", "2023-06-01")
                .header("user-agent", CLAUDE_USER_AGENT),
        ),
        "openai" => {
            let account = cred.account_id.clone().unwrap_or_default();
            (
                format!("{CODEX_BASE}/models?client_version={CODEX_CLIENT_VERSION}"),
                http.get(format!("{CODEX_BASE}/models?client_version={CODEX_CLIENT_VERSION}"))
                    .bearer_auth(&cred.access_token)
                    .header("chatgpt-account-id", account)
                    .header("originator", CODEX_ORIGINATOR)
                    .header("user-agent", CODEX_USER_AGENT),
            )
        }
        _ => return Err("This provider does not support subscription sign-in.".to_string()),
    };
    let name = account_label(provider);
    let response = builder
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|error| {
            if error.is_timeout() {
                format!("{name} took too long to list models. Try again.")
            } else {
                format!("AERO could not reach {name} to list models. Check your internet connection.")
            }
        })?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        let _ = url;
        return Err(format!("{name} did not return its models (HTTP {status})."));
    }
    let body: serde_json::Value = response
        .json()
        .await
        .map_err(|_| format!("{name} returned a model list AERO could not read."))?;
    let mut ids = parse_model_ids(provider, &body);
    ids.retain(|id| crate::providers::is_valid_model_id(id) && !crate::providers::is_realtime_voice_model(id));
    ids.sort();
    ids.dedup();
    Ok(ids)
}

/* -------------------------------------------------------------------------- */
/* Chat completions                                                            */
/* -------------------------------------------------------------------------- */

fn error_detail(body: &serde_json::Value) -> Option<String> {
    let raw = body
        .get("error")
        .and_then(|e| e.get("message").and_then(|m| m.as_str()).or_else(|| e.as_str()))
        .or_else(|| body.get("message").and_then(|m| m.as_str()))
        .or_else(|| body.get("detail").and_then(|m| m.as_str()))?;
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        None
    } else if collapsed.chars().count() > 200 {
        Some(collapsed.chars().take(200).collect::<String>() + "…")
    } else {
        Some(collapsed)
    }
}

fn http_error(provider: &str, status: u16, detail: Option<&str>) -> String {
    let name = account_label(provider);
    match status {
        401 | 403 => format!("{name} rejected the saved sign-in. Sign in again in AI Providers."),
        429 => format!("{name} is limiting requests for your plan right now. Wait a moment and try again."),
        400 | 422 => match detail {
            Some(d) => format!("{name} rejected the request: {d}"),
            None => format!("{name} rejected the request. Try again or choose another model."),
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

async fn anthropic_complete(
    cred: &SubscriptionCredential,
    model: &str,
    preamble: &str,
    prompt: &str,
    image_data_url: Option<&str>,
) -> Result<String, String> {
    let http = client()?;
    let mut content: Vec<serde_json::Value> = Vec::new();
    if let Some((mime, data)) = image_data_url.and_then(split_image) {
        content.push(serde_json::json!({
            "type": "image",
            "source": { "type": "base64", "media_type": mime, "data": data }
        }));
    }
    content.push(serde_json::json!({ "type": "text", "text": prompt }));
    let body = serde_json::json!({
        "model": model,
        "max_tokens": 2048,
        "system": [
            { "type": "text", "text": "You are Claude Code, Anthropic's official CLI for Claude." },
            { "type": "text", "text": preamble, "cache_control": { "type": "ephemeral" } }
        ],
        "messages": [{ "role": "user", "content": content }]
    });
    let response = http
        .post(CLAUDE_MESSAGES_URL)
        .bearer_auth(&cred.access_token)
        .header("anthropic-beta", CLAUDE_BETA_HEADER)
        .header("anthropic-version", "2023-06-01")
        .header("x-app", "cli")
        .header("user-agent", CLAUDE_USER_AGENT)
        .header("Accept", "application/json")
        .json(&body)
        .send()
        .await
        .map_err(|error| network_error("anthropic", &error))?;
    let status = response.status().as_u16();
    let text = response.text().await.unwrap_or_default();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);
    if !(200..300).contains(&status) {
        let detail = error_detail(&json);
        return Err(http_error("anthropic", status, detail.as_deref()));
    }
    let answer = crate::providers::extract_chat_content("anthropic", &json)?;
    let trimmed = answer.trim();
    if trimmed.is_empty() {
        return Err("Claude returned an empty response. Try again or choose another model.".to_string());
    }
    Ok(trimmed.to_string())
}

fn split_image(url: &str) -> Option<(&str, &str)> {
    let rest = url.strip_prefix("data:")?;
    let (meta, data) = rest.split_once(',')?;
    let mime = meta.strip_suffix(";base64")?;
    if !mime.starts_with("image/") || data.is_empty() {
        return None;
    }
    Some((mime, data))
}

fn network_error(provider: &str, error: &reqwest::Error) -> String {
    let name = account_label(provider);
    if error.is_timeout() {
        format!("{name} took too long to respond. Check your connection and try again.")
    } else {
        format!("AERO could not reach {name}. Check your internet connection and try again.")
    }
}

/// Extracts text from a Codex Responses API reply, both streaming (SSE) and
/// plain JSON shapes.
fn parse_codex_reply(body_text: &str) -> Result<String, String> {
    let trimmed = body_text.trim();
    if trimmed.is_empty() {
        return Err("ChatGPT returned an empty response. Try again.".to_string());
    }
    if trimmed.starts_with('{') && !trimmed.contains("\ndata:") && !trimmed.starts_with("data:") {
        let json: serde_json::Value = serde_json::from_str(trimmed)
            .map_err(|_| "ChatGPT returned a response AERO could not read.".to_string())?;
        if let Some(detail) = error_detail(&json) {
            if json.get("output").is_none() {
                return Err(format!("ChatGPT returned an error: {detail}"));
            }
        }
        if let Some(text) = json.get("output_text").and_then(|v| v.as_str()) {
            return Ok(text.to_string());
        }
        let mut out = String::new();
        if let Some(items) = json.get("output").and_then(|v| v.as_array()) {
            for item in items {
                if let Some(parts) = item.get("content").and_then(|v| v.as_array()) {
                    for part in parts {
                        if let Some(text) = part.get("text").and_then(|v| v.as_str()) {
                            out.push_str(text);
                        }
                    }
                }
            }
        }
        return Ok(out);
    }

    // Server-sent events: one JSON object per `data:` line.
    let mut deltas = String::new();
    let mut completed = String::new();
    let mut failure: Option<String> = None;
    let mut final_message = String::new();
    for line in trimmed.lines() {
        let line = line.trim_start();
        let Some(payload) = line.strip_prefix("data:") else {
            continue;
        };
        let payload = payload.trim();
        if payload.is_empty() || payload == "[DONE]" {
            continue;
        }
        let Ok(event) = serde_json::from_str::<serde_json::Value>(payload) else {
            continue;
        };
        let kind = event.get("type").and_then(|v| v.as_str()).unwrap_or("");
        match kind {
            "response.output_text.delta" => {
                if let Some(delta) = event.get("delta").and_then(|v| v.as_str()) {
                    deltas.push_str(delta);
                }
            }
            "response.output_text.done" => {
                if let Some(text) = event.get("text").and_then(|v| v.as_str()) {
                    if !text.is_empty() {
                        completed = text.to_string();
                    }
                }
            }
            "response.output_item.done" => {
                if let Some(item) = event.get("item") {
                    if item.get("type").and_then(|v| v.as_str()) == Some("message") {
                        if let Some(parts) = item.get("content").and_then(|v| v.as_array()) {
                            let mut text = String::new();
                            for part in parts {
                                if let Some(value) = part.get("text").and_then(|v| v.as_str()) {
                                    text.push_str(value);
                                }
                            }
                            if !text.is_empty() {
                                final_message = text;
                            }
                        }
                    }
                }
            }
            "response.completed" | "response.incomplete" => {
                if let Some(response) = event.get("response") {
                    if let Some(error) = response.get("error").and_then(|e| e.get("message").and_then(|m| m.as_str())) {
                        failure = Some(error.to_string());
                    }
                    if completed.is_empty() && deltas.is_empty() {
                        if let Some(text) = response.get("output_text").and_then(|v| v.as_str()) {
                            completed = text.to_string();
                        } else if let Some(items) = response.get("output").and_then(|v| v.as_array()) {
                            let mut text = String::new();
                            for item in items {
                                if let Some(parts) = item.get("content").and_then(|v| v.as_array()) {
                                    for part in parts {
                                        if let Some(value) = part.get("text").and_then(|v| v.as_str()) {
                                            text.push_str(value);
                                        }
                                    }
                                }
                            }
                            if !text.is_empty() {
                                completed = text;
                            }
                        }
                    }
                }
            }
            "response.failed" | "error" => {
                if let Some(message) = event
                    .get("message")
                    .and_then(|v| v.as_str())
                    .or_else(|| event.get("error").and_then(|e| e.get("message").and_then(|m| m.as_str())))
                    .or_else(|| {
                        event
                            .get("response")
                            .and_then(|r| r.get("error"))
                            .and_then(|e| e.get("message"))
                            .and_then(|m| m.as_str())
                    })
                {
                    failure = Some(message.to_string());
                }
            }
            _ => {}
        }
    }
    if let Some(message) = failure {
        if deltas.is_empty() && final_message.is_empty() && completed.is_empty() {
            return Err(format!("ChatGPT returned an error: {message}"));
        }
    }
    if !final_message.is_empty() {
        Ok(final_message)
    } else if !deltas.is_empty() {
        Ok(deltas)
    } else {
        Ok(completed)
    }
}

async fn codex_complete(
    cred: &SubscriptionCredential,
    model: &str,
    preamble: &str,
    prompt: &str,
    image_data_url: Option<&str>,
) -> Result<String, String> {
    let http = client()?;
    let mut content: Vec<serde_json::Value> = vec![serde_json::json!({ "type": "input_text", "text": prompt })];
    if let Some(url) = image_data_url {
        if url.starts_with("data:image/") {
            content.push(serde_json::json!({ "type": "input_image", "image_url": url }));
        }
    }
    let body = serde_json::json!({
        "model": model,
        "instructions": preamble,
        "input": [{ "type": "message", "role": "user", "content": content }],
        "reasoning": { "effort": "low", "summary": "auto" },
        "store": false,
        "stream": true,
        "include": ["reasoning.encrypted_content"]
    });
    let mut builder = http
        .post(format!("{CODEX_BASE}/responses"))
        .bearer_auth(&cred.access_token)
        .header("openai-beta", "responses=experimental")
        .header("originator", CODEX_ORIGINATOR)
        .header("version", CODEX_CLIENT_VERSION)
        .header("session_id", Uuid::new_v4().to_string())
        .header("user-agent", CODEX_USER_AGENT)
        .header("Accept", "text/event-stream, application/json")
        .json(&body);
    if let Some(account_id) = cred.account_id.as_deref().filter(|v| !v.is_empty()) {
        builder = builder.header("chatgpt-account-id", account_id);
    }
    let response = builder.send().await.map_err(|error| network_error("openai", &error))?;
    let status = response.status().as_u16();
    let text = response.text().await.unwrap_or_default();
    if !(200..300).contains(&status) {
        let json: serde_json::Value = serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);
        let detail = error_detail(&json);
        return Err(http_error("openai", status, detail.as_deref()));
    }
    let answer = parse_codex_reply(&text)?;
    let trimmed = answer.trim();
    if trimmed.is_empty() {
        return Err("ChatGPT returned an empty response. Try again or choose another model.".to_string());
    }
    Ok(trimmed.to_string())
}

/// One full model turn on the user's subscription.
pub async fn complete(
    provider: &str,
    model: &str,
    preamble: &str,
    prompt: &str,
    image_data_url: Option<&str>,
) -> Result<String, String> {
    if !supports(provider) {
        return Err("This provider does not support subscription sign-in.".to_string());
    }
    if !crate::providers::is_valid_model_id(model) || crate::providers::is_realtime_voice_model(model) {
        return Err("Choose a chat model that your subscription offers.".to_string());
    }
    let credential = fresh_credential(provider).await?;
    match provider {
        "anthropic" => anthropic_complete(&credential, model, preamble, prompt, image_data_url).await,
        "openai" => codex_complete(&credential, model, preamble, prompt, image_data_url).await,
        _ => Err("This provider does not support subscription sign-in.".to_string()),
    }
}

/// Live connection check for a subscription: makes one tiny real request so
/// the result reflects whether the plan can actually run tasks right now.
pub async fn test(provider: &str, model: &str) -> (bool, String, Option<u64>) {
    let started = Instant::now();
    match complete(provider, model, "You are AERO.", "Reply with exactly: OK", None).await {
        Ok(_) => (true, "Connected".to_string(), Some(started.elapsed().as_millis() as u64)),
        Err(message) => (false, message, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_challenge_is_s256_base64url() {
        // RFC 7636 test vector.
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(code_challenge(verifier), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        let generated = make_verifier();
        assert!((43..=128).contains(&generated.len()));
        assert_ne!(code_challenge(&generated), generated);
    }

    #[test]
    fn authorize_urls_use_each_providers_registered_client_and_callback() {
        let claude = authorize_url("anthropic", "http://localhost:54545/callback", "challenge", "state").unwrap();
        assert!(claude.as_str().starts_with("https://claude.com/cai/oauth/authorize?"));
        assert!(claude.as_str().contains("client_id=9d1c250a-e61b-44d9-88ed-5944d1962f5e"));
        assert!(claude.as_str().contains("code_challenge_method=S256"));
        let codex = authorize_url("openai", CODEX_REDIRECT_URI, "challenge", "state").unwrap();
        assert!(codex.as_str().starts_with("https://auth.openai.com/oauth/authorize?"));
        assert!(codex.as_str().contains("client_id=app_EMoamEEZ73f0CkXaXp7hrann"));
        assert!(codex.as_str().contains("codex_cli_simplified_flow=true"));
        assert!(authorize_url("gemini", "http://localhost/callback", "c", "s").is_err());
    }

    #[test]
    fn parses_query_strings_and_jwt_claims() {
        let pairs = query_pairs("code=abc%2Fdef&state=xyz&error_description=Access+denied");
        let get = |k: &str| pairs.iter().find(|(key, _)| key == k).map(|(_, v)| v.clone());
        assert_eq!(get("code").as_deref(), Some("abc/def"));
        assert_eq!(get("state").as_deref(), Some("xyz"));
        assert_eq!(get("error_description").as_deref(), Some("Access denied"));
        // {"sub":"user"}
        let token = "x.eyJzdWIiOiJ1c2VyIn0.y";
        assert_eq!(decode_jwt_claims(token).unwrap()["sub"], "user");
    }

    #[test]
    fn extracts_codex_streaming_and_plain_responses() {
        let sse = "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Hello \"}\n\ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"world\"}\n\ndata: {\"type\":\"response.completed\",\"response\":{\"output\":[]}}\n\n";
        assert_eq!(parse_codex_reply(sse).unwrap(), "Hello world");
        let done = "data: {\"type\":\"response.output_item.done\",\"item\":{\"type\":\"message\",\"content\":[{\"type\":\"output_text\",\"text\":\"Final answer\"}]}}\n";
        assert_eq!(parse_codex_reply(done).unwrap(), "Final answer");
        let plain = r#"{"output":[{"type":"message","content":[{"type":"output_text","text":"Plain answer"}]}]}"#;
        assert_eq!(parse_codex_reply(plain).unwrap(), "Plain answer");
        let failed = "data: {\"type\":\"response.failed\",\"message\":\"quota reached\"}\n";
        assert!(parse_codex_reply(failed).unwrap_err().contains("quota reached"));
    }

    #[test]
    fn parses_codex_model_catalog_shapes_and_filters_hidden_models() {
        let body = serde_json::json!({
            "models": [
                { "slug": "gpt-6.2-astra", "visibility": "list", "supported_in_api": true },
                { "slug": "gpt-reserve", "visibility": "hide", "supported_in_api": true },
                { "slug": "gpt-5.6-terra", "visibility": "list", "supported_in_api": false }
            ]
        });
        assert_eq!(parse_model_ids("openai", &body), vec!["gpt-6.2-astra"]);
        let anthropic = serde_json::json!({ "data": [{ "id": "claude-opus-5-5" }] });
        assert_eq!(parse_model_ids("anthropic", &anthropic), vec!["claude-opus-5-5"]);
    }
}
