// The page behind the tabs (magnetite://ui/empty). Around the pages it is the
// window's frame, with the effect of the current space's look and a shadow
// under each page, and on Linux the dividers in the gaps between them
// (PageDividers.tsx); on Windows the strip above the pages with the window's
// buttons (CaptionButtons.tsx); while no tab is on screen it also shows the
// logo and how to open a tab, or the space's own picture from Settings →
// Appearance.
import { useEffect, useLayoutEffect, useState } from "react";
import icon from "./assets/icon.png";
import { userImageUrl, windowBackground } from "./backgrounds";
import { CaptionButtons } from "./CaptionButtons";
import { Close } from "./Icons";
import { IS_MAC, applyAppearance, dockedSide, findTab, lookOf, onPageCards, send, subscribe, type PageCards, type SidebarSide, type UiState } from "./bridge";
import { t } from "./i18n";
import { PageDividers } from "./PageDividers";
import { useSidebarShortcuts } from "./useSidebarShortcuts";

export function Empty() {
  const [state, setState] = useState<UiState | null>(null);
  useEffect(() => subscribe(setState), []);
  useEffect(() => {
    send({ cmd: "get_state" }).then((s) => window.__magnetite?.setState(s));
  }, []);
  const [cards, setCards] = useState<PageCards | null>(null);
  useEffect(() => onPageCards(setCards), []);
  useSidebarShortcuts(false, () => {});
  const appearance = state?.settings.appearance;
  useLayoutEffect(() => {
    if (appearance) applyAppearance(appearance);
  }, [appearance]);

  if (!state || !appearance) return <div className="h-full" />;
  // The space in front decides: each has its own look.
  const look = lookOf(appearance, state.active_space);
  const space = state.sidebar.spaces.find((s) => s.id === state.active_space);
  const side = dockedSide(appearance);
  const frame = windowBackground("frame", state.chrome, state.active_space, look, side, space?.accent);
  // Outside macOS this page draws a web panel's close button while no page is there.
  const panel = !IS_MAC && state.web_panel ? findTab(state, state.web_panel) : null;
  const zoom = appearance.text_scale / 100;
  // The strip at the top, above the page area, until the app says otherwise.
  const caption = cards?.caption ?? 0;
  const close = panel && (
    <PanelClose key={panel.id} id={panel.id} width={panel.panel_width} zoom={zoom} side={side} inset={cards?.inset ?? DEFAULT_INSET} top={caption} />
  );
  const buttons = caption > 0 && <CaptionButtons height={caption} />;
  // Pages lie over this one: only the gaps around them show, and their shadows.
  if (state.panes.length > 0 || state.peek) {
    return (
      <div className="h-full" style={frame}>
        {cards && <PageShadows at={cards} zoom={zoom} />}
        {cards && <PageDividers at={cards} zoom={zoom} />}
        {close}
        {buttons}
      </div>
    );
  }
  const stamp = look.empty_image;
  if (stamp != null) {
    // The picture fills the page area below the strip, which keeps the frame's look.
    return (
      <div className="relative h-full" style={frame}>
        <div
          className="absolute inset-x-0 bottom-0 bg-cover bg-center"
          style={{ top: caption / zoom, backgroundColor: state.chrome, backgroundImage: `url("${userImageUrl("empty", state.active_space, stamp)}")` }}
        />
        {close}
        {buttons}
      </div>
    );
  }
  return (
    <div className="flex h-full select-none flex-col items-center justify-center gap-3.5" style={frame}>
      <img src={icon} width={72} height={72} alt="" draggable={false} />
      <div className="text-[15px] text-[var(--muted)]">{t("page.empty.hint", { keys: IS_MAC ? "⌘T" : "Ctrl+T" })}</div>
      {close}
      {buttons}
    </div>
  );
}

