//! Task runner: accepts launcher submissions, executes them against the active
//! AI provider, persists every state change in SQLite and streams updates to
//! all windows through the `task://updated` Tauri event.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};

use tauri::{AppHandle, Emitter};
use tokio::sync::oneshot;
use uuid::Uuid;

use crate::credentials;
use crate::db::{Database, TaskRecord};
use crate::desktop;
use crate::onboarding::now_iso;
use crate::overlay;
use crate::providers;
use crate::screen;
use crate::subscriptions;

pub const TASK_EVENT: &str = "task://updated";
const EMPTY_ARE_YOU_DONE: &str = "Task stopped before completion.";

#[derive(Default)]
pub struct TaskManager {
    active: Mutex<HashMap<String, oneshot::Sender<()>>>,
}

impl TaskManager {
    pub fn new() -> Self {
        Self::default()
    }

    fn register(&self, id: &str, cancel: oneshot::Sender<()>) {
        self.active
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(id.to_string(), cancel);
    }

    fn remove(&self, id: &str) {
        self.active
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(id);
    }

    /// Requests cancellation. Returns false when the task already finished or
    /// is unknown.
    pub fn cancel(&self, id: &str) -> bool {
        let sender = self
            .active
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(id);
        match sender {
            Some(tx) => {
                let _ = tx.send(());
                true
            }
            None => false,
        }
    }

    pub fn cancel_all(&self) -> usize {
        let drained: Vec<(String, oneshot::Sender<()>)> = self
            .active
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .drain()
            .collect();
        let count = drained.len();
        for (_, tx) in drained {
            let _ = tx.send(());
        }
        count
    }

    pub fn active_count(&self) -> usize {
        self.active
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .len()
    }
}

/// Collapses whitespace and shortens text for task titles and row summaries.
pub fn condense(text: &str, max_chars: usize) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= max_chars {
        collapsed
    } else {
        let take = max_chars.saturating_sub(1);
        let mut out: String = collapsed.chars().take(take).collect();
        out.push('…');
        out
    }
}

/// A readable title derived from the user's request.
pub fn title_from_prompt(prompt: &str) -> String {
    let collapsed = prompt.split_whitespace().collect::<Vec<_>>().join(" ");
    let without_prefix = collapsed
        .trim_start_matches(|c: char| c == '-' || c == '*' || c == '>' || c.is_whitespace())
        .trim();
    let title = condense(without_prefix, 64);
    let trimmed = title.trim_end_matches(['.', '!', '?', ';', ':']).trim();
    if trimmed.is_empty() {
        "New task".to_string()
    } else {
        // Preserve a natural first word's capitalisation but make lowercase
        // starts look intentional in the activity list.
        let mut chars = trimmed.chars();
        match chars.next() {
            Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
            None => "New task".to_string(),
        }
    }
}

/// One-line summary for cards and the compact launcher, taken from the first
/// meaningful line of a model response with light Markdown stripped.
pub fn summarize_result(text: &str, max_chars: usize) -> String {
    for line in text.lines() {
        let cleaned = line
            .trim()
            .trim_start_matches(|c: char| {
                c == '#' || c == '-' || c == '*' || c == '>' || c == '+' || c == ' ' || c == '\t'
            })
            .replace("**", "")
            .replace("__", "")
            .replace('`', "");
        let cleaned = cleaned.trim();
        if !cleaned.is_empty() && !cleaned.chars().all(|c| c == '-' || c == '=' || c == '|') {
            return condense(cleaned, max_chars);
        }
    }
    "Completed".to_string()
}

fn persist_and_emit(app: &AppHandle, db: &Arc<Database>, task: &TaskRecord) -> Result<(), String> {
    db.update_task(task)?;
    if let Err(error) = app.emit(TASK_EVENT, task) {
        eprintln!("[aero] could not emit task update: {error}");
    }
    Ok(())
}

