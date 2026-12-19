//! Profiles: which one a tab runs in, private profiles, and the favorites,
//! which are kept as one list per profile.

use std::collections::HashMap;

use magnetite_core::{Color, Id, Profile, SidebarNode, TabItem};
use magnetite_engine::{ContentId, MiniProfile, host_of, registrable_domain};

use super::{AppState, new_id, now};

/// How many deleted profiles a device remembers.
const MAX_DELETED_PROFILES: usize = 256;

/// The profile a new space or favorite runs in (`AppState::new_space`,
/// `AppState::add_favorite`; without one, the default profile):
/// `{"id": …}`, `{"new": name}` or, for a favorite only, `"private"`.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChosenProfile {
    /// A profile there is already.
    Id(Id),
    /// A new lasting profile by this name.
    New(String),
    /// A private profile of its own: in memory, gone when Magnetite quits.
    Private,
}

impl AppState {
    /// The id of the profile `chosen` for something new named `name`; a
    /// profile it asks for is made now (a private one is named
    /// "`name` (private)", in the user's language). Errs, making nothing,
    /// when the profile chosen is gone or is one of the private space's.
    pub(super) fn chosen_profile(
        &mut self,
        chosen: Option<ChosenProfile>,
        name: &str,
    ) -> Result<Id, &'static str> {
        Ok(match chosen {
            None => self.default_profile_id(),
            Some(ChosenProfile::Id(id)) => {
                let known = self.sidebar.profiles.iter().any(|p| p.id == id);
                // The private space's profiles are for nothing else.
                if !known || self.private_profiles.contains(&id) {
                    return Err(magnetite_ui::t!("app.errors.profile_gone"));
                }
                id
            }
            Some(ChosenProfile::New(name)) => self.add_profile(&name, false),
            Some(ChosenProfile::Private) => self.add_profile(
                &magnetite_ui::t!("app.names.private_profile", name = name),
                true,
            ),
        })
    }

    /// Add a favorite for `url` (an address already checked), named `host`
    /// until its page says what it is called, last in the list of the
    /// profile `chosen` (a private one is named after the site). The
    /// favorite and its profile come in one step: no save or sync sees the
    /// one without the other. Returns the favorite's id and its profile's.
    pub fn add_favorite(
        &mut self,
        url: &str,
        host: &str,
        chosen: Option<ChosenProfile>,
    ) -> Result<(Id, Id), &'static str> {
        let site = host.strip_prefix("www.").unwrap_or(host);
        let profile_id = self.chosen_profile(chosen, site)?;
        let id = new_id();
        let favorite = TabItem {
            home_url: Some(url.into()),
            created_at: Some(now()),
            ..TabItem::new(id.clone(), url, host)
        };
        self.sidebar.favorites.push(magnetite_core::Favorite {
            profile_id: profile_id.clone(),
            tab: favorite,
        });
        self.normalise_favorites();
        Ok((id, profile_id))
    }

    /// Give favorite `id` the address `url` (already checked) to go to and
    /// to return to. One without a name of its own is named `host` until
    /// its page says what it is called. False if `id` is no favorite.
    pub fn set_favorite_address(&mut self, id: &str, url: &str, host: &str) -> bool {
        let favorites = self.sidebar.favorites.iter_mut();
        let Some(tab) = (favorites.map(|f| &mut f.tab)).find(|t| t.id == id) else {
            return false;
        };
        tab.home_url = Some(url.into());
        if !tab.custom_title {
            tab.title = host.strip_prefix("www.").unwrap_or(host).into();
        }
        true
    }

    /// Engine context of the page in front: the one the active tab runs in
    /// (a favorite without a profile of its own runs in the default one, as
    /// `present` opens it), else the active space's. Extensions are per
    /// profile.
    pub fn front_context(&self) -> Option<magnetite_engine::ContextProfile> {
        match self.active_tab_id() {
            Some(tab) => self.context(self.profile_for_tab(tab).as_deref()),
            None => self.context(Some(&self.active_space().profile_id)),
        }
    }

    /// Profile a tab's page runs in: the tab's own override if that profile
    /// still exists, else its space's profile (`None`: the default context).
    pub fn profile_for_tab(&self, id: &str) -> Option<String> {
        let (space, tab) = self.find_tab(id)?;
        let exists = |p: &String| self.sidebar.profiles.iter().any(|x| &x.id == p);
        tab.profile_id
            .clone()
            .filter(exists)
            .or_else(|| space.map(|s| s.profile_id.clone()))
            // A favorite runs in the profile it names.
            .or_else(|| self.sidebar.favorite_profile(id).cloned().filter(exists))
    }

    /// The tab of the space in front (Today first, then pinned) that shows a
    /// page of the site of `url` in profile `profile`: where "Chrome Web
    /// Store" and "Manage extensions" go when asked for again (Settings →
    /// Extensions), so each profile has one such tab.
    pub fn site_tab_in_profile(&self, url: &str, profile: &str) -> Option<&str> {
        // What comes before the path: `chrome://extensions`.
        let site = |u: &str| {
            let rest = u.find("://")? + 3;
            let end = u[rest..]
                .find(['/', '?', '#'])
                .map_or(u.len(), |i| rest + i);
            Some(u[..end].to_ascii_lowercase())
        };
        let wanted = site(url)?;
        let space = self.active_space();
        (space.today.iter())
            .chain(space.pinned.iter().flat_map(SidebarNode::tabs))
            .find(|t| {
                site(&t.url).as_ref() == Some(&wanted)
                    && self.profile_for_tab(&t.id).as_deref() == Some(profile)
            })
            .map(|t| t.id.as_str())
    }

    /// Put the favorites' profiles in order. A favorite whose tab still
    /// names a profile of its own (saved by an earlier version, or just
    /// given one) runs in that profile from now on; one of a profile that
    /// is gone runs in the default one. Profiles without a colour get one
    /// (`SidebarSnapshot::color_profiles`).
    pub fn normalise_favorites(&mut self) {
        // The profiles' own order first: one saved by an earlier version, or
        // come from a device with one, has no colour yet.
        self.sidebar.color_profiles();
        let default = self.default_profile_id();
        let profiles: Vec<Id> = self.sidebar.profiles.iter().map(|p| p.id.clone()).collect();
        for favorite in &mut self.sidebar.favorites {
            // An unknown profile of its own stays with the tab, which then
            // counts as private (`is_private_tab`).
            if let Some(own) = favorite.tab.profile_id.take_if(|p| profiles.contains(p)) {
                favorite.profile_id = own;
            }
            if !profiles.contains(&favorite.profile_id) {
                favorite.profile_id.clone_from(&default);
            }
        }
        self.settle_panels();
    }

    /// Tab `id` runs in a private (in-memory) profile. A tab whose own
    /// profile no longer exists counts as private: better kept off disk and
    /// out of sync than leaked.
    pub fn is_private_tab(&self, id: &str) -> bool {
        let dangling = self.find_tab(id).is_some_and(|(_, t)| {
            t.profile_id
                .as_ref()
                .is_some_and(|p| !self.sidebar.profiles.iter().any(|x| &x.id == p))
        });
        dangling
            || self.profile_for_tab(id).is_some_and(|p| {
                self.sidebar
                    .profiles
                    .iter()
                    .any(|x| x.id == p && x.ephemeral)
            })
    }

    /// Whether engine context `context` (`""`: the default one) belongs to
    /// a private profile; an unknown context counts as private.
    pub fn is_private_context(&self, context: Option<&str>) -> bool {
        match context {
            Some("") => false,
            Some(c) => self.profile_for_context(c).is_none_or(|id| {
                self.sidebar
                    .profiles
                    .iter()
                    .any(|p| p.id == id && p.ephemeral)
            }),
            None => true,
        }
    }

    /// Profile id for an engine context id (`""`: the default context), if
    /// that profile still exists.
    pub fn profile_for_context(&self, context: &str) -> Option<String> {
        self.sidebar
            .profiles
            .iter()
            .find(|p| {
                if context.is_empty() {
                    p.is_default
                } else {
                    p.id == context
                }
            })
            .map(|p| p.id.clone())
    }

    /// Add a profile by `name` ("New profile" when blank); `ephemeral`: in
    /// memory only. Returns its id.
    pub fn add_profile(&mut self, name: &str, ephemeral: bool) -> Id {
        let id = new_id();
        let name = match name.trim() {
            "" => magnetite_ui::t!("app.names.new_profile"),
            name => name,
        };
        self.sidebar.profiles.push(magnetite_core::Profile {
            id: id.clone(),
            name: name.into(),
            is_default: false,
            ephemeral,
            isolated: false,
            color: None,
            other: magnetite_core::Other::new(),
        });
        self.sidebar.color_profiles();
        id
    }

    /// Put profile `id` at place `index` of the lasting profiles, counted
    /// without it (past the end: last of them). Private profiles are not
    /// sorted: they are on no list. The favorites have an order of their
    /// own and stay as they stand.
    pub fn move_profile(&mut self, id: &str, index: usize) {
        let profiles = &mut self.sidebar.profiles;
        let Some(from) = profiles.iter().position(|p| p.id == id && !p.ephemeral) else {
            return;
        };
        let profile = profiles.remove(from);
        let lasting = |p: &magnetite_core::Profile| !p.ephemeral;
        let at = (profiles.iter().enumerate())
            .filter(|(_, p)| lasting(p))
            .map(|(at, _)| at)
            .nth(index)
            .unwrap_or_else(|| profiles.iter().rposition(lasting).map_or(0, |at| at + 1));
        profiles.insert(at, profile);
        self.normalise_favorites();
    }

    /// The profile each mini window names before "Open in", by its page:
    /// the one the page runs in, when that is not the profile of the space
    /// "Open in" names (the window's own space while `offered` has it, else
    /// the first offered, as `set_mini_spaces` labels it). As a tab row
    /// names its profile: only a profile the sidebar lists, never an
    /// isolated one or one of the private space's.
    pub fn mini_profiles(&self, offered: &[(Id, String)]) -> HashMap<ContentId, MiniProfile> {
        let named_profile = |own: Option<&str>| {
            let own = own.filter(|sp| offered.iter().any(|(id, _)| id == sp));
            let named = own.or_else(|| offered.first().map(|(id, _)| id.as_str()))?;
            self.space(named).map(|sp| sp.profile_id.as_str())
        };
        (self.minis.iter())
            .filter(|m| named_profile(m.space.as_deref()) != Some(m.profile.as_str()))
            .filter_map(|m| {
                let profile = (self.sidebar.profiles.iter()).find(|p| {
                    p.id == m.profile && !p.isolated && !self.private_profiles.contains(&p.id)
                })?;
                let shown = MiniProfile {
                    name: profile_name(profile),
                    color: profile.color.map(Color::packed),
                };
                Some((m.content, shown))
            })
            .collect()
    }

    /// Id of the default profile.
    pub fn default_profile_id(&self) -> Id {
        let profiles = &self.sidebar.profiles;
        profiles
            .iter()
            .find(|p| p.is_default)
            .or_else(|| profiles.first())
            .map_or_else(|| "default".to_string(), |p| p.id.clone())
    }

    /// Engine context for a profile id; the default profile (and unknown
    /// ids) map to the global context.
    pub fn context(&self, profile_id: Option<&str>) -> Option<magnetite_engine::ContextProfile> {
        let p = self
            .sidebar
            .profiles
            .iter()
            .find(|p| Some(p.id.as_str()) == profile_id)?;
        (!p.is_default).then(|| magnetite_engine::ContextProfile {
            id: p.id.clone(),
            ephemeral: p.ephemeral,
            // Where the user asked for more privacy: the private space
            // and isolated tabs (`tracking-protection.md`).
            protected: p.ephemeral || p.isolated,
        })
    }

    /// The profile a link from another app to `url` runs in when no rule
    /// fits it (Settings → Links): that of the first favorite on its site
    /// (the registrable domain of the favorite's address, as its lock has
    /// it) whose profile is its own, a lasting one that no space uses; one
    /// that shows in the active space first (`favorite_shows`), as the
    /// sidebar lists them there. A favorite of the main profile or of a
    /// space's keeps no logins apart.
    pub fn favorite_profile_for(&self, url: &str) -> Option<&str> {
        let site = |u: &str| host_of(u).map(|h| registrable_domain(&h));
        let wanted = site(url)?;
        let own = |id: &str| {
            (self.sidebar.profiles.iter())
                .any(|p| p.id == id && !p.is_default && !p.ephemeral && !p.isolated)
                && !self.sidebar.spaces.iter().any(|sp| sp.profile_id == id)
        };
        let fitting: Vec<&magnetite_core::Favorite> = (self.sidebar.favorites.iter())
            .filter(|f| own(&f.profile_id))
            .filter(|f| {
                site(f.tab.home_url.as_deref().unwrap_or(&f.tab.url)).as_deref()
                    == Some(wanted.as_str())
            })
            .collect();
        let shown = |f: &&&magnetite_core::Favorite| {
            self.sidebar.favorite_shows(&f.tab, &self.active_space)
        };
        (fitting.iter().find(shown).or_else(|| fitting.first())).map(|f| f.profile_id.as_str())
    }

    /// Whether something runs in a profile: a space, a favorite, a tab
    /// opened from a page of that profile (it keeps the profile), a peek
    /// or a mini window.
    pub fn profile_in_use(&self, profile_id: &str) -> bool {
        self.sidebar.uses_profile(profile_id)
            || (self.peeks.values())
                .chain(self.minis.iter())
                .any(|p| p.profile == profile_id)
    }

    /// Delete profile `id` on this device, unless it is the default one or
    /// still in use. Its visits go with it (for the caller to save; those
    /// recorded before visits named a profile are the default profile's and
    /// stay), its data folder at the next start, before any page could open
    /// it (`deleted_profile_data`). False if the profile stays.
    pub fn delete_profile(&mut self, id: &str) -> bool {
        let profiles = &self.sidebar.profiles;
        if !profiles.iter().any(|p| p.id == id && !p.is_default) || self.profile_in_use(id) {
            return false;
        }
        // Not the default profile: the history names it by its id.
        self.history.clear(Some(id));
        self.forget_profile(id);
        true
    }

    /// Take profile `id` off the list and remember that it was deleted
    /// here (`deleted_profiles`): the newest `MAX_DELETED_PROFILES` count.
    pub(super) fn forget_profile(&mut self, id: &str) {
        self.sidebar.profiles.retain(|p| p.id != id);
        self.deleted_profiles.retain(|d| d != id);
        self.deleted_profiles.push(id.to_string());
        let extra = (self.deleted_profiles.len()).saturating_sub(MAX_DELETED_PROFILES);
        self.deleted_profiles.drain(..extra);
    }

    /// The profiles deleted on this device, for the caller to remove their
    /// data folders (at the start, before any page opens; a folder that is
    /// gone already is fine). Never one that is on the list of profiles.
    /// Only these are ever removed: a state file that could not be read
    /// names no deletions, and so costs no profile its data.
    pub fn deleted_profile_data(&self) -> Vec<Id> {
        let listed = |id: &Id| self.sidebar.profiles.iter().any(|p| &p.id == id);
        (self.deleted_profiles.iter())
            .filter(|id| !listed(id))
            .cloned()
            .collect()
    }

    /// A space runs in a lasting profile: private browsing is the private
    /// space's. One found in a private profile (earlier versions had a
    /// "Private" switch for spaces; saved so, or come so from a device of
    /// one) moves to a lasting profile of its own, named after it, and so
    /// does what shared that profile's logins with it: its favorites and
    /// tabs that run in it. Their logins were in memory anyway; from now on
    /// they are kept, apart from every other space's. The new profile's id
    /// is made from the space's, so every device, and every time a device
    /// of an earlier version switches it again, moves it to the same
    /// profile. A private profile left unused then goes
    /// (`prune_private_profiles`). True if a space moved.
    pub fn move_spaces_out_of_private_profiles(&mut self) -> bool {
        let private =
            |s: &Self, id: &str| (s.sidebar.profiles.iter()).any(|p| p.id == id && p.ephemeral);
        let moving: Vec<(Id, Id, String)> = (self.sidebar.spaces.iter())
            .filter(|sp| !self.is_private_space(&sp.id) && private(self, &sp.profile_id))
            .map(|sp| (sp.id.clone(), sp.profile_id.clone(), sp.title.clone()))
            .collect();
        if moving.is_empty() {
            return false;
        }
        for (space, old, title) in moving {
            let id = format!("{space}-kept");
            if !self.sidebar.profiles.iter().any(|p| p.id == id) {
                let name = match title.trim() {
                    "" => magnetite_ui::t!("app.names.new_profile").to_string(),
                    title => title.to_string(),
                };
                self.sidebar.profiles.push(magnetite_core::Profile {
                    id: id.clone(),
                    name,
                    is_default: false,
                    ephemeral: false,
                    isolated: false,
                    color: None,
                    other: magnetite_core::Other::new(),
                });
            }
            for set in &mut self.sidebar.favorites {
                if set.profile_id == old {
                    set.profile_id.clone_from(&id);
                }
            }
            for sp in &mut self.sidebar.spaces {
                let own = sp.id == space;
                if own {
                    sp.profile_id.clone_from(&id);
                }
                let mut remap = |tab: &mut TabItem| {
                    if tab.profile_id.as_ref() == Some(&old) {
                        tab.profile_id = Some(id.clone());
                    }
                    // A profile of its own only where it is not the space's.
                    if own && tab.profile_id.as_ref() == Some(&id) {
                        tab.profile_id = None;
                    }
                };
                each_tab_mut(&mut sp.pinned, &mut remap);
                sp.today.iter_mut().for_each(&mut remap);
            }
        }
        self.normalise_favorites();
        self.prune_private_profiles();
        true
    }

    /// Private profiles exist for a favorite, or a tab that came from one;
    /// drop them once
    /// nothing uses them. A deletion like any other: remembered, so the
    /// profile is not taken back from another device's list. Not those of
    /// the private space: no other device hears of them, and they go their
    /// own way (`release_private_profiles`), which also hands the engine
    /// the contexts of those dropped here. Nor isolated ones, which go with
    /// their tabs (`prune_isolated_profiles`).
    /// One just made and not given yet (`fresh_private`) is spared.
    pub fn prune_private_profiles(&mut self) {
        let unused: Vec<String> = self
            .sidebar
            .profiles
            .iter()
            .filter(|p| p.ephemeral && !p.isolated && !self.private_profiles.contains(&p.id))
            .filter(|p| !self.fresh_private.contains(&p.id))
            .filter(|p| !self.profile_in_use(&p.id))
            .map(|p| p.id.clone())
            .collect();
        for id in unused {
            self.forget_profile(&id);
            self.pruned_private.push(id);
        }
    }
}

