import type { Change, GraphLink, GraphNode } from "./api";

type Nodes = (GraphNode & { change?: Change })[];
type Links = (GraphLink & { change?: Change })[];

/** A graph on the screen. The blocks of a review or a design say how they change. */
export type ShownGraph = { nodes: Nodes; links: Links };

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
