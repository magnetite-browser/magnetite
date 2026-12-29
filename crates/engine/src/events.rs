/// Identifies a content window (one loaded tab) for the engine's lifetime.
pub type ContentId = u64;

/// Commands from keyboard shortcuts in content windows and from the menu bar.
/// The sidebar handles its own keys in JavaScript and sends them as UI
/// queries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shortcut {
    NewTab,
    /// `Cmd+N`: another window on the same sidebar.
    NewWindow,
    /// `Cmd+Shift+W`: close the window (the last one quits).
    CloseWindow,
    CloseTab,
    FocusAddress,
    ToggleSidebar,
    NextTab,
    PrevTab,
    ReopenClosed,
    TogglePin,
    /// The links of the tab in front grow a tree below it, or not.
    ToggleTree,
    NewSpace,
    /// `Cmd+Option+T`: the command bar for a new isolated tab.
    NewIsolatedTab,
    /// `Cmd+Shift+P`: open the private space, or go to it.
    PrivateSpace,
    /// `Cmd+Shift+X`: close the private space at once, from any
    /// space, with everything opened from it.
    ClosePrivateSpace,
    /// `Cmd+Shift+D`: hide the private space, from any space: it stays
    /// open but shows nowhere until `PrivateSpace` goes to it again.
    HidePrivateSpace,
    NextSpace,
    PrevSpace,
    /// 1-based, `Cmd+1` to `Cmd+9`.
    SelectTab(u8),
    /// 1-based, `Ctrl+1` to `Ctrl+9` (`Alt` outside macOS).
    SelectSpace(u8),
    /// `Ctrl+0` (`Alt+0` outside macOS): the list of all spaces by name,
    /// to choose one from.
    SpacePicker,
    /// Keys a space has of its own were pressed (Settings → Shortcuts);
    /// the app knows whose they are.
    SpaceKeys(crate::keymap::Combo),
    /// Escape inside the peek window.
    ClosePeek,
    /// `Cmd+O` inside the peek window: keep the page as a tab.
    PeekToTab,
    /// The peek's split button: keep the page as a tab beside the current one.
    PeekToSplit,
    /// `Cmd+Shift+C`: copy the page's link (the page may claim the key).
    CopyLink,
    /// `Cmd+Shift+O`: open the site panel (the page may claim the key).
    SitePanel,
    /// `Cmd+Option+P`: close the open web panel, or open the one used
    /// last (the page may claim the key).
    WebPanel,
    /// `Cmd+Shift+2`: start the capture tool (the page may claim the key).
    Capture,
    /// `Cmd+Shift+=`: open a page beside the current one (split view).
    NewSplit,
    /// `Cmd+Option+I` / F12: open or close the page's `DevTools`.
    ToggleDevTools,
    /// `Cmd+Option+J`, `Cmd+Option+C`, `Cmd+Option+E`: open the page's
    /// `DevTools` on that panel, or start their element picker.
    DevPanel(DevPanel),
    /// `Cmd+Option+R`: clear the site's storage and load the page anew,
    /// past the cache (the page may claim the key).
    DevReset,
    /// Menu bar, `Cmd+,`: open Settings.
    Settings,
    /// Menu bar, `Cmd+Option+L` (Chromium's downloads command): the sidebar's
    /// download list.
    Downloads,
    /// Menu bar: reload the page in front (Chromium takes `Cmd+R` itself).
    Reload,
    /// Menu bar, `Cmd+Shift+R`: reload the page in front past the cache.
    /// Chromium had the key in its own main menu, which ours replaces.
    HardReload,
    /// Menu bar, `Cmd+[` / `Cmd+]`: go back or forward in the page in front.
    Back,
    Forward,
    /// Menu bar: zoom the page in front a step in or out, or back to 100 %.
    ZoomIn,
    ZoomOut,
    ZoomReset,
    /// `Cmd+P`: print the page in front (the page may claim the key).
    Print,
    /// `Cmd+F`: find in the page in front (the page may claim the key).
    Find,
    /// `Cmd+G` / `Cmd+Shift+G`: the next or previous match (the page may
    /// claim the keys).
    FindNext,
    FindPrevious,
    /// Menu bar, `Cmd+Y`: the history view in the sidebar.
    History,
    /// Menu bar, `Cmd+B`: the bookmarks view in the sidebar.
    Bookmarks,
    /// Menu bar, `Cmd+Shift+A`: the archive view in the sidebar.
    Archive,
    /// Menu bar, `Cmd+Shift+B`: save the active tab's page to the bookmarks
    /// of its space (the page may claim the key).
    BookmarkPage,
    /// The quick search's keys, system-wide (`Action::QuickSearch`), or
    /// File → New Mini Window: the quick search, whose pick opens in a mini
    /// window.
    NewMini,
}

