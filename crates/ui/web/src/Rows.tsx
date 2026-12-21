import { memo, useEffect, useLayoutEffect, useRef, useState } from "react";
import { Favicon } from "./Favicon";
import { Archive, ChevronDown, ChevronRight, Close, FolderIcon, HomeArrow, KeepActiveIcon, Minus, PhoneIcon, ScreenShareIcon, SmartFolderIcon, SnoozeIcon, Speaker, SpeakerOff, TreeIcon, UnpinIcon, WakeIcon, WarningIcon } from "./Icons";
import { ago, findFolder, localInputValue, snoozeChoices, wakeLabel } from "./smart";
import { Glyph, glyphFor } from "./Glyphs";
import { dragging, dropIndex, dropTab, endDrag, indexAfterTaking, movedIds, overRowMiddle, rowZone, sideOf, splittable, startDrag } from "./dnd";
import { UnreadCount } from "./UnreadCount";
import { countLabel } from "./DevBar";
import { accentCss, findTab, findTabInSpace, hostOf, listOf, profileName, send, splitGroup, splitIds, type DeviceTab, type FavoriteList, type Folder, type SidebarNode, type Side, type Snapshot, type Snoozed, type SplitNode, type TabItem, type TabList, type TabRuntime, type UiState } from "./bridge";
import { SEPARATOR, type MenuItem } from "./ContextMenu";
import { closesUnkept, MAX_PANES, menuOf, moveRow, selectionMenu, tabMenu } from "./menus";
import { chosen, type Selection } from "./selection";
import { language, t } from "./i18n";
import { treeIndent, type TreePlace } from "./trees";

export type Section = "favorites" | "pinned" | "today";

export interface RowContext {
  state: UiState;
  spaceId: string;
  openMenu: (x: number, y: number, items: MenuItem[]) => void;
  renaming: string | null;
  setRenaming: (id: string | null) => void;
  /** Open the command bar to create a profile for this tab. */
  newProfileFor: (tabId: string) => void;
  /** Split rows by the tab whose row they take (each split's first page in this space). */
  splitAt: Map<string, SplitNode>;
  /** Tabs in any split: their own rows give way to the split row. */
  inSplit: Set<string>;
  /** Open the glyph picker at `at`; `onPick(null)` asks for the default icon. */
  pickIcon: (at: { x: number; y: number }, current: string | undefined, onPick: (glyph: string | null) => void, allowDefault?: boolean) => void;
  /** The slim sidebar: rows show their icon only, and the system's label names them. */
  slim: boolean;
  /** The tabs chosen together (`selection.ts`). */
  selection: Selection;
  /** Where each Today tab of the space stands in its tree (`trees.ts`). */
  trees: Map<string, TreePlace>;
}


// The elements the current run of clicks began on (`detail` 1), for
// `movedUnder`: the whole path, as the element hit can be gone by the next
// click (a folder's icon is swapped when it opens).
let firstPath: EventTarget[] = [];
const noteFirstClick = (e: MouseEvent) => {
  if (e.detail === 1) firstPath = e.composedPath();
};
document.addEventListener("click", noteFirstClick, true);
document.addEventListener("auxclick", noteFirstClick, true);

/**
 * A later click of a double click that began on another element. The
 * system counts clicks by place and time, not by element, so after a click
 * that took a row away the next one lands on whatever moved up under the
 * pointer. Pinned rows (close, minus, middle click), "Clear", folder rows
 * and their buttons, snoozed items, split cells and device tabs ignore such
 * a click; a real double click on them works as before. Closing a Today
 * tab does not, so quick clicks in one place close tab after tab.
 */
export function movedUnder(e: React.MouseEvent): boolean {
  return e.detail > 1 && !firstPath.includes(e.currentTarget);
}

/**
 * The handlers of a row that `act`s on a middle click. Its press does
 * nothing else: on Windows a middle press starts Chromium's autoscroll in
 * the scrolling list around the row, which swallows the click.
 */
const middleClick = (act: (e: React.MouseEvent) => void) => ({
  onMouseDown: (e: React.MouseEvent) => e.button === 1 && e.preventDefault(),
  onAuxClick: (e: React.MouseEvent) => e.button === 1 && act(e),
});

/** What the hover button of a tab's row or split page does (`useRowEnd`). */
type RowEnd = "unpin" | "unload" | "archive" | "close";

/**
 * The hover button of tab `tab`'s row or split page, and what it and a
 * middle click do (`end`), by the list the tab stands in:
 * - Today: the archive box when it goes to the archive (`archives`), else
 *   a ×; with `unloadsFirst`, a minus that unloads it while it is loaded.
 * - Pinned: a minus that unloads it (a kept split as one); without a page,
 *   the crossed-out pin that unpins it into Today, where its archive box
 *   archives it. A smart item (`snoozable`) is never unpinned.
 * - Favorites: a minus while loaded, else nothing (`kind` null).
 *
 * A tab unloaded by hand keeps the minus until the pointer leaves (`leave`),
 * so a double click does not unpin or archive it.
 */
function useRowEnd(tab: TabItem, section: Section, loaded: boolean, archives: boolean, unloadsFirst: boolean, snoozable = false) {
  const [justClosed, setJustClosed] = useState(false);
  const unloadsToday = archives && unloadsFirst && (loaded || justClosed);
  const kind: RowEnd | null =
    section === "today" ? (unloadsToday ? "unload" : archives ? "archive" : "close")
    : loaded || justClosed || snoozable ? "unload"
    : section === "pinned" ? "unpin"
    : null;
  const end = (e: React.MouseEvent) => {
    // Only a Today tab goes away when closed, so only there is a quick
    // second click meant for the next tab.
    if (!kind || (section !== "today" && movedUnder(e))) return;
    if (kind === "unpin") return send({ cmd: "unpin", id: tab.id });
    // A key press (`detail` 0) leaves no pointer on the row to wait for.
    if (kind === "unload" && e.detail > 0) setJustClosed(true);
    send({ cmd: unloadsToday ? "unload_tab" : "close_tab", id: tab.id });
  };
  return { kind, end, leave: () => setJustClosed(false) };
}

/**
 * The button `useRowEnd` gives a row, its icon `size` px. Each kind is an
 * element of its own: a focused minus must not turn into the unpin button
 * in place.
 */
function EndButton({ kind, onEnd, size }: { kind: RowEnd; onEnd: (e: React.MouseEvent) => void; size: number }) {
  const { label, Icon } = {
    unpin: { label: t("sidebar.tab_menu.unpin"), Icon: UnpinIcon },
    unload: { label: t("sidebar.tab_row.unload"), Icon: Minus },
    archive: { label: t("sidebar.tab_row.archive"), Icon: Archive },
    close: { label: t("common.close"), Icon: Close },
  }[kind];
  return (
    <button key={kind} className="close" title={label} aria-label={label} onClick={(e) => { e.stopPropagation(); onEnd(e); }}>
      <Icon width={size} height={size} />
    </button>
  );
}

/** Is `tab` an item its smart folder `folderId` got from its source (not a tab put there by hand)? */
function isSmartItem(state: UiState, tab: TabItem, folderId?: string): boolean {
  const smart = folderId ? findFolder(state, folderId)?.folder.smart : undefined;
  return !!smart?.items.includes(tab.home_url ?? tab.url);
}

/**
 * The snooze menu of a smart folder's item: the times to put it away until.
 * `onCustom` asks for a time of the user's own.
 */
function snoozeMenu(tab: TabItem, onCustom: () => void): MenuItem[] {
  const snooze = (until?: number) => send({ cmd: "smart_snooze", id: tab.id, until });
  return [
    ...snoozeChoices(new Date()).map((c) => ({ label: c.label, hint: c.hint, onClick: () => snooze(c.until) })),
    SEPARATOR,
    { label: t("sidebar.snooze.custom"), title: t("sidebar.snooze.custom_title"), onClick: onCustom },
    { label: t("sidebar.snooze.forever"), title: t("sidebar.snooze.forever_title"), onClick: () => snooze() },
  ];
}

/** How long the pointer rests on the snooze button before its menu opens by itself. */
const SNOOZE_HOVER_MS = 400;

/** How long the pointer rests on a tile before its label shows; from tile to tile it follows at once. */
const FAV_TIP_MS = 150;

/** The label of the favorite under the pointer: its name and its profile, below tile `x` (its middle) and `y` in the lists' box. */
interface FavTip {
  id: string;
  name: string;
  profile?: string;
  color?: string;
  notes: string[];
  x: number;
  y: number;
}

/** What a list of favorites needs from the lists as a whole. */
interface FavFlow {
  /** Show the label of favorite `tab` below `tile`, or take the label away. */
  tip: (tab: TabItem, tile: HTMLElement, profile: string | undefined, color: string | undefined, notes: string[]) => void;
  noTip: () => void;
}

