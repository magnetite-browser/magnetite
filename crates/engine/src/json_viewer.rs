//! The JSON viewer: a JSON document in a tab, peek or mini window shows as a
//! tree that folds, with a filter, its raw text and a copy button, instead of
//! Chromium's plain text (`json_viewer.js`). The script runs in the page's
//! own main world, so that the DevTools console has the data as `$json`: a
//! JSON document runs no script of its own. It changes only how the page
//! looks; it reads and sends nothing.

use std::sync::OnceLock;

use cef::*;

use crate::engine::Engine;

const SCRIPT: &str = include_str!("json_viewer.js");

/// Whether a page at `url` may get the viewer: a web page or a local file.
/// Never Magnetite's own pages, Chromium's, an extension's or a page's source
/// (`view-source:`), whatever their type.
fn may_view(url: &str) -> bool {
    let scheme = url.split_once(':').map_or("", |(scheme, _)| scheme);
    ["http", "https", "file"]
        .iter()
        .any(|s| s.eq_ignore_ascii_case(scheme))
}

/// The script, with the viewer's texts in the user's language: made at the
/// first page, as the language holds until Magnetite quits.
fn script() -> &'static str {
    static SCRIPT_WITH_TEXTS: OnceLock<String> = OnceLock::new();
    SCRIPT_WITH_TEXTS.get_or_init(with_texts)
}

fn with_texts() -> String {
    let texts = serde_json::json!({
        "json": magnetite_ui::t!("app.json_viewer.json"),
        "raw": magnetite_ui::t!("app.json_viewer.raw"),
        "filter": magnetite_ui::t!("app.json_viewer.filter"),
        "expand_all": magnetite_ui::t!("app.json_viewer.expand_all"),
        "collapse_all": magnetite_ui::t!("app.json_viewer.collapse_all"),
        "pretty": magnetite_ui::t!("app.json_viewer.pretty"),
        "no_match": magnetite_ui::t!("app.json_viewer.no_match"),
        "more": magnetite_ui::t!("app.json_viewer.more"),
        "console": magnetite_ui::t!("app.json_viewer.console"),
        "copy": magnetite_ui::t!("common.copy"),
        "copied": magnetite_ui::t!("common.copied"),
        "copy_failed": magnetite_ui::t!("common.copy_failed"),
    });
    format!("({})({texts});", SCRIPT.trim_end())
}

impl Engine {
    /// The page in `frame` (a main frame) has loaded from `url`, as the
    /// page shows it (with `view-source:` in front for a page's source): if
    /// it is a JSON document, show it in the viewer. Any other page is left
    /// as it is.
    #[allow(clippy::unused_self)] // an Engine method like its siblings
    pub(crate) fn show_json_viewer(&self, frame: &Frame, url: &str) {
        if may_view(url) {
            frame.execute_java_script(Some(&CefString::from(script())), None, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_pages_and_local_files_get_the_viewer() {
        for url in [
            "https://api.example/v1",
            "http://localhost:3000/a.json",
            "file:///tmp/a.json",
        ] {
            assert!(may_view(url), "{url}");
        }
        for url in [
            "magnetite://ui/settings",
            "chrome://version",
            "chrome-extension://abc/manifest.json",
            "view-source:https://api.example/v1",
            "devtools://devtools/bundled/inspector.html",
            "data:application/json,{}",
            "",
        ] {
            assert!(!may_view(url), "{url}");
        }
    }
}
