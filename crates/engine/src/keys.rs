//! Keyboard shortcut mapping for content windows.
//!
//! Chrome-style browsers route their built-in accelerators (Cmd+T, Cmd+W, …;
//! Ctrl outside macOS) through `CefCommandHandler::OnChromeCommand`; we
//! intercept those by IDC name. Keys Chrome does not bind reach our
//! `KeyboardHandler` (`client.rs`: before the page sees them, and after it
//! left them unhandled; a content window's own `OnKeyEvent` gets the few
//! that reach the window) and are matched here by key code and modifiers.

use cef::sys;
use cef::*;

use std::collections::HashSet;
#[cfg(not(target_os = "macos"))]
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, RwLock};
use std::time::{Duration, Instant};

use crate::client::host_of;
use crate::events::{DevPanel, Shortcut};
use crate::keymap::{Action, Combo, First, Overrides, Priorities};
use crate::sitedata::registrable_domain;

// The flags are `u32` on macOS and Linux and `i32` on Windows.
#[allow(clippy::unnecessary_cast, clippy::cast_sign_loss)]
const CMD_FLAG: u32 = sys::cef_event_flags_t::EVENTFLAG_COMMAND_DOWN.0 as u32;
#[allow(clippy::unnecessary_cast, clippy::cast_sign_loss)]
const SHIFT: u32 = sys::cef_event_flags_t::EVENTFLAG_SHIFT_DOWN.0 as u32;
#[allow(clippy::unnecessary_cast, clippy::cast_sign_loss)]
const ALT: u32 = sys::cef_event_flags_t::EVENTFLAG_ALT_DOWN.0 as u32;
#[allow(clippy::unnecessary_cast, clippy::cast_sign_loss)]
const CTRL: u32 = sys::cef_event_flags_t::EVENTFLAG_CONTROL_DOWN.0 as u32;
/// The shortcut modifier: Cmd on macOS, Ctrl elsewhere.
const CMD: u32 = if cfg!(target_os = "macos") {
    CMD_FLAG
} else {
    CTRL
};
/// The modifier of the space digits: Ctrl on macOS. Elsewhere Ctrl is the
/// shortcut modifier and its digits select tabs, so the spaces get Alt.
const SPACE_DIGITS: u32 = if cfg!(target_os = "macos") { CTRL } else { ALT };

/// The keys of the actions as the user has them (Settings → Shortcuts), and
/// until when shortcuts are off because Settings records new keys.
static KEYS: RwLock<Option<Overrides>> = RwLock::new(None);
/// Who gets each action's keys first, as the user has it (the same page).
static FIRST: RwLock<Option<Priorities>> = RwLock::new(None);
/// Sites (registrable domains) whose pages get every shortcut's keys first
/// (the site panel).
static PAGE_FIRST_SITES: RwLock<Option<HashSet<String>>> = RwLock::new(None);
static PAUSED_UNTIL: Mutex<Option<Instant>> = Mutex::new(None);
/// The keys that spaces have of their own (from the app).
static SPACE_KEYS: RwLock<Vec<Combo>> = RwLock::new(Vec::new());

/// Use these keys from now on, and give them first to whom `priorities` says.
fn set_overrides(overrides: &Overrides, priorities: &Priorities) {
    if let Ok(mut keys) = KEYS.write() {
        *keys = Some(overrides.clone());
    }
    if let Ok(mut first) = FIRST.write() {
        *first = Some(priorities.clone());
    }
}

/// The sites (registrable domains) whose pages get the keys of every
/// shortcut first, whatever the shortcut's own choice says.
pub fn set_page_first_sites(sites: impl IntoIterator<Item = String>) {
    *PAGE_FIRST_SITES
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(sites.into_iter().collect());
}

/// Whether `event` is a shortcut's key pressed in a page of a site that
/// gets those first. `url` is asked for the page's address only for such a
/// key, and only while there are such sites.
pub fn page_first_site(event: &KeyEvent, url: impl FnOnce() -> Option<String>) -> bool {
    let Ok(sites) = PAGE_FIRST_SITES.read() else {
        return false;
    };
    let Some(sites) = sites.as_ref().filter(|sites| !sites.is_empty()) else {
        return false;
    };
    if pressed(event).and_then(action_for).is_none() {
        return false;
    }
    let site = url().and_then(|url| host_of(&url).map(|h| registrable_domain(&h)));
    site.is_some_and(|site| sites.contains(&site))
}

