//! Find in page: our find bar, a small window at the top right of the page
//! it searches, with our UI at `magnetite://ui/find`. It takes the keyboard
//! and stays while its page is on screen; it closes when the page is hidden,
//! loads another document or closes. One bar is open at a time.
//!
//! Two searches stand behind it. Chromium's own marks matches in frames,
//! text fields and PDFs too, so it is used whenever it can honour the
//! options: it tells upper from lower case and plain from accented letters
//! both or neither, and knows no whole words or regular expressions. Any
//! other choice is searched by `find_page.js` in the page's main frame, in
//! a world of its own. A page in a mini window keeps Chromium's find bar.

use std::cell::Cell;
use std::collections::HashSet;

use cef::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::engine::{Engine, WindowId};
use crate::events::{ContentId, Shortcut};
use crate::overlay::Slot;

const URL: &str = "magnetite://ui/find";
const WIDTH: i32 = 456;
const HEIGHT: i32 = 44;
/// Distance from the page's top and right edges.
const MARGIN: i32 = 8;
const SCRIPT: &str = include_str!("find_page.js");
/// The name of the script's world: the page's scripts never see it.
const WORLD: &str = "Magnetite find";

/// What the find bar searches for.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FindQuery {
    pub text: String,
    pub match_case: bool,
    /// Only matches that are words of their own, or begin and end where
    /// words do.
    pub whole_word: bool,
    /// Letters with and without accents are told apart.
    pub diacritics: bool,
    /// `text` is a regular expression (JavaScript's).
    pub regex: bool,
}

impl FindQuery {
    /// Whether Chromium's own search finds what this asks for. Its search
    /// without case tells no accents apart either, and with case it tells
    /// them apart.
    fn by_chromium(&self) -> bool {
        !self.whole_word && !self.regex && self.match_case == self.diacritics
    }
}

/// Which search has a page's matches marked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Search {
    Chromium,
    Script,
}

/// The find bar and what it searched.
#[derive(Default)]
pub(crate) struct FindState {
    /// The bar's window, once made.
    pub window: Option<Window>,
    /// The page the bar is open over, and the main window that page is in.
    page: Option<(ContentId, WindowId)>,
    /// What was searched last: the bar shows it again when it opens. Kept
    /// in memory only, and forgotten when a private page's bar closes.
    query: FindQuery,
    /// The search that has the page's matches marked, if any.
    search: Option<Search>,
    /// The pages with a request to the script under way, and the requests
    /// to send to each once it is answered, in order (at most one new
    /// search, the latest). A page that never answers holds up only itself.
    busy: HashSet<ContentId>,
    queued: Vec<(ContentId, Value)>,
    /// Chromium's search went on to its first match by itself, after it
    /// found matches but none in front (`on_find_result`).
    stepped: bool,
}

thread_local! {
    /// Chromium's find command runs for a mini window (`chromium_find_bar`):
    /// it comes back through `on_chrome_command`, which lets it pass.
    static CHROMIUM_FIND: Cell<bool> = const { Cell::new(false) };
}

/// Whether the Chrome command under way is Chromium's find, run for a mini
/// window: Chromium carries it out.
pub(crate) fn chromium_find_running() -> bool {
    CHROMIUM_FIND.get()
}

impl Engine {
    /// Find in page `id` (`Cmd+F`, `Cmd+G`, `Cmd+Shift+G`): open the find
    /// bar over it, or give the bar that is open there the keyboard; with
    /// the bar open there, go to the next or previous match. A system page
    /// has no search of ours.
    pub fn content_find(&self, id: ContentId, shortcut: Shortcut) {
        if self.is_mini(id) {
            self.chromium_find_bar(id, shortcut);
            return;
        }
        if self.content_browser_host(id).is_none() {
            return;
        }
        let open = self.lock().find.page.is_some_and(|(p, _)| p == id);
        match shortcut {
            Shortcut::FindNext | Shortcut::FindPrevious if open => {
                let query = self.lock().find.query.clone();
                self.find(&query, shortcut == Shortcut::FindNext, true);
            }
            _ if open => self.focus_find(),
            // The bar searches for what it shows once it is there.
            _ => self.open_find(id),
        }
    }

    /// Chromium's find bar for page `id` in a mini window: open it
    /// (`Find`), or go to the next or previous match of what was searched
    /// last. Chromium binds these keys through its own main menu on macOS,
    /// which ours replaces, so the commands are run by hand.
    fn chromium_find_bar(&self, id: ContentId, shortcut: Shortcut) {
        let name = match shortcut {
            Shortcut::Find => "IDC_FIND",
            Shortcut::FindNext => "IDC_FIND_NEXT",
            Shortcut::FindPrevious => "IDC_FIND_PREVIOUS",
            _ => return,
        };
        if let (Some(host), Some(command)) = (
            self.content_browser_host(id),
            crate::keys::command_id_for(name),
        ) {
            CHROMIUM_FIND.set(true);
            host.execute_chrome_command(command, WindowOpenDisposition::CURRENT_TAB);
            CHROMIUM_FIND.set(false);
        }
    }

