// The top bar (magnetite://ui/topbar): with Settings → Appearance → Top bar
// on, it spans the window above the sidebar and the pages and takes over the
// sidebar's top rows: the sidebar button, back, forward and reload, the
// address, pinned extensions and, outside macOS, the window buttons.
// Empty space drags the window; a double-click there maximizes it.
// With "Hide the top bar" on, the bar has no row in the window: this page
// then also runs as magnetite://ui/topbar?float, in a window of its own that
// floats over the pages while the pointer is at the window's top edge
// (`floattop.rs`).
import { useCallback, useEffect, useLayoutEffect, useState } from "react";
import { PeekProfile, WindowButtons } from "./App";
import { useFloatLeaving } from "./floating";
import { AddressRow } from "./AddressRow";
import { record } from "./recorder";
import { openHistoryMenu } from "./historyMenu";
import { openMenuWindow } from "./menuWindow";
import type { MenuItem } from "./ContextMenu";
import { Back, Close, Forward, Maximize, Minus, Reload, SidebarIcon, SplitIcon } from "./Icons";
import { PinnedExtensions, SLOT } from "./PinnedExtensions";
import { windowBackground } from "./backgrounds";
import { IS_LINUX, IS_MAC, accentCss, applyAppearance, dockedSide, findTab, hostOf, keyLabel, lookOf, onRecord, send, subscribe, type UiState } from "./bridge";
import { t } from "./i18n";
import { rich } from "./textMarkup";
import { keysHint } from "./settings/shortcutKeys";
import { useSidebarShortcuts } from "./useSidebarShortcuts";

/** This page is the top bar floating over the pages while the bar hides itself. */
const FLOAT = new URLSearchParams(location.search).has("float");
/** How far a press on the floating bar's empty space moves before it drags the window, in points. */
const DRAG_START = 4;

const hideFloat = () => send({ cmd: "float_top_bar", show: false });
/** The pointer left the floating bar's page. */
const leftFloat = () => send({ cmd: "float_top_bar", show: false, left: true });

/**
 * Floating top bar only: say when the pointer left (the bar hides shortly
 * after, unless the pointer is back or one of its pop-ups is open), and
 * report each appearance so the slide-in plays again, and whether it
 * slides out now.
 */
function useFloatLifecycle(): { shownAt: number; leaving: boolean } {
  const [shownAt, setShownAt] = useState(0);
  const leaving = useFloatLeaving(FLOAT, () => setShownAt(Date.now()), () => void send({ cmd: "float_top_bar", show: true }));
  useEffect(() => {
    if (!FLOAT) return;
    let timer: number | undefined;
    let inside = false;
    const root = document.documentElement;
    const enter = () => {
      inside = true;
      window.clearTimeout(timer);
    };
    // One timer at most, as for the floating sidebar.
    const leave = () => {
      inside = false;
      window.clearTimeout(timer);
      timer = window.setTimeout(leftFloat, 280);
    };
    // The bar stayed for its pop-up, which closed: it goes unless the pointer is over it.
    window.__magnetite.barPopupClosed = () => {
      if (!inside) leftFloat();
    };
    root.addEventListener("mouseleave", leave);
    root.addEventListener("mouseenter", enter);
    return () => {
      window.clearTimeout(timer);
      delete window.__magnetite.barPopupClosed;
      root.removeEventListener("mouseleave", leave);
      root.removeEventListener("mouseenter", enter);
    };
  }, []);
  return { shownAt, leaving };
}

/**
 * Floating top bar only: a press on its empty space that starts to move
 * moves the window, as the docked bar's empty space does (its window is not
 * the frame, so `app-region` cannot). Not on Linux (`Engine::drag_frame`).
 */
function dragWindow(e: React.PointerEvent) {
  if (!FLOAT || IS_LINUX || e.button !== 0 || (e.target as Element).closest(".no-drag, button, input")) return;
  const { clientX, clientY } = e;
  const stop = () => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", stop);
  };
  const move = (m: PointerEvent) => {
    if (Math.hypot(m.clientX - clientX, m.clientY - clientY) < DRAG_START) return;
    stop();
    send({ cmd: "window_drag" });
  };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", stop);
}