/// Creates a task record, persists it as queued and starts its worker.
pub fn submit_task(
    app: &AppHandle,
    db: Arc<Database>,
    manager: Arc<TaskManager>,
    prompt: &str,
) -> Result<TaskRecord, String> {
    let prompt = prompt.trim();
    if prompt.is_empty() {
        return Err("Type or say a task first.".to_string());
    }
    if prompt.chars().count() > 20_000 {
        return Err("That task is too long. Shorten it to 20,000 characters or fewer.".to_string());
    }

    // Fail fast with a clear message when AERO is not connected yet.
    let Some(config) = db.get_active_provider_config()? else {
        return Err("AERO isn't connected to an AI provider yet. Finish onboarding or choose one in AI Providers.".to_string());
    };
    let Some(spec) = providers::find(&config.provider) else {
        return Err("The active AI provider is not recognised. Update it in AI Providers.".to_string());
    };
    if !config.verified {
        return Err(format!("{} is not verified. Test and save it in AI Providers before running tasks.", spec.display_name));
    }
    if spec.needs_key && !credentials::has_credential(&config.provider) {
        return Err(format!("No API key or subscription sign-in is saved for {}. Add one in AI Providers and try again.", spec.display_name));
    }
    if spec.needs_base_url {
        let base = config.base_url.as_deref().map(str::trim).unwrap_or("");
        if base.is_empty() || !providers::is_valid_http_url(base) {
            return Err(format!("The Base URL for {} is missing or invalid. Fix it in AI Providers.", spec.display_name));
        }
    }

    let now = now_iso();
    let task = TaskRecord {
        id: Uuid::new_v4().to_string(),
        title: title_from_prompt(prompt),
        prompt: prompt.to_string(),
        status: "queued".to_string(),
        stage: "Queued".to_string(),
        summary: "Waiting to start…".to_string(),
        result: String::new(),
        error: None,
        provider: Some(config.provider.clone()),
        model: Some(config.model.clone()),
        created_at: now.clone(),
        updated_at: now,
        completed_at: None,
    };

    db.insert_task(&task)?;
    if let Err(error) = app.emit(TASK_EVENT, &task) {
        eprintln!("[aero] could not emit queued task: {error}");
    }

    let (cancel_tx, cancel_rx) = oneshot::channel::<()>();
    manager.register(&task.id, cancel_tx);

    let app_handle = app.clone();
    let task_clone = task.clone();
    let db_clone = Arc::clone(&db);
    let manager_clone = Arc::clone(&manager);
    tauri::async_runtime::spawn(async move {
        run_task(app_handle, db_clone, manager_clone, task_clone, cancel_rx).await;
    });

    Ok(task)
}

const MAX_AGENT_STEPS: usize = 32;
const MAX_OBSERVATION_ELEMENTS: usize = 85;

static VISION_BLOCKED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

fn vision_blocked(key: &str) -> bool {
    VISION_BLOCKED
        .get_or_init(|| Mutex::new(HashSet::new()))
        .lock()
        .map(|set| set.contains(key))
        .unwrap_or(false)
}

fn mark_vision_blocked(key: &str) {
    if let Ok(mut set) = VISION_BLOCKED.get_or_init(|| Mutex::new(HashSet::new())).lock() {
        set.insert(key.to_string());
    }
}

fn agent_prompt(user_request: &str, history: &[String], step: usize, observation: &screen::Observation) -> String {
    let mut prompt = String::new();
    prompt.push_str("User request:\n");
    prompt.push_str(user_request.trim());
    prompt.push_str("\n\n");
    if step == 0 || history.is_empty() {
        prompt.push_str("No actions have been taken yet. Look at the screenshot and the UI Automation controls, then reply with the first JSON tool call (or a short batch of calls).\n\n");
    } else {
        prompt.push_str("Actions taken so far and their real results:\n");
        for entry in history {
            prompt.push_str(entry);
            prompt.push('\n');
        }
        prompt.push_str("\nReply with the next JSON tool call (or a short batch), or call finish once the request is complete and confirmed by the screen observation.\n\n");
    }
    prompt.push_str("CURRENT SCREEN OBSERVATION (fresh, captured just now):\n");
    prompt.push_str(&observation.summary(MAX_OBSERVATION_ELEMENTS));
    if let Some(error) = &observation.image_error {
        prompt.push_str(&format!("Screenshot note: {error}\n"));
    }
    prompt
}

