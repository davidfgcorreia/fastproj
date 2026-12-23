import type { ShownGraph } from "./simplify";
import { bareName } from "./trail";

/** What a page asks the server for, as the code says it. This is not a time. */
export type Weight = { id: string; page: string; asks: string[]; /** What only a window on the page asks for, once somebody opens it. */ later: string[]; tables: number };

/** `ExportLinksModal` and `EditFolderSheetContent` show nothing until they are opened. */
const isOpenedLater = (id: string) => id.startsWith("component:") && /(Modal|Dialog|Sheet|Drawer)(Inner|Content)?$/.test(bareName(id));

/** Every page with the data it reads, the one that asks for the most first. */
export function weightsOf({ nodes, links }: ShownGraph): Weight[] {
  const below = new Map<string, { to: string; kind: string; in_dialog?: true }[]>();
  // What a login check reads is the same for all pages.
  for (const link of links) if (!link.shared && link.kind !== "imports") below.set(link.from, [...(below.get(link.from) ?? []), link]);
  const reached = (start: string[], isAtOnce: boolean) => {
    const [seen, asks, tables, left] = [new Set(start), new Set<string>(), new Set<string>(), new Set<string>()];
    // A set visits what is added to it while it is read.
    for (const block of seen) for (const { to, kind, in_dialog } of below.get(block) ?? []) {
      // What is sent when somebody presses a button does not slow down the page.
      if (kind === "http" && !to.startsWith("endpoint:GET ")) continue;
      if (kind === "http") asks.add(to.slice("endpoint:".length));
      if (kind === "reads") tables.add(to);
      if (kind !== "writes" && !to.startsWith("page:")) (isAtOnce && (in_dialog || isOpenedLater(to)) ? left : seen).add(to);
    }
    return { asks, tables, left };
  };
  const weigh = (id: string): Pick<Weight, "asks" | "later" | "tables"> => {
    const { asks, tables, left } = reached([id], true);
    const later = reached([...left], false).asks;
    return { asks: [...asks].sort(), later: [...later].filter((ask) => !asks.has(ask)).sort(), tables: tables.size };
  };
  return nodes.filter(({ kind }) => kind === "page").map(({ id, label }) => ({ id, page: label, ...weigh(id) }))
    .filter(({ asks, tables }) => asks.length + tables > 0).sort((a, b) => b.asks.length - a.asks.length || b.tables - a.tables || a.page.localeCompare(b.page));
}
