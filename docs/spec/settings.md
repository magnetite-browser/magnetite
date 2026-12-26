# Settings

Settings are a page of Magnetite's own, `magnetite://ui/settings`, opened as
a tab. A list of sections on the left, the settings of the chosen section on
the right. What each setting does is in the spec of its feature.

In a narrow page (a small window, a page of a split view, a large text
size: less than 720 points of the page's own), the list of sections is a
bar on top instead: the search field and a menu of the sections. A setting
whose control has no room beside its name shows it below. Narrower than 320
points, the page scrolls sideways.

A setting says in one short line what it does, and what follows from it
where something does. What is wanted once and not at every visit (how it
works underneath, the exceptions) is behind "More about this" at the end of
that line, or where the line places it, as is more about a section under its
heading: a click shows it in a bubble over the page, so nothing below moves,
and a click beside it, on the link again or Esc closes it. The search finds
a setting by that text too. A switch with such a link is turned by its name
and by itself, not by its line.

A line may link to another setting by its name ("Follows Tabs and archive"
on a space's page): a click opens that setting's section, without a search,
brings the setting into the middle of the page with its control focused,
and marks its row for a moment. The address names that setting:
`magnetite://ui/settings#archive_after`; a setting link outside Settings
opens it in a new tab. A line may also link to a page on the web, such as
Magnetite's website, which opens in a new tab, and show what is typed as is
(`%s`, `https://`) in code type.

A choice from a list is a list of Magnetite's own, not the system's: a
button says what is chosen, and a click opens the list under it, or above
it where the page has no room below. The page does not move for it. The
arrow keys open it too, and go through the list; a letter goes to the next
choice that starts with it, Home and End to the first and the last. Enter
or a click chooses, and Esc, Tab or a click elsewhere closes it. Unless a setting needs a fixed width, the button
is as wide as its longest choice.

A right-click shows no page menu (Back, Reload, Inspect and the like), as on
Magnetite's other pages: only in a text field does it show the text menu
(Undo, Cut, Copy, Paste, Select All), and on selected text Copy.

## Sections

The list starts with the overall settings, which stand under no name,
and has four named groups after them:

| Group | Sections |
|---|---|
| (none) | General, Appearance, Shortcuts |
| Browsing | Tabs and archive, Links, Search, Content blocking, Protected video, Permissions, Passwords and autofill, User scripts and styles |
| Organization | Spaces, Profiles, Favorites, Bookmarks, Smart folders |
| Services | Sync, Extensions |
| Advanced | Developer tools, Data and privacy, Network, About |

A section's name has no "&": "Tabs and archive".

- **General** has what belongs to no feature of its own: windows (single
  window mode, the private space's own window, web panels, playing videos,
  and on macOS whether `Cmd+Q` asks for a second press,
  `closing-and-quitting.md`),
  what a click on the sidebar's library button opens (`archive.md`),
  where downloads are saved (`downloads.md`), Magnetite's language, spell
  check and the languages websites are asked for, and the welcome page.
  - **Single window mode** is off unless turned on: New Window (`Cmd+N`)
    opens another window on the same sidebar. Every window shows the same
    spaces and tabs, a tab is on screen in one window at most (choosing it
    in another window moves it there; if both windows showed one tab alone
    in the same space, they swap tabs where a page can move to another
    window as it is). The other window does not take the keyboard, and
    macOS does not switch to its desktop if it is on another one: a tab
    with an open peek, docked DevTools or a responsive phone, or one that
    began as a mini window, is not swapped to a window there. The windows
    open again at the next start (`closing-and-quitting.md`). On,
    everything stays in one
    window: the keys for New Window open a new tab, and the macOS menu bar
    has no New Window item. Windows open at that moment stay
    until they are closed, and only one window opens at the next start.
    An installation from before the mode keeps one window, unless several
    windows were turned on there. This device's own, never synced.
- **Appearance** starts with the **Color mode**: System (the default)
  follows the computer's light or dark setting and its changes; Light and
  Dark keep Magnetite in one of them. It goes for Magnetite's pages and
  windows and, in every profile, for Chromium's own pages and the websites
  that offer both (`prefers-color-scheme`). On macOS the system's menus
  and dialogs follow too. In light mode the window is a warm off-white
  under the space colour, in dark mode a graphite (`spaces.md`). Kept on
  this device, like all of Appearance (`settings.appearance.color_mode`).
  Code: `crates/engine/src/color_mode.rs`, the tokens at the top of
  `crates/ui/web/src/index.css`.
- **Links** has what happens to a link from another app (the default
  browser, where such a link opens, the sites whose links open in a space
  of their own or as an isolated tab), to a link a page opens in a new tab (wait, load in the
  background, or switch to it) and to the trackers in a link that is
  opened or copied (`tracking-protection.md`).
- **Tabs and archive** has when tabs are archived and suspended, whether
  Clear keeps the tab you are on, whether a Today tab's button unloads it
  before it archives it, how long the archive keeps them, what
  New Tab opens (only while an extension replaces the new tab page,
  `extensions.md`), which end of Today new tabs go to and the order of
  Ctrl+Tab.
- **Spaces** lists the spaces and has a page for each space (below).
- **Profiles**, **Favorites** and **Bookmarks** are below too.
- **Permissions** has the order of cameras and of microphones, and lists
  every site with a choice of its own for the camera, microphone,
  location, notifications, pop-ups or the clipboard (`site-controls.md`).
- **Data and privacy** has the history (how long it is kept, the number of
  visits of all profiles, clearing all of them),
  deleting the cookies, site data and cache of all websites
  (`site-controls.md`),
  the import from another browser (`import.md`; a bookmarks file is
  imported and exported in Bookmarks), whether third-party cookies are
  blocked and whether calls hide the computer's network addresses
  (`tracking-protection.md`), the servers
  Magnetite talks to, each with what for, what websites are told
  (`global-privacy-control.md`), and where the data lives: the path of
  the data folder, as text to select, with "Copy" beside it and "Open",
  which shows the folder in the system's file manager.
- **Network** has where website addresses are looked up and clearing the
  DNS cache (`dns.md`).

The address names the section: `magnetite://ui/settings#links`.

## Spaces, Profiles, Favorites and Bookmarks

Four sections of the group Organization:

- **Spaces**: every space in the order of the sidebar, each with its icon,
  its name, its profile, "only on this device" and its keys where it has
  them. The name is a field: the space is renamed in the list. The arrow at
  the end of the row, or a click on the row beside the name, opens the
  space's page. A space is moved by dragging it (its
  handle on the left, or the row): it follows the pointer, with the
  hand closed, and the other spaces make room where it lands; Esc gives
  up. With the
  handle focused, the up and down arrow keys move it. "A new space" adds
  one by name, after the others, without leaving Settings, in the profile
  chosen beside the name (the choices of "Choosing a profile" in
  `spaces.md`); the choice stays for the next space. The bin before the
  arrow deletes the space as its page does ("Deleting from a list", below);
  the last space has it greyed out.
- **Profiles**: every lasting profile as a row like a space's: a handle to
  sort it, its colour as a dot, its name to change in place (the default
  profile keeps its name), how many spaces and favorites use it, and an arrow. The row or the arrow
  opens the profile's own page, with "All profiles" leading back: its
  name, its colour (the space colours, or any other; the default profile
  may have none: `sidebar.md`, "Favorites"), the spaces and the favorites
  that use it, each a button to its own page, and its deletion (`spaces.md`), which is
  greyed out and says why while something uses it. The list has it too,
  as the bin before the arrow ("Deleting from a list", below), greyed
  out in the same way; the default profile has none. If the app does not
  delete the profile after all (a window still runs in it), a line under
  the list says so, with the profile's name. "A new profile" adds
  an empty one by name, to give to a space or a favorite afterwards. The
  section says that a profile may be for favorites only, and what that
  means for logins and for the history.
- **Favorites**: every favorite, to name, to sort inside the list of its
  profile (drag its handle, or the arrow keys on it), to show in every
  space or in the spaces ticked (below), to give a profile, and to remove with the bin in its row (its page
  is in the archive afterwards, unless it ran in a private profile: then
  nothing of it is kept, and its profile goes once nothing else uses it). The columns are headed "Name",
  "Address" and, with more than one profile to tell apart, "Profile" ("A narrow list", below). "A new favorite" adds one by its address (`sidebar.md`), last
  of all, with the name typed before the address (none: its site's), in
  the profile chosen beside the address (the choices of "Choosing a
  profile" in `spaces.md`; a new profile is named after the site); the
  choice stays for the next favorite.
  A favorite's own page also says whether it stays on this device
  (`sync.md`).
  The favorites of all profiles are one list, in the order of the
  sidebar, and a favorite is sorted among them all. With more than one
  profile to tell apart, each row names its profile in a column of its
  own, as a tag in the profile's colour (a private one: the private
  space's mask and "Private"; a long name ends in "…"), and a screen
  reader hears the profile with each control of the row. The handle of the only favorite is greyed out
  and says why.
  Where a favorite shows is a button with its spaces as tags, each with
  the space's icon in the space's colour: "Every space", or as many tags
  as have room and then how many more ("+3"; all their names when the
  pointer rests on it). A click opens a list of the spaces to tick, as
  many as wanted, which stays open meanwhile; "Every space" on top
  unticks them all, and so does unticking the last one.
- **Deleting from a list** (Spaces, Profiles, Favorites): a bin, as
  small as the arrow beside it, says what deleting does when the pointer
  rests on it. A click makes it ask for the second click: it grows to the
  left into "Delete" with the bin, in red, over what the row says there,
  so nothing else in the row moves and the bin stays under the pointer.
  The second click of a double click does not count. It is a bin again
  after four seconds, on Esc, or once focus leaves it (a click elsewhere).
  One that cannot be deleted (the last space, a profile in use) is greyed
  out but stays in the Tab order: the pointer on it shows why, and a click
  or a key press on it writes why under the list, with the item's name. A
  screen reader hears "Delete" and the item's name, and once asked,
  "Click again to delete" for a space or "Confirm deletion" for a profile
  or a favorite.
- **A narrow list** (Spaces, Profiles, Favorites): the lists go by the
  width of their own card, not the window's. Narrower than 600 points, a
  favorite's address gives way to its profile, in the rows and in the
  heads. Narrower than 480, a row is its handle, its icon, its name, the
  bin and the arrow, the name as wide as there is room; the rest of the
  row is on the page the arrow opens, and the column heads go. Asked for
  the second click, "Delete" then grows over the end of the name. The
  fields of "A new space", "A new profile" and "A new favorite" then take
  a line each.
- **A list of spaces to choose from** (Bookmarks, a favorite's "Shows
  in", the export, the sites of Links) names each space's profile beside
  it once the spaces use more than one, as "Move to space" in the sidebar
  does; a list with one choice shows it on its button too.
- **Bookmarks**: one card for the bookmarks of one space, chosen from a
  list that starts with the space in front
  (`magnetite://ui/settings#bookmarks=<id>` starts with that space): how
  many, "Add pinned tabs to bookmarks" (copy or move), "Import a bookmarks
  file" into that space and "Delete bookmarks"; the texts name the space,
  in its color. A second card exports the bookmarks of any spaces to a
  file (`bookmarks.md`).

The page of a space (`magnetite://ui/settings#spaces=<id>`) is headed by
the space's own icon and name, with a line that says the page is about
this space alone. "All spaces", above the name, and the browser's Back
lead to the list. The page has all that is the space's own: its name and
icon (a glyph, or a picture of your own), its look (`spaces.md`), its
profile, when its Today tabs are archived (`archive.md`), how many bookmarks it has (with a button to Bookmarks, opened
at this space), whether it stays on this device (`sync.md`), where its
keys and its links from other apps are set, and "Delete space…".

What changes the spaces elsewhere (the sidebar, another window) shows on
an open Settings page at once.

Where a section is about one profile (Permissions, Passwords and autofill,
Extensions, deleting browsing data) and there is more than one lasting
profile, a list chooses which, starting with the profile of the space in
front. Each choice names the profile and, beside it, the spaces that use
it: "Main", "Personal, Reading". A profile named after its only
space does not name it again.

A profile is chosen from a list of the same kind (a favorite's, a
space's on its page, a new space's): the lasting profiles, each with the
spaces that use it, then "A new profile" and, for a favorite, "Private".
A space is never private (`spaces.md`). The space whose
bookmarks show is chosen so too, as a tag, and so is every other space
in Settings: the one a site's links open in (Links), the one a bookmarks
file goes into and the ones to export. The arrow keys go through such a
list, Esc closes it.

## How a section looks

Settings that belong together stand in one card, a group, under its name
where it has one, with a line about the group where that helps. Each
setting is a row of the card: its name and a description, and its control.
A short control (a switch, a choice from a list, one or two buttons) sits
to the right of the name; a wide one (a list to edit, a text to type)
below it. A choice of two or three short answers is a row of buttons, one
of more or longer answers a list to open.

The groups of Shortcuts fold: a click on a group's name shows or hides its
commands, and the name says how many there are. The first group is open
when the section opens, the others closed. A search shows the commands of
a folded group all the same.

## Search

The field "Search settings" above the list of sections finds a setting
without knowing its section.

- While the field holds text, the page shows every section that holds a
  match instead of one section, each under its name. The settings that
  match look as always; the other settings of these sections are greyed
  out, and so are the sections without a match in the list on the left. No
  section is marked there.
- A setting matches when every typed word is in its name or its
  description; the words are marked where they stand in a setting that
  was found. Upper and lower case make no difference. The name of a
  group ("Windows") matches all its settings.
- A section whose name matches comes first, with nothing greyed out.
- The shortcuts match one by one, by the name of the command; the name of
  a group ("Tabs") matches the whole group.
- All settings shown work where they are, greyed out or not: a switch can
  be flipped in the results, and a list opened there shows in full.
- A click on a section's name in the results, or on a section in the list,
  opens that section alone and keeps the search: its settings that match
  look as always, the others are greyed out, and the list on the left
  still greys out the sections without a match. A section without any
  match shows all its settings greyed out. "Everything for …" above the
  section goes back to the results, and so does typing.
- Esc in the field empties it and shows the section shown last.
- Nothing found: "No setting matches …".

What is searched is what the sections show, so the names of your spaces,
sites and extensions are found where a section lists them. Nothing typed
leaves the page.

## Where the code is

`crates/ui/web/src/SettingsPage.tsx` (sections, the field),
`crates/ui/web/src/settings/SearchResults.tsx` (matching),
`crates/ui/web/src/settings/fields.tsx` (groups, rows and their controls),
`crates/ui/web/src/settings/SpacesSection.tsx` (the spaces, their pages,
profiles and favorites),
`crates/ui/web/src/settings/BookmarksSection.tsx` (bookmarks),
`crates/ui/web/src/settings/sorting.ts` (sorting rows by dragging),
`crates/ui/web/src/settings/PickList.tsx` (every list to choose from).

## Not built yet

- A shortcut that puts the cursor into the field.
