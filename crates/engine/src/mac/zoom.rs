//! The way of a window into full screen for its page (`fullscreen.rs`).
//!
//! macOS animates pictures of the one window that goes, and none of the
//! windows lying in it, so the page would jump to its new size over a window
//! that follows later. Here both grow as one instead, as Chromium did it for
//! its own window (`browser_window_fullscreen_transition.mm`): the page lies
//! where it will be from the start, drawn small in the place of the window,
//! and grows from there; a picture of the window as it was lies over it,
//! grows along and fades away.

use super::{borderless_window, root_window};
use crate::engine::Engine;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::{MainThreadMarker, Message as _, msg_send, sel};
use objc2_app_kit::{NSColor, NSView, NSWindow, NSWindowStyleMask};
use objc2_foundation::{NSArray, NSNumber, NSPoint, NSRect, NSString, NSValue, ns_string};
use std::cell::{Cell, RefCell};

/// By then the window is in full screen, or will not be.
const GIVE_UP_MS: i64 = 3000;
/// By then the page has its new place (`hide_zooming_page`), or needs none.
const GIVE_UP_EARLY_MS: i64 = 500;

/// A window on its way into full screen for its page.
struct Zoom {
    /// Which one it is, of all since the start.
    number: u64,
    /// The main window, and whether it was opaque.
    frame: Retained<NSWindow>,
    frame_opaque: bool,
    /// The page's window, with what is changed of it meanwhile.
    page: Retained<NSWindow>,
    page_opaque: bool,
    page_background: Option<Retained<NSColor>>,
    page_shadow: bool,
    /// The window with the picture, and the layer that is the picture.
    picture: Retained<NSWindow>,
    layer: Retained<AnyObject>,
    /// Where the main window was.
    from: NSRect,
    /// The page goes to its new place, out of sight.
    hidden: bool,
    /// macOS asked for the animation.
    started: bool,
}

thread_local! {
    static ZOOM: RefCell<Option<Zoom>> = const { RefCell::new(None) };
    static COUNT: Cell<u64> = const { Cell::new(0) };
}

/// The animations' key on the layers of windows we do not own.
fn key() -> &'static NSString {
    ns_string!("magnetite-fullscreen")
}

/// The layer everything in `window` is drawn in.
fn root_layer(window: &NSWindow) -> Option<Retained<AnyObject>> {
    // SAFETY: the frame view of a live window, on the main thread.
    let view = window
        .contentView()
        .and_then(|c| unsafe { c.superview() })?;
    // SAFETY: as declared by NSView.
    unsafe { msg_send![&*view, layer] }
}

/// An animation of `path` between two values, each an `NSNumber` or an
/// `NSValue`.
fn animation(path: &str, from: &AnyObject, to: &AnyObject) -> Retained<AnyObject> {
    // SAFETY: CoreAnimation, with the types it declares.
    unsafe {
        let a: Retained<AnyObject> = msg_send![
            objc2::class!(CABasicAnimation),
            animationWithKeyPath: &*NSString::from_str(path)
        ];
        let _: () = msg_send![&*a, setFromValue: from];
        let _: () = msg_send![&*a, setToValue: to];
        a
    }
}

/// Run `parts` together on `layer` and keep their last values until they
/// are taken off (`key`).
fn animate(layer: &AnyObject, parts: &[Retained<AnyObject>], seconds: f64) {
    let parts = NSArray::from_retained_slice(parts);
    // SAFETY: CoreAnimation, with the types it declares.
    unsafe {
        let group: Retained<AnyObject> = msg_send![objc2::class!(CAAnimationGroup), animation];
        let _: () = msg_send![&*group, setAnimations: &*parts];
        let _: () = msg_send![&*group, setDuration: seconds];
        let _: () = msg_send![&*group, setRemovedOnCompletion: false];
        let _: () = msg_send![&*group, setFillMode: ns_string!("forwards")];
        let curve: Retained<AnyObject> = msg_send![
            objc2::class!(CAMediaTimingFunction),
            functionWithName: ns_string!("easeInEaseOut")
        ];
        let _: () = msg_send![&*group, setTimingFunction: &*curve];
        let _: () = msg_send![layer, addAnimation: &*group, forKey: key()];
    }
}

/// Keep `layer` out of sight (`true`) or show it again.
fn hide(layer: &AnyObject, hidden: bool) {
    /// Longer than any way into full screen (seconds).
    const LONG: f64 = 60.0;
    if hidden {
        let none = NSNumber::new_f64(0.0);
        animate(layer, &[animation("opacity", &none, &none)], LONG);
    } else {
        // SAFETY: as declared by CALayer.
        let () = unsafe { msg_send![layer, removeAnimationForKey: key()] };
    }
}

