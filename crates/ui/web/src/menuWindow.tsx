// The slim sidebar's menus (Settings → Appearance → "Slim sidebar"), whose
// page is too narrow to hold one, and the top bar's (back's and forward's),
// whose page is too short: a menu opens in a window of its own
// (`TopBarPopup.tsx`, kind "menu"). That window gets the rows as data; a
// pick comes back as the row's place and runs here, where the menu was made.
import type { ReactNode } from "react";
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import { rowsHeight, type MenuItem } from "./ContextMenu";
import { onMenuPick, pageZoom, send, type MenuRowData } from "./bridge";

/** The menu shown in the window now, if this page opened it. */
let shown: { token: string; items: MenuItem[] } | null = null;
let count = 0;

/**
 * Show `items` in the menu window, its top-left at (`x`, `y`) in this page,
 * in window points as the pointer and `getBoundingClientRect` give them;
 * `topBar`: this page is the top bar. Its size grows with the text size, as
 * the menu's lengths do (`pageZoom`).
 */
export function openMenuWindow(x: number, y: number, items: MenuItem[], topBar = false) {
  const token = `${Date.now()}-${++count}`;
  shown = { token, items };
  const zoom = pageZoom();
  void send({
    cmd: "menu_window",
    menu: { token, rows: items.map(rowData) },
    x: Math.round(x),
    y: Math.round(y),
    width: Math.round(menuWidth(items) * zoom),
    height: Math.round((8 + rowsHeight(items)) * zoom),
    top_bar: topBar || undefined,
  });
}

onMenuPick(({ token, path: [top, sub], middle }) => {
  if (shown?.token !== token || top === undefined) return;
  const row = shown.items[top];
  const leaf = sub === undefined ? row : row && "items" in row ? row.items[sub] : undefined;
  if (!leaf || leaf.separator || !("onClick" in leaf)) return;
  if (middle) leaf.onMiddleClick?.();
  else leaf.onClick();
});

function rowData(it: MenuItem): MenuRowData {
  if (it.separator) return { separator: true };
  const { label, dot, title, hint, favicon } = it;
  // A page's icon is drawn there, where it can fall back to its letter when it does not load.
  const icon = it.icon && !favicon ? markup(it.icon) : undefined;
  if ("items" in it) return { label, icon, favicon, dot, title, hint, items: it.items.map(rowData), filter: it.filter };
  const { tag, checked, selected, disabled, danger, confirm } = it;
  return { label, icon, favicon, dot, title, hint, tag, checked, selected, disabled, danger, confirm, middle: !!it.onMiddleClick || undefined };
}

/** `node` drawn once, as markup: the menu window draws it again from that. */
function markup(node: ReactNode): string {
  const box = document.createElement("div");
  const root = createRoot(box);
  flushSync(() => root.render(node));
  const html = box.innerHTML;
  root.unmount();
  return html;
}

let measure: CanvasRenderingContext2D | null = null;

/** How wide text is in this page's font at `px`. */
function textWidth(text: string, px: number): number {
  measure ??= document.createElement("canvas").getContext("2d");
  if (!measure) return text.length * px * 0.6;
  measure.font = `${px}px ${getComputedStyle(document.body).fontFamily}`;
  return measure.measureText(text).width;
}

/**
 * The menu's width in this page's px: as wide as its widest row, its lists'
 * rows included, between 200 and 320 (`.menu` in index.css).
 */
function menuWidth(items: MenuItem[]): number {
  const rows = items.flatMap((it) => ("items" in it ? [it, ...it.items] : [it]));
  const marks = rows.some((it) => !it.separator && !("items" in it) && (it.checked !== undefined || it.selected !== undefined));
  const widths = rows.map((it) => {
    if (it.separator) return 0;
    let w = 20 + textWidth(it.label, 14);
    if (it.icon || it.favicon || it.dot) w += 24;
    if (marks) w += 22;
    if ("items" in it) w += 22;
    if (it.hint) w += 16 + textWidth(it.hint, 12);
    if ("tag" in it && it.tag) w += 18 + textWidth(it.tag, 12);
    return w;
  });
  return Math.min(320, Math.max(200, Math.ceil(Math.max(0, ...widths) + 8)));
}
