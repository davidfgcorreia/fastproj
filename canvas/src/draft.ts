import { useEffect, useState } from "react";
import type { Design, Graph, LinkKind, NodeKind } from "./api";
import { type Box, NODE } from "./layout";

export type DrawnKind = Exclude<NodeKind, "module">;

/** A block being designed. `key` is the id of an existing block, or made up for a new one. */
export type DraftBlock = {
  key: string;
  isNew: boolean;
  kind: DrawnKind;
  label: string;
  purpose: string;
  inputs: string;
  outputs: string;
  /** One per line. */
  rules: string;
  acceptance: string;
  x: number;
  y: number;
  /** It was not put anywhere by hand, so the canvas chooses. */
  needsPlace?: boolean;
};
/** `from` and `to` are the key of a draft block or the id of an existing one. */
export type DraftLink = { from: string; to: string; kind: LinkKind };
export type Draft = {
  title: string;
  goal: string;
  blocks: DraftBlock[];
  links: DraftLink[];
  /** What Claude could not know when it drew this. */
  questions?: string[];
};

export const EMPTY: Draft = { title: "", goal: "", blocks: [], links: [] };
export const KINDS: DrawnKind[] = ["page", "component", "endpoint", "table"];

type Rule = { hint: string; example: string; format: RegExp };
export const NAMES: Record<DrawnKind, Rule> = {
  page: { hint: "The address, starting with /", example: "/totals", format: /^\/\S*$/ },
  component: { hint: "The name in the code, starting with a capital", example: "TotalsChart", format: /^[A-Z]\w*$/ },
  endpoint: { hint: "The method and the path", example: "GET /api/totals", format: /^(GET|POST|PUT|PATCH|DELETE) \/\S*$/ },
  table: { hint: "The name in the database", example: "orders", format: /^\w+$/ },
};

const LINKS: Partial<Record<`${NodeKind}>${NodeKind}`, LinkKind[]>> = {
  "page>component": ["renders"],
  "component>component": ["renders"],
  "page>endpoint": ["http"],
  "component>endpoint": ["http"],
  "endpoint>endpoint": ["http"],
  "endpoint>table": ["reads", "writes"],
};

export const linkKinds = (from: NodeKind, to: NodeKind): LinkKind[] => LINKS[`${from}>${to}`] ?? [];
export const sameLink = (a: DraftLink, b: DraftLink) => a.from === b.from && a.to === b.to && a.kind === b.kind;

export function connect(draft: Draft, graph: Graph, a: string, b: string): Draft {
  const kindOf = (id: string) =>
    draft.blocks.find((block) => block.key === id)?.kind ?? graph.nodes.find((node) => node.id === id)?.kind;
  const [kindA, kindB] = [kindOf(a), kindOf(b)];
  if (a === b || !kindA || !kindB) return draft;
  // Data flows one way between two kinds, so the direction of the drag does not matter.
  const isForward = linkKinds(kindA, kindB).length > 0;
  const kind = isForward ? linkKinds(kindA, kindB)[0] : linkKinds(kindB, kindA)[0];
  if (!kind) return draft;
  const link = isForward ? { from: a, to: b, kind } : { from: b, to: a, kind };
  const exists = [...draft.links, ...graph.links].some((other) => sameLink(other, link));
  return exists ? draft : { ...draft, links: [...draft.links, link] };
}

export function removeBlock(draft: Draft, key: string): Draft {
  const isNew = draft.blocks.find((block) => block.key === key)?.isNew;
  return {
    ...draft,
    blocks: draft.blocks.filter((block) => block.key !== key),
    links: draft.links.filter((link) => !isNew || (link.from !== key && link.to !== key)),
  };
}

export const idOf = (block: DraftBlock) => `${block.kind}:${block.label.trim()}`;

