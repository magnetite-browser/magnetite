//! Tabs in the state: finding them, taking them out, the archive and its
//! retention, and deleting a space.

use std::collections::{HashMap, HashSet};

use magnetite_core::split::SplitNode;
use magnetite_core::unread::split_unread;
use magnetite_core::{Color, Id, SidebarNode, Space, TabItem, UnixSeconds};
use magnetite_engine::{ContentId, MediaState, MemoryPressure};

use super::history::page_of;
use super::settings::{MAX_ARCHIVE_DAYS, NEVER_ARCHIVE};
use super::trees;
use super::{
    AppState, ArchivedTab, ChosenProfile, NewTabOpens, NewTabPlace, Peek, PeekOver, TabRuntime,
    TodayEnd, new_id, now,
};

/// The page of `split` whose row shows the split in space `sp`: the first
/// of its pages, in reading order, with a row there, as the sidebar draws
/// it (`App.tsx`). None when no page of it is in the space.
fn split_row(sp: &Space, split: &SplitNode<Id>) -> Option<Id> {
    split.ids().into_iter().find(|p| sp.find_tab(p).is_some())
}

pub(super) fn find_in_tree_mut<'a>(
    nodes: &'a mut [SidebarNode],
    id: &str,
) -> Option<&'a mut TabItem> {
    for node in nodes {
        match node {
            SidebarNode::Tab(t) if t.id == id => return Some(t),
            SidebarNode::Folder(f) => {
                if let Some(t) = find_in_tree_mut(&mut f.children, id) {
                    return Some(t);
                }
            }
            SidebarNode::Tab(_) => {}
        }
    }
    None
}

/// How many tabs `recent_tabs` remembers.
const RECENT_TABS: usize = 200;
/// The most tabs one round of `Ctrl+Tab` offers: what its list shows
/// without scrolling.
const SWITCH_TABS: usize = 9;

/// A round of `Ctrl+Tab` by last use, while Ctrl is held: the tabs it goes
/// through (the active one first, then by last use) and where it stands.
/// Letting go of Ctrl chooses that tab.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct TabSwitch {
    pub tabs: Vec<Id>,
    pub at: usize,
    /// Which round this is, counted while Magnetite runs: what was set off
    /// for one round (showing its list) must not act on the next.
    #[serde(skip)]
    pub round: u64,
}

/// How many of the tabs it archived a device remembers for "Reopen closed
/// tab" (`AppState::closed_here`).
pub(super) const CLOSED_HERE_KEPT: usize = 100;

/// How many runs of tabs closed in one go are remembered as runs
/// (`AppState::closed_together`).
const CLOSED_TOGETHER_KEPT: usize = 20;

impl AppState {
    /// The tab to show on switching to space `id`: the one last used there if
    /// it is still in that space or a favorite, else the space's first tab,
    /// passing over pinned tabs whose page is not loaded (they would load
    /// only to fill the space) and web panels (they take no page area).
    /// `None`: the space shows no page.
    pub fn tab_for_space(&self, id: &str) -> Option<Id> {
        let space = self.space(id)?;
        self.active_tab
            .get(id)
            .filter(|t| match self.find_tab(t) {
                Some((None, _)) => true,
                Some((Some(sp), _)) => sp.id == id,
                None => false,
            })
            .cloned()
            .or_else(|| {
                let pinned = (space.pinned.iter())
                    .flat_map(SidebarNode::tabs)
                    .filter(|t| !t.panel && self.has_page(&t.id));
                pinned.chain(&space.today).next().map(|t| t.id.clone())
            })
    }

    /// Whether tab `tab` has its page window (loaded or loading).
    pub fn has_page(&self, tab: &str) -> bool {
        (self.runtime.get(tab)).is_some_and(|r| r.content.is_some())
    }

    /// Take a tab's content window away (it will be recreated on demand);
    /// returns it for the caller to close (`TabRuntime::unload`).
    pub fn detach_content(&mut self, tab_id: &str) -> Option<ContentId> {
        let c = self.runtime.get_mut(tab_id)?.unload()?;
        self.content_to_tab.remove(&c);
        Some(c)
    }

    /// Find a tab anywhere (favorites, any space) with the space it belongs to.
    pub fn find_tab(&self, id: &str) -> Option<(Option<&Space>, &TabItem)> {
        if let Some(f) = self.sidebar.favorites.iter().find(|f| f.tab.id == id) {
            return Some((None, &f.tab));
        }
        for s in &self.sidebar.spaces {
            if let Some(t) = s.find_tab(id) {
                return Some((Some(s), t));
            }
        }
        None
    }

    /// The page outside the sidebar in window `id`: a peek (on screen or
    /// not), a mini window's page, or the phone of a responsive split.
    pub fn page_outside(&self, id: ContentId) -> Option<&Peek> {
        (self.peeks.values())
            .chain(self.minis.iter())
            .chain(self.phones.iter().map(|p| &p.page))
            .find(|p| p.content == id)
    }

    pub fn page_outside_mut(&mut self, id: ContentId) -> Option<&mut Peek> {
        (self.peeks.values_mut())
            .chain(self.minis.iter_mut())
            .chain(self.phones.iter_mut().map(|p| &mut p.page))
            .find(|p| p.content == id)
    }

    /// What a peek opened now in the current window lies over.
    pub fn peek_over(&self) -> PeekOver {
        PeekOver::front(self.active_tab.get(&self.active_space), self.window)
    }

    /// The peek on screen in the current window: the one over the tab in
    /// front, or over the window while no tab is.
    pub fn peek(&self) -> Option<&Peek> {
        self.peeks.get(&self.peek_over())
    }

    /// Take the peek on screen in the current window out of the state.
    pub fn take_peek(&mut self) -> Option<Peek> {
        let over = self.peek_over();
        self.peeks.remove(&over)
    }

    /// The peeks on screen, at most one per window.
    pub fn peeks_on_screen(&self) -> impl Iterator<Item = &Peek> {
        let others = (self.views.iter()).map(|(win, view)| view.peek_over(*win));
        (std::iter::once(self.peek_over()).chain(others)).filter_map(|over| self.peeks.get(&over))
    }

    /// Take out the peeks that lost their place: a tab whose page is gone
    /// (closed, archived or unloaded: its peek goes with it), or a window
    /// that is gone or has a tab in front now. Returns their page windows.
    pub fn drop_stale_peeks(&mut self) -> Vec<ContentId> {
        let has_place = |over: &PeekOver| match over {
            PeekOver::Tab(tab) => {
                self.find_tab(tab).is_some()
                    && (self.runtime.get(tab)).is_some_and(|rt| rt.content.is_some())
            }
            PeekOver::Window(win) if *win == self.window => self.active_tab_id().is_none(),
            PeekOver::Window(win) => (self.views.get(win))
                .is_some_and(|view| !view.active_tab.contains_key(&view.active_space)),
        };
        let stale: Vec<PeekOver> = (self.peeks.keys())
            .filter(|over| !has_place(over))
            .cloned()
            .collect();
        (stale.iter())
            .filter_map(|over| self.peeks.remove(over))
            .map(|p| p.content)
            .collect()
    }

    /// The phone in window `id` is gone: its tab has none beside it.
    pub fn drop_phone(&mut self, id: ContentId) {
        let Some(at) = self.phones.iter().position(|p| p.page.content == id) else {
            return;
        };
        let phone = self.phones.remove(at);
        if let Some(rt) = self.runtime.get_mut(&phone.tab) {
            rt.dev.responsive = false;
        }
    }

    /// The page in window `id` could not load `url` and shows an error page
    /// there: that is its address now, without the last page's icon. No
    /// visit, as nothing was seen.
    pub fn load_failed(&mut self, id: ContentId, url: &str) {
        if let Some(p) = self.page_outside_mut(id) {
            url.clone_into(&mut p.url);
        }
        if let Some(tab) = self.content_to_tab.get(&id).cloned()
            && let Some(t) = self.find_tab_mut(&tab)
        {
            url.clone_into(&mut t.url);
        }
        if let Some(rt) = self.page_runtime(id) {
            rt.favicon = None;
        }
    }

    pub fn is_phone(&self, id: ContentId) -> bool {
        self.phones.iter().any(|p| p.page.content == id)
    }

    /// What is known about the page in window `id`: the peek's or a mini
    /// window's while the page is one, else its tab's. Page events are
    /// recorded here, so a page that is kept as a tab knows what it was
    /// doing.
    pub fn page_runtime(&mut self, id: ContentId) -> Option<&mut TabRuntime> {
        if self.page_outside(id).is_some() {
            return self.page_outside_mut(id).map(|p| &mut p.runtime);
        }
        let tab = self.content_to_tab.get(&id)?.clone();
        Some(self.runtime.entry(tab).or_default())
    }

    /// Record page `id`'s new title (`EngineEvent::TitleChanged`). An
    /// unread count in it (`(3) WhatsApp`) goes to the tab's runtime, for
    /// the bubble on its row or tile, and stays out of the tab's title and
    /// the history: those are saved and synced, and a count there would be
    /// stale. A renamed tab keeps its name and still gets the count. The
    /// peek and the mini windows show their page's title as it is and keep
    /// the count for when they are kept as a tab (`keep_page`).
    pub fn set_page_title(&mut self, id: ContentId, title: &str) {
        if let Some(p) = self.page_outside_mut(id) {
            title.clone_into(&mut p.title);
        }
        let (count, title) = split_unread(title);
        self.record_title(id, &title);
        if let Some(rt) = self.page_runtime(id) {
            rt.unread_count = count;
        }
        let Some(tab) = self.content_to_tab.get(&id).cloned() else {
            return;
        };
        if let Some(t) = self.find_tab_mut(&tab)
            && !t.custom_title
            && !title.is_empty()
        {
            t.title = title.into_owned();
        }
    }

    /// Record what page `id` plays now (`EngineEvent::MediaChanged`), and
    /// tell whether a sidebar shows the change. A sidebar shows a page's
    /// media in two places: the speaker on its tab's row while it plays
    /// sound (`Rows.tsx`), and the media bar, which lists the tabs that are
    /// not on screen in its window (`App.tsx`). A muted video that starts
    /// and stops in the tab on screen, as a feed's videos do while it
    /// scrolls, shows in neither: the next state the sidebar gets carries
    /// it. Neither does the media of a page outside the sidebar (the peek,
    /// a mini window, a phone).
    pub fn set_media(&mut self, id: ContentId, media: Option<MediaState>) -> bool {
        let sound = |m: &Option<MediaState>| m.as_ref().is_some_and(|m| m.playing && !m.silent);
        let outside = self.page_outside(id).is_some();
        let Some(rt) = self.page_runtime(id) else {
            return false;
        };
        let before = std::mem::replace(&mut rt.media, media);
        if outside || before == rt.media {
            return false;
        }
        if sound(&before) != sound(&rt.media) {
            return true;
        }
        // With another window, its media bar lists the tab.
        let on_screen =
            (self.content_to_tab.get(&id)).is_some_and(|tab| self.visible_panes().contains(tab));
        !on_screen || !self.views.is_empty()
    }

    /// The tabs a page that shares a tab could share instead, as with
    /// Chromium's "Share this tab instead": the loaded tabs of that page's
    /// profile (the share dialog offers no others), except the shared one
    /// and the sharing one, which would show the meeting in the meeting.
    pub fn share_targets(&self) -> Vec<&str> {
        // `None` for a page that is no tab (the peek, a mini window).
        let profile = |id: &str| self.find_tab(id).map(|_| self.profile_for_tab(id));
        let sharing: Vec<Option<String>> = (self.runtime.iter())
            .filter(|(_, rt)| rt.sharing)
            .filter_map(|(id, _)| profile(id))
            .collect();
        if sharing.is_empty() {
            return Vec::new();
        }
        let mut targets: Vec<&str> = (self.runtime.iter())
            .filter(|(_, rt)| rt.loaded && !rt.shared && !rt.sharing)
            .filter(|(id, _)| profile(id).is_some_and(|p| sharing.contains(&p)))
            .map(|(id, _)| id.as_str())
            .collect();
        targets.sort_unstable();
        targets
    }

    /// Turn the peek into a Today tab of the active space, reusing its
    /// window and what is known about its page. Returns the tab's id.
    pub fn keep_peek(&mut self) -> Option<Id> {
        let p = self.take_peek()?;
        let space = self.keep_space(&p.profile, &self.active_space);
        Some(self.keep_page(p, &space))
    }

