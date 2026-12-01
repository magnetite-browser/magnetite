//! Chrome extensions in our own UI.
//!
//! Listing: Chromium keeps a profile's extensions in `Secure Preferences`
//! (`extensions.settings`): where each one lives and whether it is enabled.
//! Name, icon and options page come from its manifest; names may be
//! localised through `_locales`. Only extensions with a toolbar action are
//! listed (`action`; in Manifest V2 `browser_action` or `page_action`): the
//! others have nothing to click. An extension's own new tab page
//! (`chrome_url_overrides.newtab`) is read too, with or without an action:
//! Settings can have new tabs open it (`Engine::new_tab_page`).
//!
//! Opening: an extension's action (its popup, or its click handler) runs
//! through Chromium's `Extensions.triggerAction` on the private `DevTools` pipe
//! (`devpipe.rs`), for the tab target of the page in front. Chromium anchors
//! the popup to its own toolbar, which every page window has out of sight
//! (`content.rs`), so the popup opens at the page's top-left corner, next to
//! the sidebar, or with the top bar on at its top-right corner, below the top
//! bar's buttons. A page of the system's engine has a Chromium tab for this
//! (`shadow.rs`).

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

use serde::Serialize;
use serde_json::{Value, json};

use cef::*;

use crate::engine::{ContextProfile, Engine};
use crate::events::{ContentId, EngineEvent};

/// An installed extension with a toolbar action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ExtensionInfo {
    /// Chromium's 32-letter id.
    pub id: String,
    pub name: String,
    /// The icon file (inside the extension's directory), if it has one.
    #[serde(skip)]
    pub icon: Option<PathBuf>,
    /// `chrome-extension://…` options page, if it has one.
    pub options_url: Option<String>,
    /// Pinned in Chromium's own UI ("Pin to toolbar" on its extensions page).
    pub chromium_pinned: bool,
    /// "Allow in Incognito" is on for it on Chromium's extensions page.
    #[serde(skip)]
    pub incognito: bool,
    /// It came from the Chrome Web Store, so it has a page there to
    /// install it from again (in another profile).
    pub from_store: bool,
    /// It has a toolbar action. Only those are listed (`Engine::extensions`);
    /// the others are read for their new tab page alone.
    #[serde(skip)]
    action: bool,
    /// `chrome-extension://…` page it shows in place of Chromium's new tab
    /// page (`chrome_url_overrides.newtab`), if it has one.
    #[serde(skip)]
    new_tab_page: Option<String>,
    /// Where that page stands among the profile's new tab pages in the
    /// preferences file (`override_rank`): what Chromium shows before the
    /// profile's context is open to ask.
    #[serde(skip)]
    new_tab_rank: usize,
}

/// The page an extension shows in place of Chromium's new tab page
/// (`Engine::new_tab_page`).
#[derive(Debug, Clone)]
pub struct NewTabPage {
    /// `chrome-extension://<id>/<page>`.
    pub url: String,
    /// The extension's name.
    pub name: String,
}

/// Chromium's preference with the ids pinned in its own UI.
const PINS: &str = "extensions.pinned_extensions";

wrap_preference_observer! {
    struct PinWatch {}
    impl PreferenceObserver {
        fn on_preference_changed(&self, _name: Option<&CefString>) {
            Engine::global().emit(EngineEvent::ExtensionPinsChanged);
        }
    }
}

/// Tell the app whenever Chromium's pins of `ctx` change. Chromium writes
/// them to its preference file only seconds later, so the file alone
/// would show a pin late (`Engine::extensions` reads them live instead).
pub(crate) fn watch_pins(ctx: &RequestContext) {
    let name = CefString::from(PINS);
    match ctx.add_preference_observer(Some(&name), Some(&mut PinWatch::new())) {
        Some(watch) => Engine::global().lock().pref_watches.push(watch),
        None => crate::trace("cannot watch Chromium's extension pins"),
    }
}

/// Chromium's pins of `ctx` as they are now, not as last written to disk.
fn live_pins(ctx: &RequestContext) -> Option<Vec<String>> {
    let list = ctx.preference(Some(&CefString::from(PINS)))?.list()?;
    Some(
        (0..list.size())
            .map(|i| CefString::from(&list.string(i)).to_string())
            .collect(),
    )
}

