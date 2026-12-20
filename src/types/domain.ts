import type { PermissionId, ProviderId } from "./onboarding";

export type { PermissionId, ProviderId };

export type ModelCategory = "chat" | "realtime-voice";

export interface ModelOption {
  value: string;
  label: string;
  /** Defaults to "chat". Real-time voice models are shown but never run text tasks. */
  category?: ModelCategory;
  /** Previously shipped id kept so existing saved connections keep working. */
  legacy?: boolean;
  /** Where the option came from: the verified catalogue or the provider's live list. */
  source?: "catalogue" | "provider";
}

export interface ProviderDef {
  id: ProviderId;
  /** Short product name used in summaries, e.g. "OpenRouter". */
  name: string;
  /** Heading shown above the configuration panel. */
  configTitle: string;
  /** Copy on the provider selection card. */
  cardDescription: string;
  needsKey: boolean;
  needsBaseUrl: boolean;
  defaultBaseUrl?: string;
  placeholderKey: string;
  models: ModelOption[];
  /** Older ids still accepted (but not offered as defaults) for saved connections. */
  legacyModels?: string[];
  /** Optional note shown under the model selector (e.g. Gemini Live category). */
  modelsNote?: string;
  /** Model ids available through the provider's consumer subscription. */
  subscriptionModels?: string[];
}

export interface PermissionDef {
  id: PermissionId;
  title: string;
  description: string;
  enableLabel: string;
  /** Material Symbol shown in the card header. */
  icon: string;
  /** Material Symbol shown on the enable button. */
  buttonIcon: string;
  /** Required permissions gate the Continue button. */
  required: boolean;
  /** Optional but suggested (shown as "Recommended" while disabled). */
  recommended?: boolean;
  summaryTitle: string;
  summaryHint: string;
  summaryIcon: string;
}