    /// What was searched last, for the bar that opens.
    pub fn find_query(&self) -> FindQuery {
        self.lock().find.query.clone()
    }

    /// The page the find bar is open over.
    pub(crate) fn find_page(&self) -> Option<ContentId> {
        self.lock().find.page.map(|(id, _)| id)
    }

    /// The find bar's own browser, if the bar is open.
    pub(crate) fn find_bar_browser(&self) -> Option<Browser> {
        (self.lock().find.window.as_ref())
            .and_then(|w| w.child_view_at(0)?.as_browser_view()?.browser())
    }

    fn open_find(&self, id: ContentId) {
        self.close_find(false);
        let home = self.lock().home_of(id);
        let made = self.in_window(home, || {
            let bounds = self.find_bounds(id)?;
            self.lock().find.page = Some((id, home));
            Some(self.create_overlay(bounds, URL, 10.0, true, true, Slot::Find, false))
        });
        if made.flatten() == Some(true) {
            // The notification panel makes room below it.
            self.place_notifications();
        } else {
            self.lock().find.page = None;
        }
    }

    /// The find bar takes the keyboard, with what it shows selected.
    fn focus_find(&self) {
        let window = self.lock().find.window.clone();
        if let Some(w) = window {
            w.activate();
            if let Some(view) = w.child_view_at(0) {
                view.request_focus();
            }
        }
        self.find_eval("window.__magnetite && window.__magnetite.findFocus()");
    }

    /// Close the find bar. The page's marks go; the match in front stays
    /// selected, as Chromium leaves it. `focus`: the page gets the keyboard
    /// back (`Esc`, the bar's close button).
    pub fn close_find(&self, focus: bool) {
        let (window, page, search) = {
            let mut inner = self.lock();
            let page = inner.find.page.take();
            let private =
                page.is_some_and(|(id, _)| (inner.contents.get(&id)).is_some_and(|c| c.ephemeral));
            let find = &mut inner.find;
            if private {
                find.query.text.clear();
            }
            (find.window.take(), page, find.search.take())
        };
        if let Some(w) = window {
            w.close();
        }
        let Some((id, _)) = page else { return };
        if let Some(search) = search {
            self.end_search(id, search, true);
        }
        if focus {
            self.focus_content(id);
        }
        self.place_notifications();
    }

    /// Page `id` is hidden, loads another document or closes: a find bar
    /// over it closes.
    pub(crate) fn end_find_for(&self, id: ContentId) {
        if self.find_page() == Some(id) {
            self.close_find(false);
        }
    }

    /// Search the find bar's page for `query`: anew, or with `next` for
    /// the match after (`forward`) or before the one in front, if `query`
    /// is what was searched for. The bar hears how many matches there are
    /// (`findResult`).
    pub fn find(&self, query: &FindQuery, forward: bool, next: bool) {
        let search = if query.by_chromium() {
            Search::Chromium
        } else {
            Search::Script
        };
        let empty = query.text.is_empty();
        let (id, before, again) = {
            let mut inner = self.lock();
            let Some((id, _)) = inner.find.page else {
                return;
            };
            let find = &mut inner.find;
            let again = next && find.query == *query && find.search == Some(search);
            find.query = query.clone();
            let before = if empty {
                find.search.take()
            } else {
                find.search.replace(search)
            };
            (id, before, again)
        };
        // The other search's marks go, and its selection with them.
        if let Some(before) = before.filter(|b| empty || *b != search) {
            self.end_search(id, before, false);
        }
        if empty {
            self.find_result(&json!({ "count": 0, "active": 0 }));
            return;
        }
        match search {
            Search::Chromium => {
                if !again {
                    self.lock().find.stepped = false;
                }
                if let Some(host) = self.content_browser_host(id) {
                    host.find(
                        Some(&CefString::from(query.text.as_str())),
                        forward.into(),
                        query.match_case.into(),
                        again.into(),
                    );
                }
            }
            Search::Script => {
                let mut request = serde_json::to_value(query).unwrap_or_default();
                request["op"] = "find".into();
                request["forward"] = forward.into();
                request["next"] = again.into();
                self.find_by_script(id, request);
            }
        }
    }

