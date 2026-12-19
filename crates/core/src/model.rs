//! Data model shared by the importer, the store and the UI.
//!
//! IDs are opaque strings (UUIDs in practice). Timestamps are Unix seconds
//! so the model stays free of a date-time dependency.

use serde::{Deserialize, Serialize};

pub type Id = String;
pub type UnixSeconds = i64;

/// What a newer version of Magnetite wrote next to the fields this one
/// knows, by name. The sidebar is written whole when it syncs, so each of
/// its parts keeps these and writes them back as they came: an older
/// version in a sync chain then does not remove what a newer one added.
/// Nothing reads them.
pub type Other = serde_json::Map<String, serde_json::Value>;

/// An isolated browsing context: cookies, storage, history, extensions.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub id: Id,
    pub name: String,
    #[serde(default)]
    pub is_default: bool,
    /// "Private" isolation: nothing is written to disk, logins are gone when
    /// the browser quits.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ephemeral: bool,
    /// The profile of an isolated tab and of the pages it opens: in memory
    /// (`ephemeral`) until the user keeps its data. Never listed among the
    /// profiles, given to a space or a favorite, or coloured.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub isolated: bool,
    /// The colour that tells the profile apart in the sidebar: its
    /// favorites' tiles are tinted with it, and so is its name beside a
    /// space. `None`: plain, as the default profile is until it is given
    /// one; every other lasting profile gets one (`color_profiles`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
    #[serde(flatten)]
    pub other: Other,
}

/// The colours profiles get by themselves, the first one that no profile
/// has yet: the space colours of Settings (`SPACE_COLOURS` in the web UI)
/// without the default one, ordered so that neighbours differ.
pub const PROFILE_COLORS: [Color; 10] = [
    Color::rgb(77, 148, 255),
    Color::rgb(245, 150, 70),
    Color::rgb(95, 196, 120),
    Color::rgb(235, 110, 170),
    Color::rgb(235, 195, 70),
    Color::rgb(170, 120, 240),
    Color::rgb(45, 190, 170),
    Color::rgb(240, 95, 95),
    Color::rgb(170, 205, 80),
    Color::rgb(150, 150, 165),
];

/// sRGB colour, 0.0 to 1.0 per channel.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Color {
    pub red: f32,
    pub green: f32,
    pub blue: f32,
}

impl Color {
    /// The colour of `red`, `green` and `blue` from 0 to 255.
    #[must_use]
    #[allow(clippy::cast_lossless)] // `f32::from` is no `const fn`.
    pub const fn rgb(red: u8, green: u8, blue: u8) -> Self {
        Self {
            red: red as f32 / 255.0,
            green: green as f32 / 255.0,
            blue: blue as f32 / 255.0,
        }
    }

    /// The colour as `0xRRGGBB`, each channel clamped to 0..=255 first.
    #[must_use]
    // Clamped first, so the cast is exact.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub fn packed(self) -> u32 {
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
        (byte(self.red) << 16) | (byte(self.green) << 8) | byte(self.blue)
    }

    /// The colour with every channel between 0 and 1. A channel that is not
    /// a number (it would be saved as `null`, and the file could not be read
    /// again) becomes mid grey.
    #[must_use]
    pub fn sanitised(self) -> Self {
        let channel = |v: f32| {
            if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.5
            }
        };
        Self {
            red: channel(self.red),
            green: channel(self.green),
            blue: channel(self.blue),
        }
    }
}

