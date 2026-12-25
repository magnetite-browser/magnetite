//! The engine facade and its shared state.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use cef::wrapper::message_router::BrowserSideRouter;
use cef::*;

use crate::config::EngineConfig;
use crate::content::ContentState;
use crate::events::{ContentId, EngineEvent};
use crate::frame::FrameState;

/// Implemented by the application. All methods run on the CEF UI thread.
pub trait EngineDelegate: Send + Sync + 'static {
    fn on_event(&self, engine: &Engine, event: EngineEvent);
    /// A command from one of Magnetite's own pages (`window.magnetiteQuery`);
    /// `origin` is the URL that page was loaded from (`magnetite://ui/...`),
    /// so the app can keep some commands to one page. Returns the response JSON or
    /// an error message.
    fn on_ui_query(&self, engine: &Engine, origin: &str, request: &str) -> Result<String, String>;
    /// Whether a link the user clicked in page `from` to `url` opens as a
    /// new isolated tab (a rule for its site, Settings → Links): then the
    /// page stays, and the app hears `OpenIsolatedRequested` instead. Asked
    /// on the UI thread before the page leaves, for a click or a script's
    /// navigation with the user's gesture, never for what Magnetite itself
    /// loads (`content_load_url`). No by default.
    fn link_opens_isolated(&self, _engine: &Engine, _from: ContentId, _url: &str) -> bool {
        false
    }
}

/// Browser context a page runs in, for pages outside the default context.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextProfile {
    pub id: String,
    /// In memory only: logins and storage are gone when Magnetite quits.
    pub ephemeral: bool,
    /// Websites in it get protection against fingerprinting
    /// (`fingerprint.rs`).
    pub protected: bool,
}

/// Identifies one of Magnetite's main windows (a frame with its sidebar
/// and pages).
pub type WindowId = u32;

/// What belongs to one main window. The engine works on one window at a
/// time, the current one (`Inner::win`); the others wait in `Inner::parked`
/// (`Engine::enter`).
pub(crate) struct WindowState {
    pub frame: Option<FrameState>,
    pub sidebar_visible: bool,
    /// The sidebar browser is created while the frame window is still being
    /// built; it is parked here until `FrameState` exists.
    pub pending_sidebar_browser: Option<Browser>,
    /// The visible split (two or more pages), if any.
    pub split: Option<magnetite_core::split::SplitNode<ContentId>>,
    /// Content window shown as a peek overlay, if any.
    pub peek: Option<ContentId>,
    /// Content window shown as a web panel: over the pages, at the
    /// sidebar's edge of the page area, if any.
    pub web_panel: Option<ContentId>,
    /// The width asked for the web panel, in points; none: the usual.
    pub web_panel_width: Option<u32>,
    /// The close button of the web panel outside macOS, and the page whose
    /// window it is an overlay of (`panel_close.rs`).
    pub panel_close: Option<(ContentId, OverlayController)>,
    /// The dim behind the open peek and its buttons under X11, overlays of
    /// the windows behind it (`peek_backdrop.rs`).
    #[cfg(target_os = "linux")]
    pub peek_backdrop: Option<crate::peek_backdrop::Backdrop>,
    /// The same as one window over the page area under Wayland.
    #[cfg(target_os = "linux")]
    pub peek_window: Option<crate::peek_backdrop::PeekWindow>,
    /// The strip beyond a floating web panel's far edge on Linux, to resize
    /// it, and the panel whose window it is an overlay of, on the side away
    /// from the sidebar's (none while no panel is open): one per window,
    /// moved to the panel that opens (`panel_close.rs`).
    #[cfg(target_os = "linux")]
    pub panel_strip: Option<(BrowserView, Option<crate::panel_close::StripPlace>)>,
    /// The page or panel that had the keyboard last, on Linux.
    #[cfg(target_os = "linux")]
    pub last_focused: Option<ContentId>,
    /// The page, panel or docked `DevTools` that had the keyboard when
    /// another program took it, until the frame gets it back
    /// (`page_keyboard.rs`).
    #[cfg(target_os = "linux")]
    pub keyboard_left: Option<crate::page_keyboard::KeyboardPlace>,
    /// The page, panel or docked `DevTools` that lost the keyboard last,
    /// wherever it went: it gets it back after a divider drag
    /// (`keyboard_back`).
    #[cfg(target_os = "linux")]
    pub keyboard_lost: Option<crate::page_keyboard::KeyboardPlace>,
    /// When the keyboard last went to another page or panel by itself (a
    /// click into it), and where it was before (`panel_strip_pressed`).
    #[cfg(target_os = "linux")]
    pub keyboard_before: Option<(Option<ContentId>, std::time::Instant)>,
    /// The page last shown alone (`show_content`) and not hidden since.
    pub shown: Option<ContentId>,
    /// Last draggable regions reported by the sidebar page (its own
    /// coordinates: the body's).
    pub sidebar_drag: Vec<DraggableRegion>,
    /// Last draggable regions reported by the top bar page (window coordinates).
    pub top_bar_drag: Vec<DraggableRegion>,
    /// Last draggable regions reported by the developer bar page (its own
    /// coordinates). On Windows it drags the window while it is at the
    /// window's top, with the window's buttons (`CaptionButtons.tsx`).
    pub dev_bar_drag: Vec<DraggableRegion>,
    /// Last draggable regions reported by the cookie bar page, as
    /// `dev_bar_drag`.
    pub cookie_bar_drag: Vec<DraggableRegion>,
    /// The developer bar shows above this window's pages
    /// (`set_dev_bar_visible`).
    pub dev_bar_visible: bool,
    /// The cookie bar shows above this window's pages
    /// (`set_cookie_bar_visible`).
    pub cookie_bar_visible: bool,
    /// The split view's dividers as last laid out (`update_dividers`),
    /// shown together with the docked DevTools' ones (`show_dividers`).
    pub split_dividers: Vec<magnetite_core::split::Divider>,
    /// Background of the page area (ARGB), for windows drawn in its gaps.
    pub chrome_color: u32,
    /// The sidebar floating over the pages while the docked one is hidden.
    pub float_bar: Option<crate::floatbar::FloatBar>,
    /// The top bar floating over the pages while it hides itself
    /// (`floattop.rs`).
    pub float_top: Option<crate::floattop::FloatTop>,
    /// The window over the hidden top bar's hover zone, under Wayland
    /// (`edge.rs`).
    #[cfg(target_os = "linux")]
    pub top_edge: Option<crate::edge::EdgeWindow>,
    /// The window over the hidden sidebar's hover zone, under Wayland
    /// (`edge.rs`).
    #[cfg(target_os = "linux")]
    pub edge: Option<crate::edge::EdgeWindow>,
    /// Space colour (ARGB): the outline of the focused page in a split.
    pub accent_color: u32,
    /// The page of the split on screen that has the keyboard.
    pub focused_pane: Option<ContentId>,
    /// Where the window is: as it was asked to open (`create_frame`), then
    /// as last reported (`EngineEvent::FramePlaced`).
    pub placement: Option<crate::WindowPlacement>,
    /// How often its bounds changed: they are read for `placement` once
    /// this stays the same for a moment (`frame_bounds_changed`).
    pub bounds_changes: u64,
    /// The page in its own full screen (`fullscreen.rs`).
    pub fullscreen_page: Option<ContentId>,
    /// The window went into full screen for that page (macOS, Wayland),
    /// and leaves it with the page.
    pub fullscreen_for_page: bool,
    /// The window is still on its way into full screen for that page.
    #[cfg(target_os = "macos")]
    pub fullscreen_arriving: bool,
    /// The window hides once it is out of full screen
    /// (`leave_fullscreen_to_hide`).
    #[cfg(target_os = "macos")]
    pub hide_after_fullscreen: Option<HideWindow>,
    /// The window is on its way into full screen or out of it.
    #[cfg(target_os = "macos")]
    pub fullscreen_moving: bool,
    /// When the window was asked into full screen, while it has not started
    /// yet (`Engine::announce_fullscreen`).
    #[cfg(target_os = "macos")]
    pub fullscreen_announced: Option<std::time::Instant>,
}

