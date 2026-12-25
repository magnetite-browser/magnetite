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
//! The last main window, closed in full screen, leaves that before it hides:
//! macOS would keep its space, black.
//!
//! Under Wayland a page's window is a subsurface of the main window, which
//! cannot cover the screen: Chromium called the page's request off at once.
//! Magnetite's CEF lets the subsurface say it is full screen
//! (`wayland-fullscreen.patch`); the main window then goes into full screen
//! for the page, unless it was already, with the page over the whole of it,
//! and back out with the page.

use cef::*;

use crate::engine::{Engine, WindowState};
use crate::events::ContentId;
#[cfg(target_os = "macos")]
use crate::events::Shortcut;

impl WindowState {
    /// Page `id` went into full screen or left it. Returns whether the main
    /// window has to follow: on the way in if it `goes_along`, and back out
    /// if it did.
    fn page_fullscreen(&mut self, id: ContentId, fullscreen: bool, goes_along: bool) -> bool {
        // Known already (`page_window_toggles`), or of a page that is not
        // the one in full screen.
        if fullscreen == (self.fullscreen_page == Some(id)) {
            return false;
        }
        self.fullscreen_page = fullscreen.then_some(id);
        #[cfg(target_os = "macos")]
        {
            self.fullscreen_arriving = fullscreen && goes_along;
        }
        if fullscreen {
            self.fullscreen_for_page |= goes_along;
            goes_along
        } else if cfg!(target_os = "macos") {
            // Until the window leaves (`follow_page`).
            self.fullscreen_for_page
        } else {
            std::mem::take(&mut self.fullscreen_for_page)
        }
    }

    /// The main window goes now, if it still has to: into full screen
    /// (`Some(true)`) or out of it. The page may have changed its mind
    /// meanwhile, or the user took the window out.
    #[cfg(target_os = "macos")]
    fn follow_fullscreen_page(&mut self) -> Option<bool> {
        if !self.fullscreen_for_page {
            return None;
        }
        self.fullscreen_for_page = self.fullscreen_page.is_some();
        Some(self.fullscreen_for_page)
    }

    /// The last window, closed while in full screen, stays for `shortcut`
    /// (`Engine::keep_window_for`).
    #[cfg(target_os = "macos")]
    fn keep_for(&mut self, shortcut: Shortcut) {
        // Closing more does not need the window, nor does a mini window.
        if !matches!(
            shortcut,
            Shortcut::CloseWindow | Shortcut::CloseTab | Shortcut::NewMini
        ) {
            self.hide_after_fullscreen = false;
        }
    }
}

