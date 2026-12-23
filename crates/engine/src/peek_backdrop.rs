//! The peek's backdrop on Linux, as on macOS (`mac::show_peek_backdrop`):
//! a column of round buttons just right of the peek closes it, opens it as
//! a tab or in split view, and under X11 the windows behind the peek are
//! dimmed and a click on them closes it.
//!
//! - X11: like the web panel's close button (`panel_close.rs`) the dim and
//!   the buttons are overlay views of the windows behind the peek, not
//!   windows of their own: the window manager orders the page windows
//!   itself, and a window of ours would end up behind a page. A window's
//!   overlays stack in the order they were made, so the dims come before
//!   the buttons.
//! - Wayland: Chromium 160 draws a page over its window's overlay views, so
//!   the buttons are a window of their own, a dark column beside the peek.
//!   CEF makes no see-through windows, so there is no dim. Pages are
//!   subsurfaces of the frame in the order they were shown
//!   (`panel_stack.rs`): the column is made again after pages were shown.
//!   TODO(wayland): dim again once overlay views show over pages.

use cef::*;

use crate::engine::Engine;
use crate::events::{ContentId, EngineEvent, Shortcut};
use crate::panel_close::SIZE;
use crate::peek_buttons::{DISC, DISC_HOVERED, GAP, ICON, buttons};
use magnetite_ui::t;

/// Room around the disc inside a button: a button draws its picture
/// within a border of its own.
const PAD: i32 = 8;
/// Over the windows behind the peek: black at 45 %, as on macOS and Windows.
const DIM: u32 = 0x7300_0000;

/// Each window behind the peek with the part of it to dim, in its own
/// coordinates.
type Behind = Vec<(Window, Rect)>;

/// The dim and the buttons of the open peek, with the windows they are
/// overlays of.
#[derive(Clone)]
pub(crate) struct Backdrop {
    /// Each window behind the peek and the dim over it.
    dims: Vec<(Window, OverlayController)>,
    /// The window under the buttons, and the buttons from the top.
    buttons: Option<(Window, Vec<OverlayController>)>,
}

impl Engine {
    /// Dim the windows behind the open peek and show its buttons, or remove
    /// both when there is none: call after the peek opened, moved or ended,
    /// and after the pages behind it moved.
    pub(crate) fn sync_peek_backdrop(&self) {
        if crate::cef_app::runs_on_x11() {
            self.sync_peek_overlays();
        } else {
            self.sync_peek_window();
        }
    }

    /// Wayland: put the buttons' window beside the open peek, make it when
    /// there is none, or close it when no peek is open.
    fn sync_peek_window(&self) {
        // Two statements: `page_window` locks again.
        let peek = self.lock().win.peek;
        let peek = peek.and_then(|id| Some((id, self.page_window(id)?.bounds())));
        let Some((id, peek_bounds)) = peek else {
            self.drop_peek_window();
            return;
        };
        let bounds = column_bounds(&peek_bounds);
        let held = self.lock().win.peek_window.clone();
        match held.filter(|w| View::from(w).is_valid() != 0) {
            Some(window) => window.set_bounds(Some(&bounds)),
            None => crate::floatbar::create_quietly(&mut ColumnWindow::new(id, bounds)),
        }
    }

    /// Wayland: close the buttons' window, if there is one.
    pub(crate) fn drop_peek_window(&self) {
        let window = self.lock().win.peek_window.take();
        if let Some(window) = window {
            window.close();
        }
    }

    /// X11: the overlays over the windows behind the peek.
    fn sync_peek_overlays(&self) {
        let peek = self.lock().win.peek;
        let behind = peek.map(|id| self.behind_peek(id)).unwrap_or_default();
        // The column's top left, on the screen, and the topmost window there.
        let column = peek.and_then(|id| {
            let p = self.page_window(id)?.bounds();
            let at = Point {
                x: p.x + p.width + GAP,
                y: p.y,
            };
            let (window, _) = behind
                .iter()
                .rev()
                .find(|(w, _)| contains(&w.bounds(), &at))?;
            Some((window.clone(), at))
        });
        // Over the same windows as before: it only moves. Not under the
        // lock: views may call back into the engine while they lay out.
        let held = self.lock().win.peek_backdrop.clone();
        if let Some(held) = held.filter(|b| b.fits(&behind, column.as_ref().map(|(w, _)| w))) {
            held.place(&behind, column.as_ref().map(|(_, at)| at));
            return;
        }
        let old = self.lock().win.peek_backdrop.take();
        if let Some(old) = old {
            old.destroy();
        }
        if !behind.is_empty() {
            let new = Backdrop::new(&behind, column);
            self.lock().win.peek_backdrop = Some(new);
        }
    }

