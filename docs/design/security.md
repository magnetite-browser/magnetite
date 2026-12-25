# Security rules

Magnetite embeds Chromium and keeps its protections (sandbox on by default,
site isolation, Chromium's permission decisions). These are the rules for
Magnetite's own code on top of it. Keep them when changing the code they
name.

## Our UI is a privileged origin

- `magnetite://ui/` is the only origin that may call the app
  (`magnetiteQuery`), and only as a top-level page (`router.rs`, renderer
  side in `cef_app.rs`). The app is told the address a page was loaded
  from, not the one it shows: a page can change its path without loading
  anything, and commands kept to one page (Settings, the notification
  panel) go by that address.
- The scheme is display-isolated (`scheme.rs`): web pages cannot frame, link
  to or load `magnetite://` URLs, so they can neither click-jack Settings nor
  probe cached favicons or extension icons. Every response carries a CSP
  (own scripts only, `frame-ancestors 'none'`) and `nosniff`.
- The sidebar, the floating sidebar and overlays navigate only to our UI
  (`client.rs` `on_before_browse`), and state and calls are executed only in
  frames that show our UI (`Engine::eval_in_ui`). A dropped link cannot turn
  the sidebar into a page that receives the user's tabs.
- UI pages get no bookkeeping they do not need (`for_ui` in `app.rs`: sync
  versions, Chromium pins seen).
- The quick search (its keys, from any app) is the command bar page in a
  window of its own, with the same rules as every overlay: our UI only,
  the same commands as the command bar. What it opens goes through `open_mini` as
  typed input (`url_policy::Source::User`), checked like any, and so does
  what is typed into a mini window's address field (`mini_navigate`). The
  field is a native text field of the window, not a page. A mini
  window's page is a web page like a tab's (`Kind::Content`), never one of
  our privileged pages unless the user opened `magnetite://ui/` there.
- The system-wide key is a Carbon hot key (`mac/hotkey.rs`) on macOS and a
  registered hot key (`win/hotkey.rs`) on Windows: the system reports that
  one combination, not other typing, and Magnetite asks for no
  accessibility or input-monitoring permission.

## Addresses by where they come from

`crates/app/src/url_policy.rs` decides what opens in a tab:

| Source | Opens |
|---|---|
| Typed, or Magnetite's UI | web, `about:blank`, `blob:`, `magnetite://ui/`, `chrome://`, `chrome-extension://`, `file://`, `view-source:` |
| Web pages (new-tab links, links that leave a pinned tab's site) | web, `about:blank`, `blob:` |
| Windows Chromium opens itself (extensions) | web, `about:blank`, `chrome://`, `chrome-extension://` |
| Other apps (default browser) | web, `about:blank`, `file://` |
| Files dropped on a page (one tab each), a local page's links to local files | web, `about:blank`, `file://` |
| Sync, imports, smart-folder results | web, `about:blank` |

A page can hand over a `file://` address only if its process may load it,
and a web page's process may load a local file only once the user dropped
it there: Chromium turns any other into `about:blank#blocked` before
Magnetite sees it (`on_open_urlfrom_tab`).

A page's popup window (`window.open` with window features) is not routed
through this policy: Chromium opens it as its own window in the page's
profile, with the opener connection sign-in flows need, under Chromium's
own rules for popups (as in Chrome: no top-level `data:`, popups need a
click). The same holds for a page's picture-in-picture window
(`documentPictureInPicture`), which has no address of its own: its page
belongs to its opener. `javascript:` and `data:` never open in a tab. Only typed input is turned into a
search; search and site search addresses are `https://` with `%s` only
(`Settings::sanitised`). Tabs from sync and the import that fail the policy
are dropped (`state::drop_unsafe_tabs`).

An address for another app (`mailto:`, `zoommtg:`, a desktop app's own
scheme at the end of a sign-in: any scheme neither Chromium nor Magnetite
loads) never opens in a tab and is never given to the system unasked.
Chromium asks "Open <app>?", naming the site, as in Chrome
(`crates/engine/src/applink.rs`). A page that wants such an address in a
new tab or popup gets no tab: its own document goes there, which it could
have done itself. A new tab whose first address redirects to one has its
empty document ask, so the question names no site; a tab that shows a page
which did not ask keeps the failed load.

Magnetite asks the system to become the default browser only on the user's
click (Settings → Links, or the welcome page's switch once "Start
browsing" is pressed), and macOS confirms with the user
(`Engine::make_default_browser`); on Windows the user chooses in Windows'
own Settings, which that click opens.

On Windows another program hands over a link by starting Magnetite with it.
The command registered for that is `magnetite.exe --single-argument %1`:
what follows the marker is the link, whatever it looks like, for Chromium's
command line and for ours (`split_link`). A link can therefore not pass
options such as `--data-dir` or Chromium's switches. It then goes through
the policy above as a link from another app, whether Magnetite was running
(`on_already_running_app_relaunch`) or starts with it.

A new tab or peek opened by a page, or by an extension, runs in the opener's
profile (`OpenUrlRequested.context`), so a page in a private or separate
profile never gets the space's cookies. The one exception goes the other
way: a link the user clicks to a site that the user's own rules open as an
isolated tab gets a new profile of its own, with nothing of the page but
the address (no opener, no referrer); isolated and private pages keep
their links (`AppState::page_link_isolated`). Links from `DevTools` get the
inspected page's profile. Windows Chromium opens itself are matched to their
profile by identity (`Engine::context_id_of`, private ones included); one
from a context Magnetite did not make is not opened.

## Private profiles leave nothing behind

- Their Today tabs are not saved to `state.json`, not synced and not
  archived when closed (`AppState::lasting_sidebar`, `archive_tab`), nor
  saved with the sidebar last agreed with the sync chain, which can come
  from a device where the profile is not private (`lasting_copy`). Nor
  are their favorites, nor a private profile that only favorites run in
  (its name carries the site's). Their pinned tabs are saved with their
  home address only, never where they went.
- Whether a profile is private is this device's: a synced sidebar cannot
  change it for a profile this device has. Where the profile is lasting on
  another device, what this device writes keeps that device's Today and
  pinned tabs in it as the chain has them, never as browsed here
  (`carry_private_tabs`); favorites in it are private favorites here and
  are not written. Private favorites on the chain, sent by an earlier
  version, are not taken, and the device writes so the chain loses them. A page
  that stays open through a pull keeps its address, title and profile; if
  the other device moved its tab to another profile, or made it private or
  not, the page closes (`adopt_sidebar`).
- They leave no history: their pages are not recorded (`history.rs`,
  `record_visit`), in a tab or a peek.
- Their favicons are not cached on disk. The page fetches its icon in its
  own context and the sidebar gets it as a `data:` URL, in memory
  (`cache_favicon`); such an icon is never saved, and neither is the icon
  address of a tab that is not saved (`saved_form`).
- The private space (`state/private.rs`) goes further: the space and its
  profiles are never saved or synced, and each tab the user opens there has
  an in-memory profile of its own; a page opened from such a tab runs in
  that tab's profile. A profile is taken off the list once nothing runs in
  it (`release_private_profiles`), and the engine lets go of its context
  (`Engine::forget_contexts`) and closes the popup windows still open in
  it, so Chromium drops it with its cookies and storage. Nothing moves into
  the space or out of it (`move_tab`, `keep_space`, `open_tab_from`), and
  its profiles cannot be given to another space or tab.
- In-memory contexts are off-the-record children of the default profile,
  so Chromium runs the default profile's extensions in them if, and only
  if, "Allow in Incognito" is on for the extension. Such an extension sees
  every private tab it runs in.
- An isolated tab (`spaces.md`, "Isolated tabs") runs in a private profile
  of its own until its data is kept, with all of the above. Keeping it
  copies its cookies into a new profile on disk; forgetting it again
  copies them back into memory, and the folder on disk is deleted at the
  next start. Isolated profiles are never offered for a space or a
  favorite (`AppState::prune_isolated_profiles` drops them once no tab or
  archived tab uses them).
- The sidebar (default context) never loads a remote favicon of a page in
  another profile: it would send the default profile's cookies to that site.

## Files and logs

- The data folder is the owner's only (0700); `state.json`, `history.json`,
  `sync.key` and `smart-accounts.json` are 0600 from the moment they exist
  and are written whole (`files.rs`).
- The history (`history.json`) holds address, title and time of visits to
  `http(s)` pages only, and the id of the profile each ran in (none for the
  default profile), is never synced, is capped (25,000 visits) and
  pruned to the period set in Settings ("Don't keep history" records
  nothing and deletes the file). Removing or clearing visits, or deleting
  a profile with its visits, writes the file at once.
- `MAGNETITE_LOG` prints command and event names only (`EngineEvent::name`):
  never tokens, sync words, invites, addresses, titles or file names.
- `MAGNETITE_DEVTOOLS_PORT` works in development builds only, and release
  builds drop Chromium's remote debugging switches from their command line
  (`--remote-debugging-port`, `--remote-debugging-pipe`,
  `--remote-debugging-io-pipes`; `cef_app.rs`) before adding their own
  private pipe. A data folder that ever ran with `--mock-keychain` keeps
  that mode (Chromium resets its protected settings when the key changes)
  and Settings says so.

## Developer features

- Console errors are counted only for local pages, and only counted (their
  texts are not kept): served by this computer or a host the user named (`dev::is_local`, on the parsed host, so `localhost.example.org` is
  not local).
- Developer mode for a site that this computer does not serve (the switch
  in its site controls) gives it the bar, the caution border and the error count,
  nothing more: no reset of its data by key.
- Waiting for a server connects only to loopback addresses, whatever the
  page's host resolves to.
- "Reset page" clears site data only for a page this computer serves; on
  any other page, a named "also local" host included, the key only reloads.
- No program outside Magnetite can reach a page: there is no remote
  debugging port and no socket for other programs. A bridge that let coding
  agents read local pages was built and taken out again (ADR-0014).
- The picture of an element copied as context is a 0600 file in the data
  folder, removed at quit.
- A recording is made only when the user starts one, of one page, and
  written only to the user's Downloads folder under a name Magnetite makes.
  The page's pictures and the video's pieces travel between the app and
  Magnetite's own UI pages (`magnetite://ui`), which web pages cannot reach.
- The time zone a page is shown in is checked to be a zone's name before it
  goes to the browser.

## Pages and extensions are untrusted input

- Media reports from pages are capped (4 KiB, 200-character texts) and built
  so page prototypes cannot add fields. A page owns the picture-in-picture
  controls only if we asked it into picture-in-picture or it is on screen
  (`pip::may_own`); a floating window another page's video still holds
  changes hands only when we asked the new page.
- Extension files are read only below the extension's real folder (symbolic
  links included) and only up to 1 MiB (`extensions.rs`).
- Extension popups open through a private `DevTools` pipe (ADR-0007).
- Site boundaries (domain lock, clearing site data) use the Public Suffix
  List, so tenants of shared hosts such as `github.io` stay apart.
- Every profile id has its own data folder (`profile_dir_name`).
- The JSON viewer (`json_viewer.js`) puts a document's keys and values into
  the page as text, never as markup, and links only `http` and `https`
  addresses. It runs in the page's own world with the page's rights, and only
  on web pages and local files (`json_viewer::may_view`). The one thing of
  Magnetite's it has is a function that runs a jq filter (`jq.rs`), in the
  page's own sandboxed process: text in, text out, without files or the
  environment, one run per page, stopped at the first step after 10 seconds. The page has no name for it; a
  page that got hold of it could do nothing it cannot do in JavaScript.

## Pages in the system's engine

Pages of some sites are shown by the system's own web engine instead of
Chromium (WebKit on macOS, WebView2 on Windows;
`docs/spec/protected-video.md`, ADR-0015). What
holds for them:

- Only the sites of a list the user sees and can change get such a page,
  and only at `http://` and `https://` addresses. Its main frame is not
  sent to any other scheme: an app's own scheme, `mailto:`, a `data:` or
  a `blob:` address opens nothing. The one exception is the note that
  Magnetite itself loads where a page failed to load.
- A link out of such a page reaches the app as a link out of a Chromium
  page does (`OpenUrlRequested`, source "page"), with the page's profile,
  and goes through the same checks.
- A profile's data in that engine is apart from every other profile's, and
  a private profile's is in memory only (`mac/webkit.rs` and
  `win/webview2.rs`, `store`). On macOS it lies outside the data folder,
  where the system's engine keeps it, and the file that names the stores
  is written for the user alone (0600). On Windows it lies in the data
  folder, as the file does.
- The icon of such a page is fetched by a request of its own, in a session
  without a place for cookies, so it cannot tie two profiles together. It
  goes over `https://` only, also after a redirect, to an address without
  a name or password, and ends when more than 1 MiB arrives.
- A profile's store is opened on disk only under an identifier that is
  written to the data folder, and the identifier stays there until the
  engine has removed the store: no store is left that Magnetite cannot
  find again to delete. If that file cannot be read, no store is opened
  on disk and deleting the engine's data reports the failure.
- The engine's check of addresses against a list of fraudulent sites is
  off, as Chromium's Safe Browsing is: it would ask a service. WebView2's
  developer tools are off.
- What Magnetite adds to Chromium pages is absent there: ad blocking,
  Global Privacy Control, the permission prompts. Settings and the site
  panel say so for the first two, and the site panel has no permission
  rows for such a page. The engine asks for camera and microphone with a
  prompt of its own, each time.
- The engine is the system's and is updated with it, not with Magnetite.
- The page's view lives in a window of AppKit's attached to the page's own
  window (macOS), or in a child window of the page's own (Windows). It is
  made by Magnetite, shows only that view and is closed with the page.
- WebView2's loader is linked into Magnetite, not loaded from a file
  beside it.

## Network

- Smart folders: `https://` only, plain `http://` only to this computer
  (parsed host: `localhost`, `127.0.0.1`, `::1`); no credentials in addresses.
- Sync: `https://` only (plain `http://` to this computer), no redirects,
  10 s to connect and 60 s per request. A stored version never goes down: a
  write counts only if the server confirms exactly the version written, and
  an older copy from the server is refused ("not going back"), so a
  malicious server cannot roll a device back. Answers are capped at 32 MiB
  after decompression. Requests sign the server's host. Leaving removes the
  local key at once; a deletion the server has not confirmed is retried.
  Pulled data cannot delete this device's profiles, load pages by itself,
  run smart folders with this device's accounts before they are turned on
  here, or change the search engine or the site searches; it is sanitised
  before it is kept.
  A space kept on one device ("Only on this device") is never sent, nor
  is a profile that only such spaces use, with its favorites and the tabs
  that run in it (`sidebar_for_sync`), and pulled data cannot change or
  remove any of them there (`keep_unsynced`). Which spaces those are is
  the device's own record, not part of what syncs.
  Server text is never shown. Only the Settings page and the welcome page
  of the first start, which shows the same controls, may read the code or
  change the chain. Details in `docs/spec/sync.md` and ADR-0005.
- Ad blocking: the filter lists the user chose, and nothing while it is off.
  `https://` only, at most 5 redirects, 16 MB per file, a web page in place
  of a list is refused. Only the download is sent; what pages are opened
  and what is blocked stays on this computer (`docs/spec/ad-blocking.md`).
  A list can make pages run scriptlets, but only code that came with the
  package (`scriptlets/scriptlets.json`, uBlock Origin's at a pinned
  commit): a list names a scriptlet and its arguments, it cannot bring
  script of its own. The scriptlets that can do a page anything are open to
  uBlock Origin's lists alone, so whoever publishes those lists is trusted
  with the pages of users who chose them.
- Sync server: lives in the magnetite-sync repository, with its own
  security notes (README "Limits", `docs/design.md`,
  `docs/public-instance.md`).
- The engine itself. Chromium features that contact Google on their own
  and that Magnetite has no use for are switched off (`NO_CALLS_HOME` in
  `cef_app.rs`): the lookup of form fields at the autofill server, the
  "AI Mode" probe of the address field, the network time query, the
  standing connection to Chromium's own search engine and the download
  of the translation's ranking model. The check of passwords against
  known breaches is off unless turned on in Settings
  (`docs/spec/passwords-and-autofill.md`). Checked with the engine's
  network log (`--log-net-log`) of a fresh start and one sign-in.
- Two parts of Chromium that rely on Google's services are off for every
  profile (`prepare_context`), because Magnetite's builds carry no Google
  API key and Google serves neither without one:
  - Page translation (`translate.enabled`). It would send the text of a
    page to Google.
  - Safe Browsing (`safebrowsing.enabled`). Magnetite does not check
    sites or downloads against Google's lists of phishing and malware;
    Chromium's other protections (sandbox, site isolation, certificate
    checks) are not affected.
- What the engine still contacts on its own:
  - Google's component server (`update.googleapis.com`,
    `edgedl.me.gvt1.com`): the Widevine module for protected video,
    certificate revocation lists and Chromium's other lists.
  - Chromium's own settings page (`chrome://settings`) can fetch more
    when it shows all its sections: Google's list of translation
    languages and the icons of Chromium's built-in search engines. The
    lists Magnetite opens from its Settings did not.

