# Shortcuts

Magnetite's commands have keys, and the user can give most of them other
keys, or none.

## Settings → Shortcuts

The page lists every shortcut whose keys can be changed, in groups, each
with the keys it has now, and then the spaces ("Keys for a space" below).

| Control | What it does |
|---|---|
| "Change" | waits for the next key press and gives the shortcut those keys; Esc, or leaving the page, cancels |
| "Remove" | the shortcut gets no keys; its command stays in the menu bar and the command bar |
| "Reset" | at the end of the row: the shortcut gets its default keys back, and goes first to whom it does by default |
| "Reset all" | every shortcut gets its default keys back, and goes first to whom it does by default |

- While the page waits for keys, no shortcut runs, the menu bar's items
  have no keys and the system has none of the quick search's, so the keys
  pressed reach the page. This ends with the key
  press, with Esc, and by itself after 20 seconds.
- Keys another shortcut has: the page names that shortcut and asks. "Use
  here" gives the keys to the new one; the other has none from then on.
  "Reset" works the same way: a shortcut that took the default keys since
  loses them.
- A shortcut needs Cmd, Ctrl or Option, or is a function key: anything else
  would be typing.
- Keys with a fixed meaning are refused, and the page says what has them:
  the system's and the editing keys (copy, paste, undo, quit, hide), and
  the keys of the commands below that cannot be changed.
- New keys count at once, in every window, and show in the menu bar, in
  tooltips, in the "+" menu (when it has room) and in the footer's menu.

## Keys for a space

The card "Spaces" lists every space but the private one. "Change" gives a
space keys that go to it from anywhere, "Remove" takes them away; a space
has none until it is given some.

- The same rules as for a shortcut apply: Cmd, Ctrl or Option or a function
  key, no keys with a fixed meaning, and keys something else has are asked
  about ("Use here": the other shortcut or space has none from then on).
- The keys are taken before the page sees them, like the other shortcuts
  for spaces.
- A shortcut that is given a space's keys, or reset to them, takes them:
  the space has none from then on. "Reset all" also takes the keys of every
  space.
- The keys are saved with the space, so they sync with the sidebar and go
  when the space is deleted. Keys that arrive from another device and are
  fixed here, or that a shortcut or an earlier space has here, do nothing
  on this device.

## Keys from every app

"Quick search (New Mini Window)", in the group "Magnetite", has keys that
the system hands to Magnetite while any app is in front, Magnetite
included (`mini-window.md`, "Quick search"): `Ctrl+Option+Cmd+Space` on
macOS and `Ctrl+Alt+Space` on Windows until the user changes them.

- Its keys are changed, removed and reset like any shortcut's; without
  keys there is no quick search. File → New Mini Window shows the same
  keys.
- Its keys are each device's own and do not sync ("Sync and other
  systems"): keys taken from every app suit one computer, not
  necessarily another.
- The defaults take nothing from macOS, which has Space with `Cmd`
  (Spotlight), `Option+Cmd` (Finder search), `Ctrl` and `Ctrl+Option`
  (input sources). On Windows they are no `Ctrl+Alt` with a letter: that
  is `AltGr` typing a letter on many keyboard layouts (`ń` on a Polish
  one).
- In place of who gets the keys first the row says "In every app": the
  keys never reach a page.
- On macOS the keys are looked up on the keyboard layout in use when they
  are registered (at start and when they change), so `Z` is where the
  keyboard has it. A digit is the key where it lies (on a French keyboard
  it types a symbol), and a key the layout has only on the number pad, or
  nowhere, is where a US keyboard has it (`=` on a German one).
- Linux hands no keys of other apps over: Settings does not list the
  shortcut there, and its keys are free for other shortcuts and spaces.

## Keys that cannot be changed

Reload, back, forward and zoom (the engine's own), `Cmd+1` to `Cmd+9` (a tab
by its place) and `Ctrl+1` to `Ctrl+9` (a space by its place), `F12`, and
the keys inside a peek (`peek.md`).

## Who gets a key first

A web app can have a use of its own for a shortcut's keys. Each shortcut
in Settings → Shortcuts has a choice for that:

| Choice | A key pressed in a page |
|---|---|
| "Magnetite first" | runs the shortcut; the page never sees the key |
| "Page first" | goes to the page, which may use it; the shortcut runs if the page leaves the key alone |

