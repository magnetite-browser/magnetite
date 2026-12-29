import { useFloatLeaving } from "./floating";
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { ArchiveView } from "./ArchiveView";
import { BookmarksView } from "./BookmarksView";
import { DownloadsView } from "./DownloadsView";
import { HistoryView } from "./HistoryView";
import { LibraryButton } from "./LibraryButton";
import { SidebarResizer } from "./SidebarResizer";
import { ContextMenu, SEPARATOR, type MenuItem } from "./ContextMenu";
import { menuOf, profileRow } from "./menus";
import { Back, ChevronUp, Close, Dots, FolderIcon, Forward, IsolatedIcon, Plus, MaskIcon, PinIcon, PrivateIcon, Reload, SidebarIcon, SmartFolderIcon, SpacePlus, SplitIcon, TabPlus } from "./Icons";
import { AddressRow } from "./AddressRow";
import { CaptureToast } from "./CaptureToast";
import { record } from "./recorder";
import { MediaBar, type MediaEntry } from "./MediaBar";
import { NewMenu } from "./NewMenu";
import { openMenuWindow } from "./menuWindow";
import { openHistoryMenu } from "./historyMenu";
import { AddressExtensions, ExtensionBar } from "./PinnedExtensions";
import { DeviceTabRow, FavoriteLists, NodeList, RenameInput, SplitRow, TabRow, countFolders, countTabs, dropAmongPinned, movedUnder, otherProfile, ProfileBadge, type RowContext } from "./Rows";
import { windowBackground } from "./backgrounds";
import { IS_LINUX, IS_MAC, SLIM_ICON_PX, accentCss, applyAppearance, dockedSide, favoriteShows, keyLabel, lookOf, pageZoom, findTab, findTabInSpace, hostOf, onHoverDistance, onOpenArchive, onOpenBookmarks, onOpenDownloads, onOpenHistory, onRecord, send, splitIds, subscribe, type LibraryView, type SidebarNode, type Space, type SplitNode, type TabItem, type UiState } from "./bridge";
import { IconPicker, SpaceIcon } from "./Glyphs";
import { SpaceSwitcher } from "./SpaceSwitcher";
import { dragging, dropTab, endDrag, indexAfterTaking, movedIds } from "./dnd";
import { useSpaceSwipe } from "./useSpaceSwipe";
import { keysHint, keysLabel } from "./settings/shortcutKeys";
import { useSelection } from "./selection";
import { useSidebarShortcuts } from "./useSidebarShortcuts";
import { t } from "./i18n";
import { reportMediaDevices } from "./mediaDevices";
import { treePlaces } from "./trees";

/**
 * `magnetite://ui/?float`: this page is the sidebar floating over the pages while
 * the docked one is hidden. It leaves when the pointer does (or on Esc).
 */
const FLOAT = new URLSearchParams(location.search).has("float");
/** What scrolls in the floating sidebar: the lists under the space's title. */
const FLOAT_LISTS = "[data-float] .space-list > .scroll";

/** Pinned tab `id` among `nodes`, with its place: the list it is in (`among`, of folder `folderId`) and where. */
function pinnedTab(nodes: SidebarNode[], id: string, folderId?: string): { tab: TabItem; among: SidebarNode[]; index: number; folderId?: string } | null {
  for (const [index, n] of nodes.entries()) {
    const found = n.kind === "tab" ? (n.id === id ? { tab: n, among: nodes, index, folderId } : null) : pinnedTab(n.children, id, n.id);
    if (found) return found;
  }
  return null;
}

/** The label of hidden pinned `nodes`: what they hold ("1 tab, 5 folders"), leaving out a kind there is none of. */
function hiddenPinned(nodes: SidebarNode[]): string {
  const tabs = countTabs(nodes);
  const folders = countFolders(nodes);
  const tabsText = t("sidebar.today.show_pinned_tabs", { count: tabs });
  const foldersText = t("sidebar.today.show_pinned_folders", { count: folders });
  if (tabs && folders) return t("sidebar.today.show_pinned_both", { tabs: tabsText, folders: foldersText });
  return tabs ? tabsText : foldersText;
}

