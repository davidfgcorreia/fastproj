import type { GraphLink, GraphNode } from "./api";
import { type Box, NODE, type Size } from "./layout";
import type { Matrix } from "./matrix";

/** A folder with more files than this is shown as its folders, as long as there is room for more boxes. */
const FULL = 12;
const BOXES = 30;
const MOST = 40;
/** One folder is split into this many at most. Its smaller folders stay together. */
const PARTS = 9;
/** A folder with fewer files stays in the box of the folder around it. */
const FEW = 3;
/** Folders that only hold projects. */
const HOLDERS = new Set(["apps", "packages", "crates", "services", "libs", "modules", "examples"]);

export const folderOf = (file: string) => file.slice(0, Math.max(0, file.lastIndexOf("/")));

/** The folder that each file is shown in. Large folders are split up, small ones are not. */
export function foldersOf(files: string[]): Map<string, string> {
  const open = new Map([["", files]]);
  const closed = new Map<string, string[]>();
  while (open.size > 0 && open.size + closed.size < BOXES) {
    const [folder, members] = [...open].reduce((a, b) => (b[1].length > a[1].length ? b : a));
    open.delete(folder);
    if (members.length <= FULL && folder !== "") { closed.set(folder, members); continue; }
    const own: string[] = [];
    const inside = new Map<string, string[]>();
    const start = folder ? folder.length + 1 : 0;
    for (const file of members) {
      const end = file.indexOf("/", start);
      if (end < 0) own.push(file);
      else inside.set(file.slice(0, end), [...(inside.get(file.slice(0, end)) ?? []), file]);
    }
    for (const [name, files] of inside) {
      if (files.length < FEW && members.length > files.length) { own.push(...files); inside.delete(name); }
    }
    const room = Math.min(PARTS, MOST - open.size - closed.size);
    for (const [name, files] of [...inside].sort((a, b) => b[1].length - a[1].length).slice(room)) { own.push(...files); inside.delete(name); }
    if (own.length > 0) closed.set(folder, own);
    for (const [name, files] of inside) open.set(name, files);
  }
  return new Map([...open, ...closed].flatMap(([folder, members]) => members.map((file) => [file, folder] as const)));
}

/** The project a folder belongs to, such as `backend` or `apps/web`. */
function projectOf(folder: string) {
  const [first = "", second] = folder.split("/");
  return HOLDERS.has(first) && second ? `${first}/${second}` : first;
}

const PADDING = 28;
const HEAD = 72;
const GAP = 60;
const TILE_GAP = 14;

/** Every folder as a box with its files, in one row for each project. What uses others is on the left. */
export function folderMap({ nodes, links }: { nodes: GraphNode[]; links: GraphLink[] }): Matrix {
  const found = foldersOf(nodes.map((node) => node.location.file));
  const members = new Map<string, GraphNode[]>();
  const cellOf = new Map<string, string>();
  for (const node of nodes) {
    const folder = found.get(node.location.file) ?? "";
    const own = members.get(folder);
    if (own) own.push(node); else members.set(folder, [node]);
    cellOf.set(node.id, `cell:${folder}`);
  }
  const uses = new Map<string, { out: number; in: number }>();
  for (const link of links) {
    const [from, to] = [cellOf.get(link.from), cellOf.get(link.to)];
    if (!from || !to || from === to) continue;
    for (const [id, way] of [[from, "out"], [to, "in"]] as const) {
      const known = uses.get(id) ?? { out: 0, in: 0 };
      known[way] += 1;
      uses.set(id, known);
    }
  }
  const lead = (folder: string) => {
    const { out, in: used } = uses.get(`cell:${folder}`) ?? { out: 0, in: 0 };
    return out + used === 0 ? 0.5 : out / (out + used);
  };

  const inside = (count: number): Size & { across: number } => {
    const across = Math.max(1, Math.ceil(Math.sqrt((count * 1.5 * (NODE.height + TILE_GAP)) / (NODE.width + TILE_GAP))));
    return { across, width: across * (NODE.width + TILE_GAP) - TILE_GAP + 2 * PADDING, height: Math.ceil(count / across) * (NODE.height + TILE_GAP) - TILE_GAP + HEAD + PADDING };
  };
  const area = [...members.values()].reduce((sum, { length }) => { const { width, height } = inside(length); return sum + (width + GAP) * (height + GAP); }, 0);
  const wide = Math.max(1600, Math.sqrt(area * 2.2));
  const label = Math.max(260, wide * 0.13);
  // A box with two files still needs room for its name, seen from far away.
  const least: Size = { width: wide * 0.13, height: wide * 0.055 };

  const projects = new Map<string, string[]>();
  for (const folder of members.keys()) projects.set(projectOf(folder), [...(projects.get(projectOf(folder)) ?? []), folder]);
  const size = (folders: string[]) => folders.reduce((sum, folder) => sum + (members.get(folder)?.length ?? 0), 0);
  const last = (folder: string) => folder.split("/").at(-1) ?? folder;
  const names = [...members.keys()].map(last);
  const nameOf = (folder: string) => (folder === "" ? "Top folder" : names.filter((name) => name === last(folder)).length > 1 ? folder.split("/").slice(-2).join("/") : last(folder));

  const map: Matrix = { rows: [], columns: [], cells: [], blocks: new Map<string, Box>(), cellOf };
  let y = 0;
  for (const [project, folders] of [...projects].sort((a, b) => size(b[1]) - size(a[1]) || a[0].localeCompare(b[0]))) {
    const top = y;
    let x = label + GAP;
    let tallest = 0;
    for (const folder of folders.sort((a, b) => lead(b) - lead(a) || a.localeCompare(b))) {
      const files = members.get(folder) ?? [];
      const own = inside(files.length);
      const [width, height] = [Math.max(least.width, own.width), Math.max(least.height, own.height)];
      if (x > label + GAP && x + width > label + wide) { x = label + GAP; y += tallest + GAP; tallest = 0; }
      map.cells.push({ id: `cell:${folder}`, name: nameOf(folder), kind: "module", place: folder || "/", count: files.length, x, y, width, height });
      files.sort((a, b) => a.location.file.localeCompare(b.location.file)).forEach((node, index) => map.blocks.set(node.id, {
        x: x + (width - own.width) / 2 + PADDING + (index % own.across) * (NODE.width + TILE_GAP),
        y: y + HEAD + Math.floor(index / own.across) * (NODE.height + TILE_GAP), ...NODE,
      }));
      x += width + GAP;
      tallest = Math.max(tallest, height);
    }
    y += tallest;
    map.rows.push({ id: `row:${project}`, name: project || "Top folder", label, count: size(folders), x: 0, y: top - GAP / 4, width: label + wide + GAP, height: y - top + GAP / 2 });
    y += GAP;
  }
  return map;
}