/** The colour of profile `id` for CSS: none for a profile without one (the default profile, unless it was given one). */
export function profileColor(profiles: Snapshot["profiles"], id: string): string | undefined {
  const color = profiles.find((p) => p.id === id)?.color;
  return color && accentCss(color);
}

/** A profile's name in its colour, beside the space's name or the history's title. */
export function ProfileBadge({ profiles, profile, title }: { profiles: Snapshot["profiles"]; profile: Snapshot["profiles"][number]; title?: (name: string) => string }) {
  const color = profileColor(profiles, profile.id);
  const name = profileName(profile);
  return <span className="space-profile" data-profile={color ? true : undefined} style={{ ["--profile" as string]: color }} title={title ? title(name) : t("sidebar.space.profile", { name })}>{name}</span>;
}

/** Where the tab or split carried over the favorites (`id` stands for it) would go: before tile `index` of list `list`'s other tiles. */
interface FavPlace {
  id: string;
  list: string;
  index: number;
}

/** The tab `id` carried over a tile of list `list`: dropped, it joins page `cell` of tile `tile` in a split, on `side`. */
interface FavJoin {
  id: string;
  list: string;
  tile: string;
  cell: string;
  side: Side;
}

/**
 * The favorites above the space list, the same in every space: one grid of
 * tiles in the favorites' one order, profiles mixed (`lists` is that one
 * list). A tile carries its profile's colour
 * (`profileColor`); with favorites of more than one profile, or of another
 * than the default one, its label names the profile too.
 *
 * The grid takes the drags, gaps and edges included (a list has no box of its
 * own). A tab dragged over a tile joins it in a split, or goes between two
 * tiles, where a line marks its place; it keeps the profile it runs in.
 * Off the tiles the place stays where the last tile said, or is after
 * the last tile when the tab was over none yet.
 */
export function FavoriteLists({ ctx, lists }: { ctx: RowContext; lists: FavoriteList[] }) {
  const { state } = ctx;
  const { profiles } = state.sidebar;
  const profile = (id: string | undefined) => profiles.find((p) => p.id === id);
  // The profile a favorite runs in: that of the list it is kept in.
  const profileOf = (tab: TabItem) => state.sidebar.favorites.find((f) => f.items.some((t) => t.id === tab.id))?.profile_id;
  const shown = lists.flatMap((l) => l.items.map(profileOf));
  const mixed = new Set(shown).size > 1 || shown.some((id) => !profile(id)?.is_default);
  const grid = lists.map((list) => ({ list, tiles: favoriteTiles(state, list, profileOf) }));
  const listOf = (id: string | undefined) => grid.find((g) => g.list.profile_id === id);
  const [place, setPlace] = useState<FavPlace | null>(null);
  const [join, setJoin] = useState<FavJoin | null>(null);
  const leave = () => {
    setPlace(null);
    setJoin(null);
  };
  /** A tab the favorites take: nothing of the private space is kept. */
  const takes = (d: ReturnType<typeof dragging>): d is NonNullable<typeof d> =>
    // Several chosen tabs move among the tabs, not into the favorites.
    d?.kind === "tab" && !d.several && (state.private_space !== ctx.spaceId || state.sidebar.favorites.some((f) => f.items.some((t) => t.id === d.id)));
  // What a drag shows. The tiles stay where they are: a line between two of
  // them marks where the carried one would go, and a tile it would join
  // previews the pair. A place left over from a drag that ended elsewhere
  // counts for nothing.
  const d = dragging();
  const joining = join && d?.id === join.id ? join : null;
  const before = place && d?.id === place.id && !joining ? place : null;
  const box = useRef<HTMLDivElement>(null);
  const label = useRef<HTMLDivElement>(null);
  const [tip, setTip] = useState<FavTip | null>(null);
  const timer = useRef(0);
  useEffect(() => () => window.clearTimeout(timer.current), []);
  // Centred below its tile, but never past the sidebar's edges.
  useLayoutEffect(() => {
    const el = label.current;
    const within = box.current;
    if (!el || !within || !tip) return;
    const left = Math.max(6, Math.min(tip.x - el.offsetWidth / 2, within.clientWidth - el.offsetWidth - 6));
    el.style.left = `${left}px`;
  }, [tip]);
  const noTip = () => {
    window.clearTimeout(timer.current);
    setTip(null);
  };
  const flow: FavFlow = {
    noTip,
    tip: (tab, tile, name, color, notes) => {
      const within = box.current?.getBoundingClientRect();
      if (!within) return;
      const r = tile.getBoundingClientRect();
      const next: FavTip = { id: tab.id, name: tab.title || hostOf(tab.url), profile: name, color, notes, x: r.left + r.width / 2 - within.left, y: r.bottom - within.top + 5 };
      window.clearTimeout(timer.current);
      // The label is up already: it goes along. Else the pointer has to rest first.
      if (tip) setTip(next);
      else timer.current = window.setTimeout(() => setTip(next), FAV_TIP_MS);
    },
  };
  // The favorite the label is for can go away under it.
  const tipped = tip && lists.some((l) => l.items.some((t) => t.id === tip.id)) && !dragging() ? tip : null;
  if (lists.length === 0) return null;
  return (
    <div
      ref={box}
      className="favs-flow shrink-0 px-2 pt-3"
      onMouseLeave={noTip}
      onDragOver={(e) => {
        const d = dragging();
        if (!takes(d)) return;
        e.preventDefault();
        const target = e.target as HTMLElement;
        const overTile = target.closest<HTMLElement>("[data-fav]");
        const over = listOf(overTile?.dataset.list);
        // Off the tiles (a gap, the grid's edge, the room after the last
        // tile): where the edge passed on the way there said, else after the
        // last tile.
        if (!overTile || !over) {
          setJoin(null);
          const last = grid.at(-1);
          if (last && place?.id !== d.id) setPlace({ id: d.id, list: last.list.profile_id, index: without(last.tiles, movedIds(d)).length });
          return;
        }
        const rest = without(over.tiles, movedIds(d));
        const k = rest.findIndex((tile) => tile[0].id === overTile.dataset.fav);
        const onto = rest[k];
        // On a tile, the carried tab joins it: the two form a split, the tab
        // beside the page under the pointer, on the half of that page.
        // Between two tiles (their facing edges and the gap) it goes there.
        const joins = onto && splittable(d) && onto.length < MAX_PANES && !onto.some((t) => t.panel) && !findTab(state, d.id)?.panel;
        if (onto && joins && overMiddle(e, overTile)) {
          // Over the place the carried tab would join, the preview stays.
          if (target.closest("[data-ghost]")) return;
          const page = pageAt(e, overTile);
          const next = { id: d.id, list: over.list.profile_id, tile: onto[0].id, cell: page.dataset.page ?? onto[0].id, side: sideOf(e, page) };
          return setJoin((j) => (j && j.id === next.id && j.cell === next.cell && j.side === next.side ? j : next));
        }
        setJoin(null);
        // Over the carried tile itself: where it is.
        const own = over.tiles.findIndex((tile) => tile[0].id === overTile.dataset.fav);
        const index = onto ? (sideOf(e, overTile) === "left" ? k : k + 1) : own >= 0 ? own : null;
        if (index !== null) setPlace((p) => (p?.id === d.id && p.list === over.list.profile_id && p.index === index ? p : { id: d.id, list: over.list.profile_id, index }));
      }}
      onDragLeave={(e) => { if (!e.currentTarget.contains(e.relatedTarget as Node)) leave(); }}
      onDrop={(e) => {
        e.preventDefault();
        const d = dragging();
        const joined = listOf(join?.list)?.list;
        if (takes(d) && join?.id === d.id && joined) {
          // Beside the page it joins, in that list, then into a split with it.
          const items = joined.items.filter((t) => t.id !== d.id);
          const at = items.findIndex((t) => t.id === join.cell) + (join.side === "right" ? 1 : 0);
          send({ cmd: "move_tab", id: d.id, space: ctx.spaceId, section: "favorites", index: at });
          send({ cmd: "split_insert", target: join.cell, tab: d.id, side: join.side });
        } else if (takes(d)) {
          // The index counts the list without what moves, as the app takes it
          // out first: the place of the tile it lands before (where the first
          // of its pages stands in the list), else the end.
          const to = place?.id === d.id ? place : null;
          const into = listOf(to?.list) ?? grid.at(-1);
          if (into) {
            const moved = movedIds(d);
            const items = into.list.items.filter((t) => !moved.includes(t.id));
            const tile = to?.list === into.list.profile_id ? without(into.tiles, moved)[to.index] : undefined;
            send({ cmd: "move_tab", id: d.id, space: ctx.spaceId, section: "favorites", index: tile ? items.findIndex((t) => tile.includes(t)) : items.length, split: d.pair });
          }
        }
        leave();
        endDrag();
      }}
      // A tile carried off and dropped elsewhere.
      onDragEnd={() => { leave(); endDrag(); }}
    >
      {grid.map(({ list, tiles }) => (
        <Favorites
          key={list.profile_id}
          ctx={ctx}
          list={list}
          tiles={tiles}
          flow={flow}
          before={before?.list === list.profile_id ? before.index : null}
          joining={joining?.list === list.profile_id ? joining : null}
          color={(tab) => profileColor(profiles, profileOf(tab) ?? "")}
          profile={(tab) => (mixed ? (profileName(profile(profileOf(tab))) ?? t("sidebar.profile.fallback")) : undefined)}
        />
      ))}
      {tipped && (
        <div ref={label} className="fav-tip" style={{ top: tipped.y }} aria-hidden>
          <span className="truncate">{tipped.name}</span>
          {tipped.profile && <span className="fav-tip-profile" style={tipped.color ? { background: tipped.color } : undefined}>{tipped.profile}</span>}
          {tipped.notes.map((note) => <span key={note} className="fav-tip-note">{note}</span>)}
        </div>
      )}
    </div>
  );
}

