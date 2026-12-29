# Extensions

Chrome extensions run through Chromium's own extension system
([ADR-0003](../adr/0003-extensions.md)) and install from the Chrome Web
Store inside Magnetite. Magnetite adds its own places to reach them:
buttons in the sidebar, an Extensions menu in the menu bar and a section in
Settings.

## Where extensions show

| Place | What it offers |
|---|---|
| Sidebar, address row | Up to three pinned extensions after the address, then a puzzle button that opens the grid of all extensions; the copy button stays at the end. Click: open the extension. Right-click: "Options" (if it has some), "Manage extension", "Remove from Sidebar" ("Remove from Top Bar" while the top bar holds the icons) |
| Sidebar, extension bar | With Settings → Appearance → "Extension bar" on: the same icons in a row of their own below the address, not beside it. The puzzle button is at its right edge |
| Top bar | The same icons, after the address, then the puzzle button |
| Grid of extensions | Opens from the puzzle button: every extension as an icon. Click: open the extension. The pin at an icon's lower right corner pins or unpins it. "Manage extensions" below the grid opens `chrome://extensions` |
| Menu bar → Extensions (macOS) | Every extension (click opens it), "Show in Sidebar" to pin or unpin each, "Manage Extensions…", "Chrome Web Store…" |
| Settings → Extensions | With more than one lasting profile, the profile the page is about; its extensions with a switch for the sidebar; what only other profiles have, with "Add to <profile>"; "Chrome Web Store", "Manage extensions", "Show the Chrome toolbar inside pages", "Keep unpacked extensions on when Developer mode is off" |

- The lists hold enabled extensions that have a toolbar action, sorted by
  name. Chromium's built-in extensions are left out. An extension that was
  just removed or turned off leaves the lists at once, though Chromium
  writes that to disk some seconds later; a new one shows once it is
  written. Settings → Extensions looks again every few seconds while it
  is open.
- Extensions are per profile. The lists show those of the profile the page
  in front uses: the active tab's profile, else the active space's.
- An extension is installed profile by profile; Chromium has no install
  that counts for several. With more than one lasting profile, Settings →
  Extensions asks which profile it is about (`settings.md`), starting
  with that of the space in front, so every profile's extensions are
  reached from any space. It lists the extensions of the profile chosen,
  each with its switch for the sidebar, and below them "In your other
  profiles": what only other profiles have, each with those profiles and,
  when it is from the Chrome Web Store, "Add to <profile>": the
  extension's store page opens as a tab that runs in the profile chosen,
  where the user confirms the install. The copies are separate: each has
  its own data and its own on and off.
- "Chrome Web Store" and "Manage extensions" there open as a tab that runs
  in the profile chosen, so what is installed, turned off or removed there
  counts for it. The tab is in the space in front, and when the profile
  chosen is not that space's, its row names the profile (`sidebar.md`,
  "Tab rows"). Each profile has one such tab there, pinned or not: asked for
  again, the one that is open comes to the front. The switches are the pins of the profile chosen. With one profile and several
  spaces the page says that all spaces share its extensions.
- A private profile (a favorite set to "Private", and the tabs of the
  private space, `spaces.md`) has no extensions of its own. Those of the
  default profile with "Allow in Incognito" switched on (Manage extensions
  → Details) run in it and are listed, without "Options"; the others do not
  run there. Such an extension works on its own data as everywhere else: a
  password manager stays unlocked. It sees the pages of every private tab it
  runs in.
- The sidebar's address row shows the first three pinned extensions, fewer
  only in a narrow sidebar or with large text, then the puzzle button and the
  copy button. An address too long for the rest of the row fades out where
  the icons begin. An open peek (`peek.md`) keeps the puzzle button beside
  its controls; with the extension bar on, the button stays in that bar.
  Without an extension installed the row has neither icons nor the button.