/// The pages extensions of `ctx` show in place of Chromium's new tab page
/// (`chrome_url_overrides.newtab` in their manifests), as Chromium keeps
/// them: a new tab loads the first one under its `chrome-extension://`
/// address. Those Chromium has switched off (`active: false`, a disabled
/// extension's) are left out.
pub(crate) fn new_tab_pages(ctx: &RequestContext) -> Vec<String> {
    // Each value is held while its parts are read: CEF empties a list or
    // dictionary taken out of a value that has gone.
    let Some(value) = ctx.preference(Some(&CefString::from("extensions.chrome_url_overrides")))
    else {
        return Vec::new();
    };
    let Some(pages) = value.dictionary() else {
        return Vec::new();
    };
    let Some(entries) = pages.list(Some(&CefString::from("newtab"))) else {
        return Vec::new();
    };
    let entry = CefString::from("entry");
    let active = CefString::from("active");
    (0..entries.size())
        .filter_map(|i| entries.dictionary(i))
        .filter(|e| e.has_key(Some(&active)) == 0 || e.bool(Some(&active)) != 0)
        .map(|e| CefString::from(&e.string(Some(&entry))).to_string())
        .collect()
}

/// Where extension `id`'s page stands in `order`, the new tab pages as
/// Chromium keeps them (`new_tab_pages`): an override is that extension's
/// page. Last when it has none there.
fn override_rank(order: &[String], id: &str) -> usize {
    let page = format!("chrome-extension://{id}/");
    (order.iter().position(|p| p.starts_with(&page))).unwrap_or(usize::MAX)
}

/// Chromium's preference with the settings of every extension of a
/// context, keyed by extension id.
const SETTINGS: &str = "extensions.settings";

/// Whether extension `id` is installed and switched on in `settings`, the
/// context's `SETTINGS` as they are now: Chromium writes them to disk some
/// seconds after a change, so the file still lists what was just removed
/// or turned off. `None` when its entry does not tell.
fn live_on(settings: &DictionaryValue, id: &str) -> Option<bool> {
    let key = CefString::from(id);
    if settings.has_key(Some(&key)) == 0 {
        return Some(false);
    }
    let entry = settings.dictionary(Some(&key))?;
    let reasons = entry.list(Some(&CefString::from("disable_reasons")));
    let state = CefString::from("state");
    let off = reasons.is_some_and(|r| r.size() > 0)
        || (entry.has_key(Some(&state)) != 0 && entry.int(Some(&state)) == 0);
    Some(!off)
}

/// Locations Chromium uses for its own built-in extensions (PDF viewer, …).
const COMPONENT: u64 = 5;
const EXTERNAL_COMPONENT: u64 = 10;
/// Location of an extension loaded with `--load-extension`. Chromium keeps
/// its entry after a run without the switch but does not load it. Opening
/// an extension Chromium has not loaded ends the whole program with the
/// official CEF (`Extensions.triggerAction` does not check the id);
/// Magnetite's CEF answers an error (`extension-trigger-action.patch`).
const COMMAND_LINE: u64 = 8;
/// Icon size we look for (the sidebar shows them at 16 pt, 2× on Retina).
const ICON_SIZE: u64 = 32;

/// Enabled extensions in the Chromium profile at `profile_dir`, sorted by
/// name: those with a toolbar action or a new tab page of their own.
/// Unreadable entries are skipped, and so are those loaded with
/// `--load-extension` from a folder that is not in `command_line`, this
/// run's list of such folders.
pub fn installed(profile_dir: &Path, command_line: &[PathBuf]) -> Vec<ExtensionInfo> {
    let mut settings = serde_json::Map::new();
    let mut pinned = Vec::new();
    // The new tab pages in Chromium's order, as `new_tab_pages` reads them
    // from an open context.
    let mut new_tab_pages = Vec::new();
    // Older or unsigned builds keep some entries in plain Preferences, which
    // also holds Chromium's pins.
    for file in ["Preferences", "Secure Preferences"] {
        let Some(prefs) = std::fs::read(profile_dir.join(file))
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        else {
            continue;
        };
        if let Some(Value::Object(map)) = prefs.pointer("/extensions/settings") {
            settings.extend(map.clone());
        }
        if let Some(Value::Array(ids)) = prefs.pointer("/extensions/pinned_extensions") {
            pinned.extend(ids.iter().filter_map(Value::as_str).map(str::to_string));
        }
        if let Some(Value::Array(pages)) = prefs.pointer("/extensions/chrome_url_overrides/newtab")
        {
            // As `new_tab_pages`: without those Chromium has switched off.
            let on = |p: &&Value| p.get("active").and_then(Value::as_bool) != Some(false);
            let entries = (pages.iter().filter(on)).filter_map(|p| p.get("entry")?.as_str());
            new_tab_pages.extend(entries.map(str::to_string));
        }
    }
    let mut list: Vec<ExtensionInfo> = settings
        .iter()
        .filter_map(|(id, entry)| extension(profile_dir, command_line, id, entry))
        .map(|e| ExtensionInfo {
            chromium_pinned: pinned.contains(&e.id),
            new_tab_rank: override_rank(&new_tab_pages, &e.id),
            ..e
        })
        .collect();
    list.sort_by_key(|e| e.name.to_lowercase());
    list
}

