import type { Run } from "../api";
import { isInProgress } from "../states";

/** Fewer tasks than this say nothing about the next one. */
const ENOUGH = 3;
const dollars = (value: number) => (value < 1 ? value.toFixed(2) : value < 10 ? value.toFixed(1).replace(/\.0$/, "") : String(Math.round(value)));

/** What so many tasks will probably cost, from the middle half of what earlier ones cost here. */
export function estimate(runs: Run[], count: number): string | undefined {
  const costs = runs.filter((run) => !run.source && !isInProgress(run) && !run.effort.is_partial && run.effort.cost_usd > 0)
    .map((run) => run.effort.cost_usd + run.review_usd).sort((a, b) => a - b);
  if (costs.length < ENOUGH) return undefined;
  const at = (part: number) => costs[Math.round(part * (costs.length - 1))] ?? 0;
  return `$${dollars(at(0.25) * count)} to $${dollars(at(0.75) * count)}`;
}
