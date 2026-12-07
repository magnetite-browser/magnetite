//! Light or dark (Settings → Appearance → Color mode). Chromium reads the
//! system's mode on every platform and hands it to pages as
//! `prefers-color-scheme`; a chosen mode is set as each profile's colour
//! scheme, which Chromium gives its pages, its own pages and the widgets it
//! draws in place of the system's. Magnetite's own pages follow the same
//! media query (`index.css`). On macOS the application's appearance is set
//! too, so menus, alerts and file choosers match.

use cef::*;
use serde::{Deserialize, Serialize};

use crate::engine::Engine;

/// The colour mode the user chose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorMode {
    /// The system's mode, and its changes.
    #[default]
    System,
    Light,
    Dark,
}

/// Whether `argb` is a light colour: dark text and signs belong on it.
pub(crate) fn is_light(argb: u32) -> bool {
    let [_, red, green, blue] = argb.to_be_bytes();
    // Rec. 601 luma, out of 255 * 1000.
    u32::from(red) * 299 + u32::from(green) * 587 + u32::from(blue) * 114 > 128 * 1000
}

/// Set `mode` as the colour scheme of `ctx`'s profile. Also `System`: a
/// profile keeps the last scheme set in its preferences.
pub(crate) fn apply(ctx: &RequestContext, mode: ColorMode) {
    let variant = match mode {
        ColorMode::System => ColorVariant::SYSTEM,
        ColorMode::Light => ColorVariant::LIGHT,
        ColorMode::Dark => ColorVariant::DARK,
    };
    // No colour of its own: the default one of the mode.
    ctx.set_chrome_color_scheme(variant, 0);
}

impl Engine {
    /// Use colour mode `mode` from now on, in every profile that exists and
    /// in those made later (`prepare_context`).
    pub fn set_color_mode(&self, mode: ColorMode) {
        let contexts: Vec<RequestContext> = {
            let mut inner = self.lock();
            inner.color_mode = mode;
            inner.contexts.values().cloned().collect()
        };
        for ctx in request_context_get_global_context()
            .into_iter()
            .chain(contexts)
        {
            apply(&ctx, mode);
        }
        #[cfg(target_os = "macos")]
        crate::mac::set_appearance(mode);
    }
}

#[cfg(test)]
mod tests {
    use super::is_light;

    #[test]
    fn the_window_bases_read_as_their_mode() {
        assert!(!is_light(0xFF1B_1B1E));
        assert!(is_light(0xFFF4_F3F0));
        // The furthest a space colour takes them (30%): white into
        // graphite, black into paper.
        assert!(!is_light(0xFF5F_5F61));
        assert!(is_light(0xFFAB_AAA8));
    }
}
