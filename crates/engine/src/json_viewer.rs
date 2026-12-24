//! The JSON viewer: a JSON document in a tab, peek or mini window shows as a
//! tree that folds, with a filter, `jq`, its raw text and a copy button,
//! instead of Chromium's plain text (`json_viewer.js`).
//!
//! Browser: a page that has loaded gets `VIEW_MESSAGE` with the viewer's
//! texts. Renderer: runs the script in the page's own main world, so that the
//! `DevTools` console has the data as `$json` (a JSON document runs no script
//! of its own), and hands it a native `jq` function, which the page itself
//! never sees. The script leaves any page but a JSON document as it is. It
//! changes only how the page looks; it reads and sends nothing.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::OnceLock;

use cef::*;

use crate::engine::{Engine, post_to};
use crate::jq::{self, Answer};

const VIEW_MESSAGE: &str = "magnetite.json-viewer";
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

/// The viewer's texts in the user's language, as JSON: made at the first
/// page, as the language holds until Magnetite quits.
fn texts() -> &'static str {
    static TEXTS: OnceLock<String> = OnceLock::new();
    TEXTS.get_or_init(make_texts)
}

fn make_texts() -> String {
    serde_json::json!({
        "json": magnetite_ui::t!("app.json_viewer.json"),
        "raw": magnetite_ui::t!("app.json_viewer.raw"),
        "filter": magnetite_ui::t!("app.json_viewer.filter"),
        "expand_all": magnetite_ui::t!("app.json_viewer.expand_all"),
        "collapse_all": magnetite_ui::t!("app.json_viewer.collapse_all"),
        "pretty": magnetite_ui::t!("app.json_viewer.pretty"),
        "no_match": magnetite_ui::t!("app.json_viewer.no_match"),
        "more": magnetite_ui::t!("app.json_viewer.more"),
        "console": magnetite_ui::t!("app.json_viewer.console"),
        "jq_button": magnetite_ui::t!("app.json_viewer.jq_button"),
        "jq_filter": magnetite_ui::t!("app.json_viewer.jq_filter"),
        "jq_no_result": magnetite_ui::t!("app.json_viewer.jq_no_result"),
        "jq_too_long": magnetite_ui::t!("app.json_viewer.jq_too_long"),
        "jq_too_deep": magnetite_ui::t!("app.json_viewer.jq_too_deep"),
        "jq_too_large": magnetite_ui::t!("app.json_viewer.jq_too_large"),
        "jq_not_json": magnetite_ui::t!("app.json_viewer.jq_not_json"),
        "copy": magnetite_ui::t!("common.copy"),
        "copied": magnetite_ui::t!("common.copied"),
        "copy_failed": magnetite_ui::t!("common.copy_failed"),
    })
    .to_string()
}

impl Engine {
    /// The page in `frame` (a main frame) has loaded from `url`, as the
    /// page shows it (with `view-source:` in front for a page's source): if
    /// it is a JSON document, show it in the viewer. Any other page is left
    /// as it is.
    #[allow(clippy::unused_self)] // an Engine method like its siblings
    pub(crate) fn show_json_viewer(&self, frame: &Frame, url: &str) {
        if !may_view(url) {
            return;
        }
        let Some(mut msg) = process_message_create(Some(&CefString::from(VIEW_MESSAGE))) else {
            return;
        };
        if let Some(args) = msg.argument_list() {
            args.set_string(0, Some(&CefString::from(texts())));
        }
        frame.send_process_message(ProcessId::RENDERER, Some(&mut msg));
    }
}

// ---- renderer process ----

thread_local! {
    /// The `jq` runs without an answer yet, at most one per page: the page's
    /// context, the function that takes the answer, and the run, which ends
    /// when it is taken out. V8's objects stay on this thread; the
    /// thread of the run knows only the number.
    static RUNS: RefCell<HashMap<u64, (V8Context, V8Value, jq::Run)>> = RefCell::new(HashMap::new());
    static NEXT_RUN: Cell<u64> = const { Cell::new(0) };
}

/// Handle `VIEW_MESSAGE`: run the viewer in `frame`. Returns true when
/// consumed.
pub(crate) fn on_message(frame: &Frame, message: &ProcessMessage) -> bool {
    if CefString::from(&message.name()).to_string() != VIEW_MESSAGE {
        return false;
    }
    let Some(texts) = message.argument_list().map(|a| a.string(0)) else {
        return true;
    };
    let mut handler = JqHandler::new();
    let Some(context) = frame.v8_context().filter(|c| c.enter() != 0) else {
        return true;
    };
    let mut viewer = None;
    let ok = context.eval(
        Some(&CefString::from(SCRIPT)),
        None,
        1,
        Some(&mut viewer),
        Some(&mut None),
    ) != 0;
    if let Some(viewer) = viewer.filter(|_| ok) {
        let texts = v8_value_create_string(Some(&CefString::from(&texts)));
        let jq = v8_value_create_function(Some(&CefString::from("jq")), Some(&mut handler));
        viewer.execute_function(None, Some(&[texts, jq]));
    }
    context.exit();
    true
}

/// The page of `context` is gone or asks anew: nobody waits for its run any
/// more.
pub(crate) fn release(context: &V8Context) {
    // Dropped after the borrow: letting go of V8's objects is CEF's business.
    let gone: Vec<_> = RUNS.with_borrow_mut(|runs| {
        runs.extract_if(|_, (of, ..)| of.is_same(Some(&mut context.clone())) != 0)
            .collect()
    });
    drop(gone);
}

/// Hand the answer of run `run` to the page: `done(kind, text)`.
fn answered(run: u64, answer: &Answer) {
    let Some((context, done, _)) = RUNS.with_borrow_mut(|runs| runs.remove(&run)) else {
        return;
    };
    let (kind, text) = match answer {
        Answer::Results(text) => ("results", text.as_str()),
        Answer::Error(text) => ("error", text.as_str()),
        Answer::TooLong => ("jq_too_long", ""),
        Answer::TooDeep => ("jq_too_deep", ""),
        Answer::TooLarge => ("jq_too_large", ""),
    };
    if context.is_valid() == 0 || context.enter() == 0 {
        return;
    }
    let args = [kind, text].map(|s| v8_value_create_string(Some(&CefString::from(s))));
    done.execute_function(None, Some(&args));
    context.exit();
}

// `jq(filter, text, done)`: run `filter` on the JSON `text`.
wrap_v8_handler! {
    struct JqHandler {}
    impl V8Handler {
        fn execute(
            &self,
            _name: Option<&CefString>,
            _object: Option<&mut V8Value>,
            arguments: Option<&[Option<V8Value>]>,
            _retval: Option<&mut Option<V8Value>>,
            _exception: Option<&mut CefString>,
        ) -> ::std::os::raw::c_int {
            let Some([Some(filter), Some(text), Some(done)]) = arguments else { return 1 };
            if filter.is_string() == 0 || text.is_string() == 0 || done.is_function() == 0 {
                return 1;
            }
            let Some(context) = v8_context_get_current_context() else { return 1 };
            let [filter, text] = [filter, text].map(|v| CefString::from(&v.string_value()).to_string());
            let run = NEXT_RUN.replace(NEXT_RUN.get() + 1);
            release(&context);
            // The answer comes as a task on this thread, so never before the
            // insert.
            let started = jq::start(filter, text, move |answer| {
                post_to(ThreadId::RENDERER, Box::new(move || answered(run, &answer)));
            });
            RUNS.with_borrow_mut(|runs| runs.insert(run, (context, done.clone(), started)));
            1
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
