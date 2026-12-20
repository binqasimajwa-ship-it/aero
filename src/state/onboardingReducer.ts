import { PERMISSIONS, REQUIRED_PERMISSIONS } from "../config/permissions";
import { defaultModelFor } from "../config/providers";
import type { OnboardingState, Permissions, ProviderId, Step } from "../types/onboarding";

export const STATE_VERSION = 1 as const;

export function nowIso(): string {
  return new Date().toISOString();
}

/** Fresh onboarding state. The first provider is pre-selected, matching Stitch. */
export function createInitialState(now: string = nowIso()): OnboardingState {
  return {
    version: STATE_VERSION,
    step: 0,
    completed: false,
    launchedAt: null,
    provider: "openai",
    model: defaultModelFor("openai"),
    baseUrl: null,
    verified: false,
    latencyMs: null,
    permissions: { screenCapture: false, mouseKeyboard: false, accessibility: false, microphone: false },
    updatedAt: now,
  };
}

export function requiredPermissionsEnabled(permissions: Permissions): boolean {
  return REQUIRED_PERMISSIONS.every((id) => permissions[id]);
}

export function allPermissionsEnabled(permissions: Permissions): boolean {
  return Object.values(permissions).every(Boolean);
}

/**
 * Forward navigation gates. Going back is always allowed.
 * Mirrors the guard in `src-tauri/src/onboarding.rs::normalize`.
 */
export function canEnterStep(state: OnboardingState, target: Step): boolean {
  if (target <= 1) return true;
  if (!state.verified) return false;
  if (target >= 3 && !requiredPermissionsEnabled(state.permissions)) return false;
  return true;
}

/** UI labels for the provider summary rows. */
export function permissionSummaryLabel(id: keyof Permissions, enabled: boolean): string {
  if (enabled) return "Enabled";
  return PERMISSIONS[id].required ? "Not Enabled" : "Not Enabled";
}

export type OnboardingAction =
  | { type: "HYDRATE"; state: OnboardingState }
  | { type: "GO_TO_STEP"; step: Step }
  | { type: "SELECT_PROVIDER"; provider: ProviderId; model: string; baseUrl: string | null }
  | { type: "SET_MODEL"; model: string }
  | { type: "SET_BASE_URL"; baseUrl: string | null }
  | { type: "SET_VERIFIED"; verified: boolean; latencyMs?: number | null }
  | { type: "TOGGLE_PERMISSION"; permission: keyof Permissions }
  | { type: "LAUNCHED"; state: OnboardingState }
  | { type: "REPLAY" }
  | { type: "RESET" };

function withUpdate(state: OnboardingState, patch: Partial<OnboardingState>): OnboardingState {
  return { ...state, ...patch, updatedAt: nowIso() };
}

export function onboardingReducer(state: OnboardingState, action: OnboardingAction): OnboardingState {
  switch (action.type) {
    case "HYDRATE":
      return action.state;
    case "GO_TO_STEP": {
      if (action.step === state.step) return state;
      if (action.step > state.step && !canEnterStep(state, action.step)) return state;
      return withUpdate(state, { step: action.step });
    }
    case "SELECT_PROVIDER": {
      if (action.provider === state.provider) return state;
      return withUpdate(state, {
        provider: action.provider,
        model: action.model,
        baseUrl: action.baseUrl,
        verified: false,
        latencyMs: null,
        // Changing provider invalidates any earlier verification; the new
        // provider must be verified on its own before continuing.
      });
    }
    case "SET_MODEL": {
      if (action.model === state.model) return state;
      return withUpdate(state, { model: action.model, verified: false, latencyMs: null });
    }
    case "SET_BASE_URL": {
      // An empty string is a legitimate (invalid) edit; null means the field is
      // not applicable to the current provider.
      const next = action.baseUrl;
      if (next === state.baseUrl) return state;
      return withUpdate(state, { baseUrl: next, verified: false, latencyMs: null });
    }
    case "SET_VERIFIED": {
      const latency = action.verified ? action.latencyMs ?? null : null;
      if (action.verified === state.verified && latency === state.latencyMs) return state;
      return withUpdate(state, { verified: action.verified, latencyMs: latency });
    }
    case "TOGGLE_PERMISSION": {
      return withUpdate(state, {
        permissions: { ...state.permissions, [action.permission]: !state.permissions[action.permission] },
      });
    }
    case "LAUNCHED":
      return action.state;
    case "REPLAY": {
      // Walk through onboarding again without discarding saved choices.
      return withUpdate(state, {
        completed: false,
        launchedAt: null,
        step: 0,
        // A fresh walkthrough must pass the connection check again.
        verified: false,
        latencyMs: null,
      });
    }
    case "RESET":
      return createInitialState();
    default:
      return state;
  }
}