/// A sidebar entry pointing at a page. Used for favorites, pinned tabs and
/// Today tabs alike; the kind is given by where the item lives.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabItem {
    pub id: Id,
    /// Current URL. For pinned items this may differ from `home_url`.
    pub url: String,
    /// Page title as last seen, or the user's custom name if `custom_title`.
    pub title: String,
    #[serde(default)]
    pub custom_title: bool,
    /// Pinned items and favorites return here on "reset". `None` for Today tabs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<UnixSeconds>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_active_at: Option<UnixSeconds>,
    #[serde(default)]
    pub unread: bool,
    /// Profile override (cookies, logins). `None` follows the space's
    /// profile; favorites use it to run one site with several accounts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_id: Option<Id>,
    /// "Keep active": the tab's page is never unloaded for being out of
    /// sight, and a Today tab is not archived by itself.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keep_active: bool,
    /// A favorite that opens as a web panel: over the page in front, not
    /// as a tab in its place. Counts for favorites only.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub panel: bool,
    /// The width the web panel was dragged to, in points; none: the usual.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel_width: Option<u32>,
    /// The web panel's page is shown as on a phone (a mobile browser's
    /// identity).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub panel_mobile: bool,
    /// A favorite that shows in these spaces only; empty: in every space.
    /// Counts for favorites only (`SidebarSnapshot::favorite_shows`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub only_in: Vec<Id>,
    /// The Today tab this one grew from in a tree: the sidebar shows it
    /// indented below that tab, which it follows in `Space::today` with
    /// the rest of that tab's branch (`AppState::tidy_trees`). Today tabs
    /// only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tree_parent: Option<Id>,
    /// Whether the links this tab opens grow a tree below it, as chosen in
    /// its menu; none follows the default (`AppState::grows_tree`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tree: Option<bool>,
    /// Its branch of the tree is collapsed: the tabs below it hide.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub collapsed: bool,
    #[serde(flatten)]
    pub other: Other,
}

impl TabItem {
    /// No web panel any more: a plain tab, without a panel's settings.
    pub fn end_panel(&mut self) {
        self.panel = false;
        self.panel_width = None;
        self.panel_mobile = false;
    }

    /// A tab with just an id, address and title; set the other fields with
    /// struct update syntax (`TabItem { home_url: …, ..TabItem::new(…) }`).
    pub fn new(id: impl Into<Id>, url: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            url: url.into(),
            title: title.into(),
            ..Self::default()
        }
    }
}

/// A folder in the pinned section. Folders nest.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Folder {
    pub id: Id,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default)]
    pub children: Vec<SidebarNode>,
    /// Set when the folder fills itself from a source (`smart` module).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub smart: Option<crate::smart::SmartFolder>,
    #[serde(flatten)]
    pub other: Other,
}

/// One row of the pinned tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SidebarNode {
    Tab(TabItem),
    Folder(Folder),
}

/// A named, themed set of pinned and Today tabs, with its bookmarks.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Space {
    pub id: Id,
    pub title: String,
    /// Emoji or a named icon from our icon set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// A picture of the user's own, shown in place of `icon`: a small WebP
    /// file as base64 (the app keeps it within `MAX_ICON_IMAGE_BYTES`).
    /// Part of the space, so it syncs with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_image: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent: Option<Color>,
    pub profile_id: Id,
    /// The keys that go to this space, as Settings → Shortcuts saves keys
    /// (`ctrl+shift+W`). The app reads them and leaves out what cannot be
    /// a shortcut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shortcut: Option<String>,
    /// After how many hours out of sight this space's Today tabs are
    /// archived, as Settings' `auto_archive_hours` counts them (`u32::MAX`
    /// for never). None: Settings' time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_archive_hours: Option<u32>,
    #[serde(default)]
    pub pinned: Vec<SidebarNode>,
    #[serde(default)]
    pub today: Vec<TabItem>,
    /// Saved addresses, in folders. Not tabs: a bookmark has no page of its
    /// own and no home address, and opening one makes a new Today tab in
    /// this space. They are no part of `all_tabs`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bookmarks: Vec<SidebarNode>,
    #[serde(flatten)]
    pub other: Other,
}

/// A favorite: a page above the spaces, with the profile it runs in. Its
/// cookies and logins are that profile's, whichever space is in front.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Favorite {
    pub profile_id: Id,
    /// Its `profile_id` is not set: the favorite's own says it.
    pub tab: TabItem,
}

