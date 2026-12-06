//! The sidebar as a floating panel. While the docked sidebar is hidden, the
//! pointer resting at the window's edge on the sidebar's side for the hover
//! delay (`pointer_at_edge`; the zone: `mac::set_edge_zone`,
//! `win::set_edge_zone`, `edge.rs` on Linux) slides a second sidebar page
//! (`magnetite://ui/?float`) over the pages; it hides again
//! when the pointer leaves it, or, brought out by a finger, when a page takes
//! the keyboard back. Created on first use, then kept hidden.

use cef::*;

use crate::SidebarSide;
use crate::client::MagnetiteClient;
use crate::engine::{Engine, WindowId};

/// Gap between the panel and the window edges while the frame around the
/// pages shows; without it the panel reaches them, as the pages do.
const MARGIN: i32 = 6;
/// Width of the hover zone along the window's edge unless Settings say
/// one (`set_hover_distance`): the gap beside the pages while the frame
/// around them shows.
const EDGE: i32 = 8;
/// Its width where a page reaches the window's edge (no frame): a thin
/// strip, so the page's own edge, its scrollbar on the right, stays in reach.
const EDGE_OVER_PAGE: i32 = 3;

/// How long after the floating sidebar slid out the keyboard it gets for
/// being shown goes back to the page (Linux): the window manager hands it
/// over a moment later, after it mapped the window.
#[cfg(target_os = "linux")]
const QUIET: std::time::Duration = std::time::Duration::from_millis(500);

/// The floating sidebar's window and page.
pub(crate) struct FloatBar {
    pub window: Option<Window>,
    pub view: BrowserView,
    pub shown: bool,
    /// A finger brought it out (`touch_float_sidebar`).
    pub touched: bool,
    /// Until when it gives the keyboard back to the page (Linux,
    /// `float_sidebar_activated`).
    #[cfg(target_os = "linux")]
    pub quiet_until: Option<std::time::Instant>,
}

impl Engine {
    /// Slide the floating sidebar out (`true`) or hide it. Does nothing while
    /// the docked sidebar is visible.
    pub fn show_float_sidebar(&self, show: bool) {
        if show && self.sidebar_visible() {
            return;
        }
        let Some(bounds) = self.float_bounds() else {
            return;
        };
        let existing = self.lock().win.float_bar.as_ref().map(|f| f.window.clone());
        match existing {
            Some(Some(window)) => {
                if show {
                    window.set_bounds(Some(&bounds));
                    // Also called while it is out: it follows the window.
                    #[cfg(target_os = "linux")]
                    if window.is_visible() == 0 {
                        self.quiet_float_sidebar();
                    }
                    show_quietly(&window);
                    #[cfg(target_os = "linux")]
                    crate::panel_stack::keep_above(&window, self.top_page().as_ref(), false);
                } else {
                    window.hide();
                }
            }
            None if show => self.create_float_sidebar(bounds),
            // Window still being created (it shows itself when ready, if
            // `shown` says so), or nothing to hide.
            _ => {}
        }
        if let Some(f) = self.lock().win.float_bar.as_mut() {
            f.shown = show;
            f.touched &= show;
            #[cfg(target_os = "linux")]
            if !show {
                f.quiet_until = None;
            }
        }
    }

    /// How long the pointer has to rest in the hover zone before the
    /// floating sidebar slides out, in milliseconds (Settings → Appearance).
    /// 0 slides it out as the pointer arrives.
    pub fn set_hover_delay(&self, ms: u32) {
        self.lock().hover_delay_ms = ms;
    }

    /// How wide the hover zone along the window's edge is, in points
    /// (Settings → Appearance): how close the pointer has to come before the
    /// floating sidebar slides out. 0 leaves it to the window: `EDGE`, or
    /// `EDGE_OVER_PAGE` where a page reaches the edge.
    pub fn set_hover_distance(&self, points: u32) {
        if std::mem::replace(&mut self.lock().hover_distance, points) == points {
            return;
        }
        // One width for every window.
        for win in self.windows() {
            self.in_window(win, || self.update_edge_zone());
        }
    }

    /// The width of the current window's hover zone, in points.
    pub(crate) fn edge_width(&self) -> i32 {
        let set = self.lock().hover_distance;
        self.hover_zone_width(set)
    }

