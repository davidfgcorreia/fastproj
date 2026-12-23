import { type ReactNode } from "react";
import type { PageSpeed, Report, Results, Run } from "./api";
import { Icon, type IconName } from "./Icons";
import { ms, verdict as speedOf } from "./Numbers";
import { CoverLook } from "./PageLooks";
import { go } from "./route";
import { Prose } from "./Prose";
import { type Tone, testsIn, verdictOf } from "./verdict";

type Mood = "good" | "bad" | "look" | "quiet";
const ICONS: Record<Tone, IconName> = { good: "done", look: "reached", bad: "problem", busy: "busy", over: "done" };
const plural = (count: number, word: string) => `${count} ${word}${count === 1 ? "" : "s"}`;

const Row = ({ mood, name, children }: { mood: Mood; name: string; children: ReactNode }) => <div data-mood={mood}><dt>{name}</dt><dd>{children}</dd></div>;

function problems({ digest }: Run): [Mood, string] {
  if (!digest) return ["quiet", "Not reviewed"];
  if (digest.is_unread) return ["look", "The review did not work"];
  const found = [digest.bugs > 0 && plural(digest.bugs, "bug"), digest.risks > 0 && plural(digest.risks, "risk"), digest.suggestions > 0 && plural(digest.suggestions, "suggestion")].filter(Boolean).join(", ");
  return found ? [digest.bugs > 0 ? "bad" : digest.risks > 0 ? "look" : "good", found] : ["good", "None found"];
}

function checks({ checks }: Run): [Mood, string] {
  if (checks.length === 0) return ["quiet", "None have run"];
  const failed = checks.filter(({ passed }) => !passed);
  const old = failed.filter(({ failed_before }) => failed_before).length;
  const isNew = failed.length - old;
  const lost = failed.reduce((sum, check) => sum + testsIn(check).lost, 0);
  if (lost > 0) return ["bad", `${plural(lost, "test")} never ran`];
  if (isNew > 0) return ["bad", `${isNew} of ${checks.length} need a look`];
  // Only the end of a long output is kept, so this can be less than what ran.
  const [passed, broken] = [failed.reduce((sum, check) => sum + testsIn(check).passed, 0), failed.reduce((sum, check) => sum + testsIn(check).failed, 0)];
  return ["good", passed > 0 && broken > 0 ? `Nothing new fails. ${plural(passed, "test")} passed, and ${broken} failed as before.` : old > 0 ? `Nothing new fails. ${old === 1 ? "One check" : `${old} checks`} already failed before.` : `All ${checks.length} pass`];
}

function speed(report: Report | null | undefined, unseen: string[]): [Mood, string] {
  const measured = report?.pages.flatMap((page) => (page.before.result === "shown" && page.after.result === "shown" ? [{ path: page.path, before: page.before, after: page.after, tone: speedOf(page.before, page.after)?.tone }] : [])) ?? [];
  if (measured.length === 0) return ["quiet", "Not measured"];
  const told = ({ path, before, after }: (typeof measured)[number], word: string) => `${path} is ${word}: ${ms(before.shown)} before, ${ms(after.shown)} now`;
  const of = (wanted: string) => measured.find(({ tone }) => tone === wanted);
  const [slower, maybe, faster] = [of("failed"), of("maybe"), of("passed")];
  return slower ? ["look", told(slower, "slower")] : maybe ? ["look", `${told(maybe, "perhaps slower")}. The times differ too much to be sure.`] : faster ? ["good", told(faster, "faster")] : unseen.length > 0 ? ["quiet", `Only ${measured.map(({ path }) => path).join(", ")} could be measured`] : ["good", "No page is clearly slower"];
}

/** The first thing in a review: whether to keep the change, how it looks, and the four questions everybody asks. */
export function Answer({ run, results, tables, files, onTry }: { run: Run; results: Results | undefined; tables: string[]; files: number | undefined; onTry: ((path: string) => void) | undefined }) {
  const { tone, title, why } = verdictOf(run);
  const report = results?.report;
  const isBusy = tone === "busy";
  const index = run.digest?.cover ?? undefined;
  const page: PageSpeed | undefined = index === undefined ? undefined : report?.pages[index];
  const summary = results?.findings?.summary;
  const [[problemMood, problem], [checkMood, check], [speedMood, fast]] = [problems(run), checks(run), speed(report, run.digest?.unseen ?? [])];
  return (
    <div className="answer" data-tone={tone}>
      <div className="says" role="status"><Icon name={ICONS[tone]} /><div><b>{title}</b>{why && <p>{why}</p>}</div></div>
      {!isBusy && page && index !== undefined && <CoverLook runId={run.id} page={page} index={index} onTry={onTry && (() => onTry(page.path))} />}
      {!isBusy && !page && onTry && <p><button className="action" onClick={() => onTry(run.digest?.unseen?.[0] ?? report?.pages[0]?.path ?? "/")}><Icon name="review" />Try it live</button></p>}
      {!isBusy && run.digest?.is_locked && (
        <div className="panel-offer">
          <p>Your app asks to sign in, and fastproj does not know how. Tell it once, and later reviews show these pages.</p>
          <button className="action" onClick={() => go({ type: "setup" })}><Icon name="setup" />Set up signing in</button>
        </div>
      )}
      {summary && <p className="summary"><Prose text={summary} /></p>}
      {!isBusy && (run.checks.length > 0 || run.digest) && <dl className="four">
        <Row mood={problemMood} name="Problems">{problem}</Row>
        <Row mood={checkMood} name="Tests and checks">{check}</Row>
        <Row mood={speedMood} name="Speed">{fast}</Row>
        <Row mood={tables.length > 0 ? "look" : "good"} name="Your data">{tables.length > 0 ? `Changes how ${tables.slice(0, 3).join(", ")} ${tables.length === 1 ? "is" : "are"} stored` : files === undefined ? "Reading the change…" : "Stored as before"}</Row>
      </dl>}
    </div>
  );
}
