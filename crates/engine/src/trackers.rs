//! Tracking parameters (`utm_source`, `fbclid`, …) taken off the address of
//! a page before it loads, when another website or another app sent the
//! user there (`tracking-protection.md`). The parameters are the ones Copy
//! Link removes (`magnetite_core::links`). A site's links to its own pages
//! keep theirs: it saw the click anyway.

use std::sync::atomic::{AtomicBool, Ordering};

use cef::*;

use crate::client::{host_of, same_site};

/// Whether the parameters are taken off.
static ON: AtomicBool = AtomicBool::new(true);

/// Take tracking parameters off the pages that load from now on, or stop.
pub fn set_strip_tracking_parameters(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

/// `url` without its tracking parameters, if it has some and the user did
/// not come from its own site: `from` is the address or origin they came
/// from, none when they typed it or another app handed it over.
fn cleaned(url: &str, from: Option<&str>) -> Option<String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return None;
    }
    let (clean, removed) = magnetite_core::links::clean_link(url);
    if removed == 0 {
        return None;
    }
    let within = from
        .and_then(host_of)
        .zip(host_of(url))
        .is_some_and(|(a, b)| same_site(&a, &b));
    (!within).then_some(clean)
}

/// `then`, or none, with the tracking parameters taken off a page's address
/// first, also off an address a redirect leads to. Only a page's own
/// document (`GET` in the main frame): what a page loads is the ad
/// blocker's matter. `initiator` is the origin of the page that asked for
/// the navigation, if CEF names one.
pub(crate) fn strip(
    request: Option<&Request>,
    initiator: Option<&CefString>,
    then: Option<ResourceRequestHandler>,
) -> Option<ResourceRequestHandler> {
    let document = request.is_some_and(|r| {
        r.resource_type() == ResourceType::MAIN_FRAME
            && CefString::from(&r.method()).to_string() == "GET"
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
// request.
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
                if let Some(clean) = cleaned(&to.to_string(), from.as_deref()) {
                    to.try_set(&clean);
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
    use super::cleaned;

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
    }

    #[test]
    fn addresses_without_parameters_or_web_scheme_stay() {
        assert_eq!(cleaned("https://shop.example/item?id=7", None), None);
        assert_eq!(cleaned("magnetite://ui/settings?utm_source=x", None), None);
    }
}
