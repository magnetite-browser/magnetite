//! The hover zone along each frame's edge on the sidebar's side that slides
//! the floating sidebar out while the docked one is hidden (`floatbar.rs`),
//! and the one along its top edge for the top bar that hides itself
//! (`floattop.rs`).
//!
//! macOS puts an invisible window with a tracking area there. Here a timer
//! on the UI thread looks where the pointer is: nothing sits in front of the
//! frame's edge, so its resize border keeps working. Only the zone of the
//! window the user works in (the current one) counts, as under X11
//! (`edge.rs`): another window of ours may lie over this one's edge.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;

use crate::SidebarSide;
use crate::engine::{Engine, WindowId};
use crate::floatbar::{HoverEdge, Strip};

type Hwnd = *mut c_void;

type TimerProc = unsafe extern "system" fn(hwnd: Hwnd, message: u32, id: usize, time: u32);

#[link(name = "user32")]
unsafe extern "system" {
    fn SetTimer(hwnd: Hwnd, id: usize, milliseconds: u32, callback: TimerProc) -> usize;
    fn GetCursorPos(point: *mut [i32; 2]) -> i32;
    fn GetClientRect(hwnd: Hwnd, rect: *mut [i32; 4]) -> i32;
    fn ClientToScreen(hwnd: Hwnd, point: *mut [i32; 2]) -> i32;
    fn GetDpiForWindow(hwnd: Hwnd) -> u32;
    fn IsWindow(hwnd: Hwnd) -> i32;
    fn IsWindowVisible(hwnd: Hwnd) -> i32;
    fn IsIconic(hwnd: Hwnd) -> i32;
    fn GetForegroundWindow() -> Hwnd;
    fn GetWindowThreadProcessId(hwnd: Hwnd, process: *mut u32) -> u32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcessId() -> u32;
}

/// How often the pointer is looked at: quick enough to feel immediate.
const EVERY_MS: u32 = 80;

/// Window `win`'s zone at `edge`: its frame's window and where in it the
/// zone lies, in points at 100 % scaling.
#[derive(Clone, Copy)]
struct Zone {
    win: WindowId,
    edge: HoverEdge,
    frame: isize,
    strip: Strip,
    /// The pointer was in the zone at the last look: the engine hears when
    /// it comes in and when it goes (`Engine::pointer_at_edge`), not at
    /// every look.
    inside: bool,
}

thread_local! {
    static ZONES: RefCell<Vec<Zone>> = const { RefCell::new(Vec::new()) };
    static TIMER: Cell<bool> = const { Cell::new(false) };
}

/// Watch the zone at `edge` of window `win`'s frame `frame`: at `strip` in
/// it, or stop watching it (`None`).
pub(crate) fn set_edge_zone(
    win: WindowId,
    frame: cef::sys::cef_window_handle_t,
    edge: HoverEdge,
    strip: Option<Strip>,
) {
    let frame = frame.0 as isize;
    let watching = ZONES.with_borrow_mut(|zones| {
        let before = (zones.iter().position(|z| z.win == win && z.edge == edge))
            .map(|at| zones.swap_remove(at));
        if let Some(strip) = strip.filter(|_| frame != 0) {
            zones.push(Zone {
                win,
                edge,
                frame,
                strip,
                inside: before.is_some_and(|z| z.inside),
            });
        }
        !zones.is_empty()
    });
    if watching && !TIMER.replace(true) {
        // SAFETY: a timer of this thread without a window: Windows calls
        // `look` from this thread's message loop. It runs for the life of
        // the process and does nothing while there is no zone.
        unsafe { SetTimer(std::ptr::null_mut(), 0, EVERY_MS, look) };
    }
}

/// Whether the pointer is in window `win`'s zone at `edge` now, as the next
/// look would find it.
pub(crate) fn pointer_in_edge_zone(win: WindowId, edge: HoverEdge) -> bool {
    ZONES.with_borrow(|zones| {
        let zone = zones.iter().find(|z| z.win == win && z.edge == edge);
        zone.is_some_and(pointer_in)
    })
}

unsafe extern "system" fn look(_hwnd: Hwnd, _message: u32, _id: usize, _time: u32) {
    let current = Engine::global().current_window();
    let moved = ZONES.with_borrow_mut(|zones| {
        // The zones of frames that closed.
        // SAFETY: a plain query, for any handle.
        zones.retain(|z| unsafe { IsWindow(z.frame as Hwnd) } != 0);
        let mut moved = Vec::new();
        for zone in zones.iter_mut() {
            let inside = zone.win == current && pointer_in(zone);
            if inside != std::mem::replace(&mut zone.inside, inside) {
                moved.push((zone.win, zone.edge, inside));
            }
        }
        moved
    });
    if !moved.is_empty() {
        // Not from inside the timer's callback: windows may be created.
        Engine::post(Box::new(move || {
            let engine = Engine::global();
            for (win, edge, inside) in moved {
                engine.in_window(win, || engine.pointer_at_edge(edge, inside));
            }
        }));
    }
}