/// Which way a window hides that has to leave full screen first.
#[cfg(target_os = "macos")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HideWindow {
    /// The last window was closed (`Engine::hide_frame`).
    Closed,
    /// Only out of sight, with the private space (`Engine::hide_window`).
    OutOfSight,
}

impl WindowState {
    /// A window that has no frame yet.
    pub(crate) fn new() -> Self {
        Self {
            frame: None,
            sidebar_visible: true,
            pending_sidebar_browser: None,
            split: None,
            peek: None,
            web_panel: None,
            web_panel_width: None,
            panel_close: None,
            #[cfg(target_os = "linux")]
            peek_backdrop: None,
            #[cfg(target_os = "linux")]
            peek_window: None,
            #[cfg(target_os = "linux")]
            panel_strip: None,
            #[cfg(target_os = "linux")]
            last_focused: None,
            #[cfg(target_os = "linux")]
            keyboard_before: None,
            #[cfg(target_os = "linux")]
            keyboard_left: None,
            #[cfg(target_os = "linux")]
            keyboard_lost: None,
            shown: None,
            sidebar_drag: Vec::new(),
            top_bar_drag: Vec::new(),
            dev_bar_drag: Vec::new(),
            cookie_bar_drag: Vec::new(),
            dev_bar_visible: false,
            cookie_bar_visible: false,
            split_dividers: Vec::new(),
            focused_pane: None,
            float_bar: None,
            float_top: None,
            #[cfg(target_os = "linux")]
            top_edge: None,
            #[cfg(target_os = "linux")]
            edge: None,
            accent_color: 0xFF78_82FF,
            chrome_color: 0xFF1B_1B1E,
            placement: None,
            bounds_changes: 0,
            fullscreen_page: None,
            fullscreen_for_page: false,
            #[cfg(target_os = "macos")]
            fullscreen_arriving: false,
            #[cfg(target_os = "macos")]
            hide_after_fullscreen: None,
            #[cfg(target_os = "macos")]
            fullscreen_moving: false,
            #[cfg(target_os = "macos")]
            fullscreen_announced: None,
        }
    }
}

