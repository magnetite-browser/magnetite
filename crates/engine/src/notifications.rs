//! The notification panel: a small window in a corner of the page area (the
//! top right unless the user chose another, `NotificationsCorner`) with our
//! UI at `magnetite://ui/notifications` (downloads, updates, permission
//! prompts, the app's short messages). It never takes the keyboard. The app
//! opens it when there is news; its page decides what to show, sizes the
//! window to fit and closes it (height 0) when nothing is left.

use cef::*;
use serde::{Deserialize, Serialize};

use crate::engine::Engine;
use crate::overlay::Slot;

const URL: &str = "magnetite://ui/notifications";
const WIDTH: i32 = 360;
/// Distance from the page area's top and right edges.
const MARGIN: i32 = 8;
/// Height until the page has measured itself: one running download.
const FIRST_HEIGHT: i32 = 84;

/// The corner of the page area the notification panel sits in. Inside the
/// page area it never covers the docked sidebar or the top bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationsCorner {
    TopLeft,
    #[default]
    TopRight,
    BottomLeft,
    BottomRight,
}

impl NotificationsCorner {
    fn left(self) -> bool {
        matches!(self, Self::TopLeft | Self::BottomLeft)
    }

    fn bottom(self) -> bool {
        matches!(self, Self::BottomLeft | Self::BottomRight)
    }
}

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
        // In a bottom corner the page stacks its cards upwards (`?bottom`).
        let url = if self.lock().notifications_corner.bottom() {
            format!("{URL}?bottom")
        } else {
            URL.to_owned()
        };
        self.create_overlay(bounds, &url, 12.0, true, false, Slot::Notifications, false);
    }

    /// Put the panel in `corner` from now on. An open panel moves there and,
    /// between top and bottom, its page stacks its cards the other way in
    /// place (`panelBottom`), so cards the user closed stay closed.
    pub fn set_notifications_corner(&self, corner: NotificationsCorner) {
        let was = std::mem::replace(&mut self.lock().notifications_corner, corner);
        if was == corner {
            return;
        }
        if was.bottom() != corner.bottom() {
            self.notifications_eval(&format!(
                "window.__magnetite && window.__magnetite.panelBottom({})",
                corner.bottom()
            ));
        }
        self.place_notifications();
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

    /// Keep the panel in its corner of its window's page area, below an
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
        let corner = self.lock().notifications_corner;
        corner.place(self.content_rect(), self.find_bar_here(), height)
    }
}

impl NotificationsCorner {
    /// Where a panel `height` tall sits in the page area `area`: in this
    /// corner, at the top below the find bar `find` where it would cover it.
    /// A page area narrower than the panel makes it narrower, so it never
    /// reaches into the sidebar beside it.
    fn place(self, mut area: Rect, find: Option<Rect>, height: i32) -> Rect {
        let width = (area.width - 2 * MARGIN).clamp(1, WIDTH);
        let x = if self.left() {
            area.x + MARGIN
        } else {
            area.x + area.width - width - MARGIN
        };
        if !self.bottom()
            && let Some(bar) = find
            && bar.x < x + width
            && x < bar.x + bar.width
        {
            let below = (bar.y + bar.height - area.y).max(0);
            area.y += below;
            area.height -= below;
        }
        let height = height.clamp(1, (area.height - 2 * MARGIN).max(1));
        Rect {
            x,
            y: if self.bottom() {
                area.y + area.height - MARGIN - height
            } else {
                area.y + MARGIN
            },
            width,
            height,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect {
        x: 300,
        y: 50,
        width: 1000,
        height: 700,
    };
    /// A find bar at the page area's top right.
    const FIND: Rect = Rect {
        x: 900,
        y: 58,
        width: 392,
        height: 40,
    };

    #[test]
    fn sits_in_its_corner() {
        let rect = |corner: NotificationsCorner| {
            let r = corner.place(AREA, None, 100);
            (r.x, r.y, r.width, r.height)
        };
        assert_eq!(rect(NotificationsCorner::TopRight), (932, 58, 360, 100));
        assert_eq!(rect(NotificationsCorner::TopLeft), (308, 58, 360, 100));
        // Its bottom edge stays put as it grows.
        assert_eq!(rect(NotificationsCorner::BottomRight), (932, 642, 360, 100));
        assert_eq!(rect(NotificationsCorner::BottomLeft), (308, 642, 360, 100));
    }

    #[test]
    fn gives_way_to_the_find_bar_only_at_the_top() {
        let y = |corner: NotificationsCorner| corner.place(AREA, Some(FIND), 100).y;
        assert_eq!(y(NotificationsCorner::TopRight), 106);
        assert_eq!(y(NotificationsCorner::BottomRight), 642);
        // Not under it: no reason to move.
        assert_eq!(y(NotificationsCorner::TopLeft), 58);
    }

    #[test]
    fn stays_inside_a_narrow_page_area() {
        // A wide sidebar left 184 points for the pages.
        for corner in [
            NotificationsCorner::TopLeft,
            NotificationsCorner::BottomRight,
        ] {
            let r = corner.place(Rect { width: 184, ..AREA }, None, 100);
            assert_eq!((r.x, r.width), (308, 168));
        }
    }
}
