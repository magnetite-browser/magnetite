//! The hover zone along the frame's edge on the sidebar's side on Linux,
//! which slides the floating sidebar out while the docked one is hidden
//! (`floatbar.rs`), and the one along its top edge for the top bar that
//! hides itself (`floattop.rs`). The two display systems need different
//! things:
//!
//! - X11: as on Windows, a timer looks where the pointer is. Nothing lies
//!   over the pages, so the window manager has nothing to put in the wrong
//!   order, and the frame's resize border keeps working. A finger on a
//!   touch screen moves the pointer as well.
//! - Wayland: a program hears of the pointer only over its own windows. A
//!   slim see-through page of our UI (`magnetite://ui/edge`) lies over the
//!   zone in a window of its own, as on macOS, and says when the pointer
//!   arrives or leaves, or a finger touches it.

use std::cell::{Cell, RefCell};

use cef::*;

use crate::client::MagnetiteClient;
use crate::engine::{Engine, WindowId, WindowState};
use crate::floatbar::HoverEdge;

/// The zone's page under Wayland: the sidebar's, and the top bar's.
const EDGE_URL: &str = "magnetite://ui/edge";
const TOP_EDGE_URL: &str = "magnetite://ui/edge?top";

impl HoverEdge {
    /// Where a window keeps the zone's window under Wayland.
    fn window(self, win: &mut WindowState) -> &mut Option<EdgeWindow> {
        match self {
            Self::Sidebar => &mut win.edge,
            Self::Top => &mut win.top_edge,
        }
    }
}
/// How often the pointer is looked at under X11: quick enough to feel
/// immediate, as on Windows.
const EVERY_MS: i64 = 80;
/// Under Wayland the frame draws its own frame, and its outer points resize
/// it while it is neither maximized nor full screen (CEF's frameless
/// window); the zone's window leaves them to it.
const RESIZE_BORDER: i32 = 4;

/// A zone's window and page under Wayland, one per frame and zone.
pub(crate) struct EdgeWindow {
    pub window: Option<Window>,
    pub view: BrowserView,
    /// Where it is to be (screen DIP); none while there is no such zone.
    zone: Option<Rect>,
}

/// A frame's zone that is watched under X11.
struct Watched {
    win: WindowId,
    edge: HoverEdge,
    frame: Window,
    /// Screen DIP.
    zone: Rect,
    /// The pointer was in the zone at the last look: the engine hears when
    /// it comes in and when it goes (`Engine::pointer_at_edge`), not at
    /// every look.
    inside: bool,
}

thread_local! {
    static WATCHED: RefCell<Vec<Watched>> = const { RefCell::new(Vec::new()) };
    static LOOKING: Cell<bool> = const { Cell::new(false) };
}

impl Engine {
    /// Put the current window's hover zone at `edge`, along that edge of
    /// `frame`, at `zone` (screen DIP), or remove it (`None`).
    pub(crate) fn set_edge_zone(&self, frame: &Window, edge: HoverEdge, zone: Option<&Rect>) {
        if crate::cef_app::runs_on_x11() {
            watch(self.current_window(), edge, frame, zone);
            return;
        }
        let border = self.resize_border(frame) > 0;
        let zone = zone.map(|zone| {
            if border {
                clear_of_border(zone, &frame.bounds())
            } else {
                zone.clone()
            }
        });
        self.place_edge_window(edge, zone.as_ref());
    }

    /// How many of `frame`'s outer points the hover zone leaves to the
    /// frame's resize border: `RESIZE_BORDER` under Wayland while the window
    /// is neither maximized nor full screen, else none. Over a page (no
    /// frame around the pages) the page covers the border anyway, and under
    /// X11 nothing lies over it.
    pub(crate) fn resize_border(&self, frame: &Window) -> i32 {
        let free = !crate::cef_app::runs_on_x11()
            && self.content_inset() > 0
            && frame.is_maximized() == 0
            && frame.is_fullscreen() == 0;
        if free { RESIZE_BORDER } else { 0 }
    }

