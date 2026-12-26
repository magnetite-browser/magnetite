//! The frame window: the top bar view (when on) above the body, which holds
//! the sidebar view and, beside it, the developer bar (while the page in
//! front has developer tools) above the content panel.

use cef::*;
use serde::{Deserialize, Serialize};

use crate::client::MagnetiteClient;
use crate::engine::{Engine, WindowId, WindowState};
use crate::events::{ContentId, EngineEvent};
use crate::placement::WindowPlacement;

/// How long a window's bounds stay unchanged before they count as where it
/// is (`Engine::frame_bounds_changed`).
const BOUNDS_SETTLE_MS: i64 = 300;

/// When the frame shows around the pages: the gap to the window's edges and
/// the sidebar, and the pages' rounded corners. Without it a page reaches
/// the window's edges, with square corners.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PageFrame {
    #[default]
    Always,
    /// Not while the window is full screen.
    Windowed,
    Never,
}

impl PageFrame {
    /// Whether a window that is `fullscreen` or not has the frame.
    fn shows(self, fullscreen: bool) -> bool {
        match self {
            Self::Always => true,
            Self::Windowed => !fullscreen,
            Self::Never => false,
        }
    }
}

/// The side of the window the docked sidebar is on; the pages, the hover
/// edge of the hidden sidebar and the web panels follow it. The app puts it
/// on the right only with the top bar, which then holds the window's
/// buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SidebarSide {
    #[default]
    Left,
    Right,
}

pub(crate) struct FrameState {
    pub window: Window,
    /// The row below the top bar: sidebar view and pages column, in the
    /// order of the sidebar's side.
    pub body: Panel,
    pub sidebar_view: BrowserView,
    /// The top bar's view, made the first time it is turned on.
    pub top_bar_view: Option<BrowserView>,
    pub top_bar_browser: Option<Browser>,
    /// Beside the sidebar: the cookie bar and the developer bar above the
    /// content panel.
    pub pages_column: Panel,
    /// The developer bar's view, made the first time it shows.
    pub dev_bar_view: Option<BrowserView>,
    pub dev_bar_browser: Option<Browser>,
    /// The cookie bar's view, made the first time it shows.
    pub cookie_bar_view: Option<BrowserView>,
    pub cookie_bar_browser: Option<Browser>,
    pub content_panel: Panel,
    pub sidebar_browser: Option<Browser>,
    /// The page behind the tabs, filling the content panel: the frame
    /// around the pages, the strip with the window's buttons above them
    /// (`caption_height`), the hint in a window without a page.
    pub empty: Option<crate::empty::EmptyPage>,
    /// The colour `Engine::set_chrome_color` last gave the panels; none
    /// before its first call on this frame.
    pub chrome_painted: Option<u32>,
}

impl Engine {
    /// Create a frame window: the first one after `EngineEvent::Ready`, any
    /// further one as a new window, which is the current one from here on.
    /// It opens at `placement` (fitted onto a screen) where one with a size
    /// is given, else centred. `EngineEvent::FrameCreated` follows, and
    /// `FramePlaced` first if the window opens elsewhere than `placement`.
    pub fn create_frame(&self, placement: Option<WindowPlacement>) -> WindowId {
        let given = placement.filter(|p| p.width > 0 && p.height > 0);
        let placement = given.map(WindowPlacement::on_screen);
        let win = {
            let mut inner = self.lock();
            // The first window is there from the start, without its frame.
            if inner.win.frame.is_some() {
                let id = inner.next_window;
                inner.next_window += 1;
                // Light or dark as the window before, until its first state.
                let mut fresh = WindowState::new();
                fresh.chrome_color = inner.win.chrome_color;
                let before = std::mem::replace(&mut inner.win, fresh);
                let before_id = inner.set_current(self, id);
                inner.parked.insert(before_id, before);
            }
            inner.win.placement = placement;
            inner.current
        };
        // Moved onto a screen: saved so, it opens there again, not back
        // on the screen that was gone this time.
        if let Some(placement) = placement.filter(|p| given != Some(*p)) {
            self.emit(EngineEvent::FramePlaced { win, placement });
        }
        let mut delegate = FrameWindowDelegate::new(win, placement);
        window_create_top_level(Some(&mut delegate));
        win
    }

