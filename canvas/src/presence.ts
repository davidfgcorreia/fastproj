import type { Activity, Design, Graph } from "./api";
import type { ShownGraph } from "./simplify";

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

/** A file with more blocks than this says too little about which of them an agent changes. */
const FEW = 3;
/** The code with the blocks marked whose file an agent has changed, for work that nobody drew. */
export function touched(graph: ShownGraph, items: Activity[], workspace: string): ShownGraph {
  const root = `${workspace.replace(/\/$/, "")}/`;
  const files = new Set(items.flatMap((item) => (item.type === "used" && (item.tool === "Edit" || item.tool === "Write") && item.target.startsWith(root) ? [item.target.slice(root.length)] : [])));
  if (files.size === 0) return graph;
  const inFile = (file: string) => graph.nodes.filter(({ location }) => location.file === file).length;
  const clear = new Set([...files].filter((file) => inFile(file) <= FEW));
  return { ...graph, nodes: graph.nodes.map((node) => (!node.change && clear.has(node.location.file) ? { ...node, change: "to-change" as const } : node)) };
}

export type Presence = { agent: string; verb: "reading" | "editing"; isNow: boolean; edits: number };

const words = (text: string) => text.toLowerCase().split(/[^a-z0-9]+/).filter((word) => word.length > 2 && word !== "api");

/** How well a file fits a block that does not exist yet. Nothing says where its code will be, so its name has to do. */
function fit(file: string, kind: string, label: string): number {
  const stem = (file.split("/").pop() ?? "").split(".")[0] ?? "";
  if (kind === "component") return stem.toLowerCase().replaceAll(/[-_]/g, "") === label.toLowerCase() ? 1 : 0;
  const folders = file.split("/").slice(0, -1).join("/");
  const isServer = /\.(py|rs)$/.test(file);
  if (kind === "page" && !/\.(tsx|jsx)$/.test(file)) return 0;
  if (kind === "endpoint" && !isServer && stem !== "route") return 0;
  if (kind === "table" && !isServer && !/\.(sql|prisma|ts)$/.test(file)) return 0;
  // Frameworks name the file of every page the same, so then the folder says which one it is.
  const own = /^(page|index|route|\+page)$/.test(stem) ? folders : stem;
  const inFile = new Set(words(kind === "page" ? own : `${folders}/${stem}`));
  // The method of an endpoint is an ordinary word, as in `get_price.py`.
  const path = kind === "endpoint" ? label.slice(label.indexOf(" ") + 1) : label;
  return words(path.replaceAll(/[{:[][^/]*/g, "")).filter((word) => inFile.has(word)).length;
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
  const visits = new Map<string, { edits: number; verbs: Map<string, Presence["verb"]> }>();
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
      const visit = visits.get(id) ?? { edits: 0, verbs: new Map() };
      visits.set(id, visit);
      visit.verbs.set(agent, isEdit ? "editing" : "reading");
      if (isEdit) visit.edits += 1;
    }
  }
  return new Map([...visits].map(([id, { edits, verbs }]) => {
    const here = [...verbs].filter(([agent]) => !finished.has(agent) && latest.get(agent)?.includes(id));
    // Several agents can be at one block. The one that changes it matters most.
    const [agent, verb] = here.find(([, verb]) => verb === "editing") ?? here[0] ?? [...verbs][0] ?? ["agent", "reading"];
    return [id, { agent, verb, isNow: here.length > 0, edits }];
  }));
}
