// Settings → Spaces: every space in the order of the sidebar, to add, name
// and sort, and a page per space with all that is the space's own (name,
// icon, look, profile, when its Today tabs are archived, what stays on
// this device, keys). Settings →
// Profiles: the profiles, each with the spaces and the favorites that share
// its logins. Settings → Favorites: the favorites.
import { useEffect, useLayoutEffect, useState, useRef } from "react";
import { Favicon } from "../Favicon";
import { iconUrl, storeIcon } from "../backgrounds";
import { Glyph, GLYPH_NAMES, glyphFor, SpaceIcon } from "../Glyphs";
import { Forward, MaskIcon, Trash } from "../Icons";
import { accentCss, hostOf, profileName, send } from "../bridge";
import { useArmed } from "../dismiss";
import { t } from "../i18n";
import { rich } from "../textMarkup";
import { ColourSwatches, OwnImage, SpaceLookFields } from "./AppearanceSection";
import { PickList, type PickOption } from "./PickList";
import { Field, Group, Switch } from "./fields";
import { keysLabel } from "./shortcutKeys";
import { ARCHIVE_AFTER, archiveAfterLabel } from "./tabTimes";
import { useSorting } from "./sorting";
import type { Info, SettingsPatch } from "./types";

type Space = Info["spaces"][number];
type Profile = Info["profiles"][number];

/** Choices of a profile list that are no profile: make one. */
const NEW = "\u0000new";
const PRIVATE = "\u0000private";

/**
 * The name a new profile for `name` gets: a new profile is named after
 * what it is for, with a number when that name is taken, so choosing
 * "A new profile" twice makes two to tell apart.
 */
function freshProfileName(info: Info, name: string) {
  const taken = new Set(info.profiles.filter((p) => !p.ephemeral && !p.isolated).map((p) => profileName(p)));
  let fresh = name;
  for (let n = 2; taken.has(fresh); n++) fresh = `${name} ${n}`;
  return fresh;
}

/** The name of a space inside a sentence, in the space's colour. */
export function SpaceName({ space }: { space: Space }) {
  return <span className="font-medium" style={{ color: accentCss(space.accent ?? undefined) }}>{space.title}</span>;
}

/**
 * The spaces as choices, each with its icon and its colour. Where they use
 * more than one profile, each names its own, as in the sidebar's "Move to
 * space": two spaces may share a name.
 */
export function spaceOptions(spaces: Space[], profiles: Profile[]): PickOption[] {
  const several = new Set(spaces.map((sp) => sp.profile_id)).size > 1;
  return spaces.map((sp) => ({
    value: sp.id,
    label: sp.title,
    hint: several ? (profileName(profiles.find((p) => p.id === sp.profile_id)) ?? t("spaces.profile_name.gone")) : undefined,
    icon: <SpaceIcon space={sp} size={12} />,
    color: accentCss(sp.accent ?? undefined),
  }));
}

/**
 * Deleting from a row of a list: a bin, as small as the arrow beside it, so
 * a long list is not a column of "Delete". A first click arms it (`onClick`
 * calls `arm`): it grows to the left into "Delete" over the row's hint, so
 * nothing in the row moves and the bin, where the second click goes, stays
 * under the pointer. The second click of a double-click does not count:
 * deleting takes two clicks on purpose. Esc or leaving the button disarms
 * it (`onDisarm`). `about` says what deleting does, `confirm` is what the
 * armed button is to a screen reader. `blocked`: why `name` cannot be
 * deleted. The bin is greyed out then but keeps its place in the Tab order,
 * and a click or a key press on it says why (`onBlocked`): a tooltip alone
 * is out of reach for the keyboard. `describedBy`: the id of a text that
 * says more about the row (a favorite's profile).
 */
function RowDelete({ name, about, confirm, armed, blocked, onBlocked, describedBy, onClick, onDisarm }: { name: string; about: string; confirm: string; armed: boolean; blocked?: string; onBlocked?: (why: string) => void; describedBy?: string; onClick: () => void; onDisarm: () => void }) {
  return (
    <span className="set-row-delete">
      <button
        aria-disabled={blocked ? true : undefined}
        aria-label={armed ? `${confirm}: ${name}` : t("spaces.delete_named", { name })}
        aria-describedby={describedBy}
        data-armed={armed || undefined}
        title={blocked ?? about}
        onClick={(e) => {
          if (e.detail > 1) return;
          if (blocked) onBlocked?.(t("spaces.not_deleted", { name, reason: blocked }));
          else onClick();
        }}
        onKeyDown={(e) => armed && e.key === "Escape" && onDisarm()}
        onBlur={() => armed && onDisarm()}
      >
        <span className="set-row-delete-word" aria-hidden="true">{t("common.delete")}</span>
        <Trash width={15} height={15} />
      </button>
    </span>
  );
}

/**
 * A profile as a choice: its name and, beside it, the spaces that use it.
 * A profile named after its only space says nothing twice.
 */
function profileOption(info: Info, p: Profile): PickOption {
  const name = profileName(p);
  const spaces = info.spaces.filter((s) => s.profile_id === p.id).map((s) => s.title);
  return { value: p.id, label: name, hint: spaces.length === 1 && spaces[0] === name ? undefined : spaces.join(", ") };
}

/**
 * The choices of a profile list for a space or a favorite (`item`): the
 * lasting profiles by id, each with the spaces that use it, then `NEW` (one
 * named `fresh`, else after the space or the site) and, for a favorite,
 * `PRIVATE`. A space is never private: private browsing is the private
 * space's.
 */
function profileOptions(info: Info, item: "space" | "favorite", fresh?: string): PickOption[] {
  return [
    ...info.profiles.filter((p) => !p.ephemeral && !p.isolated).map((p) => profileOption(info, p)),
    { value: NEW, label: t("spaces.profile_choice.new"), hint: fresh ? t("spaces.profile_choice.new_named", { name: fresh }) : item === "favorite" ? t("spaces.profile_choice.new_after_site") : t("spaces.profile_choice.new_after_space"), apart: true },
    ...(item === "favorite" ? [{ value: PRIVATE, label: t("spaces.profile_choice.private"), hint: t("spaces.profile_choice.private_hint") }] : []),
  ];
}

/**
 * The profile a space or a favorite (`item`) runs in, to change: the main
 * one, a profile of its own or one shared with others, or for a favorite a
 * private one that is forgotten when Magnetite quits. `assign` gets the id
 * of the profile chosen.
 */
