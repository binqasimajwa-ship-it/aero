import { useCallback, useEffect, useRef, useState } from "react";
import { Badge } from "../components/Badge";
import { Button } from "../components/Button";
import { MaterialIcon } from "../components/MaterialIcon";
import {
  clearGroqVoiceKey,
  errorMessage,
  getPreferences,
  getVoiceStatus,
  openGroqConsole,
  saveGroqVoiceKey,
  updatePreferences,
} from "../lib/bridge";
import type { AppOverview, Preferences, VoiceStatus } from "../types/app";

interface SettingsViewProps {
  overview: AppOverview;
  onReplay: () => void;
  onReset: () => Promise<void>;
  onRefresh: () => Promise<void>;
}

type PrefKey = keyof Preferences;

const PREFERENCE_ROWS: { key: PrefKey; icon: string; title: string; description: string }[] = [
  {
    key: "autoListen",
    icon: "mic",
    title: "Listen automatically",
    description: "Start voice input as soon as the launcher opens.",
  },
  {
    key: "hideAfterSubmit",
    icon: "visibility_off",
    title: "Hide launcher after submitting",
    description: "Keep the launcher out of the way while AERO works. Progress stays available in Task History.",
  },
  {
    key: "launchAtStartup",
    icon: "power_settings_new",
    title: "Launch AERO at startup",
    description: "Open AERO automatically when you sign in to Windows.",
  },
];

interface ToggleProps {
  checked: boolean;
  disabled?: boolean;
  label: string;
  testId: string;
  onChange: () => void;
}

function Toggle({ checked, disabled = false, label, testId, onChange }: ToggleProps) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      data-testid={testId}
      disabled={disabled}
      onClick={onChange}
      className={`relative inline-flex h-6 w-11 shrink-0 items-center rounded-full border transition-colors duration-state-change focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary disabled:cursor-not-allowed disabled:opacity-50 cursor-pointer ${
        checked ? "bg-primary border-primary" : "bg-surface-container-high border-outline-strong"
      }`}
    >
      <span
        aria-hidden="true"
        className={`inline-block h-4 w-4 rounded-full bg-white shadow-sm transition-transform duration-state-change ${
          checked ? "translate-x-[22px]" : "translate-x-[3px]"
        }`}
      />
    </button>
  );
}

