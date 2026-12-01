//! A small state for the tests of this module's parts.

use std::collections::HashMap;

use magnetite_core::{SidebarNode, TabItem};

use super::AppState;
use super::persist::default_sidebar;
use super::settings::Settings;

pub(crate) fn tab(id: &str) -> TabItem {
    TabItem {
        created_at: Some(1),
        last_active_at: Some(1),
        ..TabItem::new(id, format!("https://example.org/{id}"), id)
    }
}

/// Three Today tabs (`b` active) and a pinned one. Its files would go
/// to a folder of its own, which exists only once something is saved.
pub(crate) fn state() -> AppState {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = crate::files::test_dir(&format!("state-{n}"));
    let mut snap = default_sidebar();
    let sid = snap.spaces[0].id.clone();
    snap.spaces[0].today = vec![tab("a"), tab("b"), tab("c")];
    snap.spaces[0].pinned = vec![SidebarNode::Tab(TabItem {
        home_url: Some("https://example.org/p".into()),
        ..tab("p")
    })];
    AppState {
        sidebar: snap,
        active_space: sid.clone(),
        active_tab: HashMap::from([(sid, "b".to_string())]),
        runtime: HashMap::new(),
        content_to_tab: HashMap::new(),
        archive: vec![],
        closed_here: Vec::new(),
        history: super::History::load(&dir),
        splits: Vec::new(),
        peeks: HashMap::new(),
        web_panel: None,
        minis: Vec::new(),
        phones: Vec::new(),
        deleted_profiles: vec![],
        private_space: None,
        private_hidden: false,
        private_home: 1,
        private_alone: false,
        private_profiles: std::collections::BTreeSet::new(),
        pruned_private: Vec::new(),
        fresh_private: std::collections::BTreeSet::new(),
        sidebar_write_due: false,
        unsynced_spaces: std::collections::BTreeSet::new(),
        first_start: false,
        recent_tabs: Vec::new(),
        closed_folders: std::collections::HashSet::new(),
        switcher: None,
        synced_sidebar: None,
        synced_archive: None,
        device_tabs: Vec::new(),
        settings: Settings::default(),
        sidebar_visible: true,
        placement: None,
        window: 1,
        views: HashMap::new(),
        reopen: Vec::new(),
        accounts: crate::smart::Accounts::load(&dir),
        smart_status: HashMap::new(),
        downloads: crate::downloads::Downloads::default(),
        saver: super::persist::Saver::new(dir.join("state.json")),
        path: dir.join("state.json"),
    }
}
