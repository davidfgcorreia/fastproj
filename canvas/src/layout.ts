import ELK from "elkjs/lib/elk.bundled.js";
import type { Graph } from "./api";

export const NODE = { width: 230, height: 62 };
export type Positions = Map<string, { x: number; y: number }>;

const elk = new ELK();

/** Places blocks in columns from left to right, in the direction data is requested. */
export async function layout(graph: Graph): Promise<Positions> {
  const placed = await elk.layout({
    id: "root",
    layoutOptions: {
      "elk.algorithm": "layered",
      "elk.direction": "RIGHT",
      "elk.spacing.nodeNode": "28",
      "elk.layered.spacing.nodeNodeBetweenLayers": "120",
    },
    children: graph.nodes.map((node) => ({ id: node.id, ...NODE })),
    edges: graph.links.map((link, index) => ({ id: String(index), sources: [link.from], targets: [link.to] })),
  });
  return new Map(placed.children?.map((node) => [node.id, { x: node.x ?? 0, y: node.y ?? 0 }]));
}
