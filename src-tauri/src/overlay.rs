//! AERO's desktop presence overlay.
//!
//! While a task runs, a single click-through, always-on-top window covers the
//! virtual desktop and draws:
//!   - a soft glow around every monitor edge in AERO's colours,
//!   - AERO's ghost cursor, which glides to each place the agent acts on,
//!   - a small speech bubble under the ghost cursor with the model's own
//!     sentence about what it is doing.
//!
//! The overlay never takes focus, never receives clicks, and is excluded from
//! screen capture (`WDA_EXCLUDEFROMCAPTURE`) so it can never appear in AERO's
//! own vision screenshots or confuse the agent's UI Automation map.

use std::ffi::c_void;
use std::sync::atomic::{AtomicIsize, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::thread;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, PhysicalPosition, PhysicalSize};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetSystemMetrics, GetWindowLongPtrW, SetWindowDisplayAffinity, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, GWL_EXSTYLE, HWND_TOPMOST, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE, WDA_EXCLUDEFROMCAPTURE, WDA_MONITOR,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
};

pub const STATE_EVENT: &str = "overlay://state";
pub const CURSOR_EVENT: &str = "overlay://cursor";
pub const OVERLAY_WINDOW: &str = "overlay";

const MAX_THOUGHT_CHARS: usize = 160;

/// A monitor rectangle as fractions of the full virtual desktop, so the
/// renderer can draw the glow without caring about DPI or pixel scaling.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorRect {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

/// Full overlay state. Sent on every change and returned by `overlay_snapshot`
/// so a freshly loaded overlay window never misses an event.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub active: bool,
    pub phase: String,
    pub thought: String,
    pub tone: String,
    pub cursor_x: Option<f64>,
    pub cursor_y: Option<f64>,
    pub monitors: Vec<MonitorRect>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CursorEvent {
    x: f64,
    y: f64,
    pulse: bool,
}

struct Shared {
    active: bool,
    phase: &'static str,
    thought: String,
    tone: &'static str,
    /// Ghost cursor position as fractions of the virtual desktop.
    cursor: Option<(f64, f64)>,
    monitors: Vec<MonitorRect>,
    vx: i32,
    vy: i32,
    vw: i32,
    vh: i32,
}

static SHARED: Mutex<Shared> = Mutex::new(Shared {
    active: false,
    phase: "thinking",
    thought: String::new(),
    tone: "active",
    cursor: None,
    monitors: Vec::new(),
    vx: 0,
    vy: 0,
    vw: 1,
    vh: 1,
});

static APP: OnceLock<AppHandle> = OnceLock::new();
static OVERLAY_HWND: AtomicIsize = AtomicIsize::new(0);
static GENERATION: AtomicU64 = AtomicU64::new(0);

fn shared() -> MutexGuard<'static, Shared> {
    SHARED.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn hwnd() -> Option<HWND> {
    let raw = OVERLAY_HWND.load(Ordering::SeqCst);
    if raw == 0 {
        None
    } else {
        Some(HWND(raw as *mut c_void))
    }
}

/// Collapses whitespace and shortens a thought so the bubble stays small.
pub fn condense_thought(text: &str) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= MAX_THOUGHT_CHARS {
        return collapsed;
    }
    let mut out: String = collapsed.chars().take(MAX_THOUGHT_CHARS.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn virtual_screen() -> (i32, i32, i32, i32) {
    unsafe {
        let x = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let width = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1);
        let height = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1);
        (x, y, width, height)
    }
}

fn monitor_rects(app: &AppHandle, vx: i32, vy: i32, vw: i32, vh: i32) -> Vec<MonitorRect> {
    let mut rects = Vec::new();
    if let Ok(monitors) = app.available_monitors() {
        for monitor in monitors {
            let position = monitor.position();
            let size = monitor.size();
            let left = (position.x - vx) as f64 / vw as f64;
            let top = (position.y - vy) as f64 / vh as f64;
            let right = (position.x + size.width as i32 - vx) as f64 / vw as f64;
            let bottom = (position.y + size.height as i32 - vy) as f64 / vh as f64;
            if right > left && bottom > top {
                rects.push(MonitorRect { left, top, right, bottom });
            }
        }
    }
    if rects.is_empty() {
        rects.push(MonitorRect { left: 0.0, top: 0.0, right: 1.0, bottom: 1.0 });
    }
    rects
}

