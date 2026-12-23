import type { Feature, Run } from "./api";
import { type Group as Attempts, groupsOf, roundsOf } from "./attempts";
import type { Route } from "./route";
import { isInProgress } from "./states";
import { type Verdict, verdictOf } from "./verdict";

export type Group = "needs-you" | "working" | "ready" | "finished";
export type Task = { id: string; title: string; group: Group; note: string; created: number; route: Route; /** What to think of it, when it is the work of one agent. */ verdict?: Verdict; run?: Run; /** When it began, for a task that has the name of another. */ moment?: string; /** Nothing asks for it, and it is easily forgotten. */ isIdle?: boolean };

const firstLine = (text: string) => text.trim().split("\n", 1)[0] ?? "";

function ofFeature({ id, design, stage, chat, busy, progress, created_at }: Feature): Task | undefined {
  const task = (group: Group, note: string): Task => ({ id, title: design.title || firstLine(chat[0]?.text ?? "").slice(0, 60) || "New feature", group, note, created: created_at, route: { type: "design", id } });
  if (stage.name === "building") {
    // The run that finishes the feature speaks for it.
    if (stage.whole) return undefined;
    const stuck = progress.find(({ status }) => status === "needs-you");
    const done = progress.filter(({ status }) => status === "done").length;
    if (stuck) return task("needs-you", `Ticket ${stuck.number}: ${firstLine(stuck.reason ?? "")}`);
    return task("working", `${done} of ${progress.length} tickets done${stage.paused ? ", paused" : ""}`);
  }
  if (busy) return task("working", busy === "splitting" ? "Writing tickets" : "Designing");
  if (stage.name === "planned") return task("needs-you", "The tickets are ready to start");
  const last = chat.at(-1);
  return last && !last.is_user && last.questions.length > 0 ? task("needs-you", "Claude has questions about the design")
    : last || design.blocks.length > 0 ? { ...task("needs-you", "The design is not finished yet"), isIdle: true } : undefined;
}

/** The same code can be reviewed again. Only the last time counts. */
const subject = ({ id, source }: Run) => (!source ? id : source.type === "pull-request" ? `#${source.number}` : source.commit ? `commit ${source.commit}` : `branch ${source.branch ?? ""}`);

/** Attempts at the same thing are one task, until the user keeps one of them. */
function ofAttempts({ id, title, runs, created }: Attempts): Task {
  const task = (group: Group, note: string): Task => ({ id, title, group, note, created, route: { type: "attempts", id } });
  const done = runs.filter((run) => !isInProgress(run));
  const rounds = roundsOf(runs);
  const last = runs.at(-1);
  if (rounds && last) {
    const isBetter = runs.some(({ state }) => state.name === "ready");
    if (isInProgress(last)) return task("working", `Round ${last.attempt?.number} of at most ${rounds.most}`);
    if (rounds.ended) return isBetter ? task("ready", `${rounds.ended} Look at the best one`) : task("finished", "Nothing better was found");
    return last.state.name === "cancelled" ? task(isBetter ? "ready" : "finished", `Stopped in round ${last.attempt?.number}`) : last.state.name === "needs-you" ? task("needs-you", `Round ${last.attempt?.number}: ${firstLine(last.state.reason)}`) : task("working", "Starting the next round");
  }
  if (done.length < runs.length) return task("working", `${done.length} of ${runs.length} ways done`);
  if (runs.every(({ state }) => state.name === "cancelled")) return task("finished", "Cancelled");
  return runs.some(({ state }) => state.name === "ready") ? task("ready", `${runs.length} ways, for you to compare`) : task("needs-you", "No way passed its checks");
}

const rankOf = ({ group, verdict, isIdle }: Task) => (group === "finished" ? 0 : verdict?.rank ?? (isIdle ? 9 : 2));

export const momentOf = (time: number) => new Date(time).toLocaleString("en", { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit", hourCycle: "h23" });

/** Everything that is going on, what needs the user first. The run of a ticket shows in its feature. */
export function tasksOf(runs: Run[], features: Feature[]): Task[] {
  const newest = new Map<string, Run>();
  for (const run of runs) if ((newest.get(subject(run))?.created_at ?? -1) < run.created_at) newest.set(subject(run), run);
  const ofRun = (run: Run): Task => {
    const task = (group: Group, note: string): Task => ({ id: run.id, title: run.design.title, group, note, created: run.created_at, route: { type: "run", id: run.id } });
    const verdict = verdictOf(run);
    const told = (group: Group, note = verdict.title): Task => ({ ...task(group, note), verdict, run });
    if (verdict.tone === "busy") return told("working", verdict.why || verdict.title);
    if (newest.get(subject(run)) !== run) return task("finished", "Reviewed again since");
    if (verdict.tone === "over") return told("finished");
    // The reason says more than the verdict where there is little room.
    return verdict.tone === "good" ? told("ready") : told("needs-you", verdict.why || verdict.title);
  };
  const order: Group[] = ["needs-you", "working", "ready", "finished"];
  const attempts = groupsOf(runs);
  const open = attempts.filter(({ kept }) => !kept);
  const isShown = (run: Run) => !run.part?.ticket && (!run.attempt || attempts.some(({ kept }) => kept === run));
  const tasks = [...open.map(ofAttempts), ...features.flatMap((feature) => ofFeature(feature) ?? []), ...runs.filter(isShown).map(ofRun)];
  // Tasks with the same name only differ in when they began.
  const names = new Map<string, number>();
  for (const { title } of tasks) names.set(title, (names.get(title) ?? 0) + 1);
  for (const task of tasks) if ((names.get(task.title) ?? 0) > 1) task.moment = momentOf(task.created);
  return tasks.sort((a, b) => order.indexOf(a.group) - order.indexOf(b.group) || rankOf(a) - rankOf(b) || b.created - a.created);
}
