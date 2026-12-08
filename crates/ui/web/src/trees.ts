import type { TabItem } from "./bridge";

/**
 * Where a Today tab stands in its tree (docs/spec/sidebar.md, "Trees"):
 * how deep, how many tabs its branch holds and how many of those a
 * collapse hides, and whether a collapsed tab above it hides its row.
 */
export interface TreePlace {
  depth: number;
  branch: number;
  folded: number;
  hidden: boolean;
}

/**
 * The places of the tabs of `today`. A tab's branch follows it in the list
 * (the app keeps it so), so one pass finds them. `shown`: tabs that keep
 * their row under a collapsed tab (the pages on screen).
 */
export function treePlaces(today: readonly TabItem[], shown: ReadonlySet<string> = new Set()): Map<string, TreePlace> {
  const places = new Map<string, TreePlace>();
  // The tabs above the current one in its tree, the nearest last.
  const above: { tab: TabItem; place: TreePlace }[] = [];
  for (const tab of today) {
    while (above.length > 0 && above.at(-1)?.tab.id !== tab.tree_parent) above.pop();
    const hidden = !shown.has(tab.id) && above.some((a) => a.tab.collapsed);
    const place = { depth: above.length, branch: 0, folded: 0, hidden };
    for (const a of above) {
      a.place.branch++;
      if (hidden) a.place.folded++;
    }
    places.set(tab.id, place);
    above.push({ tab, place });
  }
  return places;
}

/** The ids of the tabs in the branch of `today[at]`. */
export function branchIds(today: readonly TabItem[], at: number, places: Map<string, TreePlace>): string[] {
  const id = today[at]?.id;
  const n = (id && places.get(id)?.branch) || 0;
  return today.slice(at + 1, at + 1 + n).map((t) => t.id);
}

/** Whether the links of Today tab `tab` grow a tree below it, as `AppState::grows_tree` decides. */
export function growsTree(tab: TabItem, linkTrees: boolean): boolean {
  return tab.tree ?? (!!tab.tree_parent || linkTrees);
}

/** How far a row at `depth` is indented: as far as the tabs of a folder that deep. */
export function treeIndent(depth: number): number {
  let px = 0;
  for (let d = 0; d < depth; d++) px += d < 2 ? 16 : 8;
  return px;
}
