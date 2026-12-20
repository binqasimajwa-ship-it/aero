import { useCallback, useEffect, useReducer, useRef, useState } from "react";
import { getProvider, defaultBaseUrlFor, defaultModelFor } from "./config/providers";
import {
  IS_DESKTOP,
  errorMessage,
  getSavedProviders,
  launchAero,
  loadOnboardingState,
  resetOnboardingState,
  saveOnboardingState,
  subscribe,
} from "./lib/bridge";
import { Launcher } from "./launcher/Launcher";
import { BrandLogo } from "./components/BrandLogo";
import { MaterialIcon } from "./components/MaterialIcon";
import { Dashboard } from "./dashboard/Dashboard";
import { PermissionsScreen } from "./screens/PermissionsScreen";
import { ProviderScreen } from "./screens/ProviderScreen";
import { SummaryScreen } from "./screens/SummaryScreen";
import { WelcomeScreen } from "./screens/WelcomeScreen";
import { canEnterStep, createInitialState, onboardingReducer } from "./state/onboardingReducer";
import type { OnboardingState, PermissionId, ProviderId, Step } from "./types/onboarding";

type ScreenName = "welcome" | "provider" | "permissions" | "summary" | "dashboard";

const SCREEN_RANK: Record<ScreenName, number> = {
  welcome: 0,
  provider: 1,
  permissions: 2,
  summary: 3,
  dashboard: 4,
};

function screenFor(state: OnboardingState): ScreenName {
  if (state.completed) return "dashboard";
  if (state.step >= 2 && !state.verified) return "provider";
  switch (state.step) {
    case 0:
      return "welcome";
    case 1:
      return "provider";
    case 2:
      return "permissions";
    case 3:
    default:
      return "summary";
  }
}

