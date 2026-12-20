// What the sidebar's context menus hold and in what order. Every menu is
// built from the same groups, top to bottom (`GROUPS`), with a line between
// two that have rows: a new action gets a group, not a place in a list.
import { SEPARATOR, type MenuItem, type MenuLeaf } from "./ContextMenu";
import { SpaceIcon } from "./Glyphs";
import type { RowContext, Section } from "./Rows";
import { chosen } from "./selection";
import { accentCss, IS_MAC, keyLabel, profileName, send, splitGroup, splitIds, type Snapshot, type Space, type TabItem, type UiState } from "./bridge";
import { t } from "./i18n";
import { keysLabel } from "./settings/shortcutKeys";
import { branchIds, growsTree } from "./trees";

/** Most pages one split holds (as `magnetite_core::split::MAX_PANES`). */
export const MAX_PANES = 4;

/**
 * The groups of a menu, in the order they stand:
 * - `page`: what acts on the page or its source (reload, share, copy link);
 * - `place`: where the item is kept (pinned, favorites, bookmarks, its space);
 * - `view`: how it shows (split view, web panel, kept active, folded);
 * - `edit`: the item itself (name, icon, a copy, something new inside it);
 * - `belongs`: what it belongs to (its profile, the spaces it shows in);
 * - `remove`: what takes it away (archive, close, delete), always last.
 */
const GROUPS = ["page", "place", "view", "edit", "belongs", "remove"] as const;
type Group = (typeof GROUPS)[number];

/** A row, or nothing where a condition left it out. */
type Entry = MenuItem | false | null | undefined;

/** The menu of `groups`: each group's rows in the order of `GROUPS`, a line between two groups that have rows. */
export function menuOf(groups: Partial<Record<Group, Entry[]>>): MenuItem[] {
  return GROUPS.map((g) => (groups[g] ?? []).filter((it): it is MenuItem => !!it))
    .filter((rows) => rows.length > 0)
    .flatMap((rows, i) => (i === 0 ? rows : [SEPARATOR, ...rows]));
}

/**
 * The row that names a profile and opens the profiles to choose from, each
 * with its colour, and "New profile…" after them. `fresh`: what the new
 * profile is for, as that row's full name.
 */
export function profileRow(profiles: Snapshot["profiles"], current: string | undefined, choose: (profile: Snapshot["profiles"][number]) => void, fresh: { title: string; run: () => void }): MenuItem {
  return {
    label: t("sidebar.tab_menu.profile"),
    hint: profileName(profiles.find((p) => p.id === current)),
    items: [
      // An isolated tab's profile is its own, to choose for nothing else.
      ...profiles.filter((p) => !p.isolated).map((p): MenuLeaf => ({
        label: profileName(p),
        dot: p.color ? accentCss(p.color) : "",
        selected: p.id === current,
        onClick: () => p.id !== current && choose(p),
      })),
      SEPARATOR,
      { label: t("sidebar.profile.new"), title: fresh.title, onClick: fresh.run },
    ],
  };
}

/**
 * "Move to …" for an item of the row's space, or nothing without another
 * space: one other space is a row of its own, more are a list (see
 * `ContextMenu`). Where the spaces use more than one profile, each names
 * its own: two spaces may share a name, and a tab moved into another
 * profile loads again with that profile's logins. Nothing moves into the
 * private space.
 */
export function moveRow(ctx: RowContext, move: (space: Space) => void): MenuItem | undefined {
  const { spaces, profiles } = ctx.state.sidebar;
  const movable = spaces.filter((sp) => sp.id !== ctx.state.private_space);
  const targets = movable.filter((sp) => sp.id !== ctx.spaceId);
  const showProfile = new Set(movable.map((sp) => sp.profile_id)).size > 1;
  const moveTo = (sp: Space) => ({
    tag: showProfile ? (profileName(profiles.find((p) => p.id === sp.profile_id)) ?? t("sidebar.profile.fallback")) : undefined,
    onClick: () => move(sp),
  });
  const [first, ...others] = targets;
  if (!first) return undefined;
  return others.length === 0
    ? { label: t("sidebar.tab_menu.move_to", { space: first.title }), ...moveTo(first) }
    : {
        label: t("sidebar.tab_menu.move_to_space"),
        items: targets.map((sp) => ({ label: sp.title, icon: <SpaceIcon space={sp} size={16} />, ...moveTo(sp) })),
        // Typing a part of the name finds a space among many.
        filter: { placeholder: t("sidebar.tab_menu.find_space"), none: t("sidebar.tab_menu.no_space") },
      };
}

