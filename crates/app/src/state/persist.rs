//! Loading the state at start and saving it: `state.json` in the data
//! directory, and what a first start begins with.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError};

use magnetite_core::split::SplitNode;
use magnetite_core::{Id, Profile, SidebarSnapshot, Space};
use serde::{Deserialize, Serialize};

use super::folders::smart_key;
use super::import::fresh_import;
use super::settings::{AdblockSettings, Settings};
use super::{AppState, ArcImport, ArchivedTab, TabRuntime, new_id, now};

#[derive(Serialize, Deserialize)]
pub(super) struct Persisted {
    sidebar: SidebarSnapshot,
    active_space: Id,
    #[serde(default)]
    active_tab: HashMap<Id, Id>,
    #[serde(default)]
    archive: Vec<ArchivedTab>,
    /// `AppState::closed_here`. Missing in a file from before the archive
    /// synced, whose archive this device closed all of.
    #[serde(default)]
    closed_here: Option<Vec<magnetite_core::archive::Key>>,
    #[serde(default)]
    favicons: HashMap<Id, String>,
    #[serde(default, deserialize_with = "splits_compat")]
    splits: Vec<SplitNode<Id>>,
    #[serde(default)]
    settings: Settings,
    #[serde(default)]
    downloads: Vec<crate::downloads::Download>,
    #[serde(default)]
    deleted_profiles: Vec<Id>,
    #[serde(default)]
    unsynced_spaces: BTreeSet<Id>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    unsynced_favorites: BTreeSet<Id>,
    /// `AppState::synced_sidebar`, as it may be saved (`lasting_copy`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    synced_sidebar: Option<SidebarSnapshot>,
    /// `AppState::sidebar_write_due`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    sidebar_write_due: bool,
    /// `AppState::synced_archive`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    synced_archive: Option<Vec<magnetite_core::archive::Key>>,
    /// Where the window was that `active_space` and `active_tab` are of.
    #[serde(default)]
    placement: Option<magnetite_engine::WindowPlacement>,
    /// The windows besides the one `active_space` and `active_tab` are of.
    #[serde(default)]
    windows: Vec<super::windows::SavedWindow>,
    /// `AppState::pages_dark`, so the window starts in the colours it
    /// had. Missing before light colours existed: dark.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pages_dark: Option<bool>,
}

/// Reads saved splits in the current shape (a list) and the earlier one
/// (one split per space id), so an update never drops the saved sidebar.
pub(super) fn splits_compat<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Vec<SplitNode<Id>>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Saved {
        List(Vec<SplitNode<Id>>),
        PerSpace(HashMap<Id, SplitNode<Id>>),
    }
    Ok(match Saved::deserialize(d)? {
        Saved::List(list) => list,
        Saved::PerSpace(map) => map.into_values().collect(),
    })
}

pub(super) fn import_arc() -> Option<SidebarSnapshot> {
    // Tests never read the owner's real Arc data.
    if cfg!(test) {
        return None;
    }
    let path = magnetite_importer::default_sidebar_path()?;
    let snap = magnetite_importer::import_file(&path).ok()?;
    (!snap.spaces.is_empty()).then(|| fresh_import(snap))
}

/// The sidebar of a new installation: the default profile and one space.
pub(super) fn default_sidebar() -> SidebarSnapshot {
    let mut snap = SidebarSnapshot::new();
    snap.profiles.push(Profile {
        id: "default".into(),
        // Never shown: the UI names the default profile in the language it runs in.
        name: magnetite_ui::t!("spaces.profile_name.main").into(),
        is_default: true,
        ephemeral: false,
        isolated: false,
        color: None,
        other: magnetite_core::Other::new(),
    });
    snap.spaces.push(Space {
        id: new_id(),
        title: magnetite_ui::t!("app.names.first_space").into(),
        icon: Some("🏠".into()),
        icon_image: None,
        accent: Some(magnetite_core::Color {
            red: 0.45,
            green: 0.55,
            blue: 1.0,
        }),
        profile_id: "default".into(),
        shortcut: None,
        auto_archive_hours: None,
        pinned: vec![],
        // No tab: a new installation contacts no site before the user
        // opens one.
        today: vec![],
        bookmarks: Vec::new(),
        other: magnetite_core::Other::new(),
    });
    snap
}

