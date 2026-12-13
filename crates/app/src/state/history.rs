//! History: the pages visited on this device, kept in `history.json` next
//! to `state.json`. Each profile has its own: a visit names the profile its
//! page ran in, and the history view and the command bar show the visits
//! of the profile in front. Never synced, nothing from private profiles,
//! only web pages, and only as long as Settings → Data and privacy says.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use magnetite_core::{Id, UnixSeconds};
use serde::{Deserialize, Serialize};

use super::{AppState, new_id};

/// The most visits kept, of all profiles together; the oldest go first.
pub const MAX_VISITS: usize = 25_000;

/// A second visit of the same page within this time updates the first one
/// instead of adding another (reloads, a page that changes its address).
const SAME_VISIT: UnixSeconds = 3600;

/// One visit of a page (its main frame).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Visit {
    pub id: Id,
    pub url: String,
    pub title: String,
    pub visited_at: UnixSeconds,
    /// The profile the page ran in, as the engine names it: `""` for the
    /// default profile (and for a visit saved before visits had one), else
    /// the profile's id. Not written for the default profile.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub profile: Id,
}

/// The visits, oldest first, and where they are saved.
#[derive(Debug, Default)]
pub struct History {
    visits: Vec<Visit>,
    /// The number of visits of each profile that has any, kept along with
    /// `visits` so the UI state reads a count without going through them.
    counts: HashMap<Id, usize>,
    path: PathBuf,
    /// Changed since the last save.
    dirty: bool,
}

/// Whether a page at `url` goes into the history: web pages only, not
/// Magnetite's own, Chromium's or local ones.
fn recordable(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

/// The page an address names: without the place in it (`#…`) and a
/// trailing slash, so `a/#top` and `a` count as one page.
pub fn page_of(url: &str) -> &str {
    let page = url.split_once('#').map_or(url, |(page, _)| page);
    page.strip_suffix('/').unwrap_or(page)
}

impl History {
    /// The history saved in `dir`, or none. A file that cannot be read is
    /// started over: the next save replaces it.
    pub fn load(dir: &Path) -> Self {
        let path = dir.join("history.json");
        let visits = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Vec<Visit>>(&bytes).ok())
            .unwrap_or_default();
        let mut counts = HashMap::new();
        for v in &visits {
            *counts.entry(v.profile.clone()).or_default() += 1;
        }
        Self {
            visits,
            counts,
            path,
            dirty: false,
        }
    }

    /// Visits of all profiles (Settings → Data and privacy).
    pub fn len(&self) -> usize {
        self.visits.len()
    }

    /// The number of visits of `profile` (the engine's name of it).
    pub fn count(&self, profile: &str) -> usize {
        self.counts.get(profile).copied().unwrap_or(0)
    }

    /// The visits of `profile` (the engine's name of it), newest first.
    pub fn newest<'a>(&'a self, profile: &'a str) -> impl Iterator<Item = &'a Visit> {
        self.visits
            .iter()
            .rev()
            .filter(move |v| v.profile == profile)
    }

    /// Note a visit of `url` in `profile` at `now`. A visit of the same page
    /// in the same profile within the last hour is updated and becomes the
    /// newest instead. Returns whether anything changed.
    pub fn record(&mut self, url: &str, title: &str, profile: &str, now: UnixSeconds) -> bool {
        if !recordable(url) {
            return false;
        }
        let page = page_of(url);
        let recent = self.visits.iter().rposition(|v| {
            v.profile == profile && page_of(&v.url) == page && now - v.visited_at < SAME_VISIT
        });
        let mut visit = if let Some(i) = recent {
            self.visits.remove(i)
        } else {
            *self.counts.entry(profile.into()).or_default() += 1;
            Visit {
                id: new_id(),
                url: String::new(),
                title: String::new(),
                visited_at: now,
                profile: profile.into(),
            }
        };
        url.clone_into(&mut visit.url);
        visit.visited_at = now;
        // A page's address arrives before its title: keep the one known.
        if !title.is_empty() && title != url {
            title.clone_into(&mut visit.title);
        }
        self.visits.push(visit);
        let over = self.visits.len().saturating_sub(MAX_VISITS);
        for old in self.visits.drain(..over) {
            uncount(&mut self.counts, &old.profile);
        }
        self.dirty = true;
        true
    }

    /// The page at `url` in `profile` got its title: the newest visit of it
    /// there takes it.
    pub fn retitle(&mut self, url: &str, title: &str, profile: &str) {
        if title.is_empty() || title == url || !recordable(url) {
            return;
        }
        let page = page_of(url);
        if let Some(v) =
            (self.visits.iter_mut().rev()).find(|v| v.profile == profile && page_of(&v.url) == page)
            && v.title != title
        {
            title.clone_into(&mut v.title);
            self.dirty = true;
        }
    }

    /// Forget visits older than `days` (0: all of them), in every profile.
    /// Returns whether any went.
    pub fn prune(&mut self, days: u32, now: UnixSeconds) -> bool {
        let cutoff = now - i64::from(days) * 86_400;
        self.forget(|v| days == 0 || v.visited_at < cutoff)
    }

    pub fn remove(&mut self, id: &str) -> bool {
        self.forget(|v| v.id == id)
    }

    /// Forget the visits of `profile`; `None`: of every profile. Returns
    /// whether any went.
    pub fn clear(&mut self, profile: Option<&str>) -> bool {
        self.forget(|v| profile.is_none_or(|p| v.profile == p))
    }

    /// Forget the visits `gone` picks. Returns whether any went.
    fn forget(&mut self, gone: impl Fn(&Visit) -> bool) -> bool {
        let before = self.visits.len();
        let counts = &mut self.counts;
        self.visits.retain(|v| {
            let goes = gone(v);
            if goes {
                uncount(counts, &v.profile);
            }
            !goes
        });
        let changed = self.visits.len() != before;
        self.dirty |= changed;
        changed
    }

    /// Write the file if anything changed: whole and owner-only, like
    /// `state.json`. No visits: no file.
    pub fn save(&mut self) {
        if !self.dirty {
            return;
        }
        let result = if self.visits.is_empty() {
            match std::fs::remove_file(&self.path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            }
        } else {
            serde_json::to_vec(&self.visits)
                .map_err(std::io::Error::other)
                .and_then(|bytes| crate::files::write_private(&self.path, &bytes))
        };
        match result {
            Ok(()) => self.dirty = false,
            Err(e) => eprintln!("magnetite: cannot save history: {e}"),
        }
    }
}