/// The favorites of one profile, as versions before the one list of
/// favorites read and write them (`Written`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FavoriteSet {
    pub profile_id: Id,
    #[serde(default)]
    pub items: Vec<TabItem>,
    #[serde(flatten)]
    pub other: Other,
}

/// Everything the sidebar shows, in one serialisable snapshot. This is also
/// the importer's output format (`format = "magnetite-sidebar"`, `version = 1`).
///
/// It is written and read as `Written`, which holds the favorites twice:
/// as one list in their order, and as the lists per profile that versions
/// before the one list read.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "Written", into = "Written")]
pub struct SidebarSnapshot {
    pub format: String,
    pub version: u32,
    pub profiles: Vec<Profile>,
    /// The favorites of all profiles, in the order the sidebar shows them.
    pub favorites: Vec<Favorite>,
    /// In display order.
    pub spaces: Vec<Space>,
    pub other: Other,
}

/// A `SidebarSnapshot` as it is written: to `state.json`, to the sync
/// server, and as the importer's output.
///
/// `favorite_list` is the format of the favorites: one list in the order
/// of the sidebar, each favorite with its profile (`TabItem::profile_id`).
/// `favorites`, the lists per profile, is what versions before it read and
/// write, and is written beside it until they are gone: such a version
/// shows its lists as before, carries `favorite_list` along untouched
/// (`other`) and changes only `favorites`. So when both are there,
/// `favorites` says which favorites there are, what each holds and which
/// profile it runs in, and `favorite_list` says their order.
#[derive(Serialize, Deserialize)]
struct Written {
    format: String,
    version: u32,
    #[serde(default)]
    profiles: Vec<Profile>,
    /// None: written by a version that has `favorite_list` alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    favorites: Option<Vec<FavoriteSet>>,
    /// None: written by a version before the one list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    favorite_list: Option<Vec<TabItem>>,
    #[serde(default)]
    spaces: Vec<Space>,
    #[serde(flatten)]
    other: Other,
}

/// The favorites of the lists per profile `sets` in one order: that of
/// `listed`, without what is in no list (any more), and each favorite
/// `listed` does not name behind the one before it in its profile's list,
/// else before the one after it there, else last. The lists are taken in
/// the order of `profiles`, one of a profile that is gone last: with
/// nothing `listed` that is list after list, as versions before the one
/// list showed them.
fn in_one_order(sets: Vec<FavoriteSet>, listed: &[Id], profiles: &[Profile]) -> Vec<Favorite> {
    let is_favorite = |id: &Id| sets.iter().any(|f| f.items.iter().any(|t| t.id == *id));
    let mut order: Vec<Id> = Vec::new();
    for id in listed {
        if is_favorite(id) && !order.contains(id) {
            order.push(id.clone());
        }
    }
    let place = |set: &&FavoriteSet| {
        let at = profiles.iter().position(|p| p.id == set.profile_id);
        at.unwrap_or(usize::MAX)
    };
    let mut by_profile: Vec<&FavoriteSet> = sets.iter().collect();
    by_profile.sort_by_key(place);
    for set in by_profile {
        for (at, tab) in set.items.iter().enumerate() {
            if order.contains(&tab.id) {
                continue;
            }
            let found = |t: &TabItem| order.iter().position(|id| *id == t.id);
            let behind = set.items[..at].iter().rev().find_map(found).map(|p| p + 1);
            let before = || set.items[at + 1..].iter().find_map(found);
            let to = behind.or_else(before).unwrap_or(order.len());
            order.insert(to, tab.id.clone());
        }
    }
    let mut all: Vec<Favorite> = (sets.into_iter())
        .flat_map(|set| {
            let profile = set.profile_id;
            (set.items.into_iter()).map(move |tab| Favorite {
                profile_id: profile.clone(),
                tab,
            })
        })
        .collect();
    // The first of an id counts, as everywhere.
    let mut seen: Vec<Id> = Vec::new();
    all.retain(|f| {
        !seen.contains(&f.tab.id) && {
            seen.push(f.tab.id.clone());
            true
        }
    });
    all.sort_by_key(|f| order.iter().position(|id| *id == f.tab.id));
    all
}