/** What still has to be filled in before agents can build this. */
export function problems(draft: Draft, graph: Graph): string[] {
  const found: string[] = [];
  if (!draft.title.trim()) found.push("Give the feature a name.");
  if (draft.blocks.length + draft.links.length === 0) found.push("Add a block, or connect two existing blocks.");
  const taken = new Set(graph.nodes.map((node) => node.id));
  for (const block of draft.blocks.filter((block) => block.isNew)) {
    const name = block.label.trim();
    const { hint, example, format } = NAMES[block.kind];
    if (!format.test(name)) found.push(`${name || `The new ${block.kind}`} needs a name. ${hint}, such as ${example}.`);
    else if (taken.has(idOf(block))) found.push(`There is already a ${block.kind} called ${name}.`);
    taken.add(idOf(block));
  }
  return found;
}

const lines = (text: string) => text.split("\n").map((line) => line.trim()).filter(Boolean);

export function toDesign(draft: Draft): Design {
  const ids = new Map(draft.blocks.map((block) => [block.key, block.isNew ? idOf(block) : block.key]));
  return {
    title: draft.title.trim(),
    goal: draft.goal.trim(),
    blocks: draft.blocks.map((block) => ({
      kind: block.kind, label: block.label.trim(), purpose: block.purpose.trim(),
      inputs: block.inputs.trim(), outputs: block.outputs.trim(),
      rules: lines(block.rules), acceptance: lines(block.acceptance),
    })),
    links: draft.links.map(({ from, to, kind }) => ({ from: ids.get(from) ?? from, to: ids.get(to) ?? to, kind })),
  };
}

/** A design as blocks on the canvas. Blocks without a place get one there. */
export function fromDesign(design: Design, graph: Graph, old: Draft): Draft {
  const existing = new Set(graph.nodes.map((node) => node.id));
  const places = new Map(old.blocks.map((block) => [idOf(block), block]));
  const keys = new Map<string, string>();
  const blocks = design.blocks.filter(({ kind }) => kind !== "module").map((block): DraftBlock => {
    const id = `${block.kind}:${block.label}`;
    const isNew = !existing.has(id);
    const before = places.get(id);
    // Two blocks with the same name are two blocks.
    places.delete(id);
    const key = isNew ? before?.key ?? `new-${crypto.randomUUID()}` : id;
    keys.set(id, key);
    return {
      key, isNew, kind: block.kind as DrawnKind, label: block.label, purpose: block.purpose, inputs: block.inputs ?? "", outputs: block.outputs ?? "",
      rules: (block.rules ?? []).join("\n"), acceptance: (block.acceptance ?? []).join("\n"),
      ...(before ? { x: before.x, y: before.y } : { x: 0, y: 0, needsPlace: isNew }),
    };
  });
  const links = design.links.map(({ from, to, kind }) => ({ from: keys.get(from) ?? from, to: keys.get(to) ?? to, kind }));
  return { title: design.title, goal: design.goal, blocks, links };
}

/** The part of a draft that can be described to somebody else. */
export function named(draft: Draft): Draft {
  const blocks = draft.blocks.filter((block) => !block.isNew || block.label.trim());
  const left = new Set(draft.blocks.filter((block) => !blocks.includes(block)).map((block) => block.key));
  return { ...draft, blocks, links: draft.links.filter(({ from, to }) => !left.has(from) && !left.has(to)) };
}

const contents = ({ x: _x, y: _y, needsPlace: _needsPlace, ...block }: DraftBlock) => JSON.stringify(block);

/** Puts `answer`, which was made from `sent`, into the draft as it is `now`. What the user did in the meantime wins. */
export function merge(reply: Draft, sent: Draft, now: Draft): Draft {
  const { answer, now: mine } = share(reply, sent, now);
  return combine(answer, sent, mine);
}

/** When both added a block with the same name, or renamed one to it, it is one block. What the user left empty comes from the answer. */
function share(answer: Draft, sent: Draft, now: Draft): { answer: Draft; now: Draft } {
  const wasSent = new Set(sent.blocks.map((block) => block.key));
  const theirs = new Map(answer.blocks.filter((block) => !wasSent.has(block.key)).map((block) => [idOf(block), block]));
  const keys = new Map<string, string>();
  const blocks = now.blocks.map((block) => {
    const same = theirs.get(idOf(block));
    if (!same) return block;
    theirs.delete(idOf(block));
    keys.set(same.key, block.key);
    return {
      ...block,
      purpose: block.purpose || same.purpose, inputs: block.inputs || same.inputs, outputs: block.outputs || same.outputs,
      rules: block.rules || same.rules, acceptance: block.acceptance || same.acceptance,
    };
  });
  const key = (old: string) => keys.get(old) ?? old;
  return {
    now: { ...now, blocks },
    answer: {
      ...answer,
      // The answer can also still have the block that the user gave this name.
      blocks: answer.blocks.filter((block) => !answer.blocks.some((other) => other.key === keys.get(block.key)))
        .map((block) => ({ ...block, key: key(block.key) })),
      links: answer.links.map((link) => ({ ...link, from: key(link.from), to: key(link.to) })),
    },
  };
}

