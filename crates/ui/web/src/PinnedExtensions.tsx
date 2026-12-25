// Pinned extensions: beside the sidebar's address, in the extension bar
// below it, or in the top bar. A click opens the extension (its popup) for the
// page in front; right-click offers its options, its details on Chromium's
// extensions page and taking it out of the sidebar or the top bar. The puzzle
// button after the icons opens the grid of all extensions, where each is
// opened, pinned and unpinned (`ExtensionsPanel.tsx`). All extensions are in
// the menu bar too.
import { useEffect, useRef, useState } from "react";
import { rowsHeight, type MenuItem } from "./ContextMenu";
import { ExtensionsPanel } from "./ExtensionsPanel";
import { PuzzleIcon } from "./Icons";
import { extensionIcon, send, type ExtensionInfo, type UiState } from "./bridge";
import { t } from "./i18n";
import { menuOf } from "./menus";

/** Longest wait for a popup before the button takes clicks again. */
const OPENING_MS = 5000;

/** Room per icon in the top bar and the extension bar (button plus gap), in points. */
export const SLOT = 30;
/** Most icons the grid pins beside the address, and most the sidebar's address row shows. */
export const MAX_PINS = 3;
/** Room per icon in the address row. */
const ADDRESS_SLOT = 24;
/** What the address row keeps for the rest: the sidebar's padding and the row's (23), the site, puzzle and copy buttons and a stretch of the address. */
const ADDRESS_RESERVED = 23 + 30 + 2 * ADDRESS_SLOT + 56;
/** The width of the grid's window below the top bar. */
const PANEL_WIDTH = 248;

type OpenMenu = (x: number, y: number, items: MenuItem[]) => void;

/** The installed extensions that are pinned, in the order they were pinned. */
function pinnedOf(state: UiState): ExtensionInfo[] {
  const installed = new Map(state.extensions.map((e) => [e.id, e]));
  return state.pinned_extensions.flatMap((id) => installed.get(id) ?? []);
}

/**
 * Before the copy button of the sidebar's address row: up to `MAX_PINS` pinned icons
 * (fewer in a narrow sidebar with large text), then the puzzle button.
 * `pins` off leaves the button alone, beside a peek's controls. Nothing shows
 * while no extension is installed.
 */
export function AddressExtensions({ state, openMenu, pins = true }: { state: UiState; openMenu: OpenMenu; pins?: boolean }) {
  if (state.extensions.length === 0) return null;
  // The row grows with the text size, the sidebar's width in points does not.
  const { sidebar_width, text_scale } = state.settings.appearance;
  const fit = Math.floor((sidebar_width / (text_scale / 100) - ADDRESS_RESERVED) / ADDRESS_SLOT);
  const shown = pins ? pinnedOf(state).slice(0, Math.max(0, Math.min(MAX_PINS, fit))) : [];
  return (
    <div className="addr-ext">
      {shown.map((e) => (
        <ExtensionButton key={e.id} extension={e} openMenu={openMenu} popups={false} small />
      ))}
      <ExtensionsButton state={state} className={pins ? "addr-all no-drag" : "ib sm no-drag"} small />
    </div>
  );
}

/**
 * The top bar's icons: as many pinned ones as fit in `room` places, the last
 * of which the puzzle button takes. Menus and the grid open as windows below
 * the bar.
 */
export function PinnedExtensions({ state, openMenu, room }: { state: UiState; openMenu: OpenMenu; room: number }) {
  if (state.extensions.length === 0 || room < 1) return null;
  return (
    <>
      {pinnedOf(state).slice(0, room - 1).map((e) => (
        <ExtensionButton key={e.id} extension={e} openMenu={openMenu} popups />
      ))}
      <ExtensionsButton state={state} popups />
    </>
  );
}

/**
 * The extension bar (Settings → Appearance), a row below the sidebar's
 * address: the pinned extensions that fit in one line, then the puzzle
 * button at the right edge. Nothing shows while no extension is installed.
 */
export function ExtensionBar({ state, openMenu }: { state: UiState; openMenu: OpenMenu }) {
  if (state.extensions.length === 0) return null;
  const pinned = pinnedOf(state);
  // The row's padding (8 each side) and the button come off the width.
  const { sidebar_width, text_scale } = state.settings.appearance;
  const fit = Math.max(0, Math.floor((sidebar_width / (text_scale / 100) - 16 - 28) / SLOT));
  return (
    <div className="ext-bar relative flex shrink-0 items-center gap-0.5 px-2 pt-1">
      {pinned.slice(0, fit).map((e) => (
        <ExtensionButton key={e.id} extension={e} openMenu={openMenu} popups={false} />
      ))}
      <span className="flex-1" />
      <ExtensionsButton state={state} />
    </div>
  );
}

