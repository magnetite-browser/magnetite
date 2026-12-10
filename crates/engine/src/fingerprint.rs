//! Protection against fingerprinting (`tracking-protection.md`): websites
//! in a protected profile read a canvas, rendered audio and a few facts
//! about the computer back a little changed, differently for every website,
//! every profile and every run, so they cannot recognize the browser by
//! them. Magnetite's CEF does the work (`magnetite/patches/
//! fingerprint-protection.md` there); here a profile asks for it.

use cef::RequestContext;

/// The preference of Magnetite's CEF that a profile asks with. Chromium
/// reads it when it starts a process for one of the profile's pages.
const PREF: &str = "magnetite.fingerprint_protection";

/// Ask for the protection in `ctx`, before its first page. Nothing with a
/// CEF that does not have it.
pub(crate) fn protect(ctx: &RequestContext) {
    if !crate::cef_app::can_protect_fingerprints() {
        return;
    }
    if !crate::autofill::set_bool_pref(ctx, PREF, true) {
        crate::trace("cannot ask for protection against fingerprinting");
    }
}