/// Maximum time to wait after an action for the desktop to visibly settle.
/// The runner polls a cheap screen signature and continues as soon as a change
/// is seen, so these are upper bounds rather than fixed sleeps.
fn settle_ms_for(tool: &str, _seconds: Option<f64>) -> u64 {
    match tool {
        "open_app" => 2_600,
        "open_path" | "open_url" => 2_200,
        "click" | "click_element" => 1_100,
        "press_keys" | "type_text" => 900,
        "scroll" => 700,
        "wait" => 250,
        _ => 500,
    }
}

/// Short pause between calls inside one batched model reply.
fn intra_batch_delay(tool: &str) -> u64 {
    match tool {
        "type_text" | "press_keys" => 120,
        "click" | "click_element" => 260,
        "scroll" | "wait" => 80,
        _ => 220,
    }
}

/// Polls a cheap screen fingerprint (foreground title + low-resolution hash)
/// until the screen changes or `max_ms` elapses. Returns true when a change
/// was detected, which lets the agent continue immediately instead of always
/// sitting through a fixed settle delay.
fn wait_for_visible_change(before_title: &str, before_class: &str, before_hash: Option<u64>, max_ms: u64) -> bool {
    let started = std::time::Instant::now();
    loop {
        std::thread::sleep(std::time::Duration::from_millis(55));
        let (title, class) = desktop::foreground_signature();
        let hash = screen::quick_screen_hash();
        let title_changed = title.trim() != before_title.trim() || class.trim() != before_class.trim();
        let image_changed = match (before_hash, hash) {
            (Some(before), Some(now)) => (before ^ now).count_ones() > 3,
            _ => false,
        };
        if title_changed || image_changed {
            // Give the freshly painted frame a tiny moment to finish drawing.
            std::thread::sleep(std::time::Duration::from_millis(70));
            return true;
        }
        if started.elapsed().as_millis() as u64 >= max_ms {
            return false;
        }
    }
}

/// True when the request says the needed page or window is already open.
fn mentions_already_open(prompt: &str) -> bool {
    let p = prompt.to_ascii_lowercase();
    [
        "already open",
        "already opened",
        "is open",
        "are open",
        "opened up",
        "open up in",
        "current window",
        "this window",
        "current page",
        "this page",
        "current tab",
        "this tab",
        "on my screen",
    ]
    .iter()
    .any(|hint| p.contains(hint))
}

fn opens_new_window(tool: &str) -> bool {
    matches!(tool.trim(), "open_app" | "open_url" | "open_path")
}

/// Some OpenAI-compatible endpoints reject image content for text-only models,
/// and some vision endpoints are temporarily unable to screen images. When the
/// image-attached request fails for those reasons the agent retries once
/// without the screenshot, remembers that for this provider/model, and keeps
/// working from UI Automation, keyboard and mouse tools.
fn is_image_unsupported_error(message: &str) -> bool {
    let text = message.to_ascii_lowercase();
    let mentions_image_problem = text.contains("image")
        && (text.contains("support")
            || text.contains("invalid")
            || text.contains("unrecognized")
            || text.contains("unknown")
            || text.contains("modality")
            || text.contains("vision")
            || text.contains("only"));
    mentions_image_problem || text.contains("safety screening")
}

/// Stable identity of a tool call, used to block repeating an action that
/// already produced no visible change (the clicking loop failure mode).
fn action_signature(action: &desktop::AgentAction) -> String {
    format!(
        "{}|{}|{}|{}|{}|{}|{}|{}|{}|{:?}|{:?}|{}|{}|{}",
        action.tool.trim(),
        action.name.as_deref().unwrap_or(""),
        action.app.as_deref().unwrap_or(""),
        action.path.as_deref().unwrap_or(""),
        action.url.as_deref().unwrap_or(""),
        action.keys.as_deref().unwrap_or(""),
        action.text.as_deref().unwrap_or(""),
        action.x.map(|v| v.to_string()).unwrap_or_default(),
        action.y.map(|v| v.to_string()).unwrap_or_default(),
        action.clicks,
        action.amount,
        action.button.as_deref().unwrap_or(""),
        action.direction.as_deref().unwrap_or(""),
        action.role.as_deref().unwrap_or(""),
    )
}