impl From<Written> for SidebarSnapshot {
    fn from(w: Written) -> Self {
        let listed = w.favorite_list.unwrap_or_default();
        let favorites = if let Some(sets) = w.favorites {
            let order: Vec<Id> = listed.into_iter().map(|t| t.id).collect();
            in_one_order(sets, &order, &w.profiles)
        } else {
            // The one list alone says it all. One without a profile runs in the default one.
            let default = (w.profiles.iter().find(|p| p.is_default)).map(|p| p.id.clone());
            (listed.into_iter())
                .filter_map(|mut tab| {
                    let profile_id = tab.profile_id.take().or_else(|| default.clone())?;
                    Some(Favorite { profile_id, tab })
                })
                .collect()
        };
        Self {
            format: w.format,
            version: w.version,
            profiles: w.profiles,
            favorites,
            spaces: w.spaces,
            other: w.other,
        }
    }
}

impl From<SidebarSnapshot> for Written {
    fn from(s: SidebarSnapshot) -> Self {
        // The lists per profile, in the order of the profiles, as before.
        let mut sets: Vec<FavoriteSet> = Vec::new();
        for f in &s.favorites {
            let at =
                (sets.iter().position(|set| set.profile_id == f.profile_id)).unwrap_or_else(|| {
                    sets.push(FavoriteSet {
                        profile_id: f.profile_id.clone(),
                        ..FavoriteSet::default()
                    });
                    sets.len() - 1
                });
            sets[at].items.push(f.tab.clone());
        }
        let place = |set: &FavoriteSet| {
            let at = s.profiles.iter().position(|p| p.id == set.profile_id);
            at.unwrap_or(usize::MAX)
        };
        sets.sort_by_key(place);
        let list = (s.favorites.into_iter())
            .map(|f| TabItem {
                profile_id: Some(f.profile_id),
                ..f.tab
            })
            .collect();
        Self {
            format: s.format,
            version: s.version,
            profiles: s.profiles,
            favorites: Some(sets),
            favorite_list: Some(list),
            spaces: s.spaces,
            other: s.other,
        }
    }
}

impl SidebarSnapshot {
    pub const FORMAT: &'static str = "magnetite-sidebar";
    pub const VERSION: u32 = 1;

    pub fn new() -> Self {
        Self {
            format: Self::FORMAT.to_string(),
            version: Self::VERSION,
            profiles: Vec::new(),
            favorites: Vec::new(),
            spaces: Vec::new(),
            other: Other::new(),
        }
    }

    /// The favorites that run in profile `profile`, in the order of the sidebar.
    pub fn favorites_of<'a>(&'a self, profile: &'a str) -> impl Iterator<Item = &'a TabItem> {
        (self.favorites.iter())
            .filter(move |f| f.profile_id == profile)
            .map(|f| &f.tab)
    }

    /// The profiles that have favorites, in the order of the profiles; one
    /// that is gone last.
    pub fn favorite_profiles(&self) -> Vec<&Id> {
        let mut out: Vec<&Id> = Vec::new();
        for f in &self.favorites {
            if !out.contains(&&f.profile_id) {
                out.push(&f.profile_id);
            }
        }
        let place = |id: &&Id| {
            let at = self.profiles.iter().position(|p| p.id == **id);
            at.unwrap_or(usize::MAX)
        };
        out.sort_by_key(place);
        out
    }

    /// The profile favorite `id` runs in; none: no favorite.
    pub fn favorite_profile(&self, id: &str) -> Option<&Id> {
        let favorite = self.favorites.iter().find(|f| f.tab.id == id)?;
        Some(&favorite.profile_id)
    }

    /// The ids of the favorites of all profiles in the order of the sidebar.
    pub fn favorite_ids_in_order(&self) -> Vec<Id> {
        self.favorites.iter().map(|f| f.tab.id.clone()).collect()
    }

