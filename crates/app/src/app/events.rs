//! What the engine reports: page windows opening and changing, keys,
//! permission prompts, downloads, and commands from Magnetite's own pages.

use magnetite_engine::{
    ContentId, DevToolsAction, DividerAction, Engine, EngineDelegate, EngineEvent,
    ExtensionMenuAction, Shortcut, UrlSource,
};
use serde_json::Value;

use crate::state::{AppState, ArcImport, NewTabLinks, now};
use crate::{lock, trace, url_policy};

use super::commands::UiCommand;
use super::{DOWNLOADS_URL, EXTENSION_STORE, LinkVariant, MagnetiteApp, WELCOME_URL};

impl EngineDelegate for MagnetiteApp {
    fn on_event(&self, engine: &Engine, event: EngineEvent) {
        trace(|| format!("event {}", event.name()));
        match event {
            EngineEvent::Ready => {
                let (toolbar, dock, autofill) = self.with_state(|s| {
                    (
                        s.settings.chrome_toolbar,
                        s.settings.devtools_dock,
                        s.settings.autofill,
                    )
                });
                engine.hide_new_window_item(self.with_state(|s| s.settings.single_window));
                // Also registers the quick search's keys system-wide.
                self.apply_shortcut_keys(engine);
                engine.set_site_code(self.with_state(|s| s.settings.site_code.clone()));
                // Before any profile exists: each gets these when it is made.
                engine.set_autofill(autofill);
                engine.set_extension_new_tabs(self.with_state(|s| {
                    s.settings.new_tab_opens == crate::state::NewTabOpens::Extension
                }));
                magnetite_engine::set_global_privacy_control(
                    self.with_state(|s| s.settings.global_privacy_control),
                );
                magnetite_engine::set_strip_tracking_parameters(
                    self.with_state(|s| s.settings.strip_trackers_on_open),
                );
                engine.set_ask_before_quitting(self.with_state(|s| s.settings.ask_before_quitting));
                engine.set_third_party_cookies_blocked(
                    self.with_state(|s| s.settings.block_third_party_cookies),
                );
                self.apply_cookie_sites(engine);
                engine.set_direct_connections_limited(
                    self.with_state(|s| s.settings.limit_direct_connections),
                );
                // Off is Chromium's own choice, which the user may have
                // changed on Chromium's settings page: left as it is.
                // Refused, Chromium keeps its own lookups; the trace says so.
                if self.with_state(|s| s.settings.system_dns) {
                    magnetite_engine::set_system_dns(true);
                }
                engine.set_downloads(&self.with_state(|s| s.settings.downloads.clone()));
                engine.set_default_zoom(self.with_state(|s| s.settings.page_zoom));
                engine.set_languages(&self.with_state(|s| s.settings.languages.clone()));
                engine.set_device_order(&self.with_state(|s| s.settings.device_order.clone()));
                self.apply_web_search();
                // Before the first page: its address decides its engine.
                engine.set_system_engine_sites(self.system_engine_sites());
                Self::apply_layout(
                    engine,
                    &self.with_state(|s| s.settings.appearance.clone().clamped()),
                );
                engine.set_color_mode(self.with_state(|s| s.settings.appearance.color_mode));
                engine.set_page_frame(self.with_state(|s| s.settings.appearance.page_frame));
                engine.set_notifications_corner(
                    self.with_state(|s| s.settings.appearance.notifications_corner),
                );
                engine.set_hover_delay(
                    self.with_state(|s| s.settings.appearance.clone().clamped().hover_delay),
                );
                engine.set_hover_distance(
                    self.with_state(|s| s.settings.appearance.clone().clamped().hover_distance),
                );
                if toolbar {
                    engine.set_chrome_toolbar(true);
                }
                engine.set_devtools_dock(dock);
                engine.set_devtools_size(self.with_state(|s| s.settings.devtools_size));
                // Pages are made from here on: the lists from before block
                // from the first one; due ones are fetched meanwhile.
                self.blocker.started();
                self.apply_adblock(false);
                if self.import == ArcImport::Now {
                    eprintln!(
                        "magnetite: state imported from Arc ({})",
                        self.data_dir.display()
                    );
                }
                // In the colours of the last run, light or dark, before the
                // first state reaches the sidebar.
                engine.set_chrome_color(0xFF00_0000 | self.with_state(|s| s.chrome_rgb()));
                // Where the first window was at the last run.
                engine.create_frame(self.with_state(|s| s.placement));
                self.reopen_windows(engine);
            }
            EngineEvent::WindowClosed { win } => self.window_closed(engine, win),
            // Not for a window that closed in the meantime: its event
            // reaches the current one (`Engine::emit`).
            EngineEvent::FramePlaced { win, placement } if win == engine.current_window() => {
                self.with_state(|s| s.placement = Some(placement));
                self.save_soon();
            }
            EngineEvent::FrameFullscreen { win, fullscreen } => {
                self.with_state(|s| s.set_fullscreen(win, fullscreen));
                // At once, not paced: macOS takes its picture of the window
                // a moment later (`Engine::announce_fullscreen`).
                self.show_state(engine);
            }
            EngineEvent::FramePlaced { .. }
            | EngineEvent::FrameCreated { .. }
            | EngineEvent::ContentCreated { .. } => {}
            EngineEvent::SidebarLoaded => self.push_state(engine),
            EngineEvent::ContentClosed { id } => {
                self.start_load_done(engine, id);
                self.record_page_closed(engine, id);
                self.with_prompts(|p| p.open.retain(|q| q.content != id));
                self.show_prompts(engine);
                // Closed by the app, the window is unknown here by now; one
                // that closed itself (`window.close()`, a mini window's close
                // button) still has its peek, mini window or tab, and the
                // sidebar must hear that it is gone.
                let by_itself = self.with_state(|s| {
                    let peeks = s.peeks.len();
                    s.peeks.retain(|_, p| p.content != id);
                    let was_peek = s.peeks.len() < peeks;
                    let minis = s.minis.len();
                    s.minis.retain(|m| m.content != id);
                    let was_mini = s.minis.len() < minis;
                    s.drop_phone(id);
                    let tab = s.content_to_tab.remove(&id);
                    if let Some(rt) = tab.as_ref().and_then(|tab| s.runtime.get_mut(tab)) {
                        rt.unload();
                    }
                    // A mini window's isolated profile goes with it
                    // (`push_state` prunes it).
                    was_peek || was_mini || tab.is_some()
                });
                if by_itself {
                    self.push_state(engine);
                }
            }
            EngineEvent::TitleChanged { id, title } => {
                self.with_state(|s| s.set_page_title(id, &title));
                self.push_state(engine);
            }
            EngineEvent::UrlChanged { id, url } => {
                self.website_opened(&url);
                self.with_state(|s| {
                    if let Some(p) = s.page_outside_mut(id) {
                        p.url.clone_from(&url);
                    }
                    // The phone of a responsive split shows what its tab
                    // shows: one visit, the tab's.
                    if !s.is_phone(id) {
                        s.record_visit(id, &url);
                    }
                    if let Some(tab) = s.content_to_tab.get(&id).cloned()
                        && let Some(t) = s.find_tab_mut(&tab)
                    {
                        t.url.clone_from(&url);
                        // A pinned page saved with tracking parameters loads
                        // without them: that is its page from now on, not
                        // one it was taken away to.
                        let clean_home = (t.home_url.as_deref()).is_some_and(|h| {
                            h != url && magnetite_core::links::clean_opened_link(h).0 == url
                        });
                        if clean_home {
                            t.home_url = Some(url.clone());
                        }
                    }
                });
                self.dev_url_changed(engine, id, &url);
                self.cookie_offer_moved(id, &url);
                self.push_state(engine);
            }
            EngineEvent::FaviconChanged { id, url } => {
                self.with_state(|s| {
                    if let Some(rt) = s.page_runtime(id) {
                        rt.favicon = url;
                    }
                });
                self.push_state(engine);
            }
            EngineEvent::MediaChanged { id, media } => {
                if self.with_state(|s| s.set_media(id, media)) {
                    self.show_state_paced(engine);
                }
            }
            EngineEvent::ShareChanged {
                id,
                shared,
                sharing,
            } => {
                self.with_state(|s| {
                    if let Some(rt) = s.page_runtime(id) {
                        rt.shared = shared;
                        rt.sharing = sharing;
                    }
                });
                self.push_state(engine);
            }
            EngineEvent::ProtectedPlaybackFailed { id, url, context } => {
                self.protected_playback_failed(engine, id, &url, context.as_deref());
            }
            EngineEvent::Download(report) => {
                let changed = self.with_state(|s| {
                    let private = s.is_private_context(report.context.as_deref());
                    let before = s.downloads.report(&report, private, now());
                    let changed = before != Some(report.state.into());
                    if changed {
                        s.persist();
                    }
                    changed
                });
                // Started, finished or failed: the notification panel tells
                // (`Notifications.tsx`); progress only updates it.
                if changed {
                    engine.ensure_notifications();
                }
                self.show_downloads(engine);
            }
            EngineEvent::PermissionPrompt(prompt) => {
                self.with_prompts(|p| p.open.push(prompt));
                self.show_prompts(engine);
            }
            EngineEvent::PermissionPromptClosed { id } => {
                self.with_prompts(|p| p.open.retain(|q| q.id != id));
                self.show_prompts(engine);
            }
            EngineEvent::ExtensionPinsChanged => self.show_state(engine),
            EngineEvent::ThirdPartyCookiesChanged(block) => {
                self.with_state(|s| s.settings.block_third_party_cookies = block);
                self.save_soon();
                engine.set_third_party_cookies_blocked(block);
                self.tell_settings_pages(engine);
                if self.settle_cookie_offers() {
                    self.push_state(engine);
                }
            }
            EngineEvent::CrossSiteCookiesWanted { id, site } => {
                self.cross_site_cookies_wanted(engine, id, site);
            }
            EngineEvent::AutofillChanged(autofill) => {
                self.with_state(|s| s.settings.autofill = autofill);
                self.save_soon();
                engine.set_autofill(autofill);
                self.tell_settings_pages(engine);
            }
            EngineEvent::ExtensionMenu(action) => match action {
                ExtensionMenuAction::Open(id) => self.open_extension(engine, &id),
                ExtensionMenuAction::TogglePin(id) => {
                    let pinned = self.with_state(|s| {
                        let front = s.front_context().map(|c| c.id).unwrap_or_default();
                        s.pins(&front).contains(&id)
                    });
                    self.pin_extension(engine, &id, !pinned, None);
                }
                ExtensionMenuAction::Manage => {
                    self.open_url(engine, "chrome://extensions", false);
                }
                ExtensionMenuAction::Store => {
                    self.open_url(engine, EXTENSION_STORE, false);
                }
            },
            EngineEvent::BackToTab { id } => {
                if let Some(tab) = self.with_state(|s| s.content_to_tab.get(&id).cloned()) {
                    self.activate_tab(engine, &tab);
                }
                // The window comes forward, also from another app.
                engine.focus_content(id);
            }
            EngineEvent::LoadingChanged {
                id,
                loading,
                can_go_back,
                can_go_forward,
            } => {
                if loading {
                    self.dev_load_started(id);
                } else {
                    self.dev_load_ended(id);
                    self.start_load_done(engine, id);
                }
                self.with_state(|s| {
                    if let Some(rt) = s.page_runtime(id) {
                        rt.loading = loading;
                        rt.can_go_back = can_go_back;
                        rt.can_go_forward = can_go_forward;
                    }
                });
                self.show_state_paced(engine);
            }
            EngineEvent::OpenUrlRequested {
                url,
                background,
                new_window,
                own_window,
                locked,
                from,
                source,
                context,
            } => {
                let source = match source {
                    UrlSource::Page => url_policy::Source::Page,
                    UrlSource::Ui => url_policy::Source::User,
                    UrlSource::OtherApp => url_policy::Source::OtherApp,
                    UrlSource::Chromium => url_policy::Source::Chromium,
                    UrlSource::Drop => url_policy::Source::Drop,
                };
                if source == url_policy::Source::OtherApp {
                    self.leave_private_space(engine);
                }
                // A site a rule opens in an isolated tab: a link to it from
                // another app, or one clicked in a page that is not on it
                // already ("Open Link in New Window" keeps its mini window).
                let isolate = match (source, from) {
                    (url_policy::Source::OtherApp, _) => self
                        .with_state(|s| s.settings.link_isolated(&url, |id| s.space(id).is_some())),
                    (url_policy::Source::Page, Some(page)) if !own_window => {
                        self.with_state(|s| s.page_link_isolated(page, &url))
                    }
                    _ => false,
                };
                // A peek asked for (Shift+click, "Open Link in Peek") stays a
                // peek, in an isolated profile of its own; keeping it as a
                // tab makes an isolated tab of it.
                if isolate && new_window && !background && source == url_policy::Source::Page {
                    self.open_isolated_peek(engine, &url, source);
                    return;
                }
                // A link from another app that a rule isolates opens as
                // Settings say: a peek or a mini window gets an isolated
                // profile of its own, a tab is an isolated tab (below).
                if isolate && source == url_policy::Source::OtherApp {
                    let how =
                        self.with_state(|s| Target::for_other_apps(&s.settings.external_links));
                    if how == Target::Peek {
                        self.open_isolated_peek(engine, &url, source);
                        engine.activate_frame();
                        return;
                    }
                    if how == Target::Mini {
                        let profile = self.with_state(AppState::new_isolated_profile);
                        self.open_mini(engine, &url, source, Some(&profile), None);
                        return;
                    }
                }
                if isolate {
                    // A page's link asked for in the background follows
                    // Settings → Links (`None`); any other comes to the front.
                    let background = if background && source == url_policy::Source::Page {
                        None
                    } else {
                        Some(false)
                    };
                    let page = from.filter(|_| source == url_policy::Source::Page);
                    let tab = self.open_isolated_link(engine, &url, page, background);
                    let shown =
                        tab.is_some_and(|t| self.with_state(|s| s.active_tab_id() == Some(&t)));
                    if source == url_policy::Source::OtherApp && shown {
                        engine.activate_frame();
                    }
                    return;
                }
                // A link from another app to a site with a rule belongs to
                // the rule's space, and opens as Settings say: a tab or a
                // peek there, or a mini window in its profile.
                let ruled = (source == url_policy::Source::OtherApp)
                    .then(|| self.link_rule_space(&url))
                    .flatten();
                // One without a rule to a favorite's site runs in that
                // favorite's own profile, if it has one.
                let favorite = (source == url_policy::Source::OtherApp && ruled.is_none())
                    .then(|| self.favorite_profile(&url))
                    .flatten();
                let (target, opens, from_mini, from_tab) = self.with_state(|s| {
                    // A web panel counts as the peek does: narrow, and over
                    // the page, it is no place for a second page.
                    let from_peek = from.is_some()
                        && (from == s.peek().map(|p| p.content)
                            || from == engine.web_panel_content());
                    let ask = Ask {
                        source,
                        locked,
                        new_window,
                        own_window,
                        background,
                        from_peek,
                    };
                    let from_mini = from.is_some_and(|c| s.minis.iter().any(|m| m.content == c));
                    let target = ask.target(&s.settings.external_links);
                    // The tab whose page asked, if it was a tab's page.
                    let from_tab = from.and_then(|c| s.content_to_tab.get(&c).cloned());
                    let opens = ask.opens(s.settings.new_tab_links);
                    (target, opens, from_mini, from_tab)
                });
                let background = opens != NewTabLinks::Switch;
                let context = context.as_deref().or(favorite.as_deref());
                if target != Target::Mini
                    && let Some(space) = &ruled
                    && self.with_state(|s| s.active_space != *space)
                {
                    self.activate_space(engine, space);
                }
                let in_front = match target {
                    Target::Peek => {
                        self.open_peek(engine, &url, source, context);
                        !background
                    }
                    Target::Mini => {
                        self.open_mini(engine, &url, source, context, ruled.as_deref());
                        false
                    }
                    Target::Tab => {
                        let below = from_tab.as_deref();
                        let tab = self.open_new_tab(engine, &url, opens, source, context, below);
                        // Asked for in front is not always shown: a tab of
                        // the hidden private space stays behind.
                        tab.is_some_and(|t| self.with_state(|s| s.active_tab_id() == Some(&t)))
                    }
                };
                // A link from another app, or what a mini window's page
                // opened, is in the main window: it comes to the front when
                // it is shown there.
                let outside = source == url_policy::Source::OtherApp || from_mini;
                if outside && in_front {
                    engine.activate_frame();
                }
            }
            EngineEvent::OpenIsolatedRequested {
                url,
                from,
                background,
            } => {
                self.open_isolated_link(engine, &url, from, background);
            }
            EngineEvent::ExtensionTabOpened {
                id,
                url,
                background,
                by,
                context,
            } => self.keep_extension_tab(engine, id, &url, background, by, &context),
            EngineEvent::ExtensionPinnedTab { id, pinned } => {
                self.extension_pinned_tab(engine, id, pinned);
            }
            EngineEvent::ExtensionMovedTab {
                id,
                beside,
                new_window,
                request,
            } => self.extension_moved_tab(engine, id, beside, new_window, request),
            // As the user's close: a Today tab goes to the archive, a pinned
            // tab or favorite is unloaded and stays. Anything else (a peek,
            // a mini window) closes; the extension waits for the page to go.
            EngineEvent::ExtensionRemovedTab { id } => {
                match self.with_state(|s| s.content_to_tab.get(&id).cloned()) {
                    Some(tab) => self.close_tab(engine, &tab),
                    None => engine.close_content(id),
                }
            }
            // As the user's click on its row in the window the page is in,
            // which keeps it. A page without one (a peek, a mini window) is
            // in front where it is shown.
            EngineEvent::ExtensionActivatedTab { id } => {
                if let Some(tab) = self.with_state(|s| s.content_to_tab.get(&id).cloned()) {
                    let win = engine.content_window(id);
                    if engine
                        .in_window(win, || self.activate_tab(engine, &tab))
                        .is_none()
                    {
                        self.activate_tab(engine, &tab);
                    }
                }
            }
            // Keys and menu bar items from a mini window act on its page.
            EngineEvent::Shortcut {
                from: Some(id),
                shortcut,
            } if self.is_mini(id) => self.mini_shortcut(engine, id, shortcut),
            EngineEvent::MiniToTab { id, space } => self.mini_to_tab(engine, id, space.as_deref()),
            EngineEvent::MiniNavigate { id, input } => self.mini_navigate(engine, id, &input),
            // Keys from a page window act on that page (peek, split pane).
            EngineEvent::Shortcut {
                shortcut: Shortcut::CopyLink,
                from,
            } => {
                let result = self.copy_link(engine, from, LinkVariant::Clean);
                self.show_copied(engine, &result);
            }
            EngineEvent::Shortcut {
                shortcut: Shortcut::Capture,
                from,
            } => self.capture_start(engine, from),
            EngineEvent::Shortcut {
                shortcut: Shortcut::ToggleDevTools,
                from,
            } => self.toggle_devtools(engine, from),
            EngineEvent::Shortcut {
                shortcut: Shortcut::Print,
                from,
            } => {
                if let Some(c) = self.focused_content(from) {
                    engine.content_print(c);
                }
            }
            // From the find bar, too: they act on the page it searches.
            EngineEvent::Shortcut {
                shortcut:
                    shortcut @ (Shortcut::Reload
                    | Shortcut::HardReload
                    | Shortcut::Back
                    | Shortcut::Forward
                    | Shortcut::ZoomIn
                    | Shortcut::ZoomOut
                    | Shortcut::ZoomReset
                    | Shortcut::Find
                    | Shortcut::FindNext
                    | Shortcut::FindPrevious),
                from,
            } => {
                if let Some(c) = self.focused_content(from) {
                    Self::page_command_on(engine, c, shortcut);
                }
            }
            EngineEvent::Shortcut {
                shortcut: Shortcut::DevPanel(panel),
                from,
            } => self.dev_panel(engine, from, panel),
            EngineEvent::Shortcut {
                shortcut: Shortcut::DevReset,
                from,
            } => self.dev_reset(engine, from),
            EngineEvent::ConsoleError { id } => self.dev_console_error(engine, id),
            EngineEvent::ScreencastFrame { id, jpeg } => self.record_picture(engine, id, jpeg),
            EngineEvent::LoadFailed { id, url, refused } => {
                self.with_state(|s| s.load_failed(id, &url));
                self.push_state(engine);
                self.dev_load_failed(engine, id, &url, refused);
            }
            EngineEvent::Shortcut { shortcut, .. } => self.handle_shortcut(engine, shortcut),
            EngineEvent::SiteChanged { id, state } => {
                self.with_state(|s| {
                    if let Some(rt) = s.page_runtime(id) {
                        rt.site = Some(state);
                    }
                });
                self.show_state_paced(engine);
            }
            EngineEvent::DevToolsMenu { id, action } => match action {
                DevToolsAction::Close => engine.content_close_devtools(id),
                DevToolsAction::Dock(dock) => {
                    // The choice becomes the setting, as in Settings → Developer tools.
                    self.with_state(|s| s.settings.devtools_dock = dock);
                    Self::apply_devtools_dock(engine, dock);
                    self.push_state(engine);
                }
            },
            EngineEvent::DevToolsResized(size) => {
                self.with_state(|s| s.settings.devtools_size = size);
                self.save_soon();
            }
            EngineEvent::SplitDivider {
                path,
                index,
                action,
            } => match action {
                DividerAction::Move(pos) => self.split_resize(engine, &path, index, pos),
                // Sizes are saved once, when the drag ends.
                DividerAction::Release => self.push_state(engine),
                DividerAction::Equalize => self.split_equalize(engine, &path),
            },
            EngineEvent::WebPanelResized { id, width } => self.web_panel_resized(engine, id, width),
            EngineEvent::WebPanelClose => self.close_web_panel(engine),
            EngineEvent::ContentFocused { id } => {
                self.page_focused(engine, id);
                // Clicking into a split page makes it the active tab, so the
                // address row and sidebar follow the page you work in.
                let changed = self.with_state(|s| {
                    let tab = s.content_to_tab.get(&id).cloned()?;
                    let in_split = s.visible_split().is_some_and(|t| t.contains(&tab));
                    let space = s.active_space.clone();
                    (in_split && s.active_tab.get(&space) != Some(&tab))
                        .then(|| s.active_tab.insert(space, tab))
                });
                if changed.is_some() {
                    self.push_state(engine);
                }
            }
            EngineEvent::MediaAccessChanged {
                id,
                camera,
                microphone,
            } => {
                self.with_state(|s| {
                    if let Some(rt) = s.page_runtime(id) {
                        rt.camera = camera;
                        rt.microphone = microphone;
                    }
                });
                self.show_state_paced(engine);
            }
            EngineEvent::Relaunched { argv, cwd } => {
                // Parsed as at start: an option's value is no address, and
                // what follows `--single-argument` is one link (Windows).
                let cwd = cwd.unwrap_or_default();
                let (argv, link) = crate::split_link(argv);
                let given = crate::parse_cli(crate::rejoin_values(argv))
                    .map(|cli| cli.urls)
                    .unwrap_or_default();
                let urls: Vec<String> = (given.iter().chain(&link))
                    .map(|a| launch_url(a, &cwd))
                    .collect();
                if urls.is_empty() {
                    engine.activate_frame();
                }
                self.open_from_other_app(engine, urls);
            }
            EngineEvent::QuitRequested => {
                self.with_state(|s| {
                    s.persist();
                    s.history.save();
                });
                // The picture of the last element copied as context.
                let _ = std::fs::remove_file(self.context_picture());
                engine.quit();
            }
            // Nothing closed, but a quit may never come: save as for one.
            // The private space's window of its own was the last one: the
            // private space ends with it, as with any other close.
            EngineEvent::FrameHidden => {
                if self.with_state(|s| s.private_window() == Some(s.window)) {
                    self.close_private_space(engine);
                }
                self.with_state(|s| {
                    s.persist();
                    s.history.save();
                });
            }
            EngineEvent::ContentDiscarded { id } => self.page_discarded(engine, id),
            EngineEvent::MemoryPressure(level) => self.unload_under_pressure(engine, level),
            EngineEvent::Tick => {
                // Installed or removed extensions show up in the sidebar.
                let extensions = self.front_extensions(engine);
                let shown = lock(&self.shown_extensions).clone();
                if extensions != shown {
                    self.show_state(engine);
                }
                self.housekeeping(engine);
                self.smart_wake_due(engine);
                self.smart_refresh_due(engine);
                self.update_tick(engine);
                self.adblock_tick();
                static TICKS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
                if TICKS
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                    .is_multiple_of(5)
                {
                    self.sync_now();
                }
            }
        }
    }

