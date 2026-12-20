import type { ModelCategory, ModelOption, ProviderDef, ProviderId } from "../types/domain";
import type { ModelInfo } from "../types/app";

/**
 * Provider catalogue and model lists.
 *
 * Defaults and alternatives were checked against official sources:
 *  - OpenAI: platform.openai.com/docs/models
 *  - Google: ai.google.dev/gemini-api/docs/models (gemini-4-live is Live API /
 *    BidiGenerateContent only and is therefore categorised as real-time voice)
 *  - Anthropic: docs.anthropic.com model overview
 *  - OpenRouter: live https://openrouter.ai/api/v1/models catalogue (namespaced
 *    ids, where Anthropic models use dots and NVIDIA's slug is shorter)
 *  - NVIDIA NIM: integrate.api.nvidia.com/v1/models + docs.api.nvidia.com
 *  - Ollama: ollama.com/library
 *
 * The first model in each list is the best general-purpose chat default.
 * Previously shipped ids stay in `legacyModels` so existing saved connections
 * keep working; they are shown as "Previous model" only while selected.
 */

function chat(value: string, label: string): ModelOption {
  return { value, label, category: "chat", source: "catalogue" };
}

function realtime(value: string, label: string): ModelOption {
  return { value, label, category: "realtime-voice", source: "catalogue" };
}

