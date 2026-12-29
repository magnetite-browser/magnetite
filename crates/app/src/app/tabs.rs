//! Tabs: opening, showing, closing and moving them, and the minute tick
//! that unloads and archives.

use magnetite_core::sidebar::Section;
use magnetite_core::{Id, SidebarNode};
use magnetite_engine::{ContentId, Engine, MemoryPressure, OpenedBy, Side, WindowId, host_of};

use crate::state::{AppState, NewTabLinks, ShowIn, TabOrder, folder_in_tree_mut, now};
use crate::{lock, trace, url_policy};

use super::{DOWNLOADS_URL, MagnetiteApp, WELCOME_URL, global};

/// How many tabs load at the same time at start (`load_pinned`): all at
/// once keeps every core busy and heats a laptop up.
const START_LOADS_AT_ONCE: usize = 3;

/// The tabs loading at start: those still waiting, and the pages loading now.
#[derive(Default)]
pub(super) struct StartLoads {
    /// This start loads them (`load_pinned_at_start` as saved when the app
    /// started): a sync that arrives before the sidebar is ready does not
    /// load pages nobody asked for this time.
    on: bool,
    waiting: std::collections::VecDeque<String>,
    loading: Vec<ContentId>,
}

impl StartLoads {
    pub(super) fn new(on: bool) -> Self {
        Self {
            on,
            ..Self::default()
        }
    }
}

/// The list of the tabs `Ctrl+Tab` goes through (`Switcher.tsx`).
const SWITCHER_URL: &str = "magnetite://ui/switcher";
/// Its width and the height of one of its rows, in points at the normal
/// text size (`.switcher .result`).
const SWITCHER_WIDTH: f64 = 440.0;
const SWITCHER_ROW: f64 = 40.0;
/// How long the modifier is held before the list shows.
const SWITCHER_DELAY_MS: i64 = 150;
/// How often a round looks whether the modifier is still held.
const SWITCHER_WATCH_MS: i64 = 30;

/// What `end_tab` does with a tab.
#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    /// `close_tab`: a Today tab goes to the archive, a pinned tab or a
    /// favorite is unloaded and stays.
    Close,
    /// `unload_tab`: the page is unloaded and the tab keeps its row (one in
    /// a split leaves it, as a pinned tab does when closed), and "Keep
    /// active" ends.
    Unload,
    /// `remove_pinned` or `remove_favorite`.
    Remove,
}

/// Drag and drop: put tab `id` at `index` of `section` (of space
/// `space_id`); `folder` places it inside a pinned folder of that space.
/// Where `move_tab` puts a tab.
#[derive(Clone, Copy)]
pub(super) struct Destination<'a> {
    pub(super) space: &'a str,
    pub(super) section: Section,
    pub(super) index: usize,
    /// A folder of the pinned tabs.
    pub(super) folder: Option<&'a str>,
    /// For the favorites: the profile whose list takes the tab (default: the
    /// profile the tab runs in).
    pub(super) profile: Option<&'a str>,
}

/// Put the tabs `ids` at `to`, one after the other in their order; the
/// index counts the list without them.
pub(super) fn move_tabs(s: &mut AppState, ids: &[String], to: &Destination) {
    if let [id] = ids {
        return move_tab(s, id, to);
    }
    // First all to the end of the list: one still standing above the place
    // would shift it.
    let end = Destination {
        index: usize::MAX,
        ..*to
    };
    for id in ids {
        move_tab(s, id, &end);
    }
    for (i, id) in ids.iter().enumerate() {
        let index = to.index.saturating_add(i);
        move_tab(s, id, &Destination { index, ..*to });
    }
}

/// Make `change`, which moves the tabs `ids`, and take away the pages of
/// those it put into another profile: they must load again there, not go
/// on with the cookies of the profile they left. Returns what `change`
/// returned and those pages, for `MagnetiteApp::show_moved`.
pub(super) fn moving<T>(
    s: &mut AppState,
    ids: &[Id],
    change: impl FnOnce(&mut AppState) -> T,
) -> (T, Vec<ContentId>) {
    let contexts = |s: &AppState| -> Vec<_> {
        (ids.iter())
            .map(|id| s.context(s.profile_for_tab(id).as_deref()).map(|c| c.id))
            .collect()
    };
    let before = contexts(s);
    let changed = change(s);
    let after = contexts(s);
    let stale = (ids.iter().zip(before.iter().zip(&after)))
        .filter(|(_, (before, after))| before != after)
        .filter_map(|(id, _)| s.detach_content(id))
        .collect();
    (changed, stale)
}

/// A `Destination` that owns its names, worked out before the state is
/// changed.
struct Spot {
    space: Id,
    section: Section,
    index: usize,
    folder: Option<Id>,
}

impl Spot {
    fn destination(&self) -> Destination<'_> {
        Destination {
            space: &self.space,
            section: self.section,
            index: self.index,
            folder: self.folder.as_deref(),
            profile: None,
        }
    }
}

/// Where tab `id`, which an extension just opened with the new tabs of Today,
/// goes as the extension asked (`chrome.tabs.create`'s `index` and
/// `pinned`): right before or after the row of tab `next_to`, when that row
/// is in the list the tab is to be in, of the same space: Today, or the
/// pinned tabs (in any folder but a smart one). Else a pinned tab goes to
/// the top of the pinned tabs, as a tab pinned by hand does, and one not
/// pinned stays where it is (None). The private space has only Today tabs.
fn extension_tab_spot(
    s: &AppState,
    id: &str,
    next_to: Option<(&str, Side)>,
    pinned: bool,
) -> Option<Spot> {
    let (Some(sp), _) = s.find_tab(id)? else {
        return None;
    };
    let pinned = pinned && !s.is_private_space(&sp.id);
    let beside = next_to
        .and_then(|(tab, side)| Some((s.row_of(sp, tab)?, side)))
        .filter(|(row, _)| row != id);
    let after = |side: Side| usize::from(side == Side::After);
    if pinned {
        let (folder, index) = beside
            .and_then(|(row, side)| {
                let (folder, at) = pinned_position(&sp.pinned, &row, None)?;
                Some((folder, at + after(side)))
            })
            .unwrap_or((None, 0));
        return Some(Spot {
            space: sp.id.clone(),
            section: Section::Pinned,
            index,
            folder,
        });
    }
    let (row, side) = beside?;
    let today: Vec<&str> = (sp.today.iter())
        .map(|t| t.id.as_str())
        .filter(|t| *t != id)
        .collect();
    let mut index = today.iter().position(|t| *t == row)? + after(side);
    // A split's other pages, which show no row, stay with its row.
    if side == Side::After
        && let Some(split) = s.splits.iter().find(|t| t.contains(&row))
    {
        while today
            .get(index)
            .is_some_and(|t| split.contains(&(*t).to_string()))
        {
            index += 1;
        }
    }
    Some(Spot {
        space: sp.id.clone(),
        section: Section::Today,
        index,
        folder: None,
    })
}

/// Move tab `id` right before or after the row of tab `beside`, as an
/// extension asks (`chrome.tabs.move`). A favorite stays among the
/// favorites and a pinned tab among the pinned tabs of its space (in any
/// folder but a smart one), as Chrome keeps a pinned tab among the pinned
/// ones; a Today tab goes to the Today tabs of `beside`'s space. Beside that
/// row when it is in the same list; else at the end of the list nearer to
/// it. A page of a split view stays with the split.
fn move_beside(s: &mut AppState, id: &str, beside: &str, side: Side) {
    let place = |tab: &str| s.sidebar.all_tabs().position(|t| t.id == tab);
    let (Some(at), Some(near)) = (place(id), place(beside)) else {
        return;
    };
    if id == beside || s.splits.iter().any(|t| t.contains(&id.to_string())) {
        return;
    }
    let to_end = near > at;
    let after = usize::from(side == Side::After);
    if s.is_favorite(id) {
        let favorites = &mut s.sidebar.favorites;
        let Some(from) = favorites.iter().position(|f| f.tab.id == id) else {
            return;
        };
        let favorite = favorites.remove(from);
        let to = match favorites.iter().position(|f| f.tab.id == beside) {
            Some(b) => b + after,
            None if to_end => favorites.len(),
            None => 0,
        };
        favorites.insert(to, favorite);
        return;
    }
    let Some((Some(own), _)) = s.find_tab(id) else {
        return;
    };
    let spot = if s.is_pinned_tab(id) {
        let row = s.row_of(own, beside).filter(|row| row != id);
        // Counted without the tab, which leaves its place first.
        let mut pinned = own.pinned.clone();
        magnetite_core::sidebar::remove_from_tree(&mut pinned, id);
        let (folder, index) = (row.as_deref())
            .and_then(|row| pinned_position(&pinned, row, None))
            .map_or_else(
                || (None, if to_end { pinned.len() } else { 0 }),
                |(folder, b)| (folder, b + after),
            );
        Spot {
            space: own.id.clone(),
            section: Section::Pinned,
            index,
            folder,
        }
    } else {
        let sp = match s.find_tab(beside) {
            Some((Some(sp), _)) => sp,
            _ => own,
        };
        let row = s.row_of(sp, beside).filter(|row| row != id);
        let today: Vec<&str> = (sp.today.iter())
            .map(|t| t.id.as_str())
            .filter(|t| *t != id)
            .collect();
        let index = match row.and_then(|row| today.iter().position(|t| *t == row)) {
            Some(b) if side == Side::Before => b,
            Some(b) => {
                // A split's other pages, which show no row, stay with its row.
                let split = s.splits.iter().find(|t| t.contains(&today[b].to_string()));
                let with_row = |t: &&&str| split.is_some_and(|x| x.contains(&(**t).to_string()));
                b + 1 + today[b + 1..].iter().take_while(with_row).count()
            }
            None if to_end && sp.id == own.id => today.len(),
            None => 0,
        };
        Spot {
            space: sp.id.clone(),
            section: Section::Today,
            index,
            folder: None,
        }
    };
    // The page keeps its profile, which the extension's window is of: in a
    // space of another one it gets it as its own, where a move by hand
    // would give it the space's. One of its own that is gone stays.
    let profile = s.profile_for_tab(id);
    move_tab(s, id, &spot.destination());
    if let Some(p) = profile.filter(|p| s.profile_for_tab(id).as_ref() != Some(p))
        && let Some(t) = s.find_tab_mut(id).filter(|t| t.profile_id.is_none())
    {
        t.profile_id = Some(p);
    }
}