## Downloads

Chromium saves files as usual. Magnetite tells about each download's start,
end or failure in the notification panel in a corner of the page area
(`notifications.rs`) and lists them behind the sidebar's Downloads button,
except the package of an extension being installed from the Chrome Web
Store, which is part of the install and is deleted once it is in;
Chromium's own bubble, which lives in the hidden toolbar, is turned off
(`prepare_context`).

- File names are cut in the middle, never at the end: the extension shows.
- Files that run code or hand off to other programs when opened (`RISKY` in
  `downloads.rs`: `.command`, `.pkg`, `.webloc`, scripts, installers, and
  the other types of that kind Chromium would hold back) are
  only ever shown in the file manager; Magnetite does not open them.
- Every download finishes, whatever its file type. Chromium would hold a
  disk image, an installer or a script back as an "Unconfirmed" file until
  it is kept in its bubble, unless the address was typed or the site was
  visited on an earlier day; with the bubble off nobody could keep it.
  Magnetite exempts those file types from the hold for every site
  (`keep_risky_types`, the list in `held_file_types.txt`, taken from
  Chromium's `download_file_types.asciipb`: read it again with a new
  Chromium version). The system's own check of a downloaded file when it
  is first opened (the quarantine mark on macOS) is not affected.
- Open on a card counts only for a deliberate click, as Allow does below.
- The list (`crates/app/src/downloads.rs`) keeps at most 100 entries in
  `state.json`: file name, place, size, status, start time and whether it
  was cancelled, no addresses.
  A download's address stays in memory, so a failed one can be tried again
  and its link copied until Magnetite quits; the UI does not get it.
  Private profiles' downloads are listed while Magnetite runs, never saved.
