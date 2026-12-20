import { describe, expect, it } from "vitest";
import { compactTitle, greetingForHour, taskStatusBadge, isTaskLive } from "./format";

describe("dashboard formatting", () => {
  it("greets according to the local hour", () => {
    expect(greetingForHour(0)).toBe("Good morning.");
    expect(greetingForHour(11)).toBe("Good morning.");
    expect(greetingForHour(12)).toBe("Good afternoon.");
    expect(greetingForHour(17)).toBe("Good afternoon.");
    expect(greetingForHour(18)).toBe("Good evening.");
    expect(greetingForHour(23)).toBe("Good evening.");
  });

  it("maps every task status to a badge label and variant", () => {
    expect(taskStatusBadge("completed")).toEqual({ label: "Completed", variant: "success" });
    expect(taskStatusBadge("running")).toEqual({ label: "Running", variant: "info" });
    expect(taskStatusBadge("queued")).toEqual({ label: "Queued", variant: "neutral" });
    expect(taskStatusBadge("paused")).toEqual({ label: "Paused", variant: "warning" });
    expect(taskStatusBadge("cancelled")).toEqual({ label: "Cancelled", variant: "neutral" });
    expect(taskStatusBadge("failed")).toEqual({ label: "Failed", variant: "error" });
    expect(isTaskLive("queued")).toBe(true);
    expect(isTaskLive("running")).toBe(true);
    expect(isTaskLive("completed")).toBe(false);
  });

  it("compacts long launcher titles", () => {
    expect(compactTitle("Short task")).toBe("Short task");
    expect(compactTitle("A".repeat(60), 20)).toHaveLength(20);
    expect(compactTitle("A".repeat(60), 20).endsWith("…")).toBe(true);
  });
});
