import { getProvider } from "../config/providers";
import { Badge } from "../components/Badge";
import { MaterialIcon } from "../components/MaterialIcon";
import { formatTaskTime, greetingForHour, taskStatusBadge } from "../lib/format";
import type { AppOverview, TaskRecord } from "../types/app";
import type { DashboardView } from "./types";

interface OverviewViewProps {
  overview: AppOverview;
  tasks: TaskRecord[];
  onOpenLauncher: () => void;
  onNavigate: (view: DashboardView) => void;
  onOpenTask: (id: string) => void;
}

function providerCardCopy(overview: AppOverview): { title: string; badge: string; badgeVariant: "success" | "warning"; meta: string } {
  const config = overview.provider;
  if (!config) {
    return {
      title: "No provider connected",
      badge: "Not connected",
      badgeVariant: "warning",
      meta: "Choose an AI provider to power AERO.",
    };
  }
  const spec = getProvider(config.provider);
  const title = `${spec.name} · ${config.model}`;
  if (!config.verified) {
    return {
      title,
      badge: "Needs attention",
      badgeVariant: "warning",
      meta: "Connection not verified · Update it in AI Providers",
    };
  }
  const latency = config.latencyMs !== null ? `${config.latencyMs}ms last check` : "Connection verified";
  const credential = spec.needsKey ? "Credentials secured locally" : "Runs locally on this PC";
  return { title, badge: "Connected", badgeVariant: "success", meta: `${latency} · ${credential}` };
}

function systemCardCopy(overview: AppOverview): {
  title: string;
  badge: string;
  badgeVariant: "info" | "warning";
  meta: string;
} {
  const { screenCapture, mouseKeyboard, accessibility, microphone } = overview.permissions;
  const requiredOk = screenCapture && mouseKeyboard;
  if (screenCapture && mouseKeyboard && accessibility && microphone) {
    return {
      title: "All services operational",
      badge: "Ready",
      badgeVariant: "info",
      meta: "Screen Capture, Mouse & Keyboard, Accessibility and Microphone active",
    };
  }
  if (requiredOk) {
    const activeExtras: string[] = [];
    if (accessibility) activeExtras.push("Accessibility active");
    if (microphone) activeExtras.push("Microphone active");
    const inactiveExtras: string[] = [];
    if (!accessibility) inactiveExtras.push("Accessibility");
    if (!microphone) inactiveExtras.push("Microphone");
    const activeTail = activeExtras.length > 0 ? ` \u00b7 ${activeExtras.join(" \u00b7 ")}` : "";
    const inactiveTail = inactiveExtras.length > 0 ? ` \u00b7 ${inactiveExtras.join(" and ")} not enabled` : "";
    return {
      title: "Core services operational",
      badge: "Ready",
      badgeVariant: "info",
      meta: `Screen Capture and Mouse & Keyboard active${activeTail}${inactiveTail}`,
    };
  }
  const missing: string[] = [];
  if (!screenCapture) missing.push("Screen Capture");
  if (!mouseKeyboard) missing.push("Mouse & Keyboard");
  return {
    title: "Setup needs attention",
    badge: "Action needed",
    badgeVariant: "warning",
    meta: `${missing.join(" and ")} still ${missing.length > 1 ? "need" : "needs"} enabling in your onboarding choices`,
  };
}

