import type { Activity } from "./api";
import { relative } from "./paths";

type Member = { name: string; state: "working" | "done" | "gave-up"; edits: number; latest: string };
const WORDS: Record<Member["state"], string> = { working: "Working", done: "Done", "gave-up": "Gave up" };

/** Who is on the team and what each one is at, from everything that happened so far. */
export function membersOf(items: Activity[]): Member[] {
  const members = new Map<string, Member>();
  const tasks = new Map<string, string>();
  for (const item of items) {
    if (item.type === "left") {
      const member = members.get(tasks.get(item.task) ?? "");
      if (member) member.state = item.succeeded ? "done" : "gave-up";
      continue;
    }
    if (!item.agent) continue;
    const member = members.get(item.agent) ?? { name: item.agent, state: "working", edits: 0, latest: "" };
    members.set(item.agent, member);
    if (item.type === "joined") { tasks.set(item.task, item.agent); member.state = "working"; }
    if (item.type === "said") member.latest = item.text;
    if (item.type === "used") {
      member.latest = `${item.tool} ${item.target}`;
      if (item.tool === "Edit" || item.tool === "Write") member.edits += 1;
    }
  }
  return [...members.values()];
}

export function Team({ items, workspace, isRunning }: { items: Activity[]; workspace: string; isRunning: boolean }) {
  const members = membersOf(items);
  if (members.length === 0) return null;
  return (
    <>
      <h3>Team</h3>
      <ul className="team">{members.map(({ name, state, edits, latest }) => (
        <li key={name}>
          <b>{name}</b> <span>{state === "working" && !isRunning ? "Stopped" : WORDS[state]} · {edits} {edits === 1 ? "edit" : "edits"}</span>
          {isRunning && state === "working" && <small>{relative(latest, workspace)}</small>}
        </li>
      ))}</ul>
    </>
  );
}
