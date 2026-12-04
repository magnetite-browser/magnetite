// The find bar (magnetite://ui/find): a small window at the top right of the
// page it searches (`find.rs`). It searches as its text changes; Enter and
// Shift+Enter go to the next and previous match, Esc closes it. Its four
// options choose what counts as a match; the engine picks the search that
// can honour them.
import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { keyLabel, onFindFocus, onFindResult, send, type FindQuery, type FindResult } from "./bridge";
import { CaseIcon, ChevronDown, ChevronUp, Close, DiacriticsIcon, RegexIcon, WholeWordIcon, type IconComponent } from "./Icons";
import { t } from "./i18n";

type Option = Exclude<keyof FindQuery, "text">;

const OPTIONS: { key: Option; label: string; Icon: IconComponent }[] = [
  { key: "match_case", label: t("page.find.match_case"), Icon: CaseIcon },
  { key: "whole_word", label: t("page.find.whole_word"), Icon: WholeWordIcon },
  { key: "diacritics", label: t("page.find.diacritics"), Icon: DiacriticsIcon },
  { key: "regex", label: t("page.find.regex"), Icon: RegexIcon },
];

/** Buttons leave the keyboard in the text field: typing goes on after a click. */
const keepFocus = (e: { preventDefault: () => void }) => e.preventDefault();

export function FindBar() {
  // What was searched last arrives first; until then the bar is empty.
  const [query, setQuery] = useState<FindQuery | null>(null);
  const [result, setResult] = useState<FindResult | null>(null);
  const input = useRef<HTMLInputElement>(null);

  useEffect(() => {
    document.title = t("page.find.title");
    const select = () => {
      input.current?.focus();
      input.current?.select();
    };
    const offResult = onFindResult(setResult);
    const offFocus = onFindFocus(select);
    void send({ cmd: "find_query" }).then((last) => {
      setQuery(last);
      // The text of last time is searched again, and selected: typing replaces it.
      if (last.text) void send({ cmd: "find", query: last, forward: true });
      requestAnimationFrame(select);
    });
    return () => {
      offResult();
      offFocus();
    };
  }, []);

  if (!query) return <div className="find" />;

  const search = (next: FindQuery) => {
    setQuery(next);
    if (!next.text) setResult(null);
    void send({ cmd: "find", query: next, forward: true });
  };
  const step = (forward: boolean) => void send({ cmd: "find", query, forward, next: true });
  // Enter and Esc that end a composition (Japanese, Chinese input) are the
  // input method's.
  const onTextKey = (e: KeyboardEvent) => {
    if (e.key !== "Enter" || e.nativeEvent.isComposing) return;
    e.preventDefault();
    step(!e.shiftKey);
  };
  const onKey = (e: KeyboardEvent) => {
    if (e.key !== "Escape" || e.nativeEvent.isComposing) return;
    e.preventDefault();
    void send({ cmd: "find_close" });
  };

  const shown = query.text && result ? result : null;
  const none = !!shown && (shown.count === 0 || !!shown.error);
  const count = !shown
    ? ""
    : shown.error
      ? t("page.find.invalid")
      : t(shown.capped ? "page.find.matches_capped" : "page.find.matches", { active: shown.active, total: shown.count });
  return (
    <div className="find" onKeyDown={onKey}>
      <input
        ref={input}
        value={query.text}
        placeholder={t("page.find.placeholder")}
        aria-label={t("page.find.title")}
        spellCheck={false}
        onChange={(e) => search({ ...query, text: e.target.value })}
        onKeyDown={onTextKey}
      />
      <span className="find-count" data-none={none || undefined} title={shown?.error ?? undefined}>
        {count}
      </span>
      {OPTIONS.map(({ key, label, Icon }) => (
        <button key={key} className="ib sm" aria-pressed={query[key]} aria-label={label} title={label} onMouseDown={keepFocus} onClick={() => search({ ...query, [key]: !query[key] })}>
          <Icon />
        </button>
      ))}
      <span className="find-sep" />
      <button className="ib sm" disabled={!shown?.count} aria-label={t("page.find.previous", { keys: keyLabel("⇧↩", "Shift+Enter") })} title={t("page.find.previous", { keys: keyLabel("⇧↩", "Shift+Enter") })} onMouseDown={keepFocus} onClick={() => step(false)}>
        <ChevronUp />
      </button>
      <button className="ib sm" disabled={!shown?.count} aria-label={t("page.find.next", { keys: keyLabel("↩", "Enter") })} title={t("page.find.next", { keys: keyLabel("↩", "Enter") })} onMouseDown={keepFocus} onClick={() => step(true)}>
        <ChevronDown />
      </button>
      <button className="ib sm" aria-label={t("page.find.close")} title={t("page.find.close")} onClick={() => void send({ cmd: "find_close" })}>
        <Close />
      </button>
    </div>
  );
}