    /// Take `search`'s marks off page `id`; `select`: the match in front
    /// becomes the page's selection.
    fn end_search(&self, id: ContentId, search: Search, select: bool) {
        match search {
            Search::Chromium => {
                if let Some(host) = self.content_browser_host(id) {
                    host.stop_finding((!select).into());
                }
            }
            Search::Script => {
                self.find_by_script(id, json!({ "op": "stop", "select": select }));
            }
        }
    }

    /// Chromium's search counted `count` matches in page `id`, `active` the
    /// one in front (from 1); `last`: its final word on this search.
    pub(crate) fn on_find_result(&self, id: ContentId, count: i32, active: i32, last: bool) {
        let (ours, step) = {
            let mut inner = self.lock();
            let ours = inner.find.page.is_some_and(|(p, _)| p == id)
                && inner.find.search == Some(Search::Chromium);
            // A new search puts a match in front only in a page that had the
            // keyboard at some time (a tab restored at start and never used
            // had not): then the first match comes in front, once.
            let step = ours && last && count > 0 && active == 0 && !inner.find.stepped;
            inner.find.stepped |= step;
            (ours, step.then(|| inner.find.query.clone()))
        };
        if let Some(query) = step {
            if let Some(host) = self.content_browser_host(id) {
                host.find(
                    Some(&CefString::from(query.text.as_str())),
                    1,
                    query.match_case.into(),
                    1,
                );
            }
        } else if ours {
            self.find_result(&json!({ "count": count, "active": active }));
        }
    }

    /// Send `request` to the script in page `id`, after the one under way
    /// there. A new search, or the end of searching, takes the place of the
    /// searches and steps still waiting; steps wait in line, each one counts.
    fn find_by_script(&self, id: ContentId, request: Value) {
        {
            let mut inner = self.lock();
            let find = &mut inner.find;
            if find.busy.contains(&id) {
                if request["next"] != true {
                    find.queued.retain(|(p, r)| *p != id || r["op"] != "find");
                }
                find.queued.push((id, request));
                return;
            }
            find.busy.insert(id);
        }
        let searched = request["op"] == "find";
        self.run_find_script(
            id,
            &request,
            Box::new(move |result| {
                let engine = Engine::global();
                let queued: Vec<_> = {
                    let mut inner = engine.lock();
                    let find = &mut inner.find;
                    find.busy.remove(&id);
                    let (mine, others) = std::mem::take(&mut find.queued)
                        .into_iter()
                        .partition(|(p, _)| *p == id);
                    find.queued = others;
                    mine
                };
                // A newer request answers instead.
                let newer = !queued.is_empty();
                for (page, request) in queued {
                    engine.find_by_script(page, request);
                }
                let ours = {
                    let inner = engine.lock();
                    inner.find.page.is_some_and(|(p, _)| p == id)
                        && inner.find.search == Some(Search::Script)
                };
                if searched && !newer && ours {
                    let result = result.unwrap_or_else(|_| json!({ "count": 0, "active": 0 }));
                    engine.find_result(&result);
                }
            }),
        );
    }

    /// Run `find_page.js` with `request` in page `id`'s main frame, in the
    /// world of its own Chromium keeps for it there (made on first use,
    /// new with each document). `reply` gets what the script returned.
    fn run_find_script(&self, id: ContentId, request: &Value, reply: crate::devtools::Reply) {
        let expression = format!("({SCRIPT})({request})");
        let tree = Box::new(move |tree: Result<Value, String>| {
            let frame = tree.and_then(|t| {
                (t["frameTree"]["frame"]["id"].as_str().map(str::to_owned))
                    .ok_or_else(|| "no main frame".to_owned())
            });
            let frame = match frame {
                Ok(frame) => frame,
                Err(e) => return reply(Err(e)),
            };
            let world = json!({ "frameId": frame, "worldName": WORLD });
            let made = Box::new(move |made: Result<Value, String>| {
                let context = match made.map(|m| m["executionContextId"].as_i64()) {
                    Ok(Some(context)) => context,
                    Ok(None) => return reply(Err("no world".into())),
                    Err(e) => return reply(Err(e)),
                };
                let params = json!({
                    "expression": expression,
                    "contextId": context,
                    "returnByValue": true,
                });
                let evaluated = Box::new(move |done: Result<Value, String>| {
                    reply(done.and_then(|d| {
                        match d.get("exceptionDetails") {
                            Some(e) => Err(e["exception"]["description"]
                                .as_str()
                                .unwrap_or("failed")
                                .to_owned()),
                            None => Ok(d["result"]["value"].clone()),
                        }
                    }));
                });
                Engine::global().devtools(id, "Runtime.evaluate", &params, evaluated);
            });
            Engine::global().devtools(id, "Page.createIsolatedWorld", &world, made);
        });
        self.devtools(id, "Page.getFrameTree", &json!({}), tree);
    }

