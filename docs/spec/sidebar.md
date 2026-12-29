# Sidebar

The sidebar is Magnetite's main control. It holds the address row, the
favorites, the pinned and Today tabs of the current space, and the space
switcher. It is a page of its own (`magnetite://ui/`) docked at the left of
the window, or with the top bar at the right (below); the web pages take
the rest.

## Layout

From top to bottom:

1. **Title band**: window buttons, the sidebar button, back, forward
   and reload. A middle click on back or
   forward opens the page it would go to in a new tab, and on reload the
   page itself; such a tab opens as a page's link opened in a new tab does
   ("Tab rows"), in the page's profile. A right click on back or forward
   opens a menu below it: the pages of the history that way, nearest first
   (twelve at most), and "Show full history", which opens the history view.
   A click on a page goes there in one step, a middle click or `Cmd`+click
   opens it in a new tab as above. A page without history that way opens no
   menu. The top bar's buttons do the same.
2. **Address row**: site controls, the host of the current page (one of
   Magnetite's own pages or an extension's page shows its title, as
   "Settings"), up to three pinned extensions, the button that opens the
   grid of all of them (`extensions.md`) and a copy-link button. A click on the host opens the command bar with the
   address (`command-bar.md`). An open peek shows its controls here instead.
   With Settings → Appearance → "Extension bar" on, a row of pinned
   extensions follows, and the address row has none (`extensions.md`).
3. **Media rows**: up to two, for media in tabs not on screen (`media.md`).
4. **Favorites**: one grid of icons, the same in every space but for the
   favorites that are for one space only (below). Hidden while there are
   none.
5. **Space title**, then the **pinned** tabs and folders of that space
   (`spaces.md`). Only the current space is rendered. With more than one
   profile, the profile the space runs in shows in a small box after its
   name, in the profile's colour ("Favorites"). The title stays in place:
   the lists under it (pinned, divider, Today) scroll on their own.