export const PROVIDERS: Record<ProviderId, ProviderDef> = {
  openai: {
    id: "openai",
    name: "OpenAI",
    configTitle: "OpenAI Configuration",
    cardDescription: "GPT-6 family for fast desktop planning and reasoning.",
    needsKey: true,
    needsBaseUrl: false,
    placeholderKey: "sk-proj-...",
    models: [
      chat("gpt-6.3-astra", "gpt-6.3-astra (Recommended - best general-purpose)"),
      chat("gpt-6.2-sol", "gpt-6.2-sol (Balanced reasoning)"),
      chat("gpt-6.1-terra", "gpt-6.1-terra (Reliable everyday tasks)"),
      chat("gpt-6-luna", "gpt-6-luna (Fast and lightweight)"),
    ],
    legacyModels: ["gpt-4.1", "gpt-4o", "o3-mini"],
    subscriptionModels: [
      "gpt-6.2-astra",
      "gpt-6.2-sol",
      "gpt-6.1-terra",
      "gpt-6.1-sol",
      "gpt-6-astra",
      "gpt-6-sol",
      "gpt-6-luna",
      "gpt-5.6-sol",
      "gpt-5.6-terra",
      "gpt-5.6-luna",
      "gpt-5.5",
      "gpt-5.4-mini",
    ],
  },
  gemini: {
    id: "gemini",
    name: "Google Gemini",
    configTitle: "Google Gemini Configuration",
    cardDescription: "Gemini 4 multimodal models with long-context memory.",
    needsKey: true,
    needsBaseUrl: false,
    placeholderKey: "AIza...",
    models: [
      chat("gemini-4-neon", "gemini-4-neon (Recommended - frontier general-purpose)"),
      chat("gemini-4-hydrogen", "gemini-4-hydrogen (Fast multimodal)"),
      chat("gemini-4-argon", "gemini-4-argon (Deprecated by Google)"),
      realtime("gemini-4-live", "gemini-4-live (Real-time voice - Live API only)"),
    ],
    legacyModels: ["gemini-2.5-pro", "gemini-2.5-flash"],
    modelsNote:
      "Gemini 4 Live is a real-time voice model that works over the Live API (WebSocket) only. It is not a chat model and cannot run text tasks.",
  },
  anthropic: {
    id: "anthropic",
    name: "Anthropic",
    configTitle: "Anthropic Configuration",
    cardDescription: "Claude 5 models tuned for reliable UI tool execution.",
    needsKey: true,
    needsBaseUrl: false,
    placeholderKey: "sk-ant-...",
    models: [
      chat("claude-sonnet-5-5", "claude-sonnet-5-5 (Recommended - best general-purpose)"),
      chat("claude-opus-5-5", "claude-opus-5-5 (Deep planning)"),
      chat("claude-fable-5-2", "claude-fable-5-2 (Creative writing)"),
      chat("claude-haiku-5-5", "claude-haiku-5-5 (Fast and lightweight)"),
    ],
    legacyModels: ["claude-sonnet-4", "claude-opus-4"],
    subscriptionModels: ["claude-sonnet-5-5", "claude-opus-5-5", "claude-fable-5-2", "claude-haiku-5-5"],
  },
  openrouter: {
    id: "openrouter",
    name: "OpenRouter",
    configTitle: "OpenRouter Configuration",
    cardDescription: "Unified gateway routing across 100+ frontier models.",
    needsKey: true,
    needsBaseUrl: true,
    defaultBaseUrl: "https://openrouter.ai/api/v1",
    placeholderKey: "sk-or-...",
    models: [
      chat("openrouter/auto", "openrouter/auto (Recommended - smart routing)"),
      chat("openai/gpt-6.3-astra", "openai/gpt-6.3-astra (OpenAI)"),
      chat("openai/gpt-6.2-sol", "openai/gpt-6.2-sol (OpenAI)"),
      chat("openai/gpt-6.1-terra", "openai/gpt-6.1-terra (OpenAI)"),
      chat("openai/gpt-6-luna", "openai/gpt-6-luna (OpenAI)"),
      chat("google/gemini-4-neon", "google/gemini-4-neon (Google)"),
      chat("google/gemini-4-hydrogen", "google/gemini-4-hydrogen (Google)"),
      chat("google/gemini-4-argon", "google/gemini-4-argon (Google, deprecated)"),
      chat("anthropic/claude-sonnet-5.5", "anthropic/claude-sonnet-5.5 (Anthropic)"),
      chat("anthropic/claude-opus-5.5", "anthropic/claude-opus-5.5 (Anthropic)"),
      chat("anthropic/claude-fable-5.2", "anthropic/claude-fable-5.2 (Anthropic)"),
      chat("anthropic/claude-haiku-5.5", "anthropic/claude-haiku-5.5 (Anthropic)"),
      chat("nvidia/nemotron-3.5-super-vl", "nvidia/nemotron-3.5-super-vl (NVIDIA)"),
      chat("qwen/qwen4-35b-a3b", "qwen/qwen4-35b-a3b (Qwen)"),
      chat("z-ai/glm-5.3", "z-ai/glm-5.3 (Z.ai)"),
      chat("z-ai/glm-5.3-flash", "z-ai/glm-5.3-flash (Z.ai)"),
      chat("deepseek/deepseek-v4.1-flash-1214", "deepseek/deepseek-v4.1-flash-1214 (DeepSeek)"),
    ],
    legacyModels: ["anthropic/claude-sonnet-4", "openai/gpt-4.1", "google/gemini-2.5-pro"],
  },
  nvidia: {
    id: "nvidia",
    name: "NVIDIA NIM",
    configTitle: "NVIDIA NIM Configuration",
    cardDescription: "GPU-accelerated inference microservices with low latency.",
    needsKey: true,
    needsBaseUrl: true,
    defaultBaseUrl: "https://integrate.api.nvidia.com/v1",
    placeholderKey: "nvapi-...",
    models: [
      chat("nvidia/nemotron-3.5-super-vl-120b-a12b", "nvidia/nemotron-3.5-super-vl-120b-a12b (Recommended)"),
    ],
    legacyModels: ["meta/llama-3.3-70b-instruct", "nvidia/llama-3.1-nemotron-70b-instruct"],
  },
  ollama: {
    id: "ollama",
    name: "Ollama",
    configTitle: "Ollama (Local) Configuration",
    cardDescription: "Private on-device models running directly on Windows.",
    needsKey: false,
    needsBaseUrl: true,
    defaultBaseUrl: "http://localhost:11434/v1",
    placeholderKey: "",
    models: [
      chat("qwen4", "qwen4 (Recommended - general-purpose local model)"),
      chat("glm-5.3", "glm-5.3 (Strong reasoning)"),
      chat("glm-5.3-flash", "glm-5.3-flash (Fast, lightweight)"),
      chat("deepseek-v4.1-flash", "deepseek-v4.1-flash (Fast coding and chat)"),
    ],
    legacyModels: ["qwen2.5:14b", "llama3.2-vision:11b", "mistral-nemo:12b"],
  },
  custom: {
    id: "custom",
    name: "Custom",
    configTitle: "Custom OpenAI-Compatible Configuration",
    cardDescription: "Connect Azure OpenAI, vLLM, LiteLLM, or any enterprise REST endpoint.",
    needsKey: true,
    needsBaseUrl: true,
    defaultBaseUrl: "https://api.enterprise.local/v1",
    placeholderKey: "Enter bearer token or API key",
    models: [
      chat("custom-model", "custom-default-model (custom-model)"),
      chat("vllm-llama-3.3", "vllm-llama-3.3-70b (vllm-llama-3.3)"),
    ],
    legacyModels: [],
  },
};

/** Card order on the provider screen. */
export const PROVIDER_ORDER: ProviderId[] = [
  "openai",
  "gemini",
  "anthropic",
  "openrouter",
  "nvidia",
  "ollama",
  "custom",
];

export const DEFAULT_PROVIDER: ProviderId = "openai";

export function isProviderId(value: unknown): value is ProviderId {
  return typeof value === "string" && value in PROVIDERS;
}

export function getProvider(id: ProviderId): ProviderDef {
  return PROVIDERS[id];
}

/** True for real-time voice / audio-only model ids; these never run text tasks. */
export function isRealtimeVoiceModel(model: string): boolean {
  const m = model.trim().toLowerCase();
  return (
    m.includes("-live") ||
    m.includes("realtime") ||
    m.includes("real-time") ||
    m.endsWith("-audio") ||
    m.includes("audio-preview") ||
    m.startsWith("tts-") ||
    m.includes("live-translate")
  );
}

