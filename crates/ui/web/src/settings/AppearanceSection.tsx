// Settings → Appearance: layout, text size, page zoom, density and sidebar
// width, the same in every space. How one space looks (colour, strength,
// backgrounds) is drawn here too, for Settings → Spaces, which shows it with
// the rest of the space: both change the same stored appearance.
import { useRef, useState, useEffect } from "react";
import { storeImage, userImageUrl, type ImageSlot } from "../backgrounds";
import { DEFAULT_ACCENT, LAYOUTS, accentCss, dockedSide, keyLabel, layoutOf, lookOf, pageZoom, send, type Appearance, type Color, type Layout, type SpaceLook } from "../bridge";
import { t } from "../i18n";
import { Field, Group, Slider, Toggle } from "./fields";
import type { Info, SettingsPatch } from "./types";
import { PickList } from "./PickList";

const toColor = (r: number, g: number, b: number): Color => ({ red: r / 255, green: g / 255, blue: b / 255 });
/** Red, green and blue of `c`, 0 to 255. */
const channels = (c: Color) => [c.red, c.green, c.blue].map((v) => Math.round(v * 255));

/** Space colours to pick from (the first is the default); any other comes from the colour picker. */
const SPACE_COLOURS: [string, Color][] = [
  [t("settings.appearance.colours.indigo"), DEFAULT_ACCENT], [t("settings.appearance.colours.blue"), toColor(77, 148, 255)], [t("settings.appearance.colours.teal"), toColor(45, 190, 170)], [t("settings.appearance.colours.green"), toColor(95, 196, 120)],
  [t("settings.appearance.colours.lime"), toColor(170, 205, 80)], [t("settings.appearance.colours.yellow"), toColor(235, 195, 70)], [t("settings.appearance.colours.orange"), toColor(245, 150, 70)], [t("settings.appearance.colours.red"), toColor(240, 95, 95)],
  [t("settings.appearance.colours.pink"), toColor(235, 110, 170)], [t("settings.appearance.colours.purple"), toColor(170, 120, 240)], [t("settings.appearance.colours.graphite"), toColor(150, 150, 165)],
];
const toHex = (c?: Color | null) => "#" + channels(c ?? DEFAULT_ACCENT).map((v) => v.toString(16).padStart(2, "0")).join("");
const fromHex = (h: string) => toColor(parseInt(h.slice(1, 3), 16), parseInt(h.slice(3, 5), 16), parseInt(h.slice(5, 7), 16));
const sameColour = (a: Color, b: Color) => channels(a).join() === channels(b).join();

/**
 * The colours to pick from and the colour picker; `value` is the colour in
 * use (none: a space's default). With `onNone` the choice may be no colour
 * at all, and then no swatch stands for "none" but the one that says so.
 */
export function ColourSwatches({ value, onPick, onNone }: { value: Color | null | undefined; onPick: (c: Color) => void; onNone?: () => void }) {
  const chosen = value ?? (onNone ? null : DEFAULT_ACCENT);
  return (
    <div className="swatches">
      {onNone && <button type="button" className="swatch none" title={t("settings.appearance.colours.none")} aria-label={t("settings.appearance.colours.none")} aria-pressed={!chosen} data-on={!chosen || undefined} onClick={onNone} />}
      {SPACE_COLOURS.map(([name, c]) => {
        const on = !!chosen && sameColour(chosen, c);
        return <button key={name} type="button" className="swatch" title={name} aria-label={name} aria-pressed={on} data-on={on || undefined} style={{ background: accentCss(c) }} onClick={() => onPick(c)} />;
      })}
      <label className="swatch custom" title={t("settings.appearance.colours.any")}>
        <input type="color" value={toHex(value)} onChange={(e) => onPick(fromHex(e.target.value))} />
      </label>
    </div>
  );
}

/** Chromium's zoom steps, in percent (`ZOOM_STEPS` in the engine). */
const PAGE_ZOOM = [25, 33, 50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200, 250, 300, 400, 500];

