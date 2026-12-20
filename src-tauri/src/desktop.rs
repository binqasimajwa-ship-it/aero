//! Real Windows desktop tools used by AERO's task runner.
//!
//! Every action here affects the actual desktop: apps are launched through
//! ShellExecuteW, keyboard input goes through SendInput, and mouse clicks use
//! the real cursor. The model only chooses a tool; Rust performs the action.

use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use serde::Deserialize;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, RECT};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    keybd_event, mouse_event, SendInput, SetFocus, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_WHEEL, VIRTUAL_KEY,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumWindows, GetClassNameW, GetCursorPos, GetForegroundWindow, GetWindowRect,
    GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, SetCursorPos, SetForegroundWindow,
    ShowWindow, SwitchToThisWindow, SW_MINIMIZE, SW_RESTORE, SW_SHOW, SW_SHOWNORMAL,
};

/// A single JSON tool call produced by the model.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct AgentAction {
    pub tool: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub app: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub keys: Option<String>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub x: Option<i32>,
    #[serde(default)]
    pub y: Option<i32>,
    #[serde(default)]
    pub button: Option<String>,
    #[serde(default)]
    pub clicks: Option<u8>,
    #[serde(default)]
    pub direction: Option<String>,
    #[serde(default)]
    pub amount: Option<i32>,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub seconds: Option<f64>,
    #[serde(default)]
    pub message: Option<String>,
}

impl AgentAction {
    /// Short, user-facing progress line while the action is carried out.
    pub fn describe(&self) -> String {
        match self.tool.trim() {
            "open_app" => format!("Opening {}", self.app.as_deref().unwrap_or("app").trim()),
            "open_path" => format!("Opening {}", self.path.as_deref().unwrap_or("folder").trim()),
            "list_dir" => format!("Listing {}", self.path.as_deref().unwrap_or("folder").trim()),
            "open_url" => "Opening web page".to_string(),
            "press_keys" => format!("Pressing {}", self.keys.as_deref().unwrap_or("keys").trim()),
            "type_text" => "Typing text".to_string(),
            "click" => format!(
                "Clicking at ({}, {}){}",
                self.x.unwrap_or(0),
                self.y.unwrap_or(0),
                if self.clicks.unwrap_or(1) >= 2 { " twice" } else { "" }
            ),
            "click_element" => format!("Clicking control \"{}\"", self.name.as_deref().unwrap_or("").trim()),
            "scroll" => format!("Scrolling {}", self.direction.as_deref().unwrap_or("down").trim()),
            "wait" => "Waiting a moment".to_string(),
            "finish" => "Finishing up".to_string(),
            other => format!("Running {other}"),
        }
    }
}

/// Extracts the model's own sentence(s) from a reply that also carries a JSON
/// tool call. This is what the ghost cursor's bubble shows as AERO's thought.
/// Text before the first `{` is the sentence; a reply that is only JSON has no
/// prose, and a plain answer (no tool call) is all prose.
pub fn reply_prose(reply: &str) -> String {
    let text = reply.trim();
    if text.is_empty() {
        return String::new();
    }
    let prose = match text.find('{') {
        Some(index) => &text[..index],
        None => text,
    };
    let mut out = String::new();
    for line in prose.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("```") {
            continue;
        }
        let cleaned = trimmed
            .trim_start_matches(|c: char| matches!(c, '#' | '-' | '*' | '>' | '+' | ' ' | '\t'))
            .replace("**", "")
            .replace("__", "")
            .replace('`', "");
        let cleaned = cleaned.trim().trim_matches('"').trim();
        if cleaned.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(cleaned);
    }
    out
}

/// Extracts the first balanced JSON object from a model reply.
fn json_object_slice(reply: &str) -> Option<&str> {
    let text = reply.trim();
    let start = text.find('{')?;
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    let mut end: Option<usize> = None;
    for (offset, ch) in text[start..].char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '{' => depth += 1,
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    end = Some(start + offset + ch.len_utf8());
                    break;
                }
            }
            _ => {}
        }
    }
    let end = end?;
    Some(&text[start..end])
}

/// Parses either one tool call or a batched `{"steps":[call, call, ...]}`
/// reply (at most 8 calls). Batching lets simple sequences run without a
/// model round trip between each action, which is the main speed win.
pub fn parse_actions(reply: &str) -> Option<Vec<AgentAction>> {
    let slice = json_object_slice(reply)?;
    let value: serde_json::Value = serde_json::from_str(slice).ok()?;
    if let Some(steps) = value.get("steps").and_then(|steps| steps.as_array()) {
        if steps.is_empty() || steps.len() > 8 {
            return None;
        }
        let mut actions = Vec::with_capacity(steps.len());
        for step in steps {
            let action: AgentAction = serde_json::from_value(step.clone()).ok()?;
            if action.tool.trim().is_empty() {
                return None;
            }
            actions.push(action);
        }
        Some(actions)
    } else {
        let action: AgentAction = serde_json::from_value(value).ok()?;
        if action.tool.trim().is_empty() {
            None
        } else {
            Some(vec![action])
        }
    }
}

/// Extracts the first balanced JSON object for a single call. Batch replies
/// are handled by `parse_actions`.
#[cfg(test)]
pub fn parse_action(reply: &str) -> Option<AgentAction> {
    let mut actions = parse_actions(reply)?;
    if actions.len() == 1 {
        actions.pop()
    } else {
        None
    }
}

