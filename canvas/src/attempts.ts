import type { Results, Run, Task } from "./api";
import { isInProgress } from "./states";

export type Group = { id: string; title: string; runs: Run[]; created: number; kept: Run | undefined };

/** The attempts at the same thing, the newest first. */
export function groupsOf(runs: Run[]): Group[] {
  const groups = new Map<string, Run[]>();
  for (const run of runs) if (run.attempt) groups.set(run.attempt.group, [...(groups.get(run.attempt.group) ?? []), run]);
  return [...groups].map(([id, runs]) => {
    const sorted = runs.sort((a, b) => (a.attempt?.number ?? 0) - (b.attempt?.number ?? 0));
    const [first] = sorted;
    const isDecided = sorted.some(({ attempt }) => attempt?.is_dropped);
    return { id, title: first?.design.title ?? "", runs: sorted, created: first?.created_at ?? 0, kept: sorted.find(({ is_merged }) => is_merged) ?? (isDecided ? sorted.find(({ attempt }) => !attempt?.is_dropped) : undefined) };
  }).sort((a, b) => b.created - a.created);
}

/** What the start form begins with. Set by other pages, which know what the task is about. */
export type Draft = Pick<Task, "title" | "goal" | "blocks" | "picture">;
let draft: Draft | undefined;
export const handOver = (next: Draft) => { draft = next; };
/** Stays until the form is sent or closed, because React can create a form twice. */
export const handedOver = () => draft;
export const forgetDraft = () => { draft = undefined; };

/** How the number went, from the code of the user on. */
export type RoundPoint = { round: number; value: number; best: number; isBetter: boolean };
export function pointsOf(runs: Run[]): RoundPoint[] {
  const before = runs.find((run) => run.measured?.before)?.measured?.before;
  if (!before) return [];
  let best = middle(before);
  const points: RoundPoint[] = [{ round: 0, value: best, best, isBetter: true }];
  for (const { attempt, measured, state } of runs) {
    if (!attempt || !measured) continue;
    const [value, isBetter] = [middle(measured.after), state.name === "ready"];
    if (isBetter) best = value;
    points.push({ round: attempt.number, value, best, isBetter });
  }
  return points;
}

/** Rounds follow each other, and ways stand next to each other. */
export const roundsOf = (runs: Run[]) => runs.at(-1)?.attempt?.rounds ?? undefined;

const middle = (numbers: number[]) => numbers[Math.floor(numbers.length / 2)] ?? 0;
export type Row = { name: string; cells: { text: string; isBest: boolean }[] };

/** Page loads differ by this much by chance. */
const NOTICEABLE_MS = 20;

/** What can be compared in numbers. The best one only counts among those that work, and when they are not all the same. */
export function compare(runs: Run[], results: ReadonlyMap<string, Results>): Row[] {
  const row = (name: string, isLowerBetter: boolean, value: (run: Run, results: Results | undefined) => { number: number; text: string } | undefined, gap = Number.MIN_VALUE): Row | undefined => {
    const values = runs.map((run) => value(run, results.get(run.id)));
    if (values.every((value) => !value)) return undefined;
    const able = values.map((value, index) => (runs[index]?.state.name === "ready" ? value?.number : undefined)).filter((number) => number !== undefined);
    const best = isLowerBetter ? Math.min(...able) : Math.max(...able);
    const isClear = able.length > 1 && able.some((number) => Math.abs(number - best) >= gap);
    return { name, cells: values.map((value, index) => ({ text: value?.text ?? "–", isBest: isClear && runs[index]?.state.name === "ready" && value !== undefined && Math.abs(value.number - best) < gap })) };
  };
  const [first] = runs;
  const measure = first?.attempt?.measure;
  const before = runs.find((run) => run.measured?.before)?.measured?.before;
  const done = (run: Run) => !isInProgress(run);
  const pages = [...new Set([...results.values()].flatMap(({ report }) => report?.pages.map(({ path }) => path) ?? []))];
  return [
    measure && row(before ? `Measured (before: ${middle(before)})` : "Measured", measure.is_lower_better, ({ measured }) => measured && { number: middle(measured.after), text: String(middle(measured.after)) } || undefined),
    ...pages.map((path) => row(`${path} shows after`, true, (_, results) => {
      const after = results?.report?.pages.find((page) => page.path === path)?.after;
      return after?.result === "shown" ? { number: Math.round(after.shown), text: `${Math.round(after.shown)} ms` } : undefined;
    }, NOTICEABLE_MS)),
    row("Problems found", true, (_, results) => {
      if (!results?.findings || results.findings.problem) return undefined;
      const { length } = results.findings.items.filter(({ status }) => status === "open");
      return { number: length, text: String(length) };
    }),
    row("Size of the change", true, (_, results) => results?.report && { number: results.report.code.added + results.report.code.removed, text: `+${results.report.code.added} −${results.report.code.removed} in ${results.report.code.files} ${results.report.code.files === 1 ? "file" : "files"}` } || undefined),
    row("Cost", true, (run) => (done(run) ? { number: Math.round((run.effort.cost_usd + run.review_usd) * 100), text: `$${(run.effort.cost_usd + run.review_usd).toFixed(2)}` } : undefined)),
  ].filter((row) => row !== undefined && row !== null);
}
