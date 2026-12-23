//! The peek's backdrop on Windows, as on macOS (`mac::show_peek_backdrop`):
//! the pages behind the peek are dimmed, and a column of round buttons just
//! right of it closes it, opens it as a tab or in split view. A click on
//! the dim closes the peek.
//!
//! Both are see-through windows owned by the frame. Each of Magnetite's
//! windows has its own two: Windows destroys an owned window together with
//! its owner.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::mem::offset_of;

use cef::Rect;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BLACK_BRUSH, CombineRgn, CreateRoundRectRgn, DeleteObject, GetStockObject, HBRUSH, RGN_DIFF,
    SetWindowRgn,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{
    ICC_BAR_CLASSES, INITCOMMONCONTROLSEX, InitCommonControlsEx, TOOLTIPS_CLASSW, TTF_SUBCLASS,
    TTM_ADDTOOLW, TTM_DELTOOLW, TTS_ALWAYSTIP, TTS_NOPREFIX, TTTOOLINFOW, WM_MOUSELEAVE,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GW_OWNER, GetWindow, IDC_ARROW, IsWindow,
    LWA_ALPHA, LoadCursorW, MA_NOACTIVATE, RegisterClassW, SW_HIDE, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_SHOWWINDOW, SendMessageW, SetLayeredWindowAttributes, SetWindowPos, ShowWindow,
    WINDOW_STYLE, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{PCWSTR, PWSTR, w};

use crate::engine::{Engine, WindowId};
use crate::events::{EngineEvent, Shortcut};
use crate::panel_close::SIZE;
use crate::peek_buttons::{DISC, DISC_HOVERED, GAP, ICON, buttons};

/// How dark the pages behind a peek get, of 255 (macOS: 45 %).
const DIM_ALPHA: u8 = 115;

/// The backdrop of the peek in one of Magnetite's windows.
#[derive(Clone, Copy)]
struct Backdrop {
    /// The window that owns the two below.
    frame: HWND,
    dim: HWND,
    /// What the dim was cut to: its size, and the hole for the peek.
    shape: [i32; 6],
    buttons: HWND,
    /// Shows the buttons' labels; goes with their window.
    tips: HWND,
    /// Where the column is: its top left on screen, and the frame's DPI.
    column: (i32, i32, i32),
    /// The button under the pointer, and the one the mouse went down on.
    hovered: Option<usize>,
    pressed: Option<usize>,
}

impl Backdrop {
    fn new(frame: HWND) -> Option<Self> {
        let dim = layer(frame)?;
        let Some(buttons) = layer(frame) else {
            // SAFETY: our own window, just made.
            let _ = unsafe { DestroyWindow(dim) };
            return None;
        };
        // SAFETY: our own windows; one alpha for all of the dim.
        unsafe {
            let _ = SetLayeredWindowAttributes(dim, COLORREF(0), DIM_ALPHA, LWA_ALPHA);
            let tips = CreateWindowExW(
                WS_EX_TOPMOST,
                TOOLTIPS_CLASSW,
                PCWSTR::null(),
                // Also while another program has the keyboard.
                WS_POPUP | WINDOW_STYLE(TTS_ALWAYSTIP | TTS_NOPREFIX),
                0,
                0,
                0,
                0,
                Some(buttons),
                None,
                None,
                None,
            )
            .unwrap_or_default();
            Some(Self {
                frame,
                dim,
                shape: [0; 6],
                buttons,
                tips,
                column: (0, 0, 0),
                hovered: None,
                pressed: None,
            })
        }
    }

    /// Whether its windows are still there. A handle may name another
    /// window once its own is gone, hence the owner.
    fn alive(&self) -> bool {
        // SAFETY: plain queries.
        [self.dim, self.buttons].into_iter().all(|hwnd| unsafe {
            IsWindow(Some(hwnd)).as_bool() && GetWindow(hwnd, GW_OWNER) == Ok(self.frame)
        })
    }

    /// Draw the buttons at `column`, the one under the pointer lighter.
    fn paint(&self) {
        let (x, y, dpi) = self.column;
        let side = scaled(i32::from(SIZE), dpi);
        let step = side + scaled(GAP, dpi);
        let list = buttons();
        let height = column_height(list.len(), side, step);
        let Ok(disc) = u16::try_from(side) else {
            return;
        };
        super::layers::paint_layer(self.buttons.0, (x, y), (side, height), |pixels| {
            // As wide as a button: each is a run of whole rows. Between them
            // it stays clear, and clicks go through to the dim.
            let row = usize::from(disc) * 4;
            let step = usize::try_from(step).unwrap_or(0) * row;
            for (i, (glyph, ..)) in list.iter().enumerate() {
                let colour = if self.hovered == Some(i) {
                    DISC_HOVERED
                } else {
                    DISC
                };
                let picture = glyph.pixels(disc, ICON, Some(colour));
                if let Some(part) = pixels.get_mut(i * step..i * step + picture.len()) {
                    part.copy_from_slice(&picture);
                }
            }
        });
    }

    /// Give each button its label, at its place for the current DPI.
    fn label(&self) {
        let (_, _, dpi) = self.column;
        let side = scaled(i32::from(SIZE), dpi);
        let step = side + scaled(GAP, dpi);
        for (id, (_, label, _)) in buttons().into_iter().enumerate() {
            let mut text: Vec<u16> = label.encode_utf16().chain([0]).collect();
            let top = i32::try_from(id).unwrap_or(0) * step;
            let tool = TTTOOLINFOW {
                // Its oldest form, which both versions of the common controls
                // take; only the newer one takes the whole.
                cbSize: offset_of!(TTTOOLINFOW, lParam).try_into().unwrap_or(0),
                uFlags: TTF_SUBCLASS,
                hwnd: self.buttons,
                uId: id,
                rect: RECT {
                    left: 0,
                    top,
                    right: side,
                    bottom: top + side,
                },
                lpszText: PWSTR(text.as_mut_ptr()),
                ..Default::default()
            };
            let tool = LPARAM((&raw const tool) as isize);
            // SAFETY: the tooltip copies what it is given; removing a tool
            // it does not have does nothing.
            unsafe {
                SendMessageW(self.tips, TTM_DELTOOLW, None, Some(tool));
                SendMessageW(self.tips, TTM_ADDTOOLW, None, Some(tool));
            }
        }
    }
}

thread_local! {
    static BACKDROPS: RefCell<HashMap<WindowId, Backdrop>> = RefCell::new(HashMap::new());
    static CLASS: Cell<bool> = const { Cell::new(false) };
}

fn scaled(points: i32, dpi: i32) -> i32 {
    points * dpi / 96
}

fn column_height(count: usize, side: i32, step: i32) -> i32 {
    let last = i32::try_from(count).unwrap_or(0) - 1;
    last * step + side
}

/// The button at `y` of the column; none between two and past the last, nor
/// with a DPI of 0: a hidden column may still get a late mouse message.
fn button_at(y: i32, count: usize, dpi: i32) -> Option<usize> {
    let side = scaled(i32::from(SIZE), dpi);
    let step = side + scaled(GAP, dpi);
    let index = usize::try_from(y.checked_div_euclid(step)?).ok()?;
    (index < count && y.rem_euclid(step) < side).then_some(index)
}

/// A see-through window of our class, owned by `owner`, hidden: never
/// active and not in the taskbar.
fn layer(owner: HWND) -> Option<HWND> {
    let name = w!("MagnetitePeek");
    // SAFETY: a class with our window procedure, registered once for this
    // module, and a window of it.
    unsafe {
        let module = GetModuleHandleW(None).ok()?;
        if !CLASS.replace(true) {
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(on_message),
                hInstance: module.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                // What the dim is filled with.
                hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
                lpszClassName: name,
                ..Default::default()
            });
            // The tooltips' class.
            let _ = InitCommonControlsEx(&INITCOMMONCONTROLSEX {
                dwSize: size_of::<INITCOMMONCONTROLSEX>().try_into().unwrap_or(0),
                dwICC: ICC_BAR_CLASSES,
            });
        }
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            name,
            PCWSTR::null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            Some(owner),
            None,
            Some(module.into()),
            None,
        )
        .ok()
    }
}

