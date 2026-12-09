// Every choice from a list in Settings: one or several at once, choices with
// a colour and an icon of their own (the spaces) or plain words. A button
// says what is chosen; the list opens under it, or above it where the page
// has no room below. Settings uses no list of the system's: it looks
// different, and on some Macs it opened at the top of the screen instead
// of at its field.
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { Check } from "../Icons";
import { t } from "../i18n";

export type PickOption<V extends string | number = string> = {
  value: V;
  label: string;
  /** Said after the label in the list, quieter. */
  hint?: string;
  /** Shown before the label. */
  icon?: React.ReactNode;
  /** The option's own colour (a space's): its icon and its tag on the button have it. */
  color?: string;
  /** A line above it in the list. */
  apart?: boolean;
  /** A heading above it in the list, for it and the options after it. */
  heading?: string;
  /** The language of the label, where it is not the page's (a language's own name). */
  lang?: string;
};

/**
 * `chosen` of `options`, to change. With `several` any number of them is
 * ticked and the list stays open meanwhile; none ticked is said as `none`,
 * which is the list's first entry and unticks them all. Without, one is
 * chosen and the list closes; with none chosen the button says `none`.
 * Options with a colour show on the button as tags, as many as fit in
 * `width`, then how many more ("+3"); resting the pointer on it names them
 * all. Without a `width` the button is as wide as its longest option, as
 * the system's list is. The list closes when the keyboard leaves it (Tab),
 * on Esc and on a click elsewhere.
 */
