import type { Activity } from "./api";
import { relative } from "./paths";

const nameOf = (path: string) => path.split("/").at(-1) ?? path;
const firstLine = (text: string) => text.trim().split("\n", 1)[0] ?? "";

/** What an agent does with a tool, for somebody who does not know the tools. */
export function deedOf({ tool, target }: { tool: string; target: string }): string {
  switch (tool) {
    case "Read": return `Reading ${nameOf(target)}`;
    case "Edit": case "MultiEdit": return `Changing ${nameOf(target)}`;
    case "Write": return `Writing ${nameOf(target)}`;
    case "Grep": case "Glob": return `Looking for ${firstLine(target)}`;
    case "Bash": return `Running ${firstLine(target)}`;
    case "Task": case "Agent": return "Handing out a part of the work";
    default: return `${tool} ${firstLine(target)}`.trim();
  }
}

/** The story so far: what it does now, what it last said, and what it has touched. */
export function storyOf(items: Activity[], workspace: string) {
  const read = new Set<string>();
  const changed = new Map<string, number>();
  let [now, said] = ["", ""];
  for (const item of items) {
    if (item.type === "said" && item.agent === null) said = item.text;
    if (item.type !== "used") continue;
    now = deedOf({ tool: item.tool, target: relative(item.target, workspace) });
    const file = relative(item.target, workspace);
    if (item.tool === "Read") read.add(file);
    if (["Edit", "MultiEdit", "Write"].includes(item.tool)) changed.set(file, (changed.get(file) ?? 0) + 1);
  }
  return { now, said, read: read.size, changed: [...changed].map(([file, times]) => ({ file, times })) };
}
