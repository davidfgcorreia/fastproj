import ELK from "elkjs/lib/elk.bundled.js";

export type Size = { width: number; height: number };
export type Box = Size & { x: number; y: number };
export const NODE: Size = { width: 230, height: 62 };

const elk = new ELK();

/** Places blocks in columns from left to right, in the direction data is requested. */
export async function layout(
  nodes: (Size & { id: string })[],
  links: { from: string; to: string }[],
): Promise<Map<string, Box>> {
  const placed = await elk.layout({
    id: "root",
    layoutOptions: {
      "elk.algorithm": "layered",
      "elk.direction": "RIGHT",
      "elk.spacing.nodeNode": "28",
      "elk.layered.spacing.nodeNodeBetweenLayers": "120",
    },
    children: nodes.map(({ id, width, height }) => ({ id, width, height })),
    edges: links.map((link, index) => ({ id: String(index), sources: [link.from], targets: [link.to] })),
  });
  return new Map(placed.children?.map(
    (node) => [node.id, { x: node.x ?? 0, y: node.y ?? 0, width: node.width ?? 0, height: node.height ?? 0 }],
  ));
}
