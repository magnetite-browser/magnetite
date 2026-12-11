//! Sync as the app sees it: starting or joining a chain, each round, and
//! what its outcomes change.

use std::time::{Duration, Instant};

use magnetite_engine::Engine;

use crate::devices::{DEVICES, Me, RemoteTab};
use crate::lock;
use crate::state::{SyncSettings, now};
use crate::sync::{self, Job, Outcome, SyncClient};

use super::{MagnetiteApp, global};

/// The shortest time between two rounds run again because another device
/// wrote first.
const SYNC_AGAIN_EVERY: Duration = Duration::from_secs(10);

/// When a round was last run again because another device wrote first.
#[derive(Default)]
pub(super) struct SyncPace {
    again: Option<Instant>,
}

impl MagnetiteApp {
    pub(super) fn sync_client(&self) -> &SyncClient {
        self.sync.get_or_init(|| {
            let settings = self.with_state(|s| s.settings.sync.clone());
            SyncClient::start(
                self.data_dir.clone(),
                settings,
                std::sync::Arc::new(|outcome| {
                    if let Some(app) = global() {
                        app.on_sync_outcome(Engine::global(), outcome);
                    }
                }),
            )
        })
    }

    /// Start or join a sync chain with `job`. Refused while this device is
    /// in a chain or still connecting to one: either would replace the
    /// stored sync code.
    pub(super) fn sync_connect(&self, job: Job) -> Result<(), String> {
        use std::sync::atomic::Ordering;
        if self.sync_connecting.swap(true, Ordering::SeqCst) {
            return Err(magnetite_ui::t!("app.sync.still_connecting").into());
        }
        if sync::signed_in(&self.data_dir) {
            if self.with_state(|s| s.settings.sync.enabled) {
                self.sync_connecting.store(false, Ordering::SeqCst);
                return Err(magnetite_ui::t!("app.sync.in_a_chain").into());
            }
            // A sync code without sync being on (the state was started
            // fresh, or the app closed in the middle of joining): nothing
            // shows a way to leave that chain, so it is left now.
            self.sync_client().submit(Job::Leave);
            self.sync_connecting.store(true, Ordering::SeqCst);
        }
        self.with_state(|s| s.settings.sync.last_error = None);
        self.sync_client().submit(job);
        Ok(())
    }

    /// Push local data and pull remote changes, if sync is on.
    pub(super) fn sync_now(&self) {
        // A chain deletion the server did not confirm is tried again by the
        // sync thread when it starts; a device that left has no other
        // reason to start it.
        if sync::deletion_pending(&self.data_dir) {
            self.sync_client();
        }
        let job = self.with_state(|s| {
            if !s.settings.sync.enabled || !sync::signed_in(s.data_dir()) {
                return None;
            }
            let snapshot = s.sidebar_for_sync();
            if s.settings.sync.device_id.is_empty() {
                s.settings.sync.device_id = crate::state::new_id();
            }
            let me = Me {
                id: s.settings.sync.device_id.clone(),
                // The kind of device is all the others need to tell them apart.
                name: if cfg!(target_os = "macos") {
                    "Mac"
                } else {
                    "Linux PC"
                }
                .into(),
                taken: s.settings.sync.taken.clone(),
                applied: s.settings.sync.applied.clone(),
            };
            let archive = s.archive_for_sync();
            Some(Job::Sync {
                me,
                sidebar_unchanged: !s.sidebar_write_due
                    && s.synced_sidebar.as_ref() == Some(&snapshot),
                snapshot: Box::new(snapshot),
                settings: Box::new(s.settings.clone()),
                archive_unchanged: s.synced_archive.as_ref()
                    == Some(&magnetite_core::archive::keys(&archive)),
                archive,
            })
        });
        if let Some(job) = job {
            self.sync_client().submit(job);
        }
    }

