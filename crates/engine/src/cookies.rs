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
//!
//! Also here: copying the cookies of one profile into another, for an
//! isolated tab whose data the user keeps from now on.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use cef::*;

use crate::engine::{ContextProfile, Engine};
use crate::events::EngineEvent;

/// Chromium's `CookieControlsMode`, an integer.
const MODE: &str = "profile.cookie_controls_mode";
/// `CookieControlsMode::kBlockThirdParty`.
const BLOCK_THIRD_PARTY: i32 = 1;

/// True while Magnetite itself sets the preference: `ModeWatch` must not
/// take that for a change made on one of Chromium's pages.
static APPLYING: AtomicBool = AtomicBool::new(false);

/// Block third-party cookies in `ctx`, or let Chromium's own default
/// (allowed) count again. False if Chromium refused: a context that is not
/// initialised yet (it gets this in `prepare_context`), or one where an
/// extension or a policy decides the preference.
pub(crate) fn apply(ctx: &RequestContext, block: bool) -> bool {
    APPLYING.store(true, Ordering::Relaxed);
    let set = if block {
        crate::autofill::set_int_pref(ctx, MODE, BLOCK_THIRD_PARTY)
    } else {
        crate::autofill::reset_pref(ctx, MODE)
    };
    APPLYING.store(false, Ordering::Relaxed);
    set
}

/// Whether `ctx` blocks third-party cookies now. `None` before Chromium has
/// finished making the context.
fn live(ctx: &RequestContext) -> Option<bool> {
    let mode = ctx.preference(Some(&CefString::from(MODE)))?;
    Some(mode.int() == BLOCK_THIRD_PARTY)
}

// Chromium's settings page has the same choice (`chrome://settings/cookies`),
// and an extension may set it (`chrome.privacy`). A change made there is told
// to the app, which keeps it and sets every profile alike; otherwise the
// switch in Settings would say one thing while Chromium does another.
wrap_preference_observer! {
    struct ModeWatch {
        ctx: RequestContext,
    }
    impl PreferenceObserver {
        fn on_preference_changed(&self, _name: Option<&CefString>) {
            if APPLYING.load(Ordering::Relaxed) {
                return;
            }
            let engine = Engine::global();
            let ours = engine.lock().block_third_party_cookies;
            if let Some(live) = live(&self.ctx).filter(|live| *live != ours) {
                engine.emit(EngineEvent::ThirdPartyCookiesChanged(live));
            }
        }
    }
}

/// Tell the app whenever the choice of `ctx` changes elsewhere than in
/// Magnetite's settings.
pub(crate) fn watch(ctx: &RequestContext) {
    let mut watch = ModeWatch::new(ctx.clone());
    match ctx.add_preference_observer(Some(&CefString::from(MODE)), Some(&mut watch)) {
        Some(watch) => Engine::global().lock().pref_watches.push(watch),
        None => crate::trace("cannot watch the third-party cookie preference"),
    }
}

impl Engine {
    /// Block third-party cookies from now on, or allow them: in every
    /// profile that exists, and in those made later. Open pages follow at
    /// once; what was set before stays until a page sets it again. False
    /// when a profile Chromium has finished making refused the change (an
    /// extension or a policy decides it there).
    pub fn set_third_party_cookies_blocked(&self, block: bool) -> bool {
        let contexts: Vec<(RequestContext, bool)> = {
            let mut inner = self.lock();
            inner.block_third_party_cookies = block;
            crate::cookie_sites::set_blocking(block);
            (inner.contexts.iter())
                .map(|(id, ctx)| (ctx.clone(), inner.ready_contexts.contains(id)))
                .collect()
        };
        let global = request_context_get_global_context().map(|ctx| (ctx, true));
        let mut taken = true;
        for (ctx, ready) in global.into_iter().chain(contexts) {
            if !apply(&ctx, block) {
                crate::trace("cannot set the third-party cookie preference");
                taken &= !ready;
            }
        }
        taken
    }
}

/// A cookie as plain data, to carry between threads (CEF's strings may not).
struct PlainCookie {
    name: String,
    value: String,
    domain: String,
    path: String,
    secure: bool,
    httponly: bool,
    expires: Option<i64>,
    same_site: CookieSameSite,
    priority: CookiePriority,
}

