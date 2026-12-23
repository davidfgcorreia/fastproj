import type { GraphLink } from "./api";
import type { ShownGraph } from "./simplify";

/** A way from one block to another, along the links between them. */
export type Trail = GraphLink[];
/** Where a trail can start. `does` says what the page does with a table that was chosen. */
export type Start = { key: string; id: string; does?: "reads" | "writes"; trail: Trail };
/** Where a trail can end. The same table can be read and written, in different code. */
export type End = { key: string; id: string; does: "reads" | "writes" | "requests"; trail: Trail };
/** Every page above a block and everything below it, each with the shortest way there. */
export type Trails = { starts: Start[]; ends: End[] };

function neighbours(links: GraphLink[], side: "from" | "to") {
  const found = new Map<string, GraphLink[]>();
  for (const link of links) {
    const known = found.get(link[side]);
    if (known) known.push(link);
    else found.set(link[side], [link]);
  }
  return (id: string) => found.get(id) ?? [];
}

/** The shortest trail to each block that can be reached. */
function walk(start: string, next: (id: string) => GraphLink[], end: "from" | "to") {
  const trails = new Map<string, Trail>([[start, []]]);
  // A map visits what is added to it while it is read.
  for (const [id, trail] of trails) {
    for (const link of next(id)) if (!trails.has(link[end])) trails.set(link[end], end === "to" ? [...trail, link] : [link, ...trail]);
  }
  return trails;
}

const kindOf = (id: string) => id.slice(0, id.indexOf(":"));

export function trailsOf({ links }: ShownGraph, id: string): Trails {
  // What a login check reads is not what a page is about.
  const own = links.filter((link) => !link.shared && link.change !== "removed" && link.kind !== "imports");
  const [below, above] = [neighbours(own, "from"), neighbours(own, "to")];
  const pages = (next: (id: string) => GraphLink[], does?: Start["does"]): Start[] => (
    [...walk(id, next, "from")].flatMap(([id, trail]) => (kindOf(id) === "page" ? [{ key: `${does ?? ""} ${id}`, id, does, trail }] : []))
  );
  const ends = new Map<string, End>();
  const add = (id: string, does: End["does"], trail: Trail) => {
    const key = `${does} ${id}`;
    if (!ends.has(key)) ends.set(key, { key, id, does, trail });
  };
  if (kindOf(id) === "table") {
    // Reading and writing it is done by different code.
    const starts = (["reads", "writes"] as const).flatMap((does) => pages((other) => above(other).filter(({ kind }) => other !== id || kind === does), does));
    return { starts, ends: [{ key: id, id, does: "reads", trail: [] }] };
  }
  for (const [block, trail] of walk(id, below, "to")) {
    if (kindOf(block) !== "endpoint") continue;
    const data = below(block).filter((link) => link.kind === "reads" || link.kind === "writes");
    for (const link of data) add(link.to, link.kind === "reads" ? "reads" : "writes", [...trail, link]);
    if (data.length === 0 && !below(block).some(({ kind }) => kind === "http")) add(block, "requests", trail);
  }
  const order = { reads: 0, writes: 0, requests: 1 };
  return { starts: pages(above), ends: [...ends.values()].sort((a, b) => order[a.does] - order[b.does] || a.trail.length - b.trail.length || a.key.localeCompare(b.key)) };
}

/** The blocks of a trail in order. `id` is the one it is about, for a trail with no links. */
export const blocksOn = (trail: Trail, id: string) => (trail[0] ? [trail[0].from, ...trail.map(({ to }) => to)] : [id]);