    /// The width the current window's hover zone takes with the hover
    /// distance at `points` (0: the window's own), in points: what Settings
    /// show while their slider moves (`zone_width`).
    pub fn hover_zone_width(&self, points: u32) -> i32 {
        let framed = self.content_inset() > 0;
        #[cfg(target_os = "linux")]
        let border = (self.frame_window()).map_or(0, |frame| self.resize_border(&frame));
        #[cfg(not(target_os = "linux"))]
        let border = 0;
        zone_width(points, framed, self.lock().sidebar_width, border)
    }

    /// The pointer arrived in the current window's hover zone (`true`) or
    /// left it, as each system's zone reports it (`mac::set_edge_zone`,
    /// `win::set_edge_zone`, `edge.rs`; every window has its own). The
    /// floating sidebar slides out once the pointer has rested there for the
    /// hover delay, so a pointer passing on to a window or screen beside
    /// this one leaves it hidden. An arrival while the pointer already waits
    /// there changes nothing; one in another window's zone ends the wait
    /// there, whichever of the two zones reports first.
    pub fn pointer_at_edge(&self, inside: bool) {
        let win = self.current_window();
        let (arrived, delay) = {
            let mut inner = self.lock();
            let here = |&(at, _): &(WindowId, std::time::Instant)| at == win;
            if !inside {
                inner.edge_arrived.take_if(|arrived| here(arrived));
                return;
            }
            if inner.edge_arrived.as_ref().is_some_and(here) {
                return;
            }
            let delay = inner.hover_delay_ms;
            inner.edge_arrived = (delay > 0).then(|| (win, std::time::Instant::now()));
            (inner.edge_arrived, delay)
        };
        let Some(arrived) = arrived else {
            self.show_float_sidebar(true);
            return;
        };
        Engine::post_delayed(
            Box::new(move || {
                let engine = Engine::global();
                // Not when the pointer left meanwhile, or left and came back
                // (a later wait of its own), or went on to another window's
                // zone.
                let rested = {
                    let mut inner = engine.lock();
                    let rested = inner.edge_arrived == Some(arrived);
                    if rested {
                        inner.edge_arrived = None;
                    }
                    rested
                };
                if rested {
                    engine.in_window(win, || {
                        // The zones that look where the pointer is (macOS,
                        // Windows, X11) see it leave only at their next look: once
                        // more now, for a delay shorter than their pace.
                        #[cfg(target_os = "windows")]
                        let still = crate::win::pointer_in_edge_zone(win);
                        #[cfg(target_os = "linux")]
                        let still = engine.pointer_in_edge_zone();
                        #[cfg(target_os = "macos")]
                        let still = crate::mac::pointer_in_edge_zone(win);
                        if still {
                            engine.show_float_sidebar(true);
                        }
                    });
                }
            }),
            i64::from(delay),
        );
    }

    /// A finger brought the floating sidebar out (the hover zone's page
    /// under Wayland). It takes the keyboard, and goes again when a page
    /// takes it back (`page_took_keyboard`): a finger leaves no pointer
    /// behind that could move out of it.
    pub fn touch_float_sidebar(&self) {
        self.show_float_sidebar(true);
        let shown = (self.lock().win.float_bar.as_mut()).is_some_and(|f| {
            f.touched = f.shown;
            f.shown
        });
        if shown {
            self.focus_float_sidebar();
        }
    }

    /// A page of the current window got the keyboard: a floating sidebar a
    /// finger brought out goes.
    pub(crate) fn page_took_keyboard(&self) {
        let touched = (self.lock().win.float_bar.as_ref()).is_some_and(|f| f.shown && f.touched);
        if touched {
            self.show_float_sidebar(false);
        }
    }

    /// Whether the floating sidebar is out.
    pub fn float_sidebar_shown(&self) -> bool {
        self.lock().win.float_bar.as_ref().is_some_and(|f| f.shown)
    }

    /// The floating sidebar's page, once it exists.
    pub(crate) fn float_sidebar_browser(&self) -> Option<Browser> {
        self.lock()
            .win
            .float_bar
            .as_ref()
            .and_then(|f| f.view.browser())
    }

