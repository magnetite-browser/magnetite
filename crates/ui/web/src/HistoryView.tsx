import { useEffect, useState, type ReactNode } from "react";
import { ContextMenu, type MenuItem } from "./ContextMenu";
import { Favicon } from "./Favicon";
import { Back, ChevronDown, Close } from "./Icons";
import { hostOf, profileName, send, type Id, type Snapshot, type Visit } from "./bridge";
import { groupByDay } from "./groupByDay";
import { language, t } from "./i18n";
import { profileColor } from "./Rows";

/**
 * The history of profile `profile` in place of the sidebar: the current
 * space's, or one picked (`picked`) in this view or in Settings → Profiles.
 * Visits by day, newest first. `count` is the number of its visits in the
 * app's state: the list is asked for again when it changes (a page visited,
 * a visit removed). Mounted per profile (`key`): another profile shown
 * starts a new view, without the last one's list or armed "Clear". `badge`
 * names the profile beside the title; with more than one of the lasting
 * `profiles` it is a button whose menu shows another one's (`onPick`). A
 * private profile has no history. A click opens the page as a new tab in
 * the current space (⌘-click: in the background).
 */
export function HistoryView({ count, profile, picked, badge, profiles, onPick, privateProfile, onClose }: { count: number; profile: Id; picked: boolean; badge?: ReactNode; profiles: Snapshot["profiles"]; onPick: (profile: Id) => void; privateProfile: boolean; onClose: () => void }) {
  const [query, setQuery] = useState("");
  const [items, setItems] = useState<Visit[] | null>(null);
  // "Clear" asks for a second click before the profile's visits go.
  const [confirming, setConfirming] = useState(false);
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  useEffect(() => {
    let cancelled = false;
    const timer = setTimeout(() => {
      // Without a pick the app answers for the profile in front, as the view follows it.
      send({ cmd: "history", query, profile: picked ? profile : undefined }).then((r) => {
        if (!cancelled) setItems(r.items ?? []);
      });
    }, query ? 120 : 0);
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [query, count, picked, profile]);
  /** The menu of the lasting profiles under the badge: a pick shows that one's history. */
  const pickProfile = (button: HTMLElement) => {
    const at = button.getBoundingClientRect();
    const items: MenuItem[] = profiles.map((p) => ({
      label: profileName(p),
      // A plain profile gets the empty ring, as in Settings, so the names line up.
      dot: profileColor(profiles, p.id) ?? "",
      selected: p.id === profile,
      onClick: () => onPick(p.id),
    }));
    setMenu({ x: at.left, y: at.bottom + 4, items });
  };

  const groups = groupByDay(items ?? [], (it) => it.visited_at);
  // A chosen profile's visit opens in that profile, so a favorite's page keeps its logins.
  const open = (url: string, background: boolean) => send({ cmd: "new_tab", url, background, profile: picked ? profile : undefined });
  /** Forget one visit; the list follows without asking again. */
  const remove = (id: string) =>
    send({ cmd: "remove_history", id }).then(() => setItems((list) => list?.filter((it) => it.id !== id) ?? null));
  const clear = () => {
    if (!confirming) return setConfirming(true);
    setConfirming(false);
    // The profile shown, not the one in front: a space switch on its way
    // here cannot clear another profile.
    send({ cmd: "clear_history", profile }).then(() => setItems([]));
  };

  return (
    <div className="flex flex-col h-full">
      <div className="titlebar-drag h-[38px] shrink-0" />
      <div className="flex h-9 shrink-0 items-center gap-1 px-2">
        <button className="ib no-drag" onClick={onClose} title={t("common.back")}><Back /></button>
        <div className="flex min-w-0 flex-1 items-center gap-2">
          <span className="font-semibold">{t("library.history.title")}</span>
          {badge && profiles.length > 1 ? (
            <button className="history-profile no-drag" title={t("library.history.pick_profile")} aria-label={t("library.history.pick_profile")} aria-haspopup="menu" onClick={(e) => pickProfile(e.currentTarget)}>
              {badge}
              <ChevronDown width={12} height={12} />
            </button>
          ) : (
            badge
          )}
        </div>
        {count > 0 && (
          <button className="btn sm no-drag" onClick={clear} onBlur={() => setConfirming(false)}>
            {confirming ? t("library.history.clear_confirm") : t("library.history.clear")}
          </button>
        )}
      </div>
      <div className="shrink-0 px-2 pb-1 no-drag">
        <input className="field" placeholder={t("library.history.search")} value={query} onChange={(e) => setQuery(e.target.value)} autoFocus aria-label={t("library.history.search")} />
      </div>
      <div className="scroll flex-1 min-h-0 px-2 pb-3 no-drag">
        {groups.map(([day, list]) => (
          <div key={day}>
            <div className="section"><span>{day}</span></div>
            {list.map((it) => (
              <div
                key={it.id}
                className="row w-full"
                role="button"
                tabIndex={0}
                onClick={(e) => open(it.url, e.metaKey)}
                onKeyDown={(e) => e.key === "Enter" && e.target === e.currentTarget && open(it.url, e.metaKey)}
                title={it.url}
              >
                <Favicon url={it.url} />
                <span className="title text-left">{it.title || hostOf(it.url)}</span>
                <span className="meta shrink-0">{new Date(it.visited_at * 1000).toLocaleTimeString(language, { hour: "2-digit", minute: "2-digit" })}</span>
                <button
                  className="close"
                  title={t("library.history.remove")}
                  aria-label={t("library.history.remove")}
                  onClick={(e) => {
                    e.stopPropagation();
                    remove(it.id);
                  }}
                >
                  <Close width={14} height={14} />
                </button>
              </div>
            ))}
          </div>
        ))}
        {items && items.length === 0 && <div className="px-2 py-6 text-[var(--muted)]">{query ? t("library.history.no_match") : privateProfile ? t("library.history.private") : t("library.history.empty")}</div>}
      </div>
      {menu && <ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => setMenu(null)} takeFocus />}
    </div>
  );
}
