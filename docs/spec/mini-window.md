# Mini window

A mini window is one page in a small window of its own, outside the main
window's sidebar and spaces. It is for a link from another app and for a
quick look-up from anywhere: read it, close it, or move it into a space as
a tab.

## Opening

| Trigger | Result |
|---|---|
| A link from another app | A mini window, while Settings → Links → "Open links from other apps in" says "a mini window" (the default), also for a site a rule names a space for (`spaces.md`, "Links from other apps") |
| The quick search's keys (`Ctrl+Option+Cmd+Space`), in any app | The quick search (below); Enter opens the pick in a mini window |
| File → New Mini Window | The same, from Magnetite's menu bar, which shows the same keys |
| "Open Link in New Window" in a page's menu | A mini window with that link, in the page's profile |
| "Open Image in New Window" in a page's menu | A mini window with that image, in the page's profile |

- A new installation opens links from other apps in a mini window; the
  welcome page asks (`first-start.md`). "A new tab" and "a peek window"
  (`peek.md`) are the other choices. An installation from before mini
  windows were the default keeps what it had.
- An address Magnetite does not open from that source, such as
  `javascript:` or `data:`, opens nothing (`docs/design/security.md`).
- Several mini windows can be open at once. Each new one opens centred on
  the screen with the pointer, 880 × 680 points at most, a little lower and
  further right than the one before.
- A new mini window comes to the front with the keyboard in its page.

## Quick search

The quick search's keys open the command bar (`command-bar.md`) in a
window of its own: 640 points wide, near the top of the screen with the
pointer, above other apps' windows. It finds addresses, web search, site search
(`gh rust`), bookmarks and visited pages; tabs, archived tabs and commands
are left out. Enter opens the pick in a new mini window. `Shift+Enter` and
`Cmd+Enter` do the same as Enter here. Esc, or a click into another window,
closes it; opened from another app and closed without a pick, that app gets
the keyboard back.

- The keys are `Ctrl+Option+Cmd+Space` on macOS and `Ctrl+Alt+Space` on
  Windows until the user changes them: Settings → Shortcuts → Magnetite →
  "Quick search (New Mini Window)" (`shortcuts.md`, "Keys from every
  app"). "Remove" turns the quick search off on this device; the keys are
  each device's own.
- The keys work while another app is in front, and in Magnetite's own
  windows. The system hands Magnetite this one combination only; no
  accessibility permission is needed, and no other typing reaches
  Magnetite. Windows refuses keys another program has registered, and
  Magnetite does without them then. macOS registers them all the same;
  which app then gets a press is not known. File → New Mini Window works
  while Magnetite is in front either way.

## The window

A row above the page holds, from left to right:

| Control | Does |
|---|---|
| ← → | back and forward in the page's history (dimmed when there is none) |
| ↻ | reload |
| The address field | shows the page's address without `https://`, a long one cut off at the end. It is edited in place; Enter goes to what it holds, in this window |
| 🔗, at the field's right end | copies the page's link, as Copy Link does; shows a tick for a moment |
| The profile, with a dot in its colour | the profile the page runs in, when it is not the profile of the space "Open in" names (below) |
| "Open in <space>" | keeps the page as a tab of the space in front of the main window, or of the space a rule named for the link (`Cmd+O`) |
| ▾ | a menu of all spaces: "Open in <space>" for each |
| ✕ | close (not on macOS, which has its own buttons, below) |

- The window has rounded corners and a shadow, and is moved by the gap in
  the row after the address field. It takes the page's title as its own.
- On macOS the system's close, minimize and zoom buttons sit at the row's
  left end, before ←, as in every other window. The green one zooms the
  window; it does not take it into full screen, as the page can move into
  the main window at any time. A page's own full screen (a video's) takes
  the window there all the same. They go when the page becomes a tab.
- The profile shows where the page runs in another profile than the space
  "Open in" names: a link to the site of a favorite with a profile of its
  own, or a page opened from a tab of another profile. A tab made of the
  page keeps that profile; its row names it in a space of another profile
  (`sidebar.md`, "Tab rows"). The name follows when "Open in" names another space, such as
  when another space comes to the front. Only a profile the sidebar lists
  shows: not an isolated one, not one of the private space's. A profile
  without a colour has a grey dot.
