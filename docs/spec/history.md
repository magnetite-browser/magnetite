# History

Magnetite keeps its own record of the pages visited on this device, to
find them again in the command bar and the history view. Each profile
(`spaces.md`, "Profiles") has its own history: the command bar shows the
visits of the profile of the current space, never another profile's, and so
does the view unless another profile is chosen there. The record is small on purpose: address, title, time and
profile of each visit, kept for a period the user chooses, never synced,
and nothing from private profiles.

## What is recorded

A visit is a page shown in the main frame of a tab, a peek or a mini
window (`mini-window.md`): a link
followed, an address typed, a page restored when its tab loads again.

- Only `http://` and `https://` pages. Magnetite's own pages, Chromium's
  (`chrome://`), local files, `about:` and other schemes are not recorded.
- A visit belongs to the profile its page runs in: a tab's is its space's
  profile, or the one it kept from the page it was opened from; a
  favorite's is the profile of its list (`sidebar.md`, "Favorites"); a
  peek's or a mini window's is the profile it was opened in.
- Nothing from a private profile (`spaces.md`), whether in a tab, a peek or
  a mini window, and nothing from an isolated tab, also one whose data is
  kept (`spaces.md`, "Isolated tabs").
- The same page again within an hour in the same profile (a reload, the
  same address with another `#place`, a trailing slash) updates the visit
  already there: its time and address are the new ones and it moves to the
  top. Later, or in another profile, it is a visit of its own.
- The title is the page's own, filled in when the page names itself. A
  page that never does shows its host.
- At most 25,000 visits, of all profiles together; the oldest go first,
  also within the period chosen.

## The view

The history view replaces the sidebar, like the archive. It opens from:

- the footer button: rest on it and choose "History", or make history what
  a click opens (Settings → General → Sidebar);
- History → Show History in the menu bar, or `Cmd+Y`;
- the command "Open history";
- "Show history" on a profile's page in Settings → Profiles, which shows
  that profile's history, also one that only favorites use.

It shows the history of the current space's profile: the newest 500
visits by day, each with its time, and a search field that matches title
and address. Switching to a space of another profile shows that profile's.
With more than one lasting profile, the profile's name stands beside the
title, as beside the space's name in the sidebar, and is a button: its menu
lists the lasting profiles, and choosing one shows that profile's history.
A profile chosen there or in Settings stays until the view closes, whatever
space comes to the front; one deleted meanwhile gives way to the space's. A click opens the page as
a new Today tab in the current space (`Cmd`+click: in the background), in
the profile shown when one was chosen, so a favorite's page keeps its
logins. The
× on a row removes that visit. "Clear" at the top asks "Clear for this
profile?"; a second click removes all visits of the profile shown, and
leaves the other profiles' alone. Another profile coming in front, by a
space switch, drops a "Clear" that waits for its second click, and the
search with it. In a space of a private profile, and in the private space,
the view is empty and says that such pages leave no history; it names no
profile there, so it offers none to choose. "Show history" in Settings
opens a lasting profile's history from there too.

The command bar finds the visits of the current space's profile too, below
tabs and bookmarks, and completes the start of a visited site's host
(`command-bar.md`, "Completing a site").

## How long visits stay

| Setting | Options | Default |
|---|---|---|
| Settings → Data and privacy → "Keep history for" | 7, 30 or 90 days, 1 year, a number of days from 1 to 3650, or "Don't keep history" | 90 days |

A typed number is saved on Enter or when the field is left. The minute tick
deletes older visits; a shorter period, or "Don't keep
history", takes effect at once and deletes what is older for good. With
"Don't keep history" nothing is recorded. The period counts for every
profile. Settings → Data and privacy shows the number of visits of all
profiles and has "Clear history", which removes all of them after a second
click. The period is this device's and does not sync.

Deleting a lasting profile (Settings → Profiles, `spaces.md`) deletes its
visits with it, at once. Visits recorded before histories were per profile
belong to the default profile ("Main") wherever their pages ran, so they
stay when another profile is deleted; "Clear" in Main's history view, or
Settings' "Clear history", removes them.

## Data

`<data-dir>/history.json`, a list of visits, oldest first: an id, the
address, the title, the time and the profile's id. A visit of the default
profile has no profile id, and a visit saved without one, by a version
before histories were per profile, belongs to the default profile. No
space, tab or count of visits. The file is readable by its owner only and written whole: once a minute
when something changed, at once when visits are removed or cleared, and
when Magnetite quits. With no visits there is no file. A file that cannot
be read is started over. It is never synced and not part of `state.json`.

## Not built yet

- Removing all visits of one site.
- Import of another browser's history.

Code: `crates/app/src/state/history.rs`, `crates/app/src/state/search.rs`,
`crates/app/src/state/profiles.rs` (`delete_profile`),
`crates/app/src/app/events.rs` (`UrlChanged`, `TitleChanged`),
`crates/app/src/app/tabs.rs` (`housekeeping`),
`crates/ui/web/src/HistoryView.tsx`, `crates/ui/web/src/LibraryButton.tsx`.