impl PlainCookie {
    fn of(c: &Cookie) -> Self {
        Self {
            name: c.name.to_string(),
            value: c.value.to_string(),
            domain: c.domain.to_string(),
            path: c.path.to_string(),
            secure: c.secure != 0,
            httponly: c.httponly != 0,
            expires: (c.has_expires != 0).then_some(c.expires.val),
            same_site: c.same_site,
            priority: c.priority,
        }
    }

    /// The address CEF sets it for: its host (a domain cookie's without the
    /// leading dot) and path, on https when it is a secure one.
    fn url(&self) -> String {
        let scheme = if self.secure { "https" } else { "http" };
        let path = if self.path.is_empty() {
            "/"
        } else {
            &self.path
        };
        format!("{scheme}://{}{path}", self.domain.trim_start_matches('.'))
    }

    fn cookie(&self) -> Cookie {
        let domain = domain_to_set(&self.domain);
        Cookie {
            name: CefString::from(self.name.as_str()),
            value: CefString::from(self.value.as_str()),
            domain: CefString::from(domain),
            path: CefString::from(self.path.as_str()),
            secure: self.secure.into(),
            httponly: self.httponly.into(),
            has_expires: self.expires.is_some().into(),
            expires: Basetime {
                val: self.expires.unwrap_or_default(),
            },
            same_site: self.same_site,
            priority: self.priority,
            ..Default::default()
        }
    }
}

/// The domain to set a cookie with whose domain is `visited`, as CEF's
/// visitor names it. A host-only cookie (no leading dot) gets none: with a
/// domain it would reach the subdomains too, and Chromium refuses a
/// `__Host-` cookie that names one.
fn domain_to_set(visited: &str) -> &str {
    if visited.starts_with('.') {
        visited
    } else {
        ""
    }
}

/// What to call once cookies are copied: with how many, `None` if the
/// cookies of the source could not be read.
type CopyDone = Box<dyn FnOnce(Option<usize>) + Send>;

/// The cookies to write and what to call after, taken by whichever comes
/// first: the cookie store being ready, or its failing to start.
type Pending = Arc<Mutex<Option<(Vec<PlainCookie>, CopyDone)>>>;

/// A copy under way. Dropped with the visitor's last handle, once CEF has
/// visited every cookie (or none): then the writing starts.
struct CopyJob {
    cookies: Arc<Mutex<Vec<PlainCookie>>>,
    to: ContextProfile,
    done: Mutex<Option<CopyDone>>,
    read: AtomicBool,
}

impl Drop for CopyJob {
    fn drop(&mut self) {
        let cookies = std::mem::take(&mut *lock(&self.cookies));
        let Some(done) = lock(&self.done).take() else {
            return;
        };
        if !self.read.load(Ordering::SeqCst) {
            Engine::post(Box::new(move || done(None)));
            return;
        }
        let to = self.to.clone();
        Engine::post(Box::new(move || write_cookies(&to, cookies, done)));
    }
}

wrap_cookie_visitor! {
    struct CookieReader {
        cookies: Arc<Mutex<Vec<PlainCookie>>>,
        _job: Arc<CopyJob>,
    }
    impl CookieVisitor {
        fn visit(
            &self,
            cookie: Option<&Cookie>,
            _count: ::std::os::raw::c_int,
            _total: ::std::os::raw::c_int,
            _delete_cookie: Option<&mut ::std::os::raw::c_int>,
        ) -> ::std::os::raw::c_int {
            if let Some(c) = cookie {
                lock(&self.cookies).push(PlainCookie::of(c));
            }
            1
        }
    }
}

/// Write `cookies` into profile `to` once its cookie store is ready (a
/// profile made just now loads it first), then flush them to its disk once
/// every write has been made. UI thread.
fn write_cookies(to: &ContextProfile, cookies: Vec<PlainCookie>, done: CopyDone) {
    let slot: Pending = Arc::new(Mutex::new(Some((cookies, done))));
    let mut ready = StoreReady::new(to.clone(), slot.clone());
    let started = Engine::global()
        .request_context(Some(to))
        .and_then(|ctx| ctx.cookie_manager(Some(&mut ready)))
        .is_some();
    if !started && let Some((_, done)) = lock(&slot).take() {
        done(None);
    }
}

