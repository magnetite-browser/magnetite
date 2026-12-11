//! Sites whose pages may use third-party cookies while they are blocked
//! everywhere else (`cookies.rs`), and the sign that a page needs them.
//!
//! An allowed site is one of Chromium's own exceptions: a cookie setting
//! that lets every site's cookies through while a page of the allowed site
//! is the one in the tab (the pattern pair `*,[*.]site`, `*,192.0.2.1` for
//! an address), as Chromium's own "allowed to use third-party cookies" list
//! holds them. CEF's call for
//! content settings cannot name that pattern, so the profile's list of
//! cookie exceptions is written as a preference; entries of other shapes in
//! it stay as they are.
//!
//! The sign: a page loads data from another site (what its scripts ask
//! for), the answer is a refusal (401 or 403), and the
//! profile holds cookies of that address meant to be sent from other sites
//! (`SameSite=None`), which the block held back. The app hears of it
//! (`EngineEvent::CrossSiteCookiesWanted`) and offers to allow the page's
//! site.

use std::collections::BTreeSet;
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

use cef::*;

use crate::engine::Engine;
use crate::events::{ContentId, EngineEvent};
use crate::sitedata::{host_of_origin, is_public_suffix, origin_of, registrable_domain};

/// Chromium's cookie exceptions, by pattern pair (`"<cookie's site>,<site
/// of the page>"`).
const EXCEPTIONS: &str = "profile.content_settings.exceptions.cookies";
/// How an allowed site's pattern pair starts: any cookie, on the pages
/// named after it (`pattern`).
const ANY_COOKIE_ON: &str = "*,";
/// `CONTENT_SETTING_ALLOW`.
const ALLOW: i32 = 1;

/// The allowed sites, for the network thread.
static ALLOWED: RwLock<BTreeSet<String>> = RwLock::new(BTreeSet::new());
/// Third-party cookies are blocked (`Engine::set_third_party_cookies_blocked`),
/// as at first.
static BLOCKING: AtomicBool = AtomicBool::new(true);

pub(crate) fn set_blocking(block: bool) {
    BLOCKING.store(block, Ordering::Relaxed);
}

fn allowed(site: &str) -> bool {
    ALLOWED.read().is_ok_and(|sites| sites.contains(site))
}

/// The site of the web page or request at `url` that third-party cookies
/// can be allowed on: `None` for any other address, and for a host that is
/// a public suffix itself (`github.io`), whose pattern would take in all
/// its tenants (`pattern`). From the whole host: without its `www.` the
/// tenant `www.github.io` would be the suffix.
pub fn cookie_site_of(url: &str) -> Option<String> {
    let origin = origin_of(url)?;
    let host = host_of_origin(&origin);
    (!is_public_suffix(host)).then(|| registrable_domain(host))
}

/// Give `ctx` the allowed sites (`set_cross_site_cookie_sites`). False if
/// Chromium refused (a context that is not initialised yet does; it gets
/// them in `prepare_context`).
pub(crate) fn apply(ctx: &RequestContext) -> bool {
    let sites = ALLOWED.read().map(|s| s.clone()).unwrap_or_default();
    let name = CefString::from(EXCEPTIONS);
    let held = (ctx.preference(Some(&name)))
        .and_then(|v| v.dictionary())
        .and_then(|d| d.copy(0));
    let Some(mut exceptions) = held.or_else(dictionary_value_create) else {
        return false;
    };
    let mut keys = CefStringList::new();
    exceptions.keys(Some(&mut keys));
    for key in crate::client::strings(&mut keys) {
        let gone = (key.strip_prefix(ANY_COOKIE_ON))
            .and_then(site_of_pattern)
            .is_some_and(|site| !sites.contains(&site));
        if gone {
            exceptions.remove(Some(&CefString::from(key.as_str())));
        }
    }
    for site in &sites {
        let Some(mut entry) = dictionary_value_create() else {
            return false;
        };
        entry.set_int(Some(&CefString::from("setting")), ALLOW);
        let key = format!("{ANY_COOKIE_ON}{}", pattern(site));
        exceptions.set_dictionary(Some(&CefString::from(key.as_str())), Some(&mut entry));
    }
    let Some(mut value) = value_create() else {
        return false;
    };
    value.set_dictionary(Some(&mut exceptions));
    // Not empty: see `autofill::set_bool_pref`.
    let mut error = CefString::from(" ");
    ctx.set_preference(Some(&name), Some(&mut value), Some(&mut error)) != 0
}