function ProfileChoice({ info, item, current, name, assign, label, width }: { info: Info; item: "space" | "favorite"; current: string; name: string; assign: (profile: string) => Promise<unknown>; label: string; width?: number }) {
  const now = info.profiles.find((p) => p.id === current);
  const fresh = freshProfileName(info, name);
  // A new profile is being made and given: no other choice until then,
  // which the new one would otherwise replace when it arrives.
  const [creating, setCreating] = useState(false);
  const create = async (ephemeral: boolean) => {
    setCreating(true);
    try {
      const r = await send({ cmd: "new_profile", name: ephemeral ? t("spaces.profile_name.private", { name }) : fresh, ephemeral });
      if (r.id) await assign(r.id);
    } finally {
      setCreating(false);
    }
  };
  return (
    <PickList
      options={profileOptions(info, item, fresh)}
      chosen={[now?.ephemeral ? PRIVATE : current]}
      label={label}
      width={width}
      align="right"
      disabled={creating}
      onChoose={([to]) => {
        if (to === NEW) void create(false);
        else if (to === PRIVATE) void (now?.ephemeral ? undefined : create(true));
        else if (to) void assign(to);
      }}
    />
  );
}

/**
 * One of `profiles` to choose, for a section that is about one profile:
 * each with the spaces that use it.
 */
export function ProfilePick({ info, profiles, value, onChoose }: { info: Info; profiles: Profile[]; value: string | undefined; onChoose: (profile: string) => void }) {
  return <PickList options={profiles.map((p) => profileOption(info, p))} chosen={value ? [value] : []} label={t("spaces.profile_label")} width={220} align="right" onChoose={([to]) => to && onChoose(to)} />;
}

/** The choice "follow Settings" of a space's auto-archive time: no time is 0 hours. */
const SAME_AS_SETTINGS = 0;

/** All of one space. */
function SpacePage({ info, space, update, reload, open }: { info: Info; space: Space; update: (patch: SettingsPatch) => void; reload: () => Promise<unknown>; open: (section: string, item?: string) => void }) {
  const [name, setName] = useState(space.title);
  useEffect(() => setName(space.title), [space.title]);
  const [icons, setIcons] = useState(false);
  const { armed, arm } = useArmed(4000);
  const rename = () => {
    const title = name.trim();
    if (!title) return setName(space.title);
    if (title !== space.title) void send({ cmd: "rename_space", id: space.id, title }).then(reload);
  };
  const sharing = info.spaces.filter((s) => s.id !== space.id && s.profile_id === space.profile_id).map((s) => s.title);
  const rules = info.settings.link_rules.filter((r) => r.space === space.id);
  const current = space.id === info.active_space;
  const archiveOptions: PickOption<number>[] = [
    { value: SAME_AS_SETTINGS, label: t("spaces.page.tidying.same", { time: archiveAfterLabel(info.settings.auto_archive_hours) }) },
    ...ARCHIVE_AFTER.map((a, i) => ({ value: a.hours, label: a.label, apart: i === 0 })),
  ];
  // The own picture shown in place of the glyph, and the glyph marked while there is none.
  const ownIcon = space.icon_image ? iconUrl(space.icon_image) : null;
  const glyph = ownIcon == null ? glyphFor(space.icon) : null;
  return (
    <>
      <Group title={t("spaces.page.name_icon.title")}>
        <Field side label={t("spaces.page.name_icon.name")}>
          <input className="field" style={{ width: 240 }} value={name} maxLength={80} aria-label={t("spaces.page.name_icon.name_label")} onChange={(e) => setName(e.target.value)} onBlur={rename} onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()} />
        </Field>
        <Field side label={t("spaces.page.name_icon.icon")} hint={t("spaces.page.name_icon.icon_hint")}>
          <button className="btn inline-flex items-center gap-2" aria-expanded={icons} onClick={() => setIcons(!icons)}>
            <span style={{ color: accentCss(space.accent ?? undefined) }}><SpaceIcon space={space} size={15} /></span>
            {icons ? t("common.done") : t("common.change")}
          </button>
        </Field>
        {icons && (
          <div className="set-row set-glyphs" role="group" aria-label={t("spaces.page.name_icon.icons")}>
            {/* A glyph takes the place of the own picture (`rename_space`). */}
            {GLYPH_NAMES.map((g) => (
              <button key={g} title={t(`sidebar.glyphs.${g}`)} aria-label={t(`sidebar.glyphs.${g}`)} aria-pressed={glyph === g} data-active={glyph === g || undefined} onClick={() => void send({ cmd: "rename_space", id: space.id, icon: g }).then(reload)}>
                <Glyph name={g} size={15} />
              </button>
            ))}
          </div>
        )}
        {icons && (
          <Field side label={t("spaces.page.name_icon.own_icon")} hint={t("spaces.page.name_icon.own_icon_hint")}>
            <OwnImage square preview={ownIcon} store={(file) => storeIcon(space.id, file)} reload={() => void reload()} />
          </Field>
        )}
      </Group>
      <Group title={t("spaces.page.look")}>
        <SpaceLookFields info={info} space={space} update={update} reload={() => void reload()} />
      </Group>
      <Group title={t("spaces.page.profile.title")} hint={t("spaces.page.profile.hint")}>
        <Field
          side
          label={t("spaces.page.profile.uses")}
          hint={sharing.length > 0 ? t("spaces.page.profile.shared", { spaces: sharing.join(", ") }) : t("spaces.page.profile.change")}
        >
          <ProfileChoice info={info} item="space" current={space.profile_id} name={space.title} label={t("spaces.profile_of", { name: space.title })} width={220} assign={(to) => send({ cmd: "set_space_profile", id: space.id, profile: to }).then(reload)} />
        </Field>
      </Group>
      <Group title={t("spaces.page.tidying.title")}>
        <Field side label={t("spaces.page.tidying.archive_after")} hint={space.auto_archive_hours == null ? rich("spaces.page.tidying.same_hint") : rich("spaces.page.tidying.own_hint")}>
          <PickList
            options={archiveOptions}
            chosen={[space.auto_archive_hours ?? SAME_AS_SETTINGS]}
            label={t("spaces.page.tidying.archive_after")}
            width={220}
            align="right"
            onChoose={([to]) => to !== undefined && void send({ cmd: "set_space_archive", id: space.id, hours: to === SAME_AS_SETTINGS ? null : to }).then(reload)}
          />
        </Field>
      </Group>
      <Group title={t("spaces.page.bookmarks.title")}>
        <Field side label={space.bookmarks === 0 ? t("spaces.page.bookmarks.none") : t("spaces.page.bookmarks.count", { count: space.bookmarks })} hint={t("spaces.page.bookmarks.hint")}>
          <button className="btn" onClick={() => open("bookmarks", space.id)}>{t("spaces.page.bookmarks.open")}</button>
        </Field>
      </Group>
      <Group title={t("spaces.page.device.title")}>
        <label className="set-row flex cursor-default items-start gap-4" data-search-row>
          <span className="min-w-0 flex-1" data-search-name>
            <span className="set-label block">{t("spaces.page.device.only")}</span>
            <span className="set-hint block">{t("spaces.page.device.only_hint")}</span>
          </span>
          <Switch label={t("spaces.page.device.only_switch", { name: space.title })} checked={!space.synced} onChange={(only) => void send({ cmd: "set_space_synced", id: space.id, synced: !only }).then(reload)} />
        </label>
        <Field side label={t("spaces.page.device.keys")} hint={space.keys ? t("spaces.page.device.keys_set", { keys: keysLabel(space.keys) }) : t("spaces.page.device.keys_none")}>
          <button className="btn" onClick={() => open("shortcuts")}>{t("spaces.page.device.keys_change")}</button>
        </Field>
        <Field side label={t("spaces.page.device.links")} hint={rules.length > 0 ? t("spaces.page.device.links_set", { sites: rules.map((r) => r.site).join(", ") }) : t("spaces.page.device.links_none")}>
          <button className="btn" onClick={() => open("links")}>{t("spaces.page.device.links_change")}</button>
        </Field>
      </Group>
      <Group>
        <Field side label={t("spaces.page.delete.label")} hint={info.spaces.length < 2 ? t("spaces.page.delete.last") : t("spaces.page.delete.hint")}>
          <button className="btn" disabled={info.spaces.length < 2} data-danger={armed === space.id || undefined} onClick={() => arm(space.id, () => void send({ cmd: "delete_space", id: space.id }).then(reload).then(() => open("spaces")))}>
            {armed === space.id ? t("spaces.page.delete.confirm") : t("spaces.page.delete.button")}
          </button>
        </Field>
      </Group>
      {current && <p className="hint">{t("spaces.page.current")}</p>}
    </>
  );
}

