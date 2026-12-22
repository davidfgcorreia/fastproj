import type { Change, GraphLink, GraphNode } from "./api";

type Nodes = (GraphNode & { change?: Change })[];
type Links = (GraphLink & { change?: Change })[];

export const hasChanged = ({ change }: { change?: Change }) => change !== undefined && change !== "same";

/** The components that only draw something: no request starts in them or in anything they render, and they are not in `kept`. */
export function visualOnly({ nodes, links }: { nodes: Nodes; links: Links }, kept: string[] = []): Set<string> {
  const renderedBy = new Map<string, string[]>();
  for (const link of links) {
    if (link.kind === "renders") renderedBy.set(link.to, [...(renderedBy.get(link.to) ?? []), link.from]);
  }
  const useful = new Set<string>();
  const queue = [
    ...links.filter((link) => link.kind !== "renders").map((link) => link.from),
    // A reviewer has to see everything that changed.
    ...nodes.filter(hasChanged).map((node) => node.id),
    ...links.filter(hasChanged).flatMap((link) => [link.from, link.to]),
    ...kept,
  ];
  for (let id = queue.pop(); id !== undefined; id = queue.pop()) {
    if (useful.has(id)) continue;
    useful.add(id);
    queue.push(...(renderedBy.get(id) ?? []));
  }
  return new Set(nodes.filter((node) => node.kind === "component" && !useful.has(node.id)).map((node) => node.id));
}

export function without<G extends { nodes: Nodes; links: Links }>(graph: G, hidden: Set<string>): G {
  return {
    ...graph,
    nodes: graph.nodes.filter((node) => !hidden.has(node.id)),
    links: graph.links.filter((link) => !hidden.has(link.from) && !hidden.has(link.to)),
  };
}

/** Leaves out links that a common function makes, such as a login check. Links that changed stay. */
export function withoutShared<G extends { links: Links }>(graph: G): G {
  return { ...graph, links: graph.links.filter((link) => !link.shared || hasChanged(link)) };
}

/** What leads to `starts` and what they lead to, nearest first, up to about `limit` blocks. */
export function around<G extends { nodes: Nodes; links: Links }>(graph: G, starts: string[], limit: number): G {
  const forward = new Map<string, string[]>();
  const back = new Map<string, string[]>();
  for (const { from, to } of graph.links) {
    forward.set(from, [...(forward.get(from) ?? []), to]);
    back.set(to, [...(back.get(to) ?? []), from]);
  }
  const existing = new Set(graph.nodes.map((node) => node.id));
  const kept = new Set(starts.filter((id) => existing.has(id)));
  // Each direction is followed on its own. Turning around at a table would lead to the whole app.
  let ends = [...kept].flatMap((id) => [{ id, next: forward }, { id, next: back }]);
  const seen = new Map([[forward, new Set(kept)], [back, new Set(kept)]]);
  while (ends.length > 0) {
    const step: typeof ends = [];
    for (const { id, next } of ends) {
      for (const other of next.get(id) ?? []) {
        if (seen.get(next)?.has(other)) continue;
        seen.get(next)?.add(other);
        step.push({ id: other, next });
      }
    }
    for (const { id } of step) if (kept.size < limit) kept.add(id);
    ends = kept.size < limit ? step : [];
  }
  return {
    ...graph,
    nodes: graph.nodes.filter((node) => kept.has(node.id)),
    links: graph.links.filter((link) => kept.has(link.from) && kept.has(link.to)),
  };
}