pub(crate) struct Inner {
    /// The current window's state: what every call that names no window
    /// works on.
    pub win: WindowState,
    /// The current window's id.
    pub current: WindowId,
    /// The other windows.
    pub parked: HashMap<WindowId, WindowState>,
    /// The id the next window gets.
    pub next_window: WindowId,
    pub contents: HashMap<ContentId, ContentState>,
    pub next_id: ContentId,
    pub router: Option<Arc<BrowserSideRouter>>,
    pub quitting: bool,
    /// The last window was closed and Magnetite goes on without one
    /// (macOS, `Engine::hide_frame`).
    pub frame_hidden: bool,
    /// Content windows locked to a host (pinned tabs, favorites): user
    /// navigations to another host are redirected to the application.
    pub locks: HashMap<ContentId, String>,
    /// Pages Magnetite itself just asked to load an address
    /// (`content_load_url`), and when: Chromium gives such a load the
    /// user's gesture, but it is no click to route (`take_app_load`).
    pub app_loads: HashMap<ContentId, std::time::Instant>,
    /// Which parts of Chromium's password manager and autofill are on
    /// (`autofill.rs`), for the profiles made from now on.
    pub autofill: crate::AutofillPrefs,
    /// Where downloads go (`downloads.rs`), for the profiles made from
    /// now on.
    pub downloads: crate::DownloadPrefs,
    /// The zoom, in percent, every site starts with (`site.rs`), for the
    /// profiles made from now on.
    pub default_zoom: u32,
    /// Spell check and the languages websites are asked for
    /// (`languages.rs`), for the profiles made from now on.
    pub languages: crate::LanguagePrefs,
    /// Light or dark as the user chose (`set_color_mode`).
    pub color_mode: crate::ColorMode,
    /// The order of cameras and microphones (`device_order.rs`), for the
    /// profiles made from now on.
    pub device_order: crate::DeviceOrder,
    /// Third-party cookies are blocked (`cookies.rs`), for the profiles
    /// made from now on.
    pub block_third_party_cookies: bool,
    /// Direct connections are limited to the browser's own route
    /// (`direct.rs`), for the profiles made from now on.
    pub direct_connections_limited: bool,
    /// Pages the app muted. Kept here because a page gets its browser a
    /// moment after it is asked for: the mute is applied once it has one.
    pub muted: HashSet<ContentId>,
    /// Pages whose tab is pinned in Chromium, as told to it or heard from
    /// it (`pinning.rs`). Kept for a page that has no browser yet, too.
    pub pinned: HashSet<ContentId>,
    /// The places of the pages among the tabs (`tab_order.rs`).
    pub tab_order: crate::tab_order::TabOrder,
    /// Which tabs pages capture (`tabshare.rs`).
    pub shares: crate::tabshare::Shares,
    /// Pages shown as on a phone (`set_mobile_view`). Kept here for the
    /// same reason, and to give it back after device mode.
    pub mobile: HashSet<ContentId>,
    /// When one of our own pages was last reloaded after its renderer died,
    /// by browser identifier (`may_reload_ui`).
    pub ui_reloads: HashMap<i32, std::time::Instant>,
    /// One CEF request context (cookies, storage, extensions) per profile id.
    pub contexts: HashMap<String, RequestContext>,
    /// Browsers in windows Chromium made, not we: a page's popup window,
    /// an extension's pop-up window. `quit` closes them; each one left open
    /// would keep the app running.
    pub foreign: HashMap<i32, Browser>,
    /// The tab of an extension that CEF hands over next (`content.rs`).
    pub pending_tab: Option<crate::content::PendingTab>,
    /// Keeps the watches on each profile's Chromium preferences alive
    /// (`extensions::watch_pins`, `autofill::watch`).
    pub pref_watches: Vec<Registration>,
    /// Profile ids whose context Chromium has finished making: only then
    /// can a browser be made in it (`context_ready`).
    pub ready_contexts: HashSet<String>,
    /// Pages asked for while their profile's context was still being made
    /// (`create_content`); they get their window once it is ready.
    pub queued: Vec<crate::content::QueuedContent>,
    /// Runtime override of `EngineConfig::chrome_toolbar` (settings change).
    pub chrome_toolbar: bool,
    /// A tab an extension asks for without an address opens the new tab
    /// page of an extension (`set_extension_new_tabs`).
    pub extension_new_tabs: bool,
    /// The top bar is on (`set_top_bar_visible`).
    pub top_bar_visible: bool,
    /// The top bar hides itself while it is on, and floats over the pages
    /// when the pointer comes to the window's top edge
    /// (`set_top_bar_auto_hide`).
    pub top_bar_auto_hide: bool,
    /// When the frame around the pages shows (`set_page_frame`).
    pub page_frame: crate::PageFrame,
    /// Where DevTools open, and the docked ones per page.
    pub devtools_dock: crate::DevToolsDock,
    pub docked: HashMap<ContentId, crate::devdock::DockedDevTools>,
    /// The panel `DevTools` that are opening show first, per page.
    pub pending_panels: HashMap<ContentId, crate::DevPanel>,
    /// The docked DevTools' size the user dragged, per side.
    pub devtools_size: crate::DevToolsSize,
    /// The device device mode used last (`device.rs`), to start with next.
    pub last_device: Option<crate::device::DeviceConfig>,
    /// The open overlay window (capture tool), if any.
    pub overlay: Option<Window>,
    /// The overlay is the quick search: a window of its own, not the frame's.
    pub overlay_detached: bool,
    /// The quick search opened while another app was in front: closing it
    /// without a pick gives that app the keyboard back (`close_overlay`).
    pub quick_from_outside: bool,
    /// Spaces a mini window offers to open its page in, `(id, title)`
    /// (`set_mini_spaces`).
    pub mini_spaces: Vec<(String, String)>,
    /// The space a mini window being made names in "Open in" instead of
    /// the first of `mini_spaces` (`create_mini`), until its row takes it.
    pub mini_homes: HashMap<crate::ContentId, String>,
    /// The profile each mini window names before "Open in"
    /// (`set_mini_profiles`).
    pub mini_profiles: HashMap<crate::ContentId, crate::MiniProfile>,
    /// The notification panel (`notifications.rs`), once made.
    pub notifications: Option<Window>,
    /// Its height as its page asked.
    pub notifications_height: i32,
    /// The window the notification panel is in.
    pub notifications_win: WindowId,
    /// Where the notification panel sits (`set_notifications_corner`).
    pub notifications_corner: crate::NotificationsCorner,
    /// The find bar (`find.rs`).
    pub find: crate::find::FindState,
    /// Origins seen per profile id this session (clear site data).
    pub origins: HashMap<String, std::collections::BTreeSet<String>>,
    /// The address each window's page was loaded from, by browser
    /// identifier. The bridge names a page by it (`router::query_origin`):
    /// the address a page shows can change without anything being loaded.
    pub loaded_urls: HashMap<i32, String>,
    /// Permission requests per page window this session (site panel): the
    /// origin of the page when it was asked, the origin that asked, and what
    /// for. The first keeps a page from listing what an earlier page in the
    /// same tab asked for.
    pub permission_requests:
        HashMap<ContentId, std::collections::BTreeSet<(String, String, crate::PermissionKind)>>,
    /// Width of the docked sidebar (Settings → Appearance).
    pub sidebar_width: i32,
    /// The side of the window the docked sidebar is on (`set_sidebar_side`).
    pub sidebar_side: crate::SidebarSide,
    /// How long the pointer rests in the hidden sidebar's hover zone before
    /// the floating sidebar slides out, in milliseconds (`set_hover_delay`).
    pub hover_delay_ms: u32,
    /// The hover zone's width in points, 0 for the window's own
    /// (`set_hover_distance`).
    pub hover_distance: u32,
    /// The height of the top bar's hover zone in points, 0 for the window's
    /// own (`set_top_bar_hover_distance`).
    pub top_hover_distance: u32,
    /// The floating sidebar and top bar slide out before they hide
    /// (`set_float_animations`).
    pub float_animations: bool,
    /// In which window's hover zone the pointer rests and since when, while
    /// that window's floating sidebar waits for the hover delay
    /// (`pointer_at_edge`).
    pub edge_arrived: Option<(WindowId, std::time::Instant)>,
    /// The same for the hover zone of the top bar that hides itself.
    pub top_arrived: Option<(WindowId, std::time::Instant)>,
    /// Installed extensions per profile (`extensions.rs`).
    pub extensions: crate::extensions::ExtensionCache,
    /// The sites whose pages the system's engine shows (`system.rs`).
    pub system_sites: Vec<String>,
    /// The serial the next page made gets (`ContentState::serial`).
    pub next_serial: u64,
}