/// Where `DevTools` open (`Engine::content_show_panel`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DevPanel {
    Elements,
    Console,
    Network,
    Sources,
    Application,
    /// The Elements panel with the element picker started.
    Picker,
}

impl DevPanel {
    /// The panel's name in the `DevTools` frontend.
    pub(crate) fn frontend_name(self) -> &'static str {
        match self {
            Self::Elements | Self::Picker => "elements",
            Self::Console => "console",
            Self::Network => "network",
            Self::Sources => "sources",
            Self::Application => "resources",
        }
    }
}

/// A choice from our items in the `DevTools` menu (`EngineEvent::DevToolsMenu`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DevToolsAction {
    /// Dock there from now on (the setting), or open in their own window.
    Dock(crate::DevToolsDock),
    Close,
}

/// Where a download is (`DownloadReport`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadState {
    InProgress,
    Finished,
    /// Interrupted: the network, the disk or the server.
    Failed,
    /// Cancelled: in the list (`Engine::control_download`) or in the save
    /// dialog.
    Canceled,
}

/// One entry of a page's history (`Engine::content_history`), as back's and
/// forward's menus list it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct HistoryEntry {
    /// How many entries it is from the current one: negative back, `0` the
    /// current one, positive forward.
    pub step: i32,
    pub url: String,
    /// The page's title, empty if it had none.
    pub title: String,
}

/// One download as Chromium reports it (`EngineEvent::Download`).
#[derive(Debug, Clone)]
pub struct DownloadReport {
    /// Chromium's id: unique per profile while Magnetite runs.
    pub id: u32,
    /// Context id of the profile (`""`: the default one), if known.
    pub context: Option<String>,
    /// The file's name (final once finished).
    pub name: String,
    /// Where the file is, once finished.
    pub path: Option<std::path::PathBuf>,
    pub received: i64,
    /// Size, when the server said.
    pub total: Option<i64>,
    pub state: DownloadState,
    /// Paused by the user while it runs (`Engine::control_download`).
    pub paused: bool,
    /// The web address it was asked from, when a retry can fetch it again
    /// (`Engine::start_download`).
    pub url: Option<String>,
}

/// Who asked for a URL (`EngineEvent::OpenUrlRequested`); the app decides by
/// it which kinds of address to open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UrlSource {
    /// A web page (or an extension page, or `DevTools`).
    Page,
    /// Magnetite's own UI.
    Ui,
    /// Another app (we are the default browser), or `open -a`.
    OtherApp,
    /// A window Chromium opened itself, such as an extension's new tab.
    Chromium,
    /// A local file a page asks to open in a new tab: one the user dropped
    /// on it, or one a local page links to (`MagnetiteClient::on_open_urlfrom_tab`).
    Drop,
}

/// A choice from the menu bar's Extensions menu (`EngineEvent::ExtensionMenu`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExtensionMenuAction {
    /// Open the extension (its popup) for the page in front.
    Open(String),
    /// Show it in the sidebar, or stop showing it there.
    TogglePin(String),
    /// `chrome://extensions`.
    Manage,
    /// The Chrome Web Store, to install more.
    Store,
}

