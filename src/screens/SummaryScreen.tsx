import summaryCore from "../assets/illustrations/summary-core.png";
import { PERMISSION_ORDER, PERMISSIONS } from "../config/permissions";
import { getProvider } from "../config/providers";
import { Badge } from "../components/Badge";
import { Button } from "../components/Button";
import { ScreenHeader } from "../components/ScreenHeader";
import { SummaryRow } from "../components/SummaryRow";
import type { OnboardingState } from "../types/onboarding";

interface SummaryScreenProps {
  state: OnboardingState;
  launching: boolean;
  launchError: string | null;
  onBack: () => void;
  onLaunch: () => void;
}

/**
 * Screen 4 of 4: "You're all set."
 * Summarises the real selections and permission states gathered in the earlier
 * steps, then persists completion when Launch AERO is pressed.
 */
export function SummaryScreen({ state, launching, launchError, onBack, onLaunch }: SummaryScreenProps) {
  const provider = getProvider(state.provider);
  const providerSubtitle = `${provider.name} · ${state.model}`;

  return (
    <main
      data-screen="summary"
      className="flex-1 w-full max-w-4xl mx-auto px-2xl py-2xl flex flex-col justify-between gap-xl"
    >
      <ScreenHeader
        title="You're all set."
        subtitle="AERO is ready. Your desktop assistant is just one click away."
        logoClass="h-16"
        badge={
          <Badge variant="success" icon="check_circle" iconFilled>
            Setup Complete
          </Badge>
        }
      />

      {/* Central Success Illustration */}
      <section aria-label="Readiness Visual" className="w-full max-w-2xl mx-auto">
        <div className="aero-float rounded-md overflow-hidden border border-outline-variant bg-surface-container-lowest shadow-sm">
          <img
            src={summaryCore}
            alt="Luminous frosted-glass AERO core awakening above a Windows desktop surface"
            draggable={false}
            className="w-full h-56 object-cover object-center"
          />
        </div>
      </section>

      {/* Configuration & Permissions Summary */}
      <section
        aria-label="Setup Summary"
        className="bg-surface border border-outline-variant rounded-md p-lg grid grid-cols-1 md:grid-cols-2 gap-md"
      >
        <SummaryRow
          testId="summary-provider"
          icon="neurology"
          title="AI Provider"
          subtitle={providerSubtitle}
          monoSubtitle
          badge={
            <Badge variant={state.verified ? "success" : "error"}>
              {state.verified ? "Connected" : "Not verified"}
            </Badge>
          }
        />

        {PERMISSION_ORDER.map((id) => {
          const permission = PERMISSIONS[id];
          const enabled = state.permissions[id];
          return (
            <SummaryRow
              key={id}
              testId={`summary-${id}`}
              icon={permission.summaryIcon}
              title={permission.summaryTitle}
              subtitle={permission.summaryHint}
              badge={
                <Badge variant={enabled ? "success" : "neutral"}>
                  {enabled ? "Enabled" : "Not Enabled"}
                </Badge>
              }
            />
          );
        })}
      </section>

      {launchError ? (
        <p role="alert" data-testid="launch-error" className="font-body text-body-sm text-error text-center text-pretty">
          {launchError}
        </p>
      ) : null}

      {/* Bottom Navigation */}
      <footer className="flex items-center justify-between pt-sm border-t border-outline-variant">
        <Button variant="small" iconLeft="arrow_back" onClick={onBack} disabled={launching}>
          Back
        </Button>
        <Button
          iconRight="rocket_launch"
          loading={launching}
          onClick={onLaunch}
          data-testid="launch-button"
        >
          {launching ? "Launching…" : "Launch AERO"}
        </Button>
      </footer>
    </main>
  );
}
