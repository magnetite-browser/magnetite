//! The windows a page's window owns, hidden and shown with it.
//!
//! Windows does not hide owned windows with their owner: an extension's
//! popup anchored to the Chrome toolbar inside pages, a bubble or the page's
//! status bubble would stay on screen, below or over the page that comes to
//! the front, and keep running (issue 640). Chromium's floating extension
//! popups hide themselves with their page
//! (`magnetite_extension_popup_windows.patch`), before these run, so they
//! are left to it.

use std::cell::RefCell;
use std::ffi::c_void;

#[link(name = "user32")]
unsafe extern "system" {
    fn EnumThreadWindows(
        thread: u32,
        each: unsafe extern "system" fn(*mut c_void, isize) -> i32,
        data: isize,
    ) -> i32;
    fn GetWindowThreadProcessId(hwnd: *mut c_void, pid: *mut u32) -> u32;
    fn GetWindow(hwnd: *mut c_void, cmd: u32) -> *mut c_void;
    fn IsWindowVisible(hwnd: *mut c_void) -> i32;
    fn IsWindow(hwnd: *mut c_void) -> i32;
    fn ShowWindow(hwnd: *mut c_void, cmd: i32) -> i32;
}

const GW_OWNER: u32 = 4;
const SW_HIDE: i32 = 0;
const SW_SHOWNA: i32 = 8;

thread_local! {
    /// By page window: the windows of it `hide_owned` hid.
    static HIDDEN: RefCell<Vec<(usize, Vec<usize>)>> = const { RefCell::new(Vec::new()) };
}

/// Hide the windows that page window `owner`, hidden, owns and that are
/// still shown; `show_owned` shows them again. Called at every hide, also
/// of a page hidden before (each present hides every background page).
pub fn hide_owned(owner: cef::sys::cef_window_handle_t) {
    let owner = owner.0 as usize;
    if owner == 0 {
        return;
    }
    unsafe extern "system" fn each(hwnd: *mut c_void, data: isize) -> i32 {
        // SAFETY: `data` is the `(owner, found)` below, alive for the call.
        let (owner, found) = unsafe { &mut *(data as *mut (usize, Vec<usize>)) };
        // SAFETY: plain queries of a window of this thread.
        if unsafe { GetWindow(hwnd, GW_OWNER) } as usize == *owner
            && unsafe { IsWindowVisible(hwnd) } != 0
        {
            found.push(hwnd as usize);
        }
        1
    }
    let mut found: (usize, Vec<usize>) = (owner, Vec::new());
    // SAFETY: the windows of the page's thread (this one), enumerated
    // synchronously; `found` outlives the call.
    unsafe {
        let thread = GetWindowThreadProcessId(owner as *mut c_void, std::ptr::null_mut());
        EnumThreadWindows(thread, each, std::ptr::from_mut(&mut found) as isize);
    }
    for &hwnd in &found.1 {
        // SAFETY: a live window of this thread.
        unsafe { ShowWindow(hwnd as *mut c_void, SW_HIDE) };
    }
    HIDDEN.with_borrow_mut(|hidden| {
        // Page windows closed while hidden are forgotten here too.
        // SAFETY: `IsWindow` only checks the handle.
        hidden.retain(|&(o, _)| o == owner || unsafe { IsWindow(o as *mut c_void) } != 0);
        // A page hidden again keeps the windows its first hide took.
        match hidden.iter_mut().find(|(o, _)| *o == owner) {
            Some((_, windows)) => {
                for hwnd in found.1 {
                    if !windows.contains(&hwnd) {
                        windows.push(hwnd);
                    }
                }
            }
            None if !found.1.is_empty() => hidden.push(found),
            None => {}
        }
    });
}

/// Show again, without activating them, the windows `hide_owned` hid of
/// page window `owner`, shown again just now; those closed meanwhile are
/// gone, and a handle Windows gave to another window since is no longer
/// owned by the page.
pub fn show_owned(owner: cef::sys::cef_window_handle_t) {
    let owner = owner.0 as usize;
    let windows = HIDDEN.with_borrow_mut(|hidden| {
        let at = hidden.iter().position(|&(o, _)| o == owner)?;
        Some(hidden.swap_remove(at).1)
    });
    for hwnd in windows.into_iter().flatten() {
        let hwnd = hwnd as *mut c_void;
        // SAFETY: `IsWindow` first: the handle may be gone.
        if unsafe { IsWindow(hwnd) } != 0 && unsafe { GetWindow(hwnd, GW_OWNER) } as usize == owner
        {
            unsafe { ShowWindow(hwnd, SW_SHOWNA) };
        }
    }
}