    /// The favorites of all profiles in the order of the sidebar, each
    /// with the profile it runs in.
    pub fn favorites_in_order(&self) -> Vec<(&Id, &TabItem)> {
        (self.favorites.iter())
            .map(|f| (&f.profile_id, &f.tab))
            .collect()
    }

    /// Put favorite `id` before favorite `before` in the order of the
    /// sidebar, or last without one (or with one that is no favorite). Its
    /// profile stays. False if `id` is no favorite or stands there already.
    pub fn order_favorite(&mut self, id: &str, before: Option<&str>) -> bool {
        let Some(from) = self.favorites.iter().position(|f| f.tab.id == id) else {
            return false;
        };
        let was = self.favorite_ids_in_order();
        let favorite = self.favorites.remove(from);
        let to = before
            .and_then(|b| self.favorites.iter().position(|f| f.tab.id == b))
            .unwrap_or(self.favorites.len());
        self.favorites.insert(to, favorite);
        self.favorite_ids_in_order() != was
    }

    /// Give every lasting profile but the default one a colour, if it has
    /// none: the first of `PROFILE_COLORS` that no profile has, or once all
    /// are taken the one fewest profiles have. A profile that has a colour
    /// keeps it.
    pub fn color_profiles(&mut self) {
        for at in 0..self.profiles.len() {
            let p = &self.profiles[at];
            if p.is_default || p.ephemeral || p.isolated || p.color.is_some() {
                continue;
            }
            let users = |c: &Color| self.profiles.iter().filter(|p| p.color == Some(*c)).count();
            self.profiles[at].color = PROFILE_COLORS.iter().min_by_key(|c| users(c)).copied();
        }
    }

    /// Whether favorite `tab` shows in space `space`: in every space, unless
    /// it names the spaces it is for. Spaces that are gone (deleted, or of
    /// another device) do not count: a favorite left with none shows
    /// everywhere rather than nowhere.
    pub fn favorite_shows(&self, tab: &TabItem, space: &str) -> bool {
        let mut named = (tab.only_in.iter())
            .filter(|id| self.spaces.iter().any(|s| s.id == **id))
            .peekable();
        named.peek().is_none() || named.any(|id| id == space)
    }

    /// Whether anything in the sidebar runs in profile `id`
    /// (`profiles_in_use`).
    pub fn uses_profile(&self, id: &str) -> bool {
        self.profiles_in_use().any(|p| p == id)
    }

    /// The profiles that something in the sidebar runs in: a space, a
    /// favorite, or a tab that keeps a profile of its own. One can come
    /// more than once.
    pub fn profiles_in_use(&self) -> impl Iterator<Item = &Id> {
        let spaces = self.spaces.iter().map(|s| &s.profile_id);
        let favorites = self.favorites.iter().map(|f| &f.profile_id);
        let tabs = self.all_tabs().filter_map(|t| t.profile_id.as_ref());
        spaces.chain(favorites).chain(tabs)
    }

    /// Every bookmark in the snapshot, space by space, depth first.
    pub fn all_bookmarks(&self) -> impl Iterator<Item = &TabItem> {
        self.spaces
            .iter()
            .flat_map(|s| s.bookmarks.iter().flat_map(SidebarNode::tabs))
    }

    /// Every tab item in the snapshot, in sidebar order: favorites, then per
    /// space pinned (depth first) and Today.
    pub fn all_tabs(&self) -> impl Iterator<Item = &TabItem> {
        let favs = self.favorites.iter().map(|f| &f.tab);
        let spaces = self.spaces.iter().flat_map(|s| {
            s.pinned
                .iter()
                .flat_map(SidebarNode::tabs)
                .chain(s.today.iter())
        });
        favs.chain(spaces)
    }