    fn link_opens_isolated(&self, _engine: &Engine, from: ContentId, url: &str) -> bool {
        self.with_state(|s| s.page_link_isolated(from, url))
    }

    fn on_ui_query(&self, engine: &Engine, origin: &str, request: &str) -> Result<String, String> {
        // Only the command's name: requests carry tokens, sync words,
        // invites and the user's addresses, none of which belong in a log.
        trace(|| {
            let name = serde_json::from_str::<Value>(request)
                .ok()
                .and_then(|v| v.get("cmd").and_then(Value::as_str).map(str::to_string))
                .unwrap_or_default();
            format!("query {name}")
        });
        let cmd: UiCommand =
            serde_json::from_str(request).map_err(|e| format!("bad command: {e}"))?;
        // The sync code and the chain's lifecycle belong to Settings and to
        // the welcome page, which shows the same controls at the first
        // start: a flaw in any other page of ours must not reach them. Nor
        // may another page change the shortcuts' keys or switch them off.
        let settings_only = matches!(
            cmd,
            UiCommand::SyncCode
                | UiCommand::SyncCreate { .. }
                | UiCommand::SyncJoin { .. }
                | UiCommand::SyncLeave
                | UiCommand::SyncDeleteChain
                | UiCommand::SetShortcut { .. }
                | UiCommand::SetShortcutFirst { .. }
                | UiCommand::SetSpaceShortcut { .. }
                | UiCommand::ResetShortcut { .. }
                | UiCommand::RecordShortcut { .. }
        );
        let trusted = ["magnetite://ui/settings", WELCOME_URL];
        if settings_only && !trusted.iter().any(|page| origin.starts_with(page)) {
            return Err("only the Settings page may do that".into());
        }
        // Which sites get the shortcuts' keys first is chosen in the site
        // panel (the sidebar, the top bar's window) and in Settings alone.
        let site_panel = origin.strip_prefix("magnetite://ui/").is_some_and(|page| {
            let pages = ["?", "#", "popup", "settings"];
            page.is_empty() || pages.iter().any(|p| page.starts_with(p))
        });
        if matches!(cmd, UiCommand::SetSiteShortcuts { .. }) && !site_panel {
            return Err("only the site panel and Settings may do that".into());
        }
        // A download's file goes to a page only where the list shows: the
        // sidebar and "All downloads".
        let download_list = origin.starts_with(DOWNLOADS_URL)
            || origin
                .strip_prefix("magnetite://ui/")
                .is_some_and(|page| page.is_empty() || page.starts_with(['?', '#']));
        if matches!(
            cmd,
            UiCommand::DragDownload { .. } | UiCommand::OfferDownload { .. }
        ) && !download_list
        {
            return Err("only the download lists may do that".into());
        }
        // The cameras and microphones are the main UI page's to report: the
        // order in Settings is made of what it says.
        let main_page = origin
            .strip_prefix("magnetite://ui/")
            .is_some_and(|page| page.is_empty() || page.starts_with(['?', '#']));
        if matches!(cmd, UiCommand::MediaDevices { .. }) && !main_page {
            return Err("only the main page may do that".into());
        }
        // Pictures are stored from Settings and the space dialog alone: the
        // welcome page has no use for them.
        let picture_pages = ["magnetite://ui/settings", "magnetite://ui/space?"];
        if matches!(
            cmd,
            UiCommand::SetAppearanceImage { .. } | UiCommand::SetSpaceIconImage { .. }
        ) && !picture_pages.iter().any(|page| origin.starts_with(page))
        {
            return Err("only Settings and the space dialog may do that".into());
        }
        // Nor has any other page a use for the list of every site's
        // permissions: Settings alone may read or change it.
        if matches!(
            cmd,
            UiCommand::AllPermissions { .. } | UiCommand::SetProfilePermission { .. }
        ) && !origin.starts_with("magnetite://ui/settings")
        {
            return Err("only the Settings page may do that".into());
        }
        // Granting a site a permission is the prompt's job alone.
        if matches!(cmd, UiCommand::AnswerPermission { .. })
            && !origin.starts_with("magnetite://ui/notifications")
        {
            return Err("only the notification panel may do that".into());
        }
        let value = self.handle_command(engine, cmd)?;
        Ok(value.to_string())
    }
}