impl AppState {
    pub fn load_or_default(data_dir: &Path, import: ArcImport) -> Self {
        let path = data_dir.join("state.json");
        // No file at all; one that could not be read is no first start.
        let first_start = !path.exists();
        let persisted = Self::read(&path);
        let deleted_profiles = persisted
            .as_ref()
            .map(|p| p.deleted_profiles.clone())
            .unwrap_or_default();
        let unsynced_spaces = persisted
            .as_ref()
            .map(|p| p.unsynced_spaces.clone())
            .unwrap_or_default();
        let unsynced_favorites = persisted
            .as_ref()
            .map(|p| p.unsynced_favorites.clone())
            .unwrap_or_default();
        let windows = persisted
            .as_ref()
            .map(|p| p.windows.clone())
            .unwrap_or_default();
        let placement = persisted.as_ref().and_then(|p| p.placement);
        let pages_dark = persisted
            .as_ref()
            .and_then(|p| p.pages_dark)
            .unwrap_or(true);
        // Only while the device syncs: a chain joined later is another one.
        let synced_sidebar = persisted
            .as_ref()
            .filter(|p| p.settings.sync.enabled)
            .and_then(|p| p.synced_sidebar.clone());
        let synced_archive = persisted
            .as_ref()
            .filter(|p| p.settings.sync.enabled)
            .and_then(|p| p.synced_archive.clone());
        let sidebar_write_due =
            (persisted.as_ref()).is_some_and(|p| p.settings.sync.enabled && p.sidebar_write_due);
        let closed_here = (persisted.as_ref())
            .map(|p| {
                p.closed_here.clone().unwrap_or_else(|| {
                    let from = p
                        .archive
                        .len()
                        .saturating_sub(super::tabs::CLOSED_HERE_KEPT);
                    p.archive[from..].iter().map(ArchivedTab::key).collect()
                })
            })
            .unwrap_or_default();
        // `--import-arc`: Arc's sidebar takes the place of the saved one. The
        // archive, settings and downloads stay, and without a sidebar file
        // of Arc nothing changes.
        let replacement = (import == ArcImport::Now)
            .then(import_arc)
            .flatten()
            .filter(|sidebar| !sidebar.spaces.is_empty());
        let replaced = replacement.is_some() && persisted.is_some();
        // An imported sidebar starts in one window.
        let windows = if replacement.is_some() {
            Vec::new()
        } else {
            windows
        };
        let (sidebar, active_space, active_tab, archive, favicons, splits, settings, downloads) =
            match (persisted, replacement) {
                (Some(p), Some(sidebar)) => {
                    let space = sidebar.spaces[0].id.clone();
                    (
                        sidebar,
                        space,
                        HashMap::new(),
                        p.archive,
                        HashMap::new(),
                        Vec::new(),
                        p.settings.sanitised().with_current_defaults(),
                        p.downloads,
                    )
                }
                (Some(p), None) => (
                    p.sidebar,
                    p.active_space,
                    p.active_tab,
                    p.archive,
                    p.favicons,
                    p.splits,
                    p.settings.sanitised().with_current_defaults(),
                    p.downloads,
                ),
                // Nothing saved: a plain sidebar. Nothing is read from
                // another browser unless the user asks for it (the welcome
                // page, Settings, `--import-arc`).
                (None, replacement) => {
                    let sidebar = replacement.unwrap_or_else(default_sidebar);
                    let space = sidebar.spaces[0].id.clone();
                    (
                        sidebar,
                        space,
                        HashMap::new(),
                        Vec::new(),
                        HashMap::new(),
                        Vec::new(),
                        // A new installation blocks ads; a state file that
                        // could not be read turns nothing on by itself.
                        Settings {
                            adblock: if first_start {
                                AdblockSettings::recommended()
                            } else {
                                AdblockSettings::default()
                            },
                            ..Settings::default()
                        },
                        Vec::new(),
                    )
                }
            };
        let mut runtime = HashMap::new();
        for (tab, icon) in favicons {
            runtime.insert(
                tab,
                TabRuntime {
                    favicon: Some(icon),
                    ..Default::default()
                },
            );
        }
        let mut state = Self {
            sidebar,
            active_space,
            active_tab,
            runtime,
            content_to_tab: HashMap::new(),
            archive,
            closed_here,
            closed_together: Vec::new(),
            closing_together: None,
            history: super::History::load(data_dir),
            splits,
            peeks: HashMap::new(),
            web_panel: None,
            minis: Vec::new(),
            phones: Vec::new(),
            settings,
            sidebar_visible: true,
            fullscreen: false,
            placement,
            window: 1,
            views: HashMap::new(),
            reopen: windows,
            accounts: crate::smart::Accounts::load(data_dir),
            smart_status: HashMap::new(),
            downloads: crate::downloads::Downloads::restore(downloads),
            deleted_profiles,
            private_space: None,
            private_hidden: false,
            private_home: 1,
            private_alone: false,
            private_profiles: BTreeSet::new(),
            pruned_private: Vec::new(),
            fresh_private: BTreeSet::new(),
            sidebar_write_due,
            unsynced_spaces,
            unsynced_favorites,
            first_start,
            pages_dark,
            recent_tabs: Vec::new(),
            closed_folders: std::collections::HashSet::new(),
            switcher: None,
            synced_sidebar,
            synced_archive,
            device_tabs: Vec::new(),
            saver: Saver::new(path.clone()),
            path,
        };
        // Titles saved before unread counts were kept apart still carry one.
        magnetite_core::unread::strip_counts(&mut state.sidebar);
        for archived in &mut state.archive {
            magnetite_core::unread::strip_count(&mut archived.tab);
        }
        // Only a space that exists can be kept on this device, or one
        // deleted whose tabs are still in the archive (`delete_space`).
        let (spaces, archive) = (&state.sidebar.spaces, &state.archive);
        state.unsynced_spaces.retain(|id| {
            spaces.iter().any(|sp| &sp.id == id) || archive.iter().any(|a| &a.space_id == id)
        });
        // So for a favorite: one there, or one removed that is in the
        // archive (`remove_favorite`).
        let favorites = &state.sidebar.favorites;
        state.unsynced_favorites.retain(|id| {
            favorites.iter().any(|f| &f.tab.id == id) || archive.iter().any(|a| &a.tab.id == id)
        });
        if !state
            .sidebar
            .spaces
            .iter()
            .any(|s| s.id == state.active_space)
        {
            state.active_space.clone_from(&state.sidebar.spaces[0].id);
        }
        // Folders from before smart_allowed existed were all made here.
        if state.settings.smart_allowed.is_none() {
            let keys = state
                .smart_folders()
                .iter()
                .map(|(id, sf)| smart_key(id, sf))
                .collect();
            state.settings.smart_allowed = Some(keys);
        }
        state.normalise_favorites();
        // Private tabs were not saved: what grew from them is at the top level.
        state.tidy_trees();
        state.move_spaces_out_of_private_profiles();
        // A private profile whose tabs were not saved has nothing left, and
        // one an earlier version kept after its favorite was removed neither.
        state.prune_private_profiles();
        // An isolated tab's profile whose tab was not saved, or that nothing
        // uses any more: gone, a kept one's folder at this start.
        state.prune_isolated_profiles();
        state.keep_space_keys();
        // A tab that was not saved (a private one) cannot be a space's
        // active tab at the next start.
        let gone: Vec<Id> = (state.active_tab.values())
            .filter(|tab| state.find_tab(tab).is_none())
            .cloned()
            .collect();
        state.active_tab.retain(|_, tab| !gone.contains(tab));
        state.check_saved_windows();
        if replaced {
            // The smart folders of a sidebar imported here may fetch here.
            for (id, _) in state.smart_folders() {
                state.allow_smart(&id);
            }
        }
        state
    }

