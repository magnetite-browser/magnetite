//! Taking over a sidebar that arrived by sync, and what of this device's
//! sidebar is sent: nothing from elsewhere is trusted as it comes.

use std::collections::{BTreeSet, HashMap, HashSet};

use magnetite_core::archive::{self, ArchivedTab};
use magnetite_core::{Id, SidebarNode, SidebarSnapshot, TabItem, UnixSeconds};
use magnetite_engine::ContentId;

use crate::devices::RemoteTab;
use crate::url_policy;

use super::{AppState, now};

/// Remove tabs whose addresses Magnetite would not open from data that came
/// from elsewhere (sync, an import): `javascript:`, `data:`, internal
/// pages. Folders keep their other children.
pub fn drop_unsafe_tabs(snap: &mut SidebarSnapshot) {
    use crate::url_policy::{Source, allowed};
    retain_tabs(snap, &|t| {
        allowed(&t.url, Source::Stored)
            && t.home_url
                .as_deref()
                .is_none_or(|h| allowed(h, Source::Stored))
    });
}

/// Keep only the tabs and bookmarks `keep` says yes to, wherever they are.
/// Folders keep their other children.
fn retain_tabs(snap: &mut SidebarSnapshot, keep: &dyn Fn(&TabItem) -> bool) {
    fn nodes(list: &mut Vec<SidebarNode>, keep: &dyn Fn(&TabItem) -> bool) {
        list.retain(|n| match n {
            SidebarNode::Tab(t) => keep(t),
            SidebarNode::Folder(_) => true,
        });
        for n in list.iter_mut() {
            if let SidebarNode::Folder(f) = n {
                nodes(&mut f.children, keep);
            }
        }
    }
    snap.favorites.retain(|f| keep(&f.tab));
    for space in &mut snap.spaces {
        space.today.retain(|t| keep(t));
        nodes(&mut space.pinned, keep);
        nodes(&mut space.bookmarks, keep);
    }
}

/// The ids of every tab and folder in `nodes`, into `ids`.
fn node_ids(nodes: &[SidebarNode], ids: &mut HashSet<String>) {
    for n in nodes {
        ids.insert(n.id().to_string());
        if let SidebarNode::Folder(f) = n {
            node_ids(&f.children, ids);
        }
    }
}

/// Remove every tab and folder whose id is in `taken` from `nodes`.
fn drop_taken(nodes: &mut Vec<SidebarNode>, taken: &HashSet<String>) {
    nodes.retain(|n| !taken.contains(n.id()));
    for n in nodes.iter_mut() {
        if let SidebarNode::Folder(f) = n {
            drop_taken(&mut f.children, taken);
        }
    }
}

/// The most a space's own icon may weigh, in bytes of WebP. It is part of
/// the space and syncs with it, so it stays small: enough for the 64 px
/// picture the pages make of it, too little to pass pictures around with.
const MAX_ICON_IMAGE_BYTES: usize = 4 * 1024;

/// Whether `data` is what a space's own icon is kept as: base64 of a WebP
/// file ("RIFF....WEBP") of at most `MAX_ICON_IMAGE_BYTES`.
pub fn icon_image_ok(data: &str) -> bool {
    use base64::Engine as _;
    // Four characters hold three bytes.
    if data.len() > MAX_ICON_IMAGE_BYTES.div_ceil(3) * 4 {
        return false;
    }
    base64::engine::general_purpose::STANDARD
        .decode(data)
        .is_ok_and(|bytes| {
            bytes.len() <= MAX_ICON_IMAGE_BYTES
                && bytes.get(..4) == Some(b"RIFF")
                && bytes.get(8..12) == Some(b"WEBP")
        })
}

/// Make data from elsewhere (sync, imports) safe to keep: colours finite and
/// in range (a non-finite one would be saved as `null` and make `state.json`
/// unreadable), timestamps no later than tomorrow, smart folder settings in
/// the Settings page's ranges and their snoozed items web addresses, IDs
/// unique (later duplicates are dropped),
/// profiles with an ID each, and every tab what its place says it is: a
/// favorite or pinned tab has a home page, a Today tab has none. (Without
/// its home page a private pinned tab would be saved where it went.) A
/// bookmark is an address with a name and nothing else, and a bookmark
/// folder is never a smart folder. A space's own icon is a small WebP file
/// (`icon_image_ok`), or it is dropped. Titles come without a page's unread
/// count (`magnetite_core::unread::strip_counts`).
pub fn sanitise_snapshot(snap: &mut SidebarSnapshot) {
    /// `kept`: favorites, which keep a home page; Today tabs have none.
    fn tabs(list: &mut Vec<TabItem>, seen: &mut HashSet<String>, latest: UnixSeconds, kept: bool) {
        list.retain_mut(|t| {
            for time in [&mut t.created_at, &mut t.last_active_at] {
                *time = time.map(|v| v.clamp(0, latest));
            }
            if kept {
                t.home_url.get_or_insert_with(|| t.url.clone());
            } else {
                t.home_url = None;
            }
            seen.insert(t.id.clone())
        });
    }
    fn nodes(list: &mut Vec<SidebarNode>, seen: &mut HashSet<String>, latest: UnixSeconds) {
        list.retain_mut(|n| match n {
            SidebarNode::Tab(t) => {
                for time in [&mut t.created_at, &mut t.last_active_at] {
                    *time = time.map(|v| v.clamp(0, latest));
                }
                t.home_url.get_or_insert_with(|| t.url.clone());
                seen.insert(t.id.clone())
            }
            SidebarNode::Folder(f) => {
                if let Some(smart) = &mut f.smart {
                    smart.limit = smart.limit.clamp(1, 100);
                    smart.refresh_minutes = smart.refresh_minutes.clamp(1, 24 * 60);
                    // A snoozed item becomes a tab when it wakes.
                    smart.snoozed.retain(|s| {
                        crate::url_policy::allowed(&s.url, crate::url_policy::Source::Stored)
                    });
                }
                nodes(&mut f.children, seen, latest);
                seen.insert(f.id.clone())
            }
        });
    }
    fn bookmarks(list: &mut Vec<SidebarNode>, seen: &mut HashSet<String>, latest: UnixSeconds) {
        list.retain_mut(|n| match n {
            SidebarNode::Tab(t) => {
                t.created_at = t.created_at.map(|v| v.clamp(0, latest));
                t.last_active_at = None;
                t.home_url = None;
                t.profile_id = None;
                t.unread = false;
                t.keep_active = false;
                t.end_panel();
                seen.insert(t.id.clone())
            }
            SidebarNode::Folder(f) => {
                f.smart = None;
                bookmarks(&mut f.children, seen, latest);
                seen.insert(f.id.clone())
            }
        });
    }
    magnetite_core::unread::strip_counts(snap);
    let latest = now() + 24 * 60 * 60;
    let mut seen = HashSet::new();
    // As one list: an id counts once among them all.
    let mut favorites: Vec<TabItem> = snap.favorites.iter().map(|f| f.tab.clone()).collect();
    tabs(&mut favorites, &mut seen, latest, true);
    let mut checked = favorites.into_iter().peekable();
    snap.favorites.retain_mut(|f| {
        // What `tabs` kept comes in the order it stood in.
        let kept = checked.next_if(|t| t.id == f.tab.id);
        kept.is_some_and(|t| {
            f.tab = t;
            true
        })
    });
    let mut profiles = HashSet::new();
    snap.profiles
        .retain(|p| !p.id.is_empty() && profiles.insert(p.id.clone()));
    for p in &mut snap.profiles {
        p.color = p.color.map(magnetite_core::Color::sanitised);
    }
    let mut spaces = HashSet::new();
    snap.spaces.retain(|sp| spaces.insert(sp.id.clone()));
    for space in &mut snap.spaces {
        space.accent = space.accent.map(magnetite_core::Color::sanitised);
        space.icon_image.take_if(|image| !icon_image_ok(image));
        nodes(&mut space.pinned, &mut seen, latest);
        tabs(&mut space.today, &mut seen, latest, false);
        bookmarks(&mut space.bookmarks, &mut seen, latest);
    }
}

/// Whether a favorite syncs, and if not, why (`AppState::favorite_sync`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FavoriteSync {
    /// It is sent to the other devices.
    On,
    /// Kept on this device alone (`unsynced_favorites`).
    Here,
    /// Its profile stays on this device with a space kept here.
    Profile,
    /// It runs in a private profile, which keeps nothing.
    Private,
}

impl AppState {
    /// Take what another device synced. What this device changed in its
    /// sidebar since it last agreed with the chain (`synced_sidebar`) is
    /// merged into the one that arrives (`magnetite_core::merge`), and the
    /// device then has something to write. Without such changes, and on a
    /// device that never agreed with the chain (it just joined), the sidebar
    /// that arrives replaces ours. Either way a device that holds the words
    /// cannot hurt this one through it: this device's profiles stay (their cookies and logins go only when
    /// the user deletes the profile here), spaces kept on this device alone
    /// stay untouched (`keep_unsynced`), tabs on screen that the other
    /// device never had stay as Today tabs and keep their privacy, pages of
    /// tabs that still exist stay open, and nothing that arrived loads before
    /// the user opens it. A sidebar without spaces is refused and its version
    /// not counted as applied. Returns the pages to close.
    pub fn adopt_pull(
        &mut self,
        sidebar: Option<SidebarSnapshot>,
        settings: Option<crate::sync::SyncedSettingsPublic>,
        versions: Vec<(String, u64)>,
    ) -> Vec<ContentId> {
        let mut contents = Vec::new();
        let mut refused = false;
        match sidebar {
            Some(remote) if remote.spaces.is_empty() => refused = true,
            Some(mut remote) => {
                sanitise_snapshot(&mut remote);
                drop_unsafe_tabs(&mut remote);
                // Private favorites do not sync: ones on the chain were sent
                // by an earlier version. They are not taken, and this device
                // writes so the chain loses them. Never one of a profile that
                // is lasting here: whether a profile is private is this
                // device's.
                let lasting =
                    |id: &str| (self.sidebar.profiles.iter()).any(|p| p.id == id && !p.ephemeral);
                let old_private = drop_private_favorites(&mut remote, &lasting);
                let old_copy = self.holds_unsynced(&remote);
                let mine = self.sidebar_for_sync();
                let merged = (self.synced_sidebar.as_ref())
                    .filter(|agreed| **agreed != mine)
                    .map(|agreed| magnetite_core::merge::merge(agreed, &mine, &remote))
                    // Each device removed the spaces the other kept: no
                    // sidebar can be without one, so the chain's is taken
                    // as it is, as where both changed the same thing.
                    .filter(|merged| !merged.spaces.is_empty());
                // What is agreed on is the chain's sidebar as this device
                // sees it: without what it holds in profiles private here,
                // whose Today and pinned tabs this device leaves there as
                // they are (`carry_private_tabs`).
                if let Some(merged) = merged {
                    contents = self.adopt_sidebar(merged);
                    // The chain holds `remote`: this device's changes are
                    // what differs from it now, and it writes them.
                    self.synced_sidebar = Some(self.lasting_copy(&remote));
                } else if old_copy {
                    // The chain still holds a space or favorite this device
                    // keeps to itself: it writes, so it leaves the others.
                    contents = self.adopt_sidebar(remote.clone());
                    self.synced_sidebar = Some(self.lasting_copy(&remote));
                } else {
                    contents = self.adopt_sidebar(remote);
                    // What this device would send now is what it took, with
                    // the little it keeps of its own: only a change after
                    // this is worth writing (`sidebar_for_sync`).
                    self.synced_sidebar = Some(self.sidebar_for_sync());
                }
                self.sidebar_write_due |= old_private;
            }
            None => {}
        }
        if let Some(st) = settings {
            st.apply(&mut self.settings);
        }
        for (name, v) in versions {
            if refused && name == crate::sync::SIDEBAR {
                continue;
            }
            // A stored version never goes down (rollback protection).
            let known = self.settings.sync.versions.entry(name).or_insert(0);
            *known = (*known).max(v);
        }
        self.settings.sync.last_sync_at = Some(now());
        self.settings.sync.last_error =
            refused.then(|| magnetite_ui::t!("app.sync.ignored_empty").into());
        contents
    }