/// A picture of what `window` alone shows, as a `CGImage`. macOS lets every
/// program take one of its own windows. The function is looked up, as newer
/// systems may do without it: then there is no picture.
fn picture_of(window: &NSWindow) -> Option<Retained<AnyObject>> {
    type Create = unsafe extern "C" fn(NSRect, u32, u32, u32) -> *mut AnyObject;
    /// `kCGWindowListOptionIncludingWindow`.
    const THIS_WINDOW: u32 = 1 << 3;
    /// `kCGWindowImageBoundsIgnoreFraming`: without its shadow.
    const NO_SHADOW: u32 = 1;
    let number = u32::try_from(window.windowNumber()).ok()?;
    // SAFETY: the function has this signature in every macOS that has it;
    // `CGRectNull` asks for the window's own bounds, and the image is ours.
    unsafe {
        let create = libc::dlsym(libc::RTLD_DEFAULT, c"CGWindowListCreateImage".as_ptr());
        if create.is_null() {
            return None;
        }
        let create = std::mem::transmute::<*mut libc::c_void, Create>(create);
        let null = NSRect::new(
            NSPoint::new(f64::INFINITY, f64::INFINITY),
            objc2_foundation::NSSize::new(0.0, 0.0),
        );
        Retained::from_raw(create(null, THIS_WINDOW, number, NO_SHADOW))
    }
}

/// `window` and the visible windows lying in it, the backmost first.
fn with_parts(window: &NSWindow) -> Vec<Retained<NSWindow>> {
    fn collect(window: &NSWindow, into: &mut Vec<Retained<NSWindow>>) {
        for child in window.childWindows().iter().flatten() {
            if child.isVisible() {
                collect(&child, into);
                into.push(child);
            }
        }
    }
    let mut parts = vec![window.retain()];
    collect(window, &mut parts);
    parts.sort_by_key(|w| {
        // SAFETY: as declared by NSWindow (for scripting): 1 is the frontmost.
        let index: isize = unsafe { msg_send![&**w, orderedIndex] };
        std::cmp::Reverse(index)
    });
    parts
}

/// The page asks for full screen, for which the main window will go into it;
/// both by their content views. Puts the picture over them at once: the page
/// may draw itself alone in its old place before its window is asked. Then
/// comes `hide_zooming_page`, and the animation when macOS asks for it;
/// `end_page_zoom` tidies up, also if one of them does not come.
pub fn begin_page_zoom(frame: cef::sys::cef_window_handle_t, page: cef::sys::cef_window_handle_t) {
    end_page_zoom();
    let Some(mtm) = MainThreadMarker::new().filter(|_| !frame.is_null() && !page.is_null()) else {
        return;
    };
    // SAFETY: CEF hands us live content NSViews; we are on the main thread.
    let (frame, page): (&NSView, &NSView) = unsafe { (&*frame.cast(), &*page.cast()) };
    let (Some(frame), Some(page)) = (frame.window(), page.window()) else {
        return;
    };
    let Some(screen) = frame.screen() else { return };
    // SAFETY: as declared by NSWorkspace.
    let still: bool = unsafe {
        let workspace = objc2_app_kit::NSWorkspace::sharedWorkspace();
        msg_send![&*workspace, accessibilityDisplayShouldReduceMotion]
    };
    if still || root_window(&page) != frame {
        return;
    }
    let from = frame.frame();
    let over = screen.frame();
    let picture = borderless_window(mtm, over, false);
    picture.setIgnoresMouseEvents(true);
    picture.setAnimationBehavior(objc2_app_kit::NSWindowAnimationBehavior::None);
    picture.setLevel(frame.level() + 1);
    let Some(content) = picture.contentView() else {
        return;
    };
    content.setWantsLayer(true);
    // SAFETY: CoreAnimation messages to layers of our own window, with the
    // types it declares.
    let layer = unsafe {
        let Some(host): Option<Retained<AnyObject>> = msg_send![&*content, layer] else {
            return;
        };
        let new_layer = |at: NSRect| {
            let layer: Retained<AnyObject> = msg_send![objc2::class!(CALayer), layer];
            let _: () = msg_send![&*layer, setAnchorPoint: NSPoint::new(0.0, 0.0)];
            let _: () = msg_send![&*layer, setFrame: at];
            layer
        };
        let whole = new_layer(NSRect::new(
            NSPoint::new(from.origin.x - over.origin.x, from.origin.y - over.origin.y),
            from.size,
        ));
        for window in with_parts(&frame) {
            let Some(image) = picture_of(&window) else {
                // Without a picture the page alone grows.
                break;
            };
            let at = window.frame();
            let part = new_layer(NSRect::new(
                NSPoint::new(at.origin.x - from.origin.x, at.origin.y - from.origin.y),
                at.size,
            ));
            let _: () = msg_send![&*part, setContents: &*image];
            let _: () = msg_send![&*whole, addSublayer: &*part];
        }
        let _: () = msg_send![&*host, addSublayer: &*whole];
        whole
    };
    picture.orderFront(None);
    // On the screen now and not with the next frame.
    // SAFETY: as declared by CATransaction, on the main thread.
    let () = unsafe { msg_send![objc2::class!(CATransaction), flush] };
    let number = COUNT.with(|c| {
        c.set(c.get() + 1);
        c.get()
    });
    for (ms, early) in [(GIVE_UP_EARLY_MS, true), (GIVE_UP_MS, false)] {
        // macOS may refuse, and says so to nobody but its delegate.
        Engine::post_delayed(
            Box::new(move || {
                let waits = ZOOM.with_borrow(|z| {
                    (z.as_ref()).is_some_and(|z| z.number == number && !(early && z.hidden))
                });
                if waits {
                    end_page_zoom();
                }
            }),
            ms,
        );
    }
    let zoom = Zoom {
        number,
        frame_opaque: frame.isOpaque(),
        page_opaque: page.isOpaque(),
        page_background: Some(page.backgroundColor()),
        page_shadow: page.hasShadow(),
        frame,
        page,
        picture,
        layer,
        from,
        hidden: false,
        started: false,
    };
    ZOOM.set(Some(zoom));
}

