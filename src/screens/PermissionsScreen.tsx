import { useEffect, useState } from "react";
import permissionScreenCapture from "../assets/illustrations/permission-screen-capture.png";
import permissionMouseKeyboard from "../assets/illustrations/permission-mouse-keyboard.png";
import permissionAccessibility from "../assets/illustrations/permission-accessibility.png";
import { PERMISSION_ORDER, PERMISSIONS } from "../config/permissions";
import { Button } from "../components/Button";
import { MaterialIcon } from "../components/MaterialIcon";
import { MicrophoneIllustration } from "../components/MicrophoneIllustration";
import { PermissionCard } from "../components/PermissionCard";
import { ScreenHeader } from "../components/ScreenHeader";
import { errorMessage, getVoiceStatus, openGroqConsole, saveGroqVoiceKey } from "../lib/bridge";
import { requiredPermissionsEnabled } from "../state/onboardingReducer";
import type { VoiceStatus } from "../types/app";
import type { OnboardingState, PermissionId } from "../types/onboarding";

/** The three Stitch illustrations; Microphone uses the matching inline SVG. */
const ILLUSTRATIONS: Partial<Record<PermissionId, string>> = {
  screenCapture: permissionScreenCapture,
  mouseKeyboard: permissionMouseKeyboard,
  accessibility: permissionAccessibility,
};

interface PermissionsScreenProps {
  state: OnboardingState;
  onToggle: (id: PermissionId) => void;
  onBack: () => void;
  onContinue: () => void;
}

/**
 * Screen 3 of 4: "Give AERO the ability to work."
 * The two permissions marked Required gate Continue; Windows Accessibility and
 * Microphone are optional (Microphone is recommended for voice commands).
 */
