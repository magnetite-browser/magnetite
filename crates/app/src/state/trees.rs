//! Trees of Today tabs: the tab of a link grows below the tab whose page
//! opened it (docs/spec/sidebar.md, "Trees"). Today stays one list: each
//! tab names the tab it grew from (`TabItem::tree_parent`), and a tab's
//! branch follows it in that list. So every list operation keeps working,
//! and the sidebar works out the depth as it draws.

use std::collections::{HashMap, HashSet};

use magnetite_core::{Id, TabItem};

use super::AppState;

/// Whether tab `id` of `today` is in the branch of tab `root`, at any depth.
fn in_branch(today: &[TabItem], id: &str, root: &str) -> bool {
    let parent =
        |t: &str| (today.iter().find(|x| x.id == t)).and_then(|x| x.tree_parent.as_deref());
    // Bounded, should the parents ever loop.
    (std::iter::successors(parent(id), |p| parent(p)))
        .take(today.len())
        .any(|p| p == root)
}

/// The place in `today` right after the branch of the tab at `at`.
pub(super) fn branch_end(today: &[TabItem], at: usize) -> usize {
    let Some(root) = today.get(at).map(|t| t.id.as_str()) else {
        return at;
    };
    let mut end = at + 1;
    while (today.get(end)).is_some_and(|t| in_branch(today, &t.id, root)) {
        end += 1;
    }
    end
}

/// The tab at `at` of `today` leaves its tree: the tabs that grew from it
/// move up a level, to the tab it grew from, and stay where they are in
/// the list.
pub fn leave_tree(today: &mut [TabItem], at: usize) {
    let Some(tab) = today.get_mut(at) else {
        return;
    };
    let id = tab.id.clone();
    let parent = tab.tree_parent.take();
    for t in today
        .iter_mut()
        .filter(|t| t.tree_parent.as_ref() == Some(&id))
    {
        t.tree_parent.clone_from(&parent);
    }
}

/// The tab just put at `at` of `today` joins the level of the tab after it:
/// a drop between two tabs of a branch stays in that branch.
pub fn join_level_at(today: &mut [TabItem], at: usize) {
    let parent = today.get(at + 1).and_then(|t| t.tree_parent.clone());
    if let Some(t) = today.get_mut(at) {
        t.tree_parent = parent;
    }
}

/// The tabs of `today` that a collapsed tab above them hides.
pub(super) fn hidden_by_collapse(today: &[TabItem]) -> Vec<&str> {
    let collapsed: Vec<&str> = (today.iter())
        .filter(|t| t.collapsed)
        .map(|t| t.id.as_str())
        .collect();
    (today.iter())
        .filter(|t| collapsed.iter().any(|c| in_branch(today, &t.id, c)))
        .map(|t| t.id.as_str())
        .collect()
}

/// Puts `today` in tree order: each tab followed by its branch, the tabs of
/// one level in the order they had. A tab whose `tree_parent` is not in the
/// list, or would close a loop, goes to the top level; a tab with nothing
/// below it is not collapsed. A sidebar from another device, or a list
/// changed without a thought for trees, ends up as a tree again.
pub(super) fn tidy(today: &mut Vec<TabItem>) {
    let ids: HashSet<Id> = today.iter().map(|t| t.id.clone()).collect();
    for t in today.iter_mut() {
        if (t.tree_parent.as_ref()).is_some_and(|p| *p == t.id || !ids.contains(p)) {
            t.tree_parent = None;
        }
    }
    let mut parents: HashMap<Id, Id> = (today.iter())
        .filter_map(|t| Some((t.id.clone(), t.tree_parent.clone()?)))
        .collect();
    for t in today.iter_mut() {
        let up = std::iter::successors(parents.get(&t.id), |p| parents.get(*p));
        if up.take(ids.len()).any(|p| *p == t.id) {
            t.tree_parent = None;
            parents.remove(&t.id);
        }
    }
    let mut kids: HashMap<Id, Vec<usize>> = HashMap::new();
    let mut roots = Vec::new();
    for (at, t) in today.iter().enumerate() {
        match &t.tree_parent {
            Some(p) => kids.entry(p.clone()).or_default().push(at),
            None => roots.push(at),
        }
    }
    for t in today.iter_mut() {
        t.collapsed &= kids.contains_key(&t.id);
    }
    let mut order = Vec::with_capacity(today.len());
    let mut next: Vec<usize> = roots.into_iter().rev().collect();
    while let Some(at) = next.pop() {
        order.push(at);
        if let Some(below) = kids.get(&today[at].id) {
            next.extend(below.iter().rev());
        }
    }
    if order.iter().enumerate().all(|(i, at)| i == *at) {
        return;
    }
    let mut tabs: Vec<Option<TabItem>> = std::mem::take(today).into_iter().map(Some).collect();
    *today = order.into_iter().filter_map(|at| tabs[at].take()).collect();
}

