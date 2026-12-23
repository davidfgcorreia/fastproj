import type { GraphLink } from "./api";
import type { ShownGraph } from "./simplify";

/** A way from one block to another, along the links between them. */
export type Trail = GraphLink[];
/** Where a trail can start. `does` says what the page does with a table that was chosen. */
export type Start = { key: string; id: string; does?: "reads" | "writes"; trail: Trail };
/** What the user does with it. */
export type Deed = "see" | "create" | "change" | "remove" | "other";
/** Where a trail can end. The same table can be read and written, in different code. */
export type End = { key: string; id: string; does: "reads" | "writes" | "requests"; deed: Deed; /** The endpoint it goes through. */ via: string; trail: Trail };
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
const DEEDS: Record<string, Deed> = { GET: "see", POST: "create", PUT: "change", PATCH: "change", DELETE: "remove" };
const WORDS: Record<Exclude<Deed, "other">, RegExp> = { see: /list|view|show|table|detail/i, create: /build|add|create|new|sign ?up|register/i, change: /edit|update|change|rename|settings/i, remove: /delete|remove|trash/i };
/** `Menu (settings/members)` without the place that tells it from other components called `Menu`. */
export const bareName = (label: string) => label.replace(/ \(.*\)$/, "");
/** The parts of a name, without what every name has: `ItemsTable` is about items. */
const partsOf = (id: string) => new Set((bareName(id.slice(id.indexOf(":") + 1)).match(/[A-Z]?[a-z]+|[A-Z]+/g) ?? []).map((part) => part.toLowerCase().replace(/s$/, "")).filter((part) => part.length > 2 && part !== "api"));

/** How well an end fits the name of the block the trail is about. */
function fit(id: string, { id: table, via, deed }: Pick<End, "id" | "via" | "deed">): number {
  const own = partsOf(id);
  const shared = [...partsOf(via), ...partsOf(table)].filter((part) => own.has(part)).length;
  // "Create" alone fits everything that can be created.
  return shared === 0 ? 0 : shared * 2 + (deed !== "other" && WORDS[deed].test(id) ? 3 : 0);
}
/** Whether a block that is named after something, such as `CreateLinkButton`, is about what is at this end. */
export const fitsName = (id: string, end: End) => kindOf(id) !== "component" || end.via === "" || fit(id, end) > 0;

export function trailsOf({ links }: ShownGraph, id: string): Trails {
  // What a login check reads is not what a page is about.
  const own = links.filter((link) => !link.shared && link.change !== "removed" && link.kind !== "imports");
  const [below, above] = [neighbours(own, "from"), neighbours(own, "to")];
  const pages = (next: (id: string) => GraphLink[], does?: Start["does"]): Start[] => (
    [...walk(id, next, "from")].flatMap(([id, trail]) => (kindOf(id) === "page" ? [{ key: `${does ?? ""} ${id}`, id, does, trail }] : []))
  );
  const ends = new Map<string, End>();
  const add = (to: string, does: End["does"], via: string, trail: Trail) => {
    const key = `${does} ${via} ${to}`;
    const verb = /^endpoint:([A-Z]+) /.exec(via)?.[1] ?? "";
    if (!ends.has(key)) ends.set(key, { key, id: to, does, deed: DEEDS[verb] ?? "other", via, trail });
  };
  if (kindOf(id) === "table") {
    // Reading and writing it is done by different code.
    const starts = (["reads", "writes"] as const).flatMap((does) => pages((other) => above(other).filter(({ kind }) => other !== id || kind === does), does));
    return { starts, ends: [{ key: id, id, does: "reads", deed: "see", via: "", trail: [] }] };
  }
  for (const [block, trail] of walk(id, below, "to")) {
    if (kindOf(block) !== "endpoint") continue;
    const data = below(block).filter((link) => link.kind === "reads" || link.kind === "writes");
    for (const link of data) add(link.to, link.kind === "reads" ? "reads" : "writes", block, [...trail, link]);
    if (data.length === 0 && !below(block).some(({ kind }) => kind === "http")) add(block, "requests", block, trail);
  }
  const order = { reads: 0, writes: 0, requests: 1 };
  // A deed that writes is about what it writes. What it reads on the way is a detail.
  const isDetail = ({ deed, does }: End) => (does === "reads" && deed !== "see" && deed !== "other" ? 1 : 0);
  return { starts: pages(above), ends: [...ends.values()].sort((a, b) => fit(id, b) - fit(id, a) || order[a.does] - order[b.does] || isDetail(a) - isDetail(b) || a.trail.length - b.trail.length || a.key.localeCompare(b.key)) };
}

/** What is on the same screen as a block and does what the name of the block says: `CreateLinkButton` only opens a `LinkBuilder`. */
export type Near = { id: string; end: End };
export function nearTo(graph: ShownGraph, id: string): Near[] {
  const shown = graph.links.filter(({ kind, change }) => kind === "renders" && change !== "removed");
  const parents = new Set(shown.filter(({ to }) => to === id).map(({ from }) => from));
  const beside = new Set(shown.filter(({ from, to }) => parents.has(from) && to !== id).map(({ to }) => to));
  const found = [...beside].flatMap((other): Near[] => {
    const end = trailsOf(graph, other).ends.filter((end) => end.via !== "").sort((a, b) => fit(id, b) - fit(id, a))[0];
    return end && fit(id, end) > 0 ? [{ id: other, end }] : [];
  });
  // `POST /api/links` is more about a link than `POST /api/links/:id/transfer`.
  return found.sort((a, b) => fit(id, b.end) - fit(id, a.end) || a.end.via.length - b.end.via.length || a.end.trail.length - b.end.trail.length).slice(0, 3);
}

/** A page that goes all the way to the data and is quickly explained. `isLiked` is what makes one page better than another. */
export function exampleOf(graph: ShownGraph, isLiked: (page: string) => boolean): Trail | undefined {
  const rate = (page: string, end: End) => (isLiked(page) ? 4 : 0) + fit(page, end) + (end.does === "requests" ? -6 : 0) + (end.deed === "see" ? 4 : 0) - Math.abs(end.trail.length - 3);
  const found = graph.nodes.filter(({ kind }) => kind === "page").flatMap(({ id }) => trailsOf(graph, id).ends.map((end) => ({ trail: end.trail, rate: rate(id, end) })));
  return found.filter(({ trail }) => trail.length > 0).sort((a, b) => b.rate - a.rate)[0]?.trail;
}

/** The blocks of a trail in order. `id` is the one it is about, for a trail with no links. */
export const blocksOn = (trail: Trail, id: string) => (trail[0] ? [trail[0].from, ...trail.map(({ to }) => to)] : [id]);