    /// The saved state, if there is a usable one. A file that is there but
    /// cannot be used (unreadable, not text, damaged, or without spaces, which
    /// cannot be shown) is moved aside: starting fresh would overwrite it on
    /// the next save.
    /// The language chosen in Settings (`Settings::language`), read from
    /// `state.json` before the rest: names made at start are in it.
    pub fn saved_language(data_dir: &Path) -> Option<String> {
        #[derive(serde::Deserialize)]
        struct Saved {
            settings: SavedSettings,
        }
        #[derive(serde::Deserialize)]
        struct SavedSettings {
            language: Option<String>,
        }
        let text = std::fs::read(data_dir.join("state.json")).ok()?;
        serde_json::from_slice::<Saved>(&text)
            .ok()?
            .settings
            .language
    }

    pub(super) fn read(path: &Path) -> Option<Persisted> {
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
            Err(e) => return Self::keep_aside(path, &e.to_string()),
        };
        // Saved before the rename from Forge: its own pages were forge://.
        let text = String::from_utf8_lossy(&bytes).replace("\"forge://", "\"magnetite://");
        match serde_json::from_str::<Persisted>(&text) {
            Ok(p) if p.sidebar.spaces.is_empty() => Self::keep_aside(path, "it has no spaces"),
            Ok(p) => Some(p),
            Err(e) => Self::keep_aside(path, &e.to_string()),
        }
    }

    fn keep_aside(path: &Path, why: &str) -> Option<Persisted> {
        let aside = path.with_extension(format!("json.unreadable-{}", now()));
        eprintln!(
            "magnetite: cannot use {} ({why}); kept as {}",
            path.display(),
            aside.display()
        );
        std::fs::rename(path, aside).ok();
        None
    }

    /// Save the state now. For changes that must not be lost and for the
    /// last save before the app ends; everything else uses `persist_later`.
    pub fn persist(&self) {
        if let Some(bytes) = self.saved_form().bytes() {
            self.saver.write_now(&bytes);
        }
    }

    /// Save the state as it is now on the saver's own thread: writing it
    /// waits for the disk, which the caller's thread must not do for every
    /// change a page reports. Only the copy is made here.
    pub fn persist_later(&self) {
        self.saver.write_later(self.saved_form());
    }

    /// What `state.json` holds for the state as it is now.
    pub(super) fn saved_form(&self) -> Persisted {
        let sidebar = self.lasting_sidebar();
        // Only of the tabs that are saved: a private tab's icon would tell
        // which site it had open. A `data:` icon is a private page's own
        // (`cache_favicon`): a saved pinned tab of a private profile keeps
        // its home page only.
        let saved: HashSet<&Id> = sidebar.all_tabs().map(|t| &t.id).collect();
        let favicons = self
            .runtime
            .iter()
            .filter(|(id, _)| saved.contains(id))
            .filter_map(|(id, r)| r.favicon.clone().map(|f| (id.clone(), f)))
            .filter(|(_, f)| !f.starts_with("data:"))
            .collect();
        let (first, windows) = self.lasting_windows();
        Persisted {
            sidebar,
            active_space: first.active_space,
            active_tab: first.active_tab,
            placement: first.placement,
            archive: self.archive.clone(),
            closed_here: Some(self.closed_here.clone()),
            favicons,
            splits: self.splits.clone(),
            settings: self.settings.clone(),
            downloads: self.downloads.lasting(),
            deleted_profiles: self.deleted_profiles.clone(),
            unsynced_spaces: self.unsynced_spaces.clone(),
            unsynced_favorites: self.unsynced_favorites.clone(),
            synced_sidebar: self.synced_sidebar.as_ref().map(|s| self.lasting_copy(s)),
            sidebar_write_due: self.sidebar_write_due,
            synced_archive: self.synced_archive.clone(),
            windows,
            pages_dark: Some(self.pages_dark),
        }
    }
}