function combine(answer: Draft, sent: Draft, now: Draft): Draft {
  const before = new Map(sent.blocks.map((block) => [block.key, block]));
  const current = new Map(now.blocks.map((block) => [block.key, block]));
  const isEdited = (block: DraftBlock) => {
    const old = before.get(block.key);
    return !old || contents(old) !== contents(block);
  };
  const has = (links: DraftLink[], link: DraftLink) => links.some((other) => sameLink(other, link));
  // Connecting a block is a reason to keep it, too.
  const connected = new Set(now.links.filter((link) => !has(sent.links, link)).flatMap(({ from, to }) => [from, to]));
  const answered = new Set(answer.blocks.map((block) => block.key));
  const blocks = [
    ...answer.blocks.filter(({ key }) => current.has(key) || !before.has(key)).map((block) => {
      const mine = current.get(block.key);
      return !mine ? block : isEdited(mine) ? mine : { ...block, x: mine.x, y: mine.y };
    }),
    ...now.blocks.filter((block) => !answered.has(block.key) && (isEdited(block) || connected.has(block.key))),
  ];
  const kept = new Set(blocks.map((block) => block.key));
  // Only the key of a block that is gone leads nowhere. Other ends are blocks in the code.
  const isGone = (id: string) => (before.has(id) || current.has(id)) && !kept.has(id) && id.startsWith("new-");
  const links = [
    ...answer.links.filter((link) => !has(sent.links, link) || has(now.links, link)),
    ...now.links.filter((link) => !has(sent.links, link) && !has(answer.links, link)),
  ].filter(({ from, to }) => !isGone(from) && !isGone(to));
  return {
    title: now.title === sent.title ? answer.title : now.title,
    goal: now.goal === sent.goal ? answer.goal : now.goal,
    blocks,
    links,
  };
}

/** Puts blocks that have no place yet above the graph, each in the column of its kind. */
export function place(draft: Draft, graph: Graph, boxes: Map<string, Box>): Draft {
  const all = [...boxes.values()];
  const top = Math.min(0, ...all.map((box) => box.y)) - NODE.height - 60;
  const columnOf = (kind: DrawnKind) => {
    const found = graph.nodes.filter((node) => node.kind === kind).map((node) => boxes.get(node.id)?.x ?? 0).sort((a, b) => a - b);
    return found[Math.floor(found.length / 2)] ?? KINDS.indexOf(kind) * (NODE.width + 120);
  };
  const taken = draft.blocks.filter((block) => block.isNew && !block.needsPlace).map(({ x, y }) => ({ x, y }));
  const blocks = draft.blocks.map(({ needsPlace, ...block }) => {
    if (!needsPlace) return block;
    const spot = { x: columnOf(block.kind), y: top };
    while (taken.some(({ x, y }) => Math.abs(x - spot.x) < NODE.width + 40 && Math.abs(y - spot.y) < NODE.height + 20)) spot.y -= NODE.height + 28;
    taken.push(spot);
    return { ...block, ...spot };
  });
  return { ...draft, blocks };
}

/** The draft survives a reload, one per repo. */
export function useDraft(repo: string) {
  const name = `draft:${repo}`;
  const [draft, setDraft] = useState<Draft>(() => {
    const saved = localStorage.getItem(name);
    return saved ? (JSON.parse(saved) as Draft) : EMPTY;
  });
  useEffect(() => localStorage.setItem(name, JSON.stringify(draft)), [name, draft]);
  return [draft, setDraft] as const;
}