    /// The windows behind peek `peek`, from the bottom: the pages on screen
    /// (the page shown alone, or those of the split) and the web panel, each
    /// with its docked `DevTools`. Of the web panel's window only the page is
    /// dimmed: the strip beside it is see-through, over a dimmed page.
    fn behind_peek(&self, peek: ContentId) -> Behind {
        let (pages, panel) = {
            let inner = self.lock();
            let pages = match inner.win.split.as_ref().filter(|t| t.pane_count() > 1) {
                Some(tree) => tree.ids(),
                None => inner.win.shown.into_iter().collect(),
            };
            (pages, inner.win.web_panel)
        };
        let whole = |window: &Window| {
            let b = window.bounds();
            Rect {
                x: 0,
                y: 0,
                width: b.width,
                height: b.height,
            }
        };
        let mut behind = Vec::new();
        let pages = pages.into_iter().filter(|id| Some(*id) != panel);
        for id in pages.chain(panel).filter(|id| *id != peek) {
            let Some(window) = self.page_window(id) else {
                continue;
            };
            let (left, right) = self.panel_strip_room(&window);
            let mut page = whole(&window);
            page.x = left;
            page.width -= left + right;
            behind.push((window, page));
            for docked in self.docked_windows(id) {
                let all = whole(&docked);
                behind.push((docked, all));
            }
        }
        behind
    }
}

impl Backdrop {
    /// Dim each window of `behind`, then put the buttons over `column`'s
    /// window, the column's top left at its screen point.
    fn new(behind: &Behind, column: Option<(Window, Point)>) -> Self {
        let dims = behind
            .iter()
            .filter_map(|(window, part)| {
                let overlay = dim_over(window)?;
                overlay.set_bounds(Some(part));
                overlay.set_visible(1);
                Some((window.clone(), overlay))
            })
            .collect();
        let buttons = column.map(|(window, at)| {
            let overlays = column_over(&window);
            for (i, overlay) in (0..).zip(&overlays) {
                place_button(overlay, &window, &at, i);
                overlay.set_visible(1);
            }
            (window, overlays)
        });
        Self { dims, buttons }
    }

    /// Whether it lies over the windows of `behind`, the buttons over
    /// `column`'s, and all its overlays are still there (a window that
    /// closed took its own along).
    fn fits(&self, behind: &Behind, column: Option<&Window>) -> bool {
        let valid = |o: &OverlayController| o.is_valid() != 0;
        let dims = self.dims.len() == behind.len()
            && (self.dims.iter().zip(behind))
                .all(|((window, dim), (wanted, _))| same(window, wanted) && valid(dim));
        let buttons = match (&self.buttons, column) {
            (Some((window, overlays)), Some(wanted)) => {
                same(window, wanted) && overlays.iter().all(valid)
            }
            (None, None) => true,
            _ => false,
        };
        dims && buttons
    }

    /// Fit the dims to the parts of `behind` (the same windows) and move the
    /// buttons' column to the screen point `column`.
    fn place(&self, behind: &Behind, column: Option<&Point>) {
        for ((_, dim), (_, part)) in self.dims.iter().zip(behind) {
            dim.set_bounds(Some(part));
        }
        if let (Some((window, overlays)), Some(at)) = (&self.buttons, column) {
            for (i, overlay) in (0..).zip(overlays) {
                place_button(overlay, window, at, i);
            }
        }
    }

    fn destroy(self) {
        let buttons = self.buttons.into_iter().flat_map(|(_, overlays)| overlays);
        for overlay in self.dims.into_iter().map(|(_, dim)| dim).chain(buttons) {
            if overlay.is_valid() != 0 {
                overlay.destroy();
            }
        }
    }
}

/// A dim over `window`, hidden until placed: a button in the dim's colour
/// (`PeekDim`), so that a click on it closes the peek.
fn dim_over(window: &Window) -> Option<OverlayController> {
    let dim = label_button_create(Some(&mut PeekDim::new()), Some(&CefString::from("")))?;
    dim.set_ink_drop_enabled(0);
    // The keyboard stays in the peek.
    dim.set_focusable(0);
    dim.set_accessible_name(Some(&CefString::from(t!("app.peek.close"))));
    window.add_overlay_view(Some(&mut View::from(&dim)), DockingMode::CUSTOM, 0)
}

/// The buttons over `window`, from the top, hidden until placed.
fn column_over(window: &Window) -> Vec<OverlayController> {
    column()
        .iter()
        .filter_map(|button| {
            window.add_overlay_view(Some(&mut View::from(button)), DockingMode::CUSTOM, 0)
        })
        .collect()
}

/// The buttons, from the top.
fn column() -> Vec<LabelButton> {
    let mut column = Vec::new();
    for (glyph, label, shortcut) in buttons() {
        let Some(button) = label_button_create(
            Some(&mut PeekButton::new(shortcut)),
            Some(&CefString::from("")),
        ) else {
            continue;
        };
        for (state, disc) in [
            (ButtonState::NORMAL, DISC),
            (ButtonState::HOVERED, DISC_HOVERED),
            (ButtonState::PRESSED, DISC_HOVERED),
        ] {
            button.set_image(state, glyph.image_on_disc(SIZE, ICON, disc).as_mut());
        }
        button.set_ink_drop_enabled(0);
        // The keyboard stays in the peek.
        button.set_focusable(0);
        button.set_tooltip_text(Some(&CefString::from(label)));
        button.set_accessible_name(Some(&CefString::from(label)));
        column.push(button);
    }
    column
}

