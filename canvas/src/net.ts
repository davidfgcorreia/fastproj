import type { Net, NetPart, Stop } from "./api";

export type Kind = "style" | "types" | "tests" | "build" | "other";
/** What a command of the project looks after, from its name. */
export function kindOf(name: string): Kind {
  if (/\b(eslint|biome|ruff|clippy|lint|prettier|fmt|format)\b/.test(name)) return "style";
  if (/\b(tsc|mypy|pyright|typecheck|type-check|check-types|ty|cargo check)\b/.test(name)) return "types";
  if (/\b(pytest|test|tests|vitest|jest|playwright)\b/.test(name)) return "tests";
  return /\bbuild\b/.test(name) ? "build" : "other";
}
export const GUARDS: Record<Kind, string> = { style: "The code style is kept", types: "The types fit", tests: "The tests pass", build: "It builds", other: "It passes" };

/** What fastproj checks itself, in every project. */
export const OWN: { name: string; guards: string; how: string }[] = [
  { name: "code matches the design", guards: "What was drawn is what was built", how: "The map of the new code is compared with the design" },
  { name: "nothing weakened the checks", guards: "Nobody turned a check off to pass it", how: "Changes to test settings and scripts are held up for you" },
  { name: "the rules of the project are kept", guards: "Your rules are kept", how: "The new code is searched for uses that a rule forbids" },
  { name: "the demo works", guards: "The feature works when it is clicked", how: "A real browser goes through it, step by step" },
  { name: "the promises are proven", guards: "What was proven stays true", how: "Provers check it for every possible input" },
];

/** How many tasks something was stopped in, by the name of the check. */
export function countOf(stops: Stop[]): (name: string) => number {
  const counts = new Map<string, number>();
  for (const { by } of stops) if (by.kind === "check") counts.set(by.name, (counts.get(by.name) ?? 0) + 1);
  return (name) => counts.get(name) ?? 0;
}

/** A handful of files does not need checks of its own. */
const WORTH_CHECKING = 5;
export type Hole = { dir: string; files: number; missing: ("tests" | "style")[] };
/** Parts with code that nothing would notice breaking. The largest comes first. */
export const holesIn = ({ parts }: Pick<Net, "parts">): Hole[] => parts.filter(({ files }) => files >= WORTH_CHECKING).flatMap(({ dir, files, checks }: NetPart) => {
  const kinds = new Set(checks.map(({ name }) => kindOf(name)));
  const missing = (["tests", "style"] as const).filter((kind) => !kinds.has(kind));
  return missing.length > 0 ? [{ dir, files, missing }] : [];
});