/// The page is about to take its new place: that stays out of sight, under
/// the picture (`begin_page_zoom`, called here if it was not).
pub fn hide_zooming_page(
    frame: cef::sys::cef_window_handle_t,
    page: cef::sys::cef_window_handle_t,
) {
    if ZOOM.with_borrow(Option::is_none) {
        begin_page_zoom(frame, page);
    }
    let page = ZOOM.with_borrow_mut(|z| {
        let zoom = z.as_mut()?;
        zoom.hidden = true;
        Some(zoom.page.clone())
    });
    if let Some(page) = page
        && let Some(layer) = root_layer(&page)
    {
        page.setOpaque(false);
        page.setBackgroundColor(Some(&NSColor::clearColor()));
        page.setHasShadow(false);
        hide(&layer, true);
    }
}

/// The way into full screen is over, or will not be gone: the windows are as
/// before.
pub fn end_page_zoom() {
    let Some(zoom) = ZOOM.take() else {
        return;
    };
    for window in [&zoom.page, &zoom.frame] {
        if let Some(layer) = root_layer(window) {
            hide(&layer, false);
        }
    }
    zoom.page.setOpaque(zoom.page_opaque);
    zoom.page
        .setBackgroundColor(zoom.page_background.as_deref());
    zoom.page.setHasShadow(zoom.page_shadow);
    zoom.frame.setOpaque(zoom.frame_opaque);
    zoom.picture.orderOut(None);
}

/// Whether macOS animates the way right now.
pub fn page_zoom_runs() -> bool {
    ZOOM.with_borrow(|z| z.as_ref().is_some_and(|z| z.started))
}

/// `customWindowsToEnterFullScreenForWindow:`: the windows we animate
/// ourselves, or none and macOS does.
extern "C-unwind" fn windows(_this: &AnyObject, _cmd: Sel, window: &NSWindow) -> *mut AnyObject {
    let list = ZOOM.with_borrow(|z| {
        let zoom = z.as_ref().filter(|z| *z.frame == *window)?;
        Some(NSArray::from_retained_slice(&[
            zoom.frame.clone(),
            zoom.picture.clone(),
        ]))
    });
    list.map_or(std::ptr::null_mut(), |l| {
        Retained::autorelease_ptr(l).cast()
    })
}

