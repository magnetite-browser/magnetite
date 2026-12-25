// The top bar's pop-ups (magnetite://ui/popup?kind=…): the site panel, the
// copy menu, an extension's menu, the grid of all extensions and the developer tools' panels, each in a window just below the top bar,
// which is too short to hold them; and the menus of the slim sidebar and of
// the top bar's back and forward (kind "menu", `menuWindow.tsx`). Closes on
// Esc, on a pick or when it loses the keyboard.
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { ContextMenu, type MenuItem, type MenuLeaf } from "./ContextMenu";
import { EmulationPanel, TimezonePanel } from "./DevBar";
import { ExtensionsPanel } from "./ExtensionsPanel";
import { extensionMenu, MAX_PINS } from "./PinnedExtensions";
import { SitePanel } from "./SitePanel";
import { accentCss, applyAppearance, pageZoom, findTab, send, subscribe, type LinkVariant, type MenuData, type MenuRowData, type UiState } from "./bridge";
import { t } from "./i18n";

const params = new URLSearchParams(location.search);
const KIND = params.get("kind");
const ID = params.get("id");

const copy = (variant: LinkVariant) => () => void send({ cmd: "copy_link", variant, notify: true });
const COPY_ITEMS: MenuItem[] = [
  { label: t("page.copy_menu.link"), onClick: copy("clean") },
  { label: t("page.copy_menu.original"), onClick: copy("original") },
  { label: t("page.copy_menu.markdown"), onClick: copy("markdown") },
];

/** The rows of a menu sent to the menu window, each picked by sending its place back (with `middle` for a middle click). */
function menuItems({ token, rows }: MenuData): MenuItem[] {
  const pick = (path: number[], middle?: true) => () => void send({ cmd: "menu_pick", token, path, middle });
  const leaf = (r: MenuRowData, path: number[]): MenuLeaf =>
    r.separator
      ? { separator: true }
      : { ...shown(r), tag: r.tag, checked: r.checked, selected: r.selected, disabled: r.disabled, danger: r.danger, confirm: r.confirm, onClick: pick(path), onMiddleClick: r.middle ? pick(path, true) : undefined };
  return rows.map((r, top) => (r.items ? { ...shown(r), items: r.items.map((s, sub) => leaf(s, [top, sub])), filter: r.filter } : leaf(r, [top])));
}

/** What every row shows, its picture from markup. */
function shown(r: MenuRowData) {
  return { label: r.label ?? "", dot: r.dot, title: r.title, hint: r.hint, favicon: r.favicon, icon: r.icon ? <span style={{ display: "contents" }} dangerouslySetInnerHTML={{ __html: r.icon }} /> : undefined };
}

export function TopBarPopup() {
  const [state, setState] = useState<UiState | null>(null);
  const [menu, setMenu] = useState<MenuData | null>(null);
  const root = useRef<HTMLDivElement>(null);
  const close = useCallback(() => void send({ cmd: "palette_close" }), []);
  useEffect(() => subscribe(setState), []);
  useEffect(() => {
    document.documentElement.dataset.window = "";
    send({ cmd: "get_state" }).then((s) => window.__magnetite?.setState(s));
    // The app hands the menu out once, to the window opened for it (the
    // token in its address): a second ask finds nothing.
    if (KIND === "menu") {
      void send({ cmd: "get_menu", token: params.get("token") ?? "" }).then((m) => m && setMenu(m));
    }
  }, []);
  const appearance = state?.settings.appearance;
  useLayoutEffect(() => {
    if (appearance) applyAppearance(appearance);
  }, [appearance]);
  // Focus rings take the active space's colour, as in the sidebar.
  const accent = state && accentCss(state.sidebar.spaces.find((s) => s.id === state.active_space)?.accent);
  useLayoutEffect(() => {
    if (accent) document.documentElement.style.setProperty("--space", accent);
  }, [accent]);
  // The window fits what it shows (the site panel's rows change with the page).
  useLayoutEffect(() => {
    const el = root.current;
    if (!el) return;
    // The grid scrolls once the window can grow no more: its content counts,
    // not its box. `scrollHeight` leaves the text size out.
    const grid = el.querySelector(".ext-panel");
    const fit = () => void send({ cmd: "palette_resize", height: Math.ceil(grid ? grid.scrollHeight * pageZoom() : el.getBoundingClientRect().height) });
    const watch = new ResizeObserver(fit);
    watch.observe(el);
    for (const part of grid?.children ?? []) watch.observe(part);
    return () => watch.disconnect();
  }, [state !== null]);

  if (!state) return null;
  if (KIND === "site") {
    const item = state.active_tab ? findTab(state, state.active_tab) : null;
    if (!item) return null;
    return (
      <div ref={root}>
        <SitePanel state={state} item={item} rt={state.runtime[item.id]} onClose={close} inWindow />
      </div>
    );
  }
  if (KIND === "emulate" || KIND === "timezone") {
    const emulation = state.active_tab ? state.runtime[state.active_tab]?.dev.emulation : undefined;
    if (!emulation) return null;
    const Panel = KIND === "emulate" ? EmulationPanel : TimezonePanel;
    return (
      <div ref={root}>
        <Panel emulation={emulation} onClose={close} />
      </div>
    );
  }
  if (KIND === "extensions") {
    return (
      <div ref={root}>
        <ExtensionsPanel state={state} limit={MAX_PINS} onClose={close} inWindow />
      </div>
    );
  }
  const extension = KIND === "extension" ? state.extensions.find((e) => e.id === ID) : undefined;
  if (KIND === "menu" && !menu) return null;
  const items = KIND === "menu" && menu ? menuItems(menu) : KIND === "copy" ? COPY_ITEMS : extension ? extensionMenu(extension, "Top Bar") : [];
  return (
    <div ref={root}>
      <ContextMenu x={0} y={0} items={items} onClose={close} />
    </div>
  );
}
