//! Local persistence of non-secret onboarding progress.
//!
//! Stored as pretty-printed JSON at `%APPDATA%/com.aero.desktop/onboarding.json`.
//! API keys never enter this file; they live in Windows Credential Manager
//! (see `credentials.rs`).

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::providers;

pub const STATE_VERSION: u32 = 1;
const STATE_FILE: &str = "onboarding.json";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct Permissions {
    pub screen_capture: bool,
    pub mouse_keyboard: bool,
    pub accessibility: bool,
    /// Consent to use the microphone for voice commands in the launcher.
    /// Older saved files without this field deserialize as `false`.
    pub microphone: bool,
}

impl Default for Permissions {
    fn default() -> Self {
        Self {
            screen_capture: false,
            mouse_keyboard: false,
            accessibility: false,
            microphone: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct OnboardingState {
    pub version: u32,
    /// 0 Welcome, 1 Choose provider, 2 Permissions, 3 Summary.
    pub step: u8,
    pub completed: bool,
    pub launched_at: Option<String>,
    pub provider: String,
    pub model: String,
    pub base_url: Option<String>,
    pub verified: bool,
    pub latency_ms: Option<u64>,
    pub permissions: Permissions,
    pub updated_at: String,
}

impl Default for OnboardingState {
    fn default() -> Self {
        Self {
            version: STATE_VERSION,
            step: 0,
            completed: false,
            launched_at: None,
            provider: "openai".to_string(),
            model: "gpt-6.3-astra".to_string(),
            base_url: None,
            verified: false,
            latency_ms: None,
            permissions: Permissions::default(),
            updated_at: String::new(),
        }
    }
}

pub fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

pub fn required_permissions_enabled(permissions: &Permissions) -> bool {
    // Only Screen Capture and Mouse & Keyboard gate Continue (the two cards
    // marked Required). Windows Accessibility and Microphone are optional;
    // Microphone is recommended so voice commands can work.
    permissions.screen_capture && permissions.mouse_keyboard
}

/// Rejects tampered or nonsensical state before it is written to disk or used
/// to authorise a launch. Mirrors the renderer validation.
pub fn validate(state: &OnboardingState) -> Result<(), String> {
    let Some(spec) = providers::find(&state.provider) else {
        return Err("Unknown AI provider. Choose one of the listed providers.".to_string());
    };
    if providers::is_realtime_voice_model(&state.model) {
        return Err(format!(
            "{} is a real-time voice model and cannot run text tasks. Choose a chat model such as {} for {}.",
            state.model, spec.models[0], spec.display_name
        ));
    }
    if !providers::accepts_model(spec, &state.model) {
        return Err(format!("The selected model is not available for {}.", spec.display_name));
    }
    if spec.needs_base_url {
        match state.base_url.as_deref().map(str::trim) {
            Some(base) if !base.is_empty() => {
                if !providers::is_valid_http_url(base) {
                    return Err("The Base URL must be a valid http(s) URL.".to_string());
                }
            }
            _ => return Err("Enter the provider Base URL.".to_string()),
        }
    }
    if state.step > 3 {
        return Err("Invalid onboarding step.".to_string());
    }
    Ok(())
}

/// Coerces any accepted state into the invariants the UI relies on: known
/// provider/model, default Base URL when missing, valid step for the progress
/// flags, and completion only at the final step.
pub fn normalize(mut state: OnboardingState) -> OnboardingState {
    state.version = STATE_VERSION;

    let spec = providers::find(&state.provider).unwrap_or_else(|| providers::find("openai").expect("openai provider exists"));
    state.provider = spec.id.to_string();
    if !providers::accepts_model(spec, &state.model) {
        state.model = spec.models[0].to_string();
    }

    if spec.needs_base_url {
        let current = state.base_url.as_deref().map(str::trim).unwrap_or("");
        if current.is_empty() || !providers::is_valid_http_url(current) {
            state.base_url = spec.default_base_url.map(str::to_string);
        } else {
            state.base_url = Some(current.trim_end_matches('/').to_string());
        }
    } else {
        state.base_url = None;
    }

    if state.completed {
        state.step = 3;
        state.verified = true;
    } else {
        state.launched_at = None;
        if !state.verified {
            state.latency_ms = None;
        }
        if state.step > 3 {
            state.step = 3;
        }
        if state.step >= 2 && !state.verified {
            state.step = 1;
        }
        if state.step >= 3 && !required_permissions_enabled(&state.permissions) {
            state.step = 2;
        }
    }

    if state.updated_at.is_empty() {
        state.updated_at = now_iso();
    }
    state
}

pub fn state_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|error| format!("Could not locate the AERO data folder: {error}"))?;
    Ok(dir.join(STATE_FILE))
}

fn backup_corrupt(path: &PathBuf) {
    let backup = path.with_extension("json.corrupt");
    let _ = fs::remove_file(&backup);
    let _ = fs::rename(path, backup);
}

/// Loads saved progress. A missing file is a normal first launch (`None`).
/// A corrupt file is moved aside so onboarding can start cleanly rather than
/// leaving the app permanently unable to open.
pub fn load(app: &AppHandle) -> Result<Option<OnboardingState>, String> {
    let path = state_path(app)?;
    match fs::read_to_string(&path) {
        Ok(raw) => match serde_json::from_str::<OnboardingState>(&raw) {
            Ok(state) => Ok(Some(normalize(state))),
            Err(_) => {
                backup_corrupt(&path);
                Ok(None)
            }
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("Could not read saved onboarding progress: {error}")),
    }
}

/// Writes progress atomically (temp file + rename in the same directory).
pub fn write(app: &AppHandle, state: OnboardingState) -> Result<OnboardingState, String> {
    let mut state = normalize(state);
    state.updated_at = now_iso();

    let path = state_path(app)?;
    let Some(dir) = path.parent() else {
        return Err("Could not locate the AERO data folder.".to_string());
    };
    fs::create_dir_all(dir).map_err(|error| format!("Could not create the AERO data folder: {error}"))?;

    let json = serde_json::to_string_pretty(&state)
        .map_err(|error| format!("Could not prepare onboarding progress for saving: {error}"))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json).map_err(|error| format!("Could not save onboarding progress: {error}"))?;
    if let Err(error) = fs::rename(&tmp, &path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("Could not save onboarding progress: {error}"));
    }
    Ok(state)
}