- The grid shows all extensions of the lists above, by name, pinned or not.
  It opens below the button's row, over the sidebar; below the top bar it is
  a small window. A click on an extension closes it and opens the extension
  as its icon would. A pinned extension always shows its pin, the others
  while the pointer is over them or they have the keyboard; pinning leaves
  the grid open. While three are pinned, the other pins do nothing and say
  why, except in the extension bar's grid: that row has room for more. "Manage
  extensions" opens `chrome://extensions` as a tab in the profile the grid is
  about, or goes to the one that is open, back to the list if it shows one
  extension. Esc or a click outside closes the grid.
- The top bar shows as many pinned icons as fit beside the address. The
  puzzle button after them takes one of the places. The address comes first:
  in a window too narrow for a single place the bar shows neither icons nor
  the button. On macOS the menu bar still has them all.
- The extension bar (Settings → Appearance → "Extension bar", off by
  default, offered while the layout is "Sidebar") moves the sidebar's
  icons into one row below the address: as many pinned icons as fit, seven
  at the default width and ten at the widest, with the puzzle button at its
  right edge.
  The row is hidden while no extension is installed.
- Installing happens on the Chrome Web Store page; removing, turning off
  and site access on Chromium's own page, `chrome://extensions`. Both open
  as tabs. `--load-extension <dir>` (repeatable) loads an unpacked one.