/** What one tile of the favorites shows: a favorite, or the favorites of one split. */
type Tile = [TabItem, ...TabItem[]];

/** On tile `el` and not at its left or right edge: where a dropped tab joins it in a split. */
function overMiddle(e: React.DragEvent, el: HTMLElement): boolean {
  const r = el.getBoundingClientRect();
  const x = e.clientX - r.left;
  return x > 10 && x < r.width - 10;
}

/**
 * The page of tile `el` nearest to the pointer: one of a split's halves (also
 * from the gap between two of them), or the tile itself for a single favorite.
 */
function pageAt(e: React.DragEvent, el: HTMLElement): HTMLElement {
  const off = (page: HTMLElement) => {
    const r = page.getBoundingClientRect();
    return Math.max(r.left - e.clientX, e.clientX - r.right, 0);
  };
  return [...el.querySelectorAll<HTMLElement>("[data-page]")].reduce<HTMLElement | null>((best, page) => (best && off(best) <= off(page) ? best : page), null) ?? el;
}

/** `tabs` as the one tile they make; none without a tab. */
function asTile(tabs: TabItem[]): Tile[] {
  const [first, ...rest] = tabs;
  return first ? [[first, ...rest]] : [];
}

/** The tiles of `list`: the favorites of one split are one tile, where the first of them stands, with its pages in reading order. */
function favoriteTiles(state: UiState, list: FavoriteList, profileOf: (tab: TabItem) => string | undefined): Tile[] {
  return list.items.flatMap((t) => {
    const split = state.splits.find((s) => splitIds(s).includes(t.id));
    if (!split) return asTile([t]);
    // Only favorites of one profile are one item of a split (`split_group` in the app).
    const pages = splitIds(split).flatMap((id) => list.items.find((x) => x.id === id && profileOf(x) === profileOf(t)) ?? []);
    return list.items.find((x) => pages.includes(x)) === t ? asTile(pages) : [];
  });
}

/** `tiles` but those of what is carried (`moved`, from `movedIds`). */
function without(tiles: Tile[], moved: string[]): Tile[] {
  return tiles.filter((tile) => !moved.includes(tile[0].id));
}

/**
 * The tiles of the favorites: an icon per favorite, in the one grid
 * (`FavoriteLists`, which takes the drags). `before` is the
 * place a line marks for what is carried, before tile `before` of the
 * others, `joining` the tile it would join. `profile` is the profile's name
 * where the tiles say which one they are of, `color` its colour on each tile.
 */
function Favorites({ ctx, list, tiles, flow, before, joining, profile: profileOf, color: colorOf }: { ctx: RowContext; list: FavoriteList; tiles: Tile[]; flow: FavFlow; before: number | null; joining: FavJoin | null; profile: (tab: TabItem) => string | undefined; color: (tab: TabItem) => string | undefined }) {
  const { state } = ctx;
  const d = dragging();
  const moved = d ? movedIds(d) : [];
  const others = without(tiles, moved);
  // Before the tile it stands before anyway: nothing to mark.
  const own = tiles.findIndex((tile) => moved.includes(tile[0].id));
  const mark = before === null || before === own ? null : others[before] ? { tile: others[before][0].id, side: "left" } : { tile: others.at(-1)?.[0].id, side: "right" };
  // A tile has no room for its name: it is edited in a row under the tiles.
  const renamed = list.items.find((t) => t.id === ctx.renaming);
  return (<>
    {tiles.map((tile) => {
      const page = (fav: TabItem) => {
        const profile = profileOf(fav);
        const color = colorOf(fav);
        const rt = state.runtime[fav.id];
        const unread = rt?.unread_count;
        const notes = [fav.panel && t("sidebar.favorites.panel"), rt?.shared && t("sidebar.favorites.shared"), unread && t("sidebar.tab_row.unread", { count: unread })].filter((note): note is string => !!note);
        return {
          "data-active": state.active_tab === fav.id || state.web_panel === fav.id || undefined,
          "data-unloaded": !rt?.loaded || undefined,
          "data-shared": rt?.shared || undefined,
          onClick: () => send(fav.panel ? { cmd: "toggle_web_panel", id: fav.id } : { cmd: "activate_tab", id: fav.id }),
          onContextMenu: (e: React.MouseEvent) => { e.preventDefault(); flow.noTip(); ctx.openMenu(e.clientX, e.clientY, tabMenu(ctx, fav, "favorites", { x: e.screenX, y: e.screenY })); },
          // The name and the profile show in a label of the lists' own, sooner than the system's would.
          // The slim sidebar has no room for it: the system's label there.
          onMouseEnter: (e: React.MouseEvent<HTMLElement>) => !ctx.slim && flow.tip(fav, e.currentTarget, profile, color, notes),
          onMouseLeave: flow.noTip,
          title: ctx.slim ? [fav.title || hostOf(fav.url), profile, ...notes].filter(Boolean).join(" · ") : undefined,
          "aria-label": [fav.title || hostOf(fav.url), profile, ...notes].filter(Boolean).join(" · "),
          children: <><Favicon url={fav.url} src={rt?.favicon} loading={rt?.loading} />{!!unread && <span className="fav-unread" aria-hidden>{countLabel(unread)}</span>}</>,
        };
      };
      const [lead] = tile;
      const color = colorOf(lead);
      const drag = {
        "data-profile": color ? true : undefined,
        style: color ? { ["--profile" as string]: color } : undefined,
        "data-fav": lead.id,
        "data-list": list.profile_id,
        "data-carried": moved.includes(lead.id) || undefined,
        draggable: true,
      };
      const joined = joining?.tile === lead.id ? joining : null;
      const carried = joined && findTab(state, joined.id);
      // Where the carried tile would go: a line in the gap beside this one.
      const line = mark?.tile === lead.id && <span className="fav-insert" data-side={mark.side} />;
      if (tile.length === 1 && !joined) {
        const { children, ...props } = page(lead);
        return <button key={lead.id} className="fav no-drag" data-panel={lead.panel || undefined} {...drag} onDragStart={(e) => { flow.noTip(); startDrag(e, { kind: "tab", id: lead.id }); }} {...props}>{children}{line}</button>;
      }
      // A split: one tile with a half per page. It drags as one item.
      const ids = tile.map((x) => x.id);
      return (
        <div
          key={lead.id}
          className="fav fav-split no-drag"
          data-on-screen={ids.includes(state.active_tab ?? "") || undefined}
          data-wide={tile.length > 2 || undefined}
          {...drag}
          onDragStart={(e) => { flow.noTip(); startDrag(e, tile.length === 1 ? { kind: "tab", id: lead.id } : { kind: "tab", id: lead.id, pair: true, group: ids }); }}
        >
          {tile.map((x) => {
            const own = <button key={x.id} className="fav-page" data-page={x.id} {...page(x)} />;
            if (joined?.cell !== x.id || !carried) return own;
            const ghost = <span key="ghost" className="fav-page" data-ghost><Favicon url={carried.url} src={state.runtime[carried.id]?.favicon} /></span>;
            return joined.side === "left" ? [ghost, own] : [own, ghost];
          })}
          {line}
        </div>
      );
    })}
    {renamed && (
      <div className="row fav-rename">
        <Favicon url={renamed.url} src={state.runtime[renamed.id]?.favicon} />
        <RenameInput
          value={renamed.title}
          label={t("sidebar.favorites.rename_label", { name: renamed.title || hostOf(renamed.url) })}
          onCommit={(title, from) => {
            // Left as it was: no rename, so the title keeps following the page.
            if (title !== from) send({ cmd: "rename_tab", id: renamed.id, title });
            ctx.setRenaming(null);
          }}
          onCancel={() => ctx.setRenaming(null)}
        />
      </div>
    )}
  </>);
}

