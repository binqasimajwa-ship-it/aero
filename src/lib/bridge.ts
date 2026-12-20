import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { PROVIDERS, isProviderId, providerSupportsSubscription } from "../config/providers";
import type {
  AppEventName,
  AppOverview,
  ModelListRequest,
  ModelListResult,
  OverlaySnapshot,
  Preferences,
  ProviderConfig,
  SubscriptionStatus,
  TaskRecord,
  VoiceStatus,
} from "../types/app";
import type {
  ConnectionRequest,
  ConnectionResult,
  OnboardingState,
  ProviderId,
} from "../types/onboarding";
import { createInitialState, nowIso, requiredPermissionsEnabled } from "../state/onboardingReducer";
import { previewBackend } from "./previewBackend";

/**
 * Thin bridge between the renderer and the Rust backend.
 *
 * Inside the AERO Windows app every call goes to Tauri commands:
 *   state      -> %APPDATA%/com.aero.desktop/onboarding.json
 *   secrets    -> Windows Credential Manager
 *   configs    -> SQLite (provider_configs, preferences, tasks)
 *   connection -> real network requests from Rust
 *   events     -> task://updated, preferences://updated, launcher://*, voice://*
 *
 * Outside Tauri (`npm run dev` in a browser) a preview backend keeps the UI
 * reviewable. It never touches the desktop state file, SQLite or credentials.
 */
export const IS_DESKTOP =
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export const RUNTIME: "desktop" | "preview" = IS_DESKTOP ? "desktop" : "preview";

export function errorMessage(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return "Something went wrong while talking to the AERO backend.";
}

async function command<T>(name: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(name, args);
  } catch (error) {
    throw new Error(errorMessage(error));
  }
}

/* -------------------------------------------------------------------------- */
/* Browser preview state                                                      */
/* -------------------------------------------------------------------------- */

const PREVIEW_STATE_KEY = "aero.preview.state.v1";
let previewMemoryState: OnboardingState | null = null;

function previewLoad(): OnboardingState | null {
  try {
    const raw = window.localStorage.getItem(PREVIEW_STATE_KEY);
    if (!raw) return previewMemoryState;
    const parsed = JSON.parse(raw) as Partial<OnboardingState>;
    if (!isProviderId(parsed.provider)) return previewMemoryState;
    const base = createInitialState();
    return {
      ...base,
      ...parsed,
      provider: parsed.provider,
      permissions: { ...base.permissions, ...(parsed.permissions ?? {}) },
      version: 1,
    } as OnboardingState;
  } catch {
    return previewMemoryState;
  }
}

function previewPersist(state: OnboardingState): OnboardingState {
  previewMemoryState = state;
  try {
    window.localStorage.setItem(PREVIEW_STATE_KEY, JSON.stringify(state));
  } catch {
    /* localStorage can be unavailable in private contexts; memory still works. */
  }
  return state;
}

function previewLaunch(state: OnboardingState): OnboardingState {
  if (!state.verified) throw new Error("Verify your AI provider connection before launching AERO.");
  if (!requiredPermissionsEnabled(state.permissions)) {
    throw new Error("Enable the required permissions before launching AERO.");
  }
  const next: OnboardingState = {
    ...state,
    step: 3,
    completed: true,
    launchedAt: nowIso(),
    updatedAt: nowIso(),
  };
  previewPersist(next);
  previewBackend.onOnboardingLaunched(next);
  return next;
}

/* -------------------------------------------------------------------------- */
/* Events                                                                     */
/* -------------------------------------------------------------------------- */

/** Subscribe to backend events. Works identically in Tauri and browser preview. */
export async function subscribe<T>(event: AppEventName, handler: (payload: T) => void): Promise<() => void> {
  if (!IS_DESKTOP) return previewBackend.subscribe<T>(event, handler);
  try {
    return await listen<T>(event, (message) => handler(message.payload));
  } catch (error) {
    console.error(`[aero] could not subscribe to ${event}`, error);
    return () => undefined;
  }
}

/* -------------------------------------------------------------------------- */
/* Onboarding                                                                 */
/* -------------------------------------------------------------------------- */

let writeQueue: Promise<unknown> = Promise.resolve();

function serialized<T>(job: () => Promise<T>): Promise<T> {
  const run = writeQueue.then(job);
  writeQueue = run.catch(() => undefined);
  return run;
}

export async function loadOnboardingState(): Promise<OnboardingState | null> {
  if (!IS_DESKTOP) return previewLoad();
  return command<OnboardingState | null>("load_onboarding_state");
}

/** Queued so rapid step changes can never land on disk out of order. */
export function saveOnboardingState(state: OnboardingState): Promise<OnboardingState> {
  return serialized(async () => {
    if (!IS_DESKTOP) return previewPersist(state);
    return command<OnboardingState>("save_onboarding_state", { state });
  });
}

