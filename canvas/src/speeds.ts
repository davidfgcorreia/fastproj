import type { Compared, Speed, SpeedHistory } from "./api";

export type SpeedDot = { place: number; id: string; subject: string; shown: number; range: [number, number]; code: number };

/** What is known about one page, the oldest commit first. */
export const dotsOf = ({ commits, points }: Pick<SpeedHistory, "commits" | "points">, page: string): SpeedDot[] => commits.flatMap(({ id, subject }, place) => {
  const loaded = points[id]?.pages[page];
  return loaded?.result === "shown" ? [{ place, id, subject, shown: loaded.shown, range: loaded.range, code: loaded.code ?? 0 }] : [];
});

const MUCH_CODE = 0.1;
/** How much more or less code a page loads, when that is worth a word. */
export function codeChange(before: number, after: number): number | undefined {
  const share = before > 0 && after > 0 ? (after - before) / before : 0;
  return Math.abs(share) > MUCH_CODE ? share : undefined;
}

/** The commits that one of these can be about. More than one when those in between do not start. */
export function blamed({ commits }: Pick<SpeedHistory, "commits">, { from, to }: Pick<Compared, "from" | "to">) {
  const place = (id: string) => commits.findIndex((commit) => commit.id === id);
  return commits.slice(place(from) + 1, place(to) + 1);
}

/** How one page does today. `task` is the one whose check measured it, when that is where the number comes from. */
export type PageNow = { page: string; speed: Speed; at: number; task?: string; /** Commits since it was measured. */ behind: number };

/** The newest number for every page, the slowest first. */
export function nowOf({ commits, points, seen, pages }: Pick<SpeedHistory, "commits" | "points" | "seen" | "pages">): PageNow[] {
  const all = [...new Set([...pages, ...Object.keys(seen)])];
  return all.flatMap((page): PageNow[] => {
    const place = commits.findLastIndex(({ id }) => points[id]?.pages[page]?.result === "shown");
    const commit = commits[place];
    const loaded = commit && points[commit.id]?.pages[page];
    const behind = commits.length - 1 - place;
    const known = seen[page];
    if (commit && loaded?.result === "shown" && (behind === 0 || !known || known.at < commit.at * 1000)) return [{ page, speed: loaded, at: commit.at * 1000, behind }];
    return known ? [{ page, speed: known.speed, at: known.at, task: known.title, behind: 0 }] : [];
  }).sort((a, b) => b.speed.shown - a.speed.shown);
}

/** The request that a page waits for the longest, when that is a good part of its time. */
export function waitsFor({ shown, requests }: Speed): { path: string; ms: number } | undefined {
  const [slowest] = Object.entries(requests).sort((a, b) => b[1] - a[1]);
  return slowest && slowest[1] > 0.25 * shown ? { path: slowest[0], ms: slowest[1] } : undefined;
}

/** What people feel. Below a second a page seems to be there, and after two and a half they begin to wait. */
export const feelOf = (ms: number) => (ms > 2500 ? "slow" : ms > 1000 ? "noticeable" : "fast");