/** The list of spaces. */
function SpaceList({ info, reload, open }: { info: Info; reload: () => Promise<unknown>; open: (section: string, item?: string) => void }) {
  const [name, setName] = useState("");
  const { armed, arm, disarm } = useArmed(4000);
  // Why a space was not deleted, by its name.
  const [note, setNote] = useState<string>();
  const kept = info.profiles.filter((p) => !p.ephemeral && !p.isolated);
  // The profile the new space gets; it stays chosen for the next one. One
  // that is gone since falls back to the main profile.
  const [spaceProfile, setSpaceProfile] = useState<string>();
  const known = (to: string) => to === NEW || kept.some((p) => p.id === to);
  const chosen = spaceProfile && known(spaceProfile) ? spaceProfile : (kept.find((p) => p.is_default)?.id ?? "");
  const add = () => {
    const title = name.trim();
    if (!title) return;
    setName("");
    const profile = chosen === NEW ? { new: freshProfileName(info, title) } : { id: chosen };
    void send({ cmd: "new_space", title, stay: true, profile }).then(reload);
  };
  const move = (id: string, index: number) => send({ cmd: "move_space", id, index }).then(reload);
  // Dragging a row sorts as well: the line shows where it would land.
  /** Where the dragged space ends up when dropped on the row of `target`, or null when it would not move. */
  const landing = (dragged: string, target: string, below: boolean) => {
    const from = info.spaces.findIndex((sp) => sp.id === dragged);
    const i = info.spaces.findIndex((sp) => sp.id === target);
    if (from < 0 || i < 0) return null;
    let to = below ? i + 1 : i;
    if (from < to) to -= 1;
    return to === from ? null : to;
  };
  const sorting = useSorting(landing, move);
  return (
      <Group title={t("spaces.list.title")} hint={t("spaces.list.hint")} help={t("spaces.list.hint_help")}>
        {info.spaces.map((sp, i) => {
          const profile = info.profiles.find((p) => p.id === sp.profile_id);
          return (
          <div
            key={sp.id}
            className="set-row set-space"
            data-search-row
            data-sortable={info.spaces.length > 1 || undefined}
            {...sorting.row(sp.id)}
            {...sorting.handle(sp.id, info.spaces.length > 1)}
          >
            {/* The whole row is dragged by; the handle shows that, and takes the keys. */}
            <span
              className="set-grip"
              role="button"
              tabIndex={info.spaces.length > 1 ? 0 : -1}
              aria-disabled={info.spaces.length < 2 || undefined}
              title={t("spaces.sort.title")}
              aria-label={t("spaces.sort.space", { name: sp.title, position: i + 1, total: info.spaces.length })}
              onKeyDown={(e) => {
                const to = e.key === "ArrowUp" ? i - 1 : e.key === "ArrowDown" ? i + 1 : -1;
                if (to < 0 || to >= info.spaces.length) return;
                e.preventDefault();
                void move(sp.id, to);
              }}
            >
              <Grip />
            </span>
            <span className="set-space-icon" style={{ color: accentCss(sp.accent ?? undefined) }}><SpaceIcon space={sp} size={16} /></span>
            <span className="sr-only" data-search-name>{sp.title}</span>
            <input
              key={sp.title}
              className="field set-space-name"
              defaultValue={sp.title}
              maxLength={80}
              aria-label={t("spaces.list.name_label", { name: sp.title })}
              onBlur={(e) => {
                const to = e.target.value.trim();
                if (!to) e.target.value = sp.title;
                else if (to !== sp.title) void send({ cmd: "rename_space", id: sp.id, title: to }).then(reload);
              }}
              onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
            />
            {/* The rest of the row opens the space's page; the keyboard has the arrow for that. */}
            <button className="set-space-open" tabIndex={-1} aria-hidden="true" onClick={() => open("spaces", sp.id)} title={t("spaces.everything_about", { name: sp.title })}>
              <span className="set-hint block truncate" style={{ marginTop: 0 }}>
                {profileName(profile) ?? t("spaces.profile_name.gone")}
                {!sp.synced && ` · ${t("spaces.list.only_device")}`}
                {sp.keys && ` · ${keysLabel(sp.keys)}`}
                {sp.id === info.active_space && ` · ${t("spaces.list.current")}`}
              </span>
            </button>
            <RowDelete
              name={sp.title}
              about={t("spaces.page.delete.hint")}
              confirm={t("spaces.page.delete.confirm")}
              armed={armed === sp.id}
              blocked={info.spaces.length < 2 ? t("spaces.page.delete.last") : undefined}
              onBlocked={setNote}
              onClick={() => { setNote(undefined); arm(sp.id, () => void send({ cmd: "delete_space", id: sp.id }).then(reload)); }}
              onDisarm={disarm}
            />
            <button className="set-space-go" onClick={() => open("spaces", sp.id)} title={t("spaces.everything_about", { name: sp.title })} aria-label={t("spaces.everything_about", { name: sp.title })}>
              <Forward width={15} height={15} />
            </button>
          </div>
          );
        })}
        {note && <p className="set-row set-hint" role="alert" style={{ marginTop: 0 }}>{note}</p>}
        <Field label={t("spaces.list.new.label")} hint={t("spaces.list.new.hint")} help={t("spaces.list.new.hint_help")}>
          <div className="set-new">
            {/* The name gives way to the profile, which shows its choice whole. */}
            <input className="field max-w-[280px] flex-[1_1_160px]" value={name} placeholder={t("spaces.list.new.name")} maxLength={80} aria-label={t("spaces.list.new.name_label")} onChange={(e) => setName(e.target.value)} onKeyDown={(e) => e.key === "Enter" && add()} />
            <PickList options={profileOptions(info, "space")} chosen={[chosen]} label={t("spaces.list.new.profile_label")} width={190} onChoose={([to]) => to && setSpaceProfile(to)} />
            <button className="btn" disabled={!name.trim()} onClick={add}>{t("spaces.list.new.add")}</button>
          </div>
        </Field>
      </Group>
  );
}

