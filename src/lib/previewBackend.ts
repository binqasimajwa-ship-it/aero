/**
 * Browser-only preview backend used when the renderer runs outside Tauri
 * (`npm run dev` in a normal browser). It exists purely so the interface can
 * be reviewed without a Windows WebView. The installed AERO app never reaches
 * this file at runtime: every call goes to the Rust backend and SQLite.
 */

import { PROVIDER_ORDER, getProvider, providerAcceptsModel } from "../config/providers";
import { createInitialState, nowIso } from "../state/onboardingReducer";
import type {
  AppEventName,
  ModelListRequest,
  ModelListResult,
  Preferences,
  ProviderConfig,
  TaskRecord,
} from "../types/app";
import type { ConnectionRequest, ConnectionResult, OnboardingState, ProviderId } from "../types/onboarding";

type Listener = (payload: unknown) => void;

const ONBOARDING_KEY = "aero.preview.state.v1";

function defaultConfigs(): Map<ProviderId, ProviderConfig> {
  const map = new Map<ProviderId, ProviderConfig>();
  for (const id of PROVIDER_ORDER) {
    const p = getProvider(id);
    map.set(id, {
      provider: id,
      model: p.models[0].value,
      baseUrl: p.defaultBaseUrl ?? null,
      verified: false,
      latencyMs: null,
      isActive: false,
      hasKey: false,
    });
  }
  return map;
}

class PreviewBackend {
  private configs = defaultConfigs();
  private keys = new Map<ProviderId, string>();
  private preferences: Preferences = { autoListen: true, hideAfterSubmit: false, launchAtStartup: false };
  private tasks: TaskRecord[] = [];
  private listeners = new Map<AppEventName, Set<Listener>>();
  private timers = new Map<string, number[]>();

  /* ---------------------------- events ---------------------------- */

  subscribe<T>(event: AppEventName, handler: (payload: T) => void): () => void {
    const set = this.listeners.get(event) ?? new Set<Listener>();
    const wrapped = handler as Listener;
    set.add(wrapped);
    this.listeners.set(event, set);
    return () => {
      set.delete(wrapped);
    };
  }

  emit(event: AppEventName, payload: unknown): void {
    this.listeners.get(event)?.forEach((listener) => {
      try {
        listener(payload);
      } catch (error) {
        console.error("[aero preview] listener error", error);
      }
    });
  }

  /* ---------------------------- onboarding ---------------------------- */

  onboardingCompleted(): boolean {
    try {
      const raw = window.localStorage.getItem(ONBOARDING_KEY);
      if (!raw) return false;
      const parsed = JSON.parse(raw) as Partial<OnboardingState>;
      return Boolean(parsed.completed);
    } catch {
      return false;
    }
  }

  onboardingPermissions(): OnboardingState["permissions"] {
    const fallback = createInitialState().permissions;
    try {
      const raw = window.localStorage.getItem(ONBOARDING_KEY);
      if (!raw) return fallback;
      const parsed = JSON.parse(raw) as Partial<OnboardingState>;
      return { ...fallback, ...(parsed.permissions ?? {}) };
    } catch {
      return fallback;
    }
  }

  /** Called by the bridge when browser-preview onboarding is launched. */
  onOnboardingLaunched(state: OnboardingState): void {
    const spec = getProvider(state.provider);
    for (const [id, config] of this.configs) {
      this.configs.set(id, { ...config, isActive: false });
    }
    const current = this.configs.get(state.provider)!;
    this.configs.set(state.provider, {
      ...current,
      model: state.model,
      baseUrl: state.baseUrl,
      verified: true,
      latencyMs: state.latencyMs ?? 24,
      isActive: true,
      hasKey: spec.needsKey ? true : false,
    });
    this.emit("task://cleared", undefined);
  }

  /* ---------------------------- credentials ---------------------------- */

  saveKey(provider: ProviderId, key: string): void {
    const trimmed = key.trim();
    if (!trimmed) throw new Error("Enter your API key first.");
    this.keys.set(provider, trimmed);
    const config = this.configs.get(provider);
    if (config) this.configs.set(provider, { ...config, hasKey: true });
  }