export function TabRow({ ctx, tab, section, index, folderId, onDropAt }: {
  ctx: RowContext;
  tab: TabItem;
  section: Section;
  index: number;
  folderId?: string;
  onDropAt: (index: number) => void;
}) {
  // A split shows as one row, in place of its first page's row.
  if (ctx.inSplit.has(tab.id)) {
    const split = ctx.splitAt.get(tab.id);
    return split ? <SplitRow ctx={ctx} split={split} owner={tab.id} index={index} folderId={folderId} onDropAt={onDropAt} /> : null;
  }
  const place = section === "today" ? ctx.trees.get(tab.id) : undefined;
  return (
    <TabRowInner
      tab={tab}
      rt={ctx.state.runtime[tab.id]}
      active={ctx.state.active_tab === tab.id || ctx.state.web_panel === tab.id}
      selected={ctx.selection.ids.has(tab.id)}
      renaming={ctx.renaming === tab.id}
      section={section}
      index={index}
      folderId={folderId}
      snoozable={isSmartItem(ctx.state, tab, folderId)}
      shareTarget={ctx.state.share_targets.includes(tab.id)}
      isolated={isolated(ctx.state, ctx.spaceId, tab)}
      otherProfile={otherProfile(ctx.state, ctx.spaceId, tab)}
      archives={section === "today" && !closesUnkept(ctx.state, ctx.spaceId, tab)}
      unloadsFirst={ctx.state.settings.unload_before_archive}
      depth={place?.depth ?? 0}
      branch={place?.branch ?? 0}
      folded={place?.folded ?? 0}
      // Only while the menu's choice is what makes the tree.
      treeMark={!!place && tab.tree === true && !tab.tree_parent && !ctx.state.settings.link_trees}
      ctx={ctx}
      onDropAt={onDropAt}
    />
  );
}

/** The tabs that are chosen themselves (not through their folder), in the order of the sidebar: what a drag of one of them moves. */
function carried(ctx: RowContext): string[] {
  const space = ctx.state.sidebar.spaces.find((sp) => sp.id === ctx.spaceId);
  return chosen(space, ctx.selection.ids).tabs.map((x) => x.id).filter((id) => ctx.selection.ids.has(id));
}

/**
 * An isolated tab: one of an ordinary space with a profile of its own, so it
 * shares cookies and storage with nothing but what it opens. `"kept"` once
 * its data is kept, `"forgotten"` while it goes with the tab, `null` for any
 * other tab (the private space's are all isolated, and not marked).
 */
function isolated(state: UiState, spaceId: string, tab: TabItem): Isolation {
  if (!tab.profile_id || spaceId === state.private_space) return null;
  const profile = state.sidebar.profiles.find((p) => p.id === tab.profile_id);
  return profile?.isolated ? (profile.ephemeral ? "forgotten" : "kept") : null;
}

type Isolation = "kept" | "forgotten" | null;

/**
 * The profile a tab or a peek runs in when it is a lasting one other than its space's:
 * the Chrome Web Store opened for another profile, a favorite's site opened
 * by a link from another app. `undefined` for any other page (one with a
 * profile of its own is `isolated`).
 */
export function otherProfile(state: UiState, spaceId: string, page: { profile_id?: string | null }) {
  if (!page.profile_id || spaceId === state.private_space) return undefined;
  const profile = state.sidebar.profiles.find((p) => p.id === page.profile_id);
  const space = state.sidebar.spaces.find((sp) => sp.id === spaceId);
  return profile && !profile.isolated && profile.id !== space?.profile_id ? profile : undefined;
}

interface InnerProps {
  tab: TabItem;
  rt: TabRuntime | undefined;
  active: boolean;
  /** Chosen together with other tabs (`selection.ts`). */
  selected: boolean;
  renaming: boolean;
  /** An item its smart folder got from its source: the row offers snooze in place of close. */
  snoozable: boolean;
  /** A page shares another tab: the row offers to share this one instead. */
  shareTarget: boolean;
  /** Runs in a profile of its own (`isolated`): its icon sits in a dashed frame. */
  isolated: Isolation;
  /** Runs in another profile than its space (`otherProfile`): the row names it after the title. */
  otherProfile: Snapshot["profiles"][number] | undefined;
  /** A Today tab that goes to the archive when closed (`closesUnkept`): its button is the archive box (the minus while loaded, with `unloadsFirst`), else a ×. */
  archives: boolean;
  /** "Unload Today tabs before archiving": such a tab's button is a minus while its page is loaded. */
  unloadsFirst: boolean;
  /** How deep the Today tab is in its tree, how many tabs its branch holds and how many of those its collapse hides (`trees.ts`). */
  depth: number;
  branch: number;
  folded: number;
  /** A tree started from the tab's menu: the tree mark shows. */
  treeMark: boolean;
  section: Section;
  index: number;
  folderId?: string;
  ctx: RowContext;
  onDropAt: (index: number) => void;
}

