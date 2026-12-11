//! Tracking parameters (`utm_source`, `fbclid`, …) taken off the address of
//! a page before it loads, unless the user came from the page's own site,
//! which saw the click anyway (`tracking-protection.md`). The names are the
//! ones Copy Link removes, less those a page may need; a signed address
//! stays whole (`magnetite_core::links::clean_opened_link`). Pages this
//! computer serves keep theirs: they are the user's own work.
//!
//! Two places take them off: `on_before_browse` before a navigation starts
//! (`navigation_target`), which also covers a page a service worker would
//! answer, and the page's request (`strip`), which also sees redirects.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use cef::*;

use crate::client::{host_of, same_site};

/// Whether the parameters are taken off.
static ON: AtomicBool = AtomicBool::new(true);

/// Addresses a page asked to open in a new tab, peek or window, with the
/// address of that page: the new page loads with no referrer, and this
/// tells where the user came from.
static OPENERS: Mutex<VecDeque<Remembered>> = Mutex::new(VecDeque::new());

/// Addresses a redirect within one site led to, parameters and all: the
/// site put them there itself, so the next step keeps them. Taking them
/// off again would send the site into the same redirect, round and round.
static KEPT: Mutex<VecDeque<Remembered>> = Mutex::new(VecDeque::new());

/// How many addresses each list keeps, and for how long.
const REMEMBERED: usize = 32;
const FOR: Duration = Duration::from_secs(30);

/// An address, what goes with it, and when it was noted.
struct Remembered {
    url: String,
    with: String,
    at: Instant,
}

/// Note `url` with `with` in `list`: the newest first, the oldest dropped.
fn remember(list: &Mutex<VecDeque<Remembered>>, url: &str, with: &str) {
    let mut list = list.lock().unwrap_or_else(PoisonError::into_inner);
    list.retain(|r| r.at.elapsed() < FOR && r.url != url);
    list.push_front(Remembered {
        url: url.to_string(),
        with: with.to_string(),
        at: Instant::now(),
    });
    list.truncate(REMEMBERED);
}

/// What `list` notes for `url`, if it is recent.
fn recall(list: &Mutex<VecDeque<Remembered>>, url: &str) -> Option<String> {
    let list = list.lock().unwrap_or_else(PoisonError::into_inner);
    (list.iter())
        .find(|r| r.url == url && r.at.elapsed() < FOR)
        .map(|r| r.with.clone())
}