impl AppState {
    /// Whether the links Today tab `tab` opens grow a tree below it: as
    /// its menu says, else when it is in a tree already (the tree grows
    /// on), else as Settings → Links says.
    pub fn grows_tree(&self, tab: &TabItem) -> bool {
        (tab.tree).unwrap_or(tab.tree_parent.is_some() || self.settings.link_trees)
    }

    /// Today tab `id`'s menu turns its tree on or off. The tab keeps a
    /// choice only where it differs from what it would do anyway
    /// (`grows_tree`). False when nothing changed.
    pub fn set_tree(&mut self, id: &str, on: bool) -> bool {
        let trees = self.settings.link_trees;
        let today = self.sidebar.spaces.iter_mut().flat_map(|sp| &mut sp.today);
        let Some(tab) = today.into_iter().find(|t| t.id == id) else {
            return false;
        };
        let choice = (on != (tab.tree_parent.is_some() || trees)).then_some(on);
        let changed = tab.tree != choice;
        tab.tree = choice;
        changed
    }

    /// The branch of Today tab `id` collapses, or shows again. False when
    /// nothing changed, as for a tab with nothing below it.
    pub fn set_collapsed(&mut self, id: &str, collapsed: bool) -> bool {
        for sp in &mut self.sidebar.spaces {
            let today = &mut sp.today;
            let Some(at) = today.iter().position(|t| t.id == id) else {
                continue;
            };
            let collapsed = collapsed && branch_end(today, at) > at + 1;
            let changed = today[at].collapsed != collapsed;
            today[at].collapsed = collapsed;
            return changed;
        }
        false
    }

    /// Every space's Today list in tree order (`tidy`).
    pub fn tidy_trees(&mut self) {
        for sp in &mut self.sidebar.spaces {
            tidy(&mut sp.today);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::testing::{state, tab};

    fn child(id: &str, parent: &str) -> TabItem {
        TabItem {
            tree_parent: Some(parent.into()),
            ..tab(id)
        }
    }

    fn ids(today: &[TabItem]) -> Vec<&str> {
        today.iter().map(|t| t.id.as_str()).collect()
    }

    fn parent_of<'a>(today: &'a [TabItem], id: &str) -> Option<&'a str> {
        (today.iter().find(|t| t.id == id)).and_then(|t| t.tree_parent.as_deref())
    }

    #[test]
    fn tidy_puts_each_branch_below_its_tab() {
        // r ─ a ─ a1, r ─ b; x, whose parent is gone; y, a loop with z.
        let mut today = vec![
            child("a1", "a"),
            tab("r"),
            child("b", "r"),
            child("x", "gone"),
            child("a", "r"),
            child("y", "z"),
            child("z", "y"),
        ];
        tidy(&mut today);
        assert_eq!(ids(&today), ["r", "b", "a", "a1", "x", "y", "z"]);
        assert_eq!(parent_of(&today, "x"), None);
        // The loop is cut at its first tab in the list; the other stays below it.
        assert_eq!(parent_of(&today, "y"), None);
        assert_eq!(parent_of(&today, "z"), Some("y"));
        // In order already: nothing moves.
        let before = today.clone();
        tidy(&mut today);
        assert_eq!(today, before);
    }

    #[test]
    fn tidy_uncollapses_a_tab_with_nothing_below() {
        let mut today = vec![
            TabItem {
                collapsed: true,
                ..tab("r")
            },
            TabItem {
                collapsed: true,
                ..tab("s")
            },
            child("c", "r"),
        ];
        tidy(&mut today);
        let collapsed = |id: &str| today.iter().find(|t| t.id == id).unwrap().collapsed;
        assert!(collapsed("r"));
        assert!(!collapsed("s"));
    }

    #[test]
    fn children_move_up_when_their_tab_leaves() {
        let mut today = vec![
            tab("r"),
            child("a", "r"),
            child("a1", "a"),
            child("a2", "a"),
        ];
        leave_tree(&mut today, 1);
        today.remove(1);
        assert_eq!(ids(&today), ["r", "a1", "a2"]);
        assert_eq!(parent_of(&today, "a1"), Some("r"));
        assert_eq!(parent_of(&today, "a2"), Some("r"));
        // A top-level tab's children go to the top level.
        leave_tree(&mut today, 0);
        assert_eq!(parent_of(&today, "a1"), None);
    }

