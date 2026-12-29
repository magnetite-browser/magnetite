// The UI's icons: Lucide (ISC licence, bundled with the app), 16 px with a
// slightly lighter stroke than Lucide's default. Call sites use these names;
// to change an icon, change the mapping here.
import type { ComponentType } from "react";
import * as L from "lucide-react";
import type { LucideIcon, LucideProps } from "lucide-react";

/** Any icon of this file, for props and tables that take one. */
export type IconComponent = ComponentType<LucideProps>;

/** `Lucide` with our defaults; props given at the call site win. */
function icon(Lucide: LucideIcon, defaults: LucideProps = {}) {
  return (p: LucideProps) => <Lucide size={16} strokeWidth={1.75} {...defaults} {...p} />;
}

// Media controls read better filled at this size.
const filled: LucideProps = { fill: "currentColor" };

export const Back = icon(L.ChevronLeft);
export const Forward = icon(L.ChevronRight);
/** The arrow on a pinned tab that has left its page (Rows.tsx). */
export const HomeArrow = icon(L.ArrowLeft);
export const Reload = icon(L.RotateCw);
export const Reset = icon(L.RotateCcw);
export const SidebarIcon = icon(L.PanelLeft);
export const Close = icon(L.X);
/** The private space. */
export const MaskIcon = icon(L.VenetianMask);
/** An isolated tab: a box of its own, as its row's dashed frame. */
export const IsolatedIcon = icon(L.SquareDashed);
/** The top bar's maximize button (Linux, Windows). */
export const Maximize = icon(L.Square, { size: 13 });
export const ChevronDown = icon(L.ChevronDown);
export const ChevronUp = icon(L.ChevronUp);
export const ChevronRight = icon(L.ChevronRight);
export const TreeIcon = icon(L.ListTree);
/** The find bar's options: match case, whole word, diacritics, regular expression. */
export const CaseIcon = icon(L.CaseSensitive);
export const WholeWordIcon = icon(L.WholeWord);
/** A small "a" with an accent over it: Lucide has no icon for diacritics. */
export const DiacriticsIcon = icon(
  L.createLucideIcon("diacritics", [
    ["circle", { cx: "11", cy: "15", r: "4", key: "bowl" }],
    ["path", { d: "M15 11v8", key: "stem" }],
    ["path", { d: "m10.5 8 3-4", key: "acute" }],
  ]),
);
export const RegexIcon = icon(L.Regex);
export const PinIcon = icon(L.Pin);
/** The button that unpins a pinned tab without a page (Rows.tsx). */
export const UnpinIcon = icon(L.PinOff);
export const Plus = icon(L.Plus);
export const BookmarkIcon = icon(L.Bookmark);
export const KeepActiveIcon = icon(L.Zap);
export const Minus = icon(L.Minus);
export const Check = icon(L.Check);
export const Archive = icon(L.Archive);
export const Trash = icon(L.Trash2);
export const HistoryIcon = icon(L.History);
export const DownloadIcon = icon(L.Download);
export const FileIcon = icon(L.File);
export const Reveal = icon(L.FolderSearch);
export const Search = icon(L.Search);
export const Arrow = icon(L.ArrowUpRight);
export const Command = icon(L.Command);
export const Dots = icon(L.Ellipsis);
export const StarIcon = icon(L.Star);
export const Play = icon(L.Play, filled);
export const Pause = icon(L.Pause, filled);
export const SkipBack = icon(L.SkipBack, filled);
export const SkipForward = icon(L.SkipForward, filled);
export const Speaker = icon(L.Volume2);
export const ScreenShareIcon = icon(L.ScreenShare);
export const SpeakerOff = icon(L.VolumeX);
export const PictureInPicture = icon(L.PictureInPicture2);
// Isolation levels: shared, separate, private.
export const SharedIcon = icon(L.Blend);
export const SeparateIcon = icon(L.SquareSplitHorizontal);
export const PrivateIcon = icon(L.EyeOff);
// Address row: site controls, link, connection problem.
export const SiteIcon = icon(L.SlidersHorizontal);
export const LinkIcon = icon(L.Link);
export const LockAlert = icon(L.ShieldAlert);
// "+" menu: new space, split, capture, new tab, smart folder.
export const SpacePlus = icon(L.CopyPlus);
export const SplitIcon = icon(L.Columns2);
export const ShareIcon = icon(L.Share);
export const SettingsIcon = icon(L.Settings2);
export const PaletteIcon = icon(L.Palette);
export const CookieIcon = icon(L.Cookie);
/** Extensions: a square puzzle piece, a hollow at its left and knobs at its top and right. Drawn here, as Lucide's own piece stands tilted. */
export const PuzzleIcon = icon(
  L.createLucideIcon("PuzzlePiece", [
    ["path", { d: "M2.75 7A1.75 1.75 0 0 1 4.5 5.25H8.25V4.5a2.25 2.25 0 0 1 4.5 0v.75h3.75A1.75 1.75 0 0 1 18.25 7v3.75H19a2.25 2.25 0 0 1 0 4.5h-.75V19a1.75 1.75 0 0 1-1.75 1.75h-12A1.75 1.75 0 0 1 2.75 19v-3.75h.75a2.25 2.25 0 0 0 0-4.5h-.75z", key: "piece" }],
  ]),
);
export const DevicesIcon = icon(L.MonitorSmartphone);
export const PhoneIcon = icon(L.Smartphone);
export const PrivacyIcon = icon(L.ShieldCheck);
export const AdblockIcon = icon(L.ShieldBan);
export const VideoIcon = icon(L.MonitorPlay);
export const InfoIcon = icon(L.Info);
export const GlobeIcon = icon(L.Globe);
export const NotesIcon = icon(L.ScrollText);
export const BugIcon = icon(L.Bug);
export const CodeIcon = icon(L.SquareCode);
export const BracesIcon = icon(L.Braces);
// The developer bar (DevBar.tsx).
export const PickerIcon = icon(L.SquareMousePointer);
export const ConsoleIcon = icon(L.SquareTerminal);
export const RequestsIcon = icon(L.ArrowDownUp);
export const EmulateIcon = icon(L.Contrast);
/** Clear a local page's site data and load it again. */
export const ClearDataIcon = icon(L.Eraser);
export const TimezoneIcon = icon(L.Globe);
export const ResponsiveIcon = icon(L.TabletSmartphone);
export const CaptureSetIcon = icon(L.Images);
export const RecordIcon = icon(L.Video);
export const StopIcon = icon(L.Square);
export const CaptureIcon = icon(L.Focus);
export const TabPlus = icon(L.SquarePlus);
export const SmartFolderIcon = icon(L.FolderSync);
// Smart folders: refresh, problem, open elsewhere, account key.
export const RefreshIcon = icon(L.RefreshCw);
export const WarningIcon = icon(L.TriangleAlert);
export const ExternalIcon = icon(L.ExternalLink);
export const KeyIcon = icon(L.KeyRound);
// Smart folder items: put away until later, and bring back.
export const SnoozeIcon = icon(L.AlarmClock);
export const WakeIcon = icon(L.AlarmClockOff);
// What a site asks for in a permission prompt (Notifications.tsx).
export const BellIcon = icon(L.Bell);
export const CameraIcon = icon(L.Camera);
export const CameraMoveIcon = icon(L.Move3d);
export const MicIcon = icon(L.Mic);
export const LocationIcon = icon(L.MapPin);
export const ClipboardIcon = icon(L.Clipboard);
export const MidiIcon = icon(L.Piano);
export const FontIcon = icon(L.Type);
export const IdleIcon = icon(L.Hourglass);
export const WindowsIcon = icon(L.AppWindow);
export const NetworkIcon = icon(L.Network);
export const SensorIcon = icon(L.Compass);
export const KeyboardIcon = icon(L.Keyboard);
export const PointerIcon = icon(L.MousePointer2);
export const QuestionIcon = icon(L.ShieldQuestionMark);

export const FolderIcon = ({ open, ...p }: LucideProps & { open?: boolean }) => {
  const Folder = open ? L.FolderOpen : L.Folder;
  return <Folder size={16} strokeWidth={1.75} {...p} />;
};