    /// Focus the floating sidebar (its pop-ups ask for focus). It keeps the
    /// keyboard then, also just after sliding out (`quiet_float_sidebar`).
    pub(crate) fn focus_float_sidebar(&self) {
        let handles = (self.lock().win.float_bar.as_mut()).and_then(|f| {
            #[cfg(target_os = "linux")]
            {
                f.quiet_until = None;
            }
            Some((f.window.clone()?, f.view.clone()))
        });
        if let Some((window, view)) = handles {
            window.activate();
            view.request_focus();
        }
    }

    /// The floating sidebar is about to slide out on Linux: the keyboard it
    /// gets for being shown goes back to the page or panel that had it
    /// (`float_sidebar_activated`). Chromium under Wayland and the window
    /// manager under X11 give a window that is shown the keyboard; hovering
    /// is not choosing (`show_quietly`).
    #[cfg(target_os = "linux")]
    pub(crate) fn quiet_float_sidebar(&self) {
        if let Some(f) = self.lock().win.float_bar.as_mut() {
            f.quiet_until = Some(std::time::Instant::now() + QUIET);
        }
    }

    /// The floating sidebar's window got the keyboard: back to the page if
    /// that came from sliding out (`quiet_float_sidebar`), not from a click.
    /// To the page or panel that had it if it is on screen, else to the page
    /// in front.
    #[cfg(target_os = "linux")]
    fn float_sidebar_activated(&self) {
        let quiet = (self.lock().win.float_bar.as_mut())
            .and_then(|f| f.quiet_until.take())
            .is_some_and(|until| std::time::Instant::now() < until);
        if !quiet {
            return;
        }
        self.keyboard_to_page(None);
    }

    /// The current window's hover zone exists exactly while its docked
    /// sidebar is hidden, at the edge of the sidebar's side.
    pub(crate) fn update_edge_zone(&self) {
        let (frame, hidden) = (self.frame_window(), !self.sidebar_visible());
        // No zone, no wait in it (`pointer_at_edge`): it may not see the
        // pointer leave any more.
        if !hidden {
            let win = self.current_window();
            self.lock().edge_arrived.take_if(|&mut (at, _)| at == win);
        }
        let Some(frame) = frame else { return };
        let side = self.sidebar_side();
        let width = self.edge_width();
        // Not beside the top bar: its ends hold the window's buttons.
        let top = self.top_bar_offset();
        // macOS and Windows look where the pointer is, from the frame as it
        // lies then.
        #[cfg(not(target_os = "linux"))]
        {
            let at = hidden.then_some((width, top, side));
            #[cfg(target_os = "macos")]
            crate::mac::set_edge_zone(self.current_window(), frame.window_handle(), at);
            #[cfg(target_os = "windows")]
            crate::win::set_edge_zone(self.current_window(), frame.window_handle(), at);
        }
        #[cfg(target_os = "linux")]
        let zone = {
            let b = frame.bounds();
            Rect {
                x: match side {
                    SidebarSide::Left => b.x,
                    SidebarSide::Right => b.x + b.width - width,
                },
                y: b.y + top,
                width,
                height: (b.height - top).max(1),
            }
        };
        #[cfg(target_os = "linux")]
        self.set_edge_zone(&frame, hidden.then_some(&zone));
    }

    /// Along the edge of the sidebar's side, the window's height (below the
    /// top bar while it is on), the sidebar's width. Without the frame it
    /// reaches the window's edge, so the thin hover zone there lies under
    /// it and the pointer leaving the zone enters the panel, which hides
    /// when the pointer leaves it.
    fn float_bounds(&self) -> Option<Rect> {
        let frame = self.frame_window()?;
        let b = frame.bounds();
        let margin = if self.content_inset() > 0 { MARGIN } else { 0 };
        let top = self.top_bar_offset() + margin;
        let width = self.sidebar_width();
        Some(Rect {
            x: match self.sidebar_side() {
                SidebarSide::Left => b.x + margin,
                SidebarSide::Right => b.x + b.width - margin - width,
            },
            y: b.y + top,
            width,
            height: (b.height - top - margin).max(100),
        })
    }

