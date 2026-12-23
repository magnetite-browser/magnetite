//! Windows-only window looks: rounded corners through the Desktop Window
//! Manager (DWM) for floating windows, and a window region for pages.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};

mod default_browser;
mod dividers;
mod edge;
mod hotkey;
mod icon_fetch;
mod layers;
mod owned;
mod peek;
mod running;
mod share;
mod video;
pub(crate) mod webview2;

pub use default_browser::{handles, open_default_apps};
pub use dividers::{DividerKey, put_panel_grip_below, set_dividers};
pub(crate) use edge::{pointer_in_edge_zone, set_edge_zone};
pub use hotkey::set_quick_search_hotkey;
pub use layers::set_focus_ring;
pub use owned::{hide_owned, show_owned};
pub use peek::{hide_peek_backdrop, show_peek_backdrop};
pub use running::{installer_ready, mark_running};
pub use share::{copy_png, copy_text, mouse_point, save_png, trash};
pub use video::{brand_video_window, video_window_kept_keyboard};

#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmSetWindowAttribute(
        hwnd: *mut c_void,
        attribute: u32,
        value: *const c_void,
        size: u32,
    ) -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn SetWindowLongPtrW(hwnd: *mut c_void, index: i32, value: isize) -> isize;
    fn GetWindowRect(hwnd: *mut c_void, rect: *mut [i32; 4]) -> i32;
    fn GetDpiForWindow(hwnd: *mut c_void) -> u32;
    fn SetWindowRgn(hwnd: *mut c_void, region: *mut c_void, redraw: i32) -> i32;
    fn ReleaseCapture() -> i32;
    fn PostMessageW(hwnd: *mut c_void, message: u32, wparam: usize, lparam: isize) -> i32;
    fn SetWindowsHookExW(
        id: i32,
        hook: unsafe extern "system" fn(i32, usize, isize) -> isize,
        module: *mut c_void,
        thread: u32,
    ) -> *mut c_void;
    fn GetActiveWindow() -> *mut c_void;
    fn CallNextHookEx(hook: *mut c_void, code: i32, wparam: usize, lparam: isize) -> isize;
    fn GetAsyncKeyState(key: i32) -> i16;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentThreadId() -> u32;
}

const WH_CBT: i32 = 5;
/// The CBT hook's codes for "a window is being made", "… is about to be
/// destroyed" and "… is about to become the active one".
const HCBT_CREATEWND: i32 = 3;
const HCBT_DESTROYWND: i32 = 4;
const HCBT_ACTIVATE: i32 = 5;

/// The start of what the CBT hook gets with `HCBT_ACTIVATE`
/// (`CBTACTIVATESTRUCT`). Its `hWndActive`, which follows, names the window
/// being activated, not the one that had the keyboard.
#[repr(C)]
struct CbtActivate {
    /// Nonzero: a click activates the window.
    mouse: i32,
}

thread_local! {
    /// The windows `keep_inactive` keeps from becoming the active one.
    static QUIET: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
    /// Whether this thread has the hook `refuse_activation`.
    static HOOKED: Cell<bool> = const { Cell::new(false) };
    /// Whether windows made now are kept inactive from the start
    /// (`create_inactive`).
    static CREATING: Cell<bool> = const { Cell::new(false) };
    /// Whether the keyboard stays in the window that has it now
    /// (`keep_keyboard`).
    static HOLDING: Cell<bool> = const { Cell::new(false) };
}

unsafe extern "system" fn refuse_activation(code: i32, wparam: usize, lparam: isize) -> isize {
    match code {
        HCBT_ACTIVATE if HOLDING.get() || QUIET.with_borrow(|q| q.contains(&wparam)) => {
            // SAFETY: with HCBT_ACTIVATE, `lparam` points to a CBTACTIVATESTRUCT.
            let info = unsafe { &*(lparam as *const CbtActivate) };
            if info.mouse == 0 {
                // Nonzero: the window is not activated.
                return 1;
            }
            // A click chose it.
            QUIET.with_borrow_mut(|q| q.retain(|&w| w != wparam));
        }
        HCBT_CREATEWND if CREATING.get() => quiet(wparam),
        // A new window may get its handle.
        HCBT_DESTROYWND => QUIET.with_borrow_mut(|q| q.retain(|&w| w != wparam)),
        _ => {}
    }
    // SAFETY: passes the call on, as every hook procedure must.
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}

