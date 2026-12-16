// What the Settings page works with.
import type { Color, DefaultBrowser, ExtensionInfo, MediaDevice, Settings } from "../bridge";
import type { ShortcutAction, ShortcutFirst } from "./shortcutKeys";

/** Everything the Settings page shows (`get_settings`). */
export interface Info {
  settings: Settings;
  sync_signed_in: boolean;
  /** `synced` false: stays on this device, because only spaces kept here use it. */
  /** `isolated`: a kept isolated tab's profile, named after its tab; for its passwords, permissions and site data only. */
  profiles: { id: string; name: string; is_default: boolean; ephemeral?: boolean; isolated?: boolean; color?: Color; synced: boolean }[];
  /** `synced` false: kept on this device alone ("Only on this device"). */
  /** `keys`: the keys that go to the space (Settings → Shortcuts), null without. `shortcut`: the keys saved for it, which may not count here (fixed on this system, or something else has them). */
  spaces: { id: string; title: string; icon?: string; icon_image?: string | null; accent?: Color | null; profile_id: string; bookmarks: number; bookmark_tree: boolean; pinned: number; synced: boolean; keys: string | null; shortcut: string | null; auto_archive_hours: number | null }[];
  active_space: string;
  /** `url`: the page a favorite shows now; `home`: the address it is a favorite of. */
  /** `sync`: "on" sent to the other devices; "here" kept on this device alone; "profile" stays here with its profile, which only spaces kept here use; "private" a private favorite, never synced. */
  favorites: { id: string; title: string; url: string; home?: string | null; profile_id?: string | null; only_in: string[]; sync: "on" | "here" | "profile" | "private" }[];
  archive_count: number;
  history_count: number;
  /** Whether Magnetite opens links from other apps ("unknown": not on this system). */
  default_browser: DefaultBrowser;
  version: string;
  /** Git commit of this build, when the build named it. */
  commit: string | null;
  /** Where the source lives (workspace `repository`). */
  repository: string;
  engine: { chromium: string; cef: string };
  data_dir: string;
  /** The language "Same as the system" is: the first of the system's languages Magnetite has. */
  system_language: string;
  /** The chosen download folder is not there (any more). */
  download_folder_missing: boolean;
  /** Installed extensions of the page in front's profile. */
  extensions: ExtensionInfo[];
  /** The extensions of every lasting profile. */
  profile_extensions: { profile: string; extensions: ExtensionInfo[]; pinned: string[] }[];
  /** The lasting profiles with an extension that replaces the new tab page, and its name: what New Tab can open there. */
  new_tab_pages: { profile: string; name: string }[];
  /** The filter lists one can subscribe to, and whether downloads are under way. */
  adblock: {
    lists: { id: string; name: string; about: string; host: string; fetched_at: number | null; error: string | null }[];
    working: boolean;
    /** A first start before its first website: chosen lists are downloaded once one is opened. */
    held: boolean;
    /** The ids of the recommended lists, which a new installation starts with. */
    recommended: string[];
  };
  /** Whether this system has a web engine of its own that Magnetite can show pages in, and the services that open in it. */
  system_engine: { available: boolean; known_sites: string[]; name: string; about: string };
  /** Every shortcut whose keys can be changed, with the keys it has and those it began with (null: none). */
  /** `first`: who gets the keys first when a page is in focus, and `default_first` who does until the user says otherwise. */
  /** The shortcuts this system has; `system_wide`: the system hands their keys over from every app, so who gets them first does not apply. */
  shortcuts: { action: ShortcutAction; keys: string | null; default: string | null; first: ShortcutFirst; default_first: ShortcutFirst; system_wide: boolean }[];
  /** The cameras and microphones connected now, as the main page last read them. */
  media_devices: { cameras: MediaDevice[]; microphones: MediaDevice[] };
  /** Where Chromium keeps its encryption key: macOS Keychain, or its fixed test key (`--mock-keychain`). */
  keychain: "keychain" | "test";
}

/** Changed settings; the page saves them merged into the current ones. */
export type SettingsPatch = Partial<Settings>;