    pub(super) fn adopt_sidebar(&mut self, mut remote: SidebarSnapshot) -> Vec<ContentId> {
        sanitise_snapshot(&mut remote);
        drop_unsafe_tabs(&mut remote);
        // A profile deleted on this device is not taken back from the other
        // device's list. One the arriving sidebar uses is: it was put to use
        // there, that sidebar is the one taken, and the deletion is
        // forgotten.
        (self.deleted_profiles).retain(|id| !remote.uses_profile(id));
        (remote.profiles).retain(|p| !self.deleted_profiles.contains(&p.id));
        // What is only on this device stays as it is.
        self.keep_unsynced(&mut remote);
        // The other device's profiles, before this device's are added.
        let theirs: HashSet<String> = remote.profiles.iter().map(|p| p.id.clone()).collect();
        // A profile's privacy is this device's: sync never makes a private
        // profile keep data on disk, nor the other way round. So is which
        // profile is the default one: a private profile named the default
        // would run its pages in the default profile's store on disk.
        for r in &mut remote.profiles {
            match self.sidebar.profiles.iter().find(|p| p.id == r.id) {
                Some(local) => {
                    r.ephemeral = local.ephemeral;
                    r.is_default = local.is_default;
                    // A device of an earlier version sends no colours:
                    // this device's stay.
                    r.color = r.color.or(local.color);
                }
                None => r.is_default = false,
            }
        }
        for p in &self.sidebar.profiles {
            if !remote.profiles.iter().any(|r| r.id == p.id) {
                remote.profiles.push(p.clone());
            }
        }
        // Pages that stay open: what they show and where they run, from this
        // device (another device's address for a tab must not label the page
        // that is loaded here).
        let open: Vec<(String, TabItem, Option<String>, bool)> = self
            .runtime
            .iter()
            .filter(|(_, r)| r.content.is_some())
            .filter_map(|(id, _)| {
                let (_, item) = self.find_tab(id)?;
                Some((
                    id.clone(),
                    item.clone(),
                    self.profile_for_tab(id),
                    self.is_private_tab(id),
                ))
            })
            .collect();
        // This device's private favorites are never sent (`lasting_sidebar`):
        // they stay in their lists, and a copy the other device still has
        // (it changed one just made private here) gives way to them.
        let private: Vec<(usize, magnetite_core::Favorite)> = (self.sidebar.favorites.iter())
            .enumerate()
            .filter(|(_, f)| self.is_private_tab(&f.tab.id))
            .map(|(at, f)| (at, f.clone()))
            .collect();
        let ours: HashSet<&str> = private.iter().map(|(_, f)| f.tab.id.as_str()).collect();
        retain_tabs(&mut remote, &|t| !ours.contains(t.id.as_str()));
        // Favorites of profiles only this device has stay. For a profile
        // the other device has too, its favorites count: none there means
        // the last one was removed; this device's private ones are added.
        // Not twice: one kept here (`keep_unsynced`) is back already, and
        // one the other device moved elsewhere stays where it went.
        let present: HashSet<&str> = remote.all_tabs().map(|t| t.id.as_str()).collect();
        let only_here = (self.sidebar.favorites.iter().enumerate())
            .filter(|(_, f)| !theirs.contains(&f.profile_id) && !ours.contains(f.tab.id.as_str()))
            .filter(|(_, f)| !present.contains(f.tab.id.as_str()))
            .map(|(at, f)| (at, f.clone()));
        // At their places among the favorites, as far as those go.
        let mut kept: Vec<(usize, magnetite_core::Favorite)> =
            private.iter().cloned().chain(only_here).collect();
        kept.sort_by_key(|(at, _)| *at);
        for (at, favorite) in kept {
            let to = at.min(remote.favorites.len());
            remote.favorites.insert(to, favorite);
        }
        let remote_ids: HashSet<String> = remote.all_tabs().map(|t| t.id.clone()).collect();
        // Tabs the other device never had survive as Today tabs: the one in
        // front in each space (the Settings tab used to join, a page opened
        // meanwhile), and those that are never sent and so cannot come back
        // (private Today tabs, Magnetite's own pages). Each keeps the
        // profile it runs in; a private one stays private.
        let sent: HashSet<String> = (self.sidebar_for_sync().all_tabs())
            .map(|t| t.id.clone())
            .collect();
        let in_front = (self.active_tab.iter()).map(|(space, t)| (space.clone(), t.clone(), true));
        let never_sent = (self.sidebar.all_tabs())
            .filter(|t| !sent.contains(&t.id))
            .map(|t| {
                let space = self
                    .find_tab(&t.id)
                    .and_then(|(sp, _)| sp.map(|sp| sp.id.clone()));
                (
                    space.unwrap_or_else(|| self.active_space.clone()),
                    t.id.clone(),
                    false,
                )
            });
        let mut seen = HashSet::new();
        let keep: Vec<(String, TabItem, Option<String>, bool, bool)> = in_front
            .chain(never_sent)
            .filter(|(_, t, _)| !remote_ids.contains(t) && seen.insert(t.clone()))
            .filter_map(|(space, t, front)| {
                let (_, item) = self.find_tab(&t)?;
                let mut item = item.clone();
                // A Today tab now: it has no home page.
                item.home_url = None;
                Some((
                    space,
                    item,
                    self.profile_for_tab(&t),
                    self.is_private_tab(&t),
                    front,
                ))
            })
            .collect();
        // (space, tab) of the kept tabs that were in front.
        let mut placed: Vec<(String, String)> = Vec::new();
        let mut kept: Vec<String> = Vec::new();
        for (space, mut item, profile, private, front) in keep {
            let pos = remote
                .spaces
                .iter()
                .position(|x| x.id == space)
                .unwrap_or(0);
            if let Some(target) = remote.spaces.get_mut(pos) {
                // Its own profile only where it is not the space's.
                let differs = profile.as_deref() != Some(target.profile_id.as_str());
                item.profile_id = profile.filter(|_| private || differs);
                kept.push(item.id.clone());
                if front {
                    placed.push((target.id.clone(), item.id.clone()));
                }
                target.today.insert(0, item);
            }
        }
        let alive: HashSet<String> = remote_ids.into_iter().chain(kept).collect();
        let mut contents: Vec<ContentId> = self
            .runtime
            .iter()
            .filter(|(id, _)| !alive.contains(*id))
            .filter_map(|(_, r)| r.content)
            .collect();
        self.runtime.retain(|id, _| alive.contains(id));
        self.content_to_tab.retain(|_, t| alive.contains(t));
        self.splits
            .retain(|s| s.ids().iter().all(|t| alive.contains(t)));
        let spaces: HashSet<&str> = remote.spaces.iter().map(|sp| sp.id.as_str()).collect();
        self.active_tab
            .retain(|space, t| spaces.contains(space.as_str()) && alive.contains(t));
        self.active_tab.extend(placed.iter().cloned());
        if !spaces.contains(self.active_space.as_str()) {
            self.active_space = placed
                .first()
                .map(|(sp, _)| sp.clone())
                .or_else(|| remote.spaces.first().map(|sp| sp.id.clone()))
                .unwrap_or_default();
        }
        self.sidebar = remote;
        self.normalise_favorites();
        // Before the pages are looked at: one that moves to another profile
        // here loads again there. The chain hears of the move.
        self.sidebar_write_due |= self.move_spaces_out_of_private_profiles();
        for (id, here, profile, private) in open {
            if !alive.contains(&id) {
                continue;
            }
            // Moved to another profile, or made private or not, elsewhere:
            // the page closes and opens in that profile when the user opens
            // the tab. A private page never goes on as a lasting one.
            if self.profile_for_tab(&id) != profile || self.is_private_tab(&id) != private {
                contents.extend(self.detach_content(&id));
                // Out of its split too: shown there, it would load by itself.
                self.split_remove(&id);
                continue;
            }
            if let Some(t) = self.find_tab_mut(&id) {
                t.url = here.url;
                if !t.custom_title {
                    t.title = here.title;
                }
            }
        }
        // Nothing that arrived by sync loads by itself: a tab without a page
        // here waits until the user opens it.
        if let Some(t) = self.active_tab_id().map(str::to_owned)
            && self.runtime.get(&t).and_then(|r| r.content).is_none()
        {
            let space = self.active_space.clone();
            self.active_tab.remove(&space);
        }
        contents
    }

    /// Keep space `id` on this device alone (`synced` false), or sync it
    /// like the others again. False if nothing changed.
    pub fn set_space_synced(&mut self, id: &str, synced: bool) -> bool {
        if self.space(id).is_none() {
            return false;
        }
        if synced {
            self.unsynced_spaces.remove(id)
        } else {
            self.unsynced_spaces.insert(id.to_string())
        }
    }

    /// Keep favorite `id` on this device alone (`synced` false), or sync it
    /// like the others again. False if nothing changed.
    pub fn set_favorite_synced(&mut self, id: &str, synced: bool) -> bool {
        if !self.sidebar.favorites.iter().any(|f| f.tab.id == id) {
            return false;
        }
        if synced {
            self.unsynced_favorites.remove(id)
        } else {
            self.unsynced_favorites.insert(id.to_string())
        }
    }

    /// Whether favorite `f` is sent to the other devices, and if not, why.
    pub fn favorite_sync(&self, f: &magnetite_core::Favorite) -> FavoriteSync {
        if self.is_private_tab(&f.tab.id) {
            FavoriteSync::Private
        } else if self.unsynced_favorites.contains(&f.tab.id) {
            FavoriteSync::Here
        } else if self.unsynced_profiles().contains(&f.profile_id) {
            FavoriteSync::Profile
        } else {
            FavoriteSync::On
        }
    }

    /// The space a tab taken over from another device opens in: the one it
    /// `names`, else the one in front, else the first that may take it. Never the
    /// private space: its tabs are not kept. Nor a space kept on this
    /// device, which other devices do not change, unless no space here
    /// syncs: the tab was sent to this device, and has to open somewhere.
    pub fn device_tab_space(&self, names: Option<&Id>) -> Id {
        let usable = |id: &Id| {
            self.space(id).is_some()
                && !self.is_private_space(id)
                && !self.unsynced_spaces.contains(id)
        };
        let front = self.lasting_space(&self.active_space);
        let synced = || (self.sidebar.spaces.iter().map(|sp| &sp.id)).find(|id| usable(id));
        (names.filter(|id| usable(id)))
            .or_else(|| usable(&front).then_some(&front))
            .or_else(synced)
            .unwrap_or(&front)
            .clone()
    }