/** The puzzle button: opens the grid of all extensions (`ExtensionsPanel.tsx`), under the row in the sidebar, in a window below the top bar (`popups`). */
function ExtensionsButton({ state, popups = false, className = "ib no-drag", small = false }: { state: UiState; popups?: boolean; className?: string; small?: boolean }) {
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  return (
    <>
      <button
        ref={button}
        type="button"
        className={className}
        title={t("sidebar.extensions.title")}
        aria-label={t("sidebar.extensions.title")}
        aria-haspopup="dialog"
        aria-expanded={popups ? undefined : open}
        onClick={(ev) => {
          if (!popups) return setOpen((o) => !o);
          const r = ev.currentTarget.getBoundingClientRect();
          // The window takes the height of what it shows (`TopBarPopup`).
          send({ cmd: "top_bar_popup", popup: "extensions", x: Math.round(r.left), y: Math.round(r.bottom + 4), width: PANEL_WIDTH, height: 160 });
        }}
      >
        <PuzzleIcon size={small ? 15 : 16} />
      </button>
      {open && <ExtensionsPanel state={state} limit={state.settings.appearance.extension_bar ? undefined : MAX_PINS} onClose={() => { setOpen(false); button.current?.focus(); }} />}
    </>
  );
}

/** An extension's icon, or its first letter if it has none that loads. */
export function ExtensionIcon({ extension: e, size = 16 }: { extension: ExtensionInfo; size?: number }) {
  const [broken, setBroken] = useState(false);
  return broken ? (
    <span className="grid shrink-0 place-items-center text-[12px] font-semibold" style={{ width: size }}>{e.name.slice(0, 1).toUpperCase()}</span>
  ) : (
    <img className="shrink-0" src={extensionIcon(e.id)} alt="" width={size} height={size} draggable={false} onError={() => setBroken(true)} />
  );
}

/** The items of extension `e`'s menu; `place` is where its icon sits. */
export function extensionMenu(e: ExtensionInfo, place: "Sidebar" | "Top Bar"): MenuItem[] {
  return menuOf({
    edit: [
      !!e.options_url && { label: t("sidebar.extensions.options"), onClick: () => send({ cmd: "extension_options", id: e.id }) },
      { label: t("sidebar.extensions.manage_extension"), onClick: () => send({ cmd: "manage_extension", id: e.id }) },
    ],
    remove: [
      { label: place === "Top Bar" ? t("sidebar.extensions.remove_from_top_bar") : t("sidebar.extensions.remove_from_sidebar"), onClick: () => send({ cmd: "pin_extension", id: e.id, pinned: false }) },
    ],
  });
}

function ExtensionButton({ extension: e, openMenu, popups, small = false }: { extension: ExtensionInfo; openMenu: OpenMenu; popups: boolean; small?: boolean }) {
  // One popup per click: ignore clicks until the popup takes the keyboard
  // (the sidebar loses focus) or OPENING_MS pass.
  const [opening, setOpening] = useState(false);
  useEffect(() => {
    if (!opening) return;
    const done = () => setOpening(false);
    const timer = setTimeout(done, OPENING_MS);
    window.addEventListener("blur", done);
    return () => {
      clearTimeout(timer);
      window.removeEventListener("blur", done);
    };
  }, [opening]);
  const menu = (x: number, y: number) => {
    const items = extensionMenu(e, popups ? "Top Bar" : "Sidebar");
    if (popups) send({ cmd: "top_bar_popup", popup: "extension", id: e.id, x, y, width: 208, height: 8 + rowsHeight(items) });
    else openMenu(x, y, items);
  };
  return (
    <button
      className={`ib no-drag ext-btn ${small ? "sm" : ""}`}
      data-opening={opening || undefined}
      title={e.name}
      aria-label={e.name}
      // No focus on click: the popup takes it, and handing it back would ring the button.
      onMouseDown={(ev) => ev.preventDefault()}
      onClick={() => {
        if (opening) return;
        // Only a bar with the keyboard sees the popup take it. Under Wayland
        // the top bar hands it back to the page on mouse-down (`page_keyboard.rs`).
        if (document.hasFocus()) setOpening(true);
        send({ cmd: "open_extension", id: e.id });
      }}
      onContextMenu={(ev) => {
        ev.preventDefault();
        menu(ev.clientX, ev.clientY);
      }}
    >
      <ExtensionIcon extension={e} />
    </button>
  );
}