/** The built-in sidebar effects; the user's own picture is offered once one is stored. */
export const EFFECTS = [
  [t("settings.appearance.effects.none"), "none"], [t("settings.appearance.effects.grain"), "grain"], [t("settings.appearance.effects.glow"), "glow"],
  [t("settings.appearance.effects.aurora"), "aurora"], [t("settings.appearance.effects.fade"), "fade"],
] as const;

/**
 * Choose or remove a picture of the user's own, with a small preview of the
 * one there is (`preview`, its address; `square` for an icon). `store` keeps
 * the chosen file, or removes the picture (`null`); what it rejects with is
 * shown beside the buttons.
 */
export function OwnImage({ preview, square, store, reload }: { preview: string | null; square?: boolean; store: (file: File | null) => Promise<void>; reload: () => void }) {
  const [error, setError] = useState<string | null>(null);
  // The file input stays out of sight; the button opens its picker, so the keyboard reaches it too.
  const picker = useRef<HTMLInputElement>(null);
  const keep = (file: File | null) => store(file).then(() => setError(null), (e: Error) => setError(e.message)).then(reload);
  return (
    <div className="flex items-center gap-3">
      {preview != null && <img className={square ? "h-8 w-8 object-contain" : "h-8 w-12 rounded-md object-cover"} src={preview} alt="" />}
      <button type="button" className="btn sm" onClick={() => picker.current?.click()}>{preview == null ? t("settings.appearance.picture.choose") : t("settings.appearance.picture.change")}</button>
      <input
        ref={picker}
        className="hidden"
        type="file"
        accept="image/*"
        onChange={(e) => {
          const file = e.target.files?.[0];
          // Emptied, so choosing the same file again counts as a change.
          e.target.value = "";
          if (file) void keep(file);
        }}
      />
      {preview != null && <button type="button" className="btn sm" onClick={() => void keep(null)}>{t("common.remove")}</button>}
      {error && <span className="text-[12.5px] text-[var(--danger-fg)]">{error}</span>}
    </div>
  );
}

/**
 * Choose or remove space `space`'s own background picture for `slot`
 * (`stamp`: when one was stored). It is scaled down to `maxSide` before it
 * is stored and stays on this device.
 */
export function BackgroundImage({ slot, space, stamp, maxSide, reload }: { slot: ImageSlot; space: string; stamp: number | null; maxSide: number; reload: () => void }) {
  return <OwnImage preview={stamp == null ? null : userImageUrl(slot, space, stamp)} store={(file) => storeImage(slot, space, file, maxSide)} reload={reload} />;
}

/**
 * The appearance as the controls have it: what is saved, with what they
 * changed and is not saved yet laid over it. `set` saves shortly after a
 * slider stops moving, or at once with `now`. `preview` only moves the
 * control: for what lays the page out again (text size, sidebar width),
 * which would pull the slider away from under the pointer, so that is
 * saved when the slider is let go.
 */
function useAppearance(info: Info, update: (patch: SettingsPatch) => void) {
  const saved = info.settings.appearance;
  // The rest follows the saved values: the sidebar's edge changes its width too.
  const [pending, setPending] = useState<Partial<Appearance>>({});
  const draft = { ...saved, ...pending };
  // The saved values and `update` as they are when the delayed save runs.
  const latest = useRef({ saved, update });
  latest.current = { saved, update };
  const timer = useRef<number | undefined>(undefined);
  // The save that still waits. It runs when the fields go away (another
  // space's page takes their place): later it would write this page's
  // copy of the looks over what the next page saved meanwhile.
  const waiting = useRef<(() => void) | undefined>(undefined);
  useEffect(() => () => {
    window.clearTimeout(timer.current);
    waiting.current?.();
  }, []);
  const set = (patch: Partial<Appearance>, now = false) => {
    const changed = { ...pending, ...patch };
    setPending(changed);
    const save = () => {
      waiting.current = undefined;
      latest.current.update({ appearance: { ...latest.current.saved, ...changed } });
      setPending({});
    };
    window.clearTimeout(timer.current);
    waiting.current = save;
    if (now) save();
    else timer.current = window.setTimeout(save, 250);
  };
  const preview = (patch: Partial<Appearance>) => setPending({ ...pending, ...patch });
  return { saved, draft, set, preview };
}