    /// Open `tab` of another device as a Today tab of the space
    /// `device_tab_space` picks, and note it as taken, so its device closes
    /// it. A clicked one goes to the end of Today, where its row was (other
    /// devices' rows come after this device's tabs); one sent here (`sent`)
    /// goes to the top like any new tab, unread. Its space and id; None for
    /// an address not opened from stored data.
    pub fn take_device_tab(&mut self, tab: &RemoteTab, sent: bool) -> Option<(Id, Id)> {
        // The round lists none this device does not open (`devices`);
        // checked again here, where the address is opened.
        if !url_policy::allowed(&tab.url, url_policy::Source::Stored) {
            return None;
        }
        self.settings.sync.taken.push(tab.id.clone());
        let space = self.device_tab_space(tab.space.as_ref());
        let title = if tab.title.is_empty() {
            &tab.url
        } else {
            &tab.title
        };
        let id = self.new_today_tab(&space, &tab.url, title);
        let today = &mut self.space_mut(&space)?.today;
        let at = today.iter().position(|t| t.id == id)?;
        if sent {
            today[at].unread = true;
        } else {
            let taken = today.remove(at);
            today.push(taken);
        }
        Some((space, id))
    }

    /// The profiles that stay on this device with the spaces and favorites
    /// kept here (`unsynced_spaces`, `unsynced_favorites`): those that only
    /// such spaces use, and those that no space and only such favorites
    /// run in. A profile that a synced space uses too is needed on the
    /// other devices, and the default profile is on every device.
    pub fn unsynced_profiles(&self) -> BTreeSet<String> {
        let mut here = self.profiles_only_of(&self.unsynced_spaces);
        here.extend(self.profiles_only_of_kept_favorites());
        here
    }

    /// The profiles that no space runs in and that only favorites kept
    /// here (`unsynced_favorites`) run in, the default profile left out.
    fn profiles_only_of_kept_favorites(&self) -> BTreeSet<String> {
        let kept = |f: &&magnetite_core::Favorite| self.unsynced_favorites.contains(&f.tab.id);
        let default = self.default_profile_id();
        let needed: HashSet<&str> = (self.sidebar.spaces.iter().map(|sp| &sp.profile_id))
            .chain(
                self.sidebar
                    .favorites
                    .iter()
                    .filter(|f| !kept(f))
                    .map(|f| &f.profile_id),
            )
            .map(String::as_str)
            .collect();
        (self.sidebar.favorites.iter())
            .filter(kept)
            .map(|f| &f.profile_id)
            .filter(|p| **p != default && !needed.contains(p.as_str()))
            .cloned()
            .collect()
    }

    /// The profiles that only the spaces `spaces` use, the default profile
    /// left out.
    fn profiles_only_of(&self, spaces: &BTreeSet<String>) -> BTreeSet<String> {
        let kept = |sp: &&magnetite_core::Space| spaces.contains(&sp.id);
        let default = self.default_profile_id();
        let synced: HashSet<&str> = (self.sidebar.spaces.iter())
            .filter(|sp| !kept(sp))
            .map(|sp| sp.profile_id.as_str())
            .collect();
        (self.sidebar.spaces.iter())
            .filter(kept)
            .map(|sp| &sp.profile_id)
            .filter(|p| **p != default && !synced.contains(p.as_str()))
            .cloned()
            .collect()
    }

    /// The sidebar as sent to the sync server: what is saved, without the
    /// tabs another device would not take (Magnetite's own pages, local
    /// files). The server then never holds what a device leaves out again,
    /// which would look like a change on every round. And without what is
    /// kept on this device alone: the spaces marked so (`unsynced_spaces`)
    /// and, of the profiles that only they use (`unsynced_profiles`), the
    /// profile, its favorites and tabs elsewhere that run in it. It says it
    /// is in this version's format, whatever version saved or sent the
    /// sidebar this device took: a device of an older one must not take
    /// it (`SidebarSnapshot::VERSION`, docs/adr/0017-sidebar-versions.md).
    /// The favorites kept here (`unsynced_favorites`) are left out as well,
    /// with a profile that only they run in.
    pub fn sidebar_for_sync(&self) -> SidebarSnapshot {
        let mut snap = self.lasting_sidebar();
        snap.format = SidebarSnapshot::FORMAT.into();
        snap.version = SidebarSnapshot::VERSION;
        drop_unsafe_tabs(&mut snap);
        if !self.unsynced_spaces.is_empty() || !self.unsynced_favorites.is_empty() {
            let here = self.unsynced_profiles();
            (snap.spaces).retain(|sp| !self.unsynced_spaces.contains(&sp.id));
            snap.profiles.retain(|p| !here.contains(&p.id));
            snap.favorites.retain(|f| {
                !here.contains(&f.profile_id) && !self.unsynced_favorites.contains(&f.tab.id)
            });
            retain_tabs(&mut snap, &|t| {
                !t.profile_id.as_ref().is_some_and(|p| here.contains(p))
            });
        }
        snap
    }

    /// Whether this device has something of its sidebar to write to its
    /// chain: what it would send is not what the two last agreed on.
    pub fn sidebar_to_write(&self) -> bool {
        if !self.settings.sync.enabled {
            return false;
        }
        let mine = self.sidebar_for_sync();
        !mine.spaces.is_empty()
            && (self.sidebar_write_due || self.synced_sidebar.as_ref() != Some(&mine))
    }

    /// The archive as sent to the sync server: the newest records
    /// (`archive::SYNCED_MOST`), without what stays on this device, as
    /// with the sidebar: tabs of a space kept here, favorites kept here,
    /// tabs that ran in a profile kept here, and addresses another device
    /// would not open.
    pub fn archive_for_sync(&self) -> Vec<ArchivedTab> {
        use crate::url_policy::{Source, allowed};
        let here = self.unsynced_profiles();
        let sent = |e: &&ArchivedTab| {
            !self.archived_here_only(e, &here) && allowed(&e.tab.url, Source::Stored)
        };
        archive::newest(
            self.archive.iter().filter(sent).cloned().collect(),
            archive::SYNCED_MOST,
        )
    }

    /// Whether archived tab `e` stays on this device: it is of a space kept
    /// here (also one deleted since, `delete_space`), a favorite kept here
    /// (`remove_favorite`), or ran in a profile kept here (`here`,
    /// `unsynced_profiles`). Such a record is neither sent
    /// (`archive_for_sync`) nor taken (`adopt_archive`).
    fn archived_here_only(&self, e: &ArchivedTab, here: &BTreeSet<String>) -> bool {
        self.unsynced_spaces.contains(&e.space_id)
            || self.unsynced_favorites.contains(&e.tab.id)
            || e.tab.profile_id.as_ref().is_some_and(|p| here.contains(p))
    }

    /// Whether this device has something of its archive to write to its
    /// chain: what it would send is not what the two last agreed on.
    pub fn archive_to_write(&self) -> bool {
        if !self.settings.sync.enabled {
            return false;
        }
        let mine = archive::keys(&self.archive_for_sync());
        match &self.synced_archive {
            Some(agreed) => *agreed != mine,
            // Never agreed: an empty archive is not worth a first write.
            None => !mine.is_empty(),
        }
    }

    /// Take the chain's archive: what was closed, brought back or deleted
    /// on other devices since this one last agreed with the chain, merged
    /// with what happened here (`archive::merge`). What this device keeps
    /// to itself (`archive_for_sync`) stays as it is. Records from
    /// elsewhere are checked like tabs that arrive: an address Magnetite
    /// does not open from stored data is dropped, times are no later than
    /// tomorrow, and each comes back as a plain Today tab. One of a space
    /// or profile kept here is not taken (`archived_here_only`): an old
    /// copy elsewhere does not change what stays on this device.
    pub fn adopt_archive(&mut self, chain: archive::Archive) {
        use crate::url_policy::{Source, allowed};
        let latest = now() + 24 * 60 * 60;
        let here = self.unsynced_profiles();
        let mut remote = chain.entries;
        remote.retain_mut(|e| {
            e.archived_at = e.archived_at.clamp(0, latest);
            for time in [&mut e.tab.created_at, &mut e.tab.last_active_at] {
                *time = time.map(|v| v.clamp(0, latest));
            }
            e.tab.home_url = None;
            e.tab.keep_active = false;
            e.tab.end_panel();
            !e.tab.id.is_empty()
                && allowed(&e.tab.url, Source::Stored)
                && !self.archived_here_only(e, &here)
        });
        let remote = archive::newest(remote, archive::SYNCED_MOST);
        let mine = self.archive_for_sync();
        let sent: HashSet<archive::Key> = mine.iter().map(ArchivedTab::key).collect();
        let merged = archive::merge(
            self.synced_archive.as_deref(),
            &mine,
            &remote,
            chain.left_out_before.as_ref(),
        );
        let kept = std::mem::take(&mut self.archive)
            .into_iter()
            .filter(|e| !sent.contains(&e.key()));
        self.archive = archive::newest(kept.chain(merged).collect(), usize::MAX);
        self.synced_archive = Some(archive::keys(&remote));
    }

    /// Whether `remote` still holds a space or favorite that this device
    /// keeps to itself: an old copy, written before it was taken out of
    /// sync here or by a device that has not heard of it.
    fn holds_unsynced(&self, remote: &SidebarSnapshot) -> bool {
        (remote.spaces.iter()).any(|sp| self.unsynced_spaces.contains(&sp.id))
            || (remote.favorites.iter()).any(|f| self.unsynced_favorites.contains(&f.tab.id))
    }

    /// Put what this device keeps to itself into `remote`, the sidebar that
    /// is about to replace ours, in place of what `remote` says about it:
    ///
    /// - the spaces kept here (`unsynced_spaces`): ours stay. A copy of one
    ///   in `remote` is old and dropped (`holds_unsynced`);
    /// - the favorites kept here (`unsynced_favorites`): the same;
    /// - the profiles that only they use (`unsynced_profiles`) and those
    ///   profiles' favorites: ours count, whatever the other device lists;
    /// - a tab or folder of such a space, or such a favorite, that `remote`
    ///   has elsewhere moved there.
    ///
    /// Spaces, profiles and favorites keep their places in the lists.
    fn keep_unsynced(&self, remote: &mut SidebarSnapshot) {
        // The private space is never sent either, and stays the same way.
        let mut kept = self.unsynced_spaces.clone();
        kept.extend(self.private_space.clone());
        if kept.is_empty() && self.unsynced_favorites.is_empty() {
            return;
        }
        let mut here = self.profiles_only_of(&kept);
        here.extend(self.profiles_only_of_kept_favorites());
        let ours = |f: &magnetite_core::Favorite| {
            here.contains(&f.profile_id) || self.unsynced_favorites.contains(&f.tab.id)
        };
        remote.spaces.retain(|sp| !kept.contains(&sp.id));
        remote.profiles.retain(|p| !here.contains(&p.id));
        remote.favorites.retain(|f| !ours(f));
        let mut taken: HashSet<String> = remote.all_tabs().map(|t| t.id.clone()).collect();
        for sp in &remote.spaces {
            node_ids(&sp.pinned, &mut taken);
        }
        for (at, profile) in self.sidebar.profiles.iter().enumerate() {
            if here.contains(&profile.id) {
                let at = at.min(remote.profiles.len());
                remote.profiles.insert(at, profile.clone());
            }
        }
        // At their places among the favorites, as far as those go.
        for (at, favorite) in self.sidebar.favorites.iter().enumerate() {
            if ours(favorite) && !taken.contains(&favorite.tab.id) {
                let at = at.min(remote.favorites.len());
                remote.favorites.insert(at, favorite.clone());
            }
        }
        for (at, space) in self.sidebar.spaces.iter().enumerate() {
            if kept.contains(&space.id) {
                let mut space = space.clone();
                drop_taken(&mut space.pinned, &taken);
                space.today.retain(|t| !taken.contains(&t.id));
                remote.spaces.insert(at.min(remote.spaces.len()), space);
            }
        }
    }