/// Set `refuse_activation` for this thread, once: it stays while the
/// thread runs.
fn hook_this_thread() {
    if HOOKED.get() {
        return;
    }
    // SAFETY: a hook for this thread only.
    let hook = unsafe {
        SetWindowsHookExW(
            WH_CBT,
            refuse_activation,
            std::ptr::null_mut(),
            GetCurrentThreadId(),
        )
    };
    HOOKED.set(!hook.is_null());
}

fn quiet(hwnd: usize) {
    QUIET.with_borrow_mut(|q| {
        if !q.contains(&hwnd) {
            q.push(hwnd);
        }
    });
}

/// Keep the window `handle`, about to be shown, from becoming the active
/// window: the keyboard stays where it is. Views activates every window it
/// shows normally, and CEF has no inactive show; a new window is also
/// activated while it is made (`create_inactive`). So a hook on this thread
/// refuses activations until a click activates the window, or
/// `let_activate` lets it. Nothing changes for the window that has the
/// keyboard.
pub fn keep_inactive(handle: cef::sys::cef_window_handle_t) {
    let hwnd = handle.0.cast::<c_void>();
    // SAFETY: a plain read for this thread, which owns the window.
    if hwnd.is_null() || unsafe { GetActiveWindow() } == hwnd {
        return;
    }
    hook_this_thread();
    quiet(hwnd as usize);
}

/// Run `create`, which makes a window, keeping it from becoming the active
/// one from the start (`keep_inactive`): it would take the keyboard while
/// it is made, before it is shown or even when it stays hidden. Windows
/// made with it (of its page) are kept too, which is all the same for them.
pub fn create_inactive(create: impl FnOnce()) {
    hook_this_thread();
    CREATING.set(true);
    create();
    CREATING.set(false);
}

/// Run `f`, keeping the keyboard in the window that has it: no other
/// window of this thread becomes the active one meanwhile, as one that is
/// made or shown would (`keep_inactive`). Unlike `keep_inactive` nothing
/// stays refused after `f`: the windows can be activated on purpose later.
pub fn keep_keyboard<R>(f: impl FnOnce() -> R) -> R {
    hook_this_thread();
    let before = HOLDING.replace(true);
    let result = f();
    HOLDING.set(before);
    result
}

/// Let the window `handle` become the active one again (`keep_inactive`):
/// before it is activated on purpose.
pub fn let_activate(handle: cef::sys::cef_window_handle_t) {
    let hwnd = handle.0 as usize;
    QUIET.with_borrow_mut(|q| q.retain(|&w| w != hwnd));
}

const WM_NCLBUTTONDOWN: u32 = 0x00A1;
/// The hit test's answer for a title bar.
const HTCAPTION: usize = 2;

/// Let the pointer that is pressed now move the window `handle`, as a press
/// on its title bar would: the press went to one of the frame's own windows
/// over it (the floating top bar), which lets go of the pointer first.
pub fn drag_window(handle: cef::sys::cef_window_handle_t) {
    let hwnd = handle.0.cast::<c_void>();
    if hwnd.is_null() {
        return;
    }
    // SAFETY: plain calls from the UI thread, which owns both windows.
    unsafe {
        ReleaseCapture();
        PostMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION, 0);
    }
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateRoundRectRgn(x1: i32, y1: i32, x2: i32, y2: i32, w: i32, h: i32) -> *mut c_void;
}