/**
 * Settings → Profiles: the lasting profiles as a list like that of the
 * spaces, to sort, name and add, and a page per profile with all that is
 * its own (`item` names it; without one, or once it is gone, the list).
 */
export function ProfilesSection({ info, reload, item, open }: { info: Info; reload: () => Promise<unknown>; item?: string; open: (section: string, item?: string) => void }) {
  const profile = item ? info.profiles.find((p) => p.id === item && !p.ephemeral && !p.isolated) : undefined;
  return profile ? <ProfilePage key={profile.id} info={info} profile={profile} reload={reload} open={open} /> : <ProfileList info={info} reload={reload} open={open} />;
}

/** The spaces and the favorites that use profile `id`. A favorite without a profile of its own is in the main one. */
function usesOf(info: Info, id: string) {
  const main = info.profiles.find((p) => p.is_default)?.id;
  return { spaces: info.spaces.filter((s) => s.profile_id === id), favorites: info.favorites.filter((f) => (f.profile_id ?? main) === id) };
}

/** The colour of profile `p` as a dot; the plain one is an empty ring. */
function ProfileDot({ profile: p }: { profile: Profile }) {
  return <span className="set-profile-dot" data-plain={!p.color || undefined} style={p.color ? { background: accentCss(p.color) } : undefined} />;
}

/** Everything about one profile: its name, its colour, what uses it, and its deletion. */
function ProfilePage({ info, profile: p, reload, open }: { info: Info; profile: Profile; reload: () => Promise<unknown>; open: (section: string, item?: string) => void }) {
  const { armed, arm } = useArmed(4000);
  // Why the profile could not be deleted (it is in use since the page was drawn).
  const [undeleted, setUndeleted] = useState<string>();
  const { spaces, favorites } = usesOf(info, p.id);
  const used = spaces.length > 0 || favorites.length > 0;
  const setColour = (color: Profile["color"] | null) => void send({ cmd: "set_profile_color", id: p.id, color: color ?? null }).then(reload);
  return (
    <>
      <Group title={t("spaces.profiles.page.name_colour")}>
        <Field side label={t("spaces.profiles.page.name")} hint={p.is_default ? t("spaces.profiles.page.name_main_hint") : undefined}>
          {p.is_default ? (
            <span className="set-label">{profileName(p)}</span>
          ) : (
            <input
              key={p.name}
              className="field"
              style={{ width: 220 }}
              defaultValue={p.name}
              aria-label={t("spaces.profiles.name_label")}
              onBlur={(e) => {
                const to = e.target.value.trim();
                if (!to) e.target.value = p.name;
                else if (to !== p.name) void send({ cmd: "rename_profile", id: p.id, name: to }).then(reload);
              }}
              onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
            />
          )}
        </Field>
        <Field label={t("spaces.profiles.page.colour")} hint={p.is_default ? t("spaces.profiles.page.colour_main_hint") : t("spaces.profiles.page.colour_hint")} help={t("spaces.profiles.page.colour_hint_help")}>
          <div className="flex min-h-8 items-center" role="group" aria-label={t("spaces.profiles.colour_label", { name: profileName(p) })}>
            <ColourSwatches value={p.color} onPick={setColour} onNone={p.is_default ? () => setColour(null) : undefined} />
          </div>
        </Field>
      </Group>
      <Group title={t("spaces.profiles.page.used_by")} help={t("spaces.profiles.page.used_by_help")}>
        <Field label={t("spaces.profiles.used_by_spaces")}>
          {spaces.length > 0 ? (
            <div className="set-profile-uses">
              {spaces.map((sp) => (
                <button key={sp.id} className="set-profile-use" title={t("spaces.everything_about", { name: sp.title })} onClick={() => open("spaces", sp.id)}>
                  <span style={{ color: accentCss(sp.accent ?? undefined) }}><SpaceIcon space={sp} size={14} /></span>
                  <span className="truncate">{sp.title}</span>
                </button>
              ))}
            </div>
          ) : (
            <span className="set-hint" style={{ marginTop: 0 }}>{t("common.none")}</span>
          )}
        </Field>
        <Field label={t("spaces.profiles.used_by_favorites")}>
          {favorites.length > 0 ? (
            <div className="set-profile-uses">
              {favorites.map((f) => (
                <button key={f.id} className="set-profile-use" title={t("spaces.everything_about", { name: favoriteName(f) })} onClick={() => open("favorites", f.id)}>
                  <Favicon url={f.url} />
                  <span className="truncate">{favoriteName(f)}</span>
                </button>
              ))}
            </div>
          ) : (
            <span className="set-hint" style={{ marginTop: 0 }}>{t("common.none")}</span>
          )}
        </Field>
      </Group>
      <Group>
        <Field side label={t("spaces.profiles.page.history")} hint={t("spaces.profiles.page.history_hint")}>
          <button className="btn" onClick={() => void send({ cmd: "show_history", profile: p.id })}>{t("spaces.profiles.page.show_history")}</button>
        </Field>
      </Group>
      {!p.is_default && (
        <Group>
          <Field side label={t("spaces.profiles.page.delete")} hint={used ? t("spaces.profiles.page.delete_used") : t("spaces.profiles.delete_title")} help={t("spaces.profiles.page.delete_help")}>
            <button
              className="btn"
              disabled={used}
              data-danger={armed === p.id || undefined}
              onClick={() => arm(p.id, () => void send({ cmd: "delete_profile", id: p.id }).then(() => reload().then(() => open("profiles")), (e: unknown) => setUndeleted(e instanceof Error ? e.message : String(e))))}
            >
              {armed === p.id ? t("spaces.profiles.delete_confirm") : t("common.delete")}
            </button>
            {undeleted && <p className="set-hint" role="alert" style={{ color: "var(--danger)" }}>{t("spaces.profiles.undeleted", { reason: undeleted })}</p>}
          </Field>
        </Group>
      )}
    </>
  );
}