/// What happened to a split divider (`EngineEvent::SplitDivider`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DividerAction {
    /// Dragged to this screen position (DIP) along the split's axis.
    Move(i32),
    /// Let go after dragging.
    Release,
    /// Double-clicked: give the split equal sizes.
    Equalize,
}

/// Which side of a page a new tab goes on (`ExtensionTabPlace`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Before,
    After,
}

/// Where an extension asked for the tab it opens (`chrome.tabs.create`'s
/// `index` and `pinned`; `EngineEvent::ExtensionTabOpened`). Every page is
/// a Chromium window holding one tab: Magnetite's CEF names the index as
/// the page now there, which the tab goes before (0), or for an index past
/// the last tab the last page, which it goes after (1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ExtensionTabPlace {
    /// The page the tab goes beside; none: no index asked for.
    pub next_to: Option<(ContentId, Side)>,
    pub pinned: bool,
}

impl ExtensionTabPlace {
    /// `index` as Chromium hands it over for the window of `page` (-1:
    /// none asked for).
    pub(crate) fn new(page: ContentId, index: i32, pinned: bool) -> Self {
        let side = match index {
            ..0 => None,
            0 => Some(Side::Before),
            _ => Some(Side::After),
        };
        Self {
            next_to: side.map(|side| (page, side)),
            pinned,
        }
    }
}

/// Who opened a tab whose page exists already (`EngineEvent::ExtensionTabOpened`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenedBy {
    /// The page itself (`window.open`, a link with a target).
    Page(ContentId),
    /// An extension, which asked for this place.
    Extension(ExtensionTabPlace),
}

/// How short of memory the system says it is (`EngineEvent::MemoryPressure`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryPressure {
    /// Memory is getting tight.
    Warning,
    /// The system is about to end processes to get memory back.
    Critical,
}