    /// Call `f` on every tab item and bookmark in the snapshot.
    pub fn for_each_tab_mut(&mut self, f: &mut dyn FnMut(&mut TabItem)) {
        fn nodes(list: &mut [SidebarNode], f: &mut dyn FnMut(&mut TabItem)) {
            for n in list {
                match n {
                    SidebarNode::Tab(t) => f(t),
                    SidebarNode::Folder(folder) => nodes(&mut folder.children, f),
                }
            }
        }
        for favorite in &mut self.favorites {
            f(&mut favorite.tab);
        }
        for space in &mut self.spaces {
            nodes(&mut space.pinned, f);
            space.today.iter_mut().for_each(&mut *f);
            nodes(&mut space.bookmarks, f);
        }
    }
}

impl Default for SidebarSnapshot {
    fn default() -> Self {
        Self::new()
    }
}

impl SidebarNode {
    /// Depth-first iterator over the tabs below (and including) this node.
    pub fn tabs(&self) -> Box<dyn Iterator<Item = &TabItem> + '_> {
        match self {
            SidebarNode::Tab(t) => Box::new(std::iter::once(t)),
            SidebarNode::Folder(f) => Box::new(f.children.iter().flat_map(SidebarNode::tabs)),
        }
    }

    pub fn id(&self) -> &str {
        match self {
            SidebarNode::Tab(t) => &t.id,
            SidebarNode::Folder(f) => &f.id,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sidebar as a version before the one list of favorites wrote it:
    /// profile `w` before `p`, each with a list of its own.
    fn before_the_one_list() -> serde_json::Value {
        let fav = |id: &str| serde_json::json!({"id": id, "url": format!("https://{id}.example/"), "title": id});
        serde_json::json!({
            "format": "magnetite-sidebar", "version": 1,
            "profiles": [{"id": "w", "name": "Work"}, {"id": "p", "name": "Me", "is_default": true}],
            "favorites": [
                {"profile_id": "p", "items": [fav("p1"), fav("p2")]},
                {"profile_id": "w", "items": [fav("w1")]},
            ],
            "spaces": [],
        })
    }

    #[test]
    fn favorites_are_written_as_one_list_and_as_the_lists_per_profile() {
        let mut snap: SidebarSnapshot = serde_json::from_value(before_the_one_list()).unwrap();
        // As that version showed them: list after list in the order of the profiles.
        assert_eq!(snap.favorite_ids_in_order(), ["w1", "p1", "p2"]);
        assert_eq!(snap.favorite_profile("w1").map(String::as_str), Some("w"));
        assert!(
            snap.favorites[0].tab.profile_id.is_none(),
            "the favorite's own says it"
        );
        assert!(snap.order_favorite("p2", Some("w1")));
        assert!(
            !snap.order_favorite("p2", Some("w1")),
            "it stands there already"
        );
        assert!(!snap.order_favorite("gone", None));

        let written = serde_json::to_value(&snap).unwrap();
        let list: Vec<(&str, &str)> = (written["favorite_list"].as_array().unwrap().iter())
            .map(|t| (t["id"].as_str().unwrap(), t["profile_id"].as_str().unwrap()))
            .collect();
        assert_eq!(list, [("p2", "p"), ("w1", "w"), ("p1", "p")]);
        // The lists per profile for a version that reads those, in the order of the profiles.
        let lists: Vec<(&str, Vec<&str>)> = (written["favorites"].as_array().unwrap().iter())
            .map(|set| {
                let items = set["items"].as_array().unwrap().iter();
                (
                    set["profile_id"].as_str().unwrap(),
                    items.map(|t| t["id"].as_str().unwrap()).collect(),
                )
            })
            .collect();
        assert_eq!(lists, [("w", vec!["w1"]), ("p", vec!["p2", "p1"])]);
        assert!(
            written["favorites"][0]["items"][0]
                .get("profile_id")
                .is_none(),
            "as before"
        );
        let back: SidebarSnapshot = serde_json::from_value(written).unwrap();
        assert_eq!(back, snap);
    }

    #[test]
    fn what_a_version_before_the_one_list_changed_counts() {
        let mut snap: SidebarSnapshot = serde_json::from_value(before_the_one_list()).unwrap();
        snap.order_favorite("p2", Some("w1"));
        // Such a version carries the one list along and changes its own
        // lists: it adds `p3` behind `p1`, removes `w1`, gives `p2` to
        // profile `w` and a new title, and sorts `p1` before it.
        let mut written = serde_json::to_value(&snap).unwrap();
        let fav = |id: &str, title: &str| serde_json::json!({"id": id, "url": format!("https://{id}.example/"), "title": title});
        written["favorites"] = serde_json::json!([
            {"profile_id": "p", "items": [fav("p1", "p1"), fav("p3", "p3")]},
            {"profile_id": "w", "items": [fav("p2", "renamed")]},
        ]);
        let back: SidebarSnapshot = serde_json::from_value(written).unwrap();
        let shown: Vec<(&str, &str, &str)> = (back.favorites_in_order().into_iter())
            .map(|(profile, t)| (t.id.as_str(), profile.as_str(), t.title.as_str()))
            .collect();
        // The order is the one list's; the new one stands behind its neighbor.
        assert_eq!(
            shown,
            [("p2", "w", "renamed"), ("p1", "p", "p1"), ("p3", "p", "p3")]
        );
    }

    #[test]
    fn the_one_list_alone_is_read_too() {
        let fav = |id: &str, profile: &str| serde_json::json!({"id": id, "url": format!("https://{id}.example/"), "title": id, "profile_id": profile});
        let snap: SidebarSnapshot = serde_json::from_value(serde_json::json!({
            "format": "magnetite-sidebar", "version": 1,
            "profiles": [{"id": "p", "name": "Me", "is_default": true}, {"id": "w", "name": "Work"}],
            "favorite_list": [fav("w1", "w"), fav("p1", "p"), fav("w2", "w")],
            "spaces": [],
        }))
        .unwrap();
        assert_eq!(snap.favorite_ids_in_order(), ["w1", "p1", "w2"]);
        let of = |profile: &'static str| -> Vec<&str> {
            snap.favorites_of(profile).map(|t| t.id.as_str()).collect()
        };
        assert_eq!((of("w"), of("p")), (vec!["w1", "w2"], vec!["p1"]));
    }

    #[test]
    fn what_a_newer_version_wrote_is_kept_and_written_back() {
        // Every part of the sidebar with a field this version does not know.
        // Not a list of favorites per profile: those are written for the versions
        // before the one list, and no later one adds to them.
        let written = serde_json::json!({
            "format": "magnetite-sidebar", "version": 1, "mood": "calm",
            "profiles": [{"id": "p", "name": "Me", "is_default": true, "badge": {"shape": "dot"}}],
            "favorites": [{"profile_id": "p", "items": [
                {"id": "f", "url": "https://example.org/", "title": "F", "custom_title": false,
                 "unread": false, "note": "read later"}
            ]}],
            "spaces": [{
                "id": "s", "title": "Work", "profile_id": "p", "wallpaper": "hills",
                "pinned": [{"kind": "folder", "id": "d", "title": "Docs", "stripe": [1, 2], "children": [
                    {"kind": "tab", "id": "t", "url": "https://example.org/t", "title": "T",
                     "custom_title": false, "unread": false, "muted": true}
                ], "smart": {"source": {"service": "youtrack", "url": "https://example.org", "query": "for: me"},
                    "limit": 20, "refresh_minutes": 15, "items": [], "filled": false, "sort": "newest"}}],
                "today": []
            }]
        });
        let read: SidebarSnapshot = serde_json::from_value(written.clone()).unwrap();
        assert_eq!(read.spaces[0].title, "Work");
        assert_eq!(read.spaces[0].other["wallpaper"], "hills");
        // Written back as it came, and with the one list of the favorites beside it.
        let mut back = serde_json::to_value(&read).unwrap();
        let list = back
            .as_object_mut()
            .unwrap()
            .remove("favorite_list")
            .unwrap();
        assert_eq!(back, written);
        assert_eq!(list[0]["note"], "read later");
        assert_eq!(list[0]["profile_id"], "p");
    }
}
