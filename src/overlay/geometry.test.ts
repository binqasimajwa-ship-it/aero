import { describe, expect, it } from "vitest";
import { placeBubble, toPixels } from "./geometry";

const view = { width: 1920, height: 1080 };
const bubble = { width: 240, height: 40 };

describe("overlay geometry", () => {
  it("places the bubble below and to the right of the cursor in open space", () => {
    const placement = placeBubble({ x: 800, y: 400 }, bubble, view);
    expect(placement.side).toBe("below");
    expect(placement.left).toBe(816);
    expect(placement.top).toBe(442);
    expect(placement.tailX).toBeGreaterThanOrEqual(18);
    expect(placement.tailX).toBeLessThanOrEqual(240 - 18);
  });

  it("flips the bubble above the cursor near the bottom edge", () => {
    const placement = placeBubble({ x: 800, y: 1050 }, bubble, view);
    expect(placement.side).toBe("above");
    expect(placement.top).toBe(1050 - 40 - 12);
    expect(placement.top + bubble.height).toBeLessThanOrEqual(view.height - 12);
  });

  it("keeps the bubble inside the right and left edges and the tail on the cursor", () => {
    const right = placeBubble({ x: 1900, y: 400 }, bubble, view);
    expect(right.left).toBe(1920 - 240 - 12);
    // The tail stays on the bubble even when the cursor is far to its right.
    expect(right.tailX).toBe(240 - 18);

    const left = placeBubble({ x: 2, y: 400 }, bubble, view);
    expect(left.left).toBe(18);
    // Tail is clamped to stay within the bubble's rounded corners.
    expect(left.tailX).toBe(18);
  });

  it("never pushes the bubble off the top when there is no room above or below", () => {
    const tiny = { width: 300, height: 120 };
    const placement = placeBubble({ x: 100, y: 60 }, { width: 240, height: 100 }, tiny);
    expect(placement.top).toBeGreaterThanOrEqual(12);
    expect(placement.left).toBeGreaterThanOrEqual(12);
  });

  it("maps virtual-desktop fractions to viewport pixels and clamps them", () => {
    expect(toPixels(0.5, 0.25, view)).toEqual({ x: 960, y: 270 });
    expect(toPixels(-1, 2, view)).toEqual({ x: 0, y: 1080 });
    // Multi-monitor: the right half of a 3840-wide virtual desktop.
    expect(toPixels(0.75, 0.5, { width: 3840, height: 1080 })).toEqual({ x: 2880, y: 540 });
  });
});