/// Chromium's pattern for the pages of `site`: a name with its subdomains,
/// an address alone (an IP version 6 one in brackets).
fn pattern(site: &str) -> String {
    match site.parse::<IpAddr>() {
        Ok(IpAddr::V4(_)) => site.to_owned(),
        Ok(IpAddr::V6(_)) => format!("[{site}]"),
        Err(_) => format!("[*.]{site}"),
    }
}

/// The site whose pages `pattern` names, if `pattern` is one `pattern()`
/// makes.
fn site_of_pattern(pattern: &str) -> Option<String> {
    let site = (pattern.strip_prefix("[*.]"))
        .or_else(|| pattern.strip_prefix('[')?.strip_suffix(']'))
        .unwrap_or(pattern);
    (self::pattern(site) == pattern).then(|| site.to_owned())
}

impl Engine {
    /// Let the pages of `sites` (registrable domains) use third-party
    /// cookies while they are blocked: in every profile that exists, and in
    /// those made later. Pages that are open get them with their next
    /// requests.
    pub fn set_cross_site_cookie_sites(&self, sites: impl IntoIterator<Item = String>) {
        if let Ok(mut allowed) = ALLOWED.write() {
            *allowed = sites.into_iter().collect();
        }
        let contexts: Vec<RequestContext> = self.lock().contexts.values().cloned().collect();
        for ctx in request_context_get_global_context()
            .into_iter()
            .chain(contexts)
        {
            if !apply(&ctx) {
                crate::trace("cannot set the sites allowed cross-site cookies");
            }
        }
    }
}

/// `then` (Magnetite's own handler for `request`, if any), guarded: CEF
/// reads the cookies of a request that has a handler itself, past the
/// third-party block and every other cookie setting, so the header it adds
/// comes off again and Chromium adds its own. While third-party cookies are
/// blocked, a page's requests for data from another site are watched as
/// well, unless the page's site is allowed them: a refusal may be the
/// block's doing (`check`). The outermost handler: CEF asks only it about
/// redirects and answers.
pub(crate) fn guard(
    browser: Option<&Browser>,
    request: Option<&Request>,
    then: Option<ResourceRequestHandler>,
) -> Option<ResourceRequestHandler> {
    let watch = watched(browser, request);
    if then.is_none() && watch.is_none() {
        return None;
    }
    Some(Guard::new(watch, then))
}

/// The site of `browser`'s page when `request` is one for data from
/// another site that the block may keep cookies from. The page's site is
/// the one the request's cookies are judged by; a frame of another site's
/// requests have none, so there it is the main frame's (which, right after
/// a page loads, may have no address yet or still the last page's).
fn watched(browser: Option<&Browser>, request: Option<&Request>) -> Option<String> {
    if !BLOCKING.load(Ordering::Relaxed) {
        return None;
    }
    let (browser, request) = (browser?, request?);
    if request.resource_type() != ResourceType::XHR {
        return None;
    }
    let page = cookie_site_of(&CefString::from(&request.first_party_for_cookies()).to_string())
        .or_else(|| cookie_site_of(&CefString::from(&browser.main_frame()?.url()).to_string()))?;
    // Any other site, a public suffix too: only the page's site is allowed.
    let origin = origin_of(&CefString::from(&request.url()).to_string())?;
    let target = registrable_domain(host_of_origin(&origin));
    (page != target && !allowed(&page)).then_some(page)
}