const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
const DWMWA_BORDER_COLOR: u32 = 34;
/// Windows 11 only, as `0x00BBGGRR`.
const DWMWA_CAPTION_COLOR: u32 = 35;
const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;
/// No backdrop: DWM paints nothing of its own behind the window's content.
const DWMSBT_NONE: u32 = 1;
const DWMWCP_DONOTROUND: u32 = 1;
/// Windows' own radius (8 px); the only other choice is 4 px.
const DWMWCP_ROUND: u32 = 2;
/// Corner radius of a page, in points at 100 % scaling (as on macOS).
const PAGE_RADIUS: i32 = 10;
const DWMWA_COLOR_NONE: u32 = 0xFFFF_FFFE;
/// The line around a floating window, as `0x00BBGGRR`: a grey just lighter
/// than a dark window or just darker than a light one, so it shows on the
/// page below without looking drawn on.
const FLOATING_BORDER_DARK: u32 = 0x0036_3636;
const FLOATING_BORDER_LIGHT: u32 = 0x00CF_CFCF;

/// The colour of the frame around the pages, as `0x00BBGGRR`: what a new
/// page window takes for its own frame (`match_frame`).
static FRAME_COLOR: AtomicU32 = AtomicU32::new(colorref(0xFF1B_1B1E));
/// The line a floating window gets, for the frame's colour.
static FLOATING_BORDER: AtomicU32 = AtomicU32::new(FLOATING_BORDER_DARK);

/// The frame around the pages is light (Settings → Appearance → Color
/// mode): what is drawn on it is dark.
pub(crate) fn frame_is_light() -> bool {
    // The swap of red and blue undoes itself.
    crate::color_mode::is_light(colorref(FRAME_COLOR.load(Ordering::Relaxed)))
}

/// `0xAARRGGBB` as the `0x00BBGGRR` Windows wants.
const fn colorref(argb: u32) -> u32 {
    ((argb & 0xFF) << 16) | (argb & 0xFF00) | ((argb >> 16) & 0xFF)
}

/// The frame around the pages changed its colour to `argb`: the page
/// windows `pages`, the floating windows `floating`, the dividers' grips
/// and the windows made from now on follow.
pub fn set_frame_color(
    argb: u32,
    pages: impl IntoIterator<Item = cef::sys::cef_window_handle_t>,
    floating: impl IntoIterator<Item = cef::sys::cef_window_handle_t>,
) {
    let flipped = frame_is_light() != crate::color_mode::is_light(argb);
    FRAME_COLOR.store(colorref(argb), Ordering::Relaxed);
    if flipped {
        dividers::repaint();
    }
    let border = if crate::color_mode::is_light(argb) {
        FLOATING_BORDER_LIGHT
    } else {
        FLOATING_BORDER_DARK
    };
    FLOATING_BORDER.store(border, Ordering::Relaxed);
    for page in pages {
        match_frame(page);
    }
    for window in floating {
        set(window, DWMWA_BORDER_COLOR, border);
    }
}

/// Give a page window's own frame the colour of the frame around the pages.
///
/// On Windows 11 a page showed white in its cut-off corners and as a line
/// along its top edge (issue 239). Taken to be the frame the window still
/// has to Windows without a title bar: DWM draws it behind the page, white
/// unless told a colour, and the page's region does not cut it. In the
/// colour around the page it does not show.
fn match_frame(handle: cef::sys::cef_window_handle_t) {
    set(
        handle,
        DWMWA_CAPTION_COLOR,
        FRAME_COLOR.load(Ordering::Relaxed),
    );
}

fn set(handle: cef::sys::cef_window_handle_t, attribute: u32, value: u32) {
    if handle.0.is_null() {
        return;
    }
    // SAFETY: CEF hands us a live HWND; DWM copies the four bytes of `value`
    // during the call. An attribute Windows 10 does not know only fails.
    unsafe {
        DwmSetWindowAttribute(
            handle.0.cast(),
            attribute,
            (&raw const value).cast(),
            u32::BITS / 8,
        );
    }
}

