import type { Change, GraphLink, GraphNode, NodeKind } from "./api";
import { type Column, COLUMN_NAMES, COLUMNS, flows, OTHER, SHARED } from "./flows";
import { type Box, layout, type Size } from "./layout";
import { hasChanged } from "./simplify";

/** A box with blocks in it. `place` says where it is, or what kind of blocks it has. */
export type Cell = Box & { id: string; name: string; kind: NodeKind; place: string; count: number };
/** `label` is the width of the part with its name. */
export type Row = Box & { id: string; name: string; label: number; count: number };
export type Matrix = {
  rows: Row[];
  columns: (Box & { id: string; column: Column })[];
  cells: Cell[];
  blocks: Map<string, Box>;
  cellOf: Map<string, string>;
};
/** Links between two cells, seen from far away. */
export type Bundle = { from: string; to: string; count: number; hasChanged: boolean };

const PADDING = 28;
/** Room for the name of a cell. */
const HEAD = 70;
const GAP = 60;
const COLUMN_HEAD = 90;
const LEAST: Size = { width: 260, height: 130 };

const cellId = (flow: string, column: Column) => `cell:${flow}:${column}`;

/** One row for each flow, one column for each kind of block, and the links of a cell inside of it. Empty cells are places to design in. */
export async function matrix(graph: { nodes: GraphNode[]; links: GraphLink[] }, sizeOf: (node: GraphNode) => Size, hasEmptyCells = false): Promise<Matrix> {
  const flowOf = flows(graph);
  const members = new Map<string, GraphNode[]>();
  const cellOf = new Map<string, string>();
  const counts = new Map<string, number>();
  for (const node of graph.nodes) {
    const flow = flowOf.get(node.id) ?? OTHER;
    const column = COLUMNS.find((column) => column === node.kind);
    if (!column) continue;
    const id = cellId(flow, column);
    members.set(id, [...(members.get(id) ?? []), node]);
    cellOf.set(node.id, id);
    counts.set(flow, (counts.get(flow) ?? 0) + 1);
  }
  const last = (flow: string) => [SHARED, OTHER].indexOf(flow);
  const names = [...counts.keys()].sort((a, b) => last(a) - last(b) || (counts.get(b) ?? 0) - (counts.get(a) ?? 0) || a.localeCompare(b));
  // Many rows make a map tall, so their boxes get wider.
  const shape = Math.min(8, Math.max(1.4, names.length / 7));
  const inside = new Map(await Promise.all([...members].map(async ([id, nodes]) => {
    const links = graph.links.filter((link) => link.from !== link.to && cellOf.get(link.from) === id && cellOf.get(link.to) === id);
    const boxes = await layout(nodes.map((node) => ({ id: node.id, ...sizeOf(node) })), links, shape);
    return [id, boxes] as const;
  })));
  const sizes = new Map([...inside].map(([id, boxes]) => {
    const all = [...boxes.values()];
    return [id, {
      width: Math.max(LEAST.width, ...all.map((box) => box.x + box.width)) + 2 * PADDING,
      height: Math.max(LEAST.height - HEAD, ...all.map((box) => box.y + box.height)) + HEAD + PADDING,
    }];
  }));

  const used = hasEmptyCells ? [...COLUMNS] : COLUMNS.filter((column) => names.some((flow) => members.has(cellId(flow, column))));
  const columns: Matrix["columns"] = [];
  const widths = new Map(used.map((column) => [column, Math.max(LEAST.width, ...names.map((flow) => sizes.get(cellId(flow, column))?.width ?? 0))]));
  // A column with little in it still has room for its names.
  const narrowest = 0.11 * [...widths.values()].reduce((sum, width) => sum + width, 0);
  for (const [column, width] of widths) widths.set(column, Math.max(width, narrowest));
  const label = Math.max(300, 0.14 * [...widths.values()].reduce((sum, width) => sum + width, 0));
  let x = label + GAP;
  for (const [column, width] of widths) {
    columns.push({ id: `column:${column}`, column, x, y: 0, width, height: COLUMN_HEAD });
    x += width + GAP;
  }
  // Seen from far away, the names of all rows and columns must still have room.
  const head = Math.max(COLUMN_HEAD, x * 0.03);
  for (const column of columns) column.height = head;
  const least = (0.55 * x) / names.length;
  const blocks = new Map<string, Box>();
  const rows: Row[] = [];
  const cells: Cell[] = [];
  let y = head + GAP / 2;
  for (const flow of names) {
    const height = Math.max(least, ...used.map((column) => sizes.get(cellId(flow, column))?.height ?? 0));
    rows.push({ id: `row:${flow}`, name: flow, label, count: counts.get(flow) ?? 0, x: 0, y: y - GAP / 4, width: x - GAP / 2, height: height + GAP / 2 });
    for (const { column, x, width } of columns) {
      const id = cellId(flow, column);
      const nodes = members.get(id) ?? [];
      if (nodes.length === 0 && !hasEmptyCells) continue;
      cells.push({ id, name: flow, kind: column, place: COLUMN_NAMES[column], count: nodes.length, x, y, width, height });
      const own = sizes.get(id) ?? LEAST;
      for (const [node, box] of inside.get(id) ?? []) {
        blocks.set(node, { ...box, x: x + (width - own.width) / 2 + PADDING + box.x, y: y + HEAD + (height - own.height) / 2 + box.y });
      }
    }
    y += height + GAP;
  }
  return { rows, columns, cells, blocks, cellOf };
}

/** The links between cells, with how many there are. */
export function bundle(links: (GraphLink & { change?: Change })[], cellOf: Map<string, string>): Bundle[] {
  const found = new Map<string, Bundle>();
  for (const link of links) {
    const [from, to] = [cellOf.get(link.from), cellOf.get(link.to)];
    if (!from || !to || from === to) continue;
    const known = found.get(`${from} ${to}`);
    if (known) {
      known.count += 1;
      known.hasChanged ||= hasChanged(link);
    } else found.set(`${from} ${to}`, { from, to, count: 1, hasChanged: hasChanged(link) });
  }
  return [...found.values()];
}