6. A divider. On hover it shows **Hide pinned** at its left, which hides
   the pinned tabs and folders of the space, and **Clear** at its right,
   which archives the Today tabs of the space: all but the tab in front
   and the other pages of its split, or all of them with Settings → Tabs
   and archive → "Clear keeps the tab you are on" turned off (on by
   default; this device's own, `settings.clear_keeps_current`). It shows
   only while there is a Today tab to archive. "Hide pinned" is there as
   soon as the space has a pinned tab or folder, empty folders included.
   Its arrow points up. While the pinned tabs are hidden, the divider shows
   in that place a pin and how many tabs and folders they are ("1 tab,
   5 folders", folders inside folders counted too), and a click there shows
   them again. The labels of these buttons sit with the middle of their
   small letters on the line. A hidden pinned tab that is in front keeps
   its row. The sidebar page remembers this per space on the device.
7. The **New Tab** row, then the **Today** tabs. New tabs appear at the top.
   With Settings → Tabs and archive → "New tabs go to" set to "Bottom"
   they appear at the bottom instead, and the New Tab row moves below the
   Today tabs with them; tabs that come back (restored, unpinned, moved
   from another space) still go to the top. This device's own,
   `settings.new_tabs_at` (`"top"` or `"bottom"`); it is not synced. A
   page's new tab can go below its tab instead ("Tab rows" below). The
   New Tab row opens the command bar, or an extension's new tab page
   (`extensions.md`, "New tab page").
8. **Footer**: the button for bookmarks, the history, downloads and the
   archive (`bookmarks.md`, `history.md`, `downloads.md`, `archive.md`; its menu also opens
   Settings), the spaces ("Spaces in the footer" below), and
   "+" (New Space, Private Space, New Folder, New Smart Folder, New Split,
   New Tab). Its menu stays inside the sidebar, however narrow; where a
   larger text size leaves no room, it leaves out the shortcuts, and a
   label longer than its row takes two lines.

If the sidebar's page crashes, Magnetite loads it again and it shows the
current state; the same holds for the command bar and the notification
panel. A page that crashes again within ten seconds is left alone.

On macOS the sidebar does not zoom: a trackpad pinch or a two-finger
double tap over it does nothing, as over the top bar, the command bar and
the other parts of Magnetite's interface that lie around or over the pages.
Web pages zoom as before, and so do Settings and the other pages of
Magnetite that open as a tab.

## Tab kinds

| Kind | Shown in | Closing it | Auto-archive | Link to another site |
|---|---|---|---|---|
| Favorite | every space | unloads the page, the item stays | never | opens as a peek |
| Pinned | one space | unloads the page, the item stays | never | opens as a peek |
| Today | one space | moves the tab to the archive (`archive.md`) | yes | opens in the tab |

A favorite or pinned tab remembers a **home page**: its address when it was
pinned or added. Its page is locked to that site, and a link that leaves
the site opens as a peek (`peek.md`). When the page of a
pinned tab has left its home page, the title starts with `/`, and hovering
the row turns the icon into a back arrow that takes the page back.

## Tab rows

- A row shows the icon, the title, a speaker button while the tab plays or
  is muted, a red screen mark while the tab is being shared (below), and a
  button on hover: an archive box where the row goes to the archive (a
  Today tab), a × where it closes without a record (a Today tab of a
  private profile, one of Magnetite's own pages or an extension's page,
  `archive.md`), a minus
  where only the page is unloaded and the row stays (a pinned tab with a
  loaded page, and with "Unload Today tabs before archiving" on, below, a
  Today tab with one), a crossed-out pin on a pinned tab
  without one (below; an item a smart folder got from its source snoozes
  instead). The speaker, the screen mark and a console error count stay on hover: they move left of the hover buttons. A bold title marks a tab
  that opened in the background and was not viewed yet. An isolated tab's icon
  sits in a dashed frame (`spaces.md`, "Isolated tabs"). A tab that runs in
  another profile than its space's, not an isolated one (the Chrome Web
  Store opened for another profile, a favorite's site opened by a link from
  another app), names that profile after its title, in the profile's colour.
- Unread counts: chat and mail sites put the number of unread messages
  into their page title, in parentheses at its start ("(3) WhatsApp") or
  after its first word ("Inbox (12) - Gmail"), followed by a space or the
  end of the title ("invoice (1).pdf" is a file name). A plain number of
  four digits or more reads as a year and does not count ("(2024) Annual
  report"); larger counts need thousands separators ("(1,234)"). The
  sidebar shows the number in a red bubble, "99+" above 99: at the end of
  the tab's row (the hover button takes its place), in its cell of a
  split row, in the tab switcher and on the corner of a favorite's icon.
  The tab's title is shown, saved, synced and kept in the history without
  the number, also a count of 0 and the title of a peek kept as a tab;
  titles saved, synced or imported with a count lose it when read. The
  bubble goes when the site takes the number out of its title, for
  example once the messages are read on another device, and with the
  page: an unloaded tab has none. A renamed tab keeps its name and still
  gets the bubble. The count lives in memory only.
- A click shows the tab and loads its page if needed. Tabs without a loaded
  page are dimmed. A page is unloaded once it has been off screen for more
  than 4 hours (Settings → Tabs and archive: 10 minutes, 30 minutes,
  2, 4 or 12 hours, or never), unless it has media, is being shared, is the tab its space
  returns to, is a favorite or pinned, or is kept active. When the system runs short
  of memory, such pages are unloaded without waiting, also with "never":
  at the system's warning the half that was off screen the longest, at its
  critical level all of them.
- While no page is on screen (every tab closed, none left but favorites
  and pinned tabs whose pages are not loaded, or a new space), the page
  area shows the logo and "Press ⌘T to open a tab", or the picture chosen
  for the space's empty window (`spaces.md`, "Look").
- **Favorites and pinned tabs stay loaded** once opened, until they are
  closed, also when the system runs short of memory.
- **Links opened in a new tab** (Open Link in New Tab, Open Image in New
  Tab, `Cmd`+click, middle click on a page's link) become Today tabs behind the current
  one, without a page until they are opened. Settings → Links → "Links
  opened in a new tab" can instead load them in the background, or switch
  to the new tab. The choice is this device's own, `settings.new_tab_links`
  (`"inactive"`, `"load"` or `"switch"`) in `state.json`; it is not
  synced. A tab of the hidden private space stays behind in every case.
- **Where such a tab goes.** With the other new tabs, at the top of Today
  or at the bottom ("New tabs go to", above). With
  Settings → Links → "Where the new tab goes" set to "below the tab it came
  from", a tab that a tab's page opens (a link in a new tab, `window.open`,
  a middle click on back, forward or reload) goes directly below that tab
  when it is in Today; the tabs the same page opened before, and the tabs
  those opened, stay between them, so several links read in the order they
  were opened. Below a split means below its row, which shows at its first
  page that has a row (its other pages show none); a split whose row is with
  the pinned tabs leaves the tab with the other new tabs. The tabs a split's
  pages opened count as its row's. The tab of a pinned tab, a favorite, a
  peek, a mini window, a web panel or an extension, and one that goes to
  another space, goes with the other new tabs; so do a link from another app
  (no tab opened it, and a rule may send it to another space), the command
  bar's new tab and kept peeks and mini windows. Restored tabs go to the
  top. Which tab opened which is not saved:
  after a restart the next tab of a page goes directly below it. This
  device's own, `settings.new_tab_place` (`"top"` or `"below"`); it is not
  synced.
- **Trees.** A Today tab can grow a tree: a tab that its page opens (as
  under "Where such a tab goes") goes indented below it, after the tabs
  that grew from it before, and that tab's own links go below it in turn,
  one level deeper. A tab's menu has "Open links as a tree" (checked while
  it grows one), and Settings → Links → "Links as a tree" (off by default)
  makes every Today tab grow one; the menu then turns it off for one tab.
  A tab in a tree grows it on, unless its menu turned that off. A tab that
  grows no tree places its links as "Where such a tab goes" says; below
  it, they go beside it in the tree it is in. A tree
  started from the menu while the setting is off shows a tree mark on its
  row. The tabs below a tab are its branch: the tab's icon turns into an
  arrow on hover that collapses the branch (its menu has "Collapse
  branch" too), and a collapsed tab shows how many tabs it hides. The tab
  in front and the pages on screen keep their rows in a collapsed branch,
  as does a split with a page outside it (its row's menu collapses and
  expands the branch too), and `Ctrl+Tab` in sidebar order skips the
  hidden tabs, as it skips those in a closed folder. A tab that leaves
  its tree (archived, closed, pinned, moved to another space or dragged
  elsewhere) leaves its branch behind: those tabs move up a level, to the
  tab it grew from. A tab dropped between two rows of a branch joins that
  branch, at the level of the row below it; one dropped below a collapsed
  tab, or on a row left in its branch, goes after that branch, and one
  dropped where it was keeps its branch. "Archive more" in a tab's menu
  also offers the tabs in its branch. The tree, the choices of the menu and what is
  collapsed are part of the Today tabs (`TabItem.tree_parent`, `tree`,
  `collapsed`), saved and synced with them; a version without trees shows
  the tabs as one list and keeps what it does not know. The setting is
  this device's own, `settings.link_trees`; it is not synced. The slim
  sidebar does not indent, and collapses only from the menu. Pinned tabs
  and favorites grow no trees.
- **Load pinned tabs at start** (Settings → Tabs and archive, off by
  default): the favorites and pinned tabs of every space load their pages
  in the background when Magnetite starts, three at a time, so none waits
  for its first click. Web panels and tabs that are no web address
  (files, Magnetite's own pages) are left out; they load when opened.
- Closing a favorite or a pinned tab unloads it and takes it back to its
  pinned page, which it opens at next time. Its title stays the last page's
  until then.
- A pinned tab without a loaded page has nothing to unload: on hover its
  row shows a crossed-out pin in place of the minus (not an item a smart
  folder got from its source, which shows its snooze button), which unpins the
  tab as "Unpin tab" in its menu does. It goes to the top of Today,
  still without a page, where its archive box archives it. A row whose page was
  just unloaded with its minus or a middle click keeps the minus until
  the pointer leaves.
- **Unload Today tabs before archiving** (Settings → Tabs and archive, off
  by default; this device's own, `settings.unload_before_archive`): a
  Today tab with a loaded page shows the minus too, and a middle click
  unloads it as well. The row stays and keeps the minus until the pointer
  leaves; after that its archive box archives it. If the tab was in front,
  the nearest tab whose page is loaded comes to the front, or none:
  unloading one page loads no other. Unloading ends "Keep active". A run
  of quick clicks on Today tabs (below) stops at a loaded one, which it
  unloads. `Cmd+W` and Archive in its menu still archive at once; a
  private tab, one of Magnetite's own pages or an extension's page keeps
  its ×. A page of a split row has the same button as its own row
  (`split-view.md`).
- After a click that takes a row away, the rows below move up under the
  pointer. The second click of a double click that lands on another
  element than the first does nothing on a pinned tab (minus,
  crossed-out pin, middle click), on "Clear" and "Hide pinned", on a folder row and its buttons, on a snoozed
  item's "Wake now", on a split row's cell and on a tab of another device.
  So a double click unloads or unpins one pinned tab and never the next
  one, archives all of Today, opens a folder for renaming, breaks up a
  split or takes over another device's tab. A double click on one element
  works as before, and quick clicks in one place on Today tabs close one
  tab after another.
- **Keep active** in the menu of a Today tab spares that tab: its page is
  never unloaded for being off screen, and it is not auto-archived. A check mark shows it in the menu and a small flash on the
  row; the same entry lets the tab sleep again. Closing the tab ends it,
  and so does unloading it with its minus (above).
- Double-click renames a tab; "Use page title" in the context menu undoes
  it. A favorite is renamed from its context menu, in a row under the
  tiles of its list. Middle-click closes the row: it archives a Today
  tab (or unloads it first, as above), unloads a pinned tab or favorite, and unpins a pinned tab without
  a loaded page; on an item a smart folder got from
  its source it closes, which does nothing without a loaded page (such an item snoozes instead).
  It does nothing on a row while it is being renamed or a snooze time is
  being picked.
- The context menu has the actions that fit the tab, in the groups and
  the order of every menu ("Context menus"): Reload, Share…, Copy link;
  Pin tab or Unpin tab, Back to pinned page, Add to or Remove from
  favorites, Add to bookmarks, Move to bookmarks (a pinned tab,
  `bookmarks.md`), Move to another space; Open in split view,
  Open as panel, Mobile view, Keep active, Open links as a tree and
  Collapse or Expand branch (Today, "Trees"), Preserve data (an isolated
  tab);
  Rename, Duplicate tab; and
  Archive (Today; Close for a tab that closes without a record) or Close.
  What has nothing to do right now is greyed out
  and says why on hover: Reload, and Close on a favorite or pinned tab,
  without a loaded page (Close stays for a favorite away from its pinned
  page, which it takes back there); Back to pinned page on a pinned tab
  that is there; Open in split view while the split is full; Mobile view
  on a tab that is no panel. A pinned tab also has "Remove from pinned
  tabs", loaded or not, except an item a smart folder got from its
  source, which the next refresh would bring back. It takes the tab out
  of the space: it goes to the archive at its pinned page, under its own
  title if it was renamed or its page is loaded there, else that page's
  title from its profile's history, never the title of another page it
  was left on, and
  comes back from there as a Today tab (`archive.md`). One of
  Magnetite's own pages or of a private profile just closes and is gone
  for good. "Duplicate tab" opens the tab's
  address as a new Today tab; a favorite has "Duplicate favorite" instead.
- With one other space, the row names it ("Move to Work"). With more,
  "Move to another space" shows them as a list in the menu's place, below a
  row back to the menu and a field that has the keyboard; past ten spaces
  the list scrolls. Typing part of a name in the field keeps the spaces
  that have it, those first whose name starts with it, then those where a
  word does (as the list of all spaces, `spaces.md`); the first is lit, so
  Enter moves the tab there. The menu keeps its place and width while
  typing narrows the list. A menu taller than the window starts at the
  window's top and scrolls.

## Choosing several tabs

- A click on a row with Ctrl (⌘ on a Mac, where Ctrl and a click open the
  menu) chooses the row instead of opening it, and takes a chosen one out
  again. A click with Shift chooses every row from the one chosen last
  (else the tab in front) to this one, as the sidebar shows them: across
  the pinned tabs and Today, but not what a closed folder or the hidden
  pinned tabs hold. Chosen rows are framed in the space's colour.
- A row is a pinned or Today tab, a page of a split (each page by
  itself; not a favorite that shares the split), or a folder, which stands for all the tabs in it, those of its
  folders too. Favorites are not chosen, nor a smart folder or what it got
  from its source. Only rows of the space in front.
- A plain click, Esc, a right-click on a row that is not chosen, and
  another tab or space coming to the front let go of what is chosen. A
  tab or folder that is gone is chosen no longer.
- A right-click on one of several chosen rows opens the menu of them all,
  in the groups of a tab's menu, each row with the number of tabs it acts
  on: Reload (the loaded ones), Copy links (one per line); Pin and Unpin,
  Add to favorites, Add to bookmarks, "New folder with N tabs", Move to
  space; Archive (Close when none of the chosen Today tabs would go to
  the archive, as in the private space; pinned tabs are unloaded and
  stay, as when closed one by one), "Remove N tabs from pinned tabs"
  and, with folders among the chosen, "Delete N folders, keep their
  tabs". Pin and Unpin take the pages of a tab's split that stand with
  it, chosen or not, as they do for one tab, and count them. A row that
  fits none of the chosen is left out. With one row
  chosen the menu is that row's own.
- "New folder with N tabs" makes a folder at the top of the pinned tabs
  with the chosen tabs in it, in their order, and opens it for naming.
  Today tabs are pinned by it. Not with a folder among the chosen.
- The key that closes a tab (Cmd+W) closes the chosen tabs while any are
  chosen, each as closing it alone would. None of them comes to the
  front after the one that was there: a pinned tab stays in its list when
  closed, and would load again. Nothing is chosen afterwards.
- Dragging one of the chosen tabs moves them all, in the order of the
  sidebar: to another place among the pinned tabs or in Today, or into a
  folder. A chosen folder stays where it is, with its tabs. Several tabs
  do not go to the favorites and do not open a split.
- The menu of one Today tab has "Archive more" ("Close more" when none of
  the other Today tabs would go to the archive, as in the private space)
  after Archive: a list with "All other tabs", "Tabs
  above" and "Tabs below", the Today tabs of the space by where they
  stand to this one; a row with no such tab is greyed out.

Code: `crates/ui/web/src/selection.ts`, `menus.tsx` (`selectionMenu`),
`dnd.ts` (`dropTab`); `crates/app/src/app/tabs.rs` (`close_tabs`),
`commands.rs` (`CloseTabs`, `SelectTabs`, `MoveTabs`, `NewFolder`).

## Shared tabs

While a page shares a tab's picture (screen sharing in a meeting, "Tab" in
the share dialog), that tab is marked wherever it shows:

- Its row carries a red screen mark, also on hover; so does its cell in a
  split row, where the hover button takes the mark's place on hover. A
  shared favorite has a red dot on its tile.
- The address row's chip has the red dot while the shared tab is the
  current one; the tooltip says "This tab is being shared".
- The mark follows "Share this tab instead" and goes when the sharing ends:
  "Stop sharing", the meeting page ending it, or the meeting tab closing or
  loading another page.
- A shared tab is not unloaded or archived in the background.

While a page shares a tab, the rows of the other loaded tabs of that
page's profile show a share button left of the close button on hover. It
shares that tab in place of the shared one, as Chromium's "Share this tab
instead" does: no dialog, and the tab in front stays in front. The mark
moves with the share. The sharing page's own tab and tabs without a loaded
page get no button, as Chromium has no tab to switch to there. A page that
asked for no switching (`surfaceSwitching: "exclude"`) keeps its tab; the
button does nothing then.

Sharing a window or the whole screen marks no tab. On macOS a shared
Magnetite window shows the sidebar and the pages in it, as on screen; that
takes Magnetite's CEF build with `window-share.patch`, and the Screen
Recording permission, as sharing any other app's window does.

How it works: CEF does not say which tab a capture shows, so the pages
tell. Every web page gets a capture handle, a random text set with
`setCaptureHandleConfig`. A page that calls `getDisplayMedia` has its
tracks watched (copies made with `clone` too), reads the handle of the tab
they show and reports it; this covers frames inside the page, also ones
without an address of their own (`srcdoc`). The hook reads a track through
the browser's own functions, so a page cannot make a live capture look
ended by redefining them. A tab is shared while such a report names its
handle. The handle is new with every page load, and only a page that
captures the tab can read it; it names nothing about the user or the tab.

Not marked, for that reason:

- pages without a secure context (plain `http`, except this computer's
  own addresses) and Magnetite's own pages;
- a page that sets a capture handle of its own, which replaces ours;
- captures started by an extension.

The share button needs Magnetite's CEF build with `tab-share-instead.patch`
(named in its `magnetite-patches.txt`). Chromium puts a sharing bar on
every tab of the profile while a page shares a tab, and its "Share this
tab instead" button on the tabs it can switch to. CEF has no call for it,
so the patch lets the app press that button of a given tab. With the
official CEF there is no button.

Code: `crates/engine/src/tabshare.rs`, `tabshare_hook.js`;
`crates/app/src/state/tabs.rs` (`in_use`, `share_targets`);
`crates/ui/web/src/Rows.tsx`.

## Moving tabs

- Drag a tab to reorder it, or to a favorites list, Pinned, a folder or
  Today (several chosen tabs at once: "Choosing several tabs"). Dropped on the middle of another tab's row or on the page area, it
  opens in split view (`split-view.md`).
- Over the favorites the tiles stay where they are. On a tile, the
  dragged tab or favorite joins it in a split (`split-view.md`). Between two
  tiles, which is their facing edges (10 points each) and the gap, a line
  marks where it would go; it joins the profile of the tile it was last
  over. Off the tiles (the grid's edge, the room after the last tile) the
  line stays where it was, or is after the last tile when the tab was over
  none yet. A split's tile, and a tab on a tile that takes no further page, go
  before or after the tile by the half under the pointer.
- `Cmd+D` pins the active Today tab at the top of Pinned, or moves the active
  pinned tab to the top of Today. It does nothing for a favorite. With a
  split in front, the split is pinned or unpinned (`split-view.md`).
- A tab that comes to Today from Pinned or the favorites counts as used at
  that moment, so auto-archive does not take it for the time before.
- Closing the tab in front shows the next one of the space (a favorite:
  another page on screen, else the space's first tab), passing over pinned
  tabs whose pages are not loaded; after the last row, another page on
  screen. With none left, no tab is in front; a closed pinned tab does not
  load again by itself.
- "Remove from favorites" and "Move to …" put the tab at the top of Today,
  in the current space or the chosen one. A private favorite stays private
  there: a Today tab in its profile, neither saved nor archived. Where the spaces use more than
  one profile, each space to move to shows its profile in a small box
  after its name, so two spaces of the same name can be told apart.
- Moving does not reload the page, unless the tab lands in another
  profile: then it loads again there. A private tab that lands where it is
  no longer private (a private favorite dragged to Pinned of a lasting
  space) goes back to its home page, named after its site: where it went
  was private browsing. A tab that enters Pinned or the favorites
  takes its current address as home page if it has none; a tab that enters
  Today loses it.

## Favorites

- A favorite runs in a profile: its cookies and logins are that profile's.
  A link from another app to its site runs in that profile too when the
  profile is the favorite's own (`spaces.md`, "Links from other apps").
  The sidebar shows the favorites of all profiles as one grid in one
  order, which is theirs alone: dragging a tile, or Settings → Favorites,
  sorts a favorite among all of them, and its profile stays. The order of
  the profiles does not move them.
- A favorite's tile is tinted with the colour of its profile, so two
  logins of one site differ and the favorites of one profile are seen
  together. Every lasting profile but the default one has a colour: a new
  one gets the first of ten that no profile has yet, and Settings →
  Profiles changes it. The default profile is plain until it is given a
  colour there. The colour is part of the profile and syncs with it.
- The pointer on a tile shows a label below it at once: the favorite's
  name and, with favorites of more than one profile or of another than
  the default one, the name of its profile in a box of the profile's
  colour.
- "Add to favorites" makes a tab a favorite in the profile it runs in, last
  of them all. A tab dropped among the tiles lands where it was dropped,
  in the profile it runs in; a favorite dragged there keeps its own.
- The context menu's "Profile" row names the favorite's profile and opens
  the list of profiles, each with its colour: choosing another gives the
  favorite that profile, where it stands, and "New profile…" at its end
  makes a profile for it. "Duplicate favorite" plus another profile gives
  two accounts of one site; the copy stands behind the favorite.
- The favorites of one split show as one tile with an icon per page
  (`split-view.md`).
- A favorite shows in every space, or only in the spaces it names. The
  context menu's "Shows in" row says which, and its list has "Show in
  every space" and "Show only in <the current space>"; Settings → Favorites lists every favorite with its name and,
  beside it, the address it goes to, deletes one from its row (a second
  click confirms, as for every deletion there; its page moves to the
  archive), and has a page per favorite (as
  Settings → Spaces has per space) with its name, its address to change (the
  favorite goes there from then on, and its page loads it at once; what is
  no address of a website is refused), its profile, its deletion and the
  choice for that favorite
  and any space, or several of them. So a space can have favorites of its own next to those
  all spaces share. A new favorite shows in every space. A favorite for
  one space only is left out of that space's Ctrl+Tab order and web panel
  key elsewhere, and a tile dropped among the favorites lands between the
  ones the space shows. Spaces that are gone (deleted, or only on another
  device) do not count: a favorite left with none shows in every space. A
  favorite that leaves the favorites forgets its spaces.
- "Open as panel" makes a favorite or a pinned tab a web panel: a click then opens it
  over the page in front instead of in its place (`web-panels.md`).

## Folders

- Folders live in Pinned. "+" → New Folder, the space menu and the command
  bar create one named "Untitled" at the top of Pinned.
- A click collapses or expands a folder; collapsed, it shows its number of
  tabs. The sidebar page keeps this on the device, not in `state.json`.
- Double-click or the context menu renames a folder; "Change icon…" picks
  one of 27 glyphs or the default icon.
- A tab dropped on a folder goes to its top.
- Folders nest: a folder dropped on the middle of another goes to its top,
  one dropped on the upper or lower edge of a row is placed there, at any
  level, and one dropped below the pinned items goes to the end of the top
  level. "New folder inside" in a folder's context menu makes one at its
  top. A folder does not go into itself, into a smart folder or more than
  32 folders deep.
- "Move to …" in the context menu moves the folder, with the tabs and
  folders inside it, to the top of Pinned in another space; it is one row
  or a list as on a tab ("Tab rows"). A tab inside loads again only when
  it lands in another profile. When the tab in front goes along, the
  current space shows another of its tabs, if it has one.
- "Add to bookmarks" in the context menu saves the folder as a bookmark
  folder of its space, with the folders and tabs inside it; "Move to
  bookmarks" does the same and takes it out of Pinned (`bookmarks.md`).
  A smart folder has neither.
- "Delete folder (keep tabs)" in the context menu removes the folder; its
  tabs stay where it was. A smart folder is deleted with the items it
  listed.
- A folder can fill itself from a service (`smart-folders.md`).
- "Copy link to share" in the context menu makes a link that carries the
  folder (`sharing.md`).

## Context menus

- A menu opens at the pointer and stays inside the sidebar. It closes on a
  pick, on a click beside it, on Esc and when the sidebar loses the
  keyboard.
- A menu is as wide as its longest row, up to 320 px and 8 px inside the
  sidebar's edges. A row longer than that keeps its icon, its words end
  in "…", and a hover shows them whole.
- A row with a list of its own (Move to another space, Profile, Shows in)
  has an arrow at its right edge. A click on it opens the list in the
  menu's place, below a row that names it and leads back: a menu in the
  sidebar has no room beside it for one that flies out. A list never
  opens by itself. It opens where the menu stands, moved over only as far
  as a wider list needs, and a long one scrolls.
- Every menu is built from the same groups, in this order, with a line
  between two that have rows: the page (reload, share, copy link, a smart
  folder's refresh and settings); where the item is kept (pinned,
  favorites, bookmarks, its space); how it shows (split view, panel, kept
  active, a folder folded); the item itself (name, icon, a copy, a folder
  inside); what it belongs to (its profile, the spaces it shows in); and
  what takes it away (archive, close, delete), always last.
- A row that belongs to the item but has nothing to do right now stays in
  its place, greyed out, and a hover says why. It cannot be picked, and
  the keyboard skips it. A row that does not fit the item at all is left
  out.
- In the menu of the tab in front, Reload, Pin or Unpin and Archive or
  Close show the keys that do the same at the right edge; the keys act on
  the tab in front, so no other tab's menu shows them. The private
  space's menu shows the keys for hiding and closing it.
- A row that is on or off (Keep active, Open as panel) has a check mark
  while it is on, and of the rows to choose one from (the profiles) the one
  chosen has a dot. Both stand in a column of their own before the labels,
  so the labels are in line.
- Keyboard: the up and down arrows go through the rows, around the ends,
  and through an open list's rows; Home and End go to the first and the
  last. Enter or Space picks the row, once for a key held down: a row that
  asks first ("Delete space…") wants a second press. On a row with a list, Enter, Space
  or the right arrow opens it and goes to its first row; the left arrow,
  or the row that leads back, returns to the menu, onto that row. Any other key closes the menu.
  A list with a field keeps the keyboard there: the up and down arrows and
  Enter do as above, Esc and Tab close the menu, every other key types or
  edits in the field, and the left arrow returns to the menu once the field
  is empty.
  Enter does nothing while no row has what was typed.
  The pointer and the keyboard move the same mark, so one row is lit.

## Hiding and resizing

`Cmd+S` or the sidebar button hides the sidebar: the pages take the whole
window and the keyboard. `Cmd+S` shows it again. (On Windows the
window's buttons are at the top right, on a strip above the pages in the
look of the frame around them, with or without the sidebar. The top bar has
them while it is on, and the cookie bar or the developer bar while one of
them is at the window's top. The strip drags the window, and so do the
empty parts of such a bar.) While it is hidden, moving the pointer
to the window's edge on the sidebar's side slides the sidebar out over the
pages, along the window's whole height, without
taking the keyboard from the page. Where a page reaches that edge (no frame
around the page) the strip that reacts is 3 points wide instead of 8, so the
page's own edge, its scrollbar on the right, stays in reach. Settings →
Appearance → **Sidebar hover distance** sets the strip's width instead, 1 to
50 points, the same with and without the frame; "Auto", the default and what
Reset goes back to, leaves it at 8 and 3. While the slider moves, the docked
sidebar shows the strip over itself, at the window's edge and at its real
size, and for a moment after; while the sidebar is hidden, a piece of the
window's edge below the slider shows it instead. The strip never reaches
past the far edge of the sidebar that slides out (a slim one can be narrower
than 50 points), so the pointer that brought it out is over it. Nothing lies
over the strip on macOS, Windows and X11, where Magnetite looks where the
pointer is: a page under it keeps the pointer and its clicks. Under Wayland
the strip is a window of its own, and a page does not notice the pointer
inside it; with the frame around the page, the outer 4 points of a window
that is neither maximized nor full screen resize it and stay free, so there
the strip is at least 5 points wide, and the slider's strip shows that
width. With a hover
delay (Settings → Appearance, 0 to 1000 ms in steps of 50, 0 by default) the
pointer has to rest in that strip for that long first: a pointer passing
over the edge to a window or screen beside this one does not bring the
sidebar out. Every window has this edge for its own sidebar; on Windows
and Linux only the window in use reacts, as another Magnetite window may lie
over that edge. The sidebar that slid out leaves when the pointer does, or on
Esc, and on Windows when a web panel opens over it; its sidebar button or
`Cmd+S` docks it again. On macOS and Linux it stays under the pointer when a
tab picked or archived in it brings up another page. On Linux under Wayland a
press on that edge slides it out at once, and so does a finger, which also
gives it the keyboard; it then leaves when a page takes the keyboard back: a
tap on the page, or a tab picked in it. The sidebar is docked at every start.

The sidebar that slides out slides in from its edge, and out again before it
is gone; the top bar that hides itself does the same from the top ("Hiding
the top bar"). Settings → Appearance → **Animations** (on by default) turns
that off, and with it every other movement in Magnetite's own pages, as the
system's setting for less motion does: both then come and go at once.
The sidebar comes back as it left, with its lists scrolled to the same place.

The pages cover the window's close, minimize and full screen buttons while
the sidebar is hidden, so the sidebar that slides out has them, in its title
band. With the top bar on they stay in the top bar. The gap above the pages
still drags the window.

In full screen macOS moves the window's buttons into the strip that comes
down with the menu bar. The docked sidebar's title band, or the top bar,
then draws them in their place: close, minimize (grey, as a window in full
screen does not minimize) and leaving full screen. They take the place of
the system's from the start of the way into full screen to the end of the way
out, so neither moves, goes missing or shows twice.

Dragging the sidebar's edge towards the pages sets its width (220 to 360 points, 264 by
default; double-click resets). Settings → Appearance has the width too: the
sidebar takes it when the slider is let go (following it would move the
Settings page under the pointer), and an open Settings page shows a width
set at the edge once the edge is let go. Settings also have
text size (85 to 130 %), row density (compact, comfortable, spacious), the
hover delay and the hover distance (above), the layout, the slim sidebar, the
frame around the page and the corner for notifications (all below).

## Top bar

Settings → Appearance → Layout → **Top bar** (off by default), or "Toggle
top bar" in the command bar, moves the sidebar's title band and address row
into a bar across the whole window, above the sidebar and the pages. It
switches at once, without a restart.

- From left to right: the sidebar button, back, forward and reload, the
  address, the pinned extensions, and outside macOS minimize, maximize and
  close. On macOS the window's own buttons sit at its left end. The address
  keeps at least 240 points: pinned extensions that do not fit beside it
  are in the grid behind the button after the icons (`extensions.md`).
- The address shows the whole address without `https://` and `www.`; a
  click opens the command bar with it, as in the sidebar. An open peek shows
  its controls in its place.
- The site controls, the copy menu (right-click on the copy button), an
  extension's menu and the grid of extensions open in small
  windows just below the bar.
- The sidebar keeps the rest: favorites, tabs, the footer. Hidden (`Cmd+S`),
  it still slides out over the pages, below the bar.
- Layout → **Top bar, sidebar right** docks the sidebar at the right of the
  window, below the bar. The pages, the edge that slides out the hidden
  sidebar and web panels (`web-panels.md`) move with it. Only with the top
  bar, which has the window's buttons: without it they would lie over the
  pages. Turning the bar off ("Toggle top bar") docks the sidebar at the
  left; turning it on again puts it back at the right.
- Empty space in the bar drags the window; a double-click maximizes it.

### Hiding the top bar

Settings → Appearance → **Hide the top bar** (off by default, offered with
the top bar) takes the bar's row out of the window: the sidebar and the
pages reach the window's top. It switches at once.

- Moving the pointer to the window's top edge slides the bar in over the
  pages, without taking the keyboard from the page and without moving the
  page. With the frame around the page it keeps the frame's gap to the
  window's edges, as the sidebar that slides out; without the frame it
  reaches them.
- The strip that reacts is 16 points tall, and 10 where a page reaches the
  window's top (no frame around the page): taller than the sidebar's strip
  is wide, as the pointer comes to it across the page. Settings →
  Appearance → **Top bar hover distance**, offered while the bar hides, sets
  its height instead, 1 to 42 points (the bar's height); "Auto", the default
  and what Reset goes back to, leaves it at 16 and 10. The hover delay
  ("Hiding and resizing") counts for it too. On Windows and Linux only
  the window in use reacts. Under Wayland the strip is a window of its own,
  as the sidebar's, and a press or a finger on it brings the bar at once.
- What the bar holds slides in from the top and, when the bar leaves, out
  again before it is gone, unless Animations are off ("Hiding and
  resizing"). The bar's background stays in place meanwhile, as its window
  does.
- The bar leaves a moment after the pointer left it, or on Esc once a click
  gave it the keyboard; the keyboard then goes back to the page. It stays
  while one of its small windows is open (the site controls, the copy
  menu, an extension's menu, the grid of extensions), and slides in for one
  that a key opens. A bar a finger brought leaves when a page takes the
  keyboard back.
- The bar that slid in has everything the docked one has. On macOS it draws
  the window's close, minimize and full screen buttons itself, at its left
  end: the window's own are hidden while the bar hides, as they would lie
  over the sidebar's first rows.
- Empty space in it drags the window on macOS and Windows, and a
  double-click maximizes it. On Linux the gap around the pages drags the
  window.
- The hidden sidebar's edge and the sidebar that slides out start below the
  bar's place, so the window's buttons at the bar's ends stay in reach.
- A page in full screen has neither the strip nor the bar.

## Spaces in the footer

Settings → Appearance → **Spaces in the sidebar** chooses how the footer
shows the spaces, between the library button and "+":

- **Icons** (the default): one icon per space, the current one in its
  space colour. A click goes to the space, a right-click opens its menu, a
  drag reorders (`spaces.md`; the private space's icon does not drag). When
  they do not all fit, the footer shows as many as fit whole, the current
  space in their middle (short of the ends of the list), with an arrow on
  each side to the previous and next space; a space dragged onto an arrow
  moves one place that way. The icons slide along as the current space
  changes.
- **Dots**: one dot per space, the current one in its space colour and
  in the middle; the others fade toward the ends. A click left of it goes
  to the previous space, right of it to the next; a hover names that
  space.
- **Arrows only**: the arrows to the previous and next space, beside "+".

The arrows go from the last space to the first and back, as
`Cmd+Option+Right` and `Cmd+Option+Left` do. The row never scrolls: a
two-finger sideways swipe on it switches spaces as anywhere on the sidebar,
and the icons or dots follow. A right-click beside the icons, on the dots
or on the arrows opens the current space's menu. The slim sidebar shows the
space in front whatever this says, and Settings hides the choice while it
is on. This device's own, `settings.appearance.space_switcher` (`"icons"`,
`"dots"`, `"arrows"`); it is not synced.

## Slim sidebar

Settings → Appearance → **Slim sidebar** (off by default, offered with the
top bar) narrows the docked sidebar to its icons. **Icon size** below it
chooses how big they are: very small (16 points), small (20), medium (24,
the default) or large (28). The sidebar is 32 points wider than its icons at the default
text size, and grows with it. It counts only with the top bar, which holds
what needs the width: the window's buttons, navigation and the address.
Turning the bar off shows the sidebar at its width; turning it on again
makes it slim again.

- Favorites stand in one column. The space shows its icon; pinned tabs,
  folders and Today tabs show theirs, without a name. A hover
  shows the name and address in the system's label. An unread tab has a dot
  at its icon's corner, and an unloaded page's icon keeps its colours, a
  little faded.
- An open folder's tabs follow its icon on a faint ground, not indented.
  The pages of a split stand one below the other in its tile. A media row
  shows the tab's icon and play or pause. The divider shows its line only.
- The footer stacks the library button, the space in front and "+". A
  click on the library button or on "+" opens their entries as a menu; one
  on the space opens the list of spaces (`spaces.md`).
- Right-click menus open in a small window of their own at the pointer,
  as the sidebar could not hold them; it closes on a pick, on Esc or when
  it loses the keyboard. A click on the space icon opens the space's menu.
- While it shows what needs the room, the sidebar takes its full width and
  the pages make way: a library view (bookmarks, history, downloads,
  archive), a name being edited, the icon picker. It turns slim again once
  that closes.
- It has no edge to drag, and Settings hides the width while it is on.
  Hidden (`Cmd+S`), the sidebar that slides out is slim too.
- Both choices are this device's own, `settings.appearance.slim_sidebar`
  and `slim_icons` (`"very_small"`, `"small"`, `"medium"`, `"large"`); they
  are not synced.

## Frame around the page

Settings → Appearance → **Frame around the page** says when a page has the
gap to the window's edges and the sidebar, and its round corners:

- **Always** (the default).
- **Not in full screen**: the pages of a full screen window have none.
- **Never**.

Without the frame a page reaches the edges of the window and the sidebar,
with square corners. On macOS a corner of the page that lies in a corner of
the window follows the window's round corner. The pages of a split keep the
gap between them, where they are resized. A peek keeps its round corners,
and so does a web panel that lies over the pages. It switches at once,
without a restart, and is the same in every window.

## Notifications

Every message shows in one place, the notification panel over the pages:
permission requests, a new version, downloads, the app's short messages
("Split view holds up to four pages", "Saved to the bookmarks of …") and
what copying a link did, whether the sidebar or the top bar is on screen or
not. A short message stays 3 seconds, longer while the pointer rests on it.

Settings → Appearance → **Notifications** chooses the panel's corner of the
page area: top left, top right (the default), bottom left or bottom right.
Inside the page area it never covers the docked sidebar or the top bar; a
hidden sidebar that slides out lies over the pages and can meet a panel on
its side. A page area narrower than the panel makes the panel narrower. In
a bottom corner the cards stack upwards from the edge. It moves at once,
with the cards it shows, and is the same in every window.

## Keyboard

| Action | Shortcut |
|---|---|
| New tab (command bar, or an extension's new tab page) | Cmd+T |
| Change the address | Cmd+L |
| Close the tab | Cmd+W |
| Reopen the last archived tab | Cmd+Shift+T |
| The tab used before this one, and further back or forth (below) | Ctrl+Tab / Ctrl+Shift+Tab |
| Tab 1 to 9 of the space (pinned first, then Today) | Cmd+1 to Cmd+9 |
| Pin or unpin the active tab | Cmd+D |
| Open the active tab's links as a tree, or not ("Trees" above) | none until chosen in Settings → Shortcuts |
| Show or hide the sidebar | Cmd+S |
| Back / forward / reload | Cmd+[ / Cmd+] / Cmd+R |
| Reload without the cache: the page and its files are fetched anew; cookies and storage stay | Cmd+Shift+R |
| History | Cmd+Y |
| Bookmarks / archive | Cmd+B / Cmd+Shift+A |
| Bookmark the active tab's page | Cmd+Shift+B |
| Print the page | Cmd+P |
| Find in the page / next / previous match | Cmd+F / Cmd+G / Cmd+Shift+G |

These are the keys until the user changes them (`shortcuts.md`); the digits,
back, forward and both reloads are fixed. "Show or hide the sidebar", "Pin or
unpin the active tab", bookmarking the page, history, bookmarks, the archive,
print and find go to the page first, which may use the key itself. The six
shortcuts above "Pin or unpin" are taken before the page sees the key.

On Linux under Wayland the page keeps the keyboard for its own keys (space
to play a video): a click on a top bar button leaves it with the page, and
a window that comes back from another program gives it to whichever had
it: the page, its docked DevTools or the sidebar. Coming back by a click
into the sidebar gives it to the sidebar, to the field clicked into.

`Ctrl+Tab` goes to the tab used before this one, and pressed again, back:
the tabs are taken by last use, the favorites and the tabs of the current
space together. With Ctrl held, each further Tab goes one tab further back
(`Ctrl+Shift+Tab`: the other way), around the nine used last, and after
150 ms a list over the page shows them with the one it stands on marked.
Letting go of Ctrl chooses that tab; choosing a tab or a space some other
way ends the round. The list never takes the keyboard.

| Setting | Values | Default |
|---|---|---|
| Settings → Tabs and archive → "Ctrl+Tab goes through the tabs" | by last use, in sidebar order | by last use |

In sidebar order the two keys go through the rows of the current space in
the order of `Cmd+1` to `Cmd+9`: the pinned tabs, those in open folders
included (closed folders are passed over), then Today; after the last comes the first. The tabs of
a split count one by one, so the keys can leave a split or move within it.
Favorites are not part of the round; from a favorite the keys go to the
first or the last row.

The order of last use is kept while Magnetite runs; after a restart the
tabs count by the time they were last chosen. The setting stays on the
device.

## Data

The favorites are written twice, in `state.json` and to the sync server:
as `favorite_list`, one list in the order of the sidebar in which each
favorite names its profile (`profile_id`), and as `favorites`, a list per
profile, which is what versions before the one list read and write. Such a
version shows its lists as before, carries `favorite_list` along untouched
and changes only its own lists. So where both are there, `favorites` says
which favorites there are, what each holds and which profile it runs in,
and `favorite_list` says their order; a favorite it does not name stands
behind the one before it in its profile's list. Without `favorite_list`
the order is list after list in the order of the profiles, as it was;
without `favorites`, the one list says it all. Each list per profile is
written in the order its favorites have in the one list. The lists per profile go
once such versions are gone (`SidebarSnapshot`, `Written` in
`crates/core/src/model.rs`).

`<data-dir>/state.json` holds the sidebar (profiles, favorites, spaces with
their pinned tree and Today list), the active space and the active tab of
each space. It is written whole after every change, readable by its owner
only.

Icons: for a page in the default profile the sidebar shows the icon the page
reported (its address is kept per tab in `state.json`). Otherwise it uses
the local cache, `<data-dir>/favicons/<host>.png`, written when a page loads
(never for a private profile). A page of a private profile fetches its icon
itself, in its own context, and the sidebar shows it from memory; it is
not saved. An extension's page shows its extension's icon
(`magnetite://ui/ext-icons/<id>`): the sidebar cannot load the page's own.
Without an icon the row shows the first letter of the host. The sidebar never fetches the icon of a site that was
not opened.

## Not built yet

- Changing the home page of a pinned tab or favorite without pinning it
  again, and a "back to home page" control for favorites.

Code: `crates/core/src/{model,sidebar,unread}.rs`, `crates/app/src/app/tabs.rs`,
`crates/app/src/state/{tabs,folders,profiles}.rs`,
`crates/engine/src/{keys,frame,floatbar,favicon}.rs`,
`crates/ui/web/src/{App,Rows}.tsx`.
