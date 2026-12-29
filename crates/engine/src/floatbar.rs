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
pub(crate) const MARGIN: i32 = 6;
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

/// How long a floating panel's page takes to slide out before its window
/// hides, in milliseconds (`float-out` in the UI's `index.css`).
const SLIDE_OUT_MS: i64 = 140;

/// Which of a window's hover zones: the one that slides the hidden sidebar
/// out, or the one of the top bar that hides itself (`floattop.rs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoverEdge {
    Sidebar,
    Top,
}

impl HoverEdge {
    /// Where the engine keeps the wait in this zone (`pointer_at_edge`).
    fn arrived(
        self,
        inner: &mut crate::engine::Inner,
    ) -> &mut Option<(WindowId, std::time::Instant)> {
        match self {
            Self::Sidebar => &mut inner.edge_arrived,
            Self::Top => &mut inner.top_arrived,
        }
    }
}

/// Where a hover zone lies in its frame, in points.
#[cfg(not(target_os = "linux"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Strip {
    /// `width` wide along the edge at `side`, from `top` below the frame's
    /// top edge down.
    Side {
        width: i32,
        top: i32,
        side: SidebarSide,
    },
    /// `height` tall along the top edge, the frame's whole width.
    Top { height: i32 },
}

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
        // Nor over a page in full screen.
        #[cfg(target_os = "macos")]
        if show && self.page_covers_window() {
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
                    self.float_leaving(HoverEdge::Sidebar, false);
                } else {
                    // At once when the docked sidebar takes its place.
                    self.hide_sliding(&window, HoverEdge::Sidebar, !self.sidebar_visible());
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

    /// Pages were raised (`show_content`, `show_split`): the floating sidebar,
    /// while it is out, goes back above them, and the keyboard stays where it
    /// is. Under a page it would lose the pointer that is over it, and hide:
    /// a tab archived in it brings the next page up. Linux:
    /// `raise_hidden_sidebar`.
    #[cfg(target_os = "macos")]
    pub(crate) fn raise_float_sidebar(&self) {
        let window = (self.lock().win.float_bar.as_ref())
            .filter(|f| f.shown)
            .and_then(|f| f.window.clone());
        if let Some(window) = window {
            crate::mac::without_taking_focus(|| window.bring_to_top());
        }
    }

    /// The floating sidebar and the floating top bar slide out before they
    /// hide (`true`, Settings → Appearance → Animations), or hide at once.
    pub fn set_float_animations(&self, on: bool) {
        self.lock().float_animations = on;
    }

    /// Hide `window`, the current window's floating panel at `edge`, which
    /// its state already calls hidden: with `slide`, and with animations
    /// on, its page slides out first (`floating.ts`) and the window hides
    /// when that is over, unless the panel was shown again meanwhile.
    pub(crate) fn hide_sliding(&self, window: &Window, edge: HoverEdge, slide: bool) {
        let slide = slide && window.is_visible() != 0 && self.lock().float_animations;
        if !slide || !self.float_leaving(edge, true) {
            window.hide();
            return;
        }
        let win = self.current_window();
        Engine::post_delayed(
            Box::new(move || {
                let engine = Engine::global();
                engine.in_window(win, || {
                    let inner = engine.lock();
                    let (window, shown) = match edge {
                        HoverEdge::Sidebar => (inner.win.float_bar.as_ref())
                            .map_or((None, false), |f| (f.window.clone(), f.shown)),
                        HoverEdge::Top => (inner.win.float_top.as_ref())
                            .map_or((None, false), |f| (f.window.clone(), f.shown)),
                    };
                    drop(inner);
                    if let Some(window) = window.filter(|_| !shown) {
                        window.hide();
                    }
                });
            }),
            SLIDE_OUT_MS,
        );
    }

    /// Tell the page of the current window's floating panel at `edge` that
    /// it slides out now (`true`), or is shown again. False if it has no
    /// page to tell.
    pub(crate) fn float_leaving(&self, edge: HoverEdge, leaving: bool) -> bool {
        let browser = match edge {
            HoverEdge::Sidebar => self.float_sidebar_browser(),
            HoverEdge::Top => self.float_top_bar_browser(),
        };
        let Some(frame) = browser.and_then(|b| b.main_frame()) else {
            return false;
        };
        self.eval_in_ui(
            &frame,
            &format!(
                "window.__magnetite && window.__magnetite.floatLeaving && window.__magnetite.floatLeaving({leaving})"
            ),
        );
        true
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

    /// The pointer arrived in the current window's hover zone at `edge`
    /// (`true`) or left it, as each system's zone reports it
    /// (`mac::set_edge_zone`, `win::set_edge_zone`, `edge.rs`; every window
    /// has its own). The floating sidebar, or the floating top bar, slides
    /// out once the pointer has rested there for the hover delay, so a
    /// pointer passing on to a window or screen beside this one leaves it
    /// hidden. An arrival while the pointer already waits there changes
    /// nothing; one in another window's zone ends the wait there, whichever
    /// of the two zones reports first.
    pub fn pointer_at_edge(&self, edge: HoverEdge, inside: bool) {
        let win = self.current_window();
        let (arrived, delay) = {
            let mut inner = self.lock();
            let delay = inner.hover_delay_ms;
            let waiting = edge.arrived(&mut inner);
            let here = |&(at, _): &(WindowId, std::time::Instant)| at == win;
            if !inside {
                waiting.take_if(|arrived| here(arrived));
                drop(inner);
                if edge == HoverEdge::Top {
                    self.pointer_left_top_bar();
                }
                return;
            }
            if waiting.as_ref().is_some_and(here) {
                return;
            }
            *waiting = (delay > 0).then(|| (win, std::time::Instant::now()));
            (*waiting, delay)
        };
        let Some(arrived) = arrived else {
            self.slide_out(edge);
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
                    let waiting = edge.arrived(&mut inner);
                    let rested = *waiting == Some(arrived);
                    if rested {
                        *waiting = None;
                    }
                    rested
                };
                if rested {
                    engine.in_window(win, || {
                        // The zones that look where the pointer is (macOS,
                        // Windows, X11) see it leave only at their next look: once
                        // more now, for a delay shorter than their pace.
                        if engine.pointer_in_zone(win, edge) {
                            engine.slide_out(edge);
                        }
                    });
                }
            }),
            i64::from(delay),
        );
    }

    /// What the hover zone at `edge` of the current window brings out.
    fn slide_out(&self, edge: HoverEdge) {
        match edge {
            HoverEdge::Sidebar => self.show_float_sidebar(true),
            HoverEdge::Top => self.show_float_top_bar(true),
        }
    }

    /// Whether the pointer is in the zone at `edge` of window `win`, the
    /// current one, right now. Where the zone is a window of its own
    /// (Wayland) its page reports the pointer leaving as it happens: true.
    #[cfg_attr(target_os = "linux", allow(unused_variables))]
    #[cfg_attr(not(target_os = "linux"), allow(clippy::unused_self))]
    pub(crate) fn pointer_in_zone(&self, win: WindowId, edge: HoverEdge) -> bool {
        #[cfg(target_os = "windows")]
        return crate::win::pointer_in_edge_zone(win, edge);
        #[cfg(target_os = "linux")]
        return self.pointer_in_edge_zone(edge);
        #[cfg(target_os = "macos")]
        return crate::mac::pointer_in_edge_zone(win, edge);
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
        self.page_took_keyboard_from_top_bar();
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
            #[cfg(target_os = "windows")]
            crate::win::let_activate(window.window_handle());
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

    /// The current window's hover zones: the sidebar's exists exactly while
    /// its docked sidebar is hidden, at the edge of the sidebar's side; the
    /// top bar's while the top bar hides itself, along the top edge, and
    /// not over a page in full screen.
    pub(crate) fn update_edge_zone(&self) {
        let (frame, hidden) = (self.frame_window(), !self.sidebar_visible());
        // Neither slides out over a page in full screen.
        #[cfg(target_os = "macos")]
        let hidden = hidden && !self.page_covers_window();
        let top_hidden = self.top_bar_hides() && self.lock().win.fullscreen_page.is_none();
        // No zone, no wait in it (`pointer_at_edge`): it may not see the
        // pointer leave any more.
        {
            let win = self.current_window();
            let mut inner = self.lock();
            if !hidden {
                inner.edge_arrived.take_if(|&mut (at, _)| at == win);
            }
            if !top_hidden {
                inner.top_arrived.take_if(|&mut (at, _)| at == win);
            }
        }
        let Some(frame) = frame else { return };
        let side = self.sidebar_side();
        let width = self.edge_width();
        // Not beside the top bar, docked or floating: its ends hold the
        // window's buttons.
        let top = self.top_bar_room();
        let height = self.top_edge_height();
        // macOS and Windows look where the pointer is, from the frame as it
        // lies then.
        #[cfg(not(target_os = "linux"))]
        {
            let (win, handle) = (self.current_window(), frame.window_handle());
            let at = hidden.then_some(Strip::Side { width, top, side });
            let at_top = top_hidden.then_some(Strip::Top { height });
            #[cfg(target_os = "macos")]
            use crate::mac::set_edge_zone;
            #[cfg(target_os = "windows")]
            use crate::win::set_edge_zone;
            set_edge_zone(win, handle, HoverEdge::Sidebar, at);
            set_edge_zone(win, handle, HoverEdge::Top, at_top);
        }
        #[cfg(target_os = "linux")]
        {
            let b = frame.bounds();
            let zone = Rect {
                x: match side {
                    SidebarSide::Left => b.x,
                    SidebarSide::Right => b.x + b.width - width,
                },
                y: b.y + top,
                width,
                height: (b.height - top).max(1),
            };
            let top_zone = Rect {
                x: b.x,
                y: b.y,
                width: b.width.max(1),
                height,
            };
            self.set_edge_zone(&frame, HoverEdge::Sidebar, hidden.then_some(&zone));
            self.set_edge_zone(&frame, HoverEdge::Top, top_hidden.then_some(&top_zone));
        }
    }

    /// Along the edge of the sidebar's side, the window's height (below the
    /// top bar while it is on, docked or floating), the sidebar's width. Without the frame it
    /// reaches the window's edge, so the thin hover zone there lies under
    /// it and the pointer leaving the zone enters the panel, which hides
    /// when the pointer leaves it.
    fn float_bounds(&self) -> Option<Rect> {
        let frame = self.frame_window()?;
        let b = frame.bounds();
        let margin = if self.content_inset() > 0 { MARGIN } else { 0 };
        let top = self.top_bar_room() + margin;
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
        create_quietly(&mut wd);
    }
}