fn extension(
    profile_dir: &Path,
    command_line: &[PathBuf],
    id: &str,
    entry: &Value,
) -> Option<ExtensionInfo> {
    if !is_extension_id(id) {
        return None;
    }
    let location = entry.get("location").and_then(Value::as_u64)?;
    let disabled = entry
        .get("disable_reasons")
        .and_then(Value::as_array)
        .is_some_and(|r| !r.is_empty())
        || entry.get("state").and_then(Value::as_u64) == Some(0);
    if location == COMPONENT || location == EXTERNAL_COMPONENT || disabled {
        return None;
    }
    let path = entry.get("path").and_then(Value::as_str)?;
    // Packed extensions live below the profile's Extensions folder; unpacked
    // ones wherever the user loaded them from.
    let dir = if Path::new(path).is_absolute() {
        PathBuf::from(path)
    } else {
        inside(&profile_dir.join("Extensions"), path)?
    };
    // Everything below is read through the real folder: no file outside it.
    let dir = dir.canonicalize().ok()?;
    if location == COMMAND_LINE
        && !command_line
            .iter()
            .any(|p| p.canonicalize().is_ok_and(|p| p == dir))
    {
        return None;
    }
    let manifest: Value =
        serde_json::from_slice(&read_small(&inside(&dir, "manifest.json")?, MAX_FILE)?).ok()?;
    // Chromium reads `action` from Manifest V3 on, and Manifest V2's two
    // forms below it; each ignores the other's.
    let v3 = manifest
        .get("manifest_version")
        .and_then(Value::as_u64)
        .is_some_and(|v| v >= 3);
    let action = if v3 {
        manifest.get("action")
    } else {
        manifest
            .get("browser_action")
            .or_else(|| manifest.get("page_action"))
    };
    let page_url = |page: &str| format!("chrome-extension://{id}/{}", page.trim_start_matches('/'));
    let new_tab_page = (manifest.pointer("/chrome_url_overrides/newtab"))
        .and_then(Value::as_str)
        .map(page_url);
    if action.is_none() && new_tab_page.is_none() {
        return None;
    }
    let name = localised(
        &dir,
        &manifest,
        manifest.get("name").and_then(Value::as_str)?,
    );
    let icon = best_icon(action.and_then(|a| a.get("default_icon")))
        .or_else(|| best_icon(manifest.get("icons")))
        .and_then(|rel| inside(&dir, &rel));
    let options = manifest
        .pointer("/options_ui/page")
        .or_else(|| manifest.get("options_page"))
        .and_then(Value::as_str);
    Some(ExtensionInfo {
        id: id.to_string(),
        name,
        icon,
        options_url: options.map(page_url),
        chromium_pinned: false,
        incognito: entry.get("incognito").and_then(Value::as_bool) == Some(true),
        from_store: entry.get("from_webstore").and_then(Value::as_bool) == Some(true),
        action: action.is_some(),
        new_tab_page,
        new_tab_rank: usize::MAX,
    })
}

/// Chromium ids are 32 letters a–p.
pub fn is_extension_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| (b'a'..=b'p').contains(&b))
}

/// `__MSG_key__` names come from `_locales/<default_locale>/messages.json`.
fn localised(dir: &Path, manifest: &Value, name: &str) -> String {
    let Some(key) = name
        .strip_prefix("__MSG_")
        .and_then(|k| k.strip_suffix("__"))
    else {
        return name.to_string();
    };
    let locale = manifest
        .get("default_locale")
        .and_then(Value::as_str)
        .unwrap_or("en");
    inside(dir, &format!("_locales/{locale}/messages.json"))
        .and_then(|path| read_small(&path, MAX_FILE))
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .and_then(|m| {
            let messages = m.as_object()?;
            // Message keys are case-insensitive.
            let (_, entry) = messages.iter().find(|(k, _)| k.eq_ignore_ascii_case(key))?;
            entry.get("message")?.as_str().map(str::to_string)
        })
        .unwrap_or_else(|| name.to_string())
}

