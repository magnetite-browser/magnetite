//! The top bar as a floating panel. With Settings → Appearance → "Hide the
//! top bar" on, the bar takes no room above the sidebar and the pages; the
//! pointer resting at the window's top edge for the hover delay
//! (`pointer_at_edge`, the zones of `floatbar.rs`) slides a second top bar
//! page (`magnetite://ui/topbar?float`) over the pages. It hides again when
//! the pointer leaves it, or, brought out by a finger, when a page takes the
//! keyboard back. Made with the setting, then kept hidden: the keys that
//! open one of the bar's pop-ups reach its page while it is hidden too.

use cef::*;

use crate::client::MagnetiteClient;
use crate::engine::{Engine, WindowId};
use crate::floatbar::{HoverEdge, MARGIN, create_quietly, show_quietly};

/// How long after the pointer left the bar it stays, in milliseconds: the
/// pointer may come right back. As the floating sidebar's page waits.
const LINGER_MS: i64 = 280;

/// Height of the hover zone along the window's top edge unless Settings say
/// one (`set_top_bar_hover_distance`): the gap above the pages while the frame
/// around them shows and as much of the pages again. Taller than the
/// sidebar's zone is wide: the pointer comes to it across the page, fast,
/// and a window's top edge is no screen edge that would stop it.
const EDGE: i32 = 16;
/// Its height where a page reaches the window's top edge (no frame).
const EDGE_OVER_PAGE: i32 = 10;

/// How long after the floating top bar slid out the keyboard it gets for
/// being shown goes back to the page (Linux), as for the floating sidebar.
#[cfg(target_os = "linux")]
const QUIET: std::time::Duration = std::time::Duration::from_millis(500);

/// The floating top bar's window and page.
pub(crate) struct FloatTop {
    pub window: Option<Window>,
    pub view: BrowserView,
    pub shown: bool,
    /// A finger brought it out (`touch_float_top_bar`).
    pub touched: bool,
    /// One of its pop-ups is open (`open_bar_popup`): it stays for it.
    pub popup: bool,
    /// Until when it gives the keyboard back to the page (Linux,
    /// `float_top_bar_activated`).
    #[cfg(target_os = "linux")]
    pub quiet_until: Option<std::time::Instant>,
}

impl Engine {
    /// The top bar hides itself while it is on (`true`): it takes no room in
    /// the window and floats over the pages when the pointer comes to the
    /// window's top edge. One setting for every window.
    pub fn set_top_bar_auto_hide(&self, hide: bool) {
        if std::mem::replace(&mut self.lock().top_bar_auto_hide, hide) == hide {
            return;
        }
        let visible = self.top_bar_visible();
        for win in self.windows() {
            self.in_window(win, || self.show_top_bar(visible));
        }
        self.update_edge_zone();
    }

    /// How tall the hover zone along the window's top edge is, in points
    /// (Settings → Appearance): how close the pointer has to come before the
    /// top bar that hides itself slides in. 0 leaves it to the window:
    /// `EDGE`, or `EDGE_OVER_PAGE` where a page reaches the edge.
    pub fn set_top_bar_hover_distance(&self, points: u32) {
        if std::mem::replace(&mut self.lock().top_hover_distance, points) == points {
            return;
        }
        // One height for every window.
        for win in self.windows() {
            self.in_window(win, || self.update_edge_zone());
        }
    }

    /// Whether the top bar is on and hides itself.
    pub fn top_bar_hides(&self) -> bool {
        let inner = self.lock();
        inner.top_bar_visible && inner.top_bar_auto_hide
    }

    /// Whether the top bar is on and has its row in the window.
    pub(crate) fn top_bar_docked(&self) -> bool {
        let inner = self.lock();
        inner.top_bar_visible && !inner.top_bar_auto_hide
    }

    /// How much of the window's top is the top bar's, docked or floating:
    /// the floating sidebar and its hover zone start below it, so the
    /// window's buttons at the bar's ends stay in reach.
    pub(crate) fn top_bar_room(&self) -> i32 {
        if self.top_bar_hides() {
            self.float_top_margin() + Self::TOP_BAR_HEIGHT
        } else {
            self.top_bar_offset()
        }
    }