/// Runs one tool action and returns the real outcome text for the model.
pub(crate) fn run_action(action: &AgentAction) -> Result<String, String> {
    let tool = action.tool.trim();
    // Bring AERO's own launched window back before acting on it, in case the
    // user's other window or AERO came to the front.
    if matches!(tool, "click" | "click_element" | "press_keys" | "type_text" | "scroll") {
        let _ = ensure_target_foreground();
    }
    match tool {
        "open_app" => open_app(action.app.as_deref().unwrap_or("")),
        "open_path" => open_path(action.path.as_deref().unwrap_or("")),
        "list_dir" => list_dir(action.path.as_deref().unwrap_or("")),
        "open_url" => open_url(action.url.as_deref().unwrap_or("")),
        "press_keys" => press_keys(action.keys.as_deref().unwrap_or("")),
        "type_text" => type_text(action.text.as_deref().unwrap_or("")),
        "click" => click_normalized(
            action.x.ok_or_else(|| "The click tool needs an x coordinate on the 0..1000 full-screen scale.".to_string())?,
            action.y.ok_or_else(|| "The click tool needs a y coordinate on the 0..1000 full-screen scale.".to_string())?,
            action.button.as_deref().unwrap_or("left"),
            action.clicks.unwrap_or(1),
        ),
        "click_element" => crate::screen::click_element(action.name.as_deref().unwrap_or(""), action.role.as_deref()),
        "scroll" => scroll(
            action.direction.as_deref().unwrap_or("down"),
            action.amount,
            action.x,
            action.y,
        ),
        "wait" => wait(action.seconds.unwrap_or(1.0)),
        "finish" => Ok(action.message.clone().unwrap_or_else(|| "Done.".to_string())),
        other => Err(format!("Unknown tool '{other}'.")),
    }
}

/* -------------------------------------------------------------------------- */
/* Launching apps, folders, files and URLs                                    */
/* -------------------------------------------------------------------------- */

/// Opens a URL in the user's default browser without treating it as an agent
/// target window (used for sign-in pages).
pub fn launch_external_url(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    let lower = trimmed.to_ascii_lowercase();
    if !(lower.starts_with("https://") || lower.starts_with("http://")) {
        return Err("Only web addresses can be opened for sign-in.".to_string());
    }
    shell_open(trimmed)
}

/// Cheap foreground signature used to detect the moment an action changes the
/// screen, so the agent does not sit through fixed sleeps when the UI is ready.
pub fn foreground_signature() -> (String, String) {
    let foreground = unsafe { GetForegroundWindow() };
    if foreground.0.is_null() {
        return (String::new(), String::new());
    }
    (window_title(foreground), window_class(foreground))
}

/// Opens a target through the Windows shell (apps, App Paths, URIs, files).
fn shell_open(target: &str) -> Result<(), String> {
    let operation = HSTRING::from("open");
    let file = HSTRING::from(target);
    let result = unsafe {
        ShellExecuteW(
            HWND(std::ptr::null_mut()),
            PCWSTR(operation.as_ptr()),
            PCWSTR(file.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    let code = result.0 as isize;
    if code > 32 {
        Ok(())
    } else {
        Err(format!(
            "Windows could not open '{target}' (shell error {code}). Check the name or path and try again."
        ))
    }
}

/// Maps friendly app names to executable names or Windows URIs.
pub fn app_target(app: &str) -> Result<String, String> {
    let raw = app.trim();
    let key = raw.to_ascii_lowercase();
    let known = match key.as_str() {
        "file explorer" | "file_explorer" | "explorer" | "explorer.exe" | "windows explorer" | "files" => "explorer.exe",
        "notepad" | "notepad.exe" | "text editor" => "notepad.exe",
        "calculator" | "calc" | "calc.exe" => "calc.exe",
        "paint" | "mspaint" | "mspaint.exe" | "ms paint" => "mspaint.exe",
        "settings" | "windows settings" | "ms-settings" | "ms-settings:" => "ms-settings:",
        "cmd" | "cmd.exe" | "command prompt" => "cmd.exe",
        "powershell" | "powershell.exe" | "windows powershell" => "powershell.exe",
        "task manager" | "taskmgr" | "taskmgr.exe" => "taskmgr.exe",
        "control panel" | "control" => "control.exe",
        "edge" | "microsoft edge" | "msedge" | "msedge.exe" => "msedge.exe",
        "chrome" | "google chrome" | "chrome.exe" => "chrome.exe",
        "word" | "microsoft word" | "winword" => "winword.exe",
        "excel" | "microsoft excel" => "excel.exe",
        "code" | "vs code" | "vscode" | "visual studio code" => "code",
        "file manager" => "explorer.exe",
        _ => "",
    };
    if !known.is_empty() {
        return Ok(known.to_string());
    }
    if raw.is_empty() || raw.len() > 80 {
        return Err("No application name was given.".to_string());
    }
    // Only simple app or executable names are accepted here. Paths and URLs
    // have their own dedicated tools.
    let safe = raw
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '.' | '_' | '-'));
    if !safe || raw.contains("..") {
        return Err(format!(
            "'{raw}' is not a recognised application name. Use a simple app name or an existing path."
        ));
    }
    Ok(raw.to_string())
}

/* -------------------------------------------------------------------------- */
/* Foreground activation after launching (OpenSky keeps target checks tight)  */
/* -------------------------------------------------------------------------- */

fn visible_window_list() -> Vec<HWND> {
    unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let list = &mut *(lparam.0 as *mut Vec<HWND>);
        list.push(hwnd);
        BOOL(1)
    }
    let mut handles: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut handles as *mut Vec<HWND> as isize));
    }
    handles
}

fn window_title(hwnd: HWND) -> String {
    let mut buffer = [0u16; 512];
    let length = unsafe { GetWindowTextW(hwnd, &mut buffer) }.max(0) as usize;
    String::from_utf16_lossy(&buffer[..length.min(buffer.len())])
}