/// The folder holding tab `tab` itself in a pinned tree (`folder`, none at
/// the top level) and its place in that list. A smart folder's tabs are
/// not looked at: it fills itself.
fn pinned_position(
    nodes: &[SidebarNode],
    tab: &str,
    folder: Option<&str>,
) -> Option<(Option<Id>, usize)> {
    if let Some(at) = (nodes.iter()).position(|n| matches!(n, SidebarNode::Tab(t) if t.id == tab)) {
        return Some((folder.map(str::to_owned), at));
    }
    nodes.iter().find_map(|n| match n {
        SidebarNode::Folder(f) if f.smart.is_none() => {
            pinned_position(&f.children, tab, Some(&f.id))
        }
        SidebarNode::Folder(_) | SidebarNode::Tab(_) => None,
    })
}

pub(super) fn move_tab(s: &mut AppState, id: &str, to: &Destination) {
    let Destination {
        space: space_id,
        section,
        index,
        folder,
        ..
    } = *to;
    // Worked out before the tab is taken out: a destination that is not
    // there must not lose the tab.
    let list = match section {
        // A favorite runs in its list's profile: an isolated tab stays a tab.
        Section::Favorites if s.isolated_profile(id).is_some() => return,
        Section::Favorites => {
            let exists = |p: &str| s.sidebar.profiles.iter().any(|x| x.id == p);
            let profile = (to.profile.map(str::to_owned))
                .filter(|p| exists(p))
                .or_else(|| s.profile_for_tab(id))
                .unwrap_or_else(|| s.default_profile_id());
            Some(profile)
        }
        Section::Pinned | Section::Today if s.space(space_id).is_none() => return,
        Section::Pinned | Section::Today => None,
    };
    // Nothing moves into the private space or out of it, and inside it
    // there are only Today tabs: a tab kept elsewhere would outlive it.
    let from = s
        .find_tab(id)
        .and_then(|(sp, _)| sp.map(|sp| sp.id.clone()));
    let private = |space: Option<&str>| space.is_some_and(|sp| s.is_private_space(sp));
    let to_private = section != Section::Favorites && private(Some(space_id));
    if private(from.as_deref()) != to_private || (to_private && section != Section::Today) {
        return;
    }
    // A private favorite that becomes a Today tab stays private: it keeps
    // its profile, so it is neither saved nor archived.
    let keeps_private = section == Section::Today && s.is_favorite(id) && s.is_private_tab(id);
    let private_profile = keeps_private.then(|| s.profile_for_tab(id)).flatten();
    // Whether its page runs in a private profile now, and where it is at
    // home: read before the move, which takes a Today tab's home away.
    let runs_private = |s: &AppState| {
        let profile = s.profile_for_tab(id);
        (s.sidebar.profiles.iter()).any(|p| Some(&p.id) == profile.as_ref() && p.ephemeral)
    };
    let was_private = runs_private(s);
    let home = s.find_tab(id).and_then(|(_, t)| t.home_url.clone());
    let Some((mut tab, _)) = s.take_tab(id) else {
        return;
    };
    // Only a favorite is for some spaces and not others.
    if section != Section::Favorites {
        tab.only_in.clear();
    }
    match section {
        Section::Favorites => {
            tab.home_url.get_or_insert_with(|| tab.url.clone());
            // A favorite runs in the profile of its list.
            tab.profile_id = None;
            let profile_id = list.unwrap_or_default();
            // Its place is one among the favorites of all profiles. `index`
            // counts the favorites this space shows: those of other spaces
            // only are not among the tiles the tab was dropped on. Past the
            // last of them: behind it.
            let favorites = &s.sidebar.favorites;
            let shown: Vec<usize> = (favorites.iter().enumerate())
                .filter(|(_, f)| s.sidebar.favorite_shows(&f.tab, space_id))
                .map(|(at, _)| at)
                .collect();
            let to = match shown.get(index) {
                Some(at) => *at,
                None => shown.last().map_or(favorites.len(), |last| last + 1),
            };
            let favorite = magnetite_core::Favorite { profile_id, tab };
            s.sidebar.favorites.insert(to, favorite);
        }
        Section::Pinned => {
            tab.home_url.get_or_insert_with(|| tab.url.clone());
            let Some(sp) = s.space_mut(space_id) else {
                return;
            };
            let node = magnetite_core::SidebarNode::Tab(tab);
            if let Some(f) = folder.and_then(|fid| folder_in_tree_mut(&mut sp.pinned, fid)) {
                let i = index.min(f.children.len());
                f.children.insert(i, node);
            } else {
                let i = index.min(sp.pinned.len());
                sp.pinned.insert(i, node);
            }
        }
        Section::Today => {
            // From Pinned or the favorites: its time in Today starts now, or
            // the minute tick would archive it for the hours before.
            if tab.home_url.take().is_some() {
                tab.last_active_at = Some(now());
            }
            // Only favorites and pinned tabs open as web panels.
            tab.end_panel();
            // One of its own (a profile that is gone, which counts as
            // private) stays.
            if tab.profile_id.is_none() {
                tab.profile_id = private_profile;
            }
            // Dropped inside a branch of a tree, it joins that branch.
            if let Some(sp) = s.space_mut(space_id) {
                let i = index.min(sp.today.len());
                sp.today.insert(i, tab);
                crate::state::join_level_at(&mut sp.today, i);
            }
        }
    }
    // A private tab that lands where it is no longer private goes back to
    // its home page, named after its site: where it went is private
    // browsing, not to be saved. Its page loads again there (`moving`).
    if was_private
        && !runs_private(s)
        && let Some(home) = home
        && let Some(tab) = s.find_tab_mut(id)
    {
        if !tab.custom_title {
            let host = url::Url::parse(&home).ok().and_then(|u| {
                u.host_str()
                    .map(|h| h.trim_start_matches("www.").to_owned())
            });
            tab.title = host.unwrap_or_else(|| home.clone());
        }
        tab.url = home;
    }
    // A list that got its first favorite takes its place; one that lost its
    // last is gone.
    s.normalise_favorites();
}

impl MagnetiteApp {
    /// Make `tab_id` the active tab of its space (switching spaces if needed),
    /// creating its content window on first use.
    pub(super) fn activate_tab(&self, engine: &Engine, tab_id: &str) {
        self.activate_tab_with(engine, tab_id, false);
    }

    /// The user chose `tab_id` (its row, `Cmd+1`…, `Ctrl+Tab`): as
    /// `activate_tab`, and if another window shows that tab alone, it gets
    /// this window's tab in exchange (`AppState::swap_front`). Tabs shown
    /// for other reasons (a close, a space switch, an extension) only move.
    pub(super) fn choose_tab(&self, engine: &Engine, tab_id: &str) {
        self.activate_tab_with(engine, tab_id, true);
    }

    fn activate_tab_with(&self, engine: &Engine, tab_id: &str, swap: bool) {
        // A favorite that opens as a web panel never takes the page area.
        if self.with_state(|s| s.is_web_panel(tab_id)) {
            self.open_web_panel(engine, tab_id);
            return;
        }
        let space_id = self.with_state(|s| {
            let (space, _) = s.find_tab(tab_id)?;
            Some(space.map_or_else(|| s.active_space.clone(), |sp| sp.id.clone()))
        });
        let Some(space_id) = space_id else {
            trace(|| format!("activate_tab {tab_id}: not found"));
            return;
        };
        self.go_to_window_for(engine, &space_id);
        let left = self.with_state(|s| s.take_private_space(&space_id));
        // Only a page that can move as it is and that window can show at
        // once: it would load again and lose what it had, or take the user
        // to another desktop.
        let hands_over = || {
            let front = self.with_state(|s| s.visible_panes().into_iter().next());
            let alone = self.with_state(|s| {
                s.peek().is_none() && !s.phones.iter().any(|p| Some(&p.tab) == front.as_ref())
            });
            (front.and_then(|t| self.content_of(&t)))
                .zip(self.content_of(tab_id))
                .is_some_and(|(page, other)| engine.can_hand_over(page, other, alone))
        };
        let swapped = (swap && hands_over())
            .then(|| self.with_state(|s| s.swap_front(tab_id)))
            .flatten();

        let switching = self.with_state(|s| {
            // A tab of the hidden private space is gone to only by the
            // user's own doing (a private mini window kept as a tab), which
            // shows the space again.
            if s.is_hidden_space(&space_id) {
                s.private_hidden = false;
            }
            s.active_space.clone_from(&space_id);
            s.active_tab.insert(space_id, tab_id.to_string());
            s.note_tab_use(tab_id);
            if let Some(t) = s.find_tab_mut(tab_id) {
                t.last_active_at = Some(now());
                t.unread = false;
            }
            // Chosen some other way while Ctrl is held: the round is over.
            s.switcher.take().is_some()
        });
        if switching {
            engine.close_overlay();
        }
        // `present` passes the new state on.
        self.tab_chosen(engine);
        self.present_with(engine, swapped);
        self.show_space_again(engine, left);
    }

    /// Go to the window that may show space `space` (`window_for_space`),
    /// brought to the front, unless it is the current one: with the private
    /// space in a window of its own, that space shows only there and every
    /// other one only in another window, a new one if there is none.
    fn go_to_window_for(&self, engine: &Engine, space: &str) {
        match self.with_state(|s| s.window_for_space(space)) {
            ShowIn::Here => {}
            ShowIn::Window(win) => {
                engine.enter(win);
                // Hidden with the private space (`hide_private_space`).
                engine.show_frame();
                engine.activate_frame();
            }
            ShowIn::NewWindow => self.new_window(engine),
        }
    }

    /// Window `win`, if any, shows the space now in front of it: the
    /// private space left it, for another window or for good.
    fn show_space_again(&self, engine: &Engine, win: Option<magnetite_engine::WindowId>) {
        let show = || {
            let space = self.with_state(|s| s.active_space.clone());
            self.activate_space(engine, &space);
        };
        if let Some(win) = win {
            engine.in_window(win, show);
        }
    }