    /// The spaces a mini window's "Open in" offers, `(id, title)`: the one
    /// a kept page goes to without a space chosen (`keep_mini`) first, the
    /// others in the sidebar's order. Not the private space: a page from
    /// elsewhere would not be private there. While it is in front, the
    /// space that stands in for it comes first.
    pub fn mini_spaces(&self) -> Vec<(Id, String)> {
        let mut spaces: Vec<(Id, String)> = (self.sidebar.spaces.iter())
            .filter(|sp| !self.is_private_space(&sp.id))
            .map(|sp| (sp.id.clone(), sp.title.clone()))
            .collect();
        let front = self.lasting_space(&self.active_space);
        if let Some(i) = spaces.iter().position(|(id, _)| *id == front) {
            spaces[..=i].rotate_right(1);
        }
        spaces
    }

    /// Turn the mini window's page in window `content` into a Today tab of
    /// space `space`, or when `None` of the one the window opened for
    /// (`Peek::space`), like a kept peek. The active space takes it when
    /// there is no such space. Returns the tab's id.
    pub fn keep_mini(&mut self, content: ContentId, space: Option<&str>) -> Option<Id> {
        let pos = self.minis.iter().position(|m| m.content == content)?;
        let page = self.minis.remove(pos);
        let space = (space.or(page.space.as_deref()))
            .filter(|sp| self.space(sp).is_some())
            .map_or_else(|| self.active_space.clone(), str::to_owned);
        let space = self.keep_space(&page.profile, &space);
        Some(self.keep_page(page, &space))
    }

    /// A new Today tab for `url`, opened by a page of profile `opener` (or a
    /// link from another app to a favorite's site, in its own profile; none:
    /// by the user or another app) while the active space is in
    /// front. The tab runs in the opener's profile and stays on its side of
    /// the private space's border (`keep_space`): a private page's tab goes
    /// to the private space, also when another space is in front. None for
    /// a private page whose space is closed: its pages are closing, and
    /// nothing of it opens elsewhere.
    pub fn open_tab_from(&mut self, opener: Option<&str>, url: &str, title: &str) -> Option<Id> {
        let private = opener.is_some_and(|p| self.private_profiles.contains(p));
        if private && self.private_space.is_none() {
            return None;
        }
        let space = opener.map_or_else(
            || self.active_space.clone(),
            |p| self.keep_space(p, &self.active_space),
        );
        let id = self.new_today_tab(&space, url, title);
        // An override only when it differs from the space's profile. A tab
        // of the private space otherwise keeps the profile it was made with
        // (`new_today_tab`).
        let space_profile = self.space(&space).map(|sp| sp.profile_id.clone());
        if let Some(p) = opener.filter(|p| Some(*p) != space_profile.as_deref())
            && let Some(t) = self.find_tab_mut(&id)
        {
            t.profile_id = Some(p.to_string());
        }
        Some(id)
    }

    /// The tab whose row shows tab `tab` in space `sp`: the tab itself, or
    /// for a page of a split, the split's row there (`split_row`).
    pub fn row_of(&self, sp: &Space, tab: &str) -> Option<Id> {
        let tab = tab.to_string();
        match self.splits.iter().find(|t| t.contains(&tab)) {
            Some(split) => split_row(sp, split),
            None => Some(tab),
        }
    }

    /// Tab `id`, just opened in Today by the page of tab `opener`, goes
    /// below that tab's row when both are in the Today list of one space (a
    /// pinned tab's or a favorite's new tab stays with the other new tabs,
    /// as does one that went to another space): into the row's tree, at the
    /// end of its branch, when the row grows one (`grows_tree`), else where
    /// Settings → Links says. A split the opener is in is one row, at its
    /// first page with a row in the space (`split_row`): the tab goes below
    /// it, or stays with the other new tabs when that row is a pinned one.
    /// Without a tree, the tabs the row's pages opened before, and the tabs
    /// those opened, stay between, so links opened one after the other read
    /// from the top down.
    pub fn place_below_opener(&mut self, id: &str, opener: &str) {
        if id == opener {
            return;
        }
        let has = |sp: &Space, tab: &str| sp.today.iter().any(|t| t.id == tab);
        let Some(space) =
            (self.sidebar.spaces.iter()).position(|sp| has(sp, id) && has(sp, opener))
        else {
            return;
        };
        let sp = &self.sidebar.spaces[space];
        let split = (self.splits.iter()).find(|t| t.contains(&opener.to_string()));
        let pages = split.map_or_else(|| vec![opener.to_string()], SplitNode::ids);
        let row = split.map_or_else(|| Some(opener.to_string()), |t| split_row(sp, t));
        let Some(at) = row.and_then(|r| sp.today.iter().position(|t| t.id == r)) else {
            return;
        };
        let tree = self.grows_tree(&sp.today[at]);
        if !tree && self.settings.new_tab_place != NewTabPlace::Below {
            return;
        }
        // Opened by one of the row's pages, or by a tab opened so. Bounded,
        // should the chain ever loop.
        let opened_from_row = |tab: &str| {
            let opener_of = |t: &str| self.runtime.get(t).and_then(|rt| rt.opener.as_deref());
            std::iter::successors(opener_of(tab), |o| opener_of(o))
                .take(self.runtime.len())
                .any(|o| pages.iter().any(|p| p == o))
        };
        // A split's other pages show no row, so they end nothing.
        let no_row = |tab: &Id| {
            (self.splits.iter()).any(|t| t.contains(tab) && split_row(sp, t).as_ref() != Some(tab))
        };
        let to = if tree {
            trees::branch_end(&sp.today, at)
        } else {
            let mut to = trees::branch_end(&sp.today, at);
            while (sp.today.get(to)).is_some_and(|t| opened_from_row(&t.id) || no_row(&t.id)) {
                to += 1;
            }
            to
        };
        let Some(from) = sp.today.iter().position(|t| t.id == id) else {
            return;
        };
        // Below the row's tab, or beside it in the tree it is in.
        let parent = if tree {
            Some(sp.today[at].id.clone())
        } else {
            sp.today[at].tree_parent.clone()
        };
        let today = &mut self.sidebar.spaces[space].today;
        let mut tab = today.remove(from);
        tab.tree_parent = parent;
        today.insert(if from < to { to - 1 } else { to }, tab);
        self.runtime.entry(id.to_string()).or_default().opener = Some(opener.to_string());
    }

    /// Page `p` becomes a new Today tab of space `space`: its window
    /// and what is known about it carry over, and it stays in its profile
    /// (its page already runs there), also when that is not the space's.
    /// The tab's title comes without the page's unread count, which its
    /// runtime already holds (`set_page_title`).
    fn keep_page(&mut self, p: Peek, space: &str) -> Id {
        let id = self.new_today_tab(space, &p.url, &split_unread(&p.title).1);
        let space_profile = self.space(space).map(|sp| sp.profile_id.clone());
        if space_profile.as_deref() != Some(p.profile.as_str())
            && let Some(t) = self.find_tab_mut(&id)
        {
            t.profile_id = Some(p.profile.clone());
        }
        self.content_to_tab.insert(p.content, id.clone());
        self.runtime.insert(id.clone(), p.runtime);
        id
    }

    pub fn find_tab_mut(&mut self, id: &str) -> Option<&mut TabItem> {
        let favorites = &mut self.sidebar.favorites;
        if let Some(at) = favorites.iter().position(|f| f.tab.id == id) {
            return Some(&mut favorites[at].tab);
        }
        for s in &mut self.sidebar.spaces {
            if let Some(t) = s.today.iter_mut().find(|t| t.id == id) {
                return Some(t);
            }
            if let Some(t) = find_in_tree_mut(&mut s.pinned, id) {
                return Some(t);
            }
        }
        None
    }

    /// The pages of tabs and the place of each one's tab among all tabs of
    /// the sidebar, as it lists them (`SidebarSnapshot::all_tabs`): the
    /// order of the tabs to extensions (`Engine::set_tab_order`).
    pub fn page_places(&self) -> HashMap<ContentId, i32> {
        let places: HashMap<&str, i32> = (self.sidebar.all_tabs())
            .zip(0..)
            .map(|(t, place)| (t.id.as_str(), place))
            .collect();
        (self.content_to_tab.iter())
            .filter_map(|(page, tab)| Some((*page, *places.get(tab.as_str())?)))
            .collect()
    }

    /// The place of tab `id` among all tabs of the sidebar (`page_places`).
    pub fn tab_place(&self, id: &str) -> Option<i32> {
        (self.sidebar.all_tabs().zip(0..)).find_map(|(t, place)| (t.id == id).then_some(place))
    }

    /// Ordered tabs of the active space as shown: pinned (depth first) then
    /// Today. Without the pinned tabs that open as web panels: the order
    /// is for going from tab to tab, and those are none to go to.
    pub fn visible_tab_ids(&self) -> Vec<Id> {
        let s = self.active_space();
        s.pinned
            .iter()
            .flat_map(SidebarNode::tabs)
            .filter(|t| !t.panel)
            .chain(s.today.iter())
            .map(|t| t.id.clone())
            .collect()
    }

    /// The tab to bring to the front after closing `tab_id`, or `None` to
    /// leave no tab in front.
    ///
    /// `closing` is what closes with `tab_id` (its kept split, else just
    /// `tab_id`), `with` the other tabs closed at the same time: none of
    /// them is chosen. Nor is a pinned tab or favorite whose page is not
    /// loaded: it would load only to fill the space.
    ///
    /// From a sidebar row, the nearest row below that can be chosen, else
    /// the nearest above, else another page on screen. From a tab with no
    /// row (a favorite, or a page of another space in the split), another
    /// page on screen, else the first row that can be chosen.
    pub fn tab_after_close(&self, tab_id: &str, closing: &[Id], with: &[Id]) -> Option<Id> {
        self.tab_after(tab_id, closing, with, true)
    }

    /// The tab to bring to the front after unloading `tab_id` (with
    /// `closing`, as for `tab_after_close`) while its row stays: only a tab
    /// whose page is loaded, a Today tab too, so that unloading one page
    /// loads no other. `None` leaves no tab in front.
    pub fn tab_after_unload(&self, tab_id: &str, closing: &[Id]) -> Option<Id> {
        self.tab_after(tab_id, closing, &[], false)
    }

    /// `tab_after_close`, or with `wake_today` false `tab_after_unload`.
    fn tab_after(&self, tab_id: &str, closing: &[Id], with: &[Id], wake_today: bool) -> Option<Id> {
        let space = self.active_space();
        let stays = |t: &&Id| {
            !closing.contains(t)
                && !with.contains(t)
                && ((wake_today && space.today.iter().any(|x| &x.id == *t)) || self.has_page(t))
        };
        let order = self.visible_tab_ids();
        let panes = self.visible_panes();
        let on_screen = || panes.iter().find(stays);
        match order.iter().position(|t| t == tab_id) {
            Some(p) => (order[p..].iter().find(stays))
                .or_else(|| order[..p].iter().rev().find(stays))
                .or_else(on_screen),
            None => on_screen().or_else(|| order.iter().find(stays)),
        }
        .cloned()
    }

    /// The tab `Ctrl+Tab` (`forward`) or `Ctrl+Shift+Tab` goes to: the next
    /// or previous row of `visible_tab_ids`, wrapping around, past the tabs
    /// of closed folders and collapsed branches. From a tab with no row
    /// there (a favorite), the first or the last row.
    pub fn cycle_tab(&self, forward: bool) -> Option<Id> {
        let active = self.active_tab_id();
        let mut hidden = Vec::new();
        tabs_in_closed_folders(
            &self.active_space().pinned,
            &self.closed_folders,
            &mut hidden,
        );
        hidden.extend(trees::hidden_by_collapse(&self.active_space().today));
        // The active tab keeps its row, also in a closed folder: the round goes on from there.
        let order: Vec<Id> = (self.visible_tab_ids().into_iter())
            .filter(|t| Some(t.as_str()) == active || !hidden.contains(&t.as_str()))
            .collect();
        let n = order.len();
        let pos = active.and_then(|a| order.iter().position(|t| t == a));
        let next = match (pos, forward) {
            (Some(p), true) => (p + 1) % n,
            (Some(p), false) => (p + n - 1) % n,
            (None, true) => 0,
            (None, false) => n.checked_sub(1)?,
        };
        order.get(next).cloned()
    }

    /// Tab `id` was chosen: it is the latest of `recent_tabs`.
    pub fn note_tab_use(&mut self, id: &str) {
        self.recent_tabs.retain(|t| t != id);
        self.recent_tabs.insert(0, id.to_string());
        self.recent_tabs.truncate(RECENT_TABS);
    }