/// Removes the persisted progress file (used by "Reset setup").
pub fn remove(app: &AppHandle) -> Result<(), String> {
    let path = state_path(app)?;
    match fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("Could not clear saved onboarding progress: {error}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> OnboardingState {
        OnboardingState::default()
    }

    #[test]
    fn default_state_matches_first_run_design() {
        let s = state();
        assert_eq!(s.step, 0);
        assert_eq!(s.provider, "openai");
        assert_eq!(s.model, "gpt-6.3-astra");
        assert_eq!(s.base_url, None);
        assert!(!s.verified);
        assert!(!s.completed);
        assert_eq!(s.permissions, Permissions::default());
        assert!(validate(&s).is_ok());
    }

    #[test]
    fn normalize_clamps_unverified_state_to_provider_step() {
        let mut s = state();
        s.step = 3;
        s.permissions = Permissions { screen_capture: true, mouse_keyboard: true, accessibility: true, microphone: true };
        s.verified = false;
        let n = normalize(s);
        assert_eq!(n.step, 1);
        assert!(!n.completed);
    }

    #[test]
    fn normalize_clamps_missing_required_permissions_to_permissions_step() {
        let mut s = state();
        s.step = 3;
        s.verified = true;
        s.permissions = Permissions { screen_capture: true, mouse_keyboard: false, accessibility: true, microphone: true };
        let n = normalize(s);
        assert_eq!(n.step, 2);
        assert!(!n.completed);
    }

    #[test]
    fn accessibility_alone_is_not_required() {
        let mut s = state();
        s.step = 3;
        s.verified = true;
        s.permissions = Permissions { screen_capture: true, mouse_keyboard: true, accessibility: false, microphone: false };
        assert_eq!(normalize(s).step, 3);
        assert!(required_permissions_enabled(&Permissions { screen_capture: true, mouse_keyboard: true, accessibility: false, microphone: false }));
        assert!(required_permissions_enabled(&Permissions { screen_capture: true, mouse_keyboard: true, accessibility: true, microphone: true }));
        assert!(!required_permissions_enabled(&Permissions { screen_capture: true, mouse_keyboard: false, accessibility: true, microphone: true }));
        assert!(!required_permissions_enabled(&Permissions { screen_capture: false, mouse_keyboard: true, accessibility: true, microphone: true }));
    }

    #[test]
    fn normalize_fills_provider_defaults_and_drops_base_url_for_fixed_hosts() {
        let mut s = state();
        s.provider = "ollama".into();
        s.model = "qwen2.5:14b".into();
        s.base_url = None;
        let n = normalize(s);
        assert_eq!(n.base_url.as_deref(), Some("http://localhost:11434/v1"));

        let mut fixed = state();
        fixed.base_url = Some("https://evil.example.com".into());
        assert_eq!(normalize(fixed).base_url, None);
    }

    #[test]
    fn normalize_falls_back_to_openai_for_unknown_provider_and_model() {
        let mut s = state();
        s.provider = "mystery".into();
        s.model = "mystery-model".into();
        let n = normalize(s);
        assert_eq!(n.provider, "openai");
        assert_eq!(n.model, "gpt-6.3-astra");
    }

    #[test]
    fn normalize_trims_trailing_slash_from_base_url() {
        let mut s = state();
        s.provider = "custom".into();
        s.model = "custom-model".into();
        s.base_url = Some("  https://gateway.example.com/v1/  ".into());
        assert_eq!(normalize(s).base_url.as_deref(), Some("https://gateway.example.com/v1"));
    }

    #[test]
    fn completed_state_is_pinned_to_summary_and_verified() {
        let mut s = state();
        s.completed = true;
        s.step = 0;
        s.verified = false;
        s.launched_at = Some("2026-01-01T00:00:00.000Z".into());
        s.permissions = Permissions { screen_capture: true, mouse_keyboard: true, accessibility: false, microphone: false };
        let n = normalize(s);
        assert_eq!(n.step, 3);
        assert!(n.completed);
        assert!(n.verified);
        assert_eq!(n.launched_at.as_deref(), Some("2026-01-01T00:00:00.000Z"));
    }

    #[test]
    fn uncompleted_state_cannot_keep_a_launch_timestamp() {
        let mut s = state();
        s.launched_at = Some("2026-01-01T00:00:00.000Z".into());
        assert_eq!(normalize(s).launched_at, None);
    }

    #[test]
    fn validate_rejects_bad_provider_model_step_and_base_url() {
        let mut s = state();
        s.provider = "mystery".into();
        assert!(validate(&s).is_err());

        let mut s = state();
        s.model = "claude-opus-4".into();
        assert!(validate(&s).is_err());

        let mut s = state();
        s.step = 9;
        assert!(validate(&s).is_err());

        let mut s = state();
        s.provider = "custom".into();
        s.model = "custom-model".into();
        s.base_url = Some("not-a-url".into());
        assert!(validate(&s).is_err());
        s.base_url = Some("https://gateway.example.com/v1".into());
        assert!(validate(&s).is_ok());
    }

    #[test]
    fn json_round_trip_uses_camel_case_and_tolerates_missing_fields() {
        let mut s = state();
        s.step = 2;
        s.verified = true;
        s.permissions.screen_capture = true;
        s.permissions.mouse_keyboard = true;
        s.base_url = Some("https://gateway.example.com/v1".into());
        let json = serde_json::to_string(&s).unwrap();
        assert!(json.contains("\"screenCapture\":true"));
        assert!(json.contains("\"updatedAt\""));
        let back: OnboardingState = serde_json::from_str(&json).unwrap();
        assert_eq!(back, s);

        let partial: OnboardingState = serde_json::from_str(r#"{"provider":"gemini","model":"gemini-2.5-pro"}"#).unwrap();
        assert_eq!(partial.provider, "gemini");
        assert_eq!(partial.step, 0);
        assert!(!partial.verified);
        assert_eq!(partial.permissions, Permissions::default());

        // Older onboarding files saved before the Microphone card existed must
        // still load: the missing field defaults to false.
        let old: OnboardingState = serde_json::from_str(
            r#"{"step":3,"completed":true,"provider":"openai","model":"gpt-6.3-astra","verified":true,"permissions":{"screenCapture":true,"mouseKeyboard":true,"accessibility":true}}"#,
        )
        .unwrap();
        assert!(!old.permissions.microphone);
        assert!(old.permissions.screen_capture && old.permissions.mouse_keyboard && old.permissions.accessibility);
        assert!(required_permissions_enabled(&old.permissions));
        let json = serde_json::to_string(&Permissions { screen_capture: false, mouse_keyboard: false, accessibility: false, microphone: true }).unwrap();
        assert!(json.contains("\"microphone\":true"));
    }
}