/** Final onboarding step: marks complete, saves the active provider to SQLite. */
export function launchAero(state: OnboardingState): Promise<OnboardingState> {
  return serialized(async () => {
    if (!IS_DESKTOP) return previewLaunch(state);
    return command<OnboardingState>("launch_aero", { state });
  });
}

/** Clears onboarding progress, stored API keys and provider configurations. */
export async function resetOnboardingState(): Promise<void> {
  await writeQueue.catch(() => undefined);
  if (!IS_DESKTOP) {
    previewBackend.resetSetup();
    previewMemoryState = null;
    try {
      window.localStorage.removeItem(PREVIEW_STATE_KEY);
    } catch {
      /* ignore */
    }
    return;
  }
  await command<void>("reset_onboarding_state");
}

export async function getSavedProviders(): Promise<ProviderId[]> {
  if (!IS_DESKTOP) return previewBackend.savedProviders();
  const ids = await command<string[]>("get_saved_providers");
  return ids.filter(isProviderId);
}

/* -------------------------------------------------------------------------- */
/* Providers                                                                  */
/* -------------------------------------------------------------------------- */

export async function saveApiKey(provider: ProviderId, key: string): Promise<void> {
  if (!IS_DESKTOP) {
    previewBackend.saveKey(provider, key);
    return;
  }
  await command<void>("save_api_key", { provider, apiKey: key });
}

export async function testProviderConnection(request: ConnectionRequest): Promise<ConnectionResult> {
  if (!IS_DESKTOP) return previewBackend.testConnection(request);
  try {
    return await invoke<ConnectionResult>("test_connection", { request });
  } catch (error) {
    return { ok: false, message: errorMessage(error), latencyMs: null };
  }
}

/**
 * Asks the provider which chat models it currently offers. The Rust side
 * filters out embedding, speech, image and real-time voice models before
 * anything reaches the selector. Failures are returned, never thrown, so the
 * verified built-in list stays usable offline.
 */
export async function listProviderModels(request: ModelListRequest): Promise<ModelListResult> {
  if (!IS_DESKTOP) return previewBackend.listModels(request);
  try {
    return await invoke<ModelListResult>("list_provider_models", { request });
  } catch (error) {
    return { ok: false, models: [], message: errorMessage(error) };
  }
}

export async function listProviderConfigs(): Promise<ProviderConfig[]> {
  if (!IS_DESKTOP) return previewBackend.listProviderConfigs();
  return command<ProviderConfig[]>("list_provider_configs");
}

export async function saveProviderConfig(config: ProviderConfig): Promise<ProviderConfig> {
  if (!IS_DESKTOP) return previewBackend.saveProviderConfig(config);
  return command<ProviderConfig>("save_provider_config", { config });
}

/* -------------------------------------------------------------------------- */
/* Subscription sign-in (Claude Pro/Max, ChatGPT/Codex)                        */
/* -------------------------------------------------------------------------- */

function previewSubscription(provider: ProviderId): SubscriptionStatus {
  return {
    provider,
    supported: providerSupportsSubscription(provider),
    signedIn: false,
    account: null,
    plan: null,
    expiresAt: null,
  };
}

export async function getSubscriptionStatus(provider: ProviderId): Promise<SubscriptionStatus> {
  if (!IS_DESKTOP) return previewSubscription(provider);
  return command<SubscriptionStatus>("subscription_status", { provider });
}

/** Opens the provider's sign-in page in the browser and waits for the callback. */
export async function signInSubscription(provider: ProviderId): Promise<SubscriptionStatus> {
  if (!IS_DESKTOP) {
    throw new Error("Subscription sign-in is available in the AERO desktop app.");
  }
  return command<SubscriptionStatus>("subscription_login", { provider });
}

export async function signOutSubscription(provider: ProviderId): Promise<void> {
  if (!IS_DESKTOP) return;
  await command<void>("subscription_logout", { provider });
}

/* -------------------------------------------------------------------------- */
/* Preferences                                                                */
/* -------------------------------------------------------------------------- */

export async function getPreferences(): Promise<Preferences> {
  if (!IS_DESKTOP) return previewBackend.getPreferences();
  return command<Preferences>("get_preferences");
}

export async function updatePreferences(preferences: Preferences): Promise<Preferences> {
  if (!IS_DESKTOP) return previewBackend.updatePreferences(preferences);
  return command<Preferences>("update_preferences", { preferences });
}

/* -------------------------------------------------------------------------- */
/* Overview and tasks                                                         */
/* -------------------------------------------------------------------------- */

export async function getAppOverview(): Promise<AppOverview> {
  if (!IS_DESKTOP) {
    const onboarding = previewLoad();
    return {
      appVersion: "2.4.1",
      onboardingCompleted: Boolean(onboarding?.completed),
      provider: previewBackend.getActiveProviderConfig(),
      permissions: onboarding?.permissions ?? createInitialState().permissions,
      dbPath: "Browser preview (no SQLite)",
      shortcutRegistered: false,
    };
  }
  return command<AppOverview>("get_app_overview");
}