/// Whether the pointer is in `zone` of a frame that is on screen and whose
/// program is the one in front (another program's window may cover it).
/// Measured from the frame's client area, the part that shows: the window
/// rectangle of a maximized frame reaches past the screen's edges by the
/// width of the border Windows adds to it, where the pointer cannot go.
fn pointer_in(zone: &Zone) -> bool {
    let frame = zone.frame as Hwnd;
    let (mut at, mut client, mut origin, mut process) = ([0i32; 2], [0i32; 4], [0i32; 2], 0u32);
    // SAFETY: plain queries; `at` and `origin` are POINTs, `client` a RECT.
    let dpi = unsafe {
        if IsWindowVisible(frame) == 0
            || IsIconic(frame) != 0
            || GetCursorPos(&raw mut at) == 0
            || GetClientRect(frame, &raw mut client) == 0
            || ClientToScreen(frame, &raw mut origin) == 0
        {
            return false;
        }
        GetWindowThreadProcessId(GetForegroundWindow(), &raw mut process);
        if process != GetCurrentProcessId() {
            return false;
        }
        i32::try_from(GetDpiForWindow(frame)).unwrap_or(96).max(96)
    };
    let rect = [
        origin[0],
        origin[1],
        origin[0] + client[2],
        origin[1] + client[3],
    ];
    let scaled = |points: i32| points * dpi / 96;
    let strip = match zone.strip {
        Strip::Side { width, top, side } => Strip::Side {
            width: scaled(width),
            top: scaled(top),
            side,
        },
        Strip::Top { height } => Strip::Top {
            height: scaled(height),
        },
    };
    in_zone(at, rect, strip)
}

/// Whether the point `at` is in `strip`, in pixels, of `rect` (left, top,
/// right, bottom).
fn in_zone(at: [i32; 2], rect: [i32; 4], strip: Strip) -> bool {
    let (across, down) = match strip {
        Strip::Side { width, top, side } => {
            let across = match side {
                SidebarSide::Left => rect[0]..rect[0] + width,
                SidebarSide::Right => rect[2] - width..rect[2],
            };
            (across, rect[1] + top..rect[3])
        }
        Strip::Top { height } => (rect[0]..rect[2], rect[1]..rect[1] + height),
    };
    across.contains(&at[0]) && down.contains(&at[1])
}

#[cfg(test)]
mod tests {
    use crate::SidebarSide::{self, Left, Right};
    use crate::floatbar::Strip;

    fn in_zone(at: [i32; 2], rect: [i32; 4], width: i32, top: i32, side: SidebarSide) -> bool {
        super::in_zone(at, rect, Strip::Side { width, top, side })
    }

    #[test]
    fn the_top_zone_is_the_top_edge_across_the_frame() {
        let frame = [100, 50, 900, 650];
        let inside = |x, y| super::in_zone([x, y], frame, Strip::Top { height: 8 });
        assert!(inside(100, 50));
        assert!(inside(899, 57));
        // Below it, above the frame, beside the frame.
        assert!(!inside(500, 58));
        assert!(!inside(500, 49));
        assert!(!inside(99, 52));
        assert!(!inside(900, 52));
    }

    #[test]
    fn the_zone_is_the_left_edge_below_the_top_row() {
        let frame = [100, 50, 900, 650];
        assert!(in_zone([100, 300], frame, 8, 40, Left));
        assert!(in_zone([107, 649], frame, 8, 40, Left));
        // Beside it, above it, below the frame, left of the frame.
        assert!(!in_zone([108, 300], frame, 8, 40, Left));
        assert!(!in_zone([100, 89], frame, 8, 40, Left));
        assert!(!in_zone([100, 650], frame, 8, 40, Left));
        assert!(!in_zone([99, 300], frame, 8, 40, Left));
    }

    #[test]
    fn with_the_sidebar_on_the_right_the_zone_is_the_right_edge() {
        let frame = [100, 50, 900, 650];
        assert!(in_zone([892, 300], frame, 8, 40, Right));
        assert!(in_zone([899, 649], frame, 8, 40, Right));
        // Beside it, right of the frame, the left edge.
        assert!(!in_zone([891, 300], frame, 8, 40, Right));
        assert!(!in_zone([900, 300], frame, 8, 40, Right));
        assert!(!in_zone([100, 300], frame, 8, 40, Right));
    }
}