    /// The window every call that names none works on: the one the user
    /// used last, unless `enter` chose another.
    pub fn current_window(&self) -> WindowId {
        self.current.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Every window, in the order they were made.
    pub fn windows(&self) -> Vec<WindowId> {
        let mut inner = self.lock();
        let mut ids: Vec<WindowId> = inner.windows_mut().map(|(id, _)| id).collect();
        ids.sort_unstable();
        ids
    }

    /// Take New Window out of the menu bar, or put it back (the app's single
    /// window mode). Its key still reaches the app as before, also with the
    /// last window closed, when it brings that window back.
    #[allow(clippy::unused_self)] // an Engine method like its siblings
    pub fn hide_new_window_item(&self, hidden: bool) {
        #[cfg(target_os = "macos")]
        crate::menubar::set_hidden(crate::events::Shortcut::NewWindow, hidden);
        #[cfg(not(target_os = "macos"))]
        let _ = hidden;
    }

    /// Make `win` the current window. False if there is no such window.
    pub fn enter(&self, win: WindowId) -> bool {
        let mut inner = self.lock();
        if inner.current == win {
            return true;
        }
        let Some(next) = inner.parked.remove(&win) else {
            return false;
        };
        let before = std::mem::replace(&mut inner.win, next);
        let before_id = inner.set_current(self, win);
        inner.parked.insert(before_id, before);
        true
    }

    /// Run `f` with `win` as the current window, then go back to the window
    /// that was current, unless `f` itself moved on to another one. `None`
    /// if there is no such window. Never call it with the engine locked.
    pub fn in_window<R>(&self, win: WindowId, f: impl FnOnce() -> R) -> Option<R> {
        let before = self.current_window();
        if !self.enter(win) {
            return None;
        }
        let result = f();
        if self.current_window() == win {
            self.enter(before);
        }
        Some(result)
    }

    /// `in_window` for a window the user is not in: it shows its pages where
    /// it is, on another desktop too, and leaves the keyboard alone.
    pub fn in_window_aside<R>(&self, win: WindowId, f: impl FnOnce() -> R) -> Option<R> {
        let before = std::mem::replace(&mut self.lock().aside, true);
        let result = self.in_window(win, f);
        self.lock().aside = before;
        result
    }

    /// Whether `in_window_aside` is at work.
    pub(crate) fn aside(&self) -> bool {
        self.lock().aside
    }

    /// The window whose sidebar, top bar, floating sidebar, empty page, web
    /// panel strip or hover zone is browser `id`, or whose page it is.
    pub(crate) fn window_of_browser(&self, id: i32) -> Option<WindowId> {
        self.find_browser(id).map(|(win, _)| win)
    }

    /// Browser `id`, if it is one of those `window_of_browser` knows (the
    /// page a file is dragged from, `Engine::drag_file`).
    #[cfg(target_os = "macos")]
    pub(crate) fn browser_by_id(&self, id: i32) -> Option<Browser> {
        self.find_browser(id).map(|(_, browser)| browser)
    }

    fn find_browser(&self, id: i32) -> Option<(WindowId, Browser)> {
        let is = |b: Option<&Browser>| b.filter(|b| b.identifier() == id).cloned();
        let mut inner = self.lock();
        if let Some(found) =
            (inner.contents.values()).find_map(|c| Some((c.home, is(c.browser.as_ref())?)))
        {
            return Some(found);
        }
        inner.windows_mut().find_map(|(win, w)| {
            let frame = w.frame.as_ref();
            let float = w.float_bar.as_ref().and_then(|f| f.view.browser());
            let float_top = w.float_top.as_ref().and_then(|f| f.view.browser());
            let empty = frame.and_then(|f| f.empty.as_ref()?.browser());
            #[cfg(target_os = "linux")]
            let strip = w.panel_strip.as_ref().and_then(|(view, _)| view.browser());
            #[cfg(not(target_os = "linux"))]
            let strip = None;
            #[cfg(target_os = "linux")]
            let edge = w.edge.as_ref().and_then(|e| e.view.browser());
            #[cfg(not(target_os = "linux"))]
            let edge = None;
            #[cfg(target_os = "linux")]
            let top_edge = w.top_edge.as_ref().and_then(|e| e.view.browser());
            #[cfg(not(target_os = "linux"))]
            let top_edge = None;
            let browser = is(frame.and_then(|f| f.sidebar_browser.as_ref()))
                .or_else(|| is(empty.as_ref()))
                .or_else(|| is(frame.and_then(|f| f.top_bar_browser.as_ref())))
                .or_else(|| is(frame.and_then(|f| f.dev_bar_browser.as_ref())))
                .or_else(|| is(frame.and_then(|f| f.cookie_bar_browser.as_ref())))
                .or_else(|| is(float.as_ref()))
                .or_else(|| is(float_top.as_ref()))
                .or_else(|| is(strip.as_ref()))
                .or_else(|| is(edge.as_ref()))
                .or_else(|| is(top_edge.as_ref()))?;
            Some((win, browser))
        })
    }

    /// Close window `win`; its pages stay loaded in another one where they
    /// can move (`leave_window`). The last window does not close this way:
    /// it hides on macOS (`hide_frame`) and asks to quit elsewhere.
    pub fn close_window(&self, win: WindowId) {
        let frame = {
            let inner = self.lock();
            if inner.parked.is_empty() {
                return;
            }
            (inner.window(win))
                .and_then(|w| w.frame.as_ref())
                .map(|f| f.window.clone())
        };
        if let Some(frame) = frame {
            frame.close();
        }
    }

    /// Gap between the page and the frame edges / sidebar, in DIP, while
    /// the frame around the pages shows (`PageFrame`).
    pub const CONTENT_INSET: i32 = 8;
    /// Corner radius of a page inside the frame, in DIP.
    pub(crate) const PAGE_RADIUS: i32 = 10;
    /// How far the window-drag strip reaches into the top of the pages.
    const GRAB_OVERLAP: i32 = 6;
    /// Height of the top bar (`magnetite://ui/topbar`).
    pub const TOP_BAR_HEIGHT: i32 = 42;
    /// Height of the developer bar (`magnetite://ui/devbar`).
    pub const DEV_BAR_HEIGHT: i32 = 36;
    /// Height of the cookie bar (`magnetite://ui/cookiebar`).
    pub const COOKIE_BAR_HEIGHT: i32 = 36;
    /// Height of the strip with the window's buttons above the pages
    /// (`caption_height`): that of Windows' own buttons.
    const CAPTION_HEIGHT: i32 = 32;
    /// Width of the window's buttons at the strip's right end: three of
    /// Windows' own size, 46 wide each (`CaptionButtons.tsx`).
    const CAPTION_BUTTONS_WIDTH: i32 = 3 * 46;

    /// Keep the current window's drag strip along the top of its page area,
    /// above the page windows (see `mac::set_grab_strip`).
    pub(crate) fn update_grab_strip(&self) {
        let Some(window) = self.frame_window() else {
            return;
        };
        let panel = self.content_panel_in_screen();
        let strip = Rect {
            height: self.content_inset() + Self::GRAB_OVERLAP,
            ..panel
        };
        #[cfg(target_os = "macos")]
        if self.page_covers_window() {
            crate::mac::remove_grab_strip(self.current_window());
        } else {
            crate::mac::set_grab_strip(self.current_window(), window.window_handle(), &strip);
        }
        #[cfg(not(target_os = "macos"))]
        let _ = (window, strip);
        self.update_edge_zone();
    }

    /// Show page `id`'s status text (the hovered link) as a pill near the
    /// bottom of that page; empty text hides it. Elsewhere Chromium's own
    /// status bubble stays on.
    #[cfg_attr(not(target_os = "macos"), allow(clippy::unused_self))]
    pub(crate) fn show_status(&self, id: ContentId, text: &str) {
        #[cfg(target_os = "macos")]
        {
            let frame = self.frame_window();
            // The pill is the frame's: none over a mini window.
            let page = (self.lock().contents.get(&id))
                .filter(|c| c.mini.is_none())
                .and_then(|c| c.window.clone());
            // Background tabs report status too; only a page on screen shows it.
            if let (Some(frame), Some(page)) = (frame, page.filter(|w| w.is_visible() != 0)) {
                crate::mac::set_status_pill(frame.window_handle(), &page.bounds(), text);
            }
        }
        #[cfg(not(target_os = "macos"))]
        let _ = (id, text);
    }

    /// Screen rectangle (DIP) the content windows must cover: the content
    /// panel minus an inset so the page floats inside the frame. A web
    /// panel lies over it. With the sidebar hidden and no top bar the pages
    /// cover the window's own buttons: the floating sidebar has them then.
    pub fn content_rect(&self) -> Rect {
        self.inset(&self.content_panel_in_screen())
    }

    /// Whether the current window has the frame around its pages.
    pub(crate) fn page_frame_shows(inner: &crate::engine::Inner) -> bool {
        let fullscreen = (inner.win.frame.as_ref()).is_some_and(|f| f.window.is_fullscreen() != 0);
        inner.page_frame.shows(fullscreen)
    }

    /// The gap around the current window's pages: none without the frame.
    pub(crate) fn content_inset(&self) -> i32 {
        if Self::page_frame_shows(&self.lock()) {
            Self::CONTENT_INSET
        } else {
            0
        }
    }

    /// The corner radius page `id` has where it is placed now: square
    /// without the frame, unless it floats over the pages (a peek, a web
    /// panel).
    pub(crate) fn corner_radius(&self, id: ContentId) -> i32 {
        let inner = self.lock();
        if inner.win.fullscreen_page == Some(id) {
            return 0;
        }
        let floats = inner.win.peek == Some(id) || inner.win.web_panel == Some(id);
        if floats || Self::page_frame_shows(&inner) {
            Self::PAGE_RADIUS
        } else {
            0
        }
    }

    /// Which corners of `rect` (on screen) lie in a corner of the current
    /// window: top left, top right, bottom left, bottom right. None in full
    /// screen, where the window has no round corners.
    #[cfg(target_os = "macos")]
    pub(crate) fn in_window_corner(&self, rect: &Rect) -> [bool; 4] {
        let Some(window) = self.frame_window().filter(|w| w.is_fullscreen() == 0) else {
            return [false; 4];
        };
        let b = window.bounds();
        let (left, top) = (rect.x == b.x, rect.y == b.y);
        let right = rect.x + rect.width == b.x + b.width;
        let bottom = rect.y + rect.height == b.y + b.height;
        [left && top, right && top, left && bottom, right && bottom]
    }

    /// When the frame around the pages shows, in every window.
    pub fn set_page_frame(&self, frame: PageFrame) {
        if std::mem::replace(&mut self.lock().page_frame, frame) == frame {
            return;
        }
        for win in self.windows() {
            self.in_window(win, || self.apply_page_frame());
        }
        // Windows has one outline for all windows, and the last window gone
        // through took it: it is the current window's.
        let focus = self.lock().win.focused_pane;
        self.update_focus_ring(focus);
    }

    /// The frame around the current window's pages came or went (the
    /// setting, full screen): the pages take their new place and corners.
    fn apply_page_frame(&self) {
        self.reposition_contents();
        self.apply_drag_regions();
        // The floating top bar keeps the frame's gap too.
        self.sync_float_top_bar();
        // The outline of a split's focused page has the page's corners.
        let focus = self.lock().win.focused_pane;
        self.update_focus_ring(focus);
    }

    /// The content panel `r` without the frame's inset around the pages.
    fn inset(&self, r: &Rect) -> Rect {
        let i = self.content_inset();
        Rect {
            x: r.x + i,
            y: r.y + i,
            width: (r.width - 2 * i).max(1),
            height: (r.height - 2 * i).max(1),
        }
    }

    /// Where the page behind the tabs draws a web panel's close button
    /// outside macOS, in the window (`Empty.tsx`): beyond the panel's far
    /// edge, in reach while no page lies over it.
    fn panel_close_in_window(&self) -> Option<Rect> {
        let (width, side) = {
            let inner = self.lock();
            inner.win.web_panel.filter(|_| !cfg!(target_os = "macos"))?;
            (inner.win.web_panel_width, inner.sidebar_side)
        };
        let area = self.inset(&self.content_panel_in_window());
        let panel = crate::content::web_panel_rect(&area, width, side);
        let gap = crate::content::SPLIT_GAP;
        let disc = i32::from(crate::panel_close::SIZE);
        let margin = crate::panel_close::MARGIN;
        Some(Rect {
            x: match side {
                SidebarSide::Left => panel.x + panel.width + gap + margin,
                SidebarSide::Right => panel.x - gap - margin - disc,
            },
            y: panel.y + margin,
            width: disc,
            height: disc,
        })
    }

    /// Draggable areas of the frame: the `app-region: drag` zones of the
    /// top bar, the sidebar, the cookie bar and the developer bar pages
    /// (the last two have some only on Windows, at the window's top), the
    /// strip with the window's buttons above the pages, and the whole
    /// content panel. Pages sit in child windows above the panel, so only
    /// the gaps around them (top edge, sides, split gutters) end up moving
    /// the window. Not the button beside a web panel while no page is under
    /// it: a click on it closes the panel. Nor, on Linux, the dividers the
    /// page behind the tabs draws in the gaps (`page_dividers`): they resize.
    pub(crate) fn apply_drag_regions(&self) {
        let (window, sidebar, top_bar, bars, sidebar_x) = {
            let inner = self.lock();
            let Some(f) = inner.win.frame.as_ref() else {
                return;
            };
            let sidebar = if inner.win.sidebar_visible {
                inner.win.sidebar_drag.clone()
            } else {
                Vec::new()
            };
            let top_bar = if inner.top_bar_visible && !inner.top_bar_auto_hide {
                inner.win.top_bar_drag.clone()
            } else {
                Vec::new()
            };
            // Each bar's zones, with how far the bar is below the top of the
            // bars and how high it is.
            let mut bars = Vec::new();
            if inner.win.cookie_bar_visible {
                let at = (0, Self::COOKIE_BAR_HEIGHT);
                bars.extend(inner.win.cookie_bar_drag.iter().map(|r| (r.clone(), at)));
            }
            if inner.win.dev_bar_visible {
                let below = if inner.win.cookie_bar_visible {
                    Self::COOKIE_BAR_HEIGHT
                } else {
                    0
                };
                let at = (below, Self::DEV_BAR_HEIGHT);
                bars.extend(inner.win.dev_bar_drag.iter().map(|r| (r.clone(), at)));
            }
            let sidebar_x = match inner.sidebar_side {
                SidebarSide::Left => 0,
                SidebarSide::Right => f.window.bounds().width - inner.sidebar_width,
            };
            (f.window.clone(), sidebar, top_bar, bars, sidebar_x)
        };
        let caption = Self::caption_height(&self.lock());
        // The sidebar page reports bounds within itself, below the top bar
        // and, on the right, beyond the pages.
        let below = |mut r: DraggableRegion| {
            r.bounds.x += sidebar_x;
            r.bounds.y += self.top_bar_offset();
            r
        };
        let mut regions = vec![DraggableRegion {
            bounds: self.content_panel_in_window(),
            draggable: 1,
        }];
        regions.extend(sidebar.into_iter().map(below));
        regions.extend(top_bar);
        // The bars report bounds within themselves: as wide as the page
        // area, below the top bar, the cookie bar above the developer bar.
        // Cut to the bar: with a larger text size its buttons reach past it,
        // over the gap above the pages or what is beside the bar.
        let panel = self.content_panel_in_window();
        let bars = bars.into_iter().filter_map(|(mut r, (below, height))| {
            r.bounds = clip_rect(&r.bounds, panel.width, height)?;
            r.bounds.x += panel.x;
            r.bounds.y += self.top_bar_offset() + below;
            Some(r)
        });
        regions.extend(bars);
        if caption > 0 {
            // The strip with the window's buttons above the pages: it drags
            // the window, the buttons take clicks.
            let panel = self.content_panel_in_window();
            let row = Rect {
                y: panel.y - caption,
                height: caption,
                ..panel
            };
            let width = Self::CAPTION_BUTTONS_WIDTH.min(row.width);
            let buttons = Rect {
                x: row.x + row.width - width,
                width,
                ..row.clone()
            };
            regions.push(DraggableRegion {
                bounds: row,
                draggable: 1,
            });
            regions.push(DraggableRegion {
                bounds: buttons,
                draggable: 0,
            });
        }
        regions.extend(self.panel_close_in_window().map(|bounds| DraggableRegion {
            bounds,
            draggable: 0,
        }));
        if cfg!(target_os = "linux") {
            let client = window.bounds();
            let dividers = self
                .page_dividers()
                .into_iter()
                .map(|(r, _)| DraggableRegion {
                    bounds: Rect {
                        x: r.x - client.x,
                        y: r.y - client.y,
                        ..r
                    },
                    draggable: 0,
                });
            regions.extend(dividers);
        }
        window.set_draggable_regions(Some(&regions));
    }

    /// How far the body sits below the window's top: the top bar's height
    /// while it is on and does not hide itself.
    pub(crate) fn top_bar_offset(&self) -> i32 {
        if self.top_bar_docked() {
            Self::TOP_BAR_HEIGHT
        } else {
            0
        }
    }

    /// The content panel's place in the window: beside the sidebar, below
    /// the top bar, the cookie bar and the developer bar, and below the
    /// strip with the window's buttons at the panel's own top
    /// (`caption_height`). Worked out from the window's size, not asked of
    /// the panel: Chromium lays out the nested body lazily, so the panel can
    /// still report where it was before a change.
    fn content_panel_in_window(&self) -> Rect {
        let inner = self.lock();
        let Some(f) = inner.win.frame.as_ref() else {
            return Rect::default();
        };
        let client = f.window.bounds();
        let sidebar = if inner.win.sidebar_visible {
            inner.sidebar_width
        } else {
            0
        };
        let x = match inner.sidebar_side {
            SidebarSide::Left => sidebar,
            SidebarSide::Right => 0,
        };
        let top_bar = if inner.top_bar_visible && !inner.top_bar_auto_hide {
            Self::TOP_BAR_HEIGHT
        } else {
            0
        };
        let dev_bar = if inner.win.dev_bar_visible {
            Self::DEV_BAR_HEIGHT
        } else {
            0
        };
        let cookie_bar = if inner.win.cookie_bar_visible {
            Self::COOKIE_BAR_HEIGHT
        } else {
            0
        };
        let y = top_bar + Self::caption_height(&inner) + dev_bar + cookie_bar;
        Rect {
            x,
            y,
            width: (client.width - sidebar).max(1),
            height: (client.height - y).max(1),
        }
    }

    /// The height of the strip with the window's buttons (minimise,
    /// maximise, close) at the top of the current window's content panel,
    /// above the pages, 0 without one. Only Windows draws none into the
    /// frameless window. The page behind the tabs draws them, on the frame
    /// with the space's look, so the strip is all of a piece with it
    /// (`CaptionButtons.tsx`). A bar at the window's top has the buttons
    /// itself instead: the top bar (also while it hides itself), the cookie
    /// bar or the developer bar. A full screen window has no strip; a bar
    /// keeps its buttons there, as the top bar always has.
    pub(crate) fn caption_height(inner: &crate::engine::Inner) -> i32 {
        let bar =
            inner.top_bar_visible || inner.win.dev_bar_visible || inner.win.cookie_bar_visible;
        let fullscreen = (inner.win.frame.as_ref()).is_some_and(|f| f.window.is_fullscreen() != 0);
        if cfg!(target_os = "windows") && !bar && !fullscreen {
            Self::CAPTION_HEIGHT
        } else {
            0
        }
    }

    /// `content_panel_in_window` in screen coordinates.
    pub(crate) fn content_panel_in_screen(&self) -> Rect {
        let client = (self.frame_window())
            .map(|w| w.bounds())
            .unwrap_or_default();
        let r = self.content_panel_in_window();
        Rect {
            x: client.x + r.x,
            y: client.y + r.y,
            ..r
        }
    }

    pub fn top_bar_visible(&self) -> bool {
        self.lock().top_bar_visible
    }

    /// Show the top bar above the sidebar and the pages, or hide it. Its
    /// page is made the first time. Extensions' popups open below its
    /// buttons while it is on (`popups_at_right`).
    pub fn set_top_bar_visible(&self, visible: bool) {
        self.lock().top_bar_visible = visible;
        // One setting for every window.
        for win in self.windows() {
            self.in_window(win, || self.show_top_bar(visible));
        }
        // The current window's hover zone: on macOS and Windows there is
        // one, which the last window gone through took.
        self.update_edge_zone();
        self.update_popup_side();
    }

    /// The current window's top bar follows the settings: its row is in the
    /// window while it is on (`visible`) and does not hide itself.
    pub(crate) fn show_top_bar(&self, visible: bool) {
        let visible = visible && !self.lock().top_bar_auto_hide;
        let frame = {
            let inner = self.lock();
            inner
                .win
                .frame
                .as_ref()
                .map(|f| (f.window.clone(), f.top_bar_view.clone()))
        };
        let Some((window, view)) = frame else {
            return;
        };
        match view {
            Some(view) => View::from(&view).set_visible(visible.into()),
            None if visible => {
                let Some(view) = create_bar_view("topbar", Self::TOP_BAR_HEIGHT) else {
                    return;
                };
                // Before the view is added: its browser is matched to its
                // window by it (`on_browser_created`).
                if let Some(f) = self.lock().win.frame.as_mut() {
                    f.top_bar_view = Some(view.clone());
                }
                window.add_child_view_at(Some(&mut View::from(&view)), 0);
            }
            None => {}
        }
        window.layout();
        // On Windows the window's buttons move into the top bar, or back to
        // the strip above the pages that the pages make room for
        // (`caption_height`).
        self.reposition_contents();
        self.apply_drag_regions();
        self.update_edge_zone();
        self.align_hidden_toolbars();
        self.sync_float_top_bar();
        // A floating sidebar that is out moves below the bar, or back up.
        if self.float_sidebar_shown() {
            self.show_float_sidebar(true);
        }
    }

    /// Show the developer bar above the current window's pages, or hide it.
    /// Its page is made the first time. The pages move down by its height.
    pub fn set_dev_bar_visible(&self, visible: bool) {
        self.set_pages_bar_visible(PagesBar::Dev, visible);
    }

    /// Show the cookie bar above the current window's pages (and above the
    /// developer bar), or hide it: the tab in front seems to need
    /// third-party cookies (`cookie_sites.rs`). Its page is made the first
    /// time. The pages move down by its height.
    pub fn set_cookie_bar_visible(&self, visible: bool) {
        self.set_pages_bar_visible(PagesBar::Cookies, visible);
    }

    fn set_pages_bar_visible(&self, bar: PagesBar, visible: bool) {
        let frame = {
            let mut inner = self.lock();
            let shown = match bar {
                PagesBar::Dev => &mut inner.win.dev_bar_visible,
                PagesBar::Cookies => &mut inner.win.cookie_bar_visible,
            };
            if std::mem::replace(shown, visible) == visible {
                return;
            }
            let frame = inner.win.frame.as_ref();
            frame.map(|f| {
                let view = match bar {
                    PagesBar::Dev => f.dev_bar_view.clone(),
                    PagesBar::Cookies => f.cookie_bar_view.clone(),
                };
                // The developer bar below the cookie bar.
                let above = i32::from(bar == PagesBar::Dev && f.cookie_bar_view.is_some());
                (f.window.clone(), f.pages_column.clone(), view, above)
            })
        };
        let Some((window, column, view, above)) = frame else {
            return;
        };
        match view {
            Some(view) => View::from(&view).set_visible(visible.into()),
            None if visible => {
                let (path, height) = match bar {
                    PagesBar::Dev => ("devbar", Self::DEV_BAR_HEIGHT),
                    PagesBar::Cookies => ("cookiebar", Self::COOKIE_BAR_HEIGHT),
                };
                let Some(view) = create_bar_view(path, height) else {
                    return;
                };
                // Before the view is added, as for the top bar.
                if let Some(f) = self.lock().win.frame.as_mut() {
                    match bar {
                        PagesBar::Dev => f.dev_bar_view = Some(view.clone()),
                        PagesBar::Cookies => f.cookie_bar_view = Some(view.clone()),
                    }
                }
                column.add_child_view_at(Some(&mut View::from(&view)), above);
            }
            None => {}
        }
        window.layout();
        self.reposition_contents();
        self.apply_drag_regions();
        self.update_edge_zone();
    }

    /// The window buttons of the top bar (Linux and Windows) and of the
    /// floating sidebar (macOS, where the pages cover the window's own).
    pub fn minimize_frame(&self) {
        if let Some(w) = self.frame_window() {
            w.minimize();
        }
    }

    /// The current window's bounds changed: once they have stayed for
    /// `BOUNDS_SETTLE_MS`, its placement follows (`place_frame`). A zoom on
    /// macOS reports each frame of its animation, and those on the way to
    /// a maximized window are no bounds to go back to.
    fn frame_bounds_changed(&self) {
        let (win, change) = {
            let mut inner = self.lock();
            inner.win.bounds_changes += 1;
            (inner.current, inner.win.bounds_changes)
        };
        Self::post_delayed(
            Box::new(move || {
                let engine = Engine::global();
                engine.in_window(win, || engine.place_frame(change));
            }),
            BOUNDS_SETTLE_MS,
        );
    }

    /// The current window's placement follows its bounds, unless they
    /// changed again after `change`, and the app hears of a new one. Not
    /// while the window is minimized or full screen, which the next start
    /// does not take over.
    fn place_frame(&self, change: u64) {
        let window = {
            let inner = self.lock();
            if inner.win.bounds_changes != change {
                return;
            }
            inner.win.frame.as_ref().map(|f| f.window.clone())
        };
        let Some(window) = window.filter(|w| w.is_minimized() == 0 && w.is_fullscreen() == 0)
        else {
            return;
        };
        let (bounds, maximized) = (window.bounds(), window.is_maximized() != 0);
        let previous = self.lock().win.placement;
        let previous = previous.map(|p| {
            if maximized {
                p.onto_screen_of(&bounds)
            } else {
                p
            }
        });
        let placement = WindowPlacement::after(previous, &bounds, maximized);
        let win = {
            let mut inner = self.lock();
            if inner.win.placement.replace(placement) == Some(placement) {
                return;
            }
            inner.current
        };
        self.emit(EngineEvent::FramePlaced { win, placement });
    }

    /// Maximize the frame window, or restore it when it is maximized.
    pub fn toggle_maximize_frame(&self) {
        if let Some(w) = self.frame_window() {
            if w.is_maximized() != 0 {
                w.restore();
            } else {
                w.maximize();
            }
        }
    }

    /// Enter full screen, or leave it.
    pub fn toggle_fullscreen_frame(&self) {
        if let Some(w) = self.frame_window() {
            // On macOS the UI draws the window's buttons before the way in
            // starts, as with the green button. A window still moving is
            // Chromium's to queue.
            #[cfg(target_os = "macos")]
            if w.is_fullscreen() == 0 && !self.lock().win.fullscreen_moving {
                self.announce_fullscreen(self.current_window());
                return;
            }
            w.set_fullscreen((w.is_fullscreen() == 0).into());
        }
    }

    /// Close the frame window, as the window manager's close does: the last
    /// one hides on macOS and asks to quit elsewhere (`can_close`).
    pub fn close_frame(&self) {
        if let Some(w) = self.frame_window() {
            w.close();
        }
    }

    /// The last window was closed: on macOS it only goes out of sight, with
    /// its pages as they are, and Magnetite runs on without a window until
    /// `show_frame`. `EngineEvent::FrameHidden` follows.
    #[cfg(target_os = "macos")]
    pub(crate) fn hide_frame(&self) {
        if self.leave_fullscreen_to_hide() {
            // Closed as of now, whatever becomes of the window: a private
            // space ends with it.
            self.emit(EngineEvent::FrameHidden);
            return;
        }
        let Some(window) = self.frame_window() else {
            return;
        };
        self.lock().frame_hidden = true;
        window.hide();
        self.emit(EngineEvent::FrameHidden);
    }

    /// Whether the last window is closed while Magnetite runs on.
    pub fn frame_hidden(&self) -> bool {
        self.lock().frame_hidden
    }

    /// Whether the last window is closed but still leaving full screen before
    /// it hides (`leave_fullscreen_to_hide`).
    #[cfg(target_os = "macos")]
    pub(crate) fn frame_closing(&self) -> bool {
        self.lock().win.hide_after_fullscreen
    }

    /// Take the current window out of sight without closing it, with its
    /// pages, until `show_frame`: the private space's window of its own,
    /// hidden with the space. At once, also in full screen, where macOS
    /// keeps its space: what is private does not wait for an animation.
    pub fn hide_window(&self) {
        if let Some(w) = self.frame_window() {
            w.hide();
        }
    }

    /// Show the frame window, also after its close hid it (`hide_frame`).
    pub fn show_frame(&self) {
        {
            let mut inner = self.lock();
            inner.frame_hidden = false;
            // Wanted again while still on its way out of full screen.
            #[cfg(target_os = "macos")]
            {
                inner.win.hide_after_fullscreen = false;
            }
        }
        if let Some(w) = self.frame_window() {
            w.show();
        }
    }

    /// Open `url` in an overlay below the top bar (the developer bar with
    /// `dev`), `width` by `height`, its top-left at (`x`, `y`) in that
    /// bar's page's coordinates: the bars' pop-ups (site controls, menus,
    /// panels), which their short pages cannot hold.
    pub fn open_bar_popup(
        &self,
        dev: bool,
        url: &str,
        (x, y): (i32, i32),
        (width, height): (i32, i32),
    ) -> bool {
        // The floating top bar while the bar hides itself: it slides out
        // for its pop-up.
        let float = if dev {
            None
        } else {
            self.float_top_bar_for_popup()
        };
        let docked = || {
            (self.lock().win.frame.as_ref()).and_then(|f| {
                let view = if dev {
                    &f.dev_bar_view
                } else {
                    &f.top_bar_view
                };
                view.as_ref().map(|v| View::from(v).bounds_in_screen())
            })
        };
        let opened = float.or_else(docked).is_some_and(|bar| {
            // Kept inside the window's width.
            let x = x.clamp(0, (bar.width - width).max(0));
            let bounds = Rect {
                x: bar.x + x,
                y: bar.y + y,
                width,
                height,
            };
            self.open_overlay_with(bounds, url, 12.0, true, true)
        });
        // No pop-up after all: the floating bar does not wait for one.
        if !opened && !dev {
            self.bar_popup_closed();
        }
        opened
    }

    /// Open `url` in an overlay `width` by `height`, its top-left at (`x`,
    /// `y`) in the sidebar page's coordinates (the floating one's while it is
    /// out) and kept inside the window: the slim sidebar's menus, which its
    /// narrow page cannot hold.
    pub fn open_sidebar_popup(
        &self,
        url: &str,
        (x, y): (i32, i32),
        (width, height): (i32, i32),
    ) -> bool {
        let float = self.float_sidebar_shown();
        let page = {
            let inner = self.lock();
            if float {
                inner
                    .win
                    .float_bar
                    .as_ref()
                    .map(|f| View::from(&f.view).bounds_in_screen())
            } else {
                (inner.win.frame.as_ref()).map(|f| View::from(&f.sidebar_view).bounds_in_screen())
            }
        };
        let (Some(page), Some(frame)) = (page, self.frame_window()) else {
            return false;
        };
        let w = frame.bounds();
        let bounds = Rect {
            x: (page.x + x).clamp(w.x, (w.x + w.width - width).max(w.x)),
            y: (page.y + y).clamp(w.y, (w.y + w.height - height).max(w.y)),
            width,
            height,
        };
        self.open_overlay_with(bounds, url, 12.0, true, true)
    }

    /// Open the system share menu for `url` at (`x`, `y`) on the screen
    /// (DIP), over the frame window: where the pointer was, whichever of our
    /// pages it was over (the sidebar, the floating one, a bar's pop-up).
    pub fn share_url(&self, url: &str, x: f64, y: f64) {
        let window = self.frame_window();
        #[cfg(target_os = "macos")]
        if let Some(w) = window {
            let b = w.bounds();
            let (x, y) = (x - f64::from(b.x), y - f64::from(b.y));
            crate::mac::show_share_picker(w.window_handle(), url, x, y);
        }
        #[cfg(not(target_os = "macos"))]
        let _ = (window, url, x, y);
    }

    pub fn set_sidebar_visible(&self, visible: bool) {
        let frame = {
            let mut inner = self.lock();
            inner.win.sidebar_visible = visible;
            inner
                .win
                .frame
                .as_ref()
                .map(|f| (f.window.clone(), f.sidebar_view.clone()))
        };
        if let Some((window, view)) = frame {
            View::from(&view).set_visible(visible.into());
            window.layout();
            self.reposition_contents();
            self.apply_drag_regions();
        }
        if visible {
            self.show_float_sidebar(false);
        }
        self.update_edge_zone();
    }

    /// Width of the docked sidebar.
    pub fn sidebar_width(&self) -> i32 {
        self.lock().sidebar_width
    }

    /// Resize the docked sidebar (the pages give or take the room).
    pub fn set_sidebar_width(&self, width: u32) {
        let width = i32::try_from(width).unwrap_or(264);
        {
            let mut inner = self.lock();
            if inner.sidebar_width == width {
                return;
            }
            inner.sidebar_width = width;
        }
        // One width for every window.
        for win in self.windows() {
            self.in_window(win, || {
                let frame = (self.lock().win.frame.as_ref())
                    .map(|f| (f.window.clone(), f.sidebar_view.clone()));
                if let Some((window, sidebar)) = frame {
                    // The box layout caches the sidebar's preferred width.
                    View::from(&sidebar).invalidate_layout();
                    window.layout();
                    self.reposition_contents();
                    self.apply_drag_regions();
                }
            });
        }
    }

    pub fn sidebar_side(&self) -> SidebarSide {
        self.lock().sidebar_side
    }

    /// Dock the sidebar at `side` of every window; the pages, the hidden
    /// sidebar's hover edge and a web panel move with it, and so do
    /// extensions' popups while the top bar is off (`popups_at_right`).
    pub fn set_sidebar_side(&self, side: SidebarSide) {
        if std::mem::replace(&mut self.lock().sidebar_side, side) == side {
            return;
        }
        for win in self.windows() {
            self.in_window(win, || self.place_sidebar());
        }
        // The current window's hover zone: on macOS and Windows there is
        // one, which the last window gone through took.
        self.update_edge_zone();
        self.update_popup_side();
    }

    /// Whether extensions' popups open at the upper right corner of their
    /// page: below the top bar's extension buttons while it is on, else on
    /// the sidebar's side, next to the sidebar's.
    pub(crate) fn popups_at_right(&self) -> bool {
        let inner = self.lock();
        inner.top_bar_visible || inner.sidebar_side == SidebarSide::Right
    }

    /// Tell every profile the corner extensions' popups open at
    /// (`popups_at_right`), after the top bar or the sidebar's side changed.
    fn update_popup_side(&self) {
        let at_right = self.popups_at_right();
        let contexts: Vec<RequestContext> = self.lock().contexts.values().cloned().collect();
        for ctx in request_context_get_global_context()
            .into_iter()
            .chain(contexts)
        {
            apply_popup_side(&ctx, at_right);
        }
    }

    /// Put the current window's sidebar view at the side set; the pages
    /// column takes the other and everything placed on it follows.
    fn place_sidebar(&self) {
        let frame = (self.lock().win.frame.as_ref())
            .map(|f| (f.window.clone(), f.body.clone(), f.sidebar_view.clone()));
        let Some((window, body, sidebar)) = frame else {
            return;
        };
        // A negative index is the end of the row.
        let index = match self.sidebar_side() {
            SidebarSide::Left => 0,
            SidebarSide::Right => -1,
        };
        body.reorder_child_view(Some(&mut View::from(&sidebar)), index);
        window.layout();
        self.reposition_contents();
        self.apply_drag_regions();
        self.update_edge_zone();
        if self.float_sidebar_shown() {
            self.show_float_sidebar(true);
        }
    }

    /// Colour of the chrome behind the page cards (ARGB). The sidebar page
    /// paints the same colour so there is no seam.
    ///
    /// The app calls this with every state it sends the sidebar, up to ten
    /// times a second while a page starts and stops its videos. Chromium
    /// repaints a view whenever its background is set, even to the same
    /// colour, so a colour the frame shows already is left alone. Open mini
    /// windows follow when the colour turns from dark to light or back.
    pub fn set_chrome_color(&self, argb: u32) {
        // Mini windows change only with light and dark: their fields take
        // the colours anew, and the theme pass repaints their rows
        // (`mini.rs`).
        let minis: Vec<Window> = {
            let mut inner = self.lock();
            let flipped = crate::color_mode::is_light(inner.win.chrome_color)
                != crate::color_mode::is_light(argb);
            inner.win.chrome_color = argb;
            let minis = inner
                .contents
                .values()
                .filter(|c| flipped && c.mini.is_some());
            minis.filter_map(|c| c.window.clone()).collect()
        };
        for window in &minis {
            crate::mini::colour_window(window);
            window.theme_changed();
        }
        let panels = {
            let mut inner = self.lock();
            match inner.win.frame.as_mut() {
                Some(f) if f.chrome_painted == Some(argb) => return,
                Some(f) => {
                    f.chrome_painted = Some(argb);
                    Some([
                        f.content_panel.clone(),
                        f.body.clone(),
                        f.pages_column.clone(),
                    ])
                }
                None => None,
            }
        };
        for panel in panels.into_iter().flatten() {
            panel.set_background_color(argb);
        }
        // A page window's own frame shows at its corners; the line around
        // the floating sidebar and mini windows goes with light or dark.
        #[cfg(target_os = "windows")]
        {
            let (pages, floating): (Vec<_>, Vec<_>) = {
                let inner = self.lock();
                let pages = inner.contents.values().filter_map(|c| c.window.clone());
                let tools = inner.docked.values().filter_map(|d| d.window.clone());
                let minis = inner.contents.values().filter(|c| c.mini.is_some());
                let minis = minis.filter_map(|c| c.window.clone());
                let float = inner.win.float_bar.as_ref().and_then(|f| f.window.clone());
                let top = inner.win.float_top.as_ref().and_then(|f| f.window.clone());
                (
                    pages.chain(tools).collect(),
                    float.into_iter().chain(top).chain(minis).collect(),
                )
            };
            crate::win::set_frame_color(
                argb,
                pages.iter().map(ImplWindow::window_handle),
                floating.iter().map(ImplWindow::window_handle),
            );
        }
    }

    pub fn sidebar_visible(&self) -> bool {
        self.lock().win.sidebar_visible
    }

    /// Bring the frame window to the front and focus the sidebar page (the
    /// floating one while it is out).
    pub fn focus_sidebar(&self) {
        // Given on purpose: a page that lost the keyboard to the command
        // bar does not take it back (`page_keyboard.rs`).
        #[cfg(target_os = "linux")]
        {
            self.lock().win.keyboard_left = None;
        }
        if self.float_sidebar_shown() {
            self.focus_float_sidebar();
            return;
        }
        let handles = self
            .lock()
            .win
            .frame
            .as_ref()
            .map(|f| (f.window.clone(), f.sidebar_view.clone()));
        if let Some((window, view)) = handles {
            window.activate();
            view.request_focus();
            if let Some(b) = self
                .lock()
                .win
                .frame
                .as_ref()
                .and_then(|f| f.sidebar_browser.clone())
                && let Some(h) = b.host()
            {
                h.set_focus(1);
            }
        }
    }

    pub(crate) fn reposition_contents(&self) {
        let (split, peek, panel, panel_width) = {
            let inner = self.lock();
            let win = &inner.win;
            (
                win.split.clone(),
                win.peek,
                win.web_panel,
                win.web_panel_width,
            )
        };
        if let Some(p) = panel {
            self.place(p, &self.web_panel_window_place(panel_width));
        }
        if let Some(p) = peek {
            self.place(p, &crate::content::peek_rect(&self.content_rect()));
            self.update_peek_backdrop();
        }
        if let Some(tree) = split.filter(|t| t.pane_count() > 1) {
            self.layout_split(&tree);
            self.update_dividers(Some(&tree));
            // The pages the peek's dim and buttons are over may have moved.
            #[cfg(target_os = "linux")]
            self.sync_peek_backdrop();
            self.update_grab_strip();
            self.place_floats();
            return;
        }
        let rect = self.content_rect();
        // Mini windows are not in the frame; the other pages are in the
        // window they live in.
        let current = self.current_window();
        let ids: Vec<ContentId> = (self.lock().contents.iter())
            .filter(|(_, c)| c.mini.is_none() && c.home == current)
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            if Some(id) != peek && Some(id) != panel {
                self.place(id, &rect);
            }
        }
        // The pages the peek's dim and buttons are over may have moved.
        #[cfg(target_os = "linux")]
        self.sync_peek_backdrop();
        if panel.is_some() {
            // The panel moved or changed its width: its grip and button
            // follow.
            self.show_dividers();
        } else {
            // Also with no page on screen: the strip with the window's
            // buttons may have come or gone (`caption_height`).
            self.update_page_shadows();
        }
        self.sync_panel_close();
        self.update_grab_strip();
        self.place_floats();
    }
}

