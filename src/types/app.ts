import type { Permissions, ProviderId } from "./onboarding";

/** Mirrors Rust `db::ProviderConfig`. API keys stay in Credential Manager; `hasKey` is derived. */
export interface ProviderConfig {
  provider: ProviderId;
  model: string;
  baseUrl: string | null;
  verified: boolean;
  latencyMs: number | null;
  isActive: boolean;
  hasKey: boolean;
}

/** Mirrors Rust `db::TaskRecord`. */
export interface TaskRecord {
  id: string;
  title: string;
  prompt: string;
  status: "queued" | "running" | "completed" | "failed" | "cancelled" | "paused";
  stage: string;
  summary: string;
  result: string;
  error: string | null;
  provider: ProviderId | null;
  model: string | null;
  createdAt: string;
  updatedAt: string;
  completedAt: string | null;
}

/** Mirrors Rust `prefs::Preferences`. */
export interface Preferences {
  autoListen: boolean;
  hideAfterSubmit: boolean;
  launchAtStartup: boolean;
}

/** Mirrors Rust `AppOverview`. */
export interface AppOverview {
  appVersion: string;
  onboardingCompleted: boolean;
  provider: ProviderConfig | null;
  permissions: Permissions;
  dbPath: string;
  shortcutRegistered: boolean;
}

export type AppEventName =
  | "task://updated"
  | "task://deleted"
  | "task://cleared"
  | "preferences://updated"
  | "launcher://open"
  | "launcher://hide"
  | "voice://result"
  | "voice://error"
  | "voice://state"
  | "overlay://state"
  | "overlay://cursor";

export type OverlayPhase = "thinking" | "acting" | "done" | "error" | "stopped";
export type OverlayTone = "active" | "success" | "error" | "muted";

/** A monitor rectangle as fractions of the full virtual desktop. */
export interface OverlayMonitorRect {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

/** Mirrors Rust `overlay::Snapshot`. */
export interface OverlaySnapshot {
  active: boolean;
  phase: OverlayPhase;
  thought: string;
  tone: OverlayTone;
  cursorX: number | null;
  cursorY: number | null;
  monitors: OverlayMonitorRect[];
}

/** Mirrors Rust `overlay::CursorEvent`. Position is a fraction of the virtual desktop. */
export interface OverlayCursorEvent {
  x: number;
  y: number;
  pulse: boolean;
}

export interface VoiceResultPayload {
  text: string;
}

export interface ModelListRequest {
  provider: ProviderId;
  /** Newly typed key, or null to use the saved Credential Manager key. */
  apiKey: string | null;
  baseUrl: string | null;
}

/** Model reported by a provider's own API, verified for chat compatibility. */
export interface ModelInfo {
  id: string;
  category: "chat" | "realtime-voice";
}

export interface ModelListResult {
  ok: boolean;
  models: ModelInfo[];
  message: string;
}
export interface VoiceErrorPayload {
  message: string;
}
export interface VoiceStatePayload {
  state: "listening" | "stopped" | "transcribing";
}

export interface VoiceStatus {
  hasGroqKey: boolean;
  /** "saved" (Credential Manager) or "none". */
  groqSource: "saved" | "none";
  groqModel: string;
  /** "groq" when voice uses Groq Whisper, otherwise "windows". */
  engine: "groq" | "windows";
}

/** Mirrors Rust `subscriptions::SubscriptionStatus`. */
export interface SubscriptionStatus {
  provider: ProviderId;
  supported: boolean;
  signedIn: boolean;
  account: string | null;
  plan: string | null;
  expiresAt: number | null;
}
