//! User preferences persisted as JSON in SQLite, with Windows side effects
//! applied by the command layer (startup registration).

use serde::{Deserialize, Serialize};

pub const PREFERENCES_KEY: &str = "app_preferences";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct Preferences {
    /// Start voice capture automatically when the launcher opens.
    pub auto_listen: bool,
    /// Hide the launcher once a task has been submitted.
    pub hide_after_submit: bool,
    /// Start the AERO dashboard automatically when the user signs in to Windows.
    pub launch_at_startup: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            auto_listen: true,
            hide_after_submit: false,
            launch_at_startup: false,
        }
    }
}

impl Preferences {
    pub fn from_json(raw: Option<&str>) -> Self {
        match raw {
            Some(value) => serde_json::from_str::<Preferences>(value).unwrap_or_default(),
            None => Self::default(),
        }
    }
}

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "AERO";

/// Adds or removes AERO from the current user's Windows startup entries.
pub fn apply_launch_at_startup(enabled: bool) -> Result<(), String> {
    use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};
    use winreg::RegKey;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let key = hkcu
        .open_subkey_with_flags(RUN_KEY, KEY_SET_VALUE)
        .map_err(|_| "Windows startup settings could not be opened.".to_string())?;

    if enabled {
        let exe = std::env::current_exe()
            .map_err(|_| "AERO could not determine its own location for startup.".to_string())?;
        let command = format!("\"{}\"", exe.display());
        key.set_value(RUN_VALUE, &command)
            .map_err(|_| "Windows could not register AERO to launch at startup.".to_string())?;
    } else {
        match key.delete_value(RUN_VALUE) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err("Windows could not remove AERO from startup.".to_string()),
        }
    }
    Ok(())
}

/// Reads the real registration state so the UI never shows a preference that
/// Windows does not actually have.
pub fn startup_registered() -> bool {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    hkcu.open_subkey(RUN_KEY)
        .ok()
        .and_then(|key| key.get_value::<String, _>(RUN_VALUE).ok())
        .is_some()
}

/// Tests for the pure preference (de)serialization; registry effects are not
/// exercised here because they change the current user's startup entries.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_sensible() {
        let p = Preferences::default();
        assert!(p.auto_listen);
        assert!(!p.hide_after_submit);
        assert!(!p.launch_at_startup);
    }

    #[test]
    fn from_json_handles_missing_partial_and_invalid_values() {
        assert_eq!(Preferences::from_json(None), Preferences::default());
        let partial = Preferences::from_json(Some(r#"{"hideAfterSubmit":true}"#));
        assert!(partial.hide_after_submit);
        assert!(partial.auto_listen, "missing fields keep their defaults");
        assert!(!partial.launch_at_startup);
        let all = Preferences::from_json(Some(r#"{"autoListen":false,"hideAfterSubmit":true,"launchAtStartup":true}"#));
        assert!(!all.auto_listen && all.hide_after_submit && all.launch_at_startup);
        assert_eq!(Preferences::from_json(Some("not json")), Preferences::default());
    }

    #[test]
    fn round_trip_camel_case() {
        let p = Preferences { auto_listen: false, hide_after_submit: true, launch_at_startup: false };
        let json = serde_json::to_string(&p).unwrap();
        assert!(json.contains("\"autoListen\":false"));
        assert!(json.contains("\"hideAfterSubmit\":true"));
        assert!(json.contains("\"launchAtStartup\":false"));
        assert_eq!(Preferences::from_json(Some(&json)), p);
    }
}
