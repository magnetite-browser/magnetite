# Site controls

The address row at the top of the sidebar shows which page is in front. From
it the user copies the page's link, opens the site panel (connection,
permissions, zoom, sound, site data), opens Chrome DevTools and starts the
capture tool for screenshots. Everything acts on the page in front: the
active tab, or the split pane that has the keyboard.

## Address row

| Control | Shows | Click |
|---|---|---|
| Site chip | a sliders icon, or the page's state | opens the site panel |
| Address | the host without `www.` | opens the command bar, URL selected |
| Copy button | a link icon; a tick after a copy | copies the link |

With no tab open the row only says "Search or enter address". While a peek is
open, the peek's own row takes its place.

The chip shows the first state that applies: camera or microphone in use, or
the tab being shared (red dot), certificate problem or unencrypted connection (warning shield), zoom
other than the default page zoom (dot), tab muted (crossed speaker). The first two also
outline the row. The chip's tooltip lists every state.

- "Copy link" (click, `Cmd+Shift+C`) copies the URL without tracking
  parameters. A right-click also offers "Copy original link" (the exact URL)
  and "Copy as Markdown" (`[title](url)`, cleaned URL); the command bar has
  all three. Pressed in a page, also a peek, the key copies that page's link.
- A link's own menu on a page has "Copy Link Text" below "Copy Link
  Address": it copies the link's text as the page shows it. An image's link
  has no such item.
- Tracking parameters are a fixed list in `crates/core/src/links.rs`
  (`fbclid`, `gclid`, `msclkid`, Matomo's `pk_campaign` and the like, …
  and every name starting with `utm_` or `mtm_`). It ships with the app and is never fetched. Order,
  encoding, repeated parameters and the fragment stay as they were.
  Settings → Links → "Remove trackers from copied links" (on by default)
  switches the removal off.
- The notification panel (`sidebar.md`, "Notifications") confirms for 3
  seconds, longer while the pointer rests on it: "Link copied", "Copied · 2
  trackers removed" with a "Copy original" button, or "Could not copy",
  however the copy was made. A click on the copy button also shows a tick
  on the button for 3 seconds after a successful copy.

## Site panel

The panel opens under the address row: click the chip, press `Cmd+Shift+O`
or choose Tabs → Site Controls… in the menu bar (a hidden sidebar is shown
first). Esc, a click outside it, or
the sidebar losing focus (a click into the page, another app) closes it;
focus returns to the chip.

- **Header:** favicon, host and the connection: "Encrypted connection", "Not
  encrypted" (plain http), "Certificate problem" (expired, wrong host,
  untrusted), "Local file", "Magnetite page", "Loading…" until the first
  load has finished, or "Unavailable" for other pages without a network
  origin. A page in a profile other than the default adds "Profile: name".
- **Tools:** Capture, Share (the macOS share menu for the page's URL; macOS
  only), User scripts and styles (opens Settings at this site, see below) and Developer
  tools. Magnetite's own pages offer Share only, and nothing below.
- **Zoom:** − and + move through Chromium's zoom steps, 25 % to 500 %; a
  click on the value gives the site the zoom every site starts with again.
  That is 100 %, or what Settings → Appearance → "Page zoom" says: one of
  the same steps, for every profile, not synced. A change there counts
  from the next start of Magnetite, since Chromium reads it when it
  starts. The sidebar and Magnetite's own pages stay at 100 %: they have
  a text size of their own. The address row names a site's zoom only
  while it differs from that. "Reset zoom" in the command bar and the shortcut do the same as
  the click.
- **Block ads:** shown while the ad blocker is on (`ad-blocking.md`). Off
  lets the whole site load everything and loads the page again.
