//! Protection against fingerprinting (`tracking-protection.md`): websites
//! in a protected profile read a canvas, rendered audio and a few facts
//! about the computer back a little changed, differently for every website,
//! every profile and every run, so a script that takes them as they are
//! cannot recognize the browser by them. Magnetite's CEF does the work
//! (`magnetite/patches/fingerprint-protection.md` there); here a profile
//! asks for it.

use cef::RequestContext;

/// The preference of Magnetite's CEF that a profile asks with. Chromium
/// reads it when it starts a process for one of the profile's pages.
const PREF: &str = "magnetite.fingerprint_protection";

/// Tell `ctx` whether its websites get the protection, before its first
/// page. Both ways, as a profile on disk keeps what it was told last.
/// Nothing with a CEF that does not have it.
pub(crate) fn apply(ctx: &RequestContext, protected: bool) {
    if !crate::cef_app::can_protect_fingerprints() {
        return;
    }
    if !crate::autofill::set_bool_pref(ctx, PREF, protected) {
        crate::trace("cannot set protection against fingerprinting");
    }
}