fn window_class(hwnd: HWND) -> String {
    let mut buffer = [0u16; 256];
    let length = unsafe { GetClassNameW(hwnd, &mut buffer) }.max(0) as usize;
    String::from_utf16_lossy(&buffer[..length.min(buffer.len())])
}

fn window_pid(hwnd: HWND) -> u32 {
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    pid
}

fn window_size(hwnd: HWND) -> Option<(i32, i32)> {
    let mut rect = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rect) }.is_err() {
        return None;
    }
    Some((rect.right - rect.left, rect.bottom - rect.top))
}

/// The top-level window AERO opened for the current task. Remembering it keeps
/// AERO on its own new window even when the user already has another window of
/// the same app open (for example an older Chrome window).
static AGENT_TARGET: Mutex<Option<isize>> = Mutex::new(None);

fn set_agent_target(hwnd: HWND) {
    if let Ok(mut slot) = AGENT_TARGET.lock() {
        *slot = Some(hwnd.0 as isize);
    }
}

pub fn clear_agent_target() {
    if let Ok(mut slot) = AGENT_TARGET.lock() {
        *slot = None;
    }
}

fn stored_agent_target() -> Option<HWND> {
    let raw = AGENT_TARGET.lock().ok().and_then(|slot| *slot)?;
    let hwnd = HWND(raw as *mut c_void);
    if unsafe { IsWindow(hwnd) }.as_bool() && unsafe { IsWindowVisible(hwnd) }.as_bool() {
        Some(hwnd)
    } else {
        None
    }
}

/// True when the current foreground window is a competing main window rather
/// than AERO's target window or a small popup/menu owned by the target app.
fn should_restore_target(foreground: HWND, target: HWND) -> bool {
    if foreground == target {
        return false;
    }
    if foreground.0.is_null() {
        return true;
    }
    // AERO's own dashboard or launcher must never keep the keyboard/mouse.
    if window_pid(foreground) == unsafe { GetCurrentProcessId() } {
        return true;
    }
    // Another full-size window of the same app (the user's existing Chrome or
    // Explorer window) competes with the window AERO opened. Small popup menus
    // and dialogs have a different class or size and are left alone.
    if window_class(foreground).eq_ignore_ascii_case(&window_class(target)) {
        if let Some((width, height)) = window_size(foreground) {
            if width >= 700 && height >= 400 {
                return true;
            }
        }
    }
    false
}

/// Brings the agent's own launched window back to the foreground when the user
/// or AERO's launcher is in front of it. Returns the target window when valid.
pub fn ensure_target_foreground() -> Option<HWND> {
    let target = stored_agent_target()?;
    let foreground = unsafe { GetForegroundWindow() };
    if should_restore_target(foreground, target) {
        force_foreground(target);
    }
    Some(target)
}

/// Chooses the window the observation (screenshot title + UI Automation map)
/// should describe: the tracked window AERO opened, unless a popup/menu is on
/// top of it. Another full Chrome window opened by the user never replaces it.
pub fn observation_window() -> (HWND, String, String) {
    let foreground = unsafe { GetForegroundWindow() };
    if let Some(target) = stored_agent_target() {
        if should_restore_target(foreground, target) {
            force_foreground(target);
            return (target, window_title(target), window_class(target));
        }
        if foreground == target {
            return (target, window_title(target), window_class(target));
        }
        // A small popup/menu/dialog is on top of the target app: inspect it.
        return (foreground, window_title(foreground), window_class(foreground));
    }
    (foreground, window_title(foreground), window_class(foreground))
}

/// (title, class, width, height) for a visible, titled top-level window that
/// does not belong to AERO itself.
fn window_info(hwnd: HWND) -> Option<(String, String, i32, i32)> {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == GetCurrentProcessId() {
            return None;
        }
        let title = window_title(hwnd);
        let trimmed = title.trim();
        if trimmed.is_empty() || matches!(trimmed, "Program Manager" | "Windows Input Experience" | "MSCTFIME UI") {
            return None;
        }
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect).is_err() {
            return None;
        }
        let width = rect.right - rect.left;
        let height = rect.bottom - rect.top;
        if width < 360 || height < 240 {
            return None;
        }
        Some((title, window_class(hwnd), width, height))
    }
}

fn hint_matches(hint: &str, class: &str, title: &str) -> bool {
    let h = hint.trim().to_ascii_lowercase();
    let c = class.to_ascii_lowercase();
    let t = title.to_ascii_lowercase();
    if h.is_empty() {
        return true;
    }
    match h.as_str() {
        "chrome.exe" | "chrome" => c.contains("chrome_widgetwin") && t.contains("chrome"),
        "msedge.exe" | "edge" | "msedge" => c.contains("chrome_widgetwin") && t.contains("edge"),
        "explorer.exe" | "file explorer" => c.contains("cabinetwclass") || c.contains("explorerwclass") || t.contains("file explorer"),
        "notepad.exe" | "notepad" => c.contains("notepad"),
        "cmd.exe" => c.contains("consolewindowclass"),
        "powershell.exe" => c.contains("consolewindowclass"),
        "code" | "code.exe" => c.contains("chrome_widgetwin") && t.contains("visual studio code"),
        "winword.exe" => c.contains("opusapp"),
        "excel.exe" => c.contains("xlmain"),
        _ => {
            let stem = h.trim_end_matches(".exe");
            !stem.is_empty() && (t.contains(stem) || c.contains(stem))
        }
    }
}