/// One visit of `profile` fewer in `counts`; a profile with none left goes.
fn uncount(counts: &mut HashMap<Id, usize>, profile: &str) {
    if let Some(n) = counts.get_mut(profile) {
        *n -= 1;
        if *n == 0 {
            counts.remove(profile);
        }
    }
}

impl AppState {
    /// The history's name of profile `profile_id` (`None`: the default
    /// profile), the engine's: `""` for the default profile, else its id.
    pub fn history_profile(&self, profile_id: Option<&str>) -> Id {
        self.context(profile_id).map(|c| c.id).unwrap_or_default()
    }

    /// The profile whose visits the history view and the command bar show:
    /// the one of the space in front.
    pub fn shown_history_profile(&self) -> Id {
        self.history_profile(Some(&self.active_space().profile_id))
    }

    /// The number of visits of each lasting profile (those Settings →
    /// Profiles lists), by its id: the history view can show any of them.
    pub fn history_counts(&self) -> std::collections::BTreeMap<&str, usize> {
        (self.sidebar.profiles.iter())
            .filter(|p| !p.ephemeral && !p.isolated)
            .map(|p| {
                let count = self.history.count(&self.history_profile(Some(&p.id)));
                (p.id.as_str(), count)
            })
            .collect()
    }

    /// The history's name of the profile a history view names: a profile's
    /// id, or `""` for the default profile. `None` for an id no profile has,
    /// so nothing stands in for a profile the view never showed.
    pub fn known_history_profile(&self, profile_id: &str) -> Option<Id> {
        if profile_id.is_empty() {
            return Some(Id::new());
        }
        (self.sidebar.profiles.iter())
            .any(|p| p.id == profile_id)
            .then(|| self.history_profile(Some(profile_id)))
    }