export function PermissionsScreen({ state, onToggle, onBack, onContinue }: PermissionsScreenProps) {
  const canContinue = requiredPermissionsEnabled(state.permissions);
  const enabledCount = PERMISSION_ORDER.filter((id) => state.permissions[id]).length;

  const [groqStatus, setGroqStatus] = useState<VoiceStatus | null>(null);
  const [groqKey, setGroqKey] = useState("");
  const [showGroqKey, setShowGroqKey] = useState(false);
  const [groqBusy, setGroqBusy] = useState(false);
  const [groqError, setGroqError] = useState<string | null>(null);
  const [groqNote, setGroqNote] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    void getVoiceStatus()
      .then((status) => {
        if (!cancelled) setGroqStatus(status);
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, []);

  async function handleSaveGroqKey() {
    if (groqBusy) return;
    const key = groqKey.trim();
    setGroqError(null);
    setGroqNote(null);
    if (!key) {
      setGroqError("Enter your Groq API key first.");
      return;
    }
    if (/\s/.test(key)) {
      setGroqError("API keys cannot contain spaces.");
      return;
    }
    setGroqBusy(true);
    try {
      const status = await saveGroqVoiceKey(key);
      setGroqStatus(status);
      setGroqKey("");
      setShowGroqKey(false);
      setGroqNote("Groq voice transcription is ready. AERO will use it for your voice commands.");
    } catch (error) {
      setGroqError(errorMessage(error));
    } finally {
      setGroqBusy(false);
    }
  }

  return (
    <main
      data-screen="permissions"
      className="flex-1 w-full max-w-5xl mx-auto px-2xl py-2xl flex flex-col justify-between gap-xl"
    >
      <ScreenHeader
        title="Give AERO the ability to work."
        subtitle="AERO needs a few permissions to interact with your computer safely."
      />

      <section aria-label="System Permissions" className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-lg items-stretch">
        {PERMISSION_ORDER.map((id) => (
          <PermissionCard
            key={id}
            permission={PERMISSIONS[id]}
            image={ILLUSTRATIONS[id]}
            illustration={id === "microphone" ? <MicrophoneIllustration /> : undefined}
            enabled={state.permissions[id]}
            onToggle={onToggle}
          />
        ))}
      </section>

      {/* Voice input setup: each user creates and enters their own Groq key. */}
      <section
        aria-label="Voice input setup"
        data-testid="onboarding-groq"
        className="bg-surface border border-outline-variant rounded-md p-lg flex flex-col gap-md"
      >
        <div className="flex flex-wrap items-start justify-between gap-md">
          <div className="flex items-start gap-md min-w-0">
            <div className="w-10 h-10 rounded bg-surface-container-lowest border border-outline-variant flex items-center justify-center text-primary shrink-0">
              <MaterialIcon name="graphic_eq" className="text-[20px]" />
            </div>
            <div className="flex flex-col gap-xs min-w-0">
              <h2 className="font-body text-title-md text-on-surface">
                Voice input with Groq <span className="text-on-surface-variant font-normal">(optional, recommended)</span>
              </h2>
              <p className="font-body text-body-sm text-on-surface-variant text-pretty">
                AERO can turn your voice into commands with Groq Whisper. You use your own Groq API key, stored securely on this PC.
              </p>
            </div>
          </div>
          <span
            data-testid="onboarding-groq-status"
            className={`px-sm py-[2px] rounded-full font-body text-label-sm shrink-0 ${
              groqStatus?.hasGroqKey ? "bg-success-container text-on-success-container" : "bg-surface-container-lowest text-on-surface-variant border border-outline-variant"
            }`}
          >
            {groqStatus?.hasGroqKey ? "Groq key saved" : "Not set up yet"}
          </span>
        </div>

        <div className="grid grid-cols-1 md:grid-cols-2 gap-lg items-start">
          <ol className="list-decimal pl-lg font-body text-body-sm text-on-surface-variant flex flex-col gap-xs text-pretty">
            <li>
              Click <strong className="text-on-surface">Create a Groq API key</strong> below and sign in to Groq (or create a free account).
            </li>
            <li>
              Open <strong className="text-on-surface">API Keys</strong>, click <strong className="text-on-surface">Create API Key</strong>, name it AERO and copy the key (it starts with <code className="font-mono">gsk_</code>).
            </li>
            <li>
              Paste the key here and click <strong className="text-on-surface">Save key</strong>. It is kept in Windows Credential Manager.
            </li>
          </ol>

          <div className="flex flex-col gap-xs">
            <div className="flex flex-wrap items-center justify-between gap-sm">
              <label htmlFor="onboarding-groq-key" className="font-body text-label-lg text-on-surface" data-design-text-token="label-lg">
                Groq API key
              </label>
              <Button
                id="onboarding-groq-console-btn"
                variant="outline"
                iconLeft="open_in_new"
                onClick={() => void openGroqConsole()}
                data-testid="onboarding-groq-console-button"
              >
                Create a Groq API key
              </Button>
            </div>
            <div className="relative flex items-center">
              <input
                id="onboarding-groq-key"
                data-testid="onboarding-groq-key-input"
                type={showGroqKey ? "text" : "password"}
                value={groqKey}
                onChange={(event) => {
                  setGroqKey(event.target.value);
                  setGroqError(null);
                  setGroqNote(null);
                }}
                placeholder={groqStatus?.hasGroqKey ? "Saved securely - enter a new key to replace it" : "gsk_..."}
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
              Optional: you can skip this and add a key later in Settings &gt; Voice Input. Without a key, AERO falls back to Windows speech recognition.
            </span>
            <div className="flex flex-wrap items-center gap-sm pt-xs">
              <Button
                id="onboarding-groq-save-btn"
                variant="secondary"
                iconLeft="graphic_eq"
                loading={groqBusy}
                disabled={groqBusy || !groqKey.trim()}
                onClick={() => void handleSaveGroqKey()}
                data-testid="onboarding-groq-save-button"
              >
                Save key
              </Button>
            </div>
            {groqError ? (
              <p role="alert" data-testid="onboarding-groq-error" className="font-body text-body-sm text-error text-pretty">
                {groqError}
              </p>
            ) : null}
            {groqNote ? (
              <p
                role="status"
                data-testid="onboarding-groq-note"
                className="font-body text-body-sm text-on-success-container bg-success-container rounded px-md py-sm text-pretty"
              >
                {groqNote}
              </p>
            ) : null}
          </div>
        </div>
      </section>

      {/* Microphone uses Groq Whisper or Windows speech recognition and OS-level privacy settings. */}
      <p
        data-testid="microphone-hint"
        className="flex items-start justify-center gap-xs font-body text-body-sm text-on-surface-variant text-center text-pretty"
      >
        <MaterialIcon name="info" className="text-[16px] shrink-0 mt-[1px]" />
        <span>
          If voice cannot start, turn on microphone access for desktop apps in Windows Settings &gt; Privacy &amp; security &gt; Microphone, or type your command instead.
        </span>
      </p>

      <footer className="flex items-center justify-between pt-sm border-t border-outline-variant">
        <Button variant="outline" iconLeft="arrow_back" onClick={onBack}>
          Back
        </Button>
        <Button
          iconRight="arrow_forward"
          size="compact"
          disabled={!canContinue}
          onClick={onContinue}
          title={
            canContinue
              ? undefined
              : "Enable Screen Capture and Mouse & Keyboard control to continue"
          }
          aria-label={canContinue ? undefined : `Continue. ${enabledCount} of ${PERMISSION_ORDER.length} permissions enabled. Enable the required permissions to continue.`}
          data-testid="permissions-continue-button"
        >
          Continue
        </Button>
      </footer>
    </main>
  );
}
