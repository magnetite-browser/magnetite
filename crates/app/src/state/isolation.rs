//! Isolated tabs: a tab of an ordinary space with a profile of its own, so
//! that it shares cookies and site storage with no other tab, only with the
//! pages it opens itself (`spaces.md`, "Isolated tabs"). The profile is in
//! memory, forgotten with the tab, until the user keeps its data ("Preserve
//! data"): then it is a lasting profile on disk, and the tab is saved,
//! synced and archived like any other.

use magnetite_core::{Id, Profile};
use magnetite_engine::{ContentId, ContextProfile};

use super::{AppState, new_id};

/// A tab's change from one isolated profile to another (`preserve_isolated`):
/// the cookies go from `from` to `to`, then the tabs follow (`move_isolated`).
/// `to` joins the profiles only then: until its tabs are in it, it would
/// count as unused and be dropped.
pub struct IsolatedMove {
    pub from: ContextProfile,
    pub to: ContextProfile,
}

impl AppState {
    /// A new isolated profile in memory, for a page that is no tab yet (a
    /// peek of a link a rule isolates): it goes once nothing uses it.
    pub fn new_isolated_profile(&mut self) -> Id {
        let id = new_id();
        self.add_isolated_profile(&id, false);
        id
    }

    /// Add isolated profile `id`: in memory, or on disk with `preserve`.
    fn add_isolated_profile(&mut self, id: &str, preserve: bool) {
        self.sidebar.profiles.push(Profile {
            id: id.to_string(),
            name: magnetite_ui::t!("app.names.isolated").into(),
            is_default: false,
            ephemeral: !preserve,
            isolated: true,
            color: None,
            other: magnetite_core::Other::new(),
        });
    }

    /// A new isolated Today tab at `url` in the space in front. `None` in
    /// the private space, whose tabs are all like that already.
    pub fn new_isolated_tab(&mut self, url: &str, title: &str) -> Option<Id> {
        let space = self.active_space.clone();
        if self.is_private_space(&space) {
            return None;
        }
        let profile = new_id();
        self.add_isolated_profile(&profile, false);
        let id = self.new_today_tab(&space, url, title);
        self.find_tab_mut(&id)?.profile_id = Some(profile);
        Some(id)
    }

    /// The isolated profile tab `id` runs in, if it is an isolated tab.
    pub fn isolated_profile(&self, id: &str) -> Option<&Profile> {
        let profile = self.profile_for_tab(id)?;
        (self.sidebar.profiles.iter()).find(|p| p.id == profile && p.isolated)
    }

    /// Keep (`preserve`) or forget the data of isolated tab `id` from now
    /// on: a new isolated profile of that kind for the cookies to move to,
    /// and the tabs after them (`move_isolated`). `None` when the tab is no
    /// isolated one or is so already.
    pub fn preserve_isolated(&self, id: &str, preserve: bool) -> Option<IsolatedMove> {
        let profile = self.isolated_profile(id)?;
        if profile.ephemeral != preserve {
            return None;
        }
        Some(IsolatedMove {
            from: self.context(Some(&profile.id))?,
            to: ContextProfile {
                id: new_id(),
                ephemeral: !preserve,
                protected: true,
            },
        })
    }

    /// Give up `moved`: its cookies could not be copied. A new profile on
    /// disk is noted as deleted, so its folder goes at the next start.
    pub fn drop_isolated_move(&mut self, moved: &IsolatedMove) {
        if !moved.to.ephemeral {
            self.add_isolated_profile(&moved.to.id, true);
            self.forget_profile(&moved.to.id);
        }
    }

    /// Carry out `moved`: its new profile joins the others, and every tab
    /// of the old one goes to it, the tab it was made for and those its
    /// pages opened, which share its logins. Peeks and mini windows stay
    /// where they are until they close. When the data is to be forgotten,
    /// the old profile's tabs in the archive go. Returns the page windows
    /// to close: they load again in the new profile.
    pub fn move_isolated(&mut self, moved: &IsolatedMove) -> Vec<magnetite_engine::ContentId> {
        let (from, to) = (&moved.from.id, &moved.to.id);
        self.add_isolated_profile(to, !moved.to.ephemeral);
        // Forgotten from now on: its tabs in the archive go too, or one
        // brought back would keep the kept profile, and its logins, alive.
        if moved.to.ephemeral {
            (self.archive).retain(|a| a.tab.profile_id.as_ref() != Some(from));
        }
        let tabs: Vec<Id> = (self.sidebar.all_tabs())
            .filter(|t| t.profile_id.as_ref() == Some(from))
            .map(|t| t.id.clone())
            .collect();
        let mut contents = Vec::new();
        for id in tabs {
            if let Some(t) = self.find_tab_mut(&id) {
                t.profile_id = Some(to.clone());
            }
            contents.extend(self.detach_content(&id));
        }
        contents
    }

