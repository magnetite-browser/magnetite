//! The peek's backdrop on Linux, as on macOS (`mac::show_peek_backdrop`):
//! the pages behind the peek are dimmed, and a column of round buttons just
//! right of it closes it, opens it as a tab or in split view. A click on
//! the dim closes the peek.
//!
//! - X11: like the web panel's close button (`panel_close.rs`) the dim and
//!   the buttons are overlay views of the windows behind the peek, not
//!   windows of their own: the window manager orders the page windows
//!   itself, and a window of ours would end up behind a page. A window's
//!   overlays stack in the order they were made, so the dims come before
//!   the buttons.
//! - Wayland: Chromium 160 draws a page over its window's overlay views, so
//!   the dim and the buttons are one see-through window over the page area.
//!   Pages are subsurfaces of the frame in the order they were shown
//!   (`panel_stack.rs`): the backdrop is shown after the pages and before
//!   the peek.

use cef::*;

use crate::engine::{Engine, WindowId};
use crate::events::{ContentId, Shortcut};
use crate::panel_close::SIZE;
use crate::peek_buttons::{DISC, DISC_HOVERED, GAP, ICON, buttons, press};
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

/// The same under Wayland: a window over the page area, and what it shows.
#[derive(Clone)]
pub(crate) struct PeekWindow {
    window: Window,
    dim: LabelButton,
    /// From the top.
    buttons: Vec<LabelButton>,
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

    /// Wayland: fit the backdrop to the page area and the open peek, or
    /// close it when no peek is open. It is made in `raise_peek_window`.
    fn sync_peek_window(&self) {
        // Two statements: `page_window` locks again.
        let peek = self.lock().win.peek;
        let peek = peek.and_then(|id| Some(self.page_window(id)?.bounds()));
        let held = self.lock().win.peek_window.clone();
        let Some(held) = held.filter(|h| View::from(&h.window).is_valid() != 0) else {
            return;
        };
        if let Some(peek) = peek {
            held.place(&self.content_rect(), &peek);
            // Round where the pages are.
            let radius = (self.top_page_id()).map_or(0, |id| self.corner_radius(id));
            crate::cef_app::set_corner_radius(&held.window, radius);
        } else {
            // Forgotten at once: it closes later, and the next peek may open
            // before that.
            self.lock().win.peek_window = None;
            held.window.close();
        }
    }

    /// Wayland: put the backdrop above the pages, made when there is none.
    /// `reshown`: one of them was newly shown and lies above it now. Whether
    /// it was put above the peek as well, which then has to be shown again.
    pub(crate) fn raise_peek_window(&self, reshown: bool) -> bool {
        if crate::cef_app::runs_on_x11() {
            return false;
        }
        let held = self.lock().win.peek_window.clone();
        match held.filter(|h| View::from(&h.window).is_valid() != 0) {
            Some(_) if !reshown => return false,
            Some(held) => crate::panel_stack::keep_above(&held.window, None, true),
            None => {
                let mut backdrop = PeekWindowDelegate::new(self.current_window());
                window_create_top_level(Some(&mut backdrop));
            }
        }
        self.sync_peek_window();
        // The hidden sidebar's hover zone and the floating sidebar, over
        // the pages' edge, stay in reach.
        self.raise_hidden_sidebar(true);
        true
    }

