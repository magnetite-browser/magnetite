// What the floating sidebar's and the floating top bar's pages share.
import { useEffect, useRef, useState } from "react";
import { IS_LINUX } from "./bridge";

/**
 * A floating panel's page (`float`): true while it slides out, just before
 * its window hides (`Engine::hide_sliding` says so and hides the window when
 * the slide is over). `again` runs each time the panel appears, so its
 * slide-in plays: when its window shows, and when it is shown again before
 * the slide ended (the window never hid, and the page saw no new
 * appearance). `back` runs when the pointer comes back while it slides out:
 * it asks for the panel again, which the engine keeps then (`hide_sliding`).
 */
export function useFloatLeaving(float: boolean, again: () => void, back: () => void): boolean {
  const [leaving, setLeaving] = useState(false);
  const was = useRef(false);
  const onAgain = useRef(again);
  onAgain.current = again;
  const onBack = useRef(back);
  onBack.current = back;
  useEffect(() => {
    if (!float) return;
    window.__magnetite.floatLeaving = (on) => {
      if (was.current && !on) onAgain.current();
      was.current = on;
      setLeaving(on);
    };
    // A page that slid out keeps that pose until `floatLeaving(false)`, which follows its window's showing: a slide-in started before would show the whole panel for a frame.
    // On Linux, shown again within half a second is no new appearance: under Wayland it is hidden and shown to stay above a page just shown.
    let hiddenAt = 0;
    const visible = () => {
      if (document.visibilityState === "hidden") hiddenAt = Date.now();
      else if (!was.current && (!IS_LINUX || Date.now() - hiddenAt > 500)) onAgain.current();
    };
    document.addEventListener("visibilitychange", visible);
    const enter = () => was.current && onBack.current();
    document.documentElement.addEventListener("mouseenter", enter);
    return () => {
      delete window.__magnetite.floatLeaving;
      document.removeEventListener("visibilitychange", visible);
      document.documentElement.removeEventListener("mouseenter", enter);
    };
  }, [float]);
  return leaving;
}
