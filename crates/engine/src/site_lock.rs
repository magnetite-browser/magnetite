//! The site lock of pinned tabs and favorites: a click that leaves the site
//! of the tab's pinned address opens elsewhere (the app peeks), and the tab
//! stays where it is. A sign-in is let through, since it has to run in the
//! page that started it and come back there.

use crate::client::{host_of, same_site};

/// Whether a click in a page locked to the site of `lock` (a host), which
/// shows `page` now, to `target` leaves the lock. Not if `target` is on the
/// locked site. Not while the page is away from that site already (a
/// redirect took it to a sign-in page, whose own links must work there).
/// Not for a sign-in either (`is_authorization_request`): it ends back on
/// the page that started it.
pub(crate) fn leaves(lock: &str, page: &str, target: &str) -> bool {
    let on_lock = |url: &str| host_of(url).is_some_and(|host| same_site(&host, lock));
    host_of(target).is_some()
        && !on_lock(target)
        && on_lock(page)
        && !is_authorization_request(target)
}

/// Whether `url` asks an OAuth 2.0 or OpenID Connect provider to sign the
/// user in: it names a `client_id` and a `response_type` (RFC 6749,
/// section 4.1.1), or a request object or a reference to one (RFC 9101,
/// RFC 9126).
pub(crate) fn is_authorization_request(url: &str) -> bool {
    let without_fragment = url.split('#').next().unwrap_or_default();
    let query = without_fragment.split_once('?').map_or("", |(_, q)| q);
    let named: Vec<&str> = (query.split('&'))
        .filter_map(|pair| pair.split_once('=').filter(|(_, value)| !value.is_empty()))
        .map(|(name, _)| name)
        .collect();
    let has = |name| named.contains(&name);
    has("client_id") && (has("response_type") || has("request") || has("request_uri"))
}

#[cfg(test)]
mod tests {
    use super::{is_authorization_request, leaves};

    const LOCK: &str = "example.org";
    const HOME: &str = "https://app.example.org/inbox";

    #[test]
    fn a_click_to_another_site_leaves_the_lock() {
        assert!(leaves(LOCK, HOME, "https://news.example.net/a"));
        assert!(!leaves(LOCK, HOME, "https://docs.example.org/b"));
        assert!(!leaves(LOCK, HOME, "mailto:someone@example.net"));
    }

    #[test]
    fn a_sign_in_stays_in_the_tab() {
        let sign_in = "https://login.example.net/oauth2/authorize?client_id=app&response_type=code\
                       &redirect_uri=https%3A%2F%2Fapp.example.org%2Fcallback&state=s";
        assert!(!leaves(LOCK, HOME, sign_in));
        // A pushed request (RFC 9126) names only its reference.
        let pushed = "https://id.example.net/auth?client_id=app&request_uri=urn%3Aietf%3Ax";
        assert!(!leaves(LOCK, HOME, pushed));
        // A `client_id` alone, an empty one, or one in the fragment is none.
        for url in [
            "https://example.net/?client_id=app",
            "https://example.net/?client_id=&response_type=code",
            "https://example.net/#client_id=a&response_type=code",
        ] {
            assert!(!is_authorization_request(url), "{url}");
        }
    }

    #[test]
    fn a_page_away_from_its_site_is_not_held() {
        // A redirect took the pinned tab to the provider's sign-in page.
        let sign_in_page = "https://login.example.net/signin";
        for target in [
            "https://login.example.net/forgot",
            "https://github.com/login",
        ] {
            assert!(!leaves(LOCK, sign_in_page, target), "{target}");
        }
        // A tab pinned on its provider's page is free in the app itself.
        let app = "https://chat.example.com/conversations";
        let meetings = "https://chat.example.com/meetings";
        assert!(!leaves("login.example.net", app, meetings));
    }
}