    /// Whether a link the user clicked in page `content` to `url` opens as a
    /// new isolated tab: a rule for an isolated tab fits it (Settings →
    /// Links), and the page is not where that rule fits already, nor
    /// isolated itself (an isolated tab keeps its links, so does the private
    /// space, whose tabs are isolated each), nor in a mini window.
    pub fn page_link_isolated(&self, content: ContentId, url: &str) -> bool {
        let Some(rule) = self.settings.isolated_rule(url) else {
            return false;
        };
        let page = if let Some(tab) = self.content_to_tab.get(&content) {
            let own = self.isolated_profile(tab).is_some() || self.is_private_tab(tab);
            self.find_tab(tab)
                .filter(|_| !own)
                .map(|(_, t)| t.url.as_str())
        } else {
            // A peek: by the profile it runs in. A mini window keeps its links.
            let peek = self.peeks.values().find(|p| p.content == content);
            let isolated =
                |id: &str| (self.sidebar.profiles.iter()).any(|x| x.id == id && x.isolated);
            peek.filter(|p| !self.is_private_context(Some(&p.profile)) && !isolated(&p.profile))
                .map(|p| p.url.as_str())
        };
        // Where the rule fits already: what the rule names, not the whole
        // registrable domain (`mail.google.com` from `www.google.com`).
        page.is_some_and(|page| !rule.fits(page))
    }

    /// Drop the isolated profiles nothing uses any more: no tab, peek or
    /// mini window, and for a kept one no tab in the archive either, which
    /// comes back in it. A kept one is deleted as any profile is: its data
    /// folder goes at the next start (`deleted_profile_data`). One in
    /// memory just leaves the list, as a private tab's does, and is
    /// returned for the engine to let go of its context now.
    pub fn prune_isolated_profiles(&mut self) -> Vec<Id> {
        let archived =
            |id: &str| (self.archive.iter()).any(|a| a.tab.profile_id.as_deref() == Some(id));
        let unused: Vec<(Id, bool)> = (self.sidebar.profiles.iter())
            .filter(|p| p.isolated && !self.profile_in_use(&p.id) && !archived(&p.id))
            .map(|p| (p.id.clone(), p.ephemeral))
            .collect();
        let mut in_memory = Vec::new();
        for (id, ephemeral) in unused {
            if ephemeral {
                self.sidebar.profiles.retain(|p| p.id != id);
                in_memory.push(id);
            } else {
                self.forget_profile(&id);
            }
        }
        in_memory
    }
}

#[cfg(test)]
mod tests {
    use crate::state::testing::state;

    #[test]
    fn an_isolated_tab_has_a_profile_of_its_own_in_memory() {
        let mut s = state();
        let id = s.new_isolated_tab("https://bank.example/", "Bank").unwrap();
        let profile = s.isolated_profile(&id).unwrap();
        assert!(profile.ephemeral && profile.isolated && !profile.is_default);
        // In memory: kept off disk, out of sync and out of the archive.
        assert!(s.is_private_tab(&id));
        // A tab its page opens shares it.
        let own = profile.id.clone();
        let opened = s
            .open_tab_from(Some(&own), "https://bank.example/help", "Help")
            .unwrap();
        assert_eq!(s.isolated_profile(&opened).unwrap().id, own);
    }

    #[test]
    fn preserving_moves_all_its_tabs_to_a_lasting_profile_and_back() {
        let mut s = state();
        let id = s.new_isolated_tab("https://bank.example/", "Bank").unwrap();
        let from = s.isolated_profile(&id).unwrap().id.clone();
        let opened = s
            .open_tab_from(Some(&from), "https://bank.example/help", "Help")
            .unwrap();
        // Forgetting what is forgotten already changes nothing.
        assert!(s.preserve_isolated(&id, false).is_none());
        let kept = s.preserve_isolated(&id, true).unwrap();
        assert!(!kept.to.ephemeral && kept.from.ephemeral);
        s.move_isolated(&kept);
        for tab in [&id, &opened] {
            let p = s.isolated_profile(tab).unwrap();
            assert!(p.id == kept.to.id && !p.ephemeral);
            assert!(
                !s.is_private_tab(tab),
                "a kept isolated tab is saved and synced"
            );
        }
        // The in-memory profile is unused now: the engine lets go of it.
        assert_eq!(s.prune_isolated_profiles(), [from]);

        let forgotten = s.preserve_isolated(&id, false).unwrap();
        s.move_isolated(&forgotten);
        assert!(s.is_private_tab(&id));
        // The lasting one is deleted, its folder at the next start.
        assert_eq!(s.prune_isolated_profiles(), Vec::<String>::new());
        assert!(s.deleted_profile_data().contains(&kept.to.id));
    }

