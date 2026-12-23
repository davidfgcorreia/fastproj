import type { Change, Design, DesignBlock, Graph, GraphNode, LinkKind, NodeKind } from "../api";
import { flows, OTHER, SHARED } from "../flows";
import type { ShownGraph } from "../simplify";

export type DrawnKind = Exclude<NodeKind, "module">;
export type DesignLink = Design["links"][number];
export const KINDS: DrawnKind[] = ["page", "component", "endpoint", "table"];

type Rule = { hint: string; example: string; format: RegExp; fresh: (count: string) => string };
export const NAMES: Record<DrawnKind, Rule> = {
  page: { hint: "The address, starting with /", example: "/totals", format: /^\/\S*$/, fresh: (n) => `/new-page${n}` },
  component: { hint: "The name in the code, starting with a capital", example: "TotalsChart", format: /^[A-Z]\w*$/, fresh: (n) => `NewComponent${n}` },
  endpoint: { hint: "The method and the path", example: "GET /api/totals", format: /^(GET|POST|PUT|PATCH|DELETE) \/\S*$/, fresh: (n) => `GET /new${n}` },
  table: { hint: "The name in the database", example: "orders", format: /^\w+$/, fresh: (n) => `new_table${n}` },
};

const LINKS: Partial<Record<`${NodeKind}>${NodeKind}`, LinkKind[]>> = {
  "page>component": ["renders"],
  "component>component": ["renders"],
  "page>endpoint": ["http"],
  "component>endpoint": ["http"],
  "endpoint>endpoint": ["http"],
  "endpoint>table": ["reads", "writes"],
};

export const linkKinds = (from: NodeKind, to: NodeKind): LinkKind[] => LINKS[`${from}>${to}`] ?? [];
export const idOf = (block: { kind: NodeKind; label: string }) => `${block.kind}:${block.label}`;
export const sameLink = (a: DesignLink, b: DesignLink) => a.from === b.from && a.to === b.to && a.kind === b.kind;

const kindOf = (id: string) => id.slice(0, id.indexOf(":")) as NodeKind;

/** Data flows one way between two kinds, so the direction of the drag does not matter. */
export function connect(design: Design, graph: Graph, a: string, b: string): Design {
  if (a === b) return design;
  const isForward = linkKinds(kindOf(a), kindOf(b)).length > 0;
  const kind = (isForward ? linkKinds(kindOf(a), kindOf(b)) : linkKinds(kindOf(b), kindOf(a)))[0];
  if (!kind) return design;
  const link = isForward ? { from: a, to: b, kind } : { from: b, to: a, kind };
  const exists = [...design.links, ...graph.links].some((other) => sameLink(other, link));
  return exists ? design : { ...design, links: [...design.links, link] };
}

/** Why two blocks cannot be connected, in words that say what to do instead. */
export function refusal(a: string, b: string): string {
  const name = (id: string) => id.slice(id.indexOf(":") + 1);
  const kinds = [kindOf(a), kindOf(b)];
  if (linkKinds(kinds[0]!, kinds[1]!).length + linkKinds(kinds[1]!, kinds[0]!).length > 0) return "These two are connected already.";
  if (kinds.every((kind) => kind === "table")) return "Tables have no links on this map. Say in one of them what it keeps about the other.";
  if (kinds.every((kind) => kind === "page")) return "A page does not hold another page. Connect both to a component that they share.";
  const [screen, table] = kinds[0] === "table" ? [b, a] : [a, b];
  return `A screen reaches a table through an endpoint. Connect ${name(screen)} to an endpoint, and the endpoint to ${name(table)}.`;
}

/** The blocks that are new or different in another version of the design. */
export function differs(old: Design, now: Design): string[] {
  const known = new Map(old.blocks.map((block) => [idOf(block), JSON.stringify(block)]));
  return now.blocks.filter((block) => known.get(idOf(block)) !== JSON.stringify(block)).map(idOf);
}