impl MagnetiteApp {
    /// The space a rule names for a link from another app to `url`
    /// (Settings → Links).
    fn link_rule_space(&self, url: &str) -> Option<String> {
        self.with_state(|s| {
            (s.settings)
                .link_space(url, |id| s.space(id).is_some())
                .cloned()
        })
    }

    /// The own profile of a favorite on the site of `url`, for a link from
    /// another app that no rule names a place for
    /// (`AppState::favorite_profile_for`).
    fn favorite_profile(&self, url: &str) -> Option<String> {
        self.with_state(|s| s.favorite_profile_for(url).map(str::to_owned))
    }

    /// Open `urls` as links from another app: as macOS hands them over,
    /// following the setting for links from outside, those to a site with
    /// a rule in the rule's space or isolated, those to a favorite's site
    /// in its own profile. There is one peek, and
    /// opening it closes the one before: of several addresses the last gets
    /// it, the others become background tabs.
    pub(super) fn open_from_other_app(&self, engine: &Engine, urls: Vec<String>) {
        let peek = self.with_state(|s| s.settings.external_links == "peek");
        self.leave_private_space(engine);
        // The space in front when the links arrive: where those without a
        // rule belong, also after one with a rule brought its space forward.
        let front = self.with_state(|s| s.active_space.clone());
        let last = urls.len().saturating_sub(1);
        for (i, url) in urls.into_iter().enumerate() {
            if peek && i < last {
                // A background tab: an isolated one, or in the space a rule
                // names for its site, else in the one in front.
                let isolated =
                    self.with_state(|s| s.settings.link_isolated(&url, |id| s.space(id).is_some()));
                if isolated {
                    self.open_isolated(engine, &url, true, url_policy::Source::OtherApp);
                    continue;
                }
                if let Some(space) = self.link_rule_space(&url) {
                    self.open_background_in_space(engine, &url, &space);
                } else {
                    let favorite = self.favorite_profile(&url);
                    let source = url_policy::Source::OtherApp;
                    self.open_url_from(engine, &url, true, source, favorite.as_deref());
                }
                continue;
            }
            // A link without a rule goes to the space in front when it
            // arrived; one with a rule finds its space itself.
            if self.link_rule_space(&url).is_none() && self.with_state(|s| s.active_space != front)
            {
                self.activate_space(engine, &front);
            }
            self.on_event(
                engine,
                EngineEvent::OpenUrlRequested {
                    from: None,
                    url,
                    background: false,
                    new_window: false,
                    own_window: false,
                    locked: false,
                    source: UrlSource::OtherApp,
                    context: None,
                },
            );
        }
    }
}