    /// One press of `Ctrl+Tab` or `Ctrl+Shift+Tab` in the order Settings
    /// say. By last use the first press begins a round, which lasts while
    /// the modifier is held (`watch_tab_switch`): the tab changes when it
    /// is let go, and a round longer than `SWITCHER_DELAY_MS` shows its
    /// list.
    pub(super) fn cycle_tab(&self, engine: &Engine, forward: bool) {
        if self.with_state(|s| s.settings.tab_order) == TabOrder::Sidebar {
            if let Some(t) = self.with_state(|s| s.cycle_tab(forward)) {
                self.choose_tab(engine, &t);
            }
            return;
        }
        // The round a first press began, if this was one.
        let began = self.with_state(|s| {
            let began = s.switcher.is_none();
            if !s.switch_tab(forward) {
                return None;
            }
            let round = s.switcher.as_ref()?.round;
            Some(began.then_some(round))
        });
        match began {
            Some(Some(round)) => {
                Self::watch_tab_switch();
                // A quick press and release just switches, without the list:
                // it shows only if this round is still on after the delay.
                Engine::post_delayed(
                    Box::new(move || {
                        let Some(app) = global() else { return };
                        let size = app.with_state(|s| {
                            let on = s.switcher.as_ref().filter(|r| r.round == round)?;
                            // The page zooms with the text size; so must its window.
                            let scale =
                                f64::from(s.settings.appearance.clone().clamped().text_scale)
                                    / 100.0;
                            let rows = f64::from(u32::try_from(on.tabs.len()).unwrap_or(1));
                            let points = |n: f64| (n * scale).ceil();
                            Some((points(SWITCHER_WIDTH), points(SWITCHER_ROW * rows + 12.0)))
                        });
                        if let Some((width, height)) = size {
                            #[allow(clippy::cast_possible_truncation)] // a few hundred points
                            Engine::global().open_panel(SWITCHER_URL, width as i32, height as i32);
                        }
                    }),
                    SWITCHER_DELAY_MS,
                );
            }
            // The list follows the round.
            Some(None) => self.show_state(engine),
            None => {}
        }
    }

    /// Look every `SWITCHER_WATCH_MS` whether Ctrl (the modifiers of the
    /// shortcut's keys, should the user have changed them) is still held,
    /// and end the round of `Ctrl+Tab` once it is not. For keys without
    /// a modifier the round ends at once: every press switches to the tab
    /// used before.
    fn watch_tab_switch() {
        Engine::post_delayed(
            Box::new(|| {
                let Some(app) = global() else { return };
                let engine = Engine::global();
                if app.with_state(|s| s.switcher.is_none()) {
                    return;
                }
                if engine.tab_switch_keys_held() == Some(true) {
                    Self::watch_tab_switch();
                } else {
                    app.end_tab_switch(engine);
                }
            }),
            SWITCHER_WATCH_MS,
        );
    }

    /// Ctrl was let go: the tab the round of `Ctrl+Tab` stands on is chosen.
    fn end_tab_switch(&self, engine: &Engine) {
        let Some(chosen) = self.with_state(|s| s.switcher.is_some().then(|| s.end_tab_switch()))
        else {
            return;
        };
        engine.close_overlay();
        if let Some(tab) = chosen {
            self.choose_tab(engine, &tab);
        }
    }

    /// Make the content windows match the state: the current window shows
    /// its panes and their peek, and a window that showed one of them until
    /// now (a tab is on screen in one window at most) shows what it has
    /// left.
    pub(super) fn present(&self, engine: &Engine) {
        self.present_with(engine, None);
    }

    /// `present`, with window `swapped` too, which got the current
    /// window's tab in exchange (`AppState::swap_front`).
    fn present_with(&self, engine: &Engine, swapped: Option<WindowId>) {
        self.dev_drop_stale_phones(engine);
        let before = self.on_screen();
        let mut robbed = self.with_state(AppState::claim_panes);
        robbed.extend(swapped);
        // The current window first: a page that moves leaves the other
        // window by being shown here.
        self.present_window(engine);
        for win in robbed {
            engine.in_window_aside(win, || self.present_window(engine));
        }
        let shown = self.on_screen();
        // A page that leaves the screen was in use until now: its unload and
        // auto-archive periods start here, not when it was selected.
        let left: Vec<ContentId> = (before.iter())
            .filter(|c| !shown.contains(c))
            .copied()
            .collect();
        if !left.is_empty() {
            self.with_state(|s| {
                let now = now();
                for c in left {
                    if let Some(id) = s.content_to_tab.get(&c).cloned()
                        && let Some(t) = s.find_tab_mut(&id)
                    {
                        t.last_active_at = Some(now);
                    }
                }
            });
        }
        self.follow_pictures(engine, &before, &shown);
        // A capture never moves to another tab: drop it if its page left the screen.
        let stale = {
            let state = lock(&self.capture);
            state
                .session
                .as_ref()
                .is_some_and(|(c, _)| !shown.contains(c))
        };
        if stale {
            engine.close_overlay();
            lock(&self.capture).session = None;
        }
        self.push_state(engine);
    }

    /// The page window of tab `tab_id` for the current window, made if the
    /// tab has none.
    pub(super) fn page_of(&self, engine: &Engine, tab_id: &str) -> ContentId {
        let win = engine.current_window();
        // A page in another window comes over as it is where the engine
        // can move it; elsewhere it is closed there and made again here.
        let kept = self.content_of(tab_id).filter(|c| {
            let movable = engine.content_window(*c) == win || engine.can_move_pages();
            if !movable {
                self.with_state(|s| s.detach_content(tab_id));
                engine.close_content(*c);
            }
            movable
        });
        if let Some(c) = kept {
            return c;
        }
        let (url, home, profile) = self.with_state(|s| {
            let (url, home) = s
                .find_tab(tab_id)
                .map(|(_, t)| (t.url.clone(), t.home_url.clone()))
                .unwrap_or_default();
            // Magnetite's own pages are served by the default context only.
            let profile = if url.starts_with("magnetite://") {
                None
            } else {
                s.context(s.profile_for_tab(tab_id).as_deref())
            };
            (url, home, profile)
        });
        // The other pages have their places first: an extension hears of
        // this one among them.
        self.tell_tab_order(engine);
        let place = self.with_state(|s| s.tab_place(tab_id));
        let c = match place {
            Some(place) => engine.create_tab_content(&url, profile.as_ref(), place),
            None => engine.create_content(&url, profile.as_ref()),
        };
        self.with_state(|s| {
            s.content_to_tab.insert(c, tab_id.to_string());
            let rt = s.runtime.entry(tab_id.to_string()).or_default();
            rt.content = Some(c);
            rt.loaded = true;
        });
        engine.set_content_lock(c, home.as_deref().and_then(host_of));
        c
    }

    /// The current window's part of `present`: create windows for its
    /// panes, lay them out, show the peek over them, hide its other pages
    /// (the peeks of tabs not in front among them).
    fn present_window(&self, engine: &Engine) {
        let win = engine.current_window();
        let panes = self.with_state(|s| s.visible_panes());
        let mut contents = Vec::new();
        for tab_id in &panes {
            contents.push(self.page_of(engine, tab_id));
        }
        // The pages of the other windows are theirs to show or hide, and
        // the web panel stays over whatever is shown.
        let over = engine.web_panel_content();
        // The phone of a responsive split shows with its tab.
        let phones: Vec<ContentId> = self.with_state(|s| {
            (s.phones.iter())
                .filter(|p| panes.contains(&p.tab))
                .map(|p| p.page.content)
                .collect()
        });
        let peek = self.with_state(|s| s.peek().map(|p| p.content));
        let others: Vec<ContentId> = self.with_state(|s| {
            s.runtime
                .values()
                .filter_map(|r| r.content)
                .chain(s.phones.iter().map(|p| p.page.content))
                .chain(s.peeks.values().map(|p| p.content))
                .filter(|c| !contents.contains(c) && !phones.contains(c) && Some(*c) != over)
                .filter(|c| Some(*c) != peek)
                .filter(|c| engine.content_window(*c) == win)
                .collect()
        });
        for c in others {
            engine.hide_content(c);
        }
        match (
            self.split_on_screen(engine, &panes, &contents),
            contents.as_slice(),
        ) {
            (_, []) => {}
            (Some((tree, focus)), _) => engine.show_split(&tree, focus),
            (None, [one, ..]) => engine.show_content(*one),
        }
        // Showing the panes raised a peek already there; one that was
        // waiting with its tab comes back.
        if let Some(c) = peek.filter(|c| engine.peek_content() != Some(*c)) {
            engine.show_peek(c);
        }
        contents.extend(phones);
        lock(&self.visible).insert(win, contents);
    }

    /// Pop-out: a video playing in a tab that just got hidden goes
    /// picture-in-picture; coming back to its tab ends picture-in-picture.
    /// `previous` and `shown` are the pages on screen before and now, in
    /// any window: a page that moves to another window stays on screen.
    pub(super) fn follow_pictures(
        &self,
        engine: &Engine,
        previous: &[ContentId],
        shown: &[ContentId],
    ) {
        let (auto_pip, media) = self.with_state(|s| {
            let media: std::collections::HashMap<ContentId, magnetite_engine::MediaState> = s
                .content_to_tab
                .iter()
                .filter_map(|(c, t)| Some((*c, s.runtime.get(t)?.media.clone()?)))
                .collect();
            (s.settings.auto_pip, media)
        });
        for c in previous.iter().filter(|c| !shown.contains(c)) {
            if auto_pip && media.get(c).is_some_and(|m| m.playing && m.video && !m.pip) {
                engine.content_picture_in_picture(*c, true);
            }
        }
        for c in shown.iter().filter(|c| !previous.contains(c)) {
            if media.get(c).is_some_and(|m| m.pip) {
                engine.content_picture_in_picture(*c, false);
            }
        }
    }

    pub(super) fn activate_space(&self, engine: &Engine, space_id: &str) {
        self.go_to_window_for(engine, space_id);
        let left = self.with_state(|s| s.take_private_space(space_id));
        let switched = self.with_state(|s| {
            // A stale id (a space just deleted or replaced by sync) changes
            // nothing: the active space must always exist.
            s.space(space_id)?;
            let target = s.tab_for_space(space_id);
            // Nothing to show: a remembered tab that lives elsewhere now
            // must not show here either.
            if target.is_none() {
                s.active_tab.remove(space_id);
            }
            // Before activating the tab: a favorite belongs to no space and
            // opens in the active one.
            s.active_space = space_id.to_string();
            Some(target)
        });
        match switched {
            Some(Some(tab)) => self.activate_tab(engine, &tab),
            // No tab to show (`tab_for_space`): every page leaves the
            // screen, the other pages of a split and a peek included (it
            // waits with its tab). A round of `Ctrl+Tab` is over, as when a
            // tab is chosen.
            Some(None) => {
                if self.with_state(|s| s.switcher.take().is_some()) {
                    engine.close_overlay();
                }
                self.present(engine);
            }
            None => {}
        }
        self.show_space_again(engine, left);
    }

