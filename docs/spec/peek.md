# Peek

A peek is a temporary page shown over the current tab. It lets you look at
a link without leaving or replacing what is open, and then close it, keep
it as a tab, or put it beside the current tab in split view.

## When a peek opens

| Trigger | Where |
|---|---|
| A click on a link that leaves the tab's site | Pinned tabs and favorites |
| A link that asks for a new tab or window | Pinned tabs and favorites |
| `Shift`+click on a link | Any tab |
| "Open Link in Peek" in a link's menu | Any tab |
| "Open Image in Peek" in an image's menu | Any tab |
| "Search in Peek" in the menu of selected text: the search of the item above it, with the engine of Settings → Search | Any tab |
| `Shift+Enter` on an address, search, bookmark or visit in the command bar (`command-bar.md`) | Over the page in front |
| A link from another app | Only if the setting below says so |

- Pinned tabs and favorites are locked to the site of their pinned address
  (the same registrable domain), so the tab itself stays where it is. Only
  clicks count: redirects stay in the tab. A sign-in stays in the tab as
  well: a click to an OAuth or OpenID Connect sign-in (an address with a
  `client_id` and a `response_type` or a request object), and every click
  while the tab is away from its site, such as on the sign-in page a
  redirect took it to. The lock follows the pin state within a minute.
- Links opened in a new tab (`Cmd`+click, middle click, Open Link in New
  Tab) become Today tabs, never a peek; Settings → Links decides whether
  they wait, load in the background or come to the front (`sidebar.md`,
  "Tab rows").
- Settings → Links → "Open links from other apps in" offers "a mini
  window" (the default, `mini-window.md`), "a new tab" and "a peek window".
- A rule can send the links to a site to a space of their own: as peeks
  they open over that space, which comes to the front, in its profile; a
  rule for "an isolated tab" gives the peek an isolated profile of its own,
  and a link to the site of a favorite with a profile of its own runs in
  that profile (`spaces.md`, "Links from other apps").
- An address Magnetite does not open from that source, such as
  `javascript:` or `data:`, opens nothing.

## Behaviour

- The peek sits centred over the page area at 86 % of its width (less in a
  narrow window, to leave room for the buttons) and 90 % of its height. The
  pages behind it are dimmed; a click on them closes the peek. Not under
  Wayland for now: Chromium 160 draws pages over what lies on them, so
  there is no dim there and a click on a page behind goes to that page.
- A peek belongs to the tab it was opened over, and each tab has at most
  one: a new one replaces it. Switching to another tab, or opening one in
  front, hides the peek; it is back when its tab is in front again, as it
  was. Only the peek of the tab in front shows.
- A tab's peek closes with the tab: when it is closed, archived or its page
  is unloaded (`sidebar.md`, "Tab rows"). A peek opened while no tab is in
  front closes once one is.
- The peek runs in the profile of the page that opened it. A link from
  another app, or one picked in the command bar, runs in the active
  space's profile.
- A link inside the peek navigates the peek. A link there that asks for a
  new tab or window opens as a Today tab, like one from the tab itself; the
  peek stays with its tab. The menu of a link in the peek or in a web panel
  has no "Open Link in Peek", that of an image no "Open Image in Peek", that
  of selected text no "Search in Peek".
- While a peek is open, reload, back and forward (the sidebar's buttons and
  the menu bar's commands), zoom, Copy Link, the capture tool, developer
  tools and extension popups act on the peeked page. `Cmd+W` closes the
  peek; the tab behind it stays open. `Cmd+D` and `Cmd+Shift+B` do nothing
  while a peek is in front. The sidebar's back and forward buttons are lit
  by the peek's own history.
- A new address for the tab (`Cmd+L`) and adding a page to a split close
  the peek.

## Actions

| Action | How | Result |
|---|---|---|
| Close | `Esc`, a click on the dimmed area, the close button | The page is dropped: not archived, nothing saved |
| Keep as tab | `Cmd+O`, "Open as tab", "Keep" in the sidebar | A new Today tab of the active space, at the top or bottom as new tabs go (`sidebar.md`) |
| Open in split view | The split button | A Today tab right of the current tab |

- The buttons are a column of round buttons right of the peek (under
  Wayland on a dark strip). The sidebar shows "Peek ·" and the page title
  in place of the address field, with the same three actions. A peek that
  runs in another profile than the active space's (a link from another app
  to the site of a favorite with a profile of its own, a link from a tab of
  another profile) names that profile after its title, in the profile's
  colour, as a tab's row does (`sidebar.md`, "Tab rows"); an isolated
  profile is not named. The top bar's peek row does the same.
- `Esc` and `Cmd+O` count while the keyboard is in the peek.
- A kept page reuses the peek's window, so it does not reload, and the tab
  knows at once what the page was doing: its history, what it plays, its
  connection, its use of camera and microphone. It stays in the peek's
  profile, also when that is not the space's profile.
- "Open in split view" opens a plain tab instead when the current tab's
  split is full or no tab is open.

## Data

A peek lives in memory only: it is not written to `state.json`, not synced
and gone when Magnetite quits. Its page uses the profile's cookies and
cache like any tab. The choice for links from other apps is
`settings.external_links` (`"tab"`, `"peek"` or `"mini"`) in
`<data-dir>/state.json`; it syncs between devices.

## Limits

A page opened as a peek loads in a window of its own. It has no script
connection (`window.opener`) to the page that asked for it, and that page
gets no window back. The same goes for a tab opened in the background, and
for a page of the system's engine. A tab that a page opens in front
(`window.open`, a link with a target) is the page's own: the page gets its
window, so a site that goes to the address itself when its window was
blocked (the ads in Google's results) does not open it twice. In a pinned
tab or a favorite such a link is a peek, except for a sign-in (see above):
that tab is the page's own as well, so the sign-in can report back.
A page's popup window (`window.open` with window features, such as "Sign
in with Google") therefore does not become a peek: it opens as a small
window of its own, as in other browsers, so it can talk back to the page.
Nor does a page's picture-in-picture window (`documentPictureInPicture`,
the floating call window of Teams or Meet): it is Chromium's own window
over all others, which the page fills itself.

Code: `crates/app/src/app/peek.rs` (`open_peek`, `keep_peek`),
`tabs.rs` (`present_window` shows the peek of the tab in front),
`crates/app/src/state/tabs.rs` (`peek`, `drop_stale_peeks`, called from
`push_state` in `app.rs`) and
`events.rs` (the `OpenUrlRequested` handler), `crates/engine/src/client.rs` (site lock,
popups), `content.rs` (`show_peek`, `peek_rect`), `keys.rs`
(`peek_shortcut`), `mac/chrome.rs` (backdrop and buttons; on Linux
`peek_backdrop.rs`, on Windows `win/peek.rs`), `crates/ui/web/src/App.tsx`
(the sidebar's peek row).