impl Inner {
    /// Window `id`'s state, current or parked.
    pub(crate) fn window(&self, id: WindowId) -> Option<&WindowState> {
        if id == self.current {
            Some(&self.win)
        } else {
            self.parked.get(&id)
        }
    }

    pub(crate) fn window_mut(&mut self, id: WindowId) -> Option<&mut WindowState> {
        if id == self.current {
            Some(&mut self.win)
        } else {
            self.parked.get_mut(&id)
        }
    }

    /// Every window with its id, the current one first.
    pub(crate) fn windows_mut(&mut self) -> impl Iterator<Item = (WindowId, &mut WindowState)> {
        std::iter::once((self.current, &mut self.win))
            .chain(self.parked.iter_mut().map(|(id, w)| (*id, w)))
    }

    /// The window page `id` lives in (the current one for a page unknown).
    pub(crate) fn home_of(&self, id: ContentId) -> WindowId {
        self.contents.get(&id).map_or(self.current, |c| c.home)
    }
}

impl Inner {
    /// Window `id` is the current one now; `engine` notes it for
    /// `Engine::current_window`.
    pub(crate) fn set_current(&mut self, engine: &Engine, id: WindowId) -> WindowId {
        engine
            .current
            .store(id, std::sync::atomic::Ordering::Relaxed);
        std::mem::replace(&mut self.current, id)
    }
}

/// The running engine: one global instance (`Engine::global`).
pub struct Engine {
    pub(crate) inner: Mutex<Inner>,
    /// `Inner::current` again, to read without the lock (`current_window`):
    /// events are sent from code that holds it.
    pub(crate) current: std::sync::atomic::AtomicU32,
    pub(crate) delegate: Arc<dyn EngineDelegate>,
    pub(crate) config: EngineConfig,
}

static ENGINE: OnceLock<Engine> = OnceLock::new();

impl Engine {
    /// Make the global instance; `run` calls this once, before CEF starts.
    pub(crate) fn init(config: EngineConfig, delegate: Arc<dyn EngineDelegate>) {
        let engine = Engine {
            inner: Mutex::new(Inner {
                win: WindowState::new(),
                current: 1,
                parked: HashMap::new(),
                next_window: 2,
                contents: HashMap::new(),
                next_id: 1,
                router: None,
                quitting: false,
                frame_hidden: false,
                locks: HashMap::new(),
                app_loads: HashMap::new(),
                autofill: crate::AutofillPrefs::default(),
                downloads: crate::DownloadPrefs::default(),
                default_zoom: 100,
                languages: crate::LanguagePrefs::default(),
                color_mode: crate::ColorMode::default(),
                device_order: crate::DeviceOrder::default(),
                block_third_party_cookies: true,
                direct_connections_limited: false,
                muted: HashSet::new(),
                pinned: HashSet::new(),
                tab_order: crate::tab_order::TabOrder::default(),
                shares: crate::tabshare::Shares::default(),
                mobile: HashSet::new(),
                ui_reloads: HashMap::new(),
                contexts: HashMap::new(),
                foreign: HashMap::new(),
                pending_tab: None,
                pref_watches: Vec::new(),
                ready_contexts: HashSet::new(),
                queued: Vec::new(),
                chrome_toolbar: config.chrome_toolbar,
                extension_new_tabs: false,
                top_bar_visible: false,
                top_bar_auto_hide: false,
                page_frame: crate::PageFrame::default(),
                devtools_dock: crate::DevToolsDock::default(),
                docked: HashMap::new(),
                pending_panels: HashMap::new(),
                devtools_size: crate::DevToolsSize::default(),
                last_device: None,
                overlay: None,
                overlay_detached: false,
                quick_from_outside: false,
                mini_spaces: Vec::new(),
                mini_homes: HashMap::new(),
                mini_profiles: HashMap::new(),
                notifications: None,
                notifications_height: 0,
                notifications_win: 1,
                notifications_corner: crate::NotificationsCorner::default(),
                find: crate::find::FindState::default(),
                origins: HashMap::new(),
                loaded_urls: HashMap::new(),
                permission_requests: HashMap::new(),
                sidebar_width: config.sidebar_width,
                sidebar_side: crate::SidebarSide::default(),
                hover_delay_ms: 0,
                hover_distance: 0,
                top_hover_distance: 0,
                float_animations: true,
                edge_arrived: None,
                top_arrived: None,
                extensions: crate::extensions::ExtensionCache::default(),
                system_sites: Vec::new(),
                next_serial: 0,
            }),
            current: std::sync::atomic::AtomicU32::new(1),
            delegate,
            config,
        };
        // Only the first call counts.
        let _ = ENGINE.set(engine);
    }