// Re-render only when this row's own data changes, or what its menu reads
// (spaces, the active tab, the pages on screen).
const TabRowInner = memo(
  function TabRowInner({ tab, rt, active, selected, renaming, snoozable, shareTarget, isolated, otherProfile, archives, unloadsFirst, depth, branch, folded, treeMark, section, index, folderId, ctx, onDropAt }: InnerProps) {
    // `left`/`right`: a tab hovers the middle and would open beside this one.
    const [over, setOver] = useState<"before" | "after" | Side | null>(null);
    // The user picks a time of their own to snooze until, in the title's place.
    const [pickingTime, setPickingTime] = useState(false);
    const rowEnd = useRowEnd(tab, section, !!rt?.loaded, archives, unloadsFirst, snoozable);
    const hover = useRef<number | undefined>(undefined);
    // A row that goes away while the pointer rests on its button opens no menu.
    useEffect(() => () => window.clearTimeout(hover.current), []);
    const openSnooze = (button: HTMLElement) => {
      window.clearTimeout(hover.current);
      const r = button.getBoundingClientRect();
      ctx.openMenu(r.left, r.bottom + 4, snoozeMenu(tab, () => setPickingTime(true)));
    };
    const awayFromHome = section !== "today" && !!tab.home_url && tab.home_url !== tab.url;
    const icon = <Favicon url={tab.url} src={rt?.favicon} loading={rt?.loading} />;
    // A box of its own around the icon: an isolated tab, in every sidebar width.
    const ownIcon = isolated ? <span className="isolated-frame" title={t(`sidebar.tab_row.isolated_${isolated}`)}>{icon}</span> : icon;
    // A tab with a branch: hovering turns its icon into the arrow that
    // collapses the branch or shows it again. Not in the slim sidebar,
    // where the icon is all there is to click.
    const branchLabel = !tab.collapsed ? t("sidebar.tab_row.collapse_branch")
      : folded > 0 ? t("sidebar.tab_row.expand_branch", { count: folded })
      : t("sidebar.tab_menu.expand_branch");
    const branchIcon = branch > 0 && !ctx.slim ? (
      <button
        className="branch-btn"
        title={branchLabel}
        aria-label={branchLabel}
        aria-expanded={!tab.collapsed}
        onClick={(e) => { e.stopPropagation(); send({ cmd: "set_collapsed", id: tab.id, collapsed: !tab.collapsed }); }}
      >
        {ownIcon}
        <span className="branch-arrow">{tab.collapsed ? <ChevronRight width={13} height={13} /> : <ChevronDown width={13} height={13} />}</span>
      </button>
    ) : ownIcon;
    const joining = over === "left" || over === "right" ? findTab(ctx.state, dragging()?.id) : null;
    const preview = joining && [<SplitCell key={tab.id} tab={tab} rt={rt} />, <SplitCell key="ghost" tab={joining} rt={ctx.state.runtime[joining.id]} ghost />];

    return (
      <div
        className={"row drop"}
        data-active={active || undefined}
        data-selected={selected || undefined}
        data-select={snoozable ? undefined : tab.id}
        data-dev={(rt?.dev?.local && ctx.state.settings.developer.enabled) || undefined}
        data-unloaded={!rt?.loaded || undefined}
        data-before={over === "before" || undefined}
        data-after={over === "after" || undefined}
        data-split-preview={joining ? true : undefined}
        draggable={!renaming}
        onDragStart={(e) => {
          // One of several chosen tabs carries them all (`selection.ts`); a
          // chosen folder stays where it is, with its tabs.
          const together = selected ? carried(ctx) : [];
          startDrag(e, together.length > 1 ? { kind: "tab", id: tab.id, group: together, several: true } : { kind: "tab", id: tab.id });
        }}
        onDragEnd={endDrag}
        onDragOver={(e) => {
          const d = dragging();
          if (!d || d.id === tab.id) return;
          // A folder goes among pinned items, but not into itself.
          if (d.kind === "folder" && (section !== "pinned" || (folderId && !takesFolder(ctx.state, folderId, d.id)))) return;
          e.preventDefault();
          // Middle of another tab: preview the pair, the new tab on the half
          // under the pointer. Edges: reorder.
          if (splittable(d) && overRowMiddle(e)) setOver(sideOf(e));
          else setOver(dropIndex(e, index) === index ? "before" : "after");
        }}
        onDragLeave={(e) => !e.currentTarget.contains(e.relatedTarget as Node) && setOver(null)}
        onDrop={(e) => {
          e.preventDefault();
          const d = dragging();
          const side = over === "left" || over === "right" ? over : null;
          setOver(null);
          if (d && d.id !== tab.id) {
            if (side && splittable(d)) {
              // Onto a pinned tab: pinned beside it, so the split is kept as one item.
              if (section === "pinned" && !snoozable) onDropAt(side === "left" ? index : index + 1);
              send({ cmd: "split_insert", target: tab.id, tab: d.id, side });
            } else onDropAt(dropIndex(e, index));
          }
          endDrag();
        }}
        onClick={(e) => {
          if (renaming) return;
          // With Ctrl, ⌘ or Shift the click chooses the tab, not opens it
          // (`selection.ts`). An item of a smart folder is its source's: it
          // is not chosen.
          if (snoozable) ctx.selection.clear();
          else if (ctx.selection.click(e, tab.id)) return;
          // A pinned tab that opens as a web panel: the click opens and closes it.
          if (tab.panel && section === "pinned") send({ cmd: "toggle_web_panel", id: tab.id });
          else if (e.altKey) send({ cmd: "add_split", id: tab.id });
          else send({ cmd: "activate_tab", id: tab.id });
        }}
        onDoubleClick={(e) => {
          // Two quick clicks on mute, close or back are not a rename.
          if (!(e.target instanceof Element && e.target.closest("button"))) ctx.setRenaming(tab.id);
        }}
        // Not from the rename or time field (a middle click pastes there on Linux).
        {...(renaming || pickingTime ? {} : middleClick(rowEnd.end))}
        onMouseLeave={rowEnd.leave}
        onContextMenu={(e) => {
          e.preventDefault();
          // On one of several chosen tabs: the menu of them all. Elsewhere the menu is the row's, and nothing stays chosen.
          if (selected && ctx.selection.ids.size > 1) return ctx.openMenu(e.clientX, e.clientY, selectionMenu(ctx));
          ctx.selection.clear();
          ctx.openMenu(e.clientX, e.clientY, tabMenu(ctx, tab, section, { x: e.screenX, y: e.screenY }, snoozable));
        }}
        title={ctx.slim ? `${tab.title || hostOf(tab.url)}\n${tab.url}` : tab.url}
        data-folder={folderId}
        style={depth > 0 && !ctx.slim ? { marginLeft: treeIndent(depth) } : undefined}
      >
        {preview ? (
          over === "left" ? preview.reverse() : preview
        ) : (<>
          {awayFromHome ? (
            // A pinned tab away from its pinned page: hovering turns the icon into "back".
            <button
              className="home-btn"
              title={t("sidebar.tab_row.back_to_home", { host: hostOf(tab.home_url!) })}
              aria-label={t("sidebar.tab_row.back_to_home_label", { host: hostOf(tab.home_url!) })}
              onClick={(e) => { e.stopPropagation(); send({ cmd: "reset_tab", id: tab.id }); }}
            >
              {ownIcon}
              <span className="home-arrow"><HomeArrow width={13} height={13} /></span>
            </button>
          ) : (
            branchIcon
          )}
          {pickingTime ? (
            <SnoozeUntilInput
              onCommit={(until) => {
                setPickingTime(false);
                send({ cmd: "smart_snooze", id: tab.id, until });
              }}
              onCancel={() => setPickingTime(false)}
            />
          ) : renaming ? (
            <RenameInput
              value={tab.title}
              onCommit={(title, from) => {
                // Left as it was: no rename, so the title keeps following the page.
                if (title !== from) send({ cmd: "rename_tab", id: tab.id, title });
                ctx.setRenaming(null);
              }}
              onCancel={() => ctx.setRenaming(null)}
            />
          ) : (
            <span className="title" data-unread={tab.unread || undefined}>
              {awayFromHome && <span className="away-slash" aria-hidden>/</span>}
              {tab.title || hostOf(tab.url)}
            </span>
          )}
          {otherProfile && !renaming && !pickingTime && (
            <ProfileBadge profiles={ctx.state.sidebar.profiles} profile={otherProfile} title={(name) => t("sidebar.tab_row.other_profile", { name })} />
          )}
          {((rt?.media?.playing && !rt.media.silent) || rt?.muted) && (
            <button className="slot" title={rt.muted ? t("sidebar.tab_row.unmute") : t("sidebar.tab_row.mute")} onClick={(e) => { e.stopPropagation(); send({ cmd: "set_muted", id: tab.id, muted: !rt.muted }); }}>
              {rt.muted ? <SpeakerOff width={14} height={14} /> : <Speaker width={14} height={14} />}
            </button>
          )}
          {rt?.shared && (
            <span className="shared" title={t("sidebar.tab_row.shared")} role="img" aria-label={t("sidebar.tab_row.shared_label")}>
              <ScreenShareIcon width={13} height={13} />
            </span>
          )}
          {!!rt?.dev?.errors && !active && (
            <span className="dev-errors" title={t("sidebar.tab_row.console_errors", { count: rt.dev.errors })} aria-label={t("sidebar.tab_row.console_errors_label", { count: rt.dev.errors })}>{countLabel(rt.dev.errors)}</span>
          )}
          {tab.panel && section === "pinned" && (
            <span className="panel-mark" data-open={active || undefined} title={t("sidebar.tab_row.web_panel")} aria-label={t("sidebar.tab_row.web_panel")} />
          )}
          {tab.collapsed && folded > 0 && section === "today" && (
            <span className="branch-count" aria-hidden>{folded}</span>
          )}
          {treeMark && (
            <span className="tree-mark" title={t("sidebar.tab_row.tree")} aria-label={t("sidebar.tab_row.tree")}>
              <TreeIcon width={12} height={12} />
            </span>
          )}
          {tab.keep_active && section === "today" && (
            <span className="kept" title={t("sidebar.tab_row.kept_active")} aria-label={t("sidebar.tab_row.kept_active_label")}>
              <KeepActiveIcon width={12} height={12} />
            </span>
          )}
          {/* The site's unread count; the row's hover button takes its place on hover. */}
          <UnreadCount count={rt?.unread_count} />
          {shareTarget && (
            // Beside close, as Chromium's "Share this tab instead".
            <button
              className="close share-instead"
              title={t("sidebar.tab_row.share_instead")}
              aria-label={t("sidebar.tab_row.share_instead")}
              onClick={(e) => { e.stopPropagation(); send({ cmd: "share_tab_instead", id: tab.id }); }}
            >
              <ScreenShareIcon width={14} height={14} />
            </button>
          )}
          {snoozable ? (
            // Opens on a click, or by itself when the pointer rests on it.
            !pickingTime && (
              <button
                className="close"
                title={t("sidebar.snooze.button")}
                aria-label={t("sidebar.snooze.button")}
                aria-haspopup="menu"
                onClick={(e) => { e.stopPropagation(); openSnooze(e.currentTarget); }}
                onDoubleClick={(e) => e.stopPropagation()}
                onMouseEnter={(e) => {
                  const button = e.currentTarget;
                  hover.current = window.setTimeout(() => openSnooze(button), SNOOZE_HOVER_MS);
                }}
                onMouseLeave={() => window.clearTimeout(hover.current)}
              >
                <SnoozeIcon width={14} height={14} />
              </button>
            )
          ) : rowEnd.kind && <EndButton kind={rowEnd.kind} onEnd={rowEnd.end} size={14} />}
        </>)}
      </div>
    );
  },
  (a, b) =>
    a.tab === b.tab && a.rt === b.rt && a.active === b.active && a.renaming === b.renaming &&
    // A chosen row's menu is that of all the chosen tabs.
    a.selected === b.selected && (!a.selected || a.ctx.selection.ids === b.ctx.selection.ids) && a.snoozable === b.snoozable && a.shareTarget === b.shareTarget && a.isolated === b.isolated && a.otherProfile === b.otherProfile && a.archives === b.archives && a.unloadsFirst === b.unloadsFirst &&
    a.depth === b.depth && a.branch === b.branch && a.folded === b.folded && a.treeMark === b.treeMark &&
    a.section === b.section && a.index === b.index && a.folderId === b.folderId &&
    a.ctx.spaceId === b.ctx.spaceId && a.ctx.state.sidebar.spaces === b.ctx.state.sidebar.spaces &&
    a.ctx.state.active_tab === b.ctx.state.active_tab && a.ctx.state.panes === b.ctx.state.panes,
);

/**
 * Title editor in place of a title: Return or leaving the field saves, Esc
 * cancels (and goes no further: it would also hide the floating sidebar).
 * `onCommit` also gets the title the edit started from (`value` may have
 * followed the page since). `label` names the field where no title stood.
 */
