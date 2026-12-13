//! A page's own full screen (a video's).
//!
//! Chromium takes the window of a page that asks for full screen into full
//! screen itself, and back out. Magnetite leaves the page's window to it
//! meanwhile, with square corners (`place`), and puts the page back in its
//! place afterwards: on macOS, where a page's window is a child of the main
//! window, it came back at the size it had in full screen and in another
//! place, apart from the main window.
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
                if fullscreen {
                    win.fullscreen_page = Some(id);
                    let take = covers_main_window_only()
                        && frame.as_ref().is_some_and(|f| f.is_fullscreen() == 0);
                    win.fullscreen_for_page |= take;
                    take
                } else if win.fullscreen_page == Some(id) {
                    win.fullscreen_page = None;
                    std::mem::take(&mut win.fullscreen_for_page)
                } else {
                    false
                }
            };
            if let Some(f) = frame.filter(|_| toggle) {
                f.set_fullscreen(i32::from(fullscreen));
            }
            self.reposition_contents();
            // The top bar that hides itself stays out of a page's full screen.
            self.sync_float_top_bar();
            self.update_edge_zone();
            if fullscreen {
                // Over the other pages of a split, a peek and a web panel.
                if let Some(w) = self.page_window(id) {
                    w.bring_to_top();
                }
            }
        });
    }

    /// Where page `id` of the current window lies while in its own full
    /// screen: over the whole main window if that went into full screen for
    /// it, else where Chromium put its window. `None` outside full screen.
    pub(crate) fn fullscreen_page_rect(&self, id: ContentId) -> Option<Rect> {
        let for_page = {
            let inner = self.lock();
            (inner.win.fullscreen_page == Some(id)).then_some(inner.win.fullscreen_for_page)
        }?;
        let window = if for_page {
            self.frame_window()
        } else {
            self.page_window(id)
        };
        window.map(|w| w.bounds())
    }

    /// The current window's bounds or full screen changed. If it went into
    /// full screen for a page and is out of it now, the user took it out
    /// (the window manager's key, the window's button): the page leaves its
    /// full screen too.
    pub(crate) fn frame_fullscreen_changed(&self) {
        let page = {
            let mut inner = self.lock();
            let out = (inner.win.frame.as_ref()).is_some_and(|f| f.window.is_fullscreen() == 0);
            if !(out && inner.win.fullscreen_for_page) {
                return;
            }
            inner.win.fullscreen_for_page = false;
            inner.win.fullscreen_page
        };
        if let Some(host) = page.and_then(|id| self.content_browser_host(id)) {
            host.exit_fullscreen(1);
        }
    }
}

/// Whether a page's window can cover no more than its main window: under
/// Wayland, where it is a subsurface of it.
#[cfg(target_os = "linux")]
fn covers_main_window_only() -> bool {
    !crate::cef_app::runs_on_x11()
}

#[cfg(not(target_os = "linux"))]
fn covers_main_window_only() -> bool {
    false
}
