import type { Activity, Design, Graph } from "./api";
import type { ShownGraph } from "./GraphCanvas";

/** The code as it is, with what the design is going to add and change. */
export function plan(graph: Graph, design: Design): ShownGraph {
  const existing = new Set(graph.nodes.map((node) => node.id));
  const wanted = new Set(design.blocks.map((block) => `${block.kind}:${block.label}`));
  const added = design.blocks.filter((block) => !existing.has(`${block.kind}:${block.label}`)).map(({ kind, label }) => ({
    id: `${kind}:${label}`, kind, label, language: "new", location: { file: "", line: 0 }, end: 0, change: "to-add" as const,
  }));
  const all = new Set([...existing, ...added.map((node) => node.id)]);
  return {
    nodes: [...graph.nodes.map((node) => (wanted.has(node.id) ? { ...node, change: "to-change" as const } : node)), ...added],
    links: [
      ...graph.links,
      ...design.links.filter(({ from, to }) => all.has(from) && all.has(to))
        .map((link) => ({ ...link, certainty: "proven" as const, evidence: [], change: "to-add" as const })),
    ],
  };
}

export type Presence = { agent: string; verb: "reading" | "editing"; isNow: boolean; edits: number };

const words = (text: string) => text.toLowerCase().split(/[^a-z0-9]+/).filter((word) => word.length > 2 && word !== "api");

/** How well a file fits a block that does not exist yet. Nothing says where its code will be, so its name has to do. */
function fit(file: string, kind: string, label: string): number {
  const stem = (file.split("/").pop() ?? "").split(".")[0] ?? "";
  if (kind === "component") return stem.toLowerCase().replaceAll(/[-_]/g, "") === label.toLowerCase() ? 1 : 0;
  const isServer = /\.(py|rs)$/.test(file);
  if (kind === "page" && !/\.(tsx|jsx)$/.test(file)) return 0;
  if (kind === "endpoint" && !isServer && stem !== "route") return 0;
  if (kind === "table" && !isServer && !/\.(sql|prisma|ts)$/.test(file)) return 0;
  const inFile = new Set(words(kind === "endpoint" || kind === "table" ? file.replace(/\.\w+$/, "") : stem));
  return words(label).filter((word) => inFile.has(word)).length;
}

/** Which agent is at which block, from everything the agents did so far. */
export function presence(items: Activity[], graph: ShownGraph, workspace: string): Map<string, Presence> {
  const planned = graph.nodes.filter((node) => node.change);
  const blocksOf = new Map<string, string[]>();
  const find = (file: string) => {
    const known = blocksOf.get(file);
    if (known) return known;
    const scores = planned.map((node) => ({
      id: node.id, score: node.location.file ? Number(node.location.file === file) : fit(file, node.kind, node.label),
    }));
    const found = scores.filter(({ score }) => score > 0).map(({ id }) => id);
    blocksOf.set(file, found);
    return found;
  };
  const root = `${workspace.replace(/\/$/, "")}/`;
  const result = new Map<string, Presence>();
  const finished = new Set<string>();
  const tasks = new Map<string, string>();
  const latest = new Map<string, string[]>();
  for (const item of items) {
    const agent = item.agent ?? "agent";
    if (item.type === "joined") { tasks.set(item.task, agent); finished.delete(agent); }
    if (item.type === "left") finished.add(tasks.get(item.task) ?? "");
    if (item.type !== "used" || !item.target.startsWith(root)) continue;
    const isEdit = item.tool === "Edit" || item.tool === "Write";
    if (!isEdit && item.tool !== "Read") continue;
    const blocks = find(item.target.slice(root.length));
    latest.set(agent, blocks);
    for (const id of blocks) {
      const edits = (result.get(id)?.edits ?? 0) + (isEdit ? 1 : 0);
      result.set(id, { agent, verb: isEdit ? "editing" : "reading", isNow: false, edits });
    }
  }
  for (const [agent, blocks] of latest) {
    if (finished.has(agent)) continue;
    for (const id of blocks) {
      const present = result.get(id);
      if (present?.agent === agent) result.set(id, { ...present, isNow: true });
    }
  }
  return result;
}