    /// The gap between the floating top bar and the window's edges: as the
    /// floating sidebar's, none where the pages reach the edges.
    fn float_top_margin(&self) -> i32 {
        if self.content_inset() > 0 { MARGIN } else { 0 }
    }

    /// The height of the current window's hover zone along its top edge, in
    /// points: the one Settings say (`set_top_bar_hover_distance`), never
    /// past the bar's far edge, or its own (`EDGE`, `EDGE_OVER_PAGE`). While the bar is out the zone is the
    /// bar's whole place, so the pointer leaving the zone has left the bar
    /// (`pointer_left_top_bar`). Not so where the zone is a window of its
    /// own (Wayland), which would lie over the bar.
    pub(crate) fn top_edge_height(&self) -> i32 {
        let framed = self.content_inset() > 0;
        #[cfg(target_os = "linux")]
        let border = (self.frame_window()).map_or(0, |frame| self.resize_border(&frame));
        #[cfg(not(target_os = "linux"))]
        let border = 0;
        if self.float_top_bar_shown() && Self::zones_look() {
            return self.float_top_margin() + Self::TOP_BAR_HEIGHT;
        }
        match self.lock().top_hover_distance {
            0 if framed => EDGE.max(border + 1),
            0 => EDGE_OVER_PAGE,
            set => crate::floatbar::zone_width(set, framed, Self::TOP_BAR_HEIGHT, border),
        }
    }

    /// Whether the hover zones look where the pointer is (macOS, Windows,
    /// X11); under Wayland a window of its own reports the pointer.
    fn zones_look() -> bool {
        #[cfg(target_os = "linux")]
        return crate::cef_app::runs_on_x11();
        #[cfg(not(target_os = "linux"))]
        true
    }

    /// The system's buttons of the current window show unless Magnetite
    /// draws them: the floating top bar does (the system's would lie over
    /// the sidebar, or half under a page), and the UI on the way into full
    /// screen and out of it.
    #[cfg(target_os = "macos")]
    pub(crate) fn sync_frame_buttons(&self) {
        let shown = !self.top_bar_hides() && !self.lock().win.fullscreen_moving;
        if let Some(frame) = self.frame_window() {
            crate::mac::show_window_buttons(frame.window_handle(), shown);
        }
    }

    /// Window `win` was asked into full screen (`mac::announce_fullscreen`):
    /// let the UI draw the window's buttons first, under the system's, so
    /// they are in the picture of the window that macOS animates. `false` if
    /// there is no such window, and nothing happens.
    #[cfg(target_os = "macos")]
    pub(crate) fn announce_fullscreen(&self, win: crate::WindowId) -> bool {
        /// Time for the UI to draw them: a few frames, too short to notice.
        const DRAW_MS: i64 = 60;
        /// By then macOS has started, or will not.
        const GIVE_UP_MS: i64 = 2000;
        let asked = std::time::Instant::now();
        let first = self.in_window(win, || {
            let mut inner = self.lock();
            let first = inner.win.fullscreen_announced.is_none();
            inner.win.fullscreen_announced.get_or_insert(asked);
            first
        });
        // Asked twice, it goes once.
        if first != Some(true) {
            return first.is_some();
        }
        self.emit(crate::EngineEvent::FrameFullscreen {
            win,
            fullscreen: true,
        });
        Self::post_delayed(
            Box::new(move || {
                let engine = Self::global();
                let cancelled = engine.in_window(win, || {
                    let Some(frame) = engine.frame_window() else {
                        return false;
                    };
                    if frame.is_visible() != 0 {
                        crate::mac::toggle_fullscreen_now(frame.window_handle());
                        return false;
                    }
                    // Closed meanwhile, which only hides the last window: it
                    // can be asked again once it is back.
                    engine.lock().win.fullscreen_announced = None;
                    crate::mac::fullscreen_cancelled(frame.window_handle());
                    true
                });
                if cancelled == Some(true) {
                    engine.emit(crate::EngineEvent::FrameFullscreen {
                        win,
                        fullscreen: false,
                    });
                }
            }),
            DRAW_MS,
        );
        Self::post_delayed(
            Box::new(move || {
                let engine = Self::global();
                // Not a later request's, which has its own time to give up.
                let refused = engine.in_window(win, || {
                    let mut inner = engine.lock();
                    inner
                        .win
                        .fullscreen_announced
                        .take_if(|at| *at == asked)
                        .is_some()
                });
                if refused == Some(true) {
                    engine.emit(crate::EngineEvent::FrameFullscreen {
                        win,
                        fullscreen: false,
                    });
                }
            }),
            GIVE_UP_MS,
        );
        true
    }