wrap_browser_view_delegate! {
    struct SidebarViewDelegate {}
    impl ViewDelegate {
        fn preferred_size(&self, _view: Option<&mut View>) -> Size {
            Size { width: Engine::global().sidebar_width(), height: 600 }
        }
        fn minimum_size(&self, _view: Option<&mut View>) -> Size {
            Size { width: Engine::global().sidebar_width(), height: 0 }
        }
    }
    impl BrowserViewDelegate {
        fn browser_runtime_style(&self) -> RuntimeStyle { RuntimeStyle::ALLOY }
        fn on_popup_browser_view_created(
            &self,
            _browser_view: Option<&mut BrowserView>,
            _popup_browser_view: Option<&mut BrowserView>,
            _is_devtools: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            // No popups from the sidebar page.
            1
        }
    }
}

/// A bar of our own across the top of the pages column.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PagesBar {
    Dev,
    Cookies,
}

/// `r` cut to a box `width` by `height` at the origin, `None` if nothing of
/// it is inside (a bar's drag zone cut to the bar, `apply_drag_regions`).
fn clip_rect(r: &Rect, width: i32, height: i32) -> Option<Rect> {
    let (x, y) = (r.x.max(0), r.y.max(0));
    let right = (r.x + r.width).min(width);
    let bottom = (r.y + r.height).min(height);
    (right > x && bottom > y).then(|| Rect {
        x,
        y,
        width: right - x,
        height: bottom - y,
    })
}