export function App() {
  const [state, setState] = useState<UiState | null>(null);
  const [newMenu, setNewMenu] = useState(false);
  const closeNewMenu = useCallback(() => setNewMenu(false), []);
  const newProfileFor = useCallback((tabId: string) => send({ cmd: "open_palette", mode: "new_profile", tab: tabId }), []);
  // Direction the space list slides in from after a space change.
  const enter = useRef({ id: "", index: 0, x: 0 });
  const swipe = useSpaceSwipe(state?.active_space ?? "", useCallback((direction: 1 | -1) => send({ cmd: direction > 0 ? "next_space" : "prev_space" }), []));
  // A full-height view in place of the sidebar.
  const [panel, setPanel] = useState<LibraryView | null>(null);
  const closePanel = useCallback(() => setPanel(null), []);
  // The profile the history view shows when one was picked (in the view, or Settings → Profiles' "Show history"),
  // in place of the current space's; null: the space's. Dropped when the view goes.
  const [historyProfile, setHistoryProfile] = useState<string | null>(null);
  useEffect(() => {
    if (panel !== "history") setHistoryProfile(null);
  }, [panel]);
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const [renaming, setRenaming] = useState<string | null>(null);
  // The space whose title is being edited (it shows once that space is active).
  const [renamingSpace, setRenamingSpace] = useState<string | null>(null);
  // The glyph picker, for the space icon or a folder's (`onPick(null)`: default icon).
  const [iconPicker, setIconPicker] = useState<{ x: number; y: number; current?: string; onPick: (glyph: string | null) => void; allowDefault?: boolean } | null>(null);
  // The spaces whose pinned tabs are hidden are kept by the page (`pinned:<space>`), as closed folders are; this redraws after a change.
  const [, redrawPinned] = useState(0);
  const pickIcon = useCallback<RowContext["pickIcon"]>((at, current, onPick, allowDefault) => setIconPicker({ ...at, current, onPick, allowDefault }), []);

  useEffect(() => subscribe(setState), []);
  const { shownAt, leaving } = useFloatLifecycle();
  // A library view in the floating sidebar keeps its search when the sidebar comes back: its slide-in starts over
  // instead of the view being made anew, as the sidebar's own root is (`key`).
  const libraryRoot = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const root = libraryRoot.current;
    if (!root) return;
    root.style.animation = "none";
    void root.offsetWidth;
    root.style.animation = "";
  }, [shownAt]);
  useEffect(() => onOpenArchive(() => setPanel("archive")), []);
  useEffect(() => onOpenDownloads(() => setPanel("downloads")), []);
  useEffect(() => onOpenBookmarks(() => setPanel("bookmarks")), []);
  useEffect(
    () =>
      onOpenHistory(({ profile }) => {
        setHistoryProfile(profile ?? null);
        setPanel("history");
      }),
    [],
  );
  useEffect(() => onRecord(() => void record()), []);
  // The strip along the window's edge that brings the hidden sidebar out, while Settings' slider for it moves (points), and whether it shows.
  const [edge, setEdge] = useState({ points: 0, on: false });
  useEffect(() => {
    if (FLOAT) return;
    // A moment from the slider's last move, then it fades.
    let timer = 0;
    return onHoverDistance((points) => {
      setEdge({ points, on: true });
      window.clearTimeout(timer);
      timer = window.setTimeout(() => setEdge({ points, on: false }), 1500);
    });
  }, []);
  useEffect(() => {
    // The floating sidebar is a second view of the same state: no start-up.
    if (FLOAT) send({ cmd: "get_state" }).then((s) => window.__magnetite?.setState(s));
    else send({ cmd: "ready" });
  }, []);
  // For the order of cameras and microphones in Settings; the floating sidebar is the same window's.
  useEffect(() => (FLOAT ? undefined : reportMediaDevices()), []);
  // Light or dark as the pages see it: the app paints the window to match (`AppState::dark`).
  useEffect(() => {
    if (FLOAT) return;
    const dark = matchMedia("(prefers-color-scheme: dark)");
    const report = () => void send({ cmd: "pages_dark", dark: dark.matches });
    report();
    dark.addEventListener("change", report);
    return () => dark.removeEventListener("change", report);
  }, []);
  // A press anywhere on the docked sidebar, its library views included: Chromium does not tell which part of
  // the window a press went to (`page_keyboard.rs`).
  useEffect(() => {
    if (!IS_LINUX || FLOAT) return;
    const pressed = () => void send({ cmd: "sidebar_pressed" });
    window.addEventListener("pointerdown", pressed, true);
    return () => window.removeEventListener("pointerdown", pressed, true);
  }, []);
  // The tabs chosen together (`selection.ts`); Esc lets them go.
  const selection = useSelection(state);
  const { clear: clearSelection } = selection;
  const onEscape = useCallback(() => { closePanel(); clearSelection(); }, [closePanel, clearSelection]);
  useSidebarShortcuts(FLOAT, onEscape);
  // Text size and density of this page, set before it paints.
  const textScale = state?.settings.appearance.text_scale;
  const density = state?.settings.appearance.density;
  const animations = state?.settings.appearance.animations;
  useLayoutEffect(() => {
    if (textScale !== undefined && density !== undefined) applyAppearance({ text_scale: textScale, density, animations: animations ?? true });
  }, [textScale, density, animations]);
  // The floating sidebar slides away from its window's edge: what shows there is its colour, not a light band of the page's base.
  const chrome = state?.chrome;
  useLayoutEffect(() => {
    if (FLOAT && chrome) document.documentElement.style.setProperty("--bg", chrome);
  }, [chrome]);

  // The slim sidebar (Settings → Appearance): only icons, its menus in a
  // window of their own (`menuWindow.tsx`). It takes its full width while it
  // shows what needs the room, and is a plain sidebar then.
  const slim = !!state?.settings.appearance.slim_sidebar && !!state.settings.appearance.top_bar;
  const needsRoom = panel !== null || renaming !== null || renamingSpace !== null || iconPicker !== null;
  const slimView = slim && !needsRoom;
  const inMenuWindow = useRef(slimView);
  inMenuWindow.current = slimView;
  useEffect(() => {
    if (slim) void send({ cmd: "slim_expand", on: needsRoom });
  }, [slim, needsRoom]);
  const openMenu = useCallback((x: number, y: number, items: MenuItem[]) => (inMenuWindow.current ? openMenuWindow(x, y, items) : setMenu({ x, y, items })), []);

  if (!state) return <div className="h-full" />;
  const space = state.sidebar.spaces.find((s) => s.id === state.active_space) ?? state.sidebar.spaces[0]!;
  // The private space: only Today tabs, each in a profile of its own, and nothing of it is kept.
  const isPrivate = state.private_space === space.id;
  // Other devices' tabs show in the space they are open in there; one of a
  // space this device does not have shows in whichever space is in front.
  const deviceTabs = isPrivate ? [] : state.device_tabs.filter((t) =>
    t.space === space.id || !state.sidebar.spaces.some((s) => s.id === t.space));
  // In every space but the private one (a favorite runs in its own profile,
  // which is kept): the favorites of all profiles that are for this space,
  // in the one order of the sidebar, as one list for the grid. A favorite is
  // for every space unless it names its spaces.
  const ownList = new Map(state.sidebar.favorites.flatMap((f) => f.items.map((t) => [t.id, t] as const)));
  const shownFavorites = isPrivate ? [] : state.sidebar.favorite_list
    .flatMap((t) => ownList.get(t.id) ?? [])
    .filter((t) => favoriteShows(state.sidebar, t, space.id));
  const favoriteLists = shownFavorites.length > 0 ? [{ profile_id: "", items: shownFavorites }] : [];
  const spaceIndex = state.sidebar.spaces.indexOf(space);
  if (enter.current.id !== space.id) {
    // From the side a swipe went to (also from the last space to the first), else by position.
    const step = swipe.direction ?? Math.sign(spaceIndex - enter.current.index);
    enter.current = { id: space.id, index: spaceIndex, x: enter.current.id ? step * 24 : 0 };
  }
  // Each split shows as one row, in place of the first of its pages that has a row in this space.
  const splitAt = new Map<string, SplitNode>();
  const inSplit = new Set<string>();
  for (const split of state.splits) {
    const ids = splitIds(split);
    for (const id of ids) inSplit.add(id);
    const owner = ids.find((id) => findTabInSpace(space, id) !== null);
    if (owner) splitAt.set(owner, split);
  }
  // The split on screen with no row here (pages of other spaces) shows above
  // Today. One of favorites only is a tile in their list.
  const isFavorite = (id: string) => favoriteLists.some((f) => f.items.some((t) => t.id === id));
  const looseSplit = state.split && !splitIds(state.split).some((id) => splitAt.has(id)) && !splitIds(state.split).every(isFavorite) ? state.split : null;
  const onScreen = new Set(state.panes.length > 1 ? state.panes : state.active_tab ? [state.active_tab] : []);
  // A collapsed tab hides its branch, but for the pages on screen.
  const trees = treePlaces(space.today, onScreen);
  const ctx: RowContext = { state, spaceId: space.id, openMenu, renaming, setRenaming, newProfileFor, splitAt, inSplit, pickIcon, slim: slimView, selection, trees };
  // The space's profile shows beside its name once there is more than one to tell apart.
  const spaceProfile = state.sidebar.profiles.filter((p) => !p.ephemeral && !p.isolated).length > 1 ? state.sidebar.profiles.find((p) => p.id === space.profile_id) : undefined;
  // The pinned tabs and folders can be hidden, space by space. The tab in front stays: its row (a split's: the row of the split) is the one left, at its own place for what is dropped on it.
  const hasPinned = !isPrivate && space.pinned.length > 0;
  const pinnedKey = "pinned:" + space.id;
  const pinnedOpen = !hasPinned || localStorage.getItem(pinnedKey) !== "closed";
  const togglePinned = () => {
    localStorage.setItem(pinnedKey, pinnedOpen ? "closed" : "open");
    redrawPinned((n) => n + 1);
  };
  const frontPinned = pinnedOpen ? null : [state.active_tab, state.web_panel]
    .flatMap((id) => (id ? [[...splitAt].find(([, split]) => splitIds(split).includes(id))?.[0] ?? id] : []))
    .reduce<ReturnType<typeof pinnedTab>>((found, id) => found ?? pinnedTab(space.pinned, id), null);
  // Clear archives every Today tab but, by the setting, the tab in front and the other pages of its split.
  const clearKeeps = state.settings.clear_keeps_current ? state.active_tab ?? undefined : undefined;
  const keptByClear = new Set(clearKeeps ? state.splits.map(splitIds).find((ids) => ids.includes(clearKeeps)) ?? [clearKeeps] : []);
  const clearKeepsOne = space.today.some((t) => keptByClear.has(t.id));
  const clearable = space.today.some((t) => !keptByClear.has(t.id));
  const pickSpaceIcon = (x: number, y: number) =>
    pickIcon({ x, y }, space.icon, (g) => g && send({ cmd: "rename_space", id: space.id, icon: g }));
  const activeRt = state.active_tab ? state.runtime[state.active_tab] : undefined;
  // Back, forward and reload act on the page in front: the peek while one is open.
  const frontRt = state.peek ? state.peek.runtime : activeRt;
  const activeItem = state.active_tab ? findTab(state, state.active_tab) : null;
  const topBar = state.settings.appearance.top_bar && !FLOAT;
  const extensionBar = state.settings.appearance.extension_bar;
  const side = dockedSide(state.settings.appearance);
  const spaceVars = { ["--space" as string]: accentCss(space.accent), ["--space-soft" as string]: accentCss(space.accent, 0.14), ["--bg" as string]: state.chrome, ...windowBackground("sidebar", state.chrome, space.id, lookOf(state.settings.appearance, space.id), side, space.accent) };
  // Media in tabs that are not on screen, playing ones first (at most two rows).
  const media: MediaEntry[] = Object.entries(state.runtime)
    .flatMap(([id, rt]) => {
      const tab = !onScreen.has(id) && rt.media ? findTab(state, id) : null;
      return tab && rt.media ? [{ tab, rt, media: rt.media }] : [];
    })
    .sort((a, b) => Number(b.media.playing) - Number(a.media.playing))
    .slice(0, 2);

  // The New Tab row sits at the end of Today that new tabs go to, so a new tab shows next to it.
  const newTabsAtBottom = state.settings.new_tabs_at === "bottom";
  const newTabRow = (
    <button className="row newtab w-full" onClick={() => send({ cmd: "shortcut", shortcut: "new_tab" })} title={`${isPrivate ? t("sidebar.today.new_private_tab_title") : t("sidebar.today.new_tab_title")}${keysHint(state.keys, "new_tab")}`}>
      <span className="icon-slot"><Plus width={15} height={15} /></span>
      <span className="title text-left">{isPrivate ? t("sidebar.today.new_private_tab") : t("common.new_tab")}</span>
    </button>
  );

  // What "+" in the footer makes, in two groups.
  const newGroups = [
    [
      { id: "space", label: t("sidebar.new_menu.space"), Icon: SpacePlus, shortcut: keysLabel(state.keys.new_space), run: () => send({ cmd: "open_palette", mode: "new_space" }) },
      { id: "private", label: t("sidebar.new_menu.private_space"), Icon: MaskIcon, shortcut: keysLabel(state.keys.private_space), run: () => send({ cmd: "open_private_space" }) },
      { id: "folder", label: t("sidebar.new_menu.folder"), Icon: FolderIcon, disabled: isPrivate, run: () => send({ cmd: "new_folder", title: "" }) },
      { id: "smart", label: t("sidebar.new_menu.smart_folder"), Icon: SmartFolderIcon, disabled: isPrivate, run: () => send({ cmd: "smart_folder_dialog" }) },
    ],
    [
      { id: "split", label: t("sidebar.new_menu.split"), Icon: SplitIcon, disabled: !activeItem, run: () => send({ cmd: "open_palette", mode: "split" }) },
      // The private space's tabs are all isolated already.
      { id: "isolated", label: t("sidebar.new_menu.isolated_tab"), Icon: IsolatedIcon, shortcut: keysLabel(state.keys.new_isolated_tab), disabled: isPrivate, run: () => send({ cmd: "open_palette", mode: "isolated" }) },
      { id: "tab", label: isPrivate ? t("sidebar.new_menu.private_tab") : t("common.new_tab"), Icon: TabPlus, shortcut: keysLabel(state.keys.new_tab), run: () => send({ cmd: "shortcut", shortcut: "new_tab" }) },
    ],
  ];

  // At its real size: the page grows with the text size, a window point does not.
  const edgeBox = edge.points > 0 && <div className="edge-shown" data-side={dockedSide(state.settings.appearance)} data-on={edge.on || undefined} style={{ width: edge.points / pageZoom() }} aria-hidden />;
  // The pages cover the window's own buttons while the sidebar is hidden, and macOS takes them away in full screen; the top bar has them while it is on.
  const windowButtons = IS_MAC && (FLOAT || state.fullscreen) && !state.settings.appearance.top_bar && <WindowButtons fullscreen={state.fullscreen} hide={FLOAT ? undefined : null} />;
  // A library view leaves its top band empty: the window buttons lie over it, where the sidebar's own band has them.
  // Floating, it slides like the sidebar it stands in for.
  const library = (view: ReactNode) => (
    <div className="relative h-full" style={spaceVars} ref={libraryRoot} data-float={FLOAT || undefined} data-leaving={leaving || undefined} data-side={side}>
      {view}
      {windowButtons && (FLOAT ? <div className="absolute left-2 top-[15px]">{windowButtons}</div> : windowButtons)}
      {edgeBox}
    </div>
  );
  if (panel === "archive") return library(<ArchiveView count={state.archive_count} onClose={closePanel} />);
  if (panel === "downloads") return library(<DownloadsView onClose={closePanel} />);
  if (panel === "history") {
    const lasting = state.sidebar.profiles.filter((p) => !p.ephemeral && !p.isolated);
    // A picked profile that has since been deleted gives way to the space's.
    const picked = lasting.find((p) => p.id === historyProfile);
    // A space whose profile is gone shows the default profile's history, as the app does. Not
    // the private space, whose profile the list leaves out: its view stays empty and can clear
    // nothing.
    const spaceHistory = isPrivate || state.sidebar.profiles.some((p) => p.id === space.profile_id)
      ? space.profile_id
      : (state.sidebar.profiles.find((p) => p.is_default)?.id ?? space.profile_id);
    const shown = picked?.id ?? spaceHistory;
    const privateProfile = !picked && (isPrivate || state.sidebar.profiles.some((p) => p.id === space.profile_id && p.ephemeral));
    // The name only with more than one lasting profile, as beside the space's name.
    const badgeProfile = lasting.length > 1 ? (picked ?? spaceProfile) : undefined;
    const badge = badgeProfile && <ProfileBadge profiles={state.sidebar.profiles} profile={badgeProfile} title={(name) => t("library.history.profile_tip", { name })} />;
    return library(
      <HistoryView
        key={shown}
        count={state.history_counts[shown] ?? 0}
        profile={shown}
        picked={picked !== undefined}
        badge={badge}
        profiles={lasting}
        onPick={setHistoryProfile}
        privateProfile={privateProfile}
        onClose={closePanel}
      />,
    );
  }
  if (panel === "bookmarks") return library(<BookmarksView state={state} onClose={closePanel} />);

  const dropToday = (index: number) => {
    const d = dragging();
    if (d?.kind !== "tab") return;
    const moved = movedIds(d);
    const at = indexAfterTaking(space.today, moved, index);
    // Dropped where it was: nothing moves, and its branch stays below it.
    if (moved.length === 1 && space.today[at]?.id === moved[0]) return;
    dropTab(d, { space: space.id, section: "today", index: at });
  };

  // Options for `target` (the active space unless right-clicked in the footer).
  // New folders and new profiles act on the active space, so those switch first.
  const spaceMenu = (x: number, y: number, target: Space = space) => {
    const there = (run: () => void) => () => {
      if (target.id !== space.id) send({ cmd: "switch_space", id: target.id });
      run();
    };
    if (target.id === state.private_space) {
      return openMenu(x, y, menuOf({
        view: [{ label: t("sidebar.space.hide_private"), hint: keysLabel(state.keys.hide_private_space) || undefined, onClick: () => send({ cmd: "hide_private_space" }) }],
        remove: [{ label: t("sidebar.space.close_private"), hint: keysLabel(state.keys.close_private_space) || undefined, danger: true, onClick: () => send({ cmd: "close_private_space" }) }],
      }));
    }
    const alone = state.sidebar.spaces.length < 2;
    openMenu(x, y, menuOf({
      edit: [
        // Name, icon, colour and background; switches first, so the changes show.
        { label: t("sidebar.space_menu.settings"), onClick: there(() => send({ cmd: "space_dialog", id: target.id })) },
        { label: t("sidebar.space_menu.new_folder"), onClick: there(() => send({ cmd: "new_folder", title: "" })) },
      ],
      belongs: [
        // A space runs in a lasting profile: private ones are favorites'.
        profileRow(state.sidebar.profiles.filter((p) => !p.ephemeral), target.profile_id, (p) => send({ cmd: "set_space_profile", id: target.id, profile: p.id }), { title: t("sidebar.space_menu.new_profile"), run: there(() => send({ cmd: "open_palette", mode: "new_profile" })) }),
      ],
      remove: [
        { label: t("sidebar.space_menu.delete"), confirm: t("sidebar.space_menu.delete_confirm"), danger: true, disabled: alone, title: alone ? t("sidebar.space_menu.why_last") : undefined, onClick: () => send({ cmd: "delete_space", id: target.id }) },
      ],
    }));
  };


  return (
    <div className="flex flex-col h-full" style={slimView ? { ...spaceVars, ["--slim-icon" as string]: `${SLIM_ICON_PX[state.settings.appearance.slim_icons] ?? SLIM_ICON_PX.medium}px` } : spaceVars} ref={swipe.ref} data-float={FLOAT || undefined} data-leaving={leaving || undefined} data-side={side} data-slim={slimView || undefined} key={FLOAT ? shownAt : undefined}>
      {!FLOAT && !slim && <SidebarResizer side={side} />}
      {/* With the top bar on, it holds the band and the address (TopBar.tsx); the floating sidebar keeps its own, but for a slim one. */}
      {!topBar && !slim && (<>
      {/* Traffic-light band (macOS keeps room for the window's buttons): sidebar toggle left, navigation right. Empty space drags the window. */}
      <div className={`titlebar-drag hdr flex h-[42px] shrink-0 items-center gap-0.5 ${FLOAT || !IS_MAC ? "pl-2" : "pl-[86px]"} pr-2`}>
        {windowButtons}
        <button className="ib no-drag" onClick={() => send({ cmd: "toggle_sidebar" })} title={`${FLOAT ? t("sidebar.header.keep_open") : t("sidebar.header.hide")}${keysHint(state.keys, "toggle_sidebar")}`}><SidebarIcon /></button>
        <span className="flex-1" />
        <button className="ib no-drag" disabled={!frontRt?.can_go_back} onClick={() => send({ cmd: "go_back" })} onAuxClick={(e) => e.button === 1 && send({ cmd: "open_history_tab", step: -1 })} onContextMenu={(e) => openHistoryMenu(e, false, openMenu)} title={`${t("common.back")} (${keyLabel("⌘[", "Alt+←")})`}><Back /></button>
        <button className="ib no-drag" disabled={!frontRt?.can_go_forward} onClick={() => send({ cmd: "go_forward" })} onAuxClick={(e) => e.button === 1 && send({ cmd: "open_history_tab", step: 1 })} onContextMenu={(e) => openHistoryMenu(e, true, openMenu)} title={`${t("sidebar.header.forward")} (${keyLabel("⌘]", "Alt+→")})`}><Forward /></button>
        <button className="ib no-drag" disabled={!activeItem && !state.peek} onClick={() => send({ cmd: "reload" })} onAuxClick={(e) => e.button === 1 && send({ cmd: "open_history_tab", step: 0 })} title={`${t("sidebar.header.reload")} (${keyLabel("⌘R")})`}><Reload /></button>
      </div>

      {/* Address field, or the peek pill in the same slot so nothing moves */}
      <div className="shrink-0 px-2">
        {state.peek ? (
          <div className="urlbar relative no-drag" data-peek>
            <span className="min-w-0 flex-1 truncate"><span className="text-[var(--muted)]">{t("sidebar.peek.label")} · </span>{state.peek.title || hostOf(state.peek.url)}</span>
            <PeekProfile state={state} />
            <button className="h-6 shrink-0 rounded-md bg-ink/10 px-2 text-[12px] font-medium hover:bg-ink/15" title={`${t("sidebar.peek.keep_as_tab")} (${keyLabel("⌘O")})`} onClick={() => send({ cmd: "peek_to_tab" })}>{t("sidebar.peek.keep")}</button>
            <button className="ib sm shrink-0" title={t("sidebar.peek.open_in_split")} aria-label={t("sidebar.peek.open_in_split")} onClick={() => send({ cmd: "peek_to_split" })}><SplitIcon width={14} height={14} /></button>
            <button className="ib sm shrink-0" title={`${t("common.close")} (Esc)`} onClick={() => send({ cmd: "close_peek" })}><Close width={14} height={14} /></button>
            {!extensionBar && <AddressExtensions state={state} openMenu={openMenu} pins={false} />}
          </div>
        ) : (
          <AddressRow state={state} item={activeItem} rt={activeRt} onEdit={() => send({ cmd: "open_palette", mode: activeItem ? "navigate" : "new" })} openMenu={openMenu} extensions={!extensionBar && state.extensions.length > 0 && <AddressExtensions state={state} openMenu={openMenu} />} />
        )}
      </div>
      {extensionBar && <ExtensionBar state={state} openMenu={openMenu} />}
      </>)}

      {media.length > 0 && <MediaBar entries={media} />}

      <FavoriteLists ctx={ctx} lists={favoriteLists} />

      {/* The space: its title stays in place (it says which space this is), the lists under it scroll. Both slide with a swipe. */}
      <div key={space.id} className="space-list flex flex-1 min-h-0 flex-col" style={{ ["--enter-x" as string]: `${enter.current.x}px`, ...(swipe.offset ? { transform: `translateX(${swipe.offset}px)`, transition: "none" } : {}) }}>
        {isPrivate ? (
        <div className="space-title" onContextMenu={(e) => { e.preventDefault(); spaceMenu(e.clientX, e.clientY); }}>
          <span className="grid h-5 w-5 shrink-0 place-items-center" style={{ color: "var(--space)" }}><MaskIcon width={slimView ? 17 : 15} height={slimView ? 17 : 15} /></span>
          <span className="truncate">{space.title}</span>
          <button className="ib sm ml-auto" title={`${t("sidebar.space.hide_private")}${keysHint(state.keys, "hide_private_space")}`} aria-label={t("sidebar.space.hide_private")} onClick={() => send({ cmd: "hide_private_space" })}><PrivateIcon width={14} height={14} /></button>
          <button className="ib sm" title={`${t("sidebar.space.close_private")}${keysHint(state.keys, "close_private_space")}`} aria-label={t("sidebar.space.close_private")} onClick={() => send({ cmd: "close_private_space" })}><Close width={14} height={14} /></button>
        </div>
        ) : (
        <div className="space-title group" onContextMenu={(e) => { e.preventDefault(); spaceMenu(e.clientX, e.clientY); }} onDoubleClick={() => setRenamingSpace(space.id)}>
          <button className="space-icon grid h-5 w-5 shrink-0 place-items-center rounded-md" style={{ color: "var(--space)" }} title={slimView ? space.title : t("sidebar.space.change_icon")} onClick={(e) => (slimView ? spaceMenu(e.clientX, e.clientY) : pickSpaceIcon(e.clientX, e.clientY))}><SpaceIcon space={space} size={slimView ? 17 : 15} /></button>
          {renamingSpace === space.id ? (
            <RenameInput value={space.title} onCommit={(title) => { send({ cmd: "rename_space", id: space.id, title }); setRenamingSpace(null); }} onCancel={() => setRenamingSpace(null)} />
          ) : (
            <span className="truncate">{space.title}</span>
          )}
          {spaceProfile && renamingSpace !== space.id && <ProfileBadge profiles={state.sidebar.profiles} profile={spaceProfile} />}
          <button className="ib sm ml-auto opacity-0 group-hover:opacity-100" title={t("sidebar.space.options")} onClick={(e) => spaceMenu(e.clientX, e.clientY)}><Dots width={14} height={14} /></button>
        </div>
        )}

        <div className="scroll flex-1 min-h-0 px-2 pb-2" onContextMenu={(e) => { if (e.target === e.currentTarget) { e.preventDefault(); spaceMenu(e.clientX, e.clientY); } }}>
          {/* Pinned tabs and folders, then one divider, then Today. No labels: position says it. The private space has only Today. */}
          {!isPrivate && <div onDragOver={(e) => dragging() && e.preventDefault()} onDrop={(e) => { if ((e.target as HTMLElement).closest(".row")) return; e.preventDefault(); const d = dragging(); if (d?.kind === "tab") dropTab(d, { space: space.id, section: "pinned", index: indexAfterTaking(space.pinned, movedIds(d), space.pinned.length) }); else if (d) send({ cmd: "move_folder", id: d.id, index: indexAfterTaking(space.pinned, movedIds(d), space.pinned.length) }); endDrag(); }}>
            {pinnedOpen ? <NodeList ctx={ctx} nodes={space.pinned} depth={0} /> : frontPinned && <TabRow ctx={ctx} tab={frontPinned.tab} section="pinned" index={frontPinned.index} folderId={frontPinned.folderId} onDropAt={(index) => dropAmongPinned(space.id, frontPinned.among, frontPinned.folderId, index)} />}
          </div>}

          <div className="divider">
            {hasPinned && (
              <button className="pinned-toggle" aria-expanded={pinnedOpen} title={pinnedOpen ? t("sidebar.today.hide_pinned_title") : t("sidebar.today.show_pinned_title")} onClick={(e) => !movedUnder(e) && togglePinned()}>
                {pinnedOpen ? <ChevronUp width={12} height={12} /> : <PinIcon width={12} height={12} />}
                <span>{pinnedOpen ? t("sidebar.today.hide_pinned") : hiddenPinned(space.pinned)}</span>
              </button>
            )}
            <hr />
            {clearable && <button title={clearKeepsOne ? (isPrivate ? t("sidebar.today.clear_private_others_title") : t("sidebar.today.clear_others_title")) : (isPrivate ? t("sidebar.today.clear_private_title") : t("sidebar.today.clear_title"))} onClick={(e) => !movedUnder(e) && send({ cmd: "archive_today", keep: clearKeeps })}><span>{t("common.clear")}</span></button>}
          </div>

          <div
            className="min-h-[72px]"
            onDragOver={(e) => dragging()?.kind === "tab" && e.preventDefault()}
            onDrop={(e) => { if ((e.target as HTMLElement).closest(".row")) return; e.preventDefault(); dropToday(space.today.length); endDrag(); }}
          >
            {!newTabsAtBottom && newTabRow}
            {looseSplit && <SplitRow ctx={ctx} split={looseSplit} />}
            {space.today.map((t, i) => {
              // A split's row stays while one of its pages is not hidden.
              const place = trees.get(t.id);
              const split = splitAt.get(t.id);
              if (split ? splitIds(split).every((id) => trees.get(id)?.hidden) : place?.hidden) return null;
              // Dropped below a collapsed tab, or on a row left in its
              // branch, a tab goes after that branch, not into it.
              const past = t.collapsed ? place?.branch ?? 0 : 0;
              const fold = place?.pastFold;
              return <TabRow key={t.id} ctx={ctx} tab={t} section="today" index={i} onDropAt={(at) => dropToday(fold ?? (at > i ? at + past : at))} />;
            })}
            {newTabsAtBottom && newTabRow}
            {deviceTabs.map((t) => <DeviceTabRow key={t.id} tab={t} />)}
          </div>
        </div>
      </div>

      <CaptureToast />
      {edgeBox}

      {/* Footer: the library button left, spaces centred, new right; the slim sidebar stacks them, with only the space in front */}
      <div className="footer flex h-12 shrink-0 items-center gap-1 px-2">
        <LibraryButton opens={state.settings.library_opens} keys={state.keys} onOpen={setPanel} menu={slimView ? openMenu : undefined} />
        <SpaceSwitcher spaces={state.sidebar.spaces} current={space.id} privateSpace={state.private_space} onMenu={spaceMenu} style={state.settings.appearance.space_switcher} slim={slimView} />
        <button
          className="ib lg plus-btn"
          aria-label={newMenu ? t("sidebar.new_menu.close") : t("sidebar.new_menu.open")}
          aria-expanded={newMenu}
          data-open={newMenu || undefined}
          onMouseDown={(e) => newMenu && e.stopPropagation()}
          onClick={(e) => {
            if (!slimView) return setNewMenu((o) => !o);
            const r = e.currentTarget.getBoundingClientRect();
            openMenu(r.left, r.top, newGroups.flatMap((group, i) => [
              ...(i > 0 ? [SEPARATOR] : []),
              ...group.map(({ label, Icon, shortcut, disabled, run }) => ({ label, icon: <Icon width={16} height={16} />, hint: shortcut || undefined, disabled, onClick: run })),
            ]));
          }}
        >
          <Plus width={18} height={18} />
        </button>
      </div>
      {newMenu && <NewMenu onClose={closeNewMenu} groups={newGroups} />}

      {menu && <ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => setMenu(null)} takeFocus />}
      {iconPicker && (
        <IconPicker
          at={iconPicker}
          current={iconPicker.current}
          allowDefault={iconPicker.allowDefault}
          onPick={(g) => { iconPicker.onPick(g); setIconPicker(null); }}
          onClose={() => setIconPicker(null)}
        />
      )}
    </div>
  );
}