    /// The current window's floating top bar follows the setting: there,
    /// hidden, while the bar hides itself; gone from the screen otherwise.
    /// And it follows the window: its place, and whether the window is in a
    /// page's full screen, which the bar stays out of.
    pub(crate) fn sync_float_top_bar(&self) {
        let hides = self.top_bar_hides();
        #[cfg(target_os = "macos")]
        self.sync_frame_buttons();
        if !hides || self.lock().win.fullscreen_page.is_some() {
            self.show_float_top_bar(false);
            return;
        }
        let Some(bounds) = self.float_top_bounds() else {
            return;
        };
        let existing = (self.lock().win.float_top.as_ref()).map(|f| f.window.clone());
        match existing {
            // Hidden too: a key opens a pop-up where its hidden page has
            // the address.
            Some(Some(window)) => window.set_bounds(Some(&bounds)),
            Some(None) => {}
            None => self.create_float_top_bar(bounds),
        }
    }

    /// Slide the floating top bar out (`true`) or hide it. Does nothing
    /// unless the top bar hides itself, and not over a page in full screen.
    pub fn show_float_top_bar(&self, show: bool) {
        let may = self.top_bar_hides() && self.lock().win.fullscreen_page.is_none();
        if show && !may {
            return;
        }
        let Some(bounds) = self.float_top_bounds() else {
            return;
        };
        let existing = (self.lock().win.float_top.as_ref()).map(|f| (f.window.clone(), f.shown));
        let was = existing.as_ref().is_some_and(|&(_, shown)| shown);
        match existing {
            Some((Some(window), _)) => {
                if show {
                    window.set_bounds(Some(&bounds));
                    // Also called while it is out: it follows the window.
                    #[cfg(target_os = "linux")]
                    if window.is_visible() == 0 {
                        self.quiet_float_top_bar();
                    }
                    show_quietly(&window);
                    #[cfg(target_os = "linux")]
                    crate::panel_stack::keep_above(&window, self.top_page().as_ref(), false);
                    self.float_leaving(HoverEdge::Top, false);
                } else {
                    // A click gave it the keyboard: back to the page (a
                    // peek in front of it first), as the floating sidebar
                    // gives it. Windows would leave it with the hidden window.
                    let had_keys = window.is_active() != 0;
                    // At once when the bar gets its row back, and before a
                    // page's full screen.
                    self.hide_sliding(&window, HoverEdge::Top, may);
                    if had_keys {
                        #[cfg(target_os = "linux")]
                        self.keyboard_to_page(None);
                        #[cfg(not(target_os = "linux"))]
                        if let Some(page) = self.peek_content().or_else(|| self.top_page_id()) {
                            self.focus_content(page);
                        }
                    }
                }
            }
            None if show => self.create_float_top_bar(bounds),
            // Window still being created (it shows itself when ready, if
            // `shown` says so), or nothing to hide.
            _ => {}
        }
        if let Some(f) = self.lock().win.float_top.as_mut() {
            f.shown = show;
            f.touched &= show;
            f.popup &= show;
            #[cfg(target_os = "linux")]
            if !show {
                f.quiet_until = None;
            }
        }
        // The zone is the bar's whole place while it is out.
        if was != show {
            self.update_edge_zone();
        }
    }

