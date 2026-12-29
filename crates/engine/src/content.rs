//! Content windows: one frameless child window per loaded tab, and the
//! top-level windows of mini windows (`mini.rs`).

use std::sync::{Arc, Mutex};

use cef::*;

use magnetite_core::split::{Bounds, SplitNode};

use crate::SidebarSide;
use crate::client::{Kind, MagnetiteClient};
use crate::engine::Engine;
#[cfg(any(target_os = "macos", target_os = "windows"))]
use crate::events::DividerAction;
use crate::events::{ContentId, EngineEvent, ExtensionTabPlace, HistoryEntry, OpenedBy};

pub(crate) struct ContentState {
    /// The window the page lives in: its frame is the page window's parent.
    pub home: crate::WindowId,
    pub window: Option<Window>,
    pub view: PageView,
    /// The Chromium browser of the page; a system page has none.
    pub browser: Option<Browser>,
    /// A system page's Chromium tab for extensions (`shadow.rs`).
    pub shadow: Option<crate::shadow::Shadow>,
    /// Profile id of the page's context (`""` for the default context).
    pub profile: String,
    /// The context lives in memory only (a private profile): nothing about
    /// the page may reach the disk.
    pub ephemeral: bool,
    /// Websites in the context get protection against fingerprinting.
    pub protected: bool,
    /// Keeps the `DevTools` observer of this page alive (see `devtools.rs`).
    pub devtools: Option<Registration>,
    /// The area the page fills when alone; docked DevTools take part of it.
    pub slot: Option<Rect>,
    /// `DevTools` id of the tab holding the page (`extensions.rs`).
    pub tab_target: Option<String>,
    /// The page is in a mini window: a window of its own with this row.
    pub mini: Option<crate::mini::MiniChrome>,
    /// The page began in a mini window and is a tab's now (`mini_to_tab`).
    pub adopted: bool,
    /// Which making of the page this is. A page that changes its engine
    /// (`change_engine`) is made again under its id: the window of the
    /// earlier making knows by this that the page is no longer its own.
    pub serial: u64,
}

/// What fills a page's window.
#[derive(Clone)]
pub(crate) enum PageView {
    Chromium(BrowserView),
    /// A view of the system's engine (`system.rs`), which knows it by the
    /// page's id.
    System(ContentId),
}

impl PageView {
    /// Whether this is the Chromium view `view`.
    pub(crate) fn is(&self, view: &mut View) -> bool {
        matches!(self, Self::Chromium(own) if View::from(own).is_same(Some(view)) != 0)
    }

    pub(crate) fn request_focus(&self) {
        match self {
            Self::Chromium(view) => view.request_focus(),
            Self::System(id) => crate::system::backend::focus(*id),
        }
    }
}

/// A page asked for while its profile's context was still being made
/// (`create_content`): no view and no window yet.
pub(crate) struct QueuedContent {
    pub id: ContentId,
    pub url: String,
    pub profile: crate::ContextProfile,
    /// For a mini window.
    pub mini: bool,
    /// The window that asked for the page: it lives there.
    pub home: crate::WindowId,
}

/// The `popup_id` Magnetite's CEF (`extension-tab.patch`) asks with in
/// `on_before_popup` for a tab an extension opens with `chrome.tabs.create`,
/// and for each tab of a normal window it opens with
/// `chrome.windows.create`.
/// No popup of a page has it.
pub(crate) const EXTENSION_TAB_POPUP: i32 = -1;

/// What Magnetite's CEF adds to the question's `extra_info` for an
/// extension's tab: the index asked for in the window it names (-1: none)
/// and whether the tab is to be pinned. A CEF from before has neither.
pub(crate) fn extension_tab_wishes(
    extra_info: Option<&mut Option<DictionaryValue>>,
) -> (i32, bool) {
    let Some(Some(info)) = extra_info.map(|i| &*i) else {
        return (-1, false);
    };
    let index = CefString::from("magnetite_tab_index");
    let index = if info.has_key(Some(&index)) == 0 {
        -1
    } else {
        info.int(Some(&index))
    };
    let pinned = info.bool(Some(&CefString::from("magnetite_tab_pinned"))) != 0;
    (index, pinned)
}

/// A tab an extension or a page asked for, between CEF's question
/// (`on_before_popup`) and the view of its page
/// (`on_popup_browser_view_created`), which CEF makes within the same call
/// for an extension's tab and right after it for a page's.
pub(crate) struct PendingTab {
    pub url: String,
    pub background: bool,
    pub by: OpenedBy,
}

/// Space between split pages (and around docked `DevTools`).
pub const SPLIT_GAP: i32 = 8;

/// What Magnetite's CEF takes on a page's frame to go that many entries
/// through the page's history at once: one int, negative for back
/// (`history-offset` in magnetite-cef, `Engine::content_go_to`).
const GO_TO_OFFSET_MESSAGE: &str = "magnetite.go-to-offset";

pub(crate) fn bounds_of(r: &Rect) -> Bounds {
    Bounds {
        x: r.x,
        y: r.y,
        width: r.width,
        height: r.height,
    }
}

pub(crate) fn rect_of(b: Bounds) -> Rect {
    Rect {
        x: b.x,
        y: b.y,
        width: b.width,
        height: b.height,
    }
}

impl Engine {
    /// Create a hidden content window loading `url` in `profile`'s context.
    /// Returns its id; the browser itself reports `ContentCreated` once it
    /// exists. While Chromium is still making the profile's context (the
    /// first page of a profile each run), the id has no window yet: it gets
    /// one as soon as the context is ready (`context_ready`).
    pub fn create_content(&self, url: &str, profile: Option<&crate::ContextProfile>) -> ContentId {
        self.create_page(url, profile, false, None)
    }

    /// `create_content`, or a mini window (`mini`) that shows itself once
    /// it exists, its "Open in" naming space `home` (`create_mini`).
    pub(crate) fn create_page(
        &self,
        url: &str,
        profile: Option<&crate::ContextProfile>,
        mini: bool,
        home: Option<&str>,
    ) -> ContentId {
        let id = {
            let mut inner = self.lock();
            let id = inner.next_id;
            inner.next_id += 1;
            if let Some(home) = home.filter(|_| mini) {
                inner.mini_homes.insert(id, home.to_string());
            }
            id
        };
        crate::trace(&format!("create_content #{id}"));
        self.make_page(id, url, profile, mini);
        id
    }

    /// Make page `id` for `url` in the engine `url` belongs in
    /// (`system.rs`). A page whose profile's context is still being made
    /// waits for it (`context_ready`): a Chromium page, and a system page
    /// that gets a Chromium tab for extensions (`shadow.rs`). A mini window
    /// is always Chromium's: its row is laid out with a Chromium view.
    pub(crate) fn make_page(
        &self,
        id: ContentId,
        url: &str,
        profile: Option<&crate::ContextProfile>,
        mini: bool,
    ) {
        if !mini && !crate::shadow::HOSTED && self.wants_system(url) {
            self.build_system_content(id, url, profile, None);
            return;
        }
        let context = self.request_context(profile);
        let waiting = profile.filter(|_| !self.context_is_ready(profile));
        if let Some(profile) = waiting {
            let mut inner = self.lock();
            let home = inner.current;
            inner.queued.push(QueuedContent {
                id,
                url: url.to_string(),
                profile: profile.clone(),
                mini,
                home,
            });
        } else {
            self.build_page(id, url, profile, context, mini);
        }
    }

    /// Make page `id` in the engine `url` belongs in, with `context`
    /// (`profile`'s) ready.
    fn build_page(
        &self,
        id: ContentId,
        url: &str,
        profile: Option<&crate::ContextProfile>,
        context: Option<RequestContext>,
        mini: bool,
    ) {
        if !mini && self.wants_system(url) {
            self.build_system_content(id, url, profile, context);
        } else {
            self.build_content(id, url, profile, context, mini);
        }
    }

    /// Chromium finished making profile `profile`'s context: the pages that
    /// waited for it get their windows, each where it was asked to be
    /// meanwhile.
    pub(crate) fn context_ready(&self, profile: &str) {
        let waiting: Vec<QueuedContent> = {
            let mut inner = self.lock();
            inner.ready_contexts.insert(profile.to_string());
            if inner.quitting {
                // No new windows while the others close.
                inner.queued.clear();
            }
            inner
                .queued
                .extract_if(.., |q| q.profile.id == profile)
                .collect()
        };
        for page in waiting {
            // In the window that asked for it; in the current one if that
            // window closed meanwhile.
            let build = || {
                let context = self.request_context(Some(&page.profile));
                self.build_page(page.id, &page.url, Some(&page.profile), context, page.mini);
                self.show_late(page.id);
            };
            if self.in_window(page.home, build).is_none() {
                build();
            }
        }
    }

    /// Put page `id`, whose window was made late, where it was asked to be
    /// while it had none: the peek, in the split on screen, or shown alone.
    pub(crate) fn show_late(&self, id: ContentId) {
        let (peek, panel, split, focus, shown) = {
            let inner = self.lock();
            (
                inner.win.peek,
                inner.win.web_panel,
                inner.win.split.clone(),
                inner.win.focused_pane,
                inner.win.shown,
            )
        };
        if peek == Some(id) {
            self.show_peek(id);
        } else if panel == Some(id) {
            let width = self.lock().win.web_panel_width;
            self.show_web_panel(id, width);
        } else if let Some(tree) = split.filter(|t| t.contains(&id)) {
            self.show_split(&tree, focus);
        } else if shown == Some(id) {
            self.show_content(id);
        }
    }

    /// Make page `id`'s browser view and its window (hidden), loading `url`
    /// in `context` (`profile`'s). A `mini` window has its row and shows
    /// itself.
    fn build_content(
        &self,
        id: ContentId,
        url: &str,
        profile: Option<&crate::ContextProfile>,
        mut context: Option<RequestContext>,
        mini: bool,
    ) {
        let mut client = MagnetiteClient::content();
        let mut delegate = ContentViewDelegate::new(self.chrome_toolbar());
        let settings = BrowserSettings {
            // macOS draws its own link preview (`mac::set_status_pill`).
            chrome_status_bubble: if cfg!(target_os = "macos") {
                State::DISABLED
            } else {
                State::DEFAULT
            },
            ..Default::default()
        };
        // CEF makes no view in a context that is not initialised. Not a
        // panic: this also runs inside CEF's callback (`context_ready`).
        let mut extra_info = crate::tab_order::extra_info(self, id);
        let Some(view) = browser_view_create(
            Some(&mut client),
            Some(&CefString::from(url)),
            Some(&settings),
            extra_info.as_mut(),
            context.as_mut(),
            Some(&mut delegate),
        ) else {
            crate::trace(&format!("create_content #{id}: no browser view"));
            self.forget_content(id);
            self.emit(EngineEvent::ContentClosed { id });
            return;
        };
        // Before the lock below: the row reads the engine's state itself.
        let mini_chrome = if mini { self.mini_chrome(id) } else { None };
        let serial = self.next_serial();
        self.lock().contents.insert(
            id,
            ContentState {
                home: self.current_window(),
                window: None,
                view: PageView::Chromium(view.clone()),
                browser: None,
                shadow: None,
                profile: profile.map(|p| p.id.clone()).unwrap_or_default(),
                ephemeral: profile.is_some_and(|p| p.ephemeral),
                protected: profile.is_some_and(|p| p.protected),
                devtools: None,
                slot: None,
                tab_target: None,
                mini: mini_chrome,
                adopted: false,
                serial,
            },
        );

        let bounds = mini.then(|| self.mini_rect());
        let mut wd = ContentWindowDelegate::new(id, PageView::Chromium(view), None, bounds, serial);
        if mini {
            window_create_top_level(Some(&mut wd));
        } else {
            self.create_page_window(&mut wd);
        }
        crate::trace(&format!("create_content #{id} window created"));
    }