    /// The engine instance, once `init` made it.
    pub fn try_global() -> Option<&'static Engine> {
        ENGINE.get()
    }

    /// The engine instance. Panics before `init`.
    pub fn global() -> &'static Engine {
        ENGINE.get().expect("engine not initialised")
    }

    pub fn config(&self) -> &EngineConfig {
        &self.config
    }

    /// Deliver an event to the delegate on the next message-loop iteration,
    /// so delegates are never called while an engine API call is on the
    /// stack (which would deadlock their own state locks).
    #[allow(clippy::unused_self)] // an Engine method like its siblings
    ///
    /// The delegate hears of it in the window that is current now: an event
    /// from a window in the background is handled there.
    pub(crate) fn emit(&self, event: EngineEvent) {
        #[cfg(target_os = "macos")]
        if let EngineEvent::Shortcut { shortcut, .. } = &event {
            self.keep_window_for(*shortcut);
        }
        let win = self.current_window();
        Self::post(Box::new(move || {
            let engine = Engine::global();
            let mut event = Some(event);
            let handle = || {
                if let Some(event) = event.take() {
                    engine.delegate.on_event(engine, event);
                }
            };
            // A window closed in the meantime: the current one hears of it.
            if engine.in_window(win, handle).is_none()
                && let Some(event) = event
            {
                engine.delegate.on_event(engine, event);
            }
        }));
    }

    pub(crate) fn lock(&self) -> MutexGuard<'_, Inner> {
        lock(&self.inner)
    }

    /// The current window's frame, once it exists.
    pub(crate) fn frame_window(&self) -> Option<Window> {
        self.lock().win.frame.as_ref().map(|f| f.window.clone())
    }

    /// Run `f` on the CEF UI thread (from any thread). Used by background
    /// workers to hand results back to the application.
    pub fn post(f: Box<dyn FnOnce() + Send>) {
        post_to(ThreadId::UI, f);
    }

    /// Whether the page of browser `id`, one of ours whose renderer just
    /// died, should be loaded again: not when the last reload was under ten
    /// seconds ago, so a page that dies while loading is not reloaded forever.
    pub(crate) fn may_reload_ui(&self, id: i32) -> bool {
        let now = std::time::Instant::now();
        let mut inner = self.lock();
        let recent = inner
            .ui_reloads
            .get(&id)
            .is_some_and(|last| now.duration_since(*last) < std::time::Duration::from_secs(10));
        if !recent {
            inner.ui_reloads.insert(id, now);
        }
        !recent
    }

    /// Run `f` on the CEF UI thread in `delay_ms` milliseconds (from any thread).
    pub fn post_delayed(f: Box<dyn FnOnce() + Send>, delay_ms: i64) {
        let mut task = Closure::new(Arc::new(Mutex::new(Some(f))));
        post_delayed_task(ThreadId::UI, Some(&mut task), delay_ms);
    }

    /// Answer the UI query being handled later, e.g. after a network call:
    /// call from inside `on_ui_query`, then pass the ticket to
    /// `finish_reply` (on the UI thread, see `post`). What `on_ui_query`
    /// returns is then ignored.
    pub fn defer_reply(&self) -> Option<crate::router::ReplyTicket> {
        crate::router::defer_reply()
    }

    /// Answer a query deferred with `defer_reply`. UI thread only.
    pub fn finish_reply(&self, ticket: crate::router::ReplyTicket, result: Result<String, String>) {
        crate::router::finish_reply(ticket, result);
    }

    /// Run `js` in the sidebar the user sees: the floating one while it is
    /// out, else the docked one. For events such as "open the site panel".
    pub fn ui_eval(&self, js: &str) {
        let browser = if self.float_sidebar_shown() {
            self.float_sidebar_browser()
        } else {
            self.docked_sidebar_browser()
        };
        // The top bar holds the address row while it is on: the floating
        // one while the bar hides itself, also while it is hidden (a key
        // that opens one of its pop-ups slides it out).
        let top_bar = if self.top_bar_docked() {
            self.top_bar_browser()
        } else if self.top_bar_hides() {
            self.float_top_bar_browser()
        } else {
            None
        };
        let dev_bar = self.dev_bar_browser();
        let cookie_bar = self.cookie_bar_browser();
        for frame in [browser, top_bar, dev_bar, cookie_bar]
            .into_iter()
            .flatten()
            .filter_map(|b| b.main_frame())
        {
            self.eval_in_ui(&frame, js);
        }
    }

    /// Run `js` in every sidebar page, the top bar and the empty page, shown
    /// or not, in the overlay (a pop-up of the top bar shows live state) and
    /// in a web panel's strip on Linux: state pushes.
    pub fn ui_eval_all(&self, js: &str) {
        let overlay = (self.lock().overlay.clone())
            .and_then(|w| w.child_view_at(0)?.as_browser_view()?.browser());
        #[cfg(target_os = "linux")]
        let strip = self.panel_strip_browser();
        #[cfg(not(target_os = "linux"))]
        let strip = None;
        for browser in [
            self.docked_sidebar_browser(),
            self.float_sidebar_browser(),
            self.top_bar_browser(),
            self.float_top_bar_browser(),
            self.dev_bar_browser(),
            self.cookie_bar_browser(),
            self.empty_browser(),
            overlay,
            strip,
        ]
        .into_iter()
        .flatten()
        {
            if let Some(frame) = browser.main_frame() {
                self.eval_in_ui(&frame, js);
            }
        }
    }

    /// Run `js` in page `id` if it shows our UI (a Settings tab): for news
    /// such a page shows but does not ask for.
    pub fn content_ui_eval(&self, id: ContentId, js: &str) {
        if let Some(frame) = self.content_browser(id).and_then(|b| b.main_frame()) {
            self.eval_in_ui(&frame, js);
        }
    }

    /// Run `js` in `frame` only while it shows our UI: state and calls carry
    /// the user's tabs, which no other page may see.
    pub(crate) fn eval_in_ui(&self, frame: &Frame, js: &str) {
        if self.is_own_ui(&CefString::from(&frame.url()).to_string()) {
            frame.execute_java_script(Some(&CefString::from(js)), None, 0);
        }
    }

    /// `url` is Magnetite's UI: `magnetite://ui/`, or the development server
    /// the sidebar was pointed at (`--ui-url`).
    pub(crate) fn is_own_ui(&self, url: &str) -> bool {
        let dev = &self.config.ui_url;
        crate::router::is_ui_url(url)
            || (dev != crate::EngineConfig::SIDEBAR_URL
                && !dev.is_empty()
                && url.starts_with(dev.as_str()))
    }

    fn top_bar_browser(&self) -> Option<Browser> {
        self.lock()
            .win
            .frame
            .as_ref()
            .and_then(|f| f.top_bar_browser.clone())
    }

    pub(crate) fn dev_bar_browser(&self) -> Option<Browser> {
        self.lock()
            .win
            .frame
            .as_ref()
            .and_then(|f| f.dev_bar_browser.clone())
    }

    pub(crate) fn cookie_bar_browser(&self) -> Option<Browser> {
        self.lock()
            .win
            .frame
            .as_ref()
            .and_then(|f| f.cookie_bar_browser.clone())
    }

    /// The browser a dialog of the system's opens over: the sidebar's.
    pub(crate) fn dialog_host(&self) -> Option<BrowserHost> {
        self.docked_sidebar_browser().and_then(|b| b.host())
    }

    fn docked_sidebar_browser(&self) -> Option<Browser> {
        self.lock()
            .win
            .frame
            .as_ref()
            .and_then(|f| f.sidebar_browser.clone())
    }

    /// Close every window, ours and those Chromium made (`foreign`); the
    /// message loop ends once they are gone. Callers save their state
    /// first: if the process still runs `QUIT_GRACE_MS` later (a window we
    /// do not know of, a shutdown that waits on one), it ends without the
    /// rest of the shutdown.
    pub fn quit(&self) {
        let (contents, foreign): (Vec<Window>, Vec<Browser>) = {
            let mut inner = self.lock();
            inner.quitting = true;
            (
                inner
                    .contents
                    .values()
                    .filter_map(|c| c.window.clone())
                    .collect(),
                inner.foreign.values().cloned().collect(),
            )
        };
        let frames: Vec<Window> = (self.lock().windows_mut())
            .filter_map(|(_, w)| w.frame.as_ref().map(|f| f.window.clone()))
            .collect();
        for b in foreign {
            if let Some(host) = b.host() {
                host.close_browser(1);
            }
        }
        for w in contents {
            w.close();
        }
        for w in frames {
            w.close();
        }
        // Not a task on the message loop: the loop may have ended and still
        // not returned (a window we do not know of), or `shutdown` may wait
        // on such a window. The process ends once this thread wakes.
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(QUIT_GRACE_MS));
            eprintln!("magnetite: still running {QUIT_GRACE_MS} ms after quitting; exiting");
            // SAFETY: ends the process at once, skipping exit handlers that
            // would wait on the stuck shutdown.
            unsafe { libc::_exit(0) };
        });
    }

    pub fn is_quitting(&self) -> bool {
        self.lock().quitting
    }

    /// Make `Cmd+Q` quit on the second press only, or on the first (macOS,
    /// `mac/quit.rs`). Magnetite has no quit key of its own elsewhere.
    pub fn set_ask_before_quitting(&self, on: bool) {
        #[cfg(target_os = "macos")]
        crate::mac::set_ask_before_quitting(on);
        #[cfg(not(target_os = "macos"))]
        let _ = on;
    }

    /// Toggle Chrome's toolbar row for content windows created from now on.
    pub fn set_chrome_toolbar(&self, on: bool) {
        self.lock().chrome_toolbar = on;
    }

    /// Whether a tab that an extension asks for without an address
    /// (`chrome.tabs.create({})`) opens the page an extension of its profile
    /// shows as the new tab page (`new_tab_page`), as New Tab does with
    /// Settings set so. Off, and where the profile has no such page, the
    /// tab opens nothing.
    pub fn set_extension_new_tabs(&self, on: bool) {
        self.lock().extension_new_tabs = on;
    }

    pub fn chrome_toolbar(&self) -> bool {
        self.lock().chrome_toolbar
    }

    /// The request context for `profile`; `None` is the global context.
    /// Other profiles get their own cache directory below the root cache
    /// path (separate cookies, storage and extensions); ephemeral ones keep
    /// everything in memory, until `forget_contexts` or until Magnetite
    /// quits. Chromium finishes a new
    /// context a little later (`context_is_ready`).
    pub(crate) fn request_context(
        &self,
        profile: Option<&ContextProfile>,
    ) -> Option<RequestContext> {
        let profile = profile.filter(|p| !p.id.is_empty())?;
        if let Some(ctx) = self.lock().contexts.get(&profile.id) {
            return Some(ctx.clone());
        }
        let settings = if profile.ephemeral {
            // An empty cache path makes CEF create an in-memory context.
            RequestContextSettings {
                accept_language_list: CefString::from(self.config.accept_languages.as_str()),
                ..Default::default()
            }
        } else {
            let dir = self.config.profile_dir(&profile.id);
            if let Err(e) = std::fs::create_dir_all(&dir) {
                crate::trace(&format!("cannot create {}: {e}", dir.display()));
            }
            forget_chromium_session(&dir);
            RequestContextSettings {
                cache_path: CefString::from(dir.to_string_lossy().as_ref()),
                persist_session_cookies: 1,
                accept_language_list: CefString::from(self.config.accept_languages.as_str()),
                ..Default::default()
            }
        };
        let mut handler = ContextSetup::new(profile.id.clone(), profile.protected);
        let ctx = request_context_create_context(Some(&settings), Some(&mut handler))?;
        self.lock().contexts.insert(profile.id.clone(), ctx.clone());
        Some(ctx)
    }

    /// Let go of the in-memory contexts of the profiles `ids`, which nothing
    /// uses any more: Chromium drops such a context, with its cookies and
    /// storage, once its last page has closed. A popup window a page of
    /// theirs opened (`foreign`) would keep the context alive: it closes.
    pub fn forget_contexts(&self, ids: &[String]) {
        let popups: Vec<Browser> = self.lock().foreign.values().cloned().collect();
        for host in popups.iter().filter_map(ImplBrowser::host) {
            let context = host.request_context().and_then(|c| self.context_id_of(&c));
            if context.is_some_and(|id| ids.contains(&id)) {
                host.close_browser(1);
            }
        }
        crate::system::backend::release_stores(ids);
        let mut inner = self.lock();
        for id in ids {
            if inner.contexts.remove(id).is_some() {
                crate::trace(&format!("letting go of in-memory context {id}"));
            }
            inner.ready_contexts.remove(id);
        }
    }

    /// Whether a browser can be made in `profile`'s context now: always in
    /// the default one, in another once Chromium reported it initialised
    /// (`ContextSetup`).
    pub(crate) fn context_is_ready(&self, profile: Option<&ContextProfile>) -> bool {
        profile
            .filter(|p| !p.id.is_empty())
            .is_none_or(|p| self.lock().ready_contexts.contains(&p.id))
    }

    /// Profile id of page `id`'s context (`""`: the default context).
    pub fn content_context(&self, id: ContentId) -> Option<String> {
        self.lock().contents.get(&id).map(|c| c.profile.clone())
    }

    /// Profile id of request context `context` (`""`: the default one),
    /// found by identity, so in-memory (private) contexts are found too.
    /// `None` for a context Magnetite did not make.
    pub(crate) fn context_id_of(&self, context: &RequestContext) -> Option<String> {
        let same = |c: &RequestContext| c.is_same(Some(&mut context.clone())) != 0;
        if request_context_get_global_context().is_some_and(|g| same(&g)) {
            return Some(String::new());
        }
        self.lock()
            .contexts
            .iter()
            .find(|(_, c)| same(c))
            .map(|(id, _)| id.clone())
    }

    /// Delete the on-disk data of the profiles `ids` (deleted by the user);
    /// a profile without a folder is fine. Call before any page of those
    /// profiles was opened in this run (at startup): Chromium keeps the
    /// folder of a context it has made until it quits, and writes to it
    /// again.
    pub fn remove_profile_dirs(&self, ids: &[String]) {
        self.forget_system_stores(ids);
        for id in ids {
            let path = self.config.profile_dir(id);
            if path.is_dir() {
                remove_profile_dir(&path);
            }
        }
    }

    /// A number no page made before has: `ContentState::serial`.
    pub(crate) fn next_serial(&self) -> u64 {
        let mut inner = self.lock();
        inner.next_serial += 1;
        inner.next_serial
    }

    /// Lock a content window to `host` (`None` removes the lock).
    pub fn set_content_lock(&self, id: ContentId, host: Option<String>) {
        let mut inner = self.lock();
        match host {
            Some(h) => {
                inner.locks.insert(id, h);
            }
            None => {
                inner.locks.remove(&id);
            }
        }
    }

    pub(crate) fn content_lock(&self, id: ContentId) -> Option<String> {
        self.lock().locks.get(&id).cloned()
    }

    /// Whether page `id`'s navigation now is one Magnetite asked for
    /// (`content_load_url`) a moment ago. Asked once per navigation.
    pub(crate) fn take_app_load(&self, id: ContentId) -> bool {
        self.lock()
            .app_loads
            .remove(&id)
            .is_some_and(|at| at.elapsed() < std::time::Duration::from_secs(5))
    }

    /// Start the housekeeping timer and the SIGTERM watcher.
    #[allow(clippy::unused_self)] // an Engine method like its siblings
    pub(crate) fn start_tick(&self) {
        // SAFETY: installing a signal handler that only stores a flag.
        unsafe {
            libc::signal(
                libc::SIGTERM,
                sigterm_handler as *const () as libc::sighandler_t,
            );
            libc::signal(
                libc::SIGINT,
                sigterm_handler as *const () as libc::sighandler_t,
            );
        }
        schedule_tick(1000);
    }
}