/// Give a frameless window rounded corners, so it floats inside the frame
/// (the counterpart of `mac::round_window_corners`).
///
/// A floating window (`shadow`: palette, mini window, sidebar over the page)
/// is rounded by DWM: Windows 11 only and at its own radius, with a line
/// around it; DWM adds a shadow to such windows itself. A page gets no
/// shadow: it would darken the chrome around the page, more so while the
/// page is the active window. So a page is cut round with a window region
/// instead (`clip_page`), which DWM neither rounds nor shades.
///
/// The region cuts what Chromium draws, but not the backdrop Windows 11
/// fills such a window with first (light or dark grey, as the system's
/// appearance): in the corners that backdrop would show instead of the
/// frame, so a page has none.
pub fn round_window_corners(handle: cef::sys::cef_window_handle_t, shadow: bool) {
    if shadow {
        set(handle, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND);
        set(
            handle,
            DWMWA_BORDER_COLOR,
            FLOATING_BORDER.load(Ordering::Relaxed),
        );
    } else {
        set(handle, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND);
        set(handle, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE);
        match_frame(handle);
        set(handle, DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_NONE);
        clip_page(handle, PAGE_RADIUS);
    }
}

/// Whether Ctrl (`primary` or `ctrl`) and Alt, as asked, are held right
/// now. Windows is asked: a key-up can go where no Chromium browser of ours
/// sees it (a WebView2 page, another app), so the last key event we saw may
/// still say "held".
pub fn modifiers_held(primary: bool, ctrl: bool, alt: bool) -> bool {
    const VK_CONTROL: i32 = 0x11;
    const VK_MENU: i32 = 0x12;
    // SAFETY: a plain query; the high bit says the key is down.
    let down = |key| unsafe { GetAsyncKeyState(key) } < 0;
    (!(primary || ctrl) || down(VK_CONTROL)) && (!alt || down(VK_MENU))
}

/// The index of a window's owner for `SetWindowLongPtrW`.
const GWLP_HWNDPARENT: i32 = -8;

/// Make the page window `child` a window of the frame `frame`, as the
/// pages made for tabs are from the start (the counterpart of
/// `mac::attach_child`). A mini window is nobody's; turned into a tab it
/// must go with the frame: minimised with it, above it, and without a
/// button of its own in the taskbar.
pub fn attach_child(frame: cef::sys::cef_window_handle_t, child: cef::sys::cef_window_handle_t) {
    if frame.0.is_null() || child.0.is_null() {
        return;
    }
    // SAFETY: two live windows of this process; Windows only notes the owner.
    unsafe { SetWindowLongPtrW(child.0.cast(), GWLP_HWNDPARENT, frame.0 as isize) };
}

/// A frameless window that stays a plain rectangle (the device bar above a
/// page): Windows 11 would round it and draw a line around it.
pub fn square_window(handle: cef::sys::cef_window_handle_t) {
    set(handle, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND);
    set(handle, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE);
}

/// Cut a page's window to a rounded rectangle of its present size, its
/// corners of `radius` points at 100 % scaling; 0 leaves it whole. The
/// region does not follow the window: call again after every resize.
pub fn clip_page(handle: cef::sys::cef_window_handle_t, radius: i32) {
    if handle.0.is_null() {
        return;
    }
    let hwnd = handle.0.cast::<c_void>();
    let mut rect = [0i32; 4];
    // SAFETY: CEF hands us a live HWND; `rect` is the four `i32` of a RECT.
    // The system owns the region once `SetWindowRgn` took it.
    unsafe {
        if GetWindowRect(hwnd, &raw mut rect) == 0 {
            return;
        }
        let (width, height) = (rect[2] - rect[0], rect[3] - rect[1]);
        let dpi = i32::try_from(GetDpiForWindow(hwnd)).unwrap_or(96).max(96);
        let diameter = 2 * radius * dpi / 96;
        if diameter == 0 {
            SetWindowRgn(hwnd, std::ptr::null_mut(), 1);
        } else {
            // The region's right and bottom edges are exclusive, and a
            // round rectangle's are drawn one pixel inside them.
            let region = CreateRoundRectRgn(0, 0, width + 1, height + 1, diameter, diameter);
            if !region.is_null() {
                SetWindowRgn(hwnd, region, 1);
            }
        }
    }
    // The outline of a split's focused page is a window of its own.
    layers::follow_ring(hwnd);
}

#[cfg(test)]
mod tests {
    use super::colorref;

    #[test]
    fn a_colour_turns_into_blue_green_red_without_alpha() {
        assert_eq!(colorref(0xFF11_2233), 0x0033_2211);
    }
}