    /// The favorites and the tabs of the active space by last use, the
    /// latest first and the active tab before all: by their place in
    /// `recent_tabs`, then (after a restart, say) by `last_active_at`.
    pub fn tabs_by_last_use(&self) -> Vec<Id> {
        let space = self.active_space();
        // A web panel is no tab to switch to: it opens over one.
        let favorites = (self.sidebar.favorites.iter())
            .map(|f| &f.tab)
            .filter(|t| self.sidebar.favorite_shows(t, &space.id));
        let pinned = space.pinned.iter().flat_map(SidebarNode::tabs);
        let kept = favorites.chain(pinned).filter(|t| !t.panel);
        let mut tabs: Vec<&TabItem> = kept.chain(&space.today).collect();
        let active = self.active_tab_id();
        tabs.sort_by_key(|t| {
            let place = self.recent_tabs.iter().position(|r| *r == t.id);
            (
                Some(t.id.as_str()) != active,
                place.unwrap_or(usize::MAX),
                std::cmp::Reverse(t.last_active_at),
            )
        });
        tabs.into_iter().map(|t| t.id.clone()).collect()
    }

    /// One press of `Ctrl+Tab` (`forward`) or `Ctrl+Shift+Tab` by last use:
    /// the first begins a round on the tab used before the active one (or,
    /// backwards, the one used longest ago), each further one goes a tab
    /// on, around the `SWITCH_TABS` used last. False with fewer than two
    /// tabs: there is nothing to switch to.
    pub fn switch_tab(&mut self, forward: bool) -> bool {
        if let Some(round) = &mut self.switcher {
            let n = round.tabs.len();
            round.at = (round.at + if forward { 1 } else { n - 1 }) % n;
            return true;
        }
        let mut tabs = self.tabs_by_last_use();
        tabs.truncate(SWITCH_TABS);
        // The round begins on the active tab, the first of the list: unless
        // that tab is not in the list (a favorite this space does not
        // show). Then it begins on the tab used before, and one tab is
        // enough to switch to.
        let active = self.active_tab_id();
        let unlisted =
            active.is_some_and(|a| self.find_tab(a).is_some() && !tabs.iter().any(|t| t == a));
        if tabs.len() < if unlisted { 1 } else { 2 } {
            return false;
        }
        let from_active = usize::from(active.is_some() && !unlisted);
        let at = if forward { from_active } else { tabs.len() - 1 };
        static ROUNDS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let round = ROUNDS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.switcher = Some(TabSwitch { tabs, at, round });
        true
    }

    /// End the round of `Ctrl+Tab`: the tab it stands on, if it is still
    /// there and a tab to go to (not made a web panel meanwhile, nor a
    /// favorite of other spaces only). `None`
    /// without a round.
    pub fn end_tab_switch(&mut self) -> Option<Id> {
        let round = self.switcher.take()?;
        let chosen = round.tabs.get(round.at)?;
        // Still there, and still one this space shows: a favorite may have
        // been given to other spaces while the round went on.
        let shown = self.find_tab(chosen).is_some_and(|(space, tab)| {
            space.is_some() || self.sidebar.favorite_shows(tab, &self.active_space)
        });
        let still = shown && !self.is_web_panel(chosen);
        still.then(|| chosen.clone())
    }

    /// Remove a tab from wherever it is. Returns it and its space (None for
    /// favorites). A Today tab leaves its tree: the tabs that grew from it
    /// move up a level.
    pub fn take_tab(&mut self, id: &str) -> Option<(TabItem, Option<Id>)> {
        let favorites = &mut self.sidebar.favorites;
        if let Some(pos) = favorites.iter().position(|f| f.tab.id == id) {
            return Some((favorites.remove(pos).tab, None));
        }
        for s in &mut self.sidebar.spaces {
            if let Some(pos) = s.today.iter().position(|t| t.id == id) {
                trees::leave_tree(&mut s.today, pos);
                return Some((s.today.remove(pos), Some(s.id.clone())));
            }
            if let Some(SidebarNode::Tab(t)) =
                magnetite_core::sidebar::remove_from_tree(&mut s.pinned, id)
            {
                return Some((t, Some(s.id.clone())));
            }
        }
        None
    }

    /// The Today tabs of space `space` that Clear archives: all but `keep`
    /// and, when `keep` is a page of a split, the split's other pages, which
    /// share its row.
    pub fn today_to_clear(&self, space: &str, keep: Option<&str>) -> Vec<Id> {
        let kept = keep.map_or_else(Vec::new, |k| {
            let k = k.to_string();
            (self.splits.iter().find(|t| t.contains(&k))).map_or_else(|| vec![k], SplitNode::ids)
        });
        (self.space(space).iter())
            .flat_map(|sp| &sp.today)
            .filter(|t| !kept.contains(&t.id))
            .map(|t| t.id.clone())
            .collect()
    }

    /// A new tab of space `space_id`, at the end of Today that Settings
    /// names (`new_tabs_at`). In the private space it gets a profile of its
    /// own (`private.rs`).
    pub fn new_today_tab(&mut self, space_id: &str, url: &str, title: &str) -> Id {
        let id = new_id();
        let profile_id =
            (self.private_space.as_deref() == Some(space_id)).then(|| self.new_private_profile());
        let tab = TabItem {
            created_at: Some(now()),
            last_active_at: Some(now()),
            profile_id,
            ..TabItem::new(id.clone(), url, title)
        };
        let bottom = self.settings.new_tabs_at == TodayEnd::Bottom;
        if let Some(s) = self.space_mut(space_id) {
            s.today.insert(if bottom { s.today.len() } else { 0 }, tab);
        }
        id
    }

    /// The profile whose extension's page New Tab opens, if Settings has it
    /// open one (`new_tab_opens`): the active space's, where the tab goes.
    /// None for the command bar, and in the private space: its profiles live
    /// in memory, and Chromium shows no extension's page as their new tab
    /// page.
    pub fn new_tab_page_profile(&self) -> Option<&str> {
        let wanted = self.settings.new_tab_opens == NewTabOpens::Extension;
        (wanted && !self.is_private_space(&self.active_space))
            .then(|| self.active_space().profile_id.as_str())
    }

    /// Whether a space other than the private one runs in profile `id`:
    /// only there can New Tab open an extension's page.
    pub fn space_uses_profile(&self, id: &str) -> bool {
        let mut spaces = self.sidebar.spaces.iter();
        spaces.any(|sp| sp.profile_id == id && !self.is_private_space(&sp.id))
    }

    /// Whether tab `id` is in use out of sight: it has media, playing or
    /// paused, or is being shared.
    /// Such a tab is never unloaded or archived in the background, which
    /// would stop the music or the sharing.
    fn in_use(&self, id: &str) -> bool {
        (self.runtime.get(id)).is_some_and(|r| r.media.is_some() || r.shared)
    }

    /// The Today tabs to archive now: out of sight for longer than their
    /// space's auto-archive period (`archive_seconds`; counted from creation
    /// if never shown). Not the tabs in `active` (on screen, or the one a
    /// space returns to), not those with media or being shared, and not
    /// those kept active. None of a space whose period is "never".
    pub fn stale_today_tabs(&self, now: UnixSeconds, active: &HashSet<Id>) -> Vec<Id> {
        (self.sidebar.spaces.iter())
            .filter_map(|space| Some((space, self.archive_seconds(space)?)))
            .flat_map(|(space, period)| {
                space.today.iter().filter(move |t| {
                    now.saturating_sub(t.last_active_at.or(t.created_at).unwrap_or(now)) > period
                })
            })
            .filter(|t| !t.keep_active && !active.contains(&t.id) && !self.in_use(&t.id))
            .map(|t| t.id.clone())
            .collect()
    }

    /// After how many seconds out of sight a Today tab of `space` is
    /// archived: the space's own time if it has one, else Settings'. None
    /// for never (`NEVER_ARCHIVE`).
    fn archive_seconds(&self, space: &Space) -> Option<i64> {
        let hours = space
            .auto_archive_hours
            .unwrap_or(self.settings.auto_archive_hours);
        (hours != NEVER_ARCHIVE).then(|| i64::from(hours.max(1)) * 3600)
    }

    /// Give space `id` its own auto-archive time in hours (`NEVER_ARCHIVE`
    /// for never), or None to follow Settings again. False if there is no
    /// such space.
    pub fn set_space_archive_hours(&mut self, id: &str, hours: Option<u32>) -> bool {
        let Some(space) = self.space_mut(id) else {
            return false;
        };
        space.auto_archive_hours = hours.map(|h| h.max(1));
        true
    }

    /// The tabs to load at start (Settings: `load_pinned_at_start`), in
    /// sidebar order.
    pub fn tabs_to_load_at_start(&self) -> Vec<Id> {
        self.start_loads().map(|t| t.id.clone()).collect()
    }

    /// Whether tab `id` is (still) one to load at start.
    pub fn loads_at_start(&self, id: &str) -> bool {
        self.start_loads().any(|t| t.id == id)
    }

    /// The favorites and the pinned tabs of every space, if Settings asks
    /// to load them at start. Not web panels: they open over the page in
    /// front, not as tabs. Only web addresses: those the policy takes from
    /// stored data (no files, no pages of ours), as nobody chose to open
    /// them this time.
    fn start_loads(&self) -> impl Iterator<Item = &TabItem> {
        let on = self.settings.load_pinned_at_start;
        let favorites = (self.sidebar.favorites.iter()).map(|f| &f.tab);
        let pinned = (self.sidebar.spaces.iter())
            .flat_map(|space| space.pinned.iter().flat_map(SidebarNode::tabs));
        favorites.chain(pinned).filter(move |t| {
            on && !t.panel && crate::url_policy::allowed(&t.url, crate::url_policy::Source::Stored)
        })
    }

    /// The tabs whose page is to be unloaded now: out of sight for longer
    /// than the unload time of the settings (0: never). Only Today tabs, and
    /// the same ones are spared as in `stale_today_tabs`: favorites and
    /// pinned tabs are the pages one comes back to all day, so they stay
    /// ready.
    pub fn tabs_to_unload(&self, now: UnixSeconds, active: &HashSet<Id>) -> Vec<Id> {
        let limit = match self.settings.unload_minutes {
            0 => return Vec::new(),
            minutes => i64::from(minutes) * 60,
        };
        (self.idle_pages(now, active).into_iter())
            .filter(|(_, last_active)| now - last_active > limit)
            .map(|(id, _)| id)
            .collect()
    }

    /// The tabs whose page is to be unloaded because the system is short of
    /// memory, whatever the unload time of the settings: at a warning the
    /// half that was out of sight the longest (at least one), at the
    /// critical level all that `tabs_to_unload` could ever pick.
    pub fn tabs_to_unload_under_pressure(
        &self,
        level: MemoryPressure,
        now: UnixSeconds,
        active: &HashSet<Id>,
    ) -> Vec<Id> {
        let mut idle = self.idle_pages(now, active);
        idle.sort_by_key(|(_, last_active)| *last_active);
        let count = match level {
            MemoryPressure::Warning => idle.len().div_ceil(2),
            MemoryPressure::Critical => idle.len(),
        };
        idle.into_iter().take(count).map(|(id, _)| id).collect()
    }

    /// The tabs with a page that may be unloaded, each with the time it was
    /// last on screen (`now` if never).
    fn idle_pages(&self, now: UnixSeconds, active: &HashSet<Id>) -> Vec<(Id, UnixSeconds)> {
        (self.runtime.iter())
            .filter(|(id, r)| r.content.is_some() && !active.contains(*id) && !self.in_use(id))
            .filter_map(|(id, _)| {
                let tab = (self.sidebar.spaces.iter())
                    .flat_map(|space| space.today.iter())
                    .find(|t| t.id == *id)?;
                (!tab.keep_active).then(|| (id.clone(), tab.last_active_at.unwrap_or(now)))
            })
            .collect()
    }

    /// The pages never archived or unloaded by themselves, in every window:
    /// those on screen (all of a split's) and the tab each other space
    /// returns to.
    pub fn pages_in_use(&self) -> HashSet<Id> {
        let mut active: HashSet<Id> = self.active_tab.values().cloned().collect();
        active.extend(self.visible_panes());
        active.extend(self.web_panel.clone());
        for view in self.views.values() {
            active.extend(view.active_tab.values().cloned());
            active.extend(view.web_panel.clone());
            if let Some(front) = view.active_tab.get(&view.active_space) {
                let split = self.live_splits().find(|t| t.contains(front));
                active.extend(split.into_iter().flat_map(|t| t.ids()));
            }
        }
        active
    }