    /// X11: the overlays over the windows behind the peek.
    fn sync_peek_overlays(&self) {
        let win = self.current_window();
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
            let new = Backdrop::new(win, &behind, column);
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
    fn new(win: WindowId, behind: &Behind, column: Option<(Window, Point)>) -> Self {
        let dims = behind
            .iter()
            .filter_map(|(window, part)| {
                let overlay = dim_over(win, window)?;
                overlay.set_bounds(Some(part));
                overlay.set_visible(1);
                Some((window.clone(), overlay))
            })
            .collect();
        let buttons = column.map(|(window, at)| {
            let overlays = column_over(win, &window);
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

impl PeekWindow {
    /// Lie over the page area `area`, the buttons right of the peek at
    /// `peek` (both on the screen).
    fn place(&self, area: &Rect, peek: &Rect) {
        self.window.set_bounds(Some(area));
        View::from(&self.dim).set_bounds(Some(&Rect {
            x: 0,
            y: 0,
            width: area.width,
            height: area.height,
        }));
        let at = Point {
            x: peek.x + peek.width + GAP,
            y: peek.y,
        };
        for (i, button) in (0..).zip(&self.buttons) {
            View::from(button).set_bounds(Some(&button_bounds(area, &at, i)));
        }
    }
}

/// A button in the dim's colour (`PeekDim`), so that a click on it closes
/// the peek of window `win`.
fn dim(win: WindowId) -> Option<LabelButton> {
    let dim = label_button_create(Some(&mut PeekDim::new(win)), Some(&CefString::from("")))?;
    dim.set_ink_drop_enabled(0);
    // The keyboard stays in the peek.
    dim.set_focusable(0);
    dim.set_accessible_name(Some(&CefString::from(t!("app.peek.close"))));
    Some(dim)
}

/// A dim over `window`, hidden until placed.
fn dim_over(win: WindowId, window: &Window) -> Option<OverlayController> {
    window.add_overlay_view(Some(&mut View::from(&dim(win)?)), DockingMode::CUSTOM, 0)
}

/// The buttons over `window`, from the top, hidden until placed.
fn column_over(win: WindowId, window: &Window) -> Vec<OverlayController> {
    column(win)
        .iter()
        .filter_map(|button| {
            window.add_overlay_view(Some(&mut View::from(button)), DockingMode::CUSTOM, 0)
        })
        .collect()
}

/// The buttons of the peek of window `win`, from the top.
fn column(win: WindowId) -> Vec<LabelButton> {
    let mut column = Vec::new();
    for (glyph, label, shortcut) in buttons() {
        let Some(button) = label_button_create(
            Some(&mut PeekButton::new(win, shortcut)),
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
    overlay.set_bounds(Some(&button_bounds(&window.bounds(), at, i)));
}

/// Where button `i` of the column whose top left is screen point `at` lies
/// in a window at `origin`.
fn button_bounds(origin: &Rect, at: &Point, i: i32) -> Rect {
    let side = i32::from(SIZE) + 2 * PAD;
    Rect {
        x: at.x - origin.x - PAD,
        y: at.y - origin.y + i * (i32::from(SIZE) + GAP) - PAD,
        width: side,
        height: side,
    }
}

fn contains(b: &Rect, at: &Point) -> bool {
    (b.x..b.x + b.width).contains(&at.x) && (b.y..b.y + b.height).contains(&at.y)
}

fn same(a: &Window, b: &Window) -> bool {
    View::from(a).is_same(Some(&mut View::from(b))) != 0
}

/// See-through again: Views gives a view its theme's background when it
/// comes into a window and after each theme change.
fn see_through(view: Option<&mut View>) {
    if let Some(view) = view {
        view.set_background_color(0);
    }
}

// What holds the dim and the buttons, each at its own place.
wrap_panel_delegate! {
    struct PeekPanel {}
    impl ViewDelegate {
        fn on_theme_changed(&self, view: Option<&mut View>) { see_through(view); }
    }
    impl PanelDelegate {}
}

// Wayland: the backdrop of the peek in window `win`.
wrap_window_delegate! {
    struct PeekWindowDelegate {
        win: WindowId,
    }
    impl ViewDelegate {
        fn on_theme_changed(&self, view: Option<&mut View>) { see_through(view); }
    }
    impl PanelDelegate {}
    impl WindowDelegate {
        fn on_window_created(&self, window: Option<&mut Window>) {
            let Some(window) = window else { return };
            let (Some(panel), Some(dim)) = (panel_create(Some(&mut PeekPanel::new())), dim(self.win)) else {
                return;
            };
            window.set_background_color(0);
            window.set_to_fill_layout();
            window.add_child_view(Some(&mut View::from(&panel)));
            panel.add_child_view(Some(&mut View::from(&dim)));
            let buttons = column(self.win);
            for button in &buttons {
                panel.add_child_view(Some(&mut View::from(button)));
            }
            let engine = Engine::global();
            engine.in_window(self.win, || {
                engine.lock().win.peek_window = Some(PeekWindow {
                    window: window.clone(),
                    dim,
                    buttons,
                });
            });
            window.show();
        }
        fn on_window_destroyed(&self, window: Option<&mut Window>) {
            let Some(window) = window else { return };
            let engine = Engine::global();
            engine.in_window(self.win, || {
                let mut inner = engine.lock();
                if inner.win.peek_window.as_ref().is_some_and(|h| same(&h.window, window)) {
                    inner.win.peek_window = None;
                }
            });
        }
        fn parent_window(
            &self,
            _window: Option<&mut Window>,
            _is_menu: Option<&mut ::std::os::raw::c_int>,
            _can_activate_menu: Option<&mut ::std::os::raw::c_int>,
        ) -> Option<Window> {
            let engine = Engine::global();
            engine.in_window(self.win, || engine.frame_window()).flatten()
        }
        fn initial_bounds(&self, _window: Option<&mut Window>) -> Rect {
            let engine = Engine::global();
            engine.in_window(self.win, || engine.content_rect()).unwrap_or_default()
        }
        // Else its first size would be its only one (see the page windows'
        // `can_resize`).
        fn can_resize(&self, _window: Option<&mut Window>) -> ::std::os::raw::c_int { 1 }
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
        win: WindowId,
        shortcut: Shortcut,
    }
    impl ViewDelegate {
        fn preferred_size(&self, _view: Option<&mut View>) -> Size {
            let side = i32::from(SIZE) + 2 * PAD;
            Size { width: side, height: side }
        }
        fn on_theme_changed(&self, view: Option<&mut View>) { see_through(view); }
    }
    impl ButtonDelegate {
        fn on_button_pressed(&self, _button: Option<&mut Button>) {
            press(self.win, self.shortcut);
        }
    }
}

wrap_button_delegate! {
    struct PeekDim {
        win: WindowId,
    }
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
            press(self.win, Shortcut::ClosePeek);
        }
    }
}