/**
 * How space `space` looks: its colour and how much of it the window takes,
 * the background of the sidebar and the picture of the empty window. Rows
 * of a `Group` (Settings → Spaces).
 */
export function SpaceLookFields({ info, space, update, reload }: { info: Info; space: Info["spaces"][number]; update: (patch: SettingsPatch) => void; reload: () => void }) {
  const { saved, draft, set } = useAppearance(info, update);
  const colour = (c: Color | null) => send({ cmd: "set_space_color", id: space.id, color: c }).then(reload);
  const look = lookOf(draft, space.id);
  const setLook = (patch: Partial<SpaceLook>, now = false) => set({ looks: { ...draft.looks, [space.id]: { ...look, ...patch } } }, now);
  const stored = lookOf(saved, space.id);
  return (
    <>
      <Field side label={t("settings.appearance.space.colour.label")} hint={t("settings.appearance.space.colour.hint")}>
        <ColourSwatches value={space.accent} onPick={colour} />
      </Field>
      <Field side label={t("settings.appearance.space.strength.label")} hint={t("settings.appearance.space.strength.hint")}>
        <Slider label={t("settings.appearance.space.strength.label")} value={look.tint} min={0} max={30} step={1} unit="%" reset={8} onChange={(v, now) => setLook({ tint: v }, now)} />
      </Field>
      <Field label={t("settings.appearance.space.background.label")} hint={t("settings.appearance.space.background.hint")}>
        <div className="flex flex-wrap items-center gap-3">
          <PickList<SpaceLook["sidebar_effect"]>
            options={[...EFFECTS.map(([label, effect]) => ({ value: effect, label })), ...(stored.sidebar_image != null ? [{ value: "image" as const, label: t("settings.appearance.space.background.yours") }] : [])]}
            chosen={[look.sidebar_effect]}
            label={t("settings.appearance.space.background.label")}
            width={200}
            onChoose={([to]) => to && setLook({ sidebar_effect: to }, true)}
          />
          <BackgroundImage slot="sidebar" space={space.id} stamp={stored.sidebar_image} maxSide={1600} reload={reload} />
        </div>
      </Field>
      <Field side label={t("settings.appearance.space.empty.label")} hint={t("settings.appearance.space.empty.hint")}>
        <BackgroundImage slot="empty" space={space.id} stamp={stored.empty_image} maxSide={2880} reload={reload} />
      </Field>
    </>
  );
}

/**
 * The same words at the text size in use and at the one the slider is on,
 * side by side: the page itself only takes the new size once the slider is
 * let go. The page is drawn at `from`, so the new size is set relative to
 * it. As high as the largest step up, so the rows below stay where they are.
 */
function TextSample({ from, to }: { from: number; to: number }) {
  const sample = (title: string, factor: number, on: boolean) => (
    <div className="min-w-0 flex-1">
      <div className="set-hint">{title}</div>
      <div className="flex h-9 items-center overflow-hidden whitespace-nowrap" style={{ fontSize: 14 * factor, color: on ? "var(--fg)" : "var(--secondary)" }}>{t("settings.appearance.text_sample.text")}</div>
    </div>
  );
  return (
    <div className="mt-2 flex max-w-[460px] gap-4" aria-hidden>
      {sample(t("settings.appearance.text_sample.now"), 1, from === to)}
      {sample(t("settings.appearance.text_sample.new"), to / from, from !== to)}
    </div>
  );
}

/** Where the hover distance's slider stands for Auto: the strip beside framed pages, in points (`floatbar.rs`, `EDGE`). */
const OWN_HOVER_DISTANCE = 8;
/** Where the top bar's hover distance's slider stands for Auto: the strip above framed pages, in points (`floattop.rs`, `EDGE`). */
const OWN_TOP_HOVER_DISTANCE = 16;
/** The tallest hover distance of the top bar, in points: the bar's height (`settings.rs`, `MAX_TOP_HOVER_DISTANCE`). */
const MAX_TOP_HOVER_DISTANCE = 42;
/** The widest hover distance, in points (`settings.rs`, `MAX_HOVER_DISTANCE`). */
const MAX_HOVER_DISTANCE = 50;

