//! The hover zone along the frame's edge on the sidebar's side that slides
//! the floating sidebar out while the docked one is hidden (`floatbar.rs`).
//!
//! As on Windows, a timer on the main thread looks where the pointer is.
//! Nothing lies over the zone, so a page under it keeps the pointer and its
//! clicks however wide Settings make the zone, and the gap beside the pages
//! still drags the window.

use std::cell::{Cell, RefCell};

use objc2::MainThreadMarker;
use objc2::rc::Weak;
use objc2_app_kit::{NSApplication, NSEvent, NSView, NSWindow};
use objc2_foundation::{NSPoint, NSRect};

use super::root_window;
use crate::SidebarSide;
use crate::engine::{Engine, WindowId};

/// How often the pointer is looked at: quick enough to feel immediate.
const EVERY_MS: i64 = 80;

/// Window `win`'s zone: its frame's window, the zone's width and distance
/// from the frame's top in points, and the frame's edge it is at.
struct Zone {
    win: WindowId,
    frame: Weak<NSWindow>,
    width: i32,
    top: i32,
    side: SidebarSide,
    /// The pointer was in the zone at the last look: the engine hears when
    /// it comes in and when it goes (`Engine::pointer_at_edge`), not at
    /// every look.
    inside: bool,
}

thread_local! {
    static ZONES: RefCell<Vec<Zone>> = const { RefCell::new(Vec::new()) };
    static LOOKING: Cell<bool> = const { Cell::new(false) };
}

/// Watch the edge at `side` of window `win`'s frame, the window whose
/// content view is `frame_handle`: `width` points wide and from `top` points
/// below the frame's top edge down (`Some((width, top, side))`), or stop
/// watching it (`None`).
pub fn set_edge_zone(
    win: WindowId,
    frame_handle: cef::sys::cef_window_handle_t,
    zone: Option<(i32, i32, SidebarSide)>,
) {
    let frame = (MainThreadMarker::new().is_some() && !frame_handle.is_null())
        // SAFETY: CEF hands us the frame's live content NSView; main thread.
        .then(|| unsafe { &*frame_handle.cast::<NSView>() })
        .and_then(NSView::window);
    let watching = ZONES.with_borrow_mut(|zones| {
        let before = (zones.iter().position(|z| z.win == win)).map(|at| zones.swap_remove(at));
        if let (Some((width, top, side)), Some(frame)) = (zone, frame) {
            zones.push(Zone {
                win,
                frame: Weak::from_retained(&frame),
                width,
                top,
                side,
                inside: before.is_some_and(|z| z.inside),
            });
        }
        !zones.is_empty()
    });
    if watching && !LOOKING.replace(true) {
        Engine::post_delayed(Box::new(look), EVERY_MS);
    }
}

/// Whether the pointer is in window `win`'s zone now, as the next look
/// would find it.
pub fn pointer_in_edge_zone(win: WindowId) -> bool {
    ZONES.with_borrow(|zones| zones.iter().find(|z| z.win == win).is_some_and(pointer_in))
}

/// One look at the pointer; again in `EVERY_MS` while a zone is watched.
fn look() {
    let moved = ZONES.with_borrow_mut(|zones| {
        // The zones of frames that closed.
        zones.retain(|z| z.frame.load().is_some());
        let mut moved = Vec::new();
        for zone in zones.iter_mut() {
            let inside = pointer_in(zone);
            if inside != std::mem::replace(&mut zone.inside, inside) {
                moved.push((zone.win, inside));
            }
        }
        // Leaving first: the engine waits in one zone at a time.
        moved.sort_by_key(|&(_, inside)| inside);
        moved
    });
    let engine = Engine::global();
    for (win, inside) in moved {
        engine.in_window(win, || engine.pointer_at_edge(inside));
    }
    if ZONES.with_borrow(Vec::is_empty) {
        LOOKING.set(false);
    } else {
        Engine::post_delayed(Box::new(look), EVERY_MS);
    }
}

/// Whether the pointer is in `zone` of a frame that is on screen, with the
/// frame or one of its own windows (a page, the sidebar that slid out)
/// under it: not another program's window or another of our frames that
/// lies over that edge.
fn pointer_in(zone: &Zone) -> bool {
    let (Some(mtm), Some(frame)) = (MainThreadMarker::new(), zone.frame.load()) else {
        return false;
    };
    if !frame.isVisible() || frame.isMiniaturized() {
        return false;
    }
    let at = NSEvent::mouseLocation();
    if !in_zone(at, frame.frame(), zone.width, zone.top, zone.side) {
        return false;
    }
    let under = NSWindow::windowNumberAtPoint_belowWindowWithWindowNumber(at, 0, mtm);
    NSApplication::sharedApplication(mtm)
        .windowWithWindowNumber(under)
        .is_some_and(|window| root_window(&window) == frame)
}

/// Whether the point `at` is in the strip `width` points wide along the
/// edge at `side` of `frame`, from `top` points below its top edge down.
/// AppKit's screen coordinates: y grows upwards.
fn in_zone(at: NSPoint, frame: NSRect, width: i32, top: i32, side: SidebarSide) -> bool {
    let (left, right) = (frame.origin.x, frame.origin.x + frame.size.width);
    let (bottom, above) = (frame.origin.y, frame.origin.y + frame.size.height);
    let across = match side {
        SidebarSide::Left => left..left + f64::from(width),
        SidebarSide::Right => right - f64::from(width)..right,
    };
    across.contains(&at.x) && (bottom..above - f64::from(top)).contains(&at.y)
}

#[cfg(test)]
mod tests {
    use super::in_zone;
    use crate::SidebarSide::{Left, Right};
    use objc2_foundation::{NSPoint, NSRect, NSSize};

    /// A frame 800 by 600 points whose bottom left corner is at (100, 50).
    fn frame() -> NSRect {
        NSRect::new(NSPoint::new(100.0, 50.0), NSSize::new(800.0, 600.0))
    }

    #[test]
    fn the_zone_is_the_left_edge_below_the_top_row() {
        let inside = |x, y| in_zone(NSPoint::new(x, y), frame(), 8, 40, Left);
        assert!(inside(100.0, 300.0));
        assert!(inside(107.5, 50.0));
        // Just below the top row, which is at the frame's upper end.
        assert!(inside(100.0, 609.5));
        // Beside it, in the top row, below the frame, left of the frame.
        assert!(!inside(108.0, 300.0));
        assert!(!inside(100.0, 610.0));
        assert!(!inside(100.0, 49.5));
        assert!(!inside(99.5, 300.0));
    }

    #[test]
    fn with_the_sidebar_on_the_right_the_zone_is_the_right_edge() {
        let inside = |x, y| in_zone(NSPoint::new(x, y), frame(), 8, 40, Right);
        assert!(inside(892.0, 300.0));
        assert!(inside(899.5, 50.0));
        // Beside it, right of the frame, the left edge.
        assert!(!inside(891.5, 300.0));
        assert!(!inside(900.0, 300.0));
        assert!(!inside(100.0, 300.0));
    }

    #[test]
    fn a_wider_zone_reaches_further_into_the_window() {
        let inside = |x, width| in_zone(NSPoint::new(x, 300.0), frame(), width, 0, Left);
        assert!(!inside(120.0, 8));
        assert!(inside(120.0, 50));
        assert!(!inside(150.0, 50));
        // One point: the pointer has to touch the edge.
        assert!(inside(100.5, 1));
        assert!(!inside(101.0, 1));
    }
}