    /// Make a tab's page window. One made while the keyboard is in the
    /// web panel (a link in it opened the tab) leaves it there: on Windows
    /// a new window takes it while it is made, and an auto-closing panel
    /// would close (`panel_keeps_keyboard`).
    pub(crate) fn create_page_window(&self, delegate: &mut WindowDelegate) {
        without_keyboard(self.panel_keeps_keyboard(), || {
            window_create_top_level(Some(delegate));
        });
    }

    /// Whether pages made or shown now leave the keyboard in the web
    /// panel: on Windows while the panel has it (a link in it opened a
    /// tab, a key typed there chose one). Their windows are kept from
    /// taking it (`win::keep_keyboard`) and the pages are not focused.
    fn panel_keeps_keyboard(&self) -> bool {
        cfg!(target_os = "windows") && self.web_panel_focused()
    }

    /// CEF asks whether the tab an extension opens for `url`, from the page
    /// in `opener`, may come to us as a view. True for a page of ours (or
    /// a system page's shadow) and an address to show; the view follows at
    /// once (`adopt_extension_tab`). A tab without an address, which
    /// Chromium gives its new tab page, has one to show only where new tabs
    /// open an extension's page (`set_extension_new_tabs`): that page, which
    /// Chromium loads in it. An explicit `about:blank` is taken as a tab,
    /// so the extension can navigate the same Chromium tab later. `index`
    /// (-1: none) and `pinned` are what the extension asked for in `opener`'s window
    /// (`extension_tab_wishes`).
    pub(crate) fn expect_extension_tab(
        &self,
        opener: Option<&Browser>,
        url: String,
        background: bool,
        (index, pinned): (i32, bool),
    ) -> bool {
        let Some(ours) = self.tab_owner(opener) else {
            return false;
        };
        let url = if crate::stray::asks_new_tab_page(opener, &url) {
            let Some(page) = self.new_tab_page_beside(ours) else {
                return false;
            };
            page.url
        } else if extension_tab_opens_nothing(opener, &url) {
            return false;
        } else {
            url
        };
        self.lock().pending_tab = Some(PendingTab {
            url,
            background,
            by: OpenedBy::Extension(ExtensionTabPlace::new(ours, index, pinned)),
        });
        true
    }

    /// The page a new tab without an address shows in the profile of page
    /// `id`, where such tabs open an extension's page
    /// (`set_extension_new_tabs`).
    fn new_tab_page_beside(&self, id: ContentId) -> Option<crate::NewTabPage> {
        let profile = {
            let inner = self.lock();
            let page = inner
                .contents
                .get(&id)
                .filter(|_| inner.extension_new_tabs)?;
            crate::ContextProfile {
                id: page.profile.clone(),
                ephemeral: page.ephemeral,
                protected: page.protected,
            }
        };
        self.new_tab_page(Some(&profile))
    }

    /// Whether the tab the page in `opener` asks for, in front and showing
    /// `url`, comes to us as the page's own popup (`adopt_extension_tab`
    /// takes its view) and not as an address to open. The page then gets a
    /// window back, as in other browsers: one that gets none takes its
    /// popup for blocked, and some then go to the address themselves, so it
    /// opened twice (the ads in Google's results). Not for a page locked to
    /// its site, whose links open as a peek, unless it is a sign-in
    /// (`site_lock::is_authorization_request`) that has to report back to
    /// the page and no rule opens as an isolated tab (the app's route does
    /// that). Nor for a mini window, whose tabs open in the main window, or
    /// for a window without an address.
    pub(crate) fn expect_page_tab(&self, opener: Option<&Browser>, url: &str) -> bool {
        let Some(id) = self.content_id_for(opener) else {
            return false;
        };
        let sign_in = || {
            crate::site_lock::is_authorization_request(url)
                && !self.delegate.link_opens_isolated(self, id, url)
        };
        let locked = self.content_lock(id).is_some() && !sign_in();
        if crate::stray::opens_nothing(opener, url) || locked || self.is_mini(id) {
            return false;
        }
        self.lock().pending_tab = Some(PendingTab {
            url: url.to_string(),
            background: false,
            by: OpenedBy::Page(id),
        });
        true
    }

    /// No tab is expected any more: the popup asked about last was given
    /// up, or another one is asked about.
    pub(crate) fn forget_pending_tab(&self) {
        self.lock().pending_tab = None;
    }

    /// CEF made `view` for the tab an extension or the page itself opened
    /// from the page in `source`: it becomes a page of ours in a window of its own (hidden),
    /// in `source`'s profile, as `build_content` makes one. The extension
    /// holds this very tab, so nothing is loaded a second time and the id
    /// it got stays good. CEF needs the view in a window before this
    /// returns. False if no such tab is expected, or `source` is no page
    /// of ours any more: CEF then gives the view a window of its own.
    pub(crate) fn adopt_extension_tab(&self, source: &BrowserView, view: &BrowserView) -> bool {
        let (tab, opener, id) = {
            let mut inner = self.lock();
            let Some(tab) = inner.pending_tab.take() else {
                return false;
            };
            let mut target = View::from(source);
            let opener = (inner.contents.values())
                .find(|c| {
                    c.view.is(&mut target) || c.shadow.as_ref().is_some_and(|s| s.is(&mut target))
                })
                .map(|c| (c.profile.clone(), c.ephemeral, c.protected));
            let id = inner.next_id;
            inner.next_id += 1;
            (tab, opener, id)
        };
        let Some((profile, ephemeral, protected)) = opener else {
            return false;
        };
        crate::trace(&format!("adopted tab: content #{id}"));
        // Magnetite's CEF pins the tab in Chromium as the extension asked.
        if matches!(tab.by, OpenedBy::Extension(place) if place.pinned) {
            self.lock().pinned.insert(id);
        }
        let serial = self.next_serial();
        self.lock().contents.insert(
            id,
            ContentState {
                home: self.current_window(),
                window: None,
                view: PageView::Chromium(view.clone()),
                browser: None,
                shadow: None,
                profile: profile.clone(),
                ephemeral,
                protected,
                devtools: None,
                slot: None,
                tab_target: None,
                mini: None,
                adopted: false,
                serial,
            },
        );
        let mut wd =
            ContentWindowDelegate::new(id, PageView::Chromium(view.clone()), None, None, serial);
        self.create_page_window(&mut wd);
        self.emit(EngineEvent::ExtensionTabOpened {
            id,
            url: tab.url,
            background: tab.background,
            by: tab.by,
            context: profile,
        });
        true
    }

    /// The frame of the window page `id` lives in: the parent of the page's
    /// window, of its docked `DevTools` and of its device bar.
    pub(crate) fn home_frame(&self, id: ContentId) -> Option<Window> {
        let inner = self.lock();
        (inner.window(inner.home_of(id)))
            .and_then(|w| w.frame.as_ref())
            .map(|f| f.window.clone())
    }

    /// Run `f` in the window page `id` lives in (in the current one if that
    /// window is gone).
    pub(crate) fn at_home<R>(&self, id: ContentId, f: impl Fn() -> R) -> R {
        let home = self.lock().home_of(id);
        self.in_window(home, &f).unwrap_or_else(f)
    }

    /// Whether a page can move to another window as it is. It needs CEF to
    /// give a window another parent: on Linux that is Magnetite's CEF with
    /// `window-reparent.patch`. Without it a page that is to show in
    /// another window has to be closed and made again there.
    pub fn can_move_pages(&self) -> bool {
        crate::cef_app::can_reparent()
    }

    /// Whether page `id` can go to the window of page `other` in exchange
    /// for that one, without the user leaving the current window. On macOS
    /// a window on another desktop gets it only if Chromium alone attaches
    /// it (`show_page_window`): not a page from a mini window, whose frame
    /// Chromium does not know, or one that shows with more than itself
    /// (`alone` false: a peek, a responsive phone; docked `DevTools`, a
    /// device bar).
    pub fn can_hand_over(&self, id: ContentId, other: ContentId, alone: bool) -> bool {
        // A page still waiting for its profile's context shows later, as
        // one the user asked for (`context_ready`), and its window is not
        // known here yet.
        let made = |id| self.page_window(id).is_some();
        if !self.can_move_pages() || !made(id) || !made(other) {
            return false;
        }
        #[cfg(target_os = "macos")]
        {
            let here = self.in_window(self.content_window(other), || {
                (self.frame_window())
                    .is_some_and(|f| crate::mac::on_this_desktop(f.window_handle()))
            });
            if here == Some(true) {
                return true;
            }
            let inner = self.lock();
            crate::cef_app::moves_windows()
                && alone
                && (inner.docked.get(&id)).is_none_or(|d| d.separate && d.device.is_none())
                && inner.contents.get(&id).is_some_and(|c| !c.adopted)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = alone;
            true
        }
    }

    /// The window page `id` lives in.
    pub fn content_window(&self, id: ContentId) -> crate::WindowId {
        self.lock().home_of(id)
    }

    /// Page `id` is about to show in the current window. If it lives in
    /// another one it leaves that window, as a hidden page does, and lives
    /// here from now on: its page window gets this window's frame as its
    /// parent the next time it is shown.
    fn bring_home(&self, id: ContentId) {
        let (home, current) = {
            let mut inner = self.lock();
            // Still waiting for its profile's context: it is made here
            // (`context_ready`).
            let current = inner.current;
            if let Some(q) = inner.queued.iter_mut().find(|q| q.id == id) {
                q.home = current;
                return;
            }
            (inner.home_of(id), current)
        };
        if home == current {
            return;
        }
        self.hide_content(id);
        if let Some(c) = self.lock().contents.get_mut(&id) {
            c.home = current;
        }
    }

    /// Window `win` is about to close: its pages move to window `to`,
    /// hidden, and stay loaded; the notification panel goes with them.
    /// Where CEF cannot give a window another parent (`can_move_pages`),
    /// they close with the window and are made again when shown.
    pub(crate) fn leave_window(&self, win: crate::WindowId, to: crate::WindowId) {
        if !self.can_move_pages() {
            return;
        }
        let pages: Vec<ContentId> = {
            let mut inner = self.lock();
            let mut pages = Vec::new();
            for (id, c) in inner.contents.iter_mut().filter(|(_, c)| c.home == win) {
                if c.mini.is_some() {
                    // A window of its own: nothing to move.
                    c.home = to;
                } else {
                    pages.push(*id);
                }
            }
            pages
        };
        self.in_window(to, || {
            for id in pages {
                self.bring_home(id);
                // CEF gives a window its new parent when it is shown
                // (`window-reparent.patch`); macOS attaches it at its next
                // show (`keep_attached`).
                #[cfg(not(target_os = "macos"))]
                if let Some((window, _)) = self.content_handles(id) {
                    window.show();
                    self.show_docked(id, true);
                    self.hide_here(id);
                }
            }
        });
        let panel = {
            let mut inner = self.lock();
            let moves = inner.notifications_win == win;
            if moves {
                inner.notifications_win = to;
            }
            moves
        };
        if panel {
            self.place_notifications();
        }
    }