/// Who gets the keys of `action` first now; the page, on a site that gets
/// every shortcut's keys first (`site`).
fn first(action: Action, site: bool) -> First {
    if site {
        return First::Page;
    }
    match FIRST.read().ok().as_deref() {
        Some(Some(priorities)) => priorities.first(action),
        _ => action.default_first(),
    }
}

/// Stop matching shortcuts until `until` (`None`: match again), so the
/// keys pressed reach the Settings page that records them.
fn pause(until: Option<Instant>) {
    if let Ok(mut paused) = PAUSED_UNTIL.lock() {
        *paused = until;
    }
}

pub fn paused() -> bool {
    (PAUSED_UNTIL.lock().ok())
        .and_then(|until| *until)
        .is_some_and(|until| Instant::now() < until)
}

/// How long Settings may hold shortcuts off for one recording. The page
/// ends it itself; this is for a page that went away meanwhile.
const RECORDING: Duration = Duration::from_secs(20);

impl crate::Engine {
    /// Use the user's keys for the shortcuts from now on (Settings →
    /// Shortcuts), in the pages, in the menu bar and system-wide, and hand
    /// a key pressed in a page first to whom `priorities` says.
    pub fn set_shortcut_keys(&self, overrides: &Overrides, priorities: &Priorities) {
        set_overrides(overrides, priorities);
        #[cfg(target_os = "macos")]
        crate::menubar::apply_keys();
        apply_system_keys();
    }

    /// The keys that spaces have of their own (Settings → Shortcuts).
    /// Pressing one sends `Shortcut::SpaceKeys`, before the page sees the
    /// key; keys an action has stay that action's.
    pub fn set_space_keys(&self, keys: &[Combo]) {
        if let Ok(mut own) = SPACE_KEYS.write() {
            *own = keys.iter().map(|combo| combo.here()).collect();
        }
    }

    /// While Settings records new keys (`recording`) no shortcut runs, so
    /// the keys reach the page. It ends by itself after `RECORDING`.
    pub fn record_shortcut_keys(&self, recording: bool) {
        let until = recording.then(|| Instant::now() + RECORDING);
        pause(until);
        #[cfg(target_os = "macos")]
        crate::menubar::apply_keys();
        apply_system_keys();
        if let Some(until) = until {
            let end = move || {
                // Still this recording, not a later one.
                if PAUSED_UNTIL.lock().is_ok_and(|p| *p == Some(until)) {
                    crate::Engine::global().record_shortcut_keys(false);
                }
            };
            let wait = i64::try_from(RECORDING.as_millis()).unwrap_or(i64::MAX);
            Self::post_delayed(Box::new(end), wait);
        }
    }
}

/// The keys of `action` now (for the menu bar and the tab switcher).
pub fn combo_of(action: Action) -> Option<Combo> {
    match KEYS.read().ok()?.as_ref() {
        Some(keys) => keys.combo_of(action),
        None => action.default_combo(),
    }
}

/// The action whose keys `combo` is, of those matched in pages and the
/// sidebar: not one the system hands over (`Action::system_wide`).
fn action_for(combo: Combo) -> Option<Action> {
    let action = match KEYS.read().ok()?.as_ref() {
        Some(keys) => keys.action_for(combo),
        None => Overrides::default().action_for(combo),
    };
    action.filter(|a| !a.system_wide())
}

/// Register the keys of the quick search with the system, which then hands
/// them over from every app; none while Settings records keys, so that
/// they reach its page. Keys the system refuses stay unregistered (traced).
/// UI thread only.
fn apply_system_keys() {
    let keys = combo_of(Action::QuickSearch).filter(|_| !paused());
    #[cfg(target_os = "macos")]
    crate::mac::set_quick_search_hotkey(keys);
    #[cfg(target_os = "windows")]
    crate::win::set_quick_search_hotkey(keys);
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let _ = keys;
}