export async function submitTask(prompt: string): Promise<TaskRecord> {
  if (!IS_DESKTOP) return previewBackend.submitTask(prompt);
  return command<TaskRecord>("submit_task", { prompt });
}

export async function listTasks(limit?: number): Promise<TaskRecord[]> {
  if (!IS_DESKTOP) return previewBackend.listTasks(limit);
  return command<TaskRecord[]>("list_tasks", { limit: limit ?? null });
}

export async function getTask(id: string): Promise<TaskRecord | null> {
  if (!IS_DESKTOP) return previewBackend.getTask(id);
  return command<TaskRecord | null>("get_task", { id });
}

export async function cancelTask(id: string): Promise<boolean> {
  if (!IS_DESKTOP) return previewBackend.cancelTask(id);
  return command<boolean>("cancel_task", { id });
}

export async function deleteTask(id: string): Promise<boolean> {
  if (!IS_DESKTOP) return previewBackend.deleteTask(id);
  return command<boolean>("delete_task", { id });
}

export async function clearTaskHistory(): Promise<number> {
  if (!IS_DESKTOP) return previewBackend.clearTasks();
  return command<number>("clear_task_history");
}

/* -------------------------------------------------------------------------- */
/* Windows and voice                                                          */
/* -------------------------------------------------------------------------- */

export async function showLauncher(): Promise<void> {
  if (!IS_DESKTOP) {
    previewBackend.showLauncher();
    return;
  }
  await command<void>("show_launcher");
}

export async function hideLauncher(): Promise<void> {
  if (!IS_DESKTOP) {
    previewBackend.hideLauncher();
    return;
  }
  await command<void>("hide_launcher");
}

export async function setLauncherCompact(compact: boolean): Promise<void> {
  if (!IS_DESKTOP) return;
  await command<void>("set_launcher_compact", { compact });
}

/** Browser-preview-only voice status; the installed app persists the key securely. */
let previewGroqVoiceKey = false;
const previewVoiceStatus = (): VoiceStatus => ({
  hasGroqKey: previewGroqVoiceKey,
  groqSource: previewGroqVoiceKey ? "saved" : "none",
  groqModel: "whisper-large-v3-turbo",
  engine: previewGroqVoiceKey ? "groq" : "windows",
});

/** Which speech engine the launcher uses and where its Groq key comes from. */
export async function getVoiceStatus(): Promise<VoiceStatus> {
  if (!IS_DESKTOP) return previewVoiceStatus();
  return command<VoiceStatus>("get_voice_status");
}

/* -------------------------------------------------------------------------- */
/* Desktop presence overlay                                                   */
/* -------------------------------------------------------------------------- */

const INACTIVE_OVERLAY: OverlaySnapshot = {
  active: false,
  phase: "thinking",
  thought: "",
  tone: "active",
  cursorX: null,
  cursorY: null,
  monitors: [],
};

/** Current state of the cursor/thought overlay (inactive in browser preview). */
export async function getOverlaySnapshot(): Promise<OverlaySnapshot> {
  if (!IS_DESKTOP) return INACTIVE_OVERLAY;
  return command<OverlaySnapshot>("overlay_snapshot");
}

/** Saves a user Groq speech-to-text key in Windows Credential Manager. */
export async function saveGroqVoiceKey(apiKey: string): Promise<VoiceStatus> {
  if (!IS_DESKTOP) {
    if (!apiKey.trim()) throw new Error("Enter your Groq API key first.");
    previewGroqVoiceKey = true;
    return previewVoiceStatus();
  }
  return command<VoiceStatus>("save_groq_voice_key", { apiKey });
}

/** Removes the user-saved Groq key. Voice input falls back to Windows speech. */
export async function clearGroqVoiceKey(): Promise<VoiceStatus> {
  if (!IS_DESKTOP) {
    previewGroqVoiceKey = false;
    return previewVoiceStatus();
  }
  return command<VoiceStatus>("clear_groq_voice_key");
}

/** Opens Groq's API key page in the default browser so the user can create a key. */
export async function openGroqConsole(): Promise<void> {
  if (!IS_DESKTOP) {
    window.open("https://console.groq.com/keys", "_blank", "noopener,noreferrer");
    return;
  }
  await command<void>("open_groq_console");
}

export async function startVoiceListening(): Promise<void> {
  if (!IS_DESKTOP) return previewBackend.startVoice();
  await command<void>("start_voice_listening");
}

export async function stopVoiceListening(): Promise<void> {
  if (!IS_DESKTOP) return previewBackend.stopVoice();
  await command<void>("stop_voice_listening");
}

/** Kept for provider metadata lookups used by both runtimes. */
export function providerById(id: ProviderId) {
  return PROVIDERS[id];
}
