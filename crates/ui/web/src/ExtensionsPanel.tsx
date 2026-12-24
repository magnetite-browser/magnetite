// The puzzle button's panel: every extension of the page's profile as a grid
// of icons. A click opens the extension; the pin at a tile's lower right
// corner puts its icon beside the address, or takes it out. Opens under the
// button's row in the sidebar, and as a window below the top bar
// (`TopBarPopup.tsx`). Esc or a click outside closes it.
import { useEffect, useRef } from "react";
import { useDismiss } from "./dismiss";
import { PinIcon, UnpinIcon } from "./Icons";
import { ExtensionIcon } from "./PinnedExtensions";
import { send, type UiState } from "./bridge";
import { t } from "./i18n";

/** `limit`: how many pinned icons the row shows at most; with that many, the pins of the others wait until one is taken out. */
export function ExtensionsPanel({ state, limit, onClose, inWindow = false }: { state: UiState; limit?: number; onClose: () => void; inWindow?: boolean }) {
  const box = useRef<HTMLDivElement>(null);
  useDismiss(onClose, { takeFocus: !inWindow });
  useEffect(() => box.current?.focus(), []);
  const pins = new Set(state.pinned_extensions);
  const full = limit !== undefined && state.extensions.filter((e) => pins.has(e.id)).length >= limit;
  return (
    <>
      {!inWindow && <div className="fixed inset-0 z-40" onMouseDown={onClose} />}
      <div ref={box} tabIndex={-1} className="site-panel ext-panel no-drag" role="dialog" aria-label={t("sidebar.extensions.title")}>
        <div className="ext-grid">
          {state.extensions.map((e) => {
            const pinned = pins.has(e.id);
            const blocked = !pinned && full;
            const label = pinned ? t("sidebar.extensions.unpin", { name: e.name }) : t("sidebar.extensions.pin", { name: e.name });
            return (
              <div key={e.id} className="ext-tile" data-pinned={pinned || undefined}>
                <button
                  type="button"
                  className="ext-open"
                  title={e.name}
                  aria-label={e.name}
                  onClick={() => {
                    onClose();
                    send({ cmd: "open_extension", id: e.id });
                  }}
                >
                  <ExtensionIcon extension={e} size={22} />
                </button>
                <button
                  type="button"
                  className="ext-pin"
                  // Not `disabled`: its title says why it does nothing.
                  aria-disabled={blocked || undefined}
                  aria-pressed={pinned}
                  aria-label={label}
                  title={blocked ? t("sidebar.extensions.pins_full", { max: limit ?? 0 }) : label}
                  onClick={() => !blocked && send({ cmd: "pin_extension", id: e.id, pinned: !pinned })}
                >
                  <PinIcon className="pin" width={11} height={11} />
                  {pinned && <UnpinIcon className="unpin" width={11} height={11} />}
                </button>
              </div>
            );
          })}
        </div>
        <div className="panel-group">
          <button
            type="button"
            className="panel-row w-full"
            onClick={() => {
              onClose();
              send({ cmd: "manage_extension" });
            }}
          >
            {t("sidebar.extensions.manage")}
          </button>
        </div>
      </div>
    </>
  );
}
