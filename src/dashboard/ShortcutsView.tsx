import { Fragment } from "react";
import { Badge } from "../components/Badge";
import { MaterialIcon } from "../components/MaterialIcon";
import type { AppOverview } from "../types/app";

interface ShortcutsViewProps {
  overview: AppOverview;
  onOpenLauncher: () => void;
}

function Keys({ keys }: { keys: string[] }) {
  return (
    <span className="inline-flex items-center gap-xs shrink-0">
      {keys.map((key, index) => (
        <Fragment key={key}>
          {index > 0 ? <span className="font-mono text-label-sm text-on-surface-variant">+</span> : null}
          <kbd className="px-sm py-xs rounded bg-surface-container-lowest border border-outline-variant font-mono text-label-sm text-on-surface">
            {key}
          </kbd>
        </Fragment>
      ))}
    </span>
  );
}

/** Dashboard → Keyboard Shortcuts. Lists only shortcuts AERO actually handles. */
export function ShortcutsView({ overview, onOpenLauncher }: ShortcutsViewProps) {
  return (
    <>
      <header className="flex flex-wrap items-end justify-between gap-md">
        <div className="flex flex-col gap-xs">
          <h1
            className="font-display text-display-lg-mobile md:text-display-lg text-on-surface text-balance"
            data-design-text-token="display-lg"
          >
            Keyboard Shortcuts.
          </h1>
          <p className="font-body text-body-md text-on-surface-variant text-pretty" data-design-text-token="body-md">
            Summon AERO without leaving the app you are working in.
          </p>
        </div>
      </header>

      {/* Global shortcut status */}
      <section
        aria-label="Global shortcut"
        className="bg-surface border border-baby-sky rounded-md p-xl flex flex-wrap items-center justify-between gap-lg shadow-sm"
      >
        <div className="flex flex-col gap-sm max-w-xl">
          <div className="flex flex-wrap items-center gap-sm">
            <span className="inline-flex items-center gap-xs px-md py-xs rounded-full bg-cloud-tint text-on-cloud-tint font-mono text-label-sm">
              <span className="inline-block w-1.5 h-1.5 rounded-full bg-primary" aria-hidden="true" />
              <span data-design-text-token="label-sm">Global Shortcut</span>
            </span>
            <Keys keys={["Ctrl", "Space"]} />
          </div>
          <h2 className="font-headline text-headline-md text-on-surface" data-design-text-token="headline-md">
            Open or hide the AERO launcher
          </h2>
          <p className="font-body text-body-md text-on-surface-variant text-pretty" data-design-text-token="body-md">
            Works from any application on Windows. Press it once to bring up the floating launcher and again to tuck it away.
          </p>
          {overview.shortcutRegistered ? null : (
            <p role="alert" className="font-body text-body-sm text-error text-pretty">
              Windows did not let AERO register Ctrl + Space. Another app may already be using it. Close that app and restart AERO, or use the button below.
            </p>
          )}
        </div>

        <div className="flex flex-col items-start sm:items-end gap-sm shrink-0">
          <span data-testid="shortcut-status">
            <Badge variant={overview.shortcutRegistered ? "success" : "warning"}>
              {overview.shortcutRegistered ? "Registered" : "Unavailable"}
            </Badge>
          </span>
          <button
            type="button"
            data-testid="shortcuts-open-launcher"
            onClick={onOpenLauncher}
            className="inline-flex items-center justify-center gap-sm px-xl py-md rounded bg-primary text-on-primary font-body text-label-lg hover:bg-primary-container focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary transition-colors duration-state-change shadow-sm shrink-0 cursor-pointer"
          >
            <MaterialIcon name="mic" className="text-[18px]" />
            <span data-design-text-token="label-lg">Open AERO Launcher</span>
          </button>
        </div>
      </section>

      {/* Launcher shortcuts */}
      <section aria-label="Launcher shortcuts" className="flex flex-col gap-md">
        <h2 className="font-headline text-headline-md text-on-surface" data-design-text-token="headline-md">
          Inside the Launcher
        </h2>
        <div className="bg-surface-container-lowest border border-outline-variant rounded-md divide-y divide-outline-variant">
          <div className="p-lg flex flex-wrap items-center justify-between gap-md">
            <div className="flex items-center gap-md min-w-0">
              <div className="w-10 h-10 rounded bg-surface border border-outline-variant flex items-center justify-center text-primary shrink-0">
                <MaterialIcon name="send" className="text-[20px]" />
              </div>
              <div className="flex flex-col min-w-0">
                <span className="font-body text-title-md text-on-surface" data-design-text-token="title-md">
                  Send a command
                </span>
                <span className="font-body text-body-sm text-on-surface-variant text-pretty" data-design-text-token="body-sm">
                  Submit the text in the launcher input and start the task.
                </span>
              </div>
            </div>
            <Keys keys={["Enter"]} />
          </div>

          <div className="p-lg flex flex-wrap items-center justify-between gap-md">
            <div className="flex items-center gap-md min-w-0">
              <div className="w-10 h-10 rounded bg-surface border border-outline-variant flex items-center justify-center text-primary shrink-0">
                <MaterialIcon name="close" className="text-[20px]" />
              </div>
              <div className="flex flex-col min-w-0">
                <span className="font-body text-title-md text-on-surface" data-design-text-token="title-md">
                  Close the launcher
                </span>
                <span className="font-body text-body-sm text-on-surface-variant text-pretty" data-design-text-token="body-sm">
                  Hide the launcher and release the microphone. A running task keeps working in the background.
                </span>
              </div>
            </div>
            <Keys keys={["Esc"]} />
          </div>
        </div>
      </section>
    </>
  );
}