impl Persisted {
    /// The file's content.
    fn bytes(&self) -> Option<Vec<u8>> {
        serde_json::to_vec_pretty(self)
            .inspect_err(|e| eprintln!("magnetite: cannot save state: {e}"))
            .ok()
    }
}

/// Writes `state.json`, at once or on a thread of its own. Each state handed
/// over gets a number in the order it was taken, and the file never goes
/// back to an older one: a save made at once passes the one still waiting.
pub(super) struct Saver {
    file: Arc<StateFile>,
    taken: AtomicU64,
    /// What the writing thread takes its work from; the thread starts with
    /// the first use and ends when the saver is dropped.
    later: OnceLock<Arc<Waiting>>,
}

struct StateFile {
    path: PathBuf,
    /// The number of the newest state written. Held while writing.
    written: Mutex<u64>,
}

/// The one state waiting for the writing thread. A newer one takes its
/// place, so a slow disk never makes them pile up.
#[derive(Default)]
struct Waiting {
    slot: Mutex<Slot>,
    changed: Condvar,
}

#[derive(Default)]
struct Slot {
    state: Option<(u64, Persisted)>,
    /// The saver is gone: write what waits, then end.
    closed: bool,
}

impl StateFile {
    fn write(&self, number: u64, bytes: &[u8]) {
        let mut written = crate::lock(&self.written);
        if number <= *written {
            return;
        }
        let write = || -> std::io::Result<()> {
            if let Some(dir) = self.path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            crate::files::write_private(&self.path, bytes)
        };
        match write() {
            Ok(()) => *written = number,
            Err(e) => eprintln!("magnetite: cannot save state: {e}"),
        }
    }