wrap_completion_callback! {
    struct StoreReady {
        to: ContextProfile,
        slot: Pending,
    }
    impl CompletionCallback {
        fn on_complete(&self) {
            let Some((cookies, done)) = lock(&self.slot).take() else {
                return;
            };
            let Some(manager) = cookie_manager(&self.to) else {
                done(None);
                return;
            };
            // Each write reports back; the last one flushes them to disk.
            let writes = Arc::new(Writes {
                left: AtomicUsize::new(cookies.len() + 1),
                set: AtomicUsize::new(0),
                to: self.to.clone(),
                done: Mutex::new(Some(done)),
            });
            for c in &cookies {
                let url = CefString::from(c.url().as_str());
                let mut reported = CookieSet::new(writes.clone());
                if manager.set_cookie(Some(&url), Some(&c.cookie()), Some(&mut reported)) == 0 {
                    // Refused at once: no report will come.
                    writes.one_done(false);
                }
            }
            // The count started one higher, so that none of the writes can
            // finish before every one is under way.
            writes.one_done(false);
        }
    }
}

/// The cookie manager of profile `to`, made if needed.
fn cookie_manager(to: &ContextProfile) -> Option<CookieManager> {
    Engine::global()
        .request_context(Some(to))
        .and_then(|ctx| ctx.cookie_manager(None))
}

/// The writes of one copy: when the last is done, the cookies are flushed
/// to disk and `done` hears how many were set.
struct Writes {
    left: AtomicUsize,
    set: AtomicUsize,
    to: ContextProfile,
    done: Mutex<Option<CopyDone>>,
}

impl Writes {
    fn one_done(&self, set: bool) {
        if set {
            self.set.fetch_add(1, Ordering::SeqCst);
        }
        if self.left.fetch_sub(1, Ordering::SeqCst) != 1 {
            return;
        }
        let Some(done) = lock(&self.done).take() else {
            return;
        };
        let set = self.set.load(Ordering::SeqCst);
        let flushed = Arc::new(Mutex::new(Some(done)));
        let mut on_flush = Flushed::new(flushed.clone(), set);
        // An in-memory store has nothing to flush.
        let started =
            cookie_manager(&self.to).is_some_and(|m| m.flush_store(Some(&mut on_flush)) != 0);
        if !started && let Some(done) = lock(&flushed).take() {
            done(Some(set));
        }
    }
}

wrap_set_cookie_callback! {
    struct CookieSet {
        writes: Arc<Writes>,
    }
    impl SetCookieCallback {
        fn on_complete(&self, success: ::std::os::raw::c_int) {
            self.writes.one_done(success != 0);
        }
    }
}

wrap_completion_callback! {
    struct Flushed {
        done: Arc<Mutex<Option<CopyDone>>>,
        set: usize,
    }
    impl CompletionCallback {
        fn on_complete(&self) {
            if let Some(done) = lock(&self.done).take() {
                done(Some(self.set));
            }
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Engine {
    /// Copy every cookie of profile `from` into profile `to`, then call
    /// `done` on the UI thread with how many (`None`: they could not be
    /// read). Site storage other than cookies stays behind. CEF does not
    /// say whether a cookie was partitioned: one that was arrives as an
    /// ordinary cookie of its site, in `to` alone. `to` is made if it is
    /// not there yet.
    pub fn copy_cookies(&self, from: &ContextProfile, to: &ContextProfile, done: CopyDone) {
        let cookies = Arc::new(Mutex::new(Vec::new()));
        let job = Arc::new(CopyJob {
            cookies: cookies.clone(),
            to: to.clone(),
            done: Mutex::new(Some(done)),
            read: AtomicBool::new(true),
        });
        let started = self
            .request_context(Some(from))
            .and_then(|ctx| ctx.cookie_manager(None))
            .is_some_and(|m| {
                let mut reader = CookieReader::new(cookies, job.clone());
                m.visit_all_cookies(Some(&mut reader)) != 0
            });
        if !started {
            job.read.store(false, Ordering::SeqCst);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::domain_to_set;

    #[test]
    fn a_host_only_cookie_stays_host_only() {
        assert_eq!(domain_to_set("bank.example"), "");
        assert_eq!(domain_to_set(".bank.example"), ".bank.example");
    }
}