    /// Close tab `id` into the archive. Tabs of private profiles just close
    /// (nothing of them is kept), and so do the pages `closes_unkept` names.
    /// Returns its page window, if it had one, for the caller to close.
    pub fn archive_tab(&mut self, id: &str) -> Option<ContentId> {
        let private = self.is_private_tab(id);
        if let Some((mut tab, space)) = self.take_tab(id)
            && !private
            && !closes_unkept(&tab.url)
        {
            // It comes back as a Today tab, which has no home page (a pinned
            // tab gets here when its space is deleted), and as one that may
            // sleep: closing it ended "Keep active".
            tab.home_url = None;
            tab.keep_active = false;
            tab.end_panel();
            let archived_at = now();
            // A favorite has no space: it comes back in the one in front,
            // never the private one, which keeps nothing.
            let space = space.unwrap_or_else(|| self.lasting_space(&self.active_space));
            self.archive.push(ArchivedTab {
                tab,
                space_id: space,
                archived_at,
                other: magnetite_core::Other::new(),
            });
            self.closed_here.push((id.to_string(), archived_at));
            if let Some(run) = &mut self.closing_together {
                run.push((id.to_string(), archived_at));
            }
            let over = self.closed_here.len().saturating_sub(CLOSED_HERE_KEPT);
            self.closed_here.drain(..over);
        }
        self.forget_tab(id)
    }

    /// The tabs archived from now until `end_closing_together` are closed
    /// in one go: "Reopen closed tab" brings them back together.
    pub fn begin_closing_together(&mut self) {
        self.closing_together = Some(Vec::new());
    }

    /// The end of `begin_closing_together`. `order`: the tabs as they stood
    /// in the sidebar, whatever the order they were closed in; they come
    /// back in it. One tab alone is no run.
    pub fn end_closing_together(&mut self, order: &[Id]) {
        let Some(mut run) = self.closing_together.take() else {
            return;
        };
        if run.len() < 2 {
            return;
        }
        let place = |key: &magnetite_core::archive::Key| order.iter().position(|id| *id == key.0);
        run.sort_by_key(place);
        self.closed_together.push(run);
        let over = (self.closed_together.len()).saturating_sub(CLOSED_TOGETHER_KEPT);
        self.closed_together.drain(..over);
    }

    /// "Reopen closed tab": restore the record this device archived last
    /// that is still in the archive (`closed_here`), and with it the others
    /// it was closed in one go with (`closed_together`), in the order they
    /// stood in. A tab closed on another device comes back from the archive
    /// view or the command bar only, also when this device closed it once
    /// before. Returns the restored tabs, the one closed last first.
    pub fn reopen_closed_here(&mut self) -> Vec<Id> {
        while let Some(last) = self.closed_here.pop() {
            let run = (self.closed_together.iter())
                .rposition(|run| run.contains(&last))
                .map(|at| self.closed_together.remove(at));
            // Each lands on top of Today: the lowest one first.
            let keys =
                run.map_or_else(|| vec![last.clone()], |run| run.into_iter().rev().collect());
            let mut restored = Vec::new();
            for key in &keys {
                self.closed_here.retain(|k| k != key);
                let record = |a: &ArchivedTab| a.key() == *key;
                let pos = self.archive.iter().rposition(record);
                if let Some(id) = pos.and_then(|pos| self.restore_archived(pos)) {
                    restored.push(id);
                }
            }
            if !restored.is_empty() {
                // The one to bring to the front: the one closed last.
                restored.sort_by_key(|id| *id != last.0);
                return restored;
            }
        }
        Vec::new()
    }

    /// Archive pinned tab `id` (`remove_pinned`) at the page it was pinned
    /// for, not at the one it was left on. Its own title names that page only
    /// while it is loaded there: closing a pinned tab takes it home and keeps
    /// the last page's title. Otherwise it takes the page's title from the
    /// history of the tab's profile, or none. A title the user gave stays.
    pub fn archive_pinned(&mut self, id: &str) -> Option<ContentId> {
        let home = self.find_tab(id).and_then(|(_, t)| t.home_url.clone());
        if let Some(home) = home {
            let page = page_of(&home);
            let loaded = self.runtime.get(id).is_some_and(|r| r.loaded);
            let profile = self.history_profile(self.profile_for_tab(id).as_deref());
            let known = (self.history.newest(&profile))
                .find(|v| page_of(&v.url) == page && !v.title.is_empty())
                .map(|v| v.title.clone());
            if let Some(t) = self.find_tab_mut(id) {
                let own = loaded && page_of(&t.url) == page;
                t.url = home;
                if !t.custom_title && !own {
                    t.title = known.unwrap_or_default();
                }
            }
        }
        self.archive_tab(id)
    }

    /// Remove favorite `id` (Settings → Favorites): archived at its address,
    /// as a removed pinned tab is (`archive_pinned`), unless it runs in a
    /// private profile. Then nothing of it is kept, and the profile goes as
    /// well once nothing else uses it: its name carries the site's. Returns
    /// its page window, if it had one, for the caller to close.
    pub fn remove_favorite(&mut self, id: &str) -> Option<ContentId> {
        // It ran in the profile of its list: the record keeps that one, so
        // it comes back signed in as it was, whatever space it comes back
        // in. Only a favorite is for some spaces and not others.
        let profile = self.profile_for_tab(id);
        if let Some(tab) = self.find_tab_mut(id) {
            if tab.profile_id.is_none() {
                tab.profile_id = profile;
            }
            tab.only_in.clear();
        }
        let content = self.archive_pinned(id);
        self.normalise_favorites();
        self.prune_private_profiles();
        content
    }

    /// Take the archive record at `pos` back into Today of its space (the
    /// active space if that one is gone, the space beside the private one if
    /// that is the active one). Returns the tab's id. A tab that
    /// is in the sidebar again (a sync brought it back) is not added a second
    /// time, and a profile of its own that no longer exists is dropped: with
    /// it the tab would count as private and be gone at the next start.
    pub fn restore_archived(&mut self, pos: usize) -> Option<Id> {
        if pos >= self.archive.len() {
            return None;
        }
        let ArchivedTab {
            mut tab, space_id, ..
        } = self.archive.remove(pos);
        let id = tab.id.clone();
        if self.find_tab(&id).is_some() {
            return Some(id);
        }
        let known = |p: &Id| self.sidebar.profiles.iter().any(|x| &x.id == p);
        if tab.profile_id.as_ref().is_some_and(|p| !known(p)) {
            tab.profile_id = None;
        }
        // Never the private space: an archived tab was not one of it, and
        // would run there in a profile that is kept.
        let space = if self.space(&space_id).is_some() {
            space_id
        } else {
            self.lasting_space(&self.active_space)
        };
        let sp = self.space_mut(&space)?;
        // A profile of its own only where it is not the space's.
        if tab.profile_id.as_ref() == Some(&sp.profile_id) {
            tab.profile_id = None;
        }
        sp.today.insert(0, tab);
        Some(id)
    }

    /// Delete archived tabs older than the retention period
    /// (`Settings::archive_days`; 0: none, they are kept). True if any went.
    pub fn prune_archive(&mut self, now: UnixSeconds) -> bool {
        if self.settings.archive_days == 0 {
            return false;
        }
        let keep = i64::from(self.settings.archive_days.min(MAX_ARCHIVE_DAYS)) * 86_400;
        let before = self.archive.len();
        self.archive
            .retain(|a| now.saturating_sub(a.archived_at) <= keep);
        self.archive.len() != before
    }

    /// Drop what is kept about a tab that left the sidebar: its page, its
    /// place in a split and as a space's active tab. Returns its page window
    /// for the caller to close.
    pub(super) fn forget_tab(&mut self, id: &str) -> Option<ContentId> {
        let content = self.runtime.remove(id).and_then(|r| r.content);
        if let Some(c) = content {
            self.content_to_tab.remove(&c);
        }
        self.split_remove(id);
        for tabs in self.active_tab.values_mut() {
            if tabs == id {
                tabs.clear();
            }
        }
        self.active_tab.retain(|_, t| !t.is_empty());
        content
    }

    /// Add a space after the others (before the private space, which stays
    /// last while it is open), with the star icon (unless `icon` names
    /// another glyph) and a violet colour, running in `profile` (`None`: the
    /// default profile). Returns its id, or why it was not added: the
    /// profile chosen is gone, is one of the private space's, or is private
    /// (a space never is: private browsing is the private space's).
    pub fn new_space(
        &mut self,
        title: &str,
        icon: Option<String>,
        profile: Option<ChosenProfile>,
    ) -> Result<Id, &'static str> {
        let title = match title.trim() {
            "" => magnetite_ui::t!("app.names.new_space"),
            title => title,
        };
        // A space is never private: private browsing is the private space's.
        let private = |id: &str| (self.sidebar.profiles.iter()).any(|p| p.id == id && p.ephemeral);
        match &profile {
            Some(ChosenProfile::Private) => {
                return Err(magnetite_ui::t!("app.errors.space_not_private"));
            }
            Some(ChosenProfile::Id(id)) if private(id) => {
                return Err(magnetite_ui::t!("app.errors.space_not_private"));
            }
            _ => {}
        }
        let profile_id = self.chosen_profile(profile, title)?;
        let id = new_id();
        let space = Space {
            id: id.clone(),
            title: title.into(),
            icon: icon.or_else(|| Some("✦".into())),
            icon_image: None,
            accent: Some(Color {
                red: 0.55,
                green: 0.5,
                blue: 1.0,
            }),
            profile_id,
            shortcut: None,
            auto_archive_hours: None,
            pinned: vec![],
            today: vec![],
            bookmarks: vec![],
            other: magnetite_core::Other::new(),
        };
        let spaces = &self.sidebar.spaces;
        let at = spaces.iter().position(|sp| self.is_private_space(&sp.id));
        let at = at.unwrap_or(spaces.len());
        self.sidebar.spaces.insert(at, space);
        Ok(id)
    }

    /// Delete space `id` (never the last one). Its tabs go to the archive
    /// like closed ones (`archive_tab`, so a private profile's leave nothing
    /// behind). Returns the page windows to close.
    pub fn delete_space(&mut self, id: &str) -> Vec<ContentId> {
        // The private space does not count: it is gone at the next start.
        let private = usize::from(self.private_space.is_some());
        if self.sidebar.spaces.len() - private <= 1 && !self.is_private_space(id) {
            return vec![];
        }
        let Some(space) = self.space(id) else {
            return vec![];
        };
        let tabs: Vec<Id> = space
            .pinned
            .iter()
            .flat_map(SidebarNode::tabs)
            .chain(space.today.iter())
            .map(|t| t.id.clone())
            .collect();
        let contents = tabs.iter().filter_map(|t| self.archive_tab(t)).collect();
        self.sidebar.spaces.retain(|sp| sp.id != id);
        // A space kept on this device stays so for its tabs in the archive:
        // they must not sync now that it is gone (`archived_here_only`).
        if !self.archive.iter().any(|a| a.space_id == id) {
            self.unsynced_spaces.remove(id);
        }
        self.active_tab.remove(id);
        if self.active_space == id {
            self.active_space = self.sidebar.spaces[0].id.clone();
        }
        // A private profile made for this space has nothing left to do.
        self.prune_private_profiles();
        contents
    }

    /// Put space `id` at `index` of the spaces, counted without it (past the
    /// end: last). The current space stays the current one.
    pub fn move_space(&mut self, id: &str, index: usize) {
        let spaces = &mut self.sidebar.spaces;
        if let Some(from) = spaces.iter().position(|sp| sp.id == id) {
            let space = spaces.remove(from);
            spaces.insert(index.min(spaces.len()), space);
        }
    }
}

/// Pages whose tabs close without going to the archive: Magnetite's own
/// (Settings, the welcome page) and extensions' pages. There is nothing in
/// them to come back to. The sidebar's `closesUnkept` follows this.
fn closes_unkept(url: &str) -> bool {
    url.starts_with("magnetite://") || url.starts_with("chrome-extension://")
}

