# Split view

Split view shows two to four tabs at once in the page area: side by side,
stacked, or both. Every page stays a normal tab with its own history, and
extensions work in each. A split is saved, shows as one row in the sidebar,
and comes back on screen whenever one of its tabs is opened. It can be
pinned or added to the favorites as one item.

## Layout

A split is a small tiling tree. A leaf is a page; an inner node divides its
area into a row (pages side by side) or a column (pages stacked).

- A new page goes left of, right of, above or below an existing page and
  takes half of that page's space. Mixed layouts follow from this, such as
  one tall page beside two stacked ones.
- A split holds at most four pages. A fifth is refused with the notice
  "Split view holds up to four pages".
- All pages of the split on screen count as in use: none of them is
  unloaded or auto-archived.
- Pages are 8 px apart. Sizes are relative, so the layout follows the
  window when it is resized.
- A tab is in at most one split. Adding it to another split takes it out of
  the first, and a split left with one page ends.
- Several splits can exist. The one that holds the active tab is on screen.
- Today tabs, pinned tabs and favorites can share a split. Each keeps its
  place in the sidebar.

## Adding a page

| Way | Result |
|---|---|
| `Cmd+Shift+=`, File → New Split View…, or New Split in the sidebar's + menu | The command bar opens; the pick goes right of the current tab (with no tab open it opens as a tab) |
| Command bar: "Add right split…", "Add left split…", "Add top split…", "Add bottom split…" | The same, on that side |
| "Open in split view" in a tab's menu, or `Option`+click on a tab row | That tab goes right of the current tab |
| Drag a tab onto the page area | Drop zones, see below |
| Drag a tab onto the middle of another tab's row | The two tabs form a split; on a pinned tab's row the dragged tab is pinned beside it |
| Drag a tab or favorite onto a favorite's tile | The two form a split, and the dragged tab becomes a favorite beside it |
| "Open in split view" on a peek | The peeked page becomes a tab right of the current tab |

In the command bar, picking an open tab adds that tab; an address or a
search opens as a new Today tab beside the current one. "Open in split
view" is offered while a tab is open, the chosen tab is not on screen and
fewer than four pages show.

## Drag and drop

- Dragging a tab or favorite out of the sidebar shows drop zones over the
  page area: the visible pages, dimmed. The half of a page nearest to the
  pointer lights up with "Open <title> here"; dropping opens the tab on that
  side of that page. With four pages on screen the zones say that the split
  is full and take no drop.
- A page of the split on screen can be rearranged the same way: drag it
  from the split's row onto the page area. A half of another page moves it
  to that side ("Move <title> here"); the middle of another page lets the
  two trade places ("Swap <title> with <other>"), keeping layout and sizes.
  In the row itself, dropping a page on another page of the row puts it
  before or after that page in the order; the layout on screen stays and
  the pages in between shift by one place.
- In the sidebar, the middle of a tab row is a drop target too. While the
  pointer is over it the row previews the pair, the dragged tab on the half
  under the pointer. On a split row the tab lands left or right of the page
  under the pointer; a full split row takes no drop. The upper and lower
  edge of a row still reorder.

## In the sidebar

- A split is one row with its pages side by side, in reading order. The row
  stands where the first of its pages that belongs to the current space
  would be; the other pages have no row of their own there.
- A split on screen whose pages all live in other spaces shows above the
  Today tabs. One of favorites only is a tile in their list (below).
- While the split is on screen the row is lit and the focused page is
  highlighted.
- Click a page to show the split with that page focused. A page's hover
  button and a middle click are those of its own row (`sidebar.md`): the
  archive box archives a Today page, the minus unloads a pinned split as
  one item, and once none of its pages is loaded the crossed-out pin
  unpins it (an item a smart folder got from its source keeps the minus). With
  "Unload Today tabs before archiving" on, a loaded Today page shows the
  minus; unloaded, it leaves the split. A favorite in the split shows the
  minus while its page is loaded. The page's menu has "Remove from split
  view", which takes the page out of the split and keeps the tab open,
  "Separate all tabs" and, while the split is on screen, "Even out sizes".
- The row drags like a tab, from any of its pages: to another place in its
  list, to Pinned, a folder, Today or a favorites list. Its pages go along
  (below).

## Pinned splits and favorites

