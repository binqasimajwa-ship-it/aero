//! API key storage in Windows Credential Manager via the native keyring.
//!
//! Keys are stored per provider under the service name `com.aero.desktop.aero`
//! and never touch the JSON state file or the WebView's local storage.

use keyring::Entry;

use crate::providers;

const SERVICE: &str = "com.aero.desktop.aero";

fn entry(provider: &str) -> Result<Entry, String> {
    Entry::new(SERVICE, provider).map_err(|_| "Could not open Windows Credential Manager.".to_string())
}

/// Stores (or replaces) a provider's API key. Blank keys are refused.
pub fn save_key(provider: &str, api_key: &str) -> Result<(), String> {
    let spec = providers::find(provider).ok_or_else(|| "Unknown AI provider.".to_string())?;
    if !spec.needs_key {
        return Err(format!("{} does not use an API key.", spec.display_name));
    }
    let key = api_key.trim();
    if key.is_empty() {
        return Err("Enter your API key first.".to_string());
    }
    if key.chars().any(char::is_whitespace) {
        return Err("API keys cannot contain spaces.".to_string());
    }
    if key.len() > 8192 {
        return Err("That API key is too long.".to_string());
    }
    entry(provider)?
        .set_password(key)
        .map_err(|_| "Windows Credential Manager could not store the API key.".to_string())
}

/// Returns the saved key for a provider, if any. Read errors (including a
/// missing entry) are treated as "no stored key".
pub fn get_key(provider: &str) -> Option<String> {
    if !providers::find(provider).map(|spec| spec.needs_key).unwrap_or(false) {
        return None;
    }
    let entry = entry(provider).ok()?;
    entry.get_password().ok()
}

pub fn has_key(provider: &str) -> bool {
    get_key(provider).is_some()
}

/// True when the provider has either an API key or a saved subscription
/// sign-in. Commands that only care whether AERO can authenticate use this.
pub fn has_credential(provider: &str) -> bool {
    has_key(provider) || crate::subscriptions::is_signed_in(provider)
}

/// Provider ids that currently have a saved key, in catalogue order.
pub fn saved_providers() -> Vec<String> {
    providers::PROVIDERS
        .iter()
        .filter(|spec| spec.needs_key && has_credential(spec.id))
        .map(|spec| spec.id.to_string())
        .collect()
}

/// Account name for the optional Groq voice transcription key.
pub const VOICE_GROQ_ACCOUNT: &str = "voice.groq";

/// Stores (or replaces) the Groq speech-to-text key used by the launcher's
/// voice input. Kept separate from AI provider keys.
pub fn save_voice_key(api_key: &str) -> Result<(), String> {
    let key = api_key.trim();
    if key.is_empty() {
        return Err("Enter your Groq API key first.".to_string());
    }
    if key.chars().any(char::is_whitespace) {
        return Err("API keys cannot contain spaces.".to_string());
    }
    if key.len() > 8192 {
        return Err("That API key is too long.".to_string());
    }
    entry(VOICE_GROQ_ACCOUNT)?
        .set_password(key)
        .map_err(|_| "Windows Credential Manager could not store the Groq key.".to_string())
}

/// Saved Groq voice key from Windows Credential Manager, if any.
pub fn saved_voice_key() -> Option<String> {
    let entry = entry(VOICE_GROQ_ACCOUNT).ok()?;
    entry
        .get_password()
        .ok()
        .map(|key| key.trim().to_string())
        .filter(|key| !key.is_empty())
}

/// Groq voice key to use for transcription. Each user enters their own key in
/// onboarding or Settings > Voice Input; no key is built into the app.
pub fn get_voice_key() -> Option<String> {
    saved_voice_key()
}

/// Removes the saved Groq voice key. Missing entries are fine.
pub fn delete_voice_key() -> Result<(), String> {
    let entry = entry(VOICE_GROQ_ACCOUNT)?;
    match entry.delete_credential() {
        Ok(()) => Ok(()),
        Err(keyring::Error::NoEntry) => Ok(()),
        Err(_) => Err("Windows Credential Manager could not remove the Groq voice key.".to_string()),
    }
}

/// Deletes every AERO-managed provider credential. Missing entries are fine.
pub fn delete_all() -> Result<(), String> {
    let mut first_error: Option<String> = None;
    for spec in providers::PROVIDERS.iter().filter(|spec| spec.needs_key) {
        let Ok(entry) = entry(spec.id) else {
            if first_error.is_none() {
                first_error = Some("Could not open Windows Credential Manager to remove saved API keys.".to_string());
            }
            continue;
        };
        match entry.delete_credential() {
            Ok(()) => {}
            Err(keyring::Error::NoEntry) => {}
            Err(_) => {
                if first_error.is_none() {
                    first_error = Some("Windows Credential Manager could not remove one or more saved API keys.".to_string());
                }
            }
        }
    }
    if let Err(error) = crate::subscriptions::clear_all() {
        if first_error.is_none() {
            first_error = Some(error);
        }
    }
    match first_error {
        Some(message) => Err(message),
        None => Ok(()),
    }
}
