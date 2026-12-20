import { useMemo, useState } from "react";
import { getProvider } from "../config/providers";
import { Badge } from "../components/Badge";
import { Button } from "../components/Button";
import { MaterialIcon } from "../components/MaterialIcon";
import { errorMessage } from "../lib/bridge";
import { formatTaskTime, isTaskLive, taskStatusBadge } from "../lib/format";
import type { TaskRecord } from "../types/app";

interface TaskHistoryViewProps {
  tasks: TaskRecord[];
  selectedTaskId: string | null;
  onSelect: (id: string | null) => void;
  onRetry: (prompt: string) => Promise<void>;
  onCancel: (id: string) => Promise<void>;
  onDelete: (id: string) => Promise<void>;
}

type Filter = "all" | "active" | "completed" | "failed" | "cancelled";

const FILTERS: { id: Filter; label: string }[] = [
  { id: "all", label: "All" },
  { id: "active", label: "Active" },
  { id: "completed", label: "Completed" },
  { id: "failed", label: "Failed" },
  { id: "cancelled", label: "Cancelled" },
];

function matchesFilter(task: TaskRecord, filter: Filter): boolean {
  if (filter === "all") return true;
  if (filter === "active") return isTaskLive(task.status);
  return task.status === filter;
}

/** Full task history with filters, search, live progress and a detail panel. */
export function TaskHistoryView({ tasks, selectedTaskId, onSelect, onRetry, onCancel, onDelete }: TaskHistoryViewProps) {
  const [filter, setFilter] = useState<Filter>("all");
  const [query, setQuery] = useState("");
  const [busyAction, setBusyAction] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);

  const selected = selectedTaskId ? tasks.find((task) => task.id === selectedTaskId) ?? null : null;

  const counts = useMemo(() => {
    const base: Record<Filter, number> = { all: tasks.length, active: 0, completed: 0, failed: 0, cancelled: 0 };
    for (const task of tasks) {
      if (isTaskLive(task.status)) base.active += 1;
      else if (task.status in base) base[task.status as Filter] += 1;
    }
    return base;
  }, [tasks]);

  const visible = useMemo(() => {
    const needle = query.trim().toLowerCase();
    return tasks.filter((task) => {
      if (!matchesFilter(task, filter)) return false;
      if (!needle) return true;
      return task.title.toLowerCase().includes(needle) || task.prompt.toLowerCase().includes(needle);
    });
  }, [tasks, filter, query]);

  async function runAction(actionId: string, action: () => Promise<void>) {
    if (busyAction) return;
    setBusyAction(actionId);
    setActionError(null);
    try {
      await action();
    } catch (error) {
      setActionError(errorMessage(error));
    } finally {
      setBusyAction(null);
    }
  }

  function handleSelect(id: string) {
    setActionError(null);
    onSelect(id);
  }

  return (
    <>
      <header className="flex flex-wrap items-end justify-between gap-md">
        <div className="flex flex-col gap-xs">
          <h1
            className="font-display text-display-lg-mobile md:text-display-lg text-on-surface text-balance"
            data-design-text-token="display-lg"
          >
            Task History.
          </h1>
          <p className="font-body text-body-md text-on-surface-variant text-pretty" data-design-text-token="body-md">
            Every request you have given AERO, saved in local SQLite with its status and result.
          </p>
        </div>
      </header>

      <div className="grid grid-cols-1 lg:grid-cols-12 gap-lg items-start">
        {/* Task list */}
        <section aria-label="Tasks" className="lg:col-span-7 flex flex-col gap-md min-w-0">
          <div className="flex flex-col gap-md">
            <div className="relative flex items-center">
              <MaterialIcon name="search" className="absolute left-md text-[18px] text-on-surface-variant pointer-events-none" />
              <input
                type="search"
                value={query}
                onChange={(event) => setQuery(event.target.value)}
                placeholder="Search tasks…"
                aria-label="Search tasks"
                className="w-full pl-[40px] pr-md py-sm rounded bg-surface-container-lowest border border-outline-strong text-on-surface placeholder:text-on-surface-variant font-body text-body-sm focus:outline-none focus:border-primary focus:ring-2 focus:ring-cloud-tint"
              />
            </div>
            <div className="flex flex-wrap items-center gap-xs" role="group" aria-label="Filter tasks by status">
              {FILTERS.map((item) => {
                const active = filter === item.id;
                return (
                  <button
                    key={item.id}
                    type="button"
                    aria-pressed={active}
                    onClick={() => setFilter(item.id)}
                    className={`inline-flex items-center gap-xs px-md py-xs rounded-full font-mono text-label-sm transition-colors duration-state-change cursor-pointer focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary ${
                      active
                        ? "bg-cloud-tint text-on-cloud-tint"
                        : "bg-surface-container-lowest border border-outline-variant text-on-surface-variant hover:bg-surface-container-low hover:text-on-surface"
                    }`}
                  >
                    {item.label}
                    <span className="tabular-nums opacity-70">{counts[item.id]}</span>
                  </button>
                );
              })}
            </div>
          </div>

          <div className="bg-surface-container-lowest border border-outline-variant rounded-md divide-y divide-outline-variant">
            {visible.length === 0 ? (
              <div className="p-2xl flex flex-col items-center text-center gap-sm">
                <div className="w-10 h-10 rounded bg-surface border border-outline-variant flex items-center justify-center text-primary">
                  <MaterialIcon name={tasks.length === 0 ? "history" : "search"} className="text-[20px]" />
                </div>
                <h2 className="font-body text-title-md text-on-surface" data-design-text-token="title-md">
                  {tasks.length === 0 ? "No tasks yet" : "No matching tasks"}
                </h2>
                <p className="font-body text-body-sm text-on-surface-variant text-pretty max-w-sm" data-design-text-token="body-sm">
                  {tasks.length === 0
                    ? "Open the AERO launcher with Ctrl + Space and type or say a task. It will show up here with live progress and its result."
                    : "Try a different search or status filter."}
                </p>
                {(filter !== "all" || query) && tasks.length > 0 ? (
                  <Button
                    variant="outline"
                    onClick={() => {
                      setFilter("all");
                      setQuery("");
                    }}
                  >
                    Clear filters
                  </Button>
                ) : null}
              </div>
            ) : (
              visible.map((task) => {
                const badge = taskStatusBadge(task.status);
                const selectedRow = task.id === selectedTaskId;
                return (
                  <button
                    key={task.id}
                    type="button"
                    data-testid={`history-task-${task.id}`}
                    aria-current={selectedRow ? "true" : undefined}
                    onClick={() => handleSelect(task.id)}
                    className={`w-full text-left p-md flex flex-wrap items-center justify-between gap-md transition-colors duration-state-change cursor-pointer focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-[-2px] focus-visible:outline-primary ${
                      selectedRow ? "bg-cloud-tint/50" : "hover:bg-surface"
                    }`}
                  >
                    <div className="flex flex-col gap-xs min-w-0 flex-1">
                      <span className="font-body text-title-md text-on-surface break-words" data-design-text-token="title-md">
                        {task.title}
                      </span>
                      <span className="font-body text-body-sm text-on-surface-variant line-clamp-2 break-words" data-design-text-token="body-sm">
                        {task.summary || task.stage || "Working…"}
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
        </section>

        {/* Detail panel */}
        <aside aria-label="Task details" className="lg:col-span-5 min-w-0 lg:sticky lg:top-2xl">
          {selected ? (
            <TaskDetail
              task={selected}
              busyAction={busyAction}
              actionError={actionError}
              onRetry={() => runAction("retry", () => onRetry(selected.prompt))}
              onCancel={() => runAction("cancel", () => onCancel(selected.id))}
              onDelete={() => runAction("delete", () => onDelete(selected.id))}
            />
          ) : (
            <div className="bg-surface-container-lowest border border-outline-variant rounded-md p-xl flex flex-col items-center text-center gap-sm">
              <div className="w-10 h-10 rounded bg-surface border border-outline-variant flex items-center justify-center text-primary">
                <MaterialIcon name="description" className="text-[20px]" />
              </div>
              <h2 className="font-body text-title-md text-on-surface" data-design-text-token="title-md">
                Select a task
              </h2>
              <p className="font-body text-body-sm text-on-surface-variant text-pretty max-w-xs" data-design-text-token="body-sm">
                Choose a task from the list to see the full request, the live progress and AERO&apos;s complete result.
              </p>
            </div>
          )}
        </aside>
      </div>
    </>
  );
}

interface TaskDetailProps {
  task: TaskRecord;
  busyAction: string | null;
  actionError: string | null;
  onRetry: () => void;
  onCancel: () => void;
  onDelete: () => void;
}

function TaskDetail({ task, busyAction, actionError, onRetry, onCancel, onDelete }: TaskDetailProps) {
  const badge = taskStatusBadge(task.status);
  const live = isTaskLive(task.status);
  const providerName = task.provider ? getProvider(task.provider).name : null;
  const working = busyAction !== null;

  return (
    <section
      data-testid="task-detail"
      className="bg-surface-container-lowest border border-outline-variant rounded-md p-xl flex flex-col gap-lg"
    >
      <div className="flex flex-col gap-sm">
        <div className="flex flex-wrap items-center justify-between gap-sm">
          <Badge variant={badge.variant}>{badge.label}</Badge>
          <span className="font-mono text-label-sm text-on-surface-variant tabular-nums">{formatTaskTime(task.createdAt)}</span>
        </div>
        <h2 className="font-headline text-headline-md text-on-surface break-words" data-design-text-token="headline-md">
          {task.title}
        </h2>
        {providerName ? (
          <div className="flex items-center gap-xs text-on-surface-variant">
            <MaterialIcon name="neurology" className="text-[16px]" />
            <span className="font-mono text-label-sm break-all">
              {providerName}
              {task.model ? ` · ${task.model}` : ""}
            </span>
          </div>
        ) : null}
      </div>

      <div className="flex flex-col gap-xs">
        <h3 className="font-body text-label-lg text-on-surface" data-design-text-token="label-lg">
          Request
        </h3>
        <p className="font-body text-body-sm text-on-surface whitespace-pre-wrap break-words bg-surface border border-outline-variant rounded p-md max-h-40 overflow-y-auto">
          {task.prompt}
        </p>
      </div>

      {live ? (
        <div
          role="status"
          aria-live="polite"
          className="flex items-start gap-md bg-cloud-tint/60 border border-baby-sky rounded-md p-md"
        >
          <MaterialIcon name="sync" className="text-[18px] text-primary shrink-0 aero-spin" />
          <div className="flex flex-col gap-xs min-w-0">
            <span className="font-body text-label-lg text-on-surface" data-design-text-token="label-lg">
              {task.stage || "Working…"}
            </span>
            <span className="font-body text-body-sm text-on-surface-variant break-words">
              {task.summary || "AERO is working on your request."}
            </span>
          </div>
        </div>
      ) : null}

      {task.status === "completed" ? (
        <div className="flex flex-col gap-xs">
          <h3 className="font-body text-label-lg text-on-surface" data-design-text-token="label-lg">
            Result
          </h3>
          <p
            data-testid="task-result"
            className="font-body text-body-md text-on-surface whitespace-pre-wrap break-words bg-surface border border-outline-variant rounded p-md max-h-[340px] overflow-y-auto"
          >
            {task.result}
          </p>
        </div>
      ) : null}

      {task.status === "failed" ? (
        <div
          role="alert"
          className="flex items-start gap-md bg-error-container border border-error/20 rounded-md p-md text-on-error-container"
        >
          <MaterialIcon name="error" className="text-[18px] shrink-0 mt-0.5" />
          <div className="flex flex-col gap-xs min-w-0">
            <span className="font-body text-label-lg">AERO couldn&apos;t finish this task</span>
            <span className="font-body text-body-sm break-words">{task.error ?? task.summary}</span>
          </div>
        </div>
      ) : null}

      {task.status === "cancelled" ? (
        <div className="flex items-start gap-md bg-surface-container border border-outline-variant rounded-md p-md text-on-surface-variant">
          <MaterialIcon name="stop_circle" className="text-[18px] shrink-0 mt-0.5" />
          <div className="flex flex-col gap-xs min-w-0">
            <span className="font-body text-label-lg text-on-surface">Task stopped</span>
            <span className="font-body text-body-sm">
              You stopped this task before it produced a result. Retry it whenever you are ready.
            </span>
          </div>
        </div>
      ) : null}

      <div className="flex flex-col gap-xs pt-xs border-t border-outline-variant">
        <span className="font-mono text-label-sm text-on-surface-variant pt-md tabular-nums">
          Created {formatTaskTime(task.createdAt)}
          {task.completedAt ? ` · Finished ${formatTaskTime(task.completedAt)}` : ""}
        </span>

        {actionError ? (
          <p role="alert" className="font-body text-body-sm text-error text-pretty">
            {actionError}
          </p>
        ) : null}

        <div className="flex flex-wrap items-center gap-sm pt-xs">
          {live ? (
            <Button
              variant="danger"
              iconLeft="stop_circle"
              loading={busyAction === "cancel"}
              disabled={working}
              onClick={onCancel}
              data-testid="detail-stop-button"
            >
              {busyAction === "cancel" ? "Stopping…" : "Stop task"}
            </Button>
          ) : (
            <>
              <Button
                variant="secondary"
                iconLeft="refresh"
                loading={busyAction === "retry"}
                disabled={working}
                onClick={onRetry}
                data-testid="detail-retry-button"
              >
                {busyAction === "retry" ? "Starting…" : "Retry task"}
              </Button>
              <Button
                variant="danger"
                iconLeft="delete"
                loading={busyAction === "delete"}
                disabled={working}
                onClick={onDelete}
                data-testid="detail-delete-button"
              >
                {busyAction === "delete" ? "Deleting…" : "Delete"}
              </Button>
            </>
          )}
        </div>
      </div>
    </section>
  );
}
