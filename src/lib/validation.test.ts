import { describe, expect, it } from "vitest";
import { PROVIDERS, PROVIDER_ORDER, defaultModelFor } from "../config/providers";
import { isHttpUrl, normalizeBaseUrl, validateProviderForm } from "../lib/validation";

describe("provider catalogue", () => {
  it("contains all seven Stitch providers with at least one model", () => {
    expect(PROVIDER_ORDER).toEqual(["openai", "gemini", "anthropic", "openrouter", "nvidia", "ollama", "custom"]);
    for (const id of PROVIDER_ORDER) {
      expect(PROVIDERS[id].models.length).toBeGreaterThan(0);
      expect(PROVIDERS[id].models[0].value).toBe(defaultModelFor(id));
    }
  });

  it("only Ollama skips the API key and always supplies Base URLs where needed", () => {
    for (const id of PROVIDER_ORDER) {
      const p = PROVIDERS[id];
      expect(p.needsBaseUrl ? typeof p.defaultBaseUrl === "string" : p.defaultBaseUrl === undefined).toBe(true);
      if (!p.needsKey) expect(id).toBe("ollama");
    }
  });
});

describe("isHttpUrl", () => {
  it.each([
    ["https://api.openai.com/v1", true],
    ["http://localhost:11434/v1", true],
    ["https://api.example.com/v1/", true],
    ["", false],
    ["api.example.com/v1", false],
    ["ftp://example.com/v1", false],
    ["javascript:alert(1)", false],
    ["file:///C:/secret.txt", false],
    ["https://user:pass@example.com/v1", false],
    ["https://exa mple.com/v1", false],
  ])("%s -> %s", (input, expected) => {
    expect(isHttpUrl(input)).toBe(expected);
  });
});

describe("validateProviderForm", () => {
  const openai = PROVIDERS.openai;
  const ollama = PROVIDERS.ollama;
  const custom = PROVIDERS.custom;

  it("requires a key for OpenAI when nothing is stored", () => {
    const errors = validateProviderForm(openai, { apiKey: "", baseUrl: "", model: "gpt-4.1", hasStoredKey: false });
    expect(errors.apiKey).toBe("Enter your API key.");
    expect(errors.baseUrl).toBeUndefined();
  });

  it("accepts an empty key field when a key is already stored", () => {
    expect(validateProviderForm(openai, { apiKey: "", baseUrl: "", model: "gpt-4.1", hasStoredKey: true })).toEqual({});
  });

  it("rejects keys containing spaces", () => {
    const errors = validateProviderForm(openai, { apiKey: "sk bad key", baseUrl: "", model: "gpt-4.1", hasStoredKey: false });
    expect(errors.apiKey).toBe("API keys cannot contain spaces.");
  });

  it("trims a valid key without complaint", () => {
    expect(validateProviderForm(openai, { apiKey: "  sk-test-123  ", baseUrl: "", model: "gpt-4o", hasStoredKey: false })).toEqual({});
  });

  it("does not require a key for Ollama but requires a valid Base URL", () => {
    const missing = validateProviderForm(ollama, { apiKey: "", baseUrl: "", model: "qwen2.5:14b", hasStoredKey: false });
    expect(missing.apiKey).toBeUndefined();
    expect(missing.baseUrl).toBe("Enter the provider Base URL.");
    const invalid = validateProviderForm(ollama, { apiKey: "", baseUrl: "localhost:11434", model: "qwen2.5:14b", hasStoredKey: false });
    expect(invalid.baseUrl).toContain("valid http(s) URL");
    expect(validateProviderForm(ollama, { apiKey: "", baseUrl: "http://localhost:11434/v1", model: "qwen2.5:14b", hasStoredKey: false })).toEqual({});
  });

  it("validates the Base URL for providers that show the field", () => {
    const errors = validateProviderForm(custom, { apiKey: "token", baseUrl: "not-a-url", model: "custom-model", hasStoredKey: false });
    expect(errors.baseUrl).toContain("valid http(s) URL");
    const ok = validateProviderForm(custom, { apiKey: "token", baseUrl: "https://gateway.example.com/v1", model: "custom-model", hasStoredKey: false });
    expect(ok).toEqual({});
  });

  it("rejects a model that is not offered by the selected provider", () => {
    const errors = validateProviderForm(openai, { apiKey: "sk-test", baseUrl: "", model: "gemini-2.5-pro", hasStoredKey: false });
    expect(errors.model).toBe("Choose a model.");
  });
});

describe("normalizeBaseUrl", () => {
  it("trims whitespace and trailing slashes", () => {
    expect(normalizeBaseUrl(" https://api.example.com/v1/// ")).toBe("https://api.example.com/v1");
  });
});