/** In the peek's row, after its title: the profile the peek runs in, when it is not the active space's (`otherProfile`). */
export function PeekProfile({ state }: { state: UiState }) {
  const profile = state.peek && otherProfile(state, state.active_space, state.peek);
  return profile ? <ProfileBadge profiles={state.sidebar.profiles} profile={profile} title={(name) => t("sidebar.tab_row.other_profile", { name })} /> : null;
}

/**
 * Close, minimize and full screen on macOS, drawn like the window's own
 * buttons where those are out of reach: in the floating sidebar, as the pages
 * cover them while it is out; in the floating top bar, whose window has none
 * (`TopBar.tsx`); and docked in full screen, where macOS keeps them in the
 * menu bar's strip (`hide` is null: nothing to hide). Docked they stand
 * exactly where the system's do, which take turns with them. A window in
 * full screen does not minimize.
 */
export function WindowButtons({ fullscreen, hide = () => send({ cmd: "float_sidebar", show: false }) }: { fullscreen: boolean; hide?: (() => void) | null }) {
  // The floating sidebar (or top bar, `hide`) must not stay out over a window that left or changed size.
  const act = (cmd: "window_minimize" | "window_fullscreen") => {
    hide?.();
    send({ cmd });
  };
  const fullScreen = fullscreen ? t("sidebar.window.exit_full_screen") : t("sidebar.window.full_screen");
  return (
    <div className="window-buttons no-drag" data-docked={hide === null || undefined}>
      <button data-kind="close" onClick={() => send({ cmd: "window_close" })} title={t("common.close")} aria-label={t("common.close")}>
        <svg viewBox="0 0 12 12"><path d="M3.6 3.6l4.8 4.8M8.4 3.6l-4.8 4.8" /></svg>
      </button>
      <button data-kind="minimize" disabled={fullscreen} onClick={() => act("window_minimize")} title={t("sidebar.window.minimize")} aria-label={t("sidebar.window.minimize")}>
        <svg viewBox="0 0 12 12"><path d="M2.8 6h6.4" /></svg>
      </button>
      <button data-kind="fullscreen" onClick={() => act("window_fullscreen")} title={fullScreen} aria-label={fullScreen}>
        <svg viewBox="0 0 12 12"><path className="fill" d={fullscreen ? "M5.6 5.6H2L5.6 2zM6.4 6.4H10L6.4 10z" : "M3.4 3.4h3.6L3.4 7zM8.6 8.6H5L8.6 5z"} /></svg>
      </button>
    </div>
  );
}

