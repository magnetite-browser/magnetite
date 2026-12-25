//! Split view chrome around the pages: dividers in the gaps between split
//! pages, between a page and its docked `DevTools`, and beside a page in
//! device mode (drag to resize, double-click to even out), and screenshots
//! for the drop-zone overlay shown while a tab is dragged over the page
//! area. The dividers are native windows on macOS and Windows
//! (`MagnetiteDividerView` in `mac/chrome.rs`, `win/dividers.rs`); on Linux
//! the page behind the tabs draws them in the gaps it shows (`Empty.tsx`,
//! `PageDivider`).

use cef::*;
use magnetite_core::split::{Axis, SplitNode};
use serde::{Deserialize, Serialize};

use crate::content::{SPLIT_GAP, rect_of};
use crate::device::Edge;
use crate::engine::Engine;
use crate::events::{ContentId, DividerAction, EngineEvent};

/// A divider the page behind the tabs draws on Linux (`Empty.tsx`): what
/// dragging it resizes. The page gets it with the pages' places
/// (`update_page_shadows`) and hands it back with each drag
/// (`drag_page_divider`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PageDivider {
    /// Between split pages, named as in `magnetite_core::split::Divider`;
    /// `row`: the pages on its two sides are side by side.
    Split {
        path: Vec<usize>,
        index: usize,
        row: bool,
    },
    /// Between page `id` and its docked `DevTools`; `row`: docked right.
    DevTools { id: ContentId, row: bool },
    /// Beside page `id` in device mode (`device.rs`).
    Device { id: ContentId, edge: Edge },
}

impl PageDivider {
    /// Whether it moves across (a vertical bar); a device handle takes both
    /// coordinates anyway.
    fn row(&self) -> bool {
        match self {
            Self::Split { row, .. } | Self::DevTools { row, .. } => *row,
            Self::Device { edge, .. } => *edge != Edge::Bottom,
        }
    }
}

/// What the pointer did with a `PageDivider`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum PageDividerDrag {
    /// Dragged to `(x, y)`: DIP from the page area's top left corner.
    Move { x: i32, y: i32 },
    /// Let go (also after a press without a move).
    Release,
    /// Double-clicked: even out, or back to the default size.
    Equalize,
}

impl Engine {
    /// Make the split dividers match `tree` (none when there is no split).
    pub(crate) fn update_dividers(&self, tree: Option<&SplitNode<ContentId>>) {
        let dividers = tree
            .filter(|t| t.pane_count() > 1)
            .map(|t| t.dividers(self.split_area(), SPLIT_GAP))
            .unwrap_or_default();
        self.lock().win.split_dividers = dividers;
        self.show_dividers();
    }

