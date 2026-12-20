import { useCallback, useEffect, useRef, useState } from "react";
import logo from "../assets/aero-logo.png";
import { MaterialIcon } from "../components/MaterialIcon";
import {
  RUNTIME,
  cancelTask,
  errorMessage,
  getPreferences,
  hideLauncher,
  setLauncherCompact,
  startVoiceListening,
  stopVoiceListening,
  submitTask,
  subscribe,
} from "../lib/bridge";
import { compactTitle, isTaskLive } from "../lib/format";
import type {
  Preferences,
  TaskRecord,
  VoiceErrorPayload,
  VoiceResultPayload,
  VoiceStatePayload,
} from "../types/app";

type Mode = "listening" | "typing" | "executing";

const WAVE_BAR_CLASSES = [
  "w-0.5 h-2 rounded-full bg-baby-sky",
  "w-0.5 h-4 rounded-full bg-primary",
  "w-0.5 h-5 rounded-full bg-baby-sky",
  "w-0.5 h-3 rounded-full bg-primary",
  "w-0.5 h-5 rounded-full bg-primary",
  "w-0.5 h-4 rounded-full bg-baby-sky",
  "w-0.5 h-5 rounded-full bg-primary",
  "w-0.5 h-3 rounded-full bg-baby-sky",
  "w-0.5 h-2 rounded-full bg-baby-sky",
];

const DEFAULT_PREFS: Preferences = { autoListen: true, hideAfterSubmit: false, launchAtStartup: false };

/**
 * AERO's floating voice and command launcher — the exact Stitch
 * `aero_floating_launcher` layout with real voice input, task submission and
 * live execution state backed by the Rust task runner.
 */
