// The markup any text may hold without the code passing it (`rich` in
// i18n.tsx; docs/development/translating.md): <code>…</code>, a link to a
// page on the web or to a setting by name, and {more}, where "More about
// this" goes in a line of Settings.
import { createContext, useContext, type MouseEvent, type ReactNode } from "react";
import { send } from "./bridge";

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
  return <a className="text-link" href={href} onClick={click}>{children}</a>;
}

function SettingLink({ name, children }: { name: SettingName; children: ReactNode }) {
  const open = useContext(OpenSetting);
  return <TextLink href={settingAddress(name)} go={() => open(name)}>{children}</TextLink>;
}

/** What a tag of the texts' own markup wraps its part in: `code`, `link:<name>`, `setting:<name>`; undefined for any other tag. */
export function ownTag(tag: string, inner: ReactNode): ReactNode | undefined {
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
export function ownPlaceholder(name: string): ReactNode | undefined {
  return name === "more" ? <More /> : undefined;
}
