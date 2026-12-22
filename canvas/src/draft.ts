import { useEffect, useState } from "react";
import type { Design, Graph, LinkKind, NodeKind } from "./api";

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
};
/** `from` and `to` are the key of a draft block or the id of an existing one. */
export type DraftLink = { from: string; to: string; kind: LinkKind };
export type Draft = { title: string; goal: string; blocks: DraftBlock[]; links: DraftLink[] };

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
