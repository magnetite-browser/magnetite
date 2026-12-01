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

use std::sync::atomic::{AtomicBool, Ordering};

use cef::*;

use crate::engine::Engine;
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