export default function App() {
  const [state, dispatch] = useReducer(onboardingReducer, undefined, () => createInitialState());
  const [hydrated, setHydrated] = useState(false);
  const [savedProviders, setSavedProviders] = useState<ProviderId[]>([]);
  const [direction, setDirection] = useState<"forward" | "back">("forward");
  const [notice, setNotice] = useState<string | null>(null);
  const [launching, setLaunching] = useState(false);
  const [launchError, setLaunchError] = useState<string | null>(null);
  const [previewLauncherOpen, setPreviewLauncherOpen] = useState(false);
  const hydratedRef = useRef(false);
  const stateRef = useRef(state);
  stateRef.current = state;

  /* Browser preview only: there is no second native window, so the preview
     backend's launcher events mount the same Launcher component in an overlay. */
  useEffect(() => {
    if (IS_DESKTOP) return;
    let disposed = false;
    const unsubs: Array<() => void> = [];
    (async () => {
      const list = await Promise.all([
        subscribe<unknown>("launcher://open", () => {
          if (!disposed) setPreviewLauncherOpen(true);
        }),
        subscribe<unknown>("launcher://hide", () => {
          if (!disposed) setPreviewLauncherOpen(false);
        }),
      ]);
      if (disposed) list.forEach((unsubscribe) => unsubscribe());
      else unsubs.push(...list);
    })();
    return () => {
      disposed = true;
      unsubs.forEach((unsubscribe) => unsubscribe());
    };
  }, []);

  /* ---------------------------------------------------------------------- */
  /* Hydrate persisted progress on launch                                    */
  /* ---------------------------------------------------------------------- */
  useEffect(() => {
    let cancelled = false;
    (async () => {
      let loaded: OnboardingState | null = null;
      let saved: ProviderId[] = [];
      try {
        loaded = await loadOnboardingState();
      } catch (error) {
        if (!cancelled) setNotice(`AERO could not read your saved setup. Starting fresh. (${errorMessage(error)})`);
      }
      try {
        saved = await getSavedProviders();
      } catch {
        // A missing credential store should not block onboarding; a stored key
        // will simply be requested again on the provider screen.
        saved = [];
      }
      if (cancelled) return;

      let next = loaded ?? createInitialState();
      // A verification only counts if the credential it relied on still exists.
      if (next.verified) {
        const provider = getProvider(next.provider);
        if (provider.needsKey && !saved.includes(next.provider)) {
          next = { ...next, verified: false };
        }
      }
      setSavedProviders(saved);
      dispatch({ type: "HYDRATE", state: next });
      hydratedRef.current = true;
      setHydrated(true);
    })();
    return () => {
      cancelled = true;
    };
  }, []);

  /* ---------------------------------------------------------------------- */
  /* Persist every state change (queued in the bridge)                       */
  /* ---------------------------------------------------------------------- */
  useEffect(() => {
    // Completion is owned by the Rust `launch_aero` command. Writing the
    // freshly completed state back through `save_onboarding_state` would be
    // sanitised back to `completed: false`, so the launcher would refuse to
    // open. Only in-progress onboarding needs persisting here.
    if (!hydrated || state.completed) return;
    let cancelled = false;
    saveOnboardingState(state).catch((error) => {
      if (!cancelled) setNotice(`Your setup could not be saved: ${errorMessage(error)}`);
    });
    return () => {
      cancelled = true;
    };
  }, [state, hydrated]);

  const screen = screenFor(state);

  const navigate = useCallback(
    (nextScreen: ScreenName, nextStep: Step) => {
      const current = screenFor(stateRef.current);
      setLaunchError(null);
      setDirection(SCREEN_RANK[nextScreen] >= SCREEN_RANK[current] ? "forward" : "back");
      dispatch({ type: "GO_TO_STEP", step: nextStep });
    },
    [],
  );

  const handleSelectProvider = useCallback((id: ProviderId) => {
    dispatch({
      type: "SELECT_PROVIDER",
      provider: id,
      model: defaultModelFor(id),
      baseUrl: defaultBaseUrlFor(id),
    });
  }, []);

  const handleModelChange = useCallback((model: string) => {
    dispatch({ type: "SET_MODEL", model });
  }, []);

  const handleBaseUrlChange = useCallback((url: string) => {
    dispatch({ type: "SET_BASE_URL", baseUrl: url });
  }, []);

  const handleVerifiedChange = useCallback((verified: boolean, latencyMs: number | null = null) => {
    dispatch({ type: "SET_VERIFIED", verified, latencyMs });
  }, []);

  const handleKeyStored = useCallback((id: ProviderId) => {
    setSavedProviders((prev) => (prev.includes(id) ? prev : [...prev, id]));
  }, []);

  const handleTogglePermission = useCallback((id: PermissionId) => {
    dispatch({ type: "TOGGLE_PERMISSION", permission: id });
  }, []);

  const handleProviderContinue = useCallback(() => {
    if (stateRef.current.verified) navigate("permissions", 2);
  }, [navigate]);

  const handlePermissionsContinue = useCallback(() => {
    if (canEnterStep(stateRef.current, 3)) navigate("summary", 3);
  }, [navigate]);

  const handleLaunch = useCallback(async () => {
    if (launching) return;
    setLaunching(true);
    setLaunchError(null);
    try {
      const launched = await launchAero(stateRef.current);
      setDirection("forward");
      dispatch({ type: "LAUNCHED", state: launched });
    } catch (error) {
      setLaunchError(errorMessage(error));
    } finally {
      setLaunching(false);
    }
  }, [launching]);

  const handleReplay = useCallback(() => {
    setDirection("back");
    setLaunching(false);
    setLaunchError(null);
    dispatch({ type: "REPLAY" });
  }, []);

  const handleReset = useCallback(async () => {
    await resetOnboardingState();
    setSavedProviders([]);
    setLaunching(false);
    setLaunchError(null);
    setDirection("back");
    dispatch({ type: "RESET" });
  }, []);

  function renderScreen() {
    switch (screen) {
      case "welcome":
        return <WelcomeScreen onGetStarted={() => navigate("provider", 1)} />;
      case "provider":
        return (
          <ProviderScreen
            state={state}
            savedProviders={savedProviders}
            onSelectProvider={handleSelectProvider}
            onModelChange={handleModelChange}
            onBaseUrlChange={handleBaseUrlChange}
            onVerifiedChange={handleVerifiedChange}
            onKeyStored={handleKeyStored}
            onBack={() => navigate("welcome", 0)}
            onContinue={handleProviderContinue}
          />
        );
      case "permissions":
        return (
          <PermissionsScreen
            state={state}
            onToggle={handleTogglePermission}
            onBack={() => navigate("provider", 1)}
            onContinue={handlePermissionsContinue}
          />
        );
      case "summary":
        return (
          <SummaryScreen
            state={state}
            launching={launching}
            launchError={launchError}
            onBack={() => navigate("permissions", 2)}
            onLaunch={handleLaunch}
          />
        );
      case "dashboard":
        return <Dashboard onReplay={handleReplay} onReset={handleReset} />;
    }
  }

  return (
    <div className="min-h-screen flex flex-col bg-surface-container-lowest text-on-surface font-body antialiased">
      {notice ? (
        <div
          role="alert"
          data-testid="app-notice"
          className="fixed top-md left-1/2 -translate-x-1/2 z-50 flex items-center gap-sm max-w-xl w-[calc(100%-32px)] pl-md pr-sm py-sm rounded-md bg-error-container text-on-error-container border border-error/20 shadow-sm"
        >
          <MaterialIcon name="error" className="text-[18px] shrink-0" />
          <span className="font-body text-body-sm text-pretty flex-1">{notice}</span>
          <button
            type="button"
            aria-label="Dismiss message"
            onClick={() => setNotice(null)}
            className="inline-flex items-center justify-center w-7 h-7 rounded hover:bg-white/50 focus-visible:outline focus-visible:outline-2 focus-visible:outline-primary cursor-pointer shrink-0"
          >
            <MaterialIcon name="close" className="text-[18px]" />
          </button>
        </div>
      ) : null}

      {!hydrated ? (
        <div
          data-testid="app-loading"
          className="flex-1 min-h-screen flex flex-col items-center justify-center gap-lg bg-surface-container-lowest"
        >
          <div className="aero-enter-1">
            <BrandLogo className="h-16" />
          </div>
          <span className="font-body text-body-sm text-on-surface-variant">Preparing AERO…</span>
        </div>
      ) : (
        <div
          key={screen}
          data-transition={direction}
          className={`flex-1 flex flex-col ${direction === "forward" ? "aero-screen-forward" : "aero-screen-back"}`}
        >
          {renderScreen()}
        </div>
      )}

      {screen === "dashboard" && previewLauncherOpen ? (
        <div
          className="fixed inset-0 z-40 flex items-start justify-center bg-on-surface/20 pt-24"
          role="presentation"
          onMouseDown={(event) => {
            if (event.target === event.currentTarget) setPreviewLauncherOpen(false);
          }}
        >
          <div className="w-[576px] max-w-[calc(100vw-32px)]">
            <Launcher />
          </div>
        </div>
      ) : null}
    </div>
  );
}