  savedProviders(): ProviderId[] {
    return PROVIDER_ORDER.filter((id) => this.keys.has(id));
  }

  async testConnection(request: ConnectionRequest): Promise<ConnectionResult> {
    await new Promise((resolve) => setTimeout(resolve, 420));
    const provider = getProvider(request.provider);
    const typed = (request.apiKey ?? "").trim();
    const key = typed || this.keys.get(request.provider) || "";
    if (provider.needsKey && !key) {
      return { ok: false, message: `Enter your API key for ${provider.name}.`, latencyMs: null };
    }
    if (/^(invalid|fail|wrong)/i.test(key)) {
      return {
        ok: false,
        message: `Your API key was rejected by ${provider.name}. Check the key and try again.`,
        latencyMs: null,
      };
    }
    if (provider.needsKey && typed) this.keys.set(request.provider, typed);
    return { ok: true, message: "Connected", latencyMs: 24 };
  }

  /** Browser preview: no network call, simply reports the verified built-in list. */
  listModels(request: ModelListRequest): ModelListResult {
    const spec = getProvider(request.provider);
    return {
      ok: true,
      models: spec.models.map((m) => ({
        id: m.value,
        category: m.category === "realtime-voice" ? "realtime-voice" : "chat",
      })),
      message: "Browser preview: showing the built-in verified model list.",
    };
  }

  /* ---------------------------- provider configs ---------------------------- */

  listProviderConfigs(): ProviderConfig[] {
    return PROVIDER_ORDER.map((id) => {
      const config = this.configs.get(id)!;
      return { ...config, hasKey: this.keys.has(id) || config.hasKey };
    });
  }

  getActiveProviderConfig(): ProviderConfig | null {
    for (const config of this.listProviderConfigs()) {
      if (config.isActive) return config;
    }
    return null;
  }

  saveProviderConfig(config: ProviderConfig): ProviderConfig {
    const spec = getProvider(config.provider);
    if (!providerAcceptsModel(config.provider, config.model)) {
      throw new Error(`The selected model is not available for ${spec.name}. Choose a chat model.`);
    }
    if (spec.needsBaseUrl && !config.baseUrl) throw new Error("Enter the provider Base URL.");
    const hasKey = this.keys.has(config.provider) || config.hasKey;
    if (config.verified && spec.needsKey && !hasKey) {
      throw new Error(`Test and save an API key for ${spec.name} before saving it as verified.`);
    }
    if (config.isActive && !config.verified) {
      throw new Error(`Verify the ${spec.name} connection before making it your active provider.`);
    }
    if (config.isActive) {
      for (const [id, existing] of this.configs) this.configs.set(id, { ...existing, isActive: false });
    }
    const saved: ProviderConfig = {
      ...config,
      baseUrl: spec.needsBaseUrl ? (config.baseUrl ?? "").replace(/\/+$/, "") : null,
      latencyMs: config.verified ? config.latencyMs : null,
      hasKey,
    };
    this.configs.set(config.provider, saved);
    return saved;
  }

  /* ---------------------------- preferences ---------------------------- */

  getPreferences(): Preferences {
    return { ...this.preferences };
  }

  updatePreferences(preferences: Preferences): Preferences {
    this.preferences = { ...preferences };
    this.emit("preferences://updated", this.preferences);
    return this.getPreferences();
  }

  /* ---------------------------- tasks ---------------------------- */

  private activeConfigForTask(): ProviderConfig {
    const active = this.getActiveProviderConfig();
    if (!active) throw new Error("AERO isn't connected to an AI provider yet. Finish onboarding or choose one in AI Providers.");
    if (!active.verified) throw new Error(`${getProvider(active.provider).name} is not verified. Test and save it in AI Providers.`);
    return active;
  }