/// Take tracking parameters off the pages that load from now on, or stop.
pub fn set_strip_tracking_parameters(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

/// Page `page` asked to open `url` somewhere else (a new tab, a peek, a
/// window): where the user came from, for when `url` loads there.
pub(crate) fn remember_opener(url: &str, page: &str) {
    if ON.load(Ordering::Relaxed) && !page.is_empty() {
        remember(&OPENERS, url, page);
    }
}

/// `url` without its tracking parameters, if it has some, taking them off
/// is on, and the user did not come from its own site: `from` is the
/// address or origin they came from, none when they typed it or another app
/// handed it over (then a page that asked for it in a new tab, if one did).
pub(crate) fn cleaned(url: &str, from: Option<&str>) -> Option<String> {
    if !ON.load(Ordering::Relaxed) || !(url.starts_with("https://") || url.starts_with("http://")) {
        return None;
    }
    let host = host_of(url)?;
    if crate::blocker::is_this_computer(&host) || recall(&KEPT, url).is_some() {
        return None;
    }
    let (clean, removed) = magnetite_core::links::clean_opened_link(url);
    if removed == 0 {
        return None;
    }
    let from = from.map(str::to_string).or_else(|| recall(&OPENERS, url));
    let within = (from.as_deref())
        .and_then(host_of)
        .is_some_and(|from| same_site(&from, &host));
    (!within).then_some(clean)
}

/// The address a navigation to `url` should go to instead, without its
/// tracking parameters (`cleaned`), as `on_before_browse` asks before the
/// page asks for anything: `referrer` is the request's.
pub(crate) fn navigation_target(url: &str, referrer: &str) -> Option<String> {
    cleaned(url, Some(referrer).filter(|r| !r.is_empty()))
}

/// `then`, or none, with the tracking parameters taken off a page's address
/// first, also off an address a redirect leads to. Only a page's own
/// document (`GET` in the main frame, or its service worker's preload):
/// what a page loads is the ad blocker's matter. `initiator` is the origin
/// of the page that asked for the navigation, if CEF names one.
pub(crate) fn strip(
    request: Option<&Request>,
    initiator: Option<&CefString>,
    then: Option<ResourceRequestHandler>,
) -> Option<ResourceRequestHandler> {
    let document = request.is_some_and(|r| {
        matches!(
            r.resource_type(),
            ResourceType::MAIN_FRAME | ResourceType::NAVIGATION_PRELOAD_MAIN_FRAME
        ) && CefString::from(&r.method()).to_string() == "GET"
    });
    if !(document && ON.load(Ordering::Relaxed)) {
        return then;
    }
    // CEF names no initiator for a page's own document ("null"): the
    // referrer, which Chromium sets from the page the click was in, tells
    // where the user came from. A page that sends none counts as another
    // site's.
    let referrer = request
        .map(|r| CefString::from(&r.referrer_url()).to_string())
        .filter(|u| !u.is_empty());
    let from = referrer.or_else(|| {
        initiator
            .map(CefString::to_string)
            .filter(|o| !o.is_empty() && o != "null")
    });
    Some(Strip::new(from, then))
}

// Takes the parameters off, then does what `then` would have done with the
// request. CEF asks only the outermost handler about redirects; the one
// around this (`cookie_sites::guard`) passes them on.
wrap_resource_request_handler! {
    struct Strip {
        from: Option<String>,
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
            let mut request = request;
            if let Some(r) = request.as_deref_mut() {
                let url = CefString::from(&r.url()).to_string();
                // A changed address is a redirect to it, which comes back
                // here without the parameters and goes on to `then`.
                if let Some(to) = cleaned(&url, self.from.as_deref()) {
                    r.set_url(Some(&CefString::from(to.as_str())));
                    return ReturnValue::CONTINUE;
                }
            }
            match &self.then {
                Some(then) => then.on_before_resource_load(browser, frame, request, callback),
                None => ReturnValue::CONTINUE,
            }
        }

        // A redirect from one site to another (a link shortener, a click
        // counter) brings the parameters along: off with them there too.
        // Within one site they stay, also on the next step.
        fn on_resource_redirect(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            response: Option<&mut Response>,
            new_url: Option<&mut CefString>,
        ) {
            let mut new_url = new_url;
            if let Some(to) = new_url.as_deref_mut() {
                let from = request.as_deref().map(|r| CefString::from(&r.url()).to_string());
                let next = to.to_string();
                match cleaned(&next, from.as_deref()) {
                    Some(clean) => {
                        to.try_set(&clean);
                    }
                    None => remember(&KEPT, &next, ""),
                }
            }
            if let Some(then) = &self.then {
                then.on_resource_redirect(browser, frame, request, response, new_url);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{KEPT, cleaned, remember, remember_opener};

    #[test]
    fn parameters_go_when_another_site_or_app_sent_the_user() {
        let url = "https://shop.example/item?id=7&utm_source=news&fbclid=abc#top";
        let clean = Some("https://shop.example/item?id=7#top".to_string());
        assert_eq!(cleaned(url, None), clean);
        assert_eq!(cleaned(url, Some("https://www.facebook.com")), clean);
        // An opaque origin (a sandboxed frame) is no site of its own.
        assert_eq!(cleaned(url, Some("null")), clean);
    }

    #[test]
    fn a_sites_links_to_itself_keep_theirs() {
        let url = "https://shop.example/item?utm_source=menu";
        assert_eq!(cleaned(url, Some("https://shop.example")), None);
        assert_eq!(cleaned(url, Some("https://www.shop.example/start")), None);
        // Also in a new tab, which loads with no referrer.
        let tab = "https://shop.example/item?utm_source=tab";
        remember_opener(tab, "https://shop.example/list");
        assert_eq!(cleaned(tab, None), None);
    }

    #[test]
    fn a_redirect_within_a_site_keeps_what_it_added() {
        let url = "https://shop.example/?utm_source=direct";
        remember(&KEPT, url, "");
        assert_eq!(cleaned(url, Some("https://news.example/")), None);
    }

    #[test]
    fn addresses_without_parameters_web_scheme_or_another_computer_stay() {
        assert_eq!(cleaned("https://shop.example/item?id=7", None), None);
        assert_eq!(cleaned("magnetite://ui/settings?utm_source=x", None), None);
        assert_eq!(
            cleaned("http://localhost:3000/?utm_source=test", None),
            None
        );
        assert_eq!(cleaned("http://127.0.0.1:8080/?fbclid=x", None), None);
    }
}
