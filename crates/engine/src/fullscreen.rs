//! A page's own full screen (a video's).
//!
//! Chromium takes the window of a page that asks for full screen into full
//! screen itself, and back out. Magnetite leaves the page's window to it
//! meanwhile, with square corners (`place`), and puts the page back in its
//! place afterwards.
//!
//! On macOS a window in full screen has a space of its own, and a page's
//! window would leave the main window behind without its page. So the page's
//! window stays where it is, as in other browsers: AppKit never hears of
//! Chromium's request, and Chromium is told that it was done
//! (`mac::keep_page_fullscreen_in_window`). The page covers the main window,
//! which goes into full screen for it unless it was already, and leaves it
//! with the page. A mini window is a window of its own and goes itself.
//!
//! A main window in full screen does not hide but leaves full screen first:
//! macOS would keep its space, black.
//!
//! Under Wayland a page's window is a subsurface of the main window, which
//! cannot cover the screen: Chromium called the page's request off at once.
//! Magnetite's CEF lets the subsurface say it is full screen
//! (`wayland-fullscreen.patch`); the main window then goes into full screen
//! for the page, unless it was already, with the page over the whole of it,
//! and back out with the page.

use cef::*;

use crate::engine::Engine;
use crate::events::ContentId;

impl Engine {
    /// The window of page `id` went into full screen or left it, Chromium
    /// says (also when the page closes: then only if it was in it).
    pub(crate) fn page_window_fullscreen(&self, id: ContentId, fullscreen: bool) {
        self.at_home(id, || {
            let frame = self.frame_window();
            let toggle = {
                let mut inner = self.lock();
                let win = &mut inner.win;
                if fullscreen && win.fullscreen_page == Some(id) {
                    // Known already (`page_window_toggles`).
                    false
                } else if fullscreen {
                    win.fullscreen_page = Some(id);
                    let take = covers_main_window_only()
                        && frame.as_ref().is_some_and(|f| f.is_fullscreen() == 0);
                    win.fullscreen_for_page |= take;
                    #[cfg(target_os = "macos")]
                    {
                        win.fullscreen_arriving = take;
                    }
                    take
                } else if win.fullscreen_page == Some(id) {
                    win.fullscreen_page = None;
                    #[cfg(target_os = "macos")]
                    {
                        win.fullscreen_arriving = false;
                    }
                    // On macOS only once the window leaves (`follow_page`).
                    if cfg!(target_os = "macos") {
                        win.fullscreen_for_page
                    } else {
                        std::mem::take(&mut win.fullscreen_for_page)
                    }
                } else {
                    false
                }
            };
            // The page first, at its new size: macOS animates a picture of
            // the window as it is when it is asked.
            #[cfg(target_os = "macos")]
            let toggle = {
                if toggle {
                    if fullscreen && let (Some(f), Some(p)) = (&frame, self.page_window(id)) {
                        crate::mac::hide_zooming_page(f.window_handle(), p.window_handle());
                    } else if !crate::mac::page_zoom_runs() {
                        // It left before the window went.
                        crate::mac::end_page_zoom();
                    }
                    self.follow_page();
                }
                false
            };
            if let Some(f) = frame.filter(|_| toggle) {
                f.set_fullscreen(i32::from(fullscreen));
            }
            self.reposition_contents();
            // The top bar that hides itself stays out of a page's full screen.
            self.sync_float_top_bar();
            self.update_edge_zone();
            #[cfg(target_os = "macos")]
            {
                let focus = self.lock().win.focused_pane;
                self.update_focus_ring(focus);
            }
            if fullscreen {
                // Over the other pages of a split, a peek and a web panel.
                if let Some(w) = self.page_window(id) {
                    w.bring_to_top();
                }
            }
        });
    }

    /// Page `id` asks for full screen. Its window hears of that later, and
    /// the page may have drawn itself anew by then: the picture for the way
    /// (`mac::begin_page_zoom`) is taken now, if the main window will go.
    #[cfg(target_os = "macos")]
    pub(crate) fn page_asks_fullscreen(&self, id: ContentId) {
        if self.is_mini(id) {
            return;
        }
        self.at_home(id, || {
            let stays = self.lock().win.fullscreen_page.is_some();
            if let Some(frame) = self.frame_window()
                && let Some(page) = self.page_window(id)
                && !stays
                && frame.is_fullscreen() == 0
                && frame.is_visible() != 0
                && page.is_visible() != 0
            {
                crate::mac::begin_page_zoom(frame.window_handle(), page.window_handle());
            }
        });
    }

    /// Chromium asked the page window with the content view `handle` into
    /// full screen or out of it (`mac::keep_page_fullscreen_in_window`). The
    /// page takes its new place at once, before Chromium goes on: its
    /// renderer hears of the size and the full screen together then, and
    /// draws the page once and not in between, wide and without the sidebar.
    #[cfg(target_os = "macos")]
    pub(crate) fn page_window_toggles(
        &self,
        handle: cef::sys::cef_window_handle_t,
        fullscreen: bool,
    ) {
        let windows: Vec<(ContentId, Window)> = (self.lock().contents.iter())
            .filter_map(|(id, c)| Some((*id, c.window.clone()?)))
            .collect();
        let page = windows.iter().find(|(_, w)| w.window_handle() == handle);
        if let Some((id, _)) = page
            && !self.is_mini(*id)
        {
            self.page_window_fullscreen(*id, fullscreen);
        }
    }