/// The tabs in `nodes` that a closed folder (one of `closed`) hides, also
/// in folders within it, added to `out`.
fn tabs_in_closed_folders<'a>(
    nodes: &'a [SidebarNode],
    closed: &HashSet<Id>,
    out: &mut Vec<&'a str>,
) {
    for node in nodes {
        if let SidebarNode::Folder(f) = node {
            if closed.contains(&f.id) {
                out.extend(node.tabs().map(|t| t.id.as_str()));
            } else {
                tabs_in_closed_folders(&f.children, closed, out);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::testing::{loaded, state, tab};

    #[test]
    fn closing_the_last_today_tab_does_not_wake_an_unloaded_pinned_tab() {
        let s = state();
        let all: Vec<Id> = ["a", "b", "c"].map(String::from).into();
        assert_eq!(s.tab_after_close("c", &["c".into()], &all), None);
    }

    #[test]
    fn closing_the_last_today_tab_passes_an_unloaded_pinned_tab_for_a_loaded_one() {
        // Rows: pinned p (loaded), q, then Today a, b, c.
        let mut s = state();
        s.sidebar.spaces[0].pinned.push(SidebarNode::Tab(tab("q")));
        loaded(&mut s, "p");
        let all: Vec<Id> = ["a", "b", "c"].map(String::from).into();
        assert_eq!(
            s.tab_after_close("c", &["c".into()], &all).as_deref(),
            Some("p")
        );
    }

    /// Split `first` | `second`.
    fn pair(first: &str, second: &str) -> SplitNode<Id> {
        let mut t = SplitNode::pane(first.to_string());
        let side = magnetite_core::split::Side::Right;
        t.insert(&first.to_string(), second.to_string(), side);
        t
    }

    #[test]
    fn unloading_the_tab_in_front_wakes_no_unloaded_today_tab() {
        // Rows: pinned p, then Today a, b, c; b is unloaded by hand.
        let mut s = state();
        let after = |s: &AppState| s.tab_after_unload("b", &["b".into()]);
        assert_eq!(after(&s), None, "no other page is loaded");
        loaded(&mut s, "a");
        assert_eq!(after(&s).as_deref(), Some("a"), "the loaded row above");
        loaded(&mut s, "c");
        assert_eq!(
            after(&s).as_deref(),
            Some("c"),
            "the loaded row below first"
        );
        // Closing it would have woken c either way.
        s.runtime.remove("c");
        assert_eq!(
            s.tab_after_close("b", &["b".into()], &[]).as_deref(),
            Some("c")
        );
    }

    #[test]
    fn the_nearest_row_comes_before_a_loaded_pinned_tab() {
        let mut s = state();
        loaded(&mut s, "p");
        let after = |s: &AppState, t: &str| s.tab_after_close(t, &[t.into()], &[]);
        assert_eq!(after(&s, "c").as_deref(), Some("b"));
        assert_eq!(after(&s, "a").as_deref(), Some("b"));
    }

    #[test]
    fn a_pinned_tab_whose_page_was_closed_is_not_open() {
        // Unloaded, it keeps its runtime entry, without a page.
        let mut s = state();
        s.runtime
            .insert("p".into(), crate::state::TabRuntime::default());
        let all: Vec<Id> = ["a", "b", "c"].map(String::from).into();
        assert_eq!(s.tab_after_close("c", &["c".into()], &all), None);
    }

    #[test]
    fn closing_a_pinned_tab_skips_the_unloaded_pinned_tabs_beside_it() {
        // Rows: pinned p, q, then Today a, b, c.
        let mut s = state();
        s.sidebar.spaces[0].pinned.push(SidebarNode::Tab(tab("q")));
        let today: Vec<Id> = ["a", "b", "c"].map(String::from).into();
        assert_eq!(
            s.tab_after_close("p", &["p".into()], &[]).as_deref(),
            Some("a")
        );
        assert_eq!(s.tab_after_close("q", &["q".into()], &today), None);
        // Loaded, they come forward or back as any row does.
        loaded(&mut s, "q");
        assert_eq!(
            s.tab_after_close("p", &["p".into()], &[]).as_deref(),
            Some("q")
        );
        loaded(&mut s, "p");
        assert_eq!(
            s.tab_after_close("q", &["q".into()], &today).as_deref(),
            Some("p")
        );
    }

    #[test]
    fn closing_the_last_today_tab_of_a_split_shows_its_other_page() {
        // Split f | c, f a loaded favorite; a and b close with c.
        let mut s = state();
        crate::state::testing::favorite(&mut s, tab("f"));
        loaded(&mut s, "f");
        s.splits = vec![pair("f", "c")];
        let space = s.active_space.clone();
        s.active_tab.insert(space, "c".into());
        let ab: Vec<Id> = ["a", "b"].map(String::from).into();
        assert_eq!(
            s.tab_after_close("c", &["c".into()], &ab).as_deref(),
            Some("f")
        );
    }

    #[test]
    fn closing_a_kept_split_skips_all_its_pages() {
        let s = state();
        let ab: Vec<Id> = ["a", "b"].map(String::from).into();
        let bc: Vec<Id> = ["b", "c"].map(String::from).into();
        assert_eq!(s.tab_after_close("a", &ab, &[]).as_deref(), Some("c"));
        assert_eq!(s.tab_after_close("b", &bc, &[]).as_deref(), Some("a"));
        assert_eq!(s.tab_after_close("c", &bc, &["a".into()]), None);
    }

    #[test]
    fn closing_a_favorite_goes_to_a_page_on_screen_else_the_first_open_row() {
        let mut s = state();
        crate::state::testing::favorite(&mut s, tab("f"));
        let space = s.active_space.clone();
        s.active_tab.insert(space, "f".into());
        let f: Vec<Id> = vec!["f".into()];
        // Alone on screen: the first row that is open, never unloaded p.
        assert_eq!(s.tab_after_close("f", &f, &[]).as_deref(), Some("a"));
        loaded(&mut s, "p");
        assert_eq!(s.tab_after_close("f", &f, &[]).as_deref(), Some("p"));
        // In a split, the other page on screen, before any row.
        s.splits = vec![pair("f", "c")];
        assert_eq!(s.tab_after_close("f", &f, &[]).as_deref(), Some("c"));
        // That page closing too: back to the rows.
        assert_eq!(
            s.tab_after_close("f", &f, &["c".into()]).as_deref(),
            Some("p")
        );
    }

    #[test]
    fn favorites_and_pinned_tabs_load_at_start_when_asked_but_not_panels_or_files() {
        let mut s = state();
        let profile = s.sidebar.spaces[0].profile_id.clone();
        s.sidebar.favorites = (vec![
            tab("f"),
            TabItem {
                panel: true,
                ..tab("w")
            },
            TabItem::new("l", "file:///home/me/notes.html", "l"),
        ]
        .into_iter())
        .map(|tab| magnetite_core::Favorite {
            profile_id: profile.clone(),
            tab,
        })
        .collect();
        assert_eq!(s.tabs_to_load_at_start(), Vec::<Id>::new());
        s.settings.load_pinned_at_start = true;
        assert_eq!(s.tabs_to_load_at_start(), ["f", "p"]);
        assert!(s.loads_at_start("p") && !s.loads_at_start("w") && !s.loads_at_start("a"));
    }

    #[test]
    fn tab_cycling_wraps_and_starts_at_the_ends_from_a_favorite() {
        let mut s = state();
        // Rows: pinned p, then Today a, b, c; b is active.
        assert_eq!(s.cycle_tab(true).as_deref(), Some("c"));
        assert_eq!(s.cycle_tab(false).as_deref(), Some("a"));
        let space = s.active_space.clone();
        s.active_tab.insert(space.clone(), "c".into());
        assert_eq!(s.cycle_tab(true).as_deref(), Some("p"), "wraps around");
        crate::state::testing::favorite(&mut s, tab("fav"));
        s.active_tab.insert(space, "fav".into());
        assert_eq!(s.cycle_tab(true).as_deref(), Some("p"));
        assert_eq!(s.cycle_tab(false).as_deref(), Some("c"));
    }

    #[test]
    fn tab_cycling_skips_the_tabs_of_closed_folders() {
        let mut s = state();
        let folder = |id: &str, children| {
            SidebarNode::Folder(magnetite_core::Folder {
                id: id.into(),
                title: id.into(),
                icon: None,
                children,
                smart: None,
                other: magnetite_core::Other::new(),
            })
        };
        // Rows: p, open o [x, closed n [y]], closed f [z, open g [w]], then a, b, c.
        let space = s.active_space.clone();
        s.space_mut(&space).unwrap().pinned = vec![
            SidebarNode::Tab(tab("p")),
            folder(
                "o",
                vec![
                    SidebarNode::Tab(tab("x")),
                    folder("n", vec![SidebarNode::Tab(tab("y"))]),
                ],
            ),
            folder(
                "f",
                vec![
                    SidebarNode::Tab(tab("z")),
                    folder("g", vec![SidebarNode::Tab(tab("w"))]),
                ],
            ),
        ];
        s.closed_folders = HashSet::from(["n".into(), "f".into()]);
        s.active_tab.insert(space.clone(), "x".into());
        assert_eq!(s.cycle_tab(true).as_deref(), Some("a"), "past y, z and w");
        assert_eq!(s.cycle_tab(false).as_deref(), Some("p"));
        s.active_tab.insert(space.clone(), "a".into());
        assert_eq!(
            s.cycle_tab(false).as_deref(),
            Some("x"),
            "an open folder's tab"
        );
        s.active_tab.insert(space, "z".into());
        assert_eq!(s.cycle_tab(true).as_deref(), Some("a"), "on from z, past w");
        assert_eq!(s.cycle_tab(false).as_deref(), Some("x"), "back from z");
    }

    #[test]
    fn a_pages_new_tab_goes_below_its_tab_when_the_setting_says_so() {
        let mut s = state();
        let space = s.active_space.clone();
        let today = |s: &AppState| -> Vec<String> {
            let tabs = s.active_space().today.iter();
            tabs.map(|t| t.title.clone()).collect()
        };
        let open = |s: &mut AppState, title: &str, opener: &str| {
            let id = s.new_today_tab(&space, "https://example.org/", title);
            s.place_below_opener(&id, opener);
            id
        };
        // As built: at the top, whichever tab opened it.
        open(&mut s, "top", "b");
        assert_eq!(today(&s), ["top", "a", "b", "c"]);
        s.settings.new_tab_place = crate::state::NewTabPlace::Below;
        // Below its tab, and what the same page opens next after it.
        let one = open(&mut s, "b1", "b");
        open(&mut s, "b2", "b");
        assert_eq!(today(&s), ["top", "a", "b", "b1", "b2", "c"]);
        // A tab opened from one of those is below that one, and the page's
        // next tab after both.
        open(&mut s, "b1x", &one);
        assert_eq!(today(&s), ["top", "a", "b", "b1", "b1x", "b2", "c"]);
        open(&mut s, "b3", "b");
        assert_eq!(today(&s), ["top", "a", "b", "b1", "b1x", "b2", "b3", "c"]);
        // The last tab's goes to the end, the first one's stays second.
        open(&mut s, "c1", "c");
        let first = s.active_space().today[0].id.clone();
        open(&mut s, "top1", &first);
        assert_eq!(
            today(&s),
            ["top", "top1", "a", "b", "b1", "b1x", "b2", "b3", "c", "c1"]
        );
        // A pinned tab is not in Today: its new tab is at the top.
        open(&mut s, "p1", "p");
        assert_eq!(today(&s)[0], "p1");
        // A tab that went to another space than its opener's (a private
        // page's, a link rule's) is at the top there.
        s.sidebar.spaces.push(Space {
            id: "two".into(),
            pinned: vec![],
            today: vec![tab("t")],
            ..s.sidebar.spaces[0].clone()
        });
        let elsewhere = s.new_today_tab("two", "https://example.org/", "far");
        s.place_below_opener(&elsewhere, "c");
        assert_eq!(s.space("two").unwrap().today[0].id, elsewhere);
    }

    #[test]
    fn new_tabs_go_to_the_end_of_today_settings_name() {
        let mut s = state();
        let space = s.active_space.clone();
        let today = |s: &AppState| -> Vec<String> {
            let tabs = s.active_space().today.iter();
            tabs.map(|t| t.title.clone()).collect()
        };
        s.new_today_tab(&space, "https://example.org/", "top");
        s.settings.new_tabs_at = TodayEnd::Bottom;
        s.new_today_tab(&space, "https://example.org/", "bottom");
        assert_eq!(today(&s), ["top", "a", "b", "c", "bottom"]);
        // Below its opener still puts a page's tab right under that tab.
        s.settings.new_tab_place = NewTabPlace::Below;
        let id = s.new_today_tab(&space, "https://example.org/", "a1");
        s.place_below_opener(&id, "a");
        assert_eq!(today(&s), ["top", "a", "a1", "b", "c", "bottom"]);
    }

    #[test]
    fn new_tab_opens_an_extensions_page_only_when_asked_and_never_in_private() {
        let mut s = state();
        assert_eq!(s.new_tab_page_profile(), None);
        s.settings.new_tab_opens = NewTabOpens::Extension;
        let profile = s.active_space().profile_id.clone();
        assert_eq!(s.new_tab_page_profile(), Some(profile.as_str()));
        assert!(s.space_uses_profile(&profile));
        assert!(!s.space_uses_profile("no-space-has-it"));
        s.active_space = s.open_private_space(false);
        assert_eq!(s.new_tab_page_profile(), None);
    }

    #[test]
    fn clear_leaves_the_kept_tab_with_the_pages_of_its_split() {
        let mut s = state();
        let space = s.active_space.clone();
        assert_eq!(s.today_to_clear(&space, None), ["a", "b", "c"]);
        assert_eq!(s.today_to_clear(&space, Some("b")), ["a", "c"]);
        // Split a | c: either page keeps the whole split.
        let mut split = SplitNode::pane("a".to_string());
        split.insert(
            &"a".to_string(),
            "c".to_string(),
            magnetite_core::split::Side::Right,
        );
        s.splits = vec![split];
        assert_eq!(s.today_to_clear(&space, Some("c")), ["b"]);
        // A pinned tab in front keeps no Today tab.
        assert_eq!(s.today_to_clear(&space, Some("p")), ["a", "b", "c"]);
    }

    #[test]
    fn a_pages_new_tab_goes_below_its_splits_row() {
        let mut s = state();
        let space = s.active_space.clone();
        s.settings.new_tab_place = crate::state::NewTabPlace::Below;
        let today = |s: &AppState| -> Vec<String> {
            let tabs = s.active_space().today.iter();
            tabs.map(|t| t.title.clone()).collect()
        };
        let open = |s: &mut AppState, title: &str, opener: &str| {
            let id = s.new_today_tab(&space, "https://example.org/", title);
            s.place_below_opener(&id, opener);
        };
        let split = |first: &str, second: &str| {
            let mut t = SplitNode::pane(first.to_string());
            t.insert(
                &first.to_string(),
                second.to_string(),
                magnetite_core::split::Side::Right,
            );
            t
        };
        // Split a | c with b between them: the sidebar shows the split in
        // a's place, and the tab goes right below that row, from either page.
        s.splits = vec![split("a", "c")];
        open(&mut s, "a1", "a");
        open(&mut s, "c1", "c");
        assert_eq!(today(&s), ["a", "a1", "c1", "b", "c"]);
        // Split b | c, its pages next to each other: c shows no row, so it
        // does not end what the row opened before.
        s.splits = vec![split("b", "c")];
        open(&mut s, "b1", "b");
        open(&mut s, "c2", "c");
        assert_eq!(today(&s), ["a", "a1", "c1", "b", "c", "b1", "c2"]);
        // A split shown with the pinned tabs: its Today page's tab is at
        // the top.
        s.splits = vec![split("p", "b")];
        open(&mut s, "b2", "b");
        assert_eq!(today(&s)[0], "b2");
    }

    #[test]
    fn a_failed_load_shows_its_address_and_drops_the_last_icon() {
        let mut s = state();
        s.content_to_tab.insert(7, "a".into());
        s.runtime.entry("a".into()).or_default().favicon =
            Some("https://example.org/favicon.ico".into());
        s.load_failed(7, "https://down.example/");
        assert_eq!(
            s.find_tab("a").map(|(_, t)| t.url.as_str()),
            Some("https://down.example/")
        );
        assert_eq!(s.runtime["a"].favicon, None);
    }

    #[test]
    fn an_unread_count_goes_from_the_title_to_the_runtime() {
        let mut s = state();
        s.content_to_tab.insert(1, "a".into());
        s.content_to_tab.insert(2, "p".into());
        s.find_tab_mut("p").unwrap().custom_title = true;
        s.set_page_title(1, "(3) Chat");
        s.set_page_title(2, "Inbox (12) - Mail");
        assert_eq!(s.find_tab("a").unwrap().1.title, "Chat");
        assert_eq!(s.runtime["a"].unread_count, Some(3));
        // A renamed tab keeps its name.
        assert_eq!(s.find_tab("p").unwrap().1.title, "p");
        assert_eq!(s.runtime["p"].unread_count, Some(12));
        // Read: the bubble goes.
        s.set_page_title(1, "Chat");
        assert_eq!(s.runtime["a"].unread_count, None);
        // A page that goes takes its count along.
        s.runtime.get_mut("p").unwrap().unload();
        assert_eq!(s.runtime["p"].unread_count, None);
    }

    #[test]
    fn a_peek_kept_as_a_tab_brings_its_count_but_not_in_the_title() {
        let mut s = state();
        let over = s.peek_over();
        let profile = s.active_space().profile_id.clone();
        s.peeks.insert(
            over,
            crate::state::Peek {
                content: 5,
                url: "https://example.org/chat".into(),
                title: String::new(),
                runtime: TabRuntime::default(),
                profile,
                space: None,
            },
        );
        s.set_page_title(5, "(4) Chat");
        assert_eq!(s.peek().unwrap().title, "(4) Chat");
        let id = s.keep_peek().unwrap();
        assert_eq!(s.find_tab(&id).unwrap().1.title, "Chat");
        assert_eq!(s.runtime[&id].unread_count, Some(4));
    }

    #[test]
    fn media_changes_reach_the_sidebar_only_where_it_shows_them() {
        let mut s = state();
        s.content_to_tab.insert(1, "a".into());
        s.content_to_tab.insert(2, "b".into());
        let video = |playing: bool, silent: bool| {
            Some(MediaState {
                playing,
                video: true,
                silent,
                ..MediaState::default()
            })
        };
        // `b` is on screen: its muted video starting and stopping shows
        // nowhere, but is kept.
        assert!(!s.set_media(2, video(true, true)));
        assert!(!s.set_media(2, None));
        assert!(!s.set_media(2, video(false, true)));
        assert_eq!(s.runtime["b"].media, video(false, true));
        // Sound starting or stopping shows on its row.
        assert!(s.set_media(2, video(true, false)));
        assert!(s.set_media(2, video(true, true)));
        // `a` is not on screen: the media bar lists it.
        assert!(s.set_media(1, video(true, true)));
        assert!(!s.set_media(1, video(true, true)));
        // Another window's media bar lists `b`.
        s.open_window(2);
        s.enter(1);
        assert!(s.set_media(2, video(false, true)));
    }

    #[test]
    fn switching_space_shows_its_last_tab_only_if_it_is_still_there() {
        let mut s = state();
        let first = s.active_space.clone();
        s.sidebar.spaces.push(Space {
            id: "two".into(),
            pinned: vec![],
            today: vec![tab("t")],
            ..s.sidebar.spaces[0].clone()
        });
        crate::state::testing::favorite(&mut s, tab("fav"));
        assert_eq!(s.tab_for_space("two").as_deref(), Some("t"), "first tab");
        s.active_tab.insert("two".into(), "fav".into());
        assert_eq!(s.tab_for_space("two").as_deref(), Some("fav"));
        // "a" lives in the first space: showing it would switch back there.
        s.active_tab.insert("two".into(), "a".into());
        assert_eq!(s.tab_for_space("two").as_deref(), Some("t"));
        assert_eq!(s.tab_for_space(&first).as_deref(), Some("b"));
        assert_eq!(s.tab_for_space("gone"), None);
    }

    #[test]
    fn switching_to_a_space_without_its_last_tab_wakes_no_unloaded_pinned_tab() {
        let mut s = state();
        let panel = TabItem {
            panel: true,
            ..tab("w")
        };
        s.sidebar.spaces.push(Space {
            id: "two".into(),
            pinned: [panel, tab("u"), tab("l")].map(SidebarNode::Tab).into(),
            today: vec![],
            ..s.sidebar.spaces[0].clone()
        });
        // A web panel takes no page area, loaded or not.
        loaded(&mut s, "w");
        assert_eq!(s.tab_for_space("two"), None, "no page");
        loaded(&mut s, "l");
        assert_eq!(s.tab_for_space("two").as_deref(), Some("l"));
        s.sidebar.spaces[1].today = vec![tab("t")];
        assert_eq!(s.tab_for_space("two").as_deref(), Some("l"), "pinned first");
        s.runtime.remove("l");
        assert_eq!(s.tab_for_space("two").as_deref(), Some("t"));
    }

    #[test]
    fn moving_a_space_counts_the_index_without_it() {
        let mut s = state();
        let first = s.active_space.clone();
        for id in ["two", "three"] {
            s.sidebar.spaces.push(Space {
                id: id.into(),
                pinned: vec![],
                today: vec![],
                ..s.sidebar.spaces[0].clone()
            });
        }
        let order = |s: &AppState| -> Vec<String> {
            s.sidebar.spaces.iter().map(|sp| sp.id.clone()).collect()
        };
        s.move_space(&first, 1);
        assert_eq!(order(&s), ["two", first.as_str(), "three"]);
        s.move_space("three", 0);
        assert_eq!(order(&s), ["three", "two", first.as_str()]);
        s.move_space("three", 9);
        assert_eq!(order(&s), ["two", first.as_str(), "three"], "past the end");
        s.move_space("gone", 0);
        assert_eq!(order(&s), ["two", first.as_str(), "three"]);
        assert_eq!(s.active_space, first, "the current space stays");
    }

    #[test]
    fn a_kept_peek_knows_what_its_page_was_doing() {
        let mut s = state();
        let over = s.peek_over();
        s.peeks.insert(
            over,
            crate::state::Peek {
                content: 7,
                url: "https://example.org/video".into(),
                title: "Video".into(),
                runtime: TabRuntime {
                    content: Some(7),
                    loaded: true,
                    ..TabRuntime::default()
                },
                profile: s.active_space().profile_id.clone(),
                space: None,
            },
        );
        // Events of the peek's page go to the peek, not to a tab.
        let rt = s.page_runtime(7).expect("the peek");
        rt.can_go_back = true;
        rt.camera = true;
        assert!(s.runtime.values().all(|r| !r.can_go_back));
        assert!(s.page_runtime(8).is_none(), "no such page");

        let id = s.keep_peek().expect("a tab");
        assert!(s.peeks.is_empty());
        let kept = &s.runtime[&id];
        assert_eq!(kept.content, Some(7));
        assert!(kept.loaded && kept.can_go_back && kept.camera);
        // From now on the page's events go to the tab.
        s.page_runtime(7).expect("the tab").can_go_back = false;
        assert!(!s.runtime[&id].can_go_back);
    }

    #[test]
    fn a_peek_stays_with_its_tab_until_the_tabs_page_goes() {
        let mut s = state();
        let space = s.active_space.clone();
        let page = |content| Peek {
            content,
            url: format!("https://example.org/peek-{content}"),
            title: String::new(),
            runtime: TabRuntime::default(),
            profile: String::new(),
            space: None,
        };
        for (tab, content) in [("a", 1), ("b", 2), ("c", 3)] {
            s.runtime.entry(tab.into()).or_default().content = Some(content);
        }
        let front = |s: &AppState| s.peek().map(|p| p.content);
        // A peek over "b", then one over "a": each shows while its tab is
        // in front.
        s.peeks.insert(s.peek_over(), page(12));
        s.active_tab.insert(space.clone(), "a".into());
        assert_eq!(front(&s), None, "a has no peek yet");
        s.peeks.insert(s.peek_over(), page(11));
        assert_eq!(front(&s), Some(11));
        s.active_tab.insert(space.clone(), "b".into());
        assert_eq!(front(&s), Some(12), "back on b, its peek is there");
        assert!(
            s.page_outside(11).is_some(),
            "a hidden peek still hears its page"
        );
        assert_eq!(s.drop_stale_peeks(), [] as [ContentId; 0]);

        // Its tab unloaded or archived: the peek goes too.
        s.runtime.get_mut("a").unwrap().content = None;
        assert_eq!(s.drop_stale_peeks(), [11]);
        s.archive_tab("b");
        assert_eq!(s.drop_stale_peeks(), [12]);
        assert!(s.peeks.is_empty());

        // Over a space with no tab in front, a peek lasts until one is.
        s.active_tab.remove(&space);
        assert_eq!(s.peek_over(), PeekOver::Window(1));
        s.peeks.insert(s.peek_over(), page(9));
        assert_eq!(s.drop_stale_peeks(), [] as [ContentId; 0]);
        s.active_tab.insert(space, "c".into());
        assert_eq!(s.drop_stale_peeks(), [9]);
    }

    #[test]
    fn a_private_profile_goes_with_its_last_peek_but_a_new_one_stays() {
        let mut s = state();
        let (fav, peeked) = (s.add_favorite(
            "https://example.net/",
            "example.net",
            Some(ChosenProfile::Private),
        ))
        .unwrap();
        s.runtime.entry(fav.clone()).or_default().content = Some(1);
        let peek = Peek {
            content: 2,
            url: "https://example.net/peek".into(),
            title: String::new(),
            runtime: TabRuntime::default(),
            profile: peeked.clone(),
            space: None,
        };
        s.peeks.insert(PeekOver::Tab(fav.clone()), peek);
        s.remove_favorite(&fav);
        let listed = |s: &AppState, id: &str| s.sidebar.profiles.iter().any(|p| p.id == id);
        assert!(listed(&s, &peeked), "the peek runs in it");
        // Just made, not given to anything yet: `new_profile`, then the
        // command that gives it, with state pushes between them.
        let fresh = s.add_profile("fresh (private)", true);
        s.fresh_private.insert(fresh.clone());
        // What every state push does (`push_state`).
        assert_eq!(s.drop_stale_peeks(), [2]);
        s.prune_private_profiles();
        assert!(!listed(&s, &peeked) && listed(&s, &fresh));
        assert_eq!(s.release_private_profiles(), [peeked]);
    }

    #[test]
    fn open_in_names_the_space_a_kept_mini_window_goes_to_while_the_private_space_is_in_front() {
        let mut s = state();
        let first = s.active_space.clone();
        s.sidebar.spaces.push(Space {
            id: "work".into(),
            pinned: vec![],
            today: vec![],
            ..s.sidebar.spaces[0].clone()
        });
        let ids =
            |spaces: Vec<(Id, String)>| spaces.into_iter().map(|(id, _)| id).collect::<Vec<_>>();
        assert_eq!(ids(s.mini_spaces()), [first.clone(), "work".into()]);
        let private = s.open_private_space(false);
        s.active_space.clone_from(&private);
        // The private space is not offered; the one that stands in for it comes first.
        assert_eq!(ids(s.mini_spaces()), ["work".to_string(), first]);
        let profile = s.sidebar.spaces[0].profile_id.clone();
        s.minis = vec![Peek {
            content: 7,
            url: "https://example.org/7".into(),
            title: "Mini".into(),
            runtime: TabRuntime::default(),
            profile,
            space: None,
        }];
        let id = s.keep_mini(7, None).expect("a tab");
        assert_eq!(
            s.sidebar.spaces[1].today[0].id, id,
            "kept in the space named first"
        );
    }

    #[test]
    fn a_mini_window_becomes_a_tab_of_the_chosen_space_with_its_page() {
        let mut s = state();
        let first = s.active_space.clone();
        s.sidebar.spaces.push(Space {
            id: "work".into(),
            pinned: vec![],
            today: vec![],
            profile_id: "work-profile".into(),
            ..s.sidebar.spaces[0].clone()
        });
        let profile = s.active_space().profile_id.clone();
        let page = |content| Peek {
            content,
            url: format!("https://example.org/{content}"),
            title: "Mini".into(),
            runtime: TabRuntime {
                content: Some(content),
                loaded: true,
                ..TabRuntime::default()
            },
            profile: profile.clone(),
            space: None,
        };
        s.minis = vec![page(7), page(8)];
        // Events of a mini window's page go to it, not to a tab.
        s.page_runtime(8).expect("the mini window").can_go_back = true;
        assert!(s.runtime.values().all(|r| !r.can_go_back));

        let id = s.keep_mini(8, Some("work")).expect("a tab");
        assert_eq!(s.minis.len(), 1, "the other mini window stays");
        assert_eq!(s.sidebar.spaces[1].today[0].id, id, "top of Today in work");
        let tab = &s.sidebar.spaces[1].today[0];
        assert_eq!(tab.url, "https://example.org/8");
        // Its page runs in the first space's profile and stays there.
        assert_eq!(
            tab.profile_id.as_deref(),
            Some(s.sidebar.spaces[0].profile_id.as_str())
        );
        assert_eq!(s.content_to_tab[&8], id);
        assert!(s.runtime[&id].can_go_back && s.runtime[&id].content == Some(8));

        // A space that is gone: the active one takes it, in its own profile.
        let id = s.keep_mini(7, Some("gone")).expect("a tab");
        assert_eq!(s.sidebar.spaces[0].today[0].id, id);
        assert_eq!(s.sidebar.spaces[0].id, first);
        assert_eq!(s.find_tab(&id).unwrap().1.profile_id, None);
        assert_eq!(
            s.keep_mini(7, Some(&first)),
            None,
            "no such mini window any more"
        );

        // One opened for a rule's space goes there unless another is chosen.
        s.minis = vec![
            Peek {
                space: Some("work".into()),
                profile: "work-profile".into(),
                ..page(9)
            },
            Peek {
                space: Some("work".into()),
                profile: "work-profile".into(),
                ..page(10)
            },
        ];
        let id = s.keep_mini(9, None).expect("a tab");
        assert_eq!(s.sidebar.spaces[1].today[0].id, id, "in the rule's space");
        assert_eq!(
            s.find_tab(&id).unwrap().1.profile_id,
            None,
            "in that space's profile"
        );
        let id = s.keep_mini(10, Some(&first)).expect("a tab");
        assert_eq!(s.sidebar.spaces[0].today[0].id, id, "in the chosen space");
    }

    #[test]
    fn only_today_tabs_not_kept_active_unload_or_archive_by_themselves() {
        let mut s = state();
        s.settings.auto_archive_hours = 12;
        s.settings.unload_minutes = 30;
        let long_ago = now() - 2 * 24 * 3600;
        // Three Today tabs with a page, none looked at for two days.
        for (id, page) in [("a", 1), ("b", 2), ("c", 3)] {
            s.find_tab_mut(id).unwrap().last_active_at = Some(long_ago);
            let runtime = TabRuntime {
                content: Some(page),
                loaded: true,
                ..TabRuntime::default()
            };
            s.runtime.insert(id.into(), runtime);
        }
        // `b` is the one its space returns to; `c` is kept active.
        let active: HashSet<Id> = HashSet::from(["b".to_string()]);
        s.find_tab_mut("c").unwrap().keep_active = true;
        assert_eq!(s.stale_today_tabs(now(), &active), ["a"]);
        // Turned off, no tab is archived however long it was left alone.
        s.settings.auto_archive_hours = NEVER_ARCHIVE;
        assert_eq!(s.stale_today_tabs(i64::MAX, &active), [] as [Id; 0]);
        s.settings.auto_archive_hours = 12;
        // A space's own time counts over Settings' for its tabs, either way.
        let space = s.sidebar.spaces[0].id.clone();
        assert!(s.set_space_archive_hours(&space, Some(NEVER_ARCHIVE)));
        assert_eq!(s.stale_today_tabs(i64::MAX, &active), [] as [Id; 0]);
        s.settings.auto_archive_hours = NEVER_ARCHIVE;
        assert!(s.set_space_archive_hours(&space, Some(24)));
        assert_eq!(s.stale_today_tabs(now(), &active), ["a"]);
        assert!(s.set_space_archive_hours(&space, Some(72)));
        assert_eq!(
            s.stale_today_tabs(now(), &active),
            [] as [Id; 0],
            "two days is not three"
        );
        assert!(s.set_space_archive_hours(&space, None));
        assert!(!s.set_space_archive_hours("gone", Some(24)));
        s.settings.auto_archive_hours = 12;
        assert_eq!(s.tabs_to_unload(now(), &active), ["a"]);
        // Let go again, it goes the way of the others.
        s.find_tab_mut("c").unwrap().keep_active = false;
        let mut unload = s.tabs_to_unload(now(), &active);
        unload.sort();
        assert_eq!(unload, ["a", "c"]);
        // A tab that is being shared stays, like one that plays.
        s.runtime.get_mut("a").unwrap().shared = true;
        assert_eq!(s.tabs_to_unload(now(), &active), ["c"]);
        assert_eq!(s.stale_today_tabs(now(), &active), ["c"]);
        s.runtime.get_mut("a").unwrap().shared = false;
        // Favorites and pinned tabs stay loaded without being asked to.
        crate::state::testing::favorite(
            &mut s,
            TabItem {
                last_active_at: Some(long_ago),
                ..tab("fav")
            },
        );
        s.sidebar.spaces[0].pinned.push(SidebarNode::Tab(TabItem {
            last_active_at: Some(long_ago),
            ..tab("pin")
        }));
        for (id, page) in [("fav", 4), ("pin", 5)] {
            let runtime = TabRuntime {
                content: Some(page),
                loaded: true,
                ..TabRuntime::default()
            };
            s.runtime.insert(id.into(), runtime);
        }
        let mut unload = s.tabs_to_unload(now(), &active);
        unload.sort();
        assert_eq!(unload, ["a", "c"]);
        // "Never unload" in Settings spares every page.
        s.settings.unload_minutes = 0;
        assert_eq!(s.tabs_to_unload(now(), &active), Vec::<Id>::new());
        // A system short of memory does not: first the page unused the
        // longest goes, then all that are out of sight.
        s.find_tab_mut("c").unwrap().last_active_at = Some(long_ago - 60);
        let warned = s.tabs_to_unload_under_pressure(MemoryPressure::Warning, now(), &active);
        assert_eq!(warned, ["c"]);
        let critical = s.tabs_to_unload_under_pressure(MemoryPressure::Critical, now(), &active);
        assert_eq!(critical, ["c", "a"]);
        // Closing a kept tab ends it: back from the archive it may sleep.
        s.find_tab_mut("c").unwrap().keep_active = true;
        s.archive_tab("c");
        assert!(!s.archive.last().unwrap().tab.keep_active);
    }

    #[test]
    fn own_and_extension_pages_close_without_a_trace() {
        let mut s = state();
        let today = &mut s.sidebar.spaces[0].today;
        today.push(TabItem::new("w", "magnetite://ui/welcome", "Welcome"));
        today.push(TabItem::new("x", "chrome-extension://abc/", "Options"));
        s.archive_tab("w");
        s.archive_tab("x");
        assert!(s.find_tab("w").is_none());
        assert!(s.find_tab("x").is_none());
        assert_eq!(s.archive.len(), 0);
    }

    #[test]
    fn archive_removes_tab_and_clears_active_pointer() {
        let mut s = state();
        s.archive_tab("b");
        assert_eq!(s.archive.len(), 1);
        assert!(s.find_tab("b").is_none());
        assert!(s.active_tab_id().is_none());
        assert_eq!(s.visible_tab_ids(), vec!["p", "a", "c"]);
    }

    #[test]
    fn a_removed_pinned_tab_is_archived_at_its_pinned_page_with_that_pages_title() {
        /// `p` of a fresh state at `url` titled `title`, loaded or not,
        /// archived after a visit of its pinned page titled `visit`.
        fn archived(url: &str, title: &str, loaded: bool, visit: Option<&str>) -> TabItem {
            let mut s = state();
            if let Some(title) = visit {
                s.history.record("https://example.org/p", title, "", now());
            }
            if loaded {
                let rt = TabRuntime {
                    loaded,
                    ..TabRuntime::default()
                };
                s.runtime.insert("p".into(), rt);
            }
            let p = s.find_tab_mut("p").unwrap();
            (p.url, p.title) = (url.into(), title.into());
            s.archive_pinned("p");
            assert!(s.find_tab("p").is_none());
            s.archive.pop().unwrap().tab
        }
        let (home, issue) = ("https://example.org/p", "https://example.org/p/issues/42");
        // Left on another page: archived at home, under the history's title.
        let t = archived(issue, "Bug #42", true, Some("Project P"));
        assert_eq!((t.url.as_str(), t.title.as_str()), (home, "Project P"));
        // Closed first (home again, the last title kept), with or without history.
        assert_eq!(
            archived(home, "Bug #42", false, Some("Project P")).title,
            "Project P"
        );
        assert_eq!(archived(home, "Bug #42", false, None).title, "");
        // Loaded on its page, only the place in it changed: its own title is
        // right, and better than the history's (an older one, maybe).
        let t = archived("https://example.org/p#inbox", "Inbox", true, Some("Old"));
        assert_eq!(t.title, "Inbox");
    }

    #[test]
    fn a_title_the_user_gave_a_removed_pinned_tab_stays() {
        let mut s = state();
        s.history
            .record("https://example.org/p", "Project P", "", now());
        let p = s.find_tab_mut("p").unwrap();
        (p.url, p.title, p.custom_title) = ("https://example.org/p/x".into(), "Work".into(), true);
        s.archive_pinned("p");
        assert_eq!(s.archive.pop().unwrap().tab.title, "Work");
    }

    #[test]
    fn a_removed_favorite_is_archived_at_its_address_but_a_private_one_leaves_nothing() {
        use crate::state::profiles::ChosenProfile;
        let mut s = state();
        let (kept, _) = (s.add_favorite("https://example.org/mail", "example.org", None)).unwrap();
        let private = Some(ChosenProfile::Private);
        let (secret, profile) =
            (s.add_favorite("https://example.net/", "example.net", private)).unwrap();
        for id in [&kept, &secret] {
            s.find_tab_mut(id).unwrap().url = "https://example.org/elsewhere".into();
        }
        let archived = s.archive.len();
        // Removed while the private space is in front: it comes back in a
        // space that keeps it.
        let lasting = s.active_space.clone();
        s.active_space = s.open_private_space(false);

        s.remove_favorite(&kept);
        let record = s.archive.pop().unwrap();
        assert_eq!(record.tab.id, kept);
        assert_eq!(record.tab.url, "https://example.org/mail", "at its address");
        assert_eq!(record.tab.home_url, None, "it comes back as a Today tab");
        assert_eq!(record.space_id, lasting);
        s.release_private_profiles();

        s.remove_favorite(&secret);
        assert!(s.find_tab(&secret).is_none());
        assert_eq!(s.archive.len(), archived, "no record of a private one");
        // Its profile is named after the site: it goes with it, and the
        // engine lets go of its context.
        assert!(!s.sidebar.profiles.iter().any(|p| p.id == profile));
        assert!(!s.sidebar.favorites.iter().any(|f| f.profile_id == profile));
        assert!(s.release_private_profiles().contains(&profile));
    }

    #[test]
    fn a_removed_favorite_comes_back_in_the_profile_it_ran_in() {
        let mut s = state();
        let work = Some(ChosenProfile::New("Work".into()));
        let (mail, work) =
            (s.add_favorite("https://example.org/mail", "example.org", work)).unwrap();
        let (news, default) =
            (s.add_favorite("https://example.org/news", "example.org", None)).unwrap();
        // Both removed while a space of the Work profile is in front.
        let office = (s.new_space("Office", None, Some(ChosenProfile::Id(work.clone())))).unwrap();
        s.active_space.clone_from(&office);
        for id in [&mail, &news] {
            s.remove_favorite(id);
            let pos = s.archive.iter().position(|a| &a.tab.id == id).unwrap();
            s.restore_archived(pos);
        }
        assert_eq!(s.profile_for_tab(&mail), Some(work));
        let own = |id: &str| s.find_tab(id).unwrap().1.profile_id.clone();
        assert_eq!(own(&mail), None, "the space's own");
        assert_eq!(s.profile_for_tab(&news), Some(default), "not the space's");
    }

    #[test]
    fn reopen_closed_takes_the_tab_closed_here_not_one_closed_elsewhere() {
        let mut s = state();
        s.archive_tab("a");
        s.archive_tab("b");
        // `b` came back from the archive view; then records of another
        // device synced in and sort last: one of its own, and `b` closed
        // there.
        let pos = s.archive.iter().position(|e| e.tab.id == "b").unwrap();
        s.restore_archived(pos);
        for id in ["elsewhere", "b"] {
            s.archive.push(ArchivedTab {
                tab: tab(id),
                space_id: s.active_space.clone(),
                archived_at: now() + 60,
                other: magnetite_core::Other::new(),
            });
        }
        assert_eq!(s.reopen_closed_here(), ["a"]);
        assert_eq!(
            s.reopen_closed_here(),
            Vec::<Id>::new(),
            "nothing else closed here"
        );
        assert_eq!(s.archive.len(), 2);
    }

    #[test]
    fn tabs_closed_in_one_go_come_back_together_in_their_order() {
        let mut s = state();
        let space = s.active_space.clone();
        let today = |s: &AppState| -> Vec<Id> {
            let sp = s.space(&s.active_space).unwrap();
            sp.today.iter().map(|t| t.id.clone()).collect()
        };
        let ids: Vec<Id> = [
            "https://one.example/",
            "https://two.example/",
            "https://three.example/",
        ]
        .iter()
        .map(|url| s.new_today_tab(&space, url, ""))
        .collect();
        let before = today(&s);
        // One closed alone first, then the three in one go, the middle one last.
        s.archive_tab("a");
        let alone = today(&s);
        s.begin_closing_together();
        for at in [0, 2, 1] {
            s.archive_tab(&ids[at]);
        }
        s.end_closing_together(&before);
        assert!(ids.iter().all(|id| s.find_tab(id).is_none()));

        let back = s.reopen_closed_here();
        assert_eq!(back.len(), 3);
        assert_eq!(back[0], ids[1], "the one closed last comes to the front");
        assert_eq!(today(&s), alone, "all three, where and as they stood");
        // The run is used up: the next one is the tab closed alone.
        assert_eq!(s.reopen_closed_here(), ["a"]);
        assert_eq!(s.reopen_closed_here(), Vec::<Id>::new());
    }

    #[test]
    fn a_restored_tab_is_never_in_the_sidebar_twice() {
        let mut s = state();
        s.archive_tab("a");
        // A sync brought the tab back while it was in the archive.
        s.sidebar.spaces[0].today.push(tab("a"));
        assert_eq!(s.restore_archived(0).as_deref(), Some("a"));
        let today = &s.sidebar.spaces[0].today;
        assert_eq!(today.iter().filter(|t| t.id == "a").count(), 1);
        assert_eq!(s.archive, []);
        assert_eq!(s.restore_archived(0), None, "nothing left to restore");
    }

    #[test]
    fn archived_tabs_are_deleted_after_the_retention_period() {
        let mut s = state();
        s.settings.archive_days = 30;
        let day = 86_400;
        for (id, age_days) in [("old", 31), ("edge", 30), ("new", 1)] {
            s.archive.push(ArchivedTab {
                tab: tab(id),
                space_id: s.active_space.clone(),
                archived_at: 100 * day - age_days * day,
                other: magnetite_core::Other::new(),
            });
        }
        assert!(s.prune_archive(100 * day));
        let kept: Vec<&str> = s.archive.iter().map(|a| a.tab.id.as_str()).collect();
        assert_eq!(kept, ["edge", "new"]);
        assert!(!s.prune_archive(100 * day), "nothing more to delete");
        // Kept forever: nothing goes, however old.
        s.settings.archive_days = 0;
        assert!(!s.prune_archive(100_000 * day));
        assert_eq!(s.archive.len(), 2);
    }

    #[test]
    fn a_pinned_tab_of_a_deleted_space_comes_back_as_a_today_tab() {
        let mut s = state();
        s.archive_tab("p");
        let entry = s.archive.pop().unwrap();
        assert_eq!(entry.tab.id, "p");
        assert_eq!(
            entry.tab.home_url, None,
            "restored, it must not count as pinned"
        );
    }

    #[test]
    fn ctrl_tab_goes_to_the_tab_used_before_and_back() {
        // `state()`: Today a, b (active), c and the pinned p.
        let mut s = state();
        for used in ["a", "c", "b"] {
            s.note_tab_use(used);
        }
        assert_eq!(s.tabs_by_last_use(), ["b", "c", "a", "p"]);
        let space = s.active_space.clone();
        let press_and_let_go = |s: &mut AppState| {
            assert!(s.switch_tab(true));
            let to = s.end_tab_switch().unwrap();
            s.active_tab.insert(space.clone(), to.clone());
            s.note_tab_use(&to);
            to
        };
        assert_eq!(press_and_let_go(&mut s), "c");
        assert_eq!(press_and_let_go(&mut s), "b", "a second press goes back");
    }

    #[test]
    fn a_held_round_goes_further_back_and_around() {
        let mut s = state();
        for used in ["p", "a", "c", "b"] {
            s.note_tab_use(used);
        }
        let stands_on = |s: &AppState| {
            let round = s.switcher.as_ref().unwrap();
            round.tabs[round.at].clone()
        };
        s.switch_tab(true);
        s.switch_tab(true);
        assert_eq!(stands_on(&s), "a");
        s.switch_tab(true);
        s.switch_tab(true);
        assert_eq!(stands_on(&s), "b", "around to the tab it began on");
        s.switch_tab(false);
        assert_eq!(stands_on(&s), "p", "backwards: the one used longest ago");
        // The tab is gone when Ctrl is let go: nothing is chosen.
        s.take_tab("p");
        assert_eq!(s.end_tab_switch(), None);
        assert_eq!(s.end_tab_switch(), None, "no round, nothing to end");
    }

    #[test]
    fn one_tab_alone_has_nothing_to_switch_to() {
        let mut s = state();
        let space = s.active_space.clone();
        let sp = s.space_mut(&space).unwrap();
        sp.pinned.clear();
        sp.today.truncate(1);
        assert!(!s.switch_tab(true));
        assert!(s.switcher.is_none());
    }

    #[test]
    fn take_tab_finds_pinned_and_today_tabs() {
        let mut s = state();
        let (t, space) = s.take_tab("p").unwrap();
        assert_eq!(t.id, "p");
        assert_eq!(space.as_deref(), Some(s.active_space.as_str()));
        assert!(s.take_tab("p").is_none());
        assert!(s.take_tab("a").is_some());
    }

    #[test]
    fn a_new_space_runs_in_the_profile_chosen_for_it() {
        let mut s = state();
        let profile_of = |s: &AppState, id: &str| {
            let space = s.space(id).unwrap();
            (s.sidebar.profiles.iter())
                .find(|p| p.id == space.profile_id)
                .unwrap()
                .clone()
        };
        let main = s.new_space("  ", None, None).unwrap();
        assert_eq!(s.space(&main).unwrap().title, "New space");
        assert!(profile_of(&s, &main).is_default);

        let work = s
            .new_space("Work", None, Some(ChosenProfile::New("Work".into())))
            .unwrap();
        let lasting = profile_of(&s, &work);
        assert_eq!((lasting.name.as_str(), lasting.ephemeral), ("Work", false));
        let office = s
            .new_space("Office", None, Some(ChosenProfile::Id(lasting.id.clone())))
            .unwrap();
        assert_eq!(profile_of(&s, &office).id, lasting.id, "shared with Work");

        // Never a private one: private browsing is the private space's.
        let (spaces, profiles) = (s.sidebar.spaces.len(), s.sidebar.profiles.len());
        assert!(
            s.new_space("Secret", None, Some(ChosenProfile::Private))
                .is_err()
        );
        assert_eq!(s.sidebar.spaces.len(), spaces, "no space");
        assert_eq!(s.sidebar.profiles.len(), profiles, "no profile");
    }

    #[test]
    fn a_new_space_is_refused_a_profile_that_is_gone_or_the_private_spaces() {
        let mut s = state();
        let spaces = s.sidebar.spaces.len();
        let gone = ChosenProfile::Id("gone".into());
        assert!(s.new_space("Work", None, Some(gone)).is_err());
        let private_space = s.open_private_space(false);
        let theirs = s.space(&private_space).unwrap().profile_id.clone();
        assert!(
            s.new_space("Work", None, Some(ChosenProfile::Id(theirs)))
                .is_err()
        );
        assert_eq!(
            s.sidebar.spaces.len(),
            spaces + 1,
            "only the private space came"
        );
    }

    #[test]
    fn the_private_space_stays_last_when_a_space_is_added() {
        let mut s = state();
        let private_space = s.open_private_space(false);
        let work = s.new_space("Work", None, None).unwrap();
        let order: Vec<&str> = s.sidebar.spaces.iter().map(|sp| sp.id.as_str()).collect();
        assert_eq!(
            order[order.len() - 2..],
            [work.as_str(), private_space.as_str()]
        );
    }

    #[test]
    fn a_share_can_switch_to_the_loaded_tabs_of_its_profile() {
        let mut s = state();
        s.sidebar.profiles.push(magnetite_core::Profile {
            id: "work".into(),
            name: "Work".into(),
            is_default: false,
            ephemeral: false,
            isolated: false,
            color: None,
            other: magnetite_core::Other::new(),
        });
        s.find_tab_mut("c").unwrap().profile_id = Some("work".into());
        let page = |shared, sharing| TabRuntime {
            loaded: true,
            shared,
            sharing,
            ..TabRuntime::default()
        };
        // `a` shares `b`; the pinned `p` runs in the same profile, `c` in
        // another one.
        let pages = [
            ("a", page(false, true)),
            ("b", page(true, false)),
            ("c", page(false, false)),
            ("p", page(false, false)),
        ];
        for (id, rt) in pages {
            s.runtime.insert(id.into(), rt);
        }
        assert_eq!(s.share_targets(), ["p"]);
        // A tab without a page has no tab for Chromium to switch to.
        s.runtime.get_mut("p").unwrap().loaded = false;
        assert_eq!(s.share_targets(), [] as [&str; 0]);
        // Nothing while no page shares a tab.
        s.runtime.get_mut("p").unwrap().loaded = true;
        s.runtime.get_mut("a").unwrap().sharing = false;
        assert_eq!(s.share_targets(), [] as [&str; 0]);
    }
}