/// An address for `arg`, which another program put on Magnetite's command
/// line (`magnetite %U` in the menu entry, a path typed in a terminal): a
/// file or folder that exists, relative to `cwd`, becomes its `file://`
/// address; anything else stays as given, for `url_policy` to judge.
pub(crate) fn launch_url(arg: &str, cwd: &std::path::Path) -> String {
    let path = cwd.join(arg);
    if arg.contains("://") || !path.is_absolute() || !path.exists() {
        return arg.to_string();
    }
    url::Url::from_file_path(&path).map_or_else(|()| arg.to_string(), String::from)
}

/// Where `OpenUrlRequested` opens an address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    Tab,
    Peek,
    Mini,
}

impl Target {
    /// Where Settings → Links → "Open links from other apps in" opens a link
    /// (`external_links`: "tab", "peek" or "mini"), with a rule for its site
    /// or without.
    fn for_other_apps(external_links: &str) -> Self {
        match external_links {
            "peek" => Self::Peek,
            "mini" => Self::Mini,
            _ => Self::Tab,
        }
    }
}

/// What came with an `OpenUrlRequested`, as far as the choice of `Target`
/// goes.
struct Ask {
    source: url_policy::Source,
    locked: bool,
    new_window: bool,
    /// The user chose "Open Link in New Window".
    own_window: bool,
    background: bool,
    /// The peek or a web panel asked: what it opens becomes a tab.
    from_peek: bool,
}

