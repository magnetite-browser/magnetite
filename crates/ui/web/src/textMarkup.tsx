// Texts with tags or React nodes (`rich`), and the markup any text may hold
// without the code passing it (docs/development/translating.md):
// <code>…</code>, a link to a page on the web or to a setting by name, and
// {more}, where "More about this" goes in a line of Settings. Apart from
// i18n.tsx so that loading the texts loads no bridge (which uses `t`).
//
//   rich("welcome.import", { b: (s) => <b>{s}</b> })   <b>tags</b> and placeholders become React nodes
//   rich("about.updates.unavailable")       the own markup needs nothing: <code>, <link:…>, <setting:…>, {more}
import { createContext, createElement, Fragment, useContext, type MouseEvent, type ReactNode } from "react";
import { send } from "./bridge";
import { formatNumber, raw, type RichArgs, type TextKey } from "./i18n";

/** Pages on the web a text links to by name, `<link:website>…</link>`: one address for every language. */
export const WEB_LINKS = {
  website: "https://magnetitebrowser.org",
  // As Cargo.toml's `repository`.
  repository: "https://github.com/magnetite-browser/magnetite",
  releases: "https://github.com/magnetite-browser/magnetite/releases",
} as const;

/**
 * Settings a text links to by name, `<setting:archive_after>…</setting>`,
 * and the Settings section each is in. The setting's row carries the name
 * (`anchor` on `Field`, `Toggle` or `Group`); its address is
 * magnetite://ui/settings#<name>, so a name is never a section's.
 */
export const SETTING_LINKS = {
  archive_after: "tabs",
} as const;

export type WebLinkName = keyof typeof WEB_LINKS;
export type SettingName = keyof typeof SETTING_LINKS;

const isKey = <T extends object>(of: T, name: string): name is Extract<keyof T, string> => Object.hasOwn(of, name);

/** Whether `name` is a setting a text can link to. */
export const isSettingName = (name: string): name is SettingName => isKey(SETTING_LINKS, name);

const settingAddress = (name: SettingName) => `magnetite://ui/settings#${name}`;

/** Opens a setting a text links to. The Settings page shows it in place; elsewhere it opens in a new tab. */
export const OpenSetting = createContext<(name: SettingName) => void>((name) => void send({ cmd: "new_tab", url: settingAddress(name) }));

/** The "More about this" link of the line around, for its `{more}` (`Hint` in settings/fields.tsx); none outside such a line. */
export const MoreLink = createContext<ReactNode>(null);

function More() {
  return useContext(MoreLink);
}

/** A link that `go` follows instead of the page: a magnetite://ui page is no place to load another. */
function TextLink({ href, go, children }: { href: string; go: () => void; children: ReactNode }) {
  const click = (e: MouseEvent) => {
    e.preventDefault();
    go();
  };
  // A middle click too: the engine would refuse a page's new tab for a magnetite:// address.
  return <a className="text-link" href={href} onClick={click} onAuxClick={(e) => e.button === 1 && click(e)}>{children}</a>;
}

function SettingLink({ name, children }: { name: SettingName; children: ReactNode }) {
  const open = useContext(OpenSetting);
  return <TextLink href={settingAddress(name)} go={() => open(name)}>{children}</TextLink>;
}

/** What a tag of the texts' own markup wraps its part in: `code`, `link:<name>`, `setting:<name>`; undefined for any other tag. */
function ownTag(tag: string, inner: ReactNode): ReactNode | undefined {
  const [kind, name = ""] = tag.split(":");
  if (tag === "code") return <code className="text-code">{inner}</code>;
  if (kind === "link" && isKey(WEB_LINKS, name)) {
    const url = WEB_LINKS[name];
    return <TextLink href={url} go={() => void send({ cmd: "new_tab", url })}>{inner}</TextLink>;
  }
  if (kind === "setting" && isSettingName(name)) return <SettingLink name={name}>{inner}</SettingLink>;
  return undefined;
}

/** What a placeholder of the texts' own markup stands for: `{more}`; undefined for any other. */
function ownPlaceholder(name: string): ReactNode | undefined {
  return name === "more" ? <More /> : undefined;
}

/**
 * A text whose placeholders are React nodes, or with `<tag>…</tag>` parts
 * each given by a function: links, bold words, keys. The texts' own markup
 * (`<code>`, `<link:name>`, `<setting:name>`, `{more}`) needs no value; a
 * tag nothing gives shows only what it wraps.
 */
export function rich<K extends TextKey>(key: K, ...[values]: RichArgs<K>): ReactNode {
  const vals: Record<string, ReactNode | ((inner: ReactNode) => ReactNode)> = values ?? {};
  const text = raw(key, vals.count);
  const tokens = text.split(/(\{\w+\}|<\/?\w+(?::\w+)?>)/).filter(Boolean);
  let at = 0;
  const fill = (name: string): ReactNode => {
    const value = vals[name];
    if (value === undefined || typeof value === "function") return ownPlaceholder(name) ?? `{${name}}`;
    return typeof value === "number" ? formatNumber(value) : value;
  };
  const wrap = (tag: string, inner: ReactNode): ReactNode => {
    const given = vals[tag];
    return typeof given === "function" ? given(inner) : ownTag(tag, inner) ?? inner;
  };
  /** The nodes up to the closing tag `until` (`link` for `<link:website>`), or to the end. */
  const nodes = (until?: string): ReactNode[] => {
    const out: ReactNode[] = [];
    while (at < tokens.length) {
      const token = tokens[at++] ?? "";
      const placeholder = /^\{(\w+)\}$/.exec(token)?.[1];
      const open = /^<((\w+)(?::\w+)?)>$/.exec(token);
      const close = /^<\/(\w+)>$/.exec(token)?.[1];
      if (close !== undefined && close === until) return out;
      if (placeholder !== undefined) out.push(fill(placeholder));
      else if (open?.[1] && open[2]) out.push(wrap(open[1], createElement(Fragment, null, ...nodes(open[2]))));
      else out.push(token);
    }
    return out;
  };
  return createElement(Fragment, null, ...nodes());
}