    pub(super) fn on_sync_outcome(&self, engine: &Engine, outcome: Outcome) {
        // The answer to a start or join ends that attempt; the errors of a
        // round, or of an earlier chain's deletion, do not.
        if matches!(
            outcome,
            Outcome::Connected { .. } | Outcome::ConnectFailed(_)
        ) {
            self.sync_connecting
                .store(false, std::sync::atomic::Ordering::SeqCst);
        }
        match outcome {
            Outcome::Connected { server, created } => {
                self.with_state(|s| {
                    let sy = &mut s.settings.sync;
                    sy.enabled = true;
                    sy.server_url = server;
                    sy.versions.clear();
                    sy.last_error = None;
                    sy.started_here = created;
                    s.synced_sidebar = None;
                    s.synced_archive = None;
                });
                self.push_state(engine);
                self.sync_now();
            }
            Outcome::Pushed { versions, agreed } => {
                self.with_state(|s| {
                    for (name, v) in versions {
                        // A stored version never goes down (rollback protection).
                        let known = s.settings.sync.versions.entry(name).or_insert(0);
                        *known = (*known).max(v);
                    }
                    if let Some(agreed) = agreed {
                        s.synced_sidebar = Some(*agreed);
                        s.sidebar_write_due = false;
                    }
                    s.settings.sync.last_sync_at = Some(now());
                    s.settings.sync.last_error = None;
                });
                self.push_state(engine);
            }
            Outcome::Pulled {
                sidebar,
                settings,
                versions,
                agreed,
            } => {
                let (contents, write) = self.with_state(|s| {
                    // Before `sidebar_to_write`: a sidebar written while the
                    // settings arrived is what the chain holds now.
                    if let Some(agreed) = agreed {
                        s.synced_sidebar = Some(*agreed);
                    }
                    let contents = s.adopt_pull(sidebar, settings, versions);
                    (contents, s.sidebar_to_write())
                });
                for c in contents {
                    engine.close_content(c);
                }
                // Another device may have changed a shortcut's keys, or
                // settings the engine holds a copy of.
                self.apply_shortcut_keys(engine);
                let (toolbar, dock) =
                    self.with_state(|s| (s.settings.chrome_toolbar, s.settings.devtools_dock));
                engine.set_chrome_toolbar(toolbar || engine.config().chrome_toolbar);
                Self::apply_devtools_dock(engine, dock);
                // Shows what is open already; nothing new loads (`adopt_pull`).
                self.present(engine);
                self.push_state(engine);
                // What this device changed meanwhile was merged in: the
                // chain gets it now, not with the next round in minutes.
                if write {
                    self.sync_now();
                }
            }
            Outcome::Archive {
                pulled,
                agreed,
                version,
            } => {
                let write = self.with_state(|s| {
                    if let Some(v) = version {
                        // A stored version never goes down (rollback protection).
                        let known = s
                            .settings
                            .sync
                            .versions
                            .entry(sync::ARCHIVE.into())
                            .or_insert(0);
                        *known = (*known).max(v);
                    }
                    if let Some(agreed) = agreed {
                        s.synced_archive = Some(agreed);
                    }
                    // What was closed or brought back here meanwhile is
                    // merged in, and written right after.
                    let merged = pulled.is_some();
                    if let Some(remote) = pulled {
                        s.adopt_archive(*remote);
                    }
                    merged && s.archive_to_write()
                });
                self.push_state(engine);
                if write {
                    self.sync_now();
                }
            }
            // Read what the other device wrote, then write. Not without
            // end, should a server keep saying so.
            Outcome::Behind => {
                let again = {
                    let mut pace = lock(&self.sync_pace);
                    let again = (pace.again).is_none_or(|at| at.elapsed() >= SYNC_AGAIN_EVERY);
                    if again {
                        pace.again = Some(Instant::now());
                    }
                    again
                };
                if again {
                    self.sync_now();
                }
            }
            Outcome::Devices {
                tabs,
                sent,
                forgotten,
                edits,
                unlisted,
                version,
            } => {
                let (sent, closed, edited, noted) = self.with_state(|s| {
                    let sync = &mut s.settings.sync;
                    // A stored version never goes down (rollback protection).
                    let known = sync.versions.entry(DEVICES.into()).or_insert(0);
                    *known = (*known).max(version);
                    sync.taken.retain(|id| !forgotten.contains(id));
                    sync.applied.retain(|id| !unlisted.contains(id));
                    // Not those taken while this round was under way: with a
                    // click, or opened after an earlier round's answer.
                    let new = |t: &RemoteTab| !sync.taken.contains(&t.id);
                    let sent: Vec<_> = sent.into_iter().filter(new).collect();
                    s.device_tabs = tabs.into_iter().filter(new).collect();
                    // Phones' changes, each once (a round that ran before
                    // this device made one hands it over again).
                    let (mut closed, mut edited, mut noted) = (Vec::new(), false, false);
                    for edit in edits {
                        if s.settings.sync.applied.contains(&edit.id) {
                            continue;
                        }
                        s.settings.sync.applied.push(edit.id);
                        noted = true;
                        let made = s.apply_phone_edit(&edit.change);
                        edited |= made.changed;
                        closed.extend(made.closed);
                    }
                    (sent, closed, edited, noted)
                });
                for c in closed {
                    engine.close_content(c);
                }
                // Tabs sent here open by themselves, in the background. The
                // edits made go out as notes with the next round, the
                // changed sidebar with them.
                let any = !sent.is_empty() || noted;
                for tab in sent {
                    self.take_device_tab(engine, &tab, true);
                }
                if edited {
                    self.present(engine);
                    self.tell_settings_pages(engine);
                }
                self.push_state(engine);
                if any {
                    self.sync_now();
                }
            }
            Outcome::Error(msg) | Outcome::ConnectFailed(msg) => {
                self.with_state(|s| s.settings.sync.last_error = Some(msg));
                self.push_state(engine);
            }
            Outcome::Disconnected => {
                self.with_state(|s| {
                    s.settings.sync = SyncSettings::default();
                    s.synced_sidebar = None;
                    s.synced_archive = None;
                    s.device_tabs.clear();
                });
                self.push_state(engine);
            }
        }
    }

    /// Take the tab with `id` over from the device it is open on (a click
    /// on its row): it opens here in front, and its device closes it.
    pub(super) fn take_device_tab_by_id(&self, engine: &Engine, id: &str) {
        let tab = self.with_state(|s| {
            let at = s.device_tabs.iter().position(|t| t.id == id)?;
            Some(s.device_tabs.remove(at))
        });
        if let Some(tab) = tab {
            self.take_device_tab(engine, &tab, false);
            self.push_state(engine);
            self.sync_now();
        }
    }

    /// Take `tab` of another device over (`AppState::take_device_tab`). A
    /// clicked one comes to the front; one `sent` here stays behind the tab
    /// in front.
    fn take_device_tab(&self, engine: &Engine, tab: &RemoteTab, sent: bool) {
        let opened = self.with_state(|s| s.take_device_tab(tab, sent));
        if let Some((space, id)) = opened
            && !sent
        {
            if self.with_state(|s| s.active_space != space) {
                self.activate_space(engine, &space);
            }
            self.activate_tab(engine, &id);
        }
    }
}