/// The top bar's view: our UI at `magnetite://ui/topbar`, full width.
/// The view of a bar of Magnetite's own UI at `path` (`topbar`, `devbar`),
/// `height` points high.
fn create_bar_view(path: &str, height: i32) -> Option<BrowserView> {
    let engine = Engine::global();
    let mut client = MagnetiteClient::top_bar();
    let mut delegate = BarViewDelegate::new(height);
    let settings = BrowserSettings {
        background_color: engine.lock().win.chrome_color,
        ..Default::default()
    };
    // Next to the sidebar's page, also on a development server.
    let url = format!("{}/{path}", engine.config().ui_url.trim_end_matches('/'));
    browser_view_create(
        Some(&mut client),
        Some(&CefString::from(url.as_str())),
        Some(&settings),
        None,
        None,
        Some(&mut delegate),
    )
}

wrap_browser_view_delegate! {
    struct BarViewDelegate {
        height: i32,
    }
    impl ViewDelegate {
        // A size with no width counts as none: CEF would use the page's own.
        fn preferred_size(&self, _view: Option<&mut View>) -> Size {
            Size { width: 1, height: self.height }
        }
        fn minimum_size(&self, _view: Option<&mut View>) -> Size {
            Size { width: 1, height: self.height }
        }
        fn maximum_size(&self, _view: Option<&mut View>) -> Size {
            Size { width: i32::MAX, height: self.height }
        }
        // A column layout asks this, not the preferred size.
        fn height_for_width(&self, _view: Option<&mut View>, _width: ::std::os::raw::c_int) -> ::std::os::raw::c_int {
            self.height
        }
    }
    impl BrowserViewDelegate {
        fn browser_runtime_style(&self) -> RuntimeStyle { RuntimeStyle::ALLOY }
        fn on_popup_browser_view_created(
            &self,
            _browser_view: Option<&mut BrowserView>,
            _popup_browser_view: Option<&mut BrowserView>,
            _is_devtools: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            // No popups from a bar's page.
            1
        }
    }
}

