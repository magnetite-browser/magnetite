//! The order of the tabs to extensions (`tab.index`, `chrome.tabs.move`).
//! Every page is a Chromium window of its own, and Magnetite's CEF makes the
//! pages of one of our windows the tabs of one window to extensions
//! (`extension-window-tabs` in magnetite-cef). Their order is the app's: it
//! gives each page its place among all tabs of the sidebar
//! (`Engine::set_tab_order`), and CEF counts a tab's index from those
//! places (`extension-tab-order`). An extension that moves a tab is passed
//! on to the app (`EngineEvent::ExtensionMovedTab`), which places it and
//! says when it is done (`Engine::finish_tab_move`).

use std::collections::HashMap;

use cef::*;

use crate::engine::Engine;
use crate::events::{ContentId, EngineEvent, Side};

/// What it takes on a page's frame to give the tabs their places: ints, the
/// last move the app has made (0: none), then a browser id and a place for
/// each tab.
const SET_ORDER_MESSAGE: &str = "magnetite.set-tab-order";
/// What Magnetite's CEF sends a page's client, with the browser process as
/// the source, when an extension moves the page's tab: the id of the move,
/// the id of the browser whose tab it goes beside (0: none), whether after
/// it, and whether to a new window.
pub(crate) const MOVED_MESSAGE: &str = "magnetite.tab-moved";
/// The key of a browser's extra info with its place until CEF hears the
/// order (`BrowserDelegate::kTabOrderKey`).
const PLACE_KEY: &str = "magnetite_tab_order";

/// The places of the pages, as the app gave them and as CEF was told.
#[derive(Default)]
pub(crate) struct TabOrder {
    places: HashMap<ContentId, i32>,
    /// Browser ids and places, as CEF has them.
    told: Vec<(i32, i32)>,
    /// The last move the app has made, and the one CEF was told of.
    moved: i32,
    moved_told: i32,
}

/// The extra info for a browser made for page `id`: its place.
pub(crate) fn extra_info(engine: &Engine, id: ContentId) -> Option<DictionaryValue> {
    if !crate::cef_app::can_order_tabs() {
        return None;
    }
    let place = *engine.lock().tab_order.places.get(&id)?;
    let info = dictionary_value_create()?;
    info.set_int(Some(&CefString::from(PLACE_KEY)), place);
    Some(info)
}

impl Engine {
    /// Page `id` of a tab is made at `place` among all tabs
    /// (`set_tab_order`), so that extensions hear of it there.
    pub fn create_tab_content(
        &self,
        url: &str,
        profile: Option<&crate::ContextProfile>,
        place: i32,
    ) -> ContentId {
        let id = {
            let mut inner = self.lock();
            let id = inner.next_id;
            inner.next_id += 1;
            inner.tab_order.places.insert(id, place);
            id
        };
        crate::trace(&format!("create_content #{id}"));
        self.make_page(id, url, profile, false);
        id
    }

    /// The pages of tabs and their places among all tabs of the sidebar: a
    /// lower place comes first. Pages not named here are no tab (a peek).
    /// CEF hears of it when it changed.
    pub fn set_tab_order(&self, places: HashMap<ContentId, i32>) {
        self.lock().tab_order.places = places;
        self.tell_tab_order();
    }

    /// The app has made the move `request` (`EngineEvent::ExtensionMovedTab`)
    /// and given the tabs their places since: the extension's call ends.
    pub fn finish_tab_move(&self, request: i32) {
        {
            let mut inner = self.lock();
            inner.tab_order.moved = inner.tab_order.moved.max(request);
        }
        self.tell_tab_order();
    }

    /// Tell CEF the places of the pages that have a browser, if they or the
    /// last move made changed since it was told.
    fn tell_tab_order(&self) {
        if !crate::cef_app::can_order_tabs() {
            return;
        }
        let (frame, told, moved) = {
            let mut inner = self.lock();
            let mut told: Vec<(i32, i32)> = (inner.tab_order.places.iter())
                .filter_map(|(id, place)| {
                    let browser = inner.contents.get(id)?.tab_browser()?;
                    Some((browser.identifier(), *place))
                })
                .collect();
            told.sort_unstable();
            let order = &mut inner.tab_order;
            if told == order.told && order.moved == order.moved_told {
                return;
            }
            order.told.clone_from(&told);
            order.moved_told = order.moved;
            let moved = order.moved;
            let frame = (inner.contents.values()).find_map(|c| c.tab_browser()?.main_frame());
            (frame, told, moved)
        };
        let Some(frame) = frame else {
            return;
        };
        let name = CefString::from(SET_ORDER_MESSAGE);
        let Some(mut msg) = process_message_create(Some(&name)) else {
            return;
        };
        if let Some(args) = msg.argument_list() {
            args.set_int(0, moved);
            for (i, (browser, place)) in told.iter().enumerate() {
                args.set_int(1 + 2 * i, *browser);
                args.set_int(2 + 2 * i, *place);
            }
        }
        // Without the lock: CEF takes it at once, and may call back.
        frame.send_process_message(ProcessId::BROWSER, Some(&mut msg));
    }

    /// Magnetite's CEF says an extension moves the tab of the page in
    /// `browser` (`MOVED_MESSAGE`): the app places it. Returns whether the
    /// page is one of ours.
    pub(crate) fn on_extension_moved(
        &self,
        browser: Option<&Browser>,
        message: &ProcessMessage,
    ) -> bool {
        let (Some(id), Some(args)) = (self.tab_owner(browser), message.argument_list()) else {
            return false;
        };
        let beside = match args.int(1) {
            0 => None,
            browser => self.tab_owner_of(browser),
        };
        let side = if args.bool(2) != 0 {
            Side::After
        } else {
            Side::Before
        };
        self.emit(EngineEvent::ExtensionMovedTab {
            id,
            beside: beside.map(|page| (page, side)),
            new_window: args.bool(3) != 0,
            request: args.int(0),
        });
        true
    }
}