/// Desktop agent loop, independent of Tauri so it can be tested against a
/// local provider stub.
///
/// Each turn: capture screenshot + UI Automation -> send both to the model ->
/// model returns one tool call or a short batch -> Rust performs the steps ->
/// wait briefly -> capture again and report whether the screen actually
/// changed. Repeating an action that produced no visible change is blocked.
async fn run_agent_loop(
    task_prompt: &str,
    provider: &str,
    model: &str,
    base_url: Option<&str>,
    api_key: Option<&str>,
    subscription: bool,
    mut on_progress: impl FnMut(&str, &str),
    on_phase: impl Fn(&str),
    on_thought: impl Fn(&str),
) -> Result<String, String> {
    let mut history: Vec<String> = Vec::new();
    let vision_key = format!("{provider}|{model}");
    let mut attach_images = provider != "ollama" && !vision_blocked(&vision_key);
    let mut observation = screen::observe_with_image(attach_images);
    let mut failed_signatures: HashSet<String> = HashSet::new();
    let prompt_says_open = mentions_already_open(task_prompt);

    for step in 0..=MAX_AGENT_STEPS {
        if step == 0 {
            on_progress("Looking at your screen", "Reading the foreground window and its controls...");
        } else {
            let summary = history
                .last()
                .map(|line| condense(line.trim_start_matches("- "), 150))
                .unwrap_or_else(|| "Working on your desktop...".to_string());
            on_progress("Working on your desktop", &summary);
        }
        on_phase("thinking");

        let prompt = agent_prompt(task_prompt, &history, step, &observation);
        let image = if attach_images { observation.image_data_url.as_deref() } else { None };
        let turn = async {
            if subscription {
                providers::complete_agent_turn_subscription(provider, model, &prompt, image).await
            } else {
                providers::complete_agent_turn(provider, model, base_url, api_key, &prompt, image).await
            }
        };
        let reply = match turn.await {
            Ok(reply) => reply,
            Err(error) if image.is_some() && is_image_unsupported_error(&error) => {
                // Remember for this provider/model so the next task skips the
                // doomed image attempt and starts faster.
                attach_images = false;
                mark_vision_blocked(&vision_key);
                if subscription {
                    providers::complete_agent_turn_subscription(provider, model, &prompt, None).await?
                } else {
                    providers::complete_agent_turn(provider, model, base_url, api_key, &prompt, None).await?
                }
            }
            Err(error) => return Err(error),
        };

        // The model's own sentence about what it is doing or about to do is
        // what the ghost cursor's bubble shows. An empty sentence keeps the
        // previous bubble text so the bubble never sits blank.
        on_thought(&desktop::reply_prose(&reply));

        // A reply without a JSON tool call is a normal answer (writing,
        // explaining, answering a question): return it as the finished result.
        let Some(actions) = desktop::parse_actions(&reply) else {
            return Ok(reply.trim().to_string());
        };

        if actions.len() == 1 && actions[0].tool.trim() == "finish" {
            let message = actions[0]
                .message
                .clone()
                .filter(|text| !text.trim().is_empty())
                .unwrap_or_else(|| "Done.".to_string());
            return Ok(if history.is_empty() {
                message
            } else {
                format!("{message}\n\nActions taken:\n{}", history.join("\n"))
            });
        }

        let first_label = actions[0].describe();
        let batch_label = if actions.len() == 1 {
            first_label.clone()
        } else {
            format!("{first_label} (+{} more steps)", actions.len() - 1)
        };
        on_progress(&batch_label, &format!("{batch_label}..."));

        let batch_signature = actions.iter().map(action_signature).collect::<Vec<_>>().join("|");
        if failed_signatures.contains(&batch_signature) {
            history.push(format!(
                "- Step {}: {} -> ERROR: Blocked a repeated action because an identical earlier attempt made no visible change. Do not repeat it; use a different tool or control, for example click_element, or press_keys ctrl+l then type a URL.",
                step + 1,
                batch_label
            ));
            if step == MAX_AGENT_STEPS {
                return Ok(format!(
                    "I stopped because the same action kept making no visible change. Tell me if you want me to try another approach.\n\nActions taken:\n{}",
                    history.join("\n")
                ));
            }
            continue;
        }

        let mut outcomes: Vec<String> = Vec::new();
        let mut finished_message: Option<String> = None;
        let mut failed = false;
        let mut last_tool = String::new();
        let mut last_seconds: Option<f64> = None;
        let (before_title, before_class) = desktop::foreground_signature();
        let before_hash = screen::quick_screen_hash();
        on_phase("acting");

        for (index, action) in actions.iter().enumerate() {
            if action.tool.trim() == "finish" {
                finished_message = Some(
                    action
                        .message
                        .clone()
                        .filter(|text| !text.trim().is_empty())
                        .unwrap_or_else(|| "Done.".to_string()),
                );
                break;
            }
            let label = action.describe();
            // The user told AERO the page/app is already open: never open a
            // second window, inspect the one they are looking at instead.
            if prompt_says_open && opens_new_window(&action.tool) {
                outcomes.push(format!(
                    "{label} -> ERROR: Blocked opening a new window because the user says this is already open. Use the current window instead (scroll, click_element, read the UI Automation text)."
                ));
                continue;
            }
            let outcome = match desktop::run_action(action) {
                Ok(text) => text,
                Err(error) => format!("ERROR: {error}"),
            };
            let is_error = outcome.starts_with("ERROR");
            outcomes.push(format!("{label} -> {outcome}"));
            last_tool = action.tool.trim().to_string();
            last_seconds = action.seconds;
            if is_error {
                failed = true;
                break;
            }
            if index + 1 < actions.len() {
                std::thread::sleep(std::time::Duration::from_millis(intra_batch_delay(&last_tool)));
            }
        }

        // Verification: wait only until the UI visibly settles (polling a
        // cheap fingerprint up to the per-tool maximum), then capture the real
        // new state and tell the model whether anything actually changed.
        let settle_max = settle_ms_for(&last_tool, last_seconds);
        if let Some(seconds) = last_seconds {
            if last_tool == "wait" {
                let _ = seconds;
            }
        }
        wait_for_visible_change(&before_title, &before_class, before_hash, settle_max);
        let after = screen::observe_with_image(attach_images);
        let change_note = observation.describe_change(&after);
        if !failed && finished_message.is_none() && change_note.starts_with("No visible change") {
            failed_signatures.insert(batch_signature.clone());
        }
        let joined_outcomes = if outcomes.is_empty() {
            "No action was run.".to_string()
        } else {
            outcomes.join(" ; ")
        };
        history.push(format!(
            "- Step {}: {} -> {} {}",
            step + 1,
            batch_label,
            joined_outcomes,
            change_note
        ));
        observation = after;

        if let Some(message) = finished_message {
            return Ok(format!("{message}\n\nActions taken:\n{}", history.join("\n")));
        }

        if step == MAX_AGENT_STEPS {
            return Ok(format!(
                "I carried out the actions below but stopped before the task was confirmed finished. Tell me if you want me to keep going.\n\nActions taken:\n{}",
                history.join("\n")
            ));
        }
    }
    Err("The desktop agent stopped unexpectedly.".to_string())
}