/** Dashboard Overview — matches the Stitch `aero_dashboard` layout with live data. */
export function OverviewView({ overview, tasks, onOpenLauncher, onNavigate, onOpenTask }: OverviewViewProps) {
  const greeting = greetingForHour(new Date().getHours());
  const recent = tasks.slice(0, 4);
  const providerCopy = providerCardCopy(overview);
  const systemCopy = systemCardCopy(overview);
  const readySubtitle = overview.provider?.verified
    ? "Your desktop assistant is ready."
    : "Connect your AI provider to get AERO working.";

  return (
    <>
      {/* Welcome Header */}
      <header className="flex flex-wrap items-end justify-between gap-md">
        <div className="flex flex-col gap-xs">
          <h1
            data-testid="dashboard-greeting"
            className="font-display text-display-lg-mobile md:text-display-lg text-on-surface text-balance"
            data-design-text-token="display-lg"
          >
            {greeting}
          </h1>
          <p className="font-body text-body-md text-on-surface-variant text-pretty" data-design-text-token="body-md">
            {readySubtitle}
          </p>
        </div>
      </header>

      {/* Prominent Command Launcher Card */}
      <section
        aria-label="AERO Command Launcher"
        className="bg-surface border border-baby-sky rounded-md p-xl flex flex-wrap items-center justify-between gap-lg shadow-sm"
      >
        <div className="flex flex-col gap-sm max-w-xl">
          <div className="flex flex-wrap items-center gap-sm">
            <span className="inline-flex items-center gap-xs px-md py-xs rounded-full bg-cloud-tint text-on-cloud-tint font-mono text-label-sm">
              <span className="inline-block w-1.5 h-1.5 rounded-full bg-primary" aria-hidden="true" />
              <span data-design-text-token="label-sm">Primary Launcher</span>
            </span>
            <div className="inline-flex items-center gap-xs">
              <kbd className="px-sm py-xs rounded bg-surface-container-lowest border border-outline-variant font-mono text-label-sm text-on-surface">Ctrl</kbd>
              <span className="font-mono text-label-sm text-on-surface-variant">+</span>
              <kbd className="px-sm py-xs rounded bg-surface-container-lowest border border-outline-variant font-mono text-label-sm text-on-surface">Space</kbd>
            </div>
          </div>

          <h2 className="font-headline text-headline-md text-on-surface" data-design-text-token="headline-md">
            Summon AERO anywhere on Windows
          </h2>
          <p className="font-body text-body-md text-on-surface-variant text-pretty" data-design-text-token="body-md">
            Press Ctrl + Space from any application to open the compact floating voice and command launcher.
          </p>
        </div>

        <button
          type="button"
          data-testid="open-launcher-button"
          onClick={onOpenLauncher}
          className="inline-flex items-center justify-center gap-sm px-xl py-md rounded bg-primary text-on-primary font-body text-label-lg hover:bg-primary-container focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary transition-colors duration-state-change shadow-sm shrink-0 cursor-pointer"
        >
          <MaterialIcon name="mic" className="text-[18px]" />
          <span data-design-text-token="label-lg">Open AERO Launcher</span>
        </button>
      </section>

      {/* Provider & System Status Row */}
      <section aria-label="System and Provider Status" className="grid grid-cols-1 md:grid-cols-2 gap-lg items-stretch">
        {/* Connected AI Provider & Model */}
        <article
          data-testid="overview-provider-card"
          className="h-full bg-surface-container-lowest border border-outline-variant rounded-md p-lg flex flex-col justify-between gap-md"
        >
          <div className="flex items-start justify-between gap-md">
            <div className="flex items-center gap-md min-w-0">
              <div className="w-10 h-10 rounded bg-surface border border-outline-variant flex items-center justify-center text-primary shrink-0">
                <MaterialIcon name="neurology" className="text-[20px]" />
              </div>
              <div className="flex flex-col min-w-0">
                <span className="font-body text-body-sm text-on-surface-variant" data-design-text-token="body-sm">
                  Connected AI Provider
                </span>
                <h3 className="font-body text-title-md text-on-surface break-words" data-design-text-token="title-md">
                  {providerCopy.title}
                </h3>
              </div>
            </div>
            <Badge variant={providerCopy.badgeVariant}>{providerCopy.badge}</Badge>
          </div>
          <p className="font-mono text-label-sm text-on-surface-variant tabular-nums" data-design-text-token="label-sm">
            {providerCopy.meta}
          </p>
        </article>

        {/* System & Automation Status */}
        <article
          data-testid="overview-system-card"
          className="h-full bg-surface-container-lowest border border-outline-variant rounded-md p-lg flex flex-col justify-between gap-md"
        >
          <div className="flex items-start justify-between gap-md">
            <div className="flex items-center gap-md min-w-0">
              <div className="w-10 h-10 rounded bg-surface border border-outline-variant flex items-center justify-center text-primary shrink-0">
                <MaterialIcon name="verified_user" className="text-[20px]" />
              </div>
              <div className="flex flex-col min-w-0">
                <span className="font-body text-body-sm text-on-surface-variant" data-design-text-token="body-sm">
                  System &amp; Automation Status
                </span>
                <h3 className="font-body text-title-md text-on-surface break-words" data-design-text-token="title-md">
                  {systemCopy.title}
                </h3>
              </div>
            </div>
            <Badge variant={systemCopy.badgeVariant}>{systemCopy.badge}</Badge>
          </div>
          <p className="font-body text-body-sm text-on-surface-variant" data-design-text-token="body-sm">
            {systemCopy.meta}
          </p>
        </article>
      </section>

      {/* Recent Activity & Quick Actions */}
      <section aria-label="Activity and Actions" className="grid grid-cols-1 lg:grid-cols-3 gap-lg items-start">
        {/* Recent Activity (2 cols) */}
        <div className="lg:col-span-2 flex flex-col gap-md min-w-0">
          <div className="flex items-center justify-between gap-md">
            <h2 className="font-headline text-headline-md text-on-surface" data-design-text-token="headline-md">
              Recent Activity
            </h2>
            <span className="font-mono text-label-sm text-on-surface-variant tabular-nums" data-design-text-token="label-sm">
              {recent.length > 0 ? `Last ${recent.length} ${recent.length === 1 ? "task" : "tasks"}` : "No tasks yet"}
            </span>
          </div>

          <div
            data-testid="recent-activity"
            className="bg-surface-container-lowest border border-outline-variant rounded-md divide-y divide-outline-variant"
          >
            {recent.length === 0 ? (
              <div className="p-2xl flex flex-col items-center text-center gap-sm">
                <div className="w-10 h-10 rounded bg-surface border border-outline-variant flex items-center justify-center text-primary">
                  <MaterialIcon name="history" className="text-[20px]" />
                </div>
                <h3 className="font-body text-title-md text-on-surface" data-design-text-token="title-md">
                  No tasks yet
                </h3>
                <p className="font-body text-body-sm text-on-surface-variant text-pretty max-w-sm" data-design-text-token="body-sm">
                  Press Ctrl + Space or choose Start a new task, then tell AERO what you need. Your finished tasks will appear here.
                </p>
              </div>
            ) : (
              recent.map((task) => {
                const badge = taskStatusBadge(task.status);
                const summary = task.summary || task.stage || "Working…";
                return (
                  <button
                    key={task.id}
                    type="button"
                    data-testid={`recent-task-${task.id}`}
                    onClick={() => onOpenTask(task.id)}
                    className="w-full text-left p-md flex flex-wrap items-center justify-between gap-md hover:bg-surface transition-colors duration-state-change cursor-pointer focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-[-2px] focus-visible:outline-primary"
                  >
                    <div className="flex flex-col gap-xs min-w-0 flex-1">
                      <span className="font-body text-title-md text-on-surface break-words" data-design-text-token="title-md">
                        {task.title}
                      </span>
                      <span className="font-body text-body-sm text-on-surface-variant line-clamp-2 break-words" data-design-text-token="body-sm">
                        {summary}
                      </span>
                    </div>
                    <div className="flex items-center gap-md shrink-0">
                      <span className="font-mono text-label-sm text-on-surface-variant tabular-nums" data-design-text-token="label-sm">
                        {formatTaskTime(task.createdAt)}
                      </span>
                      <Badge variant={badge.variant}>{badge.label}</Badge>
                    </div>
                  </button>
                );
              })
            )}
          </div>
        </div>

        {/* Quick Actions (1 col) */}
        <div className="lg:col-span-1 flex flex-col gap-md min-w-0">
          <h2 className="font-headline text-headline-md text-on-surface" data-design-text-token="headline-md">
            Quick Actions
          </h2>

          <div className="flex flex-col gap-sm">
            <button
              type="button"
              data-testid="quick-start"
              onClick={onOpenLauncher}
              className="w-full text-left p-md rounded-md bg-surface-container-lowest border border-outline-variant hover:border-baby-sky hover:bg-surface transition-colors duration-state-change flex items-center justify-between gap-sm cursor-pointer focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary"
            >
              <div className="flex items-center gap-md">
                <MaterialIcon name="play_arrow" className="text-[18px] text-primary" />
                <span className="font-body text-label-lg text-on-surface" data-design-text-token="label-lg">
                  Start a new task
                </span>
              </div>
              <MaterialIcon name="chevron_right" className="text-[16px] text-on-surface-variant" />
            </button>

            <button
              type="button"
              data-testid="quick-history"
              onClick={() => onNavigate("history")}
              className="w-full text-left p-md rounded-md bg-surface-container-lowest border border-outline-variant hover:border-baby-sky hover:bg-surface transition-colors duration-state-change flex items-center justify-between gap-sm cursor-pointer focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary"
            >
              <div className="flex items-center gap-md">
                <MaterialIcon name="history" className="text-[18px] text-primary" />
                <span className="font-body text-label-lg text-on-surface" data-design-text-token="label-lg">
                  View task history
                </span>
              </div>
              <MaterialIcon name="chevron_right" className="text-[16px] text-on-surface-variant" />
            </button>

            <button
              type="button"
              data-testid="quick-providers"
              onClick={() => onNavigate("providers")}
              className="w-full text-left p-md rounded-md bg-surface-container-lowest border border-outline-variant hover:border-baby-sky hover:bg-surface transition-colors duration-state-change flex items-center justify-between gap-sm cursor-pointer focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary"
            >
              <div className="flex items-center gap-md">
                <MaterialIcon name="neurology" className="text-[18px] text-primary" />
                <span className="font-body text-label-lg text-on-surface" data-design-text-token="label-lg">
                  Manage AI providers
                </span>
              </div>
              <MaterialIcon name="chevron_right" className="text-[16px] text-on-surface-variant" />
            </button>

            <button
              type="button"
              data-testid="quick-settings"
              onClick={() => onNavigate("settings")}
              className="w-full text-left p-md rounded-md bg-surface-container-lowest border border-outline-variant hover:border-baby-sky hover:bg-surface transition-colors duration-state-change flex items-center justify-between gap-sm cursor-pointer focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary"
            >
              <div className="flex items-center gap-md">
                <MaterialIcon name="tune" className="text-[18px] text-primary" />
                <span className="font-body text-label-lg text-on-surface" data-design-text-token="label-lg">
                  Open settings
                </span>
              </div>
              <MaterialIcon name="chevron_right" className="text-[16px] text-on-surface-variant" />
            </button>
          </div>
        </div>
      </section>
    </>
  );
}
