import { useEffect, useMemo, useRef, useState } from "react";
import { PROVIDER_ORDER, defaultModelFor, defaultSubscriptionModel, getProvider, mergeProviderModels, providerAcceptsModel, providerSupportsSubscription } from "../config/providers";
import {
  RUNTIME,
  errorMessage,
  getSubscriptionStatus,
  listProviderModels,
  saveApiKey,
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
import { Button } from "../components/Button";
import { ConnectionStatusBadge } from "../components/ConnectionStatusBadge";
import { MaterialIcon } from "../components/MaterialIcon";
import { ModelSelect } from "../components/ModelSelect";
import { ProviderCard } from "../components/ProviderCard";
import { ScreenHeader } from "../components/ScreenHeader";
import type { ModelInfo, SubscriptionStatus } from "../types/app";
import type { ConnectionStatus, OnboardingState, ProviderId } from "../types/onboarding";

interface ProviderScreenProps {
  state: OnboardingState;
  savedProviders: ProviderId[];
  onSelectProvider: (id: ProviderId) => void;
  onModelChange: (model: string) => void;
  onBaseUrlChange: (url: string) => void;
  onVerifiedChange: (verified: boolean, latencyMs?: number | null) => void;
  onKeyStored: (id: ProviderId) => void;
  onBack: () => void;
  onContinue: () => void;
}

/**
 * Screen 2 of 4: "Choose your intelligence."
 * Provider grid, configuration panel, API key show/hide, model + Base URL,
 * real connection test, validation and Back/Continue navigation.
 */
export function ProviderScreen({
  state,
  savedProviders,
  onSelectProvider,
  onModelChange,
  onBaseUrlChange,
  onVerifiedChange,
  onKeyStored,
  onBack,
  onContinue,
}: ProviderScreenProps) {
  const provider = getProvider(state.provider);
  const hasStoredKey = provider.needsKey && savedProviders.includes(provider.id);

  const [apiKey, setApiKey] = useState("");
  const [showKey, setShowKey] = useState(false);
  const [errors, setErrors] = useState<ProviderFieldErrors>({});
  const [status, setStatus] = useState<ConnectionStatus>(() =>
    state.verified ? { kind: "success", latencyMs: null } : { kind: "idle" },
  );
  // Models reported live by the provider; merged over the verified catalogue.
  const [dynamicModels, setDynamicModels] = useState<ModelInfo[]>([]);
  const [modelNote, setModelNote] = useState<string | null>(null);
  const [modelNoteIsError, setModelNoteIsError] = useState(false);
  const [refreshingModels, setRefreshingModels] = useState(false);
  const modelFetchRef = useRef(0);
  const autoFetchKeyRef = useRef<string | null>(null);
  const [subscription, setSubscription] = useState<SubscriptionStatus | null>(null);
  const [subscriptionBusy, setSubscriptionBusy] = useState(false);
  const [subscriptionError, setSubscriptionError] = useState<string | null>(null);
  const subscriptionActive = Boolean(subscription?.signedIn);

  useEffect(() => {
    let cancelled = false;
    setSubscription(null);
    setSubscriptionError(null);
    if (!providerSupportsSubscription(provider.id)) return;
    void getSubscriptionStatus(provider.id)
      .then((next) => {
        if (!cancelled) setSubscription(next);
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, [provider.id]);

  // Incremented whenever the form or provider changes so an in-flight test
  // result for an older configuration is ignored.
  const attemptRef = useRef(0);
  const providerIdRef = useRef(provider.id);
  const testingRef = useRef(false);

  // Reset transient form state when the provider changes from outside.
  useEffect(() => {
    if (providerIdRef.current === provider.id) return;
    providerIdRef.current = provider.id;
    attemptRef.current += 1;
    testingRef.current = false;
    modelFetchRef.current += 1;
    setApiKey("");
    setShowKey(false);
    setErrors({});
    setStatus({ kind: "idle" });
    setDynamicModels([]);
    setModelNote(null);
    setModelNoteIsError(false);
    setRefreshingModels(false);
  }, [provider.id]);

  // Invalidate pending tests when leaving the screen.
  useEffect(
    () => () => {
      attemptRef.current += 1;
    },
    [],
  );

  const baseUrlValue = state.baseUrl ?? "";
  const models = useMemo(() => mergeProviderModels(provider.id, dynamicModels), [provider.id, dynamicModels]);
  // Only chat models can be selected; real-time voice entries are disabled.
  const selectedModel = models.some((m) => m.value === state.model && (m.category ?? "chat") === "chat")
    ? state.model
    : defaultModelFor(provider.id);
  const isTesting = status.kind === "testing";

  async function refreshModels(keyOverride: string | null, baseOverride: string | null) {
    const request = ++modelFetchRef.current;
    setRefreshingModels(true);
    setModelNote(null);
    setModelNoteIsError(false);
    const result = await listProviderModels({ provider: provider.id, apiKey: keyOverride, baseUrl: baseOverride });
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

  // Once a saved connection is verified, quietly refresh its live model list
  // so the selector reflects what the provider currently offers.
  useEffect(() => {
    if (!state.verified) return;
    if (provider.needsKey && !hasStoredKey) return;
    const normalizedBase = normalizeBaseUrl(baseUrlValue);
    if (provider.needsBaseUrl && !isHttpUrl(normalizedBase)) return;
    const key = `${provider.id}|${state.verified}|${hasStoredKey}`;
    if (autoFetchKeyRef.current === key) return;
    autoFetchKeyRef.current = key;
    void refreshModels(null, provider.needsBaseUrl ? normalizedBase : null);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [provider.id, state.verified, hasStoredKey]);

  function handleRefreshModels() {
    if (refreshingModels) return;
    if (provider.needsKey && !keyForRequest(apiKey) && !hasStoredKey && !subscriptionActive) {
      setModelNote(`Enter your API key for ${provider.name} first, then refresh its models.`);
      setModelNoteIsError(true);
      return;
    }
    if (provider.needsBaseUrl && !isHttpUrl(normalizeBaseUrl(baseUrlValue))) {
      setModelNote("Enter a valid Base URL first, then refresh its models.");
      setModelNoteIsError(true);
      return;
    }
    void refreshModels(keyForRequest(apiKey), provider.needsBaseUrl ? normalizeBaseUrl(baseUrlValue) : null);
  }

  async function handleSubscriptionSignIn() {
    if (subscriptionBusy) return;
    setSubscriptionBusy(true);
    setSubscriptionError(null);
    try {
      const next = await signInSubscription(provider.id);
      setSubscription(next);
      if (next.signedIn) {
        const nextModel =
          providerAcceptsModel(provider.id, state.model) && (provider.id !== "openai" || state.model !== "gpt-6.3-astra")
            ? state.model
            : defaultSubscriptionModel(provider.id);
        if (nextModel !== state.model) onModelChange(nextModel);
        onKeyStored(provider.id);
        const attempt = ++attemptRef.current;
        testingRef.current = true;
        setStatus({ kind: "testing" });
        const result = await testProviderConnection({ provider: provider.id, apiKey: null, model: nextModel, baseUrl: null });
        if (attempt !== attemptRef.current) return;
        testingRef.current = false;
        if (result.ok) {
          onVerifiedChange(true, result.latencyMs);
          setStatus({ kind: "success", latencyMs: result.latencyMs });
          void refreshModels(null, null);
        } else {
          onVerifiedChange(false);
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
      await signOutSubscription(provider.id);
      setSubscription((prev) => (prev ? { ...prev, signedIn: false, account: null, plan: null, expiresAt: null } : prev));
      onVerifiedChange(false);
      setStatus({ kind: "idle" });
    } catch (error) {
      setSubscriptionError(errorMessage(error));
    } finally {
      setSubscriptionBusy(false);
    }
  }

  function invalidate() {
    attemptRef.current += 1;
    testingRef.current = false;
  }

  function handleSelectProvider(id: ProviderId) {
    if (id === provider.id) return;
    invalidate();
    setApiKey("");
    setShowKey(false);
    setErrors({});
    setStatus({ kind: "idle" });
    onSelectProvider(id);
  }

  function handleKeyChange(value: string) {
    invalidate();
    setApiKey(value);
    setShowKey(false);
    setErrors((prev) => ({ ...prev, apiKey: undefined }));
    setStatus({ kind: "idle" });
    if (state.verified) onVerifiedChange(false);
  }

  function handleModelChange(value: string) {
    invalidate();
    setErrors((prev) => ({ ...prev, model: undefined }));
    setStatus({ kind: "idle" });
    onModelChange(value);
  }

  function handleBaseUrlChange(value: string) {
    invalidate();
    setErrors((prev) => ({ ...prev, baseUrl: undefined }));
    setStatus({ kind: "idle" });
    onBaseUrlChange(value);
  }

  async function handleTestConnection() {
    if (testingRef.current) return;
    const validation = validateProviderForm(provider, {
      apiKey,
      baseUrl: baseUrlValue,
      model: selectedModel,
      hasStoredKey: hasStoredKey || subscriptionActive,
    });
    setErrors(validation);
    if (hasErrors(validation)) {
      onVerifiedChange(false);
      setStatus({
        kind: "error",
        label: "Check credentials",
        detail: "Fix the highlighted fields, then test the connection again.",
      });
      return;
    }

    const attempt = ++attemptRef.current;
    testingRef.current = true;
    setStatus({ kind: "testing" });
    const typedKey = subscriptionActive ? null : keyForRequest(apiKey);

    const result = await testProviderConnection({
      provider: provider.id,
      apiKey: typedKey,
      model: selectedModel,
      baseUrl: provider.needsBaseUrl ? normalizeBaseUrl(baseUrlValue) : null,
    });

    if (attempt !== attemptRef.current) return;

    if (!result.ok) {
      testingRef.current = false;
      onVerifiedChange(false);
      setStatus({ kind: "error", label: "Connection failed", detail: result.message });
      return;
    }

    // A new key that just passed its live check is stored in Windows
    // Credential Manager before the provider is marked as verified.
    if (provider.needsKey && typedKey) {
      try {
        await saveApiKey(provider.id, typedKey);
      } catch (error) {
        if (attempt !== attemptRef.current) return;
        testingRef.current = false;
        onVerifiedChange(false);
        setStatus({
          kind: "error",
          label: "Could not save key",
          detail: errorMessage(error),
        });
        return;
      }
      if (attempt !== attemptRef.current) return;
      onKeyStored(provider.id);
      setApiKey("");
      setShowKey(false);
    }

    testingRef.current = false;
    onVerifiedChange(true, result.latencyMs);
    setStatus({ kind: "success", latencyMs: result.latencyMs });
  }

  const inputBase =
    "w-full rounded bg-surface-container-lowest border text-on-surface placeholder:text-on-surface-variant focus:outline-none focus:ring-2 focus:ring-cloud-tint";
  const errorClass = (hasError: boolean) =>
    hasError ? "border-error focus:border-error" : "border-outline-strong focus:border-primary";

  return (
    <main
      data-screen="provider"
      className="flex-1 w-full max-w-5xl mx-auto px-2xl py-2xl flex flex-col justify-between gap-xl"
    >
      <ScreenHeader title="Choose your intelligence." subtitle="Connect your preferred AI provider to power AERO." />

      <section aria-label="AI Providers" className="flex flex-col gap-lg">
        <div id="provider-grid" className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-md items-stretch">
          {PROVIDER_ORDER.map((id) => (
            <ProviderCard
              key={id}
              provider={getProvider(id)}
              selected={state.provider === id}
              onSelect={handleSelectProvider}
            />
          ))}
        </div>

        {/* Configuration Area */}
        <section
          id="config-panel"
          aria-label="Provider Configuration"
          className="bg-surface border border-outline-variant rounded-md p-xl flex flex-col gap-lg"
        >
          <div className="flex flex-wrap items-center justify-between gap-md border-b border-outline-variant pb-md">
            <div className="flex items-center gap-sm">
              <span className="font-body text-title-md text-on-surface" id="config-provider-name" data-design-text-token="title-md">
                {provider.configTitle}
              </span>
            </div>
            <div className="flex items-center gap-sm">
              <ConnectionStatusBadge status={status} id="connection-status-badge" />
            </div>
          </div>

          <div className="grid grid-cols-1 md:grid-cols-2 gap-lg items-start">
            {providerSupportsSubscription(provider.id) ? (
              <div
                id="subscription-group"
                className="md:col-span-2 flex flex-wrap items-center justify-between gap-md rounded-md border border-outline-variant bg-surface-container-lowest px-lg py-md"
              >
                <div className="flex flex-col gap-xs min-w-0">
                  <span data-design-text-token="label-lg" className="font-body text-label-lg text-on-surface">
                    {provider.id === "openai" ? "Use your ChatGPT (Codex) subscription" : "Use your Claude subscription"}
                  </span>
                  {subscriptionActive ? (
                    <span className="font-body text-body-sm text-on-surface-variant text-pretty">
                      Signed in{subscription?.account ? ` as ${subscription.account}` : ""}
                      {subscription?.plan ? ` (${subscription.plan})` : ""}. AERO uses this subscription for every task.
                    </span>
                  ) : (
                    <span className="font-body text-body-sm text-on-surface-variant text-pretty">
                      {provider.id === "openai"
                        ? "Sign in with your ChatGPT Plus, Pro or Business plan instead of an API key."
                        : "Sign in with your Claude Pro or Max plan instead of an API key."}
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
                    id="subscription-signout-btn"
                    variant="outline"
                    iconLeft="logout"
                    loading={subscriptionBusy}
                    onClick={handleSubscriptionSignOut}
                  >
                    Sign out
                  </Button>
                ) : (
                  <Button
                    id="subscription-signin-btn"
                    variant="secondary"
                    iconLeft="login"
                    loading={subscriptionBusy}
                    onClick={handleSubscriptionSignIn}
                  >
                    {subscriptionBusy ? "Waiting for browser…" : provider.id === "openai" ? "Sign in with ChatGPT" : "Sign in with Claude"}
                  </Button>
                )}
              </div>
            ) : null}

            {/* API Key */}
            <div id="api-key-group" hidden={!provider.needsKey || subscriptionActive} className="flex flex-col gap-xs">
              <label htmlFor="api-key-input" data-design-text-token="label-lg" className="font-body text-label-lg text-on-surface">
                API Key
              </label>
              <div className="relative flex items-center">
                <input
                  id="api-key-input"
                  type={showKey ? "text" : "password"}
                  value={apiKey}
                  onChange={(event) => handleKeyChange(event.target.value)}
                  placeholder={
                    hasStoredKey
                      ? "•••••••••••• saved securely"
                      : provider.placeholderKey
                  }
                  autoComplete="off"
                  autoCapitalize="off"
                  spellCheck={false}
                  aria-invalid={Boolean(errors.apiKey)}
                  aria-describedby={errors.apiKey ? "api-key-error" : "api-key-hint"}
                  className={`${inputBase} pl-md pr-2xl py-sm font-mono text-body-sm ${errorClass(Boolean(errors.apiKey))}`}
                />
                <button
                  id="toggle-key-btn"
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
                <span id="api-key-error" role="alert" className="font-body text-body-sm text-error">
                  {errors.apiKey}
                </span>
              ) : null}
              <span id="api-key-hint" data-design-text-token="body-sm" className="font-body text-body-sm text-on-surface-variant">
                {RUNTIME === "desktop"
                  ? "Stored locally in Windows Credential Manager."
                  : "Browser preview: the key is kept in memory only and not verified."}
              </span>
            </div>

            {/* Model */}
            <div className="flex flex-col gap-xs">
              <div className="flex items-center justify-between gap-sm">
                <label htmlFor="model-select" data-design-text-token="label-lg" className="font-body text-label-lg text-on-surface">
                  Default Model
                </label>
                <button
                  id="refresh-models-btn"
                  type="button"
                  data-testid="refresh-models-button"
                  onClick={handleRefreshModels}
                  disabled={refreshingModels || isTesting}
                  className="inline-flex items-center gap-xs font-body text-label-sm text-primary hover:underline focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary disabled:opacity-50 disabled:cursor-not-allowed cursor-pointer"
                >
                  <MaterialIcon name="sync" className={`text-[14px]${refreshingModels ? " aero-spin" : ""}`} />
                  {refreshingModels ? "Checking models..." : "Refresh models"}
                </button>
              </div>
              <ModelSelect
                id="model-select"
                value={selectedModel}
                options={models}
                onChange={handleModelChange}
                invalid={Boolean(errors.model)}
                describedBy={errors.model ? "model-error" : "model-hint"}
                className={`${inputBase} px-md py-sm font-body text-body-md ${errorClass(Boolean(errors.model))}`}
              />
              {errors.model ? (
                <span id="model-error" role="alert" className="font-body text-body-sm text-error">
                  {errors.model}
                </span>
              ) : null}
              <span id="model-hint" data-design-text-token="body-sm" className="font-body text-body-sm text-on-surface-variant">
                Used for screen understanding and multi-step actions.
              </span>
              {provider.modelsNote ? (
                <span id="model-category-note" data-testid="model-category-note" className="font-body text-body-sm text-on-surface-variant text-pretty">
                  {provider.modelsNote}
                </span>
              ) : null}
              {modelNote ? (
                <span
                  id="model-refresh-note"
                  data-testid="model-refresh-note"
                  role={modelNoteIsError ? "alert" : "status"}
                  className={`font-body text-body-sm text-pretty ${modelNoteIsError ? "text-error" : "text-on-surface-variant"}`}
                >
                  {modelNote}
                </span>
              ) : null}
            </div>

            {/* Base URL */}
            <div id="base-url-group" hidden={!provider.needsBaseUrl} className="md:col-span-2 flex flex-col gap-xs">
              <label htmlFor="base-url-input" data-design-text-token="label-lg" className="font-body text-label-lg text-on-surface">
                Base URL
              </label>
              <input
                id="base-url-input"
                type="url"
                value={baseUrlValue}
                onChange={(event) => handleBaseUrlChange(event.target.value)}
                placeholder="https://api.example.com/v1"
                autoComplete="off"
                autoCapitalize="off"
                spellCheck={false}
                aria-invalid={Boolean(errors.baseUrl)}
                aria-describedby={errors.baseUrl ? "base-url-error" : "base-url-hint"}
                className={`${inputBase} px-md py-sm font-mono text-body-sm ${errorClass(Boolean(errors.baseUrl))}`}
              />
              {errors.baseUrl ? (
                <span id="base-url-error" role="alert" className="font-body text-body-sm text-error">
                  {errors.baseUrl}
                </span>
              ) : null}
              <span id="base-url-hint" data-design-text-token="body-sm" className="font-body text-body-sm text-on-surface-variant">
                OpenAI-compatible REST endpoint URL.
              </span>
            </div>
          </div>

          {/* Test Connection Row */}
          <div className="flex flex-col gap-sm">
            <div className="flex flex-wrap items-center justify-between gap-md pt-xs">
              <p data-design-text-token="body-sm" className="font-body text-body-sm text-on-surface-variant">
                Verify credentials before launching your Windows workspace.
              </p>
              <Button
                id="test-connection-btn"
                variant="secondary"
                iconLeft="bolt"
                loading={isTesting}
                onClick={handleTestConnection}
                data-testid="test-connection-button"
              >
                {isTesting ? "Testing…" : "Test Connection"}
              </Button>
            </div>
            {status.kind === "error" ? (
              <p
                role="alert"
                data-testid="connection-error"
                className="font-body text-body-sm text-error text-pretty"
              >
                {status.detail}
              </p>
            ) : null}
          </div>
        </section>
      </section>

      {/* Bottom Navigation */}
      <footer className="flex items-center justify-between pt-sm border-t border-outline-variant">
        <Button variant="outline" iconLeft="arrow_back" onClick={onBack}>
          Back
        </Button>
        <Button
          iconRight="arrow_forward"
          size="compact"
          disabled={!state.verified || isTesting}
          onClick={onContinue}
          title={
            state.verified
              ? undefined
              : "Verify your provider connection to continue"
          }
          data-testid="provider-continue-button"
        >
          Continue
        </Button>
      </footer>
    </main>
  );
}