/// The icon path closest to `ICON_SIZE` (the smallest one at least that big,
/// else the biggest) from a `{ "16": "a.png", … }` map or a single path.
fn best_icon(icons: Option<&Value>) -> Option<String> {
    match icons? {
        Value::String(path) => Some(path.clone()),
        Value::Object(map) => {
            let mut sized: Vec<(u64, &str)> = map
                .iter()
                .filter_map(|(size, path)| Some((size.parse().ok()?, path.as_str()?)))
                .collect();
            sized.sort_unstable();
            sized
                .iter()
                .find(|(size, _)| *size >= ICON_SIZE)
                .or(sized.last())
                .map(|(_, path)| (*path).to_string())
        }
        _ => None,
    }
}

/// The file `rel` below `dir`, refusing paths that climb out of it, also
/// through symbolic links: the real path must still be below `dir`'s real
/// path. `None` for files that do not exist.
fn inside(dir: &Path, rel: &str) -> Option<PathBuf> {
    let rel = Path::new(rel.trim_start_matches('/'));
    if !rel
        .components()
        .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return None;
    }
    let file = dir.join(rel).canonicalize().ok()?;
    file.starts_with(dir.canonicalize().ok()?).then_some(file)
}

/// Largest manifest, message file or icon we read (they are a few KiB).
const MAX_FILE: u64 = 1024 * 1024;

/// Read `path` if it is a file of at most `max` bytes.
pub(crate) fn read_small(path: &Path, max: u64) -> Option<Vec<u8>> {
    let meta = std::fs::metadata(path).ok()?;
    (meta.is_file() && meta.len() <= max).then(|| std::fs::read(path).ok())?
}

/// An extension icon's bytes (for `magnetite://ui/ext-icons/<id>`).
pub(crate) fn icon_bytes(path: &Path) -> Option<Vec<u8>> {
    read_small(path, MAX_FILE)
}

/// The installed list of one profile, re-read only when Chromium rewrote
/// one of its two preference files.
#[derive(Default)]
pub(crate) struct ExtensionCache {
    by_profile: HashMap<PathBuf, (Option<SystemTime>, Vec<ExtensionInfo>)>,
}

impl Engine {
    /// Installed extensions of `profile`'s context that have a toolbar
    /// action. An in-memory context has none of its own: Chromium makes it
    /// an off-the-record child of the default profile, and runs in it those
    /// of the default profile's extensions that have "Allow in Incognito"
    /// on. They are listed without their options page, which only opens in
    /// the profile an extension is installed in.
    pub fn extensions(&self, profile: Option<&ContextProfile>) -> Vec<ExtensionInfo> {
        if profile.is_some_and(|p| p.ephemeral) {
            let mut list = self.extensions(None);
            list.retain(|e| e.incognito);
            for e in &mut list {
                e.options_url = None;
            }
            return list;
        }
        let mut list = self.installed_in(profile);
        list.retain(|e| e.action);
        list
    }

    /// The page an extension of `profile`'s context shows in place of
    /// Chromium's new tab page, and its name. With several, the one
    /// Chromium shows: the first of its overrides, asked of the context
    /// once it is open (`new_tab_pages`) and read from the profile's
    /// preferences file before (`installed`), so that Settings names the
    /// page New Tab then opens. The first by name where neither tells.
    /// None for an in-memory context: Chromium shows no extension's page as
    /// a private profile's new tab page either.
    pub fn new_tab_page(&self, profile: Option<&ContextProfile>) -> Option<NewTabPage> {
        if profile.is_some_and(|p| p.ephemeral) {
            return None;
        }
        let live = self.live_context(profile).as_ref().map(new_tab_pages);
        let rank = |e: &ExtensionInfo| match &live {
            Some(order) => override_rank(order, &e.id),
            None => e.new_tab_rank,
        };
        // `min_by_key` keeps the first of equals: the list is sorted by name.
        let first = (self.installed_in(profile).into_iter())
            .filter(|e| e.new_tab_page.is_some())
            .min_by_key(rank)?;
        Some(NewTabPage {
            url: first.new_tab_page?,
            name: first.name,
        })
    }