/// The backdrop `hwnd` is part of, changed by `change`, with its window's
/// id. No call into Windows while the list is borrowed: it may send
/// messages that end up here.
fn update(hwnd: HWND, change: impl FnOnce(&mut Backdrop)) -> Option<(WindowId, Backdrop)> {
    BACKDROPS.with(|all| {
        let mut all = all.try_borrow_mut().ok()?;
        let (win, backdrop) = (all.iter_mut()).find(|(_, b)| b.dim == hwnd || b.buttons == hwnd)?;
        change(backdrop);
        Some((*win, *backdrop))
    })
}

/// Act on the peek of window `win`. Not from inside the click's message:
/// the windows go with the peek. Nothing happens if `win` has closed by
/// then; `Engine::emit` would hand it to another window's peek.
fn press(win: WindowId, shortcut: Shortcut) {
    Engine::post(Box::new(move || {
        let engine = Engine::global();
        engine.in_window(win, || {
            let event = EngineEvent::Shortcut {
                from: None,
                shortcut,
            };
            engine.delegate.on_event(engine, event);
        });
    }));
}

/// The pointer is on button `at` now, or on none.
fn hover(hwnd: HWND, at: Option<usize>) {
    let mut before = None;
    let found = update(hwnd, |b| {
        before = std::mem::replace(&mut b.hovered, at);
        if at.is_none() {
            b.pressed = None;
        }
    });
    if let Some((_, backdrop)) = found.filter(|_| before != at) {
        backdrop.paint();
    }
    if before.is_none() && at.is_some() {
        let mut track = TRACKMOUSEEVENT {
            cbSize: size_of::<TRACKMOUSEEVENT>().try_into().unwrap_or(0),
            dwFlags: TME_LEAVE,
            hwndTrack: hwnd,
            dwHoverTime: 0,
        };
        // SAFETY: a structure of its stated size for our own window.
        let _ = unsafe { TrackMouseEvent(&raw mut track) };
    }
}