- A click into the address field puts the cursor where it lands; `Cmd+L`
  puts the keyboard there with the whole address selected. What the field
  holds is read like the command bar's input: an address, a web search or
  a site search (`gh rust`). An address Magnetite does not open
  (`docs/design/security.md`) does nothing. Enter gives the keyboard back
  to the page, and so does `Esc`, which leaves the page where it is and
  the field showing its address again.
- The copied link is the one Copy Link gives: without tracking parameters
  while Settings → "Remove trackers from copied links" is on. Copied by key or
  from the menu bar, the link button shows the tick too.
- The page runs in the profile of the space in front of the main window
  when it opens, like a peek opened by a link from another app. A link to
  a site with a rule runs in the profile of the rule's space, or in an
  isolated profile of its own for a rule for "an isolated tab", which a
  tab made of it keeps (`spaces.md`, "Isolated tabs"). One without a rule
  to the site of a favorite with a profile of its own runs in that
  profile (`spaces.md`, "Links from other apps").
- A link in the page navigates it. A link that asks for a new tab or window
  follows the rules for pages (`peek.md`): it opens in the main window, as
  a peek or a tab, and the main window comes to the front.
- In the page, `Cmd+W` closes the mini window; `Esc` belongs to the page.
  Reload, back, forward, zoom, find, Copy Link, Print and developer tools, by key
  or from the menu bar, act on the mini window's page; `Cmd+L` goes to its
  address field. Developer tools open
  in a window of their own. `Cmd+Shift+B` (bookmark the page) does nothing
  there. Every other Magnetite shortcut brings the main window to the front
  and acts there.
- A page that asks for a permission (location, notifications, camera…)
  asks with Chromium's own prompt in the mini window; the notification
  panel belongs to the main window.

## Moving into a space

"Open in <space>", the menu or `Cmd+O` makes the page a new Today tab of
that space, at the top or bottom as new tabs go (`sidebar.md`). The page keeps its window, so it does not reload, and
the tab knows at once what the page was doing (history, media, connection),
as a kept peek does. Not on Linux, where a window of its own cannot become
part of the main window: the mini window closes and the tab loads its page
again, at the address it had. A `blob:` page stays in its mini window
there, since its address may not load again. The page stays in its profile, also when that is not the
space's. The main window comes to the front with the tab active, switching
space if needed.

## Closing

✕ (on macOS the red button) or `Cmd+W` closes the window and drops its
page: it is not archived and nothing is saved, like a closed peek. Quitting
Magnetite closes every mini window.

## Data

A mini window lives in memory only: it is not written to `state.json`, not
synced, and gone when Magnetite quits. Its page uses the profile's cookies
and cache like any tab, and its visits go into its profile's history like
a tab's (`history.md`); a private profile's leave none. The choice for links from
other apps is `settings.external_links` (`"tab"`, `"peek"` or `"mini"`) in
`<data-dir>/state.json`; it syncs between devices (`sync.md`). The quick
search's keys are saved like a shortcut's (`shortcuts.md`, "Data"), but
do not sync.

## Limits

- The link preview at the bottom of the page (`site-controls.md`) and the
  address row's site panel are the main window's: a mini window has
  neither.
- No quick search on Linux: the system hands no keys of other apps over,
  and Settings does not list it there.

Code: `crates/app/src/app/mini.rs` (`open_mini`, `mini_to_tab`,
`mini_navigate`, `mini_shortcut`), `events.rs` (`Ask::target`), `crates/app/src/state/tabs.rs`
(`keep_mini`), `crates/engine/src/mini.rs` (the row, `mini_to_tab`),
`content.rs` (`create_page`), `overlay.rs` (`open_quick_search`),
`keys.rs` (`apply_system_keys`), `mac/hotkey.rs`, `win/hotkey.rs`,
`menubar.rs`, `crates/ui/web/src/CommandBar.tsx` (`quick`
mode). Why the window is kept when it becomes a tab: ADR-0010.