/// Delete a profile's folder `path` with everything in it.
fn remove_profile_dir(path: &std::path::Path) {
    crate::trace(&format!(
        "removing data of deleted profile {}",
        path.display()
    ));
    if let Err(e) = std::fs::remove_dir_all(path) {
        crate::trace(&format!("cannot remove {}: {e}", path.display()));
    }
}

/// Forget Chromium's own record of the windows of the profile in `dir`
/// (`Session_*` in `Sessions` and, since Chromium 160, `Sessions_Encrypted`)
/// before its context opens. CEF sets a context that keeps session cookies
/// (`persist_session_cookies`) to "continue where you left off", so after
/// Magnetite ended without quitting (a crash, the system ending it),
/// Chromium restores that profile's last window with its first page, and it
/// comes in as a stray window (`stray.rs`): a second copy of a tab Magnetite
/// restores itself. Magnetite keeps its tabs itself; `Tabs_*` (closed tabs)
/// stays. The default profile keeps no session cookies, so it needs none of
/// this; if it ever does, its files have to go before `initialize`.
fn forget_chromium_session(dir: &std::path::Path) {
    for sessions in ["Sessions", "Sessions_Encrypted"] {
        let Ok(entries) = std::fs::read_dir(dir.join(sessions)) else {
            continue;
        };
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy().starts_with("Session_")
                && let Err(e) = std::fs::remove_file(entry.path())
            {
                crate::trace(&format!("cannot remove a Chromium session file: {e}"));
            }
        }
    }
}