unsafe extern "system" fn on_message(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // The button at the message's point, whose y is in the high word (never
    // negative: the mouse is not captured).
    let button = |b: &Backdrop| {
        let y = i32::try_from((lparam.0 >> 16) & 0xFFFF).unwrap_or(-1);
        button_at(y, buttons().len(), b.column.2)
    };
    match message {
        // A click does not take the keyboard from the page.
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE.try_into().unwrap_or(0)),
        WM_MOUSEMOVE => {
            if let Some((_, b)) = update(hwnd, |_| ()).filter(|(_, b)| b.buttons == hwnd) {
                hover(hwnd, button(&b));
            }
        }
        WM_MOUSELEAVE => hover(hwnd, None),
        WM_LBUTTONDOWN => {
            let found = update(hwnd, |b| {
                b.pressed = if b.buttons == hwnd { button(b) } else { None };
            });
            // A click beside the peek closes it.
            if let Some((win, _)) = found.filter(|(_, b)| b.dim == hwnd) {
                press(win, Shortcut::ClosePeek);
            }
        }
        WM_LBUTTONUP => {
            let mut down = None;
            let found = update(hwnd, |b| down = b.pressed.take());
            if let Some((win, b)) = found.filter(|(_, b)| b.buttons == hwnd)
                && let Some(at) = button(&b).filter(|at| down == Some(*at))
            {
                press(win, buttons()[at].2);
            }
        }
        _ => {}
    }
    // SAFETY: the default handling for everything else; the tooltip has
    // seen the mouse messages before (`TTF_SUBCLASS`).
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

