//! Where website addresses are looked up. Chromium brings a DNS client of
//! its own, and in its default Secure DNS mode ("automatic") it switches to
//! DNS over HTTPS by itself where the system's DNS server offers it. Both
//! can be left out, so every lookup goes to the system's resolver, which
//! follows the hosts file, VPNs, per-domain resolvers and DNS profiles, and
//! keeps its own cache. Two preferences of Chromium's whole program (its
//! local state), not of a profile.

use cef::*;

use crate::autofill::{reset_pref, set_bool_pref, set_string_pref};

/// Chromium's own DNS client.
const BUILT_IN_CLIENT: &str = "async_dns.enabled";
/// Chromium's Secure DNS mode: "off", "automatic" or "secure".
const SECURE_DNS_MODE: &str = "dns_over_https.mode";
/// What Magnetite's CEF takes as "empty the caches of host names" on the
/// global preferences (`cef_app::can_clear_host_caches`); no preference.
const CLEAR_HOST_CACHES: &str = "magnetite.clear_host_caches";

/// Look up addresses with the system's resolver only (`on`), or as Chromium
/// does by default. Counts at once: Chromium hands the change to its network
/// service, which forgets the addresses it has looked up. It still keeps
/// what the system answers for up to a minute; Chromium cannot be told not
/// to. Off sets both preferences back to Chromium's own values, so call it
/// only when the setting changes: a user may have chosen a Secure DNS mode
/// on Chromium's settings page. False when Chromium refused either
/// preference. Runs on the UI thread, once the engine is ready.
pub fn set_system_dns(on: bool) -> bool {
    let Some(prefs) = preference_manager_get_global() else {
        return false;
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
    set
}

/// Forget every address Chromium has looked up, in every profile, so each
/// site is looked up again when it next connects. A connection in use (a
/// download) keeps the address it was made to until it closes. False when
/// Chromium refused. Runs on the UI thread, once the engine is ready.
pub fn clear_dns_cache() -> bool {
    let Some(prefs) = preference_manager_get_global() else {
        return false;
    };
    if crate::cef_app::can_clear_host_caches() {
        // Not a preference: Magnetite's CEF empties every network context's
        // cache of host names and closes its idle connections.
        return set_bool_pref(&prefs, CLEAR_HOST_CACHES, true);
    }
    // Without that, change the Secure DNS mode for a moment, then put back
    // what was there: Chromium empties its caches whenever its DNS
    // configuration changes. Where policy keeps Secure DNS off whatever the
    // mode, nothing changes, and this cannot tell.
    let Some(before) = secure_dns_mode(&prefs) else {
        return false;
    };
    let other = if before == "off" { "automatic" } else { "off" };
    let mut set = set_string_pref(&prefs, SECURE_DNS_MODE, Some(other));
    // Chromium's own value, unless the mode was a choice: of
    // `set_system_dns`, or of the user on Chromium's settings page.
    set &= reset_pref(&prefs, SECURE_DNS_MODE);
    if secure_dns_mode(&prefs).as_deref() != Some(before.as_str()) {
        set &= set_string_pref(&prefs, SECURE_DNS_MODE, Some(&before));
    }
    set
}

/// Chromium's Secure DNS mode as it is now.
fn secure_dns_mode(prefs: &PreferenceManager) -> Option<String> {
    let value = prefs.preference(Some(&CefString::from(SECURE_DNS_MODE)))?;
    Some(CefString::from(&value.string()).to_string())
}