    /// Show the split dividers and one beside each docked `DevTools` on
    /// screen, the grip beside an open web panel, and the resize handles of
    /// pages in device mode (native windows on macOS and Windows; on Linux
    /// the page behind the tabs draws all but the grip, which is a strip in
    /// the web panel's window).
    pub(crate) fn show_dividers(&self) {
        #[cfg(target_os = "macos")]
        {
            let (wanted, frame, peek) = {
                let inner = self.lock();
                let row = inner.devtools_dock != crate::DevToolsDock::Bottom;
                let split = inner.win.split_dividers.iter().map(|d| {
                    let key = crate::mac::DividerKey::Split {
                        row: d.axis == Axis::Row,
                        path: d.path.clone(),
                        index: d.index,
                    };
                    (rect_of(d.bounds), key)
                });
                let devtools = (inner.docked.iter())
                    .filter(|(_, d)| d.shown && !d.separate)
                    .filter_map(|(id, d)| {
                        Some((
                            d.gap.clone()?,
                            crate::mac::DividerKey::DevTools { id: *id, row },
                        ))
                    });
                // The resize handles of pages in device mode ("Responsive").
                let handles = (inner.docked.iter())
                    .filter(|(_, d)| d.shown)
                    .filter_map(|(id, d)| Some((*id, d.device.as_ref()?)))
                    .flat_map(|(id, m)| {
                        let key = move |edge| crate::mac::DividerKey::Device { id, edge };
                        m.handles
                            .iter()
                            .map(move |(r, edge)| (r.clone(), key(*edge)))
                    });
                let wanted: Vec<_> = split.chain(devtools).chain(handles).collect();
                let frame = inner.win.frame.as_ref().map(|f| f.window.clone());
                (wanted, frame, inner.win.peek.is_some())
            };
            // The grip beside an open web panel, to resize it, and the
            // button to close it.
            let mut wanted = wanted;
            let panel = self.web_panel_bounds();
            let side = self.sidebar_side();
            wanted.extend((panel.as_ref()).map(|p| {
                (
                    crate::content::web_panel_grip(p, side),
                    crate::mac::DividerKey::WebPanel,
                )
            }));
            let covered = self.page_covers_window();
            if covered {
                wanted.clear();
            }
            if let Some(frame) = frame {
                crate::mac::set_dividers(frame.window_handle(), &wanted);
                // Not over a peek and the dimmed pages behind it.
                let button = panel.as_ref().filter(|_| !peek && !covered);
                crate::mac::set_panel_close(frame.window_handle(), button, side);
            }
        }
        #[cfg(target_os = "windows")]
        {
            let (wanted, frame, peek) = {
                let inner = self.lock();
                let row = inner.devtools_dock != crate::DevToolsDock::Bottom;
                let split = inner.win.split_dividers.iter().map(|d| {
                    let key = crate::win::DividerKey::Split {
                        row: d.axis == Axis::Row,
                        path: d.path.clone(),
                        index: d.index,
                    };
                    (rect_of(d.bounds), key)
                });
                let devtools = (inner.docked.iter())
                    .filter(|(_, d)| d.shown && !d.separate)
                    .filter_map(|(id, d)| {
                        Some((
                            d.gap.clone()?,
                            crate::win::DividerKey::DevTools { id: *id, row },
                        ))
                    });
                // The resize handles of pages in device mode ("Responsive").
                let handles = (inner.docked.iter())
                    .filter(|(_, d)| d.shown)
                    .filter_map(|(id, d)| Some((*id, d.device.as_ref()?)))
                    .flat_map(|(id, m)| {
                        let key = move |edge| crate::win::DividerKey::Device { id, edge };
                        m.handles
                            .iter()
                            .map(move |(r, edge)| (r.clone(), key(*edge)))
                    });
                let wanted: Vec<_> = split.chain(devtools).chain(handles).collect();
                let frame = inner.win.frame.as_ref().map(|f| f.window.clone());
                (wanted, frame, inner.win.peek.is_some())
            };
            // The grip beside an open web panel, to resize it; it goes right
            // below the panel (`web_panel_above_dividers`). Not under a peek:
            // a window made now would be above it.
            let mut wanted = wanted;
            let side = self.sidebar_side();
            let panel = self.web_panel_bounds().filter(|_| !peek);
            wanted.extend(panel.map(|p| {
                (
                    crate::content::web_panel_grip(&p, side),
                    crate::win::DividerKey::WebPanel { side },
                )
            }));
            // Windows places its windows in pixels.
            let wanted: Vec<_> = wanted
                .into_iter()
                .map(|(r, key)| (display_convert_screen_rect_to_pixels(Some(&r)), key))
                .collect();
            if let Some(frame) = frame {
                crate::win::set_dividers(frame.window_handle(), &wanted);
            }
        }
        self.web_panel_above_dividers();
        self.sync_panel_close();
        // Every change of what is on screen, and where, comes by here. On
        // Linux the dividers go along to the page behind the tabs, and the
        // frame stops dragging the window where they are.
        self.update_page_shadows();
        #[cfg(target_os = "linux")]
        self.apply_drag_regions();
    }