    /// Take the current window into full screen for its page or out of it
    /// again, once the page had the time to draw itself at its new size.
    #[cfg(target_os = "macos")]
    fn follow_page(&self) {
        /// On the way in the page draws much more than it did.
        const DRAW_IN_MS: i64 = 120;
        const DRAW_OUT_MS: i64 = 40;
        let win = self.current_window();
        let entering = self.lock().win.fullscreen_page.is_some();
        Self::post_delayed(
            Box::new(move || {
                let engine = Self::global();
                engine.in_window(win, || {
                    let fullscreen = {
                        let win = &mut engine.lock().win;
                        // The page may have changed its mind meanwhile, or
                        // the user took the window out.
                        if !win.fullscreen_for_page {
                            return;
                        }
                        win.fullscreen_for_page = win.fullscreen_page.is_some();
                        win.fullscreen_for_page
                    };
                    if let Some(f) = engine.frame_window()
                        && (f.is_fullscreen() != 0) != fullscreen
                    {
                        f.set_fullscreen(i32::from(fullscreen));
                    }
                });
            }),
            if entering { DRAW_IN_MS } else { DRAW_OUT_MS },
        );
    }

    /// Where page `id` of the current window lies while in its own full
    /// screen: over the whole main window if that went into full screen for
    /// it, and always on macOS, else where Chromium put its window. `None`
    /// outside full screen.
    pub(crate) fn fullscreen_page_rect(&self, id: ContentId) -> Option<Rect> {
        let for_page = {
            let inner = self.lock();
            (inner.win.fullscreen_page == Some(id)).then_some(inner.win.fullscreen_for_page)
        }?;
        #[cfg(target_os = "macos")]
        if self.lock().win.fullscreen_arriving
            && let Some(frame) = self.frame_window()
            && let Some(rect) = crate::mac::fullscreen_rect(frame.window_handle())
        {
            return Some(rect);
        }
        let window = if for_page || cfg!(target_os = "macos") {
            self.frame_window()
        } else {
            self.page_window(id)
        };
        window.map(|w| w.bounds())
    }

    /// The current window's bounds or full screen changed. If it went into
    /// full screen for a page and is out of it now, the user took it out
    /// (the window manager's key, the window's button): the page leaves its
    /// full screen too. On macOS also if the window was in it before.
    pub(crate) fn frame_fullscreen_changed(&self) {
        let page = {
            let mut inner = self.lock();
            #[cfg(target_os = "macos")]
            if inner.win.fullscreen_arriving {
                return;
            }
            let out = (inner.win.frame.as_ref()).is_some_and(|f| f.window.is_fullscreen() == 0);
            if !(out && (inner.win.fullscreen_for_page || cfg!(target_os = "macos"))) {
                return;
            }
            inner.win.fullscreen_for_page = false;
            inner.win.fullscreen_page
        };
        if let Some(host) = page.and_then(|id| self.content_browser_host(id)) {
            host.exit_fullscreen(1);
        }
    }

    /// Page `id` of the current window hides: if it is in its own full
    /// screen it leaves that, and the window with it if it went for the page.
    #[cfg(target_os = "macos")]
    pub(crate) fn end_fullscreen_of(&self, id: ContentId) {
        let covers = self.lock().win.fullscreen_page == Some(id);
        if let Some(host) = self.content_browser_host(id).filter(|_| covers) {
            host.exit_fullscreen(1);
        }
    }

    /// Before the current window hides: if it is in full screen, take it out
    /// first and call `hide` afterwards. macOS keeps the space of a full
    /// screen window that only goes out of sight, black. `false` if the
    /// window can hide now.
    #[cfg(target_os = "macos")]
    pub(crate) fn leave_fullscreen_to_hide(&self, hide: fn(&Self)) -> bool {
        let Some(frame) = self.frame_window().filter(|f| f.is_fullscreen() != 0) else {
            return false;
        };
        self.lock().win.hide_after_fullscreen = Some(hide);
        frame.set_fullscreen(0);
        true
    }

    /// The current window left full screen or went into it: hide it if it
    /// waited for that.
    #[cfg(target_os = "macos")]
    pub(crate) fn hide_after_fullscreen(&self) {
        let hide = self.lock().win.hide_after_fullscreen.take();
        if let Some(hide) = hide {
            hide(self);
        }
    }

    /// Whether a page of the current window covers it, and with it all that
    /// macOS shows as windows of their own over the pages (the drag strip,
    /// the dividers).
    #[cfg(target_os = "macos")]
    pub(crate) fn page_covers_window(&self) -> bool {
        self.lock().win.fullscreen_page.is_some()
    }
}

/// Whether a page's window covers no more than its main window: under
/// Wayland, where it is a subsurface of it, and on macOS.
#[cfg(target_os = "linux")]
fn covers_main_window_only() -> bool {
    !crate::cef_app::runs_on_x11()
}

#[cfg(not(target_os = "linux"))]
fn covers_main_window_only() -> bool {
    cfg!(target_os = "macos")
}
