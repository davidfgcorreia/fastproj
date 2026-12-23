import type { ShownGraph } from "./simplify";

/** What a page asks the server for, as the code says it. This is not a time. */
export type Weight = { id: string; page: string; asks: string[]; tables: number };

/** Every page with the data it reads, the one that asks for the most first. */
export function weightsOf({ nodes, links }: ShownGraph): Weight[] {
  const below = new Map<string, { to: string; kind: string }[]>();
  // What a login check reads is the same for all pages.
  for (const link of links) if (!link.shared && link.kind !== "imports") below.set(link.from, [...(below.get(link.from) ?? []), link]);
  const weigh = (id: string): Pick<Weight, "asks" | "tables"> => {
    const [seen, asks, tables] = [new Set([id]), new Set<string>(), new Set<string>()];
    // A set visits what is added to it while it is read.
    for (const block of seen) for (const { to, kind } of below.get(block) ?? []) {
      // What is sent when somebody presses a button does not slow down the page.
      if (kind === "http" && !to.startsWith("endpoint:GET ")) continue;
      if (kind === "http") asks.add(to.slice("endpoint:".length));
      if (kind === "reads") tables.add(to);
      if (kind !== "writes" && !to.startsWith("page:")) seen.add(to);
    }
    return { asks: [...asks].sort(), tables: tables.size };
  };
  return nodes.filter(({ kind }) => kind === "page").map(({ id, label }) => ({ id, page: label, ...weigh(id) }))
    .filter(({ asks, tables }) => asks.length + tables > 0).sort((a, b) => b.asks.length - a.asks.length || b.tables - a.tables || a.page.localeCompare(b.page));
}
