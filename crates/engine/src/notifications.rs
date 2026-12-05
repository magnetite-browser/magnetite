//! The notification panel: a small window at the top right of the page area
//! with our UI at `magnetite://ui/notifications` (downloads, updates). It
//! never takes the keyboard. The app opens it when there is news; its page
//! decides what to show, sizes the window to fit and closes it (height 0)
//! when nothing is left.

use cef::*;

use crate::engine::Engine;
use crate::overlay::Slot;

const URL: &str = "magnetite://ui/notifications";
const WIDTH: i32 = 360;
/// Distance from the page area's top and right edges.
const MARGIN: i32 = 8;
/// Height until the page has measured itself: one running download.
const FIRST_HEIGHT: i32 = 84;

impl Engine {
    /// Open the panel if it is closed; its page then shows the news.
    pub fn ensure_notifications(&self) {
        if self.lock().notifications.is_some() {
            return;
        }
        {
            let mut inner = self.lock();
            inner.notifications_height = FIRST_HEIGHT;
            inner.notifications_win = inner.current;
        }
        let bounds = self.notifications_bounds(FIRST_HEIGHT);
        self.create_overlay(bounds, URL, 12.0, true, false, Slot::Notifications, false);
    }

    /// Open the panel in the current window, for a short message the user
    /// should see where they are: a panel open in another window that cannot
    /// move here (`notifications_follow`) closes and opens again here; its
    /// page asks for what it shows anew.
    pub fn ensure_notifications_here(&self) {
        let elsewhere = {
            let inner = self.lock();
            inner.notifications.is_some() && inner.notifications_win != inner.current
        };
        if elsewhere && self.can_move_pages() {
            self.notifications_follow();
        } else if elsewhere {
            self.set_notifications_height(0);
        }
        self.ensure_notifications();
    }

    /// The panel's page needs `height` points; 0 closes the panel.
    pub fn set_notifications_height(&self, height: i32) {
        if height <= 0 {
            let window = self.lock().notifications.take();
            if let Some(w) = window {
                w.close();
            }
            return;
        }
        self.lock().notifications_height = height;
        self.place_notifications();
    }

    /// Run `js` in the panel's page (our UI only), if the panel is open.
    pub fn notifications_eval(&self, js: &str) {
        let browser = self
            .lock()
            .notifications
            .as_ref()
            .and_then(|w| w.child_view_at(0)?.as_browser_view()?.browser());
        if let Some(frame) = browser.and_then(|b| b.main_frame()) {
            self.eval_in_ui(&frame, js);
        }
    }

    /// The user turned to the current window: an open panel moves there,
    /// where CEF can give a window another parent (`can_move_pages`).
    pub(crate) fn notifications_follow(&self) {
        if !self.can_move_pages() {
            return;
        }
        {
            let mut inner = self.lock();
            if inner.notifications.is_none() || inner.notifications_win == inner.current {
                return;
            }
            inner.notifications_win = inner.current;
        }
        // Shown again, it moves (`OverlayWindowDelegate::parent_window`).
        self.place_notifications();
    }

    /// Keep the windows over the pages in place and above them: the find
    /// bar and the notification panel (call after pages were placed or
    /// raised).
    pub(crate) fn place_floats(&self) {
        self.place_find();
        self.place_notifications();
    }

    /// Keep the panel at the page area's top right of its window, below an
    /// open find bar it would cover, and above the pages.
    pub(crate) fn place_notifications(&self) {
        let win = self.lock().notifications_win;
        self.in_window(win, || {
            let (window, height) = {
                let inner = self.lock();
                (inner.notifications.clone(), inner.notifications_height)
            };
            let Some(window) = window else { return };
            window.set_bounds(Some(&self.notifications_bounds(height)));
            window.layout();
            crate::floatbar::show_quietly(&window);
        });
    }

    fn notifications_bounds(&self, height: i32) -> Rect {
        let mut area = self.content_rect();
        let width = WIDTH.min(area.width - 2 * MARGIN).max(200);
        let x = area.x + area.width - width - MARGIN;
        // Below a find bar it would cover.
        if let Some(bar) = self.find_bar_here()
            && bar.x < x + width
            && x < bar.x + bar.width
        {
            let below = (bar.y + bar.height - area.y).max(0);
            area.y += below;
            area.height -= below;
        }
        Rect {
            x,
            y: area.y + MARGIN,
            width,
            height: height.clamp(1, (area.height - 2 * MARGIN).max(1)),
        }
    }
}