    /// Pages or a web panel were raised (`show_content`, `show_split`,
    /// `show_web_panel`): what the hidden sidebar has over them goes back
    /// above them. Under Wayland that is the zone's window where it lies
    /// over the pages (no frame around them, or a zone wider than the gap
    /// beside them); and the floating sidebar while
    /// it is out, unless a finger brought it out: a page shown now takes the
    /// keyboard, which sends that one away anyway (`page_took_keyboard`).
    /// `reshown`: as for `panel_stack::keep_above`.
    pub(crate) fn raise_hidden_sidebar(&self, reshown: bool) {
        if reshown && !crate::cef_app::runs_on_x11() {
            let inset = self.content_inset();
            let over_pages = [
                (HoverEdge::Sidebar, self.edge_width() > inset),
                (HoverEdge::Top, self.top_edge_height() > inset),
            ];
            for (edge, _) in over_pages.into_iter().filter(|&(_, over)| over) {
                let zone =
                    (edge.window(&mut self.lock().win).as_ref()).and_then(|e| e.window.clone());
                if let Some(window) = zone.filter(|w| w.is_visible() != 0) {
                    crate::panel_stack::keep_above(&window, None, true);
                }
            }
        }
        // The floating top bar while it is out, as the floating sidebar below.
        let top = (self.lock().win.float_top.as_ref())
            .filter(|f| f.shown)
            .map(|f| (f.window.clone(), f.touched));
        match top {
            Some((_, true)) => self.show_float_top_bar(false),
            Some((Some(window), false)) => {
                if reshown && !crate::cef_app::runs_on_x11() {
                    self.quiet_float_top_bar();
                }
                crate::panel_stack::keep_above(&window, self.top_page().as_ref(), reshown);
            }
            _ => {}
        }
        let float = (self.lock().win.float_bar.as_ref())
            .filter(|f| f.shown)
            .map(|f| (f.window.clone(), f.touched));
        match float {
            Some((_, true)) => self.show_float_sidebar(false),
            Some((Some(window), false)) => {
                // Shown again under Wayland, it would take the keyboard from
                // the page just shown.
                if reshown && !crate::cef_app::runs_on_x11() {
                    self.quiet_float_sidebar();
                }
                crate::panel_stack::keep_above(&window, self.top_page().as_ref(), reshown);
            }
            _ => {}
        }
    }

    /// Whether one of our windows is active: a frame, a floating sidebar, a
    /// page or panel, `DevTools`. Chromium follows that under any window
    /// manager, also one that names no active window (`_NET_ACTIVE_WINDOW`).
    fn ours_active(&self) -> bool {
        let windows: Vec<Window> = {
            let mut inner = self.lock();
            let frames: Vec<Window> = (inner.windows_mut())
                .flat_map(|(_, w)| {
                    let frame = w.frame.as_ref().map(|f| f.window.clone());
                    frame
                        .into_iter()
                        .chain(w.float_bar.as_ref().and_then(|f| f.window.clone()))
                        .chain(w.float_top.as_ref().and_then(|f| f.window.clone()))
                })
                .collect();
            let pages = inner.contents.values().filter_map(|c| c.window.clone());
            let tools = inner.docked.values().filter_map(|d| d.window.clone());
            frames.into_iter().chain(pages).chain(tools).collect()
        };
        windows.iter().any(|w| w.is_active() != 0)
    }

    /// Whether the pointer is in the current window's zone at `edge` now, as
    /// the next look would find it (X11). Under Wayland the zone's page
    /// reports the pointer leaving as it happens.
    pub(crate) fn pointer_in_edge_zone(&self, edge: HoverEdge) -> bool {
        if !crate::cef_app::runs_on_x11() {
            return true;
        }
        let win = self.current_window();
        let zone = WATCHED.with_borrow(|watched| {
            (watched.iter().find(|w| w.win == win && w.edge == edge))
                .map(|w| (w.frame.clone(), w.zone.clone()))
        });
        zone.is_some_and(|(frame, zone)| pointer_in(&frame, &zone)) && self.ours_active()
    }