    /// The sidebar as saved: Today tabs and favorites of private profiles
    /// stay in memory, like their pages, and are gone when Magnetite quits
    /// (pinned tabs, which a private space keeps, stay). So does a private
    /// profile no space or tab of a space runs in: one made for a favorite
    /// is named after its site. Nothing of the private space is in it: not
    /// the space, not its profiles.
    pub fn lasting_sidebar(&self) -> SidebarSnapshot {
        let mut snap = self.sidebar.clone();
        (snap.spaces).retain(|sp| Some(&sp.id) != self.private_space.as_ref());
        (snap.profiles).retain(|p| !self.private_profiles.contains(&p.id));
        forget_private(&mut snap, &|t, _| self.is_private_tab(&t.id));
        let in_spaces = space_profiles(&snap);
        (snap.profiles).retain(|p| !p.ephemeral || in_spaces.contains(&p.id));
        snap
    }

    /// `snap`, a sidebar of the sync chain (`synced_sidebar`), as this
    /// device keeps it: what runs in a profile private here is left out as
    /// `lasting_sidebar` leaves it out of the device's own, so it is neither
    /// saved nor taken for a change of this device's. The copy can come
    /// from another device, or from before a profile was made private, so
    /// it is judged by this device's profiles as they are now, the way
    /// `is_private_tab` judges.
    pub(super) fn lasting_copy(&self, snap: &SidebarSnapshot) -> SidebarSnapshot {
        let profile = |id: &str| self.sidebar.profiles.iter().find(|p| p.id == id);
        let mut snap = snap.clone();
        forget_private(&mut snap, &|t, owner| match &t.profile_id {
            // A profile of its own that this device does not have: private.
            Some(own) => profile(own).is_none_or(|p| p.ephemeral),
            None => profile(owner).is_some_and(|p| p.ephemeral),
        });
        let in_spaces = space_profiles(&snap);
        let private = |id: &str| profile(id).is_some_and(|p| p.ephemeral);
        (snap.profiles).retain(|p| !private(&p.id) || in_spaces.contains(&p.id));
        snap
    }
}

/// The profiles that a space of `snap` or a tab of a space runs in. A
/// private profile that is not among them runs only what is not kept
/// (favorites, Today tabs), or nothing: it is not kept either, and its
/// name, made from the site's, goes with it.
fn space_profiles(snap: &SidebarSnapshot) -> HashSet<Id> {
    let mut ids = HashSet::new();
    for sp in &snap.spaces {
        let tabs = sp
            .pinned
            .iter()
            .flat_map(SidebarNode::tabs)
            .chain(&sp.today);
        ids.extend(tabs.filter_map(|t| t.profile_id.clone()));
        ids.insert(sp.profile_id.clone());
    }
    ids
}

/// Take out of `snap`, a sidebar from the chain, the favorites of profiles
/// it marks private, and those profiles where nothing else uses them: an
/// earlier version sent them, private favorites do not sync. Not those of
/// a profile `lasting` here. True if there were any.
fn drop_private_favorites(snap: &mut SidebarSnapshot, lasting: &dyn Fn(&str) -> bool) -> bool {
    let private: HashSet<Id> = (snap.profiles.iter())
        .filter(|p| p.ephemeral && !lasting(&p.id))
        .map(|p| p.id.clone())
        .collect();
    if private.is_empty() {
        return false;
    }
    let before = snap.favorites.len();
    (snap.favorites).retain(|f| !private.contains(&f.profile_id));
    if snap.favorites.len() == before {
        return false;
    }
    let used: HashSet<Id> = snap.profiles_in_use().cloned().collect();
    (snap.profiles).retain(|p| !private.contains(&p.id) || used.contains(&p.id));
    true
}

/// Take out of `snap` what private profiles keep in memory: the Today tabs
/// and favorites `private` names go (a list of favorites with them), and
/// such pinned tabs keep their home address, not where they went (the
/// page's later addresses and titles are browsing in a private profile).
/// `private` gets a tab and the profile of the space or favorites list it
/// is in.
fn forget_private(snap: &mut SidebarSnapshot, private: &dyn Fn(&TabItem, &str) -> bool) {
    snap.favorites.retain(|f| !private(&f.tab, &f.profile_id));
    each_pinned(snap, &mut |t, owner| {
        if private(t, owner) {
            if let Some(home) = &t.home_url {
                t.url.clone_from(home);
            }
            if !t.custom_title {
                t.title.clone_from(&t.url);
            }
        }
    });
    for space in &mut snap.spaces {
        space.today.retain(|t| !private(t, &space.profile_id));
    }
}

/// Put back into `snap`, the sidebar about to be written over `chain` (the
/// one on the sync server), what `chain` holds in profiles that are private
/// on this device and still in `snap`. This device never sends their Today
/// tabs or favorites, and their pinned tabs only at their home address
/// (`lasting_sidebar`):
/// left out, they would count as closed, or gone home, on the devices where
/// the profile is not private. So they are written as the chain has them:
/// its Today tabs that `snap` lacks go back to their places, and pinned tabs
/// take the chain's address, and its title unless this device named them. Nothing of this device's browsing in them is sent. Which
/// profiles are private is read from `snap`, whose profiles are this
/// device's.
pub fn carry_private_tabs(snap: &mut SidebarSnapshot, chain: &SidebarSnapshot) {
    let private: HashSet<Id> = (snap.profiles.iter())
        .filter(|p| p.ephemeral)
        .map(|p| p.id.clone())
        .collect();
    if private.is_empty() {
        return;
    }
    let runs_private =
        |t: &TabItem, owner: &str| private.contains(t.profile_id.as_deref().unwrap_or(owner));
    let there: HashMap<&str, &TabItem> = (chain.spaces.iter())
        .flat_map(|sp| sp.pinned.iter().flat_map(SidebarNode::tabs))
        .map(|t| (t.id.as_str(), t))
        .collect();
    each_pinned(snap, &mut |t, owner| {
        if let Some(theirs) = there.get(t.id.as_str())
            && runs_private(t, owner)
        {
            t.url.clone_from(&theirs.url);
            if !t.custom_title {
                t.title.clone_from(&theirs.title);
            }
        }
    });
    let sent: HashSet<Id> = snap.all_tabs().map(|t| t.id.clone()).collect();
    for space in &mut snap.spaces {
        let Some(theirs) = chain.spaces.iter().find(|sp| sp.id == space.id) else {
            continue;
        };
        for (at, t) in theirs.today.iter().enumerate() {
            if runs_private(t, &space.profile_id) && !sent.contains(&t.id) {
                space.today.insert(at.min(space.today.len()), t.clone());
            }
        }
    }
}

