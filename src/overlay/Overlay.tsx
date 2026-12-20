import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { getOverlaySnapshot, IS_DESKTOP, subscribe } from "../lib/bridge";
import type { OverlayCursorEvent, OverlaySnapshot } from "../types/app";
import { placeBubble, toPixels, type Point } from "./geometry";

const INACTIVE: OverlaySnapshot = {
  active: false,
  phase: "thinking",
  thought: "",
  tone: "active",
  cursorX: null,
  cursorY: null,
  monitors: [],
};

const FALLBACK_MONITOR = [{ left: 0, top: 0, right: 1, bottom: 1 }];

function viewportSize() {
  return { width: window.innerWidth, height: window.innerHeight };
}

/** Small tick drawn before a completed task's sentence. */
function DoneTick() {
  return (
    <svg className="overlay-tick" width="14" height="14" viewBox="0 0 14 14" fill="none" aria-hidden="true">
      <circle cx="7" cy="7" r="6.2" fill="rgba(126, 212, 253, 0.2)" stroke="#7ED4FD" strokeWidth="1.3" />
      <path d="M4.2 7.2 L6.2 9.1 L9.8 5" stroke="#DFF6FF" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  );
}

/**
 * The desktop presence overlay: screen-edge glow, AERO's ghost cursor and the
 * model's thought bubble. Rendered only in the transparent, click-through
 * `overlay` window; Rust drives it through `overlay://state` and
 * `overlay://cursor` events.
 */