- Manifest V2 extensions install and run as Manifest V3 ones do. Chromium
  switches them off; Magnetite's CEF leaves them on
  (`extension-manifest-v2.patch` in Magnetite's CEF). The Chrome Web Store
  no longer offers them, so one is loaded unpacked: "Developer mode" and
  "Load unpacked" on Manage extensions, or `--load-extension`. Both of
  Manifest V2's toolbar actions, `browser_action` and `page_action`, put
  it in the lists; a manifest of version 3 has only `action`. Chromium
  still lists a note that Manifest V2 is deprecated under the extension's
  errors.
- Chromium switches every unpacked extension off while "Developer mode"
  is off, so a Manifest V2 one needs it left on. "Keep unpacked extensions
  on when Developer mode is off" (Settings → Extensions, off by default,
  this device's own) lifts that from the next start: Magnetite starts
  Chromium with `--magnetite-keep-unpacked-extensions`, which only
  Magnetite's CEF knows. The risk the switch accepts: an unpacked
  extension another program put into the profile stays on too; Manage
  extensions lists it for review.
- "Show the Chrome toolbar inside pages" (off by default) adds Chromium's
  own toolbar row, with its extension buttons, above every page. It applies
  to tabs loaded from then on. `--chrome-toolbar` turns it on for one run.

## Opening an extension

- A click runs the extension's action for the page in front: the open peek,
  else the active tab (in a split, the focused page). Its popup opens a
  little inside that page's upper corner: with the top bar on at the right,
  the side of the top bar's buttons, else on the sidebar's side. It acts on
  that page: a password manager fills it, a blocker's switch applies to its
  site.
- The popup is a small window of its own. Its title row, a slim strip with
  the extension's name on one line and a close button, always shows above
  it on macOS and Wayland, elsewhere while the pointer is over it, and
  moves it (not on Linux). It stays open while the page, the app or another
  window is used, and in front of its page's window, also when the page is
  clicked; other
  windows and apps can still cover it (with X11 not while its page shows).
  It keeps its place on screen, also on another display: moving the page's
  window leaves it where it is (on Wayland it moves with it). Once moved by
  its title row, the extension's next popup opens at that place, at the
  same distance from the page's corner, also after a restart and outside
  the page's window; a move in a private window is not kept. Other
  extensions' popups stay open too; one that would open where another
  already is opens a step down and away from the corner instead, and the
  one used last is in front. Opening the same extension again on that
  page brings its popup to the front; while a popup opens, its button
  ignores more clicks, for at most five seconds. While another tab or
  space is in front the popup is hidden and paused, and it comes back as
  it was (with X11 in the order the popups opened). It closes on Escape,
  when the extension closes it, and with its page.
- With the Chrome toolbar inside pages on, a popup opens under its button
  there and closes as in Chrome. On Windows, one still open while another
  tab or space is in front is hidden, and it comes back with its page.
- On a page the system's engine shows (`protected-video.md`) the popup
  opens the same way on macOS and is told the page's address, but the
  extension does not reach the page: nothing is filled in.
- That page is also what Chromium tells the extension when it asks for
  the tab in front (the active tab of the window focused last). To
  extensions a Magnetite window is one window, and its active tab is the
  page it shows. Which window was focused last goes by its pages: the page
  is made the one focused last as its action runs, and on macOS a click
  into a page or choosing a tab makes it the one focused last too, on
  Linux it does not.
- With no page open, a notice asks to open one first.
- "Options" opens the extension's options page as a tab, in the profile of
  the page in front, where the extension is installed.
- "Manage extension" opens the extension's details on Chromium's extensions
  page (`chrome://extensions/?id=<id>`) as a tab, in the profile it is
  installed in: that of the page in front, or the default profile behind a
  private one. There are its site access, its permissions, "Allow in
  Incognito", removing it and, for one from the Chrome Web Store, its page
  there.
- Pages an extension opens itself (a welcome page, `chrome.tabs.create`, a
  normal window) open as Magnetite tabs in the profile they came from. A
  pop-up window (Bitwarden's passkey window) opens as a small window of its
  own, as in other browsers.
- A tab from `chrome.tabs.create` is the tab the extension got back: its id
  stays good for `chrome.tabs.get`, `update` and `remove`, and
  `active: false` opens it in the background, marked unread. `index`
  counts the tabs of the window (the one named with `windowId`, else the
  current one) in their order (below): the tab opens right above the tab
  at that index, or right below the last one, in the same list; next to a
  pinned tab or a favorite it stays with the other new tabs of Today
  (`sidebar.md`). `pinned: true` opens it among the space's pinned tabs,
  beside that tab when it is pinned too, else at the top, as a tab pinned
  by hand. Without `index` the tab goes where new tabs go (`sidebar.md`),
  and `chrome.tabs.onMoved` follows its `onCreated` when that is not the
  end of the window.
- A normal window from `chrome.windows.create` opens its addresses as tabs
  in the same way: the first where a new tab goes, each further one right
  below the one before. The window the extension got back is the
  Magnetite window they opened in, and its id stays good:
  `chrome.windows.get` finds it, with them among its tabs. `focused: false`
  and `state: "minimized"` open the tabs in
  the background; the window's size, place and other states do not apply
  to tabs.
- The tabs of a Magnetite window, to extensions, are its loaded pages,
  those of every space in it with the extension's profile, with one window
  id for as long as one of them is open; the pages of another profile in
  it (the private space, a space with a profile of its own) are a window
  of their own: `chrome.tabs.query({currentWindow: true})`,
  `chrome.windows.getAll({populate: true})` (one entry per Magnetite
  window) and the tabs' `windowId` agree, so a tab manager such as OneTab
  saves and closes all of them. A tab that is not loaded has no page and
  is left out. `chrome.tabs.onActivated` comes when another page of the
  window is shown. `chrome.tabs.update` with `active` shows the tab in its
  window, as a click on its row there. `chrome.tabs.highlight` does so for
  the first tab it names: a window shows one tab, the only one
  highlighted. `chrome.tabs.remove` closes a tab as the user's close does: a
  Today tab goes to the archive, a pinned tab or favorite is unloaded and
  stays. `chrome.tabs.discard`, which tab suspenders use, unloads a tab
  out of sight as Magnetite's own suspending does: it keeps its row, loads
  again when it is opened, and is no tab to extensions until then. A page
  on screen, a peek or a responsive view's phone loads again at once.
  `chrome.windows.remove` closes every page of the window that way
  and leaves the window open.
- The tabs of a window are in the sidebar's order: the favorites, then
  each space's pinned tabs (a folder's tabs where the folder is), then its
  Today tabs. `tab.index` counts them, `chrome.tabs.query` lists them in
  that order, and `chrome.tabs.onMoved` comes when a tab changes its place
  among them, by hand too.
- `chrome.tabs.move` moves a tab in the sidebar, before the tab at `index`
  of the window (the tabs it moves do not count), or after the last one
  (`index: -1` or past the end); further tabs it names follow the first in
  their order. A favorite stays among the favorites and a pinned tab among
  its space's pinned tabs, as Chrome keeps a pinned tab with the pinned
  ones: beside that tab when it is in the same list, else at the end of
  its list nearer to it. A Today tab goes to the Today tabs of that tab's
  space, and keeps its profile. A page of a split view stays where it is.
  With the `windowId` of another window the tab shows in that window, and
  `chrome.windows.create` with `tabId` opens a new window showing it, with
  the addresses it names as tabs after it. Where a tab cannot go to
  another window, it stays where it is (with the addresses after it): with
  single window mode on, on Windows, where a page cannot change windows
  without loading again, and for a tab of the private space while that has
  a window of its own. `chrome.tabs.onDetached` and `onAttached` come when
  a tab goes to another window this way, or is shown there by hand.
- To extensions, pinned tabs and favorites are pinned (`tab.pinned`,
  `chrome.tabs.query({pinned: true})`), and other tabs are not.
  `chrome.tabs.update` with `pinned` pins a tab at the top of its space's
  pinned tabs or moves it back to Today, as by hand; a favorite stays a
  favorite, and the private space keeps only Today tabs.

## New tab page

An extension can replace Chromium's new tab page (`chrome_url_overrides.newtab`
in its manifest, as Momentum, Bonjourr or Tabliss do). Magnetite has no new
tab page: New Tab opens the command bar (`command-bar.md`). Settings → Tabs
and archive → "New Tab opens" offers the extension's page instead.