- **Allow third-party cookies:** shown while they are blocked, not in a
  profile that keeps nothing (`tracking-protection.md`, "Sites allowed
  them"). On lets the whole site's pages use them and loads the page
  again.
- **Mute tab:** mutes this tab's audio until unmuted or the tab is unloaded.
- **Site's shortcuts first:** the whole site gets the keys of Magnetite's
  shortcuts before Magnetite does (`shortcuts.md`, "A site that gets them
  all"). Counts at once, without loading the page again.
- **Developer mode:** the developer bar, a caution border on its tab and the console error
  count for this site (`developer.md`). Always on for pages this computer
  serves.

**Permissions.** Rows exist for camera, microphone, location, notifications,
pop-ups and redirects, and clipboard. A row shows when the setting for the
page's origin differs from the profile's default, or when the permission was
requested since the tab came to this site; a request from an embedded frame
gets its own row, marked "via host". With no rows the panel says "This site
has not asked for any permissions." Each row offers Allow, Ask and Block
(pop-ups: Allow and Block). "Ask" returns to Chromium's default. A choice
applies at once, and Chromium saves it as a site setting in the page's
profile. The request itself is a card in the notification panel.

**Clear cookies and site storage.** A site is the registrable domain from
the Public Suffix List, private suffixes included: `shop.example.org` belongs
to `example.org`, `alice.github.io` is a site of its own, and IP addresses
and `localhost` count as they are.

1. A confirmation names the domain, the profile (if not the default) and the
   hosts whose storage is cleared, and warns: "You will be signed out. Storage
   of parts of the site you did not open this session may remain."
2. Clear deletes the cookies of the domain and its subdomains in the page's
   profile, then every storage type (`Storage.clearDataForOrigin`) of the
   page's origin and of each origin of the domain that a frame loaded in this
   profile since Magnetite started. Other profiles are never touched.
   Only the confirmed domain is cleared: if the page went to another site
   while the confirmation was open, nothing is removed and the panel says so.
3. If the cookies were removed, the open tabs of the domain in that profile
   reload. The panel reports both parts ("Cookies: 12 removed · Storage: 3
   of 3 origins"); after a failure it offers "Retry".

## Custom CSS and JavaScript

Settings → User scripts and styles holds CSS and JavaScript of the user's own per
site: to hide a part of a page, change fonts and colours, or run a small
script.

| Per site | |
|---|---|
| Site | a host, in lower case and without `www.`; typed as a whole address, its host is kept. It stands for its subdomains; a page gets the code of the longest site its host is on |
| Switch | off keeps the code without using it |
| CSS | put on the page when its document begins and again once it has loaded, as a style sheet made in script, so a page's content security policy does not stop it. `@import` has no effect there |
| JavaScript | run once each time a page of the site has loaded, as a script of the page |

- Saved when a field is left. A site without a host, or listed twice, is
  marked and not saved; one without any code is not kept.
- Saved CSS reaches the open pages of the site at once, and leaves them
  when it is removed or switched off. JavaScript counts from the next load.
- The code is for the page a tab, peek or mini window shows (its main
  frame), not for frames inside it, and never for Magnetite's own pages.
- It runs as part of the page: with the page's rights, able to read and
  change everything on it, and visible to the page. Settings says so.
- At most 200 sites, each part at most 256 KiB. The code stays on the
  device.

## Developer tools

Each page has its own Chrome DevTools. `Cmd+Option+I`, View → Developer
Tools, the site panel and the command bar ("Toggle developer tools") open or
close them. "Inspect" in a page's context menu opens them at that element.
"View Page Source" and "View Frame Source" there open the source as a new
tab whose address starts with `view-source:`, so it stays the source when
the tab loads again.

| Settings → Developer tools → "Developer tools open" | Layout |
|---|---|
| Right of the page (default) | 42 % of the page's width at first; DevTools at least 240 px wide, the page 320 px |
| Below the page | 40 % of the page's height at first; DevTools at least 120 px high, the page 160 px |
| In a separate window | a normal window, 960 × 680 at first |

Docked DevTools take their room from the page they inspect and hide and show
with it. Dragging the gap between page and DevTools resizes both (a line in
the gap shows on hover); a double-click gives DevTools their first size
again. The size counts for every page's docked DevTools, per side, and is
kept on this device after a restart. The DevTools main menu (⋮) has "Dock side" with the same three
choices and "Close DevTools"; a choice there changes the setting. Docked
DevTools also have the close button (×) at the end of their toolbar, as in
Chrome.

**Device mode.** The button after the element picker in the DevTools
toolbar, or `Cmd+Shift+M` in DevTools, shows the page as a phone, tablet or
computer. A bar above the page, in the page area, has the choices:

- **Dimensions:** Responsive (a size of one's own, 390 × 844 at first),
  phones (iPhone SE, iPhone 16, iPhone 16 Pro Max, Pixel 9, Galaxy S24),
  tablets (iPad Mini, iPad Pro 13) and computers (Laptop, Desktop).
- **Width × height**, in CSS pixels: editable in Responsive, locked for a
  device, which has its own. The button beside them turns the device to
  landscape and back.
- **Zoom:** Fit (as large as the area allows, at most 100 %), 50 % to 150 %.
- **Network:** no throttling, Fast 4G, Slow 4G, 3G or offline (Chrome's
  presets: latency, download and upload speed).
- **Save-Data:** the browser's own, on or off.
- **×** ends device mode.

The page gets the device's size and pixel density, touch input (phones
and tablets) and the device's browser identity (an iPhone's or iPad's
Safari, an Android Chrome; computers keep Magnetite's). It sits below the
bar, centred, scaled to the zoom. In Responsive, handles on its right,
bottom and corner resize it (the right one on both sides, so it stays
centred); the bar shows the new size While a handle is dragged, the scale stays as it was
when the drag began, so with "Fit" the size follows the pointer evenly even
when the page reaches the edge of its area. Device mode ends with the button, the
× or the DevTools closing, also when they move between docked and their own
window; the next one starts with the device used last. Chromium's own
device toolbar shows only for DevTools docked in a Chrome tab window, which
Magnetite's are not.

`Cmd+W` in DevTools that have a window of their own, or in a window an
extension opened itself, closes that window and no tab.

## JSON

A JSON document (an address that answers with `application/json`,
`text/json` or a `…+json` type, or a local `.json` file) shows in a viewer
instead of as plain text, in tabs, peeks and mini windows. A bar at the top
switches between two views:

- **JSON:** the data as a tree. Objects and arrays fold with the arrow
  before them, a click on their row, or `Tab` to the arrow and `Space`;
  `{3}` and `[3]` say how many entries they hold. Keys, strings, numbers and
  `true`, `false` and `null` each have their own colour, and a string that
  is a web address is a link. Numbers show as written, so an id too large
  for JavaScript keeps its digits. A document of 3,000 entries or more
  opens folded. "Expand all" and "Collapse all" open or fold everything.
  Each level shows 500 entries at a time, the top one too; "Show more"
  after them adds the next 500.

  The filter beside them shows only the entries whose key or value contains
  the text, in any case (a string by its text, without quotes or escapes),
  with the matching part marked, and the objects and arrays around them;
  "Nothing matches" when none do. An object or array whose key matches
  shows everything in it. An object of up to 50 entries in which a key, or
  a value that is no object or array, matches shows all its entries, so a
  matching record can be read whole: an object or array in it that holds no
  match is folded, and once opened shows everything as the tree without a
  filter does; one that holds a match is filtered, unless its own key
  matches. A bigger object, such as a map keyed by id or name, shows only
  the entries that match or hold a match, so they stay in view.

  "jq" opens a field for a [jq](https://jqlang.org) filter, such as
  `.[] | select(.id == 1)`. Enter runs it on the whole document, and the
  tree shows the result in place of the document: one result as itself,
  several as a list, none as "No results". Numbers the filter leaves alone
  keep their digits. The filter above then looks in the result. A mistake in
  the filter is named under the field, in English, and the tree stays as it
  was. An empty field, or "jq" again, brings the document back. The filters
  are those of [jaq](https://github.com/01mf02/jaq), which differs from jq
  in some details; `env`, `$ENV` and files are not there. A filter that takes
  longer than 10 seconds, calls itself too deeply or gives more than 64 MB is
  stopped, and a line says so; so is one on a document nested more than
  10,000 levels deep. The time is checked between steps: a single long one,
  such as sorting a huge list, runs to its end first.
- **Raw:** the document's text. "Pretty print" indents it, numbers still as
  written.

"Copy" copies the indented JSON, the result with a jq filter, or in Raw what
Raw shows. The tree, "Pretty
print" and "Copy" have the data as JavaScript reads it: keys that are whole
numbers come first in an object, and of a key given twice only the last value
is left; Raw without "Pretty print" is the text itself. In the DevTools
console `$json.data` is the data and `$json.text` its text; the console says
so when the viewer opens.

JSON that does not parse, a page's source (`view-source:`), and Magnetite's,
Chromium's and extensions' own pages stay as Chromium shows them. The viewer
is part of the page, as custom JavaScript is (above): it runs once the page
has loaded, and reads and sends nothing.

## Capture

`Cmd+Shift+2`, File → Take Screenshot…, the site panel and the command bar
("Capture page…") start the tool; in a peek or a split pane the key captures
that page. Magnetite takes a screenshot of the visible area and a layout
snapshot, then covers the page with a window that shows the frozen picture.
It reads the page over the DevTools protocol inside the browser process: no
port is opened, and DevTools need not be open.

| In the overlay | Captures |
|---|---|
| Click an element, or Return while it is highlighted | that element |
| Drag | the region |
| V, F | the visible area, the full page |
| P | adds or removes 16 px of padding around a picked element |
| Esc, or a click outside the overlay | nothing; the tool closes |

- Elements come from the page's main document, not from embedded frames. If
  the page scrolled while it was frozen, the overlay says "Element picking
  unavailable"; the other modes still work.
- Element, region and visible captures are cut from the frozen picture, in
  device pixels; an element reaching beyond the visible area is cut off.
- A full-page capture reads the live page in tiles 4096 CSS px high and
  joins them on a worker thread. Above 100 megapixels the page is cut and
  the result says "Page cut at N px (size limit)". The pixels are counted
  on the captured tiles themselves, so a page cannot talk its way to a
  larger picture.

The result appears at the bottom of the sidebar and stays until it is
dismissed or the next capture replaces it: size, thumbnail, and Copy, Save…,
Share… and Retake. Copy puts a PNG on the clipboard, Save… opens the
system's save dialog (suggested name `Magnetite capture YYYY-MM-DD at HH.MM.SS.png`)
and Share… the macOS share menu (macOS only). While the result has focus, Return copies
and Esc dismisses. The command bar has "Copy last capture". Nothing is copied
or written without one of these actions.

## Find in page

`Cmd+F` (Edit → Find…, the command "Find in page…") opens the find bar at
the top right of the page in front: a field, the number of matches ("3/17":
the match in front, and all of them), four options, buttons for the
previous and next match, and a close button. It searches as the text
changes and brings the match in front into view. Enter and `Cmd+G` go to
the next match, Shift+Enter and `Cmd+Shift+G` to the previous one, round
from the last to the first. `Esc` or the close button closes the bar and
gives the page the keyboard back, with the match in front selected.
`Cmd+F` while the bar is open selects its text.

Each option is a button that stays pressed:

| Option | Off | On |
|---|---|---|
| Match case | "a" also finds "A" | only the same case |
| Match whole word | a match may be part of a word | a match begins and ends at the edges of words (an end that is no letter, digit or `_` may touch anything) |
| Match diacritics | "e" also finds "é", "ë" and "ê", and "l" finds "ł" | a letter with an accent only finds itself |
| Use regular expression | the text is found as it is written | the text is a JavaScript regular expression; `^` and `$` hold at the start and end of each block; one that is none shows "Invalid pattern" |

Which search runs depends on the options:

- With none of them on, or with only Match case and Match diacritics on
  together, Chromium's own search runs. It also finds text in frames from
  other sites, in text fields and in PDFs.
- Any other choice is searched by Magnetite in the page's text, in a
  script world of its own that the page's scripts cannot reach. The text is
  read as it is shown: hidden text is left out, white space counts as one
  space, characters that show nothing (soft hyphens, zero-width spaces) are
  left out, and each block (a paragraph, a cell, a list item, a button)
  stands apart, so no match runs from one into the next. Open shadow roots
  are searched too; frames, text fields and PDFs are not. Matches are
  marked in Chromium's colours. Past 10,000 matches no more are marked, and
  the count shows "10000+". The marks are part of the document: the page's
  scripts can read which text is marked, and so mostly what was searched
  for. The search itself, a regular expression say, they never see.

The bar stays while its page is on screen. It closes when the page is
hidden (another tab, a peek over it), loads another document or closes.
One bar is open at a time: opening it over another page closes the first.
A bar that opens shows what was searched last, with its options, and
searches for it again. A page in a mini window has Chromium's own find bar, without the
options; a page in the system's engine has none.

## Shortcuts

The last column is what holds until the user chooses otherwise in
Settings → Shortcuts (`shortcuts.md`, "Who gets a key first") or gives a
site every shortcut's keys first in its site panel.

| Shortcut (macOS default) | Action | If the page uses the key too |
|---|---|---|
| `Cmd+L` | Command bar with the current address | Magnetite gets it |
| `Cmd+Shift+C` | Copy link | the page keeps it |
| `Cmd+Shift+O` | Site panel | the page keeps it |
| `Cmd+Shift+2` | Capture | the page keeps it |
| `Cmd+Option+I` | Open or close DevTools | Chromium's own command |
| `Cmd+Option+J`, `Cmd+Option+C`, `Cmd+Option+E`, `Cmd+Option+R` | Console, element picker, Network, reset (`developer.md`) | the page keeps it |
| `Cmd+P` | Print the page (Chromium's print preview); also File → Print… and the command "Print page" | the page keeps it |
| `Cmd+F` | Find in the page: the find bar at the page's top right ("Find in page" above); also Edit → Find… and the command "Find in page…". `Esc` closes it | the page keeps it |
| `Cmd+G`, `Cmd+Shift+G` | Next or previous match in the find bar; with the bar closed they open it, searching for what was searched last. Also Enter and Shift+Enter in the find bar | the page keeps it |
| `Cmd++`, `Cmd+-`, `Cmd+0` | Zoom in, out, 100 % | Chromium's own command |

## The order of cameras and microphones

Settings → Permissions starts with two lists, Cameras and Microphones. A
site that asks for a camera or a microphone without naming one gets the
first device of its list that is connected. A site that names one (a call
that remembers its choice) gets that one.

- A list shows the devices placed in it, connected or not, then the
  connected ones never placed, in the order the system lists them. One
  that is not connected says so and has "Remove".
- A row moves by dragging it, or with the up and down arrow keys on its
  handle. A move keeps every device shown in the order shown.
- The microphones have the system default as an entry of its own, named
  as Chromium names it ("Default - …"): whichever microphone the system
  has chosen. A microphone below it is only used when the system chooses
  it (through that entry) or a site asks for it.
- The order counts at once, in every profile. It is this computer's and
  is not synced.
- Devices go by the name Chromium gives them (a USB device's name ends in
  its vendor and product id), so a device keeps its place when it is
  plugged in again; two devices of the same name share one place.

The order is Chromium's own (`media.video_input.user_preference_ranking`,
`media.audio_input.user_preference_ranking`), which Magnetite sets in every
profile. The main UI page reads the connected devices and tells the app
whenever they change: a Settings tab gets no device names.

## Every site's permissions

Settings → Permissions lists every site that has a choice of its own for
the camera, the microphone, the location, notifications, pop-ups and
redirects, or the clipboard: the choices made in a site panel or in a
question a page asked.

- One card per site, a row per permission, with "Allow" and "Block" and
  the one that holds marked. "Reset" takes the choice back: the site asks
  again (pop-ups: blocked, as for every site), and the row is gone.
- A change counts at once, wherever the site is open, and the site panel
  shows it.
- Each profile has its own choices. With more than one, a list on
  top chooses which (`settings.md`), starting with that of the space in front; a private
  profile is not offered, it keeps nothing.
- A site that was never asked and never set is not listed: the section
  says so while there is none.
- The list is read again when the page comes back to the front. If it
  cannot be read, or a change is refused, the section says so and offers
  to try again; a profile deleted meanwhile is an error, not the main
  profile in its place.
- Only the Settings page may read or change the list.
- A choice made for every site below a name (a pattern with a wildcard) is
  not one site's and is not listed.

The choices are Chromium's site settings of the profile; the list reads
them from its preferences (`profile.content_settings.exceptions.…`).

## Deleting the data of all websites

Settings → Data and privacy → "Cookies, site data and cache" has "Delete…".
It opens Chromium's own dialog "Delete browsing data" over the page, as the
lists of saved passwords open (`passwords-and-autofill.md`).

- The dialog deletes what websites stored on this computer: cookies and
  other site data, and the cache, of the last 15 minutes up to all time.
  Deleting cookies signs the user out of websites.
- It works on one profile. With more than one, a list next to
  "Delete…" chooses which, starting with that of the space in front; a
  private profile is not offered: its data is in memory only and goes
  when Magnetite quits.
- A profile deleted meanwhile is an error the row names, not another
  profile in its place.
- The "Browsing history" and "Download history" the dialog names are
  Chromium's own records, not Magnetite's history (`history.md`) or its
  list of downloads, which have "Clear" of their own.
- One site's data is deleted in its site panel (above).

Chromium deletes: Magnetite has no way of its own to name every site that
has stored something.

## What is stored

| Data | Where | Until |
|---|---|---|
| Permission choices | Chromium's site settings, per profile | changed |
| Order of cameras and microphones (`settings.device_order`) | `state.json`, and Chromium's preferences of every profile | changed |
| Cameras and microphones connected | memory | Magnetite quits |
| Requested permissions | memory | the tab leaves the site or closes |
| Origins seen | memory | Magnetite quits |
| Last capture (PNG) | memory | replaced, dismissed, or Magnetite quits |
| What the find bar searched last, and its options | memory | Magnetite quits; a private page's search when its bar closes |
| What Magnetite copied last, on Linux (there the program that copied hands it to the one that pastes) | memory | the next copy in any program, or Magnetite quits (a clipboard manager of the desktop may keep it after that) |
| Tracker removal, DevTools dock and size | `state.json` | changed |
| Sites that get the shortcuts' keys first (`settings.shortcut_sites`) | `state.json`, and the synced settings | changed |
| Sites allowed third-party cookies (`settings.cross_site_cookie_sites`) | `state.json`, and Chromium's preferences of every profile | changed |
| Sites whose cookie bar the user closed | memory | Magnetite quits |
| Own CSS and JavaScript per site (`settings.site_code`) | `state.json` | changed |

## Not built yet

- Editing the address in place (the address opens the command bar instead).
- Custom CSS and JavaScript: syncing them, code for one path of a site
  only, JavaScript before the page's own scripts run, and an editor with
  highlighting.
- Load times and request status in the developer bar (`developer.md`).
- Device mode without DevTools, and devices of one's own in the list.
- On Linux: a divider beside DevTools docked to a web panel or a peek,
  and device mode's resize handles there.
- Environment labels for hosts (such as "PROD"), set up in Settings.
- Site panel: certificate details and a link to all site settings.
- Site panel: a hint when macOS itself blocks camera, microphone or location.
- An order for speakers and headphones: Chromium has none for sound output.
- Capture: a whole element that is larger than the visible area.
- Capture: a way to cancel a full-page capture while it runs.
- Find in page: the options in a mini window, and Magnetite's own search
  in frames, text fields and PDFs.
- JSON viewer: the response's headers, and moving through the tree with the
  arrow keys.

Code: `crates/ui/web/src` (`AddressRow.tsx`, `SitePanel.tsx`,
`Capture*.tsx`), `crates/core/src/links.rs`, `crates/app/src` (`app/site.rs`,
`app/screenshots.rs`, `capture.rs`), `crates/engine/src` (`site.rs`, `sitedata.rs`, `capture.rs`,
`clipboard.rs` (Linux), `devdock.rs`, `device.rs`, `devtools_menu.js`, `devtools.rs`, `keys.rs`,
`sitecode.rs`), `crates/ui/web/src/settings/SiteCodeSection.tsx`,
`crates/ui/web/src/DeviceBar.tsx`. Find in page: `crates/engine/src/find.rs`,
`crates/engine/src/find_page.js`, `crates/ui/web/src/FindBar.tsx`. The order of cameras and microphones:
`crates/engine/src/device_order.rs`, `crates/ui/web/src/mediaDevices.ts`,
`crates/ui/web/src/settings/DeviceOrder.tsx`. JSON viewer:
`crates/engine/src/json_viewer.rs`, `crates/engine/src/json_viewer.js`,
`crates/engine/src/jq.rs`.
