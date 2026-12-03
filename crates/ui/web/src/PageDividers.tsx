import { useEffect, useRef, useState, type PointerEvent } from "react";
import { send, type PageCards, type PageDivider } from "./bridge";

/** Which way a divider moves: across, up and down, or (device mode's corner) both. */
function axisOf(key: PageDivider): "x" | "y" | "both" {
  if (key.kind !== "device") return key.row ? "x" : "y";
  return key.edge === "right" ? "x" : key.edge === "bottom" ? "y" : "both";
}

/**
 * The dividers in the gaps between the pages on Linux, where the frame shows
 * this page (`page_dividers` in splitui.rs), doing what the native ones do on
 * macOS and Windows: drag to resize, double-click to even out a split or give
 * docked DevTools their first size. A short line shows in the middle while
 * hovered, a longer one in brass while dragged; device mode's handles show
 * theirs faintly all the time, so that they can be found. Laid out in window
 * points (`zoom` taken out, as for the shadows). The pointer is measured in
 * the page area, which this page fills: under Wayland no window knows where
 * it is on the screen.
 */
export function PageDividers({ at, zoom }: { at: PageCards; zoom: number }) {
  // The drag under way: its pointer and divider (named as the app names it).
  const drag = useRef<{ pointer: number; key: PageDivider } | null>(null);
  const [dragging, setDragging] = useState<string | null>(null);
  // One move per frame: each one lays out the pages.
  const frame = useRef(0);
  const latest = useRef<{ x: number; y: number } | null>(null);
  useEffect(() => () => cancelAnimationFrame(frame.current), []);

  // Window points per CSS pixel of this page.
  const scale = at.width / window.innerWidth;
  const sendMove = () => {
    cancelAnimationFrame(frame.current);
    frame.current = 0;
    const [now, to] = [drag.current, latest.current];
    latest.current = null;
    if (now && to) send({ cmd: "page_divider", key: now.key, drag: { action: "move", ...to } });
  };
  // Let go: the last place first, then the end (the app keeps the sizes).
  const end = (e: PointerEvent) => {
    const ended = drag.current;
    if (ended?.pointer !== e.pointerId) return;
    sendMove();
    drag.current = null;
    setDragging(null);
    send({ cmd: "page_divider", key: ended.key, drag: { action: "release" } });
  };

  return (
    <div className="page-dividers" style={{ zoom: 1 / zoom }}>
      {at.dividers.map(({ at: [x, y, width, height], key }) => {
        const name = JSON.stringify(key);
        return (
          <div
            key={name}
            style={{ left: x, top: y, width, height }}
            data-axis={axisOf(key)}
            data-handle={key.kind === "device" || undefined}
            data-dragging={dragging === name || undefined}
            role="separator"
            aria-orientation={axisOf(key) === "y" ? "horizontal" : "vertical"}
            onPointerDown={(e) => {
              if (e.button !== 0 || drag.current) return;
              e.preventDefault();
              e.currentTarget.setPointerCapture(e.pointerId);
              drag.current = { pointer: e.pointerId, key };
              setDragging(name);
            }}
            onPointerMove={(e) => {
              if (drag.current?.pointer !== e.pointerId) return;
              latest.current = { x: Math.round(e.clientX * scale), y: Math.round(e.clientY * scale) };
              frame.current ||= requestAnimationFrame(sendMove);
            }}
            onPointerUp={end}
            onPointerCancel={end}
            onDoubleClick={() => send({ cmd: "page_divider", key, drag: { action: "equalize" } })}
          />
        );
      })}
    </div>
  );
}
