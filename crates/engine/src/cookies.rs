//! Third-party cookies: the cookies of a site whose frame or file is part of
//! another site's page (an ad, a share button, an embedded video). Chromium
//! allows them unless a profile blocks them, so a tracker embedded in many
//! sites recognises the same visitor on each. Magnetite blocks them in every
//! profile while the user's settings say so (`tracking-protection.md`).
//!
//! Blocked, two parts of Chromium start to act as well: a frame can ask
//! for its cookies through the Storage Access API (a prompt,
//! `prompts.rs`), and bounce tracking mitigation clears the data of sites
//! that only ever pass the user on without being used.

use cef::*;

use crate::engine::Engine;

/// Chromium's `CookieControlsMode`, an integer.
const MODE: &str = "profile.cookie_controls_mode";
/// `CookieControlsMode::kBlockThirdParty`.
const BLOCK_THIRD_PARTY: i32 = 1;

/// Block third-party cookies in `ctx`, or let Chromium's own default
/// (allowed) count again. False if Chromium refused (a context that is not
/// initialised yet refuses; it gets this in `prepare_context`).
pub(crate) fn apply(ctx: &RequestContext, block: bool) -> bool {
    if block {
        crate::autofill::set_int_pref(ctx, MODE, BLOCK_THIRD_PARTY)
    } else {
        crate::autofill::reset_pref(ctx, MODE)
    }
}

impl Engine {
    /// Block third-party cookies from now on, or allow them: in every
    /// profile that exists, and in those made later. Open pages follow at
    /// once; what was set before stays until a page sets it again.
    pub fn set_third_party_cookies_blocked(&self, block: bool) {
        let contexts: Vec<RequestContext> = {
            let mut inner = self.lock();
            inner.block_third_party_cookies = block;
            inner.contexts.values().cloned().collect()
        };
        for ctx in request_context_get_global_context()
            .into_iter()
            .chain(contexts)
        {
            if !apply(&ctx, block) {
                crate::trace("cannot set the third-party cookie preference");
            }
        }
    }
}