/** Dashboard → Settings. Preferences are stored in SQLite; startup is a real registry entry. */
export function SettingsView({ overview, onReplay, onReset, onRefresh }: SettingsViewProps) {
  const [prefs, setPrefs] = useState<Preferences | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [busyKey, setBusyKey] = useState<PrefKey | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [savedKey, setSavedKey] = useState<PrefKey | null>(null);
  const [confirmingReset, setConfirmingReset] = useState(false);
  const [resetting, setResetting] = useState(false);
  const savedTimer = useRef<number | null>(null);

  // Voice transcription settings (Groq Whisper or Windows speech).
  const [voiceStatus, setVoiceStatus] = useState<VoiceStatus | null>(null);
  const [groqKey, setGroqKey] = useState("");
  const [showGroqKey, setShowGroqKey] = useState(false);
  const [voiceBusy, setVoiceBusy] = useState(false);
  const [voiceNote, setVoiceNote] = useState<string | null>(null);
  const [voiceError, setVoiceError] = useState<string | null>(null);

  const loadPrefs = useCallback(async () => {
    setLoading(true);
    setLoadError(null);
    try {
      const [preferences, status] = await Promise.all([getPreferences(), getVoiceStatus()]);
      setPrefs(preferences);
      setVoiceStatus(status);
    } catch (err) {
      setLoadError(errorMessage(err));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadPrefs();
    return () => {
      if (savedTimer.current !== null) window.clearTimeout(savedTimer.current);
    };
  }, [loadPrefs]);

  async function handleToggle(key: PrefKey) {
    if (!prefs || busyKey) return;
    const next: Preferences = { ...prefs, [key]: !prefs[key] };
    setBusyKey(key);
    setError(null);
    setSavedKey(null);
    try {
      const saved = await updatePreferences(next);
      setPrefs(saved);
      setSavedKey(key);
      if (savedTimer.current !== null) window.clearTimeout(savedTimer.current);
      savedTimer.current = window.setTimeout(() => setSavedKey(null), 2400);
      // Startup registration and other derived state may have changed.
      await onRefresh().catch(() => undefined);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusyKey(null);
    }
  }

  async function handleSaveGroqKey() {
    if (voiceBusy) return;
    const key = groqKey.trim();
    setVoiceNote(null);
    setVoiceError(null);
    if (!key) {
      setVoiceError("Enter your Groq API key first.");
      return;
    }
    if (/\s/.test(key)) {
      setVoiceError("API keys cannot contain spaces.");
      return;
    }
    setVoiceBusy(true);
    try {
      const status = await saveGroqVoiceKey(key);
      setVoiceStatus(status);
      setGroqKey("");
      setShowGroqKey(false);
      setVoiceNote("Groq voice transcription is active. The launcher will use it for your next voice command.");
    } catch (err) {
      setVoiceError(errorMessage(err));
    } finally {
      setVoiceBusy(false);
    }
  }

  async function handleClearGroqKey() {
    if (voiceBusy) return;
    setVoiceBusy(true);
    setVoiceNote(null);
    setVoiceError(null);
    try {
      const status = await clearGroqVoiceKey();
      setVoiceStatus(status);
      setVoiceNote("Saved key removed. Voice input now uses Windows speech recognition.");
    } catch (err) {
      setVoiceError(errorMessage(err));
    } finally {
      setVoiceBusy(false);
    }
  }

  async function handleConfirmReset() {
    if (resetting) return;
    setResetting(true);
    setError(null);
    try {
      await onReset();
    } catch (err) {
      setError(errorMessage(err));
      setResetting(false);
    }
  }

  return (
    <>
      <header className="flex flex-wrap items-end justify-between gap-md">
        <div className="flex flex-col gap-xs">
          <h1
            className="font-display text-display-lg-mobile md:text-display-lg text-on-surface text-balance"
            data-design-text-token="display-lg"
          >
            Settings.
          </h1>
          <p className="font-body text-body-md text-on-surface-variant text-pretty" data-design-text-token="body-md">
            Control how AERO starts, listens and stays out of your way. Preferences are stored locally in SQLite.
          </p>
        </div>
      </header>

      {error ? (
        <div
          role="alert"
          data-testid="settings-error"
          className="flex items-center gap-sm pl-md pr-sm py-sm rounded-md bg-error-container text-on-error-container border border-error/20"
        >
          <MaterialIcon name="error" className="text-[18px] shrink-0" />
          <span className="font-body text-body-sm text-pretty flex-1">{error}</span>
          <button
            type="button"
            aria-label="Dismiss message"
            onClick={() => setError(null)}
            className="inline-flex items-center justify-center w-7 h-7 rounded hover:bg-white/50 focus-visible:outline focus-visible:outline-2 focus-visible:outline-primary cursor-pointer shrink-0"
          >
            <MaterialIcon name="close" className="text-[18px]" />
          </button>
        </div>
      ) : null}

      {/* Launcher & Startup preferences */}
      <section aria-label="Launcher and startup preferences" className="flex flex-col gap-md">
        <div className="flex items-center justify-between gap-md">
          <h2 className="font-headline text-headline-md text-on-surface" data-design-text-token="headline-md">
            Launcher &amp; Startup
          </h2>
          <span aria-live="polite" data-testid="settings-save-status" className="font-mono text-label-sm text-on-surface-variant">
            {busyKey ? "Saving…" : savedKey ? "Saved" : ""}
          </span>
        </div>

        <div className="bg-surface-container-lowest border border-outline-variant rounded-md divide-y divide-outline-variant">
          {loading && !prefs ? (
            <div data-testid="settings-loading" className="p-lg flex items-center gap-sm text-on-surface-variant">
              <MaterialIcon name="progress_activity" className="text-[18px] aero-spin" />
              <span className="font-body text-body-sm">Loading your preferences…</span>
            </div>
          ) : loadError && !prefs ? (
            <div role="alert" className="p-lg flex flex-wrap items-center justify-between gap-md">
              <div className="flex items-center gap-sm text-error">
                <MaterialIcon name="error" className="text-[18px]" />
                <span className="font-body text-body-sm text-pretty">{loadError}</span>
              </div>
              <Button variant="outline" iconLeft="refresh" onClick={() => void loadPrefs()}>
                Try again
              </Button>
            </div>
          ) : prefs ? (
            PREFERENCE_ROWS.map((row) => (
              <div key={row.key} className="p-lg flex items-center justify-between gap-lg">
                <div className="flex items-center gap-md min-w-0">
                  <div className="w-10 h-10 rounded bg-surface border border-outline-variant flex items-center justify-center text-primary shrink-0">
                    <MaterialIcon name={row.icon} className="text-[20px]" />
                  </div>
                  <div className="flex flex-col min-w-0">
                    <span className="font-body text-title-md text-on-surface" data-design-text-token="title-md">
                      {row.title}
                    </span>
                    <span className="font-body text-body-sm text-on-surface-variant text-pretty" data-design-text-token="body-sm">
                      {row.description}
                    </span>
                  </div>
                </div>
                <Toggle
                  checked={prefs[row.key]}
                  disabled={busyKey !== null}
                  label={row.title}
                  testId={`pref-${row.key}`}
                  onChange={() => void handleToggle(row.key)}
                />
              </div>
            ))
          ) : null}
        </div>
      </section>

      {/* Application information */}
      <section aria-label="Application information" className="flex flex-col gap-md">
        <h2 className="font-headline text-headline-md text-on-surface" data-design-text-token="headline-md">
          Application
        </h2>
        <div className="bg-surface-container-lowest border border-outline-variant rounded-md divide-y divide-outline-variant">
          <div className="p-lg flex flex-wrap items-center justify-between gap-md">
            <div className="flex items-center gap-md">
              <div className="w-10 h-10 rounded bg-surface border border-outline-variant flex items-center justify-center text-primary shrink-0">
                <MaterialIcon name="info" className="text-[20px]" />
              </div>
              <div className="flex flex-col">
                <span className="font-body text-title-md text-on-surface" data-design-text-token="title-md">
                  AERO version
                </span>
                <span className="font-mono text-label-sm text-on-surface-variant tabular-nums">v{overview.appVersion}</span>
              </div>
            </div>
            <Badge variant="info">Desktop</Badge>
          </div>

          <div className="p-lg flex flex-wrap items-center justify-between gap-md">
            <div className="flex items-center gap-md min-w-0">
              <div className="w-10 h-10 rounded bg-surface border border-outline-variant flex items-center justify-center text-primary shrink-0">
                <MaterialIcon name="keyboard" className="text-[20px]" />
              </div>
              <div className="flex flex-col min-w-0">
                <span className="font-body text-title-md text-on-surface" data-design-text-token="title-md">
                  Global launcher shortcut
                </span>
                <span className="font-mono text-label-sm text-on-surface-variant">Ctrl + Space</span>
              </div>
            </div>
            <Badge variant={overview.shortcutRegistered ? "success" : "warning"}>
              {overview.shortcutRegistered ? "Registered" : "Unavailable"}
            </Badge>
          </div>

          <div className="p-lg flex flex-col gap-xs">
            <span className="font-body text-title-md text-on-surface" data-design-text-token="title-md">
              Local database
            </span>
            <span className="font-mono text-label-sm text-on-surface-variant break-all" data-testid="settings-db-path">
              {overview.dbPath}
            </span>
            <span className="font-body text-body-sm text-on-surface-variant text-pretty">
              Provider configurations, preferences and task history are stored in this SQLite file. API keys are kept separately in Windows Credential Manager.
            </span>
          </div>
        </div>
      </section>

      {/* Voice input */}
      <section aria-label="Voice input" className="flex flex-col gap-md">
        <div className="flex items-center justify-between gap-md">
          <h2 className="font-headline text-headline-md text-on-surface" data-design-text-token="headline-md">
            Voice Input
          </h2>
          {voiceStatus ? (
            <span data-testid="voice-engine-badge">
              <Badge variant={voiceStatus.hasGroqKey ? "success" : "warning"}>
                {voiceStatus.hasGroqKey ? "Groq Whisper" : "Windows speech"}
              </Badge>
            </span>
          ) : null}
        </div>

        <div className="bg-surface-container-lowest border border-outline-variant rounded-md">
          <div className="p-lg flex flex-col gap-md">
            <div className="flex items-start gap-md">
              <div className="w-10 h-10 rounded bg-surface border border-outline-variant flex items-center justify-center text-primary shrink-0">
                <MaterialIcon name="graphic_eq" className="text-[20px]" />
              </div>
              <div className="flex flex-col gap-xs min-w-0 flex-1">
                {voiceStatus?.groqSource === "saved" ? (
                  <p data-testid="voice-status-line" className="font-body text-title-md text-on-surface">
                    Using your saved Groq key.
                  </p>
                ) : (
                  <p data-testid="voice-status-line" className="font-body text-title-md text-on-surface">
                    No Groq key configured yet.
                  </p>
                )}
                <p className="font-body text-body-sm text-on-surface-variant text-pretty">
                  {voiceStatus?.hasGroqKey
                    ? `Voice is recorded from your microphone, trimmed when you stop speaking, and transcribed by Groq (${voiceStatus.groqModel}). No Windows speech setup is needed.`
                    : "AERO currently uses the built-in Windows speech recognizer. Create a free Groq API key, paste it here, and AERO will use Groq Whisper transcription instead."}
                </p>
              </div>
            </div>

            <div className="flex flex-col gap-xs">
              <label htmlFor="groq-voice-key" className="font-body text-label-lg text-on-surface" data-design-text-token="label-lg">
                Groq API key
              </label>
              <div className="relative flex items-center">
                <input
                  id="groq-voice-key"
                  data-testid="groq-voice-key-input"
                  type={showGroqKey ? "text" : "password"}
                  value={groqKey}
                  onChange={(event) => {
                    setGroqKey(event.target.value);
                    setVoiceError(null);
                    setVoiceNote(null);
                  }}
                  placeholder={voiceStatus?.groqSource === "saved" ? "Saved securely - enter a new key to replace it" : "gsk_..."}
                  autoComplete="off"
                  autoCapitalize="off"
                  spellCheck={false}
                  className="w-full pl-md pr-2xl py-sm rounded bg-surface-container-lowest border border-outline-strong text-on-surface placeholder:text-on-surface-variant font-mono text-body-sm focus:outline-none focus:border-primary focus:ring-2 focus:ring-cloud-tint"
                />
                <button
                  type="button"
                  aria-label={showGroqKey ? "Hide Groq API key" : "Show Groq API key"}
                  aria-pressed={showGroqKey}
                  onClick={() => setShowGroqKey((value) => !value)}
                  className="absolute right-sm inline-flex items-center justify-center w-8 h-8 rounded text-on-surface-variant hover:text-on-surface focus-visible:outline focus-visible:outline-2 focus-visible:outline-primary cursor-pointer"
                >
                  <MaterialIcon name={showGroqKey ? "visibility_off" : "visibility"} className="text-[18px]" />
                </button>
              </div>
              <span className="font-body text-body-sm text-on-surface-variant text-pretty">
                Optional. Create a key at console.groq.com/keys, then paste it here. The key is stored in Windows Credential Manager and used only for voice transcription.
              </span>
            </div>

            <div className="flex flex-wrap items-center gap-sm">
              <Button
                variant="outline"
                iconLeft="open_in_new"
                onClick={() => void openGroqConsole()}
                data-testid="groq-open-console-button"
              >
                Create a Groq API key
              </Button>
              <Button
                variant="secondary"
                iconLeft="graphic_eq"
                loading={voiceBusy}
                disabled={voiceBusy || !groqKey.trim()}
                onClick={() => void handleSaveGroqKey()}
                data-testid="groq-save-button"
              >
                Save Groq key
              </Button>
              {voiceStatus?.groqSource === "saved" ? (
                <Button
                  variant="danger"
                  iconLeft="delete"
                  disabled={voiceBusy}
                  onClick={() => void handleClearGroqKey()}
                  data-testid="groq-clear-button"
                >
                  Remove saved key
                </Button>
              ) : null}
            </div>
            {voiceError ? (
              <p role="alert" data-testid="voice-error" className="font-body text-body-sm text-error text-pretty">
                {voiceError}
              </p>
            ) : null}
            {voiceNote ? (
              <p role="status" data-testid="voice-note" className="font-body text-body-sm text-on-success-container bg-success-container rounded px-md py-sm text-pretty">
                {voiceNote}
              </p>
            ) : null}
          </div>
        </div>
      </section>

      {/* Onboarding & reset */}
      <section aria-label="Onboarding and reset" className="flex flex-col gap-md">
        <h2 className="font-headline text-headline-md text-on-surface" data-design-text-token="headline-md">
          Onboarding &amp; Reset
        </h2>
        <div className="bg-surface-container-lowest border border-outline-variant rounded-md divide-y divide-outline-variant">
          <div className="p-lg flex flex-wrap items-center justify-between gap-md">
            <div className="flex items-center gap-md min-w-0">
              <div className="w-10 h-10 rounded bg-surface border border-outline-variant flex items-center justify-center text-primary shrink-0">
                <MaterialIcon name="replay" className="text-[20px]" />
              </div>
              <div className="flex flex-col min-w-0 max-w-xl">
                <span className="font-body text-title-md text-on-surface" data-design-text-token="title-md">
                  Replay onboarding
                </span>
                <span className="font-body text-body-sm text-on-surface-variant text-pretty" data-design-text-token="body-sm">
                  Walk through the welcome, provider and permissions screens again. Your saved API keys and task history are kept.
                </span>
              </div>
            </div>
            <Button variant="secondary" iconLeft="replay" onClick={onReplay} data-testid="replay-onboarding-button">
              Replay
            </Button>
          </div>

          <div className="p-lg flex flex-col gap-md">
            <div className="flex flex-wrap items-center justify-between gap-md">
              <div className="flex items-center gap-md min-w-0">
                <div className="w-10 h-10 rounded bg-error-container border border-error/20 flex items-center justify-center text-error shrink-0">
                  <MaterialIcon name="delete" className="text-[20px]" />
                </div>
                <div className="flex flex-col min-w-0 max-w-xl">
                  <span className="font-body text-title-md text-on-surface" data-design-text-token="title-md">
                    Reset AERO setup
                  </span>
                  <span className="font-body text-body-sm text-on-surface-variant text-pretty" data-design-text-token="body-sm">
                    Remove onboarding progress, saved API keys and provider configurations from this PC. Task history stays in SQLite.
                  </span>
                </div>
              </div>
              {!confirmingReset ? (
                <Button
                  variant="danger"
                  iconLeft="restart_alt"
                  onClick={() => setConfirmingReset(true)}
                  data-testid="reset-open-button"
                >
                  Reset…
                </Button>
              ) : null}
            </div>

            {confirmingReset ? (
              <div
                role="alertdialog"
                aria-label="Confirm resetting AERO setup"
                data-testid="reset-confirm-panel"
                className="rounded-md border border-error/30 bg-error-container/50 p-lg flex flex-col gap-md"
              >
                <div className="flex items-start gap-sm">
                  <MaterialIcon name="warning" className="text-[20px] text-error shrink-0" />
                  <p className="font-body text-body-sm text-on-surface text-pretty">
                    This cannot be undone. AERO will forget your connected provider, delete the saved API keys from Windows Credential Manager and return to the Welcome screen. Running tasks are stopped.
                  </p>
                </div>
                <div className="flex flex-wrap items-center justify-end gap-sm">
                  <Button
                    variant="outline"
                    disabled={resetting}
                    onClick={() => setConfirmingReset(false)}
                    data-testid="reset-cancel-button"
                  >
                    Cancel
                  </Button>
                  <Button
                    variant="destructive"
                    iconLeft="delete_forever"
                    loading={resetting}
                    onClick={() => void handleConfirmReset()}
                    data-testid="reset-confirm-button"
                  >
                    {resetting ? "Resetting…" : "Reset everything"}
                  </Button>
                </div>
              </div>
            ) : null}
          </div>
        </div>
      </section>
    </>
  );
}