/// The shortcut of the space that has `combo`, if one does.
fn space_keys(combo: Combo) -> Option<Shortcut> {
    let combo = combo.here();
    (SPACE_KEYS.read().ok()?.contains(&combo)).then_some(Shortcut::SpaceKeys(combo))
}

/// The modifier flags held after the last key event any of our browsers
/// saw. Outside macOS, where the system cannot be asked, this is how the
/// end of a round of `Ctrl+Tab` (the tab switcher) is seen.
#[cfg(not(target_os = "macos"))]
static MODIFIERS: AtomicU32 = AtomicU32::new(0);

/// Note the modifiers of `event`; called for every key event before the
/// page sees it. Letting go of Ctrl or Alt clears its flag even where the
/// key-up still carries it (as under X11).
#[cfg(not(target_os = "macos"))]
pub fn note_modifiers(event: &KeyEvent) {
    // VK_CONTROL, VK_LCONTROL, VK_RCONTROL; VK_MENU, VK_LMENU, VK_RMENU.
    let released = match (event.type_ == KeyEventType::KEYUP, event.windows_key_code) {
        (true, 0x11 | 0xA2 | 0xA3) => CTRL,
        (true, 0x12 | 0xA4 | 0xA5) => ALT,
        _ => 0,
    };
    MODIFIERS.store(event.modifiers & !released, Ordering::Relaxed);
}

/// Whether Ctrl (`primary` or `ctrl`) and Alt, as asked, were still held at
/// the last key event.
#[cfg(not(target_os = "macos"))]
pub fn modifiers_held(primary: bool, ctrl: bool, alt: bool) -> bool {
    let wanted = (if primary || ctrl { CTRL } else { 0 }) | (if alt { ALT } else { 0 });
    MODIFIERS.load(Ordering::Relaxed) & wanted == wanted
}

/// A key-down event's key and modifiers.
fn pressed(event: &KeyEvent) -> Option<Combo> {
    if event.type_ != KeyEventType::RAWKEYDOWN && event.type_ != KeyEventType::KEYDOWN {
        return None;
    }
    let held = |flag: u32| event.modifiers & flag != 0;
    let mut combo = Combo::of_key(event.windows_key_code)?;
    combo.primary = held(CMD);
    // Outside macOS Ctrl is the shortcut modifier, and the only Control key.
    combo.ctrl = cfg!(target_os = "macos") && held(CTRL);
    combo.alt = held(ALT);
    combo.shift = held(SHIFT);
    Some(combo)
}

/// Map a raw key-down event to a shortcut that Magnetite gets first: matched
/// before the page sees the key, so web apps cannot take it (see
/// docs/spec/shortcuts.md, "Who gets a key first"). `site`: the page is of
/// a site that gets the keys first (`page_first_site`); the fixed keys and
/// those of a space stay Magnetite's there too.
pub fn shortcut_for_key(event: &KeyEvent, site: bool) -> Option<Shortcut> {
    let combo = pressed(event).filter(|_| !paused())?;
    let mods = event.modifiers & (CMD_FLAG | SHIFT | ALT | CTRL);
    let key = event.windows_key_code;
    // The digits are fixed: a tab or a space by its place.
    if (i32::from(b'1')..=i32::from(b'9')).contains(&key) && (mods == CMD || mods == SPACE_DIGITS) {
        let n = u8::try_from(key - i32::from(b'0')).ok()?;
        return Some(if mods == CMD {
            Shortcut::SelectTab(n)
        } else {
            Shortcut::SelectSpace(n)
        });
    }
    match action_for(combo) {
        Some(action) => (first(action, site) == First::Magnetite).then(|| action.shortcut()),
        None => space_keys(combo),
    }
}

/// Magnetite shortcuts a page may claim for itself: they are matched only after
/// the page had the key and did not handle it (`preventDefault`). `site`
/// as for `shortcut_for_key`.
pub fn yieldable_shortcut(event: &KeyEvent, site: bool) -> Option<Shortcut> {
    let combo = pressed(event).filter(|_| !paused())?;
    action_for(combo)
        .filter(|a| first(*a, site) == First::Page)
        .map(Action::shortcut)
}