    /// Under Wayland: the window of the zone at `edge` at `zone`, or hidden
    /// (`None`).
    fn place_edge_window(&self, edge: HoverEdge, zone: Option<&Rect>) {
        let existing = (edge.window(&mut self.lock().win).as_mut()).map(|at| {
            let before = std::mem::replace(&mut at.zone, zone.cloned());
            (at.window.clone(), before)
        });
        // How far the zone reaches into the window.
        let reach = |zone: &Rect| match edge {
            HoverEdge::Sidebar => zone.width,
            HoverEdge::Top => zone.height,
        };
        match (existing, zone) {
            (Some((Some(window), before)), Some(zone)) => {
                window.set_bounds(Some(zone));
                // Grown over the pages (a wider hover distance): shown
                // again, above them, as `raise_hidden_sidebar` does when a
                // page is shown; a page above it would keep the pointer.
                let before = before.as_ref().map_or(0, reach);
                let over_pages = reach(zone) > before && reach(zone) > self.content_inset();
                if window.is_visible() == 0 {
                    crate::content::show_in_place(&window);
                } else if over_pages {
                    crate::panel_stack::keep_above(&window, None, true);
                }
            }
            (Some((Some(window), _)), None) => window.hide(),
            (None, Some(zone)) => self.create_edge_window(edge, zone),
            // Still being made (it shows itself when ready if `zone` still
            // says so), or nothing to hide.
            _ => {}
        }
    }

    /// See-through where the CEF in use can do it (`cef_app::clear_pages`),
    /// as macOS's invisible window is; else in the colour the frame has now
    /// (the CEF releases with Wayland support can).
    fn create_edge_window(&self, edge: HoverEdge, zone: &Rect) {
        let background = if crate::cef_app::clear_pages() {
            crate::cef_app::CLEAR_BACKGROUND
        } else {
            self.lock().win.chrome_color
        };
        let Some(view) = browser_view_create(
            Some(&mut MagnetiteClient::overlay()),
            Some(&CefString::from(match edge {
                HoverEdge::Sidebar => EDGE_URL,
                HoverEdge::Top => TOP_EDGE_URL,
            })),
            Some(&BrowserSettings {
                background_color: background,
                ..Default::default()
            }),
            None,
            None,
            Some(&mut EdgeViewDelegate::new()),
        ) else {
            return;
        };
        *edge.window(&mut self.lock().win) = Some(EdgeWindow {
            window: None,
            view: view.clone(),
            zone: Some(zone.clone()),
        });
        let mut delegate = EdgeWindowDelegate::new(view, zone.clone(), self.current_window(), edge);
        window_create_top_level(Some(&mut delegate));
    }
}

/// Watch `frame`'s zone at `edge` (window `win`) under X11, or stop
/// (`None`). A pointer already resting in a new zone counts once it leaves
/// and comes back, as under Wayland (`Edge.tsx`).
fn watch(win: WindowId, edge: HoverEdge, frame: &Window, zone: Option<&Rect>) {
    WATCHED.with_borrow_mut(|watched| {
        let before = (watched.iter().position(|w| w.win == win && w.edge == edge))
            .map(|at| watched.swap_remove(at).inside);
        if let Some(zone) = zone {
            let inside = before.unwrap_or_else(|| pointer_in(frame, zone));
            watched.push(Watched {
                win,
                edge,
                frame: frame.clone(),
                zone: zone.clone(),
                inside,
            });
        }
    });
    if zone.is_some() && !LOOKING.replace(true) {
        Engine::post_delayed(Box::new(look), EVERY_MS);
    }
}