    /// The context of `profile` if it is open: the default profile's always
    /// is, another one's once a page of it was.
    fn live_context(&self, profile: Option<&ContextProfile>) -> Option<RequestContext> {
        match profile.map(|p| p.id.as_str()).unwrap_or_default() {
            "" => request_context_get_global_context(),
            id => self.lock().contexts.get(id).cloned(),
        }
    }

    /// Installed extensions of lasting profile `profile` (`installed`), as
    /// they are now.
    fn installed_in(&self, profile: Option<&ContextProfile>) -> Vec<ExtensionInfo> {
        let dir = match profile.filter(|p| !p.id.is_empty()) {
            Some(p) => self.config.profile_dir(&p.id),
            None => self.config.default_profile_dir(),
        };
        // Installs land in Secure Preferences, Chromium's pins in Preferences.
        let stamp = ["Preferences", "Secure Preferences"]
            .iter()
            .filter_map(|f| {
                std::fs::metadata(dir.join(f))
                    .and_then(|m| m.modified())
                    .ok()
            })
            .max();
        let cached = (self.lock().extensions.by_profile.get(&dir))
            .filter(|(seen, _)| *seen == stamp)
            .map(|(_, list)| list.clone());
        let mut list = cached.unwrap_or_else(|| {
            let list = installed(&dir, &self.config.load_extensions);
            (self.lock().extensions.by_profile).insert(dir, (stamp, list.clone()));
            list
        });
        let context = self.live_context(profile);
        // What was removed or turned off since the file was written. Read
        // once: CEF copies the settings of every extension on each read,
        // and this runs with every state the sidebar gets.
        if let Some(value) = context
            .as_ref()
            .and_then(|ctx| ctx.preference(Some(&CefString::from(SETTINGS))))
            && let Some(settings) = value.dictionary()
        {
            list.retain(|e| live_on(&settings, &e.id) != Some(false));
        }
        if let Some(pins) = context.as_ref().and_then(live_pins) {
            for e in &mut list {
                e.chromium_pinned = pins.contains(&e.id);
            }
        }
        list
    }

    /// The icon file of extension `id` (from any profile listed so far).
    pub(crate) fn extension_icon(&self, id: &str) -> Option<PathBuf> {
        self.lock()
            .extensions
            .by_profile
            .values()
            .flat_map(|(_, list)| list)
            .find(|e| e.id == id)
            .and_then(|e| e.icon.clone())
    }

    /// What the menu bar's Extensions menu lists when it opens: the
    /// extensions of `profile` (read fresh then), `pinned` marked as in the
    /// sidebar.
    #[allow(clippy::unused_self)] // per-platform: only macOS has a menu bar
    pub fn set_extension_menu(&self, profile: Option<ContextProfile>, pinned: Vec<String>) {
        #[cfg(target_os = "macos")]
        crate::menubar::set_extensions(profile, pinned);
        #[cfg(not(target_os = "macos"))]
        let _ = (profile, pinned);
    }