async fn execute_task(app: &AppHandle, db: &Arc<Database>, task: &mut TaskRecord) -> Result<String, String> {
    task.status = "running".to_string();
    task.stage = "Getting ready".to_string();
    task.summary = "Getting ready...".to_string();
    task.updated_at = now_iso();
    persist_and_emit(app, db, task)?;

    let config = db
        .get_active_provider_config()?
        .ok_or_else(|| "AERO isn't connected to an AI provider yet. Choose one in AI Providers.".to_string())?;
    let spec = providers::find(&config.provider)
        .ok_or_else(|| "The active AI provider is not recognised. Update it in AI Providers.".to_string())?;
    if !config.verified {
        return Err(format!(
            "{} is not verified. Test and save it in AI Providers before running tasks.",
            spec.display_name
        ));
    }

    let use_subscription = subscriptions::is_signed_in(&config.provider);
    let key = if use_subscription {
        None
    } else if spec.needs_key {
        Some(
            credentials::get_key(&config.provider)
                .ok_or_else(|| format!("No API key or subscription sign-in is saved for {}. Add one in AI Providers and try again.", spec.display_name))?,
        )
    } else {
        None
    };

    task.provider = Some(config.provider.clone());
    task.model = Some(config.model.clone());
    // A new task starts with a fresh target window; it is set again whenever
    // the agent opens an app, folder or URL.
    desktop::clear_agent_target();

    // Deterministic fast path for unambiguous one-line requests such as
    // "Open File Explorer": no model round trip and no chance of a refusal.
    if let Some((label, outcome)) = desktop::fast_open_intent(&task.prompt) {
        overlay::say(&label);
        task.stage = label.clone();
        task.summary = outcome.clone();
        task.updated_at = now_iso();
        persist_and_emit(app, db, task)?;
        return Ok(format!("{outcome}\n\nActions taken:\n- {label}: {outcome}"));
    }

    task.stage = format!("Contacting {}", spec.display_name);
    task.summary = format!("Contacting {} - {}", spec.display_name, config.model);
    task.updated_at = now_iso();
    persist_and_emit(app, db, task)?;

    let prompt_text = task.prompt.clone();
    let provider_id = config.provider.clone();
    let model = config.model.clone();
    let base_url = config.base_url.clone();
    run_agent_loop(
        &prompt_text,
        &provider_id,
        &model,
        base_url.as_deref(),
        key.as_deref(),
        use_subscription,
        |stage, summary| {
            task.stage = stage.to_string();
            task.summary = summary.to_string();
            task.updated_at = now_iso();
            if let Err(error) = persist_and_emit(app, db, task) {
                eprintln!("[aero] could not emit task progress: {error}");
            }
        },
        |phase| match phase {
            "acting" => overlay::acting(),
            _ => overlay::thinking(),
        },
        |thought| overlay::say(thought),
    )
    .await
}