    fn create_float_sidebar(&self, bounds: Rect) {
        let mut client = MagnetiteClient::overlay();
        let mut delegate = FloatViewDelegate::new();
        let Some(view) = browser_view_create(
            Some(&mut client),
            Some(&CefString::from("magnetite://ui/?float")),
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
        self.lock().win.float_bar = Some(FloatBar {
            window: None,
            view: view.clone(),
            shown: true,
            touched: false,
            #[cfg(target_os = "linux")]
            quiet_until: Some(std::time::Instant::now() + QUIET),
        });
        let mut wd = FloatWindowDelegate::new(view, bounds, self.current_window());
        window_create_top_level(Some(&mut wd));
    }
}

/// The hover zone's width, in points, for a hover distance of `points` (0:
/// the window's own) beside pages with the frame around them (`framed`) or
/// without, for a floating sidebar `sidebar` points wide. Never past the far
/// edge of that sidebar: the pointer that brought it out is over it then,
/// and it hides when the pointer leaves it. Wider than the window's resize
/// border (`border`), which the zone leaves to the window (`edge.rs`).
fn zone_width(points: u32, framed: bool, sidebar: i32, border: i32) -> i32 {
    let set = i32::try_from(points).unwrap_or(i32::MAX);
    let width = match (set, framed) {
        (1.., _) => set,
        (_, true) => EDGE,
        (_, false) => EDGE_OVER_PAGE,
    };
    let margin = if framed { MARGIN } else { 0 };
    width.min(margin + sidebar).max(border + 1)
}

/// Show the panel on top without taking the keyboard from the page: hovering
/// is not choosing. A click into the panel focuses it as usual, and the
/// pointer moves over it as over a focused window (hover, pointer-out). On
/// Linux the window system gives a window that is shown the keyboard all the
/// same: the floating sidebar hands it back (`quiet_float_sidebar`).
pub(crate) fn show_quietly(window: &Window) {
    #[cfg(target_os = "macos")]
    {
        crate::mac::hover_without_focus(window.window_handle());
        crate::mac::without_taking_focus(|| {
            window.show();
            window.bring_to_top();
        });
    }
    #[cfg(not(target_os = "macos"))]
    {
        window.show();
        window.bring_to_top();
    }
}

wrap_browser_view_delegate! {
    struct FloatViewDelegate {}
    impl ViewDelegate {}
    impl BrowserViewDelegate {
        fn browser_runtime_style(&self) -> RuntimeStyle { RuntimeStyle::ALLOY }
    }
}

wrap_window_delegate! {
    struct FloatWindowDelegate {
        view: BrowserView,
        bounds: Rect,
        // The window whose floating sidebar it is: the current one may be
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
                crate::mac::no_key_loop_focus(window.window_handle());
            }
            let engine = Engine::global();
            engine.in_window(self.win, || {
                let show = {
                    let mut inner = engine.lock();
                    let bar = inner.win.float_bar.as_mut();
                    bar.map(|f| {
                        f.window = Some(window.clone());
                        f.shown
                    })
                };
                if show == Some(true) {
                    show_quietly(window);
                    #[cfg(target_os = "linux")]
                    crate::panel_stack::keep_above(window, engine.top_page().as_ref(), false);
                }
            });
        }
        fn on_window_destroyed(&self, _window: Option<&mut Window>) {
            let engine = Engine::global();
            engine.in_window(self.win, || engine.lock().win.float_bar = None);
        }
        fn on_window_activation_changed(&self, _window: Option<&mut Window>, active: ::std::os::raw::c_int) {
            // Not from inside the activation: the keyboard moves again.
            #[cfg(target_os = "linux")]
            if active != 0 {
                let win = self.win;
                Engine::post(Box::new(move || {
                    let engine = Engine::global();
                    engine.in_window(win, || engine.float_sidebar_activated());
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
        // page windows' `can_resize`); the panel follows the frame's height.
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

#[cfg(test)]
mod tests {
    use super::zone_width;

    #[test]
    fn the_zone_width_follows_the_setting_within_its_limits() {
        // Auto: the gap beside framed pages, a thin strip over a page.
        assert_eq!(zone_width(0, true, 264, 0), 8);
        assert_eq!(zone_width(0, false, 264, 0), 3);
        assert_eq!(zone_width(30, false, 264, 0), 30);
        // Not past a slim sidebar's far edge.
        assert_eq!(zone_width(50, true, 40, 0), 46);
        assert_eq!(zone_width(50, false, 40, 0), 40);
        // Wider than a resize border (Wayland), however narrow the setting.
        assert_eq!(zone_width(1, true, 264, 4), 5);
        assert_eq!(zone_width(0, true, 264, 4), 8);
    }
}
