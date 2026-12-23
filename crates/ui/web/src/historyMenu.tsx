// Back's and forward's menus (a right click on either, in the sidebar's
// title band and in the top bar): the pages of the front page's history
// that way, nearest first. A click goes there in one step; a middle click or
// Cmd+click (Ctrl+click outside macOS) opens it in a new tab, as a middle
// click on back or forward does.
import type { MouseEvent } from "react";
import { SEPARATOR, type MenuItem } from "./ContextMenu";
import { HistoryIcon } from "./Icons";
import { send } from "./bridge";
import { t } from "./i18n";

/** The most pages a menu lists, as many as Chromium's; the history view has the rest. */
const MOST_ENTRIES = 12;

/**
 * Right click `e` on back, or with `forward` on forward: its menu opens
 * below the button through `open` (how the page shows a menu). Nothing
 * opens where the page has no history that way.
 */
export function openHistoryMenu(e: MouseEvent, forward: boolean, open: (x: number, y: number, items: MenuItem[]) => void) {
  e.preventDefault();
  const r = e.currentTarget.getBoundingClientRect();
  void historyMenu(forward).then((items) => items && open(r.left, r.bottom + 4, items));
}

/** Back's menu, or with `forward` forward's; `null` where the page has no history that way. */
async function historyMenu(forward: boolean): Promise<MenuItem[] | null> {
  const { entries } = await send({ cmd: "history_entries" });
  const way = entries
    .filter((e) => (forward ? e.step > 0 : e.step < 0))
    .sort((a, b) => Math.abs(a.step) - Math.abs(b.step))
    .slice(0, MOST_ENTRIES);
  if (!way.length) return null;
  return [
    ...way.map((e): MenuItem => ({
      label: e.title || e.url,
      // A long title is cut short in the row: the whole of it on hover, with the address.
      title: e.title ? `${e.title}\n${e.url}` : e.url,
      favicon: e.url,
      // With the address shown: a page whose history changed since does nothing.
      onClick: () => void send({ cmd: "go_to_history", step: e.step, url: e.url }),
      onMiddleClick: () => void send({ cmd: "open_history_tab", step: e.step, url: e.url }),
    })),
    SEPARATOR,
    { label: t("page.history_menu.show_all"), icon: <HistoryIcon width={16} height={16} />, onClick: () => void send({ cmd: "shortcut", shortcut: "history" }) },
  ];
}