/// The shortcut `event` is the key of, whoever gets it first: for a key
/// pressed where no page is to ask (the sidebar, the top bar), or that a
/// page's window was left with.
pub fn any_shortcut(event: &KeyEvent) -> Option<Shortcut> {
    shortcut_for_key(event, false).or_else(|| yieldable_shortcut(event, false))
}

/// Whether the event is a shortcut that the page gets first by something
/// the user changed: the choice itself, the page's site (`site`), or the
/// keys of a shortcut that goes to the page first. Chromium keeps some keys from pages itself (new tab,
/// close tab, …) and would run its own command for them, so it has to be
/// told to hand them on. A shortcut left as it came needs no telling: its
/// default keys are none of those.
pub fn yielded_by_choice(event: &KeyEvent, site: bool) -> bool {
    let Some(combo) = pressed(event).filter(|_| !paused()) else {
        return false;
    };
    action_for(combo).is_some_and(|action| {
        let untouched =
            action.default_first() == First::Page && action.default_combo() == Some(combo.here());
        first(action, site) == First::Page && !untouched
    })
}

/// Chromium's own zoom commands; we let Chromium zoom and then report it.
pub fn is_zoom_command(command_id: i32) -> bool {
    ["IDC_ZOOM_PLUS", "IDC_ZOOM_MINUS", "IDC_ZOOM_NORMAL"]
        .iter()
        .any(|name| command_id_for(name) == Some(command_id))
}

/// Keys that only mean something inside the peek window (and `Cmd+O` in a
/// mini window: "Open in").
pub fn peek_shortcut(event: &KeyEvent) -> Option<Shortcut> {
    if event.type_ != KeyEventType::RAWKEYDOWN && event.type_ != KeyEventType::KEYDOWN {
        return None;
    }
    let mods = event.modifiers & (CMD_FLAG | SHIFT | ALT | CTRL);
    match (mods, event.windows_key_code) {
        (0, 0x1B) => Some(Shortcut::ClosePeek),
        (m, k) if m == CMD && k == 'O' as i32 => Some(Shortcut::PeekToTab),
        _ => None,
    }
}

/// What to do with a command Chromium runs for one of its own keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChromeCommand {
    /// Not ours: Chromium goes on with it.
    Pass,
    /// The keys belong to no action any more: nothing happens.
    Drop,
    Run(Shortcut),
}

