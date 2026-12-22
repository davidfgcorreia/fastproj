import type { Change, GraphLink, GraphNode } from "./api";

type Nodes = (GraphNode & { change?: Change })[];
type Links = (GraphLink & { change?: Change })[];

/** The components that only draw something: no request starts in them or in anything they render. */
export function visualOnly({ nodes, links }: { nodes: Nodes; links: Links }): Set<string> {
  const renderedBy = new Map<string, string[]>();
  for (const link of links) {
    if (link.kind === "renders") renderedBy.set(link.to, [...(renderedBy.get(link.to) ?? []), link.from]);
  }
  const useful = new Set<string>();
  const queue = [
    ...links.filter((link) => link.kind !== "renders").map((link) => link.from),
    // A reviewer has to see everything that changed.
    ...nodes.filter((node) => node.change && node.change !== "same").map((node) => node.id),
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
