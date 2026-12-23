import type { CheckResult, Run } from "./api";
import { isInProgress } from "./states";

export type Tone = "good" | "look" | "bad" | "busy" | "over";
/** What to think of a run, and what to do with it. `rank` puts the most urgent first. */
export type Verdict = { tone: Tone; title: string; why: string; next: "accept" | "ask" | "retry" | "read"; rank: number };

const firstLine = (text: string) => text.trim().split("\n", 1)[0] ?? "";
const plural = (count: number, word: string) => `${count} ${word}${count === 1 ? "" : "s"}`;

const TOLD: Record<string, string> = {
  "nothing weakened the checks": "It changed how the project checks itself",
  "nothing of your branch is lost": "It takes something away that was there before",
  "something was built": "It changed no code",
  "code matches the design": "The code is not what the design says",
  "every promise has a proof": "A promise has no proof",
  "the promises are proven": "A promise does not hold",
  "the provers are there": "A promise could not be checked yet",
  "the proofs notice mistakes": "A proof says too little",
  "the demo works": "The demo does not work",
};

/** What a failed check means for the user, instead of the command it ran. */
export function plainCheck({ name }: Pick<CheckResult, "name">): string {
  const known = TOLD[name];
  if (known) return known;
  const where = /\(([^)]+)\)$/.exec(name)?.[1];
  const place = where ? ` in ${where}` : "";
  if (/\b(eslint|biome|ruff|clippy|lint|prettier|fmt|format)\b/.test(name)) return `The code style check fails${place}`;
  if (/\b(tsc|mypy|pyright|typecheck|type-check|ty)\b/.test(name)) return `The types do not fit${place}`;
  if (/\b(pytest|test|tests|vitest|jest|playwright)\b/.test(name)) return `Tests fail${place}`;
  if (/\bbuild\b/.test(name)) return `It does not build${place}`;
  return `This check fails: ${name}`;
}

/** The same words everywhere: on Home, in the bar on top and in the review. */
export function verdictOf(run: Run): Verdict {
  if (isInProgress(run)) return { tone: "busy", title: run.state.name === "checking" ? "Being checked" : "An agent is working on it", why: run.progress.findLast(({ done }) => !done)?.name ?? "", next: "read", rank: 5 };
  if (run.state.name === "cancelled") return { tone: "over", title: "Stopped", why: "It was stopped before it was done.", next: "retry", rank: 7 };
  if (run.is_merged) return { tone: "over", title: "Part of your code", why: "You accepted it.", next: "read", rank: 8 };
  const { digest, checks, state } = run;
  const failed = checks.filter((check) => !check.passed && !check.failed_before);
  if (state.name === "needs-you" && failed.length === 0) {
    return checks.length === 0
      ? { tone: "bad", title: "It did not run", why: firstLine(state.reason), next: "retry", rank: 2 }
      : { tone: "bad", title: "It is stuck", why: firstLine(state.reason), next: "ask", rank: 1 };
  }
  const bugs = digest?.bugs ?? 0;
  if (bugs > 0) return { tone: "bad", title: "Do not accept it yet", why: `${digest?.worst ?? "The review found a bug"}${bugs > 1 ? `, and ${plural(bugs - 1, "more bug")}` : ""}`, next: "ask", rank: 0 };
  const broken = failed.filter(({ is_for_agent }) => is_for_agent);
  if (broken[0]) return { tone: "bad", title: "Do not accept it yet", why: `${plainCheck(broken[0])}${broken.length > 1 ? `, and ${plural(broken.length - 1, "more check")}` : ""}`, next: "ask", rank: 1 };
  if (failed[0]) return { tone: "look", title: "You have to decide", why: plainCheck(failed[0]), next: "read", rank: 2 };
  if (digest?.is_unread) return { tone: "look", title: "Nobody has reviewed it", why: "The checks pass, but the review did not work. Read the change yourself, or check it again.", next: "read", rank: 3 };
  const risks = digest?.risks ?? 0;
  if (risks > 0) return { tone: "look", title: risks === 1 ? "Look at one risk first" : `Look at ${risks} risks first`, why: digest?.worst ?? "", next: "read", rank: 3 };
  const old = checks.some((check) => !check.passed);
  return { tone: "good", title: "Ready to accept", why: `${old ? "Nothing new fails" : "All checks pass"}${digest ? digest.suggestions > 0 ? `, and the review only has ${plural(digest.suggestions, "suggestion")}` : ", and the review found nothing wrong" : ""}.`, next: "accept", rank: 4 };
}