/// `window:startCustomAnimationToEnterFullScreenWithDuration:`.
extern "C-unwind" fn start(_this: &AnyObject, _cmd: Sel, window: &NSWindow, seconds: f64) {
    let Some((frame, page, picture, layer, from)) = ZOOM.with_borrow_mut(|z| {
        let zoom = z.as_mut().filter(|z| *z.frame == *window)?;
        zoom.started = true;
        Some((
            zoom.frame.clone(),
            zoom.page.clone(),
            zoom.picture.clone(),
            zoom.layer.clone(),
            zoom.from,
        ))
    }) else {
        return;
    };
    // The page lies where the window will.
    let to = page.frame();
    // Unseen, below the page: the window at once as it will be. Not opaque
    // first, or it would flash over the screen when it is resized.
    frame.setOpaque(false);
    if let Some(root) = root_layer(&frame) {
        hide(&root, true);
    }
    frame.setStyleMask(frame.styleMask() | NSWindowStyleMask::FullScreen);
    frame.setFrame_display(to, false);

    let number = |n: f64| NSNumber::new_f64(n);
    let point = |x: f64, y: f64| NSValue::new(NSPoint::new(x, y));
    let (wide, high) = (
        from.size.width / to.size.width,
        from.size.height / to.size.height,
    );
    if let Some(root) = root_layer(&page) {
        // SAFETY: as declared by CALayer.
        let (anchor, end): (NSPoint, NSPoint) =
            unsafe { (msg_send![&*root, anchorPoint], msg_send![&*root, position]) };
        let begin = point(
            from.origin.x - to.origin.x + anchor.x * from.size.width,
            from.origin.y - to.origin.y + anchor.y * from.size.height,
        );
        // In place of the animation that hid it.
        animate(
            &root,
            &[
                animation("position", &begin, &point(end.x, end.y)),
                animation("transform.scale.x", &number(wide), &number(1.0)),
                animation("transform.scale.y", &number(high), &number(1.0)),
            ],
            seconds,
        );
    }
    let over = picture.frame().origin;
    animate(
        &layer,
        &[
            animation(
                "position",
                &point(from.origin.x - over.x, from.origin.y - over.y),
                &point(to.origin.x - over.x, to.origin.y - over.y),
            ),
            animation("transform.scale.x", &number(1.0), &number(1.0 / wide)),
            animation("transform.scale.y", &number(1.0), &number(1.0 / high)),
            animation("opacity", &number(1.0), &number(0.0)),
        ],
        seconds,
    );
}

/// Tidy up once the window is in full screen. From macOS itself: Chromium
/// says nothing when the page has left again meanwhile and it turns back.
fn end_when_there() {
    use objc2_app_kit::NSWindowDidEnterFullScreenNotification;
    use objc2_foundation::{NSNotification, NSNotificationCenter};
    let there = block2::RcBlock::new(|note: std::ptr::NonNull<NSNotification>| {
        // SAFETY: a live notification, whose object is a window.
        let window: Option<Retained<AnyObject>> = unsafe { msg_send![note.as_ref(), object] };
        let ours = ZOOM.with_borrow(|z| {
            z.as_ref().zip(window.as_ref()).is_some_and(|(z, w)| {
                Retained::as_ptr(&z.frame).cast::<AnyObject>() == Retained::as_ptr(w)
            })
        });
        if ours {
            end_page_zoom();
        }
    });
    // SAFETY: AppKit's notification name; the block runs on the main thread,
    // where windows post it.
    let observer = unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(NSWindowDidEnterFullScreenNotification),
            None,
            None,
            &there,
        )
    };
    // The observer lives as long as the app.
    std::mem::forget(observer);
}

/// Teach the delegate of Chromium's windows, which leaves the animation to
/// macOS, to ask us about it. Before the first window is made: AppKit looks
/// once at what a delegate can do.
pub fn animate_page_fullscreen() {
    let Some(class) = AnyClass::get(c"ViewsNSWindowDelegate") else {
        return;
    };
    end_when_there();
    let class = std::ptr::from_ref(class).cast_mut();
    // SAFETY: methods with the types NSWindowDelegate declares, on the main
    // thread. A method the class has already stays.
    unsafe {
        let ask = objc2::ffi::class_addMethod(
            class,
            sel!(customWindowsToEnterFullScreenForWindow:),
            std::mem::transmute::<
                extern "C-unwind" fn(&AnyObject, Sel, &NSWindow) -> *mut AnyObject,
                Imp,
            >(windows),
            c"@@:@".as_ptr(),
        );
        if ask.as_bool() {
            objc2::ffi::class_addMethod(
                class,
                sel!(window:startCustomAnimationToEnterFullScreenWithDuration:),
                std::mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel, &NSWindow, f64), Imp>(
                    start,
                ),
                c"v@:@d".as_ptr(),
            );
        }
    }
}
