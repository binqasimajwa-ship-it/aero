/** Shared domain types. Field names mirror the Rust structs in `src-tauri/src/onboarding.rs`. */

export type ProviderId =
  | "openai"
  | "gemini"
  | "anthropic"
  | "openrouter"
  | "nvidia"
  | "ollama"
  | "custom";

export type PermissionId = "screenCapture" | "mouseKeyboard" | "accessibility" | "microphone";

/** 0 Welcome, 1 Choose provider, 2 Permissions, 3 Summary. */
export type Step = 0 | 1 | 2 | 3;

export interface Permissions {
  screenCapture: boolean;
  mouseKeyboard: boolean;
  accessibility: boolean;
  /** Consent to use the microphone for voice commands in the launcher. */
  microphone: boolean;
}

/** Non-secret onboarding data persisted to disk. API keys never live here. */
export interface OnboardingState {
  version: 1;
  step: Step;
  completed: boolean;
  launchedAt: string | null;
  provider: ProviderId;
  model: string;
  baseUrl: string | null;
  verified: boolean;
  /** Latency of the successful verification check, in milliseconds. */
  latencyMs: number | null;
  permissions: Permissions;
  updatedAt: string;
}

export interface ConnectionRequest {
  provider: ProviderId;
  /** A newly typed key, or null/empty to use the key already in Credential Manager. */
  apiKey: string | null;
  model: string;
  baseUrl: string | null;
}

export interface ConnectionResult {
  ok: boolean;
  message: string;
  latencyMs: number | null;
}

/** Renderer-side verification view state; never persisted. */
export type ConnectionStatus =
  | { kind: "idle" }
  | { kind: "testing" }
  | { kind: "success"; latencyMs: number | null; message?: string }
  | { kind: "error"; label: string; detail: string };