export function RenameInput({ value, label, onCommit, onCancel }: { value: string; label?: string; onCommit: (title: string, from: string) => void; onCancel: () => void }) {
  const [from] = useState(value);
  return (
    <input
      autoFocus
      className="rename"
      aria-label={label}
      defaultValue={from}
      onBlur={(e) => onCommit(e.currentTarget.value, from)}
      onKeyDown={(e) => {
        if (e.key === "Enter") e.currentTarget.blur();
        if (e.key === "Escape") {
          e.stopPropagation();
          onCancel();
        }
      }}
    />
  );
}

/**
 * A date and time to snooze until, in place of a title: Return snoozes (a
 * time that is not ahead is refused), Esc or leaving the field cancels.
 * Starts at tomorrow, 9:00.
 */
function SnoozeUntilInput({ onCommit, onCancel }: { onCommit: (until: number) => void; onCancel: () => void }) {
  const now = new Date();
  const start = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1, 9);
  return (
    <input
      autoFocus
      type="datetime-local"
      className="rename"
      aria-label={t("sidebar.snooze.until_label")}
      defaultValue={localInputValue(start)}
      min={localInputValue(now)}
      onClick={(e) => e.stopPropagation()}
      onDoubleClick={(e) => e.stopPropagation()}
      onBlur={onCancel}
      onKeyDown={(e) => {
        if (e.key === "Enter") {
          const at = new Date(e.currentTarget.value).getTime();
          if (at > Date.now()) onCommit(Math.floor(at / 1000));
        }
        if (e.key === "Escape") {
          e.stopPropagation();
          onCancel();
        }
      }}
    />
  );
}

/** A snoozed item of smart folder `folderId`, shown while the folder shows them: when it wakes, and a button to wake it now. */
function SnoozedRow({ folderId, item }: { folderId: string; item: Snoozed }) {
  const until = wakeLabel(item.until);
  return (
    <div className="row snoozed" title={`${item.url}\n${item.until === undefined ? t("sidebar.snooze.snoozed") : t("sidebar.snooze.snoozed_until", { time: new Date(item.until * 1000).toLocaleString(language) })}`}>
      <Favicon url={item.url} />
      <span className="title">{item.title || hostOf(item.url)}</span>
      <span className="meta">{until}</span>
      <button className="close" title={t("sidebar.snooze.wake_now")} aria-label={t("sidebar.snooze.wake_now")} onClick={(e) => !movedUnder(e) && send({ cmd: "smart_wake", id: folderId, url: item.url })}>
        <WakeIcon width={14} height={14} />
      </button>
    </div>
  );
}

/**
 * May folder `dragged` go into folder `target`? Not into itself or a folder
 * inside it, and not into a smart folder, which lists what its service has.
 */
function takesFolder(state: UiState, target: string, dragged: string): boolean {
  if (target === dragged) return false;
  const holds = (nodes: SidebarNode[]): boolean => nodes.some((n) => n.kind === "folder" && (n.id === target || holds(n.children)));
  const moved = findFolder(state, dragged)?.folder;
  return !findFolder(state, target)?.folder.smart && !(moved && holds(moved.children));
}

/** A folder's row with what it holds below; `parentId`: the folder it is in. */
export function FolderRow({ ctx, folder, index, depth, parentId, onDropAt }: { ctx: RowContext; folder: Folder; index: number; depth: number; parentId?: string; onDropAt: (index: number) => void }) {
  const [open, setOpen] = useState(() => localStorage.getItem("folder:" + folder.id) !== "closed");
  const selected = ctx.selection.ids.has(folder.id);
  // The app skips the tabs of closed folders on Ctrl+Tab.
  useEffect(() => {
    send({ cmd: "set_folder_open", id: folder.id, open });
  }, [folder.id, open]);
  // Where a dragged tab or folder would go: into this folder, or beside it.
  const [over, setOver] = useState<"before" | "inside" | "after" | null>(null);
  // Where the menu opened: the icon picker opens there too.
  const menuAt = useRef({ x: 0, y: 0 });
  const renaming = ctx.renaming === folder.id;
  const toggle = () => {
    setOpen((o) => {
      localStorage.setItem("folder:" + folder.id, o ? "closed" : "open");
      return !o;
    });
  };
  const count = countTabs(folder.children);
  const smart = folder.smart;
  const snoozed = smart?.snoozed ?? [];
  // Whether the folder lists its snoozed items below the others.
  const [showSnoozed, setShowSnoozed] = useState(() => localStorage.getItem("snoozed:" + folder.id) === "shown");
  const toggleSnoozed = () => {
    setShowSnoozed((shown) => {
      localStorage.setItem("snoozed:" + folder.id, shown ? "hidden" : "shown");
      return !shown;
    });
  };
  const status = smart ? ctx.state.smart[folder.id] : undefined;
  const unread = smart && !open && folder.children.some((n) => n.kind === "tab" && n.unread);
  const settings = () => send({ cmd: "smart_folder_dialog", id: folder.id });
  const glyph = glyphFor(folder.icon);
  const changeIcon = (x: number, y: number) =>
    ctx.pickIcon({ x, y }, glyph ?? undefined, (g) => send({ cmd: "set_folder_icon", id: folder.id, icon: g }), true);
  const menu = menuOf({
    page: [
      smart && status?.needs_approval && { label: t("sidebar.folder_menu.turn_on"), onClick: () => send({ cmd: "smart_allow", id: folder.id }) },
      smart && { label: t("sidebar.folder_menu.refresh"), onClick: () => send({ cmd: "smart_refresh", id: folder.id }) },
      smart ? { label: t("sidebar.folder_menu.smart_settings"), onClick: settings } : { label: t("sidebar.folder_menu.make_smart"), onClick: settings },
      { label: t("sidebar.folder_menu.copy_share_link"), onClick: () => send({ cmd: "share_folder", id: folder.id }) },
    ],
    // To the top of Pinned there.
    place: [
      // A bookmark folder beside it or in its place, with what it holds. A smart folder fills itself.
      !smart && { label: t("sidebar.folder_menu.add_to_bookmarks"), onClick: () => send({ cmd: "add_bookmark", id: folder.id }) },
      !smart && { label: t("sidebar.folder_menu.move_to_bookmarks"), onClick: () => send({ cmd: "move_to_bookmarks", id: folder.id }) },
      moveRow(ctx, (sp) => send({ cmd: "move_folder", id: folder.id, space: sp.id, index: 0 })),
    ],
    view: [{ label: open ? t("sidebar.folder_menu.collapse") : t("sidebar.folder_menu.expand"), onClick: toggle }],
    edit: [
      { label: t("sidebar.folder_menu.rename"), onClick: () => ctx.setRenaming(folder.id) },
      { label: t("sidebar.folder_menu.change_icon"), onClick: () => changeIcon(menuAt.current.x, menuAt.current.y) },
      !smart && {
        label: t("sidebar.folder_menu.new_folder_inside"),
        onClick: () => {
          send({ cmd: "new_folder", title: "", parent: folder.id });
          if (!open) toggle();
        },
      },
    ],
    remove: smart
      ? [
          { label: t("sidebar.folder_menu.stop_updating"), onClick: () => send({ cmd: "smart_unlink", id: folder.id }) },
          { label: t("sidebar.folder_menu.delete_with_items"), danger: true, onClick: () => send({ cmd: "delete_folder", id: folder.id }) },
        ]
      : [{ label: t("sidebar.folder_menu.delete_keep_tabs"), onClick: () => send({ cmd: "delete_folder", id: folder.id }) }],
  });
  const title = smart && status
    ? status.error ?? (status.updated_at ? t("sidebar.folder_row.smart_updated", { ago: ago(status.updated_at) }) : t("sidebar.folder_row.smart"))
    : undefined;
  return (
    <div>
      <div
        className="row drop"
        data-selected={selected || undefined}
        data-select={smart ? undefined : folder.id}
        data-active={over === "inside" || undefined}
        data-before={over === "before" || undefined}
        data-after={over === "after" || undefined}
        title={title}
        draggable={!renaming}
        onDragStart={(e) => startDrag(e, { kind: "folder", id: folder.id })}
        onDragEnd={endDrag}
        onDragOver={(e) => {
          const d = dragging();
          if (!d || d.id === folder.id) return;
          if (d.kind === "tab") {
            e.preventDefault();
            return setOver("inside");
          }
          // A folder: the edges place it beside this one, the middle inside.
          // Below an open folder's row its first item follows, so the lower
          // edge means inside as well.
          const inside = takesFolder(ctx.state, folder.id, d.id);
          let zone = rowZone(e);
          if (zone === "after" && open && folder.children.length > 0) zone = "inside";
          if (zone === "inside" && !inside) return setOver(null);
          // Beside this folder is inside its parent, which may be the dragged one.
          if (zone !== "inside" && parentId && !takesFolder(ctx.state, parentId, d.id)) return setOver(null);
          e.preventDefault();
          setOver(zone);
        }}
        onDragLeave={() => setOver(null)}
        onDrop={(e) => {
          e.preventDefault();
          const d = dragging();
          const zone = over;
          setOver(null);
          if (!d || !zone) return;
          if (d.kind === "tab") dropTab(d, { space: ctx.spaceId, section: "pinned", index: 0, folder: folder.id });
          else if (zone === "inside") send({ cmd: "move_folder", id: d.id, index: 0, folder: folder.id });
          else onDropAt(zone === "before" ? index : index + 1);
          endDrag();
        }}
        onClick={(e) => {
          if (renaming || movedUnder(e)) return;
          // With Ctrl, ⌘ or Shift the click chooses the folder and so its tabs;
          // not a smart folder, whose items are its source's.
          if (smart) ctx.selection.clear();
          else if (ctx.selection.click(e, folder.id)) return;
          toggle();
        }}
        onDoubleClick={(e) => !movedUnder(e) && ctx.setRenaming(folder.id)}
        onContextMenu={(e) => {
          e.preventDefault();
          // On one of several chosen rows: the menu of them all.
          if (selected && ctx.selection.ids.size > 1) return ctx.openMenu(e.clientX, e.clientY, selectionMenu(ctx));
          ctx.selection.clear();
          menuAt.current = { x: e.clientX, y: e.clientY };
          ctx.openMenu(e.clientX, e.clientY, menu);
        }}
      >
        <span className="icon-slot" data-smart={smart ? true : undefined}>{glyph ? <Glyph name={glyph} size={16} /> : smart ? <SmartFolderIcon /> : <FolderIcon open={open} />}</span>
        {renaming ? (
          <RenameInput
            value={folder.title}
            onCommit={(title) => {
              send({ cmd: "rename_folder", id: folder.id, title });
              ctx.setRenaming(null);
            }}
            onCancel={() => ctx.setRenaming(null)}
          />
        ) : (
          <span className="title" style={{ fontWeight: 600 }}>{folder.title || t("common.untitled")}</span>
        )}
        {status?.fetching && <span className="spinner" title={t("sidebar.folder_row.refreshing")} />}
        {smart && status?.error && !status.fetching && (
          <button className="slot" title={t("sidebar.folder_row.error", { error: status.error })} aria-label={t("sidebar.folder_row.error_label")} onClick={(e) => { e.stopPropagation(); if (!movedUnder(e)) settings(); }}>
            <WarningIcon width={14} height={14} />
          </button>
        )}
        {unread && <span className="unread-dot" aria-label={t("sidebar.folder_row.new_items")} />}
        {snoozed.length > 0 && (
          <button
            className="slot"
            data-on={showSnoozed || undefined}
            aria-pressed={showSnoozed}
            title={showSnoozed ? t("sidebar.snooze.hide_snoozed", { count: snoozed.length }) : t("sidebar.snooze.show_snoozed", { count: snoozed.length })}
            onClick={(e) => {
              e.stopPropagation();
              if (movedUnder(e)) return;
              toggleSnoozed();
              // Showing them in a collapsed folder opens it.
              if (!showSnoozed && !open) toggle();
            }}
            onDoubleClick={(e) => e.stopPropagation()}
          >
            <SnoozeIcon width={14} height={14} />
          </button>
        )}
        {!open && count > 0 && <span className="meta">{count}</span>}
      </div>
      {open && (
        <div className="folder-kids" style={{ paddingLeft: ctx.slim ? 0 : depth < 2 ? 16 : 8 }}>
          <NodeList ctx={ctx} nodes={folder.children} depth={depth + 1} folderId={folder.id} />
          {showSnoozed && snoozed.map((s) => <SnoozedRow key={s.url} folderId={folder.id} item={s} />)}
        </div>
      )}
    </div>
  );
}

