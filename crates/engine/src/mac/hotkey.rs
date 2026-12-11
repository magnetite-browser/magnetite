//! The system-wide quick search key, through Carbon's
//! `RegisterEventHotKey`: macOS reports only that combination to us, from
//! any app, without the accessibility permission a key monitor would need.
//! A press reaches the app as `Shortcut::NewMini`. Another app that holds
//! the combination already wins; Magnetite then does without (traced).

use std::cell::Cell;
use std::ffi::c_void;

use super::webkit::windows_key;
use crate::engine::Engine;
use crate::events::{EngineEvent, Shortcut};
use crate::keymap::Combo;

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

/// The key code (`kVK_…`) of the key that is `combo`'s key on the current
/// keyboard layout: the key a press of which Magnetite reads as it
/// (`windows_key`), so ⌘Z is where Z is on a German keyboard too. A later
/// switch of layout leaves the registered key where it was.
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
        let found = (0..0x80u16).find(|&code| {
            let typed = (!layout.is_null()).then(|| typed(layout, code)).flatten();
            windows_key(typed, code) == Some(combo.key_code())
        });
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
        crate::trace(&format!("no key for the quick search's {combo}"));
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
            crate::trace(&format!(
                "quick search key {combo} registered (key {code:#x})"
            ));
        } else {
            // Most likely another app holds the combination.
            crate::trace(&format!(
                "quick search key {combo} not registered ({status})"
            ));
        }
    }
}
