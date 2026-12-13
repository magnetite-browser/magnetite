//! The system-wide quick search key, through Carbon's
//! `RegisterEventHotKey`: macOS reports only that combination to us, from
//! any app, without the accessibility permission a key monitor would need.
//! A press reaches the app as `Shortcut::NewMini`. macOS 27 registers the
//! keys even while another app has registered the same ones (seen with
//! `kEventHotKeyExclusive` too); which of the two then gets a press is not
//! known.

use std::cell::Cell;
use std::ffi::c_void;

use super::webkit::windows_key;
use crate::engine::Engine;
use crate::events::{EngineEvent, Shortcut};
use crate::keymap::{Combo, refusal};

type OsStatus = i32;
type EventTargetRef = *mut c_void;
type EventRef = *mut c_void;
type EventHandlerCallRef = *mut c_void;
type EventHandlerRef = *mut c_void;
type EventHotKeyRef = *mut c_void;
type EventHandler = extern "C" fn(EventHandlerCallRef, EventRef, *mut c_void) -> OsStatus;
/// `TISInputSourceRef`, `CFDataRef`, `CFStringRef`.
type CfRef = *const c_void;

#[repr(C)]
struct EventTypeSpec {
    event_class: u32,
    event_kind: u32,
}

#[repr(C)]
struct EventHotKeyId {
    signature: u32,
    id: u32,
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> EventTargetRef;
    fn InstallEventHandler(
        target: EventTargetRef,
        handler: EventHandler,
        num_types: usize,
        list: *const EventTypeSpec,
        user_data: *mut c_void,
        out_ref: *mut EventHandlerRef,
    ) -> OsStatus;
    fn RegisterEventHotKey(
        key_code: u32,
        modifiers: u32,
        id: EventHotKeyId,
        target: EventTargetRef,
        options: u32,
        out_ref: *mut EventHotKeyRef,
    ) -> OsStatus;
    fn UnregisterEventHotKey(hot_key: EventHotKeyRef) -> OsStatus;
    fn TISCopyCurrentASCIICapableKeyboardLayoutInputSource() -> CfRef;
    fn TISGetInputSourceProperty(source: CfRef, key: CfRef) -> CfRef;
    static kTISPropertyUnicodeKeyLayoutData: CfRef;
    fn LMGetKbdType() -> u8;
    fn UCKeyTranslate(
        layout: *const c_void,
        key_code: u16,
        key_action: u16,
        modifier_key_state: u32,
        keyboard_type: u32,
        options: u32,
        dead_key_state: *mut u32,
        max_length: usize,
        actual_length: *mut usize,
        text: *mut u16,
    ) -> OsStatus;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFDataGetBytePtr(data: CfRef) -> *const u8;
    fn CFRelease(object: CfRef);
}

/// `kEventClassKeyboard` and `kEventHotKeyPressed`.
const KEYBOARD: u32 = u32::from_be_bytes(*b"keyb");
const HOT_KEY_PRESSED: u32 = 5;
/// `cmdKey`, `shiftKey`, `optionKey`, `controlKey`.
const CMD: u32 = 1 << 8;
const SHIFT: u32 = 1 << 9;
const OPTION: u32 = 1 << 11;
const CONTROL: u32 = 1 << 12;
/// `kUCKeyActionDisplay` and `kUCKeyTranslateNoDeadKeysMask`.
const KEY_DISPLAY: u16 = 3;
const NO_DEAD_KEYS: u32 = 1;
/// Names our hot key to Carbon (any four characters of ours).
const SIGNATURE: u32 = u32::from_be_bytes(*b"MgQS");

thread_local! {
    /// The registered key and its keys, while there is one.
    static HOT_KEY: Cell<(EventHotKeyRef, Option<Combo>)> =
        const { Cell::new((std::ptr::null_mut(), None)) };
    /// The press handler is installed (once, for the app's lifetime).
    static HANDLER: Cell<bool> = const { Cell::new(false) };
}

extern "C" fn pressed(
    _call: EventHandlerCallRef,
    _event: EventRef,
    _data: *mut c_void,
) -> OsStatus {
    Engine::global().emit(EngineEvent::Shortcut {
        from: None,
        shortcut: Shortcut::NewMini,
    });
    0
}