// The pages' corners: only macOS rounds them (`round_window_corners`).
const PAGE_RADIUS = IS_MAC ? 10 : 0;
// How far the box casting a page's shadow lies inside the page's edge: only
// the blurred part comes out from under the page, so no line shows along the
// edge, nor a sliver where the box's corner is not quite the window's.
const SHADOW_INSET = 2;

/**
 * Where a shadow's edge goes that is `gap` points from its side of a page
 * area `size` points long, whose pages are `inset` from its edges. An edge
 * at the inset stays that far from the side; one inside the area (a split's
 * gap, beside docked DevTools) keeps its share of the area. So while the
 * window is resized the shadows stay about where the pages go, before the
 * app's next word puts them right.
 */
const shadowEdge = (gap: number, size: number, inset: number) =>
  gap <= inset ? gap + SHADOW_INSET : `calc(${(gap / size) * 100}% + ${SHADOW_INSET}px)`;

/**
 * A shadow under each page, where the app laid the pages out (`at`), with
 * its edges held as `shadowEdge` says: in the page area, below the strip
 * with the window's buttons. Laid out in window points, so the page's text
 * size (`zoom`) is taken out again.
 */
function PageShadows({ at, zoom }: { at: PageCards; zoom: number }) {
  return (
    <div className="page-shadows" style={{ zoom: 1 / zoom, top: at.caption }}>
      {at.cards.map(([x, y, width, height], i) => (
        <div
          key={i}
          style={{
            left: shadowEdge(x, at.width, at.inset),
            top: shadowEdge(y, at.height, at.inset),
            right: shadowEdge(at.width - x - width, at.width, at.inset),
            bottom: shadowEdge(at.height - y - height, at.height, at.inset),
            borderRadius: Math.max(PAGE_RADIUS - SHADOW_INSET, 0),
          }}
        />
      ))}
    </div>
  );
}

// The panel's widths and its close button, as the app lays them out
// (`SPLIT_GAP` and `web_panel_rect` in content.rs, `SIZE` and `MARGIN` in
// panel_close.rs). The page area's inset comes with the page cards (none
// without the frame around the page); until they do, the frame's
// (`CONTENT_INSET` in frame.rs).
const DEFAULT_INSET = 8;
const GAP = 8;
const CLOSE = { size: 32, margin: 8 };
const PANEL = { usual: 420, min: 280, rest: 80 };

/**
 * The round button that closes web panel `id`, `width` points wide (the usual
 * width without one), beyond the panel's top corner: in reach while no page
 * lies over it; a page under that place has the same button in the same
 * place (`panel_close.rs`). Laid out in window points; lengths on this page
 * grow by `zoom`, its text size. The panel is at the edge of the sidebar's
 * `side`, `inset` points inside the page area's edges; the page area begins
 * `top` points below this page's top (the strip with the window's buttons).
 */
function PanelClose({ id, width, zoom, side, inset, top }: { id: string; width?: number; zoom: number; side: SidebarSide; inset: number; top: number }) {
  const [area, setArea] = useState(window.innerWidth);
  useEffect(() => {
    const measure = () => setArea(window.innerWidth);
    window.addEventListener("resize", measure);
    return () => window.removeEventListener("resize", measure);
  }, []);
  // The width within the panel's bounds, as the app keeps it.
  const shown = Math.max(1, Math.min(Math.max(width ?? PANEL.usual, PANEL.min), area - 2 * inset - PANEL.rest));
  const edge = (inset + shown + GAP + CLOSE.margin) / zoom;
  return (
    <button
      className="panel-close"
      style={{ ...(side === "left" ? { left: edge } : { right: edge }), top: (top + inset + CLOSE.margin) / zoom, width: CLOSE.size / zoom, height: CLOSE.size / zoom }}
      title={t("page.empty.close_panel")}
      aria-label={t("page.empty.close_panel")}
      onClick={() => send({ cmd: "toggle_web_panel", id })}
    >
      <Close size={14} />
    </button>
  );
}