wrap_panel_delegate! {
    struct BodyPanelDelegate {}
    impl ViewDelegate {}
    impl PanelDelegate {}
}

/// The smallest page area the frame can be resized to.
const MIN_PAGE: Size = Size {
    width: 320,
    height: 240,
};

wrap_panel_delegate! {
    struct ContentPanelDelegate {}
    impl ViewDelegate {
        fn minimum_size(&self, _view: Option<&mut View>) -> Size { MIN_PAGE }
    }
    impl PanelDelegate {}
}

wrap_window_delegate! {
    struct FrameWindowDelegate {
        win: WindowId,
        // Where the window opens; none: centred (`create_frame`).
        placement: Option<WindowPlacement>,
    }

    impl ViewDelegate {
        fn preferred_size(&self, _view: Option<&mut View>) -> Size { Size { width: 1280, height: 860 } }
        // The pages are windows of their own: in a frame narrower than the
        // sidebar and a page, they would hang beside it.
        fn minimum_size(&self, _view: Option<&mut View>) -> Size {
            let engine = Engine::global();
            let sidebar = if engine.sidebar_visible() { engine.sidebar_width() } else { 0 };
            Size { width: sidebar + MIN_PAGE.width, height: MIN_PAGE.height + 40 }
        }
    }
    impl PanelDelegate {}
    impl WindowDelegate {
        fn on_window_created(&self, window: Option<&mut Window>) {
            let Some(window) = window else { return };
            let engine = Engine::global();
            #[cfg(target_os = "macos")]
            {
                crate::mac::mark_as_own_ui(window.window_handle());
                crate::mac::announce_fullscreen(window.window_handle(), self.win);
            }
            // Top to bottom: the top bar (added when turned on), the body.
            let column = window
                .set_to_box_layout(Some(&BoxLayoutSettings {
                    horizontal: 0,
                    cross_axis_alignment: AxisAlignment::STRETCH,
                    ..Default::default()
                }))
                .expect("box layout");
            // The colour behind the pages as last set (at start: the last
            // run's, light or dark), until the first state arrives.
            let chrome = engine.lock().win.chrome_color;
            let mut bd = BodyPanelDelegate::new();
            let body = panel_create(Some(&mut bd)).expect("body panel");
            body.set_background_color(chrome);
            let layout = body
                .set_to_box_layout(Some(&BoxLayoutSettings {
                    horizontal: 1,
                    cross_axis_alignment: AxisAlignment::STRETCH,
                    ..Default::default()
                }))
                .expect("box layout");

            let mut cd = ContentPanelDelegate::new();
            let content = panel_create(Some(&mut cd)).expect("content panel");
            content.set_background_color(chrome);

            let mut client = MagnetiteClient::sidebar();
            let mut sd = SidebarViewDelegate::new();
            let settings = BrowserSettings { background_color: chrome, ..Default::default() };
            let sidebar = browser_view_create(
                Some(&mut client),
                Some(&CefString::from(engine.config().ui_url.as_str())),
                Some(&settings),
                None,
                None,
                Some(&mut sd),
            )
            .expect("sidebar view");

            // Beside the sidebar, top to bottom: the cookie bar and the
            // developer bar (added when they first show), the content panel.
            let mut pd = BodyPanelDelegate::new();
            let pages = panel_create(Some(&mut pd)).expect("pages column");
            pages.set_background_color(chrome);
            let pages_layout = pages
                .set_to_box_layout(Some(&BoxLayoutSettings {
                    horizontal: 0,
                    cross_axis_alignment: AxisAlignment::STRETCH,
                    ..Default::default()
                }))
                .expect("box layout");
            let mut cv = View::from(&content);
            pages.add_child_view(Some(&mut cv));
            pages_layout.set_flex_for_view(Some(&mut cv), 1);

            let mut sv = View::from(&sidebar);
            let mut pv = View::from(&pages);
            match engine.sidebar_side() {
                SidebarSide::Left => {
                    body.add_child_view(Some(&mut sv));
                    body.add_child_view(Some(&mut pv));
                }
                SidebarSide::Right => {
                    body.add_child_view(Some(&mut pv));
                    body.add_child_view(Some(&mut sv));
                }
            }
            layout.set_flex_for_view(Some(&mut pv), 1);
            let mut bv = View::from(&body);
            window.add_child_view(Some(&mut bv));
            column.set_flex_for_view(Some(&mut bv), 1);
            window.set_title(Some(&CefString::from("Magnetite")));
            // The taskbar, its preview and Alt+Tab show the window's own
            // icon: Chromium's, unless it is set. macOS shows the app's.
            #[cfg(not(target_os = "macos"))]
            if let Some(icon) = crate::empty::app_icon() {
                window.set_window_icon(Some(&mut icon.clone()));
                window.set_window_app_icon(Some(&mut icon.clone()));
            }
            // Placed by `initial_bounds`, else centred.
            if self.placement.is_none() {
                window.center_window(Some(&Size { width: 1280, height: 860 }));
            }
            window.show();
            // macOS opens a window maximized only when asked once it shows.
            #[cfg(target_os = "macos")]
            if self.placement.is_some_and(|p| p.maximized) {
                window.maximize();
            }
            window.layout();

            let empty = crate::empty::EmptyPage::new(&content, chrome);
            let mut inner = engine.lock();
            let Some(state) = inner.window_mut(self.win) else { return };
            let sidebar_browser = state.pending_sidebar_browser.take();
            state.frame = Some(FrameState {
                window: window.clone(),
                body,
                sidebar_view: sidebar,
                top_bar_view: None,
                top_bar_browser: None,
                pages_column: pages,
                dev_bar_view: None,
                dev_bar_browser: None,
                cookie_bar_view: None,
                cookie_bar_browser: None,
                empty,
                content_panel: content,
                sidebar_browser,
                chrome_painted: None,
            });
            drop(inner);
            // Windows ignores `show` while the window is still being created
            // (the call above): the frame stayed invisible under its pages.
            // That first call used up the maximized start
            // (`initial_show_state`), so it is asked for again.
            #[cfg(target_os = "windows")]
            {
                let window = window.clone();
                let maximized = self.placement.is_some_and(|p| p.maximized);
                Engine::post(Box::new(move || {
                    window.show();
                    if maximized {
                        window.maximize();
                    }
                }));
            }
            let win = self.win;
            engine.in_window(win, || {
                // Turned on before the window existed (the saved setting).
                if engine.top_bar_visible() {
                    engine.show_top_bar(true);
                }
                engine.emit(EngineEvent::FrameCreated { win });
            });
        }

        fn on_window_bounds_changed(&self, _window: Option<&mut Window>, new_bounds: Option<&Rect>) {
            let engine = Engine::global();
            engine.in_window(self.win, || {
                engine.frame_bounds_changed();
                // Out of full screen without a transition CEF tells of (the
                // window manager's key).
                engine.frame_fullscreen_changed();
                // Our pages draw one background across the window: each
                // needs the window's size, which only some of them see change.
                if let Some(b) = new_bounds {
                    engine.ui_eval_all(&format!(
                        "window.__magnetite && window.__magnetite.windowSize({}, {})",
                        b.width, b.height
                    ));
                }
                engine.reposition_contents();
                engine.apply_drag_regions();
                engine.update_edge_zone();
                if engine.float_sidebar_shown() {
                    engine.show_float_sidebar(true);
                }
                engine.sync_float_top_bar();
            });
        }

        fn initial_bounds(&self, _window: Option<&mut Window>) -> Rect {
            self.placement.map_or_else(Rect::default, |p| p.bounds())
        }

        // Not on macOS, which shows the window as it would be restored:
        // `on_window_created` maximizes it there.
        fn initial_show_state(&self, _window: Option<&mut Window>) -> ShowState {
            if !cfg!(target_os = "macos") && self.placement.is_some_and(|p| p.maximized) {
                ShowState::MAXIMIZED
            } else {
                ShowState::NORMAL
            }
        }

        // Entering or leaving full screen takes or brings back the strip
        // with our own window buttons above the pages (`caption_height`),
        // and the frame around the pages where it shows only outside full
        // screen. A page the window went into full screen for leaves it
        // with the window.
        fn on_window_fullscreen_transition(&self, window: Option<&mut Window>, is_completed: ::std::os::raw::c_int) {
            let engine = Engine::global();
            // On its way in or out it counts as in full screen: the UI draws
            // the window's buttons, and macOS's own, which leave at the start
            // of the way in and are back at the start of the way out, stay
            // hidden (`sync_frame_buttons`).
            let moving = is_completed == 0;
            let fullscreen = moving || window.is_some_and(|w| w.is_fullscreen() != 0);
            #[cfg(target_os = "macos")]
            engine.in_window(self.win, || {
                {
                    let mut inner = engine.lock();
                    inner.win.fullscreen_moving = moving;
                    inner.win.fullscreen_announced = None;
                }
                engine.sync_frame_buttons();
            });
            engine.emit(EngineEvent::FrameFullscreen { win: self.win, fullscreen });
            if is_completed != 0 {
                engine.in_window(self.win, || {
                    #[cfg(target_os = "macos")]
                    {
                        engine.lock().win.fullscreen_arriving = false;
                    }
                    engine.frame_fullscreen_changed();
                    engine.apply_page_frame();
                    #[cfg(target_os = "macos")]
                    engine.focus_fullscreen_page();
                });
                // Posted: macOS is still at the end of its way out here.
                #[cfg(target_os = "macos")]
                {
                    let win = self.win;
                    Engine::post(Box::new(move || {
                        let engine = Engine::global();
                        engine.in_window(win, || engine.hide_after_fullscreen());
                    }));
                }
            }
        }

        // The window the user turns to is the current one.
        fn on_window_activation_changed(&self, _window: Option<&mut Window>, active: ::std::os::raw::c_int) {
            if active != 0 {
                let engine = Engine::global();
                // In front again, whichever way: no longer closed.
                engine.lock().frame_hidden = false;
                engine.enter(self.win);
                engine.notifications_follow();
                #[cfg(target_os = "linux")]
                Engine::frame_got_keyboard(self.win);
            }
        }

        // The window is gone. Its pages moved to another one before
        // (`can_close`), or closed with it (child windows close with their
        // parent and report it themselves). The last one ends the message
        // loop.
        fn on_window_destroyed(&self, _window: Option<&mut Window>) {
            let engine = Engine::global();
            let last = {
                let mut inner = engine.lock();
                if inner.current == self.win {
                    let next = inner.parked.keys().min().copied();
                    if let Some((id, state)) = next.and_then(|id| Some((id, inner.parked.remove(&id)?))) {
                        inner.win = state;
                        inner.set_current(engine, id);
                        false
                    } else {
                        inner.win.frame = None;
                        true
                    }
                } else {
                    inner.parked.remove(&self.win);
                    false
                }
            };
            if last {
                quit_message_loop();
            } else {
                engine.emit(EngineEvent::WindowClosed { win: self.win });
            }
        }

        // The only window does not close: on macOS it hides and Magnetite
        // runs on, elsewhere closing it is quitting, which the app does
        // after saving. Any other window closes, its pages going to the
        // window that is current next.
        fn can_close(&self, _window: Option<&mut Window>) -> ::std::os::raw::c_int {
            let engine = Engine::global();
            if engine.is_quitting() {
                return 1;
            }
            // As `on_window_destroyed` chooses it.
            let next = {
                let inner = engine.lock();
                if inner.current == self.win {
                    inner.parked.keys().min().copied()
                } else {
                    Some(inner.current)
                }
            };
            if let Some(next) = next {
                engine.leave_window(self.win, next);
                1
            } else {
                #[cfg(target_os = "macos")]
                engine.hide_frame();
                #[cfg(not(target_os = "macos"))]
                engine.emit(EngineEvent::QuitRequested);
                0
            }
        }

        fn on_key_event(&self, _window: Option<&mut Window>, event: Option<&KeyEvent>) -> ::std::os::raw::c_int {
            let Some(shortcut) = event.and_then(crate::keys::any_shortcut) else { return 0 };
            let engine = Engine::global();
            engine.in_window(self.win, || engine.emit(EngineEvent::Shortcut { from: None, shortcut }));
            1
        }

        fn accepts_first_mouse(&self, _window: Option<&mut Window>) -> State { State::ENABLED }
        fn can_resize(&self, _window: Option<&mut Window>) -> ::std::os::raw::c_int { 1 }
        fn can_maximize(&self, _window: Option<&mut Window>) -> ::std::os::raw::c_int { 1 }
        fn can_minimize(&self, _window: Option<&mut Window>) -> ::std::os::raw::c_int { 1 }
        fn is_frameless(&self, _window: Option<&mut Window>) -> ::std::os::raw::c_int { 1 }
        fn with_standard_window_buttons(&self, _window: Option<&mut Window>) -> ::std::os::raw::c_int { 1 }
        fn titlebar_height(&self, _window: Option<&mut Window>, height: Option<&mut f32>) -> ::std::os::raw::c_int {
            if let Some(h) = height { *h = 42.0; }
            1
        }
        // The frame only hosts the Alloy-style sidebar view; Chrome-style content
        // lives in child windows. A Chrome-style frame without a Chrome-style view
        // never finishes initialising (stays fully transparent on macOS).
        fn window_runtime_style(&self) -> RuntimeStyle { RuntimeStyle::ALLOY }
        fn linux_window_properties(&self, _window: Option<&mut Window>, properties: Option<&mut LinuxWindowProperties>) -> ::std::os::raw::c_int {
            set_linux_window_properties(properties)
        }
    }
}