    /// Tell the find bar how its search went: `{count, active, capped, error}`.
    fn find_result(&self, result: &Value) {
        self.find_eval(&format!(
            "window.__magnetite && window.__magnetite.findResult({result})"
        ));
    }

    /// Run `js` in the find bar's page, if the bar is open.
    fn find_eval(&self, js: &str) {
        if let Some(frame) = self.find_bar_browser().and_then(|b| b.main_frame()) {
            self.eval_in_ui(&frame, js);
        }
    }

    /// Keep the find bar at the top right of its page and above it (call
    /// after pages were placed or raised); close it once the page is no
    /// longer on screen.
    pub(crate) fn place_find(&self) {
        let (page, window) = {
            let inner = self.lock();
            (inner.find.page, inner.find.window.clone())
        };
        let Some((id, win)) = page else { return };
        let placed = self.in_window(win, || {
            let bounds = self
                .page_on_screen(id)
                .then(|| self.find_bounds(id))
                .flatten()?;
            if let Some(window) = &window {
                window.set_bounds(Some(&bounds));
                show_above(window);
            }
            Some(())
        });
        if placed.flatten().is_none() {
            self.close_find(false);
        }
    }

    /// Whether page `id` is to be seen in the current window: shown alone,
    /// in the split on screen, as the web panel or as the peek. Under a
    /// peek it is not.
    fn page_on_screen(&self, id: ContentId) -> bool {
        let inner = self.lock();
        let win = &inner.win;
        if let Some(peek) = win.peek {
            return peek == id;
        }
        win.shown == Some(id)
            || win.web_panel == Some(id)
            || (win.split.as_ref()).is_some_and(|t| t.pane_count() > 1 && t.contains(&id))
    }

    /// Where the bar goes over page `id` in the current window: its top
    /// right corner. Of the web panel, the panel's own, not that of its
    /// window, which on Linux holds the grip beside it.
    fn find_bounds(&self, id: ContentId) -> Option<Rect> {
        let panel = {
            let inner = self.lock();
            (inner.win.web_panel == Some(id)).then_some(inner.win.web_panel_width)
        };
        let page = match panel {
            Some(width) => self.web_panel_place(width),
            None => self.content_bounds(id)?,
        };
        let width = WIDTH.min(page.width - 2 * MARGIN).max(200);
        Some(Rect {
            x: page.x + page.width - width - MARGIN,
            y: page.y + MARGIN,
            width,
            height: HEIGHT,
        })
    }

    /// Where the find bar is, if it is open (or opening) in the current
    /// window.
    pub(crate) fn find_bar_here(&self) -> Option<Rect> {
        let page = {
            let inner = self.lock();
            (inner.find.page)
                .filter(|(_, w)| *w == inner.current)
                .map(|(id, _)| id)
        };
        self.find_bounds(page?)
    }
}

/// Show the bar above its page, without taking the keyboard from where it
/// is. (Not `floatbar::show_quietly`: the bar is a new window each time it
/// opens, and that one keeps a note of every window it shows on macOS.)
fn show_above(window: &Window) {
    #[cfg(target_os = "macos")]
    crate::mac::without_taking_focus(|| {
        crate::content::show_in_place(window);
        window.bring_to_top();
    });
    #[cfg(not(target_os = "macos"))]
    {
        window.show();
        window.bring_to_top();
    }
}

wrap_find_handler! {
    pub(crate) struct MagnetiteFindHandler {}
    impl FindHandler {
        fn on_find_result(
            &self,
            browser: Option<&mut Browser>,
            _identifier: ::std::os::raw::c_int,
            count: ::std::os::raw::c_int,
            _selection_rect: Option<&Rect>,
            active_match_ordinal: ::std::os::raw::c_int,
            final_update: ::std::os::raw::c_int,
        ) {
            let engine = Engine::global();
            if let Some(id) = engine.content_id_for(browser.as_deref()) {
                engine.on_find_result(id, count, active_match_ordinal, final_update != 0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::FindQuery;

    #[test]
    fn chromium_searches_what_it_can_honour() {
        let q = |match_case, whole_word, diacritics, regex| FindQuery {
            text: "cafe".into(),
            match_case,
            whole_word,
            diacritics,
            regex,
        };
        assert!(q(false, false, false, false).by_chromium());
        assert!(q(true, false, true, false).by_chromium());
        // Case without accents, accents without case: the script's.
        assert!(!q(true, false, false, false).by_chromium());
        assert!(!q(false, false, true, false).by_chromium());
        assert!(!q(false, true, false, false).by_chromium());
        assert!(!q(false, false, false, true).by_chromium());
    }
}
