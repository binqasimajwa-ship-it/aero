import { isRealtimeVoiceModel, providerAcceptsModel } from "../config/providers";
import type { ProviderDef } from "../types/domain";

export interface ProviderFormValues {
  /** Newly typed key. Empty when the saved Credential Manager key should be used. */
  apiKey: string;
  baseUrl: string;
  model: string;
  /** True when this provider already has a key saved in Windows Credential Manager. */
  hasStoredKey: boolean;
}

export interface ProviderFieldErrors {
  apiKey?: string;
  baseUrl?: string;
  model?: string;
}

/**
 * Checks whether a string is a usable absolute http(s) URL.
 * Local addresses (Ollama) are allowed; embedded credentials are not.
 */
export function isHttpUrl(value: string): boolean {
  if (/\s/.test(value)) return false;
  let url: URL;
  try {
    url = new URL(value);
  } catch {
    return false;
  }
  if (url.protocol !== "http:" && url.protocol !== "https:") return false;
  if (!url.hostname) return false;
  if (url.username || url.password) return false;
  return true;
}

export function normalizeBaseUrl(value: string): string {
  return value.trim().replace(/\/+$/, "");
}

export function validateProviderForm(provider: ProviderDef, values: ProviderFormValues): ProviderFieldErrors {
  const errors: ProviderFieldErrors = {};
  const key = values.apiKey.trim();

  if (provider.needsKey) {
    if (key.length === 0 && !values.hasStoredKey) {
      errors.apiKey = "Enter your API key.";
    } else if (key.length > 0 && /\s/.test(key)) {
      errors.apiKey = "API keys cannot contain spaces.";
    }
  }

  if (provider.needsBaseUrl) {
    const base = values.baseUrl.trim();
    if (base.length === 0) {
      errors.baseUrl = "Enter the provider Base URL.";
    } else if (!isHttpUrl(base)) {
      errors.baseUrl = "Enter a valid http(s) URL, for example https://api.example.com/v1.";
    }
  }

  if (isRealtimeVoiceModel(values.model)) {
    errors.model = "This is a real-time voice model. Choose a chat model for text tasks.";
  } else if (!providerAcceptsModel(provider.id, values.model)) {
    errors.model = "Choose a model.";
  }

  return errors;
}

export function hasErrors(errors: ProviderFieldErrors): boolean {
  return Object.values(errors).some(Boolean);
}

/** The key to send for testing, or null to fall back to the saved one. */
export function keyForRequest(apiKey: string): string | null {
  const trimmed = apiKey.trim();
  return trimmed.length > 0 ? trimmed : null;
}