    /// The writing thread: turns each waiting state into the file's content
    /// and writes it, until the saver is dropped.
    fn write_waiting(&self, waiting: &Waiting) {
        loop {
            let (number, state) = {
                let mut slot = crate::lock(&waiting.slot);
                loop {
                    if let Some(state) = slot.state.take() {
                        break state;
                    }
                    if slot.closed {
                        return;
                    }
                    slot = (waiting.changed.wait(slot)).unwrap_or_else(PoisonError::into_inner);
                }
            };
            if let Some(bytes) = state.bytes() {
                self.write(number, &bytes);
            }
        }
    }
}

impl Saver {
    pub(super) fn new(path: PathBuf) -> Self {
        Self {
            file: Arc::new(StateFile {
                path,
                written: Mutex::new(0),
            }),
            taken: AtomicU64::new(0),
            later: OnceLock::new(),
        }
    }

    fn next_number(&self) -> u64 {
        self.taken.fetch_add(1, Ordering::Relaxed) + 1
    }

    fn write_now(&self, bytes: &[u8]) {
        self.file.write(self.next_number(), bytes);
    }

    fn write_later(&self, state: Persisted) {
        let waiting = self.later.get_or_init(|| {
            let waiting = Arc::new(Waiting::default());
            let (file, theirs) = (self.file.clone(), waiting.clone());
            std::thread::spawn(move || file.write_waiting(&theirs));
            waiting
        });
        crate::lock(&waiting.slot).state = Some((self.next_number(), state));
        waiting.changed.notify_one();
    }
}