    /// Page window `content` shows `url` now: a visit in the profile the
    /// page runs in, unless history is off or that profile is private. Only
    /// tabs, the peek and mini windows count.
    pub fn record_visit(&mut self, content: magnetite_engine::ContentId, url: &str) {
        if self.settings.history_days == 0 {
            return;
        }
        if let Some(profile) = self.recorded_profile(content) {
            // No title yet: the one the page has now is the last page's.
            self.history.record(url, "", &profile, super::now());
        }
    }

    /// Page window `content` got the title `title`.
    pub fn record_title(&mut self, content: magnetite_engine::ContentId, title: &str) {
        if self.settings.history_days == 0 {
            return;
        }
        if let Some(profile) = self.recorded_profile(content)
            && let Some(url) = self.page_url(content)
        {
            self.history.retitle(&url, title, &profile);
        }
    }

    /// The history's name of the profile page window `content` runs in.
    /// `None` for a private profile (an unknown one counts as private), for
    /// an isolated tab's, also one whose data is kept, and for a window that
    /// is no tab, not the peek and no mini window.
    fn recorded_profile(&self, content: magnetite_engine::ContentId) -> Option<Id> {
        if let Some(p) = self.page_outside(content) {
            let profiles = &self.sidebar.profiles;
            let lasting = profiles
                .iter()
                .find(|x| x.id == p.profile && !x.ephemeral && !x.isolated)?;
            return Some(self.history_profile(Some(&lasting.id)));
        }
        let tab = self.content_to_tab.get(&content)?;
        if self.is_private_tab(tab) || self.isolated_profile(tab).is_some() {
            return None;
        }
        Some(self.history_profile(self.profile_for_tab(tab).as_deref()))
    }

