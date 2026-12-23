export type Size = { width: number; height: number };
export type Box = Size & { x: number; y: number };
export const NODE: Size = { width: 230, height: 62 };

type Item = Size & { id: string };
/** Between blocks above each other, and between blocks next to each other. */
const [DOWN, ACROSS] = [18, 60];
const SWEEPS = 4;

const spread = (items: Size[]) => items.reduce((sum, { height }) => sum + height + DOWN, -DOWN);
const mean = (values: number[]) => values.reduce((sum, value) => sum + value, 0) / values.length;

function neighbours(links: { from: string; to: string }[]) {
  const [next, before] = [new Map<string, string[]>(), new Map<string, string[]>()];
  const add = (to: Map<string, string[]>, key: string, value: string) => { const all = to.get(key); if (all) all.push(value); else to.set(key, [value]); };
  for (const { from, to } of links) { add(next, from, to); add(before, to, from); }
  return { next, before };
}

/** The column of each block. A link goes to a column further right, except for the ones that close a circle. */
function columnsOf(ids: string[], next: Map<string, string[]>, before: Map<string, string[]>): Map<string, number> {
  const column = new Map<string, number>();
  const open = new Set<string>();
  // How many steps lie behind a block. Without calling itself, because a chain can be long.
  const steps = new Map<string, number>();
  for (const start of [...ids].sort((a, b) => (before.get(a)?.length ?? 0) - (before.get(b)?.length ?? 0))) {
    const path: { id: string; at: number }[] = [{ id: start, at: 0 }];
    if (steps.has(start)) continue;
    open.add(start);
    while (path.length > 0) {
      const top = path[path.length - 1]!;
      const to = next.get(top.id)?.[top.at++];
      if (to === undefined) {
        steps.set(top.id, Math.max(0, ...(next.get(top.id) ?? []).map((id) => (open.has(id) ? 0 : (steps.get(id) ?? 0) + 1))));
        open.delete(top.id);
        path.pop();
      } else if (!steps.has(to) && !open.has(to)) { open.add(to); path.push({ id: to, at: 0 }); }
    }
  }
  const most = Math.max(...steps.values());
  for (const [id, count] of steps) column.set(id, most - count);
  return column;
}

/** Places blocks that are connected, in columns from left to right. */
function place(items: Item[], links: { from: string; to: string }[]): { boxes: Map<string, Box>; size: Size } {
  const { next, before } = neighbours(links);
  const column = columnsOf(items.map(({ id }) => id), next, before);
  const columns: Item[][] = [];
  for (const item of items) (columns[column.get(item.id) ?? 0] ??= []).push(item);
  const used = columns.filter(Boolean);
  const middle = new Map<string, number>();
  const stack = (column: Item[], start: number) => {
    let y = start;
    for (const { id, height } of column) { middle.set(id, y + height / 2); y += height + DOWN; }
  };
  for (const column of used) stack(column, -spread(column) / 2);
  // Blocks move next to what they are connected to, once from each side.
  for (let sweep = 0; sweep < SWEEPS; sweep++) {
    const isBack = sweep % 2 === 1;
    for (const column of isBack ? [...used].reverse() : used) {
      const wish = new Map(column.map(({ id }) => {
        const near = ((isBack ? next : before).get(id) ?? []).map((other) => middle.get(other) ?? 0);
        return [id, near.length > 0 ? mean(near) : middle.get(id) ?? 0];
      }));
      column.sort((a, b) => (wish.get(a.id) ?? 0) - (wish.get(b.id) ?? 0));
      const center = mean([...wish.values()]);
      stack(column, center - spread(column) / 2);
    }
  }
  const top = Math.min(...used.flatMap((column) => column.map(({ id, height }) => (middle.get(id) ?? 0) - height / 2)));
  const boxes = new Map<string, Box>();
  let x = 0;
  for (const column of used) {
    for (const { id, width, height } of column) boxes.set(id, { x, y: (middle.get(id) ?? 0) - height / 2 - top, width, height });
    x += Math.max(...column.map(({ width }) => width)) + ACROSS;
  }
  return { boxes, size: { width: x - ACROSS, height: Math.max(...[...boxes.values()].map(({ y, height }) => y + height)) } };
}