    /// The floating top bar's page says the pointer left it. Where the hover
    /// zone looks where the pointer is, the zone decides, which is the bar's
    /// whole place and the gap above it (`pointer_left_top_bar`): the page
    /// loses the pointer to that gap too, and to the window's edge.
    pub fn page_left_float_top_bar(&self) {
        if !Self::zones_look() {
            self.leave_float_top_bar();
        }
    }

    /// The pointer left the floating top bar, as its page or its hover zone
    /// says: it hides, unless one of its pop-ups is open or a finger brought
    /// it out (no pointer was in it that could leave).
    pub(crate) fn leave_float_top_bar(&self) {
        let stays =
            (self.lock().win.float_top.as_ref()).is_none_or(|f| !f.shown || f.popup || f.touched);
        if !stays {
            self.show_float_top_bar(false);
        }
    }

    /// The pointer left the current window's top hover zone, which is the
    /// bar's whole place while the bar is out (`top_edge_height`): the bar
    /// hides unless the pointer is back a moment later. Also when another
    /// window became the current one meanwhile: the zones look at that
    /// window's, and this bar would hear of no leaving again.
    pub(crate) fn pointer_left_top_bar(&self) {
        if !self.float_top_bar_shown() || !Self::zones_look() {
            return;
        }
        let win = self.current_window();
        Engine::post_delayed(
            Box::new(move || {
                let engine = Engine::global();
                // Before `in_window`, which makes `win` the current one.
                let away = engine.current_window() != win;
                engine.in_window(win, || {
                    if away || !engine.pointer_in_zone(win, HoverEdge::Top) {
                        engine.leave_float_top_bar();
                    }
                });
            }),
            LINGER_MS,
        );
    }

    /// The pointer pressed on the floating top bar's empty space moves the
    /// current window, as the docked bar's empty space does. Not on Linux,
    /// where only the window that has the press can ask for that: the gap
    /// around the pages moves the window there.
    #[cfg_attr(target_os = "linux", allow(clippy::unused_self))]
    pub fn drag_frame(&self) {
        #[cfg(not(target_os = "linux"))]
        if let Some(frame) = self.frame_window() {
            #[cfg(target_os = "macos")]
            crate::mac::drag_window(frame.window_handle());
            #[cfg(target_os = "windows")]
            crate::win::drag_window(frame.window_handle());
        }
    }

    /// A finger brought the floating top bar out (the hover zone's page
    /// under Wayland). It takes the keyboard, and goes again when a page
    /// takes it back (`page_took_keyboard`), as the floating sidebar does:
    /// left with the page, the keyboard would send it away at once.
    pub fn touch_float_top_bar(&self) {
        self.show_float_top_bar(true);
        let handles = (self.lock().win.float_top.as_mut().filter(|f| f.shown)).and_then(|f| {
            f.touched = true;
            #[cfg(target_os = "linux")]
            {
                f.quiet_until = None;
            }
            Some((f.window.clone()?, f.view.clone()))
        });
        if let Some((window, view)) = handles {
            #[cfg(target_os = "windows")]
            crate::win::let_activate(window.window_handle());
            window.activate();
            view.request_focus();
        }
    }

    /// A page of the current window got the keyboard: a floating top bar a
    /// finger brought out goes.
    pub(crate) fn page_took_keyboard_from_top_bar(&self) {
        let touched = (self.lock().win.float_top.as_ref()).is_some_and(|f| f.shown && f.touched);
        if touched {
            self.show_float_top_bar(false);
        }
    }

    /// Whether the floating top bar is out.
    pub fn float_top_bar_shown(&self) -> bool {
        self.lock().win.float_top.as_ref().is_some_and(|f| f.shown)
    }

    /// The floating top bar's page, once it exists.
    pub(crate) fn float_top_bar_browser(&self) -> Option<Browser> {
        (self.lock().win.float_top.as_ref()).and_then(|f| f.view.browser())
    }

