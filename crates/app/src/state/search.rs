//! What the command bar finds for typed text: the visited site it is the
//! start of, then open tabs, bookmarks, the history and archived tabs.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use magnetite_core::{Id, SidebarNode};
use serde::Serialize;

use super::AppState;
use super::history::page_of;

/// The most results the command bar gets.
const MAX_RESULTS: usize = 30;
/// The most history results among them.
const MAX_HISTORY: usize = 8;
/// How many of the newest archived tabs are searched.
const ARCHIVE_SEARCHED: usize = 200;

/// One result row of the command bar.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct SearchResult {
    pub kind: ResultKind,
    pub id: Id,
    pub title: String,
    pub url: String,
    /// The space it is in ("Favorites" for a favorite).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub space: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub favicon: Option<String>,
}

/// The visited site typed text is the start of: the command bar fills in
/// the rest of its address, and Enter opens its start page.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Autofill {
    /// The typed text completed: the site's host (and port), without
    /// `www.` unless that was typed.
    pub text: String,
    /// The site's start page, with the scheme and host it was visited
    /// with: `http://www.example.org/`.
    pub url: String,
}

/// What the command bar finds for typed text.
#[derive(Debug, Default, Serialize, PartialEq, Eq)]
pub struct Found {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autofill: Option<Autofill>,
    pub results: Vec<SearchResult>,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ResultKind {
    Tab,
    Bookmark,
    History,
    Archived,
}

/// The scheme and host (with port) of a visited page's address:
/// `("https", "www.example.org")`.
fn site_of(url: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit('@').next()?;
    (!host.is_empty()).then_some((scheme, host))
}

impl AppState {
    /// Tabs, bookmarks, visits and archived tabs whose title or address
    /// holds `query` (ignoring case), tabs first, and the visited site it
    /// completes to (`autofill`). Visits are those of the profile in front;
    /// a visited page that is open as a tab or listed as a bookmark already
    /// is left out, and each page shows once, at its newest visit.
    pub fn search(&self, query: &str) -> Found {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return Found::default();
        }
        let profile = self.shown_history_profile();
        let autofill = self.autofill(&q, &profile);
        let hit = |title: &str, url: &str| {
            title.to_lowercase().contains(&q) || url.to_lowercase().contains(&q)
        };
        let row = |kind, id: &str, title: &str, url: &str, space: Option<&str>| SearchResult {
            kind,
            id: id.to_string(),
            title: title.to_string(),
            url: url.to_string(),
            space: space.map(str::to_string),
            favicon: None,
        };
        let mut results = Vec::new();
        for space in self.listed_spaces() {
            let tabs = space
                .pinned
                .iter()
                .flat_map(SidebarNode::tabs)
                .chain(space.today.iter());
            for t in tabs.filter(|t| hit(&t.title, &t.url)) {
                results.push(SearchResult {
                    favicon: self.runtime.get(&t.id).and_then(|r| r.favicon.clone()),
                    ..row(ResultKind::Tab, &t.id, &t.title, &t.url, Some(&space.title))
                });
            }
        }
        for t in self.sidebar.favorites.iter().map(|f| &f.tab) {
            if hit(&t.title, &t.url) {
                results.push(row(
                    ResultKind::Tab,
                    &t.id,
                    &t.title,
                    &t.url,
                    Some(magnetite_ui::t!("app.names.favorites")),
                ));
            }
        }
        for space in self.listed_spaces() {
            for b in space.bookmarks.iter().flat_map(SidebarNode::tabs) {
                if hit(&b.title, &b.url) {
                    results.push(row(
                        ResultKind::Bookmark,
                        &b.id,
                        &b.title,
                        &b.url,
                        Some(&space.title),
                    ));
                }
            }
        }
        let mut shown: HashSet<String> = results
            .iter()
            .map(|r| page_of(&r.url).to_string())
            .collect();
        let visits = (self.history.newest(&profile))
            .filter(|v| hit(&v.title, &v.url))
            .filter(|v| shown.insert(page_of(&v.url).to_string()))
            .take(MAX_HISTORY)
            .map(|v| row(ResultKind::History, &v.id, &v.title, &v.url, None))
            .collect::<Vec<_>>();
        results.extend(visits);
        for a in self.archive.iter().rev().take(ARCHIVE_SEARCHED) {
            if hit(&a.tab.title, &a.tab.url) {
                results.push(row(
                    ResultKind::Archived,
                    &a.tab.id,
                    &a.tab.title,
                    &a.tab.url,
                    None,
                ));
            }
        }
        results.truncate(MAX_RESULTS);
        Found { autofill, results }
    }