- Until the user chooses, the shortcuts for tabs, windows and spaces are
  "Magnetite first", and the others ("Show or hide the sidebar", "Open or
  close the web panel", "Pin or unpin the tab", the groups "The page",
  "Magnetite" and "Developer") are "Page first" (`site-controls.md`).
- The choice belongs to the shortcut, not to its keys: it stays when the
  shortcut gets other keys. A choice that differs from the default is
  shown in the accent colour.
- A choice counts at once, in every window. "Reset" takes the choice of its
  shortcut back along with its keys, "Reset all" every choice.
- The keys that cannot be changed and the keys of a space have no choice:
  Magnetite gets them first. The quick search's keys have none either
  ("Keys from every app").

### A site that gets them all

A web app with many shortcuts of its own, such as an editor, can have the
keys of every shortcut first: the site panel's switch "Site's shortcuts
first" (`site-controls.md`).

- On such a site every shortcut counts as "Page first", whatever its own
  choice says: the site may use the keys, and the shortcut runs if the site
  leaves them alone. A site that uses the keys of "Close tab" keeps them
  too; the command stays in the menu bar and the command bar.
- The keys without a choice stay Magnetite's there as well.
- A page the system's own engine shows (`site-controls.md`) has no such
  switch: there Magnetite gets its keys first as on any site.
- Only the site panel and Settings can change which sites these are.
- A site is the registrable domain, as for the site panel's other
  switches: `www.example.org` and `app.example.org` are `example.org`. It
  is the site of the page a tab shows, also for keys pressed in a frame of
  another site inside it.
- Settings → Shortcuts lists these sites, each with "Remove", and has a
  field that adds one by its name; of a whole address typed there, the
  site is kept. "Reset all" empties the list.

With the sidebar (docked or floating) or the top bar in focus, a shortcut
runs as in a page.

The round of "Next tab" by last use (`sidebar.md`, "Keyboard") lasts while
the modifiers of its keys are held, whichever keys it has. With keys that
have no Cmd, Ctrl or Option (a function key), each press switches at once.

## Sync and other systems

- Changed shortcuts, who gets their keys first and the sites that get
  them all first are part of the synced settings (`sync.md`), so they are
  set up once. Only what differs from the
  defaults is saved and sent. The quick search's keys are not sent: a
  version without that shortcut would drop them from the synced settings
  and write them back so.
- A space's keys sync with it even where this device's quick search has
  the same keys: on this device they do nothing then.
- Keys are saved with the system's main modifier, not the literal key: Cmd
  on macOS is Ctrl elsewhere. The Control key of a Mac is Ctrl elsewhere
  too; of two shortcuts that end up on the same keys that way, the one
  listed first gets them.
- Keys that are fixed on the system they arrive on are not taken there;
  that shortcut keeps its default keys on that device.
- The defaults differ a little by system (History is `Cmd+Y` on macOS and
  `Ctrl+H` elsewhere). A shortcut that was reset has each system's own
  default again; one that was given no keys has none on every system.
- A device with a version from before changeable shortcuts writes the
  settings without them: the others then go back to the default keys.

## Data

| What | Where |
|---|---|
| The shortcuts with other keys or none: `{"new_tab": "primary+J", "print": null}` | `settings.shortcuts` in `state.json`, and the synced settings (but `quick_search`) |
| The shortcuts whose keys go first to someone else than by default: `{"find": "magnetite", "close_tab": "page"}` | `settings.shortcut_priority` in `state.json`, and the synced settings |
| The sites that get every shortcut's keys first: `["example.org"]` | `settings.shortcut_sites` in `state.json`, and the synced settings |
| A space's keys: `"shortcut": "ctrl+alt+M"` | the space in the sidebar (`state.json`, and the synced sidebar) |

## Not built yet

- Other keys for the commands under "Keys that cannot be changed".
- Several keys for one shortcut.
- A choice per shortcut on one site (a site gets all of them first, or
  none).

Code: `crates/engine/src/keymap.rs` (defaults, checks), `keys.rs` (matching
key presses, `apply_system_keys`), `menubar.rs` (`apply_keys`),
`mac/hotkey.rs`, `win/hotkey.rs`,
`crates/app/src/app/shortcuts.rs`,
`crates/ui/web/src/settings/{ShortcutsSection.tsx,shortcutKeys.ts}`.
