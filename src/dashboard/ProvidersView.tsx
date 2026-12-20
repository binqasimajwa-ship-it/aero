import { useEffect, useMemo, useRef, useState } from "react";
import { PROVIDER_ORDER, defaultModelFor, defaultSubscriptionModel, getProvider, isRealtimeVoiceModel, mergeProviderModels, providerAcceptsModel, providerSupportsSubscription } from "../config/providers";
import { Badge } from "../components/Badge";
import { Button } from "../components/Button";
import { ConnectionStatusBadge } from "../components/ConnectionStatusBadge";
import { MaterialIcon } from "../components/MaterialIcon";
import { ModelSelect } from "../components/ModelSelect";
import { ProviderCard } from "../components/ProviderCard";
import {
  RUNTIME,
  errorMessage,
  getSubscriptionStatus,
  listProviderConfigs,
  listProviderModels,
  saveApiKey,
  saveProviderConfig,
  signInSubscription,
  signOutSubscription,
  testProviderConnection,
} from "../lib/bridge";
import {
  hasErrors,
  isHttpUrl,
  keyForRequest,
  normalizeBaseUrl,
  validateProviderForm,
  type ProviderFieldErrors,
} from "../lib/validation";
import type { ModelInfo, ProviderConfig, SubscriptionStatus } from "../types/app";
import type { ConnectionStatus, ProviderId } from "../types/onboarding";

interface ProvidersViewProps {
  /** Refreshes the dashboard overview after a provider is saved as active. */
  onChanged: () => Promise<void> | void;
}

/**
 * Dashboard → AI Providers. Reuses the onboarding provider cards and config
 * panel, backed by SQLite provider_configs and Credential Manager keys.
 */
