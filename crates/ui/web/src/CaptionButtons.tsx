// The window's buttons where Windows draws none into Magnetite's frameless
// window: minimize, maximize and close at the window's top right, the size
// of Windows' own. They lie on the strip above the pages, which the page
// behind the tabs draws with the space's look (`caption_height` in frame.rs,
// Empty.tsx), or at the end of the cookie bar or the developer bar while one
// of those is at the window's top (the bar then drags the window, but not by
// the buttons). The top bar has buttons of its own.
import { Close, Maximize, Minus } from "./Icons";
import { send } from "./bridge";
import { t } from "./i18n";

/**
 * The buttons, `height` window points high (the strip's or the bar's) and 46
 * wide each, whatever the page's text size. As Windows' own, they take no
 * focus: a click leaves it where it was, and Tab passes them by.
 */
export function CaptionButtons({ height }: { height: number }) {
  return (
    <div className="caption-buttons no-drag" style={{ height: `calc(${height}px / var(--zoom, 1))` }} onMouseDown={(e) => e.preventDefault()}>
      <button tabIndex={-1} onClick={() => send({ cmd: "window_minimize" })} title={t("page.window_buttons.minimize")} aria-label={t("page.window_buttons.minimize")}>
        <Minus />
      </button>
      <button tabIndex={-1} onClick={() => send({ cmd: "window_maximize" })} title={t("page.window_buttons.maximize")} aria-label={t("page.window_buttons.maximize")}>
        <Maximize />
      </button>
      <button tabIndex={-1} className="close" onClick={() => send({ cmd: "window_close" })} title={t("common.close")} aria-label={t("common.close")}>
        <Close />
      </button>
    </div>
  );
}