A split is kept like a tab. What is pinned, added or moved are the pages
that stand in the same list as the row: the Today tabs of the space, its
pinned tabs, or the favorites of one profile. They land next to each other,
in reading order. A page that stands elsewhere, such as a favorite in a
split with Today tabs, stays where it is.

- "Pin split" in the menu of a page on the row pins the split at the top of
  Pinned; "Unpin split" takes it back to the top of Today. `Cmd+D` does the
  same for the split in front.
- "Add split to favorites" puts it at the end of the favorites, and dragging
  the row onto a favorites list puts it where it is dropped.
- A tab or favorite dragged onto a favorite's tile joins it: the tile
  previews the pair, the dragged tab on the half of the page under the
  pointer, and the drop makes the tab a favorite of that list and a page of
  the split. A tile that is a split takes a further page the same way,
  beside the page under the pointer, up to four. Between two tiles the
  dragged one is placed there instead (`sidebar.md`). A web panel joins no
  split.
- A tab dropped on the middle of a pinned tab's row, or on a pinned split's
  row, is pinned beside it, so the split is a kept one.
- In the favorites, the favorites of one split are one tile where the first
  of them stands: an icon per page, in reading order, with a thin line
  between them. With more than two pages the tile is two tiles wide. A click
  on an icon shows the split with that page focused. The tile is lit while
  the split is on screen, the focused page a little more. It drags as one
  item, within the list, to another list, to Pinned or to Today.
- The menu of an icon is the favorite's own (`sidebar.md`), with "Remove
  from split view" and "Separate all tabs".
- A split whose pages are all pinned tabs or favorites is a kept split: it
  closes as one item. Closing one of its pages unloads all of them and
  takes each back to its pinned page; the split stays, and a click on it
  opens its pages again.

## Focus and sizes

- Clicking into a page makes it the active tab, so the address row, the
  site panel and page shortcuts act on it. Developer tools docked to a page
  count as that page. On macOS and Windows the focused page has a 2 pt
  outline in the space colour.
- Each gap holds a divider, with a short line in its middle while the
  pointer is on it (longer and in brass while dragged).
  Dragging it resizes the two neighbours; each keeps at least 200 px. A
  double-click gives all pages of that row or column the same size. "Even
  out sizes" in the page's menu and "Even out split sizes" in the command
  bar do this for the outermost row or column.
- "Arrange as grid" in the page's menu and "Arrange split as grid" in the
  command bar lay the pages out in even rows of two, in reading order: four
  pages become a 2×2 of quarters, and with three the last one takes the
  whole lower row.
- A click on a page or a divider counts at once: no extra click is needed
  to activate its window first.

- A tab with a responsive split (`developer.md`) has its phone to its
  right inside its own place, here too; the phone counts as one of the four
  pages when it is added.

## Closing

- `Cmd+W` closes the focused page like any tab. A Today tab moves to the
  archive and leaves the split. A pinned tab or favorite that shares the
  split with a Today tab is unloaded and leaves the split too; its item
  stays in the sidebar. A kept split closes as a whole (above).
- "Separate all tabs" in the page's menu or "Separate split tabs" in the
  command bar ends the split. Its pages stay open as separate tabs.

## Data

Splits are saved in `<data-dir>/state.json` under `splits`: one tree per
split, with tab ids as leaves and relative sizes per row or column. New
sizes are saved when a divider drag ends. Splits are not synced; a split
that loses a tab to a synced sidebar ends. Each page is its own content
window, tiled over the page area
([ADR-0004](../adr/0004-content-windows.md)).

## Not built yet

- Dragging a link from a page into a split.
- Syncing a kept split: another device has its pages as separate pinned
  tabs or favorites.
- A shortcut that removes the focused page from its split.

Code: `crates/core/src/split.rs` (the tree), `crates/app/src/state/splits.rs`
and `crates/app/src/app/split_view.rs`, `crates/engine/src/content.rs`,
`splitui.rs`, `mac/chrome.rs` and `win/dividers.rs` (tiling, dividers),
and `Rows.tsx`, `SplitDrop.tsx`, `dnd.ts` and `PageDividers.tsx` (the
dividers on Linux, drawn by the page behind the tabs) in
`crates/ui/web/src` (sidebar row, drop zones).
