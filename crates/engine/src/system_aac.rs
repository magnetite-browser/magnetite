//! AAC on Linux, by the system's own decoder.
//!
//! Magnetite's engine carries no AAC decoder: its `FFmpeg` hands AAC to the
//! libavcodec installed on the system and loads that library when the first
//! AAC stream comes. A page's process cannot open files by then. So the
//! library is loaded here, in the process that pages are forked from, before
//! its sandbox starts; the engine then finds it loaded.

use std::ffi::CStr;

/// The libraries the engine's decoder can use, newest first (`FFmpeg` 9 to 4):
/// the names and the order of `libavcodec/systemaacdec.c` in the engine's
/// `FFmpeg`, so that both pick the same one.
const LIBRARIES: [&CStr; 6] = [
    c"libavcodec.so.63",
    c"libavcodec.so.62",
    c"libavcodec.so.61",
    c"libavcodec.so.60",
    c"libavcodec.so.59",
    c"libavcodec.so.58",
];

/// Loads the system's libavcodec, if there is one, for the rest of the
/// process's life and for every process forked from it. Without one, pages
/// are told that AAC does not play and pick another format where they can.
pub fn preload() {
    for name in LIBRARIES {
        // SAFETY: `name` is a valid C string. The handle is kept open on
        // purpose, so it is never passed to `dlclose`.
        let library = unsafe { libc::dlopen(name.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL) };
        if !library.is_null() {
            return;
        }
    }
}