    /// Open the private space, or go to it if it is open: in the sidebar
    /// of the current window, or with several windows and "Private space
    /// in its own window" (Settings) in a new window of its own.
    pub(super) fn open_private_space(&self, engine: &Engine) {
        let (open, alone) = self.with_state(|s| {
            let alone = !s.settings.single_window && s.settings.private_window;
            (s.private_space.is_some(), alone)
        });
        if !open && alone {
            self.new_window(engine);
        }
        let id = self.with_state(|s| s.open_private_space(alone));
        self.activate_space(engine, &id);
    }

    /// A link from another app is not private browsing: with the private
    /// space in front, the space beside it comes to the front for it, or
    /// from the private space's window of its own another window does.
    pub(super) fn leave_private_space(&self, engine: &Engine) {
        let (beside, own) = self.with_state(|s| {
            let beside =
                (s.is_private_space(&s.active_space)).then(|| s.lasting_space(&s.active_space));
            (beside, s.private_window() == Some(s.window))
        });
        match beside {
            // That window with whatever it shows.
            Some(space) if own => self.go_to_window_for(engine, &space),
            Some(space) => self.activate_space(engine, &space),
            None => {}
        }
    }

    /// Hide the private space: nothing lists it any more, its pages are
    /// paused and taken back from picture-in-picture, and every window
    /// that showed it shows the space it goes on in. Its window of its own
    /// goes out of sight instead, and another window comes to the front, a
    /// new one if there is none. It stays open; `open_private_space` shows
    /// it again.
    pub(super) fn hide_private_space(&self, engine: &Engine) {
        let others = self.with_state(|s| s.other_windows_in_private_space());
        let own = self.with_state(|s| s.private_window());
        let Some(pages) = self.with_state(AppState::hide_private_space) else {
            return;
        };
        for c in pages {
            engine.content_media(c, magnetite_engine::MediaAction::Pause);
            engine.content_picture_in_picture(c, false);
        }
        if let Some(own) = own {
            if engine.current_window() == own {
                let beside = self.with_state(|s| s.lasting_space(&s.active_space));
                self.go_to_window_for(engine, &beside);
            }
            engine.in_window(own, || engine.hide_window());
            return;
        }
        for win in others {
            self.show_space_again(engine, Some(win));
        }
        self.show_space_again(engine, Some(engine.current_window()));
    }

    /// Close the private space with everything opened from it. Every
    /// window that showed it shows the space it goes on in. Its window of
    /// its own closes too, unless it is the last window: that one goes on
    /// in the space beside it.
    pub(super) fn close_private_space(&self, engine: &Engine) {
        let others = self.with_state(|s| s.other_windows_in_private_space());
        let own = self.with_state(|s| s.private_window());
        for c in self.with_state(AppState::close_private_space) {
            engine.close_content(c);
        }
        let closing = own.filter(|_| engine.windows().len() > 1);
        for win in others.into_iter().filter(|win| Some(*win) != closing) {
            self.show_space_again(engine, Some(win));
        }
        let current = engine.current_window();
        if Some(current) != closing {
            self.show_space_again(engine, Some(current));
        }
        if let Some(own) = closing {
            engine.close_window(own);
        }
    }

    /// Open `url` (typed, or from Magnetite's UI) as a new Today tab (see
    /// `open_url_from`).
    pub(super) fn open_url(&self, engine: &Engine, url: &str, background: bool) -> Option<String> {
        self.open_url_from(engine, url, background, url_policy::Source::User, None)
    }

    /// Open `url` from `source` as a new isolated tab of the space in front
    /// (`AppState::new_isolated_tab`), in front unless `background`. Only a
    /// web page: Magnetite's own run in the default profile. Returns the
    /// tab's id.
    pub(super) fn open_isolated(
        &self,
        engine: &Engine,
        url: &str,
        background: bool,
        source: url_policy::Source,
    ) -> Option<String> {
        self.open_isolated_below(engine, url, background, source, None)
    }

    /// As `open_isolated`, for a link the page of tab `below` opened: the
    /// new tab goes below that one where Settings → Links says so.
    fn open_isolated_below(
        &self,
        engine: &Engine,
        url: &str,
        background: bool,
        source: url_policy::Source,
        below: Option<&str>,
    ) -> Option<String> {
        let url = if source == url_policy::Source::User {
            self.normalise_url(url)
        } else {
            url.trim().to_string()
        };
        let web = url.starts_with("https://") || url.starts_with("http://");
        if !web || !url_policy::allowed(&url, source) {
            trace(|| format!("not opening {source:?} address as an isolated tab"));
            return None;
        }
        let id = self.with_state(|s| {
            let id = s.new_isolated_tab(&url, &url)?;
            if let Some(below) = below {
                s.place_below_opener(&id, below);
            }
            if let Some(t) = s.find_tab_mut(&id) {
                t.unread = background;
            }
            Some(id)
        })?;
        if background {
            self.push_state(engine);
        } else {
            self.activate_tab(engine, &id);
        }
        Some(id)
    }

    /// Open link `url` that page `from` (if a page asked) wants in a new
    /// isolated tab: in front or behind (`background`; `None` as Settings →
    /// Links says for a link opened in a new tab), below the page's tab
    /// where those settings say so, its page loading at once when they say
    /// that. From a page of the private space, or with that in front and no
    /// page, a new tab of the private space instead, isolated as each of
    /// its tabs is. Returns the tab.
    pub(super) fn open_isolated_link(
        &self,
        engine: &Engine,
        url: &str,
        from: Option<ContentId>,
        background: Option<bool>,
    ) -> Option<String> {
        let opens = self.with_state(|s| s.settings.new_tab_links);
        let background = background.unwrap_or(opens != NewTabLinks::Switch);
        let page = from.and_then(|c| engine.content_context(c));
        let (private, below) = self.with_state(|s| {
            let private = match &page {
                Some(context) => s.private_profiles.contains(context),
                None => s.is_private_space(&s.active_space),
            };
            (
                private,
                from.and_then(|c| s.content_to_tab.get(&c).cloned()),
            )
        });
        let source = url_policy::Source::Page;
        let tab = if private {
            self.open_private_space_tab(engine, url, background)
        } else {
            self.open_isolated_below(engine, url, background, source, below.as_deref())
        }?;
        if background && opens == NewTabLinks::Load {
            self.load_out_of_sight(engine, &tab);
        }
        Some(tab)
    }

    /// `url` as a new tab of the private space, if it is open: in front
    /// while that space is, else waiting there. Returns the tab.
    fn open_private_space_tab(
        &self,
        engine: &Engine,
        url: &str,
        background: bool,
    ) -> Option<String> {
        if !url_policy::allowed(url, url_policy::Source::Page) {
            return None;
        }
        let (id, shown) = self.with_state(|s| {
            let space = s.private_space.clone()?;
            let id = s.new_today_tab(&space, url, url);
            let shown = s.active_space == space && !background;
            if let Some(t) = s.find_tab_mut(&id) {
                t.unread = !shown;
            }
            Some((id, shown))
        })?;
        if shown {
            self.activate_tab(engine, &id);
        } else {
            self.push_state(engine);
        }
        Some(id)
    }

    /// Keep the data of isolated tab `id` from now on (`preserve`), or
    /// forget it with the tab: its cookies go to a new isolated profile of
    /// that kind, then its tabs follow and load again there.
    pub(super) fn preserve_isolated(&self, engine: &Engine, id: &str, preserve: bool) {
        let Some(moved) = self.with_state(|s| s.preserve_isolated(id, preserve)) else {
            return;
        };
        let (from, to) = (moved.from.clone(), moved.to.clone());
        engine.copy_cookies(
            &from,
            &to,
            Box::new(move |copied| {
                let Some(app) = super::global() else {
                    return;
                };
                let engine = Engine::global();
                // Not read: the tabs stay where they are, logins and all,
                // rather than move into an empty profile. The new one never
                // joined the profiles; what Chromium made of it goes.
                if copied.is_none() {
                    trace(|| "the isolated tab's cookies could not be read".to_string());
                    app.with_state(|s| s.drop_isolated_move(&moved));
                    if moved.to.ephemeral {
                        engine.forget_contexts(std::slice::from_ref(&moved.to.id));
                    }
                    let text = magnetite_ui::t!("app.notices.isolated_not_moved");
                    app.notice(engine, text);
                    return;
                }
                for c in app.with_state(|s| s.move_isolated(&moved)) {
                    engine.close_content(c);
                }
                // Every window: one of the moved tabs may be on screen in
                // another one than the current.
                app.present(engine);
                for win in engine.windows() {
                    engine.in_window(win, || app.present_window(engine));
                }
                // Saved now (or no longer), and the old profile let go of.
                app.push_state(engine);
            }),
        );
    }

    /// Save tab `id`'s page to the bookmarks of its space, or the active
    /// tab's without `id` ("Add to bookmarks", "Bookmark this page", its
    /// keys). A pinned folder `id` is saved as a bookmark folder with what
    /// it holds, and stays pinned. A notice says what happened, or why
    /// not; returns whether anything was saved.
    pub(super) fn add_bookmark(&self, engine: &Engine, id: Option<String>) -> bool {
        // The space the page was saved to, or why it was not.
        let saved: Result<String, &str> = self.with_state(|s| {
            let not_saved = magnetite_ui::t!("app.notices.bookmark_not_saved");
            let tab = (id.or_else(|| s.active_tab_id().map(str::to_owned))).ok_or(not_saved)?;
            // The private space's bookmarks would go with it.
            if s.in_private_space(&tab) {
                return Err(magnetite_ui::t!("app.notices.bookmark_private"));
            }
            if s.folder_mut(&tab).is_some() {
                let copied = s.pinned_item_to_bookmarks(&tab).ok_or(not_saved)?;
                let space = s.space(&copied.space).ok_or(not_saved)?.title.clone();
                return (copied.added > 0).then_some(space).ok_or(not_saved);
            }
            let bookmark = s.add_bookmark(&tab).ok_or(not_saved)?;
            (s.bookmark(&bookmark).map(|(space, _)| space.title.clone())).ok_or(not_saved)
        });
        let text = match &saved {
            Ok(space) => magnetite_ui::t!("app.notices.bookmark_saved", space = space),
            Err(why) => (*why).to_string(),
        };
        if saved.is_ok() {
            self.push_state(engine);
        }
        self.notice(engine, &text);
        saved.is_ok()
    }