impl Drop for Saver {
    fn drop(&mut self) {
        if let Some(waiting) = self.later.get() {
            crate::lock(&waiting.slot).closed = true;
            waiting.changed.notify_one();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::testing::{state, tab};
    use crate::state::windows::SavedWindow;
    use magnetite_engine::WindowPlacement;

    #[test]
    fn a_saved_sidebar_without_spaces_starts_fresh() {
        let dir = crate::files::test_dir("empty-sidebar");
        std::fs::create_dir_all(&dir).unwrap();
        let mut snap = serde_json::to_value(default_sidebar()).unwrap();
        snap["spaces"] = serde_json::json!([]);
        let saved = serde_json::json!({ "sidebar": snap, "active_space": "gone" });
        std::fs::write(dir.join("state.json"), saved.to_string()).unwrap();
        let s = AppState::load_or_default(&dir, ArcImport::Never);
        assert_ne!(s.sidebar.spaces, vec![]);
        assert_eq!(s.active_space, s.sidebar.spaces[0].id);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unreadable_state_file_is_kept_aside_not_overwritten() {
        let dir = crate::files::test_dir("unreadable");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("state.json"), r#"{"sidebar": null}"#).unwrap();
        let s = AppState::load_or_default(&dir, ArcImport::Never);
        assert!(!s.sidebar.spaces.is_empty(), "starts fresh");
        let aside: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter(|n| n.starts_with("state.json.unreadable-"))
            .collect();
        assert_eq!(aside.len(), 1, "{aside:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saved_splits_load_from_the_list_and_the_earlier_per_space_shape() {
        let split = r#"{"kind":"split","axis":"row","children":[{"kind":"pane","id":"a"},{"kind":"pane","id":"b"}],"sizes":[0.5,0.5]}"#;
        let snap = serde_json::to_string(&state().sidebar).unwrap();
        for saved in [format!("[{split}]"), format!(r#"{{"space-1":{split}}}"#)] {
            let json = format!(r#"{{"sidebar":{snap},"active_space":"x","splits":{saved}}}"#);
            let p: Persisted = serde_json::from_str(&json).unwrap();
            assert_eq!(p.splits.len(), 1);
            assert_eq!(p.splits[0].ids(), vec!["a", "b"]);
        }
    }

    #[test]
    fn a_state_file_that_cannot_be_used_is_kept_aside() {
        for (name, content) in [
            ("not-text", &[0xff_u8, 0xfe, 0x00][..]),
            (
                "no-spaces",
                br#"{"sidebar":{"format":"magnetite-sidebar","version":1,"spaces":[]},"active_space":"x"}"#,
            ),
        ] {
            let dir = crate::files::test_dir(&format!("aside-{name}"));
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("state.json"), content).unwrap();
            let s = AppState::load_or_default(&dir, ArcImport::Never);
            assert!(!s.sidebar.spaces.is_empty(), "{name}: starts fresh");
            let kept = std::fs::read_dir(&dir)
                .unwrap()
                .filter_map(Result::ok)
                .filter(|e| {
                    let file = e.file_name();
                    file.to_string_lossy().starts_with("state.json.unreadable-")
                })
                .count();
            assert_eq!(kept, 1, "{name}: the old file is still there");
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn loaded_state_is_checked_like_any_other() {
        let mut s = state();
        s.settings.auto_archive_hours = 0;
        // A private Today tab in front: it is not saved.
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
        s.deleted_profiles.push("old".into());
        // Kept on this device: the space that exists, and one deleted whose
        // tabs are in the archive, not one that is gone altogether.
        let space = s.active_space.clone();
        s.unsynced_spaces = [space.clone(), "gone".into(), "deleted".into()].into();
        // So for favorites: one there, and one removed that is in the archive.
        s.sidebar.favorites.push(magnetite_core::Favorite {
            profile_id: s.default_profile_id(),
            tab: tab("fav"),
        });
        s.unsynced_favorites = ["fav".into(), "x".into(), "gone".into()].into();
        s.archive.push(ArchivedTab {
            tab: tab("x"),
            space_id: "deleted".into(),
            archived_at: 1,
            other: magnetite_core::Other::new(),
        });
        s.persist();
        let dir = s.data_dir().to_path_buf();
        let loaded = AppState::load_or_default(&dir, ArcImport::Never);
        assert_eq!(loaded.settings.auto_archive_hours, 1);
        assert_eq!(
            loaded.active_tab_id(),
            None,
            "the unsaved tab is not active"
        );
        // The private profile of that tab is not saved, like the tab.
        assert_eq!(loaded.deleted_profiles, ["old"]);
        assert!(!loaded.sidebar.profiles.iter().any(|p| p.id == "secret"));
        assert_eq!(loaded.unsynced_spaces, [space, "deleted".into()].into());
        assert_eq!(loaded.unsynced_favorites, ["fav".into(), "x".into()].into());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_due_write_survives_a_restart() {
        let mut s = state();
        s.settings.sync.enabled = true;
        s.synced_sidebar = Some(s.sidebar_for_sync());
        s.sidebar_write_due = true;
        s.persist();
        let dir = s.data_dir().to_path_buf();
        let loaded = AppState::load_or_default(&dir, ArcImport::Never);
        assert!(loaded.sidebar_write_due && loaded.sidebar_to_write());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn what_was_agreed_with_the_chain_is_saved_while_the_device_syncs() {
        let mut s = state();
        let agreed = s.sidebar_for_sync();
        s.synced_sidebar = Some(agreed.clone());
        // A change made before the app quits is still one after it starts.
        s.sidebar.spaces[0].today.retain(|t| t.id != "c");
        s.settings.sync.enabled = true;
        s.persist();
        let dir = s.data_dir().to_path_buf();
        let loaded = AppState::load_or_default(&dir, ArcImport::Never);
        assert_eq!(loaded.synced_sidebar, Some(agreed));
        assert!(loaded.sidebar_to_write());
        // Not of a chain the device left: the next one is another.
        s.settings.sync.enabled = false;
        s.persist();
        let loaded = AppState::load_or_default(&dir, ArcImport::Never);
        assert_eq!(loaded.synced_sidebar, None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_agreed_copy_keeps_a_private_profiles_browsing_off_disk() {
        use crate::state::testing::tab;
        use magnetite_core::{SidebarNode, TabItem};
        let mut s = state();
        s.settings.sync.enabled = true;
        // Private here, lasting on the device the copy came from.
        s.sidebar.profiles.push(Profile {
            id: "secret".into(),
            name: "Secret".into(),
            is_default: false,
            ephemeral: true,
            isolated: false,
            color: None,
            other: magnetite_core::Other::new(),
        });
        let mut agreed = s.sidebar_for_sync();
        // The other device lists it: its tabs run in it.
        let secret = s.sidebar.profiles.iter().find(|p| p.id == "secret");
        agreed.profiles.push(secret.unwrap().clone());
        let space = &mut agreed.spaces[0];
        space.today.push(TabItem {
            profile_id: Some("secret".into()),
            ..tab("theirs")
        });
        let SidebarNode::Tab(pinned) = &mut space.pinned[0] else {
            panic!("a pinned tab")
        };
        pinned.profile_id = Some("secret".into());
        pinned.url = "https://example.org/went".into();
        // A private favorite an earlier version sent, in a profile named
        // after its site.
        let favorite = Profile {
            id: "fav".into(),
            name: "fav.example (private)".into(),
            ..s.sidebar.profiles.last().unwrap().clone()
        };
        s.sidebar.profiles.push(favorite.clone());
        agreed.profiles.push(favorite);
        agreed.favorites.push(magnetite_core::Favorite {
            profile_id: "fav".into(),
            tab: TabItem::new("f", "https://fav.example/", "f"),
        });
        s.synced_sidebar = Some(agreed.clone());
        s.persist();
        let dir = s.data_dir().to_path_buf();
        let saved = std::fs::read_to_string(dir.join("state.json")).unwrap();
        assert!(
            !saved.contains("example.org/theirs"),
            "no private Today tab"
        );
        assert!(!saved.contains("example.org/went"), "a pinned one at home");
        assert!(
            !saved.contains("fav.example"),
            "no private favorite or its profile"
        );
        let saved: serde_json::Value = serde_json::from_str(&saved).unwrap();
        let agreed_profiles = saved["synced_sidebar"]["profiles"].as_array().unwrap();
        assert!(
            agreed_profiles.iter().any(|p| p["id"] == "secret"),
            "the profile the agreed copy's tabs run in stays"
        );
        // What this device and the chain agree on stays as it was.
        assert_eq!(s.synced_sidebar, Some(agreed));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_first_start_takes_nothing_from_another_browser() {
        let s = state();
        let dir = s.data_dir().to_path_buf();
        // Nothing saved yet: the first start, with a plain sidebar.
        let fresh = AppState::load_or_default(&dir, ArcImport::Ask);
        assert!(fresh.first_start);
        // It blocks ads from the start, with the recommended lists.
        assert_eq!(fresh.settings.adblock, AdblockSettings::recommended());
        let titles: Vec<&str> = fresh
            .sidebar
            .spaces
            .iter()
            .map(|sp| sp.title.as_str())
            .collect();
        assert_eq!(titles, ["Personal"]);
        assert_eq!(fresh.sidebar.all_tabs().count(), 0, "and it opens no site");
        fresh.persist();
        assert!(!AppState::load_or_default(&dir, ArcImport::Ask).first_start);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn persist_roundtrip() {
        let mut s = state();
        s.settings.auto_archive_hours = 24;
        s.persist();
        let dir = s.data_dir().to_path_buf();
        let loaded = AppState::load_or_default(&dir, ArcImport::Never);
        assert_eq!(loaded.settings.auto_archive_hours, 24);
        assert_eq!(loaded.sidebar, s.sidebar);
        assert_eq!(loaded.active_tab_id(), Some("b"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn windows_open_again_after_a_restart_where_they_were_showing_what_they_showed() {
        let placed = |x, maximized| WindowPlacement {
            x,
            y: 40,
            width: 1100,
            height: 750,
            maximized,
        };
        let mut s = state();
        let space = s.active_space.clone();
        s.placement = Some(placed(10, true));
        s.open_window(2);
        s.active_tab.insert(space, "a".into());
        s.placement = Some(placed(300, false));
        // Back in the first window, which is the one the next start begins with.
        s.enter(1);
        s.persist();
        let dir = s.data_dir().to_path_buf();
        let mut loaded = AppState::load_or_default(&dir, ArcImport::Never);
        assert_eq!(loaded.active_tab_id(), Some("b"));
        assert_eq!(loaded.placement, Some(placed(10, true)));
        let saved = std::mem::take(&mut loaded.reopen);
        assert_eq!(saved.len(), 1);
        loaded.reopen_window(2, saved[0].clone());
        assert_eq!(loaded.window, 2);
        assert_eq!(loaded.active_tab_id(), Some("a"));
        assert_eq!(loaded.placement, Some(placed(300, false)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_saved_window_keeps_only_the_space_and_tabs_that_still_exist() {
        let mut s = state();
        let space = s.active_space.clone();
        s.reopen.push(SavedWindow {
            active_space: "gone".into(),
            active_tab: HashMap::from([(space.clone(), "gone".into()), ("x".into(), "a".into())]),
            placement: None,
        });
        s.persist();
        let dir = s.data_dir().to_path_buf();
        let loaded = AppState::load_or_default(&dir, ArcImport::Never);
        assert_eq!(
            loaded.reopen,
            vec![SavedWindow {
                active_space: space,
                active_tab: HashMap::from([("x".into(), "a".into())]),
                placement: None,
            }]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saved_windows_not_opened_again_yet_stay_in_the_next_save() {
        let mut s = state();
        let space = s.active_space.clone();
        let waiting = SavedWindow {
            active_space: space.clone(),
            active_tab: HashMap::from([(space.clone(), "c".into())]),
            placement: None,
        };
        s.reopen.push(waiting.clone());
        s.open_window(2);
        s.persist();
        let dir = s.data_dir().to_path_buf();
        let loaded = AppState::load_or_default(&dir, ArcImport::Never);
        let open = SavedWindow {
            active_space: space.clone(),
            active_tab: HashMap::from([(space, "b".into())]),
            placement: None,
        };
        // The first window, open but not current, and the one still waiting.
        assert_eq!(loaded.reopen, vec![open, waiting]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_state_file_from_before_windows_loads_with_one_window() {
        let s = state();
        let dir = s.data_dir().to_path_buf();
        std::fs::create_dir_all(&dir).unwrap();
        let saved = serde_json::json!({
            "sidebar": s.sidebar,
            "active_space": s.active_space,
            "active_tab": s.active_tab,
        });
        std::fs::write(dir.join("state.json"), saved.to_string()).unwrap();
        let loaded = AppState::load_or_default(&dir, ArcImport::Never);
        assert_eq!(loaded.sidebar, s.sidebar, "not kept aside");
        assert_eq!(loaded.active_tab_id(), Some("b"));
        assert_eq!(loaded.reopen, vec![]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_saved_tab_keeps_its_site_icon_but_never_a_data_url_one() {
        let mut s = state();
        let icon = |url: &str| TabRuntime {
            favicon: Some(url.into()),
            ..Default::default()
        };
        s.runtime
            .insert("p".into(), icon("https://example.org/favicon.ico"));
        // What a private page's icon is: the picture itself, in memory only.
        s.runtime
            .insert("a".into(), icon("data:image/png;base64,iVBORw0KGgo="));
        let saved = s.saved_form();
        assert_eq!(
            saved.favicons,
            HashMap::from([("p".into(), "https://example.org/favicon.ico".into())])
        );
    }

    #[test]
    fn a_save_on_the_other_thread_never_replaces_a_newer_one() {
        let mut s = state();
        let file = s.data_dir().join("state.json");
        let saved_hours = || {
            let saved: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
            saved["settings"]["auto_archive_hours"].as_u64().unwrap()
        };
        // Held up as if the disk were busy: the first state waits.
        let busy = crate::lock(&s.saver.file.written);
        s.settings.auto_archive_hours = 1;
        s.persist_later();
        s.settings.auto_archive_hours = 2;
        let (number, newer) = (s.saver.next_number(), s.saved_form().bytes().unwrap());
        drop(busy);
        s.saver.file.write(number, &newer);
        // Whichever of the two got to the file first, the newer one stays.
        assert_eq!(saved_hours(), 2);
        let dir = s.data_dir().to_path_buf();
        drop(s);
        assert_eq!(saved_hours(), 2);
        let _ = std::fs::remove_dir_all(dir);
    }
}
