mod credentials;
mod db;
mod desktop;
mod onboarding;
mod overlay;
mod prefs;
mod providers;
mod screen;
mod subscriptions;
mod tasks;
mod voice;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

use db::{Database, ProviderConfig, TaskRecord};
use onboarding::{OnboardingState, Permissions};
use prefs::Preferences;
use providers::ConnectionRequest;

const LAUNCHER_WIDTH: f64 = 576.0;
const LAUNCHER_HEIGHT_NORMAL: f64 = 176.0;
const LAUNCHER_HEIGHT_COMPACT: f64 = 148.0;
const LAUNCHER_OPEN_EVENT: &str = "launcher://open";
const LAUNCHER_HIDE_EVENT: &str = "launcher://hide";
const PREFERENCES_EVENT: &str = "preferences://updated";
const TASK_DELETED_EVENT: &str = "task://deleted";
const TASK_CLEARED_EVENT: &str = "task://cleared";

pub struct AppState {
    pub db: Arc<Database>,
    pub tasks: Arc<tasks::TaskManager>,
    shortcut_ok: AtomicBool,
    voice: Mutex<Option<voice::VoiceSession>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppOverview {
    pub app_version: String,
    pub onboarding_completed: bool,
    pub provider: Option<ProviderConfig>,
    pub permissions: Permissions,
    pub db_path: String,
    pub shortcut_registered: bool,
}

fn hydrate_config(mut config: ProviderConfig) -> ProviderConfig {
    config.has_key = credentials::has_credential(&config.provider);
    config
}

/* -------------------------------------------------------------------------- */
/* Onboarding commands                                                        */
/* -------------------------------------------------------------------------- */

#[tauri::command]
fn load_onboarding_state(app: AppHandle) -> Result<Option<OnboardingState>, String> {
    let Some(mut state) = onboarding::load(&app)? else {
        return Ok(None);
    };
    // A stored verification only counts while the credential it used still exists.
    if state.verified {
        let provider = providers::find(&state.provider);
        let missing_key = provider.map(|spec| spec.needs_key && !credentials::has_credential(spec.id)).unwrap_or(false);
        if missing_key {
            state.verified = false;
            state.latency_ms = None;
            state.completed = false;
            state.launched_at = None;
            state = onboarding::normalize(state);
        }
    }
    Ok(Some(state))
}

#[tauri::command]
fn save_onboarding_state(app: AppHandle, mut state: OnboardingState) -> Result<OnboardingState, String> {
    // Never let a renderer claim completion: completion is only granted by launch_aero.
    if state.completed {
        state.completed = false;
        state.launched_at = None;
    }
    onboarding::validate(&state)?;
    state = onboarding::normalize(state);
    if state.verified {
        if let Some(spec) = providers::find(&state.provider) {
            if spec.needs_key && !credentials::has_credential(spec.id) {
                state.verified = false;
                state.latency_ms = None;
                state = onboarding::normalize(state);
            }
        }
    }
    onboarding::write(&app, state)
}

/// Final onboarding step: validates the setup, persists the chosen provider in
/// SQLite as the active configuration for the dashboard and task runner, and
/// marks onboarding complete so AERO opens the dashboard from now on.
#[tauri::command]
fn launch_aero(app: AppHandle, app_state: State<'_, AppState>, state: OnboardingState) -> Result<OnboardingState, String> {
    // Do not let an already-completed payload bypass the checks below.
    let mut state_data = state;
    state_data.completed = false;
    state_data.launched_at = None;
    state_data.step = 3;
    onboarding::validate(&state_data)?;
    let mut state_data = onboarding::normalize(state_data);

    if !state_data.verified {
        return Err("Verify your AI provider connection before launching AERO.".to_string());
    }
    if !onboarding::required_permissions_enabled(&state_data.permissions) {
        return Err("Enable Screen Capture and Mouse & Keyboard control before launching AERO.".to_string());
    }
    let spec = providers::find(&state_data.provider).ok_or_else(|| "Unknown AI provider.".to_string())?;
    if spec.needs_key && !credentials::has_credential(spec.id) {
        return Err("Your saved API key is missing. Test the connection again before launching AERO.".to_string());
    }

    let config = ProviderConfig {
        provider: state_data.provider.clone(),
        model: state_data.model.clone(),
        base_url: state_data.base_url.clone(),
        verified: true,
        latency_ms: state_data.latency_ms,
        is_active: true,
        has_key: credentials::has_credential(&state_data.provider),
    };
    app_state.db.save_provider_config(&config)?;

    state_data.completed = true;
    state_data.step = 3;
    state_data.launched_at = Some(onboarding::now_iso());
    onboarding::write(&app, state_data)
}

#[tauri::command]
fn reset_onboarding_state(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    state.tasks.cancel_all();
    stop_voice(&state, &app);
    let mut first_error: Option<String> = None;
    if let Err(error) = onboarding::remove(&app) {
        first_error = Some(error);
    }
    if let Err(error) = credentials::delete_all() {
        if first_error.is_none() {
            first_error = Some(error);
        }
    }
    if let Err(error) = state.db.reset_provider_configs() {
        if first_error.is_none() {
            first_error = Some(error);
        }
    }
    match first_error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

#[tauri::command]
fn get_saved_providers() -> Result<Vec<String>, String> {
    Ok(credentials::saved_providers())
}

/* -------------------------------------------------------------------------- */
/* Provider commands                                                          */
/* -------------------------------------------------------------------------- */

#[tauri::command]
async fn test_connection(request: ConnectionRequest) -> Result<providers::ConnectionResult, String> {
    let Some(spec) = providers::find(&request.provider) else {
        return Ok(providers::ConnectionResult {
            ok: false,
            message: "Unknown AI provider.".to_string(),
            latency_ms: None,
        });
    };
    let typed = request
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .map(str::to_string);
    // When no API key was typed and a subscription is signed in, verify the
    // connection against that subscription (Claude or ChatGPT/Codex).
    if typed.is_none() && spec.needs_key && subscriptions::is_signed_in(&request.provider) {
        let (ok, message, latency_ms) = subscriptions::test(&request.provider, &request.model).await;
        return Ok(providers::ConnectionResult { ok, message, latency_ms });
    }
    let resolved = if spec.needs_key {
        match typed {
            Some(key) => Some(key),
            None => credentials::get_key(&request.provider),
        }
    } else {
        None
    };
    Ok(providers::test_connection(&request, resolved.as_deref()).await)
}

#[tauri::command]
async fn list_provider_models(request: providers::ModelListRequest) -> Result<providers::ModelListResult, String> {
    let typed = request
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .map(str::to_string);
    if typed.is_none() && subscriptions::is_signed_in(&request.provider) {
        return match subscriptions::list_models(&request.provider).await {
            Ok(ids) => {
                let models: Vec<providers::ModelInfo> = ids
                    .into_iter()
                    .map(|id| providers::ModelInfo { id, category: "chat".to_string() })
                    .collect();
                let count = models.len();
                Ok(providers::ModelListResult {
                    ok: true,
                    models,
                    message: format!("{} chat models reported by your subscription.", count),
                })
            }
            Err(message) => Ok(providers::ModelListResult {
                ok: false,
                models: Vec::new(),
                message,
            }),
        };
    }
    let resolved = match typed {
        Some(key) => Some(key),
        None => credentials::get_key(&request.provider),
    };
    Ok(providers::list_models(&request, resolved.as_deref()).await)
}

#[tauri::command]
fn subscription_status(provider: String) -> subscriptions::SubscriptionStatus {
    subscriptions::status(&provider)
}

#[tauri::command]
async fn subscription_login(provider: String) -> Result<subscriptions::SubscriptionStatus, String> {
    subscriptions::login(&provider).await
}

#[tauri::command]
fn subscription_logout(provider: String) -> Result<(), String> {
    subscriptions::sign_out(&provider)
}

#[tauri::command]
fn save_api_key(provider: String, api_key: String) -> Result<(), String> {
    credentials::save_key(&provider, &api_key)
}

fn sanitize_provider_config(mut config: ProviderConfig) -> Result<ProviderConfig, String> {
    let spec = providers::find(&config.provider)
        .ok_or_else(|| "Unknown AI provider. Choose one of the listed providers.".to_string())?;
    if providers::is_realtime_voice_model(&config.model) {
        return Err(format!(
            "{} is a real-time voice model and cannot run text tasks. Choose a chat model such as {} for {}.",
            config.model, spec.models[0], spec.display_name
        ));
    }
    let subscription_model = subscriptions::is_signed_in(&config.provider)
        && providers::is_valid_model_id(&config.model)
        && !providers::is_realtime_voice_model(&config.model);
    if !providers::accepts_model(spec, &config.model) && !subscription_model {
        return Err(format!("The selected model is not available for {}.", spec.display_name));
    }
    if spec.needs_base_url {
        let base = config.base_url.as_deref().map(str::trim).unwrap_or("");
        if base.is_empty() {
            return Err("Enter the provider Base URL.".to_string());
        }
        if !providers::is_valid_http_url(base) {
            return Err("The Base URL must be a valid http(s) URL.".to_string());
        }
        config.base_url = Some(base.trim_end_matches('/').to_string());
    } else {
        config.base_url = None;
    }

    let has_key = credentials::has_credential(&config.provider);
    if config.verified && spec.needs_key && !has_key {
        return Err(format!("Test and save an API key or subscription sign-in for {} before saving it as verified.", spec.display_name));
    }
    if config.is_active && !config.verified {
        return Err(format!("Verify the {} connection before making it your active provider.", spec.display_name));
    }
    if !config.verified {
        config.latency_ms = None;
    }
    config.has_key = has_key;
    Ok(config)
}

#[tauri::command]
fn list_provider_configs(state: State<'_, AppState>) -> Result<Vec<ProviderConfig>, String> {
    let configs = state.db.list_provider_configs()?;
    let mut out = Vec::with_capacity(configs.len());
    for mut config in configs {
        config.has_key = credentials::has_credential(&config.provider);
        if config.verified && providers::find(&config.provider).map(|s| s.needs_key).unwrap_or(false) && !config.has_key {
            state.db.mark_provider_unverified(&config.provider)?;
            config.verified = false;
            config.latency_ms = None;
        }
        out.push(config);
    }
    Ok(out)
}

#[tauri::command]
fn save_provider_config(state: State<'_, AppState>, config: ProviderConfig) -> Result<ProviderConfig, String> {
    let config = sanitize_provider_config(config)?;
    state.db.save_provider_config(&config)?;
    Ok(config)
}

/* -------------------------------------------------------------------------- */
/* Preferences commands                                                       */
/* -------------------------------------------------------------------------- */

fn load_preferences(state: &AppState) -> Result<Preferences, String> {
    let raw = state.db.get_preference_raw(prefs::PREFERENCES_KEY)?;
    let mut preferences = Preferences::from_json(raw.as_deref());
    // The registry is the source of truth for startup registration.
    let actual_startup = prefs::startup_registered();
    if preferences.launch_at_startup != actual_startup {
        preferences.launch_at_startup = actual_startup;
        let json = serde_json::to_string(&preferences).map_err(|e| format!("Could not encode preferences: {e}"))?;
        state.db.set_preference_raw(prefs::PREFERENCES_KEY, &json)?;
    }
    Ok(preferences)
}

#[tauri::command]
fn get_preferences(state: State<'_, AppState>) -> Result<Preferences, String> {
    load_preferences(&state)
}

#[tauri::command]
fn update_preferences(app: AppHandle, state: State<'_, AppState>, preferences: Preferences) -> Result<Preferences, String> {
    let actual_startup = prefs::startup_registered();
    if preferences.launch_at_startup != actual_startup {
        prefs::apply_launch_at_startup(preferences.launch_at_startup)?;
    }
    let json = serde_json::to_string(&preferences).map_err(|e| format!("Could not encode preferences: {e}"))?;
    state.db.set_preference_raw(prefs::PREFERENCES_KEY, &json)?;
    if let Err(error) = app.emit(PREFERENCES_EVENT, &preferences) {
        eprintln!("[aero] could not emit preference update: {error}");
    }
    Ok(preferences)
}

/* -------------------------------------------------------------------------- */
/* Dashboard and task commands                                                */
/* -------------------------------------------------------------------------- */

#[tauri::command]
fn get_app_overview(app: AppHandle, state: State<'_, AppState>) -> Result<AppOverview, String> {
    let onboarding_state = onboarding::load(&app)?.unwrap_or_default();
    let provider = state.db.get_active_provider_config()?.map(hydrate_config);
    Ok(AppOverview {
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        onboarding_completed: onboarding_state.completed,
        provider,
        permissions: onboarding_state.permissions,
        db_path: state.db.path().display().to_string(),
        shortcut_registered: state.shortcut_ok.load(Ordering::SeqCst),
    })
}

#[tauri::command]
fn submit_task(app: AppHandle, state: State<'_, AppState>, prompt: String) -> Result<TaskRecord, String> {
    tasks::submit_task(&app, Arc::clone(&state.db), Arc::clone(&state.tasks), &prompt)
}

#[tauri::command]
fn list_tasks(state: State<'_, AppState>, limit: Option<u32>) -> Result<Vec<TaskRecord>, String> {
    state.db.list_tasks(limit)
}

#[tauri::command]
fn get_task(state: State<'_, AppState>, id: String) -> Result<Option<TaskRecord>, String> {
    state.db.get_task(&id)
}

#[tauri::command]
fn cancel_task(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<bool, String> {
    if state.tasks.cancel(&id) {
        return Ok(true);
    }
    // Not in the in-memory map: if the row still claims to be live, settle it
    // as cancelled so history never gets stuck.
    if let Some(mut task) = state.db.get_task(&id)? {
        if task.status == "queued" || task.status == "running" {
            let now = onboarding::now_iso();
            task.status = "cancelled".to_string();
            task.stage = "Stopped".to_string();
            task.summary = "Task stopped before completion.".to_string();
            task.updated_at = now.clone();
            task.completed_at = Some(now);
            state.db.update_task(&task)?;
            let _ = app.emit(tasks::TASK_EVENT, &task);
            return Ok(true);
        }
    }
    Ok(false)
}

#[tauri::command]
async fn delete_task(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<bool, String> {
    if state.tasks.cancel(&id) {
        // Give the worker a moment to unwind so it does not log a missing row.
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let deleted = state.db.delete_task(&id)?;
    if deleted {
        let _ = app.emit(TASK_DELETED_EVENT, &id);
    }
    Ok(deleted)
}

#[tauri::command]
async fn clear_task_history(app: AppHandle, state: State<'_, AppState>) -> Result<usize, String> {
    state.tasks.cancel_all();
    if state.tasks.active_count() > 0 {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let cleared = state.db.clear_tasks()?;
    let _ = app.emit(TASK_CLEARED_EVENT, ());
    Ok(cleared)
}

fn stop_voice(state: &AppState, app: &AppHandle) {
    let session = state
        .voice
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .take();
    if let Some(session) = session {
        voice::stop(session);
    }
    let _ = app.emit(voice::VOICE_STATE_EVENT, voice::VoiceState { state: "stopped" });
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceStatus {
    /// A Groq key saved by this user is available.
    pub has_groq_key: bool,
    /// "saved" (Credential Manager) or "none".
    pub groq_source: String,
    pub groq_model: String,
    /// "groq" when transcription uses Groq, otherwise "windows".
    pub engine: String,
}

fn voice_status() -> VoiceStatus {
    let source = if credentials::saved_voice_key().is_some() {
        "saved"
    } else {
        "none"
    };
    VoiceStatus {
        has_groq_key: source != "none",
        groq_source: source.to_string(),
        groq_model: voice::GROQ_STT_MODEL.to_string(),
        engine: if source != "none" { "groq" } else { "windows" }.to_string(),
    }
}

#[tauri::command]
fn get_voice_status() -> VoiceStatus {
    voice_status()
}

/// Opens Groq's API key page so the user can create their own voice key.
#[tauri::command]
fn open_groq_console() -> Result<(), String> {
    desktop::launch_external_url("https://console.groq.com/keys")
}

#[tauri::command]
fn save_groq_voice_key(api_key: String) -> Result<VoiceStatus, String> {
    credentials::save_voice_key(&api_key)?;
    Ok(voice_status())
}

#[tauri::command]
fn clear_groq_voice_key() -> Result<VoiceStatus, String> {
    credentials::delete_voice_key()?;
    Ok(voice_status())
}

#[tauri::command]
async fn start_voice_listening(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    {
        let mut slot = state.voice.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(session) = slot.as_ref() {
            if session.is_active() {
                drop(slot);
                let _ = app.emit(voice::VOICE_STATE_EVENT, voice::VoiceState { state: "listening" });
                return Ok(());
            }
            // A Groq recording that already auto-stopped is no longer active.
            slot.take();
        }
    }

    // WinRT waits and microphone setup are blocking, so create the session off
    // the async worker's critical path and then publish it as the single
    // active session. A saved Groq key selects Groq Whisper.
    let groq_key = credentials::get_voice_key();
    let app_for_start = app.clone();
    let session = if let Some(key) = groq_key {
        tauri::async_runtime::spawn_blocking(move || voice::start_groq(&app_for_start, key))
            .await
            .map_err(|_| "Voice input could not start. Type your command instead.".to_string())??
    } else {
        tauri::async_runtime::spawn_blocking(move || voice::start(&app_for_start))
            .await
            .map_err(|_| "Voice input could not start. Type your command instead.".to_string())??
    };

    let mut slot = state.voice.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if slot.is_some() {
        drop(slot);
        voice::stop(session);
        return Ok(());
    }
    *slot = Some(session);
    drop(slot);
    let _ = app.emit(voice::VOICE_STATE_EVENT, voice::VoiceState { state: "listening" });
    Ok(())
}

#[tauri::command]
fn stop_voice_listening(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    stop_voice(&state, &app);
    Ok(())
}

/* -------------------------------------------------------------------------- */
/* Window and launcher commands                                               */
/* -------------------------------------------------------------------------- */

fn is_onboarding_complete(app: &AppHandle) -> bool {
    matches!(onboarding::load(app), Ok(Some(state)) if state.completed)
}

fn hide_launcher_window(app: &AppHandle) -> Result<(), String> {
    if let Some(state) = app.try_state::<AppState>() {
        stop_voice(&state, app);
    }
    let window = app
        .get_webview_window("launcher")
        .ok_or_else(|| "The AERO launcher window is not available.".to_string())?;
    let _ = window.emit(LAUNCHER_HIDE_EVENT, ());
    window.hide().map_err(|e| format!("Could not hide the AERO launcher: {e}"))
}

fn show_launcher_window(app: &AppHandle) -> Result<(), String> {
    if !is_onboarding_complete(app) {
        return Err("Finish onboarding before opening the AERO launcher.".to_string());
    }
    let window = app
        .get_webview_window("launcher")
        .ok_or_else(|| "The AERO launcher window is not available.".to_string())?;
    let _ = window.unminimize();
    window.show().map_err(|e| format!("Could not show the AERO launcher: {e}"))?;
    let _ = window.set_focus();
    let _ = window.emit(LAUNCHER_OPEN_EVENT, ());
    Ok(())
}

fn toggle_launcher(app: &AppHandle) -> Result<(), String> {
    if !is_onboarding_complete(app) {
        // During onboarding Ctrl+Space simply brings the setup window forward.
        if let Some(main) = app.get_webview_window("main") {
            let _ = main.unminimize();
            let _ = main.show();
            let _ = main.set_focus();
        }
        return Ok(());
    }
    let window = app
        .get_webview_window("launcher")
        .ok_or_else(|| "The AERO launcher window is not available.".to_string())?;
    if window.is_visible().unwrap_or(false) {
        hide_launcher_window(app)
    } else {
        show_launcher_window(app)
    }
}

#[tauri::command]
fn show_launcher(app: AppHandle) -> Result<(), String> {
    show_launcher_window(&app)
}

#[tauri::command]
fn hide_launcher(app: AppHandle) -> Result<(), String> {
    hide_launcher_window(&app)
}

/// Resizes the launcher between its normal height and the compact execution
/// height, keeping it anchored in the centre of the screen.
#[tauri::command]
fn set_launcher_compact(app: AppHandle, compact: bool) -> Result<(), String> {
    let window = app
        .get_webview_window("launcher")
        .ok_or_else(|| "The AERO launcher window is not available.".to_string())?;
    let height = if compact { LAUNCHER_HEIGHT_COMPACT } else { LAUNCHER_HEIGHT_NORMAL };
    window
        .set_size(tauri::Size::Logical(tauri::LogicalSize::new(LAUNCHER_WIDTH, height)))
        .map_err(|e| format!("Could not resize the AERO launcher: {e}"))?;
    // While a task is executing the compact launcher is no longer always on
    // top and docks in a corner, so it cannot cover or intercept clicks meant
    // for the app AERO is automating. When the task ends it returns to the
    // centre, always on top.
    let _ = window.set_always_on_top(!compact);
    if compact {
        if let (Ok(Some(monitor)), Ok(size)) = (window.primary_monitor(), window.outer_size()) {
            let area = monitor.size();
            let origin = monitor.position();
            let scale = monitor.scale_factor();
            let margin_x = (16.0 * scale) as i32;
            let margin_y = (72.0 * scale) as i32;
            let x = origin.x + area.width as i32 - size.width as i32 - margin_x;
            let y = origin.y + area.height as i32 - size.height as i32 - margin_y;
            let _ = window.set_position(tauri::Position::Physical(tauri::PhysicalPosition::new(x, y)));
        }
    } else {
        let _ = window.center();
    }
    Ok(())
}

/// Returns the overlay's current state so a freshly loaded overlay window can
/// sync even if it missed an event while it was starting up.
#[tauri::command]
fn overlay_snapshot() -> overlay::Snapshot {
    overlay::snapshot()
}

/* -------------------------------------------------------------------------- */
/* Application entry point                                                    */
/* -------------------------------------------------------------------------- */

pub fn run() {
    tauri::Builder::default()
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state() == ShortcutState::Pressed {
                        if let Err(error) = toggle_launcher(app) {
                            eprintln!("[aero] launcher shortcut failed: {error}");
                        }
                    }
                })
                .build(),
        )
        .setup(|app| {
            let db_path = app
                .path()
                .app_data_dir()
                .map_err(|e| format!("Could not locate the AERO data folder: {e}"))?
                .join("aero.db");
            let database = Database::open(&db_path)?;
            if let Err(error) = database.recover_interrupted_tasks() {
                eprintln!("[aero] task recovery warning: {error}");
            }
            app.manage(AppState {
                db: Arc::new(database),
                tasks: Arc::new(tasks::TaskManager::new()),
                shortcut_ok: AtomicBool::new(false),
                voice: Mutex::new(None),
            });

            let shortcut = Shortcut::new(Some(Modifiers::CONTROL), Code::Space);
            let registered = app.global_shortcut().register(shortcut);
            match &registered {
                Ok(()) => {
                    app.state::<AppState>().shortcut_ok.store(true, Ordering::SeqCst);
                }
                Err(error) => {
                    eprintln!("[aero] Ctrl+Space global shortcut could not be registered: {error}");
                }
            }
            if let Err(error) = overlay::attach(app.handle()) {
                eprintln!("[aero] overlay unavailable: {error}");
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            load_onboarding_state,
            save_onboarding_state,
            launch_aero,
            reset_onboarding_state,
            get_saved_providers,
            test_connection,
            list_provider_models,
            save_api_key,
            subscription_status,
            subscription_login,
            subscription_logout,
            list_provider_configs,
            save_provider_config,
            get_preferences,
            update_preferences,
            get_app_overview,
            submit_task,
            list_tasks,
            get_task,
            cancel_task,
            delete_task,
            clear_task_history,
            show_launcher,
            hide_launcher,
            set_launcher_compact,
            get_voice_status,
            save_groq_voice_key,
            clear_groq_voice_key,
            open_groq_console,
            start_voice_listening,
            stop_voice_listening,
            overlay_snapshot,
        ])
        .run(tauri::generate_context!())
        .expect("error while running AERO");
}