    #[test]
    fn an_isolated_tab_leaves_no_history_also_when_its_data_is_kept() {
        let mut s = state();
        let id = s.new_isolated_tab("https://bank.example/", "Bank").unwrap();
        let kept = s.preserve_isolated(&id, true).unwrap();
        s.move_isolated(&kept);
        s.content_to_tab.insert(7, id);
        s.record_visit(7, "https://bank.example/accounts");
        assert_eq!(s.history.len(), 0);
    }

    #[test]
    fn an_isolated_profile_in_memory_is_saved_only_for_a_pinned_tab() {
        let mut s = state();
        let id = s.new_isolated_tab("https://bank.example/", "Bank").unwrap();
        let profile = s.isolated_profile(&id).unwrap().id.clone();
        let saved = |s: &crate::state::AppState| {
            s.lasting_sidebar().profiles.iter().any(|p| p.id == profile)
        };
        assert!(
            !saved(&s),
            "a Today tab's profile in memory is not saved or synced"
        );
        // Pinned, as the sidebar pins it: out of Today, with a home page.
        let space = &mut s.sidebar.spaces[0];
        let at = space.today.iter().position(|t| t.id == id).unwrap();
        let mut tab = space.today.remove(at);
        tab.home_url = Some(tab.url.clone());
        space.pinned.push(magnetite_core::SidebarNode::Tab(tab));
        assert!(saved(&s), "a pinned isolated tab keeps its profile");
    }

    #[test]
    fn forgetting_again_takes_the_archived_tabs_of_the_kept_profile() {
        let mut s = state();
        let id = s.new_isolated_tab("https://bank.example/", "Bank").unwrap();
        let kept = s.preserve_isolated(&id, true).unwrap();
        s.move_isolated(&kept);
        let opened = s
            .open_tab_from(Some(&kept.to.id), "https://bank.example/help", "Help")
            .unwrap();
        s.archive_tab(&opened);
        assert_eq!(s.archive.len(), 1);
        let forgotten = s.preserve_isolated(&id, false).unwrap();
        s.move_isolated(&forgotten);
        assert_eq!(s.archive.len(), 0);
        s.prune_isolated_profiles();
        assert!(s.deleted_profile_data().contains(&kept.to.id));
    }

    #[test]
    fn a_kept_isolated_profile_stays_while_the_archive_has_its_tab() {
        let mut s = state();
        let id = s.new_isolated_tab("https://bank.example/", "Bank").unwrap();
        let kept = s.preserve_isolated(&id, true).unwrap();
        s.move_isolated(&kept);
        s.prune_isolated_profiles();
        s.archive_tab(&id);
        s.prune_isolated_profiles();
        assert!(s.sidebar.profiles.iter().any(|p| p.id == kept.to.id));
        s.archive.clear();
        s.prune_isolated_profiles();
        assert!(!s.sidebar.profiles.iter().any(|p| p.id == kept.to.id));
    }

    #[test]
    fn a_rule_sends_a_page_link_to_an_isolated_tab_unless_the_page_is_there() {
        let mut s = state();
        s.settings.link_rules = vec![crate::state::settings::LinkRule {
            site: "bank.example".into(),
            space: String::new(),
            isolated: true,
        }];
        // Tab `b` (example.org) shows page 1.
        s.content_to_tab.insert(1, "b".into());
        assert!(s.page_link_isolated(1, "https://online.bank.example/login"));
        assert!(!s.page_link_isolated(1, "https://example.com/"));
        // A page on the site already keeps its links.
        s.find_tab_mut("b").unwrap().url = "https://www.bank.example/".into();
        assert!(!s.page_link_isolated(1, "https://bank.example/accounts"));
        // So does an isolated tab, whatever site it is on.
        let iso = s.new_isolated_tab("https://shop.example/", "Shop").unwrap();
        s.content_to_tab.insert(2, iso);
        assert!(!s.page_link_isolated(2, "https://bank.example/"));
        // A page Magnetite does not know (a mini window's) keeps its links too.
        assert!(!s.page_link_isolated(3, "https://bank.example/"));
        // Where the rule fits counts, not the registrable domain: a rule for
        // one subdomain takes its links from the rest of the site.
        s.settings.link_rules[0].site = "mail.example.org".into();
        s.find_tab_mut("b").unwrap().url = "https://www.example.org/".into();
        assert!(s.page_link_isolated(1, "https://mail.example.org/inbox"));
    }

    #[test]
    fn the_private_space_gets_no_isolated_tab() {
        let mut s = state();
        let private = s.open_private_space(false);
        s.active_space = private;
        assert!(
            s.new_isolated_tab("https://bank.example/", "Bank")
                .is_none()
        );
    }
}