/// One look at the pointer; again in `EVERY_MS` while a zone is watched.
/// Only the zone of the window the user works in (the current one) counts,
/// as on Windows: another window of ours may lie over this one's edge (on
/// macOS each zone is a window of its own, which such a window covers). And
/// only while one of our windows is active: another program's window may
/// lie over it (`ours_active`).
fn look() {
    let engine = Engine::global();
    let current = engine.current_window();
    let moved = WATCHED.with_borrow_mut(|watched| {
        watched.retain(|w| w.frame.is_valid() != 0);
        // Asked once a look, and only with the pointer in a zone.
        let mut ours = None;
        let mut moved = Vec::new();
        for w in watched.iter_mut() {
            let inside = w.win == current
                && pointer_in(&w.frame, &w.zone)
                && *ours.get_or_insert_with(|| engine.ours_active());
            if inside != w.inside {
                moved.push((w.win, w.edge, inside));
            }
            w.inside = inside;
        }
        // Leaving first: the engine waits in one zone at a time, and the
        // current window may have changed since the last look.
        moved.sort_by_key(|&(_, _, inside)| inside);
        moved
    });
    for (win, edge, inside) in moved {
        engine.in_window(win, || engine.pointer_at_edge(edge, inside));
    }
    if WATCHED.with_borrow(Vec::is_empty) {
        LOOKING.set(false);
    } else {
        Engine::post_delayed(Box::new(look), EVERY_MS);
    }
}

/// Whether the pointer is in `zone` of `frame`, a frame on screen.
fn pointer_in(frame: &Window, zone: &Rect) -> bool {
    if frame.is_visible() == 0 || frame.is_minimized() != 0 {
        return false;
    }
    crate::x11::pointer_over(frame.window_handle())
        .is_some_and(|(at, width)| in_zone(at, width, &frame.bounds(), zone))
}

/// Whether the pointer, `at` pixels from the top left corner of a frame
/// `width` pixels wide whose bounds are `frame`, is in `zone`. Both
/// rectangles in screen DIP.
fn in_zone(at: (i32, i32), width: u32, frame: &Rect, zone: &Rect) -> bool {
    if frame.width <= 0 || width == 0 {
        return false;
    }
    let scale = f64::from(width) / f64::from(frame.width);
    let x = f64::from(frame.x) + f64::from(at.0) / scale;
    let y = f64::from(frame.y) + f64::from(at.1) / scale;
    (f64::from(zone.x)..f64::from(zone.x + zone.width)).contains(&x)
        && (f64::from(zone.y)..f64::from(zone.y + zone.height)).contains(&y)
}

/// `zone` without the frame's resize border (`RESIZE_BORDER`), for a frame
/// whose bounds are `frame`. Both in screen DIP. The zone is wider than the
/// border (`Engine::hover_zone_width`), so some of it is always left.
fn clear_of_border(zone: &Rect, frame: &Rect) -> Rect {
    let left = zone.x.max(frame.x + RESIZE_BORDER);
    let right = (zone.x + zone.width).min(frame.x + frame.width - RESIZE_BORDER);
    let top = zone.y.max(frame.y + RESIZE_BORDER);
    let bottom = (zone.y + zone.height).min(frame.y + frame.height - RESIZE_BORDER);
    Rect {
        x: left,
        y: top,
        width: (right - left).max(1),
        height: (bottom - top).max(1),
    }
}

wrap_browser_view_delegate! {
    struct EdgeViewDelegate {}
    impl ViewDelegate {
        // As the window's (below): CEF paints the view in the theme's colour
        // after each theme change.
        fn on_theme_changed(&self, view: Option<&mut View>) {
            if let Some(view) = view
                && crate::cef_app::clear_pages()
            {
                view.set_background_color(0);
            }
        }
    }
    impl BrowserViewDelegate {
        fn browser_runtime_style(&self) -> RuntimeStyle { RuntimeStyle::ALLOY }
    }
}