export function PickList<V extends string | number = string>({ options, chosen, several, none, label, width, align = "left", disabled, onChoose }: {
  options: readonly PickOption<V>[];
  chosen: readonly V[];
  several?: boolean;
  none?: string;
  /** What is chosen here, for a screen reader: "Where GitHub shows". */
  label: string;
  width?: number;
  /** The side of the button the list lines up with. */
  align?: "left" | "right";
  disabled?: boolean;
  onChoose: (values: V[]) => void;
}) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLSpanElement>(null);
  const list = useRef<HTMLSpanElement>(null);
  const close = (focus: boolean) => {
    setOpen(false);
    if (focus) root.current?.querySelector("button")?.focus();
  };
  // The list opens upwards where the page has no room left below the button.
  const [up, setUp] = useState(false);
  useLayoutEffect(() => {
    if (!open || !root.current || !list.current) return setUp(false);
    const button = root.current.getBoundingClientRect();
    const page = root.current.closest("main")?.getBoundingClientRect();
    const height = list.current.offsetHeight + 8;
    setUp(button.bottom + height > (page?.bottom ?? innerHeight) && button.top - height > (page?.top ?? 0));
  }, [open]);
  useEffect(() => {
    if (!open) return;
    // The keys start at what is chosen, and the list scrolls to it. The page
    // does not: this runs before the list has turned upwards, so a focus
    // that scrolled to it would scroll the page.
    const at = list.current?.querySelector<HTMLElement>('[aria-checked="true"]') ?? list.current?.querySelector("button");
    at?.focus({ preventScroll: true });
    if (at && list.current) list.current.scrollTop = at.offsetTop - (list.current.clientHeight - at.offsetHeight) / 2;
    const away = (e: PointerEvent) => !root.current?.contains(e.target as Node) && setOpen(false);
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") return close(true);
      // The keys are the list's only while the keyboard is in it: the arrows,
      // Home and End, and a letter for the next choice it starts with.
      if (!root.current?.contains(document.activeElement) || e.metaKey || e.ctrlKey || e.altKey) return;
      const all = [...(list.current?.querySelectorAll("button") ?? [])];
      const at = all.indexOf(document.activeElement as HTMLButtonElement);
      const letter = e.key.length === 1 && e.key !== " " ? e.key.toLocaleLowerCase() : undefined;
      const to =
        e.key === "ArrowDown" ? Math.min(all.length - 1, at + 1)
        : e.key === "ArrowUp" ? Math.max(0, at - 1)
        : e.key === "Home" ? 0
        : e.key === "End" ? all.length - 1
        : letter ? all.findIndex((b, i) => i > at && b.textContent?.trim().toLocaleLowerCase().startsWith(letter)) : undefined;
      if (to === undefined) return;
      e.preventDefault();
      // A letter after the last choice with it starts again at the top.
      (all[to] ?? all.find((b) => letter && b.textContent?.trim().toLocaleLowerCase().startsWith(letter)))?.focus();
    };
    const blur = () => setOpen(false);
    document.addEventListener("pointerdown", away, true);
    window.addEventListener("keydown", key);
    window.addEventListener("blur", blur);
    return () => {
      document.removeEventListener("pointerdown", away, true);
      window.removeEventListener("keydown", key);
      window.removeEventListener("blur", blur);
    };
  }, [open]);

  // In the order of the list; a choice that is no option (a space that is gone) is not named.
  const now = options.filter((o) => chosen.includes(o.value));
  // The tags that have room on the button: by the length of their names, one at least.
  const room = width ? Math.floor((width - 44) / 7.5) : Infinity;
  let used = 0;
  const tags = now.filter((o, i) => (used += o.label.length + (o.icon ? 5 : 3)) <= room || i === 0);
  const more = now.length - tags.length;
  const names = now.map((o) => o.label).join(", ");
  const toggle = (value: V) => {
    if (!several) {
      close(true);
      if (!chosen.includes(value) || chosen.length !== 1) onChoose([value]);
      return;
    }
    onChoose(chosen.includes(value) ? chosen.filter((v) => v !== value) : [...chosen, value]);
  };
  return (
    <span ref={root} className="set-pick" data-fit={width === undefined || undefined} style={{ width }} onBlur={(e) => e.relatedTarget && !e.currentTarget.contains(e.relatedTarget) && setOpen(false)}>
      <button className="field set-pick-button" disabled={disabled} aria-haspopup="menu" aria-expanded={open} aria-label={`${label}: ${names || none || t("settings.pick.nothing")}`} title={more > 0 ? names : undefined} onClick={() => setOpen(!open)} onKeyDown={(e) => {
          // As a list of the system does: the arrows open it.
          if (!open && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
            e.preventDefault();
            setOpen(true);
          }
        }}>
        {now.some((o) => o.color) ? (
          <>
            {tags.map((o) => (
              <span key={o.value} className="set-tag" style={{ ["--tag" as string]: o.color }}>
                {o.icon}
                <span className="set-tag-name">{o.label}</span>
                {!several && o.hint && <span className="set-tag-hint">{o.hint}</span>}
              </span>
            ))}
            {more > 0 && <span className="set-tag-more">+{more}</span>}
          </>
        ) : (
          <span className="set-pick-text">
            <span className="truncate" lang={now.length === 1 ? now[0]?.lang : undefined}>{names || none}</span>
            {/* Every label, unseen, in the same place: the button is as wide as the longest. */}
            {width === undefined && options.map((o) => <span key={o.value} className="set-pick-size" aria-hidden lang={o.lang}>{o.label}</span>)}
          </span>
        )}
      </button>
      {open && (
        <span ref={list} className="set-pick-list scroll" data-align={align} data-up={up || undefined} role="menu" aria-label={label}>
          {several && none && (
            <>
              <button role="menuitemcheckbox" aria-checked={now.length === 0} onClick={() => onChoose([])}>
                <Check width={14} height={14} className="set-pick-check" />
                <span>{none}</span>
              </button>
              <hr />
            </>
          )}
          {options.map((o) => (
            <span key={o.value} className="contents">
              {o.apart && <hr />}
              {o.heading && <span className="set-pick-heading" role="presentation">{o.heading}</span>}
              <button role={several ? "menuitemcheckbox" : "menuitemradio"} aria-checked={chosen.includes(o.value)} onClick={() => toggle(o.value)}>
                <Check width={14} height={14} className="set-pick-check" />
                {o.icon && <span className="set-pick-icon" style={{ color: o.color }}>{o.icon}</span>}
                <span lang={o.lang}>{o.label}</span>
                {o.hint && <span className="set-pick-hint">{o.hint}</span>}
              </button>
            </span>
          ))}
        </span>
      )}
    </span>
  );
}