/// The name profile `profile` goes by wherever it shows: the default
/// profile's is the same everywhere, in the user's language.
pub(crate) fn profile_name(profile: &Profile) -> String {
    if profile.is_default {
        magnetite_ui::t!("spaces.profile_name.main").to_string()
    } else {
        profile.name.clone()
    }
}

/// Call `f` with each tab of the pinned tree `nodes`, folders' too.
fn each_tab_mut(nodes: &mut [SidebarNode], f: &mut dyn FnMut(&mut TabItem)) {
    for node in nodes {
        match node {
            SidebarNode::Tab(tab) => f(tab),
            SidebarNode::Folder(folder) => each_tab_mut(&mut folder.children, f),
        }
    }
}

#[cfg(test)]
mod tests {
    use magnetite_core::{Favorite, Profile, Space, TabItem};

    use super::{ChosenProfile, MAX_DELETED_PROFILES};
    use crate::state::TabRuntime;
    use crate::state::testing::{state, tab};

    #[test]
    fn an_extension_page_has_one_tab_per_profile() {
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
        let store = "https://chromewebstore.google.com/category/extensions";
        let space_profile = s.sidebar.spaces[0].profile_id.clone();
        assert_eq!(s.site_tab_in_profile(store, &space_profile), None);
        // Opened for the space's profile, and gone on to an extension's page.
        let own = s.open_tab_from(None, store, "Store").expect("a tab");
        s.find_tab_mut(&own).expect("the tab").url =
            "https://chromewebstore.google.com/detail/abc".into();
        assert_eq!(
            s.site_tab_in_profile(store, &space_profile),
            Some(own.as_str())
        );
        // Another profile's store is another tab.
        assert_eq!(s.site_tab_in_profile(store, "work"), None);
        let other = s
            .open_tab_from(Some("work"), store, "Store")
            .expect("a tab");
        assert_eq!(s.site_tab_in_profile(store, "work"), Some(other.as_str()));
        assert_eq!(s.site_tab_in_profile("chrome://extensions", "work"), None);
        // Pinned, it is still the profile's store.
        let space = s.active_space().id.clone();
        assert!(s.space_mut(&space).expect("the space").pin(&other));
        assert_eq!(s.site_tab_in_profile(store, "work"), Some(other.as_str()));
    }

