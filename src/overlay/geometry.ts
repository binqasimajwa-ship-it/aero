/**
 * Pure layout helpers for the desktop overlay: where the thought bubble sits
 * relative to the ghost cursor, and how virtual-desktop fractions become
 * viewport pixels. Kept free of React and DOM so they can be unit tested.
 */

export interface Point {
  x: number;
  y: number;
}

export interface Size {
  width: number;
  height: number;
}

export interface BubblePlacement {
  left: number;
  top: number;
  side: "below" | "above";
  /** Horizontal centre of the bubble's tail, in bubble-local pixels. */
  tailX: number;
}

/** Distance the bubble keeps from the monitor edges. */
export const VIEW_MARGIN = 12;
/** Vertical gap between the cursor hotspot and the bubble. */
const CURSOR_GAP = 12;
/** The bubble starts a little to the right of the arrow's tip, clear of the arrow. */
const CURSOR_OFFSET_X = 16;
const ARROW_HEIGHT = 30;

export function clamp(value: number, min: number, max: number): number {
  if (max < min) return min;
  return Math.min(Math.max(value, min), max);
}

/** Converts a virtual-desktop fraction (0..1) into viewport pixels. */
export function toPixels(x: number, y: number, view: Size): Point {
  return { x: clamp(x, 0, 1) * view.width, y: clamp(y, 0, 1) * view.height };
}

/**
 * Places the bubble under the ghost cursor, flipping above it near the bottom
 * edge and sliding inward near the left/right edges so it is always readable.
 */
export function placeBubble(arrow: Point, bubble: Size, view: Size): BubblePlacement {
  const belowTop = arrow.y + ARROW_HEIGHT + CURSOR_GAP;
  const aboveTop = arrow.y - bubble.height - CURSOR_GAP;
  const fitsBelow = belowTop + bubble.height <= view.height - VIEW_MARGIN;
  const fitsAbove = aboveTop >= VIEW_MARGIN;
  const side: "below" | "above" = !fitsBelow && fitsAbove ? "above" : "below";

  const maxTop = Math.max(VIEW_MARGIN, view.height - bubble.height - VIEW_MARGIN);
  const maxLeft = Math.max(VIEW_MARGIN, view.width - bubble.width - VIEW_MARGIN);
  const top = clamp(side === "below" ? belowTop : aboveTop, VIEW_MARGIN, maxTop);
  const left = clamp(arrow.x + CURSOR_OFFSET_X, VIEW_MARGIN, maxLeft);

  // The tail points back at the cursor hotspot. With the arrow tip at the
  // cursor, its body lies to the right, so nudge the tail slightly right too.
  const tailPadding = Math.min(18, bubble.width / 2 - 2);
  const tailX = clamp(arrow.x + 7 - left, tailPadding, Math.max(tailPadding, bubble.width - tailPadding));

  return { left, top, side, tailX };
}