    /// Run extension `extension`'s action (open its popup) for page `id`.
    pub fn open_extension(&self, id: ContentId, extension: &str) {
        if !is_extension_id(extension) || !crate::devpipe::is_open() {
            return;
        }
        // Only an extension listed for the page's profile: with the official
        // CEF, Chromium ends the whole program for one it has not loaded
        // there (a stale button, a leftover from `--load-extension`).
        let profile = self.content_profile(id);
        if !self
            .extensions(profile.as_ref())
            .iter()
            .any(|e| e.id == extension)
        {
            crate::trace(&format!(
                "extension action {extension}: not listed for the page's profile"
            ));
            return;
        }
        // A system page made a moment ago, whose shadow Chromium is still
        // making: the action runs once the shadow is there (`shadow.rs`).
        {
            let mut inner = self.lock();
            let shadow = inner.contents.get_mut(&id).and_then(|c| c.shadow.as_mut());
            if let Some(shadow) = shadow.filter(|s| s.browser.is_none()) {
                shadow.asked = Some(extension.to_string());
                return;
            }
        }
        // Wayland: the popup is a bubble inside the page's bubble, and
        // Chromium activates one level only, so it gets keys only while the
        // page's bubble is the frame's active one. A click in the sidebar
        // made the frame itself active: hand the page the keyboard first.
        #[cfg(target_os = "linux")]
        self.focus_content(id);
        // Extensions ask Chromium for the tab in front as the active tab of
        // the window focused last. Every page is a window of its own to
        // Chromium, and its list of windows by activation follows the
        // system's window activation, which on Linux never reaches a page
        // window, not even with a click into it. `Target.activateTarget`
        // activates the page through Chromium's own window code, which puts
        // the page's window first in that list at once, on every system; the
        // action is sent after it on the same pipe.
        let extension = extension.to_string();
        let asked = std::time::Instant::now();
        self.with_tab_target(id, move |tab| {
            let (chromium, window) = (Engine::global().lock().contents.get(&id))
                .map(|c| (c.browser.is_some(), c.window.clone()))
                .unwrap_or_default();
            if chromium {
                crate::devpipe::call("Target.activateTarget", &json!({ "targetId": tab }), |r| {
                    if let Err(e) = r {
                        crate::trace(&format!("extension action: cannot activate the page: {e}"));
                    }
                });
            } else if let Some(window) = window {
                // A system page's tab is its shadow, whose window stays
                // hidden: only the page's own window is activated.
                window.activate();
            }
            crate::devpipe::call(
                "Extensions.triggerAction",
                &json!({ "id": extension, "targetId": tab }),
                move |r| {
                    let took = asked.elapsed().as_millis();
                    match r {
                        Ok(_) => crate::trace(&format!("extension action {extension}: {took} ms")),
                        Err(e) => crate::trace(&format!(
                            "extension action {extension} failed after {took} ms: {e}"
                        )),
                    }
                },
            );
        });
    }

    /// Call `f` with page `id`'s tab target (the `DevTools` id of the tab that
    /// holds the page, or a system page's shadow), found once and
    /// remembered. Every page window is a browser window of its own, so the tab is the one in the page's window:
    /// the page names its own target, the browser-wide session gives that
    /// target's window and the tabs, and the tab with the same window wins
    /// (tabs showing the page's address are asked first).
    fn with_tab_target(&self, id: ContentId, f: impl FnOnce(String) + Send + 'static) {
        // Its own statement: `f` runs without the engine's lock, which it
        // may take itself.
        let known = (self.lock().contents.get(&id)).and_then(|c| c.tab_target.clone());
        if let Some(tab) = known {
            f(tab);
            return;
        }
        // The page may change its engine while its tab is looked for: the
        // tab found then belongs to the page that was, not to the one under
        // the same id now.
        let Some(serial) = self.lock().contents.get(&id).map(|c| c.serial) else {
            return;
        };
        let found = move |tab: String| {
            {
                let mut inner = Engine::global().lock();
                let Some(c) = inner.contents.get_mut(&id).filter(|c| c.serial == serial) else {
                    return;
                };
                c.tab_target = Some(tab.clone());
            }
            f(tab);
        };
        let reply = Box::new(move |r: Result<Value, String>| {
            let page = r.ok().and_then(|v| {
                let info = v.get("targetInfo")?;
                let text = |k: &str| info.get(k).and_then(Value::as_str).map(str::to_string);
                Some((text("targetId")?, text("url").unwrap_or_default()))
            });
            let Some((page, url)) = page else {
                crate::trace("extension action: the page has no Chromium tab");
                return;
            };
            crate::devpipe::call(
                "Browser.getWindowForTarget",
                &json!({ "targetId": page }),
                move |r| {
                    let Some(window) = r.ok().and_then(|v| v.get("windowId")?.as_i64()) else {
                        return;
                    };
                    crate::devpipe::call(
                        "Target.getTargets",
                        &json!({ "filter": [{ "type": "tab" }] }),
                        move |r| {
                            let mut tabs: Vec<(bool, String)> = r
                                .ok()
                                .and_then(|v| v.get("targetInfos")?.as_array().cloned())
                                .unwrap_or_default()
                                .iter()
                                .filter_map(|t| {
                                    let tab = t.get("targetId")?.as_str()?.to_string();
                                    Some((
                                        t.get("url").and_then(Value::as_str) != Some(url.as_str()),
                                        tab,
                                    ))
                                })
                                .collect();
                            tabs.sort();
                            let candidates =
                                tabs.into_iter().map(|(_, tab)| tab).collect::<Vec<_>>();
                            tab_in_window(candidates.into_iter(), window, Box::new(found));
                        },
                    );
                },
            );
        });
        // A system page is among Chromium's tabs through its shadow.
        self.devtools_at(
            self.tab_host(id),
            id,
            "Target.getTargetInfo",
            &json!({}),
            reply,
        );
    }
}