/// Brings a window to the foreground and verifies that Windows really made it
/// the foreground window. Tries friendly activation first, then attaches to
/// the foreground/target input threads, raises above same-app windows with a
/// restore, and finally uses SwitchToThisWindow. Returns true only when the
/// window is confirmed to be in front.
fn force_foreground(hwnd: HWND) -> bool {
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let _ = ShowWindow(hwnd, SW_SHOW);
        for attempt in 0..6 {
            if GetForegroundWindow() == hwnd {
                return true;
            }
            let foreground = GetForegroundWindow();
            let foreground_thread = if foreground.0.is_null() { 0 } else { GetWindowThreadProcessId(foreground, None) };
            let target_thread = GetWindowThreadProcessId(hwnd, None);
            let current_thread = GetCurrentThreadId();
            // A harmless Alt tap lets a background process take the foreground.
            keybd_event(0x12, 0, KEYBD_EVENT_FLAGS(0), 0);
            keybd_event(0x12, 0, KEYEVENTF_KEYUP, 0);
            let attached_foreground = foreground_thread != 0
                && foreground_thread != current_thread
                && AttachThreadInput(current_thread, foreground_thread, true).as_bool();
            let attached_target = target_thread != 0
                && target_thread != current_thread
                && target_thread != foreground_thread
                && AttachThreadInput(current_thread, target_thread, true).as_bool();
            if attempt >= 2 {
                // Raising over another window of the same app: a brief
                // minimize/restore cycle moves this window to the top.
                let _ = ShowWindow(hwnd, SW_MINIMIZE);
                thread::sleep(Duration::from_millis(70));
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let _ = BringWindowToTop(hwnd);
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(hwnd);
            if attempt >= 3 {
                SwitchToThisWindow(hwnd, true);
            }
            if attached_target {
                let _ = AttachThreadInput(current_thread, target_thread, false);
            }
            if attached_foreground {
                let _ = AttachThreadInput(current_thread, foreground_thread, false);
            }
            thread::sleep(Duration::from_millis(130));
            if GetForegroundWindow() == hwnd {
                return true;
            }
        }
    }
    false
}

/// After ShellExecute, find the window that was just opened and keep raising
/// it until Windows confirms it is the foreground window. `allow_existing` is
/// used for URLs that may open as a new tab inside an existing browser window.
fn focus_launched_window(before: &[HWND], hint: &str, allow_existing: bool) {
    let started = Instant::now();
    let deadline = started
        + if allow_existing {
            Duration::from_millis(800)
        } else {
            Duration::from_millis(2400)
        };
    let mut chosen: Option<HWND> = None;
    // Poll rapidly: the new window is raised immediately when it appears,
    // without waiting for a grace period.
    while Instant::now() < deadline {
        let handles = visible_window_list();
        let mut new_matching: Option<HWND> = None;
        let mut new_any: Option<HWND> = None;
        for hwnd in handles {
            let Some((title, class, _width, _height)) = window_info(hwnd) else {
                continue;
            };
            if before.contains(&hwnd) {
                continue;
            }
            if hint_matches(hint, &class, &title) {
                new_matching = Some(hwnd);
                break;
            }
            if new_any.is_none() {
                new_any = Some(hwnd);
            }
        }
        // Prefer a genuinely new window that matches the app. Only fall back to
        // an unrelated new window after a very short moment. An existing
        // window is NEVER picked for app/folder launches; only URL launches
        // fall back to the current foreground browser window below.
        if let Some(hwnd) = new_matching {
            chosen = Some(hwnd);
            break;
        }
        if started.elapsed() >= Duration::from_millis(350) {
            if let Some(hwnd) = new_any {
                chosen = Some(hwnd);
                break;
            }
        }
        thread::sleep(Duration::from_millis(25));
    }
    // For URLs opening a tab in an already-running browser, the foreground
    // window may already be the right existing browser window.
    if chosen.is_none() && allow_existing {
        let foreground = unsafe { GetForegroundWindow() };
        if window_info(foreground).is_some() {
            chosen = Some(foreground);
        }
    }
    if let Some(hwnd) = chosen {
        // A tiny browser breath so the just-created window can paint, then
        // raise it immediately and track it as AERO's target.
        thread::sleep(Duration::from_millis(50));
        // Track the exact window AERO opened. A pre-existing window of the
        // same app (for example the user's other Chrome window) stays the
        // user's window and is never treated as the agent's target.
        set_agent_target(hwnd);
        // Glide the ghost cursor to the window AERO just opened.
        let mut rect = RECT::default();
        if unsafe { GetWindowRect(hwnd, &mut rect) }.is_ok() {
            crate::overlay::cursor_to((rect.left + rect.right) / 2, (rect.top + rect.bottom) / 2, false);
        }
        // Keep trying until Windows confirms this window is in front. The
        // observation step raises it again if anything else gets in front later.
        for _ in 0..4 {
            if force_foreground(hwnd) {
                break;
            }
            thread::sleep(Duration::from_millis(60));
        }
    }
}

/// Opens a named application (File Explorer, Notepad, Calculator, ...).
pub fn open_app(app: &str) -> Result<String, String> {
    let target = app_target(app)?;
    let before = visible_window_list();
    shell_open(&target)?;
    let hint = if target == "ms-settings:" || target == "explorer.exe" { String::new() } else { target.clone() };
    focus_launched_window(&before, &hint, false);
    let label = if target == "explorer.exe" { "File Explorer".to_string() } else { app.trim().to_string() };
    Ok(format!("Opened {label} and brought its window to the foreground."))
}

/// Expands `%USERPROFILE%`-style variables in a user- or model-supplied path.
pub fn expand_env(input: &str) -> String {
    let mut out = String::new();
    let mut rest = input;
    while let Some(start) = rest.find('%') {
        if let Some(rel_end) = rest[start + 1..].find('%') {
            let end = start + 1 + rel_end;
            let name = &rest[start + 1..end];
            if !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                if let Ok(value) = std::env::var(name) {
                    out.push_str(&rest[..start]);
                    out.push_str(&value);
                    rest = &rest[end + 1..];
                    continue;
                }
            }
        }
        out.push_str(&rest[..=start]);
        rest = &rest[start + 1..];
    }
    out.push_str(rest);
    out
}

