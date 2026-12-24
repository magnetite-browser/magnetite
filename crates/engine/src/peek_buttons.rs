//! What the column of buttons beside a peek holds and how it looks on Linux
//! (`peek_backdrop.rs`) and Windows (`win/peek.rs`), as on macOS
//! (`mac::show_peek_backdrop`).

use magnetite_ui::t;

use crate::engine::{Engine, WindowId};
use crate::events::{EngineEvent, Shortcut};
use crate::glyphs::Glyph;

/// Between the buttons, and between the column and the peek, in points.
pub(crate) const GAP: i32 = 8;
/// The icon, and the disc under it: plain, and under the pointer.
pub(crate) const ICON: u32 = 0xE0FF_FFFF;
pub(crate) const DISC: u32 = 0xF01F_1F1F;
pub(crate) const DISC_HOVERED: u32 = 0xFF3C_3C3E;

/// The buttons from the top: picture, label, what a press does.
pub(crate) fn buttons() -> [(Glyph, &'static str, Shortcut); 3] {
    [
        (Glyph::Close, t!("app.peek.close"), Shortcut::ClosePeek),
        (
            Glyph::Expand,
            t!("app.peek.open_as_tab"),
            Shortcut::PeekToTab,
        ),
        (Glyph::Split, t!("app.peek.split"), Shortcut::PeekToSplit),
    ]
}

/// Act on the peek of window `win`. Not from inside the click's message:
/// the windows go with the peek. Nothing happens if `win` has closed by
/// then; `Engine::emit` would hand it to another window's peek.
pub(crate) fn press(win: WindowId, shortcut: Shortcut) {
    Engine::post(Box::new(move || {
        let engine = Engine::global();
        engine.in_window(win, || {
            let event = EngineEvent::Shortcut {
                from: None,
                shortcut,
            };
            engine.delegate.on_event(engine, event);
        });
    }));
}