/**
 * The strip along the window's edge that brings the hidden sidebar out, at
 * its real size: a piece of the window with its edge on the sidebar's side
 * and the strip `points` wide on it. Only while the sidebar is hidden: the
 * docked one shows the strip over itself, at the window's own edge
 * (`hover_distance`). The page grows with the text size, a window
 * point does not, hence the division.
 */
function EdgeSample({ points, side }: { points: number; side: "left" | "right" }) {
  const zoom = pageZoom();
  return (
    <div className="edge-sample" data-side={side} aria-hidden>
      <div className="edge-sample-strip" style={{ width: points / zoom }} />
      <span className="set-hint" style={{ [side === "left" ? "marginLeft" : "marginRight"]: MAX_HOVER_DISTANCE / zoom + 10 }}>{t("settings.appearance.hover_distance.sample")}</span>
    </div>
  );
}

/** The choices for light or dark. */
const COLOR_MODES = [
  [t("settings.appearance.color_mode.system"), "system"], [t("settings.appearance.color_mode.light"), "light"], [t("settings.appearance.color_mode.dark"), "dark"],
] as const satisfies readonly (readonly [string, Appearance["color_mode"]])[];

/** The choices for the layout (`LAYOUTS`). */
const LAYOUT_CHOICES = [
  [t("settings.appearance.layout.sidebar"), "sidebar"], [t("settings.appearance.layout.top_bar"), "top_bar"], [t("settings.appearance.layout.top_bar_right"), "top_bar_right"],
] as const satisfies readonly (readonly [string, Layout])[];

/** The choices for the frame around the page. */
const PAGE_FRAMES = [
  [t("settings.appearance.frame.always"), "always"], [t("settings.appearance.frame.windowed"), "windowed"], [t("settings.appearance.frame.never"), "never"],
] as const satisfies readonly (readonly [string, Appearance["page_frame"]])[];

/** The corners the notification panel can sit in. */
const NOTIFICATION_CORNERS = [
  [t("settings.appearance.notifications.top_left"), "top_left"], [t("settings.appearance.notifications.top_right"), "top_right"],
  [t("settings.appearance.notifications.bottom_left"), "bottom_left"], [t("settings.appearance.notifications.bottom_right"), "bottom_right"],
] as const satisfies readonly (readonly [string, Appearance["notifications_corner"]])[];

/** The choices for the size of the slim sidebar's icons. */
const SLIM_ICON_SIZES = [
  [t("settings.appearance.slim_icons.very_small"), "very_small"], [t("settings.appearance.slim_icons.small"), "small"], [t("settings.appearance.slim_icons.medium"), "medium"], [t("settings.appearance.slim_icons.large"), "large"],
] as const satisfies readonly (readonly [string, Appearance["slim_icons"]])[];

/** The ways the footer can show the spaces. */
const SPACE_SWITCHERS = [
  [t("settings.appearance.space_switcher.icons"), "icons"], [t("settings.appearance.space_switcher.dots"), "dots"], [t("settings.appearance.space_switcher.arrows"), "arrows"],
] as const satisfies readonly (readonly [string, Appearance["space_switcher"]])[];

/** The choices for the height and spacing of the sidebar rows. */
const DENSITIES = [
  [t("settings.appearance.density.compact"), "compact"], [t("settings.appearance.density.comfortable"), "comfortable"], [t("settings.appearance.density.spacious"), "spacious"],
] as const satisfies readonly (readonly [string, Appearance["density"]])[];