    #[test]
    fn favorite_profile_overrides_space_and_ignores_deleted_profiles() {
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
        crate::state::testing::favorite(
            &mut s,
            TabItem {
                profile_id: Some("work".into()),
                ..tab("fav")
            },
        );
        crate::state::testing::favorite(
            &mut s,
            TabItem {
                profile_id: Some("gone".into()),
                ..tab("stale")
            },
        );
        let space_profile = s.sidebar.spaces[0].profile_id.clone();
        assert_eq!(s.profile_for_tab("fav").as_deref(), Some("work"));
        // A favorite naming a profile that is gone runs in the profile of its list.
        assert_eq!(s.profile_for_tab("stale"), Some(s.default_profile_id()));
        assert_eq!(s.profile_for_tab("a"), Some(space_profile));
    }

    #[test]
    fn a_space_an_earlier_version_made_private_gets_a_lasting_profile() {
        let mut s = state();
        // Switched to Private by an earlier version.
        s.sidebar.profiles.push(Profile {
            id: "secret".into(),
            name: "Journal (private)".into(),
            is_default: false,
            ephemeral: true,
            isolated: false,
            color: None,
            other: magnetite_core::Other::new(),
        });
        let journal = s.new_space("Journal", None, None).unwrap();
        s.space_mut(&journal).unwrap().profile_id = "secret".into();
        // A favorite added from it, which shares its logins.
        s.sidebar.favorites.push(magnetite_core::Favorite {
            profile_id: "secret".into(),
            tab: tab("fav"),
        });
        // The private space keeps its private profile.
        let private = s.open_private_space(false);
        let incognito = s.space(&private).unwrap().profile_id.clone();

        assert!(s.move_spaces_out_of_private_profiles());
        let moved = s.space(&journal).unwrap().profile_id.clone();
        assert_eq!(moved, format!("{journal}-kept"), "the same on every device");
        assert_eq!(
            s.profile_for_tab("fav"),
            Some(moved.clone()),
            "with its favorite"
        );
        let profile = s.sidebar.profiles.iter().find(|p| p.id == moved).unwrap();
        assert!(!profile.ephemeral && profile.color.is_some());
        assert_eq!(profile.name, "Journal");
        assert!(
            s.sidebar.profiles.iter().all(|p| p.id != "secret"),
            "the old one goes"
        );
        assert_eq!(s.space(&private).unwrap().profile_id, incognito);
        let before = s.sidebar.clone();
        assert!(!s.move_spaces_out_of_private_profiles());
        assert_eq!(s.sidebar, before, "once");
    }

