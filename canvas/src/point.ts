import type { GraphNode, PointedAt } from "./api";
import { type ShownGraph, visualOnly } from "./simplify";
import { bareName } from "./trail";

/**
 * The components of the project that are around what was chosen, the nearest first. Those of libraries are not on the map.
 * Ones that only draw, such as a button that all pages share, come last. A change there would show everywhere.
 */
export function componentsOf(pick: PointedAt, graph: ShownGraph): GraphNode[] {
  const shared = visualOnly(graph);
  const rank = (node: GraphNode) => (shared.has(node.id) ? pick.components.length : 0) + pick.components.indexOf(bareName(node.label));
  return graph.nodes.filter((node) => node.kind === "component" && pick.components.includes(bareName(node.label))).sort((a, b) => rank(a) - rank(b));
}

/** What the agent is told about the place, after what the user wrote. */
export function describePick(pick: PointedAt, component: GraphNode | undefined, around: GraphNode[]): string {
  const place = ({ label, location }: GraphNode) => `${label} in ${location.file}:${location.line}`;
  const depth = ({ label }: GraphNode) => pick.components.indexOf(label);
  const inner = component && around.filter((other) => depth(other) < depth(component)).sort((a, b) => depth(a) - depth(b))[0];
  return [
    "The user pointed at this in the running app:",
    `- Page: ${pick.path}`,
    `- Element: ${pick.markup}`,
    ...(pick.text ? [`- Its text: "${pick.text}"`] : []),
    ...(component ? [`- It is probably in the component ${place(component)}`] : []),
    ...(inner ? [`- It is drawn by ${place(inner)}. Other places may use that too, so do not change it for them unless the user asks for that`] : []),
  ].join("\n");
}

/** A short name for the task: the first sentence, cut between words. */
export function titleOf(wish: string): string {
  const first = wish.trim().split(/\n|[.!?](?:\s|$)/)[0]?.trim() ?? "";
  if (first.length <= 60) return first;
  return `${first.slice(0, 58).replace(/\s+\S*$/, "")}…`;
}
