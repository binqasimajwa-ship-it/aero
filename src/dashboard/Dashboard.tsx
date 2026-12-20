import { useCallback, useEffect, useRef, useState } from "react";
import logo from "../assets/aero-logo.png";
import { BrandLogo } from "../components/BrandLogo";
import { Button } from "../components/Button";
import { MaterialIcon } from "../components/MaterialIcon";
import {
  cancelTask,
  deleteTask,
  errorMessage,
  getAppOverview,
  getTask,
  listTasks,
  showLauncher,
  submitTask,
  subscribe,
} from "../lib/bridge";
import type { AppOverview, TaskRecord } from "../types/app";
import { OverviewView } from "./OverviewView";
import { ProvidersView } from "./ProvidersView";
import { SettingsView } from "./SettingsView";
import { ShortcutsView } from "./ShortcutsView";
import { TaskHistoryView } from "./TaskHistoryView";
import type { DashboardView } from "./types";

interface DashboardProps {
  onReplay: () => void;
  onReset: () => Promise<void>;
}

const NAV_ITEMS: { id: DashboardView; label: string; icon: string }[] = [
  { id: "overview", label: "Overview", icon: "dashboard" },
  { id: "history", label: "Task History", icon: "history" },
  { id: "providers", label: "AI Providers", icon: "neurology" },
  { id: "settings", label: "Settings", icon: "tune" },
  { id: "shortcuts", label: "Keyboard Shortcuts", icon: "keyboard" },
];

function byCreatedDesc(a: TaskRecord, b: TaskRecord): number {
  if (a.createdAt === b.createdAt) return 0;
  return a.createdAt < b.createdAt ? 1 : -1;
}

function upsertTask(list: TaskRecord[], task: TaskRecord): TaskRecord[] {
  return [task, ...list.filter((item) => item.id !== task.id)].sort(byCreatedDesc);
}

/**
 * AERO dashboard shell — the Stitch `aero_dashboard` sidebar and overview with
 * live SQLite data, task history, provider settings, preferences and shortcuts.
 */