/**
 * A tab that closes without going to the archive, as `archive_tab` decides:
 * one of a private profile (a profile gone meanwhile counts as one), one of
 * Magnetite's own pages or an extension's page.
 */
export function closesUnkept(state: UiState, spaceId: string, tab: TabItem) {
  if (tab.url.startsWith("magnetite://") || tab.url.startsWith("chrome-extension://")) return true;
  const profileId = tab.profile_id ?? state.sidebar.spaces.find((sp) => sp.id === spaceId)?.profile_id;
  const profile = state.sidebar.profiles.find((p) => p.id === profileId);
  return profile ? !!profile.ephemeral : !!tab.profile_id;
}

/**
 * Right-click menu of a tab; `at` is the click point on the screen (the share
 * menu opens there). `smart`: an item its smart folder got from its source.
 * A row that belongs to this kind of tab but has nothing to do right now is
 * greyed out and says why; one that does not fit the tab at all is left out.
 * The tab in front shows the keys that do the same.
 */
export function tabMenu(ctx: RowContext, tab: TabItem, section: Section, at: { x: number; y: number }, smart = false): MenuItem[] {
  const { state } = ctx;
  const { spaces, profiles, favorites } = state.sidebar;
  const onScreen = state.panes.includes(tab.id);
  const inSplit = ctx.inSplit.has(tab.id);
  const loaded = !!state.runtime[tab.id]?.loaded;
  // The private space has only Today tabs, and nothing of it is kept or moves out.
  const inPrivate = state.private_space === ctx.spaceId && section !== "favorites";
  const favorite = section === "favorites";
  // The shortcuts act on the tab in front: only its menu names them.
  const inFront = state.active_tab === tab.id;
  const keys = (label: string) => (inFront && label ? label : undefined);
  const away = !!tab.home_url && tab.home_url !== tab.url;
  // An isolated tab's own profile: its data is kept, or goes with the tab.
  const isolation = profiles.find((p) => p.id === tab.profile_id && p.isolated);

  // A favorite runs in the profile of its list; choosing another moves it.
  // Each profile has its own cookies and logins: two favorites of the same
  // site in two profiles are two accounts side by side.
  const current = favorites.find((f) => f.items.some((x) => x.id === tab.id))?.profile_id;
  // For every space, or for this one alone.
  const here = spaces.find((sp) => sp.id === ctx.spaceId);
  const own = (tab.only_in ?? []).filter((id) => spaces.some((sp) => sp.id === id));
  const several = spaces.filter((sp) => sp.id !== state.private_space).length > 1;

  // Closing a favorite or a pinned tab unloads its page and takes it back to
  // its pinned page: without a page, only a favorite away from it has
  // something to close (a pinned tab has "Back to pinned page" above).
  const closes = section === "today" || loaded || (favorite && away);
  const full = state.panes.length >= MAX_PANES;
  // The other Today tabs of the space, by where they stand to this one: to archive in one go.
  const today = here?.today.map((x) => x.id) ?? [];
  const at_ = today.indexOf(tab.id);
  const closeMany = (label: string, ids: string[]): MenuLeaf => ({ label, disabled: ids.length === 0, onClick: () => send({ cmd: "close_tabs", ids }) });
  // Its tree: whether its links grow one, and the tabs that grew from it.
  const grows = section === "today" && growsTree(tab, state.settings.link_trees);
  const branch = section === "today" && here ? branchIds(here.today, at_, ctx.trees) : [];

  return menuOf({
    page: [
      { label: t("sidebar.tab_menu.reload"), hint: keys(keyLabel("⌘R")), disabled: !loaded, title: loaded ? undefined : t("sidebar.tab_menu.why.no_page"), onClick: () => send({ cmd: "reload", id: tab.id }) },
      // The system's share menu: only macOS has one here.
      IS_MAC && { label: t("sidebar.tab_menu.share"), onClick: () => send({ cmd: "share", id: tab.id, x: at.x, y: at.y }) },
      { label: t("sidebar.tab_menu.copy_link"), onClick: () => navigator.clipboard?.writeText(tab.url) },
    ],
    place: [
      section === "today" && !inPrivate && { label: t("sidebar.tab_menu.pin"), hint: keys(keysLabel(state.keys.toggle_pin)), onClick: () => send({ cmd: "pin", id: tab.id }) },
      section === "pinned" && { label: t("sidebar.tab_menu.unpin"), hint: keys(keysLabel(state.keys.toggle_pin)), onClick: () => send({ cmd: "unpin", id: tab.id }) },
      section === "pinned" && { label: t("sidebar.tab_menu.back_to_pinned"), disabled: !away, title: away ? tab.home_url : t("sidebar.tab_menu.why.at_pinned_page"), onClick: () => send({ cmd: "reset_tab", id: tab.id }) },
      // A favorite runs in its list's profile: an isolated tab stays a tab.
      !inPrivate && !favorite && !isolation && { label: t("sidebar.tab_menu.add_to_favorites"), onClick: () => send({ cmd: "move_tab", id: tab.id, space: ctx.spaceId, section: "favorites", index: 999 }) },
      favorite && { label: t("sidebar.tab_menu.remove_from_favorites"), onClick: () => send({ cmd: "move_tab", id: tab.id, space: ctx.spaceId, section: "today", index: 0 }) },
      !inPrivate && { label: t("sidebar.tab_menu.add_to_bookmarks"), hint: keys(keysLabel(state.keys.bookmark_page)), onClick: () => send({ cmd: "add_bookmark", id: tab.id }) },
      // A bookmark of its pinned page in place of the pinned tab. Not a smart item: its source would bring it back.
      section === "pinned" && !smart && { label: t("sidebar.tab_menu.move_to_bookmarks"), onClick: () => send({ cmd: "move_to_bookmarks", id: tab.id }) },
      // To the top of Today there.
      !inPrivate && moveRow(ctx, (sp) => send({ cmd: "move_tab", id: tab.id, space: sp.id, section: "today", index: 0 })),
    ],
    view: [
      // Beside the page in front: not for that page itself, one on screen already, or a web panel.
      !!state.active_tab && !inFront && !onScreen && !tab.panel && { label: t("sidebar.tab_menu.open_in_split"), disabled: full, title: full ? t("sidebar.tab_menu.why.split_full") : undefined, onClick: () => send({ cmd: "add_split", id: tab.id }) },
      inSplit && { label: t("sidebar.tab_menu.remove_from_split"), onClick: () => send({ cmd: "remove_split", id: tab.id }) },
      inSplit && { label: t("sidebar.tab_menu.separate_all"), onClick: () => send({ cmd: "separate_all", id: tab.id }) },
      // Over the page in front instead of in its place (a translator, a password manager).
      section !== "today" && { label: t("sidebar.tab_menu.open_as_panel"), checked: !!tab.panel, onClick: () => send({ cmd: "set_web_panel", id: tab.id, panel: !tab.panel }) },
      // Sites that have a page for phones serve the panel that one.
      section !== "today" && { label: t("sidebar.tab_menu.mobile_view"), checked: !!tab.panel_mobile, disabled: !tab.panel, title: tab.panel ? undefined : t("sidebar.tab_menu.why.no_panel"), onClick: () => send({ cmd: "set_panel_mobile", id: tab.id, mobile: !tab.panel_mobile }) },
      // Spared from unloading and auto-archive until it is let go again.
      // Favorites and pinned tabs stay loaded anyway.
      section === "today" && { label: t("sidebar.tab_menu.keep_active"), checked: !!tab.keep_active, onClick: () => send({ cmd: "set_keep_active", id: tab.id, keep: !tab.keep_active }) },
      // The links it opens go indented below it (Settings → Links has the default).
      section === "today" && { label: t("sidebar.tab_menu.tree"), checked: grows, hint: keys(keysLabel(state.keys.toggle_tree)), onClick: () => send({ cmd: "set_tree", id: tab.id, tree: !grows }) },
      branch.length > 0 && { label: tab.collapsed ? t("sidebar.tab_menu.expand_branch") : t("sidebar.tab_menu.collapse_branch"), onClick: () => send({ cmd: "set_collapsed", id: tab.id, collapsed: !tab.collapsed }) },
      // Its logins and site data, kept from now on or forgotten with the tab.
      !!isolation && { label: t("sidebar.tab_menu.preserve_data"), checked: !isolation.ephemeral, title: t("sidebar.tab_menu.preserve_data_hint"), onClick: () => send({ cmd: "preserve_isolated", id: tab.id, preserve: !!isolation.ephemeral }) },
    ],
    edit: [
      { label: t("common.rename"), onClick: () => ctx.setRenaming(tab.id) },
      !!tab.custom_title && { label: t("sidebar.tab_menu.use_page_title"), onClick: () => send({ cmd: "rename_tab", id: tab.id, title: "" }) },
      // The same address as a new Today tab (a private one in the private space),
      // as "Duplicate tab" in the command bar. A favorite's copy stays a favorite, in its profile.
      favorite
        ? { label: t("sidebar.tab_menu.duplicate_favorite"), onClick: () => send({ cmd: "duplicate_favorite", id: tab.id }) }
        // An isolated tab's copy is isolated with it: it shares its logins.
        : { label: t("sidebar.tab_menu.duplicate"), onClick: () => send(isolation ? { cmd: "duplicate_isolated", id: tab.id } : { cmd: "new_tab", url: tab.url }) },
    ],
    belongs: favorite
      ? [
          profileRow(profiles, current, (p) => send({ cmd: "set_tab_profile", id: tab.id, profile: p.is_default ? null : p.id }), { title: t("sidebar.tab_menu.new_profile"), run: () => ctx.newProfileFor(tab.id) }),
          here && several && {
            label: t("sidebar.tab_menu.shows_in"),
            hint: own.length === 0 ? t("sidebar.tab_menu.every_space") : spaces.filter((sp) => own.includes(sp.id)).map((sp) => sp.title).join(", "),
            items: [
              { label: t("sidebar.tab_menu.show_in_every_space"), selected: own.length === 0, onClick: () => own.length > 0 && send({ cmd: "set_favorite_spaces", id: tab.id, spaces: [] }) },
              { label: t("sidebar.tab_menu.show_only_in", { space: here.title }), selected: own.length === 1 && own[0] === here.id, onClick: () => send({ cmd: "set_favorite_spaces", id: tab.id, spaces: [here.id] }) },
            ],
          },
        ]
      : [],
    remove: [
      section === "today"
        ? { label: inPrivate || closesUnkept(state, ctx.spaceId, tab) ? t("common.close") : t("sidebar.tab_menu.archive"), hint: keys(keysLabel(state.keys.close_tab)), danger: true, onClick: () => send({ cmd: "close_tab", id: tab.id }) }
        : { label: t("common.close"), hint: keys(keysLabel(state.keys.close_tab)), disabled: !closes, title: closes ? undefined : t("sidebar.tab_menu.why.no_page"), onClick: () => send({ cmd: "close_tab", id: tab.id }) },
      // The Today tabs around this one, in a list of its own: the menu stays short.
      section === "today" && at_ >= 0 && today.length > 1 && {
        label: inPrivate || here?.today.every((x) => x.id === tab.id || closesUnkept(state, ctx.spaceId, x)) ? t("sidebar.tab_menu.close_more") : t("sidebar.tab_menu.archive_more"),
        items: [
          closeMany(t("sidebar.tab_menu.others"), today.filter((id) => id !== tab.id)),
          closeMany(t("sidebar.tab_menu.above"), today.slice(0, at_)),
          closeMany(t("sidebar.tab_menu.below"), today.slice(at_ + 1)),
          ...(branch.length > 0 ? [closeMany(t("sidebar.tab_menu.branch"), branch)] : []),
        ],
      },
      // Not a smart item: its source would bring it back at the next refresh.
      section === "pinned" && !smart && { label: t("sidebar.tab_menu.remove_from_pinned"), danger: true, onClick: () => send({ cmd: "remove_pinned", id: tab.id }) },
    ],
  });
}