wrap_window_delegate! {
    struct EdgeWindowDelegate {
        view: BrowserView,
        bounds: Rect,
        win: WindowId,
        edge: HoverEdge,
    }
    impl ViewDelegate {
        // CEF paints a window in the theme's colour after each theme change:
        // see-through again, as the page in it is.
        fn on_theme_changed(&self, view: Option<&mut View>) {
            if let Some(view) = view
                && crate::cef_app::clear_pages()
            {
                view.set_background_color(0);
            }
        }
    }
    impl PanelDelegate {}
    impl WindowDelegate {
        fn on_window_created(&self, window: Option<&mut Window>) {
            let Some(window) = window else { return };
            window.set_to_fill_layout();
            let mut v = View::from(&self.view);
            window.add_child_view(Some(&mut v));
            let engine = Engine::global();
            let zone = engine.in_window(self.win, || {
                let mut inner = engine.lock();
                let edge = self.edge.window(&mut inner.win).as_mut()?;
                edge.window = Some(window.clone());
                edge.zone.clone()
            });
            if let Some(zone) = zone.flatten() {
                window.set_bounds(Some(&zone));
                crate::content::show_in_place(window);
            }
        }
        fn on_window_destroyed(&self, _window: Option<&mut Window>) {
            let engine = Engine::global();
            engine.in_window(self.win, || *self.edge.window(&mut engine.lock().win) = None);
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
        // Else its first size would be its only one (see the page windows'
        // `can_resize`): the zone changes with the frame's height and frame.
        fn can_resize(&self, _window: Option<&mut Window>) -> ::std::os::raw::c_int { 1 }
        fn is_frameless(&self, _window: Option<&mut Window>) -> ::std::os::raw::c_int { 1 }
        fn with_standard_window_buttons(&self, _window: Option<&mut Window>) -> ::std::os::raw::c_int { 0 }
        fn can_close(&self, _window: Option<&mut Window>) -> ::std::os::raw::c_int { 1 }
        fn window_runtime_style(&self) -> RuntimeStyle { RuntimeStyle::ALLOY }
    }
}

#[cfg(test)]
mod tests {
    use super::{clear_of_border, in_zone};
    use cef::Rect;

    const fn rect(x: i32, y: i32, width: i32, height: i32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn the_pointer_is_measured_from_the_frame_in_its_pixels() {
        let frame = rect(100, 50, 800, 600);
        let zone = rect(100, 90, 8, 560);
        assert!(in_zone((0, 40), 800, &frame, &zone));
        assert!(in_zone((7, 599), 800, &frame, &zone));
        // Beside it, above it, below the frame.
        assert!(!in_zone((8, 300), 800, &frame, &zone));
        assert!(!in_zone((0, 39), 800, &frame, &zone));
        assert!(!in_zone((0, 600), 800, &frame, &zone));
    }

    #[test]
    fn at_twice_the_scale_the_zone_is_twice_as_many_pixels_wide() {
        let frame = rect(100, 50, 800, 600);
        let zone = rect(100, 50, 8, 600);
        assert!(in_zone((15, 10), 1600, &frame, &zone));
        assert!(!in_zone((16, 10), 1600, &frame, &zone));
    }

    #[test]
    fn with_the_sidebar_on_the_right_the_zone_is_the_right_edge() {
        let frame = rect(100, 50, 800, 600);
        let zone = rect(897, 50, 3, 600);
        assert!(in_zone((797, 10), 800, &frame, &zone));
        assert!(in_zone((799, 10), 800, &frame, &zone));
        assert!(!in_zone((796, 10), 800, &frame, &zone));
        assert!(!in_zone((0, 10), 800, &frame, &zone));
    }

    #[test]
    fn the_zones_window_leaves_the_frames_resize_border_free() {
        let frame = rect(100, 50, 800, 600);
        let parts = |r: Rect| (r.x, r.y, r.width, r.height);
        // Left, without the top bar: in from the side, the top and the bottom.
        let left = clear_of_border(&rect(100, 50, 8, 600), &frame);
        assert_eq!(parts(left), (104, 54, 4, 592));
        // Right, below a top bar: only the side and the bottom.
        let right = clear_of_border(&rect(892, 92, 8, 558), &frame);
        assert_eq!(parts(right), (892, 92, 4, 554));
    }
}