    #[test]
    fn branch_end_and_hidden_tabs() {
        let mut today = vec![
            tab("r"),
            child("a", "r"),
            child("a1", "a"),
            child("b", "r"),
            tab("s"),
        ];
        assert_eq!(branch_end(&today, 0), 4);
        assert_eq!(branch_end(&today, 1), 3);
        assert_eq!(branch_end(&today, 4), 5);
        today[1].collapsed = true;
        assert_eq!(hidden_by_collapse(&today), ["a1"]);
        today[0].collapsed = true;
        assert_eq!(hidden_by_collapse(&today), ["a", "a1", "b"]);
    }

    #[test]
    fn a_dropped_tab_joins_the_level_below_it() {
        let mut today = vec![tab("r"), tab("x"), child("a", "r"), tab("s")];
        join_level_at(&mut today, 1);
        assert_eq!(parent_of(&today, "x"), Some("r"));
        let last = today.len() - 1;
        today[last].tree_parent = Some("r".into());
        join_level_at(&mut today, last);
        assert_eq!(parent_of(&today, "s"), None);
    }

    #[test]
    fn the_menu_keeps_only_a_choice_that_differs() {
        let mut s = state();
        assert!(!s.grows_tree(&tab("a")));
        assert!(s.set_tree("a", true));
        assert_eq!(s.find_tab("a").unwrap().1.tree, Some(true));
        assert!(!s.set_tree("a", true));
        // Settings turns trees on: the tab's choice is the default now.
        s.settings.link_trees = true;
        assert!(s.set_tree("a", true));
        assert_eq!(s.find_tab("a").unwrap().1.tree, None);
        assert!(s.set_tree("a", false));
        assert!(!s.grows_tree(s.find_tab("a").unwrap().1));
        // A pinned tab grows no tree.
        assert!(!s.set_tree("p", true));
    }

    #[test]
    fn a_tree_grows_from_the_tab_whose_page_opened_it() {
        let mut s = state();
        let space = s.active_space.clone();
        let open = |s: &mut AppState, title: &str, opener: &str| {
            let id = s.new_today_tab(&space, "https://example.org/", title);
            s.place_below_opener(&id, opener);
            s.find_tab_mut(&id).unwrap().id = title.into();
            title.to_string()
        };
        let today = |s: &AppState| -> Vec<(String, Option<String>)> {
            let tabs = s.active_space().today.iter();
            tabs.map(|t| (t.id.clone(), t.tree_parent.clone()))
                .collect()
        };
        let row = |id: &str, parent: Option<&str>| (id.to_string(), parent.map(str::to_string));
        s.set_tree("b", true);
        open(&mut s, "b1", "b");
        open(&mut s, "b2", "b");
        // A tab in a tree grows it on.
        open(&mut s, "b1x", "b1");
        assert_eq!(
            today(&s),
            [
                row("a", None),
                row("b", None),
                row("b1", Some("b")),
                row("b1x", Some("b1")),
                row("b2", Some("b")),
                row("c", None),
            ]
        );
        // Turned off in its menu: its links go with the other new tabs.
        s.set_tree("b2", false);
        open(&mut s, "top", "b2");
        assert_eq!(today(&s)[0], row("top", None));
        // Below its tab, as Settings → Links says: beside it in its tree.
        s.settings.new_tab_place = crate::state::NewTabPlace::Below;
        open(&mut s, "b2x", "b2");
        assert_eq!(today(&s)[6], row("b2x", Some("b")));
        // Settings → Links: every Today tab grows one.
        s.settings.link_trees = true;
        open(&mut s, "c1", "c");
        assert_eq!(today(&s).last(), Some(&row("c1", Some("c"))));
        // A tab that goes: what grew from it moves up a level.
        s.archive_tab("b1");
        assert_eq!(
            today(&s)[3..5],
            [row("b1x", Some("b")), row("b2", Some("b"))]
        );
    }

    #[test]
    fn only_a_tab_with_a_branch_collapses() {
        let mut s = state();
        assert!(!s.set_collapsed("a", true));
        s.sidebar.spaces[0].today[1].tree_parent = Some("a".into());
        assert!(s.set_collapsed("a", true));
        assert!(s.find_tab("a").unwrap().1.collapsed);
        assert!(s.set_collapsed("a", false));
    }
}