/// `request` without the cookie header, if it has one. The headers go
/// through CEF's C calls for string maps: cef-rs's iterator keeps the
/// copies CEF hands out, and its drop empties a map without freeing it, a
/// leak with every request (`client::strings` reads lists so for the same
/// reason).
fn without_cookies(request: &Request) {
    let cookie = CefString::from(&request.header_by_name(Some(&CefString::from(COOKIE))));
    if cookie.to_string().is_empty() {
        return;
    }
    let mut headers = CefStringMultimap::new();
    request.header_map(Some(&mut headers));
    let mut kept = CefStringMultimap::new();
    for (name, value) in entries(&mut headers) {
        if !name.eq_ignore_ascii_case(COOKIE) {
            kept.append(&name, &value);
        }
    }
    request.set_header_map(Some(&mut kept));
    free(headers);
    free(kept);
}

/// The entries of `map` in order, each copy CEF hands out cleared again.
fn entries(map: &mut CefStringMultimap) -> Vec<(String, String)> {
    let raw: *mut sys::_cef_string_multimap_t = map.into();
    if raw.is_null() {
        return Vec::new();
    }
    let text = |s: &sys::cef_string_t| {
        if s.str_.is_null() {
            return String::new();
        }
        // SAFETY: CEF's string: `length` UTF-16 units at `str_`.
        String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(s.str_, s.length) })
    };
    // SAFETY: `raw` is a live map; an all-zero cef_string_t is the
    // documented empty string.
    unsafe {
        (0..sys::cef_string_multimap_size(raw))
            .filter_map(|index| {
                let mut key: sys::cef_string_t = std::mem::zeroed();
                let mut value: sys::cef_string_t = std::mem::zeroed();
                let found = sys::cef_string_multimap_key(raw, index, &mut key) != 0
                    && sys::cef_string_multimap_value(raw, index, &mut value) != 0;
                let entry = found.then(|| (text(&key), text(&value)));
                sys::cef_string_utf16_clear(&mut key);
                sys::cef_string_utf16_clear(&mut value);
                entry
            })
            .collect()
    }
}

/// Free a map `CefStringMultimap::new` made (cef-rs's drop only empties it).
fn free(mut map: CefStringMultimap) {
    let raw: *mut sys::_cef_string_multimap_t = (&mut map).into();
    if !raw.is_null() {
        // SAFETY: the map is ours and not used again; `forget` keeps
        // cef-rs's drop off the freed map.
        unsafe { sys::cef_string_multimap_free(raw) };
    }
    std::mem::forget(map);
}

const COOKIE: &str = "Cookie";

// Takes CEF's cookie header off and watches for refusals (`guard`), then
// does what `then` would have done with the request.
wrap_resource_request_handler! {
    struct Guard {
        // The site of the page, for a request that is watched.
        watch: Option<String>,
        then: Option<ResourceRequestHandler>,
    }
    impl ResourceRequestHandler {
        fn on_before_resource_load(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            callback: Option<&mut Callback>,
        ) -> ReturnValue {
            if let Some(request) = request.as_deref() {
                without_cookies(request);
            }
            match &self.then {
                Some(then) => then.on_before_resource_load(browser, frame, request, callback),
                None => ReturnValue::CONTINUE,
            }
        }

        fn on_resource_redirect(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            response: Option<&mut Response>,
            new_url: Option<&mut CefString>,
        ) {
            if let Some(then) = &self.then {
                then.on_resource_redirect(browser, frame, request, response, new_url);
            }
        }

        fn on_resource_response(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            response: Option<&mut Response>,
        ) -> ::std::os::raw::c_int {
            let refused = response.as_deref().is_some_and(|r| matches!(r.status(), 401 | 403));
            if let (Some(site), Some(b), Some(r), true) = (&self.watch, browser.as_deref(), request.as_deref(), refused) {
                check(b.identifier(), CefString::from(&r.url()).to_string(), site.clone());
            }
            match &self.then {
                Some(then) => then.on_resource_response(browser, frame, request, response),
                None => 0,
            }
        }
    }
}

