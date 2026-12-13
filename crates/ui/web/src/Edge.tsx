import { useEffect, useLayoutEffect, useRef } from "react";
import { send } from "./bridge";

/** After the window shows, how long the pointer it reports counts as resting there (ms). */
const SETTLE = 300;
/** At most one arrival per this many ms while the pointer moves over the strip. */
const AGAIN = 400;
/** `magnetite://ui/edge?top`: this page is the strip along the window's top edge, for the top bar that hides itself. */
const TOP = new URLSearchParams(location.search).has("top");

/**
 * The window's edge on the sidebar's side while the sidebar is hidden, under
 * Wayland (magnetite://ui/edge): a slim window of its own over that edge,
 * since a program there hears of the pointer only over its own windows. It
 * says when the pointer arrives and leaves, and the sidebar slides out once
 * the pointer rested here for the hover delay (`Engine::pointer_at_edge`).
 * A press or a finger slides it out at once (`edge.rs`), a finger's with the
 * keyboard (`Engine::touch_float_sidebar`). Nothing to see: the window is
 * see-through where the CEF can do it, else in the colour the frame had
 * when it was made (`edge.rs`).
 *
 * With `?top` it is the strip along the window's top edge while the top bar
 * hides itself, and brings the floating top bar out the same way.
 */
export function Edge() {
  // The page's own background (index.css) would cover what lies under it.
  useLayoutEffect(() => {
    for (const el of [document.documentElement, document.body, document.getElementById("root")]) {
      if (el) el.style.background = "transparent";
    }
  }, []);
  // When the window last showed. It is shown again above a page just shown,
  // and the compositor then reports a pointer resting on it as arriving:
  // that pointer counts once it moves.
  const shownAt = useRef(performance.now());
  useEffect(() => {
    const visible = () => {
      if (document.visibilityState === "visible") shownAt.current = performance.now();
    };
    document.addEventListener("visibilitychange", visible);
    return () => document.removeEventListener("visibilitychange", visible);
  }, []);
  const sentAt = useRef(-AGAIN);
  // Moves count as well as arrivals: a window that appeared over the pointer
  // (the floating sidebar) may leave the page thinking the pointer is still
  // here, and then no arrival comes. The engine takes an arrival while the
  // pointer already waits as nothing new. A finger first enters, then
  // presses, and counts once, as a touch.
  const arrive = (e: React.PointerEvent) => {
    const now = performance.now();
    if (e.pointerType === "touch" || now - shownAt.current < SETTLE || now - sentAt.current < AGAIN) return;
    sentAt.current = now;
    send({ cmd: "sidebar_edge", inside: true, top: TOP });
  };
  const leave = (e: React.PointerEvent) => {
    if (e.pointerType === "touch") return;
    // Back at once, the pointer counts at once.
    sentAt.current = -AGAIN;
    send({ cmd: "sidebar_edge", inside: false, top: TOP });
  };
  const press = (e: React.PointerEvent) => send({ cmd: TOP ? "float_top_bar" : "float_sidebar", show: true, touch: e.pointerType === "touch" });
  return <div className="edge-zone" onPointerEnter={arrive} onPointerMove={arrive} onPointerLeave={leave} onPointerDown={press} />;
}