/// Map a Chrome command (by IDC name) to a shortcut. Chromium's keys are
/// fixed, ours are not: the command stands for the default keys of its
/// action, and what runs is the action that has those keys now.
pub fn shortcut_for_chrome_command(command_id: i32) -> ChromeCommand {
    const TABLE: &[(&str, Shortcut)] = &[
        ("IDC_NEW_TAB", Shortcut::NewTab),
        ("IDC_NEW_WINDOW", Shortcut::NewWindow),
        ("IDC_CLOSE_TAB", Shortcut::CloseTab),
        ("IDC_CLOSE_WINDOW", Shortcut::CloseWindow),
        ("IDC_FOCUS_LOCATION", Shortcut::FocusAddress),
        ("IDC_FOCUS_SEARCH", Shortcut::FocusAddress),
        ("IDC_SAVE_PAGE", Shortcut::ToggleSidebar),
        ("IDC_SHOW_DOWNLOADS", Shortcut::Downloads),
        ("IDC_BOOKMARK_THIS_TAB", Shortcut::TogglePin),
        ("IDC_RESTORE_TAB", Shortcut::ReopenClosed),
        ("IDC_NEW_INCOGNITO_WINDOW", Shortcut::NewSpace),
        ("IDC_SELECT_NEXT_TAB", Shortcut::NextTab),
        ("IDC_SELECT_PREVIOUS_TAB", Shortcut::PrevTab),
        ("IDC_SELECT_TAB_0", Shortcut::SelectTab(1)),
        ("IDC_SELECT_TAB_1", Shortcut::SelectTab(2)),
        ("IDC_SELECT_TAB_2", Shortcut::SelectTab(3)),
        ("IDC_SELECT_TAB_3", Shortcut::SelectTab(4)),
        ("IDC_SELECT_TAB_4", Shortcut::SelectTab(5)),
        ("IDC_SELECT_TAB_5", Shortcut::SelectTab(6)),
        ("IDC_SELECT_TAB_6", Shortcut::SelectTab(7)),
        ("IDC_SELECT_TAB_7", Shortcut::SelectTab(8)),
        ("IDC_SELECT_LAST_TAB", Shortcut::SelectTab(9)),
        ("IDC_COPY_URL", Shortcut::CopyLink),
        ("IDC_PRINT", Shortcut::Print),
        // Chromium's find keys (F3, Shift+F3 outside macOS) open our find
        // bar, not Chromium's (`find.rs`).
        ("IDC_FIND", Shortcut::Find),
        ("IDC_FIND_NEXT", Shortcut::FindNext),
        ("IDC_FIND_PREVIOUS", Shortcut::FindPrevious),
        ("IDC_SHOW_HISTORY", Shortcut::History),
        // Chromium's bookmarks bar and tab search, on the keys of ours.
        ("IDC_SHOW_BOOKMARK_BAR", Shortcut::BookmarkPage),
        ("IDC_TAB_SEARCH", Shortcut::Archive),
        // DevTools open through us, so they dock and get our menu items.
        ("IDC_DEV_TOOLS", Shortcut::ToggleDevTools),
        ("IDC_DEV_TOOLS_TOGGLE", Shortcut::ToggleDevTools),
        (
            "IDC_DEV_TOOLS_CONSOLE",
            Shortcut::DevPanel(DevPanel::Console),
        ),
        (
            "IDC_DEV_TOOLS_INSPECT",
            Shortcut::DevPanel(DevPanel::Picker),
        ),
    ];
    let Some((_, shortcut)) = TABLE
        .iter()
        .find(|(name, _)| command_id_for(name) == Some(command_id))
    else {
        return ChromeCommand::Pass;
    };
    let Some(keys) = Action::of(*shortcut).and_then(Action::default_combo) else {
        return ChromeCommand::Run(*shortcut);
    };
    if paused() {
        return ChromeCommand::Drop;
    }
    match action_for(keys)
        .map(Action::shortcut)
        .or_else(|| space_keys(keys))
    {
        Some(shortcut) => ChromeCommand::Run(shortcut),
        None => ChromeCommand::Drop,
    }
}

pub(crate) fn command_id_for(name: &str) -> Option<i32> {
    let c = std::ffi::CString::new(name).ok()?;
    // SAFETY: valid NUL-terminated string; CEF only reads it.
    let id = unsafe { sys::cef_id_for_command_id_name(c.as_ptr()) };
    (id > 0).then_some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: u8, modifiers: u32) -> KeyEvent {
        KeyEvent {
            type_: KeyEventType::RAWKEYDOWN,
            windows_key_code: i32::from(code),
            modifiers,
            ..Default::default()
        }
    }

    #[test]
    fn a_site_that_goes_first_gets_every_shortcut_but_the_fixed_keys() {
        let close = key(b'W', CMD);
        assert_eq!(shortcut_for_key(&close, false), Some(Shortcut::CloseTab));
        assert_eq!(shortcut_for_key(&close, true), None);
        assert_eq!(yieldable_shortcut(&close, true), Some(Shortcut::CloseTab));
        // Chromium keeps these keys from pages unless told.
        assert!(!yielded_by_choice(&close, false));
        assert!(yielded_by_choice(&close, true));
        let first_tab = key(b'1', CMD);
        assert_eq!(
            shortcut_for_key(&first_tab, true),
            Some(Shortcut::SelectTab(1))
        );

        set_page_first_sites(["figma.com".to_string()]);
        let on = |url: &'static str| page_first_site(&close, || Some(url.to_string()));
        assert!(on("https://www.figma.com/design/1"));
        assert!(!on("https://example.org/figma.com"));
        assert!(!on("magnetite://ui/settings"));
        // No shortcut's key: the address is not even asked for.
        assert!(!page_first_site(&key(b'A', 0), || unreachable!()));
    }
}