/// The character the key `key_code` types without modifiers on `layout`
/// (a `UCKeyboardLayout`).
fn typed(layout: *const c_void, key_code: u16) -> Option<char> {
    let mut dead = 0;
    let mut text = [0u16; 4];
    let mut length = 0;
    // SAFETY: `layout` is the layout data of an input source that is still
    // held; the buffers are ours and as long as said.
    let status = unsafe {
        UCKeyTranslate(
            layout,
            key_code,
            KEY_DISPLAY,
            0,
            u32::from(LMGetKbdType()),
            NO_DEAD_KEYS,
            &raw mut dead,
            text.len(),
            &raw mut length,
            text.as_mut_ptr(),
        )
    };
    (status == 0 && length == 1)
        .then(|| char::from_u32(u32::from(text[0])))
        .flatten()
}

/// What the keys of the main block type on a US keyboard, by key code
/// (`kVK_ANSI_…`) up to `kVK_ANSI_Grave`; a space for keys read by where
/// they lie (`windows_key`: Return, Tab, Space, the ISO keyboard's extra key).
const US: &[u8; 0x33] = b"ASDFHGZXCV BQWERTY123465=97-80]OU[IP LJ'K;\\,/NM.  `";

/// The key code (`kVK_…`) of the key Magnetite reads as `key` (a Windows key
/// code, `windows_key`) on a keyboard layout where the key with code `c`
/// types `typed(c)`. A digit is the key where it lies (on a French keyboard
/// that key types an apostrophe); other keys follow the layout, so ⌘Z is
/// where Z is on a German keyboard too. A key the layout types nowhere in
/// the main block (`=` on a German one) is where a US keyboard has it. Never
/// a key of the number pad, which many keyboards lack.
fn place(key: i32, typed: impl Fn(u16) -> Option<char>) -> Option<u16> {
    // 0x41 to 0x5C: the number pad, and keys no shortcut uses (F18–F20, volume).
    let main = || (0..0x80u16).filter(|code| !(0x41..=0x5C).contains(code));
    let digit = (0x30..=0x39).contains(&key);
    let on_layout = |code: &u16| !digit && windows_key(typed(*code), *code) == Some(key);
    let on_us = |code: &u16| {
        let typed = US.get(usize::from(*code)).map(|c| char::from(*c));
        windows_key(typed, *code) == Some(key)
    };
    main().find(on_layout).or_else(|| main().find(on_us))
}

/// Whether `combo`, found at the key with code `code` (`place`), would
/// take keys with a fixed meaning there: a key found by where a US keyboard
/// has it may be another key on this layout (a German keyboard types `-`
/// where a US one has `/`, and ⌘- zooms out; a French one types the
/// apostrophe on the key of 4, and ⌘4 chooses a tab). A key counts as what
/// it types and, a digit key, also as the digit where it lies, as pages
/// read the digits that choose a tab.
fn fixed_here(combo: Combo, code: u16, typed: impl Fn(u16) -> Option<char>) -> bool {
    let readings = [windows_key(typed(code), code), windows_key(None, code)];
    (readings.into_iter().flatten().filter_map(Combo::of_key)).any(|mut here| {
        (here.primary, here.ctrl, here.alt, here.shift) =
            (combo.primary, combo.ctrl, combo.alt, combo.shift);
        here != combo && refusal(here).is_some()
    })
}

/// The key code (`kVK_…`) of `combo`'s key on the current keyboard layout
/// (`place`); none where the layout has no such key, or where that key
/// with these modifiers has a fixed meaning (`fixed_here`). A later switch
/// of layout leaves the registered key where it was.
fn key_code(combo: Combo) -> Option<u32> {
    // SAFETY: the input source is released below; its layout data lives
    // as long as it does and is only read.
    unsafe {
        let source = TISCopyCurrentASCIICapableKeyboardLayoutInputSource();
        let data = if source.is_null() {
            std::ptr::null()
        } else {
            TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData)
        };
        let layout = if data.is_null() {
            std::ptr::null()
        } else {
            CFDataGetBytePtr(data).cast::<c_void>()
        };
        let typed_here = |code| (!layout.is_null()).then(|| typed(layout, code)).flatten();
        let found = place(combo.key_code(), typed_here)
            .filter(|code| !fixed_here(combo, *code, typed_here));
        if !source.is_null() {
            CFRelease(source);
        }
        found.map(u32::from)
    }
}