    /// Open bookmark `id` as a new Today tab of the space it belongs to,
    /// which comes to the front first.
    pub(super) fn open_bookmark(&self, engine: &Engine, id: &str, background: bool) {
        let found = self.with_state(|s| {
            let (space, bookmark) = s.bookmark(id)?;
            Some((
                space.id.clone(),
                bookmark.url.clone(),
                s.active_space.clone(),
            ))
        });
        let Some((space, url, active)) = found else {
            return;
        };
        if space != active {
            self.activate_space(engine, &space);
        }
        // A saved address, perhaps from another device: not typed input.
        self.open_url_from(engine, &url, background, url_policy::Source::Stored, None);
    }

    /// Open `url` from `source` as a new Today tab of the active space, in
    /// `context` (profile id, `""` the default) when there is one, so a page
    /// opened from a private or separate profile does not get the space's
    /// cookies; for a link from another app, a favorite's own profile. A private opener's tab goes to the private space
    /// instead, and no other one into it (`open_tab_from`). Addresses the
    /// policy refuses are not opened.
    /// Returns the tab's id; internal pages are singletons and return the
    /// existing tab.
    pub(super) fn open_url_from(
        &self,
        engine: &Engine,
        url: &str,
        background: bool,
        source: url_policy::Source,
        context: Option<&str>,
    ) -> Option<String> {
        self.open_url_below(engine, url, background, source, context, None)
    }

    /// As `open_url_from`, for a tab that the page of tab `below` opened:
    /// the new tab goes below that one where Settings → Links says so
    /// (`AppState::place_below_opener`).
    fn open_url_below(
        &self,
        engine: &Engine,
        url: &str,
        mut background: bool,
        source: url_policy::Source,
        context: Option<&str>,
        below: Option<&str>,
    ) -> Option<String> {
        // Only typed input becomes a search; anything else is taken as given.
        let url = if source == url_policy::Source::User {
            self.normalise_url(url)
        } else {
            url.trim().to_string()
        };
        if !url_policy::allowed(&url, source) {
            trace(|| format!("not opening {source:?} address with this scheme"));
            return None;
        }
        let title = if url.starts_with("magnetite://ui/settings") {
            magnetite_ui::t!("common.settings").to_string()
        } else if url.starts_with(WELCOME_URL) {
            magnetite_ui::t!("app.pages.welcome").to_string()
        } else if url.starts_with(DOWNLOADS_URL) {
            magnetite_ui::t!("app.pages.downloads").to_string()
        } else {
            url.clone()
        };
        // An internal page that is open already, asked for at another place.
        let mut revisit = false;
        let id = self.with_state(|s| {
            // Internal pages are singletons: focus an existing one instead.
            // The part after `#` is a place in the page (a section of
            // Settings), not another page.
            let page = |u: &str| u.split_once('#').map_or(u, |(page, _)| page).to_string();
            if url.starts_with("magnetite://")
                && let Some(existing) = s
                    .active_space()
                    .today
                    .iter()
                    .find(|t| page(&t.url) == page(&url))
                    .map(|t| t.id.clone())
            {
                revisit = s.find_tab(&existing).is_some_and(|(_, t)| t.url != url);
                return Some(existing);
            }
            let opener = context.and_then(|c| s.profile_for_context(c));
            let id = s.open_tab_from(opener.as_deref(), &url, &title)?;
            if let Some(below) = below {
                s.place_below_opener(&id, below);
            }
            // What a page of the hidden private space opens stays out of
            // sight with it: a tab in the background.
            let (space, _) = s.find_tab(&id)?;
            background |= space.is_some_and(|sp| s.is_hidden_space(&sp.id));
            if let Some(t) = s.find_tab_mut(&id) {
                t.unread = background;
            }
            Some(id)
        })?;
        if background {
            self.push_state(engine);
        } else {
            self.activate_tab(engine, &id);
        }
        // The open page goes to the place asked for (Settings follows it).
        if revisit && let Some(c) = self.content_of(&id) {
            engine.content_load_url(c, &url);
        }
        Some(id)
    }

    /// An extension opened a tab (`chrome.tabs.create`, a normal window),
    /// or a page did, and the engine has its page already, `page`, loading
    /// `url` in the profile of context `context`: a Today tab for that page,
    /// and nothing loads a second time. A page's tab is placed as
    /// `open_url_below` places it, an extension's where it asked
    /// (`extension_tab_spot`). An address the policy refuses, or a tab with
    /// no place (its private space closed), closes the page.
    pub(super) fn keep_extension_tab(
        &self,
        engine: &Engine,
        page: ContentId,
        url: &str,
        mut background: bool,
        by: OpenedBy,
        context: &str,
    ) {
        let source = match by {
            OpenedBy::Page(_) => url_policy::Source::Page,
            OpenedBy::Extension(_) => url_policy::Source::Chromium,
        };
        let tab = url_policy::allowed(url, source)
            .then(|| {
                self.with_state(|s| {
                    let opener = s.profile_for_context(context);
                    let id = s.open_tab_from(opener.as_deref(), url, url)?;
                    match by {
                        OpenedBy::Page(c) => {
                            if let Some(below) = s.content_to_tab.get(&c).cloned() {
                                s.place_below_opener(&id, &below);
                            }
                        }
                        OpenedBy::Extension(place) => {
                            let next_to = (place.next_to).and_then(|(c, side)| {
                                Some((s.content_to_tab.get(&c)?.clone(), side))
                            });
                            let next_to = next_to.as_ref().map(|(tab, side)| (tab.as_str(), *side));
                            if let Some(spot) = extension_tab_spot(s, &id, next_to, place.pinned) {
                                move_tab(s, &id, &spot.destination());
                            }
                        }
                    }
                    let (space, _) = s.find_tab(&id)?;
                    background |= space.is_some_and(|sp| s.is_hidden_space(&sp.id));
                    if let Some(t) = s.find_tab_mut(&id) {
                        t.unread = background;
                    }
                    s.content_to_tab.insert(page, id.clone());
                    let rt = s.runtime.entry(id.clone()).or_default();
                    rt.content = Some(page);
                    rt.loaded = true;
                    Some(id)
                })
            })
            .flatten();
        let Some(tab) = tab else {
            trace(|| "a tab opened for us has no place here: closed".to_string());
            engine.close_content(page);
            return;
        };
        if matches!(by, OpenedBy::Extension(place) if place.pinned) {
            self.apply_lock(engine, &tab);
        }
        if background {
            self.push_state(engine);
        } else {
            self.activate_tab(engine, &tab);
        }
    }

    /// Open `url` as a new Today tab the way `opens` says: in front
    /// (`Switch`), or behind the current tab, its page loading at once with
    /// `Load`. `below`: the tab whose page opened it, if one did. The rest
    /// as `open_url_below`.
    pub(super) fn open_new_tab(
        &self,
        engine: &Engine,
        url: &str,
        opens: NewTabLinks,
        source: url_policy::Source,
        context: Option<&str>,
        below: Option<&str>,
    ) -> Option<String> {
        let background = opens != NewTabLinks::Switch;
        let tab = self.open_url_below(engine, url, background, source, context, below)?;
        if opens == NewTabLinks::Load {
            self.load_out_of_sight(engine, &tab);
        }
        Some(tab)
    }

    /// Middle click on back, reload or forward, or a middle click or
    /// `Cmd`+click on an entry of their menus: the page `step` entries away in the history of the page in
    /// front (negative back, `0` the page itself, positive forward) opens in
    /// a new tab of its profile, as a page's link opened in a new tab does
    /// (Settings → Links). `expected`: only if that entry is still this
    /// address (what a menu showed).
    pub(super) fn open_history_tab(&self, engine: &Engine, step: i32, expected: Option<&str>) {
        let Some(c) = self.focused_content(None) else {
            return;
        };
        let Some(url) = engine.content_history_url(c, step) else {
            return;
        };
        if expected.is_some_and(|expected| expected != url) {
            return;
        }
        let context = engine.content_context(c);
        let (opens, tab) = self.with_state(|s| {
            let tab = s.content_to_tab.get(&c).cloned();
            (s.settings.new_tab_links, tab)
        });
        self.open_new_tab(
            engine,
            &url,
            opens,
            url_policy::Source::Page,
            context.as_deref(),
            tab.as_deref(),
        );
    }

    /// Give tab `id`, opened in the background, its page now, out of sight
    /// (Settings → Links: a page's links opened in a new tab load at once).
    /// Each loads as it is opened, not queued as the loads at start are. A
    /// tab with a page keeps it.
    pub(super) fn load_out_of_sight(&self, engine: &Engine, id: &str) {
        if self.content_of(id).is_none() {
            self.page_of(engine, id);
            self.push_state(engine);
        }
    }

    /// Open `url`, a link from another app, as a background Today tab of
    /// space `space` (the one a link rule names), which stays where it is:
    /// the tab is marked unread and runs in that space's profile.
    pub(super) fn open_background_in_space(&self, engine: &Engine, url: &str, space: &str) {
        let url = url.trim();
        if !url_policy::allowed(url, url_policy::Source::OtherApp) {
            trace(|| "not opening an address from another app with this scheme".to_string());
            return;
        }
        self.with_state(|s| {
            let id = s.new_today_tab(space, url, url);
            if let Some(t) = s.find_tab_mut(&id) {
                t.unread = true;
            }
        });
        self.push_state(engine);
    }

    /// At start: the favorites and pinned tabs get their pages, hidden,
    /// when Settings asks for it (`tabs_to_load_at_start`), up to
    /// `START_LOADS_AT_ONCE` at a time.
    pub(super) fn load_pinned(&self, engine: &Engine) {
        if !lock(&self.start_loads).on {
            return;
        }
        let ids = self.with_state(|s| s.tabs_to_load_at_start());
        lock(&self.start_loads).waiting = ids.into();
        self.load_next_pinned(engine);
    }

    /// Start the next tabs waiting to load at start, until
    /// `START_LOADS_AT_ONCE` are loading. A tab that got its page meanwhile
    /// (opened by hand) or is no longer one to load is skipped. Quitting
    /// ends the queue.
    fn load_next_pinned(&self, engine: &Engine) {
        if engine.is_quitting() {
            lock(&self.start_loads).waiting.clear();
            return;
        }
        let mut started = false;
        loop {
            let next = {
                let mut loads = lock(&self.start_loads);
                if loads.loading.len() >= START_LOADS_AT_ONCE {
                    break;
                }
                let Some(id) = loads.waiting.pop_front() else {
                    break;
                };
                id
            };
            // Still one to load: it may have been unpinned, closed or made a
            // web panel meanwhile.
            let due =
                self.with_state(|s| s.loads_at_start(&next)) && self.content_of(&next).is_none();
            if due {
                let page = self.page_of(engine, &next);
                lock(&self.start_loads).loading.push(page);
                started = true;
            }
        }
        if started {
            self.push_state(engine);
        }
    }