    /// Where the floating top bar's page is on the screen, for a pop-up of
    /// it that opens now: the bar slides out for it if it is hidden, and
    /// stays until the pop-up closed (`bar_popup_closed`). None unless the
    /// top bar hides itself.
    pub(crate) fn float_top_bar_for_popup(&self) -> Option<Rect> {
        if !self.top_bar_hides() {
            return None;
        }
        self.show_float_top_bar(true);
        let mut inner = self.lock();
        let bar = inner.win.float_top.as_mut().filter(|f| f.shown)?;
        bar.popup = true;
        // Not asked of the view: its window may still be on its way.
        drop(inner);
        self.float_top_bounds()
    }

    /// The overlay closed: a floating top bar that stayed for its pop-up
    /// hides, unless the pointer is over it a moment later, as when the
    /// pointer left it (X11 names none of our windows active until the
    /// window manager gave the pop-up's keyboard back). Where the zones do
    /// not look where the pointer is (Wayland), its page knows and says so
    /// (`TopBar.tsx`).
    pub(crate) fn bar_popup_closed(&self) {
        for win in self.windows() {
            self.in_window(win, || {
                let had = (self.lock().win.float_top.as_mut())
                    .is_some_and(|f| std::mem::take(&mut f.popup));
                if !had {
                    return;
                }
                if Self::zones_look() {
                    self.pointer_left_top_bar();
                } else if let Some(frame) = self.float_top_bar_browser().and_then(|b| b.main_frame()) {
                    self.eval_in_ui(
                        &frame,
                        "window.__magnetite && window.__magnetite.barPopupClosed && window.__magnetite.barPopupClosed()",
                    );
                }
            });
        }
    }

    /// The floating top bar is about to slide out on Linux: the keyboard it
    /// gets for being shown goes back to the page or panel that had it
    /// (`float_top_bar_activated`), as for the floating sidebar.
    #[cfg(target_os = "linux")]
    pub(crate) fn quiet_float_top_bar(&self) {
        if let Some(f) = self.lock().win.float_top.as_mut() {
            f.quiet_until = Some(std::time::Instant::now() + QUIET);
        }
    }

    /// The floating top bar's window got the keyboard: back to the page if
    /// that came from sliding out, not from a click.
    #[cfg(target_os = "linux")]
    fn float_top_bar_activated(&self) {
        let quiet = (self.lock().win.float_top.as_mut())
            .and_then(|f| f.quiet_until.take())
            .is_some_and(|until| std::time::Instant::now() < until);
        if quiet {
            self.keyboard_to_page(None);
        }
    }

    /// Along the window's top edge, the window's width, the bar's height.
    /// With the frame around the pages a gap away from the window's edges,
    /// as the floating sidebar; without it the bar reaches them, as the
    /// pages do.
    fn float_top_bounds(&self) -> Option<Rect> {
        let b = self.frame_window()?.bounds();
        let margin = self.float_top_margin();
        Some(Rect {
            x: b.x + margin,
            y: b.y + margin,
            width: (b.width - 2 * margin).max(100),
            height: Self::TOP_BAR_HEIGHT,
        })
    }

    /// Make the current window's floating top bar; it shows once its window
    /// is there if `shown` says so by then.
    fn create_float_top_bar(&self, bounds: Rect) {
        let mut client = MagnetiteClient::overlay();
        let mut delegate = FloatTopViewDelegate::new();
        let Some(view) = browser_view_create(
            Some(&mut client),
            Some(&CefString::from("magnetite://ui/topbar?float")),
            Some(&BrowserSettings {
                background_color: self.lock().win.chrome_color,
                ..Default::default()
            }),
            None,
            None,
            Some(&mut delegate),
        ) else {
            return;
        };
        self.lock().win.float_top = Some(FloatTop {
            window: None,
            view: view.clone(),
            shown: false,
            touched: false,
            popup: false,
            #[cfg(target_os = "linux")]
            quiet_until: None,
        });
        let mut wd = FloatTopWindowDelegate::new(view, bounds, self.current_window());
        create_quietly(&mut wd);
    }
}

