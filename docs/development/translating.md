# Translating Magnetite

Every text Magnetite shows lives in `crates/ui/locales/`: one folder per
language, one JSON file per area of the app. English is the source; the
other languages translate it.

```text
crates/ui/locales/
  en/                 English
    common.json       words used everywhere: Cancel, Close, Save, …
    sidebar.json      the sidebar, its rows and menus
    settings.json     the Settings page
    menu.json         the menu bar
    app.json          other texts of the app: windows, names, messages
    macos.json        what macOS shows for Magnetite: permission prompts
    …
  de/                 German, the same files
```

A text's key is its file and its place in it: `sidebar.tab_menu.keep_active`
is `"keep_active"` in the group `"tab_menu"` of `sidebar.json`.

## Adding a language

1. Copy `crates/ui/locales/en` to a folder named by the language's tag:
   `fr`, `pt-BR`, `zh-Hans`. Chromium's own dialogs follow it when Chromium
   has that language too.
2. Translate the texts. Keep every `{placeholder}` and `<tag>…</tag>`; their
   place in the sentence may change ("Markup in texts", below). Only
   `{more}` is the language's own choice. A text left out shows in English,
   so a language can start small.
3. A plural text has a key per form: `tabs_one`, `tabs_other`, and `_zero`,
   `_two`, `_few` or `_many` where the language has them (the CLDR plural
   rules, as `Intl.PluralRules` names them).
4. Check it: `cd crates/ui/web && pnpm locales`. It lists what the
   translation still leaves out and fails on what would show wrongly: a key
   English does not have, a placeholder or tag that differs, a plural form
   the language does not use, a `{more}` where no link goes. The UI's
   typecheck and build run the same check.
5. Linux: add `GenericName[<tag>]` and `Comment[<tag>]` to
   `packaging/linux/magnetite.desktop`.

That is all. Magnetite finds the folder: Settings → General → Language lists
it, named in itself; "Same as the system" picks it for systems in that
language; the macOS app gets a `<tag>.lproj` with the texts of `macos.json`.

## Adding or changing a text

Write the English text into the area's file, never into the code. Keys are
`snake_case`, grouped by component and purpose (`tab_menu.keep_active`), never
numbered. A sentence is one text with placeholders, not pieces joined in
code: word order differs between languages.

In the web UI (`t` in `crates/ui/web/src/i18n.tsx`, `rich` in
`crates/ui/web/src/textMarkup.tsx`):

```tsx
t("common.cancel")
t("settings.language.system", { language: "Deutsch" })
t("sidebar.tabs", { count: 3 })            // tabs_one, tabs_other, …
rich("welcome.hint", { b: (s) => <b>{s}</b> })   // a text with <b>…</b>
rich("about.updates.unavailable")          // a text with markup of its own (below)
new Date(at).toLocaleString(language)      // dates and numbers
```

`t` takes only texts without tags; a text with tags goes through `rich`,
or the typecheck fails.

In Rust (`magnetite-ui`):

```rust
magnetite_ui::t!("menu.file.title")               // &'static str
magnetite_ui::t!("app.sync.failed", reason = e)   // String; placeholders in English's order
```

A text of Settings that explains more than its line should (`hint`,
`intro`) has a second key ending in `_help` beside it: `hint_help`,
`intro_help`. Settings shows it on demand, behind "More about this"
(`Hint` in `settings/fields.tsx`); a blank line in it starts a new
paragraph. A language that leaves a `_help` text empty has no link there.
The link follows the line, unless the line places it with `{more}`.

### Markup in texts

Two kinds of marks, as in ICU MessageFormat, which translation tools know:
`{name}` is a value put in its place, `<name>…</name>` wraps words. A tag is
not HTML: it is a name the code knows, and one it does not know fails the
typecheck or `pnpm locales`. A tag closes with its name alone, `</link>`
for `<link:website>`, in order; `pnpm locales` fails on one left open or
closed wrongly.

| In the text | Shows |
| --- | --- |
| `{space}`, `<b>…</b>` | what the code gives for it (`t`, `rich`) |
| `<code>%s</code>` | the words in code type, as typed: `%s`, `https://`, `state.json` |
| `<link:website>Magnetite's website</link>` | a link to a page on the web, opened in a new tab |
| `<setting:archive_after>Tabs and archive</setting>` | a link to a setting: Settings shows it and marks it for a moment |
| `{more}` | the "More about this" link of a hint or intro with a `_help` text |

These need nothing from the code that shows the text: `rich(key)` draws
them. The names after `link:` and `setting:` are in
`crates/ui/web/src/textMarkup.tsx`:

- `WEB_LINKS`: `website`, `repository`, `releases`. Add a page there, by a
  name and its address; the address is the same for every language.
- `SETTING_LINKS`: a setting's name and its Settings section. To link to a
  setting, add it there and give its row the name:
  `<Field anchor="archive_after" …>` (`Toggle` and `Group` take it too).
  Its address is then `magnetite://ui/settings#archive_after`.

`{more}` is a language's own: one language may place the link mid-sentence
while another leaves it at the end. It goes once, in a `hint` or `intro`
with a `_help` beside it, and not where the language left that `_help`
empty: there is no link then, and the check fails.


Keys and placeholders are checked from English: in TypeScript by the
typecheck, in Rust by the compiler. Rust has no plural texts. A translation
may lag behind; `pnpm locales` lists what it lacks.

## The language at runtime

The language is chosen in Settings → General → Language, or follows the
system's (the first of its languages Magnetite has). It is set when Magnetite
starts and holds until it quits: Rust reads it from `magnetite_ui::language()`,
Chromium gets it as its locale, and every Magnetite page is served with it in
`<html lang>`, from which it loads that language's files before it shows
anything.

## German

German speaks to the user as "du" (lowercase), like macOS. Buttons and menu
items are infinitives ("Tab schließen"). It follows macOS's terms and
typography: "Einstellungen …" with a space before the ellipsis, „…“ as
quotes. Names of Magnetite's things stay as they are where German has no
better word (Space, Tab, Split View, Web-Panel); otherwise: Seitenleiste,
Befehlsleiste, Favoriten, Archiv, Lesezeichen, Verlauf, Vorschau (peek),
Mini-Fenster, Profil, Mitteilungen.