    /// Show the window of page `id` on top in the current window.
    fn show_page_window(&self, id: ContentId, window: &Window) {
        #[cfg(target_os = "macos")]
        if self.aside() {
            // A frame on another desktop: macOS goes there once a child
            // window is attached to it. Chromium waits with that until the
            // desktop shows, and `show` alone then puts nothing on screen
            // (`can_hand_over`).
            let elsewhere = (self.frame_window())
                .is_some_and(|f| !crate::mac::on_this_desktop(f.window_handle()));
            if elsewhere {
                window.show();
                return;
            }
            crate::mac::without_taking_focus(|| {
                show_in_place(window);
                self.keep_attached(id, window);
                window.bring_to_top();
            });
            return;
        }
        show_in_place(window);
        self.keep_attached(id, window);
        window.bring_to_top();
    }

    pub fn show_content(&self, id: ContentId) {
        self.bring_home(id);
        self.end_peek_if(|p| p == id);
        self.end_web_panel_if(|p| p == id);
        {
            let mut inner = self.lock();
            inner.win.split = None;
            inner.win.shown = Some(id);
            // It gets the keyboard (below), back from a web panel's strip too.
            #[cfg(target_os = "linux")]
            {
                inner.win.last_focused = Some(id);
            }
        }
        self.update_focus_ring(None);
        self.update_dividers(None);
        let rect = self.content_rect();
        let Some((window, view)) = self.content_handles(id) else {
            return;
        };
        self.place(id, &rect);
        let reshown = window.is_visible() == 0;
        let quiet = self.panel_keeps_keyboard();
        without_keyboard(quiet, || {
            self.show_page_window(id, &window);
            self.show_docked(id, true);
            self.update_grab_strip();
            self.place_floats();
        });
        #[cfg(target_os = "macos")]
        crate::mac::hide_status_pill();
        // On Linux before the keyboard goes to the page: under Wayland the
        // panel takes it when it is shown again.
        #[cfg(target_os = "linux")]
        {
            self.raise_web_panel(reshown);
            self.raise_hidden_sidebar(reshown);
        }
        if !quiet && !self.aside() {
            view.request_focus();
        }
        #[cfg(not(target_os = "linux"))]
        without_keyboard(quiet, || self.raise_web_panel(reshown));
        #[cfg(target_os = "macos")]
        self.raise_float_sidebar();
        self.raise_peek(reshown);
    }

    /// Show a split: every page of `tree` in its tile, `focus` focused.
    pub fn show_split(&self, tree: &SplitNode<ContentId>, focus: Option<ContentId>) {
        for id in tree.ids() {
            self.bring_home(id);
        }
        self.end_peek_if(|p| tree.contains(&p));
        self.end_web_panel_if(|p| tree.contains(&p));
        {
            let mut inner = self.lock();
            inner.win.split = Some(tree.clone());
            inner.win.shown = None;
            #[cfg(target_os = "linux")]
            if focus.is_some() {
                inner.win.last_focused = focus;
            }
        }
        self.layout_split(tree);
        let quiet = self.panel_keeps_keyboard();
        let reshown = without_keyboard(quiet, || {
            let mut reshown = false;
            for id in tree.ids() {
                if let Some((window, _)) = self.content_handles(id) {
                    reshown |= window.is_visible() == 0;
                    self.show_page_window(id, &window);
                    self.show_docked(id, true);
                }
            }
            self.update_dividers(Some(tree));
            self.update_grab_strip();
            self.place_floats();
            reshown
        });
        self.update_focus_ring(focus);
        #[cfg(target_os = "macos")]
        crate::mac::hide_status_pill();
        #[cfg(target_os = "linux")]
        {
            self.raise_web_panel(reshown);
            self.raise_hidden_sidebar(reshown);
        }
        if let Some((_, view)) = focus.and_then(|f| self.content_handles(f))
            && !quiet
            && !self.aside()
        {
            view.request_focus();
        }
        #[cfg(not(target_os = "linux"))]
        without_keyboard(quiet, || self.raise_web_panel(reshown));
        #[cfg(target_os = "macos")]
        self.raise_float_sidebar();
        self.raise_peek(reshown);
    }

    /// Pages were raised (`show_content`, `show_split`): an open peek goes
    /// back above them, with its backdrop and the keyboard. `reshown`: a
    /// page or panel was newly shown (`panel_stack::keep_above`).
    fn raise_peek(&self, reshown: bool) {
        // Its own statement: `content_handles` locks again.
        let peek = self.lock().win.peek;
        let Some(id) = peek else { return };
        let Some((window, view)) = self.content_handles(id) else {
            return;
        };
        #[cfg(target_os = "linux")]
        {
            // Under Wayland the backdrop goes above the pages first, then
            // the peek above the backdrop.
            let reshown = self.raise_peek_window(reshown) || reshown;
            crate::panel_stack::keep_above(&window, None, reshown);
            self.lift_over_peek_window(id, &window, reshown);
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = reshown;
            window.bring_to_top();
        }
        self.update_peek_backdrop();
        // The backdrop went above the peek's docked DevTools too.
        self.show_docked(id, true);
        #[cfg(target_os = "linux")]
        {
            self.lock().win.last_focused = Some(id);
        }
        if !self.aside() {
            view.request_focus();
        }
    }

    /// Under Wayland, after the backdrop was put above everything
    /// (`lifted`) and peek `id` in `window` above it: so are the peek's
    /// docked `DevTools`, and the notifications.
    #[cfg(target_os = "linux")]
    fn lift_over_peek_window(&self, id: ContentId, window: &Window, lifted: bool) {
        if !lifted || crate::cef_app::runs_on_x11() {
            return;
        }
        for docked in self.docked_windows(id) {
            crate::panel_stack::keep_above(&docked, Some(window), true);
        }
        let notifications = {
            let inner = self.lock();
            let here = inner.notifications_win == inner.current;
            inner.notifications.clone().filter(|_| here)
        };
        if let Some(notifications) = notifications {
            crate::panel_stack::keep_above(&notifications, None, true);
        }
    }

    /// Re-tile the visible split after its sizes changed (divider drag),
    /// without raising or refocusing anything.
    pub fn update_split(&self, tree: &SplitNode<ContentId>) {
        self.lock().win.split = Some(tree.clone());
        self.layout_split(tree);
        self.update_dividers(Some(tree));
        // The peek's dim and buttons follow the pages they are over.
        #[cfg(target_os = "linux")]
        self.sync_peek_backdrop();
        // The outline follows the resized page.
        let focus = self.lock().win.focused_pane;
        self.update_focus_ring(focus);
        // So does a find bar.
        self.place_find();
    }

    /// Place the pages of `tree` in the content area.
    pub(crate) fn layout_split(&self, tree: &SplitNode<ContentId>) {
        for (id, b) in tree.layout(self.split_area(), SPLIT_GAP) {
            self.place(id, &rect_of(b));
        }
    }

    /// The area a split fills, for turning divider drags into sizes.
    pub fn split_area(&self) -> Bounds {
        bounds_of(&self.content_rect())
    }

    /// Show `id` as a peek overlay: centred over the content area, above the
    /// panes. It stays until `hide_content`/`close_content`.
    pub fn show_peek(&self, id: ContentId) {
        self.bring_home(id);
        self.lock().win.peek = Some(id);
        let Some((window, view)) = self.content_handles(id) else {
            return;
        };
        self.place(id, &peek_rect(&self.content_rect()));
        // Under Wayland what is shown last lies on top: the backdrop first.
        #[cfg(target_os = "linux")]
        let backdrop = self.raise_peek_window(true);
        #[cfg(target_os = "linux")]
        if backdrop {
            window.hide();
        }
        self.show_page_window(id, &window);
        self.show_docked(id, true);
        self.update_peek_backdrop();
        self.place_floats();
        #[cfg(target_os = "linux")]
        self.lift_over_peek_window(id, &window, backdrop);
        if !self.aside() {
            view.request_focus();
        }
    }

    /// Dim the pages behind the open peek and show its buttons beside it.
    pub(crate) fn update_peek_backdrop(&self) {
        // Two statements: a guard taken inside a statement lives to its end,
        // and `frame_window` locks again.
        let peek = self.lock().win.peek;
        let frame = self.frame_window();
        let (Some(id), Some(frame)) = (peek, frame) else {
            return;
        };
        let Some((window, _)) = self.content_handles(id) else {
            return;
        };
        #[cfg(target_os = "macos")]
        crate::mac::show_peek_backdrop(
            frame.window_handle(),
            window.window_handle(),
            &self.content_rect(),
            &window.bounds(),
        );
        #[cfg(target_os = "windows")]
        crate::win::show_peek_backdrop(
            self.current_window(),
            frame.window_handle(),
            window.window_handle(),
            // Windows places its windows in pixels.
            &display_convert_screen_rect_to_pixels(Some(&self.content_rect())),
            &display_convert_screen_rect_to_pixels(Some(&window.bounds())),
        );
        #[cfg(target_os = "linux")]
        self.sync_peek_backdrop();
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let _ = (frame, window);
    }