/// Everything the engine reports to the application.
#[derive(Debug, Clone)]
pub enum EngineEvent {
    /// A choice in page `id`'s `DevTools` menu: dock elsewhere or close.
    DevToolsMenu {
        id: ContentId,
        action: DevToolsAction,
    },
    /// The divider beside docked DevTools was let go or double-clicked:
    /// their size per side, to keep.
    DevToolsResized(crate::DevToolsSize),
    /// The web panel showing page `id` was dragged to `width` points and
    /// let go, or double-clicked at its edge (none: the usual width).
    WebPanelResized {
        id: ContentId,
        width: Option<u32>,
    },
    /// The close button of the open web panel was pressed.
    WebPanelClose,
    /// A divider between split pages was dragged, let go or double-clicked.
    /// `path` and `index` name it as in `magnetite_core::split::Divider`.
    SplitDivider {
        path: Vec<usize>,
        index: usize,
        action: DividerAction,
    },
    /// Page `id` logged an error to its console: an uncaught exception, a
    /// failed request, `console.error`.
    ConsoleError {
        id: ContentId,
    },
    /// A picture of page `id`, which is being recorded
    /// (`Engine::screencast`): a JPEG, base64.
    ScreencastFrame {
        id: ContentId,
        jpeg: String,
    },
    /// Page `id` could not load `url` and shows an error page at that
    /// address; no `UrlChanged` comes for it. `refused`: nothing listens at
    /// that address (a development server that is not running).
    LoadFailed {
        id: ContentId,
        url: String,
        refused: bool,
    },
    /// CEF is initialised; the delegate may create the frame now.
    Ready,
    /// The frame window and the sidebar view exist.
    /// Window `win` has its frame: its sidebar loads, pages can be shown.
    FrameCreated {
        win: crate::WindowId,
    },
    /// Window `win` closed, one of several; its pages report their own
    /// closing (`ContentClosed`).
    WindowClosed {
        win: crate::WindowId,
    },
    /// The sidebar page finished loading (safe to push state).
    SidebarLoaded,
    /// Window `win` moved, was resized, maximized or restored, or opened
    /// elsewhere than asked; `placement` is where it is now, for
    /// `Engine::create_frame` to open it the same way at the next start.
    FramePlaced {
        win: crate::WindowId,
        placement: crate::WindowPlacement,
    },
    /// Window `win` is in full screen from now on, or no longer. On its way
    /// in or out it is.
    FrameFullscreen {
        win: crate::WindowId,
        fullscreen: bool,
    },
    ContentCreated {
        id: ContentId,
    },
    /// Chromium threw the page's contents away to save memory, as an
    /// extension asked (`chrome.tabs.discard`). The page draws nothing from
    /// here on, not even after a reload (CEF lets go of its view): close it,
    /// or make it again (`Engine::remake_content`).
    ContentDiscarded {
        id: ContentId,
    },
    ContentClosed {
        id: ContentId,
    },
    TitleChanged {
        id: ContentId,
        title: String,
    },
    UrlChanged {
        id: ContentId,
        url: String,
    },
    FaviconChanged {
        id: ContentId,
        url: Option<String>,
    },
    /// A page got keyboard focus.
    ContentFocused {
        id: ContentId,
    },
    /// What the page plays changed; `None` when nothing plays any more.
    MediaChanged {
        id: ContentId,
        media: Option<crate::MediaState>,
    },
    /// A choice from the menu bar's Extensions menu.
    ExtensionMenu(ExtensionMenuAction),
    /// Chromium's own extension pins changed ("Pin to toolbar"): read
    /// [`crate::Engine::extensions`] again.
    ExtensionPinsChanged,
    /// The password and autofill switches were changed on one of Chromium's
    /// own pages, to these: keep them and hand them back with
    /// [`crate::Engine::set_autofill`], which sets every profile alike.
    AutofillChanged(crate::AutofillPrefs),
    /// Third-party cookies were blocked or allowed on one of Chromium's own
    /// pages, or by an extension: keep it and hand it back with
    /// [`crate::Engine::set_third_party_cookies_blocked`], which sets every
    /// profile alike.
    ThirdPartyCookiesChanged(bool),
    /// Page `id` may need third-party cookies, which are blocked: another
    /// site refused it something its held-back cookies were meant for
    /// (`cookie_sites.rs`). `site` is the page's site; allow it with
    /// [`crate::Engine::set_cross_site_cookie_sites`].
    CrossSiteCookiesWanted {
        id: ContentId,
        site: String,
    },
    /// A download started, moved on (about every percent), finished or failed.
    Download(DownloadReport),
    /// A page asks for a permission; answer with
    /// [`crate::Engine::answer_permission_prompt`].
    PermissionPrompt(crate::PermissionPrompt),
    /// A permission prompt is over: answered, or gone with a navigation or
    /// its page.
    PermissionPromptClosed {
        id: u64,
    },
    /// "Back to Tab" on the picture-in-picture controls: show page `id`
    /// (the engine already put its video back into the page).
    BackToTab {
        id: ContentId,
    },
    /// Connection or zoom of a page changed (after loads and zoom keys).
    SiteChanged {
        id: ContentId,
        state: crate::SiteState,
    },
    /// The page started or stopped using the camera or microphone.
    MediaAccessChanged {
        id: ContentId,
        camera: bool,
        microphone: bool,
    },
    /// Another page (or the page itself) started or stopped sharing this
    /// tab's picture, or this page started or stopped sharing a tab
    /// (`tabshare.rs`).
    ShareChanged {
        id: ContentId,
        shared: bool,
        sharing: bool,
    },
    /// Protected playback failed in Chromium page `id`, at `url`
    /// (`protected.rs`), where the system has an engine of its own to play
    /// it in. `context`: the profile of the page.
    ProtectedPlaybackFailed {
        id: ContentId,
        url: String,
        context: Option<String>,
    },
    LoadingChanged {
        id: ContentId,
        loading: bool,
        can_go_back: bool,
        can_go_forward: bool,
    },
    /// Something asks for `url` in a new tab: a page (target=_blank, middle
    /// click, …), another app, or a window Chromium opened itself. `new_window`
    /// is set for Shift+click / window.open with a window disposition,
    /// `own_window` for "Open Link in New Window" in the page's menu; `locked`
    /// when the source tab is domain-locked. `context` is the profile id of
    /// the opener's context (`""`: the default context; `None`: no opener),
    /// so the new tab keeps the opener's cookies and nothing else.
    OpenUrlRequested {
        from: Option<ContentId>,
        url: String,
        background: bool,
        new_window: bool,
        /// The user chose "Open Link in New Window" in the page's menu.
        own_window: bool,
        locked: bool,
        source: UrlSource,
        context: Option<String>,
    },
    /// `url` as a new isolated tab, in a profile of its own (not the
    /// page's): the user chose "Open Link in Isolated Tab" in the menu of
    /// page `from`. `background`: whether the tab stays behind; `None` as
    /// Settings → Links says for a link opened in a new tab.
    OpenIsolatedRequested {
        url: String,
        from: Option<ContentId>,
        background: Option<bool>,
    },
    /// An extension opened a tab (`chrome.tabs.create`, or a normal window
    /// with `chrome.windows.create`), or a page did (`window.open`, a link
    /// with a target), and its page exists already: content `id`, loading
    /// `url` in the profile `context` (`""`: the default context) of the
    /// page the tab was opened from. The delegate makes a tab for it, or
    /// closes the content.
    ExtensionTabOpened {
        id: ContentId,
        url: String,
        background: bool,
        by: OpenedBy,
        context: String,
    },
    /// An extension pinned or unpinned the tab of page `id`
    /// (`chrome.tabs.update`). Chromium has it so now; the delegate pins or
    /// unpins the page's tab to match, or says otherwise
    /// (`Engine::set_content_pinned`).
    ExtensionPinnedTab {
        id: ContentId,
        pinned: bool,
    },
    /// An extension removes the tab of page `id` (`chrome.tabs.remove`):
    /// Chromium leaves it to the delegate, which closes it as the user
    /// would. The extension's call ends once the page is gone.
    ExtensionRemovedTab {
        id: ContentId,
    },
    /// An extension makes the tab of page `id` the active tab of its window
    /// (`chrome.tabs.update` with `active`) while another page is in front:
    /// the delegate shows it.
    ExtensionActivatedTab {
        id: ContentId,
    },
    /// An extension moves the tab of page `id` (`chrome.tabs.move`): right
    /// before or after the tab of page `beside`, and into the window that
    /// page is in when that is another one; or, with `new_window`, to a
    /// new window (`chrome.windows.create` with a tab). The delegate places
    /// it, then says `Engine::finish_tab_move(request)`, also when it
    /// moved nothing.
    ExtensionMovedTab {
        id: ContentId,
        beside: Option<(ContentId, Side)>,
        new_window: bool,
        request: i32,
    },
    Shortcut {
        from: Option<ContentId>,
        shortcut: Shortcut,
    },
    /// Magnetite was started again while running (a link from another app,
    /// `magnetite <url>` in a terminal, the menu entry). `argv` is that
    /// start's whole command line, `cwd` the folder it ran in.
    Relaunched {
        argv: Vec<String>,
        cwd: Option<std::path::PathBuf>,
    },
    /// The user asked to quit (Quit in a menu, Cmd+Q, SIGTERM;
    /// on Linux and Windows also closing the last window). The delegate
    /// should save state and call [`crate::Engine::quit`].
    QuitRequested,
    /// The last window was closed and Magnetite runs on without one (macOS).
    /// The delegate should save state, as before quitting.
    FrameHidden,
    /// Fires roughly once a minute for housekeeping (auto-archive, unloading).
    Tick,
    /// The system is short of memory: pages nobody looks at should go.
    MemoryPressure(MemoryPressure),
    /// "Open in" on mini window `id`: make its page a tab of `space` (the
    /// space shown first, `Engine::set_mini_spaces`, when `None`).
    MiniToTab {
        id: ContentId,
        space: Option<String>,
    },
    /// Enter in mini window `id`'s address field: `input` is what was
    /// typed, an address or a search.
    MiniNavigate {
        id: ContentId,
        input: String,
    },
}