    fn page_url(&self, content: magnetite_engine::ContentId) -> Option<String> {
        if let Some(p) = self.page_outside(content) {
            return Some(p.url.clone());
        }
        let tab = self.content_to_tab.get(&content)?;
        self.find_tab(tab).map(|(_, t)| t.url.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::testing::state;
    use magnetite_core::Profile;

    fn history() -> History {
        History::default()
    }

    #[test]
    fn only_web_pages_are_recorded() {
        let mut h = history();
        for url in [
            "magnetite://ui/settings",
            "chrome://extensions",
            "file:///etc/hosts",
            "about:blank",
        ] {
            assert!(!h.record(url, "x", "", 100), "{url}");
        }
        assert!(h.record("https://example.org/", "Example", "", 100));
        assert!(h.record("http://localhost:3000/", "Dev", "", 100));
        assert_eq!(h.len(), 2);
    }

    #[test]
    fn a_page_seen_again_within_the_hour_is_one_visit() {
        let mut h = history();
        h.record("https://example.org/a", "A", "", 1000);
        h.record("https://example.org/b", "B", "", 1100);
        // A reload, then the same page with a place in it.
        h.record("https://example.org/a", "", "", 1200);
        h.record("https://example.org/a/#part", "", "", 1300);
        let urls: Vec<_> = h
            .newest("")
            .map(|v| (v.url.as_str(), v.title.as_str(), v.visited_at))
            .collect();
        assert_eq!(
            urls,
            [
                ("https://example.org/a/#part", "A", 1300),
                ("https://example.org/b", "B", 1100)
            ]
        );
        // An hour later it is a visit of its own.
        h.record("https://example.org/a", "A", "", 1300 + SAME_VISIT);
        assert_eq!(h.len(), 3);
    }

    #[test]
    fn the_title_follows_the_address() {
        let mut h = history();
        // Chromium shows the address as the title until the page names itself.
        h.record("https://example.org/", "https://example.org/", "", 10);
        assert_eq!(h.newest("").next().unwrap().title, "");
        h.retitle("https://example.org/", "Example", "");
        assert_eq!(h.newest("").next().unwrap().title, "Example");
    }

    #[test]
    fn old_visits_go_and_the_list_has_a_cap() {
        let mut h = history();
        let day = 86_400;
        h.record("https://example.org/old", "", "", 0);
        h.record("https://example.org/new", "", "", 10 * day);
        assert!(h.prune(7, 10 * day));
        assert_eq!(
            h.newest("").map(|v| v.url.as_str()).collect::<Vec<_>>(),
            ["https://example.org/new"]
        );
        assert!(!h.prune(7, 10 * day));
        // "Don't keep history" forgets everything.
        assert!(h.prune(0, 10 * day));
        assert_eq!(h.len(), 0);
        for i in 0..=MAX_VISITS {
            h.record(&format!("https://example.org/{i}"), "", "", 0);
        }
        assert_eq!((h.len(), h.count("")), (MAX_VISITS, MAX_VISITS));
        assert_eq!(h.visits[0].url, "https://example.org/1", "the oldest went");
    }

    #[test]
    fn saved_owner_only_and_removed_when_empty() {
        let dir = crate::files::test_dir("history");
        crate::files::private_dir(&dir).unwrap();
        let mut h = History::load(&dir);
        h.record("https://example.org/", "Example", "", 5);
        h.save();
        let loaded = History::load(&dir);
        assert_eq!(
            loaded.newest("").next().map(|v| v.title.as_str()),
            Some("Example")
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join("history.json"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let id = h.newest("").next().unwrap().id.clone();
        assert!(h.remove(&id));
        h.save();
        assert!(!dir.join("history.json").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn each_profile_has_its_own_visits() {
        let mut h = history();
        h.record("https://example.org/", "Main", "", 10);
        // The same page in another profile within the hour: a visit of its own.
        h.record("https://example.org/", "", "work", 20);
        h.retitle("https://example.org/", "Work", "work");
        let titles = |h: &History, p| h.newest(p).map(|v| v.title.clone()).collect::<Vec<_>>();
        assert_eq!(titles(&h, ""), ["Main"]);
        assert_eq!(titles(&h, "work"), ["Work"]);
        assert!(h.clear(Some("work")));
        assert_eq!((h.len(), titles(&h, "")), (1, vec!["Main".to_string()]));
        assert!(!h.clear(Some("work")));
        assert!(h.clear(None));
        assert_eq!(h.len(), 0);
    }

    #[test]
    fn each_profiles_count_follows_its_visits() {
        let mut h = history();
        let day = 86_400;
        let counts = |h: &History| {
            let counts = ["", "work", "home"].map(|p| h.count(p));
            let listed = ["", "work", "home"].map(|p| h.newest(p).count());
            assert_eq!(counts, listed);
            counts
        };
        h.record("https://example.org/a", "", "", 0);
        // The same visit again, and one that is no visit at all.
        h.record("https://example.org/a", "", "", 10);
        h.record("about:blank", "", "", 10);
        h.record("https://example.org/a", "", "work", 20);
        h.record("https://example.org/b", "", "work", 3 * day);
        h.record("https://example.org/c", "", "home", 3 * day);
        h.record("https://example.org/d", "", "home", 3 * day);
        assert_eq!(counts(&h), [1, 2, 2]);
        let id = h.newest("work").next().unwrap().id.clone();
        assert!(h.remove(&id));
        assert_eq!(counts(&h), [1, 1, 2]);
        assert!(h.prune(1, 3 * day));
        assert_eq!(counts(&h), [0, 0, 2]);
        h.record("https://example.org/e", "", "", 3 * day);
        assert!(h.clear(Some("home")));
        assert_eq!(counts(&h), [1, 0, 0]);
        h.record("https://example.org/f", "", "work", 3 * day);
        assert!(h.clear(None));
        assert_eq!(counts(&h), [0, 0, 0]);
    }

    #[test]
    fn visits_saved_without_a_profile_are_the_default_profiles() {
        let dir = crate::files::test_dir("history-profiles");
        crate::files::private_dir(&dir).unwrap();
        let old = r#"[{"id":"v1","url":"https://example.org/","title":"Old","visited_at":5}]"#;
        std::fs::write(dir.join("history.json"), old).unwrap();
        let mut h = History::load(&dir);
        let ids: Vec<_> = h.newest("").map(|v| v.id.as_str()).collect();
        assert_eq!((ids, h.count("")), (vec!["v1"], 1));
        // Only another profile's visit names its profile in the file.
        h.record("https://example.org/w", "", "work", 6);
        h.save();
        let saved = std::fs::read_to_string(dir.join("history.json")).unwrap();
        assert_eq!(saved.matches("\"profile\"").count(), 1);
        assert!(saved.contains(r#""profile":"work""#));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_visit_goes_to_the_profile_its_page_runs_in() {
        let mut s = state();
        let work = s.add_profile("Work", false);
        s.content_to_tab.insert(1, "a".into());
        s.content_to_tab.insert(2, "b".into());
        // A tab opened from a page of the work profile keeps that profile.
        s.find_tab_mut("b").unwrap().profile_id = Some(work.clone());
        s.record_visit(1, "https://example.org/a");
        s.record_visit(2, "https://example.org/b");
        s.record_title(2, "Page B");
        // A favorite runs in the profile of its list, a mini window in its own.
        let in_work = Some(crate::state::ChosenProfile::Id(work.clone()));
        let (fav, _) = (s.add_favorite("https://example.org/f", "example.org", in_work)).unwrap();
        s.content_to_tab.insert(3, fav);
        s.minis.push(crate::state::Peek {
            content: 4,
            url: "https://example.org/m".into(),
            title: String::new(),
            runtime: crate::state::TabRuntime::default(),
            profile: work.clone(),
        });
        s.record_visit(3, "https://example.org/f");
        s.record_visit(4, "https://example.org/m");
        let visits = |s: &AppState, p: &str| {
            (s.history.newest(p))
                .map(|v| (v.url.clone(), v.title.clone()))
                .collect::<Vec<_>>()
        };
        let visit = |url: &str, title: &str| (format!("https://example.org/{url}"), title.into());
        assert_eq!(visits(&s, ""), [visit("a", "")]);
        assert_eq!(
            visits(&s, &work),
            [visit("m", ""), visit("f", ""), visit("b", "Page B")]
        );
        // The space in front decides which are shown.
        assert_eq!(s.shown_history_profile(), "");
        s.sidebar.spaces[0].profile_id.clone_from(&work);
        assert_eq!(s.shown_history_profile(), work);
        // A view's "Clear" names a profile it showed: by id, or "" for the
        // default one; an unknown id names none.
        let main = s.default_profile_id();
        assert_eq!(s.known_history_profile(&work), Some(work.clone()));
        assert_eq!(s.known_history_profile(&main).as_deref(), Some(""));
        assert_eq!(s.known_history_profile("").as_deref(), Some(""));
        assert_eq!(s.known_history_profile("gone"), None);
        // Every lasting profile's count, by its id: the view can show any.
        let counts = s.history_counts();
        assert_eq!(counts.get(main.as_str()), Some(&1));
        assert_eq!(counts.get(work.as_str()), Some(&3));
        // A deleted profile takes its visits along; the main ones stay.
        s.sidebar.spaces[0].profile_id = main;
        s.find_tab_mut("b").unwrap().profile_id = None;
        s.sidebar.favorites.retain(|f| f.profile_id != work);
        s.minis.clear();
        assert!(s.delete_profile(&work));
        assert_eq!(s.history.len(), 1);
        assert_eq!(visits(&s, ""), [visit("a", "")]);
        assert_eq!(s.known_history_profile(&work), None);
    }

    #[test]
    fn private_profiles_and_a_history_turned_off_leave_nothing() {
        let mut s = state();
        s.content_to_tab.insert(1, "a".into());
        s.content_to_tab.insert(2, "b".into());
        s.sidebar.profiles.push(Profile {
            id: "secret".into(),
            name: "Secret".into(),
            is_default: false,
            ephemeral: true,
            isolated: false,
            color: None,
            other: magnetite_core::Other::new(),
        });
        s.find_tab_mut("b").unwrap().profile_id = Some("secret".into());
        s.record_visit(1, "https://example.org/a");
        s.record_visit(2, "https://example.org/b");
        // A window that is no tab: not recorded either.
        s.record_visit(3, "https://example.org/c");
        let urls: Vec<_> = s.history.newest("").map(|v| v.url.clone()).collect();
        assert_eq!(urls, ["https://example.org/a"]);
        s.record_title(1, "Page A");
        assert_eq!(s.history.newest("").next().unwrap().title, "Page A");
        // A mini window's page counts like a tab's, by its profile.
        s.minis.push(crate::state::Peek {
            content: 4,
            url: "https://example.org/m".into(),
            title: String::new(),
            runtime: crate::state::TabRuntime::default(),
            profile: s.active_space().profile_id.clone(),
        });
        s.record_visit(4, "https://example.org/m");
        assert_eq!(s.history.len(), 2);
        s.settings.history_days = 0;
        s.record_visit(1, "https://example.org/z");
        assert_eq!(s.history.len(), 2);
    }
}