/// Call `f` with each pinned tab of `snap`, and the profile of its space.
fn each_pinned(snap: &mut SidebarSnapshot, f: &mut dyn FnMut(&mut TabItem, &str)) {
    fn walk(nodes: &mut [SidebarNode], owner: &str, f: &mut dyn FnMut(&mut TabItem, &str)) {
        for node in nodes {
            match node {
                SidebarNode::Tab(t) => f(t, owner),
                SidebarNode::Folder(folder) => walk(&mut folder.children, owner, f),
            }
        }
    }
    for space in &mut snap.spaces {
        walk(&mut space.pinned, &space.profile_id, f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magnetite_core::{Folder, Profile};

    use crate::state::TabRuntime;
    use crate::state::persist::default_sidebar;
    use crate::state::testing::{state, tab};

    #[test]
    fn a_space_keeps_only_a_small_webp_as_its_own_icon() {
        use base64::Engine as _;
        let encode = |bytes: &[u8]| base64::engine::general_purpose::STANDARD.encode(bytes);
        let webp = |len: usize| {
            let mut bytes = b"RIFF\0\0\0\0WEBP".to_vec();
            bytes.resize(len, 0);
            encode(&bytes)
        };
        assert!(icon_image_ok(&webp(MAX_ICON_IMAGE_BYTES)));
        assert!(!icon_image_ok(&webp(MAX_ICON_IMAGE_BYTES + 1)));
        assert!(!icon_image_ok(&encode(b"\x89PNG\r\n\x1a\n0000")));
        assert!(!icon_image_ok("not base64"));

        // What another device sends is held to the same.
        let mut snap = default_sidebar();
        snap.spaces[0].icon_image = Some(webp(MAX_ICON_IMAGE_BYTES + 1));
        sanitise_snapshot(&mut snap);
        assert_eq!(snap.spaces[0].icon_image, None);
        snap.spaces[0].icon_image = Some(webp(64));
        sanitise_snapshot(&mut snap);
        assert_eq!(snap.spaces[0].icon_image, Some(webp(64)));
    }

    #[test]
    fn private_pinned_tabs_keep_only_their_home_address() {
        let mut s = state();
        s.sidebar.profiles.push(Profile {
            id: "private".into(),
            name: "Private".into(),
            is_default: false,
            ephemeral: true,
            isolated: false,
            color: None,
            other: magnetite_core::Other::new(),
        });
        if let SidebarNode::Tab(t) = &mut s.sidebar.spaces[0].pinned[0] {
            t.profile_id = Some("private".into());
            t.url = "https://example.org/p/secret-page".into();
            t.title = "Secret page".into();
        }
        let lasting = s.lasting_sidebar();
        let SidebarNode::Tab(t) = &lasting.spaces[0].pinned[0] else {
            panic!("pinned tab expected");
        };
        assert_eq!(t.url, "https://example.org/p");
        assert_eq!(t.title, "https://example.org/p");
    }

    #[test]
    fn a_private_favorite_and_its_profile_are_neither_saved_nor_synced() {
        use crate::state::profiles::ChosenProfile;
        let mut s = state();
        let (kept, _) = (s.add_favorite("https://example.org/mail", "example.org", None)).unwrap();
        let (secret, profile) = (s.add_favorite(
            "https://example.net/",
            "example.net",
            Some(ChosenProfile::Private),
        ))
        .unwrap();
        // A space switched to Private keeps its profile on disk: the space
        // comes back, signed out.
        s.sidebar.profiles.push(Profile {
            id: "space".into(),
            name: "Journal (private)".into(),
            is_default: false,
            ephemeral: true,
            isolated: false,
            color: None,
            other: magnetite_core::Other::new(),
        });
        s.sidebar.spaces.push(magnetite_core::Space {
            id: "journal".into(),
            profile_id: "space".into(),
            pinned: vec![],
            today: vec![],
            ..s.sidebar.spaces[0].clone()
        });
        let profiles = |snap: &SidebarSnapshot| -> Vec<String> {
            snap.profiles.iter().map(|p| p.id.clone()).collect()
        };
        for snap in [s.lasting_sidebar(), s.sidebar_for_sync()] {
            assert!(snap.all_tabs().any(|t| t.id == kept));
            assert!(snap.all_tabs().all(|t| t.id != secret));
            assert!(snap.favorites.iter().all(|f| f.profile_id != profile));
            assert!(!profiles(&snap).contains(&profile), "{:?}", profiles(&snap));
        }
        let lasting = profiles(&s.lasting_sidebar());
        assert!(lasting.contains(&"space".to_string()), "{lasting:?}");
        let saved = serde_json::to_string(&s.saved_form()).unwrap();
        assert!(!saved.contains("example.net"), "{saved}");

        // A tab opened from its page runs in the profile: neither is kept.
        s.sidebar.spaces[0].today.push(TabItem {
            profile_id: Some(profile.clone()),
            ..tab("opened")
        });
        for snap in [s.lasting_sidebar(), s.sidebar_for_sync()] {
            assert!(snap.profiles.iter().all(|p| p.id != profile));
        }

        // A pull leaves it a favorite here, in its profile, until Magnetite
        // quits; also when the arriving sidebar names the profile.
        let mut sent = s.sidebar_for_sync();
        let named = s.sidebar.profiles.iter().find(|p| p.id == profile);
        sent.profiles.push(named.unwrap().clone());
        s.adopt_pull(Some(sent), None, vec![]);
        assert!(s.is_favorite(&secret) && s.is_private_tab(&secret));
        assert_eq!(s.profile_for_tab(&secret), Some(profile));
        assert_eq!(s.sidebar.all_tabs().filter(|t| t.id == secret).count(), 1);
    }

    #[test]
    fn a_favorite_just_made_private_here_wins_over_the_chains_copy() {
        let mut s = state();
        let (fav, _) = (s.add_favorite("https://example.org/mail", "example.org", None)).unwrap();
        s.settings.sync.enabled = true;
        s.synced_sidebar = Some(s.sidebar_for_sync());
        // Made private here; meanwhile another device opened it.
        let mut theirs = s.sidebar_for_sync();
        let lists = theirs.favorites.iter_mut().map(|f| &mut f.tab);
        let there = lists.into_iter().find(|t| t.id == fav).unwrap();
        there.title = "Inbox".into();
        let private = s.add_profile("example.org (private)", true);
        s.find_tab_mut(&fav).unwrap().profile_id = Some(private.clone());
        s.normalise_favorites();
        s.adopt_pull(Some(theirs), None, vec![]);
        assert_eq!(
            s.sidebar.all_tabs().filter(|t| t.id == fav).count(),
            1,
            "once"
        );
        assert_eq!(s.profile_for_tab(&fav), Some(private));
        assert!(s.lasting_sidebar().all_tabs().all(|t| t.id != fav));
    }

    #[test]
    fn a_favorite_whose_own_profile_is_gone_stays_a_favorite_through_a_pull() {
        let mut s = state();
        crate::state::testing::favorite(
            &mut s,
            TabItem {
                profile_id: Some("gone".into()),
                home_url: Some("https://example.org/f".into()),
                ..tab("f")
            },
        );
        assert!(s.is_private_tab("f"));
        s.adopt_pull(Some(s.sidebar_for_sync()), None, vec![]);
        assert!(s.is_favorite("f"));
        assert_eq!(s.sidebar.all_tabs().filter(|t| t.id == "f").count(), 1);
    }

    #[test]
    fn private_favorites_an_earlier_version_synced_are_written_off_the_chain() {
        let mut s = state();
        s.settings.sync.enabled = true;
        let mut chain = s.sidebar_for_sync();
        s.synced_sidebar = Some(chain.clone());
        chain.profiles.push(Profile {
            id: "old".into(),
            name: "example.net (private)".into(),
            is_default: false,
            ephemeral: true,
            isolated: false,
            color: None,
            other: magnetite_core::Other::new(),
        });
        chain.favorites.push(magnetite_core::Favorite {
            profile_id: "old".into(),
            tab: TabItem {
                home_url: Some("https://example.net/".into()),
                ..TabItem::new("old-fav", "https://example.net/", "example.net")
            },
        });
        // One the chain marks private but that is lasting here stays.
        s.sidebar.profiles.push(Profile {
            id: "work".into(),
            name: "Work".into(),
            is_default: false,
            ephemeral: false,
            isolated: false,
            color: None,
            other: magnetite_core::Other::new(),
        });
        let mut work = s.sidebar.profiles.last().unwrap().clone();
        work.ephemeral = true;
        chain.profiles.push(work);
        chain.favorites.push(magnetite_core::Favorite {
            profile_id: "work".into(),
            tab: tab("w"),
        });
        s.adopt_pull(Some(chain), None, vec![]);
        assert!(s.find_tab("old-fav").is_none(), "not taken");
        assert!(s.sidebar.profiles.iter().all(|p| p.id != "old"));
        assert!(s.is_favorite("w") && !s.is_private_tab("w"));
        assert!(s.sidebar_to_write(), "the chain loses it");
        let saved = serde_json::to_string(&s.saved_form()).unwrap();
        assert!(!saved.contains("example.net"), "{saved}");
    }

    /// A snapshot as another device would sync it: one space, its own tabs.
    fn remote(tabs: &[&str]) -> SidebarSnapshot {
        let mut snap = default_sidebar();
        snap.spaces[0].today = tabs.iter().map(|t| tab(t)).collect();
        snap
    }

    #[test]
    fn a_pull_keeps_open_pages_this_devices_profiles_and_private_tabs() {
        let mut s = state();
        // A private profile only this device has, and its tab on screen.
        s.sidebar.profiles.push(Profile {
            id: "secret".into(),
            name: "Private".into(),
            is_default: false,
            ephemeral: true,
            isolated: false,
            color: None,
            other: magnetite_core::Other::new(),
        });
        let sid = s.active_space.clone();
        s.sidebar.spaces[0].today.push(TabItem {
            profile_id: Some("secret".into()),
            ..tab("p1")
        });
        s.active_tab.insert(sid, "p1".into());
        for (id, page) in [("a", 1), ("p1", 2), ("c", 3)] {
            s.runtime.insert(
                id.into(),
                TabRuntime {
                    content: Some(page),
                    ..Default::default()
                },
            );
        }

        // The other device has "a" and a new "x", but neither "c" nor "p1".
        let close = s.adopt_pull(Some(remote(&["a", "x"])), None, vec![("sidebar".into(), 4)]);

        assert_eq!(
            close,
            vec![3],
            "only the page of the tab that is gone closes"
        );
        assert!(
            s.sidebar.profiles.iter().any(|p| p.id == "secret"),
            "local profile kept"
        );
        assert!(s.is_private_tab("p1"), "kept tab stays private");
        assert!(
            !s.lasting_sidebar().all_tabs().any(|t| t.id == "p1"),
            "and is neither saved nor synced"
        );
        assert_eq!(s.runtime["a"].content, Some(1), "surviving page stays open");
        assert!(!s.runtime.contains_key("x"), "nothing new loads by itself");
        assert_eq!(s.settings.sync.versions["sidebar"], 4);
    }

    #[test]
    fn what_this_device_changed_is_merged_into_the_sidebar_that_arrives() {
        let mut s = state();
        s.settings.sync.enabled = true;
        // Both devices agree, then each goes its own way.
        let agreed = s.sidebar_for_sync();
        s.synced_sidebar = Some(agreed.clone());
        assert!(!s.sidebar_to_write());
        // Here: a tab opened (not in front), one closed, one renamed.
        s.sidebar.spaces[0].today.push(tab("mine"));
        s.sidebar.spaces[0].today.retain(|t| t.id != "c");
        s.find_tab_mut("p").unwrap().title = "Mine".into();
        s.runtime.insert(
            "mine".into(),
            TabRuntime {
                content: Some(7),
                ..Default::default()
            },
        );
        assert!(s.sidebar_to_write());
        // There: a tab opened, another closed, the space renamed.
        let mut theirs = agreed;
        theirs.spaces[0].today.insert(0, tab("theirs"));
        theirs.spaces[0].today.retain(|t| t.id != "a");
        theirs.spaces[0].title = "Renamed".into();

        let close = s.adopt_pull(Some(theirs.clone()), None, vec![("sidebar".into(), 5)]);
        assert!(close.is_empty(), "the page of this device's new tab stays");
        let today: Vec<&str> = (s.sidebar.spaces[0].today.iter())
            .map(|t| t.id.as_str())
            .collect();
        assert_eq!(today, ["theirs", "b", "mine"]);
        assert_eq!(s.sidebar.spaces[0].title, "Renamed");
        assert_eq!(s.find_tab("p").unwrap().1.title, "Mine");
        assert_eq!(s.runtime["mine"].content, Some(7));
        // The chain has the other device's sidebar: this one writes.
        assert_eq!(s.synced_sidebar.as_ref(), Some(&theirs));
        assert!(s.sidebar_to_write());

        // Once written, there is nothing more to write, and a sidebar
        // that arrives then is taken as it is.
        s.synced_sidebar = Some(s.sidebar_for_sync());
        let mut next = s.sidebar_for_sync();
        next.spaces[0].today.retain(|t| t.id != "mine");
        s.adopt_pull(Some(next), None, vec![("sidebar".into(), 7)]);
        assert!(s.find_tab("mine").is_none());
        assert!(!s.sidebar_to_write());
    }

    fn archived(id: &str, space: &str, at: i64) -> ArchivedTab {
        ArchivedTab {
            tab: tab(id),
            space_id: space.into(),
            archived_at: at,
            other: magnetite_core::Other::new(),
        }
    }

    #[test]
    fn tabs_of_a_deleted_space_kept_here_stay_out_of_sync() {
        let mut s = state();
        s.sidebar.spaces.push(magnetite_core::Space {
            id: "here".into(),
            title: "Here".into(),
            profile_id: "default".into(),
            today: vec![tab("x")],
            ..Default::default()
        });
        assert!(s.set_space_synced("here", false));
        s.delete_space("here");
        assert!(s.archive.iter().any(|e| e.tab.id == "x"));
        assert!(s.archive_for_sync().iter().all(|e| e.tab.id != "x"));
        assert!(s.unsynced_spaces.contains("here"));
        // A space kept here that leaves nothing in the archive is gone.
        s.sidebar.spaces.push(magnetite_core::Space {
            id: "empty".into(),
            title: "Empty".into(),
            profile_id: "default".into(),
            ..Default::default()
        });
        assert!(s.set_space_synced("empty", false));
        s.delete_space("empty");
        assert!(!s.unsynced_spaces.contains("empty"));
    }

    #[test]
    fn tabs_closed_and_brought_back_on_other_devices_are_so_here() {
        let mut s = state();
        s.settings.sync.enabled = true;
        let space = s.active_space.clone();
        s.sidebar.spaces.push(magnetite_core::Space {
            id: "here".into(),
            title: "Here".into(),
            profile_id: "default".into(),
            ..Default::default()
        });
        assert!(s.set_space_synced("here", false));
        // Agreed on `a` and `b`; `own` is of a space kept on this device.
        s.archive = vec![
            archived("a", &space, 1),
            archived("b", &space, 2),
            archived("own", "here", 3),
        ];
        s.synced_archive = Some(archive::keys(&s.archive_for_sync()));
        assert_eq!(s.archive_for_sync().len(), 2);
        assert!(!s.archive_to_write());
        // Here `b` was brought back and `mine` closed.
        s.archive.remove(1);
        s.archive.push(archived("mine", &space, 6));
        assert!(s.archive_to_write());
        // There `a` was deleted and `theirs` closed; something that is no
        // web page got in, and an old copy of the space kept here closed
        // `own` later and `there`.
        let mut theirs = vec![
            archived("b", &space, 2),
            archived("theirs", &space, 5),
            archived("own", "here", 7),
            archived("there", "here", 8),
        ];
        theirs.push(ArchivedTab {
            tab: TabItem {
                url: "javascript:alert(1)".into(),
                keep_active: true,
                ..tab("bad")
            },
            ..archived("bad", &space, 4)
        });
        s.adopt_archive(archive::Archive::new(theirs));
        let ids: Vec<&str> = s.archive.iter().map(|e| e.tab.id.as_str()).collect();
        assert_eq!(ids, ["own", "theirs", "mine"]);
        assert_eq!(
            s.archive[0].archived_at, 3,
            "the space kept here is as it was"
        );
        // The chain does not have `mine` yet, and still has `b`.
        assert!(s.archive_to_write());
        let sent: Vec<String> = (s.archive_for_sync().iter())
            .map(|e| e.tab.id.clone())
            .collect();
        assert_eq!(sent, ["theirs", "mine"]);
    }

    #[test]
    fn a_device_that_never_agreed_with_the_chain_takes_its_sidebar() {
        let mut s = state();
        s.settings.sync.enabled = true;
        // Just joined: nothing to tell its own changes by.
        s.sidebar.spaces[0].today.push(tab("mine"));
        s.adopt_pull(Some(remote(&["x"])), None, vec![("sidebar".into(), 1)]);
        assert!(s.find_tab("mine").is_none());
        assert!(s.find_tab("x").is_some());
        assert!(!s.sidebar_to_write());
    }

    #[test]
    fn a_merge_that_leaves_no_space_takes_the_chains_sidebar() {
        let mut s = state();
        s.settings.sync.enabled = true;
        let first = s.active_space.clone();
        s.sidebar.spaces.push(magnetite_core::Space {
            id: "second".into(),
            title: "Second".into(),
            pinned: vec![],
            today: vec![tab("x")],
            ..s.sidebar.spaces[0].clone()
        });
        let agreed = s.sidebar_for_sync();
        s.synced_sidebar = Some(agreed.clone());
        // Each device removes the space the other keeps.
        s.sidebar.spaces.retain(|sp| sp.id == "second");
        let mut theirs = agreed;
        theirs.spaces.retain(|sp| sp.id == first);

        s.adopt_pull(Some(theirs.clone()), None, vec![("sidebar".into(), 5)]);
        let spaces: Vec<&str> = s.sidebar.spaces.iter().map(|sp| sp.id.as_str()).collect();
        assert_eq!(spaces, [first.as_str()]);
        assert!(s.find_tab("b").is_some());
        assert_eq!(s.active_space, first);
        assert_eq!(s.settings.sync.versions["sidebar"], 5);
        assert!(!s.sidebar_to_write());
    }

    #[test]
    fn what_the_chain_holds_in_a_profile_private_here_is_written_as_it_is_there() {
        let mut s = state();
        // Private here; on the other device it is not.
        s.sidebar.profiles.push(Profile {
            id: "secret".into(),
            name: "Secret".into(),
            is_default: false,
            ephemeral: true,
            isolated: false,
            color: None,
            other: magnetite_core::Other::new(),
        });
        for id in ["b", "p"] {
            s.find_tab_mut(id).unwrap().profile_id = Some("secret".into());
        }
        // Browsed here: none of it is sent.
        s.find_tab_mut("b").unwrap().url = "https://example.org/here".into();
        s.find_tab_mut("p").unwrap().url = "https://example.org/here".into();
        // The chain: the other device's tabs in that profile, where it went
        // with them, and a tab that is gone here and was not private.
        let mut chain = s.sidebar_for_sync();
        let theirs = |id: &str| TabItem {
            profile_id: Some("secret".into()),
            url: format!("https://example.org/there/{id}"),
            ..tab(id)
        };
        let today = &mut chain.spaces[0].today;
        today.insert(1, theirs("t"));
        today.insert(2, theirs("b"));
        today.push(tab("closed"));
        let SidebarNode::Tab(pinned) = &mut chain.spaces[0].pinned[0] else {
            panic!("a pinned tab")
        };
        pinned.url = "https://example.org/there/p".into();
        pinned.title = "There".into();

        let mut sent = s.sidebar_for_sync();
        carry_private_tabs(&mut sent, &chain);
        let today: Vec<&str> = sent.spaces[0].today.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(today, ["a", "t", "b", "c"]);
        assert_eq!(sent.spaces[0].today[2].url, "https://example.org/there/b");
        let pinned = sent.spaces[0].pinned[0].tabs().next().unwrap();
        assert_eq!(pinned.url, "https://example.org/there/p");
        assert_eq!(pinned.title, "There");
        assert!(!serde_json::to_string(&sent).unwrap().contains("/here"));
    }

    #[test]
    fn what_a_device_never_sends_survives_a_pull() {
        let mut s = state();
        s.sidebar.profiles.push(Profile {
            id: "secret".into(),
            name: "Private".into(),
            is_default: false,
            ephemeral: true,
            isolated: false,
            color: None,
            other: magnetite_core::Other::new(),
        });
        // Neither in front: a Settings tab and a private Today tab.
        s.sidebar.spaces[0].today.push(TabItem {
            url: "magnetite://ui/settings".into(),
            ..tab("settings")
        });
        s.sidebar.spaces[0].today.push(TabItem {
            profile_id: Some("secret".into()),
            ..tab("hidden")
        });
        for (id, page) in [("settings", 1), ("hidden", 2)] {
            s.runtime.insert(
                id.into(),
                TabRuntime {
                    content: Some(page),
                    ..Default::default()
                },
            );
        }
        let sent = s.sidebar_for_sync();
        assert!(
            !sent
                .all_tabs()
                .any(|t| t.id == "settings" || t.id == "hidden")
        );
        // The chain's sidebar is this device's own, as another device took
        // it and wrote it back: nothing of this device's goes.
        let close = s.adopt_pull(Some(sent), None, vec![]);
        assert!(close.is_empty(), "{close:?}");
        assert!(s.find_tab("settings").is_some() && s.find_tab("hidden").is_some());
        assert!(s.is_private_tab("hidden"));
        // And there is nothing to write: what it would send is what it took.
        assert_eq!(s.synced_sidebar, Some(s.sidebar_for_sync()));
    }

    #[test]
    fn a_private_pinned_tab_never_tells_where_it_went() {
        let mut s = state();
        s.sidebar.profiles.push(Profile {
            id: "secret".into(),
            name: "Private".into(),
            is_default: false,
            ephemeral: true,
            isolated: false,
            color: None,
            other: magnetite_core::Other::new(),
        });
        // Private through a profile of its own: a space is never private.
        if let SidebarNode::Tab(t) = &mut s.sidebar.spaces[0].pinned[0] {
            t.profile_id = Some("secret".into());
            t.url = "https://example.org/p/secret-page".into();
        }
        s.runtime.insert(
            "p".into(),
            TabRuntime {
                content: Some(1),
                ..Default::default()
            },
        );
        // Another device holding the sync code takes the home page away.
        let mut theirs = s.lasting_sidebar();
        if let SidebarNode::Tab(t) = &mut theirs.spaces[0].pinned[0] {
            t.home_url = None;
        }
        s.adopt_pull(Some(theirs), None, vec![]);
        let saved = serde_json::to_string(&s.lasting_sidebar()).unwrap();
        assert!(!saved.contains("secret-page"), "{saved}");
    }

    #[test]
    fn which_profile_is_the_default_one_is_this_devices() {
        let mut s = state();
        s.sidebar.profiles.push(Profile {
            id: "secret".into(),
            name: "Private".into(),
            is_default: false,
            ephemeral: true,
            isolated: false,
            color: None,
            other: magnetite_core::Other::new(),
        });
        let mut theirs = remote(&["a"]);
        theirs.profiles[0].is_default = false;
        theirs.profiles.push(Profile {
            id: "secret".into(),
            name: "Private".into(),
            is_default: true,
            ephemeral: false,
            isolated: false,
            color: None,
            other: magnetite_core::Other::new(),
        });
        s.adopt_pull(Some(theirs), None, vec![]);
        // Still a context of its own, in memory: not the default store.
        assert!(s.context(Some("secret")).is_some_and(|c| c.ephemeral));
        assert_eq!(s.default_profile_id(), "default");
    }

    #[test]
    fn a_page_that_must_reload_leaves_its_split() {
        let mut s = state();
        s.sidebar.profiles.push(Profile {
            id: "work".into(),
            name: "Work".into(),
            is_default: false,
            ephemeral: false,
            isolated: false,
            color: None,
            other: magnetite_core::Other::new(),
        });
        let space = s.active_space.clone();
        assert!(s.split_insert(Some("a"), "b", magnetite_core::split::Side::Right));
        s.active_tab.insert(space, "a".into());
        for (id, page) in [("a", 1), ("b", 2)] {
            s.runtime.insert(
                id.into(),
                TabRuntime {
                    content: Some(page),
                    ..Default::default()
                },
            );
        }
        // Another device moved "b" to another profile.
        let mut theirs = s.lasting_sidebar();
        let b = theirs.spaces[0]
            .today
            .iter_mut()
            .find(|t| t.id == "b")
            .unwrap();
        b.profile_id = Some("work".into());
        let close = s.adopt_pull(Some(theirs), None, vec![]);
        assert_eq!(close, vec![2]);
        // Shown in the split, it would load in the other profile by itself.
        assert_eq!(s.visible_panes(), vec!["a"]);
    }

    #[test]
    fn a_favorite_removed_elsewhere_does_not_come_back() {
        let mut s = state();
        s.sidebar.profiles.push(Profile {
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
            tab: TabItem {
                home_url: Some("https://example.org/chat".into()),
                ..tab("chat")
            },
        });
        // The other device moved the last favorite of "work" into Today.
        let mut theirs = s.lasting_sidebar();
        theirs.favorites.retain(|f| f.profile_id != "work");
        theirs.spaces[0].today.push(tab("chat"));
        s.adopt_pull(Some(theirs), None, vec![]);
        assert!(!s.sidebar.favorites.iter().any(|f| f.tab.id == "chat"));
        assert_eq!(s.sidebar.all_tabs().filter(|t| t.id == "chat").count(), 1);
    }

    #[test]
    fn a_space_from_a_device_with_private_spaces_arrives_in_a_lasting_profile() {
        let mut s = state();
        s.settings.sync.enabled = true;
        // An earlier version elsewhere switched one of its spaces to Private.
        let mut theirs = remote(&["a"]);
        theirs.profiles.push(Profile {
            id: "theirs".into(),
            name: "Journal (private)".into(),
            is_default: false,
            ephemeral: true,
            isolated: false,
            color: None,
            other: magnetite_core::Other::new(),
        });
        theirs.spaces.push(magnetite_core::Space {
            id: "journal".into(),
            title: "Journal".into(),
            profile_id: "theirs".into(),
            today: vec![tab("j")],
            ..theirs.spaces[0].clone()
        });
        s.adopt_pull(Some(theirs), None, vec![]);
        assert_eq!(s.space("journal").unwrap().profile_id, "journal-kept");
        assert!(!s.is_private_tab("j"));
        assert!(s.sidebar.profiles.iter().all(|p| p.id != "theirs"));
        // And so it is sent, at once: the other devices take that profile.
        assert!(s.sidebar_to_write());
        let sent = s.sidebar_for_sync();
        assert!(
            sent.profiles
                .iter()
                .any(|p| p.id == "journal-kept" && !p.ephemeral)
        );
    }

    #[test]
    fn a_pull_cannot_make_a_private_profile_lasting() {
        let mut s = state();
        let private = |ephemeral| Profile {
            id: "secret".into(),
            name: "Private".into(),
            is_default: false,
            ephemeral,
            isolated: false,
            color: None,
            other: magnetite_core::Other::new(),
        };
        s.sidebar.profiles.push(private(true));
        let sid = s.active_space.clone();
        s.sidebar.spaces[0].today.push(TabItem {
            profile_id: Some("secret".into()),
            ..tab("p1")
        });
        s.active_tab.insert(sid, "p1".into());
        s.runtime.insert(
            "p1".into(),
            TabRuntime {
                content: Some(7),
                ..Default::default()
            },
        );
        // Another device holding the sync code says the profile is not private.
        let mut snap = remote(&["a"]);
        snap.profiles.push(private(false));
        let close = s.adopt_pull(Some(snap), None, vec![]);
        assert!(close.is_empty(), "{close:?}");
        assert!(
            s.sidebar
                .profiles
                .iter()
                .any(|p| p.id == "secret" && p.ephemeral)
        );
        assert!(s.is_private_tab("p1"));
        assert!(
            !s.lasting_sidebar().all_tabs().any(|t| t.id == "p1"),
            "the private page is neither saved nor synced"
        );
    }

    #[test]
    fn open_pages_keep_their_address_and_close_when_moved_to_another_profile() {
        let mut s = state();
        s.sidebar.profiles.push(Profile {
            id: "work".into(),
            name: "Work".into(),
            is_default: false,
            ephemeral: false,
            isolated: false,
            color: None,
            other: magnetite_core::Other::new(),
        });
        for (id, page) in [("a", 1), ("b", 2)] {
            s.runtime.insert(
                id.into(),
                TabRuntime {
                    content: Some(page),
                    ..Default::default()
                },
            );
        }
        let mut snap = remote(&["a", "b"]);
        // Another device labels the page open here as someone else's site,
        // and moves the other tab to another profile.
        snap.spaces[0].today[0].url = "https://bank.example/login".into();
        snap.spaces[0].today[0].title = "Bank".into();
        snap.spaces[0].today[1].profile_id = Some("work".into());
        let close = s.adopt_pull(Some(snap), None, vec![]);

        let (_, a) = s.find_tab("a").unwrap();
        assert_eq!(
            (a.url.as_str(), a.title.as_str()),
            ("https://example.org/a", "a"),
            "the address and title are the page's"
        );
        assert_eq!(s.runtime["a"].content, Some(1), "and it stays open");
        assert_eq!(close, vec![2], "the moved page closes");
        assert_eq!(s.runtime["b"].content, None);
    }

    #[test]
    fn a_tab_of_another_device_opens_in_a_space_that_syncs_and_is_kept() {
        let mut s = state();
        let first = s.active_space.clone();
        let local: Id = "local".into();
        s.sidebar.spaces.push(magnetite_core::Space {
            id: local.clone(),
            pinned: vec![],
            today: vec![],
            ..s.sidebar.spaces[0].clone()
        });
        s.set_space_synced(&local, false);
        let private = s.open_private_space(false);
        let gone: Id = "gone".into();

        // Named or in front, a space kept here or the private one is passed over.
        for front in [&first, &local, &private] {
            s.active_space.clone_from(front);
            for names in [&first, &local, &private, &gone] {
                assert_eq!(s.device_tab_space(Some(names)), first, "{names} in {front}");
            }
        }
        // The private space first in the list: still the one beside it.
        s.move_space(&private, 0);
        assert_eq!(s.device_tab_space(None), first);
        // No space syncs: the one in front, so the tab is not lost.
        s.set_space_synced(&first, false);
        s.active_space.clone_from(&local);
        assert_eq!(s.device_tab_space(Some(&first)), local);
    }

    #[test]
    fn a_clicked_tab_of_another_device_stays_where_its_row_was() {
        let mut s = state();
        let space = s.active_space.clone();
        let remote = |id: &str| RemoteTab {
            device: "iPhone".into(),
            id: id.into(),
            url: format!("https://example.org/{id}"),
            title: id.into(),
            space: Some(space.clone()),
        };
        let today = |s: &AppState| -> Vec<String> {
            s.space(&space)
                .unwrap()
                .today
                .iter()
                .map(|t| t.title.clone())
                .collect()
        };

        // Clicked: below this device's tabs, where the phone's rows are.
        let (_, clicked) = s.take_device_tab(&remote("clicked"), false).unwrap();
        assert_eq!(today(&s), ["a", "b", "c", "clicked"]);
        assert!(!s.find_tab(&clicked).unwrap().1.unread);
        // Sent: at the top like any new tab, unread.
        let (_, sent) = s.take_device_tab(&remote("sent"), true).unwrap();
        assert_eq!(today(&s), ["sent", "a", "b", "c", "clicked"]);
        assert!(s.find_tab(&sent).unwrap().1.unread);
        assert_eq!(s.settings.sync.taken, ["clicked", "sent"]);
        // An address not opened from stored data is neither opened nor noted.
        let unsafe_tab = RemoteTab {
            url: "javascript:alert(1)".into(),
            ..remote("x")
        };
        assert_eq!(s.take_device_tab(&unsafe_tab, false), None);
        assert_eq!(s.settings.sync.taken.len(), 2);
    }

    #[test]
    fn a_pulled_sidebar_without_spaces_is_refused_and_not_counted() {
        let mut s = state();
        let before = s.sidebar.clone();
        let mut empty = remote(&[]);
        empty.spaces.clear();
        s.adopt_pull(Some(empty), None, vec![("sidebar".into(), 9)]);
        assert_eq!(s.sidebar, before);
        assert!(!s.settings.sync.versions.contains_key("sidebar"));
        assert!(
            s.settings.sync.last_error.is_some(),
            "the refusal stays visible"
        );
    }

    #[test]
    fn foreign_data_is_made_safe_to_save() {
        let mut snap = remote(&["a", "a", "b"]);
        snap.spaces[0].accent = Some(magnetite_core::Color {
            red: f32::INFINITY,
            green: f32::NAN,
            blue: 2.0,
        });
        snap.spaces[0].today[2].last_active_at = Some(i64::MAX);
        sanitise_snapshot(&mut snap);
        let c = snap.spaces[0].accent.unwrap();
        assert_eq!((c.red, c.green, c.blue), (0.5, 0.5, 1.0));
        let ids: Vec<_> = snap.spaces[0].today.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["a", "b"], "duplicate ID dropped");
        assert!(snap.spaces[0].today[1].last_active_at.unwrap() <= now() + 86_400);
        // Saving and reading it back works (no `null` for a colour).
        let json = serde_json::to_string(&snap).unwrap();
        assert!(serde_json::from_str::<SidebarSnapshot>(&json).is_ok());
    }

    #[test]
    fn smart_folders_from_another_device_wait_until_turned_on_here() {
        use magnetite_core::smart::{ReviewShow, SmartFolder, SmartSource};
        let mut s = state();
        s.settings.smart_allowed = Some(vec![]);
        let source = |filter: &str| SmartSource::GitHub {
            host: "github.com".into(),
            show: ReviewShow::PullRequests,
            filter: filter.into(),
        };
        s.sidebar.spaces[0].pinned.push(SidebarNode::Folder(Folder {
            id: "f".into(),
            title: "PRs".into(),
            icon: None,
            children: vec![],
            smart: Some(SmartFolder::new(source(""))),
            other: magnetite_core::Other::new(),
        }));
        let sf = |s: &AppState| s.smart_folders()[0].1.clone();
        assert!(!s.smart_is_allowed("f", &sf(&s)), "arrived by sync: waits");
        s.allow_smart("f");
        assert!(s.smart_is_allowed("f", &sf(&s)));
        // Another device changes what it asks for: waits again.
        if let SidebarNode::Folder(f) = &mut s.sidebar.spaces[0].pinned[1] {
            f.smart = Some(SmartFolder::new(source("org:secret")));
        }
        assert!(!s.smart_is_allowed("f", &sf(&s)));
    }

    /// A lasting profile, with a colour as every one has (`color_profiles`).
    fn work() -> Profile {
        Profile {
            id: "work".into(),
            name: "Work".into(),
            is_default: false,
            ephemeral: false,
            isolated: false,
            color: Some(magnetite_core::PROFILE_COLORS[0]),
            other: magnetite_core::Other::new(),
        }
    }

    fn lists(s: &AppState, profile: &str) -> bool {
        s.sidebar.profiles.iter().any(|p| p.id == profile)
    }

    #[test]
    fn a_profile_deleted_here_does_not_come_back_and_stays_elsewhere() {
        let (mut a, mut b) = (state(), state());
        a.sidebar.profiles.push(work());
        b.sidebar.profiles.push(work());
        // A deletes the profile and writes; B takes A's sidebar and keeps
        // its own profile: a pull never removes one.
        assert!(a.delete_profile("work"));
        b.adopt_pull(Some(a.sidebar_for_sync()), None, vec![]);
        assert!(lists(&b, "work"));
        assert_eq!(b.deleted_profile_data(), Vec::<String>::new());
        // B writes later, with the profile on its list; A takes that
        // sidebar: the profile is not back, and its data may still go.
        a.adopt_pull(Some(b.sidebar_for_sync()), None, vec![]);
        assert!(!lists(&a, "work"));
        assert_eq!(a.deleted_profile_data(), ["work"]);
        assert_eq!(a.synced_sidebar, Some(a.sidebar_for_sync()), "no news");
    }

    #[test]
    fn a_profiles_colour_syncs_and_a_device_without_colours_takes_none_away() {
        let color = |s: &AppState| {
            s.sidebar
                .profiles
                .iter()
                .find(|p| p.id == "work")
                .and_then(|p| p.color)
        };
        let (mut a, mut b) = (state(), state());
        a.sidebar.profiles.push(work());
        b.sidebar.profiles.push(work());
        let red = magnetite_core::Color::rgb(240, 95, 95);
        a.sidebar.profiles.last_mut().unwrap().color = Some(red);
        b.adopt_pull(Some(a.sidebar_for_sync()), None, vec![]);
        assert_eq!(color(&b), Some(red));
        // An earlier version knows no colours and sends none: ours stays.
        let mut old = a.sidebar_for_sync();
        for p in &mut old.profiles {
            p.color = None;
        }
        b.adopt_pull(Some(old), None, vec![]);
        assert_eq!(color(&b), Some(red));
    }

    #[test]
    fn a_deleted_profile_returns_with_a_sidebar_that_uses_it() {
        let mut s = state();
        s.sidebar.profiles.push(work());
        assert!(s.delete_profile("work"));
        // Meanwhile the other device gave its space that profile.
        let mut snap = remote(&["a"]);
        snap.profiles.push(work());
        snap.spaces[0].profile_id = "work".into();
        s.adopt_pull(Some(snap), None, vec![]);
        assert!(lists(&s, "work"));
        assert_eq!(s.deleted_profiles, Vec::<String>::new(), "forgotten");
        assert_eq!(s.deleted_profile_data(), Vec::<String>::new());
    }

    /// A state with the profile "work", a space "office" in it between two
    /// others (tab `w1` pinned, `w2` in Today) and a favorite `wf`.
    fn with_office() -> AppState {
        let mut s = state();
        s.sidebar.profiles.push(work());
        let space = |id: &str, profile: &str| magnetite_core::Space {
            id: id.into(),
            title: id.into(),
            profile_id: profile.into(),
            pinned: vec![],
            today: vec![],
            ..s.sidebar.spaces[0].clone()
        };
        let default_id = s.default_profile_id();
        let mut office = space("office", "work");
        office.pinned = vec![SidebarNode::Tab(TabItem {
            home_url: Some("https://example.org/w1".into()),
            ..tab("w1")
        })];
        office.today = vec![tab("w2")];
        let hobby = space("hobby", &default_id);
        s.sidebar.spaces.extend([office, hobby]);
        s.sidebar.favorites.push(magnetite_core::Favorite {
            profile_id: "work".into(),
            tab: TabItem {
                home_url: Some("https://example.org/wf".into()),
                ..tab("wf")
            },
        });
        s
    }

    fn space_ids(snap: &SidebarSnapshot) -> Vec<&str> {
        snap.spaces.iter().map(|sp| sp.id.as_str()).collect()
    }

    #[test]
    fn a_space_kept_on_this_device_is_not_sent() {
        let mut s = with_office();
        // A tab in a synced space that runs in the work profile.
        s.find_tab_mut("c").unwrap().profile_id = Some("work".into());
        let first = s.sidebar.spaces[0].id.clone();
        assert_eq!(
            space_ids(&s.sidebar_for_sync()),
            [&first, "office", "hobby"]
        );
        assert!(!s.set_space_synced("unknown", false));

        assert!(s.set_space_synced("office", false));
        assert!(!s.set_space_synced("office", false), "it is already");
        let sent = s.sidebar_for_sync();
        assert_eq!(space_ids(&sent), [&first, "hobby"]);
        // Only that space used the work profile: it stays here too, with
        // its favorites and the tab that runs in it.
        assert!(sent.profiles.iter().all(|p| p.id != "work"));
        assert!(sent.favorites.iter().all(|f| f.profile_id != "work"));
        let tabs: Vec<&str> = sent.all_tabs().map(|t| t.id.as_str()).collect();
        assert_eq!(tabs, ["p", "a", "b"], "nothing of the work profile");
        // Saved it still is.
        assert_eq!(space_ids(&s.lasting_sidebar()).len(), 3);

        // A space in the default profile: only the space stays.
        assert!(s.set_space_synced("hobby", false));
        let sent = s.sidebar_for_sync();
        assert_eq!(space_ids(&sent), [&first]);
        assert!(sent.profiles.iter().any(|p| p.is_default));
        assert!(s.set_space_synced("hobby", true));

        // A synced space uses the work profile as well: the other devices
        // need the profile, so it is sent again, with its favorites.
        s.sidebar.spaces[2].profile_id = "work".into();
        let sent = s.sidebar_for_sync();
        assert_eq!(space_ids(&sent), [&first, "hobby"]);
        assert!(sent.profiles.iter().any(|p| p.id == "work"));
        assert!(sent.favorites.iter().any(|f| f.profile_id == "work"));
        assert!(sent.all_tabs().any(|t| t.id == "c"));

        // Deleted, the space stays marked while its tabs are in the archive
        // (`tabs_of_a_deleted_space_kept_here_stay_out_of_sync`).
        s.delete_space("office");
        assert_eq!(s.unsynced_spaces, ["office".to_string()].into());
    }

    #[test]
    fn a_space_kept_on_one_device_leaves_the_others_and_stays_there() {
        let (mut w, mut p) = (with_office(), with_office());
        assert!(w.set_space_synced("office", false));
        // The other device takes what is sent now: the space is gone there.
        // Its own profile and that profile's favorites stay, as for any
        // profile a sidebar does not name.
        p.adopt_pull(Some(w.sidebar_for_sync()), None, vec![]);
        assert!(!space_ids(&p.sidebar).contains(&"office"));
        assert!(lists(&p, "work"));

        // It writes later, still naming the profile and other favorites
        // for it. This device takes that and keeps what is its own, in place.
        let mut theirs = p.sidebar_for_sync();
        assert!(
            theirs.favorites_of("work").next().is_some(),
            "its own favorites"
        );
        theirs.favorites.retain(|f| f.profile_id != "work");
        theirs.favorites.push(magnetite_core::Favorite {
            profile_id: "work".into(),
            tab: tab("elsewhere"),
        });
        let before = w.sidebar.clone();
        w.adopt_pull(Some(theirs), None, vec![]);
        assert_eq!(space_ids(&w.sidebar), space_ids(&before));
        assert_eq!(w.sidebar.spaces[1], before.spaces[1], "the space as it was");
        assert_eq!(w.sidebar.profiles, before.profiles);
        let favorites: Vec<&str> = (w.sidebar.favorites_of("work"))
            .map(|t| t.id.as_str())
            .collect();
        assert_eq!(
            favorites,
            ["wf"],
            "its own favorites, not the other device's"
        );
        assert_eq!(w.synced_sidebar, Some(w.sidebar_for_sync()), "no news");
    }

    #[test]
    fn an_old_copy_of_a_space_kept_here_is_dropped_and_written_over() {
        let mut w = with_office();
        // Another device wrote before it heard: it still holds the space,
        // with other tabs.
        let mut stale = w.sidebar_for_sync();
        stale.spaces[1].today = vec![tab("old")];
        assert!(w.set_space_synced("office", false));
        w.adopt_pull(Some(stale), None, vec![]);
        let office = &w.sidebar.spaces[1];
        assert_eq!(office.id, "office");
        assert_eq!(office.today.len(), 1);
        assert_eq!(office.today[0].id, "w2", "this device's copy");
        assert_eq!(w.sidebar.spaces.len(), 3, "once");
        assert_ne!(
            w.synced_sidebar,
            Some(w.sidebar_for_sync()),
            "it writes, so the others lose the copy"
        );
    }

    #[test]
    fn a_tab_the_chain_moved_out_of_a_space_kept_here_is_where_the_chain_has_it() {
        let mut w = with_office();
        assert!(w.set_space_synced("office", false));
        // Elsewhere the tab `w2` was moved to a synced space before that
        // device heard that the space is kept here.
        let mut theirs = w.sidebar_for_sync();
        theirs.spaces[0].today.push(tab("w2"));
        w.adopt_pull(Some(theirs), None, vec![]);
        assert_eq!(w.sidebar.spaces[1].today, vec![], "moved out");
        assert_eq!(w.sidebar.all_tabs().filter(|t| t.id == "w2").count(), 1);
        assert_eq!(w.sidebar.spaces[1].pinned.len(), 1, "the rest stays");
    }

    /// Favorites `mail` (default profile) and `bank`, which runs in a
    /// profile of its own (`solo`).
    fn with_favorites() -> AppState {
        let mut s = state();
        s.sidebar.profiles.push(Profile {
            id: "solo".into(),
            name: "Solo".into(),
            ..work()
        });
        let default_id = s.default_profile_id();
        for (id, profile) in [("mail", default_id.as_str()), ("bank", "solo")] {
            s.sidebar.favorites.push(magnetite_core::Favorite {
                profile_id: profile.into(),
                tab: TabItem {
                    home_url: Some(format!("https://example.org/{id}")),
                    ..tab(id)
                },
            });
        }
        s
    }

    fn favorite_ids(snap: &SidebarSnapshot) -> Vec<&str> {
        snap.favorites.iter().map(|f| f.tab.id.as_str()).collect()
    }

    #[test]
    fn a_favorite_kept_on_this_device_is_not_sent() {
        let mut s = with_favorites();
        assert_eq!(favorite_ids(&s.sidebar_for_sync()), ["mail", "bank"]);
        assert!(!s.set_favorite_synced("a", false), "a Today tab is none");

        assert!(s.set_favorite_synced("mail", false));
        assert!(!s.set_favorite_synced("mail", false), "it is already");
        assert_eq!(s.favorite_sync(&s.sidebar.favorites[0]), FavoriteSync::Here);
        let sent = s.sidebar_for_sync();
        assert_eq!(favorite_ids(&sent), ["bank"]);
        assert!(sent.profiles.iter().any(|p| p.is_default));

        // Only that favorite runs in its profile: the profile stays too.
        assert!(s.set_favorite_synced("bank", false));
        let sent = s.sidebar_for_sync();
        assert_eq!(favorite_ids(&sent), Vec::<&str>::new());
        assert!(sent.profiles.iter().all(|p| p.id != "solo"));
        // Saved they still are.
        assert_eq!(s.lasting_sidebar().favorites.len(), 2);

        // A favorite of that profile that syncs: the others need it.
        s.sidebar.favorites.push(magnetite_core::Favorite {
            profile_id: "solo".into(),
            tab: tab("shop"),
        });
        let sent = s.sidebar_for_sync();
        assert_eq!(favorite_ids(&sent), ["shop"]);
        assert!(sent.profiles.iter().any(|p| p.id == "solo"));

        assert!(s.set_favorite_synced("mail", true));
        assert_eq!(favorite_ids(&s.sidebar_for_sync()), ["mail", "shop"]);

        // One whose profile stays with a space kept here says so.
        let mut o = with_office();
        assert!(o.set_space_synced("office", false));
        let wf = o.sidebar.favorites.iter().find(|f| f.tab.id == "wf");
        assert_eq!(o.favorite_sync(wf.unwrap()), FavoriteSync::Profile);
    }

    #[test]
    fn a_favorite_kept_on_one_device_leaves_the_others_and_stays_there() {
        let (mut w, mut p) = (with_favorites(), with_favorites());
        assert!(w.set_favorite_synced("mail", false));
        p.adopt_pull(Some(w.sidebar_for_sync()), None, vec![]);
        assert_eq!(favorite_ids(&p.sidebar), ["bank"]);

        // The other device writes a change later; this device takes it
        // and keeps its own favorite, in place.
        let mut theirs = p.sidebar_for_sync();
        theirs.favorites[0].tab.title = "Bank".into();
        w.adopt_pull(Some(theirs), None, vec![]);
        assert_eq!(favorite_ids(&w.sidebar), ["mail", "bank"]);
        assert_eq!(w.sidebar.favorites[1].tab.title, "Bank");
        assert_eq!(w.synced_sidebar, Some(w.sidebar_for_sync()), "no news");

        // Kept with its own profile, it stays on the others, as any
        // profile's favorites that a sidebar does not name.
        let (mut w, mut p) = (with_favorites(), with_favorites());
        assert!(w.set_favorite_synced("bank", false));
        p.adopt_pull(Some(w.sidebar_for_sync()), None, vec![]);
        assert_eq!(favorite_ids(&p.sidebar), ["mail", "bank"]);
    }

    #[test]
    fn a_favorite_kept_here_in_a_profile_the_other_device_does_not_send_comes_back_once() {
        // `solo` stays synced (a space uses it), but the other device's
        // sidebar does not name it: that space runs elsewhere there.
        let mut w = with_favorites();
        w.sidebar.spaces[0].profile_id = "solo".into();
        assert!(w.set_favorite_synced("bank", false));
        let mut theirs = w.sidebar_for_sync();
        theirs.profiles.retain(|p| p.id != "solo");
        theirs.spaces[0].profile_id = w.default_profile_id();
        w.adopt_pull(Some(theirs), None, vec![]);
        assert_eq!(favorite_ids(&w.sidebar), ["mail", "bank"]);
    }

    #[test]
    fn an_old_copy_of_a_favorite_kept_here_is_dropped_and_written_over() {
        let mut w = with_favorites();
        let mut stale = w.sidebar_for_sync();
        stale.favorites[0].tab.title = "Old".into();
        assert!(w.set_favorite_synced("mail", false));
        w.adopt_pull(Some(stale), None, vec![]);
        assert_eq!(favorite_ids(&w.sidebar), ["mail", "bank"]);
        assert_eq!(w.sidebar.favorites[0].tab.title, "mail", "this device's");
        assert_ne!(
            w.synced_sidebar,
            Some(w.sidebar_for_sync()),
            "it writes, so the others lose the copy"
        );

        // Moved into a space elsewhere before that device heard: it is
        // where the chain has it.
        let mut theirs = w.sidebar_for_sync();
        theirs.spaces[0].today.push(tab("mail"));
        w.adopt_pull(Some(theirs), None, vec![]);
        assert_eq!(favorite_ids(&w.sidebar), ["bank"]);
        assert_eq!(w.sidebar.all_tabs().filter(|t| t.id == "mail").count(), 1);
    }

    #[test]
    fn a_removed_favorite_kept_here_stays_out_of_the_synced_archive() {
        let mut s = with_favorites();
        assert!(s.set_favorite_synced("mail", false));
        s.remove_favorite("mail");
        assert!(s.archive.iter().any(|e| e.tab.id == "mail"));
        assert!(s.archive_for_sync().iter().all(|e| e.tab.id != "mail"));
    }
}