/// Ask the `candidates` (tab targets) one by one for their window and hand
/// the first in `window` to `found`.
fn tab_in_window(
    mut candidates: std::vec::IntoIter<String>,
    window: i64,
    found: Box<dyn FnOnce(String) + Send>,
) {
    let Some(tab) = candidates.next() else {
        crate::trace("extension action: no tab for the page");
        return;
    };
    crate::devpipe::call(
        "Browser.getWindowForTarget",
        &json!({ "targetId": tab }),
        move |r| {
            if r.ok().and_then(|v| v.get("windowId")?.as_i64()) == Some(window) {
                found(tab);
            } else {
                tab_in_window(candidates, window, found);
            }
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn lists_enabled_extensions_with_actions_and_their_localised_names() {
        let tmp = std::env::temp_dir().join(format!("magnetite-ext-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let store = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let unpacked = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        let disabled = "cccccccccccccccccccccccccccccccc";
        let no_action = "dddddddddddddddddddddddddddddddd";
        let component = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
        let page_action = "ffffffffffffffffffffffffffffffff";
        let leftover = "iiiiiiiiiiiiiiiiiiiiiiiiiiiiiiii";
        let dev = tmp.join("dev");
        write(
            &tmp.join(format!("Extensions/{store}/1.0/manifest.json")),
            r#"{"name":"__MSG_extName__","default_locale":"en","manifest_version":3,"action":{"default_icon":{"16":"i16.png","38":"i38.png","19":"i19.png"}},"options_ui":{"page":"options.html"}}"#,
        );
        write(
            &tmp.join(format!("Extensions/{store}/1.0/_locales/en/messages.json")),
            r#"{"extname":{"message":"Vault"}}"#,
        );
        write(
            &dev.join("manifest.json"),
            r#"{"name":"Ad Blocker","browser_action":{},"icons":{"128":"big.png"}}"#,
        );
        write(
            &tmp.join(format!("Extensions/{disabled}/1.0/manifest.json")),
            r#"{"name":"Off","action":{}}"#,
        );
        write(
            &tmp.join(format!("Extensions/{no_action}/1.0/manifest.json")),
            r#"{"name":"Background only"}"#,
        );
        write(
            &tmp.join(format!("Extensions/{leftover}/1.0/manifest.json")),
            // Manifest V3 ignores a leftover Manifest V2 action.
            r#"{"name":"Leftover key","manifest_version":3,"browser_action":{}}"#,
        );
        write(
            &tmp.join(format!("Extensions/{page_action}/1.0/manifest.json")),
            r#"{"name":"Feeds","manifest_version":2,"page_action":{"default_icon":"feed.png"}}"#,
        );
        let prefs = json!({ "extensions": { "settings": {
            store: { "location": 1, "path": format!("{store}/1.0"), "disable_reasons": [] },
            unpacked: { "location": 4, "path": dev.to_string_lossy() },
            disabled: { "location": 1, "path": format!("{disabled}/1.0"), "disable_reasons": [1] },
            no_action: { "location": 1, "path": format!("{no_action}/1.0") },
            component: { "location": 5, "path": "/somewhere/pdf" },
            page_action: { "location": 1, "path": format!("{page_action}/1.0") },
            leftover: { "location": 1, "path": format!("{leftover}/1.0") },
        }}});
        write(&tmp.join(format!("Extensions/{store}/1.0/i38.png")), "png");
        write(
            &tmp.join(format!("Extensions/{page_action}/1.0/feed.png")),
            "png",
        );
        write(&dev.join("big.png"), "png");
        write(&tmp.join("Secure Preferences"), &prefs.to_string());
        let pins = json!({ "extensions": { "pinned_extensions": [store] } });
        write(&tmp.join("Preferences"), &pins.to_string());

        let list = installed(&tmp, &[]);
        let names: Vec<&str> = list.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Ad Blocker", "Feeds", "Vault"]);
        let vault = &list[2];
        assert!(vault.chromium_pinned && !list[0].chromium_pinned);
        let real = |p: PathBuf| p.canonicalize().unwrap();
        assert_eq!(
            vault.icon,
            Some(real(tmp.join(format!("Extensions/{store}/1.0/i38.png"))))
        );
        assert_eq!(
            vault.options_url.as_deref(),
            Some(format!("chrome-extension://{store}/options.html").as_str())
        );
        assert_eq!(list[0].icon, Some(real(dev.join("big.png"))));
        assert_eq!(
            list[1].icon,
            Some(real(
                tmp.join(format!("Extensions/{page_action}/1.0/feed.png"))
            ))
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn a_new_tab_page_is_read_with_or_without_an_action() {
        let tmp = std::env::temp_dir().join(format!("magnetite-ext-ntp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let page_only = "jjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjj";
        let both = "kkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkk";
        write(
            &tmp.join(format!("Extensions/{page_only}/1.0/manifest.json")),
            r#"{"name":"Start","manifest_version":3,"chrome_url_overrides":{"newtab":"/start.html"}}"#,
        );
        write(
            &tmp.join(format!("Extensions/{both}/1.0/manifest.json")),
            r#"{"name":"Tabs","manifest_version":3,"action":{},"chrome_url_overrides":{"newtab":"tab.html"}}"#,
        );
        let prefs = json!({ "extensions": { "settings": {
            page_only: { "location": 1, "path": format!("{page_only}/1.0") },
            both: { "location": 1, "path": format!("{both}/1.0") },
        }}});
        write(&tmp.join("Secure Preferences"), &prefs.to_string());

        let list = installed(&tmp, &[]);
        let read: Vec<_> = (list.iter())
            .map(|e| (e.name.as_str(), e.action, e.new_tab_page.as_deref()))
            .collect();
        // Not in Chromium's overrides: neither comes before the other.
        assert!(list.iter().all(|e| e.new_tab_rank == usize::MAX));
        let start = format!("chrome-extension://{page_only}/start.html");
        let tab = format!("chrome-extension://{both}/tab.html");
        assert_eq!(
            read,
            [
                ("Start", false, Some(start.as_str())),
                ("Tabs", true, Some(tab.as_str()))
            ]
        );

        // Chromium's order, from the file, without what it has switched off: the
        // second by name is the one it shows.
        let overrides = json!({ "extensions": { "chrome_url_overrides": { "newtab": [
            { "active": false, "entry": start },
            { "active": true, "entry": tab },
            { "active": true, "entry": start },
        ]}}});
        write(&tmp.join("Preferences"), &overrides.to_string());
        let first = (installed(&tmp, &[]).into_iter()).min_by_key(|e| e.new_tab_rank);
        assert_eq!(first.map(|e| e.name).as_deref(), Some("Tabs"));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn command_line_extensions_are_listed_only_while_loaded() {
        let tmp = std::env::temp_dir().join(format!("magnetite-ext-cli-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let given = "gggggggggggggggggggggggggggggggg";
        let earlier = "hhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhh";
        for (dir, name) in [("given", "Given"), ("earlier", "Earlier")] {
            write(
                &tmp.join(dir).join("manifest.json"),
                &format!(r#"{{"name":"{name}","browser_action":{{}}}}"#),
            );
        }
        let prefs = json!({ "extensions": { "settings": {
            given: { "location": 8, "path": tmp.join("given").to_string_lossy() },
            earlier: { "location": 8, "path": tmp.join("earlier").to_string_lossy() },
        }}});
        write(&tmp.join("Secure Preferences"), &prefs.to_string());

        // The folder as the command line gave it, not as Chromium wrote it.
        let list = installed(&tmp, &[tmp.join("given").join(".")]);
        let names: Vec<&str> = list.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Given"]);
        assert_eq!(installed(&tmp, &[]), []);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn files_outside_the_extension_are_never_read() {
        let tmp = std::env::temp_dir().join(format!("magnetite-ext-inside-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let ext = tmp.join("ext");
        write(&ext.join("icons/a.png"), "png");
        write(&tmp.join("secret.txt"), "secret");
        let real = ext.canonicalize().unwrap();
        assert_eq!(inside(&ext, "icons/a.png"), Some(real.join("icons/a.png")));
        assert_eq!(inside(&ext, "/icons/a.png"), Some(real.join("icons/a.png")));
        assert!(inside(&ext, "../secret.txt").is_none());
        assert!(inside(&ext, "missing.png").is_none());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(tmp.join("secret.txt"), ext.join("link.png")).unwrap();
            assert!(
                inside(&ext, "link.png").is_none(),
                "a link out of the folder"
            );
        }
        assert!(is_extension_id("nngceckbapebfimnlniiiahkandclblb"));
        assert!(!is_extension_id("../../etc"));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