export function countTabs(nodes: SidebarNode[]): number {
  return nodes.reduce((n, x) => n + (x.kind === "tab" ? 1 : countTabs(x.children)), 0);
}

/** How many folders `nodes` hold, folders inside folders included. */
export function countFolders(nodes: SidebarNode[]): number {
  return nodes.reduce((n, x) => n + (x.kind === "folder" ? 1 + countFolders(x.children) : 0), 0);
}

/** What is being dragged goes to place `index` of `nodes`: the pinned items of space `spaceId`, or of its folder `folderId`. */
export function dropAmongPinned(spaceId: string, nodes: SidebarNode[], folderId: string | undefined, index: number) {
  const d = dragging();
  if (!d) return;
  const at = indexAfterTaking(nodes, movedIds(d), index);
  if (d.kind === "tab") dropTab(d, { space: spaceId, section: "pinned", index: at, folder: folderId });
  else send({ cmd: "move_folder", id: d.id, index: at, folder: folderId });
}

export function NodeList({ ctx, nodes, depth, folderId }: { ctx: RowContext; nodes: SidebarNode[]; depth: number; folderId?: string }) {
  const dropTab = (index: number) => dropAmongPinned(ctx.spaceId, nodes, folderId, index);
  return (
    <>
      {nodes.map((n, i) =>
        n.kind === "tab" ? (
          <TabRow key={n.id} ctx={ctx} tab={n} section="pinned" index={i} folderId={folderId} onDropAt={dropTab} />
        ) : (
          <FolderRow key={n.id} ctx={ctx} folder={n} index={i} depth={depth} parentId={folderId} onDropAt={dropTab} />
        ),
      )}
    </>
  );
}

/**
 * A split as one row: its pages side by side in reading order. While it is on
 * screen the row is lit and so is the page in focus. Drop a tab on a page to
 * add it on the half under the pointer. Each page's hover button and middle
 * click are those of its own row (`SplitPage`).
 * A page dragged onto another page of its row takes that place in the order;
 * the layout on screen stays.
 * `owner`, `index`, `onDropAt`: the list slot the row stands in, so the row
 * can be dragged and dropped around like a tab; `folderId`: the pinned
 * folder it stands in.
 */