impl EngineEvent {
    /// The event's kind, for logs: never its payload, which carries the
    /// user's addresses, titles and file names.
    pub fn name(&self) -> &'static str {
        match self {
            Self::DevToolsMenu { .. } => "DevToolsMenu",
            Self::SplitDivider { .. } => "SplitDivider",
            Self::DevToolsResized(_) => "DevToolsResized",
            Self::WebPanelResized { .. } => "WebPanelResized",
            Self::WebPanelClose => "WebPanelClose",
            Self::ConsoleError { .. } => "ConsoleError",
            Self::LoadFailed { .. } => "LoadFailed",
            Self::ScreencastFrame { .. } => "ScreencastFrame",
            Self::Ready => "Ready",
            Self::FrameCreated { .. } => "FrameCreated",
            Self::WindowClosed { .. } => "WindowClosed",
            Self::SidebarLoaded => "SidebarLoaded",
            Self::FramePlaced { .. } => "FramePlaced",
            Self::FrameFullscreen { .. } => "FrameFullscreen",
            Self::ContentCreated { .. } => "ContentCreated",
            Self::ContentDiscarded { .. } => "ContentDiscarded",
            Self::ContentClosed { .. } => "ContentClosed",
            Self::TitleChanged { .. } => "TitleChanged",
            Self::UrlChanged { .. } => "UrlChanged",
            Self::FaviconChanged { .. } => "FaviconChanged",
            Self::ContentFocused { .. } => "ContentFocused",
            Self::MediaChanged { .. } => "MediaChanged",
            Self::ShareChanged { .. } => "ShareChanged",
            Self::ProtectedPlaybackFailed { .. } => "ProtectedPlaybackFailed",
            Self::ExtensionMenu(..) => "ExtensionMenu",
            Self::ExtensionPinsChanged => "ExtensionPinsChanged",
            Self::AutofillChanged(_) => "AutofillChanged",
            Self::ThirdPartyCookiesChanged(_) => "ThirdPartyCookiesChanged",
            Self::CrossSiteCookiesWanted { .. } => "CrossSiteCookiesWanted",
            Self::Download(_) => "Download",
            Self::PermissionPrompt(_) => "PermissionPrompt",
            Self::PermissionPromptClosed { .. } => "PermissionPromptClosed",
            Self::BackToTab { .. } => "BackToTab",
            Self::SiteChanged { .. } => "SiteChanged",
            Self::MediaAccessChanged { .. } => "MediaAccessChanged",
            Self::LoadingChanged { .. } => "LoadingChanged",
            Self::OpenUrlRequested { .. } => "OpenUrlRequested",
            Self::OpenIsolatedRequested { .. } => "OpenIsolatedRequested",
            Self::ExtensionTabOpened { .. } => "ExtensionTabOpened",
            Self::ExtensionPinnedTab { .. } => "ExtensionPinnedTab",
            Self::ExtensionRemovedTab { .. } => "ExtensionRemovedTab",
            Self::ExtensionActivatedTab { .. } => "ExtensionActivatedTab",
            Self::ExtensionMovedTab { .. } => "ExtensionMovedTab",
            Self::Shortcut { .. } => "Shortcut",
            Self::Relaunched { .. } => "Relaunched",
            Self::QuitRequested => "QuitRequested",
            Self::FrameHidden => "FrameHidden",
            Self::Tick => "Tick",
            Self::MemoryPressure(_) => "MemoryPressure",
            Self::MiniToTab { .. } => "MiniToTab",
            Self::MiniNavigate { .. } => "MiniNavigate",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ExtensionTabPlace, Side};

    #[test]
    fn an_index_in_a_pages_window_says_which_side_of_the_page() {
        let place = |index| ExtensionTabPlace::new(7, index, false).next_to;
        assert_eq!(place(-1), None);
        assert_eq!(place(0), Some((7, Side::Before)));
        assert_eq!(place(1), Some((7, Side::After)));
        assert_eq!(place(5), Some((7, Side::After)));
    }
}
