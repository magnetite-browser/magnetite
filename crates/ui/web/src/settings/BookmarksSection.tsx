// Settings → Bookmarks: the bookmarks of one space (its pinned tabs added
// to them, a file imported into them, deleting them all), and the
// bookmarks of any spaces written to a file.
import { useState } from "react";
import { send } from "../bridge";
import { useArmed } from "../dismiss";
import { t } from "../i18n";
import { rich } from "../textMarkup";
import { Field, Group } from "./fields";
import { ExportBookmarks, ImportBookmarksFile } from "./ImportBrowsers";
import { PickList } from "./PickList";
import { SpaceName, spaceOptions } from "./SpacesSection";
import type { Info } from "./types";

type Space = Info["spaces"][number];

/** The rows for all that is done to the bookmarks of one space. */
function SpaceBookmarks({ space, reload }: { space: Space; reload: () => Promise<unknown> }) {
  const { armed, arm } = useArmed(4000);
  const [said, setSaid] = useState<string>();
  const say = (text: string) => { setSaid(text); void reload(); };
  const name = <SpaceName space={space} />;
  const toBookmarks = (remove: boolean) =>
    send({ cmd: "pinned_to_bookmarks", space: space.id, remove }).then(
      (r) => {
        const added = r.bookmarks ? t("bookmarks.pinned.added", { count: r.bookmarks }) : t("bookmarks.pinned.none_added");
        say(remove ? t("bookmarks.pinned.moved", { added, closed: t("bookmarks.pinned.closed", { count: r.pinned }) }) : t("bookmarks.pinned.copied", { added }));
      },
      (e: unknown) => setSaid(e instanceof Error ? e.message : String(e)),
    );
  return (
    <>
      <Field
        side
        label={t("bookmarks.pinned.label")}
        hint={space.pinned === 0 ? rich("bookmarks.pinned.none", { space: name }) : rich("bookmarks.pinned.hint", { count: space.pinned, space: name })}
        help={t("bookmarks.pinned.hint_help")}
      >
        <div className="flex gap-2">
          <button className="btn" disabled={space.pinned === 0} onClick={() => void toBookmarks(false)}>{t("common.copy")}</button>
          <button className="btn" disabled={space.pinned === 0} data-danger={armed === "move" || undefined} onClick={() => arm("move", () => void toBookmarks(true))}>
            {armed === "move" ? t("bookmarks.pinned.move_confirm") : t("bookmarks.pinned.move")}
          </button>
        </div>
      </Field>
      <ImportBookmarksFile space={space} imported={reload} />
      <Field side label={t("bookmarks.delete.label")} hint={space.bookmarks === 0 ? rich("bookmarks.delete.none", { space: name }) : rich("bookmarks.delete.hint", { count: space.bookmarks, space: name })}>
        <button className="btn" disabled={!space.bookmark_tree} data-danger={armed === "clear" || undefined} onClick={() => arm("clear", () => void send({ cmd: "clear_bookmarks", space: space.id }).then((r) => say(t("bookmarks.delete.done", { count: r.bookmarks }))))}>
          {armed === "clear" ? t("bookmarks.delete.confirm") : t("bookmarks.delete.button")}
        </button>
      </Field>
      {said && <p className="set-row set-hint" role="status" style={{ marginTop: 0 }}>{said}</p>}
    </>
  );
}

/** `item` names the space to start with; without one, or once it is gone, the space in front. */
export function BookmarksSection({ info, reload, item }: { info: Info; reload: () => Promise<unknown>; item?: string }) {
  // The space whose bookmarks show, until another is chosen.
  const [chosen, setChosen] = useState(item);
  const space = info.spaces.find((s) => s.id === chosen) ?? info.spaces.find((s) => s.id === info.active_space) ?? info.spaces[0];
  return (
    <>
      {space && (
        <Group>
          {/* The list stays as it is when another space is chosen, and keeps the keyboard; the rows below start anew: what one said, what was to be confirmed. */}
          {info.spaces.length > 1 && (
            <Field side label={t("bookmarks.space.label")} hint={space.bookmarks === 0 ? t("bookmarks.none") : t("bookmarks.count", { count: space.bookmarks })} help={t("bookmarks.space.hint_help")}>
              <PickList options={spaceOptions(info.spaces, info.profiles)} chosen={[space.id]} label={t("bookmarks.space.pick_label")} width={220} align="right" onChoose={([to]) => setChosen(to)} />
            </Field>
          )}
          <SpaceBookmarks key={space.id} space={space} reload={reload} />
        </Group>
      )}
      <Group>
        <ExportBookmarks spaces={info.spaces} profiles={info.profiles} />
      </Group>
    </>
  );
}
