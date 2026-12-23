// The cookie bar (magnetite://ui/cookiebar): across the top of the page area,
// above the developer bar, while the tab in front seems to need the
// third-party cookies that are blocked (another site refused its page
// something those cookies were meant for: `cookie_sites.rs` in the engine and
// the app). It offers to allow them on the page's site; closed, it does not
// come back for that site until the next start.
import { useEffect, useLayoutEffect, useState } from "react";
import { windowBackground } from "./backgrounds";
import { t } from "./i18n";
import { CaptionButtons } from "./CaptionButtons";
import { Close, CookieIcon } from "./Icons";
import { IS_LINUX, IS_MAC, IS_WINDOWS, applyAppearance, dockedSide, findTab, lookOf, send, subscribe, type UiState } from "./bridge";

/** Height of the top bar and of this bar, as the engine has them (`TOP_BAR_HEIGHT`, `COOKIE_BAR_HEIGHT`). */
const TOP_BAR = 42;
export const COOKIE_BAR = 36;

/** How far the window begins above the bars across the page area: the top bar's height while it is docked (on, and not hiding itself). */
export function topBarAbove(state: UiState): number {
  const { top_bar, top_bar_auto_hide } = state.settings.appearance;
  return top_bar && !top_bar_auto_hide ? TOP_BAR : 0;
}

/** The site the bar offers to allow third-party cookies on, while it shows: the tab in front has an offer, and no peek is over it. */
export function cookieOffer(state: UiState): string | null {
  if (!state.active_tab || state.peek) return null;
  return state.runtime[state.active_tab]?.cookie_offer ?? null;
}

export function CookieBar() {
  const [state, setState] = useState<UiState | null>(null);
  useEffect(() => subscribe(setState), []);
  useEffect(() => {
    send({ cmd: "get_state" }).then((s) => window.__magnetite?.setState(s));
  }, []);
  const appearance = state?.settings.appearance;
  useLayoutEffect(() => {
    if (appearance) applyAppearance(appearance);
  }, [appearance]);
  if (!state) return <div className="h-full" />;
  const item = state.active_tab ? findTab(state, state.active_tab) : null;
  const site = cookieOffer(state);
  const space = state.sidebar.spaces.find((s) => s.id === state.active_space);
  const look = lookOf(state.settings.appearance, state.active_space);
  // With the sidebar hidden and no top bar, macOS' window buttons lie over the bar's left end.
  const buttons = IS_MAC && !state.sidebar_visible && !state.settings.appearance.top_bar;
  // Without the top bar this bar is at the window's top: on Windows it has the window's buttons, and drags the window.
  const caption = IS_WINDOWS && !state.settings.appearance.top_bar;
  return (
    <div
      className={caption ? "cookiebar titlebar-drag" : "cookiebar"}
      data-buttons={buttons || undefined}
      data-caption={caption || undefined}
      // Chromium does not tell which part of the window a press went to (`page_keyboard.rs`).
      onPointerDownCapture={() => IS_LINUX && send({ cmd: "bar_pressed" })}
      style={{ ["--above" as string]: `calc(-${topBarAbove(state)}px / var(--zoom, 1))`, ...windowBackground("cookiebar", state.chrome, state.active_space, look, dockedSide(state.settings.appearance), space?.accent) }}
    >
      {item && site && (
        <div className="cookie-row" role="status">
          <CookieIcon width={14} height={14} className="flex-none" />
          <span className="cookie-text" title={t("page.cookie_bar.hint")}>{t("page.cookie_bar.text", { site })}</span>
          <button className="btn sm no-drag" title={t("page.cookie_bar.hint")} onClick={() => send({ cmd: "set_site_cookies", url: item.url, allowed: true })}>
            {t("page.cookie_bar.allow")}
          </button>
          <button className="ib sm no-drag" title={t("page.cookie_bar.close")} aria-label={t("page.cookie_bar.close")} onClick={() => send({ cmd: "close_cookie_offer", site })}>
            <Close width={14} height={14} />
          </button>
        </div>
      )}
      {caption && <CaptionButtons height={COOKIE_BAR} />}
    </div>
  );
}