/**
 * Right-click menu of one of several chosen rows (`selection.ts`): what can
 * be done to their tabs, a chosen folder's among them, in the groups of a
 * tab's menu, each row with their number. A row is left out where it fits
 * none of them (Pin with only pinned tabs chosen); one that fits some acts
 * on those.
 */
export function selectionMenu(ctx: RowContext): MenuItem[] {
  const { state } = ctx;
  const space = state.sidebar.spaces.find((sp) => sp.id === ctx.spaceId);
  if (!space) return [];
  const { tabs, folders } = chosen(space, ctx.selection.ids);
  const ids = tabs.map((x) => x.id);
  const today = tabs.filter((x) => space.today.some((y) => y.id === x.id));
  const pinned = tabs.filter((x) => !today.includes(x));
  const loaded = tabs.filter((x) => state.runtime[x.id]?.loaded);
  const inPrivate = state.private_space === ctx.spaceId;
  // A favorite runs in its list's profile: an isolated tab stays a tab.
  const isolated = (x: TabItem) => state.sidebar.profiles.some((p) => p.id === x.profile_id && p.isolated);
  const toFavorites = tabs.filter((x) => !isolated(x));
  // One after the other, and the last one first where each lands on top: the tabs keep their order.
  const each = <T,>(list: T[], run: (x: T) => unknown) => () => { for (const x of list) void run(x); };
  const done = (run: () => void) => () => { run(); ctx.selection.clear(); };
  const backwards = (list: TabItem[]) => [...list].reverse();
  // Pinning takes the pages of a tab's split that stand with it (`split_group`
  // in the app), chosen or not: a split is one item of its list. So each
  // split is asked for once, and the number counts all the tabs that go.
  const withSplits = (list: TabItem[]) => {
    const seen = new Set<string>();
    const first: TabItem[] = [];
    for (const x of list) {
      if (seen.has(x.id)) continue;
      const split = state.splits.find((sp) => splitIds(sp).includes(x.id));
      for (const id of split ? splitGroup(state, split, x.id) : [x.id]) seen.add(id);
      first.push(x);
    }
    return { first, count: seen.size };
  };
  const toPin = withSplits(today);
  const toUnpin = withSplits(pinned);

  return menuOf({
    page: [
      { label: t("sidebar.tab_menu.selected_reload", { count: loaded.length || tabs.length }), disabled: loaded.length === 0, title: loaded.length === 0 ? t("sidebar.tab_menu.why.no_page") : undefined, onClick: each(loaded, (x) => send({ cmd: "reload", id: x.id })) },
      { label: t("sidebar.tab_menu.selected_copy_links", { count: tabs.length }), disabled: tabs.length === 0, onClick: () => navigator.clipboard?.writeText(tabs.map((x) => x.url).join("\n")) },
    ],
    place: [
      !inPrivate && today.length > 0 && { label: t("sidebar.tab_menu.selected_pin", { count: toPin.count }), onClick: done(each(backwards(toPin.first), (x) => send({ cmd: "pin", id: x.id }))) },
      pinned.length > 0 && { label: t("sidebar.tab_menu.selected_unpin", { count: toUnpin.count }), onClick: done(each(backwards(toUnpin.first), (x) => send({ cmd: "unpin", id: x.id }))) },
      !inPrivate && toFavorites.length > 0 && { label: t("sidebar.tab_menu.selected_add_to_favorites"), onClick: done(each(toFavorites, (x) => send({ cmd: "move_tab", id: x.id, space: ctx.spaceId, section: "favorites", index: 999 }))) },
      !inPrivate && tabs.length > 0 && { label: t("sidebar.tab_menu.selected_add_to_bookmarks"), onClick: each(tabs, (x) => send({ cmd: "add_bookmark", id: x.id })) },
      // A folder for them, at the top of the pinned tabs, to name at once. Not with a
      // folder among the chosen: its tabs have one.
      !inPrivate && folders.length === 0 && tabs.length > 0 && {
        label: t("sidebar.tab_menu.selected_new_folder", { count: tabs.length }),
        onClick: () => {
          ctx.selection.clear();
          void send({ cmd: "new_folder", title: "", tabs: ids }).then((r) => ctx.setRenaming(r.id));
        },
      },
      // To the top of Today there.
      !inPrivate && tabs.length > 0 && moveRow(ctx, (sp) => done(each(backwards(tabs), (x) => send({ cmd: "move_tab", id: x.id, space: sp.id, section: "today", index: 0 })))()),
    ],
    remove: [
      // Today tabs go to the archive (unless none of them would); pinned ones are unloaded and stay.
      today.length > 0 && { label: inPrivate || today.every((x) => closesUnkept(state, ctx.spaceId, x)) ? t("sidebar.tab_menu.selected_close", { count: today.length }) : t("sidebar.tab_menu.selected_archive", { count: today.length }), hint: keysLabel(state.keys.close_tab), danger: true, onClick: done(() => void send({ cmd: "close_tabs", ids })) },
      today.length === 0 && pinned.length > 0 && { label: t("sidebar.tab_menu.selected_close", { count: pinned.length }), hint: keysLabel(state.keys.close_tab), onClick: done(() => void send({ cmd: "close_tabs", ids })) },
      pinned.length > 0 && { label: t("sidebar.tab_menu.selected_remove_from_pinned", { count: pinned.length }), danger: true, onClick: each(pinned, (x) => send({ cmd: "remove_pinned", id: x.id })) },
      // As a folder's own menu deletes it: its tabs stay, pinned where the folder was.
      folders.length > 0 && { label: t("sidebar.tab_menu.selected_delete_folders", { count: folders.length }), onClick: done(each(folders, (f) => send({ cmd: "delete_folder", id: f.id }))) },
    ],
  });
}