/// Name our windows `magnetite` for the desktop: the Wayland app ID and the
/// X11 window class, so docks and task bars match them to
/// `magnetite.desktop` (its `StartupWMClass`) and show its icon. Without
/// them CEF leaves Chromium's defaults. For `linux_window_properties`.
pub(crate) fn set_linux_window_properties(
    properties: Option<&mut LinuxWindowProperties>,
) -> ::std::os::raw::c_int {
    let Some(p) = properties else { return 0 };
    p.wayland_app_id = cef_owned("magnetite");
    p.wm_class_class = cef_owned("magnetite");
    p.wm_class_name = cef_owned("magnetite");
    1
}

/// `text` as a string CEF allocates and frees itself, for a struct handed
/// back to CEF. The binding passes only such borrowed strings through: one
/// made with `CefString::from(&str)` reaches CEF empty and is freed again by
/// Rust (a clone of it twice: a double free).
fn cef_owned(text: &str) -> CefString {
    // SAFETY: an all-zero cef_string_t is the documented empty string; the
    // conversion gives it a buffer and the function that frees it.
    let mut raw: sys::_cef_string_utf16_t = unsafe { std::mem::zeroed() };
    unsafe { sys::cef_string_utf8_to_utf16(text.as_ptr().cast(), text.len(), &mut raw) };
    CefString::from(raw)
}

