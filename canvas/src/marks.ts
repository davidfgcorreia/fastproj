import type { Change, Finding, GraphNode } from "./api";
import type { IconName } from "./Icons";
import type { ShownGraph } from "./simplify";

export type Mark = "added" | "changed" | "removed" | "problem" | "reached" | "busy" | "untested" | "unused";
export type Marks = Partial<Record<Mark, number>>;

/** What each mark says about a number of blocks. `isPlan` when agents still have to do it. */
export function describeMark(mark: Mark, count: number, isPlan: boolean): string {
  switch (mark) {
    case "added": return isPlan ? `${count} to add` : `${count} added`;
    case "changed": return isPlan ? `${count} to change` : `${count} changed`;
    case "removed": return `${count} removed`;
    case "problem": return `${count} ${count === 1 ? "problem" : "problems"} found`;
    case "reached": return `${count} not changed, but can notice it`;
    case "busy": return `${count} ${count === 1 ? "file changes" : "files change"} often`;
    case "untested": return `${count} ${count === 1 ? "file that no test reaches" : "files that no test reaches"}`;
    case "unused": return `${count} ${count === 1 ? "file that nothing uses" : "files that nothing uses"}`;
  }
}
export const MARKS = ["added", "changed", "removed", "problem", "reached", "busy", "untested", "unused"] as const satisfies (Mark & IconName)[];

const MARK_OF: Partial<Record<Change, Mark>> = { added: "added", "to-add": "added", changed: "changed", "to-change": "changed", removed: "removed" };

export const markOf = (change: Change | undefined) => change && MARK_OF[change];

/** The problems found in the code of a block. */
export const findingsIn = ({ location, end, parts = [] }: GraphNode, findings: Finding[]) => findings.filter(({ file, line }) => (
  [{ ...location, end }, ...parts].some((part) => file === part.file && line >= part.line && line <= part.end)
));

/** A box is as urgent as the most urgent file in it, in steps that can be told apart. */
export function heatIn(heat: ReadonlyMap<string, number>, areaOf: ReadonlyMap<string, string>): Map<string, number> {
  const all = new Map<string, number>();
  for (const [id, own] of heat) {
    const area = areaOf.get(id);
    if (area) all.set(area, Math.max(all.get(area) ?? 0, own === 1 ? 3 : own >= 0.45 ? 2 : own > 0 ? 1 : 0));
  }
  return all;
}

/** What happened in each box of the map. */
export function marksOf(nodes: ShownGraph["nodes"], areaOf: ReadonlyMap<string, string>, findings: Finding[], reached: ReadonlySet<string>): Map<string, Marks> {
  const all = new Map<string, Marks>();
  for (const node of nodes) {
    const area = areaOf.get(node.id);
    if (!area) continue;
    const marks = all.get(area) ?? {};
    const add = (mark: Mark, count = 1) => { marks[mark] = (marks[mark] ?? 0) + count; };
    const own = node.change && MARK_OF[node.change];
    if (own) add(own);
    else if (reached.has(node.id)) add("reached");
    const found = findingsIn(node, findings).length;
    if (found > 0) add("problem", found);
    if (Object.keys(marks).length > 0) all.set(area, marks);
  }
  return all;
}

/** The marks of single blocks, added up for each box. */
export function marksIn(marked: ReadonlyMap<string, Mark[]>, areaOf: ReadonlyMap<string, string>): Map<string, Marks> {
  const all = new Map<string, Marks>();
  for (const [id, own] of marked) {
    const area = areaOf.get(id);
    if (!area) continue;
    const marks = all.get(area) ?? {};
    for (const mark of own) marks[mark] = (marks[mark] ?? 0) + 1;
    all.set(area, marks);
  }
  return all;
}