/// Lock `m`, also after a panic elsewhere left it poisoned: the engine's
/// state stays usable, and a stuck UI thread would be worse.
pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

static TERM_REQUESTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

extern "C" fn sigterm_handler(_sig: libc::c_int) {
    TERM_REQUESTED.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// How long closing the windows may take before `quit` gives up on them.
const QUIT_GRACE_MS: u64 = 5000;

fn schedule_tick(delay_ms: i64) {
    Engine::post_delayed(Box::new(tick), delay_ms);
}

/// Poll the signal flag often, and on macOS look for pages wrongly marked
/// covered; emit the housekeeping tick once a minute.
fn tick() {
    let engine = Engine::global();
    if engine.is_quitting() {
        return;
    }
    if TERM_REQUESTED.swap(false, std::sync::atomic::Ordering::SeqCst) {
        engine.emit(EngineEvent::QuitRequested);
        return;
    }
    #[cfg(target_os = "macos")]
    engine.uncover_shown_pages();
    static POLLS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    if POLLS
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        .is_multiple_of(120)
    {
        engine.emit(EngineEvent::Tick);
    }
    schedule_tick(500);
}

/// Run `f` on CEF's thread `thread` of this process (from any thread).
pub(crate) fn post_to(thread: ThreadId, f: Box<dyn FnOnce() + Send>) {
    let mut task = Closure::new(Arc::new(Mutex::new(Some(f))));
    post_task(thread, Some(&mut task));
}

/// A closure `post_to` or `Engine::post_delayed` runs once.
type PostedFn = Arc<Mutex<Option<Box<dyn FnOnce() + Send>>>>;

wrap_task! {
    struct Closure {
        f: PostedFn,
    }
    impl Task {
        fn execute(&self) {
            if let Some(f) = self.f.lock().ok().and_then(|mut g| g.take()) {
                f();
            }
        }
    }
}

/// Chromium preferences every profile needs in Magnetite (the default one
/// gets them when its first browser exists, `client.rs`).
/// Returns whether they could be set.
pub(crate) fn prepare_context(ctx: &RequestContext) -> bool {
    // Chromium's download bubble would pop out of the hidden toolbar at the
    // page's corner; the notification panel tells about downloads instead.
    let set = crate::autofill::set_bool_pref(ctx, "download_bubble.partial_view_enabled", false);
    if !set {
        crate::trace("cannot turn off Chromium's download bubble");
    }
    // Chromium's translation is Google's: the text of a translated page goes
    // to Google. It also needs a Google API key, which this build has not
    // got, so today it offers nothing either way. Off, so that a build with
    // a key does not start offering it without a switch in Settings.
    if !crate::autofill::set_bool_pref(ctx, "translate.enabled", false) {
        crate::trace("cannot turn off Chromium's translation");
    }
    // Safe Browsing needs a Google API key as well: without one Google
    // refuses the update of its lists, and it never warns about anything.
    // Off, so the browser does not ask Google in vain.
    if !crate::autofill::set_bool_pref(ctx, "safebrowsing.enabled", false) {
        crate::trace("cannot turn off Chromium's Safe Browsing");
    }
    crate::extensions::watch_pins(ctx);
    // Password manager and autofill as the user's settings have them.
    let autofill = Engine::global().lock().autofill;
    if !autofill.apply(ctx) {
        crate::trace("cannot set the password and autofill preferences");
    }
    crate::autofill::watch(ctx);
    // Downloads where the user's settings send them.
    let downloads = Engine::global().lock().downloads.clone();
    if !downloads.apply(ctx) {
        crate::trace("cannot set the download preferences");
    }
    // And every one of them finishes, whatever its file type.
    if !crate::downloads::keep_risky_types(ctx) {
        crate::trace("cannot keep Chromium from holding downloads back");
    }
    // The zoom sites start with, as the user's settings have it.
    let zoom = Engine::global().lock().default_zoom;
    // Also 100 percent: a profile may still hold an earlier choice.
    if !crate::site::apply_default_zoom(ctx, zoom) {
        crate::trace("cannot set the default zoom");
    }
    // Spell check and languages as the user's settings have them.
    let spellcheck = Engine::global().lock().languages.spellcheck;
    // Also when it is on, as at first: a profile may still hold "off".
    if !crate::languages::apply_spellcheck(ctx, spellcheck) {
        crate::trace("cannot set the language preferences");
    }
    // Cameras and microphones in the order the user's settings have them.
    // Also an empty order: a profile may still hold an earlier one.
    let devices = Engine::global().lock().device_order.clone();
    if !devices.apply(ctx) {
        crate::trace("cannot set the order of cameras and microphones");
    }
    // Third-party cookies as the user's settings have them. Also when
    // they are allowed: a profile may still hold "blocked".
    let block = Engine::global().lock().block_third_party_cookies;
    if !crate::cookies::apply(ctx, block) {
        crate::trace("cannot set the third-party cookie preference");
    }
    crate::cookies::watch(ctx);
    // And the sites allowed them all the same. Also none: a profile may
    // still hold sites since taken off.
    if !crate::cookie_sites::apply(ctx) {
        crate::trace("cannot set the sites allowed cross-site cookies");
    }
    // Direct connections as the user's settings have them. Also when they
    // are not limited: a profile may still hold the limit.
    let limited = Engine::global().lock().direct_connections_limited;
    if !crate::direct::apply(ctx, limited) {
        crate::trace("cannot set the direct connection preference");
    }
    // Light or dark as the user's settings have it. Also the system's: a
    // profile may still hold an earlier choice.
    crate::color_mode::apply(ctx, Engine::global().lock().color_mode);
    // Extensions' popups at the page's corner next to their buttons.
    crate::frame::apply_popup_side(ctx, Engine::global().popups_at_right());
    set
}

// Prepares profile `profile`'s context once Chromium has made it (a
// profile on disk loads asynchronously), then lets its pages be built.
wrap_request_context_handler! {
    struct ContextSetup {
        profile: String,
        protected: bool,
    }
    impl RequestContextHandler {
        fn on_request_context_initialized(&self, request_context: Option<&mut RequestContext>) {
            if let Some(ctx) = request_context {
                prepare_context(ctx);
                // Before the context's first page: Chromium reads it when
                // it starts a process for one.
                crate::fingerprint::apply(ctx, self.protected);
            }
            Engine::global().context_ready(&self.profile);
        }

        // Asked for requests no browser's handler took: a service worker's.
        fn resource_request_handler(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _is_navigation: ::std::os::raw::c_int,
            _is_download: ::std::os::raw::c_int,
            request_initiator: Option<&CefString>,
            _disable_default_handling: Option<&mut ::std::os::raw::c_int>,
        ) -> Option<ResourceRequestHandler> {
            crate::blocker::resource_request_handler(browser.as_deref(), request.as_deref(), request_initiator)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::forget_chromium_session;

    #[test]
    fn chromium_session_files_go_closed_tabs_stay() {
        let dir = std::env::temp_dir().join(format!("magnetite-sessions-{}", std::process::id()));
        for sessions in ["Sessions", "Sessions_Encrypted"] {
            std::fs::create_dir_all(dir.join(sessions)).unwrap();
            for file in ["Session_1", "Tabs_1"] {
                std::fs::write(dir.join(sessions).join(file), "").unwrap();
            }
        }
        forget_chromium_session(&dir);
        for sessions in ["Sessions", "Sessions_Encrypted"] {
            assert!(!dir.join(sessions).join("Session_1").exists());
            assert!(dir.join(sessions).join("Tabs_1").exists());
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