/** Shape check for a model id (colons only as one Ollama-style tag). */
export function isValidModelId(model: string): boolean {
  if (!model || model.trim() !== model || model.length > 256) return false;
  if (/[\s\u0000-\u001f\u007f]/.test(model) || model.startsWith("~")) return false;
  if (!model.includes(":")) return true;
  if (!/^[A-Za-z0-9._-]+:[A-Za-z0-9._-]+$/.test(model)) return false;
  return true;
}

export function isLegacyModel(providerId: ProviderId, model: string): boolean {
  return (PROVIDERS[providerId].legacyModels ?? []).includes(model);
}

/** Best general-purpose chat model for a provider (the first catalogue entry). */
export function defaultModelFor(id: ProviderId): string {
  const provider = PROVIDERS[id];
  const firstChat = provider.models.find((m) => (m.category ?? "chat") === "chat");
  return (firstChat ?? provider.models[0]).value;
}

/**
 * Models that may be saved and run as text tasks: the verified catalogue,
 * legacy ids kept for existing connections, and any chat-capable id returned
 * by a provider that exposes its own model list (OpenRouter, NVIDIA, Ollama,
 * custom endpoints). Real-time voice models are always rejected.
 */
export function providerAcceptsModel(providerId: ProviderId, model: string): boolean {
  if (!isValidModelId(model) || isRealtimeVoiceModel(model)) return false;
  const provider = PROVIDERS[providerId];
  if (provider.models.some((m) => m.value === model && (m.category ?? "chat") === "chat")) return true;
  if ((provider.legacyModels ?? []).includes(model)) return true;
  if ((provider.subscriptionModels ?? []).includes(model)) return true;
  return provider.needsBaseUrl;
}

/** True for providers that can use an existing Claude or ChatGPT subscription. */
export function providerSupportsSubscription(id: ProviderId): boolean {
  return id === "openai" || id === "anthropic";
}

/** Best model to pre-select after signing in with a subscription. */
export function defaultSubscriptionModel(id: ProviderId): string {
  if (id === "openai") return "gpt-6.2-astra";
  return defaultModelFor(id);
}

/**
 * Catalogue options for the selector: chat models first, then legacy models
 * (only useful when an existing connection already uses one), then real-time
 * voice models which the UI shows disabled.
 */
export function catalogueModelOptions(providerId: ProviderId): ModelOption[] {
  const provider = PROVIDERS[providerId];
  const chatModels = provider.models.filter((m) => (m.category ?? "chat") === "chat");
  const legacy: ModelOption[] = (provider.legacyModels ?? []).map((value) => ({
    value,
    label: `${value} (Previous model)`,
    category: "chat",
    legacy: true,
    source: "catalogue",
  }));
  const realtimeModels = provider.models.filter((m) => m.category === "realtime-voice");
  return [...chatModels, ...legacy, ...realtimeModels];
}

/**
 * Merges the built-in catalogue with models the provider reported live.
 * Dynamic models are only added when they are chat-capable and valid; ids
 * already in the catalogue are never duplicated or replaced.
 */
export function mergeProviderModels(providerId: ProviderId, dynamic: ModelInfo[] = []): ModelOption[] {
  const base = catalogueModelOptions(providerId);
  const known = new Set(base.map((option) => option.value));
  const extra: ModelOption[] = [];
  for (const model of dynamic) {
    const id = model?.id;
    if (typeof id !== "string" || known.has(id) || !isValidModelId(id)) continue;
    const category: ModelCategory = model.category === "realtime-voice" || isRealtimeVoiceModel(id) ? "realtime-voice" : "chat";
    // Real-time voice models discovered dynamically are not usable for tasks
    // and are not part of the verified catalogue, so they are not displayed.
    if (category !== "chat" || !providerAcceptsModel(providerId, id)) continue;
    known.add(id);
    extra.push({ value: id, label: `${id} (from provider)`, category: "chat", source: "provider" });
  }
  const firstLegacyOrRealtime = base.findIndex((option) => option.legacy || (option.category ?? "chat") === "realtime-voice");
  if (firstLegacyOrRealtime < 0) return [...base, ...extra];
  return [...base.slice(0, firstLegacyOrRealtime), ...extra, ...base.slice(firstLegacyOrRealtime)];
}

/** Models that can be chosen for text tasks (excludes the disabled real-time entries). */
export function chatModelOptions(options: ModelOption[]): ModelOption[] {
  return options.filter((option) => (option.category ?? "chat") === "chat");
}

export function realtimeModelOptions(options: ModelOption[]): ModelOption[] {
  return options.filter((option) => option.category === "realtime-voice");
}

/** Empty by default: callers that need the raw list use catalogueModelOptions. */
export function getModels(id: ProviderId): ModelOption[] {
  return catalogueModelOptions(id);
}

export function defaultBaseUrlFor(id: ProviderId): string | null {
  return PROVIDERS[id].defaultBaseUrl ?? null;
}

export function providerLabel(id: ProviderId): string {
  return PROVIDERS[id].name;
}