    /// Page `id` finished loading or closed: if it was a tab loading at
    /// start, the next one waiting takes its place.
    pub(super) fn start_load_done(&self, engine: &Engine, id: ContentId) {
        let was_one = {
            let mut loads = lock(&self.start_loads);
            let before = loads.loading.len();
            loads.loading.retain(|c| *c != id);
            loads.loading.len() != before
        };
        if was_one {
            self.load_next_pinned(engine);
        }
    }

    /// Load `url` in the page of tab `tab_id`. Magnetite's own pages are
    /// served by the default profile only (`present`), so a tab that changes
    /// between such a page and a website gets a new page window in the right
    /// profile: reusing the old one would run the website in the default
    /// profile, also in a private space.
    pub(super) fn load_in_tab(&self, engine: &Engine, tab_id: &str, url: &str) {
        let ours = |u: &str| u.starts_with("magnetite://");
        let (content, swap) = self.with_state(|s| {
            let content = s.runtime.get(tab_id).and_then(|r| r.content);
            let swap = s
                .find_tab(tab_id)
                .is_some_and(|(_, t)| ours(&t.url) != ours(url));
            (content, swap)
        });
        match content {
            Some(c) if swap => {
                self.with_state(|s| {
                    if let Some(t) = s.find_tab_mut(tab_id) {
                        t.url = url.to_string();
                    }
                    s.detach_content(tab_id);
                });
                engine.close_content(c);
                self.present(engine);
            }
            Some(c) => engine.content_load_url(c, url),
            None => {}
        }
    }

    /// Close tab `tab_id`. A Today tab goes to the archive; a favorite or a
    /// pinned tab is unloaded and stays. A kept split (`kept_split`) closes
    /// as the one item it is: all its pages are unloaded, and it stays.
    pub(super) fn close_tab(&self, engine: &Engine, tab_id: &str) {
        self.end_tab(engine, tab_id, End::Close, &[]);
    }

    /// Unload the page of tab `tab_id` and keep its row, also a Today
    /// tab's: the hover button of a loaded Today tab with "Unload Today tabs
    /// before archiving" on. If it was in front, only a tab whose page is
    /// loaded takes its place (`tab_after_unload`). Otherwise as
    /// `close_tab`.
    pub(super) fn unload_tab(&self, engine: &Engine, tab_id: &str) {
        self.end_tab(engine, tab_id, End::Unload, &[]);
    }

    /// Close the tabs `ids`, each as `close_tab` does, and forget what was
    /// chosen in the sidebar. The tab in front goes last: the others are
    /// gone by then, so the tab that comes to the front after it is one
    /// that stays, and no page loads only to be closed. A tab that is gone
    /// meanwhile (a sync, another window) is left out. `ids` are in the
    /// order of the sidebar.
    pub(super) fn close_tabs(&self, engine: &Engine, ids: &[String]) {
        lock(&self.selected_tabs).clear();
        let (front, mut closing) = self.with_state(|s| {
            let there: Vec<String> = (ids.iter())
                .filter(|id| s.find_tab(id).is_some())
                .cloned()
                .collect();
            (s.active_tab_id().map(str::to_owned), there)
        });
        let order = closing.clone();
        closing.sort_by_key(|id| front.as_deref() == Some(id.as_str()));
        // Archived in one go: "Reopen closed tab" brings them back together.
        self.with_state(AppState::begin_closing_together);
        for id in &closing {
            // A kept split closes as one: its other pages are gone already.
            if self.with_state(|s| s.find_tab(id).is_some()) {
                self.end_tab(engine, id, End::Close, &order);
            }
        }
        self.with_state(|s| s.end_closing_together(&order));
        // A pinned tab stays in its list: the sidebar lets go of it too.
        Self::ui_call(engine, "clearSelection", &serde_json::json!({}));
    }

    /// The tabs chosen together in the sidebar, if any are.
    pub(super) fn chosen_tabs(&self) -> Option<Vec<String>> {
        let chosen = lock(&self.selected_tabs).clone();
        (!chosen.is_empty()).then_some(chosen)
    }

    /// Remove pinned tab `tab_id` from its space: it goes to the archive at
    /// its pinned page (`archive_pinned`) and comes back from there as a
    /// Today tab. The context menu's "Remove from pinned tabs" and "Move to
    /// bookmarks" do this; the row's button unpins an unloaded tab instead.
    pub(super) fn remove_pinned(&self, engine: &Engine, tab_id: &str) {
        // The row may be out of date: a sync can have made it a favorite.
        if self.with_state(|s| s.is_pinned_tab(tab_id)) {
            self.end_tab(engine, tab_id, End::Remove, &[]);
        }
    }

    /// Remove favorite `tab_id` (`AppState::remove_favorite`): to the
    /// archive, or without a record if it runs in a private profile.
    pub(super) fn remove_favorite(&self, engine: &Engine, tab_id: &str) {
        if self.with_state(|s| s.is_favorite(tab_id)) {
            self.end_tab(engine, tab_id, End::Remove, &[]);
            self.tell_settings_pages(engine);
        }
    }

    /// `close_tab`, `unload_tab`, `remove_pinned` or `remove_favorite`, as
    /// `end` says; the tab after it comes to the front if it was there.
    /// `with`: the tabs closed in one go with it (`close_tabs`). None of them
    /// comes to the front: a pinned one stays in its list when closed, and
    /// would load again at once.
    fn end_tab(&self, engine: &Engine, tab_id: &str, end: End, with: &[String]) {
        let remove = end == End::Remove;
        // A removed tab leaves its kept split; the split's other pages stay.
        let kept_split = |s: &AppState| if remove { None } else { s.kept_split(tab_id) };
        // Closed by hand: it does not load by itself after all (`load_pinned`).
        let closed = self.with_state(|s| kept_split(s));
        let closed = closed.unwrap_or_else(|| vec![tab_id.to_owned()]);
        lock(&self.start_loads)
            .waiting
            .retain(|id| !closed.contains(id));
        let (contents, next, was_active, on_screen, round_over) = self.with_state(|s| {
            let kept = kept_split(s);
            let closing = kept.clone().unwrap_or_else(|| vec![tab_id.to_owned()]);
            let was_active = s
                .active_tab_id()
                .is_some_and(|t| closing.iter().any(|c| c == t));
            let panes = s.visible_panes();
            let on_screen = panes.iter().any(|t| t == tab_id);
            // Never an unloaded pinned tab, and after an unload no unloaded
            // tab at all: with none to go to, none is in front.
            let next = if end == End::Unload {
                s.tab_after_unload(tab_id, &closing)
            } else {
                s.tab_after_close(tab_id, &closing, with)
            };
            // By where the tab is, not by its home page: a favorite, or
            // anything of a space that is not in Today.
            let is_pinned = s.find_tab(tab_id).is_some_and(|(space, _)| {
                space.is_none_or(|sp| !sp.today.iter().any(|t| t.id == tab_id))
            });
            let contents: Vec<ContentId> = if (is_pinned && !remove) || end == End::Unload {
                // Pinned items and favorites stay; closing unloads them and
                // sends them back to their pinned page, which they open at
                // next time. One that shares a split with a Today tab leaves
                // that split. An unloaded Today tab stays too, with no home
                // page to go back to.
                if kept.is_none() {
                    s.split_remove(tab_id);
                }
                let unload = |s: &mut AppState, id: &String| {
                    if let Some(t) = s.find_tab_mut(id) {
                        if let Some(home) = t.home_url.clone() {
                            t.url = home;
                        }
                        // Unloaded by hand, it sleeps: that ends "Keep
                        // active", as archiving it does.
                        if end == End::Unload {
                            t.keep_active = false;
                        }
                    }
                    s.detach_content(id)
                };
                closing.iter().filter_map(|id| unload(s, id)).collect()
            } else if remove && s.is_favorite(tab_id) {
                s.remove_favorite(tab_id).into_iter().collect()
            } else if remove {
                s.archive_pinned(tab_id).into_iter().collect()
            } else {
                s.archive_tab(tab_id).into_iter().collect()
            };
            // Nothing to move on to: no tab is in front (an unloaded pinned
            // tab must not stay "active" and load again by itself). A round
            // of `Ctrl+Tab` is over, as when another tab comes to the front.
            let none_in_front = was_active && next.is_none();
            if none_in_front {
                let space = s.active_space.clone();
                s.active_tab.remove(&space);
            }
            let round_over = none_in_front && s.switcher.take().is_some();
            (contents, next, was_active, on_screen, round_over)
        });
        if round_over {
            engine.close_overlay();
        }
        for c in contents {
            engine.close_content(c);
        }
        match (was_active, next) {
            (true, Some(n)) => self.activate_tab(engine, &n),
            // What is on screen changed: lay it out again.
            _ if on_screen => self.present(engine),
            _ => self.push_state(engine),
        }
    }

    /// An extension pinned or unpinned the tab of page `page`
    /// (`chrome.tabs.update`): its tab is pinned or goes back to Today, as by
    /// hand (`set_pinned`). A favorite stays one, and Chromium is told so
    /// again (`tell_pinned`), as for a tab of the private space.
    pub(super) fn extension_pinned_tab(&self, engine: &Engine, page: ContentId, pinned: bool) {
        let tab = self
            .with_state(|s| (s.content_to_tab.get(&page).cloned()).filter(|t| !s.is_favorite(t)));
        match tab {
            Some(tab) => self.set_pinned(engine, &tab, pinned),
            None => self.push_state(engine),
        }
    }

