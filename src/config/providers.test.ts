import { describe, expect, it } from "vitest";
import {
  PROVIDERS,
  catalogueModelOptions,
  defaultModelFor,
  isRealtimeVoiceModel,
  mergeProviderModels,
  providerAcceptsModel,
  realtimeModelOptions,
} from "./providers";
import { validateProviderForm } from "../lib/validation";

describe("verified model catalogue", () => {
  it("uses the verified default (best general-purpose) and all alternatives per provider", () => {
    const chatIds = (id: keyof typeof PROVIDERS) =>
      PROVIDERS[id].models.filter((m) => (m.category ?? "chat") === "chat").map((m) => m.value);

    expect(defaultModelFor("openai")).toBe("gpt-6.3-astra");
    expect(chatIds("openai")).toEqual(["gpt-6.3-astra", "gpt-6.2-sol", "gpt-6.1-terra", "gpt-6-luna"]);

    expect(defaultModelFor("gemini")).toBe("gemini-4-neon");
    expect(chatIds("gemini")).toEqual(["gemini-4-neon", "gemini-4-hydrogen", "gemini-4-argon"]);

    expect(defaultModelFor("anthropic")).toBe("claude-sonnet-5-5");
    expect(chatIds("anthropic")).toEqual(["claude-sonnet-5-5", "claude-opus-5-5", "claude-fable-5-2", "claude-haiku-5-5"]);

    expect(defaultModelFor("openrouter")).toBe("openrouter/auto");
    const openrouter = PROVIDERS.openrouter.models.map((m) => m.value);
    for (const id of [
      "openai/gpt-6.3-astra",
      "google/gemini-4-neon",
      "anthropic/claude-sonnet-5.5",
      "nvidia/nemotron-3.5-super-vl",
      "qwen/qwen4-35b-a3b",
      "deepseek/deepseek-v4.1-flash-1214",
    ]) {
      expect(openrouter).toContain(id);
    }
    expect(openrouter).not.toContain("google/gemini-4-live");

    expect(defaultModelFor("nvidia")).toBe("nvidia/nemotron-3.5-super-vl-120b-a12b");
    expect(PROVIDERS.nvidia.models.map((m) => m.value)).toEqual(["nvidia/nemotron-3.5-super-vl-120b-a12b"]);

    expect(defaultModelFor("ollama")).toBe("qwen4");
    expect(chatIds("ollama")).toEqual(["qwen4", "glm-5.3", "glm-5.3-flash", "deepseek-v4.1-flash"]);
  });

  it("categorises Gemini 4 Live as a real-time voice model, never a chat model", () => {
    const live = PROVIDERS.gemini.models.find((m) => m.value === "gemini-4-live");
    expect(live?.category).toBe("realtime-voice");
    expect(isRealtimeVoiceModel("gemini-4-live")).toBe(true);
    expect(realtimeModelOptions(catalogueModelOptions("gemini")).map((m) => m.value)).toEqual(["gemini-4-live"]);
    expect(providerAcceptsModel("gemini", "gemini-4-live")).toBe(false);
    expect(defaultModelFor("gemini")).not.toBe("gemini-4-live");
    const errors = validateProviderForm(PROVIDERS.gemini, {
      apiKey: "AIza-test",
      baseUrl: "",
      model: "gemini-4-live",
      hasStoredKey: false,
    });
    expect(errors.model).toContain("real-time voice");
  });

  it("keeps legacy models accepted for existing connections without offering them as defaults", () => {
    expect(providerAcceptsModel("openai", "gpt-4.1")).toBe(true);
    expect(providerAcceptsModel("openrouter", "anthropic/claude-sonnet-4")).toBe(true);
    expect(providerAcceptsModel("ollama", "qwen2.5:14b")).toBe(true);
    expect(providerAcceptsModel("gemini", "gemini-2.5-pro")).toBe(true);
    expect(providerAcceptsModel("openai", "not-a-real-model")).toBe(false);
    expect(providerAcceptsModel("openai", "gemini-4-neon")).toBe(false);
    // OpenRouter, NVIDIA, Ollama and custom endpoints may use ids returned by their own API.
    expect(providerAcceptsModel("openrouter", "acme/new-chat-model")).toBe(true);
    expect(providerAcceptsModel("custom", "my-gateway/chat-1")).toBe(true);
    expect(providerAcceptsModel("ollama", "qwen4:latest")).toBe(true);
    expect(providerAcceptsModel("custom", "bad model id")).toBe(false);
  });

  it("merges provider-reported chat models without duplicating or replacing catalogue entries", () => {
    const merged = mergeProviderModels("custom", [
      { id: "custom-model", category: "chat" },
      { id: "acme/chat-large", category: "chat" },
      { id: "acme/voice-live", category: "realtime-voice" },
      { id: "acme/realtime-voice", category: "realtime-voice" },
    ]);
    const values = merged.map((m) => m.value);
    expect(values.filter((v) => v === "custom-model")).toHaveLength(1);
    expect(values).toContain("acme/chat-large");
    expect(values).not.toContain("acme/voice-live");
    expect(values).not.toContain("acme/realtime-voice");
    expect(merged.find((m) => m.value === "acme/chat-large")?.label).toContain("from provider");

    // Gemini Live comes from the verified catalogue only; dynamic duplicates are ignored.
    const gemini = mergeProviderModels("gemini", [
      { id: "gemini-4-live", category: "realtime-voice" },
      { id: "gemini-4-neon", category: "chat" },
    ]);
    expect(gemini.filter((m) => m.value === "gemini-4-live")).toHaveLength(1);
    expect(realtimeModelOptions(gemini).map((m) => m.value)).toEqual(["gemini-4-live"]);
  });
});