/// The hover zone's width, in points, for a hover distance of `points` (0:
/// the window's own) beside pages with the frame around them (`framed`) or
/// without, for a floating sidebar `sidebar` points wide. Never past the far
/// edge of that sidebar: the pointer that brought it out is over it then,
/// and it hides when the pointer leaves it. Wider than the window's resize
/// border (`border`), which the zone leaves to the window (`edge.rs`).
pub(crate) fn zone_width(points: u32, framed: bool, sidebar: i32, border: i32) -> i32 {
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
/// same: the floating panels hand it back (`quiet_float_sidebar`).
pub(crate) fn show_quietly(window: &Window) {
    #[cfg(target_os = "macos")]
    {
        crate::mac::hover_without_focus(window.window_handle());
        crate::mac::without_taking_focus(|| {
            crate::content::show_in_place(window);
            window.bring_to_top();
        });
    }
    #[cfg(target_os = "windows")]
    crate::win::keep_inactive(window.window_handle());
    #[cfg(not(target_os = "macos"))]
    {
        window.show();
        window.bring_to_top();
    }
}

/// Make a floating panel's window: on Windows it does not take the keyboard
/// while it is made either (`show_quietly`).
pub(crate) fn create_quietly(delegate: &mut WindowDelegate) {
    #[cfg(target_os = "windows")]
    crate::win::create_inactive(|| {
        window_create_top_level(Some(delegate));
    });
    #[cfg(not(target_os = "windows"))]
    window_create_top_level(Some(delegate));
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
                crate::mac::mark_as_own_ui(window.window_handle());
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