impl Ask {
    /// "Open Link in New Window" gets a mini window. A link from another app
    /// goes where Settings say (`Target::for_other_apps`), also one to a
    /// site with a rule, which only picks the space and profile. A page
    /// locked to its site, or one that asks
    /// for a new window, gets a peek, unless it is the peek itself or the
    /// link opens in the background. Everything else becomes a tab, and so
    /// does every file dropped on a page, a locked one too: one tab per file.
    fn target(&self, external_links: &str) -> Target {
        if self.own_window {
            return Target::Mini;
        }
        if self.source == url_policy::Source::OtherApp {
            let target = Target::for_other_apps(external_links);
            if target != Target::Tab {
                return target;
            }
        }
        let locked = self.locked && self.source != url_policy::Source::Drop;
        if (locked || self.new_window) && !self.from_peek && !self.background {
            Target::Peek
        } else {
            Target::Tab
        }
    }

    /// How a tab for this link opens: `Switch` in front, else behind the
    /// current tab, its page loading at once with `Load`. A page's link
    /// opened in a new tab (Open Link in New Tab, ⌘-click, middle click),
    /// and a file dropped on a page after the first, does what Settings →
    /// Links say (`new_tab_links`); any other link
    /// keeps what it asked for. Only the tab's opening: such a link from a
    /// pinned tab is still no peek (`target`).
    fn opens(&self, new_tab_links: NewTabLinks) -> NewTabLinks {
        match (self.background, self.source) {
            (false, _) => NewTabLinks::Switch,
            (true, url_policy::Source::Page | url_policy::Source::Drop) => new_tab_links,
            (true, _) => NewTabLinks::Inactive,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Ask, Target};
    use crate::state::NewTabLinks;
    use crate::url_policy::Source;

    fn ask(source: Source) -> Ask {
        Ask {
            source,
            locked: false,
            new_window: false,
            own_window: false,
            background: false,
            from_peek: false,
        }
    }

    #[test]
    fn a_link_opened_in_a_new_window_gets_a_mini_window() {
        let chosen = Ask {
            own_window: true,
            locked: true,
            ..ask(Source::Page)
        };
        assert_eq!(chosen.target("tab"), Target::Mini);
    }

    #[test]
    fn links_from_other_apps_go_where_the_setting_says() {
        let link = ask(Source::OtherApp);
        assert_eq!(link.target("tab"), Target::Tab);
        assert_eq!(link.target("peek"), Target::Peek);
        assert_eq!(link.target("mini"), Target::Mini);
        // Only links from other apps: a page's or the UI's never.
        assert_eq!(ask(Source::Page).target("mini"), Target::Tab);
        assert_eq!(ask(Source::User).target("mini"), Target::Tab);
    }

    #[test]
    fn popups_and_locked_pages_peek_unless_the_peek_or_the_background_asks() {
        let popup = Ask {
            new_window: true,
            ..ask(Source::Page)
        };
        assert_eq!(popup.target("mini"), Target::Peek);
        let from_peek = Ask {
            from_peek: true,
            ..popup
        };
        assert_eq!(from_peek.target("tab"), Target::Tab);
        let locked_background = Ask {
            locked: true,
            background: true,
            ..ask(Source::Page)
        };
        assert_eq!(locked_background.target("tab"), Target::Tab);
    }

    /// Several files dropped on a locked page: the first asks for the front,
    /// the others for the background, and each gets a tab.
    #[test]
    fn every_file_dropped_on_a_locked_page_gets_a_tab() {
        for background in [false, true] {
            let dropped = Ask {
                locked: true,
                background,
                ..ask(Source::Drop)
            };
            assert_eq!(dropped.target("tab"), Target::Tab);
        }
    }

    #[test]
    fn a_pages_links_opened_in_a_new_tab_open_as_the_setting_says() {
        for source in [Source::Page, Source::Drop] {
            let link = Ask {
                background: true,
                ..ask(source)
            };
            for setting in [
                NewTabLinks::Inactive,
                NewTabLinks::Load,
                NewTabLinks::Switch,
            ] {
                assert_eq!(link.opens(setting), setting);
            }
        }
        // What Magnetite's own UI opens in the background stays there, and a
        // link that asks for the front gets it.
        let from_ui = Ask {
            background: true,
            ..ask(Source::User)
        };
        assert_eq!(from_ui.opens(NewTabLinks::Switch), NewTabLinks::Inactive);
        assert_eq!(
            ask(Source::Page).opens(NewTabLinks::Inactive),
            NewTabLinks::Switch
        );
    }

    /// A file handed over by another app or typed in a terminal opens as its
    /// `file://` address, whether given relative to the working folder or
    /// absolute. An address, or anything that is no existing path, stays as
    /// given, even where a folder happens to be named like an address.
    #[test]
    fn launch_arguments_that_are_existing_files_become_file_addresses() {
        let dir = crate::files::test_dir("launch-url");
        std::fs::create_dir_all(&dir).unwrap();
        // Windows has no folder names with a colon.
        #[cfg(unix)]
        std::fs::create_dir_all(dir.join("https:").join("a.example")).unwrap();
        std::fs::write(dir.join("my page.html"), "").unwrap();
        let file_url = url::Url::from_file_path(dir.join("my page.html"))
            .unwrap()
            .to_string();
        assert!(file_url.starts_with("file:///") && file_url.ends_with("/my%20page.html"));

        assert_eq!(super::launch_url("my page.html", &dir), file_url);
        let absolute = dir.join("my page.html");
        assert_eq!(
            super::launch_url(absolute.to_str().unwrap(), std::path::Path::new("/")),
            file_url
        );
        for given in ["https://a.example", "example.org", "about:blank"] {
            assert_eq!(super::launch_url(given, &dir), given);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
