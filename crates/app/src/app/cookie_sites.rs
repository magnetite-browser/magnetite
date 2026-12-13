//! Third-party cookies per site: the sites whose pages may use them while
//! they are blocked (Settings → Data and privacy, the site panel), and the
//! bar above a tab whose page seems to need them
//! (`EngineEvent::CrossSiteCookiesWanted`), which offers to allow its site.

use magnetite_engine::{ContentId, Engine, cookie_site_of as site_of};
use serde_json::{Value, json};

use crate::lock;

use super::MagnetiteApp;

impl MagnetiteApp {
    /// Hand the engine the sites allowed cross-site cookies.
    pub(super) fn apply_cookie_sites(&self, engine: &Engine) {
        engine.set_cross_site_cookie_sites(
            self.with_state(|s| s.settings.cross_site_cookie_sites.clone()),
        );
    }

    /// The page of a tab, `id`, on site `site`, may need the third-party
    /// cookies that are blocked: the bar above it offers to allow the site,
    /// unless the user closed that offer for the site in this run. Peeks,
    /// mini windows and private tabs get no offer (the private space keeps
    /// nothing, and an allowed site is kept), nor does a tab that has left
    /// the site since: the bar allows the site of the tab's address.
    pub(super) fn cross_site_cookies_wanted(&self, engine: &Engine, id: ContentId, site: String) {
        if lock(&self.cookie_offers_closed).contains(&site) {
            return;
        }
        let offered = self.with_state(|s| {
            let settings = &s.settings;
            if !settings.block_third_party_cookies
                || settings.cross_site_cookie_sites.contains(&site)
            {
                return false;
            }
            let Some(tab) = s.content_to_tab.get(&id).cloned() else {
                return false;
            };
            let there = (s.find_tab(&tab))
                .is_some_and(|(_, item)| site_of(&item.url).as_ref() == Some(&site));
            if !there || s.is_private_tab(&tab) {
                return false;
            }
            let rt = s.runtime.entry(tab).or_default();
            if rt.cookie_offer.as_ref() == Some(&site) {
                return false;
            }
            rt.cookie_offer = Some(site);
            true
        });
        if offered {
            self.push_state(engine);
        }
    }

    /// Whether the bar above the current window's pages shows: the tab in
    /// front (no peek over it) has an offer.
    pub(super) fn cookie_bar_wanted(&self) -> bool {
        self.with_state(|s| {
            (s.active_tab_id())
                .filter(|_| s.peek().is_none())
                .and_then(|tab| s.runtime.get(tab))
                .is_some_and(|rt| rt.cookie_offer.is_some())
        })
    }

    /// Take back the offers that no longer hold: for a site allowed now or
    /// whose offer the user closed, and every one while third-party cookies
    /// are allowed. True if any went.
    pub(super) fn settle_cookie_offers(&self) -> bool {
        let closed = lock(&self.cookie_offers_closed).clone();
        self.with_state(|s| {
            let blocking = s.settings.block_third_party_cookies;
            let allowed = s.settings.cross_site_cookie_sites.clone();
            let mut taken = false;
            for rt in s.runtime.values_mut() {
                let stale = (rt.cookie_offer.as_ref()).is_some_and(|site| {
                    !blocking || allowed.contains(site) || closed.contains(site)
                });
                if stale {
                    rt.cookie_offer = None;
                    taken = true;
                }
            }
            taken
        })
    }

    /// Page `id` is at `url` now: an offer for another site goes.
    pub(super) fn cookie_offer_moved(&self, id: ContentId, url: &str) {
        let site = site_of(url);
        self.with_state(|s| {
            if let Some(rt) = s.page_runtime(id)
                && rt.cookie_offer.is_some()
                && rt.cookie_offer != site
            {
                rt.cookie_offer = None;
            }
        });
    }

    /// The site of the page at `url`, whether third-party cookies are
    /// blocked, and whether that site's pages may use them all the same.
    pub(super) fn site_cookies(&self, url: &str) -> Value {
        let Some(site) = site_of(url) else {
            return json!({ "site": null, "blocking": false, "allowed": false });
        };
        let (blocking, allowed) = self.with_state(|s| {
            let settings = &s.settings;
            (
                settings.block_third_party_cookies,
                settings.cross_site_cookie_sites.contains(&site),
            )
        });
        json!({ "site": site, "blocking": blocking, "allowed": allowed })
    }

    /// Let the pages of the site of `url` use third-party cookies, or block
    /// them there again; the page in front loads again to show it.
    pub(super) fn set_site_cookies(&self, engine: &Engine, url: &str, allowed: bool) {
        let Some(site) = site_of(url) else {
            return;
        };
        self.with_state(|s| {
            let sites = &mut s.settings.cross_site_cookie_sites;
            sites.retain(|s| *s != site);
            if allowed {
                sites.push(site);
                sites.sort();
            }
        });
        self.apply_cookie_sites(engine);
        self.settle_cookie_offers();
        self.save_soon();
        self.on_active_content(engine, Engine::content_reload);
        self.push_state(engine);
        self.tell_settings_pages(engine);
    }

    /// The user closed the offer for `site`: it does not come again in this
    /// run, on any tab.
    pub(super) fn close_cookie_offer(&self, engine: &Engine, site: String) {
        lock(&self.cookie_offers_closed).insert(site);
        if self.settle_cookie_offers() {
            self.push_state(engine);
        }
    }
}