    /// The site `q` (lowercase) is the start of: of the sites visited in
    /// `profile` whose host starts with it (without `www.`, unless `q` has
    /// it), the one typed in full, else the one with the most visits, on a
    /// tie the one visited last. None for text with a space or a `/`: that
    /// is past the host.
    fn autofill(&self, q: &str, profile: &str) -> Option<Autofill> {
        if q.contains(|c: char| c.is_whitespace() || c == '/') {
            return None;
        }
        // Per site: its visits, how recent the newest is (0: newest of all)
        // and the completed text.
        let mut sites: HashMap<(&str, &str), (usize, Reverse<usize>, &str)> = HashMap::new();
        for (age, visit) in self.history.newest(profile).enumerate() {
            let Some((scheme, host)) = site_of(&visit.url) else {
                continue;
            };
            let bare = host.strip_prefix("www.").unwrap_or(host);
            let text = if bare.starts_with(q) {
                bare
            } else if q.starts_with("www.") && host.starts_with(q) {
                host
            } else {
                continue;
            };
            sites
                .entry((scheme, host))
                .or_insert((0, Reverse(age), text))
                .0 += 1;
        }
        let ((scheme, host), (_, _, text)) = sites
            .into_iter()
            .max_by_key(|&(_, (visits, newest, text))| (text == q, visits, newest))?;
        Some(Autofill {
            text: text.to_string(),
            url: format!("{scheme}://{host}/"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::testing::state;

    #[test]
    fn visits_rank_below_tabs_and_bookmarks_and_do_not_repeat_them() {
        let mut s = state();
        let space = s.active_space.clone();
        s.space_mut(&space)
            .unwrap()
            .bookmarks
            .push(SidebarNode::Tab(magnetite_core::TabItem::new(
                "bm",
                "https://example.org/saved",
                "Saved",
            )));
        // Open as tab "a", saved as a bookmark, visited twice, visited only.
        for (url, at) in [
            ("https://example.org/a", 1),
            ("https://example.org/saved/", 2),
            ("https://example.org/old", 3),
            ("https://example.org/old#x", 5000),
            ("https://example.org/only", 5001),
        ] {
            s.history.record(url, "", "", at);
        }
        let found: Vec<(ResultKind, String)> = s
            .search("EXAMPLE.org")
            .results
            .into_iter()
            .map(|r| (r.kind, r.url))
            .collect();
        let kinds: Vec<ResultKind> = found.iter().map(|(k, _)| *k).collect();
        assert_eq!(kinds[..4], [ResultKind::Tab; 4], "tabs a, b, c and p first");
        assert_eq!(kinds[4], ResultKind::Bookmark);
        let visits: Vec<&str> = (found.iter())
            .filter(|(k, _)| *k == ResultKind::History)
            .map(|(_, u)| u.as_str())
            .collect();
        assert_eq!(
            visits,
            ["https://example.org/only", "https://example.org/old#x"]
        );
        assert_eq!(s.search("  "), Found::default());
    }

    #[test]
    fn only_the_visits_of_the_profile_in_front_show() {
        let mut s = state();
        let work = s.add_profile("Work", false);
        s.history.record("https://main.example/", "", "", 1);
        s.history.record("https://work.example/", "", &work, 2);
        let found = |s: &AppState| {
            s.search(".example")
                .results
                .into_iter()
                .map(|r| r.url)
                .collect::<Vec<_>>()
        };
        assert_eq!(found(&s), ["https://main.example/"]);
        s.sidebar.spaces[0].profile_id.clone_from(&work);
        assert_eq!(found(&s), ["https://work.example/"]);
    }

    #[test]
    fn at_most_a_few_visits_show() {
        let mut s = state();
        for i in 0..20 {
            s.history
                .record(&format!("https://visited.example/{i}"), "", "", i);
        }
        let found = s.search("visited").results;
        assert_eq!(found.len(), MAX_HISTORY);
        assert_eq!(found[0].url, "https://visited.example/19", "newest first");
    }

    #[test]
    fn typed_text_completes_to_the_most_visited_site() {
        let mut s = state();
        for (url, at) in [
            ("https://github.com/a/b", 1),
            ("https://github.com/", 2),
            ("https://github.com/c", 3),
            ("https://gitlab.com/x", 4),
            ("http://www.git-scm.com/docs", 5),
            ("https://code.example/", 6),
            ("https://codeberg.example/", 7),
            ("https://github.co/", 8),
        ] {
            s.history.record(url, "", "", at);
        }
        let fill = |q| {
            let a = s.search(q).autofill?;
            Some((a.text, a.url))
        };
        let site = |text: &str, url: &str| Some((text.to_string(), url.to_string()));
        assert_eq!(fill("Git"), site("github.com", "https://github.com/"));
        assert_eq!(fill("gitl"), site("gitlab.com", "https://gitlab.com/"));
        assert_eq!(
            fill("github.com"),
            site("github.com", "https://github.com/")
        );
        // A `www.` site completes with or without it, and keeps its scheme.
        assert_eq!(fill("git-"), site("git-scm.com", "http://www.git-scm.com/"));
        assert_eq!(
            fill("www.g"),
            site("www.git-scm.com", "http://www.git-scm.com/")
        );
        assert_eq!(
            fill("code"),
            site("codeberg.example", "https://codeberg.example/"),
            "a tie: the newer"
        );
        assert_eq!(
            fill("github.co"),
            site("github.co", "https://github.co/"),
            "typed in full beats more visits"
        );
        assert_eq!(fill("w"), None, "`www.` counts only when typed");
        assert_eq!(fill("hub"), None, "only the start of the host");
        assert_eq!(fill("github.com/a"), None);
        assert_eq!(fill("git hub"), None);
    }
}