export function Launcher() {
  const [mode, setMode] = useState<Mode>("listening");
  const [input, setInput] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [voiceActive, setVoiceActive] = useState(false);
  const [transcribing, setTranscribing] = useState(false);
  const [activeTask, setActiveTask] = useState<TaskRecord | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const [stopping, setStopping] = useState(false);

  const modeRef = useRef<Mode>(mode);
  modeRef.current = mode;
  const prefsRef = useRef<Preferences>(DEFAULT_PREFS);
  const activeTaskRef = useRef<TaskRecord | null>(null);
  activeTaskRef.current = activeTask;
  const voiceRequestRef = useRef(0);
  const inputRef = useRef<HTMLInputElement>(null);

  /* ------------------------------------------------------------------ */
  /* Window height follows the state: compact while a task runs          */
  /* ------------------------------------------------------------------ */
  useEffect(() => {
    setLauncherCompact(mode === "executing").catch(() => undefined);
  }, [mode]);

  /* Keep the input ready for typing whenever the launcher is usable. */
  useEffect(() => {
    if (mode !== "executing") inputRef.current?.focus({ preventScroll: true });
  }, [mode]);

  /* ------------------------------------------------------------------ */
  /* Voice control                                                       */
  /* ------------------------------------------------------------------ */
  const stopVoice = useCallback(async () => {
    voiceRequestRef.current += 1;
    setVoiceActive(false);
    setTranscribing(false);
    try {
      await stopVoiceListening();
    } catch {
      /* Stopping an already stopped recognizer is harmless. */
    }
  }, []);

  const startVoice = useCallback(async () => {
    const request = ++voiceRequestRef.current;
    setError(null);
    setTranscribing(false);
    try {
      await startVoiceListening();
      if (voiceRequestRef.current !== request) return;
      setVoiceActive(true);
    } catch (err) {
      if (voiceRequestRef.current !== request) return;
      setVoiceActive(false);
      setTranscribing(false);
      setMode("listening");
      setError(errorMessage(err));
    }
  }, []);

  const resetToIdle = useCallback(() => {
    setInput("");
    setError(null);
    setNotice(null);
    setActiveTask(null);
    setStopping(false);
    setVoiceActive(false);
    setTranscribing(false);
    setMode("listening");
  }, []);

  const handleOpened = useCallback(async () => {
    resetToIdle();
    let prefs = prefsRef.current;
    try {
      prefs = await getPreferences();
      prefsRef.current = prefs;
    } catch {
      /* Keep the last known preferences if SQLite is briefly unavailable. */
    }
    // The browser preview has no Windows speech recognizer; never auto-fail there.
    if (prefs.autoListen && RUNTIME === "desktop") void startVoice();
  }, [resetToIdle, startVoice]);

  /* ------------------------------------------------------------------ */
  /* Backend events                                                      */
  /* ------------------------------------------------------------------ */
  useEffect(() => {
    let disposed = false;
    const unsubs: Array<() => void> = [];

    const finishTask = (task: TaskRecord) => {
      if (activeTaskRef.current?.id !== task.id) return;
      activeTaskRef.current = null;
      setActiveTask(null);
      setStopping(false);
      if (task.status === "completed") {
        setError(null);
        setNotice(`Done · ${task.summary || "Task completed."}`);
      } else if (task.status === "failed") {
        setNotice(null);
        setError(task.error || task.summary || "The task could not be completed.");
      } else {
        setError(null);
        setNotice(task.summary || "Task stopped before completion.");
      }
      setMode("listening");
    };

    (async () => {
      const list = await Promise.all([
        subscribe<TaskRecord>("task://updated", (task) => {
          if (disposed || !task) return;
          const current = activeTaskRef.current;
          if (current && current.id === task.id) {
            if (isTaskLive(task.status)) setActiveTask(task);
            else finishTask(task);
          }
        }),
        subscribe<string>("task://deleted", (id) => {
          if (disposed) return;
          if (activeTaskRef.current?.id === id) {
            resetToIdle();
          }
        }),
        subscribe<unknown>("task://cleared", () => {
          if (disposed) return;
          if (activeTaskRef.current) resetToIdle();
        }),
        subscribe<unknown>("launcher://open", () => {
          if (!disposed) void handleOpened();
        }),
        subscribe<unknown>("launcher://hide", () => {
          if (disposed) return;
          void stopVoice();
          resetToIdle();
        }),
        subscribe<VoiceResultPayload>("voice://result", (payload) => {
          if (disposed) return;
          const text = (payload?.text ?? "").trim();
          if (!text || modeRef.current === "executing") return;
          setInput((prev) => (prev.trim() ? `${prev.trim()} ${text}` : text));
          setNotice(null);
          setError(null);
          setTranscribing(false);
        }),
        subscribe<VoiceErrorPayload>("voice://error", (payload) => {
          if (disposed) return;
          setVoiceActive(false);
          setTranscribing(false);
          setMode("listening");
          setNotice(null);
          setError(payload?.message || "Voice input stopped unexpectedly. Type your command instead.");
        }),
        subscribe<VoiceStatePayload>("voice://state", (payload) => {
          if (disposed) return;
          if (payload?.state === "listening") {
            setVoiceActive(true);
            setTranscribing(false);
          } else if (payload?.state === "transcribing") {
            // Recording finished (silence or mic stop); Groq is turning it into text.
            setVoiceActive(false);
            setTranscribing(true);
          } else if (payload?.state === "stopped") {
            setVoiceActive(false);
            setTranscribing(false);
          }
        }),
        subscribe<Preferences>("preferences://updated", (prefs) => {
          if (disposed || !prefs) return;
          prefsRef.current = prefs;
        }),
      ]);
      if (disposed) list.forEach((unsubscribe) => unsubscribe());
      else unsubs.push(...list);
    })();

    return () => {
      disposed = true;
      unsubs.forEach((unsubscribe) => unsubscribe());
    };
  }, [handleOpened, resetToIdle, stopVoice]);

  /* Load preferences once so hideAfterSubmit is known before the first submit. */
  useEffect(() => {
    let cancelled = false;
    getPreferences()
      .then((prefs) => {
        if (!cancelled) prefsRef.current = prefs;
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, []);

  /* Escape closes the launcher from anywhere inside it. */
  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      if (event.key !== "Escape") return;
      event.preventDefault();
      hideLauncher().catch((err) => setError(errorMessage(err)));
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  /* ------------------------------------------------------------------ */
  /* Interactions                                                        */
  /* ------------------------------------------------------------------ */
  function handleInputChange(value: string) {
    setInput(value);
    setError(null);
    setNotice(null);
    if (modeRef.current === "executing") return;
    if (value.trim().length > 0) {
      setMode("typing");
    } else if (modeRef.current === "typing") {
      setMode("listening");
    }
  }

  function handleMicClick() {
    if (modeRef.current === "executing" || transcribing) return;
    if (voiceActive) {
      // Stop recording now; the clip is then sent for transcription.
      void stopVoice();
      return;
    }
    setNotice(null);
    setError(null);
    setMode("listening");
    void startVoice();
  }

  async function handleSubmit(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (modeRef.current === "executing" || submitting) return;
    const prompt = input.trim();
    if (!prompt) {
      setNotice(null);
      setMode("listening");
      setError("Type or say a task first.");
      return;
    }

    if (voiceActive) await stopVoice();
    setSubmitting(true);
    setError(null);
    setNotice(null);
    try {
      const task = await submitTask(prompt);
      activeTaskRef.current = task;
      setActiveTask(task);
      setInput("");
      setMode("executing");
      if (prefsRef.current.hideAfterSubmit) {
        await hideLauncher();
      }
    } catch (err) {
      setMode("listening");
      setError(errorMessage(err));
    } finally {
      setSubmitting(false);
    }
  }

  async function handleStop() {
    const task = activeTaskRef.current;
    if (!task) {
      setMode("listening");
      return;
    }
    if (stopping) return;
    setStopping(true);
    try {
      const stopped = await cancelTask(task.id);
      if (!stopped && activeTaskRef.current?.id === task.id) {
        // The task settled between the click and the cancel request.
        activeTaskRef.current = null;
        setActiveTask(null);
        setStopping(false);
        setNotice("This task already finished. Open AERO to see the result.");
        setMode("listening");
      }
    } catch (err) {
      setStopping(false);
      setError(errorMessage(err));
    }
  }

  function handleClose() {
    hideLauncher().catch((err) => setError(errorMessage(err)));
  }

  /* ------------------------------------------------------------------ */
  /* Derived display                                                     */
  /* ------------------------------------------------------------------ */
  const executing = mode === "executing";
  const trimmedInput = input.trim();
  const paragraph = error
    ? error
    : trimmedInput
      ? `"${trimmedInput}"`
      : notice
        ? notice
        : `"Say or type what you want AERO to do."`;
  const statusLabel = error
    ? "Needs attention"
    : transcribing
      ? "Transcribing..."
      : voiceActive
        ? "Listening..."
        : notice
          ? "AERO"
          : "Ready";
  const statusTone = error ? "text-error" : "text-primary";
  const dotTone = error ? "bg-error" : "bg-primary";
  const taskTitle = activeTask ? compactTitle(activeTask.title, 42) : "Starting task";
  const taskDetail = activeTask ? activeTask.summary || activeTask.stage || "Working…" : "Sending your request…";
  const micOn = voiceActive;

  return (
    <div className="launcher-root w-full p-sm">
      {/* Compact Glass Floating Launcher — classes mirror aero_floating_launcher/code.html */}
      <section
        aria-label="AERO Floating Launcher"
        data-tauri-drag-region
        className="w-full bg-surface-container-lowest/80 backdrop-blur-xl border border-baby-sky/70 ring-1 ring-cloud-tint rounded-lg shadow-lg overflow-hidden flex flex-col p-md gap-sm"
      >
        {/* Listening State: Seamless Glass Top Row + Live Transcription */}
        {mode === "listening" ? (
          <div id="state-listening" className="state-panel flex flex-col gap-xs">
            <div data-tauri-drag-region className="flex items-center justify-between gap-sm">
              <div data-tauri-drag-region className="flex items-center gap-sm">
                <img data-tauri-drag-region src={logo} alt="AERO" draggable={false} className="h-5 w-auto object-contain rounded-sm" />
                <span className={`inline-flex items-center gap-xs font-mono text-label-sm ${statusTone}`}>
                  <span className={`inline-block w-1.5 h-1.5 rounded-full ${dotTone}`} aria-hidden="true" />
                  <span data-design-text-token="label-sm">{statusLabel}</span>
                </span>
              </div>

              <div className="flex items-center gap-sm">
                {/* Compact Futuristic Waveform */}
                <div aria-hidden="true" className="flex items-center justify-center gap-1 h-5">
                  {WAVE_BAR_CLASSES.map((barClass, index) => (
                    <span
                      key={index}
                      className={`wave-bar wave-bar-${index + 1} ${barClass}${voiceActive ? "" : " wave-idle"}`}
                    />
                  ))}
                </div>

                <button
                  id="close-launcher-btn"
                  type="button"
                  aria-label="Close launcher"
                  data-testid="launcher-close"
                  onClick={handleClose}
                  className="inline-flex items-center justify-center w-6 h-6 rounded text-on-surface-variant hover:bg-cloud-tint/60 hover:text-on-surface focus-visible:outline focus-visible:outline-2 focus-visible:outline-primary transition-colors duration-state-change cursor-pointer"
                >
                  <MaterialIcon name="close" className="text-[15px]" />
                </button>
              </div>
            </div>

            <p
              data-design-text-token="body-sm"
              role={error ? "alert" : undefined}
              title={paragraph}
              className={`font-body text-body-sm text-pretty line-clamp-2 ${error ? "text-error" : "text-on-surface"}`}
            >
              {paragraph}
            </p>
          </div>
        ) : null}

        {/* Execution State (shown when a task is triggered) */}
        {executing ? (
          <div
            id="state-executing"
            data-testid="launcher-executing"
            className="state-panel flex items-center justify-between gap-sm px-sm py-xs rounded-md bg-cloud-tint/50 border border-baby-sky/60"
          >
            <div className="flex items-center gap-sm min-w-0">
              <MaterialIcon name="sync" className="aero-spin text-[18px] text-primary shrink-0" />
              <div className="flex flex-col min-w-0">
                <span data-design-text-token="label-lg" className="font-body text-label-lg text-on-surface truncate" title={taskTitle}>
                  {taskTitle}
                </span>
                <span
                  data-design-text-token="body-sm"
                  className="font-body text-body-sm text-on-surface-variant tabular-nums truncate"
                  title={taskDetail}
                >
                  {taskDetail}
                </span>
              </div>
            </div>
            <button
              id="stop-btn"
              type="button"
              data-testid="launcher-stop"
              disabled={stopping}
              onClick={() => void handleStop()}
              className="inline-flex items-center gap-xs px-sm py-xs rounded bg-error-container text-on-error-container font-body text-label-sm hover:opacity-90 transition-opacity duration-state-change shrink-0 cursor-pointer disabled:opacity-60 disabled:cursor-not-allowed"
            >
              <MaterialIcon name="stop_circle" className="text-[15px]" />
              <span data-design-text-token="label-sm">{stopping ? "Stopping…" : "Stop"}</span>
            </button>
          </div>
        ) : null}

        {/* Compact Glass Input Row */}
        <form id="launcher-form" className="flex items-center gap-xs" onSubmit={handleSubmit}>
          <input
            ref={inputRef}
            id="command-input"
            type="text"
            value={input}
            onChange={(event) => handleInputChange(event.target.value)}
            disabled={executing}
            maxLength={20000}
            placeholder="Ask AERO anything..."
            aria-label="Ask AERO anything"
            autoComplete="off"
            spellCheck={false}
            className="flex-1 min-w-0 px-md py-xs rounded bg-surface/75 border border-outline-variant text-on-surface placeholder:text-on-surface-variant font-body text-body-sm focus:outline-none focus:bg-surface-container-lowest focus:border-primary focus:ring-2 focus:ring-cloud-tint disabled:opacity-60"
          />

          <button
            id="mic-toggle-btn"
            data-component-id="button-icon"
            data-component-type="button"
            data-component-variant="icon"
            type="button"
            aria-label={micOn ? "Stop microphone" : transcribing ? "Transcribing voice" : "Start microphone"}
            aria-pressed={micOn}
            data-testid="launcher-mic"
            disabled={executing || transcribing}
            onClick={handleMicClick}
            className="inline-flex items-center justify-center w-9 h-9 rounded bg-cloud-tint/80 text-on-cloud-tint border border-baby-sky hover:bg-secondary-container focus-visible:outline focus-visible:outline-2 focus-visible:outline-primary transition-colors duration-state-change shrink-0 cursor-pointer disabled:opacity-50 disabled:cursor-not-allowed"
          >
            <MaterialIcon name={micOn ? "mic" : "mic_off"} className="text-[18px]" />
          </button>

          <button
            id="send-btn"
            data-component-id="button-primary"
            data-component-type="button"
            data-component-variant="primary"
            type="submit"
            aria-label="Send command"
            data-testid="launcher-send"
            disabled={executing || submitting}
            className="inline-flex items-center justify-center w-9 h-9 rounded bg-primary text-on-primary hover:bg-primary-container focus-visible:outline focus-visible:outline-2 focus-visible:outline-primary transition-colors duration-state-change shrink-0 shadow-sm cursor-pointer disabled:opacity-50 disabled:cursor-not-allowed"
          >
            <MaterialIcon name={submitting ? "progress_activity" : "arrow_upward"} className={`text-[18px]${submitting ? " aero-spin" : ""}`} />
          </button>
        </form>
      </section>
    </div>
  );
}