export function ProvidersView({ onChanged }: ProvidersViewProps) {
  const [configs, setConfigs] = useState<ProviderConfig[]>([]);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);

  const [selectedId, setSelectedId] = useState<ProviderId>("openai");
  const [draftModel, setDraftModel] = useState(defaultModelFor("openai"));
  const [draftBaseUrl, setDraftBaseUrl] = useState("");
  // Models reported live by the provider; merged over the verified catalogue.
  const [dynamicModels, setDynamicModels] = useState<ModelInfo[]>([]);
  const [modelNote, setModelNote] = useState<string | null>(null);
  const [modelNoteIsError, setModelNoteIsError] = useState(false);
  const [refreshingModels, setRefreshingModels] = useState(false);
  const modelFetchRef = useRef(0);
  const [apiKey, setApiKey] = useState("");
  const [showKey, setShowKey] = useState(false);
  const [errors, setErrors] = useState<ProviderFieldErrors>({});
  const [status, setStatus] = useState<ConnectionStatus>({ kind: "idle" });
  const [verified, setVerified] = useState(false);
  const [latencyMs, setLatencyMs] = useState<number | null>(null);
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [saveSuccess, setSaveSuccess] = useState<string | null>(null);
  const [subscription, setSubscription] = useState<SubscriptionStatus | null>(null);
  const [subscriptionBusy, setSubscriptionBusy] = useState(false);
  const [subscriptionError, setSubscriptionError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    setSubscription(null);
    setSubscriptionError(null);
    if (!providerSupportsSubscription(selectedId)) return;
    void getSubscriptionStatus(selectedId)
      .then((next) => {
        if (!cancelled) setSubscription(next);
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, [selectedId]);

  const subscriptionActive = Boolean(subscription?.signedIn);

  const attemptRef = useRef(0);
  useEffect(() => () => {
    attemptRef.current += 1;
  }, []);

  function applyConfig(config: ProviderConfig) {
    const spec = getProvider(config.provider);
    attemptRef.current += 1;
    modelFetchRef.current += 1;
    setSelectedId(config.provider);
    setDraftModel(
      !isRealtimeVoiceModel(config.model) && providerAcceptsModel(config.provider, config.model)
        ? config.model
        : defaultModelFor(config.provider),
    );
    setDraftBaseUrl(config.baseUrl ?? spec.defaultBaseUrl ?? "");
    setApiKey("");
    setShowKey(false);
    setErrors({});
    setVerified(config.verified);
    setLatencyMs(config.latencyMs);
    setStatus(config.verified ? { kind: "success", latencyMs: config.latencyMs } : { kind: "idle" });
    setSaveError(null);
    setSaveSuccess(null);
    setDynamicModels([]);
    setModelNote(null);
    setModelNoteIsError(false);
    setRefreshingModels(false);

    // Refresh the live model list for saved connections with a usable key.
    const base = spec.needsBaseUrl ? normalizeBaseUrl(config.baseUrl ?? spec.defaultBaseUrl ?? "") : null;
    const canList = config.verified || config.hasKey;
    if (canList && (base === null || isHttpUrl(base))) {
      void refreshModels(config.provider, null, base);
    }
  }

  async function refreshModels(providerId: ProviderId, keyOverride: string | null, baseOverride: string | null) {
    const request = ++modelFetchRef.current;
    setRefreshingModels(true);
    setModelNote(null);
    setModelNoteIsError(false);
    const result = await listProviderModels({ provider: providerId, apiKey: keyOverride, baseUrl: baseOverride });
    if (request !== modelFetchRef.current) return;
    setRefreshingModels(false);
    if (result.ok) {
      setDynamicModels(result.models);
      setModelNote(result.message);
      setModelNoteIsError(false);
    } else {
      setModelNote(result.message);
      setModelNoteIsError(true);
    }
  }

  async function loadConfigs(preferred?: ProviderId) {
    setLoading(true);
    setLoadError(null);
    try {
      const list = await listProviderConfigs();
      setConfigs(list);
      const target =
        (preferred ? list.find((c) => c.provider === preferred) : undefined) ??
        list.find((c) => c.isActive) ??
        list.find((c) => c.verified) ??
        list.find((c) => c.provider === "openai") ??
        list[0];
      if (target) applyConfig(target);
    } catch (error) {
      setLoadError(errorMessage(error));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    void loadConfigs();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const provider = getProvider(selectedId);
  const selectedConfig = configs.find((c) => c.provider === selectedId) ?? null;
  const hasStoredKey = Boolean(selectedConfig?.hasKey);
  const modelOptions = useMemo(() => mergeProviderModels(selectedId, dynamicModels), [selectedId, dynamicModels]);
  // Only chat models can be saved as the active model; real-time voice entries are disabled.
  const selectedModel = modelOptions.some((m) => m.value === draftModel && (m.category ?? "chat") === "chat")
    ? draftModel
    : defaultModelFor(selectedId);
  const isTesting = status.kind === "testing";

  function invalidate() {
    attemptRef.current += 1;
    setVerified(false);
    setLatencyMs(null);
    setStatus({ kind: "idle" });
    setSaveError(null);
    setSaveSuccess(null);
  }

  function handleSelect(id: ProviderId) {
    if (id === selectedId) return;
    const config = configs.find((c) => c.provider === id);
    if (config) {
      applyConfig(config);
    } else {
      const spec = getProvider(id);
      applyConfig({
        provider: id,
        model: defaultModelFor(id),
        baseUrl: spec.defaultBaseUrl ?? null,
        verified: false,
        latencyMs: null,
        isActive: false,
        hasKey: false,
      });
    }
  }

  function handleRefreshModels() {
    if (refreshingModels) return;
    if (provider.needsKey && !keyForRequest(apiKey) && !hasStoredKey && !subscriptionActive) {
      setModelNote(`Enter your API key for ${provider.name} first, then refresh its models.`);
      setModelNoteIsError(true);
      return;
    }
    if (provider.needsBaseUrl && !isHttpUrl(normalizeBaseUrl(draftBaseUrl))) {
      setModelNote("Enter a valid Base URL first, then refresh its models.");
      setModelNoteIsError(true);
      return;
    }
    void refreshModels(selectedId, keyForRequest(apiKey), provider.needsBaseUrl ? normalizeBaseUrl(draftBaseUrl) : null);
  }

  function handleKeyChange(value: string) {
    invalidate();
    setApiKey(value);
    setShowKey(false);
    setErrors((prev) => ({ ...prev, apiKey: undefined }));
  }

  function handleModelChange(value: string) {
    invalidate();
    setDraftModel(value);
    setErrors((prev) => ({ ...prev, model: undefined }));
  }

  function handleBaseUrlChange(value: string) {
    invalidate();
    setDraftBaseUrl(value);
    setErrors((prev) => ({ ...prev, baseUrl: undefined }));
  }

  async function handleSubscriptionSignIn() {
    if (subscriptionBusy) return;
    setSubscriptionBusy(true);
    setSubscriptionError(null);
    setSaveError(null);
    setSaveSuccess(null);
    try {
      const next = await signInSubscription(selectedId);
      setSubscription(next);
      if (next.signedIn) {
        // Pick a model the subscription actually offers, then verify it live.
        const subscriptionDefault = defaultSubscriptionModel(selectedId);
        const nextModel = providerAcceptsModel(selectedId, draftModel) && !provider.needsBaseUrl && draftModel !== "gpt-6.3-astra"
          ? draftModel
          : subscriptionDefault;
        setDraftModel(nextModel);
        setConfigs((prev) => prev.map((c) => (c.provider === selectedId ? { ...c, hasKey: true } : c)));
        setStatus({ kind: "testing" });
        const result = await testProviderConnection({ provider: selectedId, apiKey: null, model: nextModel, baseUrl: null });
        if (result.ok) {
          setVerified(true);
          setLatencyMs(result.latencyMs ?? null);
          setStatus({ kind: "success", latencyMs: result.latencyMs });
          setModelNote("Signed in. Your subscription is ready to run tasks.");
          setModelNoteIsError(false);
          void refreshModels(selectedId, null, null);
        } else {
          setVerified(false);
          setLatencyMs(null);
          setStatus({ kind: "error", label: "Connection failed", detail: result.message });
        }
      }
    } catch (error) {
      setSubscriptionError(errorMessage(error));
    } finally {
      setSubscriptionBusy(false);
    }
  }

  async function handleSubscriptionSignOut() {
    if (subscriptionBusy) return;
    setSubscriptionBusy(true);
    setSubscriptionError(null);
    try {
      await signOutSubscription(selectedId);
      setSubscription((prev) => (prev ? { ...prev, signedIn: false, account: null, plan: null, expiresAt: null } : prev));
      setVerified(false);
      setLatencyMs(null);
      setStatus({ kind: "idle" });
      setSaveSuccess(null);
      const fresh = await listProviderConfigs();
      setConfigs(fresh);
    } catch (error) {
      setSubscriptionError(errorMessage(error));
    } finally {
      setSubscriptionBusy(false);
    }
  }

  async function handleTest() {
    if (isTesting) return;
    const validation = validateProviderForm(provider, {
      apiKey,
      baseUrl: draftBaseUrl,
      model: selectedModel,
      hasStoredKey: hasStoredKey || subscriptionActive,
    });
    setErrors(validation);
    if (hasErrors(validation)) {
      setVerified(false);
      setLatencyMs(null);
      setStatus({
        kind: "error",
        label: "Check credentials",
        detail: "Fix the highlighted fields, then test the connection again.",
      });
      return;
    }

    const attempt = ++attemptRef.current;
    setStatus({ kind: "testing" });
    setSaveError(null);
    setSaveSuccess(null);
    const typedKey = subscriptionActive ? null : keyForRequest(apiKey);

    const result = await testProviderConnection({
      provider: selectedId,
      apiKey: typedKey,
      model: selectedModel,
      baseUrl: provider.needsBaseUrl ? normalizeBaseUrl(draftBaseUrl) : null,
    });
    if (attempt !== attemptRef.current) return;

    if (!result.ok) {
      setVerified(false);
      setLatencyMs(null);
      setStatus({ kind: "error", label: "Connection failed", detail: result.message });
      return;
    }

    if (provider.needsKey && typedKey) {
      try {
        await saveApiKey(selectedId, typedKey);
      } catch (error) {
        if (attempt !== attemptRef.current) return;
        setVerified(false);
        setLatencyMs(null);
        setStatus({ kind: "error", label: "Could not save key", detail: errorMessage(error) });
        return;
      }
      if (attempt !== attemptRef.current) return;
      setConfigs((prev) => prev.map((c) => (c.provider === selectedId ? { ...c, hasKey: true } : c)));
      setApiKey("");
      setShowKey(false);
    }

    setVerified(true);
    setLatencyMs(result.latencyMs);
    setStatus({ kind: "success", latencyMs: result.latencyMs });
    // Show what the provider currently offers for chat after a successful check.
    void refreshModels(
      selectedId,
      provider.needsKey ? typedKey : null,
      provider.needsBaseUrl ? normalizeBaseUrl(draftBaseUrl) : null,
    );
  }

  async function handleSave() {
    if (!verified || saving) return;
    setSaving(true);
    setSaveError(null);
    setSaveSuccess(null);
    try {
      const saved = await saveProviderConfig({
        provider: selectedId,
        model: selectedModel,
        baseUrl: provider.needsBaseUrl ? normalizeBaseUrl(draftBaseUrl) : null,
        verified: true,
        latencyMs,
        isActive: true,
        hasKey: hasStoredKey || subscriptionActive || provider.needsKey === false,
      });
      const fresh = await listProviderConfigs();
      setConfigs(fresh);
      const stored = fresh.find((c) => c.provider === saved.provider) ?? saved;
      setVerified(stored.verified);
      setLatencyMs(stored.latencyMs);
      setStatus({ kind: "success", latencyMs: stored.latencyMs });
      setSaveSuccess(`${provider.name} is saved and now AERO's active provider.`);
      await onChanged();
    } catch (error) {
      setSaveError(errorMessage(error));
    } finally {
      setSaving(false);
    }
  }

  return (
    <>
      <header className="flex flex-wrap items-end justify-between gap-md">
        <div className="flex flex-col gap-xs">
          <h1
            className="font-display text-display-lg-mobile md:text-display-lg text-on-surface text-balance"
            data-design-text-token="display-lg"
          >
            AI Providers.
          </h1>
          <p className="font-body text-body-md text-on-surface-variant text-pretty" data-design-text-token="body-md">
            Choose and verify the provider that powers AERO tasks. Keys are stored in Windows Credential Manager and
            configurations in local SQLite.
          </p>
        </div>
      </header>

      {loading && configs.length === 0 ? (
        <div className="bg-surface-container-lowest border border-outline-variant rounded-md p-2xl flex flex-col items-center text-center gap-sm">
          <MaterialIcon name="sync" className="text-[22px] text-primary aero-spin" />
          <p className="font-body text-body-sm text-on-surface-variant">Loading provider settings…</p>
        </div>
      ) : loadError ? (
        <div role="alert" className="bg-error-container border border-error/20 text-on-error-container rounded-md p-xl flex flex-col items-start gap-md">
          <div className="flex items-start gap-md">
            <MaterialIcon name="error" className="text-[20px] shrink-0" />
            <div className="flex flex-col gap-xs">
              <h2 className="font-body text-title-md">Provider settings could not be loaded</h2>
              <p className="font-body text-body-sm text-pretty">{loadError}</p>
            </div>
          </div>
          <Button variant="outline" iconLeft="refresh" onClick={() => void loadConfigs()}>
            Try again
          </Button>
        </div>
      ) : (
        <section aria-label="AI Providers" className="flex flex-col gap-lg">
          <div id="dashboard-provider-grid" className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-md items-stretch">
            {PROVIDER_ORDER.map((id) => (
              <ProviderCard
                key={id}
                provider={getProvider(id)}
                selected={selectedId === id}
                onSelect={handleSelect}
              />
            ))}
          </div>

          <section
            id="dashboard-config-panel"
            aria-label="Provider Configuration"
            className="bg-surface border border-outline-variant rounded-md p-xl flex flex-col gap-lg"
          >
            <div className="flex flex-wrap items-center justify-between gap-md border-b border-outline-variant pb-md">
              <div className="flex flex-wrap items-center gap-sm">
                <span className="font-body text-title-md text-on-surface" id="dashboard-config-provider-name" data-design-text-token="title-md">
                  {provider.configTitle}
                </span>
                {selectedConfig?.isActive ? (
                  <Badge variant="success" icon="check_circle" iconFilled>
                    Active
                  </Badge>
                ) : null}
              </div>
              <ConnectionStatusBadge status={status} />
            </div>

            <div className="grid grid-cols-1 md:grid-cols-2 gap-lg items-start">
              {/* Subscription sign-in (Claude Pro/Max, ChatGPT/Codex) */}
              {providerSupportsSubscription(selectedId) ? (
                <div
                  id="dashboard-subscription-group"
                  className="md:col-span-2 flex flex-wrap items-center justify-between gap-md rounded-md border border-outline-variant bg-surface-container-lowest px-lg py-md"
                >
                  <div className="flex flex-col gap-xs min-w-0">
                    <span className="font-body text-label-lg text-on-surface">
                      {selectedId === "openai" ? "Use your ChatGPT (Codex) subscription" : "Use your Claude subscription"}
                    </span>
                    {subscriptionActive ? (
                      <span className="font-body text-body-sm text-on-surface-variant text-pretty">
                        Signed in{subscription?.account ? ` as ${subscription.account}` : ""}
                        {subscription?.plan ? ` (${subscription.plan})` : ""}. AERO uses this subscription for every task. Sign out to
                        use an API key instead.
                      </span>
                    ) : (
                      <span className="font-body text-body-sm text-on-surface-variant text-pretty">
                        {selectedId === "openai"
                          ? "Sign in with your ChatGPT Plus, Pro or Business plan instead of paying for API credits."
                          : "Sign in with your Claude Pro or Max plan instead of paying for API credits."}
                      </span>
                    )}
                    {subscriptionError ? (
                      <span role="alert" className="font-body text-body-sm text-error text-pretty">
                        {subscriptionError}
                      </span>
                    ) : null}
                  </div>
                  {subscriptionActive ? (
                    <Button
                      id="dashboard-subscription-signout-btn"
                      variant="outline"
                      iconLeft="logout"
                      loading={subscriptionBusy}
                      onClick={handleSubscriptionSignOut}
                    >
                      Sign out
                    </Button>
                  ) : (
                    <Button
                      id="dashboard-subscription-signin-btn"
                      variant="secondary"
                      iconLeft="login"
                      loading={subscriptionBusy}
                      onClick={handleSubscriptionSignIn}
                    >
                      {subscriptionBusy ? "Waiting for browser…" : selectedId === "openai" ? "Sign in with ChatGPT" : "Sign in with Claude"}
                    </Button>
                  )}
                </div>
              ) : null}

              {/* API Key */}
              <div id="dashboard-api-key-group" hidden={!provider.needsKey || subscriptionActive} className="flex flex-col gap-xs">
                <label htmlFor="dashboard-api-key-input" className="font-body text-label-lg text-on-surface" data-design-text-token="label-lg">
                  API Key
                </label>
                <div className="relative flex items-center">
                  <input
                    id="dashboard-api-key-input"
                    type={showKey ? "text" : "password"}
                    value={apiKey}
                    onChange={(event) => handleKeyChange(event.target.value)}
                    placeholder={hasStoredKey ? "•••••••••••• saved securely" : provider.placeholderKey}
                    autoComplete="off"
                    autoCapitalize="off"
                    spellCheck={false}
                    aria-invalid={Boolean(errors.apiKey)}
                    aria-describedby={errors.apiKey ? "dashboard-api-key-error" : "dashboard-api-key-hint"}
                    className={`w-full pl-md pr-2xl py-sm rounded bg-surface-container-lowest border ${
                      errors.apiKey ? "border-error focus:border-error" : "border-outline-strong focus:border-primary"
                    } text-on-surface placeholder:text-on-surface-variant font-mono text-body-sm focus:outline-none focus:ring-2 focus:ring-cloud-tint`}
                  />
                  <button
                    type="button"
                    aria-label={showKey ? "Hide API key" : "Show API key"}
                    aria-pressed={showKey}
                    onClick={() => setShowKey((value) => !value)}
                    className="absolute right-sm inline-flex items-center justify-center w-8 h-8 rounded text-on-surface-variant hover:text-on-surface focus-visible:outline focus-visible:outline-2 focus-visible:outline-primary cursor-pointer"
                  >
                    <MaterialIcon name={showKey ? "visibility_off" : "visibility"} className="text-[18px]" />
                  </button>
                </div>
                {errors.apiKey ? (
                  <span id="dashboard-api-key-error" role="alert" className="font-body text-body-sm text-error">
                    {errors.apiKey}
                  </span>
                ) : null}
                <span id="dashboard-api-key-hint" className="font-body text-body-sm text-on-surface-variant" data-design-text-token="body-sm">
                  {RUNTIME === "desktop"
                    ? "Stored locally in Windows Credential Manager."
                    : "Browser preview: the key is kept in memory only and not verified."}
                </span>
              </div>

              {/* Model */}
              <div className="flex flex-col gap-xs">
                <div className="flex items-center justify-between gap-sm">
                  <label htmlFor="dashboard-model-select" className="font-body text-label-lg text-on-surface" data-design-text-token="label-lg">
                    Default Model
                  </label>
                  <button
                    id="dashboard-refresh-models-btn"
                    type="button"
                    data-testid="dashboard-refresh-models-button"
                    onClick={handleRefreshModels}
                    disabled={refreshingModels || isTesting}
                    className="inline-flex items-center gap-xs font-body text-label-sm text-primary hover:underline focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary disabled:opacity-50 disabled:cursor-not-allowed cursor-pointer"
                  >
                    <MaterialIcon name="sync" className={`text-[14px]${refreshingModels ? " aero-spin" : ""}`} />
                    {refreshingModels ? "Checking models..." : "Refresh models"}
                  </button>
                </div>
                <ModelSelect
                  id="dashboard-model-select"
                  value={selectedModel}
                  options={modelOptions}
                  onChange={handleModelChange}
                  invalid={Boolean(errors.model)}
                  describedBy={errors.model ? "dashboard-model-error" : "dashboard-model-hint"}
                  className={`w-full px-md py-sm rounded bg-surface-container-lowest border ${
                    errors.model ? "border-error focus:border-error" : "border-outline-strong focus:border-primary"
                  } text-on-surface font-body text-body-md focus:outline-none focus:ring-2 focus:ring-cloud-tint`}
                />
                {errors.model ? (
                  <span id="dashboard-model-error" role="alert" className="font-body text-body-sm text-error">
                    {errors.model}
                  </span>
                ) : null}
                <span id="dashboard-model-hint" className="font-body text-body-sm text-on-surface-variant" data-design-text-token="body-sm">
                  Used for screen understanding and multi-step actions.
                </span>
                {provider.modelsNote ? (
                  <span id="dashboard-model-category-note" data-testid="dashboard-model-category-note" className="font-body text-body-sm text-on-surface-variant text-pretty">
                    {provider.modelsNote}
                  </span>
                ) : null}
                {modelNote ? (
                  <span
                    id="dashboard-model-refresh-note"
                    data-testid="dashboard-model-refresh-note"
                    role={modelNoteIsError ? "alert" : "status"}
                    className={`font-body text-body-sm text-pretty ${modelNoteIsError ? "text-error" : "text-on-surface-variant"}`}
                  >
                    {modelNote}
                  </span>
                ) : null}
              </div>

              {/* Base URL */}
              <div id="dashboard-base-url-group" hidden={!provider.needsBaseUrl} className="md:col-span-2 flex flex-col gap-xs">
                <label htmlFor="dashboard-base-url-input" className="font-body text-label-lg text-on-surface" data-design-text-token="label-lg">
                  Base URL
                </label>
                <input
                  id="dashboard-base-url-input"
                  type="url"
                  value={draftBaseUrl}
                  onChange={(event) => handleBaseUrlChange(event.target.value)}
                  placeholder="https://api.example.com/v1"
                  autoComplete="off"
                  autoCapitalize="off"
                  spellCheck={false}
                  aria-invalid={Boolean(errors.baseUrl)}
                  aria-describedby={errors.baseUrl ? "dashboard-base-url-error" : "dashboard-base-url-hint"}
                  className={`w-full px-md py-sm rounded bg-surface-container-lowest border ${
                    errors.baseUrl ? "border-error focus:border-error" : "border-outline-strong focus:border-primary"
                  } text-on-surface placeholder:text-on-surface-variant font-mono text-body-sm focus:outline-none focus:ring-2 focus:ring-cloud-tint`}
                />
                {errors.baseUrl ? (
                  <span id="dashboard-base-url-error" role="alert" className="font-body text-body-sm text-error">
                    {errors.baseUrl}
                  </span>
                ) : null}
                <span id="dashboard-base-url-hint" className="font-body text-body-sm text-on-surface-variant" data-design-text-token="body-sm">
                  OpenAI-compatible REST endpoint URL.
                </span>
              </div>
            </div>

            <div className="flex flex-col gap-sm">
              <div className="flex flex-wrap items-center justify-between gap-md pt-xs">
                <p className="font-body text-body-sm text-on-surface-variant" data-design-text-token="body-sm">
                  Test the connection, then save this provider to make it active for AERO launcher tasks.
                </p>
                <div className="flex flex-wrap items-center gap-sm">
                  <Button
                    id="dashboard-test-connection-btn"
                    variant="secondary"
                    iconLeft="bolt"
                    loading={isTesting}
                    onClick={handleTest}
                  >
                    {isTesting ? "Testing…" : "Test Connection"}
                  </Button>
                  <Button
                    iconLeft="save"
                    disabled={!verified || isTesting || saving}
                    loading={saving}
                    onClick={handleSave}
                    title={verified ? undefined : "Verify the connection before saving"}
                    data-testid="save-provider-button"
                  >
                    {saving ? "Saving…" : "Save & use provider"}
                  </Button>
                </div>
              </div>
              {status.kind === "error" ? (
                <p role="alert" className="font-body text-body-sm text-error text-pretty">
                  {status.detail}
                </p>
              ) : null}
              {saveError ? (
                <p role="alert" data-testid="save-provider-error" className="font-body text-body-sm text-error text-pretty">
                  {saveError}
                </p>
              ) : null}
              {saveSuccess ? (
                <p role="status" data-testid="save-provider-success" className="font-body text-body-sm text-on-success-container bg-success-container rounded px-md py-sm text-pretty">
                  {saveSuccess}
                </p>
              ) : null}
            </div>
          </section>
        </section>
      )}
    </>
  );
}