impl Engine {
    /// The window of page `id` went into full screen or left it, Chromium
    /// says (also when the page closes: then only if it was in it).
    pub(crate) fn page_window_fullscreen(&self, id: ContentId, fullscreen: bool) {
        self.at_home(id, || {
            let frame = self.frame_window();
            // On macOS and under Wayland the main window goes along.
            let goes_along =
                covers_main_window_only() && frame.as_ref().is_some_and(|f| f.is_fullscreen() == 0);
            let toggle = (self.lock().win).page_fullscreen(id, fullscreen, goes_along);
            // The page first, at its new size: macOS animates a picture of
            // the window as it is when it is asked.
            #[cfg(target_os = "macos")]
            let toggle = {
                if toggle {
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
                // It may be out already.
                #[cfg(target_os = "macos")]
                self.show_float_sidebar(false);
                // Over the other pages of a split, a peek and a web panel.
                if let Some(w) = self.page_window(id) {
                    w.bring_to_top();
                }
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
                    let follow = engine.lock().win.follow_fullscreen_page();
                    let Some(fullscreen) = follow else { return };
                    let Some(f) = engine.frame_window() else {
                        return;
                    };
                    if fullscreen && f.is_visible() == 0 {
                        // Closed meanwhile: it stays out of sight, and its
                        // page leaves its full screen.
                        let page = engine.lock().win.fullscreen_page;
                        if let Some(id) = page {
                            engine.end_fullscreen_of(id);
                        }
                    } else if (f.is_fullscreen() != 0) != fullscreen {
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

    /// Before the current window, the last one, hides (`hide_frame`): if it is
    /// in full screen, take it out first and hide it afterwards. macOS keeps
    /// the space of a full screen window that only goes out of sight, black.
    /// `false` if the window can hide now.
    #[cfg(target_os = "macos")]
    pub(crate) fn leave_fullscreen_to_hide(&self) -> bool {
        let Some(frame) = self.frame_window() else {
            return false;
        };
        // Chromium says where a moving window goes, not where it is.
        let stays = frame.is_fullscreen() != 0;
        let there = crate::mac::in_fullscreen(frame.window_handle());
        {
            let win = &mut self.lock().win;
            if !(stays || there || win.fullscreen_moving) {
                return false;
            }
            win.hide_after_fullscreen = true;
        }
        if stays {
            frame.set_fullscreen(0);
        }
        true
    }

    /// The current window left full screen or went into it: hide it if it
    /// waited for that.
    #[cfg(target_os = "macos")]
    pub(crate) fn hide_after_fullscreen(&self) {
        let hide = std::mem::take(&mut self.lock().win.hide_after_fullscreen);
        if hide {
            self.hide_frame();
        }
    }

    /// A command came while the last window, closed, is still leaving full
    /// screen: the window stays for it, as it comes back for one once it is
    /// hidden (`menubar.rs`).
    #[cfg(target_os = "macos")]
    pub(crate) fn keep_window_for(&self, shortcut: Shortcut) {
        self.lock().win.keep_for(shortcut);
    }

    /// The current window is in full screen for its page now: the keyboard
    /// goes to the page if macOS gave it to the window, or Escape and Space
    /// would not reach a video. Not if another window or app has it.
    #[cfg(target_os = "macos")]
    pub(crate) fn focus_fullscreen_page(&self) {
        let page = self.lock().win.fullscreen_page;
        if let Some(id) = page
            && self
                .frame_window()
                .is_some_and(|f| f.is_fullscreen() != 0 && f.is_active() != 0)
        {
            self.focus_content(id);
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

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn the_window_follows_its_page_in_and_out() {
        let mut win = WindowState::new();
        assert!(win.page_fullscreen(1, true, true));
        assert!(win.fullscreen_arriving);
        // Chromium says it a second time.
        assert!(!win.page_fullscreen(1, true, true));
        assert_eq!(win.follow_fullscreen_page(), Some(true));
        assert!(win.page_fullscreen(1, false, false));
        assert_eq!(win.follow_fullscreen_page(), Some(false));
        assert_eq!(win.follow_fullscreen_page(), None);
    }

    #[test]
    fn a_window_in_full_screen_before_stays_there() {
        let mut win = WindowState::new();
        assert!(!win.page_fullscreen(1, true, false));
        assert!(!win.page_fullscreen(1, false, false));
        assert_eq!(win.follow_fullscreen_page(), None);
    }

    #[test]
    fn a_page_that_leaves_at_once_takes_the_window_back() {
        let mut win = WindowState::new();
        assert!(win.page_fullscreen(1, true, true));
        assert!(win.page_fullscreen(1, false, true));
        assert!(!win.fullscreen_arriving);
        // Both ways are waiting: the first finds the page out already.
        assert_eq!(win.follow_fullscreen_page(), Some(false));
        assert_eq!(win.follow_fullscreen_page(), None);
        // Another page's word changes nothing.
        assert!(win.page_fullscreen(1, true, true));
        assert!(!win.page_fullscreen(2, false, false));
        assert_eq!(win.fullscreen_page, Some(1));
    }

    #[test]
    fn a_closed_window_still_leaving_full_screen_stays_for_a_command() {
        let mut win = WindowState::new();
        win.hide_after_fullscreen = true;
        win.keep_for(Shortcut::CloseTab);
        assert!(win.hide_after_fullscreen);
        win.keep_for(Shortcut::NewTab);
        assert!(!win.hide_after_fullscreen);
    }
}