/** The row that most of these blocks are in. */
export function usualRow(rows: ReadonlyMap<string, string>, blocks: string[]): string {
  const counts = new Map<string, number>();
  for (const id of blocks) { const row = rows.get(id); if (row && row !== SHARED && row !== OTHER) counts.set(row, (counts.get(row) ?? 0) + 1); }
  return [...counts].sort(([, a], [, b]) => b - a)[0]?.[0] ?? "";
}

const EMPTY = { purpose: "", inputs: "", outputs: "", rules: [], acceptance: [], promises: [] };

/** Adds a block that is not in the code yet. It gets a name that is still free. */
export function addBlock(design: Design, graph: Graph, kind: DrawnKind, flow: string): { design: Design; id: string } {
  const taken = new Set([...graph.nodes.map((node) => node.id), ...design.blocks.map(idOf)]);
  let count = 1;
  const name = () => NAMES[kind].fresh(count === 1 ? "" : String(count));
  while (taken.has(`${kind}:${name()}`)) count += 1;
  const block: DesignBlock = { kind, label: name(), flow, ...EMPTY };
  return { design: { ...design, blocks: [...design.blocks, block] }, id: idOf(block) };
}

/** Says that a block in the code has to change. */
export const changeBlock = (design: Design, { kind, label }: GraphNode): Design =>
  ({ ...design, blocks: [...design.blocks, { kind, label, flow: "", ...EMPTY }] });

export function removeBlock(design: Design, graph: Graph, id: string): Design {
  const isInCode = graph.nodes.some((node) => node.id === id);
  return {
    ...design,
    blocks: design.blocks.filter((block) => idOf(block) !== id),
    links: design.links.filter((link) => isInCode || (link.from !== id && link.to !== id)),
  };
}

/** Changes a block. Its links follow when it gets another name. */
export function editBlock(design: Design, id: string, change: Partial<DesignBlock>): Design {
  const blocks = design.blocks.map((block) => (idOf(block) === id ? { ...block, ...change } : block));
  const old = design.blocks.find((block) => idOf(block) === id);
  const now = old ? idOf({ ...old, ...change }) : id;
  const follow = (end: string) => (end === id ? now : end);
  return { ...design, blocks, links: design.links.map((link) => ({ ...link, from: follow(link.from), to: follow(link.to) })) };
}

/** Why a name cannot be used, or nothing. */
export function nameProblem(design: Design, graph: Graph, id: string, label: string): string | undefined {
  const kind = kindOf(id) as DrawnKind;
  const { hint, example, format } = NAMES[kind];
  if (!format.test(label)) return `${hint}, such as ${example}.`;
  const next = `${kind}:${label}`;
  const isTaken = next !== id && (graph.nodes.some((node) => node.id === next) || design.blocks.some((block) => idOf(block) === next));
  return isTaken ? `There is already a ${kind} called ${label}.` : undefined;
}

/** The graph as it will be, with what the design adds and changes. */
export function planned(graph: Graph, design: Design): ShownGraph {
  const drawn = new Map(design.blocks.map((block) => [idOf(block), block]));
  const inCode = new Set(graph.nodes.map((node) => node.id));
  const added = design.blocks.filter((block) => !inCode.has(idOf(block))).map((block) => ({
    id: idOf(block), kind: block.kind, label: block.label, flow: block.flow, language: "new", location: { file: "", line: 0 }, end: 0, change: "to-add" as Change,
  }));
  // A planned link must not move what exists to another row.
  const rows = flows(graph);
  const nodes = graph.nodes.map((node) => ({ ...node, flow: rows.get(node.id), ...(drawn.has(node.id) && { change: "to-change" as Change }) }));
  const known = new Set([...inCode, ...added.map((node) => node.id)]);
  const links = design.links.filter((link) => known.has(link.from) && known.has(link.to) && !graph.links.some((other) => sameLink(other, link)))
    .map((link) => ({ ...link, certainty: "proven" as const, evidence: [], change: "to-add" as Change }));
  return { ...graph, nodes: [...nodes, ...added], links: [...graph.links, ...links] };
}