/** The list of profiles. */
function ProfileList({ info, reload, open }: { info: Info; reload: () => Promise<unknown>; open: (section: string, item?: string) => void }) {
  const kept = info.profiles.filter((p) => !p.ephemeral && !p.isolated);
  const [profile, setProfile] = useState("");
  const { armed, arm, disarm } = useArmed(4000);
  // Why a profile was not deleted, by its name: something uses it, or the app refused (a window still runs in it).
  const [note, setNote] = useState<string>();
  const addProfile = () => {
    const name = profile.trim();
    if (!name) return;
    setProfile("");
    void send({ cmd: "new_profile", name, ephemeral: false }).then(reload);
  };
  const move = (id: string, index: number) => send({ cmd: "move_profile", id, index }).then(reload);
  // Dragging by the handle sorts: the other profiles make room where it would land.
  /** Where the dragged profile ends up when dropped on the row of `target`, or null when it would not move. */
  const landing = (dragged: string, target: string, below: boolean) => {
    const from = kept.findIndex((p) => p.id === dragged);
    const i = kept.findIndex((p) => p.id === target);
    if (from < 0 || i < 0) return null;
    let to = below ? i + 1 : i;
    if (from < to) to -= 1;
    return to === from ? null : to;
  };
  const sorting = useSorting(landing, move);
  return (
    <>
      <Group title={t("spaces.profiles.title")} hint={t("spaces.profiles.hint")} help={t("spaces.profiles.hint_help")}>
        {kept.map((p, i) => {
          const { spaces, favorites } = usesOf(info, p.id);
          const name = profileName(p);
          return (
            <div
              key={p.id}
              className="set-row set-space"
              data-search-row
              data-sortable={kept.length > 1 || undefined}
              {...sorting.row(p.id)}
              {...sorting.handle(p.id, kept.length > 1)}
            >
              {/* The whole row is dragged by; the handle shows that, and takes the keys. */}
              <span
                className="set-grip"
                role="button"
                tabIndex={kept.length > 1 ? 0 : -1}
                aria-disabled={kept.length < 2 || undefined}
                title={kept.length > 1 ? t("spaces.sort.title") : t("spaces.sort.profile_alone")}
                aria-label={t("spaces.sort.profile", { name, position: i + 1, total: kept.length })}
                onKeyDown={(e) => {
                  const to = e.key === "ArrowUp" ? i - 1 : e.key === "ArrowDown" ? i + 1 : -1;
                  if (to < 0 || to >= kept.length) return;
                  e.preventDefault();
                  void move(p.id, to);
                }}
              >
                <Grip />
              </span>
              <span className="set-space-icon"><ProfileDot profile={p} /></span>
              <span className="sr-only" data-search-name>{t("spaces.profiles.search_name", { name })}</span>
              {p.is_default ? (
                <span className="set-space-name set-label">{name}</span>
              ) : (
                <input
                  key={p.name}
                  className="field set-space-name"
                  defaultValue={p.name}
                  aria-label={t("spaces.profiles.name_label")}
                  onBlur={(e) => {
                    const to = e.target.value.trim();
                    if (!to) e.target.value = p.name;
                    else if (to !== p.name) void send({ cmd: "rename_profile", id: p.id, name: to }).then(reload);
                  }}
                  onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
                />
              )}
              {/* The rest of the row says what uses the profile and opens its page; the keyboard has the arrow for that. */}
              <button className="set-space-open" tabIndex={-1} aria-hidden="true" onClick={() => open("profiles", p.id)} title={t("spaces.everything_about", { name })}>
                <span className="set-hint block truncate" style={{ marginTop: 0 }}>
                  {t("spaces.profiles.spaces", { count: spaces.length })} · {t("spaces.profiles.favorites", { count: favorites.length })}
                  {!p.synced && ` · ${t("spaces.list.only_device")}`}
                </span>
              </button>
              {!p.is_default && (
                <RowDelete
                  name={name}
                  about={t("spaces.profiles.delete_title")}
                  confirm={t("spaces.profiles.delete_confirm")}
                  armed={armed === p.id}
                  blocked={spaces.length + favorites.length > 0 ? t("spaces.profiles.page.delete_used") : undefined}
                  onBlocked={setNote}
                  onClick={() => {
                    setNote(undefined);
                    arm(p.id, () => void send({ cmd: "delete_profile", id: p.id }).then(reload, (e: unknown) => setNote(t("spaces.not_deleted", { name, reason: t("spaces.profiles.undeleted", { reason: e instanceof Error ? e.message : String(e) }) }))));
                  }}
                  onDisarm={disarm}
                />
              )}
              <button className="set-space-go" onClick={() => open("profiles", p.id)} title={t("spaces.everything_about", { name })} aria-label={t("spaces.everything_about", { name })}>
                <Forward width={15} height={15} />
              </button>
            </div>
          );
        })}
        {note && <p className="set-row set-hint" role="alert" style={{ marginTop: 0 }}>{note}</p>}
        <Field label={t("spaces.profiles.new.label")} hint={t("spaces.profiles.new.hint")} help={t("spaces.profiles.new.hint_help")}>
          <div className="set-new">
            <input className="field max-w-[280px] flex-[1_1_160px]" placeholder={t("spaces.profiles.new.name")} aria-label={t("spaces.profiles.new.name_label")} value={profile} onChange={(e) => setProfile(e.target.value)} onKeyDown={(e) => e.key === "Enter" && addProfile()} />
            <button className="btn" disabled={!profile.trim()} onClick={addProfile}>{t("spaces.profiles.new.add")}</button>
          </div>
        </Field>
      </Group>
      <Group title={t("spaces.profiles.for_favorites.title")} hint={t("spaces.profiles.for_favorites.hint")} help={t("spaces.profiles.for_favorites.hint_help")}>
        <Field side label={t("spaces.profiles.for_favorites.label")} hint={t("spaces.profiles.for_favorites.label_hint")}>
          <button className="btn" onClick={() => open("favorites")}>{t("spaces.profiles.for_favorites.open")}</button>
        </Field>
      </Group>
    </>
  );
}