/// Dim `area` (the pages) around the peek window `peek` of window `win`,
/// whose frame is `frame`, and show the peek's buttons right of it. The
/// peek is at `hole`; both rectangles are in screen pixels.
///
/// The dim has a hole where the peek is. Placing it below the peek is not
/// enough: right after a peek opened, it was above the peek all the same
/// and dimmed that too.
pub fn show_peek_backdrop(
    win: WindowId,
    frame: cef::sys::cef_window_handle_t,
    peek: cef::sys::cef_window_handle_t,
    area: &Rect,
    hole: &Rect,
) {
    let (frame, peek) = (HWND(frame.0.cast()), HWND(peek.0.cast()));
    if frame.is_invalid() || peek.is_invalid() {
        return;
    }
    let held = BACKDROPS.with_borrow_mut(|all| {
        all.retain(|_, b| b.alive());
        all.get(&win).copied()
    });
    let Some(mut backdrop) = held.or_else(|| Backdrop::new(frame)) else {
        return;
    };
    // SAFETY: a plain query on a live window.
    let dpi = i32::try_from(unsafe { GetDpiForWindow(frame) })
        .unwrap_or(96)
        .max(96);
    // The hole, as seen from the dim's top left corner.
    let shape = [
        area.width,
        area.height,
        hole.x - area.x,
        hole.y - area.y,
        hole.width,
        hole.height,
    ];
    if backdrop.shape != shape {
        backdrop.shape = shape;
        cut(backdrop.dim, shape, scaled(2 * Engine::PAGE_RADIUS, dpi));
    }
    let column = (hole.x + hole.width + scaled(GAP, dpi), hole.y, dpi);
    let moved = backdrop.column != column;
    backdrop.column = column;
    BACKDROPS.with_borrow_mut(|all| all.insert(win, backdrop));
    if moved {
        backdrop.paint();
        backdrop.label();
    }
    // SAFETY: our own windows, placed below the live peek window, the
    // buttons above the dim.
    unsafe {
        let show = SWP_NOACTIVATE | SWP_SHOWWINDOW;
        let _ = SetWindowPos(
            backdrop.buttons,
            Some(peek),
            0,
            0,
            0,
            0,
            show | SWP_NOMOVE | SWP_NOSIZE,
        );
        let _ = SetWindowPos(
            backdrop.dim,
            Some(backdrop.buttons),
            area.x,
            area.y,
            area.width,
            area.height,
            show,
        );
    }
}

/// Give the dim `hwnd` the round corners of a page and the hole for the
/// peek, both of `round` pixels across.
fn cut(hwnd: HWND, shape: [i32; 6], round: i32) {
    let [width, height, left, top, hole_width, hole_height] = shape;
    // SAFETY: regions made here are freed here, but for the one
    // `SetWindowRgn` takes.
    unsafe {
        let region = CreateRoundRectRgn(0, 0, width + 1, height + 1, round, round);
        let hole = CreateRoundRectRgn(
            left,
            top,
            left + hole_width + 1,
            top + hole_height + 1,
            round,
            round,
        );
        if !region.is_invalid() {
            if !hole.is_invalid() {
                CombineRgn(Some(region), Some(region), Some(hole), RGN_DIFF);
            }
            SetWindowRgn(hwnd, Some(region), true);
        }
        let _ = DeleteObject(hole.into());
    }
}

/// Remove the peek backdrop of window `win` (the peek closed or became a
/// tab).
pub fn hide_peek_backdrop(win: WindowId) {
    let held = BACKDROPS.with_borrow_mut(|all| {
        let backdrop = all.get_mut(&win)?;
        // Drawn and labelled again for the next peek.
        backdrop.column = (0, 0, 0);
        backdrop.hovered = None;
        backdrop.pressed = None;
        Some(*backdrop)
    });
    if let Some(backdrop) = held.filter(Backdrop::alive) {
        // SAFETY: our own windows.
        unsafe {
            let _ = ShowWindow(backdrop.buttons, SW_HIDE);
            let _ = ShowWindow(backdrop.dim, SW_HIDE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::button_at;

    #[test]
    fn the_buttons_lie_below_each_other_with_gaps() {
        // 32 points each with 8 between, at 100 % and 150 %.
        assert_eq!(button_at(0, 3, 96), Some(0));
        assert_eq!(button_at(31, 3, 96), Some(0));
        assert_eq!(button_at(35, 3, 96), None);
        assert_eq!(button_at(40, 3, 96), Some(1));
        assert_eq!(button_at(120, 3, 96), None);
        assert_eq!(button_at(-1, 3, 96), None);
        assert_eq!(button_at(60, 3, 144), Some(1));
        // Hidden.
        assert_eq!(button_at(10, 3, 0), None);
    }
}