- The UI names a list entry, never a path: Magnetite opens or reveals only
  files Chromium reported as downloaded, through the system's own opener.
  Copying a file, its path or its link and moving it to the trash go the
  same way: the app does it, the page does not get the path.
- A finished download drags out as its file, and only from the pages that
  show the list (the sidebar, "All downloads"; the app checks the origin of
  `drag_download` and `offer_download`). On macOS the app starts the drag
  itself from the page's window, and only while the pointer's button is
  down. On Windows and Linux the page gets the file, not its path: the app
  offers the entry's file to the page that asks, and that page's next file
  chooser for the made-up type `.magnetite-drag` takes it within five
  seconds, without a dialog (`MagnetiteDialogHandler` in the engine).
  Chromium then lets that page read the file and drag it. A chooser for
  that type in a web page opens the dialog as any other; one in our pages
  with no file offered takes nothing.

## Permission prompts

Chromium decides when a site may ask and keeps the answers in the page's
profile; Magnetite only draws the question, as a card in the notification
panel instead of Chromium's bubble at the page's top left (`prompts.rs`).

- A prompt shows while its page is on screen (tab, split pane or peek) and
  waits while it is not, so a card never speaks for a page out of sight.
- The card names the whole site: host and port, international names in
  punycode (`site_name` in the app), wrapped, never cut short.
