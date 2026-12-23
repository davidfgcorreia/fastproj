import type { Compared, SpeedHistory } from "./api";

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
