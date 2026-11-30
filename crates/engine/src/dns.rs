//! Where website addresses are looked up. Chromium brings a DNS client of
//! its own, and in its default Secure DNS mode ("automatic") it switches to
//! DNS over HTTPS by itself where the system's DNS server offers it. Both
//! can be left out, so every lookup goes to the system's resolver, which
//! follows the hosts file, VPNs, per-domain resolvers and DNS profiles, and
//! keeps its own cache. Two preferences of Chromium's whole program (its
//! local state), not of a profile.

use cef::*;

use crate::autofill::{reset_pref, set_bool_pref, set_string_pref};
use crate::engine::Engine;

/// Chromium's own DNS client.
const BUILT_IN_CLIENT: &str = "async_dns.enabled";
/// Chromium's Secure DNS mode: "off", "automatic" or "secure".
const SECURE_DNS_MODE: &str = "dns_over_https.mode";

/// Look up addresses with the system's resolver only (`on`), or as Chromium
/// does by default. Counts at once: Chromium hands the change to its network
/// service, which forgets the addresses it has looked up. It still keeps
/// what the system answers for up to a minute; Chromium cannot be told not
/// to. Runs on the UI thread, once the engine is ready.
pub fn set_system_dns(on: bool) {
    let Some(prefs) = preference_manager_get_global() else {
        return;
    };
    let set = if on {
        set_bool_pref(&prefs, BUILT_IN_CLIENT, false)
            & set_string_pref(&prefs, SECURE_DNS_MODE, Some("off"))
    } else {
        reset_pref(&prefs, BUILT_IN_CLIENT) & reset_pref(&prefs, SECURE_DNS_MODE)
    };
    if !set {
        crate::trace("cannot choose where addresses are looked up");
    }
}

impl Engine {
    /// Forget every address Chromium has looked up, in every profile, and
    /// close the connections it has open, so each site is looked up anew. A
    /// request under way at that moment fails. `system_dns`: the setting as
    /// it is (`set_system_dns`).
    pub fn clear_dns_cache(&self, system_dns: bool) {
        // Chromium has no call that empties its cache of addresses, but it
        // empties it whenever its DNS configuration changes: change the
        // Secure DNS mode for a moment, and set it back.
        if let Some(prefs) = preference_manager_get_global() {
            let other = if system_dns { "automatic" } else { "off" };
            set_string_pref(&prefs, SECURE_DNS_MODE, Some(other));
        }
        set_system_dns(system_dns);
        // An open connection keeps the address it was made to.
        let contexts: Vec<RequestContext> = self.lock().contexts.values().cloned().collect();
        for ctx in request_context_get_global_context()
            .into_iter()
            .chain(contexts)
        {
            ctx.close_all_connections(Some(&mut Closed::new()));
        }
    }
}

// Nothing is left to do once a context's connections are closed, but CEF
// needs a callback all the same: although its header calls it optional, it
// calls a missing one and crashes.
wrap_completion_callback! {
    struct Closed;
    impl CompletionCallback {}
}