/// Register `keys` system-wide in place of the keys registered so far, or
/// none (`None`). Main thread only.
pub fn set_quick_search_hotkey(keys: Option<Combo>) {
    // Keys that could not be registered are tried again.
    let (registered, had) = HOT_KEY.get();
    if had == keys {
        return;
    }
    if !registered.is_null() {
        // SAFETY: the reference came from RegisterEventHotKey and is
        // released once.
        let status = unsafe { UnregisterEventHotKey(registered) };
        crate::trace(&format!("quick search key released ({status})"));
    }
    HOT_KEY.set((std::ptr::null_mut(), None));
    let Some(combo) = keys else {
        return;
    };
    let Some(code) = key_code(combo) else {
        crate::trace("no key for the quick search on this keyboard layout");
        return;
    };
    let modifiers = [
        (combo.primary, CMD),
        (combo.ctrl, CONTROL),
        (combo.alt, OPTION),
        (combo.shift, SHIFT),
    ]
    .into_iter()
    .filter_map(|(held, flag)| held.then_some(flag))
    .fold(0, |all, flag| all | flag);
    // SAFETY: Carbon calls on the main thread with valid out pointers; the
    // handler is a plain function that lives as long as the process.
    unsafe {
        if !HANDLER.get() {
            let spec = EventTypeSpec {
                event_class: KEYBOARD,
                event_kind: HOT_KEY_PRESSED,
            };
            let mut handler = std::ptr::null_mut();
            let status = InstallEventHandler(
                GetApplicationEventTarget(),
                pressed,
                1,
                &spec,
                std::ptr::null_mut(),
                &mut handler,
            );
            if status != 0 {
                crate::trace(&format!(
                    "cannot listen for the quick search key ({status})"
                ));
                return;
            }
            HANDLER.set(true);
        }
        let mut hot_key = std::ptr::null_mut();
        let id = EventHotKeyId {
            signature: SIGNATURE,
            id: 1,
        };
        let status = RegisterEventHotKey(
            code,
            modifiers,
            id,
            GetApplicationEventTarget(),
            0,
            &mut hot_key,
        );
        if status == 0 {
            HOT_KEY.set((hot_key, Some(combo)));
            crate::trace("quick search key registered");
        } else {
            // Why is not known: on macOS 27 the call succeeds even while
            // another app has registered the same keys.
            crate::trace(&format!("quick search key not registered ({status})"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A keyboard layout as `place` reads it: a US one but for `changes`,
    /// with a number pad that has 4, `=` and `/`.
    fn layout(changes: &'static [(u16, char)]) -> impl Fn(u16) -> Option<char> {
        const PAD: [(u16, char); 3] = [(0x56, '4'), (0x51, '='), (0x4B, '/')];
        move |code| {
            (changes.iter().chain(&PAD))
                .find(|(c, _)| *c == code)
                .map(|(_, typed)| *typed)
                .or_else(|| {
                    (US.get(usize::from(code))).map(|c| char::from(*c).to_ascii_lowercase())
                })
        }
    }

    #[test]
    fn keys_are_where_the_layout_has_them() {
        let key = |name: &str| name.parse::<Combo>().unwrap().key_code();
        let us = layout(&[]);
        for (name, code) in [
            ("Z", 0x06),
            ("4", 0x15),
            ("=", 0x18),
            ("Space", 0x31),
            ("F5", 0x60),
        ] {
            assert_eq!(place(key(name), &us), Some(code), "{name}");
        }
        // The French 4 types an apostrophe: the digit stays there, and so
        // does the apostrophe, which this layout types there.
        let french = layout(&[(0x15, '\''), (0x27, 'ù')]);
        assert_eq!(place(key("4"), &french), Some(0x15));
        assert_eq!(place(key("'"), &french), Some(0x15));
        // German: Z and Y change places; `=` and `/` only on the number pad.
        let german = layout(&[(0x06, 'y'), (0x10, 'z'), (0x18, '´'), (0x2C, '-')]);
        for (name, code) in [("Z", 0x10), ("Y", 0x06), ("=", 0x18), ("/", 0x2C)] {
            assert_eq!(place(key(name), &german), Some(code), "{name}");
        }
    }

    #[test]
    fn keys_that_are_a_fixed_shortcut_on_the_layout_are_left_alone() {
        let combo = |keys: &str| keys.parse::<Combo>().unwrap();
        let french = layout(&[(0x15, '\''), (0x27, 'ù')]);
        let german = layout(&[(0x06, 'y'), (0x10, 'z'), (0x18, '´'), (0x2C, '-')]);
        // ⌘' on the French key of 4 would be ⌘4; ⌘/ where German types `-` would be ⌘-.
        assert!(fixed_here(combo("primary+'"), 0x15, &french));
        assert!(fixed_here(combo("primary+/"), 0x2C, &german));
        // Other modifiers, or the key itself: nothing fixed.
        assert!(!fixed_here(combo("primary+ctrl+alt+'"), 0x15, &french));
        assert!(!fixed_here(combo("primary+4"), 0x15, &french));
        assert!(!fixed_here(
            combo("primary+ctrl+alt+Space"),
            0x31,
            layout(&[])
        ));
    }
}