export function SplitRow({ ctx, split, owner, index, folderId, onDropAt }: { ctx: RowContext; split: SplitNode; owner?: string; index?: number; folderId?: string; onDropAt?: (index: number) => void }) {
  const ids = splitIds(split);
  const onScreen = ids.includes(ctx.state.active_tab ?? "") && ctx.state.panes.length > 1;
  const [over, setOver] = useState<"before" | "after" | { cell: string; side: Side } | null>(null);
  const join = over && typeof over === "object" ? over : null;
  /** The row's own page being dragged: it leaves its place while it is carried. */
  const [lifted, setLifted] = useState<string | null>(null);
  /** The tab a drag would place in this row: an outside tab, or one of the row's own pages. */
  const placing = (d: ReturnType<typeof dragging>) => (d?.pair ? (d.id === owner ? d.cell : undefined) : d?.id);
  const joining = join ? findTab(ctx.state, placing(dragging())) : null;
  const ghost = joining && <SplitCell key="ghost" tab={joining} rt={ctx.state.runtime[joining.id]} ghost />;
  const reorder = (e: React.DragEvent) => index !== undefined && onDropAt && setOver(dropIndex(e, index) === index ? "before" : "after");
  // Pinning the split or adding it to the favorites takes the pages that
  // stand with the row; nothing of the private space is kept.
  const today = !!owner && ctx.state.sidebar.spaces.some((sp) => sp.id === ctx.spaceId && sp.today.some((t) => t.id === owner));
  const kept = !!owner && ctx.state.private_space !== ctx.spaceId;
  // The pages that are tabs of this space: those can be chosen (`selection.ts`).
  const space = ctx.state.sidebar.spaces.find((sp) => sp.id === ctx.spaceId);
  const here = (id: string) => !!space && findTabInSpace(space, id) !== null;
  // A Today tab with a branch shows it again or hides it from here too.
  const branchOf = owner && today ? space?.today.find((t) => t.id === owner) : undefined;
  const place = branchOf && ctx.trees.get(branchOf.id);
  const branch = !!branchOf && (place?.branch ?? 0) > 0;
  const depth = place ? place.depth : 0;
  const menu = (e: React.MouseEvent, id: string) => {
    e.preventDefault();
    ctx.openMenu(e.clientX, e.clientY, menuOf({
      place: [
        kept && !!owner && (today ? { label: t("sidebar.split_menu.pin"), onClick: () => send({ cmd: "pin", id: owner }) } : { label: t("sidebar.split_menu.unpin"), onClick: () => send({ cmd: "unpin", id: owner }) }),
        kept && !!owner && { label: t("sidebar.split_menu.add_to_favorites"), onClick: () => send({ cmd: "move_tab", id: owner, space: ctx.spaceId, section: "favorites", index: 999, split: true }) },
      ],
      view: [
        { label: t("sidebar.tab_menu.remove_from_split"), onClick: () => send({ cmd: "remove_split", id }) },
        { label: t("sidebar.tab_menu.separate_all"), onClick: () => send({ cmd: "separate_all", id }) },
        onScreen && { label: t("sidebar.split_menu.even_out"), onClick: () => send({ cmd: "split_equalize", path: [] }) },
        onScreen && { label: t("sidebar.split_menu.grid"), onClick: () => send({ cmd: "split_grid" }) },
        branch && { label: branchOf.collapsed ? t("sidebar.tab_menu.expand_branch") : t("sidebar.tab_menu.collapse_branch"), onClick: () => send({ cmd: "set_collapsed", id: branchOf.id, collapsed: !branchOf.collapsed }) },
      ],
    }));
  };
  return (
    <div
      className="split-row drop"
      style={depth > 0 && !ctx.slim ? { marginLeft: treeIndent(depth) } : undefined}
      data-on-screen={onScreen || undefined}
      data-before={over === "before" || undefined}
      data-after={over === "after" || undefined}
      draggable={!!owner}
      onDragStart={(e) => {
        if (!owner) return;
        // The row is what drags, but the picture under the pointer is the
        // one page the drag started on: that is the page being placed.
        const cell = document.elementFromPoint(e.clientX, e.clientY)?.closest<HTMLElement>("[data-cell]");
        if (cell) {
          const r = cell.getBoundingClientRect();
          e.dataTransfer.setDragImage(cell, e.clientX - r.left, e.clientY - r.top);
        }
        const id = cell?.dataset.cell;
        startDrag(e, { kind: "tab", id: owner, pair: true, cell: id, group: splitGroup(ctx.state, split, owner) });
        // A frame later, so the picture under the pointer is taken first.
        if (id) requestAnimationFrame(() => setLifted(id));
      }}
      onDragEnd={() => { setLifted(null); setOver(null); endDrag(); }}
      onDragOver={(e) => {
        const d = dragging();
        if (!d) return;
        if (d.pair && d.id === owner) {
          // One of the row's own pages: over another page it takes that place.
          // The row takes the drop anywhere, also on the placeholder or the
          // page's old place: a refused drop makes the picture fly back first.
          if (!d.cell) return;
          e.preventDefault();
          const cell = (e.target as HTMLElement).closest<HTMLElement>("[data-cell]");
          if (cell && cell.dataset.cell !== d.cell) setOver({ cell: cell.dataset.cell!, side: sideOf(e, cell) });
          return;
        }
        if (splittable(d) && overRowMiddle(e) && !ids.includes(d.id)) {
          if (ids.length >= MAX_PANES) return setOver(null); // full: no drop here
          e.preventDefault();
          // Over the placeholder or a gap the preview stays as it is: the
          // placeholder shifts the pages, which must not flip the side.
          const cell = (e.target as HTMLElement).closest<HTMLElement>("[data-cell]");
          if (cell) setOver({ cell: cell.dataset.cell!, side: sideOf(e, cell) });
        } else if (index !== undefined && onDropAt) {
          e.preventDefault();
          reorder(e);
        }
      }}
      onDragLeave={(e) => !e.currentTarget.contains(e.relatedTarget as Node) && setOver(null)}
      onDrop={(e) => {
        e.preventDefault();
        const d = dragging();
        setOver(null);
        setLifted(null);
        const tab = placing(d);
        if (join && tab) {
          // Onto a pinned split: pinned with it.
          if (!d?.pair && owner && !today && index !== undefined && onDropAt) onDropAt(index + 1);
          send({ cmd: d?.pair ? "split_reorder" : "split_insert", target: join.cell, tab, side: join.side });
        }
        else if (d && !(d.pair && d.id === owner) && index !== undefined && onDropAt) onDropAt(dropIndex(e, index));
        endDrag();
      }}
    >
      {ids.map((id) => {
        const tab = findTab(ctx.state, id);
        const list = listOf(ctx.state, id);
        // The carried page shows at its new place only, once there is one.
        if (!tab || !list || (id === lifted && join)) return null;
        const cell = (
          <SplitPage
            key={id}
            ctx={ctx}
            split={split}
            list={list}
            folderId={folderId}
            lifted={id === lifted}
            tab={tab}
            active={onScreen && id === ctx.state.active_tab}
            selected={ctx.selection.ids.has(id)}
            selectable={here(id)}
            onClick={(e) => {
              if (movedUnder(e)) return;
              // A favorite in the split is no tab of the space: it is not chosen.
              if (!here(id)) ctx.selection.clear();
              else if (ctx.selection.click(e, id)) return;
              send({ cmd: "activate_tab", id });
            }}
            onContextMenu={(e) => {
              // On one of several chosen rows: the menu of them all.
              if (ctx.selection.ids.has(id) && ctx.selection.ids.size > 1) {
                e.preventDefault();
                return ctx.openMenu(e.clientX, e.clientY, selectionMenu(ctx));
              }
              ctx.selection.clear();
              menu(e, id);
            }}
          />
        );
        return join?.cell === id ? (join.side === "left" ? [ghost, cell] : [cell, ghost]) : cell;
      })}
    </div>
  );
}

interface CellProps {
  tab: TabItem;
  rt: TabRuntime | undefined;
  active?: boolean;
  /** Chosen together with other rows (`selection.ts`). */
  selected?: boolean;
  /** A tab of the space, which can be chosen; not a favorite that shares the split. */
  selectable?: boolean;
  ghost?: boolean;
  /** Being dragged: its place stays, empty. */
  lifted?: boolean;
  /** The hover button, if any. */
  children?: React.ReactNode;
  onClick?: (e: React.MouseEvent) => void;
  onMouseDown?: (e: React.MouseEvent) => void;
  onAuxClick?: (e: React.MouseEvent) => void;
  onMouseLeave?: () => void;
  onContextMenu?: (e: React.MouseEvent) => void;
}

/**
 * A page of `split`, a tab of `list`: its hover button and a middle click
 * end it as its own row's would (`useRowEnd`). "Remove from split view" in
 * its menu takes it out of the split. A pinned page or favorite counts as
 * loaded while any page of its group is (`splitGroup`): unloading or
 * unpinning it takes the whole group. An item of smart folder `folderId`
 * is unloaded, never unpinned; its snooze stays on a row of its own.
 */
function SplitPage({ ctx, split, list, folderId, tab, ...cell }: { ctx: RowContext; split: SplitNode; list: TabList; folderId?: string } & Pick<CellProps, "tab" | "active" | "selected" | "selectable" | "lifted" | "onClick" | "onContextMenu">) {
  const { state } = ctx;
  const rt = state.runtime[tab.id];
  const today = list.section === "today";
  const archives = today && !closesUnkept(state, list.owner, tab);
  const loaded = today ? !!rt?.loaded : splitGroup(state, split, tab.id).some((id) => state.runtime[id]?.loaded);
  const snoozable = list.section === "pinned" && isSmartItem(state, tab, folderId);
  const { kind, end, leave } = useRowEnd(tab, list.section, loaded, archives, state.settings.unload_before_archive, snoozable);
  return (
    <SplitCell tab={tab} rt={rt} {...cell} {...middleClick(end)} onMouseLeave={leave}>
      {kind && <EndButton kind={kind} onEnd={end} size={12} />}
    </SplitCell>
  );
}

/** One page of a split row; `ghost`: where a dragged tab would land. */
function SplitCell({ tab, rt, active, selected, selectable, ghost, lifted, children, ...events }: CellProps) {
  return (
    <div className="split-cell" data-select={!ghost && selectable ? tab.id : undefined} data-selected={selected || undefined} data-cell={ghost ? undefined : tab.id} data-ghost={ghost || undefined} data-lifted={lifted || undefined} data-active={active || undefined} data-unloaded={!ghost && !rt?.loaded ? true : undefined} title={tab.url} {...events}>
      <Favicon url={tab.url} src={rt?.favicon} loading={rt?.loading} />
      <span className="title">{tab.title || hostOf(tab.url)}</span>
      {!ghost && <UnreadCount count={rt?.unread_count} />}
      {!ghost && rt?.shared && (
        <span className="shared" title={t("sidebar.tab_row.shared")} role="img" aria-label={t("sidebar.tab_row.shared_label")}>
          <ScreenShareIcon width={13} height={13} />
        </span>
      )}
      {children}
    </div>
  );
}

/** A tab open on another device of the sync chain, marked by the device's
 *  icon on the right, which gives way to "Open here" on hover. A click takes
 *  it over: it opens here at the end of Today, where its row was, and its
 *  device closes it at its next sync. */
export function DeviceTabRow({ tab }: { tab: DeviceTab }) {
  const hint = t("sidebar.device_tab.hint", { device: tab.device });
  return (
    <button className="row device-tab w-full" title={hint} onClick={(e) => !movedUnder(e) && send({ cmd: "take_device_tab", id: tab.id })}>
      <Favicon url={tab.url} />
      <span className="title text-left">{tab.title || hostOf(tab.url)}</span>
      <span className="from-device" aria-label={t("sidebar.device_tab.label", { device: tab.device })}>
        <PhoneIcon width={13} height={13} />
      </span>
      <span className="open-here" aria-hidden>{t("sidebar.device_tab.open_here")}</span>
    </button>
  );
}