    #[test]
    fn a_new_favorite_comes_in_its_private_profile_and_a_gone_profile_makes_nothing() {
        let mut s = state();
        let url = "https://www.example.org/";
        let (id, profile) = s
            .add_favorite(url, "www.example.org", Some(ChosenProfile::Private))
            .unwrap();
        let made = s.sidebar.profiles.iter().find(|p| p.id == profile).unwrap();
        assert_eq!(
            (made.name.as_str(), made.ephemeral),
            ("example.org (private)", true)
        );
        assert_eq!(s.profile_for_tab(&id), Some(profile));
        assert!(s.is_private_tab(&id), "never in the main profile");

        let profiles = s.sidebar.profiles.len();
        let favorites = s.sidebar.favorites.clone();
        let gone = Some(ChosenProfile::Id("gone".into()));
        assert!(s.add_favorite(url, "www.example.org", gone).is_err());
        assert_eq!(s.sidebar.profiles.len(), profiles);
        assert_eq!(s.sidebar.favorites, favorites);
    }

    #[test]
    fn a_favorite_takes_a_new_address_and_keeps_a_name_of_its_own() {
        let mut s = state();
        let (id, _) = s
            .add_favorite("https://example.org/", "example.org", None)
            .unwrap();
        assert!(s.set_favorite_address(&id, "https://www.example.com/a", "www.example.com"));
        let tab = s.find_tab(&id).unwrap().1;
        assert_eq!(tab.home_url.as_deref(), Some("https://www.example.com/a"));
        assert_eq!(tab.title, "example.com", "named after its new site");
        let tab = s.find_tab_mut(&id).unwrap();
        tab.custom_title = true;
        tab.title = "Mail".into();
        assert!(s.set_favorite_address(&id, "https://example.net/", "example.net"));
        assert_eq!(s.find_tab(&id).unwrap().1.title, "Mail");
        // A tab that is no favorite has no address to set here.
        assert!(!s.set_favorite_address("a", "https://example.net/", "example.net"));
        assert_eq!(s.find_tab("a").unwrap().1.home_url, None);
    }