    /// The dividers of the current window's page area for the page behind
    /// the tabs to draw (Linux), in screen coordinates: those of the split
    /// on screen, beside docked `DevTools` and beside pages in device mode.
    /// None while a peek is open: the pages behind it are not to be
    /// resized. Nor beside a web panel's `DevTools`: their gap lies over the
    /// pages, out of this page's reach.
    pub(crate) fn page_dividers(&self) -> Vec<(Rect, PageDivider)> {
        let inner = self.lock();
        if inner.win.peek.is_some() {
            return Vec::new();
        }
        let row = inner.devtools_dock != crate::DevToolsDock::Bottom;
        // Pages of this window that lie on the frame.
        let here = |id: &ContentId| {
            inner.home_of(*id) == inner.current && Some(*id) != inner.win.web_panel
        };
        let split = inner.win.split_dividers.iter().map(|d| {
            let key = PageDivider::Split {
                path: d.path.clone(),
                index: d.index,
                row: d.axis == Axis::Row,
            };
            (rect_of(d.bounds), key)
        });
        let devtools = (inner.docked.iter())
            .filter(|(id, d)| here(id) && d.shown && !d.separate)
            .filter_map(|(id, d)| Some((d.gap.clone()?, PageDivider::DevTools { id: *id, row })));
        let handles = (inner.docked.iter())
            .filter(|(id, d)| here(id) && d.shown)
            .filter_map(|(id, d)| Some((*id, d.device.as_ref()?)))
            .flat_map(|(id, m)| {
                (m.handles.iter())
                    .map(move |(r, edge)| (r.clone(), PageDivider::Device { id, edge: *edge }))
            });
        split.chain(devtools).chain(handles).collect()
    }

    /// A divider the page behind the tabs draws (`PageDivider`) was dragged,
    /// let go or double-clicked: as the native dividers of macOS and Windows.
    /// Once let go, the keyboard goes back to the page or `DevTools` that had
    /// it: the press gave it to the frame.
    pub fn drag_page_divider(&self, key: PageDivider, drag: PageDividerDrag) {
        let (x, y, action) = match drag {
            PageDividerDrag::Move { x, y } => {
                let area = self.content_panel_in_screen();
                let (x, y) = (area.x + x, area.y + y);
                (x, y, DividerAction::Move(if key.row() { x } else { y }))
            }
            PageDividerDrag::Release => (0, 0, DividerAction::Release),
            PageDividerDrag::Equalize => (0, 0, DividerAction::Equalize),
        };
        match key {
            PageDivider::Split { path, index, .. } => self.emit(EngineEvent::SplitDivider {
                path,
                index,
                action,
            }),
            PageDivider::DevTools { id, .. } => self.devtools_divider(id, action),
            PageDivider::Device { id, edge } => self.device_handle(id, edge, x, y, action),
        }
        #[cfg(target_os = "linux")]
        if !matches!(action, DividerAction::Move(_)) {
            self.keyboard_back();
        }
    }

    /// JPEG screenshot of page `id` as a data URL (drop-zone overlay).
    pub fn snapshot_page(&self, id: ContentId, done: Box<dyn FnOnce(Option<String>)>) {
        let params = serde_json::json!({ "format": "jpeg", "quality": 70 });
        self.devtools(
            id,
            "Page.captureScreenshot",
            &params,
            Box::new(move |shot| {
                done(shot.ok().and_then(|s| {
                    s["data"]
                        .as_str()
                        .map(|d| format!("data:image/jpeg;base64,{d}"))
                }));
            }),
        );
    }

    /// Screen bounds of the visible pages: `(window id, bounds relative to the
    /// page area)`, for the drop-zone overlay.
    pub fn visible_page_bounds(&self) -> Vec<(ContentId, Rect)> {
        let area = self.content_rect();
        let ids: Vec<ContentId> = {
            let inner = self.lock();
            match inner.win.split.as_ref() {
                Some(t) if t.pane_count() > 1 => t.ids(),
                _ => inner
                    .contents
                    .iter()
                    .filter(|(_, c)| c.mini.is_none() && c.home == inner.current)
                    .filter(|(_, c)| c.window.as_ref().is_some_and(|w| w.is_visible() != 0))
                    .map(|(id, _)| *id)
                    .collect(),
            }
        };
        ids.into_iter()
            .filter_map(|id| {
                let b = self.content_bounds(id)?;
                Some((
                    id,
                    Rect {
                        x: b.x - area.x,
                        y: b.y - area.y,
                        ..b
                    },
                ))
            })
            .collect()
    }

    /// Open `url` as an overlay covering the whole page area without taking
    /// focus (the drop-zone overlay during a drag).
    pub fn open_area_overlay(&self, url: &str) -> bool {
        self.open_overlay_with(self.content_rect(), url, 10.0, false, false)
    }
}
