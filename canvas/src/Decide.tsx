import { useEffect, useState } from "react";
import { fetchMergePlan, type Results, type Run } from "./api";
import { Merge } from "./Merge";
import { CommentOnSource, PullRequest } from "./PullRequest";
import { go } from "./route";
import { RunActions } from "./RunActions";
import { isInProgress } from "./states";
import { verdictOf } from "./verdict";

type Choice = "accept" | "ask" | "request";

/** The buttons to decide about a run. They stay in view at the bottom of the panel. */
export function Decide({ run, results, isEmpty, onChange, onResults }: { run: Run; results: Results | undefined; /** The review shows no changed file. */ isEmpty: boolean; onChange: (run: Run) => void; onResults: (results: Results) => void }) {
  const [choice, setChoice] = useState<Choice>();
  const { part, source } = run;
  // The review leaves out submodules and what lies outside the project, but a merge would bring them.
  const [hasNothing, setHasNothing] = useState(false);
  useEffect(() => {
    if (!isEmpty) return setHasNothing(false);
    let isCurrent = true;
    fetchMergePlan(run.id).then(({ outcome }) => { if (isCurrent) setHasNothing(outcome.name === "empty"); }, () => undefined);
    return () => { isCurrent = false; };
  }, [isEmpty, run.id]);
  if (part?.ticket) {
    return <footer className="decide"><button className="action primary" onClick={() => go({ type: "design", id: part.feature })}>Decide in the feature</button></footer>;
  }
  if (isInProgress(run)) return <footer className="decide"><RunActions run={run} onChange={onChange} /></footer>;
  const canMerge = !hasNothing && (!source || (source.type === "local" && (source.branch !== null || source.commit !== undefined)));
  const hasRequest = results !== undefined && (source?.type === "pull-request" || canMerge);
  const verdict = verdictOf(run);
  // The filled button is what the verdict suggests.
  const suggested: Choice | undefined = run.is_merged ? undefined : verdict.next === "ask" || verdict.next === "retry" || !canMerge ? "ask" : verdict.tone === "good" ? "accept" : undefined;
  const button = (name: Choice, text: string) => (
    <button className={`action${name === suggested && !choice ? " primary" : ""}`} aria-expanded={choice === name} onClick={() => setChoice(choice === name ? undefined : name)}>{text}</button>
  );
  return (
    <footer className="decide">
      {choice && (
        <div className="choice">
          {choice === "accept" && <Merge key={run.state.name} run={run} onChange={onChange} />}
          {choice === "ask" && <RunActions run={run} wish={verdict.next === "ask" ? `Please fix this: ${verdict.why}` : ""} onChange={onChange} />}
          {choice === "request" && results && (source?.type === "pull-request"
            ? <CommentOnSource run={run} open={results.findings?.items.filter(({ status }) => status === "open").length ?? 0} />
            : <PullRequest run={run} request={results.pull_request} onPublished={(pull_request) => onResults({ ...results, pull_request })} />)}
        </div>
      )}
      <div className="buttons">
        {canMerge && button("accept", run.is_merged ? "Accepted" : verdict.tone === "bad" ? "Accept anyway…" : "Accept…")}
        {button("ask", "Ask for changes")}
        {hasRequest && button("request", source?.type === "pull-request" ? "GitHub" : "Pull request")}
      </div>
    </footer>
  );
}