/// The preference of Magnetite's CEF that opens extensions' popups at the
/// upper right corner of their page instead of its upper left one.
const POPUPS_AT_RIGHT: &str = "magnetite.extension_popups_at_right";

/// Open the extensions' popups of `ctx`'s profile at the upper right corner
/// of their page (`at_right`, `Engine::popups_at_right`) or the left one,
/// next to the extension buttons the user clicked. Both ways, as a profile
/// on disk keeps what it was told last. A CEF without the preference
/// refuses it, and its popups open where it puts them.
pub(crate) fn apply_popup_side(ctx: &RequestContext, at_right: bool) {
    crate::autofill::set_bool_pref(ctx, POPUPS_AT_RIGHT, at_right);
}

#[cfg(test)]
mod tests {
    use super::{PageFrame, clip_rect};
    use cef::Rect;

    #[test]
    fn a_bar_zone_is_cut_to_the_bar() {
        let cut = |x, y, width, height| {
            let zone = Rect {
                x,
                y,
                width,
                height,
            };
            clip_rect(&zone, 300, 36).map(|r| (r.x, r.y, r.width, r.height))
        };
        assert_eq!(cut(0, 0, 300, 36), Some((0, 0, 300, 36)));
        // A button at a larger text size, past the bar's end and bottom.
        assert_eq!(cut(250, 12, 80, 31), Some((250, 12, 50, 24)));
        assert_eq!(cut(-10, -5, 30, 20), Some((0, 0, 20, 15)));
        // Wholly below, right, left, above, or empty.
        assert_eq!(cut(10, 36, 20, 5), None);
        assert_eq!(cut(310, 6, 20, 24), None);
        assert_eq!(cut(-30, 6, 30, 24), None);
        assert_eq!(cut(10, -24, 20, 24), None);
        assert_eq!(cut(10, 6, 0, 24), None);
    }

    #[test]
    fn the_frame_goes_in_full_screen_only_where_it_is_set_so() {
        for (frame, windowed, fullscreen) in [
            (PageFrame::Always, true, true),
            (PageFrame::Windowed, true, false),
            (PageFrame::Never, false, false),
        ] {
            assert_eq!(frame.shows(false), windowed, "{frame:?} in a window");
            assert_eq!(frame.shows(true), fullscreen, "{frame:?} in full screen");
        }
    }
}