export function Overlay() {
  const [snapshot, setSnapshot] = useState<OverlaySnapshot>(INACTIVE);
  const [viewport, setViewport] = useState(viewportSize);
  const [arrow, setArrow] = useState<Point>({ x: 0, y: 0 });
  const [pulse, setPulse] = useState(0);
  const [bubbleSize, setBubbleSize] = useState({ width: 200, height: 40 });

  const snapshotRef = useRef<OverlaySnapshot>(INACTIVE);
  const target = useRef<Point>({ x: 0, y: 0 });
  const current = useRef<Point>({ x: 0, y: 0 });
  const pulsePending = useRef(false);
  const bubbleRef = useRef<HTMLDivElement>(null);

  /** Applies a new snapshot, snapping the ghost cursor into place when a task begins. */
  const applySnapshot = useCallback((next: OverlaySnapshot) => {
    const previous = snapshotRef.current;
    snapshotRef.current = next;
    setSnapshot(next);
    if (next.active && !previous.active) {
      const start =
        next.cursorX != null && next.cursorY != null
          ? toPixels(next.cursorX, next.cursorY, viewportSize())
          : { x: window.innerWidth * 0.5, y: window.innerHeight * 0.5 };
      target.current = start;
      current.current = { ...start };
      pulsePending.current = false;
      setArrow({ ...start });
    } else if (!next.active) {
      pulsePending.current = false;
    }
  }, []);

  const handleCursor = useCallback((event: OverlayCursorEvent) => {
    if (!snapshotRef.current.active) return;
    target.current = toPixels(event.x, event.y, viewportSize());
    if (event.pulse) pulsePending.current = true;
  }, []);

  /* Subscribe to overlay events and sync the current state on mount. */
  useEffect(() => {
    if (!IS_DESKTOP) return;
    let disposed = false;
    const unsubscribers: Array<() => void> = [];
    (async () => {
      try {
        const list = await Promise.all([
          subscribe<OverlaySnapshot>("overlay://state", (payload) => {
            if (!disposed) applySnapshot(payload);
          }),
          subscribe<OverlayCursorEvent>("overlay://cursor", (payload) => {
            if (!disposed) handleCursor(payload);
          }),
        ]);
        if (disposed) list.forEach((unsubscribe) => unsubscribe());
        else unsubscribers.push(...list);
      } catch (error) {
        console.error("[aero] could not subscribe to overlay events", error);
      }
      try {
        const initial = await getOverlaySnapshot();
        if (!disposed && initial.active) applySnapshot(initial);
      } catch (error) {
        console.error("[aero] could not read the initial overlay state", error);
      }
    })();
    return () => {
      disposed = true;
      unsubscribers.forEach((unsubscribe) => unsubscribe());
    };
  }, [applySnapshot, handleCursor]);

  /* Keep the layout in sync when Windows changes the display configuration. */
  useEffect(() => {
    const onResize = () => setViewport(viewportSize());
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);

  /* Glide the ghost cursor toward its target and play the click ripple once
     it actually arrives, so the visual matches the real action. */
  useEffect(() => {
    if (!snapshot.active) return;
    let frame = 0;
    const tick = () => {
      const position = current.current;
      const goal = target.current;
      const dx = goal.x - position.x;
      const dy = goal.y - position.y;
      if (Math.abs(dx) < 0.5 && Math.abs(dy) < 0.5) {
        if (position.x !== goal.x || position.y !== goal.y) {
          position.x = goal.x;
          position.y = goal.y;
          setArrow({ x: position.x, y: position.y });
        }
        if (pulsePending.current) {
          pulsePending.current = false;
          setPulse((count) => count + 1);
        }
      } else {
        position.x += dx * 0.3;
        position.y += dy * 0.3;
        setArrow({ x: position.x, y: position.y });
      }
      frame = requestAnimationFrame(tick);
    };
    frame = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(frame);
  }, [snapshot.active]);

  /* Measure the bubble so placement can flip it and clamp it on screen. */
  useLayoutEffect(() => {
    if (!snapshot.active) return;
    const node = bubbleRef.current;
    if (!node) return;
    const rect = node.getBoundingClientRect();
    if (rect.width === 0 && rect.height === 0) return;
    setBubbleSize((previous) =>
      Math.abs(previous.width - rect.width) < 0.5 && Math.abs(previous.height - rect.height) < 0.5
        ? previous
        : { width: rect.width, height: rect.height },
    );
  }, [snapshot.active, snapshot.thought, snapshot.phase, viewport.width, viewport.height]);

  if (!snapshot.active) return null;

  const placement = placeBubble(arrow, bubbleSize, viewport);
  const monitors = snapshot.monitors.length > 0 ? snapshot.monitors : FALLBACK_MONITOR;
  const bubbleKind = snapshot.phase === "done" ? "done" : snapshot.phase === "error" ? "error" : "thought";
  const showDots = snapshot.phase === "thinking";

  return (
    <div className={`overlay-root overlay-tone-${snapshot.tone}`} data-phase={snapshot.phase} aria-hidden="true">
      {monitors.map((monitor, index) => (
        <div
          key={index}
          className="overlay-glow"
          style={{
            left: monitor.left * viewport.width,
            top: monitor.top * viewport.height,
            width: (monitor.right - monitor.left) * viewport.width,
            height: (monitor.bottom - monitor.top) * viewport.height,
          }}
        />
      ))}

      <div className="overlay-cursor" style={{ transform: `translate3d(${arrow.x}px, ${arrow.y}px, 0)` }}>
        <span className="overlay-cursor-halo" />
        <svg className="overlay-arrow" width="26" height="32" viewBox="0 0 24 30" fill="none" aria-hidden="true">
          <defs>
            <linearGradient id="aeroArrowFill" x1="4" y1="3" x2="18" y2="27" gradientUnits="userSpaceOnUse">
              <stop offset="0" stopColor="#FFFFFF" />
              <stop offset="0.58" stopColor="#F3FBFF" />
              <stop offset="1" stopColor="#B9E8FF" />
            </linearGradient>
            <linearGradient id="aeroArrowStroke" x1="4" y1="2" x2="19" y2="28" gradientUnits="userSpaceOnUse">
              <stop offset="0" stopColor="#007BB9" />
              <stop offset="1" stopColor="#003E60" />
            </linearGradient>
          </defs>
          <path
            d="M4.3 2.2 C3.5 1.6 2.5 2.2 2.5 3.2 L2.5 21.4 C2.5 22.4 3.7 22.9 4.5 22.2 L8.7 18.2 L12.3 26.5 C12.7 27.4 13.8 27.8 14.7 27.4 L16.5 26.6 C17.4 26.2 17.8 25.1 17.4 24.2 L14.1 16.8 L20.3 16.3 C21.3 16.2 21.8 15 21.1 14.3 Z"
            fill="url(#aeroArrowFill)"
            stroke="url(#aeroArrowStroke)"
            strokeWidth="1.5"
            strokeLinejoin="round"
            strokeLinecap="round"
          />
        </svg>
        {pulse > 0 ? <span key={pulse} className="overlay-ripple" /> : null}
      </div>

      <div
        key={`${snapshot.phase}:${snapshot.thought}`}
        ref={bubbleRef}
        className="overlay-bubble"
        data-side={placement.side}
        data-kind={bubbleKind}
        style={{ left: placement.left, top: placement.top }}
      >
        <span className="overlay-bubble-tail" style={{ left: placement.tailX - 5 }} />
        {snapshot.phase === "done" ? <DoneTick /> : null}
        {snapshot.thought.trim() ? <span className="overlay-thought">{snapshot.thought}</span> : null}
        {showDots ? (
          <span className="overlay-dots">
            <i />
            <i />
            <i />
          </span>
        ) : null}
      </div>
    </div>
  );
}