    /// The peek page stops being a peek (closed, hidden, or now a tab) when
    /// `ends` says so for it.
    fn end_peek_if(&self, ends: impl FnOnce(ContentId) -> bool) {
        let ended = {
            let mut inner = self.lock();
            let peek = inner.win.peek.filter(|p| ends(*p));
            if peek.is_some() {
                inner.win.peek = None;
            }
            peek
        };
        // The keyboard, back from the web panel's strip, goes to the page
        // under it, not to the peek that goes away (`grip_returns_keyboard`).
        #[cfg(target_os = "linux")]
        if ended.is_some() && self.lock().win.last_focused == ended {
            let under = self.top_page_id();
            self.lock().win.last_focused = under;
        }
        let ended = ended.is_some();
        #[cfg(target_os = "macos")]
        if ended {
            crate::mac::hide_peek_backdrop();
            // A web panel's close button, gone under the peek, is back.
            self.show_dividers();
        }
        #[cfg(target_os = "windows")]
        if ended {
            crate::win::hide_peek_backdrop(self.current_window());
            // The web panel's grip, left out under the peek, is back.
            self.show_dividers();
        }
        #[cfg(target_os = "linux")]
        if ended {
            self.sync_peek_backdrop();
            // The web panel's close button, over the page again.
            self.sync_panel_close();
            self.raise_web_panel_after_map();
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        let _ = ended;
    }

    pub fn peek_content(&self) -> Option<ContentId> {
        self.lock().win.peek
    }

    /// The page shown as the current window's web panel.
    pub fn web_panel_content(&self) -> Option<ContentId> {
        self.lock().win.web_panel
    }

    /// Whether the keyboard is in the current window's web panel.
    pub fn web_panel_focused(&self) -> bool {
        // Its own statement: `content_handles` locks again.
        let panel = self.lock().win.web_panel;
        panel
            .and_then(|id| self.content_handles(id))
            .is_some_and(|(window, _)| window.is_active() != 0)
    }

    /// Show `id` as the window's web panel: over the pages, at the
    /// sidebar's edge of the page area, `width` points wide (none: the
    /// usual width), with the keyboard. The panel shown until now is
    /// hidden and stays loaded. It stays through tab and space changes,
    /// until `hide_content`/`close_content`.
    pub fn show_web_panel(&self, id: ContentId, width: Option<u32>) {
        self.bring_home(id);
        let before = {
            let mut inner = self.lock();
            let before = inner.win.web_panel.replace(id);
            inner.win.web_panel_width = width;
            // It gets the keyboard (below), and gets it back from its strip
            // (`grip_returns_keyboard`).
            #[cfg(target_os = "linux")]
            {
                inner.win.last_focused = Some(id);
            }
            before.filter(|b| *b != id)
        };
        // The panel shown until now goes once this one is over it (at the
        // end): the page area does not show through between the two, unless
        // this one has no window yet.
        let hide_before = || {
            let Some(before) = before else { return };
            // As a page again it has no shadow.
            #[cfg(target_os = "macos")]
            if let Some((window, _)) = self.content_handles(before) {
                crate::mac::round_window_corners(window.window_handle(), 10.0, false);
            }
            // No longer tied to the page it lay over (`end_web_panel_if`
            // no longer sees it as the panel).
            #[cfg(target_os = "linux")]
            if let (Some(window), Some(frame)) = (self.page_window(before), self.frame_window()) {
                crate::panel_stack::release(&window, &frame);
            }
            self.hide_here(before);
        };
        let Some((window, view)) = self.content_handles(id) else {
            hide_before();
            return;
        };
        self.place(id, &self.web_panel_window_place(width));
        // Its close button on the page behind the tabs takes clicks.
        #[cfg(not(target_os = "macos"))]
        self.apply_drag_regions();
        // A shadow sets it off from the page it lies on.
        #[cfg(target_os = "macos")]
        crate::mac::round_window_corners(window.window_handle(), 10.0, true);
        self.show_page_window(id, &window);
        // Its docked DevTools, and with them the dividers
        // (`show_dividers`): the grip at its edge among them.
        self.show_docked(id, true);
        #[cfg(target_os = "linux")]
        {
            // `KWin` ignores the size of a window it is still mapping, which
            // leaves a new panel as wide as the page it was made for.
            let win = self.current_window();
            Engine::post_delayed(
                Box::new(move || {
                    let engine = Engine::global();
                    engine.in_window(win, || {
                        let width = {
                            let inner = engine.lock();
                            (inner.win.web_panel == Some(id)).then_some(inner.win.web_panel_width)
                        };
                        if let Some(width) = width {
                            engine.place(id, &engine.web_panel_window_place(width));
                        }
                    });
                }),
                250,
            );
            crate::panel_stack::keep_above(&window, self.top_page().as_ref(), false);
            // Without the frame the panel reaches the window's edge, over
            // the hidden sidebar's zone.
            self.raise_hidden_sidebar(true);
        }
        hide_before();
        // Raised over by the panel: the find bar and the notifications.
        self.place_floats();
        // A floating sidebar that is out lies under the panel now, and its
        // page does not see the pointer leave when a click in it chose the
        // panel. It goes, or it would still count as out and come back over
        // the panel with the window's next move or resize
        // (`show_float_sidebar` follows the window). Linux keeps it above
        // the panel instead (`raise_hidden_sidebar`).
        #[cfg(target_os = "windows")]
        if self.float_sidebar_shown() {
            self.show_float_sidebar(false);
        }
        view.request_focus();
        self.raise_peek(true);
    }

    /// Pages were raised (`show_content`, `show_split`): an open web panel
    /// goes back above them, and its grip with it. `reshown`: one of them
    /// was newly shown (`panel_stack::keep_above`).
    fn raise_web_panel(&self, reshown: bool) {
        // Its own statement: `content_handles` locks again.
        let panel = self.lock().win.web_panel;
        let Some(id) = panel else { return };
        if let Some((window, _)) = self.content_handles(id) {
            #[cfg(target_os = "linux")]
            {
                self.lift_web_panel(id, &window, reshown);
                if reshown {
                    self.raise_web_panel_after_map();
                }
            }
            #[cfg(not(target_os = "linux"))]
            {
                let _ = reshown;
                window.bring_to_top();
            }
            // Its docked DevTools, and with them the dividers
            // (`show_dividers`): the grip at its edge among them.
            self.show_docked(id, true);
        }
    }

    /// The window the web panel is kept above: the page in front or, of a
    /// split, the pane with the keyboard, which is the one a window manager
    /// raises (the first pane, under the panel, until one has it).
    #[cfg(target_os = "linux")]
    pub(crate) fn top_page(&self) -> Option<Window> {
        self.page_window(self.top_page_id()?)
    }

    /// The page in front of the current window: the one shown alone or, of
    /// a split, the pane with the keyboard.
    pub(crate) fn top_page_id(&self) -> Option<ContentId> {
        let inner = self.lock();
        match inner.win.split.as_ref().filter(|t| t.pane_count() > 1) {
            Some(tree) => {
                let panes = tree.ids();
                // The panel itself may have the keyboard: then the pane
                // that had it last, or the first.
                #[cfg(target_os = "linux")]
                let last = inner.win.last_focused;
                #[cfg(not(target_os = "linux"))]
                let last = None;
                last.filter(|id| panes.contains(id))
                    .or(inner.win.focused_pane.filter(|id| panes.contains(id)))
                    .or_else(|| panes.first().copied())
            }
            None => inner.win.shown,
        }
    }

    /// The web panel `window` (page `id`) above the pages, and its docked
    /// `DevTools` and device bar above it. `reshown`: as for
    /// `panel_stack::keep_above`.
    #[cfg(target_os = "linux")]
    fn lift_web_panel(&self, id: ContentId, window: &Window, reshown: bool) {
        crate::panel_stack::keep_above(window, self.top_page().as_ref(), reshown);
        for docked in self.docked_windows(id) {
            crate::panel_stack::keep_above(&docked, Some(window), reshown);
        }
    }

    /// Page `id` got the keyboard: remembered for when the web panel's strip
    /// takes it (`grip_returns_keyboard`). Under X11 a click raised the page, and
    /// a window manager that does not keep transient windows above their
    /// parent then has it over the web panel.
    #[cfg(target_os = "linux")]
    pub(crate) fn keep_web_panel_above(&self, id: ContentId) {
        {
            let mut inner = self.lock();
            let before = inner.win.last_focused.replace(id);
            if before != Some(id) {
                inner.win.keyboard_before = Some((before, std::time::Instant::now()));
            }
        }
        if !crate::cef_app::runs_on_x11() {
            return;
        }
        // Under a peek it stays where it is.
        let panel = {
            let inner = self.lock();
            inner
                .win
                .web_panel
                .filter(|p| *p != id && inner.win.peek.is_none())
        };
        if let Some((panel, window)) = panel.and_then(|p| Some((p, self.page_window(p)?))) {
            self.lift_web_panel(panel, &window, false);
            // Tied to this pane now, the panel may lie under the other one.
            if self
                .lock()
                .win
                .split
                .as_ref()
                .is_some_and(|t| t.pane_count() > 1)
            {
                self.raise_web_panel_after_map();
            }
        }
    }

    /// Page `id` got the keyboard. On Windows a click into a page that was
    /// not active raises its window, over the web panel lying on it: the
    /// panel goes back above, with its grip and docked `DevTools`. Called
    /// once the click is done, so the page is raised by then.
    #[cfg(target_os = "windows")]
    pub(crate) fn keep_web_panel_above(&self, id: ContentId) {
        // Under a peek it stays where it is.
        let raise = {
            let inner = self.lock();
            (inner.win.web_panel).is_some_and(|p| p != id && inner.win.peek.is_none())
        };
        if raise {
            self.raise_web_panel(false);
        }
    }

    /// Under X11, after a page was newly shown, a peek ended, or a pane of
    /// a split got the keyboard. `KWin` finishes mapping a page after the
    /// panel was raised and then has it on top, and does not restack the
    /// panel for its new parent: the panel is raised once more when that is
    /// done, with what lies above the pages.
    #[cfg(target_os = "linux")]
    fn raise_web_panel_after_map(&self) {
        if !crate::cef_app::runs_on_x11() {
            return;
        }
        // In the window it was asked for, which may no longer be current.
        let win = self.current_window();
        Engine::post_delayed(
            Box::new(move || {
                let engine = Engine::global();
                engine.in_window(win, || engine.settle_web_panel());
            }),
            400,
        );
    }

    /// The raise of `raise_web_panel_after_map`, once the page is mapped.
    #[cfg(target_os = "linux")]
    fn settle_web_panel(&self) {
        let panel = {
            let inner = self.lock();
            inner.win.web_panel.filter(|_| inner.win.peek.is_none())
        };
        let Some((panel, window)) = panel.and_then(|p| Some((p, self.page_window(p)?))) else {
            return;
        };
        // The other panes first: the one the panel is tied to ends up above
        // them, and the panel above it.
        let split = {
            let inner = self.lock();
            (inner.win.split.as_ref())
                .filter(|t| t.pane_count() > 1)
                .map_or_else(Vec::new, SplitNode::ids)
        };
        for pane in split.into_iter().filter_map(|id| self.page_window(id)) {
            pane.bring_to_top();
        }
        crate::panel_stack::settle_above(&window, self.top_page().as_ref());
        for docked in self.docked_windows(panel) {
            docked.bring_to_top();
        }
        // Raised over by the page: the find bar and the notifications.
        self.place_floats();
    }

    /// The dividers were put above everything (`show_dividers`): the web
    /// panel goes above them again, so that only its own grip, which lies
    /// beside it, is in reach. Not under a peek, which is above them all, nor
    /// over another page in full screen.
    pub(crate) fn web_panel_above_dividers(&self) {
        let panel = {
            let inner = self.lock();
            let covering = inner.win.fullscreen_page;
            (inner.win.web_panel)
                .filter(|id| inner.win.peek.is_none() && covering.is_none_or(|page| page == *id))
        };
        let Some(id) = panel else { return };
        // Only the window: `show_docked` shows the dividers, and so comes
        // back here.
        if let Some((window, _)) = self.content_handles(id) {
            window.bring_to_top();
            // Its grip lies on the page beside it: right below the panel,
            // so above the pages, and below what is above the panel.
            #[cfg(target_os = "windows")]
            crate::win::put_panel_grip_below(window.window_handle());
        }
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    /// Where the open web panel lies over the pages, once it has a window
    /// (a page waiting for its profile has none yet).
    pub(crate) fn web_panel_bounds(&self) -> Option<Rect> {
        let width = {
            let inner = self.lock();
            let panel = inner.win.web_panel?;
            inner.contents.get(&panel)?.window.as_ref()?;
            inner.win.web_panel_width
        };
        Some(self.web_panel_place(width))
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    /// The grip at the web panel's edge was dragged to screen position
    /// `Move` (the panel follows), let go or double-clicked (the usual
    /// width again).
    pub(crate) fn web_panel_divider(&self, action: DividerAction) {
        match action {
            // The pointer stays in the middle of the grip.
            DividerAction::Move(pos) => {
                let wanted = self.web_panel_width_at(pos, WEB_PANEL_GRIP);
                self.resize_web_panel(u32::try_from(wanted.max(0)).ok(), false);
            }
            DividerAction::Equalize => self.resize_web_panel(None, true),
            DividerAction::Release => {
                let width = self.lock().win.web_panel_width;
                self.resize_web_panel(width, true);
            }
        }
    }

    /// Where the current window's web panel lies, `width` points wide (none:
    /// the usual width): at the page area's edge on the sidebar's side.
    pub(crate) fn web_panel_place(&self, width: Option<u32>) -> Rect {
        web_panel_rect(&self.content_rect(), width, self.sidebar_side())
    }

    /// Where the current window's web panel's window goes: its place, and on
    /// Linux its strip beyond (`web_panel_window_rect`).
    pub(crate) fn web_panel_window_place(&self, width: Option<u32>) -> Rect {
        web_panel_window_rect(&self.web_panel_place(width), self.sidebar_side())
    }

    /// The width a web panel has with the middle of its grip, `grip`
    /// points wide, at `x` on the screen: from the page area's edge on the
    /// sidebar's side to the grip.
    pub(crate) fn web_panel_width_at(&self, x: i32, grip: i32) -> i32 {
        let area = self.content_rect();
        match self.sidebar_side() {
            SidebarSide::Left => x - area.x - grip / 2,
            SidebarSide::Right => area.x + area.width - x - grip / 2,
        }
    }

    /// Make the open web panel `width` points wide, as far as its bounds
    /// allow (none: the usual width). `done` ends a drag: the width is
    /// reported, to be kept.
    pub fn resize_web_panel(&self, width: Option<u32>, done: bool) {
        let Some(id) = self.lock().win.web_panel else {
            return;
        };
        let (area, side) = (self.content_rect(), self.sidebar_side());
        // What it comes to within the bounds, so a drag past them does not
        // leave a width to drag back from.
        let width =
            width.and_then(|w| u32::try_from(web_panel_rect(&area, Some(w), side).width).ok());
        self.lock().win.web_panel_width = width;
        self.place(
            id,
            &web_panel_window_rect(&web_panel_rect(&area, width, side), side),
        );
        self.show_dividers();
        // The button of the page behind the tabs moved with it.
        #[cfg(not(target_os = "macos"))]
        self.apply_drag_regions();
        // A find bar over the panel, too.
        self.place_find();
        if done {
            self.emit(EngineEvent::WebPanelResized { id, width });
            // A drag or double click on the strip, which took the keyboard
            // or whose window a window manager gave it.
            #[cfg(target_os = "linux")]
            self.grip_returns_keyboard();
        }
    }

    /// The web panel's page stops being one (closed, hidden, or shown as a
    /// tab) when `ends` says so for it: it is a plain page window again.
    fn end_web_panel_if(&self, ends: impl FnOnce(ContentId) -> bool) {
        let ended = {
            let mut inner = self.lock();
            let ended = inner.win.web_panel.filter(|p| ends(*p));
            if ended.is_some() {
                inner.win.web_panel = None;
            }
            ended
        };
        #[cfg(target_os = "macos")]
        if let Some((window, _)) = ended.and_then(|id| self.content_handles(id)) {
            crate::mac::round_window_corners(window.window_handle(), 10.0, false);
        }
        #[cfg(target_os = "linux")]
        if let (Some((window, _)), Some(frame)) = (
            ended.and_then(|id| self.content_handles(id)),
            self.frame_window(),
        ) {
            crate::panel_stack::release(&window, &frame);
        }
        if ended.is_some() {
            // Its grip and button go with it.
            self.show_dividers();
            #[cfg(not(target_os = "macos"))]
            self.apply_drag_regions();
        }
    }

    /// Hide page `id` in the window it lives in.
    pub fn hide_content(&self, id: ContentId) {
        self.at_home(id, || self.hide_here(id));
    }

    fn hide_here(&self, id: ContentId) {
        self.end_find_for(id);
        self.end_peek_if(|p| p == id);
        self.end_web_panel_if(|p| p == id);
        // A split that loses a page is no longer on screen.
        let was_split = {
            let mut inner = self.lock();
            if inner.win.shown == Some(id) {
                inner.win.shown = None;
            }
            let was_split = inner.win.split.as_ref().is_some_and(|t| t.contains(&id));
            if was_split {
                inner.win.split = None;
            }
            was_split
        };
        if was_split {
            self.update_focus_ring(None);
            self.update_dividers(None);
        }
        #[cfg(target_os = "macos")]
        self.end_fullscreen_of(id);
        if let Some((window, _)) = self.content_handles(id) {
            window.hide();
            // Its popups and bubbles would stay on screen (`win::hide_owned`).
            #[cfg(target_os = "windows")]
            crate::win::hide_owned(window.window_handle());
        }
        self.show_docked(id, false);
    }

    pub fn close_content(&self, id: ContentId) {
        self.at_home(id, || self.end_peek_if(|p| p == id));
        self.close_docked(id);
        if let Some((window, _)) = self.content_handles(id) {
            window.close();
            return;
        }
        // Still waiting for its profile's context: no window will close, so
        // the page is forgotten and reported closed here.
        let queued = {
            let mut inner = self.lock();
            let before = inner.queued.len();
            inner.queued.retain(|q| q.id != id);
            inner.queued.len() != before
        };
        if queued {
            self.forget_content(id);
            self.emit(EngineEvent::ContentClosed { id });
        }
    }

    /// Everything the engine keeps about page `id` goes: its browser or
    /// window closed, or it never got one. Calls still waiting for the page
    /// get their error. Returns whether the page had a view. Never call it
    /// with the engine locked.
    fn forget_content(&self, id: ContentId) -> bool {
        // While it is still known: a private page's search is forgotten.
        self.end_find_for(id);
        // A page can close itself (`window.close()`) while it is the peek,
        // or while in its own full screen.
        self.at_home(id, || self.end_peek_if(|p| p == id));
        if self.at_home(id, || self.lock().win.fullscreen_page == Some(id)) {
            self.page_window_fullscreen(id, false);
        }
        // The window it was the web panel of.
        let mut panel_of = None;
        let (home, state, shares) = {
            let mut inner = self.lock();
            let shares = inner.shares.forget(id);
            inner.permission_requests.remove(&id);
            inner.locks.remove(&id);
            inner.mini_homes.remove(&id);
            inner.mini_profiles.remove(&id);
            inner.muted.remove(&id);
            inner.pinned.remove(&id);
            inner.mobile.remove(&id);
            let home = inner.home_of(id);
            if let Some(w) = inner.window_mut(home) {
                if w.web_panel == Some(id) {
                    w.web_panel = None;
                    panel_of = Some(home);
                }
                // Its window took the close button over it along.
                w.panel_close.take_if(|(host, _)| *host == id);
                if w.focused_pane == Some(id) {
                    w.focused_pane = None;
                }
                #[cfg(target_os = "linux")]
                w.last_focused.take_if(|f| *f == id);
                if w.shown == Some(id) {
                    w.shown = None;
                }
            }
            (home, inner.contents.remove(&id), shares)
        };
        if let Some(home) = panel_of {
            // A panel that closed itself: its grip and button go with it.
            self.in_window(home, || {
                self.show_dividers();
                #[cfg(not(target_os = "macos"))]
                self.apply_drag_regions();
            });
        }
        if matches!(&state, Some(c) if matches!(c.view, PageView::System(_))) {
            crate::system::backend::close(id);
        }
        // Its shadow goes with it, in the window it lived in.
        self.in_window(home, || self.update_page_shadows());
        // The tabs this page shared are no longer shared.
        self.emit_shares(shares);
        crate::devtools::page_closed(id);
        state.is_some()
    }

    pub fn content_load_url(&self, id: ContentId, url: &str) {
        // Not a click: no rule routes it (`take_app_load`).
        self.lock().app_loads.insert(id, std::time::Instant::now());
        // An address for the other engine: the page changes engine. A page
        // without a window yet is made for the address it has by then.
        let system = self.is_system_page(id);
        if self.page_window(id).is_some() && !self.is_mini(id) && system != self.wants_system(url) {
            self.change_engine(id, url);
        } else if system {
            crate::system::backend::load(id, url);
        } else if let Some(frame) = self.content_browser(id).and_then(|b| b.main_frame()) {
            frame.load_url(Some(&CefString::from(url)));
        } else if let Some(page) = self.lock().queued.iter_mut().find(|q| q.id == id) {
            // No window yet: it starts with this address.
            page.url = url.to_string();
        }
    }

    pub fn content_go_back(&self, id: ContentId) {
        if self.is_system_page(id) {
            crate::system::backend::go_back(id);
        } else if let Some(b) = self.content_browser(id) {
            b.go_back();
        }
    }
    pub fn content_go_forward(&self, id: ContentId) {
        if self.is_system_page(id) {
            crate::system::backend::go_forward(id);
        } else if let Some(b) = self.content_browser(id) {
            b.go_forward();
        }
    }
    /// The address `step` entries away from the current one in page `id`'s
    /// history: `-1` the page back would go to, `1` forward, `0` the page
    /// itself. `None` past either end, and where the engine does not tell
    /// (back and forward of a system page on Windows).
    pub fn content_history_url(&self, id: ContentId, step: i32) -> Option<String> {
        if self.is_system_page(id) {
            return crate::system::backend::history_url(id, step);
        }
        (self.content_history(id).into_iter())
            .find(|entry| entry.step == step)
            .map(|entry| entry.url)
    }
    /// Page `id`'s history, oldest first, the current entry included: what
    /// back's and forward's menus list. Only the entries next to the current
    /// one where the engine cannot go further at once (`content_go_to`), none
    /// where it does not tell (a system page on Windows).
    pub fn content_history(&self, id: ContentId) -> Vec<HistoryEntry> {
        if self.is_system_page(id) {
            return crate::system::backend::history(id);
        }
        let Some(host) = self.content_browser(id).and_then(|b| b.host()) else {
            return Vec::new();
        };
        let seen = Arc::new(Mutex::new(Vec::new()));
        // CEF visits the entries before it returns: on the UI thread, where
        // this runs, it does not post the visit.
        let mut visitor = HistoryVisitor::new(seen.clone());
        host.navigation_entries(Some(&mut visitor), 0);
        let entries = seen
            .lock()
            .map(|mut s| std::mem::take(&mut *s))
            .unwrap_or_default();
        let Some(current) = entries.iter().position(|(_, _, current)| *current) else {
            return Vec::new();
        };
        let far = crate::cef_app::can_go_to_offset();
        (entries.into_iter().enumerate())
            .filter_map(|(at, (url, title, _))| {
                let step = i32::try_from(at).ok()? - i32::try_from(current).ok()?;
                (far || step.abs() <= 1).then_some(HistoryEntry { step, url, title })
            })
            .collect()
    }
    /// Go `step` entries through page `id`'s history at once (negative:
    /// back), as a pick in back's or forward's menu does. Nothing happens
    /// for an entry the history does not have.
    pub fn content_go_to(&self, id: ContentId, step: i32) {
        if self.is_system_page(id) {
            crate::system::backend::go_to(id, step);
            return;
        }
        let Some(browser) = self.content_browser(id) else {
            return;
        };
        match step {
            -1 => browser.go_back(),
            1 => browser.go_forward(),
            _ if crate::cef_app::can_go_to_offset() => {
                let name = CefString::from(GO_TO_OFFSET_MESSAGE);
                let (Some(frame), Some(mut msg)) =
                    (browser.main_frame(), process_message_create(Some(&name)))
                else {
                    return;
                };
                if let Some(args) = msg.argument_list() {
                    args.set_int(0, step);
                }
                frame.send_process_message(ProcessId::BROWSER, Some(&mut msg));
            }
            _ => {}
        }
    }
    pub fn content_reload(&self, id: ContentId) {
        if self.is_system_page(id) {
            crate::system::backend::reload(id);
        } else if let Some(b) = self.content_browser(id) {
            b.reload();
        }
    }
    /// Load page `id` again past the cache: the page and what it loads are
    /// fetched anew, and the fresh files take the cached ones' place.
    /// Cookies, storage and other pages' files stay.
    pub fn content_hard_reload(&self, id: ContentId) {
        if self.is_system_page(id) {
            crate::system::backend::hard_reload(id);
        } else if let Some(b) = self.content_browser(id) {
            b.reload_ignore_cache();
        }
    }
    /// Print page `id`: Chromium's print preview over the page.
    pub fn content_print(&self, id: ContentId) {
        if let Some(host) = self.content_browser_host(id) {
            host.print();
        }
    }
    pub fn content_stop(&self, id: ContentId) {
        if self.is_system_page(id) {
            crate::system::backend::stop(id);
        } else if let Some(b) = self.content_browser(id) {
            b.stop_load();
        }
    }
    pub fn content_focus(&self, id: ContentId) {
        if let Some((_, view)) = self.content_handles(id) {
            view.request_focus();
        }
    }

    /// Colour of the space on screen (ARGB): outlines the focused split page.
    pub fn set_accent_color(&self, argb: u32) {
        let focus = {
            let mut inner = self.lock();
            if inner.win.accent_color == argb {
                return;
            }
            inner.win.accent_color = argb;
            inner.win.focused_pane
        };
        self.update_focus_ring(focus);
    }

    /// Outline page `focus` if it is part of the split on screen; every other
    /// page (and a page shown alone) has none.
    pub(crate) fn update_focus_ring(&self, focus: Option<ContentId>) {
        let (pages, accent) = {
            let mut inner = self.lock();
            let in_split = |id: ContentId| {
                inner
                    .win
                    .split
                    .as_ref()
                    .is_some_and(|t| t.pane_count() > 1 && t.contains(&id))
            };
            let focus = focus.filter(|f| in_split(*f));
            // This window's pages only: the others keep their rings.
            let pages: Vec<(Window, bool)> = inner
                .contents
                .iter()
                .filter(|(_, c)| c.home == inner.current)
                .filter_map(|(id, c)| Some((c.window.clone()?, Some(*id) == focus)))
                .collect();
            inner.win.focused_pane = focus;
            (pages, inner.win.accent_color)
        };
        #[cfg(target_os = "macos")]
        for (window, ring) in pages {
            // None around a page that covers the window.
            let ring = ring && !self.page_covers_window();
            crate::mac::set_focus_ring(window.window_handle(), ring.then_some(accent));
        }
        // One outline at most, a window of its own above the focused page.
        #[cfg(target_os = "windows")]
        {
            let focused = pages.iter().find(|(_, ring)| *ring);
            // A page of a split has the frame's corners, or none.
            let radius = if Self::page_frame_shows(&self.lock()) {
                Self::PAGE_RADIUS
            } else {
                0
            };
            crate::win::set_focus_ring(
                focused.map(|(window, _)| window.window_handle()),
                accent,
                radius,
            );
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let _ = (pages, accent);
    }

    /// Whether page `id`'s window is on screen.
    #[cfg(target_os = "macos")] // used by the picture-in-picture controls
    pub(crate) fn content_shown(&self, id: ContentId) -> bool {
        self.lock()
            .contents
            .get(&id)
            .and_then(|c| c.window.clone())
            .is_some_and(|w| w.is_visible() != 0)
    }

    /// Pages on screen that Chromium wrongly holds for covered, and so for
    /// hidden, come back to life (`mac::uncover_page`).
    #[cfg(target_os = "macos")]
    pub(crate) fn uncover_shown_pages(&self) {
        let shown: Vec<(ContentId, Window)> = (self.lock().contents.iter())
            .filter_map(|(id, c)| Some((*id, c.window.clone()?)))
            .collect();
        for (id, window) in shown {
            if window.is_visible() != 0 && crate::mac::uncover_page(window.window_handle()) {
                crate::trace(&format!(
                    "page #{id} was marked covered while on screen: mark removed"
                ));
            }
        }
    }

    /// Give page `id` keyboard focus (its window comes forward).
    pub fn focus_content(&self, id: ContentId) {
        if let Some((window, view)) = self.content_handles(id) {
            window.activate();
            view.request_focus();
        }
    }

    /// The window page `id` is in, once it has one.
    pub(crate) fn page_window(&self, id: ContentId) -> Option<Window> {
        self.lock().contents.get(&id)?.window.clone()
    }

    pub(crate) fn content_handles(&self, id: ContentId) -> Option<(Window, PageView)> {
        let inner = self.lock();
        let c = inner.contents.get(&id)?;
        Some((c.window.clone()?, c.view.clone()))
    }

    pub(crate) fn content_browser(&self, id: ContentId) -> Option<Browser> {
        self.lock()
            .contents
            .get(&id)
            .and_then(|c| c.browser.clone())
    }

    /// Which content window owns `browser`, by browser identifier.
    pub(crate) fn content_id_for(&self, browser: Option<&Browser>) -> Option<ContentId> {
        self.content_id_of(browser?.identifier())
    }

    /// The page whose browser has `identifier`.
    pub(crate) fn content_id_of(&self, identifier: i32) -> Option<ContentId> {
        self.lock()
            .contents
            .iter()
            .find(|(_, c)| {
                c.browser
                    .as_ref()
                    .is_some_and(|b| b.identifier() == identifier)
            })
            .map(|(id, _)| *id)
    }

    pub(crate) fn on_browser_created(&self, kind: Kind, browser: Option<&mut Browser>) {
        let Some(browser) = browser else { return };
        let mut browser = browser.clone();
        match kind {
            // Each goes to the window whose view it is. A sidebar made while
            // its window is still being built waits in that window.
            Kind::Sidebar | Kind::TopBar => {
                let view = browser_view_get_for_browser(Some(&mut browser)).map(|v| View::from(&v));
                let is = |v: &BrowserView| {
                    (view.clone())
                        .is_some_and(|mut target| View::from(v).is_same(Some(&mut target)) != 0)
                };
                let mut inner = self.lock();
                let mut unbuilt = None;
                for (_, w) in inner.windows_mut() {
                    match w.frame.as_mut() {
                        Some(f) if kind == Kind::Sidebar && is(&f.sidebar_view) => {
                            f.sidebar_browser = Some(browser);
                            return;
                        }
                        Some(f) if matches!(&f.top_bar_view, Some(v) if is(v)) => {
                            f.top_bar_browser = Some(browser);
                            return;
                        }
                        Some(f) if matches!(&f.dev_bar_view, Some(v) if is(v)) => {
                            f.dev_bar_browser = Some(browser);
                            return;
                        }
                        Some(f) if matches!(&f.cookie_bar_view, Some(v) if is(v)) => {
                            f.cookie_bar_browser = Some(browser);
                            return;
                        }
                        Some(_) => {}
                        None => unbuilt = Some(w),
                    }
                }
                if let (Kind::Sidebar, Some(w)) = (kind, unbuilt) {
                    w.pending_sidebar_browser = Some(browser);
                }
            }
            Kind::Overlay | Kind::DevTools => {}
            Kind::Stray => {
                crate::stray::hide(&browser);
                self.lock().foreign.insert(browser.identifier(), browser);
            }
            Kind::Content => {
                let Some(view) = browser_view_get_for_browser(Some(&mut browser)) else {
                    return;
                };
                let mut matched = None;
                let mut discarded = false;
                {
                    let mut inner = self.lock();
                    let mut target = View::from(&view);
                    for (id, c) in &mut inner.contents {
                        if c.view.is(&mut target) {
                            // A second browser in the same view: Chromium
                            // discarded the page (`chrome.tabs.discard`) and
                            // put an empty one in its place.
                            discarded = c.browser.replace(browser.clone()).is_some();
                            matched = Some(*id);
                            break;
                        }
                    }
                    // Muted before it had a browser (`content_set_muted`).
                    if matched.is_some_and(|id| inner.muted.contains(&id))
                        && let Some(host) = browser.host()
                    {
                        host.set_audio_muted(1);
                    }
                }
                // Asked to be shown as on a phone before it had a browser.
                if let Some(id) = matched.filter(|id| self.lock().mobile.contains(id)) {
                    self.apply_mobile_view(id, true);
                }
                if let Some(id) = matched {
                    self.tell_pinned_on_create(id, &browser);
                }
                match matched {
                    // Not at once: Chromium is still at it, and the answer
                    // closes the page.
                    Some(id) if discarded => Self::post(Box::new(move || {
                        Self::global().emit(EngineEvent::ContentDiscarded { id });
                    })),
                    Some(id) => self.emit(EngineEvent::ContentCreated { id }),
                    // None of our pages: a page's popup window.
                    None => {
                        self.lock().foreign.insert(browser.identifier(), browser);
                    }
                }
            }
        }
    }

    pub(crate) fn on_browser_closed(&self, kind: Kind, browser: Option<&Browser>) {
        if let Some(b) = browser {
            self.forget_loaded_url(b.identifier());
            let mut inner = self.lock();
            inner.ui_reloads.remove(&b.identifier());
            inner.foreign.remove(&b.identifier());
        }
        if self.on_devtools_closed(browser) || kind != Kind::Content {
            return;
        }
        let Some(id) = self.content_id_for(browser) else {
            return;
        };
        self.forget_content(id);
        self.emit(EngineEvent::ContentClosed { id });
    }
}

wrap_browser_view_delegate! {
    pub(crate) struct ContentViewDelegate {
        toolbar: bool,
    }
    impl ViewDelegate {
        /// Chrome toolbars exist only once the view is inside a window; attach
        /// ours from a posted task (doing it re-entrantly crashes).
        fn on_window_changed(&self, view: Option<&mut View>, added: ::std::os::raw::c_int) {
            if added == 0 {
                return;
            }
            let Some(view) = view else { return };
            let Some(bv) = view.as_browser_view() else { return };
            let shown = self.toolbar;
            Engine::post(Box::new(move || attach_toolbar(&bv, shown)));
        }
    }
    impl BrowserViewDelegate {
        // Always there: extension popups anchor to it (see `attach_toolbar`).
        fn chrome_toolbar_type(&self, _bv: Option<&mut BrowserView>) -> ChromeToolbarType {
            ChromeToolbarType::NORMAL
        }
        fn browser_runtime_style(&self) -> RuntimeStyle { RuntimeStyle::CHROME }
        fn delegate_for_popup_browser_view(
            &self,
            _browser_view: Option<&mut BrowserView>,
            _settings: Option<&BrowserSettings>,
            _client: Option<&mut Client>,
            is_devtools: ::std::os::raw::c_int,
        ) -> Option<BrowserViewDelegate> {
            if is_devtools != 0 {
                return Some(crate::devdock::DevToolsViewDelegate::new());
            }
            // An extension's tab, or a page's, becomes a page like this
            // one; a page's popup window keeps CEF's default view.
            let engine = Engine::global();
            let tab = engine.lock().pending_tab.is_some();
            tab.then(|| ContentViewDelegate::new(engine.chrome_toolbar()))
        }
        fn on_popup_browser_view_created(
            &self,
            browser_view: Option<&mut BrowserView>,
            popup_browser_view: Option<&mut BrowserView>,
            is_devtools: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            // DevTools dock beside the page unless the user wants Chromium's
            // own window. An extension's tab, or a page's, becomes a page of ours. A
            // page's popup window (the only other popup that gets here, see
            // on_before_popup) gets CEF's default window.
            match (is_devtools != 0, browser_view, popup_browser_view) {
                (true, Some(source), Some(tools)) => i32::from(Engine::global().dock_devtools(source, tools)),
                (false, Some(source), Some(tab)) => i32::from(Engine::global().adopt_extension_tab(source, tab)),
                _ => 0,
            }
        }
    }
}

/// Whether a page's window has the system's own close, minimize and zoom
/// buttons: a mini window (`mini`) on macOS. Elsewhere its row has a close
/// button, and a tab's page window has none at all.
const fn has_system_buttons(mini: bool) -> bool {
    mini && cfg!(target_os = "macos")
}

wrap_window_delegate! {
    pub(crate) struct ContentWindowDelegate {
        id: ContentId,
        view: PageView,
        // A system page's Chromium tab for extensions, under its view.
        shadow: Option<BrowserView>,
        // Where a mini window opens; `None` for a tab's page window.
        mini: Option<Rect>,
        // The making of the page this window belongs to (`ContentState`).
        serial: u64,
    }
    impl ViewDelegate {
        // Views gives a window its theme's background again on each theme
        // change. On Linux a page window's background is see-through where
        // the CEF can do it: beside a web panel's page, under its strip
        // (`panel_close.rs`), the page under the panel shows. Elsewhere the
        // page covers the window. Not a mini window: a window of its own.
        fn on_theme_changed(&self, view: Option<&mut View>) {
            #[cfg(target_os = "linux")]
            if let Some(view) = view
                && self.mini.is_none()
                && crate::cef_app::clear_pages()
            {
                view.set_background_color(0);
            }
            #[cfg(not(target_os = "linux"))]
            let _ = view;
        }
    }
    impl PanelDelegate {}
    impl WindowDelegate {
        fn on_window_created(&self, window: Option<&mut Window>) {
            let Some(window) = window else { return };
            crate::trace(&format!("content window #{} on_window_created", self.id));
            // Vertical box: [toolbar row, if any] + browser view (flex).
            let layout = window
                .set_to_box_layout(Some(&BoxLayoutSettings { horizontal: 0, cross_axis_alignment: AxisAlignment::STRETCH, ..Default::default() }))
                .expect("content layout");
            let engine = Engine::global();
            match &self.view {
                PageView::Chromium(view) => {
                    let mut v = View::from(view);
                    window.add_child_view(Some(&mut v));
                    layout.set_flex_for_view(Some(&mut v), 1);
                }
                // The system's own view is laid over the window below,
                // once the window has its corners. Under it, at most, the
                // page's Chromium tab for extensions (`shadow.rs`).
                PageView::System(_) => {
                    if let Some(shadow) = &self.shadow {
                        let mut v = View::from(shadow);
                        window.add_child_view(Some(&mut v));
                        layout.set_flex_for_view(Some(&mut v), 1);
                    }
                }
            }
            crate::trace(&format!("content window #{} view added", self.id));
            let row = {
                let mut inner = engine.lock();
                let c = inner.contents.get_mut(&self.id);
                c.and_then(|c| {
                    c.window = Some(window.clone());
                    c.mini.as_ref().map(|m| m.row.clone())
                })
            };
            // Shown pages get the keyboard from us, never from AppKit's
            // key view loop (it reads as a Tab press into the page).
            #[cfg(target_os = "macos")]
            crate::mac::no_key_loop_focus(window.window_handle());
            // A mini window: its row above the page (added after the page,
            // which must be the window's first Chrome-style view), and it
            // shows itself, in front, with the keyboard in the page.
            if let Some(bounds) = &self.mini {
                if let Some(row) = row {
                    window.add_child_view_at(Some(&mut View::from(&row)), 0);
                }
                crate::mini::colour_window(window);
                window.set_bounds(Some(bounds));
                #[cfg(target_os = "macos")]
                {
                    crate::mac::round_window_corners(window.window_handle(), 10.0, true);
                    crate::mac::zoom_without_fullscreen(window.window_handle());
                }
                #[cfg(target_os = "windows")]
                crate::win::round_window_corners(window.window_handle(), true);
                window.show();
                window.activate();
                self.view.request_focus();
                return;
            }
            // Hidden until the app activates the tab.
            window.set_bounds(Some(&engine.content_rect()));
            #[cfg(target_os = "macos")]
            crate::mac::round_window_corners(
                window.window_handle(),
                f64::from(engine.corner_radius(self.id)),
                false,
            );
            #[cfg(target_os = "windows")]
            {
                crate::win::round_window_corners(window.window_handle(), false);
                crate::win::clip_page(window.window_handle(), engine.corner_radius(self.id));
            }
            #[cfg(target_os = "macos")]
            crate::mac::pin_window(window.window_handle());
            if let PageView::System(id) = &self.view {
                crate::system::backend::attach(*id, window.window_handle());
            }
            show_in_place(window);
            window.hide();
        }
        fn on_window_destroyed(&self, _window: Option<&mut Window>) {
            let engine = Engine::global();
            // Only the page this window was made for. One that changed its
            // engine lives on in another window, or waits for its profile's
            // context without any state: what the engine keeps for it
            // (lock, mute, its place on screen) stays.
            let own = (engine.lock().contents.get(&self.id)).is_some_and(|c| c.serial == self.serial);
            if own && engine.forget_content(self.id) {
                engine.emit(EngineEvent::ContentClosed { id: self.id });
            }
        }
        fn parent_window(
            &self,
            _window: Option<&mut Window>,
            _is_menu: Option<&mut ::std::os::raw::c_int>,
            _can_activate_menu: Option<&mut ::std::os::raw::c_int>,
        ) -> Option<Window> {
            // A mini window is a window of its own.
            if self.mini.is_some() {
                return None;
            }
            // Asked again whenever the window is shown (magnetite-cef,
            // `window-reparent.patch`): a page moves with its answer.
            Engine::global().home_frame(self.id)
        }
        // A theme change resets the colours of a mini window's address field.
        fn on_theme_colors_changed(&self, window: Option<&mut Window>, _chrome_theme: ::std::os::raw::c_int) {
            if let (Some(_), Some(window)) = (&self.mini, window) {
                crate::mini::colour_window(window);
            }
        }
        fn initial_bounds(&self, _window: Option<&mut Window>) -> Rect {
            self.mini.clone().unwrap_or_else(|| Engine::global().content_rect())
        }
        // On Linux CEF gives a window that cannot resize its first size as
        // its minimum and maximum. Chromium's Wayland backend enforces them
        // on every later set_bounds, and under X11 the window manager does
        // (they are the window's size hints): a page would keep its first
        // size, in a split and as a web panel too. A frameless child window
        // has no resize handles anyway.
        fn can_resize(&self, _window: Option<&mut Window>) -> ::std::os::raw::c_int { (self.mini.is_some() || cfg!(target_os = "linux")).into() }
        // Chromium takes a page's window into the page's own full screen
        // and back; the page then takes its place again, and under Wayland
        // the main window follows (`fullscreen.rs`). Posted: on macOS
        // Chromium is still putting the window back here, at the size it had
        // in full screen. A mini window is a window of its own, until its
        // page becomes a tab's.
        fn on_window_fullscreen_transition(&self, window: Option<&mut Window>, is_completed: ::std::os::raw::c_int) {
            // A mini window's green button zooms again after its page's own
            // full screen, which had to change that.
            #[cfg(target_os = "macos")]
            if let Some(window) = window.as_ref().filter(|w| w.is_fullscreen() == 0)
                && is_completed != 0
                && self.mini.is_some()
            {
                crate::mac::zoom_without_fullscreen(window.window_handle());
            }
            if is_completed == 0 {
                return;
            }
            let Some(window) = window else { return };
            let (id, fullscreen) = (self.id, window.is_fullscreen() != 0);
            Engine::post(Box::new(move || {
                let engine = Engine::global();
                if !engine.is_mini(id) {
                    engine.page_window_fullscreen(id, fullscreen);
                }
            }));
        }
        // A web panel's strip stays along the window's far edge, and a peek's
        // dim covers the window, also when the window manager chose the
        // size. Posted: this runs inside the call that sized the window.
        fn on_window_bounds_changed(&self, _window: Option<&mut Window>, _new_bounds: Option<&Rect>) {
            #[cfg(target_os = "linux")]
            {
                let id = self.id;
                Engine::post(Box::new(move || {
                    let engine = Engine::global();
                    engine.fit_panel_strip(id);
                    engine.sync_peek_backdrop();
                }));
            }
        }
        // A tab's page that loses the keyboard may get it back by itself
        // (`page_keyboard.rs`). Posted: the frame is activated in this turn
        // if the keyboard only moves to the sidebar.
        fn on_window_activation_changed(&self, _window: Option<&mut Window>, active: ::std::os::raw::c_int) {
            #[cfg(target_os = "linux")]
            if active == 0 && self.mini.is_none() {
                let id = self.id;
                let place = crate::page_keyboard::KeyboardPlace::Page(id);
                Engine::post(Box::new(move || Engine::global().lost_keyboard(place)));
            }
            #[cfg(not(target_os = "linux"))]
            let _ = active;
        }
        fn can_minimize(&self, _window: Option<&mut Window>) -> ::std::os::raw::c_int { self.mini.is_some().into() }
        // On macOS a mini window has the system's buttons, in its row.
        fn can_maximize(&self, _window: Option<&mut Window>) -> ::std::os::raw::c_int { has_system_buttons(self.mini.is_some()).into() }
        fn is_frameless(&self, _window: Option<&mut Window>) -> ::std::os::raw::c_int { 1 }
        fn with_standard_window_buttons(&self, _window: Option<&mut Window>) -> ::std::os::raw::c_int { has_system_buttons(self.mini.is_some()).into() }
        fn titlebar_height(&self, _window: Option<&mut Window>, height: Option<&mut f32>) -> ::std::os::raw::c_int {
            let Some(h) = height.filter(|_| has_system_buttons(self.mini.is_some())) else { return 0 };
            #[allow(clippy::cast_precision_loss)] // a small whole number
            let row = crate::mini::ROW_HEIGHT as f32;
            *h = row;
            1
        }
        fn can_close(&self, _window: Option<&mut Window>) -> ::std::os::raw::c_int { 1 }
        fn on_key_event(&self, _window: Option<&mut Window>, event: Option<&KeyEvent>) -> ::std::os::raw::c_int {
            let Some(shortcut) = event.and_then(crate::keys::any_shortcut) else { return 0 };
            Engine::global().emit(EngineEvent::Shortcut { from: Some(self.id), shortcut });
            1
        }
        // Not key, yet clickable at once: the first press is a real click
        // (macOS would otherwise spend it on activating the window).
        fn accepts_first_mouse(&self, _window: Option<&mut Window>) -> State { State::ENABLED }
        fn window_runtime_style(&self) -> RuntimeStyle {
            // A Chromium view needs a window of Chrome's style.
            match (&self.view, &self.shadow) {
                (PageView::Chromium(_), _) | (_, Some(_)) => RuntimeStyle::CHROME,
                (PageView::System(_), None) => RuntimeStyle::ALLOY,
            }
        }
        // Mini windows are windows of their own on the desktop.
        fn linux_window_properties(&self, _window: Option<&mut Window>, properties: Option<&mut LinuxWindowProperties>) -> ::std::os::raw::c_int {
            crate::frame::set_linux_window_properties(properties)
        }
    }
}

/// The usual width of a web panel: about a phone's, which most sites lay
/// out for.
const WEB_PANEL_WIDTH: i32 = 420;
/// The narrowest a web panel is dragged to.
const WEB_PANEL_MIN: i32 = 280;
/// The least of the page behind a web panel that stays in sight.
const WEB_PANEL_REST: i32 = 80;
/// Width of the grip beside a web panel's far edge: the native divider on
/// macOS and Windows, the strip in the panel's window on Linux
/// (`panel_close.rs`).
pub(crate) const WEB_PANEL_GRIP: i32 = 8;
/// Where the grip to resize web panel `panel` lies on macOS and Windows: a
/// strip beside its far edge from the sidebar's `side`, over the page.
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(crate) fn web_panel_grip(panel: &Rect, side: SidebarSide) -> Rect {
    Rect {
        x: match side {
            SidebarSide::Left => panel.x + panel.width,
            SidebarSide::Right => panel.x - WEB_PANEL_GRIP,
        },
        width: WEB_PANEL_GRIP,
        ..panel.clone()
    }
}

/// A web panel's place: the full height of the content area, at the edge
/// the sidebar is on (`side`), `width` points wide (none: the usual width)
/// as far as the area has the room.
pub(crate) fn web_panel_rect(area: &Rect, width: Option<u32>, side: SidebarSide) -> Rect {
    let width = width.map_or(WEB_PANEL_WIDTH, |w| i32::try_from(w).unwrap_or(i32::MAX));
    let width = (width.max(WEB_PANEL_MIN))
        .min(area.width - WEB_PANEL_REST)
        .max(1);
    Rect {
        x: match side {
            SidebarSide::Left => area.x,
            SidebarSide::Right => area.x + area.width - width,
        },
        width,
        ..area.clone()
    }
}

/// Where the window of a web panel in `panel` (`web_panel_rect`) goes, the
/// sidebar on its `side`: on Linux the strip to resize it is part of it,
/// beyond its far edge.
pub(crate) fn web_panel_window_rect(panel: &Rect, side: SidebarSide) -> Rect {
    let strip = if cfg!(target_os = "linux") {
        WEB_PANEL_GRIP
    } else {
        0
    };
    Rect {
        x: match side {
            SidebarSide::Left => panel.x,
            SidebarSide::Right => panel.x - strip,
        },
        width: panel.width + strip,
        ..panel.clone()
    }
}

/// Show a page's window, or one that goes with it, where Magnetite is: on
/// macOS CEF's own `show` brings the app in front of the others with the
/// window, and pages are shown again without anyone asking for them too
/// (after a sync round, say). What should come to the front says so itself
/// (`Engine::activate_frame`, `Engine::focus_content`).
pub(crate) fn show_in_place(window: &Window) {
    #[cfg(target_os = "macos")]
    if !crate::mac::app_is_active() {
        if window.is_visible() == 0 {
            crate::mac::show_window_of(window.window_handle(), true);
        }
        return;
    }
    window.show();
}

/// Run `f`, which makes or shows a page's window and what goes with it
/// (docked `DevTools`, the find bar). With `quiet` (`panel_keeps_keyboard`)
/// none of them takes the keyboard, as on Windows a window does when it is
/// made and when Views shows it.
fn without_keyboard<R>(quiet: bool, f: impl FnOnce() -> R) -> R {
    #[cfg(target_os = "windows")]
    if quiet {
        return crate::win::keep_keyboard(f);
    }
    let _ = quiet;
    f()
}

/// 86% of the content area, centred.
pub(crate) fn peek_rect(area: &Rect) -> Rect {
    // Room on both sides for the peek's button column.
    // In a narrow area it keeps half of it.
    let w = (area.width * 86 / 100)
        .min(area.width - 2 * 52)
        .max(area.width / 2);
    let h = area.height * 90 / 100;
    Rect {
        x: area.x + (area.width - w) / 2,
        y: area.y + (area.height - h) / 2,
        width: w,
        height: h,
    }
}

/// Width the hidden toolbar is laid out at: narrow, so its extension
/// buttons (where popups anchor) sit near the page's top corner on the
/// side of Magnetite's own extension buttons.
const HIDDEN_TOOLBAR_WIDTH: i32 = 400;
/// Chromium's toolbar height, to shift it just out of sight.
const TOOLBAR_HEIGHT: i32 = 40;

/// Lay out `row`, the hidden toolbar's row: its box at the left, near the
/// sidebar's extension buttons, or with the top bar on at the right, below
/// the top bar's. Popups open next to the button they came from.
fn align_hidden_toolbar(row: &Panel, top_bar: bool) {
    row.set_to_box_layout(Some(&BoxLayoutSettings {
        horizontal: 1,
        main_axis_alignment: if top_bar {
            AxisAlignment::END
        } else {
            AxisAlignment::START
        },
        ..Default::default()
    }));
    row.layout();
}

impl Engine {
    /// Move every page's hidden toolbar to the side the extension buttons
    /// are on now (`align_hidden_toolbar`).
    pub(crate) fn align_hidden_toolbars(&self) {
        let top_bar = self.top_bar_visible();
        let windows: Vec<Window> = (self.lock().contents.values())
            .filter_map(|c| c.window.clone())
            .collect();
        for window in windows {
            // A shown toolbar is a plain view, the hidden one's row a panel.
            if let Some(row) = window.child_view_at(0).and_then(|v| v.as_panel()) {
                align_hidden_toolbar(&row, top_bar);
            }
        }
    }
}

/// Put page `view`'s Chrome toolbar into its window: a row above the page
/// when `shown`, else out of sight. Runs from a posted task, once the view
/// is in its window.
fn attach_toolbar(view: &BrowserView, shown: bool) {
    let Some(mut toolbar) = view.chrome_toolbar() else {
        return;
    };
    let Some(window) = view.window() else { return };
    toolbar.set_visible(1);
    if shown {
        window.add_child_view_at(Some(&mut toolbar), 0);
        window.layout();
        return;
    }
    // Not shown, but extension popups and Chrome's bubbles still
    // anchor to it. It stays in the window's own views (Chromium tears
    // it down with the window; elsewhere, closing crashes): a row one
    // point tall above the page holds a narrow box, so the toolbar's
    // buttons sit near a top corner of the page, and the box shifts
    // the toolbar up just out of sight. (Panels fill their children,
    // hence boxes instead of plain bounds.)
    let Some(row) = panel_create(Some(&mut ToolbarHost::new(1))) else {
        return;
    };
    align_hidden_toolbar(&row, Engine::global().top_bar_visible());
    let mut row_view = View::from(&row);
    window.add_child_view_at(Some(&mut row_view), 0);
    let Some(holder) = panel_create(Some(&mut ToolbarHost::new(HIDDEN_TOOLBAR_WIDTH))) else {
        return;
    };
    let mut holder_view = View::from(&holder);
    row.add_child_view(Some(&mut holder_view));
    holder.set_to_box_layout(Some(&BoxLayoutSettings {
        horizontal: 0,
        cross_axis_alignment: AxisAlignment::STRETCH,
        inside_border_insets: Insets {
            top: -TOOLBAR_HEIGHT - 1,
            left: 0,
            bottom: 0,
            right: 0,
        },
        ..Default::default()
    }));
    holder.add_child_view(Some(&mut toolbar));
    #[cfg(target_os = "linux")]
    let strip = Engine::global().panel_strip_room(&window);
    #[cfg(not(target_os = "linux"))]
    let strip = (0, 0);
    lay_out_page_window(&window, view, strip);
}

/// Lay out page window `window` around its page `view`: a box down the
/// window, the page filling what its toolbar's row leaves, and `strip` (left,
/// right) points beside the page for a web panel's strip on Linux
/// (`panel_close.rs`). The hidden toolbar's row would show as a line along
/// the page's top edge (white on Windows): then the box starts one point
/// higher, so the row sits just above the window and the page fills it from
/// its first row.
pub(crate) fn lay_out_page_window(window: &Window, view: &BrowserView, strip: (i32, i32)) {
    let hidden_toolbar = window.child_view_at(0).and_then(|v| v.as_panel()).is_some();
    if let Some(layout) = window.set_to_box_layout(Some(&BoxLayoutSettings {
        horizontal: 0,
        cross_axis_alignment: AxisAlignment::STRETCH,
        inside_border_insets: Insets {
            top: if hidden_toolbar { -1 } else { 0 },
            left: strip.0,
            bottom: 0,
            right: strip.1,
        },
        ..Default::default()
    })) {
        layout.set_flex_for_view(Some(&mut View::from(view)), 1);
    }
    window.layout();
}

// A box one point tall, `width` wide, around the hidden toolbar.
wrap_panel_delegate! {
    struct ToolbarHost {
        width: i32,
    }
    impl ViewDelegate {
        // An empty size would mean "as big as the toolbar inside".
        fn preferred_size(&self, _view: Option<&mut View>) -> Size {
            Size { width: self.width, height: 1 }
        }
    }
    impl PanelDelegate {}
}

wrap_navigation_entry_visitor! {
    // Collects a page's history, in order: each entry's address, its title
    // and whether it is the current one (`content_history`).
    struct HistoryVisitor {
        seen: Arc<Mutex<Vec<(String, String, bool)>>>,
    }
    impl NavigationEntryVisitor {
        fn visit(&self, entry: Option<&mut NavigationEntry>, current: ::std::os::raw::c_int, _index: ::std::os::raw::c_int, _total: ::std::os::raw::c_int) -> ::std::os::raw::c_int {
            let Some(entry) = entry else { return 1 };
            let url = CefString::from(&entry.url()).to_string();
            let title = CefString::from(&entry.title()).to_string();
            if let Ok(mut seen) = self.seen.lock() {
                seen.push((url, title, current != 0));
            }
            1
        }
    }
}

/// An explicitly requested blank extension tab has a browser of its own,
/// which the extension may navigate later. Do not change the blank-page
/// policy for a page's popup or a stray window.
fn extension_tab_opens_nothing(opener: Option<&Browser>, url: &str) -> bool {
    url != "about:blank" && crate::stray::opens_nothing(opener, url)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SidebarSide::{Left, Right};

    #[test]
    fn an_explicit_blank_extension_tab_is_kept() {
        // The requested browser is adopted, rather than declined as empty.
        assert!(!extension_tab_opens_nothing(None, "about:blank"));
        assert!(!crate::stray::asks_new_tab_page(None, "about:blank"));
        // Empty and implicit new-tab-page requests keep their old policy.
        assert!(extension_tab_opens_nothing(None, ""));
        assert!(extension_tab_opens_nothing(None, "chrome://newtab/"));
        assert!(crate::stray::asks_new_tab_page(None, "chrome://newtab/"));
        assert!(!extension_tab_opens_nothing(None, "https://example.org/"));
        // The separate page-popup and stray-window policy remains unchanged.
        assert!(crate::stray::opens_nothing(None, "about:blank"));
    }

    #[test]
    fn a_peek_fits_a_narrow_area() {
        let width = |width| {
            let area = Rect {
                x: 0,
                y: 0,
                width,
                height: 800,
            };
            peek_rect(&area).width
        };
        assert_eq!(width(1000), 860);
        assert_eq!(width(400), 296);
        assert_eq!(width(72), 36);
    }

    #[test]
    fn a_web_panel_keeps_to_its_bounds() {
        let area = |width| Rect {
            x: 200,
            y: 10,
            width,
            height: 800,
        };
        let width = |area_width, asked| web_panel_rect(&area(area_width), asked, Left).width;
        assert_eq!(width(1000, None), WEB_PANEL_WIDTH);
        assert_eq!(width(1000, Some(600)), 600);
        // Not narrower than a page can be used at, …
        assert_eq!(width(1000, Some(10)), WEB_PANEL_MIN);
        // … and some of the page behind stays in sight.
        assert_eq!(width(1000, Some(5000)), 1000 - WEB_PANEL_REST);
        assert_eq!(width(300, None), 300 - WEB_PANEL_REST);
        assert_eq!(web_panel_rect(&area(1000), None, Left).x, 200);
        // With the sidebar on the right, at the area's right edge.
        let right = web_panel_rect(&area(1000), Some(500), Right);
        assert_eq!((right.x, right.width), (200 + 1000 - 500, 500));
    }
}
