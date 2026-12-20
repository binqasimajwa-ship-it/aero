import type { TaskRecord } from "../types/app";

/** "Good morning." / "Good afternoon." / "Good evening." for the dashboard header. */
export function greetingForHour(hour: number): string {
  if (hour < 12) return "Good morning.";
  if (hour < 18) return "Good afternoon.";
  return "Good evening.";
}

function sameLocalDay(a: Date, b: Date): boolean {
  return a.getFullYear() === b.getFullYear() && a.getMonth() === b.getMonth() && a.getDate() === b.getDate();
}

/** Formats an ISO timestamp like Stitch: "Today, 7:42 PM", "Yesterday, 6:30 PM", "Dec 18, 6:30 PM". */
export function formatTaskTime(iso: string, now: Date = new Date()): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return "";
  const time = new Intl.DateTimeFormat("en-US", { hour: "numeric", minute: "2-digit" }).format(date);
  if (sameLocalDay(date, now)) return `Today, ${time}`;
  const yesterday = new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1);
  if (sameLocalDay(date, yesterday)) return `Yesterday, ${time}`;
  const options: Intl.DateTimeFormatOptions = { month: "short", day: "numeric" };
  if (date.getFullYear() !== now.getFullYear()) options.year = "numeric";
  const day = new Intl.DateTimeFormat("en-US", options).format(date);
  return `${day}, ${time}`;
}

export type TaskBadgeVariant = "success" | "info" | "neutral" | "warning" | "error";

/** Presentation mapping for every task state emitted by the Rust task runner. */
export function taskStatusBadge(status: TaskRecord["status"]): { label: string; variant: TaskBadgeVariant } {
  switch (status) {
    case "completed":
      return { label: "Completed", variant: "success" };
    case "running":
      return { label: "Running", variant: "info" };
    case "queued":
      return { label: "Queued", variant: "neutral" };
    case "paused":
      return { label: "Paused", variant: "warning" };
    case "cancelled":
      return { label: "Cancelled", variant: "neutral" };
    case "failed":
      return { label: "Failed", variant: "error" };
    default:
      return { label: "Unknown", variant: "neutral" };
  }
}

export function isTaskLive(status: TaskRecord["status"]): boolean {
  return status === "queued" || status === "running";
}

/** Compact title for the launcher's executing panel. */
export function compactTitle(title: string, max = 42): string {
  const trimmed = title.trim();
  if (trimmed.length <= max) return trimmed;
  return `${trimmed.slice(0, max - 1).trimEnd()}…`;
}