  submitTask(prompt: string): TaskRecord {
    const text = prompt.trim();
    if (!text) throw new Error("Type or say a task first.");
    const config = this.activeConfigForTask();
    const spec = getProvider(config.provider);
    const now = nowIso();
    const task: TaskRecord = {
      id: `preview-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`,
      title: text.replace(/\s+/g, " ").slice(0, 64),
      prompt: text,
      status: "queued",
      stage: "Queued",
      summary: "Waiting to start…",
      result: "",
      error: null,
      provider: config.provider,
      model: config.model,
      createdAt: now,
      updatedAt: now,
      completedAt: null,
    };
    this.tasks.unshift(task);
    this.emit("task://updated", { ...task });

    const runningTimer = window.setTimeout(() => {
      this.patchTask(task.id, (t) => ({
        ...t,
        status: "running",
        stage: `Contacting ${spec.name}`,
        summary: `Contacting ${spec.name} · ${config.model}`,
        updatedAt: nowIso(),
      }));
    }, 200);
    const doneTimer = window.setTimeout(() => {
      const result = `Browser preview only. In the installed AERO desktop app this request is sent to ${spec.name} (${config.model}) from the Rust backend and the real answer is saved to SQLite.`;
      this.patchTask(task.id, (t) => ({
        ...t,
        status: "completed",
        stage: "Completed",
        summary: `Preview completed · desktop app uses ${spec.name}`,
        result,
        updatedAt: nowIso(),
        completedAt: nowIso(),
      }));
    }, 1800);
    this.timers.set(task.id, [runningTimer, doneTimer]);
    return task;
  }

  private patchTask(id: string, patch: (task: TaskRecord) => TaskRecord): void {
    const index = this.tasks.findIndex((task) => task.id === id);
    if (index < 0) return;
    const next = patch(this.tasks[index]);
    this.tasks[index] = next;
    this.emit("task://updated", { ...next });
  }

  listTasks(limit?: number): TaskRecord[] {
    const sorted = [...this.tasks].sort((a, b) => (a.createdAt < b.createdAt ? 1 : a.createdAt > b.createdAt ? -1 : 0));
    return (limit ? sorted.slice(0, limit) : sorted).map((task) => ({ ...task }));
  }

  getTask(id: string): TaskRecord | null {
    const found = this.tasks.find((task) => task.id === id);
    return found ? { ...found } : null;
  }

  private clearTimers(id: string): void {
    this.timers.get(id)?.forEach((timer) => window.clearTimeout(timer));
    this.timers.delete(id);
  }

  cancelTask(id: string): boolean {
    const task = this.tasks.find((item) => item.id === id);
    if (!task || (task.status !== "queued" && task.status !== "running")) return false;
    this.clearTimers(id);
    this.patchTask(id, (t) => ({
      ...t,
      status: "cancelled",
      stage: "Stopped",
      summary: "Task stopped before completion.",
      updatedAt: nowIso(),
      completedAt: nowIso(),
    }));
    return true;
  }

  deleteTask(id: string): boolean {
    this.clearTimers(id);
    const before = this.tasks.length;
    this.tasks = this.tasks.filter((task) => task.id !== id);
    if (this.tasks.length === before) return false;
    this.emit("task://deleted", id);
    return true;
  }

  clearTasks(): number {
    this.tasks.forEach((task) => this.clearTimers(task.id));
    const count = this.tasks.length;
    this.tasks = [];
    this.emit("task://cleared", undefined);
    return count;
  }

  /* ---------------------------- windows / voice ---------------------------- */

  showLauncher(): void {
    this.emit("launcher://open", undefined);
  }

  hideLauncher(): void {
    this.emit("launcher://hide", undefined);
  }

  startVoice(): void {
    throw new Error("Voice input uses Windows speech recognition and is available in the installed AERO desktop app. Type your command here.");
  }

  stopVoice(): void {
    this.emit("voice://state", { state: "stopped" });
  }

  resetSetup(): void {
    this.keys.clear();
    this.configs = defaultConfigs();
    this.tasks.forEach((task) => this.clearTimers(task.id));
    this.tasks = [];
    try {
      window.localStorage.removeItem(ONBOARDING_KEY);
    } catch {
      /* ignore */
    }
  }
}

export const previewBackend = new PreviewBackend();