/**
 * Floating sidebar only: hide shortly after the pointer leaves (it may come
 * right back), report each appearance so the slide-in plays again, and
 * whether it slides out now.
 */
function useFloatLifecycle(): { shownAt: number; leaving: boolean } {
  const [shownAt, setShownAt] = useState(0);
  // The sidebar is made anew at each appearance (`key`); its lists stay scrolled to where they were.
  const scrolled = useRef(0);
  const again = () => {
    scrolled.current = document.querySelector(FLOAT_LISTS)?.scrollTop ?? 0;
    setShownAt(Date.now());
  };
  useLayoutEffect(() => {
    const lists = document.querySelector(FLOAT_LISTS);
    if (lists) lists.scrollTop = scrolled.current;
  }, [shownAt]);
  const leaving = useFloatLeaving(FLOAT, again, () => void send({ cmd: "float_sidebar", show: true }));
  useEffect(() => {
    if (!FLOAT) return;
    let timer: number | undefined;
    const root = document.documentElement;
    const enter = () => window.clearTimeout(timer);
    // One timer at most: a second leave without an enter must not leave one behind that hides the sidebar under the pointer.
    const leave = () => {
      enter();
      timer = window.setTimeout(() => send({ cmd: "float_sidebar", show: false }), 280);
    };
    root.addEventListener("mouseleave", leave);
    root.addEventListener("mouseenter", enter);
    return () => {
      root.removeEventListener("mouseleave", leave);
      root.removeEventListener("mouseenter", enter);
    };
  }, []);
  return { shownAt, leaving };
}
