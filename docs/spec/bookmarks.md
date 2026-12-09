# Bookmarks

A bookmark is an address with a name that is kept without being a tab. Each
space has its own bookmarks, in folders. The bookmarks view shows those of
all spaces at once.

## The view

The footer button at the bottom left of the sidebar opens it: rest on the
button and choose "Bookmarks", or make bookmarks what a click opens (Settings
→ General → Sidebar). The command "Open bookmarks", Bookmarks → Show
Bookmarks in the menu bar and `Cmd+B` do the same; a hidden sidebar is
shown for it. The view takes the sidebar's place; the arrow at its top goes
back.

- **One section per space**, in the order of the spaces, whatever space is
  in front. The space's name stands over it, in small capitals of a
  monospace type, with the number of its bookmarks. A click on the name
  folds the section. With more than one profile the name is followed by
  the space's profile, as a tag in the profile's colour, as beside the
  space's name in the sidebar: two spaces in two profiles may share a
  name.
- Below it the space's **folders and bookmarks**, nested as deep as they
  go. A click on a folder opens or closes it; a closed one shows how many
  bookmarks it holds. Folders start closed.
- What is folded and what is open is remembered on this device.
- **Search** at the top finds bookmarks by name or address in all spaces.
  The matches are listed under their space, each with the folders it is
  in.

## Opening

A click on a bookmark opens it as a new Today tab **in the space it belongs
to**, with that space's logins, and that space comes to the front.
`Cmd`+click, or "Open in the background" in its menu, opens it as a
background tab of that space. The bookmark stays.

The command bar finds bookmarks too (`command-bar.md`).

## Saving and filing

- **Add to bookmarks** in a tab's menu, the "+" in the view (the page in
  front), the command "Bookmark this page" and Bookmarks → Bookmark This
  Page in the menu bar or `Cmd+Shift+B` (the active tab) save a tab's page
  to the bookmarks of the tab's space, at the top. A favorite belongs to no
  space: the space in front takes it. The sidebar says where it went. The
  key does nothing while a peek or a mini window is in front, or while the
  keyboard is in a web panel. The private space keeps no bookmarks: in it,
  the command and the key only say so.
- **Add to bookmarks** in a pinned folder's menu saves the folder as a
  bookmark folder of its space, at the top, with the folders and tabs it
  holds, each tab at its pinned page. The folder stays pinned. Left out
  is what "Move to bookmarks" leaves out (below), and an address that is
  a bookmark already. A smart folder does not have the row.
- An address is saved once per space. Magnetite's own pages and local files
  are not saved.
- **Move to bookmarks** in the menu of a pinned tab or a pinned folder
  makes it a bookmark of its space, at the top, and takes it out of
  Pinned: for one item what "Add pinned tabs to bookmarks → Move…" in
  Settings is for all of them (below).
  - A tab becomes a bookmark of its pinned page and is closed: it is in
    the archive (`archive.md`), should the bookmark not be enough. Where
    that address is a bookmark already, none is added and the tab leaves
    all the same.
  - A folder becomes a bookmark folder with the folders and tabs it
    holds, and goes with them.
  - What cannot be a bookmark stays pinned: a tab at one of Magnetite's
    own pages or a local file, and a smart folder inside the folder, which
    fills itself. The folder then stays with those, and the sidebar says
    so. A smart folder and its items do not have the row.
  - The sidebar says where it went.
- **Folders**: "New folder" in a space name's menu, "New folder inside" in a
  folder's menu. The new folder asks for its name at once.
- **Rename** and **Remove** are in the menu of a bookmark or a folder.
  Removing a folder removes what it holds, after a second click.
- **Dragging** moves a bookmark or a folder: onto a folder to put it in,
  onto a bookmark to place it before or after, onto a space's name to move
  it to that space. A folder does not go into itself.

## What a bookmark is not

- Not a tab: it has no page, takes no memory and is never archived.
- Not a pinned tab or a favorite: those keep a page and return to it.

## Import and sync

- Bookmarks of other browsers come in as bookmarks of the imported space,
  in their folders ("Bookmarks bar", "Other bookmarks" and so on,
  `import.md`).
- A bookmarks file adds its bookmarks to the space Settings → Bookmarks
  shows (`import.md`).
- **Settings → Bookmarks → Export bookmarks** writes the bookmarks of
  all spaces, or of the spaces ticked (one or several), to a file where
  downloads go
  (`magnetite-bookmarks.html`, `.json` or `.csv`):
  - **HTML**: the bookmarks file browsers read and write, a folder per
    space when more than one is exported. Magnetite reads it back.
  - **JSON**: a list of spaces, each with its bookmarks and folders
    (`title` and `url`, or `folder` and `children`).
  - **CSV**: a row per bookmark (`space`, `folder`, `title`, `url`), the
    folders of a nested bookmark joined with " / " (a `/` or `\` inside a
    folder's name has a `\` before it). Every field is quoted, and one a
    spreadsheet would run as a formula (it starts with `=`, `+`, `-` or
    `@`) gets a `'` in front, as does one that starts with `'` itself:
    the import takes that `'` off again, so every name comes back as it
    was. A row names its folders, not which folder of that name: two
    folders with one name side by side come back as one. HTML and JSON
    keep them apart.
  With more than one profile a space is named with its profile in the
  file, in every format: "Work (Main)". Two spaces may share a name, and
  the file would not tell them apart. Read back, it is the folder's name.
  The private space is never exported. Nothing is sent anywhere.
- Settings → Bookmarks shows the bookmarks of one space, the space in
  front until another is chosen from its list (`settings.md`). For that
  space's bookmarks it has:
  - **Delete bookmarks → Delete…** (click again to confirm): all of them,
    folders included.
  - **Add pinned tabs to bookmarks → Copy**: every pinned tab becomes a
    bookmark of its pinned page, in the folders it is pinned in; an
    address that is a bookmark already is left out, and so is a smart
    folder. The tabs stay pinned.
  - **Move…** (click again to confirm) does the same and then closes the
    pinned tabs: they are bookmarks, and in the archive (`archive.md`).
- Bookmarks are part of their space, so they sync with it and stay on the
  device with a space that is only on this device (`sync.md`). What arrives
  is checked like tabs: addresses Magnetite does not open from stored data
  are dropped.

## Data

`state.json`, in each space: `bookmarks`, a tree of folders and bookmarks. A
bookmark keeps its address, its name and when it was saved.

## Not built yet

- Editing a bookmark's address.
- Sorting.

Code: `crates/app/src/state/bookmarks.rs`, `crates/app/src/app/tabs.rs`
(`open_bookmark`), `crates/app/src/app/commands.rs` (`MoveToBookmarks`), `crates/ui/web/src/BookmarksView.tsx`,
`crates/ui/web/src/LibraryButton.tsx`.