/// Resolves a path, tolerating quotes, environment variables and a path
/// relative to the user's home folder (for example `Downloads`).
pub fn resolve_path(input: &str) -> Result<PathBuf, String> {
    let cleaned = expand_env(input.trim().trim_matches('"').trim());
    if cleaned.is_empty() {
        return Err("No folder or file path was given.".to_string());
    }
    let candidate = PathBuf::from(&cleaned);
    if candidate.exists() {
        return Ok(candidate);
    }
    if !candidate.is_absolute() {
        if let Ok(home) = std::env::var("USERPROFILE") {
            let joined = PathBuf::from(home).join(&candidate);
            if joined.exists() {
                return Ok(joined);
            }
        }
    }
    Err(format!("AERO could not find '{cleaned}' on this PC."))
}

/// Opens an existing folder or file with its default Windows application.
pub fn open_path(path: &str) -> Result<String, String> {
    let resolved = resolve_path(path)?;
    let target = resolved.to_string_lossy().to_string();
    let before = visible_window_list();
    shell_open(&target)?;
    let hint = if resolved.is_dir() { "explorer.exe" } else { "" };
    focus_launched_window(&before, hint, false);
    let name = resolved
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| target.clone());
    if resolved.is_dir() {
        Ok(format!("Opened folder '{name}' in File Explorer and brought it to the foreground."))
    } else {
        Ok(format!("Opened file '{name}'."))
    }
}

/// Lists the names in a folder so the model can pick real files or folders.
pub fn list_dir(path: &str) -> Result<String, String> {
    let resolved = resolve_path(path)?;
    if !resolved.is_dir() {
        return Err(format!("'{}' is not a folder.", resolved.display()));
    }
    let reader = std::fs::read_dir(&resolved)
        .map_err(|error| format!("Windows could not list '{}': {error}", resolved.display()))?;
    let mut entries: Vec<String> = Vec::new();
    for entry in reader.flatten().take(200) {
        let name = entry.file_name().to_string_lossy().to_string();
        let is_dir = entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false);
        entries.push(if is_dir { format!("{name}/") } else { name });
    }
    entries.sort();
    if entries.is_empty() {
        return Ok(format!("'{}' is empty.", resolved.display()));
    }
    let total = entries.len();
    entries.truncate(50);
    Ok(format!("Items in '{}' ({}): {}", resolved.display(), total, entries.join(", ")))
}

/// Opens an http(s) address in the default browser.
pub fn open_url(url: &str) -> Result<String, String> {
    let trimmed = url.trim();
    let lower = trimmed.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err("Only http:// and https:// web addresses can be opened.".to_string());
    }
    if trimmed.len() > 2048 || trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("That web address is not valid.".to_string());
    }
    let before = visible_window_list();
    shell_open(trimmed)?;
    focus_launched_window(&before, "", true);
    Ok(format!("Opened {trimmed} in the default browser and brought it to the foreground."))
}

/* -------------------------------------------------------------------------- */
/* Keyboard and mouse                                                         */
/* -------------------------------------------------------------------------- */

fn flags(extended: bool, key_up: bool) -> KEYBD_EVENT_FLAGS {
    let mut value = KEYBD_EVENT_FLAGS(0);
    if extended {
        value |= KEYEVENTF_EXTENDEDKEY;
    }
    if key_up {
        value |= KEYEVENTF_KEYUP;
    }
    value
}

fn key_input(vk: u16, scan: u16, key_flags: KEYBD_EVENT_FLAGS) -> INPUT {
    let mut input = INPUT::default();
    input.r#type = INPUT_KEYBOARD;
    input.Anonymous = INPUT_0 {
        ki: KEYBDINPUT {
            wVk: VIRTUAL_KEY(vk),
            wScan: scan,
            dwFlags: key_flags,
            time: 0,
            dwExtraInfo: 0,
        },
    };
    input
}