export function Dashboard({ onReplay, onReset }: DashboardProps) {
  const [view, setView] = useState<DashboardView>("overview");
  const [overview, setOverview] = useState<AppOverview | null>(null);
  const [tasks, setTasks] = useState<TaskRecord[]>([]);
  const [selectedTaskId, setSelectedTaskId] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [banner, setBanner] = useState<string | null>(null);
  const [launcherBusy, setLauncherBusy] = useState(false);
  const aliveRef = useRef(true);

  useEffect(() => {
    aliveRef.current = true;
    return () => {
      aliveRef.current = false;
    };
  }, []);

  const refreshOverview = useCallback(async () => {
    const fresh = await getAppOverview();
    if (aliveRef.current) setOverview(fresh);
  }, []);

  const loadAll = useCallback(async () => {
    setLoading(true);
    setLoadError(null);
    try {
      const [freshOverview, freshTasks] = await Promise.all([getAppOverview(), listTasks()]);
      if (!aliveRef.current) return;
      setOverview(freshOverview);
      setTasks(freshTasks);
    } catch (error) {
      if (aliveRef.current) setLoadError(errorMessage(error));
    } finally {
      if (aliveRef.current) setLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  /* Live backend events keep history and badges current across both windows. */
  useEffect(() => {
    let disposed = false;
    const unsubs: Array<() => void> = [];
    (async () => {
      const list = await Promise.all([
        subscribe<TaskRecord>("task://updated", (task) => {
          if (disposed || !task?.id) return;
          setTasks((prev) => upsertTask(prev, task));
        }),
        subscribe<string>("task://deleted", (id) => {
          if (disposed) return;
          setTasks((prev) => prev.filter((task) => task.id !== id));
          setSelectedTaskId((current) => (current === id ? null : current));
        }),
        subscribe<unknown>("task://cleared", () => {
          if (disposed) return;
          setTasks([]);
          setSelectedTaskId(null);
        }),
        subscribe<unknown>("preferences://updated", () => {
          if (disposed) return;
          refreshOverview().catch(() => undefined);
        }),
      ]);
      if (disposed) list.forEach((unsubscribe) => unsubscribe());
      else unsubs.push(...list);
    })();
    return () => {
      disposed = true;
      unsubs.forEach((unsubscribe) => unsubscribe());
    };
  }, [refreshOverview]);

  const handleNavigate = useCallback((next: DashboardView) => {
    setBanner(null);
    setView(next);
  }, []);

  const handleOpenLauncher = useCallback(async () => {
    if (launcherBusy) return;
    setBanner(null);
    setLauncherBusy(true);
    try {
      await showLauncher();
    } catch (error) {
      setBanner(errorMessage(error));
    } finally {
      setLauncherBusy(false);
    }
  }, [launcherBusy]);

  const handleOpenTask = useCallback((id: string) => {
    setSelectedTaskId(id);
    setView("history");
  }, []);

  const handleRetry = useCallback(async (prompt: string) => {
    const task = await submitTask(prompt);
    setTasks((prev) => upsertTask(prev, task));
    setSelectedTaskId(task.id);
    setView("history");
    await refreshOverview().catch(() => undefined);
  }, [refreshOverview]);

  const handleCancel = useCallback(async (id: string) => {
    const stopped = await cancelTask(id);
    if (stopped) return;
    // It may have just finished; pull the settled row (or learn it is gone).
    const fresh = await getTask(id);
    setTasks((prev) => {
      if (!fresh) return prev.filter((task) => task.id !== id);
      return upsertTask(prev, fresh);
    });
  }, []);

  const handleDelete = useCallback(async (id: string) => {
    await deleteTask(id);
    setTasks((prev) => prev.filter((task) => task.id !== id));
    setSelectedTaskId((current) => (current === id ? null : current));
  }, []);

  const handleSelectTask = useCallback((id: string | null) => {
    setSelectedTaskId(id);
  }, []);

  function renderView() {
    if (!overview) return null;
    switch (view) {
      case "history":
        return (
          <TaskHistoryView
            tasks={tasks}
            selectedTaskId={selectedTaskId}
            onSelect={handleSelectTask}
            onRetry={handleRetry}
            onCancel={handleCancel}
            onDelete={handleDelete}
          />
        );
      case "providers":
        return <ProvidersView onChanged={refreshOverview} />;
      case "settings":
        return <SettingsView overview={overview} onReplay={onReplay} onReset={onReset} onRefresh={refreshOverview} />;
      case "shortcuts":
        return <ShortcutsView overview={overview} onOpenLauncher={handleOpenLauncher} />;
      case "overview":
      default:
        return (
          <OverviewView
            overview={overview}
            tasks={tasks}
            onOpenLauncher={handleOpenLauncher}
            onNavigate={handleNavigate}
            onOpenTask={handleOpenTask}
          />
        );
    }
  }

  if (loading && !overview) {
    return (
      <div
        data-testid="dashboard-loading"
        className="min-h-screen flex flex-col items-center justify-center gap-lg bg-surface-container-lowest text-on-surface font-body"
      >
        <BrandLogo className="h-16 aero-enter-1" />
        <span className="font-body text-body-sm text-on-surface-variant">Loading your dashboard…</span>
      </div>
    );
  }

  if (!overview) {
    return (
      <div className="min-h-screen flex items-center justify-center p-xl bg-surface-container-lowest text-on-surface font-body">
        <div
          role="alert"
          data-testid="dashboard-error"
          className="w-full max-w-md bg-surface-container-lowest border border-outline-variant rounded-md p-xl flex flex-col gap-md shadow-sm"
        >
          <div className="flex items-center gap-sm text-error">
            <MaterialIcon name="error" className="text-[20px]" />
            <h1 className="font-headline text-headline-md text-on-surface">AERO could not load your dashboard</h1>
          </div>
          <p className="font-body text-body-sm text-on-surface-variant text-pretty">
            {loadError ?? "The local backend did not respond."}
          </p>
          <div className="flex justify-end">
            <Button iconLeft="refresh" onClick={() => void loadAll()}>
              Try again
            </Button>
          </div>
        </div>
      </div>
    );
  }

  return (
    <div className="min-h-screen flex bg-surface-container-lowest text-on-surface font-body antialiased">
      {/* Left Sidebar */}
      <aside
        aria-label="Primary Navigation"
        className="w-64 shrink-0 h-screen sticky top-0 bg-surface border-r border-outline-variant p-lg flex flex-col justify-between gap-xl"
      >
        <div className="flex flex-col gap-xl">
          {/* Brand */}
          <div className="flex items-center gap-sm px-sm">
            <img src={logo} alt="AERO" draggable={false} className="h-7 w-auto object-contain rounded-sm" />
            <span data-design-text-token="headline-md" className="font-display text-headline-md text-on-surface">
              AERO
            </span>
          </div>

          {/* Navigation Links */}
          <nav className="flex flex-col gap-xs" aria-label="Dashboard sections">
            {NAV_ITEMS.map((item) => {
              const active = view === item.id;
              return (
                <button
                  key={item.id}
                  type="button"
                  data-testid={`nav-${item.id}`}
                  aria-current={active ? "page" : undefined}
                  onClick={() => handleNavigate(item.id)}
                  className={`flex items-center gap-md px-md py-sm rounded text-left font-body text-label-lg transition-colors duration-state-change cursor-pointer focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-[-2px] focus-visible:outline-primary ${
                    active
                      ? "bg-cloud-tint text-on-cloud-tint"
                      : "text-on-surface-variant hover:bg-surface-container-low hover:text-on-surface"
                  }`}
                >
                  <MaterialIcon name={item.icon} className="text-[18px]" filled={active} />
                  <span data-design-text-token="label-lg">{item.label}</span>
                </button>
              );
            })}
          </nav>
        </div>

        {/* Application Version at Bottom */}
        <div className="px-sm pt-md border-t border-outline-variant flex items-center justify-between gap-sm">
          <span data-design-text-token="label-sm" className="font-mono text-label-sm text-on-surface-variant tabular-nums">
            v{overview.appVersion}
          </span>
          <span data-design-text-token="label-sm" className="font-mono text-label-sm text-on-surface-variant">
            Windows 11
          </span>
        </div>
      </aside>

      {/* Main Dashboard */}
      <main className="flex-1 min-w-0 px-2xl py-2xl flex flex-col gap-xl bg-surface-container-lowest">
        {banner ? (
          <div
            role="alert"
            data-testid="dashboard-banner"
            className="flex items-center gap-sm pl-md pr-sm py-sm rounded-md bg-error-container text-on-error-container border border-error/20"
          >
            <MaterialIcon name="error" className="text-[18px] shrink-0" />
            <span className="font-body text-body-sm text-pretty flex-1">{banner}</span>
            <button
              type="button"
              aria-label="Dismiss message"
              onClick={() => setBanner(null)}
              className="inline-flex items-center justify-center w-7 h-7 rounded hover:bg-white/50 focus-visible:outline focus-visible:outline-2 focus-visible:outline-primary cursor-pointer shrink-0"
            >
              <MaterialIcon name="close" className="text-[18px]" />
            </button>
          </div>
        ) : null}

        <div key={view} data-testid={`view-${view}`} className="aero-screen-forward flex flex-col gap-xl min-w-0">
          {renderView()}
        </div>
      </main>
    </div>
  );
}