/** Color mode, layout, how the footer shows the spaces, the frame around the page, the notifications' corner, text size, page zoom, density, sidebar width, hover delay and hover distance. */
export function AppearanceSection({ info, update, open }: { info: Info; update: (patch: SettingsPatch) => void; open: (section: string) => void }) {
  const { saved, draft, set, preview } = useAppearance(info, update);
  // The strip this window takes for the hover distance (the app resolves Auto, the frame and the sidebar's width), and whether the docked sidebar is on screen to show it as the slider moves; else a sample here does.
  const [zone, setZone] = useState({ width: 0, shown: true });
  const askZone = (points: number, show: boolean) => send({ cmd: "hover_distance", points, show }).then(setZone);
  // Again after every saved change: the frame around the page and the sidebar's width change the strip too.
  useEffect(() => {
    void askZone(draft.hover_distance, false);
  }, [saved]);
  const hoverDistance = (v: number, now: boolean) => {
    if (now) set({ hover_distance: v }, true);
    else preview({ hover_distance: v });
    void askZone(v, true);
  };
  return (
    <>
      <Group title={t("settings.appearance.window.title")} hint={t("settings.appearance.window.hint")}>
      <Field side label={t("settings.appearance.color_mode.label")} hint={t("settings.appearance.color_mode.hint")}>
        <div className="seg">
          {COLOR_MODES.map(([label, mode]) => (
            <button key={mode} data-on={draft.color_mode === mode || undefined} aria-pressed={draft.color_mode === mode} onClick={() => set({ color_mode: mode }, true)}>{label}</button>
          ))}
        </div>
      </Field>
      <Field side label={t("settings.appearance.layout.label")} hint={t("settings.appearance.layout.hint")}>
        <div className="seg">
          {LAYOUT_CHOICES.map(([label, layout]) => (
            <button key={layout} data-on={layoutOf(draft) === layout || undefined} aria-pressed={layoutOf(draft) === layout} onClick={() => set(LAYOUTS[layout], true)}>{label}</button>
          ))}
        </div>
      </Field>
      {!draft.top_bar && (
        <Toggle label={t("settings.appearance.extension_bar.label")} hint={t("settings.appearance.extension_bar.hint")} checked={draft.extension_bar} onChange={(on) => set({ extension_bar: on }, true)} />
      )}
      {draft.top_bar && (
        <Toggle label={t("settings.appearance.top_bar_auto_hide.label")} hint={t("settings.appearance.top_bar_auto_hide.hint")} checked={draft.top_bar_auto_hide} onChange={(on) => set({ top_bar_auto_hide: on }, true)} />
      )}
      {draft.top_bar && draft.top_bar_auto_hide && (
        <Field side label={t("settings.appearance.top_bar_hover_distance.label")} hint={t("settings.appearance.top_bar_hover_distance.hint")}>
          <Slider label={t("settings.appearance.top_bar_hover_distance.label")} value={draft.top_bar_hover_distance} min={1} max={MAX_TOP_HOVER_DISTANCE} step={1} unit=" pt" reset={0} rest={{ at: OWN_TOP_HOVER_DISTANCE, text: t("settings.appearance.hover_distance.automatic") }} onChange={(v, now) => (now ? set({ top_bar_hover_distance: v }, true) : preview({ top_bar_hover_distance: v }))} />
        </Field>
      )}
      {draft.top_bar && (
        <Toggle label={t("settings.appearance.slim_sidebar.label")} hint={t("settings.appearance.slim_sidebar.hint")} checked={draft.slim_sidebar} onChange={(on) => set({ slim_sidebar: on }, true)} />
      )}
      {draft.top_bar && draft.slim_sidebar && (
        <Field side label={t("settings.appearance.slim_icons.label")} hint={t("settings.appearance.slim_icons.hint")}>
          <div className="seg">
            {SLIM_ICON_SIZES.map(([label, size]) => (
              <button key={size} data-on={draft.slim_icons === size || undefined} aria-pressed={draft.slim_icons === size} onClick={() => set({ slim_icons: size }, true)}>{label}</button>
            ))}
          </div>
        </Field>
      )}
      {/* The slim sidebar shows only the space in front, whatever this says. */}
      {!(draft.top_bar && draft.slim_sidebar) && (
        <Field side label={t("settings.appearance.space_switcher.label")} hint={t("settings.appearance.space_switcher.hint")}>
          <div className="seg">
            {SPACE_SWITCHERS.map(([label, style]) => (
              <button key={style} data-on={draft.space_switcher === style || undefined} aria-pressed={draft.space_switcher === style} onClick={() => set({ space_switcher: style }, true)}>{label}</button>
            ))}
          </div>
        </Field>
      )}
      <Field side label={t("settings.appearance.frame.label")} hint={t("settings.appearance.frame.hint")}>
        <div className="seg">
          {PAGE_FRAMES.map(([label, frame]) => (
            <button key={frame} data-on={draft.page_frame === frame || undefined} aria-pressed={draft.page_frame === frame} onClick={() => set({ page_frame: frame }, true)}>{label}</button>
          ))}
        </div>
      </Field>
      <Field side label={t("settings.appearance.notifications.label")} hint={t("settings.appearance.notifications.hint")}>
        <div className="seg">
          {NOTIFICATION_CORNERS.map(([label, corner]) => (
            <button key={corner} data-on={draft.notifications_corner === corner || undefined} aria-pressed={draft.notifications_corner === corner} onClick={() => set({ notifications_corner: corner }, true)}>{label}</button>
          ))}
        </div>
      </Field>
      <Field side label={t("settings.appearance.text_size.label")} hint={t("settings.appearance.text_size.hint", { zoom_in: keyLabel("⌘+", `${t("settings.keys.ctrl")} +`), zoom_out: keyLabel("⌘−", `${t("settings.keys.ctrl")} −`) })}>
        <Slider label={t("settings.appearance.text_size.label")} value={draft.text_scale} min={85} max={130} step={5} unit="%" reset={100} onChange={(v, now) => (now ? set({ text_scale: v }, true) : preview({ text_scale: v }))} />
        <TextSample from={info.settings.appearance.text_scale} to={draft.text_scale} />
      </Field>
      <Field side label={t("settings.appearance.page_zoom.label")} hint={t("settings.appearance.page_zoom.hint")}>
        <PickList options={PAGE_ZOOM.map((pct) => ({ value: pct, label: `${pct}%` }))} chosen={[info.settings.page_zoom]} label={t("settings.appearance.page_zoom.label")} align="right" onChoose={([to]) => to !== undefined && update({ page_zoom: to })} />
      </Field>
      <Field side label={t("settings.appearance.density.label")} hint={t("settings.appearance.density.hint")}>
        <div className="seg">
          {DENSITIES.map(([label, d]) => (
            <button key={d} data-on={draft.density === d || undefined} aria-pressed={draft.density === d} onClick={() => set({ density: d }, true)}>{label}</button>
          ))}
        </div>
      </Field>
      {/* The sidebar takes the width when the slider is let go: following it would move this page, and the slider with it, under the pointer. */}
      {!(draft.top_bar && draft.slim_sidebar) && (
        <Field side label={t("settings.appearance.sidebar_width.label")} hint={t("settings.appearance.sidebar_width.hint")}>
          <Slider label={t("settings.appearance.sidebar_width.label")} value={draft.sidebar_width} min={220} max={360} step={4} unit=" pt" reset={264} onChange={(v, now) => (now ? set({ sidebar_width: v }, true) : preview({ sidebar_width: v }))} />
        </Field>
      )}
      <Toggle label={t("settings.appearance.animations.label")} hint={t("settings.appearance.animations.hint")} checked={draft.animations} onChange={(on) => set({ animations: on }, true)} />
      <Field side label={t("settings.appearance.hover_delay.label")} hint={t("settings.appearance.hover_delay.hint")}>
        <Slider label={t("settings.appearance.hover_delay.label")} value={draft.hover_delay} min={0} max={1000} step={50} unit=" ms" reset={0} onChange={(v, now) => (now ? set({ hover_delay: v }, true) : preview({ hover_delay: v }))} />
      </Field>
      <Field side label={t("settings.appearance.hover_distance.label")} hint={t("settings.appearance.hover_distance.hint")} help={t("settings.appearance.hover_distance.hint_help")}>
        <Slider label={t("settings.appearance.hover_distance.label")} value={draft.hover_distance} min={1} max={MAX_HOVER_DISTANCE} step={1} unit=" pt" reset={0} rest={{ at: OWN_HOVER_DISTANCE, text: t("settings.appearance.hover_distance.automatic") }} onChange={hoverDistance} />
        {!zone.shown && zone.width > 0 && <EdgeSample points={zone.width} side={dockedSide(draft)} />}
      </Field>
      </Group>
      <Group>
        <Field side label={t("settings.appearance.colours_link.label")} hint={t("settings.appearance.colours_link.hint")}>
          <button className="btn" onClick={() => open("spaces")}>{t("settings.appearance.colours_link.open")}</button>
        </Field>
      </Group>
    </>
  );
}