    #[test]
    fn private_today_tabs_are_not_saved_synced_or_archived() {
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
        s.sidebar.spaces[0].today[0].profile_id = Some("private".into());
        let lasting = s.lasting_sidebar();
        let ids: Vec<&str> = lasting.spaces[0]
            .today
            .iter()
            .map(|t| t.id.as_str())
            .collect();
        assert_eq!(ids, ["b", "c"], "the private tab stays in memory");
        assert_eq!(
            s.sidebar.spaces[0].today.len(),
            3,
            "but is still in the sidebar"
        );
        s.archive_tab("a");
        s.archive_tab("b");
        let archived: Vec<&str> = s.archive.iter().map(|a| a.tab.id.as_str()).collect();
        assert_eq!(
            archived,
            ["b"],
            "a closed private tab is gone, not archived"
        );
        // Nor is one of a deleted space; the others go to the archive.
        s.sidebar.spaces.push(Space {
            id: "two".into(),
            pinned: vec![],
            today: vec![
                TabItem {
                    profile_id: Some("private".into()),
                    ..tab("d")
                },
                tab("e"),
            ],
            ..s.sidebar.spaces[0].clone()
        });
        s.runtime.insert(
            "e".into(),
            TabRuntime {
                content: Some(5),
                ..Default::default()
            },
        );
        s.content_to_tab.insert(5, "e".into());
        assert_eq!(s.delete_space("two"), vec![5], "its open page closes");
        assert!(s.space("two").is_none() && s.content_to_tab.is_empty());
        let archived: Vec<&str> = s.archive.iter().map(|a| a.tab.id.as_str()).collect();
        assert_eq!(archived, ["b", "e"]);
    }