    /// An extension moved the tab of page `page` (`chrome.tabs.move`,
    /// `chrome.windows.create` with a tab): it goes beside the tab of page
    /// `beside` in the sidebar (`move_beside`) and shows in the window that
    /// page is in, when that is another one. `new_window` gives it a window
    /// of its own. A tab that cannot go to another window stays where it
    /// is: with single window mode on, where a page cannot move to another
    /// window as it is (`Engine::can_move_pages`) rather than load again,
    /// and in the private space while that has a window of its own.
    /// Chromium hears the new order with `request`, which ends the
    /// extension's call.
    pub(super) fn extension_moved_tab(
        &self,
        engine: &Engine,
        page: ContentId,
        beside: Option<(ContentId, Side)>,
        new_window: bool,
        request: i32,
    ) {
        let (tab, next_to, stays) = self.with_state(|s| {
            let tab_of = |c: &ContentId| s.content_to_tab.get(c).cloned();
            let next_to = beside.and_then(|(c, side)| Some((tab_of(&c)?, side)));
            let tab = tab_of(&page);
            let private_alone = s.private_window().is_some()
                && tab.as_deref().is_some_and(|t| s.in_private_space(t));
            (tab, next_to, s.settings.single_window || private_alone)
        });
        let stays = stays || !engine.can_move_pages();
        let here = engine.content_window(page);
        let to = beside
            .map(|(c, _)| engine.content_window(c))
            .filter(|win| *win != here);
        if let Some(tab) = tab.filter(|_| !(stays && to.is_some())) {
            let ids = [tab.clone()];
            let ((), stale) = self.with_state(|s| {
                moving(s, &ids, |s| {
                    if let Some((next, side)) = &next_to {
                        move_beside(s, &tab, next, *side);
                    }
                })
            });
            // The other window first: Chromium then hears of the new place
            // and the new window at once, as one move.
            if new_window && !stays {
                self.new_window(engine);
                self.activate_tab(engine, &tab);
                self.show_moved(engine, &ids, stale);
            } else {
                // Seen from the page's window, which the move changed.
                let stale = std::cell::Cell::new(stale);
                let show = || {
                    if let Some(win) = to {
                        engine.in_window(win, || self.activate_tab(engine, &tab));
                    }
                    self.show_moved(engine, &ids, stale.take());
                };
                engine.in_window(here, show).unwrap_or_else(show);
            }
        }
        self.tell_tab_order(engine);
        engine.finish_tab_move(request);
    }

    /// Pin tab `id` at the top of its space's pinned tabs, or move it back
    /// to Today; the pages of its split that stand with it go along
    /// (`split_group`). Favorites belong to no space and stay as they are.
    pub(super) fn set_pinned(&self, engine: &Engine, id: &str, pinned: bool) {
        let ids = self.with_state(|s| {
            let ids = s.split_group(id);
            let space = s.find_tab(id).and_then(|(sp, _)| sp.map(|x| x.id.clone()));
            // The private space has only Today tabs.
            let space = space.filter(|sid| !s.is_private_space(sid));
            if let Some(sp) = space.and_then(|sid| s.space_mut(&sid)) {
                // Each goes to the top: the last one first keeps their order.
                for id in ids.iter().rev() {
                    if pinned {
                        if let Some(at) = sp.today.iter().position(|t| t.id == *id) {
                            crate::state::leave_tree(&mut sp.today, at);
                        }
                        sp.pin(id);
                    } else if sp.unpin(id)
                        && let Some(t) = sp.today.first_mut()
                    {
                        // Its time in Today starts now: it must not be archived
                        // for the hours it was pinned and not looked at.
                        t.last_active_at = Some(now());
                        // A Today tab opens as no web panel.
                        t.end_panel();
                    }
                }
            }
            ids
        });
        for id in &ids {
            self.apply_lock(engine, id);
        }
        self.push_state(engine);
    }

    /// After the tabs `ids` moved (`moving`): close the pages `stale` that
    /// must load again in another profile and show what is on screen now.
    /// When the tab in front went to another space, this space goes on with
    /// a tab of its own.
    pub(super) fn show_moved(&self, engine: &Engine, ids: &[Id], stale: Vec<ContentId>) {
        let moved_away = self.with_state(|s| {
            let here = s.active_space.clone();
            let away = s.active_tab_id().is_some_and(|active| {
                ids.iter().any(|id| id == active)
                    && s.find_tab(active)
                        .is_some_and(|(sp, _)| sp.is_some_and(|sp| sp.id != here))
            });
            if away {
                s.active_tab.remove(&here);
            }
            away.then_some(here)
        });
        let reload = !stale.is_empty();
        for c in stale {
            engine.close_content(c);
        }
        if let Some(space) = moved_away {
            self.activate_space(engine, &space);
        } else if reload {
            self.present(engine);
        } else {
            for id in ids {
                self.apply_lock(engine, id);
            }
            self.push_state(engine);
        }
    }

    /// Lock the page of `tab_id` to its home site, or free it, as the tab is
    /// pinned now (the minute tick would do it late).
    pub(super) fn apply_lock(&self, engine: &Engine, tab_id: &str) {
        let lock = self.with_state(|s| {
            let content = s.runtime.get(tab_id)?.content?;
            let host = s
                .find_tab(tab_id)
                .and_then(|(_, t)| t.home_url.clone())
                .as_deref()
                .and_then(host_of);
            Some((content, host))
        });
        if let Some((content, host)) = lock {
            engine.set_content_lock(content, host);
        }
    }

    pub(super) fn reopen_closed(&self, engine: &Engine) {
        let restored = self.with_state(AppState::reopen_closed_here);
        // Several closed in one go came back: the one closed last is in front.
        if let Some(id) = restored.first() {
            self.activate_tab(engine, id);
        }
    }

    /// The system is short of memory: unload pages out of sight now, not
    /// when their unload time is up.
    pub(super) fn unload_under_pressure(&self, engine: &Engine, level: MemoryPressure) {
        let to_close: Vec<ContentId> = self.with_state(|s| {
            let ids = s.tabs_to_unload_under_pressure(level, now(), &s.pages_in_use());
            ids.iter().filter_map(|id| s.detach_content(id)).collect()
        });
        if to_close.is_empty() {
            return;
        }
        for c in to_close {
            engine.close_content(c);
        }
        self.push_state(engine);
    }

    /// An extension discarded page `id` (`chrome.tabs.discard`), which leaves
    /// it empty. A tab out of sight is unloaded like one unloaded here, so
    /// it loads again when it is opened. A page on screen, and one without a
    /// row to open it from (a peek, a phone), loads again at once.
    pub(super) fn page_discarded(&self, engine: &Engine, id: ContentId) {
        let on_screen = self.on_screen().contains(&id);
        let (unloaded, again) = self.with_state(|s| {
            if let Some(page) = s.page_outside_mut(id) {
                return (None, Some(page.url.clone()));
            }
            let Some(tab) = s.content_to_tab.get(&id).cloned() else {
                return (None, None);
            };
            let open_panel = (s.views.values().map(|v| &v.web_panel))
                .chain([&s.web_panel])
                .any(|panel| panel.as_ref() == Some(&tab));
            if on_screen || open_panel {
                return (None, s.find_tab(&tab).map(|(_, t)| t.url.clone()));
            }
            (s.detach_content(&tab), None)
        });
        if let Some(url) = again {
            self.with_state(|s| {
                if let Some(rt) = s.page_runtime(id) {
                    rt.dev.page_remade();
                }
            });
            engine.remake_content(id, &url);
        }
        if let Some(content) = unloaded {
            engine.close_content(content);
            self.push_state(engine);
        }
    }

    /// Once a minute: archive stale Today tabs, prune the archive and the
    /// history (and save the history), unload long-hidden content windows,
    /// keep locks in sync with pin state.
    pub(super) fn housekeeping(&self, engine: &Engine) {
        let (to_close, changed, locks) = self.with_state(|s| {
            let now = now();
            let active = s.pages_in_use();
            let mut to_close = Vec::new();
            let mut changed = false;
            // Auto-archive Today tabs not viewed for the period.
            for id in s.stale_today_tabs(now, &active) {
                to_close.extend(s.archive_tab(&id));
                changed = true;
            }
            // The archive and the history forget what is older than their
            // retention periods.
            changed |= s.prune_archive(now);
            changed |= s.history.prune(s.settings.history_days, now);
            s.history.save();
            // Unload content windows of tabs hidden for a long time.
            for id in s.tabs_to_unload(now, &active) {
                to_close.extend(s.detach_content(&id));
                changed = true;
            }
            // Locks follow the current pin state.
            let locks: Vec<(ContentId, Option<String>)> = s
                .runtime
                .iter()
                .filter_map(|(id, r)| r.content.map(|c| (id, c)))
                .map(|(id, c)| {
                    (
                        c,
                        s.find_tab(id)
                            .and_then(|(_, t)| t.home_url.clone())
                            .as_deref()
                            .and_then(host_of),
                    )
                })
                .collect();
            (to_close, changed, locks)
        });
        for c in to_close {
            engine.close_content(c);
        }
        for (c, host) in locks {
            engine.set_content_lock(c, host);
        }
        if changed {
            self.push_state(engine);
        } else {
            self.save_soon();
        }
    }
}

impl MagnetiteApp {
    /// Another window on the same sidebar: the same space in front, no tab
    /// yet, centred. It is the current window from here on.
    pub(super) fn new_window(&self, engine: &Engine) {
        let win = engine.create_frame(None);
        self.with_state(|s| {
            s.open_window(win);
            s.persist_later();
        });
    }

    /// At start: the windows of the last run besides the first one open
    /// again where they were, each showing what it showed, unless single
    /// window mode is on (Settings); then they are forgotten.
    pub(super) fn reopen_windows(&self, engine: &Engine) {
        let (reopen, single) =
            self.with_state(|s| (std::mem::take(&mut s.reopen), s.settings.single_window));
        if single {
            return;
        }
        for saved in reopen {
            let win = engine.create_frame(saved.placement);
            self.with_state(|s| s.reopen_window(win, saved));
        }
    }