async fn run_task(
    app: AppHandle,
    db: Arc<Database>,
    manager: Arc<TaskManager>,
    mut task: TaskRecord,
    mut cancel_rx: oneshot::Receiver<()>,
) {
    enum Outcome {
        Finished(Result<String, String>),
        Cancelled,
    }

    overlay::begin();
    let outcome = tokio::select! {
        _ = &mut cancel_rx => Outcome::Cancelled,
        result = execute_task(&app, &db, &mut task) => Outcome::Finished(result),
    };
    // The task no longer owns a target window once it settles or is stopped.
    desktop::clear_agent_target();

    match outcome {
        Outcome::Finished(Ok(text)) => {
            let text = text.trim().to_string();
            if text.is_empty() {
                task.status = "failed".to_string();
                task.stage = "Couldn't finish".to_string();
                task.error = Some("The provider returned an empty response.".to_string());
                task.summary = "The provider returned an empty response.".to_string();
            } else {
                task.summary = summarize_result(&text, 150);
                task.result = text;
                task.status = "completed".to_string();
                task.stage = "Completed".to_string();
                task.error = None;
            }
        }
        Outcome::Finished(Err(message)) => {
            task.status = "failed".to_string();
            task.stage = "Couldn't finish".to_string();
            task.summary = condense(&message, 170);
            task.error = Some(message);
        }
        Outcome::Cancelled => {
            task.status = "cancelled".to_string();
            task.stage = "Stopped".to_string();
            task.summary = EMPTY_ARE_YOU_DONE.to_string();
            task.error = None;
        }
    }

    let now = now_iso();
    task.updated_at = now.clone();
    task.completed_at = Some(now);
    if let Err(error) = persist_and_emit(&app, &db, &task) {
        eprintln!("[aero] could not persist final task state: {error}");
    }
    // Leave the final sentence in the bubble for a moment, then fade out.
    match task.status.as_str() {
        "completed" => overlay::finish(&task.summary, "done"),
        "cancelled" => overlay::finish("Stopped.", "stopped"),
        _ => overlay::finish(task.error.as_deref().unwrap_or(&task.summary), "error"),
    }
    manager.remove(&task.id);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_are_derived_from_prompts_and_shortened() {
        assert_eq!(title_from_prompt("organize my downloads by file type."), "Organize my downloads by file type");
        assert_eq!(title_from_prompt("   "), "New task");
        assert_eq!(title_from_prompt("- summarize this PDF"), "Summarize this PDF");
        let long = "a".repeat(200);
        let title = title_from_prompt(&long);
        assert_eq!(title.chars().count(), 64);
        assert!(title.ends_with('…'));
        assert_eq!(title_from_prompt("Line one\n\nLine two"), "Line one Line two");
    }

    #[test]
    fn summaries_use_the_first_meaningful_line_and_strip_markdown() {
        let answer = "\n\n## Summary\n**Created** 3 folders and moved `12` files.\n\nMore detail here.";
        assert_eq!(summarize_result(answer, 150), "Summary");
        let answer = "\n\n**Created** 3 folders and moved `12` files.\nSecond line";
        assert_eq!(summarize_result(answer, 150), "Created 3 folders and moved 12 files.");
        assert_eq!(summarize_result("---\n===\n", 50), "Completed");
        let long = summarize_result(&"x".repeat(300), 100);
        assert_eq!(long.chars().count(), 100);
        assert!(long.ends_with('…'));
    }

    #[test]
    fn condense_collapses_whitespace() {
        assert_eq!(condense("  one   two\nthree  ", 100), "one two three");
        assert_eq!(condense("abcdef", 4), "abc…");
        assert_eq!(condense("abcd", 4), "abcd");
    }

    #[test]
    fn recognises_already_open_requests_and_blockable_window_launches() {
        assert!(mentions_already_open("i have the openrouter dashboard opened up i want you to check costs"));
        assert!(mentions_already_open("look at the page that is open right now"));
        assert!(mentions_already_open("use the current window"));
        assert!(!mentions_already_open("open chrome and search youtube"));
        assert!(opens_new_window("open_app"));
        assert!(opens_new_window("open_url"));
        assert!(opens_new_window("open_path"));
        assert!(!opens_new_window("click_element"));
        assert!(!opens_new_window("scroll"));
    }

    fn read_http_request(stream: &mut std::net::TcpStream) -> String {
        use std::io::Read;
        let mut raw: Vec<u8> = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            let n = match stream.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(_) => break,
            };
            raw.extend_from_slice(&buf[..n]);
            let text = String::from_utf8_lossy(&raw);
            if let Some(pos) = text.find("\r\n\r\n") {
                let mut len = 0usize;
                for line in text[..pos].lines() {
                    if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        len = value.trim().parse().unwrap_or(0);
                    }
                }
                if raw.len() >= pos + 4 + len {
                    break;
                }
            }
        }
        String::from_utf8_lossy(&raw).to_string()
    }

    #[test]
    fn agent_loop_executes_tool_turns_against_a_local_provider() {
        use std::io::Write;
        use std::net::TcpListener;
        use std::thread;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let replies = [
                r#"{"tool":"wait","seconds":0.05}"#,
                r#"{"tool":"finish","message":"Agent loop check complete."}"#,
            ];
            let mut bodies = Vec::new();
            for reply in replies {
                let (mut stream, _) = listener.accept().unwrap();
                bodies.push(read_http_request(&mut stream));
                let payload = serde_json::json!({
                    "choices": [{ "message": { "role": "assistant", "content": reply } }]
                })
                .to_string();
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    payload.len(),
                    payload
                );
                stream.write_all(response.as_bytes()).unwrap();
                stream.flush().unwrap();
            }
            bodies
        });

        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let base = format!("http://127.0.0.1:{port}/v1");
        let mut progress: Vec<(String, String)> = Vec::new();
        let result = runtime
            .block_on(run_agent_loop(
                "AGENT-LOOP-CHECK",
                "custom",
                "custom-model",
                Some(&base),
                Some("test-key"),
                false,
                |stage, summary| progress.push((stage.to_string(), summary.to_string())),
                |_phase| {},
                |_thought| {},
            ))
            .unwrap();
        let bodies = server.join().unwrap();

        assert!(result.starts_with("Agent loop check complete."));
        assert!(result.contains("Actions taken:"));
        assert!(result.contains("Waited 0.05 seconds."));
        assert!(progress.iter().any(|(stage, _)| stage == "Waiting a moment"));
        assert!(bodies[0].contains("autonomous desktop assistant"));
        assert!(bodies[0].contains("AGENT-LOOP-CHECK"));
        assert!(bodies[1].contains("Step 1:"));
        assert!(bodies[1].contains("Waited 0.05 seconds."));
    }
}