    #[test]
    fn isolation_levels_map_to_contexts_and_private_profiles_are_cleaned_up() {
        let mut s = state();
        let default_id = s.sidebar.profiles[0].id.clone();
        let private = |id: &str| Profile {
            id: id.into(),
            name: id.into(),
            is_default: false,
            ephemeral: true,
            isolated: false,
            color: None,
            other: magnetite_core::Other::new(),
        };
        s.sidebar.profiles.push(private("used"));
        s.sidebar.profiles.push(private("orphan"));
        crate::state::testing::favorite(
            &mut s,
            TabItem {
                profile_id: Some("used".into()),
                ..tab("fav")
            },
        );
        // Shared = the global context, private = an in-memory one.
        assert_eq!(s.context(Some(&default_id)), None);
        assert_eq!(
            s.context(Some("used")),
            Some(magnetite_engine::ContextProfile {
                id: "used".into(),
                ephemeral: true,
                protected: true
            })
        );
        assert!(
            s.profile_in_use(&default_id)
                && s.profile_in_use("used")
                && !s.profile_in_use("orphan")
        );
        s.prune_private_profiles();
        let ids: Vec<&str> = s.sidebar.profiles.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, vec![default_id.as_str(), "used"]);
    }

    #[test]
    fn a_profile_is_in_use_while_a_tab_or_peek_runs_in_it() {
        let mut s = state();
        s.sidebar.profiles.push(Profile {
            id: "secret".into(),
            name: "Secret".into(),
            is_default: false,
            ephemeral: true,
            isolated: false,
            color: None,
            other: magnetite_core::Other::new(),
        });
        // A tab opened from a private favorite keeps its profile.
        s.find_tab_mut("a").unwrap().profile_id = Some("secret".into());
        assert!(s.profile_in_use("secret"));
        s.prune_private_profiles();
        assert!(!s.delete_profile("secret"));
        assert!(s.sidebar.profiles.iter().any(|p| p.id == "secret"));
        // Free again: it can go, and its data is due for removal once.
        s.find_tab_mut("a").unwrap().profile_id = None;
        assert!(s.delete_profile("secret"));
        assert_eq!(s.deleted_profile_data(), ["secret"]);
    }

    #[test]
    fn deleted_profiles_are_remembered_once_and_the_oldest_make_room() {
        let mut s = state();
        let profile = |id: &str, ephemeral| Profile {
            id: id.into(),
            name: id.into(),
            is_default: false,
            ephemeral,
            isolated: false,
            color: None,
            other: magnetite_core::Other::new(),
        };
        // A private profile dropped after its last use counts as deleted.
        s.sidebar.profiles.push(profile("secret", true));
        s.prune_private_profiles();
        assert_eq!(s.deleted_profiles, ["secret"]);
        for n in 0..=MAX_DELETED_PROFILES {
            let id = format!("p{n}");
            s.sidebar.profiles.push(profile(&id, false));
            assert!(s.delete_profile(&id));
        }
        assert_eq!(s.deleted_profiles.len(), MAX_DELETED_PROFILES);
        assert_eq!(s.deleted_profiles[0], "p1", "the two oldest made room");
        // The default profile cannot be deleted, so its data never goes.
        let default_id = s.default_profile_id();
        assert!(!s.delete_profile(&default_id));
        assert!(!s.deleted_profile_data().contains(&default_id));
    }

    #[test]
    fn a_lasting_profile_gets_a_colour_of_its_own_and_keeps_it() {
        use magnetite_core::PROFILE_COLORS;
        let mut s = state();
        let color = |s: &crate::state::AppState, id: &str| {
            s.sidebar
                .profiles
                .iter()
                .find(|p| p.id == id)
                .and_then(|p| p.color)
        };
        let (work, play) = (s.add_profile("Work", false), s.add_profile("Play", false));
        let private = s.add_profile("Private", true);
        assert_eq!(color(&s, &work), Some(PROFILE_COLORS[0]));
        assert_eq!(color(&s, &play), Some(PROFILE_COLORS[1]));
        // The default profile is the plain one, and a private one is on no list.
        assert_eq!(color(&s, &s.default_profile_id()), None);
        assert_eq!(color(&s, &private), None);
        // One saved by an earlier version has none: it gets the first that
        // is free, and the others keep theirs.
        s.sidebar.profiles.push(Profile {
            id: "old".into(),
            name: "Old".into(),
            is_default: false,
            ephemeral: false,
            isolated: false,
            color: None,
            other: magnetite_core::Other::new(),
        });
        s.sidebar.profiles.retain(|p| p.id != work);
        s.normalise_favorites();
        assert_eq!(color(&s, "old"), Some(PROFILE_COLORS[0]));
        assert_eq!(color(&s, &play), Some(PROFILE_COLORS[1]));
    }

    #[test]
    fn favorites_are_one_list_per_profile() {
        let mut s = state();
        let default = s.default_profile_id();
        s.sidebar.profiles.push(Profile {
            id: "work".into(),
            name: "Work".into(),
            is_default: false,
            ephemeral: false,
            isolated: false,
            color: None,
            other: magnetite_core::Other::new(),
        });
        // Saved by an earlier version: a favorite naming its own profile,
        // and one of a profile that is gone.
        crate::state::testing::favorites(
            &mut s,
            vec![
                tab("mail"),
                TabItem {
                    profile_id: Some("work".into()),
                    ..tab("chat")
                },
            ],
        );
        s.sidebar.favorites.push(magnetite_core::Favorite {
            profile_id: "gone".into(),
            tab: tab("news"),
        });
        s.normalise_favorites();
        let runs_in: Vec<(&str, &str)> = (s.sidebar.favorites.iter())
            .map(|f| (f.tab.id.as_str(), f.profile_id.as_str()))
            .collect();
        // Each where it stood, in the profile it runs in.
        assert_eq!(
            runs_in,
            [
                ("mail", default.as_str()),
                ("chat", "work"),
                ("news", default.as_str())
            ]
        );
        // A favorite runs in the profile of its list and names none itself.
        assert_eq!(s.profile_for_tab("chat").as_deref(), Some("work"));
        assert_eq!(s.find_tab("chat").unwrap().1.profile_id, None);
        assert!(s.profile_in_use("work"));
    }

    #[test]
    fn profiles_are_sorted_among_the_lasting_ones_and_the_favorites_keep_their_order() {
        let mut s = state();
        let default = s.default_profile_id();
        let profile = |id: &str, ephemeral| Profile {
            id: id.into(),
            name: id.into(),
            is_default: false,
            ephemeral,
            isolated: false,
            color: None,
            other: magnetite_core::Other::new(),
        };
        s.sidebar.profiles.push(profile("secret", true));
        s.sidebar.profiles.push(profile("work", false));
        s.sidebar.profiles.push(profile("club", false));
        crate::state::testing::favorite(&mut s, tab("mail"));
        crate::state::testing::favorite(
            &mut s,
            TabItem {
                profile_id: Some("club".into()),
                ..tab("chat")
            },
        );
        s.normalise_favorites();
        let lasting = |s: &crate::state::AppState| -> Vec<String> {
            let profiles = s.sidebar.profiles.iter().filter(|p| !p.ephemeral);
            profiles.map(|p| p.id.clone()).collect()
        };
        // Places count the lasting profiles only, without the one that moves.
        s.move_profile("club", 0);
        assert_eq!(lasting(&s), ["club", default.as_str(), "work"]);
        let favorites: Vec<&str> = (s.sidebar.favorites.iter())
            .map(|f| f.profile_id.as_str())
            .collect();
        assert_eq!(
            favorites,
            [default.as_str(), "club"],
            "an order of their own"
        );
        s.move_profile(&default, 9);
        assert_eq!(lasting(&s), ["club", "work", default.as_str()]);
        assert_eq!(s.default_profile_id(), default, "still the default one");
        s.move_profile("club", 1);
        assert_eq!(lasting(&s), ["work", "club", default.as_str()]);
        // A private profile is on no list, and an unknown one is nothing.
        let before = s.sidebar.profiles.clone();
        s.move_profile("secret", 0);
        s.move_profile("gone", 0);
        assert_eq!(s.sidebar.profiles, before);
    }

    #[test]
    fn a_favorite_without_a_profile_is_in_front_in_the_default_one() {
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
        s.sidebar.spaces[0].profile_id = "work".into();
        crate::state::testing::favorite(&mut s, tab("fav"));
        let space = s.active_space.clone();
        // A tab of the space runs in the space's profile.
        assert_eq!(s.front_context().map(|c| c.id).as_deref(), Some("work"));
        // The favorite runs in the default profile, whatever the space uses.
        s.active_tab.insert(space, "fav".into());
        assert_eq!(s.front_context().map(|c| c.id), None);
    }

    #[test]
    fn a_link_to_a_favorites_site_runs_in_the_favorites_own_profile() {
        let mut s = state();
        let profile = |id: &str, ephemeral: bool| Profile {
            id: id.into(),
            name: id.into(),
            is_default: false,
            ephemeral,
            isolated: false,
            color: None,
            other: magnetite_core::Other::new(),
        };
        s.sidebar.profiles.push(profile("reddit", false));
        s.sidebar.profiles.push(profile("work", false));
        s.sidebar.profiles.push(profile("secret", true));
        s.sidebar.spaces[0].profile_id = "work".into();
        let main = s
            .sidebar
            .profiles
            .iter()
            .find(|p| p.is_default)
            .unwrap()
            .id
            .clone();
        let favorite = |profile: &str, home: &str| Favorite {
            profile_id: profile.into(),
            tab: TabItem {
                home_url: Some(home.into()),
                ..tab(profile)
            },
        };
        s.sidebar.favorites = vec![
            favorite(&main, "https://github.com/"),
            favorite("work", "https://mail.example.com/"),
            favorite("secret", "https://bank.example/"),
            favorite("reddit", "https://www.reddit.com/"),
        ];
        // Any page of the site, on another subdomain too.
        assert_eq!(
            s.favorite_profile_for("https://old.reddit.com/r/rust"),
            Some("reddit")
        );
        assert_eq!(s.favorite_profile_for("https://example.org/"), None);
        // The main profile, a space's or a private one keeps nothing apart.
        assert_eq!(s.favorite_profile_for("https://github.com/acme"), None);
        assert_eq!(s.favorite_profile_for("https://mail.example.com/"), None);
        assert_eq!(s.favorite_profile_for("https://bank.example/"), None);
        assert_eq!(s.favorite_profile_for("mailto:someone@reddit.com"), None);

        // Two of one site: the one that shows in the space in front counts.
        s.sidebar.profiles.push(profile("reddit-work", false));
        let front = s.active_space.clone();
        s.sidebar.spaces.push(Space {
            id: "elsewhere".into(),
            ..s.sidebar.spaces[0].clone()
        });
        s.sidebar.favorites[3].tab.only_in = vec!["elsewhere".into()];
        let mut work = favorite("reddit-work", "https://www.reddit.com/");
        work.tab.only_in = vec![front];
        s.sidebar.favorites.push(work);
        assert_eq!(
            s.favorite_profile_for("https://www.reddit.com/"),
            Some("reddit-work")
        );
        // Shown nowhere in front: the first of all still counts.
        s.sidebar.favorites[4].tab.only_in = vec!["elsewhere".into()];
        assert_eq!(
            s.favorite_profile_for("https://www.reddit.com/"),
            Some("reddit")
        );
    }

    #[test]
    fn a_mini_window_names_its_profile_unless_open_in_names_a_space_of_it() {
        use magnetite_engine::MiniProfile;

        use crate::state::Peek;

        let mut s = state();
        let profile = |id: &str, isolated: bool| Profile {
            id: id.into(),
            name: id.to_uppercase(),
            is_default: false,
            ephemeral: isolated,
            isolated,
            color: (!isolated).then(|| magnetite_core::Color::rgb(0x12, 0x34, 0x56)),
            other: magnetite_core::Other::new(),
        };
        s.sidebar
            .profiles
            .extend([profile("work", false), profile("iso", true)]);
        let main = s.active_space.clone();
        s.sidebar.spaces.push(Space {
            id: "office".into(),
            title: "Office".into(),
            profile_id: "work".into(),
            ..s.sidebar.spaces[0].clone()
        });
        let default = s.default_profile_id();
        let mini = |content: u64, profile: &str, space: Option<&str>| Peek {
            content,
            url: String::new(),
            title: String::new(),
            runtime: TabRuntime::default(),
            profile: profile.into(),
            space: space.map(str::to_owned),
        };
        s.minis = vec![
            // A favorite's profile, "Open in" the space in front.
            mini(1, "work", None),
            // A rule's space, in that space's profile.
            mini(2, "work", Some("office")),
            mini(3, &default, None),
            mini(4, &default, Some("office")),
            mini(5, "iso", None),
        ];
        let offered = |first: &str| {
            let mut spaces = vec![
                (main.clone(), "Main".to_string()),
                ("office".into(), "Office".into()),
            ];
            if first == "office" {
                spaces.reverse();
            }
            spaces
        };
        let work = MiniProfile {
            name: "WORK".into(),
            color: Some(0x12_3456),
        };
        let named = s.mini_profiles(&offered(&main));
        assert_eq!(named.len(), 2, "{named:?}");
        assert_eq!(named.get(&1), Some(&work));
        assert_eq!(
            named.get(&4).map(|p| (p.name.as_str(), p.color)),
            Some(("Main", None))
        );
        // With the other space in front, "Open in" names it for the window
        // of its profile, and no longer for the one of the default profile.
        let named = s.mini_profiles(&offered("office"));
        assert_eq!(named.len(), 2, "{named:?}");
        assert!(named.contains_key(&3) && named.contains_key(&4));
        // A window's own space that is no longer offered gives way to the first.
        s.minis = vec![mini(2, "work", Some("gone"))];
        assert_eq!(s.mini_profiles(&offered(&main)).get(&2), Some(&work));
    }
}
