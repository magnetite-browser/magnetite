import { useLayoutEffect, useRef, useState } from "react";
import { SpaceIcon } from "./Glyphs";
import { Back, Forward, MaskIcon } from "./Icons";
import { accentCss, send, type Space, type SpaceSwitcherStyle } from "./bridge";
import { indexAfterTaking, sideOf } from "./dnd";
import { t } from "./i18n";

// The space being dragged. Kept apart from the tabs' and folders' drag state
// (`dnd.ts`), so the lists above do not take a space for one of their rows.
let dragged: string | null = null;

/** The gap between two icons or arrows, in px (`.sp-row`, `.sp-strip`). */
const GAP = 2;
/** What one space icon takes in the row: the 32 px icon and the gap after it (`.sp`). */
const ICON = 32 + GAP;
/** What an arrow beside the icons takes: the 24 px button (`.ib.sm`) and its gap. */
const ARROW = 24 + GAP;
/** What one dot takes: the 6 px dot and the space around it (`.sp-dot`). */
const DOT = 12;

/**
 * The first and the number of space icons that fit `width` (px) whole, and
 * whether the row needs its arrows for the others. Overflowing, the window
 * keeps the current space (`at`) in its middle, short of the ends of the list.
 */
function iconWindow(count: number, at: number, width: number): { first: number; shown: number; arrows: boolean } {
  if (count * ICON - GAP <= width) return { first: 0, shown: count, arrows: false };
  const shown = Math.max(1, Math.min(count, Math.floor((width - 2 * ARROW + GAP) / ICON)));
  const first = Math.min(Math.max(0, at - Math.floor((shown - 1) / 2)), count - shown);
  return { first, shown, arrows: true };
}

/** The element `ref` goes on and its width in px, kept up to date. */
function useWidth() {
  const ref = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    // Measured once before the first paint, so the row never shows a wrong window.
    setWidth(el.getBoundingClientRect().width);
    const observer = new ResizeObserver(([entry]) => setWidth(entry!.contentRect.width));
    observer.observe(el);
    return () => observer.disconnect();
  }, []);
  return [ref, width] as const;
}

/**
 * The footer's spaces, as Settings → Appearance chooses (`style`):
 * - `icons`: click to switch, right-click for the menu, drag to reorder. If
 *   they do not all fit, the row shows as many as fit whole, the current one
 *   in their middle, with arrows to the previous and next space beside them;
 *   a space dropped on an arrow moves one place that way.
 * - `dots`: one per space, the current one in the middle; a click left of it
 *   goes to the previous space, right of it to the next.
 * - `arrows`: only the arrows.
 * The row never scrolls: a sideways swipe on it switches spaces like anywhere
 * on the sidebar (`useSpaceSwipe`), and the icons or dots follow. A
 * right-click beside the icons opens the current space's menu. The slim
 * sidebar (`slim`) has room for the space in front only: a click there opens
 * the list of spaces.
 */