- Only the notification panel may answer a prompt (the app checks the
  origin of `answer_permission`). Allow, Block and close (ask later) map to
  Chromium's accept, deny and dismiss.
- Allow counts only for a deliberate click: the cards have stayed as they
  are for a second, the pointer has moved over the card since, and the
  press began after that (`useDeliberate`); the app refuses an Allow sooner
  after a change of the cards too (`PROMPT_SETTLE`). A page that asks just
  before a click it expects, or keeps the user clicking where the card
  appears, cannot have that click grant it a permission.
- Windows that are not pages (an extension's own) keep Chromium's bubble.

## Updates

- A release's `latest.json` counts only with a valid Ed25519 signature from
  the release key whose public half is built into Magnetite (`update.rs`); a
  build without that key does not update itself. Packages count only with
  the manifest's SHA-256 and size; release-note links must be `https://`.
- macOS replaces the app only when the new bundle has the same bundle id,
  is signed by the same Apple developer team as the running app (a build
  without a team does not update itself) and Gatekeeper accepts it
  (notarized); otherwise, and on Linux, the release page opens.
  A failed install leaves the running app untouched; one install runs at a
  time.
- Windows: a Magnetite put there by its installer downloads the release's
  installer, checks it against the manifest and runs it without questions;
  a copy unpacked from the zip opens the release page. The installer says
  when it stands ready, and only then Magnetite quits. An installation for
  all users makes Windows ask for an administrator each time (there is no
  service that installs unasked); refused, nothing changes and Magnetite
  stays open. The installer starts Magnetite again as the user, never
  with the administrator's rights. The checked installer waits in the
  user's temporary folder until it runs: a program already running as
  that user could swap it before the administrator is asked, as it could
  show any other request of its own.
- Versions compare by semantic versioning (`1.0.0-beta.10` is newer than
  `beta.9`); an older signed release is never installed over a newer one.
- Checks run at start and every five hours, `https://` only, and can be turned
  off (Settings → About). Development builds may read a signed feed from
  this computer (`MAGNETITE_UPDATE_FEED`, `MAGNETITE_UPDATE_KEY`); release
  builds ignore both.
- A Magnetite installed from the rpm or deb (the `system-package` file next
  to its binary) never installs updates itself: the system's package manager
  fetches them from Magnetite's package repository and checks them against
  the GPG key the package installed (ADR-0011). Magnetite only watches its
  own binary, which only root can replace; once the file changed, it runs
  it with `--version` and offers a restart if that version is newer. Only
  "Check now" makes it ask, and it asks the package repository's host, not
  the release host: the same signed manifest, published there with the
  packages. Then it only says that a newer version is out and how the system
  installs it; opening the software centre starts one of a fixed list of
  programs, found on `PATH`.

## Chromium's security fixes

Chromium's fixes reach Magnetite with its CEF build
([magnetite-cef](https://github.com/magnetite-browser/magnetite-cef)),
which `scripts/cef.sh` pins.

- Magnetite is built on one Chromium branch at a time: the branch of
  Chrome's Extended Stable channel (Windows and macOS), which CEF supports.
  Chrome's Stable channel moves to newer branches in between. A fix that
  Chromium does not merge back to Magnetite's branch arrives only with the
  next one.
- Chrome ships a fix as a newer version of the branch
  (`156.0.8078.122`); the [Chrome Releases
  blog](https://chromereleases.googleblog.com/) names it. magnetite-cef
  builds that Chromium version with CEF's newest commit for the branch, as
  another build of the same CEF release (`156.0.31-11`). CEF's patches and
  ours are applied on top; CEF's interface and the Rust bindings stay as
  they are. The browser pins the build in `scripts/cef.sh`, and a release
  follows.
- The build and the pin start on their own, and each waits for a
  maintainer. Every hour magnetite-cef's Chromium workflow looks for a
  newer tag of the branch with fixes (more than version increments and test
  suppressions) and starts the build; it runs once a maintainer has approved
  it. Chromium tags such a version days before Chrome serves it. Once the
  build is released, the build workflow starts this repository's Chromium
  workflow (`scripts/cef-pin.sh`), which checks the attestations of its
  archives and opens the pull request that pins it, for a maintainer to
  merge. A build that a maintainer starts for a change in magnetite-cef
  (same Chromium version, a later revision) is pinned the same way. The
  release itself is made by hand.
- The aim: a Magnetite release within three days of Chrome's. For a bug
  that Chrome reports as exploited in the wild, within one day: the build
  starts at once, and the release does not wait for other work. A copy
  that updates itself offers the release within five hours ("Updates"
  above).
- Every hour the Chromium workflow (`.github/workflows/chromium.yml`,
  `scripts/chromium-check.sh`) compares Chrome's desktop releases on the
  branch with the Chromium version of the latest release. While Chrome
  serves a newer one, an issue labelled `chromium-update` stays open: it
  gives the deadline, a fixed bug the Chrome Releases blog reports as
  exploited in the wild, and the steps still to do, with the command that
  builds the branch's newest tag in magnetite-cef. The tag can be ahead of
  what Chrome serves. The issue also opens when Chrome's Extended Stable
  channel serves a newer branch to some of its users (a rollout fraction
  above 0). Once main pins a newer branch, the steps are for that branch,
  the one the next release moves to. The issue closes once a release has
  caught up.
- If a patch, CEF's or ours, does not apply to the newer Chromium version,
  the build stops: CEF has to follow first, or our patch is made to fit.
- Moving to the next branch needs CEF's release for it, the bindings for
  that CEF version in our cef-rs fork (ADR-0001, "Our fork"), and our
  patches made to apply. Magnetite moves before Chrome stops fixing the
  current branch.
- Settings → About shows the Chromium and CEF versions of the running copy,
  read from the CEF it was built with (`engine_versions`). Each release's
  notes name its Chromium version and CEF build; magnetite-cef's release
  notes name the build's CEF commit and settings.