/// Put button `i` of the column whose top left is screen point `at` into
/// place over `window`.
fn place_button(overlay: &OverlayController, window: &Window, at: &Point, i: i32) {
    let origin = window.bounds();
    let side = i32::from(SIZE) + 2 * PAD;
    overlay.set_bounds(Some(&Rect {
        x: at.x - origin.x - PAD,
        y: at.y - origin.y + i * (i32::from(SIZE) + GAP) - PAD,
        width: side,
        height: side,
    }));
}

/// Wayland: the screen bounds of the buttons' window beside the peek at
/// `peek` (screen): the buttons one below the other, from the peek's top.
fn column_bounds(peek: &Rect) -> Rect {
    let side = i32::from(SIZE) + 2 * PAD;
    let count = i32::try_from(buttons().len()).unwrap_or(0);
    Rect {
        x: peek.x + peek.width + GAP,
        y: peek.y,
        width: side,
        height: count * side,
    }
}

fn contains(b: &Rect, at: &Point) -> bool {
    (b.x..b.x + b.width).contains(&at.x) && (b.y..b.y + b.height).contains(&at.y)
}

fn same(a: &Window, b: &Window) -> bool {
    View::from(a).is_same(Some(&mut View::from(b))) != 0
}

// Wayland: the buttons' window of peek `peek`, first at `bounds` (screen).
wrap_window_delegate! {
    struct ColumnWindow {
        peek: ContentId,
        bounds: Rect,
    }
    impl ViewDelegate {}
    impl PanelDelegate {}
    impl WindowDelegate {
        fn on_window_created(&self, window: Option<&mut Window>) {
            let Some(window) = window else { return };
            // Opaque, as CEF makes its windows: the discs' colour, so the
            // column is one dark strip.
            window.set_background_color(0xFF00_0000 | DISC);
            window.set_to_box_layout(Some(&BoxLayoutSettings {
                horizontal: 0,
                ..Default::default()
            }));
            for button in column() {
                window.add_child_view(Some(&mut View::from(&button)));
            }
            let engine = Engine::global();
            engine.lock().win.peek_window = Some(window.clone());
            crate::floatbar::show_quietly(window);
            // The window system gave the shown window the keyboard.
            if let Some((_, view)) = engine.content_handles(self.peek) {
                view.request_focus();
            }
        }
        fn on_window_destroyed(&self, window: Option<&mut Window>) {
            let Some(window) = window else { return };
            let mut inner = Engine::global().lock();
            if inner.win.peek_window.as_ref().is_some_and(|w| same(w, window)) {
                inner.win.peek_window = None;
            }
        }
        fn parent_window(
            &self,
            _window: Option<&mut Window>,
            _is_menu: Option<&mut ::std::os::raw::c_int>,
            _can_activate_menu: Option<&mut ::std::os::raw::c_int>,
        ) -> Option<Window> {
            Engine::global().frame_window()
        }
        fn initial_bounds(&self, _window: Option<&mut Window>) -> Rect { self.bounds.clone() }
        fn is_frameless(&self, _window: Option<&mut Window>) -> ::std::os::raw::c_int { 1 }
        fn with_standard_window_buttons(&self, _window: Option<&mut Window>) -> ::std::os::raw::c_int { 0 }
        fn can_close(&self, _window: Option<&mut Window>) -> ::std::os::raw::c_int { 1 }
        // Not key, yet clickable at once.
        fn accepts_first_mouse(&self, _window: Option<&mut Window>) -> State { State::ENABLED }
        fn window_runtime_style(&self) -> RuntimeStyle { RuntimeStyle::ALLOY }
    }
}

wrap_button_delegate! {
    struct PeekButton {
        shortcut: Shortcut,
    }
    impl ViewDelegate {
        fn preferred_size(&self, _view: Option<&mut View>) -> Size {
            let side = i32::from(SIZE) + 2 * PAD;
            Size { width: side, height: side }
        }
    }
    impl ButtonDelegate {
        fn on_button_pressed(&self, _button: Option<&mut Button>) {
            press(self.shortcut);
        }
    }
}

wrap_button_delegate! {
    struct PeekDim {}
    impl ViewDelegate {
        // Views drop a background set before this one was in a window, and
        // again when the theme changes.
        fn on_theme_changed(&self, view: Option<&mut View>) {
            if let Some(view) = view {
                view.set_background_color(DIM);
            }
        }
    }
    impl ButtonDelegate {
        fn on_button_pressed(&self, _button: Option<&mut Button>) {
            press(Shortcut::ClosePeek);
        }
    }
}

/// Act on a press of a peek button or the dim. Not from inside the button,
/// which goes with the peek.
fn press(shortcut: Shortcut) {
    Engine::post(Box::new(move || {
        Engine::global().emit(EngineEvent::Shortcut {
            from: None,
            shortcut,
        });
    }));
}