fn real_cursor_fraction() -> Option<(f64, f64)> {
    let mut point = POINT::default();
    if unsafe { GetCursorPos(&mut point) }.is_err() {
        return None;
    }
    let s = shared();
    if s.vw <= 0 || s.vh <= 0 {
        return None;
    }
    let x = (point.x - s.vx) as f64 / s.vw as f64;
    let y = (point.y - s.vy) as f64 / s.vh as f64;
    Some((x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)))
}

/// Presents the overlay window at the top of the topmost band without ever
/// activating it or taking keyboard focus.
fn present_window() {
    if let Some(hwnd) = hwnd() {
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }
}

fn conceal_window() {
    if let Some(hwnd) = hwnd() {
        unsafe {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
    }
}

/// Creates the overlay window and hooks it into the desktop. Called once from
/// the Tauri setup hook. Failure is reported but never prevents AERO starting.
pub fn attach(app: &AppHandle) -> Result<(), String> {
    if APP.set(app.clone()).is_err() {
        return Ok(());
    }
    let (vx, vy, vw, vh) = virtual_screen();
    let monitors = monitor_rects(app, vx, vy, vw, vh);
    {
        let mut s = shared();
        s.vx = vx;
        s.vy = vy;
        s.vw = vw;
        s.vh = vh;
        s.monitors = monitors;
    }

    let window = tauri::WebviewWindowBuilder::new(app, OVERLAY_WINDOW, tauri::WebviewUrl::App("index.html".into()))
        .title("AERO Overlay")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        .focused(false)
        .resizable(false)
        .build()
        .map_err(|error| format!("Could not create the AERO overlay window: {error}"))?;

    let _ = window.set_position(PhysicalPosition::new(vx, vy));
    let _ = window.set_size(PhysicalSize::new(vw.max(1) as u32, vh.max(1) as u32));
    let _ = window.set_ignore_cursor_events(true);

    let raw = window.hwnd().map(|handle| handle.0 as isize).unwrap_or(0);
    if raw != 0 {
        let handle = HWND(raw as *mut c_void);
        unsafe {
            let style = GetWindowLongPtrW(handle, GWL_EXSTYLE);
            let wanted = WS_EX_LAYERED.0 as isize
                | WS_EX_TRANSPARENT.0 as isize
                | WS_EX_NOACTIVATE.0 as isize
                | WS_EX_TOOLWINDOW.0 as isize;
            SetWindowLongPtrW(handle, GWL_EXSTYLE, style | wanted);
            // Keep the overlay out of every capture, including AERO's own
            // screenshots. `AERO_OVERLAY_CAPTURE=1` is a test-only escape hatch
            // so the overlay can be checked on screen with a screenshot tool.
            if std::env::var_os("AERO_OVERLAY_CAPTURE").is_none() {
                if SetWindowDisplayAffinity(handle, WDA_EXCLUDEFROMCAPTURE).is_err() {
                    let _ = SetWindowDisplayAffinity(handle, WDA_MONITOR);
                }
            }
        }
        OVERLAY_HWND.store(raw, Ordering::SeqCst);
    }
    Ok(())
}

/// Current overlay state for the renderer.
pub fn snapshot() -> Snapshot {
    let s = shared();
    Snapshot {
        active: s.active,
        phase: s.phase.to_string(),
        thought: s.thought.clone(),
        tone: s.tone.to_string(),
        cursor_x: s.cursor.map(|(x, _)| x),
        cursor_y: s.cursor.map(|(_, y)| y),
        monitors: s.monitors.clone(),
    }
}

fn emit_state() {
    if let Some(app) = APP.get() {
        if let Err(error) = app.emit(STATE_EVENT, snapshot()) {
            eprintln!("[aero] could not emit overlay state: {error}");
        }
    }
}

/// Shows the overlay at the start of a task. The ghost cursor starts at the
/// real pointer position so it never flies in from a corner.
pub fn begin() {
    GENERATION.fetch_add(1, Ordering::SeqCst);
    let cursor = real_cursor_fraction();
    {
        let mut s = shared();
        s.active = true;
        s.phase = "thinking";
        s.thought = String::new();
        s.tone = "active";
        if cursor.is_some() {
            s.cursor = cursor;
        }
    }
    if APP.get().is_none() {
        return;
    }
    present_window();
    emit_state();
}

fn set_phase(phase: &'static str) {
    {
        let mut s = shared();
        if !s.active || s.phase == phase {
            return;
        }
        s.phase = phase;
    }
    emit_state();
}

/// The model is waiting to reply or inspect the screen.
pub fn thinking() {
    set_phase("thinking");
}

/// A tool call is being carried out on the desktop right now.
pub fn acting() {
    set_phase("acting");
}

/// Shows the model's own sentence in the bubble. An empty sentence leaves the
/// previous bubble text in place, so the bubble never flickers empty while a
/// model turn with only JSON is in flight.
pub fn say(thought: &str) {
    let cleaned = condense_thought(thought);
    if cleaned.is_empty() {
        return;
    }
    {
        let mut s = shared();
        if !s.active || s.thought == cleaned {
            return;
        }
        s.thought = cleaned;
    }
    emit_state();
}

/// Moves the ghost cursor to a real screen pixel (virtual-desktop coordinates)
/// and optionally plays the click ripple there.
pub fn cursor_to(px: i32, py: i32, pulse: bool) {
    let position = {
        let mut s = shared();
        if !s.active || s.vw <= 0 || s.vh <= 0 {
            return;
        }
        let clamped_x = px.clamp(s.vx, s.vx + s.vw - 1);
        let clamped_y = py.clamp(s.vy, s.vy + s.vh - 1);
        let fx = (clamped_x - s.vx) as f64 / s.vw as f64;
        let fy = (clamped_y - s.vy) as f64 / s.vh as f64;
        s.cursor = Some((fx, fy));
        (fx, fy)
    };
    if let Some(app) = APP.get() {
        let _ = app.emit(CURSOR_EVENT, CursorEvent { x: position.0, y: position.1, pulse });
    }
}

/// Final state of a task: `done`, `error` or `stopped`. The bubble stays for a
/// short read-before-hide moment, then the whole overlay fades and hides.
pub fn finish(thought: &str, outcome: &str) {
    let (phase, tone, delay_ms) = match outcome {
        "done" => ("done", "success", 2400u64),
        "error" => ("error", "error", 3800),
        _ => ("stopped", "muted", 1400),
    };
    let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    let cleaned = condense_thought(thought);
    {
        let mut s = shared();
        s.active = true;
        s.phase = phase;
        s.tone = tone;
        s.thought = if cleaned.is_empty() { "Done.".to_string() } else { cleaned };
    }
    present_window();
    emit_state();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(delay_ms));
        if GENERATION.load(Ordering::SeqCst) != generation {
            return;
        }
        {
            let mut s = shared();
            if !s.active {
                return;
            }
            s.active = false;
        }
        emit_state();
        // Give the renderer's fade-out transition time, then hide the window.
        thread::sleep(Duration::from_millis(280));
        if GENERATION.load(Ordering::SeqCst) == generation {
            conceal_window();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn condenses_thoughts_to_one_short_line() {
        assert_eq!(condense_thought("  I'll open\n Chrome   now. "), "I'll open Chrome now.");
        let long = "word ".repeat(80);
        let condensed = condense_thought(&long);
        assert_eq!(condensed.chars().count(), MAX_THOUGHT_CHARS);
        assert!(condensed.ends_with('…'));
    }

    #[test]
    fn idle_overlay_snapshot_is_inactive() {
        let snap = snapshot();
        assert!(!snap.active);
    }
}