/** The least the address keeps beside pinned extensions, in points. */
const ADDRESS_MIN = 240;

/** Back's and forward's menus open in a window of their own: the bar is too short to hold one. */
const openInWindow = (x: number, y: number, items: MenuItem[]) => openMenuWindow(x, y, items, true);

/** What the bar holds besides the address and the extensions: the room for
 * the traffic lights (or the left padding), four buttons, the two gaps, the
 * right padding and, outside macOS, the three window buttons. */
const RESERVED = (IS_MAC ? 86 : 8) + 4 * SLOT + 2 * 8 + 8 + (IS_MAC ? 0 : 8 + 3 * SLOT);

export function TopBar() {
  const [state, setState] = useState<UiState | null>(null);
  useEffect(() => subscribe(setState), []);
  useEffect(() => {
    send({ cmd: "get_state" }).then((s) => window.__magnetite?.setState(s));
  }, []);
  const { shownAt, leaving } = useFloatLifecycle();
  // Esc sends the floating bar away, once a click gave it the keyboard.
  useSidebarShortcuts(false, FLOAT ? hideFloat : () => {});
  useEffect(() => onRecord(() => void record()), []);
  // The window's width in points: how many pinned extensions fit depends on it.
  const [width, setWidth] = useState(window.innerWidth);
  useEffect(() => {
    const measure = () => setWidth(window.innerWidth);
    window.addEventListener("resize", measure);
    return () => window.removeEventListener("resize", measure);
  }, []);
  const appearance = state?.settings.appearance;
  useLayoutEffect(() => {
    if (appearance) applyAppearance(appearance);
  }, [appearance]);
  // Its pop-ups are windows of their own (`TopBarPopup.tsx`): nothing opens in here.
  const openMenu = useCallback(() => {}, []);

  if (!state) return <div className="h-full" />;
  const activeRt = state.active_tab ? state.runtime[state.active_tab] : undefined;
  // Back, forward and reload act on the page in front: the peek while one is open.
  const frontRt = state.peek ? state.peek.runtime : activeRt;
  const activeItem = state.active_tab ? findTab(state, state.active_tab) : null;
  // Focus rings take the active space's colour, as in the sidebar.
  const space = state.sidebar.spaces.find((s) => s.id === state.active_space);
  // Extensions that would squeeze the address are in the grid of the button
  // at the end of the icons only. Lengths on the page grow with the text size: the one
  // this render's state asks for, which `applyAppearance` sets after it.
  const zoom = state.settings.appearance.text_scale / 100;
  const drawsButtons = IS_MAC && (FLOAT || state.fullscreen);
  const room = Math.max(0, Math.floor((width / zoom - RESERVED - ADDRESS_MIN) / SLOT));
  return (
    <div
      key={shownAt}
      className="topbar titlebar-drag"
      data-float-top={FLOAT || undefined}
      data-leaving={leaving || undefined}
      onPointerDown={dragWindow}
      style={{ ["--space" as string]: accentCss(space?.accent), ["--bg" as string]: state.chrome, ...windowBackground("topbar", state.chrome, state.active_space, lookOf(state.settings.appearance, state.active_space), dockedSide(state.settings.appearance), space?.accent) }}
      onDoubleClick={(e) => e.target === e.currentTarget && send({ cmd: "window_maximize" })}
      // Chromium does not tell which part of the window a press went to (`page_keyboard.rs`). The floating bar is a
      // window of its own, as the floating sidebar, which says nothing either.
      onPointerDownCapture={() => IS_LINUX && !FLOAT && send({ cmd: "bar_pressed" })}
    >
      {/* The floating bar's window has no buttons of the system's, and in full screen the main window has none either: the bar draws them, as the sidebar does. */}
      <div className={`flex shrink-0 items-center gap-0.5 ${IS_MAC && !FLOAT ? "pl-[86px]" : "pl-2"}`}>
        {drawsButtons && <WindowButtons fullscreen={state.fullscreen} hide={FLOAT ? hideFloat : null} />}
        <button className="ib no-drag" onClick={() => send({ cmd: "toggle_sidebar" })} title={`${state.sidebar_visible ? t("page.top_bar.hide_sidebar") : t("page.top_bar.show_sidebar")}${keysHint(state.keys, "toggle_sidebar")}`}><SidebarIcon /></button>
        <button className="ib no-drag" disabled={!frontRt?.can_go_back} onClick={() => send({ cmd: "go_back" })} onAuxClick={(e) => e.button === 1 && send({ cmd: "open_history_tab", step: -1 })} onContextMenu={(e) => openHistoryMenu(e, false, openInWindow)} title={t("page.top_bar.back", { keys: keyLabel("⌘[", "Alt+←") })}><Back /></button>
        <button className="ib no-drag" disabled={!frontRt?.can_go_forward} onClick={() => send({ cmd: "go_forward" })} onAuxClick={(e) => e.button === 1 && send({ cmd: "open_history_tab", step: 1 })} onContextMenu={(e) => openHistoryMenu(e, true, openInWindow)} title={t("page.top_bar.forward", { keys: keyLabel("⌘]", "Alt+→") })}><Forward /></button>
        <button className="ib no-drag" disabled={!activeItem && !state.peek} onClick={() => send({ cmd: "reload" })} onAuxClick={(e) => e.button === 1 && send({ cmd: "open_history_tab", step: 0 })} title={t("page.top_bar.reload", { keys: keyLabel("⌘R") })}><Reload /></button>
      </div>

      {/* The address, or the peek's controls in the same place so nothing moves. */}
      <div className="topbar-address">
        {state.peek ? (
          <div className="urlbar no-drag" data-peek>
            <span className="min-w-0 flex-1 truncate">{rich("page.top_bar.peek", { muted: (s) => <span className="text-[var(--muted)]">{s}</span>, title: state.peek.title || hostOf(state.peek.url) })}</span>
            <PeekProfile state={state} />
            <button className="h-6 shrink-0 rounded-md bg-ink/10 px-2 text-[12px] font-medium hover:bg-ink/15" title={t("page.top_bar.keep_title", { keys: keyLabel("⌘O") })} onClick={() => send({ cmd: "peek_to_tab" })}>{t("page.top_bar.keep")}</button>
            <button className="ib sm shrink-0" title={t("page.top_bar.open_split")} aria-label={t("page.top_bar.open_split")} onClick={() => send({ cmd: "peek_to_split" })}><SplitIcon width={14} height={14} /></button>
            <button className="ib sm shrink-0" title={t("page.top_bar.close_peek")} onClick={() => send({ cmd: "close_peek" })}><Close width={14} height={14} /></button>
          </div>
        ) : (
          <AddressRow state={state} item={activeItem} rt={activeRt} onEdit={() => send({ cmd: "open_palette", mode: activeItem ? "navigate" : "new" })} openMenu={openMenu} popups />
        )}
      </div>

      <div className="flex shrink-0 items-center gap-0.5 pr-2">
        <PinnedExtensions state={state} openMenu={openMenu} room={room} />
        {!IS_MAC && (
          <div className="ml-2 flex items-center gap-0.5">
            <button className="ib no-drag" onClick={() => send({ cmd: "window_minimize" })} title={t("page.top_bar.minimize")} aria-label={t("page.top_bar.minimize")}><Minus /></button>
            <button className="ib no-drag" onClick={() => send({ cmd: "window_maximize" })} title={t("page.top_bar.maximize")} aria-label={t("page.top_bar.maximize")}><Maximize /></button>
            <button className="ib no-drag window-close" onClick={() => send({ cmd: "window_close" })} title={t("common.close")} aria-label={t("common.close")}><Close /></button>
          </div>
        )}
      </div>
    </div>
  );
}
