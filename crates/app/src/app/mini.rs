//! Mini windows: a page in a small window of its own, outside the sidebar,
//! for links from other apps and the quick search, and what becomes of it.

use magnetite_engine::{ContentId, Engine, Shortcut};

use crate::state::{Peek, TabRuntime};
use crate::url_policy;

use super::{LinkVariant, MagnetiteApp};

impl MagnetiteApp {
    /// Open `url` (from `source`) in a new mini window: in `context` when
    /// there is one (the opener's, or a favorite's own profile for a link
    /// from another app), else in the profile of `space`, the one
    /// a rule names for its site, which "Open in" then keeps it in, else in
    /// the active space's profile, as a peek would.
    pub(super) fn open_mini(
        &self,
        engine: &Engine,
        url: &str,
        source: url_policy::Source,
        context: Option<&str>,
        space: Option<&str>,
    ) {
        if !url_policy::allowed(url, source) {
            return;
        }
        let (profile, engine_profile) = self.with_state(|s| {
            let profile = (context.and_then(|c| s.profile_for_context(c)))
                .or_else(|| s.space(space?).map(|sp| sp.profile_id.clone()))
                .unwrap_or_else(|| s.active_space().profile_id.clone());
            let engine_profile = s.context(Some(&profile));
            (profile, engine_profile)
        });
        let c = engine.create_mini(url, engine_profile.as_ref(), space);
        self.with_state(|s| {
            s.minis.push(Peek {
                content: c,
                url: url.to_string(),
                title: url.to_string(),
                runtime: TabRuntime {
                    content: Some(c),
                    loaded: true,
                    loading: true,
                    ..TabRuntime::default()
                },
                profile,
                space: space.map(str::to_owned),
            });
        });
        // The window's row learns which profile to name (`mini_profiles`).
        self.push_state(engine);
    }

    /// Whether page window `id` is a mini window's.
    pub(super) fn is_mini(&self, id: ContentId) -> bool {
        self.with_state(|s| s.minis.iter().any(|m| m.content == id))
    }

    /// Close mini window `id`: its page is dropped, nothing is archived, and
    /// an isolated profile it ran in goes with it (`push_state`).
    pub(super) fn close_mini(&self, engine: &Engine, id: ContentId) {
        self.with_state(|s| s.minis.retain(|m| m.content != id));
        engine.close_content(id);
        self.push_state(engine);
    }

    /// "Open in": mini window `id`'s page becomes a Today tab of `space`
    /// (when `None`, the one it opened for, else the active space:
    /// `keep_mini`), reusing its window where the engine
    /// can (`can_adopt_minis`; elsewhere the window closes and the tab loads
    /// its page again), and the main window comes to the front with it.
    /// A `blob:` page, which may not load again, then stays where it is.
    pub(super) fn mini_to_tab(&self, engine: &Engine, id: ContentId, space: Option<&str>) {
        let reload_fails = self.with_state(|s| {
            (s.minis.iter()).any(|m| m.content == id && m.url.starts_with("blob:"))
        });
        if reload_fails && !engine.can_adopt_minis() {
            return;
        }
        let tab = self.with_state(|s| s.keep_mini(id, space));
        let Some(tab) = tab else {
            return;
        };
        let adopt = engine.can_adopt_minis();
        if adopt {
            engine.mini_to_tab(id);
        } else {
            // The tab makes its page again (`activate_tab`).
            self.with_state(|s| s.detach_content(&tab));
        }
        self.activate_tab(engine, &tab);
        engine.activate_frame();
        if let Some(c) = self.with_state(|s| s.runtime.get(&tab).and_then(|r| r.content)) {
            engine.focus_content(c);
        }
        // Only now: closed first, the mini window could hand the keyboard
        // back to another app, and a Wayland compositor may then refuse to
        // bring the main window to the front.
        if !adopt {
            engine.close_content(id);
        }
    }

    /// Enter in mini window `id`'s address field: its page goes to `input`,
    /// an address or a search like the command bar's, and gets the keyboard.
    pub(super) fn mini_navigate(&self, engine: &Engine, id: ContentId, input: &str) {
        let url = self.normalise_url(input);
        if !self.is_mini(id) || !url_policy::allowed(&url, url_policy::Source::User) {
            return;
        }
        engine.content_load_url(id, &url);
        engine.focus_content(id);
    }

    /// A key or menu bar item from mini window `id`: those for a page act
    /// on its page, `Cmd+O` opens it as "Open in" does, `Cmd+L` goes to
    /// its address field, and the others are for the main window, which
    /// comes to the front.
    pub(super) fn mini_shortcut(&self, engine: &Engine, id: ContentId, shortcut: Shortcut) {
        match shortcut {
            Shortcut::CloseTab => self.close_mini(engine, id),
            Shortcut::PeekToTab => self.mini_to_tab(engine, id, None),
            Shortcut::FocusAddress => engine.focus_mini_address(id),
            Shortcut::Reload
            | Shortcut::HardReload
            | Shortcut::Back
            | Shortcut::Forward
            | Shortcut::ZoomIn
            | Shortcut::ZoomOut
            | Shortcut::ZoomReset
            | Shortcut::Find
            | Shortcut::FindNext
            | Shortcut::FindPrevious => Self::page_command_on(engine, id, shortcut),
            // Its copy button answers with a tick, in the window the user is in.
            Shortcut::CopyLink => {
                if self.copy_link(engine, Some(id), LinkVariant::Clean)["copied"] == true {
                    engine.mini_copied(id);
                }
            }
            Shortcut::Print => engine.content_print(id),
            Shortcut::ToggleDevTools => self.toggle_devtools(engine, Some(id)),
            Shortcut::DevPanel(panel) => engine.content_show_panel(id, panel),
            // Nothing here: the peek's own keys, and bookmarking the page,
            // which is in no space (the main window's tab is not the page
            // in front).
            Shortcut::ClosePeek | Shortcut::PeekToSplit | Shortcut::BookmarkPage => {}
            Shortcut::NewMini => self.handle_shortcut(engine, shortcut),
            _ => {
                engine.activate_frame();
                self.handle_shortcut(engine, shortcut);
            }
        }
    }
}