    /// Window `win` closed, one of several: its view goes. Its pages went
    /// to another window or closed with it (`Engine::close_window`). The
    /// private space ends with the window it is listed in.
    pub(super) fn window_closed(&self, engine: &Engine, win: magnetite_engine::WindowId) {
        // Quitting closes every window; each one stays in the state, so any
        // save from here on keeps them all for the next start.
        if engine.is_quitting() {
            return;
        }
        if self.with_state(|s| s.is_private_home(win)) {
            self.close_private_space(engine);
        }
        let next = engine.current_window();
        self.with_state(|s| {
            s.close_window(win, next);
            s.persist_later();
        });
        lock(&self.visible).remove(&win);
        // All that is left is the private space's hidden window: the last
        // window one could see closed. The private space ends, and its
        // window closes as the last one does.
        let windows = engine.windows();
        let hidden_alone = self.with_state(|s| {
            s.private_hidden && s.private_window().is_some_and(|own| windows == [own])
        });
        if hidden_alone {
            self.close_private_space(engine);
            engine.close_frame();
        }
        self.push_state(engine);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::testing::{state, tab};
    use magnetite_core::split::Side;

    fn ids(tabs: &[magnetite_core::TabItem]) -> Vec<&str> {
        tabs.iter().map(|t| t.id.as_str()).collect()
    }

    #[test]
    fn a_private_favorite_moved_to_today_stays_private() {
        let mut s = state();
        let private = Some(crate::state::ChosenProfile::Private);
        let (fav, profile) = s
            .add_favorite("https://example.net/", "example.net", private)
            .unwrap();
        let space = s.active_space.clone();
        let to = Destination {
            space: &space,
            section: Section::Today,
            index: 0,
            folder: None,
            profile: None,
        };
        move_tab(&mut s, &fav, &to);
        assert_eq!(s.sidebar.spaces[0].today[0].id, fav);
        assert!(s.is_private_tab(&fav));
        assert_eq!(s.profile_for_tab(&fav), Some(profile));
        assert!(
            s.lasting_sidebar().all_tabs().all(|t| t.id != fav),
            "not saved"
        );
        let archived = s.archive.len();
        s.archive_tab(&fav);
        assert_eq!(s.archive.len(), archived, "nor archived");

        // One that names a profile of its own that is gone counts as
        // private, and stays so.
        let mut s = state();
        crate::state::testing::favorite(
            &mut s,
            magnetite_core::TabItem {
                profile_id: Some("gone".into()),
                home_url: Some("https://example.org/f".into()),
                ..tab("f")
            },
        );
        assert!(s.is_private_tab("f"));
        let space = s.active_space.clone();
        move_tab(
            &mut s,
            "f",
            &Destination {
                space: &space,
                ..to
            },
        );
        assert!(s.is_private_tab("f"), "not saved as a lasting tab");
    }

    #[test]
    fn a_private_favorite_pinned_in_a_lasting_space_goes_back_to_its_address() {
        let mut s = state();
        let private = Some(crate::state::ChosenProfile::Private);
        let (fav, _) = s
            .add_favorite("https://example.net/", "example.net", private)
            .unwrap();
        let t = s.find_tab_mut(&fav).unwrap();
        (t.url, t.title) = ("https://example.net/inbox/123".into(), "Inbox (3)".into());
        let space = s.active_space.clone();
        let to = Destination {
            space: &space,
            section: Section::Pinned,
            index: 0,
            folder: None,
            profile: None,
        };
        move_tab(&mut s, &fav, &to);
        let t = s.find_tab(&fav).unwrap().1;
        assert!(!s.is_private_tab(&fav));
        assert_eq!(
            (t.url.as_str(), t.title.as_str()),
            ("https://example.net/", "example.net")
        );
    }

    #[test]
    fn a_group_of_tabs_lands_in_order_at_the_place_counted_without_it() {
        let mut s = state();
        let space = s.active_space.clone();
        s.sidebar.spaces[0].today.push(tab("d"));
        // `a` and `c` stand above the place and would shift it one by one.
        let to = Destination {
            space: &space,
            section: Section::Today,
            index: 1,
            folder: None,
            profile: None,
        };
        move_tabs(&mut s, &["a".into(), "c".into()], &to);
        assert_eq!(ids(&s.sidebar.spaces[0].today), ["b", "a", "c", "d"]);
    }

    /// Tab `n`, opened by an extension at the top of Today, where it asked
    /// to be: the Today and pinned tabs afterwards.
    fn open_extension_tab(
        next_to: Option<(&str, magnetite_engine::Side)>,
        pinned: bool,
    ) -> (Vec<String>, Vec<String>) {
        let mut s = state();
        s.sidebar.spaces[0].today.insert(0, tab("n"));
        if let Some(spot) = extension_tab_spot(&s, "n", next_to, pinned) {
            move_tab(&mut s, "n", &spot.destination());
        }
        let sp = &s.sidebar.spaces[0];
        let today = sp.today.iter().map(|t| t.id.clone()).collect();
        let pinned = (sp.pinned.iter().flat_map(SidebarNode::tabs))
            .map(|t| t.id.clone())
            .collect();
        (today, pinned)
    }

    #[test]
    fn an_extensions_tab_goes_before_or_after_the_page_whose_window_it_named() {
        use magnetite_engine::Side::{After, Before};
        assert_eq!(
            open_extension_tab(Some(("b", After)), false).0,
            ["a", "b", "n", "c"]
        );
        assert_eq!(
            open_extension_tab(Some(("b", Before)), false).0,
            ["a", "n", "b", "c"]
        );
        assert_eq!(open_extension_tab(None, false).0, ["n", "a", "b", "c"]);
    }

    #[test]
    fn an_extensions_pinned_tab_goes_beside_a_pinned_page_else_to_the_top() {
        use magnetite_engine::Side::After;
        assert_eq!(open_extension_tab(Some(("p", After)), true).1, ["p", "n"]);
        assert_eq!(open_extension_tab(Some(("b", After)), true).1, ["n", "p"]);
        // Not pinned, beside a pinned page: it stays in Today.
        let (today, pinned) = open_extension_tab(Some(("p", After)), false);
        assert_eq!((today[0].as_str(), pinned), ("n", vec!["p".to_string()]));
    }

    #[test]
    fn an_extensions_moved_tab_goes_beside_the_tab_it_named_in_its_own_list() {
        use magnetite_engine::Side::{After, Before};
        let mut s = state();
        let today = |s: &AppState| ids(&s.sidebar.spaces[0].today).join(" ");
        move_beside(&mut s, "a", "c", After);
        assert_eq!(today(&s), "b c a");
        move_beside(&mut s, "a", "b", Before);
        assert_eq!(today(&s), "a b c");
        // Beside a pinned tab, a Today tab goes to the top of Today.
        move_beside(&mut s, "c", "p", After);
        assert_eq!(today(&s), "c a b");
        // A pinned tab stays pinned: beside a Today tab it goes to the end
        // of the pinned tabs, the one nearer to it.
        s.sidebar.spaces[0].pinned.push(SidebarNode::Tab(tab("q")));
        move_beside(&mut s, "p", "b", Before);
        let pinned = (s.sidebar.spaces[0]
            .pinned
            .iter()
            .flat_map(SidebarNode::tabs))
        .map(|t| t.id.as_str())
        .collect::<Vec<_>>();
        assert_eq!((pinned, today(&s)), (vec!["q", "p"], "c a b".into()));
        // And a favorite stays a favorite.
        crate::state::testing::favorites(&mut s, vec![tab("f1"), tab("f2")]);
        move_beside(&mut s, "f1", "f2", After);
        assert_eq!(s.sidebar.favorite_ids_in_order(), ["f2", "f1"]);
        move_beside(&mut s, "f2", "a", After);
        assert_eq!(s.sidebar.favorite_ids_in_order(), ["f1", "f2"]);
    }

    #[test]
    fn an_extensions_moved_tab_goes_to_the_space_of_the_tab_it_named() {
        use magnetite_engine::Side::After;
        let mut s = state();
        let mut other = s.sidebar.spaces[0].clone();
        (other.id, other.pinned, other.today) = ("other".into(), vec![], vec![tab("x"), tab("y")]);
        other.profile_id = "work".into();
        s.sidebar.spaces.push(other);
        s.sidebar.profiles.push(magnetite_core::Profile {
            id: "work".into(),
            name: "Work".into(),
            is_default: false,
            ephemeral: false,
            isolated: false,
            color: None,
            other: magnetite_core::Other::new(),
        });
        let own = s.profile_for_tab("b");
        move_beside(&mut s, "b", "x", After);
        assert_eq!(ids(&s.sidebar.spaces[0].today), ["a", "c"]);
        assert_eq!(ids(&s.sidebar.spaces[1].today), ["x", "b", "y"]);
        // It keeps the profile it runs in: the extension's window is of it.
        assert_eq!(s.profile_for_tab("b"), own);
        // A page of a split view stays with the split.
        assert!(s.split_insert(Some("a"), "c", Side::Right));
        move_beside(&mut s, "a", "y", After);
        assert_eq!(ids(&s.sidebar.spaces[0].today), ["a", "c"]);
    }

    #[test]
    fn a_split_added_to_the_favorites_is_kept_with_its_pages_side_by_side() {
        let mut s = state();
        let space = s.active_space.clone();
        assert!(s.split_insert(Some("a"), "c", Side::Right));
        let to = Destination {
            space: &space,
            section: Section::Favorites,
            index: 0,
            folder: None,
            profile: None,
        };
        let split = s.split_group("a");
        move_tabs(&mut s, &split, &to);
        assert_eq!(s.sidebar.favorite_ids_in_order(), ["a", "c"]);
        assert_eq!(s.kept_split("c"), Some(vec!["a".into(), "c".into()]));
    }

    #[test]
    fn a_tab_dropped_among_the_favorites_lands_there_whatever_their_profiles() {
        let mut s = state();
        let space = s.active_space.clone();
        let own = s.default_profile_id();
        crate::state::testing::favorites(&mut s, vec![tab("f1"), tab("f2")]);
        s.sidebar.profiles.push(magnetite_core::Profile {
            id: "work".into(),
            name: "Work".into(),
            is_default: false,
            ephemeral: false,
            isolated: false,
            color: None,
            other: magnetite_core::Other::new(),
        });
        s.sidebar.favorites.push(magnetite_core::Favorite {
            profile_id: "work".into(),
            tab: tab("w1"),
        });
        assert_eq!(s.sidebar.favorite_ids_in_order(), ["f1", "f2", "w1"]);
        let at = |index| Destination {
            space: &space,
            section: Section::Favorites,
            index,
            folder: None,
            profile: None,
        };
        // Between the two profiles' favorites, and it runs in its own profile.
        move_tabs(&mut s, &["a".to_owned()], &at(2));
        assert_eq!(s.sidebar.favorite_ids_in_order(), ["f1", "f2", "a", "w1"]);
        assert_eq!(s.profile_for_tab("a"), Some(own.clone()));
        // A favorite of the other profile to the front: its profile stays.
        move_tabs(&mut s, &["w1".to_owned()], &at(0));
        assert_eq!(s.sidebar.favorite_ids_in_order(), ["w1", "f1", "f2", "a"]);
        assert_eq!(s.profile_for_tab("w1").as_deref(), Some("work"));
        // Past the last one: behind it.
        move_tabs(&mut s, &["f1".to_owned()], &at(99));
        assert_eq!(s.sidebar.favorite_ids_in_order(), ["w1", "f2", "a", "f1"]);
        assert_eq!(s.profile_for_tab("f1"), Some(own));
    }
}