/// Types text into whichever window currently has keyboard focus.
pub fn type_text(text: &str) -> Result<String, String> {
    let limited: String = text.chars().take(2000).collect();
    if limited.is_empty() {
        return Err("No text was provided to type.".to_string());
    }
    let mut inputs: Vec<INPUT> = Vec::new();
    for ch in limited.chars() {
        match ch {
            '\r' => {}
            '\n' => {
                inputs.push(key_input(0x0D, 0, KEYBD_EVENT_FLAGS(0)));
                inputs.push(key_input(0x0D, 0, KEYEVENTF_KEYUP));
            }
            '\t' => {
                inputs.push(key_input(0x09, 0, KEYBD_EVENT_FLAGS(0)));
                inputs.push(key_input(0x09, 0, KEYEVENTF_KEYUP));
            }
            other => {
                let mut units = [0u16; 2];
                for unit in other.encode_utf16(&mut units) {
                    inputs.push(key_input(0, *unit, KEYEVENTF_UNICODE));
                    inputs.push(key_input(0, *unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
                }
            }
        }
    }
    for chunk in inputs.chunks(64) {
        let sent = unsafe { SendInput(chunk, std::mem::size_of::<INPUT>() as i32) };
        if sent == 0 {
            return Err("Windows blocked the simulated typing. Click the target window and try again.".to_string());
        }
        thread::sleep(Duration::from_millis(3));
    }
    Ok(format!("Typed {} characters into the focused window.", limited.chars().count()))
}

/// Translates one key name into a virtual-key code and extended flag.
pub fn key_code(token: &str) -> Result<(u8, bool), String> {
    let t = token.trim().to_ascii_lowercase();
    let named: Option<(u8, bool)> = match t.as_str() {
        "win" | "windows" | "meta" | "super" | "cmd" | "command" => Some((0x5B, true)),
        "ctrl" | "control" => Some((0x11, false)),
        "alt" | "option" => Some((0x12, false)),
        "shift" => Some((0x10, false)),
        "enter" | "return" => Some((0x0D, false)),
        "tab" => Some((0x09, false)),
        "esc" | "escape" => Some((0x1B, false)),
        "space" | "spacebar" => Some((0x20, false)),
        "backspace" | "back" => Some((0x08, false)),
        "delete" | "del" => Some((0x2E, true)),
        "insert" | "ins" => Some((0x2D, true)),
        "up" | "arrowup" => Some((0x26, true)),
        "down" | "arrowdown" => Some((0x28, true)),
        "left" | "arrowleft" => Some((0x25, true)),
        "right" | "arrowright" => Some((0x27, true)),
        "home" => Some((0x24, true)),
        "end" => Some((0x23, true)),
        "pageup" | "pgup" => Some((0x21, true)),
        "pagedown" | "pgdn" => Some((0x22, true)),
        "printscreen" | "prtsc" | "prtscn" => Some((0x2C, true)),
        "capslock" => Some((0x14, false)),
        "minus" | "-" => Some((0xBD, false)),
        "plus" | "=" => Some((0xBB, false)),
        "comma" | "," => Some((0xBC, false)),
        "period" | "." => Some((0xBE, false)),
        "slash" | "/" => Some((0xBF, false)),
        "backslash" | "\\" => Some((0xDC, false)),
        "semicolon" | ";" => Some((0xBA, false)),
        "quote" | "'" => Some((0xDE, false)),
        _ => None,
    };
    if let Some(code) = named {
        return Ok(code);
    }
    if t.len() == 1 {
        let c = t.chars().next().unwrap_or(' ');
        if c.is_ascii_alphabetic() {
            return Ok((c.to_ascii_uppercase() as u8, false));
        }
        if c.is_ascii_digit() {
            return Ok((c as u8, false));
        }
    }
    if let Some(rest) = t.strip_prefix('f') {
        if let Ok(number) = rest.parse::<u8>() {
            if (1..=12).contains(&number) {
                return Ok((0x70 + number - 1, false));
            }
        }
    }
    Err(format!("AERO does not recognise the key '{token}'."))
}

/// Presses a key combination such as `win+e`, `ctrl+l` or `alt+f4`.
pub fn press_keys(combo: &str) -> Result<String, String> {
    let tokens: Vec<&str> = combo.split('+').map(str::trim).filter(|t| !t.is_empty()).collect();
    if tokens.is_empty() {
        return Err("No keys were provided.".to_string());
    }
    if tokens.len() > 5 {
        return Err("Too many keys in one combination.".to_string());
    }
    let mut parsed: Vec<(u8, bool)> = Vec::new();
    for token in &tokens {
        parsed.push(key_code(token)?);
    }
    for (vk, extended) in &parsed {
        unsafe { keybd_event(*vk, 0, flags(*extended, false), 0) };
        thread::sleep(Duration::from_millis(18));
    }
    for (vk, extended) in parsed.iter().rev() {
        unsafe { keybd_event(*vk, 0, flags(*extended, true), 0) };
        thread::sleep(Duration::from_millis(18));
    }
    Ok(format!("Pressed {combo}."))
}

/// Clicks a real screen pixel after aligning the pointer and verifying that
/// Windows actually placed it there (OpenSky checks the observed cursor and
/// retries once before refusing to click a drifting pointer).
pub(crate) fn click_pixel(px: i32, py: i32, button: &str, clicks: u8) -> Result<String, String> {
    let (screen_width, screen_height) = crate::screen::screen_size();
    if !(0..screen_width).contains(&px) || !(0..screen_height).contains(&py) {
        return Err("Click coordinates are outside the screen.".to_string());
    }
    let button_lower = button.trim().to_ascii_lowercase();
    let (down, up) = match button_lower.as_str() {
        "" | "left" => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        "right" => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
        other => return Err(format!("Unknown mouse button '{other}'. Use left or right.")),
    };

    let mut aligned = false;
    for _attempt in 0..2 {
        unsafe {
            SetCursorPos(px, py).map_err(|error| format!("Windows could not move the mouse: {error}"))?;
        }
        thread::sleep(Duration::from_millis(35));
        let mut point = POINT::default();
        if unsafe { GetCursorPos(&mut point) }.is_ok() && (point.x - px).abs() <= 1 && (point.y - py).abs() <= 1 {
            aligned = true;
            break;
        }
    }
    if !aligned {
        return Err("Windows did not leave the pointer on the target. Nothing was clicked; try again.".to_string());
    }

    let count = clicks.clamp(1, 2);
    // Move AERO's ghost cursor to the click point and play its ripple.
    crate::overlay::cursor_to(px, py, true);
    for press in 0..count {
        unsafe {
            mouse_event(down, 0, 0, 0, 0);
        }
        thread::sleep(Duration::from_millis(45));
        unsafe {
            mouse_event(up, 0, 0, 0, 0);
        }
        if press + 1 < count {
            thread::sleep(Duration::from_millis(85));
        }
    }
    thread::sleep(Duration::from_millis(45));
    Ok(format!("Clicked screen pixel ({px}, {py})."))
}

/// Clicks using the agent's 0..1000 full-screen coordinates.
pub fn click_normalized(nx: i32, ny: i32, button: &str, clicks: u8) -> Result<String, String> {
    let (screen_width, screen_height) = crate::screen::screen_size();
    let (px, py) = crate::screen::denormalize_point(nx, ny, screen_width, screen_height)?;
    click_pixel(px, py, button, clicks)?;
    Ok(format!(
        "Clicked ({nx}, {ny}) on the 0..1000 screen scale (pixel {px}, {py}) with the {} button{}.",
        if button.trim().is_empty() { "left" } else { button.trim() },
        if clicks.clamp(1, 2) >= 2 { ", twice" } else { "" }
    ))
}

/// Scrolls the wheel at an optional 0..1000 screen position.
pub fn scroll(direction: &str, amount: Option<i32>, x: Option<i32>, y: Option<i32>) -> Result<String, String> {
    let steps = amount.unwrap_or(3).clamp(1, 15);
    let dir = direction.trim().to_ascii_lowercase();
    let delta = match dir.as_str() {
        "up" => 120 * steps,
        "down" => -120 * steps,
        other => return Err(format!("Unknown scroll direction '{other}'. Use up or down.")),
    };
    match (x, y) {
        (Some(nx), Some(ny)) => {
            let (screen_width, screen_height) = crate::screen::screen_size();
            let (px, py) = crate::screen::denormalize_point(nx, ny, screen_width, screen_height)?;
            unsafe {
                SetCursorPos(px, py).map_err(|error| format!("Windows could not move the mouse: {error}"))?;
            }
            thread::sleep(Duration::from_millis(60));
            crate::overlay::cursor_to(px, py, false);
        }
        (None, None) => {}
        _ => return Err("Pass both x and y to scroll at a point, or neither to scroll at the pointer.".to_string()),
    }
    unsafe {
        mouse_event(MOUSEEVENTF_WHEEL, 0, 0, delta, 0);
    }
    thread::sleep(Duration::from_millis(80));
    Ok(format!("Scrolled {dir} {steps} steps."))
}

/// Pauses the task briefly so the desktop can respond.
pub fn wait(seconds: f64) -> Result<String, String> {
    if !seconds.is_finite() {
        return Err("The wait time was not a valid number.".to_string());
    }
    let bounded = seconds.clamp(0.0, 10.0);
    thread::sleep(Duration::from_secs_f64(bounded));
    Ok(format!("Waited {bounded} seconds."))
}

/* -------------------------------------------------------------------------- */
/* Deterministic fast path for the simplest "open X" requests                 */
/* -------------------------------------------------------------------------- */

/// Handles unambiguous one-sentence requests like "open file explorer" without
/// waiting for a model round trip. Anything more complex goes to the agent.
pub fn fast_open_intent(prompt: &str) -> Option<(String, String)> {
    let normalized = prompt
        .trim()
        .trim_end_matches(['.', '!', '?', ';', ':'])
        .trim()
        .to_ascii_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let known: &[(&str, &str, &str)] = &[
        ("open file explorer", "explorer", "File Explorer"),
        ("launch file explorer", "explorer", "File Explorer"),
        ("open windows explorer", "explorer", "File Explorer"),
        ("open explorer", "explorer", "File Explorer"),
        ("open notepad", "notepad", "Notepad"),
        ("launch notepad", "notepad", "Notepad"),
        ("open calculator", "calculator", "Calculator"),
        ("open calc", "calculator", "Calculator"),
        ("open settings", "settings", "Settings"),
        ("open windows settings", "settings", "Settings"),
        ("open paint", "paint", "Paint"),
        ("open task manager", "task manager", "Task Manager"),
    ];
    for (phrase, app, label) in known {
        if normalized == *phrase {
            let outcome = open_app(app).unwrap_or_else(|error| format!("Could not open {label}: {error}"));
            return Some((format!("Opening {label}"), outcome));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reply_prose_reads_the_models_own_sentence_before_the_tool_call() {
        assert_eq!(
            reply_prose("I'll open Chrome and check which profile is active.\n{\"tool\":\"open_app\",\"app\":\"chrome\"}"),
            "I'll open Chrome and check which profile is active."
        );
        assert_eq!(
            reply_prose("- **Opening** the `search` box now\n```json\n{\"tool\":\"click\",\"x\":10,\"y\":20}\n```"),
            "Opening the search box now"
        );
        assert_eq!(reply_prose("{\"steps\":[{\"tool\":\"wait\"}]}"), "");
        assert_eq!(reply_prose("```json\n{\"tool\":\"wait\"}\n```"), "");
        assert_eq!(reply_prose("Here is the answer.\n\nSecond line."), "Here is the answer. Second line.");
        assert_eq!(reply_prose("   "), "");
    }

    #[test]
    fn parses_batched_step_lists_and_rejects_oversized_batches() {
        let batch = r#"{"steps":[{"tool":"press_keys","keys":"ctrl+l"},{"tool":"type_text","text":"https://www.youtube.com/results?search_query=test"},{"tool":"press_keys","keys":"enter"}]}"#;
        let actions = parse_actions(batch).unwrap();
        assert_eq!(actions.len(), 3);
        assert_eq!(actions[0].keys.as_deref(), Some("ctrl+l"));
        assert!(actions[1].text.as_deref().unwrap().contains("youtube.com/results"));
        assert_eq!(actions[2].keys.as_deref(), Some("enter"));
        assert!(parse_action(batch).is_none(), "a batch is not a single action");

        let five = r#"{"steps":[{"tool":"wait"},{"tool":"wait"},{"tool":"wait"},{"tool":"wait"},{"tool":"wait"}]}"#;
        assert_eq!(parse_actions(five).unwrap().len(), 5, "a 5-step batch like the model sends must run, not be treated as a plain answer");
        let too_many = r#"{"steps":[{"tool":"wait"},{"tool":"wait"},{"tool":"wait"},{"tool":"wait"},{"tool":"wait"},{"tool":"wait"},{"tool":"wait"},{"tool":"wait"},{"tool":"wait"}]}"#;
        assert!(parse_actions(too_many).is_none());
        assert!(parse_actions(r#"{"steps":[]}"#).is_none());
        assert!(parse_actions(r#"{"steps":[{"tool":""}]}"#).is_none());
    }

    #[test]
    fn parses_plain_fenced_and_wrapped_tool_calls() {
        let a = parse_action(r#"{"tool":"open_app","app":"file explorer"}"#).unwrap();
        assert_eq!(a.tool, "open_app");
        assert_eq!(a.app.as_deref(), Some("file explorer"));

        let b = parse_action("```json\n{\"tool\":\"press_keys\",\"keys\":\"win+e\"}\n```").unwrap();
        assert_eq!(b.tool, "press_keys");
        assert_eq!(b.keys.as_deref(), Some("win+e"));

        let c = parse_action("Next I will click.\n{\"tool\":\"click\",\"x\":120,\"y\":340}\nDone.").unwrap();
        assert_eq!(c.x, Some(120));
        assert_eq!(c.y, Some(340));

        // A brace inside a string must not end the object early.
        let d = parse_action(r#"{"tool":"type_text","text":"a } brace"}"#).unwrap();
        assert_eq!(d.text.as_deref(), Some("a } brace"));

        assert!(parse_action("Just a plain text answer.").is_none());
        assert!(parse_action(r#"{"tool":"open_app","app":"notepad"#).is_none());
        assert!(parse_action(r#"{"app":"notepad"}"#).is_none());
    }

    #[test]
    fn app_target_maps_friendly_names_and_rejects_shell_text() {
        assert_eq!(app_target("File Explorer").unwrap(), "explorer.exe");
        assert_eq!(app_target("explorer").unwrap(), "explorer.exe");
        assert_eq!(app_target("notepad").unwrap(), "notepad.exe");
        assert_eq!(app_target("Calculator").unwrap(), "calc.exe");
        assert_eq!(app_target("Settings").unwrap(), "ms-settings:");
        assert_eq!(app_target("excel").unwrap(), "excel.exe");
        assert_eq!(app_target("spotify.exe").unwrap(), "spotify.exe");
        assert!(app_target("").is_err());
        assert!(app_target("explorer.exe & calc.exe").is_err());
        assert!(app_target("cmd /c del *").is_err());
        assert!(app_target("C:\\Windows\\System32\\cmd.exe").is_err());
    }

    #[test]
    fn key_combinations_map_to_virtual_keys() {
        assert_eq!(key_code("win").unwrap(), (0x5B, true));
        assert_eq!(key_code("Ctrl").unwrap(), (0x11, false));
        assert_eq!(key_code("L").unwrap(), (0x4C, false));
        assert_eq!(key_code("enter").unwrap(), (0x0D, false));
        assert_eq!(key_code("F4").unwrap(), (0x73, false));
        assert_eq!(key_code("down").unwrap(), (0x28, true));
        assert!(key_code("not-a-key").is_err());
        assert!(key_code("f13").is_err());
    }

    #[test]
    fn expanded_paths_resolve_environment_and_reject_missing_locations() {
        let home = std::env::var("USERPROFILE").unwrap();
        assert_eq!(expand_env("%USERPROFILE%\\Downloads"), format!("{home}\\Downloads"));
        let resolved = resolve_path("\"%USERPROFILE%\"").unwrap();
        assert!(resolved.exists());
        assert!(resolve_path("aero-definitely-missing-folder-xyz").is_err());
        assert!(resolve_path("").is_err());
    }

    #[test]
    fn lists_folder_contents_for_the_agent() {
        let dir = std::env::temp_dir().join("aero-list-dir-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Alpha Folder")).unwrap();
        std::fs::write(dir.join("beta.txt"), "hello").unwrap();
        let listing = list_dir(&dir.to_string_lossy()).unwrap();
        assert!(listing.contains("Alpha Folder/"));
        assert!(listing.contains("beta.txt"));
        assert!(list_dir(&dir.join("beta.txt").to_string_lossy()).is_err());
        assert!(list_dir("aero-missing-folder-for-list-test").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn url_tool_only_accepts_http_addresses() {
        assert!(open_url("").is_err());
        assert!(open_url("file:///C:/Windows/System32/calc.exe").is_err());
        assert!(open_url("javascript:alert(1)").is_err());
        assert!(open_url("https://exa mple.com").is_err());
    }

    #[test]
    fn wait_and_click_validate_their_arguments() {
        assert!(wait(-5.0).is_ok());
        assert!(wait(f64::NAN).is_err());
        assert!(click_normalized(-1, 10, "left", 1).is_err());
        assert!(click_normalized(10, 1001, "left", 1).is_err());
        assert!(scroll("sideways", Some(2), None, None).is_err());
        assert!(scroll("down", Some(2), Some(10), None).is_err());
    }

    #[test]
    fn fast_path_recognises_only_simple_open_commands() {
        // Pure check of the matching rule without launching anything: the
        // phrase table is exercised through the normalised key comparison.
        let normalize = |prompt: &str| {
            prompt
                .trim()
                .trim_end_matches(['.', '!', '?', ';', ':'])
                .trim()
                .to_ascii_lowercase()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert_eq!(normalize("  Open   File Explorer. "), "open file explorer");
        assert_ne!(normalize("Open File Explorer and create a folder"), "open file explorer");
    }

    #[test]
    #[ignore = "opens and closes a real File Explorer window on the desktop"]
    fn manual_open_folder_in_file_explorer() {
        let dir = std::env::temp_dir().join("aero-agent-check");
        std::fs::create_dir_all(&dir).unwrap();
        let outcome = open_path(&dir.to_string_lossy()).expect("File Explorer should open the folder");
        assert!(outcome.contains("Opened folder"));
        thread::sleep(Duration::from_millis(1800));
    }
}