export function SpaceSwitcher({ spaces, current, privateSpace, onMenu, style, slim = false }: { spaces: Space[]; current: string; privateSpace: string | null; onMenu: (x: number, y: number, space: Space) => void; style: SpaceSwitcherStyle; slim?: boolean }) {
  const [ref, width] = useWidth();
  // The icon a dragged space hovers, and the side of it the space would go to.
  const [over, setOver] = useState<{ id: string; side: "left" | "right" } | null>(null);
  // The arrow a dragged space hovers.
  const [overArrow, setOverArrow] = useState<1 | -1 | null>(null);
  const at = Math.max(0, spaces.findIndex((s) => s.id === current));
  const here = spaces[at]!;
  // Where the dragged space goes when dropped on that side of icon `i`, or
  // `null` where it is already.
  const target = (i: number, side: "left" | "right"): number | null => {
    if (!dragged) return null;
    const to = indexAfterTaking(spaces, [dragged], side === "left" ? i : i + 1);
    return spaces[to]?.id === dragged ? null : to;
  };
  // Where the dragged space goes when dropped on an arrow: one place that way,
  // so it can pass the icons out of sight. `null` at that end of the list.
  const nudge = (by: 1 | -1): number | null => {
    const from = spaces.findIndex((s) => s.id === dragged);
    if (from < 0 || from + by < 0 || from + by >= spaces.length) return null;
    return from + by;
  };

  const icon = (s: Space, i: number, hidden = false) => (
    <button
      key={s.id}
      className="sp"
      inert={hidden}
      data-active={s.id === current || undefined}
      data-before={(over?.id === s.id && over.side === "left") || undefined}
      data-after={(over?.id === s.id && over.side === "right") || undefined}
      style={{ ["--space" as string]: accentCss(s.accent) }}
      draggable={spaces.length > 1 && s.id !== privateSpace}
      onDragStart={(e) => {
        dragged = s.id;
        e.dataTransfer.effectAllowed = "move";
        e.dataTransfer.setData("text/plain", s.title);
      }}
      onDragEnd={() => {
        dragged = null;
        setOver(null);
        setOverArrow(null);
      }}
      onDragOver={(e) => {
        const side = sideOf(e);
        if (target(i, side) === null) return setOver(null);
        e.preventDefault();
        if (over?.id !== s.id || over.side !== side) setOver({ id: s.id, side });
      }}
      onDragLeave={() => setOver(null)}
      onDrop={(e) => {
        e.preventDefault();
        setOver(null);
        const index = target(i, sideOf(e));
        if (dragged && index !== null) send({ cmd: "move_space", id: dragged, index });
        dragged = null;
      }}
      onClick={() => send(slim ? { cmd: "open_palette", mode: "spaces" } : { cmd: "switch_space", id: s.id })}
      onContextMenu={(e) => { e.preventDefault(); onMenu(e.clientX, e.clientY, s); }}
      title={s.title}
    >
      {s.id === privateSpace ? <MaskIcon width={17} height={17} /> : <SpaceIcon space={s} size={17} />}
    </button>
  );

  // The spaces before and after the current one; after the last comes the first, as for the keys and the swipe.
  const step = (by: 1 | -1) => ({
    label: t(by < 0 ? "sidebar.space.previous" : "sidebar.space.next", { name: spaces[(at + by + spaces.length) % spaces.length]!.title }),
    disabled: spaces.length < 2,
    onClick: () => send({ cmd: by < 0 ? "prev_space" : "next_space" }),
  });
  const arrow = (by: 1 | -1) => {
    const { label, ...rest } = step(by);
    return (
      <button
        className="ib sm"
        aria-label={label}
        title={label}
        data-drop={overArrow === by || undefined}
        onDragOver={(e) => {
          if (nudge(by) === null) return setOverArrow(null);
          e.preventDefault();
          setOverArrow(by);
        }}
        onDragLeave={() => setOverArrow(null)}
        onDrop={(e) => {
          e.preventDefault();
          setOverArrow(null);
          const index = nudge(by);
          if (dragged && index !== null) send({ cmd: "move_space", id: dragged, index });
          dragged = null;
        }}
        {...rest}
      >
        {by < 0 ? <Back width={16} height={16} /> : <Forward width={16} height={16} />}
      </button>
    );
  };

  const row = () => {
    if (slim) return icon(here, at);
    if (style === "arrows") return <div className="sp-arrows">{arrow(-1)}{arrow(1)}</div>;
    if (style === "dots") {
      return (
        <>
          <div className="sp-dots" aria-hidden>
            <div className="sp-dot-strip" style={{ transform: `translateX(${width / 2 - (at + 0.5) * DOT}px)` }}>
              {spaces.map((s) => <span key={s.id} className="sp-dot" data-active={s.id === current || undefined} />)}
            </div>
          </div>
          {spaces.length > 1 && ([-1, 1] as const).map((by) => {
            const { label, ...rest } = step(by);
            return <button key={by} className="sp-half" data-side={by < 0 ? "previous" : "next"} aria-label={label} title={label} {...rest} />;
          })}
        </>
      );
    }
    const { first, shown, arrows } = iconWindow(spaces.length, at, width);
    return (
      <>
        {arrows && arrow(-1)}
        <div className="sp-window" style={{ width: shown * ICON - GAP }}>
          <div className="sp-strip" style={{ transform: `translateX(${-first * ICON}px)` }}>
            {spaces.map((s, i) => icon(s, i, i < first || i >= first + shown))}
          </div>
        </div>
        {arrows && arrow(1)}
      </>
    );
  };

  return (
    <div ref={ref} className="sp-row" data-style={slim ? undefined : style} onContextMenu={(e) => { if (!e.defaultPrevented) { e.preventDefault(); onMenu(e.clientX, e.clientY, here); } }}>
      {row()}
    </div>
  );
}
