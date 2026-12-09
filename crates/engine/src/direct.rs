//! Which of the computer's addresses a page's direct connections may use
//! (WebRTC: calls, files sent from browser to browser). Chromium tries
//! every network the computer is on, so a site can learn an address the
//! rest of the browser never shows it: the one behind a VPN. Limited, a
//! direct connection takes the route the browser's other traffic takes and
//! names no address of the local network (`tracking-protection.md`).

use cef::*;

use crate::engine::Engine;

/// Chromium's preference for it, per profile.
const POLICY: &str = "webrtc.ip_handling_policy";
/// Its value for "the default route only, no local addresses".
const DEFAULT_ROUTE_ONLY: &str = "default_public_interface_only";

/// Limit the direct connections of `ctx`'s profile, or leave them to
/// Chromium's own choice.
pub(crate) fn apply(ctx: &RequestContext, limited: bool) -> bool {
    crate::autofill::set_string_pref(ctx, POLICY, limited.then_some(DEFAULT_ROUTE_ONLY))
}

impl Engine {
    /// Limit direct connections from now on, or stop: in every profile that
    /// exists and in those made later (`prepare_context`). A connection a
    /// page has open keeps its addresses.
    pub fn set_direct_connections_limited(&self, limited: bool) {
        let contexts: Vec<RequestContext> = {
            let mut inner = self.lock();
            inner.direct_connections_limited = limited;
            inner.contexts.values().cloned().collect()
        };
        for ctx in request_context_get_global_context()
            .into_iter()
            .chain(contexts)
        {
            if !apply(&ctx, limited) {
                crate::trace("cannot set the direct connection preference");
            }
        }
    }
}