/** A favorite's address as its row shows it: without the "https://" every address has, and without the slash of a bare site. */
const shortAddress = (url: string) => url.replace(/^https:\/\//, "").replace(/^([^/?#]+)\/$/, "$1");

/** The six dots a row is dragged by. */
export function Grip() {
  return (
    <svg width="10" height="16" viewBox="0 0 10 16" fill="currentColor" aria-hidden="true">
      {[3, 8, 13].flatMap((y) => [2, 8].map((x) => <circle key={`${x}-${y}`} cx={x} cy={y} r="1.4" />))}
    </svg>
  );
}

type Favorite = Info["favorites"][number];

/** The name a favorite goes by: its own, else its site's. */
export const favoriteName = (f: Favorite) => f.title || hostOf(f.url);
/** The address it is a favorite of, not the page it happens to show. */
const addressOf = (f: Favorite) => f.home || f.url;

/**
 * Takes favorite `id` out of the favorites; its page is in the archive
 * afterwards, unless it ran in a private profile, which keeps no record.
 */
const removeFavorite = (id: string) => send({ cmd: "remove_favorite", id });

/** What removing favorite `f` does: archive it, or keep nothing of a private one. */
const removeTitle = (info: Info, f: Favorite) =>
  info.profiles.find((p) => p.id === f.profile_id)?.ephemeral ? t("spaces.favorites.remove_title_private") : t("spaces.favorites.remove_title");

/** All of one favorite: its name and address, where it shows, its profile, and its removal. */
function FavoritePage({ info, favorite: f, reload, open }: { info: Info; favorite: Favorite; reload: () => Promise<unknown>; open: (section: string, item?: string) => void }) {
  const { armed, arm } = useArmed(4000);
  const main = info.profiles.find((p) => p.is_default)?.id ?? "";
  const name = favoriteName(f);
  /** What the field holds becomes the favorite's address; nothing typed, or the same address, changes nothing. */
  const saveAddress = () => {
    const to = addressField.current?.value.trim();
    if (!to || to === addressOf(f)) return discard();
    // The answer is for what was sent: an address typed since stays as it is, not saved yet.
    const still = () => addressField.current?.value.trim() === to;
    send({ cmd: "set_favorite_address", id: f.id, url: to }).then(
      // The address as the app keeps it may be the one typed, spelled out: nothing is changed then.
      () => (setRefused(undefined), still() && setChanged(false)),
      (err: unknown) => still() && setRefused(err instanceof Error ? err.message : String(err)),
    ).then(reload).catch(() => undefined);
  };
  // The spaces just chosen, until their save is done and the page has read
  // the answer: two quick clicks both count, the second on top of the
  // first. Each choice has a number, so the answer to an older one does not
  // end a newer one.
  // Why the address typed was not taken (it is none of a website).
  const [refused, setRefused] = useState<string>();
  // The address field holds another address than the favorite's: not saved yet.
  const [changed, setChanged] = useState(false);
  const addressField = useRef<HTMLInputElement>(null);
  // The field follows the favorite's address, but for one typed and not saved.
  const address = addressOf(f);
  useLayoutEffect(() => {
    if (!changed && addressField.current) addressField.current.value = address;
    // Only a new address moves the field, not the end of a draft (Discard does that itself).
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [address]);
  /** The favorite's address back in its field, and what was typed forgotten. */
  const discard = () => {
    if (addressField.current) addressField.current.value = addressOf(f);
    setChanged(false);
    setRefused(undefined);
  };
  const [picked, setPicked] = useState<{ spaces: string[]; turn: number }>();
  const turns = useRef(0);
  const choose = (spaces: string[]) => {
    const turn = ++turns.current;
    setPicked({ spaces, turn });
    const done = () => setPicked((p) => (p?.turn === turn ? undefined : p));
    void send({ cmd: "set_favorite_spaces", id: f.id, spaces }).then(reload).then(done, done);
  };
  return (
    <>
      <Group title={t("spaces.favorites.page.name_address")}>
        <Field side label={t("spaces.favorites.page.name")} hint={t("spaces.favorites.page.name_hint")}>
          <input
            key={f.title}
            className="field"
            style={{ width: 240 }}
            defaultValue={f.title}
            placeholder={hostOf(addressOf(f))}
            aria-label={t("spaces.favorites.name_label", { name })}
            onBlur={(e) => {
              const to = e.target.value.trim();
              if (to !== f.title) void send({ cmd: "rename_tab", id: f.id, title: to }).then(reload);
            }}
            onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
          />
        </Field>
        <Field label={t("spaces.favorites.page.address")} hint={t("spaces.favorites.page.address_hint")}>
          {/* Whole, in a field as wide as the card. Saved on Enter or on leaving it; Esc puts the old one back. Once it is changed, the field's end has a button for each of the two. */}
          <span className="set-field-end" data-invalid={refused !== undefined || undefined}>
          <input
            ref={addressField}
            defaultValue={addressOf(f)}
            spellCheck={false}
            autoCapitalize="off"
            autoCorrect="off"
            aria-label={t("spaces.favorites.page.address_label", { name })}
            aria-invalid={refused !== undefined || undefined}
            onChange={(e) => setChanged(e.target.value.trim() !== addressOf(f))}
            onBlur={(e) => {
              // Leaving it for one of its two buttons leaves the rest to that button.
              if (e.relatedTarget && e.relatedTarget !== e.currentTarget && e.currentTarget.parentElement?.contains(e.relatedTarget)) return;
              saveAddress();
            }}
            onKeyDown={(e) => {
              if (e.key === "Enter") e.currentTarget.blur();
              if (e.key !== "Escape") return;
              // Esc here is for the field alone.
              e.stopPropagation();
              discard();
              e.currentTarget.blur();
            }}
          />
          {changed && <button className="btn sm ghost" title={t("spaces.favorites.page.address_discard_title")} onClick={discard}>{t("spaces.favorites.page.address_discard")}</button>}
          {changed && <button className="btn sm primary" title={t("spaces.favorites.page.address_save_title")} onClick={saveAddress}>{t("common.save")}</button>}
          </span>
          {refused && <p className="set-hint" role="alert" style={{ color: "var(--danger)" }}>{refused}</p>}
        </Field>
      </Group>
      <Group title={t("spaces.favorites.page.where")}>
        <Field side label={t("spaces.favorites.page.shows")} hint={t("spaces.favorites.page.shows_hint")}>
          <PickList several none={t("spaces.favorites.every_space")} options={spaceOptions(info.spaces, info.profiles)} chosen={picked?.spaces ?? f.only_in} label={t("spaces.favorites.shows_label", { name })} width={220} align="right" onChoose={choose} />
        </Field>
      </Group>
      <Group title={t("spaces.page.profile.title")}>
        <Field side label={t("spaces.page.profile.uses")} hint={t("spaces.favorites.page.profile_hint")}>
          <ProfileChoice info={info} item="favorite" current={f.profile_id ?? main} name={name} label={t("spaces.profile_of", { name })} width={220} assign={(to) => send({ cmd: "set_tab_profile", id: f.id, profile: to === main ? null : to }).then(reload)} />
        </Field>
      </Group>
      <Group title={t("spaces.page.device.title")}>
        <label className="set-row flex cursor-default items-start gap-4" data-search-row>
          <span className="min-w-0 flex-1" data-search-name>
            <span className="set-label block">{t("spaces.page.device.only")}</span>
            <span className="set-hint block">{f.sync === "profile" ? t("spaces.favorites.page.only_hint_profile") : f.sync === "private" ? t("spaces.favorites.page.only_hint_private") : t("spaces.favorites.page.only_hint")}</span>
          </span>
          <Switch
            label={t("spaces.page.device.only_switch", { name })}
            checked={f.sync !== "on"}
            disabled={f.sync === "profile" || f.sync === "private"}
            onChange={(only) => void send({ cmd: "set_favorite_synced", id: f.id, synced: !only }).then(reload)}
          />
        </label>
      </Group>
      <Group>
        <Field side label={t("spaces.favorites.page.remove")} hint={removeTitle(info, f)}>
          <button
            className="btn"
            data-danger={armed === f.id || undefined}
            onClick={() => arm(f.id, () => void removeFavorite(f.id).then(reload).then(() => open("favorites")))}
          >
            {armed === f.id ? t("spaces.favorites.remove_confirm") : t("common.delete")}
          </button>
        </Field>
      </Group>
    </>
  );
}

/**
 * Settings → Favorites: the favorites of all profiles as one list like that
 * of the spaces, in the order of the sidebar, each with its address and its
 * profile, to sort, name and add by address, and a page per favorite with all
 * that is its own (`item` names it; without one, or once it is gone, the
 * list).
 */
export function FavoritesSection({ info, reload, item, open }: { info: Info; reload: () => Promise<unknown>; item?: string; open: (section: string, item?: string) => void }) {
  const favorite = item ? info.favorites.find((f) => f.id === item) : undefined;
  return favorite ? <FavoritePage key={favorite.id} info={info} favorite={favorite} reload={reload} open={open} /> : <FavoriteList info={info} reload={reload} open={open} />;
}

/** The list of favorites. */
function FavoriteList({ info, reload, open }: { info: Info; reload: () => Promise<unknown>; open: (section: string, item?: string) => void }) {
  const { armed, arm, disarm } = useArmed(4000);
  const main = info.profiles.find((p) => p.is_default)?.id ?? "";
  const profileOf = (f: Favorite) => f.profile_id ?? main;
  // One list of all profiles, in the order of the sidebar: a favorite is sorted among them all.
  const list = info.favorites;
  const move = (id: string, index: number) => send({ cmd: "move_favorite", id, index }).then(reload);
  // Dragging a row sorts: the other rows make room where the favorite would land.
  /** Where the dragged favorite ends up in the list when dropped on `target`; null: nowhere new. */
  const landing = (dragged: string, targetId: string, below: boolean) => {
    const from = list.findIndex((f) => f.id === dragged);
    const target = list.findIndex((f) => f.id === targetId);
    if (from < 0 || target < 0) return null;
    let to = target + (below ? 1 : 0);
    if (from < to) to -= 1;
    return to === from ? null : to;
  };
  const sorting = useSorting(landing, move);
  // Each row names its profile once there is more than one to tell apart.
  const kept = info.profiles.filter((p) => !p.ephemeral && !p.isolated);
  const named = kept.length > 1 || list.some((f) => profileOf(f) !== main);
  const [url, setUrl] = useState("");
  // The name the new favorite gets; none: that of its site.
  const [title, setTitle] = useState("");
  const [failed, setFailed] = useState<string>();
  // The profile the new favorite gets; it stays chosen for the next one. One
  // that is gone since falls back to the main profile.
  const [newProfile, setNewProfile] = useState<string>();
  const chosen = newProfile && (newProfile === NEW || newProfile === PRIVATE || kept.some((p) => p.id === newProfile)) ? newProfile : main;
  const [adding, setAdding] = useState(false);
  const add = async () => {
    const address = url.trim();
    if (!address || adding) return;
    setFailed(undefined);
    setAdding(true);
    try {
      // The app makes the favorite and its profile in one step: an address
      // that is none makes no profile, and the favorite is never in the main
      // profile on its way to another. A new profile is named after the
      // site, as the app names the favorite.
      const site = address.replace(/^[a-z][a-z0-9+.-]*:\/\//i, "").split(/[/?#]/)[0]!.replace(/^www\./, "");
      const profile = chosen === PRIVATE ? "private" : chosen === NEW ? { new: freshProfileName(info, site) } : { id: chosen };
      const added = await send({ cmd: "add_favorite", url: address, profile, title: title.trim() || undefined });
      setUrl("");
      setTitle("");
      // A profile made for this favorite is not made again for the next.
      if (chosen === NEW) setNewProfile(added.profile);
    } catch (e) {
      setFailed(e instanceof Error ? e.message : String(e));
    } finally {
      // The form waits for the new profile to be on the list: until then
      // the choice would show the main profile, and the next favorite get it.
      await reload().catch(() => undefined);
      setAdding(false);
    }
  };
  return (
    <Group title={t("spaces.favorites.title")} hint={t("spaces.favorites.hint")} help={t("spaces.favorites.hint_help")}>
      {/* What the two columns of a row are, as the list of profiles heads its own. */}
      {info.favorites.length > 0 && (
        <div className="set-row set-fav-cols" aria-hidden="true">
          <span className="set-fav-cols-lead" />
          <span className="set-space-name">{t("spaces.favorites.columns.name")}</span>
          <span className="set-fav-address min-w-0 flex-1 truncate">{t("spaces.favorites.columns.address")}</span>
          {named && <span className="set-fav-profile">{t("spaces.favorites.columns.profile")}</span>}
          {/* As wide as what ends a row, so the heads stand over their columns. */}
          <span className="set-row-delete" />
          <span className="set-space-go invisible" />
        </div>
      )}
      {list.map((f, place) => {
        const name = favoriteName(f);
        const address = addressOf(f);
        const only = f.only_in.map((id) => info.spaces.find((sp) => sp.id === id)?.title).filter(Boolean);
        const profile = info.profiles.find((p) => p.id === profileOf(f));
        // A private profile is named after its favorite, which the row shows already: it says "Private", as its choice does.
        const profileLabel = profile?.ephemeral ? t("spaces.profile_choice.private") : profileName(profile) ?? t("spaces.profile_name.gone");
        // What each control of the row is described by: two favorites of one name and address differ in their profile alone.
        const inProfile = named ? `favorite-profile-${f.id}` : undefined;
        return (
          <div
            key={f.id}
            className="set-row set-space"
            data-search-row
            data-sortable={list.length > 1 || undefined}
            {...sorting.row(f.id)}
            {...sorting.handle(f.id, list.length > 1)}
          >
            {/* The whole row is dragged by; the handle shows that, and takes the keys. */}
            <span
              className="set-grip"
              role="button"
              tabIndex={list.length > 1 ? 0 : -1}
              aria-disabled={list.length < 2 || undefined}
              title={list.length > 1 ? t("spaces.sort.title") : t("spaces.sort.favorite_alone")}
              aria-label={t("spaces.sort.favorite", { name, position: place + 1, total: list.length })}
              aria-describedby={inProfile}
              onKeyDown={(e) => {
                const to = e.key === "ArrowUp" ? place - 1 : e.key === "ArrowDown" ? place + 1 : -1;
                if (to < 0 || to >= list.length) return;
                e.preventDefault();
                void move(f.id, to);
              }}
            >
              <Grip />
            </span>
            <span className="set-space-icon"><Favicon url={f.url} /></span>
            {/* With its profile: the tag that shows it is in the part of the row a screen reader skips. */}
            <span className="sr-only" data-search-name>{name} {hostOf(address)}{named && <> <span id={inProfile}>{profileLabel}</span></>}</span>
            <input
              key={f.title}
              className="field set-space-name"
              defaultValue={f.title}
              placeholder={hostOf(address)}
              aria-label={t("spaces.favorites.name_label", { name })}
              aria-describedby={inProfile}
              onBlur={(e) => {
                const to = e.target.value.trim();
                if (to !== f.title) void send({ cmd: "rename_tab", id: f.id, title: to }).then(reload);
              }}
              onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
            />
            {/* The rest of the row is its address, as much of it as fits, and opens the favorite's page; the keyboard has the arrow for that. */}
            <button className="set-space-open flex items-center gap-2" tabIndex={-1} aria-hidden="true" onClick={() => open("favorites", f.id)} title={t("spaces.everything_about", { name })}>
              <span className="set-fav-address set-hint min-w-0 flex-1 truncate" style={{ marginTop: 0 }}>
                {shortAddress(address)}
                {only.length > 0 && ` · ${t("spaces.favorites.only_in", { spaces: only.join(", ") })}`}
              </span>
              {/* The profile it runs in, in the profile's colour: there are no lists per profile to say it. A long name ends in "…" and shows whole on hover; a private one has the private space's mask. */}
              {named && (
                <span className="set-fav-profile">
                  {profile?.ephemeral ? (
                    <span className="set-tag" title={t("spaces.profile_choice.private_hint")}><MaskIcon width={13} height={13} /><span>{profileLabel}</span></span>
                  ) : (
                    <span className="set-tag" title={profileLabel} style={profile?.color ? { ["--tag" as string]: accentCss(profile.color) } : undefined}><span>{profileLabel}</span></span>
                  )}
                </span>
              )}
            </button>
            {/* Removing is common enough to need no page: a first click arms it, as everywhere. */}
            <RowDelete name={name} about={removeTitle(info, f)} confirm={t("spaces.favorites.remove_confirm")} armed={armed === f.id} describedBy={inProfile} onClick={() => arm(f.id, () => void removeFavorite(f.id).then(reload))} onDisarm={disarm} />
            <button className="set-space-go" onClick={() => open("favorites", f.id)} title={t("spaces.everything_about", { name })} aria-label={t("spaces.everything_about", { name })} aria-describedby={inProfile}>
              <Forward width={15} height={15} />
            </button>
          </div>
        );
      })}
      <Field label={t("spaces.favorites.new.label")} hint={t("spaces.favorites.new.hint")} help={t("spaces.favorites.new.hint_help")}>
        <div className="set-new">
          <input className="field max-w-[200px] flex-[1_1_120px]" placeholder={t("spaces.favorites.new.name")} maxLength={80} aria-label={t("spaces.favorites.new.name_label")} value={title} onChange={(e) => setTitle(e.target.value)} onKeyDown={(e) => e.key === "Enter" && void add()} />
          <input className="field max-w-[360px] flex-[1_1_200px]" placeholder="example.com" aria-label={t("spaces.favorites.new.address_label")} value={url} onChange={(e) => setUrl(e.target.value)} onKeyDown={(e) => e.key === "Enter" && void add()} />
          <PickList options={profileOptions(info, "favorite")} chosen={[chosen]} label={t("spaces.favorites.new.profile_label")} width={190} onChoose={([to]) => to && setNewProfile(to)} />
          <button className="btn" disabled={!url.trim() || adding} onClick={() => void add()}>{t("spaces.favorites.new.add")}</button>
        </div>
        {failed && <p className="set-hint" role="alert" style={{ color: "var(--danger)" }}>{failed}</p>}
      </Field>
    </Group>
  );
}

/** `item` names the space whose page shows; without one, or once it is gone, the list. */
export function SpacesSection({ info, update, reload, item, open }: { info: Info; update: (patch: SettingsPatch) => void; reload: () => Promise<unknown>; item?: string; open: (section: string, item?: string) => void }) {
  const space = item ? info.spaces.find((s) => s.id === item) : undefined;
  return space ? <SpacePage key={space.id} info={info} space={space} update={update} reload={reload} open={open} /> : <SpaceList info={info} reload={reload} open={open} />;
}