/** Blocks that are connected in any way. */
function groups(items: Item[], links: { from: string; to: string }[]): { items: Item[]; links: { from: string; to: string }[] }[] {
  const parent = new Map(items.map(({ id }) => [id, id]));
  const root = (id: string): string => {
    let top = id;
    for (let up = parent.get(top); up !== undefined && up !== top; up = parent.get(top)) { parent.set(top, parent.get(up) ?? up); top = up; }
    return top;
  };
  for (const { from, to } of links) parent.set(root(from), root(to));
  const found = new Map<string, { items: Item[]; links: { from: string; to: string }[] }>();
  const of = (id: string) => { const key = root(id); const known = found.get(key) ?? { items: [], links: [] }; found.set(key, known); return known; };
  for (const item of items) of(item.id).items.push(item);
  for (const link of links) of(link.from).links.push(link);
  return [...found.values()];
}

/** More new blocks than this are a new drawing, not a change of the old one. */
const FEW = 3;
/** Leaves blocks where they are. New ones come below them, and one that grew pushes the others away. Undefined when there is too little to keep. */
export function keepPlaces(items: Item[], before: ReadonlyMap<string, Box>): Map<string, Box> | undefined {
  const fresh = items.filter(({ id }) => !before.has(id));
  if (fresh.length > FEW || fresh.length === items.length) return undefined;
  const old = items.flatMap((item) => { const box = before.get(item.id); return box ? [{ item, box }] : []; });
  const boxes = new Map<string, Box>();
  for (const { item, box } of old) {
    const wider = new Map<number, number>();
    let down = 0;
    for (const { item: other, box: from } of old) {
      if (from.x + from.width <= box.x) wider.set(from.x, Math.max(wider.get(from.x) ?? 0, other.width - from.width));
      const isAbove = from.y + from.height <= box.y && from.x < box.x + box.width && box.x < from.x + from.width;
      if (isAbove) down += Math.max(0, other.height - from.height);
    }
    boxes.set(item.id, { x: box.x + [...wider.values()].reduce((sum, value) => sum + value, 0), y: box.y + down, width: item.width, height: item.height });
  }
  const wide = Math.max(...[...boxes.values()].map(({ x, width }) => x + width));
  let [x, y, tallest] = [0, Math.max(...[...boxes.values()].map(({ y, height }) => y + height)) + DOWN, 0];
  for (const { id, width, height } of fresh) {
    if (x > 0 && x + width > wide) { x = 0; y += tallest + DOWN; tallest = 0; }
    boxes.set(id, { x, y, width, height });
    x += width + DOWN;
    tallest = Math.max(tallest, height);
  }
  return boxes;
}

/** Places blocks from left to right, in the direction data is requested, and packs what is not connected to about `shape` times as wide as high. */
export function layout(items: Item[], links: { from: string; to: string }[], shape = 1.6): Map<string, Box> {
  const ids = new Set(items.map(({ id }) => id));
  const parts = groups(items, links.filter(({ from, to }) => from !== to && ids.has(from) && ids.has(to))).map(({ items, links }) => place(items, links));
  const area = parts.reduce((sum, { size }) => sum + (size.width + DOWN) * (size.height + DOWN), 0);
  const wide = Math.max(Math.sqrt(area * shape), ...parts.map(({ size }) => size.width));
  const all = new Map<string, Box>();
  let [x, y, tallest] = [0, 0, 0];
  for (const { boxes, size } of parts.sort((a, b) => b.size.height - a.size.height || b.size.width - a.size.width)) {
    if (x > 0 && x + size.width > wide) { x = 0; y += tallest + DOWN; tallest = 0; }
    for (const [id, box] of boxes) all.set(id, { ...box, x: x + box.x, y: y + box.y });
    x += size.width + DOWN;
    tallest = Math.max(tallest, size.height);
  }
  return all;
}