- The choice shows while the profile of a space (other than the private
  one) has such an extension:
  "Command bar" (the default) or the extension's name. With different ones
  in different profiles the second choice is "Extension's page", and the
  line below names each with its profile ("Momentum in Main, Bonjourr in
  Work").
- With the extension chosen, New Tab (`Cmd+T`, File → New Tab, the New Tab
  row, "+" → New Tab) opens the page of the extension in the active space's
  profile as a new Today tab, at its `chrome-extension://` address. A Today
  tab of the space that shows the page already comes to the front instead:
  New Tab does not pile up copies. With several such extensions there, the
  one Chromium shows: the first of its overrides, which Settings reads from
  the profile's preferences file while the profile has no page open, so it
  names the page New Tab then opens.
- A tab an extension asks for without an address (`chrome.tabs.create({})`)
  follows the choice: with the extension chosen it opens that page as a
  Today tab, with "Command bar", or where the profile has no such
  extension, it opens nothing. An explicit `about:blank` opens a blank tab
  either way, keeping its Chromium tab id so the extension can navigate it
  later.
- A space whose profile has no such extension, and the private space, keep
  the command bar: Chromium shows no extension's page as a private
  profile's new tab page either. `Cmd+L` and a click on the address open the
  command bar whatever the choice.
- The tab shows the extension's icon, and the address row the page's title,
  as for the extension's other pages.
- Removing the extension hides the choice, which stays: New Tab opens the
  command bar until such an extension is there again.
- Chromium's own new tab page is not offered: the command bar takes its
  place.

## Checked extensions

Tried by hand:

| Extension | Its job | macOS (Apple silicon) | Linux (x86_64) | Windows (x86_64) |
|---|---|---|---|---|
| Bitwarden | Password manager: its popup fills a saved login | yes | not checked | yes |
| uBlock Origin Lite | Blocker on `declarativeNetRequest` | blocks (adblock-tester.com: 100 of 100, 46 without it) | not checked | not checked |
| Dark Reader | Changes pages: its popup acts on the page in front, also after a tab switch | yes | yes | not checked |

## Pinning

- Nothing is pinned until you pin it.
- "Pin to toolbar" on Chromium's extensions page counts too, the moment
  it is toggled (Magnetite watches Chromium's pin preference). Magnetite
  remembers Chromium's pins per profile; an extension newly pinned there
  joins the sidebar, one unpinned there leaves it. A change made in
  Magnetite afterwards stays until Chromium's pins change again.
- Pins are per profile, as extensions are: each lasting profile has its
  own list of extension ids, in order, and the sidebar shows that of the
  profile the page in front uses. A pin made in one profile is none in
  another. A profile that never had a pin changed shows those of the
  default profile (which is also what a data folder from before per-profile
  pins goes on showing everywhere, until the first change). A private
  profile shows the default profile's.

## How it works

- **List:** `extensions.rs` reads `extensions.settings` from the profile's
  `Preferences` and `Secure Preferences` for each extension's location and
  state, then its `manifest.json` for the name (localised through
  `_locales`), icon and options page. It reads again when Chromium rewrites
  either file. An extension loaded with `--load-extension` is listed only
  in a run whose command line names its folder: Chromium keeps its entry
  afterwards but does not load it. An extension opens only if it is listed
  for the profile of the page it acts on; one Chromium has not loaded
  there would only get an error back. The sidebar gets the list with
  every state update and checks once a minute; the menu reads it each time
  it opens. Icons are served as `magnetite://ui/ext-icons/<id>`.
- **Opening:** `Extensions.triggerAction` on the private DevTools pipe
  ([ADR-0007](../adr/0007-private-devtools-pipe.md)), for the tab target of
  the page. Every page window is a browser window of its own, so the tab is
  the one in the page's window (`Browser.getWindowForTarget`). It is looked
  up once per page. `Target.activateTarget` on that tab goes first: it
  activates the page through Chromium's own window code
  (`BrowserView::Activate`), which moves it to the front of Chromium's
  order of activation at once. Chromium learns that from the system's
  window activation otherwise, which never reaches a page window on Linux.
- **Anchor:** every page window carries Chromium's toolbar in its own
  views, out of sight: a row one point tall above the page holds a 400 pt
  box that shifts the toolbar up past its top edge. Chromium anchors popups
  and its own bubbles to the extension buttons there.
- **Stray windows:** windows Chromium opens by itself get Magnetite's
  default client (`stray.rs`). The window is hidden at once, its first
  address opens as a tab, and the window closes. A new-tab page opens
  nothing, and neither does the page an extension shows in its place
  (Chromium's `extensions.chrome_url_overrides` preference names it):
  after an install from the Chrome Web Store Chromium opens a window with
  a new tab by itself, to show its "added to Chromium" notice at, and that
  window closes unseen. DevTools that Chromium opens itself (Inspect on a
  popup) keep
  their window, and so does an extension's pop-up window
  (`chrome.windows.create({type: "popup"})`, such as Bitwarden's passkey
  window): it is shown with the keyboard, as in other browsers, because
  the extension waits for it and gives up when it closes. On macOS a
  pop-up window is told apart by its window lacking a tab strip (no
  full-size content view), on Linux and Windows by Chromium's "Pin tab"
  command, which only normal windows have (`stray.rs`).
- **Engine patches:** every release builds with Magnetite's CEF
  ([magnetite-cef](https://github.com/magnetite-browser/magnetite-cef)),
  whose `extension-*.patch` files this relies on. With them Chromium
  counts only the page activated last as active, not every page whenever
  the main window is (`extension-last-active.patch`), and calls a page's
  window a normal one, not a pop-up window (`extension-window-type.patch`),
  so an extension that asks for the tab in front gets it. A tab from
  `chrome.tabs.create` and the tabs of a normal window from
  `chrome.windows.create` keep their ids, and Magnetite is told the index
  and pinning asked for and when an extension pins or unpins a tab
  (`extension-tab.patch`). The pages of a Magnetite window are the tabs of
  one window, and Magnetite is told when an extension activates, removes
  or closes them (`extension-window-tabs`, `pinning.rs`). Magnetite gives
  the tabs their order and is told when an extension moves one
  (`extension-tab-order`, `tab_order.rs`). Chromium's tab of
  each page is pinned as the
  page's tab is in Magnetite (`tab-strip-pinned.patch`, `pinning.rs`).
  Manifest V2 stays on (`extension-manifest-v2.patch`). A build from source with the
  official CEF has none of this.

## Data

- Pins: `settings.pinned_extensions` (the default profile) and
  `settings.profile_pins` (the others) in `<data-dir>/state.json`, with
  Chromium's pins as last seen in `settings.chromium_pins_seen`. Neither is
  synced.
- What New Tab opens: `settings.new_tab_opens` (`"command_bar"` or
  `"extension"`), this device's own, not synced. The page itself is read
  from the extension's manifest and Chromium's
  `extensions.chrome_url_overrides`.
- Extensions and their data stay in Chromium's profile folders under
  `<data-dir>/cef`.
- Magnetite's own extension UI reads names and icons from disk and sends
  nothing. The Chrome Web Store is a Google site: installing from it
  contacts Google.

## Limits

- A popup opens at a corner of its page, not next to the extension's icon
  in the sidebar or the top bar. With the top bar on, a click in the
  sidebar that slid out opens it at the right as well.
- Popups as windows of their own were tried with one display only on
  Windows and Linux (X11 with Openbox and KWin, Wayland with sway).
  On Linux the title row does not move a popup. On Wayland a popup is part
  of its page's window and moves with it. With X11 popups stay in front of
  other programs' windows too while their page shows, and come back with
  their page in the order they opened.
- An icon's right-click menu is Magnetite's own: the site access submenu
  and the items an extension adds to its icon's menu itself
  (`chrome.contextMenus` for its action) are missing. An extension that adds
  them to a page's menu too, as OneTab does, has them there. The Chrome
  toolbar inside pages ("Show the Chrome toolbar inside pages") has
  Chromium's own menu with all of them.
- With no page open, `chrome.tabs.create` fails ("No current window") and
  opens nothing.
- An extension's "all tabs of this window" (OneTab's button) takes the
  loaded pages of the window's other spaces too.
- The window an extension gets from `chrome.windows.create` is the
  Magnetite window its tabs opened in, so closing that window again
  (`chrome.windows.remove`) closes every page of it, not only those tabs.
- `chrome.tabs.update` with `active` on a tab of another space goes to that
  space, as a click on the tab's row does.
- An extension's pop-up window is a plain Chromium window outside
  Magnetite's layout.
- Manifest V2 extensions were tried on macOS on Apple silicon only.
- A `page_action` is off on a page until its extension shows it there.
  Opening such an extension then shows Chromium's menu for it instead of
  a popup, as Chrome does.
- Without the DevTools pipe the buttons and menu entries open nothing. On
  Linux and macOS that happens only when Magnetite opened file descriptor 3
  or 4 itself before making the pipe; one it inherits there, as from
  AppImage's runtime, is moved aside.
- On a page WebView2 shows on Windows the buttons open nothing: it has no
  Chromium tab for the extension to act on (`protected-video.md`).

## Not built yet

- Badges, the count an extension shows on its icon.
- An extension bar below the top bar.

Code: `crates/engine/src/extensions.rs`, `devpipe.rs`, `stray.rs`,
`pinning.rs`, `content.rs` (`attach_toolbar`) and `menubar.rs`;
`crates/app/src/app/extensions.rs`, `crates/app/src/app/tabs.rs`
(`keep_extension_tab`, `extension_pinned_tab`),
`crates/app/src/app/shortcuts.rs` (`new_tab`) and
`crates/app/src/state.rs` (`follow_chromium_pins`);
`crates/ui/web/src/PinnedExtensions.tsx` and `SettingsPage.tsx`.