wrap_browser_view_delegate! {
    struct FloatTopViewDelegate {}
    impl ViewDelegate {}
    impl BrowserViewDelegate {
        fn browser_runtime_style(&self) -> RuntimeStyle { RuntimeStyle::ALLOY }
    }
}

wrap_window_delegate! {
    struct FloatTopWindowDelegate {
        view: BrowserView,
        bounds: Rect,
        // The window whose floating top bar it is: the current one may be
        // another by the time a call comes.
        win: WindowId,
    }
    impl ViewDelegate {}
    impl PanelDelegate {}
    impl WindowDelegate {
        fn on_window_created(&self, window: Option<&mut Window>) {
            let Some(window) = window else { return };
            window.set_to_fill_layout();
            let mut v = View::from(&self.view);
            window.add_child_view(Some(&mut v));
            window.set_bounds(Some(&self.bounds));
            #[cfg(target_os = "macos")]
            crate::mac::round_window_corners(window.window_handle(), 10.0, true);
            #[cfg(target_os = "windows")]
            crate::win::round_window_corners(window.window_handle(), true);
            #[cfg(target_os = "linux")]
            crate::cef_app::set_corner_radius(window, 10);
            #[cfg(target_os = "macos")]
            {
                crate::mac::mark_as_part(window.window_handle());
                crate::mac::mark_as_own_ui(window.window_handle());
                crate::mac::no_key_loop_focus(window.window_handle());
            }
            let engine = Engine::global();
            engine.in_window(self.win, || {
                let show = {
                    let mut inner = engine.lock();
                    let bar = inner.win.float_top.as_mut();
                    bar.map(|f| {
                        f.window = Some(window.clone());
                        f.shown
                    })
                };
                if show == Some(true) {
                    // It may have been asked for before the window moved.
                    engine.show_float_top_bar(true);
                }
            });
        }
        fn on_window_destroyed(&self, _window: Option<&mut Window>) {
            let engine = Engine::global();
            engine.in_window(self.win, || engine.lock().win.float_top = None);
        }
        fn on_window_activation_changed(&self, _window: Option<&mut Window>, active: ::std::os::raw::c_int) {
            // Not from inside the activation: the keyboard moves again.
            #[cfg(target_os = "linux")]
            if active != 0 {
                let win = self.win;
                Engine::post(Box::new(move || {
                    let engine = Engine::global();
                    engine.in_window(win, || engine.float_top_bar_activated());
                }));
            }
            #[cfg(not(target_os = "linux"))]
            let _ = active;
        }
        fn parent_window(
            &self,
            _window: Option<&mut Window>,
            _is_menu: Option<&mut ::std::os::raw::c_int>,
            _can_activate_menu: Option<&mut ::std::os::raw::c_int>,
        ) -> Option<Window> {
            let engine = Engine::global();
            engine.in_window(self.win, || engine.frame_window()).flatten()
        }
        fn initial_bounds(&self, _window: Option<&mut Window>) -> Rect { self.bounds.clone() }
        // On Linux a window that cannot resize keeps its first size (see the
        // page windows' `can_resize`); the bar follows the frame's width.
        fn can_resize(&self, _window: Option<&mut Window>) -> ::std::os::raw::c_int { cfg!(target_os = "linux").into() }
        fn is_frameless(&self, _window: Option<&mut Window>) -> ::std::os::raw::c_int { 1 }
        fn with_standard_window_buttons(&self, _window: Option<&mut Window>) -> ::std::os::raw::c_int { 0 }
        fn can_close(&self, _window: Option<&mut Window>) -> ::std::os::raw::c_int { 1 }
        // Not key, yet clickable at once: the first press is a real click
        // (macOS would otherwise spend it on activating the window).
        fn accepts_first_mouse(&self, _window: Option<&mut Window>) -> State { State::ENABLED }
        fn window_runtime_style(&self) -> RuntimeStyle { RuntimeStyle::ALLOY }
    }
}