/// A load of browser `browser` from `url` was refused: if the profile
/// holds cookies for it that other sites' pages would send, the app hears
/// that the page's site `site` may need them. Any thread.
fn check(browser: i32, url: String, site: String) {
    Engine::post(Box::new(move || {
        if !BLOCKING.load(Ordering::Relaxed) || allowed(&site) {
            return;
        }
        let engine = Engine::global();
        let Some(id) = engine.content_id_of(browser) else {
            return;
        };
        let manager = (engine.content_browser(id))
            .and_then(|b| b.host()?.request_context()?.cookie_manager(None));
        if let Some(manager) = manager {
            let mut visitor = HeldBack::new(id, site, Arc::new(AtomicBool::new(false)));
            let url = CefString::from(url.as_str());
            manager.visit_url_cookies(Some(&url), 1, Some(&mut visitor));
        }
    }));
}

// Visits the cookies of the refused address; the first one meant for other
// sites' pages tells the app (`check`).
wrap_cookie_visitor! {
    struct HeldBack {
        id: ContentId,
        site: String,
        told: Arc<AtomicBool>,
    }
    impl CookieVisitor {
        fn visit(
            &self,
            cookie: Option<&Cookie>,
            _count: ::std::os::raw::c_int,
            _total: ::std::os::raw::c_int,
            _delete_cookie: Option<&mut ::std::os::raw::c_int>,
        ) -> ::std::os::raw::c_int {
            let cross_site = cookie.is_some_and(|c| c.same_site == CookieSameSite::NO_RESTRICTION);
            if cross_site && !self.told.swap(true, Ordering::Relaxed) {
                Engine::global().emit(EngineEvent::CrossSiteCookiesWanted {
                    id: self.id,
                    site: self.site.clone(),
                });
                return 0;
            }
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{cookie_site_of, pattern, site_of_pattern};

    #[test]
    fn a_public_suffix_is_no_site_to_allow() {
        assert_eq!(
            cookie_site_of("https://alice.github.io/x").as_deref(),
            Some("alice.github.io")
        );
        assert_eq!(cookie_site_of("https://github.io/"), None);
        assert_eq!(
            cookie_site_of("https://www.github.io/").as_deref(),
            Some("www.github.io")
        );
        assert_eq!(
            cookie_site_of("https://www.example.org/a").as_deref(),
            Some("example.org")
        );
        assert_eq!(
            cookie_site_of("http://[2001:db8::1]:8080/").as_deref(),
            Some("2001:db8::1")
        );
        assert_eq!(cookie_site_of("https://co.uk/"), None);
        assert_eq!(
            cookie_site_of("http://localhost:3000/").as_deref(),
            Some("localhost")
        );
        assert_eq!(cookie_site_of("magnetite://ui/"), None);
    }

    #[test]
    fn a_site_is_a_name_with_its_subdomains_or_an_address_alone() {
        assert_eq!(pattern("cloud.microsoft"), "[*.]cloud.microsoft");
        assert_eq!(pattern("192.0.2.1"), "192.0.2.1");
        assert_eq!(pattern("2001:db8::1"), "[2001:db8::1]");
        for site in ["cloud.microsoft", "192.0.2.1", "2001:db8::1", "localhost"] {
            assert_eq!(site_of_pattern(&pattern(site)).as_deref(), Some(site));
        }
        // Patterns of other shapes are not ours to take away.
        for other in [
            "https://[*.]example.org",
            "example.org",
            "[*.]192.0.2.1",
            "*",
        ] {
            assert_eq!(site_of_pattern(other), None);
        }
    }
}
