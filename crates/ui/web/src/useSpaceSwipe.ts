import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";

/** Horizontal travel (px of wheel delta) that switches a space. */
const THRESHOLD = 60;
/** Travel (px) after which a gesture counts as horizontal or vertical. */
const AXIS_LOCK = 8;
/**
 * A pause in wheel events this long ends a gesture too. Without gesture
 * phases from the system (Windows, Linux, a plain mouse wheel) Chromium
 * starts the next gesture only 500 ms after the last event.
 */
const IDLE_MS = 160;
/** How long a swipe that switched waits for the new space before the list springs back. */
const SWITCH_WAIT_MS = 1000;

/**
 * One scroll gesture on the sidebar, from where the fingers start. `run`:
 * sideways travel of the latest events in a row that went more sideways than
 * up or down.
 */
type Gesture = { x: number; y: number; run: number; axis?: "x" | "y"; done?: boolean };

const fresh = (): Gesture => ({ x: 0, y: 0, run: 0 });

/**
 * Two-finger horizontal swipe on the sidebar (`ref` goes on its root)
 * switches spaces, one per gesture. The first few pixels decide the axis: a
 * vertical gesture scrolls the list.
 *
 * Where a gesture begins: after a pause in wheel events (`IDLE_MS`), or at the
 * next event Chromium makes cancelable. Only the first wheel event of a scroll
 * gesture is, and only a listener that is not passive sees that. But such a
 * listener makes every scroll over the sidebar wait for this page before it
 * starts: while the page renders a state update, the list stands still and
 * then jumps. So the listener is passive, except from the moment a gesture
 * turns out to be a swipe until its events (momentum too) stop: a swipe during
 * the last one's momentum counts at once, and scrolling the list never waits.
 * A swipe during a vertical gesture's momentum shows as sideways travel that
 * keeps up for `AXIS_LOCK` px.
 *
 * `offset`: the list of space `spaceId` goes along a little while swiping.
 * After a switch it stays there until the new space's list replaces it (or
 * springs back if none comes, with a single space); after a swipe that did
 * not switch it springs back. `direction`: where the swipe that just switched
 * went, so the new space slides in from that side.
 */
export function useSpaceSwipe(spaceId: string, onSwipe: (direction: 1 | -1) => void) {
  const [nudge, setNudge] = useState<{ space: string; x: number; direction?: 1 | -1 } | null>(null);
  // The listener lives as long as the sidebar root and reads these from the latest render.
  const latest = useRef({ spaceId, onSwipe });
  useLayoutEffect(() => {
    latest.current = { spaceId, onSwipe };
  });

  const ref = useCallback((el: HTMLElement | null) => {
    if (!el) return;
    let gesture = fresh();
    let idle = 0;
    let passive = true;
    const setPassive = (next: boolean) => {
      if (next === passive) return;
      passive = next;
      el.removeEventListener("wheel", onWheel);
      el.addEventListener("wheel", onWheel, { passive });
    };

    function onWheel(e: WheelEvent) {
      if (e.cancelable) gesture = fresh();
      window.clearTimeout(idle);
      idle = window.setTimeout(() => {
        gesture = fresh();
        setPassive(true);
        setNudge((n) => (n?.direction ? n : null));
      }, IDLE_MS);
      let g = gesture;
      if (g.axis === "y") {
        g.run = Math.abs(e.deltaX) > Math.abs(e.deltaY) ? g.run + e.deltaX : 0;
        if (Math.abs(g.run) < AXIS_LOCK) return;
        g = gesture = { ...fresh(), x: g.run };
      } else {
        g.x += e.deltaX;
        g.y += e.deltaY;
      }
      if (!g.axis) {
        if (Math.max(Math.abs(g.x), Math.abs(g.y)) < AXIS_LOCK) return;
        g.axis = Math.abs(g.x) > Math.abs(g.y) ? "x" : "y";
        setPassive(g.axis === "y");
      }
      if (g.axis === "y" || g.done) return;
      const { spaceId, onSwipe } = latest.current;
      if (Math.abs(g.x) < THRESHOLD) {
        setNudge({ space: spaceId, x: -g.x / 3 });
        return;
      }
      g.done = true;
      const direction = g.x > 0 ? 1 : -1;
      setNudge((n) => ({ space: spaceId, x: n?.x ?? 0, direction }));
      onSwipe(direction);
    }

    el.addEventListener("wheel", onWheel, { passive });
    return () => {
      window.clearTimeout(idle);
      el.removeEventListener("wheel", onWheel);
    };
  }, []);

  // A swipe that switched: the new space takes over from its list, else it springs back after a while.
  useEffect(() => setNudge(null), [spaceId]);
  useEffect(() => {
    if (!nudge?.direction) return;
    const timer = window.setTimeout(() => setNudge(null), SWITCH_WAIT_MS);
    return () => window.clearTimeout(timer);
  }, [nudge]);

  return { ref, offset: nudge?.space === spaceId ? nudge.x : 0, direction: nudge?.direction };
}
